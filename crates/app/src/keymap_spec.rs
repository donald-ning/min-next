//! Min default keymap parity (`js/util/keyMap.js`, revision `ef39979`).
//!
//! `KEYMAP` is the single source for `cx.bind_keys` and the audit tests. Min
//! spells modifiers as `mod` / `option`; GPUI uses `cmd` / `alt`.

use crate::*;

macro_rules! keymap {
    ($($key:literal => $action:path),* $(,)?) => {
        /// Every binding as `(keystroke, action name)`. The palette reads the
        /// same table, so a shortcut is spelled in exactly one place.
        pub(crate) const KEYMAP: &[(&str, &str)] =
            &[$(($key, stringify!($action))),*];

        pub(crate) fn bindings() -> Vec<gpui_kit::KeyBinding> {
            vec![$(gpui_kit::KeyBinding::new($key, $action, None)),*]
        }
    };
}

keymap! {
    "cmd-t" => NewTab,
    "cmd-w" => CloseTab,
    "cmd-l" => FocusLocation,
    "cmd-k" => FocusLocation,
    "cmd-r" => ReloadPage,
    "f5" => ReloadPage,
    "escape" => StopOrDismiss,
    "cmd-left" => GoBack,
    "cmd-right" => GoForward,
    "ctrl-tab" => NextTab,
    "alt-cmd-right" => NextTab,
    "shift-cmd-]" => NextTab,
    "shift-cmd-pagedown" => NextTab,
    "ctrl-shift-tab" => PrevTab,
    "alt-cmd-left" => PrevTab,
    "shift-cmd-[" => PrevTab,
    "shift-cmd-pageup" => PrevTab,
    "shift-cmd-t" => RestoreTab,
    "shift-cmd-9" => SelectFirstTab,
    "cmd-9" => SelectLastTab,
    "cmd-1" => SelectTab1,
    "cmd-2" => SelectTab2,
    "cmd-3" => SelectTab3,
    "cmd-4" => SelectTab4,
    "cmd-5" => SelectTab5,
    "cmd-6" => SelectTab6,
    "cmd-7" => SelectTab7,
    "cmd-8" => SelectTab8,
    "alt-cmd-shift-left" => MoveTabLeft,
    "alt-cmd-shift-right" => MoveTabRight,
    "cmd-d" => ToggleBookmark,
    "shift-cmd-b" => ShowBookmarks,
    "shift-cmd-h" => ShowHistory,
    "cmd-f" => FindInPage,
    "cmd-=" => ZoomIn,
    "shift-cmd-=" => ZoomIn,
    "cmd--" => ZoomOut,
    "cmd-0" => ZoomReset,
    "shift-cmd-p" => NewPrivateTab,
    "cmd-e" => OpenPalette,
    "cmd-," => OpenSettings,
    "cmd-q" => QuitApp,
    "shift-cmd-w" => CloseWindow,
    "shift-cmd-d" => DuplicateTab,
    "alt-cmd-shift-n" => CloseAllTabs,
    "shift-cmd-c" => CopyPageUrl,
    "ctrl-m" => ShowMenu,
    "cmd-f5" => ReloadIgnoringCache,
    "cmd-enter" => CmdEnter,
    "shift-alt-cmd-1" => SelectTask1,
    "shift-alt-cmd-2" => SelectTask2,
    "shift-alt-cmd-3" => SelectTask3,
    "shift-alt-cmd-4" => SelectTask4,
    "shift-alt-cmd-5" => SelectTask5,
    "shift-alt-cmd-6" => SelectTask6,
    "shift-alt-cmd-7" => SelectTask7,
    "shift-alt-cmd-8" => SelectTask8,
    "shift-alt-cmd-9" => SelectTask9,
    "shift-cmd-f" => ToggleFocusMode,
    "ctrl-cmd-f" => ToggleFullscreen,
    "shift-cmd-r" => ToggleReaderView,
    "shift-cmd-j" => ToggleDownloads,
    "up" => PaletteUp,
    "down" => PaletteDown,
    "cmd-n" => NewTask,
    "shift-cmd-e" => ToggleTasks,
    "cmd-]" => NextTask,
    "cmd-[" => PrevTask,
}

/// First shortcut bound to `action`, formatted for the palette (⌘T, ⇧⌘P).
/// Empty when the action has no binding.
pub(crate) fn shortcut_for(action: &str) -> String {
    KEYMAP
        .iter()
        .find(|(_, name)| *name == action)
        .map(|(keystroke, _)| format_keystroke(keystroke))
        .unwrap_or_default()
}

/// Renders a GPUI keystroke (`shift-cmd-p`) the way Min shows it (⇧⌘P).
pub(crate) fn format_keystroke(keystroke: &str) -> String {
    const PREFIXES: [(&str, usize); 4] = [("ctrl-", 0), ("alt-", 1), ("shift-", 2), ("cmd-", 3)];
    let mut rest = keystroke;
    let mut modifiers = [false; 4];
    while let Some((index, tail)) = PREFIXES
        .iter()
        .find_map(|(prefix, index)| rest.strip_prefix(prefix).map(|tail| (*index, tail)))
    {
        modifiers[index] = true;
        rest = tail;
    }
    let mut label = String::new();
    for (symbol, pressed) in [
        ("⌃", modifiers[0]),
        ("⌥", modifiers[1]),
        ("⇧", modifiers[2]),
        ("⌘", modifiers[3]),
    ] {
        if pressed {
            label.push_str(symbol);
        }
    }
    label.push_str(&format_key(rest));
    label
}

fn format_key(key: &str) -> String {
    match key {
        "tab" => "⇥".into(),
        "left" => "←".into(),
        "right" => "→".into(),
        "up" => "↑".into(),
        "down" => "↓".into(),
        "pageup" => "⇞".into(),
        "pagedown" => "⇟".into(),
        "enter" => "⏎".into(),
        "escape" => "Esc".into(),
        "space" => "Space".into(),
        other => other.to_uppercase(),
    }
}

/// Min `keyMap.js` defaults, checked by the audit tests.
#[cfg(test)]
const MIN_DEFAULT: &[(&str, &[&str])] = &[
    ("quitMin", &["mod+q"]),
    ("addTab", &["mod+t"]),
    ("addPrivateTab", &["shift+mod+p"]),
    ("duplicateTab", &["shift+mod+d"]),
    ("addTask", &["mod+n"]),
    ("addWindow", &["shift+mod+n"]),
    ("toggleTasks", &["shift+mod+e"]),
    ("goBack", &["mod+left"]),
    ("goForward", &["mod+right"]),
    ("enterEditMode", &["mod+l", "mod+k"]),
    ("runShortcut", &["mod+e"]),
    ("completeSearchbar", &["mod+enter"]),
    ("copyPageURL", &["shift+mod+c"]),
    ("closeTab", &["mod+w"]),
    ("restoreTab", &["shift+mod+t"]),
    ("gotoFirstTab", &["shift+mod+9"]),
    ("gotoLastTab", &["mod+9"]),
    ("addToFavorites", &["mod+d"]),
    ("showBookmarks", &["shift+mod+b"]),
    ("toggleReaderView", &["shift+mod+r"]),
    (
        "switchToNextTab",
        &[
            "option+mod+right",
            "ctrl+tab",
            "shift+mod+pagedown",
            "shift+mod+]",
        ],
    ),
    (
        "switchToPreviousTab",
        &[
            "option+mod+left",
            "shift+ctrl+tab",
            "shift+mod+pageup",
            "shift+mod+[",
        ],
    ),
    ("moveTabLeft", &["option+mod+shift+left"]),
    ("moveTabRight", &["option+mod+shift+right"]),
    ("switchToNextTask", &["mod+]"]),
    ("switchToPreviousTask", &["mod+["]),
    ("closeAllTabs", &["option+mod+shift+n"]),
    ("closeWindow", &["shift+mod+w"]),
    ("reload", &["mod+r", "f5"]),
    ("reloadIgnoringCache", &["mod+f5"]),
    ("showMenu", &["ctrl+m"]),
    ("followLink", &["mod+enter"]),
    ("fillPassword", &["mod+\\"]),
    ("toggleTabAudio", &["shift+mod+m"]),
    ("showHistory", &["shift+mod+h"]),
];

/// Shortcuts registered by `defaultKeybindings.js` outside `keyMap.js`.
#[cfg(test)]
const MIN_DYNAMIC: &[(&str, &[&str])] = &[
    ("stop", &["esc"]),
    ("selectTab1", &["mod+1"]),
    ("selectTab2", &["mod+2"]),
    ("selectTab3", &["mod+3"]),
    ("selectTab4", &["mod+4"]),
    ("selectTab5", &["mod+5"]),
    ("selectTab6", &["mod+6"]),
    ("selectTab7", &["mod+7"]),
    ("selectTab8", &["mod+8"]),
    ("selectTask1", &["shift+option+mod+1"]),
    ("selectTask2", &["shift+option+mod+2"]),
    ("selectTask3", &["shift+option+mod+3"]),
    ("selectTask4", &["shift+option+mod+4"]),
    ("selectTask5", &["shift+option+mod+5"]),
    ("selectTask6", &["shift+option+mod+6"]),
    ("selectTask7", &["shift+option+mod+7"]),
    ("selectTask8", &["shift+option+mod+8"]),
    ("selectTask9", &["shift+option+mod+9"]),
];

/// Min keys intentionally not bound, with a concrete reason.
#[cfg(test)]
const UNSUPPORTED: &[(&str, &str)] = &[
    ("shift+mod+n", "addWindow: Min Next is single-window"),
    ("mod+\\", "fillPassword: no credential picker UI"),
    ("shift+mod+m", "toggleTabAudio: no audio state/mute API"),
];

#[cfg(test)]
fn normalized(key: &str) -> (std::collections::BTreeSet<String>, String) {
    let parts: Vec<&str> = if key.contains('+') {
        key.split('+').collect()
    } else {
        key.split('-').collect()
    };
    let mut modifiers = std::collections::BTreeSet::new();
    for part in parts.iter().take(parts.len().saturating_sub(1)) {
        match *part {
            "mod" | "cmd" => {
                modifiers.insert("cmd".to_string());
            }
            "option" | "alt" => {
                modifiers.insert("alt".to_string());
            }
            "ctrl" | "control" => {
                modifiers.insert("ctrl".to_string());
            }
            "shift" => {
                modifiers.insert("shift".to_string());
            }
            _ => {}
        }
    }
    let mut name = parts.last().copied().unwrap_or_default().to_string();
    if name == "esc" {
        name = "escape".into();
    }
    (modifiers, name)
}

#[cfg(test)]
fn matches(left: &str, right: &str) -> bool {
    normalized(left) == normalized(right)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{Keystroke, OperatingSystem};

    #[test]
    fn every_min_default_key_is_bound_or_explicitly_unsupported() {
        for (action, keys) in MIN_DEFAULT.iter().chain(MIN_DYNAMIC) {
            for key in *keys {
                let bound = KEYMAP.iter().any(|(token, _)| matches(token, key));
                let unsupported = UNSUPPORTED.iter().any(|(token, _)| matches(token, key));
                assert!(
                    bound ^ unsupported,
                    "{action} ({key}) is {} (bound {bound}, unsupported {unsupported})",
                    if bound {
                        "both bound and unsupported"
                    } else {
                        "neither bound nor documented"
                    }
                );
            }
        }
    }

    #[test]
    fn every_keymap_token_parses_and_is_unique() {
        let mut seen = std::collections::BTreeSet::new();
        for (token, action) in KEYMAP {
            assert!(seen.insert(*token), "duplicate key {token} ({action})");
            assert!(
                Keystroke::parse_with_os(token, OperatingSystem::Mac).is_ok(),
                "{token} ({action}) is not a GPUI keystroke"
            );
        }
    }

    #[test]
    fn keystrokes_format_like_min() {
        assert_eq!(format_keystroke("cmd-t"), "⌘T");
        assert_eq!(format_keystroke("shift-cmd-p"), "⇧⌘P");
        assert_eq!(format_keystroke("ctrl-tab"), "⌃⇥");
        assert_eq!(format_keystroke("ctrl-shift-tab"), "⌃⇧⇥");
        assert_eq!(format_keystroke("cmd--"), "⌘-");
        assert_eq!(format_keystroke("cmd-="), "⌘=");
        assert_eq!(format_keystroke("cmd-["), "⌘[");
        assert_eq!(format_keystroke("cmd-left"), "⌘←");
        assert_eq!(format_keystroke("ctrl-cmd-f"), "⌃⌘F");
        assert_eq!(format_keystroke("f5"), "F5");
        assert_eq!(format_keystroke("shift-alt-cmd-1"), "⌥⇧⌘1");
    }

    #[test]
    fn page_focused_host_keys_reach_the_engine_whitelist() {
        for (token, action) in KEYMAP {
            if matches!(*token, "escape" | "up" | "down") {
                continue;
            }
            assert!(
                browser_engine::shortcut::all().any(|host| matches(host, token)),
                "{token} ({action}) is not forwarded while the page owns focus"
            );
        }
    }
}
