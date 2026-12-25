//! Rabbit-only experimental configuration via the same API as Settings.
use clap::{Subcommand, ValueEnum};
use std::{io, io::Write};
use weasel_config::{Config, RenderBackend, VelloGpuBackend};

#[derive(Subcommand)]
pub(super) enum Experimental {
    /// Query or select the candidate-window renderer.
    RenderBackend {
        #[command(subcommand)]
        command: BackendCommand,
    },
    /// Query or select the GPU API used by Vello.
    VelloGpuBackend {
        #[command(subcommand)]
        command: GpuCommand,
    },
}

#[derive(Subcommand)]
pub(super) enum GpuCommand {
    /// Print the configured GPU API (auto, dx12, vulkan).
    Get,
    /// Save the GPU API preference and redeploy frontend configuration.
    Set {
        #[arg(value_enum)]
        backend: GpuValue,
    },
}
#[derive(Clone, Copy, ValueEnum)]
pub(super) enum GpuValue {
    Auto,
    Dx12,
    Vulkan,
}
impl From<GpuValue> for VelloGpuBackend {
    fn from(value: GpuValue) -> Self {
        match value {
            GpuValue::Auto => Self::Auto,
            GpuValue::Dx12 => Self::Dx12,
            GpuValue::Vulkan => Self::Vulkan,
        }
    }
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
            Self::VelloGpuBackend {
                command: GpuCommand::Get,
            } => {
                writeln!(out, "{}", config.vello_gpu_backend()?.as_config())?;
            }
            Self::VelloGpuBackend {
                command: GpuCommand::Set { backend },
            } => {
                if !cfg!(feature = "vello-settings") {
                    return Err(io::Error::new(
                        io::ErrorKind::Unsupported,
                        "Vello is not included in this build",
                    )
                    .into());
                }
                config.set_vello_gpu_backend(backend.into())?;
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
    fn gpu_backend_uses_closed_enum() {
        for name in ["auto", "dx12", "vulkan"] {
            let cli = Cli::try_parse_from([
                "weasel-config",
                "experimental",
                "vello-gpu-backend",
                "set",
                name,
            ])
            .unwrap();
            assert!(matches!(
                cli.command,
                Action::Experimental {
                    command: Experimental::VelloGpuBackend {
                        command: GpuCommand::Set { .. }
                    }
                }
            ));
        }
        assert!(
            Cli::try_parse_from([
                "weasel-config",
                "experimental",
                "vello-gpu-backend",
                "set",
                "opengl"
            ])
            .is_err()
        );
        assert!(
            Cli::try_parse_from(["weasel-config", "experimental", "vello-gpu-backend", "get"])
                .is_ok()
        );
    }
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
