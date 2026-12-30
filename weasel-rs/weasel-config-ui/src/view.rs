//! Settings application state, lifecycle and page dispatch.
use crate::appearance::{ColorWatch, Palette, SystemColors};
use crate::fluent_components::scrollbar::Scrollbar;
use crate::localization::tr;
use crate::worker::{self, WorkerError};
use gpui::{AnyElement, Context, Task, Window};
use std::path::{Path, PathBuf};
use weasel_config::{Config, Error, Folder, SwitcherDetails, ThemeSlot, Themes};

macro_rules! localized {
    ($id:literal, $($key:literal => $value:expr),+ $(,)?) => {{
        let mut args = weasel_core::localization::FluentArgs::new();
        $(args.set($key, $value);)+
        crate::localization::tr_args($id, &args)
    }};
}

mod behavior;
mod controls;
mod dictionaries;
#[cfg(feature = "vello")]
mod experimental;
mod maintenance;
mod page_controls;
mod preferences;
mod schemes;
mod shell;
#[cfg(test)]
mod tests;
mod themes;
use preferences::{PreferenceSnapshot, PreferenceState};
pub(crate) use shell::Page;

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
            colors = watch.read().into();
            cx.spawn(async move |this, cx| {
                while updates.recv().await.is_ok() {
                    let latest: SystemColors = watch.read().into();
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
