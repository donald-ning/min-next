//! Tab icons: CEF reports the page's icon URLs, the app downloads the first
//! one on the background executor and keeps decoded bytes per origin.
//!
//! Fetches use `ureq` (no cookies, no system proxy); private tabs never
//! request an icon. Icons are kept in memory for the session.

use crate::Shell;
use crate::remote;
use base64::Engine as _;
use browser_engine::TabId;
use gpui_kit::{Context, Image, ImageFormat};
use std::sync::Arc;

impl Shell {
    /// Cached icon for a page, if one has been loaded for its origin.
    pub(crate) fn favicon_for(&self, url: &str) -> Option<Arc<Image>> {
        let origin = page_origin(url)?;
        self.favicons.get(&origin).cloned()
    }

    /// Starts a background fetch for the first icon URL CEF reported.
    pub(crate) fn request_favicon(
        &mut self,
        tab: TabId,
        urls: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        let Some((page, private)) = self.tab_url_and_private(tab) else {
            return;
        };
        if private {
            return;
        }
        let Some(origin) = page_origin(&page) else {
            return;
        };
        if self.favicons.contains_key(&origin) || self.favicon_pending.contains(&origin) {
            return;
        }
        // An empty list can precede the real icon on the same page; leave the
        // origin unmarked so the next callback can still load it.
        let Some(icon) = urls.into_iter().find(|url| !url.trim().is_empty()) else {
            return;
        };
        let Some(icon_url) = resolve_icon_url(&page, &icon) else {
            self.favicon_failed.insert(origin, icon);
            return;
        };
        // Retry only when the page offers a different icon URL; otherwise a
        // broken icon would be fetched on every load.
        if self
            .favicon_failed
            .get(&origin)
            .is_some_and(|failed| failed == &icon_url)
        {
            return;
        }
        self.favicon_failed.remove(&origin);

        self.favicon_pending.insert(origin.clone());
        let key = origin;
        let failed_url = icon_url.clone();
        cx.spawn(async move |this, cx| {
            let image = cx
                .background_executor()
                .spawn(async move { fetch_favicon(&icon_url) })
                .await;
            let _ = this.update(cx, |shell, cx| {
                shell.favicon_pending.remove(&key);
                match image {
                    Some(image) => {
                        tracing::debug!("favicon: loaded {key}");
                        shell.favicon_failed.remove(&key);
                        shell.favicons.insert(key, image);
                    }
                    None => {
                        shell.favicon_failed.insert(key, failed_url);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

fn fetch_favicon(url: &str) -> Option<Arc<Image>> {
    let (bytes, mime) = if let Some(data) = decode_data_url(url) {
        data
    } else {
        let (bytes, mime) = remote::get_bytes(url)?;
        (bytes, mime)
    };
    let format = detect_format(&bytes, mime.as_deref())?;
    Some(Arc::new(Image::from_bytes(format, bytes)))
}

/// `data:image/png;base64,…` icons do not need a network request.
fn decode_data_url(url: &str) -> Option<(Vec<u8>, Option<String>)> {
    let rest = url.strip_prefix("data:")?;
    let (meta, payload) = rest.split_once(',')?;
    if !meta.contains(";base64") {
        return None;
    }
    let mime = meta
        .split(';')
        .next()
        .filter(|mime| !mime.is_empty())
        .map(str::to_string);
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(payload.trim())
        .ok()?;
    Some((bytes, mime))
}

fn detect_format(bytes: &[u8], mime: Option<&str>) -> Option<ImageFormat> {
    // Magic first: servers often serve PNG bytes as image/x-icon.
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        return Some(ImageFormat::Png);
    }
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        return Some(ImageFormat::Jpeg);
    }
    if bytes.starts_with(b"GIF8") {
        return Some(ImageFormat::Gif);
    }
    if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        return Some(ImageFormat::Webp);
    }
    if bytes.starts_with(&[0x00, 0x00, 0x01, 0x00]) {
        return Some(ImageFormat::Ico);
    }
    if bytes.starts_with(b"BM") {
        return Some(ImageFormat::Bmp);
    }
    if looks_like_svg(bytes) {
        return Some(ImageFormat::Svg);
    }

    let mime = mime?.split(';').next()?.trim().to_ascii_lowercase();
    match mime.as_str() {
        "image/x-icon" | "image/vnd.microsoft.icon" => Some(ImageFormat::Ico),
        _ => ImageFormat::from_mime_type(&mime),
    }
}

fn looks_like_svg(bytes: &[u8]) -> bool {
    let head: String = bytes
        .iter()
        .take(512)
        .map(|byte| if byte.is_ascii() { *byte as char } else { ' ' })
        .collect();
    let head = head.trim_start();
    (head.starts_with("<svg") || head.starts_with("<?xml"))
        && head.to_ascii_lowercase().contains("<svg")
}

fn page_origin(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    Some(parsed.origin().ascii_serialization())
}

fn resolve_icon_url(page_url: &str, icon: &str) -> Option<String> {
    let icon = icon.trim();
    if icon.starts_with("data:") {
        return Some(icon.to_string());
    }
    let base = url::Url::parse(page_url).ok()?;
    let joined = base.join(icon).ok()?;
    matches!(joined.scheme(), "http" | "https").then(|| joined.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_common_icon_formats() {
        assert_eq!(
            detect_format(&[0x89, b'P', b'N', b'G', 0], None),
            Some(ImageFormat::Png)
        );
        assert_eq!(
            detect_format(&[0x00, 0x00, 0x01, 0x00, 1], None),
            Some(ImageFormat::Ico)
        );
        assert_eq!(
            detect_format(&[0xff, 0xd8, 0xff, 0xe0], None),
            Some(ImageFormat::Jpeg)
        );
        assert_eq!(
            detect_format(b"<svg xmlns='http://www.w3.org/2000/svg'/>", None),
            Some(ImageFormat::Svg)
        );
        // Magic wins over a wrong content type.
        assert_eq!(
            detect_format(b"GIF89a", Some("image/x-icon")),
            Some(ImageFormat::Gif)
        );
        assert_eq!(
            detect_format(b"unknown", Some("image/png")),
            Some(ImageFormat::Png)
        );
        assert_eq!(detect_format(b"<html></html>", None), None);
    }

    #[test]
    fn resolves_relative_and_data_icon_urls() {
        assert_eq!(
            resolve_icon_url("https://example.com/a/page", "/favicon.ico").as_deref(),
            Some("https://example.com/favicon.ico")
        );
        assert_eq!(
            resolve_icon_url("https://example.com/a/page", "icon.png").as_deref(),
            Some("https://example.com/a/icon.png")
        );
        assert_eq!(
            resolve_icon_url("https://example.com/", "data:image/png;base64,AA==").as_deref(),
            Some("data:image/png;base64,AA==")
        );
        assert_eq!(resolve_icon_url("https://example.com/", "ftp://x/y"), None);
    }

    #[test]
    fn derives_http_origins() {
        assert_eq!(
            page_origin("https://example.com/path").as_deref(),
            Some("https://example.com")
        );
        assert_eq!(
            page_origin("http://127.0.0.1:8765/a").as_deref(),
            Some("http://127.0.0.1:8765")
        );
        assert_eq!(page_origin("file:///tmp/x"), None);
        assert_eq!(page_origin("about:blank"), None);
    }

    #[test]
    fn decodes_base64_data_urls() {
        let (bytes, mime) = decode_data_url("data:image/png;base64,AAEC").unwrap();
        assert_eq!(bytes, vec![0, 1, 2]);
        assert_eq!(mime.as_deref(), Some("image/png"));
        assert!(decode_data_url("data:text/plain,hi").is_none());
    }
}
