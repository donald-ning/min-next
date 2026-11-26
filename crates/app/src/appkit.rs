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
use std::sync::atomic::{AtomicBool, Ordering};
use tracing::{error, info};

static HANDLING_SEND_EVENT: AtomicBool = AtomicBool::new(false);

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
