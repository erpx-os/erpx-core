//! Composition AI transport: implements the agent-owner slice-1
//! `AiTransportPorts` (DNS via Cloudflare DoH, DNS-pinned HTTPS, gateway
//! reserve/finish) for the retained TS `adapters/ai-transport.ts` +
//! `platform/runtime/.../https.ts` behaviour.
//!
//! Pinning: each provider request builds a one-shot reqwest client with
//! `resolve_to_addrs(host, verified)` so TLS SNI/cert validation still
//! name the original hostname while the socket goes to a DoH-verified
//! public address — the Rust equivalent of Node's forced `lookup`.
//! Redirects are never followed, proxies are never used, and bodies are
//! bounded exactly as retained (128 KiB success, 4 KiB OpenCode-403
//! probe, discarded otherwise; 16 KiB for DoH).
//!
//! Reserve/finish run in-process on the Holding-write pool: one
//! transaction fences the Holding lock, the retained policy read and
//! `reservation_allowed`, then the owner `PgCompanyQuota` adapter writes
//! the reservation row. The loopback quota HTTP route stays only for
//! remaining TS callers. No drain binds this transport yet (slice 3).
use erpx_agent_server::public::gateway::{
    AiGatewayPorts, PgAiGateway, billing_month, month_bounds, reservation_allowed,
};
use erpx_agent_server::public::quota::{
    PgCompanyQuota, QuotaFinish, QuotaOutcome as PortsOutcome, QuotaReservation,
    finish_company_quota, reserve_company_quota,
};
use erpx_agent_server::public::transport::{
    AiGatewayScope, AiTransportPorts, DnsAnswer, DnsKind, WireResponse,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub type AiTransportError = PgTransactionError<BusinessError>;

const DNS_BASE: &str = "https://cloudflare-dns.com/dns-query";
const SUCCESS_LIMIT: usize = 128_000;
const PROBE_LIMIT: usize = 4_096;
const DNS_LIMIT: usize = 16_000;

fn business(kind: FailureKind, code: &'static str, message: &'static str) -> AiTransportError {
    BusinessError::new(kind, code, message).into()
}

fn connection_failed() -> AiTransportError {
    business(
        FailureKind::Unavailable,
        "AI_CONNECTION_FAILED",
        "The provider timed out, redirected, or could not be reached.",
    )
}

fn dns_unavailable() -> AiTransportError {
    business(
        FailureKind::Unavailable,
        "AI_DNS_UNAVAILABLE",
        "The provider hostname could not be verified.",
    )
}

fn response_limit() -> AiTransportError {
    business(
        FailureKind::Unavailable,
        "AI_RESPONSE_LIMIT",
        "The provider response exceeded the supported size.",
    )
}

fn invalid_response() -> AiTransportError {
    business(
        FailureKind::Unavailable,
        "AI_INVALID_RESPONSE",
        "The provider did not return valid JSON.",
    )
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_millis() as i64)
        .unwrap_or(0)
}

fn tls_config_with_roots(
    roots: rustls::RootCertStore,
) -> Result<rustls::ClientConfig, AiTransportError> {
    Ok(rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|_| {
        business(
            FailureKind::Unavailable,
            "AI_TRANSPORT_UNAVAILABLE",
            "The provider transport could not be built.",
        )
    })?
    .with_root_certificates(roots)
    .with_no_client_auth())
}

/// Preconfigured rustls client config, mirroring the operations
/// `ai_http_client()` precedent (ring provider, webpki roots).
fn tls_config() -> Result<rustls::ClientConfig, AiTransportError> {
    tls_config_with_roots(rustls::RootCertStore::from_iter(
        webpki_roots::TLS_SERVER_ROOTS.iter().cloned(),
    ))
}

fn dns_client(https_only: bool) -> Result<reqwest::Client, AiTransportError> {
    let mut builder = reqwest::Client::builder()
        .tls_backend_preconfigured(tls_config()?)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .referer(false)
        .timeout(Duration::from_secs(5))
        .connect_timeout(Duration::from_secs(5));
    if https_only {
        builder = builder.https_only(true);
    }
    builder.build().map_err(|_| {
        business(
            FailureKind::Unavailable,
            "AI_TRANSPORT_UNAVAILABLE",
            "The provider transport could not be built.",
        )
    })
}

/// Retained DoH read: one bounded JSON document, `Status`/`Answer`
/// projected onto the slice-1 `DnsAnswer` contract.
fn parse_dns_answer(bytes: &[u8]) -> Result<DnsAnswer, AiTransportError> {
    let value: Value = serde_json::from_slice(bytes).map_err(|_| invalid_response())?;
    let status = value.get("Status").and_then(Value::as_i64);
    let answers = value
        .get("Answer")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    Some((
                        item.get("type")?.as_i64()?,
                        item.get("data")?.as_str()?.to_owned(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    Ok(DnsAnswer { status, answers })
}

async fn dns_query(
    client: &reqwest::Client,
    base: &str,
    host: &str,
    kind: DnsKind,
) -> Result<DnsAnswer, AiTransportError> {
    let type_name = match kind {
        DnsKind::A => "A",
        DnsKind::Aaaa => "AAAA",
    };
    let name = url::form_urlencoded::byte_serialize(host.as_bytes()).collect::<String>();
    let url = format!("{base}?name={name}&type={type_name}");
    let mut response = client
        .get(&url)
        .header("Accept", "application/dns-json")
        .send()
        .await
        .map_err(|_| dns_unavailable())?;
    if !response.status().is_success() {
        return Err(dns_unavailable());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| invalid_response())? {
        if bytes.len() + chunk.len() > DNS_LIMIT {
            return Err(response_limit());
        }
        bytes.extend_from_slice(&chunk);
    }
    parse_dns_answer(&bytes)
}

/// Which retained body handling applies to one wire response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BodyMode {
    Discard,
    Probe,
    Success,
}

fn body_mode(status: u16, host: &str) -> BodyMode {
    if (200..300).contains(&status) {
        BodyMode::Success
    } else if status == 403 && host == "opencode.ai" {
        BodyMode::Probe
    } else {
        BodyMode::Discard
    }
}

fn socket_addrs(
    host: &str,
    port: u16,
    addresses: &[String],
) -> Result<Vec<SocketAddr>, AiTransportError> {
    let _ = host;
    addresses
        .iter()
        .map(|value| {
            let ip: IpAddr = value.parse().map_err(|_| connection_failed())?;
            Ok(SocketAddr::new(ip, port))
        })
        .collect()
}

/// Holding-pool transport ports. Construct once per drain claim (or per
/// HTTP request); the pinned client is built per request because the
/// verified address set is per-host, per-resolution.
pub struct AiTransport {
    pool: DatabasePool,
    dns_client: reqwest::Client,
    dns_base: String,
    clock: Arc<dyn Fn() -> i64 + Send + Sync>,
}

impl AiTransport {
    pub fn new(pool: DatabasePool) -> Result<Self, AiTransportError> {
        Ok(Self {
            pool,
            dns_client: dns_client(true)?,
            dns_base: DNS_BASE.to_owned(),
            clock: Arc::new(now_millis),
        })
    }

    /// Fixed-clock construction for tests and short-lived callers that
    /// already carry a retained `now`. The TS clock is read at reserve
    /// and again at finish; a fixed clock can straddle a month boundary
    /// differently — production drains should use [`AiTransport::new`].
    pub fn with_fixed_now(pool: DatabasePool, now: i64) -> Result<Self, AiTransportError> {
        Ok(Self {
            pool,
            dns_client: dns_client(true)?,
            dns_base: DNS_BASE.to_owned(),
            clock: Arc::new(move || now),
        })
    }

    fn now(&self) -> i64 {
        (self.clock)()
    }

    fn gateway_scope_error() -> AiTransportError {
        business(
            FailureKind::InvalidInput,
            "AI_GATEWAY_SCOPE",
            "The AI request is missing its billing scope.",
        )
    }
}

/// One DNS-pinned HTTPS request on a preconfigured rustls client config:
/// socket addresses come only from the slice-1 verified set, while TLS
/// SNI and certificate verification keep naming the URL host. Production
/// callers pass [`tls_config`] (webpki roots); tests pass a config built
/// from a synthetic CA so the pin + verification path runs end-to-end
/// against a loopback stub (see `tests::pinned_tls_*`).
async fn pinned_request(
    tls: rustls::ClientConfig,
    url: &str,
    addresses: &[String],
    headers: &[(String, String)],
    body: Option<&Value>,
    timeout_ms: i64,
) -> Result<WireResponse, AiTransportError> {
    let parsed = url::Url::parse(url).map_err(|_| connection_failed())?;
    let host = parsed.host_str().ok_or_else(connection_failed)?.to_owned();
    let port = parsed.port().unwrap_or(443);
    let resolved = socket_addrs(&host, port, addresses)?;
    if resolved.is_empty() {
        return Err(connection_failed());
    }
    let client = reqwest::Client::builder()
        .tls_backend_preconfigured(tls)
        .resolve_to_addrs(&host, &resolved)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .referer(false)
        .https_only(true)
        .connect_timeout(Duration::from_secs(5))
        .pool_max_idle_per_host(1)
        .build()
        .map_err(|_| connection_failed())?;
    let method = if body.is_some() {
        reqwest::Method::POST
    } else {
        reqwest::Method::GET
    };
    let mut request = client
        .request(method, url)
        .timeout(Duration::from_millis(timeout_ms.max(1) as u64));
    for (name, value) in headers {
        let name = reqwest::header::HeaderName::try_from(name.as_str())
            .map_err(|_| connection_failed())?;
        let value = reqwest::header::HeaderValue::try_from(value.as_str())
            .map_err(|_| connection_failed())?;
        request = request.header(name, value);
    }
    if let Some(body) = body {
        let text = serde_json::to_string(body).map_err(|_| connection_failed())?;
        request = request.body(text);
    }
    let mut response = request.send().await.map_err(|_| connection_failed())?;
    let status = response.status().as_u16();
    match body_mode(status, &host) {
        BodyMode::Discard => Ok(WireResponse { status, json: None }),
        BodyMode::Success => {
            let mut bytes = Vec::new();
            while let Some(chunk) = response.chunk().await.map_err(|_| connection_failed())? {
                if bytes.len() + chunk.len() > SUCCESS_LIMIT {
                    return Err(connection_failed());
                }
                bytes.extend_from_slice(&chunk);
            }
            Ok(WireResponse {
                status,
                json: serde_json::from_slice(&bytes).ok(),
            })
        }
        BodyMode::Probe => {
            let mut bytes = Vec::new();
            let mut total = 0_usize;
            while let Some(chunk) = response.chunk().await.map_err(|_| connection_failed())? {
                total += chunk.len();
                if total <= PROBE_LIMIT {
                    bytes.extend_from_slice(&chunk);
                }
            }
            Ok(WireResponse {
                status,
                json: if total <= PROBE_LIMIT {
                    serde_json::from_slice(&bytes).ok()
                } else {
                    None
                },
            })
        }
    }
}

impl AiTransportPorts for AiTransport {
    type Error = AiTransportError;

    fn next_id(&mut self) -> String {
        uuid::Uuid::new_v4().to_string()
    }

    async fn dns(&mut self, host: &str, kind: DnsKind) -> Result<DnsAnswer, AiTransportError> {
        dns_query(&self.dns_client, &self.dns_base, host, kind).await
    }

    async fn request(
        &mut self,
        url: &str,
        addresses: &[String],
        headers: &[(String, String)],
        body: Option<&Value>,
        timeout_ms: i64,
    ) -> Result<WireResponse, AiTransportError> {
        pinned_request(tls_config()?, url, addresses, headers, body, timeout_ms).await
    }

    /// Retained reserve fence: validate scope, then in one Holding
    /// transaction lock the holding, read policy and reservation facts,
    /// apply `reservation_allowed`, and insert via the owner quota
    /// adapter. Any refusal is `AI_GATEWAY_BLOCKED` (Conflict kind —
    /// Rust `BusinessError` has no 429 kind; see lane REPORT).
    async fn reserve(
        &mut self,
        scope: &AiGatewayScope,
        provider: &str,
        model: &str,
    ) -> Result<(), AiTransportError> {
        if scope.request_id.is_empty()
            || scope.feature.is_empty()
            || scope.company_id.is_empty()
            || scope.holding_id.is_empty()
            || provider.is_empty()
            || model.is_empty()
        {
            return Err(Self::gateway_scope_error());
        }
        let now = self.now();
        let (start, end) = month_bounds(&billing_month(now)).map_err(AiTransportError::from)?;
        let scope = scope.clone();
        let provider = provider.to_owned();
        let model = model.to_owned();
        PgUnitOfWork::new(self.pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let scope = scope.clone();
                let provider = provider.clone();
                let model = model.clone();
                Box::pin(async move {
                    let mut gateway = PgAiGateway::new(&mut *connection);
                    gateway.lock_holding(&scope.holding_id).await?;
                    let policy = gateway.policy(start, end).await?;
                    let (scope_valid, already_reserved) = gateway
                        .reservation_facts(&scope.holding_id, &scope.company_id, &scope.request_id)
                        .await?;
                    if !reservation_allowed(
                        policy.as_ref(),
                        scope.funding_source.as_str(),
                        scope_valid,
                        already_reserved,
                    ) {
                        return Err(Self::gateway_blocked_business().into());
                    }
                    let policy = policy.expect("allowed implies policy");
                    let mut reservation = QuotaReservation::new(
                        scope.request_id.clone(),
                        scope.usage_id().to_owned(),
                        scope.holding_id.clone(),
                        scope.company_id.clone(),
                        provider,
                        model,
                        scope.feature.clone(),
                        policy.monthly_request_limit,
                        start,
                        end,
                        now,
                    )
                    .map_err(AiTransportError::from)?;
                    reservation.branch_id = scope.branch_id.clone();
                    reservation.connection_id = scope.connection_id.clone();
                    reservation.funding_source = scope.funding_source;
                    reservation.reservation_satang = policy.reservation_satang;
                    let mut quota = PgCompanyQuota::new(&mut *connection);
                    reserve_company_quota(&mut quota, &reservation).await?;
                    Ok(())
                })
            })
            .await
    }

    /// Retained finish: one transaction through the owner quota adapter.
    /// A missing/inactive reservation fails with the native command's
    /// `AI_QUOTA_RESERVATION_UNAVAILABLE`; slice-1 swallows this error
    /// only on the failed-generation path, exactly as retained.
    async fn finish(
        &mut self,
        scope: &AiGatewayScope,
        outcome: PortsOutcome,
        input_tokens: i64,
        output_tokens: i64,
        units: &BTreeMap<String, i64>,
    ) -> Result<(), AiTransportError> {
        let finish = QuotaFinish {
            request_id: scope.request_id.clone(),
            company_id: scope.company_id.clone(),
            outcome,
            input_tokens,
            output_tokens,
            units: units.clone(),
            now: self.now(),
        };
        PgUnitOfWork::new(self.pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let finish = finish.clone();
                Box::pin(async move {
                    let mut quota = PgCompanyQuota::new(&mut *connection);
                    finish_company_quota(&mut quota, &finish).await?;
                    Ok(())
                })
            })
            .await
    }
}

impl AiTransport {
    fn gateway_blocked_business() -> BusinessError {
        BusinessError::new(
            FailureKind::Conflict,
            "AI_GATEWAY_BLOCKED",
            "AI is paused, its monthly limit was reached, or this request was already sent. Continue manually or ask an administrator to review the limit.",
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer};
    use std::sync::{Arc, Mutex, OnceLock};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio_rustls::TlsAcceptor;

    #[test]
    fn body_modes_match_retained_boundaries() {
        assert_eq!(body_mode(200, "api.provider.com"), BodyMode::Success);
        assert_eq!(body_mode(204, "api.provider.com"), BodyMode::Success);
        assert_eq!(body_mode(403, "opencode.ai"), BodyMode::Probe);
        assert_eq!(body_mode(403, "api.provider.com"), BodyMode::Discard);
        assert_eq!(body_mode(302, "api.provider.com"), BodyMode::Discard);
        assert_eq!(body_mode(500, "opencode.ai"), BodyMode::Discard);
    }

    #[test]
    fn socket_addrs_pin_verified_literals_with_url_port() {
        let pinned = socket_addrs(
            "api.provider.com",
            8443,
            &["8.8.8.8".into(), "2606:4700:4700::1111".into()],
        )
        .expect("pin");
        assert_eq!(pinned[0], SocketAddr::from(([8, 8, 8, 8], 8443)));
        assert!(pinned[1].is_ipv6());
        assert_eq!(pinned[1].port(), 8443);
        let bad = socket_addrs("api.provider.com", 443, &["not-an-ip".into()]);
        assert!(matches!(bad, Err(_)));
    }

    #[test]
    fn dns_answer_parsing_keeps_status_and_records() {
        let parsed = parse_dns_answer(
            br#"{"Status":0,"Answer":[{"type":1,"data":"8.8.8.8"},{"type":28,"data":"2606:4700:4700::1111"}]}"#,
        )
        .expect("parse");
        assert_eq!(parsed.status, Some(0));
        assert_eq!(parsed.answers.len(), 2);
        let empty = parse_dns_answer(br#"{"Status":3}"#).expect("parse empty");
        assert_eq!(empty.status, Some(3));
        assert!(empty.answers.is_empty());
        assert!(matches!(parse_dns_answer(b"nope"), Err(_)));
    }

    #[tokio::test]
    async fn doh_query_uses_retained_wire_shape() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let port = listener.local_addr().expect("addr").port();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.expect("accept");
            let mut request = [0_u8; 4096];
            let read = socket.read(&mut request).await.expect("read");
            let text = String::from_utf8_lossy(&request[..read]);
            assert!(text.contains("name=provider.example"), "request: {text}");
            assert!(text.contains("type=AAAA"), "request: {text}");
            let body = r#"{"Status":0,"Answer":[{"type":28,"data":"2606:4700:4700::1111"}]}"#;
            let response = format!(
                "HTTP/1.1 200 OK\r\ncontent-type: application/dns-json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            socket.write_all(response.as_bytes()).await.expect("write");
        });
        let client = dns_client(false).expect("client");
        let base = format!("http://127.0.0.1:{port}/dns-query");
        let answer = dns_query(&client, &base, "provider.example", DnsKind::Aaaa)
            .await
            .expect("doh");
        server.await.expect("server");
        assert_eq!(answer.status, Some(0));
        assert_eq!(
            answer.answers,
            vec![(28, "2606:4700:4700::1111".to_owned())]
        );
    }

    // --- Pinned-TLS stub (N379 slice-3 harness) ---
    // A loopback TLS server presents openssl-minted certs for fake hosts
    // (`provider.example`, `other.example`) signed by a synthetic CA,
    // following the LDAPS support fixture pattern. The client side runs
    // the production `pinned_request` path with a config whose roots are
    // the synthetic CA, so DNS pinning (`resolve_to_addrs`), SNI and
    // hostname verification are exercised end-to-end with no public DNS
    // or webpki-valid provider cert. Production roots stay webpki-only
    // (`tls_config`); the injection point is `tls_config_with_roots`.

    struct TlsMaterial {
        ca_der: Vec<u8>,
        wrong_ca_der: Vec<u8>,
        provider: Arc<rustls::ServerConfig>,
        other: Arc<rustls::ServerConfig>,
    }

    fn pem_der(pem: &str) -> Vec<u8> {
        let mut table = [255_u8; 256];
        for (index, byte) in b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/"
            .iter()
            .enumerate()
        {
            table[*byte as usize] = index as u8;
        }
        let body: String = pem
            .lines()
            .filter(|line| !line.starts_with("-----"))
            .collect();
        let mut out = Vec::new();
        let mut acc: u32 = 0;
        let mut nbits = 0_u32;
        for &byte in body.as_bytes() {
            if byte == b'=' {
                break;
            }
            let value = table[byte as usize];
            if value == 255 {
                continue;
            }
            acc = (acc << 6) | u32::from(value);
            nbits += 6;
            if nbits >= 8 {
                nbits -= 8;
                out.push((acc >> nbits) as u8);
            }
        }
        out
    }

    fn openssl_run(root: &std::path::Path, args: &[&str]) {
        let status = std::process::Command::new("openssl")
            .args(args)
            .env_clear()
            .env(
                "PATH",
                std::env::var_os("PATH").unwrap_or_else(|| "/usr/bin:/bin".into()),
            )
            .env("OPENSSL_CONF", root.join("extensions.cnf"))
            .env("LC_ALL", "C")
            .env("TZ", "UTC")
            .current_dir(root)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .expect("openssl available");
        assert!(status.success(), "synthetic certificate preparation failed");
    }

    fn tls_material() -> &'static TlsMaterial {
        static VALUE: OnceLock<TlsMaterial> = OnceLock::new();
        VALUE.get_or_init(|| {
            let directory = tempfile::tempdir().expect("tempdir");
            let root = directory.path();
            let config = "[req]\nprompt=no\ndistinguished_name=dn\n[dn]\nCN=synthetic AI transport fixture\n[ca]\nbasicConstraints=critical,CA:TRUE\nkeyUsage=critical,keyCertSign,cRLSign\n[server]\nbasicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature,keyEncipherment\nextendedKeyUsage=serverAuth\nsubjectAltName=DNS:provider.example\n[other]\nbasicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature,keyEncipherment\nextendedKeyUsage=serverAuth\nsubjectAltName=DNS:other.example\n";
            std::fs::write(root.join("extensions.cnf"), config).expect("extensions");
            openssl_run(root, &["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", "ca.key", "-out", "ca.pem", "-days", "2", "-sha256", "-subj", "/CN=synthetic AI transport CA", "-config", "extensions.cnf", "-extensions", "ca"]);
            openssl_run(root, &["req", "-new", "-newkey", "rsa:2048", "-nodes", "-keyout", "server.key", "-out", "server.csr", "-subj", "/CN=provider.example"]);
            openssl_run(root, &["x509", "-req", "-in", "server.csr", "-CA", "ca.pem", "-CAkey", "ca.key", "-CAcreateserial", "-out", "server.pem", "-days", "2", "-sha256", "-extfile", "extensions.cnf", "-extensions", "server"]);
            openssl_run(root, &["req", "-new", "-newkey", "rsa:2048", "-nodes", "-keyout", "other.key", "-out", "other.csr", "-subj", "/CN=other.example"]);
            openssl_run(root, &["x509", "-req", "-in", "other.csr", "-CA", "ca.pem", "-CAkey", "ca.key", "-CAcreateserial", "-out", "other.pem", "-days", "2", "-sha256", "-extfile", "extensions.cnf", "-extensions", "other"]);
            openssl_run(root, &["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", "wrong.key", "-out", "wrong.pem", "-days", "2", "-sha256", "-subj", "/CN=other synthetic AI transport CA", "-config", "extensions.cnf", "-extensions", "ca"]);
            let read = |name: &str| {
                std::fs::read_to_string(root.join(name)).expect("read synthetic pem")
            };
            let server_config = |pem: &str, key: &str| {
                let chain = vec![CertificateDer::from(pem_der(&read(pem)))];
                let key =
                    PrivateKeyDer::try_from(pem_der(&read(key))).expect("pkcs8 key der");
                Arc::new(
                    rustls::ServerConfig::builder_with_provider(Arc::new(
                        rustls::crypto::ring::default_provider(),
                    ))
                    .with_safe_default_protocol_versions()
                    .expect("tls versions")
                    .with_no_client_auth()
                    .with_single_cert(chain, key)
                    .expect("stub server cert"),
                )
            };
            let material = TlsMaterial {
                ca_der: pem_der(&read("ca.pem")),
                wrong_ca_der: pem_der(&read("wrong.pem")),
                provider: server_config("server.pem", "server.key"),
                other: server_config("other.pem", "other.key"),
            };
            drop(directory); // Synthetic key files never survive preparation.
            material
        })
    }
    fn test_tls_config(ca_der: &[u8]) -> rustls::ClientConfig {
        let mut roots = rustls::RootCertStore::empty();
        roots
            .add(CertificateDer::from(ca_der.to_vec()))
            .expect("test root");
        tls_config_with_roots(roots).expect("test tls config")
    }

    fn err_code(error: AiTransportError) -> &'static str {
        match error {
            PgTransactionError::Business(error) => error.code,
            PgTransactionError::Persistence(error) => {
                panic!("unexpected persistence failure: {error}")
            }
        }
    }

    #[derive(Clone, Debug, Default)]
    struct StubSeen {
        sni: Option<String>,
        request: String,
        tls_error: Option<String>,
    }

    fn request_complete(bytes: &[u8]) -> bool {
        let Some(header_end) = bytes.windows(4).position(|w| w == b"\r\n\r\n") else {
            return false;
        };
        let headers = String::from_utf8_lossy(&bytes[..header_end]).to_lowercase();
        let Some(line) = headers.lines().find(|l| l.starts_with("content-length:")) else {
            return true;
        };
        let Ok(len) = line["content-length:".len()..].trim().parse::<usize>() else {
            return true;
        };
        bytes.len() >= header_end + 4 + len
    }

    async fn start_tls_stub(
        server: Arc<rustls::ServerConfig>,
    ) -> (
        u16,
        Arc<Mutex<Option<StubSeen>>>,
        tokio::task::JoinHandle<()>,
    ) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind stub");
        let port = listener.local_addr().expect("stub addr").port();
        let seen: Arc<Mutex<Option<StubSeen>>> = Arc::new(Mutex::new(None));
        let seen_task = seen.clone();
        let task = tokio::spawn(async move {
            let mut record = StubSeen::default();
            let (stream, _) = listener.accept().await.expect("stub accept");
            let acceptor = TlsAcceptor::from(server);
            match tokio::time::timeout(Duration::from_secs(10), acceptor.accept(stream)).await {
                Ok(Ok(mut tls)) => {
                    record.sni = tls.get_ref().1.server_name().map(|n| n.to_owned());
                    let mut buf = Vec::new();
                    let mut chunk = [0_u8; 1024];
                    while !request_complete(&buf) {
                        match tokio::time::timeout(Duration::from_secs(5), tls.read(&mut chunk))
                            .await
                        {
                            Ok(Ok(0)) | Ok(Err(_)) | Err(_) => break,
                            Ok(Ok(n)) => buf.extend_from_slice(&chunk[..n]),
                        }
                    }
                    record.request = String::from_utf8_lossy(&buf).into_owned();
                    let body = r#"{"pinned":true}"#;
                    let response = format!(
                        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = tls.write_all(response.as_bytes()).await;
                    let _ = tls.flush().await;
                }
                Ok(Err(error)) => record.tls_error = Some(error.to_string()),
                Err(_) => record.tls_error = Some("stub accept timeout".into()),
            }
            *seen_task.lock().expect("seen lock") = Some(record);
        });
        (port, seen, task)
    }

    fn stub_headers() -> Vec<(String, String)> {
        vec![
            (
                "Authorization".to_owned(),
                "Bearer synthetic-test-key".to_owned(),
            ),
            ("Content-Type".to_owned(), "application/json".to_owned()),
        ]
    }

    #[tokio::test]
    async fn pinned_tls_request_succeeds_with_verified_pin_and_sni() {
        let material = tls_material();
        let (port, seen, server) = start_tls_stub(material.provider.clone()).await;
        let url = format!("https://provider.example:{port}/v1/chat/completions");
        let response = pinned_request(
            test_tls_config(&material.ca_der),
            &url,
            &["127.0.0.1".to_owned()],
            &stub_headers(),
            Some(&serde_json::json!({"model": "synthetic"})),
            5_000,
        )
        .await
        .expect("pinned tls request");
        server.await.expect("stub task");
        assert_eq!(response.status, 200);
        assert_eq!(response.json, Some(serde_json::json!({"pinned": true})));
        let seen = seen.lock().expect("seen lock").clone().expect("stub seen");
        assert_eq!(seen.tls_error, None);
        // SNI/cert name the URL host even though the socket went to the
        // pinned 127.0.0.1 literal (provider.example has no DNS here).
        assert_eq!(seen.sni.as_deref(), Some("provider.example"));
        assert!(
            seen.request.starts_with("POST /v1/chat/completions"),
            "request: {}",
            seen.request
        );
        let lowered = seen.request.to_lowercase();
        assert!(
            lowered.contains("bearer synthetic-test-key"),
            "request: {}",
            seen.request
        );
        assert!(seen.request.contains("synthetic"), "body: {}", seen.request);
    }

    #[tokio::test]
    async fn pinned_tls_request_rejects_wrong_ca() {
        let material = tls_material();
        let (port, seen, server) = start_tls_stub(material.provider.clone()).await;
        let url = format!("https://provider.example:{port}/v1/chat/completions");
        let error = pinned_request(
            test_tls_config(&material.wrong_ca_der),
            &url,
            &["127.0.0.1".to_owned()],
            &stub_headers(),
            Some(&serde_json::json!({"model": "synthetic"})),
            5_000,
        )
        .await
        .expect_err("wrong ca must fail");
        server.await.expect("stub task");
        assert_eq!(err_code(error), "AI_CONNECTION_FAILED");
        let seen = seen.lock().expect("seen lock").clone().expect("stub seen");
        assert!(
            seen.tls_error.is_some(),
            "server should see failed handshake: {seen:?}"
        );
        assert!(seen.request.is_empty());
    }

    #[tokio::test]
    async fn pinned_tls_request_rejects_hostname_mismatch() {
        let material = tls_material();
        // Correct CA, but the cert SAN is other.example while the URL
        // (and SNI) name provider.example.
        let (port, seen, server) = start_tls_stub(material.other.clone()).await;
        let url = format!("https://provider.example:{port}/v1/chat/completions");
        let error = pinned_request(
            test_tls_config(&material.ca_der),
            &url,
            &["127.0.0.1".to_owned()],
            &stub_headers(),
            Some(&serde_json::json!({"model": "synthetic"})),
            5_000,
        )
        .await
        .expect_err("hostname mismatch must fail");
        server.await.expect("stub task");
        assert_eq!(err_code(error), "AI_CONNECTION_FAILED");
        let seen = seen.lock().expect("seen lock").clone().expect("stub seen");
        assert!(
            seen.tls_error.is_some(),
            "server should see failed handshake: {seen:?}"
        );
        assert!(seen.request.is_empty());
    }

    #[tokio::test]
    async fn pinned_tls_request_uses_pinned_address_not_dns() {
        let material = tls_material();
        // Reserve then release an ephemeral port so nothing listens on
        // the pinned target; a DNS-resolving client could never reach
        // provider.example here either, so failure proves the socket
        // went to the pinned literal and nowhere else.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let dead_port = listener.local_addr().expect("addr").port();
        drop(listener);
        let url = format!("https://provider.example:{dead_port}/v1/chat/completions");
        let error = pinned_request(
            test_tls_config(&material.ca_der),
            &url,
            &["127.0.0.1".to_owned()],
            &stub_headers(),
            None,
            5_000,
        )
        .await
        .expect_err("dead pin must fail");
        assert_eq!(err_code(error), "AI_CONNECTION_FAILED");
    }
}
