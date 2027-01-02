//! Owner-local PostgreSQL `HospitalityTaxDocumentsHttpBackend` for
//! `GET|POST /api/v1/holdings/{holdingSlug}/hospitality-tax-documents`.
//!
//! Composition supplies the Account session through
//! [`HospitalityTaxDocumentsSessionPort`] (production binding:
//! [`BridgeHospitalityTaxDocumentsSessionPort`] over the composition
//! [`HospitalityTaxDocumentsSessionResolver`]), the Holding pool and the
//! rollout port ([`PgTaxDocumentEnabledPort`] in production). Each view
//! and command resolves the session first, then runs the retained use
//! case (`HospitalityTaxDocuments` over `PgTaxDocumentPorts`) on one
//! serializable Holding transaction, mirroring the TS route order
//! (`requireWorkContext` -> uuid gate -> view/command). Permission,
//! invoice-scope and state gates stay in the use case; this backend
//! never mints an actor, a Company or a permission. Until composition
//! binds a resolver and pool, mount [`HospitalityTaxDocumentsBackend::fail_closed`]:
//! every request fails closed unavailable before any owner call.
use super::hospitality_tax_documents_http::{
    HospitalityTaxDocumentsHttpBackend, HospitalityTaxDocumentsHttpCommandRequest,
    HospitalityTaxDocumentsHttpFuture, HospitalityTaxDocumentsHttpViewRequest,
};
use super::hospitality_tax_documents_postgres::{
    PgTaxDocumentPorts, TaxDocumentEnabledPort, UnavailableTaxDocumentEnabledPort,
};
use crate::application::hospitality_tax_documents::{HospitalityTaxDocuments, TaxDocumentActor};
use crate::domain::hospitality_tax_documents::{TaxDocumentResult, TaxDocumentView};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName, header};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

pub type HospitalityTaxDocumentsSessionFuture<'a> = Pin<
    Box<dyn Future<Output = Result<HospitalityTaxDocumentsSession, BusinessError>> + Send + 'a>,
>;

/// Resolved Account session for one hospitality tax-document request:
/// the `TaxDocumentActor` composition proved from the retained
/// Account/Holding session (WorkContext facts plus the effective
/// permission list), and the assignment facts the bridge port
/// re-checks against the `x-erpx-context-*` headers.
#[derive(Clone, Debug)]
pub struct HospitalityTaxDocumentsSession {
    pub actor: TaxDocumentActor,
    pub assignment_id: String,
    pub revision: i64,
    pub assignment_version: i64,
}

impl HospitalityTaxDocumentsSession {
    pub fn new(
        actor: TaxDocumentActor,
        assignment_id: String,
        revision: i64,
        assignment_version: i64,
    ) -> Self {
        Self {
            actor,
            assignment_id,
            revision,
            assignment_version,
        }
    }
}

/// Session port supplied by composition. `host` and `holding_slug` are
/// the registered target the router already proved; `headers` carry
/// the Account session proof. An unresolvable session is an error,
/// never a default actor.
pub trait HospitalityTaxDocumentsSessionPort: Send + Sync {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> HospitalityTaxDocumentsSessionFuture<'a>;
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_HOSPITALITY_TAX_DOCUMENTS_UNAVAILABLE",
        "The hospitality tax document store is unavailable.",
    )
}

fn to_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// Fail-closed session port: no session, no actor, no owner call.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailableHospitalityTaxDocumentsSessionPort;

impl HospitalityTaxDocumentsSessionPort for UnavailableHospitalityTaxDocumentsSessionPort {
    fn resolve<'a>(
        &'a self,
        _host: &'a str,
        _holding_slug: &'a str,
        _headers: &'a HeaderMap,
    ) -> HospitalityTaxDocumentsSessionFuture<'a> {
        Box::pin(async move { Err(unavailable()) })
    }
}

/// Typed bridge facts handed to the composition session resolver: the
/// exact `x-erpx-context-*` / `x-erpx-workspace-*` header facts the
/// retained TS bridge sent, plus the raw session cookie. The resolver
/// must bind the returned session to these facts; this port re-checks
/// the id facts it can compare owner-locally.
#[derive(Clone, Copy, Debug)]
pub struct HospitalityTaxDocumentsSessionContext<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub company_id: Option<&'a str>,
    pub assignment_id: Option<&'a str>,
    pub revision: Option<i64>,
    pub assignment_version: Option<i64>,
    pub branch_slug: Option<&'a str>,
    pub department_slug: Option<&'a str>,
    pub cookie: Option<&'a str>,
}

/// Composition-owned session proof (session cookie + selected work
/// context -> [`HospitalityTaxDocumentsSession`]). Session resolution
/// is not Finance-owned, so the default fails closed: an unbound
/// resolver never fabricates an actor, a Company or a permission.
pub trait HospitalityTaxDocumentsSessionResolver: Send + Sync {
    fn resolve<'a>(
        &'a self,
        _context: HospitalityTaxDocumentsSessionContext<'a>,
    ) -> HospitalityTaxDocumentsSessionFuture<'a> {
        Box::pin(async move { Err(unavailable()) })
    }
}

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_REVISION: HeaderName = HeaderName::from_static("x-erpx-context-revision");
const CONTEXT_ASSIGNMENT_VERSION: HeaderName =
    HeaderName::from_static("x-erpx-context-assignment-version");
const WORKSPACE_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const WORKSPACE_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");

fn session_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "FINANCE_HOSPITALITY_TAX_DOCUMENTS_SESSION_REQUIRED",
        "Your session could not be confirmed for hospitality tax documents.",
    )
}

fn session_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FINANCE_HOSPITALITY_TAX_DOCUMENTS_SESSION_MISMATCH",
        "The Finance session does not match this request context.",
    )
}

fn unique_header(
    headers: &HeaderMap,
    name: HeaderName,
) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(session_required());
    }
    first
        .map(|value| value.to_str().map_err(|_| session_required()))
        .transpose()
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && !value.chars().any(char::is_control)
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b':'))
}

fn valid_slug(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 128
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

fn context_revision(value: Option<&str>) -> Result<Option<i64>, BusinessError> {
    let Some(value) = value else {
        return Ok(None);
    };
    if value.is_empty() || value.chars().count() > 19 || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(session_required());
    }
    value
        .parse::<i64>()
        .map(Some)
        .map_err(|_| session_required())
}

fn required_id(headers: &HeaderMap, name: HeaderName) -> Result<&str, BusinessError> {
    unique_header(headers, name)?
        .filter(|value| valid_id(value))
        .ok_or_else(session_required)
}

fn optional_slug(
    headers: &HeaderMap,
    name: HeaderName,
) -> Result<Option<&str>, BusinessError> {
    let value = unique_header(headers, name)?;
    match value {
        None => Ok(None),
        Some(value) if valid_slug(value) => Ok(Some(value)),
        Some(_) => Err(session_required()),
    }
}

/// Parse the bridge facts fail-closed: a duplicate or malformed
/// selector is an error, never a dropped narrowing.
fn session_context<'a>(
    host: &'a str,
    holding_slug: &'a str,
    headers: &'a HeaderMap,
) -> Result<HospitalityTaxDocumentsSessionContext<'a>, BusinessError> {
    if host.is_empty()
        || host.chars().count() > 253
        || host.chars().any(char::is_control)
        || !valid_slug(holding_slug)
    {
        return Err(session_required());
    }
    let cookie = unique_header(headers, header::COOKIE)?;
    if cookie.is_some_and(|value| value.chars().count() > 8192) {
        return Err(session_required());
    }
    Ok(HospitalityTaxDocumentsSessionContext {
        host,
        holding_slug,
        company_id: Some(required_id(headers, CONTEXT_COMPANY)?),
        assignment_id: Some(required_id(headers, CONTEXT_ASSIGNMENT)?),
        revision: context_revision(unique_header(headers, CONTEXT_REVISION)?)?,
        assignment_version: context_revision(unique_header(headers, CONTEXT_ASSIGNMENT_VERSION)?)?,
        branch_slug: optional_slug(headers, WORKSPACE_BRANCH)?,
        department_slug: optional_slug(headers, WORKSPACE_DEPARTMENT)?,
        cookie,
    })
}

/// Real session port lead can bind: parse the bridge facts, delegate
/// the session proof to the composition resolver, then fail closed
/// when the resolved session contradicts the Company, assignment,
/// revision or assignment-version facts. Workspace slugs are not
/// compared here (the resolver owns slug-to-workspace resolution);
/// the use-case invoice-scope gate still hides other-branch invoices.
pub struct BridgeHospitalityTaxDocumentsSessionPort {
    resolver: Arc<dyn HospitalityTaxDocumentsSessionResolver>,
}

impl BridgeHospitalityTaxDocumentsSessionPort {
    pub fn new(resolver: Arc<dyn HospitalityTaxDocumentsSessionResolver>) -> Self {
        Self { resolver }
    }
}

impl HospitalityTaxDocumentsSessionPort for BridgeHospitalityTaxDocumentsSessionPort {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> HospitalityTaxDocumentsSessionFuture<'a> {
        let context = session_context(host, holding_slug, headers);
        Box::pin(async move {
            let context = context?;
            let session = self.resolver.resolve(context).await?;
            let mismatch = |expected: Option<&str>, actual: &str| {
                expected.is_some_and(|value| value != actual)
            };
            if mismatch(context.company_id, &session.actor.company_id)
                || mismatch(context.assignment_id, &session.assignment_id)
                || context
                    .revision
                    .is_some_and(|value| value != session.revision)
                || context
                    .assignment_version
                    .is_some_and(|value| value != session.assignment_version)
            {
                return Err(session_mismatch());
            }
            Ok(session)
        })
    }
}

/// Finance owner backend for the hospitality tax-document GET view and
/// POST command. Compose with a real
/// [`HospitalityTaxDocumentsSessionPort`] and the Holding pool, or use
/// [`Self::fail_closed`] until composition wires them.
pub struct HospitalityTaxDocumentsBackend {
    pool: Option<DatabasePool>,
    sessions: Arc<dyn HospitalityTaxDocumentsSessionPort>,
    enabled: Arc<dyn TaxDocumentEnabledPort>,
}

impl HospitalityTaxDocumentsBackend {
    pub fn new(
        pool: DatabasePool,
        sessions: Arc<dyn HospitalityTaxDocumentsSessionPort>,
        enabled: Arc<dyn TaxDocumentEnabledPort>,
    ) -> Self {
        Self {
            pool: Some(pool),
            sessions,
            enabled,
        }
    }

    /// Production binding for composition: the Holding pool behind the
    /// bridge session port over the composition session resolver.
    pub fn with_bridge_resolver(
        pool: DatabasePool,
        resolver: Arc<dyn HospitalityTaxDocumentsSessionResolver>,
        enabled: Arc<dyn TaxDocumentEnabledPort>,
    ) -> Self {
        Self::new(
            pool,
            Arc::new(BridgeHospitalityTaxDocumentsSessionPort::new(resolver)),
            enabled,
        )
    }

    /// Every request fails closed unavailable before any session or
    /// owner function is trusted.
    pub fn fail_closed() -> Self {
        Self {
            pool: None,
            sessions: Arc::new(UnavailableHospitalityTaxDocumentsSessionPort),
            enabled: Arc::new(UnavailableTaxDocumentEnabledPort),
        }
    }

    fn unit(&self) -> Result<PgUnitOfWork, BusinessError> {
        self.pool
            .clone()
            .map(PgUnitOfWork::new)
            .ok_or_else(unavailable)
    }

    async fn resolve(
        &self,
        host: &str,
        holding_slug: &str,
        headers: &HeaderMap,
    ) -> Result<HospitalityTaxDocumentsSession, BusinessError> {
        self.sessions.resolve(host, holding_slug, headers).await
    }
}

impl HospitalityTaxDocumentsHttpBackend for HospitalityTaxDocumentsBackend {
    fn tax_document_view<'a>(
        &'a self,
        request: HospitalityTaxDocumentsHttpViewRequest<'a>,
    ) -> HospitalityTaxDocumentsHttpFuture<'a, TaxDocumentView> {
        Box::pin(async move {
            let session = self
                .resolve(request.host, request.holding_slug, request.headers)
                .await?;
            let actor = session.actor.clone();
            let invoice_id = request.invoice_id.clone();
            let enabled = self.enabled.clone();
            self.unit()?
                .run::<TaxDocumentView, BusinessError, _>(
                    TransactionOptions::default(),
                    move |connection| {
                        let actor = actor.clone();
                        let invoice_id = invoice_id.clone();
                        let enabled = enabled.clone();
                        Box::pin(async move {
                            let ports = PgTaxDocumentPorts::new(connection, Some(enabled));
                            HospitalityTaxDocuments::new(ports)
                                .tax_document_view(&actor, &invoice_id)
                                .await
                                .map_err(PgTransactionError::Business)
                        })
                    },
                )
                .await
                .map_err(to_business)
        })
    }

    fn tax_document_command<'a>(
        &'a self,
        request: HospitalityTaxDocumentsHttpCommandRequest<'a>,
    ) -> HospitalityTaxDocumentsHttpFuture<'a, TaxDocumentResult> {
        Box::pin(async move {
            let session = self
                .resolve(request.host, request.holding_slug, request.headers)
                .await?;
            let actor = session.actor.clone();
            let command = request.command.clone();
            let key = request.key.clone();
            let enabled = self.enabled.clone();
            self.unit()?
                .run::<TaxDocumentResult, BusinessError, _>(
                    TransactionOptions::default(),
                    move |connection| {
                        let actor = actor.clone();
                        let command = command.clone();
                        let key = key.clone();
                        let enabled = enabled.clone();
                        Box::pin(async move {
                            let ports = PgTaxDocumentPorts::new(connection, Some(enabled));
                            HospitalityTaxDocuments::new(ports)
                                .tax_document_command(&actor, command, &key)
                                .await
                                .map_err(PgTransactionError::Business)
                        })
                    },
                )
                .await
                .map_err(to_business)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::hospitality_tax_documents::TaxDocumentCommand;
    use erpx_platform_runtime_server::public::http_support::HeaderValue;

    fn actor() -> TaxDocumentActor {
        TaxDocumentActor {
            user_id: "user-1".to_owned(),
            company_id: "company-1".to_owned(),
            branch_id: None,
            department_id: None,
            beta: false,
            permissions: vec!["finance.read".to_owned()],
        }
    }

    fn session() -> HospitalityTaxDocumentsSession {
        HospitalityTaxDocumentsSession::new(actor(), "assignment-1".to_owned(), 1, 1)
    }

    struct FixedSession(HospitalityTaxDocumentsSession);

    impl HospitalityTaxDocumentsSessionPort for FixedSession {
        fn resolve<'a>(
            &'a self,
            _host: &'a str,
            _holding_slug: &'a str,
            _headers: &'a HeaderMap,
        ) -> HospitalityTaxDocumentsSessionFuture<'a> {
            let session = self.0.clone();
            Box::pin(async move { Ok(session) })
        }
    }

    struct FixedResolver(HospitalityTaxDocumentsSession);

    impl HospitalityTaxDocumentsSessionResolver for FixedResolver {
        fn resolve<'a>(
            &'a self,
            _context: HospitalityTaxDocumentsSessionContext<'a>,
        ) -> HospitalityTaxDocumentsSessionFuture<'a> {
            let session = self.0.clone();
            Box::pin(async move { Ok(session) })
        }
    }

    struct DefaultResolver;

    impl HospitalityTaxDocumentsSessionResolver for DefaultResolver {}

    fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.insert(
                HeaderName::from_bytes(name.as_bytes()).unwrap(),
                HeaderValue::from_str(value).unwrap(),
            );
        }
        map
    }

    fn bridge_headers(company: &str) -> HeaderMap {
        headers(&[
            ("x-erpx-context-company", company),
            ("x-erpx-context-assignment", "assignment-1"),
            ("x-erpx-context-revision", "1"),
            ("x-erpx-context-assignment-version", "1"),
        ])
    }

    fn view_request<'a>(headers: &'a HeaderMap) -> HospitalityTaxDocumentsHttpViewRequest<'a> {
        HospitalityTaxDocumentsHttpViewRequest {
            host: "acme.jesadakorn.com",
            holding_slug: "acme",
            headers,
            invoice_id: "00000000-0000-4000-8000-000000000001".to_owned(),
        }
    }

    fn command_request<'a>(
        headers: &'a HeaderMap,
    ) -> HospitalityTaxDocumentsHttpCommandRequest<'a> {
        HospitalityTaxDocumentsHttpCommandRequest {
            host: "acme.jesadakorn.com",
            holding_slug: "acme",
            headers,
            command: TaxDocumentCommand::Verify {
                invoice_id: "00000000-0000-4000-8000-000000000001".to_owned(),
                document_id: "00000000-0000-4000-8000-000000000002".to_owned(),
                expected_version: 1,
            },
            key: "abcd1234".to_owned(),
        }
    }

    #[tokio::test]
    async fn fail_closed_backend_refuses_before_owner_call() {
        let backend = HospitalityTaxDocumentsBackend::fail_closed();
        let map = headers(&[]);
        let error = backend
            .tax_document_view(view_request(&map))
            .await
            .unwrap_err();
        assert_eq!(error.code, "FINANCE_HOSPITALITY_TAX_DOCUMENTS_UNAVAILABLE");

        let error = backend
            .tax_document_command(command_request(&map))
            .await
            .unwrap_err();
        assert_eq!(error.code, "FINANCE_HOSPITALITY_TAX_DOCUMENTS_UNAVAILABLE");
    }

    #[tokio::test]
    async fn resolved_session_without_pool_fails_at_unit() {
        // No pool: a resolved session still fails closed at the unit,
        // which keeps these wiring tests free of any database.
        let backend = HospitalityTaxDocumentsBackend {
            pool: None,
            sessions: Arc::new(FixedSession(session())),
            enabled: Arc::new(UnavailableTaxDocumentEnabledPort),
        };
        let map = headers(&[]);
        let error = backend
            .tax_document_view(view_request(&map))
            .await
            .unwrap_err();
        assert_eq!(error.code, "FINANCE_HOSPITALITY_TAX_DOCUMENTS_UNAVAILABLE");

        let error = backend
            .tax_document_command(command_request(&map))
            .await
            .unwrap_err();
        assert_eq!(error.code, "FINANCE_HOSPITALITY_TAX_DOCUMENTS_UNAVAILABLE");
    }

    #[tokio::test]
    async fn bridge_port_requires_context_and_checks_facts() {
        let port =
            BridgeHospitalityTaxDocumentsSessionPort::new(Arc::new(FixedResolver(session())));

        let empty = headers(&[]);
        let error = port
            .resolve("acme.jesadakorn.com", "acme", &empty)
            .await
            .unwrap_err();
        assert_eq!(
            error.code,
            "FINANCE_HOSPITALITY_TAX_DOCUMENTS_SESSION_REQUIRED"
        );

        let wrong_company = bridge_headers("company-2");
        let error = port
            .resolve("acme.jesadakorn.com", "acme", &wrong_company)
            .await
            .unwrap_err();
        assert_eq!(
            error.code,
            "FINANCE_HOSPITALITY_TAX_DOCUMENTS_SESSION_MISMATCH"
        );

        let matching = bridge_headers("company-1");
        let resolved = port
            .resolve("acme.jesadakorn.com", "acme", &matching)
            .await
            .unwrap();
        assert_eq!(resolved.actor.company_id, "company-1");
        assert_eq!(resolved.assignment_id, "assignment-1");
    }

    #[tokio::test]
    async fn bridge_default_resolver_fails_closed() {
        let port = BridgeHospitalityTaxDocumentsSessionPort::new(Arc::new(DefaultResolver));
        let map = bridge_headers("company-1");
        let error = port
            .resolve("acme.jesadakorn.com", "acme", &map)
            .await
            .unwrap_err();
        assert_eq!(error.code, "FINANCE_HOSPITALITY_TAX_DOCUMENTS_UNAVAILABLE");
    }
}
