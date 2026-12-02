//! Min's `!history` / `!bookmarks` views: filtered lists with relative-date
//! headings (`js/searchbar/historyViewer.js`, `bookmarkManager.js`).

use storage::Storage;

/// Min's `!history` / `!bookmarks` custom bangs: the editor lists places instead
/// of suggesting URLs (`js/searchbar/historyViewer.js`, `bookmarkManager.js`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaceView {
    History,
    Bookmarks,
}

/// Splits `!history [filter]` / `!bookmarks [filter]`; the phrase must stand
/// alone so `!historyx` is not treated as a view.
pub fn parse_place_view(query: &str) -> Option<(PlaceView, String)> {
    let text = query.trim_start();
    let phrases = [
        ("!history", PlaceView::History),
        ("!bookmarks", PlaceView::Bookmarks),
    ];
    for (phrase, view) in phrases {
        let Some(rest) = text.strip_prefix(phrase) else {
            continue;
        };
        if rest.is_empty() {
            return Some((view, String::new()));
        }
        if rest.starts_with(char::is_whitespace) {
            return Some((view, rest.trim().to_string()));
        }
    }
    None
}

/// Next selectable row for Up/Down in a places view: headings are skipped and
/// the selection wraps, like Min's `keyboardNavigationHelper`.
pub fn next_place_row(rows: &[PlaceRow], current: Option<usize>, delta: isize) -> Option<usize> {
    let selectable: Vec<usize> = rows
        .iter()
        .enumerate()
        .filter(|(_, row)| row.heading.is_none())
        .map(|(index, _)| index)
        .collect();
    if selectable.is_empty() {
        return None;
    }
    let position = current.and_then(|index| selectable.iter().position(|&row| row == index));
    let next = match (position, delta) {
        (None, delta) if delta < 0 => selectable.len() - 1,
        (None, _) => 0,
        (Some(position), delta) => {
            let len = selectable.len() as isize;
            ((position as isize + delta % len + len) % len) as usize
        }
    };
    Some(selectable[next])
}

/// One line of a places view: either a Min-style relative-date heading or an
/// entry (`heading` is `Some` for headings).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaceRow {
    pub heading: Option<String>,
    pub title: String,
    pub url: String,
    /// Bookmark tags (empty for history rows).
    pub tags: Vec<String>,
}

/// Splits `#tag` words out of a places filter (Min's `parseBookmarkSearch`).
pub fn parse_tag_filter(text: &str) -> (String, Vec<String>) {
    let mut tags: Vec<String> = Vec::new();
    let mut words: Vec<&str> = Vec::new();
    for word in text.split_whitespace() {
        if let Some(tag) = word.strip_prefix('#')
            && !tag.is_empty()
        {
            if !tags
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(tag))
            {
                tags.push(tag.to_string());
            }
            continue;
        }
        words.push(word);
    }
    (words.join(" "), tags)
}

/// Builds the `!history` / `!bookmarks` list with date headings inserted
/// whenever the relative date changes (entries are newest first).
pub fn place_rows(
    view: PlaceView,
    storage: &Storage,
    filter: &str,
    limit: usize,
    now: i64,
) -> Vec<PlaceRow> {
    let entries = match view {
        PlaceView::History => storage.list_history(filter, limit).map(|entries| {
            entries
                .into_iter()
                .map(|entry| (entry.title, entry.url, entry.visited_at, Vec::new()))
                .collect::<Vec<_>>()
        }),
        PlaceView::Bookmarks => {
            let (text, tags) = parse_tag_filter(filter);
            storage.list_bookmarks(&text, &tags, limit).map(|entries| {
                entries
                    .into_iter()
                    .map(|entry| (entry.title, entry.url, entry.created_at, entry.tags))
                    .collect::<Vec<_>>()
            })
        }
    };
    let Ok(entries) = entries else {
        return Vec::new();
    };
    let mut rows = Vec::with_capacity(entries.len() * 2);
    let mut last_heading: Option<String> = None;
    for (title, url, timestamp, tags) in entries {
        let heading = relative_date(timestamp, now);
        if last_heading.as_deref() != Some(heading.as_str()) {
            rows.push(PlaceRow {
                heading: Some(heading.clone()),
                title: String::new(),
                url: String::new(),
                tags: Vec::new(),
            });
            last_heading = Some(heading);
        }
        rows.push(PlaceRow {
            heading: None,
            title,
            url,
            tags,
        });
    }
    rows
}

/// Min's `formatRelativeDate` (`js/util/relativeDate.js`) with UTC day
/// boundaries; Min measures against local midnight.
pub fn relative_date(timestamp: i64, now: i64) -> String {
    if timestamp <= 0 {
        return "Longer ago".into();
    }
    let elapsed = (now - timestamp).max(0);
    if elapsed < 60 {
        return "Just now".into();
    }
    if elapsed < 300 {
        return "A few minutes ago".into();
    }
    if elapsed < 3_600 {
        return "In the past hour".into();
    }
    let days = now.div_euclid(86_400) - timestamp.div_euclid(86_400);
    if days <= 0 {
        return "Today".into();
    }
    if days == 1 {
        return "Yesterday".into();
    }
    if elapsed < 7 * 86_400 {
        return "In the past week".into();
    }
    if elapsed < 30 * 86_400 {
        return "In the past month".into();
    }
    month_year(timestamp)
}

fn month_year(timestamp: i64) -> String {
    // Civil-from-days (Howard Hinnant), like `types::format_epoch_long`.
    let z = timestamp.div_euclid(86_400) + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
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
    format!("{} {year}", MONTHS[(month - 1) as usize])
}
