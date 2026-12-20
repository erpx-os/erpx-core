use crate::adapters::credential::CredentialKeys;
use crate::adapters::guided_intake_ports::{
    AiProviderEnv, AiProviderFunding, AiProviderKind, AiProviderSnapshot, AiUsageStatement,
    AiUsageStatus, GuidedIntakeError, ai_snapshot_holds, ai_usage_statement, resolve_ai_endpoint,
};
use crate::application::supplementary_menu::{
    MENU_GENERATION_FEATURE, MenuGenerationFunding, MenuGenerationPorts, MenuProviderSnapshot,
    MenuResolvedEndpoint,
};
use crate::application::transport::GeneratedJson;
use crate::domain::quota::FundingSource;
use crate::domain::schema_projection::ProjectedSchema;
use crate::domain::transport::{AiEndpoint, AiGatewayScope, AiMessage, AiMessageContent, host_of};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn is_simulation_snapshot(snapshot: &AiProviderSnapshot) -> bool {
    snapshot
        .deployment_digest
        .as_deref()
        .is_some_and(|digest| digest.starts_with("simulation:"))
}

pub fn menu_snapshot_id(snapshot: &AiProviderSnapshot) -> String {
    match &snapshot.connection_id {
        Some(connection_id) => format!(
            "conn:{connection_id}:r{}:s{}",
            snapshot.revision, snapshot.settings_version
        ),
        None => format!(
            "deployment:{}",
            snapshot
                .deployment_digest
                .as_deref()
                .unwrap_or(&snapshot.model)
        ),
    }
}

pub fn menu_provider_snapshot(
    snapshot: &AiProviderSnapshot,
    provider: String,
) -> MenuProviderSnapshot {
    let funding = if is_simulation_snapshot(snapshot) {
        MenuGenerationFunding::Simulation
    } else if snapshot.funding_source == AiProviderFunding::Local {
        MenuGenerationFunding::Local
    } else {
        match snapshot.billable_funding() {
            FundingSource::Erpx => MenuGenerationFunding::Erpx,
            FundingSource::Byok => MenuGenerationFunding::Byok,
            FundingSource::Local => MenuGenerationFunding::Local,
        }
    };
    MenuProviderSnapshot {
        snapshot_id: menu_snapshot_id(snapshot),
        company_id: snapshot.company_id.clone(),
        funding,
        provider,
        model: snapshot.model.clone(),
        connection_id: snapshot.connection_id.clone(),
        revision: snapshot.revision,
        settings_version: snapshot.settings_version,
        deployment_digest: snapshot.deployment_digest.clone(),
    }
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SUPPLEMENTARY_MENU_GENERATION_UNAVAILABLE",
        "The native supplementary menu generation service is unavailable.",
    )
}

fn simulation_invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("MENU_GENERATION_SIMULATION_INVALID", message)
}

fn company_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "MENU_GENERATION_COMPANY_MISMATCH",
        "The selected AI provider belongs to another Company scope.",
    )
}

fn bounded(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
}

const MAX_MEASURED_TOKENS: i64 = 9_007_199_254_740_991;

struct MeasuredUsage<'a> {
    id: &'a str,
    branch_id: Option<&'a str>,
}

fn measured_funding_source(snapshot: &AiProviderSnapshot) -> &'static str {
    match snapshot.funding_source {
        AiProviderFunding::Unknown => {
            if is_simulation_snapshot(snapshot) {
                "simulation"
            } else if snapshot.connection_id.is_some() {
                "byok"
            } else if snapshot.deployment_digest.is_some() {
                "erpx"
            } else {
                "unknown"
            }
        }
        funding => funding.as_str(),
    }
}

fn measured_usage<'a>(
    snapshot: &AiProviderSnapshot,
    company_id: &str,
    endpoint: &'a AiEndpoint,
) -> Option<MeasuredUsage<'a>> {
    if is_simulation_snapshot(snapshot) || snapshot.company_id != company_id {
        return None;
    }
    let scope: &AiGatewayScope = endpoint.gateway.as_ref()?;
    if scope.company_id != company_id
        || scope.feature != MENU_GENERATION_FEATURE
        || !bounded(&scope.holding_id, 180)
        || !bounded(scope.usage_id(), 180)
        || scope
            .branch_id
            .as_deref()
            .is_some_and(|branch| !bounded(branch, 180))
        || scope.connection_id != snapshot.connection_id
        || endpoint.model != snapshot.model
    {
        return None;
    }
    let funding = match menu_provider_snapshot(snapshot, host_of(&endpoint.base_url).to_owned())
        .funding
    {
        MenuGenerationFunding::Erpx => FundingSource::Erpx,
        MenuGenerationFunding::Byok => FundingSource::Byok,
        MenuGenerationFunding::Local => FundingSource::Local,
        MenuGenerationFunding::Simulation => return None,
    };
    if scope.funding_source != funding
        || measured_funding_source(snapshot) != scope.funding_source.as_str()
    {
        return None;
    }
    Some(MeasuredUsage {
        id: scope.usage_id(),
        branch_id: scope.branch_id.as_deref(),
    })
}

fn measured_tokens(input_tokens: i64, output_tokens: i64) -> Option<(i64, i64)> {
    if (0..=MAX_MEASURED_TOKENS).contains(&input_tokens)
        && (0..=MAX_MEASURED_TOKENS).contains(&output_tokens)
    {
        Some((input_tokens, output_tokens))
    } else {
        None
    }
}

fn now_ms() -> Option<i64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|duration| i64::try_from(duration.as_millis()).ok())
}

fn simulation_collection(menu_id: &str) -> String {
    let mut collection = String::from("ext_");
    for character in menu_id.chars() {
        if collection.len() >= 80 {
            break;
        }
        collection.push(if character.is_ascii_alphanumeric() {
            character.to_ascii_lowercase()
        } else {
            '_'
        });
    }
    while collection.len() > 3 {
        match collection.chars().last() {
            Some(character) if character.is_ascii_alphanumeric() => break,
            Some(_) => {
                collection.pop();
            }
            None => break,
        }
    }
    collection
}

fn simulation_draft(
    messages: &[AiMessage],
    company_id: &str,
) -> Result<GeneratedJson, BusinessError> {
    let invalid_request = "Simulation menu generation needs a bounded projected schema request.";
    let user = messages
        .iter()
        .rev()
        .find_map(|message| match &message.content {
            AiMessageContent::Text(text) => Some(text.as_str()),
            AiMessageContent::Parts(_) => None,
        })
        .ok_or_else(|| simulation_invalid(invalid_request))?;
    let request: Value =
        serde_json::from_str(user).map_err(|_| simulation_invalid(invalid_request))?;
    let menu_id = request
        .get("menuId")
        .and_then(Value::as_str)
        .filter(|value| bounded(value, 180))
        .ok_or_else(|| simulation_invalid(invalid_request))?;
    let request_company = request
        .get("companyId")
        .and_then(Value::as_str)
        .ok_or_else(|| simulation_invalid(invalid_request))?;
    if request_company != company_id {
        return Err(company_mismatch());
    }
    let version = request
        .get("sourceVersion")
        .and_then(Value::as_i64)
        .filter(|value| *value >= 1)
        .ok_or_else(|| simulation_invalid(invalid_request))?;
    let projected_schema = request
        .get("projectedSchema")
        .ok_or_else(|| simulation_invalid(invalid_request))?;
    let projected: ProjectedSchema = serde_json::from_value(projected_schema.clone())
        .map_err(|_| simulation_invalid(invalid_request))?;
    let title = projected
        .fields
        .first()
        .and_then(|field| bounded(&field.label, 200).then_some(field.label.as_str()))
        .ok_or_else(|| simulation_invalid(invalid_request))?;
    let fields =
        serde_json::to_value(&projected.fields).map_err(|_| simulation_invalid(invalid_request))?;
    Ok(GeneratedJson {
        result: json!({
            "id": menu_id,
            "companyId": request_company,
            "title": title,
            "version": version,
            "state": "draft",
            "storage": {"collection": simulation_collection(menu_id)},
            "fields": fields,
        }),
        input_tokens: 0,
        output_tokens: 0,
    })
}

fn into_business(error: GuidedIntakeError) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

pub type MenuGenerationTransportFuture<'a> =
    Pin<Box<dyn Future<Output = Result<GeneratedJson, BusinessError>> + Send + 'a>>;

pub trait MenuGenerationTransport: Send + Sync {
    fn generate<'a>(
        &'a self,
        endpoint: &'a AiEndpoint,
        messages: &'a [AiMessage],
        max_tokens: i64,
    ) -> MenuGenerationTransportFuture<'a>;
}

pub struct PgMenuGeneration {
    pool: DatabasePool,
    company_id: String,
    holding_slug: String,
    env: AiProviderEnv,
    credential_keys: Option<CredentialKeys>,
    transport: Arc<dyn MenuGenerationTransport>,
    snapshot: Option<AiProviderSnapshot>,
}

impl PgMenuGeneration {
    pub fn new(
        pool: DatabasePool,
        company_id: impl Into<String>,
        holding_slug: impl Into<String>,
        env: AiProviderEnv,
        credential_keys: Option<CredentialKeys>,
        transport: Arc<dyn MenuGenerationTransport>,
    ) -> Self {
        Self {
            pool,
            company_id: company_id.into(),
            holding_slug: holding_slug.into(),
            env,
            credential_keys,
            transport,
            snapshot: None,
        }
    }

    async fn record_measured_usage(
        &self,
        endpoint: &AiEndpoint,
        status: AiUsageStatus,
        tokens: (i64, i64),
    ) -> Result<(), BusinessError> {
        let snapshot = self.snapshot.clone().ok_or_else(unavailable)?;
        let measured =
            measured_usage(&snapshot, &self.company_id, endpoint).ok_or_else(unavailable)?;
        let id = measured.id.to_owned();
        let branch_id = measured.branch_id.map(str::to_owned);
        let now = now_ms().ok_or_else(unavailable)?;
        let result: Result<(), PgTransactionError<BusinessError>> =
            PgUnitOfWork::new(self.pool.clone())
                .run_once(TransactionOptions::default(), move |connection| {
                    Box::pin(async move {
                        if !ai_snapshot_holds(connection, &snapshot).await? {
                            return Err(unavailable().into());
                        }
                        ai_usage_statement(
                            connection,
                            AiUsageStatement {
                                id: &id,
                                snapshot: &snapshot,
                                feature: MENU_GENERATION_FEATURE,
                                status,
                                input_tokens: tokens.0,
                                output_tokens: tokens.1,
                                branch_id: branch_id.as_deref(),
                                now,
                            },
                        )
                        .await?;
                        Ok(())
                    })
                })
                .await;
        result.map_err(into_business)
    }
}

impl MenuGenerationPorts for PgMenuGeneration {
    async fn resolve(&mut self) -> Result<MenuResolvedEndpoint, BusinessError> {
        let mut connection = self.pool.raw().acquire().await.map_err(|_| unavailable())?;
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
        let provider = host_of(&resolved.endpoint.base_url).to_owned();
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
        if stored.company_id != self.company_id || stored.company_id != snapshot.company_id {
            return Ok(false);
        }
        if menu_snapshot_id(stored) != snapshot.snapshot_id {
            return Ok(false);
        }
        let mut connection = self.pool.raw().acquire().await.map_err(|_| unavailable())?;
        ai_snapshot_holds(&mut connection, stored)
            .await
            .map_err(into_business)
    }

    async fn generate(
        &mut self,
        endpoint: &AiEndpoint,
        messages: &[AiMessage],
    ) -> Result<GeneratedJson, BusinessError> {
        if self.snapshot.as_ref().is_some_and(is_simulation_snapshot) {
            let holds_tenant = self
                .snapshot
                .as_ref()
                .is_some_and(|snapshot| snapshot.company_id == self.company_id);
            if !holds_tenant {
                return Err(company_mismatch());
            }
            return simulation_draft(messages, &self.company_id);
        }
        if endpoint.gateway.is_some() {
            let snapshot = self.snapshot.as_ref().ok_or_else(unavailable)?;
            if measured_usage(snapshot, &self.company_id, endpoint).is_none() {
                return Err(unavailable());
            }
        }
        let generated = self.transport.generate(endpoint, messages, 2_000).await;
        match generated {
            Ok(generated) => {
                if endpoint.gateway.is_some() {
                    let tokens =
                        measured_tokens(generated.input_tokens, generated.output_tokens)
                            .ok_or_else(|| {
                                BusinessError::invalid(
                                    "AI_USAGE_INVALID",
                                    "The AI provider returned invalid usage counts.",
                                )
                            })?;
                    self.record_measured_usage(endpoint, AiUsageStatus::Succeeded, tokens)
                        .await?;
                }
                Ok(generated)
            }
            Err(error) => {
                if endpoint.gateway.is_some() {
                    let _ = self
                        .record_measured_usage(endpoint, AiUsageStatus::Failed, (0, 0))
                        .await;
                }
                Err(error)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Mutex;

    struct FixtureTransport {
        calls: Arc<Mutex<Vec<(String, usize, i64)>>>,
        tokens: (i64, i64),
    }

    impl MenuGenerationTransport for FixtureTransport {
        fn generate<'a>(
            &'a self,
            endpoint: &'a AiEndpoint,
            messages: &'a [AiMessage],
            max_tokens: i64,
        ) -> MenuGenerationTransportFuture<'a> {
            self.calls.lock().unwrap().push((
                endpoint.base_url.clone(),
                messages.len(),
                max_tokens,
            ));
            let tokens = self.tokens;
            Box::pin(async move {
                Ok(GeneratedJson {
                    result: json!({"id": "menu-shift-record"}),
                    input_tokens: tokens.0,
                    output_tokens: tokens.1,
                })
            })
        }
    }

    fn snapshot(
        company_id: &str,
        connection_id: Option<&str>,
        funding_source: AiProviderFunding,
        deployment_digest: Option<&str>,
    ) -> AiProviderSnapshot {
        AiProviderSnapshot {
            company_id: company_id.to_owned(),
            connection_id: connection_id.map(str::to_owned),
            revision: 3,
            settings_version: 5,
            model: "fixture-model".to_owned(),
            kind: AiProviderKind::Text,
            funding_source,
            deployment_digest: deployment_digest.map(str::to_owned),
        }
    }

    fn lazy_pool() -> DatabasePool {
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool_lazy,
        };
        let config =
            DatabaseConfig::from_url("postgres://unused.invalid/menu_generation_fixture").unwrap();
        connect_pool_lazy(&config, PoolLimits::default()).unwrap()
    }

    fn generation(
        calls: Arc<Mutex<Vec<(String, usize, i64)>>>,
        cached: Option<AiProviderSnapshot>,
    ) -> PgMenuGeneration {
        let mut value = PgMenuGeneration::new(
            lazy_pool(),
            "company",
            "acme",
            AiProviderEnv::default(),
            None,
            Arc::new(FixtureTransport {
                calls,
                tokens: (11, 7),
            }),
        );
        value.snapshot = cached;
        value
    }

    fn generation_with_tokens(
        calls: Arc<Mutex<Vec<(String, usize, i64)>>>,
        cached: Option<AiProviderSnapshot>,
        tokens: (i64, i64),
    ) -> PgMenuGeneration {
        let mut value = PgMenuGeneration::new(
            lazy_pool(),
            "company",
            "acme",
            AiProviderEnv::default(),
            None,
            Arc::new(FixtureTransport { calls, tokens }),
        );
        value.snapshot = cached;
        value
    }

    struct FailingTransport {
        calls: Arc<Mutex<Vec<(String, usize, i64)>>>,
    }

    impl MenuGenerationTransport for FailingTransport {
        fn generate<'a>(
            &'a self,
            endpoint: &'a AiEndpoint,
            messages: &'a [AiMessage],
            max_tokens: i64,
        ) -> MenuGenerationTransportFuture<'a> {
            self.calls.lock().unwrap().push((
                endpoint.base_url.clone(),
                messages.len(),
                max_tokens,
            ));
            Box::pin(async {
                Err(BusinessError::invalid(
                    "FIXTURE_PROVIDER_FAILED",
                    "fixture provider failed",
                ))
            })
        }
    }

    fn failing_generation(
        calls: Arc<Mutex<Vec<(String, usize, i64)>>>,
        cached: Option<AiProviderSnapshot>,
    ) -> PgMenuGeneration {
        let mut value = PgMenuGeneration::new(
            lazy_pool(),
            "company",
            "acme",
            AiProviderEnv::default(),
            None,
            Arc::new(FailingTransport { calls }),
        );
        value.snapshot = cached;
        value
    }

    fn gateway_scope(funding: FundingSource, connection_id: Option<&str>) -> AiGatewayScope {
        AiGatewayScope {
            holding_id: "holding-1".to_owned(),
            company_id: "company".to_owned(),
            branch_id: None,
            connection_id: connection_id.map(str::to_owned),
            funding_source: funding,
            feature: MENU_GENERATION_FEATURE.to_owned(),
            request_id: "menu-key-1".to_owned(),
            usage_id: None,
        }
    }

    fn scoped_endpoint(scope: AiGatewayScope) -> AiEndpoint {
        AiEndpoint::new("https://provider.example/v1", "fixture-model").with_gateway(scope)
    }

    fn byok_snapshot() -> AiProviderSnapshot {
        snapshot("company", Some("conn-1"), AiProviderFunding::Byok, None)
    }

    fn calls() -> Arc<Mutex<Vec<(String, usize, i64)>>> {
        Arc::new(Mutex::new(Vec::new()))
    }

    #[test]
    fn mapping_pins_funding_and_snapshot_ids() {
        let simulation = snapshot(
            "company",
            None,
            AiProviderFunding::Simulation,
            Some("simulation:thai-hotel-v1"),
        );
        let mapped = menu_provider_snapshot(&simulation, "provider.example".to_owned());
        assert_eq!(mapped.funding, MenuGenerationFunding::Simulation);
        assert_eq!(mapped.snapshot_id, "deployment:simulation:thai-hotel-v1");
        assert_eq!(mapped.company_id, "company");
        assert_eq!(mapped.provider, "provider.example");
        assert_eq!(mapped.model, "fixture-model");
        let byok = snapshot("company", Some("conn-1"), AiProviderFunding::Byok, None);
        let mapped = menu_provider_snapshot(&byok, "provider.example".to_owned());
        assert_eq!(mapped.funding, MenuGenerationFunding::Byok);
        assert_eq!(mapped.snapshot_id, "conn:conn-1:r3:s5");
        assert_eq!(mapped.connection_id.as_deref(), Some("conn-1"));
        let local = snapshot("company", Some("conn-2"), AiProviderFunding::Local, None);
        let mapped = menu_provider_snapshot(&local, "provider.example".to_owned());
        assert_eq!(mapped.funding, MenuGenerationFunding::Local);
        assert_eq!(mapped.snapshot_id, "conn:conn-2:r3:s5");
        let erpx = snapshot("company", None, AiProviderFunding::Erpx, Some("digest-1"));
        let mapped = menu_provider_snapshot(&erpx, "provider.example".to_owned());
        assert_eq!(mapped.funding, MenuGenerationFunding::Erpx);
        assert_eq!(mapped.snapshot_id, "deployment:digest-1");
        assert_eq!(mapped.revision, 3);
        assert_eq!(mapped.settings_version, 5);
    }

    #[tokio::test]
    async fn holds_rejects_missing_and_foreign_tenant_without_db() {
        let byok = snapshot("company", Some("conn-1"), AiProviderFunding::Byok, None);
        let own = menu_provider_snapshot(&byok, "provider.example".to_owned());
        let mut uncached = generation(calls(), None);
        assert_eq!(uncached.snapshot_holds(&own).await.unwrap(), false);
        let foreign = snapshot(
            "other-company",
            Some("conn-1"),
            AiProviderFunding::Byok,
            None,
        );
        let foreign_mapped = menu_provider_snapshot(&foreign, "provider.example".to_owned());
        assert_eq!(foreign_mapped.snapshot_id, own.snapshot_id);
        let mut cached = generation(calls(), Some(byok));
        assert_eq!(cached.snapshot_holds(&foreign_mapped).await.unwrap(), false);
        let mut wrong_tenant = generation(
            calls(),
            Some(snapshot(
                "other-tenant",
                Some("conn-1"),
                AiProviderFunding::Byok,
                None,
            )),
        );
        let foreign_own = menu_provider_snapshot(
            &snapshot(
                "other-tenant",
                Some("conn-1"),
                AiProviderFunding::Byok,
                None,
            ),
            "provider.example".to_owned(),
        );
        assert_eq!(
            wrong_tenant.snapshot_holds(&foreign_own).await.unwrap(),
            false
        );
    }

    fn simulation_messages(company_id: &str) -> Vec<AiMessage> {
        vec![
            AiMessage::system("design a menu"),
            AiMessage::user(
                json!({
                    "instruction": "design a shift record menu",
                    "menuId": "menu-shift-record",
                    "companyId": company_id,
                    "sourceVersion": 1,
                    "projectedSchema": {
                        "fields": [
                            {"name": "note", "label": "Note", "kind": "text", "required": true, "extensionField": "shift.note"}
                        ]
                    },
                    "syntheticRows": []
                })
                .to_string(),
            ),
        ]
    }

    fn simulation_generation(
        company_id: &str,
    ) -> (PgMenuGeneration, Arc<Mutex<Vec<(String, usize, i64)>>>) {
        let seen = calls();
        let value = generation(
            seen.clone(),
            Some(snapshot(
                company_id,
                None,
                AiProviderFunding::Simulation,
                Some("simulation:thai-hotel-v1"),
            )),
        );
        (value, seen)
    }

    #[tokio::test]
    async fn generate_simulation_is_deterministic_without_transport() {
        use crate::application::supplementary_menu::parse_menu_definition;
        use std::collections::BTreeSet;
        let (mut value, seen) = simulation_generation("company");
        let endpoint = AiEndpoint::new("simulation://thai-hotel-v1", "fixture-model");
        let messages = simulation_messages("company");
        let first = value.generate(&endpoint, &messages).await.unwrap();
        let second = value.generate(&endpoint, &messages).await.unwrap();
        assert_eq!(first, second);
        assert_eq!(first.input_tokens, 0);
        assert_eq!(first.output_tokens, 0);
        assert_eq!(first.result["id"], json!("menu-shift-record"));
        assert_eq!(first.result["companyId"], json!("company"));
        assert_eq!(first.result["title"], json!("Note"));
        assert_eq!(first.result["version"], json!(1));
        assert_eq!(first.result["state"], json!("draft"));
        assert_eq!(
            first.result["storage"]["collection"],
            json!("ext_menu_shift_record")
        );
        assert_eq!(
            first.result["fields"],
            json!([{"name": "note", "label": "Note", "kind": "text", "required": true, "extensionField": "shift.note"}])
        );
        let approved = BTreeSet::from(["shift.note".to_owned()]);
        let definition = parse_menu_definition(&first.result, &approved).unwrap();
        assert_eq!(definition.id, "menu-shift-record");
        assert_eq!(definition.company_id, "company");
        assert_eq!(definition.storage.collection, "ext_menu_shift_record");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn generate_simulation_rejects_foreign_tenant_without_transport() {
        let endpoint = AiEndpoint::new("simulation://thai-hotel-v1", "fixture-model");
        let (mut foreign_request, seen) = simulation_generation("company");
        let error = foreign_request
            .generate(&endpoint, &simulation_messages("other-company"))
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_GENERATION_COMPANY_MISMATCH");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert!(seen.lock().unwrap().is_empty());
        let (mut foreign_snapshot, seen) = simulation_generation("other-tenant");
        let error = foreign_snapshot
            .generate(&endpoint, &simulation_messages("other-tenant"))
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_GENERATION_COMPANY_MISMATCH");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn generate_simulation_rejects_malformed_request_without_transport() {
        let (mut value, seen) = simulation_generation("company");
        let endpoint = AiEndpoint::new("simulation://thai-hotel-v1", "fixture-model");
        let error = value
            .generate(&endpoint, &[AiMessage::system("design a menu")])
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_GENERATION_SIMULATION_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn generate_simulation_rejects_unprojected_schema_without_transport() {
        let (mut value, seen) = simulation_generation("company");
        let endpoint = AiEndpoint::new("simulation://thai-hotel-v1", "fixture-model");
        let messages = vec![
            AiMessage::system("design a menu"),
            AiMessage::user(
                json!({
                    "instruction": "design a shift record menu",
                    "menuId": "menu-shift-record",
                    "companyId": "company",
                    "sourceVersion": 1,
                    "projectedSchema": {
                        "fields": [
                            {"name": "note", "label": "Note", "kind": "text", "required": true, "extensionField": "shift.note", "default": "copied production value"}
                        ]
                    },
                    "syntheticRows": []
                })
                .to_string(),
            ),
        ];
        let error = value.generate(&endpoint, &messages).await.unwrap_err();
        assert_eq!(error.code, "MENU_GENERATION_SIMULATION_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn generate_delegates_to_transport_once() {
        let seen = calls();
        let mut value = generation(
            seen.clone(),
            Some(snapshot(
                "company",
                Some("conn-1"),
                AiProviderFunding::Byok,
                None,
            )),
        );
        let endpoint = AiEndpoint::new("https://provider.example/v1", "fixture-model");
        let generated = value
            .generate(
                &endpoint,
                &[AiMessage::system("design"), AiMessage::user("menu")],
            )
            .await
            .unwrap();
        assert_eq!(generated.result, json!({"id": "menu-shift-record"}));
        assert_eq!(generated.input_tokens, 11);
        assert_eq!(generated.output_tokens, 7);
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            &[("https://provider.example/v1".to_owned(), 2, 2_000)]
        );
    }

    #[test]
    fn measured_usage_accepts_matching_billable_scopes() {
        let byok = byok_snapshot();
        let byok_endpoint = scoped_endpoint(gateway_scope(FundingSource::Byok, Some("conn-1")));
        let measured = measured_usage(&byok, "company", &byok_endpoint).unwrap();
        assert_eq!(measured.id, "menu-key-1");
        assert_eq!(measured.branch_id, None);
        let erpx = snapshot("company", None, AiProviderFunding::Erpx, Some("digest-1"));
        let erpx_endpoint = scoped_endpoint(gateway_scope(FundingSource::Erpx, None));
        assert_eq!(
            measured_usage(&erpx, "company", &erpx_endpoint).unwrap().id,
            "menu-key-1"
        );
        let legacy_erpx = snapshot(
            "company",
            None,
            AiProviderFunding::Unknown,
            Some("digest-1"),
        );
        assert!(measured_usage(&legacy_erpx, "company", &erpx_endpoint).is_some());
        let local = snapshot("company", Some("conn-2"), AiProviderFunding::Local, None);
        let mut local_scope = gateway_scope(FundingSource::Local, Some("conn-2"));
        local_scope.branch_id = Some("branch-1".to_owned());
        local_scope.usage_id = Some("usage-9".to_owned());
        let local_endpoint = scoped_endpoint(local_scope);
        let measured = measured_usage(&local, "company", &local_endpoint).unwrap();
        assert_eq!(measured.id, "usage-9");
        assert_eq!(measured.branch_id, Some("branch-1"));
    }

    #[test]
    fn measured_usage_rejects_unverified_scopes() {
        let byok = byok_snapshot();
        let endpoint = scoped_endpoint(gateway_scope(FundingSource::Byok, Some("conn-1")));
        assert!(measured_usage(&byok, "other-company", &endpoint).is_none());
        let mut foreign = gateway_scope(FundingSource::Byok, Some("conn-1"));
        foreign.company_id = "other-company".to_owned();
        assert!(
            measured_usage(&byok, "company", &scoped_endpoint(foreign)).is_none()
        );
        let mut wrong_feature = gateway_scope(FundingSource::Byok, Some("conn-1"));
        wrong_feature.feature = "social".to_owned();
        assert!(measured_usage(&byok, "company", &scoped_endpoint(wrong_feature)).is_none());
        assert!(
            measured_usage(
                &byok,
                "company",
                &scoped_endpoint(gateway_scope(FundingSource::Erpx, Some("conn-1"))),
            )
            .is_none()
        );
        assert!(
            measured_usage(
                &byok,
                "company",
                &scoped_endpoint(gateway_scope(FundingSource::Byok, Some("conn-x"))),
            )
            .is_none()
        );
        let wrong_model =
            AiEndpoint::new("https://provider.example/v1", "other-model")
                .with_gateway(gateway_scope(FundingSource::Byok, Some("conn-1")));
        assert!(measured_usage(&byok, "company", &wrong_model).is_none());
        let mut bad_branch = gateway_scope(FundingSource::Byok, Some("conn-1"));
        bad_branch.branch_id = Some("bad\tbranch".to_owned());
        assert!(measured_usage(&byok, "company", &scoped_endpoint(bad_branch)).is_none());
        let mut empty_holding = gateway_scope(FundingSource::Byok, Some("conn-1"));
        empty_holding.holding_id = String::new();
        assert!(measured_usage(&byok, "company", &scoped_endpoint(empty_holding)).is_none());
        let simulation = snapshot(
            "company",
            None,
            AiProviderFunding::Simulation,
            Some("simulation:thai-hotel-v1"),
        );
        assert!(
            measured_usage(
                &simulation,
                "company",
                &scoped_endpoint(gateway_scope(FundingSource::Erpx, None)),
            )
            .is_none()
        );
        let unknown = snapshot("company", None, AiProviderFunding::Unknown, None);
        assert!(
            measured_usage(
                &unknown,
                "company",
                &scoped_endpoint(gateway_scope(FundingSource::Erpx, None)),
            )
            .is_none()
        );
        let unscoped = AiEndpoint::new("https://provider.example/v1", "fixture-model");
        assert!(measured_usage(&byok, "company", &unscoped).is_none());
    }

    #[test]
    fn measured_tokens_accept_only_bounded_actuals() {
        assert_eq!(measured_tokens(0, 0), Some((0, 0)));
        assert_eq!(measured_tokens(11, 7), Some((11, 7)));
        assert_eq!(
            measured_tokens(MAX_MEASURED_TOKENS, MAX_MEASURED_TOKENS),
            Some((MAX_MEASURED_TOKENS, MAX_MEASURED_TOKENS))
        );
        assert_eq!(measured_tokens(-1, 7), None);
        assert_eq!(measured_tokens(11, -1), None);
        assert_eq!(measured_tokens(MAX_MEASURED_TOKENS + 1, 0), None);
    }

    #[tokio::test]
    async fn generate_scoped_requires_resolved_snapshot() {
        let seen = calls();
        let mut value = generation(seen.clone(), None);
        let endpoint = scoped_endpoint(gateway_scope(FundingSource::Byok, Some("conn-1")));
        let error = value
            .generate(
                &endpoint,
                &[AiMessage::system("design"), AiMessage::user("menu")],
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, "SUPPLEMENTARY_MENU_GENERATION_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn generate_scoped_rejects_invalid_actuals() {
        let seen = calls();
        let mut value = generation_with_tokens(seen.clone(), Some(byok_snapshot()), (-1, 7));
        let endpoint = scoped_endpoint(gateway_scope(FundingSource::Byok, Some("conn-1")));
        let error = value
            .generate(
                &endpoint,
                &[AiMessage::system("design"), AiMessage::user("menu")],
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, "AI_USAGE_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn generate_scoped_rejects_mismatched_scope() {
        let seen = calls();
        let mut value = generation(seen.clone(), Some(byok_snapshot()));
        let endpoint = AiEndpoint::new("https://provider.example/v1", "other-model")
            .with_gateway(gateway_scope(FundingSource::Byok, Some("conn-1")));
        let error = value
            .generate(
                &endpoint,
                &[AiMessage::system("design"), AiMessage::user("menu")],
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, "SUPPLEMENTARY_MENU_GENERATION_UNAVAILABLE");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn generate_failure_keeps_original_error_without_scope() {
        let seen = calls();
        let mut value = failing_generation(seen.clone(), Some(byok_snapshot()));
        let endpoint = AiEndpoint::new("https://provider.example/v1", "fixture-model");
        let error = value
            .generate(
                &endpoint,
                &[AiMessage::system("design"), AiMessage::user("menu")],
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, "FIXTURE_PROVIDER_FAILED");
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn generate_mismatched_scope_never_calls_provider() {
        let seen = calls();
        let mut value = failing_generation(seen.clone(), Some(byok_snapshot()));
        let endpoint = AiEndpoint::new("https://provider.example/v1", "other-model")
            .with_gateway(gateway_scope(FundingSource::Byok, Some("conn-1")));
        let error = value
            .generate(
                &endpoint,
                &[AiMessage::system("design"), AiMessage::user("menu")],
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, "SUPPLEMENTARY_MENU_GENERATION_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn generate_simulation_with_scope_excludes_transport() {
        let (mut value, seen) = simulation_generation("company");
        let endpoint = scoped_endpoint(gateway_scope(FundingSource::Erpx, None));
        let generated = value
            .generate(&endpoint, &simulation_messages("company"))
            .await
            .unwrap();
        assert_eq!(generated.input_tokens, 0);
        assert_eq!(generated.output_tokens, 0);
        assert_eq!(generated.result["id"], json!("menu-shift-record"));
        assert!(seen.lock().unwrap().is_empty());
    }
}
