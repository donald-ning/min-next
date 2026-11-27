//! Site identity for tabs and the new-tab page: host, avatar color, initial.

const AVATAR_COLORS: [u32; 6] = [0x7b9acc, 0x8fb98f, 0xcf9b6b, 0xa38bc4, 0x6fb3b8, 0xc98a8a];

/// Host shown for a URL, without a leading `www.`.
pub(crate) fn host(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|parsed| {
            parsed
                .host_str()
                .map(|host| host.trim_start_matches("www.").to_string())
        })
        .unwrap_or_else(|| url.to_string())
}

/// Stable avatar color for a host (Min uses a fixed palette per site).
pub(crate) fn color(host: &str) -> u32 {
    let hash = host
        .bytes()
        .fold(0u32, |hash, byte| hash.wrapping_mul(31) + byte as u32);
    AVATAR_COLORS[hash as usize % AVATAR_COLORS.len()]
}

/// First alphanumeric host character, uppercased; `•` when there is none.
pub(crate) fn initial(host: &str) -> char {
    host.chars()
        .find(|ch| ch.is_alphanumeric())
        .unwrap_or('•')
        .to_uppercase()
        .next()
        .unwrap_or('•')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derives_hosts_without_www() {
        assert_eq!(host("https://www.example.com/a"), "example.com");
        assert_eq!(host("https://sub.example.org/"), "sub.example.org");
        assert_eq!(host("not a url"), "not a url");
    }

    #[test]
    fn initials_prefer_the_first_alphanumeric_host_character() {
        assert_eq!(initial("example.com"), 'E');
        assert_eq!(initial("123.net"), '1');
        assert_eq!(initial(""), '•');
    }

    #[test]
    fn colors_are_stable() {
        assert_eq!(color("example.com"), color("example.com"));
        assert!(AVATAR_COLORS.contains(&color("example.com")));
    }
}
