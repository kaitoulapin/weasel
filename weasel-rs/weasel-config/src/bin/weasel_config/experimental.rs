//! Rabbit-only experimental configuration via the same API as Settings.
use clap::{Subcommand, ValueEnum};
use std::{io, io::Write};
use weasel_config::{Config, RenderBackend};

#[derive(Subcommand)]
pub(super) enum Experimental {
    /// Query or select the candidate-window renderer.
    RenderBackend {
        #[command(subcommand)]
        command: BackendCommand,
    },
}

#[derive(Subcommand)]
pub(super) enum BackendCommand {
    /// Print the configured backend (d2d or vello).
    Get,
    /// Save the preference and redeploy frontend configuration.
    Set {
        #[arg(value_enum)]
        backend: BackendValue,
    },
}

#[derive(Clone, Copy, ValueEnum)]
pub(super) enum BackendValue {
    D2d,
    Vello,
}

impl From<BackendValue> for RenderBackend {
    fn from(value: BackendValue) -> Self {
        match value {
            BackendValue::D2d => Self::D2d,
            BackendValue::Vello => Self::Vello,
        }
    }
}

impl Experimental {
    pub(super) fn execute(self, config: Config, out: &mut impl Write) -> super::Result<()> {
        match self {
            Self::RenderBackend {
                command: BackendCommand::Get,
            } => writeln!(out, "{}", config.render_backend()?.as_config())?,
            Self::RenderBackend {
                command: BackendCommand::Set { backend },
            } => {
                let backend = RenderBackend::from(backend);
                if backend == RenderBackend::Vello && !cfg!(feature = "vello-settings") {
                    return Err(io::Error::new(
                        io::ErrorKind::Unsupported,
                        "Vello is not included in this build",
                    )
                    .into());
                }
                config.set_render_backend(backend)?;
            }
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Action, Cli};
    use clap::Parser;

    #[test]
    fn experimental_backend_uses_closed_enum() {
        for name in ["d2d", "vello"] {
            let cli = Cli::try_parse_from([
                "weasel-config",
                "experimental",
                "render-backend",
                "set",
                name,
            ])
            .unwrap();
            assert!(matches!(
                cli.command,
                Action::Experimental {
                    command: Experimental::RenderBackend {
                        command: BackendCommand::Set { .. }
                    }
                }
            ));
        }
        assert!(
            Cli::try_parse_from([
                "weasel-config",
                "experimental",
                "render-backend",
                "set",
                "other"
            ])
            .is_err()
        );
        assert!(
            Cli::try_parse_from(["weasel-config", "experimental", "render-backend", "get"]).is_ok()
        );
    }
}
