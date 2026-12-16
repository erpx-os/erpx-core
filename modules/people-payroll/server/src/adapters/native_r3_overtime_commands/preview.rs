//! Pg binding of [`OvertimePreviewPort`]: the retained
//! `previewOvertime` (route `preview` arm + `application/overtime.ts`
//! preview/setup) over [`PgOvertimeFlowFacts::overtime_preview`],
//! which already owns the setup blockers
//! (`overtime_setup_blockers`: eligibility, then route reason), the
//! timezone-existence time conversion, minutes, engagement-date /
//! future / retrospective / overlap / roster blockers and reviewer
//! labels, in retained order.
//!
//! Owner-local order mirrors the retired route exactly: schema
//! mapping first, then the string body `id` resolves through the
//! retained visible row read (`SQL_OVERTIME_ROW`, the `getOvertime`
//! read — absent or invisible is the retained `404 NOT_FOUND`
//! "Overtime request not found."), then retained `activeStaff`
//! (exactly one current engagement, else `STAFF_LINK_REQUIRED` —
//! the `pc_staff_active_person` predicate narrowed to the preview
//! columns), then the flow-facts preview on one connection. The
//! resolve reads only the row id: `getOvertime`'s approval/handoff
//! projections do not affect the preview outcome or the 404.
//!
//! The retained purchased-read gate (`withWorkforcePurchasedRead`)
//! is not bound here: the commands header actor carries no
//! branch/department/role projection to evaluate it with. That is a
//! composition wiring decision for the lead (f42 piece A note).

use super::application::{OvertimeFuture, OvertimePreviewPort};
use super::domain::{OvertimeActor, invalid, overtime_not_found, unavailable};
use crate::adapters::native_r3_overtime_requests::SQL_OVERTIME_ROW;
use crate::adapters::overtime_flow_facts::{
    OvertimeFlowFactsActor, OvertimePreviewInput, OvertimePreviewStaffFacts, PgOvertimeFlowFacts,
    overtime_preview_snapshot_json,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use serde_json::Value;
use sqlx::Row;
use std::time::{SystemTime, UNIX_EPOCH};

/// Retained `activeStaff` (`pc_staff_active_person`) narrowed to the
/// preview columns (binds: company, now, now, user). The create port
/// reuses the same predicate and additionally reads the person and
/// engagement scope columns the draft insert binds.
pub(crate) const SQL_ACTIVE_STAFF: &str = "SELECT p.id person_id,e.id engagement_id,e.branch_id,e.department_id,e.worker_type,e.start_date::text start_date,e.end_date::text end_date FROM hr_people p JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id WHERE p.company_id=$1 AND p.status='active' AND p.merged_into_id IS NULL AND p.user_id IS NOT NULL AND e.status='active' AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')) AND EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=p.user_id AND a.company_id=p.company_id AND a.revoked_at IS NULL AND iam_assignment_active(a.id,$2) AND iam_principal_active(a.user_id,a.company_id,$2) AND a.valid_from<=$2 AND a.valid_until>$3) AND iam_same_person(p.user_id,$4,p.company_id)";

pub(crate) fn now() -> Result<TimestampMillis, BusinessError> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| TimestampMillis::new(d.as_millis() as i64))
        .map_err(|_| unavailable())
}

fn map_err(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

pub(crate) fn staff_link(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, "STAFF_LINK_REQUIRED", message)
}

/// Retained `overtimeDetailsSchema` mapping (the transport already
/// bounded the body; this binds defaults and trims exactly as zod:
/// `breakMinutes` 0, `lateExplanation` "" trimmed, `reason` trimmed,
/// `rosterShiftId` null default — an empty string reads absent, as
/// the retained falsy roster check).
pub(crate) fn preview_input(body: &Value) -> Result<OvertimePreviewInput, BusinessError> {
    let bad = || invalid("VALIDATION_FAILED", "Invalid overtime details.");
    let text = |key: &str| body.get(key).and_then(Value::as_str).map(str::to_owned);
    let break_minutes = match body.get("breakMinutes") {
        None => 0,
        Some(value) => value.as_i64().ok_or_else(bad)?,
    };
    let late_explanation = match body.get("lateExplanation") {
        None => String::new(),
        Some(Value::String(value)) => value.trim().to_owned(),
        Some(_) => return Err(bad()),
    };
    let roster_shift_id = match body.get("rosterShiftId") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if !value.is_empty() => Some(value.clone()),
        Some(Value::String(_)) => None,
        Some(_) => return Err(bad()),
    };
    Ok(OvertimePreviewInput {
        mode: text("mode").ok_or_else(bad)?,
        start_local: text("startLocal").ok_or_else(bad)?,
        end_local: text("endLocal").ok_or_else(bad)?,
        timezone: text("timezone").ok_or_else(bad)?,
        break_minutes,
        reason: text("reason").ok_or_else(bad)?.trim().to_owned(),
        late_explanation,
        roster_shift_id,
    })
}

/// Owner Pg preview port: composition binds it per Holding pool in
/// place of the fail-closed placeholder (lead wiring, f42 piece E).
pub struct PgOvertimePreview {
    pool: DatabasePool,
}

impl PgOvertimePreview {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl OvertimePreviewPort for PgOvertimePreview {
    fn preview<'a>(
        &'a self,
        actor: &'a OvertimeActor,
        details: &'a Value,
        actual: bool,
        exclude_id: Option<&'a str>,
    ) -> OvertimeFuture<'a, Value> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let actor = actor.clone();
        let details = details.clone();
        let exclude_id = exclude_id.map(str::to_owned);
        Box::pin(async move {
            let input = preview_input(&details)?;
            let now = now()?;
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let input = input.clone();
                let exclude_id = exclude_id.clone();
                Box::pin(async move {
                    let biz = PgTransactionError::<BusinessError>::Business;
                    // Exclude-id resolution through the visible read,
                    // before any staff/preview read (route arg order).
                    if let Some(id) = &exclude_id {
                        let visible: Option<String> =
                            sqlx::query_scalar(SQL_OVERTIME_ROW)
                                .bind(id.as_str())
                                .bind(actor.company_id.as_str())
                                .bind(actor.user_id.as_str())
                                .bind(actor.user_id.as_str())
                                .bind(actor.assignment_id.as_str())
                                .fetch_optional(&mut *connection)
                                .await
                                .map_err(|_| biz(unavailable()))?;
                        if visible.is_none() {
                            return Err(biz(overtime_not_found()));
                        }
                    }
                    let staff_rows = sqlx::query(SQL_ACTIVE_STAFF)
                        .bind(actor.company_id.as_str())
                        .bind(now.get())
                        .bind(now.get())
                        .bind(actor.user_id.as_str())
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    let staff = match staff_rows.as_slice() {
                        [] => {
                            return Err(biz(staff_link(
                                "An active employee or contractor engagement and account are required in this company.",
                            )))
                        }
                        [one] => OvertimePreviewStaffFacts {
                            engagement_id: one
                                .try_get("engagement_id")
                                .map_err(|_| biz(unavailable()))?,
                            worker_type: one
                                .try_get("worker_type")
                                .map_err(|_| biz(unavailable()))?,
                            start_date: one
                                .try_get("start_date")
                                .map_err(|_| biz(unavailable()))?,
                            end_date: one
                                .try_get::<Option<String>, _>("end_date")
                                .map_err(|_| biz(unavailable()))?,
                        },
                        _ => {
                            return Err(biz(staff_link(
                                "Multiple active engagements need correction before this action.",
                            )))
                        }
                    };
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
                    let outcome = PgOvertimeFlowFacts
                        .overtime_preview(
                            &mut *connection,
                            &flow_actor,
                            &staff,
                            &input,
                            actual,
                            exclude_id.as_deref(),
                            now,
                        )
                        .await?;
                    // Retained preview result shape (`{...input,
                    // startsAt, endsAt, minutes, hours, blockers,
                    // canSubmit, reviewers}`) via the landed
                    // snapshot assembly.
                    let snapshot = overtime_preview_snapshot_json(&input, &outcome);
                    serde_json::from_str(&snapshot).map_err(|_| biz(unavailable()))
                })
            })
            .await
            .map_err(map_err)
        })
    }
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
    use serde_json::json;

    fn actor() -> OvertimeActor {
        OvertimeActor {
            company_id: "company".into(),
            user_id: "requester-user".into(),
            assignment_id: "a-req".into(),
            permissions: Vec::new(),
        }
    }

    fn details() -> Value {
        json!({
            "mode": "advance",
            "startLocal": "2999-02-01T09:00",
            "endLocal": "2999-02-01T11:00",
            "timezone": "UTC",
            "breakMinutes": 30,
            "reason": " Release work ",
            "lateExplanation": " ",
            "rosterShiftId": null
        })
    }

    #[test]
    fn input_mapping_applies_schema_defaults_and_trims() {
        let mut body = details();
        body.as_object_mut().unwrap().remove("breakMinutes");
        body.as_object_mut().unwrap().remove("lateExplanation");
        let input = preview_input(&body).unwrap();
        assert_eq!(input.break_minutes, 0);
        assert_eq!(input.late_explanation, "");
        assert_eq!(input.reason, "Release work");
        assert_eq!(input.roster_shift_id, None);

        // Empty roster id reads absent (retained falsy check); a
        // mistyped optional fails closed.
        let mut body = details();
        body["rosterShiftId"] = json!("");
        assert_eq!(preview_input(&body).unwrap().roster_shift_id, None);
        let mut body = details();
        body["breakMinutes"] = json!(1.5);
        assert!(preview_input(&body).is_err());
        let mut body = details();
        body["lateExplanation"] = json!(7);
        assert!(preview_input(&body).is_err());
    }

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
            "INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,branch_id) VALUES \
             ('company','company','main-company','Company','company',NULL),\
             ('branch-1','branch','main','Main branch','company','branch-1'),\
             ('dept-a','department','dept-a','Department A','company','branch-1');\
             INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('*','plain-role','Plain',true,1,'active'),\
             ('*','hr-role','HR',true,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('*','plain-role',1,'[]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0),\
             ('*','hr-role',1,'[\"workflow.hr_admin\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('p-head','head-user','company','Head User','TH','active',1,'fixture',0,0),\
             ('p-hr','hr-user','company','HR User','TH','active',1,'fixture',0,0),\
             ('p-req','requester-user','company','Requester User','TH','active',1,'fixture',0,0);\
             INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,end_date,manager_person_id,level_id,job_title,currency,version,created_by,created_at,updated_at) VALUES \
             ('e-head','p-head','company','branch-1','dept-a','employee','salaried','active','2000-01-01','2999-12-31',NULL,NULL,'Staff','THB',1,'fixture',0,0),\
             ('e-hr','p-hr','company','branch-1','dept-a','employee','salaried','active','2000-01-01','2999-12-31','p-head',NULL,'Staff','THB',1,'fixture',0,0),\
             ('e-req','p-req','company','branch-1','dept-a','employee','salaried','active','2000-01-01','2999-12-31','p-head',NULL,'Staff','THB',1,'fixture',0,0);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('a-head','head-user','plain-role','[]','company','branch-1',0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-hr','hr-user','hr-role','[]','company','branch-1',0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-req','requester-user','plain-role','[]','company','branch-1',0,9000000000000,NULL,1,'branch','branch-1',NULL,'manual',NULL);\
             INSERT INTO authority_seats(company_id,kind,scope_id,person_id,effective_at) VALUES \
             ('company','head','dept-a','p-head',0),\
             ('company','hr','company','p-hr',0),\
             ('company','ceo','company','p-head',0) ON CONFLICT (company_id,kind,scope_id) DO UPDATE SET person_id=EXCLUDED.person_id,effective_at=EXCLUDED.effective_at;\
             INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version) VALUES \
             ('company','head-user','local:head-user','p-head','active','local',1),\
             ('company','hr-user','local:hr-user','p-hr','active','local',1),\
             ('company','requester-user','local:requester-user','p-req','active','local',1);\
             INSERT INTO overtime_requests(id,company_id,engagement_id,person_id,branch_id,department_id,created_by,mode,state,timezone,start_local,end_local,starts_at,ends_at,break_minutes,minutes,reason,version,created_at,updated_at) VALUES \
             ('ot-draft','company','e-req','p-req','branch-1','dept-a','requester-user','advance','draft','UTC','2999-02-01T09:00','2999-02-01T11:00',32474854800000,32474862000000,30,90,'Release work',1,1,1)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn preview_clean_blockers_and_exclude_404() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let port = PgOvertimePreview::new(pool.clone());
            let who = actor();
            let body = details();

            // Clean advance preview: retained result shape.
            let value = port.preview(&who, &body, false, None).await.unwrap();
            assert_eq!(value["mode"], "advance");
            assert_eq!(value["reason"], "Release work");
            assert_eq!(value["minutes"], 90);
            assert_eq!(value["hours"], 1.5);
            assert_eq!(value["canSubmit"], true);
            assert_eq!(value["blockers"], json!([]));
            assert_eq!(value["reviewers"][0]["stage"], "Reporting manager");
            assert_eq!(value["reviewers"][0]["name"], "Head User");
            assert_eq!(value["reviewers"][1]["stage"], "Independent HR approval");
            assert_eq!(value["reviewers"][1]["name"], "HR User");

            // Exclude-id resolution precedes staff reads: an absent
            // id is the retained 404 even for an unknown user.
            let ghost = OvertimeActor {
                user_id: "ghost-user".into(),
                ..actor()
            };
            let error = port
                .preview(&ghost, &body, false, Some("ot-absent"))
                .await
                .unwrap_err();
            assert_eq!(error.kind, FailureKind::NotFound);
            assert_eq!(error.code, "NOT_FOUND");
            assert_eq!(error.message, "Overtime request not found.");
            // A foreign-company actor cannot see the row either.
            let foreign = OvertimeActor {
                company_id: "other-co".into(),
                ..actor()
            };
            let error = port
                .preview(&foreign, &body, false, Some("ot-draft"))
                .await
                .unwrap_err();
            assert_eq!(error.code, "NOT_FOUND");
            // Unknown actor without an exclude id hits activeStaff.
            let error = port.preview(&ghost, &body, false, None).await.unwrap_err();
            assert_eq!(error.kind, FailureKind::Conflict);
            assert_eq!(error.code, "STAFF_LINK_REQUIRED");

            // Blockers in retained order: setup eligibility first,
            // then overlap; canSubmit false.
            sqlx::raw_sql(
                "INSERT INTO overtime_eligibility(company_id,engagement_id,eligible,reason,updated_by,updated_at,version) VALUES ('company','e-req',false,'x','system',0,1); \
                 INSERT INTO overtime_requests(id,company_id,engagement_id,person_id,branch_id,department_id,created_by,mode,state,timezone,start_local,end_local,starts_at,ends_at,break_minutes,minutes,reason,version,created_at,updated_at) VALUES \
                 ('ot-overlap','company','e-req','p-req','branch-1','dept-a','requester-user','advance','pending_verification','UTC','2999-02-01T10:00','2999-02-01T12:00',32474858400000,32474865600000,0,120,'Release work',1,1,1)",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let value = port.preview(&who, &body, false, None).await.unwrap();
            assert_eq!(
                value["blockers"],
                json!([
                    "Ask HR to configure explicit overtime eligibility for your engagement in People settings.",
                    "Another overtime request overlaps this interval."
                ])
            );
            assert_eq!(value["canSubmit"], false);

            // Excluding the visible overlapping row clears only the
            // overlap blocker.
            let value = port
                .preview(&who, &body, false, Some("ot-overlap"))
                .await
                .unwrap();
            assert_eq!(
                value["blockers"],
                json!([
                    "Ask HR to configure explicit overtime eligibility for your engagement in People settings."
                ])
            );
        })
        .await;
    }
}
