//! Pooled-step non-override decision evidence for the native R3
//! expenses approval bridge: the retained Workflow
//! `expenseDecisionEvidence` assembly
//! (`modules/workflow/server/src/application/approvals.ts`
//! `prepareDecision` pooled arm), executed people-locally on the
//! caller's transaction.
//!
//! Arm selection mirrors the retained ternary exactly: override
//! wins; otherwise an expense step carrying an approver pool
//! (`approver_pool_json` truthy, i.e. a present non-empty string)
//! records pooled evidence; every other non-override decision
//! records plain evidence. The pooled payload carries no outcome,
//! so approve and reject neighbours record identical pooled
//! evidence for the same step (only the override arm embeds
//! `outcome`).
//!
//! The three retained reads, executed verbatim:
//! - assignments: identity lane-12
//!   `APPROVAL_EXPENSE_EVIDENCE_SQL` (company + assignment binds,
//!   double-now), projected in SELECT column order.
//! - receipts: Files `RD_WORKFLOW_APPROVAL_EVIDENCE`
//!   (`owner_type='expense_claim'`, single record bind, no company
//!   predicate), projected in SELECT column order.
//! - person: [`expense_decision_person`] (the retained
//!   `activeStaff` catch: zero or multiple rows read `null`).
//!
//! `companyId`/`branchId`/`departmentId` come from the approval
//! *instance* row, never the actor (the retained
//! `expenseDecisionEvidence` binds). `eligiblePersonIds` is the
//! preview's `eligibleApproverIds` (revalidated pool candidates
//! expanded through person identities, empty when blocked).
//! Any read failure fails closed with
//! `EXPENSE_APPROVAL_PORT_UNAVAILABLE` — no evidence is fabricated.

use crate::adapters::expense_flow_facts::{
    ExpenseDecisionEvidenceActor, expense_decision_person,
};
use crate::domain::expense::expense_approval_port_unavailable;
use erpx_platform_shared_server::public::{BusinessError, TimestampMillis};
use serde_json::Value;
use sqlx::{PgConnection, Row};

/// Which evidence shape a decision records (see module docs).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Arm {
    Plain,
    Pooled,
    Override,
}

/// Retained arm selection: override first, then pooled expense
/// steps, then plain. `approve` never changes the arm — approve
/// and reject neighbours share the pooled/plain shapes.
pub(crate) fn arm(approve: bool, override_decision: bool, pooled: bool) -> Arm {
    match (approve, override_decision, pooled) {
        (_, true, _) => Arm::Override,
        (true, false, true) | (false, false, true) => Arm::Pooled,
        (true, false, false) | (false, false, false) => Arm::Plain,
    }
}

/// Current-step + instance facts the pooled payload embeds.
pub(crate) struct Step<'a> {
    pub company_id: &'a str,
    pub branch_id: Option<&'a str>,
    pub department_id: Option<&'a str>,
    pub stage: Option<&'a str>,
    pub authority: &'a str,
    pub required_role: Option<&'a str>,
    pub route_snapshot_json: Option<&'a str>,
    pub eligible_ids: &'a [String],
}

/// Pre-read evidence arms, already serialized in retained column
/// order (`assignments`/`receipts` are JSON array texts).
pub(crate) struct Reads {
    pub assignments_json: String,
    pub receipts_json: String,
    pub person_json: Option<String>,
}

fn q(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn opt(value: Option<&str>) -> String {
    value.map_or_else(|| "null".to_owned(), q)
}

/// `activeAuthority` with retained JS spread semantics: role and
/// assignmentId lead, authority entries overwrite in place.
fn authority_json(actor: &ExpenseDecisionEvidenceActor) -> String {
    let mut entries: Vec<(String, Value)> = vec![
        ("role".to_owned(), Value::String(actor.role.clone())),
        (
            "assignmentId".to_owned(),
            Value::String(actor.assignment_id.clone()),
        ),
    ];
    for (key, value) in &actor.authority_entries {
        if let Some(existing) = entries.iter_mut().find(|(k, _)| k == key) {
            existing.1 = value.clone();
        } else {
            entries.push((key.clone(), value.clone()));
        }
    }
    let mut out = String::from("{");
    for (index, (key, value)) in entries.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push_str(&q(key));
        out.push(':');
        out.push_str(&value.to_string());
    }
    out.push('}');
    out
}

/// Pooled evidence, byte-exact retained key order:
/// `{actorId,companyId,branchId,departmentId,stage,authority,
/// requiredRole,route,eligiblePersonIds,activeAuthority,
/// assignments,person,receipts}`. `route` embeds the stored
/// snapshot text verbatim (empty/absent reads `{}`); `person`
/// embeds the decision-person JSON text (`null` when absent).
pub(crate) fn pooled_json(
    actor: &ExpenseDecisionEvidenceActor,
    step: &Step<'_>,
    reads: &Reads,
) -> String {
    let route = match step.route_snapshot_json {
        Some(text) if !text.is_empty() => text.to_owned(),
        _ => "{}".to_owned(),
    };
    let eligible = step
        .eligible_ids
        .iter()
        .map(|id| q(id))
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "{{\"actorId\":{},\"companyId\":{},\"branchId\":{},\"departmentId\":{},\"stage\":{},\"authority\":{},\"requiredRole\":{},\"route\":{},\"eligiblePersonIds\":[{}],\"activeAuthority\":{},\"assignments\":{},\"person\":{},\"receipts\":{}}}",
        q(&actor.user_id),
        q(step.company_id),
        opt(step.branch_id),
        opt(step.department_id),
        opt(step.stage),
        q(step.authority),
        opt(step.required_role),
        route,
        eligible,
        authority_json(actor),
        reads.assignments_json,
        reads.person_json.as_deref().unwrap_or("null"),
        reads.receipts_json,
    )
}

fn num(row: &sqlx::postgres::PgRow, column: &str) -> Result<i64, BusinessError> {
    row.try_get::<i64, _>(column)
        .or_else(|_| row.try_get::<i32, _>(column).map(i64::from))
        .map_err(|_| expense_approval_port_unavailable())
}

fn txt(row: &sqlx::postgres::PgRow, column: &str) -> Result<String, BusinessError> {
    row.try_get(column)
        .map_err(|_| expense_approval_port_unavailable())
}

fn opt_txt(row: &sqlx::postgres::PgRow, column: &str) -> Result<Option<String>, BusinessError> {
    row.try_get::<Option<String>, _>(column)
        .map_err(|_| expense_approval_port_unavailable())
}

/// Identity lane-12 `APPROVAL_EXPENSE_EVIDENCE_SQL`, verbatim with
/// `$1..$4` binds (company, assignment, now, now).
const SQL_ASSIGNMENTS: &str = "SELECT id,role,scope_kind,scope_node_id,valid_from,valid_until FROM assignments WHERE company_id=$1 AND id=$2 AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=$3 AND valid_until>$4 ORDER BY id";

/// Files `RD_WORKFLOW_APPROVAL_EVIDENCE`, verbatim (single record
/// bind, no company predicate, retained).
const SQL_RECEIPTS: &str = "SELECT id,revision,checksum_sha256,original_name FROM attachments WHERE owner_type='expense_claim' AND owner_id=$1 AND revoked_at IS NULL ORDER BY id";

fn assignment_json(row: &sqlx::postgres::PgRow) -> Result<String, BusinessError> {
    Ok(format!(
        "{{\"id\":{},\"role\":{},\"scope_kind\":{},\"scope_node_id\":{},\"valid_from\":{},\"valid_until\":{}}}",
        q(&txt(row, "id")?),
        q(&txt(row, "role")?),
        q(&txt(row, "scope_kind")?),
        opt(opt_txt(row, "scope_node_id")?.as_deref()),
        num(row, "valid_from")?,
        num(row, "valid_until")?,
    ))
}

fn receipt_json(row: &sqlx::postgres::PgRow) -> Result<String, BusinessError> {
    Ok(format!(
        "{{\"id\":{},\"revision\":{},\"checksum_sha256\":{},\"original_name\":{}}}",
        q(&txt(row, "id")?),
        num(row, "revision")?,
        opt(opt_txt(row, "checksum_sha256")?.as_deref()),
        opt(opt_txt(row, "original_name")?.as_deref()),
    ))
}

/// The three retained pooled reads on the caller's connection.
/// `company_id` is the instance company (assignments + person
/// binds); receipts bind the record id only. Any failure fails
/// closed with the approval-port-unavailable code.
pub(crate) async fn read_pooled(
    connection: &mut PgConnection,
    company_id: &str,
    assignment_id: &str,
    record_id: &str,
    user_id: &str,
    now: TimestampMillis,
) -> Result<Reads, BusinessError> {
    let unavailable = expense_approval_port_unavailable();
    let rows = sqlx::query(SQL_ASSIGNMENTS)
        .bind(company_id)
        .bind(assignment_id)
        .bind(now.get())
        .bind(now.get())
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable.clone())?;
    let mut assignments = String::from("[");
    for (index, row) in rows.iter().enumerate() {
        if index > 0 {
            assignments.push(',');
        }
        assignments.push_str(&assignment_json(row)?);
    }
    assignments.push(']');

    let rows = sqlx::query(SQL_RECEIPTS)
        .bind(record_id)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable.clone())?;
    let mut receipts = String::from("[");
    for (index, row) in rows.iter().enumerate() {
        if index > 0 {
            receipts.push(',');
        }
        receipts.push_str(&receipt_json(row)?);
    }
    receipts.push(']');

    // Retained `activeStaff` catch: zero/multiple rows read null
    // inside `expense_decision_person`; persistence failures fail
    // closed here rather than recording a fabricated person.
    let person_json = expense_decision_person(connection, company_id, user_id, now)
        .await
        .map_err(|_| unavailable)?;
    Ok(Reads {
        assignments_json: assignments,
        receipts_json: receipts,
        person_json,
    })
}

/// Full pooled evidence for one decision on the caller's
/// connection: the three retained reads plus the byte-exact
/// assembly. `assignment_id`/`user_id` are the deciding actor's.
pub(crate) async fn pooled_on(
    connection: &mut PgConnection,
    actor: &ExpenseDecisionEvidenceActor,
    step: &Step<'_>,
    assignment_id: &str,
    record_id: &str,
    now: TimestampMillis,
) -> Result<String, BusinessError> {
    let reads = read_pooled(
        connection,
        step.company_id,
        assignment_id,
        record_id,
        &actor.user_id,
        now,
    )
    .await?;
    Ok(pooled_json(actor, step, &reads))
}

#[cfg(test)]
#[path = "../../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use sqlx::Connection;

    fn actor() -> ExpenseDecisionEvidenceActor {
        ExpenseDecisionEvidenceActor {
            user_id: "boss-user".into(),
            company_id: "company".into(),
            assignment_id: "a-boss".into(),
            role: "finance_approver".into(),
            branch_id: Some("branch".into()),
            department_id: None,
            authority_entries: vec![
                ("sessionId".into(), Value::String("s1".into())),
                ("revision".into(), serde_json::json!(2)),
            ],
        }
    }

    #[test]
    fn arm_matrix_holds_for_approve_and_reject_neighbours() {
        // Override wins on both neighbours; pooled and plain are
        // shared by approve and reject (no outcome in either arm).
        for approve in [true, false] {
            assert_eq!(arm(approve, true, true), Arm::Override, "{approve}");
            assert_eq!(arm(approve, true, false), Arm::Override, "{approve}");
            assert_eq!(arm(approve, false, true), Arm::Pooled, "{approve}");
            assert_eq!(arm(approve, false, false), Arm::Plain, "{approve}");
        }
    }

    #[test]
    fn pooled_json_is_byte_exact_and_carries_no_outcome() {
        let reads = Reads {
            assignments_json: "[{\"id\":\"a-1\",\"role\":\"finance_approver\",\
                 \"scope_kind\":\"holding\",\"scope_node_id\":null,\"valid_from\":0,\"valid_until\":9000000000000}]"
                .replace(' ', ""),
            receipts_json: "[{\"id\":\"r-1\",\"revision\":3,\"checksum_sha256\":\"abc\",\
                 \"original_name\":\"receipt.pdf\"}]"
                .replace(' ', ""),
            person_json: Some("{\"person_id\":\"p-boss\"}".into()),
        };
        let eligible = vec!["boss-user".to_owned(), "alias-boss".to_owned()];
        let step = Step {
            company_id: "company",
            branch_id: Some("branch"),
            department_id: None,
            stage: Some("accounts_review"),
            authority: "named",
            required_role: Some("finance_approver"),
            route_snapshot_json: Some("{\"departmentPolicyVersion\":2}"),
            eligible_ids: &eligible,
        };
        let json = pooled_json(&actor(), &step, &reads);
        assert_eq!(
            json,
            "{\"actorId\":\"boss-user\",\"companyId\":\"company\",\"branchId\":\"branch\",\
             \"departmentId\":null,\"stage\":\"accounts_review\",\"authority\":\"named\",\
             \"requiredRole\":\"finance_approver\",\"route\":{\"departmentPolicyVersion\":2},\
             \"eligiblePersonIds\":[\"boss-user\",\"alias-boss\"],\
             \"activeAuthority\":{\"role\":\"finance_approver\",\"assignmentId\":\"a-boss\",\
             \"sessionId\":\"s1\",\"revision\":2},\
             \"assignments\":[{\"id\":\"a-1\",\"role\":\"finance_approver\",\"scope_kind\":\"holding\",\
             \"scope_node_id\":null,\"valid_from\":0,\"valid_until\":9000000000000}],\
             \"person\":{\"person_id\":\"p-boss\"},\
             \"receipts\":[{\"id\":\"r-1\",\"revision\":3,\"checksum_sha256\":\"abc\",\
             \"original_name\":\"receipt.pdf\"}]}"
                .replace(' ', "")
        );
        // Approve/reject neighbours: pooled evidence embeds no
        // outcome and no override marker, so either decision on
        // this step records this exact string.
        assert!(!json.contains("\"outcome\""));
        assert!(!json.contains("\"override\""));
    }

    #[test]
    fn pooled_json_empty_edge_reads_nulls_and_empty_route() {
        let reads = Reads {
            assignments_json: "[]".into(),
            receipts_json: "[]".into(),
            person_json: None,
        };
        let step = Step {
            company_id: "company",
            branch_id: None,
            department_id: None,
            stage: None,
            authority: "department",
            required_role: None,
            route_snapshot_json: None,
            eligible_ids: &[],
        };
        assert_eq!(
            pooled_json(&actor(), &step, &reads),
            "{\"actorId\":\"boss-user\",\"companyId\":\"company\",\"branchId\":null,\
             \"departmentId\":null,\"stage\":null,\"authority\":\"department\",\
             \"requiredRole\":null,\"route\":{},\"eligiblePersonIds\":[],\
             \"activeAuthority\":{\"role\":\"finance_approver\",\"assignmentId\":\"a-boss\",\
             \"sessionId\":\"s1\",\"revision\":2},\"assignments\":[],\"person\":null,\"receipts\":[]}"
                .replace(' ', "")
        );
        // An empty-string snapshot also reads as the empty route.
        let step = Step {
            route_snapshot_json: Some(""),
            ..Step {
                company_id: "company",
                branch_id: None,
                department_id: None,
                stage: None,
                authority: "department",
                required_role: None,
                route_snapshot_json: None,
                eligible_ids: &[],
            }
        };
        assert!(pooled_json(&actor(), &step, &reads).contains("\"route\":{}"));
    }

    // -- DB-gated ---------------------------------------------------

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(&root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('a-boss','boss-user','finance_approver','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-foreign','boss-user','finance_approver','[]','other-co',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-expired','boss-user','finance_approver','[]','company',NULL,0,10,NULL,1,'holding',NULL,NULL,'manual',NULL);\
             INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,staging_key,status,created_by,expires_at,created_at,updated_at) VALUES \
             ('up-1','expense_claim','exp-1','receipt','receipt.pdf','application/pdf',12,'stage-1','ready','boss-user',9999999999999,0,0),\
             ('up-2','expense_claim','exp-1','receipt','note.pdf','application/pdf',9,'stage-2','ready','boss-user',9999999999999,0,0),\
             ('up-3','expense_claim','exp-1','receipt','gone.pdf','application/pdf',9,'stage-3','ready','boss-user',9999999999999,0,0),\
             ('up-4','expense_claim','exp-2','receipt','other.pdf','application/pdf',9,'stage-4','ready','boss-user',9999999999999,0,0),\
             ('up-5','expense_payment','exp-1','payment_slip','slip.pdf','application/pdf',9,'stage-5','ready','boss-user',9999999999999,0,0);\
             INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,detected_media_type,source_state,scanned_at,scanner_definition_at) VALUES \
             ('r-1','up-1','expense_claim','exp-1','receipt','obj-1',3,'receipt.pdf','application/pdf',12,'abc123','boss-user',0,'company','application/pdf','available',0,0),\
             ('r-2','up-2','expense_claim','exp-1','receipt','obj-2',1,'note.pdf','application/pdf',9,'def456','boss-user',0,'company','application/pdf','available',0,0),\
             ('r-revoked','up-3','expense_claim','exp-1','receipt','obj-3',1,'gone.pdf','application/pdf',9,'ghi789','boss-user',0,'company','application/pdf','available',0,0),\
             ('r-other','up-4','expense_claim','exp-2','receipt','obj-4',1,'other.pdf','application/pdf',9,'jkl012','boss-user',0,'company','application/pdf','available',0,0),\
             ('r-payment','up-5','expense_payment','exp-1','payment_slip','obj-5',1,'slip.pdf','application/pdf',9,'mno345','boss-user',0,'company','application/pdf','available',0,0);\
             UPDATE attachments SET revoked_at=5 WHERE id='r-revoked'",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn pooled_reads_assignments_receipts_and_absent_person() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let now = TimestampMillis::new(1_800_000_000_000);

            let reads = read_pooled(
                &mut transaction,
                "company",
                "a-boss",
                "exp-1",
                "boss-user",
                now,
            )
            .await
            .unwrap();
            assert_eq!(
                reads.assignments_json,
                "[{\"id\":\"a-boss\",\"role\":\"finance_approver\",\"scope_kind\":\"holding\",\
                 \"scope_node_id\":null,\"valid_from\":0,\"valid_until\":9000000000000}]"
                    .replace(' ', "")
            );
            // Receipts: owner-scoped, unrevoked only, id order;
            // the payment slip and the other claim stay out.
            assert_eq!(
                reads.receipts_json,
                "[{\"id\":\"r-1\",\"revision\":3,\"checksum_sha256\":\"abc123\",\
                 \"original_name\":\"receipt.pdf\"},{\"id\":\"r-2\",\"revision\":1,\
                 \"checksum_sha256\":\"def456\",\"original_name\":\"note.pdf\"}]"
                    .replace(' ', "")
            );
            // No hr person seeded: the retained catch reads null.
            assert_eq!(reads.person_json, None);

            // Foreign-company / expired / missing assignments read
            // empty; an unknown record empties receipts only (the
            // assignments arm binds company + assignment, never
            // the record, retained).
            for (company, assignment, record) in [
                ("other-co", "a-boss", "exp-1"),
                ("company", "a-foreign", "exp-1"),
                ("company", "a-expired", "exp-1"),
            ] {
                let reads = read_pooled(
                    &mut transaction,
                    company,
                    assignment,
                    record,
                    "boss-user",
                    now,
                )
                .await
                .unwrap();
                assert_eq!(reads.assignments_json, "[]", "{company}/{assignment}");
            }
            let reads = read_pooled(
                &mut transaction,
                "company",
                "a-boss",
                "exp-missing",
                "boss-user",
                now,
            )
            .await
            .unwrap();
            assert_eq!(
                reads.assignments_json,
                "[{\"id\":\"a-boss\",\"role\":\"finance_approver\",\"scope_kind\":\"holding\",\
                 \"scope_node_id\":null,\"valid_from\":0,\"valid_until\":9000000000000}]"
                    .replace(' ', "")
            );
            assert_eq!(reads.receipts_json, "[]");
            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
