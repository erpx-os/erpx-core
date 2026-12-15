//! First Pg `WsBackend` port (the leave `*_on` shape, r14r52 spec):
//! caller-transaction executors for the primitives whose SQL or
//! planner already exists, plus the pure Company-HR pre-gate and
//! purpose resolution. The caller owns the Holding transaction; this
//! backend holds no pool and opens no unit of work, so proof inserts
//! roll back with the writer (r12i22 deferred item 1).
//!
//! Landed here: `schema_on` (P-5), `receipt_on` (P-10 receipt arm),
//! `source_witness_on`/`placement_witness_on` (P-11, via the
//! `native_read_sql` registry), `active_staff_person_on` (P-9,
//! exactly-one semantics over the `staff_facts` predicate with the
//! correct projection), `person_image_on` (P-14, the lane-9 SQL on
//! the caller connection), `evidence_on` (P-15, the Workflow wave3
//! evidence statement renumbered), `starter_insert_on` /
//! `placement_insert_on` (P-17 same-connection staging; the caller
//! requires `rows_affected == 1`), `ws_releases` +
//! `require_company_hr` (the pure part of P-3) and the purpose
//! helpers (P-4 resolution arm).
//!
//! Still deferred, blocked on the sealed-actor expansion (P-1) and
//! the tx-scoped unit/binding registry (P-16): the composed
//! Company-HR gate over queued IAM (P-3 DB arm), purchase checks and
//! boundary orchestration (P-4 DB arm), source locks (P-2), the
//! state assembler and dual-db subject/accounts reads
//! (P-6/P-7/P-8), ledger replay (P-10 replay arm), the
//! directory/lifecycle writers (P-12/P-13) and the composition
//! finalization wrapper (P-18). Until those land this type does not
//! implement `WsBackend`; composition binds it per operation inside
//! its serializable transaction once P-1/P-16 exist. The lane-9
//! fail-closed image validation (`validate_image`) stays with the
//! lane-9 owner port; `person_image_on` returns the raw scalar the
//! engine compares verbatim within one transaction.

use super::application::{WsConsumer, WsPurpose, ws_policy};
use super::domain::{LearningWorkerStartupActor, unavailable};
use super::postgres::{SQL_WORKER_STARTUP_RECEIPT, SQL_WORKER_STARTUP_SCHEMA};
use crate::adapters::native_lane_9::SQL_PERSON_IMAGE;
use crate::adapters::native_read_sql::{
    RD_WORKER_STARTUP_PLACEMENT_LEARN, RD_WORKER_STARTUP_PLACEMENT_PROJECTS,
    RD_WORKER_STARTUP_SOURCE_LEARN, RD_WORKER_STARTUP_SOURCE_PROJECTS, read_statement,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};

/// Command evidence image (`wf_native_project_worker_command_evidence`,
/// Workflow wave3 planner; `?` renumbered to `$1..$6`). Binds
/// `[recordId, companyId]` three times, in TS order.
pub const SQL_WORKER_STARTUP_EVIDENCE: &str = "SELECT jsonb_build_object('receipts',(SELECT jsonb_agg(to_jsonb(r) ORDER BY r.command_id) FROM command_receipts r WHERE r.record_id=$1 AND r.authority_json::jsonb->>'companyId'=$2),'audit',(SELECT jsonb_agg(to_jsonb(a) ORDER BY a.id) FROM audit_events a JOIN command_receipts r ON r.command_id=a.command_id WHERE a.record_id=$3 AND r.authority_json::jsonb->>'companyId'=$4),'outbox',(SELECT jsonb_agg(to_jsonb(o) ORDER BY o.id) FROM outbox_events o WHERE o.aggregate_id=$5 AND o.payload_json::jsonb->>'companyId'=$6))::text image";

/// Active-staff person read (`activeStaff` narrowed, r14r52 2.3):
/// the `staff_facts::active_staff` predicate, selecting `p.id` so
/// the caller can enforce exactly-one semantics (the existing
/// `LIMIT 1` branch/department projection is the wrong shape here).
/// `LIMIT 2` bounds the fetch; two rows already prove ambiguity.
pub const SQL_ACTIVE_STAFF_PERSON: &str = "SELECT p.id FROM hr_people p JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id WHERE p.company_id=$1 AND p.user_id=$2 AND p.status='active' AND p.merged_into_id IS NULL AND p.user_id IS NOT NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')) ORDER BY p.legal_name,e.start_date DESC,e.id LIMIT 2";

/// Renumber registry `?` placeholders to sqlx `$n`, in order (the
/// leave `preview::numbered` precedent, owner-local copy).
fn numbered(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0_usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

/// Per-consumer production releases the Company-HR gate asserts
/// (`workerStartupSourcePolicy.releases`, TS unit.ts:52); the stdin
/// `WsPolicy` carries no `releases` field (r14r52 2.1).
pub fn ws_releases(consumer: WsConsumer) -> [&'static str; 2] {
    match consumer {
        WsConsumer::Learn => ["learning", "people_payroll"],
        WsConsumer::Projects => ["projects", "people_payroll"],
    }
}

fn company_hr_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMPANY_HR_REQUIRED",
        "Use a current Company HR and Organization assignment.",
    )
}

/// Pure Company-HR pre-gate over the bounded header actor
/// (TS unit.ts:48): both permissions must be present. The
/// beta/scope/branch/department rejection and the queued/company
/// authority sequencing need the sealed actor (P-1/P-3 DB arm) and
/// run in composition; this gate never substitutes for them.
pub fn require_company_hr(actor: &LearningWorkerStartupActor) -> Result<(), BusinessError> {
    let has = |permission: &str| actor.permissions.iter().any(|held| held == permission);
    if has("people.manage") && has("organization.manage") {
        Ok(())
    } else {
        Err(company_hr_required())
    }
}

/// Prepare/submit purpose (TS `worker-startup.ts:66`): a prior own
/// receipt replays under `history`, fresh work under `new-work`.
pub fn history_purpose(has_receipt: bool) -> WsPurpose {
    if has_receipt {
        WsPurpose::History
    } else {
        WsPurpose::NewWork
    }
}

/// Cancel purpose (TS `worker-startup.ts:107`): a prior own receipt
/// replays under `history`, fresh work settles existing rows.
pub fn cancel_purpose(has_receipt: bool) -> WsPurpose {
    if has_receipt {
        WsPurpose::History
    } else {
        WsPurpose::SettleExisting
    }
}

/// `{recordId, resultJson, requestHash}` receipt value (trait doc,
/// application.rs:300); `resultJson` is parsed when it is JSON text
/// and kept as the raw string otherwise.
fn receipt_value(record_id: &str, result_json: &str, request_hash: &str) -> Value {
    let parsed = serde_json::from_str(result_json).unwrap_or_else(|_| json!(result_json));
    json!({
        "recordId": record_id,
        "resultJson": parsed,
        "requestHash": request_hash,
    })
}

/// Caller-transaction Pg backend primitives. Unit struct: the
/// connection (and transaction) is supplied per call by composition.
#[derive(Clone, Copy, Debug, Default)]
pub struct PgWsBackend;

impl PgWsBackend {
    /// Schema witness (P-5): binds `[starterTable, placementTable]`
    /// from the fixed consumer policy, returns `ready`.
    pub async fn schema_on(
        &self,
        connection: &mut PgConnection,
        consumer: WsConsumer,
    ) -> Result<bool, BusinessError> {
        let policy = ws_policy(consumer);
        sqlx::query_scalar::<_, bool>(SQL_WORKER_STARTUP_SCHEMA)
            .bind(policy.starter_table)
            .bind(policy.placement_table)
            .fetch_one(&mut *connection)
            .await
            .map_err(|_| unavailable())
    }

    /// Own-receipt history read (P-10 receipt arm): binds
    /// `[key, operation, actorId, companyId]`; `None` = fresh work.
    pub async fn receipt_on(
        &self,
        connection: &mut PgConnection,
        actor: &LearningWorkerStartupActor,
        key: &str,
        operation: &str,
    ) -> Result<Option<Value>, BusinessError> {
        let row = sqlx::query(SQL_WORKER_STARTUP_RECEIPT)
            .bind(key)
            .bind(operation)
            .bind(actor.user_id.as_str())
            .bind(actor.company_id.as_str())
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        Ok(row.map(|row| {
            let record_id: String = row.try_get("record_id").unwrap_or_default();
            // `result_json` is text in the owner schema; tolerate a
            // JSONB projection by stringifying the decoded value.
            let result_json: String = row
                .try_get("result_json")
                .or_else(|_| {
                    row.try_get::<Value, _>("result_json")
                        .map(|value| value.to_string())
                })
                .unwrap_or_default();
            let request_hash: String = row.try_get("request_hash").unwrap_or_default();
            receipt_value(&record_id, &result_json, &request_hash)
        }))
    }

    /// Starter source witness (P-11): the `rd_worker_startup_source_*`
    /// statement for the consumer is non-empty. Binds
    /// `[companyId, personId, key, accountId]`.
    pub async fn source_witness_on(
        &self,
        connection: &mut PgConnection,
        consumer: WsConsumer,
        company_id: &str,
        person_id: &str,
        key: &str,
        account_id: &str,
    ) -> Result<bool, BusinessError> {
        let kind = match consumer {
            WsConsumer::Learn => RD_WORKER_STARTUP_SOURCE_LEARN,
            WsConsumer::Projects => RD_WORKER_STARTUP_SOURCE_PROJECTS,
        };
        let statement = read_statement(kind).ok_or_else(unavailable)?;
        if statement.bind_count != 4 {
            return Err(unavailable());
        }
        let row: Option<i32> = sqlx::query_scalar(sqlx::AssertSqlSafe(numbered(statement.sql)))
            .bind(company_id)
            .bind(person_id)
            .bind(key)
            .bind(account_id)
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        Ok(row.is_some())
    }

    /// Placement witness (P-11): the `rd_worker_startup_placement_*`
    /// statement for the consumer is non-empty. Binds
    /// `[companyId, resultId, key]`. A missing row is `Ok(false)`;
    /// only infrastructure failure is `Err` (engine.rs:944 swallows
    /// errors to `false`, so both readings agree there).
    pub async fn placement_witness_on(
        &self,
        connection: &mut PgConnection,
        consumer: WsConsumer,
        company_id: &str,
        result_id: &str,
        key: &str,
    ) -> Result<bool, BusinessError> {
        let kind = match consumer {
            WsConsumer::Learn => RD_WORKER_STARTUP_PLACEMENT_LEARN,
            WsConsumer::Projects => RD_WORKER_STARTUP_PLACEMENT_PROJECTS,
        };
        let statement = read_statement(kind).ok_or_else(unavailable)?;
        if statement.bind_count != 3 {
            return Err(unavailable());
        }
        let row: Option<i32> = sqlx::query_scalar(sqlx::AssertSqlSafe(numbered(statement.sql)))
            .bind(company_id)
            .bind(result_id)
            .bind(key)
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        Ok(row.is_some())
    }

    /// Exactly-one active-staff person (P-9): `Some(person_id)` only
    /// when precisely one active, unmerged engagement row resolves;
    /// zero or multiple rows map to `None` (the engine's not-ready).
    pub async fn active_staff_person_on(
        &self,
        connection: &mut PgConnection,
        company_id: &str,
        user_id: &str,
    ) -> Result<Option<String>, BusinessError> {
        let rows: Vec<String> = sqlx::query_scalar(SQL_ACTIVE_STAFF_PERSON)
            .bind(company_id)
            .bind(user_id)
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        Ok(match rows.as_slice() {
            [only] => Some(only.clone()),
            _ => None,
        })
    }

    /// Person image on the caller connection (P-14): the lane-9
    /// statement verbatim, seven `[personId, companyId]` bind pairs.
    /// A missing row maps to `""` (same-backend equality semantics,
    /// r14r52 2.11 note applies to the evidence pair below).
    pub async fn person_image_on(
        &self,
        connection: &mut PgConnection,
        company_id: &str,
        person_id: &str,
    ) -> Result<String, BusinessError> {
        let mut query = sqlx::query_scalar::<_, String>(SQL_PERSON_IMAGE);
        for _ in 0..7 {
            query = query.bind(person_id).bind(company_id);
        }
        query
            .fetch_optional(&mut *connection)
            .await
            .map(|row| row.unwrap_or_default())
            .map_err(|_| unavailable())
    }

    /// Command evidence image (P-15): binds `[recordId, companyId]`
    /// three times; SQL NULL/missing maps to `""` consistently, so
    /// capture/verify equality inside one backend is preserved.
    pub async fn evidence_on(
        &self,
        connection: &mut PgConnection,
        company_id: &str,
        record_id: &str,
    ) -> Result<String, BusinessError> {
        sqlx::query_scalar::<_, String>(SQL_WORKER_STARTUP_EVIDENCE)
            .bind(record_id)
            .bind(company_id)
            .bind(record_id)
            .bind(company_id)
            .bind(record_id)
            .bind(company_id)
            .fetch_optional(&mut *connection)
            .await
            .map(|row| row.unwrap_or_default())
            .map_err(|_| unavailable())
    }

    /// Starter proof insert on the caller connection (P-17). Binds
    /// `[personId, companyId, accountId, engagementId, key,
    /// proofJson, key, operation, personId]`; `proofJson` is the
    /// compact `proof.to_string()` the engine built. The caller
    /// requires `rows_affected == 1` (0 means the receipt row is
    /// absent/mismatched; the engine maps that to `SOURCE_CHANGED`).
    #[allow(clippy::too_many_arguments)]
    pub async fn starter_insert_on(
        &self,
        connection: &mut PgConnection,
        consumer: WsConsumer,
        person_id: &str,
        company_id: &str,
        account_id: &str,
        engagement_id: &str,
        key: &str,
        proof_json: &str,
        operation: &str,
    ) -> Result<u64, BusinessError> {
        let sql = match consumer {
            WsConsumer::Learn => super::postgres::SQL_WORKER_STARTER_INSERT,
            WsConsumer::Projects => {
                crate::adapters::native_r3_project_worker_startup::SQL_WORKER_STARTER_INSERT
            }
        };
        let done = sqlx::query(sql)
            .bind(person_id)
            .bind(company_id)
            .bind(account_id)
            .bind(engagement_id)
            .bind(key)
            .bind(proof_json)
            .bind(key)
            .bind(operation)
            .bind(person_id)
            .execute(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        Ok(done.rows_affected())
    }

    /// Placement proof insert on the caller connection (P-17).
    /// Binds `[caseId, companyId, personId, engagementId,
    /// starterCommandId, key, proofJson, key, caseId]`; the SQL
    /// pins `operation='people.lifecycle.submit'`. The caller
    /// requires `rows_affected == 1`.
    #[allow(clippy::too_many_arguments)]
    pub async fn placement_insert_on(
        &self,
        connection: &mut PgConnection,
        consumer: WsConsumer,
        case_id: &str,
        company_id: &str,
        person_id: &str,
        engagement_id: &str,
        starter_command_id: &str,
        key: &str,
        proof_json: &str,
    ) -> Result<u64, BusinessError> {
        let sql = match consumer {
            WsConsumer::Learn => super::postgres::SQL_WORKER_PLACEMENT_INSERT,
            WsConsumer::Projects => {
                crate::adapters::native_r3_project_worker_startup::SQL_WORKER_PLACEMENT_INSERT
            }
        };
        let done = sqlx::query(sql)
            .bind(case_id)
            .bind(company_id)
            .bind(person_id)
            .bind(engagement_id)
            .bind(starter_command_id)
            .bind(key)
            .bind(proof_json)
            .bind(key)
            .bind(case_id)
            .execute(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        Ok(done.rows_affected())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_r3_learning_worker_startup::domain::LearningWorkerStartupActor;

    fn actor(permissions: &[&str]) -> LearningWorkerStartupActor {
        LearningWorkerStartupActor {
            company_id: "co-1".to_owned(),
            user_id: "user-1".to_owned(),
            assignment_id: "asg-1".to_owned(),
            permissions: permissions.iter().map(|p| p.to_string()).collect(),
        }
    }

    #[test]
    fn releases_match_the_ts_source_policy() {
        assert_eq!(
            ws_releases(WsConsumer::Learn),
            ["learning", "people_payroll"]
        );
        assert_eq!(
            ws_releases(WsConsumer::Projects),
            ["projects", "people_payroll"]
        );
    }

    #[test]
    fn company_hr_pre_gate_requires_both_permissions() {
        assert!(require_company_hr(&actor(&["people.manage", "organization.manage"])).is_ok());
        for missing in [
            &["people.manage"][..],
            &["organization.manage"][..],
            &[][..],
        ] {
            let error = require_company_hr(&actor(missing)).unwrap_err();
            assert_eq!(error.code, "COMPANY_HR_REQUIRED");
            assert_eq!(error.kind, FailureKind::Forbidden);
        }
    }

    #[test]
    fn purpose_helpers_match_the_ts_matrix() {
        assert_eq!(history_purpose(true), WsPurpose::History);
        assert_eq!(history_purpose(false), WsPurpose::NewWork);
        assert_eq!(cancel_purpose(true), WsPurpose::History);
        assert_eq!(cancel_purpose(false), WsPurpose::SettleExisting);
    }

    #[test]
    fn numbered_renumbers_question_marks_in_order() {
        assert_eq!(numbered("a=? AND b=? AND c=$1"), "a=$1 AND b=$2 AND c=$1");
        assert_eq!(numbered("no binds"), "no binds");
    }

    #[test]
    fn receipt_value_parses_json_and_keeps_raw_text() {
        assert_eq!(
            receipt_value("lifecycle-k", r#"{"id":"x","version":1}"#, "hash-1"),
            json!({"recordId":"lifecycle-k","resultJson":{"id":"x","version":1},"requestHash":"hash-1"})
        );
        assert_eq!(
            receipt_value("p-1", "not json", "hash-2")["resultJson"],
            json!("not json")
        );
    }

    #[test]
    fn witness_statements_resolve_with_the_bound_counts() {
        for (kind, binds, last) in [
            (RD_WORKER_STARTUP_SOURCE_LEARN, 4, "$4"),
            (RD_WORKER_STARTUP_SOURCE_PROJECTS, 4, "$4"),
            (RD_WORKER_STARTUP_PLACEMENT_LEARN, 3, "$3"),
            (RD_WORKER_STARTUP_PLACEMENT_PROJECTS, 3, "$3"),
        ] {
            let statement = read_statement(kind).expect("witness statement registered");
            assert_eq!(statement.bind_count, binds, "{kind}");
            let sql = numbered(statement.sql);
            assert!(!sql.contains('?'), "{kind} keeps a placeholder");
            assert!(sql.contains(last), "{kind} missing {last}");
        }
    }

    #[test]
    fn evidence_and_active_staff_sql_keep_their_shapes() {
        assert!(!SQL_WORKER_STARTUP_EVIDENCE.contains('?'));
        for bind in ["$1", "$2", "$3", "$4", "$5", "$6"] {
            assert!(SQL_WORKER_STARTUP_EVIDENCE.contains(bind), "missing {bind}");
        }
        assert!(SQL_WORKER_STARTUP_EVIDENCE.contains("jsonb_build_object('receipts'"));
        assert!(
            SQL_WORKER_STARTUP_EVIDENCE.contains("FROM audit_events a JOIN command_receipts r")
        );
        assert!(
            SQL_WORKER_STARTUP_EVIDENCE.contains("FROM outbox_events o WHERE o.aggregate_id=$5")
        );
        assert!(SQL_ACTIVE_STAFF_PERSON.starts_with("SELECT p.id FROM hr_people p"));
        assert!(SQL_ACTIVE_STAFF_PERSON.contains("p.merged_into_id IS NULL"));
        assert!(SQL_ACTIVE_STAFF_PERSON.contains("e.status='active'"));
        assert!(!SQL_ACTIVE_STAFF_PERSON.contains("LIMIT 1"));
        assert!(SQL_ACTIVE_STAFF_PERSON.contains("LIMIT 2"));
    }

    #[test]
    fn schema_binds_come_from_the_fixed_consumer_policy() {
        let learn = ws_policy(WsConsumer::Learn);
        assert_eq!(learn.starter_table, "people_learning_worker_starters");
        assert_eq!(learn.placement_table, "people_learning_worker_placements");
        let projects = ws_policy(WsConsumer::Projects);
        assert_eq!(projects.starter_table, "people_project_worker_starters");
        assert_eq!(projects.placement_table, "people_project_worker_placements");
    }

    #[test]
    fn person_image_sql_is_the_lane9_statement() {
        assert_eq!(SQL_PERSON_IMAGE.matches('$').count(), 14);
        assert!(SQL_PERSON_IMAGE.contains("jsonb_build_object"));
    }
}
