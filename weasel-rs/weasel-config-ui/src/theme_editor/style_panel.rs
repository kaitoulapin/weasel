use crate::fluent_components::dropdown::{
    Choice, Dropdown, KeyAction, PopupOptions, TriggerOptions,
};
use crate::fluent_components::toggle::{ToggleVisual, fluent_toggle};
use gpui::{AnyElement, FocusHandle, KeyDownEvent};
use weasel_config::{GlobalStyleEdit, StyleField, StyleKind, style_fields};

use super::*;

pub(super) struct StyleEditor {
    pub(super) snapshot: Option<GlobalStyleEdit>,
    pub(super) draft: BTreeMap<String, String>,
    fields: Vec<StyleField>,
    selected: usize,
    pub(super) input: TextEdit,
    input_started_with_draft: bool,
    focus: FocusHandle,
    list_scrollbar: Scrollbar,
    field_scrollbar: Scrollbar,
    dropdown: Dropdown,
}

/// Sort the UI by canonical YAML path, not by the localized display label.
fn alphabetical_style_fields() -> Vec<StyleField> {
    let mut fields = style_fields().collect::<Vec<_>>();
    fields.sort_unstable_by_key(|field| field.key);
    fields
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

/// Missing values remain inherited; clicking an unset switch explicitly
/// enables it. Reverting the field restores the inherited value.
fn boolean_state(value: &str) -> Option<bool> {
    value.parse().ok()
}

fn next_boolean_value(value: &str) -> &'static str {
    if boolean_state(value) == Some(true) {
        "false"
    } else {
        "true"
    }
}

fn boolean_switch(
    field: StyleField,
    value: &str,
    busy: bool,
    p: &Palette,
    cx: &Context<ThemeEditor>,
) -> impl IntoElement {
    let checked = boolean_state(value);
    let status = match checked {
        Some(true) => choice_label("true"),
        Some(false) => choice_label("false"),
        None if value.is_empty() => tr("theme-color-inherited"),
        None => tr("style-value-invalid"),
    };
    fluent_toggle(
        "global-style-switch",
        ToggleVisual {
            label: field_label(field.key),
            status,
            checked,
            enabled: !busy,
        },
        p,
        |state, cx| {
            if !state.busy
                && state.global_mode()
                && state.style.field_enabled()
                && state
                    .style
                    .field()
                    .is_some_and(|field| field.kind == StyleKind::Boolean)
            {
                let next = next_boolean_value(state.style.input.value());
                state.style.set_value(next.into());
                state.preview_pending = true;
                state.error = None;
                cx.notify();
            }
        },
        cx,
    )
}

impl StyleEditor {
    pub(super) fn new(cx: &mut Context<ThemeEditor>) -> Self {
        Self {
            snapshot: None,
            draft: BTreeMap::new(),
            fields: alphabetical_style_fields(),
            selected: 0,
            input: TextEdit::default(),
            input_started_with_draft: false,
            focus: cx.focus_handle(),
            list_scrollbar: Scrollbar::default(),
            field_scrollbar: Scrollbar::default(),
            dropdown: Dropdown::default(),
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
        self.input.clear_selection();
    }

    fn pointer(
        &mut self,
        action: PointerAction,
        window: &mut Window,
        cx: &mut Context<ThemeEditor>,
    ) -> bool {
        match action {
            PointerAction::Down {
                index,
                extend,
                clicks,
            } => {
                self.focus.focus(window, cx);
                self.input.mouse_down(index, extend, clicks);
            }
            PointerAction::Move { index, dragging } if self.input.dragging() => {
                if dragging {
                    self.input.mouse_move(index);
                } else {
                    self.input.mouse_up();
                }
            }
            PointerAction::Up if self.input.dragging() => self.input.mouse_up(),
            _ => return false,
        }
        window.notify_text_selection_changed(&self.focus);
        true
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

    pub(super) fn field(&self) -> Option<StyleField> {
        self.fields.get(self.selected).copied()
    }

    pub(super) fn field_enabled(&self) -> bool {
        self.field().is_some_and(|field| {
            self.snapshot
                .as_ref()
                .is_some_and(|snapshot| snapshot.supports(field))
        })
    }

    fn select(&mut self, index: usize) {
        let Some(field) = self.fields.get(index).copied() else {
            return;
        };
        self.dropdown.close();
        self.selected = index;
        self.input_started_with_draft = self.draft.contains_key(field.key);
        let value = self
            .draft
            .get(field.key)
            .cloned()
            .or_else(|| self.snapshot.as_ref()?.values.get(field.key)?.clone())
            .unwrap_or_default();
        self.input.reset(value);
    }

    pub(super) fn record_value(&mut self, explicit: bool) {
        let Some(field) = self.field() else { return };
        let original = self
            .snapshot
            .as_ref()
            .and_then(|s| s.values.get(field.key))
            .and_then(Option::as_ref);
        let value = self.input.value();
        if original.map(String::as_str) == Some(value)
            || (!explicit
                && original.is_none()
                && !self.input_started_with_draft
                && self.input.is_pristine())
        {
            self.draft.remove(field.key);
        } else {
            self.draft.insert(field.key.into(), value.into());
        }
    }

    fn set_value(&mut self, value: String) {
        self.input.set_value(value);
        self.record_value(true);
    }
    fn reset_selected(&mut self) {
        if let Some(field) = self.field() {
            self.draft.remove(field.key);
        }
        self.select(self.selected);
    }

    fn input_key(&mut self, event: &KeyDownEvent, cx: &mut Context<ThemeEditor>) -> KeyResult {
        let result = self.input.handle_key(event, cx, InputKind::Text);
        if result == KeyResult::Changed {
            self.record_value(false);
        }
        result
    }
    pub(super) fn choice_popup(
        &self,
        p: &Palette,
        cx: &Context<ThemeEditor>,
    ) -> Option<AnyElement> {
        let field = self.field()?;
        let StyleKind::Choice(choices) = field.kind else {
            return None;
        };
        self.dropdown.popup(
            PopupOptions {
                id: "global-style-choice-popup",
                choices: choices
                    .iter()
                    .map(|value| Choice {
                        label: choice_label(value),
                        detail: Some((*value).into()),
                    })
                    .collect(),
                selected: choices
                    .iter()
                    .position(|value| *value == self.input.value()),
            },
            p,
            ThemeEditor::choose_style_dropdown,
            ThemeEditor::close_style_dropdown,
            cx,
        )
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
        for (index, entry) in self.fields.iter().enumerate() {
            let chosen = self.selected == index;
            let colors = p.list_card(chosen);
            let value = self
                .draft
                .get(entry.key)
                .or(snapshot.values.get(entry.key).and_then(Option::as_ref));
            list = list.child(
                div()
                    .id(("global-style-row", index))
                    .relative()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .border_1()
                    .border_color(p.outline)
                    .bg(colors.background)
                    .text_color(colors.foreground)
                    .when(!busy, |el| {
                        el.cursor_pointer()
                            .hover(|style| style.bg(colors.pointer_over))
                            .active(|style| style.bg(colors.pressed))
                    })
                    .when(chosen, |el| el.child(selection_indicator(colors.indicator)))
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .min_w_0()
                                    .whitespace_normal()
                                    .child(field_label(entry.key)),
                            )
                            .when(entry.rabbit_extension(), |el| {
                                el.child(div().flex_none().child("🐰"))
                            }),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(colors.secondary_text)
                            .whitespace_normal()
                            .child(entry.key),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_sm()
                            .text_color(if value.is_some_and(|value| !entry.valid(value)) {
                                colors.error
                            } else {
                                colors.secondary_text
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
            .bg(p.card_fill);
        let title = div()
            .text_size(px(16.))
            .whitespace_normal()
            .child(field_label(field.key))
            .when(field.rabbit_extension(), |el| {
                el.child(
                    div()
                        .text_sm()
                        .text_color(p.muted)
                        .child(format!("🐰 {}", tr("rabbit-extension"))),
                )
            });
        let key = div()
            .text_sm()
            .text_color(p.muted)
            .whitespace_normal()
            .child(field.key);
        let available = snapshot.supports(field);
        let busy = busy || !available;
        let input = if !available && matches!(field.kind, StyleKind::Integer | StyleKind::Text) {
            Some(
                div()
                    .text_sm()
                    .text_color(p.disabled_text)
                    .child(self.input.value().to_owned())
                    .into_any_element(),
            )
        } else if matches!(field.kind, StyleKind::Integer | StyleKind::Text) {
            let focused = self.focus.is_focused(window) && window.is_window_active();
            let view = cx.weak_entity();
            Some(
                fluent_input(
                    InputVisual {
                        edit: &self.input,
                        focused,
                        caret_visible,
                        focus: &self.focus,
                        view: cx.entity(),
                    },
                    p,
                    move |action, window, cx| {
                        view.update(cx, |state, cx| {
                            if state.busy || !state.global_mode() || !state.style.field_enabled() {
                                return false;
                            }
                            let handled = state.style.pointer(action, window, cx);
                            if handled {
                                state.restart_blink(cx);
                            }
                            handled
                        })
                        .unwrap_or(false)
                    },
                )
                .id("global-style-value")
                .track_focus(&self.focus)
                .tab_stop(true)
                .when(field.kind == StyleKind::Integer, |el| {
                    el.w(px(104.)).flex_none()
                })
                .when(field.kind == StyleKind::Text, |el| el.w_full())
                .on_click(cx.listener(|state, _, window, cx| {
                    if !state.busy && state.style.field_enabled() {
                        let index = state.style.input.value().len();
                        state.style.pointer(
                            PointerAction::Down {
                                index,
                                extend: false,
                                clicks: 1,
                            },
                            window,
                            cx,
                        );
                        state.style.input.mouse_up();
                        state.restart_blink(cx);
                    }
                }))
                .on_key_down(cx.listener(|state, event: &KeyDownEvent, window, cx| {
                    if state.busy || !state.style.field_enabled() {
                        return;
                    }
                    match state.style.input_key(event, cx) {
                        KeyResult::Unhandled => return,
                        KeyResult::Handled => {
                            window.notify_text_selection_changed(&state.style.focus)
                        }
                        KeyResult::Changed => {
                            window.notify_text_input_changed(&state.style.focus);
                            state.preview_pending = true;
                            state.error = None;
                        }
                    }
                    cx.stop_propagation();
                    state.restart_blink(cx);
                }))
                .into_any_element(),
            )
        } else {
            None
        };
        if field.kind == StyleKind::Text {
            card = card
                .child(title)
                .child(key)
                .child(
                    div()
                        .text_sm()
                        .text_color(p.muted)
                        .child(tr("style-type-text")),
                )
                .when_some(input, |el, control| el.child(control));
        } else {
            let control = match field.kind {
                StyleKind::Boolean => {
                    boolean_switch(field, self.input.value(), busy, p, cx).into_any_element()
                }
                StyleKind::Integer => input.expect("integer input"),
                StyleKind::Choice(choices) => {
                    let value = self.input.value();
                    let selected = choices.iter().position(|entry| *entry == value);
                    let label = selected.map_or_else(
                        || {
                            if value.is_empty() {
                                tr("theme-color-inherited")
                            } else {
                                value.to_owned()
                            }
                        },
                        |index| choice_label(choices[index]),
                    );
                    self.dropdown
                        .trigger(
                            TriggerOptions {
                                id: "global-style-choice",
                                title: field_label(field.key),
                                value: label,
                                width: px(208.),
                                enabled: !busy,
                            },
                            p,
                            ThemeEditor::toggle_style_dropdown,
                            cx,
                        )
                        .into_any_element()
                }
                StyleKind::Text => unreachable!(),
            };
            card = card.child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(title)
                            .child(key),
                    )
                    .child(control),
            );
        }
        if !available {
            card = card.child(
                div()
                    .text_sm()
                    .text_color(p.muted)
                    .child(tr("rabbit-unavailable")),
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

impl ThemeEditor {
    fn toggle_style_dropdown(&mut self, cx: &mut Context<Self>) {
        if self.busy || !self.global_mode() || !self.style.field_enabled() {
            return;
        }
        if let Some(StyleField {
            kind: StyleKind::Choice(choices),
            ..
        }) = self.style.field()
        {
            let selected = choices
                .iter()
                .position(|value| *value == self.style.input.value());
            self.style.dropdown.toggle(selected);
            cx.notify();
        }
    }

    pub(super) fn close_style_dropdown(&mut self, cx: &mut Context<Self>) {
        if self.style.dropdown.close() {
            cx.notify();
        }
    }

    fn choose_style_dropdown(&mut self, index: usize, cx: &mut Context<Self>) {
        self.close_style_dropdown(cx);
        if self.busy || !self.global_mode() || !self.style.field_enabled() {
            return;
        }
        if let Some(StyleField {
            kind: StyleKind::Choice(choices),
            ..
        }) = self.style.field()
            && let Some(value) = choices.get(index)
            && self.style.input.value() != *value
        {
            self.style.set_value((*value).into());
            self.preview_pending = true;
            self.error = None;
            cx.notify();
        }
    }

    pub(super) fn style_dropdown_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        if !self.global_mode() || self.busy || !self.style.field_enabled() {
            return false;
        }
        let Some(StyleField {
            kind: StyleKind::Choice(choices),
            ..
        }) = self.style.field()
        else {
            return false;
        };
        match self.style.dropdown.key(key, choices.len()) {
            KeyAction::Ignored => false,
            KeyAction::Tab => {
                cx.notify();
                false
            }
            KeyAction::Changed => {
                cx.notify();
                true
            }
            KeyAction::Selected(index) => {
                self.choose_style_dropdown(index, cx);
                true
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boolean_switch_preserves_unset_state_and_toggles_valid_values() {
        assert_eq!(boolean_state("true"), Some(true));
        assert_eq!(boolean_state("false"), Some(false));
        assert_eq!(boolean_state(""), None);
        assert_eq!(boolean_state("invalid"), None);
        assert_eq!(next_boolean_value("true"), "false");
        assert_eq!(next_boolean_value("false"), "true");
        assert_eq!(next_boolean_value(""), "true");
    }

    #[test]
    fn style_list_is_alphabetical_and_retains_all_field_definitions() {
        let fields = alphabetical_style_fields();
        assert!(fields.windows(2).all(|pair| pair[0].key < pair[1].key));
        let original = style_fields().collect::<Vec<_>>();
        assert_eq!(fields.len(), original.len());
        assert!(original.iter().all(|field| fields.contains(field)));
    }
}
