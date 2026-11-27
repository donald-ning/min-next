//! AppKit calls on CEF's Alloy child view.
//!
//! CEF exposes no API to hide or reposition an existing child browser view on
//! macOS (`WasHidden`/`WasResized` are windowless-only), so the engine talks to
//! the NSView returned by `BrowserHost::window_handle` directly.

use crate::ViewRect;
use objc2::runtime::{AnyObject, Bool};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use std::ffi::c_void;

fn view(handle: *mut c_void) -> Option<&'static AnyObject> {
    if handle.is_null() {
        return None;
    }
    Some(unsafe { &*handle.cast::<AnyObject>() })
}

pub(super) fn set_hidden(handle: *mut c_void, hidden: bool) {
    let Some(view) = view(handle) else {
        return;
    };
    unsafe {
        let _: () = objc2::msg_send![view, setHidden: Bool::new(hidden)];
    }
}

/// Makes CEF's NSView the window's first responder so AppKit routes key
/// events (and the input method) to the page.
pub(super) fn make_first_responder(handle: *mut c_void) -> bool {
    let Some(view) = view(handle) else {
        return false;
    };
    unsafe {
        let window: *mut AnyObject = objc2::msg_send![view, window];
        if window.is_null() {
            return false;
        }
        let ok: Bool = objc2::msg_send![window, makeFirstResponder: view];
        ok.as_bool()
    }
}

/// Keeps the page below the host's own view: the browser is a sibling of the
/// GPUI view, and overlays must paint above it.
pub(super) fn send_to_back(handle: *mut c_void) {
    let Some(view) = view(handle) else {
        return;
    };
    unsafe {
        let superview: *mut AnyObject = objc2::msg_send![view, superview];
        if !superview.is_null() {
            // NSWindowBelow
            let _: () = objc2::msg_send![
                superview,
                addSubview: view,
                positioned: -1isize,
                relativeTo: std::ptr::null_mut::<AnyObject>()
            ];
        }
    }
}

/// Asks AppKit to redraw the browser view now.
///
/// CEF's compositor does not paint its first frame while the host window is
/// inactive: a launch from the Dock or a script leaves the page area black until
/// the window is focused. Marking the layer dirty forces that frame out as soon
/// as the window can draw.
pub(super) fn force_redraw(handle: *mut c_void) {
    let Some(view) = view(handle) else {
        return;
    };
    unsafe {
        let _: () = objc2::msg_send![view, setNeedsDisplay: Bool::new(true)];
        let layer: *mut AnyObject = objc2::msg_send![view, layer];
        if !layer.is_null() {
            let _: () = objc2::msg_send![layer, setNeedsDisplay];
        }
    }
}

pub(super) fn set_frame(handle: *mut c_void, bounds: ViewRect) {
    let Some(view) = view(handle) else {
        return;
    };
    let frame = CGRect {
        origin: CGPoint {
            x: bounds.x as f64,
            y: bounds.y as f64,
        },
        size: CGSize {
            width: bounds.width.max(1) as f64,
            height: bounds.height.max(1) as f64,
        },
    };
    unsafe {
        let _: () = objc2::msg_send![view, setFrame: frame];
    }
}

/// Lets AppKit track host window resizes between explicit `resize` calls.
/// `NSViewWidthSizable | NSViewHeightSizable`.
pub(super) fn enable_autoresize(handle: *mut c_void) {
    let Some(view) = view(handle) else {
        return;
    };
    let mask: usize = 2 | 16;
    unsafe {
        let _: () = objc2::msg_send![view, setAutoresizingMask: mask];
    }
}
