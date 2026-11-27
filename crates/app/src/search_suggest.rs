//! Address-bar suggestion list construction (Min's plugin order).
//!
//! Shared by rendering and keyboard selection: `!history`/bang panels are
//! handled before this list, so only the regular plugins live here.

use crate::Shell;
use crate::suggestions::*;

impl Shell {
    /// Min's plugin order for the suggestion list (calculator → places →
    /// search suggestions → bangs); shared by rendering and keyboard selection.
    pub(crate) fn suggestions_for(&self, query: &str) -> Vec<Suggestion> {
        let empty = query.is_empty();
        // A recognized `!phrase` suppresses the "search the web" row; Min's
        // bangs section owns the results for those inputs.
        let bang_mode = resolve_bang(query, &self.custom_bangs).is_some();

        let open_tabs: Vec<Suggestion> = self
            .tabs()
            .iter()
            .filter(|tab| !tab.private && !tab.url.is_empty() && tab.url != "about:blank")
            .map(|tab| Suggestion {
                title: tab.title.clone(),
                url: tab.url.clone(),
                kind: SuggestionKind::OpenTab,
            })
            .collect();
        let calculator_plugin = CalculatorPlugin;
        let history_plugin = HistoryPlugin {
            storage: self.storage.as_ref(),
        };
        let bookmark_plugin = BookmarkPlugin {
            storage: self.storage.as_ref(),
        };
        let tabs_plugin = OpenTabsPlugin { tabs: &open_tabs };
        let top_sites_plugin = TopSitesPlugin {
            sites: &self.new_tab_sites,
        };
        let bang_plugin = BangPlugin;
        let custom_bang_plugin = CustomBangPlugin {
            custom: &self.custom_bangs,
        };
        let search_plugin = SearchPlugin {
            engine: self.search_engine,
        };
        let plugins: Vec<&dyn SuggestionPlugin> = vec![
            &calculator_plugin,
            &history_plugin,
            &bookmark_plugin,
            &top_sites_plugin,
            &tabs_plugin,
            &bang_plugin,
            &custom_bang_plugin,
        ];
        let limit = if empty { 5 } else { 6 };
        let mut results = collect(&plugins, query, limit);
        if !bang_mode {
            // Min shows remote completions only while the other plugins have
            // produced at most three rows.
            if results.len() <= 3 {
                for text in self.current_remote_suggestions(query).iter().take(3) {
                    let url = crate::suggestions::normalize_with(text, self.search_engine);
                    if results.iter().any(|existing| existing.url == url) {
                        continue;
                    }
                    results.push(Suggestion {
                        title: text.clone(),
                        url,
                        kind: SuggestionKind::Search,
                    });
                }
            }
            results.extend(search_plugin.suggestions(query, 1));
            results.truncate(limit);
        }
        results
    }
}
