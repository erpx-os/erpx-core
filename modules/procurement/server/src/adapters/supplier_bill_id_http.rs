//! Owner-local axum ingress for the public supplier-bill `[id]` route.
//!
//! One registered Holding target serves the exact browser path
//! `/api/v1/holdings/{holding_slug}/supplier-bills/{id}`:
//!
//! - `GET` — supplier-bill detail read via
//!   [`SupplierBillDetailHttpBackend`]; a backend `NotFound` is remapped to
//!   the retained shell contract `SUPPLIER_BILL_NOT_FOUND`.
//! - `POST` — supplier-bill decision (approve/return) via
//!   [`SupplierBillCommandHttpBackend::decide`], with the retained shell
//!   contract: exact origin, required `Idempotency-Key`
//!   (`COMMAND_KEY_REQUIRED`), bounded JSON body and receipt validation.
//!
//! Transport facts only. Account session, current Company scope, purchased
//! package, flow primary, the proof-derived command actor and the
//! caller-owned serializable Holding transaction are supplied through the
//! backend by composition; this router never mints them and never executes
//! SQL itself. The retained internal native paths
//! (`GET .../supplier-bills/{bill_id}` detail client and
//! `POST .../supplier-bills/{match_id}/decision` command client) keep their
//! own routers; this router is the public-path mount that replaces the
//! TypeScript shell once composition mounts it behind the gateway gate.

use crate::adapters::supplier_bill_command_http::{
    SupplierBillCommandHttpBackend, SupplierBillCommandHttpResponse, SupplierBillDecideHttpRequest,
};
use crate::adapters::supplier_bill_detail_http::{
    SupplierBillDetailHttpBackend, SupplierBillDetailHttpRequest,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind, RecordId};
use std::{collections::BTreeMap, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;

pub struct SupplierBillIdHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact registered browser origin, for example `https://acme.jesadakorn.com`.
    pub origin: String,
    pub detail_backend: Arc<dyn SupplierBillDetailHttpBackend>,
    pub command_backend: Arc<dyn SupplierBillCommandHttpBackend>,
}

struct StateData {
    targets: BTreeMap<(String, String), SupplierBillIdHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "PROCUREMENT_REQUEST_INVALID",
        "Use one unambiguous Procurement supplier-bill request.",
    )
}

fn malformed() -> BusinessError {
    BusinessError::invalid(
        "SUPPLIER_BILL_INPUT_INVALID",
        "Use one bounded Procurement supplier-bill request.",
    )
}

fn key_required() -> BusinessError {
    BusinessError::invalid(
        "COMMAND_KEY_REQUIRED",
        "Idempotency-Key is required.",
    )
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn receipt_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMMAND_RECEIPT_INVALID",
        "The Procurement command acknowledgement could not be read back.",
    )
}

/// Retained shell mapping: a detail `NotFound` surfaces to the browser as
/// `404 SUPPLIER_BILL_NOT_FOUND`.
fn detail_error(error: BusinessError) -> BusinessError {
    if error.kind == FailureKind::NotFound {
        BusinessError::new(
            FailureKind::NotFound,
            "SUPPLIER_BILL_NOT_FOUND",
            "Supplier invoice review not found in this scope.",
        )
    } else {
        error
    }
}

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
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
                (1..=5).contains(&port.chars().count())
                    && port.bytes().all(|byte| byte.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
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

fn valid_match_id(id: &str) -> bool {
    !id.is_empty()
        && id.chars().count() <= 128
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn target<'a>(
    state: &'a StateData,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a SupplierBillIdHttpTarget, BusinessError> {
    let host = unique_header(headers, "host")?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

fn require_origin(
    headers: &HeaderMap,
    target: &SupplierBillIdHttpTarget,
) -> Result<(), BusinessError> {
    if unique_header(headers, "origin")?.is_some_and(|value| value != target.origin) {
        return Err(origin_forbidden());
    }
    Ok(())
}

fn require_json_content_type(headers: &HeaderMap) -> Result<(), BusinessError> {
    if !unique_header(headers, "content-type")?.is_some_and(|value| {
        value
            .split(';')
            .next()
            .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"))
    }) {
        return Err(malformed());
    }
    Ok(())
}

/// Decide receipt keeps the retained contract: the match id, version
/// `expectedVersion + 1`, and status `approved` or `returned`.
fn require_decide_receipt(
    data: &serde_json::Value,
    match_id: &str,
    expected_version: i64,
) -> Result<(), BusinessError> {
    let Some(object) = data.as_object() else {
        return Err(receipt_invalid());
    };
    let Some(version) = expected_version.checked_add(1) else {
        return Err(receipt_invalid());
    };
    let status = object.get("status").and_then(serde_json::Value::as_str);
    if object.get("id").and_then(serde_json::Value::as_str) != Some(match_id)
        || object.get("version").and_then(serde_json::Value::as_i64) != Some(version)
        || !matches!(status, Some("approved") | Some("returned"))
    {
        return Err(receipt_invalid());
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

/// Public `[id]` ingress replacing the retained TypeScript shell. Mount
/// behind the gateway Holding-audience gate for
/// `GET|POST /api/v1/holdings/{slug}/supplier-bills/{id}`.
pub fn supplier_bill_id_http_router(
    targets: Vec<SupplierBillIdHttpTarget>,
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
            return Err(BusinessError::invalid(
                "SUPPLIER_BILL_ID_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/supplier-bills/{id}",
            get(read_detail).post(decide_bill),
        )
        .with_state(Arc::new(StateData {
            targets: configured,
        })))
}

async fn read_detail(
    State(state): State<Arc<StateData>>,
    Path((slug, bill_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        if request.uri().query().is_some() {
            return Err(request_invalid());
        }
        let target = target(&state, request.headers(), &slug)?;
        require_origin(request.headers(), target)?;
        let bill_id = RecordId::new(bill_id).map_err(|_| request_invalid())?;
        target
            .detail_backend
            .read(SupplierBillDetailHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                bill_id: bill_id.as_str(),
                headers: request.headers(),
            })
            .await
            .map_err(detail_error)
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn decide_bill(
    State(state): State<Arc<StateData>>,
    Path((slug, match_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        if request.uri().query().is_some() {
            return Err(malformed());
        }
        if !valid_match_id(&match_id) {
            return Err(malformed());
        }
        let target = target(&state, request.headers(), &slug)?;
        require_origin(request.headers(), target)?;
        require_json_content_type(request.headers())?;
        let key = unique_header(request.headers(), "idempotency-key")?
            .filter(|value| !value.is_empty())
            .ok_or_else(key_required)?;
        let key = CommandKey::new(key)?;
        let headers = request.headers().clone();
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| malformed())?;
        let input: serde_json::Value = serde_json::from_slice(&body).map_err(|_| malformed())?;
        let expected_version = input
            .get("expectedVersion")
            .and_then(serde_json::Value::as_i64)
            .ok_or_else(malformed)?;
        let response: SupplierBillCommandHttpResponse = target
            .command_backend
            .decide(SupplierBillDecideHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                match_id: &match_id,
                key: &key,
                input: &input,
                headers: &headers,
            })
            .await?;
        require_decide_receipt(&response.data, &match_id, expected_version)?;
        if !response.context.is_object() {
            return Err(receipt_invalid());
        }
        Ok(response.value())
    }
    .await;
    match result {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::supplier_bill_command_http::{
        SupplierBillCaptureHttpRequest, SupplierBillCommandHttpFuture,
        SupplierBillPolicyHttpRequest,
    };
    use crate::adapters::supplier_bill_detail_http::{
        SupplierBillDetailHttpFuture, SupplierBillDetailHttpResponse,
    };

    struct DetailBackend;

    impl SupplierBillDetailHttpBackend for DetailBackend {
        fn read<'a>(
            &'a self,
            _: SupplierBillDetailHttpRequest<'a>,
        ) -> SupplierBillDetailHttpFuture<'a, SupplierBillDetailHttpResponse> {
            Box::pin(async {
                Ok(SupplierBillDetailHttpResponse {
                    data: serde_json::json!({"bill": {}, "canReview": true}),
                    context: serde_json::json!({"companyId": "c"}),
                })
            })
        }
    }

    struct CommandBackend;

    impl SupplierBillCommandHttpBackend for CommandBackend {
        fn capture<'a>(
            &'a self,
            _: SupplierBillCaptureHttpRequest<'a>,
        ) -> SupplierBillCommandHttpFuture<'a, SupplierBillCommandHttpResponse> {
            Box::pin(async { Err(BusinessError::invalid("TEST", "test")) })
        }

        fn decide<'a>(
            &'a self,
            _: SupplierBillDecideHttpRequest<'a>,
        ) -> SupplierBillCommandHttpFuture<'a, SupplierBillCommandHttpResponse> {
            Box::pin(async { Err(BusinessError::invalid("TEST", "test")) })
        }

        fn save_policy<'a>(
            &'a self,
            _: SupplierBillPolicyHttpRequest<'a>,
        ) -> SupplierBillCommandHttpFuture<'a, SupplierBillCommandHttpResponse> {
            Box::pin(async { Err(BusinessError::invalid("TEST", "test")) })
        }
    }

    fn target(host: &str, slug: &str) -> SupplierBillIdHttpTarget {
        SupplierBillIdHttpTarget {
            host: host.into(),
            holding_slug: slug.into(),
            origin: "https://acme.jesadakorn.com".into(),
            detail_backend: Arc::new(DetailBackend),
            command_backend: Arc::new(CommandBackend),
        }
    }

    #[test]
    fn slug_and_port_bounds_count_unicode_scalars() {
        assert!(valid_slug(&"a".repeat(128)));
        assert!(!valid_slug(&"a".repeat(129)));
        assert!(!valid_slug(&"é".repeat(128)));
        assert!(valid_origin("https://acme.jesadakorn.com:8443"));
        assert!(!valid_origin("https://acme.jesadakorn.com:é1234"));
        assert!(!valid_origin("https://acme.jesadakorn.com:123456"));
    }

    #[test]
    fn rejects_duplicate_and_invalid_targets() {
        assert!(supplier_bill_id_http_router(vec![target("acme.jesadakorn.com", "acme")]).is_ok());
        assert!(supplier_bill_id_http_router(vec![
            target("acme.jesadakorn.com", "acme"),
            target("acme.jesadakorn.com", "acme"),
        ])
        .is_err());
        let mut bad = target("acme.jesadakorn.com", "acme");
        bad.origin = "http://acme.jesadakorn.com".into();
        assert!(supplier_bill_id_http_router(vec![bad]).is_err());
    }

    #[test]
    fn detail_not_found_remaps_to_shell_code() {
        let mapped = detail_error(BusinessError::new(
            FailureKind::NotFound,
            "NOT_FOUND",
            "missing",
        ));
        assert_eq!(mapped.code, "SUPPLIER_BILL_NOT_FOUND");
        assert_eq!(mapped.kind, FailureKind::NotFound);
        let kept = detail_error(BusinessError::invalid("OTHER", "other"));
        assert_eq!(kept.code, "OTHER");
    }

    #[test]
    fn decide_receipt_requires_id_next_version_and_status() {
        let good = serde_json::json!({"id": "m1", "version": 3, "status": "approved"});
        assert!(require_decide_receipt(&good, "m1", 2).is_ok());
        let stale = serde_json::json!({"id": "m1", "version": 2, "status": "approved"});
        assert!(require_decide_receipt(&stale, "m1", 2).is_err());
        let wrong_status = serde_json::json!({"id": "m1", "version": 3, "status": "pending"});
        assert!(require_decide_receipt(&wrong_status, "m1", 2).is_err());
    }
}
