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

    fn max_len(self) -> usize {
        match self {
            Self::Color => 128,
            Self::Text => 2000,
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
        self.undo.clear();
        self.redo.clear();
        self.dragging = false;
    }

    pub fn clear_selection(&mut self) {
        self.current.anchor = self.current.caret;
        self.dragging = false;
    }

    pub fn set_value(&mut self, value: String) {
        let len = self.value().len();
        self.replace(0..len, &value);
    }

    pub fn mouse_down(&mut self, index: usize, extend: bool, clicks: usize) {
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
        if !kind.accepts(value) || self.value().len() - range.len() + value.len() > kind.max_len() {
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
            _ if !ctrl && !k.modifiers.alt => {
                let Some(text) = k
                    .key_char
                    .as_deref()
                    .or_else(|| (key.chars().count() == 1).then_some(key))
                else {
                    return KeyResult::Unhandled;
                };
                outcome(self.insert(text, kind))
            }
            _ => KeyResult::Unhandled,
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
    fn invalid_paste_does_not_destroy_the_selection() {
        let mut edit = TextEdit::default();
        edit.reset("0x123456".into());
        edit.mouse_down(0, false, 3);
        edit.mouse_up();
        assert!(!edit.insert("invalid\ncolor", InputKind::Color));
        assert_eq!(&edit.value()[edit.selection()], "0x123456");
        assert_eq!(boundary("微软", 4), 3);
    }
}
