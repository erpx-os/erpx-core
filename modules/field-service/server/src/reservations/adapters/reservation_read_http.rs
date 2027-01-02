//! Native Field Service reservation readback axum ingress.
//!
//! Transport facts only: an exact registered Host/Holding pair, a closed
//! order/reservation identifier pair, no query string, and error mapping. The
//! backend is the composition-owned, SQL-executing owner read; it resolves the
//! Account session, current Company scope and the serializable unit. No
//! TypeScript proxy, SQL string or plan is accepted from the wire.
use crate::reservations::application::reservation_read_http::{FieldReservationReadbackQuery, project};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

pub type FieldReservationReadbackFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct FieldReservationReadbackRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub holding_id: &'a str,
    pub order_id: &'a str,
    pub reservation_id: &'a str,
    pub headers: &'a HeaderMap,
}

/// Composition executes the owner read on its own current unit and returns the
/// complete six-field witness. The router never executes or plans SQL.
pub trait FieldReservationReadbackBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        request: FieldReservationReadbackRequest<'a>,
    ) -> FieldReservationReadbackFuture<'a, Value>;
}

pub struct FieldReservationReadbackTarget {
    pub host: String,
    pub holding_slug: String,
    pub holding_id: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn FieldReservationReadbackBackend>,
}

struct ReservationReadbackState {
    targets: BTreeMap<(String, String), FieldReservationReadbackTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    BusinessError::invalid(
        "FIELD_SERVICE_RESERVATION_READ_INVALID",
        "Use one bounded Field reservation read.",
    )
}
fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "FIELD_SERVICE_RESERVATION_READ_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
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
fn bounded(value: Value) -> Response {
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
fn target<'a>(
    state: &'a ReservationReadbackState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a FieldReservationReadbackTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    let target = state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)?;
    if unique_header(headers, header::ORIGIN)?.is_some_and(|origin| origin != target.origin) {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        ));
    }
    Ok(target)
}

/// Build the exact Holding-target reservation readback router. Every target
/// must be a distinct registered host/slug pair with a valid browser Origin
/// and a non-empty Holding identifier.
pub fn field_reservation_readback_router(
    targets: Vec<FieldReservationReadbackTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || target.holding_id.is_empty()
            || target.holding_id.chars().count() > 200
            || !valid_origin(&target.origin)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/field-service/{order_id}/reservations/{reservation_id}",
            get(read_reservation),
        )
        .with_state(Arc::new(ReservationReadbackState {
            targets: configured,
        })))
}

impl ReservationReadbackState {
    /// Socket-free dispatch used by the axum handler and parity tests.
    /// Branch order matches the composition predecessor: exact
    /// Host/Holding target, browser Origin, query, closed identifiers,
    /// empty body, then the backend read and witness projection.
    async fn read(
        &self,
        headers: &HeaderMap,
        slug: &str,
        order: &str,
        reservation: &str,
        has_query: bool,
        body_empty: bool,
    ) -> Response {
        let result = async {
            let target = target(self, headers, slug)?;
            if has_query {
                return Err(malformed());
            }
            let query = FieldReservationReadbackQuery {
                holding_slug: target.holding_slug.clone(),
                order_id: order.to_owned(),
                reservation_id: reservation.to_owned(),
            };
            query.validate()?;
            if !body_empty {
                return Err(malformed());
            }
            let value = target
                .backend
                .read(FieldReservationReadbackRequest {
                    host: &target.host,
                    holding_slug: &target.holding_slug,
                    holding_id: &target.holding_id,
                    order_id: &query.order_id,
                    reservation_id: &query.reservation_id,
                    headers,
                })
                .await?;
            project(&value, &query, &target.holding_id)
        }
        .await;
        match result {
            Ok(value) => bounded(value),
            Err(error) => error_response(error),
        }
    }
}

async fn read_reservation(
    State(state): State<Arc<ReservationReadbackState>>,
    Path((slug, order, reservation)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let has_query = request.uri().query().is_some();
    let headers = request.headers().clone();
    let body_empty = to_bytes(request.into_body(), 0).await.is_ok();
    state
        .read(&headers, &slug, &order, &reservation, has_query, body_empty)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_and_slug_admission_is_closed() {
        assert!(valid_origin("https://acme.jesadakorn.com"));
        assert!(!valid_origin("http://acme.jesadakorn.com"));
        assert!(!valid_origin("https://acme.jesadakorn.com/path"));
        assert!(valid_slug("acme"));
        assert!(valid_slug("north-star_1"));
        assert!(!valid_slug("Acme"));
        assert!(!valid_slug("a/b"));
    }

    #[test]
    fn configured_targets_must_be_distinct() {
        let target = || FieldReservationReadbackTarget {
            host: "acme.jesadakorn.com".into(),
            holding_slug: "acme".into(),
            holding_id: "holding".into(),
            origin: "https://acme.jesadakorn.com".into(),
            backend: Arc::new(Noop),
        };
        assert!(field_reservation_readback_router(vec![target()]).is_ok());
        assert!(field_reservation_readback_router(vec![target(), target()]).is_err());
    }

    struct Noop;
    impl FieldReservationReadbackBackend for Noop {
        fn read<'a>(
            &'a self,
            _: FieldReservationReadbackRequest<'a>,
        ) -> FieldReservationReadbackFuture<'a, Value> {
            Box::pin(async {
                Err(BusinessError::new(
                    FailureKind::NotFound,
                    "NOT_FOUND",
                    "Not found.",
                ))
            })
        }
    }

    use std::sync::Mutex;

    struct Fake {
        value: Value,
        seen: Arc<Mutex<Vec<String>>>,
    }
    impl FieldReservationReadbackBackend for Fake {
        fn read<'a>(
            &'a self,
            request: FieldReservationReadbackRequest<'a>,
        ) -> FieldReservationReadbackFuture<'a, Value> {
            let value = self.value.clone();
            self.seen.lock().unwrap().push(format!(
                "{}:{}:{}:{}:{}",
                request.host,
                request.holding_slug,
                request.holding_id,
                request.order_id,
                request.reservation_id
            ));
            Box::pin(async move { Ok(value) })
        }
    }

    struct FailFake;
    impl FieldReservationReadbackBackend for FailFake {
        fn read<'a>(
            &'a self,
            _: FieldReservationReadbackRequest<'a>,
        ) -> FieldReservationReadbackFuture<'a, Value> {
            Box::pin(async {
                Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "BACKEND_DENIED",
                    "Backend denied.",
                ))
            })
        }
    }

    fn valid_payload() -> Value {
        serde_json::json!({
            "context": {
                "userId": "user", "holdingId": "holding", "companyId": "company",
                "branchId": null, "departmentId": null, "branchSlug": null,
                "departmentSlug": null, "assignmentId": "assignment",
                "assignmentVersion": 1, "revision": 0, "role": "technician",
                "assignmentScopeKind": "holding", "modules": [], "permissions": [],
                "expiresAt": 1800000010100i64
            },
            "order": {"id": "order", "status": "open", "version": 1},
            "receipt": {"id": "order", "status": "open", "version": 1},
            "event": {"version": 1, "actorId": "user", "reason": "reserved", "status": "open"},
            "reservation": {
                "id": "reservation", "orderId": "order", "warehouseId": "warehouse",
                "productId": "product", "quantityMilli": 1000, "consumedMilli": 0,
                "releasedMilli": 0, "expiresAt": 1800000010100i64
            },
            "stock": {"warehouseId": "warehouse", "productId": "product", "quantityMilli": 1000, "version": 1}
        })
    }
    fn fake_state(backend: Arc<dyn FieldReservationReadbackBackend>) -> ReservationReadbackState {
        ReservationReadbackState {
            targets: BTreeMap::from([(
                ("acme.jesadakorn.com".to_owned(), "acme".to_owned()),
                FieldReservationReadbackTarget {
                    host: "acme.jesadakorn.com".into(),
                    holding_slug: "acme".into(),
                    holding_id: "holding".into(),
                    origin: "https://acme.jesadakorn.com".into(),
                    backend,
                },
            )]),
        }
    }
    fn good_headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, "acme.jesadakorn.com".parse().unwrap());
        headers.insert(
            header::ORIGIN,
            "https://acme.jesadakorn.com".parse().unwrap(),
        );
        headers
    }
    fn wrong_origin_headers() -> HeaderMap {
        let mut headers = good_headers();
        headers.insert(header::ORIGIN, "https://other.example.com".parse().unwrap());
        headers
    }
    async fn status_and_body(response: Response) -> (StatusCode, String) {
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    }
    const NOT_FOUND_BODY: &str = "{\"error\":{\"code\":\"NOT_FOUND\",\"message\":\"Not found.\"}}";
    const BAD_ID_BODY: &str =
        "{\"error\":{\"code\":\"NOT_FOUND\",\"message\":\"Service order not found.\"}}";
    const MALFORMED_BODY: &str = "{\"error\":{\"code\":\"FIELD_SERVICE_RESERVATION_READ_INVALID\",\"message\":\"Use one bounded Field reservation read.\"}}";
    const ORIGIN_BODY: &str =
        "{\"error\":{\"code\":\"ORIGIN_FORBIDDEN\",\"message\":\"Use the application origin.\"}}";
    const UNAVAILABLE_BODY: &str = "{\"error\":{\"code\":\"NATIVE_SERVICE_UNAVAILABLE\",\"message\":\"Unable to confirm the reservation.\"}}";

    #[tokio::test]
    async fn success_exact_bytes_and_cache_headers() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let payload = valid_payload();
        let state = fake_state(Arc::new(Fake {
            value: payload.clone(),
            seen: seen.clone(),
        }));
        let response = state
            .read(&good_headers(), "acme", "order", "reservation", false, true)
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
        assert_eq!(
            response.headers().get(header::REFERRER_POLICY).unwrap(),
            "no-referrer"
        );
        assert_eq!(
            response
                .headers()
                .get(header::X_CONTENT_TYPE_OPTIONS)
                .unwrap(),
            "nosniff"
        );
        assert_eq!(
            response.headers().get(header::CONTENT_TYPE).unwrap(),
            "application/json"
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            ["acme.jesadakorn.com:acme:holding:order:reservation"]
        );
        let (_, body) = status_and_body(response).await;
        assert_eq!(body, serde_json::to_string(&payload).unwrap());
    }

    #[tokio::test]
    async fn error_branches_exact_bytes() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let state = fake_state(Arc::new(Fake {
            value: valid_payload(),
            seen: seen.clone(),
        }));
        async fn call(
            state: &ReservationReadbackState,
            headers: &HeaderMap,
            slug: &str,
            order: &str,
            reservation: &str,
            has_query: bool,
            body_empty: bool,
        ) -> (StatusCode, String) {
            status_and_body(
                state
                    .read(headers, slug, order, reservation, has_query, body_empty)
                    .await,
            )
            .await
        }
        assert_eq!(
            call(
                &state,
                &good_headers(),
                "other",
                "order",
                "reservation",
                false,
                true
            )
            .await,
            (StatusCode::NOT_FOUND, NOT_FOUND_BODY.to_owned())
        );
        assert_eq!(
            call(
                &state,
                &HeaderMap::new(),
                "acme",
                "order",
                "reservation",
                false,
                true
            )
            .await,
            (StatusCode::NOT_FOUND, NOT_FOUND_BODY.to_owned())
        );
        assert_eq!(
            call(
                &state,
                &wrong_origin_headers(),
                "acme",
                "order",
                "reservation",
                false,
                true
            )
            .await,
            (StatusCode::FORBIDDEN, ORIGIN_BODY.to_owned())
        );
        let mut duplicate = good_headers();
        duplicate.append(header::HOST, "acme.jesadakorn.com".parse().unwrap());
        assert_eq!(
            call(
                &state,
                &duplicate,
                "acme",
                "order",
                "reservation",
                false,
                true
            )
            .await,
            (StatusCode::UNPROCESSABLE_ENTITY, MALFORMED_BODY.to_owned())
        );
        assert_eq!(
            call(
                &state,
                &good_headers(),
                "acme",
                "order",
                "reservation",
                true,
                true
            )
            .await,
            (StatusCode::UNPROCESSABLE_ENTITY, MALFORMED_BODY.to_owned())
        );
        assert_eq!(
            call(
                &state,
                &good_headers(),
                "acme",
                "order",
                "reservation",
                false,
                false
            )
            .await,
            (StatusCode::UNPROCESSABLE_ENTITY, MALFORMED_BODY.to_owned())
        );
        // Closed identifier admission (application validate): 404, not 422.
        assert_eq!(
            call(
                &state,
                &good_headers(),
                "acme",
                "a\nb",
                "reservation",
                false,
                true
            )
            .await,
            (StatusCode::NOT_FOUND, BAD_ID_BODY.to_owned())
        );
        // Wrong Origin wins over a bad id (composition predecessor order).
        assert_eq!(
            call(
                &state,
                &wrong_origin_headers(),
                "acme",
                "a\nb",
                "reservation",
                false,
                true
            )
            .await,
            (StatusCode::FORBIDDEN, ORIGIN_BODY.to_owned())
        );
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn backend_error_and_witness_drift_exact_bytes() {
        let failing = fake_state(Arc::new(FailFake));
        assert_eq!(
            status_and_body(
                failing
                    .read(&good_headers(), "acme", "order", "reservation", false, true)
                    .await
            )
            .await,
            (
                StatusCode::FORBIDDEN,
                "{\"error\":{\"code\":\"BACKEND_DENIED\",\"message\":\"Backend denied.\"}}"
                    .to_owned()
            )
        );
        // Backend payload whose reservation id differs from the path id is
        // unavailable (503), never leaked.
        let seen = Arc::new(Mutex::new(Vec::new()));
        let state = fake_state(Arc::new(Fake {
            value: valid_payload(),
            seen,
        }));
        assert_eq!(
            status_and_body(
                state
                    .read(&good_headers(), "acme", "order", "other", false, true)
                    .await
            )
            .await,
            (StatusCode::SERVICE_UNAVAILABLE, UNAVAILABLE_BODY.to_owned())
        );
    }

    #[test]
    fn configuration_error_exact_code() {
        let target = FieldReservationReadbackTarget {
            host: "acme.jesadakorn.com".into(),
            holding_slug: "acme".into(),
            holding_id: "holding".into(),
            origin: "http://acme.jesadakorn.com".into(),
            backend: Arc::new(Noop),
        };
        let error = field_reservation_readback_router(vec![target]).unwrap_err();
        assert_eq!(error.code, "FIELD_SERVICE_RESERVATION_READ_CONFIG_INVALID");
        assert_eq!(
            error.message,
            "Use exact distinct registered Holding targets."
        );
        assert_eq!(error.kind, FailureKind::InvalidInput);
    }
}
