//! Min tab label and hover-domain formatting.

/// Longest tab label Min keeps (`js/navbar/tabBar.js`, `substring(0, 500)`).
pub(crate) const TAB_TITLE_LIMIT: usize = 500;

/// Label shown in a tab. Min's `tabBar.js` uses the stored title, else the URL
/// once loaded, else "New Tab", capped at 500 characters. Hovering the active
/// tab swaps to the domain, not the full URL (`urlParser.getDomain`): no
/// protocol/path, lowercase, and a leading `www.` dropped only when the domain
/// has more than two labels.
pub(crate) fn tab_display_label(title: &str, url: &str, loading: bool, show_url: bool) -> String {
    let url_is_page = !url.is_empty() && url != "about:blank";
    if show_url && url_is_page {
        return tab_domain(url);
    }
    let mut label = if title.is_empty() || title == "about:blank" {
        "New Tab".to_string()
    } else {
        title.to_string()
    };
    if loading {
        label.push('…');
    }
    label.chars().take(TAB_TITLE_LIMIT).collect()
}

fn tab_domain(url: &str) -> String {
    let host = url::Url::parse(url)
        .ok()
        .and_then(|parsed| parsed.host_str().map(str::to_owned))
        .unwrap_or_else(|| url.split(['/', ':']).next().unwrap_or_default().to_owned())
        .to_lowercase();
    if host.starts_with("www.") && host.split('.').count() > 2 {
        host[4..].to_string()
    } else {
        host
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_labels_handle_blank_tabs_and_hover_urls() {
        assert_eq!(
            tab_display_label("about:blank", "about:blank", false, false),
            "New Tab"
        );
        assert_eq!(tab_display_label("", "", false, false), "New Tab");
        assert_eq!(
            tab_display_label("Example", "https://example.com/", true, false),
            "Example…"
        );
        assert_eq!(
            tab_display_label("Example", "https://example.com/", false, true),
            "example.com"
        );
        // Min's getDomain: no protocol/path, lowercase, leading "www." dropped
        // only when the domain has more than two labels.
        assert_eq!(
            tab_display_label("Example", "https://www.example.com/a/b", false, true),
            "example.com"
        );
        assert_eq!(
            tab_display_label("Example", "https://www.com/", false, true),
            "www.com"
        );
        assert_eq!(
            tab_display_label("New Tab", "about:blank", false, true),
            "New Tab"
        );
    }

    #[test]
    fn tab_labels_are_capped_at_min_500_chars() {
        let long = "a".repeat(520);
        assert_eq!(
            tab_display_label(&long, "", false, false).chars().count(),
            500
        );
        let long = "测试".repeat(400);
        assert_eq!(
            tab_display_label(&long, "", false, false).chars().count(),
            500
        );
    }
}
