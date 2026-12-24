use crate::adapters::credential::CredentialKeys;
use crate::adapters::guided_intake_ports::{
    AiProviderEnv, AiProviderFunding, AiProviderKind, AiProviderSnapshot, AiUsageStatement,
    AiUsageStatus, GuidedIntakeError, ai_snapshot_holds, ai_usage_matches, ai_usage_statement,
    resolve_ai_endpoint,
};
use crate::application::supplementary_menu::{
    MENU_GENERATION_FEATURE, MenuGenerationFunding, MenuGenerationPorts, MenuProviderSnapshot,
    MenuResolvedEndpoint,
};
use crate::application::transport::GeneratedJson;
use crate::application::workspace_generation::WORKSPACE_GENERATION_FEATURE;
use crate::domain::quota::FundingSource;
use crate::domain::schema_projection::ProjectedSchema;
use crate::domain::supplementary_menu::{MenuFieldKind, core_reference, identifier, rule_valid};
use crate::domain::synthetic_rows::{SyntheticRow, synthetic_rows};
use crate::domain::transport::{
    AiContentPart, AiEndpoint, AiGatewayScope, AiMessage, AiMessageContent, AiRole, host_of,
    loopback_base_url,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::collections::BTreeSet;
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

fn duplicate_request() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "MENU_GENERATION_IDEMPOTENCY_CONFLICT",
        "This menu generation request was already processed for this idempotency key. Start a new generation request instead of retrying with the same key.",
    )
}

fn usage_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "MENU_GENERATION_USAGE_CONFLICT",
        "The recorded provider usage for this request does not match this generation result.",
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
    feature: &'a str,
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
        || !matches!(
            scope.feature.as_str(),
            MENU_GENERATION_FEATURE | WORKSPACE_GENERATION_FEATURE
        )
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
        feature: scope.feature.as_str(),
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

fn failed_usage_tokens(generated: &GeneratedJson) -> (i64, i64) {
    measured_tokens(generated.input_tokens, generated.output_tokens).unwrap_or((0, 0))
}

fn already_recorded(recorded: Option<bool>) -> bool {
    matches!(recorded, Some(true))
}

fn endpoint_rejected() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "MENU_GENERATION_ENDPOINT_MISMATCH",
        "The AI provider endpoint does not match the selected provider funding.",
    )
}

fn outbound_rejected() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "MENU_GENERATION_OUTBOUND_REJECTED",
        "The generation request contains data outside the approved projected schema or synthetic fixtures and was not sent to the AI provider.",
    )
}

fn credential_rejected() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "MENU_GENERATION_CREDENTIAL_IN_PROMPT",
        "The menu generation prompt contains a provider credential; remove it and generate again.",
    )
}

const EXECUTABLE_KEYS: [&str; 12] = [
    "script",
    "command",
    "onclick",
    "onchange",
    "oninput",
    "onsubmit",
    "formula",
    "expression",
    "handler",
    "eval",
    "javascript",
    "action",
];

fn has_executable(value: &Value) -> bool {
    match value {
        Value::Object(entries) => entries.iter().any(|(key, entry)| {
            let lowered = key.trim().to_ascii_lowercase();
            EXECUTABLE_KEYS.contains(&lowered.as_str()) || has_executable(entry)
        }),
        Value::Array(items) => items.iter().any(has_executable),
        Value::String(text) => {
            let lowered = text.trim().to_ascii_lowercase();
            lowered.starts_with("javascript:")
        }
        _ => false,
    }
}

fn endpoint_key(endpoint: &AiEndpoint) -> Option<&str> {
    endpoint
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|key| key.chars().count() >= 8)
}

fn credential_in(endpoint: &AiEndpoint, messages: &[AiMessage]) -> bool {
    let Some(key) = endpoint_key(endpoint) else {
        return false;
    };
    messages.iter().any(|message| match &message.content {
        AiMessageContent::Text(text) => text.contains(key),
        AiMessageContent::Parts(parts) => parts.iter().any(|part| match part {
            AiContentPart::Text(text) | AiContentPart::ImageUrl(text) => text.contains(key),
        }),
    })
}

fn credential_shaped(value: &str) -> bool {
    let lower = value.to_lowercase();
    if lower.contains("bearer ")
        || lower.contains("bearer\t")
        || lower.contains("bearer\n")
        || lower.contains("bearer\r")
        || lower.contains("-----begin")
        || ["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_", "xoxb-", "xoxp-", "xoxa-", "xoxr-"]
            .iter()
            .any(|prefix| lower.contains(prefix))
    {
        return true;
    }
    let mut from = 0;
    while from < lower.len() {
        let start = match (
            lower[from..].find("sk-").map(|at| from + at),
            lower[from..].find("sk_").map(|at| from + at),
        ) {
            (Some(dash), Some(under)) => dash.min(under),
            (Some(start), None) | (None, Some(start)) => start,
            (None, None) => break,
        };
        let tail = lower[start + 3..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .filter(|c| c.is_ascii_alphanumeric())
            .count();
        if tail >= 16 {
            return true;
        }
        from = start + 3;
    }
    let mut from = 0;
    while let Some(at) = lower[from..].find("akia") {
        let start = from + at;
        let tail = lower[start + 4..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .count();
        if tail >= 12 {
            return true;
        }
        from = start + 4;
    }
    let mut from = 0;
    while let Some(scheme) = lower[from..].find("://") {
        let start = from + scheme;
        let rest = &lower[start + 3..];
        let end = rest.find('/').unwrap_or(rest.len());
        if rest[..end].contains('@') {
            return true;
        }
        from = start + 3;
    }
    const KEYS: [&str; 20] = [
        "password",
        "passwd",
        "api_key",
        "api-key",
        "apikey",
        "access_token",
        "access-token",
        "accesskey",
        "auth_token",
        "secret_key",
        "secret-key",
        "secretkey",
        "client_secret",
        "private_key",
        "privatekey",
        "token",
        "secret",
        "authorization",
        "credential",
        "credentials",
    ];
    KEYS.iter().any(|key| {
        let mut from = 0;
        while let Some(at) = lower[from..].find(key) {
            let mut rest = lower[from + at + key.len()..].trim_start();
            if rest.starts_with(['"', '\'', '`']) {
                rest = rest[1..].trim_start();
            }
            if rest.starts_with('=') || rest.starts_with(':') {
                return true;
            }
            from += at + key.len();
        }
        false
    })
}

fn shaped_in(value: &Value) -> bool {
    match value {
        Value::Object(entries) => entries
            .iter()
            .any(|(key, entry)| credential_shaped(key) || shaped_in(entry)),
        Value::Array(items) => items.iter().any(shaped_in),
        Value::String(text) => credential_shaped(text),
        _ => false,
    }
}

const MENU_REQUEST_KEYS: [&str; 6] = [
    "instruction",
    "menuId",
    "companyId",
    "sourceVersion",
    "projectedSchema",
    "syntheticRows",
];

const WORKSPACE_REQUEST_KEYS: [&str; 8] = [
    "instruction",
    "workspaceId",
    "companyId",
    "menuId",
    "sourceVersion",
    "menuVersion",
    "projectedSchema",
    "syntheticRows",
];

fn binding_ok(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 80
        && value.as_bytes()[0].is_ascii_lowercase()
        && !matches!(value.chars().next_back(), Some('.' | '_' | '-'))
        && !value.contains("..")
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase()
                || byte.is_ascii_digit()
                || byte == b'_'
                || byte == b'.'
                || byte == b'-'
        })
}

fn instruction_ok(value: &str) -> bool {
    !value.trim().is_empty()
        && value.chars().count() <= 4000
        && !value
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
}

fn value_contains(value: &Value, needle: &str) -> bool {
    match value {
        Value::Object(entries) => entries
            .iter()
            .any(|(key, entry)| key.contains(needle) || value_contains(entry, needle)),
        Value::Array(items) => items.iter().any(|entry| value_contains(entry, needle)),
        Value::String(text) => text.contains(needle),
        _ => false,
    }
}

fn validate_request(
    value: &Value,
    feature: Option<&str>,
    company_id: Option<&str>,
) -> Result<(), BusinessError> {
    if has_executable(value) {
        return Err(outbound_rejected());
    }
    if shaped_in(value) {
        return Err(credential_rejected());
    }
    let Some(request) = value.as_object() else {
        return Err(outbound_rejected());
    };
    let exact = |allowed: &[&str]| {
        request.len() == allowed.len()
            && allowed.iter().all(|key| request.contains_key(*key))
    };
    let keys_ok = match feature {
        Some(MENU_GENERATION_FEATURE) => exact(&MENU_REQUEST_KEYS),
        Some(WORKSPACE_GENERATION_FEATURE) => exact(&WORKSPACE_REQUEST_KEYS),
        Some(_) => false,
        None => exact(&MENU_REQUEST_KEYS) || exact(&WORKSPACE_REQUEST_KEYS),
    };
    if !keys_ok {
        return Err(outbound_rejected());
    }
    let Some(instruction) = request.get("instruction").and_then(Value::as_str) else {
        return Err(outbound_rejected());
    };
    if !instruction_ok(instruction) {
        return Err(outbound_rejected());
    }
    for key in ["companyId", "menuId", "workspaceId"] {
        if request.contains_key(key)
            && !request
                .get(key)
                .and_then(Value::as_str)
                .is_some_and(|entry| bounded(entry, 180))
        {
            return Err(outbound_rejected());
        }
    }
    for key in ["sourceVersion", "menuVersion"] {
        if request.contains_key(key)
            && !request
                .get(key)
                .and_then(Value::as_i64)
                .is_some_and(|entry| entry >= 1)
        {
            return Err(outbound_rejected());
        }
    }
    if let Some(expected) = company_id {
        if request.get("companyId").and_then(Value::as_str) != Some(expected) {
            return Err(company_mismatch());
        }
    }
    let Some(schema) = request.get("projectedSchema") else {
        return Err(outbound_rejected());
    };
    let projected: ProjectedSchema =
        serde_json::from_value(schema.clone()).map_err(|_| outbound_rejected())?;
    if projected.fields.is_empty() {
        return Err(outbound_rejected());
    }
    let mut names: BTreeSet<String> = BTreeSet::new();
    for field in &projected.fields {
        if !identifier(&field.name)
            || !bounded(&field.label, 120)
            || !binding_ok(&field.extension_field)
            || core_reference(&field.extension_field)
            || !names.insert(field.name.clone())
        {
            return Err(outbound_rejected());
        }
        if let Some(rule) = &field.validation {
            let (length_ok, value_ok) = match field.kind {
                MenuFieldKind::Text | MenuFieldKind::Date => (true, false),
                MenuFieldKind::Number | MenuFieldKind::Money => (false, true),
                MenuFieldKind::Boolean => (false, false),
            };
            let has_length = rule.min_length.is_some() || rule.max_length.is_some();
            let has_value = rule.min_value.is_some() || rule.max_value.is_some();
            if !rule_valid(rule) || (has_length && !length_ok) || (has_value && !value_ok) {
                return Err(outbound_rejected());
            }
        }
    }
    let Some(rows_value) = request.get("syntheticRows") else {
        return Err(outbound_rejected());
    };
    let rows: Vec<SyntheticRow> =
        serde_json::from_value(rows_value.clone()).map_err(|_| outbound_rejected())?;
    let expected =
        synthetic_rows(&projected.fields, rows.len()).map_err(|_| outbound_rejected())?;
    let rows_wire = serde_json::to_string(&rows).map_err(|_| outbound_rejected())?;
    let expected_wire = serde_json::to_string(&expected).map_err(|_| outbound_rejected())?;
    if rows_wire != expected_wire {
        return Err(outbound_rejected());
    }
    Ok(())
}

fn validate_outbound(
    endpoint: &AiEndpoint,
    messages: &[AiMessage],
    company_id: &str,
) -> Result<(), BusinessError> {
    if credential_in(endpoint, messages) {
        return Err(credential_rejected());
    }
    let users = messages
        .iter()
        .filter(|message| message.role == AiRole::User)
        .count();
    let systems = messages
        .iter()
        .filter(|message| message.role == AiRole::System)
        .count();
    if users != 1
        || systems > 1
        || (systems == 1
            && messages
                .first()
                .is_some_and(|message| message.role != AiRole::System))
    {
        return Err(outbound_rejected());
    }
    for message in messages {
        match &message.content {
            AiMessageContent::Parts(_) => return Err(outbound_rejected()),
            AiMessageContent::Text(text) => {
                if credential_shaped(text) {
                    return Err(credential_rejected());
                }
                if message.role == AiRole::System {
                    if text.trim().is_empty()
                        || text.chars().count() > 2048
                        || text.chars().any(char::is_control)
                    {
                        return Err(outbound_rejected());
                    }
                } else {
                    let value: Value =
                        serde_json::from_str(text).map_err(|_| outbound_rejected())?;
                    if endpoint_key(endpoint).is_some_and(|key| value_contains(&value, key)) {
                        return Err(credential_rejected());
                    }
                    validate_request(
                        &value,
                        endpoint
                            .gateway
                            .as_ref()
                            .map(|scope| scope.feature.as_str()),
                        Some(company_id),
                    )?;
                }
            }
        }
    }
    Ok(())
}

fn validate_generated(
    endpoint: &AiEndpoint,
    generated: &GeneratedJson,
) -> Result<(), BusinessError> {
    if has_executable(&generated.result) {
        return Err(BusinessError::invalid(
            "MENU_GENERATION_INVALID",
            "The AI provider returned a draft containing executable content.",
        ));
    }
    if let Some(key) = endpoint_key(endpoint) {
        if serde_json::to_string(&generated.result).is_ok_and(|text| text.contains(key)) {
            return Err(credential_rejected());
        }
    }
    if shaped_in(&generated.result) {
        return Err(credential_rejected());
    }
    Ok(())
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
    if let Err(error) = validate_request(&request, None, None) {
        if error.code == "MENU_GENERATION_CREDENTIAL_IN_PROMPT" {
            return Err(error);
        }
        return Err(simulation_invalid(invalid_request));
    }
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

    async fn usage_recorded(&self, endpoint: &AiEndpoint) -> Result<bool, BusinessError> {
        let snapshot = self.snapshot.clone().ok_or_else(unavailable)?;
        let measured =
            measured_usage(&snapshot, &self.company_id, endpoint).ok_or_else(unavailable)?;
        let mut connection = self
            .pool
            .raw()
            .acquire()
            .await
            .map_err(|_| unavailable())?;
        sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM ai_provider_usage WHERE id=$1 AND company_id=$2)",
        )
        .bind(measured.id)
        .bind(&self.company_id)
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| unavailable())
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
        let feature = measured.feature.to_owned();
        let branch_id = measured.branch_id.map(str::to_owned);
        let now = now_ms().ok_or_else(unavailable)?;
        let mut last = unavailable();
        for _ in 0..3 {
            let attempt_snapshot = snapshot.clone();
            let attempt_id = id.clone();
            let attempt_feature = feature.clone();
            let attempt_branch = branch_id.clone();
            let result: Result<(), PgTransactionError<BusinessError>> =
                PgUnitOfWork::new(self.pool.clone())
                    .run_once(TransactionOptions::default(), move |connection| {
                        Box::pin(async move {
                            if !ai_snapshot_holds(connection, &attempt_snapshot).await? {
                                return Err(unavailable().into());
                            }
                            ai_usage_statement(
                                connection,
                                AiUsageStatement {
                                    id: &attempt_id,
                                    snapshot: &attempt_snapshot,
                                    feature: &attempt_feature,
                                    status,
                                    input_tokens: tokens.0,
                                    output_tokens: tokens.1,
                                    branch_id: attempt_branch.as_deref(),
                                    now,
                                },
                            )
                            .await?;
                            if !ai_usage_matches(
                                connection,
                                &attempt_id,
                                &attempt_snapshot,
                                &attempt_feature,
                                status,
                                tokens,
                                attempt_branch.as_deref(),
                            )
                            .await?
                            {
                                return Err(usage_conflict().into());
                            }
                            Ok(())
                        })
                    })
                    .await;
            match result {
                Ok(()) => return Ok(()),
                Err(PgTransactionError::Business(error)) => return Err(error),
                Err(error) => last = into_business(error),
            }
        }
        Err(last)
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
        if let Some(snapshot) = self.snapshot.as_ref() {
            let funding =
                menu_provider_snapshot(snapshot, host_of(&endpoint.base_url).to_owned()).funding;
            let mismatch = match funding {
                MenuGenerationFunding::Local => loopback_base_url(&endpoint.base_url).is_err(),
                MenuGenerationFunding::Byok | MenuGenerationFunding::Erpx => {
                    loopback_base_url(&endpoint.base_url).is_ok()
                }
                MenuGenerationFunding::Simulation => false,
            };
            if mismatch {
                return Err(endpoint_rejected());
            }
        }
        validate_outbound(endpoint, messages, &self.company_id)?;
        if endpoint.gateway.is_some()
            && already_recorded(self.usage_recorded(endpoint).await.ok())
        {
            return Err(duplicate_request());
        }
        let generated = self.transport.generate(endpoint, messages, 2_000).await;
        match generated {
            Ok(generated) => {
                if let Err(error) = validate_generated(endpoint, &generated) {
                    if endpoint.gateway.is_some() {
                        let _ = self.record_measured_usage(
                            endpoint,
                            AiUsageStatus::Failed,
                            failed_usage_tokens(&generated),
                        ).await;
                    }
                    return Err(error);
                }
                if endpoint.gateway.is_some() {
                    let tokens = measured_tokens(generated.input_tokens, generated.output_tokens);
                    let tokens = match tokens {
                        Some(tokens) => tokens,
                        None => {
                            let _ = self.record_measured_usage(
                                endpoint,
                                AiUsageStatus::Failed,
                                failed_usage_tokens(&generated),
                            ).await;
                            return Err(BusinessError::invalid(
                                "AI_USAGE_INVALID",
                                "The AI provider returned invalid usage counts.",
                            ));
                        }
                    };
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
                            {"name": "note", "label": "note", "kind": "text", "required": true, "extensionField": "shift.note"}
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
        assert_eq!(first.result["title"], json!("note"));
        assert_eq!(first.result["version"], json!(1));
        assert_eq!(first.result["state"], json!("draft"));
        assert_eq!(
            first.result["storage"]["collection"],
            json!("ext_menu_shift_record")
        );
        assert_eq!(
            first.result["fields"],
            json!([{"name": "note", "label": "note", "kind": "text", "required": true, "extensionField": "shift.note"}])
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
                &[
                    AiMessage::system("design"),
                    AiMessage::user(clean_value().to_string()),
                ],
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

    #[tokio::test]
    async fn generate_local_lan_endpoint_denied_without_transport() {
        let seen = calls();
        let mut value = generation(
            seen.clone(),
            Some(snapshot(
                "company",
                Some("conn-2"),
                AiProviderFunding::Local,
                None,
            )),
        );
        let endpoint = AiEndpoint::new("http://192.168.1.20:11434/v1", "fixture-model");
        let error = value
            .generate(
                &endpoint,
                &[
                    AiMessage::system("design"),
                    AiMessage::user(clean_value().to_string()),
                ],
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_GENERATION_ENDPOINT_MISMATCH");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn generate_local_loopback_endpoint_reaches_transport() {
        let seen = calls();
        let mut value = generation(
            seen.clone(),
            Some(snapshot(
                "company",
                Some("conn-2"),
                AiProviderFunding::Local,
                None,
            )),
        );
        let endpoint = AiEndpoint::new("http://127.0.0.1:11434/v1", "fixture-model");
        let generated = value
            .generate(
                &endpoint,
                &[
                    AiMessage::system("design"),
                    AiMessage::user(clean_value().to_string()),
                ],
            )
            .await
            .unwrap();
        assert_eq!(generated.result, json!({"id": "menu-shift-record"}));
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            &[("http://127.0.0.1:11434/v1".to_owned(), 2, 2_000)]
        );
    }

    #[tokio::test]
    async fn generate_byok_loopback_endpoint_denied_without_transport() {
        let seen = calls();
        let mut value = generation(seen.clone(), Some(byok_snapshot()));
        let endpoint = AiEndpoint::new("http://127.0.0.1:11434/v1", "fixture-model");
        let error = value
            .generate(
                &endpoint,
                &[
                    AiMessage::system("design"),
                    AiMessage::user(clean_value().to_string()),
                ],
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_GENERATION_ENDPOINT_MISMATCH");
        assert!(seen.lock().unwrap().is_empty());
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
                &[
                    AiMessage::system("design"),
                    AiMessage::user(clean_value().to_string()),
                ],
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
                &[
                    AiMessage::system("design"),
                    AiMessage::user(clean_value().to_string()),
                ],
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
                &[
                    AiMessage::system("design"),
                    AiMessage::user(clean_value().to_string()),
                ],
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
                &[
                    AiMessage::system("design"),
                    AiMessage::user(clean_value().to_string()),
                ],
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
                &[
                    AiMessage::system("design"),
                    AiMessage::user(clean_value().to_string()),
                ],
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

    struct CapturingTransport {
        texts: Arc<Mutex<Vec<String>>>,
        result: Value,
    }

    impl MenuGenerationTransport for CapturingTransport {
        fn generate<'a>(
            &'a self,
            _endpoint: &'a AiEndpoint,
            messages: &'a [AiMessage],
            _max_tokens: i64,
        ) -> MenuGenerationTransportFuture<'a> {
            for message in messages {
                match &message.content {
                    AiMessageContent::Text(text) => {
                        self.texts.lock().unwrap().push(text.clone())
                    }
                    AiMessageContent::Parts(parts) => {
                        for part in parts {
                            match part {
                                AiContentPart::Text(text) | AiContentPart::ImageUrl(text) => {
                                    self.texts.lock().unwrap().push(text.clone())
                                }
                            }
                        }
                    }
                }
            }
            let result = self.result.clone();
            Box::pin(async move {
                Ok(GeneratedJson {
                    result,
                    input_tokens: 11,
                    output_tokens: 7,
                })
            })
        }
    }

    fn capturing_generation(
        texts: Arc<Mutex<Vec<String>>>,
        result: Value,
    ) -> PgMenuGeneration {
        let mut value = PgMenuGeneration::new(
            lazy_pool(),
            "company",
            "acme",
            AiProviderEnv::default(),
            None,
            Arc::new(CapturingTransport { texts, result }),
        );
        value.snapshot = Some(byok_snapshot());
        value
    }

    fn clean_value() -> Value {
        json!({
            "instruction": "design a shift record menu",
            "menuId": "menu-shift-record",
            "companyId": "company",
            "sourceVersion": 1,
            "projectedSchema": {
                "fields": [
                    {"name": "note", "label": "note", "kind": "text", "required": true, "extensionField": "shift.note"}
                ]
            },
            "syntheticRows": [
                {"id": "synthetic-0001", "synthetic": true, "values": {"note": "synthetic note 1"}}
            ]
        })
    }

    #[tokio::test]
    async fn generate_captures_clean_fake_request_without_forbidden_content() {
        let texts = Arc::new(Mutex::new(Vec::new()));
        let mut value = capturing_generation(texts.clone(), json!({"id": "menu-shift-record"}));
        let mut endpoint = AiEndpoint::new("https://provider.example/v1", "fixture-model");
        endpoint.api_key = Some("test-key-123456".to_owned());
        let generated = value
            .generate(
                &endpoint,
                &[
                    AiMessage::system("design a menu"),
                    AiMessage::user(clean_value().to_string()),
                ],
            )
            .await
            .unwrap();
        assert_eq!(generated.result, json!({"id": "menu-shift-record"}));
        let captured = texts.lock().unwrap().join("\n");
        assert!(captured.contains("synthetic-0001"), "{captured}");
        assert!(captured.contains("\"note\""), "{captured}");
        for forbidden in [
            "test-key-123456",
            "copied production value",
            "live secret",
            "\"default\"",
            "\"audience\"",
            "secret_note",
        ] {
            assert!(!captured.contains(forbidden), "{forbidden} in {captured}");
        }
    }

    #[tokio::test]
    async fn generate_rejects_credential_in_prompt_without_transport() {
        let texts = Arc::new(Mutex::new(Vec::new()));
        let mut value = capturing_generation(texts.clone(), json!({"id": "menu-shift-record"}));
        let mut endpoint = AiEndpoint::new("https://provider.example/v1", "fixture-model");
        endpoint.api_key = Some("test-key-123456".to_owned());
        let mut poisoned = clean_value();
        poisoned["instruction"] = json!("Draft using test-key-123456");
        let error = value
            .generate(
                &endpoint,
                &[
                    AiMessage::system("design a menu"),
                    AiMessage::user(poisoned.to_string()),
                ],
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_GENERATION_CREDENTIAL_IN_PROMPT");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert!(texts.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn generate_rejects_credential_shaped_inputs_without_transport() {
        let endpoint = AiEndpoint::new("https://provider.example/v1", "fixture-model");
        let mut instruction = clean_value();
        instruction["instruction"] = json!("Draft using sk-live-1234567890abcdef");
        let mut label = clean_value();
        label["projectedSchema"]["fields"][0]["label"] = json!("api_key=prod-value");
        let mut extension = clean_value();
        extension["projectedSchema"]["fields"][0]["extensionField"] =
            json!("ghp_1234567890abcdef");
        let mut synthetic = clean_value();
        synthetic["syntheticRows"][0]["values"]["note"] = json!("Bearer abcdefghijklmnop");
        for poisoned in [instruction, label, extension, synthetic] {
            let texts = Arc::new(Mutex::new(Vec::new()));
            let mut value =
                capturing_generation(texts.clone(), json!({"id": "menu-shift-record"}));
            let error = value
                .generate(
                    &endpoint,
                    &[
                        AiMessage::system("design a menu"),
                        AiMessage::user(poisoned.to_string()),
                    ],
                )
                .await
                .unwrap_err();
            assert_eq!(error.code, "MENU_GENERATION_CREDENTIAL_IN_PROMPT");
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert!(texts.lock().unwrap().is_empty());
        }
        let texts = Arc::new(Mutex::new(Vec::new()));
        let mut value = capturing_generation(texts.clone(), json!({"id": "menu-shift-record"}));
        let error = value
            .generate(
                &endpoint,
                &[
                    AiMessage::system("sk-live-1234567890abcdef"),
                    AiMessage::user(clean_value().to_string()),
                ],
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_GENERATION_CREDENTIAL_IN_PROMPT");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert!(texts.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn generate_rejects_defaults_live_rows_and_executable_keys_without_transport() {
        let endpoint = AiEndpoint::new("https://provider.example/v1", "fixture-model");
        let mut with_default = clean_value();
        with_default["projectedSchema"]["fields"][0]["default"] =
            json!("copied production value");
        let mut with_audience = clean_value();
        with_audience["projectedSchema"]["fields"][0]["audience"] = json!(["managers"]);
        let mut live_row = clean_value();
        live_row["syntheticRows"][0]["synthetic"] = json!(false);
        live_row["syntheticRows"][0]["id"] = json!("record-1");
        live_row["syntheticRows"][0]["values"]["note"] = json!("live secret");
        let mut unprojected_row = clean_value();
        unprojected_row["syntheticRows"][0]["values"] = json!({"secret_note": "live secret"});
        let mut extra_records = clean_value();
        extra_records["records"] = json!([{"note": "live secret"}]);
        let mut executable_field = clean_value();
        executable_field["projectedSchema"]["fields"][0]["onClick"] = json!("alert(1)");
        let mut typed_note = clean_value();
        typed_note["projectedSchema"]["fieldTypes"] = json!([{"note": "live secret"}]);
        let mut typed_bad_type = clean_value();
        typed_bad_type["projectedSchema"]["fieldTypes"] =
            json!([{"kind": "text", "valueType": "string", "money": "live secret"}]);
        let mut validation_note = clean_value();
        validation_note["projectedSchema"]["fields"][0]["validation"] =
            json!({"note": "live secret"});
        let mut validation_bad_type = clean_value();
        validation_bad_type["projectedSchema"]["fields"][0]["validation"] =
            json!({"minLength": "live secret"});
        for poisoned in [
            with_default,
            with_audience,
            live_row,
            unprojected_row,
            extra_records,
            executable_field,
            typed_note,
            typed_bad_type,
            validation_note,
            validation_bad_type,
        ] {
            let texts = Arc::new(Mutex::new(Vec::new()));
            let mut value =
                capturing_generation(texts.clone(), json!({"id": "menu-shift-record"}));
            let error = value
                .generate(
                    &endpoint,
                    &[
                        AiMessage::system("design a menu"),
                        AiMessage::user(poisoned.to_string()),
                    ],
                )
                .await
                .unwrap_err();
            assert_eq!(error.code, "MENU_GENERATION_OUTBOUND_REJECTED");
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert!(texts.lock().unwrap().is_empty());
        }
        let texts = Arc::new(Mutex::new(Vec::new()));
        let mut value = capturing_generation(texts.clone(), json!({"id": "menu-shift-record"}));
        let error = value
            .generate(
                &endpoint,
                &[AiMessage::user_parts(vec![AiContentPart::Text(
                    "live secret".to_owned(),
                )])],
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_GENERATION_OUTBOUND_REJECTED");
        assert!(texts.lock().unwrap().is_empty());
        for text in [
            "live secret in plain user text",
            "{\"instruction\":\"design\",\"projectedSchema\":{",
        ] {
            let texts = Arc::new(Mutex::new(Vec::new()));
            let mut value =
                capturing_generation(texts.clone(), json!({"id": "menu-shift-record"}));
            let error = value
                .generate(
                    &endpoint,
                    &[
                        AiMessage::system("design a menu"),
                        AiMessage::user(text),
                    ],
                )
                .await
                .unwrap_err();
            assert_eq!(error.code, "MENU_GENERATION_OUTBOUND_REJECTED");
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert!(texts.lock().unwrap().is_empty());
        }
        let texts = Arc::new(Mutex::new(Vec::new()));
        let mut value = capturing_generation(texts.clone(), json!({"id": "menu-shift-record"}));
        let mut valid_typed = clean_value();
        valid_typed["projectedSchema"]["fieldTypes"] = json!([{
            "kind": "text",
            "valueType": "string",
            "money": false,
            "lengthBounds": true,
            "valueBounds": false
        }]);
        valid_typed["projectedSchema"]["fields"][0]["validation"] =
            json!({"minLength": 1, "maxLength": 200});
        let generated = value
            .generate(
                &endpoint,
                &[
                    AiMessage::system("design a menu"),
                    AiMessage::user(valid_typed.to_string()),
                ],
            )
            .await
            .unwrap();
        assert_eq!(generated.result, json!({"id": "menu-shift-record"}));
        assert_eq!(texts.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn generate_rejects_executable_controls_in_provider_output() {
        let texts = Arc::new(Mutex::new(Vec::new()));
        let result = json!({
            "id": "menu-shift-record",
            "fields": [{"name": "note", "script": "alert(1)"}]
        });
        let mut value = capturing_generation(texts.clone(), result);
        let endpoint = AiEndpoint::new("https://provider.example/v1", "fixture-model");
        let error = value
            .generate(
                &endpoint,
                &[
                    AiMessage::system("design a menu"),
                    AiMessage::user(clean_value().to_string()),
                ],
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_GENERATION_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(texts.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn generate_scoped_rejected_output_keeps_original_error() {
        let texts = Arc::new(Mutex::new(Vec::new()));
        let result = json!({
            "id": "menu-shift-record",
            "fields": [{"name": "note", "script": "alert(1)"}]
        });
        let mut value = capturing_generation(texts.clone(), result);
        let endpoint = scoped_endpoint(gateway_scope(FundingSource::Byok, Some("conn-1")));
        let error = value
            .generate(
                &endpoint,
                &[
                    AiMessage::system("design a menu"),
                    AiMessage::user(clean_value().to_string()),
                ],
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_GENERATION_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(texts.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn generate_rejects_credential_echoed_in_provider_output() {
        let texts = Arc::new(Mutex::new(Vec::new()));
        let mut value =
            capturing_generation(texts.clone(), json!({"id": "test-key-123456"}));
        let mut endpoint = AiEndpoint::new("https://provider.example/v1", "fixture-model");
        endpoint.api_key = Some("test-key-123456".to_owned());
        let error = value
            .generate(
                &endpoint,
                &[
                    AiMessage::system("design a menu"),
                    AiMessage::user(clean_value().to_string()),
                ],
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_GENERATION_CREDENTIAL_IN_PROMPT");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(texts.lock().unwrap().len(), 2);
    }

    fn workspace_value() -> Value {
        json!({
            "instruction": "design a shift workspace",
            "workspaceId": "workspace-shift",
            "companyId": "company",
            "menuId": "menu-shift-record",
            "sourceVersion": 1,
            "menuVersion": 2,
            "projectedSchema": {
                "fields": [
                    {"name": "note", "label": "note", "kind": "text", "required": true, "extensionField": "shift.note"}
                ]
            },
            "syntheticRows": [
                {"id": "synthetic-0001", "synthetic": true, "values": {"note": "synthetic note 1"}}
            ]
        })
    }

    fn workspace_scope() -> AiGatewayScope {
        let mut scope = gateway_scope(FundingSource::Byok, Some("conn-1"));
        scope.feature = WORKSPACE_GENERATION_FEATURE.to_owned();
        scope
    }

    #[test]
    fn measured_usage_accepts_workspace_feature() {
        let snapshot = byok_snapshot();
        let endpoint = scoped_endpoint(workspace_scope());
        let measured = measured_usage(&snapshot, "company", &endpoint).unwrap();
        assert_eq!(measured.feature, WORKSPACE_GENERATION_FEATURE);
        assert_eq!(measured.id, "menu-key-1");
    }

    #[tokio::test]
    async fn generate_accepts_workspace_request_without_scope() {
        let texts = Arc::new(Mutex::new(Vec::new()));
        let mut value = capturing_generation(texts.clone(), json!({"id": "workspace-shift"}));
        let endpoint = AiEndpoint::new("https://provider.example/v1", "fixture-model");
        let generated = value
            .generate(
                &endpoint,
                &[
                    AiMessage::system("design a workspace"),
                    AiMessage::user(workspace_value().to_string()),
                ],
            )
            .await
            .unwrap();
        assert_eq!(generated.result, json!({"id": "workspace-shift"}));
        assert_eq!(texts.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn generate_rejects_workspace_keys_under_menu_scope_without_transport() {
        let texts = Arc::new(Mutex::new(Vec::new()));
        let mut value = capturing_generation(texts.clone(), json!({"id": "workspace-shift"}));
        let endpoint = scoped_endpoint(gateway_scope(FundingSource::Byok, Some("conn-1")));
        let error = value
            .generate(
                &endpoint,
                &[
                    AiMessage::system("design a workspace"),
                    AiMessage::user(workspace_value().to_string()),
                ],
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_GENERATION_OUTBOUND_REJECTED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert!(texts.lock().unwrap().is_empty());
        let workspace_endpoint = scoped_endpoint(workspace_scope());
        assert!(
            validate_outbound(
                &workspace_endpoint,
                &[AiMessage::user(workspace_value().to_string())],
                "company",
            )
            .is_ok()
        );
        let mut poisoned = workspace_value();
        poisoned["records"] = json!([{"note": "live secret"}]);
        let error = validate_outbound(
            &workspace_endpoint,
            &[AiMessage::user(poisoned.to_string())],
            "company",
        )
        .unwrap_err();
        assert_eq!(error.code, "MENU_GENERATION_OUTBOUND_REJECTED");
    }

    #[tokio::test]
    async fn generate_rejects_live_values_in_schema_channels_without_transport() {
        let endpoint = AiEndpoint::new("https://provider.example/v1", "fixture-model");
        let mut kind = clean_value();
        kind["projectedSchema"]["fields"][0]["kind"] = json!("live secret value");
        let mut label = clean_value();
        label["projectedSchema"]["fields"][0]["label"] = json!("x".repeat(121));
        let mut version = clean_value();
        version["sourceVersion"] = json!("live secret");
        let mut synthetic = clean_value();
        synthetic["syntheticRows"][0]["values"]["note"] = json!("live secret");
        for poisoned in [kind, label, version, synthetic] {
            let texts = Arc::new(Mutex::new(Vec::new()));
            let mut value =
                capturing_generation(texts.clone(), json!({"id": "menu-shift-record"}));
            let error = value
                .generate(
                    &endpoint,
                    &[
                        AiMessage::system("design a menu"),
                        AiMessage::user(poisoned.to_string()),
                    ],
                )
                .await
                .unwrap_err();
            assert_eq!(error.code, "MENU_GENERATION_OUTBOUND_REJECTED");
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert!(texts.lock().unwrap().is_empty());
        }
        let texts = Arc::new(Mutex::new(Vec::new()));
        let mut value = capturing_generation(texts.clone(), json!({"id": "menu-shift-record"}));
        let mut foreign = clean_value();
        foreign["companyId"] = json!("other-company");
        let error = value
            .generate(
                &endpoint,
                &[
                    AiMessage::system("design a menu"),
                    AiMessage::user(foreign.to_string()),
                ],
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_GENERATION_COMPANY_MISMATCH");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert!(texts.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn generate_rejects_escaped_credential_and_bad_message_shape_without_transport() {
        let texts = Arc::new(Mutex::new(Vec::new()));
        let mut value = capturing_generation(texts.clone(), json!({"id": "menu-shift-record"}));
        let mut endpoint = AiEndpoint::new("https://provider.example/v1", "fixture-model");
        endpoint.api_key = Some("test-key-123456".to_owned());
        let mut poisoned = clean_value();
        poisoned["instruction"] = json!("test-key-123456");
        let escaped = poisoned.to_string().replace('-', "\\u002d");
        let error = value
            .generate(
                &endpoint,
                &[AiMessage::system("design a menu"), AiMessage::user(escaped)],
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, "MENU_GENERATION_CREDENTIAL_IN_PROMPT");
        assert!(texts.lock().unwrap().is_empty());
        let plain = AiEndpoint::new("https://provider.example/v1", "fixture-model");
        let clean = clean_value().to_string();
        for messages in [
            Vec::new(),
            vec![AiMessage::system("design a menu")],
            vec![AiMessage::user(clean.clone()), AiMessage::user(clean.clone())],
            vec![
                AiMessage::user(clean.clone()),
                AiMessage::system("design a menu"),
            ],
            vec![AiMessage::system("x".repeat(2049)), AiMessage::user(clean.clone())],
        ] {
            let error = validate_outbound(&plain, &messages, "company").unwrap_err();
            assert_eq!(error.code, "MENU_GENERATION_OUTBOUND_REJECTED");
        }
    }

    #[tokio::test]
    async fn generate_rejects_credential_shaped_user_fields_without_transport() {
        let endpoint = AiEndpoint::new("https://provider.example/v1", "fixture-model");
        let mut instruction = clean_value();
        instruction["instruction"] = json!("Draft using Bearer synthetic-placeholder-0001");
        let mut label = clean_value();
        label["projectedSchema"]["fields"][0]["label"] = json!("api_key=synthetic-placeholder");
        let mut named = clean_value();
        named["token"] = json!("synthetic-placeholder");
        for poisoned in [instruction, label, named] {
            let texts = Arc::new(Mutex::new(Vec::new()));
            let mut value =
                capturing_generation(texts.clone(), json!({"id": "menu-shift-record"}));
            let error = value
                .generate(
                    &endpoint,
                    &[
                        AiMessage::system("design a menu"),
                        AiMessage::user(poisoned.to_string()),
                    ],
                )
                .await
                .unwrap_err();
            assert_eq!(error.code, "MENU_GENERATION_CREDENTIAL_IN_PROMPT");
            assert_eq!(error.kind, FailureKind::Forbidden);
            assert!(texts.lock().unwrap().is_empty());
        }
    }

    #[test]
    fn failed_usage_tokens_retain_actual_costs() {
        let generated = GeneratedJson {
            result: json!({"id": "menu-shift-record"}),
            input_tokens: 11,
            output_tokens: 7,
        };
        assert_eq!(failed_usage_tokens(&generated), (11, 7));
        let invalid = GeneratedJson {
            result: json!({"id": "menu-shift-record"}),
            input_tokens: -1,
            output_tokens: 7,
        };
        assert_eq!(failed_usage_tokens(&invalid), (0, 0));
    }

    #[test]
    fn already_recorded_blocks_only_on_confirmed_row() {
        assert!(already_recorded(Some(true)));
        assert!(!already_recorded(Some(false)));
        assert!(!already_recorded(None));
        assert_eq!(
            duplicate_request().code,
            "MENU_GENERATION_IDEMPOTENCY_CONFLICT"
        );
        assert_eq!(duplicate_request().kind, FailureKind::Conflict);
        assert_eq!(usage_conflict().code, "MENU_GENERATION_USAGE_CONFLICT");
        assert_eq!(usage_conflict().kind, FailureKind::Conflict);
    }

    #[test]
    fn measured_usage_never_crosses_local_and_erpx_funding() {
        let local = snapshot("company", Some("conn-2"), AiProviderFunding::Local, None);
        assert!(
            measured_usage(
                &local,
                "company",
                &scoped_endpoint(gateway_scope(FundingSource::Erpx, Some("conn-2"))),
            )
            .is_none()
        );
        let erpx = snapshot("company", None, AiProviderFunding::Erpx, Some("digest-1"));
        assert!(
            measured_usage(
                &erpx,
                "company",
                &scoped_endpoint(gateway_scope(FundingSource::Local, None)),
            )
            .is_none()
        );
    }

    #[tokio::test]
    async fn generate_scoped_surfaces_usage_write_failure_without_draft() {
        let seen = calls();
        let mut value = generation(seen.clone(), Some(byok_snapshot()));
        let endpoint = scoped_endpoint(gateway_scope(FundingSource::Byok, Some("conn-1")));
        let error = value
            .generate(
                &endpoint,
                &[
                    AiMessage::system("design"),
                    AiMessage::user(clean_value().to_string()),
                ],
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, "SUPPLEMENTARY_MENU_GENERATION_UNAVAILABLE");
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(seen.lock().unwrap().len(), 1);
    }
}
