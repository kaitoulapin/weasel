use super::{
    bridge::native,
    menu::{self, Command},
    tray::{TrayMailbox, TrayUi},
    update_channel::UpdateChannel,
};
use crate::startup::{Next, windows};
use std::{
    collections::VecDeque,
    io,
    path::{Path, PathBuf},
    sync::Mutex,
};
use weasel_core::UiLanguage;
use weasel_platform::{
    desktop::{self, log},
    process::{Sta, launch_sibling},
    registry::CurrentUserKey,
    shell::{open_directory, open_url},
    tray::TrayTarget,
    updates::Updates,
    window::{quit_message_loop, run_message_loop},
};

fn language_id() -> u16 {
    match menu::language() {
        UiLanguage::English => 0x0409,
        UiLanguage::SimplifiedChinese => 0x0804,
        UiLanguage::TraditionalChinese => 0x0404,
        UiLanguage::Japanese => 0x0411,
        UiLanguage::Korean => 0x0412,
    }
}

fn selected_channel() -> UpdateChannel {
    let preference = CurrentUserKey::new(r"Software\Rime\Weasel")
        .and_then(|key| key.read("UpdateChannel"))
        .ok()
        .flatten();
    UpdateChannel::from_preference(preference.as_deref())
}

pub(super) struct Commands {
    target: TrayTarget,
    queue: Mutex<VecDeque<Command>>,
}

impl Commands {
    pub(super) fn ids(&self) -> Vec<u16> {
        Command::ALL.iter().map(|command| *command as u16).collect()
    }

    pub(super) fn enqueue(&self, id: u16) -> bool {
        let Some(command) = Command::from_id(id) else {
            return false;
        };
        let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        queue.push_back(command);
        if !self.target.wake() {
            queue.pop_back();
            return false;
        }
        true
    }

    fn pop(&self) -> Option<Command> {
        self.queue
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pop_front()
    }
}

/// Own all desktop policy and tray state on the message thread. Only the
/// mailbox and command queue are borrowed by synchronous native callbacks.
pub(super) struct Desktop {
    mailbox: TrayMailbox,
    commands: Commands,
    tray: Option<TrayUi>,
    updates: Updates,
    root: PathBuf,
    #[cfg(feature = "independent-rendering")]
    independent_renderer: Option<weasel_platform::process::RendererProcess>,
}

impl Desktop {
    pub(super) fn mailbox(&self) -> &TrayMailbox {
        &self.mailbox
    }
    pub(super) fn commands(&self) -> &Commands {
        &self.commands
    }

    pub(super) fn renderer_preferences(&self, mode: u8, priority: u8) {
        #[cfg(feature = "independent-rendering")]
        if let Some(renderer) = &self.independent_renderer
            && let Err(error) = renderer.reconfigure(
                mode,
                weasel_core::render_backend::RendererPriority::from_code(priority),
            )
        {
            log(&format!("independent renderer reconfiguration: {error}"));
        }
        #[cfg(not(feature = "independent-rendering"))]
        let _ = (mode, priority);
    }

    pub(super) fn message_loop(&self) -> i32 {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run_message_loop(|| {
                if let Some(tray) = &self.tray {
                    tray.apply(&self.mailbox);
                }
                while let Some(command) = self.commands.pop() {
                    if let Err(error) = self.execute(command) {
                        log(&format!("menu {command:?}: {error}"));
                    }
                    if command == Command::Exit {
                        break;
                    }
                }
            })
        }));
        match result {
            Ok(Ok(code)) => code,
            Ok(Err(error)) => {
                log(&format!("message loop: {error}"));
                -1
            }
            Err(_) => {
                log("message loop panicked");
                -1
            }
        }
    }

    fn execute(&self, command: Command) -> io::Result<()> {
        match command {
            Command::Exit => quit_message_loop(),
            Command::ShowMenu => {
                if let Some(tray) = &self.tray {
                    tray.show_menu();
                }
            }
            Command::Deploy => self.launch("weasel-config.exe", &["deploy"])?,
            Command::Sync => self.launch("weasel-config.exe", &["sync"])?,
            Command::Settings => self.settings(&[])?,
            Command::InputSchemes => self.settings(&["--page", "schemes"])?,
            Command::Appearance => self.settings(&["--page", "themes"])?,
            Command::DictionaryManager => self.settings(&["--page", "dictionaries"])?,
            Command::UserFolder => open_directory(&desktop::user_dir()?)?,
            Command::ProgramFolder => open_directory(&self.root)?,
            Command::LogFolder => {
                let path = desktop::log_dir()?;
                std::fs::create_dir_all(&path)?;
                open_directory(&path)?;
            }
            Command::Help => open_url("https://rime.im/docs/")?,
            Command::Homepage => open_url("https://rime.im/")?,
            Command::Forum => open_url("https://rime.im/discuss/")?,
            Command::CheckUpdate => {
                if language_id() != self.updates.language() {
                    self.launch("WeaselServer.exe", &["/update"])?;
                } else {
                    self.updates.check(Some(selected_channel().feed()));
                }
            }
        }
        Ok(())
    }

    fn launch(&self, filename: &str, args: &[&str]) -> io::Result<()> {
        launch_sibling(&self.root, filename, args)
    }

    fn settings(&self, args: &[&str]) -> io::Result<()> {
        self.launch("weasel-config-ui.exe", args)
    }
}

fn create_user_dir() -> io::Result<PathBuf> {
    let path = desktop::user_dir()?;
    std::fs::create_dir_all(&path)?;
    Ok(path)
}

fn directory(path: &Path) -> io::Result<i32> {
    open_directory(path)?;
    Ok(0)
}

pub(super) fn run(command_line: &[u16]) -> Result<i32, Box<dyn std::error::Error>> {
    desktop::initialize(language_id());
    let name = weasel_ipc::client::current_username()?;
    if String::from_utf16_lossy(&name).eq_ignore_ascii_case("SYSTEM") {
        return Ok(1);
    }
    let _sta = Sta::new()
        .map_err(|status| io::Error::other(format!("COM initialization: 0x{status:08X}")))?;
    let check_updates = match windows::run(command_line, menu::ENABLE_ASCII, menu::DISABLE_ASCII) {
        Next::Exit => return Ok(0),
        Next::OpenUserDirectory => return Ok(directory(&create_user_dir()?)?),
        Next::OpenInstallDirectory => return Ok(directory(&desktop::program_dir()?)?),
        Next::Failed => return Err(io::Error::other("server startup failed").into()),
        Next::Run => false,
        Next::RunWithUpdate => true,
    };
    create_user_dir()?;
    #[cfg(feature = "vello")]
    let _renderer_diagnostics = desktop::log_dir()
        .and_then(|directory| {
            weasel_platform::render_diagnostics::start(
                &directory,
                weasel_platform::process::session_id()?,
            )
        })
        .map_err(|error| log(&format!("renderer diagnostics: {error}")))
        .ok();
    let mut host = native::create_native_host()?;
    desktop::register_restart();
    let hwnd = host.pin_mut().start_window()?;
    if hwnd == 0 {
        return Err(io::Error::other("could not create server window").into());
    }
    let channel = UpdateChannel::startup(check_updates, selected_channel());
    let updates = Updates::new(language_id(), channel.feed())?;
    host.pin_mut().initialize_renderer()?;
    #[cfg(feature = "independent-rendering")]
    let independent_renderer = weasel_platform::process::RendererProcess::start(
        &desktop::program_dir()?,
        host.independent_render_mode(),
        weasel_core::render_backend::RendererPriority::from_code(host.renderer_priority()),
        log,
    )
    .map_err(|error| log(&format!("independent renderer startup: {error}")))
    .ok();
    let tray = match TrayUi::new(hwnd, host.tray_visible()) {
        Ok(tray) => Some(tray),
        Err(error) => {
            log(&format!("tray initialization: {error}"));
            None
        }
    };
    let desktop = Desktop {
        mailbox: TrayMailbox::default(),
        commands: Commands {
            target: TrayTarget::new(hwnd),
            queue: Mutex::default(),
        },
        tray,
        updates,
        root: desktop::program_dir()?,
        #[cfg(feature = "independent-rendering")]
        independent_renderer,
    };
    if check_updates {
        desktop.updates.check(None);
    }
    // The native adapter scopes all borrowed callbacks and joins the listener
    // before returning, including on failure. Rust owns the desktop objects.
    let result = host.pin_mut().run(&desktop)?;
    host.pin_mut().shutdown()?;
    Ok(result)
}
