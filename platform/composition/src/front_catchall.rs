//! Front catch-all composition backend (S0): delegates the authority
//! ports to `FrontAuthorityBackend`, the finance legs to the holdings
//! money backend, and the PMS legs to `PmsHttpFrontExecutor` over a
//! per-request `PmsBackend`. Remaining ports keep the trait's
//! fail-closed defaults until their owning slices bind (waivers are
//! recorded on the register row at cutover).

use std::{collections::BTreeMap, sync::Arc};

use axum::{
    Router,
    extract::{Path, State},
    http::{HeaderName, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use erpx_commercial_server::public::purchases::CommercialCatalogue;
use erpx_finance_server::public::finance_money_http::{
    FinanceMoneyHttpBackend, FinanceMoneyHttpRequest,
};
use erpx_finance_server::public::hospitality_tax_documents::{
    HospitalityTaxDocuments, PgTaxDocumentEnabledPort, PgTaxDocumentPorts, TaxDocumentActor,
    TaxDocumentEnabledPort,
};
use erpx_identity_access_server::public::{
    AccountPolicy, account_holding_bindings::ConfiguredHoldingRegistry,
    effective_authority::HoldingWorkAuthorizer,
};
use erpx_platform_runtime_server::public::{
    http_support::HeaderMap,
    postgres::{DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions},
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use erpx_pms_server::public::front_pms::{PmsFrontContext, PmsFrontExecutor, PmsHttpFrontExecutor};
use erpx_pms_server::public::pms_http::PmsHttpBackend;
use erpx_work_projection_server::public::front_app::FrontAppKind;
use erpx_work_projection_server::public::front_authority_backend::FrontAuthorityBackend;
use erpx_work_projection_server::public::front_catchall::{
    FrontActorFacts, FrontBrandFacts, FrontCatchAllBackend, FrontCatchAllFuture,
    FrontEnsureRoleRequest, FrontHeaderFacts, FrontPreferenceFacts, FrontPreferenceReply,
    FrontRoleStateFacts, FrontSelectRoleReply, FrontSelectRoleRequest, FrontSessionFacts,
    FrontWorkContextRequest,
};
use serde_json::Value;

use crate::finance_journal_detail_http::FinanceJournalReadScopeHeaders;
use crate::finance_journal_environment::FinanceJournalEnvironment;

struct FrontClock(Arc<dyn Clock + Send + Sync>);

impl Clock for FrontClock {
    fn now(&self) -> TimestampMillis {
        self.0.now()
    }
}

fn unavailable(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, code, message)
}

fn to_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        _ => unavailable(
            "FRONT_TAX_DOCUMENT_UNAVAILABLE",
            "The native tax document view is unavailable.",
        ),
    }
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// Materialize the holdings-route `HeaderMap` the bare PMS/finance
/// backends re-derive proof and scope from (cookie proof + audience
/// host/origin + workspace slugs parsed out of the front location).
fn front_headers(facts: &FrontHeaderFacts) -> HeaderMap {
    let mut headers = HeaderMap::new();
    let mut put = |name: &'static str, value: &Option<String>| {
        if let Some(value) = value
            && let Ok(value) = HeaderValue::from_str(value) {
                headers.insert(HeaderName::from_static(name), value);
            }
    };
    put("host", &facts.host);
    put("origin", &facts.origin);
    put("cookie", &facts.cookie);
    put("idempotency-key", &facts.idempotency_key);
    put("content-type", &facts.content_type);
    put("x-erpx-front-company", &facts.front_company);
    put("x-erpx-front-location", &facts.front_location);
    put("x-erpx-handover-version", &facts.handover_version);
    if let Some(location) = &facts.front_location {
        let segments: Vec<&str> = location.split('/').collect();
        let slug_after = |key: &str| {
            segments
                .windows(2)
                .find(|pair| pair[0] == key)
                .map(|pair| pair[1])
                .filter(|slug| valid_slug(slug))
        };
        if let Some(branch) = slug_after("branches").or_else(|| slug_after("branch"))
            && let Ok(value) = HeaderValue::from_str(branch) {
                headers.insert(HeaderName::from_static("x-erpx-workspace-branch"), value);
            }
        if let Some(department) = slug_after("departments").or_else(|| slug_after("department"))
            && let Ok(value) = HeaderValue::from_str(department) {
                headers.insert(
                    HeaderName::from_static("x-erpx-workspace-department"),
                    value,
                );
            }
    }
    headers
}

pub struct FrontCatchAllCompositionBackend {
    authority: Arc<FrontAuthorityBackend>,
    policy: Arc<AccountPolicy>,
    clock: Arc<dyn Clock + Send + Sync>,
    control: DatabasePool,
    holdings_registry: Arc<ConfiguredHoldingRegistry>,
    catalogue: Arc<CommercialCatalogue>,
    environment: FinanceJournalEnvironment,
    tax_production: bool,
    pools_by_slug: BTreeMap<String, DatabasePool>,
    holding_ids_by_slug: BTreeMap<String, String>,
}

impl FrontCatchAllCompositionBackend {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        authority: Arc<FrontAuthorityBackend>,
        policy: Arc<AccountPolicy>,
        clock: Arc<dyn Clock + Send + Sync>,
        control: DatabasePool,
        holdings_registry: Arc<ConfiguredHoldingRegistry>,
        catalogue: Arc<CommercialCatalogue>,
        environment: FinanceJournalEnvironment,
        tax_production: bool,
        pools_by_slug: Vec<(String, DatabasePool)>,
        holding_ids_by_slug: Vec<(String, String)>,
    ) -> Self {
        Self {
            authority,
            policy,
            clock,
            control,
            holdings_registry,
            catalogue,
            environment,
            tax_production,
            pools_by_slug: pools_by_slug.into_iter().collect(),
            holding_ids_by_slug: holding_ids_by_slug.into_iter().collect(),
        }
    }

    fn pool(&self, holding_slug: &str) -> Result<DatabasePool, BusinessError> {
        self.pools_by_slug
            .get(holding_slug)
            .cloned()
            .ok_or_else(|| {
                unavailable(
                    "FRONT_HOLDING_UNAVAILABLE",
                    "The front holding is unavailable.",
                )
            })
    }

    fn authorizer(&self, holding_slug: &str) -> Result<Arc<HoldingWorkAuthorizer>, BusinessError> {
        let holding_id = self
            .holding_ids_by_slug
            .get(holding_slug)
            .cloned()
            .ok_or_else(|| {
                unavailable(
                    "FRONT_HOLDING_UNAVAILABLE",
                    "The front holding is unavailable.",
                )
            })?;
        HoldingWorkAuthorizer::new(
            self.control.clone(),
            self.pool(holding_slug)?,
            HoldingId::new(holding_id)?,
            (*self.policy).clone(),
            self.clock.clone(),
            self.holdings_registry.clone(),
        )
        .map(Arc::new)
        .map_err(|_| {
            unavailable(
                "FRONT_AUTHORITY_UNAVAILABLE",
                "The front authority is unavailable.",
            )
        })
    }

    fn finance_money_backend(
        &self,
        actor: &FrontActorFacts,
    ) -> Result<crate::finance_journal_detail_http::FinanceMoneyBackend<FrontClock>, BusinessError>
    {
        let configuration = crate::finance_journal_detail::FinanceJournalReadConfiguration::new(
            self.environment,
            HoldingId::new(actor.holding_id.clone())?,
            CompanyId::new(actor.company_id.clone())?,
            self.catalogue.clone(),
        )?;
        let service = crate::finance_journal_detail::FinanceJournalDetailService::new(
            self.authorizer(&actor.holding_slug)?,
            configuration,
            Arc::new(FrontClock(self.clock.clone())),
        );
        Ok(
            crate::finance_journal_detail_http::FinanceMoneyBackend::new(
                self.policy.clone(),
                Arc::new(FinanceJournalReadScopeHeaders),
                Arc::new(service),
            ),
        )
    }

    fn pms_executor(
        &self,
        actor: &FrontActorFacts,
        host: &str,
    ) -> Result<PmsHttpFrontExecutor, BusinessError> {
        let mut service = crate::pms::PmsService::new(
            self.authorizer(&actor.holding_slug)?,
            crate::pms::PmsConfiguration::new(
                HoldingId::new(actor.holding_id.clone())?,
                CompanyId::new(actor.company_id.clone())?,
            ),
            Arc::new(FrontClock(self.clock.clone())),
        );
        if let Some(mail) =
            crate::pms::PmsService::<FrontClock>::booking_mail_config(format!("https://{host}"))
        {
            service = service.with_booking_mail_config(mail);
        }
        service = service.with_pool(self.pool(&actor.holding_slug)?);
        let backend = crate::pms::PmsBackend::new(
            self.policy.clone(),
            Arc::new(FinanceJournalReadScopeHeaders),
            Arc::new(service),
        );
        Ok(PmsHttpFrontExecutor::new(
            Arc::new(backend) as Arc<dyn PmsHttpBackend>
        ))
    }
}

impl FrontCatchAllBackend for FrontCatchAllCompositionBackend {
    fn brand<'a>(
        &'a self,
        holding_slug: &'a str,
        company_slug: &'a str,
        headers: &'a FrontHeaderFacts,
    ) -> FrontCatchAllFuture<'a, Option<FrontBrandFacts>> {
        self.authority.brand(holding_slug, company_slug, headers)
    }

    fn ensure_role_state<'a>(
        &'a self,
        request: FrontEnsureRoleRequest<'a>,
    ) -> FrontCatchAllFuture<'a, FrontRoleStateFacts> {
        self.authority.ensure_role_state(request)
    }

    fn role_state<'a>(
        &'a self,
        request: FrontEnsureRoleRequest<'a>,
    ) -> FrontCatchAllFuture<'a, FrontRoleStateFacts> {
        self.authority.role_state(request)
    }

    fn work_context<'a>(
        &'a self,
        request: FrontWorkContextRequest<'a>,
    ) -> FrontCatchAllFuture<'a, FrontActorFacts> {
        self.authority.work_context(request)
    }

    fn session<'a>(
        &'a self,
        headers: &'a FrontHeaderFacts,
    ) -> FrontCatchAllFuture<'a, FrontSessionFacts> {
        self.authority.session(headers)
    }

    fn preference<'a>(
        &'a self,
        facts: FrontPreferenceFacts,
    ) -> FrontCatchAllFuture<'a, FrontPreferenceReply> {
        self.authority.preference(facts)
    }

    fn front_action_ids_for_actor(
        &self,
        app: FrontAppKind,
        actor: &FrontActorFacts,
    ) -> Vec<String> {
        self.authority.front_action_ids_for_actor(app, actor)
    }

    fn select_role<'a>(
        &'a self,
        request: FrontSelectRoleRequest,
    ) -> FrontCatchAllFuture<'a, FrontSelectRoleReply> {
        self.authority.select_role(request)
    }

    fn money_context<'a>(
        &'a self,
        actor: &'a FrontActorFacts,
        headers: &'a FrontHeaderFacts,
    ) -> FrontCatchAllFuture<'a, Value> {
        Box::pin(async move {
            let _host = headers.host.as_deref().unwrap_or_default();
            let host = headers.host.as_deref().unwrap_or_default();
            let headers = front_headers(headers);
            let backend = self.finance_money_backend(actor)?;
            let mut context = backend
                .money_context(FinanceMoneyHttpRequest {
                    host,
                    holding_slug: &actor.holding_slug,
                    headers: &headers,
                })
                .await?;
            // TS GET money spreads {...moneyContext(actor), canConfirmRate:false}.
            context.can_confirm_rate = false;
            serde_json::to_value(&context).map_err(|_| {
                unavailable(
                    "FRONT_MONEY_UNAVAILABLE",
                    "The native money context is unavailable.",
                )
            })
        })
    }

    fn save_money_preference<'a>(
        &'a self,
        actor: &'a FrontActorFacts,
        currency: &'a str,
        key: &'a str,
        headers: &'a FrontHeaderFacts,
    ) -> FrontCatchAllFuture<'a, Value> {
        Box::pin(async move {
            let _host = headers.host.as_deref().unwrap_or_default();
            let host = headers.host.as_deref().unwrap_or_default();
            let headers = front_headers(headers);
            let backend = self.finance_money_backend(actor)?;
            let result = backend
                .save_preference(
                    FinanceMoneyHttpRequest {
                        host,
                        holding_slug: &actor.holding_slug,
                        headers: &headers,
                    },
                    erpx_finance_server::public::company_money::PreferenceInput {
                        currency: currency.to_owned(),
                    },
                    key.to_owned(),
                )
                .await?;
            serde_json::to_value(&result).map_err(|_| {
                unavailable(
                    "FRONT_MONEY_UNAVAILABLE",
                    "The native money context is unavailable.",
                )
            })
        })
    }

    fn front_tax_document<'a>(
        &'a self,
        actor: &'a FrontActorFacts,
        invoice_id: &'a str,
        app: FrontAppKind,
        _headers: &'a FrontHeaderFacts,
    ) -> FrontCatchAllFuture<'a, Value> {
        Box::pin(async move {
            let pool = self.pool(&actor.holding_slug)?;
            let tax_actor = TaxDocumentActor {
                user_id: actor.user_id.clone(),
                company_id: actor.company_id.clone(),
                branch_id: actor.branch_id.clone(),
                department_id: actor.department_id.clone(),
                beta: actor
                    .iam
                    .get("beta")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                permissions: actor
                    .iam
                    .get("permissions")
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default(),
            };
            let enabled: Arc<dyn TaxDocumentEnabledPort> = Arc::new(PgTaxDocumentEnabledPort::new(
                pool.clone(),
                self.tax_production,
            ));
            let invoice_id = invoice_id.to_owned();
            let app = app.as_str().to_owned();
            let view = PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let enabled = enabled.clone();
                    let tax_actor = tax_actor.clone();
                    let invoice_id = invoice_id.clone();
                    let app = app.clone();
                    Box::pin(async move {
                        let ports = PgTaxDocumentPorts::new(connection, Some(enabled));
                        HospitalityTaxDocuments::new(ports)
                            .front_tax_document_view(&tax_actor, &invoice_id, &app)
                            .await
                            .map_err(PgTransactionError::Business)
                    })
                })
                .await
                .map_err(to_business)?;
            serde_json::to_value(&view).map_err(|_| {
                unavailable(
                    "FRONT_TAX_DOCUMENT_UNAVAILABLE",
                    "The native tax document view is unavailable.",
                )
            })
        })
    }

    fn pms_workspace<'a>(
        &'a self,
        actor: &'a FrontActorFacts,
        property: Option<&'a str>,
        day_controls: bool,
        query: &'a [(String, String)],
        headers: &'a FrontHeaderFacts,
    ) -> FrontCatchAllFuture<'a, Value> {
        Box::pin(async move {
            let materialized = front_headers(headers);
            let host = headers.host.as_deref().unwrap_or_default();
            let executor = self.pms_executor(actor, host)?;
            let context = PmsFrontContext {
                host,
                holding_slug: &actor.holding_slug,
                headers: &materialized,
                user_id: &actor.user_id,
            };
            executor
                .pms_workspace(&context, property, day_controls, query)
                .await
        })
    }

    fn booking_change<'a>(
        &'a self,
        actor: &'a FrontActorFacts,
        _holding_slug: &'a str,
        body: Value,
        key: &'a str,
        headers: &'a FrontHeaderFacts,
    ) -> FrontCatchAllFuture<'a, Value> {
        Box::pin(async move {
            let materialized = front_headers(headers);
            let host = headers.host.as_deref().unwrap_or_default();
            let executor = self.pms_executor(actor, host)?;
            let context = PmsFrontContext {
                host,
                holding_slug: &actor.holding_slug,
                headers: &materialized,
                user_id: &actor.user_id,
            };
            executor.booking_change(&context, body, key).await
        })
    }

    fn pms_command<'a>(
        &'a self,
        actor: &'a FrontActorFacts,
        body: Value,
        key: &'a str,
        headers: &'a FrontHeaderFacts,
    ) -> FrontCatchAllFuture<'a, Value> {
        Box::pin(async move {
            let materialized = front_headers(headers);
            let host = headers.host.as_deref().unwrap_or_default();
            let executor = self.pms_executor(actor, host)?;
            let context = PmsFrontContext {
                host,
                holding_slug: &actor.holding_slug,
                headers: &materialized,
                user_id: &actor.user_id,
            };
            executor.pms_command(&context, body, key).await
        })
    }
}

const FRONT_ICON_192: &[u8] = include_bytes!("../../../public/icon-192.png");
const FRONT_ICON_512: &[u8] = include_bytes!("../../../public/icon-512.png");
const FRONT_APPLE_ICON: &[u8] =
    include_bytes!("../../../platform/workplace/src/routes/apple-icon.png");
const FRONT_LOGO: &[u8] = include_bytes!("../../../public/brand/erpx-lockup.svg");

struct FrontBrandAssetsState {
    backend: Arc<dyn FrontCatchAllBackend>,
}

fn front_asset_404() -> Response {
    (StatusCode::NOT_FOUND, "Not found").into_response()
}

fn front_asset(
    body: &[u8],
    content_type: &'static str,
    cache_control: &'static str,
    nosniff: bool,
) -> Response {
    let mut response = body.to_vec().into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(content_type),
    );
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(cache_control),
    );
    if nosniff {
        headers.insert(
            HeaderName::from_static("x-content-type-options"),
            HeaderValue::from_static("nosniff"),
        );
    }
    response
}

async fn front_brand_known(
    backend: &dyn FrontCatchAllBackend,
    holding_slug: &str,
    company_slug: &str,
) -> bool {
    backend
        .brand(
            holding_slug,
            company_slug,
            &FrontHeaderFacts::default(),
        )
        .await
        .map(|brand| brand.is_some())
        .unwrap_or(false)
}

fn front_app_valid(app: &str) -> bool {
    matches!(app, "pos" | "pms")
}

async fn front_icon(
    State(state): State<Arc<FrontBrandAssetsState>>,
    Path((holding_slug, company_slug, app, size)): Path<(String, String, String, String)>,
) -> Response {
    let body = match size.as_str() {
        "192" => FRONT_ICON_192,
        "512" => FRONT_ICON_512,
        _ => return front_asset_404(),
    };
    if !front_app_valid(&app)
        || !front_brand_known(&*state.backend, &holding_slug, &company_slug).await
    {
        return front_asset_404();
    }
    front_asset(body, "image/png", "private, no-store", true)
}

async fn front_apple_icon(
    State(state): State<Arc<FrontBrandAssetsState>>,
    Path((holding_slug, company_slug, app)): Path<(String, String, String)>,
) -> Response {
    if !front_app_valid(&app)
        || !front_brand_known(&*state.backend, &holding_slug, &company_slug).await
    {
        return front_asset_404();
    }
    front_asset(
        FRONT_APPLE_ICON,
        "image/png",
        "private, no-store",
        true,
    )
}

async fn front_logo(
    State(state): State<Arc<FrontBrandAssetsState>>,
    Path((holding_slug, company_slug, _app)): Path<(String, String, String)>,
) -> Response {
    if !front_brand_known(&*state.backend, &holding_slug, &company_slug).await {
        return front_asset_404();
    }
    front_asset(
        FRONT_LOGO,
        "image/svg+xml",
        "private, no-store",
        true,
    )
}

async fn front_manifest(
    State(state): State<Arc<FrontBrandAssetsState>>,
    Path((holding_slug, company_slug, app)): Path<(String, String, String)>,
) -> Response {
    if !front_app_valid(&app)
        || !front_brand_known(&*state.backend, &holding_slug, &company_slug).await
    {
        return front_asset_404();
    }
    let base = format!("/front/{holding_slug}/{company_slug}/{app}/");
    let (name, description, theme_color) = if app == "pos" {
        (
            "POS Front",
            "In-store sales and operations",
            "#137c67",
        )
    } else {
        (
            "PMS Front",
            "Hotel front desk and property management",
            "#3659c9",
        )
    };
    let manifest = serde_json::json!({
        "id": base,
        "name": name,
        "short_name": name,
        "description": description,
        "lang": "th",
        "start_url": base,
        "scope": base,
        "display": "standalone",
        "background_color": "#f4f6fa",
        "theme_color": theme_color,
        "icons": [
            {"src": format!("{base}icon/192"), "sizes": "192x192", "type": "image/png", "purpose": "any"},
            {"src": format!("{base}icon/512"), "sizes": "512x512", "type": "image/png", "purpose": "any"},
            {"src": format!("{base}icon/512"), "sizes": "512x512", "type": "image/png", "purpose": "maskable"},
        ],
    });
    front_asset(
        manifest.to_string().as_bytes(),
        "application/manifest+json; charset=utf-8",
        "private, no-store",
        false,
    )
}

pub fn front_brand_router(backend: Arc<dyn FrontCatchAllBackend>) -> Router {
    Router::new()
        .route(
            "/front/{holding_slug}/{company_slug}/{app}/icon/{size}",
            get(front_icon),
        )
        .route(
            "/front/{holding_slug}/{company_slug}/{app}/apple-icon.png",
            get(front_apple_icon),
        )
        .route(
            "/front/{holding_slug}/{company_slug}/{app}/manifest.webmanifest",
            get(front_manifest),
        )
        .route(
            "/front/{holding_slug}/{company_slug}/{app}/logo",
            get(front_logo),
        )
        .with_state(Arc::new(FrontBrandAssetsState { backend }))
}
