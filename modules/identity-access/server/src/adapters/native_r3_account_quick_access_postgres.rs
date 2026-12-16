//! PostgreSQL ports for `GET|POST /api/v1/account/quick-access/{area}` (R3).
//!
//! Owner-side Pg halves behind `AccountQuickAccessPorts`, reusing the landed
//! owner readers instead of new SQL authorities where one exists:
//! - session (`currentSession`): `parse_inbound_account_request` +
//!   `account_sessions::verify_session_in_transaction` on the Control pool,
//!   audience taken from the presented Host exactly as the session reader does.
//! - choices (`workspaceChoices` existence): one pinned `EXISTS` over the
//!   holding assignment/role tables per registered holding pool, mirroring
//!   the active-assignment and published-role-scope predicates of
//!   `account_work_roles::capture` (the same rows `workspaceChoiceAssignments`
//!   filters in TypeScript).
//! - access + selection (`requireAccountAccess` + work-role restore):
//!   `HoldingWorkContextInspector::with_account_work` +
//!   `read_account_work_roles`, mapped through `ActiveWorkRoleView` and the
//!   reused `WorkRoleSelection` / `find_selected_work_role_option` types.
//! - preference read/save: delegated to the composition-bound
//!   `SessionPreferenceCommandPort` (the serializable Control transaction
//!   that already owns locks, session authority, CAS and receipts); this
//!   module only derives its actor from the verified session and renders
//!   the result payload. It never runs a second writer.
//!
//! Composition binds one composite with [`PgAccountQuickAccessPorts::bind`]
//! (one call per registered holding entry) and mounts
//! `native_r3_account_quick_access_router` exactly once.
use super::account_holding_bindings::ConfiguredHoldingRegistry;
use crate::adapters::account_crypto::SystemAccountClock;
use crate::adapters::account_inbound_http::parse_inbound_account_request;
use crate::adapters::account_sessions::verify_session_in_transaction;
use crate::adapters::account_work_roles::{lock_account_work_roles, read_account_work_roles};
use crate::adapters::authorized_work::HoldingWorkSourcePreparation;
use crate::adapters::holding_work_context::HoldingWorkContextInspector;
use crate::adapters::native_lane_44::{ActiveWorkOption, ActiveWorkRoleView};
use crate::adapters::native_r3_account_quick_access::{
    AccountQuickAccessPorts, AccountQuickAccessPortsFuture, QuickAccessSessionFacts,
    QuickAccessWorkRoleFacts,
};
use crate::adapters::native_r3_quick_access_ports::{
    WorkRoleSelection, WorkspaceScope, find_selected_work_role_option,
};
use crate::adapters::private_session_preferences_http::{
    SessionPreferenceActor, SessionPreferenceChange, SessionPreferenceCommand,
    SessionPreferenceCommandPort, SessionPreferenceScope,
};
use crate::domain::account_auth::{AccountPolicy, RequestAudience};
use crate::domain::native_r3_account_quick_access::{DerivedScope, QuickAccessChange};
use crate::domain::work_context::HoldingWorkspaceRequest;
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName, header};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, PgWorkFuture, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId,
};
use serde_json::Value;
use sqlx::PgConnection;
use std::collections::BTreeMap;
use std::sync::Arc;

const REQUESTED_COMPANY: HeaderName = HeaderName::from_static("x-erpx-requested-company");
const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");

/// Pinned existence read for `workspaceChoices().length > 0` in one holding:
/// an active assignment whose published role revision covers its scope kind.
/// Predicates mirror `account_work_roles::capture` (active, usable role).
pub const QUICK_ACCESS_CHOICE_EXISTS_SQL: &str = "SELECT EXISTS(SELECT 1 FROM assignments a \
 JOIN iam_roles r ON r.id=a.role AND (r.company_id='*' OR r.company_id=a.company_id) \
 JOIN iam_role_revisions rev ON rev.company_id=r.company_id AND rev.role_id=r.id \
 AND rev.revision=r.published_revision \
 WHERE a.user_id=$1 AND a.revoked_at IS NULL AND a.valid_from<=$2 AND a.valid_until>$2 \
 AND iam_assignment_active(a.id,$2) AND r.status='active' AND r.published_revision>=1 \
 AND EXISTS(SELECT 1 FROM jsonb_array_elements_text(rev.scopes_json) s(value) \
 WHERE s.value=a.scope_kind))";

/// Pinned distinct-company discovery for the access read (same active
/// predicate as `capture`); the caller fails closed unless exactly one
/// company is discovered when no explicit hint is presented.
pub const QUICK_ACCESS_COMPANY_IDS_SQL: &str = "SELECT DISTINCT a.company_id FROM assignments a \
 WHERE a.user_id=$1 AND a.revoked_at IS NULL AND a.valid_from<=$2 AND a.valid_until>$2 \
 AND iam_assignment_active(a.id,$2) ORDER BY a.company_id";

fn unauthenticated() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "UNAUTHENTICATED",
        "Sign in to continue.",
    )
}

fn workspace_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "WORKSPACE_NOT_FOUND",
        "Workspace not found.",
    )
}

fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_CONTEXT_CHANGED",
        "Your access or work role changed. Review and choose again.",
    )
}

fn session_revoked() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "SESSION_REVOKED",
        "Sign in again to edit your account.",
    )
}

fn persistence() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SESSION_PREFERENCE_PERSISTENCE",
        "Your personal shortcuts could not be saved.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "ACCOUNT_QUICK_ACCESS_CONFIGURATION_INVALID",
        "Use exact distinct Holding entries.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "ACCOUNT_ACCESS_UNAVAILABLE",
            "Unable to read current account access.",
        ),
    }
}

/// Audience string for the session-preference actor, exactly as the retired
/// bridge derived it (`ssoAudienceForHost`): `account` on the Account host,
/// otherwise the holding audience registered for the presented host.
pub fn preference_audience(audience: &RequestAudience) -> String {
    match audience {
        RequestAudience::Account => "account".to_owned(),
        RequestAudience::Holding { audience } => audience.clone(),
    }
}

/// Explicit company hint in the retained precedence (route selectors are
/// untrusted hints only; the holding transaction re-validates the company):
/// `x-erpx-requested-company`, then `x-erpx-context-company`, then the
/// `erpx_company_<holdingId>` cookie. Empty values are absent.
pub fn explicit_company_hint(headers: &HeaderMap, holding_id: &str) -> Option<String> {
    for name in [REQUESTED_COMPANY, CONTEXT_COMPANY] {
        if let Some(value) = headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .filter(|value| !value.is_empty())
        {
            return Some(value.to_owned());
        }
    }
    let cookie_prefix = format!("erpx_company_{holding_id}=");
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .map(str::trim)
        .filter_map(|pair| pair.strip_prefix(cookie_prefix.as_str()))
        .find(|value| !value.is_empty())
        .map(str::to_owned)
}

/// Map the captured selection onto the reused ports selection type. A
/// selection without both assignment id and version selects nothing, as in
/// the retained transport mapping.
pub fn work_role_selection_from(
    selection: &crate::adapters::native_lane_44::ActiveWorkSelection,
) -> Option<WorkRoleSelection> {
    Some(WorkRoleSelection {
        assignment_id: selection.assignment_id.clone()?,
        assignment_version: selection.assignment_version?,
        expires_at: selection.expires_at,
    })
}

/// Sources preparation for the read-only access capture: the same holding
/// lock order the native work-role backend takes before reading. The
/// preference/audit source locks guard selection writes only and are not
/// taken by this read.
#[derive(Clone)]
pub struct QuickAccessWorkSources;

impl HoldingWorkSourcePreparation for QuickAccessWorkSources {
    fn prepare<'c>(
        &'c self,
        connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move { lock_account_work_roles(connection, true).await })
    }
}

/// Verified session facts the preference actor is derived from.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QuickAccessVerifiedSession {
    pub user_id: String,
    pub session_id: String,
    pub audience: String,
    pub environment: String,
}

/// `currentSession` port: cookie proof verified on Control (session).
pub struct PgQuickAccessSession {
    control: DatabasePool,
    policy: Arc<AccountPolicy>,
    holdings: Arc<ConfiguredHoldingRegistry>,
    clock: Arc<dyn Clock + Send + Sync>,
}

impl PgQuickAccessSession {
    pub fn new(
        control: DatabasePool,
        policy: Arc<AccountPolicy>,
        holdings: Arc<ConfiguredHoldingRegistry>,
    ) -> Self {
        Self::with_clock(control, policy, holdings, Arc::new(SystemAccountClock))
    }

    pub fn with_clock(
        control: DatabasePool,
        policy: Arc<AccountPolicy>,
        holdings: Arc<ConfiguredHoldingRegistry>,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self {
            control,
            policy,
            holdings,
            clock,
        }
    }

    pub fn now(&self) -> i64 {
        self.clock.now().get()
    }

    /// Verify the presented cookie session for its host audience. Parse and
    /// authority errors surface verbatim; a missing or unverifiable proof is
    /// the owner 401.
    pub async fn session(
        &self,
        headers: &HeaderMap,
    ) -> Result<QuickAccessVerifiedSession, BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        let audience = inbound.audience().clone();
        let proof = inbound.into_proof();
        if proof.active.is_none() {
            return Err(unauthenticated());
        }
        let audience_value = preference_audience(&audience);
        let environment = self.policy.environment.clone();
        let holdings = self.holdings.clone();
        let now = self.clock.now().get();
        let session = PgUnitOfWork::new(self.control.clone())
            .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                Box::pin(async move {
                    verify_session_in_transaction(
                        &mut *connection,
                        &proof,
                        &audience,
                        &environment,
                        now,
                        &holdings,
                    )
                    .await
                })
            })
            .await
            .map_err(business)?
            .ok_or_else(unauthenticated)?;
        Ok(QuickAccessVerifiedSession {
            user_id: session.user.id,
            session_id: session.id,
            audience: audience_value,
            environment: self.policy.environment.clone(),
        })
    }
}

/// `workspaceChoices` existence port (choices), one read per holding pool.
pub struct PgQuickAccessChoices {
    entries: Vec<(String, DatabasePool)>,
}

impl PgQuickAccessChoices {
    pub fn new(entries: Vec<(String, DatabasePool)>) -> Self {
        Self { entries }
    }

    /// True when any registered holding yields a usable workspace choice
    /// for the verified user. No entries means no workspace, never inferred.
    pub async fn has_workspace(&self, user_id: &str, now: i64) -> Result<bool, BusinessError> {
        for (_, pool) in &self.entries {
            let user_id = user_id.to_owned();
            let found = PgUnitOfWork::new(pool.clone())
                .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    Box::pin(async move {
                        Ok(
                            sqlx::query_scalar::<_, bool>(QUICK_ACCESS_CHOICE_EXISTS_SQL)
                                .bind(user_id)
                                .bind(now)
                                .fetch_one(&mut *connection)
                                .await?,
                        )
                    })
                })
                .await
                .map_err(business)?;
            if found {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

/// One registered holding for the access/selection reads.
pub struct QuickAccessHoldingEntry {
    pub slug: String,
    pub host: String,
    pub holding_id: String,
    pub pool: DatabasePool,
    pub inspector: Arc<HoldingWorkContextInspector>,
}

/// Access + selection facts for one validated work-role scope.
#[derive(Clone, Debug)]
pub struct QuickAccessAccessFacts {
    pub access_user_id: String,
    pub company_id: String,
    pub options: Vec<ActiveWorkOption>,
    pub selection: Option<WorkRoleSelection>,
}

/// `requireAccountAccess` + restore-selection port (access/selection): the
/// verified holding transaction behind `read_account_work_roles`.
pub struct PgQuickAccessAccess {
    policy: Arc<AccountPolicy>,
    session: Arc<PgQuickAccessSession>,
    by_slug: BTreeMap<String, QuickAccessHoldingEntry>,
}

impl PgQuickAccessAccess {
    pub fn new(
        policy: Arc<AccountPolicy>,
        session: Arc<PgQuickAccessSession>,
        entries: Vec<QuickAccessHoldingEntry>,
    ) -> Result<Self, BusinessError> {
        let mut by_slug = BTreeMap::new();
        for entry in entries {
            if entry.slug.is_empty() || entry.host.is_empty() || entry.holding_id.is_empty() {
                return Err(configuration_invalid());
            }
            if by_slug.insert(entry.slug.clone(), entry).is_some() {
                return Err(configuration_invalid());
            }
        }
        Ok(Self {
            policy,
            session,
            by_slug,
        })
    }

    /// Build the per-holding inspector compositions already construct for
    /// the work-context readers (Control + holding pool + policy + clock).
    pub fn inspector(
        control: DatabasePool,
        pool: DatabasePool,
        holding_id: HoldingId,
        policy: &AccountPolicy,
        clock: Arc<dyn Clock + Send + Sync>,
        holdings: Arc<ConfiguredHoldingRegistry>,
    ) -> Result<Arc<HoldingWorkContextInspector>, BusinessError> {
        Ok(Arc::new(HoldingWorkContextInspector::new(
            control,
            pool,
            holding_id,
            policy.clone(),
            clock,
            holdings,
        )?))
    }

    fn slugs(scope: &WorkspaceScope) -> (Option<String>, Option<String>) {
        match scope {
            WorkspaceScope::Platform | WorkspaceScope::Holding { .. } => (None, None),
            WorkspaceScope::Branch { branch_slug, .. } => (Some(branch_slug.clone()), None),
            WorkspaceScope::Department {
                department_slug,
                branch_slug,
                ..
            } => (branch_slug.clone(), Some(department_slug.clone())),
        }
    }

    async fn discover_companies(
        &self,
        entry: &QuickAccessHoldingEntry,
        user_id: &str,
        now: i64,
    ) -> Result<Vec<String>, BusinessError> {
        let user_id = user_id.to_owned();
        PgUnitOfWork::new(entry.pool.clone())
            .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                Box::pin(async move {
                    Ok(
                        sqlx::query_scalar::<_, String>(QUICK_ACCESS_COMPANY_IDS_SQL)
                            .bind(user_id)
                            .bind(now)
                            .fetch_all(&mut *connection)
                            .await?,
                    )
                })
            })
            .await
            .map_err(business)
    }

    async fn company_for(
        &self,
        hint: Option<String>,
        entry: &QuickAccessHoldingEntry,
        user_id: &str,
        now: i64,
    ) -> Result<CompanyId, BusinessError> {
        if let Some(hint) = hint {
            return CompanyId::new(hint).map_err(|_| changed());
        }
        let companies = self.discover_companies(entry, user_id, now).await?;
        match companies.as_slice() {
            [only] => CompanyId::new(only.clone()).map_err(|_| changed()),
            _ => Err(changed()),
        }
    }

    /// Resolve access and options for the validated scope inside the scope
    /// holding's verified transaction. Errors from the owner readers
    /// surface verbatim; an unknown holding slug keeps the 404.
    pub async fn access(
        &self,
        headers: &HeaderMap,
        scope: &WorkspaceScope,
    ) -> Result<QuickAccessAccessFacts, BusinessError> {
        let slug = scope.holding_slug().ok_or_else(workspace_not_found)?;
        let entry = self.by_slug.get(slug).ok_or_else(workspace_not_found)?;
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        let proof = inbound.into_proof();
        if proof.active.is_none() {
            return Err(unauthenticated());
        }
        let verified = self.session.session(headers).await?;
        let hint = explicit_company_hint(headers, &entry.holding_id);
        let company_id = self
            .company_for(hint, entry, &verified.user_id, self.session.now())
            .await?;
        let (branch_slug, department_slug) = Self::slugs(scope);
        let request = HoldingWorkspaceRequest {
            company_id: company_id.clone(),
            branch_slug,
            department_slug,
            expected: None,
            mutation: false,
        };
        let now = self.session.now();
        let view = entry
            .inspector
            .with_account_work(
                &entry.host,
                proof,
                request,
                QuickAccessWorkSources,
                move |connection, work_scope| {
                    Box::pin(async move {
                        read_account_work_roles(connection, work_scope, now, true)
                            .await
                            .map(|roles| ActiveWorkRoleView::from_owner(&roles))
                    })
                },
            )
            .await
            .map_err(business)?;
        Ok(QuickAccessAccessFacts {
            access_user_id: view.user_id,
            company_id: company_id.as_str().to_owned(),
            selection: view.selection.as_ref().and_then(work_role_selection_from),
            options: view.options,
        })
    }
}

/// Selection port over the access read: the retained selection plus the
/// pure first-match lookup (`find_selected_work_role_option`).
pub struct PgQuickAccessSelection {
    access: Arc<PgQuickAccessAccess>,
}

impl PgQuickAccessSelection {
    pub fn new(access: Arc<PgQuickAccessAccess>) -> Self {
        Self { access }
    }

    pub async fn selection(
        &self,
        headers: &HeaderMap,
        scope: &WorkspaceScope,
    ) -> Result<Option<WorkRoleSelection>, BusinessError> {
        Ok(self.access.access(headers, scope).await?.selection)
    }

    pub fn find_selected<'a>(
        options: &'a [ActiveWorkOption],
        selection: Option<&WorkRoleSelection>,
        now_ms: i64,
    ) -> Option<&'a ActiveWorkOption> {
        find_selected_work_role_option(
            options,
            selection,
            now_ms,
            |option: &ActiveWorkOption| option.id.as_str(),
            |option: &ActiveWorkOption| option.version,
        )
    }
}

/// Composite Pg backend: session + choices + access/selection + the
/// composition preference transaction, behind `AccountQuickAccessPorts`.
pub struct PgAccountQuickAccessPorts {
    session: Arc<PgQuickAccessSession>,
    choices: Arc<PgQuickAccessChoices>,
    access: Arc<PgQuickAccessAccess>,
    preferences: Arc<dyn SessionPreferenceCommandPort>,
}

impl PgAccountQuickAccessPorts {
    /// One-call binding from the registered pools: `(slug, host, holding_id,
    /// holding pool)` per holding beside the Control pool. Returns an error
    /// on duplicate/malformed entries or an invalid holding id.
    pub fn bind(
        control: DatabasePool,
        policy: Arc<AccountPolicy>,
        holdings: Arc<ConfiguredHoldingRegistry>,
        clock: Arc<dyn Clock + Send + Sync>,
        entries: Vec<(String, String, String, DatabasePool)>,
        preferences: Arc<dyn SessionPreferenceCommandPort>,
    ) -> Result<Self, BusinessError> {
        let session = Arc::new(PgQuickAccessSession::with_clock(
            control.clone(),
            policy.clone(),
            holdings.clone(),
            clock.clone(),
        ));
        let choices = Arc::new(PgQuickAccessChoices::new(
            entries
                .iter()
                .map(|(holding_id, _, _, pool)| (holding_id.clone(), pool.clone()))
                .collect(),
        ));
        let mut holding_entries = Vec::with_capacity(entries.len());
        for (slug, host, holding_id, pool) in entries {
            let id = HoldingId::new(holding_id.clone()).map_err(|_| configuration_invalid())?;
            let inspector = PgQuickAccessAccess::inspector(
                control.clone(),
                pool.clone(),
                id,
                &policy,
                clock.clone(),
                holdings.clone(),
            )?;
            holding_entries.push(QuickAccessHoldingEntry {
                slug,
                host,
                holding_id,
                pool,
                inspector,
            });
        }
        let access = Arc::new(PgQuickAccessAccess::new(
            policy,
            session.clone(),
            holding_entries,
        )?);
        Ok(Self::with_parts(session, choices, access, preferences))
    }

    pub fn with_parts(
        session: Arc<PgQuickAccessSession>,
        choices: Arc<PgQuickAccessChoices>,
        access: Arc<PgQuickAccessAccess>,
        preferences: Arc<dyn SessionPreferenceCommandPort>,
    ) -> Self {
        Self {
            session,
            choices,
            access,
            preferences,
        }
    }

    async fn actor(
        &self,
        headers: &HeaderMap,
        user_id: &str,
    ) -> Result<SessionPreferenceActor, BusinessError> {
        let verified = self.session.session(headers).await?;
        if verified.user_id != user_id {
            return Err(session_revoked());
        }
        Ok(SessionPreferenceActor {
            user_id: verified.user_id,
            session_id: verified.session_id,
            audience: Some(verified.audience),
            environment: Some(verified.environment),
            verified_recipient: false,
            email: None,
        })
    }
}

impl AccountQuickAccessPorts for PgAccountQuickAccessPorts {
    fn session_facts<'a>(
        &'a self,
        _host: &'a str,
        headers: &'a HeaderMap,
    ) -> AccountQuickAccessPortsFuture<'a, QuickAccessSessionFacts> {
        Box::pin(async move {
            let verified = self.session.session(headers).await?;
            let has_workspace = self
                .choices
                .has_workspace(&verified.user_id, self.session.now())
                .await?;
            Ok(QuickAccessSessionFacts {
                user_id: verified.user_id,
                has_workspace,
            })
        })
    }

    fn work_role_facts<'a>(
        &'a self,
        _host: &'a str,
        headers: &'a HeaderMap,
        scope: &'a WorkspaceScope,
    ) -> AccountQuickAccessPortsFuture<'a, QuickAccessWorkRoleFacts> {
        Box::pin(async move {
            let facts = self.access.access(headers, scope).await?;
            Ok(QuickAccessWorkRoleFacts {
                access_user_id: facts.access_user_id,
                has_options: !facts.options.is_empty(),
            })
        })
    }

    fn read_preference<'a>(
        &'a self,
        _host: &'a str,
        headers: &'a HeaderMap,
        user_id: &'a str,
        scope: &'a DerivedScope,
    ) -> AccountQuickAccessPortsFuture<'a, Value> {
        Box::pin(async move {
            let actor = self.actor(headers, user_id).await?;
            let result = self
                .preferences
                .execute(
                    actor,
                    SessionPreferenceCommand::Read(SessionPreferenceScope {
                        surface: scope.surface.clone(),
                        context_key: scope.context_key.clone(),
                        available_ids: scope.available_ids.clone(),
                    }),
                )
                .await?;
            serde_json::to_value(result).map_err(|_| persistence())
        })
    }

    fn save_preference<'a>(
        &'a self,
        _host: &'a str,
        headers: &'a HeaderMap,
        user_id: &'a str,
        scope: &'a DerivedScope,
        change: &'a QuickAccessChange,
    ) -> AccountQuickAccessPortsFuture<'a, Value> {
        Box::pin(async move {
            let actor = self.actor(headers, user_id).await?;
            let result = self
                .preferences
                .execute(
                    actor,
                    SessionPreferenceCommand::Save(
                        SessionPreferenceScope {
                            surface: scope.surface.clone(),
                            context_key: scope.context_key.clone(),
                            available_ids: scope.available_ids.clone(),
                        },
                        SessionPreferenceChange {
                            pinned_ids: change.pinned_ids.clone(),
                            expected_version: change.expected_version,
                            request_key: change.request_key.clone(),
                        },
                    ),
                )
                .await?;
            serde_json::to_value(result).map_err(|_| persistence())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::HeaderValue;

    fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.insert(
                HeaderName::from_static(name),
                HeaderValue::from_str(value).unwrap(),
            );
        }
        map
    }

    #[test]
    fn audience_strings_match_the_retired_bridge() {
        assert_eq!(preference_audience(&RequestAudience::Account), "account");
        assert_eq!(
            preference_audience(&RequestAudience::Holding {
                audience: "holding:development:h001:acme.example.test".to_owned(),
            }),
            "holding:development:h001:acme.example.test"
        );
    }

    #[test]
    fn company_hint_precedence_and_emptiness() {
        let all = headers(&[
            ("x-erpx-requested-company", "req"),
            ("x-erpx-context-company", "ctx"),
            ("cookie", "erpx_company_h001=cookie-co; other=1"),
        ]);
        assert_eq!(explicit_company_hint(&all, "h001"), Some("req".to_owned()));
        let context_only = headers(&[
            ("x-erpx-context-company", "ctx"),
            ("cookie", "erpx_company_h001=cookie-co"),
        ]);
        assert_eq!(
            explicit_company_hint(&context_only, "h001"),
            Some("ctx".to_owned())
        );
        let cookie_only = headers(&[("cookie", "other=1; erpx_company_h001=cookie-co")]);
        assert_eq!(
            explicit_company_hint(&cookie_only, "h001"),
            Some("cookie-co".to_owned())
        );
        assert_eq!(explicit_company_hint(&headers(&[]), "h001"), None);
        let empty_requested = headers(&[
            ("x-erpx-requested-company", ""),
            ("cookie", "erpx_company_h001=cookie-co"),
        ]);
        assert_eq!(
            explicit_company_hint(&empty_requested, "h001"),
            Some("cookie-co".to_owned())
        );
        assert_eq!(explicit_company_hint(&cookie_only, "h002"), None);
    }

    #[test]
    fn selection_mapping_requires_id_and_version() {
        let full = crate::adapters::native_lane_44::ActiveWorkSelection {
            assignment_id: Some("a1".to_owned()),
            assignment_version: Some(3),
            revision: 7,
            expires_at: 9_500,
        };
        assert_eq!(
            work_role_selection_from(&full),
            Some(WorkRoleSelection {
                assignment_id: "a1".to_owned(),
                assignment_version: 3,
                expires_at: 9_500,
            })
        );
        let partial = crate::adapters::native_lane_44::ActiveWorkSelection {
            assignment_id: None,
            assignment_version: Some(3),
            revision: 7,
            expires_at: 9_500,
        };
        assert_eq!(work_role_selection_from(&partial), None);
    }

    #[tokio::test]
    async fn empty_choices_never_infer_a_workspace() {
        let choices = PgQuickAccessChoices::new(Vec::new());
        assert!(
            !choices
                .has_workspace("user-1", 1_700_000_000_000)
                .await
                .unwrap()
        );
    }

    #[test]
    fn selection_lookup_reuses_the_pure_finder() {
        let option = ActiveWorkOption {
            id: "a1".to_owned(),
            version: 3,
            role: "employee".to_owned(),
            company_id: "c1".to_owned(),
            branch_id: None,
            modules: Vec::new(),
            scope_kind: crate::domain::work_context::WorkScopeKind::Holding,
            scope_node_id: None,
            label: "Employee".to_owned(),
            valid_until: 9_500,
            branch_slug: None,
            department_slug: None,
            applies: true,
        };
        let options = vec![option];
        let selection = WorkRoleSelection {
            assignment_id: "a1".to_owned(),
            assignment_version: 3,
            expires_at: 9_500,
        };
        assert!(PgQuickAccessSelection::find_selected(&options, Some(&selection), 9_000).is_some());
        assert!(PgQuickAccessSelection::find_selected(&options, Some(&selection), 9_500).is_none());
        let foreign = WorkRoleSelection {
            assignment_version: 4,
            ..selection.clone()
        };
        assert!(PgQuickAccessSelection::find_selected(&options, Some(&foreign), 9_000).is_none());
    }
}
