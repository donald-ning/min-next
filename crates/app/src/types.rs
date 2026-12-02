//! Shared constants, engine commands, tab/task state and formatting helpers.

use browser_engine::TabId;
use gpui_kit::prelude::*;
use gpui_kit::{BoxShadow, Context, Render, Window, div, hsla, px, rgb};

/// Min's navbar is 36 px tall on macOS (36 + control-space-top elsewhere).
pub(crate) const TITLEBAR_HEIGHT: f32 = 36.;
/// Web content starts right below the single title bar row.
pub(crate) const CHROME_HEIGHT: f32 = TITLEBAR_HEIGHT;

#[cfg(target_os = "macos")]
pub(crate) const TITLEBAR_LEFT_INSET: f32 = 75.;
#[cfg(not(target_os = "macos"))]
pub(crate) const TITLEBAR_LEFT_INSET: f32 = 5.;

/// Entries listed by the `!history` / `!bookmarks` views. Min lazily renders up
/// to 1000; this panel scrolls past 420 px but still caps the row count.
pub(crate) const PLACE_VIEW_LIMIT: usize = 200;

pub(crate) const ENGINE_NAME: &str = if cfg!(all(feature = "cef", target_os = "macos")) {
    "CEF"
} else {
    "mock"
};

// Min's light/dark palettes live in `theme.rs`; re-exported here so feature
// modules that already glob-import `types::*` can read them.
pub(crate) use crate::commands::*;
#[cfg(all(feature = "cef", target_os = "macos"))]
pub(crate) use crate::page_capture::{CaptureRect, PageCapture, page_capture_regions};
pub(crate) use crate::tab_label::tab_display_label;
pub(crate) use crate::theme::*;

#[derive(Clone)]
pub(crate) struct DraggedTab {
    pub(crate) task: TaskId,
    pub(crate) from: usize,
    pub(crate) title: String,
}

pub(crate) struct DragGhost {
    pub(crate) title: String,
    /// Measured width of the source element (the tab box). `None` lets the
    /// title size the ghost.
    pub(crate) width: Option<f32>,
}

impl Render for DragGhost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        // Min's `.tab-item.gu-mirror` (css/tabBar.css) is the source tab's box:
        // 32 px tall, 3 px radius, 0 0 7 px shadow, icon area hidden, title kept
        // on one clipped line.
        let mut ghost = div()
            .h(px(32.))
            .px(px(12.))
            .rounded(px(3.))
            .flex()
            .items_center()
            .bg(rgb(if crate::theme::is_dark() {
                0x545b64
            } else {
                0xffffff
            }))
            .shadow(vec![
                BoxShadow::new(px(0.), px(0.), hsla(0., 0., 0., 0.25)).blur_radius(px(7.)),
            ])
            .text_size(px(15.))
            .text_color(rgb(text()));
        let mut title = div()
            .overflow_hidden()
            .whitespace_nowrap()
            .child(self.title.clone());
        if let Some(width) = self.width {
            ghost = ghost.w(px(width));
            title = title.flex_1().min_w(px(0.));
        }
        ghost.child(title)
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
    /// The renderer died; the page shows a reload surface until navigation.
    pub(crate) crashed: bool,
    /// The last main-frame load failed; the page shows an error surface with a
    /// reload action until the next navigation clears it.
    pub(crate) load_error: Option<String>,
    /// Min's per-tab `lastActivity` (Unix seconds): creation, selection.
    pub(crate) last_activity: i64,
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
            crashed: false,
            load_error: None,
            last_activity: now_epoch(),
        }
    }

    /// A main-frame navigation failure. Aborted navigations are filtered by the
    /// backend before they reach the host.
    pub(crate) fn note_load_failed(&mut self, message: String) {
        self.is_loading = false;
        self.crashed = false;
        self.load_error = Some(message);
    }

    /// A navigation started (address bar, link, reload): drop any previous
    /// failure so its error surface cannot outlive the retry.
    pub(crate) fn begin_navigation(&mut self) {
        self.is_loading = true;
        self.crashed = false;
        self.load_error = None;
    }

    /// The main frame finished loading. A failure recorded earlier in the same
    /// navigation stays visible: CEF reports `OnLoadError` before `OnLoadEnd`
    /// for post-commit failures. Only the next navigation clears it.
    pub(crate) fn finish_navigation(&mut self) {
        self.is_loading = false;
        self.crashed = false;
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

/// Percentage shown by the zoom hint.
pub(crate) fn zoom_percent(factor: f64) -> i32 {
    (factor * 100.0).round() as i32
}

/// Min's zoom hint stays visible for 900 ms after the last zoom step.
pub(crate) const ZOOM_HINT_MS: u64 = 900;

/// How long a transient status line (import/export, clear history, …)
/// stays visible.
pub(crate) const UI_STATUS_MS: u64 = 4000;

/// Min animates a closing tab for 150 ms. GPUI has no element-level
/// translate here, so this build fades the tab out over the same window.
pub(crate) const TAB_CLOSE_MS: u64 = 150;

/// A tab playing its close animation before it is removed.
pub(crate) struct ClosingTab {
    pub(crate) id: TabId,
}

impl ClosingTab {
    pub(crate) fn new(id: TabId) -> Self {
        Self { id }
    }
}

/// The hint stays visible for `ZOOM_HINT_MS` after the last zoom step.
pub(crate) fn zoom_hint_active(shown: std::time::Instant, now: std::time::Instant) -> bool {
    now.saturating_duration_since(shown) < std::time::Duration::from_millis(ZOOM_HINT_MS)
}

/// Converts a linear zoom factor to Chromium's logarithmic zoom level.
pub(crate) fn zoom_level(factor: f64) -> f64 {
    factor.max(0.01).ln() / 1.2_f64.ln()
}

pub(crate) type TaskId = u64;

/// Cached `!history` / `!bookmarks` rows; a data revision and the UTC day
/// invalidate it so mutations and midnight headings are never stale.
pub(crate) struct PlaceCache {
    pub(crate) view: crate::suggestions::PlaceView,
    pub(crate) filter: String,
    pub(crate) day: i64,
    pub(crate) revision: u64,
    pub(crate) rows: Vec<crate::suggestions::PlaceRow>,
}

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
    /// Until when a just-received tab keeps this task highlighted (600 ms).
    pub(crate) drop_hint: Option<std::time::Instant>,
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
            drop_hint: None,
        }
    }
}

pub(crate) fn now_epoch() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or_default()
}

/// Civil date `(year, month, day)` for a Unix timestamp (Howard Hinnant).
fn epoch_date(epoch: i64) -> (i64, i64, i64) {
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
    (if m <= 2 { y + 1 } else { y }, m, d)
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// `October 3, 2023`: Min's task date (`Intl.DateTimeFormat` long month).
pub(crate) fn format_epoch_long(epoch: i64) -> String {
    if epoch <= 0 {
        return String::new();
    }
    let (y, m, d) = epoch_date(epoch);
    format!("{} {d}, {y}", MONTHS[(m - 1) as usize])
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
    fn zoom_hint_percent_and_timeout() {
        assert_eq!(zoom_percent(1.0), 100);
        assert_eq!(zoom_percent(1.2), 120);
        assert_eq!(zoom_percent(0.5), 50);
        let now = std::time::Instant::now();
        assert!(zoom_hint_active(
            now - std::time::Duration::from_millis(500),
            now
        ));
        assert!(!zoom_hint_active(
            now - std::time::Duration::from_millis(1000),
            now
        ));
    }

    #[test]
    fn zoom_steps_clamp_and_round() {
        assert!((zoom_step(1.0, ZOOM_STEP) - 1.2).abs() < 1e-9);
        assert!((zoom_step(1.2, -ZOOM_STEP) - 1.0).abs() < 1e-9);
        assert_eq!(zoom_step(2.9, ZOOM_STEP), 3.0);
        assert_eq!(zoom_step(0.6, -ZOOM_STEP), 0.5);
        assert_eq!(zoom_step(3.0, ZOOM_STEP), 3.0);
    }

    #[test]
    fn load_failure_shows_until_the_next_navigation() {
        let mut tab = TabInfo::new(7, "https://example.com/");
        tab.begin_navigation();
        assert!(tab.is_loading);

        tab.note_load_failed("ERR_NAME_NOT_RESOLVED: host not found".into());
        assert!(!tab.is_loading);
        assert!(!tab.crashed);
        assert_eq!(
            tab.load_error.as_deref(),
            Some("ERR_NAME_NOT_RESOLVED: host not found")
        );

        // The error surface must not survive a retry…
        tab.begin_navigation();
        assert!(tab.load_error.is_none());
        assert!(tab.is_loading);

        // A finished load must not hide a failure from the same navigation
        // (CEF can report it after commit); the next navigation clears it.
        tab.note_load_failed("again".into());
        tab.finish_navigation();
        assert_eq!(tab.load_error.as_deref(), Some("again"));
        tab.begin_navigation();
        assert!(tab.load_error.is_none());
        assert!(tab.is_loading);
    }

    #[test]
    fn zoom_levels_match_chromium_steps() {
        assert!(zoom_level(1.0).abs() < 1e-9);
        assert!((zoom_level(1.2) - 1.0).abs() < 1e-9);
        assert!((zoom_level(1.44) - 2.0).abs() < 1e-9);
        assert!((zoom_level(1.0 / 1.2) + 1.0).abs() < 1e-9);
    }
}
