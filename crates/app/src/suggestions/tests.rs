//! Suggestion plugin, bang, places and calculator unit tests.

use super::calculator::evaluate_expression;
use super::places::relative_date;
use super::*;
use std::collections::BTreeMap;
use storage::Storage;

fn open_tab(url: &str, title: &str) -> Suggestion {
    Suggestion {
        title: title.into(),
        url: url.into(),
        kind: SuggestionKind::OpenTab,
    }
}

#[test]
fn top_sites_lead_an_empty_query() {
    let storage = Storage::open_in_memory().unwrap();
    for _ in 0..3 {
        storage
            .record_visit("https://niagarafallstourism.com/", "Niagara Falls Canada")
            .unwrap();
    }
    storage
        .record_visit("https://example.com/", "Example Domain")
        .unwrap();
    let sites = storage.top_sites(5).unwrap();
    let tabs = vec![open_tab("https://example.com/", "Example Domain")];
    let top = TopSitesPlugin { sites: &sites };
    let open = OpenTabsPlugin { tabs: &tabs };
    let plugins: [&dyn SuggestionPlugin; 2] = [&top, &open];
    let results = collect(&plugins, "", 3);

    assert_eq!(results[0].kind, SuggestionKind::TopSite);
    assert!(results[0].url.ends_with("niagarafallstourism.com/"));
    assert!(results.iter().any(|s| s.kind == SuggestionKind::TopSite));
}

#[test]
fn search_plugin_uses_the_selected_engine() {
    let google = SearchPlugin {
        engine: crate::search_engine::SearchEngine::Google,
    };
    let rows = google.suggestions("niagara falls", 1);
    assert_eq!(rows[0].url, "https://www.google.com/search?q=niagara+falls");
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
    let plugins: [&dyn SuggestionPlugin; 3] = [
        &history,
        &open,
        &SearchPlugin {
            engine: crate::search_engine::SearchEngine::DuckDuckGo,
        },
    ];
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
        .add_bookmark("https://niagara.example/", "Niagara Bookmark", &[])
        .unwrap();
    let history = HistoryPlugin {
        storage: Some(&storage),
    };
    let bookmarks = BookmarkPlugin {
        storage: Some(&storage),
    };
    let plugins: [&dyn SuggestionPlugin; 3] = [
        &history,
        &bookmarks,
        &SearchPlugin {
            engine: crate::search_engine::SearchEngine::DuckDuckGo,
        },
    ];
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
fn resolves_task_command_bangs_with_arguments() {
    let custom: Vec<CustomBang> = Vec::new();
    assert_eq!(
        resolve_bang("!task", &custom),
        Some(BangResolution::RunArg(
            BangCommand::SwitchTask,
            String::new()
        ))
    );
    assert_eq!(
        resolve_bang("!task  work notes ", &custom),
        Some(BangResolution::RunArg(
            BangCommand::SwitchTask,
            "work notes".into()
        ))
    );
    assert_eq!(
        resolve_bang("!movetotask reading", &custom),
        Some(BangResolution::RunArg(
            BangCommand::MoveToTask,
            "reading".into()
        ))
    );
    assert_eq!(
        resolve_bang("!closetask 2", &custom),
        Some(BangResolution::RunArg(BangCommand::CloseTask, "2".into()))
    );
    assert_eq!(
        resolve_bang("!nametask Deep Work", &custom),
        Some(BangResolution::RunArg(
            BangCommand::NameTask,
            "Deep Work".into()
        ))
    );
}

#[test]
fn task_bangs_fill_the_editor_in_autocomplete() {
    let custom: Vec<CustomBang> = Vec::new();
    let counts = BTreeMap::new();
    let rows = bang_autocomplete("!task", &custom, &counts, 8);
    assert!(rows.iter().any(|row| row.phrase == "!task"
        && row.title == "Switch Task"
        && row.action == BangMatchAction::Fill));
    let rows = bang_autocomplete("!move", &custom, &counts, 8);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].phrase, "!movetotask");
    assert_eq!(rows[0].action, BangMatchAction::Fill);
}

#[test]
fn empty_query_has_no_search_row() {
    let tabs = vec![open_tab("https://a.example/", "A")];
    let open = OpenTabsPlugin { tabs: &tabs };
    let plugins: [&dyn SuggestionPlugin; 2] = [
        &open,
        &SearchPlugin {
            engine: crate::search_engine::SearchEngine::DuckDuckGo,
        },
    ];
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

    storage
        .add_bookmark("https://a.example/", "Alpha", &[])
        .unwrap();
    let bookmarks = place_rows(PlaceView::Bookmarks, &storage, "", 10, now);
    assert_eq!(bookmarks[0].heading.as_deref(), Some("Just now"));
    assert_eq!(bookmarks[1].url, "https://a.example/");
}

#[test]
fn bookmark_view_filters_and_strips_tags() {
    let storage = Storage::open_in_memory().unwrap();
    storage
        .add_bookmark("https://a.example/", "Alpha", &["reading".into()])
        .unwrap();
    storage
        .add_bookmark("https://b.example/", "Beta", &["work".into()])
        .unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;

    let rows = place_rows(PlaceView::Bookmarks, &storage, "#read", 10, now);
    let entries: Vec<_> = rows.iter().filter(|row| row.heading.is_none()).collect();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].url, "https://a.example/");
    assert_eq!(entries[0].tags, vec!["reading".to_string()]);

    let rows = place_rows(PlaceView::Bookmarks, &storage, "beta", 10, now);
    let entries: Vec<_> = rows.iter().filter(|row| row.heading.is_none()).collect();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].title, "Beta");
}

#[test]
fn parses_tag_filters_and_arguments() {
    assert_eq!(
        parse_tag_filter("alpha #read #work"),
        (
            "alpha".to_string(),
            vec!["read".to_string(), "work".to_string()]
        )
    );
    assert_eq!(
        parse_tag_filter("#A #a #b"),
        (String::new(), vec!["A".to_string(), "b".to_string()])
    );
    assert_eq!(
        parse_tags("tag1 #tag2 tag1"),
        vec!["tag1".to_string(), "tag2".to_string()]
    );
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

#[test]
fn place_selection_skips_headings_and_wraps() {
    let row = |heading: Option<&str>, title: &str, url: &str| PlaceRow {
        heading: heading.map(str::to_string),
        title: title.into(),
        url: url.into(),
        tags: Vec::new(),
    };
    let rows = vec![
        row(Some("Today"), "", ""),
        row(None, "A", "https://a.example/"),
        row(Some("Yesterday"), "", ""),
        row(None, "B", "https://b.example/"),
    ];

    assert_eq!(next_place_row(&rows, None, 1), Some(1));
    assert_eq!(next_place_row(&rows, None, -1), Some(3));
    assert_eq!(next_place_row(&rows, Some(1), 1), Some(3));
    assert_eq!(next_place_row(&rows, Some(3), 1), Some(1));
    assert_eq!(next_place_row(&rows, Some(1), -1), Some(3));
    assert_eq!(next_place_row(&[], None, 1), None);
}
