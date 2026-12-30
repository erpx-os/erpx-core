//! Pure rules for the account-host enrollment continuation.
//!
//! Mirrors the retired TS page helpers exactly: the closed
//! `/legal-portal/continue?holding=..&share=..` return
//! (`legalEnrollmentReturnPath`, reused from the native portal domain so
//! the two slices cannot drift), `publicSurfaceTarget` /
//! `publicSurfaceLaunchPath` (`domain/public-surface-entry.ts`) and
//! `safeProductReturnPath` (`platform/contracts/product-return-path.ts`).
//! No I/O, no SQL and no origin configuration belong in this file: the
//! account origin and the legal-portal handoff are composition facts.


pub const CONTINUATION_PATH: &str = "/legal-portal/continue";
pub const LOGIN_PATH: &str = "/login";
pub const LAUNCH_PATH: &str = "/public/launch";
const MAX_SURFACE_UNITS: usize = 2000;
const MAX_SAFE_UNITS: usize = 4096;
const CREDENTIAL_PARAMS: [&str; 5] = ["code", "state", "token", "session_token", "_rsc"];

pub const MAX_RETURN_PATH_CHARS: usize = 2000;
pub const MAX_RETURN_HOLDING_CHARS: usize = 100;
pub const MAX_RETURN_SHARE_CHARS: usize = 200;

fn return_token_ok(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.chars().count() <= max
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// `legalEnrollmentReturnPath` (`domain/public-surface-entry.ts`, imported
/// by the retired enroll route): accepts only the closed
/// `/legal-portal/continue?holding=..&share=..` return, normalized to
/// holding-then-share order; every other shape is `None`, never repaired.
pub fn legal_enrollment_return_path(value: &str) -> Option<String> {
    if value.is_empty()
        || value.encode_utf16().count() > MAX_RETURN_PATH_CHARS
        || !value.starts_with("/legal-portal/continue?")
        || value
            .chars()
            .any(|c| c == '\\' || c.is_whitespace() || (c as u32) < 0x20 || (c as u32) == 0x7f)
    {
        return None;
    }
    strict_decode(value, false)?;
    let (before_hash, fragment) = match value.split_once('#') {
        Some((before, frag)) => (before, frag),
        None => (value, ""),
    };
    if !fragment.is_empty() {
        return None;
    }
    let query = before_hash.strip_prefix("/legal-portal/continue?")?;
    let mut holding: Option<String> = None;
    let mut share: Option<String> = None;
    for pair in query.split('&') {
        let (raw_key, raw_value) = pair.split_once('=').unwrap_or((pair, ""));
        let key = strict_decode(raw_key, true)?;
        let decoded = strict_decode(raw_value, true)?;
        match (key.as_str(), &mut holding, &mut share) {
            ("holding", slot, _) if slot.is_none() => *slot = Some(decoded),
            ("share", _, slot) if slot.is_none() => *slot = Some(decoded),
            _ => return None,
        }
    }
    let holding = holding?;
    let share = share?;
    if !return_token_ok(&holding, MAX_RETURN_HOLDING_CHARS)
        || !return_token_ok(&share, MAX_RETURN_SHARE_CHARS)
    {
        return None;
    }
    Some(format!(
        "/legal-portal/continue?holding={}&share={}",
        form_encode(&holding),
        form_encode(&share)
    ))
}

pub fn encode_uri_component(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        let plain = byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            );
        if plain {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// The product-bridge continuation target (`legalEnrollmentContinuation`):
/// ``/legal-portal/${encodeURIComponent(slug)}?share=${id}`` with the id
/// form-encoded by `URLSearchParams`. The retired TS built exactly this
/// string and the wave-4 bridge shape-pins the native reply to it.
pub fn portal_continue_target(holding_slug: &str, source_id: &str) -> String {
    format!(
        "/legal-portal/{}?share={}",
        encode_uri_component(holding_slug),
        form_encode(source_id)
    )
}

/// The closed continuation return, normalized to holding-then-share
/// order exactly like `legalEnrollmentReturnPath`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ContinuationReturn {
    pub holding: String,
    pub share: String,
    pub continuation: String,
}

fn hex_value(byte: u8) -> Option<u8> {
    (byte as char).to_digit(16).map(|value| value as u8)
}

/// `decodeURIComponent` (or `URLSearchParams` decoding when `form`):
/// returns `None` only on a malformed escape or invalid UTF-8, which is
/// exactly when JS throws.
fn strict_decode(value: &str, form: bool) -> Option<String> {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' => {
                let high = hex_value(*bytes.get(index + 1)?)?;
                let low = hex_value(*bytes.get(index + 2)?)?;
                decoded.push(high * 16 + low);
                index += 3;
            }
            b'+' if form => {
                decoded.push(b' ');
                index += 1;
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(decoded).ok()
}

/// `URLSearchParams` form encoding: space becomes `+`, and every byte
/// except `A-Za-z0-9*-._` is percent-encoded over the UTF-8 bytes.
pub(crate) fn form_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte == b' ' {
            encoded.push('+');
        } else if byte.is_ascii_alphanumeric() || matches!(byte, b'*' | b'-' | b'.' | b'_') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// Parse `path?query` through the closed return-path rule. The holding
/// and share come from the normalized continuation, so they are exactly
/// the single decoded values the TS page read with `searchParams.get`.
pub fn parse_return(path_and_query: &str) -> Option<ContinuationReturn> {
    let continuation = legal_enrollment_return_path(path_and_query)?;
    let query = continuation.strip_prefix("/legal-portal/continue?")?;
    let mut holding = None;
    let mut share = None;
    for pair in query.split('&') {
        let (raw_key, raw_value) = pair.split_once('=').unwrap_or((pair, ""));
        let key = strict_decode(raw_key, true)?;
        let value = strict_decode(raw_value, true)?;
        match (key.as_str(), &mut holding, &mut share) {
            ("holding", slot, _) if slot.is_none() => *slot = Some(value),
            ("share", _, slot) if slot.is_none() => *slot = Some(value),
            _ => return None,
        }
    }
    Some(ContinuationReturn {
        holding: holding?,
        share: share?,
        continuation,
    })
}

fn query_without_credentials(search: &str) -> String {
    search
        .split('&')
        .filter(|pair| !pair.is_empty())
        .filter(|pair| {
            let name = pair.split('=').next().unwrap_or_default();
            let decoded = strict_decode(name, true).unwrap_or_default();
            !CREDENTIAL_PARAMS.contains(&decoded.as_str())
        })
        .collect::<Vec<_>>()
        .join("&")
}

fn identifier_ok(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// `publicSurfaceTarget`: classify one exact tenant workflow path and
/// strip callback credentials. `None` for every other shape, including
/// the reserved `enroll` and `continue` legal-portal segments. The raw
/// pathname is matched (JS `url.pathname` keeps percent-escapes), and
/// raw or escaped `.` / `..` segments are refused because the WHATWG
/// parser would have resolved them away from the raw split.
fn surface_target(value: &str) -> Option<(&'static str, String)> {
    if value.encode_utf16().count() > MAX_SURFACE_UNITS
        || !value.starts_with('/')
        || value.starts_with("//")
        || value
            .chars()
            .any(|c| c == '\\' || c.is_whitespace() || (c as u32) < 0x20 || (c as u32) == 0x7f)
    {
        return None;
    }
    let decoded = strict_decode(value, false)?;
    if decoded.starts_with("//")
        || decoded
            .chars()
            .any(|c| c == '\\' || (c as u32) < 0x20 || (c as u32) == 0x7f)
    {
        return None;
    }
    let pathname = value.split(['?', '#']).next().unwrap_or_default();
    for segment in pathname.split('/') {
        if let Some(part) = strict_decode(segment, false)
            && (part == "." || part == "..")
        {
            return None;
        }
    }
    let parts: Vec<&str> = pathname.split('/').collect();
    let seg = |index: usize| parts.get(index).copied().unwrap_or_default();
    let host = if seg(0).is_empty()
        && seg(1) == "book"
        && identifier_ok(seg(2))
        && (parts.len() == 3 || (parts.len() == 4 && identifier_ok(seg(3))))
    {
        "booking"
    } else if seg(0).is_empty()
        && seg(1) == "customer-portal"
        && identifier_ok(seg(2))
        && (parts.len() == 3 || (parts.len() == 4 && seg(3) == "tickets"))
    {
        "portal"
    } else if seg(0).is_empty()
        && seg(1) == "legal-portal"
        && identifier_ok(seg(2))
        && seg(2) != "enroll"
        && seg(2) != "continue"
        && parts.len() == 3
    {
        "legal-portal"
    } else if seg(0).is_empty()
        && seg(1) == "forms"
        && identifier_ok(seg(2))
        && identifier_ok(seg(3))
        && parts.len() == 4
    {
        "forms"
    } else {
        return None;
    };
    let (before_hash, hash) = match value.split_once('#') {
        Some((before, frag)) => (before, format!("#{frag}")),
        None => (value, String::new()),
    };
    let search = before_hash
        .strip_prefix(pathname)
        .and_then(|rest| rest.strip_prefix('?'))
        .unwrap_or_default();
    let kept = query_without_credentials(search);
    let target = if kept.is_empty() {
        format!("{pathname}{hash}")
    } else {
        format!("{pathname}?{kept}{hash}")
    };
    Some((host, target))
}

/// Contracts `safeProductReturnPath`: a navigation hint only, defaulting
/// to `/`. Callback credentials are stripped and SSO/API entry paths
/// refused; the fragment never survives.
pub fn safe_path(value: &str) -> String {
    if value.is_empty()
        || value.encode_utf16().count() > MAX_SAFE_UNITS
        || !value.starts_with('/')
        || value.starts_with("//")
        || value
            .chars()
            .any(|c| c == '\\' || c.is_whitespace() || (c as u32) < 0x20 || (c as u32) == 0x7f)
    {
        return "/".into();
    }
    let Some(decoded) = strict_decode(value, false) else {
        return "/".into();
    };
    if decoded.starts_with("//")
        || decoded
            .chars()
            .any(|c| c == '\\' || (c as u32) < 0x20 || (c as u32) == 0x7f)
    {
        return "/".into();
    }
    let pathname = value.split(['?', '#']).next().unwrap_or_default();
    let decoded_path = strict_decode(pathname, false).unwrap_or_default();
    for blocked in ["sso", "api/auth", "login", "product-entry"] {
        let prefix = format!("/{blocked}");
        if decoded_path == prefix || decoded_path.starts_with(&format!("{prefix}/")) {
            return "/".into();
        }
    }
    let search = value
        .split('#')
        .next()
        .unwrap_or_default()
        .strip_prefix(pathname)
        .and_then(|rest| rest.strip_prefix('?'))
        .unwrap_or_default();
    let kept = query_without_credentials(search);
    if kept.is_empty() {
        pathname.to_owned()
    } else {
        format!("{pathname}?{kept}")
    }
}

/// `publicSurfaceLaunchPath`: only portal and legal-portal tenant
/// targets launch; anything else, or a target that safes to `/`, is
/// `None` (the TS page answers 404 for those).
pub fn launch_path(value: &str) -> Option<String> {
    let (host, target) = surface_target(value)?;
    if host != "portal" && host != "legal-portal" {
        return None;
    }
    let launch = format!("{LAUNCH_PATH}?next={}", form_encode(&target));
    let next = safe_path(&launch);
    (next != "/").then_some(next)
}

/// Normalize a bare `scheme://authority` origin (one optional trailing
/// slash). Configured product origins are always bare; anything with a
/// path, query, fragment or userinfo is refused fail-closed.
pub fn bare_origin(origin: &str) -> Option<String> {
    let origin = origin.trim_end_matches('/');
    let (scheme, authority) = origin.split_once("://")?;
    if scheme != "http" && scheme != "https" {
        return None;
    }
    if authority.is_empty()
        || authority.contains(['/', '?', '#', '@'])
        || authority
            .chars()
            .any(|c| c.is_whitespace() || (c as u32) < 0x20 || (c as u32) == 0x7f)
    {
        return None;
    }
    Some(origin.to_owned())
}

/// The TS login recovery: `new URL('/login', origin)` with
/// `searchParams.set('next', continuation)`.
pub fn login_url(origin: &str, continuation: &str) -> Option<String> {
    let origin = bare_origin(origin)?;
    Some(format!(
        "{origin}{LOGIN_PATH}?next={}",
        form_encode(continuation)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn return_path_normalizes_order_and_rejects_every_other_shape() {
        let parsed = parse_return("/legal-portal/continue?share=share-1&holding=acme").unwrap();
        assert_eq!(parsed.holding, "acme");
        assert_eq!(parsed.share, "share-1");
        assert_eq!(
            parsed.continuation,
            "/legal-portal/continue?holding=acme&share=share-1"
        );
        for bad in [
            "/legal-portal/continue?holding=acme",
            "/legal-portal/continue?holding=acme&share=a&share=b",
            "/legal-portal/continue?holding=acme&share=a&token=secret",
            "/legal-portal/continue?holding=../foreign&share=share",
            "/legal-portal/continue?holding=acme&share=share#frag",
            "/legal-portal/h001?share=share",
            "https://evil.test/legal-portal/continue?holding=acme&share=share",
            "/legal-portal/continue?holding=acme&share=has space",
        ] {
            assert_eq!(parse_return(bad), None, "{bad}");
        }
        let long_holding = format!("/legal-portal/continue?holding={}&share=s", "h".repeat(101));
        assert_eq!(parse_return(&long_holding), None);
        let long_share = format!(
            "/legal-portal/continue?holding=acme&share={}",
            "s".repeat(201)
        );
        assert_eq!(parse_return(&long_share), None);
        // Delegation: the closed rule from the native portal domain decides.
        assert_eq!(
            parse_return("/legal-portal/continue?holding=acme&share=s-1").map(|r| r.continuation),
            legal_enrollment_return_path("/legal-portal/continue?holding=acme&share=s-1")
        );
    }

    #[test]
    fn launch_path_builds_the_tenant_launch_and_strips_credentials() {
        assert_eq!(
            launch_path("/legal-portal/acme?share=share-1").as_deref(),
            Some("/public/launch?next=%2Flegal-portal%2Facme%3Fshare%3Dshare-1")
        );
        assert_eq!(
            launch_path("/customer-portal/h001/tickets?tag=one&token=secret#t1").as_deref(),
            Some("/public/launch?next=%2Fcustomer-portal%2Fh001%2Ftickets%3Ftag%3Done%23t1")
        );
        for bad in [
            "/legal-portal/enroll?share=share-1",
            "/legal-portal/continue?share=share-1",
            "/legal-portal/acme/extra?share=share-1",
            "/book/h001",
            "/forms/h001/form1",
            "//evil.test/legal-portal/acme",
            "/legal-portal/%2e%2e",
            "/x/../legal-portal/acme",
            "/legal-portal/acme%2fextra",
            "/legal-portal/acme?x=%00",
        ] {
            assert_eq!(launch_path(bad), None, "{bad}");
        }
        let overlong = format!("/legal-portal/acme?share={}", "s".repeat(2100));
        assert_eq!(launch_path(&overlong), None);
    }

    #[test]
    fn safe_path_refuses_entry_paths_and_strips_credentials() {
        assert_eq!(
            safe_path("/public/launch?next=%2Flegal-portal%2Facme"),
            "/public/launch?next=%2Flegal-portal%2Facme"
        );
        assert_eq!(
            safe_path("/legal-portal/acme?share=s&state=x&_rsc=y"),
            "/legal-portal/acme?share=s"
        );
        for blocked in [
            "/login",
            "/login/again",
            "/sso/start",
            "/api/auth/callback",
            "/product-entry",
            "//evil.test/x",
            "",
            "/bad%zz",
        ] {
            assert_eq!(safe_path(blocked), "/", "{blocked}");
        }
    }

    #[test]
    fn login_url_uses_the_bare_origin_and_form_encodes_next() {
        assert_eq!(
            login_url(
                "https://account.example.test",
                "/legal-portal/continue?holding=acme&share=s"
            )
            .as_deref(),
            Some(
                "https://account.example.test/login?next=%2Flegal-portal%2Fcontinue%3Fholding%3Dacme%26share%3Ds"
            )
        );
        assert_eq!(
            login_url("https://account.example.test/", "/login").as_deref(),
            Some("https://account.example.test/login?next=%2Flogin")
        );
        for bad in [
            "",
            "https://",
            "account.example.test",
            "https://user@account.example.test",
            "https://account.example.test/path",
            "ftp://account.example.test",
        ] {
            assert_eq!(login_url(bad, "/x"), None, "{bad}");
        }
    }
}
