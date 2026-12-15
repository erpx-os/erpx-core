//! Owner-side Pg ports for the Records self-service summary (r16w38).
//!
//! Implements the Records-owned summary ports over the landed
//! people-payroll owner reads, so composition passes these structs
//! directly to `NativeR3SelfServiceSummaryApp::new`:
//! - `PgSelfServiceLeaveSummary` -> records `LeavePort`, over
//!   `PgLeaveSummaryRead` + `leave_summary` (retired `leaveSummary`);
//! - `PgSelfServiceOvertime` -> records `OvertimePort`, over the
//!   retained `overtimeSetup` reads (active staff, eligibility, people
//!   route) composing `overtime_setup_blockers`.
//!
//! Staff-link failures keep code `STAFF_LINK_REQUIRED` (409) with the
//! retained messages so the Records assembly drives setup guidance.
//! No session, actor or permission is minted here.

use super::native_r3_leave_summary::{
    LeaveSummary, LeaveSummaryQuery, PgLeaveSummaryRead, leave_summary,
};
use super::native_r3_self_service::unavailable;
use super::native_read_sql::{RD_OVERTIME_ELIGIBILITY, read_statement};
use super::overtime_flow_facts::{
    OvertimeFlowFactsActor, PgOvertimeFlowFacts, overtime_setup_blockers,
};
use erpx_commercial_server::public::purchases::PackageEnforcementMode;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use erpx_records_server::public::native_r3_self_service_summary::{
    LeaveFacts, LeavePort, NativeR3SelfServiceSummaryFuture, OvertimeFacts, OvertimePort,
    SelfServiceActor,
};
use sqlx::Row;
use std::time::{SystemTime, UNIX_EPOCH};

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

/// Retained `activeStaff` (`pc_staff_active_person`) narrowed to the
/// setup columns, byte-identical to the overtime preview port
/// (binds: company, now, now, user).
const SQL_ACTIVE_STAFF: &str = "SELECT p.id person_id,e.id engagement_id,e.branch_id,e.department_id,e.worker_type,e.start_date::text start_date,e.end_date::text end_date FROM hr_people p JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id WHERE p.company_id=$1 AND p.status='active' AND p.merged_into_id IS NULL AND p.user_id IS NOT NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')) AND EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=p.user_id AND a.company_id=p.company_id AND a.revoked_at IS NULL AND iam_assignment_active(a.id,$2) AND iam_principal_active(a.user_id,a.company_id,$2) AND a.valid_from<=$2 AND a.valid_until>$3) AND iam_same_person(p.user_id,$4,p.company_id)";

fn staff_link(count: usize) -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "STAFF_LINK_REQUIRED",
        if count > 1 {
            "Multiple active engagements need correction before this action."
        } else {
            "An active employee or contractor engagement and account are required in this company."
        },
    )
}

/// Map the landed leave-summary payload onto the Records leave facts:
/// `setupRequired`/`setupMessage` pass through, `policy` is the summary
/// policy object as JSON (`null` while setup is required).
pub fn leave_facts_from(summary: &LeaveSummary) -> Result<LeaveFacts, BusinessError> {
    Ok(LeaveFacts {
        setup_required: summary.setup_required,
        policy: serde_json::to_value(&summary.policy).map_err(|_| unavailable())?,
        setup_message: summary.setup_message.clone(),
    })
}

/// Pool-backed Records `LeavePort` over the owner leave-summary read.
/// Composition supplies the package mode; branch/department stay unset
/// because the Records actor carries none (see lane REPORT).
pub struct PgSelfServiceLeaveSummary {
    reader: PgLeaveSummaryRead,
    mode: PackageEnforcementMode,
}

impl PgSelfServiceLeaveSummary {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            reader: PgLeaveSummaryRead::new(pool),
            mode: PackageEnforcementMode::Disabled,
        }
    }

    pub fn with_mode(pool: DatabasePool, mode: PackageEnforcementMode) -> Self {
        Self {
            reader: PgLeaveSummaryRead::with_mode(pool, mode),
            mode,
        }
    }
}

impl LeavePort for PgSelfServiceLeaveSummary {
    fn leave<'a>(
        &'a self,
        actor: &'a SelfServiceActor,
    ) -> NativeR3SelfServiceSummaryFuture<'a, LeaveFacts> {
        Box::pin(async move {
            let query = LeaveSummaryQuery::try_new_authorized(
                &actor.company_id,
                &actor.user_id,
                &actor.assignment_id,
                None,
                None,
                now_ms(),
                self.mode,
            )?;
            let summary = leave_summary(&self.reader, &query).await?;
            leave_facts_from(&summary)
        })
    }
}

/// Render one registered `?`-placeholder read statement with `$n`
/// binds (the preview port's conversion, kept local to this module).
fn dollar_sql(kind: &str) -> Result<String, BusinessError> {
    let statement = read_statement(kind).ok_or_else(unavailable)?;
    let mut out = String::with_capacity(statement.sql.len() + 8);
    let mut index = 0_usize;
    for ch in statement.sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    if index != statement.bind_count {
        return Err(unavailable());
    }
    Ok(out)
}

fn transaction_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// Pool-backed Records `OvertimePort`: retained `overtimeSetup` on one
/// Holding transaction — exactly-one active staff (else
/// `STAFF_LINK_REQUIRED`), eligibility, then people route, with
/// blockers in retained order. The workforce purchase gate is not
/// bound (the Records actor carries no branch/department/role to
/// evaluate it with; same seam as the overtime preview port).
pub struct PgSelfServiceOvertime {
    pool: DatabasePool,
}

impl PgSelfServiceOvertime {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl OvertimePort for PgSelfServiceOvertime {
    fn overtime<'a>(
        &'a self,
        actor: &'a SelfServiceActor,
    ) -> NativeR3SelfServiceSummaryFuture<'a, OvertimeFacts> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let actor = actor.clone();
        Box::pin(async move {
            let eligibility_sql = dollar_sql(RD_OVERTIME_ELIGIBILITY)?;
            let now_ms = now_ms();
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let eligibility_sql = eligibility_sql.clone();
                let now = TimestampMillis::new(now_ms);
                Box::pin(async move {
                    let biz = PgTransactionError::<BusinessError>::Business;
                    let staff_rows = sqlx::query(SQL_ACTIVE_STAFF)
                        .bind(actor.company_id.as_str())
                        .bind(now.get())
                        .bind(now.get())
                        .bind(actor.user_id.as_str())
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    if staff_rows.len() != 1 {
                        return Err(biz(staff_link(staff_rows.len())));
                    }
                    let engagement_id: String = staff_rows[0]
                        .try_get("engagement_id")
                        .map_err(|_| biz(unavailable()))?;
                    let worker_type: String = staff_rows[0]
                        .try_get("worker_type")
                        .map_err(|_| biz(unavailable()))?;
                    let eligible: Option<bool> = sqlx::query_scalar::<_, bool>(
                        sqlx::AssertSqlSafe(eligibility_sql.as_str()),
                    )
                    .bind(actor.company_id.as_str())
                    .bind(engagement_id.as_str())
                    .fetch_optional(&mut *connection)
                    .await
                    .map_err(|_| biz(unavailable()))?;
                    let flow_actor = OvertimeFlowFactsActor {
                        user_id: actor.user_id.clone(),
                        company_id: actor.company_id.clone(),
                        assignment_id: actor.assignment_id.clone(),
                        role: String::new(),
                        branch_id: None,
                        department_id: None,
                        has_inventory_read: false,
                        has_commerce_read: false,
                        has_leave_evidence_read: false,
                        has_authority_context: false,
                        session_id: None,
                        authority_revision: None,
                        assignment_version: None,
                        role_revision: None,
                        identity_version: None,
                        emergency_until: None,
                        hr_appointment_version: None,
                    };
                    let route = PgOvertimeFlowFacts
                        .overtime_route_steps(
                            &mut *connection,
                            &flow_actor,
                            &actor.company_id,
                            &actor.user_id,
                            &[],
                            now,
                        )
                        .await?;
                    Ok(OvertimeFacts {
                        blockers: overtime_setup_blockers(
                            eligible,
                            &worker_type,
                            route.blocked_reason.as_deref(),
                        ),
                    })
                })
            })
            .await
            .map_err(transaction_business)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_r3_leave_summary::SummaryPolicy;
    use serde_json::json;

    #[test]
    fn staff_link_gate_keeps_retained_codes_and_messages() {
        let none = staff_link(0);
        assert_eq!(none.code, "STAFF_LINK_REQUIRED");
        assert_eq!(none.kind, FailureKind::Conflict);
        assert_eq!(
            none.message,
            "An active employee or contractor engagement and account are required in this company."
        );
        let many = staff_link(2);
        assert_eq!(many.code, "STAFF_LINK_REQUIRED");
        assert_eq!(
            many.message,
            "Multiple active engagements need correction before this action."
        );
    }

    #[test]
    fn leave_facts_map_policy_and_setup_fields() {
        let ready = LeaveSummary {
            as_of: 1,
            setup_required: false,
            setup_message: None,
            policy: Some(SummaryPolicy {
                id: "pv-1".into(),
                name: "Annual".into(),
                version: 2,
                timezone: "Asia/Bangkok".into(),
            }),
            balances: vec![],
            upcoming: vec![],
            pending: vec![],
            history: vec![],
            holidays: vec![],
            purchase: None,
        };
        let facts = leave_facts_from(&ready).unwrap();
        assert!(!facts.setup_required);
        assert_eq!(facts.setup_message, None);
        assert_eq!(
            facts.policy,
            json!({"id": "pv-1", "name": "Annual", "version": 2, "timezone": "Asia/Bangkok"})
        );

        let setup = LeaveSummary {
            setup_required: true,
            setup_message: Some("Set up leave.".into()),
            policy: None,
            ..ready
        };
        let facts = leave_facts_from(&setup).unwrap();
        assert!(facts.setup_required);
        assert_eq!(facts.setup_message.as_deref(), Some("Set up leave."));
        assert_eq!(facts.policy, serde_json::Value::Null);
    }

    #[test]
    fn eligibility_statement_renders_dollar_binds() {
        let sql = dollar_sql(RD_OVERTIME_ELIGIBILITY).unwrap();
        assert_eq!(
            sql,
            "SELECT eligible FROM overtime_eligibility WHERE company_id=$1 AND engagement_id=$2"
        );
        assert!(dollar_sql("people_payroll_rd_missing_kind").is_err());
    }
}
