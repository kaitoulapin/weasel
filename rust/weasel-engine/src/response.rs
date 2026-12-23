//! The existing UTF-16 IPC text protocol. Candidate and style archive payloads
//! are opaque here until both ends of the legacy Boost protocol are migrated.
pub(crate) struct Status<'a> {
    pub schema: &'a [u16],
    pub ascii: bool,
    pub composing: bool,
    pub disabled: bool,
    pub full_shape: bool,
}

pub(crate) struct Response<'a> {
    pub commit: Option<&'a [u16]>,
    pub status: Option<Status<'a>>,
    pub context_action: bool,
    pub preedit: Option<&'a [u16]>,
    // PREVIEW_ALL suffix is already escaped/formatted by the native label
    // formatter. Preserve the original bytes, including the literal mark.
    pub preedit_suffix: &'a [u16],
    pub cursor: Option<[i32; 3]>,
    pub candidates: Option<&'a [u16]>,
    pub inline_preedit: bool,
    pub reserve_mark_space: bool,
    pub style: Option<&'a [u16]>,
}

struct Writer<'a> {
    output: &'a mut [u16],
    pos: usize,
}

impl Writer<'_> {
    fn ascii(&mut self, value: &str) {
        for byte in value.bytes() {
            self.unit(u16::from(byte));
        }
    }
    fn unit(&mut self, value: u16) {
        self.output[self.pos] = value;
        self.pos += 1;
    }
    fn wide(&mut self, value: &[u16]) {
        self.output[self.pos..self.pos + value.len()].copy_from_slice(value);
        self.pos += value.len();
    }
    fn escaped(&mut self, value: &[u16]) {
        for &unit in value {
            match unit {
                92 => self.ascii("\\\\"),
                10 => self.ascii("\\n"),
                9 => self.ascii("\\t"),
                _ => self.unit(unit),
            }
        }
    }
    fn flag(&mut self, value: bool) {
        self.ascii(if value { "1\n" } else { "0\n" });
    }
    fn number(&mut self, value: i32) {
        if value < 0 {
            self.ascii("-");
        }
        let mut n = value.unsigned_abs();
        let mut digits = [0u16; 10];
        let mut pos = digits.len();
        loop {
            pos -= 1;
            digits[pos] = u16::from(b'0') + (n % 10) as u16;
            n /= 10;
            if n == 0 {
                break;
            }
        }
        self.wide(&digits[pos..]);
    }
}

impl Response<'_> {
    /// Bound output before writing. Native callers can allocate a single
    /// buffer and serialize into it without a Rust allocation or output copy.
    pub fn body_capacity(&self) -> Option<usize> {
        let len = |text: Option<&[u16]>| text.map_or(0, <[u16]>::len);
        512usize
            .checked_add(len(self.commit).checked_mul(2)?)?
            .checked_add(self.status.as_ref().map_or(0, |s| s.schema.len()))?
            .checked_add(len(self.preedit).checked_mul(2)?)?
            .checked_add(self.preedit_suffix.len())?
            .checked_add(len(self.candidates))?
            .checked_add(len(self.style))
    }

    pub fn encode(&self, header: &mut [u16], body: &mut [u16]) -> Option<(usize, usize)> {
        if header.len() < 64 || body.len() < self.body_capacity()? {
            return None;
        }
        let mut header = Writer {
            output: header,
            pos: 0,
        };
        let mut body = Writer {
            output: body,
            pos: 0,
        };

        header.ascii("action=");
        if let Some(commit) = self.commit {
            header.ascii("commit,");
            body.ascii("commit=");
            body.escaped(commit);
            body.ascii("\n");
        }
        if let Some(status) = &self.status {
            header.ascii("status,");
            body.ascii("status.ascii_mode=");
            body.flag(status.ascii);
            body.ascii("status.composing=");
            body.flag(status.composing);
            body.ascii("status.disabled=");
            body.flag(status.disabled);
            body.ascii("status.full_shape=");
            body.flag(status.full_shape);
            body.ascii("status.schema_id=");
            body.wide(status.schema);
            body.ascii("\n");
        }
        if self.context_action {
            header.ascii("ctx,");
        }
        if let Some(preedit) = self.preedit {
            body.ascii("ctx.preedit=");
            body.escaped(preedit);
            body.wide(self.preedit_suffix);
            body.ascii("\n");
            if let Some(cursor) = self.cursor {
                body.ascii("ctx.preedit.cursor=");
                for (i, value) in cursor.into_iter().enumerate() {
                    if i != 0 {
                        body.ascii(",");
                    }
                    body.number(value);
                }
                body.ascii("\n");
            }
        }
        if let Some(candidates) = self.candidates {
            body.ascii("ctx.cand=");
            body.wide(candidates);
            body.ascii("\n");
        }
        header.ascii("config");
        body.ascii("config.inline_preedit=");
        body.flag(self.inline_preedit);
        body.ascii("config.reserve_mark_space=");
        body.flag(self.reserve_mark_space);
        if let Some(style) = self.style {
            header.ascii(",style");
            body.ascii("style=");
            body.wide(style);
            body.ascii("\n");
        }
        header.ascii("\n");
        body.ascii(".\n");
        Some((header.pos, body.pos))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn response_preserves_utf16_and_legacy_framing() {
        let commit = wide("一😀\\\n\t");
        let preedit = wide("ni😀\n");
        let schema = wide("fixture");
        let candidates = wide("22 serialization::archive\n 1");
        let suffix = wide("  [ *1你  ]");
        let style = wide("22 serialization::archive");
        let response = Response {
            commit: Some(&commit),
            status: Some(Status {
                schema: &schema,
                ascii: false,
                composing: true,
                disabled: false,
                full_shape: true,
            }),
            context_action: true,
            preedit: Some(&preedit),
            preedit_suffix: &suffix,
            cursor: Some([0, 4, 4]),
            candidates: Some(&candidates),
            inline_preedit: true,
            reserve_mark_space: false,
            style: Some(&style),
        };
        let mut h = [0u16; 64];
        let mut b = vec![0; response.body_capacity().unwrap()];
        let (hl, bl) = response.encode(&mut h, &mut b).unwrap();
        assert_eq!(&h[..hl], wide("action=commit,status,ctx,config,style\n"));
        assert_eq!(
            &b[..bl],
            wide(concat!(
                "commit=一😀\\\\\\n\\t\n",
                "status.ascii_mode=0\nstatus.composing=1\nstatus.disabled=0\nstatus.full_shape=1\nstatus.schema_id=fixture\n",
                "ctx.preedit=ni😀\\n  [ *1你  ]\nctx.preedit.cursor=0,4,4\n",
                "ctx.cand=22 serialization::archive\n 1\n",
                "config.inline_preedit=1\nconfig.reserve_mark_space=0\nstyle=22 serialization::archive\n.\n"
            ))
        );
        assert!(response.encode(&mut h, &mut [0; 1]).is_none());
    }

    #[test]
    fn candidates_without_composition_and_empty_present_fields_stay_distinct() {
        let c = wide("opaque");
        let response = Response {
            commit: Some(&[]),
            status: None,
            context_action: false,
            preedit: None,
            preedit_suffix: &[],
            cursor: None,
            candidates: Some(&c),
            inline_preedit: false,
            reserve_mark_space: true,
            style: None,
        };
        let mut h = [0u16; 64];
        let mut b = [0u16; 1024];
        let (hl, bl) = response.encode(&mut h, &mut b).unwrap();
        assert_eq!(&h[..hl], wide("action=commit,config\n"));
        assert_eq!(
            &b[..bl],
            wide(
                "commit=\nctx.cand=opaque\nconfig.inline_preedit=0\nconfig.reserve_mark_space=1\n.\n"
            )
        );
    }
}
