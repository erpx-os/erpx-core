//! Owner-local HTTP ingress for the native Finance VAT tax
//! register commands.
//!
//! Canonical public successors of the TS catch-all arms
//! `POST finance/tax-entries` (201),
//! `POST finance/tax-entries/{id}/{approve,reject}` (200),
//! `POST finance/tax-entries/{id}/corrections` (201),
//! `POST finance/vat-corrections/{id}/{approve,reject}` (200),
//! `POST finance/vat-packages` (201) and
//! `POST finance/vat-packages/{id}/{approve,export,file,supersede}`
//! (200). Transport facts only, in retained handler order:
//! registered Host/Holding target, exact origin, bounded JSON
//! body, schema-valid input, then the `Idempotency-Key` gate
//! (`needCommand`). The Account session, Finance permissions,
//! the `finance.tax` purchase decisions, cross-owner ports and
//! the serializable owner unit (including
//! `lock_finance_tax_register_command_sources` and the command
//! services in `finance_tax_register_command`) remain
//! composition responsibilities supplied through the backend
//! trait.
use super::finance_tax_register_command::{
    VatCorrectionInput, VatCorrectionResult, VatEntryInput, VatEntryResult, VatExportResult,
    VatFilingInput, VatPackageInput, VatPackageResult, VatReviewInput, VatReviewResult,
    validate_vat_correction, validate_vat_entry, validate_vat_filing, validate_vat_package,
    validate_vat_review,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    header, post, serde_json, to_bytes,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::Serialize;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 256 * 1024;

pub type FinanceTaxRegisterCommandHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Serialize)]
pub struct FinanceTaxRegisterCommandResponse<T> {
    pub data: T,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FinanceTaxRegisterCommandOriginPolicy {
    #[default]
    Production,
    NonProduction,
}

macro_rules! request_struct {
    ($name:ident, $input:ty, $(pub $field:ident: &'a str),* $(,)?) => {
        pub struct $name<'a> {
            pub host: &'a str,
            pub holding_slug: &'a str,
            pub headers: &'a HeaderMap,
            pub key: &'a CommandKey,
            $(pub $field: &'a str,)*
            pub input: $input,
        }
    };
}

request_struct!(FinanceTaxRegisterEntryRequest, VatEntryInput,);
request_struct!(
    FinanceTaxRegisterEntryReviewRequest,
    VatReviewInput,
    pub entry_id: &'a str,
    pub action: &'a str
);
request_struct!(
    FinanceTaxRegisterCorrectionRequest,
    VatCorrectionInput,
    pub entry_id: &'a str
);
request_struct!(
    FinanceTaxRegisterCorrectionReviewRequest,
    VatReviewInput,
    pub correction_id: &'a str,
    pub action: &'a str
);
request_struct!(FinanceTaxRegisterPackageRequest, VatPackageInput,);
request_struct!(
    FinanceTaxRegisterPackageReviewRequest,
    VatReviewInput,
    pub package_id: &'a str,
    pub action: &'a str
);
request_struct!(
    FinanceTaxRegisterFilingRequest,
    VatFilingInput,
    pub package_id: &'a str
);

/// Composition-owned session, authority, ports and owner-unit adapter.
pub trait FinanceTaxRegisterCommandHttpBackend: Send + Sync {
    fn prepare_entry<'a>(
        &'a self,
        request: FinanceTaxRegisterEntryRequest<'a>,
    ) -> FinanceTaxRegisterCommandHttpFuture<'a, VatEntryResult>;
    fn review_entry<'a>(
        &'a self,
        request: FinanceTaxRegisterEntryReviewRequest<'a>,
    ) -> FinanceTaxRegisterCommandHttpFuture<'a, VatReviewResult>;
    fn prepare_correction<'a>(
        &'a self,
        request: FinanceTaxRegisterCorrectionRequest<'a>,
    ) -> FinanceTaxRegisterCommandHttpFuture<'a, VatCorrectionResult>;
    fn review_correction<'a>(
        &'a self,
        request: FinanceTaxRegisterCorrectionReviewRequest<'a>,
    ) -> FinanceTaxRegisterCommandHttpFuture<'a, VatCorrectionResult>;
    fn prepare_package<'a>(
        &'a self,
        request: FinanceTaxRegisterPackageRequest<'a>,
    ) -> FinanceTaxRegisterCommandHttpFuture<'a, VatPackageResult>;
    fn approve_package<'a>(
        &'a self,
        request: FinanceTaxRegisterPackageReviewRequest<'a>,
    ) -> FinanceTaxRegisterCommandHttpFuture<'a, VatReviewResult>;
    fn export_package<'a>(
        &'a self,
        request: FinanceTaxRegisterPackageReviewRequest<'a>,
    ) -> FinanceTaxRegisterCommandHttpFuture<'a, VatExportResult>;
    fn file_package<'a>(
        &'a self,
        request: FinanceTaxRegisterFilingRequest<'a>,
    ) -> FinanceTaxRegisterCommandHttpFuture<'a, VatReviewResult>;
    fn supersede_package<'a>(
        &'a self,
        request: FinanceTaxRegisterPackageReviewRequest<'a>,
    ) -> FinanceTaxRegisterCommandHttpFuture<'a, VatReviewResult>;
}

pub struct FinanceTaxRegisterCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn FinanceTaxRegisterCommandHttpBackend>,
}

pub struct FinanceTaxRegisterCommandHttpState {
    targets: BTreeMap<(String, String), FinanceTaxRegisterCommandHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceTaxRegisterCommandHttpTarget,
    host: &'a str,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn action_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Finance resource not found.",
    )
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn invalid_json() -> BusinessError {
    BusinessError::invalid("INVALID_JSON", "Request body must be valid JSON.")
}

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

fn key_required() -> BusinessError {
    BusinessError::invalid("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required.")
}

fn key_invalid() -> BusinessError {
    BusinessError::invalid(
        "COMMAND_KEY_REQUIRED",
        "Use a valid Idempotency-Key for this action.",
    )
}

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(BusinessError::invalid(
            "VALIDATION_FAILED",
            "Use one unambiguous request header value.",
        ));
    }
    first
        .map(|value| {
            value
                .to_str()
                .map_err(|_| BusinessError::invalid("VALIDATION_FAILED", "Use a valid header."))
        })
        .transpose()
}

fn valid_origin(origin: &str, host: &str, policy: FinanceTaxRegisterCommandOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceTaxRegisterCommandOriginPolicy::NonProduction
        && origin == format!("https://{host}:3443")
        && host.ends_with(".erpx.localhost")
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
    let status = if error.code == "BODY_TOO_LARGE" {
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

fn bounded<T: Serialize>(
    body: &FinanceTaxRegisterCommandResponse<T>,
    status: StatusCode,
) -> Response {
    let mut response = (status, Json(body)).into_response();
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

impl FinanceTaxRegisterCommandHttpState {
    pub fn new(targets: Vec<FinanceTaxRegisterCommandHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceTaxRegisterCommandOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceTaxRegisterCommandHttpTarget>,
        policy: FinanceTaxRegisterCommandOriginPolicy,
    ) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || target.holding_slug.chars().count() > 128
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
                    "FINANCE_TAX_REGISTER_COMMAND_HTTP_CONFIGURATION_INVALID",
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
        if unique_header(headers, "origin")?.is_some_and(|value| value != target.origin) {
            return Err(origin_forbidden());
        }
        Ok(ParsedTarget { target, host })
    }

    fn command_key(&self, headers: &HeaderMap) -> Result<CommandKey, BusinessError> {
        let key = unique_header(headers, "idempotency-key")?
            .filter(|value| !value.is_empty())
            .ok_or_else(key_required)?;
        CommandKey::new(key).map_err(|_| key_invalid())
    }

    async fn read_input(&self, request: Request) -> Result<serde_json::Value, BusinessError> {
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| {
                BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller VAT register request.")
            })?;
        serde_json::from_slice::<serde_json::Value>(&body).map_err(|_| invalid_json())
    }

    pub async fn prepare_entry(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let input: VatEntryInput =
                serde_json::from_value(value).map_err(|_| invalid("Invalid VAT tax entry."))?;
            validate_vat_entry(&input).map_err(|_| invalid("Invalid VAT tax entry."))?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .prepare_entry(FinanceTaxRegisterEntryRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(
                &FinanceTaxRegisterCommandResponse { data },
                StatusCode::CREATED,
            ),
            Err(error) => error_response(error),
        }
    }

    pub async fn review_entry(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        entry_id: &str,
        action: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            if !matches!(action, "approve" | "reject") {
                return Err(action_not_found());
            }
            let input: VatReviewInput =
                serde_json::from_value(value).map_err(|_| invalid("Invalid VAT review."))?;
            validate_vat_review(&input).map_err(|_| invalid("Invalid VAT review."))?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .review_entry(FinanceTaxRegisterEntryReviewRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    entry_id,
                    action,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(&FinanceTaxRegisterCommandResponse { data }, StatusCode::OK),
            Err(error) => error_response(error),
        }
    }

    pub async fn prepare_correction(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        entry_id: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let input: VatCorrectionInput =
                serde_json::from_value(value).map_err(|_| invalid("Invalid VAT correction."))?;
            validate_vat_correction(&input).map_err(|_| invalid("Invalid VAT correction."))?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .prepare_correction(FinanceTaxRegisterCorrectionRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    entry_id,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(
                &FinanceTaxRegisterCommandResponse { data },
                StatusCode::CREATED,
            ),
            Err(error) => error_response(error),
        }
    }

    pub async fn review_correction(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        correction_id: &str,
        action: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            if !matches!(action, "approve" | "reject") {
                return Err(action_not_found());
            }
            let input: VatReviewInput =
                serde_json::from_value(value).map_err(|_| invalid("Invalid VAT review."))?;
            validate_vat_review(&input).map_err(|_| invalid("Invalid VAT review."))?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .review_correction(FinanceTaxRegisterCorrectionReviewRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    correction_id,
                    action,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(&FinanceTaxRegisterCommandResponse { data }, StatusCode::OK),
            Err(error) => error_response(error),
        }
    }

    pub async fn prepare_package(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            let input: VatPackageInput =
                serde_json::from_value(value).map_err(|_| invalid("Invalid VAT package."))?;
            validate_vat_package(&input).map_err(|_| invalid("Invalid VAT package."))?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .prepare_package(FinanceTaxRegisterPackageRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(
                &FinanceTaxRegisterCommandResponse { data },
                StatusCode::CREATED,
            ),
            Err(error) => error_response(error),
        }
    }

    pub async fn package_action(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        package_id: &str,
        action: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request).await?;
            if !matches!(action, "approve" | "export" | "file" | "supersede") {
                return Err(action_not_found());
            }
            let backend = &target.target.backend;
            if action == "file" {
                let input: VatFilingInput =
                    serde_json::from_value(value).map_err(|_| invalid("Invalid VAT filing."))?;
                validate_vat_filing(&input).map_err(|_| invalid("Invalid VAT filing."))?;
                let key = self.command_key(headers)?;
                let filed = backend
                    .file_package(FinanceTaxRegisterFilingRequest {
                        host: target.host,
                        holding_slug: &target.target.holding_slug,
                        headers,
                        key: &key,
                        package_id,
                        input,
                    })
                    .await?;
                return serde_json::to_value(filed).map_err(|_| invalid("Invalid VAT filing."));
            }
            let input: VatReviewInput =
                serde_json::from_value(value).map_err(|_| invalid("Invalid VAT review."))?;
            validate_vat_review(&input).map_err(|_| invalid("Invalid VAT review."))?;
            let key = self.command_key(headers)?;
            let request = FinanceTaxRegisterPackageReviewRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                headers,
                key: &key,
                package_id,
                action,
                input,
            };
            let value = match action {
                "approve" => serde_json::to_value(backend.approve_package(request).await?)
                    .map_err(|_| invalid("Invalid VAT review."))?,
                "export" => serde_json::to_value(backend.export_package(request).await?)
                    .map_err(|_| invalid("Invalid VAT review."))?,
                _ => serde_json::to_value(backend.supersede_package(request).await?)
                    .map_err(|_| invalid("Invalid VAT review."))?,
            };
            Ok(value)
        }
        .await;
        match outcome {
            Ok(data) => {
                let mut response =
                    (StatusCode::OK, Json(serde_json::json!({"data": data}))).into_response();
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
            Err(error) => error_response(error),
        }
    }
}

async fn entry_handler(
    State(state): State<Arc<FinanceTaxRegisterCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.prepare_entry(&headers, &slug, request).await
}

async fn entry_review_handler(
    State(state): State<Arc<FinanceTaxRegisterCommandHttpState>>,
    Path((slug, entry_id, action)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .review_entry(&headers, &slug, &entry_id, &action, request)
        .await
}

async fn correction_handler(
    State(state): State<Arc<FinanceTaxRegisterCommandHttpState>>,
    Path((slug, entry_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .prepare_correction(&headers, &slug, &entry_id, request)
        .await
}

async fn correction_review_handler(
    State(state): State<Arc<FinanceTaxRegisterCommandHttpState>>,
    Path((slug, correction_id, action)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .review_correction(&headers, &slug, &correction_id, &action, request)
        .await
}

async fn package_handler(
    State(state): State<Arc<FinanceTaxRegisterCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.prepare_package(&headers, &slug, request).await
}

async fn package_action_handler(
    State(state): State<Arc<FinanceTaxRegisterCommandHttpState>>,
    Path((slug, package_id, action)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .package_action(&headers, &slug, &package_id, &action, request)
        .await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_tax_register_command_http_router(
    targets: Vec<FinanceTaxRegisterCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_tax_register_command_http_router_with_origin_policy(
        targets,
        FinanceTaxRegisterCommandOriginPolicy::Production,
    )
}

pub fn finance_tax_register_command_http_router_with_origin_policy(
    targets: Vec<FinanceTaxRegisterCommandHttpTarget>,
    policy: FinanceTaxRegisterCommandOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceTaxRegisterCommandHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/tax-entries",
            post(entry_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/tax-entries/{entry_id}/{action}",
            post(entry_review_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/tax-entries/{entry_id}/corrections",
            post(correction_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/vat-corrections/{correction_id}/{action}",
            post(correction_review_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/vat-packages",
            post(package_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/vat-packages/{package_id}/{action}",
            post(package_action_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    const HOST: &str = "acme.example.com";
    const ORIGIN: &str = "https://acme.example.com";
    const KEY: &str = "tax-register-command-1";
    const VALID_ENTRY: &[u8] = br#"{"sourceType":"invoice","sourceId":"inv-1","expectedSourceVersion":2,"taxPointDate":"2026-09-15","claimMonth":"2026-09","documentReference":"INV-1","treatment":"standard","deductibleBps":10000,"legalBasis":"Section 82 output tax evidence.","taxPointEvidence":"Delivery completed on the tax point date.","documentEvidence":"Posted journal evidence reviewed."}"#;
    const VALID_REVIEW: &[u8] =
        br#"{"expectedVersion":1,"reason":"Verified the posted VAT source evidence."}"#;

    #[derive(Default)]
    struct Fake {
        seen: Mutex<Vec<String>>,
    }

    impl FinanceTaxRegisterCommandHttpBackend for Fake {
        fn prepare_entry<'a>(
            &'a self,
            request: FinanceTaxRegisterEntryRequest<'a>,
        ) -> FinanceTaxRegisterCommandHttpFuture<'a, VatEntryResult> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("entry|{}", request.input.source_id));
                Ok(VatEntryResult {
                    id: format!("tax-entry-{}", request.key.as_str()),
                    status: "prepared".to_owned(),
                    version: 1,
                    tax_minor: 7000,
                    deductible_minor: 7000,
                })
            })
        }

        fn review_entry<'a>(
            &'a self,
            request: FinanceTaxRegisterEntryReviewRequest<'a>,
        ) -> FinanceTaxRegisterCommandHttpFuture<'a, VatReviewResult> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("review|{}|{}", request.entry_id, request.action));
                Ok(VatReviewResult {
                    id: request.entry_id.to_owned(),
                    status: "approved".to_owned(),
                    version: request.input.expected_version + 1,
                })
            })
        }

        fn prepare_correction<'a>(
            &'a self,
            request: FinanceTaxRegisterCorrectionRequest<'a>,
        ) -> FinanceTaxRegisterCommandHttpFuture<'a, VatCorrectionResult> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("correction|{}", request.entry_id));
                Ok(VatCorrectionResult {
                    id: "vat-correction-1".to_owned(),
                    status: "prepared".to_owned(),
                    version: 1,
                    entry_count: 1,
                })
            })
        }

        fn review_correction<'a>(
            &'a self,
            request: FinanceTaxRegisterCorrectionReviewRequest<'a>,
        ) -> FinanceTaxRegisterCommandHttpFuture<'a, VatCorrectionResult> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("correction-review|{}", request.correction_id));
                Ok(VatCorrectionResult {
                    id: request.correction_id.to_owned(),
                    status: "approved".to_owned(),
                    version: request.input.expected_version + 1,
                    entry_count: 1,
                })
            })
        }

        fn prepare_package<'a>(
            &'a self,
            request: FinanceTaxRegisterPackageRequest<'a>,
        ) -> FinanceTaxRegisterCommandHttpFuture<'a, VatPackageResult> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("package|{}", request.input.filing_month));
                Ok(VatPackageResult {
                    id: format!("vat-package-{}", request.key.as_str()),
                    status: "prepared".to_owned(),
                    version: 1,
                    result: serde_json::from_value(serde_json::json!({
                        "outputVatMinor":7000,"inputVatMinor":0,"deductibleInputMinor":0,
                        "disallowedInputMinor":0,"netMinor":7000,"payableMinor":7000,"creditMinor":0
                    }))
                    .unwrap(),
                })
            })
        }

        fn approve_package<'a>(
            &'a self,
            request: FinanceTaxRegisterPackageReviewRequest<'a>,
        ) -> FinanceTaxRegisterCommandHttpFuture<'a, VatReviewResult> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("approve|{}", request.package_id));
                Ok(VatReviewResult {
                    id: request.package_id.to_owned(),
                    status: "approved_for_export".to_owned(),
                    version: request.input.expected_version + 1,
                })
            })
        }

        fn export_package<'a>(
            &'a self,
            request: FinanceTaxRegisterPackageReviewRequest<'a>,
        ) -> FinanceTaxRegisterCommandHttpFuture<'a, VatExportResult> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("export|{}", request.package_id));
                Ok(VatExportResult {
                    id: request.package_id.to_owned(),
                    status: "exported".to_owned(),
                    version: request.input.expected_version + 1,
                    filename: "ERPX-PP30-workpaper-2026-09.csv".to_owned(),
                    content: "x".to_owned(),
                    export_hash: "hash".to_owned(),
                })
            })
        }

        fn file_package<'a>(
            &'a self,
            request: FinanceTaxRegisterFilingRequest<'a>,
        ) -> FinanceTaxRegisterCommandHttpFuture<'a, VatReviewResult> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("file|{}", request.package_id));
                Ok(VatReviewResult {
                    id: request.package_id.to_owned(),
                    status: "filed".to_owned(),
                    version: request.input.expected_version + 1,
                })
            })
        }

        fn supersede_package<'a>(
            &'a self,
            request: FinanceTaxRegisterPackageReviewRequest<'a>,
        ) -> FinanceTaxRegisterCommandHttpFuture<'a, VatReviewResult> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("supersede|{}", request.package_id));
                Ok(VatReviewResult {
                    id: request.package_id.to_owned(),
                    status: "superseded".to_owned(),
                    version: request.input.expected_version + 1,
                })
            })
        }
    }

    async fn serve_router(fake: Arc<Fake>) -> std::net::SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router =
            finance_tax_register_command_http_router(vec![FinanceTaxRegisterCommandHttpTarget {
                host: HOST.into(),
                holding_slug: "acme".into(),
                origin: ORIGIN.into(),
                backend: fake,
            }])
            .unwrap();
        tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        addr
    }

    async fn http_raw(addr: std::net::SocketAddr, raw: &[u8]) -> (u16, Vec<u8>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw).await.unwrap();
        let mut bytes = Vec::new();
        let mut buf = [0u8; 8192];
        loop {
            match stream.read(&mut buf).await {
                Ok(0) => break,
                Ok(count) => bytes.extend_from_slice(&buf[..count]),
                Err(_) => break,
            }
        }
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = bytes
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .map_or_else(Vec::new, |at| bytes[at + 4..].to_vec());
        (status, body)
    }

    fn request(route: &str, key: Option<&str>, body: &[u8]) -> Vec<u8> {
        let key = key.map_or_else(String::new, |value| format!("Idempotency-Key: {value}\r\n"));
        let mut raw = format!(
            "POST {route} HTTP/1.1\r\nHost: {HOST}\r\nOrigin: {ORIGIN}\r\n{key}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        raw.extend_from_slice(body);
        raw
    }

    #[tokio::test]
    async fn tax_register_router_success_and_unknown_action() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;

        let (status, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/tax-entries",
                Some(KEY),
                VALID_ENTRY,
            ),
        )
        .await;
        assert_eq!(status, 201);
        assert_eq!(
            body,
            br#"{"data":{"id":"tax-entry-tax-register-command-1","status":"prepared","version":1,"taxMinor":7000,"deductibleMinor":7000}}"#
        );

        let (status, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/tax-entries/entry-1/approve",
                Some(KEY),
                VALID_REVIEW,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            br#"{"data":{"id":"entry-1","status":"approved","version":2}}"#
        );

        let (status, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/vat-packages/pkg-1/publish",
                Some(KEY),
                VALID_REVIEW,
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(
            body,
            br#"{"error":{"code":"NOT_FOUND","message":"Finance resource not found."}}"#
        );

        let (status, body) = http_raw(
            addr,
            &request(
                "/api/v1/holdings/acme/finance/tax-entries",
                None,
                VALID_ENTRY,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            br#"{"error":{"code":"IDEMPOTENCY_KEY_REQUIRED","message":"Idempotency-Key is required."}}"#
        );

        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            ["entry|inv-1", "review|entry-1|approve"]
        );
    }

    #[test]
    fn duplicate_target_configuration_fails_closed() {
        let target = || FinanceTaxRegisterCommandHttpTarget {
            host: HOST.into(),
            holding_slug: "acme".into(),
            origin: ORIGIN.into(),
            backend: Arc::new(Fake::default()),
        };
        assert!(finance_tax_register_command_http_router(vec![target(), target()]).is_err());
    }
}
