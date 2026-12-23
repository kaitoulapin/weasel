use std::ffi::{CStr, CString};

use crate::key::KeyEvent;
use crate::service::ServiceState;

use rime_api::{
    Commit, Context, EngineRuntime, KeyStatus, MaintenanceOutcome, PageDirection, RuntimeRef,
    SessionId, Status, Traits,
    errors::{Error, Result},
};

/// Most recent visible notification, preserving the legacy label and option
/// selection within a batch. Strings are owned until the C++ visitor returns.
pub(crate) struct NotificationMessage {
    pub kind: CString,
    pub value: CString,
    pub label: CString,
    pub option_name: CString,
}

enum Runtime<'a> {
    Owned(Box<EngineRuntime>),
    Borrowed(RuntimeRef<'a>),
}

/// Weasel's session policy over a safe librime runtime reference.
/// Native parity tests may borrow an existing host runtime; production owns
/// a restartable runtime. No native API table is exposed here.
pub struct SessionEngine<'a> {
    runtime: Runtime<'a>,
    pub(crate) service_state: ServiceState,
}

impl SessionEngine<'static> {
    pub(crate) fn prepare(traits: Traits) -> Result<Self> {
        Ok(Self {
            runtime: Runtime::Owned(Box::new(EngineRuntime::prepare(traits, true)?)),
            service_state: ServiceState::Stopped,
        })
    }
}

impl<'a> SessionEngine<'a> {
    pub fn service_state(&self) -> ServiceState {
        self.service_state
    }

    pub fn borrow(runtime: RuntimeRef<'a>) -> Self {
        Self {
            runtime: Runtime::Borrowed(runtime),
            service_state: ServiceState::Stopped,
        }
    }

    #[inline]
    pub(crate) fn runtime(&self) -> Option<RuntimeRef<'_>> {
        match &self.runtime {
            Runtime::Owned(owner) => owner.runtime_ref().ok(),
            Runtime::Borrowed(runtime) => Some(*runtime),
        }
    }

    pub(crate) fn start(&mut self) -> Result<MaintenanceOutcome> {
        let Runtime::Owned(owner) = &mut self.runtime else {
            return Err(Error::EngineNotRunning);
        };
        owner.start();
        owner.maintenance_and_wait(false)
    }

    pub(crate) fn stop(&mut self) {
        if let Runtime::Owned(owner) = &mut self.runtime {
            owner.stop();
        }
    }

    pub(crate) fn take_notification(&self) -> Option<NotificationMessage> {
        let Runtime::Owned(owner) = &self.runtime else {
            return None;
        };
        let mut latest = None;
        let mut label = String::new();
        let mut option_name = String::new();
        for detail in owner.take_detailed_notifications().events {
            let event = detail.event;
            if event.kind == "option" {
                option_name = event
                    .value
                    .strip_prefix('!')
                    .unwrap_or(&event.value)
                    .to_owned();
                if let Some(value) = detail.state_label {
                    label = value;
                }
            }
            latest = Some(event);
        }
        let event = latest?;
        Some(NotificationMessage {
            kind: CString::new(event.kind).ok()?,
            value: CString::new(event.value).ok()?,
            label: CString::new(label).ok()?,
            option_name: CString::new(option_name).ok()?,
        })
    }

    pub fn create(&self) -> SessionId {
        self.runtime()
            .and_then(|runtime| runtime.create_session_id().ok())
            .unwrap_or(0)
    }

    /// Checks API ownership without refreshing librime's inactivity timer.
    /// The foreign parity adapter leaves identity management to its host.
    pub(crate) fn tracks(&self, id: SessionId) -> bool {
        self.runtime()
            .is_some_and(|runtime| runtime.tracks_session(id).unwrap_or(true))
    }

    pub fn select_schema(&self, id: SessionId, schema: &CStr) -> bool {
        self.runtime()
            .is_some_and(|runtime| runtime.select_schema_cstr(id, schema).is_ok())
    }

    pub fn find(&self, id: SessionId) -> bool {
        self.runtime()
            .is_some_and(|runtime| runtime.find_session(id).unwrap_or(false))
    }

    pub fn destroy(&self, id: SessionId) -> bool {
        self.runtime()
            .is_some_and(|runtime| runtime.destroy_session(id).unwrap_or(false))
    }

    pub fn commit(&self, id: SessionId) -> bool {
        self.runtime()
            .is_some_and(|runtime| runtime.commit_composition(id).unwrap_or(false))
    }

    pub fn clear(&self, id: SessionId) {
        if let Some(runtime) = self.runtime() {
            let _ = runtime.clear_composition(id);
        }
    }

    pub fn select(&self, id: SessionId, index: usize) -> bool {
        self.runtime().is_some_and(|runtime| {
            runtime
                .select_candidate_on_current_page(id, index)
                .unwrap_or(false)
        })
    }

    pub fn highlight(&self, id: SessionId, index: usize) -> bool {
        self.runtime().is_some_and(|runtime| {
            runtime
                .highlight_candidate_on_current_page(id, index)
                .unwrap_or(false)
        })
    }

    pub fn change_page(&self, id: SessionId, backward: bool) -> bool {
        let direction = if backward {
            PageDirection::Previous
        } else {
            PageDirection::Next
        };
        self.runtime().is_some_and(|runtime| {
            runtime
                .move_highlight_by_page(id, direction)
                .unwrap_or(false)
        })
    }

    pub fn option(&self, id: SessionId, name: &CStr) -> bool {
        self.runtime()
            .is_some_and(|runtime| runtime.option_cstr(id, name).unwrap_or(false))
    }

    pub fn set_option(&self, id: SessionId, name: &CStr, enabled: bool) {
        if let Some(runtime) = self.runtime() {
            let _ = runtime.set_option_cstr(id, name, enabled);
        }
    }

    pub fn cleanup_stale_sessions(&self) {
        if let Some(runtime) = self.runtime() {
            let _ = runtime.cleanup_stale_sessions();
        }
    }

    pub fn take_commit(&self, id: SessionId) -> Option<Commit<'_>> {
        self.runtime()?.take_commit(id).ok().flatten()
    }

    pub fn status(&self, id: SessionId) -> Option<Status<'_>> {
        self.runtime()?.status(id).ok().flatten()
    }

    pub fn context(&self, id: SessionId) -> Option<Context<'_>> {
        self.runtime()?.context(id).ok().flatten()
    }

    /// Expand the IPC modifiers and preserve the legacy Vim escape behavior.
    /// A fallback option change never turns an unhandled key into a handled key.
    pub fn process_key(&self, id: SessionId, key: KeyEvent) -> bool {
        let Some(runtime) = self.runtime() else {
            return false;
        };
        let handled = matches!(
            runtime.process_key(
                id,
                rime_api::KeyEvent {
                    key_code: i32::from(key.code),
                    modifiers: key.rime_modifiers(),
                }
            ),
            Ok(KeyStatus::Accept)
        );
        if !handled
            && key.exits_vim_insert_mode()
            && runtime.option_cstr(id, c"vim_mode").unwrap_or(false)
            && !runtime.option_cstr(id, c"ascii_mode").unwrap_or(false)
        {
            let _ = runtime.set_option_cstr(id, c"ascii_mode", true);
        }
        handled
    }
}
