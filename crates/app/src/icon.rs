//! Dock icon from the embedded light/dark PNGs, applied in both unbundled runs
//! and `.app` bundles.
//!
//! `AppIcon.appiconset` still seeds Finder/Launchpad and the tile shown before
//! launch, but a macOS `.appiconset` cannot carry appearance variants: `actool`
//! accepts them and silently drops them, so a bundled run would keep the light
//! art in dark mode while `cargo run` switched. The running Dock tile, ⌘-Tab and
//! the About panel all read `NSApp.applicationIconImage`, so setting it here
//! keeps both code paths identical. Finder keeps the catalog's light art.
//!
//! `setApplicationIconImage:` pins one bitmap for the life of the process, so the
//! icon is re-applied whenever macOS reports an effective-appearance change.

// Objective-C/FFI boundary: every `unsafe` block carries a SAFETY note for
// the pointer and selector contract it relies on.
#![allow(unsafe_code)]

#[cfg(target_os = "macos")]
pub(crate) fn install() {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};

    const LIGHT_PNG: &[u8] = include_bytes!("../../../assets/icons/min-next-light-1024.png");
    const DARK_PNG: &[u8] = include_bytes!("../../../assets/icons/min-next-dark-1024.png");
    // SAFETY: `+sharedApplication` is the process-wide NSApplication singleton
    // on the main thread; both selectors are AppKit's own and the observer
    // (NSApp) outlives the notification-center registration.
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        apply(app, LIGHT_PNG, DARK_PNG);
        // An observer is registered on NSApplication, so the callback has to
        // live on the GPUIApplication instance class.
        register_callback();
        let center: *mut AnyObject = msg_send![class!(NSNotificationCenter), defaultCenter];
        let _: () = msg_send![
            center,
            addObserver: app,
            selector: objc2::sel!(appearanceChanged:),
            name: nsstring("NSApplicationDidChangeEffectiveAppearanceNotification"),
            object: app
        ];
    }
}

#[cfg(target_os = "macos")]
fn register_callback() {
    use objc2::ffi;
    use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
    let Some(class) = AnyClass::get(c"GPUIApplication") else {
        tracing::warn!("app icon: GPUIApplication is not registered; appearance stays fixed");
        return;
    };
    // SAFETY: `appearanceChanged` is an `extern "C-unwind"` function whose
    // arguments match the `v@:@` method encoding, so the call-site type is
    // `Imp`'s; transmuting between equal function-pointer layouts is defined.
    let imp: Imp = unsafe {
        std::mem::transmute(
            appearanceChanged as unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject),
        )
    };
    // SAFETY: `class` is a live Objective-C class from the runtime, `imp`
    // matches `v@:@`, and a false return means the method already exists.
    let added = unsafe {
        ffi::class_addMethod(
            (class as *const AnyClass).cast_mut(),
            objc2::sel!(appearanceChanged:),
            imp,
            c"v@:@".as_ptr(),
        )
    };
    if !added.as_bool() {
        tracing::debug!("app icon: appearanceChanged: already on GPUIApplication");
    }
}

#[cfg(target_os = "macos")]
unsafe fn apply(app: *mut objc2::runtime::AnyObject, light: &[u8], dark: &[u8]) {
    use objc2::msg_send;
    // SAFETY: `app` is the NSApplication singleton, valid for the process.
    let dark_mode = unsafe { is_dark(app) };
    let png = if dark_mode { dark } else { light };
    // SAFETY: `png` is an embedded static byte slice; the helper only reads it.
    match unsafe { image_from_png(png) } {
        Some(image) => {
            // SAFETY: `app` is NSApplication, `image` a valid retained NSImage,
            // and `setApplicationIconImage:` takes an NSImage*.
            let _: () = unsafe { msg_send![app, setApplicationIconImage: image] };
            // SAFETY: `image` carries our +1 from `alloc`; AppKit retains the
            // image it now owns, so this releases only our reference.
            let _: () = unsafe { msg_send![image, release] };
            tracing::debug!("app icon: {}", if dark_mode { "dark" } else { "light" });
        }
        None => tracing::warn!("app icon: could not decode the embedded PNG"),
    }
}

#[cfg(target_os = "macos")]
unsafe fn is_dark(app: *mut objc2::runtime::AnyObject) -> bool {
    use objc2::msg_send;
    use objc2::runtime::AnyObject;
    // SAFETY: `app` is the NSApplication singleton; the selector returns an
    // autoreleased NSAppearance or nil (checked below).
    let appearance: *mut AnyObject = unsafe { msg_send![app, effectiveAppearance] };
    if appearance.is_null() {
        return false;
    }
    // SAFETY: `appearance` is a non-null NSAppearance.
    let name: *mut AnyObject = unsafe { msg_send![appearance, name] };
    let dark = nsstring("NSAppearanceNameDarkAqua");
    // SAFETY: `name` is a non-null NSString and `dark` a valid NSString literal
    // wrapper; `isEqual:` takes an id argument.
    unsafe { msg_send![name, isEqual: dark] }
}

/// A retained `NSImage` decoded from `png`, or `None` when decoding fails.
#[cfg(target_os = "macos")]
unsafe fn image_from_png(png: &[u8]) -> Option<*mut objc2::runtime::AnyObject> {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    // objc2 checks the signature: dataWithBytes: takes `^v`, not `*u8`.
    let bytes = png.as_ptr().cast::<std::ffi::c_void>();
    // SAFETY: `bytes` points to `png.len()` initialized bytes for the duration
    // of the call; `dataWithBytes:length:` copies them into a new NSData.
    let data: *mut AnyObject =
        unsafe { msg_send![class!(NSData), dataWithBytes: bytes, length: png.len()] };
    if data.is_null() {
        tracing::warn!("app icon: NSData allocation failed");
        return None;
    }
    // SAFETY: `NSImage` is a live class; `alloc` returns a +1 instance.
    let image: *mut AnyObject = unsafe { msg_send![class!(NSImage), alloc] };
    // SAFETY: `image` came from `alloc`; `data` is a valid NSData. The result
    // may be nil (checked below) and keeps our +1.
    let image: *mut AnyObject = unsafe { msg_send![image, initWithData: data] };
    (!image.is_null()).then_some(image)
}

#[cfg(target_os = "macos")]
fn nsstring(value: &str) -> *mut objc2::runtime::AnyObject {
    use objc2::{class, msg_send};
    let value = std::ffi::CString::new(value).expect("static string");
    // SAFETY: the CString outlives the call and the selector copies the bytes
    // into a new NSString.
    unsafe { msg_send![class!(NSString), stringWithUTF8String: value.as_ptr()] }
}

/// The `appearanceChanged:` method installed on `GPUIApplication`.
///
/// `install` registers `NSApplication` as the observer, and AppKit dispatches to
/// it through the runtime: the class must answer the selector or the process
/// crashes on the first appearance change.
#[cfg(target_os = "macos")]
#[allow(non_snake_case)]
pub(crate) unsafe extern "C-unwind" fn appearanceChanged(
    _this: *mut objc2::runtime::AnyObject,
    _cmd: objc2::runtime::Sel,
    _notification: *mut objc2::runtime::AnyObject,
) {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    const LIGHT_PNG: &[u8] = include_bytes!("../../../assets/icons/min-next-light-1024.png");
    const DARK_PNG: &[u8] = include_bytes!("../../../assets/icons/min-next-dark-1024.png");
    // SAFETY: AppKit invokes this method on the main thread; `+sharedApplication`
    // returns the process-wide NSApplication singleton.
    let app: *mut AnyObject = unsafe { msg_send![class!(NSApplication), sharedApplication] };
    // SAFETY: `app` is the singleton and the PNG slices are embedded statics.
    unsafe { apply(app, LIGHT_PNG, DARK_PNG) };
}
