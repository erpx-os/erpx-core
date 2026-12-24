//! Inventory wave-2 native retirement slice.
//!
//! This module owns the composition-side binding for every Inventory write
//! statement retired from TypeScript. The owner crate holds the typed kind
//! registry, the pure planner, the application use case and the Postgres
//! adapter; this module resolves the private caller from internal context
//! headers, opens ONE serializable unit on the owning pool, executes the
//! admitted owner statement and commits the receipt/audit/outbox ledger in
//! that same unit. No TypeScript writer or SQL mirror remains on this path.
use erpx_inventory_server::public::native_command::{
    ActorScope, PgNativeCommandRepository, admit, execute_native_command, fingerprint,
};
use erpx_inventory_server::public::native_command_http::{
    NativeCommandHttpBackend, NativeCommandHttpFuture, NativeCommandHttpRequest,
    NativeCommandHttpTarget, NativeEnvelope, envelope, native_command_router,
    native_company_command_router,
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
const CONTEXT_BRANCH: HeaderName = HeaderName::from_static("x-erpx-context-branch");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_REVISION: HeaderName = HeaderName::from_static("x-erpx-context-revision");
const CONTEXT_ASSIGNMENT_VERSION: HeaderName =
    HeaderName::from_static("x-erpx-context-assignment-version");

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "INVENTORY_NATIVE_COMMAND_UNAVAILABLE",
        "The native Inventory service is unavailable.",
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
    branch_id: Option<String>,
    assignment_id: String,
    revision: i64,
    assignment_version: i64,
}

fn header(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(BusinessError::invalid(
            "INVENTORY_NATIVE_COMMAND_REQUEST_INVALID",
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
        branch_id: header(headers, CONTEXT_BRANCH).ok().filter(|value| value != "-"),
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
    values: &[serde_json::Value],
    now: i64,
    rows: u64,
) -> Result<(), Error> {
    let hash = fingerprint(kind, values);
    let authority = json!({"companyId": caller.company_id, "branchId": caller.branch_id.as_deref(), "assignmentId": caller.assignment_id, "revision": caller.revision, "assignmentVersion": caller.assignment_version}).to_string();
    let result = json!({"kind": kind, "rows": rows}).to_string();
    let stored = sqlx::query_scalar::<_, String>(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO UPDATE SET command_id=excluded.command_id RETURNING request_hash",
    )
    .bind(key).bind(kind).bind(&caller.user_id).bind(&hash).bind(kind).bind(&result).bind(now).bind(&authority)
    .fetch_one(&mut *connection).await?;
    if stored != hash {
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
    .bind(format!("inventory-native-audit-{key}")).bind(key).bind(&caller.user_id).bind(&caller.assignment_id)
    .bind(&record_type).bind(kind).bind(1_i64).bind(now).bind(kind)
    .execute(&mut *connection).await?;
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("inventory-native-outbox-{key}")).bind(key).bind(kind).bind(&record_type).bind(kind).bind(1_i64).bind(&result).bind(now)
    .execute(&mut *connection).await?;
    Ok(())
}

/// Write the caller's workflow-compatible receipt/audit/outbox for one
/// already-executed Inventory command, under the caller Idempotency-Key.
async fn ledger_envelope(
    connection: &mut PgConnection,
    caller: &Caller,
    receipt: &NativeEnvelope,
    key: &str,
    now: i64,
    rows: u64,
) -> Result<(), Error> {
    let mut authority_value = receipt.authority.clone();
    if let Some(object) = authority_value.as_object_mut() {
        object.insert(
            "branchId".to_owned(),
            serde_json::json!(caller.branch_id.as_deref()),
        );
    }
    let authority = serde_json::to_string(&authority_value)
        .map_err(|_| BusinessError::invalid("INVENTORY_NATIVE_COMMAND_INVALID", "Use one bounded native command."))?;
    let result = serde_json::to_string(&receipt.result)
        .map_err(|_| BusinessError::invalid("INVENTORY_NATIVE_COMMAND_INVALID", "Use one bounded native command."))?;
    let version = receipt
        .result
        .get("version")
        .and_then(serde_json::Value::as_i64)
        .filter(|value| *value >= 1)
        .unwrap_or(1);
    let record_type = receipt.operation.split('.').take(2).collect::<Vec<_>>().join("_");
    let stored = sqlx::query_scalar::<_, String>(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO UPDATE SET command_id=excluded.command_id RETURNING request_hash",
    )
    .bind(key)
    .bind(&receipt.operation)
    .bind(&caller.user_id)
    .bind(&receipt.request_hash)
    .bind(&receipt.record_id)
    .bind(&result)
    .bind(now)
    .bind(&authority)
    .fetch_one(&mut *connection)
    .await?;
    if stored != receipt.request_hash {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "IDEMPOTENCY_CONFLICT",
            "This command key belongs to a different request.",
        )
        .into());
    }
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$9,$5,$6,$7,$9,$8,(SELECT authority_json FROM command_receipts WHERE command_id=$2)) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("inventory-native-audit-{key}"))
    .bind(key)
    .bind(&caller.user_id)
    .bind(&caller.assignment_id)
    .bind(&record_type)
    .bind(&receipt.record_id)
    .bind(version)
    .bind(now)
    .bind(&receipt.operation)
    .execute(&mut *connection)
    .await?;
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("inventory-native-outbox-{key}"))
    .bind(key)
    .bind(&receipt.operation)
    .bind(&record_type)
    .bind(&receipt.record_id)
    .bind(version)
    .bind(serde_json::json!({"rows": rows}).to_string())
    .bind(now)
    .execute(&mut *connection)
    .await?;
    Ok(())
}

/// Composition-owned backend: `holding` owns owner rows, `clock` supplies the
/// committed timestamp.
pub struct InventoryNativeBackend<C> {
    holding: DatabasePool,
    companies: std::collections::BTreeMap<String, DatabasePool>,
    clock: Arc<C>,
}
impl<C: Clock + Send + Sync + 'static> InventoryNativeBackend<C> {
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

impl<C: Clock + Send + Sync + 'static> NativeCommandHttpBackend for InventoryNativeBackend<C> {
    fn execute<'a>(&'a self, request: NativeCommandHttpRequest<'a>) -> NativeCommandHttpFuture<'a> {
        Box::pin(async move {
            let caller = caller(request.headers)?;
            let actor = ActorScope::from_headers(request.headers, CONTEXT_BRANCH)?;
            let command = erpx_inventory_server::public::native_command::NativeCommand {
                kind: request.command.kind.clone(),
                values: request.command.values.clone(),
                now: request.command.now,
            };
            let caller_envelope = request.command.has_envelope().then(|| envelope(request.command)).transpose()?;
            let key = request.key.to_owned();
            let kind = command.kind.clone();
            let now = if command.now > 0 {
                command.now
            } else {
                self.clock.now().get()
            };
            admit(&command, &actor)?;
            let company_label = caller.company_id.clone();
            let kind_label = kind.clone();
            let pool = self
                .companies
                .get(&caller.company_id)
                .cloned()
                .unwrap_or_else(|| self.holding.clone());
            let write_command = command.clone();
            let write_key = key.clone();
            let caller_envelope = caller_envelope.clone();
            let rows = PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let caller_envelope = caller_envelope.clone();
                    let write_command = write_command.clone();
                    let write_key = write_key.clone();
                    let caller = caller.clone();
                    let actor = actor.clone();
                    let kind = kind.clone();
                    Box::pin(async move {
                        let outcome = {
                            let mut repository = PgNativeCommandRepository::new(connection, &actor);
                            execute_native_command(&write_command, &write_key, &actor, &mut repository)
                                .await
                                .map_err(PgTransactionError::Business)?
                        };
                        match &caller_envelope {
                            Some(receipt) => {
                                ledger_envelope(connection, &caller, receipt, &write_key, now, outcome.rows).await?;
                            }
                            None => {
                                ledger(connection, &caller, &kind, &write_key, &write_command.values, now, outcome.rows).await?;
                            }
                        }
                        Ok(outcome.rows)
                    })
                })
                .await
                .map_err(business)?;
            Ok(json!({"data": {"kind": kind_label, "rows": rows}, "context": {"companyId": company_label}}))
        })
    }
}

/// Browser/Waiter-facing native command router bound to this backend. Lead mounts the result.
pub fn inventory_wave2_native_router(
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
pub fn inventory_wave2_company_router(
    companies: Vec<String>,
    backend: Arc<dyn NativeCommandHttpBackend>,
) -> Result<Router, BusinessError> {
    native_company_command_router(companies, backend)
}
