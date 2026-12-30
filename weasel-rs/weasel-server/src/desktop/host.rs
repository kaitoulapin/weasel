mod pure;
use super::{
    menu::{self, Command},
    tray::{TrayMailbox, TrayUi},
    update_channel::{UpdateChannel, UpdateTarget},
    update_feedback::{SLOW_AFTER, UpdateFeedback},
};
use crate::startup::{Next, windows};
use std::{
    cell::Cell,
    collections::VecDeque,
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Instant,
};
use weasel_core::{NativeMessage, UiLanguage};
use weasel_platform::{
    desktop::{self, log},
    process::{Sta, launch_sibling},
    registry::CurrentUserKey,
    shell::{open_directory, open_url},
    tray::TrayTarget,
    updates::{UpdateEvent, Updates, log_event},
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

/// Update failures must never prevent the input service from starting.
fn initialize_updates(
    root: &Path,
    channel: UpdateChannel,
    event_target: TrayTarget,
) -> Option<(UpdateTarget, Updates)> {
    let target = match UpdateTarget::load(root) {
        Ok(Some(target)) => target,
        Ok(None) => {
            log_event("no published update bundle identity; release-page fallback");
            return None;
        }
        Err(error) => {
            log_event(&format!("update package identity: {error}"));
            return None;
        }
    };
    let key = match std::ffi::CString::new(
        include_str!("../../../../update/eddsa-public-key.txt").trim(),
    ) {
        Ok(key) => key,
        Err(error) => {
            log_event(&format!("invalid update signing key: {error}"));
            return None;
        }
    };
    match Updates::new(
        language_id(),
        &target.feed(channel),
        env!("WEASEL_NUMERIC_BUILD_VERSION"),
        &key,
        event_target,
    ) {
        Ok(updates) => Some((target, updates)),
        Err(error) => {
            log_event(&format!("WinSparkle initialization: {error}"));
            None
        }
    }
}

pub(super) struct Commands {
    target: TrayTarget,
    queue: Mutex<VecDeque<Command>>,
}

impl Commands {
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
/// mailbox and command queue contain owned messages from the engine actor.
pub(super) struct Desktop {
    mailbox: Arc<TrayMailbox>,
    commands: Arc<Commands>,
    tray: Option<TrayUi>,
    updates: Option<(UpdateTarget, Updates)>,
    update_feedback: Cell<UpdateFeedback>,
    root: PathBuf,
    #[cfg(feature = "independent-rendering")]
    independent_renderer: Option<weasel_platform::process::RendererProcess>,
}

impl Desktop {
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

    fn message_loop_with(&self, mut effects: impl FnMut()) -> i32 {
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run_message_loop(|| {
                effects();
                self.poll_updates();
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
                    tray.show_menu(self.update_feedback.get());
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
            Command::CheckUpdate => self.check_updates()?,
            Command::OpenReleases => self.open_releases().inspect_err(|_| {
                self.update_notice(NativeMessage::UpdateFailed);
            })?,
        }
        Ok(())
    }

    fn update_notice(&self, message: NativeMessage) {
        if let Some(tray) = &self.tray {
            tray.notify(message);
        }
    }

    fn finish_update(&self, failed: bool) {
        let mut state = self.update_feedback.get();
        let dismissed = state == UpdateFeedback::Dismissed;
        if state.complete(failed) {
            self.update_feedback.set(state);
            self.commands
                .target
                .kill_timer(crate::service_window::UPDATE_TIMER);
            // WinSparkle owns the available/current/cancelled dialogs. Report
            // an error in the tray as well, since the SDK UI may be unavailable.
            if failed && !dismissed {
                self.update_notice(NativeMessage::UpdateFailed);
            }
        }
    }

    fn poll_updates(&self) {
        if let Some((_, updates)) = &self.updates {
            for event in updates.take_events() {
                match event {
                    UpdateEvent::Found | UpdateEvent::NoUpdate => {
                        if self.update_feedback.get().busy() {
                            log_event(&format!("update result: {event:?}"));
                        }
                        self.finish_update(false);
                    }
                    UpdateEvent::Error | UpdateEvent::Unavailable => {
                        if self.update_feedback.get().busy() {
                            log_event(&format!("update result: {event:?}"));
                        }
                        self.finish_update(true);
                    }
                    UpdateEvent::CallReturned => {
                        log_event("manual update check returned from WinSparkle")
                    }
                    // Closing the progress UI does not stop the SDK's network
                    // worker. Stop prompting but keep the pending check guard.
                    UpdateEvent::Dismissed => {
                        let mut state = self.update_feedback.get();
                        if state.dismiss() {
                            self.update_feedback.set(state);
                            self.commands
                                .target
                                .kill_timer(crate::service_window::UPDATE_TIMER);
                        }
                    }
                }
            }
        }
        let mut state = self.update_feedback.get();
        if state.tick(Instant::now()) {
            self.update_feedback.set(state);
            self.commands
                .target
                .kill_timer(crate::service_window::UPDATE_TIMER);
            self.update_notice(NativeMessage::UpdateSlow);
            log_event("manual update check still awaiting an SDK result");
        }
    }

    fn open_releases(&self) -> io::Result<()> {
        let channel = selected_channel();
        let channel = self
            .updates
            .as_ref()
            .map_or(channel, |(target, _)| target.channel(channel));
        self.update_notice(NativeMessage::UpdateOpeningReleases);
        log_event("opening update releases page");
        open_url(&channel.releases_page())
    }

    fn check_updates(&self) -> io::Result<()> {
        // Consume any pending SDK-wide callbacks before starting a manual check.
        self.poll_updates();
        let mut state = self.update_feedback.get();
        if !state.begin(Instant::now()) {
            return Ok(());
        }
        self.update_feedback.set(state);
        let Some((target, updates)) = self
            .updates
            .as_ref()
            .filter(|(_, updates)| updates.available())
        else {
            let result = self.open_releases();
            self.finish_update(result.is_err());
            return result;
        };
        self.update_notice(NativeMessage::UpdateChecking);
        if !self.commands.target.set_timer(
            crate::service_window::UPDATE_TIMER,
            SLOW_AFTER.as_millis() as u32,
        ) {
            log_event("cannot arm manual update feedback timer");
        }
        if language_id() != updates.language() {
            if let Err(error) = self.launch("WeaselServer.exe", &["/update"]) {
                self.finish_update(true);
                return Err(error);
            }
        } else {
            log_event("manual update check requested");
            if let Err(error) = updates.check(&target.feed(selected_channel())) {
                self.finish_update(true);
                return Err(error);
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
    let _logging = weasel_platform::logging::start(weasel_platform::logging::Role::Server)
        .map_err(|error| log(&format!("logging initialization: {error}")))
        .ok();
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
    let result = pure::run_desktop(check_updates);
    if let Err(error) = &result {
        log(&format!("server stopped: {error}"));
    }
    result
}
