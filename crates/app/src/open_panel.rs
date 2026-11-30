//! macOS open panel for the bookmark import action.
//!
//! The crate links `objc2` but not the AppKit bindings, so `NSOpenPanel` is
//! driven through the Objective-C runtime.

// Objective-C/FFI boundary: every `unsafe` block carries a SAFETY note for
// the pointer and selector contract it relies on.
#![allow(unsafe_code)]

/// Shows an open panel for one file and returns its path.
pub(crate) fn pick_file() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        pick_file_macos()
    }
    #[cfg(not(target_os = "macos"))]
    {
        None
    }
}

#[cfg(target_os = "macos")]
fn pick_file_macos() -> Option<String> {
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, AnyObject};
    use std::ffi::CStr;

    // SAFETY: the classes are AppKit singletons, every selector below matches
    // its declared signature, and each returned pointer is null-checked before
    // use; `CStr::from_ptr` reads a NUL-terminated UTF-8 string owned by the
    // returned NSURL for the duration of this call.
    unsafe {
        let panel_class = AnyClass::get(c"NSOpenPanel")?;
        let panel: *mut AnyObject = msg_send![panel_class, openPanel];
        if panel.is_null() {
            return None;
        }
        let _: () = msg_send![panel, setCanChooseFiles: true];
        let _: () = msg_send![panel, setCanChooseDirectories: false];
        let _: () = msg_send![panel, setAllowsMultipleSelection: false];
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
