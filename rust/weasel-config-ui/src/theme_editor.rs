use std::{cell::Cell, collections::BTreeMap, rc::Rc};

use gpui::{
    ClipboardItem, Context, FocusHandle, KeyDownEvent, Render, Subscription, Task, WeakEntity,
    Window, div, prelude::*, px, rgba,
};
use weasel_config::{Config, SYSTEM_COLORS, ThemeEdit};

use crate::{
    appearance::{ColorWatch, Palette, SystemColors},
    color_picker::{Hsv, color_picker},
    localization::{theme_field_id, theme_system_id, tr},
    preview::Preview,
    scrollbar::Scrollbar,
    view::{ButtonStyle, Settings, themed_button},
};

mod style_panel;
mod text_field;
use style_panel::StyleEditor;
use text_field::{InputVisual, fluent_input};

pub(crate) struct ThemeEditor {
    global_mode: bool,
    style: StyleEditor,
    parent: WeakEntity<Settings>,
    owner: isize,
    name: String,
    edit: Option<ThemeEdit>,
    draft: BTreeMap<String, String>,
    selected: usize,
    input: String,
    caret: usize,
    select_all: bool,
    input_focus: FocusHandle,
    caret_visible: bool,
    blink_task: Task<()>,
    _focus_subscriptions: Vec<Subscription>,
    resolved: Vec<u32>,
    channel_drag: Rc<Cell<Option<usize>>>,
    hue: f32,
    preview: Option<Preview>,
    preview_pending: bool,
    preview_error: Option<String>,
    error: Option<String>,
    busy: bool,
    scrollbar: Scrollbar,
    editor_scrollbar: Scrollbar,
    colors: SystemColors,
    _color_updates: Option<Task<()>>,
}

impl ThemeEditor {
    pub(crate) fn new(
        parent: WeakEntity<Settings>,
        owner: isize,
        id: String,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let view = cx.weak_entity();
        let closed = parent.clone();
        window.on_window_should_close(cx, move |_, cx| {
            if view.upgrade().is_some_and(|view| view.read(cx).busy) {
                return false;
            }
            let _ = closed.update(cx, |state, cx| state.theme_editor_closed(cx));
            true
        });
        let job = cx
            .background_executor()
            .spawn(async move { Config.edit_appearance(&id) });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |state, cx| {
                state.busy = false;
                match result {
                    Ok((edit, style)) => {
                        state.style.load(style);
                        state.edit = Some(edit);
                        state.preview_pending = true;
                        state.select(0);
                    }
                    Err(error) => state.error = Some(error.to_string()),
                }
                cx.notify();
            });
        })
        .detach();

        let mut colors = SystemColors::default();
        let color_updates = ColorWatch::new().map(|(watch, updates)| {
            colors = watch.read();
            cx.spawn(async move |this, cx| {
                while updates.recv().await.is_ok() {
                    if this
                        .update(cx, |state, cx| {
                            state.colors = watch.read();
                            state.preview_pending = true;
                            cx.notify();
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })
        });
        let input_focus = cx.focus_handle();
        let style = StyleEditor::new(cx);
        let mut focus_subscriptions = Vec::new();
        for (focus, global) in [(&input_focus, false), (style.focus_handle(), true)] {
            focus_subscriptions
                .push(cx.on_focus(focus, window, |state, _, cx| state.restart_blink(cx)));
            focus_subscriptions.push(cx.on_blur(focus, window, move |state, window, cx| {
                if global {
                    state.style.clear_selection();
                } else {
                    state.select_all = false;
                }
                if !state.input_focus.is_focused(window)
                    && !state.style.focus_handle().is_focused(window)
                {
                    state.stop_blink(cx);
                } else {
                    cx.notify();
                }
            }));
        }

        Self {
            global_mode: false,
            style,
            parent,
            owner,
            name,
            edit: None,
            draft: BTreeMap::new(),
            selected: 0,
            input: String::new(),
            caret: 0,
            select_all: false,
            input_focus,
            caret_visible: false,
            blink_task: Task::ready(()),
            _focus_subscriptions: focus_subscriptions,
            resolved: Vec::new(),
            channel_drag: Rc::new(Cell::new(None)),
            hue: 0.,
            preview: None,
            preview_pending: false,
            preview_error: None,
            error: None,
            busy: true,
            scrollbar: Scrollbar::default(),
            editor_scrollbar: Scrollbar::default(),
            colors,
            _color_updates: color_updates,
        }
    }

    fn restart_blink(&mut self, cx: &mut Context<Self>) {
        self.caret_visible = true;
        self.blink_task = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(500))
                    .await;
                if this
                    .update(cx, |state, cx| {
                        state.caret_visible = !state.caret_visible;
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        cx.notify();
    }

    fn stop_blink(&mut self, cx: &mut Context<Self>) {
        self.caret_visible = false;
        self.blink_task = Task::ready(());
        cx.notify();
    }

    fn focus_color_at(
        &mut self,
        index: usize,
        select_all: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        self.input_focus.focus(window, cx);
        self.select_all = select_all;
        self.caret = if select_all {
            self.input.len()
        } else {
            index.min(self.input.len())
        };
        self.restart_blink(cx);
    }

    fn refresh_preview(&mut self, window: &Window) {
        if !self.preview_pending {
            return;
        }
        self.preview_pending = false;
        let Some(edit) = &self.edit else {
            return;
        };
        // During partial typing keep the most recent valid rendering. Do not
        // send unvalidated values through the ABI or allow them to be applied.
        let changes = if self.global_mode {
            let Some(style) = &self.style.snapshot else {
                return;
            };
            if style.changes(&self.style.draft).is_err() {
                return;
            }
            &self.style.draft
        } else {
            if self.draft.values().any(|value| !edit.valid_color(value)) {
                return;
            }
            &self.draft
        };
        let result = (|| {
            if self.preview.is_none() {
                self.preview = Some(Preview::new(window, self.owner)?);
            }
            self.preview
                .as_mut()
                .expect("preview created")
                .update(edit, changes, self.global_mode)
        })();
        match result {
            Ok(resolved) => {
                self.resolved = resolved;
                self.preview_error = None;
                if !self.global_mode
                    && edit.colors[self.selected].value.is_none()
                    && !self.draft.contains_key(&edit.colors[self.selected].key)
                {
                    self.select(self.selected);
                }
            }
            Err(error) => self.preview_error = Some(error),
        }
    }

    fn selected_abgr(&self) -> Option<u32> {
        self.edit
            .as_ref()?
            .literal_abgr(&self.input)
            .or_else(|| self.resolved.get(self.selected).copied())
    }

    fn change_channel(&mut self, index: usize, level: u8, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(value) = self.selected_abgr() else {
            return;
        };
        let Some(edit) = &self.edit else {
            return;
        };
        let updated = replace_channel(value, index, level);
        if value == updated && edit.literal_abgr(&self.input).is_some() {
            return;
        }
        self.set_value(edit.encode_color(updated), cx);
    }

    pub(crate) fn pick_color(&mut self, channel: usize, x: f32, y: f32, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let (Some(abgr), Some(edit)) = (self.selected_abgr(), &self.edit) else {
            return;
        };
        let mut hsv = Hsv::from_abgr(abgr, self.hue);
        if channel == 4 {
            hsv.s = x;
            hsv.v = 1. - y;
        } else {
            hsv.h = x;
        }
        self.hue = hsv.h;
        let next = hsv.abgr(abgr.to_le_bytes()[3]);
        if abgr != next || edit.literal_abgr(&self.input).is_none() {
            self.set_value(edit.encode_color(next), cx);
        } else {
            cx.notify();
        }
    }

    fn pick_desktop(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(current) = self.selected_abgr() else {
            return;
        };
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        let job = cx
            .background_executor()
            .spawn(async { crate::preview::pick_desktop_color() });
        cx.spawn_in(window, async move |this, cx| {
            let result = job.await;
            let _ = this.update_in(cx, |state, _, cx| {
                state.busy = false;
                match result {
                    Ok(Some(color)) => {
                        if let Some(edit) = &state.edit {
                            // A desktop pixel has no theme alpha. Retain the current one.
                            let abgr = (current & 0xff00_0000) | (color & 0x00ff_ffff);
                            state.set_value(edit.encode_color(abgr), cx);
                        }
                    }
                    Ok(None) => {}
                    Err(error) => state.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn select(&mut self, index: usize) {
        self.channel_drag.set(None);
        let Some(edit) = &self.edit else {
            return;
        };
        let Some(color) = edit.colors.get(index) else {
            return;
        };
        self.selected = index;
        self.input = self
            .draft
            .get(&color.key)
            .cloned()
            .or_else(|| color.value.clone())
            .or_else(|| {
                self.resolved
                    .get(index)
                    .map(|value| edit.encode_color(*value))
            })
            .filter(|value| value.is_ascii())
            .unwrap_or_default();
        self.caret = self.input.len();
        self.select_all = false;
    }

    fn change_input(&mut self, value: String) {
        let Some(edit) = &self.edit else {
            return;
        };
        let color = &edit.colors[self.selected];
        if color.value.as_deref() == Some(&value) {
            self.draft.remove(&color.key);
        } else {
            self.draft.insert(color.key.clone(), value.clone());
        }
        self.input = value;
        self.error = None;
        self.preview_pending = true;
    }

    fn set_value(&mut self, value: String, cx: &mut Context<Self>) {
        self.caret = value.len();
        self.select_all = false;
        self.change_input(value);
        cx.notify();
    }

    // Color literals and system tokens are intentionally ASCII. A compact
    // single-line editor supports typing, cursor movement, select-all and paste.
    // No IME composition or native input-field dependency is necessary.
    fn input_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let k = &event.keystroke;
        let mut text = self.input.clone();
        self.caret = self.caret.min(text.len());
        if k.modifiers.control {
            match k.key.as_str() {
                "a" => {
                    self.select_all = true;
                    self.caret = text.len();
                }
                "c" => cx.write_to_clipboard(ClipboardItem::new_string(text)),
                "v" => {
                    if let Some(value) = cx.read_from_clipboard().and_then(|item| item.text()) {
                        let value = value.trim();
                        if value.is_ascii()
                            && value.len() <= 128
                            && !value.contains(['\r', '\n', '\0'])
                        {
                            if self.select_all {
                                text.clear();
                                self.caret = 0;
                            }
                            if text.len() + value.len() <= 128 {
                                text.insert_str(self.caret, value);
                                self.caret += value.len();
                                self.select_all = false;
                                self.change_input(text);
                            }
                        }
                    }
                }
                _ => return,
            }
        } else {
            match k.key.as_str() {
                "left" => {
                    self.caret = self.caret.saturating_sub(1);
                    self.select_all = false;
                }
                "right" => {
                    self.caret = (self.caret + 1).min(text.len());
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
                    } else if k.key == "backspace" && self.caret > 0 {
                        self.caret -= 1;
                        text.remove(self.caret);
                    } else if k.key == "delete" && self.caret < text.len() {
                        text.remove(self.caret);
                    }
                    self.select_all = false;
                    self.change_input(text);
                }
                _ => {
                    let ch = k.key_char.as_deref().unwrap_or(&k.key);
                    if ch.len() != 1
                        || !ch
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'#'))
                    {
                        return;
                    }
                    if self.select_all {
                        text.clear();
                        self.caret = 0;
                    }
                    if text.len() < 128 {
                        text.insert_str(self.caret, ch);
                        self.caret += 1;
                        self.select_all = false;
                        self.change_input(text);
                    }
                }
            }
        }
        cx.stop_propagation();
        self.restart_blink(cx);
    }

    fn reset_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(edit) = &self.edit {
            self.draft.remove(&edit.colors[self.selected].key);
        }
        self.input.clear();
        self.select(self.selected);
        self.preview_pending = true;
        cx.notify();
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.preview.take();
        let _ = self
            .parent
            .update(cx, |state, cx| state.theme_editor_closed(cx));
        window.remove_window();
    }

    fn apply(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(edit) = self.edit.clone() else {
            return;
        };
        let global = self.global_mode;
        if self.busy
            || if global {
                !self.style.dirty()
            } else {
                edit.changes(&self.draft)
                    .map_or(true, |changes| changes.is_empty())
            }
        {
            return;
        }
        let style = self.style.snapshot.clone();
        let other_pending = if global {
            !self.draft.is_empty()
        } else {
            !self.style.draft.is_empty()
        };
        self.busy = true;
        self.error = None;
        let draft = if global {
            self.style.draft.clone()
        } else {
            self.draft.clone()
        };
        let job = cx.background_executor().spawn(async move {
            let result = if global {
                match style {
                    Some(style) => Config.apply_global_style(&style, &draft),
                    None => unreachable!("global apply requires the loaded snapshot"),
                }
            } else {
                Config.apply_theme_colors(&edit, &draft)
            };
            // Preserve the other tab's unsaved edits. Only update the shared
            // preview YAML after applying; keep its original baselines so an
            // external change still causes the stale-draft check to fail.
            let refreshed = if result.is_ok() && other_pending {
                Some(Config.edit_appearance(&edit.id))
            } else {
                None
            };
            (result, refreshed)
        });
        cx.spawn_in(window, async move |this, cx| {
            let (result, refreshed) = job.await;
            let _ = this.update_in(cx, |state, window, cx| {
                state.busy = false;
                match result {
                    Ok(()) if !other_pending => state.close(window, cx),
                    Ok(()) => {
                        if global {
                            state.style.reset_all();
                        } else {
                            state.draft.clear();
                        }
                        match refreshed {
                            Some(Ok((theme, style))) => {
                                if global {
                                    if let Some(edit) = &mut state.edit {
                                        edit.preview_yaml = theme.preview_yaml;
                                    }
                                    state.style.load(style);
                                } else {
                                    state.edit = Some(theme);
                                    state.select(state.selected);
                                }
                                state.preview_pending = true;
                            }
                            Some(Err(error)) => state.error = Some(error.to_string()),
                            None => {}
                        }
                        cx.notify();
                    }
                    Err(error) => {
                        state.error = Some(error.to_string());
                        cx.notify();
                    }
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn scope_switch(&self, p: &Palette, cx: &Context<Self>) -> impl IntoElement {
        let mut tabs = div()
            .flex()
            .flex_none()
            .gap_1()
            .p_1()
            .rounded_lg()
            .bg(p.nav_subtle);
        for (global, label, pending) in [
            (false, "editor-colors", !self.draft.is_empty()),
            (true, "editor-global-style", !self.style.draft.is_empty()),
        ] {
            let selected = self.global_mode == global;
            let mut name = tr(label);
            if pending {
                name.push_str(" •");
            }
            tabs = tabs.child(
                div()
                    .id(("editor-scope", usize::from(global)))
                    .role(gpui::Role::Button)
                    .aria_label(name.clone())
                    .rounded_md()
                    .px_3()
                    .py_1()
                    .border_1()
                    .border_color(if selected { p.outline } else { rgba(0) })
                    .bg(if selected { p.surface } else { rgba(0) })
                    .text_color(if selected { p.fg } else { p.muted })
                    .when(!self.busy, |el| {
                        el.cursor_pointer()
                            .focusable()
                            .tab_stop(true)
                            .focus_visible(|s| s.border_color(p.accent))
                            .hover(|s| s.bg(p.hover))
                    })
                    .child(name)
                    .on_click(cx.listener(move |state, _, window, cx| {
                        if !state.busy && state.global_mode != global {
                            if state.input_focus.is_focused(window)
                                || state.style.focus_handle().is_focused(window)
                            {
                                window.blur(cx);
                            }
                            state.global_mode = global;
                            state.channel_drag.set(None);
                            state.preview_pending = true;
                            state.error = None;
                            cx.notify();
                        }
                    })),
            );
        }
        tabs
    }
}

fn replace_channel(abgr: u32, channel: usize, value: u8) -> u32 {
    let mut bytes = abgr.to_le_bytes();
    bytes[channel] = value;
    u32::from_le_bytes(bytes)
}

fn rgba_from_abgr(abgr: u32) -> gpui::Rgba {
    rgba(u32::from_be_bytes(abgr.to_le_bytes()))
}

fn color_slider(
    index: usize,
    abgr: u32,
    enabled: bool,
    drag: Rc<Cell<Option<usize>>>,
    p: &Palette,
    cx: &Context<ThemeEditor>,
) -> impl IntoElement {
    use gpui::{
        BorderStyle, Bounds, HitboxBehavior, MouseButton, MouseDownEvent, MouseMoveEvent,
        MouseUpEvent, canvas, point, quad, size,
    };
    let view = cx.weak_entity();
    let value = abgr.to_le_bytes()[index];
    let track = p.surface;
    let outline = p.outline;
    let thumb = p.fg;
    let slider = canvas(
        move |bounds, window, _| {
            window.insert_hitbox(bounds, HitboxBehavior::BlockMouseExceptScroll)
        },
        move |bounds, hit, window, _| {
            let y = bounds.origin.y + (bounds.size.height - px(8.)) * 0.5;
            let track_bounds =
                Bounds::new(point(bounds.origin.x, y), size(bounds.size.width, px(8.)));
            window.paint_quad(quad(
                track_bounds,
                px(2.),
                track,
                px(1.),
                outline,
                BorderStyle::default(),
            ));
            // Sample the channel gradient, including transparent alpha.
            let step = bounds.size.width / 32.0;
            for i in 0..32 {
                let level = (i * 255 / 31) as u8;
                let color = rgba_from_abgr(replace_channel(abgr, index, level));
                let segment = Bounds::new(
                    point(bounds.origin.x + step * i as f32, y),
                    size(step, px(8.)),
                );
                window.paint_quad(quad(
                    segment,
                    px(0.),
                    color,
                    px(0.),
                    gpui::transparent_black(),
                    BorderStyle::default(),
                ));
            }
            let center = bounds.origin.x + bounds.size.width * (f32::from(value) / 255.0);
            window.paint_quad(quad(
                Bounds::new(point(center - px(5.), y - px(2.)), size(px(10.), px(12.))),
                px(5.),
                track,
                px(2.),
                thumb,
                BorderStyle::default(),
            ));
            if !enabled {
                return;
            }
            let level_at = move |x: gpui::Pixels| {
                let width: f32 = bounds.size.width.into();
                let offset: f32 = (x - bounds.origin.x).into();
                ((offset / width.max(1.0)).clamp(0., 1.) * 255.).round() as u8
            };
            let hit_id = hit.id;
            let press = drag.clone();
            let first = view.clone();
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if phase.capture() && event.button == MouseButton::Left && hit_id.is_hovered(window)
                {
                    press.set(Some(index));
                    let _ = first.update(cx, |state, cx| {
                        state.change_channel(index, level_at(event.position.x), cx)
                    });
                    window.prevent_default();
                    cx.stop_propagation();
                }
            });
            let moving = drag.clone();
            let next = view.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase.capture() && moving.get() == Some(index) {
                    if event.dragging() {
                        let _ = next.update(cx, |state, cx| {
                            state.change_channel(index, level_at(event.position.x), cx)
                        });
                        cx.stop_propagation();
                    } else {
                        moving.set(None);
                    }
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase.capture() && event.button == MouseButton::Left && drag.get() == Some(index)
                {
                    drag.set(None);
                    cx.stop_propagation();
                }
            });
        },
    )
    .flex_1()
    .h(px(20.));
    div()
        .flex()
        .items_center()
        .gap_2()
        .flex_1()
        .min_w_0()
        .child(div().w(px(14.)).child(["R", "G", "B", "A"][index]))
        .child(slider)
        .child(
            div()
                .w(px(28.))
                .text_sm()
                .text_color(p.muted)
                .child(value.to_string()),
        )
}

fn control(
    id: impl Into<gpui::ElementId>,
    label: impl Into<gpui::SharedString>,
    enabled: bool,
    primary: bool,
    p: &Palette,
    action: impl Fn(&mut ThemeEditor, &mut Window, &mut Context<ThemeEditor>) + 'static,
    cx: &Context<ThemeEditor>,
) -> impl IntoElement {
    let label = label.into();
    themed_button(
        id,
        label.clone(),
        label,
        ButtonStyle { enabled, primary },
        p,
        move |state, window, cx| {
            if !state.busy {
                action(state, window, cx);
            }
        },
        cx,
    )
}

impl Render for ThemeEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.refresh_preview(window);
        let p = Palette::new(window.appearance(), self.colors);
        let mut frame = div()
            .size_full()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .bg(p.background)
            .text_color(p.fg)
            .text_size(px(14.))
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
            .child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(22.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .whitespace_normal()
                            .child(if self.global_mode {
                                tr("editor-global-title")
                            } else {
                                self.name.clone()
                            }),
                    )
                    .child(self.scope_switch(&p, cx)),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(p.muted)
                    .whitespace_normal()
                    .when(self.global_mode, |el| {
                        el.p_3()
                            .rounded_md()
                            .bg(p.card_fill)
                            .border_1()
                            .border_color(p.accent)
                            .text_color(p.fg)
                    })
                    .child(tr(if self.global_mode {
                        "editor-global-description"
                    } else {
                        "theme-edit-description"
                    })),
            );
        if self.busy {
            frame = frame.child(div().text_color(p.muted).child(tr("working")));
        }
        if let Some(error) = self.error.as_ref().or(self.preview_error.as_ref()) {
            frame = frame.child(
                div()
                    .text_color(p.error)
                    .whitespace_normal()
                    .child(error.clone()),
            );
        }
        if self.global_mode {
            frame = frame.child(
                self.style
                    .render(self.busy, self.caret_visible, window, &p, cx),
            );
        } else if let Some(edit) = &self.edit {
            let mut list = div().flex().flex_col().gap_1();
            for (i, color) in edit.colors.iter().enumerate() {
                let value = self.draft.get(&color.key).or(color.value.as_ref());
                let selected = self.selected == i;
                let swatch = self.resolved.get(i).map_or(p.surface, |abgr| {
                    let [r, g, b, a] = abgr.to_le_bytes();
                    rgba(u32::from_be_bytes([r, g, b, a]))
                });
                let mut row = div()
                    .id(("color-row", i))
                    .flex()
                    .items_center()
                    .gap_3()
                    .rounded_md()
                    .border_1()
                    .border_color(if selected { p.accent } else { p.outline })
                    .bg(p.card_fill)
                    .px_3()
                    .py_2()
                    .cursor_pointer()
                    .child(
                        div()
                            .size(px(24.))
                            .flex_none()
                            .rounded_sm()
                            .border_1()
                            .border_color(p.outline)
                            .bg(swatch),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .whitespace_normal()
                                    .child(tr(&theme_field_id(&color.key))),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(p.muted)
                                    .whitespace_normal()
                                    .child(color.key.clone()),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_sm()
                                    .text_color(if value.is_some_and(|v| !edit.valid_color(v)) {
                                        p.error
                                    } else {
                                        p.muted
                                    })
                                    .child(
                                        value
                                            .cloned()
                                            .unwrap_or_else(|| tr("theme-color-inherited")),
                                    ),
                            ),
                    )
                    .on_click(cx.listener(move |state, _, window, cx| {
                        if !state.busy {
                            if state.input_focus.is_focused(window) {
                                window.blur(cx);
                            }
                            state.select(i);
                            cx.notify();
                        }
                    }));
                if selected {
                    row = row.child(div().w(px(3.)).h(px(16.)).rounded_full().bg(p.accent));
                }
                list = list.child(row);
            }
            // The list owns the scroll position; editing controls stay in view.
            // Reserve the inter-column gap for its overlaid scroll rail.
            let list_pane = div()
                .w(px(320.))
                .flex_none()
                .min_h_0()
                .flex()
                .flex_col()
                .child(self.scrollbar.view(
                    "theme-color-list",
                    list.into_any_element(),
                    &p,
                    px(16.),
                ));
            let color = &edit.colors[self.selected];
            let focused = self.input_focus.is_focused(window) && window.is_window_active();
            let view = cx.weak_entity();
            let input = fluent_input(
                InputVisual {
                    text: &self.input,
                    caret: self.caret,
                    selected: self.select_all,
                    focused,
                    caret_visible: self.caret_visible,
                },
                &p,
                move |index, select_all, window, cx| {
                    let _ = view.update(cx, |state, cx| {
                        state.focus_color_at(index, select_all, window, cx)
                    });
                },
            )
            .id("color-value")
            .track_focus(&self.input_focus)
            .tab_stop(true)
            .flex_1()
            .on_click(cx.listener(|state, _, window, cx| {
                state.focus_color_at(state.input.len(), false, window, cx);
            }))
            .on_key_down(cx.listener(Self::input_key));
            let mut system = div().flex().flex_wrap().gap_1();
            for (i, token) in SYSTEM_COLORS.into_iter().enumerate() {
                let label = tr(&theme_system_id(token));
                system = system.child(themed_button(
                    ("system-color", i),
                    format!("{label} ({token})").into(),
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .child(label)
                        .child(div().text_size(px(12.)).child(token)),
                    ButtonStyle {
                        enabled: !self.busy,
                        primary: self.input == token,
                    },
                    &p,
                    move |state: &mut ThemeEditor, _, cx| {
                        if !state.busy {
                            state.set_value(token.to_owned(), cx);
                        }
                    },
                    cx,
                ));
            }
            let editor_card = div()
                .flex_none()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_2()
                .rounded_md()
                .border_1()
                .border_color(p.outline)
                .bg(p.card_fill)
                .p_3()
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .whitespace_normal()
                                        .child(tr(&theme_field_id(&color.key))),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(p.muted)
                                        .whitespace_normal()
                                        .child(color.key.clone()),
                                ),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(p.muted)
                                .child(format!("{:?}", edit.format).to_ascii_uppercase()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(input)
                        .child(control(
                            "undo-color",
                            tr("revert-changes"),
                            !self.busy && self.draft.contains_key(&color.key),
                            false,
                            &p,
                            |state, _, cx| state.reset_selected(cx),
                            cx,
                        )),
                )
                .when_some(self.selected_abgr(), |mut el, abgr| {
                    el = el
                        .child(color_picker(
                            Hsv::from_abgr(abgr, self.hue),
                            !self.busy,
                            self.channel_drag.clone(),
                            cx,
                        ))
                        .child(div().flex().justify_end().child(control(
                            "pick-desktop-color",
                            tr("theme-pick-desktop"),
                            !self.busy,
                            false,
                            &p,
                            |state, window, cx| state.pick_desktop(window, cx),
                            cx,
                        )));
                    for index in 0..4 {
                        el = el.child(div().flex().child(color_slider(
                            index,
                            abgr,
                            !self.busy,
                            self.channel_drag.clone(),
                            &p,
                            cx,
                        )));
                    }
                    el
                })
                .when(
                    !self.input.is_empty() && !edit.valid_color(&self.input),
                    |el| {
                        el.child(
                            div()
                                .text_sm()
                                .text_color(p.error)
                                .child(tr("theme-color-invalid")),
                        )
                    },
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(p.muted)
                        .child(tr("theme-system-colors")),
                )
                .child(system);
            let editor_pane = div()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .h_full()
                .flex()
                .flex_col()
                .child(self.editor_scrollbar.view(
                    "theme-color-editor",
                    editor_card.into_any_element(),
                    &p,
                    px(16.),
                ));
            frame = frame.child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .gap_6()
                    .items_start()
                    .child(list_pane.h_full())
                    .child(editor_pane),
            );
        } else {
            frame = frame.child(div().flex_1());
        }
        let dirty = if self.global_mode {
            self.style.dirty()
        } else {
            self.edit.as_ref().is_some_and(|edit| {
                edit.changes(&self.draft)
                    .is_ok_and(|changes| !changes.is_empty())
            })
        };
        frame.child(
            div()
                .flex_none()
                .flex()
                .justify_end()
                .gap_2()
                .child(control(
                    "revert-theme-colors",
                    tr("revert-changes"),
                    !self.busy
                        && if self.global_mode {
                            !self.style.draft.is_empty()
                        } else {
                            !self.draft.is_empty()
                        },
                    false,
                    &p,
                    |state, _, cx| {
                        if state.global_mode {
                            state.style.reset_all();
                        } else {
                            state.draft.clear();
                            state.input.clear();
                            state.select(state.selected);
                        }
                        state.preview_pending = true;
                        cx.notify();
                    },
                    cx,
                ))
                .child(control(
                    "cancel-theme-edit",
                    tr("theme-edit-cancel"),
                    !self.busy,
                    false,
                    &p,
                    |state, window, cx| state.close(window, cx),
                    cx,
                ))
                .child(control(
                    "apply-theme-colors",
                    tr("apply"),
                    !self.busy && dirty,
                    true,
                    &p,
                    |state, window, cx| state.apply(window, cx),
                    cx,
                )),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sliders_change_only_the_selected_channel() {
        let abgr = 0x8012_3456;
        assert_eq!(replace_channel(abgr, 0, 0xff), 0x8012_34ff);
        assert_eq!(replace_channel(abgr, 1, 0xff), 0x8012_ff56);
        assert_eq!(replace_channel(abgr, 2, 0xff), 0x80ff_3456);
        assert_eq!(replace_channel(abgr, 3, 0xff), 0xff12_3456);
    }
}
