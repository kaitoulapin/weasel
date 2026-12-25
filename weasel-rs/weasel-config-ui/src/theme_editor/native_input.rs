//! GPUI's native text services operate on UTF-16 ranges. Keep the shared
//! editing model in UTF-8 and publish only committed changes to the preview.
use std::ops::Range;

use gpui::{Bounds, EntityInputHandler, Pixels, Point, ShapedLine, UTF16Selection, point, px};

use super::*;

pub(super) struct InputGeometry {
    pub line: ShapedLine,
    pub bounds: Bounds<Pixels>,
    pub clip: Bounds<Pixels>,
}

impl ThemeEditor {
    fn native_input(&self, window: &Window) -> Option<(&TextEdit, InputKind)> {
        if self.busy {
            return None;
        }
        if self.global_mode()
            && self.style.field_enabled()
            && self.style.focus_handle().is_focused(window)
        {
            let field = self.style.field()?;
            if matches!(
                field.kind,
                weasel_config::StyleKind::Text | weasel_config::StyleKind::Integer
            ) {
                return Some((&self.style.input, InputKind::Text));
            }
        } else if !self.global_mode() && self.input_focus.is_focused(window) {
            return Some((&self.input, InputKind::Color));
        }
        None
    }

    fn native_input_mut(&mut self, window: &Window) -> Option<(&mut TextEdit, InputKind)> {
        let (_, kind) = self.native_input(window)?;
        Some((
            if self.global_mode() {
                &mut self.style.input
            } else {
                &mut self.input
            },
            kind,
        ))
    }

    fn native_input_changed(&mut self, changed: bool, window: &Window, cx: &mut Context<Self>) {
        if changed {
            if self.global_mode() {
                self.style.record_value(false);
                self.error = None;
                self.preview_pending = true;
            } else {
                self.change_input(false);
            }
        }
        let focus = if self.global_mode() {
            self.style.focus_handle()
        } else {
            &self.input_focus
        };
        window.notify_text_input_changed(focus);
        self.restart_blink(cx);
    }

    fn native_geometry(&self, window: &Window) -> Option<(&TextEdit, &InputGeometry)> {
        let (edit, _) = self.native_input(window)?;
        let geometry = self.input_geometry.as_ref()?;
        // A platform query may arrive before the next paint. Never use stale
        // glyph positions for a different string.
        (geometry.line.text.as_str() == edit.value().replace(['\r', '\n'], " "))
            .then_some((edit, geometry))
    }
}

impl EntityInputHandler for ThemeEditor {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let (edit, _) = self.native_input(window)?;
        let range = edit.range_from_utf16(range);
        *actual = Some(edit.range_to_utf16(range.clone()));
        Some(edit.value()[range].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let (edit, _) = self.native_input(window)?;
        Some(UTF16Selection {
            range: edit.range_to_utf16(edit.selection()),
            reversed: edit.selection_reversed(),
        })
    }

    fn marked_text_range(
        &self,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        let (edit, _) = self.native_input(window)?;
        edit.marked_range().map(|range| edit.range_to_utf16(range))
    }

    fn set_selected_text_range(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((edit, _)) = self.native_input_mut(window) {
            edit.select_utf16(range);
            let focus = if self.global_mode() {
                self.style.focus_handle()
            } else {
                &self.input_focus
            };
            window.notify_text_selection_changed(focus);
            self.restart_blink(cx);
        }
    }

    fn text_length_utf16(&mut self, window: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.native_input(window)?.0.value().encode_utf16().count())
    }

    fn accepts_text_input(&self, window: &mut Window, _: &mut Context<Self>) -> bool {
        self.native_input(window).is_some()
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((edit, _)) = self.native_input_mut(window) {
            let changed = edit.finish_composition();
            self.native_input_changed(changed, window, cx);
        }
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((edit, kind)) = self.native_input_mut(window) {
            let changed = edit.commit_text(range, value, kind);
            self.native_input_changed(changed, window, cx);
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        value: &str,
        selection: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((edit, kind)) = self.native_input_mut(window) {
            edit.mark_text(range, value, selection, kind);
            self.native_input_changed(false, window, cx);
        }
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        _: Bounds<Pixels>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let (edit, geometry) = self.native_geometry(window)?;
        let range = edit.range_from_utf16(range);
        let x = |index| {
            (geometry.bounds.left() + geometry.line.x_for_index(index))
                .max(geometry.clip.left())
                .min(geometry.clip.right())
        };
        let start = x(range.start);
        let end = x(range.end);
        Some(Bounds::from_corners(
            point(start.min(end), geometry.bounds.top()),
            point(start.max(end).max(start + px(1.)), geometry.bounds.bottom()),
        ))
    }

    fn selection_bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(range, bounds, window, cx)
            .into_iter()
            .collect()
    }

    fn character_index_for_point(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let (edit, geometry) = self.native_geometry(window)?;
        let index = geometry
            .line
            .closest_index_for_x(position.x - geometry.bounds.left());
        Some(edit.range_to_utf16(index..index).start)
    }
}
