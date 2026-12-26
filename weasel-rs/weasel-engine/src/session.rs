use std::{
    cell::RefCell,
    ffi::{CStr, CString},
    io,
};

use crate::global_schema::GlobalSchema;
use crate::key::KeyEvent;
use crate::service::ServiceState;

use rime_api::{
    Commit, Context, EngineRuntime, KeyStatus, MaintenanceOutcome, PageDirection, RuntimeRef,
    SessionId, Status, Traits, errors::Result,
};

/// Most recent visible notification, preserving the legacy label and option
/// selection within a batch. Strings are owned until the C++ visitor returns.
pub(crate) struct NotificationMessage {
    pub kind: CString,
    pub value: CString,
    pub label: CString,
    pub option_name: CString,
}

/// Weasel's owned, restartable Rime runtime. No foreign runtime adapter.
pub struct SessionEngine {
    runtime: EngineRuntime,
    global_schema: RefCell<GlobalSchema>,
    pub(crate) service_state: ServiceState,
}

impl SessionEngine {
    pub(crate) fn prepare(traits: Traits) -> Result<Self> {
        Ok(Self {
            runtime: EngineRuntime::prepare(traits, true)?,
            service_state: ServiceState::Stopped,
            global_schema: RefCell::default(),
        })
    }

    pub fn service_state(&self) -> ServiceState {
        self.service_state
    }

    #[inline]
    pub(crate) fn runtime(&self) -> Option<RuntimeRef<'_>> {
        self.runtime.runtime_ref().ok()
    }

    pub(crate) fn start(&mut self) -> Result<MaintenanceOutcome> {
        self.runtime.start();
        self.runtime.maintenance_and_wait(false)
    }

    pub(crate) fn data_dirs(&self) -> Option<(&std::path::Path, &std::path::Path)> {
        self.runtime.configured_data_dirs()
    }

    pub(crate) fn rabbit_config_available(&self) -> bool {
        self.runtime
            .configured_data_dirs()
            .is_some_and(|(shared, user)| {
                weasel_config::frontend_deploy::rabbit_source_available(shared, user)
                    && user.join("build/rabbit.yaml").is_file()
            })
    }

    pub(crate) fn deploy_frontend(&mut self) -> io::Result<()> {
        let Some((shared, user)) = self.runtime.configured_data_dirs() else {
            return Ok(());
        };
        let (shared, user) = (shared.to_owned(), user.to_owned());
        let rabbit = weasel_config::frontend_deploy::rabbit_source_available(&shared, &user);
        if !self
            .runtime
            .deploy_config_file("weasel.yaml", "config_version")
            .map_err(io::Error::other)?
            || (rabbit
                && !weasel_config::frontend_deploy::compile_rabbit(&shared, &user, |file, key| {
                    self.runtime.deploy_config_file(file, key)
                })?)
        {
            return Err(io::Error::other("Rabbit frontend deployment failed"));
        }
        if !rabbit {
            return Ok(());
        }
        let runtime = self.runtime.runtime_ref().map_err(io::Error::other)?;
        let config = runtime
            .open_config_cstr(c"rabbit")
            .map_err(io::Error::other)?
            .ok_or_else(|| io::Error::other("Rabbit frontend configuration missing"))?;
        if !weasel_config::frontend_deploy::rabbit_version_valid(
            config
                .string("rabbit_config_version")
                .map_err(io::Error::other)?
                .as_deref(),
            config
                .string("config_version")
                .map_err(io::Error::other)?
                .as_deref(),
        ) {
            return Err(io::Error::other("Rabbit frontend deployment did not apply"));
        }
        Ok(())
    }

    pub(crate) fn stop(&mut self) {
        self.runtime.stop();
        *self.global_schema.get_mut() = GlobalSchema::default();
    }

    pub(crate) fn set_global_schema(&self, enabled: bool) {
        let mut state = self.global_schema.borrow_mut();
        if state.enabled != enabled {
            *state = GlobalSchema {
                enabled,
                ..Default::default()
            };
        }
    }

    fn collect_schema_notifications(&self, origin: Option<SessionId>, silent: Option<SessionId>) {
        let mut state = self.global_schema.borrow_mut();
        if state.enabled {
            state.collect(
                self.runtime.take_detailed_notifications().events,
                origin,
                silent,
            );
        }
    }

    /// Only stale sessions query status. Never clear an active composition or
    /// switcher menu, and do not overwrite an independent ASCII preference.
    pub(crate) fn sync_global_schema(&self, id: SessionId) -> bool {
        {
            let state = self.global_schema.borrow();
            if !state.enabled || id == 0 || state.current.contains(&id) {
                return false;
            }
        }
        let Some(status) = self.status(id) else {
            return false;
        };
        let Some(schema) = status.schema_id_view() else {
            return false;
        };
        let schema = schema.as_c_str();
        if schema.to_bytes().is_empty() || schema.to_bytes().starts_with(b".") {
            return false;
        }
        let desired = {
            let mut state = self.global_schema.borrow_mut();
            if state.selected.is_none() {
                state.select(id, schema);
                return false;
            }
            if state.selected.as_deref() == Some(schema) {
                state.current.insert(id);
                return false;
            }
            if status.is_composing {
                return false;
            }
            state.selected.clone()
        };
        let ascii = status.is_ascii_mode;
        drop(status);
        if let Some(desired) = desired {
            // Drain user-originated events before the programmatic selection;
            // collect its own updates silently so it cannot feed back.
            self.collect_schema_notifications(None, None);
            let changed = self.select_schema(id, &desired);
            if changed {
                if self.option(id, c"ascii_mode") != ascii {
                    self.set_option(id, c"ascii_mode", ascii);
                }
                self.global_schema.borrow_mut().current.insert(id);
            }
            self.collect_schema_notifications(None, Some(id));
            changed
        } else {
            false
        }
    }

    pub(crate) fn take_notification(&self) -> Option<NotificationMessage> {
        let mut latest = None;
        let mut label = String::new();
        let mut option_name = String::new();
        let events = if self.global_schema.borrow().enabled {
            self.collect_schema_notifications(None, None);
            std::mem::take(&mut self.global_schema.borrow_mut().pending)
        } else {
            self.runtime.take_detailed_notifications().events
        };
        for detail in events {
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
        let id = self
            .runtime()
            .and_then(|runtime| runtime.create_session_id().ok())
            .unwrap_or(0);
        self.sync_global_schema(id);
        id
    }

    /// Checks API ownership without refreshing librime's inactivity timer.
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
        self.global_schema.borrow_mut().current.remove(&id);
        self.runtime()
            .is_some_and(|runtime| runtime.destroy_session(id).unwrap_or(false))
    }

    pub fn commit(&self, id: SessionId) -> bool {
        let handled = self
            .runtime()
            .is_some_and(|runtime| runtime.commit_composition(id).unwrap_or(false));
        self.collect_schema_notifications(Some(id), None);
        handled
    }

    pub fn clear(&self, id: SessionId) {
        if let Some(runtime) = self.runtime() {
            let _ = runtime.clear_composition(id);
        }
    }

    pub fn select(&self, id: SessionId, index: usize) -> bool {
        let handled = self.runtime().is_some_and(|runtime| {
            runtime
                .select_candidate_on_current_page(id, index)
                .unwrap_or(false)
        });
        self.collect_schema_notifications(Some(id), None);
        handled
    }

    pub fn highlight(&self, id: SessionId, index: usize) -> bool {
        self.runtime().is_some_and(|runtime| {
            runtime
                .highlight_candidate_on_current_page(id, index)
                .unwrap_or(false)
        })
    }

    pub fn change_page(&self, id: SessionId, direction: PageDirection) -> bool {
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
            self.global_schema
                .borrow_mut()
                .current
                .retain(|id| runtime.tracks_session(*id).unwrap_or(true));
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
        self.collect_schema_notifications(Some(id), None);
        handled
    }
}
