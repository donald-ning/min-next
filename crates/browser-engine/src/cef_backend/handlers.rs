//! CEF handlers: find-in-page, the password channel, downloads, load state and
//! display metadata.

// Objective-C/FFI boundary: every `unsafe` block carries a SAFETY note for
// the pointer and selector contract it relies on.
#![allow(unsafe_code)]

use super::password_channel::browser_router;
use super::{push_event, tab_for, update_state};
use crate::throttle::should_emit;
use crate::{BrowserEvent, DownloadEvent};
use cef::wrapper::message_router::MessageRouterBrowserSideHandlerCallbacks;
use cef::*;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;

thread_local! {
    /// Live download callbacks for pause/resume/cancel.
    static DOWNLOAD_CALLBACKS: RefCell<BTreeMap<String, DownloadItemCallback>> =
        const { RefCell::new(BTreeMap::new()) };
    /// Last forwarded progress time per file (see `crate::throttle`).
    static DOWNLOAD_EMITS: RefCell<BTreeMap<String, std::time::Instant>> =
        const { RefCell::new(BTreeMap::new()) };
}

pub(super) fn pause_download(file: &str) -> bool {
    DOWNLOAD_CALLBACKS.with(|callbacks| {
        callbacks
            .borrow()
            .get(file)
            .map(|callback| {
                callback.pause();
                true
            })
            .unwrap_or(false)
    })
}

pub(super) fn resume_download(file: &str) -> bool {
    DOWNLOAD_CALLBACKS.with(|callbacks| {
        callbacks
            .borrow()
            .get(file)
            .map(|callback| {
                callback.resume();
                true
            })
            .unwrap_or(false)
    })
}

pub(super) fn cancel_download(file: &str) -> bool {
    DOWNLOAD_CALLBACKS.with(|callbacks| {
        callbacks
            .borrow_mut()
            .remove(file)
            .map(|callback| {
                callback.cancel();
                true
            })
            .unwrap_or(false)
    })
}

/// Human-readable CEF termination status for logs and the crash page.
fn termination_label(status: TerminationStatus) -> &'static str {
    if status == TerminationStatus::PROCESS_CRASHED {
        "crashed"
    } else if status == TerminationStatus::PROCESS_WAS_KILLED {
        "killed"
    } else if status == TerminationStatus::PROCESS_OOM {
        "out of memory"
    } else if status == TerminationStatus::LAUNCH_FAILED {
        "launch failed"
    } else if status == TerminationStatus::INTEGRITY_FAILURE {
        "integrity failure"
    } else {
        "abnormal"
    }
}

wrap_keyboard_handler! {
    pub(super) struct CefKeyboardHandler;
    impl KeyboardHandler {
        /// Runs before Chromium sees the key. macOS reports presses as
        /// `KEYDOWN` (only Windows also sends `RAWKEYDOWN`), and consumed
        /// shortcuts are limited to the host keymap list.
        fn on_pre_key_event(
            &self,
            _browser: Option<&mut Browser>,
            event: Option<&KeyEvent>,
            _os_event: *mut u8,
            _is_keyboard_shortcut: Option<&mut ::std::os::raw::c_int>,
        ) -> ::std::os::raw::c_int {
            let Some(event) = event else {
                return 0;
            };
            if event.type_ != KeyEventType::KEYDOWN {
                return 0;
            }
            let token =
                crate::shortcut::keystroke(event.windows_key_code, event.modifiers);
            tracing::debug!(
                "page key: vk={} mods={:#x} host={:?}",
                event.windows_key_code,
                event.modifiers,
                token
            );
            let Some(token) = token else {
                return 0;
            };
            push_event(BrowserEvent::HostShortcut {
                keystroke: token.to_string(),
            });
            1
        }
    }
}

wrap_focus_handler! {
    pub(super) struct CefFocusHandler;
    impl FocusHandler {
        fn on_set_focus(
            &self,
            _browser: Option<&mut Browser>,
            source: FocusSource,
        ) -> ::std::os::raw::c_int {
            let source = if source == FocusSource::SYSTEM {
                "system"
            } else {
                "navigation"
            };
            tracing::debug!("focus: CEF set ({source})");
            0
        }

        fn on_got_focus(&self, _browser: Option<&mut Browser>) {
            tracing::debug!("focus: CEF got");
        }
    }
}

wrap_find_handler! {
    pub(super) struct CefFindHandler;
    impl FindHandler {
        fn on_find_result(
            &self,
            browser: Option<&mut Browser>,
            _identifier: i32,
            count: i32,
            _selection_rect: Option<&Rect>,
            active_match_ordinal: i32,
            final_update: i32,
        ) {
            let Some(tab_id) = browser.and_then(tab_for) else {
                return;
            };
            // Chromium reports intermediate updates while the search runs; only
            // the final one carries the settled count.
            if final_update != 0 {
                push_event(BrowserEvent::FindResult {
                    tab_id,
                    count,
                    active: active_match_ordinal,
                });
            }
        }
    }
}

wrap_request_handler! {
    pub(super) struct CefRequestHandler;
    impl RequestHandler {
        fn on_render_process_terminated(
            &self,
            browser: Option<&mut Browser>,
            status: TerminationStatus,
            error_code: i32,
            _error_string: Option<&CefString>,
        ) {
            browser_router().on_render_process_terminated(browser.as_deref().cloned());
            let Some(tab_id) = browser.and_then(tab_for) else {
                return;
            };
            let label = termination_label(status);
            tracing::warn!(
                "tab {tab_id}: renderer terminated ({label}, code {error_code})"
            );
            push_event(BrowserEvent::RenderProcessTerminated {
                tab_id,
                status: label.to_string(),
            });
        }

        fn on_before_browse(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            _user_gesture: i32,
            _is_redirect: i32,
        ) -> i32 {
            // Navigation is always allowed; the router cancels password queries
            // whose frame is about to be replaced.
            browser_router().on_before_browse(
                browser.as_deref().cloned(),
                frame.as_deref().cloned(),
            );
            0
        }
    }
}

wrap_download_handler! {
    pub(super) struct CefDownloadHandler {
        dir: PathBuf,
    }
    impl DownloadHandler {
        fn can_download(
            &self,
            _browser: Option<&mut Browser>,
            _url: Option<&CefString>,
            _request_method: Option<&CefString>,
        ) -> i32 {
            1
        }

        fn on_before_download(
            &self,
            browser: Option<&mut Browser>,
            _item: Option<&mut DownloadItem>,
            suggested_name: Option<&CefString>,
            callback: Option<&mut BeforeDownloadCallback>,
        ) -> i32 {
            let name = suggested_name
                .map(ToString::to_string)
                .filter(|name| !name.trim().is_empty())
                .unwrap_or_else(|| "download".to_string());
            let path = unique_download_path(&self.dir, &name);
            if let Some(callback) = callback {
                let path = path.to_str().unwrap_or_default();
                callback.cont(Some(&CefString::from(path)), 0);
            }
            push_event(BrowserEvent::Download(DownloadEvent {
                tab_id: browser.and_then(tab_for),
                url: String::new(),
                file: path.display().to_string(),
                mime: String::new(),
                received: 0,
                total: 0,
                complete: false,
                canceled: false,
                interrupted: false,
                paused: false,
            }));
            1
        }

        fn on_download_updated(
            &self,
            browser: Option<&mut Browser>,
            item: Option<&mut DownloadItem>,
            callback: Option<&mut DownloadItemCallback>,
        ) {
            let Some(item) = item else {
                return;
            };
            let file = userfree_string(item.full_path());
            if file.is_empty() {
                return;
            }
            let complete = item.is_complete() != 0;
            let canceled = item.is_canceled() != 0;
            let interrupted = item.is_interrupted() != 0;
            let paused = item.is_paused() != 0;
            if let Some(callback) = callback {
                DOWNLOAD_CALLBACKS.with(|callbacks| {
                    let mut callbacks = callbacks.borrow_mut();
                    if complete || canceled {
                        callbacks.remove(&file);
                    } else {
                        callbacks.insert(file.clone(), callback.clone());
                    }
                });
            }
            // Chromium calls this for every chunk: forward state changes at
            // once and plain progress at most once per interval.
            let received = item.received_bytes();
            let force = complete || canceled || interrupted || paused || received <= 0;
            let emit = DOWNLOAD_EMITS.with(|emits| {
                let mut emits = emits.borrow_mut();
                let now = std::time::Instant::now();
                if !should_emit(emits.get(&file).copied(), now, force) {
                    return false;
                }
                if complete || canceled {
                    emits.remove(&file);
                } else {
                    emits.insert(file.clone(), now);
                }
                true
            });
            if !emit {
                return;
            }
            push_event(BrowserEvent::Download(DownloadEvent {
                tab_id: browser.and_then(tab_for),
                url: userfree_string(item.url()),
                file,
                mime: userfree_string(item.mime_type()),
                received,
                total: item.total_bytes(),
                complete,
                canceled,
                interrupted,
                paused,
            }));
        }
    }
}

fn userfree_string(value: CefStringUserfreeUtf16) -> String {
    CefStringUtf16::from(&value).to_string()
}

fn unique_download_path(dir: &std::path::Path, name: &str) -> PathBuf {
    let sanitized: String = name
        .chars()
        .map(|ch| match ch {
            '/' | '\\' | ':' => '_',
            _ => ch,
        })
        .collect();
    let name = sanitized.trim();
    let name = if name.is_empty() { "download" } else { name };
    let _ = std::fs::create_dir_all(dir);
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let stem = std::path::Path::new(name)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("download");
    let extension = std::path::Path::new(name)
        .extension()
        .and_then(|extension| extension.to_str());
    for number in 1..1000 {
        let candidate = match extension {
            Some(extension) => dir.join(format!("{stem} ({number}).{extension}")),
            None => dir.join(format!("{stem} ({number})")),
        };
        if !candidate.exists() {
            return candidate;
        }
    }
    first
}

wrap_life_span_handler! {
    pub(super) struct CefLifeSpanHandler;
    impl LifeSpanHandler {
        fn do_close(&self, browser: Option<&mut Browser>) -> i32 {
            browser_router().on_before_close(browser.as_deref().cloned());
            1
        }

        /// Every window the page asks for is cancelled here and reported to
        /// the host, mirroring Min's `setWindowOpenHandler`
        /// (`main/viewManager.js`, revision ef39979):
        ///
        /// - a link click (`window.open` features unset) becomes a normal tab,
        ///   foreground unless the click asked for a background tab;
        /// - a scripted popup (`features` set) becomes a tab too, because this
        ///   shell has no popup windows — Min keeps a separate temporary view,
        ///   which would otherwise be a window nothing can close;
        /// - `about:blank` and empty targets are dropped, as Min drops
        ///   popups its `filterPopups` rejects.
        fn on_before_popup(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _popup_id: ::std::os::raw::c_int,
            target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            target_disposition: WindowOpenDisposition,
            _user_gesture: ::std::os::raw::c_int,
            popup_features: Option<&PopupFeatures>,
            _window_info: Option<&mut WindowInfo>,
            _client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut ::std::os::raw::c_int>,
        ) -> ::std::os::raw::c_int {
            let Some(tab_id) = browser.and_then(tab_for) else {
                return 1;
            };
            let url = target_url.map(ToString::to_string).unwrap_or_default();
            if url.is_empty() || url == "about:blank" {
                return 1;
            }
            let disposition = match target_disposition {
                WindowOpenDisposition::NEW_FOREGROUND_TAB => {
                    crate::WindowOpenDisposition::NewForegroundTab
                }
                WindowOpenDisposition::NEW_BACKGROUND_TAB => {
                    crate::WindowOpenDisposition::BackgroundTab
                }
                WindowOpenDisposition::NEW_WINDOW
                | WindowOpenDisposition::NEW_POPUP => {
                    crate::WindowOpenDisposition::NewWindow
                }
                _ => crate::WindowOpenDisposition::Other,
            };
            push_event(BrowserEvent::WindowOpen {
                tab_id,
                url,
                // Non-empty marks a scripted popup; plain link clicks have no
                // feature set. The host uses this only to distinguish the two.
                features: if popup_features.is_some() {
                    "scripted".to_string()
                } else {
                    String::new()
                },
                disposition,
            });
            // Non-zero cancels the popup; the host opens a tab instead.
            1
        }
    }
}

wrap_context_menu_handler! {
    pub(super) struct CefContextMenuHandler;
    impl ContextMenuHandler {
        /// Keeps Chromium's own menu (copy/paste, "open link in new tab",
        /// inspect element, ...). Without a handler installed CEF shows no
        /// context menu at all, which is well below Min's behaviour: Electron
        /// apps get the default menu for free.
        ///
        /// Min adds a small input-only menu of its own (`js/contextMenu.js`);
        /// Chromium already provides undo/redo/cut/copy/paste/select-all for
        /// editable nodes, so the default model covers it.
        fn run_context_menu(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            params: Option<&mut ContextMenuParams>,
            model: Option<&mut MenuModel>,
            _callback: Option<&mut RunContextMenuCallback>,
        ) -> ::std::os::raw::c_int {
            if let (Some(params), Some(model)) = (params, model) {
                tracing::debug!(
                    "cef: context menu at ({}, {}) with {} items",
                    params.xcoord(),
                    params.ycoord(),
                    model.count()
                );
            }
            // false = let CEF run the default menu implementation.
            0
        }
    }
}

wrap_load_handler! {
    pub(super) struct CefLoadHandler;
    impl LoadHandler {
        fn on_loading_state_change(
            &self,
            browser: Option<&mut Browser>,
            is_loading: i32,
            can_go_back: i32,
            can_go_forward: i32,
        ) {
            let Some(tab_id) = browser.and_then(tab_for) else {
                return;
            };
            update_state(tab_id, |state| {
                state.is_loading = is_loading != 0;
                state.can_go_back = can_go_back != 0;
                state.can_go_forward = can_go_forward != 0;
            });
        }

        /// CEF reports every frame here; only the main frame defines the tab's
        /// load, so subframe loads must not clear loading or record a visit.
        fn on_load_end(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _http_status_code: i32,
        ) {
            let Some(frame) = frame else {
                return;
            };
            if frame.is_main() == 0 {
                return;
            }
            let Some(tab_id) = browser.and_then(tab_for) else {
                return;
            };
            update_state(tab_id, |state| state.is_loading = false);
            push_event(BrowserEvent::LoadFinished { tab_id });
        }

        /// Per-frame too: a broken iframe is not a broken page.
        fn on_load_error(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            error_code: Errorcode,
            error_text: Option<&CefString>,
            failed_url: Option<&CefString>,
        ) {
            let Some(frame) = frame else {
                return;
            };
            if frame.is_main() == 0 {
                return;
            }
            // A stopped, superseded or download navigation is not a page
            // failure; Chromium shows no error page for it either.
            if error_code == Errorcode::ABORTED {
                return;
            }
            let Some(tab_id) = browser.and_then(tab_for) else {
                return;
            };
            push_event(BrowserEvent::LoadFailed {
                tab_id,
                message: format!(
                    "{error_code:?}: {} ({})",
                    error_text.map(ToString::to_string).unwrap_or_default(),
                    failed_url.map(ToString::to_string).unwrap_or_default()
                ),
            });
        }
    }
}

wrap_display_handler! {
    pub(super) struct CefDisplayHandler;
    impl DisplayHandler {
        /// Per-frame: an iframe navigation must not overwrite the tab's URL.
        fn on_address_change(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            url: Option<&CefString>,
        ) {
            let Some(frame) = frame else {
                return;
            };
            if frame.is_main() == 0 {
                return;
            }
            let Some(tab_id) = browser.and_then(tab_for) else {
                return;
            };
            let url = url.map(ToString::to_string).unwrap_or_default();
            update_state(tab_id, |state| state.url = url);
        }

        fn on_console_message(
            &self,
            _browser: Option<&mut Browser>,
            _level: LogSeverity,
            message: Option<&CefString>,
            _source: Option<&CefString>,
            _line: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            if let Some(message) = message {
                tracing::debug!("page console: {message}");
            }
            1
        }

        fn on_title_change(
            &self,
            browser: Option<&mut Browser>,
            title: Option<&CefString>,
        ) {
            let Some(tab_id) = browser.and_then(tab_for) else {
                return;
            };
            let title = title.map(ToString::to_string).unwrap_or_default();
            update_state(tab_id, |state| state.title = title);
        }

        fn on_favicon_urlchange(
            &self,
            browser: Option<&mut Browser>,
            icon_urls: Option<&mut CefStringList>,
        ) {
            let Some(tab_id) = browser.and_then(tab_for) else {
                return;
            };
            let mut urls = Vec::new();
            if let Some(list) = icon_urls {
                let list: *mut sys::_cef_string_list_t = (&mut *list).into();
                if !list.is_null() {
                    // SAFETY: `list` is the non-null cef_string_list_t CEF
                    // passed to this handler; size only reads it.
                    let count = unsafe { sys::cef_string_list_size(list) };
                    for index in 0..count {
                        // SAFETY: a zeroed cef_string_t is CEF's empty-string
                        // representation and is filled by the call below.
                        let mut raw: sys::cef_string_t = unsafe { std::mem::zeroed() };
                        // SAFETY: `list` is live, `index < count`, and `raw` is a
                        // zeroed out-parameter CEF owns and fills.
                        if unsafe { sys::cef_string_list_value(list, index, &mut raw) } != 0 {
                            let value = CefStringUtf16::from(raw).to_string();
                            // The list copies the string; free that copy.
                            // SAFETY: `raw` was filled by CEF and owns its
                            // UTF-16 allocation; this releases it exactly once.
                            unsafe { sys::cef_string_utf16_clear(&mut raw) };
                            if !value.trim().is_empty() {
                                urls.push(value);
                            }
                        }
                    }
                }
            }
            push_event(BrowserEvent::FaviconUrls {
                tab_id: Some(tab_id),
                urls,
            });
        }
    }
}
