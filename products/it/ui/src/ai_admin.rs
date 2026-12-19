use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use dioxus::prelude::*;
use erpx_client::wire::{command_key, escape, valid_command_key};
use erpx_client::{Context, Transport, TransportResponse, new_intent_nonce};
use serde_json::Value;

use crate::approvals::{CSS, ctx_headers, data_of, error_line_with, field_row, map_status};
use crate::port::{ItError, agent_id_ok, format_millis};

const SIGN_IN_TEXT: &str = "Sign-in required \u{2014} your session has expired, or this area is not open to your access. Sign in again, then try again.";

pub const AI_PRESETS: [&str; 4] = ["opencode-zen", "opencode-go", "custom", "local"];
pub const AI_AUTH_MODES: [&str; 2] = ["bearer", "none"];
pub const AI_SELECTION_MODES: [&str; 3] = ["deployment", "custom", "disabled"];
pub const AI_IMAGE_MODES: [&str; 3] = ["default", "custom", "disabled"];

pub fn preset_base_url(preset: &str) -> Option<&'static str> {
    match preset {
        "opencode-zen" => Some("https://opencode.ai/zen/v1"),
        "opencode-go" => Some("https://opencode.ai/zen/go/v1"),
        _ => None,
    }
}

pub fn preset_label(preset: &str) -> &'static str {
    match preset {
        "opencode-zen" => "OpenCode Zen",
        "opencode-go" => "OpenCode Go",
        "local" => "Local model",
        _ => "Custom API",
    }
}

pub fn preset_default_name(preset: &str) -> &'static str {
    match preset {
        "opencode-zen" => "OpenCode Zen",
        "opencode-go" => "OpenCode Go",
        "local" => "Local model",
        _ => "",
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AiActiveRevision {
    pub base_url: String,
    pub text_model: String,
    pub image_model: Option<String>,
    pub text_protocol: String,
    pub image_protocol: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiConnectionView {
    pub id: String,
    pub name: String,
    pub version: i64,
    pub draft_revision: i64,
    pub active_revision: Option<i64>,
    pub disabled: bool,
    pub base_url: String,
    pub auth_mode: String,
    pub provider_preset: String,
    pub text_protocol: String,
    pub image_protocol: String,
    pub text_model: String,
    pub image_model: Option<String>,
    pub text_verified: bool,
    pub image_verified: bool,
    pub tested_at: Option<i64>,
    pub test_error: Option<String>,
    pub has_key: bool,
    pub active: Option<AiActiveRevision>,
}

impl AiConnectionView {
    pub fn status_label(&self, selection: &AiSelectionView) -> &'static str {
        if self.disabled {
            "Disabled"
        } else if self.active_revision.is_some() {
            if selection.mode == "custom"
                && selection.text_connection_id.as_deref() == Some(self.id.as_str())
            {
                "Company default"
            } else {
                "Available"
            }
        } else {
            "Draft"
        }
    }

    pub fn is_active_choice(&self) -> bool {
        self.active_revision.is_some() && !self.disabled
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiSelectionView {
    pub version: i64,
    pub mode: String,
    pub text_connection_id: Option<String>,
    pub image_connection_id: Option<String>,
    pub image_mode: String,
    pub home_ai_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiUsageRow {
    pub connection_id: Option<String>,
    pub model: String,
    pub requests: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub failures: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiOverview {
    pub connections: Vec<AiConnectionView>,
    pub selection: AiSelectionView,
    pub deployment_available: bool,
    pub key_storage_ready: bool,
    pub usage: Vec<AiUsageRow>,
}

impl AiOverview {
    pub fn active_choices(&self) -> Vec<&AiConnectionView> {
        self.connections
            .iter()
            .filter(|row| row.is_active_choice())
            .collect()
    }

    pub fn connection_name<'a>(&'a self, id: Option<&str>) -> &'a str {
        match id {
            Some(want) => self
                .connections
                .iter()
                .find(|row| row.id == want)
                .map(|row| row.name.as_str())
                .unwrap_or("Deployment default"),
            None => "Deployment default",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiDiscovery {
    pub models: Vec<String>,
    pub total_models: i64,
    pub fetched_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiConnectionInput {
    pub expected_version: i64,
    pub name: String,
    pub base_url: String,
    pub auth_mode: String,
    pub api_key: Option<String>,
    pub remove_key: bool,
    pub provider_preset: String,
    pub text_model: String,
    pub image_model: String,
}

impl AiConnectionInput {
    pub fn value(&self) -> Value {
        let mut body = serde_json::json!({
            "expectedVersion": self.expected_version,
            "name": self.name,
            "baseUrl": self.base_url,
            "authMode": self.auth_mode,
            "removeKey": self.remove_key,
            "providerPreset": self.provider_preset,
            "textModel": self.text_model,
            "imageModel": self.image_model,
        });
        if let Some(key) = &self.api_key {
            body["apiKey"] = Value::String(key.clone());
        }
        body
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiDiscoveryInput {
    pub base_url: String,
    pub provider_preset: String,
    pub auth_mode: String,
    pub api_key: Option<String>,
    pub connection_id: Option<String>,
    pub remove_key: bool,
}

impl AiDiscoveryInput {
    pub fn value(&self) -> Value {
        let mut body = serde_json::json!({
            "baseUrl": self.base_url,
            "providerPreset": self.provider_preset,
            "authMode": self.auth_mode,
            "removeKey": self.remove_key,
        });
        if let Some(key) = &self.api_key {
            body["apiKey"] = Value::String(key.clone());
        }
        if let Some(id) = &self.connection_id {
            body["connectionId"] = Value::String(id.clone());
        }
        body
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiSelectionInput {
    pub expected_version: i64,
    pub mode: String,
    pub text_connection_id: Option<String>,
    pub image_mode: String,
    pub image_connection_id: Option<String>,
    pub home_ai_name: Option<String>,
}

impl AiSelectionInput {
    pub fn value(&self) -> Value {
        serde_json::json!({
            "expectedVersion": self.expected_version,
            "mode": self.mode,
            "textConnectionId": self.text_connection_id,
            "imageMode": self.image_mode,
            "imageConnectionId": self.image_connection_id,
            "homeAiName": self.home_ai_name,
        })
    }
}

fn units_ok(value: &str, min: usize, max: usize) -> bool {
    let value = value.trim();
    (min..=max).contains(&value.encode_utf16().count()) && !value.chars().any(char::is_control)
}

fn clean_key(value: &str) -> Option<Option<String>> {
    let value = value.trim();
    if value.is_empty() {
        return Some(None);
    }
    if value.len() > 8000 || value.chars().any(char::is_control) {
        return None;
    }
    Some(Some(value.to_owned()))
}

pub fn connection_input(
    expected_version: i64,
    name: &str,
    base_url: &str,
    auth_mode: &str,
    api_key: &str,
    remove_key: bool,
    provider_preset: &str,
    text_model: &str,
    image_model: &str,
) -> Option<AiConnectionInput> {
    if expected_version < 0 || !units_ok(name, 2, 100) {
        return None;
    }
    if !AI_PRESETS.contains(&provider_preset) || !AI_AUTH_MODES.contains(&auth_mode) {
        return None;
    }
    let base_url = base_url.trim().trim_end_matches('/');
    if base_url.is_empty() || base_url.len() > 500 || base_url.chars().any(char::is_control) {
        return None;
    }
    if let Some(expected) = preset_base_url(provider_preset) {
        if base_url != expected {
            return None;
        }
    }
    if !units_ok(text_model, 1, 200) {
        return None;
    }
    let image_model = image_model.trim();
    if !image_model.is_empty() && !units_ok(image_model, 1, 200) {
        return None;
    }
    Some(AiConnectionInput {
        expected_version,
        name: name.trim().to_owned(),
        base_url: base_url.to_owned(),
        auth_mode: auth_mode.to_owned(),
        api_key: clean_key(api_key)?,
        remove_key,
        provider_preset: provider_preset.to_owned(),
        text_model: text_model.trim().to_owned(),
        image_model: image_model.to_owned(),
    })
}

pub fn discovery_input(
    base_url: &str,
    provider_preset: &str,
    auth_mode: &str,
    api_key: &str,
    connection_id: Option<&str>,
    remove_key: bool,
) -> Option<AiDiscoveryInput> {
    if !AI_PRESETS.contains(&provider_preset) || !AI_AUTH_MODES.contains(&auth_mode) {
        return None;
    }
    let base_url = base_url.trim().trim_end_matches('/');
    if base_url.is_empty() || base_url.len() > 500 || base_url.chars().any(char::is_control) {
        return None;
    }
    if let Some(expected) = preset_base_url(provider_preset) {
        if base_url != expected {
            return None;
        }
    }
    if let Some(id) = connection_id {
        if !agent_id_ok(id) {
            return None;
        }
    }
    Some(AiDiscoveryInput {
        base_url: base_url.to_owned(),
        provider_preset: provider_preset.to_owned(),
        auth_mode: auth_mode.to_owned(),
        api_key: clean_key(api_key)?,
        connection_id: connection_id.map(str::to_owned),
        remove_key,
    })
}

pub fn selection_input(
    overview: &AiOverview,
    mode: &str,
    text_connection_id: Option<&str>,
    image_mode: &str,
    image_connection_id: Option<&str>,
    home_ai_name: &str,
) -> Option<AiSelectionInput> {
    if !AI_SELECTION_MODES.contains(&mode) || !AI_IMAGE_MODES.contains(&image_mode) {
        return None;
    }
    let home = home_ai_name.trim();
    if !(1..=40).contains(&home.encode_utf16().count())
        || home.contains('@')
        || home.chars().any(char::is_control)
    {
        return None;
    }
    let active = overview.active_choices();
    let text_ok = |id: &str| active.iter().any(|row| row.id == id && row.text_verified);
    let image_ok = |id: &str| active.iter().any(|row| row.id == id && row.image_verified);
    let text_id = match mode {
        "custom" => {
            let id = text_connection_id.filter(|value| !value.is_empty())?;
            if !text_ok(id) {
                return None;
            }
            Some(id.to_owned())
        }
        _ => text_connection_id
            .filter(|value| !value.is_empty())
            .map(str::to_owned),
    };
    let image_id = match image_mode {
        "custom" => {
            let id = image_connection_id.filter(|value| !value.is_empty())?;
            if !image_ok(id) {
                return None;
            }
            Some(id.to_owned())
        }
        _ => image_connection_id
            .filter(|value| !value.is_empty())
            .map(str::to_owned),
    };
    Some(AiSelectionInput {
        expected_version: overview.selection.version,
        mode: mode.to_owned(),
        text_connection_id: text_id,
        image_mode: image_mode.to_owned(),
        image_connection_id: image_id,
        home_ai_name: if home == overview.selection.home_ai_name {
            None
        } else {
            Some(home.to_owned())
        },
    })
}

pub fn new_ai_admin_key() -> Option<String> {
    let nonce = new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let key = format!("ai-admin-{nonce}");
    valid_command_key(&key).then_some(key)
}

pub fn ai_admin_stable_key(namespace: &str, parts: &[&str]) -> String {
    command_key(namespace, parts)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiSaveReceipt {
    pub id: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiTestReceipt {
    pub id: String,
    pub version: i64,
    pub text_verified: bool,
    pub image_verified: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiVersionReceipt {
    pub id: String,
    pub version: i64,
}

pub type AiFut<'a, T> = Pin<Box<dyn Future<Output = Result<T, ItError>> + Send + 'a>>;

pub trait AiAdminPort: Send + Sync {
    fn load<'a>(&'a self) -> AiFut<'a, AiOverview>;
    fn discover<'a>(&'a self, input: &'a AiDiscoveryInput) -> AiFut<'a, AiDiscovery>;
    fn save<'a>(
        &'a self,
        id: Option<&'a str>,
        input: &'a AiConnectionInput,
        key: &'a str,
    ) -> AiFut<'a, AiSaveReceipt>;
    fn test<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> AiFut<'a, AiTestReceipt>;
    fn activate<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> AiFut<'a, AiVersionReceipt>;
    fn set_disabled<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        disable_uses: bool,
        remove: bool,
        key: &'a str,
    ) -> AiFut<'a, AiVersionReceipt>;
    fn select<'a>(&'a self, input: &'a AiSelectionInput, key: &'a str) -> AiFut<'a, i64>;
}

pub struct HttpAiAdminPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
}

impl<T: Transport> HttpAiAdminPort<T> {
    pub fn new(
        base_url: impl Into<String>,
        holding_slug: impl Into<String>,
        headers: Vec<(String, String)>,
        transport: T,
    ) -> Self {
        Self {
            base: base_url.into().trim_end_matches('/').to_owned(),
            slug: holding_slug.into(),
            headers,
            context: None,
            transport,
        }
    }

    pub fn with_context(mut self, context: Context) -> Self {
        self.context = Some(context);
        self
    }

    fn send_headers(&self) -> Vec<(String, String)> {
        ctx_headers(&self.headers, self.context.as_ref())
    }

    fn url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/ai-providers{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn ready(&self) -> Result<(), ItError> {
        if self.slug.is_empty() {
            return Err(ItError::Invalid("holding slug is required".into()));
        }
        Ok(())
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, ItError> {
        self.ready()?;
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers())
            .map_err(ItError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn post(
        &self,
        suffix: &str,
        body: &str,
        key: Option<&str>,
    ) -> Result<TransportResponse, ItError> {
        self.ready()?;
        let mut headers = self.send_headers();
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        if let Some(key) = key {
            headers.push(("idempotency-key".to_owned(), key.to_owned()));
        }
        let reply = self
            .transport
            .post(&self.url(suffix), &headers, body)
            .map_err(ItError::Uncertain)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }
}

fn text_of(row: &Value, keys: &[&str]) -> String {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_str))
        .map(str::to_owned)
        .unwrap_or_default()
}

fn opt_text_of(row: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_str))
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

fn num_of(row: &Value, keys: &[&str]) -> i64 {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_i64))
        .unwrap_or(0)
}

fn flag_of(row: &Value, keys: &[&str]) -> bool {
    keys.iter().any(|key| match row.get(*key) {
        Some(Value::Bool(value)) => *value,
        Some(Value::Number(value)) => value.as_i64().is_some_and(|n| n != 0),
        _ => false,
    })
}

fn rows_req<'a>(data: &'a Value, key: &str) -> Result<&'a Vec<Value>, ItError> {
    data.get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| ItError::Unavailable(format!("missing {key} rows")))
}

fn connection_of(row: &Value) -> Option<AiConnectionView> {
    let id = row.get("id")?.as_str()?.to_owned();
    if id.is_empty() {
        return None;
    }
    let active = row
        .get("active")
        .filter(|v| !v.is_null())
        .map(|v| AiActiveRevision {
            base_url: text_of(v, &["base_url", "baseUrl"]),
            text_model: text_of(v, &["text_model", "textModel"]),
            image_model: opt_text_of(v, &["image_model", "imageModel"]),
            text_protocol: text_of(v, &["text_protocol", "textProtocol"]),
            image_protocol: text_of(v, &["image_protocol", "imageProtocol"]),
        });
    Some(AiConnectionView {
        id: id.clone(),
        name: {
            let found = text_of(row, &["name"]);
            if found.is_empty() { id } else { found }
        },
        version: num_of(row, &["version"]),
        draft_revision: num_of(row, &["draft_revision", "draftRevision"]),
        active_revision: row
            .get("active_revision")
            .and_then(Value::as_i64)
            .filter(|v| *v != 0),
        disabled: flag_of(row, &["disabled"]),
        base_url: text_of(row, &["base_url", "baseUrl"]),
        auth_mode: {
            let found = text_of(row, &["auth_mode", "authMode"]);
            if found.is_empty() {
                "bearer".to_owned()
            } else {
                found
            }
        },
        provider_preset: {
            let found = text_of(row, &["provider_preset", "providerPreset"]);
            if found.is_empty() {
                "custom".to_owned()
            } else {
                found
            }
        },
        text_protocol: text_of(row, &["text_protocol", "textProtocol"]),
        image_protocol: text_of(row, &["image_protocol", "imageProtocol"]),
        text_model: text_of(row, &["text_model", "textModel"]),
        image_model: opt_text_of(row, &["image_model", "imageModel"]),
        text_verified: flag_of(row, &["text_verified", "textVerified"]),
        image_verified: flag_of(row, &["image_verified", "imageVerified"]),
        tested_at: row
            .get("tested_at")
            .and_then(Value::as_i64)
            .filter(|v| *v > 0),
        test_error: opt_text_of(row, &["test_error", "testError"]),
        has_key: flag_of(row, &["hasKey", "has_key"]),
        active,
    })
}

fn overview_of(data: &Value) -> Result<AiOverview, ItError> {
    let connections: Vec<AiConnectionView> = rows_req(data, "connections")?
        .iter()
        .map(|row| {
            connection_of(row).ok_or_else(|| {
                ItError::Unavailable("malformed AI connection row".into())
            })
        })
        .collect::<Result<Vec<AiConnectionView>, ItError>>()?;
    let sel = data
        .get("selection")
        .ok_or_else(|| ItError::Unavailable("missing selection".into()))?;
    let usage: Vec<AiUsageRow> = rows_req(data, "usage")?
        .iter()
        .map(|row| {
            let model = text_of(row, &["model"]);
            if model.is_empty() {
                return Err(ItError::Unavailable("malformed AI usage row".into()));
            }
            Ok(AiUsageRow {
                connection_id: opt_text_of(row, &["connection_id", "connectionId"]),
                model,
                requests: num_of(row, &["requests"]),
                input_tokens: num_of(row, &["input_tokens", "inputTokens"]),
                output_tokens: num_of(row, &["output_tokens", "outputTokens"]),
                failures: num_of(row, &["failures"]),
            })
        })
        .collect::<Result<Vec<AiUsageRow>, ItError>>()?;
    Ok(AiOverview {
        connections,
        selection: AiSelectionView {
            version: num_of(sel, &["version"]),
            mode: {
                let found = text_of(sel, &["mode"]);
                if found.is_empty() {
                    "deployment".to_owned()
                } else {
                    found
                }
            },
            text_connection_id: opt_text_of(sel, &["text_connection_id", "textConnectionId"]),
            image_connection_id: opt_text_of(sel, &["image_connection_id", "imageConnectionId"]),
            image_mode: {
                let found = text_of(sel, &["image_mode", "imageMode"]);
                if found.is_empty() {
                    "default".to_owned()
                } else {
                    found
                }
            },
            home_ai_name: {
                let found = text_of(sel, &["home_ai_name", "homeAiName"]);
                if found.is_empty() {
                    "AI".to_owned()
                } else {
                    found
                }
            },
        },
        deployment_available: flag_of(data, &["deploymentAvailable", "deployment_available"]),
        key_storage_ready: flag_of(data, &["keyStorageReady", "key_storage_ready"]),
        usage,
    })
}

fn uncertain(context: &str) -> ItError {
    ItError::Uncertain(format!(
        "{context}; reload AI connections before trying again"
    ))
}

fn check_key(key: &str) -> Result<(), ItError> {
    if !valid_command_key(key) {
        return Err(ItError::Invalid("idempotency key is invalid".into()));
    }
    Ok(())
}

fn version_receipt(
    data: &Value,
    id: &str,
    expected: i64,
    what: &str,
) -> Result<AiVersionReceipt, ItError> {
    let got_id = data.get("id").and_then(Value::as_str).unwrap_or_default();
    let got_version = data.get("version").and_then(Value::as_i64);
    if got_id != id || got_version != Some(expected + 1) {
        return Err(uncertain(&format!(
            "{what} receipt did not confirm the change"
        )));
    }
    Ok(AiVersionReceipt {
        id: id.to_owned(),
        version: expected + 1,
    })
}

impl<T: Transport + Send + Sync> AiAdminPort for HttpAiAdminPort<T> {
    fn load<'a>(&'a self) -> AiFut<'a, AiOverview> {
        Box::pin(async move {
            let reply = self.get("")?;
            overview_of(&data_of(&reply.body)?)
        })
    }

    fn discover<'a>(&'a self, input: &'a AiDiscoveryInput) -> AiFut<'a, AiDiscovery> {
        Box::pin(async move {
            let body = input.value().to_string();
            let reply = self.post("/discover", &body, None)?;
            let data = data_of(&reply.body)?;
            let models: Vec<String> = rows_req(&data, "models")?
                .iter()
                .map(|row| {
                    row.as_str().map(str::to_owned).ok_or_else(|| {
                        ItError::Unavailable("malformed model row".into())
                    })
                })
                .collect::<Result<Vec<String>, ItError>>()?;
            Ok(AiDiscovery {
                models,
                total_models: num_of(&data, &["totalModels", "total_models"]),
                fetched_at: text_of(&data, &["fetchedAt", "fetched_at"]),
            })
        })
    }

    fn save<'a>(
        &'a self,
        id: Option<&'a str>,
        input: &'a AiConnectionInput,
        key: &'a str,
    ) -> AiFut<'a, AiSaveReceipt> {
        Box::pin(async move {
            check_key(key)?;
            if let Some(id) = id {
                if !agent_id_ok(id) {
                    return Err(ItError::Invalid("connection id is required".into()));
                }
            }
            let rebuilt = connection_input(
                input.expected_version,
                &input.name,
                &input.base_url,
                &input.auth_mode,
                input.api_key.as_deref().unwrap_or_default(),
                input.remove_key,
                &input.provider_preset,
                &input.text_model,
                &input.image_model,
            )
            .ok_or_else(|| ItError::Invalid("connection is invalid".into()))?;
            let suffix = match id {
                Some(id) => format!("/{}", escape(id)),
                None => String::new(),
            };
            let reply = self.post(&suffix, &rebuilt.value().to_string(), Some(key))?;
            let data =
                data_of(&reply.body).map_err(|_| uncertain("save result could not be read"))?;
            let got_id = data
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let got_version = data.get("version").and_then(Value::as_i64).unwrap_or(0);
            let id_ok = match id {
                Some(want) => got_id == want,
                None => !got_id.is_empty() && agent_id_ok(&got_id),
            };
            if !id_ok || got_version != input.expected_version + 1 {
                return Err(uncertain("save receipt did not confirm the change"));
            }
            Ok(AiSaveReceipt {
                id: got_id,
                version: got_version,
            })
        })
    }

    fn test<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> AiFut<'a, AiTestReceipt> {
        Box::pin(async move {
            check_key(key)?;
            if !agent_id_ok(id) || expected_version < 1 {
                return Err(ItError::Invalid("connection is invalid".into()));
            }
            let body = serde_json::json!({ "expectedVersion": expected_version }).to_string();
            let suffix = format!("/{}/test", escape(id));
            let reply = self.post(&suffix, &body, Some(key))?;
            let data =
                data_of(&reply.body).map_err(|_| uncertain("test result could not be read"))?;
            let receipt = version_receipt(&data, id, expected_version, "test")?;
            let Some(text_verified) = data.get("textVerified").and_then(Value::as_bool) else {
                return Err(uncertain("test receipt did not confirm the change"));
            };
            Ok(AiTestReceipt {
                id: receipt.id,
                version: receipt.version,
                text_verified,
                image_verified: data
                    .get("imageVerified")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                error: opt_text_of(&data, &["error"]),
            })
        })
    }

    fn activate<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        key: &'a str,
    ) -> AiFut<'a, AiVersionReceipt> {
        Box::pin(async move {
            check_key(key)?;
            if !agent_id_ok(id) || expected_version < 1 {
                return Err(ItError::Invalid("connection is invalid".into()));
            }
            let body = serde_json::json!({ "expectedVersion": expected_version }).to_string();
            let suffix = format!("/{}/activate", escape(id));
            let reply = self.post(&suffix, &body, Some(key))?;
            let data =
                data_of(&reply.body).map_err(|_| uncertain("activate result could not be read"))?;
            version_receipt(&data, id, expected_version, "activate")
        })
    }

    fn set_disabled<'a>(
        &'a self,
        id: &'a str,
        expected_version: i64,
        disable_uses: bool,
        remove: bool,
        key: &'a str,
    ) -> AiFut<'a, AiVersionReceipt> {
        Box::pin(async move {
            check_key(key)?;
            if !agent_id_ok(id) || expected_version < 1 {
                return Err(ItError::Invalid("connection is invalid".into()));
            }
            let body = serde_json::json!({
                "expectedVersion": expected_version,
                "disableUses": disable_uses,
            })
            .to_string();
            let suffix = format!(
                "/{}/{}",
                escape(id),
                if remove { "delete" } else { "disable" }
            );
            let reply = self.post(&suffix, &body, Some(key))?;
            let data =
                data_of(&reply.body).map_err(|_| uncertain("disable result could not be read"))?;
            version_receipt(
                &data,
                id,
                expected_version,
                if remove { "delete" } else { "disable" },
            )
        })
    }

    fn select<'a>(&'a self, input: &'a AiSelectionInput, key: &'a str) -> AiFut<'a, i64> {
        Box::pin(async move {
            check_key(key)?;
            if input.expected_version < 0
                || !AI_SELECTION_MODES.contains(&input.mode.as_str())
                || !AI_IMAGE_MODES.contains(&input.image_mode.as_str())
            {
                return Err(ItError::Invalid("company defaults are invalid".into()));
            }
            let reply = self.post("/selection", &input.value().to_string(), Some(key))?;
            let data =
                data_of(&reply.body).map_err(|_| uncertain("defaults result could not be read"))?;
            let got = data.get("version").and_then(Value::as_i64);
            if got != Some(input.expected_version + 1) {
                return Err(uncertain("defaults receipt did not confirm the change"));
            }
            Ok(input.expected_version + 1)
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum AiAttempt {
    Save {
        key: String,
        id: Option<String>,
        input: AiConnectionInput,
    },
    Test {
        key: String,
        id: String,
        expected_version: i64,
    },
    Activate {
        key: String,
        id: String,
        expected_version: i64,
    },
    Disable {
        key: String,
        id: String,
        expected_version: i64,
        disable_uses: bool,
        remove: bool,
    },
    Discover {
        input: AiDiscoveryInput,
    },
    Select {
        key: String,
        input: AiSelectionInput,
    },
}

impl AiAttempt {
    fn marker(&self) -> String {
        match self {
            AiAttempt::Save { key, .. }
            | AiAttempt::Test { key, .. }
            | AiAttempt::Activate { key, .. }
            | AiAttempt::Disable { key, .. }
            | AiAttempt::Select { key, .. } => key.clone(),
            AiAttempt::Discover { .. } => "discover".to_owned(),
        }
    }

    fn is_discover(&self) -> bool {
        matches!(self, AiAttempt::Discover { .. })
    }
}

#[derive(Clone, Debug)]
enum AiDone {
    Saved,
    Tested(AiTestReceipt),
    Activated,
    Disabled { remove: bool },
    Selected,
    Discovered(AiDiscovery),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum AiForm {
    New,
    Edit(String),
}

fn error_text(error: &ItError) -> String {
    error_line_with(error, SIGN_IN_TEXT, "That record was not found.")
}

fn write_locked(error: &ItError) -> bool {
    crate::screens::write_locked(error)
}

fn ts_text(value: Option<i64>) -> String {
    match value {
        Some(v) if v > 0 => format_millis(v),
        _ => "\u{2014}".to_owned(),
    }
}

#[allow(clippy::too_many_arguments)]
fn fill_form(
    mut name: Signal<String>,
    mut preset: Signal<String>,
    mut base: Signal<String>,
    mut auth: Signal<String>,
    mut key: Signal<String>,
    mut remove: Signal<bool>,
    mut text_model: Signal<String>,
    mut image_model: Signal<String>,
    mut discovered: Signal<Option<AiDiscovery>>,
    row: Option<&AiConnectionView>,
) {
    discovered.set(None);
    key.set(String::new());
    remove.set(false);
    match row {
        Some(row) => {
            name.set(row.name.clone());
            preset.set(row.provider_preset.clone());
            base.set(row.base_url.clone());
            auth.set(row.auth_mode.clone());
            text_model.set(row.text_model.clone());
            image_model.set(row.image_model.clone().unwrap_or_default());
        }
        None => {
            name.set(preset_default_name("opencode-zen").to_owned());
            preset.set("opencode-zen".to_owned());
            base.set(
                preset_base_url("opencode-zen")
                    .unwrap_or_default()
                    .to_owned(),
            );
            auth.set("bearer".to_owned());
            text_model.set(String::new());
            image_model.set(String::new());
        }
    }
}

pub fn ai_admin(port: Arc<dyn AiAdminPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let overview_r = use_resource(move || {
        let p = first.clone();
        async move { p.load().await }
    });
    let attempt = use_signal(|| None::<AiAttempt>);
    let notice = use_signal(|| None::<String>);
    let failed = use_signal(|| None::<ItError>);
    let locked = use_signal(|| false);
    let key_error = use_signal(|| None::<String>);
    let discovered = use_signal(|| None::<AiDiscovery>);
    let form = use_signal(|| None::<AiForm>);
    let f_name = use_signal(String::new);
    let f_preset = use_signal(|| "opencode-zen".to_owned());
    let f_base = use_signal(String::new);
    let f_auth = use_signal(|| "bearer".to_owned());
    let f_key = use_signal(String::new);
    let f_remove = use_signal(|| false);
    let f_text = use_signal(String::new);
    let f_image = use_signal(String::new);
    let removing = use_signal(|| None::<(String, bool)>);
    let remove_uses = use_signal(|| false);
    let s_mode = use_signal(|| "deployment".to_owned());
    let s_text = use_signal(String::new);
    let s_image_mode = use_signal(|| "default".to_owned());
    let s_image = use_signal(String::new);
    let s_home = use_signal(|| "AI".to_owned());
    let s_synced = use_signal(|| None::<i64>);
    let second = port.clone();
    let trans = use_resource(move || {
        let p = second.clone();
        async move {
            let current = attempt.read().clone();
            match current {
                Some(AiAttempt::Save { key, id, input }) => Some((
                    key.clone(),
                    p.save(id.as_deref(), &input, &key)
                        .await
                        .map(|_| AiDone::Saved),
                )),
                Some(AiAttempt::Test {
                    key,
                    id,
                    expected_version,
                }) => Some((
                    key.clone(),
                    p.test(&id, expected_version, &key)
                        .await
                        .map(AiDone::Tested),
                )),
                Some(AiAttempt::Activate {
                    key,
                    id,
                    expected_version,
                }) => Some((
                    key.clone(),
                    p.activate(&id, expected_version, &key)
                        .await
                        .map(|_| AiDone::Activated),
                )),
                Some(AiAttempt::Disable {
                    key,
                    id,
                    expected_version,
                    disable_uses,
                    remove,
                }) => Some((
                    key.clone(),
                    p.set_disabled(&id, expected_version, disable_uses, remove, &key)
                        .await
                        .map(|_| AiDone::Disabled { remove }),
                )),
                Some(AiAttempt::Discover { input }) => Some((
                    "discover".to_owned(),
                    p.discover(&input).await.map(AiDone::Discovered),
                )),
                Some(AiAttempt::Select { key, input }) => Some((
                    key.clone(),
                    p.select(&input, &key).await.map(|_| AiDone::Selected),
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = attempt.read().clone() else {
            return;
        };
        let outcome = (*trans.read()).clone();
        let Some(Some((came, result))) = outcome else {
            return;
        };
        if came != current.marker() {
            return;
        }
        let was_discover = current.is_discover();
        let mut a = attempt;
        a.set(None);
        match result {
            Ok(AiDone::Saved) => {
                let mut fm = form;
                fm.set(None);
                let mut k = f_key;
                k.set(String::new());
                let mut rm = f_remove;
                rm.set(false);
                let mut n = notice;
                n.set(Some(
                    "Saved as draft. Test the connection, then activate it.".to_owned(),
                ));
                let mut f = failed;
                f.set(None);
                let mut ov = overview_r;
                ov.restart();
            }
            Ok(AiDone::Tested(receipt)) => {
                let mut txt = format!(
                    "Text test: {}. Image test: {}.",
                    if receipt.text_verified {
                        "passed"
                    } else {
                        "failed"
                    },
                    if receipt.image_verified {
                        "passed"
                    } else {
                        "not verified"
                    }
                );
                if let Some(error) = &receipt.error {
                    txt.push(' ');
                    txt.push_str(error);
                }
                let mut n = notice;
                n.set(Some(txt));
                let mut f = failed;
                f.set(None);
                let mut ov = overview_r;
                ov.restart();
            }
            Ok(AiDone::Activated) => {
                let mut n = notice;
                n.set(Some("Connection activated.".to_owned()));
                let mut f = failed;
                f.set(None);
                let mut ov = overview_r;
                ov.restart();
            }
            Ok(AiDone::Disabled { remove }) => {
                let mut r = removing;
                r.set(None);
                let mut n = notice;
                n.set(Some(
                    if remove {
                        "Connection deleted."
                    } else {
                        "Connection disabled."
                    }
                    .to_owned(),
                ));
                let mut f = failed;
                f.set(None);
                let mut ov = overview_r;
                ov.restart();
            }
            Ok(AiDone::Selected) => {
                let mut n = notice;
                n.set(Some("Company defaults saved.".to_owned()));
                let mut f = failed;
                f.set(None);
                let mut ov = overview_r;
                ov.restart();
            }
            Ok(AiDone::Discovered(found)) => {
                let mut d = discovered;
                d.set(Some(found));
                let mut f = failed;
                f.set(None);
            }
            Err(error) => {
                if write_locked(&error) && !was_discover {
                    let mut l = locked;
                    l.set(true);
                    let mut k = f_key;
                    k.set(String::new());
                }
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    use_effect(move || {
        let got = overview_r.read();
        let Some(Ok(overview)) = (*got).as_ref() else {
            return;
        };
        if *s_synced.read() == Some(overview.selection.version) {
            return;
        }
        let mut v = s_synced;
        v.set(Some(overview.selection.version));
        let mut m = s_mode;
        m.set(overview.selection.mode.clone());
        let mut t = s_text;
        t.set(
            overview
                .selection
                .text_connection_id
                .clone()
                .unwrap_or_default(),
        );
        let mut im = s_image_mode;
        im.set(overview.selection.image_mode.clone());
        let mut i = s_image;
        i.set(
            overview
                .selection
                .image_connection_id
                .clone()
                .unwrap_or_default(),
        );
        let mut h = s_home;
        h.set(overview.selection.home_ai_name.clone());
    });
    let got_overview = overview_r.read();
    let overview_now: Option<AiOverview> = match &*got_overview {
        Some(Ok(overview)) => Some(overview.clone()),
        _ => None,
    };
    let load_error: Option<ItError> = match &*got_overview {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let waiting = (*got_overview).is_none();
    let busy = attempt.read().is_some();
    let is_locked = *locked.read();
    let mutations_off = busy || is_locked;
    let failed_now = failed.read().clone();
    let notice_now = notice.read().clone();
    let key_error_now = key_error.read().clone();
    let form_now = form.read().clone();
    let discovered_now = discovered.read().clone();
    let removing_now = removing.read().clone();
    let use_now = *remove_uses.read();
    let retry_overview = Callback::new(move |_: ()| {
        let mut ov = overview_r;
        ov.restart();
    });
    let reload_check = Callback::new(move |_: ()| {
        let mut l = locked;
        l.set(false);
        let mut f = failed;
        f.set(None);
        let mut a = attempt;
        a.set(None);
        let mut k = f_key;
        k.set(String::new());
        let mut ov = overview_r;
        ov.restart();
    });
    let storage_line = overview_now
        .as_ref()
        .map(|ov| {
            format!(
                "{} \u{00b7} {}",
                if ov.key_storage_ready {
                    "Encrypted connections"
                } else {
                    "Credential storage needs setup"
                },
                if ov.deployment_available {
                    "ERPX deployment AI is configured"
                } else {
                    "ERPX deployment AI is not configured"
                }
            )
        })
        .unwrap_or_default();
    rsx! {
        div { class: "it-root",
            style { "{CSS}" }
            div { class: "it-head",
                p { class: "it-eyebrow", "Technology \u{00b7} {holding_slug}" }
                h1 { class: "it-title", "AI connections" }
                if !storage_line.is_empty() {
                    p { class: "it-muted", "{storage_line}" }
                }
            }
            if waiting {
                p { class: "it-muted", "Loading\u{2026}" }
            }
            if let Some(error) = &load_error {
                div { class: "it-load-error",
                    p { class: "it-error", role: "alert", "{error_text(error)}" }
                    button {
                        class: "it-btn it-btn-ghost",
                        onclick: move |_| retry_overview.call(()),
                        "Try again"
                    }
                }
            }
            if let Some(text) = &notice_now {
                p { class: "it-muted", role: "status", "{text}" }
            }
            if let Some(error) = &failed_now {
                div { class: "it-load-error",
                    p { class: "it-error", role: "alert", "{error_text(error)}" }
                    if is_locked {
                        p { class: "it-muted", "Nothing was submitted again. Reload to check the current state." }
                        button {
                            class: "it-btn it-btn-ghost",
                            onclick: move |_| reload_check.call(()),
                            "Reload and check"
                        }
                    }
                }
            }
            if let Some(text) = &key_error_now {
                p { class: "it-error", role: "alert", "{text}" }
            }
            if busy {
                p { class: "it-muted", role: "status", "Working\u{2026}" }
            }
            if let Some(ov) = &overview_now {
                { connections_section(ov, &form_now, &discovered_now, removing_now.clone(), use_now, mutations_off, f_name, f_preset, f_base, f_auth, f_key, f_remove, f_text, f_image, discovered, form, attempt, notice, failed, key_error, removing, remove_uses) }
                { defaults_section(ov, mutations_off, s_mode, s_text, s_image_mode, s_image, s_home, attempt, notice, failed, key_error) }
                { usage_section(ov) }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn connections_section(
    ov: &AiOverview,
    form_now: &Option<AiForm>,
    discovered_now: &Option<AiDiscovery>,
    removing_now: Option<(String, bool)>,
    use_now: bool,
    mutations_off: bool,
    f_name: Signal<String>,
    f_preset: Signal<String>,
    f_base: Signal<String>,
    f_auth: Signal<String>,
    f_key: Signal<String>,
    f_remove: Signal<bool>,
    f_text: Signal<String>,
    f_image: Signal<String>,
    discovered: Signal<Option<AiDiscovery>>,
    form: Signal<Option<AiForm>>,
    attempt: Signal<Option<AiAttempt>>,
    notice: Signal<Option<String>>,
    failed: Signal<Option<ItError>>,
    key_error: Signal<Option<String>>,
    removing: Signal<Option<(String, bool)>>,
    remove_uses: Signal<bool>,
) -> Element {
    let name_text = f_name.read().clone();
    let preset_text = f_preset.read().clone();
    let base_text = f_base.read().clone();
    let auth_text = f_auth.read().clone();
    let key_text = f_key.read().clone();
    let remove_flag = *f_remove.read();
    let text_text = f_text.read().clone();
    let image_text = f_image.read().clone();
    let editing_row: Option<AiConnectionView> = match form_now {
        Some(AiForm::Edit(id)) => ov.connections.iter().find(|row| &row.id == id).cloned(),
        _ => None,
    };
    let needs_key_changed_url = match &editing_row {
        Some(row) => {
            row.has_key
                && !base_text
                    .trim()
                    .trim_end_matches('/')
                    .eq(row.base_url.trim_end_matches('/'))
                && auth_text == "bearer"
                && !remove_flag
                && key_text.trim().is_empty()
        }
        None => false,
    };
    let needs_storage =
        auth_text == "bearer" && !key_text.trim().is_empty() && !ov.key_storage_ready;
    let save_off = mutations_off || needs_key_changed_url || needs_storage;
    let mut model_options: Vec<String> = discovered_now
        .as_ref()
        .map(|found| found.models.clone())
        .unwrap_or_default();
    for current in [
        &text_text,
        &image_text,
        &editing_row
            .as_ref()
            .map(|r| r.text_model.clone())
            .unwrap_or_default(),
    ] {
        if !current.trim().is_empty() && !model_options.iter().any(|m| m == current.trim()) {
            model_options.push(current.trim().to_owned());
        }
    }
    rsx! {
        section { class: "it-card", aria_label: "AI connections",
            h2 { class: "it-h2", "Connections ({ov.connections.len()})" }
            p { class: "it-muted", "Connect a provider, test your model, then activate it. Saving creates a draft; the active connection does not change until activation. Tests use a synthetic check \u{2014} your content is not sent to the provider." }
            div { class: "it-action-row",
                button {
                    class: "it-btn",
                    disabled: mutations_off,
                    onclick: move |_| {
                        fill_form(f_name, f_preset, f_base, f_auth, f_key, f_remove, f_text, f_image, discovered, None);
                        let mut fm = form;
                        fm.set(Some(AiForm::New));
                        let mut n = notice;
                        n.set(None);
                        let mut f = failed;
                        f.set(None);
                    },
                    "Add connection"
                }
            }
            if ov.connections.is_empty() {
                div { class: "it-empty",
                    p { class: "it-empty-title", "Your first connection starts here" }
                    p { class: "it-muted", "Add an AI provider to help your team with conversations and documents." }
                }
            }
            div { class: "it-rows",
                for row in ov.connections.clone() {
                    {
                        let activate_label = if row.image_model.is_some() && !row.image_verified {
                            "Activate text model"
                        } else {
                            "Activate"
                        };
                        let open_remove = removing_now.as_ref().is_some_and(|(id, _)| *id == row.id);
                        let confirm_remove = removing_now
                            .as_ref()
                            .map(|(_, rm)| *rm)
                            .unwrap_or(false);
                        let confirm_line = if confirm_remove {
                            "Delete this connection? This cannot be undone."
                        } else {
                            "Disable this connection? You can select a replacement in Company defaults first."
                        };
                        let confirm_label = if confirm_remove {
                            "Delete connection"
                        } else {
                            "Disable connection"
                        };
                        let verified_line = if row.text_verified {
                            "\u{2713} Connection verified"
                        } else {
                            "Awaiting connection test"
                        };
                        let image_line = match &row.image_model {
                            Some(model) if row.image_verified => {
                                format!("\u{2713} Image reading verified ({model})")
                            }
                            Some(model) => format!("Awaiting image test ({model})"),
                            None => "Not configured".to_owned(),
                        };
                        let key_line = if row.has_key { "API key secured" } else { "No API key" };
                        let active_line = match &row.active {
                            Some(active) if row.active_revision != Some(row.draft_revision) => {
                                format!(
                                    "Activated: {} \u{00b7} Text {} \u{00b7} Images {}. Edits are a draft until you activate them.",
                                    active.base_url,
                                    active.text_model,
                                    active
                                        .image_model
                                        .clone()
                                        .unwrap_or_else(|| "Not configured".to_owned())
                                )
                            }
                            _ => String::new(),
                        };
                        let tested_line = ts_text(row.tested_at);
                        let sub_line = match row.active_revision {
                            Some(active_version) => format!(
                                "{} \u{00b7} Draft v{} \u{00b7} Active v{}",
                                row.base_url, row.draft_revision, active_version
                            ),
                            None => format!(
                                "{} \u{00b7} Draft v{}",
                                row.base_url, row.draft_revision
                            ),
                        };
                        let edit_row = row.clone();
                        let test_id = row.id.clone();
                        let test_version = row.version;
                        let activate_id = row.id.clone();
                        let activate_version = row.version;
                        let disable_id = row.id.clone();
                        let delete_id = row.id.clone();
                        let confirm_id = row.id.clone();
                        let confirm_version = row.version;
                        rsx! {
                            article { key: "{row.id}", class: "it-row",
                                span {
                                    span { class: "it-row-title", "{row.name}" }
                                    span { class: "it-row-sub", "{sub_line}" }
                                    span { class: "it-row-sub",
                                        "Text: {row.text_model} \u{00b7} {verified_line} \u{00b7} Documents: {image_line} \u{00b7} {key_line}"
                                    }
                                    if !active_line.is_empty() {
                                        span { class: "it-row-sub", "{active_line}" }
                                    }
                                    if row.tested_at.is_some() {
                                        span { class: "it-row-sub", "Last tested {tested_line}" }
                                    }
                                    if let Some(err) = &row.test_error {
                                        span { class: "it-row-sub", "{err}" }
                                    }
                                }
                                span { class: "it-row-amount", "{row.status_label(&ov.selection)}" }
                                div { class: "it-action-row",
                                    button {
                                        class: "it-btn it-btn-ghost",
                                        disabled: mutations_off,
                                        onclick: move |_| {
                                            fill_form(f_name, f_preset, f_base, f_auth, f_key, f_remove, f_text, f_image, discovered, Some(&edit_row));
                                            let mut fm = form;
                                            fm.set(Some(AiForm::Edit(edit_row.id.clone())));
                                            let mut n = notice;
                                            n.set(None);
                                            let mut f = failed;
                                            f.set(None);
                                        },
                                        "Edit connection"
                                    }
                                    button {
                                        class: "it-btn it-btn-ghost",
                                        disabled: mutations_off || row.version < 1,
                                        onclick: move |_| {
                                            let mut n = notice;
                                            n.set(None);
                                            let mut f = failed;
                                            f.set(None);
                                            let mut ke = key_error;
                                            match new_ai_admin_key() {
                                                Some(key) => {
                                                    ke.set(None);
                                                    let mut a = attempt;
                                                    a.set(Some(AiAttempt::Test {
                                                        key,
                                                        id: test_id.clone(),
                                                        expected_version: test_version,
                                                    }));
                                                }
                                                None => ke.set(Some("Secure request key is unavailable. Reload the page, then try again.".to_owned())),
                                            }
                                        },
                                        "Test connection"
                                    }
                                    button {
                                        class: "it-btn",
                                        disabled: mutations_off || !row.text_verified || row.version < 1,
                                        onclick: move |_| {
                                            let mut n = notice;
                                            n.set(None);
                                            let mut f = failed;
                                            f.set(None);
                                            let mut ke = key_error;
                                            match new_ai_admin_key() {
                                                Some(key) => {
                                                    ke.set(None);
                                                    let mut a = attempt;
                                                    a.set(Some(AiAttempt::Activate {
                                                        key,
                                                        id: activate_id.clone(),
                                                        expected_version: activate_version,
                                                    }));
                                                }
                                                None => ke.set(Some("Secure request key is unavailable. Reload the page, then try again.".to_owned())),
                                            }
                                        },
                                        "{activate_label}"
                                    }
                                    if !row.disabled {
                                        button {
                                            class: "it-btn it-btn-ghost",
                                            disabled: mutations_off,
                                            onclick: move |_| {
                                                let mut r = removing;
                                                r.set(Some((disable_id.clone(), false)));
                                                let mut u = remove_uses;
                                                u.set(false);
                                            },
                                            "Disable connection"
                                        }
                                    }
                                    button {
                                        class: "it-btn it-btn-ghost",
                                        disabled: mutations_off,
                                        onclick: move |_| {
                                            let mut r = removing;
                                            r.set(Some((delete_id.clone(), true)));
                                            let mut u = remove_uses;
                                            u.set(false);
                                        },
                                        "Delete connection"
                                    }
                                }
                                if open_remove {
                                    div { class: "it-review",
                                        p { class: "it-muted", "{confirm_line}" }
                                        label { class: "it-check",
                                            input {
                                                r#type: "checkbox",
                                                checked: use_now,
                                                disabled: mutations_off,
                                                onclick: move |_| {
                                                    let cur = *remove_uses.read();
                                                    let mut u = remove_uses;
                                                    u.set(!cur);
                                                },
                                            }
                                            span { "Disable AI capabilities currently using this connection" }
                                        }
                                        div { class: "it-action-row",
                                            button {
                                                class: "it-btn",
                                                disabled: mutations_off || row.version < 1,
                                                onclick: move |_| {
                                                    let (_, rm) = removing.read().clone().unwrap_or_default();
                                                    let mut ke = key_error;
                                                    match new_ai_admin_key() {
                                                        Some(key) => {
                                                            ke.set(None);
                                                            let mut a = attempt;
                                                            a.set(Some(AiAttempt::Disable {
                                                                key,
                                                                id: confirm_id.clone(),
                                                                expected_version: confirm_version,
                                                                disable_uses: *remove_uses.read(),
                                                                remove: rm,
                                                            }));
                                                        }
                                                        None => ke.set(Some("Secure request key is unavailable. Reload the page, then try again.".to_owned())),
                                                    }
                                                },
                                                "{confirm_label}"
                                            }
                                            button {
                                                class: "it-btn it-btn-ghost",
                                                disabled: mutations_off,
                                                onclick: move |_| {
                                                    let mut r = removing;
                                                    r.set(None);
                                                },
                                                "Cancel"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if form_now.is_some() {
                { connection_form(ov, &editing_row, &name_text, &preset_text, &base_text, &auth_text, &key_text, remove_flag, &text_text, &image_text, discovered_now.clone(), &model_options, needs_key_changed_url, needs_storage, save_off, f_name, f_preset, f_base, f_auth, f_key, f_remove, f_text, f_image, discovered, form, attempt, notice, failed, key_error) }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn connection_form(
    ov: &AiOverview,
    editing_row: &Option<AiConnectionView>,
    name_text: &str,
    preset_text: &str,
    base_text: &str,
    auth_text: &str,
    key_text: &str,
    remove_flag: bool,
    text_text: &str,
    image_text: &str,
    discovered_now: Option<AiDiscovery>,
    model_options: &[String],
    needs_key_changed_url: bool,
    needs_storage: bool,
    save_off: bool,
    f_name: Signal<String>,
    f_preset: Signal<String>,
    f_base: Signal<String>,
    f_auth: Signal<String>,
    f_key: Signal<String>,
    f_remove: Signal<bool>,
    f_text: Signal<String>,
    f_image: Signal<String>,
    discovered: Signal<Option<AiDiscovery>>,
    form: Signal<Option<AiForm>>,
    attempt: Signal<Option<AiAttempt>>,
    notice: Signal<Option<String>>,
    failed: Signal<Option<ItError>>,
    key_error: Signal<Option<String>>,
) -> Element {
    let is_edit = editing_row.is_some();
    let has_key = editing_row.as_ref().is_some_and(|row| row.has_key);
    let key_placeholder = if auth_text == "none" {
        "No key needed"
    } else if remove_flag {
        "Stored key will be removed"
    } else if has_key {
        "Key saved \u{2014} leave blank to keep it"
    } else {
        "API key"
    };
    let key_help = if auth_text == "none" {
        "This provider does not need a key. Saving clears any stored key."
    } else if remove_flag {
        "The stored key will be removed when you save."
    } else if needs_key_changed_url {
        "Enter a new API key when changing the provider URL."
    } else if needs_storage {
        "Credential storage needs setup before a new key can be saved."
    } else if has_key {
        "A saved key is never shown. Enter a new key only to replace it."
    } else {
        "The key is encrypted before storage and is never shown again."
    };
    let edit_id = editing_row.as_ref().map(|row| row.id.clone());
    let edit_id_save = edit_id.clone();
    let edit_version = editing_row.as_ref().map(|row| row.version).unwrap_or(0);
    let form_title = if is_edit {
        "Edit AI connection"
    } else {
        "Add AI connection"
    };
    let url_placeholder = if preset_text == "local" {
        "http://127.0.0.1:11434/v1"
    } else {
        "https://provider.com/v1"
    };
    let fetch_label = if discovered_now.is_some() {
        "Refresh models"
    } else {
        "Fetch models"
    };
    let name_text = name_text.to_owned();
    let preset_text = preset_text.to_owned();
    let base_text = base_text.to_owned();
    let auth_text = auth_text.to_owned();
    let key_text = key_text.to_owned();
    let text_text = text_text.to_owned();
    let image_text = image_text.to_owned();
    let fetch_base = base_text.clone();
    let fetch_preset = preset_text.clone();
    let fetch_auth = auth_text.clone();
    let fetch_key = key_text.clone();
    let save_name = name_text.clone();
    let save_base = base_text.clone();
    let save_auth = auth_text.clone();
    let save_key = key_text.clone();
    let save_preset = preset_text.clone();
    let save_text = text_text.clone();
    let save_image = image_text.clone();
    let discovered_line = discovered_now
        .as_ref()
        .map(|found| {
            if found.fetched_at.is_empty() {
                format!(
                    "{} supported models \u{00b7} {} fetched. Catalog availability does not verify the API key or image support.",
                    found.models.len(),
                    found.total_models
                )
            } else {
                format!(
                    "{} supported models \u{00b7} {} fetched \u{00b7} Updated {}. Catalog availability does not verify the API key or image support.",
                    found.models.len(),
                    found.total_models,
                    found.fetched_at
                )
            }
        })
        .unwrap_or_default();
    rsx! {
        section { class: "it-card", aria_label: "AI connection form",
            h2 { class: "it-h2", "{form_title}" }
            label { class: "it-form-label",
                "Provider"
                select {
                    class: "it-select",
                    value: "{preset_text}",
                    aria_label: "Provider preset",
                    disabled: save_off,
                    onchange: move |evt| {
                        let next = evt.value();
                        let mut p = f_preset;
                        p.set(next.clone());
                        let mut b = f_base;
                        b.set(preset_base_url(&next).unwrap_or_default().to_owned());
                        let mut n = f_name;
                        n.set(preset_default_name(&next).to_owned());
                        let mut k = f_key;
                        k.set(String::new());
                        let mut rm = f_remove;
                        rm.set(false);
                        let mut a = f_auth;
                        a.set("bearer".to_owned());
                        let mut t = f_text;
                        t.set(String::new());
                        let mut im = f_image;
                        im.set(String::new());
                        let mut d = discovered;
                        d.set(None);
                    },
                    for preset in AI_PRESETS {
                        option { key: "{preset}", value: "{preset}", "{preset_label(preset)}" }
                    }
                }
            }
            label { class: "it-form-label",
                "Connection name"
                input {
                    class: "it-search-input",
                    r#type: "text",
                    value: "{name_text}",
                    placeholder: "Connection name",
                    aria_label: "Connection name",
                    disabled: save_off,
                    oninput: move |evt| {
                        let mut n = f_name;
                        n.set(evt.value());
                    },
                }
            }
            label { class: "it-form-label",
                "Provider URL"
                input {
                    class: "it-search-input",
                    r#type: "text",
                    value: "{base_text}",
                    placeholder: "{url_placeholder}",
                    aria_label: "Provider base URL",
                    disabled: save_off || preset_base_url(&preset_text).is_some(),
                    oninput: move |evt| {
                        let mut b = f_base;
                        b.set(evt.value());
                    },
                }
            }
            if preset_text == "local" {
                p { class: "it-muted", "Local providers use an HTTP loopback URL such as http://127.0.0.1:11434/v1." }
            }
            label { class: "it-form-label",
                "Authentication"
                select {
                    class: "it-select",
                    value: "{auth_text}",
                    aria_label: "Authentication mode",
                    disabled: save_off,
                    onchange: move |evt| {
                        let mut a = f_auth;
                        a.set(evt.value());
                    },
                    option { value: "bearer", "Bearer (API key)" }
                    option { value: "none", "None (no key)" }
                }
            }
            label { class: "it-form-label",
                "API key"
                input {
                    class: "it-search-input",
                    r#type: "password",
                    value: "{key_text}",
                    placeholder: "{key_placeholder}",
                    aria_label: "API key",
                    autocomplete: "new-password",
                    disabled: save_off || auth_text == "none" || remove_flag,
                    oninput: move |evt| {
                        let mut k = f_key;
                        k.set(evt.value());
                    },
                }
            }
            p { class: "it-muted", "{key_help}" }
            if has_key && auth_text == "bearer" {
                label { class: "it-check",
                    input {
                        r#type: "checkbox",
                        checked: remove_flag,
                        disabled: save_off,
                        onclick: move |_| {
                            let cur = *f_remove.read();
                            let mut rm = f_remove;
                            rm.set(!cur);
                            if !cur {
                                let mut k = f_key;
                                k.set(String::new());
                            }
                        },
                    }
                    span { "Remove the stored API key" }
                }
            }
            if !ov.key_storage_ready && auth_text == "bearer" {
                p { class: "it-muted", role: "alert", "Credential storage needs setup. Connections without a new key can still be listed, tested only when a saved key exists, or used with no authentication where the provider allows it." }
            }
            div { class: "it-action-row",
                button {
                    class: "it-btn it-btn-ghost",
                    disabled: save_off || base_text.trim().is_empty(),
                    onclick: move |_| {
                        let mut n = notice;
                        n.set(None);
                        let mut f = failed;
                        f.set(None);
                        let typed = if fetch_auth == "none" { "" } else { fetch_key.as_str() };
                        if fetch_auth == "bearer" && typed.trim().is_empty() && edit_id.is_none() && !remove_flag {
                            let mut ff = failed;
                            ff.set(Some(ItError::Invalid("Enter an API key to fetch models.".to_owned())));
                            return;
                        }
                        match discovery_input(&fetch_base, &fetch_preset, &fetch_auth, typed, edit_id.as_deref(), remove_flag) {
                            Some(input) => {
                                let mut a = attempt;
                                a.set(Some(AiAttempt::Discover { input }));
                            }
                            None => {
                                let mut ff = failed;
                                ff.set(Some(ItError::Invalid("Enter a valid provider URL and authentication, then fetch models.".to_owned())));
                            }
                        }
                    },
                    "{fetch_label}"
                }
            }
            if !discovered_line.is_empty() {
                p { class: "it-muted", role: "status", "{discovered_line}" }
            }
            label { class: "it-form-label",
                "Text model ID"
                input {
                    class: "it-search-input",
                    r#type: "text",
                    value: "{text_text}",
                    placeholder: "Search models or enter an ID",
                    list: "ai-admin-models",
                    aria_label: "Text model",
                    disabled: save_off,
                    oninput: move |evt| {
                        let mut t = f_text;
                        t.set(evt.value());
                    },
                }
            }
            label { class: "it-form-label",
                "Image model ID (optional)"
                input {
                    class: "it-search-input",
                    r#type: "text",
                    value: "{image_text}",
                    placeholder: "Optional; may match the text model",
                    list: "ai-admin-models",
                    aria_label: "Image model",
                    disabled: save_off,
                    oninput: move |evt| {
                        let mut im = f_image;
                        im.set(evt.value());
                    },
                }
            }
            datalist { id: "ai-admin-models",
                for model in model_options.iter() {
                    option { key: "{model}", value: "{model}" }
                }
            }
            p { class: "it-muted", "Next: test and activate. Saving creates a draft. The active connection does not change until activation." }
            div { class: "it-action-row",
                button {
                    class: "it-btn it-btn-ghost",
                    disabled: save_off,
                    onclick: move |_| {
                        let mut fm = form;
                        fm.set(None);
                    },
                    "Cancel"
                }
                button {
                    class: "it-btn",
                    disabled: save_off,
                    onclick: move |_| {
                        let mut n = notice;
                        n.set(None);
                        let mut f = failed;
                        f.set(None);
                        let mut ke = key_error;
                        let typed = if save_auth == "none" { "" } else { save_key.as_str() };
                        let built = connection_input(
                            edit_version,
                            &save_name,
                            &save_base,
                            &save_auth,
                            typed,
                            remove_flag,
                            &save_preset,
                            &save_text,
                            &save_image,
                        );
                        match (built, new_ai_admin_key()) {
                            (Some(input), Some(key)) => {
                                ke.set(None);
                                let mut a = attempt;
                                a.set(Some(AiAttempt::Save {
                                    key,
                                    id: edit_id_save.clone(),
                                    input,
                                }));
                            }
                            (None, _) => {
                                let mut ff = failed;
                                ff.set(Some(ItError::Invalid("Check the connection name, provider URL, authentication and models, then try again.".to_owned())));
                            }
                            (_, None) => {
                                ke.set(Some("Secure request key is unavailable. Reload the page, then try again.".to_owned()));
                            }
                        }
                    },
                    "Save connection"
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn defaults_section(
    ov: &AiOverview,
    mutations_off: bool,
    s_mode: Signal<String>,
    s_text: Signal<String>,
    s_image_mode: Signal<String>,
    s_image: Signal<String>,
    s_home: Signal<String>,
    attempt: Signal<Option<AiAttempt>>,
    notice: Signal<Option<String>>,
    failed: Signal<Option<ItError>>,
    key_error: Signal<Option<String>>,
) -> Element {
    let save_ov = ov.clone();
    let mode_text = s_mode.read().clone();
    let text_text = s_text.read().clone();
    let image_mode_text = s_image_mode.read().clone();
    let image_text = s_image.read().clone();
    let home_text = s_home.read().clone();
    let deployment_label = if ov.deployment_available {
        "Deployment default"
    } else {
        "Deployment default \u{00b7} not configured"
    };
    let active = ov.active_choices();
    rsx! {
        section { class: "it-card", aria_label: "Company defaults",
            h2 { class: "it-h2", "Company defaults" }
            p { class: "it-muted", "Choose how AI is used across your company. Only the company owner can rename the Home AI." }
            label { class: "it-form-label",
                "Home AI name"
                input {
                    class: "it-search-input",
                    r#type: "text",
                    value: "{home_text}",
                    placeholder: "AI",
                    aria_label: "Home AI name",
                    disabled: mutations_off,
                    oninput: move |evt| {
                        let mut h = s_home;
                        h.set(evt.value());
                    },
                }
            }
            label { class: "it-form-label",
                "AI mode"
                select {
                    class: "it-select",
                    value: "{mode_text}",
                    aria_label: "AI mode",
                    disabled: mutations_off,
                    onchange: move |evt| {
                        let mut m = s_mode;
                        m.set(evt.value());
                    },
                    option { value: "deployment", "{deployment_label}" }
                    option { value: "custom", "Company connections" }
                    option { value: "disabled", "Disabled" }
                }
            }
            label { class: "it-form-label",
                "Default text connection"
                select {
                    class: "it-select",
                    value: "{text_text}",
                    aria_label: "Default text connection",
                    disabled: mutations_off || mode_text != "custom",
                    onchange: move |evt| {
                        let mut t = s_text;
                        t.set(evt.value());
                    },
                    option { value: "", "Choose connection" }
                    for row in active.iter() {
                        option { key: "{row.id}", value: "{row.id}", "{row.name}" }
                    }
                }
            }
            label { class: "it-form-label",
                "Document images"
                select {
                    class: "it-select",
                    value: "{image_mode_text}",
                    aria_label: "Document image mode",
                    disabled: mutations_off,
                    onchange: move |evt| {
                        let mut m = s_image_mode;
                        m.set(evt.value());
                    },
                    option { value: "default", "Use default connection" }
                    option { value: "custom", "Use separate connection" }
                    option { value: "disabled", "Manual entry only" }
                }
            }
            label { class: "it-form-label",
                "Document image connection"
                select {
                    class: "it-select",
                    value: "{image_text}",
                    aria_label: "Document image connection",
                    disabled: mutations_off || image_mode_text != "custom",
                    onchange: move |evt| {
                        let mut i = s_image;
                        i.set(evt.value());
                    },
                    option { value: "", "Choose connection" }
                    for row in active.iter() {
                        option { key: "{row.id}", value: "{row.id}", "{row.name}" }
                    }
                }
            }
            div { class: "it-action-row",
                button {
                    class: "it-btn",
                    disabled: mutations_off,
                    onclick: move |_| {
                        let mut n = notice;
                        n.set(None);
                        let mut f = failed;
                        f.set(None);
                        let mut ke = key_error;
                        let built = selection_input(
                            &save_ov,
                            &mode_text,
                            Some(text_text.as_str()),
                            &image_mode_text,
                            Some(image_text.as_str()),
                            &home_text,
                        );
                        match (built, new_ai_admin_key()) {
                            (Some(input), Some(key)) => {
                                ke.set(None);
                                let mut a = attempt;
                                a.set(Some(AiAttempt::Select { key, input }));
                            }
                            (None, _) => {
                                let mut ff = failed;
                                ff.set(Some(ItError::Invalid("Choose an active connection with the required tested capability, and a Home AI name of 1 to 40 characters without @.".to_owned())));
                            }
                            (_, None) => {
                                ke.set(Some("Secure request key is unavailable. Reload the page, then try again.".to_owned()));
                            }
                        }
                    },
                    "Save defaults"
                }
            }
        }
    }
}

fn usage_section(ov: &AiOverview) -> Element {
    let requests: i64 = ov.usage.iter().map(|row| row.requests).sum();
    let tokens: i64 = ov
        .usage
        .iter()
        .map(|row| row.input_tokens + row.output_tokens)
        .sum();
    let failures: i64 = ov.usage.iter().map(|row| row.failures).sum();
    rsx! {
        section { class: "it-card", aria_label: "AI usage",
            h2 { class: "it-h2", "Usage \u{00b7} Last 30 days" }
            dl { class: "it-fields",
                { field_row("Preparations", &requests.to_string()) }
                { field_row("Tokens used", &tokens.to_string()) }
                { field_row("Failed", &failures.to_string()) }
            }
            if ov.usage.is_empty() {
                p { class: "it-muted", "Usage appears here after your team starts using AI." }
            } else {
                div { class: "it-rows",
                    for (index, row) in ov.usage.iter().enumerate() {
                        div { key: "{index}-{row.model}", class: "it-row",
                            span {
                                span { class: "it-row-title",
                                    "{ov.connection_name(row.connection_id.as_deref())} \u{00b7} {row.model}"
                                }
                                span { class: "it-row-sub",
                                    "{row.requests} preparations \u{00b7} {row.input_tokens + row.output_tokens} tokens \u{00b7} {row.failures} failed"
                                }
                            }
                        }
                    }
                }
            }
            p { class: "it-muted", "ERPX-funded usage is reserved before a run and settled by actual tokens; your own connection usage is reported by the provider. Quota reservation itself is an internal command and is not edited here." }
        }
    }
}

#[cfg(test)]
mod ai_admin_tests {
    use super::*;
    use std::collections::VecDeque;
    use std::future::Future;
    use std::sync::Mutex;
    use std::task::{Context as TaskContext, Poll, Waker};

    fn run<T>(future: impl Future<Output = T>) -> T {
        let mut future = Box::pin(future);
        let waker = Waker::noop();
        let mut cx = TaskContext::from_waker(&waker);
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    #[derive(Default)]
    struct Fake {
        requests: Mutex<Vec<(String, String, Vec<(String, String)>, String)>>,
        replies: Mutex<VecDeque<TransportResponse>>,
    }

    impl Fake {
        fn push(&self, status: u16, body: &str) {
            self.replies
                .lock()
                .expect("fake lock")
                .push_back(TransportResponse {
                    status,
                    body: body.to_owned(),
                });
        }

        fn take(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
            self.requests.lock().expect("fake lock").drain(..).collect()
        }
    }

    impl Transport for Fake {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.requests.lock().expect("fake lock").push((
                "GET".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                String::new(),
            ));
            Ok(self
                .replies
                .lock()
                .expect("fake lock")
                .pop_front()
                .unwrap_or(TransportResponse {
                    status: 500,
                    body: String::new(),
                }))
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.requests.lock().expect("fake lock").push((
                "POST".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                body.to_owned(),
            ));
            Ok(self
                .replies
                .lock()
                .expect("fake lock")
                .pop_front()
                .unwrap_or(TransportResponse {
                    status: 500,
                    body: String::new(),
                }))
        }

        fn patch(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.requests.lock().expect("fake lock").push((
                "PATCH".to_owned(),
                url.to_owned(),
                headers.to_vec(),
                body.to_owned(),
            ));
            Ok(self
                .replies
                .lock()
                .expect("fake lock")
                .pop_front()
                .unwrap_or(TransportResponse {
                    status: 500,
                    body: String::new(),
                }))
        }
    }

    fn port(fake: Fake) -> HttpAiAdminPort<Fake> {
        let context = Context::new("co-1", "asg-1", 7, 3, Some("main".to_owned()), None).unwrap();
        HttpAiAdminPort::new(
            "https://acme.example.test",
            "acme",
            vec![("authorization".to_owned(), "Bearer secret-token".to_owned())],
            fake,
        )
        .with_context(context)
    }

    fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    #[test]
    fn load_masks_credentials_and_sends_context() {
        let fake = Fake::default();
        fake.push(200, r#"{"data":{"connections":[{"id":"ai-1","company_id":"co-1","name":"Zen","version":4,"draft_revision":2,"active_revision":null,"disabled":0,"connection_id":"ai-1","revision":2,"base_url":"https://opencode.ai/zen/v1","auth_mode":"bearer","credential_json":"SECRET_SEALED","apiKey":"SECRET_KEY","provider_preset":"opencode-zen","text_protocol":"responses","image_protocol":"responses","text_model":"gpt-5","image_model":null,"text_verified":1,"image_verified":0,"tested_at":null,"test_error":null,"hasKey":true,"active":null}],"selection":{"company_id":"co-1","version":3,"mode":"deployment","text_connection_id":null,"image_connection_id":null,"image_mode":"default","home_ai_name":"AI"},"deploymentAvailable":true,"keyStorageReady":true,"usage":[{"connection_id":"ai-1","model":"gpt-5","requests":2,"input_tokens":10,"output_tokens":5,"failures":1},{"connection_id":null,"model":"dep","requests":1,"input_tokens":3,"output_tokens":4,"failures":0}]}}"#);
        let client = port(fake);
        let overview = run(client.load()).unwrap();
        assert_eq!(overview.connections.len(), 1);
        let row = &overview.connections[0];
        assert!(row.has_key);
        assert!(row.text_verified);
        assert!(!row.disabled);
        assert_eq!(row.status_label(&overview.selection), "Draft");
        let rendered = format!("{row:?}{overview:?}");
        assert!(!rendered.contains("SECRET_SEALED"));
        assert!(!rendered.contains("SECRET_KEY"));
        assert_eq!(overview.usage.len(), 2);
        assert_eq!(overview.connection_name(None), "Deployment default");
        let requests = client.transport.take();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].0, "GET");
        assert_eq!(
            requests[0].1,
            "https://acme.example.test/api/v1/holdings/acme/ai-providers"
        );
        assert_eq!(
            header(&requests[0].2, "x-erpx-context-company"),
            Some("co-1")
        );
        assert_eq!(
            header(&requests[0].2, "x-erpx-workspace-branch"),
            Some("main")
        );
    }

    #[test]
    fn save_sends_key_once_and_verifies_receipt() {
        let fake = Fake::default();
        fake.push(201, r#"{"data":{"id":"ai-9","version":1}}"#);
        fake.push(200, r#"{"data":{"id":"wrong","version":9}}"#);
        let client = port(fake);
        let input = connection_input(
            0,
            "Zen",
            "https://opencode.ai/zen/v1",
            "bearer",
            "typed-secret",
            false,
            "opencode-zen",
            "gpt-5",
            "",
        )
        .unwrap();
        let receipt = run(client.save(None, &input, "ai-admin-test-key-1")).unwrap();
        assert_eq!(receipt.id, "ai-9");
        let requests = client.transport.take();
        assert!(requests[0].3.contains("typed-secret"));
        assert!(requests[0].3.contains("providerPreset"));
        assert_eq!(
            header(&requests[0].2, "idempotency-key"),
            Some("ai-admin-test-key-1")
        );
        let bad = run(client.save(None, &input, "ai-admin-test-key-2"));
        assert!(matches!(bad, Err(ItError::Uncertain(_))));
    }

    #[test]
    fn discover_needs_no_idempotency_key() {
        let fake = Fake::default();
        fake.push(
            200,
            r#"{"data":{"models":["gpt-5"],"totalModels":9,"fetchedAt":"2026-01-01T00:00:00Z"}}"#,
        );
        let client = port(fake);
        let input = discovery_input(
            "http://127.0.0.1:11434/v1",
            "local",
            "none",
            "",
            None,
            false,
        )
        .unwrap();
        let found = run(client.discover(&input)).unwrap();
        assert_eq!(found.models, vec!["gpt-5".to_owned()]);
        let requests = client.transport.take();
        assert!(requests[0].1.ends_with("/ai-providers/discover"));
        assert_eq!(header(&requests[0].2, "idempotency-key"), None);
        assert!(!requests[0].3.contains("apiKey"));
    }

    #[test]
    fn test_activate_disable_select_verify_versions() {
        let fake = Fake::default();
        fake.push(200, r#"{"data":{"id":"ai-1","version":5,"textVerified":true,"imageVerified":false,"error":null}}"#);
        fake.push(200, r#"{"data":{"id":"ai-1","version":6}}"#);
        fake.push(200, r#"{"data":{"id":"ai-1","version":7}}"#);
        fake.push(200, r#"{"data":{"version":4}}"#);
        fake.push(200, r#"{"data":{"id":"ai-1","version":99}}"#);
        let client = port(fake);
        let tested = run(client.test("ai-1", 4, "ai-admin-test-key-3")).unwrap();
        assert!(tested.text_verified);
        assert!(!tested.image_verified);
        let activated = run(client.activate("ai-1", 5, "ai-admin-test-key-4")).unwrap();
        assert_eq!(activated.version, 6);
        let disabled =
            run(client.set_disabled("ai-1", 6, true, false, "ai-admin-test-key-5")).unwrap();
        assert_eq!(disabled.version, 7);
        let selection = AiSelectionInput {
            expected_version: 3,
            mode: "disabled".to_owned(),
            text_connection_id: None,
            image_mode: "disabled".to_owned(),
            image_connection_id: None,
            home_ai_name: None,
        };
        assert_eq!(
            run(client.select(&selection, "ai-admin-test-key-6")).unwrap(),
            4
        );
        let bad = run(client.set_disabled("ai-1", 7, false, true, "ai-admin-test-key-7"));
        assert!(matches!(bad, Err(ItError::Uncertain(_))));
        let requests = client.transport.take();
        assert!(requests[1].1.ends_with("/ai-1/activate"));
        assert!(requests[2].1.ends_with("/ai-1/disable"));
        assert!(requests[2].3.contains("disableUses"));
        assert!(requests[4].1.ends_with("/ai-1/delete"));
    }

    #[test]
    fn builders_enforce_server_bounds() {
        assert!(
            connection_input(
                0,
                "x",
                "https://opencode.ai/zen/v1",
                "bearer",
                "k",
                false,
                "opencode-zen",
                "gpt-5",
                ""
            )
            .is_none()
        );
        assert!(
            connection_input(
                0,
                "Zen",
                "https://example.com/v1",
                "bearer",
                "k",
                false,
                "opencode-zen",
                "gpt-5",
                ""
            )
            .is_none()
        );
        assert!(
            connection_input(
                0,
                "Zen",
                "https://opencode.ai/zen/v1",
                "bearer",
                "k",
                false,
                "opencode-zen",
                "gpt-5",
                ""
            )
            .is_some()
        );
        assert!(
            connection_input(
                0,
                "Local",
                "http://127.0.0.1:11434/v1",
                "none",
                "",
                false,
                "local",
                "llama3",
                ""
            )
            .is_some()
        );
        assert!(
            connection_input(
                -1,
                "Zen",
                "https://opencode.ai/zen/v1",
                "bearer",
                "k",
                false,
                "opencode-zen",
                "gpt-5",
                ""
            )
            .is_none()
        );
        assert!(discovery_input("", "custom", "bearer", "k", None, false).is_none());
        assert!(
            discovery_input(
                "https://example.com/v1",
                "custom",
                "bearer",
                "k",
                Some("bad\nid"),
                false
            )
            .is_none()
        );
        let overview = AiOverview {
            connections: vec![AiConnectionView {
                id: "ai-1".to_owned(),
                name: "Zen".to_owned(),
                version: 4,
                draft_revision: 2,
                active_revision: Some(1),
                disabled: false,
                base_url: "https://opencode.ai/zen/v1".to_owned(),
                auth_mode: "bearer".to_owned(),
                provider_preset: "opencode-zen".to_owned(),
                text_protocol: "responses".to_owned(),
                image_protocol: "responses".to_owned(),
                text_model: "gpt-5".to_owned(),
                image_model: None,
                text_verified: true,
                image_verified: false,
                tested_at: None,
                test_error: None,
                has_key: true,
                active: None,
            }],
            selection: AiSelectionView {
                version: 3,
                mode: "deployment".to_owned(),
                text_connection_id: None,
                image_connection_id: None,
                image_mode: "default".to_owned(),
                home_ai_name: "AI".to_owned(),
            },
            deployment_available: true,
            key_storage_ready: true,
            usage: Vec::new(),
        };
        let built =
            selection_input(&overview, "custom", Some("ai-1"), "default", None, "AI").unwrap();
        assert_eq!(built.expected_version, 3);
        assert_eq!(built.home_ai_name, None);
        assert!(
            selection_input(&overview, "custom", Some("missing"), "default", None, "AI").is_none()
        );
        assert!(
            selection_input(
                &overview,
                "custom",
                Some("ai-1"),
                "custom",
                Some("ai-1"),
                "AI"
            )
            .is_none()
        );
        assert!(
            selection_input(&overview, "deployment", None, "default", None, "bad@name").is_none()
        );
        assert_eq!(
            preset_base_url("opencode-go"),
            Some("https://opencode.ai/zen/go/v1")
        );
        assert_eq!(preset_base_url("local"), None);
    }

    #[test]
    fn status_and_error_mapping() {
        assert_eq!(
            map_status(403, r#"{"error":{"message":"no"}}"#),
            ItError::Denied("no".to_owned())
        );
        assert_eq!(
            map_status(409, r#"{"error":{"message":"stale"}}"#),
            ItError::Conflict("stale".to_owned())
        );
        assert!(new_ai_admin_key().is_some_and(|key| valid_command_key(&key)));
        assert!(valid_command_key(&ai_admin_stable_key(
            "ai-admin-save",
            &["ai-1", "4"]
        )));
    }
}
