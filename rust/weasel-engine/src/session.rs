use librime_sys::{RimeApi, RimeSessionId};
use std::{ffi::CStr, marker::PhantomData};

use crate::key::KeyEvent;

use rime_api::{
    EngineRuntime, MaintenanceOutcome, Traits,
    errors::{Error, Result},
};
use std::ffi::CString;

/// Most recent visible notification, preserving the legacy label and option
/// selection within a batch. Strings are owned until the C++ visitor returns.
pub(crate) struct NotificationMessage {
    pub kind: CString,
    pub value: CString,
    pub label: CString,
    pub option_name: CString,
}

impl SessionEngine<'static> {
    pub(crate) fn prepare(traits: Traits) -> Result<Self> {
        let owner = EngineRuntime::prepare(traits, true)?;
        // SAFETY: EngineRuntime reserved the process-wide runtime and
        // validated this immutable table. The SDK remains loaded for the
        // lifetime of the Rust crate's native import.
        let api = unsafe { &*librime_sys::rime_get_api() };
        let mut engine = unsafe { Self::from_api(api) }.ok_or(Error::IncompatibleApi)?;
        engine.owner = Some(owner);
        Ok(engine)
    }
}

/// Session operations against the process's existing librime runtime.
///
/// Production owns the process-wide runtime. Native parity tests can instead
/// borrow an existing API table without initializing a second runtime.
pub struct SessionEngine<'api> {
    api: &'api RimeApi,
    owner: Option<EngineRuntime>,
    // Native server dispatch is serialized. Do not expose cross-thread
    // sharing to Rust callers as a safe operation.
    _not_send_sync: PhantomData<*mut ()>,
}

impl<'api> SessionEngine<'api> {
    /// # Safety
    /// The native API table must remain valid and immutable for 'api. Calls
    /// must be serialized with the host's session and runtime transitions.
    pub unsafe fn from_api(api: &'api RimeApi) -> Option<Self> {
        if api.create_session.is_none()
            || api.find_session.is_none()
            || api.destroy_session.is_none()
            || api.process_key.is_none()
            || api.commit_composition.is_none()
            || api.clear_composition.is_none()
            || api.select_candidate_on_current_page.is_none()
            || api.highlight_candidate_on_current_page.is_none()
            || api.change_page.is_none()
            || api.get_option.is_none()
            || api.set_option.is_none()
            || api.get_context.is_none()
            || api.free_context.is_none()
            || api.get_status.is_none()
            || api.free_status.is_none()
            || api.get_commit.is_none()
            || api.free_commit.is_none()
        {
            return None;
        }
        Some(Self {
            api,
            owner: None,
            _not_send_sync: PhantomData,
        })
    }

    pub(crate) fn api(&self) -> &RimeApi {
        self.api
    }

    pub(crate) fn runtime(&self) -> Option<rime_api::RuntimeRef<'_>> {
        if !self.running() {
            return None;
        }
        // SAFETY: the runtime is live and native dispatch serializes all
        // accesses and transitions.
        Some(unsafe { rime_api::RuntimeRef::from_api(self.api) })
    }

    pub(crate) fn running(&self) -> bool {
        self.owner.as_ref().is_none_or(EngineRuntime::is_running)
    }

    pub(crate) fn start(&mut self) -> Result<MaintenanceOutcome> {
        let owner = self.owner.as_mut().ok_or(Error::EngineNotRunning)?;
        owner.start();
        owner.maintenance_and_wait(false)
    }

    pub(crate) fn stop(&mut self) {
        if let Some(owner) = self.owner.as_mut() {
            owner.stop();
        }
    }

    pub(crate) fn take_notification(&self) -> Option<NotificationMessage> {
        let owner = self.owner.as_ref()?;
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
        // C strings are copied from a native NUL-terminated notification.
        Some(NotificationMessage {
            kind: CString::new(event.kind).ok()?,
            value: CString::new(event.value).ok()?,
            label: CString::new(label).ok()?,
            option_name: CString::new(option_name).ok()?,
        })
    }

    pub fn create(&self) -> RimeSessionId {
        if !self.running() {
            return 0;
        }
        // SAFETY: the runtime owner guarantees the lifetime and serialized access;
        // required function slots were checked when constructing this adapter.
        unsafe { self.api.create_session.unwrap()() }
    }

    pub fn find(&self, id: RimeSessionId) -> bool {
        if !self.running() {
            return false;
        }
        // SAFETY: the runtime owner guarantees the lifetime and serialized access;
        // required function slots were checked when constructing this adapter.
        unsafe { self.api.find_session.unwrap()(id) != 0 }
    }

    pub fn destroy(&self, id: RimeSessionId) -> bool {
        if !self.running() {
            return false;
        }
        // SAFETY: the runtime owner guarantees the lifetime and serialized access;
        // required function slots were checked when constructing this adapter.
        unsafe { self.api.destroy_session.unwrap()(id) != 0 }
    }

    pub fn commit(&self, id: RimeSessionId) -> bool {
        if !self.running() {
            return false;
        }
        // SAFETY: the runtime owner guarantees the lifetime and serialized access;
        // required function slots were checked when constructing this adapter.
        unsafe { self.api.commit_composition.unwrap()(id) != 0 }
    }

    pub fn clear(&self, id: RimeSessionId) {
        if !self.running() {
            return;
        }
        // SAFETY: the runtime owner guarantees the lifetime and serialized access;
        // required function slots were checked when constructing this adapter.
        unsafe { self.api.clear_composition.unwrap()(id) }
    }

    pub fn select(&self, id: RimeSessionId, index: usize) -> bool {
        if !self.running() {
            return false;
        }
        // SAFETY: the runtime owner guarantees the lifetime and serialized access;
        // required function slots were checked when constructing this adapter.
        unsafe { self.api.select_candidate_on_current_page.unwrap()(id, index) != 0 }
    }

    pub fn highlight(&self, id: RimeSessionId, index: usize) -> bool {
        if !self.running() {
            return false;
        }
        // SAFETY: the runtime owner guarantees the lifetime and serialized access;
        // required function slots were checked when constructing this adapter.
        unsafe { self.api.highlight_candidate_on_current_page.unwrap()(id, index) != 0 }
    }

    pub fn change_page(&self, id: RimeSessionId, backward: bool) -> bool {
        if !self.running() {
            return false;
        }
        // SAFETY: the runtime owner guarantees the lifetime and serialized access;
        // required function slots were checked when constructing this adapter.
        unsafe { self.api.change_page.unwrap()(id, i32::from(backward)) != 0 }
    }

    pub fn option(&self, id: RimeSessionId, name: &CStr) -> bool {
        if !self.running() {
            return false;
        }
        // SAFETY: the runtime owner guarantees the lifetime and serialized access;
        // required function slots were checked when constructing this adapter.
        unsafe { self.api.get_option.unwrap()(id, name.as_ptr()) != 0 }
    }

    pub fn set_option(&self, id: RimeSessionId, name: &CStr, enabled: bool) {
        if !self.running() {
            return;
        }
        // SAFETY: the runtime owner guarantees the lifetime and serialized access;
        // required function slots were checked when constructing this adapter.
        unsafe { self.api.set_option.unwrap()(id, name.as_ptr(), i32::from(enabled)) }
    }

    pub fn cleanup_stale_sessions(&self) {
        if !self.running() {
            return;
        }
        if let Some(cleanup) = self.api.cleanup_stale_sessions {
            // SAFETY: optional slot checked; runtime access is serialized.
            unsafe { cleanup() };
        }
    }

    /// Process a physical key, then preserve the legacy Vim escape behavior.
    /// A fallback option change never turns an unhandled key into a handled key.
    pub fn process_key(&self, id: RimeSessionId, key: KeyEvent) -> bool {
        if !self.running() {
            return false;
        }
        // SAFETY: native slot validated and arguments are numeric values.
        let handled = unsafe {
            self.api.process_key.unwrap()(id, i32::from(key.code), key.rime_modifiers()) != 0
        };
        if !handled
            && key.exits_vim_insert_mode()
            && self.option(id, c"vim_mode")
            && !self.option(id, c"ascii_mode")
        {
            self.set_option(id, c"ascii_mode", true);
        }
        handled
    }
}
