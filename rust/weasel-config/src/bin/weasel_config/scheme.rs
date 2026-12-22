//! Input scheme selection and switcher metadata.

use std::io::Write;

use clap::Subcommand;
use weasel_config::{Config, SwitcherDetails};

use super::{
    Result,
    output::{ListFormat, escape_tsv_value, write_named_list},
};

#[derive(Subcommand)]
pub(super) enum Schemes {
    /// List installed scheme IDs and names.
    List,
    /// Print enabled scheme IDs in switcher order.
    Selected,
    /// Show an installed scheme's name, enabled state, author and description.
    Show { id: String },
    /// Show the configured scheme-switcher shortcuts.
    Hotkeys,
    /// Replace the enabled list, in this order, and deploy the workspace.
    Set {
        #[arg(required = true, num_args = 1..)]
        ids: Vec<String>,
    },
}

impl Schemes {
    pub(super) fn execute(
        self,
        config: Config,
        out: &mut impl Write,
        format: ListFormat,
    ) -> Result<()> {
        match self {
            Schemes::List => {
                let rows = config
                    .schemes()?
                    .available
                    .into_iter()
                    .map(|schema| (schema.id, schema.name))
                    .collect::<Vec<_>>();
                write_named_list(out, &rows, format)?;
            }
            Schemes::Selected => {
                for id in config.schemes()?.enabled {
                    writeln!(out, "{id}")?;
                }
            }
            Schemes::Show { id } => {
                write_scheme_details(out, &config.switcher_details()?, &id, format)?;
            }
            Schemes::Hotkeys => {
                let details = config.switcher_details()?;
                writeln!(
                    out,
                    "{}",
                    details.hotkeys.as_deref().unwrap_or("(not configured)")
                )?;
            }
            Schemes::Set { ids } => config.set_schemes(&ids)?,
        }
        Ok(())
    }
}

fn write_scheme_details(
    out: &mut impl Write,
    details: &SwitcherDetails,
    id: &str,
    format: ListFormat,
) -> Result<()> {
    let entry = details
        .available
        .iter()
        .find(|entry| entry.schema.id == id)
        .ok_or_else(|| format!("unknown scheme: {id}"))?;
    let mut rows = vec![
        ("id".into(), entry.schema.id.clone()),
        ("name".into(), entry.schema.name.clone()),
        (
            "enabled".into(),
            details
                .enabled
                .iter()
                .any(|enabled| enabled == id)
                .to_string(),
        ),
        (
            "author".into(),
            entry
                .author
                .clone()
                .unwrap_or_else(|| "(not provided)".into()),
        ),
        (
            "description".into(),
            entry
                .description
                .clone()
                .unwrap_or_else(|| "(not provided)".into()),
        ),
    ];
    // Metadata can contain multiple authors or paragraphs. Preserve a single
    // record per TSV row without losing those original line breaks.
    if matches!(format, ListFormat::Tsv) {
        for (_, value) in &mut rows {
            *value = escape_tsv_value(value);
        }
    }
    write_named_list(out, &rows, format)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Action, Cli};
    use clap::Parser;

    #[test]
    fn scheme_info_and_hotkey_commands_parse() {
        let cli = Cli::try_parse_from(["weasel-config", "schema", "show", "luna_pinyin"]).unwrap();
        assert!(
            matches!(cli.command, Action::Schema { command: Schemes::Show { id } } if id == "luna_pinyin")
        );
        let cli = Cli::try_parse_from(["weasel-config", "schema", "hotkeys"]).unwrap();
        assert!(matches!(
            cli.command,
            Action::Schema {
                command: Schemes::Hotkeys
            }
        ));
    }

    #[test]
    fn scheme_detail_rows_preserve_multiline_metadata_in_tsv() {
        let details = SwitcherDetails {
            available: vec![rime_api::SchemaDetails {
                schema: weasel_config::Schema {
                    id: "test".into(),
                    name: "Test".into(),
                },
                author: Some("Author A\nAuthor B".into()),
                description: Some("Line 1\nLine 2\tTabbed".into()),
            }],
            enabled: vec!["test".into()],
            hotkeys: Some("F4".into()),
        };
        let mut output = Vec::new();
        write_scheme_details(&mut output, &details, "test", ListFormat::Tsv).unwrap();
        let output = String::from_utf8(output).unwrap();
        assert!(output.contains("enabled\ttrue\n"));
        assert!(output.contains("author\tAuthor A\\nAuthor B\n"));
        assert!(output.contains("description\tLine 1\\nLine 2\\tTabbed\n"));
        assert!(
            write_scheme_details(&mut Vec::new(), &details, "missing", ListFormat::Tsv).is_err()
        );
    }
}
