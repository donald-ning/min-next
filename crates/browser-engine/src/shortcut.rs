//! Host-wide shortcuts forwarded from CEF key events.
//!
//! CEF reports native key presses with Windows virtual-key codes and event
//! flags. Only combos the host has a GPUI binding for are forwarded (and
//! consumed); everything else — clipboard, undo, page shortcuts — stays with
//! Chromium, because consuming a key the host ignores would silently break the
//! page.
//!
//! Tokens use the same spelling as the app's key bindings (`cmd-t`,
//! `shift-cmd-]`, `ctrl-tab`, …); `all()` lets tests parse every entry with
//! GPUI's keystroke parser.

const SHIFT: u32 = 1 << 1;
const CONTROL: u32 = 1 << 2;
const ALT: u32 = 1 << 3;
const COMMAND: u32 = 1 << 7;
const IS_REPEAT: u32 = 1 << 13;
const MODIFIERS: u32 = SHIFT | CONTROL | ALT | COMMAND;

const VK_TAB: i32 = 0x09;
const VK_RETURN: i32 = 0x0D;
const VK_0: i32 = 0x30;
const VK_1: i32 = 0x31;
const VK_2: i32 = 0x32;
const VK_3: i32 = 0x33;
const VK_4: i32 = 0x34;
const VK_5: i32 = 0x35;
const VK_6: i32 = 0x36;
const VK_7: i32 = 0x37;
const VK_8: i32 = 0x38;
const VK_9: i32 = 0x39;
const VK_B: i32 = 0x42;
const VK_C: i32 = 0x43;
const VK_D: i32 = 0x44;
const VK_E: i32 = 0x45;
const VK_F: i32 = 0x46;
const VK_H: i32 = 0x48;
const VK_J: i32 = 0x4A;
const VK_K: i32 = 0x4B;
const VK_L: i32 = 0x4C;
const VK_M: i32 = 0x4D;
const VK_N: i32 = 0x4E;
const VK_P: i32 = 0x50;
const VK_Q: i32 = 0x51;
const VK_R: i32 = 0x52;
const VK_T: i32 = 0x54;
const VK_W: i32 = 0x57;
const VK_LEFT: i32 = 0x25;
const VK_RIGHT: i32 = 0x27;
const VK_PAGE_UP: i32 = 0x21;
const VK_PAGE_DOWN: i32 = 0x22;
const VK_EQUALS: i32 = 0xBB;
const VK_COMMA: i32 = 0xBC;
const VK_MINUS: i32 = 0xBD;
const VK_LEFT_BRACKET: i32 = 0xDB;
const VK_RIGHT_BRACKET: i32 = 0xDD;
const VK_F5: i32 = 0x74;

/// `(virtual key, required modifiers, GPUI token)`, in keymap order.
const HOST_SHORTCUTS: &[(i32, u32, &str)] = &[
    (VK_T, COMMAND, "cmd-t"),
    (VK_W, COMMAND, "cmd-w"),
    (VK_W, SHIFT | COMMAND, "shift-cmd-w"),
    (VK_L, COMMAND, "cmd-l"),
    (VK_K, COMMAND, "cmd-k"),
    (VK_R, COMMAND, "cmd-r"),
    (VK_F5, 0, "f5"),
    (VK_LEFT, COMMAND, "cmd-left"),
    (VK_RIGHT, COMMAND, "cmd-right"),
    (VK_TAB, CONTROL, "ctrl-tab"),
    (VK_TAB, CONTROL | SHIFT, "ctrl-shift-tab"),
    (VK_RIGHT, ALT | COMMAND, "alt-cmd-right"),
    (VK_LEFT, ALT | COMMAND, "alt-cmd-left"),
    (VK_RIGHT_BRACKET, SHIFT | COMMAND, "shift-cmd-]"),
    (VK_LEFT_BRACKET, SHIFT | COMMAND, "shift-cmd-["),
    (VK_PAGE_DOWN, SHIFT | COMMAND, "shift-cmd-pagedown"),
    (VK_PAGE_UP, SHIFT | COMMAND, "shift-cmd-pageup"),
    (VK_T, SHIFT | COMMAND, "shift-cmd-t"),
    (VK_9, SHIFT | COMMAND, "shift-cmd-9"),
    (VK_1, COMMAND, "cmd-1"),
    (VK_2, COMMAND, "cmd-2"),
    (VK_3, COMMAND, "cmd-3"),
    (VK_4, COMMAND, "cmd-4"),
    (VK_5, COMMAND, "cmd-5"),
    (VK_6, COMMAND, "cmd-6"),
    (VK_7, COMMAND, "cmd-7"),
    (VK_8, COMMAND, "cmd-8"),
    (VK_9, COMMAND, "cmd-9"),
    (VK_LEFT, ALT | SHIFT | COMMAND, "alt-cmd-shift-left"),
    (VK_RIGHT, ALT | SHIFT | COMMAND, "alt-cmd-shift-right"),
    (VK_D, COMMAND, "cmd-d"),
    (VK_D, SHIFT | COMMAND, "shift-cmd-d"),
    (VK_C, SHIFT | COMMAND, "shift-cmd-c"),
    (VK_M, CONTROL, "ctrl-m"),
    (VK_N, ALT | SHIFT | COMMAND, "alt-cmd-shift-n"),
    (VK_F5, COMMAND, "cmd-f5"),
    (VK_RETURN, COMMAND, "cmd-enter"),
    (VK_1, ALT | SHIFT | COMMAND, "shift-alt-cmd-1"),
    (VK_2, ALT | SHIFT | COMMAND, "shift-alt-cmd-2"),
    (VK_3, ALT | SHIFT | COMMAND, "shift-alt-cmd-3"),
    (VK_4, ALT | SHIFT | COMMAND, "shift-alt-cmd-4"),
    (VK_5, ALT | SHIFT | COMMAND, "shift-alt-cmd-5"),
    (VK_6, ALT | SHIFT | COMMAND, "shift-alt-cmd-6"),
    (VK_7, ALT | SHIFT | COMMAND, "shift-alt-cmd-7"),
    (VK_8, ALT | SHIFT | COMMAND, "shift-alt-cmd-8"),
    (VK_9, ALT | SHIFT | COMMAND, "shift-alt-cmd-9"),
    (VK_B, SHIFT | COMMAND, "shift-cmd-b"),
    (VK_H, SHIFT | COMMAND, "shift-cmd-h"),
    (VK_F, COMMAND, "cmd-f"),
    (VK_EQUALS, COMMAND, "cmd-="),
    (VK_EQUALS, SHIFT | COMMAND, "shift-cmd-="),
    (VK_MINUS, COMMAND, "cmd--"),
    (VK_0, COMMAND, "cmd-0"),
    (VK_P, SHIFT | COMMAND, "shift-cmd-p"),
    (VK_E, COMMAND, "cmd-e"),
    (VK_COMMA, COMMAND, "cmd-,"),
    (VK_Q, COMMAND, "cmd-q"),
    (VK_F, SHIFT | COMMAND, "shift-cmd-f"),
    (VK_F, CONTROL | COMMAND, "ctrl-cmd-f"),
    (VK_R, SHIFT | COMMAND, "shift-cmd-r"),
    (VK_J, SHIFT | COMMAND, "shift-cmd-j"),
    (VK_N, COMMAND, "cmd-n"),
    (VK_E, SHIFT | COMMAND, "shift-cmd-e"),
    (VK_RIGHT_BRACKET, COMMAND, "cmd-]"),
    (VK_LEFT_BRACKET, COMMAND, "cmd-["),
];

/// Maps an AppKit key event (NSEvent) to a host token.
///
/// `key` is `charactersIgnoringModifiers`; `key_code` covers the non-character
/// keys (arrows, tab, page keys). Only Command combinations are considered:
/// without Command there is no native menu accelerator to race with.
pub fn keystroke_from_ns(
    key: &str,
    key_code: u16,
    shift: bool,
    control: bool,
    alt: bool,
    command: bool,
) -> Option<&'static str> {
    if !command {
        return None;
    }
    let vk = match key_code {
        0x30 => VK_TAB,
        0x7B => VK_LEFT,
        0x7C => VK_RIGHT,
        0x74 => VK_PAGE_UP,
        0x79 => VK_PAGE_DOWN,
        0x60 => VK_F5,
        _ => vk_from_char(key)?,
    };
    let mut modifiers = COMMAND;
    if shift {
        modifiers |= SHIFT;
    }
    if control {
        modifiers |= CONTROL;
    }
    if alt {
        modifiers |= ALT;
    }
    keystroke(vk, modifiers)
}

fn vk_from_char(key: &str) -> Option<i32> {
    let ch = key.chars().next()?;
    match ch {
        'a'..='z' | 'A'..='Z' => Some(ch.to_ascii_uppercase() as i32),
        '0'..='9' => Some(ch as i32),
        '[' => Some(VK_LEFT_BRACKET),
        ']' => Some(VK_RIGHT_BRACKET),
        '=' => Some(VK_EQUALS),
        '-' => Some(VK_MINUS),
        ',' => Some(VK_COMMA),
        _ => None,
    }
}

/// Returns the GPUI token for a host shortcut, or `None` when the page should
/// keep the key. Auto-repeat is ignored so held keys do not fire commands.
pub fn keystroke(windows_key_code: i32, modifiers: u32) -> Option<&'static str> {
    if modifiers & IS_REPEAT != 0 {
        return None;
    }
    let modifiers = modifiers & MODIFIERS;
    HOST_SHORTCUTS
        .iter()
        .find(|(key, mods, _)| *key == windows_key_code && *mods == modifiers)
        .map(|(_, _, token)| *token)
}

/// Every token the CEF backend can forward, for tests and documentation.
pub fn all() -> impl Iterator<Item = &'static str> {
    HOST_SHORTCUTS.iter().map(|(_, _, token)| *token)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn maps_modifier_combinations() {
        assert_eq!(keystroke(VK_T, COMMAND), Some("cmd-t"));
        assert_eq!(keystroke(VK_T, COMMAND | SHIFT), Some("shift-cmd-t"));
        assert_eq!(
            keystroke(VK_LEFT_BRACKET, COMMAND | SHIFT),
            Some("shift-cmd-[")
        );
        assert_eq!(keystroke(VK_TAB, CONTROL | SHIFT), Some("ctrl-shift-tab"));
        assert_eq!(keystroke(VK_F5, 0), Some("f5"));
        assert_eq!(keystroke(VK_MINUS, COMMAND), Some("cmd--"));
    }

    #[test]
    fn maps_appkit_keys() {
        assert_eq!(
            keystroke_from_ns("t", 0x11, false, false, false, true),
            Some("cmd-t")
        );
        assert_eq!(
            keystroke_from_ns("w", 0x0d, false, false, false, true),
            Some("cmd-w")
        );
        assert_eq!(
            keystroke_from_ns("q", 0x0c, false, false, false, true),
            Some("cmd-q")
        );
        assert_eq!(
            keystroke_from_ns("]", 0x1e, true, false, false, true),
            Some("shift-cmd-]")
        );
        assert_eq!(
            keystroke_from_ns("", 0x30, false, true, false, false),
            None,
            "ctrl-tab has no Command accelerator"
        );
    }

    #[test]
    fn ignores_page_keys_and_repeats() {
        // Clipboard/undo stay with Chromium.
        assert_eq!(keystroke(0x43, COMMAND), None);
        assert_eq!(keystroke(0x56, COMMAND), None);
        assert_eq!(keystroke(0x5A, COMMAND), None);
        // Plain typing and non-host modifiers are not consumed.
        assert_eq!(keystroke(VK_T, 0), None);
        assert_eq!(keystroke(VK_T, CONTROL), None);
        // Caps lock / numeric pad bits do not change a host shortcut.
        assert_eq!(keystroke(VK_T, COMMAND | 1), Some("cmd-t"));
        // Held keys do not repeat commands.
        assert_eq!(keystroke(VK_T, COMMAND | IS_REPEAT), None);
    }

    #[test]
    fn tokens_are_unique_and_well_formed() {
        let tokens: BTreeSet<_> = all().collect();
        assert_eq!(tokens.len(), HOST_SHORTCUTS.len());
        assert!(tokens.iter().all(|token| !token.is_empty()));
    }
}
