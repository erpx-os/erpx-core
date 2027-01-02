//! Native exact-path `POST /marketing` dispatch ingress.
//!
//! The retained TypeScript route classifies one POST body into the native
//! attempts (candidate engagement, campaign create, asset review/create,
//! candidate create) and the retained fallbacks (campaign link-cost,
//! candidate CRM handoff, the remaining string-`id` changes and creates);
//! this router owns that dispatch at the exact path by reusing the
//! existing lead-command backend and its typed parsers. Campaign
//! link-cost and candidate handoff stay fail-closed backend methods
//! until composition binds their statement-commit / CRM-transaction
//! ports. Session, scope, purchase admission and the serializable owner
//! unit remain composition duties behind the backend; this router never
//! mints an actor, reads a database or falls back to TypeScript.
use crate::lead_candidates::adapters::lead_candidate_command_http::{
    ASSET_BODY_LIMIT, CANDIDATE_BODY_LIMIT, COMMAND_BODY_LIMIT, MarketingAssetReviewHttpRequest,
    MarketingCommandHttpRequest, MarketingLeadCommandHttpBackend, MarketingLeadCommandHttpRequest,
    parse_asset_create, parse_asset_review, parse_campaign_create, parse_candidate_create,
    parse_command, parse_engagement, parse_handoff, parse_link_cost,
};
use crate::workspace::domain::marketing_route_command::{MarketingRouteCommand, marketing_route_command};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Exact browser-origin target carrying the existing Marketing
/// lead-command backend the retained route dispatches to.
pub struct MarketingRouteCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn MarketingLeadCommandHttpBackend>,
}

struct MarketingRouteCommandHttpState {
    targets: BTreeMap<(String, String), MarketingRouteCommandHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn malformed() -> BusinessError {
    BusinessError::invalid(
        "MARKETING_COMMAND_REQUEST_INVALID",
        "Use one bounded Marketing command.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "MARKETING_ROUTE_COMMAND_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn body_too_large() -> BusinessError {
    BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller Marketing command.")
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(malformed());
    }
    first
        .map(|value| value.to_str().map_err(|_| malformed()))
        .transpose()
}

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (rest, None),
        };
        !host.is_empty()
            && !host
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
            && port.is_none_or(|port| {
                (1..=5).contains(&port.chars().count()) && port.bytes().all(|byte| byte.is_ascii_digit())
            })
    })
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

fn status(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn error_response(error: BusinessError) -> Response {
    (
        status(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn bounded(body: serde_json::Value) -> Response {
    let mut response = (StatusCode::OK, Json(body)).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

fn target<'a>(
    state: &'a MarketingRouteCommandHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a MarketingRouteCommandHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

fn branch_limit(command: &MarketingRouteCommand<'_>) -> usize {
    match command {
        MarketingRouteCommand::CandidateCreate { .. } => CANDIDATE_BODY_LIMIT,
        MarketingRouteCommand::AssetCreate { .. } => ASSET_BODY_LIMIT,
        _ => COMMAND_BODY_LIMIT,
    }
}

/// Register one exact `host` + `holding_slug` dispatch target per Holding.
pub fn marketing_route_command_http_router(
    targets: Vec<MarketingRouteCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/marketing",
            post(command_marketing_route),
        )
        .with_state(Arc::new(MarketingRouteCommandHttpState {
            targets: configured,
        })))
}

async fn command_marketing_route(
    State(state): State<Arc<MarketingRouteCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let found = target(&state, request.headers(), &slug)?;
        let parsed = parse_command(request, &found.origin, ASSET_BODY_LIMIT).await?;
        let command = marketing_route_command(&parsed.body)?;
        if parsed.body_len > branch_limit(&command) {
            return Err(body_too_large());
        }
        let host = &found.host;
        let holding_slug = &found.holding_slug;
        let headers = &parsed.headers;
        let key = &parsed.key;
        match command {
            MarketingRouteCommand::RecordEngagement { candidate_id, body } => {
                parse_engagement(&body)?;
                let candidate_id = RecordId::new(candidate_id)?;
                found
                    .backend
                    .record_engagement(MarketingLeadCommandHttpRequest {
                        host,
                        holding_slug,
                        headers,
                        candidate_id: candidate_id.as_str(),
                        key,
                        body: &body,
                    })
                    .await
            }
            MarketingRouteCommand::CampaignCreate { body } => {
                let input = parse_campaign_create(&body)?;
                let normalized = serde_json::json!({"code": input.code(), "name": input.name()});
                found
                    .backend
                    .create_campaign(MarketingCommandHttpRequest {
                        host,
                        holding_slug,
                        headers,
                        key,
                        body: &normalized,
                    })
                    .await
            }
            MarketingRouteCommand::CampaignLinkCost { body } => {
                let normalized = parse_link_cost(&body)?;
                found
                    .backend
                    .link_campaign_cost(MarketingCommandHttpRequest {
                        host,
                        holding_slug,
                        headers,
                        key,
                        body: &normalized,
                    })
                    .await
            }
            MarketingRouteCommand::AssetCreate { body } => {
                let input = parse_asset_create(&body)?;
                let normalized = serde_json::to_value(input).map_err(|_| malformed())?;
                found
                    .backend
                    .create_asset(MarketingCommandHttpRequest {
                        host,
                        holding_slug,
                        headers,
                        key,
                        body: &normalized,
                    })
                    .await
            }
            MarketingRouteCommand::AssetReview { asset_id, body } => {
                let asset_id = RecordId::new(asset_id)?;
                let input = parse_asset_review(&body, asset_id.as_str())?;
                let normalized = serde_json::to_value(input).map_err(|_| malformed())?;
                found
                    .backend
                    .review_asset(MarketingAssetReviewHttpRequest {
                        host,
                        holding_slug,
                        headers,
                        asset_id: asset_id.as_str(),
                        key,
                        body: &normalized,
                    })
                    .await
            }
            MarketingRouteCommand::CandidateCreate { body } => {
                let input = parse_candidate_create(&body)?;
                let normalized = serde_json::to_value(input).map_err(|_| malformed())?;
                found
                    .backend
                    .create_candidate(MarketingCommandHttpRequest {
                        host,
                        holding_slug,
                        headers,
                        key,
                        body: &normalized,
                    })
                    .await
            }
            MarketingRouteCommand::CandidateHandoff { candidate_id, body } => {
                parse_handoff(&body)?;
                let candidate_id = RecordId::new(candidate_id)?;
                found
                    .backend
                    .handoff_candidate(MarketingLeadCommandHttpRequest {
                        host,
                        holding_slug,
                        headers,
                        candidate_id: candidate_id.as_str(),
                        key,
                        body: &body,
                    })
                    .await
            }
        }
    }
    .await;
    match result {
        Ok(reply) => bounded(reply),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lead_candidates::adapters::lead_candidate_command_http::MarketingLeadCommandHttpFuture;
    use erpx_platform_runtime_server::public::http_support::serve;
    use serde_json::json;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Probe {
        seen: Mutex<Vec<String>>,
    }

    fn ok() -> MarketingLeadCommandHttpFuture<'static> {
        Box::pin(async { Ok(json!({"id":"x-1","version":1})) })
    }

    impl Probe {
        fn record(&self, label: String) {
            self.seen.lock().unwrap().push(label);
        }
    }

    impl MarketingLeadCommandHttpBackend for Probe {
        fn record_engagement<'a>(
            &'a self,
            request: MarketingLeadCommandHttpRequest<'a>,
        ) -> MarketingLeadCommandHttpFuture<'a> {
            self.record(format!("engagement:{}", request.candidate_id));
            ok()
        }

        fn create_campaign<'a>(
            &'a self,
            request: MarketingCommandHttpRequest<'a>,
        ) -> MarketingLeadCommandHttpFuture<'a> {
            self.record(format!("campaign-create:{}", request.body));
            ok()
        }

        fn create_candidate<'a>(
            &'a self,
            request: MarketingCommandHttpRequest<'a>,
        ) -> MarketingLeadCommandHttpFuture<'a> {
            self.record(format!("candidate-create:{}", request.body));
            ok()
        }

        fn create_asset<'a>(
            &'a self,
            request: MarketingCommandHttpRequest<'a>,
        ) -> MarketingLeadCommandHttpFuture<'a> {
            self.record(format!("asset-create:{}", request.body));
            ok()
        }

        fn review_asset<'a>(
            &'a self,
            request: MarketingAssetReviewHttpRequest<'a>,
        ) -> MarketingLeadCommandHttpFuture<'a> {
            self.record(format!(
                "asset-review:{}:{}",
                request.asset_id, request.body
            ));
            ok()
        }

        fn link_campaign_cost<'a>(
            &'a self,
            request: MarketingCommandHttpRequest<'a>,
        ) -> MarketingLeadCommandHttpFuture<'a> {
            self.record(format!("campaign-link-cost:{}", request.body));
            ok()
        }

        fn handoff_candidate<'a>(
            &'a self,
            request: MarketingLeadCommandHttpRequest<'a>,
        ) -> MarketingLeadCommandHttpFuture<'a> {
            self.record(format!("handoff:{}", request.candidate_id));
            ok()
        }
    }

    fn target(probe: Arc<Probe>) -> MarketingRouteCommandHttpTarget {
        MarketingRouteCommandHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: probe,
        }
    }

    #[test]
    fn router_requires_exact_distinct_targets() {
        let probe = Arc::new(Probe::default());
        assert!(marketing_route_command_http_router(vec![target(probe.clone())]).is_ok());
        assert!(marketing_route_command_http_router(vec![]).is_err());
        assert!(
            marketing_route_command_http_router(vec![target(probe.clone()), target(probe)])
                .is_err()
        );
    }

    fn post(body: &str) -> String {
        format!(
            "POST /api/v1/holdings/acme/marketing HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nIdempotency-Key: key-one-1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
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
        let router =
            marketing_route_command_http_router(vec![target(probe.clone())]).expect("router");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });

        for body in [
            r#"{"entity":"candidate","id":"candidate-1","action":"record-engagement","expectedVersion":2,"eventType":"email-open","channel":"email","reason":"Opened the follow-up"}"#,
            r#"{"entity":"campaign","action":"create","code":"SPRING26","name":"Spring campaign"}"#,
            r#"{"entity":"asset","id":"asset-1","action":"activate","expectedVersion":1,"reason":"Approved profile"}"#,
            r#"{"entity":"asset","kind":"form","name":"Spring form","configuration":{"consentRequired":true},"preview":{}}"#,
            r#"{"entity":"candidate","formId":"form-1","formVersion":1,"branchId":"branch-1","contactName":"Ada","contactDetail":"ada@example.com","consentEvidence":"Signed consent","attribution":{"source":"spring"},"brief":"Needs follow-up"}"#,
            r#"{"entity":"campaign","action":"link-cost","campaignId":"campaign-1","journalLineId":"journal-1","evidence":"Spring spend"}"#,
            r#"{"entity":"candidate","id":"candidate-1","action":"handoff","expectedVersion":1,"reason":"Consent reviewed","dueDate":"2026-03-08"}"#,
        ] {
            let (status, text) = roundtrip(addr, post(body)).await;
            assert_eq!(status, 200, "{body} -> {text}");
        }

        let no_key = "POST /api/v1/holdings/acme/marketing HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}";
        let (status, text) = roundtrip(addr, no_key.to_owned()).await;
        assert_eq!(status, 422, "{text}");
        assert!(text.contains("COMMAND_KEY_REQUIRED"), "{text}");

        let (status, text) = roundtrip(
            addr,
            post(r#"{"entity":"asset","kind":"form","name":"Spring form","configuration":{}}"#),
        )
        .await;
        assert_eq!(status, 422, "{text}");
        assert!(text.contains("MARKETING_ASSET_INPUT_INVALID"), "{text}");

        let (status, text) = roundtrip(
            addr,
            post(r#"{"entity":"campaign","action":"archive","campaignId":"campaign-1"}"#),
        )
        .await;
        assert_eq!(status, 422, "{text}");
        assert!(text.contains("MARKETING_COMMAND_REQUEST_INVALID"), "{text}");

        let (status, text) = roundtrip(
            addr,
            post(r#"{"entity":"asset","id":"asset-1","action":"handoff","expectedVersion":1,"reason":"Wrong kind"}"#),
        )
        .await;
        assert_eq!(status, 409, "{text}");
        assert!(text.contains("\"CONFLICT\""), "{text}");

        server.abort();
        let seen = probe.seen.lock().unwrap().clone();
        assert_eq!(seen.len(), 7, "{seen:?}");
        assert_eq!(seen[0], "engagement:candidate-1");
        assert!(seen[1].starts_with("campaign-create:"), "{seen:?}");
        assert!(seen[1].contains("SPRING26"), "{seen:?}");
        assert!(seen[2].starts_with("asset-review:asset-1:"), "{seen:?}");
        assert!(seen[2].contains("activate"), "{seen:?}");
        assert!(seen[3].starts_with("asset-create:"), "{seen:?}");
        assert!(seen[3].contains("\"form\""), "{seen:?}");
        assert!(seen[4].starts_with("candidate-create:"), "{seen:?}");
        assert!(seen[4].contains("form-1"), "{seen:?}");
        assert!(seen[5].starts_with("campaign-link-cost:"), "{seen:?}");
        assert!(seen[5].contains("journal-1"), "{seen:?}");
        assert_eq!(seen[6], "handoff:candidate-1");
    }
}
