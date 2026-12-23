//! Assemble a complete legacy IPC response from API-owned snapshots.
//! Windows-specific label formatting remains with the native UI adapter.
use super::{Response, Status};
use crate::{
    SessionEngine,
    registry::{IpcId, SessionRegistry},
};
use rime_api::{Context, SnapshotText};
use weasel_core::archive::{self, Candidates, Text};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PreeditMode {
    Composition,
    Preview,
    PreviewAll,
}

pub(crate) struct Options<'a> {
    pub mark: &'a [u16],
    pub preedit_mode: Option<PreeditMode>,
    pub label_enabled: bool,
    pub comment_enabled: bool,
    pub inline_preedit: bool,
    pub reserve_mark_space: bool,
}

pub(crate) struct EncodedResponse {
    pub header: [u16; 64],
    pub header_len: usize,
    pub body: Vec<u16>,
}

fn bytes(text: Option<SnapshotText<'_>>) -> &[u8] {
    text.map_or(&[], |value| value.as_c_str().to_bytes())
}

fn wide(bytes: &[u8]) -> Vec<u16> {
    String::from_utf8_lossy(bytes).encode_utf16().collect()
}

// Native offsets are byte positions, but the old protocol uses UTF-16
// indices. Bound malformed positions rather than reading beyond the snapshot.
fn wide_offset(text: &[u8], offset: i32) -> i32 {
    if offset == -1 {
        // MultiByteToWideChar with cbMultiByte=-1 counts the terminating NUL.
        return i32::try_from(String::from_utf8_lossy(text).encode_utf16().count() + 1)
            .unwrap_or(0);
    }
    let Some(prefix) = usize::try_from(offset).ok().and_then(|n| text.get(..n)) else {
        return 0;
    };
    i32::try_from(String::from_utf8_lossy(prefix).encode_utf16().count()).unwrap_or(0)
}

fn append_escaped(output: &mut Vec<u16>, text: impl IntoIterator<Item = u16>) {
    for unit in text {
        match unit {
            92 => output.extend([92, 92]),
            10 => output.extend([92, u16::from(b'n')]),
            9 => output.extend([92, u16::from(b't')]),
            _ => output.push(unit),
        }
    }
}

fn escaped(text: &[u8]) -> Vec<u16> {
    let mut output = Vec::with_capacity(text.len());
    append_escaped(&mut output, String::from_utf8_lossy(text).encode_utf16());
    output
}

#[derive(Default)]
struct Candidate {
    text: Vec<u16>,
    comment: Vec<u16>,
    label: Vec<u16>,
}

fn candidates(context: &Context<'_>) -> Vec<Candidate> {
    (0..context.menu_info().num_candidates)
        .map(|index| {
            let Some(candidate) = context.candidate_at(index) else {
                return Candidate::default();
            };
            let label = match candidate.label {
                Some(label) => escaped(label.as_c_str().to_bytes()),
                None => {
                    // Keep the signed native char promotion used in the old
                    // Windows frontend, including non-ASCII selection bytes.
                    let unit = candidate.selection_key.map_or_else(
                        || u16::from(b'0') + ((index + 1) % 10) as u16,
                        |byte| (byte as i8) as u16,
                    );
                    let mut units = Vec::with_capacity(2);
                    append_escaped(&mut units, [unit]);
                    units
                }
            };
            Candidate {
                text: escaped(bytes(candidate.text)),
                comment: escaped(bytes(candidate.comment)),
                label,
            }
        })
        .collect()
}

fn archive_candidates(context: &Context<'_>, items: &[Candidate]) -> Vec<u16> {
    let menu = context.menu_info();
    fn group(items: &[Candidate], field: fn(&Candidate) -> &[u16]) -> Vec<Text<'_>> {
        items
            .iter()
            .map(|item| Text {
                units: field(item),
                attributes: &[],
            })
            .collect()
    }
    archive::encode_candidates(&Candidates {
        current_page: menu.page_no,
        total_pages: 0,
        highlighted: menu.highlighted,
        is_last_page: menu.is_last_page,
        candies: &group(items, |item| &item.text),
        comments: &group(items, |item| &item.comment),
        labels: &group(items, |item| &item.label),
    })
}

fn preview_suffix(
    items: &[Candidate],
    highlighted: i32,
    options: &Options<'_>,
    format_label: &mut impl FnMut(&[u16], &mut [u16; 128]) -> Option<usize>,
) -> Option<Vec<u16>> {
    let mut suffix: Vec<u16> = "  [".encode_utf16().collect();
    let mark = if options.mark.is_empty() {
        &[u16::from(b'*')]
    } else {
        options.mark
    };
    for (index, item) in items.iter().enumerate() {
        suffix.push(u16::from(b' '));
        if index == highlighted as usize {
            suffix.extend_from_slice(mark);
        }
        if options.label_enabled {
            let mut label = [0; 128];
            let length = format_label(&item.label, &mut label)?;
            // The legacy preview escapes the already escaped label after
            // formatting, and escapes the already escaped comment again.
            append_escaped(&mut suffix, label.get(..length)?.iter().copied());
        }
        suffix.extend_from_slice(&item.text);
        suffix.push(u16::from(b' '));
        if options.comment_enabled {
            append_escaped(&mut suffix, item.comment.iter().copied());
        }
    }
    suffix.extend(" ]".encode_utf16());
    Some(suffix)
}

pub(crate) fn assemble(
    engine: &SessionEngine<'_>,
    registry: &mut SessionRegistry,
    ipc_id: IpcId,
    options: &Options<'_>,
    mut format_label: impl FnMut(&[u16], &mut [u16; 128]) -> Option<usize>,
    encode_style: impl FnOnce() -> Option<Vec<u16>>,
) -> Option<EncodedResponse> {
    let id = registry.lookup(ipc_id);
    let commit = engine
        .take_commit(id)
        .map(|commit| wide(bytes(commit.text_view())));
    let status = engine.status(id);
    let schema = status
        .as_ref()
        .map(|status| wide(bytes(status.schema_id_view())));
    let composing = status.as_ref().is_some_and(|status| status.is_composing);
    if let Some(status) = &status {
        registry.observe_ascii(engine, ipc_id, status.is_ascii_mode);
    }

    let mut preedit = None;
    let mut cursor = None;
    let mut suffix = Vec::new();
    let mut archive = None;
    let mut context_action = false;
    if let Some(context) = engine.context(id) {
        let items = candidates(&context);
        if composing {
            context_action = true;
            let composition = context.composition_view();
            let text = bytes(composition.preedit);
            let preview = context.commit_preview();
            if options.preedit_mode == Some(PreeditMode::Preview) && preview.is_some() {
                let preview = bytes(preview);
                let value = wide(preview);
                let len = i32::try_from(value.len()).ok()?;
                cursor = Some([0, len, len]);
                preedit = Some(value);
            } else if options.preedit_mode.is_some() {
                preedit = Some(wide(text));
                if composition.sel_start <= composition.sel_end {
                    cursor = Some([
                        wide_offset(text, composition.sel_start),
                        wide_offset(text, composition.sel_end),
                        wide_offset(text, composition.cursor_pos),
                    ]);
                }
                if options.preedit_mode == Some(PreeditMode::PreviewAll) {
                    suffix = preview_suffix(
                        &items,
                        context.menu_info().highlighted,
                        options,
                        &mut format_label,
                    )?;
                }
            }
        }
        if !items.is_empty() {
            archive = Some(archive_candidates(&context, &items));
        }
    }

    let style = if registry.synced(ipc_id) {
        None
    } else {
        let style = encode_style()?;
        registry.set_synced(ipc_id, true);
        Some(style)
    };

    let response = Response {
        commit: commit.as_deref(),
        status: status
            .as_ref()
            .zip(schema.as_deref())
            .map(|(s, schema)| Status {
                schema,
                ascii: s.is_ascii_mode,
                composing: s.is_composing,
                disabled: s.is_disabled,
                full_shape: s.is_full_shape,
            }),
        context_action,
        preedit: preedit.as_deref(),
        preedit_suffix: &suffix,
        cursor,
        candidates: archive.as_deref(),
        inline_preedit: options.inline_preedit,
        reserve_mark_space: options.reserve_mark_space,
        style: style.as_deref(),
    };
    let mut header = [0; 64];
    let mut body = vec![0; response.body_capacity()?];
    let (header_len, body_len) = response.encode(&mut header, &mut body)?;
    body.truncate(body_len);
    Some(EncodedResponse {
        header,
        header_len,
        body,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_cursor_offsets_preserve_surrogates_and_bound_bad_positions() {
        let text = "a中😀".as_bytes();
        assert_eq!(wide_offset(text, 0), 0);
        assert_eq!(wide_offset(text, 1), 1);
        assert_eq!(wide_offset(text, 4), 2);
        assert_eq!(wide_offset(text, 8), 4);
        assert_eq!(wide_offset(text, -1), 5);
        assert_eq!(wide_offset(text, 2), 2); // truncated Chinese character
        assert_eq!(wide_offset(text, -2), 0);
        assert_eq!(wide_offset(text, 9), 0);
    }
}
