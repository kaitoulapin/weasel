//! Page navigation, branding and the settings window shell.
use super::{
    DictionaryFile, Settings, ThemeDraft, Update,
    controls::{button, file_button},
};
use crate::{
    appearance::Palette,
    fluent_components::{ButtonStyle, card, fluent_icon, selection_indicator},
    localization::tr,
    motion,
};
use gpui::{
    AnimationExt, AnyElement, Context, Image, ImageFormat, Render, Window, div, img, prelude::*, px,
};
use std::{
    ffi::OsString,
    sync::{Arc, OnceLock},
};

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

    pub(super) fn title(self) -> String {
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

    pub(super) fn navigation_image(self, high_contrast: bool) -> Option<Arc<Image>> {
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
                include_bytes!("../../assets/fluent/wrench-screwdriver.svg"),
            ),
            Self::Schemes => (
                &SCHEMES,
                include_bytes!("../../assets/fluent/text-edit-style.svg"),
            ),
            Self::Themes => (
                &THEMES,
                include_bytes!("../../assets/fluent/paint-brush.svg"),
            ),
            Self::Behavior => (
                &BEHAVIOR,
                include_bytes!("../../assets/fluent/input-behavior.svg"),
            ),
            #[cfg(feature = "vello")]
            Self::Experimental => (
                &EXPERIMENTAL,
                include_bytes!("../../assets/fluent/experiment.svg"),
            ),
            Self::Dictionaries => (
                &DICTIONARIES,
                include_bytes!("../../assets/fluent/book-database.svg"),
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

const BRAND_REPOSITORY: &str = "https://github.com/kaitoulapin/weasel";

fn branding(p: &Palette, compact: bool, cx: &Context<Settings>) -> impl IntoElement {
    static LOGO: OnceLock<Arc<Image>> = OnceLock::new();
    let logo = LOGO
        .get_or_init(|| {
            Arc::new(Image::from_bytes(
                ImageFormat::Ico,
                include_bytes!("../../../../resource/weasel.ico").to_vec(),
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
