//! Temporary native adapter for typed session-style snapshots.
use super::config::WeaselConfig;
use crate::{
    EnginePolicy, Presentation, SessionEngine, SessionRegistry, SessionStyles, StyleLayer,
};
use std::ffi::CStr;
use weasel_core::Style;

pub(super) fn create_session_styles() -> Box<SessionStyles> {
    Box::new(SessionStyles::default())
}

impl SessionStyles {
    pub(super) fn base_snapshot(&self) -> Style {
        self.base().clone()
    }
    pub(super) fn capture_base(&mut self, style: &Style) {
        self.set_base(style);
    }
    pub(super) fn style_snapshot(&mut self, id: u32) -> Style {
        self.get(id).clone()
    }
    pub(super) fn active_snapshot(&self, id: u32) -> Style {
        self.active(id).clone()
    }
    pub(super) fn style_ids(&self) -> Vec<u32> {
        self.ids()
    }
    pub(super) fn erase_client_style(&mut self, id: u32) {
        self.erase(id);
    }
    pub(super) fn clear_client_styles(&mut self) {
        self.clear();
    }
    // SAFETY contract is imposed on the C++ caller by the CXX declaration.
    pub(super) unsafe fn prepare_client_style(
        &mut self,
        registry: &SessionRegistry,
        id: u32,
    ) -> bool {
        self.prepare(registry, id)
    }
    pub(super) fn set_client_capability(&mut self, id: u32, inline: bool) {
        let style = self.get(id);
        if inline {
            style.client_caps |= 1;
        } else {
            style.client_caps &= !1;
        }
    }
    pub(super) unsafe fn base_layer_config(
        &mut self,
        config: &WeaselConfig<'_>,
        layer: i32,
        name: &[u8],
        palette: &[u32],
    ) -> bool {
        let (Some(config), Ok(name), Ok(palette)) = (
            config.get(),
            CStr::from_bytes_with_nul(name),
            palette.try_into(),
        ) else {
            return false;
        };
        let layer = match layer {
            0 => StyleLayer::Base,
            1 => StyleLayer::Schema,
            2 => StyleLayer::Colors,
            _ => return false,
        };
        self.base_layer(config, layer, name, palette)
    }
    pub(super) unsafe fn refresh_client_style(
        &mut self,
        presentation: &mut Presentation,
        policy: &mut EnginePolicy,
        engine: &SessionEngine,
        registry: &mut SessionRegistry,
        id: u32,
        created: bool,
        palette: &[u32],
        intermediate: &mut Style,
        applied: &mut bool,
    ) -> bool {
        let Ok(palette) = palette.try_into() else {
            return false;
        };
        let Some(style) =
            self.refresh(presentation, policy, engine, registry, id, created, palette)
        else {
            return false;
        };
        *applied = style.is_some();
        if let Some(style) = style {
            *intermediate = style;
        }
        true
    }
    pub(super) unsafe fn schema_client_style(
        &mut self,
        presentation: &Presentation,
        policy: &mut EnginePolicy,
        engine: &SessionEngine,
        id: u32,
        schema: &[u8],
        palette: &[u32],
        intermediate: &mut Style,
    ) -> bool {
        let (Ok(schema), Ok(palette)) = (CStr::from_bytes_with_nul(schema), palette.try_into())
        else {
            return false;
        };
        if let Some(style) = self.schema(presentation, policy, engine, id, schema, palette) {
            *intermediate = style;
            true
        } else {
            false
        }
    }
    pub(super) unsafe fn inline_client_style(
        &mut self,
        policy: &mut EnginePolicy,
        engine: &SessionEngine,
        session: usize,
        id: u32,
        force: bool,
    ) {
        self.apply_inline(policy, engine, session, id, force);
    }
}
