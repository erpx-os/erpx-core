//! AI provider and selection use cases. Credential sealing, provider transport
//! and live discovery are ports; this layer makes the retained decisions and
//! never stores or logs a key.
use crate::providers::domain_providers::{
    AiConnection, AiConnectionInput, AiDisableInput, AiDiscoveryInput, AiGeneration, AiProtocol,
    AiRevision, AiSelection, AiSelectionInput, AiVersionInput, AuthMode, DEFAULT_AI_NAME,
    ImageMode, SelectionMode, ai_base_url, connection_not_found, credential_unavailable,
    revision_unavailable, transport_unavailable,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_workflow_server::public::commands::{CommandActor, CommandJson};
use serde_json::{Value, json};
use std::future::Future;

#[derive(Clone, Debug)]
pub struct AiActor {
    pub holding_id: String,
    pub command: CommandActor,
    pub roles: Vec<String>,
}

impl AiActor {
    pub fn new(holding_id: impl Into<String>, command: CommandActor, roles: Vec<String>) -> Self {
        Self {
            holding_id: holding_id.into(),
            command,
            roles,
        }
    }

    pub fn company_id(&self) -> &str {
        self.command.company_id.as_str()
    }

    pub fn user_id(&self) -> &str {
        self.command.user_id.as_str()
    }

    pub fn has_role(&self, role: &str) -> bool {
        self.roles.iter().any(|value| value == role)
    }

    pub fn require_admin(&self) -> Result<(), BusinessError> {
        if self.has_role("holding_owner") || self.has_role("it_admin") {
            Ok(())
        } else {
            Err(BusinessError::new(
                FailureKind::Forbidden,
                "AI_ADMIN_REQUIRED",
                "A company owner or IT administrator is required.",
            ))
        }
    }

    pub fn require_owner(&self) -> Result<(), BusinessError> {
        if self.has_role("holding_owner") {
            Ok(())
        } else {
            Err(BusinessError::new(
                FailureKind::Forbidden,
                "AI_OWNER_REQUIRED",
                "Only the company owner can rename the Home AI.",
            ))
        }
    }
}

#[derive(Clone, Debug)]
pub struct AiProviderMutationCommon {
    pub key: String,
    pub operation: &'static str,
    pub record_id: String,
    pub version: i64,
    pub input: CommandJson,
    pub now: i64,
}

#[derive(Clone, Debug)]
#[allow(clippy::large_enum_variant)] // one owned mutation per command, not a hot collection
pub enum AiProviderMutationAction {
    Save {
        input: AiConnectionInput,
        previous: Option<AiRevision>,
        existing: Option<AiConnection>,
        sealed_credential: SealedCredential,
    },
    Test {
        connection_id: String,
        revision: AiRevision,
        expected_version: i64,
        text_verified: bool,
        image_verified: bool,
        error: Option<String>,
    },
    Activate {
        connection_id: String,
        expected_version: i64,
    },
    Disable {
        connection_id: String,
        expected_version: i64,
        disable_uses: bool,
        remove: bool,
    },
    Select {
        input: AiSelectionInput,
        current_name: String,
    },
}

#[derive(Clone, Debug)]
pub struct AiProviderMutation {
    pub common: AiProviderMutationCommon,
    pub action: AiProviderMutationAction,
}

/// The exact credential effect of one save. `Keep` preserves the retained
/// sealed value; `Clear` removes it; `Replace` stores a newly sealed value. The
/// sealed value itself is never placed in the command input or result.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum SealedCredential {
    #[default]
    Keep,
    Clear,
    Replace(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiUsage {
    pub connection_id: Option<String>,
    pub model: String,
    pub requests: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub failures: i64,
}

pub trait AiProviderPorts {
    type Error: From<BusinessError> + Send;

    fn actor(&self) -> &AiActor;
    fn now(&self) -> i64;
    fn authorize(
        &mut self,
        owner_only: bool,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
    fn replay(
        &mut self,
        key: &str,
        operation: &str,
        record_id: &str,
        input: &CommandJson,
    ) -> impl Future<Output = Result<Option<Value>, Self::Error>> + Send;
    fn commit(
        &mut self,
        mutation: &AiProviderMutation,
        result: &Value,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
    fn connections(
        &mut self,
    ) -> impl Future<Output = Result<Vec<AiConnection>, Self::Error>> + Send;
    fn connection(
        &mut self,
        id: &str,
    ) -> impl Future<Output = Result<Option<AiConnection>, Self::Error>> + Send;
    fn revision(
        &mut self,
        connection: &AiConnection,
        active: bool,
    ) -> impl Future<Output = Result<Option<AiRevision>, Self::Error>> + Send;
    fn selection(
        &mut self,
    ) -> impl Future<Output = Result<Option<AiSelection>, Self::Error>> + Send;
    fn usage(
        &mut self,
        since: i64,
    ) -> impl Future<Output = Result<Vec<AiUsage>, Self::Error>> + Send;
    fn seal_key(
        &mut self,
        connection_id: &str,
        key: &str,
    ) -> impl Future<Output = Result<String, Self::Error>> + Send;
    fn open_key(
        &mut self,
        connection_id: &str,
    ) -> impl Future<Output = Result<Option<String>, Self::Error>> + Send;
    fn generate(
        &mut self,
        connection: &AiConnection,
        revision: &AiRevision,
        kind: GenerateKind,
    ) -> impl Future<Output = Result<AiGeneration, Self::Error>> + Send;
    fn request_models(
        &mut self,
        base_url: &str,
        api_key: Option<&str>,
    ) -> impl Future<Output = Result<Vec<String>, Self::Error>> + Send;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GenerateKind {
    Text,
    Image,
}

fn input_json<T: serde::Serialize>(input: &T) -> Result<CommandJson, BusinessError> {
    CommandJson::from_serializable(input)
}

fn rule(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

fn key_digest(key: &str) -> String {
    ring::digest::digest(&ring::digest::SHA256, key.as_bytes())
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn version_conflict() -> BusinessError {
    rule(
        FailureKind::Conflict,
        "AI_VERSION_CONFLICT",
        "The connection changed. Refresh before testing.",
    )
}

async fn connection<P: AiProviderPorts>(ports: &mut P, id: &str) -> Result<AiConnection, P::Error> {
    let row = ports
        .connection(id)
        .await?
        .ok_or_else(connection_not_found)
        .map_err(Into::into)?;
    if row.id.as_str() != id || row.company_id != ports.actor().company_id() {
        return Err(connection_not_found().into());
    }
    Ok(row)
}

async fn revision<P: AiProviderPorts>(
    ports: &mut P,
    connection: &AiConnection,
    active: bool,
) -> Result<AiRevision, P::Error> {
    let row = ports
        .revision(connection, active)
        .await?
        .ok_or_else(revision_unavailable)
        .map_err(Into::into)?;
    let expected = if active {
        connection.active_revision
    } else {
        Some(connection.draft_revision)
    };
    if row.connection_id != connection.id || Some(row.revision) != expected {
        return Err(revision_unavailable().into());
    }
    Ok(row)
}

async fn own_selection<P: AiProviderPorts>(
    ports: &mut P,
) -> Result<Option<AiSelection>, P::Error> {
    let selection = ports.selection().await?;
    Ok(
        selection.filter(|value| value.company_id == ports.actor().company_id()),
    )
}

pub async fn save_ai_connection<P: AiProviderPorts>(
    ports: &mut P,
    id: Option<&str>,
    raw: &Value,
    key: &str,
) -> Result<Value, P::Error> {
    ports.authorize(false).await?;
    let input = AiConnectionInput::parse(raw)?;
    let record_id = id.map(str::to_owned).unwrap_or_else(|| format!("ai-{key}"));
    let operation = "ai.connection.save";
    let mut recorded = input.clone();
    if let Some(api_key) = &recorded.api_key {
        recorded.api_key = Some(key_digest(api_key));
    }
    let canonical = input_json(&recorded)?;
    if let Some(prior) = ports.replay(key, operation, &record_id, &canonical).await? {
        return Ok(prior);
    }
    let existing = match id {
        Some(id) => Some(connection(ports, id).await?),
        None => None,
    };
    let previous = match &existing {
        Some(row) => Some(revision(ports, row, false).await?),
        None => None,
    };
    if let Some(previous) = &previous
        && previous.base_url != input.base_url
        && previous.has_credential
        && input.auth_mode == AuthMode::Bearer
        && !input.remove_key
        && input.api_key.is_none()
    {
        return Err(rule(
            FailureKind::InvalidInput,
            "AI_KEY_REQUIRED",
            "Enter a new API key when changing the provider URL.",
        )
        .into());
    }
    let credential_required = input.auth_mode == AuthMode::Bearer
        && !input.remove_key
        && input.api_key.is_none()
        && previous
            .as_ref()
            .is_none_or(|revision| !revision.has_credential);
    if credential_required {
        // A new Bearer connection cannot be persisted without a sealed key.
        return Err(credential_unavailable().into());
    }
    let sealed_credential = if input.auth_mode == AuthMode::None || input.remove_key {
        SealedCredential::Clear
    } else if input.api_key.is_some() {
        // The adapter persists only the sealed form. A missing key service
        // fails closed here rather than storing plaintext.
        SealedCredential::Replace(
            ports
                .seal_key(&record_id, input.api_key.as_deref().unwrap_or_default())
                .await
                .map_err(|_| credential_unavailable().into())?,
        )
    } else {
        SealedCredential::Keep
    };
    let mut stored = input;
    stored.api_key = None;
    let version = existing.as_ref().map_or(1, |row| row.version + 1);
    let result = json!({"id": record_id, "version": version});
    ports
        .commit(
            &AiProviderMutation {
                common: AiProviderMutationCommon {
                    key: key.to_owned(),
                    operation,
                    record_id,
                    version,
                    input: canonical,
                    now: ports.now(),
                },
                action: AiProviderMutationAction::Save {
                    input: stored,
                    previous,
                    existing,
                    sealed_credential,
                },
            },
            &result,
        )
        .await?;
    Ok(result)
}

pub async fn test_ai_connection<P: AiProviderPorts>(
    ports: &mut P,
    id: &str,
    raw: &Value,
    key: &str,
) -> Result<Value, P::Error> {
    ports.authorize(false).await?;
    let input = AiVersionInput::parse(raw)?;
    let operation = "ai.connection.test";
    let canonical = input_json(&input)?;
    if let Some(prior) = ports.replay(key, operation, id, &canonical).await? {
        return Ok(prior);
    }
    let row = connection(ports, id).await?;
    let current = revision(ports, &row, false).await?;
    if row.version != input.expected_version {
        return Err(version_conflict().into());
    }
    if current.auth_mode == AuthMode::Bearer && !current.has_credential {
        return Err(rule(
            FailureKind::InvalidInput,
            "AI_KEY_REQUIRED",
            "Enter an API key before testing this Bearer connection.",
        )
        .into());
    }
    let text = ports
        .generate(&row, &current, GenerateKind::Text)
        .await
        .map_err(|_| transport_unavailable().into())?;
    let text_verified = text.result.get("ok").and_then(Value::as_bool) == Some(true);
    if !text_verified {
        return Err(rule(
            FailureKind::Unavailable,
            "AI_JSON_UNSUPPORTED",
            "The text model did not return the expected JSON test result.",
        )
        .into());
    }
    let (image_verified, error) = if current.image_model.is_some() {
        let image = ports
            .generate(&row, &current, GenerateKind::Image)
            .await
            .map_err(|_| transport_unavailable().into())?;
        let color = image
            .result
            .get("color")
            .and_then(Value::as_str)
            .map(str::trim)
            .map(str::to_ascii_lowercase);
        if color.as_deref() == Some("red") {
            (true, None)
        } else {
            (
                false,
                Some("The image model did not pass the synthetic image test.".to_owned()),
            )
        }
    } else {
        (false, None)
    };
    let version = input.expected_version + 1;
    let result = json!({
        "id": id,
        "version": version,
        "textVerified": text_verified,
        "imageVerified": image_verified,
        "error": error,
    });
    ports
        .commit(
            &AiProviderMutation {
                common: AiProviderMutationCommon {
                    key: key.to_owned(),
                    operation,
                    record_id: id.to_owned(),
                    version,
                    input: canonical,
                    now: ports.now(),
                },
                action: AiProviderMutationAction::Test {
                    connection_id: id.to_owned(),
                    revision: current,
                    expected_version: input.expected_version,
                    text_verified,
                    image_verified,
                    error,
                },
            },
            &result,
        )
        .await?;
    Ok(result)
}

pub async fn activate_ai_connection<P: AiProviderPorts>(
    ports: &mut P,
    id: &str,
    raw: &Value,
    key: &str,
) -> Result<Value, P::Error> {
    ports.authorize(false).await?;
    let input = AiVersionInput::parse(raw)?;
    let operation = "ai.connection.activate";
    let canonical = input_json(&input)?;
    if let Some(prior) = ports.replay(key, operation, id, &canonical).await? {
        return Ok(prior);
    }
    let row = connection(ports, id).await?;
    let current = revision(ports, &row, false).await?;
    if !current.text_verified {
        return Err(rule(
            FailureKind::InvalidInput,
            "AI_TEST_REQUIRED",
            "Test this revision successfully before activation.",
        )
        .into());
    }
    if row.version != input.expected_version {
        return Err(version_conflict().into());
    }
    let version = input.expected_version + 1;
    let result = json!({"id": id, "version": version});
    ports
        .commit(
            &AiProviderMutation {
                common: AiProviderMutationCommon {
                    key: key.to_owned(),
                    operation,
                    record_id: id.to_owned(),
                    version,
                    input: canonical,
                    now: ports.now(),
                },
                action: AiProviderMutationAction::Activate {
                    connection_id: id.to_owned(),
                    expected_version: input.expected_version,
                },
            },
            &result,
        )
        .await?;
    Ok(result)
}

pub async fn disable_ai_connection<P: AiProviderPorts>(
    ports: &mut P,
    id: &str,
    raw: &Value,
    key: &str,
) -> Result<Value, P::Error> {
    ports.authorize(false).await?;
    let input = AiDisableInput::parse(raw)?;
    let operation = if input.remove {
        "ai.connection.delete"
    } else {
        "ai.connection.disable"
    };
    let canonical = input_json(&input)?;
    if let Some(prior) = ports.replay(key, operation, id, &canonical).await? {
        return Ok(prior);
    }
    connection(ports, id).await?;
    let settings = own_selection(ports).await?;
    let used = settings.as_ref().is_some_and(|selection| {
        selection.mode == SelectionMode::Custom
            && (selection.text_connection_id.as_deref() == Some(id)
                || (selection.image_mode == ImageMode::Custom
                    && selection.image_connection_id.as_deref() == Some(id)))
    });
    if used && !input.disable_uses {
        return Err(rule(
            FailureKind::Conflict,
            "AI_CONNECTION_IN_USE",
            "Choose a replacement first, or explicitly disable AI using this connection.",
        )
        .into());
    }
    let version = input.expected_version + 1;
    let result = json!({"id": id, "version": version});
    ports
        .commit(
            &AiProviderMutation {
                common: AiProviderMutationCommon {
                    key: key.to_owned(),
                    operation,
                    record_id: id.to_owned(),
                    version,
                    input: canonical,
                    now: ports.now(),
                },
                action: AiProviderMutationAction::Disable {
                    connection_id: id.to_owned(),
                    expected_version: input.expected_version,
                    disable_uses: used && input.disable_uses,
                    remove: input.remove,
                },
            },
            &result,
        )
        .await?;
    Ok(result)
}

pub async fn discover_ai_models<P: AiProviderPorts>(
    ports: &mut P,
    raw: &Value,
) -> Result<Value, P::Error> {
    ports.authorize(false).await?;
    discover_models(ports, raw).await
}

/// GET `/{id}/models`: the stored draft revision is the discovery source.
pub async fn discover_saved_ai_models<P: AiProviderPorts>(
    ports: &mut P,
    id: &str,
) -> Result<Value, P::Error> {
    ports.authorize(false).await?;
    let row = connection(ports, id).await?;
    let current = revision(ports, &row, false).await?;
    let raw = json!({
        "baseUrl": current.base_url,
        "providerPreset": current.provider_preset.as_str(),
        "authMode": current.auth_mode.as_str(),
        "connectionId": id,
        "removeKey": false,
    });
    discover_models(ports, &raw).await
}

async fn discover_models<P: AiProviderPorts>(
    ports: &mut P,
    raw: &Value,
) -> Result<Value, P::Error> {
    let input = AiDiscoveryInput::parse(raw)?;
    let mut api_key = input.api_key.clone();
    match (
        &input.connection_id,
        input.auth_mode,
        input.remove_key,
        api_key.as_deref(),
    ) {
        (Some(id), AuthMode::Bearer, false, None) => {
            let row = connection(ports, id).await?;
            let current = revision(ports, &row, false).await?;
            if current.base_url != input.base_url {
                return Err(rule(
                    FailureKind::InvalidInput,
                    "AI_KEY_REQUIRED",
                    "Enter a new API key when changing the provider URL.",
                )
                .into());
            }
            api_key = ports
                .open_key(id)
                .await
                .map_err(|_| credential_unavailable().into())?;
        }
        (None, AuthMode::Bearer, false, None) => {
            return Err(rule(
                FailureKind::InvalidInput,
                "AI_KEY_REQUIRED",
                "Enter an API key to fetch models.",
            )
            .into());
        }
        _ => {}
    }
    if input.auth_mode == AuthMode::Bearer && api_key.is_none() {
        return Err(rule(
            FailureKind::InvalidInput,
            "AI_KEY_REQUIRED",
            "Enter an API key to fetch models.",
        )
        .into());
    }
    let all = ports
        .request_models(&input.base_url, api_key.as_deref())
        .await
        .map_err(|_| transport_unavailable().into())?;
    let mut total_models = all
        .iter()
        .map(|model| model.trim().to_owned())
        .filter(|model| !model.is_empty())
        .collect::<Vec<_>>();
    total_models.sort();
    total_models.dedup();
    let models = crate::providers::application_providers::supported_model_ids(&input.base_url, all);
    let fetched_at =
        time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(ports.now()) * 1_000_000)
            .ok()
            .and_then(|value| {
                value
                    .format(&time::format_description::well_known::Rfc3339)
                    .ok()
            })
            .unwrap_or_default();
    Ok(json!({
        "models": models,
        "totalModels": total_models.len(),
        "fetchedAt": fetched_at,
        "message": Value::Null,
    }))
}

pub async fn select_ai_providers<P: AiProviderPorts>(
    ports: &mut P,
    raw: &Value,
    key: &str,
) -> Result<Value, P::Error> {
    ports.authorize(false).await?;
    let mut input = AiSelectionInput::parse(raw)?;
    if input.mode != SelectionMode::Custom {
        input.text_connection_id = None;
    }
    if input.image_mode != ImageMode::Custom {
        input.image_connection_id = None;
    }
    let operation = "ai.settings.save";
    let company = ports.actor().company_id().to_owned();
    let current_name = own_selection(ports)
        .await?
        .map(|selection| selection.home_ai_name)
        .unwrap_or_else(|| DEFAULT_AI_NAME.to_owned());
    let home_ai_name = input
        .home_ai_name
        .clone()
        .unwrap_or_else(|| current_name.clone());
    if home_ai_name != current_name {
        ports.actor().require_owner()?;
    }
    let canonical = input_json(&input)?;
    if let Some(prior) = ports.replay(key, operation, &company, &canonical).await? {
        return Ok(prior);
    }
    if input.mode == SelectionMode::Custom {
        let id = input.text_connection_id.as_deref().ok_or_else(|| {
            rule(
                FailureKind::InvalidInput,
                "AI_CONNECTION_REQUIRED",
                "Choose an active connection.",
            )
        })?;
        let row = connection(ports, id).await?;
        let active = revision(ports, &row, true).await?;
        if row.disabled || !active.text_verified {
            return Err(rule(
                FailureKind::InvalidInput,
                "AI_CAPABILITY_REQUIRED",
                "Choose an active connection with the required tested capability.",
            )
            .into());
        }
    }
    if input.image_mode == ImageMode::Custom {
        let id = input.image_connection_id.as_deref().ok_or_else(|| {
            rule(
                FailureKind::InvalidInput,
                "AI_CONNECTION_REQUIRED",
                "Choose an active connection.",
            )
        })?;
        let row = connection(ports, id).await?;
        let active = revision(ports, &row, true).await?;
        if row.disabled || !active.text_verified || !active.image_verified {
            return Err(rule(
                FailureKind::InvalidInput,
                "AI_CAPABILITY_REQUIRED",
                "Choose an active connection with the required tested capability.",
            )
            .into());
        }
    }
    let version = input.expected_version + 1;
    let result = json!({"version": version});
    ports
        .commit(
            &AiProviderMutation {
                common: AiProviderMutationCommon {
                    key: key.to_owned(),
                    operation,
                    record_id: company,
                    version,
                    input: canonical,
                    now: ports.now(),
                },
                action: AiProviderMutationAction::Select {
                    input,
                    current_name,
                },
            },
            &result,
        )
        .await?;
    Ok(result)
}

/// The full retained Administration overview payload. The native read is the
/// route authority; deployment/key-storage facts come from the service runtime.
pub async fn ai_provider_overview<P: AiProviderPorts>(
    ports: &mut P,
    deployment_available: bool,
    key_storage_ready: bool,
    production: bool,
) -> Result<Value, P::Error> {
    ports.authorize(false).await?;
    let company = ports.actor().company_id().to_owned();
    let rows = ports.connections().await?;
    let mut connections = Vec::with_capacity(rows.len());
    for row in rows {
        if row.company_id != ports.actor().company_id() {
            continue;
        }
        let draft = revision(ports, &row, false).await?;
        let active = if row.active_revision.is_some() {
            Some(revision(ports, &row, true).await?)
        } else {
            None
        };
        let active = active.map(|value| {
            json!({
                "base_url": value.base_url,
                "text_protocol": value.text_protocol.as_str(),
                "image_protocol": value.image_protocol.as_str(),
                "text_model": value.text_model,
                "image_model": value.image_model,
            })
        });
        connections.push(json!({
            "id": row.id,
            "company_id": row.company_id,
            "name": row.name,
            "version": row.version,
            "draft_revision": row.draft_revision,
            "active_revision": row.active_revision,
            "disabled": i64::from(row.disabled),
            "deleted_at": Value::Null,
            "connection_id": draft.connection_id,
            "revision": draft.revision,
            "base_url": draft.base_url,
            "auth_mode": draft.auth_mode.as_str(),
            "provider_preset": draft.provider_preset.as_str(),
            "text_protocol": draft.text_protocol.as_str(),
            "image_protocol": draft.image_protocol.as_str(),
            "text_model": draft.text_model,
            "image_model": draft.image_model,
            "text_verified": i64::from(draft.text_verified),
            "image_verified": i64::from(draft.image_verified),
            "tested_at": draft.tested_at,
            "test_error": draft.test_error,
            "hasKey": draft.has_credential,
            "active": active,
        }));
    }
    let selection = match own_selection(ports).await? {
        Some(value) => json!({
            "company_id": value.company_id,
            "version": value.version,
            "mode": value.mode.as_str(),
            "text_connection_id": value.text_connection_id,
            "image_connection_id": value.image_connection_id,
            "image_mode": value.image_mode.as_str(),
            "home_ai_name": value.home_ai_name,
        }),
        None => json!({
            "company_id": company,
            "version": 0,
            "mode": if production { "disabled" } else { "deployment" },
            "text_connection_id": Value::Null,
            "image_connection_id": Value::Null,
            "image_mode": "default",
            "home_ai_name": DEFAULT_AI_NAME,
        }),
    };
    let usage = ports
        .usage(ports.now() - 30 * 86_400_000)
        .await?
        .into_iter()
        .map(|row| {
            json!({
                "connection_id": row.connection_id,
                "model": row.model,
                "requests": row.requests,
                "input_tokens": row.input_tokens,
                "output_tokens": row.output_tokens,
                "failures": row.failures,
            })
        })
        .collect::<Vec<_>>();
    Ok(json!({
        "connections": connections,
        "selection": selection,
        "deploymentAvailable": deployment_available,
        "keyStorageReady": key_storage_ready,
        "usage": usage,
    }))
}

/// Whether a revision can serve text/image without reading the credential.
pub fn capability_available(revision: &AiRevision, kind: GenerateKind) -> bool {
    revision.text_verified
        && (kind == GenerateKind::Text || revision.image_model.is_some() && revision.image_verified)
}

/// The explicit failure used by adapters that have no A1 credential service.
pub fn fail_closed_credentials() -> BusinessError {
    credential_unavailable()
}

/// The explicit failure used by adapters that have no A1 provider transport.
pub fn fail_closed_transport() -> BusinessError {
    transport_unavailable()
}

/// Protocol facts carried to transport adapters without credential material.
pub fn protocol_for(revision: &AiRevision, kind: GenerateKind) -> AiProtocol {
    match kind {
        GenerateKind::Text => revision.text_protocol,
        GenerateKind::Image => revision.image_protocol,
    }
}

/// Validate one discovery model list using the bounded protocol decision.
pub fn supported_model_ids(base_url: &str, ids: Vec<String>) -> Vec<String> {
    let mut models = ids
        .into_iter()
        .map(|model| model.trim().to_owned())
        .filter(|model| {
            crate::providers::domain_providers::supported_model_protocol(base_url, model).is_some()
        })
        .collect::<Vec<_>>();
    models.sort();
    models.dedup();
    models
}

/// Keep the public URL validator in the application surface for callers.
pub fn normalized_base_url(value: &str) -> Result<String, BusinessError> {
    ai_base_url(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::domain_providers::ProviderPreset;
    use erpx_platform_shared_server::public::{AssignmentId, CompanyId, UserId};
    use erpx_workflow_server::public::commands::{CommandField, WorkAuthority};
    use serde_json::json;

    fn actor() -> AiActor {
        AiActor::new(
            "h001",
            CommandActor {
                user_id: UserId::new("owner").unwrap(),
                assignment_id: AssignmentId::new("assign-1").unwrap(),
                role: "holding_owner".into(),
                company_id: CompanyId::new("company").unwrap(),
                branch_id: CommandField::Omitted,
                department_id: CommandField::Omitted,
                authority: CommandField::Value(WorkAuthority {
                    session_id: "session".into(),
                    revision: 1,
                    assignment_version: 1,
                }),
                iam: CommandField::Value(
                    CommandJson::parse(
                        r#"{"roleRevision":1,"identityVersion":1,"permissions":[],"grantablePermissions":[],"principalId":"principal","personId":null,"personUserIds":[],"freshUntil":null}"#,
                    )
                    .unwrap(),
                ),
                assignment_scope_kind: "holding".into(),
                assignment_scope_node_id: None,
            },
            vec!["holding_owner".into(), "it_admin".into()],
        )
    }

    fn conn(company_id: &str) -> AiConnection {
        AiConnection {
            id: "ai-1".into(),
            company_id: company_id.into(),
            name: "Provider".into(),
            version: 2,
            draft_revision: 3,
            active_revision: Some(2),
            disabled: false,
        }
    }

    fn rev() -> AiRevision {
        AiRevision {
            connection_id: "ai-1".into(),
            revision: 2,
            base_url: "https://api.provider.com/v1".into(),
            auth_mode: AuthMode::Bearer,
            provider_preset: ProviderPreset::Custom,
            text_protocol: AiProtocol::ChatCompletions,
            image_protocol: AiProtocol::ChatCompletions,
            text_model: "model-1".into(),
            image_model: Some("image-1".into()),
            text_verified: true,
            image_verified: true,
            tested_at: None,
            test_error: None,
            has_credential: true,
        }
    }

    struct Fake {
        actor: AiActor,
        connection: Option<AiConnection>,
        revision: Option<AiRevision>,
        image_connection: Option<AiConnection>,
        image_revision: Option<AiRevision>,
        stamp: Option<i64>,
        commits: Vec<String>,
        recorded: Vec<String>,
        saved_keys: Vec<Option<String>>,
        selections: Vec<AiSelectionInput>,
        selection: Option<AiSelection>,
        prior: Option<Value>,
        leak_seal_error: bool,
        leak_request_error: bool,
        leak_open_error: bool,
        leak_generate_error: bool,
    }

    impl Fake {
        fn new(connection: Option<AiConnection>) -> Self {
            Self {
                actor: actor(),
                connection,
                revision: Some(rev()),
                image_connection: None,
                image_revision: None,
                stamp: None,
                commits: Vec::new(),
                recorded: Vec::new(),
                saved_keys: Vec::new(),
                selections: Vec::new(),
                selection: None,
                prior: None,
                leak_seal_error: false,
                leak_request_error: false,
                leak_open_error: false,
                leak_generate_error: false,
            }
        }
    }

    impl AiProviderPorts for Fake {
        type Error = BusinessError;

        fn actor(&self) -> &AiActor {
            &self.actor
        }

        fn now(&self) -> i64 {
            1_000
        }

        async fn authorize(&mut self, owner_only: bool) -> Result<(), Self::Error> {
            if owner_only {
                self.actor.require_owner()
            } else {
                self.actor.require_admin()
            }
        }

        async fn replay(
            &mut self,
            _key: &str,
            _operation: &str,
            _record_id: &str,
            _input: &CommandJson,
        ) -> Result<Option<Value>, Self::Error> {
            Ok(self.prior.clone())
        }

        async fn commit(
            &mut self,
            mutation: &AiProviderMutation,
            _result: &Value,
        ) -> Result<(), Self::Error> {
            self.recorded.push(mutation.common.input.as_str().to_owned());
            if let AiProviderMutationAction::Save { input, .. } = &mutation.action {
                self.saved_keys.push(input.api_key.clone());
            }
            if let AiProviderMutationAction::Select { input, .. } = &mutation.action {
                self.selections.push(input.clone());
            }
            self.commits.push(mutation.common.operation.to_owned());
            Ok(())
        }

        async fn connections(&mut self) -> Result<Vec<AiConnection>, Self::Error> {
            Ok(self.connection.clone().into_iter().collect())
        }

        async fn connection(&mut self, id: &str) -> Result<Option<AiConnection>, Self::Error> {
            if let Some(value) = &self.image_connection
                && value.id.as_str() == id
            {
                return Ok(Some(value.clone()));
            }
            Ok(self.connection.clone())
        }

        async fn revision(
            &mut self,
            connection: &AiConnection,
            active: bool,
        ) -> Result<Option<AiRevision>, Self::Error> {
            let base = if self
                .image_connection
                .as_ref()
                .is_some_and(|value| value.id == connection.id)
            {
                self.image_revision.clone()
            } else {
                self.revision.clone()
            };
            let Some(mut value) = base else {
                return Ok(None);
            };
            value.revision = self.stamp.unwrap_or_else(|| {
                if active {
                    connection.active_revision.unwrap_or(value.revision)
                } else {
                    connection.draft_revision
                }
            });
            Ok(Some(value))
        }

        async fn selection(&mut self) -> Result<Option<AiSelection>, Self::Error> {
            Ok(self.selection.clone())
        }

        async fn usage(&mut self, _since: i64) -> Result<Vec<AiUsage>, Self::Error> {
            Ok(Vec::new())
        }

        async fn seal_key(
            &mut self,
            _connection_id: &str,
            key: &str,
        ) -> Result<String, Self::Error> {
            if self.leak_seal_error {
                let message: &'static str =
                    Box::leak(format!("seal failed for {key}").into_boxed_str());
                return Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "AI_TEST_LEAK",
                    message,
                ));
            }
            Ok("sealed".into())
        }

        async fn open_key(
            &mut self,
            _connection_id: &str,
        ) -> Result<Option<String>, Self::Error> {
            if self.leak_open_error {
                let secret = "byok-open-secret";
                let message: &'static str =
                    Box::leak(format!("open failed for {secret}").into_boxed_str());
                return Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "AI_TEST_LEAK",
                    message,
                ));
            }
            Ok(None)
        }

        async fn generate(
            &mut self,
            _connection: &AiConnection,
            _revision: &AiRevision,
            _kind: GenerateKind,
        ) -> Result<AiGeneration, Self::Error> {
            if self.leak_generate_error {
                let secret = "byok-generate-secret";
                let message: &'static str =
                    Box::leak(format!("generate failed for {secret}").into_boxed_str());
                return Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "AI_TEST_LEAK",
                    message,
                ));
            }
            Err(transport_unavailable())
        }

        async fn request_models(
            &mut self,
            _base_url: &str,
            api_key: Option<&str>,
        ) -> Result<Vec<String>, Self::Error> {
            if self.leak_request_error {
                let secret = api_key.unwrap_or_default();
                let message: &'static str =
                    Box::leak(format!("request failed for {secret}").into_boxed_str());
                return Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "AI_TEST_LEAK",
                    message,
                ));
            }
            Ok(Vec::new())
        }
    }

    #[tokio::test]
    async fn select_rejects_cross_company_connection() {
        let mut ports = Fake::new(Some(conn("other-company")));
        let error = select_ai_providers(
            &mut ports,
            &json!({
                "expectedVersion": 0,
                "mode": "custom",
                "textConnectionId": "ai-1",
            }),
            "select-key-1",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "AI_CONNECTION_NOT_FOUND");
        assert!(ports.commits.is_empty());
    }

    #[tokio::test]
    async fn select_rejects_cross_company_image_connection() {
        let mut ports = Fake::new(Some(conn("other-company")));
        let error = select_ai_providers(
            &mut ports,
            &json!({
                "expectedVersion": 0,
                "mode": "deployment",
                "imageMode": "custom",
                "imageConnectionId": "ai-1",
            }),
            "select-key-2",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "AI_CONNECTION_NOT_FOUND");
        assert!(ports.commits.is_empty());
    }

    #[tokio::test]
    async fn discovery_failure_redacts_byok_secret() {
        let secret = "byok-secret-123";
        let mut ports = Fake::new(None);
        ports.leak_request_error = true;
        let error = discover_ai_models(
            &mut ports,
            &json!({
                "baseUrl": "https://api.provider.com/v1",
                "apiKey": secret,
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "AI_PROVIDER_TRANSPORT_UNAVAILABLE");
        assert!(!format!("{error}").contains(secret));
        assert!(!format!("{error:?}").contains(secret));
    }

    #[tokio::test]
    async fn save_failure_redacts_byok_secret() {
        let secret = "byok-secret-456";
        let mut ports = Fake::new(None);
        ports.leak_seal_error = true;
        let error = save_ai_connection(
            &mut ports,
            None,
            &json!({
                "name": "Primary provider",
                "baseUrl": "https://api.provider.com/v1",
                "textModel": "model-1",
                "apiKey": secret,
            }),
            "save-key-1",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "AI_CREDENTIAL_STORAGE_UNAVAILABLE");
        assert!(!format!("{error}").contains(secret));
        assert!(!format!("{error:?}").contains(secret));
        assert!(ports.commits.is_empty());
    }

    #[tokio::test]
    async fn connection_id_mismatch_returns_not_found() {
        let mut stored = conn("company");
        stored.id = "ai-other".into();
        let mut ports = Fake::new(Some(stored));
        let error = discover_saved_ai_models(&mut ports, "ai-1").await.unwrap_err();
        assert_eq!(error.code, "AI_CONNECTION_NOT_FOUND");
        assert!(ports.commits.is_empty());
    }

    #[tokio::test]
    async fn draft_revision_mismatch_returns_unavailable() {
        let mut ports = Fake::new(Some(conn("company")));
        ports.stamp = Some(99);
        let error = discover_saved_ai_models(&mut ports, "ai-1").await.unwrap_err();
        assert_eq!(error.code, "AI_REVISION_UNAVAILABLE");
        assert!(ports.commits.is_empty());
    }

    #[tokio::test]
    async fn active_revision_mismatch_returns_unavailable() {
        let mut ports = Fake::new(Some(conn("company")));
        ports.stamp = Some(99);
        let error = select_ai_providers(
            &mut ports,
            &json!({
                "expectedVersion": 0,
                "mode": "custom",
                "textConnectionId": "ai-1",
            }),
            "select-key-mismatch",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "AI_REVISION_UNAVAILABLE");
        assert!(ports.commits.is_empty());
    }

    #[tokio::test]
    async fn matching_revisions_are_accepted() {
        let mut ports = Fake::new(Some(conn("company")));
        let result = select_ai_providers(
            &mut ports,
            &json!({
                "expectedVersion": 0,
                "mode": "custom",
                "textConnectionId": "ai-1",
            }),
            "select-key-match",
        )
        .await
        .unwrap();
        assert_eq!(result.get("version").and_then(Value::as_i64), Some(1));
        assert_eq!(ports.commits.len(), 1);
        assert_eq!(ports.commits[0], "ai.settings.save");
        let mut ports = Fake::new(Some(conn("company")));
        let result = save_ai_connection(
            &mut ports,
            Some("ai-1"),
            &json!({
                "name": "Primary provider",
                "baseUrl": "https://api.provider.com/v1",
                "textModel": "model-1",
            }),
            "save-key-match",
        )
        .await
        .unwrap();
        assert_eq!(result.get("version").and_then(Value::as_i64), Some(3));
        assert_eq!(ports.commits.len(), 1);
        assert_eq!(ports.commits[0], "ai.connection.save");
    }

    #[tokio::test]
    async fn open_key_failure_redacts_secret() {
        let mut ports = Fake::new(Some(conn("company")));
        ports.leak_open_error = true;
        let error = discover_saved_ai_models(&mut ports, "ai-1").await.unwrap_err();
        assert_eq!(error.code, "AI_CREDENTIAL_STORAGE_UNAVAILABLE");
        assert!(!format!("{error}").contains("byok-open-secret"));
        assert!(!format!("{error:?}").contains("byok-open-secret"));
        assert!(ports.commits.is_empty());
    }

    #[tokio::test]
    async fn generate_failure_redacts_secret() {
        let mut ports = Fake::new(Some(conn("company")));
        ports.leak_generate_error = true;
        let error = test_ai_connection(
            &mut ports,
            "ai-1",
            &json!({"expectedVersion": 2}),
            "test-key-1",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "AI_PROVIDER_TRANSPORT_UNAVAILABLE");
        assert!(!format!("{error}").contains("byok-generate-secret"));
        assert!(!format!("{error:?}").contains("byok-generate-secret"));
        assert!(ports.commits.is_empty());
    }

    #[tokio::test]
    async fn select_custom_requires_active_capability() {
        let mut ports = Fake::new(Some(conn("company")));
        let template = ports.revision.as_mut().unwrap();
        template.revision = 3;
        template.text_verified = false;
        let error = select_ai_providers(
            &mut ports,
            &json!({
                "expectedVersion": 0,
                "mode": "custom",
                "textConnectionId": "ai-1",
            }),
            "select-key-capability",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "AI_CAPABILITY_REQUIRED");
        assert!(ports.commits.is_empty());
        ports.revision.as_mut().unwrap().text_verified = true;
        let result = select_ai_providers(
            &mut ports,
            &json!({
                "expectedVersion": 0,
                "mode": "custom",
                "textConnectionId": "ai-1",
            }),
            "select-key-capable",
        )
        .await
        .unwrap();
        assert_eq!(result.get("version").and_then(Value::as_i64), Some(1));
        assert_eq!(ports.commits, vec!["ai.settings.save".to_owned()]);
    }

    #[tokio::test]
    async fn select_custom_image_uses_distinct_image_connection() {
        let mut ports = Fake::new(Some(conn("company")));
        ports.revision.as_mut().unwrap().image_verified = false;
        let mut image = conn("company");
        image.id = "ai-2".into();
        ports.image_connection = Some(image);
        let mut image_revision = rev();
        image_revision.connection_id = "ai-2".into();
        image_revision.text_verified = false;
        image_revision.image_verified = true;
        ports.image_revision = Some(image_revision);
        let error = select_ai_providers(
            &mut ports,
            &json!({
                "expectedVersion": 0,
                "mode": "custom",
                "textConnectionId": "ai-1",
                "imageMode": "custom",
                "imageConnectionId": "ai-2",
            }),
            "select-key-distinct-image-untested",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "AI_CAPABILITY_REQUIRED");
        assert!(ports.commits.is_empty());
        ports.image_revision.as_mut().unwrap().text_verified = true;
        let result = select_ai_providers(
            &mut ports,
            &json!({
                "expectedVersion": 0,
                "mode": "custom",
                "textConnectionId": "ai-1",
                "imageMode": "custom",
                "imageConnectionId": "ai-2",
            }),
            "select-key-distinct-image",
        )
        .await
        .unwrap();
        assert_eq!(result.get("version").and_then(Value::as_i64), Some(1));
        assert_eq!(ports.commits, vec!["ai.settings.save".to_owned()]);
        assert_eq!(ports.selections[0].text_connection_id.as_deref(), Some("ai-1"));
        assert_eq!(ports.selections[0].image_connection_id.as_deref(), Some("ai-2"));
    }

    #[tokio::test]
    async fn select_default_image_allows_text_only_connection() {
        let mut ports = Fake::new(Some(conn("company")));
        ports.revision.as_mut().unwrap().image_verified = false;
        let result = select_ai_providers(
            &mut ports,
            &json!({
                "expectedVersion": 0,
                "mode": "custom",
                "textConnectionId": "ai-1",
                "imageMode": "default",
            }),
            "select-key-default-image",
        )
        .await
        .unwrap();
        assert_eq!(result.get("version").and_then(Value::as_i64), Some(1));
        let result = select_ai_providers(
            &mut ports,
            &json!({
                "expectedVersion": 0,
                "mode": "custom",
                "textConnectionId": "ai-1",
                "imageMode": "disabled",
            }),
            "select-key-disabled-image",
        )
        .await
        .unwrap();
        assert_eq!(result.get("version").and_then(Value::as_i64), Some(1));
        assert_eq!(
            ports.commits,
            vec![
                "ai.settings.save".to_owned(),
                "ai.settings.save".to_owned()
            ]
        );
    }

    #[tokio::test]
    async fn overview_returns_draft_and_active() {
        let mut ports = Fake::new(Some(conn("company")));
        ports.revision.as_mut().unwrap().revision = 3;
        let overview = ai_provider_overview(&mut ports, true, true, false)
            .await
            .unwrap();
        assert_eq!(overview["deploymentAvailable"], true);
        assert_eq!(overview["keyStorageReady"], true);
        assert_eq!(overview["connections"][0]["draft_revision"], 3);
        assert_eq!(overview["connections"][0]["active_revision"], 2);
        assert_eq!(overview["connections"][0]["revision"], 3);
        assert_eq!(overview["connections"][0]["hasKey"], true);
        assert_eq!(
            overview["connections"][0]["active"]["text_model"],
            "model-1"
        );
    }

    #[tokio::test]
    async fn save_rotation_keeps_key_out_of_recorded_input() {
        let mut ports = Fake::new(None);
        for (secret, key) in [
            ("byok-rotated-old-1", "rotate-key-1"),
            ("byok-rotated-new-2", "rotate-key-2"),
        ] {
            save_ai_connection(
                &mut ports,
                None,
                &json!({
                    "name": "Primary provider",
                    "baseUrl": "https://api.provider.com/v1",
                    "textModel": "model-1",
                    "apiKey": secret,
                }),
                key,
            )
            .await
            .unwrap();
        }
        assert_eq!(ports.commits.len(), 2);
        assert_eq!(ports.saved_keys, vec![None, None]);
        assert!(!ports.recorded[0].contains("byok-rotated-old-1"));
        assert!(!ports.recorded[1].contains("byok-rotated-new-2"));
        assert_ne!(ports.recorded[0], ports.recorded[1]);
    }

    #[tokio::test]
    async fn select_replay_rejects_rename_after_owner_loss() {
        let mut ports = Fake::new(Some(conn("company")));
        ports.prior = Some(json!({"version": 9}));
        ports.actor.roles = vec!["it_admin".to_owned()];
        let error = select_ai_providers(
            &mut ports,
            &json!({
                "expectedVersion": 0,
                "mode": "deployment",
                "homeAiName": "Nova",
            }),
            "select-key-owner-loss",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "AI_OWNER_REQUIRED");
        assert!(ports.commits.is_empty());
    }

    #[tokio::test]
    async fn select_clears_non_effective_connection_ids() {
        let mut ports = Fake::new(Some(conn("other-company")));
        select_ai_providers(
            &mut ports,
            &json!({
                "expectedVersion": 0,
                "mode": "deployment",
                "textConnectionId": "ai-1",
                "imageMode": "default",
                "imageConnectionId": "ai-1",
            }),
            "select-key-clear-deployment",
        )
        .await
        .unwrap();
        assert_eq!(ports.selections.len(), 1);
        assert_eq!(ports.selections[0].text_connection_id, None);
        assert_eq!(ports.selections[0].image_connection_id, None);
        let mut ports = Fake::new(Some(conn("company")));
        select_ai_providers(
            &mut ports,
            &json!({
                "expectedVersion": 0,
                "mode": "custom",
                "textConnectionId": "ai-1",
                "imageMode": "default",
                "imageConnectionId": "ai-1",
            }),
            "select-key-clear-image",
        )
        .await
        .unwrap();
        assert_eq!(ports.selections.len(), 1);
        assert_eq!(ports.selections[0].text_connection_id.as_deref(), Some("ai-1"));
        assert_eq!(ports.selections[0].image_connection_id, None);
    }

    #[tokio::test]
    async fn disable_rejects_only_custom_image_use() {
        let mut ports = Fake::new(Some(conn("company")));
        ports.selection = Some(AiSelection {
            company_id: "company".into(),
            version: 1,
            mode: SelectionMode::Deployment,
            text_connection_id: None,
            image_connection_id: Some("ai-1".into()),
            image_mode: ImageMode::Custom,
            home_ai_name: DEFAULT_AI_NAME.to_owned(),
        });
        let result = disable_ai_connection(
            &mut ports,
            "ai-1",
            &json!({"expectedVersion": 2}),
            "disable-key-inert-image",
        )
        .await
        .unwrap();
        assert_eq!(result.get("version").and_then(Value::as_i64), Some(3));
        assert_eq!(ports.commits, vec!["ai.connection.disable".to_owned()]);
        ports.selection.as_mut().unwrap().mode = SelectionMode::Custom;
        let error = disable_ai_connection(
            &mut ports,
            "ai-1",
            &json!({"expectedVersion": 2}),
            "disable-key-image-use",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "AI_CONNECTION_IN_USE");
        assert_eq!(ports.commits.len(), 1);
    }
}
