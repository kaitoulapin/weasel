//! Owned, typed decoding of the same fixed candidate archive as the writer.
use super::{ArchiveError, CandidateClasses, reader::Reader};
use crate::candidate::frame::{FrameAttribute, FrameContent, FrameRange, FrameText};

pub fn decode_candidates(input: &[u16]) -> Result<FrameContent, ArchiveError> {
    let mut reader = Reader::new(input)?;
    let current_page = reader.number()?;
    let total_pages = reader.number()?;
    let highlighted = reader.number()?;
    let last_page = reader.flag()?;
    let mut classes = CandidateClasses::default();
    let candidates = text_list(&mut reader, &mut classes)?;
    let comments = text_list(&mut reader, &mut classes)?;
    let labels = text_list(&mut reader, &mut classes)?;
    reader.finish()?;
    Ok(FrameContent {
        current_page,
        total_pages,
        highlighted,
        last_page,
        candidates,
        comments,
        labels,
        ..FrameContent::default()
    })
}

fn initialize_class(reader: &mut Reader<'_>, registered: &mut bool) -> Result<(), ArchiveError> {
    if !*registered {
        reader.metadata()?;
        *registered = true;
    }
    Ok(())
}

fn text_list(
    reader: &mut Reader<'_>,
    classes: &mut CandidateClasses,
) -> Result<Vec<FrameText>, ArchiveError> {
    initialize_class(reader, &mut classes.texts)?;
    let count = reader.count()?;
    let mut group = Vec::new();
    group
        .try_reserve_exact(count)
        .map_err(|_| ArchiveError::Allocation)?;
    for _ in 0..count {
        initialize_class(reader, &mut classes.text)?;
        let text = reader.owned_text()?;
        initialize_class(reader, &mut classes.attributes)?;
        let count = reader.count()?;
        let mut attributes = Vec::new();
        attributes
            .try_reserve_exact(count)
            .map_err(|_| ArchiveError::Allocation)?;
        for _ in 0..count {
            if !classes.attribute {
                reader.metadata()?; // first TextAttribute
                reader.metadata()?; // its TextRange
                classes.attribute = true;
            }
            let range = FrameRange {
                start: reader.number()?,
                end: reader.number()?,
                cursor: reader.number()?,
            };
            let kind = reader.enum_number("TextAttributeType", |value| (0..=2).contains(&value))?;
            attributes.push(FrameAttribute { range, kind });
        }
        group.push(FrameText { text, attributes });
    }
    Ok(group)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Style;
    use crate::archive::{Attribute, Candidates, Text, encode_candidates};

    #[test]
    fn raw_utf16_and_attributes_survive_without_unicode_conversion() {
        let units = [0xd800, 0, 32, 0xdc00];
        let attrs = [Attribute {
            start: i32::MIN,
            end: i32::MAX,
            cursor: -1,
            kind: 2,
        }];
        let text = [Text {
            units: &units,
            attributes: &attrs,
        }];
        let original = Candidates {
            current_page: -1,
            total_pages: 3,
            highlighted: 0,
            is_last_page: true,
            candies: &text,
            comments: &[],
            labels: &text,
        };
        let payload = encode_candidates(&original);
        let decoded = decode_candidates(&payload).unwrap();
        assert_eq!(decoded.candidates[0].text, units);
        assert_eq!(decoded.candidates[0].attributes[0].range.start, i32::MIN);
        assert_eq!(decoded.labels, decoded.candidates);
        assert!(decoded.comments.is_empty());
    }

    #[test]
    fn style_archive_is_symmetrical_and_rejects_unknown_version() {
        let mut style = Style {
            font_face: vec![0xd800, 32, 0],
            ..Style::default()
        };
        style.values.antialias_mode = -1;
        style.values.text_color = u32::MAX;
        style.values.font_point = -12;
        style.values.reserve_mark_space = true;
        let payload = style.encode_archive();
        let decoded = Style::decode_archive(&payload).unwrap();
        style.values.reserve_mark_space = false;
        assert_eq!(style, decoded);
        assert_eq!(payload, decoded.encode_archive());
        let mut bad = payload;
        let version = "22 serialization::archive ".encode_utf16().count();
        bad[version..version + 2].copy_from_slice(&[u16::from(b'9'), u16::from(b'9')]);
        assert_eq!(
            Style::decode_archive(&bad),
            Err(ArchiveError::UnsupportedVersion(99))
        );
    }
}
