//! Saved passwords: capture, autofill and the viewer
//! (`js/passwordManager/passwordCapture.js`, `passwordViewer.js`).
//!
//! Electron offers form events and `safeStorage`; CEF does not, so a script is
//! injected into each loaded page and talks back through CEF's native message
//! router (`window.minNextPassQuery`). The router reports the frame that sent
//! the query, so a page cannot claim another origin. Passwords themselves live
//! in the login Keychain (`security` CLI); SQLite only stores origin/username
//! metadata.

use crate::Shell;
use browser_engine::TabId;
use serde::Deserialize;
use std::io::Write;
use std::process::{Command, Stdio};

/// System Settings → Passwords (macOS 15+) / Passwords app deep link.
pub(crate) const PASSWORDS_PANEL_URL: &str =
    "x-apple.systempreferences:com.apple.Passwords-Settings.extension";

/// Opens Apple's Passwords UI. It cannot hand credentials back to Min Next:
/// `ASAuthorizationPasswordProvider` requires associated-domain entitlements
/// for each site, which a general browser cannot satisfy.
pub(crate) fn open_system_passwords() {
    match Command::new("open").arg(PASSWORDS_PANEL_URL).spawn() {
        Ok(mut child) => {
            let _ = child.wait();
        }
        Err(error) => tracing::debug!("open Passwords app: {error}"),
    }
}
const KEYCHAIN_SERVICE: &str = "dev.min-next.passwords";

#[derive(Debug, Deserialize)]
pub(crate) struct PasswordQuery {
    pub action: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
}

/// `scheme://host[:port]` for http(s) URLs; other schemes never store logins.
pub(crate) fn origin_of(frame_url: &str) -> Option<String> {
    let parsed = url::Url::parse(frame_url).ok()?;
    let scheme = parsed.scheme();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let host = parsed.host_str()?;
    match parsed.port() {
        Some(port) => Some(format!("{scheme}://{host}:{port}")),
        None => Some(format!("{scheme}://{host}")),
    }
}

/// Autofill may only run on the page that requested it; a navigation while the
/// Keychain read was in flight must not leak the old site's secret.
pub(crate) fn same_origin(frame_url: &str, origin: &str) -> bool {
    origin_of(frame_url).as_deref() == Some(origin)
}

pub(crate) fn parse_message(payload: &str) -> Option<PasswordQuery> {
    serde_json::from_str(payload).ok()
}

/// Min `passwordsNeverSaveDomains`: exact saved-origin match.
pub(crate) fn is_ignored(ignored: &[String], origin: &str) -> bool {
    ignored.iter().any(|entry| entry == origin)
}

/// Adds an origin once; returns whether the list changed.
pub(crate) fn add_ignored(ignored: &mut Vec<String>, origin: &str) -> bool {
    if origin.is_empty() || is_ignored(ignored, origin) {
        return false;
    }
    ignored.push(origin.to_string());
    true
}

fn keychain_service(origin: &str) -> String {
    format!("{KEYCHAIN_SERVICE}:{origin}")
}

fn keychain_account(username: &str) -> String {
    if username.is_empty() {
        "-".to_string()
    } else {
        username.to_string()
    }
}

/// Adds/updates the item, feeding the secret twice over stdin (`security`
/// prompts for it and a retype) so it never appears in the process arguments.
pub(crate) fn keychain_save(origin: &str, username: &str, secret: &str) -> bool {
    let service = keychain_service(origin);
    let account = keychain_account(username);
    let Ok(mut child) = Command::new("security")
        .args([
            "add-generic-password",
            "-U",
            "-s",
            &service,
            "-a",
            &account,
            "-w",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    if let Some(stdin) = child.stdin.as_mut() {
        let _ = write!(stdin, "{secret}\n{secret}\n");
    }
    child.wait().map(|status| status.success()).unwrap_or(false)
}

fn keychain_get(origin: &str, username: &str) -> Option<String> {
    let service = keychain_service(origin);
    let account = keychain_account(username);
    let output = Command::new("security")
        .args([
            "find-generic-password",
            "-s",
            &service,
            "-a",
            &account,
            "-w",
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let mut secret = String::from_utf8(output.stdout).ok()?;
    while secret.ends_with('\n') || secret.ends_with('\r') {
        secret.pop();
    }
    (!secret.is_empty()).then_some(secret)
}

pub(crate) fn keychain_delete(origin: &str, username: &str) {
    let service = keychain_service(origin);
    let account = keychain_account(username);
    let _ = Command::new("security")
        .args(["delete-generic-password", "-s", &service, "-a", &account])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// What the background Keychain lookup needs; built on the UI thread.
pub(crate) struct AutofillRequest {
    pub origin: String,
    pub usernames: Vec<String>,
    pub never_save: bool,
}

/// Only the newest saved login is offered: the injected script fills one form,
/// and sending every stored password would expose secrets the page never needs.
pub(crate) fn autofill_usernames(usernames: Vec<String>) -> Vec<String> {
    usernames.into_iter().take(1).collect()
}

/// Builds the autofill script. Runs on a background thread because the
/// `security` CLI can block on a Keychain prompt.
pub(crate) fn autofill_script(request: AutofillRequest) -> Option<String> {
    let mut entries = Vec::new();
    for username in request.usernames {
        if let Some(password) = keychain_get(&request.origin, &username) {
            entries.push(serde_json::json!({
                "username": username,
                "password": password,
            }));
        }
    }
    let flag = if request.never_save {
        "window.minNextPassNeverSave = true;"
    } else {
        ""
    };
    if entries.is_empty() && flag.is_empty() {
        return None;
    }
    Some(format!(
        "{flag}window.minNextPassAutofill({});",
        serde_json::Value::Array(entries)
    ))
}

/// Keychain work queued for the background thread after the metadata row is
/// written; the row is rolled back if the Keychain refuses the secret.
pub(crate) struct CaptureRequest {
    pub origin: String,
    pub username: String,
    pub password: String,
}

impl Shell {
    /// Metadata only (SQLite); the Keychain read happens off the UI thread.
    pub(crate) fn autofill_request(&self, frame_url: &str) -> Option<AutofillRequest> {
        let origin = origin_of(frame_url)?;
        let usernames = self.storage.as_ref()?.password_usernames(&origin).ok()?;
        let never_save = is_ignored(&self.passwords_never_save, &origin);
        if usernames.is_empty() && !never_save {
            return None;
        }
        Some(AutofillRequest {
            origin,
            usernames: autofill_usernames(usernames),
            never_save,
        })
    }

    pub(crate) fn prepare_capture(
        &mut self,
        frame_url: &str,
        query: &PasswordQuery,
    ) -> Option<CaptureRequest> {
        let origin = origin_of(frame_url)?;
        if query.password.is_empty() {
            return None;
        }
        if is_ignored(&self.passwords_never_save, &origin) {
            tracing::debug!("passwords: {origin} is marked never-save");
            return None;
        }
        if let Err(error) = self
            .storage
            .as_ref()?
            .save_password(&origin, &query.username)
        {
            tracing::debug!("password save: {error}");
            return None;
        }
        Some(CaptureRequest {
            origin,
            username: query.username.clone(),
            password: query.password.clone(),
        })
    }

    /// Runs on the UI thread once the Keychain attempt finished.
    pub(crate) fn finish_capture(&mut self, request: &CaptureRequest, saved: bool) {
        if saved {
            tracing::info!("passwords: saved login for {}", request.origin);
        } else {
            tracing::warn!("passwords: keychain save failed for {}", request.origin);
            if let Some(storage) = self.storage.as_ref() {
                let _ = storage.remove_password(&request.origin, &request.username);
            }
        }
        self.refresh_passwords();
    }

    pub(crate) fn ignore_password_site(&mut self, frame_url: &str) {
        let Some(origin) = origin_of(frame_url) else {
            return;
        };
        if !add_ignored(&mut self.passwords_never_save, &origin) {
            return;
        }
        if let Some(storage) = &self.storage
            && let Ok(json) = serde_json::to_string(&self.passwords_never_save)
            && let Err(error) = storage.set_setting("passwords_never_save_domains", &json)
        {
            tracing::debug!("password never-save save: {error}");
        }
        tracing::info!("passwords: never save for {origin}");
    }

    pub(crate) fn refresh_passwords(&mut self) {
        self.passwords = self
            .storage
            .as_ref()
            .and_then(|storage| storage.list_passwords().ok())
            .unwrap_or_default();
    }

    /// Metadata for a tab (`url`, `private`), used after load to decide whether
    /// to inject the capture script.
    pub(crate) fn tab_url_and_private(&self, tab_id: TabId) -> Option<(String, bool)> {
        self.tasks
            .iter()
            .flat_map(|task| task.tabs.iter())
            .find(|tab| tab.id == tab_id)
            .map(|tab| (tab.url.clone(), tab.private))
    }

    /// Everything needed to build a browser for a tab that is not active
    /// (background links): its private flag and per-tab zoom factor.
    pub(crate) fn background_tab_info(&self, tab_id: TabId) -> Option<(bool, f64)> {
        self.tasks
            .iter()
            .flat_map(|task| task.tabs.iter())
            .find(|tab| tab.id == tab_id)
            .map(|tab| (tab.private, crate::types::zoom_level(tab.zoom)))
    }
}

/// Runs once per page (main frame). Requests saved logins when a password
/// field exists, hooks form submits and shows an in-page save bar. It talks to
/// the host through CEF's injected `window.minNextPassQuery`, never a URL.
pub(crate) use crate::password_script::SCRIPT;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_passwords_deep_link_targets_settings_extension() {
        assert_eq!(
            PASSWORDS_PANEL_URL,
            "x-apple.systempreferences:com.apple.Passwords-Settings.extension"
        );
    }

    #[test]
    fn only_the_newest_login_is_offered() {
        assert_eq!(
            autofill_usernames(vec!["new".into(), "old".into()]),
            vec!["new".to_string()],
            "older stored passwords must not reach the page"
        );
    }

    #[test]
    fn never_save_origins_are_unique() {
        let mut ignored = Vec::new();
        assert!(add_ignored(&mut ignored, "https://a.example"));
        assert!(!add_ignored(&mut ignored, "https://a.example"));
        assert!(add_ignored(&mut ignored, "https://b.example"));
        assert!(is_ignored(&ignored, "https://a.example"));
        assert!(!is_ignored(&ignored, "https://c.example"));
    }

    #[test]
    fn derives_http_origins_only() {
        assert_eq!(
            origin_of("https://a.example/path?q=1"),
            Some("https://a.example".into())
        );
        assert_eq!(
            origin_of("http://127.0.0.1:8765/sub"),
            Some("http://127.0.0.1:8765".into())
        );
        assert_eq!(origin_of("about:blank"), None);
        assert_eq!(origin_of("file:///tmp/a.html"), None);
    }

    #[test]
    fn autofill_requires_the_same_origin() {
        assert!(same_origin("https://a.example/login", "https://a.example"));
        assert!(!same_origin("https://b.example/login", "https://a.example"));
        assert!(!same_origin("about:blank", "https://a.example"));
    }

    #[test]
    fn parses_native_messages() {
        let query = parse_message(r#"{"action":"capture","username":"u","password":"p"}"#).unwrap();
        assert_eq!(query.action, "capture");
        assert_eq!(query.username, "u");
        assert_eq!(query.password, "p");
        let request = parse_message(r#"{"action":"request"}"#).unwrap();
        assert!(request.username.is_empty());
        assert!(parse_message("not json").is_none());
        assert!(parse_message(r#"{"username":"u"}"#).is_none());
    }

    #[test]
    fn script_marks_its_messages() {
        assert!(SCRIPT.contains("min-next-pass: autofilled"));
        assert!(SCRIPT.contains("minnextpass-save"));
        assert!(SCRIPT.contains("minnextpass-never-site"));
        assert!(SCRIPT.contains("minNextPassNeverSave"));
        assert!(SCRIPT.contains("window.minNextPassQuery"));
        assert!(!SCRIPT.contains("minnextpass.invalid"));
        assert!(SCRIPT.contains("input[type=\"password\"]"));
    }
}
