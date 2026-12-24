//! Optional cross-session schema selection. Only an actual user-originated
//! schema notification changes the shared selection; synchronization never does.
use rime_api::{DetailedNotification, SessionId};
use std::{
    collections::{HashSet, VecDeque},
    ffi::{CStr, CString},
};

#[derive(Default)]
pub(crate) struct GlobalSchema {
    pub enabled: bool,
    pub selected: Option<CString>,
    pub current: HashSet<SessionId>,
    pub pending: VecDeque<DetailedNotification>,
}

impl GlobalSchema {
    pub fn select(&mut self, id: SessionId, schema: &CStr) {
        if self.selected.as_deref() != Some(schema) {
            self.selected = Some(schema.to_owned());
            self.current.clear();
        }
        self.current.insert(id);
    }

    pub fn collect(
        &mut self,
        events: VecDeque<DetailedNotification>,
        origin: Option<SessionId>,
        silent: Option<SessionId>,
    ) {
        for detail in events {
            let event = &detail.event;
            if event.session_id.is_some() && event.session_id == silent {
                continue;
            }
            if event.kind == "schema"
                && event.session_id.is_some()
                && event.session_id == origin
                && let Some((name, _)) = event.value.split_once('/')
                && !name.is_empty()
                && !name.starts_with('.')
                && let Ok(schema) = CString::new(name)
                && let Some(id) = origin
            {
                self.select(id, &schema);
            }
            // Preserve the native notification queue's bounded lifetime while
            // retaining notifications for the existing presentation visitor.
            if self.pending.len() == 256 {
                self.pending.pop_front();
            }
            self.pending.push_back(detail);
        }
    }
}
