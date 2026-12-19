//! Owner-local axum ingress for the ONE atomic Finance attachment binding.
//!
//! The whole command (Finance guard -> Files set/link bind -> Finance version
//! step) executes inside one serializable unit owned by the composition backend
//! behind this route. The wire carries only typed facts; no SQL, plan or
//! sequencing statement is accepted or returned. The caller's single
//! Idempotency-Key is the one command identity for the receipt the Finance step
//! writes in that same unit.
use crate::public::finance_attachment_command::FinanceAttachmentResult;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode,
    body::to_bytes,
    header,
    routing::post,
    serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::Deserialize;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 32 * 1024;
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

pub type FinanceAttachmentBindingFuture<'a> =
    Pin<Box<dyn Future<Output = Result<FinanceAttachmentResult, BusinessError>> + Send + 'a>>;

/// Typed whole-command facts. No SQL, statement or receipt image is accepted
/// from the wire; the owner resolves every write from its own allow-list.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FinanceAttachmentBindingBody {
    pub target_type: String,
    pub target_id: String,
    pub expected_version: i64,
    pub link_ids: Vec<String>,
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub scope_kind: String,
    pub now: i64,
}

pub struct FinanceAttachmentBindingRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    /// The validated Company from the single native context header.
    pub company_id: &'a str,
    pub key: &'a CommandKey,
    pub body: &'a FinanceAttachmentBindingBody,
}

pub trait FinanceAttachmentBindingBackend: Send + Sync {
    fn bind<'a>(
        &'a self,
        request: FinanceAttachmentBindingRequest<'a>,
    ) -> FinanceAttachmentBindingFuture<'a>;
}

#[derive(Clone)]
pub struct FinanceAttachmentBindingTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn FinanceAttachmentBindingBackend>,
}

struct AppState {
    targets: BTreeMap<(String, String), FinanceAttachmentBindingTarget>,
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "FINANCE_ATTACHMENT_BINDING_INVALID",
        "Review the selected files and current Finance record version.",
    )
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the registered application origin.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "FINANCE_ATTACHMENT_BINDING_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid()))
        .transpose()
}

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        !rest.is_empty()
            && !rest
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
    })
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

fn valid_identifier(value: &str, maximum: usize) -> bool {
    !value.is_empty()
        && value.len() <= maximum
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b":_.-".contains(&byte))
}

fn validate(body: &FinanceAttachmentBindingBody) -> Result<(), BusinessError> {
    if !valid_identifier(&body.target_type, 120)
        || !valid_identifier(&body.target_id, 400)
        || !valid_identifier(&body.user_id, 200)
        || !valid_identifier(&body.assignment_id, 200)
        || body.role.is_empty()
        || body.role.chars().count() > 128
        || !matches!(
            body.scope_kind.as_str(),
            "company" | "holding" | "branch" | "department"
        )
        || body.expected_version <= 0
        || body.now <= 0
        || body.link_ids.is_empty()
        || body.link_ids.len() > 100
        || !body.link_ids.iter().all(|id| valid_identifier(id, 400))
    {
        return Err(invalid());
    }
    Ok(())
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

fn bounded(value: serde_json::Value) -> Response {
    let mut response = (StatusCode::OK, Json(value)).into_response();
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
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a FinanceAttachmentBindingTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

/// Build the exact registered-Holding router for the whole-command binding.
pub fn finance_attachment_binding_router(
    targets: Vec<FinanceAttachmentBindingTarget>,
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
            "/api/v1/holdings/{holding_slug}/files/finance-attachment-binding",
            post(bind),
        )
        .with_state(Arc::new(AppState {
            targets: configured,
        })))
}

async fn bind(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let headers = request.headers().clone();
        let origin = unique_header(&headers, header::ORIGIN)?.ok_or_else(forbidden)?;
        if origin != target.origin {
            return Err(forbidden());
        }
        let company = unique_header(
            &headers,
            header::HeaderName::from_static("x-erpx-context-company"),
        )?
        .filter(|company| valid_identifier(company, 200))
        .ok_or_else(invalid)?;
        let key = unique_header(&headers, KEY_HEADER)?
            .ok_or_else(|| {
                BusinessError::invalid("COMMAND_KEY_REQUIRED", "Use a valid Idempotency-Key.")
            })
            .and_then(CommandKey::new)?;
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let body: FinanceAttachmentBindingBody =
            serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        validate(&body)?;
        target
            .backend
            .bind(FinanceAttachmentBindingRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                company_id: company,
                key: &key,
                body: &body,
            })
            .await
    }
    .await;
    match result {
        Ok(result) => bounded(result.envelope()),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::body::Body;

    struct Probe;

    impl FinanceAttachmentBindingBackend for Probe {
        fn bind<'a>(
            &'a self,
            _: FinanceAttachmentBindingRequest<'a>,
        ) -> FinanceAttachmentBindingFuture<'a> {
            Box::pin(async {
                Ok(FinanceAttachmentResult {
                    set_id: "set-1".into(),
                    link_ids: vec!["link-1".into()],
                    target_type: "finance_journal".into(),
                    target_id: "journal-1".into(),
                    version: 2,
                    changed: true,
                    replay: false,
                    command_id: "binding-key-0001".into(),
                })
            })
        }
    }

    fn target() -> FinanceAttachmentBindingTarget {
        FinanceAttachmentBindingTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(Probe),
        }
    }

    fn request(origin: &str) -> Request {
        Request::builder()
            .method("POST")
            .uri("https://acme.example.test/api/v1/holdings/acme/files/finance-attachment-binding")
            .header("host", "acme.example.test")
            .header("origin", origin)
            .header("content-type", "application/json")
            .header("idempotency-key", "binding-key-0001")
            .header("x-erpx-context-company", "company-1")
            .body(Body::from(
                r#"{"targetType":"finance_journal","targetId":"journal-1","expectedVersion":1,"linkIds":["link-1"],"userId":"user-1","assignmentId":"grant-1","role":"finance_writer","scopeKind":"company","now":100}"#,
            ))
            .unwrap()
    }

    #[test]
    fn configuration_requires_distinct_exact_holdings() {
        assert!(finance_attachment_binding_router(vec![target()]).is_ok());
        assert!(finance_attachment_binding_router(vec![target(), target()]).is_err());
        assert!(
            finance_attachment_binding_router(vec![FinanceAttachmentBindingTarget {
                origin: "http://acme.example.test".into(),
                ..target()
            }])
            .is_err()
        );
    }

    #[tokio::test]
    async fn binding_returns_only_typed_facts() {
        let state = Arc::new(AppState {
            targets: BTreeMap::from([(
                ("acme.example.test".to_owned(), "acme".to_owned()),
                target(),
            )]),
        });
        let response = bind(
            State(state),
            Path("acme".to_owned()),
            request("https://acme.example.test"),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let payload: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(payload["data"]["setId"], "set-1");
        assert_eq!(payload["data"]["version"], 2);
        assert_eq!(payload["data"]["commandId"], "binding-key-0001");
        assert!(payload.to_string().find("SELECT").is_none());
        assert!(payload.to_string().find("sql").is_none());
    }

    #[tokio::test]
    async fn foreign_origin_and_missing_key_fail_closed() {
        let state = Arc::new(AppState {
            targets: BTreeMap::from([(
                ("acme.example.test".to_owned(), "acme".to_owned()),
                target(),
            )]),
        });
        let response = bind(
            State(state.clone()),
            Path("acme".to_owned()),
            request("https://other.example.test"),
        )
        .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        let mut forged = request("https://acme.example.test");
        forged.headers_mut().remove("idempotency-key");
        let response = bind(State(state), Path("acme".to_owned()), forged).await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }
}
