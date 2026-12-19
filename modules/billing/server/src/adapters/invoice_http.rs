//! Owner-local HTTP ingress for the native Billing invoice lifecycle.
//!
//! Paths stay inside the existing Management Billing API space
//! (`/api/v1/holdings/{holdingSlug}/billing/...`) and reuse the retained
//! response envelope `{data, context}` and error envelope
//! `{error:{code,message}}`. Transport facts only: registered Host/Holding
//! target, exact origin, Idempotency-Key, bounded exact JSON input and
//! business-error mapping. Account/Platform session, current Holding authority
//! and the serializable Control unit remain composition responsibilities
//! supplied through the backend trait.
use crate::domain::invoice::{
    BillingInvoiceCommand, CreateInvoice, FinalizeInvoice, UpdateInvoice, VoidInvoice,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, header, post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind, RecordId};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 8 * 1024;

pub type BillingInvoiceHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct BillingInvoiceHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub command: BillingInvoiceCommand,
    pub headers: &'a HeaderMap,
}

#[derive(Clone, Debug)]
pub struct BillingInvoiceHttpResponse {
    /// Exact `{ok:true}` command receipt.
    pub data: Value,
    /// Validated current context rendered by the composition backend.
    pub context: Value,
}

/// Composition owns the session, authority and serializable Control unit.
pub trait BillingInvoiceHttpBackend: Send + Sync {
    fn command<'a>(
        &'a self,
        request: BillingInvoiceHttpRequest<'a>,
    ) -> BillingInvoiceHttpFuture<'a, BillingInvoiceHttpResponse>;
}

pub struct BillingInvoiceHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub company_id: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn BillingInvoiceHttpBackend>,
}

pub struct BillingInvoiceHttpState {
    targets: BTreeMap<(String, String, String), BillingInvoiceHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a BillingInvoiceHttpTarget,
    host: &'a str,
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

fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "BILLING_INVOICE_REQUEST_INVALID",
        "Use one bounded Billing invoice request.",
    )
}

fn command_key_required() -> BusinessError {
    BusinessError::invalid(
        "COMMAND_KEY_REQUIRED",
        "Use a valid Idempotency-Key for this action.",
    )
}

fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "BILLING_INVOICE_SOURCE_INVALID",
        "The native Billing invoice response is unavailable.",
    )
}

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(request_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| request_invalid()))
        .transpose()
}

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        !rest.is_empty()
            && !rest
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
    }) || origin
        .strip_prefix("http://127.0.0.1:")
        .is_some_and(|port| {
            !port.is_empty() && port.chars().count() <= 5 && port.bytes().all(|byte| byte.is_ascii_digit())
        })
}

fn secured(mut response: Response) -> Response {
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response.headers_mut().insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

fn json_response(status: StatusCode, value: Value) -> Response {
    let mut response = (status, Json(value)).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    secured(response)
}

fn error_response(error: BusinessError) -> Response {
    let status = match error.kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    };
    json_response(
        status,
        json!({"error": {"code": error.code, "message": error.message}}),
    )
}

#[derive(Clone, Copy)]
enum Kind {
    Create,
    Update,
    Finalize,
    Void,
}

impl Kind {
    fn action(self) -> &'static str {
        match self {
            Self::Create => "create-invoice",
            Self::Update => "update-invoice",
            Self::Finalize => "finalize-invoice",
            Self::Void => "void-invoice",
        }
    }

    fn accepts(self, action: &str) -> bool {
        match self {
            Self::Create => matches!(action, "create-invoice" | "approve"),
            Self::Void => matches!(action, "void-invoice" | "void"),
            _ => action == self.action(),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct CreateBody {
    version: i64,
    reason: String,
    period_id: String,
    #[serde(default)]
    action: Option<String>,
    #[serde(default = "default_finalize")]
    finalize: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct InvoiceBody {
    version: i64,
    reason: String,
    #[serde(default)]
    action: Option<String>,
    #[serde(default)]
    invoice_id: Option<String>,
}

fn default_finalize() -> bool {
    true
}

fn action_ok(body: Option<&str>, kind: Kind) -> Result<(), BusinessError> {
    match body {
        Some(value) if !kind.accepts(value) => Err(request_invalid()),
        _ => Ok(()),
    }
}

fn invoice_id(value: &str) -> Result<RecordId, BusinessError> {
    RecordId::new(value).map_err(|_| request_invalid())
}

impl BillingInvoiceHttpState {
    pub fn new(targets: Vec<BillingInvoiceHttpTarget>) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || target.company_id.is_empty()
                || target.holding_slug.chars().count() > 128
                || !target.holding_slug.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'_' | b'-')
                })
                || !valid_origin(&target.origin)
                || configured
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
                return Err(BusinessError::invalid(
                    "BILLING_INVOICE_HTTP_CONFIGURATION_INVALID",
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
        let host = unique_header(headers, "host")?.ok_or_else(missing)?;
        let requested = unique_header(headers, "x-erpx-context-company")?;
        let selected = requested.and_then(|company| {
            self.targets.get(&(
                host.to_owned(),
                holding_slug.to_owned(),
                company.to_owned(),
            ))
        });
        let target = match selected {
            Some(target) => target,
            None => {
                let mut candidates = self
                    .targets
                    .iter()
                    .filter(|((h, s, _), _)| h == host && s == holding_slug);
                let (_, target) = candidates.next().ok_or_else(missing)?;
                if candidates.next().is_some() {
                    return Err(if requested.is_some() {
                        BusinessError::new(
                            FailureKind::Conflict,
                            "WORK_CONTEXT_CHANGED",
                            "Your work role changed. Reload and review before submitting.",
                        )
                    } else {
                        BusinessError::new(
                            FailureKind::Conflict,
                            "WORK_COMPANY_REQUIRED",
                            "Select the Company before reading this Holding workspace.",
                        )
                    });
                }
                target
            }
        };
        if unique_header(headers, "origin")?.is_none_or(|value| value != target.origin) {
            return Err(origin_forbidden());
        }
        Ok(ParsedTarget { target, host })
    }

    fn content_type(headers: &HeaderMap) -> Result<(), BusinessError> {
        let content_type = unique_header(headers, "content-type")?
            .ok_or_else(request_invalid)?
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if content_type != "application/json" {
            return Err(request_invalid());
        }
        Ok(())
    }

    fn command_key(headers: &HeaderMap) -> Result<CommandKey, BusinessError> {
        let key = unique_header(headers, "idempotency-key")?
            .filter(|value| !value.is_empty())
            .ok_or_else(command_key_required)?;
        CommandKey::new(key)
    }

    pub async fn create(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Response {
        match self
            .dispatch(headers, holding_slug, query, body, Kind::Create, None)
            .await
        {
            Ok(response) => response,
            Err(error) => error_response(error),
        }
    }

    pub async fn update(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        invoice: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Response {
        match self
            .dispatch(
                headers,
                holding_slug,
                query,
                body,
                Kind::Update,
                Some(invoice),
            )
            .await
        {
            Ok(response) => response,
            Err(error) => error_response(error),
        }
    }

    pub async fn finalize(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        invoice: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Response {
        match self
            .dispatch(
                headers,
                holding_slug,
                query,
                body,
                Kind::Finalize,
                Some(invoice),
            )
            .await
        {
            Ok(response) => response,
            Err(error) => error_response(error),
        }
    }

    pub async fn void(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        invoice: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Response {
        match self
            .dispatch(
                headers,
                holding_slug,
                query,
                body,
                Kind::Void,
                Some(invoice),
            )
            .await
        {
            Ok(response) => response,
            Err(error) => error_response(error),
        }
    }

    async fn dispatch(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
        kind: Kind,
        invoice: Option<&str>,
    ) -> Result<Response, BusinessError> {
        if query.is_some() {
            return Err(request_invalid());
        }
        let target = self.target(headers, holding_slug)?;
        Self::content_type(headers)?;
        let key = Self::command_key(headers)?;
        if body.len() > BODY_LIMIT {
            return Err(request_invalid());
        }
        let command = if matches!(kind, Kind::Create) {
            let parsed =
                serde_json::from_slice::<CreateBody>(body).map_err(|_| request_invalid())?;
            action_ok(parsed.action.as_deref(), kind)?;
            BillingInvoiceCommand::Create(CreateInvoice {
                key,
                expected_version: parsed.version,
                reason: parsed.reason,
                period_id: invoice_id(&parsed.period_id)?,
                finalize: parsed.finalize,
            })
        } else {
            let parsed =
                serde_json::from_slice::<InvoiceBody>(body).map_err(|_| request_invalid())?;
            action_ok(parsed.action.as_deref(), kind)?;
            let path_id = invoice_id(invoice.ok_or_else(request_invalid)?)?;
            if parsed
                .invoice_id
                .as_deref()
                .is_some_and(|value| value != path_id.as_str())
            {
                return Err(request_invalid());
            }
            match kind {
                Kind::Update => BillingInvoiceCommand::Update(UpdateInvoice {
                    key,
                    expected_version: parsed.version,
                    reason: parsed.reason,
                    invoice_id: path_id,
                }),
                Kind::Finalize => BillingInvoiceCommand::Finalize(FinalizeInvoice {
                    key,
                    expected_version: parsed.version,
                    reason: parsed.reason,
                    invoice_id: path_id,
                }),
                Kind::Void => BillingInvoiceCommand::Void(VoidInvoice {
                    key,
                    expected_version: parsed.version,
                    reason: parsed.reason,
                    invoice_id: path_id,
                }),
                Kind::Create => unreachable!(),
            }
        };
        // Validate the exact bounded request before the backend sees it. The
        // application repeats policy and owner-source checks in its own unit.
        command.validate()?;
        let response = target
            .target
            .backend
            .command(BillingInvoiceHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                command,
                headers,
            })
            .await?;
        if response.data != json!({"ok": true}) {
            return Err(source_invalid());
        }
        Ok(json_response(
            StatusCode::OK,
            json!({"data": {"ok": true}, "context": response.context}),
        ))
    }
}

async fn create_handler(
    State(state): State<Arc<BillingInvoiceHttpState>>,
    Path(holding_slug): Path<String>,
    request: Request,
) -> Response {
    let query = request.uri().query().map(str::to_owned);
    let headers = request.headers().clone();
    let body = match to_bytes(request.into_body(), BODY_LIMIT).await {
        Ok(body) => body,
        Err(_) => return error_response(request_invalid()),
    };
    state
        .create(&headers, &holding_slug, query.as_deref(), &body)
        .await
}

async fn update_handler(
    State(state): State<Arc<BillingInvoiceHttpState>>,
    Path((holding_slug, invoice)): Path<(String, String)>,
    request: Request,
) -> Response {
    let query = request.uri().query().map(str::to_owned);
    let headers = request.headers().clone();
    let body = match to_bytes(request.into_body(), BODY_LIMIT).await {
        Ok(body) => body,
        Err(_) => return error_response(request_invalid()),
    };
    state
        .update(&headers, &holding_slug, &invoice, query.as_deref(), &body)
        .await
}

async fn finalize_handler(
    State(state): State<Arc<BillingInvoiceHttpState>>,
    Path((holding_slug, invoice)): Path<(String, String)>,
    request: Request,
) -> Response {
    let query = request.uri().query().map(str::to_owned);
    let headers = request.headers().clone();
    let body = match to_bytes(request.into_body(), BODY_LIMIT).await {
        Ok(body) => body,
        Err(_) => return error_response(request_invalid()),
    };
    state
        .finalize(&headers, &holding_slug, &invoice, query.as_deref(), &body)
        .await
}

async fn void_handler(
    State(state): State<Arc<BillingInvoiceHttpState>>,
    Path((holding_slug, invoice)): Path<(String, String)>,
    request: Request,
) -> Response {
    let query = request.uri().query().map(str::to_owned);
    let headers = request.headers().clone();
    let body = match to_bytes(request.into_body(), BODY_LIMIT).await {
        Ok(body) => body,
        Err(_) => return error_response(request_invalid()),
    };
    state
        .void(&headers, &holding_slug, &invoice, query.as_deref(), &body)
        .await
}

pub fn billing_invoice_router(
    targets: Vec<BillingInvoiceHttpTarget>,
) -> Result<Router, BusinessError> {
    let state = Arc::new(BillingInvoiceHttpState::new(targets)?);
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/billing/invoices",
            post(create_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/billing/invoices/{invoice_id}/update",
            post(update_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/billing/invoices/{invoice_id}/finalize",
            post(finalize_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/billing/invoices/{invoice_id}/void",
            post(void_handler),
        )
        .with_state(state))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Fake {
        seen: Mutex<Vec<String>>,
        data: Value,
        fail: Option<BusinessError>,
    }

    fn describe(command: &BillingInvoiceCommand) -> String {
        match command {
            BillingInvoiceCommand::Create(command) => format!(
                "create|{}|{}|{}",
                command.key.as_str(),
                command.period_id.as_str(),
                command.finalize
            ),
            BillingInvoiceCommand::Update(command) => {
                format!("update|{}|{}", command.key.as_str(), command.invoice_id.as_str())
            }
            BillingInvoiceCommand::Finalize(command) => format!(
                "finalize|{}|{}",
                command.key.as_str(),
                command.invoice_id.as_str()
            ),
            BillingInvoiceCommand::Void(command) => {
                format!("void|{}|{}", command.key.as_str(), command.invoice_id.as_str())
            }
        }
    }

    impl BillingInvoiceHttpBackend for Fake {
        fn command<'a>(
            &'a self,
            request: BillingInvoiceHttpRequest<'a>,
        ) -> BillingInvoiceHttpFuture<'a, BillingInvoiceHttpResponse> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "{}|{}|{}|{}",
                    request.host,
                    request.holding_slug,
                    request.command.expected_version(),
                    describe(&request.command)
                ));
                if let Some(error) = self.fail.clone() {
                    return Err(error);
                }
                Ok(BillingInvoiceHttpResponse {
                    data: self.data.clone(),
                    context: json!({"companyId": "acme-co"}),
                })
            })
        }
    }

    fn state_with(
        data: Value,
        fail: Option<BusinessError>,
    ) -> (BillingInvoiceHttpState, Arc<Fake>) {
        let fake = Arc::new(Fake {
            seen: Mutex::new(Vec::new()),
            data,
            fail,
        });
        let state = BillingInvoiceHttpState::new(vec![BillingInvoiceHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            company_id: "acme-co".into(),
            origin: "https://acme.example.test".into(),
            backend: fake.clone(),
        }])
        .unwrap();
        (state, fake)
    }

    fn state() -> (BillingInvoiceHttpState, Arc<Fake>) {
        state_with(json!({"ok": true}), None)
    }

    fn headers(origin: Option<&str>, key: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("host", "acme.example.test".parse().unwrap());
        if let Some(origin) = origin {
            headers.insert("origin", origin.parse().unwrap());
        }
        if let Some(key) = key {
            headers.insert("idempotency-key", key.parse().unwrap());
        }
        headers.insert("content-type", "application/json".parse().unwrap());
        headers
    }

    fn default_headers() -> HeaderMap {
        headers(
            Some("https://acme.example.test"),
            Some("billing-invoice-key-0001"),
        )
    }

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        tokio::runtime::Runtime::new().unwrap().block_on(future)
    }

    fn exact_error(code: &str, message: &str) -> String {
        format!(r#"{{"error":{{"code":"{code}","message":"{message}"}}}}"#)
    }

    const NOT_FOUND: (&str, &str) = ("NOT_FOUND", "Not found.");
    const ORIGIN_FORBIDDEN: (&str, &str) = ("ORIGIN_FORBIDDEN", "Use the application origin.");
    const REQUEST_INVALID: (&str, &str) = (
        "BILLING_INVOICE_REQUEST_INVALID",
        "Use one bounded Billing invoice request.",
    );
    const COMMAND_KEY_REQUIRED: (&str, &str) = (
        "COMMAND_KEY_REQUIRED",
        "Use a valid Idempotency-Key for this action.",
    );
    const SOURCE_INVALID: (&str, &str) = (
        "BILLING_INVOICE_SOURCE_INVALID",
        "The native Billing invoice response is unavailable.",
    );
    const CONFIGURATION_INVALID: (&str, &str) = (
        "BILLING_INVOICE_HTTP_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    );
    const SUCCESS: &str = r#"{"context":{"companyId":"acme-co"},"data":{"ok":true}}"#;

    fn assert_secured(response: &Response) {
        assert_eq!(response.headers()["content-type"], "application/json");
        assert_eq!(response.headers()["cache-control"], "private, no-store");
        assert_eq!(response.headers()["referrer-policy"], "no-referrer");
        assert_eq!(response.headers()["x-content-type-options"], "nosniff");
    }

    fn body_of(response: Response) -> (StatusCode, String) {
        let status = response.status();
        let bytes = block_on(to_bytes(response.into_body(), 64 * 1024)).unwrap();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    }

    fn assert_error(response: Response, status: StatusCode, error: (&str, &str)) {
        assert_secured(&response);
        let (actual, body) = body_of(response);
        assert_eq!(actual, status);
        assert_eq!(body, exact_error(error.0, error.1));
    }

    fn assert_success(response: Response) {
        assert_secured(&response);
        let (status, body) = body_of(response);
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, SUCCESS);
    }

    const APPROVE: &[u8] =
        br#"{"action":"approve","version":4,"reason":"Approve the reviewed October costs","periodId":"period-10"}"#;
    const CREATE_DRAFT: &[u8] = br#"{"action":"create-invoice","version":4,"reason":"Create the reviewed draft","periodId":"period-10","finalize":false}"#;
    const CREATE_DEFAULTS: &[u8] =
        br#"{"version":0,"reason":"Create the reviewed invoice","periodId":"period-10"}"#;
    const CHANGE: &[u8] = br#"{"version":4,"reason":"Review the current invoice"}"#;

    #[test]
    fn invoice_create_forwards_exact_and_success_bytes() {
        {
            let (state, fake) = state();
            assert_success(block_on(state.create(&default_headers(), "acme", None, APPROVE)));
            assert_eq!(
                fake.seen.lock().unwrap().as_slice(),
                ["acme.example.test|acme|4|create|billing-invoice-key-0001|period-10|true"]
            );
        }

        {
            let (state, fake) = state();
            assert_success(block_on(state.create(
                &default_headers(),
                "acme",
                None,
                CREATE_DRAFT,
            )));
            assert_eq!(
                fake.seen.lock().unwrap().as_slice(),
                ["acme.example.test|acme|4|create|billing-invoice-key-0001|period-10|false"]
            );
        }

        // No action, no finalize and version 0 are the exact accepted defaults;
        // a charset parameter is also accepted.
        {
            let (state, fake) = state();
            assert_error(
                block_on(state.create(
                    &headers(None, Some("billing-invoice-key-0001")),
                    "acme",
                    None,
                    CREATE_DEFAULTS,
                )),
                StatusCode::FORBIDDEN,
                ORIGIN_FORBIDDEN,
            );
            let mut bounded = default_headers();
            bounded.insert(
                "content-type",
                "application/json; charset=utf-8".parse().unwrap(),
            );
            assert_success(block_on(state.create(&bounded, "acme", None, CREATE_DEFAULTS)));
            assert_eq!(
                fake.seen.lock().unwrap().as_slice(),
                ["acme.example.test|acme|0|create|billing-invoice-key-0001|period-10|true"]
            );
        }
    }

    #[test]
    fn invoice_update_finalize_and_void_forward_exact() {
        let (state, fake) = state();
        assert_success(block_on(state.update(
            &default_headers(),
            "acme",
            "invoice-10",
            None,
            CHANGE,
        )));
        assert_success(block_on(state.finalize(
            &default_headers(),
            "acme",
            "invoice-10",
            None,
            CHANGE,
        )));
        assert_success(block_on(state.void(
            &default_headers(),
            "acme",
            "invoice-10",
            None,
            CHANGE,
        )));
        // The retained `void` alias with a matching body invoiceId is accepted.
        assert_success(block_on(state.void(
            &default_headers(),
            "acme",
            "invoice-10",
            None,
            br#"{"action":"void","version":4,"reason":"Void the issued invoice","invoiceId":"invoice-10"}"#,
        )));
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            [
                "acme.example.test|acme|4|update|billing-invoice-key-0001|invoice-10",
                "acme.example.test|acme|4|finalize|billing-invoice-key-0001|invoice-10",
                "acme.example.test|acme|4|void|billing-invoice-key-0001|invoice-10",
                "acme.example.test|acme|4|void|billing-invoice-key-0001|invoice-10",
            ]
        );
    }

    #[test]
    fn invoice_rejects_transport_exact() {
        let (state, fake) = state();
        let origin = Some("https://acme.example.test");
        let key = Some("billing-invoice-key-0001");
        let mut no_host = default_headers();
        no_host.remove("host");
        let mut no_content_type = default_headers();
        no_content_type.remove("content-type");
        let mut wrong_content_type = default_headers();
        wrong_content_type.insert("content-type", "text/plain".parse().unwrap());
        let mut duplicate_host = default_headers();
        duplicate_host.append("host", HeaderValue::from_static("other.example.test"));

        for (request_headers, slug, query, body, status, error) in [
            (
                headers(Some("https://evil.test"), key),
                "acme",
                None,
                APPROVE,
                StatusCode::FORBIDDEN,
                ORIGIN_FORBIDDEN,
            ),
            (
                default_headers(),
                "other",
                None,
                APPROVE,
                StatusCode::NOT_FOUND,
                NOT_FOUND,
            ),
            (no_host, "acme", None, APPROVE, StatusCode::NOT_FOUND, NOT_FOUND),
            (
                headers(origin, None),
                "acme",
                None,
                APPROVE,
                StatusCode::UNPROCESSABLE_ENTITY,
                COMMAND_KEY_REQUIRED,
            ),
            (
                headers(origin, Some("")),
                "acme",
                None,
                APPROVE,
                StatusCode::UNPROCESSABLE_ENTITY,
                COMMAND_KEY_REQUIRED,
            ),
            (
                headers(origin, Some("short12")),
                "acme",
                None,
                APPROVE,
                StatusCode::UNPROCESSABLE_ENTITY,
                COMMAND_KEY_REQUIRED,
            ),
            (
                headers(origin, Some("billing invoice 0001")),
                "acme",
                None,
                APPROVE,
                StatusCode::UNPROCESSABLE_ENTITY,
                COMMAND_KEY_REQUIRED,
            ),
            (
                no_content_type,
                "acme",
                None,
                APPROVE,
                StatusCode::UNPROCESSABLE_ENTITY,
                REQUEST_INVALID,
            ),
            (
                wrong_content_type,
                "acme",
                None,
                APPROVE,
                StatusCode::UNPROCESSABLE_ENTITY,
                REQUEST_INVALID,
            ),
            (
                duplicate_host,
                "acme",
                None,
                APPROVE,
                StatusCode::UNPROCESSABLE_ENTITY,
                REQUEST_INVALID,
            ),
            (
                default_headers(),
                "acme",
                Some("force=1"),
                APPROVE,
                StatusCode::UNPROCESSABLE_ENTITY,
                REQUEST_INVALID,
            ),
        ] {
            assert_error(
                block_on(state.create(&request_headers, slug, query, body)),
                status,
                error,
            );
        }

        let mut oversize = APPROVE.to_vec();
        oversize.resize(8 * 1024 + 1, b' ');
        assert_error(
            block_on(state.create(&default_headers(), "acme", None, &oversize)),
            StatusCode::UNPROCESSABLE_ENTITY,
            REQUEST_INVALID,
        );
        assert!(fake.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn invoice_rejects_body_identity_exact() {
        let (state, fake) = state();
        let invalid = StatusCode::UNPROCESSABLE_ENTITY;

        assert_error(
            block_on(state.void(
                &default_headers(),
                "acme",
                "invoice-10",
                None,
                br#"{"version":4,"reason":"Review the current invoice","invoiceId":"invoice-other"}"#,
            )),
            invalid,
            REQUEST_INVALID,
        );
        assert_error(
            block_on(state.update(
                &default_headers(),
                "acme",
                "invoice-10",
                None,
                br#"{"action":"void","version":4,"reason":"Review the current invoice"}"#,
            )),
            invalid,
            REQUEST_INVALID,
        );
        assert_error(
            block_on(state.create(
                &default_headers(),
                "acme",
                None,
                br#"{"action":"enroll","version":4,"reason":"Approve the reviewed October costs","periodId":"period-10"}"#,
            )),
            invalid,
            REQUEST_INVALID,
        );
        assert_error(
            block_on(state.create(
                &default_headers(),
                "acme",
                None,
                br#"{"version":4,"reason":"Approve the reviewed October costs","periodId":"period-10","extra":true}"#,
            )),
            invalid,
            REQUEST_INVALID,
        );
        assert_error(
            block_on(state.create(
                &default_headers(),
                "acme",
                None,
                br#"{"version":4,"reason":"Create the reviewed draft","periodId":"period-10","finalize":"yes"}"#,
            )),
            invalid,
            REQUEST_INVALID,
        );
        assert_error(
            block_on(state.create(
                &default_headers(),
                "acme",
                None,
                br#"{"version":4,"reason":"Approve the reviewed October costs","periodId":""}"#,
            )),
            invalid,
            REQUEST_INVALID,
        );
        assert_error(
            block_on(state.void(&default_headers(), "acme", "", None, CHANGE)),
            invalid,
            REQUEST_INVALID,
        );
        assert_error(
            block_on(state.create(
                &default_headers(),
                "acme",
                None,
                br#"{"version":-1,"reason":"Approve the reviewed October costs","periodId":"period-10"}"#,
            )),
            invalid,
            REQUEST_INVALID,
        );
        assert_error(
            block_on(state.update(
                &default_headers(),
                "acme",
                "invoice-10",
                None,
                br#"{"version":4,"reason":"no"}"#,
            )),
            invalid,
            REQUEST_INVALID,
        );
        assert_error(
            block_on(state.update(
                &default_headers(),
                "acme",
                "invoice-10",
                None,
                br#"{"version":4,"reason":"Bad\u0001reason here"}"#,
            )),
            invalid,
            REQUEST_INVALID,
        );
        assert!(fake.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn invoice_business_failures_exact() {
        for (kind, expected) in [
            (FailureKind::InvalidInput, StatusCode::UNPROCESSABLE_ENTITY),
            (FailureKind::Unauthenticated, StatusCode::UNAUTHORIZED),
            (FailureKind::Forbidden, StatusCode::FORBIDDEN),
            (FailureKind::NotFound, StatusCode::NOT_FOUND),
            (FailureKind::Conflict, StatusCode::CONFLICT),
            (FailureKind::Unavailable, StatusCode::SERVICE_UNAVAILABLE),
        ] {
            let fail = match kind {
                FailureKind::InvalidInput => {
                    BusinessError::invalid("INVOICE_TEST", "Review the invoice.")
                }
                other => BusinessError::new(other, "INVOICE_TEST", "Review the invoice."),
            };
            let (state, _) = state_with(json!({"ok": true}), Some(fail));
            assert_error(
                block_on(state.create(&default_headers(), "acme", None, APPROVE)),
                expected,
                ("INVOICE_TEST", "Review the invoice."),
            );
        }
    }

    #[test]
    fn invoice_unexpected_backend_payload_exact() {
        let (state, _) = state_with(json!({"ok": false}), None);
        assert_error(
            block_on(state.create(&default_headers(), "acme", None, APPROVE)),
            StatusCode::SERVICE_UNAVAILABLE,
            SOURCE_INVALID,
        );
    }

    #[test]
    fn routes_by_context_company_and_rejects_closed() {
        fn fake() -> Arc<Fake> {
            Arc::new(Fake {
                seen: Mutex::new(Vec::new()),
                data: json!({"ok": true}),
                fail: None,
            })
        }
        fn target(company_id: &str, backend: Arc<Fake>) -> BillingInvoiceHttpTarget {
            BillingInvoiceHttpTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                company_id: company_id.into(),
                origin: "https://acme.example.test".into(),
                backend,
            }
        }
        fn company_headers(company: Option<&str>) -> HeaderMap {
            let mut headers = headers(Some("https://acme.example.test"), None);
            if let Some(company) = company {
                headers.insert("x-erpx-context-company", company.parse().unwrap());
            }
            headers
        }
        let state = BillingInvoiceHttpState::new(vec![
            target("acme-co", fake()),
            target("beacon-co", fake()),
        ])
        .unwrap();
        let beacon_headers = company_headers(Some("beacon-co"));
        let parsed = state.target(&beacon_headers, "acme").unwrap();
        assert_eq!(parsed.target.company_id, "beacon-co");
        let acme_headers = company_headers(Some("acme-co"));
        let parsed = state.target(&acme_headers, "acme").unwrap();
        assert_eq!(parsed.target.company_id, "acme-co");
        let error = state
            .target(&company_headers(Some("other-co")), "acme")
            .err()
            .unwrap();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
        let error = state.target(&company_headers(None), "acme").err().unwrap();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "WORK_COMPANY_REQUIRED");
    }

    #[test]
    fn invoice_configuration_invalid_exact() {
        let fake = Arc::new(Fake {
            seen: Mutex::new(Vec::new()),
            data: json!({"ok": true}),
            fail: None,
        });
        let target = || BillingInvoiceHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            company_id: "acme-co".into(),
            origin: "https://acme.example.test".into(),
            backend: fake.clone(),
        };
        let assert_configuration_error = |error: BusinessError| {
            assert_eq!(error.code, CONFIGURATION_INVALID.0);
            assert_eq!(error.message, CONFIGURATION_INVALID.1);
        };

        assert_configuration_error(
            BillingInvoiceHttpState::new(vec![target(), target()])
                .err()
                .unwrap(),
        );
        let router_error = billing_invoice_router(vec![target(), target()]).unwrap_err();
        assert_configuration_error(router_error);

        let mut bad_origin = target();
        bad_origin.origin = "https://acme.example.test/path".into();
        assert_configuration_error(
            BillingInvoiceHttpState::new(vec![bad_origin]).err().unwrap(),
        );

        let mut bad_slug = target();
        bad_slug.holding_slug = "Acme".into();
        assert_configuration_error(
            BillingInvoiceHttpState::new(vec![bad_slug]).err().unwrap(),
        );

        let mut empty_host = target();
        empty_host.host = String::new();
        assert_configuration_error(
            BillingInvoiceHttpState::new(vec![empty_host]).err().unwrap(),
        );

        assert!(billing_invoice_router(vec![target()]).is_ok());
        assert!(BillingInvoiceHttpState::new(Vec::new()).is_ok());
    }

    #[tokio::test]
    async fn invoice_handlers_serve_exact_success_and_rejections() {
        use erpx_platform_runtime_server::public::http_support::body::Body;

        let (state, fake) = state();
        let state = Arc::new(state);

        fn request(uri: &str, body: &[u8]) -> Request {
            Request::builder()
                .method("POST")
                .uri(uri)
                .header("host", "acme.example.test")
                .header("origin", "https://acme.example.test")
                .header("idempotency-key", "billing-invoice-key-0001")
                .header("content-type", "application/json")
                .body(Body::from(body.to_vec()))
                .unwrap()
        }

        async fn assert_success_async(response: Response) {
            assert_secured(&response);
            assert_eq!(response.status(), StatusCode::OK);
            let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
            assert_eq!(String::from_utf8(bytes.to_vec()).unwrap(), SUCCESS);
        }

        let response = create_handler(
            State(state.clone()),
            Path("acme".into()),
            request("/api/v1/holdings/acme/billing/invoices", APPROVE),
        )
        .await;
        assert_success_async(response).await;

        let response = void_handler(
            State(state.clone()),
            Path(("acme".into(), "invoice-10".into())),
            request(
                "/api/v1/holdings/acme/billing/invoices/invoice-10/void",
                CHANGE,
            ),
        )
        .await;
        assert_success_async(response).await;

        let response = create_handler(
            State(state.clone()),
            Path("acme".into()),
            request("/api/v1/holdings/acme/billing/invoices?force=1", APPROVE),
        )
        .await;
        assert_secured(&response);
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
        assert_eq!(
            String::from_utf8(bytes.to_vec()).unwrap(),
            exact_error(REQUEST_INVALID.0, REQUEST_INVALID.1)
        );

        let response = create_handler(
            State(state),
            Path("acme".into()),
            request(
                "/api/v1/holdings/acme/billing/invoices",
                &vec![b' '; 8 * 1024 + 1],
            ),
        )
        .await;
        assert_secured(&response);
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
        assert_eq!(
            String::from_utf8(bytes.to_vec()).unwrap(),
            exact_error(REQUEST_INVALID.0, REQUEST_INVALID.1)
        );

        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            [
                "acme.example.test|acme|4|create|billing-invoice-key-0001|period-10|true",
                "acme.example.test|acme|4|void|billing-invoice-key-0001|invoice-10",
            ]
        );
    }
}
