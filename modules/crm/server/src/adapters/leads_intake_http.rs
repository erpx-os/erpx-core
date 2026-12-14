//! Native CRM lead create / qualify command HTTP ingress.
//!
//! Transport facts only: a registered Host/Holding target, the exact browser
//! Origin, one `Idempotency-Key`, a bounded typed lead body and business-error
//! mapping. Current Account session resolution, selected Company/branch/
//! department scope, current IAM authority, package purchase admission,
//! Finance customer status, Commerce currency, the reviewed account link,
//! owner CAS effects and Workflow receipts/audit/outbox remain composition
//! responsibilities behind [`CrmLeadIntakeHttpBackend`].
//!
//! Create and qualify use their own routes so the frozen lead/opportunity
//! change ingress keeps rejecting `qualify` and its existing receipt identity
//! is unchanged.
use crate::adapters::commands_http::{
    CommandHttpFuture, bounded, configure, error_response, parse_command, target,
};
use crate::domain::leads_native::{LeadChangeInput, LeadCreateInput};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, Path, Request, Response, Router, State, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey};
use std::collections::BTreeMap;
use std::sync::Arc;

pub struct CrmLeadIntakeHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    /// Present for qualify; absent on create.
    pub lead_id: Option<&'a str>,
    pub body: &'a serde_json::Value,
}

/// Composition-owned Account session, scope, authority, purchase, Finance/
/// Commerce witness and owner transaction adapter. The router never mints a
/// session, actor, Company, permission, customer, currency or entitlement.
pub trait CrmLeadIntakeHttpBackend: Send + Sync {
    fn create_lead<'a>(&'a self, request: CrmLeadIntakeHttpRequest<'a>) -> CommandHttpFuture<'a>;
    fn qualify_lead<'a>(&'a self, request: CrmLeadIntakeHttpRequest<'a>) -> CommandHttpFuture<'a>;
}

pub struct CrmLeadIntakeHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn CrmLeadIntakeHttpBackend>,
}

struct CrmLeadIntakeHttpState {
    targets: BTreeMap<(String, String), CrmLeadIntakeHttpTarget>,
}

fn malformed() -> BusinessError {
    BusinessError::invalid(
        "CRM_LEAD_INTAKE_REQUEST_INVALID",
        "Use one bounded CRM lead command.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "CRM_LEAD_INTAKE_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn qualification_required() -> BusinessError {
    BusinessError::invalid("CRM_LEAD_INPUT_INVALID", "Use a qualification command.")
}

pub fn crm_lead_intake_http_router(
    targets: Vec<CrmLeadIntakeHttpTarget>,
) -> Result<Router, BusinessError> {
    let configured = configure(targets, "CRM_LEAD_INTAKE_CONFIGURATION_INVALID", |target| {
        (
            target.host.as_str(),
            target.holding_slug.as_str(),
            target.origin.as_str(),
        )
    })?;
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/crm/leads",
            post(create_lead),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/crm/leads/{lead_id}/qualification/changes",
            post(qualify_lead),
        )
        .with_state(Arc::new(CrmLeadIntakeHttpState {
            targets: configured,
        })))
}

async fn create_lead(
    State(state): State<Arc<CrmLeadIntakeHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state.targets, request.headers(), &slug, malformed)?;
        let parsed = parse_command(request, &target.origin, malformed).await?;
        let _: LeadCreateInput =
            serde_json::from_value(parsed.body.clone()).map_err(|_| malformed())?;
        target
            .backend
            .create_lead(CrmLeadIntakeHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &parsed.headers,
                key: &parsed.key,
                lead_id: None,
                body: &parsed.body,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.into_value()),
        Err(error) => error_response(error),
    }
}

async fn qualify_lead(
    State(state): State<Arc<CrmLeadIntakeHttpState>>,
    Path((slug, lead_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state.targets, request.headers(), &slug, malformed)?;
        let parsed = parse_command(request, &target.origin, malformed).await?;
        let input: LeadChangeInput =
            serde_json::from_value(parsed.body.clone()).map_err(|_| malformed())?;
        if input.action != "qualify" {
            return Err(qualification_required());
        }
        target
            .backend
            .qualify_lead(CrmLeadIntakeHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &parsed.headers,
                key: &parsed.key,
                lead_id: Some(&lead_id),
                body: &parsed.body,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.into_value()),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::commands_http::CrmCommandHttpReply;
    use erpx_platform_runtime_server::public::http_support::serve;
    use erpx_platform_shared_server::public::FailureKind;
    use std::sync::Mutex;

    #[derive(Clone, Debug, Eq, PartialEq)]
    struct Seen {
        kind: &'static str,
        lead_id: Option<String>,
        key: String,
    }

    struct Probe {
        seen: Arc<Mutex<Vec<Seen>>>,
    }

    fn context() -> serde_json::Value {
        serde_json::json!({"companyId": "company", "userId": "owner"})
    }

    impl CrmLeadIntakeHttpBackend for Probe {
        fn create_lead<'a>(
            &'a self,
            request: CrmLeadIntakeHttpRequest<'a>,
        ) -> CommandHttpFuture<'a> {
            Box::pin(async move {
                self.seen.lock().expect("seen").push(Seen {
                    kind: "create",
                    lead_id: request.lead_id.map(str::to_owned),
                    key: request.key.as_str().into(),
                });
                if request.body["title"] == "backend-error" {
                    return Err(BusinessError::new(
                        FailureKind::Conflict,
                        "CRM_LEAD_VERSION_CHANGED",
                        "The lead changed. Reload and retry.",
                    ));
                }
                Ok(CrmCommandHttpReply {
                    data: serde_json::json!({"id": "lead-new", "version": 1}),
                    context: context(),
                })
            })
        }
        fn qualify_lead<'a>(
            &'a self,
            request: CrmLeadIntakeHttpRequest<'a>,
        ) -> CommandHttpFuture<'a> {
            Box::pin(async move {
                self.seen.lock().expect("seen").push(Seen {
                    kind: "qualify",
                    lead_id: request.lead_id.map(str::to_owned),
                    key: request.key.as_str().into(),
                });
                Ok(CrmCommandHttpReply {
                    data: serde_json::json!({
                        "id": "lead-1", "opportunityId": "opportunity-1", "version": 2
                    }),
                    context: context(),
                })
            })
        }
    }

    fn target(backend: Arc<dyn CrmLeadIntakeHttpBackend>) -> CrmLeadIntakeHttpTarget {
        CrmLeadIntakeHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }
    }

    fn probe() -> (Arc<Probe>, Vec<CrmLeadIntakeHttpTarget>) {
        let probe = Arc::new(Probe {
            seen: Arc::new(Mutex::new(Vec::new())),
        });
        let targets = vec![target(probe.clone())];
        (probe, targets)
    }

    #[test]
    fn router_configuration_requires_exact_distinct_targets() {
        let (_, targets) = probe();
        let backend = targets[0].backend.clone();
        assert!(crm_lead_intake_http_router(vec![target(backend.clone())]).is_ok());
        for bad in [
            crm_lead_intake_http_router(Vec::new()).unwrap_err(),
            crm_lead_intake_http_router(vec![target(backend.clone()), target(backend.clone())])
                .unwrap_err(),
            crm_lead_intake_http_router(vec![CrmLeadIntakeHttpTarget {
                holding_slug: "Acme".into(),
                ..target(backend.clone())
            }])
            .unwrap_err(),
            crm_lead_intake_http_router(vec![CrmLeadIntakeHttpTarget {
                origin: "http://acme.example.test".into(),
                ..target(backend)
            }])
            .unwrap_err(),
        ] {
            assert_eq!(bad.code, "CRM_LEAD_INTAKE_CONFIGURATION_INVALID");
            assert_eq!(
                bad.message,
                "Use exact distinct registered Holding targets."
            );
            assert_eq!(bad.kind, FailureKind::InvalidInput);
        }
    }

    const LEAD: &str = r#"{"branchId":"branch-1","title":"Office installation","contactName":"Synthetic contact","contactDetail":"contact@example.test","source":"referral","brief":"Install office","dueDate":"2026-11-20"}"#;
    const QUALIFY: &str = r#"{"action":"qualify","expectedVersion":1,"customerId":"customer-1","expectedValue":"1000.00","closeDate":"2026-11-30","reason":"Reviewed customer"}"#;
    const CREATE: &str = "/api/v1/holdings/acme/crm/leads";
    const QUALIFY_PATH: &str = "/api/v1/holdings/acme/crm/leads/lead-1/qualification/changes";

    fn post(path: &str, host: &str, key: Option<&str>, origin: Option<&str>, body: &str) -> String {
        let mut request = format!(
            "POST {path} HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
            body.len()
        );
        if let Some(key) = key {
            request.push_str(&format!("Idempotency-Key: {key}\r\n"));
        }
        if let Some(origin) = origin {
            request.push_str(&format!("Origin: {origin}\r\n"));
        }
        request.push_str("\r\n");
        request.push_str(body);
        request
    }

    async fn roundtrip(addr: std::net::SocketAddr, raw: String) -> (u16, String, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.expect("connect");
        stream.write_all(raw.as_bytes()).await.expect("write");
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.expect("read");
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .expect("status line");
        let head = text.split("\r\n\r\n").next().unwrap_or("").to_lowercase();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        (status, body, head)
    }

    async fn serve_probe() -> (
        std::net::SocketAddr,
        Arc<Probe>,
        tokio::task::JoinHandle<()>,
    ) {
        let (probe, targets) = probe();
        let router = crm_lead_intake_http_router(targets).expect("router");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        (addr, probe, server)
    }

    #[tokio::test]
    async fn success_bodies_are_exact_and_forward_create_and_qualify() {
        let (addr, probe, server) = serve_probe().await;

        let (status, body, head) = roundtrip(
            addr,
            post(
                CREATE,
                "acme.example.test",
                Some("key-create"),
                Some("https://acme.example.test"),
                LEAD,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            r#"{"context":{"companyId":"company","userId":"owner"},"data":{"id":"lead-new","version":1}}"#
        );
        assert!(head.contains("cache-control: private, no-store"), "{head}");
        assert!(head.contains("referrer-policy: no-referrer"), "{head}");
        assert!(head.contains("x-content-type-options: nosniff"), "{head}");

        let (status, body, head) = roundtrip(
            addr,
            post(
                QUALIFY_PATH,
                "acme.example.test",
                Some("key-qualify"),
                None,
                QUALIFY,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            r#"{"context":{"companyId":"company","userId":"owner"},"data":{"id":"lead-1","opportunityId":"opportunity-1","version":2}}"#
        );
        assert!(head.contains("cache-control: private, no-store"), "{head}");

        assert_eq!(
            probe.seen.lock().expect("seen").clone(),
            vec![
                Seen {
                    kind: "create",
                    lead_id: None,
                    key: "key-create".into(),
                },
                Seen {
                    kind: "qualify",
                    lead_id: Some("lead-1".into()),
                    key: "key-qualify".into(),
                },
            ]
        );
        server.abort();
    }

    #[tokio::test]
    async fn error_bodies_are_exact_for_every_router_branch() {
        let (addr, _probe, server) = serve_probe().await;
        let cases: [(&str, &str, Option<&str>, Option<&str>, &str, u16, &str); 7] = [
            (
                CREATE,
                "acme.example.test",
                None,
                None,
                LEAD,
                422,
                r#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"Idempotency-Key is required."}}"#,
            ),
            (
                CREATE,
                "acme.example.test",
                Some("key-bad-origin"),
                Some("https://evil.example.test"),
                LEAD,
                403,
                r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#,
            ),
            (
                CREATE,
                "acme.example.test",
                Some("key-extra"),
                None,
                r#"{"branchId":"branch-1","title":"Office installation","contactName":"Synthetic contact","contactDetail":"contact@example.test","source":"referral","brief":"Install office","dueDate":"2026-11-20","extra":true}"#,
                422,
                r#"{"error":{"code":"CRM_LEAD_INTAKE_REQUEST_INVALID","message":"Use one bounded CRM lead command."}}"#,
            ),
            (
                CREATE,
                "acme.example.test",
                Some("key-bad-json"),
                None,
                "{",
                422,
                r#"{"error":{"code":"CRM_LEAD_INTAKE_REQUEST_INVALID","message":"Use one bounded CRM lead command."}}"#,
            ),
            (
                QUALIFY_PATH,
                "acme.example.test",
                Some("key-wrong-action"),
                None,
                r#"{"action":"disqualify","expectedVersion":1,"reason":"No response"}"#,
                422,
                r#"{"error":{"code":"CRM_LEAD_INPUT_INVALID","message":"Use a qualification command."}}"#,
            ),
            (
                "/api/v1/holdings/other/crm/leads/lead-1/qualification/changes",
                "acme.example.test",
                Some("key-scope"),
                None,
                QUALIFY,
                404,
                r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
            ),
            (
                CREATE,
                "acme.example.test",
                Some("key-backend"),
                None,
                r#"{"branchId":"branch-1","title":"backend-error","contactName":"Synthetic contact","contactDetail":"contact@example.test","source":"referral","brief":"Install office","dueDate":"2026-11-20"}"#,
                409,
                r#"{"error":{"code":"CRM_LEAD_VERSION_CHANGED","message":"The lead changed. Reload and retry."}}"#,
            ),
        ];
        for (path, host, key, origin, payload, expected_status, expected_body) in cases {
            let (status, body, _) = roundtrip(addr, post(path, host, key, origin, payload)).await;
            assert_eq!(status, expected_status, "{path}");
            assert_eq!(body, expected_body, "{path}");
        }
        server.abort();
    }

    #[tokio::test]
    async fn transport_boundaries_are_exact() {
        let (addr, probe, server) = serve_probe().await;
        let malformed_body = r#"{"error":{"code":"CRM_LEAD_INTAKE_REQUEST_INVALID","message":"Use one bounded CRM lead command."}}"#;

        // Unknown Host: generic 404, never a fallback target.
        let (status, body, _) = roundtrip(
            addr,
            post(CREATE, "unknown.example.test", Some("key-host"), None, LEAD),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(
            body,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#
        );

        // Qualify with malformed JSON: same bounded-command error as create.
        let (status, body, _) = roundtrip(
            addr,
            post(
                QUALIFY_PATH,
                "acme.example.test",
                Some("key-qbad"),
                None,
                "{",
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body, malformed_body);

        // Non-JSON content type is rejected before the backend runs.
        let wrong_type = format!(
            "POST {CREATE} HTTP/1.1\r\nHost: acme.example.test\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nIdempotency-Key: key-type\r\nConnection: close\r\n\r\n{LEAD}",
            LEAD.len()
        );
        let (status, body, _) = roundtrip(addr, wrong_type).await;
        assert_eq!(status, 422);
        assert_eq!(body, malformed_body);

        // A repeated Idempotency-Key is ambiguous and rejected.
        let duplicate_key = format!(
            "POST {CREATE} HTTP/1.1\r\nHost: acme.example.test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nIdempotency-Key: key-one\r\nIdempotency-Key: key-two\r\nConnection: close\r\n\r\n{LEAD}",
            LEAD.len()
        );
        let (status, body, _) = roundtrip(addr, duplicate_key).await;
        assert_eq!(status, 422);
        assert_eq!(body, malformed_body);

        // Body past the 16 KiB bound: named size error, backend untouched.
        let oversized = format!(
            r#"{{"branchId":"branch-1","title":"Office installation","contactName":"Synthetic contact","contactDetail":"contact@example.test","source":"referral","brief":"{}","dueDate":"2026-11-20"}}"#,
            "a".repeat(17_000)
        );
        let (status, body, _) = roundtrip(
            addr,
            post(
                CREATE,
                "acme.example.test",
                Some("key-oversized"),
                None,
                &oversized,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            r#"{"error":{"code":"BODY_TOO_LARGE","message":"Use a smaller CRM command."}}"#
        );

        // Every optional field of the retained TS create schema is accepted.
        let full = r#"{"branchId":"branch-1","title":"Office installation","contactName":"Synthetic contact","contactDetail":"contact@example.test","source":"referral","sourceEvidence":"Partner referral note","sourceKind":"form","sourceId":"form-1","campaignId":"campaign-1","accountId":"account-1","contactId":"contact-1","brief":"Install office","dueDate":"2026-11-20"}"#;
        let (status, body, _) = roundtrip(
            addr,
            post(CREATE, "acme.example.test", Some("key-full"), None, full),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            r#"{"context":{"companyId":"company","userId":"owner"},"data":{"id":"lead-new","version":1}}"#
        );
        assert_eq!(
            probe.seen.lock().expect("seen").clone(),
            vec![Seen {
                kind: "create",
                lead_id: None,
                key: "key-full".into(),
            }]
        );
        server.abort();
    }
}
