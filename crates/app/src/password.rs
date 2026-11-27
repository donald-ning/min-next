//! Saved passwords: capture, autofill and the viewer
//! (`js/passwordManager/passwordCapture.js`, `passwordViewer.js`).
//!
//! Electron offers form events and `safeStorage`; CEF does not, so a script is
//! injected into each loaded page and talks back through a cancelled
//! `https://minnextpass.invalid/q/<base64>` navigation. The browser uses the
//! *frame's* real URL as the origin, so a page cannot claim another origin.
//! Passwords themselves live in the login Keychain (`security` CLI); SQLite
//! only stores origin/username metadata.

use crate::Shell;
use crate::types::*;
use base64::Engine as _;
use browser_engine::TabId;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, FontWeight, div, px, rgb, rgba};
use serde::Deserialize;
use std::io::Write;
use std::process::{Command, Stdio};

pub(crate) const CHANNEL: &str = "https://minnextpass.invalid/q/";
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

pub(crate) fn decode_query(url: &str) -> Option<PasswordQuery> {
    let payload = url.strip_prefix(CHANNEL)?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(payload)
        .ok()?;
    serde_json::from_slice(&bytes).ok()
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
fn keychain_save(origin: &str, username: &str, secret: &str) -> bool {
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

fn keychain_delete(origin: &str, username: &str) {
    let service = keychain_service(origin);
    let account = keychain_account(username);
    let _ = Command::new("security")
        .args(["delete-generic-password", "-s", &service, "-a", &account])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

impl Shell {
    /// JS for the autofill reply; `None` when nothing is stored for the origin.
    pub(crate) fn autofill_script(&self, frame_url: &str) -> Option<String> {
        let origin = origin_of(frame_url)?;
        let storage = self.storage.as_ref()?;
        let usernames = storage.password_usernames(&origin).ok()?;
        let mut entries = Vec::new();
        for username in usernames {
            if let Some(password) = keychain_get(&origin, &username) {
                entries.push(serde_json::json!({
                    "username": username,
                    "password": password,
                }));
            }
        }
        let flag = if is_ignored(&self.passwords_never_save, &origin) {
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

    pub(crate) fn capture_password(&mut self, frame_url: &str, query: &PasswordQuery) {
        let Some(origin) = origin_of(frame_url) else {
            return;
        };
        if query.password.is_empty() {
            return;
        }
        if is_ignored(&self.passwords_never_save, &origin) {
            tracing::debug!("passwords: {origin} is marked never-save");
            return;
        }
        let Some(storage) = self.storage.as_ref() else {
            return;
        };
        if let Err(error) = storage.save_password(&origin, &query.username) {
            tracing::debug!("password save: {error}");
            return;
        }
        if keychain_save(&origin, &query.username, &query.password) {
            tracing::info!("passwords: saved login for {origin}");
        } else {
            tracing::warn!("passwords: keychain save failed for {origin}");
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

    pub(crate) fn toggle_passwords(&mut self, cx: &mut Context<Self>) {
        self.passwords_open = !self.passwords_open;
        self.settings_open = false;
        self.menu_open = false;
        self.palette_open = false;
        self.mode = Mode::Tabs;
        self.query.clear();
        if self.passwords_open {
            self.refresh_passwords();
        }
        cx.notify();
    }

    pub(crate) fn close_passwords(&mut self, cx: &mut Context<Self>) {
        if self.passwords_open {
            self.passwords_open = false;
            cx.notify();
        }
    }

    pub(crate) fn delete_password(&mut self, origin: &str, username: &str, cx: &mut Context<Self>) {
        if let Some(storage) = self.storage.as_ref() {
            if let Err(error) = storage.remove_password(origin, username) {
                tracing::debug!("password remove: {error}");
            }
        }
        keychain_delete(origin, username);
        self.refresh_passwords();
        cx.notify();
    }

    pub(crate) fn passwords_panel(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.passwords_open {
            return None;
        }
        let entries = self.passwords.clone();
        let mut rows: Vec<AnyElement> = Vec::with_capacity(entries.len());
        if entries.is_empty() {
            rows.push(
                div()
                    .px(px(4.))
                    .py(px(10.))
                    .text_size(px(13.))
                    .text_color(rgb(text_dim()))
                    .child("No saved passwords yet. Saving prompts appear on login forms.")
                    .into_any_element(),
            );
        }
        for (index, entry) in entries.iter().enumerate() {
            let origin = entry.origin.clone();
            let username = entry.username.clone();
            rows.push(
                div()
                    .id(("password-row", index))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(10.))
                    .py(px(8.))
                    .rounded(px(5.))
                    .hover(|style| style.bg(rgb(hover_bg())))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(div().text_size(px(14.)).child(origin.clone()))
                            .child(div().text_size(px(12.)).text_color(rgb(text_dim())).child(
                                if username.is_empty() {
                                    "(no username)".to_string()
                                } else {
                                    username.clone()
                                },
                            )),
                    )
                    .child(
                        div()
                            .id(("password-delete", index))
                            .cursor_pointer()
                            .size(px(22.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(4.))
                            .text_size(px(14.))
                            .text_color(rgb(text_dim()))
                            .hover(|style| style.bg(rgb(row_hover())))
                            .on_click(cx.listener(move |shell, _, _window, cx| {
                                shell.delete_password(&origin, &username, cx)
                            }))
                            .child("×"),
                    )
                    .into_any_element(),
            );
        }

        Some(
            div()
                .id("passwords")
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .bottom_0()
                .bg(rgba(0x00000026))
                .flex()
                .items_center()
                .justify_center()
                .occlude()
                .child(
                    div()
                        .w(px(460.))
                        .max_h(px(480.))
                        .rounded(px(12.))
                        .bg(rgb(page_bg()))
                        .border_1()
                        .border_color(rgb(border()))
                        .p(px(16.))
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .child(
                                    div()
                                        .flex_1()
                                        .text_size(px(16.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child("Saved Passwords"),
                                )
                                .child(
                                    div()
                                        .id("open-system-passwords")
                                        .cursor_pointer()
                                        .px(px(8.))
                                        .h(px(26.))
                                        .mr(px(6.))
                                        .flex()
                                        .items_center()
                                        .rounded(px(5.))
                                        .text_size(px(13.))
                                        .bg(rgb(subtle_bg()))
                                        .hover(|style| style.bg(rgb(subtle_hover())))
                                        .on_click(cx.listener(|_shell, _, _window, _cx| {
                                            open_system_passwords()
                                        }))
                                        .child("System Passwords…"),
                                )
                                .child(
                                    div()
                                        .id("passwords-close")
                                        .cursor_pointer()
                                        .px(px(8.))
                                        .h(px(26.))
                                        .flex()
                                        .items_center()
                                        .rounded(px(5.))
                                        .text_size(px(13.))
                                        .bg(rgb(subtle_bg()))
                                        .hover(|style| style.bg(rgb(subtle_hover())))
                                        .on_click(cx.listener(|shell, _, _window, cx| {
                                            shell.close_passwords(cx)
                                        }))
                                        .child("Done"),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(text_dim()))
                                .child("Passwords are stored in the macOS Keychain."),
                        )
                        .child(div().flex().flex_col().gap(px(2.)).children(rows)),
                )
                .into_any_element(),
        )
    }
}

/// Runs once per page (main frame). Requests saved logins when a password
/// field exists, hooks form submits and shows an in-page save bar.
pub(crate) const SCRIPT: &str = r#"
(function () {
  'use strict';
  if (window.__minNextPass) { return; }
  window.__minNextPass = true;
  var CHANNEL = 'https://minnextpass.invalid/q/';
  function encode(text) {
    var bytes = new TextEncoder().encode(text);
    var binary = '';
    for (var i = 0; i < bytes.length; i++) { binary += String.fromCharCode(bytes[i]); }
    return btoa(binary);
  }
  function send(action, data) {
    var payload = { action: action };
    if (data) {
      for (var key in data) { payload[key] = data[key]; }
    }
    location.href = CHANNEL + encode(JSON.stringify(payload));
  }
  function visible(el) {
    return !!el && el.offsetParent !== null && !el.disabled && !el.readOnly;
  }
  function passwordFields() {
    return Array.prototype.slice
      .call(document.querySelectorAll('input[type="password"]'))
      .filter(visible);
  }
  function usernameFor(field) {
    var form = field.form || document;
    var candidates = Array.prototype.slice.call(form.querySelectorAll(
      'input[type="text"],input[type="email"],input[autocomplete="username"],input[name*="user"],input[id*="user"],input[name*="email"]'
    ));
    return candidates.filter(visible)[0] || null;
  }
  window.minNextPassAutofill = function (list) {
    if (!list || !list.length) { return; }
    var field = passwordFields()[0];
    if (!field || field.value) { return; }
    var entry = list[0];
    var user = usernameFor(field);
    if (user && !user.value && entry.username) {
      user.value = entry.username;
      user.dispatchEvent(new Event('input', { bubbles: true }));
    }
    if (entry.password) {
      field.value = entry.password;
      field.dispatchEvent(new Event('input', { bubbles: true }));
      field.dispatchEvent(new Event('change', { bubbles: true }));
      console.log('min-next-pass: autofilled ' + location.host);
    }
  };
  var lastKey = '';
  function promptSave(username, password) {
    if (!password || window.minNextPassNeverSave) { return; }
    var key = username + '\u0000' + password;
    if (key === lastKey) { return; }
    lastKey = key;
    var previous = document.getElementById('minnextpass-bar');
    if (previous) { previous.remove(); }
    var bar = document.createElement('div');
    bar.id = 'minnextpass-bar';
    bar.style.cssText = 'position:fixed;left:50%;bottom:18px;transform:translateX(-50%);z-index:2147483647;background:#fff;color:#1b1b1b;border:1px solid #ddd;border-radius:8px;box-shadow:0 6px 24px rgba(0,0,0,.18);padding:10px 14px;font:13px -apple-system,Helvetica,sans-serif;display:flex;gap:12px;align-items:center;';
    var label = document.createElement('span');
    label.textContent = 'Save password for ' + location.host + '?';
    var save = document.createElement('button');
    save.id = 'minnextpass-save';
    save.textContent = 'Save';
    save.style.cssText = 'border:none;background:#0b62c4;color:#fff;padding:5px 12px;border-radius:5px;cursor:pointer;font:inherit;';
    save.addEventListener('click', function () {
      send('capture', { username: username, password: password });
      bar.remove();
    });
    var neverSite = document.createElement('button');
    neverSite.id = 'minnextpass-never-site';
    neverSite.textContent = 'Never for this site';
    neverSite.style.cssText = 'border:none;background:transparent;color:#666;padding:5px 8px;cursor:pointer;font:inherit;';
    neverSite.addEventListener('click', function () {
      window.minNextPassNeverSave = true;
      send('ignore', {});
      bar.remove();
    });
    var later = document.createElement('button');
    later.id = 'minnextpass-never';
    later.textContent = 'Not now';
    later.style.cssText = 'border:none;background:transparent;color:#666;padding:5px 8px;cursor:pointer;font:inherit;';
    later.addEventListener('click', function () { bar.remove(); });
    bar.appendChild(label);
    bar.appendChild(save);
    bar.appendChild(neverSite);
    bar.appendChild(later);
    document.body.appendChild(bar);
  }
  document.addEventListener('submit', function (event) {
    var form = event.target;
    if (!form || !form.querySelector) { return; }
    var field = form.querySelector('input[type="password"]');
    if (!visible(field)) { return; }
    setTimeout(function () {
      var user = usernameFor(field);
      promptSave(user ? user.value : '', field.value);
    }, 50);
  }, true);
  setTimeout(function () {
    if (passwordFields()[0]) { send('request'); }
  }, 400);
})();
"#;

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
        assert_eq!(
            origin_of("https://minnextpass.invalid/q/x"),
            Some("https://minnextpass.invalid".into())
        );
    }

    #[test]
    fn decodes_channel_queries() {
        let payload = base64::engine::general_purpose::STANDARD
            .encode(br#"{"action":"capture","username":"u","password":"p"}"#);
        let query = decode_query(&format!("{CHANNEL}{payload}")).unwrap();
        assert_eq!(query.action, "capture");
        assert_eq!(query.username, "u");
        assert_eq!(query.password, "p");
        assert!(decode_query("https://example.com/").is_none());
        assert!(decode_query(&format!("{CHANNEL}not-base64!")).is_none());
    }

    #[test]
    fn script_marks_its_messages() {
        assert!(SCRIPT.contains("min-next-pass: autofilled"));
        assert!(SCRIPT.contains("minnextpass-save"));
        assert!(SCRIPT.contains("minnextpass-never-site"));
        assert!(SCRIPT.contains("minNextPassNeverSave"));
        assert!(SCRIPT.contains("input[type=\"password\"]"));
    }
}
