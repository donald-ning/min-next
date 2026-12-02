//! Host event loop: pumps the browser engine and applies UI/engine events.
//!
//! Runs as one foreground task. It sleeps until a wake-up (render, host
//! shortcut, command), the next CEF pump deadline, a timed UI state or the
//! workspace save interval, instead of polling on a fixed timer.

use base64::Engine as _;
use browser_engine::{BrowserEngine, BrowserEvent};
use futures::StreamExt;
use gpui_kit::{AnyWindowHandle, App, Entity};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;
use tracing::info;

#[cfg(all(feature = "cef", target_os = "macos"))]
use crate::appkit;
use crate::platform::view_placement;
use crate::types::*;
use crate::{Shell, devscript, host_keys, input_probe, loop_profile, password, view_runtime};

pub(crate) fn spawn(
    cx: &mut App,
    window: AnyWindowHandle,
    entity: Entity<Shell>,
    task_engine: Rc<RefCell<Box<dyn BrowserEngine>>>,
    task_commands: Rc<CommandQueue>,
    wake_rx: futures::channel::mpsc::UnboundedReceiver<()>,
) {
    cx.spawn(async move |cx| {
        let mut views = view_runtime::ViewRuntime::default();

        const PERSIST_INTERVAL: Duration = Duration::from_millis(480);
        let started = std::time::Instant::now();
        let mut last_persist = started;
        let mut last_scale: Option<f32> = None;
        let mut script = devscript::Script::from_env();
        let mut wake_rx = wake_rx;
        loop {
            let tick_start = loop_profile::start();
            entity.update(cx, |shell, cx| shell.tick_fade(cx));
            let pending = entity.update(cx, |shell, _cx| shell.palette_pending.take());
            if let Some(command) = pending {
                let _ = window.update(cx, |_view, window, cx| {
                    entity.update(cx, |shell, cx| shell.run_palette(command, window, cx));
                });
            }
            let pending_bang = entity.update(cx, |shell, _cx| shell.pending_bang.take());
            if let Some(command) = pending_bang {
                let _ = window.update(cx, |_view, window, cx| {
                    entity.update(cx, |shell, cx| shell.run_bang_command(command, window, cx));
                });
            }
            let pending_arg = entity.update(cx, |shell, _cx| shell.pending_arg_bang.take());
            if let Some((command, arg)) = pending_arg {
                let _ = window.update(cx, |_view, window, cx| {
                    entity.update(cx, |shell, cx| {
                        shell.run_arg_bang(command, &arg, window, cx)
                    });
                });
            }
            let pending_fill = entity.update(cx, |shell, _cx| shell.pending_fill.take());
            if let Some(text) = pending_fill {
                let _ = window.update(cx, |_view, window, cx| {
                    entity.update(cx, |shell, cx| shell.apply_fill(&text, window, cx));
                });
            }
            let add_bang =
                entity.update(cx, |shell, _cx| std::mem::take(&mut shell.pending_add_bang));
            if add_bang {
                let _ = window.update(cx, |_view, window, cx| {
                    entity.update(cx, |shell, cx| shell.add_custom_bang(window, cx));
                });
            }
            let add_tag =
                entity.update(cx, |shell, _cx| std::mem::take(&mut shell.pending_add_tag));
            if add_tag {
                let _ = window.update(cx, |_view, window, cx| {
                    entity.update(cx, |shell, cx| shell.add_tag_from_input(window, cx));
                });
            }
            let refocus = entity.update(cx, |shell, _cx| {
                std::mem::take(&mut shell.pending_focus_input)
            });
            if refocus {
                let _ = window.update(cx, |_view, window, cx| {
                    entity.update(cx, |shell, cx| {
                        shell.input.update(cx, |state, cx| state.focus(window, cx));
                        cx.notify();
                    });
                });
            }
            if let Some(step) = script
                .as_mut()
                .and_then(|script| script.poll(started.elapsed()))
            {
                match step {
                    devscript::Step::Keys(keys) => {
                        info!("[script] keys {keys:?}");
                        let _ = window.update(cx, |_view, window, cx| {
                            let os = cx.platform_info().os;
                            for key in keys {
                                match gpui_kit::Keystroke::parse_with_os(&key, os) {
                                    Ok(keystroke) => {
                                        let dispatched = window.dispatch_keystroke(keystroke, cx);
                                        info!(
                                            "[script] dispatched {key:?}: {dispatched} (focus {})",
                                            window.focused(cx).is_some()
                                        );
                                    }
                                    Err(error) => {
                                        info!("[script] bad keystroke {key:?}: {error}")
                                    }
                                }
                            }
                        });
                    }
                    devscript::Step::Type(text) => {
                        let _ = window.update(cx, |_view, window, cx| {
                            let os = cx.platform_info().os;
                            for ch in text.chars() {
                                // A literal space is not a parseable key name.
                                let token = if ch == ' ' {
                                    "space".to_string()
                                } else {
                                    ch.to_string()
                                };
                                if let Ok(keystroke) =
                                    gpui_kit::Keystroke::parse_with_os(&token, os)
                                {
                                    window.dispatch_keystroke(keystroke, cx);
                                }
                            }
                        });
                        let (value, mode) = entity.update(cx, |shell, cx| {
                            (shell.input.read(cx).value().to_string(), shell.mode)
                        });
                        info!("[script] typed {text:?}; address value {value:?}; mode {mode:?}");
                    }
                    devscript::Step::FocusLocation => {
                        info!("[script] focus-location");
                        let _ = window.update(cx, |_view, window, cx| {
                            entity.update(cx, |shell, cx| shell.focus_location(window, cx));
                        });
                    }
                    devscript::Step::Eval(payload) => {
                        match base64::engine::general_purpose::STANDARD.decode(&payload) {
                            Ok(bytes) => match String::from_utf8(bytes) {
                                Ok(code) => {
                                    info!("[script] eval {} bytes", code.len());
                                    if let Some(tab) = views.active() {
                                        let _ = task_engine.borrow_mut().execute_script(tab, &code);
                                    }
                                }
                                Err(_) => info!("[script] eval payload is not UTF-8"),
                            },
                            Err(error) => info!("[script] bad eval payload: {error}"),
                        }
                    }
                    devscript::Step::Sleep(ms) => info!("[script] sleep {ms} ms"),
                    step @ (devscript::Step::Resize(..) | devscript::Step::Post(..)) => {
                        let _ = window.update(cx, |_view, window, _| {
                            devscript::run_window_step(step, window);
                        });
                    }
                    devscript::Step::Quit => {
                        info!("[script] quit");
                        let _ = window.update(cx, |_view, _window, cx| cx.quit());
                    }
                }
            }
            task_engine.borrow_mut().pump();
            loop_profile::pump_ended(tick_start);
            entity.update(cx, |shell, cx| {
                shell.expire_zoom_hint(cx);
                shell.expire_download_panel(cx);
                shell.expire_bookmark_status(cx);
            });

            #[cfg(all(feature = "cef", target_os = "macos"))]
            for token in appkit::take_host_shortcuts() {
                let _ = window.update(cx, |_view, w, c| host_keys::dispatch(w, c, &token));
            }
            let queued: Vec<Command> = task_commands.take();
            for command in queued {
                match command {
                    Command::Activate { tab } => {
                        views.activate(&mut **task_engine.borrow_mut(), tab);
                    }
                    Command::Navigate { tab, url } => {
                        views.navigate(&mut **task_engine.borrow_mut(), tab, &url);
                    }
                    Command::Back { tab } => {
                        let _ = task_engine.borrow_mut().go_back(tab);
                    }
                    Command::Forward { tab } => {
                        let _ = task_engine.borrow_mut().go_forward(tab);
                    }
                    Command::Stop { tab } => {
                        let _ = task_engine.borrow_mut().stop(tab);
                    }
                    Command::Reload { tab } => {
                        let _ = task_engine.borrow_mut().reload(tab);
                    }
                    Command::ReloadIgnoringCache { tab } => {
                        let _ = task_engine.borrow_mut().reload_ignore_cache(tab);
                    }
                    Command::Find {
                        tab,
                        query,
                        forward,
                        find_next,
                    } => {
                        if let Err(error) = task_engine
                            .borrow_mut()
                            .find(tab, &query, forward, find_next)
                        {
                            tracing::debug!("find: {error}");
                        }
                    }
                    Command::StopFind {
                        tab,
                        keep_selection,
                    } => {
                        let _ = task_engine.borrow_mut().stop_finding(tab, keep_selection);
                    }
                    Command::Zoom { tab, level } => {
                        if let Err(error) = task_engine.borrow_mut().set_zoom_level(tab, level) {
                            tracing::debug!("zoom: {error}");
                        }
                    }
                    Command::ExecuteScript { tab, code } => {
                        if let Err(error) = task_engine.borrow_mut().execute_script(tab, &code) {
                            tracing::debug!("script: {error}");
                        }
                    }
                    Command::SetPageFocus { tab, focused } => {
                        if focused {
                            // GPUI focus first (key bindings), then hand the
                            // AppKit first responder to CEF so typing and the
                            // input method reach the page.
                            let _ = window.update(cx, |_view, window, cx| {
                                entity.update(cx, |shell, cx| shell.focus_content(window, cx));
                            });
                            let _ = task_engine.borrow_mut().set_focus(tab, true);
                        } else {
                            let _ = task_engine.borrow_mut().set_focus(tab, false);
                            #[cfg(all(feature = "cef", target_os = "macos"))]
                            let _ = window
                                .update(cx, |_view, window, _cx| appkit::focus_host_view(window));
                        }
                        #[cfg(all(feature = "cef", target_os = "macos"))]
                        tracing::debug!(
                            "focus: {} → first responder {}",
                            if focused { "page" } else { "host UI" },
                            appkit::first_responder_name()
                        );
                    }
                    Command::Close { tab } => {
                        views.close(&mut **task_engine.borrow_mut(), tab);
                    }
                    Command::ControlDownload { file, action } => {
                        let result = match action {
                            DownloadAction::Pause => task_engine.borrow_mut().pause_download(&file),
                            DownloadAction::Resume => {
                                task_engine.borrow_mut().resume_download(&file)
                            }
                            DownloadAction::Cancel => {
                                task_engine.borrow_mut().cancel_download(&file)
                            }
                        };
                        if let Err(error) = result {
                            tracing::debug!("download control: {error}");
                        }
                    }
                }
            }
            if views.needs_attach() && task_engine.borrow().is_ready() {
                let placement = window
                    .update(cx, |_view, window, _| view_placement(window))
                    .ok()
                    .flatten();
                if let Some((parent, bounds)) = placement
                    && let Some(tab) = views.active()
                    && let Some((url, private)) =
                        entity.update(cx, |shell, _cx| shell.tab_url_and_private(tab))
                {
                    let factor = entity.update(cx, |shell, _cx| shell.tab_zoom_factor(tab));
                    let editor_open = entity.update(cx, |shell, _cx| shell.mode == Mode::Search);
                    let created = views.ensure(
                        &mut **task_engine.borrow_mut(),
                        parent,
                        bounds,
                        private,
                        zoom_level(factor),
                        editor_open,
                        &url,
                    );
                    if created {
                        if editor_open {
                            #[cfg(all(feature = "cef", target_os = "macos"))]
                            let _ = window
                                .update(cx, |_view, window, _cx| appkit::focus_host_view(window));
                        } else {
                            let _ = window.update(cx, |_view, window, cx| {
                                entity.update(cx, |shell, cx| shell.focus_content(window, cx));
                            });
                            // focus_content gives AppKit first responder to
                            // GPUIView; the page must own it for typing.
                            let _ = task_engine.borrow_mut().set_focus(tab, true);
                        }
                        #[cfg(all(feature = "cef", target_os = "macos"))]
                        tracing::debug!(
                            "focus: attach (editor {editor_open}) → first responder {}",
                            appkit::first_responder_name()
                        );
                        #[cfg(all(feature = "cef", target_os = "macos"))]
                        if cfg!(debug_assertions)
                            || std::env::var_os("MIN_NEXT_LOG_STACK").is_some()
                        {
                            let _ = window.update(cx, |_view, window, _cx| {
                                crate::appkit_page::log_page_stack(window)
                            });
                        }
                    }
                }
            }
            // Background tabs (a link opened with the background
            // disposition) queue their URL but get no view from `ensure`,
            // which only handles the active tab.
            let queued = views.queued_tabs();
            if task_engine.borrow().is_ready()
                && !queued.is_empty()
                && let Ok(Some((parent, bounds))) =
                    window.update(cx, |_view, window, _| view_placement(window))
            {
                for tab in queued {
                    let Some((private, factor)) =
                        entity.update(cx, |shell, _cx| shell.background_tab_info(tab))
                    else {
                        continue;
                    };
                    views.prepare_hidden(
                        &mut **task_engine.borrow_mut(),
                        parent,
                        bounds,
                        private,
                        factor,
                        tab,
                    );
                }
            }

            if let Ok((Some((_, bounds)), scale)) = window.update(cx, |_view, window, _| {
                (view_placement(window), window.scale_factor())
            }) {
                if last_scale.is_none_or(|previous| (previous - scale).abs() > 0.001) {
                    if last_scale.is_some() {
                        tracing::info!("window: scale factor {scale}");
                        // Same bounds can now mean a different pixel size.
                        views.invalidate_bounds();
                    }
                    last_scale = Some(scale);
                }
                views.resize_if_changed(&mut **task_engine.borrow_mut(), bounds);
            }

            let events = task_engine.borrow_mut().take_events();
            if !events.is_empty() {
                for event in &events {
                    tracing::debug!("browser event: {}", event.log_label());
                    match event {
                        BrowserEvent::HostShortcut { keystroke } => {
                            let token = keystroke.clone();
                            let _ = window.update(cx, |_view, window, cx| {
                                host_keys::dispatch(window, cx, &token);
                            });
                        }
                        BrowserEvent::FaviconUrls {
                            tab_id: Some(tab),
                            urls,
                        } => {
                            let urls = urls.clone();
                            entity.update(cx, |shell, cx| shell.request_favicon(*tab, urls, cx));
                        }
                        BrowserEvent::PasswordMessage {
                            tab_id,
                            frame_url,
                            payload,
                        } => {
                            if let Some(query) = password::parse_message(payload) {
                                match query.action.as_str() {
                                    "request" => {
                                        let request = entity.update(cx, |shell, _cx| {
                                            shell.autofill_request(frame_url)
                                        });
                                        if let Some(request) = request {
                                            let engine = task_engine.clone();
                                            let entity = entity.clone();
                                            let tab = *tab_id;
                                            let origin = request.origin.clone();
                                            cx.spawn(async move |cx| {
                                                let script = cx
                                                    .background_executor()
                                                    .spawn(async move {
                                                        password::autofill_script(request)
                                                    })
                                                    .await;
                                                if let Some(script) = script {
                                                    let unchanged =
                                                        entity.update(cx, |shell, _cx| {
                                                            shell
                                                                .tab_url_and_private(tab)
                                                                .is_some_and(|(url, _)| {
                                                                    password::same_origin(
                                                                        &url, &origin,
                                                                    )
                                                                })
                                                        });
                                                    if unchanged {
                                                        let _ = engine
                                                            .borrow_mut()
                                                            .execute_script(tab, &script);
                                                    }
                                                }
                                            })
                                            .detach();
                                        }
                                    }
                                    "capture" => {
                                        let request = entity.update(cx, |shell, _cx| {
                                            shell.prepare_capture(frame_url, &query)
                                        });
                                        if let Some(request) = request {
                                            let entity = entity.clone();
                                            cx.spawn(async move |cx| {
                                                let origin = request.origin.clone();
                                                let username = request.username.clone();
                                                let secret = request.password.clone();
                                                let saved = cx
                                                    .background_executor()
                                                    .spawn(async move {
                                                        password::keychain_save(
                                                            &origin, &username, &secret,
                                                        )
                                                    })
                                                    .await;
                                                entity.update(cx, |shell, _cx| {
                                                    shell.finish_capture(&request, saved)
                                                });
                                            })
                                            .detach();
                                        }
                                    }
                                    "ignore" => {
                                        entity.update(cx, |shell, _cx| {
                                            shell.ignore_password_site(frame_url)
                                        });
                                    }
                                    _ => {}
                                }
                            }
                        }
                        BrowserEvent::WindowOpen {
                            tab_id,
                            url,
                            disposition,
                            ..
                        } => {
                            let (source, url, disposition) = (*tab_id, url.clone(), *disposition);
                            let _ = window.update(cx, |_view, window, cx| {
                                entity.update(cx, |shell, cx| {
                                    shell.open_link_in_tab(source, &url, disposition, window, cx)
                                });
                            });
                        }
                        BrowserEvent::LoadFinished { tab_id } => {
                            if let Some((url, private)) =
                                entity.update(cx, |shell, _cx| shell.tab_url_and_private(*tab_id))
                                && !private
                                && (url.starts_with("http://") || url.starts_with("https://"))
                            {
                                let _ = task_engine
                                    .borrow_mut()
                                    .execute_script(*tab_id, password::SCRIPT);
                            }
                            if std::env::var_os("MIN_NEXT_LOG_INPUT").is_some() {
                                let _ = task_engine
                                    .borrow_mut()
                                    .execute_script(*tab_id, input_probe::SCRIPT);
                            }
                        }
                        _ => {}
                    }
                }
                entity.update(cx, |shell, cx| {
                    for event in events {
                        shell.apply(event);
                    }
                    cx.notify();
                });
            }
            loop_profile::end_tick(tick_start);

            if last_persist.elapsed() >= PERSIST_INTERVAL {
                entity.update(cx, |shell, _cx| shell.persist_if_changed());
                last_persist = std::time::Instant::now();
            }

            // Sleep until CEF needs the message loop, a timed UI state
            // expires, the workspace is due for a save, or the UI wakes us.
            let script_wait = script
                .as_ref()
                .and_then(|script| script.next_in(started.elapsed()));
            let ui_wait = entity.update(cx, |shell, _cx| shell.next_wait());
            let engine_wait = task_engine.borrow().next_pump_in();
            let persist_wait = PERSIST_INTERVAL.saturating_sub(last_persist.elapsed());
            let wait = [Some(persist_wait), ui_wait, engine_wait, script_wait]
                .into_iter()
                .flatten()
                .min()
                .unwrap_or(Duration::from_secs(60));
            while wake_rx.try_recv().is_ok() {}
            let timer = cx.background_executor().timer(wait);
            let next_wake = wake_rx.next();
            futures::pin_mut!(timer, next_wake);
            let _ = futures::future::select(next_wake, timer).await;
        }
    })
    .detach();
}
