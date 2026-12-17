use crate::agent_ai_transport::AiTransport;
use crate::agent_supplementary_menu::{
    ApprovedByScope, CONTEXT_COMPANY, CONTEXT_PERMISSIONS, CONTEXT_USER, MENU_PUBLISH_PERMISSION,
    approved_for, sanitize, single_header,
};
use erpx_agent_server::public::supplementary_menu::MenuGenerationRecord;
use erpx_agent_server::public::credential::CredentialKeys;
use erpx_agent_server::public::menu_generation_http::{
    MenuGenerationContext, MenuGenerationHttpBackend, MenuGenerationHttpFuture,
    MenuGenerationHttpRequest, MenuGenerationHttpTarget, generate_http,
    menu_generation_http_router,
};
use erpx_agent_server::public::supplementary_menu::{
    MenuDefinition, MenuDraftRecord, MenuPublishGate, PgSupplementaryMenu, SupplementaryMenuError,
    SupplementaryMenuPorts,
};
use erpx_platform_runtime_server::public::http_support::Router;
use std::collections::BTreeMap;
use std::sync::Arc;
use erpx_agent_server::public::guided_intake_ports::{
    AiProviderEnv, AiProviderKind, AiProviderSnapshot, GuidedIntakeError, ai_snapshot_holds,
    resolve_ai_endpoint,
};
use erpx_agent_server::public::menu_generation::{
    is_simulation_snapshot, menu_provider_snapshot, menu_snapshot_id,
};
use erpx_agent_server::public::supplementary_menu::{
    MenuGenerationPorts, MenuProviderSnapshot, MenuResolvedEndpoint,
};
use erpx_agent_server::public::transport::{
    AiEndpoint, AiMessage, GeneratedJson, generate_provider_json,
};
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SUPPLEMENTARY_MENU_GENERATION_UNAVAILABLE",
        "The native supplementary menu generation service is unavailable.",
    )
}

fn into_business(error: GuidedIntakeError) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

pub struct MenuGenerationBackend {
    pool: DatabasePool,
    company_id: String,
    holding_slug: String,
    env: AiProviderEnv,
    credential_keys: Option<CredentialKeys>,
    snapshot: Option<AiProviderSnapshot>,
}

impl MenuGenerationBackend {
    pub fn new(
        pool: DatabasePool,
        company_id: impl Into<String>,
        holding_slug: impl Into<String>,
        env: AiProviderEnv,
        credential_keys: Option<CredentialKeys>,
    ) -> Self {
        Self {
            pool,
            company_id: company_id.into(),
            holding_slug: holding_slug.into(),
            env,
            credential_keys,
            snapshot: None,
        }
    }
}

impl MenuGenerationPorts for MenuGenerationBackend {
    async fn resolve(&mut self) -> Result<MenuResolvedEndpoint, BusinessError> {
        let mut connection = self
            .pool
            .raw()
            .acquire()
            .await
            .map_err(|_| unavailable())?;
        let resolved = resolve_ai_endpoint(
            &mut connection,
            &self.company_id,
            &self.env,
            AiProviderKind::Text,
            Some(&self.holding_slug),
            self.credential_keys.as_ref(),
        )
        .await
        .map_err(into_business)?;
        let provider = url::Url::parse(&resolved.endpoint.base_url)
            .ok()
            .and_then(|url| url.host_str().map(ToOwned::to_owned))
            .unwrap_or_else(|| resolved.endpoint.base_url.clone());
        self.snapshot = Some(resolved.snapshot.clone());
        Ok(MenuResolvedEndpoint {
            snapshot: menu_provider_snapshot(&resolved.snapshot, provider),
            endpoint: resolved.endpoint,
        })
    }

    async fn snapshot_holds(
        &mut self,
        snapshot: &MenuProviderSnapshot,
    ) -> Result<bool, BusinessError> {
        let Some(stored) = self.snapshot.as_ref() else {
            return Ok(false);
        };
        if menu_snapshot_id(stored) != snapshot.snapshot_id {
            return Ok(false);
        }
        let mut connection = self
            .pool
            .raw()
            .acquire()
            .await
            .map_err(|_| unavailable())?;
        ai_snapshot_holds(&mut connection, stored)
            .await
            .map_err(into_business)
    }

    async fn generate(
        &mut self,
        endpoint: &AiEndpoint,
        messages: &[AiMessage],
    ) -> Result<GeneratedJson, BusinessError> {
        if self
            .snapshot
            .as_ref()
            .is_some_and(is_simulation_snapshot)
        {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "MENU_GENERATION_SIMULATION_UNAVAILABLE",
                "Simulation menu generation is unavailable in the native service.",
            ));
        }
        let mut transport = AiTransport::new(self.pool.clone()).map_err(|_| unavailable())?;
        generate_provider_json(&mut transport, endpoint, messages, 2_000)
            .await
            .map_err(into_business)
    }
}

struct DeferredTx {
    connection: sqlx::pool::PoolConnection<sqlx::Postgres>,
}

impl DeferredTx {
    async fn begin(pool: &DatabasePool) -> Result<Self, SupplementaryMenuError> {
        let mut connection = pool.raw().acquire().await?;
        sqlx::query("BEGIN").execute(&mut *connection).await?;
        Ok(Self { connection })
    }

    async fn finish<T>(
        self,
        result: Result<T, SupplementaryMenuError>,
    ) -> Result<T, SupplementaryMenuError> {
        let mut connection = self.connection;
        match result {
            Ok(value) => {
                sqlx::query("COMMIT").execute(&mut *connection).await?;
                Ok(value)
            }
            Err(error) => {
                let _ = sqlx::query("ROLLBACK").execute(&mut *connection).await;
                Err(error)
            }
        }
    }
}

pub struct DeferredPgSupplementaryMenu {
    pool: DatabasePool,
}

impl DeferredPgSupplementaryMenu {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl SupplementaryMenuPorts for DeferredPgSupplementaryMenu {
    type Error = SupplementaryMenuError;

    async fn published(
        &mut self,
        menu_id: &str,
        company_id: &str,
    ) -> Result<Option<MenuDefinition>, Self::Error> {
        let mut tx = DeferredTx::begin(&self.pool).await?;
        let result = {
            let mut ports = PgSupplementaryMenu::new(&mut tx.connection);
            ports.published(menu_id, company_id).await
        };
        tx.finish(result).await
    }

    async fn pending_review(
        &mut self,
        menu_id: &str,
        company_id: &str,
    ) -> Result<Option<(MenuDefinition, MenuPublishGate)>, Self::Error> {
        let mut tx = DeferredTx::begin(&self.pool).await?;
        let result = {
            let mut ports = PgSupplementaryMenu::new(&mut tx.connection);
            ports.pending_review(menu_id, company_id).await
        };
        tx.finish(result).await
    }

    async fn save_pending_review(
        &mut self,
        draft: &MenuDefinition,
        gate: &MenuPublishGate,
    ) -> Result<(), Self::Error> {
        let mut tx = DeferredTx::begin(&self.pool).await?;
        let result = {
            let mut ports = PgSupplementaryMenu::new(&mut tx.connection);
            ports.save_pending_review(draft, gate).await
        };
        tx.finish(result).await
    }

    async fn save_published(
        &mut self,
        definition: &MenuDefinition,
        gate: &MenuPublishGate,
    ) -> Result<(), Self::Error> {
        let mut tx = DeferredTx::begin(&self.pool).await?;
        let result = {
            let mut ports = PgSupplementaryMenu::new(&mut tx.connection);
            ports.save_published(definition, gate).await
        };
        tx.finish(result).await
    }

    async fn save_draft(&mut self, draft: &MenuDraftRecord) -> Result<(), Self::Error> {
        let mut tx = DeferredTx::begin(&self.pool).await?;
        let result = {
            let mut ports = PgSupplementaryMenu::new(&mut tx.connection);
            ports.save_draft(draft).await
        };
        tx.finish(result).await
    }

    async fn load_draft(
        &mut self,
        menu_id: &str,
        company_id: &str,
    ) -> Result<Option<MenuDraftRecord>, Self::Error> {
        let mut tx = DeferredTx::begin(&self.pool).await?;
        let result = {
            let mut ports = PgSupplementaryMenu::new(&mut tx.connection);
            ports.load_draft(menu_id, company_id).await
        };
        tx.finish(result).await
    }
}

async fn holding_id(pool: &DatabasePool) -> Result<String, BusinessError> {
    let mut connection = pool.raw().acquire().await.map_err(|_| unavailable())?;
    let holding: Option<String> =
        sqlx::query_scalar("SELECT holding_id FROM beta_bootstrap WHERE singleton=1")
            .fetch_optional(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
    holding.ok_or_else(|| {
        BusinessError::new(
            FailureKind::Unavailable,
            "AI_GATEWAY_SCOPE",
            "The Holding's AI billing scope is unavailable.",
        )
    })
}

pub struct MenuGenerationHttpBackendImpl {
    holdings: BTreeMap<String, DatabasePool>,
    env: AiProviderEnv,
    credential_keys: Option<CredentialKeys>,
    approved_extension_fields: ApprovedByScope,
}

impl MenuGenerationHttpBackendImpl {
    pub fn new(
        holdings: impl IntoIterator<Item = (String, DatabasePool)>,
        env: AiProviderEnv,
        credential_keys: Option<CredentialKeys>,
        approved_extension_fields: ApprovedByScope,
    ) -> Self {
        Self {
            holdings: holdings.into_iter().collect(),
            env,
            credential_keys,
            approved_extension_fields: sanitize(approved_extension_fields),
        }
    }
}

impl MenuGenerationHttpBackend for MenuGenerationHttpBackendImpl {
    fn generate<'a>(
        &'a self,
        request: MenuGenerationHttpRequest<'a>,
    ) -> MenuGenerationHttpFuture<'a, MenuGenerationRecord> {
        Box::pin(async move {
            let pool = self
                .holdings
                .get(request.holding_slug)
                .ok_or_else(unavailable)?
                .clone();
            let company_id = single_header(request.headers, CONTEXT_COMPANY)?.unwrap_or_default();
            let context = MenuGenerationContext {
                actor_id: single_header(request.headers, CONTEXT_USER)?,
                approved_extension_fields: approved_for(
                    &self.approved_extension_fields,
                    request.holding_slug,
                    &company_id,
                ),
                company_id,
                holding_id: holding_id(&pool).await?,
                request_id: request.key.to_owned(),
                branch_id: None,
                has_publish_permission: single_header(request.headers, CONTEXT_PERMISSIONS)?
                    .map(|value| {
                        value
                            .split(',')
                            .any(|permission| permission == MENU_PUBLISH_PERMISSION)
                    })
                    .unwrap_or(false),
                field_access: BTreeMap::new(),
                money_read: false,
            };
            let mut generation = MenuGenerationBackend::new(
                pool.clone(),
                context.company_id.clone(),
                request.holding_slug.to_owned(),
                self.env.clone(),
                self.credential_keys.clone(),
            );
            let mut store = DeferredPgSupplementaryMenu::new(pool);
            generate_http(&mut generation, &mut store, &context, &request.input)
                .await
                .map_err(into_business)
        })
    }
}

pub fn supplementary_menu_generation_router(
    backend: Arc<dyn MenuGenerationHttpBackend>,
    targets: Vec<(String, String, String)>,
) -> Result<Router, BusinessError> {
    menu_generation_http_router(
        targets
            .into_iter()
            .map(|(host, holding_slug, origin)| MenuGenerationHttpTarget {
                host,
                holding_slug,
                origin,
                backend: backend.clone(),
            })
            .collect(),
    )
}
