//! Owner-local HTTP ingress for the native POS startup discovery read.
//!
//! Exact native counterpart of the retained TypeScript
//! `GET /api/v1/holdings/{holdingSlug}/pos/startup` route: the three owner
//! reads (`posStartupPrerequisites`, `posPostingSetup`,
//! `posStartupWorkspace`) run in declaration order and the response is
//! `{data:{prerequisites,mapping,workspace}}` with `private, no-store`.
//! Transport facts only: registered Host/Holding target, exact origin when
//! present, the selected Company header and business-error mapping. The
//! retained GET takes no query, body, origin requirement or idempotency key,
//! so none is required here. Normal Account session resolution (`require-
//! WorkContext`), authority/purchase checks, context-key derivation and the
//! Finance/Commerce/POS SQL reads remain composition responsibilities behind
//! [`PosStartupHttpBackend`]; this router never mints a session, actor or
//! entitlement and never runs SQL.
use crate::domain::startup::{
    PostingSetupView, PrerequisitesView, StartupWorkspaceView, startup_value, valid_mapping,
    valid_prerequisites, valid_workspace,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

pub const STARTUP_PATH: &str = "/api/v1/holdings/{holding_slug}/pos/startup";

pub type StartupHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Copy)]
pub struct StartupHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

/// Composition-owned Account session, authority, purchase admission and the
/// three owner reads. The router never derives a permission, Company,
/// purchase or context key.
pub trait PosStartupHttpBackend: Send + Sync {
    /// Configured Company authority for dispatch. The incoming selector only
    /// chooses this backend; normal Account authorization still admits reads.
    fn company_id(&self) -> &str;

    /// Finance `posStartupPrerequisites` read.
    fn prerequisites<'a>(
        &'a self,
        request: StartupHttpRequest<'a>,
    ) -> StartupHttpFuture<'a, PrerequisitesView>;

    /// Commerce `posPostingSetup` read.
    fn mapping<'a>(
        &'a self,
        request: StartupHttpRequest<'a>,
    ) -> StartupHttpFuture<'a, PostingSetupView>;

    /// POS `posStartupWorkspace` read.
    fn workspace<'a>(
        &'a self,
        request: StartupHttpRequest<'a>,
    ) -> StartupHttpFuture<'a, StartupWorkspaceView>;
}

pub struct PosStartupHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn PosStartupHttpBackend>,
}

pub struct PosStartupHttpState {
    targets: BTreeMap<(String, String, String), PosStartupHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "POS_STARTUP_REQUEST_INVALID",
        "Use one unambiguous POS startup request.",
    )
}

fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_STARTUP_SOURCE_INVALID",
        "The POS startup views could not be read back.",
    )
}

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(request_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| request_invalid()))
        .transpose()
}

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (rest, None),
        };
        !host.is_empty()
            && !host
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
            && port.is_none_or(|port| {
                (1..=5).contains(&port.chars().count())
                    && port.bytes().all(|byte| byte.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
            })
    })
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

impl PosStartupHttpState {
    pub fn new(targets: Vec<PosStartupHttpTarget>) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || !valid_slug(&target.holding_slug)
                || !valid_origin(&target.origin)
                || CompanyId::new(target.backend.company_id()).is_err()
                || configured
                    .insert(
                        (
                            target.host.clone(),
                            target.holding_slug.clone(),
                            target.backend.company_id().to_owned(),
                        ),
                        target,
                    )
                    .is_some()
            {
                return Err(BusinessError::invalid(
                    "POS_STARTUP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self {
            targets: configured,
        })
    }

    /// Exact GET handler used by both the Router and owner tests.
    pub async fn read(&self, headers: &HeaderMap, holding_slug: &str) -> Response {
        match self.read_inner(headers, holding_slug).await {
            Ok(value) => bounded(value),
            Err(error) => error_response(error),
        }
    }

    async fn read_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
    ) -> Result<serde_json::Value, BusinessError> {
        let host = unique_header(headers, header::HOST.as_str())?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let company = unique_header(headers, "x-erpx-context-company")?
            .filter(|value| CompanyId::new(*value).is_ok())
            .ok_or_else(request_invalid)?;
        let target = self
            .targets
            .get(&(host.to_owned(), holding_slug.to_owned(), company.to_owned()))
            .ok_or_else(missing)?;
        if unique_header(headers, header::ORIGIN.as_str())?
            .is_some_and(|value| value != target.origin)
        {
            return Err(origin_forbidden());
        }
        let request = StartupHttpRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            headers,
        };
        let prerequisites = target.backend.prerequisites(request).await?;
        if !valid_prerequisites(&prerequisites, company) {
            return Err(source_invalid());
        }
        let mapping = target.backend.mapping(request).await?;
        if !valid_mapping(&mapping, company) {
            return Err(source_invalid());
        }
        let workspace = target.backend.workspace(request).await?;
        if !valid_workspace(&workspace, company) {
            return Err(source_invalid());
        }
        Ok(startup_value(&prerequisites, &mapping, &workspace))
    }
}

fn status_code(kind: FailureKind) -> StatusCode {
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
        status_code(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn bounded(value: serde_json::Value) -> Response {
    let mut response = (StatusCode::OK, Json(value)).into_response();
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

pub fn pos_startup_router(targets: Vec<PosStartupHttpTarget>) -> Result<Router, BusinessError> {
    Ok(Router::new()
        .route(STARTUP_PATH, get(read_startup))
        .with_state(Arc::new(PosStartupHttpState::new(targets)?)))
}

async fn read_startup(
    State(state): State<Arc<PosStartupHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    state.read(request.headers(), &slug).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::startup::{
        ExpectedSalesDefaults, MappingUnavailable, PrerequisitesUnavailable, StartupAccount,
        StartupBankAccount, StartupBranch, StartupChart, StartupPeriod, StartupProduct,
        StartupRate, StartupRegister, StartupWarehouse, WorkspaceUnavailable,
    };
    use erpx_platform_runtime_server::public::http_support::body::to_bytes;
    use std::sync::Mutex;

    const KEY: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    #[derive(Default)]
    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
        fail_at: Option<&'static str>,
        wrong_company_at: Option<&'static str>,
    }

    fn prerequisites(company: &str) -> PrerequisitesView {
        PrerequisitesView {
            company_id: company.to_owned(),
            available: true,
            configured: Some(false),
            context_key: Some(KEY.to_owned()),
            can_create_chart: true,
            can_create_account: true,
            can_create_period: true,
            can_confirm_rate: false,
            unsupported_existing_mapping: false,
            charts: vec![StartupChart {
                id: "chart-1".to_owned(),
                name: "Main".to_owned(),
                base_currency: "THB".to_owned(),
            }],
            accounts: vec![StartupAccount {
                id: "acc-1".to_owned(),
                chart_id: "chart-1".to_owned(),
                code: "1000".to_owned(),
                name: "Cash".to_owned(),
                category: "asset".to_owned(),
                currency: "THB".to_owned(),
                control_kind: "bank".to_owned(),
            }],
            periods: vec![StartupPeriod {
                id: "per-1".to_owned(),
                name: "2027".to_owned(),
                start_date: "2027-01-01".to_owned(),
                end_date: "2027-12-31".to_owned(),
                state: "open".to_owned(),
                version: 2,
            }],
            rates: vec![StartupRate {
                id: "rate-1".to_owned(),
                currency: "THB".to_owned(),
                effective_date: "2027-01-01".to_owned(),
                currency_per_usd: "36.5".to_owned(),
                confirmed_at: 1767225600000,
            }],
            unavailable_reason: None,
        }
    }

    fn mapping(company: &str) -> PostingSetupView {
        PostingSetupView {
            company_id: company.to_owned(),
            available: true,
            configured: Some(false),
            version: Some(0),
            can_configure: true,
            context_key: Some(KEY.to_owned()),
            configuration: None,
            charts: Vec::new(),
            accounts: Vec::new(),
            expected_sales_defaults: Some(ExpectedSalesDefaults {
                id: "defaults".to_owned(),
                version: 3,
            }),
            requires_approved_defaults: false,
            unsupported_existing_mapping: false,
            unavailable_reason: None,
        }
    }

    fn workspace(company: &str) -> StartupWorkspaceView {
        StartupWorkspaceView {
            company_id: company.to_owned(),
            available: true,
            context_key: Some(KEY.to_owned()),
            document_currency: Some("THB".to_owned()),
            can_create_warehouse: true,
            can_create_product: true,
            can_prepare_initial_stock: false,
            can_bootstrap: false,
            can_configure_catalogue: false,
            can_approve_accounting: false,
            configured: Some(false),
            settings_version: None,
            accounting_prepared: false,
            accounting_approved: false,
            bank_accounts: vec![StartupBankAccount {
                id: "bank-1".to_owned(),
                code: "001".to_owned(),
                name: "Main bank".to_owned(),
            }],
            branches: vec![StartupBranch {
                id: "branch-1".to_owned(),
                name: "HQ".to_owned(),
            }],
            warehouses: vec![StartupWarehouse {
                id: "wh-1".to_owned(),
                branch_id: "branch-1".to_owned(),
                code: "WH1".to_owned(),
                name: "Store".to_owned(),
                status: "active".to_owned(),
                version: 2,
            }],
            products: vec![StartupProduct {
                id: "prod-1".to_owned(),
                sku: "SKU-1".to_owned(),
                name: "Rice".to_owned(),
                item_type: "goods".to_owned(),
                tracking_mode: "stock".to_owned(),
                unit: "piece".to_owned(),
                price_minor: 1250,
                tax_bps: 700,
                status: "active".to_owned(),
                version: 4,
            }],
            registers: vec![StartupRegister {
                id: "reg-1".to_owned(),
                branch_id: "branch-1".to_owned(),
                warehouse_id: "wh-1".to_owned(),
                name: "Front".to_owned(),
                mode: "restaurant".to_owned(),
                active: true,
                version: 2,
            }],
            unavailable_reason: None,
        }
    }

    fn company_for(probe: &Probe, at: &'static str) -> String {
        if probe.wrong_company_at == Some(at) {
            "other".to_owned()
        } else {
            "company".to_owned()
        }
    }

    impl PosStartupHttpBackend for Probe {
        fn company_id(&self) -> &str {
            "company"
        }

        fn prerequisites<'a>(
            &'a self,
            request: StartupHttpRequest<'a>,
        ) -> StartupHttpFuture<'a, PrerequisitesView> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "prerequisites|{}|{}",
                    request.host, request.holding_slug
                ));
                if self.fail_at == Some("prerequisites") {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "PROBE_FORBIDDEN",
                        "Probe denied.",
                    ));
                }
                Ok(prerequisites(&company_for(self, "prerequisites")))
            })
        }

        fn mapping<'a>(
            &'a self,
            request: StartupHttpRequest<'a>,
        ) -> StartupHttpFuture<'a, PostingSetupView> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("mapping|{}|{}", request.host, request.holding_slug));
                if self.fail_at == Some("mapping") {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "PROBE_FORBIDDEN",
                        "Probe denied.",
                    ));
                }
                Ok(mapping(&company_for(self, "mapping")))
            })
        }

        fn workspace<'a>(
            &'a self,
            request: StartupHttpRequest<'a>,
        ) -> StartupHttpFuture<'a, StartupWorkspaceView> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "workspace|{}|{}",
                    request.host, request.holding_slug
                ));
                if self.fail_at == Some("workspace") {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "PROBE_FORBIDDEN",
                        "Probe denied.",
                    ));
                }
                Ok(workspace(&company_for(self, "workspace")))
            })
        }
    }

    fn state(probe: Arc<Probe>) -> PosStartupHttpState {
        PosStartupHttpState::new(vec![PosStartupHttpTarget {
            host: "acme.example.test".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.example.test".to_owned(),
            backend: probe,
        }])
        .unwrap()
    }

    fn headers(overrides: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in [
            ("host", "acme.example.test"),
            ("origin", "https://acme.example.test"),
            ("x-erpx-context-company", "company"),
        ] {
            headers.insert(name, HeaderValue::from_static(value));
        }
        for (name, value) in overrides {
            headers.insert(*name, HeaderValue::from_static(value));
        }
        headers
    }

    async fn body(response: Response) -> serde_json::Value {
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[tokio::test]
    async fn exact_get_returns_three_view_envelope_in_declaration_order() {
        let probe = Arc::new(Probe::default());
        let seen = probe.seen.clone();
        let response = state(probe).read(&headers(&[]), "acme").await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
        let value = body(response).await;
        assert_eq!(value.as_object().unwrap().len(), 1);
        assert_eq!(value["data"].as_object().unwrap().len(), 3);
        assert_eq!(
            value["data"]["prerequisites"]["charts"][0]["baseCurrency"],
            "THB"
        );
        assert_eq!(value["data"]["mapping"]["version"], 0);
        assert_eq!(
            value["data"]["mapping"]["configuration"],
            serde_json::Value::Null
        );
        assert_eq!(value["data"]["workspace"]["registers"][0]["id"], "reg-1");
        assert_eq!(value["data"]["workspace"]["companyId"], "company");
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                "prerequisites|acme.example.test|acme",
                "mapping|acme.example.test|acme",
                "workspace|acme.example.test|acme",
            ]
        );
    }

    #[tokio::test]
    async fn absent_origin_passes_like_retained_get() {
        let mut headers = headers(&[]);
        headers.remove("origin");
        let response = state(Arc::new(Probe::default()))
            .read(&headers, "acme")
            .await;
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn unknown_target_missing_company_and_bad_origin_fail_closed() {
        let probe = Arc::new(Probe::default());
        let unknown = state(probe.clone()).read(&headers(&[]), "other").await;
        assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
        assert_eq!(body(unknown).await["error"]["code"], "NOT_FOUND");
        let mut no_company = headers(&[]);
        no_company.remove("x-erpx-context-company");
        let missing_company = state(probe.clone()).read(&no_company, "acme").await;
        assert_eq!(missing_company.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            body(missing_company).await["error"]["code"],
            "POS_STARTUP_REQUEST_INVALID"
        );
        let bad_origin = state(probe)
            .read(&headers(&[("origin", "https://evil.example.test")]), "acme")
            .await;
        assert_eq!(bad_origin.status(), StatusCode::FORBIDDEN);
        assert_eq!(body(bad_origin).await["error"]["code"], "ORIGIN_FORBIDDEN");
    }

    #[tokio::test]
    async fn backend_error_and_wrong_company_view_fail_closed() {
        let failing = state(Arc::new(Probe {
            fail_at: Some("mapping"),
            ..Probe::default()
        }));
        let failed = failing.read(&headers(&[]), "acme").await;
        assert_eq!(failed.status(), StatusCode::FORBIDDEN);
        assert_eq!(body(failed).await["error"]["code"], "PROBE_FORBIDDEN");
        let wrong = state(Arc::new(Probe {
            wrong_company_at: Some("workspace"),
            ..Probe::default()
        }));
        let invalid = wrong.read(&headers(&[]), "acme").await;
        assert_eq!(invalid.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            body(invalid).await["error"]["code"],
            "POS_STARTUP_SOURCE_INVALID"
        );
    }

    #[test]
    fn duplicate_config_targets_are_rejected() {
        let backend = Arc::new(Probe::default()) as Arc<dyn PosStartupHttpBackend>;
        let target = || PosStartupHttpTarget {
            host: "acme.example.test".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.example.test".to_owned(),
            backend: backend.clone(),
        };
        assert!(PosStartupHttpState::new(vec![target()]).is_ok());
        assert!(PosStartupHttpState::new(vec![target(), target()]).is_err());
        assert!(PosStartupHttpState::new(vec![]).is_ok());
    }

    #[test]
    fn unavailable_fixtures_stay_valid() {
        assert!(valid_prerequisites(
            &PrerequisitesView::unavailable(
                "company".into(),
                PrerequisitesUnavailable::AuthorityRequired
            ),
            "company"
        ));
        assert!(valid_mapping(
            &PostingSetupView::unavailable("company".into(), MappingUnavailable::PurchaseRequired),
            "company"
        ));
        assert!(valid_workspace(
            &StartupWorkspaceView::unavailable(
                "company".into(),
                WorkspaceUnavailable::PurchaseRequired
            ),
            "company"
        ));
    }

    #[tokio::test]
    async fn duplicate_or_invalid_dispatch_headers_fail_closed() {
        let probe = Arc::new(Probe::default());
        let mut duplicate_company = headers(&[]);
        duplicate_company.append(
            "x-erpx-context-company",
            HeaderValue::from_static("company"),
        );
        let duplicate = state(probe.clone())
            .read(&duplicate_company, "acme")
            .await;
        assert_eq!(duplicate.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            body(duplicate).await["error"]["code"],
            "POS_STARTUP_REQUEST_INVALID"
        );
        let mut duplicate_host = headers(&[]);
        duplicate_host.append("host", HeaderValue::from_static("acme.example.test"));
        let duplicate = state(probe.clone()).read(&duplicate_host, "acme").await;
        assert_eq!(duplicate.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let mut duplicate_origin = headers(&[]);
        duplicate_origin.append(
            "origin",
            HeaderValue::from_static("https://acme.example.test"),
        );
        let duplicate = state(probe.clone()).read(&duplicate_origin, "acme").await;
        assert_eq!(duplicate.status(), StatusCode::UNPROCESSABLE_ENTITY);
        // CompanyId accepts any bounded identifier, so an unregistered
        // company simply misses every configured target: fail-closed 404.
        let unregistered_company = state(probe)
            .read(&headers(&[("x-erpx-context-company", "other-company")]), "acme")
            .await;
        assert_eq!(unregistered_company.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            body(unregistered_company).await["error"]["code"],
            "NOT_FOUND"
        );
    }

    #[tokio::test]
    async fn wrong_company_prerequisites_or_mapping_view_fails_closed() {
        for at in ["prerequisites", "mapping"] {
            let wrong = state(Arc::new(Probe {
                wrong_company_at: Some(at),
                ..Probe::default()
            }));
            let response = wrong.read(&headers(&[]), "acme").await;
            assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
            assert_eq!(
                body(response).await["error"]["code"],
                "POS_STARTUP_SOURCE_INVALID"
            );
        }
    }

    #[tokio::test]
    async fn first_backend_error_short_circuits_later_reads() {
        let probe = Arc::new(Probe {
            fail_at: Some("prerequisites"),
            ..Probe::default()
        });
        let seen = probe.seen.clone();
        let response = state(probe).read(&headers(&[]), "acme").await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            ["prerequisites|acme.example.test|acme"]
        );
        let probe = Arc::new(Probe {
            fail_at: Some("mapping"),
            ..Probe::default()
        });
        let seen = probe.seen.clone();
        let response = state(probe).read(&headers(&[]), "acme").await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                "prerequisites|acme.example.test|acme",
                "mapping|acme.example.test|acme",
            ]
        );
    }
}
