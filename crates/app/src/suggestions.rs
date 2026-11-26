//! Search-panel suggestion plugins.
//!
//! Modelled on Min's `js/searchbar/searchbarPlugins.js`: plugins are queried in
//! order and their results are concatenated (deduplicated by URL) until the
//! panel is full. History leads, open tabs follow, then the search row.

use std::collections::BTreeMap;
use storage::Storage;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuggestionKind {
    History,
    Bookmark,
    OpenTab,
    Search,
    Bang,
    Calculator,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    pub title: String,
    pub url: String,
    pub kind: SuggestionKind,
}

pub trait SuggestionPlugin {
    fn suggestions(&self, query: &str, limit: usize) -> Vec<Suggestion>;
}

/// Min's places plugin: SQLite history, FTS5-ranked.
pub struct HistoryPlugin<'a> {
    pub storage: Option<&'a Storage>,
}

impl SuggestionPlugin for HistoryPlugin<'_> {
    fn suggestions(&self, query: &str, limit: usize) -> Vec<Suggestion> {
        let Some(storage) = self.storage else {
            return Vec::new();
        };
        match storage.suggest(query, limit) {
            Ok(entries) => entries
                .into_iter()
                .map(|entry| Suggestion {
                    title: entry.title,
                    url: entry.url,
                    kind: SuggestionKind::History,
                })
                .collect(),
            Err(error) => {
                tracing::debug!("history suggestions: {error}");
                Vec::new()
            }
        }
    }
}

/// Bookmarks (Min's places plugin covers history and bookmarks).
pub struct BookmarkPlugin<'a> {
    pub storage: Option<&'a Storage>,
}

impl SuggestionPlugin for BookmarkPlugin<'_> {
    fn suggestions(&self, query: &str, limit: usize) -> Vec<Suggestion> {
        let Some(storage) = self.storage else {
            return Vec::new();
        };
        match storage.suggest_bookmarks(query, limit) {
            Ok(entries) => entries
                .into_iter()
                .map(|entry| Suggestion {
                    title: entry.title,
                    url: entry.url,
                    kind: SuggestionKind::Bookmark,
                })
                .collect(),
            Err(error) => {
                tracing::debug!("bookmark suggestions: {error}");
                Vec::new()
            }
        }
    }
}

/// Pages that are already open in this window.
pub struct OpenTabsPlugin<'a> {
    pub tabs: &'a [Suggestion],
}

impl SuggestionPlugin for OpenTabsPlugin<'_> {
    fn suggestions(&self, query: &str, limit: usize) -> Vec<Suggestion> {
        let needle = query.trim().to_lowercase();
        self.tabs
            .iter()
            .filter(|tab| {
                if needle.is_empty() {
                    return true;
                }
                format!("{} {}", tab.url, tab.title)
                    .to_lowercase()
                    .contains(&needle)
            })
            .take(limit)
            .cloned()
            .collect()
    }
}

/// Min's calculator plugin: arithmetic-only input returns one result row that is
/// copied to the clipboard when clicked.
pub struct CalculatorPlugin;

impl SuggestionPlugin for CalculatorPlugin {
    fn suggestions(&self, query: &str, _limit: usize) -> Vec<Suggestion> {
        let text = query.trim();
        if text.len() < 3 || text.len() > 100 {
            return Vec::new();
        }
        let Some(result) = evaluate_expression(text) else {
            return Vec::new();
        };
        vec![Suggestion {
            title: result,
            url: String::new(),
            kind: SuggestionKind::Calculator,
        }]
    }
}

/// Built-in `!bang` shortcuts (the offline subset of Min's bangs plugin).
pub struct BangPlugin;

struct Bang {
    prefix: &'static str,
    name: &'static str,
    url: fn(&str) -> String,
}

fn wikipedia(query: &str) -> String {
    format!(
        "https://en.wikipedia.org/w/index.php?search={}",
        encode_query(query)
    )
}
fn github(query: &str) -> String {
    format!("https://github.com/search?q={}", encode_query(query))
}
fn npm(query: &str) -> String {
    format!("https://www.npmjs.com/search?q={}", encode_query(query))
}
fn crates(query: &str) -> String {
    format!("https://crates.io/search?q={}", encode_query(query))
}
fn youtube(query: &str) -> String {
    format!(
        "https://www.youtube.com/results?search_query={}",
        encode_query(query)
    )
}
fn mdn(query: &str) -> String {
    format!(
        "https://developer.mozilla.org/en-US/search?q={}",
        encode_query(query)
    )
}

const BANGS: &[Bang] = &[
    Bang {
        prefix: "!w",
        name: "Wikipedia",
        url: wikipedia,
    },
    Bang {
        prefix: "!wiki",
        name: "Wikipedia",
        url: wikipedia,
    },
    Bang {
        prefix: "!gh",
        name: "GitHub",
        url: github,
    },
    Bang {
        prefix: "!npm",
        name: "npm",
        url: npm,
    },
    Bang {
        prefix: "!crates",
        name: "crates.io",
        url: crates,
    },
    Bang {
        prefix: "!yt",
        name: "YouTube",
        url: youtube,
    },
    Bang {
        prefix: "!mdn",
        name: "MDN",
        url: mdn,
    },
];

impl SuggestionPlugin for BangPlugin {
    fn suggestions(&self, query: &str, _limit: usize) -> Vec<Suggestion> {
        let text = query.trim();
        let mut parts = text.splitn(2, char::is_whitespace);
        let phrase = parts.next().unwrap_or_default();
        let argument = parts.next().unwrap_or_default().trim();
        if !text.starts_with('!') || argument.is_empty() {
            return Vec::new();
        }
        let Some((_, name)) = search_bangs().find(|(prefix, _)| *prefix == phrase) else {
            return Vec::new();
        };
        vec![Suggestion {
            title: format!("Search {name} for “{argument}”"),
            url: search_bang_url(phrase, argument).unwrap_or_default(),
            kind: SuggestionKind::Bang,
        }]
    }
}

fn search_bang(phrase: &str) -> Option<&'static Bang> {
    BANGS.iter().find(|bang| bang.prefix == phrase)
}

/// Every built-in search bang as `(phrase, display name)`.
pub fn search_bangs() -> impl Iterator<Item = (&'static str, &'static str)> {
    BANGS.iter().map(|bang| (bang.prefix, bang.name))
}

/// URL for a built-in search bang; `None` when the phrase is unknown.
pub fn search_bang_url(phrase: &str, argument: &str) -> Option<String> {
    search_bang(phrase).map(|bang| (bang.url)(argument))
}

/// Built-in command bangs: the offline subset of Min's `customBangs.js`
/// (`!settings`, `!back`, `!forward`, `!history`, …).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BangCommand {
    Back,
    Forward,
    NewTask,
    AddBookmark,
    ClearHistory,
    Settings,
    ShowHistory,
    ShowBookmarks,
}

pub struct CommandBang {
    pub phrase: &'static str,
    pub snippet: &'static str,
    pub command: BangCommand,
}

pub const COMMAND_BANGS: &[CommandBang] = &[
    CommandBang {
        phrase: "!settings",
        snippet: "Open Settings",
        command: BangCommand::Settings,
    },
    CommandBang {
        phrase: "!back",
        snippet: "Go Back",
        command: BangCommand::Back,
    },
    CommandBang {
        phrase: "!forward",
        snippet: "Go Forward",
        command: BangCommand::Forward,
    },
    CommandBang {
        phrase: "!newtask",
        snippet: "Create Task",
        command: BangCommand::NewTask,
    },
    CommandBang {
        phrase: "!addbookmark",
        snippet: "Add Bookmark",
        command: BangCommand::AddBookmark,
    },
    CommandBang {
        phrase: "!clearhistory",
        snippet: "Clear History",
        command: BangCommand::ClearHistory,
    },
    CommandBang {
        phrase: "!history",
        snippet: "Show History",
        command: BangCommand::ShowHistory,
    },
    CommandBang {
        phrase: "!bookmarks",
        snippet: "Show Bookmarks",
        command: BangCommand::ShowBookmarks,
    },
];

pub fn command_bang(phrase: &str) -> Option<BangCommand> {
    COMMAND_BANGS
        .iter()
        .find(|bang| bang.phrase == phrase)
        .map(|bang| bang.command)
}

/// A user-defined bang, stored as JSON in the `custom_bangs` setting. Mirrors
/// Min's settings entry (`customBangs.js`) but without the leading `!`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CustomBang {
    #[serde(default)]
    pub phrase: String,
    #[serde(default)]
    pub snippet: String,
    #[serde(default)]
    pub redirect: String,
}

impl CustomBang {
    /// Min lets an entry without `%s` act as a command; those cannot work in
    /// this build, so they are rejected instead.
    pub fn is_valid(&self) -> bool {
        !self.phrase.is_empty()
            && !self.phrase.starts_with('!')
            && !self.phrase.contains(char::is_whitespace)
            && self.redirect.contains("%s")
    }

    pub fn url(&self, query: &str) -> String {
        self.redirect.replace("%s", &encode_component(query.trim()))
    }
}

fn custom_bang<'a>(custom: &'a [CustomBang], phrase: &str) -> Option<&'a CustomBang> {
    let name = phrase.strip_prefix('!')?;
    custom
        .iter()
        .find(|bang| bang.is_valid() && bang.phrase == name)
}

/// Min's `bangsPlugin.js` also lists user-defined bangs next to the built-ins.
pub struct CustomBangPlugin<'a> {
    pub custom: &'a [CustomBang],
}

impl SuggestionPlugin for CustomBangPlugin<'_> {
    fn suggestions(&self, query: &str, _limit: usize) -> Vec<Suggestion> {
        let text = query.trim();
        let mut parts = text.splitn(2, char::is_whitespace);
        let phrase = parts.next().unwrap_or_default();
        let argument = parts.next().unwrap_or_default().trim();
        if !text.starts_with('!') || argument.is_empty() {
            return Vec::new();
        }
        let Some(bang) = custom_bang(self.custom, phrase) else {
            return Vec::new();
        };
        let name = if bang.snippet.is_empty() {
            bang.phrase.as_str()
        } else {
            bang.snippet.as_str()
        };
        vec![Suggestion {
            title: format!("Search {name} for “{argument}”"),
            url: bang.url(argument),
            kind: SuggestionKind::Bang,
        }]
    }
}

/// One row of the `!` autocomplete list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BangMatchAction {
    Run(BangCommand),
    /// Fill the editor with `<phrase> ` and keep editing, like Min.
    Fill,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BangMatch {
    pub phrase: String,
    pub title: String,
    pub action: BangMatchAction,
}

/// Rows for `!` or a partial phrase like `!g`, sorted by usage count (Min
/// multiplies search scores by the stored count; this build has no scores, so
/// counts lead and catalog order breaks ties). Phrases with an argument are
/// not autocompleted.
pub fn bang_autocomplete(
    query: &str,
    custom: &[CustomBang],
    counts: &BTreeMap<String, u32>,
    limit: usize,
) -> Vec<BangMatch> {
    let text = query.trim_start();
    if !text.starts_with('!') || text.contains(char::is_whitespace) {
        return Vec::new();
    }
    let needle = text.to_lowercase();
    let mut matches: Vec<BangMatch> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for (prefix, name) in search_bangs() {
        if prefix.to_lowercase().starts_with(&needle) {
            push_bang_match(
                &mut matches,
                &mut seen,
                prefix.to_string(),
                format!("Search {name}"),
                BangMatchAction::Fill,
            );
        }
    }
    for bang in COMMAND_BANGS {
        if bang.phrase.to_lowercase().starts_with(&needle) {
            push_bang_match(
                &mut matches,
                &mut seen,
                bang.phrase.to_string(),
                bang.snippet.to_string(),
                BangMatchAction::Run(bang.command),
            );
        }
    }
    for bang in custom.iter().filter(|bang| bang.is_valid()) {
        let phrase = format!("!{}", bang.phrase);
        if phrase.to_lowercase().starts_with(&needle) {
            let title = if bang.snippet.is_empty() {
                phrase.clone()
            } else {
                bang.snippet.clone()
            };
            push_bang_match(
                &mut matches,
                &mut seen,
                phrase,
                title,
                BangMatchAction::Fill,
            );
        }
    }
    matches.sort_by_key(|row| std::cmp::Reverse(counts.get(&row.phrase).copied().unwrap_or(0)));
    matches.truncate(limit);
    matches
}

fn push_bang_match(
    matches: &mut Vec<BangMatch>,
    seen: &mut std::collections::HashSet<String>,
    phrase: String,
    title: String,
    action: BangMatchAction,
) {
    if seen.insert(phrase.to_lowercase()) {
        matches.push(BangMatch {
            phrase,
            title,
            action,
        });
    }
}

/// What Enter (or a click) does with a `!` input. Command bangs ignore trailing
/// text, matching Min's action bangs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BangResolution {
    Run(BangCommand),
    /// Fill the editor, e.g. `!gh ` — Min appends the space so the next word is
    /// the search argument.
    Fill(String),
    Navigate(String),
}

pub fn resolve_bang(text: &str, custom: &[CustomBang]) -> Option<BangResolution> {
    let text = text.trim();
    if !text.starts_with('!') {
        return None;
    }
    let mut parts = text.splitn(2, char::is_whitespace);
    let phrase = parts.next().unwrap_or_default();
    let argument = parts.next().unwrap_or_default().trim();
    if let Some(command) = command_bang(phrase) {
        return Some(BangResolution::Run(command));
    }
    if argument.is_empty() {
        if search_bang(phrase).is_some() || custom_bang(custom, phrase).is_some() {
            return Some(BangResolution::Fill(format!("{phrase} ")));
        }
        return None;
    }
    if let Some(url) = search_bang_url(phrase, argument) {
        return Some(BangResolution::Navigate(url));
    }
    custom_bang(custom, phrase).map(|bang| BangResolution::Navigate(bang.url(argument)))
}

/// The implicit "search the web" row.
pub struct SearchPlugin;

impl SuggestionPlugin for SearchPlugin {
    fn suggestions(&self, query: &str, _limit: usize) -> Vec<Suggestion> {
        let query = query.trim();
        if query.is_empty() {
            return Vec::new();
        }
        vec![Suggestion {
            title: query.to_string(),
            url: normalize_location(query),
            kind: SuggestionKind::Search,
        }]
    }
}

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

/// One line of a places view: either a Min-style relative-date heading or an
/// entry (`heading` is `Some` for headings).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaceRow {
    pub heading: Option<String>,
    pub title: String,
    pub url: String,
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
                .map(|entry| (entry.title, entry.url, entry.visited_at))
                .collect::<Vec<_>>()
        }),
        PlaceView::Bookmarks => storage.list_bookmarks(filter, limit).map(|entries| {
            entries
                .into_iter()
                .map(|entry| (entry.title, entry.url, entry.created_at))
                .collect::<Vec<_>>()
        }),
    };
    let Ok(entries) = entries else {
        return Vec::new();
    };
    let mut rows = Vec::with_capacity(entries.len() * 2);
    let mut last_heading: Option<String> = None;
    for (title, url, timestamp) in entries {
        let heading = relative_date(timestamp, now);
        if last_heading.as_deref() != Some(heading.as_str()) {
            rows.push(PlaceRow {
                heading: Some(heading.clone()),
                title: String::new(),
                url: String::new(),
            });
            last_heading = Some(heading);
        }
        rows.push(PlaceRow {
            heading: None,
            title,
            url,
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
    // Civil-from-days (Howard Hinnant), matching the app's `format_epoch`.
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

/// Runs plugins in order, dropping duplicate URLs, and stops at `limit`.
pub fn collect(plugins: &[&dyn SuggestionPlugin], query: &str, limit: usize) -> Vec<Suggestion> {
    let mut results: Vec<Suggestion> = Vec::new();
    for plugin in plugins {
        for suggestion in plugin.suggestions(query, limit) {
            let dedupe_key = if suggestion.kind == SuggestionKind::Calculator {
                suggestion.title.clone()
            } else {
                suggestion.url.clone()
            };
            if dedupe_key.is_empty() || suggestion.url == "about:blank" {
                continue;
            }
            if results.iter().any(|existing| {
                if existing.kind == SuggestionKind::Calculator {
                    existing.title == suggestion.title
                } else {
                    existing.url == suggestion.url
                }
            }) {
                continue;
            }
            results.push(suggestion);
            if results.len() >= limit {
                return results;
            }
        }
    }
    results
}

pub fn normalize_location(input: &str) -> String {
    let text = input.trim();
    if text.is_empty() {
        return "about:blank".into();
    }
    if text.contains("://") || text.starts_with("about:") {
        return text.into();
    }
    let looks_like_host = !text.contains(char::is_whitespace) && text.contains('.');
    if looks_like_host {
        return format!("https://{text}");
    }
    format!("https://duckduckgo.com/?q={}", encode_query(text))
}

fn encode_query(text: &str) -> String {
    encode(text, "+")
}

/// `encodeURIComponent` equivalent for custom bang redirects (space is `%20`).
fn encode_component(text: &str) -> String {
    encode(text, "%20")
}

fn encode(text: &str, space: &str) -> String {
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(byte as char)
            }
            b' ' => encoded.push_str(space),
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

/// Recursive-descent evaluator for `+ - * / % ^`, parentheses, unary minus,
/// decimals and the constants `pi`/`e`. Returns a trimmed result string.
pub fn evaluate_expression(input: &str) -> Option<String> {
    let mut parser = ExprParser {
        bytes: input.as_bytes(),
        position: 0,
    };
    let value = parser.expression()?;
    parser.skip_whitespace();
    if parser.position != parser.bytes.len() || !value.is_finite() {
        return None;
    }
    let text = format!("{value:.10}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    Some(if text.is_empty() {
        "0".to_string()
    } else {
        text.to_string()
    })
}

struct ExprParser<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl ExprParser<'_> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.position).copied()
    }

    fn skip_whitespace(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t')) {
            self.position += 1;
        }
    }

    fn expression(&mut self) -> Option<f64> {
        let mut value = self.term()?;
        loop {
            self.skip_whitespace();
            match self.peek() {
                Some(b'+') => {
                    self.position += 1;
                    value += self.term()?;
                }
                Some(b'-') => {
                    self.position += 1;
                    value -= self.term()?;
                }
                _ => return Some(value),
            }
        }
    }

    fn term(&mut self) -> Option<f64> {
        let mut value = self.unary()?;
        loop {
            self.skip_whitespace();
            match self.peek() {
                Some(b'*') => {
                    self.position += 1;
                    value *= self.unary()?;
                }
                Some(b'/') => {
                    self.position += 1;
                    value /= self.unary()?;
                }
                Some(b'%') => {
                    self.position += 1;
                    value %= self.unary()?;
                }
                _ => return Some(value),
            }
        }
    }

    fn unary(&mut self) -> Option<f64> {
        self.skip_whitespace();
        match self.peek() {
            Some(b'-') => {
                self.position += 1;
                Some(-self.unary()?)
            }
            Some(b'+') => {
                self.position += 1;
                self.unary()
            }
            _ => self.power(),
        }
    }

    fn power(&mut self) -> Option<f64> {
        let base = self.primary()?;
        self.skip_whitespace();
        if self.peek() == Some(b'^') {
            self.position += 1;
            // Right-associative exponent; unary binds looser than `^`.
            return Some(base.powf(self.unary()?));
        }
        Some(base)
    }

    fn primary(&mut self) -> Option<f64> {
        self.skip_whitespace();
        match self.peek()? {
            b'(' => {
                self.position += 1;
                let value = self.expression()?;
                self.skip_whitespace();
                if self.peek() != Some(b')') {
                    return None;
                }
                self.position += 1;
                Some(value)
            }
            b'p' if self.bytes[self.position..].starts_with(b"pi") => {
                self.position += 2;
                Some(std::f64::consts::PI)
            }
            b'e' => {
                self.position += 1;
                Some(std::f64::consts::E)
            }
            b'0'..=b'9' | b'.' => {
                let start = self.position;
                while matches!(self.peek(), Some(b'0'..=b'9' | b'.')) {
                    self.position += 1;
                }
                std::str::from_utf8(&self.bytes[start..self.position])
                    .ok()?
                    .parse()
                    .ok()
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open_tab(url: &str, title: &str) -> Suggestion {
        Suggestion {
            title: title.into(),
            url: url.into(),
            kind: SuggestionKind::OpenTab,
        }
    }

    #[test]
    fn history_wins_over_open_tabs_and_search() {
        let storage = Storage::open_in_memory().unwrap();
        storage
            .record_visit("https://niagarafallstourism.com/", "Niagara Falls Canada")
            .unwrap();
        let tabs = vec![
            open_tab("https://niagarafallstourism.com/", "Niagara Falls Canada"),
            open_tab("https://example.com/", "Example"),
        ];
        let history = HistoryPlugin {
            storage: Some(&storage),
        };
        let open = OpenTabsPlugin { tabs: &tabs };
        let plugins: [&dyn SuggestionPlugin; 3] = [&history, &open, &SearchPlugin];
        let results = collect(&plugins, "niagara", 10);

        assert!(!results.is_empty());
        assert_eq!(results[0].kind, SuggestionKind::History);
        assert_eq!(
            results
                .iter()
                .filter(|s| s.url.ends_with("niagarafallstourism.com/"))
                .count(),
            1,
            "duplicate URLs are collapsed across plugins"
        );
        assert_eq!(results.last().map(|s| s.kind), Some(SuggestionKind::Search));
    }

    #[test]
    fn bookmarks_follow_history_and_dedupe() {
        let storage = Storage::open_in_memory().unwrap();
        storage
            .record_visit("https://niagarafallstourism.com/", "Niagara Falls Canada")
            .unwrap();
        storage
            .add_bookmark("https://niagara.example/", "Niagara Bookmark")
            .unwrap();
        let history = HistoryPlugin {
            storage: Some(&storage),
        };
        let bookmarks = BookmarkPlugin {
            storage: Some(&storage),
        };
        let plugins: [&dyn SuggestionPlugin; 3] = [&history, &bookmarks, &SearchPlugin];
        let results = collect(&plugins, "niagara", 10);

        assert_eq!(results[0].kind, SuggestionKind::History);
        assert!(results.iter().any(|s| s.kind == SuggestionKind::Bookmark));
        assert_eq!(results.last().map(|s| s.kind), Some(SuggestionKind::Search));
    }

    #[test]
    fn calculator_evaluates_and_rejects() {
        assert_eq!(evaluate_expression("2 + 3 * 4").unwrap(), "14");
        assert_eq!(evaluate_expression("(2+3)*4").unwrap(), "20");
        assert_eq!(evaluate_expression("-2^2").unwrap(), "-4");
        assert_eq!(evaluate_expression("2^3^2").unwrap(), "512");
        assert_eq!(evaluate_expression("1/4").unwrap(), "0.25");
        assert!(evaluate_expression("2+").is_none());
        assert!(evaluate_expression("hello").is_none());
        assert!(evaluate_expression("1/0").is_none());

        let plugins: [&dyn SuggestionPlugin; 1] = [&CalculatorPlugin];
        let results = collect(&plugins, "2+2", 5);
        assert_eq!(results[0].kind, SuggestionKind::Calculator);
        assert_eq!(results[0].title, "4");
    }

    #[test]
    fn bangs_build_urls() {
        let plugins: [&dyn SuggestionPlugin; 1] = [&BangPlugin];
        let results = collect(&plugins, "!gh rust async", 5);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].kind, SuggestionKind::Bang);
        assert_eq!(results[0].url, "https://github.com/search?q=rust+async");

        assert!(collect(&plugins, "!unknown term", 5).is_empty());
        assert!(collect(&plugins, "!gh", 5).is_empty());
        assert!(collect(&plugins, "github", 5).is_empty());
    }

    #[test]
    fn custom_bangs_validate_and_encode() {
        let bang = CustomBang {
            phrase: "nx".into(),
            snippet: String::new(),
            redirect: "https://niagara.example/?q=%s".into(),
        };
        assert!(bang.is_valid());
        assert_eq!(bang.url("a b"), "https://niagara.example/?q=a%20b");

        let invalid = |phrase: &str, redirect: &str| CustomBang {
            phrase: phrase.into(),
            snippet: String::new(),
            redirect: redirect.into(),
        };
        assert!(!invalid("a b", "https://x/?q=%s").is_valid());
        assert!(!invalid("!x", "https://x/?q=%s").is_valid());
        assert!(!invalid("x", "https://x/").is_valid());

        let parsed: Vec<CustomBang> =
            serde_json::from_str(r#"[{"phrase":"nx","redirect":"https://x/?q=%s"}]"#).unwrap();
        assert_eq!(parsed[0].snippet, "");
        assert!(parsed[0].is_valid());
    }

    #[test]
    fn bang_autocomplete_orders_by_usage() {
        let custom = vec![
            CustomBang {
                phrase: "nx".into(),
                snippet: "Niagara".into(),
                redirect: "https://niagara.example/?q=%s".into(),
            },
            CustomBang {
                phrase: "broken".into(),
                snippet: "Broken".into(),
                redirect: "https://broken.example/".into(),
            },
        ];
        let mut counts = BTreeMap::new();
        counts.insert("!gh".to_string(), 3);
        counts.insert("!nx".to_string(), 1);

        let all = bang_autocomplete("!", &custom, &counts, 4);
        assert_eq!(all.len(), 4);
        assert_eq!(all[0].phrase, "!gh");
        assert_eq!(all[1].phrase, "!nx");
        assert!(all.iter().all(|row| row.phrase != "!broken"));

        let g = bang_autocomplete("!g", &custom, &counts, 8);
        assert_eq!(
            g.iter().map(|row| row.phrase.as_str()).collect::<Vec<_>>(),
            vec!["!gh"]
        );

        assert!(bang_autocomplete("!gh rust", &custom, &counts, 8).is_empty());
        assert!(bang_autocomplete("gh", &custom, &counts, 8).is_empty());

        let commands = bang_autocomplete("!c", &custom, &counts, 8);
        assert!(commands.iter().any(|row| {
            row.phrase == "!clearhistory"
                && row.action == BangMatchAction::Run(BangCommand::ClearHistory)
        }));
    }

    #[test]
    fn resolves_bangs_for_enter() {
        let custom = vec![CustomBang {
            phrase: "nx".into(),
            snippet: "Niagara".into(),
            redirect: "https://niagara.example/?q=%s".into(),
        }];
        assert_eq!(
            resolve_bang("!settings", &custom),
            Some(BangResolution::Run(BangCommand::Settings))
        );
        assert_eq!(
            resolve_bang("!settings now", &custom),
            Some(BangResolution::Run(BangCommand::Settings))
        );
        assert_eq!(
            resolve_bang("!gh", &custom),
            Some(BangResolution::Fill("!gh ".into()))
        );
        assert_eq!(
            resolve_bang("!nx", &custom),
            Some(BangResolution::Fill("!nx ".into()))
        );
        assert_eq!(
            resolve_bang("!gh rust", &custom),
            Some(BangResolution::Navigate(
                "https://github.com/search?q=rust".into()
            ))
        );
        assert_eq!(
            resolve_bang("!nx a b", &custom),
            Some(BangResolution::Navigate(
                "https://niagara.example/?q=a%20b".into()
            ))
        );
        assert_eq!(resolve_bang("!missing x", &custom), None);
        assert_eq!(resolve_bang("example.com", &custom), None);
    }

    #[test]
    fn empty_query_has_no_search_row() {
        let tabs = vec![open_tab("https://a.example/", "A")];
        let open = OpenTabsPlugin { tabs: &tabs };
        let plugins: [&dyn SuggestionPlugin; 2] = [&open, &SearchPlugin];
        let results = collect(&plugins, "", 5);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].kind, SuggestionKind::OpenTab);
    }

    #[test]
    fn parses_place_views() {
        assert_eq!(
            parse_place_view("!history"),
            Some((PlaceView::History, String::new()))
        );
        assert_eq!(
            parse_place_view("  !history niagara  "),
            Some((PlaceView::History, "niagara".into()))
        );
        assert_eq!(
            parse_place_view("!bookmarks"),
            Some((PlaceView::Bookmarks, String::new()))
        );
        assert_eq!(
            parse_place_view("!bookmarks rust"),
            Some((PlaceView::Bookmarks, "rust".into()))
        );
        assert_eq!(parse_place_view("!historyx"), None);
        assert_eq!(parse_place_view("history"), None);
        assert_eq!(parse_place_view("!gh rust"), None);
    }

    #[test]
    fn formats_relative_dates_like_min() {
        // 2023-11-14T22:13:20Z
        let now = 1_700_000_000;
        assert_eq!(relative_date(0, now), "Longer ago");
        assert_eq!(relative_date(now - 10, now), "Just now");
        assert_eq!(relative_date(now - 120, now), "A few minutes ago");
        assert_eq!(relative_date(now - 600, now), "In the past hour");
        assert_eq!(relative_date(now - 78_000, now), "Today");
        assert_eq!(relative_date(now - 86_400, now), "Yesterday");
        assert_eq!(relative_date(now - 3 * 86_400, now), "In the past week");
        assert_eq!(relative_date(now - 20 * 86_400, now), "In the past month");
        assert_eq!(relative_date(now - 40 * 86_400, now), "October 2023");
    }

    #[test]
    fn place_rows_group_by_relative_date() {
        let storage = Storage::open_in_memory().unwrap();
        storage.record_visit("https://a.example/", "Alpha").unwrap();
        storage.record_visit("https://b.example/", "Beta").unwrap();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;

        let rows = place_rows(PlaceView::History, &storage, "", 10, now);
        assert_eq!(rows.len(), 3, "one heading plus two entries");
        assert_eq!(rows[0].heading.as_deref(), Some("Just now"));
        assert!(rows[1].heading.is_none());
        assert_eq!(rows[1].url, "https://b.example/");
        assert_eq!(rows[2].url, "https://a.example/");

        let filtered = place_rows(PlaceView::History, &storage, "alpha", 10, now);
        assert_eq!(filtered.len(), 2);
        assert_eq!(filtered[1].title, "Alpha");

        storage.add_bookmark("https://a.example/", "Alpha").unwrap();
        let bookmarks = place_rows(PlaceView::Bookmarks, &storage, "", 10, now);
        assert_eq!(bookmarks[0].heading.as_deref(), Some("Just now"));
        assert_eq!(bookmarks[1].url, "https://a.example/");
    }

    #[test]
    fn normalizes_hosts_and_searches() {
        assert_eq!(normalize_location("example.com"), "https://example.com");
        assert_eq!(
            normalize_location("https://example.com"),
            "https://example.com"
        );
        assert_eq!(
            normalize_location("niagara falls"),
            "https://duckduckgo.com/?q=niagara+falls"
        );
    }
}
