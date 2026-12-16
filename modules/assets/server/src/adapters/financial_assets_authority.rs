//! Per-request actor authority for the Assets financial-assets reads.
//!
//! The retained TS handlers mint a `WorkContext` from the verified session
//! (`requireWorkContext`, route.ts) and then derive every reply flag from
//! that actor per request: the workspace gate and purchased-access rules in
//! `assets-financial-workflow.ts:21-38`, the prerequisites gate in
//! `assets-posting-prerequisites.ts:50-58`, and the in-transaction authority
//! checks in `assets-financial-unit.ts:23-29` (`requirePermission` errors in
//! identity `application/permissions.ts:11`). This module is the Rust port
//! of those rules. Session resolution stays composition-owned (the
//! `HoldingWorkAuthorizer` pattern used by `NativeAssetReadActorSource`):
//! [`FinancialAssetsSessionPort`] supplies the verified identity facts and
//! [`FinancialAssetsPurchasePort`] the Commercial purchased-access facts;
//! [`PgFinancialAssetsAuthority`] enforces company binding and assembles
//! the actor, failing closed at every step. [`AuthorizingFinancialAssetsBackend`]
//! resolves the actor on every request and binds a fresh
//! [`super::financial_assets_http::PgFinancialAssetsBackend`] from it, so no
//! user id, scope node or capability flag is ever static per target.
use super::financial_assets_http::{
    FinancialAssetsBackend, FinancialAssetsFuture, FinancialAssetsReadRequest,
    PgFinancialAssetsBackend, PgFinancialAssetsCapabilities,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::sync::Arc;

/// One capability's purchased purposes (TS `PurchasedAccess`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PurchasedCapability {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
}

/// Purchased purposes for the three financial-assets capabilities
/// (`assets.register`, `finance.asset-recognition`, `finance.asset-disposal`).
/// Deny-all until a purchase port proves otherwise.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FinancialPurchasedAccess {
    pub register: PurchasedCapability,
    pub recognition: PurchasedCapability,
    pub disposal: PurchasedCapability,
}

/// Verified identity facts for one request, without purchased access.
/// Composition mints this from the current Account/Holding session; it is
/// never deserialized from request data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinancialAssetsSessionActor {
    pub user_id: String,
    pub company_id: String,
    /// Other user ids of the same person (TS `iam.personUserIds`).
    pub person_user_ids: Vec<String>,
    pub beta: bool,
    /// `scope.kind === 'holding'` in TS terms.
    pub holding_scoped: bool,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub permissions: Vec<String>,
    pub modules: Vec<String>,
}

/// Session actor plus purchased access: everything the TS gates read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinancialAssetsActor {
    pub user_id: String,
    pub company_id: String,
    pub person_user_ids: Vec<String>,
    pub beta: bool,
    pub holding_scoped: bool,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub permissions: Vec<String>,
    pub modules: Vec<String>,
    pub purchased: FinancialPurchasedAccess,
}

fn permission_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

fn company_finance_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMPANY_FINANCE_REQUIRED",
        "Use a current Company Finance assignment for Asset recognition and disposal.",
    )
}

fn unauthenticated() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "UNAUTHENTICATED",
        "Sign in to continue.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ASSETS_FINANCIAL_READ_UNAVAILABLE",
        "The native Assets financial read is unavailable.",
    )
}

impl FinancialAssetsActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    pub fn has_module(&self, module: &str) -> bool {
        self.modules.iter().any(|value| value == module)
    }

    /// TS `samePerson(current, userId)`: the actor or any user id linked to
    /// the same person.
    pub fn same_person(&self, user_id: &str) -> bool {
        self.user_id == user_id || self.person_user_ids.iter().any(|id| id == user_id)
    }

    /// TS `requirePermission` (identity `application/permissions.ts:11`).
    pub fn require_permission(&self, permission: &str) -> Result<(), BusinessError> {
        if self.has(permission) {
            Ok(())
        } else {
            Err(permission_required())
        }
    }

    /// The minted-actor half of `requireAssetsFinancialAuthority`
    /// (`assets-financial-unit.ts:24-27`): `finance.read` plus the command
    /// permission, holding scope, no branch/department node. The queued
    /// current-authority revalidation and module-enabled checks run against
    /// the composition-owned connection and are not duplicated here.
    pub fn require_company_finance(&self, permission: &str) -> Result<(), BusinessError> {
        self.require_permission("finance.read")?;
        self.require_permission(permission)?;
        if self.beta || !self.holding_scoped || self.branch_id.is_some() || self.department_id.is_some()
        {
            return Err(company_finance_required());
        }
        Ok(())
    }

    /// Workspace authority gate (`assets-financial-workflow.ts:21`): a
    /// failed gate answers the soft `authority-required` empty workspace,
    /// never an error.
    pub fn workspace_authority_reason(&self) -> Option<&'static str> {
        if self.beta
            || !self.holding_scoped
            || self.branch_id.is_some()
            || self.department_id.is_some()
            || !self.has("finance.read")
        {
            Some("authority-required")
        } else {
            None
        }
    }

    /// Workspace purchase gate (`assets-financial-workflow.ts:24`).
    pub fn workspace_purchase_reason(&self) -> Option<&'static str> {
        if !self.purchased.register.history
            || (!self.purchased.recognition.history && !self.purchased.disposal.history)
        {
            Some("purchase-required")
        } else {
            None
        }
    }

    pub fn workspace_reason(&self) -> Option<&'static str> {
        self.workspace_authority_reason()
            .or_else(|| self.workspace_purchase_reason())
    }

    /// Prerequisites permission (`assets-posting-prerequisites.ts:50`):
    /// `finance.write` when held, otherwise `finance.approve`.
    pub fn prerequisites_permission(&self) -> &'static str {
        if self.has("finance.write") {
            "finance.write"
        } else {
            "finance.approve"
        }
    }

    /// Prerequisites gate (`assets-posting-prerequisites.ts:51,54`): soft
    /// empty views, never an error.
    pub fn prerequisites_reason(&self) -> Option<&'static str> {
        let permission = self.prerequisites_permission();
        if self.beta
            || !self.holding_scoped
            || self.branch_id.is_some()
            || self.department_id.is_some()
            || !self.has("finance.read")
            || !self.has(permission)
        {
            return Some("authority-required");
        }
        if !self.purchased.register.history || !self.purchased.recognition.history {
            return Some("purchase-required");
        }
        None
    }

    /// Every reply flag, exactly as the TS derivations compose them
    /// (`assets-financial-workflow.ts:25,31-32,38`,
    /// `assets-posting-prerequisites.ts:55,58`). `independent` marks that
    /// the per-asset same-person gate is armed; the backend applies it with
    /// [`Self::person_user_ids`] via `with_person_user_ids`.
    pub fn capabilities(&self) -> PgFinancialAssetsCapabilities {
        let purchased = &self.purchased;
        let active = purchased.register.new_work && purchased.recognition.new_work;
        PgFinancialAssetsCapabilities {
            can_create: self.has("finance.write") && active,
            can_read_physical_register: self.has("records.read")
                && self.has_module("assets")
                && purchased.register.history,
            can_register_physical: self.has("records.write")
                && self.has_module("assets")
                && purchased.register.new_work,
            can_write: self.has("finance.write"),
            can_approve: self.has("finance.approve"),
            independent: true,
            recognition_settled: purchased.register.settle_existing
                && purchased.recognition.settle_existing,
            disposal_settled: purchased.register.settle_existing
                && purchased.disposal.settle_existing,
            can_create_chart: active && self.has("finance.write"),
            can_create_account: active && self.has("finance.write"),
            can_create_period: active && self.has("finance.write"),
            can_confirm_rate: active && self.has("finance.approve"),
        }
    }
}

/// Composition-owned session port: mints the verified identity facts from
/// the request headers for one registered target Company. Missing or stale
/// proof fails closed.
pub trait FinancialAssetsSessionPort: Send + Sync {
    fn session_actor<'a>(
        &'a self,
        company: &'a str,
        headers: &'a HeaderMap,
    ) -> FinancialAssetsFuture<'a, FinancialAssetsSessionActor>;
}

/// Composition-owned Commercial purchase port. Implementations must return
/// deny purposes for ungranted capabilities and error (never fabricate
/// access) when the purchase facts cannot be read.
pub trait FinancialAssetsPurchasePort: Send + Sync {
    fn purchased_accesses<'a>(
        &'a self,
        company: &'a str,
    ) -> FinancialAssetsFuture<'a, FinancialPurchasedAccess>;
}

/// Per-request authority port for the financial-assets reads. The Company
/// is the registered target Company; implementations must never accept a
/// Company or user id from the body.
pub trait FinancialAssetsAuthorityPort: Send + Sync {
    fn actor<'a>(
        &'a self,
        company: &'a str,
        headers: &'a HeaderMap,
    ) -> FinancialAssetsFuture<'a, FinancialAssetsActor>;
}

/// Fail-closed session port: no verified session, no actor.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailableFinancialAssetsSession;

impl FinancialAssetsSessionPort for UnavailableFinancialAssetsSession {
    fn session_actor<'a>(
        &'a self,
        _company: &'a str,
        _headers: &'a HeaderMap,
    ) -> FinancialAssetsFuture<'a, FinancialAssetsSessionActor> {
        Box::pin(async move { Err(unauthenticated()) })
    }
}

/// Fail-closed purchase port: unbound reads error instead of granting.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailableFinancialAssetsPurchase;

impl FinancialAssetsPurchasePort for UnavailableFinancialAssetsPurchase {
    fn purchased_accesses<'a>(
        &'a self,
        _company: &'a str,
    ) -> FinancialAssetsFuture<'a, FinancialPurchasedAccess> {
        Box::pin(async move { Err(unavailable()) })
    }
}

/// Production authority: verified session facts plus per-request purchased
/// access for the registered target Company. A session minted for another
/// Company, an empty user id, or an unreadable purchase snapshot fails
/// closed; permission and scope gates stay soft-empty at the read layer
/// exactly as in TS, while [`FinancialAssetsActor::require_company_finance`]
/// serves command callers that must hard-fail.
pub struct PgFinancialAssetsAuthority {
    session: Arc<dyn FinancialAssetsSessionPort>,
    purchase: Arc<dyn FinancialAssetsPurchasePort>,
}

impl PgFinancialAssetsAuthority {
    pub fn new(
        session: Arc<dyn FinancialAssetsSessionPort>,
        purchase: Arc<dyn FinancialAssetsPurchasePort>,
    ) -> Self {
        Self { session, purchase }
    }

    /// No session and no purchase port bound: every request fails closed.
    pub fn fail_closed() -> Self {
        Self {
            session: Arc::new(UnavailableFinancialAssetsSession),
            purchase: Arc::new(UnavailableFinancialAssetsPurchase),
        }
    }
}

impl FinancialAssetsAuthorityPort for PgFinancialAssetsAuthority {
    fn actor<'a>(
        &'a self,
        company: &'a str,
        headers: &'a HeaderMap,
    ) -> FinancialAssetsFuture<'a, FinancialAssetsActor> {
        Box::pin(async move {
            let session = self.session.session_actor(company, headers).await?;
            if session.company_id != company || session.user_id.is_empty() {
                return Err(unauthenticated());
            }
            let purchased = self.purchase.purchased_accesses(company).await?;
            Ok(FinancialAssetsActor {
                user_id: session.user_id,
                company_id: session.company_id,
                person_user_ids: session.person_user_ids,
                beta: session.beta,
                holding_scoped: session.holding_scoped,
                branch_id: session.branch_id,
                department_id: session.department_id,
                permissions: session.permissions,
                modules: session.modules,
                purchased,
            })
        })
    }
}

/// `FinancialAssetsBackend` that resolves the actor per request and binds
/// the PG read backend from it. Composition mounts this instead of a
/// statically-flagged [`PgFinancialAssetsBackend`]; the pool is the only
/// per-target constant. A gate failure answers the TS soft-empty view with
/// the registered Company; a missing session errors before any SQL runs.
pub struct AuthorizingFinancialAssetsBackend {
    authority: Arc<dyn FinancialAssetsAuthorityPort>,
    pool: DatabasePool,
    context_key: Option<String>,
}

impl AuthorizingFinancialAssetsBackend {
    pub fn new(authority: Arc<dyn FinancialAssetsAuthorityPort>, pool: DatabasePool) -> Self {
        Self {
            authority,
            pool,
            context_key: None,
        }
    }

    pub fn with_context_key(mut self, context_key: Option<String>) -> Self {
        self.context_key = context_key;
        self
    }

    fn backend_for(&self, actor: &FinancialAssetsActor) -> PgFinancialAssetsBackend {
        PgFinancialAssetsBackend::new(
            self.pool.clone(),
            actor.company_id.clone(),
            actor.user_id.clone(),
        )
        .with_capabilities(actor.capabilities())
        .with_context_key(self.context_key.clone())
        .with_unavailable_reasons(actor.workspace_reason(), actor.prerequisites_reason())
        .with_physical_scope(actor.branch_id.clone(), actor.department_id.clone())
        .with_person_user_ids(actor.person_user_ids.clone())
    }
}

impl FinancialAssetsBackend for AuthorizingFinancialAssetsBackend {
    fn workspace<'a>(
        &'a self,
        request: FinancialAssetsReadRequest<'a>,
        asset_id: Option<&'a str>,
    ) -> FinancialAssetsFuture<'a, serde_json::Value> {
        Box::pin(async move {
            let actor = self
                .authority
                .actor(request.company, request.headers)
                .await?;
            self.backend_for(&actor).workspace(request, asset_id).await
        })
    }

    fn prerequisites<'a>(
        &'a self,
        request: FinancialAssetsReadRequest<'a>,
    ) -> FinancialAssetsFuture<'a, serde_json::Value> {
        Box::pin(async move {
            let actor = self
                .authority
                .actor(request.company, request.headers)
                .await?;
            self.backend_for(&actor).prerequisites(request).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::HeaderMap;

    fn full_purchased() -> FinancialPurchasedAccess {
        let all = PurchasedCapability {
            new_work: true,
            settle_existing: true,
            history: true,
        };
        FinancialPurchasedAccess {
            register: all,
            recognition: all,
            disposal: all,
        }
    }

    fn actor() -> FinancialAssetsActor {
        FinancialAssetsActor {
            user_id: "user-1".into(),
            company_id: "acme:co".into(),
            person_user_ids: vec!["user-1-alt".into()],
            beta: false,
            holding_scoped: true,
            branch_id: None,
            department_id: None,
            permissions: vec![
                "finance.read".into(),
                "finance.write".into(),
                "finance.approve".into(),
                "records.read".into(),
                "records.write".into(),
            ],
            modules: vec!["assets".into(), "finance".into()],
            purchased: full_purchased(),
        }
    }

    fn session() -> FinancialAssetsSessionActor {
        let base = actor();
        FinancialAssetsSessionActor {
            user_id: base.user_id,
            company_id: base.company_id,
            person_user_ids: base.person_user_ids,
            beta: base.beta,
            holding_scoped: base.holding_scoped,
            branch_id: base.branch_id,
            department_id: base.department_id,
            permissions: base.permissions,
            modules: base.modules,
        }
    }

    struct StubSession(FinancialAssetsSessionActor);
    impl FinancialAssetsSessionPort for StubSession {
        fn session_actor<'a>(
            &'a self,
            _company: &'a str,
            _headers: &'a HeaderMap,
        ) -> FinancialAssetsFuture<'a, FinancialAssetsSessionActor> {
            let value = self.0.clone();
            Box::pin(async move { Ok(value) })
        }
    }

    struct StubPurchase(Result<FinancialPurchasedAccess, BusinessError>);
    impl FinancialAssetsPurchasePort for StubPurchase {
        fn purchased_accesses<'a>(
            &'a self,
            _company: &'a str,
        ) -> FinancialAssetsFuture<'a, FinancialPurchasedAccess> {
            match &self.0 {
                Ok(value) => {
                    let value = *value;
                    Box::pin(async move { Ok(value) })
                }
                Err(error) => {
                    let error = error.clone();
                    Box::pin(async move { Err(error) })
                }
            }
        }
    }

    struct StubAuthority(Result<FinancialAssetsActor, BusinessError>);
    impl FinancialAssetsAuthorityPort for StubAuthority {
        fn actor<'a>(
            &'a self,
            _company: &'a str,
            _headers: &'a HeaderMap,
        ) -> FinancialAssetsFuture<'a, FinancialAssetsActor> {
            match &self.0 {
                Ok(value) => {
                    let value = value.clone();
                    Box::pin(async move { Ok(value) })
                }
                Err(error) => {
                    let error = error.clone();
                    Box::pin(async move { Err(error) })
                }
            }
        }
    }

    #[test]
    fn workspace_gates_match_ts() {
        assert_eq!(actor().workspace_reason(), None);
        let mut gated = actor();
        gated.beta = true;
        assert_eq!(gated.workspace_reason(), Some("authority-required"));
        let mut gated = actor();
        gated.holding_scoped = false;
        assert_eq!(gated.workspace_reason(), Some("authority-required"));
        let mut gated = actor();
        gated.branch_id = Some("branch-1".into());
        assert_eq!(gated.workspace_reason(), Some("authority-required"));
        let mut gated = actor();
        gated.department_id = Some("dept-1".into());
        assert_eq!(gated.workspace_reason(), Some("authority-required"));
        let mut gated = actor();
        gated.permissions.retain(|value| value != "finance.read");
        assert_eq!(gated.workspace_reason(), Some("authority-required"));
        // Purchase gate: register history is mandatory; one of the two
        // settlement histories suffices (workflow:24).
        let mut gated = actor();
        gated.purchased.register.history = false;
        assert_eq!(gated.workspace_reason(), Some("purchase-required"));
        let mut gated = actor();
        gated.purchased.recognition.history = false;
        gated.purchased.disposal.history = false;
        assert_eq!(gated.workspace_reason(), Some("purchase-required"));
        let mut gated = actor();
        gated.purchased.recognition.history = false;
        assert_eq!(gated.workspace_reason(), None);
    }

    #[test]
    fn prerequisites_gates_match_ts() {
        assert_eq!(actor().prerequisites_reason(), None);
        assert_eq!(actor().prerequisites_permission(), "finance.write");
        let mut approver = actor();
        approver.permissions.retain(|value| value != "finance.write");
        assert_eq!(approver.prerequisites_permission(), "finance.approve");
        assert_eq!(approver.prerequisites_reason(), None);
        approver.permissions.retain(|value| value != "finance.approve");
        assert_eq!(approver.prerequisites_reason(), Some("authority-required"));
        let mut gated = actor();
        gated.purchased.recognition.history = false;
        assert_eq!(gated.prerequisites_reason(), Some("purchase-required"));
        let mut gated = actor();
        gated.purchased.register.history = false;
        assert_eq!(gated.prerequisites_reason(), Some("purchase-required"));
    }

    #[test]
    fn require_company_finance_errors_match_ts() {
        assert!(actor().require_company_finance("finance.write").is_ok());
        let mut limited = actor();
        limited.permissions.retain(|value| value != "finance.read");
        let error = limited.require_company_finance("finance.write").unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "PERMISSION_REQUIRED");
        let mut limited = actor();
        limited.permissions.retain(|value| value != "finance.write");
        let error = limited.require_company_finance("finance.write").unwrap_err();
        assert_eq!(error.code, "PERMISSION_REQUIRED");
        let mut scoped = actor();
        scoped.branch_id = Some("branch-1".into());
        let error = scoped.require_company_finance("finance.write").unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "COMPANY_FINANCE_REQUIRED");
    }

    #[test]
    fn capabilities_match_ts_derivations() {
        let flags = actor().capabilities();
        assert!(flags.can_create && flags.can_write && flags.can_approve);
        assert!(flags.can_read_physical_register && flags.can_register_physical);
        assert!(flags.recognition_settled && flags.disposal_settled);
        assert!(flags.can_create_chart && flags.can_create_account);
        assert!(flags.can_create_period && flags.can_confirm_rate);
        // No register new-work: creation and physical registration close,
        // settlement and history-backed reads stay open.
        let mut limited = actor();
        limited.purchased.register.new_work = false;
        let flags = limited.capabilities();
        assert!(!flags.can_create && !flags.can_register_physical);
        assert!(!flags.can_create_chart && !flags.can_confirm_rate);
        assert!(flags.recognition_settled && flags.disposal_settled);
        // Recognition settlement needs both settle-existing purposes.
        let mut limited = actor();
        limited.purchased.recognition.settle_existing = false;
        let flags = limited.capabilities();
        assert!(!flags.recognition_settled && flags.disposal_settled);
        // Physical register needs the assets module (workflow:38).
        let mut limited = actor();
        limited.modules.retain(|value| value != "assets");
        let flags = limited.capabilities();
        assert!(!flags.can_read_physical_register && !flags.can_register_physical);
        // Approve-only actor: rate confirmation stays, chart creation closes.
        let mut limited = actor();
        limited.permissions.retain(|value| value != "finance.write");
        let flags = limited.capabilities();
        assert!(!flags.can_create && !flags.can_create_chart && flags.can_confirm_rate);
    }

    #[test]
    fn same_person_matches_ts() {
        assert!(actor().same_person("user-1"));
        assert!(actor().same_person("user-1-alt"));
        assert!(!actor().same_person("user-2"));
    }

    #[tokio::test]
    async fn unavailable_ports_fail_closed() {
        let headers = HeaderMap::new();
        let error = UnavailableFinancialAssetsSession
            .session_actor("acme:co", &headers)
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Unauthenticated);
        assert_eq!(error.code, "UNAUTHENTICATED");
        let error = UnavailableFinancialAssetsPurchase
            .purchased_accesses("acme:co")
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "ASSETS_FINANCIAL_READ_UNAVAILABLE");
        let error = PgFinancialAssetsAuthority::fail_closed()
            .actor("acme:co", &headers)
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Unauthenticated);
    }

    #[tokio::test]
    async fn pg_authority_binds_company_and_fails_closed() {
        let headers = HeaderMap::new();
        let authority = PgFinancialAssetsAuthority::new(
            Arc::new(StubSession(session())),
            Arc::new(StubPurchase(Ok(full_purchased()))),
        );
        let minted = authority.actor("acme:co", &headers).await.unwrap();
        assert_eq!(minted, actor());
        // Session minted for another Company never binds to this target.
        let mut foreign = session();
        foreign.company_id = "other:co".into();
        let authority = PgFinancialAssetsAuthority::new(
            Arc::new(StubSession(foreign)),
            Arc::new(StubPurchase(Ok(full_purchased()))),
        );
        let error = authority.actor("acme:co", &headers).await.unwrap_err();
        assert_eq!(error.code, "UNAUTHENTICATED");
        // Empty user id fails closed; unreadable purchase facts propagate.
        let mut anonymous = session();
        anonymous.user_id = String::new();
        let authority = PgFinancialAssetsAuthority::new(
            Arc::new(StubSession(anonymous)),
            Arc::new(StubPurchase(Ok(full_purchased()))),
        );
        assert!(authority.actor("acme:co", &headers).await.is_err());
        let authority = PgFinancialAssetsAuthority::new(
            Arc::new(StubSession(session())),
            Arc::new(StubPurchase(Err(unavailable()))),
        );
        let error = authority.actor("acme:co", &headers).await.unwrap_err();
        assert_eq!(error.code, "ASSETS_FINANCIAL_READ_UNAVAILABLE");
    }

    #[tokio::test]
    async fn authorizing_backend_soft_gates_before_any_sql() {
        // Gated like the finance Postgres suites: env-unset runs skip the
        // pool construction; the gate paths below never reach SQL either way.
        let Ok(url) = std::env::var("ERPX_TEST_ADMIN_URL") else {
            eprintln!("skipping authorizing_backend_soft_gates: ERPX_TEST_ADMIN_URL absent");
            return;
        };
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool,
        };
        let pool = connect_pool(&DatabaseConfig::from_url(&url).unwrap(), PoolLimits::default())
            .await
            .unwrap();
        let headers = HeaderMap::new();
        let request = FinancialAssetsReadRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            company: "acme:co",
            headers: &headers,
        };
        let mut gated = actor();
        gated.branch_id = Some("branch-1".into());
        let backend = AuthorizingFinancialAssetsBackend::new(
            Arc::new(StubAuthority(Ok(gated))),
            pool.clone(),
        );
        let workspace = backend.workspace(request, None).await.unwrap();
        assert_eq!(workspace["available"], false);
        assert_eq!(workspace["unavailableReason"], "authority-required");
        assert_eq!(workspace["companyId"], "acme:co");
        let prerequisites = backend.prerequisites(request).await.unwrap();
        assert_eq!(prerequisites["available"], false);
        assert_eq!(prerequisites["unavailableReason"], "authority-required");
        // Missing session hard-fails before SQL (TS requireWorkContext).
        let backend = AuthorizingFinancialAssetsBackend::new(
            Arc::new(StubAuthority(Err(unauthenticated()))),
            pool,
        );
        let error = backend.workspace(request, None).await.unwrap_err();
        assert_eq!(error.kind, FailureKind::Unauthenticated);
    }
}
