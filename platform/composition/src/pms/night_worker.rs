use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, PgWorkFuture, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, FailureKind};
use erpx_pms_server::public::night_audit::{
    mark_night_audit_job_blocked_for_company, read_night_audit_jobs_for_company,
    run_night_audit_job_with_revalidation, PmsNightAuditActor, PmsNightAuditJob,
    PmsNightAuditSettlement, PmsNightRevalidator,
};
use serde_json::Value;
use sqlx::{PgConnection, Row};
use std::future::Future;
use std::pin::Pin;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_UNAVAILABLE",
        "The PMS workspace is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

pub trait NightAuditAuthorityPort: Send + Sync {
    fn actor_for<'a>(
        &'a self,
        job: &'a PmsNightAuditJob,
        now: i64,
    ) -> Pin<Box<dyn Future<Output = Result<PmsNightAuditActor, BusinessError>> + Send + 'a>>;

    fn actor_in_tx<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        job: &'a PmsNightAuditJob,
        now: i64,
    ) -> PgWorkFuture<'a, PmsNightAuditActor, BusinessError> {
        let _ = (connection, job, now);
        Box::pin(async move {
            Err::<PmsNightAuditActor, PgTransactionError<BusinessError>>(
                PgTransactionError::Business(unavailable()),
            )
        })
    }
}

fn invalid_authority() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PMS_NIGHT_AUTHORITY_INVALID",
        "The day-close authority is no longer valid.",
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AuthorityAction {
    Skip,
    Retry,
    Block,
}

fn authority_action(error: &BusinessError) -> AuthorityAction {
    match error.code {
        "PMS_NOT_FOUND" => AuthorityAction::Skip,
        "PMS_NIGHT_AUTHORITY_INVALID"
        | "PERMISSION_REQUIRED"
        | "MODULE_FORBIDDEN"
        | "PMS_BRANCH_REQUIRED"
        | "PMS_COMMAND_CONTEXT_INVALID"
        | "WORK_CONTEXT_CHANGED"
        | "PMS_WORKER_ONLY" => AuthorityAction::Block,
        _ => AuthorityAction::Retry,
    }
}

struct NightRevalidator<'a, A> {
    authority: &'a A,
    job: &'a PmsNightAuditJob,
    company_id: &'a str,
    branch: Option<&'a str>,
    now: i64,
}

impl<'a, A> PmsNightRevalidator for NightRevalidator<'a, A>
where
    A: NightAuditAuthorityPort,
{
    fn revalidate<'c>(
        &'c self,
        connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, PmsNightAuditActor, BusinessError> {
        Box::pin(async move {
            let actor = self
                .authority
                .actor_in_tx(connection, self.job, self.now)
                .await?;
            if !actor_admits(self.job, &actor, self.company_id, self.branch) {
                return Err(PgTransactionError::Business(invalid_authority()));
            }
            Ok(actor)
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NightDrainReport {
    pub read: usize,
    pub completed: usize,
    pub blocked: usize,
    pub retry: usize,
    pub skipped: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TenantEvidence {
    Eligible,
    Foreign,
    Invalid,
}

fn text_ok(value: &Value, key: &str) -> bool {
    value.get(key).and_then(Value::as_str).is_some_and(|text| {
        !text.is_empty() && text.chars().count() <= 200 && !text.chars().any(char::is_control)
    })
}

fn tenant_evidence(job: &PmsNightAuditJob, company_id: &str) -> TenantEvidence {
    let Ok(value) = serde_json::from_str::<Value>(&job.authority_json) else {
        return TenantEvidence::Invalid;
    };
    let Some(company) = value.get("companyId").and_then(Value::as_str) else {
        return TenantEvidence::Invalid;
    };
    if company != company_id {
        return TenantEvidence::Foreign;
    }
    if value
        .get("departmentId")
        .is_some_and(|department| !department.is_null())
    {
        return TenantEvidence::Invalid;
    }
    if value
        .get("branchId")
        .is_some_and(|branch| !branch.is_null())
        && !text_ok(&value, "branchId")
    {
        return TenantEvidence::Invalid;
    }
    let revision = value.get("revision").and_then(Value::as_i64);
    let version = value.get("assignmentVersion").and_then(Value::as_i64);
    if !text_ok(&value, "userId")
        || !text_ok(&value, "assignmentId")
        || !text_ok(&value, "role")
        || !revision.is_some_and(|revision| revision >= 0)
        || !version.is_some_and(|version| version >= 1)
    {
        return TenantEvidence::Invalid;
    }
    TenantEvidence::Eligible
}

fn scoped_evidence(
    job: &PmsNightAuditJob,
    property_company: Option<&str>,
    company_id: &str,
) -> TenantEvidence {
    if property_company != Some(company_id) {
        return TenantEvidence::Foreign;
    }
    tenant_evidence(job, company_id)
}

async fn property_scope(
    pool: &DatabasePool,
    property_id: &str,
) -> Result<Option<(String, String)>, BusinessError> {
    let mut connection = pool.raw().acquire().await.map_err(|_| unavailable())?;
    let row = sqlx::query("SELECT company_id,branch_id FROM pms_properties WHERE id=$1")
        .bind(property_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    match row {
        Some(row) => Ok(Some((
            row.try_get::<String, _>("company_id")
                .map_err(|_| unavailable())?,
            row.try_get::<String, _>("branch_id")
                .map_err(|_| unavailable())?,
        ))),
        None => Ok(None),
    }
}

fn scoped_branch(job: &PmsNightAuditJob, property_branch: Option<&str>) -> TenantEvidence {
    let Ok(value) = serde_json::from_str::<Value>(&job.authority_json) else {
        return TenantEvidence::Invalid;
    };
    match value.get("branchId") {
        None | Some(Value::Null) => TenantEvidence::Eligible,
        Some(Value::String(branch)) if property_branch == Some(branch.as_str()) => {
            TenantEvidence::Eligible
        }
        Some(Value::String(_)) => TenantEvidence::Foreign,
        Some(_) => TenantEvidence::Invalid,
    }
}

fn actor_admits(
    job: &PmsNightAuditJob,
    actor: &PmsNightAuditActor,
    company_id: &str,
    property_branch: Option<&str>,
) -> bool {
    let Ok(value) = serde_json::from_str::<Value>(&job.authority_json) else {
        return false;
    };
    if value.get("companyId").and_then(Value::as_str) != Some(company_id)
        || actor.board.company_id != company_id
        || actor.board.department_id.is_some()
        || value
            .get("departmentId")
            .is_some_and(|department| !department.is_null())
    {
        return false;
    }
    let branch_ok = match value.get("branchId") {
        None | Some(Value::Null) => actor.board.branch_id.is_none(),
        Some(Value::String(branch)) => {
            actor.board.branch_id.as_deref() == Some(branch.as_str())
                && property_branch == Some(branch.as_str())
        }
        Some(_) => return false,
    };
    branch_ok
        && actor
            .board
            .branch_id
            .as_deref()
            .is_none_or(|branch| property_branch == Some(branch))
        && value.get("userId").and_then(Value::as_str) == Some(actor.board.user_id.as_str())
        && value.get("assignmentId").and_then(Value::as_str)
            == Some(actor.assignment_id.as_str())
        && value.get("role").and_then(Value::as_str) == Some(actor.role.as_str())
        && value.get("revision").and_then(Value::as_i64) == Some(actor.revision)
        && value.get("assignmentVersion").and_then(Value::as_i64)
            == Some(actor.assignment_version)
}

async fn block(
    unit: &PgUnitOfWork,
    company_id: &str,
    job_id: &str,
    code: &str,
    now: i64,
) -> Result<(), BusinessError> {
    let company_id = company_id.to_owned();
    let job_id = job_id.to_owned();
    let code = code.to_owned();
    unit.run(TransactionOptions::default(), move |c| {
        let company_id = company_id.clone();
        let job_id = job_id.clone();
        let code = code.clone();
        Box::pin(async move {
            mark_night_audit_job_blocked_for_company(c, &company_id, &job_id, &code, now).await?;
            Ok(())
        })
    })
    .await
    .map_err(business)
}

pub async fn drain_night_audit_jobs<A>(
    pool: DatabasePool,
    company_id: &CompanyId,
    now: i64,
    authority: &A,
) -> Result<NightDrainReport, BusinessError>
where
    A: NightAuditAuthorityPort,
{
    let jobs = {
        let mut connection = pool.raw().acquire().await.map_err(|_| unavailable())?;
        read_night_audit_jobs_for_company(&mut *connection, company_id.as_str(), None, None)
            .await
            .map_err(business)?
    };
    let mut report = NightDrainReport {
        read: jobs.len(),
        ..NightDrainReport::default()
    };
    let unit = PgUnitOfWork::new(pool.clone());
    for job in &jobs {
        let owner = property_scope(&pool, &job.property_id).await?;
        let owner_company = owner.as_ref().map(|(company, _)| company.as_str());
        match scoped_evidence(job, owner_company, company_id.as_str()) {
            TenantEvidence::Foreign => {
                report.skipped += 1;
                continue;
            }
            TenantEvidence::Invalid => {
                block(
                    &unit,
                    company_id.as_str(),
                    &job.id,
                    "PMS_NIGHT_AUTHORITY_INVALID",
                    now,
                )
                .await?;
                report.blocked += 1;
                continue;
            }
            TenantEvidence::Eligible => {}
        }
        let owner_branch = owner.as_ref().map(|(_, branch)| branch.as_str());
        match scoped_branch(job, owner_branch) {
            TenantEvidence::Foreign => {
                report.skipped += 1;
                continue;
            }
            TenantEvidence::Invalid => {
                block(
                    &unit,
                    company_id.as_str(),
                    &job.id,
                    "PMS_NIGHT_AUTHORITY_INVALID",
                    now,
                )
                .await?;
                report.blocked += 1;
                continue;
            }
            TenantEvidence::Eligible => {}
        }
        let actor = match authority.actor_for(job, now).await {
            Ok(actor) => actor,
            Err(error) => match authority_action(&error) {
                AuthorityAction::Skip => {
                    report.skipped += 1;
                    continue;
                }
                AuthorityAction::Retry => {
                    report.retry += 1;
                    continue;
                }
                AuthorityAction::Block => {
                    block(&unit, company_id.as_str(), &job.id, error.code, now).await?;
                    report.blocked += 1;
                    continue;
                }
            },
        };
        if !actor_admits(job, &actor, company_id.as_str(), owner_branch) {
            report.skipped += 1;
            continue;
        }
        let key = CommandKey::new(format!("night-step-{}", uuid::Uuid::new_v4()))
            .map_err(|_| unavailable())?;
        let revalidator = NightRevalidator {
            authority,
            job,
            company_id: company_id.as_str(),
            branch: owner_branch,
            now,
        };
        match run_night_audit_job_with_revalidation(&unit, job, &actor, &revalidator, &key, now)
            .await
            .map_err(business)?
        {
            PmsNightAuditSettlement::Completed(_) => report.completed += 1,
            PmsNightAuditSettlement::Blocked { .. } => report.blocked += 1,
            PmsNightAuditSettlement::Retry => report.retry += 1,
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(authority_json: String) -> PmsNightAuditJob {
        PmsNightAuditJob {
            id: "night-1".into(),
            property_id: "property-1".into(),
            authority_json,
        }
    }

    fn evidence(company_id: &str) -> Value {
        serde_json::json!({
            "companyId": company_id,
            "branchId": "branch-1",
            "departmentId": serde_json::Value::Null,
            "userId": "night-auditor",
            "assignmentId": "assignment-1",
            "role": "pms_night_auditor",
            "revision": 1,
            "assignmentVersion": 1,
        })
    }

    #[test]
    fn matching_tenant_evidence_is_eligible() {
        let job = job(evidence("company-1").to_string());
        assert_eq!(tenant_evidence(&job, "company-1"), TenantEvidence::Eligible);
    }

    #[test]
    fn foreign_tenant_evidence_is_skipped() {
        let job = job(evidence("company-2").to_string());
        assert_eq!(tenant_evidence(&job, "company-1"), TenantEvidence::Foreign);
    }

    #[test]
    fn malformed_evidence_is_invalid() {
        let job = job("not-json".into());
        assert_eq!(tenant_evidence(&job, "company-1"), TenantEvidence::Invalid);
    }

    #[test]
    fn department_scoped_evidence_is_invalid() {
        let mut value = evidence("company-1");
        value["departmentId"] = serde_json::json!("department-1");
        let job = job(value.to_string());
        assert_eq!(tenant_evidence(&job, "company-1"), TenantEvidence::Invalid);
    }

    #[test]
    fn stale_assignment_version_is_invalid() {
        let mut value = evidence("company-1");
        value["assignmentVersion"] = serde_json::json!(0);
        let job = job(value.to_string());
        assert_eq!(tenant_evidence(&job, "company-1"), TenantEvidence::Invalid);
    }

    #[test]
    fn foreign_property_malformed_evidence_is_foreign_not_invalid() {
        let job = job("not-json".into());
        assert_eq!(
            scoped_evidence(&job, Some("company-2"), "company-1"),
            TenantEvidence::Foreign
        );
    }

    #[test]
    fn missing_property_malformed_evidence_is_foreign_not_invalid() {
        let job = job("not-json".into());
        assert_eq!(
            scoped_evidence(&job, None, "company-1"),
            TenantEvidence::Foreign
        );
    }

    #[test]
    fn foreign_property_own_evidence_is_foreign() {
        let job = job(evidence("company-1").to_string());
        assert_eq!(
            scoped_evidence(&job, Some("company-2"), "company-1"),
            TenantEvidence::Foreign
        );
    }

    #[test]
    fn own_property_malformed_evidence_is_invalid() {
        let job = job("not-json".into());
        assert_eq!(
            scoped_evidence(&job, Some("company-1"), "company-1"),
            TenantEvidence::Invalid
        );
    }

    #[test]
    fn own_property_foreign_evidence_is_foreign() {
        let job = job(evidence("company-2").to_string());
        assert_eq!(
            scoped_evidence(&job, Some("company-1"), "company-1"),
            TenantEvidence::Foreign
        );
    }

    #[test]
    fn own_property_matching_evidence_is_eligible() {
        let job = job(evidence("company-1").to_string());
        assert_eq!(
            scoped_evidence(&job, Some("company-1"), "company-1"),
            TenantEvidence::Eligible
        );
    }

    fn board_actor(branch: Option<&str>) -> PmsNightAuditActor {
        use erpx_pms_server::public::room_board::PmsBoardActor;
        PmsNightAuditActor {
            board: PmsBoardActor {
                user_id: "night-auditor".into(),
                company_id: "company-1".into(),
                branch_id: branch.map(|value| value.to_owned()),
                department_id: None,
                permissions: vec!["pms.read".into(), "pms.audit".into()],
                modules: vec!["pms".into()],
                expires_at: 9_999,
            },
            assignment_id: "assignment-1".into(),
            role: "pms_night_auditor".into(),
            revision: 1,
            assignment_version: 1,
        }
    }

    #[test]
    fn malformed_branch_evidence_is_invalid() {
        for branch in [
            serde_json::json!(42),
            serde_json::json!(""),
            serde_json::json!("branch\u{0001}"),
            serde_json::json!({}),
        ] {
            let mut value = evidence("company-1");
            value["branchId"] = branch;
            let job = job(value.to_string());
            assert_eq!(
                tenant_evidence(&job, "company-1"),
                TenantEvidence::Invalid,
                "{value}"
            );
        }
    }

    #[test]
    fn company_level_branch_evidence_is_eligible() {
        let mut null_branch = evidence("company-1");
        null_branch["branchId"] = Value::Null;
        assert_eq!(
            tenant_evidence(&job(null_branch.to_string()), "company-1"),
            TenantEvidence::Eligible
        );
        let mut absent_branch = evidence("company-1");
        let _ = absent_branch
            .as_object_mut()
            .unwrap()
            .remove("branchId");
        assert_eq!(
            tenant_evidence(&job(absent_branch.to_string()), "company-1"),
            TenantEvidence::Eligible
        );
    }

    #[test]
    fn matching_branch_evidence_is_eligible() {
        let job = job(evidence("company-1").to_string());
        assert_eq!(
            scoped_branch(&job, Some("branch-1")),
            TenantEvidence::Eligible
        );
    }

    #[test]
    fn wrong_branch_evidence_is_foreign() {
        let job = job(evidence("company-1").to_string());
        assert_eq!(
            scoped_branch(&job, Some("branch-2")),
            TenantEvidence::Foreign
        );
    }

    #[test]
    fn company_level_evidence_admits_any_property_branch() {
        let mut value = evidence("company-1");
        value["branchId"] = Value::Null;
        let job = job(value.to_string());
        assert_eq!(
            scoped_branch(&job, Some("branch-9")),
            TenantEvidence::Eligible
        );
        assert_eq!(scoped_branch(&job, None), TenantEvidence::Eligible);
    }

    #[test]
    fn branch_evidence_without_property_branch_is_foreign() {
        let job = job(evidence("company-1").to_string());
        assert_eq!(scoped_branch(&job, None), TenantEvidence::Foreign);
    }

    #[test]
    fn malformed_branch_scope_is_invalid() {
        let malformed = job("not-json".into());
        assert_eq!(
            scoped_branch(&malformed, Some("branch-1")),
            TenantEvidence::Invalid
        );
        let mut value = evidence("company-1");
        value["branchId"] = serde_json::json!(42);
        let bad_branch = job(value.to_string());
        assert_eq!(
            scoped_branch(&bad_branch, Some("branch-1")),
            TenantEvidence::Invalid
        );
    }

    #[test]
    fn matching_actor_admits_branch_job() {
        let job = job(evidence("company-1").to_string());
        assert!(actor_admits(
            &job,
            &board_actor(Some("branch-1")),
            "company-1",
            Some("branch-1")
        ));
    }

    #[test]
    fn wrong_branch_actor_is_denied() {
        let job = job(evidence("company-1").to_string());
        assert!(!actor_admits(
            &job,
            &board_actor(Some("branch-2")),
            "company-1",
            Some("branch-1")
        ));
        assert!(!actor_admits(
            &job,
            &board_actor(None),
            "company-1",
            Some("branch-1")
        ));
    }

    #[test]
    fn company_actor_admits_company_job_on_any_property_branch() {
        let mut value = evidence("company-1");
        value["branchId"] = Value::Null;
        let job = job(value.to_string());
        assert!(actor_admits(
            &job,
            &board_actor(None),
            "company-1",
            Some("branch-9")
        ));
        assert!(!actor_admits(
            &job,
            &board_actor(Some("branch-9")),
            "company-1",
            Some("branch-9")
        ));
    }

    #[test]
    fn mismatched_actor_identity_is_denied() {
        let job = job(evidence("company-1").to_string());
        let mut actor = board_actor(Some("branch-1"));
        actor.board.user_id = "other-user".into();
        assert!(!actor_admits(&job, &actor, "company-1", Some("branch-1")));
        let mut actor = board_actor(Some("branch-1"));
        actor.board.company_id = "company-2".into();
        assert!(!actor_admits(&job, &actor, "company-1", Some("branch-1")));
        let mut actor = board_actor(Some("branch-1"));
        actor.board.department_id = Some("department-1".into());
        assert!(!actor_admits(&job, &actor, "company-1", Some("branch-1")));
        let mut actor = board_actor(Some("branch-1"));
        actor.assignment_id = "assignment-2".into();
        assert!(!actor_admits(&job, &actor, "company-1", Some("branch-1")));
        let mut actor = board_actor(Some("branch-1"));
        actor.role = "pms_manager".into();
        assert!(!actor_admits(&job, &actor, "company-1", Some("branch-1")));
        let mut actor = board_actor(Some("branch-1"));
        actor.revision = 2;
        assert!(!actor_admits(&job, &actor, "company-1", Some("branch-1")));
        let mut actor = board_actor(Some("branch-1"));
        actor.assignment_version = 2;
        assert!(!actor_admits(&job, &actor, "company-1", Some("branch-1")));
        assert!(!actor_admits(
            &job,
            &board_actor(Some("branch-1")),
            "company-2",
            Some("branch-1")
        ));
    }

    #[test]
    fn malformed_evidence_denies_any_actor() {
        let job = job("not-json".into());
        assert!(!actor_admits(
            &job,
            &board_actor(Some("branch-1")),
            "company-1",
            Some("branch-1")
        ));
    }

    #[test]
    fn drain_denies_foreign_scope_without_blocking() {
        let missing = BusinessError::new(FailureKind::NotFound, "PMS_NOT_FOUND", "missing");
        assert_eq!(authority_action(&missing), AuthorityAction::Skip);
    }

    #[test]
    fn transient_authority_errors_retry_without_blocking() {
        for (kind, code) in [
            (FailureKind::Unavailable, "PMS_UNAVAILABLE"),
            (FailureKind::Unavailable, "IAM_AUTHORITY_UNAVAILABLE"),
            (FailureKind::Forbidden, "SOMETHING_ELSE"),
        ] {
            let error = BusinessError::new(kind, code, "transient");
            assert_eq!(authority_action(&error), AuthorityAction::Retry, "{code}");
        }
    }

    #[test]
    fn invalid_and_permission_authority_errors_block() {
        for code in [
            "PMS_NIGHT_AUTHORITY_INVALID",
            "PERMISSION_REQUIRED",
            "MODULE_FORBIDDEN",
            "PMS_BRANCH_REQUIRED",
            "PMS_COMMAND_CONTEXT_INVALID",
            "WORK_CONTEXT_CHANGED",
            "PMS_WORKER_ONLY",
        ] {
            let error = BusinessError::new(FailureKind::Forbidden, code, "denied");
            assert_eq!(authority_action(&error), AuthorityAction::Block, "{code}");
        }
    }

    #[test]
    fn drain_revalidates_inside_the_run_before_the_step() {
        let source = include_str!("night_worker.rs");
        let drain = source.find("pub async fn drain_night_audit_jobs").unwrap();
        let run = &source[drain..];
        let built = run.find("let revalidator = NightRevalidator").unwrap();
        let called = run
            .find("run_night_audit_job_with_revalidation(&unit")
            .unwrap();
        assert!(built < called);
        let retry = run.find("AuthorityAction::Retry =>").unwrap();
        let block = run.find("AuthorityAction::Block =>").unwrap();
        let retry_arm = &run[retry..block];
        assert!(retry_arm.contains("report.retry += 1"));
        assert!(!retry_arm.contains("block("));
        let revalidate = source.find("PmsNightRevalidator for NightRevalidator").unwrap();
        let body = &source[revalidate..];
        let resolved = body.find("actor_in_tx(connection, self.job, self.now)").unwrap();
        let admitted = body.find("actor_admits(self.job, &actor").unwrap();
        assert!(resolved < admitted);
    }
}
