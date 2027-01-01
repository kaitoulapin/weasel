#![forbid(unsafe_code)]
//! Server-facing presentation policy over the independent engine owners.
//! All effects are owned snapshots; the caller can forward them to an HWND
//! owner without retaining any Rime or mutable session reference.
use crate::{ConfigRead, RendererPreferences};
use crate::{
    EnginePolicy, EngineState, ServiceState, SessionStyles, StartupOptions, build_response,
};
use crate::{NativeEffects, SessionCommand, dispatch_session, initialize_service, stop_service};
use crate::{
    policy::Notice,
    presentation::{
        SchemaChange,
        theme::{self, Layer},
    },
};
use rime_api::{Traits, errors::Result};
use std::{
    ffi::CStr,
    time::{Duration, Instant},
};
use weasel_config::frontend_snapshot::FrontendSnapshot;
use weasel_core::{
    Style,
    candidate::frame::{FrameContent, FrameStatus},
};

#[derive(Clone, Debug)]
pub struct NotificationFrame {
    pub content: FrameContent,
    pub status: FrameStatus,
    pub style: Style,
    pub mode: u8,
}
#[derive(Clone, Debug)]
pub enum UiEffect {
    Preferences(RendererPreferences),
    Frame {
        frame: Box<NotificationFrame>,
        show_ms: Option<u32>,
    },
    Hide,
    Tray {
        visible: bool,
        disabled: bool,
        ascii: bool,
        chinese_icon: Vec<u16>,
        ascii_icon: Vec<u16>,
        delayed: bool,
    },
}
pub struct EngineProfile {
    pub shared: String,
    pub user: String,
    pub log: String,
    pub distribution_name: String,
    pub distribution_code: String,
    pub version: String,
}
impl EngineProfile {
    fn traits(self) -> Result<Traits> {
        let mut traits = Traits::new();
        traits.set_shared_data_dir(&self.shared)?;
        traits.set_user_data_dir(&self.user)?;
        traits.set_log_dir(&self.log)?;
        traits.set_distribution_name(&self.distribution_name)?;
        traits.set_distribution_code_name(&self.distribution_code)?;
        traits.set_distribution_version(&self.version)?;
        traits.set_app_name("rime.weasel")?;
        // This API uses the shared data directory as the prebuilt data root.
        traits.set_prebuilt_data_dir(&self.shared)?;
        Ok(traits)
    }
}

pub struct Frontend {
    pub state: EngineState,
    styles: SessionStyles,
    style: Style,
    status: FrameStatus,
    content: FrameContent,
    palette: [u32; 9],
    preferences: RendererPreferences,
    pending_frontend: Option<FrontendSnapshot>,
    notices: [Vec<u16>; 3],
    deadline: Option<Instant>,
    effects: Vec<UiEffect>,
}
impl Frontend {
    pub fn prepare(
        profile: EngineProfile,
        pid: u32,
        palette: [u32; 9],
        notices: [Vec<u16>; 3],
    ) -> Result<Self> {
        Ok(Self::new(
            EngineState::prepare(profile.traits()?, pid)?,
            palette,
            notices,
        ))
    }
    pub fn new(state: EngineState, palette: [u32; 9], notices: [Vec<u16>; 3]) -> Self {
        Self {
            state,
            styles: SessionStyles::default(),
            style: Style::default(),
            status: FrameStatus::default(),
            content: FrameContent::default(),
            palette,
            preferences: RendererPreferences::default(),
            pending_frontend: None,
            notices,
            deadline: None,
            effects: Vec::new(),
        }
    }
    pub fn preferences(&self) -> &RendererPreferences {
        &self.preferences
    }
    pub fn state(&self) -> ServiceState {
        self.state.engine.service_state()
    }
    pub fn drain_effects(&mut self) -> Vec<UiEffect> {
        std::mem::take(&mut self.effects)
    }
    pub fn initialize(&mut self, blocked: bool, dark: bool, resume: bool) -> crate::StartupResult {
        let result = initialize_service(
            &mut self.state.engine,
            &mut self.state.registry,
            &mut self.state.policy,
            &mut self.state.presentation,
            StartupOptions {
                deployer_running: blocked,
                resume_only: resume,
                render: true,
                dark,
            },
            |config, layer, name| {
                if layer == Layer::Base {
                    self.preferences = RendererPreferences::from_config(Some(config));
                    self.effects
                        .push(UiEffect::Preferences(self.preferences.clone()));
                    self.styles.set_base(&self.style);
                }
                let _ = self.styles.base_layer(config, layer, name, self.palette);
                self.style = self.styles.base().clone();
                true
            },
        );
        self.status.disabled = result.state != ServiceState::Ready;
        if result.style_loaded {
            self.styles.set_base(&self.style);
            // Warm the hidden graphics owner, even when mailbox events coalesce.
            self.effects.push(UiEffect::Hide);
            self.frame(None);
        }
        if result.attempted && resume {
            self.refresh(0, false);
        } else {
            self.tray(0);
        }
        result
    }
    pub fn stop(&mut self) {
        self.pending_frontend = None;
        stop_service(&mut self.state.engine, &mut self.state.registry);
        self.styles.clear();
        self.refresh(0, false);
    }
    pub fn close_sessions(&mut self) {
        self.state.registry.close_all(&self.state.engine);
        self.styles.clear();
    }
    pub fn reload_render_preferences(&mut self, expected: u32) -> bool {
        if self.state() != ServiceState::Ready {
            return false;
        }
        let Ok(snapshot) = self.state.engine.compile_frontend() else {
            return false;
        };
        let prefs = RendererPreferences::from_config(Some(snapshot.effective()));
        if u32::from(prefs.mode) | (u32::from(prefs.priority) << 8) != expected {
            return false;
        }
        // Renderer preferences have always been safe to switch during input.
        // Other edits in the same source snapshot wait for a safe boundary.
        self.pending_frontend = Some(snapshot);
        self.apply_pending_frontend();
        if self.pending_frontend.is_some() {
            self.preferences = prefs;
            self.effects
                .push(UiEffect::Preferences(self.preferences.clone()));
        }
        true
    }

    /// Accept a fully compiled snapshot without stopping or reopening Rime.
    /// When any session is composing, apply it after that composition ends.
    pub fn reload_frontend_config(&mut self) -> bool {
        if self.state() != ServiceState::Ready {
            return false;
        }
        let Ok(snapshot) = self.state.engine.compile_frontend() else {
            return false;
        };
        self.pending_frontend = Some(snapshot);
        self.apply_pending_frontend();
        true
    }

    fn apply_pending_frontend(&mut self) {
        if self.pending_frontend.is_none() {
            return;
        }
        if self
            .styles
            .ids()
            .into_iter()
            .filter(|&id| id != 0)
            .any(|id| {
                self.state
                    .engine
                    .status(self.state.registry.lookup(id))
                    .is_some_and(|status| status.is_composing)
            })
        {
            return;
        }
        let snapshot = self
            .pending_frontend
            .take()
            .expect("checked pending snapshot");
        self.state.engine.replace_frontend(snapshot);
        let Some(config) = self.state.engine.frontend_config() else {
            return;
        };
        self.state.policy.load_app_options(config);
        self.state.policy.load_notifications(config, true);
        self.state.registry.set_global_ascii(
            config
                .boolean("global_ascii")
                .ok()
                .flatten()
                .unwrap_or(false),
        );
        self.state.engine.set_global_schema(
            config
                .boolean("global_schema")
                .ok()
                .flatten()
                .unwrap_or(false),
        );
        self.state.presentation.configure(config);
        self.preferences = RendererPreferences::from_config(Some(config));
        self.effects
            .push(UiEffect::Preferences(self.preferences.clone()));
        self.styles.set_base(&Style::default());
        theme::base(
            config,
            self.state.presentation.dark,
            |config, layer, name| {
                let _ = self.styles.base_layer(config, layer, name, self.palette);
                true
            },
        );
        let active = self.state.registry.active();
        for id in self.styles.ids().into_iter().filter(|&id| id != active) {
            self.refresh_style(id, false);
        }
        if active != 0 {
            self.refresh_style(active, false);
        }
        self.style = self.styles.active(active).clone();
        self.tray(self.state.registry.lookup(active));
        if self.counting() {
            self.frame(None);
        }
    }
    pub fn theme(&mut self, palette: [u32; 9], dark: bool) {
        if palette == self.palette && dark == self.state.presentation.dark {
            return;
        }
        self.palette = palette;
        if self.state() != ServiceState::Ready {
            return;
        }
        self.state.presentation.dark = dark;
        if let Some(config) = self.state.engine.frontend_config() {
            theme::base(config, dark, |config, layer, name| {
                if layer == Layer::Base {
                    self.preferences = RendererPreferences::from_config(Some(config));
                    self.effects
                        .push(UiEffect::Preferences(self.preferences.clone()));
                    self.styles.set_base(&self.style);
                }
                let _ = self.styles.base_layer(config, layer, name, palette);
                self.style = self.styles.base().clone();
                true
            });
        }
        for id in self.styles.ids() {
            self.refresh_style(id, false);
        }
        self.style = self.styles.active(self.state.registry.active()).clone();
        if self.counting() {
            self.frame(None);
        }
    }
    pub fn create_session(
        &mut self,
        app: &CStr,
    ) -> Option<(std::num::NonZeroU32, u32, Option<crate::EncodedResponse>)> {
        let id = self.state.registry.create(&self.state.engine)?;
        let previous = self.state.registry.active();
        let inline = self.styles.prepare(&self.state.registry, id.get());
        let session = self.state.registry.lookup(id.get());
        self.state
            .policy
            .configure_client(&self.state.engine, session, app, inline);
        self.refresh_style(id.get(), true);
        self.style = self.styles.get(id.get()).clone();
        let reply = self.response(id.get());
        self.refresh(id.get(), true);
        self.state.registry.set_active(id.get());
        Some((id, previous, reply))
    }
    pub fn rollback_session(&mut self, id: std::num::NonZeroU32, previous: u32) {
        self.state
            .registry
            .discard_unpublished(&self.state.engine, id, previous);
        self.styles.erase(id.get());
    }
    pub fn command(
        &mut self,
        id: u32,
        command: SessionCommand<'_>,
    ) -> (bool, Option<crate::EncodedResponse>) {
        let plan = dispatch_session(&self.state.engine, &mut self.state.registry, id, command);
        let target = plan.target();
        let effects = plan.native_effects();
        if effects.contains(NativeEffects::RELOAD_STYLE) {
            self.refresh_style(target, false);
            self.style = self.styles.get(target).clone();
        }
        let response = effects
            .contains(NativeEffects::RESPOND)
            .then(|| self.response(target))
            .flatten();
        if effects.contains(NativeEffects::REFRESH) {
            self.refresh(target, false);
        }
        if effects.contains(NativeEffects::ERASE_STYLE) {
            self.styles.erase(target);
        }
        plan.finish_activation(&mut self.state.registry);
        self.apply_pending_frontend();
        (plan.handled(), response)
    }
    fn response(&mut self, id: u32) -> Option<crate::EncodedResponse> {
        build_response(
            &self.state.engine,
            &mut self.state.registry,
            id,
            self.styles.get(id),
            self.preferences.mode,
            self.state.policy.discard_preedit_on_external_termination,
        )
    }
    fn refresh_style(&mut self, id: u32, created: bool) {
        if let Some(style) = self
            .styles
            .refresh(&mut self.state, id, created, self.palette)
        {
            if let Some(style) = style {
                self.style = style;
            }
            if created {
                self.tray(self.state.registry.lookup(id));
            }
        }
    }
    fn counting(&self) -> bool {
        self.deadline
            .is_some_and(|deadline| Instant::now() < deadline)
    }
    fn frame(&mut self, timeout: Option<u32>) {
        if let Some(timeout) = timeout {
            self.deadline = Some(Instant::now() + Duration::from_millis(u64::from(timeout)));
        }
        self.effects.push(UiEffect::Frame {
            frame: Box::new(NotificationFrame {
                style: self.style.clone(),
                status: self.status.clone(),
                content: self.content.clone(),
                mode: self.preferences.mode,
            }),
            show_ms: timeout,
        });
    }
    fn tray(&mut self, session: usize) {
        self.effects.push(UiEffect::Tray {
            visible: self.style.values.display_tray_icon,
            disabled: self.state() != ServiceState::Ready,
            ascii: self.status.ascii_mode,
            chinese_icon: self.style.current_zhung_icon.clone(),
            ascii_icon: self.style.current_ascii_icon.clone(),
            delayed: crate::dispatch::tray_delayed(&self.state.engine, session),
        });
    }
    pub fn refresh(&mut self, id: u32, adding: bool) {
        let session = self.state.registry.lookup(id);
        if id == 0 {
            self.status.disabled = self.state() != ServiceState::Ready;
        }
        let mut content = FrameContent::default();
        let observed = if let Some(status) = self.state.engine.status(session) {
            let schema = status
                .schema_id_view()
                .map_or(c"", |name| name.as_c_str())
                .to_owned();
            self.status.schema_id = wide(&schema);
            self.status.schema_name = status
                .schema_name_view()
                .map_or_else(Vec::new, |name| wide(name.as_c_str()));
            self.status.ascii_mode = status.is_ascii_mode;
            self.status.composing = status.is_composing;
            self.status.disabled = status.is_disabled;
            self.status.full_shape = status.is_full_shape;
            let change =
                self.state
                    .presentation
                    .observe_schema(&mut self.state.registry, id, &schema);
            Some((schema, change))
        } else {
            None
        };
        if let Some((schema, SchemaChange::Reload)) = observed {
            let inline = self.styles.get(id).values.inline_preedit;
            if let Some(style) = self.styles.schema(
                &self.state.presentation,
                &mut self.state.policy,
                &self.state.engine,
                id,
                &schema,
                self.palette,
            ) {
                self.style = style;
            }
            self.styles.apply_inline(
                &mut self.state.policy,
                &self.state.engine,
                session,
                id,
                true,
            );
            if inline != self.styles.get(id).values.inline_preedit {
                EnginePolicy::set_inline(
                    &self.state.engine,
                    session,
                    self.styles.get(id).values.inline_preedit,
                );
            }
            self.tray(session);
            self.style = self.styles.get(id).clone();
            let timeout = self.state.presentation.schema_timeout(&self.state.policy);
            if timeout > 0 {
                content.auxiliary.text = self.status.schema_name.clone();
                self.content = content.clone();
                self.frame(Some(timeout as u32));
            }
        }
        let style = self.styles.get(id);
        if self.state.engine.option(session, c"inline_preedit") {
            style.client_caps |= 1;
        } else {
            style.client_caps &= !1;
        }
        if let Some(message) = self.state.engine.take_notification() {
            let (notice, show, timeout) = self.state.presentation.notice(
                &self.state.policy,
                &message,
                adding,
                self.counting(),
            );
            match notice {
                Notice::DeployStart => content.auxiliary.text = self.notices[0].clone(),
                Notice::DeploySuccess => content.auxiliary.text = self.notices[1].clone(),
                Notice::DeployFailure => content.auxiliary.text = self.notices[2].clone(),
                Notice::Schema => content.auxiliary.text = self.status.schema_name.clone(),
                Notice::Option => {
                    self.status.icon_type = 0;
                    content.auxiliary.text = wide(&message.label);
                }
                Notice::Ascii => self.status.icon_type = 0,
                Notice::FullShape => {
                    self.status.icon_type = 1;
                    content.auxiliary.text = wide(&message.label);
                }
                Notice::None => {}
            }
            if show {
                self.content = content;
                self.frame((timeout > 0).then_some(timeout as u32));
                self.tray(session);
                return;
            }
        }
        if !self.counting() {
            self.effects.push(UiEffect::Hide);
            self.content = content;
            self.frame(None);
        }
        self.tray(session);
    }
}
fn wide(text: &CStr) -> Vec<u16> {
    text.to_string_lossy().encode_utf16().collect()
}
