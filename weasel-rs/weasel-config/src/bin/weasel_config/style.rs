//! Validation and editing of global candidate-window style values.

use std::collections::BTreeMap;
use std::io::{self, Write};

use clap::Subcommand;
use weasel_config::{Config, style_fields};

use super::{
    Result,
    output::{ListFormat, escape_tsv_value, write_named_list},
};

#[derive(Subcommand)]
pub(super) enum Style {
    /// List all supported global style fields and configured values.
    List,
    /// Print a single global style field.
    Get {
        #[arg(value_parser = parse_style_key)]
        key: String,
    },
    /// Set one global style field and redeploy.
    Set {
        #[arg(value_parser = parse_style_key)]
        key: String,
        #[arg(allow_hyphen_values = true)]
        value: String,
    },
}

fn parse_style_key(key: &str) -> std::result::Result<String, String> {
    if style_fields().any(|field| field.key == key) {
        Ok(key.to_owned())
    } else {
        Err(format!("unknown global style field: {key}"))
    }
}

impl Style {
    pub(super) fn execute(
        self,
        config: Config,
        out: &mut impl Write,
        format: ListFormat,
    ) -> Result<()> {
        match self {
            Style::List => write_style_values(out, &config.edit_global_style()?.values, format)?,
            Style::Get { key } => {
                let edit = config.edit_global_style()?;
                writeln!(out, "{}", style_value(&edit.values, &key)?)?;
            }
            Style::Set { key, value } => {
                // Validate before reading the profile or acquiring its locks.
                let draft = style_patch(key, value)?;
                let edit = config.edit_global_style()?;
                config.apply_global_style(&edit, &draft)?;
            }
        }
        Ok(())
    }
}

fn style_value<'a>(values: &'a BTreeMap<String, Option<String>>, key: &str) -> Result<&'a str> {
    Ok(values
        .get(key)
        .ok_or_else(|| format!("unknown global style field: {key}"))?
        .as_deref()
        .unwrap_or("(inherited)"))
}

fn write_style_values(
    out: &mut impl Write,
    values: &BTreeMap<String, Option<String>>,
    format: ListFormat,
) -> io::Result<()> {
    let rows = values
        .iter()
        .map(|(key, value)| {
            let value = value.as_deref().unwrap_or("(inherited)");
            let value = if matches!(format, ListFormat::Tsv) {
                escape_tsv_value(value)
            } else {
                value.to_owned()
            };
            (key.clone(), value)
        })
        .collect::<Vec<_>>();
    write_named_list(out, &rows, format)
}

fn style_patch(key: String, value: String) -> Result<BTreeMap<String, String>> {
    let field = style_fields()
        .find(|field| field.key == key)
        .ok_or_else(|| format!("unknown global style field: {key}"))?;
    if !field.valid(&value) {
        return Err(format!("invalid value for {key}").into());
    }
    Ok(BTreeMap::from([(key, value)]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Action, Cli};
    use clap::Parser;

    #[test]
    fn style_commands_accept_only_one_supported_field() {
        let cli =
            Cli::try_parse_from(["weasel-config", "style", "set", "style/layout/border", "-1"])
                .unwrap();
        assert!(matches!(cli.command,
            Action::Style { command: Style::Set { key, value } }
                if key == "style/layout/border" && value == "-1"));
        assert!(
            Cli::try_parse_from(["weasel-config", "style", "get", "style/color_scheme"]).is_err()
        );
        assert!(
            Cli::try_parse_from([
                "weasel-config",
                "style",
                "set",
                "style/font_point",
                "12",
                "style/mark_text",
                "x"
            ])
            .is_err()
        );
        assert!(Cli::try_parse_from(["weasel-config", "style", "list"]).is_ok());
        assert!(Cli::try_parse_from(["weasel-config", "style", "get", "style/font_point"]).is_ok());
        assert!(style_patch("style/inline_preedit".into(), "true".into()).is_ok());
        assert!(style_patch("style/inline_preedit".into(), "yes".into()).is_err());
        assert!(style_patch("style/font_point".into(), "257".into()).is_err());
        assert!(style_patch("style/label_format".into(), "%n".into()).is_err());
        assert!(style_patch("style/color_scheme".into(), "paper".into()).is_err());
    }

    #[test]
    fn style_output_is_sorted_and_preserves_values() {
        let values = BTreeMap::from([
            ("style/mark_text".into(), Some("a\tb\nc\\d".into())),
            ("style/font_point".into(), None),
            ("style/font_face".into(), Some("Microsoft YaHei".into())),
        ]);
        assert_eq!(
            style_value(&values, "style/font_point").unwrap(),
            "(inherited)"
        );
        assert_eq!(
            style_value(&values, "style/font_face").unwrap(),
            "Microsoft YaHei"
        );
        assert!(style_value(&values, "missing").is_err());
        let mut output = Vec::new();
        write_style_values(&mut output, &values, ListFormat::Tsv).unwrap();
        assert_eq!(
            String::from_utf8(output).unwrap(),
            "style/font_face\tMicrosoft YaHei\nstyle/font_point\t(inherited)\nstyle/mark_text\ta\\tb\\nc\\\\d\n"
        );
    }
}
