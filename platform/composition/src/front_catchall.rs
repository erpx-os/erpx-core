//! Front catch-all composition backend (S0): delegates the authority
//! ports to `FrontAuthorityBackend`, the finance legs to the holdings
//! money backend, and the PMS legs to `PmsHttpFrontExecutor` over a
//! per-request `PmsBackend`. Remaining ports keep the trait's
//! fail-closed defaults until their owning slices bind (waivers are
//! recorded on the register row at cutover).

use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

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
use erpx_files_server::public::files_wave1b::{RD_FRONT_LOGO_PUBLICATION, sql as files_read_sql};
use erpx_files_server::public::native_media_publications::PublicationFileStore;
use erpx_organization_server::public::front_company_facts::PgFrontCompanyFacts;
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
use sqlx::Row;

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
    logo_files: BTreeMap<String, Arc<dyn PublicationFileStore>>,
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
            logo_files: BTreeMap::new(),
        }
    }

    pub fn with_logo_files(
        mut self,
        files: Vec<(String, Arc<dyn PublicationFileStore>)>,
    ) -> Self {
        self.logo_files = files.into_iter().collect();
        self
    }

    async fn logo_asset(
        &self,
        holding_slug: &str,
        company_slug: &str,
        actor: Option<&FrontActorFacts>,
    ) -> Result<Option<FrontLogoAsset>, BusinessError> {
        let Some(pool) = self.pools_by_slug.get(holding_slug).cloned() else {
            return Ok(None);
        };
        let facts = PgFrontCompanyFacts::new(
            self.pools_by_slug
                .iter()
                .map(|(slug, pool)| (slug.clone(), pool.clone()))
                .collect(),
        );
        let Some(company) = facts.company_brand(holding_slug, company_slug).await? else {
            return Ok(None);
        };
        let published_actor =
            actor.filter(|actor| published_logo_actor_ok(actor, &company.id));
        let actor_company = published_actor.map(|actor| actor.company_id.as_str());
        #[cfg(feature = "existing-business")]
        let published_logo: Option<Option<String>> =
            if let Some(assignment_id) =
                published_actor.and_then(|actor| actor.assignment_id.as_deref())
            {
                let company_id = company.id.clone();
                let assignment_id = assignment_id.to_owned();
                let user_id = published_actor
                    .map(|actor| actor.user_id.clone())
                    .unwrap_or_default();
                let role = published_actor
                    .map(|actor| actor.role.clone())
                    .unwrap_or_default();
                let now = self.clock.now().get();
                let read = PgUnitOfWork::new(pool.clone())
                    .run::<_, BusinessError, _>(
                        TransactionOptions::default(),
                        move |connection| {
                            let company_id = company_id.clone();
                            let assignment_id = assignment_id.clone();
                            let user_id = user_id.clone();
                            let role = role.clone();
                            Box::pin(async move {
                                let current: bool = sqlx::query_scalar(
                                    "SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=$1 AND g.user_id=$2 AND g.role=$3 \
                                     AND g.company_id=$4 AND iam_assignment_active(g.id,$5) \
                                     AND iam_principal_active(g.user_id,g.company_id,$5) \
                                     AND iam_role_allows(g.role,g.company_id,$6))",
                                )
                                .bind(&assignment_id)
                                .bind(&user_id)
                                .bind(&role)
                                .bind(&company_id)
                                .bind(now)
                                .bind("records.read")
                                .fetch_one(&mut *connection)
                                .await
                                .map_err(PgTransactionError::from)?;
                                if !current {
                                    return Ok(None);
                                }
                                Ok(
                                    match erpx_brand_server::public::identity::read_active_brand_identity(
                                        &mut *connection,
                                        &company_id,
                                    )
                                    .await
                                    {
                                        Ok(found) => found.map(|active| {
                                            active.identity.visual.logo_publication_id
                                        }),
                                        Err(_) => None,
                                    },
                                )
                            })
                        },
                    )
                    .await;
                match read {
                    Ok(found) => found,
                    Err(_) => None,
                }
            } else {
                None
            };
        #[cfg(not(feature = "existing-business"))]
        let published_logo: Option<Option<String>> = None;
        #[cfg(not(feature = "existing-business"))]
        let _ = published_actor;
        let publication_id = pick_logo(
            published_logo,
            company.logo_publication_id.clone(),
            actor_company,
            &company.id,
        );
        let Some(publication_id) = publication_id else {
            return Ok(None);
        };
        let sql = files_read_sql(RD_FRONT_LOGO_PUBLICATION).ok_or_else(|| {
            unavailable(
                "FRONT_LOGO_UNAVAILABLE",
                "The front logo is unavailable.",
            )
        })?;
        let company_id = company.id.clone();
        let target_id = company_id.clone();
        let row = PgUnitOfWork::new(pool)
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company_id = company_id.clone();
                let target_id = target_id.clone();
                let publication_id = publication_id.clone();
                Box::pin(async move {
                    let found = sqlx::query(sql)
                        .bind(&company_id)
                        .bind(&target_id)
                        .bind(&publication_id)
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(PgTransactionError::from)?;
                    Ok(match found {
                        Some(row) => Some((
                            row.try_get::<String, _>("object_key")
                                .map_err(PgTransactionError::from)?,
                            row.try_get::<String, _>("media_type")
                                .map_err(PgTransactionError::from)?,
                        )),
                        None => None,
                    })
                })
            })
            .await
            .map_err(to_business)?;
        let Some((object_key, media_type)) = row else {
            return Ok(None);
        };
        let Some(files) = self.logo_files.get(holding_slug).cloned() else {
            return Ok(None);
        };
        let object = files.get(&object_key).await?;
        Ok(object.map(|object| FrontLogoAsset {
            bytes: object.bytes,
            media_type,
        }))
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

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FrontLogoAsset {
    pub bytes: Vec<u8>,
    pub media_type: String,
}

fn published_logo_actor_ok(actor: &FrontActorFacts, company_id: &str) -> bool {
    actor.company_id == company_id
        && actor.assignment_id.is_some()
        && actor
            .iam
            .get("permissions")
            .and_then(Value::as_array)
            .is_some_and(|items| {
                items
                    .iter()
                    .any(|item| item.as_str() == Some("records.read"))
            })
}

fn pick_logo(
    published: Option<Option<String>>,
    org: Option<String>,
    actor_company: Option<&str>,
    company_id: &str,
) -> Option<String> {
    let picked = match (actor_company, published) {
        (Some(actor), Some(found)) if actor == company_id => found,
        _ => org,
    };
    picked.filter(|id| !id.is_empty())
}

pub trait FrontLogoPort: Send + Sync {
    fn logo<'a>(
        &'a self,
        holding_slug: &'a str,
        company_slug: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Option<FrontLogoAsset>, BusinessError>> + Send + 'a>>;

    fn logo_for_actor<'a>(
        &'a self,
        holding_slug: &'a str,
        company_slug: &'a str,
        actor: Option<&'a FrontActorFacts>,
    ) -> Pin<Box<dyn Future<Output = Result<Option<FrontLogoAsset>, BusinessError>> + Send + 'a>> {
        let _ = actor;
        self.logo(holding_slug, company_slug)
    }
}

impl FrontLogoPort for FrontCatchAllCompositionBackend {
    fn logo<'a>(
        &'a self,
        holding_slug: &'a str,
        company_slug: &'a str,
    ) -> Pin<Box<dyn Future<Output = Result<Option<FrontLogoAsset>, BusinessError>> + Send + 'a>>
    {
        Box::pin(self.logo_asset(holding_slug, company_slug, None))
    }

    fn logo_for_actor<'a>(
        &'a self,
        holding_slug: &'a str,
        company_slug: &'a str,
        actor: Option<&'a FrontActorFacts>,
    ) -> Pin<Box<dyn Future<Output = Result<Option<FrontLogoAsset>, BusinessError>> + Send + 'a>>
    {
        Box::pin(self.logo_asset(holding_slug, company_slug, actor))
    }
}

const FRONT_ICON_192: &[u8] = include_bytes!("../../../public/icon-192.png");
const FRONT_ICON_512: &[u8] = include_bytes!("../../../public/icon-512.png");
const FRONT_APPLE_ICON: &[u8] =
    include_bytes!("../../../platform/workplace/src/routes/apple-icon.png");

struct FrontBrandAssetsState {
    backend: Arc<dyn FrontCatchAllBackend>,
    hosts: Option<BTreeMap<String, String>>,
    logo: Option<Arc<dyn FrontLogoPort>>,
}

pub fn front_host_key(host: &str) -> Option<String> {
    let host = match host.split_once(':') {
        Some((name, port)) => {
            if port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            name
        }
        None => host,
    };
    let host = host.strip_suffix('.').unwrap_or(host);
    if host.is_empty() || host.len() > 253 {
        return None;
    }
    if host
        .bytes()
        .any(|b| !b.is_ascii_alphanumeric() && b != b'-' && b != b'.')
    {
        return None;
    }
    if host
        .split('.')
        .any(|label| label.is_empty() || label.starts_with('-') || label.ends_with('-'))
    {
        return None;
    }
    Some(host.to_ascii_lowercase())
}

fn front_host_ok(
    state: &FrontBrandAssetsState,
    headers: &axum::http::HeaderMap,
    holding_slug: &str,
) -> bool {
    let Some(hosts) = &state.hosts else {
        return true;
    };
    let mut values = headers.get_all(header::HOST).iter();
    let Some(first) = values.next() else {
        return false;
    };
    if values.next().is_some() {
        return false;
    }
    let Ok(host) = first.to_str() else {
        return false;
    };
    let Some(key) = front_host_key(host) else {
        return false;
    };
    hosts.get(&key).is_some_and(|slug| slug == holding_slug)
}

fn front_asset_404() -> Response {
    (StatusCode::NOT_FOUND, "Not found").into_response()
}

fn front_asset(
    body: &[u8],
    content_type: &str,
    cache_control: &'static str,
    nosniff: bool,
) -> Response {
    let mut response = body.to_vec().into_response();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(content_type)
            .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream")),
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
    headers: axum::http::HeaderMap,
) -> Response {
    if !front_host_ok(&state, &headers, &holding_slug) {
        return front_asset_404();
    }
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
    headers: axum::http::HeaderMap,
) -> Response {
    if !front_host_ok(&state, &headers, &holding_slug) {
        return front_asset_404();
    }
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

fn header_text(headers: &axum::http::HeaderMap, name: HeaderName) -> Option<String> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
}

async fn logo_actor(
    backend: &dyn FrontCatchAllBackend,
    holding_slug: &str,
    company_slug: &str,
    headers: &axum::http::HeaderMap,
) -> Option<FrontActorFacts> {
    let facts = FrontHeaderFacts {
        host: header_text(headers, header::HOST),
        origin: header_text(headers, header::ORIGIN),
        cookie: header_text(headers, header::COOKIE),
        front_company: Some(company_slug.to_owned()),
        ..Default::default()
    };
    backend
        .work_context(FrontWorkContextRequest {
            holding_slug,
            location_path: "holding",
            headers: &facts,
        })
        .await
        .ok()
}

async fn front_logo(
    State(state): State<Arc<FrontBrandAssetsState>>,
    Path((holding_slug, company_slug, _app)): Path<(String, String, String)>,
    headers: axum::http::HeaderMap,
) -> Response {
    if !front_host_ok(&state, &headers, &holding_slug) {
        return front_asset_404();
    }
    if let Some(logo) = &state.logo {
        let actor = logo_actor(&*state.backend, &holding_slug, &company_slug, &headers).await;
        return match logo
            .logo_for_actor(&holding_slug, &company_slug, actor.as_ref())
            .await
        {
            Ok(Some(asset)) => {
                front_asset(&asset.bytes, &asset.media_type, "private, no-store", true)
            }
            _ => front_asset_404(),
        };
    }
    if !front_brand_known(&*state.backend, &holding_slug, &company_slug).await {
        return front_asset_404();
    }
    front_asset_404()
}

async fn front_manifest(
    State(state): State<Arc<FrontBrandAssetsState>>,
    Path((holding_slug, company_slug, app)): Path<(String, String, String)>,
    headers: axum::http::HeaderMap,
) -> Response {
    if !front_host_ok(&state, &headers, &holding_slug) {
        return front_asset_404();
    }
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

fn front_brand_router_with(
    backend: Arc<dyn FrontCatchAllBackend>,
    hosts: Option<BTreeMap<String, String>>,
    logo: Option<Arc<dyn FrontLogoPort>>,
) -> Router {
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
        .with_state(Arc::new(FrontBrandAssetsState {
            backend,
            hosts,
            logo,
        }))
}

pub fn front_brand_router(backend: Arc<dyn FrontCatchAllBackend>) -> Router {
    front_brand_router_with(backend, None, None)
}

fn front_scoped_hosts(hosts: BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut scoped: BTreeMap<String, String> = BTreeMap::new();
    let mut dup: Vec<String> = Vec::new();
    for (host, slug) in hosts {
        let Some(key) = front_host_key(&host) else {
            continue;
        };
        if !valid_slug(&slug) {
            continue;
        }
        if scoped.contains_key(&key) {
            dup.push(key);
            continue;
        }
        scoped.insert(key, slug);
    }
    for key in dup {
        scoped.remove(&key);
    }
    scoped
}

pub fn scoped_front_brand_router(
    backend: Arc<dyn FrontCatchAllBackend>,
    hosts: BTreeMap<String, String>,
) -> Router {
    front_brand_router_with(backend, Some(front_scoped_hosts(hosts)), None)
}

pub fn scoped_front_brand_router_with_logo(
    backend: Arc<dyn FrontCatchAllBackend>,
    hosts: BTreeMap<String, String>,
    logo: Arc<dyn FrontLogoPort>,
) -> Router {
    front_brand_router_with(backend, Some(front_scoped_hosts(hosts)), Some(logo))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::{Body, to_bytes},
        http::Request,
    };
    use std::sync::Mutex;
    use tower::ServiceExt;

    struct Fake {
        calls: Arc<Mutex<Vec<(String, String)>>>,
        actor_company: Option<String>,
        hint_slug: Option<String>,
        work_headers: Arc<Mutex<Vec<FrontHeaderFacts>>>,
    }

    impl FrontCatchAllBackend for Fake {
        fn brand<'a>(
            &'a self,
            holding_slug: &'a str,
            company_slug: &'a str,
            _headers: &'a FrontHeaderFacts,
        ) -> FrontCatchAllFuture<'a, Option<FrontBrandFacts>> {
            self.calls
                .lock()
                .expect("lock")
                .push((holding_slug.to_owned(), company_slug.to_owned()));
            let found =
                (holding_slug == "acme" && company_slug == "beta").then(|| FrontBrandFacts {
                    company_id: "co-1".into(),
                });
            Box::pin(async move { Ok(found) })
        }

        fn work_context<'a>(
            &'a self,
            request: FrontWorkContextRequest<'a>,
        ) -> FrontCatchAllFuture<'a, FrontActorFacts> {
            self.work_headers
                .lock()
                .expect("lock")
                .push(request.headers.clone());
            if let Some(hint) = self.hint_slug.as_deref()
                && request.headers.front_company.as_deref() != Some(hint)
            {
                return Box::pin(async move {
                    Err(unavailable(
                        "FRONT_AUTHORITY_UNAVAILABLE",
                        "The front authority is unavailable.",
                    ))
                });
            }
            let actor_company = self.actor_company.clone();
            Box::pin(async move {
                actor_company
                    .map(|company_id| FrontActorFacts {
                        user_id: "u-1".to_owned(),
                        session_id: "s-1".to_owned(),
                        holding_id: "h-1".to_owned(),
                        holding_slug: "acme".to_owned(),
                        company_id,
                        branch_id: None,
                        department_id: None,
                        assignment_id: None,
                        role: "front".to_owned(),
                        authority: Value::Null,
                        iam: Value::Null,
                    })
                    .ok_or_else(|| {
                        unavailable(
                            "FRONT_AUTHORITY_UNAVAILABLE",
                            "The front authority is unavailable.",
                        )
                    })
            })
        }
    }

    fn fake() -> (
        Arc<dyn FrontCatchAllBackend>,
        Arc<Mutex<Vec<(String, String)>>>,
    ) {
        let (backend, calls, _) = fake_actor(None);
        (backend, calls)
    }

    fn fake_actor(
        actor_company: Option<&str>,
    ) -> (
        Arc<dyn FrontCatchAllBackend>,
        Arc<Mutex<Vec<(String, String)>>>,
        Arc<Mutex<Vec<FrontHeaderFacts>>>,
    ) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let work_headers = Arc::new(Mutex::new(Vec::new()));
        let backend: Arc<dyn FrontCatchAllBackend> = Arc::new(Fake {
            calls: calls.clone(),
            actor_company: actor_company.map(str::to_owned),
            hint_slug: None,
            work_headers: work_headers.clone(),
        });
        (backend, calls, work_headers)
    }

    fn fake_actor_hinted(
        actor_company: Option<&str>,
        hint_slug: &str,
    ) -> (
        Arc<dyn FrontCatchAllBackend>,
        Arc<Mutex<Vec<(String, String)>>>,
        Arc<Mutex<Vec<FrontHeaderFacts>>>,
    ) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let work_headers = Arc::new(Mutex::new(Vec::new()));
        let backend: Arc<dyn FrontCatchAllBackend> = Arc::new(Fake {
            calls: calls.clone(),
            actor_company: actor_company.map(str::to_owned),
            hint_slug: Some(hint_slug.to_owned()),
            work_headers: work_headers.clone(),
        });
        (backend, calls, work_headers)
    }

    struct FakeLogo {
        calls: Arc<Mutex<Vec<(String, String, Option<String>)>>>,
        asset: Option<FrontLogoAsset>,
    }

    impl FrontLogoPort for FakeLogo {
        fn logo<'a>(
            &'a self,
            holding_slug: &'a str,
            company_slug: &'a str,
        ) -> Pin<Box<dyn Future<Output = Result<Option<FrontLogoAsset>, BusinessError>> + Send + 'a>>
        {
            self.calls.lock().expect("lock").push((
                holding_slug.to_owned(),
                company_slug.to_owned(),
                None,
            ));
            let asset = self.asset.clone();
            Box::pin(async move { Ok(asset) })
        }

        fn logo_for_actor<'a>(
            &'a self,
            holding_slug: &'a str,
            company_slug: &'a str,
            actor: Option<&'a FrontActorFacts>,
        ) -> Pin<Box<dyn Future<Output = Result<Option<FrontLogoAsset>, BusinessError>> + Send + 'a>>
        {
            self.calls.lock().expect("lock").push((
                holding_slug.to_owned(),
                company_slug.to_owned(),
                actor.map(|actor| actor.company_id.clone()),
            ));
            let asset = self.asset.clone();
            Box::pin(async move { Ok(asset) })
        }
    }

    fn fake_logo(
        asset: Option<FrontLogoAsset>,
    ) -> (
        Arc<dyn FrontLogoPort>,
        Arc<Mutex<Vec<(String, String, Option<String>)>>>,
    ) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let logo: Arc<dyn FrontLogoPort> = Arc::new(FakeLogo {
            calls: calls.clone(),
            asset,
        });
        (logo, calls)
    }

    fn hosts(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(host, slug)| (host.to_string(), slug.to_string()))
            .collect()
    }

    async fn get_full(
        router: Router,
        path: &str,
        hosts: &[&str],
    ) -> (StatusCode, axum::http::HeaderMap, String) {
        let mut request = Request::builder().method("GET").uri(path);
        for host in hosts {
            request = request.header("host", *host);
        }
        let response = router
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), 16384).await.unwrap();
        (status, headers, String::from_utf8_lossy(&bytes).into_owned())
    }

    async fn get(router: Router, path: &str, hosts: &[&str]) -> (StatusCode, String) {
        let mut request = Request::builder().method("GET").uri(path);
        for host in hosts {
            request = request.header("host", *host);
        }
        let response = router
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 16384).await.unwrap();
        (status, String::from_utf8_lossy(&bytes).into_owned())
    }

    async fn get_with_headers(
        router: Router,
        path: &str,
        headers: &[(&str, &str)],
    ) -> (StatusCode, String) {
        let mut request = Request::builder().method("GET").uri(path);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let response = router
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 16384).await.unwrap();
        (status, String::from_utf8_lossy(&bytes).into_owned())
    }

    #[tokio::test]
    async fn scoped_router_serves_verified_paths_for_matching_host() {
        let (backend, calls) = fake();
        let router = scoped_front_brand_router(backend, hosts(&[("acme.example.test", "acme")]));
        let (status, _) = get(
            router.clone(),
            "/front/acme/beta/pos/icon/192",
            &["acme.example.test"],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let (status, body) = get(
            router.clone(),
            "/front/acme/beta/pms/manifest.webmanifest",
            &["ACME.example.test."],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.contains("\"scope\":\"/front/acme/beta/pms/\""));
        let (status, _) = get(
            router.clone(),
            "/front/acme/beta/pos/icon/512",
            &["acme.example.test:3100"],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            calls.lock().expect("lock").clone(),
            vec![
                ("acme".to_owned(), "beta".to_owned()),
                ("acme".to_owned(), "beta".to_owned()),
                ("acme".to_owned(), "beta".to_owned()),
            ]
        );
    }

    #[tokio::test]
    async fn scoped_router_rejects_host_before_brand_lookup() {
        let (backend, calls) = fake();
        let router = scoped_front_brand_router(backend, hosts(&[("acme.example.test", "acme")]));
        for (path, host_req) in [
            ("/front/acme/beta/pos/icon/192", "evil.example.test"),
            ("/front/other/beta/pos/icon/192", "acme.example.test"),
            ("/front/acme/beta/pos/icon/192", "acme.example.test:abc"),
            ("/front/acme/beta/pos/icon/192", "acme.example.test:443:80"),
            ("/front/acme/beta/pos/icon/192", "acme.example.test/path"),
            (
                "/front/acme/beta/pos/manifest.webmanifest",
                "unknown.example.test",
            ),
        ] {
            let (status, body) = get(router.clone(), path, &[host_req]).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{path} {host_req}");
            assert_eq!(body, "Not found");
        }
        let (status, _) = get(router.clone(), "/front/acme/beta/pos/icon/192", &[]).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, _) = get(
            router.clone(),
            "/front/acme/beta/pos/icon/192",
            &["acme.example.test", "acme.example.test"],
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(calls.lock().expect("lock").is_empty());
    }

    #[tokio::test]
    async fn scoped_router_drops_duplicate_and_malformed_host_entries() {
        let (backend, calls) = fake();
        let router = scoped_front_brand_router(
            backend,
            hosts(&[
                ("ACME.example.test", "acme"),
                ("acme.example.test", "acme"),
                ("bad host", "acme"),
                ("ok.example.test", "Bad Slug!"),
            ]),
        );
        for host_req in ["acme.example.test", "ACME.example.test", "ok.example.test"] {
            let (status, _) =
                get(router.clone(), "/front/acme/beta/pos/icon/192", &[host_req]).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{host_req}");
        }
        assert!(calls.lock().expect("lock").is_empty());
    }

    #[test]
    fn front_host_key_normalizes_variants_and_rejects_unsafe_hosts() {
        assert_eq!(
            front_host_key("acme.example.test").as_deref(),
            Some("acme.example.test")
        );
        for variant in [
            "ACME.example.test",
            "acme.example.test.",
            "AcMe.ExAmPlE.TeSt.",
            "acme.example.test:443",
            "ACME.example.test:3100",
            "acme.example.test.:443",
        ] {
            assert_eq!(
                front_host_key(variant).as_deref(),
                Some("acme.example.test"),
                "{variant}"
            );
            assert_ne!(front_host_key(variant).as_deref(), Some(variant), "{variant}");
        }
        assert_eq!(
            front_host_key("ACME.example.test"),
            front_host_key("acme.example.test.")
        );
        for unsafe_host in [
            "",
            ".",
            "acme_example.test",
            "acme.example.test:",
            "acme.example.test:abc",
            "acme.example.test:443:80",
            "acme.example.test:443/path",
            "acme.example.test/path",
            "acme .example.test",
            "acmé.example.test",
            "-acme.example.test",
            "acme-.example.test",
            "acme..example.test",
            ".acme.example.test",
            "acme.example.test..",
        ] {
            assert_eq!(front_host_key(unsafe_host), None, "{unsafe_host}");
        }
        assert_eq!(front_host_key(&format!("{}.example.test", "a".repeat(250))), None);
    }

    #[tokio::test]
    async fn scoped_router_has_no_standalone_front_access_routes() {
        let (backend, calls) = fake();
        let router = scoped_front_brand_router(backend, hosts(&[("acme.example.test", "acme")]));
        for path in ["/manifest.webmanifest", "/icon/192", "/icon/512"] {
            let (status, _) = get(router.clone(), path, &["acme.example.test"]).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
        }
        assert!(calls.lock().expect("lock").is_empty());
    }

    #[tokio::test]
    async fn front_logo_never_serves_placeholder_without_approved_publication() {
        let (backend, calls) = fake();
        let router = scoped_front_brand_router(backend, hosts(&[("acme.example.test", "acme")]));
        for path in [
            "/front/acme/beta/pos/logo",
            "/front/acme/beta/pms/logo",
            "/front/acme/unknown/pos/logo",
        ] {
            let (status, body) = get(router.clone(), path, &["acme.example.test"]).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{path}");
            assert_eq!(body, "Not found", "{path}");
        }
        assert_eq!(
            calls.lock().expect("lock").clone(),
            vec![
                ("acme".to_owned(), "beta".to_owned()),
                ("acme".to_owned(), "beta".to_owned()),
                ("acme".to_owned(), "unknown".to_owned()),
            ]
        );
    }

    #[tokio::test]
    async fn front_logo_rejects_host_before_brand_lookup() {
        let (backend, calls) = fake();
        let router = scoped_front_brand_router(backend, hosts(&[("acme.example.test", "acme")]));
        let (status, body) = get(
            router.clone(),
            "/front/acme/beta/pos/logo",
            &["evil.example.test"],
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body, "Not found");
        assert!(calls.lock().expect("lock").is_empty());
    }

    #[tokio::test]
    async fn front_logo_serves_approved_asset_from_logo_port() {
        let (backend, calls) = fake();
        let (logo, logo_calls) = fake_logo(Some(FrontLogoAsset {
            bytes: b"logo-bytes".to_vec(),
            media_type: "image/webp".to_owned(),
        }));
        let router = scoped_front_brand_router_with_logo(
            backend,
            hosts(&[("acme.example.test", "acme")]),
            logo,
        );
        let (status, headers, body) = get_full(
            router,
            "/front/acme/beta/pos/logo",
            &["acme.example.test:443"],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, "logo-bytes");
        assert_eq!(
            headers
                .get(axum::http::header::CONTENT_TYPE)
                .expect("content-type")
                .to_str()
                .expect("content-type str"),
            "image/webp"
        );
        assert_eq!(
            headers
                .get(axum::http::header::CACHE_CONTROL)
                .expect("cache-control")
                .to_str()
                .expect("cache-control str"),
            "private, no-store"
        );
        assert_eq!(
            headers
                .get("x-content-type-options")
                .expect("nosniff")
                .to_str()
                .expect("nosniff str"),
            "nosniff"
        );
        assert_eq!(
            logo_calls.lock().expect("lock").clone(),
            vec![("acme".to_owned(), "beta".to_owned(), None)]
        );
        assert!(calls.lock().expect("lock").is_empty());
    }

    #[tokio::test]
    async fn front_logo_404s_without_approved_asset_and_skips_port_on_bad_host() {
        let (backend, calls) = fake();
        let (logo, logo_calls) = fake_logo(None);
        let router = scoped_front_brand_router_with_logo(
            backend,
            hosts(&[("acme.example.test", "acme")]),
            logo,
        );
        let (status, body) = get(
            router.clone(),
            "/front/acme/beta/pms/logo",
            &["acme.example.test"],
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body, "Not found");
        let (status, body) = get(
            router.clone(),
            "/front/acme/beta/pos/logo",
            &["evil.example.test"],
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body, "Not found");
        assert_eq!(
            logo_calls.lock().expect("lock").clone(),
            vec![("acme".to_owned(), "beta".to_owned(), None)]
        );
        assert!(calls.lock().expect("lock").is_empty());
    }

    #[tokio::test]
    async fn front_logo_passes_only_verified_actor_company_to_port() {
        let asset = FrontLogoAsset {
            bytes: b"logo-bytes".to_vec(),
            media_type: "image/webp".to_owned(),
        };
        for (actor_company, expected) in [
            (None, None),
            (Some("co-1"), Some("co-1")),
            (Some("co-2"), Some("co-2")),
        ] {
            let (backend, _calls, work_headers) = fake_actor(actor_company);
            let (logo, logo_calls) = fake_logo(Some(asset.clone()));
            let router = scoped_front_brand_router_with_logo(
                backend,
                hosts(&[("acme.example.test", "acme")]),
                logo,
            );
            let (status, body) = get_with_headers(
                router,
                "/front/acme/beta/pos/logo",
                &[
                    ("host", "acme.example.test"),
                    ("cookie", "session=proof"),
                    ("x-erpx-front-company", "co-1"),
                ],
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{actor_company:?}");
            assert_eq!(body, "logo-bytes", "{actor_company:?}");
            assert_eq!(
                logo_calls.lock().expect("lock").clone(),
                vec![(
                    "acme".to_owned(),
                    "beta".to_owned(),
                    expected.map(str::to_owned)
                )],
                "{actor_company:?}"
            );
            let seen = work_headers.lock().expect("lock").clone();
            assert_eq!(seen.len(), 1, "{actor_company:?}");
            assert_eq!(
                seen[0].front_company.as_deref(),
                Some("beta"),
                "{actor_company:?}"
            );
            assert_eq!(seen[0].cookie.as_deref(), Some("session=proof"));
            assert_eq!(seen[0].host.as_deref(), Some("acme.example.test"));
        }
    }

    #[tokio::test]
    async fn front_logo_multi_company_actor_uses_path_company_hint() {
        let (backend, _calls, work_headers) = fake_actor_hinted(Some("co-1"), "beta");
        let (logo, logo_calls) = fake_logo(Some(FrontLogoAsset {
            bytes: b"logo-bytes".to_vec(),
            media_type: "image/webp".to_owned(),
        }));
        let router = scoped_front_brand_router_with_logo(
            backend,
            hosts(&[("acme.example.test", "acme")]),
            logo,
        );
        let (status, body) = get_with_headers(
            router,
            "/front/acme/beta/pos/logo",
            &[
                ("host", "acme.example.test"),
                ("cookie", "session=proof"),
                ("x-erpx-front-company", "co-2"),
            ],
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, "logo-bytes");
        assert_eq!(
            logo_calls.lock().expect("lock").clone(),
            vec![(
                "acme".to_owned(),
                "beta".to_owned(),
                Some("co-1".to_owned())
            )]
        );
        let seen = work_headers.lock().expect("lock").clone();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].front_company.as_deref(), Some("beta"));
    }

    #[test]
    fn published_logo_actor_requires_records_read_and_assignment() {
        let actor = |company_id: &str,
                     assignment_id: Option<&str>,
                     permissions: Value|
         -> FrontActorFacts {
            FrontActorFacts {
                user_id: "u-1".to_owned(),
                session_id: "s-1".to_owned(),
                holding_id: "h-1".to_owned(),
                holding_slug: "acme".to_owned(),
                company_id: company_id.to_owned(),
                branch_id: None,
                department_id: None,
                assignment_id: assignment_id.map(str::to_owned),
                role: "front".to_owned(),
                authority: Value::Null,
                iam: serde_json::json!({"permissions": permissions}),
            }
        };
        let read = serde_json::json!(["records.read"]);
        assert!(published_logo_actor_ok(
            &actor("co-1", Some("a-1"), read.clone()),
            "co-1"
        ));
        assert!(!published_logo_actor_ok(
            &actor("co-1", Some("a-1"), serde_json::json!([])),
            "co-1"
        ));
        assert!(!published_logo_actor_ok(
            &actor("co-1", None, read.clone()),
            "co-1"
        ));
        assert!(!published_logo_actor_ok(
            &actor("co-2", Some("a-1"), read),
            "co-1"
        ));
        assert!(!published_logo_actor_ok(
            &actor("co-1", Some("a-1"), Value::Null),
            "co-1"
        ));
    }

    #[test]
    fn pick_logo_only_same_company_actor_selects_published() {
        let org = || Some("org".to_owned());
        assert_eq!(
            pick_logo(
                Some(Some("pub".to_owned())),
                org(),
                Some("co-1"),
                "co-1"
            ),
            Some("pub".to_owned())
        );
        assert_eq!(pick_logo(Some(None), org(), Some("co-1"), "co-1"), None);
        assert_eq!(pick_logo(None, org(), Some("co-1"), "co-1"), org());
        assert_eq!(
            pick_logo(Some(Some("pub".to_owned())), org(), None, "co-1"),
            org()
        );
        assert_eq!(
            pick_logo(Some(Some("pub".to_owned())), org(), Some("co-2"), "co-1"),
            org()
        );
        assert_eq!(
            pick_logo(
                Some(Some(String::new())),
                org(),
                Some("co-1"),
                "co-1"
            ),
            None
        );
        assert_eq!(
            pick_logo(Some(Some("pub".to_owned())), None, None, "co-1"),
            None
        );
    }

    #[tokio::test]
    async fn legacy_router_keeps_unscoped_behavior() {
        let (backend, calls) = fake();
        let router = front_brand_router(backend);
        let (status, _) = get(router, "/front/acme/beta/pos/icon/512", &[]).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            calls.lock().expect("lock").clone(),
            vec![("acme".to_owned(), "beta".to_owned())]
        );
    }
}
