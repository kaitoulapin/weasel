//! Presentation state and policy, independent of the native window.
use std::ffi::CStr;

use rime_api::Config;

use crate::policy::{Notice, Policy};
use crate::registry::{IpcId, SessionRegistry};
use crate::session::NotificationMessage;

pub(crate) mod theme;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub(crate) enum SchemaChange {
    Unchanged,
    Selector,
    Reload,
}

pub struct Presentation {
    pub(crate) dark: bool,
    last_schema: Vec<u8>,
    notification_time: i32,
}

impl Default for Presentation {
    fn default() -> Self {
        Self {
            dark: false,
            last_schema: Vec::new(),
            notification_time: 1200,
        }
    }
}

impl Presentation {
    pub(crate) fn configure(&mut self, config: &Config<'_>) {
        self.notification_time = config
            .integer_cstr(c"show_notifications_time")
            .ok()
            .flatten()
            .unwrap_or(1200);
    }

    pub(crate) fn remember_schema(&mut self, schema: &CStr) {
        self.last_schema.clear();
        self.last_schema.extend_from_slice(schema.to_bytes());
    }

    pub(crate) fn observe_schema(
        &mut self,
        registry: &mut SessionRegistry,
        id: IpcId,
        schema: &CStr,
    ) -> SchemaChange {
        if self.last_schema == schema.to_bytes() {
            return SchemaChange::Unchanged;
        }
        registry.set_synced(id, false);
        self.remember_schema(schema);
        if schema == c".default" {
            SchemaChange::Selector
        } else {
            SchemaChange::Reload
        }
    }

    pub(crate) fn session_style_finished(registry: &mut SessionRegistry, id: IpcId, ascii: bool) {
        registry.record_ascii(id, ascii);
        registry.set_synced(id, false);
    }

    #[cfg(feature = "native-test-api")]
    pub(crate) fn notification_time(&self) -> i32 {
        self.notification_time
    }

    pub(crate) fn notice(
        &self,
        policy: &Policy,
        message: &NotificationMessage,
        adding: bool,
        counting: bool,
    ) -> (Notice, bool, i32) {
        let (notice, show) = policy.notice(
            message.kind.to_bytes(),
            message.value.to_bytes(),
            message.option_name.to_bytes(),
            adding,
            counting,
        );
        (notice, show, if show { self.notification_time } else { 0 })
    }

    pub(crate) fn schema_timeout(&self, policy: &Policy) -> i32 {
        if policy.schema_notice() && self.notification_time > 0 {
            self.notification_time
        } else {
            0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_changes_preserve_global_cache_and_selector_exception() {
        let mut state = Presentation::default();
        let mut registry = SessionRegistry::new(42);
        for (schema, expected) in [
            (c"", SchemaChange::Unchanged),
            (c"one", SchemaChange::Reload),
            (c"one", SchemaChange::Unchanged),
            (c".default", SchemaChange::Selector),
            (c".default", SchemaChange::Unchanged),
            (c"one", SchemaChange::Reload),
            (c"", SchemaChange::Reload),
        ] {
            assert_eq!(state.observe_schema(&mut registry, 0, schema), expected);
        }
        state.remember_schema(c"other");
        assert_eq!(
            state.observe_schema(&mut registry, 0, c"other"),
            SchemaChange::Unchanged
        );
    }
}
