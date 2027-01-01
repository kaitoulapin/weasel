use std::{
    fs, io,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
};

use thiserror::Error;
use weasel_ipc::client::current_user_pipe_name;

use crate::deployer::{
    self, configuration,
    maintenance::Maintenance,
    process::Exclusive,
    profile::{Profile, program_dir, user_dir},
};

mod folders;

pub use crate::deployer::configuration::{ThemeSlot, Themes};
pub use folders::Folder;
pub use rime_api::{Schema, SchemaSelection, SwitcherDetails};

/// A configuration operation failed, or Weasel could not resume afterward.
#[derive(Debug, Error)]
pub enum Error {
    #[error("another Weasel deployer is running")]
    DeployerBusy,
    #[error("another Weasel maintenance operation is running")]
    MaintenanceBusy,
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error(transparent)]
    Rime(#[from] rime_api::errors::Error),
    #[error(transparent)]
    Clock(#[from] std::time::SystemTimeError),
    #[error("Rabbit configuration is unavailable; restore rabbit.yaml and deploy first")]
    RabbitUnavailable,
    #[error("enable independent rendering mode first")]
    IndependentRenderingDisabled,
    #[error("unknown theme {0:?}")]
    UnknownTheme(String),
    #[error("{patch} was saved, but librime reported deployment failure; check the log")]
    DeploymentFailed { patch: &'static str },
    #[error("{patch} was saved, but deployment did not apply it; redeploy to retry")]
    DeploymentNotApplied { patch: &'static str },
    #[error("could not advance the customization timestamp")]
    TimestampNotAdvanced,
    #[error("filesystem did not update the customization timestamp")]
    TimestampNotUpdated,
    #[error("librime did not start user data synchronization")]
    SyncNotStarted,
    #[error("the dictionary path is not UTF-8: {0}")]
    InvalidPath(PathBuf),
    #[error(
        "frontend configuration saved; could not reload the running frontend: {0}; restart Weasel to apply"
    )]
    RenderReload(#[source] io::Error),
    #[error("could not resume Weasel after maintenance: {0}")]
    Resume(#[source] io::Error),
    #[error("{operation}; also could not resume Weasel: {resume}")]
    OperationAndResume {
        #[source]
        operation: Box<Error>,
        resume: io::Error,
    },
}

pub type Result<T> = std::result::Result<T, Error>;

/// Synchronous, typed operations on Weasel's installed Rime profile.
///
/// Constructing this handle does not open the profile. Operations that modify
/// librime's workspace pause the server until the headless runtime is released.
/// Scheme metadata reads hold the deployer lock without pausing the server;
/// dictionary listing only reads the directory. Call from a worker.
#[derive(Clone, Copy, Default)]
pub struct Config;

impl Config {
    /// Opens a Weasel directory in File Explorer without starting librime
    /// or entering maintenance mode.
    pub fn open_folder(self, folder: Folder) -> Result<()> {
        Ok(folder.open()?)
    }
    pub fn deploy(self) -> Result<()> {
        self.run(deploy)
    }

    pub fn sync(self) -> Result<()> {
        self.run(sync_profile)
    }

    pub fn schemes(self) -> Result<SchemaSelection> {
        self.read_profile(read_schemes)
    }

    /// Reads the installed scheme metadata and switcher hotkeys without
    /// interrupting typing.
    pub fn switcher_details(self) -> Result<SwitcherDetails> {
        self.read_profile(read_switcher_details)
    }

    /// Open the bundled package selector in its own console, then reload
    /// scheme metadata. Installation does not deploy or pause the running IME.
    pub fn acquire_schemes_interactively(self) -> Result<SwitcherDetails> {
        let _exclusive = Exclusive::acquire()?.ok_or(Error::DeployerBusy)?;
        let profile = Profile::installed()?;
        let root = program_dir()?;
        let status = plum_command(&root, Path::new(profile.settings()?.user_data_dir))?.status()?;
        if !status.success() {
            return Err(io::Error::other(format!("rime-install.exe exited with {status}")).into());
        }
        read_switcher_details(&profile)
    }

    pub fn set_schemes(self, ids: &[String]) -> Result<()> {
        self.run(|profile| write_schemes(profile, ids))
    }

    /// Read merged input behavior without pausing the server.
    pub fn input_behavior(self) -> Result<crate::InputBehavior> {
        self.read_profile(crate::behavior::read)
    }

    /// Write only the selected behavior key and deploy the frontend configuration.
    pub fn set_input_behavior(self, option: crate::BehaviorOption, enabled: bool) -> Result<()> {
        self.run_frontend(|profile| crate::behavior::set(profile, option, enabled))
    }

    /// Read the real server's last rendered frame without acquiring the deployer mutex.
    pub fn render_status(self) -> Result<Option<crate::RenderStatus>> {
        Ok(weasel_platform::render_diagnostics::read(
            &crate::deployer::profile::log_dir()?,
            weasel_platform::process::session_id()?,
        )?)
    }

    pub fn render_preferences(self) -> Result<crate::RenderPreferences> {
        self.read_profile(crate::experimental::read)
    }

    pub fn independent_rendering(self) -> Result<bool> {
        self.render_preferences().map(|p| p.independent_rendering)
    }

    pub fn set_independent_rendering(self, enabled: bool) -> Result<()> {
        if !self.render_preferences()?.rabbit_available {
            return Err(Error::RabbitUnavailable);
        }
        self.run_render_preferences(|profile| {
            crate::experimental::set_independent_rendering(profile, enabled)
        })
    }

    pub fn set_renderer_owned_presentation(self, enabled: bool) -> Result<()> {
        let preferences = self.render_preferences()?;
        if !preferences.rabbit_available {
            return Err(Error::RabbitUnavailable);
        }
        if !preferences.independent_rendering {
            return Err(Error::IndependentRenderingDisabled);
        }
        self.run_render_preferences(|profile| {
            crate::experimental::set_renderer_owned_presentation(profile, enabled)
        })
    }
    pub fn disable_render_fallback(self) -> Result<bool> {
        self.render_preferences().map(|p| p.disable_render_fallback)
    }

    pub fn set_disable_render_fallback(self, disabled: bool) -> Result<()> {
        let preferences = self.render_preferences()?;
        if !preferences.rabbit_available {
            return Err(Error::RabbitUnavailable);
        }
        if !preferences.independent_rendering {
            return Err(Error::IndependentRenderingDisabled);
        }
        self.run_render_preferences(|profile| {
            crate::experimental::set_disable_render_fallback(profile, disabled)
        })
    }

    pub fn render_backend(self) -> Result<crate::RenderBackend> {
        self.render_preferences()
            .map(|preferences| preferences.renderer)
    }

    pub fn d2d_device_preference(self) -> Result<crate::D2dDevicePreference> {
        self.render_preferences().map(|p| p.d2d_device)
    }
    pub fn set_d2d_device_preference(self, preference: crate::D2dDevicePreference) -> Result<()> {
        let preferences = self.render_preferences()?;
        if !preferences.rabbit_available {
            return Err(Error::RabbitUnavailable);
        }
        if !preferences.independent_rendering {
            return Err(Error::IndependentRenderingDisabled);
        }
        self.run_render_preferences(|profile| {
            crate::experimental::set_d2d_device_preference(profile, preference)
        })
    }

    pub fn renderer_priority(self) -> Result<crate::RendererPriority> {
        self.render_preferences().map(|p| p.renderer_priority)
    }

    pub fn set_renderer_priority(self, priority: crate::RendererPriority) -> Result<()> {
        let preferences = self.render_preferences()?;
        if !preferences.rabbit_available {
            return Err(Error::RabbitUnavailable);
        }
        if !preferences.independent_rendering {
            return Err(Error::IndependentRenderingDisabled);
        }
        self.run_render_preferences(|profile| {
            crate::experimental::set_renderer_priority(profile, priority)
        })
    }

    pub fn vello_gpu_backend(self) -> Result<crate::VelloGpuBackend> {
        self.render_preferences().map(|preferences| preferences.gpu)
    }

    pub fn set_vello_gpu_backend(self, backend: crate::VelloGpuBackend) -> Result<()> {
        let preferences = self.render_preferences()?;
        if !preferences.rabbit_available {
            return Err(Error::RabbitUnavailable);
        }
        if cfg!(feature = "independent-rendering-settings") && !preferences.independent_rendering {
            return Err(Error::IndependentRenderingDisabled);
        }
        self.run_render_preferences(|profile| {
            crate::experimental::set_vello_gpu_backend(profile, backend)
        })
    }

    pub fn set_render_backend(self, backend: crate::RenderBackend) -> Result<()> {
        let preferences = self.render_preferences()?;
        if !preferences.rabbit_available {
            return Err(Error::RabbitUnavailable);
        }
        if cfg!(feature = "independent-rendering-settings")
            && backend == crate::RenderBackend::Vello
            && !preferences.independent_rendering
        {
            return Err(Error::IndependentRenderingDisabled);
        }
        self.run_render_preferences(|profile| {
            crate::experimental::set_render_backend(profile, backend)
        })
    }

    /// Read deployed theme metadata without suspending the input engine.
    pub fn themes(self) -> Result<Themes> {
        self.read_profile(read_themes)
    }

    /// Read a preset and current merged YAML without pausing the server.
    pub fn edit_theme(self, id: &str) -> Result<crate::ThemeEdit> {
        self.read_profile(|profile| crate::theme::read(profile, id))
    }

    /// Read global style fields without loading a theme or pausing input.
    pub fn edit_global_style(self) -> Result<crate::GlobalStyleEdit> {
        self.read_profile(crate::style::read)
    }

    /// Read both editing scopes under one deployer lock without pausing input.
    pub fn edit_appearance(self, id: &str) -> Result<(crate::ThemeEdit, crate::GlobalStyleEdit)> {
        self.read_profile(|profile| {
            Ok((
                crate::theme::read(profile, id)?,
                crate::style::read(profile)?,
            ))
        })
    }

    /// Apply only global style fields, never a preset color or theme selection.
    pub fn apply_global_style(
        self,
        edit: &crate::GlobalStyleEdit,
        draft: &std::collections::BTreeMap<String, String>,
    ) -> Result<()> {
        if edit.changes(draft)?.is_empty() {
            return Ok(());
        }
        self.run_frontend(|profile| crate::style::apply(profile, edit, draft))
    }
    /// Apply only the changed color keys under the selected preset.
    pub fn apply_theme_colors(
        self,
        edit: &crate::ThemeEdit,
        draft: &std::collections::BTreeMap<String, String>,
    ) -> Result<()> {
        if edit.changes(draft)?.is_empty() {
            return Ok(());
        }
        self.run_frontend(|profile| crate::theme::apply(profile, edit, draft))
    }

    pub fn set_theme(self, slot: ThemeSlot, id: &str) -> Result<()> {
        match slot {
            ThemeSlot::Light => self.set_themes(Some(id), None),
            ThemeSlot::Dark => self.set_themes(None, Some(id)),
        }
    }

    /// Applies both theme selections in one maintenance operation. A missing
    /// selection leaves that slot unchanged.
    pub fn set_themes(self, light: Option<&str>, dark: Option<&str>) -> Result<()> {
        if light.is_none() && dark.is_none() {
            return Ok(());
        }
        self.run_frontend(|profile| write_themes(profile, light, dark))
    }

    /// Lists user dictionary names without opening the databases or pausing Weasel.
    ///
    /// This is a point-in-time list. A dictionary can disappear before a later
    /// backup or export opens it under the maintenance lock.
    pub fn dictionaries(self) -> Result<Vec<String>> {
        Ok(read_dictionary_names(&user_dir()?)?)
    }

    pub fn backup(self, name: &str) -> Result<PathBuf> {
        self.run(|profile| backup_dictionary(profile, name))
    }

    pub fn restore(self, path: &Path) -> Result<()> {
        let file = utf8_path(path)?;
        self.run(|profile| restore_dictionary(profile, file))
    }

    pub fn export(self, name: &str, path: &Path) -> Result<usize> {
        let file = utf8_path(path)?;
        self.run(|profile| export_dictionary(profile, name, file))
    }

    pub fn import(self, name: &str, path: &Path) -> Result<usize> {
        let file = utf8_path(path)?;
        self.run(|profile| import_dictionary(profile, name, file))
    }

    // Levers' switcher load only reads configuration files. Holding the
    // deployer lock prevents a concurrent Weasel deployment from rewriting them.
    fn read_profile<T>(self, operation: impl FnOnce(&Profile) -> Result<T>) -> Result<T> {
        let _exclusive = Exclusive::acquire()?.ok_or(Error::DeployerBusy)?;
        operation(&Profile::installed()?)
    }

    /// Recompile a manually edited frontend without entering engine maintenance.
    pub fn reload_frontend(self) -> Result<()> {
        self.run_frontend(|profile| {
            let paths = profile.settings()?;
            crate::frontend_snapshot::FrontendSnapshot::compile(
                Path::new(paths.shared_data_dir),
                Path::new(paths.user_data_dir),
            )?
            .publish_legacy(Path::new(paths.user_data_dir))?;
            Ok(())
        })
    }

    fn run_frontend(self, operation: impl FnOnce(&Profile) -> Result<()>) -> Result<()> {
        use weasel_ipc::{Command, RequestHeader, client::HeaderClient};
        let _exclusive = Exclusive::acquire()?.ok_or(Error::DeployerBusy)?;
        let profile = Profile::installed()?;
        operation(&profile)?;
        let name = current_user_pipe_name()?;
        let mut client =
            match HeaderClient::connect_with_timeout(&name, std::time::Duration::from_secs(3)) {
                Ok(client) => client,
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
                Err(error) => return Err(Error::RenderReload(error)),
            };
        let result = client
            .send(RequestHeader::new(Command::ReloadFrontendConfig, 0, 0))
            .map_err(Error::RenderReload)?;
        if result.0 != 1 {
            return Err(Error::RenderReload(io::Error::other(
                "frontend reload not acknowledged",
            )));
        }
        Ok(())
    }

    fn run_render_preferences(self, operation: impl FnOnce(&Profile) -> Result<()>) -> Result<()> {
        use weasel_ipc::{Command, RequestHeader, client::HeaderClient};

        // Serialize with full deployment, but do not enter the Rime maintenance
        // mutex or stop the input engine. The headless compiler owns only Rabbit.
        let _exclusive = Exclusive::acquire()?.ok_or(Error::DeployerBusy)?;
        let profile = Profile::installed()?;
        operation(&profile)?;
        let preferences = crate::experimental::read(&profile)?;
        let mode = if cfg!(feature = "independent-rendering-settings")
            && preferences.independent_rendering
        {
            weasel_core::render_backend::with_renderer_owned_mode(
                weasel_core::render_backend::independent_render_mode(
                    preferences.renderer,
                    preferences.gpu,
                    preferences.d2d_device,
                    preferences.disable_render_fallback,
                ),
                preferences.renderer_owned_presentation,
            )
        } else {
            0
        };
        let expected = u32::from(mode) | (u32::from(preferences.renderer_priority as u8) << 8);
        let name = current_user_pipe_name()?;
        let mut client =
            match HeaderClient::connect_with_timeout(&name, std::time::Duration::from_secs(3)) {
                Ok(client) => client,
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
                Err(error) => return Err(Error::RenderReload(error)),
            };
        let result = client
            .send(RequestHeader::new(
                Command::ReloadRenderPreferences,
                expected,
                0,
            ))
            .map_err(Error::RenderReload)?;
        if result.0 != 1 {
            return Err(Error::RenderReload(io::Error::other(
                "frontend reload not acknowledged",
            )));
        }
        Ok(())
    }

    fn run<T>(self, operation: impl FnOnce(&Profile) -> Result<T>) -> Result<T> {
        let _exclusive = Exclusive::acquire()?.ok_or(Error::DeployerBusy)?;
        let profile = Profile::installed()?;
        let maintenance =
            Maintenance::acquire(current_user_pipe_name()?)?.ok_or(Error::MaintenanceBusy)?;
        with_maintenance(maintenance, || operation(&profile))
    }
}

fn read_dictionary_names(dir: &Path) -> io::Result<Vec<String>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    // Match the bundled librime `userdb` backend: only top-level names with
    // this exact suffix, regardless of entry type. No database I/O is needed.
    const SUFFIX: &str = ".userdb";
    let mut names = Vec::new();
    for entry in entries {
        let name = entry?.file_name();
        if !name.as_encoded_bytes().ends_with(SUFFIX.as_bytes()) {
            continue;
        }
        let name = name.to_str().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "user dictionary name is not Unicode",
            )
        })?;
        if let Some(name) = name.strip_suffix(SUFFIX) {
            names.push(name.to_owned());
        }
    }
    names.sort_unstable();
    Ok(names)
}

fn with_maintenance<T>(
    mut maintenance: Maintenance,
    operation: impl FnOnce() -> Result<T>,
) -> Result<T> {
    // Even a failed ENTER may have reached the server. Always attempt to
    // resume, and keep cleanup errors alongside any original failure.
    let result = maintenance
        .enter(false)
        .map_err(Error::from)
        .and_then(|()| operation());
    match (result, maintenance.finish()) {
        (Ok(value), Ok(())) => Ok(value),
        (Err(error), Ok(())) => Err(error),
        (Ok(_), Err(error)) => Err(Error::Resume(error)),
        (Err(operation), Err(resume)) => Err(Error::OperationAndResume {
            operation: Box::new(operation),
            resume,
        }),
    }
}

fn utf8_path(path: &Path) -> Result<&str> {
    path.to_str()
        .ok_or_else(|| Error::InvalidPath(path.to_owned()))
}

fn deploy(profile: &Profile) -> Result<()> {
    deployer::deploy_workspace(&mut deployer::open(profile.settings()?)?, profile)?;
    Ok(())
}

fn sync_profile(profile: &Profile) -> Result<()> {
    let mut runtime = deployer::open(profile.settings()?)?;
    if !deployer::sync_user_data(&mut runtime)? {
        return Err(Error::SyncNotStarted);
    }
    Ok(())
}

fn backup_dictionary(profile: &Profile, name: &str) -> Result<PathBuf> {
    Ok(deployer::backup_user_dictionary(profile.settings()?, name)?)
}

fn restore_dictionary(profile: &Profile, file: &str) -> Result<()> {
    deployer::open_for_dictionary(profile.settings()?)?.restore_user_dictionary(file)?;
    Ok(())
}

fn export_dictionary(profile: &Profile, name: &str, file: &str) -> Result<usize> {
    Ok(deployer::open_for_dictionary(profile.settings()?)?.export_user_dictionary(name, file)?)
}

fn import_dictionary(profile: &Profile, name: &str, file: &str) -> Result<usize> {
    Ok(deployer::open_for_dictionary(profile.settings()?)?.import_user_dictionary(name, file)?)
}

fn plum_command(root: &Path, user_dir: &Path) -> io::Result<Command> {
    use windows_sys::Win32::System::Threading::CREATE_NEW_CONSOLE;

    let installer = root.join("rime-install.exe");
    if !installer.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!(
                "Bundled scheme installer is missing: {}",
                installer.display()
            ),
        ));
    }
    // A GUI process has no console. Give the interactive selector its own
    // terminal and explicitly target the same user profile as the settings UI.
    let mut command = Command::new(installer);
    command
        .args(["--rime-frontend", "weasel", "--rime-dir"])
        .arg(user_dir)
        .args(["--select", ":all"])
        .current_dir(root)
        .creation_flags(CREATE_NEW_CONSOLE);
    // Follow the settings language unless the caller explicitly overrides
    // the standalone package manager's locale.
    if std::env::var_os("PLUM_LANG").is_none_or(|value| value.is_empty()) {
        command.env("PLUM_LANG", crate::ui_language().locale_tag());
    }
    Ok(command)
}

fn read_switcher_details(profile: &Profile) -> Result<SwitcherDetails> {
    let mut details = deployer::open(profile.settings()?)?.switcher_details()?;
    details
        .available
        .sort_by(|left, right| left.schema.id.cmp(&right.schema.id));
    Ok(details)
}

fn read_schemes(profile: &Profile) -> Result<SchemaSelection> {
    let mut schemes = configuration::schemas(&mut deployer::open(profile.settings()?)?)?;
    schemes
        .available
        .sort_by(|left, right| left.id.cmp(&right.id));
    Ok(schemes)
}

fn write_schemes(profile: &Profile, ids: &[String]) -> Result<()> {
    configuration::set_schemas(&mut deployer::open(profile.settings()?)?, profile, ids)
}

fn read_themes(profile: &Profile) -> Result<Themes> {
    configuration::themes(profile)
}

fn write_themes(profile: &Profile, light: Option<&str>, dark: Option<&str>) -> Result<()> {
    configuration::set_themes(profile, light, dark)
}

#[cfg(test)]
mod tests;
