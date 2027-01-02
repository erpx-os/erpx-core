//! Owner-local HTTP ingress for the native Finance bank-match
//! commands.
//!
//! Canonical public successors of the TS catch-all arms
//! `POST finance/bank-csv-mappings` (201),
//! `POST finance/bank-csv-imports` (201),
//! `POST finance/bank-match-groups` (201) and
//! `POST finance/bank-match-groups/{id}/confirm|reverse|reject`
//! (200). Transport facts only, in retained handler order:
//! registered Host/Holding target, exact origin, bounded JSON body,
//! schema-valid input, then the `Idempotency-Key` gate
//! (`needCommand`). The Account session,
//! `finance.write`/`finance.approve` permissions, the
//! `finance.banking` purchase decision, Company scope and the
//! serializable owner unit (including
//! `lock_finance_bank_match_command_sources` and the command
//! service in `finance_bank_match_command`) remain composition
//! responsibilities supplied through the backend trait; the router
//! never mints a session, actor, Company scope or permission. The
//! CSV-import route carries a larger body bound than the sibling
//! commands because the retained schema admits a CSV of up to
//! 5,000,000 characters.
use super::accounting_profiles_list_http::FinanceAccountingProfilesOriginPolicy;
use super::finance_bank_match_command::{
    BankCsvImportInput, BankCsvMappingInput, BankMatchDecisionInput, BankMatchGroupInput,
    CreatedBankCsvMappingResult, DecidedBankMatchResult, ImportedBankCsvResult,
    ProposedBankMatchResult, validate_decision_input, validate_group_input, validate_import_input,
    validate_mapping_input,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    header, post, serde_json, to_bytes,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::Serialize;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;
const IMPORT_BODY_LIMIT: usize = 8 * 1024 * 1024;

pub type FinanceBankMatchCommandHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Serialize)]
pub struct FinanceBankMatchCommandResponse<T> {
    pub data: T,
}

pub struct FinanceBankCsvMappingCreateRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub input: BankCsvMappingInput,
}

pub struct FinanceBankCsvImportCreateRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub input: BankCsvImportInput,
}

pub struct FinanceBankMatchGroupProposeRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub input: BankMatchGroupInput,
}

pub struct FinanceBankMatchGroupDecideRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub group_id: &'a str,
    /// Validated literal: `confirm`, `reverse` or `reject`.
    pub action: &'static str,
    pub input: BankMatchDecisionInput,
}

/// Composition-owned session, authority and owner-unit adapter.
/// The backend resolves the full selected WorkContext (including
/// the write/approve grants, the banking purchase decision and the
/// Company scope), locks the bank-match sources, and runs the
/// matching command service on that unit.
pub trait FinanceBankMatchCommandHttpBackend: Send + Sync {
    fn create_mapping<'a>(
        &'a self,
        request: FinanceBankCsvMappingCreateRequest<'a>,
    ) -> FinanceBankMatchCommandHttpFuture<'a, CreatedBankCsvMappingResult>;
    fn import_csv<'a>(
        &'a self,
        request: FinanceBankCsvImportCreateRequest<'a>,
    ) -> FinanceBankMatchCommandHttpFuture<'a, ImportedBankCsvResult>;
    fn propose<'a>(
        &'a self,
        request: FinanceBankMatchGroupProposeRequest<'a>,
    ) -> FinanceBankMatchCommandHttpFuture<'a, ProposedBankMatchResult>;
    fn decide<'a>(
        &'a self,
        request: FinanceBankMatchGroupDecideRequest<'a>,
    ) -> FinanceBankMatchCommandHttpFuture<'a, DecidedBankMatchResult>;
}

pub struct FinanceBankMatchCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for
    /// example `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn FinanceBankMatchCommandHttpBackend>,
}

pub struct FinanceBankMatchCommandHttpState {
    targets: BTreeMap<(String, String), FinanceBankMatchCommandHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceBankMatchCommandHttpTarget,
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

fn invalid_mapping() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Review the bank CSV mapping details.")
}

fn invalid_import() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Review the bank CSV import details.")
}

fn invalid_group() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Review the bank match group details.")
}

fn invalid_decide() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Review the bank match group decision.")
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

fn valid_origin(origin: &str, host: &str, policy: FinanceAccountingProfilesOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceAccountingProfilesOriginPolicy::NonProduction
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
    // Retained TS answers 413 BODY_TOO_LARGE; no FailureKind maps to
    // 413, so this exact code pins the status (sibling parity).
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
    body: &FinanceBankMatchCommandResponse<T>,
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

impl FinanceBankMatchCommandHttpState {
    pub fn new(targets: Vec<FinanceBankMatchCommandHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceAccountingProfilesOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceBankMatchCommandHttpTarget>,
        policy: FinanceAccountingProfilesOriginPolicy,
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
                    "FINANCE_BANK_MATCH_COMMAND_HTTP_CONFIGURATION_INVALID",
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
        // Present-but-malformed keys keep the retained commit error.
        CommandKey::new(key).map_err(|_| key_invalid())
    }

    async fn read_input(
        &self,
        request: Request,
        limit: usize,
    ) -> Result<serde_json::Value, BusinessError> {
        let body = to_bytes(request.into_body(), limit).await.map_err(|_| {
            BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller bank-match request.")
        })?;
        serde_json::from_slice::<serde_json::Value>(&body).map_err(|_| invalid_json())
    }

    /// Exact mapping-create handler used by both the Router and tests.
    pub async fn create_mapping(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request, BODY_LIMIT).await?;
            let input: BankCsvMappingInput =
                serde_json::from_value(value).map_err(|_| invalid_mapping())?;
            validate_mapping_input(&input).map_err(|_| invalid_mapping())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .create_mapping(FinanceBankCsvMappingCreateRequest {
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
                &FinanceBankMatchCommandResponse { data },
                StatusCode::CREATED,
            ),
            Err(error) => error_response(error),
        }
    }

    /// Exact mapped-import handler used by both the Router and tests.
    pub async fn import_csv(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request, IMPORT_BODY_LIMIT).await?;
            let input: BankCsvImportInput =
                serde_json::from_value(value).map_err(|_| invalid_import())?;
            validate_import_input(&input).map_err(|_| invalid_import())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .import_csv(FinanceBankCsvImportCreateRequest {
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
                &FinanceBankMatchCommandResponse { data },
                StatusCode::CREATED,
            ),
            Err(error) => error_response(error),
        }
    }

    /// Exact propose handler used by both the Router and tests.
    pub async fn propose(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request, BODY_LIMIT).await?;
            let input: BankMatchGroupInput =
                serde_json::from_value(value).map_err(|_| invalid_group())?;
            validate_group_input(&input).map_err(|_| invalid_group())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .propose(FinanceBankMatchGroupProposeRequest {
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
                &FinanceBankMatchCommandResponse { data },
                StatusCode::CREATED,
            ),
            Err(error) => error_response(error),
        }
    }

    /// Exact decide handler used by both the Router and tests.
    pub async fn decide(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        group_id: &str,
        action: &str,
        request: Request,
    ) -> Response {
        let outcome = async {
            let target = self.target(headers, holding_slug)?;
            let value = self.read_input(request, BODY_LIMIT).await?;
            let action = match action {
                "confirm" => "confirm",
                "reverse" => "reverse",
                "reject" => "reject",
                _ => return Err(action_not_found()),
            };
            let input: BankMatchDecisionInput =
                serde_json::from_value(value).map_err(|_| invalid_decide())?;
            validate_decision_input(&input).map_err(|_| invalid_decide())?;
            let key = self.command_key(headers)?;
            target
                .target
                .backend
                .decide(FinanceBankMatchGroupDecideRequest {
                    host: target.host,
                    holding_slug: &target.target.holding_slug,
                    headers,
                    key: &key,
                    group_id,
                    action,
                    input,
                })
                .await
        }
        .await;
        match outcome {
            Ok(data) => bounded(&FinanceBankMatchCommandResponse { data }, StatusCode::OK),
            Err(error) => error_response(error),
        }
    }
}

async fn create_mapping_handler(
    State(state): State<Arc<FinanceBankMatchCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.create_mapping(&headers, &slug, request).await
}

async fn import_csv_handler(
    State(state): State<Arc<FinanceBankMatchCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.import_csv(&headers, &slug, request).await
}

async fn propose_handler(
    State(state): State<Arc<FinanceBankMatchCommandHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state.propose(&headers, &slug, request).await
}

async fn decide_handler(
    State(state): State<Arc<FinanceBankMatchCommandHttpState>>,
    Path((slug, group_id, action)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    state
        .decide(&headers, &slug, &group_id, &action, request)
        .await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_bank_match_command_http_router(
    targets: Vec<FinanceBankMatchCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_bank_match_command_http_router_with_origin_policy(
        targets,
        FinanceAccountingProfilesOriginPolicy::Production,
    )
}

pub fn finance_bank_match_command_http_router_with_origin_policy(
    targets: Vec<FinanceBankMatchCommandHttpTarget>,
    policy: FinanceAccountingProfilesOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceBankMatchCommandHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/bank-csv-mappings",
            post(create_mapping_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/bank-csv-imports",
            post(import_csv_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/bank-match-groups",
            post(propose_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/bank-match-groups/{group_id}/{action}",
            post(decide_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    const HOST: &str = "acme.example.com";
    const ORIGIN: &str = "https://acme.example.com";
    const KEY: &str = "bank-match-command-1";
    const MAPPING_ROUTE: &str = "/api/v1/holdings/acme/finance/bank-csv-mappings";
    const IMPORT_ROUTE: &str = "/api/v1/holdings/acme/finance/bank-csv-imports";
    const PROPOSE_ROUTE: &str = "/api/v1/holdings/acme/finance/bank-match-groups";
    const DECIDE_ROUTE: &str = "/api/v1/holdings/acme/finance/bank-match-groups/g1/confirm";
    const VALID_MAPPING: &[u8] = br#"{"name":"Kasikorn","columns":{"externalId":"Ref","transactionDate":"Date","amount":"Amount"}}"#;
    const VALID_IMPORT: &[u8] = br#"{"mappingId":"mapping-1","bankAccountId":"acct-1","statementNumber":"ST-001","statementDate":"2026-01-31","opening":"100.00","closing":"160.00","csv":"Ref,Date,Amount\nM1,2026-01-15,60.00\n"}"#;
    const VALID_GROUP: &[u8] =
        br#"{"bankTransactionIds":["b1"],"journalLineIds":["l1"],"reason":"Matched the January statement."}"#;
    const VALID_DECIDE: &[u8] = br#"{"expectedVersion":1,"reason":"Reviewed the match."}"#;

    #[derive(Default)]
    struct Fake {
        seen: Mutex<Vec<String>>,
        error: Mutex<Option<(FailureKind, &'static str, &'static str)>>,
    }

    fn fake_error(fake: &Fake) -> Option<BusinessError> {
        fake.error
            .lock()
            .unwrap()
            .map(|(kind, code, message)| BusinessError::new(kind, code, message))
    }

    impl FinanceBankMatchCommandHttpBackend for Fake {
        fn create_mapping<'a>(
            &'a self,
            request: FinanceBankCsvMappingCreateRequest<'a>,
        ) -> FinanceBankMatchCommandHttpFuture<'a, CreatedBankCsvMappingResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "mapping|{}|{}|{}|{}",
                    request.host,
                    request.holding_slug,
                    request.key.as_str(),
                    request.input.name,
                ));
                if let Some(error) = fake_error(self) {
                    return Err(error);
                }
                Ok(CreatedBankCsvMappingResult {
                    id: "map-new".to_owned(),
                })
            })
        }

        fn import_csv<'a>(
            &'a self,
            request: FinanceBankCsvImportCreateRequest<'a>,
        ) -> FinanceBankMatchCommandHttpFuture<'a, ImportedBankCsvResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "import|{}|{}|{}|{}",
                    request.host,
                    request.key.as_str(),
                    request.input.mapping_id,
                    request.input.statement_number,
                ));
                if let Some(error) = fake_error(self) {
                    return Err(error);
                }
                Ok(ImportedBankCsvResult {
                    id: "stmt-new".to_owned(),
                    status: "imported".to_owned(),
                    version: 1,
                    rows: 1,
                    imported: 1,
                    opening_minor: 10_000,
                    closing_minor: 16_000,
                    file_hash: "abc".to_owned(),
                })
            })
        }

        fn propose<'a>(
            &'a self,
            request: FinanceBankMatchGroupProposeRequest<'a>,
        ) -> FinanceBankMatchCommandHttpFuture<'a, ProposedBankMatchResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "propose|{}|{}|{}",
                    request.key.as_str(),
                    request.input.bank_transaction_ids.join(","),
                    request.input.reason,
                ));
                if let Some(error) = fake_error(self) {
                    return Err(error);
                }
                Ok(ProposedBankMatchResult {
                    id: "g-new".to_owned(),
                    status: "proposed".to_owned(),
                    version: 1,
                })
            })
        }

        fn decide<'a>(
            &'a self,
            request: FinanceBankMatchGroupDecideRequest<'a>,
        ) -> FinanceBankMatchCommandHttpFuture<'a, DecidedBankMatchResult> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "decide|{}|{}|{}|{}",
                    request.key.as_str(),
                    request.group_id,
                    request.action,
                    request.input.expected_version,
                ));
                if let Some(error) = fake_error(self) {
                    return Err(error);
                }
                Ok(DecidedBankMatchResult {
                    id: request.group_id.to_owned(),
                    status: match request.action {
                        "confirm" => "matched",
                        "reverse" => "reversed",
                        _ => "rejected",
                    }
                    .to_owned(),
                    version: request.input.expected_version + 1,
                })
            })
        }
    }

    fn exact_error(code: &str, message: &str) -> String {
        format!(r#"{{"error":{{"code":"{code}","message":"{message}"}}}}"#)
    }

    async fn serve_router(fake: Arc<Fake>) -> std::net::SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router =
            finance_bank_match_command_http_router(vec![FinanceBankMatchCommandHttpTarget {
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

    async fn http_raw(addr: std::net::SocketAddr, raw: &[u8]) -> (u16, String, Vec<u8>) {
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
        let head = text.split("\r\n\r\n").next().unwrap_or("").to_lowercase();
        let body = bytes
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .map_or_else(Vec::new, |at| bytes[at + 4..].to_vec());
        (status, head, body)
    }

    fn assert_secured(head: &str) {
        assert!(head.contains("cache-control: private, no-store"), "{head}");
        assert!(head.contains("referrer-policy: no-referrer"), "{head}");
        assert!(head.contains("x-content-type-options: nosniff"), "{head}");
    }

    fn request(
        route: &str,
        host: Option<&str>,
        origin: Option<&str>,
        key: Option<&str>,
        body: &[u8],
    ) -> Vec<u8> {
        let host = host.map_or_else(String::new, |value| format!("Host: {value}\r\n"));
        let origin = origin.map_or_else(String::new, |value| format!("Origin: {value}\r\n"));
        let key = key.map_or_else(String::new, |value| format!("Idempotency-Key: {value}\r\n"));
        let mut raw = format!(
            "POST {route} HTTP/1.1\r\n{host}{origin}{key}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        raw.extend_from_slice(body);
        raw
    }

    #[tokio::test]
    async fn command_router_success_pins_status_bytes_and_headers() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;

        let (status, head, body) = http_raw(
            addr,
            &request(
                MAPPING_ROUTE,
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_MAPPING,
            ),
        )
        .await;
        assert_eq!(status, 201);
        assert!(head.contains("content-type: application/json"), "{head}");
        assert_secured(&head);
        assert_eq!(body, br#"{"data":{"id":"map-new"}}"#);

        let (status, head, body) = http_raw(
            addr,
            &request(
                IMPORT_ROUTE,
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_IMPORT,
            ),
        )
        .await;
        assert_eq!(status, 201);
        assert_secured(&head);
        assert_eq!(
            body,
            br#"{"data":{"id":"stmt-new","status":"imported","version":1,"rows":1,"imported":1,"openingMinor":10000,"closingMinor":16000,"fileHash":"abc"}}"#
        );

        let (status, _, body) = http_raw(
            addr,
            &request(
                PROPOSE_ROUTE,
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_GROUP,
            ),
        )
        .await;
        assert_eq!(status, 201);
        assert_eq!(
            body,
            br#"{"data":{"id":"g-new","status":"proposed","version":1}}"#
        );

        let (status, _, body) = http_raw(
            addr,
            &request(
                DECIDE_ROUTE,
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_DECIDE,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            br#"{"data":{"id":"g1","status":"matched","version":2}}"#
        );

        let seen = fake.seen.lock().unwrap().clone();
        assert_eq!(seen.len(), 4);
        assert!(seen[0].starts_with("mapping|acme.example.com|acme|bank-match-command-1|Kasikorn"));
        assert!(
            seen[1].starts_with("import|acme.example.com|bank-match-command-1|mapping-1|ST-001")
        );
        assert!(seen[2].starts_with("propose|bank-match-command-1|b1|"));
        assert_eq!(seen[3], "decide|bank-match-command-1|g1|confirm|1");
    }

    #[tokio::test]
    async fn command_router_transport_errors_pin_bytes_codes_and_order() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;
        let cases: Vec<(Vec<u8>, u16, String)> = vec![
            (
                request(MAPPING_ROUTE, None, Some(ORIGIN), Some(KEY), VALID_MAPPING),
                404,
                exact_error("NOT_FOUND", "Not found."),
            ),
            (
                request(
                    MAPPING_ROUTE,
                    Some(HOST),
                    Some("https://evil.example.com"),
                    Some(KEY),
                    VALID_MAPPING,
                ),
                403,
                exact_error("ORIGIN_FORBIDDEN", "Use the application origin."),
            ),
            (
                request(MAPPING_ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), b"{nope"),
                422,
                exact_error("INVALID_JSON", "Request body must be valid JSON."),
            ),
            (
                request(MAPPING_ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), br#"{"name":""}"#),
                422,
                exact_error("VALIDATION_FAILED", "Review the bank CSV mapping details."),
            ),
            (
                request(IMPORT_ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), br#"{"mappingId":""}"#),
                422,
                exact_error("VALIDATION_FAILED", "Review the bank CSV import details."),
            ),
            (
                request(PROPOSE_ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), br#"{"bankTransactionIds":[],"journalLineIds":["l1"],"reason":"Matched it well."}"#),
                422,
                exact_error("VALIDATION_FAILED", "Review the bank match group details."),
            ),
            (
                request(
                    "/api/v1/holdings/acme/finance/bank-match-groups/g1/bogus",
                    Some(HOST),
                    Some(ORIGIN),
                    Some(KEY),
                    VALID_DECIDE,
                ),
                404,
                exact_error("NOT_FOUND", "Finance resource not found."),
            ),
            (
                request(DECIDE_ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), br#"{"expectedVersion":0,"reason":"Reviewed it."}"#),
                422,
                exact_error(
                    "VALIDATION_FAILED",
                    "Review the bank match group decision.",
                ),
            ),
            (
                request(MAPPING_ROUTE, Some(HOST), Some(ORIGIN), None, VALID_MAPPING),
                422,
                exact_error("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required."),
            ),
        ];
        for (raw, expected_status, expected_body) in cases {
            let (status, _, body) = http_raw(addr, &raw).await;
            assert_eq!(status, expected_status);
            assert_eq!(body, expected_body.as_bytes());
        }

        // Backend business errors pass through with their kind status.
        *fake.error.lock().unwrap() = Some((
            FailureKind::Conflict,
            "BANK_ROW_UNAVAILABLE",
            "Select unmatched nonzero bank movements.",
        ));
        let (status, _, body) = http_raw(
            addr,
            &request(
                PROPOSE_ROUTE,
                Some(HOST),
                Some(ORIGIN),
                Some(KEY),
                VALID_GROUP,
            ),
        )
        .await;
        assert_eq!(status, 409);
        assert_eq!(
            body,
            exact_error(
                "BANK_ROW_UNAVAILABLE",
                "Select unmatched nonzero bank movements."
            )
            .as_bytes()
        );
    }

    #[tokio::test]
    async fn oversized_bodies_pin_413_at_each_route_limit() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake).await;
        // Small routes: 64 KiB bound.
        let big = vec![b'x'; BODY_LIMIT + 1];
        let (status, _, body) = http_raw(
            addr,
            &request(MAPPING_ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), &big),
        )
        .await;
        assert_eq!(status, 413);
        assert_eq!(
            body,
            exact_error("BODY_TOO_LARGE", "Use a smaller bank-match request.").as_bytes()
        );
        // Import route: larger bound (retained 5M-char CSV schema),
        // still 413 past it, and the backend is never reached.
        let big = vec![b'x'; IMPORT_BODY_LIMIT + 1];
        let (status, _, body) = http_raw(
            addr,
            &request(IMPORT_ROUTE, Some(HOST), Some(ORIGIN), Some(KEY), &big),
        )
        .await;
        assert_eq!(status, 413);
        assert_eq!(
            body,
            exact_error("BODY_TOO_LARGE", "Use a smaller bank-match request.").as_bytes()
        );
    }

    fn target(host: &str, origin: &str) -> FinanceBankMatchCommandHttpTarget {
        FinanceBankMatchCommandHttpTarget {
            host: host.to_owned(),
            holding_slug: "acme".to_owned(),
            origin: origin.to_owned(),
            backend: Arc::new(Fake::default()),
        }
    }

    #[test]
    fn state_rejects_duplicate_and_misorigined_targets() {
        assert!(
            finance_bank_match_command_http_router(vec![
                target(HOST, ORIGIN),
                target(HOST, ORIGIN),
            ])
            .is_err()
        );
        assert!(
            finance_bank_match_command_http_router(vec![target(HOST, "https://other.example.com")])
                .is_err()
        );
        assert!(finance_bank_match_command_http_router(vec![target(HOST, ORIGIN)]).is_ok());
    }
}
