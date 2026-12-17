use crate::agent_ai_transport::AiTransport;
use erpx_agent_server::public::credential::CredentialKeys;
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
