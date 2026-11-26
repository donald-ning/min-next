//! Dock icon for unbundled runs (`cargo run`), where no Info.plist exists.
//! Bundled apps get the same art from `AppAssets.xcassets` (light and dark
//! renditions in `Assets.car`) plus `AppIcon.icns`.
//!
//! `setApplicationIconImage:` pins one bitmap for the life of the process, so the
//! icon is re-applied whenever macOS reports an effective-appearance change.

#[cfg(target_os = "macos")]
pub(crate) fn install() {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};

    const LIGHT_PNG: &[u8] = include_bytes!("../../../assets/icons/min-next-light-1024.png");
    const DARK_PNG: &[u8] = include_bytes!("../../../assets/icons/min-next-dark-1024.png");
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        if !is_bundled() {
            apply(app, LIGHT_PNG, DARK_PNG);
        }
        // The observer below is registered on NSApplication, so the callback has to
        // live on the GPUIApplication instance class either way; an unbundled app
        // owns its dock icon, a bundle lets macOS resolve Assets.car instead.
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

/// True when running from a `.app` bundle, where `Info.plist` names the icon and
/// `setApplicationIconImage:` would override the catalog's light/dark pairing.
#[cfg(target_os = "macos")]
fn is_bundled() -> bool {
    use objc2::{class, msg_send};
    unsafe {
        let bundle: *mut objc2::runtime::AnyObject = msg_send![class!(NSBundle), mainBundle];
        bundle.is_null() || {
            let path: *mut objc2::runtime::AnyObject = msg_send![bundle, bundlePath];
            !path.is_null() && {
                let path: *mut std::os::raw::c_char = msg_send![path, UTF8String];
                !path.is_null() && std::ffi::CStr::from_ptr(path).to_bytes().ends_with(b".app")
            }
        }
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
    let imp: Imp = unsafe {
        std::mem::transmute(
            appearanceChanged as unsafe extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject),
        )
    };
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
    let dark_mode = unsafe { is_dark(app) };
    let png = if dark_mode { dark } else { light };
    match unsafe { image_from_png(png) } {
        Some(image) => {
            let _: () = unsafe { msg_send![app, setApplicationIconImage: image] };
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
    let appearance: *mut AnyObject = unsafe { msg_send![app, effectiveAppearance] };
    if appearance.is_null() {
        return false;
    }
    let name: *mut AnyObject = unsafe { msg_send![appearance, name] };
    let dark = nsstring("NSAppearanceNameDarkAqua");
    unsafe { msg_send![name, isEqual: dark] }
}

/// A retained `NSImage` decoded from `png`, or `None` when decoding fails.
#[cfg(target_os = "macos")]
unsafe fn image_from_png(png: &[u8]) -> Option<*mut objc2::runtime::AnyObject> {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    // objc2 checks the signature: dataWithBytes: takes `^v`, not `*u8`.
    let bytes = png.as_ptr().cast::<std::ffi::c_void>();
    let data: *mut AnyObject =
        unsafe { msg_send![class!(NSData), dataWithBytes: bytes, length: png.len()] };
    if data.is_null() {
        tracing::warn!("app icon: NSData allocation failed");
        return None;
    }
    let image: *mut AnyObject = unsafe { msg_send![class!(NSImage), alloc] };
    let image: *mut AnyObject = unsafe { msg_send![image, initWithData: data] };
    (!image.is_null()).then_some(image)
}

#[cfg(target_os = "macos")]
fn nsstring(value: &str) -> *mut objc2::runtime::AnyObject {
    use objc2::{class, msg_send};
    let value = std::ffi::CString::new(value).expect("static string");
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
    let app: *mut AnyObject = unsafe { msg_send![class!(NSApplication), sharedApplication] };
    unsafe { apply(app, LIGHT_PNG, DARK_PNG) };
}
