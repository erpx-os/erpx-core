//! Native Customer Authority customer-access HTTP ingress.
//!
//! Transport facts only: a registered Host/Holding target, one bounded access
//! path, one strict JSON command and business-error mapping. Normal Account
//! session resolution, selected Company/branch/department scope, purchase
//! admission and the serializable owner unit remain composition
//! responsibilities behind [`CustomerAccessHttpBackend`].
use crate::domain::access::{request_invalid, source_not_found};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::get, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind, RecordId};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 16 * 1024;
const BROWSER_BODY_LIMIT: usize = 32 * 1024;
const QUERY_LIMIT: usize = 1;

pub type CustomerAccessHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub enum CustomerAccessHttpCommand {
    Workspace,
    BrowserSources,
    BrowserPost {
        body: Value,
        idempotency_key: String,
    },
    Detail {
        binding_id: String,
    },
    /// The signed browser detail aggregates the existing scoped reads in one
    /// owner unit. Its ingress is separate from the private workspace reader.
    PublicDetail {
        binding_id: String,
    },
    Request {
        body: Value,
        idempotency_key: String,
    },
    Change {
        binding_id: String,
        body: Value,
        idempotency_key: String,
    },
    /// Customer Portal invitation issue/resend for one approved binding.
    Invitation {
        binding_id: String,
        body: Value,
        idempotency_key: String,
    },
    /// Immutable Portal invitation history for one binding.
    InvitationHistory {
        binding_id: String,
    },
}

pub struct CustomerAccessHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: CustomerAccessHttpCommand,
}

#[derive(Clone, Debug)]
pub struct CustomerAccessHttpResponse {
    /// Owner data. The backend adds the validated current context.
    pub data: Value,
    pub context: Value,
}

impl CustomerAccessHttpResponse {
    pub fn value(self) -> Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

pub struct CustomerAccessReadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: &'a str,
    pub values: &'a [Value],
}

/// Composition-owned Account session, scope and owner-unit adapter. The router
/// never mints a session, actor, Company, permission or purchase.
pub trait CustomerAccessHttpBackend: Send + Sync {
    fn execute<'a>(
        &'a self,
        request: CustomerAccessHttpRequest<'a>,
    ) -> CustomerAccessHttpFuture<'a, CustomerAccessHttpResponse>;

    fn execute_read<'a>(
        &'a self,
        _request: CustomerAccessReadRequest<'a>,
    ) -> CustomerAccessHttpFuture<'a, Option<Value>> {
        Box::pin(async { Ok(None) })
    }
}

pub struct CustomerAccessHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub company_id: String,
    pub backend: Arc<dyn CustomerAccessHttpBackend>,
}

struct CustomerAccessHttpState {
    targets: BTreeMap<(String, String, String), CustomerAccessHttpTarget>,
}

/// Owner-unit read plan request. Only an allow-listed kind and bounded
/// positional values cross the wire; no SQL is ever accepted from a caller.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct OwnerReadPlanBody {
    kind: String,
    values: Vec<Value>,
    /// The caller's clock is carried by the shared plan envelope; reads do not
    /// bind it, but accepting it keeps the wire contract identical to the
    /// other owner plan routes.
    #[serde(default)]
    now: Option<i64>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    request_invalid()
}
fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "CUSTOMER_ACCESS_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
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
fn valid_id(value: &str) -> bool {
    RecordId::new(value.to_owned()).is_ok()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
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
fn bounded(body: Value) -> Response {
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
    state: &'a CustomerAccessHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a CustomerAccessHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    let requested = unique_header(headers, HeaderName::from_static("x-erpx-context-company"))?;
    if let Some(target) = requested.and_then(|company| {
        state
            .targets
            .get(&(host.to_owned(), slug.to_owned(), company.to_owned()))
    }) {
        return Ok(target);
    }
    let mut candidates = state
        .targets
        .iter()
        .filter(|((h, s, _), _)| h == host && s == slug);
    let (_, target) = candidates.next().ok_or_else(missing)?;
    if requested.is_some() {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "WORK_CONTEXT_CHANGED",
            "Your work role changed. Reload and review before submitting.",
        ));
    }
    if candidates.next().is_some() {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "WORK_COMPANY_REQUIRED",
            "Select the Company before reading this Holding workspace.",
        ));
    }
    Ok(target)
}
fn ensure_no_query(request: &Request) -> Result<(), BusinessError> {
    match request.uri().query() {
        None | Some("") => Ok(()),
        Some(value) if value.chars().count() <= QUERY_LIMIT => Err(malformed()),
        Some(_) => Err(malformed()),
    }
}
async fn ensure_empty_body(request: Request) -> Result<(), BusinessError> {
    let bytes = to_bytes(request.into_body(), 0)
        .await
        .map_err(|_| malformed())?;
    if bytes.is_empty() {
        Ok(())
    } else {
        Err(malformed())
    }
}
async fn strict_body(request: Request, limit: usize) -> Result<Value, BusinessError> {
    let content_type =
        unique_header(request.headers(), header::CONTENT_TYPE)?.ok_or_else(malformed)?;
    if content_type.split(';').next().map(str::trim) != Some("application/json") {
        return Err(malformed());
    }
    let bytes = to_bytes(request.into_body(), limit)
        .await
        .map_err(|_| malformed())?;
    if bytes.is_empty() {
        return Err(malformed());
    }
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| malformed())?;
    if !value.is_object() {
        return Err(malformed());
    }
    Ok(value)
}
fn strict_key(headers: &HeaderMap) -> Result<String, BusinessError> {
    let value =
        unique_header(headers, HeaderName::from_static("idempotency-key"))?.ok_or_else(|| {
            BusinessError::invalid(
                "COMMAND_KEY_REQUIRED",
                "Idempotency-Key is required for this customer access command.",
            )
        })?;
    CommandKey::new(value.to_owned())?;
    Ok(value.to_owned())
}

/// Plan an owner-owned caller-unit read. The mounted customer-access router
/// resolves the exact Holding target; the allow-listed read kind selects the
/// Resolve every owner read the mounted command-plan route may plan: the
/// general customer-access reads and the registered portal support/binding
/// read plans. Both registries are closed and carry only fixed SELECT text;
/// fragments and source leases are never resolvable here.
fn resolve_read_plan(kind: &str) -> Option<(&'static str, usize)> {
    if let Some(read) = crate::adapters::owner_read_sql::read_statement(kind) {
        return Some((read.sql, read.bind_count));
    }
    if let Some(guard) = crate::adapters::owner_read_sql::guard_statement(kind) {
        return Some((guard.condition, guard.bind_count));
    }
    crate::public::portal_read::plan(kind).map(|plan| (plan.sql, plan.binds.len()))
}

#[cfg(test)]
mod read_plan_tests {
    use super::*;
    use crate::public::portal_read as kinds;

    #[test]
    fn command_plan_resolves_owner_and_portal_reads() {
        let (sql, binds) = resolve_read_plan(kinds::RD_SUPPORT_STAFF_BINDING).expect("portal plan");
        let plan = kinds::plan(kinds::RD_SUPPORT_STAFF_BINDING).expect("registered plan");
        assert_eq!(sql, plan.sql);
        assert_eq!(binds, plan.binds.len());
        assert_eq!(
            resolve_read_plan("customer_authority_rd_access_events")
                .unwrap()
                .1,
            1
        );
        let (facts_sql, facts_binds) =
            resolve_read_plan("customer_authority_rd_package_obligation_facts")
                .expect("facts plan");
        assert_eq!(facts_binds, 1);
        assert!(facts_sql.starts_with("WITH scope AS(SELECT $1::text company_id)"));
        let (current_sql, current_binds) =
            resolve_read_plan("customer_authority_rd_portal_projection_current")
                .expect("projection current plan");
        assert_eq!(current_binds, 4);
        assert!(current_sql.starts_with("SELECT count(*)::int n"));
        let (guard_sql, guard_binds) =
            resolve_read_plan(crate::adapters::owner_read_sql::GD_PORTAL_FILE_RELEASE)
                .expect("guard plan");
        assert_eq!(guard_binds, 1);
        assert!(guard_sql.starts_with("(SELECT TRUE FROM"));
        let (binding_sql, binding_binds) =
            resolve_read_plan(crate::adapters::owner_read_sql::GD_PORTAL_BINDING_VERSION)
                .expect("binding version guard plan");
        assert_eq!(binding_binds, 3);
        assert!(
            binding_sql.starts_with("EXISTS(SELECT 1 FROM customer_access_bindings WHERE id=$1")
        );
    }

    #[test]
    fn command_plan_rejects_fragments_leases_and_unknown_kinds() {
        for name in kinds::fragments() {
            assert!(resolve_read_plan(name).is_none(), "{name}");
        }
        for entry in kinds::LOCKS {
            assert!(resolve_read_plan(entry.name).is_none(), "{}", entry.name);
        }
        assert!(resolve_read_plan("bogus.read").is_none());
    }

    struct ExecutingBackend {
        seen: Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl CustomerAccessHttpBackend for ExecutingBackend {
        fn execute<'a>(
            &'a self,
            _request: CustomerAccessHttpRequest<'a>,
        ) -> CustomerAccessHttpFuture<'a, CustomerAccessHttpResponse> {
            Box::pin(async { Err(missing()) })
        }

        fn execute_read<'a>(
            &'a self,
            request: CustomerAccessReadRequest<'a>,
        ) -> CustomerAccessHttpFuture<'a, Option<Value>> {
            let seen = self.seen.clone();
            Box::pin(async move {
                let proof = request
                    .headers
                    .get("x-test-proof")
                    .and_then(|value| value.to_str().ok())
                    .unwrap_or_default()
                    .to_owned();
                seen.lock().unwrap().push(format!(
                    "{}|{}|{}|{}|{}",
                    request.host,
                    request.holding_slug,
                    request.kind,
                    serde_json::to_string(request.values).unwrap(),
                    proof
                ));
                Ok(Some(serde_json::json!([{"kind": request.kind, "values": request.values}])))
            })
        }
    }

    struct DenyingBackend {
        seen: Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl CustomerAccessHttpBackend for DenyingBackend {
        fn execute<'a>(
            &'a self,
            _request: CustomerAccessHttpRequest<'a>,
        ) -> CustomerAccessHttpFuture<'a, CustomerAccessHttpResponse> {
            Box::pin(async { Err(missing()) })
        }

        fn execute_read<'a>(
            &'a self,
            _request: CustomerAccessReadRequest<'a>,
        ) -> CustomerAccessHttpFuture<'a, Option<Value>> {
            let seen = self.seen.clone();
            Box::pin(async move {
                seen.lock().unwrap().push("read".to_owned());
                Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "READ_DENIED",
                    "Denied.",
                ))
            })
        }
    }

    struct PlanningBackend;

    impl CustomerAccessHttpBackend for PlanningBackend {
        fn execute<'a>(
            &'a self,
            _request: CustomerAccessHttpRequest<'a>,
        ) -> CustomerAccessHttpFuture<'a, CustomerAccessHttpResponse> {
            Box::pin(async { Err(missing()) })
        }
    }

    fn plan_router(backend: Arc<dyn CustomerAccessHttpBackend>) -> Router {
        customer_access_http_router(vec![CustomerAccessHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            company_id: "company-1".into(),
            backend,
        }])
        .unwrap()
    }

    async fn post_plan(router: Router, host: &str, body: &str) -> (u16, String) {
        post_plan_proof(router, host, body, "").await
    }

    async fn post_plan_proof(router: Router, host: &str, body: &str, proof: &str) -> (u16, String) {
        use erpx_platform_runtime_server::public::http_support::serve;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let mut socket = tokio::net::TcpStream::connect(address).await.unwrap();
        let proof_header = if proof.is_empty() {
            String::new()
        } else {
            format!("x-test-proof: {proof}\r\n")
        };
        socket
            .write_all(
                format!(
                    "POST /api/v1/holdings/acme/customer-access/command-plan HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\n{proof_header}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .await
            .unwrap();
        let mut bytes = Vec::new();
        socket.read_to_end(&mut bytes).await.unwrap();
        server.abort();
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        (status, text)
    }

    #[tokio::test]
    async fn command_plan_executes_full_rows_when_backend_executes() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let router = plan_router(Arc::new(ExecutingBackend {
            seen: seen.clone(),
        }));
        let (status, text) = post_plan_proof(
            router.clone(),
            "acme.example.test",
            "{\"kind\":\"customer_authority_rd_access_events\",\"values\":[\"binding-1\"]}",
            "proof-1",
        )
        .await;
        assert_eq!(status, 200, "{text}");
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        let value: Value = serde_json::from_str(body).unwrap();
        assert_eq!(
            value["data"]["rows"],
            serde_json::json!([{"kind":"customer_authority_rd_access_events","values":["binding-1"]}])
        );
        assert!(
            value["data"]["statements"][0]["sql"]
                .as_str()
                .is_some_and(|sql| sql.starts_with("SELECT version,action")),
            "{value}"
        );
        assert_eq!(
            value["data"]["statements"][0]["values"],
            serde_json::json!(["binding-1"])
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            ["acme.example.test|acme|customer_authority_rd_access_events|[\"binding-1\"]|proof-1"]
        );
        let (status, _) = post_plan(
            router.clone(),
            "unknown.example.test",
            "{\"kind\":\"customer_authority_rd_access_events\",\"values\":[\"binding-1\"]}",
        )
        .await;
        assert_eq!(status, 404);
        let (status, _) = post_plan(
            router,
            "acme.example.test",
            "{\"kind\":\"bogus.read\",\"values\":[]}",
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn command_plan_denied_read_fails_closed_without_plan() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let router = plan_router(Arc::new(DenyingBackend {
            seen: seen.clone(),
        }));
        let (status, text) = post_plan(
            router,
            "acme.example.test",
            "{\"kind\":\"customer_authority_rd_access_events\",\"values\":[\"binding-1\"]}",
        )
        .await;
        assert_eq!(status, 403, "{text}");
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        let value: Value = serde_json::from_str(body).unwrap();
        assert_eq!(value["error"]["code"], serde_json::json!("READ_DENIED"));
        assert!(value["data"].is_null(), "{value}");
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn valid_origin_port_bounds_count_unicode_scalars() {
        assert!(valid_origin("https://acme.example.test:65535"));
        assert!(valid_origin("https://acme.example.test"));
        assert!(!valid_origin("https://acme.example.test:😀😀"));
        assert!(!valid_origin("https://acme.example.test:123456"));
    }

    fn access_target(company_id: &str) -> CustomerAccessHttpTarget {
        CustomerAccessHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            company_id: company_id.into(),
            backend: Arc::new(PlanningBackend),
        }
    }

    fn access_state(
        targets: Vec<CustomerAccessHttpTarget>,
    ) -> CustomerAccessHttpState {
        CustomerAccessHttpState {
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

    fn company_headers(company: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::HOST,
            HeaderValue::from_static("acme.example.test"),
        );
        if let Some(company) = company {
            headers.insert(
                HeaderName::from_static("x-erpx-context-company"),
                HeaderValue::from_str(company).unwrap(),
            );
        }
        headers
    }

    fn target_err(
        result: Result<&CustomerAccessHttpTarget, BusinessError>,
    ) -> BusinessError {
        match result {
            Err(error) => error,
            Ok(_) => panic!("expected target selection error"),
        }
    }

    #[test]
    fn configuration_keys_by_exact_host_holding_company_triple() {
        assert!(customer_access_http_router(vec![access_target("company-1")]).is_ok());
        assert!(customer_access_http_router(vec![
            access_target("company-1"),
            access_target("company-2"),
        ])
        .is_ok());
        assert!(customer_access_http_router(vec![
            access_target("company-1"),
            access_target("company-1"),
        ])
        .is_err());
        assert!(customer_access_http_router(vec![access_target("")]).is_err());
    }

    #[test]
    fn selection_picks_exact_company_and_preserves_single_target_without_hint() {
        let multi = access_state(vec![
            access_target("company-1"),
            access_target("company-2"),
        ]);
        let picked = target(&multi, &company_headers(Some("company-2")), "acme").unwrap();
        assert_eq!(picked.company_id, "company-2");
        let single = access_state(vec![access_target("company-1")]);
        assert_eq!(
            target(&single, &company_headers(None), "acme")
                .unwrap()
                .company_id,
            "company-1"
        );
        assert_eq!(
            target(&single, &company_headers(Some("company-1")), "acme")
                .unwrap()
                .company_id,
            "company-1"
        );
    }

    #[test]
    fn selection_fails_closed_on_ambiguous_missing_or_explicit_mismatch() {
        let multi = access_state(vec![
            access_target("company-1"),
            access_target("company-2"),
        ]);
        let missing = target_err(target(&multi, &company_headers(None), "acme"));
        assert_eq!(missing.code, "WORK_COMPANY_REQUIRED");
        assert_eq!(missing.kind, FailureKind::Conflict);
        let forged = target_err(target(
            &multi,
            &company_headers(Some("company-unknown")),
            "acme",
        ));
        assert_eq!(forged.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(forged.kind, FailureKind::Conflict);
        let single = access_state(vec![access_target("company-1")]);
        let explicit_mismatch = target_err(target(
            &single,
            &company_headers(Some("company-unknown")),
            "acme",
        ));
        assert_eq!(explicit_mismatch.code, "WORK_CONTEXT_CHANGED");
        assert_eq!(explicit_mismatch.kind, FailureKind::Conflict);
    }

    #[test]
    fn selection_rejects_duplicate_or_invalid_company_header() {
        let multi = access_state(vec![
            access_target("company-1"),
            access_target("company-2"),
        ]);
        let mut duplicate = company_headers(Some("company-1"));
        duplicate.append(
            HeaderName::from_static("x-erpx-context-company"),
            HeaderValue::from_static("company-2"),
        );
        let duplicate = target_err(target(&multi, &duplicate, "acme"));
        assert_eq!(duplicate.kind, FailureKind::InvalidInput);
        let mut invalid = HeaderMap::new();
        invalid.insert(
            header::HOST,
            HeaderValue::from_static("acme.example.test"),
        );
        invalid.insert(
            HeaderName::from_static("x-erpx-context-company"),
            HeaderValue::from_bytes(&[0xff]).unwrap(),
        );
        let invalid = target_err(target(&multi, &invalid, "acme"));
        assert_eq!(invalid.kind, FailureKind::InvalidInput);
    }

    #[test]
    fn selection_404s_unknown_host_or_slug() {
        let known = access_state(vec![access_target("company-1")]);
        let mut wrong_host = company_headers(Some("company-1"));
        wrong_host.insert(
            header::HOST,
            HeaderValue::from_static("unknown.example.test"),
        );
        assert_eq!(
            target_err(target(&known, &wrong_host, "acme")).code,
            "NOT_FOUND"
        );
        assert_eq!(
            target_err(target(&known, &company_headers(Some("company-1")), "unknown"))
                .code,
            "NOT_FOUND"
        );
    }

    #[tokio::test]
    async fn command_plan_keeps_plan_reply_and_not_found_semantics() {
        let router = plan_router(Arc::new(PlanningBackend));
        let (status, text) = post_plan(
            router.clone(),
            "acme.example.test",
            "{\"kind\":\"customer_authority_rd_access_events\",\"values\":[\"binding-1\"]}",
        )
        .await;
        assert_eq!(status, 200, "{text}");
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        let value: Value = serde_json::from_str(body).unwrap();
        assert!(
            value["data"]["statements"][0]["sql"]
                .as_str()
                .is_some_and(|sql| sql.starts_with("SELECT version,action"))
        );
        let (status, _) = post_plan(
            router.clone(),
            "unknown.example.test",
            "{\"kind\":\"customer_authority_rd_access_events\",\"values\":[\"binding-1\"]}",
        )
        .await;
        assert_eq!(status, 404);
        let (status, _) = post_plan(
            router,
            "acme.example.test",
            "{\"kind\":\"bogus.read\",\"values\":[]}",
        )
        .await;
        assert_eq!(status, 422);
    }
}

async fn plan_read(
    State(state): State<Arc<CustomerAccessHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        if request.uri().query().is_some() {
            return Err(malformed());
        }
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| malformed())?;
        let body: OwnerReadPlanBody = serde_json::from_slice(&bytes).map_err(|_| malformed())?;
        let _ = body.now;
        let (sql, bind_count) = resolve_read_plan(&body.kind).ok_or_else(malformed)?;
        if body.values.len() != bind_count {
            return Err(malformed());
        }
        let read = CustomerAccessReadRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            headers: &headers,
            kind: &body.kind,
            values: &body.values,
        };
        if let Some(rows) = target.backend.execute_read(read).await? {
            let (sql, values) =
                crate::adapters::owner_read_sql::question_placeholders(sql, &body.values)
                    .ok_or_else(malformed)?;
            return Ok(serde_json::json!({
                "rows": rows,
                "statements": [{ "sql": sql, "values": values }]
            }));
        }
        // The owner registry stores fixed `$n` statements. The caller dialect
        // is `?`, so convert here without accepting any caller-supplied SQL.
        let (sql, values) =
            crate::adapters::owner_read_sql::question_placeholders(sql, &body.values)
                .ok_or_else(malformed)?;
        Ok(serde_json::json!({
            "statements": [{ "sql": sql, "values": values }]
        }))
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(error) => error_response(error),
    }
}

pub fn customer_access_http_router(
    targets: Vec<CustomerAccessHttpTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || target.company_id.is_empty()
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
            return Err(configuration_invalid());
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/customer-access",
            get(read_workspace).post(request_access),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/customer-access/browser-ingress/root",
            get(browser_root).post(browser_root),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/customer-access/{binding_id}",
            get(read_detail).post(change_access),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/customer-access/{binding_id}/detail-history",
            get(read_detail_history),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/customer-access/{binding_id}/invitations",
            get(read_invitation_history).post(invite),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/customer-access/command-plan",
            post(plan_read),
        )
        .with_state(Arc::new(CustomerAccessHttpState {
            targets: configured,
        })))
}

async fn browser_root(
    State(state): State<Arc<CustomerAccessHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        if !matches!(
            unique_header(&headers, HeaderName::from_static("x-erpx-api-transport")),
            Ok(Some("public"))
        ) {
            return Err(missing());
        }
        let target = target(&state, &headers, &slug)?;
        let command = if request.method() == "POST" {
            if unique_header(&headers, header::ORIGIN)? != Some(target.origin.as_str()) {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "ORIGIN_FORBIDDEN",
                    "Use the application origin.",
                ));
            }
            let idempotency_key =
                unique_header(&headers, HeaderName::from_static("idempotency-key"))?
                    .filter(|value| !value.is_empty())
                    .ok_or_else(|| {
                        BusinessError::invalid(
                            "COMMAND_KEY_REQUIRED",
                            "Idempotency-Key is required.",
                        )
                    })?;
            CommandKey::new(idempotency_key.to_owned())?;
            CustomerAccessHttpCommand::BrowserPost {
                body: strict_body(request, BROWSER_BODY_LIMIT).await?,
                idempotency_key: idempotency_key.to_owned(),
            }
        } else {
            if request.uri().query().is_some_and(|value| !value.is_empty()) {
                return Err(BusinessError::invalid(
                    "CUSTOMER_ACCESS_SOURCES_REQUEST_INVALID",
                    "Use one bounded customer-access source read.",
                ));
            }
            ensure_empty_body(request).await?;
            CustomerAccessHttpCommand::BrowserSources
        };
        target
            .backend
            .execute(CustomerAccessHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(serde_json::json!({"data": reply.data})),
        Err(error) => error_response(error),
    }
}

async fn read_workspace(
    State(state): State<Arc<CustomerAccessHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        let headers = request.headers().clone();
        ensure_empty_body(request).await?;
        target
            .backend
            .execute(CustomerAccessHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: CustomerAccessHttpCommand::Workspace,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn read_detail(
    State(state): State<Arc<CustomerAccessHttpState>>,
    Path((slug, binding_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    read_binding(state, slug, binding_id, request, false).await
}

async fn read_detail_history(
    State(state): State<Arc<CustomerAccessHttpState>>,
    Path((slug, binding_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    if request.headers().contains_key("x-erpx-api-transport") {
        return error_response(missing());
    }
    read_binding(state, slug, binding_id, request, true).await
}

async fn read_binding(
    state: Arc<CustomerAccessHttpState>,
    slug: String,
    binding_id: String,
    request: Request,
    detail_history: bool,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        if !valid_id(&binding_id) {
            return Err(source_not_found());
        }
        let headers = request.headers().clone();
        ensure_empty_body(request).await?;
        target
            .backend
            .execute(CustomerAccessHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: if detail_history {
                    CustomerAccessHttpCommand::PublicDetail { binding_id }
                } else {
                    CustomerAccessHttpCommand::Detail { binding_id }
                },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn request_access(
    State(state): State<Arc<CustomerAccessHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request, BODY_LIMIT).await?;
        target
            .backend
            .execute(CustomerAccessHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: CustomerAccessHttpCommand::Request {
                    body,
                    idempotency_key: key,
                },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn change_access(
    State(state): State<Arc<CustomerAccessHttpState>>,
    Path((slug, binding_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        if !valid_id(&binding_id) {
            return Err(source_not_found());
        }
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request, BODY_LIMIT).await?;
        target
            .backend
            .execute(CustomerAccessHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: CustomerAccessHttpCommand::Change {
                    binding_id,
                    body,
                    idempotency_key: key,
                },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn read_invitation_history(
    State(state): State<Arc<CustomerAccessHttpState>>,
    Path((slug, binding_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        if !valid_id(&binding_id) {
            return Err(source_not_found());
        }
        let headers = request.headers().clone();
        ensure_empty_body(request).await?;
        target
            .backend
            .execute(CustomerAccessHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: CustomerAccessHttpCommand::InvitationHistory { binding_id },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn invite(
    State(state): State<Arc<CustomerAccessHttpState>>,
    Path((slug, binding_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        if !valid_id(&binding_id) {
            return Err(source_not_found());
        }
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request, BODY_LIMIT).await?;
        target
            .backend
            .execute(CustomerAccessHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: CustomerAccessHttpCommand::Invitation {
                    binding_id,
                    body,
                    idempotency_key: key,
                },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}
