//! Shared Fluent-style single-choice flyout for the settings windows.
use crate::{
    appearance::Palette,
    fluent_components::{fluent_icon, selection_indicator},
    motion,
};
use gpui::{
    Anchor, AnyElement, Bounds, Context, Pixels, anchored, canvas, deferred, div, point,
    prelude::*, px,
};
use std::{cell::Cell, rc::Rc};

#[derive(Default)]
pub(crate) struct Dropdown {
    expanded: bool,
    generation: u64,
    highlight: usize,
    trigger_bounds: Rc<Cell<Option<Bounds<Pixels>>>>,
}

pub(crate) struct Choice {
    pub(crate) label: String,
    pub(crate) detail: Option<String>,
}

pub(crate) struct TriggerOptions {
    pub(crate) id: &'static str,
    pub(crate) title: String,
    pub(crate) value: String,
    pub(crate) width: Pixels,
    pub(crate) enabled: bool,
}

pub(crate) struct PopupOptions {
    pub(crate) id: &'static str,
    pub(crate) choices: Vec<Choice>,
    pub(crate) selected: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum KeyAction {
    Ignored,
    Changed,
    Selected(usize),
    Tab,
}

impl Dropdown {
    pub(crate) fn is_open(&self) -> bool {
        self.expanded
    }

    pub(crate) fn toggle(&mut self, selected: Option<usize>) {
        if self.expanded {
            self.expanded = false;
        } else {
            self.highlight = selected.unwrap_or(0);
            self.generation = self.generation.wrapping_add(1);
            self.expanded = true;
        }
    }

    pub(crate) fn close(&mut self) -> bool {
        std::mem::take(&mut self.expanded)
    }

    pub(crate) fn key(&mut self, key: &str, count: usize) -> KeyAction {
        if !self.expanded || count == 0 {
            return KeyAction::Ignored;
        }
        match key {
            "escape" => {
                self.close();
                KeyAction::Changed
            }
            "up" => {
                self.highlight = self.highlight.saturating_sub(1);
                KeyAction::Changed
            }
            "down" => {
                self.highlight = (self.highlight + 1).min(count - 1);
                KeyAction::Changed
            }
            "enter" | "space" => {
                let selected = self.highlight.min(count - 1);
                self.close();
                KeyAction::Selected(selected)
            }
            "tab" => {
                self.close();
                KeyAction::Tab
            }
            _ => KeyAction::Ignored,
        }
    }

    pub(crate) fn trigger<V: 'static>(
        &self,
        options: TriggerOptions,
        p: &Palette,
        toggle: fn(&mut V, &mut Context<V>),
        cx: &Context<V>,
    ) -> gpui::Div {
        let TriggerOptions {
            id,
            title,
            value,
            width,
            enabled,
        } = options;
        let measured = self.trigger_bounds.clone();
        let expanded = self.expanded;
        div()
            .relative()
            .flex_none()
            .w(width)
            .child(
                div()
                    .id(id)
                    .accessibility_id(id)
                    .role(gpui::Role::Button)
                    .aria_label(format!("{title}: {value}"))
                    .aria_expanded(expanded)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .h(px(32.))
                    .px_3()
                    .rounded_md()
                    .border_1()
                    .bg(if enabled { p.surface } else { p.disabled_fill })
                    .border_color(if enabled {
                        p.outline
                    } else {
                        p.disabled_outline
                    })
                    .text_color(if enabled { p.fg } else { p.disabled_text })
                    .when(enabled, |el| {
                        el.focusable()
                            .tab_stop(true)
                            .cursor_pointer()
                            .focus_visible(|s| s.border_color(p.accent))
                            .hover(|s| s.bg(p.hover))
                            .on_click(cx.listener(move |state, _, _, cx| toggle(state, cx)))
                            .on_key_down(cx.listener(
                                move |state, event: &gpui::KeyDownEvent, _, cx| {
                                    if !expanded
                                        && matches!(
                                            event.keystroke.key.as_str(),
                                            "enter" | "space" | "down" | "up"
                                        )
                                    {
                                        toggle(state, cx);
                                        cx.stop_propagation();
                                    }
                                },
                            ))
                    })
                    .child(div().flex_1().min_w_0().truncate().child(value))
                    .child(fluent_icon("\u{e70d}")),
            )
            .child(
                canvas(
                    move |bounds, _, _| measured.set(Some(bounds)),
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
    }

    /// Draw from the window root, beyond the scrollable content's clip.
    pub(crate) fn popup<V: 'static>(
        &self,
        options: PopupOptions,
        p: &Palette,
        choose: fn(&mut V, usize, &mut Context<V>),
        close: fn(&mut V, &mut Context<V>),
        cx: &Context<V>,
    ) -> Option<AnyElement> {
        let PopupOptions {
            id,
            choices,
            selected,
        } = options;
        if !self.expanded || choices.is_empty() {
            return None;
        }
        let target = self.trigger_bounds.get()?;
        let height = if choices.iter().any(|choice| choice.detail.is_some()) {
            44.
        } else {
            32.
        };
        let measured = self.trigger_bounds.clone();
        let mut menu = div()
            .id(id)
            .flex()
            .flex_col()
            .gap_1()
            .p_1()
            .w(target.size.width)
            .rounded_lg()
            .border_1()
            .border_color(p.outline)
            .bg(p.surface)
            .text_color(p.fg)
            .shadow_lg()
            .occlude()
            .on_mouse_down_out(
                cx.listener(move |state, event: &gpui::MouseDownEvent, _, cx| {
                    if !measured
                        .get()
                        .is_some_and(|bounds| bounds.contains(&event.position))
                    {
                        close(state, cx);
                    }
                }),
            );
        for (index, choice) in choices.into_iter().enumerate() {
            let checked = selected == Some(index);
            let highlighted = index == self.highlight;
            let colors = p.list_card(checked);
            let aria = choice.detail.as_ref().map_or_else(
                || choice.label.clone(),
                |v| format!("{} ({v})", choice.label),
            );
            menu = menu.child(
                div()
                    .id((id, index))
                    .role(gpui::Role::Button)
                    .aria_label(aria)
                    .aria_selected(checked)
                    .relative()
                    .flex()
                    .items_center()
                    .h(px(height))
                    .pl_3()
                    .pr_2()
                    .rounded_md()
                    .bg(if highlighted && !checked {
                        colors.pointer_over
                    } else {
                        colors.background
                    })
                    .text_color(colors.foreground)
                    .when(checked, |el| {
                        el.child(selection_indicator(colors.indicator))
                    })
                    .cursor_pointer()
                    .hover(|s| s.bg(colors.pointer_over))
                    .active(|s| s.bg(colors.pressed))
                    .on_click(cx.listener(move |state, _, _, cx| choose(state, index, cx)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(div().truncate().child(choice.label))
                            .when_some(choice.detail, |el, detail| {
                                el.child(
                                    div()
                                        .truncate()
                                        .text_size(px(12.))
                                        .text_color(colors.secondary_text)
                                        .child(detail),
                                )
                            }),
                    ),
            );
        }
        // Align the selected item to the closed control, then fit to the window.
        let offset = px(4. + (height + 4.) * selected.unwrap_or(0) as f32);
        Some(
            deferred(
                anchored()
                    .anchor(Anchor::TopLeft)
                    .position(target.origin)
                    .offset(point(px(0.), -offset))
                    .snap_to_window_with_margin(px(8.))
                    .child(motion::flyout_entrance(menu, id, self.generation)),
            )
            .priority(2)
            .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keyboard_preview_does_not_commit_until_selection() {
        let mut menu = Dropdown::default();
        assert_eq!(menu.key("enter", 4), KeyAction::Ignored);
        menu.toggle(Some(2));
        assert_eq!(menu.generation, 1);
        assert_eq!(menu.key("down", 4), KeyAction::Changed);
        assert_eq!(menu.generation, 1);
        assert_eq!(menu.key("down", 4), KeyAction::Changed);
        assert_eq!(menu.key("enter", 4), KeyAction::Selected(3));
        assert!(!menu.is_open());
        menu.toggle(None);
        assert_eq!(menu.generation, 2);
        assert_eq!(menu.key("up", 4), KeyAction::Changed);
        assert_eq!(menu.key("space", 4), KeyAction::Selected(0));
        menu.toggle(Some(1));
        assert_eq!(menu.key("escape", 4), KeyAction::Changed);
        assert!(!menu.is_open());
        menu.toggle(Some(1));
        assert_eq!(menu.key("tab", 4), KeyAction::Tab);
        assert!(!menu.is_open());
    }
}
