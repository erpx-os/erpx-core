//! Native CRM account identity command HTTP ingress.
//!
//! Transport facts only: a registered Host/Holding target, the exact browser
//! Origin, one `Idempotency-Key`, a bounded typed identity body and
//! business-error mapping. Current Account session resolution, selected
//! Company/branch/department scope, current IAM authority, package purchase
//! admission, the Finance customer witness, owner CAS effects and Workflow
//! receipts/audit/outbox remain composition responsibilities behind
//! [`CrmAccountCommandHttpBackend`].
//!
//! The owner-complete actions are `create-account`, `link-finance`,
//! `create-contact`, `link-guest` and `guest-sharing`. Any other action fails
//! closed with `CRM_IDENTITY_ACTION_NOT_NATIVE`; there is no TypeScript writer
//! fallback behind this router.
use crate::adapters::commands_http::{
    CommandHttpFuture, CrmCommandHttpReply, bounded, configure, error_response, parse_command,
    target,
};
use crate::domain::accounts::{
    AccountCreateInput, AccountLinkFinanceActor, AccountLinkFinanceInput, ContactCreateInput,
    GuestLinkInput, GuestSharingInput, validate_account_create, validate_account_link_finance,
    validate_contact_create, validate_guest_link, validate_guest_sharing,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, Path, Request, Response, Router, State, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use std::collections::BTreeMap;
use std::sync::Arc;

pub struct CrmAccountCommandHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub body: &'a serde_json::Value,
}

/// Composition-owned Account session, scope, authority, purchase, Finance
/// witness and owner transaction adapter. The router never mints a session,
/// actor, Company, permission, customer or entitlement.
pub trait CrmAccountCommandHttpBackend: Send + Sync {
    fn create_account<'a>(
        &'a self,
        request: CrmAccountCommandHttpRequest<'a>,
    ) -> CommandHttpFuture<'a>;
    fn link_finance<'a>(
        &'a self,
        request: CrmAccountCommandHttpRequest<'a>,
    ) -> CommandHttpFuture<'a>;
    fn create_contact<'a>(
        &'a self,
        request: CrmAccountCommandHttpRequest<'a>,
    ) -> CommandHttpFuture<'a>;
    fn link_guest<'a>(&'a self, request: CrmAccountCommandHttpRequest<'a>)
    -> CommandHttpFuture<'a>;
    fn guest_sharing<'a>(
        &'a self,
        request: CrmAccountCommandHttpRequest<'a>,
    ) -> CommandHttpFuture<'a>;
}

pub struct CrmAccountCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn CrmAccountCommandHttpBackend>,
}

struct CrmAccountCommandHttpState {
    targets: BTreeMap<(String, String), CrmAccountCommandHttpTarget>,
}

fn malformed() -> BusinessError {
    BusinessError::invalid(
        "CRM_IDENTITY_REQUEST_INVALID",
        "Use one bounded CRM identity command.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "CRM_IDENTITY_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn not_native() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CRM_IDENTITY_ACTION_NOT_NATIVE",
        "The CRM identity command is not native yet.",
    )
}

pub fn crm_account_command_http_router(
    targets: Vec<CrmAccountCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    let configured = configure(targets, "CRM_IDENTITY_CONFIGURATION_INVALID", |target| {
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
            "/api/v1/holdings/{holding_slug}/crm/identity/changes",
            post(change_identity),
        )
        .with_state(Arc::new(CrmAccountCommandHttpState {
            targets: configured,
        })))
}

async fn change_identity(
    State(state): State<Arc<CrmAccountCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state.targets, request.headers(), &slug, malformed)?;
        let parsed = parse_command(request, &target.origin, malformed).await?;
        let action = parsed
            .body
            .get("action")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(malformed)?;
        let reply = match action {
            "create-account" => {
                let input: AccountCreateInput =
                    serde_json::from_value(parsed.body.clone()).map_err(|_| malformed())?;
                validate_account_create(&input)?;
                target
                    .backend
                    .create_account(CrmAccountCommandHttpRequest {
                        host: &target.host,
                        holding_slug: &target.holding_slug,
                        headers: &parsed.headers,
                        key: &parsed.key,
                        body: &parsed.body,
                    })
                    .await?
            }
            "link-finance" => {
                let input: AccountLinkFinanceInput =
                    serde_json::from_value(parsed.body.clone()).map_err(|_| malformed())?;
                // Input bounds only; reviewer authority stays with the backend.
                let actor = AccountLinkFinanceActor {
                    user_id: String::new(),
                    company_id: String::new(),
                    branch_id: None,
                    department_id: None,
                    can_review: true,
                };
                validate_account_link_finance(&actor, &input)?;
                target
                    .backend
                    .link_finance(CrmAccountCommandHttpRequest {
                        host: &target.host,
                        holding_slug: &target.holding_slug,
                        headers: &parsed.headers,
                        key: &parsed.key,
                        body: &parsed.body,
                    })
                    .await?
            }
            "create-contact" => {
                let input: ContactCreateInput =
                    serde_json::from_value(parsed.body.clone()).map_err(|_| malformed())?;
                validate_contact_create(&input)?;
                target
                    .backend
                    .create_contact(CrmAccountCommandHttpRequest {
                        host: &target.host,
                        holding_slug: &target.holding_slug,
                        headers: &parsed.headers,
                        key: &parsed.key,
                        body: &parsed.body,
                    })
                    .await?
            }
            "link-guest" => {
                if parsed
                    .body
                    .get("sharingEvidence")
                    .is_some_and(serde_json::Value::is_null)
                {
                    return Err(malformed());
                }
                let input: GuestLinkInput =
                    serde_json::from_value(parsed.body.clone()).map_err(|_| malformed())?;
                validate_guest_link(&input)?;
                target
                    .backend
                    .link_guest(CrmAccountCommandHttpRequest {
                        host: &target.host,
                        holding_slug: &target.holding_slug,
                        headers: &parsed.headers,
                        key: &parsed.key,
                        body: &parsed.body,
                    })
                    .await?
            }
            "guest-sharing" => {
                let input: GuestSharingInput =
                    serde_json::from_value(parsed.body.clone()).map_err(|_| malformed())?;
                validate_guest_sharing(&input)?;
                target
                    .backend
                    .guest_sharing(CrmAccountCommandHttpRequest {
                        host: &target.host,
                        holding_slug: &target.holding_slug,
                        headers: &parsed.headers,
                        key: &parsed.key,
                        body: &parsed.body,
                    })
                    .await?
            }
            _ => return Err(not_native()),
        };
        Ok::<CrmCommandHttpReply, BusinessError>(reply)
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
    use erpx_platform_runtime_server::public::http_support::serve;
    use std::sync::Mutex;

    struct Probe {
        seen: Arc<Mutex<Vec<&'static str>>>,
    }

    fn reply(data: serde_json::Value) -> CrmCommandHttpReply {
        CrmCommandHttpReply {
            data,
            context: serde_json::json!({"companyId": "company", "userId": "user"}),
        }
    }

    impl CrmAccountCommandHttpBackend for Probe {
        fn create_account<'a>(
            &'a self,
            request: CrmAccountCommandHttpRequest<'a>,
        ) -> CommandHttpFuture<'a> {
            Box::pin(async move {
                self.seen.lock().unwrap().push("create-account");
                Ok(reply(serde_json::json!({
                    "id": format!("account-{}", request.key.as_str()), "version": 1
                })))
            })
        }
        fn link_finance<'a>(
            &'a self,
            request: CrmAccountCommandHttpRequest<'a>,
        ) -> CommandHttpFuture<'a> {
            Box::pin(async move {
                self.seen.lock().unwrap().push("link-finance");
                Ok(reply(serde_json::json!({
                    "id": request.body["accountId"].clone(), "version": 2
                })))
            })
        }
        fn create_contact<'a>(
            &'a self,
            request: CrmAccountCommandHttpRequest<'a>,
        ) -> CommandHttpFuture<'a> {
            Box::pin(async move {
                self.seen.lock().unwrap().push("create-contact");
                Ok(reply(serde_json::json!({
                    "id": format!("contact-{}", request.key.as_str()), "version": 1
                })))
            })
        }
        fn link_guest<'a>(
            &'a self,
            request: CrmAccountCommandHttpRequest<'a>,
        ) -> CommandHttpFuture<'a> {
            Box::pin(async move {
                self.seen.lock().unwrap().push("link-guest");
                Ok(reply(serde_json::json!({
                    "id": format!("guest-link-{}", request.key.as_str()), "version": 1
                })))
            })
        }
        fn guest_sharing<'a>(
            &'a self,
            request: CrmAccountCommandHttpRequest<'a>,
        ) -> CommandHttpFuture<'a> {
            Box::pin(async move {
                self.seen.lock().unwrap().push("guest-sharing");
                Ok(reply(serde_json::json!({
                    "id": request.body["linkId"].clone(), "version": 2
                })))
            })
        }
    }

    struct Fail;

    impl CrmAccountCommandHttpBackend for Fail {
        fn create_account<'a>(
            &'a self,
            _request: CrmAccountCommandHttpRequest<'a>,
        ) -> CommandHttpFuture<'a> {
            Box::pin(async {
                Err(BusinessError::new(
                    FailureKind::Conflict,
                    "CRM_IDENTITY_VERSION_CONFLICT",
                    "The identity record changed.",
                ))
            })
        }
        fn link_finance<'a>(
            &'a self,
            _request: CrmAccountCommandHttpRequest<'a>,
        ) -> CommandHttpFuture<'a> {
            Box::pin(async { Err(not_native()) })
        }
        fn create_contact<'a>(
            &'a self,
            _request: CrmAccountCommandHttpRequest<'a>,
        ) -> CommandHttpFuture<'a> {
            Box::pin(async { Err(not_native()) })
        }
        fn link_guest<'a>(
            &'a self,
            _request: CrmAccountCommandHttpRequest<'a>,
        ) -> CommandHttpFuture<'a> {
            Box::pin(async { Err(not_native()) })
        }
        fn guest_sharing<'a>(
            &'a self,
            _request: CrmAccountCommandHttpRequest<'a>,
        ) -> CommandHttpFuture<'a> {
            Box::pin(async { Err(not_native()) })
        }
    }

    const PATH: &str = "/api/v1/holdings/acme/crm/identity/changes";
    const CONTEXT: &str = r#""context":{"companyId":"company","userId":"user"}"#;

    fn router(backend: Arc<dyn CrmAccountCommandHttpBackend>) -> Router {
        crm_account_command_http_router(vec![CrmAccountCommandHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }])
        .unwrap()
    }

    async fn serve_router(router: Router) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        (addr, server)
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        (
            status,
            text.split("\r\n\r\n").nth(1).unwrap_or("").to_string(),
        )
    }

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

    #[tokio::test]
    async fn exact_bodies_for_each_action_and_error_branch() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (addr, server) = serve_router(router(Arc::new(Probe { seen: seen.clone() }))).await;

        for (key, payload, expected) in [
            (
                "key-acc-1",
                r#"{"action":"create-account","kind":"business","name":"Acme Pty Ltd"}"#,
                format!(r#"{{{CONTEXT},"data":{{"id":"account-key-acc-1","version":1}}}}"#),
            ),
            (
                "key-fin-1",
                r#"{"action":"link-finance","accountId":"account-1","customerId":"customer-1","expectedVersion":1,"evidence":"Reviewed customer"}"#,
                format!(r#"{{{CONTEXT},"data":{{"id":"account-1","version":2}}}}"#),
            ),
            (
                "key-con-1",
                r#"{"action":"create-contact","accountId":"account-1","name":"Front Desk","detail":"Reception contact"}"#,
                format!(r#"{{{CONTEXT},"data":{{"id":"contact-key-con-1","version":1}}}}"#),
            ),
            (
                "key-gue-1",
                r#"{"action":"link-guest","contactId":"contact-1","guestId":"guest-1","propertyId":"property-1","evidence":"Confirmed stay"}"#,
                format!(r#"{{{CONTEXT},"data":{{"id":"guest-link-key-gue-1","version":1}}}}"#),
            ),
            (
                "key-sha-1",
                r#"{"action":"guest-sharing","linkId":"guest-link-1","expectedVersion":1,"state":"revoked","evidence":"Review completed"}"#,
                format!(r#"{{{CONTEXT},"data":{{"id":"guest-link-1","version":2}}}}"#),
            ),
        ] {
            let (status, body) = http(
                addr,
                post(
                    PATH,
                    "acme.example.test",
                    Some(key),
                    Some("https://acme.example.test"),
                    payload,
                ),
            )
            .await;
            assert_eq!(status, 200, "{payload} -> {body}");
            assert_eq!(body, expected, "{payload}");
        }
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                "create-account",
                "link-finance",
                "create-contact",
                "link-guest",
                "guest-sharing"
            ]
        );

        let valid = r#"{"action":"create-account","kind":"business","name":"Acme Pty Ltd"}"#;
        for (label, status, body_expected, raw) in [
            (
                "missing key",
                422,
                r#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"Idempotency-Key is required."}}"#,
                post(PATH, "acme.example.test", None, None, valid),
            ),
            (
                "bad origin",
                403,
                r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#,
                post(
                    PATH,
                    "acme.example.test",
                    Some("key-err-1"),
                    Some("https://evil.example.test"),
                    valid,
                ),
            ),
            (
                "unknown holding",
                404,
                r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
                post(
                    "/api/v1/holdings/other/crm/identity/changes",
                    "acme.example.test",
                    Some("key-err-1"),
                    None,
                    valid,
                ),
            ),
            (
                "unknown action",
                503,
                r#"{"error":{"code":"CRM_IDENTITY_ACTION_NOT_NATIVE","message":"The CRM identity command is not native yet."}}"#,
                post(
                    PATH,
                    "acme.example.test",
                    Some("key-err-1"),
                    None,
                    r#"{"action":"delete-everything"}"#,
                ),
            ),
            (
                "extra field",
                422,
                r#"{"error":{"code":"CRM_IDENTITY_REQUEST_INVALID","message":"Use one bounded CRM identity command."}}"#,
                post(
                    PATH,
                    "acme.example.test",
                    Some("key-err-1"),
                    None,
                    r#"{"action":"create-account","kind":"business","name":"Acme Pty Ltd","extra":true}"#,
                ),
            ),
            (
                "bad kind",
                422,
                r#"{"error":{"code":"CRM_ACCOUNT_KIND_INVALID","message":"Choose a business or individual account kind."}}"#,
                post(
                    PATH,
                    "acme.example.test",
                    Some("key-err-1"),
                    None,
                    r#"{"action":"create-account","kind":"organization","name":"Acme Pty Ltd"}"#,
                ),
            ),
            (
                "short name",
                422,
                r#"{"error":{"code":"CRM_ACCOUNT_INPUT_INVALID","message":"Use a bounded CRM account name of 2 to 160 characters."}}"#,
                post(
                    PATH,
                    "acme.example.test",
                    Some("key-err-1"),
                    None,
                    r#"{"action":"create-account","kind":"business","name":"a"}"#,
                ),
            ),
            (
                "zero expected version",
                422,
                r#"{"error":{"code":"CRM_ACCOUNT_INPUT_INVALID","message":"Use a bounded Finance customer link with review evidence."}}"#,
                post(
                    PATH,
                    "acme.example.test",
                    Some("key-err-1"),
                    None,
                    r#"{"action":"link-finance","accountId":"a1","customerId":"c1","expectedVersion":0,"evidence":"Reviewed customer"}"#,
                ),
            ),
            (
                "short contact detail",
                422,
                r#"{"error":{"code":"CRM_IDENTITY_INPUT_INVALID","message":"Use a bounded CRM identity command."}}"#,
                post(
                    PATH,
                    "acme.example.test",
                    Some("key-err-1"),
                    None,
                    r#"{"action":"create-contact","accountId":"a1","name":"Front Desk","detail":"ab"}"#,
                ),
            ),
            (
                "null sharing evidence",
                422,
                r#"{"error":{"code":"CRM_IDENTITY_REQUEST_INVALID","message":"Use one bounded CRM identity command."}}"#,
                post(
                    PATH,
                    "acme.example.test",
                    Some("key-err-1"),
                    None,
                    r#"{"action":"link-guest","contactId":"c1","guestId":"g1","propertyId":"p1","evidence":"Confirmed stay","sharingEvidence":null}"#,
                ),
            ),
            (
                "pending sharing state",
                422,
                r#"{"error":{"code":"CRM_IDENTITY_INPUT_INVALID","message":"Use a bounded CRM identity command."}}"#,
                post(
                    PATH,
                    "acme.example.test",
                    Some("key-err-1"),
                    None,
                    r#"{"action":"guest-sharing","linkId":"l1","expectedVersion":1,"state":"pending","evidence":"Review completed"}"#,
                ),
            ),
        ] {
            let (actual_status, body) = http(addr, raw).await;
            assert_eq!(actual_status, status, "{label}");
            assert_eq!(body, body_expected, "{label}");
        }
        assert_eq!(
            seen.lock().unwrap().len(),
            5,
            "errors must not reach backend"
        );

        let (status, _) = http(
            addr,
            format!("GET {PATH} HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n"),
        )
        .await;
        assert_eq!(status, 405);
        server.abort();
    }

    #[tokio::test]
    async fn backend_business_error_passes_through_exactly() {
        let (addr, server) = serve_router(router(Arc::new(Fail))).await;
        let (status, body) = http(
            addr,
            post(
                PATH,
                "acme.example.test",
                Some("key-acc-1"),
                None,
                r#"{"action":"create-account","kind":"business","name":"Acme Pty Ltd"}"#,
            ),
        )
        .await;
        assert_eq!(status, 409);
        assert_eq!(
            body,
            r#"{"error":{"code":"CRM_IDENTITY_VERSION_CONFLICT","message":"The identity record changed."}}"#
        );
        server.abort();
    }
}
