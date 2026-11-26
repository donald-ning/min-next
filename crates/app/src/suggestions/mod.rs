//! Search-panel suggestion plugins.
//!
//! Modelled on Min's `js/searchbar/searchbarPlugins.js`: plugins are queried in
//! order and their results are concatenated (deduplicated by URL) until the
//! panel is full. History leads, open tabs follow, then the search row.

mod bangs;
mod calculator;
mod places;
mod plugins;

#[cfg(test)]
mod tests;

pub use bangs::{
    BangCommand, BangMatch, BangMatchAction, BangPlugin, BangResolution, CustomBang,
    CustomBangPlugin, bang_autocomplete, parse_tags, resolve_bang,
};
pub use calculator::CalculatorPlugin;
pub use places::{PlaceView, item_matches_tags, parse_place_view, parse_tag_filter, place_rows};
pub use plugins::{BookmarkPlugin, HistoryPlugin, OpenTabsPlugin, SearchPlugin};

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
