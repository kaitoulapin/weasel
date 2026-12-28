use crate::appearance::{ColorWatch, Palette, SystemColors};
use crate::localization::{tr, tr_args};
use crate::motion;
use crate::scrollbar::Scrollbar;
use crate::worker::{self, WorkerError};
use gpui::{
    AnimationExt, AnyElement, Context, ElementId, Image, ImageFormat, Render, SharedString, Task,
    Window, div, img, prelude::*, px,
};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};
use weasel_config::{Config, Error, Folder, SwitcherDetails, ThemeSlot, Themes};
use weasel_core::localization::FluentArgs;

mod behavior;
#[cfg(feature = "vello")]
mod experimental;
mod preferences;
use preferences::{PreferenceSnapshot, PreferenceState};

macro_rules! localized {
    ($id:literal, $($key:literal => $value:expr),+ $(,)?) => {{
        let mut args = FluentArgs::new();
        $(args.set($key, $value);)+
        tr_args($id, &args)
    }};
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Page {
    #[default]
    Maintenance,
    Schemes,
    Themes,
    Dictionaries,
    Behavior,
    #[cfg(feature = "vello")]
    Experimental,
}

impl Page {
    pub(crate) fn from_launch_args(mut args: impl Iterator<Item = OsString>) -> Option<Self> {
        match (args.next(), args.next(), args.next()) {
            (Some(flag), Some(page), None) if flag == "--page" => match page.to_str() {
                Some("maintenance") => Some(Self::Maintenance),
                Some("schemes") => Some(Self::Schemes),
                Some("themes") => Some(Self::Themes),
                Some("dictionaries") => Some(Self::Dictionaries),
                Some("behavior") => Some(Self::Behavior),
                #[cfg(feature = "vello")]
                Some("experimental") => Some(Self::Experimental),
                _ => None,
            },
            _ => None,
        }
    }

    fn title(self) -> String {
        tr(match self {
            Self::Maintenance => "page-maintenance",
            Self::Schemes => "page-schemes",
            Self::Themes => "page-themes",
            Self::Dictionaries => "page-dictionaries",
            Self::Behavior => "page-behavior",
            #[cfg(feature = "vello")]
            Self::Experimental => "page-experimental",
        })
    }

    fn glyph(self) -> &'static str {
        match self {
            Self::Maintenance => "\u{e90f}",
            Self::Schemes => "\u{e765}",
            Self::Themes => "\u{e771}",
            Self::Dictionaries => "\u{e7bc}",
            Self::Behavior => "\u{e92e}",
            #[cfg(feature = "vello")]
            Self::Experimental => "\u{e9ca}",
        }
    }

    fn navigation_image(self, high_contrast: bool) -> Option<Arc<Image>> {
        if high_contrast {
            return None;
        }

        static MAINTENANCE: OnceLock<Arc<Image>> = OnceLock::new();
        static SCHEMES: OnceLock<Arc<Image>> = OnceLock::new();
        static THEMES: OnceLock<Arc<Image>> = OnceLock::new();
        static DICTIONARIES: OnceLock<Arc<Image>> = OnceLock::new();
        static BEHAVIOR: OnceLock<Arc<Image>> = OnceLock::new();
        #[cfg(feature = "vello")]
        static EXPERIMENTAL: OnceLock<Arc<Image>> = OnceLock::new();
        let (cache, svg): (&OnceLock<Arc<Image>>, &[u8]) = match self {
            Self::Maintenance => (
                &MAINTENANCE,
                include_bytes!("../assets/fluent/wrench-screwdriver.svg"),
            ),
            Self::Schemes => (
                &SCHEMES,
                include_bytes!("../assets/fluent/text-edit-style.svg"),
            ),
            Self::Themes => (&THEMES, include_bytes!("../assets/fluent/paint-brush.svg")),
            Self::Behavior => (
                &BEHAVIOR,
                include_bytes!("../assets/fluent/input-behavior.svg"),
            ),
            #[cfg(feature = "vello")]
            Self::Experimental => (
                &EXPERIMENTAL,
                include_bytes!("../assets/fluent/experiment.svg"),
            ),
            Self::Dictionaries => (
                &DICTIONARIES,
                include_bytes!("../assets/fluent/book-database.svg"),
            ),
        };
        Some(
            cache
                .get_or_init(|| Arc::new(Image::from_bytes(ImageFormat::Svg, svg.to_vec())))
                .clone(),
        )
    }

    fn navigation_icon(self, high_contrast: bool) -> AnyElement {
        let glyph = self.glyph();
        let Some(icon) = self.navigation_image(high_contrast) else {
            return fluent_icon(glyph).into_any_element();
        };
        // GPUI's image renderer keeps SVG gradients and fills. Its svg()
        // element uses a tintable mask instead, which would lose the palette.
        div()
            .size(px(20.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .child(
                img(icon)
                    .size(px(19.))
                    .with_loading(move || fluent_icon(glyph).into_any_element())
                    .with_fallback(move || fluent_icon(glyph).into_any_element()),
            )
            .into_any_element()
    }

    fn section_title(self) -> String {
        tr(match self {
            Self::Maintenance => "section-maintenance",
            Self::Schemes => "section-schemes",
            Self::Themes => "section-themes",
            Self::Dictionaries => "section-dictionaries",
            Self::Behavior => "section-behavior",
            #[cfg(feature = "vello")]
            Self::Experimental => "section-experimental",
        })
    }

    fn description(self) -> String {
        tr(match self {
            Self::Maintenance => "detail-maintenance",
            Self::Schemes => "detail-schemes",
            Self::Themes => "detail-themes",
            Self::Dictionaries => "detail-dictionaries",
            Self::Behavior => "detail-behavior",
            #[cfg(feature = "vello")]
            Self::Experimental => "detail-experimental",
        })
    }
}

fn slot_glyph(slot: ThemeSlot) -> &'static str {
    match slot {
        ThemeSlot::Light => "\u{e706}",
        ThemeSlot::Dark => "\u{e708}",
    }
}

#[derive(Clone, Default)]
struct ThemeDraft {
    light: Option<String>,
    dark: Option<String>,
}

impl ThemeDraft {
    fn get(&self, slot: ThemeSlot) -> Option<&str> {
        match slot {
            ThemeSlot::Light => self.light.as_deref(),
            ThemeSlot::Dark => self.dark.as_deref(),
        }
    }

    fn choose(&mut self, slot: ThemeSlot, id: &str, current: Option<&str>) {
        let pending = match slot {
            ThemeSlot::Light => &mut self.light,
            ThemeSlot::Dark => &mut self.dark,
        };
        // Selecting the currently applied theme is how a user undoes a draft.
        *pending = (current != Some(id)).then(|| id.to_owned());
    }

    fn is_dirty(&self) -> bool {
        self.light.is_some() || self.dark.is_some()
    }

    /// Open the selected preset, including a pending selection. With no dark
    /// override, the dark slot follows the effective light preset.
    fn edit_target<'a>(&self, themes: &'a Themes, slot: ThemeSlot) -> Option<&'a (String, String)> {
        let light = self.get(ThemeSlot::Light).or(themes.light.as_deref());
        let id = match slot {
            ThemeSlot::Light => light,
            ThemeSlot::Dark => self
                .get(ThemeSlot::Dark)
                .or(themes.dark.as_deref())
                .or(light),
        }?;
        themes.available.iter().find(|(key, _)| key == id)
    }
}

/// Refresh after package acquisition without losing unsaved selection or order.
fn update_scheme_draft(draft: &mut Vec<String>, previous: Option<&[String]>, enabled: &[String]) {
    if previous.is_none_or(|previous| draft == previous) {
        *draft = enabled.to_vec();
    }
}

enum Update {
    Schemes(SwitcherDetails),
    SchemesAcquired(SwitcherDetails),
    Themes(Themes),
    Dictionaries(Vec<String>),
    DictionaryMerged(weasel_config::Result<Vec<String>>),
    SchemesApplied(Vec<String>),
    ThemesApplied(ThemeDraft),
    Preferences(PreferenceSnapshot),
    Behavior(weasel_config::InputBehavior),
    BehaviorSaved(weasel_config::InputBehavior),
    #[cfg(feature = "vello")]
    Experimental(weasel_config::RenderPreferences),
    #[cfg(feature = "vello")]
    ExperimentalSaved(weasel_config::RenderPreferences),
    UserDirectory(PathBuf),
    DisplayLanguage {
        preference: Option<weasel_config::UiLanguage>,
        effective: weasel_config::UiLanguage,
    },
    AutomaticUpdateChecks(bool),
    Done(String),
    FileWritten {
        message: String,
        path: PathBuf,
    },
}

enum DictionaryFile {
    MergeSnapshot,
    ImportTable(String),
    ExportTable(String),
}

fn export_file_name(dictionary: &str) -> String {
    format!("{dictionary}_export.txt")
}

impl DictionaryFile {
    fn dialog(&self, window: &Window) -> rfd::AsyncFileDialog {
        let dialog = rfd::AsyncFileDialog::new().set_parent(window);
        let dialog = match self {
            Self::MergeSnapshot => dialog
                .set_title(tr("dictionary-merge-picker"))
                .add_filter(tr("file-snapshot"), &["userdb.txt"])
                .add_filter(tr("file-legacy-snapshot"), &["userdb.kct.snapshot"]),
            Self::ImportTable(name) => dialog
                .set_title(localized!("dictionary-import-picker", "name" => name.as_str()))
                .add_filter(tr("file-text"), &["txt"]),
            Self::ExportTable(name) => dialog
                .set_title(tr("dictionary-export-picker"))
                .set_file_name(export_file_name(name))
                .add_filter(tr("file-text"), &["txt"]),
        };
        dialog.add_filter(tr("file-all"), &["*"])
    }

    fn apply(self, config: Config, path: &Path) -> weasel_config::Result<Update> {
        match self {
            Self::MergeSnapshot => {
                config.restore(path)?;
                // A snapshot can create a dictionary that was not in the list.
                Ok(Update::DictionaryMerged(config.dictionaries()))
            }
            Self::ImportTable(name) => {
                let count = config.import(&name, path)?;
                Ok(Update::Done(
                    localized!("dictionary-imported", "name" => name.as_str(), "count" => count),
                ))
            }
            Self::ExportTable(name) => {
                let count = config.export(&name, path)?;
                Ok(Update::FileWritten {
                    message: localized!("dictionary-exported", "count" => count, "path" => path.to_string_lossy().into_owned()),
                    path: path.to_owned(),
                })
            }
        }
    }
}

/// Opening Explorer is independent of maintenance. Only failures affect layout.
#[derive(Default)]
struct FolderLaunch {
    pending: bool,
    error: Option<String>,
}

impl FolderLaunch {
    fn begin(&mut self) -> bool {
        if self.pending {
            return false;
        }
        self.pending = true;
        true
    }

    /// Returns whether visible feedback changed; success normally needs no redraw.
    fn finish(&mut self, result: Result<(), String>) -> bool {
        self.pending = false;
        let error = result.err();
        let changed = self.error != error;
        self.error = error;
        changed
    }
}

/// Each page owns its scroll position. Keep the mapping exhaustive so a new
/// page cannot compile until it has a scrollbar of its own.
#[derive(Default)]
struct PageScrollbars {
    maintenance: Scrollbar,
    schemes: Scrollbar,
    themes: Scrollbar,
    dictionaries: Scrollbar,
    behavior: Scrollbar,
    #[cfg(feature = "vello")]
    experimental: Scrollbar,
}

impl PageScrollbars {
    fn get(&self, page: Page) -> &Scrollbar {
        match page {
            Page::Maintenance => &self.maintenance,
            Page::Schemes => &self.schemes,
            Page::Themes => &self.themes,
            Page::Dictionaries => &self.dictionaries,
            Page::Behavior => &self.behavior,
            #[cfg(feature = "vello")]
            Page::Experimental => &self.experimental,
        }
    }
}

pub struct Settings {
    mica: bool,
    rendered_language: weasel_config::UiLanguage,
    colors: SystemColors,
    _color_updates: Option<Task<()>>,
    page: Page,
    page_generation: u64,
    pending_page: Option<Page>,
    scrollbars: PageScrollbars,
    schemes: Option<SwitcherDetails>,
    expanded_scheme: Option<String>,
    draft: Vec<String>,
    themes: Option<Themes>,
    theme_draft: ThemeDraft,
    editor_open: bool,
    dictionaries: Option<Vec<String>>,
    busy: bool,
    report: Option<Result<String, String>>,
    folder_launch: FolderLaunch,
    preferences: PreferenceState,
    behavior: Option<weasel_config::InputBehavior>,
    #[cfg(feature = "vello")]
    render_preferences: Option<weasel_config::RenderPreferences>,
    #[cfg(feature = "vello")]
    experimental_dropdowns: experimental::ExperimentalDropdowns,
    #[cfg(feature = "vello")]
    render_status: Option<weasel_config::RenderStatus>,
    #[cfg(feature = "vello")]
    render_status_task: Task<()>,
    output_path: Option<PathBuf>,
}

impl Settings {
    pub(crate) fn new(window: &Window, mica: bool, page: Page, cx: &mut Context<Self>) -> Self {
        let view = cx.weak_entity();
        // Once the window exits, there is no subprocess left to finish a
        // deployment. Keep it alive until the worker has resumed Weasel.
        window.on_window_should_close(cx, move |_, cx| {
            view.upgrade().is_none_or(|view| {
                let state = view.read(cx);
                !state.busy && !state.editor_open
            })
        });
        let mut colors = SystemColors::default();
        let color_updates = ColorWatch::new().map(|(watch, updates)| {
            colors = watch.read();
            cx.spawn(async move |this, cx| {
                while updates.recv().await.is_ok() {
                    let latest = watch.read();
                    if this
                        .update(cx, |state, cx| {
                            if state.colors != latest {
                                state.colors = latest;
                                cx.notify();
                            }
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
        });
        let mut settings = Self {
            mica,
            rendered_language: crate::localization::language(),
            colors,
            _color_updates: color_updates,
            page,
            page_generation: 0,
            pending_page: None,
            scrollbars: Default::default(),
            schemes: None,
            expanded_scheme: None,
            draft: Vec::new(),
            themes: None,
            theme_draft: ThemeDraft::default(),
            editor_open: false,
            dictionaries: None,
            busy: false,
            report: None,
            folder_launch: FolderLaunch::default(),
            preferences: PreferenceState::default(),
            behavior: None,
            #[cfg(feature = "vello")]
            render_preferences: None,
            #[cfg(feature = "vello")]
            experimental_dropdowns: Default::default(),
            #[cfg(feature = "vello")]
            render_status: None,
            #[cfg(feature = "vello")]
            render_status_task: Task::ready(()),
            output_path: None,
        };
        #[cfg(feature = "vello")]
        settings.watch_experimental_status(cx);
        settings.refresh(cx);
        settings
    }

    fn close_settings_popups(&mut self, cx: &mut Context<Self>) {
        self.close_language_popup(cx);
        #[cfg(feature = "vello")]
        self.close_experimental_popup(cx);
    }

    fn settings_popup_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        #[cfg(feature = "vello")]
        if self.page == Page::Experimental {
            return self.experimental_popup_key(key, cx);
        }
        self.language_popup_key(key, cx)
    }

    fn settings_popup(&self, p: &Palette, cx: &Context<Self>) -> Option<AnyElement> {
        #[cfg(feature = "vello")]
        if self.page == Page::Experimental {
            return self.experimental_popup(p, cx);
        }
        self.language_popup(p, cx)
    }

    fn run(
        &mut self,
        cx: &mut Context<Self>,
        operation: impl FnOnce(Config) -> weasel_config::Result<Update> + Send + 'static,
    ) {
        if self.busy {
            return;
        }
        self.close_settings_popups(cx);
        self.report = None;
        self.output_path = None;
        self.busy = true;

        // A deployment or a named-pipe wait must not block the GPUI event loop.
        // Only one operation runs at a time; the library owns the native locks.
        let job = cx
            .background_executor()
            .spawn(async move { worker::run(|| operation(Config)) });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |state, cx| {
                state.busy = false;
                match result {
                    Ok(Update::Schemes(schemes)) => {
                        state.draft.clone_from(&schemes.enabled);
                        state.expanded_scheme = None;
                        state.schemes = Some(schemes);
                    }
                    Ok(Update::SchemesAcquired(schemes)) => {
                        let previous = state.schemes.as_ref().map(|s| s.enabled.as_slice());
                        update_scheme_draft(&mut state.draft, previous, &schemes.enabled);
                        state.schemes = Some(schemes);
                        state.expanded_scheme = None;
                        state.report = Some(Ok(tr("schemes-acquisition-finished")));
                    }
                    Ok(Update::Themes(themes)) => {
                        state.themes = Some(themes);
                        state.theme_draft = ThemeDraft::default();
                    }
                    Ok(Update::Dictionaries(names)) => state.dictionaries = Some(names),
                    Ok(Update::DictionaryMerged(names)) => {
                        state.report = Some(match names {
                            Ok(names) => {
                                state.dictionaries = Some(names);
                                Ok(tr("dictionary-merged"))
                            }
                            Err(error) => Err(localized!("dictionary-merged-refresh-failed", "error" => error.to_string())),
                        });
                    }
                    Ok(Update::SchemesApplied(ids)) => {
                        if let Some(schemes) = &mut state.schemes {
                            schemes.enabled = ids;
                        }
                        state.report = Some(Ok(tr("schemes-applied")));
                    }
                    Ok(Update::ThemesApplied(draft)) => {
                        if let Some(themes) = &mut state.themes {
                            if let Some(light) = draft.light {
                                themes.light = Some(light);
                            }
                            if let Some(dark) = draft.dark {
                                themes.dark = Some(dark);
                            }
                        }
                        state.theme_draft = ThemeDraft::default();
                        state.report = Some(Ok(tr("themes-applied")));
                    }
                    Ok(Update::Preferences(snapshot)) => {
                        if crate::localization::select(snapshot.effective_language) {
                            cx.refresh_windows();
                        }
                        state.preferences.snapshot = Some(snapshot);
                    }
                    Ok(Update::Behavior(behavior)) => state.behavior = Some(behavior),
                    Ok(Update::BehaviorSaved(behavior)) => { state.behavior = Some(behavior); state.report = Some(Ok(tr("behavior-saved"))); },
                    #[cfg(feature = "vello")]
                    Ok(Update::Experimental(backend)) => state.render_preferences = Some(backend),
                    #[cfg(feature = "vello")]
                    Ok(Update::ExperimentalSaved(backend)) => { state.render_preferences = Some(backend); state.report = Some(Ok(tr("experimental-saved"))); },
                    Ok(Update::UserDirectory(path)) => state.directory_changed(path),
                    Ok(Update::DisplayLanguage { preference, effective }) => state.language_changed(preference, effective, cx),
                    Ok(Update::AutomaticUpdateChecks(enabled)) => state.update_checks_changed(enabled),
                    Ok(Update::Done(message)) => state.report = Some(Ok(message)),
                    Ok(Update::FileWritten { message, path }) => {
                        state.report = Some(Ok(message));
                        state.output_path = Some(path);
                    }
                    Err(WorkerError::Operation(Error::DeployerBusy | Error::MaintenanceBusy)) => {
                        state.report = Some(Err(tr("operation-busy")));
                    }
                    Err(err) => state.report = Some(Err(localized!("operation-error", "error" => err.to_string()))),
                }
                state.finish_pending_page(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Open a folder without changing any maintenance or navigation state.
    fn open_folder(&mut self, folder: Folder, cx: &mut Context<Self>) {
        if self.busy || !self.folder_launch.begin() {
            return;
        }
        let job = cx
            .background_executor()
            .spawn(async move { worker::run(|| Config.open_folder(folder)) });
        cx.spawn(async move |this, cx| {
            let result = job
                .await
                .map_err(|error| localized!("operation-error", "error" => error.to_string()));
            let _ = this.update(cx, |state, cx| {
                if state.folder_launch.finish(result) {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Launch requests never interrupt an operation or discard a draft.
    pub(crate) fn request_page(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.busy {
            self.pending_page = Some(page);
        } else if self.page != page {
            self.select_page(page, cx);
        }
    }

    fn finish_pending_page(&mut self, cx: &mut Context<Self>) {
        if !self.busy
            && let Some(page) = self.pending_page.take()
        {
            self.request_page(page, cx);
        }
    }

    fn select_page(&mut self, page: Page, cx: &mut Context<Self>) {
        self.close_settings_popups(cx);
        if self.page != page {
            self.page_generation = self.page_generation.wrapping_add(1).max(1);
            self.page = page;
        }
        #[cfg(feature = "vello")]
        self.watch_experimental_status(cx);
        self.report = None;
        self.output_path = None;
        match page {
            Page::Maintenance | Page::Behavior => self.refresh(cx),
            #[cfg(feature = "vello")]
            Page::Experimental => self.refresh(cx),
            Page::Schemes if self.schemes.is_none() => self.refresh(cx),
            Page::Themes if self.themes.is_none() => self.refresh(cx),
            Page::Dictionaries => self.refresh(cx),
            _ => cx.notify(),
        }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        match self.page {
            Page::Maintenance => {
                self.run(cx, |_| PreferenceSnapshot::read().map(Update::Preferences))
            }
            Page::Behavior => self.run(cx, |config| config.input_behavior().map(Update::Behavior)),
            #[cfg(feature = "vello")]
            Page::Experimental => self.run(cx, |config| {
                config.render_preferences().map(Update::Experimental)
            }),
            Page::Schemes => self.run(cx, |config| config.switcher_details().map(Update::Schemes)),
            Page::Themes => self.run(cx, |config| config.themes().map(Update::Themes)),
            Page::Dictionaries => {
                self.run(cx, |config| config.dictionaries().map(Update::Dictionaries))
            }
        }
    }

    fn choose_dictionary_file(
        &mut self,
        operation: DictionaryFile,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let dialog = operation.dialog(window);
        self.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            // The modal dialog only chooses a path. Maintenance starts after
            // confirmation and never runs when the user cancels.
            let file = match &operation {
                DictionaryFile::ExportTable(_) => dialog.save_file().await,
                _ => dialog.pick_file().await,
            };
            let _ = this.update(cx, |state, cx| {
                state.busy = false;
                if let Some(file) = file {
                    let path = file.path().to_owned();
                    state.run(cx, move |config| operation.apply(config, &path));
                }
                state.finish_pending_page(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn current_theme(&self, slot: ThemeSlot) -> Option<&str> {
        let themes = self.themes.as_ref()?;
        match slot {
            ThemeSlot::Light => themes.light.as_deref(),
            ThemeSlot::Dark => themes.dark.as_deref(),
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct ButtonStyle {
    pub(crate) enabled: bool,
    pub(crate) primary: bool,
}

fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    style: ButtonStyle,
    palette: &Palette,
    action: impl Fn(&mut Settings, &mut Context<Settings>) + 'static,
    cx: &Context<Settings>,
) -> impl IntoElement {
    let label = label.into();
    button_content(id, label.clone(), label, style, palette, action, cx)
}

fn button_content(
    id: impl Into<ElementId>,
    accessible_label: SharedString,
    content: impl IntoElement,
    style: ButtonStyle,
    palette: &Palette,
    action: impl Fn(&mut Settings, &mut Context<Settings>) + 'static,
    cx: &Context<Settings>,
) -> impl IntoElement {
    window_button_content(
        id,
        accessible_label,
        content,
        style,
        palette,
        move |state, _, cx| action(state, cx),
        cx,
    )
}

fn file_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    style: ButtonStyle,
    palette: &Palette,
    action: impl Fn(&mut Settings, &Window, &mut Context<Settings>) + 'static,
    cx: &Context<Settings>,
) -> impl IntoElement {
    let label = label.into();
    window_button_content(id, label.clone(), label, style, palette, action, cx)
}

fn window_button_content(
    id: impl Into<ElementId>,
    accessible_label: SharedString,
    content: impl IntoElement,
    style: ButtonStyle,
    palette: &Palette,
    action: impl Fn(&mut Settings, &Window, &mut Context<Settings>) + 'static,
    cx: &Context<Settings>,
) -> impl IntoElement {
    themed_button(
        id,
        accessible_label,
        content,
        style,
        palette,
        move |state, window, cx| {
            if !state.busy {
                action(state, window, cx);
            }
        },
        cx,
    )
}

pub(crate) fn themed_button<V: 'static>(
    id: impl Into<ElementId>,
    accessible_label: SharedString,
    content: impl IntoElement,
    style: ButtonStyle,
    palette: &Palette,
    action: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
    cx: &Context<V>,
) -> impl IntoElement {
    let (fg, fill, outline) = if !style.enabled {
        (
            palette.disabled_text,
            palette.disabled_fill,
            palette.disabled_outline,
        )
    } else if style.primary {
        (palette.on_accent, palette.accent, palette.accent)
    } else {
        (palette.fg, palette.surface, palette.outline)
    };
    let id: ElementId = id.into();
    div()
        .id(id.clone())
        .accessibility_id(id.to_string())
        .role(gpui::Role::Button)
        .aria_label(accessible_label)
        .flex_none()
        .px_3()
        .py_1()
        .rounded_md()
        .border_1()
        .border_color(outline)
        .bg(fill)
        .text_color(fg)
        .when(style.enabled, |el| {
            el.focusable()
                .tab_stop(true)
                .focus_visible(|s| {
                    s.border_color(if style.primary {
                        palette.on_accent
                    } else {
                        palette.accent
                    })
                })
                .cursor_pointer()
                .when(!style.primary, |el| el.hover(|s| s.bg(palette.hover)))
                .on_click(cx.listener(move |state, _, window, cx| action(state, window, cx)))
        })
        .child(content)
}

pub(crate) fn fluent_icon(glyph: &'static str) -> gpui::Div {
    // These glyphs are shared by the Windows 10 MDL2 and Fluent icon fonts.
    div()
        .w(px(20.))
        .flex_none()
        .font_family("Segoe MDL2 Assets")
        .text_size(px(16.))
        .child(glyph)
}

/// Fluent navigation selection mark. The parent must be relatively positioned.
/// Center the fixed-size mark even when the row grows to fit multiple lines.
pub(crate) fn selection_indicator(color: gpui::Rgba) -> gpui::Div {
    div()
        .absolute()
        .left_0()
        .top_0()
        .bottom_0()
        .w(px(3.))
        .flex()
        .items_center()
        .child(div().w(px(3.)).h(px(16.)).rounded_full().bg(color))
}

fn card(palette: &Palette) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap_3()
        .min_h(px(58.))
        .px_4()
        .py_2()
        .rounded_md()
        .border_1()
        .border_color(palette.outline)
        .bg(palette.card_fill)
}

fn label(
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    palette: &Palette,
) -> gpui::Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(div().truncate().child(title.into()))
        .child(
            div()
                .text_sm()
                .text_color(palette.muted)
                .truncate()
                .child(detail.into()),
        )
}

fn empty(text: impl Into<SharedString>, palette: &Palette) -> impl IntoElement {
    card(palette).text_color(palette.muted).child(text.into())
}

impl Settings {
    fn maintenance_page(&self, p: &Palette, cx: &Context<Self>) -> AnyElement {
        let mut content = div().flex().flex_col().gap_1();
        type Operation = fn(Config) -> weasel_config::Result<()>;
        let operations: [(_, _, _, _, _, Operation); 2] = [
            (
                "deploy",
                "\u{e72c}",
                "deploy",
                "deploy-description",
                "deploy-done",
                Config::deploy,
            ),
            (
                "sync",
                "\u{e895}",
                "sync",
                "sync-description",
                "sync-done",
                Config::sync,
            ),
        ];
        for (id, glyph, title, description, done, operation) in operations {
            content = content.child(
                card(p)
                    .child(fluent_icon(glyph))
                    .child(label(tr(title), tr(description), p))
                    .child(button(
                        id,
                        tr(title),
                        ButtonStyle {
                            enabled: !self.busy,
                            primary: false,
                        },
                        p,
                        move |state, cx| {
                            state.run(cx, move |config| {
                                operation(config)?;
                                Ok(Update::Done(tr(done)))
                            })
                        },
                        cx,
                    )),
            );
        }
        content = content.child(
            div()
                .mt_4()
                .mb_2()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(tr("section-folders")),
        );
        if let Some(error) = &self.folder_launch.error {
            content = content.child(
                card(p).text_color(p.error).child(
                    div()
                        .id("folder-error")
                        .flex_1()
                        .min_w_0()
                        .whitespace_normal()
                        .overflow_x_hidden()
                        .overflow_y_scroll()
                        .max_h(px(84.))
                        .child(error.clone()),
                ),
            );
        }
        for (id, glyph, title, description, folder) in [
            (
                "open-user-folder",
                "\u{e77b}",
                "folder-user",
                "folder-user-description",
                Folder::User,
            ),
            (
                "open-program-folder",
                "\u{e71d}",
                "folder-program",
                "folder-program-description",
                Folder::Program,
            ),
            (
                "open-log-folder",
                "\u{e8a5}",
                "folder-log",
                "folder-log-description",
                Folder::Log,
            ),
        ] {
            content = content.child(
                card(p)
                    .child(fluent_icon(glyph))
                    .child(label(tr(title), tr(description), p))
                    .child(button_content(
                        id,
                        tr(title).into(),
                        tr("folder-open"),
                        ButtonStyle {
                            enabled: !self.busy,
                            primary: false,
                        },
                        p,
                        move |state, cx| state.open_folder(folder, cx),
                        cx,
                    )),
            );
        }
        content
            .child(self.preferences_section(p, cx))
            .into_any_element()
    }

    fn scheme_page(&self, p: &Palette, cx: &Context<Self>) -> AnyElement {
        let mut list = div().flex().flex_col().gap_2().child(
            card(p)
                .child(fluent_icon("\u{e896}"))
                .child(label(
                    tr("schemes-acquisition-title"),
                    tr("schemes-acquisition-description"),
                    p,
                ))
                .child(button(
                    "get-more-schemes",
                    tr("schemes-acquisition-button"),
                    ButtonStyle {
                        enabled: !self.busy,
                        primary: false,
                    },
                    p,
                    |state, cx| {
                        state.run(cx, |config| {
                            config
                                .acquire_schemes_interactively()
                                .map(Update::SchemesAcquired)
                        });
                    },
                    cx,
                )),
        );
        let Some(schemes) = &self.schemes else {
            return list
                .child(empty(tr("schemes-not-loaded"), p))
                .into_any_element();
        };
        list = list.child(
            card(p)
                .child(div().flex_1().child(tr("scheme-hotkeys")))
                .child(
                    div()
                        .text_sm()
                        .text_color(p.muted)
                        .whitespace_normal()
                        .child(
                            schemes
                                .hotkeys
                                .clone()
                                .unwrap_or_else(|| tr("scheme-no-hotkeys")),
                        ),
                ),
        );
        let mut all: Vec<(&str, String)> = self
            .draft
            .iter()
            .map(|id| {
                let name = schemes
                    .available
                    .iter()
                    .find(|entry| entry.schema.id == *id)
                    .map_or_else(|| tr("scheme-missing"), |entry| entry.schema.name.clone());
                (id.as_str(), name)
            })
            .collect();
        all.extend(
            schemes
                .available
                .iter()
                .filter(|entry| !self.draft.contains(&entry.schema.id))
                .map(|entry| (entry.schema.id.as_str(), entry.schema.name.clone())),
        );
        if all.is_empty() {
            list = list.child(empty(tr("schemes-empty"), p));
        }
        for (i, (id, title)) in all.into_iter().enumerate() {
            let enabled = i < self.draft.len();
            let key = id.to_owned();
            let mut row = div()
                .flex()
                .items_center()
                .gap_3()
                .min_h(px(42.))
                .child(label(title, id.to_owned(), p))
                .child(button(
                    ("toggle", i),
                    tr(if enabled { "enabled" } else { "enable" }),
                    ButtonStyle {
                        enabled: !self.busy,
                        primary: enabled,
                    },
                    p,
                    move |state, cx| {
                        if let Some(index) = state.draft.iter().position(|id| id == &key) {
                            state.draft.remove(index);
                        } else {
                            state.draft.push(key.clone());
                        }
                        cx.notify();
                    },
                    cx,
                ));
            if enabled {
                let shift = |delta: isize| {
                    move |state: &mut Settings, cx: &mut Context<Self>| {
                        if let Some(other) = i.checked_add_signed(delta)
                            && i < state.draft.len()
                            && other < state.draft.len()
                        {
                            state.draft.swap(i, other);
                            cx.notify();
                        }
                    }
                };
                row = row
                    .child(button_content(
                        ("up", i),
                        tr("move-up").into(),
                        "↑",
                        ButtonStyle {
                            enabled: !self.busy && i > 0,
                            primary: false,
                        },
                        p,
                        shift(-1),
                        cx,
                    ))
                    .child(button_content(
                        ("down", i),
                        tr("move-down").into(),
                        "↓",
                        ButtonStyle {
                            enabled: !self.busy && i + 1 < self.draft.len(),
                            primary: false,
                        },
                        p,
                        shift(1),
                        cx,
                    ));
            }
            if let Some(details) = schemes.available.iter().find(|entry| entry.schema.id == id) {
                let expanded = self.expanded_scheme.as_deref() == Some(id);
                let key = id.to_owned();
                row = row.child(button_content(
                    ("scheme-details", i),
                    tr(if expanded {
                        "scheme-hide-details"
                    } else {
                        "scheme-show-details"
                    })
                    .into(),
                    if expanded { "⌃" } else { "⌄" },
                    ButtonStyle {
                        enabled: !self.busy,
                        primary: false,
                    },
                    p,
                    move |state, cx| {
                        state.expanded_scheme =
                            if state.expanded_scheme.as_deref() == Some(key.as_str()) {
                                None
                            } else {
                                Some(key.clone())
                            };
                        cx.notify();
                    },
                    cx,
                ));
                let mut scheme_card = card(p).flex_col().items_stretch().gap_2().child(row);
                if expanded {
                    scheme_card = scheme_card.child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .border_t_1()
                            .border_color(p.outline)
                            .pt_3()
                            .pb_1()
                            .gap_2()
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(p.muted)
                                    .child(tr("scheme-author")),
                            )
                            .child(
                                div().w_full().whitespace_normal().child(
                                    details
                                        .author
                                        .clone()
                                        .unwrap_or_else(|| tr("scheme-no-metadata")),
                                ),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(p.muted)
                                    .child(tr("scheme-description")),
                            )
                            .child(
                                div().w_full().whitespace_normal().child(
                                    details
                                        .description
                                        .clone()
                                        .unwrap_or_else(|| tr("scheme-no-metadata")),
                                ),
                            ),
                    );
                }
                list = list.child(scheme_card);
            } else {
                list = list.child(card(p).child(row.w_full()));
            }
        }
        list.into_any_element()
    }

    fn page_controls(&self, p: &Palette, cx: &Context<Self>) -> Option<AnyElement> {
        match self.page {
            Page::Schemes => {
                let schemes = self.schemes.as_ref()?;
                Some(
                    card(p)
                        .child(label(
                            localized!("schemes-count", "count" => self.draft.len()),
                            tr("schemes-apply-hint"),
                            p,
                        ))
                        .child(button(
                            "apply-schemes",
                            tr("apply-schemes"),
                            ButtonStyle {
                                enabled: !self.busy
                                    && !self.draft.is_empty()
                                    && self.draft != schemes.enabled,
                                primary: true,
                            },
                            p,
                            |state, cx| {
                                let ids = state.draft.clone();
                                state.run(cx, move |config| {
                                    config.set_schemes(&ids)?;
                                    Ok(Update::SchemesApplied(ids))
                                });
                            },
                            cx,
                        ))
                        .into_any_element(),
                )
            }
            Page::Themes => {
                let themes = self.themes.as_ref()?;
                let mut rows = div().flex().flex_col().gap_2();
                for slot in [ThemeSlot::Light, ThemeSlot::Dark] {
                    let name = |id| {
                        themes
                            .available
                            .iter()
                            .find(|(key, _)| key == id)
                            .map_or(id, |(_, name)| name.as_str())
                    };
                    let current = match self.current_theme(slot) {
                        Some(id) => name(id).to_owned(),
                        None if slot == ThemeSlot::Dark => tr("theme-follow-light"),
                        None => tr("theme-not-set"),
                    };
                    let description = self.theme_draft.get(slot).map_or_else(
                        || current.clone(),
                        |pending| localized!("theme-pending", "current" => current.as_str(), "pending" => name(pending)),
                    );
                    rows = rows.child(
                        card(p)
                            .child(fluent_icon(slot_glyph(slot)))
                            .child(label(
                                tr(match slot {
                                    ThemeSlot::Light => "current-light-theme",
                                    ThemeSlot::Dark => "current-dark-theme",
                                }),
                                description,
                                p,
                            ))
                            .child(self.theme_edit_button(
                                match slot {
                                    ThemeSlot::Light => "edit-current-light-theme",
                                    ThemeSlot::Dark => "edit-current-dark-theme",
                                },
                                self.theme_draft.edit_target(themes, slot),
                                p,
                                cx,
                            )),
                    );
                }
                Some(rows.into_any_element())
            }
            _ => None,
        }
    }

    pub(crate) fn theme_editor_closed(&mut self, cx: &mut Context<Self>) {
        self.editor_open = false;
        cx.notify();
    }

    fn open_theme_editor(
        &mut self,
        id: String,
        name: String,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.editor_open {
            return;
        }
        let owner = match crate::preview::hwnd(window) {
            Ok(owner) => owner,
            Err(error) => {
                self.report = Some(Err(error));
                cx.notify();
                return;
            }
        };
        self.editor_open = true;
        let parent = cx.weak_entity();
        let parent_for_window = parent.clone();
        let options = gpui::WindowOptions {
            window_bounds: Some(gpui::WindowBounds::Windowed(gpui::Bounds::centered(
                None,
                gpui::size(px(840.), px(640.)),
                cx,
            ))),
            window_min_size: Some(gpui::size(px(780.), px(540.))),
            titlebar: Some(gpui::TitlebarOptions {
                title: Some(tr("theme-edit-title").into()),
                ..Default::default()
            }),
            is_minimizable: false,
            ..Default::default()
        };
        let task = cx.open_window(options, move |window, cx| {
            cx.new(|cx| {
                crate::theme_editor::ThemeEditor::new(
                    parent_for_window,
                    owner,
                    id,
                    name,
                    window,
                    cx,
                )
            })
        });
        cx.spawn(async move |_, cx| {
            if let Err(error) = task.await {
                let _ = parent.update(cx, |state, cx| {
                    state.editor_open = false;
                    state.report = Some(Err(error.to_string()));
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }

    fn theme_edit_button(
        &self,
        id: impl Into<ElementId>,
        theme: Option<&(String, String)>,
        p: &Palette,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let accessible_label = theme.map_or_else(
            || tr("theme-edit-title"),
            |(_, name)| localized!("theme-edit-preset", "name" => name.as_str()),
        );
        let target = theme.cloned();
        window_button_content(
            id,
            accessible_label.into(),
            fluent_icon("\u{e70f}").flex().justify_center(),
            ButtonStyle {
                enabled: target.is_some() && !self.busy && !self.editor_open,
                primary: false,
            },
            p,
            move |state, window, cx| {
                if let Some((id, name)) = &target {
                    state.open_theme_editor(id.clone(), name.clone(), window, cx);
                }
            },
            cx,
        )
    }

    fn theme_page(&self, p: &Palette, cx: &Context<Self>) -> AnyElement {
        let Some(themes) = &self.themes else {
            return empty(tr("theme-not-loaded"), p).into_any_element();
        };
        let mut body = div().flex().flex_col().gap_2();
        if themes.available.is_empty() {
            body = body.child(empty(tr("theme-empty"), p));
        }
        for (i, theme) in themes.available.iter().enumerate() {
            let (id, name) = theme;
            let mut row = card(p).child(label(name.clone(), id.clone(), p));
            for slot in [ThemeSlot::Light, ThemeSlot::Dark] {
                let selected = self
                    .theme_draft
                    .get(slot)
                    .or_else(|| self.current_theme(slot))
                    == Some(id.as_str());
                let key = id.clone();
                row = row.child(button_content(
                    (
                        match slot {
                            ThemeSlot::Light => "choose-light-theme",
                            ThemeSlot::Dark => "choose-dark-theme",
                        },
                        i,
                    ),
                    match slot {
                        ThemeSlot::Light => {
                            localized!("select-light-theme", "name" => name.as_str())
                        }
                        ThemeSlot::Dark => localized!("select-dark-theme", "name" => name.as_str()),
                    }
                    .into(),
                    fluent_icon(slot_glyph(slot)).flex().justify_center(),
                    ButtonStyle {
                        enabled: !self.busy,
                        primary: selected,
                    },
                    p,
                    move |state, cx| {
                        let current = state.current_theme(slot).map(str::to_owned);
                        state.theme_draft.choose(slot, &key, current.as_deref());
                        cx.notify();
                    },
                    cx,
                ));
            }
            row = row.child(self.theme_edit_button(("edit-theme", i), Some(theme), p, cx));
            body = body.child(row);
        }
        body.into_any_element()
    }

    fn dictionary_page(&self, p: &Palette, cx: &Context<Self>) -> AnyElement {
        let Some(names) = &self.dictionaries else {
            let message = if self.busy {
                tr("dictionary-loading")
            } else {
                tr("dictionary-not-loaded")
            };
            return empty(message, p).into_any_element();
        };
        if names.is_empty() {
            return empty(tr("dictionary-empty"), p).into_any_element();
        }
        let mut list = div().flex().flex_col().gap_2();
        for (i, name) in names.iter().enumerate() {
            let backup = name.clone();
            let export = name.clone();
            let import = name.clone();
            let style = ButtonStyle {
                enabled: !self.busy,
                primary: false,
            };
            list = list.child(
                card(p)
                    .child(label(name.clone(), tr("dictionary-rime"), p))
                    .child(button(
                        ("backup", i),
                        tr("dictionary-backup"),
                        style,
                        p,
                        move |state, cx| {
                            let name = backup.clone();
                            state.run(cx, move |config| {
                                config.backup(&name).map(|path| Update::FileWritten {
                                    message: localized!("dictionary-backed-up", "path" => path.to_string_lossy().into_owned()),
                                    path,
                                })
                            });
                        },
                        cx,
                    ))
                    .child(file_button(
                        ("export", i),
                        tr("dictionary-export"),
                        style,
                        p,
                        move |state, window, cx| {
                            state.choose_dictionary_file(
                                DictionaryFile::ExportTable(export.clone()),
                                window,
                                cx,
                            )
                        },
                        cx,
                    ))
                    .child(file_button(
                        ("import", i),
                        tr("dictionary-import"),
                        style,
                        p,
                        move |state, window, cx| {
                            state.choose_dictionary_file(
                                DictionaryFile::ImportTable(import.clone()),
                                window,
                                cx,
                            );
                        },
                        cx,
                    )),
            );
        }
        list.into_any_element()
    }
}

const BRAND_REPOSITORY: &str = "https://github.com/kaitoulapin/weasel";

fn branding(p: &Palette, compact: bool, cx: &Context<Settings>) -> impl IntoElement {
    static LOGO: OnceLock<Arc<Image>> = OnceLock::new();
    let logo = LOGO
        .get_or_init(|| {
            Arc::new(Image::from_bytes(
                ImageFormat::Ico,
                include_bytes!("../../../resource/weasel.ico").to_vec(),
            ))
        })
        .clone();
    let icon = img(logo)
        .size(px(if compact { 32. } else { 44. }))
        .flex_none();
    let title = div()
        .text_size(px(if compact { 18. } else { 22. }))
        .line_height(px(if compact { 22. } else { 26. }))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child(tr("brand-title"));
    let attribution = tr("brand-attribution");
    let subtitle = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x_1()
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(p.muted)
        .child(concat!("v", env!("CARGO_PKG_VERSION"), " ·"))
        .child(
            div()
                .id("brand-repository")
                .accessibility_id("brand-repository")
                .role(gpui::Role::Link)
                .aria_label(attribution.clone())
                .focusable()
                .tab_stop(true)
                .cursor_pointer()
                .hover(|s| s.text_color(p.accent_text).underline())
                .focus_visible(|s| s.text_color(p.accent_text).underline())
                .on_click(cx.listener(|_, _, _, cx| cx.open_url(BRAND_REPOSITORY)))
                .child(attribution),
        );

    // Keep the full-width navigation unchanged at the minimum window size.
    // Only the branding metadata moves below the icon/title on narrow windows.
    let header = div().flex().flex_col().gap_1().pl_2().pb_4().pt_1();
    if compact {
        header
            .child(div().flex().items_center().gap_2().child(icon).child(title))
            .child(subtitle)
    } else {
        header.child(
            div().flex().items_center().gap(px(10.)).child(icon).child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .min_w_0()
                    .flex_1()
                    .child(title)
                    .child(subtitle),
            ),
        )
    }
}

impl Render for Settings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let language = crate::localization::language();
        if self.rendered_language != language {
            self.rendered_language = language;
            window.set_window_title(&tr("window-title"));
        }
        let mut p = Palette::new(window.appearance(), self.colors);
        let contrast = self.colors.high_contrast();
        let mica = self.mica && !contrast;
        if mica {
            // Let the same Mica show across both columns and through the cards.
            p.card_fill.a = 0.70;
            p.hover.a = 0.72;
            p.outline.a = 0.45;
        }
        let compact = window.viewport_size().width < px(860.);
        let nav = div()
            .flex()
            .flex_col()
            .w(if compact { px(164.) } else { px(252.) })
            .flex_none()
            .gap_1()
            .px_2()
            .pt_3()
            .child(branding(&p, compact, cx));
        let mut rows = div()
            .relative()
            .flex()
            .flex_col()
            .gap(px(motion::NAV_ROW_GAP));
        let mut selected_index = 0;
        for (i, page) in [
            Page::Maintenance,
            Page::Schemes,
            Page::Behavior,
            Page::Themes,
            Page::Dictionaries,
            #[cfg(feature = "vello")]
            Page::Experimental,
        ]
        .into_iter()
        .enumerate()
        {
            let selected = page == self.page;
            if selected {
                selected_index = i;
            }
            rows = rows.child(
                div()
                    .id(("nav", i))
                    .accessibility_id(format!("nav-{i}"))
                    .role(gpui::Role::Button)
                    .aria_label(page.title())
                    .relative()
                    .flex()
                    .items_center()
                    .gap_3()
                    .h(px(motion::NAV_ROW_HEIGHT))
                    .pl_3()
                    .pr_2()
                    .rounded_md()
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .when(selected, |el| {
                        el.bg(if contrast { p.accent } else { p.nav_subtle })
                            .when(contrast, |el| {
                                el.text_color(p.on_accent)
                                    .child(selection_indicator(p.on_accent))
                            })
                    })
                    .when(!self.busy, |el| {
                        el.focusable()
                            .tab_stop(true)
                            .focus_visible(|s| {
                                s.border_color(if contrast && selected {
                                    p.on_accent
                                } else {
                                    p.accent
                                })
                            })
                            .cursor_pointer()
                            .when(!contrast, |el| {
                                el.hover(|s| {
                                    s.bg(if selected {
                                        p.nav_subtler
                                    } else {
                                        p.nav_subtle
                                    })
                                })
                                .active(|s| {
                                    s.bg(if selected {
                                        p.nav_subtle
                                    } else {
                                        p.nav_subtler
                                    })
                                })
                            })
                            .on_click(cx.listener(move |state, _, _, cx| {
                                if !state.busy {
                                    state.select_page(page, cx);
                                }
                            }))
                    })
                    .child(page.navigation_icon(contrast))
                    .child(page.title()),
            );
        }
        // One retained indicator moves between rows. The row backgrounds and
        // semantic selection are updated immediately, including high contrast.
        if !contrast {
            rows = rows.child(
                div()
                    .absolute()
                    .left(px(1.0))
                    .w(px(3.0))
                    .h(px(motion::NAV_MARK_HEIGHT))
                    .rounded_full()
                    .bg(p.selection)
                    .with_spring(
                        "navigation-marker",
                        motion::navigation_spring(motion::navigation_offset(selected_index)),
                        |marker, top| marker.top(top),
                    ),
            );
        }
        let nav = nav.child(rows);
        let mut header = div().flex().items_center().gap_3().child(
            div()
                .flex_1()
                .text_size(px(28.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(self.page.title()),
        );
        if self.page == Page::Dictionaries {
            header = header.child(file_button(
                "merge-dictionary-snapshot",
                tr("dictionary-merge"),
                ButtonStyle {
                    enabled: !self.busy,
                    primary: false,
                },
                &p,
                |state, window, cx| {
                    state.choose_dictionary_file(DictionaryFile::MergeSnapshot, window, cx)
                },
                cx,
            ));
        }
        if self.page == Page::Themes && self.theme_draft.is_dirty() {
            header = header.child(button(
                "apply-themes",
                tr("apply"),
                ButtonStyle {
                    enabled: !self.busy,
                    primary: true,
                },
                &p,
                |state, cx| {
                    let draft = state.theme_draft.clone();
                    state.run(cx, move |config| {
                        config.set_themes(draft.light.as_deref(), draft.dark.as_deref())?;
                        Ok(Update::ThemesApplied(draft))
                    });
                },
                cx,
            ));
        }
        let page_has_draft = match self.page {
            Page::Schemes => self
                .schemes
                .as_ref()
                .is_some_and(|schemes| self.draft != schemes.enabled),
            Page::Themes => self.theme_draft.is_dirty(),
            _ => false,
        };
        if page_has_draft {
            header = header.child(button(
                "revert-changes",
                tr("revert-changes"),
                ButtonStyle {
                    enabled: !self.busy,
                    primary: false,
                },
                &p,
                |state, cx| {
                    match state.page {
                        Page::Schemes => {
                            if let Some(schemes) = &state.schemes {
                                state.draft.clone_from(&schemes.enabled);
                            }
                        }
                        Page::Themes => state.theme_draft = ThemeDraft::default(),
                        _ => return,
                    }
                    state.report = None;
                    cx.notify();
                },
                cx,
            ));
        }
        if self.page != Page::Maintenance {
            header = header.child(button(
                "refresh",
                tr("refresh"),
                ButtonStyle {
                    enabled: !self.busy,
                    primary: false,
                },
                &p,
                |state, cx| state.refresh(cx),
                cx,
            ));
        }
        let page_inset = if compact { px(16.) } else { px(24.) };
        let mut frame = div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_3()
            .px(page_inset)
            .pt_4()
            .pb_3()
            .child(header)
            .child(
                div()
                    .text_sm()
                    .text_color(p.muted)
                    .child(self.page.description()),
            );
        if self.busy {
            frame = frame.child(card(&p).text_color(p.accent_text).child(tr("working")));
        } else if let Some(report) = &self.report {
            let (color, message) = match report {
                Ok(message) => (p.accent_text, message),
                Err(message) => (p.error, message),
            };
            frame = frame.child(
                card(&p)
                    .w_full()
                    .min_w_0()
                    .flex_none()
                    .text_color(color)
                    .child(
                        div()
                            .id("operation-message")
                            .flex_1()
                            .min_w_0()
                            .whitespace_normal()
                            .overflow_x_hidden()
                            .overflow_y_scroll()
                            .max_h(px(84.))
                            .child(message.clone()),
                    )
                    .when_some(self.output_path.clone(), |card, path| {
                        card.child(button(
                            "reveal-dictionary-output",
                            tr("reveal-output"),
                            ButtonStyle {
                                enabled: !self.busy,
                                primary: false,
                            },
                            &p,
                            move |_, cx| cx.reveal_path(&path),
                            cx,
                        ))
                    }),
            );
        }
        if let Some(controls) = self.page_controls(&p, cx) {
            frame = frame.child(controls);
        }
        frame = frame.child(
            div()
                .flex_none()
                .mt_4()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(self.page.section_title()),
        );
        let content = match self.page {
            Page::Maintenance => self.maintenance_page(&p, cx),
            Page::Schemes => self.scheme_page(&p, cx),
            Page::Themes => self.theme_page(&p, cx),
            Page::Dictionaries => self.dictionary_page(&p, cx),
            Page::Behavior => self.behavior_page(&p, cx).into_any_element(),
            #[cfg(feature = "vello")]
            Page::Experimental => self.experimental_page(&p, cx).into_any_element(),
        };
        let page_name = match self.page {
            Page::Maintenance => "maintenance-list",
            Page::Schemes => "scheme-list",
            Page::Themes => "theme-list",
            Page::Dictionaries => "dictionary-list",
            Page::Behavior => "behavior-list",
            #[cfg(feature = "vello")]
            Page::Experimental => "experimental-list",
        };
        div()
            .size_full()
            .flex()
            // Leave the base clear so DWM can draw behind the sidebar.
            .when(!mica, |el| el.bg(p.background))
            .text_color(p.fg)
            .text_size(px(14.))
            .on_key_down(
                cx.listener(|state, event: &gpui::KeyDownEvent, window, cx| {
                    if state.settings_popup_key(event.keystroke.key.as_str(), cx) {
                        cx.stop_propagation();
                        return;
                    }
                    if event.keystroke.key == "tab" {
                        if event.keystroke.modifiers.shift {
                            window.focus_prev(cx);
                        } else {
                            window.focus_next(cx);
                        }
                        cx.stop_propagation();
                    }
                }),
            )
            .on_scroll(cx.listener(|state, _, _, cx| state.close_settings_popups(cx)))
            .child(nav)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .overflow_hidden()
                    .child(motion::page_entrance(
                        frame.child(
                            self.scrollbars
                                .get(self.page)
                                .view(page_name, content, &p, page_inset),
                        ),
                        self.page_generation,
                    )),
            )
            .when_some(self.settings_popup(&p, cx), |el, popup| el.child(popup))
    }
}

#[cfg(test)]
mod icon_tests {
    use super::*;

    #[test]
    fn folder_launch_changes_visible_feedback_only_on_error_or_recovery() {
        let mut launch = FolderLaunch::default();
        assert!(launch.begin());
        assert!(!launch.begin());
        assert!(!launch.finish(Ok(())));
        assert!(launch.error.is_none());
        assert!(launch.begin());
        assert!(launch.finish(Err("Access denied".into())));
        assert_eq!(launch.error.as_deref(), Some("Access denied"));
        assert!(launch.begin());
        assert!(!launch.finish(Err("Access denied".into())));
        assert!(launch.begin());
        assert!(launch.finish(Ok(())));
        assert!(launch.error.is_none());
    }

    #[test]
    fn scheme_acquisition_refresh_preserves_unsaved_selection_and_order() {
        let previous = vec!["alpha".to_owned(), "beta".to_owned()];
        let refreshed = vec!["alpha".to_owned(), "gamma".to_owned()];
        let mut draft = previous.clone();
        update_scheme_draft(&mut draft, Some(&previous), &refreshed);
        assert_eq!(draft, refreshed);
        draft = vec!["beta".to_owned(), "alpha".to_owned()];
        update_scheme_draft(&mut draft, Some(&previous), &refreshed);
        assert_eq!(draft, ["beta", "alpha"]);
        draft.clear();
        update_scheme_draft(&mut draft, Some(&previous), &refreshed);
        assert!(draft.is_empty());
        update_scheme_draft(&mut draft, None, &refreshed);
        assert_eq!(draft, refreshed);
    }

    #[test]
    fn current_theme_editor_targets_selected_presets_and_dark_fallback() {
        let mut themes = Themes {
            available: vec![
                ("paper".into(), "Paper".into()),
                ("snow".into(), "Snow".into()),
                ("dusk".into(), "Dusk".into()),
            ],
            light: Some("paper".into()),
            dark: None,
        };
        let mut draft = ThemeDraft::default();
        let target = |draft: &ThemeDraft, themes: &Themes, slot| {
            draft.edit_target(themes, slot).map(|(id, _)| id.clone())
        };
        assert_eq!(
            target(&draft, &themes, ThemeSlot::Light).as_deref(),
            Some("paper")
        );
        assert_eq!(
            target(&draft, &themes, ThemeSlot::Dark).as_deref(),
            Some("paper")
        );
        draft.choose(ThemeSlot::Light, "snow", Some("paper"));
        assert_eq!(
            target(&draft, &themes, ThemeSlot::Light).as_deref(),
            Some("snow")
        );
        assert_eq!(
            target(&draft, &themes, ThemeSlot::Dark).as_deref(),
            Some("snow")
        );
        themes.dark = Some("dusk".into());
        assert_eq!(
            target(&draft, &themes, ThemeSlot::Dark).as_deref(),
            Some("dusk")
        );
        draft.choose(ThemeSlot::Dark, "paper", Some("dusk"));
        assert_eq!(
            target(&draft, &themes, ThemeSlot::Dark).as_deref(),
            Some("paper")
        );
        themes.available.retain(|(id, _)| id != "paper");
        assert!(target(&draft, &themes, ThemeSlot::Dark).is_none());
    }

    #[test]
    fn choosing_and_undoing_either_theme_preserves_the_other_draft() {
        let mut draft = ThemeDraft::default();
        assert!(!draft.is_dirty());
        draft.choose(ThemeSlot::Light, "paper", Some("paper"));
        assert!(!draft.is_dirty());
        draft.choose(ThemeSlot::Light, "snow", Some("paper"));
        draft.choose(ThemeSlot::Dark, "dusk", None);
        assert_eq!(draft.get(ThemeSlot::Light), Some("snow"));
        assert_eq!(draft.get(ThemeSlot::Dark), Some("dusk"));
        draft.choose(ThemeSlot::Light, "paper", Some("paper"));
        assert_eq!(draft.get(ThemeSlot::Light), None);
        assert_eq!(draft.get(ThemeSlot::Dark), Some("dusk"));
        assert!(draft.is_dirty());
        draft.choose(ThemeSlot::Dark, "dusk", Some("dusk"));
        assert!(!draft.is_dirty());
    }

    #[test]
    fn navigation_uses_color_images_unless_high_contrast_is_enabled() {
        let renderer = gpui::SvgRenderer::new(Arc::new(()));
        for page in [
            Page::Maintenance,
            Page::Schemes,
            Page::Behavior,
            Page::Themes,
            Page::Dictionaries,
            #[cfg(feature = "vello")]
            Page::Experimental,
        ] {
            assert!(page.navigation_image(true).is_none());
            let image = page.navigation_image(false).unwrap();
            let rendered = image.to_image_data(renderer.clone()).unwrap();
            let colors: std::collections::HashSet<_> = rendered
                .as_bytes(0)
                .unwrap()
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|pixel| pixel[3] >= 230 && (pixel[0] != pixel[1] || pixel[1] != pixel[2]))
                .collect();
            assert!(colors.len() >= 4, "missing SVG colors for {}", page.title());
        }
    }
}

#[cfg(test)]
#[test]
fn all_settings_pages_have_independent_scrollbars() {
    let scrollbars = PageScrollbars::default();
    let pages = [
        Page::Maintenance,
        Page::Schemes,
        Page::Themes,
        Page::Dictionaries,
        Page::Behavior,
        #[cfg(feature = "vello")]
        Page::Experimental,
    ];
    for (index, page) in pages.iter().enumerate() {
        let scrollbar = scrollbars.get(*page);
        for other in &pages[..index] {
            assert!(!std::ptr::eq(scrollbar, scrollbars.get(*other)));
        }
    }
}

#[cfg(test)]
#[test]
fn launch_links_select_all_settings_pages() {
    let page = |args: &[&str]| Page::from_launch_args(args.iter().map(OsString::from));
    assert_eq!(page(&[]), None);
    for (name, expected) in [
        ("maintenance", Page::Maintenance),
        ("schemes", Page::Schemes),
        ("themes", Page::Themes),
        ("dictionaries", Page::Dictionaries),
        ("behavior", Page::Behavior),
        #[cfg(feature = "vello")]
        ("experimental", Page::Experimental),
    ] {
        assert_eq!(page(&["--page", name]), Some(expected));
    }
    assert_eq!(page(&["--page"]), None);
    assert_eq!(page(&["--page", "unknown"]), None);
    #[cfg(not(feature = "vello"))]
    assert_eq!(page(&["--page", "experimental"]), None);
    assert_eq!(page(&["--page", "dictionaries", "extra"]), None);
}
