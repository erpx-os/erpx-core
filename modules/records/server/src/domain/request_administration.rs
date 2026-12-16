//! Portable Records request-administration assembly.
//!
//! Ports the retained TypeScript application query
//! (`application/request-administration.ts`): a non-owner sees nothing;
//! a single recorded request is returned as-is; the list view drops
//! draft/returned/closed/cancelled/rejected rows and keeps only details
//! with a blocked reason, attaching each non-service request's routed
//! approval facts. Owner, list, detail and route reads stay composition
//! ports (identity-access list, native employee-request detail and the
//! people-payroll route); no SQL here.

use crate::domain::record_search::valid_id;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Contract marker for the native Records request-administration read.
pub const CONTRACT_VERSION: &str = "records.request-administration.v1";
/// States the retained list view never surfaces.
pub const EXCLUDED_STATES: [&str; 5] = ["draft", "returned", "closed", "cancelled", "rejected"];
/// Request kind whose route is always `null`, as retained.
pub const SERVICE_KIND: &str = "service";

fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::InvalidInput, code, message)
}

pub fn request_invalid() -> BusinessError {
    invalid(
        "RECORDS_REQUEST_ADMINISTRATION_REQUEST_INVALID",
        "Choose a valid request-administration scope.",
    )
}

/// One administration request row fact.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdminRequestRow {
    pub id: String,
    pub state: String,
    pub kind: String,
    pub requester_user_id: String,
    pub created_by: String,
}

impl AdminRequestRow {
    pub fn to_wire(&self) -> Value {
        json!({
            "id": self.id,
            "state": self.state,
            "kind": self.kind,
            "requester_user_id": self.requester_user_id,
            "created_by": self.created_by,
        })
    }
    fn validate(&self) -> Result<(), BusinessError> {
        if !valid_id(&self.id)
            || self.state.is_empty()
            || self.kind.is_empty()
            || !valid_id(&self.requester_user_id)
            || !valid_id(&self.created_by)
        {
            return Err(request_invalid());
        }
        Ok(())
    }
}

/// One request detail fact with its blocked reason, if any.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdminDetail {
    pub request: AdminRequestRow,
    pub blocked_reason: Option<String>,
}

/// One assembled administration issue: detail plus routed facts.
/// `route` is `null` for service requests, exactly as retained.
#[derive(Clone, Debug, PartialEq)]
pub struct AdminIssue {
    pub request: AdminRequestRow,
    pub blocked_reason: Option<String>,
    pub route: Option<Value>,
}

impl AdminIssue {
    pub fn to_wire(&self) -> Value {
        json!({
            "request": self.request.to_wire(),
            "blockedReason": self.blocked_reason,
            "route": self.route,
        })
    }
}

/// Assemble the retained administration issues.
///
/// `owner == false` yields `None` (the retained `null`). With `record`
/// set, every supplied detail is returned unfiltered (state and blocked
/// filters apply only to the list view). Without it, details are kept
/// only when their row state is not excluded and a blocked reason is
/// present. Detail order is preserved in both views. `routes` maps
/// request id to routed facts for non-service requests; a missing entry
/// yields `null`, so composition must supply every non-service route.
pub fn assemble(
    owner: bool,
    record: Option<&str>,
    rows: &[AdminRequestRow],
    details: &[AdminDetail],
    routes: &BTreeMap<String, Value>,
) -> Result<Option<Vec<AdminIssue>>, BusinessError> {
    if record.is_some_and(|value| !valid_id(value)) {
        return Err(request_invalid());
    }
    for row in rows {
        row.validate()?;
    }
    for detail in details {
        detail.request.validate()?;
    }
    if !owner {
        return Ok(None);
    }
    let selected: Vec<&AdminDetail> = if record.is_some() {
        details.iter().collect()
    } else {
        let included: std::collections::BTreeSet<&str> = rows
            .iter()
            .filter(|row| !EXCLUDED_STATES.contains(&row.state.as_str()))
            .map(|row| row.id.as_str())
            .collect();
        details
            .iter()
            .filter(|detail| {
                included.contains(detail.request.id.as_str())
                    && detail.blocked_reason.is_some()
            })
            .collect()
    };
    let issues = selected
        .iter()
        .map(|detail| AdminIssue {
            request: detail.request.clone(),
            blocked_reason: detail.blocked_reason.clone(),
            route: if detail.request.kind == SERVICE_KIND {
                None
            } else {
                routes.get(&detail.request.id).cloned()
            },
        })
        .collect();
    Ok(Some(issues))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, state: &str, kind: &str) -> AdminRequestRow {
        AdminRequestRow {
            id: id.into(),
            state: state.into(),
            kind: kind.into(),
            requester_user_id: "req1".into(),
            created_by: "creator1".into(),
        }
    }

    fn detail(id: &str, state: &str, kind: &str, blocked: Option<&str>) -> AdminDetail {
        AdminDetail {
            request: row(id, state, kind),
            blocked_reason: blocked.map(str::to_owned),
        }
    }

    fn routes() -> BTreeMap<String, Value> {
        BTreeMap::from([("r1".to_owned(), json!({"steps": []}))])
    }

    #[test]
    fn non_owner_sees_nothing() {
        let rows = vec![row("r1", "queued", "purchase")];
        let details = vec![detail("r1", "queued", "purchase", Some("Blocked."))];
        assert_eq!(
            assemble(false, None, &rows, &details, &routes()).unwrap(),
            None
        );
        assert_eq!(
            assemble(false, Some("r1"), &rows, &details, &routes()).unwrap(),
            None
        );
    }

    #[test]
    fn single_record_bypasses_state_and_blocked_filters() {
        let details = vec![detail("r9", "draft", "service", None)];
        let issues = assemble(true, Some("r9"), &[], &details, &routes())
            .unwrap()
            .unwrap();
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].request.id, "r9");
        assert_eq!(issues[0].route, None);
    }

    #[test]
    fn list_keeps_only_included_blocked_details_in_order() {
        let rows = vec![
            row("r1", "queued", "purchase"),
            row("r2", "draft", "purchase"),
            row("r3", "awaiting_approval", "equipment"),
            row("r4", "closed", "service"),
        ];
        let details = vec![
            detail("r2", "draft", "purchase", Some("Draft blocked.")),
            detail("r3", "awaiting_approval", "equipment", None),
            detail("r1", "queued", "purchase", Some("Route blocked.")),
            detail("r4", "closed", "service", Some("Closed blocked.")),
        ];
        let issues = assemble(true, None, &rows, &details, &routes())
            .unwrap()
            .unwrap();
        assert_eq!(issues.len(), 1);
        let wire = issues[0].to_wire();
        assert_eq!(wire["request"]["id"], "r1");
        assert_eq!(wire["blockedReason"], "Route blocked.");
        assert_eq!(wire["route"], json!({"steps": []}));
    }

    #[test]
    fn service_route_is_null_even_when_supplied() {
        let rows = vec![row("r5", "queued", "service")];
        let details = vec![detail("r5", "queued", "service", Some("Blocked."))];
        let supplied = BTreeMap::from([("r5".to_owned(), json!({"steps": [1]}))]);
        let issues = assemble(true, None, &rows, &details, &supplied)
            .unwrap()
            .unwrap();
        assert_eq!(issues[0].route, None);
        assert_eq!(issues[0].to_wire()["route"], Value::Null);
    }

    #[test]
    fn invalid_scope_or_row_is_rejected() {
        assert_eq!(
            assemble(true, Some(""), &[], &[], &routes()).unwrap_err().code,
            "RECORDS_REQUEST_ADMINISTRATION_REQUEST_INVALID"
        );
        let rows = vec![AdminRequestRow {
            id: "".into(),
            state: "queued".into(),
            kind: "purchase".into(),
            requester_user_id: "req1".into(),
            created_by: "creator1".into(),
        }];
        assert!(assemble(true, None, &rows, &[], &routes()).is_err());
    }
}
