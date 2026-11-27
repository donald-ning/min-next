//! Min's search-engine setting (`js/util/searchEngine.js`).
//!
//! DuckDuckGo-only features (instant answers, remote completions) stay gated on
//! the selected engine.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SearchEngine {
    DuckDuckGo,
    Google,
    Bing,
    Baidu,
}

impl SearchEngine {
    pub(crate) const ALL: [Self; 4] = [Self::DuckDuckGo, Self::Google, Self::Bing, Self::Baidu];

    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::DuckDuckGo => "duckduckgo",
            Self::Google => "google",
            Self::Bing => "bing",
            Self::Baidu => "baidu",
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::DuckDuckGo => "DuckDuckGo",
            Self::Google => "Google",
            Self::Bing => "Bing",
            Self::Baidu => "Baidu",
        }
    }

    pub(crate) fn from_setting(value: &str) -> Self {
        match value {
            "google" => Self::Google,
            "bing" => Self::Bing,
            "baidu" => Self::Baidu,
            _ => Self::DuckDuckGo,
        }
    }

    pub(crate) fn search_url(self, query: &str) -> String {
        let prefix = match self {
            Self::DuckDuckGo => "https://duckduckgo.com/?q=",
            Self::Google => "https://www.google.com/search?q=",
            Self::Bing => "https://www.bing.com/search?q=",
            Self::Baidu => "https://www.baidu.com/s?wd=",
        };
        format!("{prefix}{}", crate::suggestions::encode_query(query))
    }

    pub(crate) fn supports_duckduckgo_features(self) -> bool {
        self == Self::DuckDuckGo
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setting_ids_round_trip() {
        for engine in SearchEngine::ALL {
            assert_eq!(SearchEngine::from_setting(engine.id()), engine);
        }
        assert_eq!(
            SearchEngine::from_setting("unknown"),
            SearchEngine::DuckDuckGo
        );
    }

    #[test]
    fn search_urls_match_min_engines() {
        let query = "niagara falls";
        assert_eq!(
            SearchEngine::DuckDuckGo.search_url(query),
            "https://duckduckgo.com/?q=niagara+falls"
        );
        assert_eq!(
            SearchEngine::Google.search_url(query),
            "https://www.google.com/search?q=niagara+falls"
        );
        assert_eq!(
            SearchEngine::Bing.search_url(query),
            "https://www.bing.com/search?q=niagara+falls"
        );
        assert_eq!(
            SearchEngine::Baidu.search_url(query),
            "https://www.baidu.com/s?wd=niagara+falls"
        );
    }
}
