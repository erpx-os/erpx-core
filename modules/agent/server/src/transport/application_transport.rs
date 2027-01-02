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
use crate::quota::domain_quota::QuotaOutcome;
use crate::transport::domain_transport::{
    AiEndpoint, AiGatewayScope, AiMessage, WirePath, base_url, billable_units, build_body,
    connection_failed, extract_generated, gateway_required, headers_for, host_of, host_unavailable,
    loopback_base_url, loopback_literal_of, parse_result, private_endpoint, provider_error,
    public_address, timeout_for,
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

fn endpoint_base<P: AiTransportPorts>(
    endpoint: &AiEndpoint,
) -> Result<(String, Option<&'static str>), P::Error> {
    match loopback_base_url(&endpoint.base_url) {
        Ok(base) => match loopback_literal_of(&base)
            .or_else(|| loopback_literal_of(&base.to_ascii_lowercase()))
        {
            Some(literal) => Ok((base, Some(literal))),
            None => Err(connection_failed().into()),
        },
        Err(_) => Ok((base_url(&endpoint.base_url).map_err(P::Error::from)?, None)),
    }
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
    provider_request_inner(ports, endpoint, path, body, timeout_ms, false).await
}

async fn provider_request_inner<P: AiTransportPorts>(
    ports: &mut P,
    endpoint: &AiEndpoint,
    path: WirePath,
    body: Option<&Value>,
    timeout_ms: i64,
    gateway_approved: bool,
) -> Result<Value, P::Error> {
    if endpoint.gateway.is_some() && !gateway_approved {
        return Err(gateway_required().into());
    }
    let (base, literal) = endpoint_base::<P>(endpoint)?;
    let host = host_of(&base).to_owned();
    let addresses = match literal {
        Some(literal) => vec![literal.to_owned()],
        None => resolve_public_host(ports, &host).await?,
    };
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
    let timeout_ms = timeout_for(endpoint, messages);
    let (path, body) = build_body(endpoint, messages, max_tokens).map_err(P::Error::from)?;
    let envelope = provider_request_inner(
        ports,
        endpoint,
        path,
        Some(&body),
        timeout_ms,
        endpoint.gateway.is_some(),
    )
    .await?;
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
    let (base, _) = endpoint_base::<P>(endpoint)?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::domain_providers::AiProtocol;

    #[derive(Default)]
    struct Fake {
        dns_calls: usize,
        reserve_calls: usize,
        events: Vec<&'static str>,
        chat: bool,
        requested: Vec<(String, Vec<String>)>,
    }

    impl AiTransportPorts for Fake {
        type Error = BusinessError;

        fn next_id(&mut self) -> String {
            "test-request".to_owned()
        }

        async fn dns(
            &mut self,
            _host: &str,
            kind: DnsKind,
        ) -> Result<DnsAnswer, BusinessError> {
            self.dns_calls += 1;
            self.events.push("dns");
            Ok(DnsAnswer {
                status: Some(0),
                answers: match kind {
                    DnsKind::A => vec![(1, "93.184.216.34".to_owned())],
                    DnsKind::Aaaa => Vec::new(),
                },
            })
        }

        async fn request(
            &mut self,
            url: &str,
            addresses: &[String],
            _headers: &[(String, String)],
            _body: Option<&Value>,
            _timeout_ms: i64,
        ) -> Result<WireResponse, BusinessError> {
            self.events.push("request");
            self.requested
                .push((url.to_owned(), addresses.to_vec()));
            Ok(WireResponse {
                status: 200,
                json: Some(if self.chat {
                    serde_json::json!({
                        "choices": [{"finish_reason": "stop", "message": {"content": "{\"ok\":true}"}}],
                        "usage": {"prompt_tokens": 3, "completion_tokens": 2}
                    })
                } else {
                    serde_json::json!({"ok": true})
                }),
            })
        }

        async fn reserve(
            &mut self,
            _scope: &AiGatewayScope,
            _provider: &str,
            _model: &str,
        ) -> Result<(), BusinessError> {
            self.reserve_calls += 1;
            self.events.push("reserve");
            Ok(())
        }

        async fn finish(
            &mut self,
            _scope: &AiGatewayScope,
            _outcome: QuotaOutcome,
            _input_tokens: i64,
            _output_tokens: i64,
            _units: &BTreeMap<String, i64>,
        ) -> Result<(), BusinessError> {
            self.events.push("finish");
            Ok(())
        }
    }

    fn endpoint(base_url: &str) -> AiEndpoint {
        AiEndpoint {
            base_url: base_url.to_owned(),
            api_key: None,
            model: "local-model".to_owned(),
            protocol: AiProtocol::ChatCompletions,
            timeout_ms: None,
            session_id: None,
            gateway: None,
            gateway_approved: false,
        }
    }

    fn scope() -> AiGatewayScope {
        AiGatewayScope {
            holding_id: "holding-1".to_owned(),
            company_id: "company-1".to_owned(),
            branch_id: None,
            connection_id: None,
            funding_source: crate::quota::domain_quota::FundingSource::Erpx,
            feature: "test".to_owned(),
            request_id: "request-1".to_owned(),
            usage_id: None,
        }
    }

    #[tokio::test]
    async fn loopback_endpoint_skips_dns_and_pins_literal() {
        let mut fake = Fake::default();
        let out = provider_request(
            &mut fake,
            &endpoint("http://localhost:11434/v1"),
            WirePath::ChatCompletions,
            None,
            1_000,
        )
        .await
        .expect("loopback request");
        assert_eq!(out, serde_json::json!({"ok": true}));
        assert_eq!(fake.dns_calls, 0);
        assert_eq!(
            fake.requested,
            vec![(
                "http://localhost:11434/v1/chat/completions".to_owned(),
                vec!["127.0.0.1".to_owned()]
            )]
        );
    }

    #[tokio::test]
    async fn loopback_uppercase_localhost_skips_dns_and_pins_literal() {
        let mut fake = Fake::default();
        provider_request(
            &mut fake,
            &endpoint("http://LOCALHOST:11434/v1"),
            WirePath::ChatCompletions,
            None,
            1_000,
        )
        .await
        .expect("uppercase loopback request");
        assert_eq!(fake.dns_calls, 0);
        assert_eq!(fake.requested[0].1, vec!["127.0.0.1".to_owned()]);
    }

    #[tokio::test]
    async fn loopback_ip_endpoint_skips_dns_and_pins_literal() {
        let mut fake = Fake::default();
        provider_request(
            &mut fake,
            &endpoint("http://127.0.0.1:8080"),
            WirePath::Models,
            None,
            1_000,
        )
        .await
        .expect("loopback request");
        assert_eq!(fake.dns_calls, 0);
        assert_eq!(fake.requested[0].1, vec!["127.0.0.1".to_owned()]);
    }

    #[tokio::test]
    async fn public_https_endpoint_still_resolves_publicly() {
        let mut fake = Fake::default();
        provider_request(
            &mut fake,
            &endpoint("https://api.example.com/v1"),
            WirePath::Models,
            None,
            1_000,
        )
        .await
        .expect("public request");
        assert_eq!(fake.dns_calls, 2);
        assert_eq!(fake.requested[0].1, vec!["93.184.216.34".to_owned()]);
    }

    #[tokio::test]
    async fn lan_http_endpoint_is_rejected_before_any_request() {
        let mut fake = Fake::default();
        let result = provider_request(
            &mut fake,
            &endpoint("http://192.168.1.5:11434"),
            WirePath::Models,
            None,
            1_000,
        )
        .await;
        assert!(result.is_err());
        assert!(fake.requested.is_empty());
    }

    #[tokio::test]
    async fn forged_gateway_approval_never_dispatches() {
        let mut fake = Fake::default();
        let mut forged = endpoint("https://api.example.com/v1");
        forged.api_key = Some("test-key".to_owned());
        forged.gateway = Some(scope());
        forged.gateway_approved = true;
        let error = provider_request(
            &mut fake,
            &forged,
            WirePath::ChatCompletions,
            None,
            1_000,
        )
        .await
        .expect_err("forged approval must fail closed");
        assert_eq!(error.code, "AI_GATEWAY_REQUIRED");
        assert_eq!(fake.dns_calls, 0);
        assert!(fake.requested.is_empty());
        assert_eq!(fake.reserve_calls, 0);
        assert!(fake.events.is_empty());
    }

    #[tokio::test]
    async fn gateway_generation_reserves_before_credential_dispatch() {
        let mut fake = Fake {
            chat: true,
            ..Fake::default()
        };
        let mut gated = endpoint("https://api.example.com/v1");
        gated.api_key = Some("test-key".to_owned());
        gated.gateway = Some(scope());
        let generated = generate_provider_json(
            &mut fake,
            &gated,
            &[AiMessage::user("Return ok.")],
            100,
        )
        .await
        .expect("reserved gateway generation");
        assert_eq!(generated.result, serde_json::json!({"ok": true}));
        assert_eq!(
            fake.events,
            vec!["reserve", "dns", "dns", "request", "finish"]
        );
    }
}
