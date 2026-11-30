//! macOS save panel behind the download "Save…" action.
//!
//! The crate links `objc2` but not the AppKit bindings, so `NSSavePanel` is
//! driven through the Objective-C runtime. The panel copies a completed
//! download to the chosen path; the original stays in `~/Downloads`.

// Objective-C/FFI boundary: every `unsafe` block carries a SAFETY note for
// the pointer and selector contract it relies on.
#![allow(unsafe_code)]

/// Shows a save panel for `source` (suggested name `name`) and copies the file
/// there. Returns the destination, or `None` when cancelled or the copy failed.
pub(crate) fn save_copy(source: &str, name: &str) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let destination = pick_destination(name)?;
        match crate::downloads::copy_download(source, &destination) {
            Ok(()) => Some(destination),
            Err(error) => {
                tracing::warn!("download save-as: {source} -> {destination}: {error}");
                None
            }
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (source, name);
        None
    }
}

/// Shows a save panel and writes `text` to the chosen path.
pub(crate) fn save_text(text: &str, name: &str) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let destination = pick_destination(name)?;
        match std::fs::write(&destination, text) {
            Ok(()) => Some(destination),
            Err(error) => {
                tracing::warn!("save panel: {destination}: {error}");
                None
            }
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (text, name);
        None
    }
}

#[cfg(target_os = "macos")]
fn pick_destination(name: &str) -> Option<String> {
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, AnyObject};
    use std::ffi::{CStr, CString};

    // SAFETY: the classes are AppKit singletons, every selector below matches
    // its declared signature, and each returned pointer is null-checked before
    // use; `CStr::from_ptr` reads a NUL-terminated UTF-8 string owned by the
    // returned NSURL for the duration of this call.
    unsafe {
        let panel_class = AnyClass::get(c"NSSavePanel")?;
        let string_class = AnyClass::get(c"NSString")?;
        let panel: *mut AnyObject = msg_send![panel_class, savePanel];
        if panel.is_null() {
            return None;
        }
        let name = CString::new(name).unwrap_or_default();
        let value: *mut AnyObject = msg_send![string_class, stringWithUTF8String: name.as_ptr()];
        if value.is_null() {
            return None;
        }
        let _: () = msg_send![panel, setNameFieldStringValue: value];
        // `NSModalResponseOK` is 1; cancel is 0.
        let response: i64 = msg_send![panel, runModal];
        if response != 1 {
            return None;
        }
        let url: *mut AnyObject = msg_send![panel, URL];
        if url.is_null() {
            return None;
        }
        let path: *mut AnyObject = msg_send![url, path];
        if path.is_null() {
            return None;
        }
        let utf8: *const std::ffi::c_char = msg_send![path, UTF8String];
        if utf8.is_null() {
            return None;
        }
        Some(CStr::from_ptr(utf8).to_string_lossy().into_owned())
    }
}
