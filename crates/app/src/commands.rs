//! UI-to-engine command types and queue.

use browser_engine::TabId;

/// UI -> engine commands. Tabs live in the UI; the engine only hosts the active tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DownloadAction {
    Pause,
    Resume,
    Cancel,
}

pub(crate) enum Command {
    Activate {
        tab: TabId,
    },
    Navigate {
        tab: TabId,
        url: String,
    },
    Back {
        tab: TabId,
    },
    Forward {
        tab: TabId,
    },
    Reload {
        tab: TabId,
    },
    ReloadIgnoringCache {
        tab: TabId,
    },
    Stop {
        tab: TabId,
    },
    Find {
        tab: TabId,
        query: String,
        forward: bool,
        find_next: bool,
    },
    StopFind {
        tab: TabId,
        keep_selection: bool,
    },
    Zoom {
        tab: TabId,
        level: f64,
    },
    SetPageFocus {
        tab: TabId,
        focused: bool,
    },
    ExecuteScript {
        tab: TabId,
        code: String,
    },
    Close {
        tab: TabId,
    },
    ControlDownload {
        file: String,
        action: DownloadAction,
    },
}

/// UI → engine commands. Pushing wakes the host loop, so a command is applied
/// even when the window is idle and no frame is scheduled.
pub(crate) struct CommandQueue {
    commands: std::cell::RefCell<Vec<Command>>,
    wake: futures::channel::mpsc::UnboundedSender<()>,
}

impl CommandQueue {
    pub(crate) fn new(wake: futures::channel::mpsc::UnboundedSender<()>) -> Self {
        Self {
            commands: std::cell::RefCell::new(Vec::new()),
            wake,
        }
    }

    pub(crate) fn push(&self, command: Command) {
        self.commands.borrow_mut().push(command);
        let _ = self.wake.unbounded_send(());
    }

    pub(crate) fn take(&self) -> Vec<Command> {
        std::mem::take(&mut *self.commands.borrow_mut())
    }
}
