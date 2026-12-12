//! Central AI provider transport application, ported from retained
//! `application/transport.ts:17-143`.
//!
//! Ports replace the TS adapter row (`adapters/ai-transport.ts:109`):
//! Cloudflare DoH DNS, the DNS-pinned HTTPS request, and native gateway
//! reserve/finish. The retained Symbol approval hack becomes the typed
//! `gateway_approved` flag: only `generate_provider_json` (after reserve)
//! may pass it; a direct `provider_request` with a gateway scope fails
//! closed with `AI_GATEWAY_REQUIRED`, exactly as retained.
//!
//! Wire-response contract: the adapter returns the already-bounded body
//! (128 KiB success, 4 KiB OpenCode-403 error probe, empty for other
//! non-2xx) as parsed JSON when parseable. This reproduces the retained
//! lazy `json(limit)`/`cancel()` behaviour without streaming in the owner.
use crate::domain::quota::QuotaOutcome;
use crate::domain::transport::{
    AiEndpoint, AiGatewayScope, AiMessage, WirePath, base_url, billable_units, build_body,
    connection_failed, extract_generated, gateway_required, headers_for, host_of, host_unavailable,
    parse_result, private_endpoint, provider_error, public_address, timeout_for,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::collections::BTreeMap;
use std::future::Future;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DnsKind {
    A,
    Aaaa,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DnsAnswer {
    pub status: Option<i64>,
    /// `(record_type, data)`; only 1 (A) and 28 (AAAA) are retained.
    pub answers: Vec<(i64, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WireResponse {
    pub status: u16,
    /// Bounded, parsed body when the adapter could read one.
    pub json: Option<Value>,
}

impl WireResponse {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

pub trait AiTransportPorts {
    type Error: From<BusinessError> + Send;

    fn next_id(&mut self) -> String;

    fn dns(
        &mut self,
        host: &str,
        kind: DnsKind,
    ) -> impl Future<Output = Result<DnsAnswer, Self::Error>> + Send;

    fn request(
        &mut self,
        url: &str,
        addresses: &[String],
        headers: &[(String, String)],
        body: Option<&Value>,
        timeout_ms: i64,
    ) -> impl Future<Output = Result<WireResponse, Self::Error>> + Send;

    fn reserve(
        &mut self,
        scope: &AiGatewayScope,
        provider: &str,
        model: &str,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    fn finish(
        &mut self,
        scope: &AiGatewayScope,
        outcome: QuotaOutcome,
        input_tokens: i64,
        output_tokens: i64,
        units: &BTreeMap<String, i64>,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GeneratedJson {
    pub result: Value,
    pub input_tokens: i64,
    pub output_tokens: i64,
}

async fn resolve_public_host<P: AiTransportPorts>(
    ports: &mut P,
    host: &str,
) -> Result<Vec<String>, P::Error> {
    let mut addresses = Vec::new();
    for kind in [DnsKind::A, DnsKind::Aaaa] {
        let answer = ports.dns(host, kind).await?;
        if answer.status != Some(0) {
            return Err(host_unavailable().into());
        }
        addresses.extend(
            answer
                .answers
                .into_iter()
                .filter(|(ty, _)| *ty == 1 || *ty == 28)
                .map(|(_, data)| data),
        );
    }
    if addresses.is_empty() || addresses.iter().any(|value| !public_address(value)) {
        return Err(private_endpoint().into());
    }
    Ok(addresses)
}

fn provider_message(status: u16, host: &str, json: Option<&Value>) -> BusinessError {
    let opencode_free = status == 403
        && host == "opencode.ai"
        && json
            .and_then(|value| value.get("error"))
            .and_then(|value| value.get("message"))
            .and_then(Value::as_str)
            == Some("OpenCode's free tier can only be used from within OpenCode");
    let message = if opencode_free {
        "OpenCode free models only work inside OpenCode. Choose another provider for free AI in ERPX."
    } else if status == 401 || status == 403 {
        "The provider rejected authentication. Check the API key."
    } else if status == 404 {
        "The provider endpoint or model was not found."
    } else if status == 429 {
        "The provider rate limit or account quota was reached."
    } else {
        "The provider could not complete this request."
    };
    provider_error(message)
}

pub async fn provider_request<P: AiTransportPorts>(
    ports: &mut P,
    endpoint: &AiEndpoint,
    path: WirePath,
    body: Option<&Value>,
    timeout_ms: i64,
) -> Result<Value, P::Error> {
    if endpoint.gateway.is_some() && !endpoint.gateway_approved {
        return Err(gateway_required().into());
    }
    let base = base_url(&endpoint.base_url).map_err(P::Error::from)?;
    let host = host_of(&base).to_owned();
    let addresses = resolve_public_host(ports, &host).await?;
    let next_id = ports.next_id();
    let headers = headers_for(endpoint, path, &next_id);
    let url = format!("{base}/{}", path.as_str());
    let response = ports
        .request(&url, &addresses, &headers, body, timeout_ms)
        .await
        .map_err(|_| P::Error::from(connection_failed()))?;
    if !response.ok() {
        return Err(provider_message(response.status, &host, response.json.as_ref()).into());
    }
    Ok(response.json.unwrap_or(Value::Null))
}

struct CoreOutput {
    result: Value,
    input_tokens: i64,
    output_tokens: i64,
    provider_usage: Value,
}

async fn generate_core<P: AiTransportPorts>(
    ports: &mut P,
    endpoint: &AiEndpoint,
    messages: &[AiMessage],
    max_tokens: i64,
) -> Result<CoreOutput, P::Error> {
    let mut wire = endpoint.clone();
    if wire.gateway.is_some() {
        wire.gateway_approved = true;
    }
    let timeout_ms = timeout_for(endpoint, messages);
    let (path, body) = build_body(endpoint, messages, max_tokens).map_err(P::Error::from)?;
    let envelope = provider_request(ports, &wire, path, Some(&body), timeout_ms).await?;
    let generated =
        extract_generated(endpoint.protocol, &envelope).map_err(P::Error::from)?;
    let result = parse_result(&generated.raw_text).map_err(P::Error::from)?;
    Ok(CoreOutput {
        result,
        input_tokens: generated.input_tokens,
        output_tokens: generated.output_tokens,
        provider_usage: generated.provider_usage,
    })
}

/// Retained `generateProviderJson`: without a gateway scope this is a plain
/// core call. With one, reserve before any provider I/O, finish `succeeded`
/// with billable units on success, and finish `failed` (swallowing only the
/// finish error) on any core failure before rethrowing the original error.
pub async fn generate_provider_json<P: AiTransportPorts>(
    ports: &mut P,
    endpoint: &AiEndpoint,
    messages: &[AiMessage],
    max_tokens: i64,
) -> Result<GeneratedJson, P::Error> {
    let Some(scope) = endpoint.gateway.clone() else {
        let core = generate_core(ports, endpoint, messages, max_tokens).await?;
        return Ok(GeneratedJson {
            result: core.result,
            input_tokens: core.input_tokens,
            output_tokens: core.output_tokens,
        });
    };
    let base = base_url(&endpoint.base_url).map_err(P::Error::from)?;
    let provider = host_of(&base).to_owned();
    ports.reserve(&scope, &provider, &endpoint.model).await?;
    match generate_core(ports, endpoint, messages, max_tokens).await {
        Ok(core) => {
            let units = billable_units(&core.provider_usage);
            ports
                .finish(
                    &scope,
                    QuotaOutcome::Succeeded,
                    core.input_tokens,
                    core.output_tokens,
                    &units,
                )
                .await?;
            Ok(GeneratedJson {
                result: core.result,
                input_tokens: core.input_tokens,
                output_tokens: core.output_tokens,
            })
        }
        Err(error) => {
            let _ = ports
                .finish(&scope, QuotaOutcome::Failed, 0, 0, &BTreeMap::new())
                .await;
            Err(error)
        }
    }
}
