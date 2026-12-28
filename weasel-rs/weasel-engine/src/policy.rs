//! Application-specific options and notification decisions, independent of UI.
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{CStr, CString};

use rime_api::Config;
use rime_api::SessionId;

use crate::SessionEngine;

type Options = BTreeMap<CString, bool>;

#[derive(Default)]
pub struct Policy {
    app_options: BTreeMap<Vec<u8>, Options>,
    last_app: Vec<u8>,
    notifications: BTreeSet<Vec<u8>>,
    base_notifications: BTreeSet<Vec<u8>>,
    pub(crate) discard_preedit_on_external_termination: bool,
}

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Notice {
    None = 0,
    DeployStart,
    DeploySuccess,
    DeployFailure,
    Schema,
    Option,
    Ascii,
    FullShape,
}

impl Policy {
    pub fn load_app_options(&mut self, config: &Config<'_>) {
        self.discard_preedit_on_external_termination =
            weasel_config::frontend_deploy::rabbit_version_valid(
                config
                    .string("rabbit_config_version")
                    .ok()
                    .flatten()
                    .as_deref(),
                config.string("config_version").ok().flatten().as_deref(),
            ) && config
                .boolean_cstr(c"discard_preedit_on_external_termination")
                .ok()
                .flatten()
                .unwrap_or(false);
        self.app_options.clear();
        for app in config
            .map_entries("app_options")
            .ok()
            .flatten()
            .unwrap_or_default()
        {
            let Some(name) = app.key else { continue };
            let options = self
                .app_options
                .entry(name.as_bytes().to_ascii_lowercase())
                .or_default();
            for entry in config
                .map_entries(&app.path)
                .ok()
                .flatten()
                .unwrap_or_default()
            {
                let Some(name) = entry.key.and_then(|key| CString::new(key).ok()) else {
                    continue;
                };
                if let Ok(Some(value)) = config.boolean(&entry.path) {
                    options.insert(name, value);
                }
            }
        }
    }

    fn options(&self, app: &[u8]) -> Option<&Options> {
        if app.iter().any(u8::is_ascii_uppercase) {
            self.app_options.get(&app.to_ascii_lowercase())
        } else {
            self.app_options.get(app)
        }
    }

    pub fn configure_client(
        &self,
        engine: &SessionEngine,
        id: SessionId,
        app: &CStr,
        inline: bool,
    ) {
        if !app.is_empty() {
            if let Some(runtime) = engine.runtime() {
                let _ = runtime.set_property(id, c"client_app", app);
            }
            if let Some(options) = self.options(app.to_bytes()) {
                for (key, value) in options {
                    engine.set_option(id, key, *value);
                }
            }
        }
        Self::set_inline(engine, id, inline);
    }

    pub fn set_inline(engine: &SessionEngine, id: SessionId, inline: bool) {
        engine.set_option(id, c"inline_preedit", inline);
        engine.set_option(id, c"soft_cursor", !inline);
    }

    /// Preserve the legacy application > schema > base precedence, including
    /// the name cache and the unconditional update for an app override.
    pub fn inline(
        &mut self,
        engine: &SessionEngine,
        id: SessionId,
        force: bool,
        base: bool,
    ) -> Option<bool> {
        let runtime = engine.runtime()?;
        let mut app = [0u8; 50];
        let _ = runtime.property_into(id, c"client_app", &mut app[..49]);
        let app = CStr::from_bytes_until_nul(&app).ok()?;
        if !force && self.last_app == app.to_bytes() {
            return None;
        }
        self.last_app = app.to_bytes().to_vec();
        if !app.is_empty()
            && let Some(value) = self
                .options(app.to_bytes())
                .and_then(|opts| opts.get(c"inline_preedit"))
        {
            engine.set_option(id, c"inline_preedit", *value);
            return Some(*value);
        }
        let value = engine
            .status(id)
            .and_then(|status| {
                let schema = status.schema_id_view()?.as_c_str();
                let config = runtime.open_schema_cstr(schema).ok().flatten()?;
                config.boolean_cstr(c"style/inline_preedit").ok().flatten()
            })
            .unwrap_or(base);
        Some(value)
    }

    /// Apply both librime inline options when the renderer's effective style
    /// changes, preserving the old application override and name cache.
    pub(crate) fn apply_inline(
        &mut self,
        engine: &SessionEngine,
        id: SessionId,
        force: bool,
        base: bool,
        current: bool,
        has_ui: bool,
    ) -> bool {
        let inline = self.inline(engine, id, force, base).unwrap_or(current);
        if inline != current && has_ui {
            Self::set_inline(engine, id, inline);
        }
        inline
    }

    pub fn load_notifications(&mut self, config: &Config<'_>, initialize: bool) {
        let explicit = config.boolean_cstr(c"show_notifications").ok().flatten();
        let mut items = BTreeSet::new();
        if explicit.is_none() {
            for entry in config
                .list_entries("show_notifications")
                .ok()
                .flatten()
                .unwrap_or_default()
            {
                let Ok(path) = CString::new(entry.path) else {
                    continue;
                };
                // Match the old bounded native read; keep a terminator even
                // if an unusually long scalar fills the entire buffer.
                let mut buffer = [0u8; 257];
                if config
                    .string_into(&path, &mut buffer[..256])
                    .unwrap_or(false)
                    && let Ok(value) = CStr::from_bytes_until_nul(&buffer)
                {
                    items.insert(value.to_bytes().to_vec());
                }
            }
        }
        self.update_notifications(explicit, items, initialize);
    }

    fn update_notifications(
        &mut self,
        explicit: Option<bool>,
        mut items: BTreeSet<Vec<u8>>,
        initialize: bool,
    ) {
        if let Some(enabled) = explicit {
            items.clear();
            if enabled {
                items.insert(b"always".to_vec());
            }
        } else if items.is_empty() {
            if initialize {
                items.insert(b"always".to_vec());
            } else {
                items.clone_from(&self.base_notifications);
            }
        }
        if initialize {
            self.base_notifications.clone_from(&items);
        }
        self.notifications = items;
    }

    pub fn schema_notice(&self) -> bool {
        self.notifications.contains(b"schema".as_slice())
    }

    /// Decide what to present independently of the window. A deployment
    /// notice bypasses the option filter, not the existing countdown.
    pub(crate) fn notice(
        &self,
        kind: &[u8],
        value: &[u8],
        option: &[u8],
        adding: bool,
        counting: bool,
    ) -> (Notice, bool) {
        if kind.is_empty() || value.is_empty() {
            return (Notice::None, false);
        }
        let notice = match (kind, value) {
            (b"deploy", b"start") => Notice::DeployStart,
            (b"deploy", b"success") => Notice::DeploySuccess,
            (b"deploy", b"failure") => Notice::DeployFailure,
            (b"schema", _) => Notice::Schema,
            (b"option", b"ascii_mode" | b"!ascii_mode") => Notice::Ascii,
            (b"option", b"full_shape" | b"!full_shape") => Notice::FullShape,
            (b"option", _) => Notice::Option,
            _ => Notice::None,
        };
        let allowed = kind == b"deploy"
            || (!adding
                && (self.notifications.contains(option)
                    || self.notifications.contains(b"always".as_slice())));
        (notice, allowed && (!counting || notice == Notice::Ascii))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notification_filters_and_countdown_match_legacy_policy() {
        let mut policy = Policy::default();
        policy.update_notifications(None, BTreeSet::new(), true);
        assert_eq!(
            policy.notice(b"option", b"full_shape", b"full_shape", false, false),
            (Notice::FullShape, true)
        );
        assert_eq!(
            policy.notice(b"option", b"full_shape", b"full_shape", false, true),
            (Notice::FullShape, false)
        );
        assert_eq!(
            policy.notice(b"option", b"!ascii_mode", b"ascii_mode", false, true),
            (Notice::Ascii, true)
        );
        assert_eq!(
            policy.notice(b"option", b"ascii_mode", b"ascii_mode", true, false),
            (Notice::Ascii, false)
        );
        policy.update_notifications(Some(false), BTreeSet::new(), false);
        assert_eq!(
            policy.notice(b"deploy", b"success", b"", true, false),
            (Notice::DeploySuccess, true)
        );
        assert_eq!(
            policy.notice(b"deploy", b"success", b"", true, true),
            (Notice::DeploySuccess, false)
        );
        assert!(
            !policy
                .notice(b"option", b"ascii_mode", b"ascii_mode", false, false)
                .1
        );
        policy.update_notifications(None, BTreeSet::from([b"schema".to_vec()]), false);
        assert!(policy.schema_notice());
        assert!(
            !policy
                .notice(b"option", b"ascii_mode", b"ascii_mode", false, false)
                .1
        );
        policy.update_notifications(None, BTreeSet::new(), false);
        assert!(!policy.schema_notice());
        assert!(
            policy
                .notice(b"option", b"ascii_mode", b"ascii_mode", false, false)
                .1
        );
        assert_eq!(
            policy.notice(b"", b"", b"", false, false),
            (Notice::None, false)
        );
    }
}
