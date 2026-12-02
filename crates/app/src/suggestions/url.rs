//! Min's address-bar URL parser (`js/util/urlParser.js`, revision `ef39979`).
//!
//! Rules: trim; empty → about:blank; `view-source:` recurses; known schemes are
//! kept; a public-suffix/domain/host/IP is opened as a URL (HTTPS only when the
//! domain is in Min's upgrade list); everything else becomes a search.

use crate::search_engine::SearchEngine;
use std::collections::BTreeSet;
use std::sync::LazyLock;

static HTTPS_TOP_SITES: LazyLock<BTreeSet<String>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../assets/https_top_sites.json")).unwrap_or_default()
});

/// Test helper: the DuckDuckGo default. Production callers pass the engine
/// the user picked to `normalize_with`.
#[cfg(test)]
pub fn normalize(input: &str) -> String {
    normalize_with(input, SearchEngine::DuckDuckGo)
}

pub fn normalize_with(input: &str, engine: SearchEngine) -> String {
    let text = input.trim();
    if text.is_empty() {
        return "about:blank".into();
    }
    if let Some(rest) = text.strip_prefix("view-source:") {
        // Keep the caller's engine: the inner text may be a search, not a URL.
        return format!("view-source:{}", normalize_with(rest, engine));
    }
    if is_url(text) {
        // Min prefers HTTPS over HTTP when the domain is in its upgrade list.
        if let Some(rest) = text.strip_prefix("http://")
            && https_upgradable(&domain_of(rest))
        {
            return format!("https://{rest}");
        }
        return text.into();
    }
    let domain = domain_of(text);
    if valid_domain(&domain) {
        if https_upgradable(&domain) {
            format!("https://{text}")
        } else {
            format!("http://{text}")
        }
    } else {
        engine.search_url(text)
    }
}

/// Min `isPossibleURL`: a scheme URL, or a non-space domain with a real suffix.
pub fn is_possible_url(input: &str) -> bool {
    if is_url(input) {
        return true;
    }
    !input.contains(char::is_whitespace) && valid_domain(&domain_of(input))
}

/// Min `completeSearchbar`: keep an existing URL, otherwise append `.com`.
pub fn complete(input: &str) -> String {
    let text = input.trim();
    if is_possible_url(text) {
        text.to_string()
    } else {
        format!("{text}.com")
    }
}

fn is_url(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    if lower.starts_with("about:") || lower.starts_with("chrome:") || lower.starts_with("data:") {
        return true;
    }
    match text.split_once("://") {
        Some((scheme, _)) => {
            !scheme.is_empty() && scheme.chars().all(|ch| ch.is_ascii_alphanumeric())
        }
        None => false,
    }
}

/// Min's `getDomain`: strip the scheme, path and port; keep IPv6 brackets.
fn domain_of(text: &str) -> String {
    let text = text
        .strip_prefix("http://")
        .or_else(|| text.strip_prefix("https://"))
        .or_else(|| text.strip_prefix("file://"))
        .unwrap_or(text);
    let authority = text.split('/').next().unwrap_or(text);
    let authority = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let host = if authority.starts_with('[') {
        authority
            .find(']')
            .map_or(authority, |end| &authority[..=end])
    } else {
        authority.split(':').next().unwrap_or(authority)
    };
    host.trim_end_matches('.').to_ascii_lowercase()
}

fn valid_domain(domain: &str) -> bool {
    if domain.is_empty() || domain.contains(char::is_whitespace) {
        return false;
    }
    if domain == "localhost" {
        return true;
    }
    if let Some(inner) = domain.strip_prefix('[').and_then(|d| d.strip_suffix(']')) {
        return inner.parse::<std::net::Ipv6Addr>().is_ok();
    }
    if domain.parse::<std::net::Ipv4Addr>().is_ok() {
        return true;
    }
    let Ok(url::Host::Domain(ascii)) = url::Host::parse(domain) else {
        return false;
    };
    // `suffix` also returns the implicit `*` rule for unknown TLDs; only a
    // listed ICANN/private suffix counts as a real domain (Min uses its PSL).
    psl::suffix(ascii.as_bytes())
        .and_then(|suffix| suffix.typ())
        .is_some()
}

fn https_upgradable(domain: &str) -> bool {
    let domain = domain.strip_prefix("www.").unwrap_or(domain);
    HTTPS_TOP_SITES.contains(domain)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn search(text: &str) -> String {
        SearchEngine::DuckDuckGo.search_url(text)
    }

    #[test]
    fn empty_input_is_blank() {
        assert_eq!(normalize(""), "about:blank");
        assert_eq!(normalize("   "), "about:blank");
    }

    #[test]
    fn searches_plain_words_and_unknown_suffixes() {
        assert_eq!(normalize("niagara falls"), search("niagara falls"));
        assert_eq!(normalize("example"), search("example"));
        assert_eq!(normalize("foo.invalidtld"), search("foo.invalidtld"));
    }

    #[test]
    fn opens_known_domains_and_upgrades_https() {
        assert_eq!(normalize("example.com"), "https://example.com");
        assert_eq!(
            normalize("example.com/path?q=1"),
            "https://example.com/path?q=1"
        );
        assert_eq!(normalize("http://example.com/x"), "https://example.com/x");
        assert_eq!(normalize("https://example.com/x"), "https://example.com/x");
        assert_eq!(normalize("baidu.com"), "https://baidu.com");
    }

    #[test]
    fn keeps_http_for_hosts_outside_the_upgrade_list() {
        assert_eq!(normalize("example.org"), "http://example.org");
        assert_eq!(normalize("localhost:3000"), "http://localhost:3000");
        assert_eq!(normalize("127.0.0.1:8791"), "http://127.0.0.1:8791");
        assert_eq!(normalize("[::1]:8080"), "http://[::1]:8080");
        assert_eq!(normalize("http://localhost:3000"), "http://localhost:3000");
    }

    #[test]
    fn completes_searchbar_entries_like_min() {
        assert!(is_possible_url("example.com"));
        assert!(is_possible_url("https://example.com/x"));
        assert!(is_possible_url("localhost:3000"));
        assert!(!is_possible_url("example"));
        assert!(!is_possible_url("niagara falls"));
        assert_eq!(complete("example"), "example.com");
        assert_eq!(complete("example.com"), "example.com");
        assert_eq!(complete("https://example.com/x"), "https://example.com/x");
    }

    #[test]
    fn view_source_keeps_the_selected_engine() {
        assert_eq!(
            normalize_with("view-source:niagara falls", SearchEngine::Google),
            format!(
                "view-source:{}",
                SearchEngine::Google.search_url("niagara falls")
            )
        );
        assert_eq!(
            normalize("view-source:example.com"),
            "view-source:https://example.com"
        );
    }

    #[test]
    fn searches_use_the_selected_engine() {
        assert_eq!(
            normalize_with("niagara falls", SearchEngine::Google),
            "https://www.google.com/search?q=niagara+falls"
        );
        assert_eq!(
            normalize_with("niagara falls", SearchEngine::Baidu),
            "https://www.baidu.com/s?wd=niagara+falls"
        );
    }

    #[test]
    fn keeps_schemes_and_recurses_view_source() {
        assert_eq!(normalize("about:blank"), "about:blank");
        assert_eq!(normalize("file:///tmp/x"), "file:///tmp/x");
        assert_eq!(
            normalize("view-source:example.com"),
            "view-source:https://example.com"
        );
    }
}
