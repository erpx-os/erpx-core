//! Native HTTP ingress for the Finance-owned Assets accounting commands.
//!
//! The retained Next POST handlers under
//! `holdings/{holding_slug}/assets/financial-assets` dispatch nine command
//! kinds: create, the four posting-reference setups (charts, accounts,
//! periods, rates), edit/cancel/recognize, disposal preparation and the
//! disposal post/cancel decisions. This module registers exactly those POST
//! dispatch shapes; the GET shapes live in `financial_assets_http`. Like
//! `asset_http`, transport facts only (exact Host/Holding/Company target,
//! exact Origin, Idempotency-Key, bounded JSON) live here and session, scope,
//! schema validation and the serializable Finance owner unit are supplied by
//! the composition backend implementing [`AssetAccountingBackend`]. A request
//! can never supply SQL, another Company or another Holding.
use super::native_asset_read::domain;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router,
    State, StatusCode, header, json, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;
const RESERVED: [&str; 6] = ["prerequisites", "charts", "accounts", "periods", "rates", "disposals"];
const IDEMPOTENCY_KEY: HeaderName = HeaderName::from_static("idempotency-key");

/// One retained POST dispatch shape. `id` segments are the asset/disposal
/// identifiers from the path; the body is never inspected for routing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccountingCommand {
    Create,
    CreateChart,
    CreateAccount,
    CreatePeriod,
    ConfirmRate,
    Edit(String),
    Cancel(String),
    Recognize(String),
    PrepareDisposal(String),
    DecideDisposal {
        disposal_id: String,
        decision: DisposalDecision,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisposalDecision {
    Post,
    Cancel,
}

fn valid_id(segment: &str) -> Option<String> {
    // Mirror the retained catch-all dispatch: any non-reserved segment is
    // an id. Length/control shape is not a transport rejection; a missing
    // id resolves in the Finance owner backend (`ASSET_NOT_FOUND` /
    // `ASSET_DISPOSAL_NOT_FOUND`), exactly as the TS lookup does.
    (!segment.is_empty() && !RESERVED.contains(&segment)).then(|| segment.to_owned())
}

/// Mirror the retained catch-all dispatch: reference setups are single
/// reserved segments, asset actions are `{id}/{edit|cancel|recognize|disposals}`
/// with a non-reserved id, and decisions are `disposals/{id}/{post|cancel}`.
pub fn parse_accounting_command(subpath: &str) -> Option<AccountingCommand> {
    let parts: Vec<&str> = subpath.split('/').filter(|part| !part.is_empty()).collect();
    match parts.as_slice() {
        [] => Some(AccountingCommand::Create),
        ["charts"] => Some(AccountingCommand::CreateChart),
        ["accounts"] => Some(AccountingCommand::CreateAccount),
        ["periods"] => Some(AccountingCommand::CreatePeriod),
        ["rates"] => Some(AccountingCommand::ConfirmRate),
        [id, action] => {
            let id = valid_id(id)?;
            match *action {
                "edit" => Some(AccountingCommand::Edit(id)),
                "cancel" => Some(AccountingCommand::Cancel(id)),
                "recognize" => Some(AccountingCommand::Recognize(id)),
                "disposals" => Some(AccountingCommand::PrepareDisposal(id)),
                _ => None,
            }
        }
        ["disposals", id, decision] => {
            let disposal_id = valid_id(id)?;
            match *decision {
                "post" => Some(AccountingCommand::DecideDisposal {
                    disposal_id,
                    decision: DisposalDecision::Post,
                }),
                "cancel" => Some(AccountingCommand::DecideDisposal {
                    disposal_id,
                    decision: DisposalDecision::Cancel,
                }),
                _ => None,
            }
        }
        _ => None,
    }
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unknown_action() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Unknown Assets financial action.",
    )
}

fn forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn invalid_request() -> BusinessError {
    BusinessError::invalid(
        "ASSETS_FINANCIAL_REQUEST_INVALID",
        "Use one unambiguous Assets financial command request.",
    )
}

pub type AssetAccountingFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct AssetAccountingCommandRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub company: &'a str,
    pub headers: &'a HeaderMap,
    pub command: &'a AccountingCommand,
    /// Bounded raw JSON bytes, already proven parseable by transport. The
    /// composition backend owns schema validation and the owner unit.
    pub body: &'a [u8],
    pub key: &'a CommandKey,
}

/// Composition-owned session/scope/schema/owner-unit port. Implementations
/// mint no actor or Company; the Company is the registered target Company.
pub trait AssetAccountingBackend: Send + Sync {
    fn command<'a>(
        &'a self,
        request: AssetAccountingCommandRequest<'a>,
    ) -> AssetAccountingFuture<'a, serde_json::Value>;
}

/// One registered Holding target. Host, path slug, Company and exact browser
/// Origin must all match before the backend is reached.
pub struct AssetAccountingTarget {
    pub host: String,
    pub holding_slug: String,
    pub company_id: String,
    pub origin: String,
    pub backend: Arc<dyn AssetAccountingBackend>,
}

impl AssetAccountingTarget {
    /// Register one exact `(host, holding_slug, company, origin)` target.
    /// Router construction still rejects invalid or duplicate registrations.
    pub fn new(
        host: impl Into<String>,
        holding_slug: impl Into<String>,
        company_id: impl Into<String>,
        origin: impl Into<String>,
        backend: Arc<dyn AssetAccountingBackend>,
    ) -> Self {
        Self {
            host: host.into(),
            holding_slug: holding_slug.into(),
            company_id: company_id.into(),
            origin: origin.into(),
            backend,
        }
    }

    /// Register the fail-closed target: every command answers
    /// `503 ASSETS_ACCOUNTING_UNAVAILABLE` until composition mounts the
    /// Finance owner backend (see the public module docs).
    pub fn fail_closed(
        host: impl Into<String>,
        holding_slug: impl Into<String>,
        company_id: impl Into<String>,
        origin: impl Into<String>,
    ) -> Self {
        Self::new(
            host,
            holding_slug,
            company_id,
            origin,
            Arc::new(super::asset_accounting_unavailable::UnavailableAssetAccountingBackend),
        )
    }
}

struct AssetAccountingState {
    targets: BTreeMap<(String, String), AssetAccountingTarget>,
}

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        !rest.is_empty()
            && !rest
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@'))
    })
}

/// Build the exact Holding-target accounting command router. Empty or
/// duplicate targets are rejected at construction; no connection is opened.
pub fn asset_accounting_router(
    targets: Vec<AssetAccountingTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if !domain::valid_host(&target.host)
            || !domain::valid_slug(&target.holding_slug)
            || target.company_id.is_empty()
            || !valid_origin(&target.origin)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(invalid_request());
        }
    }
    if configured.is_empty() {
        return Err(invalid_request());
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/assets/financial-assets",
            post(root),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/assets/financial-assets/{*path}",
            post(wildcard),
        )
        .with_state(Arc::new(AssetAccountingState { targets: configured })))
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
        Json(json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn created(body: serde_json::Value) -> Response {
    let mut response = (StatusCode::CREATED, Json(json!({"data": body}))).into_response();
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

fn unique_header<'a>(
    headers: &'a HeaderMap,
    name: HeaderName,
) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid_request());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid_request()))
        .transpose()
}

async fn dispatch(
    state: &AssetAccountingState,
    slug: &str,
    subpath: &str,
    request: Request,
) -> Result<serde_json::Value, BusinessError> {
    let headers = request.headers().clone();
    let host = unique_header(&headers, header::HOST)?
        .filter(|value| domain::valid_host(value))
        .ok_or_else(not_found)?
        .to_owned();
    let target = state
        .targets
        .get(&(host, slug.to_owned()))
        .ok_or_else(not_found)?;
    // The retained handler compares Origin before dispatch, key and body.
    if unique_header(&headers, header::ORIGIN)? != Some(target.origin.as_str()) {
        return Err(forbidden());
    }
    let command = parse_accounting_command(subpath).ok_or_else(unknown_action)?;
    let key = unique_header(&headers, IDEMPOTENCY_KEY)?
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            BusinessError::invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required.")
        })
        .and_then(CommandKey::new)?;
    let body = erpx_platform_runtime_server::public::http_support::body::to_bytes(
        request.into_body(),
        BODY_LIMIT,
    )
    .await
    .map_err(|_| {
        BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller Assets financial command.")
    })?;
    if serde_json::from_slice::<serde_json::Value>(&body).is_err() {
        return Err(BusinessError::invalid("INVALID_JSON", "Invalid JSON."));
    }
    target
        .backend
        .command(AssetAccountingCommandRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            company: &target.company_id,
            headers: &headers,
            command: &command,
            body: &body,
            key: &key,
        })
        .await
}

async fn root(
    State(state): State<Arc<AssetAccountingState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    match dispatch(&state, &slug, "", request).await {
        Ok(value) => created(value),
        Err(error) => error_response(error),
    }
}

async fn wildcard(
    State(state): State<Arc<AssetAccountingState>>,
    Path((slug, path)): Path<(String, String)>,
    request: Request,
) -> Response {
    match dispatch(&state, &slug, &path, request).await {
        Ok(value) => created(value),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::body::{Body, to_bytes as read_body};
    use std::sync::Mutex;
    use tower::ServiceExt;

    struct RecordingBackend {
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl AssetAccountingBackend for RecordingBackend {
        fn command<'a>(
            &'a self,
            request: AssetAccountingCommandRequest<'a>,
        ) -> AssetAccountingFuture<'a, serde_json::Value> {
            Box::pin(async move {
                assert_eq!(request.company, "acme:co");
                self.seen.lock().unwrap().push(format!("{:?}", request.command));
                Ok(json!({"id": "asset-1", "version": 1}))
            })
        }
    }

    fn target(seen: Arc<Mutex<Vec<String>>>) -> AssetAccountingTarget {
        AssetAccountingTarget {
            host: "acme.example.test".to_owned(),
            holding_slug: "acme".to_owned(),
            company_id: "acme:co".to_owned(),
            origin: "https://acme.example.test".to_owned(),
            backend: Arc::new(RecordingBackend { seen }),
        }
    }

    fn request(uri: &str, origin: Option<&str>, key: Option<&str>, body: &str) -> Request {
        let mut builder = axum::http::Request::builder()
            .method(axum::http::Method::POST)
            .uri(uri)
            .header(header::HOST, "acme.example.test");
        if let Some(origin) = origin {
            builder = builder.header(header::ORIGIN, origin);
        }
        if let Some(key) = key {
            builder = builder.header(IDEMPOTENCY_KEY.clone(), key);
        }
        builder.body(Body::from(body.to_owned())).unwrap()
    }

    async fn body_json(response: Response) -> serde_json::Value {
        let bytes = read_body(response.into_body(), usize::MAX)
            .await
            .expect("response body");
        serde_json::from_slice(&bytes).expect("json body")
    }

    #[test]
    fn parse_matches_retained_post_dispatch() {
        assert_eq!(parse_accounting_command(""), Some(AccountingCommand::Create));
        assert_eq!(parse_accounting_command("charts"), Some(AccountingCommand::CreateChart));
        assert_eq!(parse_accounting_command("accounts"), Some(AccountingCommand::CreateAccount));
        assert_eq!(parse_accounting_command("periods"), Some(AccountingCommand::CreatePeriod));
        assert_eq!(parse_accounting_command("rates"), Some(AccountingCommand::ConfirmRate));
        assert_eq!(
            parse_accounting_command("asset-1/edit"),
            Some(AccountingCommand::Edit("asset-1".into()))
        );
        assert_eq!(
            parse_accounting_command("asset-1/cancel"),
            Some(AccountingCommand::Cancel("asset-1".into()))
        );
        assert_eq!(
            parse_accounting_command("asset-1/recognize"),
            Some(AccountingCommand::Recognize("asset-1".into()))
        );
        assert_eq!(
            parse_accounting_command("asset-1/disposals"),
            Some(AccountingCommand::PrepareDisposal("asset-1".into()))
        );
        assert_eq!(
            parse_accounting_command("disposals/d-1/post"),
            Some(AccountingCommand::DecideDisposal {
                disposal_id: "d-1".into(),
                decision: DisposalDecision::Post,
            })
        );
        assert_eq!(
            parse_accounting_command("disposals/d-1/cancel"),
            Some(AccountingCommand::DecideDisposal {
                disposal_id: "d-1".into(),
                decision: DisposalDecision::Cancel,
            })
        );
        for unknown in [
            "prerequisites",
            "charts/extra",
            "disposals",
            "disposals/post",
            "disposals/charts/post",
            "asset-1/post",
            "a/b/c/d",
        ] {
            assert_eq!(parse_accounting_command(unknown), None, "path: {unknown}");
        }
        // The retained dispatch accepts any non-reserved id segment; an
        // oversized or control-bearing id reaches the owner lookup, which
        // answers ASSET_NOT_FOUND / ASSET_DISPOSAL_NOT_FOUND.
        let long_id = "a".repeat(201);
        assert_eq!(
            parse_accounting_command(&format!("{long_id}/edit")),
            Some(AccountingCommand::Edit(long_id.clone()))
        );
        assert_eq!(
            parse_accounting_command(&format!("disposals/{long_id}/post")),
            Some(AccountingCommand::DecideDisposal {
                disposal_id: long_id,
                decision: DisposalDecision::Post,
            })
        );
        assert_eq!(
            parse_accounting_command("a\tb/cancel"),
            Some(AccountingCommand::Cancel("a\tb".into()))
        );
    }

    #[test]
    fn router_requires_exact_distinct_targets() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        assert!(asset_accounting_router(vec![target(seen.clone())]).is_ok());
        assert!(asset_accounting_router(Vec::new()).is_err());
        assert!(asset_accounting_router(vec![target(seen.clone()), target(seen.clone())]).is_err());
        let mut bad_origin = target(seen.clone());
        bad_origin.origin = "http://acme.example.test".to_owned();
        assert!(asset_accounting_router(vec![bad_origin]).is_err());
    }

    #[tokio::test]
    async fn target_constructors_mount_and_fail_closed_answers_503() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let mounted = asset_accounting_router(vec![AssetAccountingTarget::new(
            "acme.example.test",
            "acme",
            "acme:co",
            "https://acme.example.test",
            Arc::new(RecordingBackend { seen: seen.clone() }),
        )])
        .unwrap();
        let response = mounted
            .oneshot(request(
                "/api/v1/holdings/acme/assets/financial-assets",
                Some("https://acme.example.test"),
                Some("command-key-1"),
                "{}",
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
        assert_eq!(seen.lock().unwrap().as_slice(), ["Create"]);

        let closed = asset_accounting_router(vec![AssetAccountingTarget::fail_closed(
            "acme.example.test",
            "acme",
            "acme:co",
            "https://acme.example.test",
        )])
        .unwrap();
        let response = closed
            .oneshot(request(
                "/api/v1/holdings/acme/assets/financial-assets/charts",
                Some("https://acme.example.test"),
                Some("command-key-1"),
                "{}",
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            body_json(response).await["error"]["code"],
            json!("ASSETS_ACCOUNTING_UNAVAILABLE")
        );
    }

    #[tokio::test]
    async fn post_root_and_wildcard_actions_reach_backend() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = asset_accounting_router(vec![target(seen.clone())]).unwrap();
        let origin = Some("https://acme.example.test");
        let key = Some("command-key-1");
        for uri in [
            "/api/v1/holdings/acme/assets/financial-assets",
            "/api/v1/holdings/acme/assets/financial-assets/asset-1/recognize",
            "/api/v1/holdings/acme/assets/financial-assets/disposals/d-1/post",
        ] {
            let response = router
                .clone()
                .oneshot(request(uri, origin, key, "{\"input\":{}}"))
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::CREATED, "uri: {uri}");
            assert_eq!(
                response.headers().get(header::CACHE_CONTROL).unwrap(),
                "private, no-store"
            );
            assert_eq!(body_json(response).await, json!({"data":{"id":"asset-1","version":1}}));
        }
        let seen = seen.lock().unwrap().clone();
        assert_eq!(
            seen,
            vec![
                "Create".to_owned(),
                "Recognize(\"asset-1\")".to_owned(),
                "DecideDisposal { disposal_id: \"d-1\", decision: Post }".to_owned(),
            ]
        );
    }

    #[tokio::test]
    async fn post_rejects_origin_key_action_and_json_failures() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = asset_accounting_router(vec![target(seen.clone())]).unwrap();
        let origin = Some("https://acme.example.test");
        let key = Some("command-key-1");
        let root = "/api/v1/holdings/acme/assets/financial-assets";
        for (uri, o, k, body, status, code) in [
            (root, Some("https://other.example.test"), key, "{}", StatusCode::FORBIDDEN, "ORIGIN_FORBIDDEN"),
            (root, None, key, "{}", StatusCode::FORBIDDEN, "ORIGIN_FORBIDDEN"),
            (root, origin, None, "{}", StatusCode::UNPROCESSABLE_ENTITY, "COMMAND_KEY_REQUIRED"),
            (
                "/api/v1/holdings/acme/assets/financial-assets/prerequisites",
                origin,
                key,
                "{}",
                StatusCode::NOT_FOUND,
                "NOT_FOUND",
            ),
            (root, origin, key, "{nope", StatusCode::UNPROCESSABLE_ENTITY, "INVALID_JSON"),
        ] {
            let response = router.clone().oneshot(request(uri, o, k, body)).await.unwrap();
            assert_eq!(response.status(), status, "code: {code}");
            assert_eq!(body_json(response).await["error"]["code"], json!(code));
        }
        assert!(seen.lock().unwrap().is_empty());
    }

    async fn body_text(response: Response) -> String {
        let bytes = read_body(response.into_body(), usize::MAX)
            .await
            .expect("response body");
        String::from_utf8(bytes.to_vec()).expect("utf8 body")
    }

    #[tokio::test]
    async fn exact_bytes_success_and_error_branches() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = asset_accounting_router(vec![target(seen.clone())]).unwrap();
        let origin = Some("https://acme.example.test");
        let key = Some("command-key-1");
        let base = "/api/v1/holdings/acme/assets/financial-assets";
        // Success: root create and a wildcard setup both answer 201 with
        // the retained `{data:...}` envelope bytes.
        for uri in [base, &format!("{base}/charts")] {
            let response = router
                .clone()
                .oneshot(request(uri, origin, key, "{}"))
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::CREATED, "uri: {uri}");
            assert_eq!(
                response.headers().get(header::CACHE_CONTROL).unwrap(),
                "private, no-store"
            );
            assert_eq!(body_text(response).await, r#"{"data":{"id":"asset-1","version":1}}"#);
        }
        // Transport error branches: exact status and body bytes.
        let oversized = format!("\"{}\"", "a".repeat(70_000));
        for (uri, o, k, body, status, expected) in [
            (base, Some("https://other.example.test"), key, "{}", StatusCode::FORBIDDEN, r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#),
            (base, origin, None, "{}", StatusCode::UNPROCESSABLE_ENTITY, r#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"Idempotency-Key is required."}}"#),
            (base, origin, Some("abc"), "{}", StatusCode::UNPROCESSABLE_ENTITY, r#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"Use a valid Idempotency-Key for this action."}}"#),
            ("/api/v1/holdings/nope/assets/financial-assets", origin, key, "{}", StatusCode::NOT_FOUND, r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#),
            (&format!("{base}/prerequisites"), origin, key, "{}", StatusCode::NOT_FOUND, r#"{"error":{"code":"NOT_FOUND","message":"Unknown Assets financial action."}}"#),
            (base, origin, key, "{nope", StatusCode::UNPROCESSABLE_ENTITY, r#"{"error":{"code":"INVALID_JSON","message":"Invalid JSON."}}"#),
            (base, origin, key, oversized.as_str(), StatusCode::UNPROCESSABLE_ENTITY, r#"{"error":{"code":"BODY_TOO_LARGE","message":"Use a smaller Assets financial command."}}"#),
        ] {
            let response = router.clone().oneshot(request(uri, o, k, body)).await.unwrap();
            assert_eq!(response.status(), status, "uri: {uri}");
            assert_eq!(body_text(response).await, expected, "uri: {uri}");
        }
        // An oversized id segment is not a transport rejection: it reaches
        // the backend as an Edit command (owner answers ASSET_NOT_FOUND).
        let long_id = "a".repeat(201);
        let response = router
            .clone()
            .oneshot(request(
                &format!("{base}/{long_id}/edit"),
                origin,
                key,
                "{}",
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
        assert_eq!(body_text(response).await, r#"{"data":{"id":"asset-1","version":1}}"#);
        let seen = seen.lock().unwrap().clone();
        assert_eq!(
            seen,
            vec![
                "Create".to_owned(),
                "CreateChart".to_owned(),
                format!("Edit(\"{long_id}\")"),
            ]
        );
        // Backend error branch: the fail-closed target answers its exact
        // 503 envelope through the same error path.
        let closed = asset_accounting_router(vec![AssetAccountingTarget::fail_closed(
            "acme.example.test",
            "acme",
            "acme:co",
            "https://acme.example.test",
        )])
        .unwrap();
        let response = closed
            .oneshot(request(
                &format!("{base}/charts"),
                origin,
                key,
                "{}",
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            body_text(response).await,
            r#"{"error":{"code":"ASSETS_ACCOUNTING_UNAVAILABLE","message":"The Assets accounting command backend is unavailable."}}"#
        );
    }
}
