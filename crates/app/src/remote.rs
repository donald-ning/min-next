//! Outbound HTTP for the address bar: DuckDuckGo search suggestions and the
//! shared request helper used by instant answers.
//!
//! Both requests follow Min's searchbar plugins: they only run while the
//! editor is open on a non-private tab and are debounced with a generation
//! counter so stale responses are dropped.

use crate::Shell;
use crate::suggestions::encode_component;
use crate::types::Mode;
use gpui_kit::Context;
use std::sync::OnceLock;
use std::time::Duration;

const SUGGESTIONS: &str = "https://ac.duckduckgo.com/ac/";

impl Shell {
    /// Min's `searchSuggestionsPlugin`: remote completions for the current
    /// editor text, debounced 150 ms. Up to three rows are shown, and only
    /// while the local plugins produced at most three results.
    pub(crate) fn request_remote_suggestions(&mut self, cx: &mut Context<Self>) {
        let query = self.query.trim().to_string();
        let eligible = self.mode == Mode::Search
            && self.search_engine.supports_duckduckgo_features()
            && !self.active_tab().private
            && !query.is_empty()
            && !query.starts_with('!');
        self.remote_generation = self.remote_generation.wrapping_add(1);
        let generation = self.remote_generation;
        if self.remote_query != query {
            self.remote_query = query.clone();
            self.remote_suggestions.clear();
        }
        if !eligible {
            return;
        }
        let term = query;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            let fresh = this
                .update(cx, |shell, _cx| shell.remote_generation == generation)
                .unwrap_or(false);
            if !fresh {
                return;
            }
            let request = term.clone();
            let suggestions = cx
                .background_executor()
                .spawn(async move { fetch_suggestions(&request) })
                .await;
            let _ = this.update(cx, |shell, cx| {
                if shell.remote_generation == generation && shell.mode == Mode::Search {
                    shell.remote_suggestions = suggestions.into_iter().take(3).collect();
                    shell.remote_query = term;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Completions that belong to `query` and may be shown now.
    pub(crate) fn current_remote_suggestions(&self, query: &str) -> &[String] {
        if self.mode != Mode::Search || self.active_tab().private || self.remote_query != query {
            return &[];
        }
        &self.remote_suggestions
    }
}

/// Blocking binary GET on the background executor (favicons). The content type
/// is returned for image-format detection. `ureq` does not consult the macOS
/// system proxy or CEF cookies.
pub(crate) fn get_bytes(url: &str) -> Option<(Vec<u8>, Option<String>)> {
    let mut response = bytes_agent()
        .get(url)
        .header("User-Agent", "Min-Next/0.1")
        .call()
        .ok()?;
    let mime = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .map(|value| value.split(';').next().unwrap_or(value).trim().to_string());
    let bytes = response.body_mut().read_to_vec().ok()?;
    if bytes.is_empty() || bytes.len() > 512 * 1024 {
        return None;
    }
    Some((bytes, mime))
}

/// Blocking JSON GET on the background executor. `ureq` does not consult the
/// macOS system proxy, so this bypasses CEF's network settings.
pub(crate) fn get(url: &str) -> Option<String> {
    json_agent()
        .get(url)
        .header("User-Agent", "Min-Next/0.1")
        .call()
        .ok()?
        .body_mut()
        .read_to_string()
        .ok()
}

/// One connection pool per timeout class; favicons and suggestions reuse it.
static BYTES_AGENT: OnceLock<ureq::Agent> = OnceLock::new();
static JSON_AGENT: OnceLock<ureq::Agent> = OnceLock::new();

fn bytes_agent() -> &'static ureq::Agent {
    BYTES_AGENT.get_or_init(|| {
        ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(6)))
            .build()
            .into()
    })
}

fn json_agent() -> &'static ureq::Agent {
    JSON_AGENT.get_or_init(|| {
        ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(4)))
            .build()
            .into()
    })
}

fn fetch_suggestions(query: &str) -> Vec<String> {
    let url = format!(
        "{SUGGESTIONS}?q={}&type=list&t=min-next",
        encode_component(query)
    );
    let Some(body) = get(&url) else {
        tracing::debug!("remote suggestions for {query:?}: request failed");
        return Vec::new();
    };
    let suggestions = parse_suggestions(&body);
    tracing::debug!(
        "remote suggestions for {query:?}: {} row(s)",
        suggestions.len()
    );
    suggestions
}

/// Parses DuckDuckGo's `["query", ["a", "b", …]]` response.
pub(crate) fn parse_suggestions(json: &str) -> Vec<String> {
    let value: serde_json::Value = match serde_json::from_str(json) {
        Ok(value) => value,
        Err(_) => return Vec::new(),
    };
    let Some(items) = value.get(1).and_then(|value| value.as_array()) else {
        return Vec::new();
    };
    let mut out: Vec<String> = Vec::new();
    for item in items {
        let Some(text) = item.as_str().map(str::trim).filter(|text| !text.is_empty()) else {
            continue;
        };
        if !out.iter().any(|existing| existing == text) {
            out.push(text.to_string());
        }
        if out.len() >= 8 {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_dedupes_suggestions() {
        let json = r#"["niagara", ["niagara falls", "niagara", " niagara falls ", ""]]"#;
        assert_eq!(
            parse_suggestions(json),
            vec!["niagara falls".to_string(), "niagara".to_string()]
        );
    }

    #[test]
    fn ignores_malformed_suggestions() {
        assert!(parse_suggestions("not json").is_empty());
        assert!(parse_suggestions(r#"{"0": "x"}"#).is_empty());
        assert!(parse_suggestions(r#"["q"]"#).is_empty());
    }
}
