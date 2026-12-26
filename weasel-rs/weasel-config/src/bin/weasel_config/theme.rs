//! Candidate panel presets and per-preset color editing.

use std::collections::BTreeMap;
use std::io::{self, Write};

use clap::{Subcommand, ValueEnum};
use weasel_config::{Config, ThemeEdit, ThemeSlot, color_keys};

use super::{
    Result,
    output::{ListFormat, write_named_list},
};

#[derive(Subcommand)]
pub(super) enum Theme {
    /// List available theme IDs and names.
    List,
    /// Show the configured global light and dark presets.
    Show,
    /// Change one preset without modifying the other.
    Set { mode: ThemeMode, id: String },
    /// Inspect or change individual color fields in an existing preset.
    Color {
        #[command(subcommand)]
        command: ThemeColor,
    },
}

#[derive(Subcommand)]
pub(super) enum ThemeColor {
    /// List configured color values and the preset's channel order.
    List { id: String },
    /// Print one configured color value, or (inherited) if absent.
    Get {
        id: String,
        #[arg(value_parser = parse_color_key)]
        key: String,
    },
    /// Set one color using the preset's channel order or a system.* color.
    Set {
        id: String,
        #[arg(value_parser = parse_color_key)]
        key: String,
        value: String,
    },
}

fn parse_color_key(key: &str) -> std::result::Result<String, String> {
    if color_keys().any(|allowed| allowed == key) {
        Ok(key.to_owned())
    } else {
        Err(format!("unknown preset color field: {key}"))
    }
}

#[derive(Clone, Copy, ValueEnum)]
pub(super) enum ThemeMode {
    Light,
    Dark,
}

impl Theme {
    pub(super) fn execute(
        self,
        config: Config,
        out: &mut impl Write,
        format: ListFormat,
    ) -> Result<()> {
        match self {
            Theme::List => write_named_list(out, &config.themes()?.available, format)?,
            Theme::Show => {
                let themes = config.themes()?;
                writeln!(
                    out,
                    "light\t{}",
                    themes.light.as_deref().unwrap_or("(unset)")
                )?;
                writeln!(
                    out,
                    "dark\t{}",
                    themes.dark.as_deref().unwrap_or("(inherits light)")
                )?;
            }
            Theme::Set { mode, id } => config.set_theme(
                match mode {
                    ThemeMode::Light => ThemeSlot::Light,
                    ThemeMode::Dark => ThemeSlot::Dark,
                },
                &id,
            )?,
            Theme::Color { command } => match command {
                ThemeColor::List { id } => {
                    write_theme_colors(out, &config.edit_theme(&id)?, format)?
                }
                ThemeColor::Get { id, key } => {
                    let edit = config.edit_theme(&id)?;
                    writeln!(out, "{}", color_value(&edit, &key)?)?;
                }
                ThemeColor::Set { id, key, value } => {
                    let edit = config.edit_theme(&id)?;
                    let draft = BTreeMap::from([(key, value)]);
                    // Same validation/version checks and maintenance transaction
                    // as the GUI. Nothing is opened for rendering.
                    config.apply_theme_colors(&edit, &draft)?;
                }
            },
        }
        Ok(())
    }
}

fn color_value<'a>(edit: &'a ThemeEdit, key: &str) -> Result<&'a str> {
    Ok(edit
        .colors
        .iter()
        .find(|color| color.key == key)
        .ok_or_else(|| format!("unknown preset color field: {key}"))?
        .value
        .as_deref()
        .unwrap_or("(inherited)"))
}

fn write_theme_colors(
    out: &mut impl Write,
    edit: &ThemeEdit,
    format: ListFormat,
) -> io::Result<()> {
    let mut rows = vec![(
        "color_format".into(),
        format!("{:?}", edit.format).to_ascii_uppercase(),
    )];
    rows.extend(edit.colors.iter().map(|color| {
        (
            color.key.clone(),
            color.value.clone().unwrap_or_else(|| "(inherited)".into()),
        )
    }));
    write_named_list(out, &rows, format)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Action, Cli};
    use clap::Parser;

    #[test]
    fn preset_color_commands_keep_single_field_semantics() {
        let cli = Cli::try_parse_from([
            "weasel-config",
            "theme",
            "color",
            "set",
            "paper",
            "back_color",
            "system.accent",
        ])
        .unwrap();
        assert!(
            matches!(cli.command, Action::Theme { command: Theme::Color { command: ThemeColor::Set { id, key, value } } } if id == "paper" && key == "back_color" && value == "system.accent")
        );
        assert!(
            Cli::try_parse_from([
                "weasel-config",
                "theme",
                "color",
                "set",
                "paper",
                "style/font_point",
                "12"
            ])
            .is_err()
        );
        assert!(
            Cli::try_parse_from([
                "weasel-config",
                "theme",
                "color",
                "set",
                "paper",
                "back_color",
                "0x123456",
                "text_color",
                "0xABCDEF"
            ])
            .is_err()
        );
        let cli = Cli::try_parse_from([
            "weasel-config",
            "theme",
            "color",
            "get",
            "paper",
            "back_color",
        ])
        .unwrap();
        assert!(matches!(
            cli.command,
            Action::Theme {
                command: Theme::Color {
                    command: ThemeColor::Get { .. }
                }
            }
        ));
        let cli =
            Cli::try_parse_from(["weasel-config", "theme", "color", "list", "paper"]).unwrap();
        assert!(matches!(
            cli.command,
            Action::Theme {
                command: Theme::Color {
                    command: ThemeColor::List { .. }
                }
            }
        ));
    }

    #[test]
    fn color_list_distinguishes_inherited_and_dynamic_values() {
        let edit = ThemeEdit {
            rabbit_available: true,
            id: "paper".into(),
            name: "Paper".into(),
            format: weasel_core::ColorFormat::Rgba,
            colors: vec![
                weasel_config::ThemeColorValue {
                    key: "back_color".into(),
                    value: Some("system.background".into()),
                },
                weasel_config::ThemeColorValue {
                    key: "text_color".into(),
                    value: None,
                },
            ],
            preview: weasel_config::PreviewSnapshot::default(),
        };
        assert_eq!(
            color_value(&edit, "back_color").unwrap(),
            "system.background"
        );
        assert_eq!(color_value(&edit, "text_color").unwrap(), "(inherited)");
        assert!(color_value(&edit, "missing").is_err());
        let mut output = Vec::new();
        write_theme_colors(&mut output, &edit, ListFormat::Tsv).unwrap();
        assert_eq!(
            String::from_utf8(output).unwrap(),
            "color_format\tRGBA\nback_color\tsystem.background\ntext_color\t(inherited)\n"
        );
    }
}
