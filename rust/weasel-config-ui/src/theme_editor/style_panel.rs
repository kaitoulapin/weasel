use gpui::{AnyElement, FocusHandle, KeyDownEvent, SharedString};
use weasel_config::{GlobalStyleEdit, StyleField, StyleKind, style_fields};

use super::*;

pub(super) struct StyleEditor {
    pub(super) snapshot: Option<GlobalStyleEdit>,
    pub(super) draft: BTreeMap<String, String>,
    selected: usize,
    input: String,
    caret: usize,
    select_all: bool,
    focus: FocusHandle,
    list_scrollbar: Scrollbar,
    field_scrollbar: Scrollbar,
}

fn field_label(key: &str) -> String {
    tr(&format!(
        "style-field-{}",
        key.trim_start_matches("style/").replace(['/', '_'], "-")
    ))
}

fn choice_label(value: &str) -> String {
    tr(&format!("style-choice-{}", value.replace(['_', '+'], "-")))
}

impl StyleEditor {
    pub(super) fn new(cx: &mut Context<ThemeEditor>) -> Self {
        Self {
            snapshot: None,
            draft: BTreeMap::new(),
            selected: 0,
            input: String::new(),
            caret: 0,
            select_all: false,
            focus: cx.focus_handle(),
            list_scrollbar: Scrollbar::default(),
            field_scrollbar: Scrollbar::default(),
        }
    }

    pub(super) fn load(&mut self, snapshot: GlobalStyleEdit) {
        self.snapshot = Some(snapshot);
        self.select(self.selected);
    }

    pub(super) fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }

    pub(super) fn clear_selection(&mut self) {
        self.select_all = false;
    }

    fn focus_at(
        &mut self,
        index: usize,
        select_all: bool,
        window: &mut Window,
        cx: &mut Context<ThemeEditor>,
    ) {
        self.focus.focus(window, cx);
        self.select_all = select_all;
        self.caret = if select_all {
            self.input.len()
        } else {
            index.min(self.input.len())
        };
    }

    pub(super) fn dirty(&self) -> bool {
        self.snapshot.as_ref().is_some_and(|s| {
            s.changes(&self.draft)
                .is_ok_and(|changes| !changes.is_empty())
        })
    }

    pub(super) fn reset_all(&mut self) {
        self.draft.clear();
        self.select(self.selected);
    }

    fn field(&self) -> Option<StyleField> {
        style_fields().nth(self.selected)
    }

    fn select(&mut self, index: usize) {
        let Some(field) = style_fields().nth(index) else {
            return;
        };
        self.selected = index;
        self.input = self
            .draft
            .get(field.key)
            .cloned()
            .or_else(|| self.snapshot.as_ref()?.values.get(field.key)?.clone())
            .unwrap_or_default();
        self.caret = self.input.len();
        self.select_all = false;
    }

    fn set_value(&mut self, value: String) {
        let Some(field) = self.field() else { return };
        let original = self
            .snapshot
            .as_ref()
            .and_then(|s| s.values.get(field.key))
            .and_then(Option::as_ref);
        if original == Some(&value) {
            self.draft.remove(field.key);
        } else {
            self.draft.insert(field.key.into(), value.clone());
        }
        self.input = value;
    }

    fn reset_selected(&mut self) {
        if let Some(field) = self.field() {
            self.draft.remove(field.key);
        }
        self.select(self.selected);
    }

    fn input_key(&mut self, event: &KeyDownEvent, cx: &mut Context<ThemeEditor>) -> bool {
        let k = &event.keystroke;
        let mut text = self.input.clone();
        let mut changed = false;
        let previous = |s: &str, caret: usize| {
            s[..caret]
                .char_indices()
                .next_back()
                .map_or(0, |(index, _)| index)
        };
        let next =
            |s: &str, caret: usize| caret + s[caret..].chars().next().map_or(0, char::len_utf8);
        if k.modifiers.control {
            match k.key.as_str() {
                "a" => {
                    self.select_all = true;
                    self.caret = text.len();
                }
                "c" => cx.write_to_clipboard(ClipboardItem::new_string(text.clone())),
                "v" => {
                    if let Some(value) = cx.read_from_clipboard().and_then(|item| item.text()) {
                        if value.len() > 2000 || value.chars().any(char::is_control) {
                            return true;
                        }
                        if self.select_all {
                            text.clear();
                            self.caret = 0;
                        }
                        if text.len() + value.len() <= 2000 {
                            text.insert_str(self.caret, &value);
                            self.caret += value.len();
                            self.select_all = false;
                            changed = true;
                        }
                    }
                }
                _ => return false,
            }
        } else {
            match k.key.as_str() {
                "left" => {
                    self.caret = previous(&text, self.caret);
                    self.select_all = false;
                }
                "right" => {
                    self.caret = next(&text, self.caret);
                    self.select_all = false;
                }
                "home" => {
                    self.caret = 0;
                    self.select_all = false;
                }
                "end" => {
                    self.caret = text.len();
                    self.select_all = false;
                }
                "backspace" | "delete" => {
                    if self.select_all {
                        text.clear();
                        self.caret = 0;
                        changed = true;
                    } else if k.key == "backspace" && self.caret > 0 {
                        let start = previous(&text, self.caret);
                        text.replace_range(start..self.caret, "");
                        self.caret = start;
                        changed = true;
                    } else if k.key == "delete" && self.caret < text.len() {
                        let end = next(&text, self.caret);
                        text.replace_range(self.caret..end, "");
                        changed = true;
                    }
                    self.select_all = false;
                }
                _ => {
                    let Some(ch) = k.key_char.as_deref() else {
                        return false;
                    };
                    if ch.is_empty() || ch.chars().any(char::is_control) {
                        return false;
                    }
                    if self.select_all {
                        text.clear();
                        self.caret = 0;
                    }
                    if text.len() + ch.len() <= 2000 {
                        text.insert_str(self.caret, ch);
                        self.caret += ch.len();
                        self.select_all = false;
                        changed = true;
                    }
                }
            }
        }
        if changed {
            self.set_value(text);
        }
        true
    }

    pub(super) fn render(
        &self,
        busy: bool,
        caret_visible: bool,
        window: &Window,
        p: &Palette,
        cx: &Context<ThemeEditor>,
    ) -> AnyElement {
        let Some(snapshot) = &self.snapshot else {
            return div().flex_1().into_any_element();
        };
        let Some(field) = self.field() else {
            return div().flex_1().into_any_element();
        };
        let mut list = div().flex().flex_col().gap_1();
        for (index, entry) in style_fields().enumerate() {
            let chosen = self.selected == index;
            let value = self
                .draft
                .get(entry.key)
                .or(snapshot.values.get(entry.key).and_then(Option::as_ref));
            list = list.child(
                div()
                    .id(("global-style-row", index))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_2()
                    .rounded_md()
                    .border_1()
                    .border_color(if chosen { p.accent } else { p.outline })
                    .bg(p.card_fill)
                    .cursor_pointer()
                    .child(div().whitespace_normal().child(field_label(entry.key)))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(p.muted)
                            .whitespace_normal()
                            .child(entry.key),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_sm()
                            .text_color(if value.is_some_and(|value| !entry.valid(value)) {
                                p.error
                            } else {
                                p.muted
                            })
                            .child(
                                value
                                    .cloned()
                                    .unwrap_or_else(|| tr("theme-color-inherited")),
                            ),
                    )
                    .on_click(cx.listener(move |state, _, window, cx| {
                        if !state.busy {
                            if state.style.focus.is_focused(window) {
                                window.blur(cx);
                            }
                            state.style.select(index);
                            cx.notify();
                        }
                    })),
            );
        }
        let left = div()
            .w(px(320.))
            .flex_none()
            .h_full()
            .min_h_0()
            .flex()
            .flex_col()
            .child(self.list_scrollbar.view(
                "global-style-list",
                list.into_any_element(),
                p,
                px(16.),
            ));
        let mut card = div()
            .flex_none()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_3()
            .p_3()
            .rounded_md()
            .border_1()
            .border_color(p.outline)
            .bg(p.card_fill)
            .child(
                div()
                    .text_size(px(16.))
                    .whitespace_normal()
                    .child(field_label(field.key)),
            )
            .child(div().text_sm().text_color(p.muted).child(field.key))
            .child(
                div()
                    .text_sm()
                    .text_color(p.muted)
                    .child(tr(match field.kind {
                        StyleKind::Boolean => "style-type-boolean",
                        StyleKind::Integer => "style-type-integer",
                        StyleKind::Text => "style-type-text",
                        StyleKind::Choice(_) => "style-type-choice",
                    })),
            );
        let choices = match field.kind {
            StyleKind::Boolean => Some(&["true", "false"][..]),
            StyleKind::Choice(values) => Some(values),
            _ => None,
        };
        if let Some(choices) = choices {
            let mut buttons = div().flex().flex_wrap().gap_2();
            for (index, value) in choices.iter().copied().enumerate() {
                let name = choice_label(value);
                buttons = buttons.child(themed_button(
                    ("global-style-choice", index),
                    SharedString::from(format!("{name} ({value})")),
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .child(name)
                        .child(div().text_size(px(12.)).child(value)),
                    ButtonStyle {
                        enabled: !busy,
                        primary: self.input == value,
                    },
                    p,
                    move |state: &mut ThemeEditor, _, cx| {
                        if !state.busy {
                            state.style.set_value(value.into());
                            state.style.caret = state.style.input.len();
                            state.preview_pending = true;
                            state.error = None;
                            cx.notify();
                        }
                    },
                    cx,
                ));
            }
            card = card.child(buttons);
        } else {
            let focused = self.focus.is_focused(window) && window.is_window_active();
            let view = cx.weak_entity();
            card = card.child(
                fluent_input(
                    InputVisual {
                        text: &self.input,
                        caret: self.caret,
                        selected: self.select_all,
                        focused,
                        caret_visible,
                    },
                    p,
                    move |index, select_all, window, cx| {
                        let _ = view.update(cx, |state, cx| {
                            if !state.busy {
                                state.style.focus_at(index, select_all, window, cx);
                                state.restart_blink(cx);
                            }
                        });
                    },
                )
                .id("global-style-value")
                .track_focus(&self.focus)
                .tab_stop(true)
                .w_full()
                .on_click(cx.listener(|state, _, window, cx| {
                    if !state.busy {
                        state
                            .style
                            .focus_at(state.style.input.len(), false, window, cx);
                        state.restart_blink(cx);
                    }
                }))
                .on_key_down(cx.listener(|state, event: &KeyDownEvent, _, cx| {
                    if !state.busy && state.style.input_key(event, cx) {
                        state.preview_pending = true;
                        state.error = None;
                        cx.stop_propagation();
                        state.restart_blink(cx);
                    }
                })),
            );
        }
        if field.key == "style/label_format" {
            card = card.child(
                div()
                    .text_sm()
                    .text_color(p.muted)
                    .child(tr("style-label-format-hint")),
            );
        }
        if self
            .draft
            .get(field.key)
            .is_some_and(|value| !field.valid(value))
        {
            card = card.child(
                div()
                    .text_sm()
                    .text_color(p.error)
                    .child(tr("style-value-invalid")),
            );
        }
        card = card.child(div().flex().justify_end().child(control(
            "reset-global-style-field",
            tr("revert-changes"),
            !busy && self.draft.contains_key(field.key),
            false,
            p,
            |state, _, cx| {
                state.style.reset_selected();
                state.preview_pending = true;
                state.error = None;
                cx.notify();
            },
            cx,
        )));
        let right = div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .h_full()
            .flex()
            .flex_col()
            .child(self.field_scrollbar.view(
                "global-style-field",
                card.into_any_element(),
                p,
                px(16.),
            ));
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .gap_6()
            .items_start()
            .child(left)
            .child(right)
            .into_any_element()
    }
}
