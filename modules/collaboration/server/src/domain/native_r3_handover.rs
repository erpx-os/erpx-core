//! Pure request contract for the public handover routes:
//! `GET|POST /api/v1/holdings/{holdingSlug}/handover` and their native
//! transport twin `GET|POST /api/v1/holdings/{holdingSlug}/feed/handovers`.
//!
//! Parity source is the retained TS route wrapper
//! (`products/apps/ui/src/routes/api/v1/holdings/[holdingSlug]/handover/route.ts`):
//! the public POST runs the strict origin check, then the publish-key rule
//! `/^[a-f0-9-]{36}$/i` on `Idempotency-Key`, before body parsing; public
//! replies pass through `canonicalDestinationLinks`. The HTTP handlers in
//! `crate::adapters::social_http` enforce these rules today
//! (`is_public_handover`, `valid_publish_key`); this module names the same
//! rules once for the deletion-bound `native_r3_handover` entry point so
//! the lead can dedupe the inline copies when wiring the modules. No SQL
//! or I/O lives here.

/// Public handover route (axum form of the register path
/// `/api/v1/holdings/{holdingSlug}/handover`).
pub const PUBLIC_HANDOVER_PATH: &str = "/api/v1/holdings/{holding_slug}/handover";

/// Native transport twin already serving POST publish today.
pub const NATIVE_HANDOVER_PATH: &str = "/api/v1/holdings/{holding_slug}/feed/handovers";

/// TS wrapper discriminator: the public path carries segment `handover`
/// where the native transport carries `feed/handovers`. Mirrors
/// `social_http.rs` (`split('/').nth(5) == Some("handover")`): reachable
/// only through the two registered routes, so the segment test is exact.
pub fn is_public_handover_path(path: &str) -> bool {
    path.split('/').nth(5) == Some("handover")
}

/// TS `POST /handover` publish-key rule: `/^[a-f0-9-]{36}$/i`. Length is
/// in bytes; the character class is ASCII-only, so byte length equals
/// char length for every accepted value. Hyphens are allowed anywhere,
/// exactly as the regex allows them.
pub fn valid_publish_key(value: &str) -> bool {
    value.len() == 36
        && value
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_path_segment_is_exact() {
        assert!(is_public_handover_path("/api/v1/holdings/acme/handover"));
        assert!(!is_public_handover_path(
            "/api/v1/holdings/acme/feed/handovers"
        ));
        assert!(!is_public_handover_path("/api/v1/holdings/acme/handoverx"));
        assert!(!is_public_handover_path("/handover"));
        assert!(!is_public_handover_path(""));
    }

    #[test]
    fn publish_key_matches_the_ts_regex() {
        // Lowercase and uppercase hex pass (/i); hyphens anywhere pass.
        assert!(valid_publish_key("01234567-89ab-cdef-0123-456789abcdef"));
        assert!(valid_publish_key("01234567-89AB-CDEF-0123-456789ABCDEF"));
        assert!(valid_publish_key(&"-".repeat(36)));
        // Wrong length, non-hex and whitespace fail before the owner.
        assert!(!valid_publish_key("01234567-89ab-cdef-0123-456789abcde"));
        assert!(!valid_publish_key("01234567-89ab-cdef-0123-456789abcdef0"));
        assert!(!valid_publish_key("01234567-89ab-cdef-0123-456789abcdeg"));
        assert!(!valid_publish_key("01234567-89ab-cdef-0123-456789abcde "));
        assert!(!valid_publish_key(""));
    }

    #[test]
    fn route_constants_match_the_register_paths() {
        assert_eq!(
            PUBLIC_HANDOVER_PATH,
            "/api/v1/holdings/{holding_slug}/handover"
        );
        assert_eq!(
            NATIVE_HANDOVER_PATH,
            "/api/v1/holdings/{holding_slug}/feed/handovers"
        );
    }
}
