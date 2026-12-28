//! Rabbit-only experimental configuration via the same API as Settings.
use clap::{Subcommand, ValueEnum};
use std::io::Write;
use weasel_config::{Config, RenderBackend, VelloGpuBackend};

#[derive(Subcommand)]
pub(super) enum Experimental {
    /// Query or change the independent-rendering preference.
    #[cfg(feature = "independent-rendering-settings")]
    IndependentRendering {
        #[command(subcommand)]
        command: IndependentCommand,
    },
    /// Query or change the renderer-owned candidate window.
    #[cfg(feature = "independent-rendering-settings")]
    RendererOwnedPresentation {
        #[command(subcommand)]
        command: IndependentCommand,
    },
    /// Disable fallback in independent mode for diagnostics and benchmarking.
    #[cfg(feature = "independent-rendering-settings")]
    DisableRenderFallback {
        #[command(subcommand)]
        command: IndependentCommand,
    },
    /// Query or select the dedicated renderer process priority.
    #[cfg(feature = "independent-rendering-settings")]
    RendererPriority {
        #[command(subcommand)]
        command: PriorityCommand,
    },
    /// Print the actual last-presented renderer and any fallback reason.
    Status,
    /// Query or select the candidate-window renderer.
    RenderBackend {
        #[command(subcommand)]
        command: BackendCommand,
    },
    /// Query or select the device initialization order for independent Direct2D.
    #[cfg(feature = "independent-rendering-settings")]
    D2dDevicePreference {
        #[command(subcommand)]
        command: D2dCommand,
    },
    /// Query or select the GPU API used by Vello.
    VelloGpuBackend {
        #[command(subcommand)]
        command: GpuCommand,
    },
}

#[cfg(feature = "independent-rendering-settings")]
#[derive(Subcommand)]
pub(super) enum IndependentCommand {
    Get,
    Set {
        #[arg(action = clap::ArgAction::Set)]
        enabled: bool,
    },
}
#[cfg(feature = "independent-rendering-settings")]
#[derive(Subcommand)]
pub(super) enum D2dCommand {
    Get,
    Set {
        #[arg(value_enum)]
        preference: D2dValue,
    },
}
#[cfg(feature = "independent-rendering-settings")]
#[derive(Clone, Copy, ValueEnum)]
pub(super) enum D2dValue {
    GpuFirst,
    CpuFirst,
}
#[cfg(feature = "independent-rendering-settings")]
#[derive(Subcommand)]
pub(super) enum PriorityCommand {
    Get,
    Set {
        #[arg(value_enum)]
        priority: PriorityValue,
    },
}
#[cfg(feature = "independent-rendering-settings")]
#[derive(Clone, Copy, ValueEnum)]
pub(super) enum PriorityValue {
    Normal,
    AboveNormal,
    High,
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
            #[cfg(feature = "independent-rendering-settings")]
            Self::IndependentRendering { command } => match command {
                IndependentCommand::Get => writeln!(out, "{}", config.independent_rendering()?)?,
                IndependentCommand::Set { enabled } => config.set_independent_rendering(enabled)?,
            },
            #[cfg(feature = "independent-rendering-settings")]
            Self::RendererOwnedPresentation { command } => match command {
                IndependentCommand::Get => writeln!(
                    out,
                    "{}",
                    config.render_preferences()?.renderer_owned_presentation
                )?,
                IndependentCommand::Set { enabled } => {
                    config.set_renderer_owned_presentation(enabled)?
                }
            },
            #[cfg(feature = "independent-rendering-settings")]
            Self::DisableRenderFallback { command } => match command {
                IndependentCommand::Get => writeln!(out, "{}", config.disable_render_fallback()?)?,
                IndependentCommand::Set { enabled } => {
                    config.set_disable_render_fallback(enabled)?
                }
            },
            #[cfg(feature = "independent-rendering-settings")]
            Self::D2dDevicePreference { command } => match command {
                D2dCommand::Get => {
                    writeln!(out, "{}", config.d2d_device_preference()?.as_config())?
                }
                D2dCommand::Set { preference } => {
                    config.set_d2d_device_preference(match preference {
                        D2dValue::GpuFirst => weasel_config::D2dDevicePreference::GpuFirst,
                        D2dValue::CpuFirst => weasel_config::D2dDevicePreference::CpuFirst,
                    })?
                }
            },
            #[cfg(feature = "independent-rendering-settings")]
            Self::RendererPriority { command } => match command {
                PriorityCommand::Get => {
                    writeln!(out, "{}", config.renderer_priority()?.as_config())?
                }
                PriorityCommand::Set { priority } => {
                    config.set_renderer_priority(match priority {
                        PriorityValue::Normal => weasel_config::RendererPriority::Normal,
                        PriorityValue::AboveNormal => weasel_config::RendererPriority::AboveNormal,
                        PriorityValue::High => weasel_config::RendererPriority::High,
                    })?
                }
            },
            Self::Status => match config.render_status()? {
                Some(status) => {
                    writeln!(out, "{}", status.kind.as_str())?;
                    if let Some(device) = status.drawing_device {
                        writeln!(out, "drawing_device={}", device.as_str())?;
                    }
                    if let Some(priority) = status.process_priority {
                        writeln!(out, "renderer_priority={priority}")?;
                    }
                    if !status.detail.is_empty() {
                        writeln!(out, "{}", status.detail)?;
                    }
                }
                None => writeln!(out, "unavailable")?,
            },
            Self::RenderBackend {
                command: BackendCommand::Get,
            } => writeln!(out, "{}", config.render_backend()?.as_config())?,
            Self::RenderBackend {
                command: BackendCommand::Set { backend },
            } => {
                let backend = RenderBackend::from(backend);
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
    fn independent_rendering_command_matches_feature() {
        for value in ["true", "false"] {
            assert_eq!(
                Cli::try_parse_from([
                    "weasel-config",
                    "experimental",
                    "independent-rendering",
                    "set",
                    value
                ])
                .is_ok(),
                cfg!(feature = "independent-rendering-settings")
            );
        }
        assert!(
            Cli::try_parse_from([
                "weasel-config",
                "experimental",
                "independent-rendering",
                "set",
                "other"
            ])
            .is_err()
        );
    }

    #[test]
    fn renderer_owned_presentation_command_matches_feature() {
        let prefix = [
            "weasel-config",
            "experimental",
            "renderer-owned-presentation",
        ];
        assert_eq!(
            Cli::try_parse_from(prefix.into_iter().chain(["get"])).is_ok(),
            cfg!(feature = "independent-rendering-settings")
        );
        for value in ["true", "false"] {
            assert_eq!(
                Cli::try_parse_from(prefix.into_iter().chain(["set", value])).is_ok(),
                cfg!(feature = "independent-rendering-settings")
            );
        }
        assert!(Cli::try_parse_from(prefix.into_iter().chain(["set", "other"])).is_err());
    }

    #[test]
    fn disable_render_fallback_command_matches_feature() {
        let parse = |value| {
            Cli::try_parse_from([
                "weasel-config",
                "experimental",
                "disable-render-fallback",
                "set",
                value,
            ])
        };
        assert_eq!(
            parse("true").is_ok(),
            cfg!(feature = "independent-rendering-settings")
        );
        assert_eq!(
            parse("false").is_ok(),
            cfg!(feature = "independent-rendering-settings")
        );
        assert!(parse("other").is_err());
    }

    #[test]
    fn d2d_device_preference_command_matches_feature() {
        for value in ["gpu-first", "cpu-first"] {
            assert_eq!(
                Cli::try_parse_from([
                    "weasel-config",
                    "experimental",
                    "d2d-device-preference",
                    "set",
                    value
                ])
                .is_ok(),
                cfg!(feature = "independent-rendering-settings")
            );
        }
        assert!(
            Cli::try_parse_from([
                "weasel-config",
                "experimental",
                "d2d-device-preference",
                "set",
                "vulkan"
            ])
            .is_err()
        );
    }
    #[test]
    fn renderer_priority_command_matches_feature() {
        let parse = |value| {
            Cli::try_parse_from([
                "weasel-config",
                "experimental",
                "renderer-priority",
                "set",
                value,
            ])
        };
        for value in ["normal", "above-normal", "high"] {
            assert_eq!(
                parse(value).is_ok(),
                cfg!(feature = "independent-rendering-settings")
            );
        }
        assert!(parse("realtime").is_err());
    }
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
