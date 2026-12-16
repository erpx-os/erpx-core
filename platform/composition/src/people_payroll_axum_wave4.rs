//! Composition for the native people-payroll command HTTP routes (Wave 4).
//!
//! Self-contained and intentionally does not edit the shared composition files;
//! the lead mounts the routers built here alongside the other native routes.
//! The owner crate (`erpx-server-people-payroll`) owns the domain, use case, the
//! only SQL adapter and the axum ingress. This module resolves the current
//! Company/actor from the private caller's bounded context headers, opens the
//! caller-owned Holding unit for the write and the Control unit for the
//! receipt/audit/outbox ledger. No SQL for business rows and no authority
//! minting lives here.
use erpx_people_payroll_server::public::native_command::{
    NativeCommand, PgNativeCommandRepository, execute_native_command, guard_statement, lock_statement,
};
use erpx_people_payroll_server::public::native_command_http::{
    NativeCommandHttpBackend, NativeCommandHttpFuture, NativeCommandHttpRequest,
    NativeCommandHttpResponse, NativeCommandHttpTarget, native_command_company_router,
    native_command_router,
};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName, Router};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, CompanyId, FailureKind};
use serde_json::json;
use sqlx::PgConnection;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

const COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const REVISION: HeaderName = HeaderName::from_static("x-erpx-context-revision");
const ASSIGNMENT_VERSION: HeaderName = HeaderName::from_static("x-erpx-context-assignment-version");

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_NATIVE_UNAVAILABLE",
        "The native people-payroll service is unavailable.",
    )
}

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn unique(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values
        .next()
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    if values.next().is_some() {
        return Err(erpx_people_payroll_server::public::native_command::invalid());
    }
    Ok(first)
}

/// Bounded current-caller context. The private gateway maps the Account session
/// into these headers; a missing or ambiguous value fails closed.
#[derive(Clone, Debug)]
struct Caller {
    company_id: String,
    user_id: String,
    assignment_id: String,
    revision: String,
    assignment_version: String,
}

fn caller(headers: &HeaderMap) -> Result<Caller, BusinessError> {
    let company_id = unique(headers, COMPANY.clone())?
        .ok_or_else(erpx_people_payroll_server::public::native_command::context_invalid)?;
    CompanyId::new(company_id.clone())
        .map_err(|_| erpx_people_payroll_server::public::native_command::context_invalid())?;
    let user_id = unique(headers, USER.clone())?.unwrap_or_default();
    let assignment_id = unique(headers, ASSIGNMENT.clone())?.unwrap_or_default();
    let revision = unique(headers, REVISION.clone())?.unwrap_or_default();
    let assignment_version = unique(headers, ASSIGNMENT_VERSION.clone())?.unwrap_or_default();
    for value in [&user_id, &assignment_id, &revision, &assignment_version] {
        if value.len() > 200 {
            return Err(erpx_people_payroll_server::public::native_command::invalid());
        }
    }
    Ok(Caller {
        company_id,
        user_id,
        assignment_id,
        revision,
        assignment_version,
    })
}

/// Composition-owned backend. `holding` owns the people-payroll rows; `control`
/// owns the command receipt, audit and outbox retention.
pub struct PeoplePayrollNativeBackend<C> {
    holding: DatabasePool,
    control: DatabasePool,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> PeoplePayrollNativeBackend<C> {
    pub fn new(holding: DatabasePool, control: DatabasePool, clock: Arc<C>) -> Self {
        Self {
            holding,
            control,
            clock,
        }
    }
}

/// Receipt/audit/outbox committed in the caller's Control unit. The owner write
/// has already committed in the Holding unit; the command key correlates them.
#[derive(Clone)]
struct Receipt {
    operation: String,
    record_id: String,
    request_hash: String,
    result_json: String,
    authority_json: String,
    record_version: i64,
    record_type: String,
}

impl Receipt {
    fn from_command(caller: &Caller, command: &NativeCommand, key: &str, rows: u64) -> Self {
        let operation = command
            .operation
            .clone()
            .unwrap_or_else(|| command.kind.clone());
        let record_id = command
            .record_id
            .clone()
            .unwrap_or_else(|| command.kind.clone());
        let request_hash = command
            .request_hash
            .clone()
            .unwrap_or_else(|| key.to_owned());
        let result = command
            .result
            .clone()
            .unwrap_or_else(|| json!({"kind": command.kind, "rows": rows}));
        let authority = command.authority.clone().unwrap_or_else(|| {
            json!({
                "companyId": caller.company_id,
                "assignmentId": caller.assignment_id,
                "revision": caller.revision,
                "assignmentVersion": caller.assignment_version,
            })
        });
        let record_version = result
            .get("version")
            .and_then(serde_json::Value::as_i64)
            .filter(|value| *value >= 1)
            .unwrap_or(1);
        let record_type = operation
            .split('.')
            .next()
            .unwrap_or(operation.as_str())
            .to_owned();
        Self {
            operation,
            record_id,
            request_hash,
            result_json: result.to_string(),
            authority_json: authority.to_string(),
            record_version,
            record_type,
        }
    }
}

/// Receipt/audit/outbox committed in the caller's Control unit. The owner write
/// has already committed in the Holding unit; the command key correlates them.
async fn ledger(
    connection: &mut PgConnection,
    caller: &Caller,
    key: &str,
    now: i64,
    receipt: &Receipt,
) -> Result<(), Error> {
    let stored = sqlx::query_scalar::<_, String>(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO UPDATE SET command_id=excluded.command_id RETURNING request_hash",
    )
    .bind(key)
    .bind(&receipt.operation)
    .bind(caller.user_id.as_str())
    .bind(&receipt.request_hash)
    .bind(&receipt.record_id)
    .bind(&receipt.result_json)
    .bind(now)
    .bind(&receipt.authority_json)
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
         VALUES($1,$2,$3,$4,$9,$5,$6,$7,$9,$8,(SELECT authority_json FROM command_receipts WHERE command_id=$2))",
    )
    .bind(format!("pp-native-audit-{key}"))
    .bind(key)
    .bind(caller.user_id.as_str())
    .bind(caller.assignment_id.as_str())
    .bind(&receipt.record_type)
    .bind(&receipt.record_id)
    .bind(receipt.record_version)
    .bind(now)
    .bind(&receipt.operation)
    .execute(&mut *connection)
    .await?;

    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
    )
    .bind(format!("pp-native-outbox-{key}"))
    .bind(key)
    .bind(&receipt.operation)
    .bind(&receipt.record_type)
    .bind(&receipt.record_id)
    .bind(receipt.record_version)
    .bind(&receipt.result_json)
    .bind(now)
    .execute(&mut *connection)
    .await?;
    Ok(())
}

/// Fixed ledger plan for caller-unit execution. Same SQL as `ledger`, with
/// positional `?` values in placeholder order.
fn ledger_plan(caller: &Caller, key: &str, now: i64, receipt: &Receipt) -> Vec<serde_json::Value> {
    vec![
        json!({
            "sql": "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) \
        VALUES(? ,? ,? ,? ,? ,? ,? ,?) ON CONFLICT(command_id) DO NOTHING",
            "values": [
                key,
                receipt.operation,
                caller.user_id,
                receipt.request_hash,
                receipt.record_id,
                receipt.result_json,
                now,
                receipt.authority_json,
            ],
        }),
        json!({
            "sql": "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) \
        VALUES(? ,? ,? ,? ,? ,? ,? ,? ,? ,? ,(SELECT authority_json FROM command_receipts WHERE command_id=?))",
            "values": [
                format!("pp-native-audit-{key}"),
                key,
                caller.user_id,
                caller.assignment_id,
                receipt.operation,
                receipt.record_type,
                receipt.record_id,
                receipt.record_version,
                receipt.operation,
                now,
                key,
            ],
        }),
        json!({
            "sql": "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) \
        VALUES(? ,? ,? ,? ,? ,? ,? ,?)",
            "values": [
                format!("pp-native-outbox-{key}"),
                key,
                receipt.operation,
                receipt.record_type,
                receipt.record_id,
                receipt.record_version,
                receipt.result_json,
                now,
            ],
        }),
    ]
}

impl<C: Clock + Send + Sync + 'static> NativeCommandHttpBackend for PeoplePayrollNativeBackend<C> {
    fn plan_lock<'a>(&'a self, request: NativeCommandHttpRequest<'a>) -> NativeCommandHttpFuture<'a> {
        Box::pin(async move {
            let command = request.command;
            let lock = lock_statement(&command.kind).ok_or_else(|| {
                BusinessError::invalid(
                    "PEOPLE_PAYROLL_NATIVE_LOCK_PLAN_INVALID",
                    "Use one registered lock plan.",
                )
            })?;
            if command.values.len() != lock.bind_count {
                return Err(BusinessError::invalid(
                    "PEOPLE_PAYROLL_NATIVE_LOCK_PLAN_INVALID",
                    "Use one registered lock plan.",
                ));
            }
            Ok(NativeCommandHttpResponse {
                data: json!({"sql": lock.sql, "values": command.values}),
                context: json!({}),
            })
        })
    }

    fn plan_guard<'a>(&'a self, request: NativeCommandHttpRequest<'a>) -> NativeCommandHttpFuture<'a> {
        Box::pin(async move {
            let caller = caller(request.headers)?;
            let command = request.command;
            let guard = guard_statement(&command.kind).ok_or_else(|| {
                BusinessError::invalid(
                    "PEOPLE_PAYROLL_NATIVE_GUARD_PLAN_INVALID",
                    "Use one registered guard plan.",
                )
            })?;
            let step = command.operation.as_deref().ok_or_else(|| {
                BusinessError::invalid(
                    "PEOPLE_PAYROLL_NATIVE_GUARD_PLAN_INVALID",
                    "Use one registered guard plan.",
                )
            })?;
            if command.values.len() != guard.bind_count {
                return Err(BusinessError::invalid(
                    "PEOPLE_PAYROLL_NATIVE_GUARD_PLAN_INVALID",
                    "Use one registered guard plan.",
                ));
            }
            let sql = format!(
                "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN ({}) THEN 1 ELSE 0 END)",
                guard.condition
            );
            let mut values = vec![json!(request.key), json!(step)];
            values.extend(command.values.iter().cloned());
            Ok(NativeCommandHttpResponse {
                data: json!({"sql": sql, "values": values}),
                context: json!({"companyId": caller.company_id}),
            })
        })
    }

    fn plan_ledger<'a>(
        &'a self,
        request: NativeCommandHttpRequest<'a>,
    ) -> NativeCommandHttpFuture<'a> {
        Box::pin(async move {
            let caller = caller(request.headers)?;
            let command = request.command;
            if command.kind != "pp_command_receipt" {
                return Err(BusinessError::invalid(
                    "PEOPLE_PAYROLL_NATIVE_LEDGER_PLAN_INVALID",
                    "Use one receipt ledger plan.",
                ));
            }
            let key = request.key.as_str();
            let now = if command.now > 0 {
                command.now
            } else {
                self.clock.now().get()
            };
            let receipt = Receipt::from_command(&caller, command, key, 0);
            Ok(NativeCommandHttpResponse {
                data: json!({"statements": ledger_plan(&caller, key, now, &receipt)}),
                context: json!({"companyId": caller.company_id}),
            })
        })
    }

    fn execute<'a>(&'a self, request: NativeCommandHttpRequest<'a>) -> NativeCommandHttpFuture<'a> {
        Box::pin(async move {
            let caller = caller(request.headers)?;
            let command = request.command.clone();
            let key = request.key.as_str().to_owned();
            let kind = command.kind.clone();
            let now = if command.now > 0 {
                command.now
            } else {
                self.clock.now().get()
            };
            let holding = self.holding.clone();

            // Distinct clones so the write closure cannot move values that the
            // ledger phase still needs.
            let write_command = command.clone();
            let write_key = key.clone();
            let rows = PgUnitOfWork::new(holding)
                .run_once::<u64, BusinessError, _>(
                    TransactionOptions::default(),
                    move |connection| {
                        let write_command = write_command.clone();
                        let write_key = write_key.clone();
                        Box::pin(async move {
                            let mut repository = PgNativeCommandRepository::new(connection);
                            let outcome =
                                execute_native_command(&write_command, &write_key, &mut repository)
                                    .await?;
                            Ok(outcome.rows)
                        })
                    },
                )
                .await
                .map_err(business)?;

            let receipt = Receipt::from_command(&caller, &command, &key, rows);
            let response = serde_json::from_str(&receipt.result_json)
                .unwrap_or_else(|_| json!({"kind": kind, "rows": rows}));
            let ledger_pool = self.holding.clone();
            let ledger_caller = caller.clone();
            let ledger_key = key.clone();
            PgUnitOfWork::new(ledger_pool)
                .run_once::<(), BusinessError, _>(
                    TransactionOptions::default(),
                    move |connection| {
                        let ledger_caller = ledger_caller.clone();
                        let ledger_receipt = receipt.clone();
                        let ledger_key = ledger_key.clone();
                        Box::pin(async move {
                            ledger(
                                connection,
                                &ledger_caller,
                                &ledger_key,
                                now,
                                &ledger_receipt,
                            )
                            .await
                        })
                    },
                )
                .await
                .map_err(business)?;

            Ok(NativeCommandHttpResponse {
                data: response,
                context: json!({"companyId": caller.company_id}),
            })
        })
    }
}

/// Build the browser-facing router bound to a backend. Lead mounts the result.
pub fn people_payroll_native_router(
    host: impl Into<String>,
    holding_slug: impl Into<String>,
    origin: impl Into<String>,
    backend: Arc<dyn NativeCommandHttpBackend>,
) -> Result<Router, BusinessError> {
    native_command_router(vec![NativeCommandHttpTarget {
        host: host.into(),
        holding_slug: holding_slug.into(),
        origin: origin.into(),
        backend,
    }])
}

/// Build one Holding-target router for every registered Holding. A single
/// router is required: merging one per Holding duplicates the axum path pattern.
pub fn people_payroll_native_router_for_targets(
    targets: Vec<(String, String, String, Arc<dyn NativeCommandHttpBackend>)>,
) -> Result<Router, BusinessError> {
    native_command_router(
        targets
            .into_iter()
            .map(
                |(host, holding_slug, origin, backend)| NativeCommandHttpTarget {
                    host,
                    holding_slug,
                    origin,
                    backend,
                },
            )
            .collect(),
    )
}

/// Build the private Company-keyed system router bound to a backend.
pub fn people_payroll_native_company_router(
    companies: Vec<String>,
    backend: Arc<dyn NativeCommandHttpBackend>,
) -> Result<Router, BusinessError> {
    let pairs = companies
        .into_iter()
        .map(|company| (company, backend.clone()))
        .collect();
    native_command_company_router(pairs)
}
