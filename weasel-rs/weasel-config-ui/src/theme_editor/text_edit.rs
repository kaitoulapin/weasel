//! Shared, UTF-8-safe single-line editing model for both configuration tabs.
use std::ops::Range;

use gpui::{App, ClipboardItem, KeyDownEvent};

const HISTORY_LIMIT: usize = 128;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Snapshot {
    text: String,
    anchor: usize,
    caret: usize,
}

#[derive(Debug, Clone, Copy)]
pub(super) enum InputKind {
    Color,
    Text,
}

impl InputKind {
    fn accepts(self, value: &str) -> bool {
        match self {
            Self::Color => value
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'#')),
            Self::Text => !value.chars().any(char::is_control),
        }
    }

    fn max_len(self) -> Option<usize> {
        match self {
            Self::Color => Some(128),
            Self::Text => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum KeyResult {
    Unhandled,
    Handled,
    Changed,
}

#[derive(Default)]
pub(super) struct TextEdit {
    current: Snapshot,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    dragging: bool,
    composition: Option<(Snapshot, Range<usize>)>,
}

impl TextEdit {
    pub fn value(&self) -> &str {
        &self.current.text
    }
    pub fn caret(&self) -> usize {
        self.current.caret
    }
    pub fn selection(&self) -> Range<usize> {
        self.current.anchor.min(self.current.caret)..self.current.anchor.max(self.current.caret)
    }
    pub fn dragging(&self) -> bool {
        self.dragging
    }
    pub fn is_pristine(&self) -> bool {
        self.undo.is_empty()
    }

    pub fn reset(&mut self, value: String) {
        let end = value.len();
        self.current = Snapshot {
            text: value,
            anchor: end,
            caret: end,
        };
        self.composition = None;
        self.undo.clear();
        self.redo.clear();
        self.dragging = false;
    }

    pub fn clear_selection(&mut self) {
        self.cancel_composition();
        self.current.anchor = self.current.caret;
        self.dragging = false;
    }

    pub fn set_value(&mut self, value: String) {
        self.cancel_composition();
        let len = self.value().len();
        self.replace(0..len, &value);
    }

    pub fn mouse_down(&mut self, index: usize, extend: bool, clicks: usize) {
        self.cancel_composition();
        let index = boundary(self.value(), index);
        if clicks >= 3 {
            self.current.anchor = 0;
            self.current.caret = self.value().len();
        } else if clicks == 2 {
            let word = word_at(self.value(), index);
            self.current.anchor = word.start;
            self.current.caret = word.end;
        } else {
            self.current.caret = index;
            if !extend {
                self.current.anchor = index;
            }
        }
        self.dragging = true;
    }

    pub fn mouse_move(&mut self, index: usize) {
        if self.dragging {
            self.current.caret = boundary(self.value(), index);
        }
    }

    pub fn mouse_up(&mut self) {
        self.dragging = false;
    }

    fn push(history: &mut Vec<Snapshot>, snapshot: Snapshot) {
        if history.len() >= HISTORY_LIMIT {
            history.remove(0);
        }
        history.push(snapshot);
    }

    fn replace(&mut self, range: Range<usize>, value: &str) -> bool {
        let changed = self.current.text[range.clone()] != *value;
        if changed {
            Self::push(&mut self.undo, self.current.clone());
            self.redo.clear();
            self.current.text.replace_range(range.clone(), value);
        }
        self.current.caret = range.start + value.len();
        self.current.anchor = self.current.caret;
        changed
    }

    fn insert(&mut self, value: &str, kind: InputKind) -> bool {
        let range = self.selection();
        if !kind.accepts(value)
            || kind
                .max_len()
                .is_some_and(|limit| self.value().len() - range.len() + value.len() > limit)
        {
            return false;
        }
        self.replace(range, value)
    }

    fn undo(&mut self) -> bool {
        let Some(previous) = self.undo.pop() else {
            return false;
        };
        let old = std::mem::replace(&mut self.current, previous);
        Self::push(&mut self.redo, old);
        true
    }

    fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        let old = std::mem::replace(&mut self.current, next);
        Self::push(&mut self.undo, old);
        true
    }

    fn move_to(&mut self, index: usize, extend: bool) {
        self.current.caret = boundary(self.value(), index);
        if !extend {
            self.current.anchor = self.current.caret;
        }
    }

    fn move_horizontal(&mut self, right: bool, by_word: bool, extend: bool) {
        let selected = self.selection();
        if !extend && !selected.is_empty() && !by_word {
            self.move_to(if right { selected.end } else { selected.start }, false);
            return;
        }
        let caret = self.caret();
        let value = self.value();
        let next = match (right, by_word) {
            (true, true) => word_right(value, caret),
            (false, true) => word_left(value, caret),
            (true, false) => next_boundary(value, caret),
            (false, false) => previous_boundary(value, caret),
        };
        self.move_to(next, extend);
    }

    fn delete(&mut self, backward: bool, by_word: bool) -> bool {
        let mut range = self.selection();
        if range.is_empty() {
            let caret = self.caret();
            let text = self.value();
            range = if backward {
                (if by_word {
                    word_left(text, caret)
                } else {
                    previous_boundary(text, caret)
                })..caret
            } else {
                caret..(if by_word {
                    word_right(text, caret)
                } else {
                    next_boundary(text, caret)
                })
            };
        }
        self.replace(range, "")
    }

    pub fn handle_key(&mut self, event: &KeyDownEvent, cx: &mut App, kind: InputKind) -> KeyResult {
        if self.composition.is_some() {
            return KeyResult::Unhandled;
        }
        let k = &event.keystroke;
        let key = k.key.as_str();
        let ctrl = k.modifiers.control;
        let shift = k.modifiers.shift;
        let outcome = |changed| {
            if changed {
                KeyResult::Changed
            } else {
                KeyResult::Handled
            }
        };
        if ctrl && !k.modifiers.alt {
            match key {
                "a" => {
                    self.current.anchor = 0;
                    self.current.caret = self.value().len();
                    return KeyResult::Handled;
                }
                "c" | "insert" => {
                    self.copy(cx);
                    return KeyResult::Handled;
                }
                "x" => {
                    let copied = self.copy(cx);
                    return outcome(copied && self.delete(false, false));
                }
                "v" => return outcome(self.paste(cx, kind)),
                "z" if shift => return outcome(self.redo()),
                "z" => return outcome(self.undo()),
                "y" => return outcome(self.redo()),
                _ => {}
            }
        }
        if shift && !ctrl {
            match key {
                "insert" => return outcome(self.paste(cx, kind)),
                "delete" => {
                    let copied = self.copy(cx);
                    return outcome(copied && self.delete(false, false));
                }
                _ => {}
            }
        }
        match key {
            "left" | "right" => {
                self.move_horizontal(key == "right", ctrl, shift);
                KeyResult::Handled
            }
            "home" | "end" => {
                self.move_to(if key == "home" { 0 } else { self.value().len() }, shift);
                KeyResult::Handled
            }
            "backspace" | "delete" => outcome(self.delete(key == "backspace", ctrl)),
            // Printable input is delivered exactly once by the platform input
            // handler (WM_CHAR or an IME result), not by raw key events.
            _ => KeyResult::Unhandled,
        }
    }

    pub fn marked_range(&self) -> Option<Range<usize>> {
        self.composition.as_ref().map(|(_, range)| range.clone())
    }

    pub fn selection_reversed(&self) -> bool {
        self.current.caret < self.current.anchor
    }

    pub fn range_to_utf16(&self, range: Range<usize>) -> Range<usize> {
        let offset = |index: usize| self.value()[..index].encode_utf16().count();
        offset(range.start)..offset(range.end)
    }

    pub fn range_from_utf16(&self, range: Range<usize>) -> Range<usize> {
        utf8_offset(self.value(), range.start)
            ..utf8_offset(self.value(), range.end.max(range.start))
    }

    pub fn select_utf16(&mut self, range: Range<usize>) {
        let range = self.range_from_utf16(range);
        self.current.anchor = range.start;
        self.current.caret = range.end;
    }

    pub fn cancel_composition(&mut self) {
        if let Some((original, _)) = self.composition.take() {
            self.current = original;
        }
    }

    pub fn finish_composition(&mut self) -> bool {
        let Some((original, _)) = self.composition.take() else {
            return false;
        };
        if self.current.text == original.text {
            return false;
        }
        Self::push(&mut self.undo, original);
        self.redo.clear();
        true
    }

    // Preedit is visible but not added to undo history or written to a draft.
    pub fn mark_text(
        &mut self,
        range: Option<Range<usize>>,
        value: &str,
        selection: Option<Range<usize>>,
        kind: InputKind,
    ) {
        if value.is_empty() {
            self.cancel_composition();
            return;
        }
        let range = range
            .map(|range| self.range_from_utf16(range))
            .or_else(|| self.marked_range())
            .unwrap_or_else(|| self.selection());
        if !kind.accepts(value)
            || kind
                .max_len()
                .is_some_and(|limit| self.value().len() - range.len() + value.len() > limit)
        {
            return;
        }
        let original = self
            .composition
            .take()
            .map_or_else(|| self.current.clone(), |(original, _)| original);
        self.current.text.replace_range(range.clone(), value);
        let marked = range.start..range.start + value.len();
        let selected = selection
            .map(|selected| {
                let start = utf8_offset(value, selected.start);
                let end = utf8_offset(value, selected.end.max(selected.start));
                marked.start + start..marked.start + end
            })
            .unwrap_or(marked.end..marked.end);
        self.current.anchor = selected.start;
        self.current.caret = selected.end;
        self.composition = Some((original, marked));
    }

    pub fn commit_text(
        &mut self,
        range: Option<Range<usize>>,
        value: &str,
        kind: InputKind,
    ) -> bool {
        if range.is_none() && value.is_empty() && self.composition.is_none() {
            return false;
        }
        let range = range
            .map(|range| self.range_from_utf16(range))
            .or_else(|| self.marked_range())
            .unwrap_or_else(|| self.selection());
        if !kind.accepts(value)
            || kind
                .max_len()
                .is_some_and(|limit| self.value().len() - range.len() + value.len() > limit)
        {
            self.cancel_composition();
            return false;
        }
        if self.composition.is_some() {
            if value.is_empty() {
                self.cancel_composition();
                return false;
            }
            self.current.text.replace_range(range.clone(), value);
            self.current.caret = range.start + value.len();
            self.current.anchor = self.current.caret;
            self.finish_composition()
        } else {
            self.replace(range, value)
        }
    }

    fn copy(&self, cx: &mut App) -> bool {
        let range = self.selection();
        if range.is_empty() {
            return false;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(self.value()[range].to_owned()));
        true
    }

    fn paste(&mut self, cx: &mut App, kind: InputKind) -> bool {
        cx.read_from_clipboard()
            .and_then(|item| item.text())
            .is_some_and(|value| {
                self.insert(
                    if matches!(kind, InputKind::Color) {
                        value.trim()
                    } else {
                        &value
                    },
                    kind,
                )
            })
    }
}

// Native text services count UTF-16 code units, whereas Rust strings use
// UTF-8 bytes. Clamp out-of-range offsets and never split a surrogate pair.
fn utf8_offset(text: &str, offset: usize) -> usize {
    let mut units = 0;
    for (index, ch) in text.char_indices() {
        if units >= offset {
            return index;
        }
        units += ch.len_utf16();
    }
    text.len()
}

fn boundary(text: &str, index: usize) -> usize {
    let mut index = index.min(text.len());
    while !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

fn previous_boundary(text: &str, index: usize) -> usize {
    text[..index]
        .char_indices()
        .next_back()
        .map_or(0, |(i, _)| i)
}

fn next_boundary(text: &str, index: usize) -> usize {
    index + text[index..].chars().next().map_or(0, char::len_utf8)
}

fn class(c: char) -> u8 {
    if c.is_whitespace() {
        0
    } else if c.is_alphanumeric() || c == '_' {
        1
    } else {
        2
    }
}

fn word_left(text: &str, index: usize) -> usize {
    let mut iter = text[..index].char_indices().rev().peekable();
    while iter.peek().is_some_and(|(_, c)| c.is_whitespace()) {
        iter.next();
    }
    let Some((mut start, ch)) = iter.next() else {
        return 0;
    };
    while let Some(&(i, c)) = iter.peek() {
        if class(c) != class(ch) {
            break;
        }
        start = i;
        iter.next();
    }
    start
}

fn word_right(text: &str, index: usize) -> usize {
    let mut iter = text[index..].char_indices().peekable();
    if let Some((_, ch)) = iter.peek().copied() {
        while iter.peek().is_some_and(|(_, c)| class(*c) == class(ch)) {
            iter.next();
        }
    }
    while iter.peek().is_some_and(|(_, c)| c.is_whitespace()) {
        iter.next();
    }
    iter.peek().map_or(text.len(), |(i, _)| index + i)
}

fn word_at(text: &str, index: usize) -> Range<usize> {
    if text.is_empty() {
        return 0..0;
    }
    let index = if index == text.len() {
        previous_boundary(text, index)
    } else {
        index
    };
    let ch = text[index..].chars().next().unwrap();
    let kind = class(ch);
    let mut start = index;
    for (i, c) in text[..index].char_indices().rev() {
        if class(c) != kind {
            break;
        }
        start = i;
    }
    let mut end = index;
    for (i, c) in text[index..].char_indices() {
        if class(c) != kind {
            break;
        }
        end = index + i + c.len_utf8();
    }
    start..end
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_shift_edit_undo_and_redo_preserve_utf8_and_selection() {
        let mut edit = TextEdit::default();
        edit.reset("a微软bc".into());
        edit.mouse_down(1, false, 1);
        edit.mouse_move(7);
        edit.mouse_up();
        assert_eq!(&edit.value()[edit.selection()], "微软");
        assert!(edit.insert("中", InputKind::Text));
        assert_eq!(edit.value(), "a中bc");
        assert!(edit.undo());
        assert_eq!(&edit.value()[edit.selection()], "微软");
        assert!(edit.redo());
        assert_eq!(edit.value(), "a中bc");
        edit.move_horizontal(true, false, true);
        assert_eq!(&edit.value()[edit.selection()], "b");
        edit.delete(false, false);
        assert_eq!(edit.value(), "a中c");
        assert!(edit.undo());
        assert_eq!(&edit.value()[edit.selection()], "b");
    }

    #[test]
    fn word_navigation_double_click_and_branching_history() {
        let mut edit = TextEdit::default();
        edit.reset("hello world".into());
        edit.mouse_down(7, false, 2);
        edit.mouse_up();
        assert_eq!(&edit.value()[edit.selection()], "world");
        edit.insert("weasel", InputKind::Text);
        assert_eq!(edit.value(), "hello weasel");
        edit.undo();
        edit.insert("rime", InputKind::Text);
        assert!(!edit.redo());
        edit.move_horizontal(false, true, true);
        assert_eq!(&edit.value()[edit.selection()], "rime");
    }

    #[test]
    fn long_font_descriptors_remain_editable() {
        let mut edit = TextEdit::default();
        let font = format!("{}Microsoft YaHei", "Segoe UI Emoji:2600:2600,".repeat(180));
        assert!(edit.insert(&font, InputKind::Text));
        assert_eq!(edit.value(), font);
        assert!(edit.commit_text(None, ",\u{5b57}\u{4f53}", InputKind::Text));
        assert_eq!(edit.value(), format!("{font},\u{5b57}\u{4f53}"));
        assert!(edit.undo());
        assert_eq!(edit.value(), font);
        let mut color = TextEdit::default();
        assert!(!color.insert(&"F".repeat(129), InputKind::Color));
    }

    #[test]
    fn invalid_paste_does_not_destroy_the_selection() {
        let mut edit = TextEdit::default();
        edit.reset("0x123456".into());
        edit.mouse_down(0, false, 3);
        edit.mouse_up();
        assert!(!edit.insert("invalid\ncolor", InputKind::Color));
        assert_eq!(&edit.value()[edit.selection()], "0x123456");
        assert_eq!(boundary("微软", 4), 3);
    }

    #[test]
    fn native_composition_is_utf16_safe_and_one_undo_step() {
        let mut edit = TextEdit::default();
        edit.reset("A🙂Z".into());
        edit.select_utf16(1..3);
        edit.mark_text(None, "に", Some(1..1), InputKind::Text);
        assert_eq!(edit.value(), "AにZ");
        assert!(edit.is_pristine());
        edit.mark_text(None, "日本🙂", Some(2..4), InputKind::Text);
        assert_eq!(edit.range_to_utf16(edit.selection()), 3..5);
        assert_eq!(edit.marked_range(), Some(1..11));
        assert!(edit.commit_text(None, "日本語", InputKind::Text));
        assert_eq!(edit.value(), "A日本語Z");
        assert!(edit.undo());
        assert_eq!(edit.value(), "A🙂Z");
        assert_eq!(edit.range_to_utf16(edit.selection()), 1..3);
        assert!(edit.redo());
        assert_eq!(edit.value(), "A日本語Z");
    }

    #[test]
    fn cancelled_composition_restores_original_selection_and_history() {
        let mut edit = TextEdit::default();
        edit.reset("原文".into());
        edit.select_utf16(0..2);
        edit.mark_text(None, "한글", None, InputKind::Text);
        assert!(!edit.commit_text(None, "", InputKind::Text));
        assert_eq!(edit.value(), "原文");
        assert_eq!(edit.range_to_utf16(edit.selection()), 0..2);
        assert!(edit.is_pristine());
        assert!(!edit.commit_text(None, "", InputKind::Text));
        assert_eq!(edit.value(), "原文");
        assert!(!edit.commit_text(None, "中文", InputKind::Color));
        assert_eq!(edit.value(), "原文");
        assert!(edit.commit_text(None, "0x123456", InputKind::Color));
        assert_eq!(edit.value(), "0x123456");
    }
}
