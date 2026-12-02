//! Search-panel suggestion plugins.
//!
//! Modelled on Min's `js/searchbar/searchbarPlugins.js`: plugins are queried in
//! order and their results are concatenated (deduplicated by URL) until the
//! panel is full: calculator, history, bookmarks, top sites, open tabs, bangs,
//! remote completions, then the search row (`search_suggest.rs`).

mod bangs;
mod calculator;
mod places;
mod plugins;
mod url;

#[cfg(test)]
mod tests;

pub use bangs::{
    BangCommand, BangMatch, BangMatchAction, BangPlugin, BangResolution, CustomBang,
    CustomBangPlugin, bang_autocomplete, parse_tags, resolve_bang,
};
pub use calculator::CalculatorPlugin;
pub use places::{
    PlaceRow, PlaceView, next_place_row, parse_place_view, parse_tag_filter, place_rows,
};
pub use plugins::{BookmarkPlugin, HistoryPlugin, OpenTabsPlugin, SearchPlugin, TopSitesPlugin};
#[cfg(test)]
pub use url::normalize as normalize_location;
pub use url::{complete, normalize_with};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuggestionKind {
    TopSite,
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

pub(crate) fn encode_query(text: &str) -> String {
    encode(text, "+")
}

/// `encodeURIComponent` equivalent for custom bang redirects (space is `%20`).
pub(crate) fn encode_component(text: &str) -> String {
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
