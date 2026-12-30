use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SalesInvoiceVoidInput {
    pub expected_version: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[cfg_attr(feature = "contracts", derive(ts_rs::TS, utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct SalesInvoiceVoidResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

pub(crate) fn scoped(
    expected_version: i64,
    company_id: &str,
    user_id: &str,
    assignment_id: &str,
    has_branch: bool,
    has_department: bool,
) -> bool {
    expected_version >= 1
        && !company_id.is_empty()
        && !user_id.is_empty()
        && !assignment_id.is_empty()
        && !has_branch
        && !has_department
}

pub(crate) fn owns(kind: &str, source_type: Option<&str>) -> bool {
    kind == "receivable" && source_type == Some("standalone")
}

pub(crate) fn editable(status: &str, version: i64, expected_version: i64) -> bool {
    status == "draft" && version == expected_version
}

pub(crate) enum Replay {
    Conflict,
    Unavailable,
    Saved(SalesInvoiceVoidResult),
}

pub(crate) fn replay(saved_hash: &str, request_hash: &str, raw: Option<&str>) -> Replay {
    if saved_hash != request_hash {
        return Replay::Conflict;
    }
    match raw.and_then(|value| serde_json::from_str::<SalesInvoiceVoidResult>(value).ok()) {
        Some(result) => Replay::Saved(result),
        None => Replay::Unavailable,
    }
}

pub(crate) fn voided(id: &str, expected_version: i64) -> SalesInvoiceVoidResult {
    SalesInvoiceVoidResult {
        id: id.to_owned(),
        status: "voided".into(),
        version: expected_version + 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scoped_accepts_only_unbranched_versioned_scope() {
        assert!(scoped(1, "c1", "u1", "a1", false, false));
        assert!(!scoped(0, "c1", "u1", "a1", false, false));
        assert!(!scoped(-1, "c1", "u1", "a1", false, false));
        assert!(!scoped(1, "", "u1", "a1", false, false));
        assert!(!scoped(1, "c1", "", "a1", false, false));
        assert!(!scoped(1, "c1", "u1", "", false, false));
        assert!(!scoped(1, "c1", "u1", "a1", true, false));
        assert!(!scoped(1, "c1", "u1", "a1", false, true));
    }

    #[test]
    fn owns_only_standalone_receivables() {
        assert!(owns("receivable", Some("standalone")));
        assert!(!owns("receivable", Some("service")));
        assert!(!owns("receivable", None));
        assert!(!owns("payable", Some("standalone")));
        assert!(!owns("", Some("standalone")));
    }

    #[test]
    fn editable_only_for_matching_draft() {
        assert!(editable("draft", 2, 2));
        assert!(!editable("draft", 2, 1));
        assert!(!editable("posted", 2, 2));
        assert!(!editable("voided", 2, 2));
        assert!(!editable("paid", 2, 2));
        assert!(!editable("", 2, 2));
    }

    #[test]
    fn replay_conflicts_on_hash_mismatch() {
        let raw = r#"{"id":"inv-1","status":"voided","version":3}"#;
        assert!(matches!(replay("h1", "h2", Some(raw)), Replay::Conflict));
        assert!(matches!(replay("h1", "h2", None), Replay::Conflict));
    }

    #[test]
    fn replay_restores_saved_result_on_hash_match() {
        let raw = r#"{"id":"inv-1","status":"voided","version":3}"#;
        match replay("h1", "h1", Some(raw)) {
            Replay::Saved(result) => {
                assert_eq!(result.id, "inv-1");
                assert_eq!(result.status, "voided");
                assert_eq!(result.version, 3);
            }
            _ => panic!("expected saved replay"),
        }
    }

    #[test]
    fn replay_unavailable_without_saved_result() {
        assert!(matches!(replay("h1", "h1", None), Replay::Unavailable));
        assert!(matches!(
            replay("h1", "h1", Some("not-json")),
            Replay::Unavailable
        ));
        assert!(matches!(
            replay("h1", "h1", Some(r#"{"id":"inv-1"}"#)),
            Replay::Unavailable
        ));
    }

    #[test]
    fn voided_increments_version() {
        let result = voided("inv-1", 2);
        assert_eq!(result.id, "inv-1");
        assert_eq!(result.status, "voided");
        assert_eq!(result.version, 3);
    }
}
