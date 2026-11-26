//! Dock icon for unbundled runs (`cargo run`), where no Info.plist exists.
//! Bundled apps get the same art from `assets/icons/min-next.icns`.

#[cfg(target_os = "macos")]
pub(crate) fn install() {
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};

    const PNG: &[u8] = include_bytes!("../../../assets/icons/min-next-1024.png");

    // NSApplication is a singleton created by GPUI on the main thread; call
    // this from inside the `run` closure.
    unsafe {
        // objc2 checks the signature: dataWithBytes: takes `^v`, not `*u8`.
        let bytes = PNG.as_ptr().cast::<std::ffi::c_void>();
        let data: *mut AnyObject =
            msg_send![class!(NSData), dataWithBytes: bytes, length: PNG.len()];
        if data.is_null() {
            tracing::warn!("app icon: NSData allocation failed");
            return;
        }
        let image: *mut AnyObject = msg_send![class!(NSImage), alloc];
        let image: *mut AnyObject = msg_send![image, initWithData: data];
        if image.is_null() {
            tracing::warn!("app icon: NSImage could not decode the embedded PNG");
            return;
        }
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let _: () = msg_send![app, setApplicationIconImage: image];
        let _: () = msg_send![image, release];
    }
}
