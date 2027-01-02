//! AI provider transport facts and wire shaping, ported from the retained
//! TypeScript `domain/transport.ts` + `application/transport.ts` pure parts.
//!
//! No IO lives here: DNS, the pinned HTTPS request and gateway reserve/finish
//! are application ports. The API key is held only to build the outbound
//! header; it is never serialized, logged or placed in an error.
use crate::providers::domain_providers::{AiProtocol, ai_base_url, local_base_url};
use crate::quota::domain_quota::FundingSource;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fmt;

pub fn host_unavailable() -> BusinessError {
    BusinessError::invalid(
        "AI_HOST_UNAVAILABLE",
        "The provider hostname does not resolve publicly.",
    )
}
pub fn private_endpoint() -> BusinessError {
    BusinessError::invalid(
        "AI_PRIVATE_ENDPOINT",
        "AI connections must resolve exclusively to public addresses.",
    )
}
pub fn gateway_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "AI_GATEWAY_REQUIRED",
        "This AI request must pass through the ERPX gateway.",
    )
}
pub fn connection_failed() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "AI_CONNECTION_FAILED",
        "The provider timed out, redirected, or could not be reached.",
    )
}
pub fn provider_error(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, "AI_PROVIDER_ERROR", message)
}
pub fn incomplete() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "AI_INCOMPLETE",
        "The provider did not finish a usable response. Retry or continue manually.",
    )
}
pub fn invalid_output() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "AI_INVALID_OUTPUT",
        "The model did not produce the required JSON object.",
    )
}
pub fn image_invalid() -> BusinessError {
    BusinessError::invalid("AI_IMAGE_INVALID", "Use a supported base64 image.")
}

/// Retained `aiBaseUrl` validation (already ported for provider settings).
pub fn base_url(value: &str) -> Result<String, BusinessError> {
    ai_base_url(value)
}

/// Hostname of a validated base URL, for DNS pinning and gateway `provider`.
pub fn host_of(base: &str) -> &str {
    base.split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(base)
        .split('/')
        .next()
        .unwrap_or_default()
}

pub fn loopback_base_url(value: &str) -> Result<String, BusinessError> {
    local_base_url(value)
}

pub fn loopback_literal_of(base: &str) -> Option<&'static str> {
    fn valid_port(port: &str) -> bool {
        !port.is_empty()
            && port.chars().count() <= 5
            && port.bytes().all(|byte| byte.is_ascii_digit())
            && !(port.chars().count() > 1 && port.starts_with('0'))
            && port
                .parse::<u32>()
                .is_ok_and(|value| (1..=65535).contains(&value))
    }
    let host = host_of(base);
    if host.is_empty()
        || host.contains('@')
        || host.bytes().any(|byte| matches!(byte, b'?' | b'#' | b'\\' | b' '))
        || host.chars().any(char::is_control)
    {
        return None;
    }
    if let Some(rest) = host.strip_prefix('[') {
        let (inner, tail) = rest.split_once(']')?;
        if !tail.is_empty() && !tail.strip_prefix(':').is_some_and(valid_port) {
            return None;
        }
        return if inner.eq_ignore_ascii_case("::1") {
            Some("::1")
        } else {
            None
        };
    }
    let (name, port) = match host.split_once(':') {
        Some((name, port)) => (name, Some(port)),
        None => (host, None),
    };
    if port.is_some_and(|value| !valid_port(value)) {
        return None;
    }
    if name == "127.0.0.1" || name.eq_ignore_ascii_case("localhost") {
        Some("127.0.0.1")
    } else {
        None
    }
}

/// Mirrors the retained public-unicast predicate, including its special-purpose
/// exclusions. Input is one textual IP from a DNS answer.
pub fn public_address(address: &str) -> bool {
    if address.contains(':') {
        let inner = address
            .strip_prefix('[')
            .and_then(|value| value.strip_suffix(']'))
            .unwrap_or(address);
        let mut parts = inner.split(':');
        let parse = |part: &str| i64::from_str_radix(if part.is_empty() { "0" } else { part }, 16).unwrap_or(-1);
        let (Some(first), Some(second)) = (parts.next().map(parse), parts.next().map(parse)) else {
            return false;
        };
        if first < 0 || second < 0 {
            return false;
        }
        // `::1`-style compressed forms split to empty first parts in TS parseInt
        // terms as 0, so they fail the range check below exactly as retained.
        return (0x2000..=0x3fff).contains(&first)
            && first != 0x2002
            && !(first == 0x2001 && (second < 0x200 || second == 0xdb8))
            && !(first == 0x3fff && second < 0x1000);
    }
    let parts: Vec<&str> = address.split('.').collect();
    if parts.len() != 4 {
        return false;
    }
    let mut nums = [0_i64; 4];
    for (slot, part) in nums.iter_mut().zip(&parts) {
        match part.parse::<i64>() {
            Ok(value) if (0..=255).contains(&value) && value.to_string() == *part => *slot = value,
            _ => return false,
        }
    }
    let (a, b, c) = (nums[0], nums[1], nums[2]);
    a != 0
        && a != 10
        && a != 127
        && a < 224
        && !(a == 100 && (64..=127).contains(&b))
        && !(a == 169 && b == 254)
        && !(a == 172 && (16..=31).contains(&b))
        && !(a == 192 && (b == 168 || b == 0 || b == 2))
        && !(a == 198 && (b == 18 || b == 19 || (b == 51 && c == 100)))
        && !(a == 203 && b == 0 && c == 113)
}

pub fn tokens(value: Option<&Value>) -> i64 {
    match value.and_then(Value::as_i64) {
        Some(value) if value >= 0 => value,
        _ => 0,
    }
}

/// Retained `billableUnits`: bounded flattening of provider usage facts.
pub fn billable_units(value: &Value) -> BTreeMap<String, i64> {
    fn visit(node: &Value, prefix: &str, depth: usize, out: &mut BTreeMap<String, i64>) {
        if out.len() >= 48 || depth > 3 {
            return;
        }
        let Some(map) = node.as_object() else { return };
        for (key, item) in map {
            if out.len() >= 48 {
                return;
            }
            let valid = !key.is_empty()
                && key.chars().count() <= 61
                && key.as_bytes()[0].is_ascii_alphabetic()
                && key.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_');
            if !valid {
                continue;
            }
            let path = if prefix.is_empty() {
                key.clone()
            } else {
                format!("{prefix}.{key}")
            };
            match item {
                Value::Number(number) => {
                    if let Some(value) = number.as_i64().filter(|value| *value >= 0) {
                        out.insert(path, value);
                    }
                }
                Value::Object(_) => visit(item, &path, depth + 1, out),
                _ => {}
            }
        }
    }
    let mut out = BTreeMap::new();
    visit(value, "", 0, &mut out);
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AiRole {
    System,
    User,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AiContentPart {
    Text(String),
    ImageUrl(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiMessage {
    pub role: AiRole,
    pub content: AiMessageContent,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AiMessageContent {
    Text(String),
    Parts(Vec<AiContentPart>),
}

impl AiMessage {
    pub fn system(content: impl Into<String>) -> Self {
        Self { role: AiRole::System, content: AiMessageContent::Text(content.into()) }
    }
    pub fn user(content: impl Into<String>) -> Self {
        Self { role: AiRole::User, content: AiMessageContent::Text(content.into()) }
    }
    pub fn user_parts(parts: Vec<AiContentPart>) -> Self {
        Self { role: AiRole::User, content: AiMessageContent::Parts(parts) }
    }
    fn has_image(&self) -> bool {
        matches!(&self.content, AiMessageContent::Parts(parts) if parts.iter().any(|part| matches!(part, AiContentPart::ImageUrl(_))))
    }
}

/// Billing scope attached by `withAiGatewayScope` at the drain call site.
/// Mirrors retained `AiGatewayFacts`; `usage_id` defaults to `request_id`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiGatewayScope {
    pub holding_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub connection_id: Option<String>,
    pub funding_source: FundingSource,
    pub feature: String,
    pub request_id: String,
    pub usage_id: Option<String>,
}

impl AiGatewayScope {
    pub fn usage_id(&self) -> &str {
        self.usage_id.as_deref().unwrap_or(&self.request_id)
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct AiEndpoint {
    pub base_url: String,
    pub api_key: Option<String>,
    pub model: String,
    pub protocol: AiProtocol,
    pub timeout_ms: Option<i64>,
    pub session_id: Option<String>,
    pub gateway: Option<AiGatewayScope>,
    /// Set only by the generation core after a successful gateway reserve.
    /// Never serialized; direct `provider_request` calls stay gated.
    pub gateway_approved: bool,
}

impl fmt::Debug for AiEndpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AiEndpoint")
            .field("base_url", &self.base_url)
            .field("api_key", &self.api_key.as_ref().map(|_| "<redacted>"))
            .field("model", &self.model)
            .field("protocol", &self.protocol)
            .field("timeout_ms", &self.timeout_ms)
            .field("session_id", &self.session_id)
            .field("gateway", &self.gateway)
            .field("gateway_approved", &self.gateway_approved)
            .finish()
    }
}

impl AiEndpoint {
    pub fn new(base_url: impl Into<String>, model: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into(),
            api_key: None,
            model: model.into(),
            protocol: AiProtocol::ChatCompletions,
            timeout_ms: None,
            session_id: None,
            gateway: None,
            gateway_approved: false,
        }
    }
    pub fn with_gateway(mut self, scope: AiGatewayScope) -> Self {
        self.gateway = Some(scope);
        self
    }
    fn has_image(&self, messages: &[AiMessage]) -> bool {
        messages.iter().any(AiMessage::has_image)
    }
}

/// Retained clamp: explicit timeout wins (clamped 5s..=120s), then 90s when
/// any message part is an image, else 25s.
pub fn timeout_for(endpoint: &AiEndpoint, messages: &[AiMessage]) -> i64 {
    if let Some(timeout) = endpoint.timeout_ms {
        return timeout.clamp(5_000, 120_000);
    }
    if endpoint.has_image(messages) { 90_000 } else { 25_000 }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WirePath {
    Models,
    ChatCompletions,
    Responses,
    Messages,
}

impl WirePath {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Models => "models",
            Self::ChatCompletions => "chat/completions",
            Self::Responses => "responses",
            Self::Messages => "messages",
        }
    }
}

/// Outbound headers. The OpenCode session header is inference-only (never
/// `models`), exactly as retained.
pub fn headers_for(
    endpoint: &AiEndpoint,
    path: WirePath,
    next_id: &str,
) -> Vec<(String, String)> {
    let base = base_url(&endpoint.base_url).unwrap_or_default();
    let host = host_of(&base);
    let mut headers = vec![
        ("Content-Type".to_owned(), "application/json".to_owned()),
        ("User-Agent".to_owned(), "ERPX/0.1".to_owned()),
    ];
    if host == "opencode.ai" && path != WirePath::Models {
        headers.push((
            "x-opencode-session".to_owned(),
            endpoint.session_id.clone().unwrap_or_else(|| next_id.to_owned()),
        ));
    }
    if path == WirePath::Messages {
        headers.push(("anthropic-version".to_owned(), "2023-06-01".to_owned()));
    }
    if let Some(key) = &endpoint.api_key {
        if path == WirePath::Messages {
            headers.push(("x-api-key".to_owned(), key.clone()));
        } else {
            headers.push(("Authorization".to_owned(), format!("Bearer {key}")));
        }
    }
    headers
}

fn messages_image_data(url: &str) -> Option<(&'static str, &str)> {
    let rest = url.strip_prefix("data:")?;
    let (media, data) = rest.split_once(";base64,")?;
    let media = match media {
        "image/png" => "image/png",
        "image/jpeg" => "image/jpeg",
        "image/gif" => "image/gif",
        "image/webp" => "image/webp",
        _ => return None,
    };
    if data.is_empty()
        || !data.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/' || b == b'=')
    {
        return None;
    }
    Some((media, data))
}

/// Build the exact retained wire body for one protocol. `messages` protocol
/// rejects unsupported embedded `data:` images with `AI_IMAGE_INVALID`.
pub fn build_body(
    endpoint: &AiEndpoint,
    messages: &[AiMessage],
    max_tokens: i64,
) -> Result<(WirePath, Value), BusinessError> {
    match endpoint.protocol {
        AiProtocol::Responses => {
            let input: Vec<Value> = messages
                .iter()
                .map(|message| {
                    let content = match &message.content {
                        AiMessageContent::Text(text) => Value::String(text.clone()),
                        AiMessageContent::Parts(parts) => Value::Array(
                            parts
                                .iter()
                                .map(|part| match part {
                                    AiContentPart::Text(text) => {
                                        json!({"type": "input_text", "text": text})
                                    }
                                    AiContentPart::ImageUrl(url) => json!({
                                        "type": "input_image", "image_url": url, "detail": "auto"
                                    }),
                                })
                                .collect(),
                        ),
                    };
                    json!({
                        "role": if message.role == AiRole::System { "system" } else { "user" },
                        "content": content,
                    })
                })
                .collect();
            Ok((
                WirePath::Responses,
                json!({
                    "model": endpoint.model,
                    "input": input,
                    "text": {"format": {"type": "json_object"}},
                    "max_output_tokens": max_tokens,
                    "store": false,
                }),
            ))
        }
        AiProtocol::Messages => {
            fn parts(content: &AiMessageContent) -> Result<Vec<Value>, BusinessError> {
                match content {
                    AiMessageContent::Text(text) => Ok(vec![json!({"type": "text", "text": text})]),
                    AiMessageContent::Parts(parts) => parts
                        .iter()
                        .map(|part| match part {
                            AiContentPart::Text(text) => {
                                Ok(json!({"type": "text", "text": text}))
                            }
                            AiContentPart::ImageUrl(url) => {
                                if url.starts_with("data:") {
                                    match messages_image_data(url) {
                                        Some((media, data)) => Ok(json!({
                                            "type": "image",
                                            "source": {"type": "base64", "media_type": media, "data": data},
                                        })),
                                        None => Err(image_invalid()),
                                    }
                                } else {
                                    Ok(json!({
                                        "type": "image",
                                        "source": {"type": "url", "url": url},
                                    }))
                                }
                            }
                        })
                        .collect(),
                }
            }
            let mut system: Vec<Value> = messages
                .iter()
                .filter(|message| message.role == AiRole::System)
                .flat_map(|message| parts(&message.content).unwrap_or_default())
                .collect();
            // Retained code validates every part while building; surface the
            // image error before any other part is used.
            for message in messages {
                parts(&message.content)?;
            }
            system.push(json!({
                "type": "text",
                "text": "Return only a valid JSON object, without Markdown fences.",
            }));
            let rest: Vec<Value> = messages
                .iter()
                .filter(|message| message.role != AiRole::System)
                .map(|message| {
                    Ok(json!({
                        "role": "user",
                        "content": Value::Array(parts(&message.content)?),
                    }))
                })
                .collect::<Result<Vec<_>, BusinessError>>()?;
            Ok((
                WirePath::Messages,
                json!({
                    "model": endpoint.model,
                    "max_tokens": max_tokens,
                    "system": system,
                    "messages": rest,
                }),
            ))
        }
        AiProtocol::ChatCompletions => {
            let wire_messages: Vec<Value> = messages
                .iter()
                .map(|message| {
                    let content = match &message.content {
                        AiMessageContent::Text(text) => Value::String(text.clone()),
                        AiMessageContent::Parts(parts) => Value::Array(
                            parts
                                .iter()
                                .map(|part| match part {
                                    AiContentPart::Text(text) => {
                                        json!({"type": "text", "text": text})
                                    }
                                    AiContentPart::ImageUrl(url) => {
                                        json!({"type": "image_url", "image_url": {"url": url}})
                                    }
                                })
                                .collect(),
                        ),
                    };
                    json!({
                        "role": if message.role == AiRole::System { "system" } else { "user" },
                        "content": content,
                    })
                })
                .collect();
            Ok((
                WirePath::ChatCompletions,
                json!({
                    "model": endpoint.model,
                    "messages": wire_messages,
                    "response_format": {"type": "json_object"},
                    "max_tokens": max_tokens,
                }),
            ))
        }
    }
}

pub struct Generated {
    pub raw_text: String,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub provider_usage: Value,
}

/// Validate one protocol envelope exactly as retained; any shape drift is
/// `AI_INCOMPLETE` (never a partial result).
pub fn extract_generated(protocol: AiProtocol, value: &Value) -> Result<Generated, BusinessError> {
    let usage = value.get("usage").cloned().unwrap_or(Value::Null);
    match protocol {
        AiProtocol::Responses => {
            let bad = value.get("status").and_then(Value::as_str) != Some("completed")
                || !value.get("error").is_none_or(Value::is_null)
                || !value.get("incomplete_details").is_none_or(Value::is_null)
                || !value.get("output").is_some_and(Value::is_array);
            if bad {
                return Err(incomplete());
            }
            let output = value["output"].as_array().expect("checked");
            let messages: Vec<&Value> = output
                .iter()
                .filter(|item| item.get("type").and_then(Value::as_str) == Some("message"))
                .collect();
            if messages.is_empty() {
                return Err(incomplete());
            }
            let mut raw = String::new();
            for message in &messages {
                if message.get("status").and_then(Value::as_str) != Some("completed") {
                    return Err(incomplete());
                }
                let Some(content) = message.get("content").and_then(Value::as_array) else {
                    return Err(incomplete());
                };
                for part in content {
                    if part.get("type").and_then(Value::as_str) != Some("output_text") {
                        return Err(incomplete());
                    }
                    match part.get("text").and_then(Value::as_str) {
                        Some(text) => raw.push_str(text),
                        None => return Err(incomplete()),
                    }
                }
            }
            Ok(Generated {
                raw_text: raw,
                input_tokens: tokens(usage.get("input_tokens")),
                output_tokens: tokens(usage.get("output_tokens")),
                provider_usage: usage,
            })
        }
        AiProtocol::Messages => {
            if value.get("stop_reason").and_then(Value::as_str) != Some("end_turn") {
                return Err(incomplete());
            }
            let Some(content) = value.get("content").and_then(Value::as_array) else {
                return Err(incomplete());
            };
            if !content.iter().any(|part| part.get("type").and_then(Value::as_str) == Some("text")) {
                return Err(incomplete());
            }
            let mut raw = String::new();
            for part in content {
                match part.get("type").and_then(Value::as_str) {
                    Some("text") => match part.get("text").and_then(Value::as_str) {
                        Some(text) => raw.push_str(text),
                        None => return Err(incomplete()),
                    },
                    Some("thinking") | Some("redacted_thinking") => {}
                    _ => return Err(incomplete()),
                }
            }
            let input = tokens(usage.get("input_tokens"))
                + tokens(usage.get("cache_creation_input_tokens"))
                + tokens(usage.get("cache_read_input_tokens"));
            Ok(Generated {
                raw_text: raw,
                input_tokens: input,
                output_tokens: tokens(usage.get("output_tokens")),
                provider_usage: usage,
            })
        }
        AiProtocol::ChatCompletions => {
            let Some(choice) = value
                .get("choices")
                .and_then(Value::as_array)
                .and_then(|choices| choices.first())
            else {
                return Err(incomplete());
            };
            let message = choice.get("message");
            if choice.get("finish_reason").and_then(Value::as_str) != Some("stop")
                || message.is_none_or(|value| !value.get("refusal").is_none_or(Value::is_null))
            {
                return Err(incomplete());
            }
            let Some(text) = message
                .and_then(|value| value.get("content"))
                .and_then(Value::as_str)
            else {
                return Err(incomplete());
            };
            Ok(Generated {
                raw_text: text.to_owned(),
                input_tokens: tokens(usage.get("prompt_tokens")),
                output_tokens: tokens(usage.get("completion_tokens")),
                provider_usage: usage,
            })
        }
    }
}

/// Parse the model text as one JSON object; arrays and scalars are rejected.
pub fn parse_result(raw_text: &str) -> Result<Value, BusinessError> {
    match serde_json::from_str::<Value>(raw_text) {
        Ok(value @ Value::Object(_)) => Ok(value),
        _ => Err(invalid_output()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_literal_aligns_with_local_validator() {
        for (input, expected) in [
            ("http://127.0.0.1:11434/v1", Some("127.0.0.1")),
            ("http://localhost:11434/v1", Some("127.0.0.1")),
            ("http://LOCALHOST:11434/v1", Some("127.0.0.1")),
            ("http://LocalHost:11434/v1", Some("127.0.0.1")),
            ("LOCALHOST:11434", Some("127.0.0.1")),
            ("http://[::1]:11434/v1", Some("::1")),
        ] {
            assert_eq!(loopback_literal_of(input), expected, "{input}");
        }
        for input in [
            "http://LOCALHOST.evil.example:11434/v1",
            "http://localhost.:11434/v1",
            "http://sub.localhost:11434/v1",
            "http://127.0.0.2:11434/v1",
            "http://[::ffff:127.0.0.1]:11434/v1",
            "http://user:pass@127.0.0.1:11434/v1",
            "http://127.0.0.1:11434@evil.example.com/v1",
            "http://[::1]@evil.example.com:11434/v1",
            "http://[::1]:11434@evil.example.com/v1",
            "http://localhost:0/v1",
            "http://localhost:65536/v1",
            "http://localhost:abc/v1",
            "https://api.example.com/v1",
        ] {
            assert_eq!(loopback_literal_of(input), None, "{input}");
        }
    }

    #[test]
    fn loopback_recognition_keeps_https_enforcement_external() {
        assert_eq!(
            loopback_literal_of("https://localhost:11434/v1"),
            Some("127.0.0.1")
        );
        assert!(base_url("https://localhost:11434/v1").is_err());
        assert!(loopback_base_url("http://LOCALHOST:11434/v1").is_ok());
    }
}

