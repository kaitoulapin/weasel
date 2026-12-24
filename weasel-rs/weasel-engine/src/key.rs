/// The compact, 16-bit IBus-derived modifier encoding used by Weasel IPC.
/// Expand it only at the librime boundary; the wire representation is unchanged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyEvent {
    pub code: u16,
    pub modifiers: u16,
}

impl KeyEvent {
    pub fn rime_modifiers(self) -> i32 {
        let mask = u32::from(self.modifiers);
        ((mask & 0xff) | ((mask & 0xff00) << 16)) as i32
    }

    pub fn exits_vim_insert_mode(self) -> bool {
        const CONTROL: u16 = 1 << 2;
        const RELEASE: u16 = 1 << 14;
        const ESCAPE: u16 = 0xff1b;
        self.modifiers & RELEASE == 0
            && (self.code == ESCAPE
                || (self.modifiers & CONTROL != 0 && matches!(self.code, 0x63 | 0x43 | 0x5b)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_compact_modifier_masks_preserve_the_legacy_bits() {
        for modifiers in 0..=u16::MAX {
            let key = KeyEvent { code: 0, modifiers };
            let raw = i32::from(modifiers);
            assert_eq!(key.rime_modifiers(), (raw & 0xff) | ((raw & 0xff00) << 16));
        }
    }

    #[test]
    fn vim_fallback_is_limited_to_unhandled_key_down_escape_and_control_keys() {
        for code in [0xff1b, 0x63, 0x43, 0x5b, 0x61, 0xff08] {
            for modifiers in [0, 4, 5, 1 << 14, (1 << 14) | 4] {
                let key = KeyEvent { code, modifiers };
                let expected = modifiers & (1 << 14) == 0
                    && (code == 0xff1b
                        || (modifiers & 4 != 0 && [0x63, 0x43, 0x5b].contains(&code)));
                assert_eq!(key.exits_vim_insert_mode(), expected, "{key:?}");
            }
        }
    }
}
