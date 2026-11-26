//! Make GPUI's NSApplication subclass CEF-compatible.
//!
//! CEF on macOS expects NSApp to implement `CrAppProtocol` /
//! `CrAppControlProtocol` (via `CefAppProtocol`) so it can track synthetic event
//! dispatch. GPUI registers its own `NSApplication` subclass (`GPUIApplication`,
//! which carries a private `platform` ivar) at load time and panics if NSApp is
//! any other class, so replacing the class is not an option. Instead this adds
//! the Objective-C protocols and the two required methods to GPUI's class at
//! runtime, and NSApp is then created through that class before CEF initializes.
//!
//! Verified against gpui-kit 0.11.0 (`gpui-pre-macos` 0.3.14) and CEF 156.0.31.

use objc2::ffi;
use objc2::runtime::{AnyClass, AnyObject, AnyProtocol, Bool, Imp, ProtocolBuilder, Sel};
use objc2::sel;
use objc2_core_foundation::{CGPoint, CGRect};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use tracing::{error, info};

static HANDLING_SEND_EVENT: AtomicBool = AtomicBool::new(false);

/// True while GPUI UI (chrome, editor, overlays) should receive page-area
/// clicks; false lets them fall through to the CEF view underneath.
static PAGE_CAPTURES_INPUT: AtomicBool = AtomicBool::new(true);
static SUPER_HIT_TEST: AtomicUsize = AtomicUsize::new(0);
static HIT_TEST_INSTALLED: AtomicBool = AtomicBool::new(false);

unsafe extern "C-unwind" fn is_handling_send_event(_this: &AnyObject, _cmd: Sel) -> Bool {
    Bool::new(HANDLING_SEND_EVENT.load(Ordering::Relaxed))
}

unsafe extern "C-unwind" fn set_handling_send_event(_this: &AnyObject, _cmd: Sel, value: Bool) {
    HANDLING_SEND_EVENT.store(value.as_bool(), Ordering::Relaxed);
}

fn gpui_application_class() -> Option<&'static AnyClass> {
    AnyClass::get(c"GPUIApplication")
}

/// libcef does not register the CEF/Chromium app protocols in the Objective-C
/// runtime (it only checks conformance), and the app crate does not link their
/// declarations, so create them explicitly before use.
fn cef_app_protocols() -> Vec<&'static AnyProtocol> {
    let cr_app = AnyProtocol::get(c"CrAppProtocol").unwrap_or_else(|| {
        let mut builder = ProtocolBuilder::new(c"CrAppProtocol").expect("allocate CrAppProtocol");
        builder.add_method_description::<(), Bool>(sel!(isHandlingSendEvent), true);
        builder.register()
    });
    let cr_control = AnyProtocol::get(c"CrAppControlProtocol").unwrap_or_else(|| {
        let mut builder =
            ProtocolBuilder::new(c"CrAppControlProtocol").expect("allocate CrAppControlProtocol");
        builder.add_protocol(cr_app);
        builder.add_method_description::<(Bool,), ()>(sel!(setHandlingSendEvent:), true);
        builder.register()
    });
    let cef_app = AnyProtocol::get(c"CefAppProtocol").unwrap_or_else(|| {
        let mut builder = ProtocolBuilder::new(c"CefAppProtocol").expect("allocate CefAppProtocol");
        builder.add_protocol(cr_control);
        info!("created CefAppProtocol (not registered by libcef)");
        builder.register()
    });
    vec![cef_app, cr_control, cr_app]
}

pub fn install() -> bool {
    let Some(class) = gpui_application_class() else {
        error!("GPUIApplication is not registered; NSApp cannot be made CEF-compatible");
        return false;
    };
    let class_ptr = (class as *const AnyClass).cast_mut();

    let mut ok = true;
    for protocol in cef_app_protocols() {
        let added = unsafe { ffi::class_addProtocol(class_ptr, protocol) };
        if !added.as_bool() {
            info!("protocol already present on GPUIApplication");
        }
    }

    unsafe {
        let get_imp: Imp = std::mem::transmute(
            is_handling_send_event as unsafe extern "C-unwind" fn(&AnyObject, Sel) -> Bool,
        );
        let set_imp: Imp = std::mem::transmute(
            set_handling_send_event as unsafe extern "C-unwind" fn(&AnyObject, Sel, Bool),
        );
        if !ffi::class_addMethod(
            class_ptr,
            sel!(isHandlingSendEvent),
            get_imp,
            c"B@:".as_ptr(),
        )
        .as_bool()
        {
            error!("failed to add isHandlingSendEvent to GPUIApplication");
            ok = false;
        }
        if !ffi::class_addMethod(
            class_ptr,
            sel!(setHandlingSendEvent:),
            set_imp,
            c"v@:B".as_ptr(),
        )
        .as_bool()
        {
            error!("failed to add setHandlingSendEvent: to GPUIApplication");
            ok = false;
        }
    }

    ok
}

/// Creates NSApplication through GPUI's class. Call after `install` and before
/// `cef::initialize`; GPUI's `run` reuses this singleton.
pub fn create_application_instance() {
    let Some(class) = gpui_application_class() else {
        panic!("GPUIApplication is not registered");
    };
    let app: *mut AnyObject = unsafe { objc2::msg_send![class, sharedApplication] };
    info!("NSApp created: {app:?}");
}

/// Gives keyboard input back to GPUI's own view.
///
/// The CEF browser is a plain subview, not a GPUI native view, so GPUI never
/// reconciles first responder for it: once Chromium's view owns keyboard input,
/// a focused GPUI text field still receives nothing. Called whenever a GPUI
/// editor/overlay opens.
pub fn focus_host_view(window: &mut gpui_kit::Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return;
    };
    let view = appkit.ns_view.as_ptr().cast::<AnyObject>();
    unsafe {
        let ns_window: *mut AnyObject = objc2::msg_send![view, window];
        if ns_window.is_null() {
            return;
        }
        let _: Bool = objc2::msg_send![ns_window, makeFirstResponder: view];
    }
}

fn ns_view(window: &mut gpui_kit::Window) -> Option<*mut AnyObject> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let handle = window.window_handle().ok()?;
    let RawWindowHandle::AppKit(appkit) = handle.as_raw() else {
        return None;
    };
    Some(appkit.ns_view.as_ptr().cast::<AnyObject>())
}

/// Overrides GPUIView's `hitTest:` so page-area clicks reach the CEF sibling
/// view (which sits below GPUI's view) unless a GPUI overlay is open.
pub fn install_page_hit_test(window: &mut gpui_kit::Window) -> bool {
    if HIT_TEST_INSTALLED.load(Ordering::Relaxed) {
        return true;
    }
    let Some(view) = ns_view(window) else {
        return false;
    };
    let class = unsafe { (*view).class() };
    // GPUIView already implements `hitTest:` (for its native views), so replace
    // it and chain to the previous implementation instead of adding a method.
    let imp: Imp = unsafe {
        std::mem::transmute(
            page_hit_test
                as unsafe extern "C-unwind" fn(&AnyObject, Sel, CGPoint) -> *mut AnyObject,
        )
    };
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
    let super_hit: unsafe extern "C-unwind" fn(&AnyObject, Sel, CGPoint) -> *mut AnyObject =
        unsafe { std::mem::transmute(raw) };
    let hit = unsafe { super_hit(this, sel!(hitTest:), point) };
    if hit.is_null() || PAGE_CAPTURES_INPUT.load(Ordering::Relaxed) {
        return hit;
    }
    let bounds: CGRect = unsafe { objc2::msg_send![this, bounds] };
    let flipped: Bool = unsafe { objc2::msg_send![this, isFlipped] };
    let chrome = crate::types::CHROME_HEIGHT as f64;
    let in_page = if flipped.as_bool() {
        point.y >= chrome
    } else {
        point.y <= bounds.size.height - chrome
    };
    if in_page { std::ptr::null_mut() } else { hit }
}

pub fn set_page_capture(captures: bool) {
    PAGE_CAPTURES_INPUT.store(captures, Ordering::Relaxed);
}

/// Keeps the window backing white while GPUI's own page area is transparent,
/// so CEF has a neutral backdrop before its first paint.
pub fn set_page_backdrop(window: &mut gpui_kit::Window) {
    let Some(view) = ns_view(window) else {
        return;
    };
    unsafe {
        let ns_window: *mut AnyObject = objc2::msg_send![view, window];
        if ns_window.is_null() {
            return;
        }
        let Some(ns_color) = AnyClass::get(c"NSColor") else {
            return;
        };
        let rgb = crate::theme::page_bg();
        let red = ((rgb >> 16) & 0xff) as f64 / 255.0;
        let green = ((rgb >> 8) & 0xff) as f64 / 255.0;
        let blue = (rgb & 0xff) as f64 / 255.0;
        let color: *mut AnyObject = objc2::msg_send![
            ns_color,
            colorWithSRGBRed: red,
            green: green,
            blue: blue,
            alpha: 1.0f64
        ];
        let _: () = objc2::msg_send![ns_window, setBackgroundColor: color];
        let _: () = objc2::msg_send![ns_window, setOpaque: Bool::new(false)];
    }
}

/// Logs the content-view stack and both hit-test modes once a view is attached.
///
/// Enabled in debug builds and by `MIN_NEXT_LOG_STACK=1` in release builds.
pub fn log_page_stack(window: &mut gpui_kit::Window) {
    let Some(view) = ns_view(window) else {
        return;
    };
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
        let previous = PAGE_CAPTURES_INPUT.swap(false, Ordering::Relaxed);
        let relaxed_page = hit_class(view, page);
        let relaxed_content = hit_class(content, page);
        PAGE_CAPTURES_INPUT.store(true, Ordering::Relaxed);
        let captured_page = hit_class(view, page);
        let captured_chrome = hit_class(view, chrome);
        PAGE_CAPTURES_INPUT.store(previous, Ordering::Relaxed);
        info!(
            "page hit-test: relaxed page={relaxed_page} content={relaxed_content}; captured page={captured_page} chrome={captured_chrome}"
        );
    }
}

fn hit_class(view: *mut AnyObject, point: CGPoint) -> String {
    unsafe {
        let hit: *mut AnyObject = objc2::msg_send![view, hitTest: point];
        if hit.is_null() {
            "<nil>".into()
        } else {
            (*hit).class().name().to_string_lossy().into_owned()
        }
    }
}

/// gpui-component's Root plugin paints the theme background over the whole
/// window, covering the CEF view underneath. Root instance styles are refined
/// last, so clear it; chrome, panels and the new-tab page paint their own.
pub fn make_page_transparent(window: &mut gpui_kit::Window, cx: &mut gpui_kit::App) {
    use gpui_kit::Styled as _;
    gpui_kit::base::Root::update(window, cx, |root, _window, _cx| {
        root.style().background = Some(gpui_kit::transparent_black().into());
    });
}

/// Keeps macOS App Nap from suspending the message pump when the window is
/// unfocused; a background browser still has to load pages and run timers.
pub fn disable_app_nap() {
    unsafe {
        let Some(process_info_class) = AnyClass::get(c"NSProcessInfo") else {
            return;
        };
        let Some(string_class) = AnyClass::get(c"NSString") else {
            return;
        };
        let process_info: *mut AnyObject = objc2::msg_send![process_info_class, processInfo];
        if process_info.is_null() {
            return;
        }
        let reason: *mut AnyObject = objc2::msg_send![string_class, alloc];
        let bytes = c"Min Next browser".as_ptr().cast::<std::ffi::c_void>();
        let reason: *mut AnyObject = objc2::msg_send![
            reason,
            initWithBytes: bytes,
            length: 16usize,
            encoding: 4usize
        ];
        // NSActivityUserInitiatedAllowingIdleSystemSleep.
        let token: *mut AnyObject = objc2::msg_send![process_info, beginActivityWithOptions: 0x00EF_FFFFu64, reason: reason];
        if !token.is_null() {
            let _: *mut AnyObject = objc2::msg_send![token, retain];
            info!("app nap disabled for the browser");
        }
        let _: () = objc2::msg_send![reason, release];
    }
}

/// Class name of the window's first responder, for focus diagnostics.
pub fn first_responder_name() -> String {
    unsafe {
        let Some(app_class) = AnyClass::get(c"NSApplication") else {
            return "no NSApplication".into();
        };
        let app: *mut AnyObject = objc2::msg_send![app_class, sharedApplication];
        let mut window: *mut AnyObject = objc2::msg_send![app, mainWindow];
        if window.is_null() {
            window = objc2::msg_send![app, keyWindow];
        }
        if window.is_null() {
            let windows: *mut AnyObject = objc2::msg_send![app, windows];
            let count: usize = objc2::msg_send![windows, count];
            if count > 0 {
                window = objc2::msg_send![windows, objectAtIndex: 0usize];
            }
        }
        if window.is_null() {
            return "no window".into();
        }
        let responder: *mut AnyObject = objc2::msg_send![window, firstResponder];
        if responder.is_null() {
            return "nil".into();
        }
        (*responder).class().name().to_string_lossy().into_owned()
    }
}
