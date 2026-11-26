//! Search-panel suggestion plugins.
//!
//! Modelled on Min's `js/searchbar/searchbarPlugins.js`: plugins are queried in
//! order and their results are concatenated (deduplicated by URL) until the
//! panel is full. History leads, open tabs follow, then the search row.

use storage::Storage;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuggestionKind {
    History,
    Bookmark,
    OpenTab,
    Search,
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

/// Runs plugins in order, dropping duplicate URLs, and stops at `limit`.
pub fn collect(plugins: &[&dyn SuggestionPlugin], query: &str, limit: usize) -> Vec<Suggestion> {
    let mut results: Vec<Suggestion> = Vec::new();
    for plugin in plugins {
        for suggestion in plugin.suggestions(query, limit) {
            if suggestion.url.is_empty() || suggestion.url == "about:blank" {
                continue;
            }
            if results
                .iter()
                .any(|existing| existing.url == suggestion.url)
            {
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
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(byte as char)
            }
            b' ' => encoded.push('+'),
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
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
    fn empty_query_has_no_search_row() {
        let tabs = vec![open_tab("https://a.example/", "A")];
        let open = OpenTabsPlugin { tabs: &tabs };
        let plugins: [&dyn SuggestionPlugin; 2] = [&open, &SearchPlugin];
        let results = collect(&plugins, "", 5);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].kind, SuggestionKind::OpenTab);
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
