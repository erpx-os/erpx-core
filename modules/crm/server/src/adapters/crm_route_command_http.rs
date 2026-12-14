//! Native exact-path `POST /crm` dispatch ingress.
//!
//! The retained TypeScript route classifies one POST body into the identity,
//! lead-create and native lead/opportunity branches; this router owns that
//! dispatch at the exact path by reusing the three existing sub-path
//! backends. Session, scope, purchase admission and the serializable owner
//! unit stay composition duties behind those backends; this router never
//! mints an actor, reads a database or falls back to TypeScript.
use crate::adapters::accounts_http::{CrmAccountCommandHttpBackend, CrmAccountCommandHttpRequest};
use crate::adapters::commands_http::{bounded, configure, error_response, parse_command, target};
use crate::adapters::leads_http::{CrmLeadCommandHttpBackend, CrmLeadCommandHttpRequest};
use crate::adapters::leads_intake_http::{CrmLeadIntakeHttpBackend, CrmLeadIntakeHttpRequest};
use crate::domain::accounts::{
    AccountCreateInput, AccountLinkFinanceActor, AccountLinkFinanceInput, ContactCreateInput,
    GuestLinkInput, GuestSharingInput, validate_account_create, validate_account_link_finance,
    validate_contact_create, validate_guest_link, validate_guest_sharing,
};
use crate::domain::crm_route_command::{CrmRouteCommand, crm_route_command};
use crate::domain::leads_native::{
    LeadChangeInput, LeadCreateInput, OpportunityChangeInput, native_lead_action,
    native_opportunity_action, not_native,
};
use erpx_platform_runtime_server::public::http_support::{
    Path, Request, Response, Router, State, routing::post,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Exact browser-origin target carrying the three existing CRM sub-path
/// backends the retained route dispatches to.
pub struct CrmRouteCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub identity_backend: Arc<dyn CrmAccountCommandHttpBackend>,
    pub intake_backend: Arc<dyn CrmLeadIntakeHttpBackend>,
    pub lead_backend: Arc<dyn CrmLeadCommandHttpBackend>,
}

struct CrmRouteCommandHttpState {
    targets: BTreeMap<(String, String), CrmRouteCommandHttpTarget>,
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "CRM_ROUTE_COMMAND_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn malformed() -> BusinessError {
    BusinessError::invalid(
        "CRM_COMMAND_REQUEST_INVALID",
        "Use one bounded CRM command.",
    )
}

fn identity_malformed() -> BusinessError {
    BusinessError::invalid(
        "CRM_IDENTITY_REQUEST_INVALID",
        "Use one bounded CRM identity command.",
    )
}

fn identity_not_native() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CRM_IDENTITY_ACTION_NOT_NATIVE",
        "The CRM identity command is not native yet.",
    )
}

fn create_malformed() -> BusinessError {
    BusinessError::invalid(
        "CRM_LEAD_INTAKE_REQUEST_INVALID",
        "Use one bounded CRM lead command.",
    )
}

/// Register one exact `host` + `holding_slug` dispatch target per Holding.
pub fn crm_route_command_http_router(
    targets: Vec<CrmRouteCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    let configured = configure(
        targets,
        "CRM_ROUTE_COMMAND_CONFIGURATION_INVALID",
        |target| {
            (
                target.host.as_str(),
                target.holding_slug.as_str(),
                target.origin.as_str(),
            )
        },
    )?;
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/crm",
            post(command_crm_route),
        )
        .with_state(Arc::new(CrmRouteCommandHttpState {
            targets: configured,
        })))
}

async fn command_crm_route(
    State(state): State<Arc<CrmRouteCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let found = target(&state.targets, request.headers(), &slug, malformed)?;
        let parsed = parse_command(request, &found.origin, malformed).await?;
        let host = found.host.clone();
        let holding_slug = found.holding_slug.clone();
        let headers = &parsed.headers;
        let key = &parsed.key;
        let body = &parsed.body;
        match crm_route_command(body)? {
            CrmRouteCommand::Identity => {
                // The retained route's zod parse strips its `domain`
                // discriminator before the identity post; mirror that strip.
                let mut stripped = body.clone();
                if let serde_json::Value::Object(map) = &mut stripped {
                    map.remove("domain");
                }
                let action = stripped
                    .get("action")
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(identity_malformed)?
                    .to_owned();
                let body = &stripped;
                let request = CrmAccountCommandHttpRequest {
                    host: &host,
                    holding_slug: &holding_slug,
                    headers,
                    key,
                    body,
                };
                let reply = match action.as_str() {
                    "create-account" => {
                        let input: AccountCreateInput = serde_json::from_value(body.clone())
                            .map_err(|_| identity_malformed())?;
                        validate_account_create(&input)?;
                        found.identity_backend.create_account(request).await?
                    }
                    "link-finance" => {
                        let input: AccountLinkFinanceInput = serde_json::from_value(body.clone())
                            .map_err(|_| identity_malformed())?;
                        let actor = AccountLinkFinanceActor {
                            user_id: String::new(),
                            company_id: String::new(),
                            branch_id: None,
                            department_id: None,
                            can_review: true,
                        };
                        validate_account_link_finance(&actor, &input)?;
                        found.identity_backend.link_finance(request).await?
                    }
                    "create-contact" => {
                        let input: ContactCreateInput = serde_json::from_value(body.clone())
                            .map_err(|_| identity_malformed())?;
                        validate_contact_create(&input)?;
                        found.identity_backend.create_contact(request).await?
                    }
                    "link-guest" => {
                        if body
                            .get("sharingEvidence")
                            .is_some_and(|value| value.is_null())
                        {
                            return Err(identity_malformed());
                        }
                        let input: GuestLinkInput = serde_json::from_value(body.clone())
                            .map_err(|_| identity_malformed())?;
                        validate_guest_link(&input)?;
                        found.identity_backend.link_guest(request).await?
                    }
                    "guest-sharing" => {
                        let input: GuestSharingInput = serde_json::from_value(body.clone())
                            .map_err(|_| identity_malformed())?;
                        validate_guest_sharing(&input)?;
                        found.identity_backend.guest_sharing(request).await?
                    }
                    _ => return Err(identity_not_native()),
                };
                Ok::<serde_json::Value, BusinessError>(reply.into_value())
            }
            CrmRouteCommand::CreateLead => {
                let _: LeadCreateInput =
                    serde_json::from_value(body.clone()).map_err(|_| create_malformed())?;
                let reply = found
                    .intake_backend
                    .create_lead(CrmLeadIntakeHttpRequest {
                        host: &host,
                        holding_slug: &holding_slug,
                        headers,
                        key,
                        lead_id: None,
                        body,
                    })
                    .await?;
                Ok(reply.into_value())
            }
            CrmRouteCommand::LeadChange {
                lead_id,
                body: stripped,
            } => {
                let input: LeadChangeInput =
                    serde_json::from_value(stripped.clone()).map_err(|_| malformed())?;
                if !native_lead_action(&input.action) {
                    return Err(not_native(&input.action));
                }
                let value = found
                    .lead_backend
                    .change_lead(CrmLeadCommandHttpRequest {
                        host: &host,
                        holding_slug: &holding_slug,
                        headers,
                        lead_id,
                        key,
                        body: &stripped,
                    })
                    .await?;
                Ok::<serde_json::Value, BusinessError>(serde_json::json!({"data": value}))
            }
            CrmRouteCommand::OpportunityChange {
                lead_id,
                body: stripped,
            } => {
                let input: OpportunityChangeInput =
                    serde_json::from_value(stripped.clone()).map_err(|_| malformed())?;
                if !native_opportunity_action(&input.action) {
                    return Err(not_native(&input.action));
                }
                let value = found
                    .lead_backend
                    .change_opportunity(CrmLeadCommandHttpRequest {
                        host: &host,
                        holding_slug: &holding_slug,
                        headers,
                        lead_id,
                        key,
                        body: &stripped,
                    })
                    .await?;
                Ok::<serde_json::Value, BusinessError>(serde_json::json!({"data": value}))
            }
        }
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::commands_http::{CommandHttpFuture, CrmCommandHttpReply};
    use crate::adapters::leads_http::CrmLeadCommandHttpFuture;
    use erpx_platform_runtime_server::public::http_support::serve;
    use serde_json::json;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Probe {
        seen: Mutex<Vec<String>>,
    }

    fn reply(label: &'static str) -> CrmCommandHttpReply {
        CrmCommandHttpReply {
            data: json!({"via": label}),
            context: json!({}),
        }
    }

    impl CrmAccountCommandHttpBackend for Probe {
        fn create_account<'a>(
            &'a self,
            _request: CrmAccountCommandHttpRequest<'a>,
        ) -> CommandHttpFuture<'a> {
            self.seen.lock().unwrap().push("create-account".into());
            Box::pin(async { Ok(reply("create-account")) })
        }
        fn link_finance<'a>(
            &'a self,
            _request: CrmAccountCommandHttpRequest<'a>,
        ) -> CommandHttpFuture<'a> {
            self.seen.lock().unwrap().push("link-finance".into());
            Box::pin(async { Ok(reply("link-finance")) })
        }
        fn create_contact<'a>(
            &'a self,
            _request: CrmAccountCommandHttpRequest<'a>,
        ) -> CommandHttpFuture<'a> {
            self.seen.lock().unwrap().push("create-contact".into());
            Box::pin(async { Ok(reply("create-contact")) })
        }
        fn link_guest<'a>(
            &'a self,
            _request: CrmAccountCommandHttpRequest<'a>,
        ) -> CommandHttpFuture<'a> {
            self.seen.lock().unwrap().push("link-guest".into());
            Box::pin(async { Ok(reply("link-guest")) })
        }
        fn guest_sharing<'a>(
            &'a self,
            _request: CrmAccountCommandHttpRequest<'a>,
        ) -> CommandHttpFuture<'a> {
            self.seen.lock().unwrap().push("guest-sharing".into());
            Box::pin(async { Ok(reply("guest-sharing")) })
        }
    }

    impl CrmLeadIntakeHttpBackend for Probe {
        fn create_lead<'a>(
            &'a self,
            _request: CrmLeadIntakeHttpRequest<'a>,
        ) -> CommandHttpFuture<'a> {
            self.seen.lock().unwrap().push("create-lead".into());
            Box::pin(async { Ok(reply("create-lead")) })
        }
        fn qualify_lead<'a>(
            &'a self,
            _request: CrmLeadIntakeHttpRequest<'a>,
        ) -> CommandHttpFuture<'a> {
            self.seen.lock().unwrap().push("qualify-lead".into());
            Box::pin(async { Ok(reply("qualify-lead")) })
        }
    }

    impl CrmLeadCommandHttpBackend for Probe {
        fn change_lead<'a>(
            &'a self,
            request: CrmLeadCommandHttpRequest<'a>,
        ) -> CrmLeadCommandHttpFuture<'a> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("lead:{}:{}", request.lead_id, request.body));
            Box::pin(async { Ok(json!({"id":"lead-1","version":2})) })
        }
        fn change_opportunity<'a>(
            &'a self,
            request: CrmLeadCommandHttpRequest<'a>,
        ) -> CrmLeadCommandHttpFuture<'a> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("opportunity:{}", request.lead_id));
            Box::pin(async { Ok(json!({"id":"lead-1","version":2})) })
        }
    }

    fn target(probe: Arc<Probe>) -> CrmRouteCommandHttpTarget {
        CrmRouteCommandHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            identity_backend: probe.clone(),
            intake_backend: probe.clone(),
            lead_backend: probe,
        }
    }

    #[test]
    fn router_requires_exact_distinct_targets() {
        let probe = Arc::new(Probe::default());
        assert!(crm_route_command_http_router(vec![target(probe.clone())]).is_ok());
        assert!(crm_route_command_http_router(vec![]).is_err());
        assert!(crm_route_command_http_router(vec![target(probe.clone()), target(probe)]).is_err());
    }

    fn post(body: &str) -> String {
        format!(
            "POST /api/v1/holdings/acme/crm HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nIdempotency-Key: key-one-1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        )
    }

    async fn roundtrip(addr: std::net::SocketAddr, raw: String) -> (u16, String) {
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
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        (status, body)
    }

    #[tokio::test]
    async fn dispatch_reaches_each_existing_backend() {
        let probe = Arc::new(Probe::default());
        let router = crm_route_command_http_router(vec![target(probe.clone())]).expect("router");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });

        let lead = r#"{"id":"lead-1","action":"reassign","expectedVersion":1,"reason":"Move","ownerId":"user-2","dueDate":"2026-03-01","extra":true}"#;
        let (status, body) = roundtrip(addr, post(lead)).await;
        assert_eq!(status, 200, "{body}");
        assert!(body.contains("\"data\":{\"id\":\"lead-1\""), "{body}");

        let identity = r#"{"domain":"identity","action":"create-account","kind":"business","name":"Acme Pty Ltd"}"#;
        let (status, body) = roundtrip(addr, post(identity)).await;
        assert_eq!(status, 200, "{body}");
        assert!(body.contains("create-account"), "{body}");

        let unknown = r#"{"id":"lead-1","action":"archive"}"#;
        let (status, body) = roundtrip(addr, post(unknown)).await;
        assert_eq!(status, 503, "{body}");
        assert!(body.contains("NATIVE_CRM_COMMAND_UNAVAILABLE"), "{body}");

        let create = r#"{"branchId":"branch-1","title":"New lead","contactName":"Ada","contactDetail":"ada@example.com","source":"referral","sourceEvidence":"Partner intro","brief":"Needs follow-up","dueDate":"2026-03-01"}"#;
        let (status, body) = roundtrip(addr, post(create)).await;
        assert_eq!(status, 200, "{body}");

        let opportunity = r#"{"domain":"opportunity","id":"lead-1","action":"lose","expectedVersion":1,"leadVersion":1,"reason":"Late","lossReason":"price"}"#;
        let (status, body) = roundtrip(addr, post(opportunity)).await;
        assert_eq!(status, 200, "{body}");
        assert!(body.contains("\"data\":{\"id\":\"lead-1\""), "{body}");

        server.abort();
        let seen = probe.seen.lock().unwrap().clone();
        assert_eq!(seen.len(), 4, "{seen:?}");
        assert!(seen[0].starts_with("lead:lead-1:"), "{seen:?}");
        assert!(!seen[0].contains("extra"), "{seen:?}");
        assert_eq!(seen[1], "create-account");
        assert_eq!(seen[2], "create-lead");
        assert_eq!(seen[3], "opportunity:lead-1");
    }
}
