//! Native Agent AI-provider composition.
//!
//! Account session, current work authority and the serializable Holding unit are
//! resolved here; provider settings and selection rules stay in the Agent owner
//! crate. Credential keys are plumbed from deployment env into the owner
//! adapter, and connection tests / model discovery run over the slice-2
//! composition transport; without env keys or a pool those ports stay
//! fail-closed exactly as before.
use crate::business_http::BusinessScopeSlugs;
use erpx_agent_server::public::credential::CredentialKeys;
use erpx_agent_server::public::guided_intake_ports::AiProviderEnv;
use erpx_agent_server::public::providers::{
    AiActor, AiProviderHttpBackend, AiProviderHttpCommandRequest, AiProviderHttpFuture,
    AiProviderHttpReadRequest, AiProviderHttpTarget, PgAiProvider, activate_ai_connection,
    ai_provider_overview, disable_ai_connection, discover_ai_models, discover_saved_ai_models,
    save_ai_connection, select_ai_providers, test_ai_connection,
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::parse_inbound_account_request,
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    work_context::HoldingWorkspaceRequest,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgWorkFuture,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, CompanyId, FailureKind, HoldingId};
use serde_json::Value;
use sqlx::PgConnection;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "AI_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "AI_PROVIDERS_UNAVAILABLE",
        "The native AI provider service is unavailable.",
    )
}

fn key_required() -> BusinessError {
    BusinessError::invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required.")
}

fn present(value: Option<String>) -> Option<String> {
    value.filter(|value| !value.trim().is_empty())
}

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

#[derive(Clone, Copy)]
struct AiProviderSources;

impl HoldingWorkSourcePreparation for AiProviderSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

#[derive(Clone, Copy)]
pub struct AiProviderRuntime {
    pub deployment_available: bool,
    pub key_storage_ready: bool,
    pub production: bool,
}

impl AiProviderRuntime {
    /// Deployment facts that the retained Administration page reads. Missing
    /// configuration is reported as unavailable, never inferred.
    pub fn from_environment() -> Self {
        Self::from_parts(
            std::env::var("AI_BASE_URL").ok(),
            std::env::var("AI_MODEL").ok(),
            std::env::var("AI_API_KEY").ok(),
            std::env::var("AI_CREDENTIAL_KEYS").ok(),
            std::env::var("ERPX_ENVIRONMENT").ok(),
            std::env::var("NODE_ENV").ok(),
        )
    }

    fn from_parts(
        base_url: Option<String>,
        model: Option<String>,
        api_key: Option<String>,
        ring: Option<String>,
        environment: Option<String>,
        node_env: Option<String>,
    ) -> Self {
        Self {
            deployment_available: present(base_url).is_some()
                && present(model).is_some()
                && present(api_key).is_some(),
            key_storage_ready: present(ring).is_some(),
            production: present(environment).as_deref() == Some("production")
                || present(node_env).as_deref() == Some("production"),
        }
    }
}

/// Deployment credential ring from the retained env pair
/// (`AI_CREDENTIAL_KEYS`, optional `AI_CREDENTIAL_KEY_ID` defaulting to
/// `v1`). An absent or empty ring yields `None`, which keeps every
/// seal/open fail-closed exactly as the unconfigured adapter did.
pub fn credential_keys_from(
    ring: Option<String>,
    key_id: Option<String>,
) -> Option<CredentialKeys> {
    present(ring).map(|value| CredentialKeys::new(value, present(key_id).as_deref()))
}

pub fn credential_keys_from_environment() -> Option<CredentialKeys> {
    credential_keys_from(
        std::env::var("AI_CREDENTIAL_KEYS").ok(),
        std::env::var("AI_CREDENTIAL_KEY_ID").ok(),
    )
}

pub fn ai_provider_env_from_environment() -> AiProviderEnv {
    ai_provider_env_from_parts(
        std::env::var("AI_BASE_URL").ok(),
        std::env::var("AI_MODEL").ok(),
        std::env::var("AI_API_KEY").ok(),
        std::env::var("ERPX_ENVIRONMENT").ok(),
        std::env::var("NODE_ENV").ok(),
        std::env::var("ERPX_AI_ADAPTER").ok(),
        std::env::var("ERPX_BROWSER_SIMULATION").is_ok(),
    )
}

fn ai_provider_env_from_parts(
    base_url: Option<String>,
    model: Option<String>,
    api_key: Option<String>,
    environment: Option<String>,
    node_env: Option<String>,
    adapter: Option<String>,
    browser_simulation: bool,
) -> AiProviderEnv {
    AiProviderEnv {
        production: present(environment.clone()).as_deref() == Some("production")
            || present(node_env.clone()).as_deref() == Some("production"),
        deployment_base_url: present(base_url),
        deployment_model: present(model),
        deployment_api_key: present(api_key),
        simulation_enabled: present(node_env).as_deref() == Some("development")
            && present(environment).as_deref() == Some("local")
            && present(adapter).as_deref() == Some("deterministic-v1")
            && browser_simulation,
    }
}

fn pg_provider<'c>(
    connection: &'c mut PgConnection,
    actor: &'c AiActor,
    now: i64,
    credential_keys: &Option<CredentialKeys>,
) -> PgAiProvider<'c> {
    match credential_keys {
        Some(keys) => PgAiProvider::new_with_credential_keys(connection, actor, now, keys.clone()),
        None => PgAiProvider::new(connection, actor, now),
    }
}

/// Provider-admin ports for one request: the owner adapter with env
/// credential keys, composed with the slice-2 transport when a pool is
/// available. Without the pool (or the transport feature) `generate` /
/// `request_models` stay fail-closed while settings ports work.
#[cfg(feature = "existing-business")]
fn composed_ports<'c>(
    connection: &'c mut PgConnection,
    actor: &'c AiActor,
    now: i64,
    credential_keys: &Option<CredentialKeys>,
    transport_pool: &Option<DatabasePool>,
) -> crate::agent_ai_transport::ComposedAiProvider<'c> {
    let transport = transport_pool
        .as_ref()
        .and_then(|pool| crate::agent_ai_transport::AiTransport::new(pool.clone()).ok());
    crate::agent_ai_transport::ComposedAiProvider::new(
        pg_provider(connection, actor, now, credential_keys),
        transport,
    )
}

#[cfg(not(feature = "existing-business"))]
fn composed_ports<'c>(
    connection: &'c mut PgConnection,
    actor: &'c AiActor,
    now: i64,
    credential_keys: &Option<CredentialKeys>,
    _transport_pool: &Option<DatabasePool>,
) -> PgAiProvider<'c> {
    pg_provider(connection, actor, now, credential_keys)
}

#[derive(Clone)]
pub struct AiProviderConfiguration {
    holding: HoldingId,
    company: CompanyId,
}

impl AiProviderConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self { holding, company }
    }

    pub fn company(&self) -> &CompanyId {
        &self.company
    }
}

fn ai_actor(
    current: &AuthorizedWorkContext,
    holding: &HoldingId,
) -> Result<AiActor, BusinessError> {
    let command = crate::finance_journal_actor::command_actor(current)?;
    let roles = vec![command.role.clone()];
    Ok(AiActor::new(holding.as_str(), command, roles))
}

pub struct AiProviderService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: AiProviderConfiguration,
    runtime: AiProviderRuntime,
    credential_keys: Option<CredentialKeys>,
    transport_pool: Option<DatabasePool>,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> AiProviderService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: AiProviderConfiguration,
        runtime: AiProviderRuntime,
        credential_keys: Option<CredentialKeys>,
        transport_pool: Option<DatabasePool>,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            runtime,
            credential_keys,
            transport_pool,
            clock,
        }
    }

    pub fn company(&self) -> &CompanyId {
        self.configuration.company()
    }

    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "ai.manage".into(),
            module: Some("agent".into()),
            destination: "ai-providers".into(),
            api: true,
        }
    }

    fn input<Input>(
        &self,
        input: Input,
        mutation: bool,
    ) -> impl FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let company = self.configuration.company.clone();
        move || {
            let mut request = input()?;
            if request.company_id != company {
                return Err(scope());
            }
            request.mutation = mutation;
            Ok(request)
        }
    }

    pub async fn read<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        path: Vec<String>,
    ) -> Result<Value, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let runtime = self.runtime;
        let credential_keys = self.credential_keys.clone();
        let transport_pool = self.transport_pool.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input, false),
                Self::access(),
                AiProviderSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let credential_keys = credential_keys.clone();
                    let transport_pool = transport_pool.clone();
                    let clock = clock.clone();
                    let path = path.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("ai.manage")?;
                        let actor = ai_actor(current, &holding)?;
                        let now = clock.now().get();
                        let mut ports = composed_ports(
                            connection,
                            &actor,
                            now,
                            &credential_keys,
                            &transport_pool,
                        );
                        match path.as_slice() {
                            [] => Ok(ai_provider_overview(
                                &mut ports,
                                runtime.deployment_available,
                                runtime.key_storage_ready,
                                runtime.production,
                            )
                            .await?),
                            [id, resource] if resource == "models" => {
                                Ok(discover_saved_ai_models(&mut ports, id).await?)
                            }
                            _ => Err(not_found().into()),
                        }
                    })
                },
            )
            .await
    }

    pub async fn command<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        path: Vec<String>,
        key: Option<String>,
        body: Value,
    ) -> Result<Value, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let credential_keys = self.credential_keys.clone();
        let transport_pool = self.transport_pool.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input, true),
                Self::access(),
                AiProviderSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let credential_keys = credential_keys.clone();
                    let transport_pool = transport_pool.clone();
                    let clock = clock.clone();
                    let path = path.clone();
                    let key = present(key.clone());
                    let body = body.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("ai.manage")?;
                        let actor = ai_actor(current, &holding)?;
                        let now = clock.now().get();
                        let mut ports = composed_ports(
                            connection,
                            &actor,
                            now,
                            &credential_keys,
                            &transport_pool,
                        );
                        match path.as_slice() {
                            [] => {
                                let key = key.ok_or_else(key_required)?;
                                Ok(save_ai_connection(&mut ports, None, &body, &key).await?)
                            }
                            [selection] if selection == "selection" => {
                                let key = key.ok_or_else(key_required)?;
                                Ok(select_ai_providers(&mut ports, &body, &key).await?)
                            }
                            [discover] if discover == "discover" => {
                                Ok(discover_ai_models(&mut ports, &body).await?)
                            }
                            [id] => {
                                let key = key.ok_or_else(key_required)?;
                                Ok(save_ai_connection(&mut ports, Some(id), &body, &key).await?)
                            }
                            [id, action] if action == "test" => {
                                let key = key.ok_or_else(key_required)?;
                                Ok(test_ai_connection(&mut ports, id, &body, &key).await?)
                            }
                            [id, action] if action == "activate" => {
                                let key = key.ok_or_else(key_required)?;
                                Ok(activate_ai_connection(&mut ports, id, &body, &key).await?)
                            }
                            [id, action] if action == "disable" || action == "delete" => {
                                let key = key.ok_or_else(key_required)?;
                                let mut body = body;
                                if let Some(object) = body.as_object_mut() {
                                    object.insert("remove".into(), Value::Bool(action == "delete"));
                                }
                                Ok(disable_ai_connection(&mut ports, id, &body, &key).await?)
                            }
                            _ => Err(not_found().into()),
                        }
                    })
                },
            )
            .await
    }
}

pub struct AiProviderBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<AiProviderService<C>>,
}

impl<C: Clock + Send + Sync + 'static> AiProviderBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<AiProviderService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
        }
    }

    fn context(
        &self,
        headers: &HeaderMap,
        mutation: bool,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        Ok((
            inbound.into_proof(),
            HoldingWorkspaceRequest {
                company_id: self.service.company().clone(),
                branch_slug: branch,
                department_slug: department,
                expected: None,
                mutation,
            },
        ))
    }
}

impl<C: Clock + Send + Sync + 'static> AiProviderHttpBackend for AiProviderBackend<C> {
    fn read<'a>(
        &'a self,
        request: AiProviderHttpReadRequest<'a>,
    ) -> AiProviderHttpFuture<'a, Value> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers, false)?;
            self.service
                .read(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.path.clone(),
                )
                .await
                .map_err(business)
        })
    }

    fn command<'a>(
        &'a self,
        request: AiProviderHttpCommandRequest<'a>,
    ) -> AiProviderHttpFuture<'a, Value> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers, true)?;
            self.service
                .command(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.path.clone(),
                    request.key.map(str::to_owned),
                    request.body.clone(),
                )
                .await
                .map_err(business)
        })
    }
}

pub fn ai_provider_target(
    host: String,
    holding_slug: String,
    origin: String,
    backend: Arc<dyn AiProviderHttpBackend>,
) -> AiProviderHttpTarget {
    AiProviderHttpTarget {
        host,
        holding_slug,
        origin,
        backend,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credential_keys_from_env_shapes() {
        assert!(credential_keys_from(None, None).is_none());
        assert!(credential_keys_from(Some(String::new()), None).is_none());
        assert!(credential_keys_from(Some(String::new()), Some("v2".into())).is_none());
        let keys = credential_keys_from(Some("{}".into()), None).expect("ring");
        assert_eq!(keys.key_id(), "v1");
        let keys = credential_keys_from(Some("{}".into()), Some(String::new())).expect("ring");
        assert_eq!(keys.key_id(), "v1");
        let keys = credential_keys_from(Some("{}".into()), Some("v2".into())).expect("ring");
        assert_eq!(keys.key_id(), "v2");
    }

    #[test]
    fn blank_env_and_command_keys_never_count_as_configured() {
        assert!(credential_keys_from(Some("  ".into()), None).is_none());
        assert!(credential_keys_from(Some("\t\n".into()), Some("v2".into())).is_none());
        let keys = credential_keys_from(Some("{}".into()), Some("  ".into())).expect("ring");
        assert_eq!(keys.key_id(), "v1");
        assert_eq!(present(Some(" x ".into())), Some(" x ".to_owned()));
        assert_eq!(present(Some(String::new())), None);
        assert_eq!(present(None), None);
        assert_eq!(
            present(Some("provider-key-1".into()))
                .ok_or_else(key_required)
                .expect("key"),
            "provider-key-1"
        );
        assert_eq!(
            present(Some("  ".into())).ok_or_else(key_required).unwrap_err().code,
            "COMMAND_KEY_REQUIRED"
        );
    }

    #[test]
    fn deployment_never_inferred_from_partial_or_blank_env() {
        let none = AiProviderRuntime::from_parts(None, None, None, None, None, None);
        assert!(!none.deployment_available && !none.key_storage_ready && !none.production);
        let blank = AiProviderRuntime::from_parts(
            Some("  ".into()),
            Some(String::new()),
            Some("\t".into()),
            Some(" ".into()),
            Some("staging".into()),
            None,
        );
        assert!(!blank.deployment_available && !blank.key_storage_ready && !blank.production);
        let partial = AiProviderRuntime::from_parts(
            Some("https://provider.example".into()),
            Some("model".into()),
            None,
            Some("{}".into()),
            Some("production".into()),
            None,
        );
        assert!(!partial.deployment_available && partial.key_storage_ready && partial.production);
        let full = AiProviderRuntime::from_parts(
            Some("https://provider.example".into()),
            Some("model".into()),
            Some("key".into()),
            None,
            None,
            Some("production".into()),
        );
        assert!(full.deployment_available && !full.key_storage_ready && full.production);
    }

    #[test]
    fn ai_provider_env_production_from_erpx_environment_blocks_implicit_deployment() {
        let env = ai_provider_env_from_parts(
            None,
            None,
            None,
            Some("production".into()),
            Some("development".into()),
            None,
            false,
        );
        assert!(env.production);
        assert_eq!(env.deployment_base_url, None);
        assert_eq!(env.deployment_model, None);
        assert_eq!(env.deployment_api_key, None);
        assert!(!env.simulation_enabled);
        let env = ai_provider_env_from_parts(
            None,
            None,
            None,
            None,
            Some("production".into()),
            None,
            false,
        );
        assert!(env.production);
    }

    #[test]
    fn ai_provider_env_blank_deployment_never_counts_as_configured() {
        let env = ai_provider_env_from_parts(
            Some("  ".into()),
            Some(String::new()),
            Some("\t".into()),
            Some("staging".into()),
            Some("development".into()),
            None,
            false,
        );
        assert!(!env.production);
        assert_eq!(env.deployment_base_url, None);
        assert_eq!(env.deployment_model, None);
        assert_eq!(env.deployment_api_key, None);
        let env = ai_provider_env_from_parts(
            Some("https://provider.example".into()),
            Some("model".into()),
            Some("key".into()),
            None,
            None,
            None,
            false,
        );
        assert_eq!(env.deployment_base_url.as_deref(), Some("https://provider.example"));
        assert_eq!(env.deployment_model.as_deref(), Some("model"));
        assert_eq!(env.deployment_api_key.as_deref(), Some("key"));
        assert!(!env.production);
    }

    #[test]
    fn ai_provider_env_simulation_requires_every_gate() {
        let full = ai_provider_env_from_parts(
            None,
            None,
            None,
            Some("local".into()),
            Some("development".into()),
            Some("deterministic-v1".into()),
            true,
        );
        assert!(full.simulation_enabled && !full.production);
        for (environment, node_env, adapter, flag) in [
            (Some("production"), Some("development"), Some("deterministic-v1"), true),
            (Some("local"), Some("production"), Some("deterministic-v1"), true),
            (Some("local"), Some("development"), Some("other"), true),
            (Some("local"), Some("development"), Some("deterministic-v1"), false),
            (None, Some("development"), Some("deterministic-v1"), true),
        ] {
            let env = ai_provider_env_from_parts(
                None,
                None,
                None,
                environment.map(str::to_owned),
                node_env.map(str::to_owned),
                adapter.map(str::to_owned),
                flag,
            );
            assert!(!env.simulation_enabled);
        }
    }
}
