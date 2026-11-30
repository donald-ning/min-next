//! Netscape bookmark HTML import/export.

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BookmarkRecord {
    pub url: String,
    pub title: String,
    pub tags: Vec<String>,
}

pub(crate) fn parse_netscape(html: &str) -> Vec<BookmarkRecord> {
    let lower = html.to_ascii_lowercase();
    let mut records = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut cursor = 0;
    while let Some(relative) = lower[cursor..].find("<a") {
        let start = cursor + relative;
        let after = lower.as_bytes().get(start + 2).copied().unwrap_or(b' ');
        if !after.is_ascii_whitespace() && after != b'>' {
            cursor = start + 2;
            continue;
        }
        let Some(gt_relative) = html[start..].find('>') else {
            break;
        };
        let gt = start + gt_relative;
        let Some(close_relative) = lower[gt + 1..].find("</a>") else {
            break;
        };
        let close = gt + 1 + close_relative;
        let attrs = &html[start + 2..gt];
        if let Some(url) = attribute(attrs, "href") {
            let url = decode_entities(url.trim());
            if !url.is_empty() && seen.insert(url.clone()) {
                let title = decode_entities(html[gt + 1..close].trim());
                let tags = attribute(attrs, "tags")
                    .map(|value| split_tags(&value))
                    .unwrap_or_default();
                records.push(BookmarkRecord { url, title, tags });
            }
        }
        cursor = close + 4;
    }
    records
}

pub(crate) fn export_netscape(records: &[BookmarkRecord]) -> String {
    let mut out = String::from(
        "<!DOCTYPE NETSCAPE-Bookmark-file-1>\n<META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n<TITLE>Bookmarks</TITLE>\n<H1>Bookmarks</H1>\n<DL><p>\n",
    );
    for record in records {
        out.push_str("    <DT><A HREF=\"");
        out.push_str(&escape_entities(&record.url));
        out.push('"');
        if !record.tags.is_empty() {
            out.push_str(" TAGS=\"");
            out.push_str(&escape_entities(&record.tags.join(",")));
            out.push('"');
        }
        out.push('>');
        out.push_str(&escape_entities(&record.title));
        out.push_str("</A>\n");
    }
    out.push_str("</DL><p>\n");
    out
}

fn attribute(attrs: &str, wanted: &str) -> Option<String> {
    let padded = format!(" {attrs}");
    let lower = padded.to_ascii_lowercase();
    let needle = format!(" {wanted}=");
    let start = lower.find(&needle)? + needle.len();
    let bytes = padded.as_bytes();
    let mut index = start;
    while bytes.get(index).is_some_and(u8::is_ascii_whitespace) {
        index += 1;
    }
    let quote = *bytes.get(index)?;
    if quote == b'"' || quote == b'\'' {
        let end = padded[index + 1..].find(quote as char)?;
        Some(padded[index + 1..index + 1 + end].to_string())
    } else {
        let end = padded[index..]
            .find(char::is_whitespace)
            .map(|offset| index + offset)
            .unwrap_or(padded.len());
        Some(padded[index..end].to_string())
    }
}

fn split_tags(value: &str) -> Vec<String> {
    let mut tags = Vec::new();
    for tag in value.split(',') {
        let tag = tag.trim().trim_start_matches('#');
        if !tag.is_empty()
            && !tags
                .iter()
                .any(|existing: &String| existing.eq_ignore_ascii_case(tag))
        {
            tags.push(tag.to_string());
        }
    }
    tags
}

fn escape_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(index) = rest.find('&') {
        out.push_str(&rest[..index]);
        let tail = &rest[index..];
        let Some(end) = tail.find(';') else {
            out.push('&');
            rest = &tail[1..];
            continue;
        };
        let entity = &tail[1..end];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" | "#39" => Some('\''),
            _ => entity
                .strip_prefix("#x")
                .or_else(|| entity.strip_prefix("#X"))
                .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                .or_else(|| entity.strip_prefix('#').and_then(|dec| dec.parse().ok()))
                .and_then(char::from_u32),
        };
        if let Some(ch) = decoded {
            out.push(ch);
            rest = &tail[end + 1..];
        } else {
            out.push('&');
            rest = &tail[1..];
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"<!DOCTYPE NETSCAPE-Bookmark-file-1>
<DL><p>
<DT><H3 ADD_DATE="1">Folder</H3>
<DL><p>
<DT><A HREF="https://a.example/?x=1&amp;y=2" TAGS="work, rust">A &amp; B</A>
<DT><A HREF='https://b.example' ADD_DATE="1">B</A>
</DL><p>
</DL><p>"#;

    #[test]
    fn parses_netscape_bookmarks_and_tags() {
        let rows = parse_netscape(SAMPLE);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].url, "https://a.example/?x=1&y=2");
        assert_eq!(rows[0].title, "A & B");
        assert_eq!(rows[0].tags, vec!["work", "rust"]);
        assert_eq!(rows[1].url, "https://b.example");
        assert_eq!(rows[1].title, "B");
        assert!(rows[1].tags.is_empty());
    }

    #[test]
    fn exported_html_escapes_and_roundtrips() {
        let rows = vec![
            BookmarkRecord {
                url: "https://a.example/?x=1&y=2".into(),
                title: "A & B".into(),
                tags: vec!["work".into(), "rust".into()],
            },
            BookmarkRecord {
                url: "https://b.example".into(),
                title: "<B>".into(),
                tags: Vec::new(),
            },
        ];
        let html = export_netscape(&rows);
        assert!(html.contains("HREF=\"https://a.example/?x=1&amp;y=2\""));
        assert!(html.contains("TAGS=\"work,rust\""));
        assert!(html.contains("A &amp; B"));
        assert!(html.contains("&lt;B&gt;"));
        assert_eq!(parse_netscape(&html), rows);
    }

    #[test]
    fn malformed_markup_is_ignored() {
        assert!(parse_netscape("<A HREF=\"https://a.example\">unterminated").is_empty());
        assert!(parse_netscape("<DL><p></DL>").is_empty());
    }
}
