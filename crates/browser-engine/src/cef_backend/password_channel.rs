//! Native page→browser channel for the injected password script.
//!
//! CEF's message router injects `window.minNextPassQuery` into every frame and
//! carries the request over Chromium IPC. The host never sees a synthetic URL,
//! and the page cannot forge another frame's origin: the router reports the
//! frame that actually sent the query.

use super::{push_event, tab_for};
use crate::BrowserEvent;
use cef::wrapper::message_router::{
    BrowserSideCallback, BrowserSideHandler, BrowserSideRouter, MessageRouterBrowserSide,
    MessageRouterConfig, MessageRouterRendererSide, MessageRouterRendererSideHandlerCallbacks,
    RendererSideRouter,
};
use cef::*;
use std::cell::RefCell;
use std::sync::{Arc, Mutex};

/// One configuration for both processes: these names become the JavaScript
/// API injected into every frame.
fn router_config() -> MessageRouterConfig {
    MessageRouterConfig {
        js_query_function: "minNextPassQuery".to_string(),
        js_cancel_function: "minNextPassCancel".to_string(),
        ..Default::default()
    }
}

thread_local! {
    static BROWSER_ROUTER: RefCell<Option<Arc<BrowserSideRouter>>> =
        const { RefCell::new(None) };
    static RENDERER_ROUTER: RefCell<Option<Arc<RendererSideRouter>>> =
        const { RefCell::new(None) };
}

/// Browser-process router shared by every tab; lazily created on the UI thread
/// the first time a message or navigation event reaches it.
pub(super) fn browser_router() -> Arc<BrowserSideRouter> {
    BROWSER_ROUTER.with(|slot| {
        slot.borrow_mut()
            .get_or_insert_with(|| {
                let router = <BrowserSideRouter as MessageRouterBrowserSide>::new(router_config());
                router.add_handler(Arc::new(PasswordRouterHandler), true);
                router
            })
            .clone()
    })
}

fn renderer_router() -> Arc<RendererSideRouter> {
    RENDERER_ROUTER.with(|slot| {
        slot.borrow_mut()
            .get_or_insert_with(|| {
                <RendererSideRouter as MessageRouterRendererSide>::new(router_config())
            })
            .clone()
    })
}

struct PasswordRouterHandler;

impl BrowserSideHandler for PasswordRouterHandler {
    fn on_query_str(
        &self,
        browser: Option<Browser>,
        frame: Option<Frame>,
        _query_id: i64,
        request: &str,
        _persistent: bool,
        callback: Arc<Mutex<dyn BrowserSideCallback>>,
    ) -> bool {
        let (Some(mut browser), Some(frame)) = (browser, frame) else {
            return false;
        };
        // The injected script only runs in the main frame; let queries from any
        // other frame be cancelled by the router.
        if frame.is_main() == 0 {
            return false;
        }
        let Some(tab_id) = tab_for(&mut browser) else {
            return false;
        };
        let frame_url = CefStringUtf16::from(&frame.url()).to_string();
        push_event(BrowserEvent::PasswordMessage {
            tab_id,
            frame_url,
            payload: request.to_string().into(),
        });
        let callback = callback
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        callback.success_str("");
        true
    }
}

wrap_render_process_handler! {
    pub(super) struct CefRenderProcessHandler;
    impl RenderProcessHandler {
        fn on_context_created(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            context: Option<&mut V8Context>,
        ) {
            renderer_router().on_context_created(
                browser.as_deref().cloned(),
                frame.as_deref().cloned(),
                context.as_deref().cloned(),
            );
        }

        fn on_context_released(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            context: Option<&mut V8Context>,
        ) {
            renderer_router().on_context_released(
                browser.as_deref().cloned(),
                frame.as_deref().cloned(),
                context.as_deref().cloned(),
            );
        }

        fn on_process_message_received(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            source_process: ProcessId,
            message: Option<&mut ProcessMessage>,
        ) -> i32 {
            i32::from(renderer_router().on_process_message_received(
                browser.as_deref().cloned(),
                frame.as_deref().cloned(),
                Some(source_process),
                message.as_deref().cloned(),
            ))
        }
    }
}
