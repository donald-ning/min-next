//! Shared constants, engine commands, tab/task state and formatting helpers.

use browser_engine::TabId;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Render, Window, div, px, rgb};

/// Min's navbar is 36 px tall on macOS (36 + control-space-top elsewhere).
pub(crate) const TITLEBAR_HEIGHT: f32 = 36.;
/// Web content starts right below the single title bar row.
pub(crate) const CHROME_HEIGHT: f32 = TITLEBAR_HEIGHT;

#[cfg(target_os = "macos")]
pub(crate) const TITLEBAR_LEFT_INSET: f32 = 75.;
#[cfg(not(target_os = "macos"))]
pub(crate) const TITLEBAR_LEFT_INSET: f32 = 5.;

/// Entries listed by the `!history` / `!bookmarks` views. Min lazily renders up
/// to 1000; this panel has no scrolling yet, so it shows the newest few.
pub(crate) const PLACE_VIEW_LIMIT: usize = 10;

pub(crate) const ENGINE_NAME: &str = if cfg!(all(feature = "cef", target_os = "macos")) {
    "CEF"
} else {
    "mock"
};

// Min's light theme: white navbar/web area, black text, subtle black overlays.
// Active tab = rgba(0,0,0,0.06) over white; hover = 0.03; separator = 0.075.
pub(crate) const PAGE_BG: u32 = 0xffffff;
pub(crate) const CHROME_BG: u32 = 0xffffff;
pub(crate) const TAB_ACTIVE_BG: u32 = 0xf0f0f0;
pub(crate) const TAB_HOVER_BG: u32 = 0xf8f8f8;
pub(crate) const HOVER_BG: u32 = 0xf0f0f0;
pub(crate) const BORDER: u32 = 0xececec;
pub(crate) const TEXT: u32 = 0x000000;
pub(crate) const TEXT_DIM: u32 = 0x6f6f74;

/// UI -> engine commands. Tabs live in the UI; the engine only hosts the active tab.
pub(crate) enum Command {
    Activate {
        tab: TabId,
    },
    Navigate {
        tab: TabId,
        url: String,
    },
    Back {
        tab: TabId,
    },
    Forward {
        tab: TabId,
    },
    Reload {
        tab: TabId,
    },
    Stop {
        tab: TabId,
    },
    Find {
        tab: TabId,
        query: String,
        forward: bool,
        find_next: bool,
    },
    StopFind {
        tab: TabId,
        keep_selection: bool,
    },
    Zoom {
        tab: TabId,
        level: f64,
    },
    SetPageFocus {
        tab: TabId,
        focused: bool,
    },
    ExecuteScript {
        tab: TabId,
        code: String,
    },
    Close {
        tab: TabId,
    },
}

#[derive(Clone)]
pub(crate) struct DraggedTab {
    pub(crate) task: TaskId,
    pub(crate) from: usize,
    pub(crate) title: String,
}

pub(crate) struct DragGhost {
    pub(crate) title: String,
}

impl Render for DragGhost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(10.))
            .py(px(4.))
            .rounded(px(6.))
            .bg(rgb(TAB_ACTIVE_BG))
            .border_1()
            .border_color(rgb(BORDER))
            .text_size(px(12.))
            .text_color(rgb(TEXT))
            .child(self.title.clone())
    }
}

pub(crate) struct TabInfo {
    pub(crate) id: TabId,
    pub(crate) title: String,
    pub(crate) url: String,
    pub(crate) is_loading: bool,
    pub(crate) can_go_back: bool,
    pub(crate) can_go_forward: bool,
    pub(crate) private: bool,
    /// Min's per-tab `zoomFactor`: 1.0 = 100%, 0.5–3.0 in 0.2 steps.
    pub(crate) zoom: f64,
}

impl TabInfo {
    pub(crate) fn new(id: TabId, url: &str) -> Self {
        Self {
            id,
            title: if url.is_empty() {
                "New Tab".into()
            } else {
                url.into()
            },
            url: url.into(),
            is_loading: false,
            can_go_back: false,
            can_go_forward: false,
            private: false,
            zoom: 1.0,
        }
    }
}

/// Zoom range and step from Min's `webviewGestures.js` (0.5–3.0, ±0.2).
pub(crate) const ZOOM_MIN: f64 = 0.5;
pub(crate) const ZOOM_MAX: f64 = 3.0;
pub(crate) const ZOOM_STEP: f64 = 0.2;

/// Applies one Min zoom step and clamps to the supported range.
pub(crate) fn zoom_step(current: f64, delta: f64) -> f64 {
    let next = (current + delta).clamp(ZOOM_MIN, ZOOM_MAX);
    (next * 100.0).round() / 100.0
}

/// Converts a linear zoom factor to Chromium's logarithmic zoom level.
pub(crate) fn zoom_level(factor: f64) -> f64 {
    factor.max(0.01).ln() / 1.2_f64.ln()
}

pub(crate) type TaskId = u64;

/// Min's Task: a named group of tabs with its own selection (`js/tabState/task.js`).
pub(crate) struct Task {
    pub(crate) id: TaskId,
    pub(crate) name: String,
    pub(crate) tabs: Vec<TabInfo>,
    pub(crate) active: usize,
    pub(crate) collapsed: bool,
    pub(crate) created_at: i64,
    /// Per-task restore stack (Min keeps this on the task).
    pub(crate) closed: Vec<(String, String)>,
}

impl Task {
    pub(crate) fn new(id: TaskId, name: String, tab: TabInfo) -> Self {
        Self {
            id,
            name,
            tabs: vec![tab],
            active: 0,
            collapsed: false,
            created_at: now_epoch(),
            closed: Vec::new(),
        }
    }
}

pub(crate) fn now_epoch() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or_default()
}

/// Formats a Unix timestamp as `YYYY-MM-DD` (civil-from-days, no dependencies).
pub(crate) fn format_epoch(epoch: i64) -> String {
    if epoch <= 0 {
        return String::new();
    }
    let days = epoch.div_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

/// Open `!bookmarks` editor: tags are edited here and saved on ✓.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BookmarkEdit {
    pub url: String,
    pub title: String,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// Min's default: tabs fill the title bar.
    Tabs,
    /// The address bar replaces the tab strip.
    Search,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_steps_clamp_and_round() {
        assert!((zoom_step(1.0, ZOOM_STEP) - 1.2).abs() < 1e-9);
        assert!((zoom_step(1.2, -ZOOM_STEP) - 1.0).abs() < 1e-9);
        assert_eq!(zoom_step(2.9, ZOOM_STEP), 3.0);
        assert_eq!(zoom_step(0.6, -ZOOM_STEP), 0.5);
        assert_eq!(zoom_step(3.0, ZOOM_STEP), 3.0);
    }

    #[test]
    fn zoom_levels_match_chromium_steps() {
        assert!(zoom_level(1.0).abs() < 1e-9);
        assert!((zoom_level(1.2) - 1.0).abs() < 1e-9);
        assert!((zoom_level(1.44) - 2.0).abs() < 1e-9);
        assert!((zoom_level(1.0 / 1.2) + 1.0).abs() < 1e-9);
    }
}
