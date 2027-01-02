//! Procurement wave-2 native retirement slice.
//!
//! This module owns the composition-side binding for every Procurement write
//! statement retired from TypeScript. The owner crate holds the typed kind
//! registry, the pure planner, the application use case and the Postgres
//! adapter; this module resolves the private caller from internal context
//! headers, opens ONE serializable unit on the owning pool, executes the
//! admitted owner statement and commits the receipt/audit/outbox ledger in
//! that same unit. No TypeScript writer or SQL mirror remains on this path.
use erpx_procurement_server::public::native_command::{
    NativeLedgerCommand, PgNativeCommandRepository, admit, execute_native_command,
    execute_native_ledger_command,
};
use erpx_procurement_server::public::native_command_http::{
    NativeCommandHttpBackend, NativeCommandHttpFuture, NativeCommandHttpRequest,
    NativeCommandHttpTarget, native_command_router, native_company_command_router,
};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName, Router};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use serde_json::json;
use sqlx::PgConnection;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_REVISION: HeaderName = HeaderName::from_static("x-erpx-context-revision");
const CONTEXT_ASSIGNMENT_VERSION: HeaderName =
    HeaderName::from_static("x-erpx-context-assignment-version");

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PROCUREMENT_NATIVE_COMMAND_UNAVAILABLE",
        "The native Procurement service is unavailable.",
    )
}
fn business(e: Error) -> BusinessError {
    match e {
        PgTransactionError::Business(e) => e,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

#[derive(Clone, Debug)]
struct Caller {
    user_id: String,
    company_id: String,
    assignment_id: String,
    revision: i64,
    assignment_version: i64,
}

fn header(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(BusinessError::invalid(
            "PROCUREMENT_NATIVE_COMMAND_REQUEST_INVALID",
            "Use one bounded native command.",
        ));
    }
    first
        .and_then(|v| v.to_str().ok())
        .filter(|v| !v.is_empty() && v.len() <= 200)
        .map(str::to_owned)
        .ok_or_else(unavailable)
}
fn caller(headers: &HeaderMap) -> Result<Caller, BusinessError> {
    Ok(Caller {
        user_id: header(headers, CONTEXT_USER).unwrap_or_default(),
        company_id: header(headers, CONTEXT_COMPANY)?,
        assignment_id: header(headers, CONTEXT_ASSIGNMENT).unwrap_or_else(|_| "system".to_owned()),
        revision: header(headers, CONTEXT_REVISION)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0),
        assignment_version: header(headers, CONTEXT_ASSIGNMENT_VERSION)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1),
    })
}

async fn ledger(
    connection: &mut PgConnection,
    caller: &Caller,
    kind: &str,
    key: &str,
    now: i64,
    rows: u64,
) -> Result<(), Error> {
    let authority = json!({"companyId": caller.company_id, "assignmentId": caller.assignment_id, "revision": caller.revision, "assignmentVersion": caller.assignment_version}).to_string();
    let result = json!({"kind": kind, "rows": rows}).to_string();
    let stored = sqlx::query_scalar::<_, String>(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO UPDATE SET command_id=excluded.command_id RETURNING request_hash",
    )
    .bind(key).bind(kind).bind(&caller.user_id).bind(key).bind(kind).bind(&result).bind(now).bind(&authority)
    .fetch_one(&mut *connection).await?;
    if stored != key {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "IDEMPOTENCY_CONFLICT",
            "This command key belongs to a different request.",
        )
        .into());
    }
    let record_type = kind.split('_').next().unwrap_or(kind).to_owned();
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$9,$5,$6,$7,$9,$8,(SELECT authority_json FROM command_receipts WHERE command_id=$2)) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("procurement-native-audit-{key}")).bind(key).bind(&caller.user_id).bind(&caller.assignment_id)
    .bind(&record_type).bind(kind).bind(1_i64).bind(now).bind(kind)
    .execute(&mut *connection).await?;
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("procurement-native-outbox-{key}")).bind(key).bind(kind).bind(&record_type).bind(kind).bind(1_i64).bind(&result).bind(now)
    .execute(&mut *connection).await?;
    Ok(())
}

/// Write the caller's workflow-compatible receipt/audit/outbox ledger for one
/// admitted family. The stored fingerprint comes from the caller envelope so
/// the retained TypeScript replay verifies an identical request.
async fn ledger_envelope(
    connection: &mut PgConnection,
    caller: &Caller,
    command: &NativeLedgerCommand,
    key: &str,
    now: i64,
    rows: u64,
) -> Result<(), Error> {
    let operation = command.envelope.operation.as_str();
    let record_id = command.envelope.record_id.as_str();
    let result_json = serde_json::to_string(&command.envelope.result)
        .map_err(|_| BusinessError::invalid("PROCUREMENT_NATIVE_COMMAND_REQUEST_INVALID", "Use one bounded native command."))?;
    let authority_json = serde_json::to_string(&command.envelope.authority)
        .map_err(|_| BusinessError::invalid("PROCUREMENT_NATIVE_COMMAND_REQUEST_INVALID", "Use one bounded native command."))?;
    let version = command
        .envelope
        .result
        .get("version")
        .and_then(serde_json::Value::as_i64)
        .filter(|value| *value >= 1)
        .unwrap_or(1);
    let stored = sqlx::query_scalar::<_, String>(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO UPDATE SET command_id=excluded.command_id RETURNING request_hash",
    )
    .bind(key)
    .bind(operation)
    .bind(&caller.user_id)
    .bind(&command.envelope.request_hash)
    .bind(record_id)
    .bind(&result_json)
    .bind(now)
    .bind(&authority_json)
    .fetch_one(&mut *connection)
    .await?;
    if stored != command.envelope.request_hash {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "IDEMPOTENCY_CONFLICT",
            "This command key belongs to a different request.",
        )
        .into());
    }
    let record_type = operation.split('.').take(2).collect::<Vec<_>>().join("_");
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$9,$5,$6,$7,$9,$8,(SELECT authority_json FROM command_receipts WHERE command_id=$2)) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("procurement-native-audit-{key}"))
    .bind(key)
    .bind(&caller.user_id)
    .bind(&caller.assignment_id)
    .bind(&record_type)
    .bind(operation)
    .bind(record_id)
    .bind(version)
    .bind(now)
    .bind(operation)
    .execute(&mut *connection)
    .await?;
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("procurement-native-outbox-{key}"))
    .bind(key)
    .bind(operation)
    .bind(&record_type)
    .bind(record_id)
    .bind(version)
    .bind(serde_json::json!({"rows": rows}).to_string())
    .bind(now)
    .execute(&mut *connection)
    .await?;
    Ok(())
}

/// Composition-owned backend: `holding` owns owner rows, `clock` supplies the
/// committed timestamp.
pub struct ProcurementNativeBackend<C> {
    holding: DatabasePool,
    companies: std::collections::BTreeMap<String, DatabasePool>,
    clock: Arc<C>,
}
impl<C: Clock + Send + Sync + 'static> ProcurementNativeBackend<C> {
    pub fn new(holding: DatabasePool, clock: Arc<C>) -> Self {
        Self {
            holding,
            companies: std::collections::BTreeMap::new(),
            clock,
        }
    }

    /// Worker path: resolve the owner pool by the admitted Company header.
    pub fn with_companies(
        mut self,
        companies: std::collections::BTreeMap<String, DatabasePool>,
    ) -> Self {
        self.companies = companies;
        self
    }
}

impl<C: Clock + Send + Sync + 'static> NativeCommandHttpBackend for ProcurementNativeBackend<C> {
    fn execute<'a>(&'a self, request: NativeCommandHttpRequest<'a>) -> NativeCommandHttpFuture<'a> {
        Box::pin(async move {
            let caller = caller(request.headers)?;
            let command = erpx_procurement_server::public::native_command::NativeCommand {
                kind: request.command.kind.clone(),
                values: request.command.values.clone(),
                now: request.command.now,
            };
            let key = request.key.to_owned();
            let kind = command.kind.clone();
            let now = if command.now > 0 {
                command.now
            } else {
                self.clock.now().get()
            };
            admit(&command)?;
            // A workflow-compatible envelope carries replay identity, so the
            // whole typed family and its receipt/audit/outbox ledger run in
            // one serializable owner unit under the caller's key.
            let ledger_command = if request.command.operation.is_some()
                || request.command.record_id.is_some()
                || request.command.request_hash.is_some()
                || request.command.result.is_some()
                || request.command.authority.is_some()
                || !request.command.statements.is_empty()
            {
                Some(request.command.to_ledger_command()?)
            } else {
                None
            };
            let company_label = caller.company_id.clone();
            let kind_label = kind.clone();
            let pool = self
                .companies
                .get(&caller.company_id)
                .cloned()
                .unwrap_or_else(|| self.holding.clone());
            let write_command = command.clone();
            let write_key = key.clone();
            let rows = PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let write_command = write_command.clone();
                    let write_key = write_key.clone();
                    let caller = caller.clone();
                    let kind = kind.clone();
                    let ledger_command = ledger_command.clone();
                    Box::pin(async move {
                        let rows = match &ledger_command {
                            Some(ledger) => {
                                let outcome = {
                                    let mut repository =
                                        PgNativeCommandRepository::new(connection);
                                    execute_native_ledger_command(
                                        ledger,
                                        &write_key,
                                        &mut repository,
                                    )
                                    .await
                                    .map_err(PgTransactionError::Business)?
                                };
                                ledger_envelope(
                                    connection, &caller, ledger, &write_key, now, outcome.rows,
                                )
                                .await?;
                                outcome.rows
                            }
                            None => {
                                let outcome = {
                                    let mut repository =
                                        PgNativeCommandRepository::new(connection);
                                    execute_native_command(
                                        &write_command,
                                        &write_key,
                                        &mut repository,
                                    )
                                    .await
                                    .map_err(PgTransactionError::Business)?
                                };
                                ledger(
                                    connection, &caller, &kind, &write_key, now, outcome.rows,
                                )
                                .await?;
                                outcome.rows
                            }
                        };
                        Ok(rows)
                    })
                })
                .await
                .map_err(business)?;
            Ok(json!({"data": {"kind": kind_label, "rows": rows}, "context": {"companyId": company_label}}))
        })
    }

    fn read<'a>(&'a self, request: NativeCommandHttpRequest<'a>) -> NativeCommandHttpFuture<'a> {
        Box::pin(async move {
            let caller = caller(request.headers)?;
            let pool = self
                .companies
                .get(&caller.company_id)
                .cloned()
                .unwrap_or_else(|| self.holding.clone());
            let rows =
                erpx_procurement_server::public::native_procurement_read::native_procurement_read(
                    &pool,
                    &request.command.kind,
                    request.command.values.clone(),
                )
                .await?;
            Ok(json!({"rows": rows}))
        })
    }
}

/// Browser/Waiter-facing native command router bound to this backend. Lead mounts the result.
pub fn procurement_wave2_native_router(
    host: impl Into<String>,
    slug: impl Into<String>,
    origin: impl Into<String>,
    backend: Arc<dyn NativeCommandHttpBackend>,
) -> Result<Router, BusinessError> {
    native_command_router(vec![NativeCommandHttpTarget {
        host: host.into(),
        holding_slug: slug.into(),
        origin: origin.into(),
        backend,
    }])
}

/// Private Company-keyed router for workers without a browser WorkContext.
pub fn procurement_wave2_company_router(
    companies: Vec<String>,
    backend: Arc<dyn NativeCommandHttpBackend>,
) -> Result<Router, BusinessError> {
    native_company_command_router(companies, backend)
}


/// Native supplier-promise command ingress (existing owner stack).
pub fn procurement_wave2_supplier_promise_router(
    targets: Vec<
        erpx_procurement_server::public::supplier_promise_command_http::SupplierPromiseCommandHttpTarget,
    >,
) -> Result<Router, BusinessError> {
    erpx_procurement_server::public::supplier_promise_command_http::supplier_promise_command_http_router(targets)
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::HeaderValue;
    use erpx_platform_runtime_server::public::postgres::{
        DatabaseConfig, PoolLimits, connect_pool_lazy,
    };
    use erpx_platform_shared_server::public::TimestampMillis;
    use std::time::Duration;

    struct FixedClock;

    impl Clock for FixedClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(1)
        }
    }

    fn pool() -> DatabasePool {
        connect_pool_lazy(
            &DatabaseConfig::from_url("postgres://erpx_test_admin@127.0.0.1:1/postgres").unwrap(),
            PoolLimits {
                max_connections: 1,
                acquire_timeout: Duration::from_secs(1),
            },
        )
        .unwrap()
    }

    fn backend() -> ProcurementNativeBackend<FixedClock> {
        ProcurementNativeBackend::new(pool(), Arc::new(FixedClock))
            .with_companies([("co-1".to_owned(), pool())].into_iter().collect())
    }

    fn command() -> erpx_procurement_server::public::native_command_http::NativeCommand {
        erpx_procurement_server::public::native_command_http::NativeCommand {
            kind: "procurement_rd_invoice_match_finance".to_owned(),
            values: vec![json!("inv-1"), json!("co-1")],
            now: 0,
            operation: None,
            record_id: None,
            request_hash: None,
            result: None,
            authority: None,
            statements: Vec::new(),
        }
    }

    #[tokio::test]
    async fn read_without_company_header_fails_closed_before_pool() {
        let backend = backend();
        let headers = HeaderMap::new();
        let command = command();
        let error = backend
            .read(NativeCommandHttpRequest {
                host: "",
                holding_slug: "",
                headers: &headers,
                command: &command,
                key: "",
            })
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "PROCUREMENT_NATIVE_COMMAND_UNAVAILABLE");
    }

    #[tokio::test]
    async fn read_with_duplicate_company_header_is_invalid() {
        let backend = backend();
        let mut headers = HeaderMap::new();
        headers.append(CONTEXT_COMPANY, HeaderValue::from_static("co-1"));
        headers.append(CONTEXT_COMPANY, HeaderValue::from_static("co-1"));
        let command = command();
        let error = backend
            .read(NativeCommandHttpRequest {
                host: "",
                holding_slug: "",
                headers: &headers,
                command: &command,
                key: "",
            })
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "PROCUREMENT_NATIVE_COMMAND_REQUEST_INVALID");
    }

    #[tokio::test]
    async fn read_with_company_on_dead_pool_reports_read_unavailable() {
        let backend = backend();
        let mut headers = HeaderMap::new();
        headers.insert(CONTEXT_COMPANY, HeaderValue::from_static("co-1"));
        let command = command();
        let error = backend
            .read(NativeCommandHttpRequest {
                host: "",
                holding_slug: "",
                headers: &headers,
                command: &command,
                key: "",
            })
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "PROCUREMENT_NATIVE_READ_UNAVAILABLE");
    }
}
