//! Owner-local Rust port of the TypeScript beta `acceptMember` unit
//! (`modules/manage-erpx/server/src/application/team.ts:137-223`, wired in
//! `adapters/beta-team.ts:48-77`): verified-user gate, token-hash invitation
//! lookup, replay detection, branch and reviewed-grant reads, then one
//! transaction batch of guards, member facts, IT assignment, invitation
//! acceptance, acceptance audit and assertion cleanup. A failed batch
//! rechecks the durable accepted user exactly like the TypeScript catch
//! block (`team.ts:210-221`).
//!
//! Every literal below is the `$n` form of an existing native statement:
//! manage-erpx `manage_rd_invitation_by_token`,
//! `manage_rd_invitation_accepted_user`, `manage_guard_invitation_open`,
//! `manage_guard_beta_member_capacity`, `me_beta_membership_insert` and
//! `me_beta_invitation_accept`; identity-access control-read kinds
//! `pc_beta_accepted_assignment`, `pc_beta_reviewed_invitation`,
//! `pc_beta_inviter_guard`, `pc_beta_reviewed_parent_guard` and
//! `pc_beta_reviewed_role_guard`; organization
//! `org_read_system_branch_company`; collaboration `people_beta_person`,
//! `people_beta_employee`, `people_beta_engagement` and
//! `workflow_command_assertion_clear`; identity writes `w_784b5464460c`
//! and `w_ca99a9314958`; workflow `wf_native_beta_invitation_sources_2`.
//! [`PgAccountJoin::accept_member`] takes the already-resolved user,
//! mirroring `acceptMember(db, user, token)`; [`PgAccountJoinBackend`]
//! below is the composition `AccountJoinBackend` that resolves that user
//! from the request headers, applies the verified gate and the Holding
//! binding by slug, then delegates to this unit.

use crate::adapters::account_entry_http::{
    AccountEntryFuture, AccountJoinBackend, AccountJoinRequest,
};
use crate::adapters::account_holding_bindings::ConfiguredHoldingRegistry;
use crate::adapters::account_inbound_http::parse_inbound_account_request;
use crate::adapters::account_sessions::verify_session_in_transaction;
use crate::application::account_ports::DeviceProof;
use crate::domain::account_auth::{AccountPolicy, AccountSession, RequestAudience};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use sha2::{Digest, Sha256};
use sqlx::{Connection, Row};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

/// Mirrors TypeScript `BetaUser` (`domain/onboarding.ts:8-13`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JoinUser {
    pub id: String,
    pub name: String,
    pub email: String,
    pub email_verified: bool,
}

/// `requireVerified` parity (`domain/onboarding.ts:14-24`).
pub fn require_verified(user: Option<&JoinUser>) -> Result<&JoinUser, BusinessError> {
    let user = user.ok_or_else(unauthenticated)?;
    if !user.email_verified {
        return Err(verify_email());
    }
    Ok(user)
}

fn unauthenticated() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "UNAUTHENTICATED",
        "Sign in to continue.",
    )
}

fn verify_email() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "VERIFY_EMAIL",
        "Verify your email before joining or creating a company.",
    )
}

fn invite_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "INVITE_UNAVAILABLE",
        "Sign in with the verified email that was invited, or request a new invitation.",
    )
}

fn invite_used() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "INVITE_USED",
        "Invitation already used.",
    )
}

fn access_revoked() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ACCESS_REVOKED",
        "This company access was revoked. Ask the owner for a new invitation.",
    )
}

fn branch_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "BRANCH_UNAVAILABLE",
        "Branch unavailable.",
    )
}

fn review_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "INVITATION_REVIEW_REQUIRED",
        "An independent administrator must approve the initial grants before joining.",
    )
}

fn invite_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "INVITE_CHANGED",
        "The invitation or company access changed. Request a new invitation.",
    )
}

fn internal_error() -> BusinessError {
    BusinessError::invalid("INTERNAL_ERROR", "The request could not be completed.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ACCOUNT_JOIN_UNAVAILABLE",
        "The account join service is unavailable.",
    )
}

/// TS `ports.hash` is the lowercase hex SHA-256 of the raw token
/// (`platform/runtime` crypto `sha256`).
fn hash_token(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

const SQL_INVITATION_BY_TOKEN: &str = "SELECT * FROM beta_team_invitations WHERE token_hash=$1";
const SQL_ACCEPTED_USER: &str = "SELECT accepted_user_id FROM beta_team_invitations WHERE id=$1";
const SQL_BRANCH_COMPANY: &str =
    "SELECT company_id FROM organization_nodes WHERE id=$1 AND kind='branch' AND status='active'";
const SQL_ACCEPTED_ASSIGNMENT: &str = "SELECT 1 FROM assignments WHERE id=$1 AND user_id=$2 AND revoked_at IS NULL AND valid_until>$3";
const SQL_REVIEWED_INVITATION: &str = "SELECT payload FROM iam_reviews WHERE company_id=$1 AND kind='beta.invitation' AND payload->>'invitationId'=$2 AND status='approved'";
const SQL_GUARD_INVITER: &str = "EXISTS(SELECT 1 FROM assignments WHERE user_id=$1 AND company_id=$2 AND iam_role_allows(role,company_id,'company.owner') AND scope_kind='holding' AND revoked_at IS NULL AND valid_from<=$3 AND valid_until>$4)";
const SQL_GUARD_INVITATION: &str = "EXISTS(SELECT 1 FROM beta_team_invitations WHERE id=$1 AND email=$2 AND accepted_user_id IS NULL AND revoked_at IS NULL AND expires_at>$3)";
const SQL_GUARD_CAPACITY: &str = "(SELECT count(*) FROM beta_members m JOIN hr_people p ON p.user_id=m.user_id WHERE p.company_id=$1)<(SELECT\tmember_limit FROM beta_policy WHERE company_id=$2)";
const SQL_GUARD_REVIEWED_PARENT: &str =
    "SELECT iam_assignment_active($1,$2) AND iam_principal_active($3,$4,$5)";
const SQL_GUARD_REVIEWED_ROLE: &str = "EXISTS(SELECT 1 FROM iam_roles WHERE id=$1 AND company_id IN ('*',$2) AND published_revision=$3)";
const SQL_MEMBERSHIP_INSERT: &str = "INSERT INTO beta_members(user_id,invitation_id,joined_at) VALUES($1,$2,$3) ON CONFLICT DO NOTHING";
const SQL_PERSON_INSERT: &str = "INSERT INTO hr_people(id,user_id,company_id,legal_name,email,country_code,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,'TH',$6,$7,$8) ON CONFLICT DO NOTHING";
const SQL_EMPLOYEE_INSERT: &str = "INSERT INTO employees(id,user_id,company_id,branch_id,department_id,display_name,created_at) VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT DO NOTHING";
const SQL_ENGAGEMENT_INSERT: &str = "INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at,level_id) VALUES($1,$2,$3,$4,$5,'employee','salaried','active',to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'),'Team member','THB',$6,$7,$8,$9) ON CONFLICT DO NOTHING";
const SQL_ASSIGNMENT_INSERT: &str = "INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,scope_kind,scope_node_id,parent_id,source) VALUES($1,$2,$3,'[]',$4,$5,$6,$7 ,$8,$9,$10,$11) ON CONFLICT DO NOTHING";
const SQL_IT_ASSIGNMENT_INSERT: &str = "INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,scope_kind,parent_id,source) VALUES($1,$2,'it_admin','[\\\"collaboration\\\"]',$3,$4,$5,'holding',$6,'manual')";
const SQL_INVITATION_ACCEPT: &str =
    "UPDATE beta_team_invitations SET accepted_user_id=$1,accepted_at=$2 WHERE id=$3";
const SQL_ACCEPTANCE_AUDIT: &str = "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at) VALUES($1,$2,$3,$4,'beta.member.join','beta_member',$5,1,'Verified invitation acceptance',$6)";
const SQL_CLEAR_ASSERTIONS: &str = "DELETE FROM command_assertions WHERE command_id=$1";

/// One reviewed grant the acceptance unit consumes (`team.ts:25-36`):
/// role, expected revision and validity. Scope fields ride in the payload
/// but the TS unit never reads them here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewedGrant {
    pub role_id: String,
    pub expected_role_revision: i64,
    pub valid_until: i64,
}

/// Reviewed invitation payload (`team.ts:25-36`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewedInvitation {
    pub parent_id: String,
    pub grants: Vec<ReviewedGrant>,
}

/// Parses the reviewed payload. Mirrors the TS `iamJsonField` mirror
/// (`beta-team.ts:40`): the payload may arrive as a JSON value or a JSON
/// string. An empty grant list is unusable because the TS unit reads
/// `grants[0].validUntil` unconditionally (`team.ts:197`).
fn reviewed_payload(payload: &serde_json::Value) -> Option<ReviewedInvitation> {
    let value = match payload {
        serde_json::Value::String(text) => serde_json::from_str(text).ok()?,
        other => other.clone(),
    };
    let parent_id = value.get("parentId")?.as_str()?.to_owned();
    let raw_grants = value.get("grants")?.as_array()?;
    if raw_grants.is_empty() {
        return None;
    }
    let mut grants = Vec::with_capacity(raw_grants.len());
    for raw in raw_grants {
        grants.push(ReviewedGrant {
            role_id: raw.get("roleId")?.as_str()?.to_owned(),
            expected_role_revision: raw.get("expectedRoleRevision")?.as_i64()?,
            valid_until: raw.get("validUntil")?.as_i64()?,
        });
    }
    Some(ReviewedInvitation { parent_id, grants })
}

fn col<T>(row: &sqlx::postgres::PgRow, name: &str) -> Result<T, BusinessError>
where
    T: for<'r> sqlx::Decode<'r, sqlx::Postgres> + sqlx::Type<sqlx::Postgres>,
{
    row.try_get(name).map_err(|_| unavailable())
}

/// Control-pool owner of the beta acceptance transaction. Composition
/// resolves the Account session user and calls [`Self::accept_member`]
/// with it, exactly like the retained TS `acceptMember(db, user, token)`.
pub struct PgAccountJoin {
    control: DatabasePool,
}

impl PgAccountJoin {
    pub fn new(control: DatabasePool) -> Self {
        Self { control }
    }

    /// Runs the whole `acceptMember` unit in one Control transaction and
    /// returns `{"joined": true}` on success or replay by the same user.
    pub async fn accept_member(
        &self,
        user: Option<JoinUser>,
        token: &str,
    ) -> Result<serde_json::Value, BusinessError> {
        let user = require_verified(user.as_ref())?.clone();
        let token_hash = hash_token(token);
        PgUnitOfWork::new(self.control.clone())
            .run(TransactionOptions::default(), move |connection| {
                let user = user.clone();
                let token_hash = token_hash.clone();
                Box::pin(async move {
                    if !connection.is_in_transaction() {
                        return Err(unavailable().into());
                    }
                    let now = now_ms();
                    let row = sqlx::query(SQL_INVITATION_BY_TOKEN)
                        .bind(&token_hash)
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    let Some(row) = row else {
                        return Err(invite_unavailable().into());
                    };
                    let invitation_id: String = col(&row, "id")?;
                    let invited_email: String = col(&row, "email")?;
                    let branch_id: String = col(&row, "branch_id")?;
                    let invited_by: String = col(&row, "invited_by")?;
                    let expires_at: i64 = col(&row, "expires_at")?;
                    let accepted_user_id: Option<String> = col(&row, "accepted_user_id")?;
                    let revoked_at: Option<i64> = col(&row, "revoked_at")?;
                    let role: String = col(&row, "role")?;
                    let email = user.email.to_lowercase();
                    if invited_email != email || revoked_at.is_some() || expires_at <= now {
                        return Err(invite_unavailable().into());
                    }
                    if let Some(accepted) = accepted_user_id {
                        if accepted != user.id {
                            return Err(invite_used().into());
                        }
                        let assignment_id = format!("beta-assignment-{}", user.id);
                        let present = sqlx::query(SQL_ACCEPTED_ASSIGNMENT)
                            .bind(&assignment_id)
                            .bind(&user.id)
                            .bind(now)
                            .fetch_optional(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?;
                        if present.is_none() {
                            return Err(access_revoked().into());
                        }
                        return Ok(serde_json::json!({"joined": true}));
                    }
                    let company_id: Option<String> = sqlx::query_scalar(SQL_BRANCH_COMPANY)
                        .bind(&branch_id)
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    let Some(company_id) = company_id else {
                        return Err(branch_unavailable().into());
                    };
                    let payload: Option<serde_json::Value> =
                        sqlx::query_scalar(SQL_REVIEWED_INVITATION)
                            .bind(&company_id)
                            .bind(&invitation_id)
                            .fetch_optional(&mut *connection)
                            .await
                            .map_err(|_| unavailable())?;
                    let Some(payload) = payload else {
                        return Err(review_required().into());
                    };
                    let reviewed = reviewed_payload(&payload).ok_or_else(internal_error)?;
                    let it_valid_until = if role == "it_admin" {
                        match reviewed
                            .grants
                            .iter()
                            .find(|grant| grant.role_id == "it_admin")
                        {
                            Some(grant) => Some(grant.valid_until),
                            None => return Err(internal_error().into()),
                        }
                    } else {
                        None
                    };
                    // The TS batch (`team.ts:182-209`) under a savepoint so
                    // a failed batch can roll back and recheck the durable
                    // accepted user, like the TS catch block.
                    let key = format!("accept-{invitation_id}");
                    let person_id = format!("person-{}", user.id);
                    let department_id = format!("department-{branch_id}");
                    let assignment_id = format!("beta-assignment-{}", user.id);
                    // TS mints a fresh UUID here (`identifiers.next()`); the
                    // audit id value is not contractual, and the batch runs
                    // at most once per invitation, so a key-derived id is
                    // unique per acceptance without a random source.
                    let audit_id = format!("{key}-audit");
                    let first_valid_until = reviewed.grants[0].valid_until;
                    sqlx::query("SAVEPOINT accept_member_batch")
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    let batch = async {
                        let inviter_ok: Option<bool> = sqlx::query_scalar(SQL_GUARD_INVITER)
                            .bind(&invited_by)
                            .bind(&company_id)
                            .bind(now)
                            .bind(now)
                            .fetch_one(&mut *connection)
                            .await
                            .map_err(|_| ())?;
                        if inviter_ok != Some(true) {
                            return Err(());
                        }
                        let invitation_ok: Option<bool> = sqlx::query_scalar(SQL_GUARD_INVITATION)
                            .bind(&invitation_id)
                            .bind(&email)
                            .bind(now)
                            .fetch_one(&mut *connection)
                            .await
                            .map_err(|_| ())?;
                        if invitation_ok != Some(true) {
                            return Err(());
                        }
                        let capacity_ok: Option<bool> = sqlx::query_scalar(SQL_GUARD_CAPACITY)
                            .bind(&company_id)
                            .bind(&company_id)
                            .fetch_one(&mut *connection)
                            .await
                            .map_err(|_| ())?;
                        if capacity_ok != Some(true) {
                            return Err(());
                        }
                        let parent_ok: Option<bool> = sqlx::query_scalar(SQL_GUARD_REVIEWED_PARENT)
                            .bind(&reviewed.parent_id)
                            .bind(now)
                            .bind(&user.id)
                            .bind(&company_id)
                            .bind(now)
                            .fetch_one(&mut *connection)
                            .await
                            .map_err(|_| ())?;
                        if parent_ok != Some(true) {
                            return Err(());
                        }
                        for grant in &reviewed.grants {
                            let role_ok: Option<bool> = sqlx::query_scalar(SQL_GUARD_REVIEWED_ROLE)
                                .bind(&grant.role_id)
                                .bind(&company_id)
                                .bind(grant.expected_role_revision)
                                .fetch_one(&mut *connection)
                                .await
                                .map_err(|_| ())?;
                            if role_ok != Some(true) {
                                return Err(());
                            }
                        }
                        sqlx::query(SQL_MEMBERSHIP_INSERT)
                            .bind(&user.id)
                            .bind(&invitation_id)
                            .bind(now)
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| ())?;
                        sqlx::query(SQL_PERSON_INSERT)
                            .bind(&person_id)
                            .bind(&user.id)
                            .bind(&company_id)
                            .bind(&user.name)
                            .bind(&user.email)
                            .bind(&user.id)
                            .bind(now)
                            .bind(now)
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| ())?;
                        sqlx::query(SQL_EMPLOYEE_INSERT)
                            .bind(format!("employee-{}", user.id))
                            .bind(&user.id)
                            .bind(&company_id)
                            .bind(&branch_id)
                            .bind(&department_id)
                            .bind(&user.name)
                            .bind(now)
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| ())?;
                        sqlx::query(SQL_ENGAGEMENT_INSERT)
                            .bind(format!("engagement-{}", user.id))
                            .bind(&person_id)
                            .bind(&company_id)
                            .bind(&branch_id)
                            .bind(&department_id)
                            .bind(&user.id)
                            .bind(now)
                            .bind(now)
                            .bind(format!("level-{company_id}"))
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| ())?;
                        sqlx::query(SQL_ASSIGNMENT_INSERT)
                            .bind(&assignment_id)
                            .bind(&user.id)
                            .bind("employee")
                            .bind(&company_id)
                            .bind(&branch_id)
                            .bind(now)
                            .bind(first_valid_until)
                            .bind("branch")
                            .bind(&branch_id)
                            .bind(&reviewed.parent_id)
                            .bind("manual")
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| ())?;
                        if let Some(it_valid_until) = it_valid_until {
                            sqlx::query(SQL_IT_ASSIGNMENT_INSERT)
                                .bind(format!("beta-it-{invitation_id}"))
                                .bind(&user.id)
                                .bind(&company_id)
                                .bind(now)
                                .bind(it_valid_until)
                                .bind(&reviewed.parent_id)
                                .execute(&mut *connection)
                                .await
                                .map_err(|_| ())?;
                        }
                        sqlx::query(SQL_INVITATION_ACCEPT)
                            .bind(&user.id)
                            .bind(now)
                            .bind(&invitation_id)
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| ())?;
                        sqlx::query(SQL_ACCEPTANCE_AUDIT)
                            .bind(&audit_id)
                            .bind(&key)
                            .bind(&user.id)
                            .bind(&assignment_id)
                            .bind(&user.id)
                            .bind(now)
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| ())?;
                        sqlx::query(SQL_CLEAR_ASSERTIONS)
                            .bind(&key)
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| ())?;
                        Ok(())
                    }
                    .await;
                    match batch {
                        Ok(()) => {
                            sqlx::query("RELEASE SAVEPOINT accept_member_batch")
                                .execute(&mut *connection)
                                .await
                                .map_err(|_| unavailable())?;
                            Ok(serde_json::json!({"joined": true}))
                        }
                        Err(()) => {
                            sqlx::query("ROLLBACK TO SAVEPOINT accept_member_batch")
                                .execute(&mut *connection)
                                .await
                                .map_err(|_| unavailable())?;
                            sqlx::query("RELEASE SAVEPOINT accept_member_batch")
                                .execute(&mut *connection)
                                .await
                                .map_err(|_| unavailable())?;
                            let accepted: Option<Option<String>> =
                                sqlx::query_scalar(SQL_ACCEPTED_USER)
                                    .bind(&invitation_id)
                                    .fetch_optional(&mut *connection)
                                    .await
                                    .map_err(|_| unavailable())?;
                            if accepted.flatten().as_deref() == Some(user.id.as_str()) {
                                Ok(serde_json::json!({"joined": true}))
                            } else {
                                Err(invite_changed().into())
                            }
                        }
                    }
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })
    }
}

/// Byte-identical to the retired `holdingBindingBySlug` statement
/// (native lane 33 `BY_SLUG_SQL`, `$n` form).
const SQL_HOLDING_BY_SLUG: &str =
    "SELECT holding_id, slug, display_name FROM holding_bindings WHERE slug=$1 AND status='active'";

/// TS `holdingBindingBySlug` threw `HOLDING_NOT_FOUND`, which
/// `errorResponse` maps to this exact envelope.
fn workspace_not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Workspace not found.")
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

/// Scope projection mirroring native lane 33 `select_one`: in-scope rows
/// only, smallest `(holding_id, slug)` wins.
fn slug_holding_id(rows: &[(String, String, String)], scope: &[String]) -> Option<String> {
    rows.iter()
        .filter(|(id, _, _)| scope.iter().any(|candidate| candidate == id))
        .min_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)))
        .map(|(id, _, _)| id.clone())
}

fn join_user(session: &AccountSession) -> JoinUser {
    JoinUser {
        id: session.user.id.clone(),
        name: session.user.name.clone(),
        email: session.user.email.clone(),
        email_verified: session.user.email_verified,
    }
}

/// Composition `AccountJoinBackend` over the Control pool: header
/// session resolution, verified gate, Holding binding by slug, then the
/// [`PgAccountJoin`] acceptance transaction. Mirrors the retired TS
/// route order (`sessionFromRequest` → `requireVerified` →
/// `holdingBindingBySlug` → `acceptMember`) and the cookie-verifying
/// Account ports (Account-audience session proof in its own Control
/// unit, persistence faults as `ACCOUNT_JOIN_UNAVAILABLE`).
pub struct PgAccountJoinBackend {
    control: DatabasePool,
    policy: Arc<AccountPolicy>,
    holdings: Arc<ConfiguredHoldingRegistry>,
    clock: Arc<dyn Clock + Send + Sync>,
    join: PgAccountJoin,
}

impl PgAccountJoinBackend {
    pub fn new(
        control: DatabasePool,
        policy: Arc<AccountPolicy>,
        holdings: Arc<ConfiguredHoldingRegistry>,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self {
            join: PgAccountJoin::new(control.clone()),
            control,
            policy,
            holdings,
            clock,
        }
    }

    async fn resolve_user(&self, headers: &HeaderMap) -> Result<Option<JoinUser>, BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Account) {
            return Err(not_found());
        }
        let proof: DeviceProof = inbound.into_proof();
        let now = self.clock.now().get();
        let environment = self.policy.environment.clone();
        let holdings = self.holdings.clone();
        let session = PgUnitOfWork::new(self.control.clone())
            .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                Box::pin(async move {
                    verify_session_in_transaction(
                        &mut *connection,
                        &proof,
                        &RequestAudience::Account,
                        &environment,
                        now,
                        &holdings,
                    )
                    .await
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })?;
        Ok(session.as_ref().map(join_user))
    }

    async fn require_holding(&self, slug: &str) -> Result<String, BusinessError> {
        let scope: Vec<String> = self
            .holdings
            .configured()
            .map(|entry| entry.holding_id.as_str().to_owned())
            .collect();
        let slug = slug.to_owned();
        let rows: Vec<(String, String, String)> = PgUnitOfWork::new(self.control.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let slug = slug.clone();
                Box::pin(async move {
                    let rows: Vec<(String, String, String)> = sqlx::query_as(SQL_HOLDING_BY_SLUG)
                        .bind(&slug)
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    Ok(rows)
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })?;
        slug_holding_id(&rows, &scope).ok_or_else(workspace_not_found)
    }
}

impl AccountJoinBackend for PgAccountJoinBackend {
    fn execute<'a>(
        &'a self,
        request: AccountJoinRequest<'a>,
    ) -> AccountEntryFuture<'a, serde_json::Value> {
        Box::pin(async move {
            let user = self.resolve_user(request.headers).await?;
            require_verified(user.as_ref())?;
            // TS used the binding id to select the Holding write pool;
            // the Rust acceptance unit runs on the Control pool, so the
            // id is resolved for parity and discarded.
            let _holding_id = self.require_holding(&request.holding).await?;
            self.join.accept_member(user, &request.token).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::control_read_plan::{
        SQL_BETA_ACCEPTED_ASSIGNMENT, SQL_BETA_INVITER_GUARD, SQL_BETA_REVIEWED_INVITATION,
        SQL_BETA_REVIEWED_PARENT_GUARD, SQL_BETA_REVIEWED_ROLE_GUARD,
    };
    use crate::adapters::identity_write_generated::generated_sql;

    /// Converts a `?`-marker native literal to its `$n` form, the same
    /// rendering the caller runtime performs before execution.
    fn pg(sql: &str) -> String {
        let mut out = String::with_capacity(sql.len());
        let mut index = 0;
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

    fn user(verified: bool) -> JoinUser {
        JoinUser {
            id: "user-1".into(),
            name: "Ada".into(),
            email: "Ada@Example.test".into(),
            email_verified: verified,
        }
    }

    #[test]
    fn join_verified_gate_matches_onboarding_ts() {
        let missing = require_verified(None).unwrap_err();
        assert_eq!(missing.kind, FailureKind::Unauthenticated);
        assert_eq!(missing.code, "UNAUTHENTICATED");
        assert_eq!(missing.message, "Sign in to continue.");
        let unverified = require_verified(Some(&user(false))).unwrap_err();
        assert_eq!(unverified.kind, FailureKind::Forbidden);
        assert_eq!(unverified.code, "VERIFY_EMAIL");
        assert_eq!(
            unverified.message,
            "Verify your email before joining or creating a company."
        );
        assert_eq!(
            require_verified(Some(&user(true))).map(|u| u.id.as_str()),
            Ok("user-1")
        );
    }

    #[test]
    fn join_token_hash_is_lowercase_sha256_hex() {
        assert_eq!(
            hash_token("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            hash_token(""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn join_accept_errors_match_team_ts() {
        let cases = [
            (
                invite_unavailable(),
                FailureKind::NotFound,
                "INVITE_UNAVAILABLE",
                "Sign in with the verified email that was invited, or request a new invitation.",
            ),
            (
                invite_used(),
                FailureKind::Conflict,
                "INVITE_USED",
                "Invitation already used.",
            ),
            (
                access_revoked(),
                FailureKind::Forbidden,
                "ACCESS_REVOKED",
                "This company access was revoked. Ask the owner for a new invitation.",
            ),
            (
                branch_unavailable(),
                FailureKind::Conflict,
                "BRANCH_UNAVAILABLE",
                "Branch unavailable.",
            ),
            (
                review_required(),
                FailureKind::Conflict,
                "INVITATION_REVIEW_REQUIRED",
                "An independent administrator must approve the initial grants before joining.",
            ),
            (
                invite_changed(),
                FailureKind::Conflict,
                "INVITE_CHANGED",
                "The invitation or company access changed. Request a new invitation.",
            ),
        ];
        for (error, kind, code, message) in cases {
            assert_eq!(error.kind, kind, "{code}");
            assert_eq!(error.code, code);
            assert_eq!(error.message, message);
        }
    }

    #[test]
    fn join_sql_matches_native_kinds_byte_for_byte() {
        // Identity-access control-read kinds.
        assert_eq!(SQL_ACCEPTED_ASSIGNMENT, pg(SQL_BETA_ACCEPTED_ASSIGNMENT));
        assert_eq!(SQL_REVIEWED_INVITATION, pg(SQL_BETA_REVIEWED_INVITATION));
        assert_eq!(SQL_GUARD_INVITER, pg(SQL_BETA_INVITER_GUARD));
        assert_eq!(
            SQL_GUARD_REVIEWED_PARENT,
            format!("SELECT {}", pg(SQL_BETA_REVIEWED_PARENT_GUARD))
        );
        assert_eq!(SQL_GUARD_REVIEWED_ROLE, pg(SQL_BETA_REVIEWED_ROLE_GUARD));
        // Identity write kinds.
        assert_eq!(
            SQL_ASSIGNMENT_INSERT,
            pg(generated_sql("w_784b5464460c").expect("assignment kind"))
        );
        assert_eq!(
            SQL_IT_ASSIGNMENT_INSERT,
            pg(generated_sql("w_ca99a9314958").expect("it assignment kind"))
        );
        // manage-erpx owner reads/guards/writes and organization branch read.
        assert_eq!(
            SQL_INVITATION_BY_TOKEN,
            "SELECT * FROM beta_team_invitations WHERE token_hash=$1"
        );
        assert_eq!(
            SQL_ACCEPTED_USER,
            "SELECT accepted_user_id FROM beta_team_invitations WHERE id=$1"
        );
        assert_eq!(
            SQL_GUARD_INVITATION,
            "EXISTS(SELECT 1 FROM beta_team_invitations WHERE id=$1 AND email=$2 AND accepted_user_id IS NULL AND revoked_at IS NULL AND expires_at>$3)"
        );
        assert_eq!(
            SQL_GUARD_CAPACITY,
            "(SELECT count(*) FROM beta_members m JOIN hr_people p ON p.user_id=m.user_id WHERE p.company_id=$1)<(SELECT\tmember_limit FROM beta_policy WHERE company_id=$2)"
        );
        assert_eq!(
            SQL_BRANCH_COMPANY,
            "SELECT company_id FROM organization_nodes WHERE id=$1 AND kind='branch' AND status='active'"
        );
        assert_eq!(
            SQL_MEMBERSHIP_INSERT,
            "INSERT INTO beta_members(user_id,invitation_id,joined_at) VALUES($1,$2,$3) ON CONFLICT DO NOTHING"
        );
        assert_eq!(
            SQL_INVITATION_ACCEPT,
            "UPDATE beta_team_invitations SET accepted_user_id=$1,accepted_at=$2 WHERE id=$3"
        );
        // Collaboration people facts, workflow audit and assertion clear.
        assert_eq!(
            SQL_PERSON_INSERT,
            "INSERT INTO hr_people(id,user_id,company_id,legal_name,email,country_code,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,'TH',$6,$7,$8) ON CONFLICT DO NOTHING"
        );
        assert_eq!(
            SQL_EMPLOYEE_INSERT,
            "INSERT INTO employees(id,user_id,company_id,branch_id,department_id,display_name,created_at) VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT DO NOTHING"
        );
        assert_eq!(
            SQL_ENGAGEMENT_INSERT,
            "INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at,level_id) VALUES($1,$2,$3,$4,$5,'employee','salaried','active',to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'),'Team member','THB',$6,$7,$8,$9) ON CONFLICT DO NOTHING"
        );
        assert_eq!(
            SQL_ACCEPTANCE_AUDIT,
            "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at) VALUES($1,$2,$3,$4,'beta.member.join','beta_member',$5,1,'Verified invitation acceptance',$6)"
        );
        assert_eq!(
            SQL_CLEAR_ASSERTIONS,
            "DELETE FROM command_assertions WHERE command_id=$1"
        );
    }

    #[test]
    fn join_reviewed_payload_parses_value_and_json_string() {
        let value = serde_json::json!({
            "parentId": "parent-1",
            "grants": [
                {"roleId": "employee", "expectedRoleRevision": 1, "scopeKind": "branch", "scopeNodeId": "branch-1", "validUntil": 1000},
                {"roleId": "it_admin", "expectedRoleRevision": 2, "scopeKind": "holding", "scopeNodeId": null, "validUntil": 2000}
            ]
        });
        let expected = ReviewedInvitation {
            parent_id: "parent-1".into(),
            grants: vec![
                ReviewedGrant {
                    role_id: "employee".into(),
                    expected_role_revision: 1,
                    valid_until: 1000,
                },
                ReviewedGrant {
                    role_id: "it_admin".into(),
                    expected_role_revision: 2,
                    valid_until: 2000,
                },
            ],
        };
        assert_eq!(reviewed_payload(&value), Some(expected.clone()));
        let text = serde_json::Value::String(value.to_string());
        assert_eq!(reviewed_payload(&text), Some(expected));
        assert_eq!(
            reviewed_payload(&serde_json::json!({"parentId": "p", "grants": []})),
            None
        );
        assert_eq!(
            reviewed_payload(&serde_json::json!({"grants": [{"roleId": "employee"}]})),
            None
        );
        assert_eq!(reviewed_payload(&serde_json::json!(null)), None);
    }

    #[test]
    fn join_backend_slug_scope_matches_lane33_select_one() {
        assert_eq!(
            SQL_HOLDING_BY_SLUG,
            "SELECT holding_id, slug, display_name FROM holding_bindings WHERE slug=$1 AND status='active'"
        );
        let rows: Vec<(String, String, String)> = vec![
            ("h003".into(), "c".into(), "C".into()),
            ("h002".into(), "b".into(), "B".into()),
            ("h001".into(), "a".into(), "A".into()),
        ];
        assert_eq!(
            slug_holding_id(&rows, &["h001".into(), "h002".into()]).as_deref(),
            Some("h001")
        );
        assert_eq!(
            slug_holding_id(&rows, &["h003".into()]).as_deref(),
            Some("h003")
        );
        assert_eq!(slug_holding_id(&rows, &[]), None);
        assert_eq!(slug_holding_id(&[], &["h001".into()]), None);
    }

    #[test]
    fn join_backend_slug_miss_is_workspace_not_found() {
        let error = workspace_not_found();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "NOT_FOUND");
        assert_eq!(error.message, "Workspace not found.");
        let missing = not_found();
        assert_eq!(missing.kind, FailureKind::NotFound);
        assert_eq!(missing.code, "NOT_FOUND");
        assert_eq!(missing.message, "Not found.");
    }

    #[test]
    fn join_backend_user_mapping_preserves_verified_flag() {
        use crate::domain::account_auth::AccountUser;
        let session = AccountSession {
            id: "s1".into(),
            user: AccountUser {
                id: "user-1".into(),
                name: "Ada".into(),
                email: "Ada@Example.test".into(),
                email_verified: true,
                image: None,
            },
            authenticated_at: 1,
            expires_at: 2,
        };
        let mapped = join_user(&session);
        assert_eq!(
            mapped,
            JoinUser {
                id: "user-1".into(),
                name: "Ada".into(),
                email: "Ada@Example.test".into(),
                email_verified: true,
            }
        );
        assert_eq!(
            require_verified(Some(&mapped)).map(|user| user.id.as_str()),
            Ok("user-1")
        );
    }
}
