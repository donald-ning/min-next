//! Storage unit tests.

use super::schema::SCHEMA_V1;
use super::*;

#[test]
fn records_and_upserts_visits() {
    let storage = Storage::open_in_memory().unwrap();
    storage
        .record_visit("https://example.com/", "Example")
        .unwrap();
    storage
        .record_visit("https://example.com/", "Example Domain")
        .unwrap();
    storage.record_visit("about:blank", "").unwrap();

    assert_eq!(storage.visit_count().unwrap(), 1);
    let recent = storage.recent(5).unwrap();
    assert_eq!(recent[0].title, "Example Domain");

    // The update trigger must keep the FTS index in sync with new titles.
    let by_title = storage.suggest("domain", 5).unwrap();
    assert_eq!(by_title.len(), 1);
    assert_eq!(by_title[0].title, "Example Domain");
}

#[test]
fn top_sites_rank_by_visit_count() {
    let storage = Storage::open_in_memory().unwrap();
    storage.record_visit("https://a.example/", "A").unwrap();
    storage.record_visit("https://b.example/", "B").unwrap();
    storage.record_visit("https://b.example/", "B").unwrap();
    storage.record_visit("https://c.example/", "C").unwrap();

    let sites = storage.top_sites(2).unwrap();
    assert_eq!(sites.len(), 2);
    assert_eq!(sites[0].url, "https://b.example/");
    // One visit each for a and c; the newer row wins the tie.
    assert_eq!(sites[1].title, "C");
}

#[test]
fn suggests_prefix_before_contains() {
    let storage = Storage::open_in_memory().unwrap();
    storage
        .record_visit(
            "https://niagarafallsstatepark.com/",
            "Niagara Falls State Park",
        )
        .unwrap();
    storage
        .record_visit("https://niagarafallstourism.com/", "Niagara Falls Canada")
        .unwrap();
    storage
        .record_visit("https://example.com/niagara", "Example")
        .unwrap();

    let matches = storage.suggest("niagara", 10).unwrap();
    assert_eq!(matches.len(), 3);
    assert!(matches[0].url.starts_with("https://niagara"));
    assert!(matches[1].url.starts_with("https://niagara"));
    assert_eq!(matches[2].url, "https://example.com/niagara");
}

#[test]
fn empty_query_returns_recent_pages() {
    let storage = Storage::open_in_memory().unwrap();
    storage.record_visit("https://a.example/", "A").unwrap();
    storage.record_visit("https://b.example/", "B").unwrap();

    let recent = storage.suggest("  ", 1).unwrap();
    assert_eq!(recent.len(), 1);
    assert_eq!(recent[0].url, "https://b.example/");
}

#[test]
fn fts_matches_token_prefixes() {
    let storage = Storage::open_in_memory().unwrap();
    storage
        .record_visit("https://niagarafallstourism.com/", "Niagara Falls Canada")
        .unwrap();
    storage
        .record_visit("https://example.com/", "Example Domain")
        .unwrap();

    let matches = storage.suggest("niagarafall", 5).unwrap();
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].url, "https://niagarafallstourism.com/");

    // Punctuation-only input must not produce an FTS syntax error.
    assert!(storage.suggest("\"(", 5).is_ok());
}

#[test]
fn migrates_v1_database_and_rebuilds_fts() {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("min-next-storage-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{stamp}.db"));
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(SCHEMA_V1).unwrap();
        conn.execute(
            "INSERT INTO history (url, title, visited_at, visit_count) VALUES ('https://niagara.example/', 'Old', 1, 1)",
            [],
        )
        .unwrap();
        conn.pragma_update(None, "user_version", 1).unwrap();
    }

    let storage = Storage::open(&path).unwrap();
    let version: i32 = storage
        .conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, SCHEMA_VERSION);
    let matches = storage.suggest("niagara", 5).unwrap();
    assert_eq!(matches.len(), 1);
    drop(storage);
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_dir(&dir);
}

#[test]
fn workspace_roundtrips() {
    let mut storage = Storage::open_in_memory().unwrap();
    let workspace = Workspace {
        tasks: vec![
            WorkspaceTask {
                id: 1,
                name: "Task 1".into(),
                tabs: vec![
                    WorkspaceTab {
                        id: 1,
                        url: "https://example.com/".into(),
                        title: "Example Domain".into(),
                        private: false,
                        last_activity: 1_700_000_010,
                    },
                    WorkspaceTab {
                        id: 2,
                        url: "https://niagara.example/".into(),
                        title: "Niagara".into(),
                        private: true,
                        last_activity: 1_700_000_020,
                    },
                ],
                active_tab_id: Some(2),
                collapsed: false,
                created_at: 1_700_000_000,
                closed: vec![ClosedTab {
                    url: "https://closed.example/".into(),
                    title: "Closed".into(),
                }],
            },
            WorkspaceTask {
                id: 2,
                name: "Task 2".into(),
                tabs: vec![WorkspaceTab {
                    id: 3,
                    url: String::new(),
                    title: "New Tab".into(),
                    private: false,
                    last_activity: 1_700_000_030,
                }],
                active_tab_id: None,
                collapsed: true,
                created_at: 1_700_000_100,
                closed: Vec::new(),
            },
        ],
        selected_task_id: Some(2),
    };
    storage.save_workspace(&workspace).unwrap();

    let loaded = storage.load_workspace().unwrap().unwrap();
    assert_eq!(loaded, workspace);
}

#[test]
fn workspace_save_replaces_previous() {
    let mut storage = Storage::open_in_memory().unwrap();
    let mut workspace = Workspace::default();
    workspace.tasks.push(WorkspaceTask {
        id: 1,
        name: "One".into(),
        tabs: vec![WorkspaceTab {
            id: 1,
            url: "https://a.example/".into(),
            title: "A".into(),
            private: false,
            last_activity: 1_700_000_040,
        }],
        active_tab_id: Some(1),
        collapsed: false,
        created_at: 0,
        closed: Vec::new(),
    });
    workspace.selected_task_id = Some(1);
    storage.save_workspace(&workspace).unwrap();

    workspace.tasks[0].tabs.push(WorkspaceTab {
        id: 2,
        url: "https://b.example/".into(),
        title: "B".into(),
        private: false,
        last_activity: 1_700_000_050,
    });
    storage.save_workspace(&workspace).unwrap();

    let loaded = storage.load_workspace().unwrap().unwrap();
    assert_eq!(loaded.tasks.len(), 1);
    assert_eq!(loaded.tasks[0].tabs.len(), 2);
    assert_eq!(loaded.selected_task_id, Some(1));
}

#[test]
fn workspace_save_drops_removed_rows() {
    fn tab(id: u64, url: &str) -> WorkspaceTab {
        WorkspaceTab {
            id,
            url: url.into(),
            title: url.into(),
            private: false,
            last_activity: 0,
        }
    }
    let mut storage = Storage::open_in_memory().unwrap();
    let mut workspace = Workspace {
        tasks: vec![
            WorkspaceTask {
                id: 1,
                name: "One".into(),
                tabs: vec![tab(1, "https://a.example/"), tab(2, "https://b.example/")],
                active_tab_id: Some(2),
                collapsed: false,
                created_at: 1,
                closed: Vec::new(),
            },
            WorkspaceTask {
                id: 2,
                name: "Two".into(),
                tabs: vec![tab(3, "https://c.example/")],
                active_tab_id: Some(3),
                collapsed: false,
                created_at: 2,
                closed: Vec::new(),
            },
        ],
        selected_task_id: Some(2),
    };
    storage.save_workspace(&workspace).unwrap();

    workspace.tasks.truncate(1);
    workspace.tasks[0].name = "Renamed".into();
    workspace.tasks[0].tabs.truncate(1);
    workspace.tasks[0].active_tab_id = Some(1);
    workspace.selected_task_id = Some(1);
    storage.save_workspace(&workspace).unwrap();

    assert_eq!(storage.load_workspace().unwrap().unwrap(), workspace);
}

#[test]
fn settings_and_history_clearing() {
    let storage = Storage::open_in_memory().unwrap();
    assert_eq!(storage.get_setting("record_history").unwrap(), None);
    storage.set_setting("record_history", "false").unwrap();
    assert_eq!(
        storage.get_setting("record_history").unwrap().as_deref(),
        Some("false")
    );

    storage
        .record_visit("https://example.com/", "Example")
        .unwrap();
    assert_eq!(storage.visit_count().unwrap(), 1);
    let cleared = storage.clear_history().unwrap();
    assert_eq!(cleared, 1);
    assert_eq!(storage.visit_count().unwrap(), 0);
    assert!(storage.suggest("example", 5).unwrap().is_empty());
}

#[test]
fn bookmarks_add_remove_and_suggest() {
    let storage = Storage::open_in_memory().unwrap();
    storage
        .add_bookmark(
            "https://niagarafallstourism.com/",
            "Niagara Falls Canada",
            &[],
        )
        .unwrap();
    storage
        .add_bookmark("https://example.com/", "Example Domain", &[])
        .unwrap();
    storage
        .add_bookmark(
            "https://niagarafallstourism.com/",
            "Niagara Falls (updated)",
            &[],
        )
        .unwrap();

    assert!(
        storage
            .is_bookmarked("https://niagarafallstourism.com/")
            .unwrap()
    );
    assert!(!storage.is_bookmarked("https://missing.example/").unwrap());

    let matches = storage.suggest_bookmarks("niagara", 5).unwrap();
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].title, "Niagara Falls (updated)");

    let recent = storage.suggest_bookmarks("", 1).unwrap();
    assert_eq!(recent.len(), 1);

    assert!(storage.remove_bookmark("https://example.com/").unwrap());
    assert!(!storage.remove_bookmark("https://example.com/").unwrap());
}

#[test]
fn history_view_lists_newest_and_removes() {
    let storage = Storage::open_in_memory().unwrap();
    storage.record_visit("https://a.example/", "Alpha").unwrap();
    storage.record_visit("https://b.example/", "Beta").unwrap();

    let all = storage.list_history("", 10).unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].url, "https://b.example/");
    assert!(all[0].visited_at > 0);

    let filtered = storage.list_history("alp", 10).unwrap();
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].title, "Alpha");

    assert!(storage.remove_history("https://b.example/").unwrap());
    assert!(!storage.remove_history("https://b.example/").unwrap());
    assert_eq!(storage.list_history("", 10).unwrap().len(), 1);
    // The delete trigger keeps FTS in sync.
    assert!(storage.suggest("beta", 5).unwrap().is_empty());
}

#[test]
fn bookmark_view_lists_newest_first() {
    let storage = Storage::open_in_memory().unwrap();
    storage
        .add_bookmark("https://a.example/", "Alpha", &[])
        .unwrap();
    storage
        .add_bookmark("https://b.example/", "Beta", &[])
        .unwrap();

    let all = storage.list_bookmarks("", &[], 10).unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].url, "https://b.example/");
    assert!(all[0].created_at > 0);

    let filtered = storage.list_bookmarks("alpha", &[], 10).unwrap();
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].url, "https://a.example/");
}

/// Tag filtering used to run over a fixed "recent" candidate window, so a
/// matching bookmark older than that window disappeared. The tagged row here
/// is the oldest of 601, well outside the old 500-row window.
#[test]
fn tag_filter_finds_matches_outside_the_recent_window() {
    let storage = Storage::open_in_memory().unwrap();
    storage
        .add_bookmark("https://old.example/", "Old", &["deep".into()])
        .unwrap();
    for index in 0..600 {
        storage
            .add_bookmark(
                &format!("https://new{index}.example/"),
                &format!("New {index}"),
                &[],
            )
            .unwrap();
    }

    let found = storage.list_bookmarks("", &["deep".into()], 10).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].url, "https://old.example/");
}

#[test]
fn bookmark_tags_merge_filter_and_rank() {
    let storage = Storage::open_in_memory().unwrap();
    storage
        .add_bookmark("https://a.example/", "Alpha", &["reading".into()])
        .unwrap();
    storage
        .add_bookmark(
            "https://b.example/",
            "Beta",
            &["work".into(), "reading".into()],
        )
        .unwrap();
    // A second add merges tags instead of replacing them.
    storage
        .add_bookmark("https://a.example/", "Alpha again", &["later".into()])
        .unwrap();
    let alpha = storage.bookmark("https://a.example/").unwrap().unwrap();
    assert_eq!(alpha.tags, vec!["reading".to_string(), "later".to_string()]);

    let read = storage.list_bookmarks("", &["read".into()], 10).unwrap();
    assert_eq!(read.len(), 2, "prefix matches reading");
    let beta_work = storage
        .list_bookmarks("beta", &["work".into()], 10)
        .unwrap();
    assert_eq!(beta_work.len(), 1);
    assert!(
        storage
            .list_bookmarks("", &["work".into(), "later".into()], 10)
            .unwrap()
            .is_empty(),
        "every filter must match"
    );

    storage
        .set_bookmark_tags("https://a.example/", &["solo".into(), "SOlo".into()])
        .unwrap();
    let alpha = storage.bookmark("https://a.example/").unwrap().unwrap();
    assert_eq!(alpha.tags, vec!["solo".to_string()]);

    let ranked = storage.all_tags().unwrap();
    assert_eq!(ranked.len(), 3);
    assert_eq!(ranked[0], ("reading".to_string(), 1));
    assert!(
        ranked
            .iter()
            .any(|(name, count)| name == "work" && *count == 1)
    );
}

#[test]
fn tags_can_be_renamed_and_deleted_as_a_group() {
    let storage = Storage::open_in_memory().unwrap();
    storage
        .add_bookmark("https://a.example/", "A", &["work".into(), "read".into()])
        .unwrap();
    storage
        .add_bookmark("https://b.example/", "B", &["Work".into()])
        .unwrap();

    assert_eq!(storage.rename_tag("work", "job").unwrap(), 2);
    let tags = storage.all_tags().unwrap();
    assert!(
        tags.iter()
            .any(|(tag, count)| tag.eq_ignore_ascii_case("job") && *count == 2)
    );
    assert!(!tags.iter().any(|(tag, _)| tag.eq_ignore_ascii_case("work")));

    assert_eq!(storage.delete_tag("job").unwrap(), 2);
    let tags = storage.all_tags().unwrap();
    assert!(!tags.iter().any(|(tag, _)| tag.eq_ignore_ascii_case("job")));
    assert!(tags.iter().any(|(tag, _)| tag.eq_ignore_ascii_case("read")));
}

#[test]
fn passwords_save_list_and_remove() {
    let storage = Storage::open_in_memory().unwrap();
    storage.save_password("https://a.example", "alice").unwrap();
    storage.save_password("https://a.example", "bob").unwrap();
    storage.save_password("https://a.example", "alice").unwrap();
    let all = storage.list_passwords().unwrap();
    assert_eq!(all.len(), 2, "same origin+username is unique");
    assert_eq!(
        storage
            .password_usernames("https://a.example")
            .unwrap()
            .len(),
        2
    );
    assert!(
        storage
            .password_usernames("https://missing.example")
            .unwrap()
            .is_empty()
    );
    assert!(
        storage
            .remove_password("https://a.example", "alice")
            .unwrap()
    );
    assert!(
        !storage
            .remove_password("https://a.example", "alice")
            .unwrap()
    );
}

#[test]
fn migrates_v8_database_with_passwords_table() {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("min-next-pass-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{stamp}.db"));
    let storage = Storage::open(&path).unwrap();
    drop(storage);
    {
        let conn = Connection::open(&path).unwrap();
        // Rebuild the v8 shape: no password table, no tab activity column.
        conn.execute_batch(
            "DROP TABLE passwords;
             ALTER TABLE tabs DROP COLUMN last_activity;
             PRAGMA user_version = 8;",
        )
        .unwrap();
    }
    let storage = Storage::open(&path).unwrap();
    storage.save_password("https://a.example", "alice").unwrap();
    assert_eq!(storage.list_passwords().unwrap().len(), 1);
    let version: i32 = storage
        .conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, SCHEMA_VERSION);
    drop(storage);
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_dir(&dir);
}

#[test]
fn migrates_v3_database_with_tab_activity() {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("min-next-activity-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{stamp}.db"));
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(super::schema::SCHEMA_V3).unwrap();
        conn.execute(
            "INSERT INTO tasks (id, name, position, active_tab_id) VALUES (1, 'Old', 0, 1)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO tabs (id, task_id, url, title, position) VALUES (1, 1, 'https://a.example/', 'A', 0)",
            [],
        )
        .unwrap();
        conn.pragma_update(None, "user_version", 3).unwrap();
    }

    let storage = Storage::open(&path).unwrap();
    let version: i32 = storage
        .conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, SCHEMA_VERSION);
    let workspace = storage.load_workspace().unwrap().unwrap();
    assert_eq!(workspace.tasks[0].tabs[0].last_activity, 0);
    drop(storage);
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_dir(&dir);
}

#[test]
fn migrates_v7_database_with_bookmark_tags() {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("min-next-tags-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{stamp}.db"));
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(super::schema::SCHEMA_V5).unwrap();
        // v7 also has the task/tab tables that later migrations touch.
        conn.execute_batch(super::schema::SCHEMA_V3).unwrap();
        conn.execute(
            "INSERT INTO bookmarks (url, title, created_at) VALUES ('https://a.example/', 'A', 1)",
            [],
        )
        .unwrap();
        conn.pragma_update(None, "user_version", 7).unwrap();
    }

    let storage = Storage::open(&path).unwrap();
    let version: i32 = storage
        .conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, SCHEMA_VERSION);
    let bookmark = storage.bookmark("https://a.example/").unwrap().unwrap();
    assert!(bookmark.tags.is_empty());
    storage
        .set_bookmark_tags("https://a.example/", &["x".into()])
        .unwrap();
    assert_eq!(
        storage
            .bookmark("https://a.example/")
            .unwrap()
            .unwrap()
            .tags,
        vec!["x".to_string()]
    );
    drop(storage);
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_dir(&dir);
}

#[test]
fn empty_workspace_loads_as_none() {
    let storage = Storage::open_in_memory().unwrap();
    assert_eq!(storage.load_workspace().unwrap(), None);
}

#[test]
fn like_wildcards_are_escaped() {
    let storage = Storage::open_in_memory().unwrap();
    storage
        .record_visit("https://example.com/100%", "Percent")
        .unwrap();
    storage
        .record_visit("https://example.com/plain", "Plain")
        .unwrap();

    let matches = storage.suggest("100%", 10).unwrap();
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].url, "https://example.com/100%");
}
