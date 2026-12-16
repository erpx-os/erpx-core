//! Pure revision-hash and SSE frame rules for the Executive report events
//! stream (`GET .../executive/{id}/events` in the retained catch-all route).
//!
//! Mirrors the retained tick: `sha256(JSON.stringify([revisions,
//! report.version, share?.version]))`, emitted as an `id:` revision frame
//! when the hash differs from the client's `Last-Event-ID`, else a
//! `: heartbeat` comment. Denied failures (401/403/404) close with
//! `revoked`; every other failure closes with `reconnect`.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// Retained stream cadence: one tick every 3 s, stream stops after 50 s.
pub const TICK_MS: u64 = 3_000;
pub const MAX_STREAM_MS: u64 = 50_000;

/// `sha256` hex of the compact JSON `[revisions, version, shareVersion]`,
/// byte-identical to the retained `JSON.stringify` + subtle-digest pair
/// for the integer/string revision shapes the work port supplies.
pub fn revision_hash(revisions: &Value, report_version: i64, share_version: Option<i64>) -> String {
    let payload = json!([revisions, report_version, share_version]).to_string();
    hex::encode(Sha256::digest(payload.as_bytes()))
}

/// `id: {revision}\nevent: revision\ndata: {}\n\n`
pub fn revision_frame(revision: &str) -> String {
    format!("id: {revision}\nevent: revision\ndata: {{}}\n\n")
}

/// `: heartbeat\n\n`
pub const HEARTBEAT_FRAME: &str = ": heartbeat\n\n";
/// `event: revoked\ndata: {}\n\n`
pub const REVOKED_FRAME: &str = "event: revoked\ndata: {}\n\n";
/// `event: reconnect\ndata: {}\n\n`
pub const RECONNECT_FRAME: &str = "event: reconnect\ndata: {}\n\n";

/// Terminal frame for a failed tick: access losses revoke the stream,
/// anything else asks the client to reconnect (and reconcile fully).
pub fn terminal_frame(error: &BusinessError) -> &'static str {
    if denied(error) {
        REVOKED_FRAME
    } else {
        RECONNECT_FRAME
    }
}

/// Retained denial test: `ApiError` statuses 401, 403 and 404.
pub fn denied(error: &BusinessError) -> bool {
    matches!(
        error.kind,
        FailureKind::Unauthenticated | FailureKind::Forbidden | FailureKind::NotFound
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn err(kind: FailureKind) -> BusinessError {
        BusinessError::new(kind, "X", "x")
    }

    #[test]
    fn revision_hash_matches_js_json_stringify_sha256() {
        assert_eq!(
            revision_hash(&json!([]), 1, None),
            "371eb2855b1e5cc9bfecec76da9d90943500b34032aaa9c301c08c47c3e86ee2"
        );
        assert_eq!(
            revision_hash(&json!([{"a": 1}]), 2, Some(3)),
            "8884aaa93bb75056488ceb05826f4a89c497c9d45f1f5fb2030ff0a58b52b4b9"
        );
    }

    #[test]
    fn frames_are_byte_exact() {
        assert_eq!(
            revision_frame("abc"),
            "id: abc\nevent: revision\ndata: {}\n\n"
        );
        assert_eq!(HEARTBEAT_FRAME, ": heartbeat\n\n");
        assert_eq!(REVOKED_FRAME, "event: revoked\ndata: {}\n\n");
        assert_eq!(RECONNECT_FRAME, "event: reconnect\ndata: {}\n\n");
    }

    #[test]
    fn only_auth_denials_revoke() {
        assert!(denied(&err(FailureKind::Unauthenticated)));
        assert!(denied(&err(FailureKind::Forbidden)));
        assert!(denied(&err(FailureKind::NotFound)));
        assert!(!denied(&err(FailureKind::InvalidInput)));
        assert!(!denied(&err(FailureKind::Conflict)));
        assert!(!denied(&err(FailureKind::Unavailable)));
        assert_eq!(terminal_frame(&err(FailureKind::Forbidden)), REVOKED_FRAME);
        assert_eq!(
            terminal_frame(&err(FailureKind::Unavailable)),
            RECONNECT_FRAME
        );
    }
}
