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
