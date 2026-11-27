//! Thin CEF helper executable, bundled into each `<name> Helper*.app`.
//!
//! Chrome keeps one small helper binary per role and all browser code in the
//! shared framework; this is the same split. The helper only loads libcef and
//! runs `execute_process`, so the app binary is no longer copied five extra
//! times into the bundle (a dev build used to show ~130 MB per helper).
//!
//! `CefEngine::new` takes the cache/downloads directories for the browser role;
//! a helper process never reads them.

#[cfg(all(feature = "cef", target_os = "macos"))]
fn main() {
    browser_engine::CefEngine::new(std::path::PathBuf::new(), std::path::PathBuf::new())
        .helper_process();
}

#[cfg(not(all(feature = "cef", target_os = "macos")))]
fn main() {
    eprintln!("min-next-helper requires the cef feature on macOS");
    std::process::exit(1);
}
