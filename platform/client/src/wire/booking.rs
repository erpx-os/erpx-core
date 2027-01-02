use super::escape;

pub fn valid_origin(origin: &str) -> bool {
    let Some(rest) = origin.strip_prefix("https://") else {
        return false;
    };
    if rest.is_empty() || rest.contains(['/', '?', '#', '@']) {
        return false;
    }
    let (host, port) = match rest.rsplit_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (rest, None),
    };
    !host.is_empty()
        && !host
            .bytes()
            .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
        && !host.chars().any(|ch| ch.is_whitespace() || ch.is_control())
        && port.is_none_or(|port| {
            (1..=5).contains(&port.len())
                && port.bytes().all(|byte| byte.is_ascii_digit())
                && port.parse::<u16>().is_ok_and(|value| value > 0)
        })
}

pub fn valid_token(token: &str) -> bool {
    !token.is_empty()
        && token.encode_utf16().count() <= 200
        && !token
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
}

pub fn valid_property_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 128
        && !value
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
}

pub fn url(base: &str, slug: &str, action: &str) -> String {
    format!("{base}/api/public/booking/{}/{action}", escape(slug))
}

pub fn date_days(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    if !bytes
        .iter()
        .enumerate()
        .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit())
    {
        return None;
    }
    let year: i64 = text[0..4].parse().ok()?;
    let month: i64 = text[5..7].parse().ok()?;
    let day: i64 = text[8..10].parse().ok()?;
    if !(1..=12).contains(&month) {
        return None;
    }
    let month_days = [
        31,
        if leap(year) { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if day < 1 || day > month_days[(month - 1) as usize] {
        return None;
    }
    Some(days_from_civil(year, month, day))
}

fn leap(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let shifted = if month <= 2 { year - 1 } else { year };
    let era = if shifted >= 0 { shifted } else { shifted - 399 } / 400;
    let yoe = shifted - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

#[cfg(test)]
mod tests {
    use super::{date_days, url, valid_origin, valid_property_id, valid_token};

    #[test]
    fn origin_accepts_exact_https_with_optional_port() {
        assert!(valid_origin("https://acme.example.test"));
        assert!(valid_origin("https://acme.example.test:8443"));
        assert!(valid_origin("https://a.b-c_d.example.test:1"));
    }

    #[test]
    fn origin_rejects_non_exact_shapes() {
        for origin in [
            "",
            "http://acme.example.test",
            "https://",
            "https://acme.example.test/path",
            "https://acme.example.test?x=1",
            "https://acme.example.test#frag",
            "https://user@acme.example.test",
            "https://acme.example.test:0",
            "https://acme.example.test:65536",
            "https://acme.example.test:123456",
            "https://acme.example.test:12a3",
            "https://acme.example.test:",
            "https://:8443",
            "https://acme example.test",
            "https://acme.example.test:8443:9000",
        ] {
            assert!(!valid_origin(origin), "{origin:?}");
        }
    }

    #[test]
    fn token_bounds_use_utf16_units() {
        assert!(valid_token("abc-123_"));
        assert!(valid_token(&"a".repeat(200)));
        assert!(valid_token(&"😀".repeat(100)));
        assert!(!valid_token(""));
        assert!(!valid_token(&"a".repeat(201)));
        assert!(!valid_token(&"😀".repeat(101)));
        assert!(!valid_token("has space"));
        assert!(!valid_token("has\ttab"));
        assert!(!valid_token("has\u{7f}control"));
    }

    #[test]
    fn property_id_bounds_use_chars() {
        assert!(valid_property_id("hotel-1"));
        assert!(valid_property_id(&"ก".repeat(128)));
        assert!(!valid_property_id(""));
        assert!(!valid_property_id(&"a".repeat(129)));
        assert!(!valid_property_id("has space"));
        assert!(!valid_property_id("has\u{1}control"));
    }

    #[test]
    fn url_escapes_slug_and_keeps_action_raw() {
        assert_eq!(
            url("https://api.example.test", "acme", "catalog"),
            "https://api.example.test/api/public/booking/acme/catalog"
        );
        assert_eq!(
            url(
                "https://api.example.test",
                "a/b%c+d e",
                "reservations?attempt=x/y"
            ),
            "https://api.example.test/api/public/booking/a%2Fb%25c%2Bd%20e/reservations?attempt=x/y"
        );
        assert_eq!(
            url("", "ก", "catalog"),
            "/api/public/booking/%E0%B8%81/catalog"
        );
    }

    #[test]
    fn date_days_counts_from_epoch() {
        assert_eq!(date_days("1970-01-01"), Some(0));
        assert_eq!(date_days("1970-01-02"), Some(1));
        assert_eq!(date_days("1969-12-31"), Some(-1));
        assert_eq!(date_days("2024-02-29"), Some(19_782));
        assert_eq!(date_days("2000-02-29"), Some(11_016));
    }

    #[test]
    fn date_days_rejects_invalid_dates() {
        for text in [
            "",
            "2026-1-01",
            "2026/01/01",
            "2026-01-1x",
            "2026-13-01",
            "2026-00-10",
            "2026-01-00",
            "2026-01-32",
            "2026-04-31",
            "2026-02-29",
            "1900-02-29",
            "2026-02-30",
            "abcd-01-01",
            "2026-01-01 ",
        ] {
            assert_eq!(date_days(text), None, "{text:?}");
        }
    }
}
