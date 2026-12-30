//! Compatibility codec for the two existing Weasel wide-text archive types.
//!
//! These are not general Boost archives. The IPC schema consists of a fixed
//! style field sequence and CandidateInfo with Text/TextAttribute vectors.
//! Encode precisely the version-20 wire representation used by the previous
//! implementation. Keep native Boost differential tests as the oracle.
#![forbid(unsafe_code)]
mod decoder;
pub(crate) mod reader;
mod writer;

pub use decoder::decode_candidates;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArchiveError {
    InvalidSignature,
    UnsupportedVersion(i32),
    InvalidNumber,
    IntegerOverflow,
    InvalidMetadata,
    InvalidBoolean(i32),
    InvalidEnum { name: &'static str, value: i32 },
    ImpossibleCount,
    Truncated,
    TrailingData,
    Allocation,
}

impl std::fmt::Display for ArchiveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidSignature => f.write_str("invalid legacy archive signature"),
            Self::UnsupportedVersion(version) => {
                write!(f, "unsupported legacy archive version {version}")
            }
            Self::InvalidNumber => f.write_str("invalid archive integer"),
            Self::IntegerOverflow => f.write_str("archive integer out of bounds"),
            Self::InvalidMetadata => f.write_str("invalid archive class metadata"),
            Self::InvalidBoolean(value) => write!(f, "invalid archive Boolean {value}"),
            Self::InvalidEnum { name, value } => write!(f, "invalid {name} archive value {value}"),
            Self::ImpossibleCount => f.write_str("archive vector count exceeds remaining data"),
            Self::Truncated => f.write_str("truncated archive field"),
            Self::TrailingData => f.write_str("trailing archive data"),
            Self::Allocation => f.write_str("unable to reserve bounded archive storage"),
        }
    }
}
impl std::error::Error for ArchiveError {}

use writer::Writer;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Attribute {
    pub start: i32,
    pub end: i32,
    pub cursor: i32,
    pub kind: i32,
}

#[derive(Clone, Copy)]
pub struct Text<'a> {
    pub units: &'a [u16],
    pub attributes: &'a [Attribute],
}

pub struct Candidates<'a> {
    pub current_page: i32,
    pub total_pages: i32,
    pub highlighted: i32,
    pub is_last_page: bool,
    pub candies: &'a [Text<'a>],
    pub comments: &'a [Text<'a>],
    pub labels: &'a [Text<'a>],
}

pub enum StyleField<'a> {
    Number(i32),
    Text(&'a [u16]),
}

/// Each archive registers its non-primitive classes once, in the order they
/// first occur. Empty vectors still register their own class, but no element.
#[derive(Default)]
struct CandidateClasses {
    texts: bool,
    text: bool,
    attributes: bool,
    attribute: bool,
}

impl CandidateClasses {
    fn text_list(&mut self, out: &mut Writer, items: &[Text<'_>]) {
        if !self.texts {
            out.metadata();
            self.texts = true;
        }
        out.count(items.len());
        for item in items {
            if !self.text {
                out.metadata();
                self.text = true;
            }
            out.text(item.units);
            self.attributes(out, item.attributes);
        }
    }

    fn attributes(&mut self, out: &mut Writer, items: &[Attribute]) {
        if !self.attributes {
            out.metadata();
            self.attributes = true;
        }
        out.count(items.len());
        for item in items {
            if !self.attribute {
                // First TextAttribute and its embedded TextRange.
                out.metadata();
                out.metadata();
                self.attribute = true;
            }
            out.number(item.start);
            out.number(item.end);
            out.number(item.cursor);
            out.number(item.kind);
        }
    }
}

pub fn encode_candidates(candidates: &Candidates<'_>) -> Vec<u16> {
    let mut out = Writer::new();
    out.number(candidates.current_page);
    out.number(candidates.total_pages);
    out.number(candidates.highlighted);
    out.number(i32::from(candidates.is_last_page));
    let mut classes = CandidateClasses::default();
    for group in [candidates.candies, candidates.comments, candidates.labels] {
        classes.text_list(&mut out, group);
    }
    out.finish()
}

pub fn encode_style(fields: &[StyleField<'_>]) -> Vec<u16> {
    let mut out = Writer::new();
    for field in fields {
        match field {
            StyleField::Number(value) => out.number(*value),
            StyleField::Text(text) => out.text(text),
        }
    }
    out.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_and_nonempty_vectors_match_boost_class_registration() {
        let mut info = Candidates {
            current_page: 0,
            total_pages: 0,
            highlighted: 0,
            is_last_page: false,
            candies: &[],
            comments: &[],
            labels: &[],
        };
        assert_eq!(
            String::from_utf16(&encode_candidates(&info)).unwrap(),
            "22 serialization::archive 20 0 0 0 0 0 0 0 0 0 0 0 0 0 0"
        );
        let units: Vec<_> = "abc".encode_utf16().collect();
        let attributes = [
            Attribute {
                start: 1,
                end: 2,
                cursor: -1,
                kind: 1,
            },
            Attribute {
                start: 2,
                end: 3,
                cursor: -1,
                kind: 1,
            },
        ];
        let text = [Text {
            units: &units,
            attributes: &attributes,
        }];
        info.candies = &text;
        info.comments = &text;
        assert_eq!(
            String::from_utf16(&encode_candidates(&info)).unwrap(),
            "22 serialization::archive 20 0 0 0 0 0 0 0 0 1 0 0 0 3 abc 0 0 2 0 0 0 0 0 1 2 -1 1 2 3 -1 1 1 0 3 abc 2 0 1 2 -1 1 2 3 -1 1 0 0"
        );
    }

    #[test]
    fn style_text_lengths_are_utf16_units_and_empty_strings_keep_separator() {
        let emoji = [0xd83d, 0xde00];
        let fields = [
            StyleField::Number(i32::MIN),
            StyleField::Text(&[]),
            StyleField::Text(&emoji),
            StyleField::Number(-1),
        ];
        assert_eq!(
            String::from_utf16(&encode_style(&fields)).unwrap(),
            "22 serialization::archive 20 0 0 -2147483648 0  2 😀 -1"
        );
    }
}
