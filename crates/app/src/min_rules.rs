//! Pure Min Browser rules, extracted so they can be tested without a window.
//!
//! Sources: `js/tabState/tab.js` (`add`, `destroy`), `js/browserUI.js`
//! (`addTab`, `closeTab`, `addTask`) at revision `ef39979`.

/// Min `TabList.add`: a new tab is inserted immediately after the selected
/// tab (`splice(getSelectedIndex() + 1, 0, newTab)`).
pub(crate) fn insert_after(selected: usize, len: usize) -> usize {
    (selected + 1).min(len)
}

/// Min `closeTab`: after removing `closed`, select the tab to its left; when
/// there is none, select the tab that moved into its place (the right one).
pub(crate) fn selected_after_close(selected: usize, closed: usize, len_before: usize) -> usize {
    let remaining = len_before.saturating_sub(1);
    if remaining == 0 {
        return 0;
    }
    if closed < selected {
        selected - 1
    } else if closed == selected {
        selected.saturating_sub(1)
    } else {
        selected.min(remaining)
    }
}

/// Min `addTab`: opening a URL/private tab in the foreground destroys the
/// current empty tab first.
/// Min `startupTabOption` (default 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StartupPlan {
    /// No saved workspace.
    Fresh,
    /// 1: reopen the last selected task.
    Reopen,
    /// 2: open a new task and keep the saved tabs in the background.
    KeepOld,
    /// 3: discard the saved tabs and start a new task.
    DiscardOld,
}

pub(crate) fn startup_plan(option: u8, has_workspace: bool) -> StartupPlan {
    if !has_workspace {
        return StartupPlan::Fresh;
    }
    match option {
        1 => StartupPlan::Reopen,
        3 => StartupPlan::DiscardOld,
        _ => StartupPlan::KeepOld,
    }
}

/// Min `shift+option+mod+N`: select the Nth non-collapsed task.
pub(crate) fn task_number_index(collapsed: &[bool], number: usize) -> Option<usize> {
    if number == 0 {
        return None;
    }
    collapsed
        .iter()
        .enumerate()
        .filter(|(_, collapsed)| !**collapsed)
        .nth(number - 1)
        .map(|(index, _)| index)
}

/// Min `tabBar.js`: when the window's inner width divided by the tab count is
/// below 190 px, titles drop to 14 px.
pub(crate) fn compact_tabs(viewport_width: f32, tab_count: usize) -> bool {
    tab_count > 0 && viewport_width / (tab_count as f32) < 190.0
}

/// Min `tabActivity.js`: inactive for 330 s (5.5 min) fades a tab to 55%.
pub(crate) const TAB_FADE_AFTER_SECS: i64 = 330;

pub(crate) fn tab_faded(active: bool, last_activity: i64, now: i64) -> bool {
    !active && last_activity > 0 && now.saturating_sub(last_activity) >= TAB_FADE_AFTER_SECS
}

/// Min `showDividerBetweenTabs`: a 1 px right border on every tab but the last.
pub(crate) fn tab_shows_divider(enabled: bool, index: usize, count: usize) -> bool {
    enabled && count > 1 && index + 1 < count
}

/// Min `tabEl.title`: the full title (at most 500 chars), with a private suffix.
pub(crate) fn tab_tooltip(title: &str, private: bool) -> String {
    let mut text: String = title.chars().take(500).collect();
    if private {
        text.push_str(" (Private Tab)");
    }
    text
}

/// Min `addTaskFromMenu`: the task overlay flashes for 600 ms after ⌘N; the
/// address editor opens only after that.
pub(crate) const TASK_HINT_MS: u64 = 600;

pub(crate) fn task_hint_active(shown: std::time::Instant, now: std::time::Instant) -> bool {
    now.saturating_duration_since(shown) < std::time::Duration::from_millis(TASK_HINT_MS)
}

/// Min `tasks.getLastActivity`: the newest activity among a task's tabs.
pub(crate) fn task_last_activity(activities: &[i64]) -> i64 {
    activities.iter().copied().max().unwrap_or(0)
}

/// Min `getTaskRelativeDate`: recent tasks show no date (to save space); a task
/// must be inactive since at least five days before today's midnight to show
/// `Month D, YYYY`. `today_start` is the UTC midnight (the same simplification
/// as `suggestions::places`).
pub(crate) fn task_date_label(last_activity: i64, today_start: i64) -> Option<String> {
    if last_activity <= 0 || last_activity > today_start - 5 * 86_400 {
        return None;
    }
    Some(format_task_date(last_activity))
}

pub(crate) fn format_task_date(epoch: i64) -> String {
    crate::types::format_epoch_long(epoch)
}

/// Min `tasks.isCollapsed`: seven days without activity collapses a task.
pub(crate) fn task_stale(last_activity: i64, now: i64) -> bool {
    now - last_activity > 7 * 86_400
}

/// Min's task info container: the most recently active tab's title, clipped to
/// 40 characters with an ellipsis.
pub(crate) fn last_tab_title(titles: &[(i64, &str)]) -> String {
    let Some((_, title)) = titles.iter().max_by_key(|(activity, _)| *activity) else {
        return String::new();
    };
    if title.chars().count() > 40 {
        let clipped: String = title.chars().take(40).collect();
        format!("{clipped}...")
    } else {
        (*title).to_string()
    }
}

pub(crate) fn replaces_blank(
    current_url: &str,
    current_private: bool,
    new_url: Option<&str>,
    new_private: bool,
    open_in_background: bool,
) -> bool {
    let new_has_url = new_url.is_some_and(|url| !url.is_empty());
    !open_in_background
        && current_url.is_empty()
        && ((!current_private && new_private) || new_has_url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_tabs_insert_after_the_selected_tab() {
        assert_eq!(insert_after(0, 0), 0);
        assert_eq!(insert_after(0, 1), 1);
        assert_eq!(insert_after(1, 3), 2);
        assert_eq!(insert_after(2, 3), 3);
        assert_eq!(insert_after(5, 2), 2, "clamped to the end");
    }

    #[test]
    fn closing_selects_left_then_right() {
        assert_eq!(selected_after_close(1, 1, 3), 0);
        assert_eq!(selected_after_close(2, 2, 3), 1);
        assert_eq!(selected_after_close(0, 0, 3), 0, "first tab: next");
        assert_eq!(selected_after_close(2, 0, 3), 1, "inactive before");
        assert_eq!(selected_after_close(0, 2, 3), 0, "inactive after");
        assert_eq!(selected_after_close(0, 0, 1), 0, "last tab removed");
    }

    #[test]
    fn startup_option_selects_the_min_plan() {
        assert_eq!(startup_plan(2, false), StartupPlan::Fresh);
        assert_eq!(startup_plan(1, false), StartupPlan::Fresh);
        assert_eq!(startup_plan(1, true), StartupPlan::Reopen);
        assert_eq!(startup_plan(2, true), StartupPlan::KeepOld);
        assert_eq!(startup_plan(9, true), StartupPlan::KeepOld);
        assert_eq!(startup_plan(3, true), StartupPlan::DiscardOld);
    }

    #[test]
    fn task_numbers_skip_collapsed_tasks() {
        assert_eq!(task_number_index(&[false, false, false], 1), Some(0));
        assert_eq!(task_number_index(&[false, false, false], 3), Some(2));
        assert_eq!(task_number_index(&[false, true, false], 2), Some(2));
        assert_eq!(task_number_index(&[true, true], 1), None);
        assert_eq!(task_number_index(&[false], 2), None);
        assert_eq!(task_number_index(&[false], 0), None);
    }

    #[test]
    fn new_task_hint_lasts_600_ms() {
        let shown = std::time::Instant::now();
        assert!(task_hint_active(
            shown,
            shown + std::time::Duration::from_millis(599)
        ));
        assert!(!task_hint_active(
            shown,
            shown + std::time::Duration::from_millis(600)
        ));
    }

    #[test]
    fn task_activity_is_the_newest_tab() {
        assert_eq!(task_last_activity(&[]), 0);
        assert_eq!(task_last_activity(&[10, 30, 20]), 30);
    }

    #[test]
    fn task_dates_only_appear_after_five_days() {
        let today_start = 1_700_006_400;
        let cutoff = today_start - 5 * 86_400;
        assert_eq!(task_date_label(today_start, today_start), None);
        assert_eq!(task_date_label(cutoff + 1, today_start), None);
        assert_eq!(task_date_label(0, today_start), None, "unknown activity");
        assert_eq!(
            task_date_label(cutoff, today_start).as_deref(),
            Some("November 10, 2023")
        );
    }

    #[test]
    fn formats_task_dates_like_min() {
        assert_eq!(format_task_date(1_696_291_200), "October 3, 2023");
        assert_eq!(format_task_date(1_700_006_400), "November 15, 2023");
    }

    #[test]
    fn tasks_untouched_for_seven_days_are_stale() {
        let now = 1_700_000_000;
        assert!(!task_stale(now, now));
        assert!(!task_stale(now - 7 * 86_400, now), "exactly seven days");
        assert!(task_stale(now - 7 * 86_400 - 1, now));
    }

    #[test]
    fn last_tab_title_is_the_most_recent_and_short() {
        assert_eq!(last_tab_title(&[]), "");
        assert_eq!(last_tab_title(&[(1, "First"), (3, "Latest")]), "Latest");
        assert_eq!(last_tab_title(&[(1, "")]), "");
        let forty = "x".repeat(40);
        assert_eq!(last_tab_title(&[(1, &forty)]), forty, "40 chars fit");
        let long = "x".repeat(41);
        assert_eq!(
            last_tab_title(&[(1, &long)]),
            format!("{}...", "x".repeat(40))
        );
    }

    #[test]
    fn inactive_tabs_fade_after_330_seconds() {
        let now = 1_700_000_000;
        assert!(!tab_faded(true, now - 1000, now), "active tab never fades");
        assert!(!tab_faded(false, now - 329, now));
        assert!(tab_faded(false, now - 330, now));
    }

    #[test]
    fn dividers_only_between_tabs() {
        assert!(tab_shows_divider(true, 0, 3));
        assert!(tab_shows_divider(true, 1, 3));
        assert!(!tab_shows_divider(true, 2, 3));
        assert!(!tab_shows_divider(false, 0, 3));
        assert!(!tab_shows_divider(true, 0, 1));
    }

    #[test]
    fn tooltip_carries_full_title_and_private_suffix() {
        assert_eq!(tab_tooltip("Docs", false), "Docs");
        assert_eq!(tab_tooltip("Docs", true), "Docs (Private Tab)");
        let long = "x".repeat(501);
        assert_eq!(tab_tooltip(&long, false).chars().count(), 500);
    }

    #[test]
    fn compact_tabs_below_190_px_per_tab() {
        assert!(!compact_tabs(1900.0, 10), "exactly 190 px is not compact");
        assert!(compact_tabs(1899.0, 10));
        assert!(compact_tabs(125.0, 1));
        assert!(!compact_tabs(0.0, 0), "no tabs is never compact");
    }

    #[test]
    fn foreground_url_or_private_replaces_a_blank_tab() {
        assert!(replaces_blank(
            "",
            false,
            Some("https://a.example"),
            false,
            false
        ));
        assert!(replaces_blank("", false, None, true, false));
        assert!(
            !replaces_blank("", true, None, true, false),
            "private blank stays for another private tab"
        );
        assert!(!replaces_blank(
            "https://a.example",
            false,
            Some("https://b.example"),
            false,
            false
        ));
        assert!(
            !replaces_blank("", false, Some("https://a.example"), false, true),
            "background tabs never replace"
        );
    }
}
