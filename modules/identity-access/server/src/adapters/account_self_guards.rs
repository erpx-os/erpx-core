//! Transitional Better Auth catch-all guards, consolidated from the
//! TypeScript `/api/auth/{...all}` route and the session reader that
//! shares its cookie test. Pure pre-dispatch predicates only: native
//! session resolution stays in `account_http` (`authority`/`presented`
//! with the `account_self_http` handlers), and the Better Auth handler
//! itself is not ported. The composition crate decides when the legacy
//! branch is retired; until then these functions reproduce the TS wire
//! decisions exactly, quirks included.

/// `GET /api/auth/list-sessions` — TS legacy-set member (`route.ts:8`).
pub const LIST_SESSIONS_PATH: &str = "/api/auth/list-sessions";
/// `POST /api/auth/update-user` — TS legacy-set member (`route.ts:8`).
pub const UPDATE_USER_PATH: &str = "/api/auth/update-user";

/// TS fail-closed reply for a legacy path with no admitted cookie name
/// (`route.ts:14`): status, error code/message, and cache header.
pub const UNAUTHORIZED_STATUS: u16 = 401;
pub const UNAUTHORIZED_CODE: &str = "UNAUTHORIZED";
pub const UNAUTHORIZED_MESSAGE: &str = "Sign in to continue.";
pub const UNAUTHORIZED_CACHE_CONTROL: &str = "private, no-store";

/// Which transport serves an `/api/auth/*` request today.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthCatchAllTarget {
    /// One of the two declared endpoints still delegated to the
    /// Better Auth handler by the TS catch-all.
    LegacyBetterAuth,
    /// Everything else, forwarded untouched to the native transport.
    NativePassthrough,
}

/// Exact-path membership in the TS legacy set. No trailing-slash or
/// case tolerance, matching `legacy.has(url.pathname)` (`route.ts:11`).
pub fn classify_auth_catch_all_target(path: &str) -> AuthCatchAllTarget {
    if is_legacy_auth_path(path) {
        AuthCatchAllTarget::LegacyBetterAuth
    } else {
        AuthCatchAllTarget::NativePassthrough
    }
}

pub fn is_legacy_auth_path(path: &str) -> bool {
    path == LIST_SESSIONS_PATH || path == UPDATE_USER_PATH
}

fn is_js_space(byte: u8) -> bool {
    // ASCII subset of the JS `\s` class; cookie headers are visible
    // ASCII at this layer, so the Unicode remainder cannot occur.
    matches!(byte, b'\t' | b'\n' | 0x0b | 0x0c | b'\r' | b' ')
}

fn starts_with(bytes: &[u8], at: usize, literal: &str) -> bool {
    bytes.len().saturating_sub(at) >= literal.len()
        && bytes[at..at + literal.len()] == *literal.as_bytes()
}

/// End offset of the cookie-name group at `start`, reproducing
/// `(?:(?:__Secure-)?better-auth|erpx-[a-z0-9_-]+)\.session_token`
/// with JS alternation/backtracking order. No trailing boundary, so
/// `...session_token_multi-…` also matches, as in TS.
fn legacy_name_end(bytes: &[u8], start: usize) -> Option<usize> {
    let secure = if starts_with(bytes, start, "__Secure-") {
        Some(start + "__Secure-".len())
    } else {
        None
    };
    for base in secure.into_iter().chain(std::iter::once(start)) {
        if starts_with(bytes, base, "better-auth") {
            let end = base + "better-auth".len();
            if starts_with(bytes, end, ".session_token") {
                return Some(end + ".session_token".len());
            }
        }
    }
    if starts_with(bytes, start, "erpx-") {
        let first = start + "erpx-".len();
        let mut end = first;
        while end < bytes.len() && matches!(bytes[end], b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-') {
            end += 1;
        }
        if end > first && starts_with(bytes, end, ".session_token") {
            return Some(end + ".session_token".len());
        }
    }
    None
}

/// First cookie name admitted by the TS regex at `route.ts:13` /
/// `native-session.ts:38`:
/// `/(?:^|;\s*)(?:(?:__Secure-)?better-auth|erpx-[a-z0-9_-]+)\.session_token/`.
/// Returns the matched name slice (through `.session_token`).
/// Faithful quirk: the anchor must precede the whole name, so the
/// native `__Secure-erpx-account.session_token` cookie (and the
/// `__Host-erpx-product` cookie) never match — only the insecure
/// `erpx-…` spellings and the default `better-auth` spellings do.
pub fn legacy_session_cookie_name(cookie_header: &str) -> Option<&str> {
    let bytes = cookie_header.as_bytes();
    let mut candidate =
        |start: usize| legacy_name_end(bytes, start).map(|end| &cookie_header[start..end]);
    if let Some(name) = candidate(0) {
        return Some(name);
    }
    for (index, byte) in bytes.iter().enumerate() {
        if *byte != b';' {
            continue;
        }
        let mut start = index + 1;
        while start < bytes.len() && is_js_space(bytes[start]) {
            start += 1;
        }
        if let Some(name) = candidate(start) {
            return Some(name);
        }
    }
    None
}

pub fn has_legacy_session_cookie(cookie_header: &str) -> bool {
    legacy_session_cookie_name(cookie_header).is_some()
}

/// TS origin derivation at `route.ts:15`: the `origin` header when
/// present (even when empty), else `https://` plus the `host` header
/// when present, else the request URL host. Callers pass
/// `one_header` results, so duplicate headers are already refused
/// by `account_http::one_header`, not here.
pub fn derive_legacy_origin(origin: Option<&str>, host: Option<&str>, url_host: &str) -> String {
    match origin {
        Some(origin) => origin.to_owned(),
        None => format!("https://{}", host.unwrap_or(url_host)),
    }
}

/// Outcome of the TS catch-all guard (`route.ts:9-16`) for one request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LegacyGuardDecision {
    /// Not a legacy path: forward to the native transport untouched.
    NativePassthrough,
    /// Legacy path without an admitted cookie name. Reply fields are
    /// [`UNAUTHORIZED_STATUS`]/[`UNAUTHORIZED_CODE`]/
    /// [`UNAUTHORIZED_MESSAGE`]/[`UNAUTHORIZED_CACHE_CONTROL`].
    Unauthorized,
    /// Legacy path with an admitted cookie name; `origin` is the
    /// value the TS route passed to `createAuth(origin)`.
    Legacy { origin: String },
}

/// The full `route.ts` decision, in TS order: path split first, then
/// cookie-name admission, then origin derivation.
pub fn guard_legacy_auth_request(
    path: &str,
    cookie_header: &str,
    origin: Option<&str>,
    host: Option<&str>,
    url_host: &str,
) -> LegacyGuardDecision {
    if !is_legacy_auth_path(path) {
        return LegacyGuardDecision::NativePassthrough;
    }
    if !has_legacy_session_cookie(cookie_header) {
        return LegacyGuardDecision::Unauthorized;
    }
    LegacyGuardDecision::Legacy {
        origin: derive_legacy_origin(origin, host, url_host),
    }
}

/// The `native-session.ts:38-40` session-source test: a legacy cookie
/// name is only enough when the request origin is also on the
/// configured allowlist (`BETTER_AUTH_URL`, public origin, Front
/// POS/PMS origins; the caller filters empty entries as TS does).
/// An absent or empty origin never qualifies.
pub fn legacy_ba_session_origin_allowed(
    cookie_header: &str,
    origin: Option<&str>,
    allowed_origins: &[&str],
) -> bool {
    let Some(origin) = origin.filter(|value| !value.is_empty()) else {
        return false;
    };
    has_legacy_session_cookie(cookie_header) && allowed_origins.contains(&origin)
}

/// Exact host/origin pair `shouldProjectContributorAuth` accepts
/// (`contributor-auth-response.ts:4-6`).
pub const CONTRIBUTOR_PROFILE_HOST: &str = "account.erpx.localhost:3443";
pub const CONTRIBUTOR_PROFILE_ORIGIN: &str = "https://account.erpx.localhost:3443";

pub fn should_project_contributor_auth(profile: bool, host: Option<&str>, origin: &str) -> bool {
    profile && host == Some(CONTRIBUTOR_PROFILE_HOST) && origin == CONTRIBUTOR_PROFILE_ORIGIN
}

/// Front-host `/api/auth/` admission from `platform/workplace/src/proxy.ts:224`:
/// `/^\/api\/auth\/(?:sign-in(?:\/email|\/social)?|sign-out|get-session|forget-password|request-password-reset|reset-password|send-verification-email|verify-email|callback\/directory-[a-f0-9-]{36})(?:\/|$)/i`.
/// Case-insensitive; the matched alternative must be followed by `/`
/// or end-of-string. Regex backtracking is preserved: longer
/// `sign-in/…` alternatives fail over to bare `sign-in` plus `/`.
/// The 36 directory characters are any `[a-f0-9-]`, not a shaped UUID.
pub fn front_host_auth_admitted(path: &str) -> bool {
    let Some(rest) = strip_prefix_ignore_case(path, "/api/auth/") else {
        return false;
    };
    let lower = rest.to_ascii_lowercase();
    let boundary = |end: usize| end == lower.len() || lower.as_bytes()[end] == b'/';
    for candidate in [
        "sign-in/email",
        "sign-in/social",
        "sign-in",
        "sign-out",
        "get-session",
        "forget-password",
        "request-password-reset",
        "reset-password",
        "send-verification-email",
        "verify-email",
    ] {
        if lower.starts_with(candidate) && boundary(candidate.len()) {
            return true;
        }
    }
    if let Some(id) = lower.strip_prefix("callback/directory-") {
        let bytes = id.as_bytes();
        // Exactly 36 id characters, then `/` or end (the `(?:/|$)`
        // after a fixed-count `{36}` cannot backtrack shorter).
        if bytes.len() >= 36
            && bytes[..36]
                .iter()
                .all(|byte| matches!(byte, b'a'..=b'f' | b'0'..=b'9' | b'-'))
            && (bytes.len() == 36 || bytes[36] == b'/')
        {
            return true;
        }
    }
    false
}

fn strip_prefix_ignore_case<'a>(value: &'a str, prefix: &str) -> Option<&'a str> {
    let bytes = value.as_bytes();
    if bytes.len() >= prefix.len() && bytes[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
    {
        // The prefix matched ASCII-case-insensitively, so byte
        // `prefix.len()` is a char boundary.
        Some(&value[prefix.len()..])
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_only_the_two_legacy_paths() {
        assert_eq!(
            classify_auth_catch_all_target(LIST_SESSIONS_PATH),
            AuthCatchAllTarget::LegacyBetterAuth
        );
        assert_eq!(
            classify_auth_catch_all_target(UPDATE_USER_PATH),
            AuthCatchAllTarget::LegacyBetterAuth
        );
        for path in [
            "/api/auth/get-session",
            "/api/auth/sign-in/email",
            "/api/auth/sign-up/email",
            "/api/auth/list-sessions/",
            "/api/auth/List-Sessions",
            "/api/auth/list-sessions/extra",
            "/api/v1/account/security",
            "",
        ] {
            assert_eq!(
                classify_auth_catch_all_target(path),
                AuthCatchAllTarget::NativePassthrough,
                "{path}"
            );
            assert!(!is_legacy_auth_path(path), "{path}");
        }
    }

    #[test]
    fn cookie_name_admission_matches_ts_regex() {
        for header in [
            "better-auth.session_token=abc",
            "__Secure-better-auth.session_token=abc",
            "erpx-account.session_token=abc",
            "erpx-holding.session_token=abc",
            "erpx-a_b-c9.session_token=abc",
            "other=1; erpx-account.session_token=abc",
            "other=1;erpx-account.session_token=abc",
            "other=1;\terpx-account.session_token=abc",
            // No trailing boundary in the TS regex.
            "erpx-account.session_token_multi-xyz=abc",
            "better-auth.session_tokenXYZ=abc",
        ] {
            assert!(has_legacy_session_cookie(header), "{header}");
        }
        assert_eq!(
            legacy_session_cookie_name("a=1; __Secure-better-auth.session_token=zz"),
            Some("__Secure-better-auth.session_token")
        );
        assert_eq!(
            legacy_session_cookie_name("erpx-account.session_token_multi-x=zz"),
            Some("erpx-account.session_token")
        );
    }

    #[test]
    fn cookie_name_admission_rejects_non_ts_names() {
        for header in [
            "",
            "other=1",
            // Faithful TS quirk: the anchor precedes `__Secure-`, and
            // the `erpx-` alternative cannot start mid-name, so the
            // native account cookie never passes this guard.
            "__Secure-erpx-account.session_token=abc",
            "__Host-erpx-product=abc",
            "other=1; __Secure-erpx-account.session_token=abc",
            "ERPX-account.session_token=abc",
            "Better-Auth.session_token=abc",
            "erpx-.session_token=abc",
            "erpx-account.other=abc",
            "better-auth.session_tok=abc",
            "xbetter-auth.session_token=abc",
            "other=1; xbetter-auth.session_token=abc",
        ] {
            assert!(!has_legacy_session_cookie(header), "{header}");
        }
    }

    #[test]
    fn derive_origin_prefers_header_then_host_then_url_host() {
        assert_eq!(
            derive_legacy_origin(Some("https://issuer.test"), Some("h.test"), "u.test"),
            "https://issuer.test"
        );
        // Present-but-empty headers win, as JS `??` keeps "".
        assert_eq!(derive_legacy_origin(Some(""), Some("h.test"), "u.test"), "");
        assert_eq!(
            derive_legacy_origin(None, Some("h.test"), "u.test"),
            "https://h.test"
        );
        assert_eq!(derive_legacy_origin(None, Some(""), "u.test"), "https://");
        assert_eq!(derive_legacy_origin(None, None, "u.test"), "https://u.test");
    }

    #[test]
    fn guard_decision_follows_ts_order() {
        // Non-legacy paths pass through regardless of cookies.
        assert_eq!(
            guard_legacy_auth_request("/api/auth/get-session", "", None, None, "u.test"),
            LegacyGuardDecision::NativePassthrough
        );
        assert_eq!(
            guard_legacy_auth_request(LIST_SESSIONS_PATH, "", None, None, "u.test"),
            LegacyGuardDecision::Unauthorized
        );
        assert_eq!(
            guard_legacy_auth_request(
                UPDATE_USER_PATH,
                "erpx-account.session_token=abc",
                None,
                Some("h.test"),
                "u.test"
            ),
            LegacyGuardDecision::Legacy {
                origin: "https://h.test".into()
            }
        );
        assert_eq!(
            (
                UNAUTHORIZED_STATUS,
                UNAUTHORIZED_CODE,
                UNAUTHORIZED_MESSAGE,
                UNAUTHORIZED_CACHE_CONTROL
            ),
            (
                401,
                "UNAUTHORIZED",
                "Sign in to continue.",
                "private, no-store"
            )
        );
    }

    #[test]
    fn legacy_ba_session_requires_cookie_and_allowlisted_origin() {
        let allowed = ["https://issuer.test", "https://front.example.test"];
        let cookie = "better-auth.session_token=abc";
        assert!(legacy_ba_session_origin_allowed(
            cookie,
            Some("https://issuer.test"),
            &allowed
        ));
        assert!(!legacy_ba_session_origin_allowed(
            cookie,
            Some("https://other.test"),
            &allowed
        ));
        assert!(!legacy_ba_session_origin_allowed(cookie, None, &allowed));
        assert!(!legacy_ba_session_origin_allowed(
            cookie,
            Some(""),
            &allowed
        ));
        assert!(!legacy_ba_session_origin_allowed(
            "",
            Some("https://issuer.test"),
            &allowed
        ));
        // The native cookie never qualifies, even from an allowed origin.
        assert!(!legacy_ba_session_origin_allowed(
            "__Secure-erpx-account.session_token=abc",
            Some("https://issuer.test"),
            &allowed
        ));
    }

    #[test]
    fn contributor_projection_requires_exact_profile_host_and_origin() {
        assert!(should_project_contributor_auth(
            true,
            Some(CONTRIBUTOR_PROFILE_HOST),
            CONTRIBUTOR_PROFILE_ORIGIN
        ));
        assert!(!should_project_contributor_auth(
            false,
            Some(CONTRIBUTOR_PROFILE_HOST),
            CONTRIBUTOR_PROFILE_ORIGIN
        ));
        assert!(!should_project_contributor_auth(
            true,
            None,
            CONTRIBUTOR_PROFILE_ORIGIN
        ));
        assert!(!should_project_contributor_auth(
            true,
            Some(CONTRIBUTOR_PROFILE_HOST),
            "http://account.erpx.localhost:3443"
        ));
        assert!(!should_project_contributor_auth(
            true,
            Some("account.erpx.localhost"),
            CONTRIBUTOR_PROFILE_ORIGIN
        ));
    }

    #[test]
    fn front_host_admission_matches_allowlist() {
        let id36 = "0123456789abcdef0123456789abcdef0123";
        assert_eq!(id36.len(), 36);
        for path in [
            "/api/auth/sign-in",
            "/api/auth/sign-in/email",
            "/api/auth/sign-in/social",
            "/api/auth/sign-out",
            "/api/auth/get-session",
            "/api/auth/forget-password",
            "/api/auth/request-password-reset",
            "/api/auth/reset-password",
            "/api/auth/reset-password/some-token",
            "/api/auth/send-verification-email",
            "/api/auth/verify-email",
            "/api/auth/SIGN-IN/EMAIL",
            "/api/auth/sign-out/",
            // Regex backtracking: `sign-in` + `/` boundary.
            "/api/auth/sign-in/emailx",
            "/api/auth/sign-in/anything",
        ] {
            assert!(front_host_auth_admitted(path), "{path}");
        }
        assert!(front_host_auth_admitted(&format!(
            "/api/auth/callback/directory-{id36}"
        )));
        assert!(front_host_auth_admitted(&format!(
            "/api/auth/callback/directory-{id36}/extra"
        )));

        for path in [
            "/api/auth",
            "/api/auth/",
            "/api/auth/sign-up/email",
            "/api/auth/list-sessions",
            "/api/auth/update-user",
            "/api/auth/sign-outx",
            "/api/auth/sign-inx",
            "/api/v1/account/security",
            "",
        ] {
            assert!(!front_host_auth_admitted(path), "{path}");
        }
        // 35 and 37 id characters both fail the fixed `{36}` + boundary.
        assert!(!front_host_auth_admitted(&format!(
            "/api/auth/callback/directory-{}",
            &id36[..35]
        )));
        assert!(!front_host_auth_admitted(&format!(
            "/api/auth/callback/directory-{id36}a"
        )));
        assert!(!front_host_auth_admitted(&format!(
            "/api/auth/callback/directory-{}g",
            &id36[..35]
        )));
    }
}
