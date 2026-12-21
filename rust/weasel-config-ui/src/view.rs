use crate::{
    appearance::{ColorWatch, Palette, SystemColors},
    backend::{Cli, Entry, Result, Schemes, Slot, Themes},
};
use gpui::{
    AnyElement, Context, ElementId, Render, Rgba, SharedString, Task, Window, div, prelude::*, px,
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Page {
    #[default]
    Home,
    Schemes,
    Themes,
    Dictionaries,
}

impl Page {
    fn title(self) -> &'static str {
        match self {
            Self::Home => "概览",
            Self::Schemes => "输入方案",
            Self::Themes => "外观",
            Self::Dictionaries => "用户词典",
        }
    }

    fn description(self) -> &'static str {
        match self {
            Self::Home => "配置你的小狼毫，或手动部署和同步 Rime 用户数据。",
            Self::Schemes => "勾选要启用的方案，用 ↑ ↓ 调整切换顺序，再应用更改。",
            Self::Themes => "分别为系统浅色和深色模式选择候选窗主题。",
            Self::Dictionaries => "备份或导出用户词典。读取和操作词典时，小狼毫可能短暂暂停。",
        }
    }
}

enum Update {
    Schemes(Schemes),
    Themes(Themes),
    Dictionaries(Vec<String>),
    SchemesApplied(Vec<String>),
    ThemeApplied(Slot, String),
    Done(String),
}

pub struct Settings {
    cli: Cli,
    mica: bool,
    colors: SystemColors,
    _color_updates: Option<Task<()>>,
    page: Page,
    schemes: Option<Schemes>,
    draft: Vec<String>,
    themes: Option<Themes>,
    slot: Slot,
    pending_theme: Option<String>,
    dictionaries: Option<Vec<String>>,
    busy: bool,
    report: Option<Result<String>>,
}

impl Settings {
    pub fn new(cli: Cli, mica: bool, cx: &mut Context<Self>) -> Self {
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
        Self {
            cli,
            mica,
            colors,
            _color_updates: color_updates,
            page: Page::Home,
            schemes: None,
            draft: Vec::new(),
            themes: None,
            slot: Slot::Light,
            pending_theme: None,
            dictionaries: None,
            busy: false,
            report: None,
        }
    }

    fn run(
        &mut self,
        cx: &mut Context<Self>,
        operation: impl FnOnce(Cli) -> Result<Update> + Send + 'static,
    ) {
        if self.busy {
            return;
        }
        self.report = None;
        self.busy = true;
        let cli = self.cli.clone();
        // A deployment or a named-pipe wait must not block the GPUI event loop.
        // Run only one CLI command sequence at a time to avoid mutex conflicts.
        let job = cx
            .background_executor()
            .spawn(async move { operation(cli) });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |state, cx| {
                state.busy = false;
                match result {
                    Ok(Update::Schemes(schemes)) => {
                        state.draft.clone_from(&schemes.enabled);
                        state.schemes = Some(schemes);
                    }
                    Ok(Update::Themes(themes)) => {
                        state.themes = Some(themes);
                        state.pending_theme = None;
                    }
                    Ok(Update::Dictionaries(names)) => state.dictionaries = Some(names),
                    Ok(Update::SchemesApplied(ids)) => {
                        if let Some(schemes) = &mut state.schemes {
                            schemes.enabled = ids;
                        }
                        state.report = Some(Ok("输入方案已应用。".into()));
                    }
                    Ok(Update::ThemeApplied(slot, id)) => {
                        if let Some(themes) = &mut state.themes
                            && let Some(entry) =
                                themes.current.iter_mut().find(|e| e.id == slot.arg())
                        {
                            entry.label = id;
                        }
                        state.pending_theme = None;
                        state.report = Some(Ok(format!("{}主题已应用。", slot.label())));
                    }
                    Ok(Update::Done(message)) => state.report = Some(Ok(message)),
                    Err(err) => state.report = Some(Err(err)),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn select_page(&mut self, page: Page, cx: &mut Context<Self>) {
        self.page = page;
        self.report = None;
        match page {
            Page::Schemes if self.schemes.is_none() => self.refresh(cx),
            Page::Themes if self.themes.is_none() => self.refresh(cx),
            // Do not pause the service just because the user opens this tab.
            _ => cx.notify(),
        }
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        match self.page {
            Page::Home => {}
            Page::Schemes => self.run(cx, |cli| cli.schemes().map(Update::Schemes)),
            Page::Themes => self.run(cx, |cli| cli.themes().map(Update::Themes)),
            Page::Dictionaries => self.run(cx, |cli| cli.dictionaries().map(Update::Dictionaries)),
        }
    }

    fn choose_export(&mut self, name: String, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let directory = std::env::var_os("USERPROFILE")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let picker = cx.prompt_for_new_path(&directory, Some("rime-dictionary.txt"));
        self.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let path = picker.await;
            let _ = this.update(cx, |state, cx| {
                state.busy = false;
                match path {
                    Ok(Ok(Some(path))) => state.run(cx, move |cli| {
                        let count = cli.export(&name, &path)?;
                        Ok(Update::Done(format!(
                            "已导出 {count} 条：{}",
                            path.display()
                        )))
                    }),
                    Ok(Ok(None)) => {}
                    Ok(Err(err)) => state.report = Some(Err(format!("无法选择文件：{err}"))),
                    Err(err) => state.report = Some(Err(format!("文件对话框已关闭：{err}"))),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn current_theme(&self, slot: Slot) -> Option<&str> {
        self.themes
            .as_ref()?
            .current
            .iter()
            .find(|item| item.id == slot.arg())
            .map(|item| item.label.as_str())
    }
}

#[derive(Clone, Copy)]
struct ButtonStyle {
    enabled: bool,
    primary: bool,
}

fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    style: ButtonStyle,
    palette: &Palette,
    action: impl Fn(&mut Settings, &mut Context<Settings>) + 'static,
    cx: &Context<Settings>,
) -> impl IntoElement {
    let fg = if !style.enabled {
        palette.muted
    } else if style.primary {
        palette.on_accent
    } else {
        palette.fg
    };
    let id: ElementId = id.into();
    let label: SharedString = label.into();
    div()
        .id(id.clone())
        .accessibility_id(id.to_string())
        .role(gpui::Role::Button)
        .aria_label(label.clone())
        .flex_none()
        .px_3()
        .py_1()
        .rounded_md()
        .border_1()
        .border_color(if style.primary && style.enabled {
            palette.accent
        } else {
            palette.outline
        })
        .bg(if style.primary && style.enabled {
            palette.accent
        } else {
            palette.surface
        })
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
                .on_click(cx.listener(move |state, _, _, cx| {
                    if !state.busy {
                        action(state, cx);
                    }
                }))
        })
        .child(label)
}

fn card(palette: &Palette) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap_3()
        .px_4()
        .py_3()
        .rounded_md()
        .border_1()
        .border_color(palette.outline)
        .bg(palette.surface)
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

fn empty(text: &'static str, palette: &Palette) -> impl IntoElement {
    card(palette).text_color(palette.muted).child(text)
}

impl Settings {
    fn home(&self, p: &Palette, cx: &Context<Self>) -> AnyElement {
        let mut content = div().flex().flex_col().gap_3();
        for (cmd, title, description, done) in [
            (
                "deploy",
                "重新部署",
                "重建输入方案和小狼毫配置",
                "部署完成。",
            ),
            (
                "sync",
                "同步用户数据",
                "生成并合并 Rime 同步快照",
                "同步完成。",
            ),
        ] {
            content = content.child(card(p).child(label(title, description, p)).child(button(
                cmd,
                title,
                ButtonStyle {
                    enabled: !self.busy,
                    primary: false,
                },
                p,
                move |state, cx| {
                    state.run(cx, move |cli| {
                        cli.maintenance_job(cmd)?;
                        Ok(Update::Done(done.into()))
                    })
                },
                cx,
            )));
        }
        content.into_any_element()
    }

    fn scheme_page(&self, p: &Palette, cx: &Context<Self>) -> AnyElement {
        let Some(schemes) = &self.schemes else {
            return empty("尚未读取输入方案。", p).into_any_element();
        };
        let mut list = div().flex().flex_col().gap_2();
        let mut all: Vec<(&str, &str)> = self
            .draft
            .iter()
            .map(|id| {
                let name = schemes
                    .installed
                    .iter()
                    .find(|entry| entry.id == *id)
                    .map_or("当前启用，但未在已安装列表中找到", |entry| {
                        entry.label.as_str()
                    });
                (id.as_str(), name)
            })
            .collect();
        all.extend(
            schemes
                .installed
                .iter()
                .filter(|entry| !self.draft.contains(&entry.id))
                .map(|entry| (entry.id.as_str(), entry.label.as_str())),
        );
        if all.is_empty() {
            list = list.child(empty("没有找到已安装的输入方案。", p));
        }
        for (i, (id, title)) in all.into_iter().enumerate() {
            let enabled = i < self.draft.len();
            let key = id.to_owned();
            let mut row = card(p)
                .child(label(title.to_owned(), id.to_owned(), p))
                .child(button(
                    ("toggle", i),
                    if enabled { "已启用" } else { "启用" },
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
                    .child(button(
                        ("up", i),
                        "↑",
                        ButtonStyle {
                            enabled: !self.busy && i > 0,
                            primary: false,
                        },
                        p,
                        shift(-1),
                        cx,
                    ))
                    .child(button(
                        ("down", i),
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
            list = list.child(row);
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
                            format!("已启用 {} 项", self.draft.len()),
                            "应用后会重新部署输入方案。",
                            p,
                        ))
                        .child(button(
                            "apply-schemes",
                            "应用方案",
                            ButtonStyle {
                                enabled: !self.busy
                                    && !self.draft.is_empty()
                                    && self.draft != schemes.enabled,
                                primary: true,
                            },
                            p,
                            |state, cx| {
                                let ids = state.draft.clone();
                                state.run(cx, move |cli| {
                                    cli.set_schemes(&ids)?;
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
                let current_id = self.current_theme(self.slot);
                let current_label = match current_id {
                    Some("(unset)") | None => "未设置",
                    Some("(inherits light)") => "跟随浅色主题",
                    Some(id) => themes
                        .installed
                        .iter()
                        .find(|entry| entry.id == id)
                        .map_or(id, |entry| entry.label.as_str()),
                };

                let mut settings = card(p).child(label(
                    format!("当前{}", self.slot.label()),
                    current_label.to_owned(),
                    p,
                ));
                for slot in [Slot::Light, Slot::Dark] {
                    settings = settings.child(button(
                        slot.arg(),
                        slot.label(),
                        ButtonStyle {
                            enabled: !self.busy,
                            primary: self.slot == slot,
                        },
                        p,
                        move |state, cx| {
                            state.slot = slot;
                            state.pending_theme = None;
                            cx.notify();
                        },
                        cx,
                    ));
                }
                Some(
                    settings
                        .child(button(
                            "apply-theme",
                            "应用主题",
                            ButtonStyle {
                                enabled: !self.busy
                                    && self.pending_theme.is_some()
                                    && self.pending_theme.as_deref() != current_id,
                                primary: true,
                            },
                            p,
                            |state, cx| {
                                if let Some(id) = state.pending_theme.clone() {
                                    let slot = state.slot;
                                    state.run(cx, move |cli| {
                                        cli.set_theme(slot, &id)?;
                                        Ok(Update::ThemeApplied(slot, id))
                                    });
                                }
                            },
                            cx,
                        ))
                        .into_any_element(),
                )
            }
            _ => None,
        }
    }

    fn theme_page(&self, p: &Palette, cx: &Context<Self>) -> AnyElement {
        let Some(themes) = &self.themes else {
            return empty("尚未读取主题。", p).into_any_element();
        };
        let mut body = div().flex().flex_col().gap_2();
        if themes.installed.is_empty() {
            body = body.child(empty("没有找到可用主题。", p));
        }
        for (i, Entry { id, label: name }) in themes.installed.iter().enumerate() {
            let selected = self.pending_theme.as_deref() == Some(id.as_str());
            let id = id.clone();
            body = body.child(
                card(p)
                    .child(label(name.clone(), id.clone(), p))
                    .child(button(
                        ("pick", i),
                        if selected { "已选择" } else { "选择" },
                        ButtonStyle {
                            enabled: !self.busy,
                            primary: selected,
                        },
                        p,
                        move |state, cx| {
                            state.pending_theme = Some(id.clone());
                            cx.notify();
                        },
                        cx,
                    )),
            );
        }
        body.into_any_element()
    }

    fn dictionary_page(&self, p: &Palette, cx: &Context<Self>) -> AnyElement {
        let Some(names) = &self.dictionaries else {
            return empty("点右上角「读取列表」开始。", p).into_any_element();
        };
        if names.is_empty() {
            return empty("此用户目录没有词典。", p).into_any_element();
        }
        let mut list = div().flex().flex_col().gap_2();
        for (i, name) in names.iter().enumerate() {
            let backup = name.clone();
            let export = name.clone();
            let style = ButtonStyle {
                enabled: !self.busy,
                primary: false,
            };
            list = list.child(
                card(p)
                    .child(label(name.clone(), "Rime 用户词典", p))
                    .child(button(
                        ("backup", i),
                        "备份",
                        style,
                        p,
                        move |state, cx| {
                            let name = backup.clone();
                            state.run(cx, move |cli| {
                                cli.backup(&name)
                                    .map(|path| Update::Done(format!("已备份：{path}")))
                            });
                        },
                        cx,
                    ))
                    .child(button(
                        ("export", i),
                        "导出文本",
                        style,
                        p,
                        move |state, cx| state.choose_export(export.clone(), cx),
                        cx,
                    )),
            );
        }
        list.into_any_element()
    }
}

impl Render for Settings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::new(window.appearance(), self.colors);
        let contrast = self.colors.high_contrast();
        let mica = self.mica && !contrast;
        let mut nav = div()
            .flex()
            .flex_col()
            .w(px(176.))
            .flex_none()
            .gap_1()
            .p_3()
            .child(
                div()
                    .px_2()
                    .py_3()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("小狼毫设置"),
            );
        for (i, page) in [Page::Home, Page::Schemes, Page::Themes, Page::Dictionaries]
            .into_iter()
            .enumerate()
        {
            let selected = page == self.page;
            nav = nav.child(
                div()
                    .id(("nav", i))
                    .accessibility_id(format!("nav-{i}"))
                    .role(gpui::Role::Button)
                    .aria_label(page.title())
                    .relative()
                    .px_4()
                    .py_2()
                    .rounded_md()
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .when(selected, |el| {
                        el.bg(if contrast { p.accent } else { p.hover })
                            .when(contrast, |el| el.text_color(p.on_accent))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(
                                div()
                                    .absolute()
                                    .left_1()
                                    .top(px(9.))
                                    .bottom(px(9.))
                                    .w(px(3.))
                                    .rounded_full()
                                    .bg(if contrast { p.on_accent } else { p.selection }),
                            )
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
                            .when(!contrast, |el| el.hover(|s| s.bg(p.hover)))
                            .on_click(cx.listener(move |state, _, _, cx| {
                                if !state.busy {
                                    state.select_page(page, cx);
                                }
                            }))
                    })
                    .child(page.title()),
            );
        }
        let mut header = div().flex().items_center().gap_3().child(
            div()
                .flex_1()
                .text_2xl()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(self.page.title()),
        );
        if self.page != Page::Home {
            let button_label = if self.page == Page::Dictionaries && self.dictionaries.is_none() {
                "读取列表"
            } else {
                "刷新"
            };
            header = header.child(button(
                "refresh",
                button_label,
                ButtonStyle {
                    enabled: !self.busy,
                    primary: false,
                },
                &p,
                |state, cx| state.refresh(cx),
                cx,
            ));
        }
        let mut frame = div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_3()
            .p_5()
            .when(mica, |el| {
                // Tint the content pane without covering the window's Mica base.
                el.bg(Rgba {
                    a: 0.38,
                    ..p.background
                })
                .rounded_tl_lg()
                .border_l_1()
                .border_t_1()
                .border_color(Rgba {
                    a: 0.45,
                    ..p.outline
                })
            })
            .child(header)
            .child(
                div()
                    .text_sm()
                    .text_color(p.muted)
                    .child(self.page.description()),
            );
        if self.busy {
            frame = frame.child(
                card(&p)
                    .text_color(p.accent_text)
                    .child("正在处理，请稍候…"),
            );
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
                            .w_full()
                            .min_w_0()
                            .whitespace_normal()
                            .overflow_x_hidden()
                            .overflow_y_scroll()
                            .max_h(px(84.))
                            .child(message.clone()),
                    ),
            );
        }
        if let Some(controls) = self.page_controls(&p, cx) {
            frame = frame.child(controls);
        }
        let content = match self.page {
            Page::Home => self.home(&p, cx),
            Page::Schemes => self.scheme_page(&p, cx),
            Page::Themes => self.theme_page(&p, cx),
            Page::Dictionaries => self.dictionary_page(&p, cx),
        };
        let page_name = match self.page {
            Page::Home => "overview-list",
            Page::Schemes => "scheme-list",
            Page::Themes => "theme-list",
            Page::Dictionaries => "dictionary-list",
        };
        div()
            .size_full()
            .flex()
            // Leave the base clear so DWM can draw behind the sidebar.
            .when(!mica, |el| el.bg(p.background))
            .text_color(p.fg)
            .on_key_down(|event, window, cx| {
                if event.keystroke.key == "tab" {
                    if event.keystroke.modifiers.shift {
                        window.focus_prev(cx);
                    } else {
                        window.focus_next(cx);
                    }
                    cx.stop_propagation();
                }
            })
            .child(nav)
            .child(
                frame.child(
                    div()
                        .id(page_name)
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .pr_1()
                        .child(content),
                ),
            )
    }
}
