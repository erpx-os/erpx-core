//! AI provider settings and selection inputs, ported from the retained owner.
//!
//! Credential sealing, provider transport and key storage stay A1-deferred.
//! These values are transport-safe facts only; no credential ever enters a
//! receipt, audit row or log.
use erpx_platform_shared_server::public::BusinessError;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub const DEFAULT_AI_NAME: &str = "AI";
pub const MAX_NAME_UNITS: usize = 100;
pub const MAX_MODEL_UNITS: usize = 200;
const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

fn validation(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

fn integer(value: Option<&Value>) -> Option<i64> {
    match value? {
        Value::Number(number) => number.as_i64().or_else(|| {
            let value = number.as_f64()?;
            (value.is_finite() && value.fract() == 0.0 && value.abs() <= MAX_SAFE_INTEGER as f64)
                .then_some(value as i64)
        }),
        _ => None,
    }
}

fn text<'a>(
    value: Option<&'a Value>,
    code: &'static str,
    message: &'static str,
) -> Result<&'a str, BusinessError> {
    value
        .and_then(Value::as_str)
        .ok_or_else(|| validation(code, message))
}

fn object<'a>(
    value: &'a Value,
    code: &'static str,
    message: &'static str,
) -> Result<&'a Map<String, Value>, BusinessError> {
    value.as_object().ok_or_else(|| validation(code, message))
}

fn credential_shaped(value: &str) -> bool {
    let lower = value.to_lowercase();
    if lower.contains("bearer ")
        || lower.contains("bearer\t")
        || lower.contains("bearer\n")
        || lower.contains("bearer\r")
        || lower.contains("-----begin")
        || [
            "ghp_",
            "gho_",
            "ghu_",
            "ghs_",
            "ghr_",
            "github_pat_",
            "xoxb-",
            "xoxp-",
            "xoxa-",
            "xoxr-",
        ]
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AuthMode {
    Bearer,
    None,
}

impl AuthMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Bearer => "bearer",
            Self::None => "none",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProviderPreset {
    Custom,
    OpencodeZen,
    OpencodeGo,
    Local,
}

impl ProviderPreset {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Custom => "custom",
            Self::OpencodeZen => "opencode-zen",
            Self::OpencodeGo => "opencode-go",
            Self::Local => "local",
        }
    }

    pub fn base_url(self) -> Option<&'static str> {
        match self {
            Self::Custom | Self::Local => None,
            Self::OpencodeZen => Some("https://opencode.ai/zen/v1"),
            Self::OpencodeGo => Some("https://opencode.ai/zen/go/v1"),
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "custom" => Some(Self::Custom),
            "opencode-zen" => Some(Self::OpencodeZen),
            "opencode-go" => Some(Self::OpencodeGo),
            "local" => Some(Self::Local),
            _ => None,
        }
    }

    pub fn for_url(url: &str) -> Self {
        let normalized = url.trim_end_matches('/');
        [Self::OpencodeZen, Self::OpencodeGo]
            .into_iter()
            .find(|preset| preset.base_url() == Some(normalized))
            .unwrap_or(Self::Custom)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AiProtocol {
    ChatCompletions,
    Responses,
    Messages,
}

impl AiProtocol {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ChatCompletions => "chat-completions",
            Self::Responses => "responses",
            Self::Messages => "messages",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SelectionMode {
    Deployment,
    Custom,
    Disabled,
}

impl SelectionMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Deployment => "deployment",
            Self::Custom => "custom",
            Self::Disabled => "disabled",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "deployment" => Some(Self::Deployment),
            "custom" => Some(Self::Custom),
            "disabled" => Some(Self::Disabled),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImageMode {
    Default,
    Custom,
    Disabled,
}

impl ImageMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Custom => "custom",
            Self::Disabled => "disabled",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "default" => Some(Self::Default),
            "custom" => Some(Self::Custom),
            "disabled" => Some(Self::Disabled),
            _ => None,
        }
    }
}

/// Validate and normalise a public HTTPS base URL. The retained owner rejected
/// credentials, queries, fragments, bare hosts, private/local names and
/// provider endpoint suffixes, then removed one trailing slash.
pub fn ai_base_url(value: &str) -> Result<String, BusinessError> {
    let value = value.trim();
    if value.chars().count() > 500 || !value.starts_with("https://") {
        return Err(validation(
            "AI_URL_INVALID",
            "Enter the provider's HTTPS base URL.",
        ));
    }
    let rest = &value["https://".len()..];
    if rest.is_empty()
        || rest.contains('@')
        || rest.contains('?')
        || rest.contains('#')
        || rest.contains(' ')
        || rest.contains('\\')
        || rest.chars().any(char::is_control)
        || credential_shaped(value)
    {
        return Err(validation(
            "AI_URL_INVALID",
            "Use a public HTTPS hostname without credentials, a query, or a fragment.",
        ));
    }
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    if authority.is_empty()
        || authority.contains(':')
        || authority.contains('%')
        || !authority.contains('.')
        || authority.ends_with('.')
        || authority
            .trim_matches('.')
            .chars()
            .all(|character| character.is_ascii_digit() || character == '.')
    {
        return Err(validation(
            "AI_URL_INVALID",
            "Use a public HTTPS hostname without credentials, a query, or a fragment.",
        ));
    }
    let host = authority.to_ascii_lowercase();
    let forbidden = [
        "localhost",
        "local",
        "internal",
        "test",
        "invalid",
        "example",
    ];
    if host
        .split('.')
        .next_back()
        .is_some_and(|label| forbidden.contains(&label))
    {
        return Err(validation(
            "AI_URL_INVALID",
            "Use a public HTTPS hostname without credentials, a query, or a fragment.",
        ));
    }
    let path = path.trim_end_matches('/');
    if path
        .split('/')
        .any(|segment| segment == "." || segment == "..")
        || path.to_ascii_lowercase().contains("%2e")
    {
        return Err(validation(
            "AI_URL_INVALID",
            "Use a public HTTPS hostname without credentials, a query, or a fragment.",
        ));
    }
    for suffix in ["chat/completions", "responses", "messages", "models"] {
        if path == suffix || path.ends_with(&format!("/{suffix}")) {
            return Err(validation(
                "AI_BASE_URL_REQUIRED",
                "Enter the base URL, such as https://provider.com/v1, without /chat/completions or /models.",
            ));
        }
    }
    if path.is_empty() {
        Ok(format!("https://{host}"))
    } else {
        Ok(format!("https://{host}/{path}"))
    }
}

pub fn local_base_url(value: &str) -> Result<String, BusinessError> {
    let value = value.trim();
    if value.chars().count() > 500 || !value.starts_with("http://") {
        return Err(validation(
            "AI_URL_INVALID",
            "Enter the local provider's HTTP loopback base URL.",
        ));
    }
    let rest = &value["http://".len()..];
    if rest.is_empty()
        || rest.contains('@')
        || rest.contains('?')
        || rest.contains('#')
        || rest.contains(' ')
        || rest.contains('\\')
        || rest.chars().any(char::is_control)
        || credential_shaped(value)
    {
        return Err(validation(
            "AI_URL_INVALID",
            "Use a loopback HTTP address (127.0.0.1, [::1], or localhost) with an explicit port, without credentials, a query, or a fragment.",
        ));
    }
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    let valid_port = |port: &str| -> bool {
        !port.is_empty()
            && port.chars().count() <= 5
            && port.bytes().all(|byte| byte.is_ascii_digit())
            && !(port.chars().count() > 1 && port.starts_with('0'))
            && port
                .parse::<u32>()
                .is_ok_and(|value| (1..=65535).contains(&value))
    };
    let authority_ok = if let Some(inner) = authority.strip_prefix('[') {
        match inner.split_once(']') {
            Some((host, tail)) => {
                host.eq_ignore_ascii_case("::1") && tail.strip_prefix(':').is_some_and(valid_port)
            }
            None => false,
        }
    } else {
        match authority.split_once(':') {
            Some((host, port)) => {
                (host == "127.0.0.1" || host.eq_ignore_ascii_case("localhost")) && valid_port(port)
            }
            None => false,
        }
    };
    if !authority_ok {
        return Err(validation(
            "AI_URL_INVALID",
            "Use a loopback HTTP address (127.0.0.1, [::1], or localhost) with an explicit port, without credentials, a query, or a fragment.",
        ));
    }
    let path = path.trim_end_matches('/');
    if path
        .split('/')
        .any(|segment| segment == "." || segment == "..")
        || path.to_ascii_lowercase().contains("%2e")
    {
        return Err(validation(
            "AI_URL_INVALID",
            "Use a loopback HTTP address (127.0.0.1, [::1], or localhost) with an explicit port, without credentials, a query, or a fragment.",
        ));
    }
    for suffix in ["chat/completions", "responses", "messages", "models"] {
        if path == suffix || path.ends_with(&format!("/{suffix}")) {
            return Err(validation(
                "AI_BASE_URL_REQUIRED",
                "Enter the base URL, such as http://127.0.0.1:11434/v1, without /chat/completions or /models.",
            ));
        }
    }
    let authority = authority.to_ascii_lowercase();
    if path.is_empty() {
        Ok(format!("http://{authority}"))
    } else {
        Ok(format!("http://{authority}/{path}"))
    }
}

/// The retained model/protocol decision surface. The full model catalogue is a
/// separate bounded follow-up; this contract accepts any non-empty model for
/// Custom API and applies the preset's protocol family.
pub fn supported_model_protocol(base_url: &str, model: &str) -> Option<AiProtocol> {
    let model = model.trim();
    if model.is_empty()
        || model.encode_utf16().count() > MAX_MODEL_UNITS
        || credential_shaped(base_url)
        || credential_shaped(model)
    {
        return None;
    }
    match ProviderPreset::for_url(base_url) {
        ProviderPreset::Custom | ProviderPreset::Local => Some(AiProtocol::ChatCompletions),
        ProviderPreset::OpencodeGo => Some(AiProtocol::Messages),
        ProviderPreset::OpencodeZen => Some(AiProtocol::ChatCompletions),
    }
}

pub fn unsupported_model() -> BusinessError {
    validation(
        "AI_MODEL_UNSUPPORTED",
        "This model is not supported yet. Choose another model.",
    )
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiConnectionInput {
    pub expected_version: i64,
    pub name: String,
    pub base_url: String,
    pub auth_mode: AuthMode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    pub remove_key: bool,
    pub provider_preset: ProviderPreset,
    pub text_model: String,
    pub image_model: String,
}

impl AiConnectionInput {
    pub fn parse(value: &Value) -> Result<Self, BusinessError> {
        let root = object(value, "AI_REQUEST_INVALID", "Provide an AI connection.")?;
        let expected_version = match root.get("expectedVersion") {
            None | Some(Value::Null) => 0,
            Some(value) => integer(Some(value)).ok_or_else(|| {
                validation("AI_REQUEST_INVALID", "Use the current connection version.")
            })?,
        };
        if expected_version < 0 {
            return Err(validation(
                "AI_REQUEST_INVALID",
                "Use the current connection version.",
            ));
        }
        let name = text(
            root.get("name"),
            "AI_REQUEST_INVALID",
            "Provide an AI connection name.",
        )?
        .trim();
        let name_units = name.encode_utf16().count();
        if !(2..=MAX_NAME_UNITS).contains(&name_units) || credential_shaped(name) {
            return Err(validation(
                "AI_REQUEST_INVALID",
                "Use an AI connection name of 2 to 100 characters.",
            ));
        }
        let provider_preset = match root.get("providerPreset") {
            None | Some(Value::Null) => ProviderPreset::Custom,
            Some(Value::String(value)) => ProviderPreset::parse(value).ok_or_else(|| {
                validation(
                    "AI_REQUEST_INVALID",
                    "Choose a supported AI provider preset.",
                )
            })?,
            _ => {
                return Err(validation(
                    "AI_REQUEST_INVALID",
                    "Choose a supported AI provider preset.",
                ));
            }
        };
        let base_url = text(
            root.get("baseUrl"),
            "AI_REQUEST_INVALID",
            if provider_preset == ProviderPreset::Local {
                "Enter the local provider's HTTP loopback base URL."
            } else {
                "Enter the provider's HTTPS base URL."
            },
        )?;
        let base_url = if provider_preset == ProviderPreset::Local {
            local_base_url(base_url)?
        } else {
            ai_base_url(base_url)?
        };
        let auth_mode = match root.get("authMode") {
            None | Some(Value::Null) => AuthMode::Bearer,
            Some(Value::String(value)) if value == "bearer" => AuthMode::Bearer,
            Some(Value::String(value)) if value == "none" => AuthMode::None,
            _ => {
                return Err(validation(
                    "AI_REQUEST_INVALID",
                    "Choose an AI authentication mode.",
                ));
            }
        };
        let api_key = match root.get("apiKey") {
            None | Some(Value::Null) => None,
            Some(Value::String(value)) if value.chars().count() <= 8000 => Some(value.clone()),
            _ => {
                return Err(validation("AI_REQUEST_INVALID", "Enter a bounded API key."));
            }
        };
        let remove_key = match root.get("removeKey") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(value)) => *value,
            _ => {
                return Err(validation(
                    "AI_REQUEST_INVALID",
                    "Choose whether to remove the stored key.",
                ));
            }
        };
        if let Some(expected) = provider_preset.base_url()
            && expected != base_url
        {
            return Err(validation(
                "AI_PRESET_URL",
                "Use the preset URL or choose Custom API.",
            ));
        }
        let text_model = text(
            root.get("textModel"),
            "AI_REQUEST_INVALID",
            "Choose a text model.",
        )?
        .trim();
        let text_units = text_model.encode_utf16().count();
        if text_units == 0 || text_units > MAX_MODEL_UNITS {
            return Err(validation("AI_REQUEST_INVALID", "Choose a text model."));
        }
        let image_model = match root.get("imageModel") {
            None | Some(Value::Null) => "",
            Some(Value::String(value)) => value.trim(),
            _ => {
                return Err(validation(
                    "AI_REQUEST_INVALID",
                    "Choose a supported image model or none.",
                ));
            }
        };
        if image_model.encode_utf16().count() > MAX_MODEL_UNITS {
            return Err(validation(
                "AI_REQUEST_INVALID",
                "Choose a supported image model or none.",
            ));
        }
        if supported_model_protocol(&base_url, text_model).is_none()
            || (!image_model.is_empty()
                && supported_model_protocol(&base_url, image_model).is_none())
        {
            return Err(unsupported_model());
        }
        Ok(Self {
            expected_version,
            name: name.to_owned(),
            base_url,
            auth_mode,
            api_key: api_key
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty()),
            remove_key,
            provider_preset,
            text_model: text_model.to_owned(),
            image_model: image_model.to_owned(),
        })
    }

    pub fn text_protocol(&self) -> AiProtocol {
        supported_model_protocol(&self.base_url, &self.text_model)
            .unwrap_or(AiProtocol::ChatCompletions)
    }

    pub fn image_protocol(&self) -> AiProtocol {
        if self.image_model.is_empty() {
            AiProtocol::ChatCompletions
        } else {
            supported_model_protocol(&self.base_url, &self.image_model)
                .unwrap_or(AiProtocol::ChatCompletions)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiVersionInput {
    pub expected_version: i64,
}

impl AiVersionInput {
    pub fn parse(value: &Value) -> Result<Self, BusinessError> {
        let root = object(
            value,
            "AI_REQUEST_INVALID",
            "Use the current connection version.",
        )?;
        let expected_version = integer(root.get("expectedVersion")).ok_or_else(|| {
            validation("AI_REQUEST_INVALID", "Use the current connection version.")
        })?;
        if expected_version < 1 {
            return Err(validation(
                "AI_REQUEST_INVALID",
                "Use the current connection version.",
            ));
        }
        Ok(Self { expected_version })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiDisableInput {
    pub expected_version: i64,
    pub disable_uses: bool,
    pub remove: bool,
}

impl AiDisableInput {
    pub fn parse(value: &Value) -> Result<Self, BusinessError> {
        let root = object(
            value,
            "AI_REQUEST_INVALID",
            "Use the current connection version.",
        )?;
        let expected_version = integer(root.get("expectedVersion")).ok_or_else(|| {
            validation("AI_REQUEST_INVALID", "Use the current connection version.")
        })?;
        if expected_version < 1 {
            return Err(validation(
                "AI_REQUEST_INVALID",
                "Use the current connection version.",
            ));
        }
        let disable_uses = match root.get("disableUses") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(value)) => *value,
            _ => {
                return Err(validation(
                    "AI_REQUEST_INVALID",
                    "Choose whether to disable AI uses of this connection.",
                ));
            }
        };
        let remove = match root.get("remove") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(value)) => *value,
            _ => {
                return Err(validation(
                    "AI_REQUEST_INVALID",
                    "Choose whether to delete this connection.",
                ));
            }
        };
        Ok(Self {
            expected_version,
            disable_uses,
            remove,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiSelectionInput {
    pub expected_version: i64,
    pub mode: SelectionMode,
    pub text_connection_id: Option<String>,
    pub image_mode: ImageMode,
    pub image_connection_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub home_ai_name: Option<String>,
}

impl AiSelectionInput {
    pub fn parse(value: &Value) -> Result<Self, BusinessError> {
        let root = object(
            value,
            "AI_REQUEST_INVALID",
            "Choose the Company AI settings.",
        )?;
        let expected_version = integer(root.get("expectedVersion")).ok_or_else(|| {
            validation("AI_REQUEST_INVALID", "Use the current AI settings version.")
        })?;
        if expected_version < 0 {
            return Err(validation(
                "AI_REQUEST_INVALID",
                "Use the current AI settings version.",
            ));
        }
        let mode = SelectionMode::parse(text(
            root.get("mode"),
            "AI_REQUEST_INVALID",
            "Choose an AI selection mode.",
        )?)
        .ok_or_else(|| validation("AI_REQUEST_INVALID", "Choose an AI selection mode."))?;
        let optional = |key: &str| -> Result<Option<String>, BusinessError> {
            match root.get(key) {
                None | Some(Value::Null) => Ok(None),
                Some(Value::String(value)) => {
                    let value = value.trim();
                    if value.is_empty() || credential_shaped(value) {
                        Err(validation(
                            "AI_REQUEST_INVALID",
                            "Choose an active AI connection.",
                        ))
                    } else {
                        Ok(Some(value.to_owned()))
                    }
                }
                _ => Err(validation(
                    "AI_REQUEST_INVALID",
                    "Choose an active AI connection.",
                )),
            }
        };
        let text_connection_id = optional("textConnectionId")?;
        let image_mode = match root.get("imageMode") {
            None | Some(Value::Null) => ImageMode::Default,
            Some(Value::String(value)) => ImageMode::parse(value)
                .ok_or_else(|| validation("AI_REQUEST_INVALID", "Choose an image AI mode."))?,
            _ => {
                return Err(validation("AI_REQUEST_INVALID", "Choose an image AI mode."));
            }
        };
        let image_connection_id = optional("imageConnectionId")?;
        let home_ai_name = match root.get("homeAiName") {
            None | Some(Value::Null) => None,
            Some(Value::String(value)) => {
                let value = value.trim();
                let units = value.encode_utf16().count();
                if units == 0
                    || units > 40
                    || value.contains('@')
                    || value.contains('\r')
                    || value.contains('\n')
                    || credential_shaped(value)
                {
                    return Err(validation(
                        "AI_REQUEST_INVALID",
                        "Use a Home AI name of 1 to 40 characters without @ or line breaks.",
                    ));
                }
                Some(value.to_owned())
            }
            _ => {
                return Err(validation(
                    "AI_REQUEST_INVALID",
                    "Use a Home AI name of 1 to 40 characters without @ or line breaks.",
                ));
            }
        };
        if mode == SelectionMode::Custom && text_connection_id.is_none() {
            return Err(validation(
                "AI_REQUEST_INVALID",
                "Choose an active AI connection.",
            ));
        }
        if image_mode == ImageMode::Custom && image_connection_id.is_none() {
            return Err(validation(
                "AI_REQUEST_INVALID",
                "Choose an active AI connection.",
            ));
        }
        Ok(Self {
            expected_version,
            mode,
            text_connection_id,
            image_mode,
            image_connection_id,
            home_ai_name,
        })
    }
}

fn custom_preset() -> ProviderPreset {
    ProviderPreset::Custom
}

fn is_custom_preset(preset: &ProviderPreset) -> bool {
    *preset == ProviderPreset::Custom
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiDiscoveryInput {
    pub base_url: String,
    #[serde(default = "custom_preset", skip_serializing_if = "is_custom_preset")]
    pub provider_preset: ProviderPreset,
    pub auth_mode: AuthMode,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connection_id: Option<String>,
    pub remove_key: bool,
}

impl AiDiscoveryInput {
    pub fn parse(value: &Value) -> Result<Self, BusinessError> {
        let root = object(value, "AI_REQUEST_INVALID", "Provide a provider URL.")?;
        let provider_preset = match root.get("providerPreset") {
            None | Some(Value::Null) => ProviderPreset::Custom,
            Some(Value::String(value)) => ProviderPreset::parse(value).ok_or_else(|| {
                validation(
                    "AI_REQUEST_INVALID",
                    "Choose a supported AI provider preset.",
                )
            })?,
            _ => {
                return Err(validation(
                    "AI_REQUEST_INVALID",
                    "Choose a supported AI provider preset.",
                ));
            }
        };
        let base_url_text = text(
            root.get("baseUrl"),
            "AI_REQUEST_INVALID",
            if provider_preset == ProviderPreset::Local {
                "Enter the local provider's HTTP loopback base URL."
            } else {
                "Enter the provider's HTTPS base URL."
            },
        )?;
        let base_url = if provider_preset == ProviderPreset::Local {
            local_base_url(base_url_text)?
        } else {
            ai_base_url(base_url_text)?
        };
        let auth_mode = match root.get("authMode") {
            None | Some(Value::Null) => AuthMode::Bearer,
            Some(Value::String(value)) if value == "bearer" => AuthMode::Bearer,
            Some(Value::String(value)) if value == "none" => AuthMode::None,
            _ => {
                return Err(validation(
                    "AI_REQUEST_INVALID",
                    "Choose an AI authentication mode.",
                ));
            }
        };
        let api_key = match root.get("apiKey") {
            None | Some(Value::Null) => None,
            Some(Value::String(value)) if value.chars().count() <= 8000 => {
                Some(value.trim().to_owned()).filter(|value| !value.is_empty())
            }
            _ => {
                return Err(validation("AI_REQUEST_INVALID", "Enter a bounded API key."));
            }
        };
        let connection_id = match root.get("connectionId") {
            None | Some(Value::Null) => None,
            Some(Value::String(value))
                if value.chars().count() <= 180
                    && !value.is_empty()
                    && !credential_shaped(value) =>
            {
                Some(value.clone())
            }
            _ => {
                return Err(validation("AI_REQUEST_INVALID", "Choose an AI connection."));
            }
        };
        let remove_key = match root.get("removeKey") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(value)) => *value,
            _ => {
                return Err(validation(
                    "AI_REQUEST_INVALID",
                    "Choose whether to remove the stored key.",
                ));
            }
        };
        Ok(Self {
            base_url,
            provider_preset,
            auth_mode,
            api_key,
            connection_id,
            remove_key,
        })
    }
}

/// Safe stored connection revision. No credential material is represented.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiRevision {
    pub connection_id: String,
    pub revision: i64,
    pub base_url: String,
    pub auth_mode: AuthMode,
    pub provider_preset: ProviderPreset,
    pub text_protocol: AiProtocol,
    pub image_protocol: AiProtocol,
    pub text_model: String,
    pub image_model: Option<String>,
    pub text_verified: bool,
    pub image_verified: bool,
    pub tested_at: Option<i64>,
    pub test_error: Option<String>,
    pub has_credential: bool,
}

/// Safe connection row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiConnection {
    pub id: String,
    pub company_id: String,
    pub name: String,
    pub version: i64,
    pub draft_revision: i64,
    pub active_revision: Option<i64>,
    pub disabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiSelection {
    pub company_id: String,
    pub version: i64,
    pub mode: SelectionMode,
    pub text_connection_id: Option<String>,
    pub image_connection_id: Option<String>,
    pub image_mode: ImageMode,
    pub home_ai_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiGeneration {
    pub result: Value,
    pub input_tokens: i64,
    pub output_tokens: i64,
}

pub fn credential_unavailable() -> BusinessError {
    BusinessError::new(
        erpx_platform_shared_server::public::FailureKind::Unavailable,
        "AI_CREDENTIAL_STORAGE_UNAVAILABLE",
        "Native AI credential storage is unavailable until the A1 key service is enabled.",
    )
}

pub fn transport_unavailable() -> BusinessError {
    BusinessError::new(
        erpx_platform_shared_server::public::FailureKind::Unavailable,
        "AI_PROVIDER_TRANSPORT_UNAVAILABLE",
        "Native AI provider transport is unavailable until the A1 provider runtime is enabled.",
    )
}

pub fn connection_not_found() -> BusinessError {
    BusinessError::new(
        erpx_platform_shared_server::public::FailureKind::NotFound,
        "AI_CONNECTION_NOT_FOUND",
        "AI connection not found in this company.",
    )
}

pub fn revision_unavailable() -> BusinessError {
    BusinessError::new(
        erpx_platform_shared_server::public::FailureKind::Conflict,
        "AI_REVISION_UNAVAILABLE",
        "This connection has no usable configuration revision.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn code<T: std::fmt::Debug>(result: Result<T, BusinessError>) -> String {
        result.unwrap_err().code.to_owned()
    }

    #[test]
    fn local_validator_accepts_loopback_literals_with_ports() {
        for (input, expected) in [
            ("http://127.0.0.1:11434", "http://127.0.0.1:11434"),
            ("http://127.0.0.1:11434/v1", "http://127.0.0.1:11434/v1"),
            ("http://127.0.0.1:11434/v1/", "http://127.0.0.1:11434/v1"),
            ("http://localhost:1234/v1", "http://localhost:1234/v1"),
            ("http://LOCALHOST:1234/v1", "http://localhost:1234/v1"),
            ("http://[::1]:11434", "http://[::1]:11434"),
            ("http://[::1]:8080/v1/", "http://[::1]:8080/v1"),
            ("  http://127.0.0.1:11434/v1  ", "http://127.0.0.1:11434/v1"),
        ] {
            assert_eq!(local_base_url(input).unwrap(), expected, "{input}");
        }
    }

    #[test]
    fn local_validator_rejects_non_loopback_and_tricks() {
        for input in [
            "https://127.0.0.1:11434/v1",
            "https://api.example.com/v1",
            "http://api.example.com:11434/v1",
            "http://127.0.0.1/v1",
            "http://localhost/v1",
            "http://[::1]/v1",
            "http://0.0.0.0:11434/v1",
            "http://192.168.1.5:11434/v1",
            "http://10.0.0.5:11434/v1",
            "http://172.16.0.5:11434/v1",
            "http://127.0.0.2:11434/v1",
            "http://2130706433:11434/v1",
            "http://[::ffff:127.0.0.1]:11434/v1",
            "http://user:pass@127.0.0.1:11434/v1",
            "http://127.0.0.1@evil.example.com:11434/v1",
            "http://foo.local:11434/v1",
            "http://localhost.:11434/v1",
            "http://sub.localhost:11434/v1",
            "http://127.0.0.1:0/v1",
            "http://127.0.0.1:65536/v1",
            "http://127.0.0.1:/v1",
            "http://127.0.0.1:11434/v1?debug=1",
            "http://127.0.0.1:11434/v1#frag",
            "http://127.0.0.1:11434/../v1",
            "http://127.0.0.1:11434/v1/../v2",
            "http://127.0.0.1:11434/%2e%2e/v1",
            "http://127.0.0.1:11434\\v1",
        ] {
            assert_eq!(code(local_base_url(input)), "AI_URL_INVALID", "{input}");
        }
        assert_eq!(
            code(local_base_url("http://127.0.0.1:11434/v1/chat/completions")),
            "AI_BASE_URL_REQUIRED"
        );
        assert_eq!(
            code(local_base_url("http://127.0.0.1:11434/models")),
            "AI_BASE_URL_REQUIRED"
        );
    }

    #[test]
    fn remote_validator_is_unchanged() {
        assert_eq!(
            ai_base_url("https://api.example.com/v1").unwrap(),
            "https://api.example.com/v1"
        );
        for input in [
            "http://api.example.com/v1",
            "http://127.0.0.1:11434/v1",
            "https://127.0.0.1:11434/v1",
            "https://localhost/v1",
            "https://foo.local/v1",
        ] {
            assert_eq!(code(ai_base_url(input)), "AI_URL_INVALID", "{input}");
        }
    }

    #[test]
    fn connection_parse_routes_local_preset_to_loopback_validator() {
        let local = AiConnectionInput::parse(&json!({
            "name": "Local LLM",
            "baseUrl": "http://127.0.0.1:11434/v1",
            "providerPreset": "local",
            "textModel": "llama3",
        }))
        .unwrap();
        assert_eq!(local.provider_preset, ProviderPreset::Local);
        assert_eq!(local.base_url, "http://127.0.0.1:11434/v1");
        assert_eq!(local.text_protocol(), AiProtocol::ChatCompletions);

        let localhost = AiConnectionInput::parse(&json!({
            "name": "Local LLM",
            "baseUrl": "http://localhost:1234/v1/",
            "providerPreset": "local",
            "textModel": "llama3",
        }))
        .unwrap();
        assert_eq!(localhost.base_url, "http://localhost:1234/v1");

        assert_eq!(
            code(AiConnectionInput::parse(&json!({
                "name": "Local LLM",
                "baseUrl": "https://api.example.com/v1",
                "providerPreset": "local",
                "textModel": "llama3",
            }))),
            "AI_URL_INVALID"
        );
        assert_eq!(
            code(AiConnectionInput::parse(&json!({
                "name": "Local LLM",
                "baseUrl": "http://192.168.1.5:11434/v1",
                "providerPreset": "local",
                "textModel": "llama3",
            }))),
            "AI_URL_INVALID"
        );
        assert_eq!(
            code(AiConnectionInput::parse(&json!({
                "name": "Local LLM",
                "baseUrl": "http://127.0.0.1:11434/v1",
                "providerPreset": "custom",
                "textModel": "llama3",
            }))),
            "AI_URL_INVALID"
        );

        let remote = AiConnectionInput::parse(&json!({
            "name": "Remote API",
            "baseUrl": "https://api.example.com/v1",
            "textModel": "model-1",
        }))
        .unwrap();
        assert_eq!(remote.provider_preset, ProviderPreset::Custom);
        assert_eq!(
            code(AiConnectionInput::parse(&json!({
                "name": "Remote API",
                "baseUrl": "http://api.example.com/v1",
                "textModel": "model-1",
            }))),
            "AI_URL_INVALID"
        );
    }

    #[test]
    fn discovery_parse_routes_local_preset_to_loopback_validator() {
        let local = AiDiscoveryInput::parse(&json!({
            "baseUrl": "http://127.0.0.1:11434/v1",
            "providerPreset": "local",
            "authMode": "none",
        }))
        .unwrap();
        assert_eq!(local.provider_preset, ProviderPreset::Local);
        assert_eq!(local.base_url, "http://127.0.0.1:11434/v1");
        assert_eq!(
            code(AiDiscoveryInput::parse(&json!({
                "baseUrl": "https://api.example.com/v1",
                "providerPreset": "local",
            }))),
            "AI_URL_INVALID"
        );
        assert_eq!(
            code(AiDiscoveryInput::parse(&json!({
                "baseUrl": "http://127.0.0.1:11434/v1",
            }))),
            "AI_URL_INVALID"
        );
        let remote = AiDiscoveryInput::parse(&json!({
            "baseUrl": "https://api.example.com/v1",
        }))
        .unwrap();
        assert_eq!(remote.provider_preset, ProviderPreset::Custom);
    }

    #[test]
    fn credential_shaped_connection_inputs_are_rejected_without_leaking_them() {
        let name = AiConnectionInput::parse(&json!({
            "name": "sk_live_51H7examplevalue918273",
            "baseUrl": "https://api.example.com/v1",
            "textModel": "model-1",
        }))
        .unwrap_err();
        assert_eq!(name.code, "AI_REQUEST_INVALID");
        assert!(!format!("{name:?}").contains("918273"));
        assert_eq!(
            code(AiConnectionInput::parse(&json!({
                "name": "accesskey=latevalue918273",
                "baseUrl": "https://api.example.com/v1",
                "textModel": "model-1",
            }))),
            "AI_REQUEST_INVALID"
        );
        assert_eq!(
            code(AiConnectionInput::parse(&json!({
                "name": "Remote API",
                "baseUrl": "https://api.example.com/v1",
                "textModel": "sk_live_51H7examplevalue918273",
            }))),
            "AI_MODEL_UNSUPPORTED"
        );
        assert_eq!(
            code(AiConnectionInput::parse(&json!({
                "name": "Remote API",
                "baseUrl": "https://api.example.com/v1",
                "textModel": "model-1",
                "imageModel": "Bearer\tlatevalue918273",
            }))),
            "AI_MODEL_UNSUPPORTED"
        );
        assert!(supported_model_protocol(
            "https://api.example.com/v1",
            "secretkey=latevalue918273"
        )
        .is_none());
        assert_eq!(
            code(ai_base_url("https://api.example.com/sk_live_51H7examplevalue918273")),
            "AI_URL_INVALID"
        );
        assert_eq!(
            code(local_base_url(
                "http://127.0.0.1:11434/sk_live_51H7examplevalue918273"
            )),
            "AI_URL_INVALID"
        );
        let byok = AiConnectionInput::parse(&json!({
            "name": "Remote API",
            "baseUrl": "https://api.example.com/v1",
            "apiKey": "sk_live_51H7examplevalue918273",
            "textModel": "model-1",
        }))
        .unwrap();
        assert_eq!(
            byok.api_key.as_deref(),
            Some("sk_live_51H7examplevalue918273")
        );
        assert!(!credential_shaped("sk_live_short"));
        assert!(!credential_shaped("accesskey login help"));
        assert!(AiConnectionInput::parse(&json!({
            "name": "Accesskey login help",
            "baseUrl": "https://api.example.com/v1",
            "textModel": "model-1",
        }))
        .is_ok());
    }

    #[test]
    fn credential_shaped_discovery_and_selection_inputs_are_rejected() {
        let discovery = AiDiscoveryInput::parse(&json!({
            "baseUrl": "https://api.example.com/v1",
            "connectionId": "sk_live_51H7examplevalue918273",
        }))
        .unwrap_err();
        assert_eq!(discovery.code, "AI_REQUEST_INVALID");
        assert!(!format!("{discovery:?}").contains("918273"));
        let discovery_byok = AiDiscoveryInput::parse(&json!({
            "baseUrl": "https://api.example.com/v1",
            "apiKey": "sk_live_51H7examplevalue918273",
        }))
        .unwrap();
        assert_eq!(
            discovery_byok.api_key.as_deref(),
            Some("sk_live_51H7examplevalue918273")
        );
        let selection = AiSelectionInput::parse(&json!({
            "expectedVersion": 1,
            "mode": "custom",
            "textConnectionId": "ai-1",
            "homeAiName": "Bearer\tlatevalue918273",
        }))
        .unwrap_err();
        assert_eq!(selection.code, "AI_REQUEST_INVALID");
        assert!(!format!("{selection:?}").contains("918273"));
        assert_eq!(
            code(AiSelectionInput::parse(&json!({
                "expectedVersion": 1,
                "mode": "custom",
                "textConnectionId": "password: hunter2value918273",
            }))),
            "AI_REQUEST_INVALID"
        );
        assert!(AiSelectionInput::parse(&json!({
            "expectedVersion": 1,
            "mode": "custom",
            "textConnectionId": "ai-1",
            "homeAiName": "Password reset help",
        }))
        .is_ok());
    }

    #[test]
    fn canonical_endpoint_form_binds_credential_reuse_to_same_endpoint() {
        assert_eq!(
            ai_base_url("https://API.Provider.COM/v1/").unwrap(),
            ai_base_url("https://api.provider.com/v1").unwrap()
        );
        assert_ne!(
            ai_base_url("https://api.provider.com/v2").unwrap(),
            ai_base_url("https://api.provider.com/v1").unwrap()
        );
        assert_eq!(
            local_base_url("http://LOCALHOST:11434/v1").unwrap(),
            local_base_url("http://localhost:11434/v1").unwrap()
        );
        assert_ne!(
            local_base_url("http://localhost:11435/v1").unwrap(),
            local_base_url("http://localhost:11434/v1").unwrap()
        );
        for input in [
            "https://api.provider.com/v1/../v2",
            "https://api.provider.com/%2e%2e/v1",
            "https://api.provider.com\\v1",
            "https://api%2eprovider.com/v1",
        ] {
            assert_eq!(code(ai_base_url(input)), "AI_URL_INVALID", "{input}");
        }
    }

    #[test]
    fn selection_requires_approved_connection_ids() {
        assert_eq!(
            code(AiSelectionInput::parse(&json!({
                "expectedVersion": 1,
                "mode": "custom",
            }))),
            "AI_REQUEST_INVALID"
        );
        assert_eq!(
            code(AiSelectionInput::parse(&json!({
                "expectedVersion": 1,
                "mode": "custom",
                "textConnectionId": "   ",
            }))),
            "AI_REQUEST_INVALID"
        );
        assert_eq!(
            code(AiSelectionInput::parse(&json!({
                "expectedVersion": 1,
                "mode": "deployment",
                "imageMode": "custom",
            }))),
            "AI_REQUEST_INVALID"
        );
        assert_eq!(
            code(AiSelectionInput::parse(&json!({
                "expectedVersion": 1,
                "mode": "custom",
                "textConnectionId": "ai-1",
                "imageMode": "custom",
                "imageConnectionId": "",
            }))),
            "AI_REQUEST_INVALID"
        );
        let trimmed = AiSelectionInput::parse(&json!({
            "expectedVersion": 1,
            "mode": "custom",
            "textConnectionId": " ai-1 ",
        }))
        .unwrap();
        assert_eq!(trimmed.text_connection_id.as_deref(), Some("ai-1"));
        assert!(AiSelectionInput::parse(&json!({
            "expectedVersion": 1,
            "mode": "custom",
            "textConnectionId": "ai-1",
            "imageMode": "default",
        }))
        .is_ok());
        assert!(AiSelectionInput::parse(&json!({
            "expectedVersion": 1,
            "mode": "disabled",
        }))
        .is_ok());
        assert!(AiSelectionInput::parse(&json!({
            "expectedVersion": 1,
            "mode": "deployment",
            "imageMode": "custom",
            "imageConnectionId": "ai-2",
        }))
        .is_ok());
    }
}
