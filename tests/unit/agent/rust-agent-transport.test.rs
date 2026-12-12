#![allow(clippy::field_reassign_with_default)]
//! Native AI transport decisions. Ports are faked; cases mirror the retained
//! TS oracle (`ai-protocols.test.ts`, `ai-gateway.test.ts` transport parts):
//! three wire protocols, image shaping, incomplete/invalid rejection, the
//! OpenCode session header, DNS-public enforcement and gateway reserve/finish.
use erpx_agent_server::public::transport::*;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Value, json};
use std::collections::BTreeMap;

struct Fake {
    dns_answers: Vec<(i64, String)>,
    dns_status: i64,
    response: WireResponse,
    calls: Vec<String>,
    last_url: String,
    last_headers: Vec<(String, String)>,
    last_body: Option<Value>,
    last_timeout: i64,
    finishes: Vec<(bool, i64, i64, BTreeMap<String, i64>)>,
}

impl Default for Fake {
    fn default() -> Self {
        Self {
            dns_answers: vec![(1, "8.8.8.8".into())],
            dns_status: 0,
            response: WireResponse { status: 200, json: Some(json!({})) },
            calls: Vec::new(),
            last_url: String::new(),
            last_headers: Vec::new(),
            last_body: None,
            last_timeout: 0,
            finishes: Vec::new(),
        }
    }
}

impl AiTransportPorts for Fake {
    type Error = BusinessError;

    fn next_id(&mut self) -> String {
        "uuid-1".into()
    }

    async fn dns(&mut self, _: &str, _: DnsKind) -> Result<DnsAnswer, BusinessError> {
        Ok(DnsAnswer { status: Some(self.dns_status), answers: self.dns_answers.clone() })
    }

    async fn request(
        &mut self,
        url: &str,
        _: &[String],
        headers: &[(String, String)],
        body: Option<&Value>,
        timeout_ms: i64,
    ) -> Result<WireResponse, BusinessError> {
        self.calls.push("request".into());
        self.last_url = url.into();
        self.last_headers = headers.to_vec();
        self.last_body = body.cloned();
        self.last_timeout = timeout_ms;
        Ok(self.response.clone())
    }

    async fn reserve(
        &mut self,
        _: &AiGatewayScope,
        provider: &str,
        _: &str,
    ) -> Result<(), BusinessError> {
        self.calls.push(format!("reserve:{provider}"));
        Ok(())
    }

    async fn finish(
        &mut self,
        _: &AiGatewayScope,
        outcome: erpx_agent_server::public::quota::QuotaOutcome,
        input: i64,
        output: i64,
        units: &BTreeMap<String, i64>,
    ) -> Result<(), BusinessError> {
        self.finishes
            .push((outcome == erpx_agent_server::public::quota::QuotaOutcome::Succeeded, input, output, units.clone()));
        Ok(())
    }
}

fn messages() -> Vec<AiMessage> {
    vec![
        AiMessage::system("Return JSON."),
        AiMessage::user_parts(vec![
            AiContentPart::Text("Read image".into()),
            AiContentPart::ImageUrl("data:image/png;base64,YQ==".into()),
        ]),
    ]
}

fn endpoint(protocol: erpx_agent_server::public::providers::AiProtocol) -> AiEndpoint {
    AiEndpoint {
        base_url: "https://opencode.ai/zen/v1".into(),
        api_key: Some("private".into()),
        model: "synthetic".into(),
        protocol,
        ..AiEndpoint::new("https://opencode.ai/zen/v1", "synthetic")
    }
}

#[tokio::test]
async fn chat_completions_normalizes_usage_and_auth() {
    use erpx_agent_server::public::providers::AiProtocol;
    let mut fake = Fake::default();
    fake.response = WireResponse {
        status: 200,
        json: Some(json!({
            "choices": [{"finish_reason": "stop", "message": {"content": "{\"ok\":true}"}}],
            "usage": {"prompt_tokens": 4, "completion_tokens": 2}
        })),
    };
    let out = generate_provider_json(&mut fake, &endpoint(AiProtocol::ChatCompletions), &messages(), 2000)
        .await
        .expect("chat ok");
    assert_eq!(out.result, json!({"ok": true}));
    assert_eq!((out.input_tokens, out.output_tokens), (4, 2));
    assert_eq!(fake.last_timeout, 90_000);
    assert_eq!(fake.last_url, "https://opencode.ai/zen/v1/chat/completions");
    assert!(fake.last_headers.iter().any(|(k, v)| k == "Authorization" && v == "Bearer private"));
}

#[tokio::test]
async fn responses_and_messages_wire_shapes() {
    use erpx_agent_server::public::providers::AiProtocol;
    let mut fake = Fake::default();
    fake.response = WireResponse {
        status: 200,
        json: Some(json!({
            "status": "completed",
            "output": [{"type": "message", "status": "completed",
                "content": [{"type": "output_text", "text": "{\"ok\":true}"}]}],
            "usage": {"input_tokens": 4, "output_tokens": 2}
        })),
    };
    let out = generate_provider_json(&mut fake, &endpoint(AiProtocol::Responses), &messages(), 2000)
        .await
        .expect("responses ok");
    assert_eq!(out.result, json!({"ok": true}));
    let content = &fake.last_body.clone().expect("body")["input"][1]["content"];
    assert_eq!(content[1]["type"], "input_image");

    let mut fake = Fake::default();
    fake.response = WireResponse {
        status: 200,
        json: Some(json!({
            "stop_reason": "end_turn",
            "content": [{"type": "text", "text": "{\"ok\":true}"}],
            "usage": {"input_tokens": 1, "cache_read_input_tokens": 2,
                "cache_creation_input_tokens": 1, "output_tokens": 2}
        })),
    };
    let out = generate_provider_json(&mut fake, &endpoint(AiProtocol::Messages), &messages(), 2000)
        .await
        .expect("messages ok");
    assert_eq!((out.input_tokens, out.output_tokens), (4, 2));
    assert!(fake.last_headers.iter().any(|(k, v)| k == "x-api-key" && v == "private"));
    assert!(fake.last_headers.iter().any(|(k, _)| k == "anthropic-version"));
    let source = &fake.last_body.clone().expect("body")["messages"][0]["content"][1]["source"];
    assert_eq!(source["media_type"], "image/png");
    assert_eq!(source["type"], "base64");
}

#[tokio::test]
async fn incomplete_and_invalid_outputs_are_typed_errors() {
    use erpx_agent_server::public::providers::AiProtocol;
    let mut fake = Fake::default();
    fake.response = WireResponse {
        status: 200,
        json: Some(json!({"choices": [{"finish_reason": "length", "message": {"content": "{}"}}]})),
    };
    let mut ep = endpoint(AiProtocol::ChatCompletions);
    ep.base_url = "https://api.provider.com/v1".into();
    let error = generate_provider_json(&mut fake, &ep, &messages(), 2000)
        .await
        .expect_err("incomplete");
    assert_eq!(error.code, "AI_INCOMPLETE");

    let mut fake = Fake::default();
    fake.response = WireResponse {
        status: 200,
        json: Some(json!({"stop_reason": "end_turn", "content": [{"type": "text", "text": "[]"}]})),
    };
    let error = generate_provider_json(&mut fake, &endpoint(AiProtocol::Messages), &messages(), 2000)
        .await
        .expect_err("invalid");
    assert_eq!(error.code, "AI_INVALID_OUTPUT");
}

#[tokio::test]
async fn opencode_session_only_with_inference_and_stable_id() {
    use erpx_agent_server::public::providers::AiProtocol;
    let mut fake = Fake::default();
    fake.response = WireResponse {
        status: 200,
        json: Some(json!({
            "stop_reason": "end_turn", "content": [{"type": "text", "text": "{\"ok\":true}"}],
            "usage": {"input_tokens": 1, "output_tokens": 1}
        })),
    };
    let mut ep = endpoint(AiProtocol::Messages);
    ep.session_id = Some("stable-workflow-session".into());
    generate_provider_json(&mut fake, &ep, &messages(), 2000).await.expect("ok");
    assert!(fake.last_headers.iter().any(|(k, v)| k == "x-opencode-session" && v == "stable-workflow-session"));
    assert!(fake.last_headers.iter().any(|(k, v)| k == "User-Agent" && v == "ERPX/0.1"));
}

#[tokio::test]
async fn private_dns_answer_fails_closed() {
    use erpx_agent_server::public::providers::AiProtocol;
    let mut fake = Fake::default();
    fake.dns_answers = vec![(1, "10.0.0.1".into())];
    let error = generate_provider_json(&mut fake, &endpoint(AiProtocol::ChatCompletions), &messages(), 2000)
        .await
        .expect_err("private");
    assert_eq!(error.code, "AI_PRIVATE_ENDPOINT");
    assert!(fake.calls.iter().all(|call| call != "request"));
}

#[tokio::test]
async fn gateway_scope_gates_direct_request_and_reserves_generation() {
    use erpx_agent_server::public::providers::AiProtocol;
    use erpx_agent_server::public::quota::FundingSource;
    let scope = AiGatewayScope {
        holding_id: "h1".into(),
        company_id: "c1".into(),
        branch_id: None,
        connection_id: None,
        funding_source: FundingSource::Erpx,
        feature: "test".into(),
        request_id: "req-1".into(),
        usage_id: None,
    };
    let mut ep = endpoint(AiProtocol::ChatCompletions).with_gateway(scope);
    ep.base_url = "https://api.provider.com/v1".into();
    let mut fake = Fake::default();
    let error = provider_request(&mut fake, &ep, WirePath::ChatCompletions, Some(&json!({})), 25_000)
        .await
        .expect_err("gated");
    assert_eq!(error.code, "AI_GATEWAY_REQUIRED");

    fake.response = WireResponse {
        status: 200,
        json: Some(json!({
            "choices": [{"finish_reason": "stop", "message": {"content": "{\"ok\":true}"}}],
            "usage": {"prompt_tokens": 6, "completion_tokens": 2, "audio_seconds": 3}
        })),
    };
    let out = generate_provider_json(&mut fake, &ep, &messages(), 2000).await.expect("gateway ok");
    assert_eq!((out.input_tokens, out.output_tokens), (6, 2));
    assert_eq!(fake.calls.first().map(String::as_str), Some("reserve:api.provider.com"));
    assert_eq!(fake.finishes.len(), 1);
    assert!(fake.finishes[0].0);
    assert_eq!(fake.finishes[0].3.get("audio_seconds"), Some(&3));
}

#[test]
fn credential_seal_open_roundtrip_binds_company_and_provider() {
    use erpx_agent_server::public::credential::{CredentialKeys, open_ai_key, seal_ai_key};
    // 32 zero bytes, standard base64 — the same ring shape as retained tests.
    let keys = CredentialKeys::new(
        "{\"v1\":\"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=\"}",
        None,
    );
    let sealed = seal_ai_key(&keys, "company-1", "conn-1", "private-test-key", [7_u8; 12])
        .expect("seal");
    assert!(!sealed.contains("private-test-key"));
    assert!(sealed.contains("\"keyId\":\"v1\""));
    assert_eq!(
        open_ai_key(&keys, "company-1", "conn-1", &sealed).expect("open"),
        "private-test-key"
    );
    // AAD binds company and provider identity.
    for (company, provider) in [("other", "conn-1"), ("company-1", "other")] {
        let error = open_ai_key(&keys, company, provider, &sealed).expect_err("aad");
        assert_eq!(error.code, "AI_KEY_STORAGE_UNAVAILABLE");
        assert_eq!(error.kind, erpx_platform_shared_server::public::FailureKind::Unavailable);
    }
}

#[test]
fn credential_open_fails_closed_on_ring_nonce_and_tamper_errors() {
    use erpx_agent_server::public::credential::{CredentialKeys, open_ai_key, seal_ai_key};
    let ring = "{\"v1\":\"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=\"}";
    let keys = CredentialKeys::new(ring, Some("v1"));
    let sealed = seal_ai_key(&keys, "c1", "p1", "secret", [1_u8; 12]).expect("seal");

    // Wrong ring key.
    let wrong = CredentialKeys::new(
        "{\"v1\":\"AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE=\"}",
        Some("v1"),
    );
    assert_eq!(
        open_ai_key(&wrong, "c1", "p1", &sealed).expect_err("wrong key").code,
        "AI_KEY_STORAGE_UNAVAILABLE"
    );
    // Unknown key id, malformed JSON, and a 5-byte nonce all fail closed.
    for bad in [
        sealed.replace("\"v1\"", "\"v9\""),
        "not-json".to_owned(),
        "{\"keyId\":\"v1\",\"nonce\":\"AQIDBAU=\",\"ciphertext\":\"AAAA\"}".to_owned(),
    ] {
        assert_eq!(
            open_ai_key(&keys, "c1", "p1", &bad).expect_err("bad sealed").code,
            "AI_KEY_STORAGE_UNAVAILABLE"
        );
    }
    // Short ring key and missing ring fail closed on both directions.
    let short = CredentialKeys::new("{\"v1\":\"AQID\"}", Some("v1"));
    assert_eq!(
        seal_ai_key(&short, "c1", "p1", "secret", [0_u8; 12]).expect_err("short ring").code,
        "AI_KEY_STORAGE_UNAVAILABLE"
    );
    let none = CredentialKeys::unconfigured();
    assert_eq!(
        open_ai_key(&none, "c1", "p1", &sealed).expect_err("no ring").code,
        "AI_KEY_STORAGE_UNAVAILABLE"
    );
    // Random-nonce seals differ and still roundtrip.
    use erpx_agent_server::public::credential::seal_ai_key_random;
    let a = seal_ai_key_random(&keys, "c1", "p1", "secret").expect("random a");
    let b = seal_ai_key_random(&keys, "c1", "p1", "secret").expect("random b");
    assert_ne!(a, b);
    assert_eq!(open_ai_key(&keys, "c1", "p1", &a).expect("open a"), "secret");
}

#[test]
fn public_address_matches_retained_exclusions() {
    assert!(public_address("8.8.8.8"));
    assert!(!public_address("127.0.0.1"));
    assert!(!public_address("169.254.1.1"));
    assert!(!public_address("100.64.0.1"));
    assert!(!public_address("::1"));
    assert!(public_address("2606:4700:4700::1111"));
}
