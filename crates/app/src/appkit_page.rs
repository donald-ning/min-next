//! CEF page view hit-testing and capture-region plumbing.

// Objective-C/FFI boundary: every `unsafe` block carries a SAFETY note.
#![allow(unsafe_code)]

use crate::appkit::ns_view;
use objc2::ffi;
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::sel;
use objc2_core_foundation::{CGPoint, CGRect};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use tracing::{error, info};

/// True while a GPUI surface covers the whole page area.
static CAPTURE_ALL: AtomicBool = AtomicBool::new(true);
/// Panel rectangles (window points, top-left) that keep clicks in GPUI.
static CAPTURE_RECTS: std::sync::Mutex<Vec<crate::types::CaptureRect>> =
    std::sync::Mutex::new(Vec::new());
static SUPER_HIT_TEST: AtomicUsize = AtomicUsize::new(0);
static HIT_TEST_INSTALLED: AtomicBool = AtomicBool::new(false);

/// Overrides GPUIView's `hitTest:` so page-area clicks reach the CEF sibling
/// view (which sits below GPUI's view) unless a GPUI overlay is open.
pub fn install_page_hit_test(window: &mut gpui_kit::Window) -> bool {
    if HIT_TEST_INSTALLED.load(Ordering::Relaxed) {
        return true;
    }
    let Some(view) = ns_view(window) else {
        return false;
    };
    // SAFETY: `view` is the live GPUI view pointer returned by `ns_view`.
    let class = unsafe { (*view).class() };
    // GPUIView already implements `hitTest:` (for its native views), so replace
    // it and chain to the previous implementation instead of adding a method.
    // SAFETY: `page_hit_test` has the exact `@:@:{CGPoint=dd}` method
    // signature, so its function pointer is a valid `Imp` for that encoding.
    let imp: Imp = unsafe {
        std::mem::transmute(
            page_hit_test
                as unsafe extern "C-unwind" fn(&AnyObject, Sel, CGPoint) -> *mut AnyObject,
        )
    };
    // SAFETY: `class` is live, `imp` matches the method encoding, and
    // `hitTest:` already exists on GPUIView (we replace, not add).
    let previous = unsafe {
        ffi::class_replaceMethod(
            (class as *const AnyClass).cast_mut(),
            sel!(hitTest:),
            imp,
            c"@:@:{CGPoint=dd}".as_ptr(),
        )
    };
    match previous {
        Some(previous) => {
            SUPER_HIT_TEST.store(previous as usize, Ordering::Relaxed);
            HIT_TEST_INSTALLED.store(true, Ordering::Relaxed);
            info!(
                "installed page hit-test on {}",
                class.name().to_string_lossy()
            );
            true
        }
        None => {
            error!("failed to install page hit-test on GPUIView");
            false
        }
    }
}

unsafe extern "C-unwind" fn page_hit_test(
    this: &AnyObject,
    _cmd: Sel,
    point: CGPoint,
) -> *mut AnyObject {
    let raw = SUPER_HIT_TEST.load(Ordering::Relaxed);
    if raw == 0 {
        return std::ptr::null_mut();
    }
    // SAFETY: `SUPER_HIT_TEST` only ever holds the previous IMP returned by
    // `class_replaceMethod` for `hitTest:`, i.e. exactly this signature.
    let super_hit: unsafe extern "C-unwind" fn(&AnyObject, Sel, CGPoint) -> *mut AnyObject =
        unsafe { std::mem::transmute(raw) };
    // SAFETY: `super_hit` is that original IMP and `this`/`point` are the
    // arguments AppKit passed to this method.
    let hit = unsafe { super_hit(this, sel!(hitTest:), point) };
    if hit.is_null() {
        return hit;
    }
    // SAFETY: `this` is the NSView the method is invoked on.
    let bounds: CGRect = unsafe { objc2::msg_send![this, bounds] };
    // SAFETY: `this` is the same live NSView; `isFlipped` returns a BOOL.
    let flipped: Bool = unsafe { objc2::msg_send![this, isFlipped] };
    let chrome = crate::types::CHROME_HEIGHT as f64;
    let in_page = if flipped.as_bool() {
        point.y >= chrome
    } else {
        point.y <= bounds.size.height - chrome
    };
    if !in_page {
        return hit;
    }
    if CAPTURE_ALL.load(Ordering::Relaxed) {
        return hit;
    }
    let rects = CAPTURE_RECTS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if rects.is_empty() {
        return std::ptr::null_mut();
    }
    // Regions use top-left window points; convert when the view is not flipped.
    let x = point.x as f32;
    let y = if flipped.as_bool() {
        point.y as f32
    } else {
        (bounds.size.height - point.y) as f32
    };
    if rects.iter().any(|rect| rect.contains(x, y)) {
        hit
    } else {
        std::ptr::null_mut()
    }
}

/// Sets which part of the page area stays in GPUI this frame.
pub fn set_page_capture(capture: crate::types::PageCapture) {
    let mut rects = CAPTURE_RECTS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    match capture {
        crate::types::PageCapture::All => {
            CAPTURE_ALL.store(true, Ordering::Relaxed);
            rects.clear();
        }
        crate::types::PageCapture::None => {
            CAPTURE_ALL.store(false, Ordering::Relaxed);
            rects.clear();
        }
        crate::types::PageCapture::Regions(regions) => {
            CAPTURE_ALL.store(false, Ordering::Relaxed);
            *rects = regions;
        }
    }
}

/// Logs the content-view stack and both hit-test modes once a view is attached.
///
/// Enabled in debug builds and by `MIN_NEXT_LOG_STACK=1` in release builds.
pub fn log_page_stack(window: &mut gpui_kit::Window) {
    let Some(view) = ns_view(window) else {
        return;
    };
    // SAFETY: `view` is live; `superview`/`subviews`/`objectAtIndex:`/`frame`
    // are NSView selectors and each pointer is null-checked before use.
    unsafe {
        let content: *mut AnyObject = objc2::msg_send![view, superview];
        if content.is_null() {
            return;
        }
        let subviews: *mut AnyObject = objc2::msg_send![content, subviews];
        let count: usize = objc2::msg_send![subviews, count];
        for index in 0..count {
            let child: *mut AnyObject = objc2::msg_send![subviews, objectAtIndex: index];
            let frame: CGRect = objc2::msg_send![child, frame];
            info!(
                "page stack: [{index}] {} frame {:?}",
                (*child).class().name().to_string_lossy(),
                frame
            );
        }

        let bounds: CGRect = objc2::msg_send![view, bounds];
        let page = CGPoint {
            x: bounds.size.width / 2.0,
            y: 60.0,
        };
        let chrome = CGPoint {
            x: bounds.size.width / 2.0,
            y: bounds.size.height - 10.0,
        };
        let previous = CAPTURE_ALL.swap(false, Ordering::Relaxed);
        let relaxed_page = hit_class(view, page);
        let relaxed_content = hit_class(content, page);
        CAPTURE_ALL.store(true, Ordering::Relaxed);
        let captured_page = hit_class(view, page);
        let captured_chrome = hit_class(view, chrome);
        CAPTURE_ALL.store(previous, Ordering::Relaxed);
        info!(
            "page hit-test: relaxed page={relaxed_page} content={relaxed_content}; captured page={captured_page} chrome={captured_chrome}"
        );
    }
}

fn hit_class(view: *mut AnyObject, point: CGPoint) -> String {
    // SAFETY: `view` is a live NSView passed by the caller; `hitTest:` takes
    // the point by value and may return nil (checked).
    unsafe {
        let hit: *mut AnyObject = objc2::msg_send![view, hitTest: point];
        if hit.is_null() {
            "<nil>".into()
        } else {
            (*hit).class().name().to_string_lossy().into_owned()
        }
    }
}
