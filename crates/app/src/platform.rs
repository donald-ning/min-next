//! Window options, engine construction and platform view plumbing.

// Objective-C/FFI boundary: every `unsafe` block carries a SAFETY note for
// the pointer and selector contract it relies on.
#![allow(unsafe_code)]

#[cfg(all(feature = "cef", target_os = "macos"))]
use crate::types::CHROME_HEIGHT;
use browser_engine::BrowserEngine;
#[cfg(all(feature = "cef", target_os = "macos"))]
use browser_engine::CefEngine;
#[cfg(not(all(feature = "cef", target_os = "macos")))]
use browser_engine::MockBrowserEngine;
use browser_engine::{ParentView, ViewRect};
#[cfg(target_os = "macos")]
use gpui_kit::point;
use gpui_kit::{
    App, Bounds, TitlebarOptions, Window, WindowBackgroundAppearance, WindowBounds, WindowOptions,
    px, size,
};

pub(crate) fn window_options(cx: &mut App) -> WindowOptions {
    // CEF renders in a sibling view below GPUI's view; the page area must be
    // transparent so the page shows through and GPUI overlays composite on top.
    #[cfg(all(feature = "cef", target_os = "macos"))]
    let window_background = WindowBackgroundAppearance::Transparent;
    #[cfg(not(all(feature = "cef", target_os = "macos")))]
    let window_background = WindowBackgroundAppearance::Opaque;

    WindowOptions {
        titlebar: Some(titlebar_options()),
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(1120.), px(760.)),
            cx,
        ))),
        window_min_size: Some(size(px(560.), px(360.))),
        window_background,
        ..Default::default()
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn titlebar_options() -> TitlebarOptions {
    TitlebarOptions {
        title: Some("Min Next".into()),
        appears_transparent: true,
        // 36 px row: (36 - 14) / 2 = 11 keeps the buttons centered.
        traffic_light_position: Some(point(px(14.), px(11.))),
    }
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn titlebar_options() -> TitlebarOptions {
    TitlebarOptions {
        title: Some("Min Next".into()),
        appears_transparent: false,
        traffic_light_position: None,
    }
}

pub(crate) fn make_engine() -> Box<dyn BrowserEngine> {
    #[cfg(all(feature = "cef", target_os = "macos"))]
    {
        let mut engine = CefEngine::new(cef_cache_dir(), downloads_dir());
        // libcef registers the Cr* app protocols while loading, so the framework
        // must be loaded before NSApp is patched.
        if let Err(error) = engine.load_framework() {
            eprintln!("failed to load the CEF framework: {error}");
        }
        Box::new(engine)
    }
    #[cfg(not(all(feature = "cef", target_os = "macos")))]
    {
        Box::new(MockBrowserEngine::default())
    }
}

pub(crate) fn app_support_dir() -> std::path::PathBuf {
    match std::env::var_os("HOME") {
        Some(home) => std::path::PathBuf::from(home).join("Library/Application Support/Min-Next"),
        None => std::env::temp_dir().join("min-next"),
    }
}

#[cfg(all(feature = "cef", target_os = "macos"))]
pub(crate) fn cef_cache_dir() -> std::path::PathBuf {
    app_support_dir().join("cef")
}

/// Where CEF saves downloads (Min uses the OS Downloads folder).
#[cfg(all(feature = "cef", target_os = "macos"))]
pub(crate) fn downloads_dir() -> std::path::PathBuf {
    match std::env::var_os("HOME") {
        Some(home) => std::path::PathBuf::from(home).join("Downloads"),
        None => std::env::temp_dir(),
    }
}

pub(crate) fn view_placement(window: &mut Window) -> Option<(ParentView, ViewRect)> {
    #[cfg(all(feature = "cef", target_os = "macos"))]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};

        let handle = window.window_handle().ok()?;
        let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
            return None;
        };
        let ns_view = appkit.ns_view.as_ptr().cast::<objc2::runtime::AnyObject>();
        // CEF is a sibling of GPUI's view (both children of NSWindow's content
        // view), placed below it so GPUI overlays paint on top of the page.
        // SAFETY: `ns_view` is the live content view from the window handle,
        // queried on the main thread; `superview` returns an unretained id.
        let parent: *mut objc2::runtime::AnyObject =
            unsafe { objc2::msg_send![ns_view, superview] };
        if parent.is_null() {
            return None;
        }
        let viewport = window.viewport_size();
        let width: f32 = viewport.width.into();
        let height: f32 = viewport.height.into();
        // The content view is not flipped: y = 0 is the bottom edge.
        // SAFETY: `parent` is the non-null NSView obtained above; `isFlipped`
        // returns a BOOL.
        let flipped: bool = unsafe { objc2::msg_send![parent, isFlipped] };
        let content_height = (height - CHROME_HEIGHT).max(1.0);
        let bounds = ViewRect {
            x: 0,
            y: if flipped { CHROME_HEIGHT as i32 } else { 0 },
            width: width.max(1.0) as i32,
            height: content_height as i32,
        };
        // SAFETY: `parent` is the window's content view; it outlives every
        // ParentView, whose contract requires exactly that.
        Some((unsafe { ParentView::from_ns_view(parent.cast()) }, bounds))
    }
    #[cfg(not(all(feature = "cef", target_os = "macos")))]
    {
        let _ = window;
        Some((ParentView::NONE, ViewRect::default()))
    }
}
