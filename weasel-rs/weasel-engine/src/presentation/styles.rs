#![forbid(unsafe_code)]
//! Owned session styles and typed configuration resolution. The platform
//! supplies a palette snapshot, not a graphics or Rime handle.
use super::theme::{self, Icon, Layer};
use crate::ConfigRead;
use crate::{EnginePolicy, Presentation, SessionEngine, SessionRegistry};
use std::{borrow::Cow, cell::RefCell, collections::BTreeMap, ffi::CStr, path::Path};
use weasel_core::{PaletteConfig, Style, StyleConfig, apply_colors, apply_style};

struct RimeConfig<'a>(&'a dyn ConfigRead);
impl StyleConfig for RimeConfig<'_> {
    fn text(&self, key: &str) -> Option<Cow<'_, str>> {
        self.0.string(key).ok().flatten().map(Cow::Owned)
    }
    fn integer(&self, key: &str) -> Option<i32> {
        self.0.integer(key).ok().flatten()
    }
    fn boolean(&self, key: &str) -> Option<bool> {
        self.0.boolean(key).ok().flatten()
    }
}

/// Default/base and per-IPC-session style storage live together.
#[derive(Default)]
pub struct SessionStyles {
    base: Style,
    sessions: BTreeMap<u32, Style>,
}
impl SessionStyles {
    pub fn base(&self) -> &Style {
        &self.base
    }
    pub fn set_base(&mut self, style: &Style) {
        self.base = style.clone();
    }
    pub fn ids(&self) -> Vec<u32> {
        self.sessions.keys().copied().collect()
    }
    pub fn get(&mut self, id: u32) -> &mut Style {
        self.sessions.entry(id).or_default()
    }
    pub fn active(&self, id: u32) -> &Style {
        self.sessions.get(&id).unwrap_or(&self.base)
    }
    pub fn erase(&mut self, id: u32) {
        self.sessions.remove(&id);
    }
    pub fn clear(&mut self) {
        self.sessions.clear();
    }
    pub fn prepare(&mut self, registry: &SessionRegistry, id: u32) -> bool {
        self.sessions
            .retain(|&id, _| id == 0 || registry.lookup(id) != 0);
        self.sessions.insert(id, self.base.clone());
        self.base.values.inline_preedit
    }

    pub fn base_layer(
        &mut self,
        config: &dyn ConfigRead,
        layer: Layer,
        name: &CStr,
        palette: [u32; 9],
    ) -> bool {
        let raw = RimeConfig(config);
        let cfg = PaletteConfig::new(&raw, palette);
        if layer == Layer::Base {
            apply_style(&cfg, &mut self.base, true, name.to_bytes());
            true
        } else {
            apply_colors(&cfg, &mut self.base, name.to_bytes())
        }
    }

    /// Resolve schema overlays and icons, retaining the intermediate schema
    /// style published by the old native host before color and icon overrides.
    pub fn schema(
        &mut self,
        presentation: &Presentation,
        policy: &mut EnginePolicy,
        engine: &SessionEngine,
        id: u32,
        schema: &CStr,
        palette: [u32; 9],
    ) -> Option<Style> {
        let intermediate = RefCell::new(None);
        let resolved = RefCell::new(self.get(id).clone());
        let base = self.base.clone();
        theme::schema(
            engine,
            schema,
            presentation.dark,
            |config, layer, name| {
                let raw = RimeConfig(config);
                let cfg = PaletteConfig::new(&raw, palette);
                let mut style = resolved.borrow_mut();
                if layer == Layer::Schema {
                    policy.load_notifications(config, false);
                    *style = base.clone();
                    apply_style(&cfg, &mut style, false, name.to_bytes());
                    *intermediate.borrow_mut() = Some(style.clone());
                } else {
                    let _ = apply_colors(&cfg, &mut style, name.to_bytes());
                }
                true
            },
            |kind, name| {
                let path = name.and_then(|name| {
                    let (shared, user) = engine.data_dirs()?;
                    let resource = String::from_utf8_lossy(name.to_bytes());
                    [user, shared]
                        .into_iter()
                        .map(|root| root.join(resource.as_ref()))
                        .find(|path| path.is_file())
                });
                let value = path.as_deref().map_or_else(Vec::new, wide_path);
                let mut style = resolved.borrow_mut();
                match kind {
                    Icon::Native => style.current_zhung_icon = value,
                    Icon::Ascii => style.current_ascii_icon = value,
                    Icon::Full => style.current_full_icon = value,
                    Icon::Half => style.current_half_icon = value,
                }
                true
            },
        );
        *self.get(id) = resolved.into_inner();
        intermediate.into_inner()
    }

    pub fn apply_inline(
        &mut self,
        policy: &mut EnginePolicy,
        engine: &SessionEngine,
        session: rime_api::SessionId,
        id: u32,
        force: bool,
    ) {
        let base = self.base.values.inline_preedit;
        let style = self.get(id);
        style.values.inline_preedit = policy.apply_inline(
            engine,
            session,
            force,
            base,
            style.values.inline_preedit,
            true,
        );
    }

    /// Refresh a session context; only a valid runtime status can invalidate
    /// its style archive. Return the transient schema style, if any.
    pub fn refresh(
        &mut self,
        state: &mut crate::EngineState,
        id: u32,
        created: bool,
        palette: [u32; 9],
    ) -> Option<Option<Style>> {
        let crate::EngineState {
            engine,
            registry,
            policy,
            presentation,
        } = state;
        let session = registry.lookup(id);
        let status = engine.status(session)?;
        let schema = status.schema_id_view();
        if created {
            presentation.remember_schema(schema.map_or(c"", |name| name.as_c_str()));
        } else {
            self.sessions.insert(id, self.base.clone());
        }
        let intermediate = if created || schema.is_some() {
            self.schema(
                presentation,
                policy,
                engine,
                id,
                schema.map_or(c"", |name| name.as_c_str()),
                palette,
            )
        } else {
            None
        };
        self.apply_inline(policy, engine, session, id, true);
        EnginePolicy::set_inline(engine, session, self.get(id).values.inline_preedit);
        Presentation::session_style_finished(registry, id, status.is_ascii_mode);
        Some(intermediate)
    }
}

#[cfg(windows)]
fn wide_path(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str().encode_wide().collect()
}
#[cfg(not(windows))]
fn wide_path(path: &Path) -> Vec<u16> {
    path.to_string_lossy().encode_utf16().collect()
}
