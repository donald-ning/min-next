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

// Objective-C/FFI boundary: every `unsafe` block carries a SAFETY note for
// the pointer and selector contract it relies on.
#![allow(unsafe_code)]

use objc2::ffi;
use objc2::runtime::{AnyClass, AnyObject, AnyProtocol, Bool, Imp, ProtocolBuilder, Sel};
use objc2::sel;
use objc2_core_foundation::{CGPoint, CGRect};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use tracing::{error, info};

static HANDLING_SEND_EVENT: AtomicBool = AtomicBool::new(false);

/// True while a GPUI surface covers the whole page area.
static CAPTURE_ALL: AtomicBool = AtomicBool::new(true);
/// Panel rectangles (window points, top-left) that keep clicks in GPUI.
static CAPTURE_RECTS: std::sync::Mutex<Vec<crate::types::CaptureRect>> =
    std::sync::Mutex::new(Vec::new());
static SUPER_HIT_TEST: AtomicUsize = AtomicUsize::new(0);
static HIT_TEST_INSTALLED: AtomicBool = AtomicBool::new(false);
static SHORTCUT_MONITOR_INSTALLED: AtomicBool = AtomicBool::new(false);
static PENDING_SHORTCUTS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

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
        // SAFETY: `class_ptr` is the live GPUIApplication class and `protocol`
        // is a protocol registered in the Objective-C runtime.
        let added = unsafe { ffi::class_addProtocol(class_ptr, protocol) };
        if !added.as_bool() {
            info!("protocol already present on GPUIApplication");
        }
    }

    // SAFETY: both function pointers have the exact `extern "C-unwind"`
    // signatures encoded by `B@:` / `v@:B`, `class_ptr` is live, and adding a
    // method is only sound because the IMP and encoding agree.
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
    // SAFETY: `class` is GPUIApplication from the runtime; `+sharedApplication`
    // creates/reuses the process-wide NSApplication instance.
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
    // SAFETY: `view` is the live GPUI content view from the window handle;
    // `window` and `makeFirstResponder:` are AppKit selectors, and the returned
    // window is null-checked before use.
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

/// True when the key window's first responder is CEF's web view.
fn page_has_first_responder() -> bool {
    // SAFETY: every class and instance comes from the AppKit runtime and each
    // pointer is null-checked before being sent another selector.
    unsafe {
        let Some(app_class) = AnyClass::get(c"NSApplication") else {
            return false;
        };
        let app: *mut AnyObject = objc2::msg_send![app_class, sharedApplication];
        if app.is_null() {
            return false;
        }
        let window: *mut AnyObject = objc2::msg_send![app, keyWindow];
        if window.is_null() {
            return false;
        }
        let responder: *mut AnyObject = objc2::msg_send![window, firstResponder];
        if responder.is_null() {
            return false;
        }
        let name = (*responder).class().name().to_string_lossy();
        name.contains("RenderWidgetHostView") || name.contains("CefBrowserHostView")
    }
}

/// Catches host Command shortcuts before AppKit's menu key equivalents.
///
/// GPUI builds native menu items with key equivalents (`cmd-t`, `cmd-w`,
/// `cmd-q`, …). Once CEF's web view is first responder, the menu action never
/// reaches GPUI, so those keys did nothing. A local monitor consumes the event
/// and queues the same GPUI token the CEF keyboard handler would forward.
pub fn install_shortcut_monitor(wake: futures::channel::mpsc::UnboundedSender<()>) {
    use block2::RcBlock;

    if SHORTCUT_MONITOR_INSTALLED.swap(true, Ordering::Relaxed) {
        return;
    }
    // SAFETY: `NSEvent` is a runtime class; the `RcBlock` signature matches
    // the local-monitor handler type, and AppKit retains it for the process.
    unsafe {
        let Some(class) = AnyClass::get(c"NSEvent") else {
            error!("NSEvent is not available");
            return;
        };
        let block: RcBlock<dyn Fn(*mut AnyObject) -> *mut AnyObject> =
            RcBlock::new(move |event: *mut AnyObject| -> *mut AnyObject {
                if event.is_null() {
                    return event;
                }
                let kind: usize = objc2::msg_send![event, type];
                if kind != 10 {
                    return event;
                }
                let flags: u64 = objc2::msg_send![event, modifierFlags];
                if flags & (1 << 20) == 0 {
                    return event;
                }
                let key_code: u16 = objc2::msg_send![event, keyCode];
                let chars: *mut AnyObject = objc2::msg_send![event, charactersIgnoringModifiers];
                let key = if chars.is_null() {
                    String::new()
                } else {
                    let utf8: *const std::ffi::c_char = objc2::msg_send![chars, UTF8String];
                    if utf8.is_null() {
                        String::new()
                    } else {
                        std::ffi::CStr::from_ptr(utf8)
                            .to_string_lossy()
                            .into_owned()
                    }
                };
                let Some(token) = browser_engine::shortcut::keystroke_from_ns(
                    &key,
                    key_code,
                    flags & (1 << 17) != 0,
                    flags & (1 << 18) != 0,
                    flags & (1 << 19) != 0,
                    true,
                ) else {
                    return event;
                };
                // Close/open/quit must work regardless of which GPUI field or
                // page owns focus; arrows and paging stay with text fields.
                let always = matches!(token, "cmd-t" | "cmd-w" | "shift-cmd-w" | "cmd-q");
                if !always && !page_has_first_responder() {
                    return event;
                }
                PENDING_SHORTCUTS
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .push(token.to_string());
                let _ = wake.unbounded_send(());
                tracing::debug!("host shortcut queued: {token}");
                std::ptr::null_mut()
            });
        let monitor: *mut AnyObject = objc2::msg_send![
            class,
            addLocalMonitorForEventsMatchingMask: (1u64 << 10),
            handler: &*block
        ];
        if !monitor.is_null() {
            // Keep the monitor installed for the process lifetime; an
            // unreleased monitor is removed when it is deallocated.
            let _: *mut AnyObject = objc2::msg_send![monitor, retain];
        }
        // AppKit retains the handler for the process lifetime.
        std::mem::forget(block);
        info!("installed host shortcut monitor");
    }
}

/// Tokens captured before AppKit's menu handling; dispatch them on the pump.
pub fn take_host_shortcuts() -> Vec<String> {
    PENDING_SHORTCUTS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .drain(..)
        .collect()
}

/// Posts a synthetic AppKit key event for diagnostics (`post:cmd-t`).
/// Goes through the same local monitor and menu handling as a real key.
pub fn post_test_shortcut(token: &str) -> bool {
    let (key, key_code, flags) = match token {
        "cmd-t" => ("t", 0x11u16, 1u64 << 20),
        "cmd-w" => ("w", 0x0du16, 1u64 << 20),
        "cmd-q" => ("q", 0x0cu16, 1u64 << 20),
        "cmd-1" => ("1", 0x12u16, 1u64 << 20),
        "cmd-2" => ("2", 0x13u16, 1u64 << 20),
        "shift-cmd-w" => ("w", 0x0du16, (1u64 << 20) | (1u64 << 17)),
        _ => return false,
    };
    // SAFETY: `NSString`/`NSEvent`/`NSApplication` are runtime classes; the
    // key CString outlives the call and each selector's signature matches the
    // event factory / `postEvent:atStart:` declarations.
    unsafe {
        let (Some(string_class), Some(event_class)) =
            (AnyClass::get(c"NSString"), AnyClass::get(c"NSEvent"))
        else {
            return false;
        };
        let Ok(key) = std::ffi::CString::new(key) else {
            return false;
        };
        let chars: *mut AnyObject = objc2::msg_send![
            string_class,
            stringWithUTF8String: key.as_ptr()
        ];
        let event: *mut AnyObject = objc2::msg_send![
            event_class,
            keyEventWithType: 10usize,
            location: objc2_core_foundation::CGPoint { x: 0.0, y: 0.0 },
            modifierFlags: flags,
            timestamp: 0f64,
            windowNumber: 0isize,
            context: std::ptr::null_mut::<AnyObject>(),
            characters: chars,
            charactersIgnoringModifiers: chars,
            isARepeat: Bool::new(false),
            keyCode: key_code
        ];
        if event.is_null() {
            return false;
        }
        let Some(app_class) = AnyClass::get(c"NSApplication") else {
            return false;
        };
        let app: *mut AnyObject = objc2::msg_send![app_class, sharedApplication];
        let _: () = objc2::msg_send![app, postEvent: event, atStart: Bool::new(false)];
        true
    }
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

/// Keeps the window backing white while GPUI's own page area is transparent,
/// so CEF has a neutral backdrop before its first paint.
pub fn set_page_backdrop(window: &mut gpui_kit::Window) {
    let Some(view) = ns_view(window) else {
        return;
    };
    // SAFETY: `view` is the live GPUI content view; NSWindow/NSColor selectors
    // match, and the returned window/color are checked/used immediately.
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
    // SAFETY: NSProcessInfo/NSString are runtime classes; the static reason
    // bytes have the declared length, and the returned activity token is
    // retained for the process lifetime.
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
    // SAFETY: all classes and instances come from AppKit and every pointer is
    // checked before the next selector; the responder is only read.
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
