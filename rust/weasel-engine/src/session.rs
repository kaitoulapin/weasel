use librime_sys::{RimeApi, RimeSessionId};
use std::{ffi::CStr, marker::PhantomData};

use crate::key::KeyEvent;

/// Session operations against the process's existing librime runtime.
///
/// During the migration C++ still initializes and finalizes librime. This
/// adapter borrows its API table; it must not start a second runtime.
pub struct SessionEngine<'api> {
    api: &'api RimeApi,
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
            _not_send_sync: PhantomData,
        })
    }

    pub(crate) fn api(&self) -> &RimeApi {
        self.api
    }

    pub(crate) fn runtime(&self) -> rime_api::RuntimeRef<'_> {
        // SAFETY: SessionEngine's constructor requires the native host to
        // retain the runtime and serialize all accesses and transitions.
        unsafe { rime_api::RuntimeRef::from_api(self.api) }
    }

    pub fn create(&self) -> RimeSessionId {
        // SAFETY: the runtime owner guarantees the lifetime and serialized access;
        // required function slots were checked when constructing this adapter.
        unsafe { self.api.create_session.unwrap()() }
    }

    pub fn find(&self, id: RimeSessionId) -> bool {
        // SAFETY: the runtime owner guarantees the lifetime and serialized access;
        // required function slots were checked when constructing this adapter.
        unsafe { self.api.find_session.unwrap()(id) != 0 }
    }

    pub fn destroy(&self, id: RimeSessionId) -> bool {
        // SAFETY: the runtime owner guarantees the lifetime and serialized access;
        // required function slots were checked when constructing this adapter.
        unsafe { self.api.destroy_session.unwrap()(id) != 0 }
    }

    pub fn commit(&self, id: RimeSessionId) -> bool {
        // SAFETY: the runtime owner guarantees the lifetime and serialized access;
        // required function slots were checked when constructing this adapter.
        unsafe { self.api.commit_composition.unwrap()(id) != 0 }
    }

    pub fn clear(&self, id: RimeSessionId) {
        // SAFETY: the runtime owner guarantees the lifetime and serialized access;
        // required function slots were checked when constructing this adapter.
        unsafe { self.api.clear_composition.unwrap()(id) }
    }

    pub fn select(&self, id: RimeSessionId, index: usize) -> bool {
        // SAFETY: the runtime owner guarantees the lifetime and serialized access;
        // required function slots were checked when constructing this adapter.
        unsafe { self.api.select_candidate_on_current_page.unwrap()(id, index) != 0 }
    }

    pub fn highlight(&self, id: RimeSessionId, index: usize) -> bool {
        // SAFETY: the runtime owner guarantees the lifetime and serialized access;
        // required function slots were checked when constructing this adapter.
        unsafe { self.api.highlight_candidate_on_current_page.unwrap()(id, index) != 0 }
    }

    pub fn change_page(&self, id: RimeSessionId, backward: bool) -> bool {
        // SAFETY: the runtime owner guarantees the lifetime and serialized access;
        // required function slots were checked when constructing this adapter.
        unsafe { self.api.change_page.unwrap()(id, i32::from(backward)) != 0 }
    }

    pub fn option(&self, id: RimeSessionId, name: &CStr) -> bool {
        // SAFETY: the runtime owner guarantees the lifetime and serialized access;
        // required function slots were checked when constructing this adapter.
        unsafe { self.api.get_option.unwrap()(id, name.as_ptr()) != 0 }
    }

    pub fn set_option(&self, id: RimeSessionId, name: &CStr, enabled: bool) {
        // SAFETY: the runtime owner guarantees the lifetime and serialized access;
        // required function slots were checked when constructing this adapter.
        unsafe { self.api.set_option.unwrap()(id, name.as_ptr(), i32::from(enabled)) }
    }

    pub fn cleanup_stale_sessions(&self) {
        if let Some(cleanup) = self.api.cleanup_stale_sessions {
            // SAFETY: optional slot checked; runtime access is serialized.
            unsafe { cleanup() };
        }
    }

    /// Process a physical key, then preserve the legacy Vim escape behavior.
    /// A fallback option change never turns an unhandled key into a handled key.
    pub fn process_key(&self, id: RimeSessionId, key: KeyEvent) -> bool {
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
