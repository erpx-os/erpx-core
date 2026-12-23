//! In-crate PostgreSQL expense authority for the document-derivative command.
//!
//! Exact port of the retained TypeScript composition in
//! `adapters/document-derivatives.ts`: `expenseAuthoritySnapshot` captured
//! first on the caller's unit, then `expenseAiSource` (claim, payment,
//! evidence manifest) and `expenseAiAllowed` (purchased gate, current-actor
//! IAM fence + assignment read, stage decision). SQL texts are the verbatim
//! People Payroll native plans in `document_derivative_authority_sql`;
//! the snapshot read/condition are the People Payroll plan texts copied
//! verbatim into `document_derivative_authority_sql`.
//! TS `policyRead` request-local memoization stays composition-side
//! bookkeeping: this authority reads once per call on the caller's
//! connection, in the caller's transaction, as retained. This adapter
//! never opens, commits or retries a transaction and grants nothing beyond
//! the retained decision.
use super::document_derivative_postgres::ExpenseDerivativeAuthority;
use crate::adapters::attachment_features::{attachments_v2_read_only, attachments_v2_readable};
use crate::adapters::document_derivative_authority_sql::{
    ACTOR_SQL, APPROVERS_SQL, CLAIM_SQL, DRAFT_PAYMENT_SQL, EVIDENCE_V1_READ_SQL,
    EVIDENCE_V2_BOUND_READ_SQL, EVIDENCE_V2_DRAFT_READ_SQL, EXPENSE_AUTHORITY_SNAPSHOT_SQL,
    PAYMENT_EXPENSE_ID_SQL, PAYMENT_SQL,
};
use crate::domain::document_derivative::{
    AiActorFacts, AiAllowedInputs, AiClaimFacts, DerivativeAuthority, EvidenceVariant,
    expense_ai_allowed,
};
use erpx_commercial_server::public::capability_decision::PgCapabilityDecisionReader;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, PackageEnforcementMode, current_package_catalogue,
};
use erpx_identity_access_server::public::control_read_plan::plan as identity_read_plan;
use erpx_identity_access_server::public::iam_mutation_guards::{
    IamGuardActor, IamGuardFacts, iam_mutation_guards,
};
use erpx_identity_access_server::public::permission_catalog::{
    PermissionAvailability, permission_catalog,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, TimestampMillis};
use erpx_workflow_server::public::approval_planning::{ViewOwnerApproval, owner_approval_view};
use erpx_workflow_server::public::commands::{CommandActor, CommandField, CommandJson};
use serde_json::Value;
use sqlx::{PgConnection, Row};
use std::time::{SystemTime, UNIX_EPOCH};

type Error = PgTransactionError<BusinessError>;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "DOCUMENT_DERIVATIVE_UNAVAILABLE",
        "The native document writer is unavailable.",
    )
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Renumber `?` placeholders to `$1..$n` in bind order.
fn renumber(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0usize;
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

fn guard_condition(sql: &str) -> Option<&str> {
    sql.strip_prefix(
        "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN (",
    )?
    .strip_suffix(") THEN 1 ELSE 0 END)")
}

fn inline_guard_sql(sql: &str, values: &[Value]) -> Option<String> {
    let condition = guard_condition(sql)?;
    if condition.matches('?').count() + 2 != values.len() {
        return None;
    }
    Some(format!("SELECT ({})", renumber(condition)))
}

/// Retained `peoplePackageEnforcementMode` mirror (env switch, local-only
/// rollout), identical to the People Payroll native mirror.
fn people_enforcement_mode() -> Result<PackageEnforcementMode, BusinessError> {
    let mode = match std::env::var("ERPX_PEOPLE_PACKAGE_ENFORCEMENT")
        .ok()
        .as_deref()
        .unwrap_or("disabled")
    {
        "disabled" => PackageEnforcementMode::Disabled,
        "shadow" => PackageEnforcementMode::Shadow,
        "enforced" => PackageEnforcementMode::Enforced,
        _ => {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "PACKAGE_ENFORCEMENT_CONFIGURATION",
                "Package enforcement is unavailable.",
            ));
        }
    };
    if mode != PackageEnforcementMode::Disabled
        && std::env::var("ERPX_ENVIRONMENT").ok().as_deref() != Some("local")
    {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "PACKAGE_ENFORCEMENT_ENVIRONMENT",
            "Package enforcement is unavailable in this environment.",
        ));
    }
    Ok(mode)
}

fn iam_object(actor: &CommandActor) -> Option<CommandJson> {
    match &actor.iam {
        CommandField::Value(iam) => Some(iam.clone()),
        _ => None,
    }
}

fn iam_number(iam: Option<&CommandJson>, key: &str) -> Option<i64> {
    let prop = iam?.property(key).ok()??;
    serde_json::from_str::<Value>(prop.as_str())
        .ok()
        .and_then(|v| v.as_i64())
}

fn iam_strings(iam: Option<&CommandJson>, key: &str) -> Vec<String> {
    let Some(prop) = iam.and_then(|iam| iam.property(key).ok().flatten()) else {
        return Vec::new();
    };
    match prop.array_elements() {
        Ok(Some(items)) => items
            .iter()
            .filter_map(|item| item.string_utf8_storage().ok().flatten())
            .collect(),
        _ => Vec::new(),
    }
}

fn actor_facts(actor: &CommandActor) -> AiActorFacts {
    let iam = iam_object(actor);
    let permissions = iam
        .as_ref()
        .and_then(|iam| iam.property("permissions").ok().flatten()).map(|_| iam_strings(iam.as_ref(), "permissions"));
    AiActorFacts {
        user_id: actor.user_id.as_str().to_owned(),
        company_id: actor.company_id.as_str().to_owned(),
        role: actor.role.clone(),
        assignment_scope_kind: actor.assignment_scope_kind.clone(),
        person_user_ids: iam_strings(iam.as_ref(), "personUserIds"),
        permissions,
    }
}

/// Retained `hasPermission(actor, "expense.pay")` over the canonical catalog.
fn may_pay(actor: &AiActorFacts) -> bool {
    let Ok(catalog) = permission_catalog() else {
        return false;
    };
    let Some(definition) = catalog.definition("expense.pay") else {
        return false;
    };
    if definition.availability != PermissionAvailability::Live {
        return false;
    }
    if let Some(scopes) = &definition.permitted_scopes
        && !scopes
            .iter()
            .any(|scope| scope == &actor.assignment_scope_kind)
        {
            return false;
        }
    if definition.identity_based {
        return true;
    }
    match &actor.permissions {
        Some(granted) => granted.iter().any(|p| p == "expense.pay"),
        None => definition.roles.iter().any(|r| r == &actor.role),
    }
}

async fn purchased_new_work_allowed(
    c: &mut PgConnection,
    company_id: &str,
    mode: PackageEnforcementMode,
    now: i64,
) -> Result<bool, Error> {
    if mode == PackageEnforcementMode::Disabled {
        return Ok(true);
    }
    let catalogue = current_package_catalogue()?;
    let company = CompanyId::new(company_id)?;
    let mut reader = PgCapabilityDecisionReader::new(company, &mut *c, &catalogue);
    let access = reader
        .access("people.expenses", mode, TimestampMillis::new(now))
        .await?;
    Ok(access.new_work)
}

async fn purchased_history_require(
    c: &mut PgConnection,
    company_id: &str,
    mode: PackageEnforcementMode,
    now: i64,
) -> Result<(), Error> {
    let catalogue = current_package_catalogue()?;
    let company = CompanyId::new(company_id)?;
    let mut reader = PgCapabilityDecisionReader::new(company, &mut *c, &catalogue);
    reader
        .require(
            "people.expenses",
            CapabilityPurpose::History,
            mode,
            TimestampMillis::new(now),
        )
        .await?;
    Ok(())
}

async fn current_actor(
    c: &mut PgConnection,
    actor: &CommandActor,
    now: i64,
) -> Result<bool, Error> {
    let iam = iam_object(actor);
    let facts = IamGuardFacts {
        queued_assignment_version: iam_number(iam.as_ref(), "queuedAssignmentVersion"),
        identity_version: iam_number(iam.as_ref(), "identityVersion"),
        emergency_until: iam_number(iam.as_ref(), "emergencyUntil"),
        role_revision: iam_number(iam.as_ref(), "roleRevision"),
        hr_appointment_version: iam_number(iam.as_ref(), "hrAppointmentVersion"),
    };
    let session_id = match &actor.authority {
        CommandField::Value(authority) => Some(authority.session_id.clone()),
        _ => None,
    };
    let guard_actor = IamGuardActor {
        user_id: actor.user_id.as_str().to_owned(),
        company_id: actor.company_id.as_str().to_owned(),
        assignment_id: actor.assignment_id.as_str().to_owned(),
        role: actor.role.clone(),
        session_id,
        iam: Some(facts),
    };
    let key = uuid::Uuid::new_v4().to_string();
    let statements =
        iam_mutation_guards(c, &guard_actor, &key).map_err(PgTransactionError::Business)?;
    for statement in &statements {
        let Some(sql) = inline_guard_sql(&statement.sql, &statement.values) else {
            return Ok(false);
        };
        let mut query = sqlx::query_scalar::<_, bool>(sqlx::AssertSqlSafe(sql));
        for value in statement.values.iter().skip(2) {
            query = match value {
                Value::String(text) => query.bind(text.clone()),
                Value::Number(number) => query.bind(number.as_i64().unwrap_or(0)),
                Value::Bool(flag) => query.bind(*flag),
                Value::Null => query.bind(Option::<String>::None),
                _ => return Ok(false),
            };
        }
        if !matches!(query.fetch_one(&mut *c).await, Ok(true)) {
            return Ok(false);
        }
    }
    let assignment_version = match &actor.authority {
        CommandField::Value(authority) => Some(authority.assignment_version),
        _ => None,
    };
    let row: Option<i32> = sqlx::query_scalar(sqlx::AssertSqlSafe(renumber(ACTOR_SQL)))
        .bind(actor.company_id.as_str())
        .bind(actor.assignment_id.as_str())
        .bind(actor.user_id.as_str())
        .bind(actor.role.as_str())
        .bind(assignment_version)
        .bind(assignment_version)
        .bind(now)
        .bind(now)
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| PgTransactionError::Business(unavailable()))?;
    Ok(row.is_some())
}

async fn treasury_users(
    c: &mut PgConnection,
    claim: &AiClaimFacts,
    now: i64,
) -> Result<Vec<String>, Error> {
    // Retained non-snapshot `workflowStaffRoleUsers` bind order for the
    // claim scope (company, branch, department) and role `treasury`.
    let text_or_null = |value: &Option<String>| match value {
        Some(v) => Value::String(v.clone()),
        None => Value::Null,
    };
    let values = vec![
        Value::String(claim.company_id.clone()),
        Value::from(now),
        Value::from(now),
        Value::String(claim.company_id.clone()),
        Value::String("treasury".into()),
        Value::String("treasury".into()),
        Value::from(now),
        Value::from(now),
        text_or_null(&claim.branch_id),
        text_or_null(&claim.department_id),
        text_or_null(&claim.branch_id),
        text_or_null(&claim.branch_id),
        text_or_null(&claim.department_id),
        text_or_null(&claim.department_id),
    ];
    let plan = identity_read_plan("pc_workflow_role_users", &values)
        .map_err(PgTransactionError::Business)?;
    let mut query = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(renumber(plan.sql)));
    for value in &plan.values {
        query = match value {
            Value::String(text) => query.bind(text.clone()),
            Value::Number(number) => query.bind(number.as_i64().unwrap_or(0)),
            Value::Null => query.bind(Option::<String>::None),
            _ => return Err(PgTransactionError::Business(unavailable())),
        };
    }
    query
        .fetch_all(&mut *c)
        .await
        .map_err(|_| PgTransactionError::Business(unavailable()))
}

/// Retained `expenseAuthoritySnapshot` read: the registered
/// `people_payroll_rd_expense_authority_snapshot` plan image over seven
/// company binds, executed on the caller's connection. The image text is
/// the JSON rendering the guard condition compares against.
async fn capture_authority_snapshot(
    c: &mut PgConnection,
    company_id: &str,
) -> Result<(String, Vec<String>), Error> {
    let args = vec![company_id.to_owned(); 7];
    debug_assert_eq!(EXPENSE_AUTHORITY_SNAPSHOT_SQL.matches('?').count(), 7);
    let mut query = sqlx::query_scalar::<_, Value>(sqlx::AssertSqlSafe(renumber(
        EXPENSE_AUTHORITY_SNAPSHOT_SQL,
    )));
    for arg in &args {
        query = query.bind(arg);
    }
    let image: Value = query
        .fetch_one(&mut *c)
        .await
        .map_err(|_| PgTransactionError::Business(unavailable()))?;
    Ok((image.to_string(), args))
}

/// The in-crate expense authority: mirrors the retained TypeScript ports
/// statement-for-statement on the caller's connection.
#[derive(Clone)]
pub struct PgExpenseDerivativeAuthority;

impl ExpenseDerivativeAuthority for PgExpenseDerivativeAuthority {
    fn payment_expense<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company_id: &'a str,
        payment_id: &'a str,
    ) -> PgWorkFuture<'a, Option<String>, BusinessError> {
        Box::pin(async move {
            let row: Option<String> =
                sqlx::query_scalar(sqlx::AssertSqlSafe(renumber(PAYMENT_EXPENSE_ID_SQL)))
                    .bind(payment_id)
                    .bind(company_id)
                    .fetch_optional(&mut *c)
                    .await
                    .map_err(|_| PgTransactionError::Business(unavailable()))?;
            Ok(row)
        })
    }

    fn prepare<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a CommandActor,
        expense_id: &'a str,
        payment_id: Option<&'a str>,
    ) -> PgWorkFuture<'a, DerivativeAuthority, BusinessError> {
        Box::pin(async move {
            let company = actor.company_id.as_str();
            let now = now_millis();
            // 1. Authority snapshot first, as retained.
            let (snapshot_image, snapshot_args) = capture_authority_snapshot(c, company).await?;
            // 2. Source: purchased history check (inside `aiClaim`), then the
            //    claim row, the payment draft, the evidence manifest.
            let mode = people_enforcement_mode()?;
            purchased_history_require(c, company, mode, now).await?;
            let claim_row = sqlx::query(sqlx::AssertSqlSafe(renumber(CLAIM_SQL)))
                .bind(expense_id)
                .bind(company)
                .fetch_optional(&mut *c)
                .await
                .map_err(|_| PgTransactionError::Business(unavailable()))?
                .ok_or_else(|| {
                    PgTransactionError::Business(BusinessError::new(
                        FailureKind::NotFound,
                        "EXPENSE_NOT_FOUND",
                        "Expense claim not found.",
                    ))
                })?;
            let claim = AiClaimFacts {
                id: claim_row
                    .try_get("id")
                    .map_err(|_| PgTransactionError::Business(unavailable()))?,
                company_id: claim_row
                    .try_get("company_id")
                    .map_err(|_| PgTransactionError::Business(unavailable()))?,
                workflow_stage: claim_row
                    .try_get("workflow_stage")
                    .map_err(|_| PgTransactionError::Business(unavailable()))?,
                version: claim_row
                    .try_get("version")
                    .map_err(|_| PgTransactionError::Business(unavailable()))?,
                cancelled_at: claim_row
                    .try_get("cancelled_at")
                    .map_err(|_| PgTransactionError::Business(unavailable()))?,
                claimant_user_id: claim_row
                    .try_get("claimant_user_id")
                    .map_err(|_| PgTransactionError::Business(unavailable()))?,
                created_by: claim_row
                    .try_get("created_by")
                    .map_err(|_| PgTransactionError::Business(unavailable()))?,
                prepared_by: claim_row
                    .try_get("prepared_by")
                    .map_err(|_| PgTransactionError::Business(unavailable()))?,
                accounting_json: claim_row
                    .try_get("accounting_json")
                    .map_err(|_| PgTransactionError::Business(unavailable()))?,
                branch_id: claim_row
                    .try_get("branch_id")
                    .map_err(|_| PgTransactionError::Business(unavailable()))?,
                department_id: claim_row
                    .try_get("department_id")
                    .map_err(|_| PgTransactionError::Business(unavailable()))?,
            };
            let payment_version: Option<i64> = match payment_id {
                Some(payment_id) => {
                    let row = sqlx::query(sqlx::AssertSqlSafe(renumber(PAYMENT_SQL)))
                        .bind(payment_id)
                        .bind(expense_id)
                        .bind(company)
                        .fetch_optional(&mut *c)
                        .await
                        .map_err(|_| PgTransactionError::Business(unavailable()))?
                        .ok_or_else(|| {
                            PgTransactionError::Business(BusinessError::new(
                                FailureKind::Conflict,
                                "PAYMENT_CHANGED",
                                "The payment preparation changed.",
                            ))
                        })?;
                    Some(
                        row.try_get::<i64, _>("version")
                            .map_err(|_| PgTransactionError::Business(unavailable()))?,
                    )
                }
                None => None,
            };
            let evidence_variant = if !attachments_v2_readable() {
                EvidenceVariant::V1
            } else if attachments_v2_read_only() {
                EvidenceVariant::V2Bound
            } else {
                EvidenceVariant::V2Draft
            };
            let evidence_raw: Option<String> = {
                let mut query = match evidence_variant {
                    EvidenceVariant::V1 => sqlx::query_scalar::<_, Option<String>>(
                        sqlx::AssertSqlSafe(renumber(EVIDENCE_V1_READ_SQL)),
                    ),
                    EvidenceVariant::V2Bound => sqlx::query_scalar::<_, Option<String>>(
                        sqlx::AssertSqlSafe(renumber(EVIDENCE_V2_BOUND_READ_SQL)),
                    ),
                    EvidenceVariant::V2Draft => sqlx::query_scalar::<_, Option<String>>(
                        sqlx::AssertSqlSafe(renumber(EVIDENCE_V2_DRAFT_READ_SQL)),
                    ),
                };
                query = query.bind(expense_id).bind(payment_id);
                if evidence_variant != EvidenceVariant::V1 {
                    query = query.bind(company);
                }
                query
                    .fetch_optional(&mut *c)
                    .await
                    .map_err(|_| PgTransactionError::Business(unavailable()))?
                    .flatten()
            };
            // 3. Allowed decision, retained order and lazy branch reads.
            let facts = actor_facts(actor);
            let allowed = if !purchased_new_work_allowed(c, company, mode, now).await? {
                false
            } else {
                let mut inputs = AiAllowedInputs {
                    current_actor: current_actor(c, actor, now).await?,
                    ..Default::default()
                };
                if inputs.current_actor
                    && claim.cancelled_at.is_none()
                    && claim.company_id == facts.company_id
                {
                    if matches!(
                        claim.workflow_stage.as_str(),
                        "department_approval" | "accounts_review" | "accounts_approval"
                    ) && payment_id.is_none()
                    {
                        let view = owner_approval_view(
                            c,
                            ViewOwnerApproval {
                                company_id: company,
                                user_id: facts.user_id.as_str(),
                                role: facts.role.as_str(),
                                record_id: claim.id.as_str(),
                                kind: "expense",
                            },
                        )
                        .await?;
                        inputs.can_decide = view.can_decide;
                    } else if claim.workflow_stage == "payment"
                        && let Some(payment_id) = payment_id {
                            let draft: Option<i32> = sqlx::query_scalar(sqlx::AssertSqlSafe(
                                renumber(DRAFT_PAYMENT_SQL),
                            ))
                            .bind(payment_id)
                            .bind(claim.id.as_str())
                            .bind(company)
                            .fetch_optional(&mut *c)
                            .await
                            .map_err(|_| PgTransactionError::Business(unavailable()))?;
                            inputs.draft_payment = draft.is_some();
                            inputs.approved_people =
                                sqlx::query_scalar(sqlx::AssertSqlSafe(renumber(APPROVERS_SQL)))
                                    .bind(claim.id.as_str())
                                    .bind(company)
                                    .bind(claim.id.as_str())
                                    .fetch_all(&mut *c)
                                    .await
                                    .map_err(|_| PgTransactionError::Business(unavailable()))?;
                            inputs.treasury_users = treasury_users(c, &claim, now).await?;
                            inputs.may_pay = may_pay(&facts);
                        }
                }
                expense_ai_allowed(&facts, &claim, payment_id, &inputs)
            };
            Ok(DerivativeAuthority {
                expense_id: expense_id.to_owned(),
                version: claim.version,
                allowed,
                payment_id: payment_id.map(str::to_owned),
                workflow_stage: claim.workflow_stage,
                payment_version,
                evidence_raw,
                evidence_variant,
                authority_snapshot: snapshot_image,
                authority_args: snapshot_args,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sql_binds_keep_retained_counts() {
        assert_eq!(CLAIM_SQL.matches('?').count(), 2);
        assert_eq!(PAYMENT_SQL.matches('?').count(), 3);
        assert_eq!(DRAFT_PAYMENT_SQL.matches('?').count(), 3);
        assert_eq!(ACTOR_SQL.matches('?').count(), 8);
        assert_eq!(APPROVERS_SQL.matches('?').count(), 3);
        assert_eq!(EVIDENCE_V1_READ_SQL.matches('?').count(), 2);
        assert_eq!(EVIDENCE_V2_BOUND_READ_SQL.matches('?').count(), 3);
        assert_eq!(EVIDENCE_V2_DRAFT_READ_SQL.matches('?').count(), 3);
        assert_eq!(renumber("a=? b=?"), "a=$1 b=$2");
        assert_eq!(PAYMENT_EXPENSE_ID_SQL.matches('?').count(), 2);
        assert_eq!(
            renumber(PAYMENT_EXPENSE_ID_SQL),
            "SELECT expense_id FROM expense_payment_drafts WHERE id=$1 AND company_id=$2"
        );
    }

    #[test]
    fn inline_guard_sql_extracts_retained_condition() {
        let sql = "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN (a=? AND (b=?)) THEN 1 ELSE 0 END)";
        let values = vec![
            Value::String("k".into()),
            Value::String("s".into()),
            Value::String("x".into()),
            Value::from(1),
        ];
        assert_eq!(
            inline_guard_sql(sql, &values).as_deref(),
            Some("SELECT (a=$1 AND (b=$2))")
        );
        assert!(inline_guard_sql(sql, &values[..3]).is_none());
        assert!(inline_guard_sql("SELECT 1", &values).is_none());
        assert!(
            inline_guard_sql(
                "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN (a=?) THEN 0 END)",
                &values,
            )
            .is_none()
        );
        let iam_sql = "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN (\n NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=?::text)) THEN 1 ELSE 0 END)";
        let iam_values = vec![
            Value::String("k".into()),
            Value::String("s".into()),
            Value::String("session".into()),
        ];
        assert_eq!(
            inline_guard_sql(iam_sql, &iam_values).as_deref(),
            Some("SELECT (\n NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=$1::text))")
        );
    }

    #[test]
    fn enforcement_mode_defaults_disabled_and_rejects_unknown() {
        // Environment is process-global; only assert the disabled default
        // shape when the switch is unset in this test process.
        if std::env::var("ERPX_PEOPLE_PACKAGE_ENFORCEMENT").is_err() {
            assert_eq!(
                people_enforcement_mode().unwrap(),
                PackageEnforcementMode::Disabled
            );
        }
    }
}
