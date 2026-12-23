//! Server session identity and state, independent of the Windows presentation.
use std::collections::BTreeMap;
use std::ffi::CStr;

use rime_api::SessionId;

use crate::SessionEngine;

pub(crate) type IpcId = u32;

#[derive(Default)]
struct Entry {
    session_id: SessionId,
    ascii_mode: bool,
    style_synced: bool,
}

/// The protocol uses nonzero 32-bit IDs, rather than native pointers.
pub(crate) struct SessionRegistry {
    entries: BTreeMap<IpcId, Entry>,
    first: IpcId,
    next: IpcId,
    active: IpcId,
    global_ascii: bool,
}

impl SessionRegistry {
    pub(crate) fn new(pid: u32) -> Self {
        // Preserve the legacy process-derived first ID. Unlike the old map
        // allocator, do not reuse IDs when the last entry is removed.
        let prefix = if pid == 0 {
            0
        } else {
            pid << pid.leading_zeros()
        };
        let first = prefix.wrapping_add(1).max(1);
        Self {
            entries: BTreeMap::new(),
            first,
            next: first,
            active: 0,
            global_ascii: false,
        }
    }

    fn allocate(&mut self, session_id: SessionId) -> IpcId {
        if session_id == 0 {
            return 0;
        }
        // Foreign parity hosts still supply native addresses. Retire duplicate
        // identities there too; production API identities never repeat.
        self.entries
            .retain(|_, entry| entry.session_id != session_id);
        if !self.entries.contains_key(&self.active) {
            self.active = 0;
        }
        // Never reuse a nonzero ID within the process. Exhaustion of the
        // entire 32-bit space is handled as a failure.
        let id = self.next;
        if id == 0 {
            return 0;
        }
        let next = id.wrapping_add(1).max(1);
        self.next = if next == self.first { 0 } else { next };
        self.entries.insert(
            id,
            Entry {
                session_id,
                ..Entry::default()
            },
        );
        id
    }

    pub(crate) fn create(&mut self, engine: &SessionEngine<'_>) -> IpcId {
        let session_id = engine.create();
        // The API retires a logical ID when its native allocation is reused
        // or found expired. Remove the corresponding IPC state without
        // activating surviving sessions.
        self.entries
            .retain(|_, entry| engine.tracks(entry.session_id));
        let id = self.allocate(session_id);
        if id == 0 {
            if session_id != 0 {
                engine.destroy(session_id);
            }
            return 0;
        }
        if self.global_ascii {
            // Inherit the first existing session's last observed ASCII state,
            // matching the ordered map used by the native implementation.
            if let Some((_, entry)) = self.entries.iter().find(|(key, _)| **key != id) {
                engine.set_option(session_id, c"ascii_mode", entry.ascii_mode);
            }
        }
        id
    }

    pub(crate) fn lookup(&self, id: IpcId) -> SessionId {
        self.entries.get(&id).map_or(0, |entry| entry.session_id)
    }

    pub(crate) fn remove(&mut self, engine: &SessionEngine<'_>, id: IpcId) {
        if let Some(entry) = self.entries.remove(&id) {
            engine.destroy(entry.session_id);
        }
        self.active = 0;
    }

    pub(crate) fn close_all(&mut self, engine: &SessionEngine<'_>) {
        for entry in self.entries.values() {
            engine.destroy(entry.session_id);
        }
        self.clear();
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.active = 0;
        // IDs remain monotonic across runtime shutdown and restart.
    }

    pub(crate) fn active(&self) -> IpcId {
        self.active
    }

    pub(crate) fn set_active(&mut self, id: IpcId) {
        self.active = if self.entries.contains_key(&id) {
            id
        } else {
            0
        };
    }

    pub(crate) fn set_global_ascii(&mut self, value: bool) {
        self.global_ascii = value;
    }

    pub(crate) fn record_ascii(&mut self, id: IpcId, value: bool) {
        if let Some(entry) = self.entries.get_mut(&id) {
            entry.ascii_mode = value;
        }
    }

    pub(crate) fn observe_ascii(&mut self, engine: &SessionEngine<'_>, id: IpcId, value: bool) {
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

    pub(crate) fn set_option(
        &self,
        engine: &SessionEngine<'_>,
        id: IpcId,
        name: &CStr,
        value: bool,
    ) {
        if id == 0 && self.global_ascii && name == c"ascii_mode" {
            for entry in self.entries.values() {
                engine.set_option(entry.session_id, name, value);
            }
        } else {
            let session_id = self.lookup(if id == 0 { self.active } else { id });
            if session_id != 0 {
                engine.set_option(session_id, name, value);
            }
        }
    }

    pub(crate) fn synced(&self, id: IpcId) -> bool {
        self.entries
            .get(&id)
            .is_some_and(|entry| entry.style_synced)
    }

    pub(crate) fn set_synced(&mut self, id: IpcId, value: bool) {
        if let Some(entry) = self.entries.get_mut(&id) {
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
        let first = registry.allocate(17);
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
        let second = registry.allocate(17);
        assert_eq!(second, first + 1);
        registry.set_active(first);
        assert_eq!(registry.active(), 0);
        assert_eq!(registry.allocate(0), 0);
    }

    #[test]
    fn recycled_native_pointer_does_not_revive_a_stale_client() {
        let mut registry = SessionRegistry::new(42);
        let old = registry.allocate(9);
        registry.set_active(old);
        registry.set_synced(old, true);
        let new = registry.allocate(9);
        assert_ne!(old, new);
        assert_eq!(registry.lookup(old), 0);
        assert_eq!(registry.lookup(new), 9);
        assert_eq!(registry.active(), 0);
        assert!(!registry.synced(new));
    }

    #[test]
    fn exhaustion_never_reuses_an_id_or_creates_a_zero_id() {
        let mut registry = SessionRegistry::new(0);
        registry.next = u32::MAX;
        assert_eq!(registry.allocate(1), u32::MAX);
        registry.clear();
        assert_eq!(registry.allocate(2), 0);
        let mut high = SessionRegistry::new(u32::MAX - 1);
        assert_eq!(high.allocate(3), u32::MAX);
        assert_eq!(high.allocate(4), 1);
    }
}
