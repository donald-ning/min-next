//! History, bookmarks, open-tab and web-search suggestion plugins.

use super::{Suggestion, SuggestionKind, SuggestionPlugin};
use crate::search_engine::SearchEngine;
use storage::Storage;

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

/// Min's top sites: shown when the editor is empty, ranked by visit count.
pub struct TopSitesPlugin<'a> {
    pub sites: &'a [storage::HistoryEntry],
}

impl SuggestionPlugin for TopSitesPlugin<'_> {
    fn suggestions(&self, query: &str, limit: usize) -> Vec<Suggestion> {
        if !query.trim().is_empty() {
            return Vec::new();
        }
        self.sites
            .iter()
            .take(limit)
            .map(|site| Suggestion {
                title: site.title.clone(),
                url: site.url.clone(),
                kind: SuggestionKind::TopSite,
            })
            .collect()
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
pub struct SearchPlugin {
    pub engine: SearchEngine,
}

impl SuggestionPlugin for SearchPlugin {
    fn suggestions(&self, query: &str, _limit: usize) -> Vec<Suggestion> {
        let query = query.trim();
        if query.is_empty() {
            return Vec::new();
        }
        vec![Suggestion {
            title: query.to_string(),
            url: self.engine.search_url(query),
            kind: SuggestionKind::Search,
        }]
    }
}
