use crate::adapters::credential::CredentialKeys;
use crate::adapters::guided_intake_ports::{
    AiProviderEnv, AiProviderFunding, AiProviderKind, AiProviderSnapshot, GuidedIntakeError,
    ai_snapshot_holds, resolve_ai_endpoint,
};
use crate::application::supplementary_menu::{
    MenuGenerationFunding, MenuGenerationPorts, MenuProviderSnapshot, MenuResolvedEndpoint,
};
use crate::application::transport::GeneratedJson;
use crate::domain::quota::FundingSource;
use crate::domain::transport::{AiEndpoint, AiMessage, AiMessageContent, host_of};
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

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
    let fields = request
        .get("projectedSchema")
        .and_then(|schema| schema.get("fields"))
        .and_then(Value::as_array)
        .filter(|fields| !fields.is_empty())
        .ok_or_else(|| simulation_invalid(invalid_request))?;
    let title = fields
        .first()
        .and_then(|field| field.get("label"))
        .and_then(Value::as_str)
        .filter(|value| bounded(value, 200))
        .ok_or_else(|| simulation_invalid(invalid_request))?;
    Ok(GeneratedJson {
        result: json!({
            "id": menu_id,
            "companyId": request_company,
            "title": title,
            "version": version,
            "state": "draft",
            "storage": {"collection": simulation_collection(menu_id)},
            "fields": fields.clone(),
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
        self.transport.generate(endpoint, messages, 2_000).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Mutex;

    struct FixtureTransport {
        calls: Arc<Mutex<Vec<(String, usize, i64)>>>,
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
            Box::pin(async {
                Ok(GeneratedJson {
                    result: json!({"id": "menu-shift-record"}),
                    input_tokens: 11,
                    output_tokens: 7,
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
            Arc::new(FixtureTransport { calls }),
        );
        value.snapshot = cached;
        value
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
}
