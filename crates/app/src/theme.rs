//! App color tokens for the light and dark appearances.
//!
//! The window follows the macOS appearance. Colors are read while building
//! elements, so an appearance change only has to update the flag and repaint;
//! `gpui-component` widgets are switched through their own theme.

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{App, Window, WindowAppearance};
use std::sync::atomic::{AtomicBool, Ordering};
use tracing::info;

static DARK: AtomicBool = AtomicBool::new(false);

pub(crate) fn is_dark() -> bool {
    DARK.load(Ordering::Relaxed)
}

pub(crate) fn set_dark(dark: bool) {
    DARK.store(dark, Ordering::Relaxed);
}

/// Applies the window's appearance to the app palette and to GPUI components.
pub(crate) fn apply(window: &mut Window, cx: &mut App) {
    let system_dark = matches!(
        window.appearance(),
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    );
    let mut dark = system_dark;
    let mut forced = false;
    if let Ok(value) = std::env::var("MIN_NEXT_APPEARANCE") {
        match value.as_str() {
            "dark" => {
                dark = true;
                forced = true;
            }
            "light" => {
                dark = false;
                forced = true;
            }
            _ => {}
        }
    }
    set_dark(dark);
    let mode = if dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    Theme::change(mode, Some(window), cx);
    #[cfg(all(feature = "cef", target_os = "macos"))]
    crate::appkit::set_page_backdrop(window);
    info!(
        "theme: {} (system {}, forced {})",
        if dark { "dark" } else { "light" },
        if system_dark { "dark" } else { "light" },
        forced
    );
}

fn pick(light: u32, dark: u32) -> u32 {
    if is_dark() { dark } else { light }
}

pub(crate) fn page_bg() -> u32 {
    pick(0xffffff, 0x1e1e20)
}

pub(crate) fn chrome_bg() -> u32 {
    pick(0xffffff, 0x252527)
}

pub(crate) fn tab_active_bg() -> u32 {
    pick(0xf0f0f0, 0x37373a)
}

pub(crate) fn tab_hover_bg() -> u32 {
    pick(0xf8f8f8, 0x2e2e31)
}

pub(crate) fn hover_bg() -> u32 {
    pick(0xf0f0f0, 0x303033)
}

pub(crate) fn border() -> u32 {
    pick(0xececec, 0x3a3a3d)
}

pub(crate) fn text() -> u32 {
    pick(0x000000, 0xf2f2f2)
}

pub(crate) fn text_dim() -> u32 {
    pick(0x6f6f74, 0xa3a3a9)
}

pub(crate) fn muted() -> u32 {
    pick(0x8f8f94, 0xa3a3a9)
}

pub(crate) fn faint() -> u32 {
    pick(0xaeaeb3, 0x77777d)
}

pub(crate) fn tile_bg() -> u32 {
    pick(0xf7f7f7, 0x2a2a2d)
}

pub(crate) fn subtle_bg() -> u32 {
    pick(0xf2f2f2, 0x2c2c2f)
}

pub(crate) fn subtle_hover() -> u32 {
    pick(0xe9e9e9, 0x37373a)
}

pub(crate) fn row_hover() -> u32 {
    pick(0xdedede, 0x3c3c40)
}

pub(crate) fn disabled_text() -> u32 {
    pick(0xc7c9cc, 0x6a6a70)
}

pub(crate) fn selection_bg() -> u32 {
    pick(0xdfe3e8, 0x31414f)
}

pub(crate) fn track_bg() -> u32 {
    pick(0xe4e4e2, 0x3c3c40)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_palette_is_used_when_set() {
        set_dark(false);
        assert_eq!(page_bg(), 0xffffff);
        set_dark(true);
        assert_eq!(page_bg(), 0x1e1e20);
        assert_eq!(text(), 0xf2f2f2);
        assert_ne!(border(), 0xececec);
        set_dark(false);
        assert_eq!(page_bg(), 0xffffff);
    }
}
