//! Ports and retained gate order for the organization writes
//! (`saveLevelLeaveDefault`, acceptance submit/review/revoke).
//! Owner Pg reads and one-transaction staged commits live in
//! `postgres`; the workflow ledger (`command_receipts` + audit +
//! outbox) closes each commit as in the landed lifecycle slices.
//! The retained purchased-package boundary stays composition-owned.

use super::domain::{
    AcceptanceChecks, AcceptanceRow, DecisionInput, LeaveInput, OP_ACCEPT_REVIEW, OP_ACCEPT_REVOKE,
    OP_ACCEPT_SUBMIT, OP_LEAVE_SAVE, OrgActor, RevokeInput, SubmitInput, decision_input_json, err,
    leave_input_json, read_checks, request_hash, require_leave_policy, revoke_input_json,
    same_person, submit_input_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::{future::Future, pin::Pin, sync::Arc};

pub type OrgFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Owner reads on the holding pool (organization owner-registry reads,
/// the operations company-authority read, the people-payroll
/// incomplete-placement read and the lane-28 levels count).
pub trait OrgReads: Send + Sync {
    /// `pc_staff_company_authority` existence for `(assignment, company,
    /// permission, now, now)`.
    fn company_authority<'a>(
        &'a self,
        actor: &'a OrgActor,
        permission: &'a str,
        now_ms: i64,
    ) -> OrgFuture<'a, bool>;
    fn level_number<'a>(
        &'a self,
        actor: &'a OrgActor,
        level_id: &'a str,
    ) -> OrgFuture<'a, Option<i64>>;
    fn leave_types<'a>(&'a self, actor: &'a OrgActor) -> OrgFuture<'a, Vec<(String, String)>>;
    fn leave_version<'a>(&'a self, actor: &'a OrgActor, level_id: &'a str) -> OrgFuture<'a, i64>;
    fn acceptance_checks<'a>(&'a self, actor: &'a OrgActor) -> OrgFuture<'a, AcceptanceChecks>;
    fn acceptance_current<'a>(
        &'a self,
        actor: &'a OrgActor,
    ) -> OrgFuture<'a, Option<AcceptanceRow>>;
}

/// One-transaction staged commits with workflow-ledger replay.
pub trait OrgUnit: Send + Sync {
    fn replay<'a>(
        &'a self,
        key: &'a str,
        operation: &'a str,
        record_id: &'a str,
        hash: &str,
    ) -> OrgFuture<'a, Option<Value>>;
    fn commit_leave<'a>(
        &'a self,
        actor: &'a OrgActor,
        level_id: &'a str,
        input: &'a LeaveInput,
        level_number: i64,
        types: &'a [(String, String)],
        today: &'a str,
        key: &'a str,
        now_ms: i64,
    ) -> OrgFuture<'a, Value>;
    fn commit_submit<'a>(
        &'a self,
        actor: &'a OrgActor,
        input: &'a SubmitInput,
        current_version: Option<i64>,
        record_version: i64,
        key: &'a str,
        now_ms: i64,
    ) -> OrgFuture<'a, Value>;
    fn commit_review<'a>(
        &'a self,
        actor: &'a OrgActor,
        input: &'a DecisionInput,
        requested_by: &'a str,
        version: i64,
        status: &'a str,
        key: &'a str,
        now_ms: i64,
    ) -> OrgFuture<'a, Value>;
    fn commit_revoke<'a>(
        &'a self,
        actor: &'a OrgActor,
        input: &'a RevokeInput,
        version: i64,
        key: &'a str,
        now_ms: i64,
    ) -> OrgFuture<'a, Value>;
}

pub struct OrgPorts {
    pub reads: Arc<dyn OrgReads>,
    pub unit: Arc<dyn OrgUnit>,
}

fn not_found(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::NotFound, code, message)
}

fn conflict(code: &'static str, message: String) -> BusinessError {
    err(FailureKind::Conflict, code, message)
}

fn company_authority_required(message: &'static str) -> BusinessError {
    err(
        FailureKind::Forbidden,
        "COMPANY_AUTHORITY_REQUIRED",
        message.to_owned(),
    )
}

/// Retained acceptance scope gate (`requireCompanyScope`).
fn require_company_scope(actor: &OrgActor) -> Result<(), BusinessError> {
    if !actor.company_scoped() {
        return Err(company_authority_required(
            "Open the Company workspace to review Company acceptance.",
        ));
    }
    Ok(())
}

async fn require_acceptance_authority(
    ports: &OrgPorts,
    actor: &OrgActor,
    now_ms: i64,
) -> Result<(), BusinessError> {
    if !ports
        .reads
        .company_authority(actor, "organization.manage", now_ms)
        .await?
    {
        return Err(company_authority_required(
            "An active Company organization-management assignment is required.",
        ));
    }
    Ok(())
}

/// UTC calendar date for `today` (retained `new Date(now).toISOString()`).
pub fn today_utc(now_ms: i64) -> String {
    let days = now_ms.div_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Days-from-civil inverse (Howard Hinnant's algorithm).
pub fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { y + 1 } else { y }, month, day)
}

/// Retained order (`createStaffDefaultApplication.saveLeave`):
/// leave-policy permission, company authority, replay, level read,
/// exactly-two-tracked-types gate, version assert, staged commit.
pub async fn save_level_leave(
    ports: &OrgPorts,
    actor: &OrgActor,
    level_id: &str,
    input: &LeaveInput,
    key: &str,
    now_ms: i64,
) -> Result<Value, BusinessError> {
    require_leave_policy(actor)?;
    if !ports
        .reads
        .company_authority(actor, "leave.policy.manage", now_ms)
        .await?
    {
        return Err(company_authority_required(
            "A company-authorized HR administrator or owner is required.",
        ));
    }
    let id = format!("level-leave-{key}");
    let hash = request_hash(actor, OP_LEAVE_SAVE, &id, &leave_input_json(input));
    if let Some(prior) = ports.unit.replay(key, OP_LEAVE_SAVE, &id, &hash).await? {
        return Ok(prior);
    }
    let level_number = ports
        .reads
        .level_number(actor, level_id)
        .await?
        .ok_or_else(|| not_found("LEVEL_NOT_FOUND", "Choose an active staff level."))?;
    let types = ports.reads.leave_types(actor).await?;
    if types.len() != 2 {
        return Err(err(
            FailureKind::InvalidInput,
            "LEAVE_TYPES_REQUIRED",
            "Tracked annual and sick leave types are required.".to_owned(),
        ));
    }
    let current = ports.reads.leave_version(actor, level_id).await?;
    if current != input.expected_version {
        return Err(conflict(
            "DEFAULT_CHANGED",
            "Refresh the level default and try again.".to_owned(),
        ));
    }
    let today = today_utc(now_ms);
    ports
        .unit
        .commit_leave(
            actor,
            level_id,
            input,
            level_number,
            &types,
            &today,
            key,
            now_ms,
        )
        .await
}

/// Retained order (`submitCompanyBusinessAcceptance`): scope,
/// company authority, replay, setup checks, current-status fence,
/// staged commit. Returns `{companyId,status:"submitted",version}`.
pub async fn submit_acceptance(
    ports: &OrgPorts,
    actor: &OrgActor,
    input: &SubmitInput,
    key: &str,
    now_ms: i64,
) -> Result<Value, BusinessError> {
    require_company_scope(actor)?;
    require_acceptance_authority(ports, actor, now_ms).await?;
    let record_id = actor.company_id.clone();
    let hash = request_hash(
        actor,
        OP_ACCEPT_SUBMIT,
        &record_id,
        &submit_input_json(input),
    );
    if let Some(prior) = ports
        .unit
        .replay(key, OP_ACCEPT_SUBMIT, &record_id, &hash)
        .await?
    {
        return Ok(prior);
    }
    let facts = ports.reads.acceptance_checks(actor).await?;
    let checks = read_checks(&facts);
    if checks.iter().any(|check| !check.ready) {
        let labels = checks
            .iter()
            .filter(|check| !check.ready)
            .map(|check| check.label)
            .collect::<Vec<_>>()
            .join(", ");
        return Err(conflict(
            "COMPANY_SETUP_INCOMPLETE",
            format!("Complete Company setup before acceptance: {labels}."),
        ));
    }
    let current = ports.reads.acceptance_current(actor).await?;
    if let Some(row) = &current
        && !matches!(row.status.as_str(), "draft" | "rejected" | "revoked")
    {
        return Err(conflict(
            "COMPANY_ACCEPTANCE_LOCKED",
            "This Company acceptance is already submitted or accepted.".to_owned(),
        ));
    }
    let record_version = current.as_ref().map(|row| row.version).unwrap_or(0) + 1;
    ports
        .unit
        .commit_submit(
            actor,
            input,
            current.map(|row| row.version),
            record_version,
            key,
            now_ms,
        )
        .await
}

/// Retained order (`decideCompanyBusinessAcceptance`): scope,
/// authority, replay, current/status/independence/version gates,
/// staged commit.
pub async fn review_acceptance(
    ports: &OrgPorts,
    actor: &OrgActor,
    input: &DecisionInput,
    key: &str,
    now_ms: i64,
) -> Result<Value, BusinessError> {
    require_company_scope(actor)?;
    require_acceptance_authority(ports, actor, now_ms).await?;
    let record_id = actor.company_id.clone();
    let hash = request_hash(
        actor,
        OP_ACCEPT_REVIEW,
        &record_id,
        &decision_input_json(input),
    );
    if let Some(prior) = ports
        .unit
        .replay(key, OP_ACCEPT_REVIEW, &record_id, &hash)
        .await?
    {
        return Ok(prior);
    }
    let current = ports
        .reads
        .acceptance_current(actor)
        .await?
        .ok_or_else(|| {
            not_found(
                "COMPANY_ACCEPTANCE_NOT_FOUND",
                "Submit Company setup for review first.",
            )
        })?;
    if current.status != "submitted" {
        return Err(conflict(
            "COMPANY_ACCEPTANCE_NOT_SUBMITTED",
            "Only submitted Company setup can be reviewed.".to_owned(),
        ));
    }
    if same_person(actor, &current.requested_by) {
        return Err(err(
            FailureKind::Forbidden,
            "INDEPENDENT_REVIEW_REQUIRED",
            "A different Company administrator must review this acceptance.".to_owned(),
        ));
    }
    if current.version != input.expected_version {
        return Err(conflict(
            "STALE_VERSION",
            "Company acceptance changed. Reload and review it again.".to_owned(),
        ));
    }
    let version = current.version + 1;
    let status = if input.decision == "accept" {
        "accepted"
    } else {
        "rejected"
    };
    ports
        .unit
        .commit_review(
            actor,
            input,
            &current.requested_by,
            version,
            status,
            key,
            now_ms,
        )
        .await
}

/// Retained order (`revokeCompanyBusinessAcceptance`): scope,
/// authority, replay, active/owner/version gates, staged commit.
pub async fn revoke_acceptance(
    ports: &OrgPorts,
    actor: &OrgActor,
    input: &RevokeInput,
    key: &str,
    now_ms: i64,
) -> Result<Value, BusinessError> {
    require_company_scope(actor)?;
    require_acceptance_authority(ports, actor, now_ms).await?;
    let record_id = actor.company_id.clone();
    let hash = request_hash(
        actor,
        OP_ACCEPT_REVOKE,
        &record_id,
        &revoke_input_json(input),
    );
    if let Some(prior) = ports
        .unit
        .replay(key, OP_ACCEPT_REVOKE, &record_id, &hash)
        .await?
    {
        return Ok(prior);
    }
    let current = ports.reads.acceptance_current(actor).await?;
    let Some(current) = current.filter(|row| row.status == "accepted") else {
        return Err(conflict(
            "COMPANY_ACCEPTANCE_NOT_ACTIVE",
            "Only an accepted Company setup can be revoked.".to_owned(),
        ));
    };
    if !same_person(actor, &current.requested_by) {
        return Err(err(
            FailureKind::Forbidden,
            "ACCEPTANCE_OWNER_REQUIRED",
            "Only the Company acceptance owner can revoke it.".to_owned(),
        ));
    }
    if current.version != input.expected_version {
        return Err(conflict(
            "STALE_VERSION",
            "Company acceptance changed. Reload and review it again.".to_owned(),
        ));
    }
    let version = current.version + 1;
    ports
        .unit
        .commit_revoke(actor, input, version, key, now_ms)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct FakeReads {
        authority: bool,
        level: Option<i64>,
        types: Vec<(String, String)>,
        version: i64,
        checks: AcceptanceChecks,
        current: Option<AcceptanceRow>,
    }

    impl OrgReads for FakeReads {
        fn company_authority<'a>(
            &'a self,
            _actor: &'a OrgActor,
            _permission: &'a str,
            _now_ms: i64,
        ) -> OrgFuture<'a, bool> {
            let value = self.authority;
            Box::pin(async move { Ok(value) })
        }
        fn level_number<'a>(
            &'a self,
            _actor: &'a OrgActor,
            _level_id: &'a str,
        ) -> OrgFuture<'a, Option<i64>> {
            let value = self.level;
            Box::pin(async move { Ok(value) })
        }
        fn leave_types<'a>(&'a self, _actor: &'a OrgActor) -> OrgFuture<'a, Vec<(String, String)>> {
            let value = self.types.clone();
            Box::pin(async move { Ok(value) })
        }
        fn leave_version<'a>(
            &'a self,
            _actor: &'a OrgActor,
            _level_id: &'a str,
        ) -> OrgFuture<'a, i64> {
            let value = self.version;
            Box::pin(async move { Ok(value) })
        }
        fn acceptance_checks<'a>(
            &'a self,
            _actor: &'a OrgActor,
        ) -> OrgFuture<'a, AcceptanceChecks> {
            let value = self.checks.clone();
            Box::pin(async move { Ok(value) })
        }
        fn acceptance_current<'a>(
            &'a self,
            _actor: &'a OrgActor,
        ) -> OrgFuture<'a, Option<AcceptanceRow>> {
            let value = self.current.clone();
            Box::pin(async move { Ok(value) })
        }
    }

    struct FakeUnit {
        prior: Option<Value>,
    }

    impl OrgUnit for FakeUnit {
        fn replay<'a>(
            &'a self,
            _key: &'a str,
            _operation: &'a str,
            _record_id: &'a str,
            _hash: &str,
        ) -> OrgFuture<'a, Option<Value>> {
            let value = self.prior.clone();
            Box::pin(async move { Ok(value) })
        }
        fn commit_leave<'a>(
            &'a self,
            _actor: &'a OrgActor,
            _level_id: &'a str,
            input: &'a LeaveInput,
            _level_number: i64,
            _types: &'a [(String, String)],
            _today: &'a str,
            _key: &'a str,
            _now_ms: i64,
        ) -> OrgFuture<'a, Value> {
            let version = input.expected_version + 1;
            Box::pin(async move {
                Ok(
                    json!({"id": "level-leave-k", "version": version, "policyVersionId": "policy-k"}),
                )
            })
        }
        fn commit_submit<'a>(
            &'a self,
            actor: &'a OrgActor,
            _input: &'a SubmitInput,
            _current_version: Option<i64>,
            record_version: i64,
            _key: &'a str,
            _now_ms: i64,
        ) -> OrgFuture<'a, Value> {
            let company = actor.company_id.clone();
            Box::pin(async move {
                Ok(json!({"companyId": company, "status": "submitted", "version": record_version}))
            })
        }
        fn commit_review<'a>(
            &'a self,
            actor: &'a OrgActor,
            _input: &'a DecisionInput,
            _requested_by: &'a str,
            version: i64,
            status: &'a str,
            _key: &'a str,
            _now_ms: i64,
        ) -> OrgFuture<'a, Value> {
            let company = actor.company_id.clone();
            let status = status.to_owned();
            Box::pin(async move {
                Ok(json!({"companyId": company, "status": status, "version": version}))
            })
        }
        fn commit_revoke<'a>(
            &'a self,
            actor: &'a OrgActor,
            _input: &'a RevokeInput,
            version: i64,
            _key: &'a str,
            _now_ms: i64,
        ) -> OrgFuture<'a, Value> {
            let company = actor.company_id.clone();
            Box::pin(async move {
                Ok(json!({"companyId": company, "status": "revoked", "version": version}))
            })
        }
    }

    fn actor(permissions: &[&str]) -> OrgActor {
        OrgActor {
            company_id: "acme-co".into(),
            user_id: "user-1".into(),
            assignment_id: "assign-1".into(),
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
            branch_id: None,
            department_id: None,
            scope_kind: "holding".into(),
        }
    }

    fn ports(reads: FakeReads) -> OrgPorts {
        OrgPorts {
            reads: Arc::new(reads),
            unit: Arc::new(FakeUnit { prior: None }),
        }
    }

    fn ready_reads() -> FakeReads {
        FakeReads {
            authority: true,
            level: Some(2),
            types: vec![("t1".into(), "annual".into()), ("t2".into(), "sick".into())],
            version: 1,
            checks: AcceptanceChecks {
                company_status: Some("active".into()),
                company_name: Some("Acme".into()),
                branches: 1,
                levels: 6,
                ceo: 1,
                incomplete: 0,
            },
            current: None,
        }
    }

    #[tokio::test]
    async fn leave_save_gates_in_retained_order() {
        let input = LeaveInput {
            annual_days: 6.0,
            sick_days: 30.0,
            expected_version: 1,
        };
        // Missing permission fails before any read.
        let error = save_level_leave(
            &ports(ready_reads()),
            &actor(&[]),
            "lvl-2",
            &input,
            "key-0001",
            1_700_000_000_000,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PERMISSION_REQUIRED");
        // Happy path commits version+1.
        let result = save_level_leave(
            &ports(ready_reads()),
            &actor(&["leave.policy.manage"]),
            "lvl-2",
            &input,
            "key-0001",
            1_700_000_000_000,
        )
        .await
        .unwrap();
        assert_eq!(result["version"], 2);
        // Stale version conflicts.
        let mut stale = ready_reads();
        stale.version = 9;
        let error = save_level_leave(
            &ports(stale),
            &actor(&["leave.policy.manage"]),
            "lvl-2",
            &input,
            "key-0001",
            1_700_000_000_000,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "DEFAULT_CHANGED");
    }

    #[tokio::test]
    async fn acceptance_gates_match_retained_codes() {
        let submit = SubmitInput {
            reason: "setup complete".into(),
        };
        let result = submit_acceptance(
            &ports(ready_reads()),
            &actor(&[]),
            &submit,
            "key-0002",
            1_700_000_000_000,
        )
        .await
        .unwrap();
        assert_eq!(result["status"], "submitted");
        assert_eq!(result["version"], 1);
        // Incomplete setup blocks with the retained label list.
        let mut incomplete = ready_reads();
        incomplete.checks.levels = 5;
        let error = submit_acceptance(
            &ports(incomplete),
            &actor(&[]),
            &submit,
            "key-0002",
            1_700_000_000_000,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "COMPANY_SETUP_INCOMPLETE");
        assert!(error.message.contains("Six numbered staff levels"));
        // Self-review is forbidden.
        let mut reads = ready_reads();
        reads.current = Some(AcceptanceRow {
            status: "submitted".into(),
            version: 1,
            requested_by: "user-1".into(),
            reviewed_by: None,
            reason: "setup".into(),
            review_reason: None,
            updated_at: 1,
        });
        let decision = DecisionInput {
            expected_version: 1,
            decision: "accept".into(),
            reason: "looks good".into(),
        };
        let error = review_acceptance(
            &ports(reads),
            &actor(&[]),
            &decision,
            "key-0003",
            1_700_000_000_000,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "INDEPENDENT_REVIEW_REQUIRED");
    }

    #[test]
    fn today_utc_matches_iso_date() {
        assert_eq!(today_utc(1_777_776_000_000), "2026-05-03");
        assert_eq!(civil_from_days(0), (1970, 1, 1));
    }
}
