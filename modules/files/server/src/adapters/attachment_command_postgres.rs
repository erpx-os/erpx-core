//! Generic Files attachment commands on the caller's serializable unit:
//! link withdrawal and generic owner record/publication-source binding.
//!
//! Files owns only the attachment link/set lifecycle, the withdrawal audit
//! and the idempotent replay receipt. The owning-record authority is a
//! composition port and is checked before the row lock; a
//! Company/branch/record change between authorization and the lock fails
//! closed. Generic binding delegates every write to the landed executor
//! (`bind_generic_record_in_unit`): this module binds that executor to the
//! caller's unit, proves the unit is serializable, and supplies the
//! authorization-backed version freshness port. It never begins or commits
//! a transaction and never mints a second command identity.
use crate::adapters::generic_attachment_bind::bind_generic_record_in_unit;
use crate::application::attachment_command::{
    AttachmentWithdrawAuthority, WithdrawAttachmentRequest, WithdrawAttachmentResult,
    WithdrawTarget, prepare_withdrawal,
};
use crate::application::attachment_dispatcher::AttachmentDispatchActor;
use crate::application::finance_attachment_command::FinanceAttachmentVersionPort;
use crate::adapters::generic_attachment_bind::{
    GenericBindAuthorizePort, GenericBindVersionPort,
};
use crate::application::generic_attachment_bind::GenericBindResult;
use crate::public::portal_collaboration_policy::PortalCollaborationVersionPort;
use crate::public::remaining_operational_policy::RemainingOperationalVersionPort;
use crate::public::sensitive_policy::SensitiveVersionPort;
use crate::domain::attachment_command::{
    WithdrawalDecision, has_native_owner_command, normalize_withdrawal_reason, valid_command_key,
    withdrawal_event_id,
};
use crate::domain::attachment_features::AttachmentEnvironment;
use crate::domain::field_visit_bind::FieldBindSet;
use crate::domain::quality_hold_policy::Operation;
use erpx_platform_runtime_server::public::postgres::{
    PersistenceError, PgTransactionError, PgWorkFuture,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, IdentifierSource,
};
use erpx_workflow_server::public::commands::PgCommandAuthority;
use serde::Deserialize;
use sqlx::{Connection, PgConnection};

type Error = PgTransactionError<BusinessError>;

const IMAGE: &str = r#"
SELECT CASE WHEN octet_length(image::text)<=65536 THEN image::text END
FROM (
 SELECT jsonb_build_object(
  'company_id',s.company_id,
  'branch_id',s.branch_id,
  'department_id',s.department_id,
  'set_id',s.id,
  'set_state',s.state,
  'target_type',s.target_type,
  'target_id',s.target_id,
  'purpose_key',s.purpose_key,
  'component_kind',s.component_kind,
  'expected_target_version',s.expected_target_version,
  'link_id',l.id,
  'link_state',l.state,
  'created_by',l.created_by,
  'withdrawn_by',l.withdrawn_by,
  'withdrawal_reason',l.withdrawal_reason,
  'attachment_id',l.attachment_id,
  'source_valid',(l.attachment_id IS NULL OR a.id IS NOT NULL),
  'expires_at',l.expires_at,
  'bound_at',l.bound_at,
  'withdrawn_at',l.withdrawn_at
 ) image
 FROM attachment_links l
 JOIN attachment_sets s ON s.id=l.set_id
 LEFT JOIN attachments a ON a.id=l.attachment_id AND a.company_id=s.company_id
 WHERE l.id=$1 AND s.company_id=$2
"#;

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
struct LinkImage {
    company_id: String,
    branch_id: Option<String>,
    department_id: Option<String>,
    set_id: String,
    set_state: String,
    target_type: String,
    target_id: String,
    purpose_key: String,
    component_kind: String,
    expected_target_version: i64,
    link_id: String,
    link_state: String,
    created_by: String,
    withdrawn_by: Option<String>,
    withdrawal_reason: Option<String>,
    attachment_id: Option<String>,
    source_valid: bool,
    expires_at: i64,
    bound_at: Option<i64>,
    withdrawn_at: Option<i64>,
}

fn missing() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "ATTACHMENT_LINK_NOT_FOUND",
        "File link not found.",
    )
    .into()
}
fn changed() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "ATTACHMENT_LINK_LOCKED",
        "This file link is closed.",
    )
    .into()
}
fn set_locked() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "ATTACHMENT_SET_LOCKED",
        "This file set is already bound or closed.",
    )
    .into()
}
fn limited() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "ATTACHMENT_LINK_LIMIT",
        "The file link exceeds its bounded command projection.",
    )
    .into()
}
fn owner_required() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FILES_NATIVE_OWNER_REQUIRED",
        "This file belongs to a dedicated native owner command.",
    )
    .into()
}
fn receipt_missing() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "ATTACHMENT_WITHDRAW_RECEIPT_MISSING",
        "The prior withdrawal receipt is unavailable. Refresh before retrying.",
    )
    .into()
}

async fn require_serializable(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("FILES_TRANSACTION_REQUIRED").into());
    }
    let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?;
    if isolation != "serializable" {
        return Err(PersistenceError::new("FILES_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

async fn image(
    c: &mut PgConnection,
    company_id: &str,
    link_id: &str,
    lock: bool,
) -> Result<LinkImage, Error> {
    let sql = if lock {
        format!("{IMAGE} FOR UPDATE OF l,s\n) bounded")
    } else {
        format!("{IMAGE}\n) bounded")
    };
    let payload: Option<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .bind(link_id)
        .bind(company_id)
        .fetch_optional(&mut *c)
        .await?
        .ok_or_else(missing)?;
    serde_json::from_str(&payload.ok_or_else(limited)?).map_err(|_| limited())
}

async fn audit_intact(
    c: &mut PgConnection,
    company_id: &str,
    link_id: &str,
    actor_id: &str,
    reason: &str,
) -> Result<bool, Error> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM attachment_events WHERE company_id=$1 AND link_id=$2 \
         AND actor_id=$3 AND action='link.withdrawn' AND details_json::jsonb->>'reason'=$4)",
    )
    .bind(company_id)
    .bind(link_id)
    .bind(actor_id)
    .bind(reason)
    .fetch_one(&mut *c)
    .await?)
}

/// Withdraw one unbound Files link. The caller owns and commits the
/// SERIALIZABLE unit; this port never begins or commits a transaction and
/// cannot accept request labels, saved rows or `created_by` as authorization.
pub async fn withdraw_attachment<A: AttachmentWithdrawAuthority>(
    c: &mut PgConnection,
    authority: &A,
    request: WithdrawAttachmentRequest<'_>,
) -> Result<WithdrawAttachmentResult, Error> {
    require_serializable(c).await?;
    if !valid_command_key(request.command_key) {
        return Err(BusinessError::invalid(
            "COMMAND_KEY_REQUIRED",
            "A valid Idempotency-Key is required.",
        )
        .into());
    }
    let reason = normalize_withdrawal_reason(request.reason)?;

    // Owner authority precedes the Files row lock, matching the retained
    // TypeScript command and every owner command that locks its record first.
    let before = image(c, request.company_id, request.link_id, false).await?;
    if has_native_owner_command(&before.target_type) {
        return Err(owner_required());
    }
    let target = WithdrawTarget {
        company_id: &before.company_id,
        branch_id: before.branch_id.as_deref(),
        department_id: before.department_id.as_deref(),
        link_id: &before.link_id,
        set_id: &before.set_id,
        target_type: &before.target_type,
        target_id: &before.target_id,
        purpose_key: &before.purpose_key,
        component_kind: &before.component_kind,
        expected_target_version: before.expected_target_version,
        created_by: &before.created_by,
    };
    authority.authorize_withdraw(c, &target).await?;

    // Re-read under the row lock. A target or source change between the
    // authorization read and this lock must not inherit the earlier grant.
    let locked = image(c, request.company_id, request.link_id, true).await?;
    if locked != before {
        return Err(changed());
    }
    if !locked.source_valid {
        return Err(changed());
    }
    // The owner grant is revalidated while the Files rows are locked. A grant
    // that expired, moved or lost the owner read check cannot reach a write.
    let locked_target = WithdrawTarget {
        company_id: &locked.company_id,
        branch_id: locked.branch_id.as_deref(),
        department_id: locked.department_id.as_deref(),
        link_id: &locked.link_id,
        set_id: &locked.set_id,
        target_type: &locked.target_type,
        target_id: &locked.target_id,
        purpose_key: &locked.purpose_key,
        component_kind: &locked.component_kind,
        expected_target_version: locked.expected_target_version,
        created_by: &locked.created_by,
    };
    authority.revalidate_withdraw(c, &locked_target).await?;

    let decision = prepare_withdrawal(crate::application::attachment_command::WithdrawalFacts {
        state: &locked.link_state,
        creator: &locked.created_by,
        withdrawn_by: locked.withdrawn_by.as_deref(),
        previous_reason: locked.withdrawal_reason.as_deref(),
        actor: request.actor_id,
        reason: &reason,
    })?;
    if decision == WithdrawalDecision::Replay {
        if !audit_intact(
            c,
            request.company_id,
            request.link_id,
            request.actor_id,
            &reason,
        )
        .await?
        {
            return Err(receipt_missing());
        }
        return Ok(WithdrawAttachmentResult {
            link_id: locked.link_id,
            state: "withdrawn",
            replay: true,
        });
    }
    if locked.set_state != "draft" {
        return Err(set_locked());
    }

    let updated = sqlx::query(
        "UPDATE attachment_links SET state='withdrawn',withdrawn_at=$1,withdrawn_by=$2,\
         withdrawal_reason=$3 FROM attachment_sets s WHERE attachment_links.id=$4 \
         AND attachment_links.set_id=s.id AND s.company_id=$5 AND attachment_links.state='draft' \
         AND attachment_links.created_by=$6 AND s.state='draft'",
    )
    .bind(request.now)
    .bind(request.actor_id)
    .bind(&reason)
    .bind(request.link_id)
    .bind(request.company_id)
    .bind(request.actor_id)
    .execute(&mut *c)
    .await?;
    if updated.rows_affected() != 1 {
        return Err(changed());
    }

    let event_id = withdrawal_event_id(request.company_id, request.link_id, request.command_key);
    let details = serde_json::json!({"reason": reason}).to_string();
    sqlx::query(
        "INSERT INTO attachment_events(id,company_id,attachment_id,link_id,set_id,actor_id,\
         action,details_json,created_at) VALUES($1,$2,$3,$4,$5,$6,'link.withdrawn',$7,$8) \
         ON CONFLICT(id) DO NOTHING",
    )
    .bind(&event_id)
    .bind(request.company_id)
    .bind(&locked.attachment_id)
    .bind(request.link_id)
    .bind(&locked.set_id)
    .bind(request.actor_id)
    .bind(&details)
    .bind(request.now)
    .execute(&mut *c)
    .await?;
    let intact: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM attachment_events WHERE id=$1 AND company_id=$2 \
         AND attachment_id IS NOT DISTINCT FROM $3 AND link_id=$4 AND set_id=$5 \
         AND actor_id=$6 AND action='link.withdrawn' AND details_json=$7 AND created_at=$8)",
    )
    .bind(&event_id)
    .bind(request.company_id)
    .bind(&locked.attachment_id)
    .bind(request.link_id)
    .bind(&locked.set_id)
    .bind(request.actor_id)
    .bind(&details)
    .bind(request.now)
    .fetch_one(&mut *c)
    .await?;
    if !intact {
        return Err(changed());
    }

    let mut expected = locked.clone();
    expected.link_state = "withdrawn".into();
    expected.withdrawn_by = Some(request.actor_id.to_owned());
    expected.withdrawal_reason = Some(reason);
    expected.withdrawn_at = Some(request.now);
    let after = image(c, request.company_id, request.link_id, false).await?;
    if after != expected {
        return Err(changed());
    }
    Ok(WithdrawAttachmentResult {
        link_id: expected.link_id,
        state: "withdrawn",
        replay: false,
    })
}

fn target_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "ATTACHMENT_TARGET_CHANGED",
        "The record changed before evidence was bound.",
    )
}

fn step_unavailable() -> BusinessError {
    BusinessError::invalid(
        "RECORD_ATTACHMENT_BIND_UNSUPPORTED",
        "This record does not support standalone document binding.",
    )
}

fn version_fresh(actual: i64, expected: i64) -> Result<(), BusinessError> {
    if actual != expected {
        return Err(target_changed());
    }
    Ok(())
}

/// Which landed family version-step port owns one target type, in the
/// retained specials order (portal collaboration, sensitive, then
/// remaining-operational). `None` is a main-chain family with no landed
/// Rust version-step port yet; its step stays fail-closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StepOwner {
    Portal,
    Sensitive,
    Remaining,
}

fn step_owner(target_type: &str, purpose_key: &str) -> Option<StepOwner> {
    if crate::domain::portal_collaboration_policy::owns_version_step(target_type) {
        Some(StepOwner::Portal)
    } else if crate::domain::sensitive_policy::target_kind(target_type).is_some() {
        Some(StepOwner::Sensitive)
    } else if crate::domain::remaining_operational_policy::target_kind(target_type, purpose_key)
        .is_some()
    {
        Some(StepOwner::Remaining)
    } else {
        None
    }
}

/// Authorization-backed generic owner versions. `assert_version` and
/// `retain_version` re-prove bind authority through the dispatcher port
/// and compare the live owner version with the expected one (retained
/// `ATTACHMENT_TARGET_CHANGED` on mismatch). The executor calls
/// `bump_version` only for record documents; publication-source binds
/// never step the owner version, so they execute natively through this
/// port. The step re-proves authority and freshness, then dispatches to
/// the owning family's version-step port (composition-owned per-owner
/// CAS SQL on this connection); a target no landed family owns stays
/// fail-closed with the retained terminal refusal.
pub struct AuthorizeGenericBindVersions<'a, Z, P, S, R> {
    authorize: &'a Z,
    portal_versions: &'a P,
    sensitive_versions: &'a S,
    remaining_versions: &'a R,
    catalogue: &'a [&'a str],
    role_modules: &'a [String],
    now: i64,
}

impl<'a, Z, P, S, R> AuthorizeGenericBindVersions<'a, Z, P, S, R> {
    pub fn new(
        authorize: &'a Z,
        portal_versions: &'a P,
        sensitive_versions: &'a S,
        remaining_versions: &'a R,
        catalogue: &'a [&'a str],
        role_modules: &'a [String],
        now: i64,
    ) -> Self {
        Self {
            authorize,
            portal_versions,
            sensitive_versions,
            remaining_versions,
            catalogue,
            role_modules,
            now,
        }
    }
}

impl<Z, P, S, R> GenericBindVersionPort for AuthorizeGenericBindVersions<'_, Z, P, S, R>
where
    Z: GenericBindAuthorizePort,
    P: PortalCollaborationVersionPort,
    S: SensitiveVersionPort,
    R: RemainingOperationalVersionPort,
{
    fn assert_version<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a AttachmentDispatchActor,
        set: &'a FieldBindSet,
        expected_version: i64,
        _command_id: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let scope = self
                .authorize
                .authorize(
                    c,
                    actor,
                    &set.target_type,
                    &set.purpose_key,
                    &set.target_id,
                    Operation::Bind,
                    self.now,
                    self.catalogue,
                    self.role_modules,
                )
                .await?;
            version_fresh(scope.version, expected_version).map_err(PgTransactionError::from)
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn bump_version<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a AttachmentDispatchActor,
        set: &'a FieldBindSet,
        expected_version: i64,
        _next_version: i64,
        now: i64,
        _command_id: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            // Authority and freshness are re-proved before the CAS: a
            // grant that moved or a stale expected version never steps.
            // The stepped version itself is re-verified by the executor's
            // retain phase, so `_next_version` is not compared here.
            let scope = self
                .authorize
                .authorize(
                    c,
                    actor,
                    &set.target_type,
                    &set.purpose_key,
                    &set.target_id,
                    Operation::Bind,
                    self.now,
                    self.catalogue,
                    self.role_modules,
                )
                .await?;
            version_fresh(scope.version, expected_version).map_err(PgTransactionError::from)?;
            match step_owner(&set.target_type, &set.purpose_key) {
                Some(StepOwner::Portal) => {
                    self.portal_versions
                        .version_step(c, &set.target_type, &set.target_id, expected_version, now)
                        .await
                }
                Some(StepOwner::Sensitive) => {
                    self.sensitive_versions
                        .version_step(c, &set.target_type, &set.target_id, expected_version, now)
                        .await
                }
                Some(StepOwner::Remaining) => {
                    self.remaining_versions
                        .version_step(c, &set.target_type, &set.target_id, expected_version, now)
                        .await
                }
                None => Err(step_unavailable().into()),
            }
        })
    }

    fn retain_version<'a>(
        &'a self,
        c: &'a mut PgConnection,
        actor: &'a AttachmentDispatchActor,
        set: &'a FieldBindSet,
        version: i64,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let scope = self
                .authorize
                .authorize(
                    c,
                    actor,
                    &set.target_type,
                    &set.purpose_key,
                    &set.target_id,
                    Operation::Bind,
                    self.now,
                    self.catalogue,
                    self.role_modules,
                )
                .await?;
            version_fresh(scope.version, version).map_err(PgTransactionError::from)
        })
    }
}

fn bind_dialect_mismatch() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "ATTACHMENT_SET_CHANGED",
        "The original file binding changed. Refresh before retrying.",
    )
    .into()
}

fn require_bind_dialect(recorded: Option<bool>, requested: bool) -> Result<(), Error> {
    match recorded {
        Some(recorded) if recorded != requested => Err(bind_dialect_mismatch()),
        _ => Ok(()),
    }
}

async fn recorded_bind_dialect(
    c: &mut PgConnection,
    company: &CompanyId,
    set_id: &str,
) -> Result<Option<bool>, Error> {
    let recorded: Option<Option<bool>> = sqlx::query_scalar(
        "SELECT (SELECT COALESCE((event.details_json::jsonb->>'compatibilityAdapter')::boolean,false) \
         FROM attachment_events event WHERE event.set_id=s.id AND event.company_id=s.company_id \
         AND event.action='set.created' ORDER BY event.created_at,event.id LIMIT 1) \
         FROM attachment_sets s WHERE s.id=$1 AND s.company_id=$2",
    )
    .bind(set_id)
    .bind(company.as_str())
    .fetch_optional(&mut *c)
    .await?;
    Ok(recorded.flatten())
}

/// Bind one generic standalone record or publication source on the
/// caller's serializable unit through the landed executor. The caller
/// owns the transaction, pool and commit and must roll back on error;
/// this port only proves serializable isolation, then delegates. It
/// never opens a pool or mints a second command identity.
#[allow(clippy::too_many_arguments)]
pub async fn bind_generic_record<A, C, I, Z, V, F>(
    connection: &mut PgConnection,
    authority: &mut A,
    clock: &C,
    identifiers: &mut I,
    authorize: &Z,
    versions: &V,
    finance: &F,
    actor: &AttachmentDispatchActor,
    company: &CompanyId,
    set_id: &str,
    key: &str,
    expected: i64,
    environment: AttachmentEnvironment<'_>,
    catalogue: &[&str],
    role_modules: &[String],
    compatibility_adapter: bool,
) -> Result<GenericBindResult, Error>
where
    A: PgCommandAuthority,
    C: Clock + Sync,
    I: IdentifierSource + Send,
    Z: GenericBindAuthorizePort,
    V: GenericBindVersionPort,
    F: FinanceAttachmentVersionPort + Sync,
{
    require_serializable(connection).await?;
    let recorded = recorded_bind_dialect(connection, company, set_id).await?;
    require_bind_dialect(recorded, compatibility_adapter)?;
    bind_generic_record_in_unit(
        connection,
        authority,
        clock,
        identifiers,
        authorize,
        versions,
        finance,
        actor,
        company,
        set_id,
        key,
        expected,
        environment,
        catalogue,
        role_modules,
        compatibility_adapter,
    )
    .await}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_fresh_keeps_the_retained_target_changed_conflict() {
        assert!(version_fresh(3, 3).is_ok());
        let error = version_fresh(4, 3).unwrap_err();
        assert_eq!(error.code, "ATTACHMENT_TARGET_CHANGED");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(
            error.message,
            "The record changed before evidence was bound."
        );
    }

    #[test]
    fn bind_dialect_admits_only_the_recorded_dialect() {
        assert!(require_bind_dialect(Some(false), false).is_ok());
        assert!(require_bind_dialect(Some(true), true).is_ok());
        assert!(require_bind_dialect(None, false).is_ok());
        assert!(require_bind_dialect(None, true).is_ok());
        for (recorded, requested) in [(false, true), (true, false)] {
            assert!(
                matches!(
                    require_bind_dialect(Some(recorded), requested),
                    Err(PgTransactionError::Business(error))
                        if error.code == "ATTACHMENT_SET_CHANGED"
                            && error.kind == FailureKind::Conflict
                            && error.message
                                == "The original file binding changed. Refresh before retrying."
                ),
                "{recorded} recorded, {requested} requested"
            );
        }
    }

    #[test]
    fn step_owner_routes_only_landed_families() {
        // Portal collaboration: the step is the social_post step only;
        // the guard-only portal targets have no step.
        assert_eq!(step_owner("social_post", "manual"), Some(StepOwner::Portal));
        assert_eq!(step_owner("support_incident", "manual"), None);
        assert_eq!(step_owner("customer_access_binding", "manual"), None);
        // Sensitive family: routed by target type alone.
        assert_eq!(
            step_owner("hr_person", "manual"),
            Some(StepOwner::Sensitive)
        );
        assert_eq!(
            step_owner("payroll_run", "manual"),
            Some(StepOwner::Sensitive)
        );
        assert_eq!(
            step_owner("benefit_election", "manual"),
            Some(StepOwner::Sensitive)
        );
        // Remaining-operational family: routed by target type and purpose.
        assert_eq!(step_owner("asset", "manual"), Some(StepOwner::Remaining));
        assert_eq!(
            step_owner("ecommerce_listing", "manual"),
            Some(StepOwner::Remaining)
        );
        assert_eq!(
            step_owner("inventory_transfer", "direct_receipt_evidence"),
            Some(StepOwner::Remaining)
        );
        assert_eq!(step_owner("inventory_transfer", "manual"), None);
        // Main-chain families without a landed Rust version-step port,
        // and unknown targets, stay fail-closed.
        assert_eq!(step_owner("legal_item", "manual"), None);
        assert_eq!(step_owner("crm_account", "manual"), None);
        assert_eq!(step_owner("unknown", "manual"), None);
    }

    #[test]
    fn record_step_stays_fail_closed_with_the_retained_terminal() {
        // Publication-source binds never call the step; record documents
        // no landed family owns refuse with this retained terminal.
        let error = step_unavailable();
        assert_eq!(error.code, "RECORD_ATTACHMENT_BIND_UNSUPPORTED");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(
            error.message,
            "This record does not support standalone document binding."
        );
    }
}
