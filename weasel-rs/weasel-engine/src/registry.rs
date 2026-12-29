//! Server session identity and state, independent of the Windows presentation.
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::CStr;
use std::num::NonZeroU32;
use std::sync::{Arc, RwLock};

use rime_api::SessionId;

use crate::SessionEngine;

pub(crate) type IpcId = u32;

#[derive(Default)]
struct Entry {
    session_id: SessionId,
    ascii_mode: bool,
    style_synced: bool,
}

/// Read-only IPC identity snapshot, independent of the engine owner.
/// Readers never wait for a native Rime operation, only for publication.
#[derive(Clone, Default)]
pub struct SessionPresence(Arc<RwLock<BTreeSet<NonZeroU32>>>);

impl SessionPresence {
    pub fn contains(&self, id: u32) -> bool {
        NonZeroU32::new(id).is_some_and(|id| {
            self.0
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .contains(&id)
        })
    }

    fn publish(&self, ids: impl Iterator<Item = NonZeroU32>) {
        let snapshot = ids.collect();
        *self.0.write().unwrap_or_else(|e| e.into_inner()) = snapshot;
    }
}

/// The protocol uses nonzero 32-bit IDs, rather than native pointers.
pub struct SessionRegistry {
    entries: BTreeMap<NonZeroU32, Entry>,
    presence: SessionPresence,
    first: NonZeroU32,
    next: Option<NonZeroU32>,
    active: Option<NonZeroU32>,
    global_ascii: bool,
}

impl SessionRegistry {
    pub fn new(pid: u32) -> Self {
        // Preserve the legacy process-derived first ID. Unlike the old map
        // allocator, do not reuse IDs when the last entry is removed.
        let prefix = if pid == 0 {
            0
        } else {
            pid << pid.leading_zeros()
        };
        let first = NonZeroU32::new(prefix.wrapping_add(1)).unwrap_or(NonZeroU32::MIN);
        Self {
            entries: BTreeMap::new(),
            presence: SessionPresence::default(),
            first,
            next: Some(first),
            active: None,
            global_ascii: false,
        }
    }

    pub fn presence(&self) -> SessionPresence {
        self.presence.clone()
    }

    fn publish_presence(&self) {
        self.presence.publish(self.entries.keys().copied());
    }

    fn allocate(&mut self, session_id: SessionId) -> Option<NonZeroU32> {
        if session_id == 0 {
            return None;
        }
        // Defensively retire a repeated logical identity without reviving a stale IPC ID.
        self.entries
            .retain(|_, entry| entry.session_id != session_id);
        self.active = self.active.filter(|id| self.entries.contains_key(id));
        self.publish_presence();

        // The next ID is structurally nonzero, or None after exhaustion.
        let id = self.next?;
        let next = NonZeroU32::new(id.get().wrapping_add(1)).unwrap_or(NonZeroU32::MIN);
        self.next = (next != self.first).then_some(next);
        self.entries.insert(
            id,
            Entry {
                session_id,
                ..Entry::default()
            },
        );
        self.publish_presence();
        Some(id)
    }

    pub fn create(&mut self, engine: &SessionEngine) -> Option<NonZeroU32> {
        let session_id = engine.create();
        // The API retires a logical ID when its native allocation is reused
        // or found expired. Remove the corresponding IPC state without
        // activating surviving sessions.
        self.prune_untracked(engine);
        let Some(id) = self.allocate(session_id) else {
            if session_id != 0 {
                engine.destroy(session_id);
            }
            return None;
        };
        if self.global_ascii {
            // Inherit the first existing session's last observed ASCII state,
            // matching the ordered map used by the native implementation.
            if let Some((_, entry)) = self.entries.iter().find(|(key, _)| **key != id) {
                engine.set_option(session_id, c"ascii_mode", entry.ascii_mode);
            }
        }
        Some(id)
    }

    /// Publish session retirement after the native runtime performs cleanup.
    pub(crate) fn prune_untracked(&mut self, engine: &SessionEngine) {
        let before = self.entries.len();
        self.entries
            .retain(|_, entry| engine.tracks(entry.session_id));
        if self.entries.len() != before {
            self.active = self.active.filter(|id| self.entries.contains_key(id));
            self.publish_presence();
        }
    }
    /// The ABI uses zero for a nonexistent session; internal registry keys
    /// and active state never use a sentinel.
    pub fn lookup(&self, id: IpcId) -> SessionId {
        NonZeroU32::new(id)
            .and_then(|id| self.entries.get(&id))
            .map_or(0, |entry| entry.session_id)
    }

    pub(crate) fn remove(&mut self, engine: &SessionEngine, id: IpcId) {
        if let Some(id) = NonZeroU32::new(id)
            && let Some(entry) = self.entries.remove(&id)
        {
            self.publish_presence();
            engine.destroy(entry.session_id);
        }
        self.active = None;
    }

    /// Roll back an unacknowledged session without clearing an unrelated active
    /// session. Only restore the previous session if this one became active.
    pub fn discard_unpublished(
        &mut self,
        engine: &SessionEngine,
        id: NonZeroU32,
        previous_active: IpcId,
    ) {
        if let Some(entry) = self.entries.remove(&id) {
            self.publish_presence();
            engine.destroy(entry.session_id);
        }
        if self.active == Some(id) {
            self.set_active(previous_active);
        }
    }

    pub fn close_all(&mut self, engine: &SessionEngine) {
        // Publish retirement before any potentially blocking destruction.
        self.presence.publish(std::iter::empty());
        for entry in self.entries.values() {
            engine.destroy(entry.session_id);
        }
        self.clear();
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.publish_presence();
        self.active = None;
        // IDs remain monotonic across runtime shutdown and restart.
    }

    pub fn active(&self) -> IpcId {
        self.active.map_or(0, NonZeroU32::get)
    }

    pub fn set_active(&mut self, id: IpcId) {
        self.active = NonZeroU32::new(id).filter(|id| self.entries.contains_key(id));
    }

    pub(crate) fn set_global_ascii(&mut self, value: bool) {
        self.global_ascii = value;
    }

    pub(crate) fn record_ascii(&mut self, id: IpcId, value: bool) {
        if let Some(id) = NonZeroU32::new(id)
            && let Some(entry) = self.entries.get_mut(&id)
        {
            entry.ascii_mode = value;
        }
    }

    pub(crate) fn observe_ascii(&mut self, engine: &SessionEngine, id: IpcId, value: bool) {
        let Some(id) = NonZeroU32::new(id) else {
            return;
        };
        let Some(entry) = self.entries.get_mut(&id) else {
            return;
        };
        let changed = entry.ascii_mode != value;
        entry.ascii_mode = value;
        if self.global_ascii && changed {
            for (&other_id, other) in &self.entries {
                if other_id != id {
                    engine.set_option(other.session_id, c"ascii_mode", value);
                }
            }
        }
    }

    pub(crate) fn set_option(&self, engine: &SessionEngine, id: IpcId, name: &CStr, value: bool) {
        if id == 0 && self.global_ascii && name == c"ascii_mode" {
            for entry in self.entries.values() {
                engine.set_option(entry.session_id, name, value);
            }
        } else {
            let session_id = self.lookup(if id == 0 { self.active() } else { id });
            if session_id != 0 {
                engine.set_option(session_id, name, value);
            }
        }
    }

    pub(crate) fn synced(&self, id: IpcId) -> bool {
        NonZeroU32::new(id)
            .and_then(|id| self.entries.get(&id))
            .is_some_and(|entry| entry.style_synced)
    }

    pub(crate) fn set_synced(&mut self, id: IpcId, value: bool) {
        if let Some(id) = NonZeroU32::new(id)
            && let Some(entry) = self.entries.get_mut(&id)
        {
            entry.style_synced = value;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_process_prefix_is_preserved_and_ids_are_never_reused() {
        let mut registry = SessionRegistry::new(0x1234);
        let first = registry.allocate(17).unwrap().get();
        assert_eq!(first, (0x1234u32 << 19) + 1);
        assert_eq!(registry.lookup(first), 17);
        assert_eq!(registry.lookup(0), 0);
        registry.set_active(first);
        registry.record_ascii(first, true);
        registry.set_synced(first, true);
        assert!(registry.synced(first));
        registry.clear();
        assert_eq!(registry.active(), 0);
        assert_eq!(registry.lookup(first), 0);
        assert!(!registry.synced(first));
        let second = registry.allocate(17).unwrap().get();
        assert_eq!(second, first + 1);
        registry.set_active(first);
        assert_eq!(registry.active(), 0);
        assert_eq!(registry.allocate(0), None);
    }

    #[test]
    fn presence_handle_tracks_allocation_reuse_and_retirement() {
        let mut registry = SessionRegistry::new(42);
        let presence = registry.presence();
        let old = registry.allocate(9).unwrap().get();
        assert!(presence.contains(old));
        let new = registry.allocate(9).unwrap().get();
        assert!(!presence.contains(old));
        assert!(presence.contains(new));
        registry.clear();
        assert!(!presence.contains(new));
        assert!(!presence.contains(0));
    }

    #[test]
    fn recycled_native_pointer_does_not_revive_a_stale_client() {
        let mut registry = SessionRegistry::new(42);
        let old = registry.allocate(9).unwrap().get();
        registry.set_active(old);
        registry.set_synced(old, true);
        let new = registry.allocate(9).unwrap().get();
        assert_ne!(old, new);
        assert_eq!(registry.lookup(old), 0);
        assert_eq!(registry.lookup(new), 9);
        assert_eq!(registry.active(), 0);
        assert!(!registry.synced(new));
    }

    #[test]
    fn exhaustion_never_reuses_an_id_or_creates_a_zero_id() {
        let mut registry = SessionRegistry::new(0);
        registry.next = Some(NonZeroU32::MAX);
        assert_eq!(registry.allocate(1), Some(NonZeroU32::MAX));
        registry.clear();
        assert_eq!(registry.allocate(2), None);
        let mut high = SessionRegistry::new(u32::MAX - 1);
        assert_eq!(high.allocate(3), Some(NonZeroU32::MAX));
        assert_eq!(high.allocate(4), Some(NonZeroU32::MIN));
    }
}
