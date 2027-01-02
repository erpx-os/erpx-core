use super::night_worker::NightAuditAuthorityPort;
use erpx_identity_access_server::public::queued_iam_authority::{
    CapturedIamAuthority, QueuedIamAuthority, require_queued_iam_authority,
};
use erpx_pms_server::public::night_audit::{
    PmsNightAuditActor, PmsNightAuditJob, PmsNightAuditOperation,
};
use erpx_pms_server::public::room_board::PmsBoardActor;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, PgWorkFuture, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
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

fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PMS_NIGHT_AUTHORITY_INVALID",
        "The day-close authority is no longer valid.",
    )
}

fn permission_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

fn module_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "MODULE_FORBIDDEN",
        "Hotels are unavailable to the selected role.",
    )
}

fn biz(error: BusinessError) -> PgTransactionError<BusinessError> {
    PgTransactionError::Business(error)
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn unavailable_pg(
    error: PgTransactionError<BusinessError>,
) -> PgTransactionError<BusinessError> {
    biz(business(error))
}

fn map_queued_error(error: BusinessError) -> BusinessError {
    match error.code {
        "PERMISSION_REQUIRED" | "QUEUED_AUTHORITY_CHANGED" => permission_required(),
        _ if error.kind == FailureKind::Unavailable => unavailable(),
        _ => invalid(),
    }
}

fn map_queued_pg(
    error: PgTransactionError<BusinessError>,
) -> PgTransactionError<BusinessError> {
    match error {
        PgTransactionError::Business(error) => biz(map_queued_error(error)),
        PgTransactionError::Persistence(persistence) => {
            PgTransactionError::Persistence(persistence)
        }
    }
}

fn scopes_admit(scopes: &[String], scope_kind: &str) -> bool {
    !scopes.is_empty()
        && scopes
            .iter()
            .all(|scope| matches!(scope.as_str(), "holding" | "branch" | "department" | "platform"))
        && scopes.iter().any(|scope| scope == scope_kind)
}

fn actor_expiry(
    selection_expires: i64,
    valid_until: i64,
    fresh_until: Option<i64>,
    emergency_until: Option<i64>,
) -> i64 {
    let mut expires_at = selection_expires.min(valid_until);
    if let Some(fresh_until) = fresh_until {
        expires_at = expires_at.min(fresh_until);
    }
    if let Some(emergency_until) = emergency_until {
        expires_at = expires_at.min(emergency_until);
    }
    expires_at
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Evidence {
    company_id: String,
    branch_id: Option<String>,
    user_id: String,
    assignment_id: String,
    role: String,
    revision: i64,
    assignment_version: i64,
}

fn bounded(value: &Value, key: &str) -> Option<String> {
    let text = value.get(key).and_then(Value::as_str)?;
    if text.is_empty() || text.chars().count() > 200 || text.chars().any(char::is_control) {
        return None;
    }
    Some(text.to_owned())
}

fn parse_evidence(
    job: &PmsNightAuditJob,
    company_id: &CompanyId,
) -> Result<Evidence, BusinessError> {
    let value: Value = serde_json::from_str(&job.authority_json).map_err(|_| invalid())?;
    let company = bounded(&value, "companyId").ok_or_else(invalid)?;
    if company != company_id.as_str() {
        return Err(invalid());
    }
    if value
        .get("departmentId")
        .is_some_and(|department| !department.is_null())
    {
        return Err(invalid());
    }
    let branch_id = match value.get("branchId") {
        None | Some(Value::Null) => None,
        Some(Value::String(text))
            if !text.is_empty()
                && text.chars().count() <= 200
                && !text.chars().any(char::is_control) =>
        {
            Some(text.clone())
        }
        _ => return Err(invalid()),
    };
    let revision = value
        .get("revision")
        .and_then(Value::as_i64)
        .filter(|revision| *revision >= 0)
        .ok_or_else(invalid)?;
    let assignment_version = value
        .get("assignmentVersion")
        .and_then(Value::as_i64)
        .filter(|version| *version >= 1)
        .ok_or_else(invalid)?;
    Ok(Evidence {
        company_id: company,
        branch_id,
        user_id: bounded(&value, "userId").ok_or_else(invalid)?,
        assignment_id: bounded(&value, "assignmentId").ok_or_else(invalid)?,
        role: bounded(&value, "role").ok_or_else(invalid)?,
        revision,
        assignment_version,
    })
}

async fn resolve_in_tx(
    connection: &mut PgConnection,
    evidence: &Evidence,
    now: i64,
) -> Result<PmsNightAuditActor, PgTransactionError<BusinessError>> {
    let assignment = sqlx::query(
        "SELECT user_id,company_id,role,modules_json,scope_kind,scope_node_id,\
         version,valid_from,valid_until,revoked_at FROM assignments WHERE id=$1",
    )
    .bind(&evidence.assignment_id)
    .fetch_optional(&mut *connection)
    .await?
    .ok_or_else(|| biz(invalid()))?;
    let current_user_id: String = assignment.try_get("user_id")?;
    let current_company_id: String = assignment.try_get("company_id")?;
    let current_role: String = assignment.try_get("role")?;
    let modules_raw: String = assignment.try_get("modules_json")?;
    let modules: Vec<String> =
        serde_json::from_str(&modules_raw).map_err(|_| biz(invalid()))?;
    let scope_kind: String = assignment.try_get("scope_kind")?;
    let scope_node_id: Option<String> = assignment.try_get("scope_node_id")?;
    let version: i64 = assignment.try_get("version")?;
    let valid_from: i64 = assignment.try_get("valid_from")?;
    let valid_until: i64 = assignment.try_get("valid_until")?;
    let revoked_at: Option<i64> = assignment.try_get("revoked_at")?;
    if current_user_id != evidence.user_id
        || current_company_id != evidence.company_id
        || current_role != evidence.role
        || version != evidence.assignment_version
        || version < 1
        || revoked_at.is_some()
        || valid_from > now
        || valid_until <= now
    {
        return Err(biz(invalid()));
    }
    if !matches!(scope_kind.as_str(), "holding" | "branch" | "department") {
        return Err(biz(invalid()));
    }
    if !modules.iter().any(|module| module == "pms") {
        return Err(biz(module_forbidden()));
    }
    let branch_id = match &evidence.branch_id {
        None => {
            if scope_kind != "holding" {
                return Err(biz(invalid()));
            }
            None
        }
        Some(branch) => {
            if scope_kind == "department" {
                return Err(biz(invalid()));
            }
            if scope_kind == "branch" && scope_node_id.as_deref() != Some(branch.as_str()) {
                return Err(biz(invalid()));
            }
            let branch_ok: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM organization_nodes WHERE id=$1 \
                 AND company_id=$2 AND parent_id=$2 AND kind='branch' \
                 AND status='active' AND (branch_id IS NULL OR branch_id=id))",
            )
            .bind(branch)
            .bind(&evidence.company_id)
            .fetch_one(&mut *connection)
            .await?;
            if !branch_ok {
                return Err(biz(invalid()));
            }
            Some(branch.clone())
        }
    };
    let selection = sqlx::query(
        "SELECT s.session_id,s.expires_at FROM active_work_contexts s \
         WHERE s.company_id=$1 AND s.user_id=$2 AND s.assignment_id=$3 \
         AND s.assignment_version=$4 AND s.revision=$5 AND s.expires_at>$6 \
         AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions r \
         WHERE r.company_id=s.company_id AND r.user_id=s.user_id \
         AND r.session_id=s.session_id) \
         ORDER BY s.expires_at DESC LIMIT 1",
    )
    .bind(&evidence.company_id)
    .bind(&evidence.user_id)
    .bind(&evidence.assignment_id)
    .bind(evidence.assignment_version)
    .bind(evidence.revision)
    .bind(now)
    .fetch_optional(&mut *connection)
    .await?
    .ok_or_else(|| biz(invalid()))?;
    let session_id: String = selection.try_get("session_id")?;
    let selection_expires: i64 = selection.try_get("expires_at")?;
    let flags = sqlx::query(
        "SELECT iam_principal_active($1,$2,$3) AS principal_active,\
         iam_assignment_active($4,$3) AS assignment_active",
    )
    .bind(&evidence.user_id)
    .bind(&evidence.company_id)
    .bind(now)
    .bind(&evidence.assignment_id)
    .fetch_one(&mut *connection)
    .await?;
    let principal_active: bool = flags.try_get("principal_active")?;
    let assignment_active: bool = flags.try_get("assignment_active")?;
    if !principal_active || !assignment_active {
        return Err(biz(invalid()));
    }
    let roles = sqlx::query(
        "SELECT v.scopes_json FROM iam_roles r \
         JOIN iam_role_revisions v ON v.company_id=r.company_id \
         AND v.role_id=r.id AND v.revision=r.published_revision \
         WHERE r.company_id IN ('*',$1) AND r.id=$2 AND r.status='active'",
    )
    .bind(&evidence.company_id)
    .bind(&current_role)
    .fetch_all(&mut *connection)
    .await?;
    if roles.len() != 1 {
        return Err(biz(invalid()));
    }
    let scopes_value: Value = roles[0].try_get("scopes_json")?;
    let scopes: Vec<String> =
        serde_json::from_value(scopes_value).map_err(|_| biz(invalid()))?;
    if !scopes_admit(&scopes, &scope_kind) {
        return Err(biz(invalid()));
    }
    let read_current = require_queued_iam_authority(
        connection,
        &QueuedIamAuthority {
            company_id: &evidence.company_id,
            user_id: &evidence.user_id,
            role: &evidence.role,
            session_id: Some(&session_id),
            captured: CapturedIamAuthority::default(),
            permission: Some("pms.read"),
            scope: Some(&scope_kind),
        },
        now,
    )
    .await
    .map_err(map_queued_pg)?;
    let current = require_queued_iam_authority(
        connection,
        &QueuedIamAuthority {
            company_id: &evidence.company_id,
            user_id: &evidence.user_id,
            role: &evidence.role,
            session_id: Some(&session_id),
            captured: CapturedIamAuthority::default(),
            permission: Some("pms.audit"),
            scope: Some(&scope_kind),
        },
        now,
    )
    .await
    .map_err(map_queued_pg)?;
    if read_current.role_revision < 1 || current.role_revision < 1 {
        return Err(biz(invalid()));
    }
    let permissions = current.permissions.clone();
    if !permissions.iter().any(|permission| permission == "pms.read")
        || !permissions.iter().any(|permission| permission == "pms.audit")
    {
        return Err(biz(permission_required()));
    }
    let expires_at = actor_expiry(
        selection_expires,
        valid_until,
        current.fresh_until,
        current.emergency_until,
    );
    if expires_at <= now {
        return Err(biz(invalid()));
    }
    let actor = PmsNightAuditActor {
        board: PmsBoardActor {
            user_id: evidence.user_id.clone(),
            company_id: evidence.company_id.clone(),
            branch_id,
            department_id: None,
            permissions,
            modules,
            expires_at,
        },
        assignment_id: evidence.assignment_id.clone(),
        role: evidence.role.clone(),
        revision: evidence.revision,
        assignment_version: evidence.assignment_version,
    };
    actor.require_command(PmsNightAuditOperation::Step, true, now).map_err(biz)?;
    Ok(actor)
}

pub struct InstalledNightAuditAuthority {
    pool: DatabasePool,
    company_id: CompanyId,
}

impl InstalledNightAuditAuthority {
    pub fn new(pool: DatabasePool, company_id: CompanyId) -> Self {
        Self { pool, company_id }
    }

    pub fn company_id(&self) -> &CompanyId {
        &self.company_id
    }

    async fn resolve(
        &self,
        job: &PmsNightAuditJob,
        now: i64,
    ) -> Result<PmsNightAuditActor, BusinessError> {
        let evidence = parse_evidence(job, &self.company_id)?;
        let unit = PgUnitOfWork::new(self.pool.clone());
        unit.run(TransactionOptions::default(), move |connection| {
            let evidence = evidence.clone();
            Box::pin(async move { resolve_in_tx(connection, &evidence, now).await })
        })
        .await
        .map_err(business)
    }
}

impl NightAuditAuthorityPort for InstalledNightAuditAuthority {
    fn actor_for<'a>(
        &'a self,
        job: &'a PmsNightAuditJob,
        now: i64,
    ) -> Pin<Box<dyn Future<Output = Result<PmsNightAuditActor, BusinessError>> + Send + 'a>> {
        Box::pin(async move { self.resolve(job, now).await })
    }

    fn actor_in_tx<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        job: &'a PmsNightAuditJob,
        now: i64,
    ) -> PgWorkFuture<'a, PmsNightAuditActor, BusinessError> {
        Box::pin(async move {
            let evidence = parse_evidence(job, &self.company_id).map_err(biz)?;
            resolve_in_tx(connection, &evidence, now)
                .await
                .map_err(unavailable_pg)
        })
    }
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

    fn company() -> CompanyId {
        CompanyId::new("company-1").unwrap()
    }

    fn evidence() -> Value {
        serde_json::json!({
            "companyId": "company-1",
            "branchId": "branch-1",
            "departmentId": Value::Null,
            "userId": "night-auditor",
            "assignmentId": "assignment-1",
            "role": "pms_night_auditor",
            "revision": 1,
            "assignmentVersion": 1,
        })
    }

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn matching_evidence_parses() {
        let parsed = parse_evidence(&job(evidence().to_string()), &company()).unwrap();
        assert_eq!(parsed.company_id, "company-1");
        assert_eq!(parsed.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(parsed.user_id, "night-auditor");
        assert_eq!(parsed.assignment_id, "assignment-1");
        assert_eq!(parsed.role, "pms_night_auditor");
        assert_eq!(parsed.revision, 1);
        assert_eq!(parsed.assignment_version, 1);
    }

    #[test]
    fn company_level_evidence_parses_without_branch() {
        let mut value = evidence();
        value["branchId"] = Value::Null;
        let parsed = parse_evidence(&job(value.to_string()), &company()).unwrap();
        assert_eq!(parsed.branch_id, None);
    }

    #[test]
    fn foreign_company_evidence_is_invalid() {
        let mut value = evidence();
        value["companyId"] = serde_json::json!("company-2");
        let error = parse_evidence(&job(value.to_string()), &company()).unwrap_err();
        assert_eq!(error.code, "PMS_NIGHT_AUTHORITY_INVALID");
    }

    #[test]
    fn department_scoped_evidence_is_invalid() {
        let mut value = evidence();
        value["departmentId"] = serde_json::json!("department-1");
        let error = parse_evidence(&job(value.to_string()), &company()).unwrap_err();
        assert_eq!(error.code, "PMS_NIGHT_AUTHORITY_INVALID");
    }

    #[test]
    fn stale_assignment_version_is_invalid() {
        let mut value = evidence();
        value["assignmentVersion"] = serde_json::json!(0);
        let error = parse_evidence(&job(value.to_string()), &company()).unwrap_err();
        assert_eq!(error.code, "PMS_NIGHT_AUTHORITY_INVALID");
    }

    #[test]
    fn malformed_evidence_is_invalid() {
        let error = parse_evidence(&job("not-json".into()), &company()).unwrap_err();
        assert_eq!(error.code, "PMS_NIGHT_AUTHORITY_INVALID");
    }

    #[test]
    fn scopes_admit_requires_known_values_and_assignment_scope() {
        assert!(scopes_admit(&strings(&["holding", "branch"]), "holding"));
        assert!(scopes_admit(&strings(&["branch"]), "branch"));
        assert!(scopes_admit(&strings(&["platform", "holding"]), "holding"));
        assert!(!scopes_admit(&strings(&["branch"]), "holding"));
        assert!(!scopes_admit(&strings(&[]), "holding"));
        assert!(!scopes_admit(&strings(&["holding", "tenant"]), "holding"));
        assert!(!scopes_admit(&strings(&["platform"]), "holding"));
    }

    #[test]
    fn actor_expiry_is_capped_by_every_proof_deadline() {
        assert_eq!(actor_expiry(1_000, 2_000, None, None), 1_000);
        assert_eq!(actor_expiry(2_000, 1_000, None, None), 1_000);
        assert_eq!(actor_expiry(2_000, 3_000, Some(1_500), None), 1_500);
        assert_eq!(actor_expiry(2_000, 3_000, None, Some(1_250)), 1_250);
        assert_eq!(actor_expiry(2_000, 3_000, Some(1_750), Some(1_250)), 1_250);
    }

    #[test]
    fn queued_permission_loss_maps_to_permission_required() {
        let changed = BusinessError::new(
            FailureKind::Forbidden,
            "QUEUED_AUTHORITY_CHANGED",
            "The original queued permission is unavailable.",
        );
        assert_eq!(map_queued_error(changed).code, "PERMISSION_REQUIRED");
        let required = BusinessError::new(
            FailureKind::Forbidden,
            "PERMISSION_REQUIRED",
            "Your selected role does not grant this permission.",
        );
        assert_eq!(map_queued_error(required).code, "PERMISSION_REQUIRED");
    }

    #[test]
    fn queued_load_denials_map_to_invalid_and_unavailable_stays_unavailable() {
        for code in [
            "ROLE_UNAVAILABLE",
            "IDENTITY_SUSPENDED",
            "DIRECTORY_ACCESS_UNAVAILABLE",
            "EMERGENCY_ACCESS_REQUIRED",
        ] {
            let denial = BusinessError::new(FailureKind::Forbidden, code, "denied");
            assert_eq!(map_queued_error(denial).code, "PMS_NIGHT_AUTHORITY_INVALID");
        }
        let unavailable_error = BusinessError::new(
            FailureKind::Unavailable,
            "IAM_AUTHORITY_UNAVAILABLE",
            "Unable to read current authority.",
        );
        assert_eq!(map_queued_error(unavailable_error).code, "PMS_UNAVAILABLE");
    }

    #[test]
    fn in_tx_persistence_maps_to_unavailable_business() {
        use erpx_platform_runtime_server::public::postgres::PersistenceError;
        let mapped = unavailable_pg(PgTransactionError::Persistence(PersistenceError::new(
            "POSTGRES_OPERATION_FAILED",
        )));
        match mapped {
            PgTransactionError::Business(error) => {
                assert_eq!(error.code, "PMS_UNAVAILABLE");
                assert_eq!(error.kind, FailureKind::Unavailable);
            }
            PgTransactionError::Persistence(_) => panic!("persistence must map to business"),
        }
        match unavailable_pg(PgTransactionError::Business(invalid())) {
            PgTransactionError::Business(error) => {
                assert_eq!(error.code, "PMS_NIGHT_AUTHORITY_INVALID");
            }
            PgTransactionError::Persistence(_) => panic!("business must stay business"),
        }
    }

    #[test]
    fn in_tx_resolution_reuses_the_given_connection_without_a_new_unit() {
        let source = include_str!("night_authority.rs");
        let start = source.find("fn actor_in_tx").unwrap();
        let end = source[start..].find("#[cfg(test)]").unwrap() + start;
        let segment = &source[start..end];
        assert!(segment.contains("resolve_in_tx(connection, &evidence, now)"));
        assert!(segment.contains("map_err(unavailable_pg)"));
        assert!(!segment.contains("PgUnitOfWork::new"));
    }
}
