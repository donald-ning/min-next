//! Workspace serialization and timed refresh predicates.

use crate::Shell;
use storage::{ClosedTab, Workspace, WorkspaceTab, WorkspaceTask};

impl Shell {
    /// Reuses `signature_buf`: this runs twice a second, but only allocates on
    /// growth, not per call.
    pub(crate) fn workspace_signature(&mut self) {
        use std::fmt::Write as _;

        let mut signature = std::mem::take(&mut self.signature_buf);
        signature.clear();
        let _ = write!(signature, "{};", self.tasks[self.selected].id);
        for task in &self.tasks {
            let _ = write!(
                signature,
                "{}:{}:{}:{}|",
                task.id, task.name, task.tabs[task.active].id, task.collapsed
            );
            for tab in &task.tabs {
                let _ = write!(
                    signature,
                    "{}:{}:{}:{}:{}|",
                    tab.id, tab.url, tab.title, tab.private, tab.last_activity
                );
            }
            for (url, title) in &task.closed {
                let _ = write!(signature, "closed:{url}:{title}|");
            }
            signature.push('#');
        }
        self.signature_buf = signature;
    }

    /// Drops cached place rows after any history/bookmark mutation.
    pub(crate) fn invalidate_places(&mut self) {
        self.places_revision = self.places_revision.wrapping_add(1);
        self.refresh_bookmark_urls();
    }

    /// Reloads the bookmarked-URL set used by the tab strip and place rows.
    pub(crate) fn refresh_bookmark_urls(&mut self) {
        self.bookmark_urls = self
            .storage
            .as_ref()
            .and_then(|storage| storage.list_bookmarks("", &[], usize::MAX).ok())
            .map(|rows| rows.into_iter().map(|bookmark| bookmark.url).collect())
            .unwrap_or_default();
    }

    /// Shortest wait before a timed UI state expires: zoom pill, download
    /// auto-hide, tab fade. The host loop sleeps for the smallest of these.
    pub(crate) fn next_wait(&self) -> Option<std::time::Duration> {
        let zoom = self.zoom_hint.map(|(_, shown)| {
            std::time::Duration::from_millis(crate::types::ZOOM_HINT_MS)
                .saturating_sub(shown.elapsed())
        });
        let downloads = if self.downloads_open && self.active_downloads() == 0 {
            self.last_download_completed.map(|done| {
                std::time::Duration::from_secs(crate::downloads::DOWNLOAD_AUTO_HIDE_SECS)
                    .saturating_sub(done.elapsed())
            })
        } else {
            None
        };
        // Only refresh while a background tab can still fade: once every
        // non-active tab is faded, no timed wake-up is needed.
        let now = crate::types::now_epoch();
        let fade = self
            .tabs()
            .iter()
            .enumerate()
            .any(|(index, tab)| {
                index != self.active_index()
                    && tab.last_activity > 0
                    && !crate::min_rules::tab_faded(false, tab.last_activity, now)
            })
            .then(|| {
                std::time::Duration::from_millis(7500).saturating_sub(self.fade_tick.elapsed())
            });
        let status = self.bookmark_status.as_ref().map(|(_, shown)| {
            std::time::Duration::from_millis(crate::bookmarks::BOOKMARK_STATUS_MS)
                .saturating_sub(shown.elapsed())
        });
        [zoom, downloads, fade, status].into_iter().flatten().min()
    }

    /// Writes the task workspace when the structure, URLs or titles changed.
    pub(crate) fn persist_if_changed(&mut self) {
        if self.storage.is_none() {
            return;
        }
        self.workspace_signature();
        if self.persisted_signature.as_deref() == Some(self.signature_buf.as_str()) {
            return;
        }
        let workspace = Workspace {
            tasks: self
                .tasks
                .iter()
                .map(|task| WorkspaceTask {
                    id: task.id,
                    name: task.name.clone(),
                    tabs: task
                        .tabs
                        .iter()
                        .map(|tab| WorkspaceTab {
                            id: tab.id,
                            url: tab.url.clone(),
                            title: tab.title.clone(),
                            private: tab.private,
                            last_activity: tab.last_activity,
                        })
                        .collect(),
                    active_tab_id: Some(task.tabs[task.active].id),
                    collapsed: task.collapsed,
                    created_at: task.created_at,
                    closed: task
                        .closed
                        .iter()
                        .map(|(url, title)| ClosedTab {
                            url: url.clone(),
                            title: title.clone(),
                        })
                        .collect(),
                })
                .collect(),
            selected_task_id: Some(self.tasks[self.selected].id),
        };
        if let Some(storage) = self.storage.as_mut() {
            match storage.save_workspace(&workspace) {
                Ok(()) => self.persisted_signature = Some(self.signature_buf.clone()),
                Err(error) => tracing::debug!("workspace save: {error}"),
            }
        }
    }
}
