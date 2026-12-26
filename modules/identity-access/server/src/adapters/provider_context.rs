//! Native Platform provider-context read/select command.
//!
//! The retired TypeScript store opened a serializable Control transaction,
//! held `session`/`admin_provider_contexts` locks and then delegated its write
//! to the identity owner-write route over HTTP. That second transaction waited
//! on the caller's own locks and surfaced as `IDENTITY_OWNER_WRITE_UNAVAILABLE`.
//! This module owns the complete unit instead: session authority, the source
//! locks, the eligible Platform assignment/role/authority snapshot, receipt
//! replay, the CAS selection write, the saved preference, audit evidence, the
//! deferred-constraint flush and the post-effect re-snapshot.
//!
//! Composition owns only the transaction boundary through
//! [`ProviderContextPort`]. No SQL, transaction, plan reply or payload overlay
//! remains in TypeScript.

use crate::adapters::private_session_preferences_http::{
    SessionPreferenceActor, assert_session_preference_authority,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode,
    body::to_bytes,
    header,
    routing::get,
    serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use hex::encode;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_SESSION: HeaderName = HeaderName::from_static("x-erpx-context-session");
const PREFERENCE_AUDIENCE: HeaderName = HeaderName::from_static("x-erpx-preference-audience");
const PREFERENCE_HOST: HeaderName = HeaderName::from_static("x-erpx-preference-host");
const ASSIGNMENT_COOKIE: HeaderName = HeaderName::from_static("x-erpx-assignment-platform");
const REMEMBER: HeaderName = HeaderName::from_static("x-erpx-provider-remember");
const ORIGIN: HeaderName = HeaderName::from_static("origin");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");
const BODY_LIMIT: usize = 4096;

/// The caller's already authenticated session identity. The owner re-verifies
/// its authority inside the same transaction and never reads a cookie itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderContextActor {
    pub user_id: String,
    pub session_id: String,
    pub audience: Option<String>,
    pub selected_cookie: Option<String>,
    pub remember: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProviderContextChoice {
    pub id: String,
    pub label: String,
    pub version: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProviderContextSeed {
    pub account_key: String,
    pub context_key: String,
    pub selected_id: String,
    pub revision: i64,
    pub choices: Vec<ProviderContextChoice>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProviderContextSelection {
    pub account_key: String,
    pub expected_context: String,
    pub expected_revision: i64,
    pub assignment_id: String,
    pub choice_version: String,
}

/// Captured selection for one seed choice, mirroring TS
/// `providerContextSelection` in
/// `modules/identity-access/ui/src/lib/provider-context.ts`: the account
/// and context keys and the expected revision come from the seed, and the
/// choice version from the matching choice. A missing choice is a stale
/// capture, reported as `PROVIDER_CONTEXT_CHANGED`. Composition adapters
/// for the Account switcher backend build their select input here instead
/// of re-deriving it from the seed fields.
pub fn provider_context_selection(
    seed: &ProviderContextSeed,
    assignment_id: &str,
) -> Result<ProviderContextSelection, BusinessError> {
    seed.choices
        .iter()
        .find(|choice| choice.id == assignment_id)
        .map(|choice| ProviderContextSelection {
            account_key: seed.account_key.clone(),
            expected_context: seed.context_key.clone(),
            expected_revision: seed.revision,
            assignment_id: assignment_id.to_owned(),
            choice_version: choice.version.clone(),
        })
        .ok_or_else(|| {
            BusinessError::new(
                FailureKind::Conflict,
                "PROVIDER_CONTEXT_CHANGED",
                "This Platform role is unavailable.",
            )
        })
}

pub type ProviderContextFuture<'a> =
    Pin<Box<dyn Future<Output = Result<ProviderContextSeed, BusinessError>> + Send + 'a>>;

/// Composition-owned transaction boundary. The owner never opens, commits or
/// retries a transaction; it executes its own statements on the caller's
/// already-open serializable Control unit.
pub trait ProviderContextPort: Send + Sync {
    fn read<'a>(&'a self, actor: ProviderContextActor) -> ProviderContextFuture<'a>;
    fn select<'a>(
        &'a self,
        actor: ProviderContextActor,
        input: ProviderContextSelection,
        key: String,
    ) -> ProviderContextFuture<'a>;
}

pub struct ProviderContextTarget {
    pub host: String,
    pub holding_slug: String,
    pub port: Arc<dyn ProviderContextPort>,
}

struct ProviderContextState {
    targets: BTreeMap<(String, String), Arc<dyn ProviderContextPort>>,
}

fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PROVIDER_CONTEXT_CHANGED",
        "Your account or Platform role changed. Reload Administration before choosing a role.",
    )
}

fn authority_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PLATFORM_AUTHORITY_REQUIRED",
        "A current assigned Platform role is required to open this provider context.",
    )
}

fn session_revoked() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "SESSION_REVOKED",
        "Sign in again to Administration.",
    )
}

fn idempotency_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This request key belongs to another captured selection.",
    )
}

fn p(_error: sqlx::Error) -> BusinessError {
    persistence()
}

fn persistence() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PROVIDER_CONTEXT_PERSISTENCE",
        "The Platform role selection could not be completed.",
    )
}

fn malformed() -> BusinessError {
    BusinessError::invalid(
        "PROVIDER_CONTEXT_REQUEST_INVALID",
        "Use one bounded Platform role request.",
    )
}

fn digest(value: &Value) -> String {
    let mut hash = Sha256::new();
    hash.update(serde_json::to_vec(value).unwrap_or_default());
    encode(hash.finalize())
}

/// Same lock order as the retired TypeScript store. `session` EXCLUSIVE is
/// first because a normal family deletion locks session rows before cascading
/// into the context relation.
async fn leases(c: &mut PgConnection) -> Result<(), BusinessError> {
    for statement in [
        "SET LOCAL lock_timeout='10s'",
        "LOCK TABLE session IN EXCLUSIVE MODE",
        "LOCK TABLE admin_provider_contexts,iam_receipts,iam_audit IN SHARE ROW EXCLUSIVE MODE",
        "LOCK TABLE \"user\",session,sso_session_bindings,platform_assignments,iam_roles,iam_role_revisions,iam_members,iam_identities,iam_connections,iam_revoked_sessions,iam_emergency_sessions,account_workspace_preferences IN SHARE MODE",
    ] {
        sqlx::query(statement).execute(&mut *c).await.map_err(p)?;
    }
    Ok(())
}

async fn session_current(
    c: &mut PgConnection,
    actor: &ProviderContextActor,
    now: i64,
) -> Result<(), BusinessError> {
    let preference_actor = SessionPreferenceActor {
        user_id: actor.user_id.clone(),
        session_id: actor.session_id.clone(),
        audience: actor.audience.clone(),
        environment: None,
        verified_recipient: false,
        email: None,
    };
    assert_session_preference_authority(c, &preference_actor, now).await?;
    let revoked: Option<i32> = sqlx::query_scalar(
        "SELECT 1 FROM iam_revoked_sessions revocation \
         WHERE revocation.company_id='platform' AND revocation.user_id=$1 \
         AND revocation.session_id IN($2,(SELECT parent_session_id FROM sso_session_bindings WHERE session_id=$2))",
    )
    .bind(&actor.user_id)
    .bind(&actor.session_id)
    .fetch_optional(&mut *c)
    .await
    .map_err(p)?;
    if revoked.is_some() {
        return Err(session_revoked());
    }
    Ok(())
}

#[derive(Clone)]
struct Selected {
    user_id: String,
    assignment_id: String,
    revision: i64,
}

async fn snapshot(
    c: &mut PgConnection,
    actor: &ProviderContextActor,
    now: i64,
) -> Result<ProviderContextSeed, BusinessError> {
    session_current(c, actor, now).await?;
    let assignments = sqlx::query(
        "SELECT assignment.id,assignment.role,assignment.version \
         FROM platform_assignments assignment \
         WHERE assignment.user_id=$1 \
         AND iam_assignment_active(assignment.id,$2) \
         AND iam_principal_active(assignment.user_id,'platform',$2) \
         ORDER BY assignment.valid_until,assignment.id",
    )
    .bind(&actor.user_id)
    .bind(now)
    .fetch_all(&mut *c)
    .await
    .map_err(p)?;
    let mut choices = Vec::new();
    for assignment in assignments {
        let id: String = assignment.try_get("id").map_err(p)?;
        if id.is_empty() || id.chars().count() > 128 {
            continue;
        }
        let role_id: String = assignment.try_get("role").map_err(p)?;
        let assignment_version: i64 = assignment.try_get("version").map_err(p)?;
        let role = sqlx::query(
            "SELECT r.name,r.published_revision,v.permissions_json,v.grantable_json,v.scopes_json \
             FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id \
             AND v.role_id=r.id AND v.revision=r.published_revision \
             WHERE r.company_id IN ('*','platform') AND r.id=$1 AND r.status='active' \
             ORDER BY (r.company_id='platform') DESC LIMIT 1",
        )
        .bind(&role_id)
        .fetch_optional(&mut *c)
        .await
        .map_err(p)?;
        let Some(role) = role else { continue };
        let scopes_value: Value = role.try_get("scopes_json").map_err(p)?;
        if !scopes_value
            .as_array()
            .is_some_and(|scopes| scopes.iter().any(|scope| scope == "platform"))
        {
            continue;
        }
        let label: String = role.try_get("name").map_err(p)?;
        let role_revision = i64::from(role.try_get::<i32, _>("published_revision").map_err(p)?);
        let permissions: Value = role.try_get("permissions_json").map_err(p)?;
        let grantable: Value = role.try_get("grantable_json").map_err(p)?;
        let member = sqlx::query(
            "SELECT m.status member_status,m.login_policy,m.version identity_version, \
             m.principal_id,m.person_id, \
             i.enabled identity_enabled,i.observed_at identity_observed_at, \
             c.status connection_status \
             FROM iam_members m \
             LEFT JOIN iam_identities i ON i.id=m.identity_id AND i.company_id=m.company_id AND i.user_id=m.user_id \
             LEFT JOIN iam_connections c ON c.id=m.connection_id AND c.company_id=m.company_id \
             WHERE m.company_id='platform' AND m.user_id=$1",
        )
        .bind(&actor.user_id)
        .fetch_optional(&mut *c)
        .await
        .map_err(p)?;
        let (
            member_status,
            login_policy,
            identity_version,
            principal_id,
            member_person_id,
            identity_enabled,
            identity_observed_at,
            connection_status,
        ) = match &member {
            Some(row) => (
                row.try_get::<Option<String>, _>("member_status")
                    .ok()
                    .flatten(),
                row.try_get::<Option<String>, _>("login_policy")
                    .ok()
                    .flatten(),
                row.try_get::<Option<i32>, _>("identity_version")
                    .ok()
                    .flatten()
                    .map(i64::from),
                row.try_get::<Option<String>, _>("principal_id")
                    .ok()
                    .flatten(),
                row.try_get::<Option<String>, _>("member_person_id")
                    .ok()
                    .flatten(),
                row.try_get::<Option<bool>, _>("identity_enabled")
                    .ok()
                    .flatten(),
                row.try_get::<Option<i64>, _>("identity_observed_at")
                    .ok()
                    .flatten(),
                row.try_get::<Option<String>, _>("connection_status")
                    .ok()
                    .flatten(),
            ),
            None => (None, None, None, None, None, None, None, None),
        };
        let emergency: Option<i64> = sqlx::query_scalar(
            "SELECT expires_at FROM iam_emergency_sessions \
             WHERE company_id='platform' AND user_id=$1 AND session_id=$2",
        )
        .bind(&actor.user_id)
        .bind(&actor.session_id)
        .fetch_optional(&mut *c)
        .await
        .map_err(p)?;
        let fresh_until = if login_policy.as_deref() == Some("directory") {
            identity_observed_at.map(|observed| observed + 300_000)
        } else {
            None
        };
        let authority = json!({
            "assignment": {"id": id, "role": role_id, "version": assignment_version},
            "role": {"name": label, "revision": role_revision, "permissions": permissions,
                     "grantable": grantable, "scopes": scopes_value},
            "identityVersion": identity_version.unwrap_or(0),
            "principalId": principal_id.unwrap_or_else(|| format!("local:{}", actor.user_id)),
            "personId": member_person_id,
            "memberStatus": member_status,
            "loginPolicy": login_policy,
            "identityEnabled": identity_enabled,
            "identityObservedAt": identity_observed_at,
            "connectionStatus": connection_status,
            "freshUntil": fresh_until,
            "emergencyUntil": emergency,
        });
        choices.push(ProviderContextChoice {
            id,
            label,
            version: digest(&authority),
        });
    }
    if choices.is_empty() {
        return Err(authority_required());
    }

    let selected = sqlx::query_as::<_, (String, String, i64)>(
        "SELECT user_id,assignment_id,revision FROM admin_provider_contexts WHERE session_id=$1",
    )
    .bind(&actor.session_id)
    .fetch_optional(&mut *c)
    .await
    .map_err(p)?
    .map(|(user_id, assignment_id, revision)| Selected {
        user_id,
        assignment_id,
        revision,
    });
    if selected
        .as_ref()
        .is_some_and(|selected| selected.user_id != actor.user_id)
    {
        return Err(changed());
    }
    let preference: Option<String> = if selected.is_some() {
        None
    } else {
        sqlx::query_scalar(
            "SELECT platform_assignment_id FROM account_workspace_preferences WHERE user_id=$1",
        )
        .bind(&actor.user_id)
        .fetch_optional(&mut *c)
        .await
        .map_err(p)?
        .flatten()
    };
    let selected_id = selected
        .as_ref()
        .map(|row| row.assignment_id.clone())
        .into_iter()
        .chain(actor.selected_cookie.clone())
        .chain(preference)
        .find(|candidate| choices.iter().any(|choice| &choice.id == candidate))
        .unwrap_or_else(|| choices[0].id.clone());
    let revision = selected.as_ref().map(|row| row.revision).unwrap_or(0);
    let account_key = digest(&json!([
        "provider-context-account",
        actor.user_id,
        actor.session_id
    ]));
    let context_key = digest(&json!([
        "provider-context",
        actor.user_id,
        actor.session_id,
        selected
            .as_ref()
            .map(|row| json!({"userId": row.user_id, "assignmentId": row.assignment_id, "revision": row.revision})),
        selected_id,
        choices
    ]));
    Ok(ProviderContextSeed {
        account_key,
        context_key,
        selected_id,
        revision,
        choices,
    })
}

pub async fn read_provider_context(
    c: &mut PgConnection,
    actor: &ProviderContextActor,
    now: i64,
) -> Result<ProviderContextSeed, BusinessError> {
    leases(c).await?;
    snapshot(c, actor, now).await
}

pub async fn select_provider_context(
    c: &mut PgConnection,
    actor: &ProviderContextActor,
    input: &ProviderContextSelection,
    key: &str,
    now: i64,
) -> Result<ProviderContextSeed, BusinessError> {
    leases(c).await?;
    let before = snapshot(c, actor, now).await?;
    let request_hash = digest(&json!([
        "provider.context.select",
        actor.user_id,
        actor.session_id,
        input
    ]));
    if input.account_key != before.account_key {
        return Err(changed());
    }
    let receipt =
        sqlx::query("SELECT company_id,actor_id,request_hash,result FROM iam_receipts WHERE id=$1")
            .bind(key)
            .fetch_optional(&mut *c)
            .await
            .map_err(p)?;
    if let Some(receipt) = receipt {
        let company: String = receipt.try_get("company_id").map_err(p)?;
        let actor_id: String = receipt.try_get("actor_id").map_err(p)?;
        let stored_hash: String = receipt.try_get("request_hash").map_err(p)?;
        if company != "platform" || actor_id != actor.user_id || stored_hash != request_hash {
            return Err(idempotency_conflict());
        }
        let result: Value = receipt.try_get("result").map_err(p)?;
        let receipt_seed: ProviderContextSeed =
            serde_json::from_value(result).map_err(|_| changed())?;
        if receipt_seed.context_key != before.context_key
            || receipt_seed.selected_id != input.assignment_id
            || before
                .choices
                .iter()
                .find(|choice| choice.id == input.assignment_id)
                .map(|choice| &choice.version)
                != Some(&input.choice_version)
        {
            return Err(changed());
        }
        sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
            .execute(&mut *c)
            .await
            .map_err(p)?;
        if snapshot(c, actor, now).await?.context_key != before.context_key {
            return Err(changed());
        }
        return Ok(before);
    }
    if input.expected_context != before.context_key || input.expected_revision != before.revision {
        return Err(changed());
    }
    let Some(choice) = before
        .choices
        .iter()
        .find(|choice| choice.id == input.assignment_id)
    else {
        return Err(changed());
    };
    if choice.version != input.choice_version {
        return Err(changed());
    }
    if before.revision == 0 {
        let inserted = sqlx::query(
            "INSERT INTO admin_provider_contexts(session_id,user_id,assignment_id,revision,updated_at) \
             VALUES($1,$2,$3,1,$4) ON CONFLICT(session_id) DO NOTHING RETURNING revision",
        )
        .bind(&actor.session_id)
        .bind(&actor.user_id)
        .bind(&choice.id)
        .bind(now)
        .fetch_optional(&mut *c)
        .await
        .map_err(p)?;
        if inserted.is_none() {
            return Err(changed());
        }
    } else {
        let updated = sqlx::query(
            "UPDATE admin_provider_contexts SET assignment_id=$1,revision=revision+1,updated_at=$2 \
             WHERE session_id=$3 AND user_id=$4 AND revision=$5 RETURNING revision",
        )
        .bind(&choice.id)
        .bind(now)
        .bind(&actor.session_id)
        .bind(&actor.user_id)
        .bind(before.revision)
        .fetch_optional(&mut *c)
        .await
        .map_err(p)?;
        if updated.is_none() {
            return Err(changed());
        }
    }
    if actor.remember {
        sqlx::query(
            "INSERT INTO account_workspace_preferences(user_id,platform_assignment_id,updated_at) \
             VALUES($1,$2,$3) ON CONFLICT(user_id) DO UPDATE \
             SET platform_assignment_id=excluded.platform_assignment_id,updated_at=excluded.updated_at",
        )
        .bind(&actor.user_id)
        .bind(&choice.id)
        .bind(now)
        .execute(&mut *c)
        .await
        .map_err(p)?;
    }
    let after = snapshot(c, actor, now).await?;
    if after.selected_id != choice.id
        || after.revision != before.revision + 1
        || after
            .choices
            .iter()
            .find(|row| row.id == choice.id)
            .map(|row| &row.version)
            != Some(&choice.version)
    {
        return Err(changed());
    }
    sqlx::query(
        "INSERT INTO iam_receipts(id,company_id,actor_id,request_hash,result,created_at) \
         VALUES($1,'platform',$2,$3,$4,$5) ON CONFLICT(id) DO NOTHING",
    )
    .bind(key)
    .bind(&actor.user_id)
    .bind(&request_hash)
    .bind(&serde_json::to_value(&after).map_err(|_| persistence())?)
    .bind(now)
    .execute(&mut *c)
    .await
    .map_err(p)?;
    sqlx::query(
        "INSERT INTO iam_audit(id,company_id,actor_id,assignment_id,action,target_id,evidence,created_at) \
         VALUES($1,'platform',$2,$3,'provider.context.selected',$4,$5,$6) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("provider-context:{key}"))
    .bind(&actor.user_id)
    .bind(&choice.id)
    .bind(&choice.id)
    .bind(json!({"previousAssignmentId": before.selected_id, "revision": after.revision}))
    .bind(now)
    .execute(&mut *c)
    .await
    .map_err(p)?;
    sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
        .execute(&mut *c)
        .await
        .map_err(p)?;
    if snapshot(c, actor, now).await?.context_key != after.context_key {
        return Err(changed());
    }
    Ok(after)
}

// ---------------------------------------------------------------------------
// Public browser ingress for the admin provider context.
// ---------------------------------------------------------------------------

/// Composition-owned public browser boundary. The implementation parses the
/// Account cookie, verifies the current session and delegates the owner
/// transaction. The router below owns only Host/Origin/body/key validation.
pub trait ProviderContextPublicPort: Send + Sync {
    fn read<'a>(&'a self, headers: &'a HeaderMap) -> ProviderContextFuture<'a>;
    fn select<'a>(
        &'a self,
        headers: &'a HeaderMap,
        input: ProviderContextSelection,
        key: String,
    ) -> ProviderContextFuture<'a>;
}

pub struct ProviderContextPublicTarget {
    pub host: String,
    pub origin: String,
    pub port: Arc<dyn ProviderContextPublicPort>,
}

struct ProviderContextPublicState {
    targets: BTreeMap<String, Arc<dyn ProviderContextPublicPort>>,
    origins: BTreeMap<String, String>,
}

fn public_target<'a>(
    state: &'a ProviderContextPublicState,
    headers: &HeaderMap,
) -> Result<(&'a Arc<dyn ProviderContextPublicPort>, &'a str), BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(|| BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found."))?;
    let port = state
        .targets
        .get(host)
        .ok_or_else(|| BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found."))?;
    let origin = state
        .origins
        .get(host)
        .map(String::as_str)
        .ok_or_else(|| BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found."))?;
    Ok((port, origin))
}

pub fn provider_context_public_router(
    targets: Vec<ProviderContextPublicTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    let mut origins = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.origin.is_empty()
            || configured
                .insert(target.host.clone(), target.port)
                .is_some()
        {
            return Err(BusinessError::invalid(
                "PROVIDER_CONTEXT_PUBLIC_CONFIGURATION_INVALID",
                "Use exact distinct public Host targets.",
            ));
        }
        origins.insert(target.host, target.origin);
    }
    if configured.is_empty() {
        return Err(BusinessError::invalid(
            "PROVIDER_CONTEXT_PUBLIC_CONFIGURATION_INVALID",
            "Use exact distinct public Host targets.",
        ));
    }
    Ok(Router::new()
        .route(
            "/api/v1/platform/context",
            get(public_read).post(public_select),
        )
        .with_state(Arc::new(ProviderContextPublicState {
            targets: configured,
            origins,
        })))
}

async fn public_read(
    State(state): State<Arc<ProviderContextPublicState>>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let (port, _) = public_target(&state, &headers)?;
        port.read(&headers).await
    }
    .await;
    match result {
        Ok(seed) => bounded(&seed),
        Err(error) => error_response(error),
    }
}

async fn public_select(
    State(state): State<Arc<ProviderContextPublicState>>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let (port, expected_origin) = public_target(&state, &headers)?;
        if unique_header(&headers, ORIGIN)?.filter(|value| !value.is_empty())
            != Some(expected_origin)
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Choose a Platform role from the current Administration application.",
            ));
        }
        let key = selection_key(&headers)?;
        if request.uri().query().is_some() {
            return Err(malformed());
        }
        let content_type = unique_header(&headers, header::CONTENT_TYPE)?
            .and_then(|value| value.split(';').next())
            .map(str::trim)
            .is_some_and(|value| value.eq_ignore_ascii_case("application/json"));
        if !content_type {
            return Ok(unsupported_media());
        }
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| malformed())?;
        let input: ProviderContextSelection =
            serde_json::from_slice(&bytes).map_err(|_| malformed())?;
        port.select(&headers, input, key)
            .await
            .map(|seed| bounded_with_cookie(&seed))
    }
    .await;
    match result {
        Ok(response) => response,
        Err(error) => error_response(error),
    }
}

fn unsupported_media() -> Response {
    let mut response = (
        StatusCode::UNSUPPORTED_MEDIA_TYPE,
        Json(json!({"error":{"code":"JSON_REQUIRED","message":"Submit a Platform selection as JSON."}})),
    )
        .into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

fn bounded_with_cookie(seed: &ProviderContextSeed) -> Response {
    let mut response = bounded(seed);
    if let Ok(value) = HeaderValue::from_str(&format!(
        "erpx_assignment_platform={}; Path=/; HttpOnly; SameSite=Lax; Secure; Max-Age=43200; Priority=High",
        seed.selected_id
    )) {
        response.headers_mut().insert(header::SET_COOKIE, value);
    }
    response
}

// ---------------------------------------------------------------------------
// Private Axum ingress.
// ---------------------------------------------------------------------------

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

fn unique_header(
    headers: &HeaderMap,
    name: HeaderName,
) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(malformed());
    }
    first
        .map(|value| value.to_str().map_err(|_| malformed()))
        .transpose()
}

fn status(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn error_response(error: BusinessError) -> Response {
    (
        status(error.kind),
        Json(json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn bounded(seed: &ProviderContextSeed) -> Response {
    let mut response = (StatusCode::OK, Json(json!({"data": seed}))).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

fn target<'a>(
    state: &'a ProviderContextState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a Arc<dyn ProviderContextPort>, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(|| BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found."))?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(|| BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found."))
}

fn actor(
    state: &ProviderContextState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<(ProviderContextActor, Arc<dyn ProviderContextPort>), BusinessError> {
    let port = target(state, headers, slug)?.clone();
    let public_host = unique_header(headers, PREFERENCE_HOST)?
        .filter(|value| !value.is_empty() && value.chars().count() <= 253)
        .ok_or_else(|| {
            BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the registered application origin.",
            )
        })?;
    let origin = unique_header(headers, ORIGIN)?.filter(|value| !value.is_empty());
    if let Some(origin) = origin {
        let origin_host = url::Url::parse(origin).ok().and_then(|parsed| {
            let host = parsed.host_str()?.to_owned();
            Some(match parsed.port() {
                Some(port) => format!("{host}:{port}"),
                None => host,
            })
        });
        if origin_host.as_deref() != Some(public_host) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the registered application origin.",
            ));
        }
    }
    let user_id = unique_header(headers, CONTEXT_USER)?
        .filter(|value| !value.is_empty() && value.chars().count() <= 200)
        .ok_or_else(|| {
            BusinessError::new(
                FailureKind::Unauthenticated,
                "SIGN_IN_REQUIRED",
                "Sign in to Administration.",
            )
        })?;
    let session_id = unique_header(headers, CONTEXT_SESSION)?
        .filter(|value| !value.is_empty() && value.chars().count() <= 200)
        .ok_or_else(session_revoked)?;
    let audience = match unique_header(headers, PREFERENCE_AUDIENCE)? {
        Some(value) if value.is_empty() || value.chars().count() > 128 => return Err(malformed()),
        Some(value) => Some(value.to_owned()),
        None => None,
    };
    let selected_cookie = unique_header(headers, ASSIGNMENT_COOKIE)?
        .filter(|value| !value.is_empty() && value.chars().count() <= 128)
        .map(str::to_owned);
    let remember = unique_header(headers, REMEMBER)?.is_some_and(|value| value == "1");
    Ok((
        ProviderContextActor {
            user_id: user_id.to_owned(),
            session_id: session_id.to_owned(),
            audience,
            selected_cookie,
            remember,
        },
        port,
    ))
}

fn selection_key(headers: &HeaderMap) -> Result<String, BusinessError> {
    let key = unique_header(headers, KEY_HEADER)?
        .filter(|value| {
            (8..=128).contains(&value.chars().count())
                && value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b':' | b'-'))
        })
        .ok_or_else(|| {
            BusinessError::invalid(
                "IDEMPOTENCY_KEY_REQUIRED",
                "Use a captured request key for this selection.",
            )
        })?;
    Ok(key.to_owned())
}

pub fn provider_context_router(
    targets: Vec<ProviderContextTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || configured
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    target.port,
                )
                .is_some()
        {
            return Err(BusinessError::invalid(
                "PROVIDER_CONTEXT_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    if configured.is_empty() {
        return Err(BusinessError::invalid(
            "PROVIDER_CONTEXT_CONFIGURATION_INVALID",
            "Use exact distinct registered Holding targets.",
        ));
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/provider-context",
            get(read).post(select),
        )
        .with_state(Arc::new(ProviderContextState {
            targets: configured,
        })))
}

async fn read(
    State(state): State<Arc<ProviderContextState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let (actor, port) = actor(&state, &headers, &slug)?;
        port.read(actor).await
    }
    .await;
    match result {
        Ok(seed) => bounded(&seed),
        Err(error) => error_response(error),
    }
}

async fn select(
    State(state): State<Arc<ProviderContextState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let (actor, port) = actor(&state, &headers, &slug)?;
        let key = selection_key(&headers)?;
        if request.uri().query().is_some() {
            return Err(malformed());
        }
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| malformed())?;
        let input: ProviderContextSelection =
            serde_json::from_slice(&bytes).map_err(|_| malformed())?;
        port.select(actor, input, key).await
    }
    .await;
    match result {
        Ok(seed) => bounded(&seed),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seed() -> ProviderContextSeed {
        ProviderContextSeed {
            account_key: "a".repeat(64),
            context_key: "b".repeat(64),
            selected_id: "pa1".into(),
            revision: 3,
            choices: vec![
                ProviderContextChoice {
                    id: "pa1".into(),
                    label: "Platform admin".into(),
                    version: "c".repeat(64),
                },
                ProviderContextChoice {
                    id: "pa2".into(),
                    label: "Platform auditor".into(),
                    version: "d".repeat(64),
                },
            ],
        }
    }

    #[test]
    fn provider_context_selection_captures_seed_and_choice_version() {
        let selection = provider_context_selection(&seed(), "pa2").unwrap();
        assert_eq!(selection.account_key, "a".repeat(64));
        assert_eq!(selection.expected_context, "b".repeat(64));
        assert_eq!(selection.expected_revision, 3);
        assert_eq!(selection.assignment_id, "pa2");
        assert_eq!(selection.choice_version, "d".repeat(64));
    }

    #[test]
    fn provider_context_selection_rejects_unknown_assignment_as_changed() {
        let error = provider_context_selection(&seed(), "missing").unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "PROVIDER_CONTEXT_CHANGED");
        assert_eq!(error.message, "This Platform role is unavailable.");
        assert!(provider_context_selection(&seed(), "").is_err());
    }
}
