//! Lock-wait classification for the Finance attachment bind.
//!
//! The retained TS bind takes no blanket `LOCK TABLE`: its per-set
//! `legacyWriterGuard` is a plain `FOR UPDATE` on the one set row,
//! bounded by the session `lock_timeout` (10s in the runtime pool and
//! the TS control plane). The bind owner guarantees that bound itself:
//! a session left unbounded (`lock_timeout = 0`) would otherwise wait
//! indefinitely behind a holder transaction. A lock wait that expires
//! surfaces as SQLSTATE 55P03, which the adapter maps to the retryable
//! `PRE_SNAPSHOT_LOCK_CONTENDED` persistence error so the caller can
//! retry the whole unit under a fresh snapshot.

/// Owner lock-wait bound, matching the pool session default (10s).
pub const TIMEOUT: &str = "10s";

/// Whether a `SHOW lock_timeout` value means "wait forever".
pub fn unbounded(setting: &str) -> bool {
    matches!(setting.trim(), "0" | "0ms" | "0s" | "0min")
}

/// Whether a Postgres SQLSTATE is `lock_not_available` (55P03): either a
/// `NOWAIT` refusal or an expired `lock_timeout`.
pub fn contended(sql_state: Option<&str>) -> bool {
    sql_state == Some("55P03")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finance_attachment_lock_unbounded_values_need_an_owner_bound() {
        assert!(unbounded("0"));
        assert!(unbounded("0ms"));
        assert!(unbounded(" 0s "));
    }

    #[test]
    fn finance_attachment_lock_bounded_values_are_respected() {
        assert!(!unbounded("10s"));
        assert!(!unbounded("250ms"));
        assert!(!unbounded("2min"));
    }

    #[test]
    fn finance_attachment_lock_contended_classification_is_55p03_only() {
        assert!(contended(Some("55P03")));
        assert!(!contended(Some("40001")));
        assert!(!contended(None));
    }
}
