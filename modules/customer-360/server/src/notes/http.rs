//! Native Customer 360 contact-note HTTP ingress.
//!
//! Transport facts only: registered Host/Holding target, one exact customer or
//! order source, bounded cursor-free read and one idempotent command. Current
//! Account authority, source visibility, same-person policy and the serializable
//! owner unit remain composition responsibilities behind the backend trait.
use crate::notes::domain::{
    ChangeCustomerNoteInput, CreateCustomerNoteInput, CustomerNoteCommandResult, CustomerNotesView,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const QUERY_LIMIT: usize = 4 * 1024;
const BODY_LIMIT: usize = 32 * 1024;
const KEY_LIMIT: usize = 180;

pub type CustomerNotesHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct CustomerNotesHttpReadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub customer_id: Option<&'a str>,
    pub order_id: Option<&'a str>,
}

pub struct CustomerNotesHttpCommandRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a str,
    pub body: serde_json::Value,
}

pub trait CustomerNotesHttpBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        request: CustomerNotesHttpReadRequest<'a>,
    ) -> CustomerNotesHttpFuture<'a, CustomerNotesView>;
    fn command<'a>(
        &'a self,
        request: CustomerNotesHttpCommandRequest<'a>,
    ) -> CustomerNotesHttpFuture<'a, CustomerNoteCommandResult>;
}

pub struct CustomerNotesHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub company_id: String,
    pub backend: Arc<dyn CustomerNotesHttpBackend>,
}

struct CustomerNotesHttpState {
    targets: BTreeMap<(String, String, String), CustomerNotesHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "CUSTOMER_NOTE_REQUEST_INVALID",
        "Use one bounded contact-note request.",
    )
}
fn key_required() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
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
fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "CUSTOMER_NOTE_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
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
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
}
fn valid_id(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 200 && !value.chars().any(char::is_control)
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
fn respond<T: serde::Serialize>(result: Result<T, BusinessError>) -> Response {
    match result {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(error) => error_response(error),
    }
}
fn target<'a>(
    state: &'a CustomerNotesHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a CustomerNotesHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    let requested = unique_header(headers, HeaderName::from_static("x-erpx-context-company"))?;
    if let Some(company) = requested {
        if let Some(target) = state
            .targets
            .get(&(host.to_owned(), slug.to_owned(), company.to_owned()))
        {
            return Ok(target);
        }
        if state
            .targets
            .keys()
            .any(|(h, s, _)| h == host && s == slug)
        {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "WORK_CONTEXT_CHANGED",
                "Your work role changed. Reload and review before submitting.",
            ));
        }
        return Err(missing());
    }
    let mut candidates = state
        .targets
        .iter()
        .filter(|((h, s, _), _)| h == host && s == slug);
    let (_, target) = candidates.next().ok_or_else(missing)?;
    if candidates.next().is_some() {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "WORK_COMPANY_REQUIRED",
            "Select the Company before reading this Holding workspace.",
        ));
    }
    Ok(target)
}
fn require_origin(
    target: &CustomerNotesHttpTarget,
    headers: &HeaderMap,
    mutation: bool,
) -> Result<(), BusinessError> {
    let origin = unique_header(headers, header::ORIGIN)?;
    if mutation && origin != Some(target.origin.as_str())
        || origin.is_some_and(|value| value != target.origin)
    {
        return Err(origin_forbidden());
    }
    Ok(())
}

async fn read(
    State(state): State<Arc<CustomerNotesHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let query = request.uri().query().unwrap_or("").to_owned();
    let result: Result<CustomerNotesView, BusinessError> = async move {
        let target = target(&state, &headers, &slug)?;
        require_origin(target, &headers, false)?;
        if query.chars().count() > QUERY_LIMIT {
            return Err(malformed());
        }
        let mut customer_id = None;
        let mut order_id = None;
        for pair in query.split('&').filter(|value| !value.is_empty()) {
            let (name, value) = pair.split_once('=').ok_or_else(malformed)?;
            let value = percent_decode(value)?;
            match name {
                "customerId" if customer_id.is_none() => customer_id = Some(value),
                "orderId" if order_id.is_none() => order_id = Some(value),
                _ => return Err(malformed()),
            }
        }
        if customer_id.is_some() == order_id.is_some() {
            return Err(BusinessError::new(
                FailureKind::InvalidInput,
                "SOURCE_REQUIRED",
                "Choose exactly one order or customer source.",
            ));
        }
        if customer_id
            .as_deref()
            .or(order_id.as_deref())
            .is_some_and(|id| !valid_id(id))
        {
            return Err(malformed());
        }
        target
            .backend
            .read(CustomerNotesHttpReadRequest {
                host: unique_header(&headers, header::HOST)?.ok_or_else(missing)?,
                holding_slug: &slug,
                headers: &headers,
                customer_id: customer_id.as_deref(),
                order_id: order_id.as_deref(),
            })
            .await
    }
    .await;
    respond(result)
}

async fn command(
    State(state): State<Arc<CustomerNotesHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let body = match to_bytes(request.into_body(), BODY_LIMIT).await {
        Ok(body) => body,
        Err(_) => return error_response(malformed()),
    };
    let result: Result<CustomerNoteCommandResult, BusinessError> = async move {
        let target = target(&state, &headers, &slug)?;
        require_origin(target, &headers, true)?;
        let key = unique_header(&headers, HeaderName::from_static("idempotency-key"))?
            .ok_or_else(key_required)?;
        if key.chars().count() < 8 || key.chars().count() > KEY_LIMIT || key.chars().any(char::is_control) {
            return Err(key_required());
        }
        if unique_header(&headers, header::CONTENT_TYPE)?
            .is_none_or(|value| !value.starts_with("application/json"))
        {
            return Err(malformed());
        }
        let value: serde_json::Value = serde_json::from_slice(&body).map_err(|_| malformed())?;
        // Parse both shapes here so an unknown or extra field never reaches the
        // owner unit. The owner revalidates every value against current facts.
        if value.get("id").is_some() {
            let input: ChangeCustomerNoteInput =
                serde_json::from_value(value.clone()).map_err(|_| malformed())?;
            input.validate()?;
        } else {
            let input: CreateCustomerNoteInput =
                serde_json::from_value(value.clone()).map_err(|_| malformed())?;
            input.validate(i64::MAX)?;
        }
        target
            .backend
            .command(CustomerNotesHttpCommandRequest {
                host: unique_header(&headers, header::HOST)?.ok_or_else(missing)?,
                holding_slug: &slug,
                headers: &headers,
                key,
                body: value,
            })
            .await
    }
    .await;
    respond(result)
}

fn percent_decode(value: &str) -> Result<String, BusinessError> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            if index + 2 >= bytes.len() {
                return Err(malformed());
            }
            let high = hex(bytes[index + 1]).ok_or_else(malformed)?;
            let low = hex(bytes[index + 2]).ok_or_else(malformed)?;
            out.push(high * 16 + low);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).map_err(|_| malformed())
}
fn hex(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}

pub fn customer_notes_http_router(
    targets: Vec<CustomerNotesHttpTarget>,
) -> Result<Router, BusinessError> {
    let mut map = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || target.company_id.is_empty()
            || map
                .insert(
                    (
                        target.host.clone(),
                        target.holding_slug.clone(),
                        target.company_id.clone(),
                    ),
                    target,
                )
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/customer-notes",
            get(read).post(command),
        )
        .with_state(Arc::new(CustomerNotesHttpState { targets: map })))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Probe;

    impl CustomerNotesHttpBackend for Probe {
        fn read<'a>(
            &'a self,
            _request: CustomerNotesHttpReadRequest<'a>,
        ) -> CustomerNotesHttpFuture<'a, CustomerNotesView> {
            Box::pin(async { Err(missing()) })
        }

        fn command<'a>(
            &'a self,
            _request: CustomerNotesHttpCommandRequest<'a>,
        ) -> CustomerNotesHttpFuture<'a, CustomerNoteCommandResult> {
            Box::pin(async { Err(missing()) })
        }
    }

    fn note_target(company_id: &str) -> CustomerNotesHttpTarget {
        CustomerNotesHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            company_id: company_id.into(),
            backend: Arc::new(Probe),
        }
    }

    fn state(targets: Vec<CustomerNotesHttpTarget>) -> CustomerNotesHttpState {
        CustomerNotesHttpState {
            targets: targets
                .into_iter()
                .map(|target| {
                    (
                        (
                            target.host.clone(),
                            target.holding_slug.clone(),
                            target.company_id.clone(),
                        ),
                        target,
                    )
                })
                .collect(),
        }
    }

    fn err(result: Result<&CustomerNotesHttpTarget, BusinessError>) -> BusinessError {
        match result {
            Err(error) => error,
            Ok(_) => panic!("expected target selection error"),
        }
    }

    fn headers(company: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static("acme.example.test"));
        if let Some(company) = company {
            headers.insert(
                HeaderName::from_static("x-erpx-context-company"),
                HeaderValue::from_str(company).unwrap(),
            );
        }
        headers
    }

    #[test]
    fn configuration_keys_by_exact_host_holding_company_triple() {
        assert!(customer_notes_http_router(vec![note_target("company-1")]).is_ok());
        assert!(
            customer_notes_http_router(vec![note_target("company-1"), note_target("company-2")])
                .is_ok()
        );
        assert!(
            customer_notes_http_router(vec![note_target("company-1"), note_target("company-1")])
                .is_err()
        );
        assert!(customer_notes_http_router(vec![note_target("")]).is_err());
    }

    #[test]
    fn selection_picks_exact_company_and_preserves_single_target() {
        let multi = state(vec![note_target("company-1"), note_target("company-2")]);
        assert_eq!(
            target(&multi, &headers(Some("company-2")), "acme")
                .unwrap()
                .company_id,
            "company-2"
        );
        let single = state(vec![note_target("company-1")]);
        assert_eq!(
            target(&single, &headers(None), "acme").unwrap().company_id,
            "company-1"
        );
    }

    #[test]
    fn selection_fails_closed_on_explicit_mismatch_or_missing_multi_company() {
        let multi = state(vec![note_target("company-1"), note_target("company-2")]);
        let missing_company = err(target(&multi, &headers(None), "acme"));
        assert_eq!(missing_company.code, "WORK_COMPANY_REQUIRED");
        assert_eq!(missing_company.kind, FailureKind::Conflict);
        let forged = err(target(&multi, &headers(Some("company-unknown")), "acme"));
        assert_eq!(forged.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(forged.kind, FailureKind::Conflict);
        let single = state(vec![note_target("company-1")]);
        let mismatched = err(target(&single, &headers(Some("company-unknown")), "acme"));
        assert_eq!(mismatched.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(mismatched.kind, FailureKind::Conflict);
        let mut duplicate = headers(Some("company-1"));
        duplicate.append(
            HeaderName::from_static("x-erpx-context-company"),
            HeaderValue::from_static("company-2"),
        );
        assert_eq!(
            err(target(&multi, &duplicate, "acme")).kind,
            FailureKind::InvalidInput
        );
    }

    #[test]
    fn selection_404s_unknown_host_or_slug() {
        let known = state(vec![note_target("company-1")]);
        let mut wrong_host = headers(Some("company-1"));
        wrong_host.insert(
            header::HOST,
            HeaderValue::from_static("unknown.example.test"),
        );
        assert_eq!(err(target(&known, &wrong_host, "acme")).code, "NOT_FOUND");
        assert_eq!(
            err(target(&known, &headers(Some("company-1")), "unknown")).code,
            "NOT_FOUND"
        );
        assert_eq!(err(target(&known, &headers(None), "unknown")).code, "NOT_FOUND");
    }
}
