//! Native axum ingress for Finance hospitality tax documents.
//!
//! Transport facts only: registered Host/Holding targets, exact POST origin,
//! Idempotency-Key shape, the 4096-byte body bound and error mapping — the
//! exact TS route facts (`holdings/[holdingSlug]/hospitality-tax-documents`
//! + `taxDocumentRequest`). Account session resolution (`requireWorkContext`),
//! the selected Company scope, rollout assertion and the serializable owner
//! unit are supplied by the composition backend through
//! `HospitalityTaxDocumentsHttpBackend`; the router never mints an actor.
use crate::domain::hospitality_tax_documents::{
    TaxDocumentCommand, TaxDocumentResult, TaxDocumentView, invalid_command, invalid_id,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, get, header, to_bytes,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

const BODY_LIMIT: usize = 4096;

pub type HospitalityTaxDocumentsHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct HospitalityTaxDocumentsHttpViewRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub invoice_id: String,
}

pub struct HospitalityTaxDocumentsHttpCommandRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: TaxDocumentCommand,
    pub key: String,
}

/// Composition-owned session, scope and owner-unit adapter.
pub trait HospitalityTaxDocumentsHttpBackend: Send + Sync {
    fn tax_document_view<'a>(
        &'a self,
        request: HospitalityTaxDocumentsHttpViewRequest<'a>,
    ) -> HospitalityTaxDocumentsHttpFuture<'a, TaxDocumentView>;
    fn tax_document_command<'a>(
        &'a self,
        request: HospitalityTaxDocumentsHttpCommandRequest<'a>,
    ) -> HospitalityTaxDocumentsHttpFuture<'a, TaxDocumentResult>;
}

pub struct HospitalityTaxDocumentsHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn HospitalityTaxDocumentsHttpBackend>,
}

/// Explicit trusted configuration about the frontend runtime's NODE_ENV.
/// Supplied by composition, never inferred from Host or headers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HospitalityTaxDocumentsOriginPolicy {
    Production,
    NonProduction,
}

pub struct HospitalityTaxDocumentsHttpState {
    targets: BTreeMap<(String, String), HospitalityTaxDocumentsHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a HospitalityTaxDocumentsHttpTarget,
    host: String,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn command_key_required() -> BusinessError {
    BusinessError::invalid("COMMAND_KEY_REQUIRED", "Use a valid Idempotency-Key.")
}

fn invalid_json(message: &'static str) -> BusinessError {
    BusinessError::invalid("INVALID_JSON", message)
}

fn document_too_large() -> BusinessError {
    BusinessError::invalid("DOCUMENT_TOO_LARGE", "Shorten the document details.")
}

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(command_key_required());
    }
    first
        .map(|value| value.to_str().map_err(|_| command_key_required()))
        .transpose()
}

fn valid_origin(origin: &str, host: &str, policy: HospitalityTaxDocumentsOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == HospitalityTaxDocumentsOriginPolicy::NonProduction
        && origin == format!("https://{host}:3443")
        && host.ends_with(".erpx.localhost")
}

fn valid_command_key(key: &str) -> bool {
    // TS: /^[a-zA-Z0-9_-]{8,100}$/
    (8..=100).contains(&key.len())
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'+' {
            out.push(b' ');
            index += 1;
        } else if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or("");
            match u8::from_str_radix(hex, 16) {
                Ok(byte) => {
                    out.push(byte);
                    index += 3;
                }
                Err(_) => {
                    out.push(bytes[index]);
                    index += 1;
                }
            }
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// First `invoiceId` value wins, mirroring `searchParams.get('invoiceId')`.
fn invoice_id_from_query(raw: Option<&str>) -> Result<String, BusinessError> {
    let raw = raw
        .filter(|value| !value.is_empty())
        .ok_or_else(invalid_id)?;
    for pair in raw.split('&') {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        if percent_decode(name) == "invoiceId" {
            return Ok(percent_decode(value));
        }
    }
    Err(invalid_id())
}

fn status_code(kind: FailureKind) -> StatusCode {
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
    // TS `taxDocumentRequest` answers 413 DOCUMENT_TOO_LARGE; no
    // FailureKind maps to 413, so this exact code pins the status.
    let status = if error.code == "DOCUMENT_TOO_LARGE" {
        StatusCode::PAYLOAD_TOO_LARGE
    } else {
        status_code(error.kind)
    };
    (
        status,
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn bounded(body: impl serde::Serialize) -> Response {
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

impl HospitalityTaxDocumentsHttpState {
    pub fn new(targets: Vec<HospitalityTaxDocumentsHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, HospitalityTaxDocumentsOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<HospitalityTaxDocumentsHttpTarget>,
        policy: HospitalityTaxDocumentsOriginPolicy,
    ) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || target.holding_slug.len() > 128
                || !target.holding_slug.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'_' | b'-')
                })
                || target.host.contains('/')
                || target.host.contains(':')
                || !valid_origin(&target.origin, &target.host, policy)
                || configured
                    .insert((target.host.clone(), target.holding_slug.clone()), target)
                    .is_some()
            {
                return Err(BusinessError::invalid(
                    "FINANCE_HOSPITALITY_TAX_DOCUMENTS_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self {
            targets: configured,
        })
    }

    fn target<'a>(
        &'a self,
        headers: &'a HeaderMap,
        holding_slug: &str,
    ) -> Result<ParsedTarget<'a>, BusinessError> {
        let host = unique_header(headers, "host")?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let target = self
            .targets
            .get(&(host.to_owned(), holding_slug.to_owned()))
            .ok_or_else(missing)?;
        Ok(ParsedTarget {
            target,
            host: host.to_owned(),
        })
    }

    /// Exact GET handler used by both the Router and owner tests. The TS
    /// route performs no Origin check on GET.
    pub async fn tax_document_view(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self
            .tax_document_view_inner(headers, holding_slug, query_raw)
            .await
        {
            Ok(view) => bounded(serde_json::json!({"data": view})),
            Err(error) => error_response(error),
        }
    }

    async fn tax_document_view_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Result<TaxDocumentView, BusinessError> {
        let target = self.target(headers, holding_slug)?;
        let invoice_id = invoice_id_from_query(query_raw)?;
        target
            .target
            .backend
            .tax_document_view(HospitalityTaxDocumentsHttpViewRequest {
                host: &target.host,
                holding_slug: &target.target.holding_slug,
                headers,
                invoice_id,
            })
            .await
    }

    /// Exact POST handler used by both the Router and owner tests. TS order:
    /// Origin equality, then Idempotency-Key shape, then the bounded body
    /// and command schema; the backend resolves the WorkContext.
    pub async fn tax_document_command(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        body: &[u8],
    ) -> Response {
        match self
            .tax_document_command_inner(headers, holding_slug, body)
            .await
        {
            Ok(result) => bounded(serde_json::json!({"data": result})),
            Err(error) => error_response(error),
        }
    }

    async fn tax_document_command_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        body: &[u8],
    ) -> Result<TaxDocumentResult, BusinessError> {
        let target = self.target(headers, holding_slug)?;
        if unique_header(headers, "origin")? != Some(target.target.origin.as_str()) {
            return Err(origin_forbidden());
        }
        let key = unique_header(headers, "idempotency-key")?
            .filter(|value| valid_command_key(value))
            .ok_or_else(command_key_required)?
            .to_owned();
        if body.len() > BODY_LIMIT {
            return Err(document_too_large());
        }
        if body.is_empty() {
            // TS reads a present-but-empty stream and JSON.parse('') fails.
            return Err(invalid_json("Use valid JSON."));
        }
        let mut command: TaxDocumentCommand =
            serde_json::from_slice(body).map_err(|_| invalid_json("Use valid JSON."))?;
        command.validate().map_err(|_| invalid_command())?;
        target
            .target
            .backend
            .tax_document_command(HospitalityTaxDocumentsHttpCommandRequest {
                host: &target.host,
                holding_slug: &target.target.holding_slug,
                headers,
                command,
                key,
            })
            .await
    }
}

async fn tax_document_view_handler(
    State(state): State<Arc<HospitalityTaxDocumentsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, _body) = request.into_parts();
    state
        .tax_document_view(&parts.headers, &slug, parts.uri.query())
        .await
}

async fn tax_document_command_handler(
    State(state): State<Arc<HospitalityTaxDocumentsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let bytes = to_bytes(body, BODY_LIMIT + 1).await;
    match bytes {
        Ok(bytes) if bytes.len() <= BODY_LIMIT => {
            state
                .tax_document_command(&parts.headers, &slug, &bytes)
                .await
        }
        // Over-bound stream: keep the TS error precedence (Origin, then
        // Idempotency-Key, then DOCUMENT_TOO_LARGE) by letting the shared
        // inner handler reject on length after the header facts pass.
        _ => {
            state
                .tax_document_command(&parts.headers, &slug, &vec![0u8; BODY_LIMIT + 1])
                .await
        }
    }
}

/// Owner-local router; composition mounts it on the private native API.
pub fn hospitality_tax_documents_router(
    targets: Vec<HospitalityTaxDocumentsHttpTarget>,
) -> Result<Router, BusinessError> {
    hospitality_tax_documents_router_with_origin_policy(
        targets,
        HospitalityTaxDocumentsOriginPolicy::Production,
    )
}

pub fn hospitality_tax_documents_router_with_origin_policy(
    targets: Vec<HospitalityTaxDocumentsHttpTarget>,
    policy: HospitalityTaxDocumentsOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = HospitalityTaxDocumentsHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/hospitality-tax-documents",
            get(tax_document_view_handler).post(tax_document_command_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::hospitality_tax_documents::{Document, InvoiceSummary};

    struct Backend;

    impl HospitalityTaxDocumentsHttpBackend for Backend {
        fn tax_document_view<'a>(
            &'a self,
            request: HospitalityTaxDocumentsHttpViewRequest<'a>,
        ) -> HospitalityTaxDocumentsHttpFuture<'a, TaxDocumentView> {
            Box::pin(async move {
                Ok(TaxDocumentView {
                    invoice: InvoiceSummary {
                        id: request.invoice_id.clone(),
                        source_type: "pos".to_owned(),
                        currency: "THB".to_owned(),
                        total_minor: 10700,
                        tax_minor: 700,
                        status: "paid".to_owned(),
                    },
                    documents: Vec::<Document>::new(),
                    can_record: true,
                    can_review: false,
                    user_id: "cashier".to_owned(),
                })
            })
        }

        fn tax_document_command<'a>(
            &'a self,
            request: HospitalityTaxDocumentsHttpCommandRequest<'a>,
        ) -> HospitalityTaxDocumentsHttpFuture<'a, TaxDocumentResult> {
            Box::pin(async move {
                Ok(TaxDocumentResult {
                    id: request.command.invoice_id().to_owned(),
                    state: "recorded".to_owned(),
                    version: 1,
                })
            })
        }
    }

    fn target() -> HospitalityTaxDocumentsHttpTarget {
        HospitalityTaxDocumentsHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(Backend),
        }
    }

    fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        map.insert("host", HeaderValue::from_static("acme.jesadakorn.com"));
        for (name, value) in pairs {
            map.insert(
                HeaderName::from_bytes(name.as_bytes()).unwrap(),
                HeaderValue::from_str(value).unwrap(),
            );
        }
        map
    }

    fn record_body() -> Vec<u8> {
        serde_json::to_vec(&serde_json::json!({
            "action":"record",
            "invoiceId":"00000000-0000-4000-8000-000000000001",
            "issuer":"Issuer","externalReference":"TAX-1","issuedOn":"2026-09-01",
            "documentTotalMinor":10700,"documentTaxMinor":700,
            "reason":"Reviewed original paper"
        }))
        .unwrap()
    }

    async fn body_json(response: Response) -> serde_json::Value {
        let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    async fn body_text(response: Response) -> String {
        let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    #[test]
    fn command_key_shape_matches_ts_regex() {
        assert!(valid_command_key("abcd1234"));
        assert!(valid_command_key("a_b-cdefgh"));
        assert!(!valid_command_key("short"));
        assert!(!valid_command_key("has space123"));
        assert!(!valid_command_key(&"x".repeat(101)));
    }

    #[test]
    fn invoice_id_query_takes_first_value() {
        assert_eq!(
            invoice_id_from_query(Some("invoiceId=one&invoiceId=two")).unwrap(),
            "one"
        );
        assert!(invoice_id_from_query(Some("other=1")).is_err());
        assert!(invoice_id_from_query(None).is_err());
        assert!(invoice_id_from_query(Some("")).is_err());
    }

    #[test]
    fn state_rejects_duplicate_and_misorigined_targets() {
        assert!(HospitalityTaxDocumentsHttpState::new(vec![target()]).is_ok());
        let duplicate = HospitalityTaxDocumentsHttpState::new(vec![target(), target()])
            .err()
            .expect("duplicate target rejected");
        assert_eq!(
            duplicate.code,
            "FINANCE_HOSPITALITY_TAX_DOCUMENTS_HTTP_CONFIGURATION_INVALID"
        );
        let mut misorigined = target();
        misorigined.origin = "https://other.example.com".to_owned();
        assert!(HospitalityTaxDocumentsHttpState::new(vec![misorigined]).is_err());
    }

    #[tokio::test]
    async fn get_view_returns_data_without_origin_check() {
        let state = HospitalityTaxDocumentsHttpState::new(vec![target()]).unwrap();
        let response = state
            .tax_document_view(
                &headers(&[]),
                "acme",
                Some("invoiceId=00000000-0000-4000-8000-000000000001"),
            )
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        let value = body_json(response).await;
        assert_eq!(value["data"]["invoice"]["totalMinor"], 10700);
        assert_eq!(value["data"]["invoice"]["sourceType"], "pos");
    }

    #[tokio::test]
    async fn post_requires_origin_key_and_bounded_valid_body() {
        let state = HospitalityTaxDocumentsHttpState::new(vec![target()]).unwrap();
        let valid = [
            ("origin", "https://acme.jesadakorn.com"),
            ("idempotency-key", "abcd1234"),
        ];

        // Missing Origin -> 403 ORIGIN_FORBIDDEN (TS strict equality).
        let response = state
            .tax_document_command(
                &headers(&[("idempotency-key", "abcd1234")]),
                "acme",
                &record_body(),
            )
            .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert_eq!(
            body_json(response).await["error"]["code"],
            "ORIGIN_FORBIDDEN"
        );

        // Wrong Origin -> 403.
        let response = state
            .tax_document_command(
                &headers(&[
                    ("origin", "https://other.example.com"),
                    ("idempotency-key", "abcd1234"),
                ]),
                "acme",
                &record_body(),
            )
            .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);

        // Bad key -> 422 COMMAND_KEY_REQUIRED.
        let response = state
            .tax_document_command(
                &headers(&[
                    ("origin", "https://acme.jesadakorn.com"),
                    ("idempotency-key", "x"),
                ]),
                "acme",
                &record_body(),
            )
            .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            body_json(response).await["error"]["code"],
            "COMMAND_KEY_REQUIRED"
        );

        // Oversized body (after header facts pass) -> 413 DOCUMENT_TOO_LARGE.
        let response = state
            .tax_document_command(&headers(&valid), "acme", &vec![b'x'; BODY_LIMIT + 1])
            .await;
        assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
        assert_eq!(
            body_text(response).await,
            r#"{"error":{"code":"DOCUMENT_TOO_LARGE","message":"Shorten the document details."}}"#
        );

        // Invalid JSON -> INVALID_JSON.
        let response = state
            .tax_document_command(&headers(&valid), "acme", b"not json")
            .await;
        assert_eq!(body_json(response).await["error"]["code"], "INVALID_JSON");

        // Schema failure (tax over total) -> VALIDATION_FAILED.
        let mut bad_value: serde_json::Value = serde_json::from_slice(&record_body()).unwrap();
        bad_value["documentTaxMinor"] = serde_json::json!(99999);
        let response = state
            .tax_document_command(
                &headers(&valid),
                "acme",
                &serde_json::to_vec(&bad_value).unwrap(),
            )
            .await;
        assert_eq!(
            body_json(response).await["error"]["code"],
            "VALIDATION_FAILED"
        );

        // Valid command succeeds.
        let response = state
            .tax_document_command(&headers(&valid), "acme", &record_body())
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        let value = body_json(response).await;
        assert_eq!(value["data"]["state"], "recorded");
        assert_eq!(value["data"]["version"], 1);
    }

    #[tokio::test]
    async fn exact_bodies_pin_ts_bytes() {
        let state = HospitalityTaxDocumentsHttpState::new(vec![target()]).unwrap();
        let valid = [
            ("origin", "https://acme.jesadakorn.com"),
            ("idempotency-key", "abcd1234"),
        ];
        // GET success: exact {data} envelope bytes.
        let response = state
            .tax_document_view(
                &headers(&[]),
                "acme",
                Some("invoiceId=00000000-0000-4000-8000-000000000001"),
            )
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            body_text(response).await,
            r#"{"data":{"canRecord":true,"canReview":false,"documents":[],"invoice":{"currency":"THB","id":"00000000-0000-4000-8000-000000000001","sourceType":"pos","status":"paid","taxMinor":700,"totalMinor":10700},"userId":"cashier"}}"#
        );
        // GET missing invoiceId -> 422 VALIDATION_FAILED.
        let response = state.tax_document_view(&headers(&[]), "acme", None).await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            body_text(response).await,
            r#"{"error":{"code":"VALIDATION_FAILED","message":"Use a valid document identifier."}}"#
        );
        // POST missing Origin -> 403 ORIGIN_FORBIDDEN.
        let response = state
            .tax_document_command(
                &headers(&[("idempotency-key", "abcd1234")]),
                "acme",
                &record_body(),
            )
            .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert_eq!(
            body_text(response).await,
            r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#
        );
        // POST bad key -> 422 COMMAND_KEY_REQUIRED.
        let response = state
            .tax_document_command(
                &headers(&[
                    ("origin", "https://acme.jesadakorn.com"),
                    ("idempotency-key", "x"),
                ]),
                "acme",
                &record_body(),
            )
            .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            body_text(response).await,
            r#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"Use a valid Idempotency-Key."}}"#
        );
        // POST empty/garbage body -> 422 INVALID_JSON "Use valid JSON."
        for body in [&b""[..], b"not json"] {
            let response = state
                .tax_document_command(&headers(&valid), "acme", body)
                .await;
            assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
            assert_eq!(
                body_text(response).await,
                r#"{"error":{"code":"INVALID_JSON","message":"Use valid JSON."}}"#
            );
        }
        // POST schema refine failure -> 422 VALIDATION_FAILED, TS refine message.
        let mut bad: serde_json::Value = serde_json::from_slice(&record_body()).unwrap();
        bad["documentTaxMinor"] = serde_json::json!(99999);
        let response = state
            .tax_document_command(&headers(&valid), "acme", &serde_json::to_vec(&bad).unwrap())
            .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            body_text(response).await,
            r#"{"error":{"code":"VALIDATION_FAILED","message":"Document tax cannot exceed its total."}}"#
        );
        // POST success: exact {data} bytes.
        let response = state
            .tax_document_command(&headers(&valid), "acme", &record_body())
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            body_text(response).await,
            r#"{"data":{"id":"00000000-0000-4000-8000-000000000001","state":"recorded","version":1}}"#
        );
    }

    #[tokio::test]
    async fn router_handlers_pin_streaming_precedence_and_mount() {
        assert!(hospitality_tax_documents_router(vec![target()]).is_ok());
        let state = Arc::new(HospitalityTaxDocumentsHttpState::new(vec![target()]).unwrap());
        let oversized = vec![b'x'; BODY_LIMIT + 1];
        let post = |origin: Option<&str>| {
            let mut builder = Request::builder()
                .method("POST")
                .uri("/api/v1/holdings/acme/hospitality-tax-documents")
                .header("host", "acme.jesadakorn.com")
                .header("idempotency-key", "abcd1234");
            if let Some(origin) = origin {
                builder = builder.header("origin", origin);
            }
            builder
                .body(
                    erpx_platform_runtime_server::public::http_support::body::Body::from(
                        oversized.clone(),
                    ),
                )
                .unwrap()
        };
        // Over-bound stream after header facts pass -> exact 413 bytes.
        let response = tax_document_command_handler(
            State(state.clone()),
            Path("acme".to_owned()),
            post(Some("https://acme.jesadakorn.com")),
        )
        .await;
        assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
        assert_eq!(
            body_text(response).await,
            r#"{"error":{"code":"DOCUMENT_TOO_LARGE","message":"Shorten the document details."}}"#
        );
        // Origin precedes the body bound on the streaming path too.
        let response =
            tax_document_command_handler(State(state.clone()), Path("acme".to_owned()), post(None))
                .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert_eq!(
            body_json(response).await["error"]["code"],
            "ORIGIN_FORBIDDEN"
        );
        // GET handler reads invoiceId from the request URI query.
        let request = Request::builder()
            .method("GET")
            .uri("/api/v1/holdings/acme/hospitality-tax-documents?invoiceId=00000000-0000-4000-8000-000000000001")
            .header("host", "acme.jesadakorn.com")
            .body(erpx_platform_runtime_server::public::http_support::body::Body::empty())
            .unwrap();
        let response =
            tax_document_view_handler(State(state), Path("acme".to_owned()), request).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            body_json(response).await["data"]["invoice"]["totalMinor"],
            10700
        );
    }
}
