//! Push registration and session-removal decisions (POST/DELETE push-session).
//!
//! Pure port of the retired TypeScript `domain/web-push.ts` subscription,
//! origin and session rules for `registerPush`, `removePushDevice` and the
//! current-session cleanup. Delivery, sealing and SQL belong to adapters;
//! session/Company resolution belongs to composition. Shape failures keep the
//! retired Zod codes/messages; unsupported services keep
//! `INVALID_PUSH_SUBSCRIPTION`.
//!
//! The endpoint stays a [`JsString`] of raw UTF-16 units end to end: Zod and
//! `new URL` see the JS string, the endpoint hash sees its Node UTF-8
//! replacement bytes, and the seal sees `JSON.stringify` units (see
//! `domain::web_push_codec`). Collapsing to a Rust `String` at parse time
//! would merge distinct lone surrogates and a literal U+FFFD.
use crate::domain::web_push_codec::{JsString, RawJson};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PushSubscriptionInput {
    pub endpoint: JsString,
    pub p256dh: String,
    pub auth: String,
}

pub fn invalid_subscription() -> BusinessError {
    BusinessError::invalid(
        "INVALID_PUSH_SUBSCRIPTION",
        "This browser's push service is not supported.",
    )
}

pub fn push_disabled() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PUSH_DISABLED",
        "Push is not configured. Inbox remains available.",
    )
}

pub fn push_origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PUSH_ORIGIN_FORBIDDEN",
        "Use this workspace's own origin.",
    )
}

pub fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use this workspace's own origin.",
    )
}

pub fn unauthenticated() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "UNAUTHENTICATED",
        "Sign in to continue.",
    )
}

pub fn push_context_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PUSH_CONTEXT_REQUIRED",
        "Choose a work role before enabling push.",
    )
}

fn shape(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

fn type_error(value: Option<&RawJson>, expected: &str) -> BusinessError {
    let received = match value {
        None => "undefined",
        Some(present) => present.type_name(),
    };
    let message = match (expected, received) {
        ("object", "undefined") => "Invalid input: expected object, received undefined",
        ("object", "null") => "Invalid input: expected object, received null",
        ("object", "boolean") => "Invalid input: expected object, received boolean",
        ("object", "number") => "Invalid input: expected object, received number",
        ("object", "string") => "Invalid input: expected object, received string",
        ("object", "array") => "Invalid input: expected object, received array",
        ("string", "undefined") => "Invalid input: expected string, received undefined",
        ("string", "null") => "Invalid input: expected string, received null",
        ("string", "boolean") => "Invalid input: expected string, received boolean",
        ("string", "number") => "Invalid input: expected string, received number",
        ("string", "object") => "Invalid input: expected string, received object",
        _ => "Invalid input.",
    };
    shape(message)
}

fn string<'a>(value: Option<&'a RawJson>) -> Result<&'a JsString, BusinessError> {
    value
        .and_then(RawJson::as_js_str)
        .ok_or_else(|| type_error(value, "string"))
}

fn b64url(value: &JsString) -> bool {
    !value.is_empty()
        && value
            .units()
            .iter()
            .all(|u| matches!(u, 0x30..=0x39 | 0x41..=0x5A | 0x61..=0x7A | 0x5F | 0x2D))
}

/// Validate a registration payload. Zod stage order is retained: endpoint URL
/// before endpoint length, then keys shape, alphabet, then key length.
/// Unknown fields are stripped, matching the non-strict TS schema.
///
/// URL parsing sees the Node UTF-8 view of the endpoint (lone units become
/// U+FFFD, exactly as `new URL` byte conversion does); lengths count UTF-16
/// units; the key alphabet rejects any non-ASCII unit including a lone
/// surrogate. Username/password use TS truthiness (empty accepts).
pub fn validate_push_subscription(raw: &RawJson) -> Result<PushSubscriptionInput, BusinessError> {
    if raw.as_obj().is_none() {
        return Err(type_error(Some(raw), "object"));
    }
    let endpoint = string(raw.get("endpoint"))?;
    let url = url::Url::parse(&endpoint.lossy()).map_err(|_| shape("Invalid URL"))?;
    if endpoint.len() > 2048 {
        return Err(shape("Too big: expected string to have <=2048 characters"));
    }
    let keys_value = raw.get("keys");
    if keys_value.and_then(RawJson::as_obj).is_none() {
        return Err(type_error(keys_value, "object"));
    }
    let keys = keys_value.expect("checked object");
    let validate_key = |value: Option<&RawJson>, max: usize, message: &'static str| {
        let value = string(value)?;
        if !b64url(value) {
            return Err(shape(
                "Invalid string: must match pattern /^[A-Za-z0-9_-]+$/",
            ));
        }
        if value.len() > max {
            return Err(shape(message));
        }
        Ok(value.ascii().expect("b64url alphabet is ASCII"))
    };
    let p256dh = validate_key(
        keys.get("p256dh"),
        160,
        "Too big: expected string to have <=160 characters",
    )?;
    let auth = validate_key(
        keys.get("auth"),
        80,
        "Too big: expected string to have <=80 characters",
    )?;
    let host = url.host_str().unwrap_or_default().to_lowercase();
    let known = matches!(
        host.as_str(),
        "fcm.googleapis.com"
            | "updates.push.services.mozilla.com"
            | "web.push.apple.com"
            | "wns2-pn1p.notify.windows.com"
    ) || host.ends_with(".notify.windows.com");
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some_and(|password| !password.is_empty())
        || url.port().is_some()
        || !known
        || p256dh.len() * 6 / 8 != 65
        || auth.len() * 6 / 8 != 16
    {
        return Err(invalid_subscription());
    }
    Ok(PushSubscriptionInput {
        endpoint: endpoint.clone(),
        p256dh,
        auth,
    })
}

/// Exact TS `pushOriginAllowed`: configured origins always pass; local
/// `http://localhost` / `127.0.0.1` with optional `:3100` only outside
/// production.
pub fn push_origin_allowed(origin: &str, origins: &[&str], production: bool) -> bool {
    if origins.contains(&origin) {
        return true;
    }
    if production {
        return false;
    }
    let Some(rest) = origin.strip_prefix("http://") else {
        return false;
    };
    matches!(
        rest,
        "localhost" | "127.0.0.1" | "localhost:3100" | "127.0.0.1:3100"
    )
}

pub fn require_session_id(session_id: Option<&str>) -> Result<&str, BusinessError> {
    session_id
        .filter(|value| !value.is_empty())
        .ok_or_else(push_context_required)
}

/// SHA-256 hex of the endpoint, the `hashEndpoint` owner key.
pub fn endpoint_hash(endpoint: &str) -> String {
    crate::domain::collaboration_work::sha256_hex(endpoint)
}

/// `hashEndpoint` on raw units: Node `createHash("sha256").update(endpoint)`
/// UTF-8-encodes the JS string, lone units becoming U+FFFD. Distinct lone
/// units therefore share one hash (and with a literal U+FFFD endpoint) while
/// remaining distinct sealed values.
pub fn endpoint_hash_js(endpoint: &JsString) -> String {
    endpoint_hash(&endpoint.lossy())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // Buffer.alloc(65,1) / Buffer.alloc(16,2) base64url, as in the TS fixture:
    // 87 chars for 65 bytes and 22 chars for 16 bytes, unpadded.
    fn valid_value() -> serde_json::Value {
        json!({
            "endpoint": "https://fcm.googleapis.com/fcm/send/test-token",
            "keys": {
                "p256dh": format!("{}AQE", "AQEB".repeat(21)),
                "auth": format!("{}Ag", "AgIC".repeat(5))
            }
        })
    }

    fn valid() -> RawJson {
        RawJson::from_value(&valid_value())
    }

    fn with_endpoint(endpoint: &str) -> RawJson {
        let mut value = valid_value();
        value["endpoint"] = json!(endpoint);
        RawJson::from_value(&value)
    }

    fn p256dh() -> String {
        format!("{}AQE", "AQEB".repeat(21))
    }

    fn auth() -> String {
        format!("{}Ag", "AgIC".repeat(5))
    }

    #[test]
    fn accepts_known_https_service_and_strips_unknown_fields() {
        let mut value = valid_value();
        value["extra"] = json!(true);
        value["keys"]["extra"] = json!(1);
        let input = validate_push_subscription(&RawJson::from_value(&value)).unwrap();
        assert_eq!(input.endpoint.len(), 46);
        assert_eq!(input.p256dh.len(), 87);
        assert_eq!(input.auth.len(), 22);
    }

    #[test]
    fn accepts_windows_notify_subdomain() {
        assert!(
            validate_push_subscription(&with_endpoint(
                "https://wns2-pn1p.notify.windows.com/w/?token=x"
            ))
            .is_ok()
        );
        assert_eq!(
            validate_push_subscription(&with_endpoint(
                "https://evil.notify.windows.com.evil.test/x"
            ))
            .unwrap_err()
            .code,
            "INVALID_PUSH_SUBSCRIPTION"
        );
    }

    #[test]
    fn rejects_unknown_host_http_credentials_and_port() {
        for endpoint in [
            "https://127.0.0.1/secret",
            "http://fcm.googleapis.com/fcm/send/x",
            "https://user@fcm.googleapis.com/x",
            "https://fcm.googleapis.com:8443/x",
            "https://fcm.googleapis.com.attacker.test/x",
        ] {
            assert_eq!(
                validate_push_subscription(&with_endpoint(endpoint))
                    .unwrap_err()
                    .code,
                "INVALID_PUSH_SUBSCRIPTION",
                "{endpoint}"
            );
        }
        // TS truthiness: empty userinfo parses as "" and is accepted.
        assert!(
            validate_push_subscription(&with_endpoint("https://@fcm.googleapis.com/fcm/send/x"))
                .is_ok()
        );
    }

    #[test]
    fn rejects_wrong_key_lengths_and_alphabet() {
        let mut value = valid_value();
        value["keys"]["auth"] = json!("AgIC");
        assert_eq!(
            validate_push_subscription(&RawJson::from_value(&value))
                .unwrap_err()
                .code,
            "INVALID_PUSH_SUBSCRIPTION"
        );
        let mut value = valid_value();
        value["keys"]["p256dh"] = json!("AQEBAQEBAQ==");
        let error = validate_push_subscription(&RawJson::from_value(&value)).unwrap_err();
        assert_eq!(error.code, "VALIDATION_FAILED");
        assert!(error.message.contains("must match pattern"));
    }

    #[test]
    fn shape_errors_keep_zod_order_and_codes() {
        assert_eq!(
            validate_push_subscription(&RawJson::Null).unwrap_err().code,
            "VALIDATION_FAILED"
        );
        assert_eq!(
            validate_push_subscription(&RawJson::from_value(&json!({})))
                .unwrap_err()
                .message,
            "Invalid input: expected string, received undefined"
        );
        assert_eq!(
            validate_push_subscription(&with_endpoint("not a url"))
                .unwrap_err()
                .message,
            "Invalid URL"
        );
        let mut value = valid_value();
        value["keys"]["p256dh"] = json!("A".repeat(161));
        assert!(
            validate_push_subscription(&RawJson::from_value(&value))
                .unwrap_err()
                .message
                .contains("<=160")
        );
        let mut value = valid_value();
        value["keys"].as_object_mut().unwrap().remove("auth");
        assert_eq!(
            validate_push_subscription(&RawJson::from_value(&value))
                .unwrap_err()
                .message,
            "Invalid input: expected string, received undefined"
        );
    }

    fn raw_text(endpoint_json: &str, p256dh_json: &str) -> RawJson {
        RawJson::parse_str(&format!(
            r#"{{"endpoint":{endpoint_json},"keys":{{"p256dh":{p256dh_json},"auth":"{}"}}}}"#,
            auth()
        ))
        .unwrap()
    }

    #[test]
    fn lone_surrogate_endpoint_preserves_units_and_hashes_lossily() {
        // Node accepts a lone surrogate in the path: `new URL` serializes it
        // as %EF%BF%BD and the SHA-256 hash input is the FFFD UTF-8 bytes.
        let raw = raw_text(
            r#""https://fcm.googleapis.com/fcm/send/\ud800""#,
            &format!(r#""{}""#, p256dh()),
        );
        let input = validate_push_subscription(&raw).unwrap();
        assert_eq!(input.endpoint.units().last(), Some(&0xD800));
        assert!(input.endpoint.lossy().ends_with('\u{FFFD}'));
        let other = raw_text(
            r#""https://fcm.googleapis.com/fcm/send/\ud801""#,
            &format!(r#""{}""#, p256dh()),
        );
        let other = validate_push_subscription(&other).unwrap();
        assert_ne!(input.endpoint, other.endpoint);
        // Distinct lone units share the replacement hash, as in Node.
        assert_eq!(
            endpoint_hash_js(&input.endpoint),
            endpoint_hash_js(&other.endpoint)
        );
        assert_eq!(
            endpoint_hash_js(&input.endpoint),
            endpoint_hash("https://fcm.googleapis.com/fcm/send/\u{FFFD}")
        );
        assert_eq!(
            endpoint_hash_js(&valid().get("endpoint").unwrap().as_js_str().unwrap()),
            endpoint_hash("https://fcm.googleapis.com/fcm/send/test-token")
        );
    }

    #[test]
    fn endpoint_length_counts_utf16_units_including_lone() {
        // 27 + 2020 + 1 lone unit = 2048 units: accepted; one more: Zod max.
        let fill = "x".repeat(2020);
        let ok = raw_text(
            &format!(r#""https://fcm.googleapis.com/{fill}\ud800""#),
            &format!(r#""{}""#, p256dh()),
        );
        assert!(validate_push_subscription(&ok).is_ok());
        let fill = "x".repeat(2021);
        let bad = raw_text(
            &format!(r#""https://fcm.googleapis.com/{fill}\ud800""#),
            &format!(r#""{}""#, p256dh()),
        );
        assert!(
            validate_push_subscription(&bad)
                .unwrap_err()
                .message
                .contains("<=2048")
        );
    }

    #[test]
    fn lone_surrogate_in_key_or_host_is_rejected() {
        let bad_key = raw_text(
            r#""https://fcm.googleapis.com/fcm/send/x""#,
            r#""AQEB\ud800""#,
        );
        let error = validate_push_subscription(&bad_key).unwrap_err();
        assert_eq!(error.code, "VALIDATION_FAILED");
        assert!(error.message.contains("must match pattern"));
        // Node `new URL` throws for a lone surrogate in the host.
        let bad_host = raw_text(
            r#""https://\ud800.example/send/x""#,
            &format!(r#""{}""#, p256dh()),
        );
        assert_eq!(
            validate_push_subscription(&bad_host).unwrap_err().message,
            "Invalid URL"
        );
    }

    #[test]
    fn origin_rule_matches_ts_localhost_exception() {
        let origins = ["https://work.example.test"];
        assert!(push_origin_allowed(
            "https://work.example.test",
            &origins,
            true
        ));
        assert!(!push_origin_allowed("http://localhost", &origins, true));
        assert!(push_origin_allowed("http://localhost", &origins, false));
        assert!(push_origin_allowed(
            "http://127.0.0.1:3100",
            &origins,
            false
        ));
        assert!(!push_origin_allowed(
            "http://localhost:9999",
            &origins,
            false
        ));
        assert!(!push_origin_allowed(
            "http://localhost.evil.test",
            &origins,
            false
        ));
        assert!(!push_origin_allowed("https://localhost", &origins, false));
    }

    #[test]
    fn session_is_required_and_endpoint_hash_is_sha256_hex() {
        assert_eq!(require_session_id(Some("s-1")).unwrap(), "s-1");
        for missing in [None, Some("")] {
            let error = require_session_id(missing).unwrap_err();
            assert_eq!(error.code, "PUSH_CONTEXT_REQUIRED");
            assert_eq!(error.kind, FailureKind::Forbidden);
        }
        assert_eq!(
            endpoint_hash(""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn disabled_and_origin_errors_carry_retired_codes() {
        let error = push_disabled();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "PUSH_DISABLED");
        assert_eq!(push_origin_forbidden().code, "PUSH_ORIGIN_FORBIDDEN");
        assert_eq!(origin_forbidden().code, "ORIGIN_FORBIDDEN");
        assert_eq!(unauthenticated().code, "UNAUTHENTICATED");
        assert_eq!(unauthenticated().kind, FailureKind::Unauthenticated);
    }
}
