//! Composition-ready backend for [`SystemEvidenceHttpBackend`].
//!
//! Mirrors the release-acceptance backend in composition
//! (`ReleaseAcceptanceBackend`): resolve the Holding inbound Account
//! request, run the owner use case inside
//! `HoldingWorkAuthorizer::execute`, mint the owner actor from the
//! sealed work context (`user_id` / `assignment_id` / Company scope /
//! permissions, plus the D2 widened work facts), and execute the bind
//! on the authorizer connection with the files-prepare port wired.
//! The router never mints actors; composition only constructs
//! [`PgSystemEvidenceBackend::with_authorizer`] and mounts it. The
//! owner gates then re-check Company scope with fresh MFA and the
//! target permission (`iam.directory.apply` for provisioning,
//! `iam.manage` otherwise) inside the transaction, and the authorizer
//! admission carries that same exact permission.
//!
//! D1-B freshness: inside the closure the executor probes the Control
//! store (`pc_fresh_mfa`, authenticator verified within 300s — the
//! retained TS `requireFreshMfa` fact) via the injected
//! [`FreshMfaProbe`] and replaces the actor horizon with
//! [`resolve_actor_freshness`]. The directory-sync horizon from
//! `command_iam_metadata().fresh_until` is never consulted for
//! authorized binds: a local/emergency login with a verified code
//! passes, a directory login that never verified fails. The injected
//! probe runs on its own Control connection, as retained TS did.

use crate::adapters::native_system_evidence::application::bind_system_evidence;
use crate::adapters::native_system_evidence::domain::{
    SystemEvidenceActor, SystemEvidenceTarget, SystemEvidenceWorkFacts,
};
use crate::adapters::native_system_evidence::files::SystemEvidenceFilesPrepare;
use crate::adapters::native_system_evidence::http::{
    SystemEvidenceHttpBackend, SystemEvidenceHttpFuture, SystemEvidenceHttpRequest,
    SystemEvidenceHttpResponse,
};
use crate::adapters::native_system_evidence::postgres::{PgSystemEvidenceBind, persistence};
use erpx_identity_access_server::public::account_inbound_http::parse_inbound_account_request;
use erpx_identity_access_server::public::effective_authority::{
    AuthorizedWorkContext, HoldingWorkAuthorizer, WorkAuthorizationRequest,
    WorkPermissionRequirement,
};
use erpx_identity_access_server::public::control_read_plan::{
    ControlReadExecutePort, ControlReadExecuteRequest, PC_FRESH_MFA, PgControlReadExecutor,
};
use erpx_identity_access_server::public::work_context::{
    HoldingWorkspaceRequest, fresh_mfa_cutoff, probe_fresh_until,
};
use erpx_identity_access_server::public::{AccountPolicy, RequestAudience};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use serde_json::Value;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

pub type EvidenceExecuteFuture<'a> =
    Pin<Box<dyn Future<Output = Result<SystemEvidenceHttpResponse, BusinessError>> + Send + 'a>>;

/// One bind handed to the executor seam: transport facts plus the
/// trusted host the router already resolved for its target.
pub struct EvidenceExecuteRequest<'a> {
    pub host: &'a str,
    pub headers: &'a HeaderMap,
    pub target: SystemEvidenceTarget,
    pub id: &'a str,
    pub input: &'a Value,
    pub idempotency_key: &'a str,
    pub now: i64,
}

/// Runs one bind behind session/scope authority. Composition supplies
/// [`AuthorizedEvidenceExecutor`]; tests supply a probe.
pub trait EvidenceExecutor: Send + Sync {
    fn execute<'a>(&'a self, request: EvidenceExecuteRequest<'a>) -> EvidenceExecuteFuture<'a>;
}

fn unauthenticated() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "UNAUTHENTICATED",
        "Sign in to continue.",
    )
}

fn header_str<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|value| value.to_str().ok())
}

fn optional_slug(headers: &HeaderMap, name: &str) -> Result<Option<String>, BusinessError> {
    match header_str(headers, name) {
        None => Ok(None),
        Some(value)
            if !value.is_empty()
                && value.chars().count() <= 128
                && value.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'-' | b'_')
                }) =>
        {
            Ok(Some(value.to_owned()))
        }
        Some(_) => Err(unauthenticated()),
    }
}

/// Trusted workspace selection from the context headers, mutation-only:
/// Company header required, branch/department slugs optional. Returns
/// the header Company alongside the request for the scope comparison.
pub fn evidence_workspace(
    headers: &HeaderMap,
) -> Result<(String, HoldingWorkspaceRequest), BusinessError> {
    let company = header_str(headers, "x-erpx-context-company")
        .ok_or_else(unauthenticated)?
        .to_owned();
    Ok((
        company.clone(),
        HoldingWorkspaceRequest {
            company_id: CompanyId::new(company).map_err(|_| unauthenticated())?,
            branch_slug: optional_slug(headers, "x-erpx-workspace-branch")?,
            department_slug: optional_slug(headers, "x-erpx-workspace-department")?,
            expected: None,
            mutation: true,
        },
    ))
}

/// Authorizer admission for one target: the exact retained permission
/// (`iam.directory.apply` for provisioning, `iam.manage` otherwise).
pub fn evidence_access(target: SystemEvidenceTarget) -> WorkAuthorizationRequest {
    WorkAuthorizationRequest {
        permission: WorkPermissionRequirement::Exact(target.permission().to_owned()),
        module: None,
        destination: match target {
            SystemEvidenceTarget::PeopleProvisionOperation => "admin/technology",
            _ => "admin/iam",
        }
        .to_owned(),
        api: true,
    }
}

/// Control-store fresh-MFA probe (D1-B): the retained TS
/// `requireFreshMfa` fact — an `iam_mfa_sessions` row with
/// `verified_at > now - 300000` for an enabled MFA user on an
/// unexpired session (`pc_fresh_mfa`, executed on the Control DB).
/// Composition implements this over its Control pool; the result is
/// a boolean because the registered probe returns `SELECT 1`.
pub trait FreshMfaProbe: Send + Sync {
    fn probe<'a>(
        &'a self,
        user_id: &'a str,
        session_id: &'a str,
        now: i64,
    ) -> Pin<Box<dyn Future<Output = Result<bool, BusinessError>> + Send + 'a>>;
}

/// Fail-closed probe used until composition wires the Control pool:
/// never fresh, so every authorized bind refuses with
/// `FRESH_MFA_REQUIRED` at the owner gate instead of silently
/// trusting the directory-sync horizon.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailableFreshMfaProbe;

impl FreshMfaProbe for UnavailableFreshMfaProbe {
    fn probe<'a>(
        &'a self,
        _user_id: &'a str,
        _session_id: &'a str,
        _now: i64,
    ) -> Pin<Box<dyn Future<Output = Result<bool, BusinessError>> + Send + 'a>> {
        Box::pin(async move { Ok(false) })
    }
}

pub fn iso_now(now: i64) -> String {
    let days = now.div_euclid(86_400_000);
    let rem = now.rem_euclid(86_400_000);
    let hour = rem / 3_600_000;
    let minute = rem % 3_600_000 / 60_000;
    let second = rem % 60_000 / 1_000;
    let milli = rem % 1_000;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{milli:03}Z")
}

pub fn fresh_mfa_values(user_id: &str, session_id: &str, now: i64) -> Vec<Value> {
    vec![
        Value::String(user_id.to_owned()),
        Value::String(session_id.to_owned()),
        serde_json::json!(fresh_mfa_cutoff(now)),
        Value::String(iso_now(now)),
    ]
}

fn probe_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PLATFORM_FRESH_MFA_PROBE_UNAVAILABLE",
        "The fresh MFA probe is unavailable.",
    )
}

pub struct PgFreshMfaProbe {
    executor: PgControlReadExecutor,
}

impl PgFreshMfaProbe {
    pub fn new(control: DatabasePool) -> Self {
        Self {
            executor: PgControlReadExecutor::new(control),
        }
    }
}

impl FreshMfaProbe for PgFreshMfaProbe {
    fn probe<'a>(
        &'a self,
        user_id: &'a str,
        session_id: &'a str,
        now: i64,
    ) -> Pin<Box<dyn Future<Output = Result<bool, BusinessError>> + Send + 'a>> {
        Box::pin(async move {
            let values = fresh_mfa_values(user_id, session_id, now);
            let headers = HeaderMap::new();
            let outcome = self
                .executor
                .execute_read(ControlReadExecuteRequest {
                    host: "",
                    holding_slug: "",
                    headers: &headers,
                    actor: user_id,
                    kind: PC_FRESH_MFA,
                    values: &values,
                })
                .await?;
            match outcome {
                Some(_) => Ok(true),
                None => Err(probe_unavailable()),
            }
        })
    }
}

/// Replace the actor horizon with the probe-authoritative one (D1-B):
/// whatever horizon the actor was minted with (the directory-sync
/// `fresh_until` from `command_iam_metadata`) is dropped; a probe hit
/// mints `now + 300000` capped at the authority expiry, a miss is
/// never fresh.
pub fn resolve_actor_freshness(
    actor: &mut SystemEvidenceActor,
    probe_hit: bool,
    now: i64,
    expires_at: i64,
) {
    actor.fresh_until = probe_fresh_until(probe_hit, now, expires_at);
}

/// Mint the D2 widened work facts from the sealed selected context:
/// holding/workspace lineage, assignment role and scope, modules,
/// same-person user ids (validated command metadata), session id.
pub fn work_facts_from_context(current: &AuthorizedWorkContext) -> SystemEvidenceWorkFacts {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    let scope = assignment.scope_kind.as_str().to_owned();
    SystemEvidenceWorkFacts {
        holding_id: current.holding_id().as_str().to_owned(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        role: assignment.role.clone(),
        modules: current.modules().to_vec(),
        assignment_scope: scope.clone(),
        scope_kind: scope,
        person_user_ids: current
            .command_iam_metadata()
            .person_user_ids
            .iter()
            .map(|value| value.as_str().to_owned())
            .collect(),
        session_id: current.session_id().as_str().to_owned(),
    }
}

/// Mint the owner actor from already-resolved facts (probe/test seam;
/// production minting is [`actor_from_context`]).
pub fn mint_actor(
    company_id: String,
    user_id: String,
    assignment_id: String,
    permissions: Vec<String>,
    fresh_until: Option<i64>,
    work: SystemEvidenceWorkFacts,
) -> SystemEvidenceActor {
    SystemEvidenceActor {
        company_id,
        user_id,
        assignment_id,
        permissions,
        fresh_until,
        work,
    }
}

/// Mint the owner actor from the sealed authorizer context: Company
/// scope from the selected workspace, user/assignment identity, the
/// command permissions, the directory-sync fresh horizon (replaced
/// by the D1-B probe horizon in the executor before the bind), and
/// the D2 widened work facts.
pub fn actor_from_context(current: &AuthorizedWorkContext) -> SystemEvidenceActor {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    mint_actor(
        workspace.company_id.as_str().to_owned(),
        current.user_id().as_str().to_owned(),
        assignment.id.as_str().to_owned(),
        current.command_iam_metadata().permissions.clone(),
        current.command_iam_metadata().fresh_until,
        work_facts_from_context(current),
    )
}

fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
}

/// Executor over the Holding work authorizer: inbound Account parse,
/// authorizer-execute closure minting the actor, D1-B Control probe
/// resolution inside the closure, then the owner bind on the
/// authorizer connection with the files-prepare port wired.
pub struct AuthorizedEvidenceExecutor {
    authorizer: Arc<HoldingWorkAuthorizer>,
    policy: Arc<AccountPolicy>,
    prepare: Arc<dyn SystemEvidenceFilesPrepare>,
    fresh_mfa: Arc<dyn FreshMfaProbe>,
}

impl AuthorizedEvidenceExecutor {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        policy: Arc<AccountPolicy>,
        prepare: Arc<dyn SystemEvidenceFilesPrepare>,
        fresh_mfa: Arc<dyn FreshMfaProbe>,
    ) -> Self {
        Self {
            authorizer,
            policy,
            prepare,
            fresh_mfa,
        }
    }
}

impl EvidenceExecutor for AuthorizedEvidenceExecutor {
    fn execute<'a>(&'a self, request: EvidenceExecuteRequest<'a>) -> EvidenceExecuteFuture<'a> {
        Box::pin(async move {
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(unauthenticated());
            }
            let (header_company, workspace_req) = evidence_workspace(request.headers)?;
            let target = request.target;
            let id = request.id.to_owned();
            let input = request.input.clone();
            let key = request.idempotency_key.to_owned();
            let now = request.now;
            let prepare = self.prepare.clone();
            let fresh_mfa = self.fresh_mfa.clone();
            self.authorizer
                .execute(
                    request.host,
                    inbound.into_proof(),
                    workspace_req,
                    evidence_access(target),
                    move |connection, current| {
                        let mut actor = actor_from_context(current);
                        let expires_at = current.expires_at();
                        let selected = current.selection();
                        let workspace = selected.workspace();
                        let assignment = selected.assignment();
                        let context = serde_json::json!({
                            "userId": current.user_id().as_str(),
                            "holdingId": current.holding_id().as_str(),
                            "companyId": workspace.company_id.as_str(),
                            "branchId": workspace.branch_id.as_ref().map(|value| value.as_str()),
                            "departmentId": workspace.department_id.as_ref().map(|value| value.as_str()),
                            "branchSlug": workspace.branch_slug,
                            "departmentSlug": workspace.department_slug,
                            "assignmentId": assignment.id.as_str(),
                            "assignmentVersion": assignment.version,
                            "revision": selected.revision(),
                            "role": assignment.role,
                            "assignmentScopeKind": assignment.scope_kind.as_str(),
                            "modules": current.modules(),
                            "permissions": current.command_iam_metadata().permissions,
                            "expiresAt": current.expires_at(),
                        });
                        let header_company = header_company.clone();
                        let id = id.clone();
                        let input = input.clone();
                        let key = key.clone();
                        let prepare = prepare.clone();
                        let fresh_mfa = fresh_mfa.clone();
                        Box::pin(async move {
                            if actor.company_id != header_company {
                                return Err(PgTransactionError::Business(unauthenticated()));
                            }
                            // D1-B: Control probe is authoritative; the
                            // directory-sync horizon minted above is dropped.
                            let hit = fresh_mfa
                                .probe(&actor.user_id, &actor.work.session_id, now)
                                .await
                                .map_err(PgTransactionError::Business)?;
                            resolve_actor_freshness(&mut actor, hit, now, expires_at);
                            let mut ports =
                                PgSystemEvidenceBind::with_prepare(connection, prepare);
                            let data = bind_system_evidence(
                                &mut ports, &actor, target, &id, &input, &key, now,
                            )
                            .await
                            .map_err(PgTransactionError::Business)?;
                            Ok(SystemEvidenceHttpResponse { data, context })
                        })
                    },
                )
                .await
                .map_err(persistence)
        })
    }
}

/// Composition-ready owner backend. Mounted by composition as
/// `Arc::new(PgSystemEvidenceBackend::with_authorizer(authorizer,
/// policy, files_prepare, fresh_mfa_probe))` in a
/// [`SystemEvidenceHttpTarget`].
pub struct PgSystemEvidenceBackend<E: EvidenceExecutor> {
    executor: E,
}

impl<E: EvidenceExecutor> PgSystemEvidenceBackend<E> {
    pub fn new(executor: E) -> Self {
        Self { executor }
    }
}

impl PgSystemEvidenceBackend<AuthorizedEvidenceExecutor> {
    pub fn with_authorizer(
        authorizer: Arc<HoldingWorkAuthorizer>,
        policy: Arc<AccountPolicy>,
        prepare: Arc<dyn SystemEvidenceFilesPrepare>,
        fresh_mfa: Arc<dyn FreshMfaProbe>,
    ) -> Self {
        Self::new(AuthorizedEvidenceExecutor::new(
            authorizer, policy, prepare, fresh_mfa,
        ))
    }
}

impl<E: EvidenceExecutor> SystemEvidenceHttpBackend for PgSystemEvidenceBackend<E> {
    fn bind<'a>(
        &'a self,
        request: SystemEvidenceHttpRequest<'a>,
    ) -> SystemEvidenceHttpFuture<'a, SystemEvidenceHttpResponse> {
        let SystemEvidenceHttpRequest {
            host,
            headers,
            command,
            ..
        } = request;
        Box::pin(async move {
            self.executor
                .execute(EvidenceExecuteRequest {
                    host,
                    headers,
                    target: command.target,
                    id: &command.id,
                    input: &command.input,
                    idempotency_key: &command.idempotency_key,
                    now: now_millis(),
                })
                .await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::HeaderValue;

    fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
        use erpx_platform_runtime_server::public::http_support::HeaderName;
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            let name = match *name {
                "x-erpx-context-company" => HeaderName::from_static("x-erpx-context-company"),
                "x-erpx-workspace-branch" => HeaderName::from_static("x-erpx-workspace-branch"),
                _ => HeaderName::from_static("x-erpx-workspace-department"),
            };
            map.insert(name, HeaderValue::from_str(value).unwrap());
        }
        map
    }

    #[test]
    fn access_carries_the_exact_target_permission() {
        let provisioning = evidence_access(SystemEvidenceTarget::PeopleProvisionOperation);
        assert!(matches!(
            &provisioning.permission,
            WorkPermissionRequirement::Exact(permission) if permission == "iam.directory.apply"
        ));
        assert!(provisioning.api);
        assert_eq!(provisioning.destination, "admin/technology");
        for target in [
            SystemEvidenceTarget::IamReview,
            SystemEvidenceTarget::IamMigration,
        ] {
            assert!(matches!(
                &evidence_access(target).permission,
                WorkPermissionRequirement::Exact(permission) if permission == "iam.manage"
            ));
        }
    }

    #[test]
    fn workspace_requires_company_and_is_mutation_only() {
        let (company, workspace) =
            evidence_workspace(&headers(&[("x-erpx-context-company", "company-1")])).unwrap();
        assert_eq!(company, "company-1");
        assert_eq!(workspace.company_id.as_str(), "company-1");
        assert!(workspace.mutation);
        assert!(workspace.branch_slug.is_none());
        let (company, workspace) = evidence_workspace(&headers(&[
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-workspace-branch", "main"),
        ]))
        .unwrap();
        assert_eq!(company, "company-1");
        assert_eq!(workspace.branch_slug.as_deref(), Some("main"));
        assert_eq!(
            evidence_workspace(&headers(&[])).unwrap_err().code,
            "UNAUTHENTICATED"
        );
        assert_eq!(
            evidence_workspace(&headers(&[("x-erpx-context-company", "")]))
                .unwrap_err()
                .code,
            "UNAUTHENTICATED"
        );
    }

    #[test]
    fn mint_then_domain_gates_enforce_fresh_mfa_and_permission() {
        let now = 1_700_000_100_000;
        let fresh = mint_actor(
            "company-1".into(),
            "user-1".into(),
            "assignment-1".into(),
            vec!["iam.directory.apply".into()],
            Some(now + 60_000),
            SystemEvidenceWorkFacts::default(),
        );
        crate::adapters::native_system_evidence::domain::require_company_with_fresh_mfa(
            &fresh, now,
        )
        .unwrap();
        crate::adapters::native_system_evidence::domain::require_permission(
            &fresh,
            SystemEvidenceTarget::PeopleProvisionOperation,
        )
        .unwrap();

        let mut stale = fresh.clone();
        stale.fresh_until = Some(now);
        assert_eq!(
            crate::adapters::native_system_evidence::domain::require_company_with_fresh_mfa(
                &stale, now,
            )
            .unwrap_err()
            .code,
            "FRESH_MFA_REQUIRED"
        );

        let mut denied = fresh.clone();
        denied.permissions = vec!["iam.manage".into()];
        assert_eq!(
            crate::adapters::native_system_evidence::domain::require_permission(
                &denied,
                SystemEvidenceTarget::PeopleProvisionOperation,
            )
            .unwrap_err()
            .code,
            "PERMISSION_REQUIRED"
        );
    }

    #[test]
    fn probe_resolution_supersedes_the_directory_horizon() {
        // D1 divergent table: directory horizon is dropped, probe decides.
        let now = 1_700_000_100_000;
        let expires_at = now + 3_600_000;
        let minted = |fresh_until| {
            mint_actor(
                "company-1".into(),
                "user-1".into(),
                "assignment-1".into(),
                vec!["iam.manage".into()],
                fresh_until,
                SystemEvidenceWorkFacts {
                    session_id: "session-1".into(),
                    ..Default::default()
                },
            )
        };
        let gate = crate::adapters::native_system_evidence::domain::require_company_with_fresh_mfa;

        // Local login (`None` horizon), MFA verified 2 min ago: pass.
        let mut local = minted(None);
        resolve_actor_freshness(&mut local, true, now, expires_at);
        assert_eq!(local.fresh_until, Some(now + 300_000));
        gate(&local, now).unwrap();

        // Emergency login (`None` horizon), verified: pass (same row).
        let mut emergency = minted(None);
        resolve_actor_freshness(&mut emergency, true, now, expires_at);
        gate(&emergency, now).unwrap();

        // Directory login, sync 1 min ago, never verified MFA: fail.
        let mut directory = minted(Some(now + 240_000));
        resolve_actor_freshness(&mut directory, false, now, expires_at);
        assert_eq!(directory.fresh_until, None);
        assert_eq!(
            gate(&directory, now).unwrap_err().code,
            "FRESH_MFA_REQUIRED"
        );

        // Hit horizon is capped at the authority expiry.
        let mut capped = minted(None);
        resolve_actor_freshness(&mut capped, true, now, now + 60_000);
        assert_eq!(capped.fresh_until, Some(now + 60_000));

        // Mint preserves the widened facts untouched.
        assert_eq!(local.work.session_id, "session-1");
    }

    use erpx_identity_access_server::public::control_read_plan::{SQL_FRESH_MFA, pg_sql, plan};

    #[test]
    fn iso_now_matches_known_instants() {
        assert_eq!(iso_now(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso_now(1), "1970-01-01T00:00:00.001Z");
        assert_eq!(iso_now(86_400_000), "1970-01-02T00:00:00.000Z");
        assert_eq!(iso_now(1_700_000_100_000), "2023-11-14T22:15:00.000Z");
        assert_eq!(iso_now(-1), "1969-12-31T23:59:59.999Z");
        assert_eq!(iso_now(951_782_400_000), "2000-02-29T00:00:00.000Z");
        assert_eq!(iso_now(1_709_164_800_000), "2024-02-29T00:00:00.000Z");
    }

    #[test]
    fn fresh_mfa_values_bind_user_session_cutoff_and_iso() {
        let now = 1_700_000_100_000;
        let values = fresh_mfa_values("user-1", "session-1", now);
        assert_eq!(values.len(), 4);
        assert_eq!(values[0], serde_json::json!("user-1"));
        assert_eq!(values[1], serde_json::json!("session-1"));
        assert_eq!(values[2], serde_json::json!(1_699_999_800_000_i64));
        assert_eq!(values[3], serde_json::json!("2023-11-14T22:15:00.000Z"));
    }

    #[test]
    fn fresh_mfa_plan_is_the_registered_statement() {
        let values = fresh_mfa_values("user-1", "session-1", 1_700_000_100_000);
        let planned = plan(PC_FRESH_MFA, &values).unwrap();
        assert_eq!(planned.sql, SQL_FRESH_MFA);
        assert_eq!(
            pg_sql(planned.sql),
            "SELECT 1 FROM iam_mfa_sessions f JOIN iam_mfa m ON m.user_id=f.user_id AND m.enabled=true JOIN session s ON s.id=f.session_id AND s.\"userId\"=f.user_id WHERE f.user_id=$1 AND f.session_id=$2 AND f.verified_at>$3 AND s.\"expiresAt\"::timestamptz>$4::timestamptz"
        );
    }

    #[test]
    fn fresh_mfa_plan_rejects_non_positive_cutoff() {
        let values = fresh_mfa_values("user-1", "session-1", 0);
        assert!(plan(PC_FRESH_MFA, &values).is_err());
    }
}
