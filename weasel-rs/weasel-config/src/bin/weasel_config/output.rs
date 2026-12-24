//! Shared terminal table and TSV formatting.

use std::io::{self, Write};

use unicode_width::UnicodeWidthStr;

#[derive(Clone, Copy)]
pub(super) enum ListFormat {
    Columns,
    Tsv,
}

pub(super) fn write_named_list(
    out: &mut impl Write,
    rows: &[(String, String)],
    format: ListFormat,
) -> io::Result<()> {
    if matches!(format, ListFormat::Tsv) {
        for (id, name) in rows {
            writeln!(out, "{id}\t{name}")?;
        }
        return Ok(());
    }

    // Terminal tab stops depend on the current column. Pad by displayed
    // Unicode width so the name starts in the same column for every ID.
    let width = rows.iter().map(|(id, _)| id.width()).max().unwrap_or(0);
    for (id, name) in rows {
        let padding = width - id.width() + 2;
        writeln!(out, "{id}{:padding$}{name}", "")?;
    }
    Ok(())
}

pub(super) fn escape_tsv_value(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('\r', "\\r")
        .replace('\n', "\\n")
        .replace('\t', "\\t")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_lists_align_display_width_without_changing_tsv() {
        let rows = [
            ("ink".into(), "墨池".into()),
            ("小狼".into(), "Example".into()),
            ("win11_dark".into(), "Win11 暗色".into()),
        ];
        let mut columns = Vec::new();
        write_named_list(&mut columns, &rows, ListFormat::Columns).unwrap();
        assert_eq!(
            String::from_utf8(columns).unwrap(),
            "ink         墨池\n小狼        Example\nwin11_dark  Win11 暗色\n"
        );
        let mut tsv = Vec::new();
        write_named_list(&mut tsv, &rows, ListFormat::Tsv).unwrap();
        assert_eq!(
            String::from_utf8(tsv).unwrap(),
            "ink\t墨池\n小狼\tExample\nwin11_dark\tWin11 暗色\n"
        );
    }
}
