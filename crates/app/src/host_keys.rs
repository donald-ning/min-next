//! Dispatches host shortcuts forwarded by the CEF keyboard handler.
//!
//! The page owns AppKit first responder, so GPUI's own key handling never sees
//! these keys; the backend consumes Cmd/Ctrl combinations from its whitelist
//! and sends the GPUI token here, where it goes through the normal keymap.

use gpui_kit::{App, Keystroke, Window};

pub(crate) fn dispatch(window: &mut Window, cx: &mut App, token: &str) -> bool {
    let os = cx.platform_info().os;
    match Keystroke::parse_with_os(token, os) {
        Ok(keystroke) => {
            let dispatched = window.dispatch_keystroke(keystroke, cx);
            tracing::debug!("host shortcut {token}: dispatched {dispatched}");
            dispatched
        }
        Err(error) => {
            tracing::debug!("host shortcut {token}: {error}");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::OperatingSystem;

    #[test]
    fn every_forwarded_token_parses() {
        for token in browser_engine::shortcut::all() {
            assert!(
                Keystroke::parse_with_os(token, OperatingSystem::Mac).is_ok(),
                "{token} is not a valid keystroke"
            );
        }
    }
}
