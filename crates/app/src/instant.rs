//! DuckDuckGo instant answers (`js/searchbar/instantAnswerPlugin.js`).
//!
//! Min fetches `api.duckduckgo.com` for every search-bar edit longer than three
//! characters (debounced 150 ms, skipped for URLs and private tabs) and shows
//! the answer above the suggestion list. The same endpoint is used here; the
//! request runs on the background executor and the card renders from the
//! shell's stored answer.

use crate::Shell;
use crate::suggestions::encode_component;
use crate::types::Mode;
use gpui_kit::Context;
use std::time::Duration;

const ENDPOINT: &str = "https://api.duckduckgo.com/";

impl Shell {
    /// Requests an instant answer for the current editor text. Bumps a
    /// generation counter on every edit so only the latest response lands;
    /// private tabs and URL-like inputs never leave the machine (Min's trigger).
    pub(crate) fn request_instant(&mut self, cx: &mut Context<Self>) {
        let query = self.query.trim().to_string();
        let eligible = self.mode == Mode::Search
            && !self.active_tab().private
            && !query.starts_with('!')
            && query.chars().count() > 3
            && !looks_like_url(&query);
        self.instant_generation = self.instant_generation.wrapping_add(1);
        let generation = self.instant_generation;
        if self.instant_query != query {
            self.instant_query = query.clone();
            self.instant = None;
        }
        if !eligible {
            return;
        }
        let term = query;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(180))
                .await;
            let fresh = this
                .update(cx, |shell, _cx| shell.instant_generation == generation)
                .unwrap_or(false);
            if !fresh {
                return;
            }
            let request = term.clone();
            let answer = cx
                .background_executor()
                .spawn(async move { fetch(&request) })
                .await;
            let _ = this.update(cx, |shell, cx| {
                if shell.instant_generation == generation && shell.mode == Mode::Search {
                    shell.instant = answer;
                    shell.instant_query = term;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The answer to show above the suggestion rows, if it belongs to `query`.
    pub(crate) fn current_instant(&self, query: &str) -> Option<&InstantAnswer> {
        if self.mode != Mode::Search || self.active_tab().private || self.instant_query != query {
            return None;
        }
        self.instant.as_ref()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct InstantAnswer {
    pub title: String,
    pub description: String,
    pub url: String,
}

/// Min's `urlParser.isPossibleURL`: a scheme wins even with spaces, otherwise
/// no spaces and either a dot or localhost.
fn looks_like_url(text: &str) -> bool {
    let text = text.trim();
    if text.is_empty() {
        return false;
    }
    if text.contains("://")
        || text.starts_with("about:")
        || text.starts_with("data:")
        || text.starts_with("file:")
    {
        return true;
    }
    if text.contains(char::is_whitespace) {
        return false;
    }
    text.contains('.') || text.eq_ignore_ascii_case("localhost") || text.starts_with("localhost:")
}

fn fetch(query: &str) -> Option<InstantAnswer> {
    let url = format!(
        "{ENDPOINT}?t=min-next&skip_disambig=1&no_redirect=1&format=json&q={}",
        encode_component(query)
    );
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(4)))
        .build()
        .into();
    let body = agent
        .get(&url)
        .header("User-Agent", "Min-Next/0.1")
        .call()
        .ok()?
        .body_mut()
        .read_to_string()
        .ok()?;
    let answer = parse(&body, query);
    match &answer {
        Some(answer) => tracing::debug!("instant answer for {query:?}: {}", answer.title),
        None => tracing::debug!("instant answer for {query:?}: none"),
    }
    answer
}

/// Maps the API response onto Min's default answer format: the abstract when
/// present, otherwise a string `Answer`, otherwise the first related topic.
pub(crate) fn parse(json: &str, query: &str) -> Option<InstantAnswer> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let field = |name: &str| {
        value
            .get(name)
            .and_then(|value| value.as_str())
            .map(clean)
            .filter(|text| !text.is_empty())
    };

    let fallback_url = || {
        format!(
            "https://duckduckgo.com/?q={}",
            encode_component(query.trim())
        )
    };
    let heading = field("Heading");
    let abstract_url = field("AbstractURL");
    let description = field("AbstractText").or_else(|| field("Abstract"));

    let answer = value
        .get("Answer")
        .and_then(|value| value.as_str())
        .map(clean)
        .filter(|text| !text.is_empty());
    if let Some(answer) = answer {
        return Some(InstantAnswer {
            title: short(&answer, 120),
            description: description
                .or_else(|| heading.clone())
                .unwrap_or_else(|| "Instant answer from DuckDuckGo".into()),
            url: abstract_url.unwrap_or_else(fallback_url),
        });
    }

    if let Some(description) = description {
        return Some(InstantAnswer {
            title: heading.unwrap_or_else(|| query.trim().to_string()),
            description: short(&description, 400),
            url: abstract_url.unwrap_or_else(fallback_url),
        });
    }

    related_topic(&value).map(|(title, description, url)| InstantAnswer {
        title,
        description,
        url,
    })
}

fn related_topic(value: &serde_json::Value) -> Option<(String, String, String)> {
    for item in value.get("RelatedTopics")?.as_array()? {
        let Some(text) = item.get("Text").and_then(|value| value.as_str()) else {
            continue;
        };
        let Some(url) = item.get("FirstURL").and_then(|value| value.as_str()) else {
            continue;
        };
        let title = item
            .get("Result")
            .and_then(|value| value.as_str())
            .and_then(anchor_text)
            .unwrap_or_else(|| text.split(" - ").next().unwrap_or(text).to_string());
        let description = text
            .strip_prefix(&title)
            .unwrap_or(text)
            .trim_start_matches([' ', '-', '–', ':'])
            .to_string();
        return Some((clean(&title), clean(&description), wikipedia_url(url)));
    }
    None
}

/// Min rewrites the API's `duckduckgo.com/Entity` links to Wikipedia.
fn wikipedia_url(url: &str) -> String {
    if let Some(entity) = url
        .strip_prefix("https://duckduckgo.com/")
        .or_else(|| url.strip_prefix("http://duckduckgo.com/"))
    {
        let entity = entity.trim_end_matches('/');
        if !entity.is_empty() && !entity.starts_with("?") {
            return format!("https://wikipedia.org/wiki/{entity}");
        }
    }
    url.to_string()
}

fn anchor_text(html: &str) -> Option<String> {
    let open = html.find('>')? + 1;
    let close = html[open..].find('<')? + open;
    Some(html[open..close].to_string())
}

/// Drops `<...>` markup and collapses whitespace, as Min's `removeTags`.
fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_tag = false;
    for ch in text.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn short(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_string();
    }
    let mut out: String = text.chars().take(limit.saturating_sub(1)).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_abstract_answers() {
        let json = r#"{
            "Heading": "Niagara Falls",
            "AbstractText": "Niagara Falls is a group of three waterfalls.",
            "AbstractURL": "https://en.wikipedia.org/wiki/Niagara_Falls",
            "ImageIsLogo": 0
        }"#;
        assert_eq!(
            parse(json, "niagara falls"),
            Some(InstantAnswer {
                title: "Niagara Falls".into(),
                description: "Niagara Falls is a group of three waterfalls.".into(),
                url: "https://en.wikipedia.org/wiki/Niagara_Falls".into(),
            })
        );
    }

    #[test]
    fn parses_string_answers_and_strips_tags() {
        let json = r#"{"Answer": "<b>#ff0000</b>", "Heading": "red"}"#;
        let answer = parse(json, "color red").unwrap();
        assert_eq!(answer.title, "#ff0000");
        assert_eq!(answer.description, "red");
        assert_eq!(answer.url, "https://duckduckgo.com/?q=color%20red");
    }

    #[test]
    fn parses_related_topics_with_wikipedia_links() {
        let json = r#"{"RelatedTopics": [
            {"Result": "<a href=\"https://duckduckgo.com/Niagara_Falls\">Niagara Falls</a>",
             "FirstURL": "https://duckduckgo.com/Niagara_Falls",
             "Text": "Niagara Falls - Three waterfalls on the border."}
        ]}"#;
        let answer = parse(json, "niagara").unwrap();
        assert_eq!(answer.title, "Niagara Falls");
        assert_eq!(answer.description, "Three waterfalls on the border.");
        assert_eq!(answer.url, "https://wikipedia.org/wiki/Niagara_Falls");
    }

    #[test]
    fn ignores_empty_responses() {
        assert_eq!(parse("{}", "toronto"), None);
        assert_eq!(parse(r#"{"RelatedTopics": []}"#, "toronto"), None);
        assert_eq!(parse("not json", "toronto"), None);
    }

    #[test]
    fn url_detection_matches_normalization() {
        assert!(looks_like_url("example.com"));
        assert!(looks_like_url("https://example.com/a b"));
        assert!(looks_like_url("about:blank"));
        assert!(!looks_like_url("niagara falls"));
        assert!(!looks_like_url("weather toronto"));
    }
}
