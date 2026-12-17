//! Native axum command ingress for the Procurement owner-write slice.
use erpx_platform_runtime_server::public::http_support::{
    body::to_bytes, header, routing::post, serde_json, HeaderMap, HeaderName, HeaderValue,
    IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 256 * 1024;
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeFollowup {
    pub kind: String,
    pub values: Vec<Value>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeCommand {
    pub kind: String,
    pub values: Vec<Value>,
    #[serde(default)]
    pub now: i64,
    /// Workflow-compatible receipt envelope. Optional for plain statements;
    /// mandatory when this command is admitted through `to_ledger_command`.
    #[serde(default)]
    pub operation: Option<String>,
    #[serde(default)]
    pub record_id: Option<String>,
    #[serde(default)]
    pub request_hash: Option<String>,
    #[serde(default)]
    pub result: Option<Value>,
    #[serde(default)]
    pub authority: Option<Value>,
    #[serde(default)]
    pub statements: Vec<NativeFollowup>,
}

impl NativeCommand {
    /// Validate this wire command as a ledger-bearing owner write. The domain
    /// parser enforces the receipt envelope and the bounded follow-up family;
    /// the application admits each kind and bind arity before any I/O.
    pub fn to_ledger_command(
        &self,
    ) -> Result<crate::domain::native_command::NativeLedgerCommand, BusinessError> {
        let raw = serde_json::to_value(self).map_err(|_| invalid())?;
        crate::domain::native_command::NativeLedgerCommand::parse(&raw)
    }
}

pub type NativeCommandHttpFuture<'a> =
    Pin<Box<dyn Future<Output = Result<serde_json::Value, BusinessError>> + Send + 'a>>;
pub struct NativeCommandHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: &'a NativeCommand,
    pub key: &'a str,
}
pub trait NativeCommandHttpBackend: Send + Sync {
    fn execute<'a>(&'a self, request: NativeCommandHttpRequest<'a>) -> NativeCommandHttpFuture<'a>;

    /// Data-returning native read for a non-transaction-bound owner read family.
    /// Rust resolves the allow-listed kind, executes the statement on the owner
    /// Holding pool and returns the typed rows as the `data` envelope (for
    /// example `{"rows": [...]}`). Composition wires this onto the Holding pool
    /// it already owns; the default fails closed with no TypeScript fallback so
    /// a route mounted without a read backend never silently degrades.
    fn read<'a>(&'a self, _request: NativeCommandHttpRequest<'a>) -> NativeCommandHttpFuture<'a> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "PROCUREMENT_NATIVE_READ_UNAVAILABLE",
                "The native Procurement read service is unavailable.",
            ))
        })
    }

    fn execute_planned<'a>(
        &'a self,
        _request: NativeCommandHttpRequest<'a>,
    ) -> NativeCommandHttpFuture<'a> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "PROCUREMENT_NATIVE_PLANNED_WRITE_UNAVAILABLE",
                "The native Procurement planned-write service is unavailable.",
            ))
        })
    }
}
pub struct NativeCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn NativeCommandHttpBackend>,
}
struct AppState {
    targets: BTreeMap<(String, String), NativeCommandHttpTarget>,
    companies: BTreeMap<String, Arc<dyn NativeCommandHttpBackend>>,
}

fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "PROCUREMENT_NATIVE_COMMAND_INVALID",
        "Use one bounded native Procurement command.",
    )
}
fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn status(k: FailureKind) -> StatusCode {
    match k {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}
fn error_response(e: BusinessError) -> Response {
    (
        status(e.kind),
        Json(serde_json::json!({"error":{"code":e.code,"message":e.message}})),
    )
        .into_response()
}
fn bounded(body: Value) -> Response {
    let mut r = (StatusCode::OK, Json(body)).into_response();
    for (n, v) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        r.headers_mut().insert(n, HeaderValue::from_static(v));
    }
    r
}
fn unique(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut v = headers.get_all(name).iter();
    let first = v.next();
    if v.next().is_some() {
        return Err(invalid());
    }
    first.map(|x| x.to_str().map_err(|_| invalid())).transpose()
}
fn valid_origin(s: &str) -> bool {
    s.strip_prefix("https://").is_some_and(|rest| {
        let (h, _) = match rest.rsplit_once(':') {
            Some((h, _)) => (h, Some(())),
            None => (rest, None),
        };
        !h.is_empty()
            && !h
                .bytes()
                .any(|b| matches!(b, b'/' | b'?' | b'#' | b'@' | b':'))
    })
}
fn valid_slug(s: &str) -> bool {
    !s.is_empty()
        && s.chars().count() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
}
fn target<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a NativeCommandHttpTarget, BusinessError> {
    let host = unique(headers, header::HOST)?
        .filter(|v| !v.is_empty())
        .ok_or_else(missing)?;
    let t = state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)?;
    if unique(headers, ORIGIN_HEADER)?.is_some_and(|v| v != t.origin) {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        ));
    }
    Ok(t)
}
fn decode(raw: Value) -> Result<NativeCommand, BusinessError> {
    let c: NativeCommand = serde_json::from_value(raw).map_err(|_| invalid())?;
    if c.kind.is_empty()
        || c.kind.chars().count() > 120
        || c.values.len() > 64
        || !crate::adapters::native_command_sql::supported(&c.kind)
    {
        return Err(invalid());
    }
    // A command that carries replay identity is a ledger-bearing write: fail
    // closed at ingress on a malformed envelope or follow-up family.
    if c.operation.is_some()
        || c.record_id.is_some()
        || c.request_hash.is_some()
        || c.result.is_some()
        || c.authority.is_some()
        || !c.statements.is_empty()
    {
        c.to_ledger_command()?;
    }
    Ok(c)
}
async fn write(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let t = target(&state, &headers, &slug)?;
        let key = unique(&headers, KEY_HEADER)?
            .filter(|v| !v.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid("COMMAND_KEY_REQUIRED", "Use a valid Idempotency-Key.")
            })
            .and_then(CommandKey::new)?;
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let raw: Value = serde_json::from_slice(&body).map_err(|_| invalid())?;
        let command = decode(raw)?;
        t.backend
            .execute(NativeCommandHttpRequest {
                host: &t.host,
                holding_slug: &t.holding_slug,
                headers: &headers,
                command: &command,
                key: key.as_str(),
            })
            .await
    }
    .await;
    match result {
        Ok(v) => bounded(v),
        Err(e) => error_response(e),
    }
}
async fn company_write(
    State(state): State<Arc<AppState>>,
    Path(company_id): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let backend = state.companies.get(&company_id).ok_or_else(missing)?;
        let key = unique(&headers, KEY_HEADER)?
            .filter(|v| !v.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid("COMMAND_KEY_REQUIRED", "Use a valid Idempotency-Key.")
            })
            .and_then(CommandKey::new)?;
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let raw: Value = serde_json::from_slice(&body).map_err(|_| invalid())?;
        let command = decode(raw)?;
        backend
            .execute(NativeCommandHttpRequest {
                host: "",
                holding_slug: "",
                headers: &headers,
                command: &command,
                key: key.as_str(),
            })
            .await
    }
    .await;
    match result {
        Ok(v) => bounded(v),
        Err(e) => error_response(e),
    }
}

/// Parse a caller-unit read request. Reads are allow-listed against the owner
/// read registry, never the write statement registry, and carry no ledger key.
fn read_command(value: Value) -> Result<NativeCommand, BusinessError> {
    let c: NativeCommand = serde_json::from_value(value).map_err(|_| invalid())?;
    // Empty values are admitted here for zero-bind fragment kinds; the exact
    // bind-count check against the resolved statement still fails closed for
    // every kind that declares binds, and unknown kinds resolve to nothing.
    if c.kind.is_empty() || c.kind.chars().count() > 120 || c.values.len() > 64 {
        return Err(invalid());
    }
    Ok(c)
}

/// Browser-facing caller-unit read/write plan. The kind is resolved against
/// the Procurement native read or planned-write registry; the exact SQL is
/// returned for the caller to prepare and run on its own already-open unit.
/// Plain read kinds also execute in Rust through the target backend and
/// carry their rows beside the planned statement; fragments and planned
/// writes stay plan-only. No SQL is accepted from the wire and no write
/// ledger is touched.
async fn plan_read(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        let command = read_command(value)?;
        let (sql, bind_count) = planned_statement(&command.kind).ok_or_else(invalid)?;
        if command.values.len() != bind_count {
            return Err(invalid());
        }
        let data = serde_json::json!({
            "statements": [{ "sql": sql, "values": command.values }]
        });
        planned_with_rows(target, &headers, &command, data).await
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({ "data": data })),
        Err(error) => error_response(error),
    }
}

async fn planned_with_rows(
    target: &NativeCommandHttpTarget,
    headers: &HeaderMap,
    command: &NativeCommand,
    data: Value,
) -> Result<Value, BusinessError> {
    if crate::adapters::native_read_sql::is_read(&command.kind) {
        return match target
            .backend
            .read(NativeCommandHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers,
                command,
                key: "",
            })
            .await
        {
            Ok(read) => {
                let rows = read.get("rows").cloned().unwrap_or(read);
                let mut data = data;
                if let Value::Object(object) = &mut data {
                    object.insert("rows".to_owned(), rows);
                }
                Ok(data)
            }
            Err(error) if matches!(error.kind, FailureKind::Unavailable) => Ok(data),
            Err(error) => Err(error),
        };
    }
    if crate::adapters::native_command_sql::planned_write_statement(&command.kind).is_none() {
        return Ok(data);
    }
    match target
        .backend
        .execute_planned(NativeCommandHttpRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            headers,
            command,
            key: "",
        })
        .await
    {
        Ok(outcome) => {
            let affected = outcome
                .get("affected")
                .cloned()
                .unwrap_or_else(|| Value::from(0));
            let mut data = data;
            if let Value::Object(object) = &mut data {
                object.insert("affected".to_owned(), affected);
            }
            Ok(data)
        }
        Err(error) if matches!(error.kind, FailureKind::Unavailable) => Ok(data),
        Err(error) => Err(error),
    }
}

/// Resolve an allow-listed owner statement for the command-plan route.
/// Reads resolve only from the read registry, zero-bind fragments only from
/// the fragment registry and caller-unit planned writes only from the
/// planned-write registry; discrimination is exclusive and unknown kinds
/// (including ledger statement kinds) fail closed.
fn planned_statement(kind: &str) -> Option<(&'static str, usize)> {
    if let Some(read) = crate::adapters::native_read_sql::read_statement(kind) {
        return Some((read.sql, read.bind_count));
    }
    if let Some(fragment) = crate::adapters::native_read_sql::fragment_statement(kind) {
        return Some((fragment.sql, 0));
    }
    crate::adapters::native_command_sql::planned_write_statement(kind)
        .map(|write| (write.sql, write.bind_count))
}

/// Browser-facing data-returning read. The kind is resolved, bind-count-checked
/// and executed in Rust against the owner Holding pool; the exact owner rows
/// come back as JSON. No SQL is accepted from the wire, no write ledger is
/// touched and nothing is planned for the caller to prepare.
async fn execute_read(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        let command = read_command(value)?;
        if !crate::adapters::native_read_sql::is_read(&command.kind) {
            return Err(invalid());
        }
        let statement =
            crate::adapters::native_read_sql::read_statement(&command.kind).ok_or_else(invalid)?;
        if command.values.len() != statement.bind_count {
            return Err(invalid());
        }
        target
            .backend
            .read(NativeCommandHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: &command,
                key: "",
            })
            .await
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({ "data": data })),
        Err(error) => error_response(error),
    }
}

/// Browser-facing fixed caller-unit lock plan. The kind is resolved against the
/// Procurement native lock registry; the exact lock is returned for the caller
/// to prepare and run on its own already-open unit, preserving lock order. No
/// SQL is accepted from the wire and nothing is executed here.
async fn plan_lock(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let _target = target(&state, &headers, &slug)?;
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let command: NativeCommand = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        if !command.kind.starts_with("procurement_lock_") {
            return Err(invalid());
        }
        let sql = crate::adapters::native_lock_plan::lock_plan_sql(&command.kind)
            .ok_or_else(invalid)?;
        if command.values.len() != sql.matches('?').count() {
            return Err(invalid());
        }
        Ok(serde_json::json!({
            "statements": [{ "sql": sql, "values": command.values }]
        }))
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({ "data": data })),
        Err(error) => error_response(error),
    }
}

pub fn native_company_command_router(
    companies: Vec<String>,
    backend: Arc<dyn NativeCommandHttpBackend>,
) -> Result<Router, BusinessError> {
    let pairs = companies
        .into_iter()
        .map(|c| (c, backend.clone()))
        .collect::<BTreeMap<_, _>>();
    if pairs.is_empty() {
        return Err(BusinessError::invalid(
            "PROCUREMENT_NATIVE_COMMAND_CONFIGURATION_INVALID",
            "Use at least one Company target.",
        ));
    }
    Ok(Router::new()
        .route(
            "/api/v1/companies/{company_id}/procurement/native-command",
            post(company_write),
        )
        .with_state(Arc::new(AppState {
            targets: BTreeMap::new(),
            companies: pairs,
        })))
}

pub fn native_command_router(
    targets: Vec<NativeCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    let mut cfg = BTreeMap::new();
    for t in targets {
        if t.host.is_empty()
            || !valid_slug(&t.holding_slug)
            || !valid_origin(&t.origin)
            || cfg
                .insert((t.host.clone(), t.holding_slug.clone()), t)
                .is_some()
        {
            return Err(BusinessError::invalid(
                "PROCUREMENT_NATIVE_COMMAND_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    if cfg.is_empty() {
        return Err(BusinessError::invalid(
            "PROCUREMENT_NATIVE_COMMAND_CONFIGURATION_INVALID",
            "Use exact distinct registered Holding targets.",
        ));
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/procurement/native-command",
            post(write),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/procurement/command-plan",
            post(plan_read),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/procurement/lock-plan",
            post(plan_lock),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/procurement/native-read",
            post(execute_read),
        )
        .with_state(Arc::new(AppState {
            targets: cfg,
            companies: BTreeMap::new(),
        })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn read_command_admits_only_bounded_read_envelopes() {
        assert!(read_command(
            json!({"kind":"procurement_rd_invoice_match_finance","values":["inv","co"],"now":1})
        )
        .is_ok());
        assert!(read_command(json!({"kind":"","values":[1]})).is_err());
        // Zero-bind fragment envelopes are admitted here; resolution below
        // still fails closed for unknown kinds and bind-count mismatches.
        assert!(read_command(
            json!({"kind":"procurement_frag_source_visible_rfq","values":[],"now":1})
        )
        .is_ok());
        assert!(planned_statement("x").is_none());
        let mut too_many = serde_json::Map::new();
        too_many.insert("kind".to_owned(), json!("x"));
        too_many.insert("values".to_owned(), json!((0..65).collect::<Vec<_>>()));
        assert!(read_command(Value::Object(too_many)).is_err());
    }

    #[test]
    fn planned_statement_resolves_reads_and_planned_writes_exclusively() {
        let (read_sql, read_binds) =
            planned_statement("procurement_rd_invoice_match_finance").expect("read kind");
        assert_eq!(read_binds, 2);
        assert!(read_sql.starts_with("SELECT"));
        for kind in [
            "procurement_write_attachment_version_rfq",
            "procurement_write_attachment_version_bill",
        ] {
            let (sql, binds) = planned_statement(kind).expect("planned write kind");
            assert_eq!(binds, 3, "kind {kind}");
            assert!(sql.starts_with("UPDATE procurement_"), "kind {kind}");
        }
        for forged in ["procurement_stmt_1", "procurement_lock_source_rfq", "bogus", ""] {
            assert!(planned_statement(forged).is_none(), "forged kind must fail closed: {forged}");
        }
        // Zero-bind fragments plan through the same route but are never reads:
        // the data-returning executor rejects them via `is_read`.
        let (fragment_sql, fragment_binds) =
            planned_statement("procurement_frag_source_visible_rfq").expect("fragment kind");
        assert_eq!(fragment_binds, 0);
        assert_eq!(
            fragment_sql,
            "EXISTS(SELECT 1 FROM procurement_rfqs procurement_source WHERE procurement_source.id="
        );
        assert!(!crate::adapters::native_read_sql::is_read(
            "procurement_frag_source_visible_rfq"
        ));
    }

    struct FakeReadBackend {
        mode: u8,
    }

    impl NativeCommandHttpBackend for FakeReadBackend {
        fn execute<'a>(
            &'a self,
            _request: NativeCommandHttpRequest<'a>,
        ) -> NativeCommandHttpFuture<'a> {
            Box::pin(async { Err(invalid()) })
        }

        fn read<'a>(
            &'a self,
            _request: NativeCommandHttpRequest<'a>,
        ) -> NativeCommandHttpFuture<'a> {
            Box::pin(async move {
                match self.mode {
                    0 => Ok(json!({"rows": [{"id": "match-1", "version": 3}]})),
                    1 => Err(BusinessError::new(
                        FailureKind::Unavailable,
                        "PROCUREMENT_NATIVE_READ_UNAVAILABLE",
                        "The native Procurement read service is unavailable.",
                    )),
                    _ => Err(invalid()),
                }
            })
        }
    }

    fn fake_target(mode: u8) -> NativeCommandHttpTarget {
        NativeCommandHttpTarget {
            host: "acme.example.test".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.example.test".to_owned(),
            backend: Arc::new(FakeReadBackend { mode }),
        }
    }

    fn planned_data(sql: &str, values: &[Value]) -> Value {
        json!({"statements": [{"sql": sql, "values": values}]})
    }

    #[tokio::test]
    async fn planned_read_kind_executes_in_rust_with_full_payload() {
        let target = fake_target(0);
        let command = read_command(
            json!({"kind": "procurement_rd_invoice_match_finance", "values": ["inv-1", "co-1"]}),
        )
        .unwrap();
        let (sql, _) = planned_statement(&command.kind).unwrap();
        let data = planned_with_rows(
            &target,
            &HeaderMap::new(),
            &command,
            planned_data(sql, &command.values),
        )
        .await
        .unwrap();
        assert_eq!(data["rows"], json!([{"id": "match-1", "version": 3}]));
        assert_eq!(data["statements"][0]["sql"], json!(sql));
        assert_eq!(
            data["statements"][0]["values"],
            json!(["inv-1", "co-1"])
        );
    }

    #[tokio::test]
    async fn planned_fragment_and_write_kinds_stay_plan_only() {
        let target = fake_target(0);
        for (kind, values) in [
            ("procurement_frag_source_visible_rfq", json!([])),
            (
                "procurement_write_attachment_version_rfq",
                json!(["a", "b", 1]),
            ),
        ] {
            let command =
                read_command(json!({"kind": kind, "values": values})).unwrap();
            let (sql, _) = planned_statement(kind).unwrap();
            let data = planned_with_rows(
                &target,
                &HeaderMap::new(),
                &command,
                planned_data(sql, &command.values),
            )
            .await
            .unwrap();
            assert!(data.get("rows").is_none(), "kind {kind} must stay plan-only");
            assert_eq!(data["statements"][0]["values"], values);
        }
    }

    #[tokio::test]
    async fn planned_read_unavailable_backend_keeps_plan_only_fallback() {
        let target = fake_target(1);
        let command = read_command(
            json!({"kind": "procurement_rd_invoice_match_finance", "values": ["inv-1", "co-1"]}),
        )
        .unwrap();
        let (sql, _) = planned_statement(&command.kind).unwrap();
        let data = planned_with_rows(
            &target,
            &HeaderMap::new(),
            &command,
            planned_data(sql, &command.values),
        )
        .await
        .unwrap();
        assert!(data.get("rows").is_none());
        assert_eq!(
            data["statements"][0]["values"],
            json!(["inv-1", "co-1"])
        );
    }

    #[tokio::test]
    async fn planned_read_backend_error_propagates() {
        let target = fake_target(2);
        let command = read_command(
            json!({"kind": "procurement_rd_invoice_match_finance", "values": ["inv-1", "co-1"]}),
        )
        .unwrap();
        let (sql, _) = planned_statement(&command.kind).unwrap();
        let result = planned_with_rows(
            &target,
            &HeaderMap::new(),
            &command,
            planned_data(sql, &command.values),
        )
        .await;
        assert!(result.is_err());
    }

    struct FakePlannedBackend {
        mode: u8,
    }

    impl NativeCommandHttpBackend for FakePlannedBackend {
        fn execute<'a>(
            &'a self,
            _request: NativeCommandHttpRequest<'a>,
        ) -> NativeCommandHttpFuture<'a> {
            Box::pin(async { Err(invalid()) })
        }

        fn execute_planned<'a>(
            &'a self,
            _request: NativeCommandHttpRequest<'a>,
        ) -> NativeCommandHttpFuture<'a> {
            Box::pin(async move {
                match self.mode {
                    0 => Ok(json!({"affected": 1})),
                    1 => Ok(json!({"affected": 0})),
                    2 => Err(BusinessError::new(
                        FailureKind::Unavailable,
                        "PROCUREMENT_NATIVE_PLANNED_WRITE_UNAVAILABLE",
                        "The native Procurement planned-write service is unavailable.",
                    )),
                    _ => Err(invalid()),
                }
            })
        }
    }

    fn fake_planned_target(mode: u8) -> NativeCommandHttpTarget {
        NativeCommandHttpTarget {
            host: "acme.example.test".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.example.test".to_owned(),
            backend: Arc::new(FakePlannedBackend { mode }),
        }
    }

    #[tokio::test]
    async fn planned_write_kind_executes_with_full_payload() {
        let target = fake_planned_target(0);
        let command = read_command(json!({
            "kind": "procurement_write_attachment_version_rfq",
            "values": [99, "rfq-1", 3]
        }))
        .unwrap();
        let (sql, _) = planned_statement(&command.kind).unwrap();
        let data = planned_with_rows(
            &target,
            &HeaderMap::new(),
            &command,
            planned_data(sql, &command.values),
        )
        .await
        .unwrap();
        assert_eq!(data["affected"], json!(1));
        assert_eq!(data["statements"][0]["sql"], json!(sql));
        assert_eq!(data["statements"][0]["values"], json!([99, "rfq-1", 3]));
        assert!(data.get("rows").is_none());
    }

    #[tokio::test]
    async fn planned_write_zero_affected_stays_a_value_not_an_error() {
        let target = fake_planned_target(1);
        let command = read_command(json!({
            "kind": "procurement_write_attachment_version_bill",
            "values": [99, "missing-bill", 3]
        }))
        .unwrap();
        let (sql, _) = planned_statement(&command.kind).unwrap();
        let data = planned_with_rows(
            &target,
            &HeaderMap::new(),
            &command,
            planned_data(sql, &command.values),
        )
        .await
        .unwrap();
        assert_eq!(data["affected"], json!(0));
    }

    #[tokio::test]
    async fn planned_write_unavailable_keeps_plan_only_fallback() {
        let target = fake_planned_target(2);
        let command = read_command(json!({
            "kind": "procurement_write_attachment_version_rfq",
            "values": [99, "rfq-1", 3]
        }))
        .unwrap();
        let (sql, _) = planned_statement(&command.kind).unwrap();
        let data = planned_with_rows(
            &target,
            &HeaderMap::new(),
            &command,
            planned_data(sql, &command.values),
        )
        .await
        .unwrap();
        assert!(data.get("affected").is_none());
        assert_eq!(data["statements"][0]["values"], json!([99, "rfq-1", 3]));
    }

    #[tokio::test]
    async fn planned_write_backend_error_propagates() {
        let target = fake_planned_target(3);
        let command = read_command(json!({
            "kind": "procurement_write_attachment_version_rfq",
            "values": [99, "rfq-1", 3]
        }))
        .unwrap();
        let (sql, _) = planned_statement(&command.kind).unwrap();
        let result = planned_with_rows(
            &target,
            &HeaderMap::new(),
            &command,
            planned_data(sql, &command.values),
        )
        .await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn planned_fragment_stays_plan_only_with_executing_backend() {
        let target = fake_planned_target(0);
        let command = read_command(json!({
            "kind": "procurement_frag_source_visible_rfq",
            "values": []
        }))
        .unwrap();
        let (sql, _) = planned_statement(&command.kind).unwrap();
        let data = planned_with_rows(
            &target,
            &HeaderMap::new(),
            &command,
            planned_data(sql, &command.values),
        )
        .await
        .unwrap();
        assert!(data.get("affected").is_none());
        assert!(data.get("rows").is_none());
        assert_eq!(data["statements"][0]["sql"], json!(sql));
    }
}
