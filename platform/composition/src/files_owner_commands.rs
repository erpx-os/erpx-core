//! Composition backend for the wf1a3 Files wave-1b native command router.
//!
//! Self-contained: it does not edit shared composition files. The lead adds
//! `mod files_wave1b;` and mounts `files_command_router` with exact registered
//! Holding targets. The owner crate owns all SQL and executes writes in Rust.
use erpx_files_server::public::files_wave1b::{
    ActorContext, CommandEnvelope, CommandResult, ExecuteCall, FilesCommandInput,
    PostgresFilesCommandPort, envelope, plan, validate, validate_for_actor,
};
use erpx_files_server::public::files_plan_execute::{
    FilesPlanExecuteFuture, FilesPlanExecutePort, FilesPlanExecuteRequest, PgFilesPlanExecutor,
};
use erpx_files_server::public::files_wave1b_http::{
    FilesCommandBackend, FilesCommandFuture, FilesCommandRequest, FilesCommandTarget,
    files_command_router_with_plan_executor,
};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName, Router, header};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use serde_json::json;
use sqlx::PgConnection;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");

fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "FILES_WAVE1B_REQUEST_INVALID",
        "Review the Files command request.",
    )
}

fn unique_header(headers: &HeaderMap, name: header::HeaderName) -> Result<String, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values
        .next()
        .and_then(|value| value.to_str().ok())
        .ok_or_else(invalid)?
        .to_owned();
    if values.next().is_some() {
        return Err(invalid());
    }
    Ok(first)
}

/// Resolve and validate the current Company from the native bridge header.
/// Fail-closed for missing/ambiguous context.
pub fn browser_company(headers: &HeaderMap) -> Result<String, BusinessError> {
    let company = unique_header(headers, header::HeaderName::from_static("x-erpx-context-company"))?;
    if company.is_empty() || company.len() > 200 {
        return Err(invalid());
    }
    Ok(company)
}

/// Caller identity carried by the native bridge headers.
#[derive(Clone, Debug)]
struct Caller {
    user_id: String,
    assignment_id: String,
}

fn one(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid()).map(str::to_owned))
        .transpose()
}

fn caller(headers: &HeaderMap) -> Result<Caller, BusinessError> {
    Ok(Caller {
        user_id: one(headers, CONTEXT_USER)?.unwrap_or_default(),
        assignment_id: one(headers, CONTEXT_ASSIGNMENT)?.unwrap_or_else(|| "system".to_owned()),
    })
}

/// Write the caller's workflow-compatible receipt/audit/outbox for one
/// already-executed Files command, under the caller Idempotency-Key.
async fn ledger_envelope(
    connection: &mut PgConnection,
    caller: &Caller,
    receipt: &CommandEnvelope,
    key: &str,
    now: i64,
    rows: u64,
) -> Result<(), Error> {
    let authority =
        serde_json::to_string(&receipt.authority).map_err(|_| invalid())?;
    let result = serde_json::to_string(&receipt.result).map_err(|_| invalid())?;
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
    .bind(format!("files-native-audit-{key}"))
    .bind(key)
    .bind(&caller.user_id)
    .bind(&caller.assignment_id)
    .bind(&record_type)
    .bind(&receipt.operation)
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
    .bind(format!("files-native-outbox-{key}"))
    .bind(key)
    .bind(&receipt.operation)
    .bind(&record_type)
    .bind(&receipt.record_id)
    .bind(version)
    .bind(json!({"rows": rows}).to_string())
    .bind(now)
    .execute(&mut *connection)
    .await?;
    Ok(())
}

/// Executor owned by composition: opens the caller-owned serializable Holding
/// unit and invokes the owner adapter inside it.
pub trait FilesCommandExecutor: Send + Sync {
    fn execute<'a>(
        &'a self,
        company_id: &'a str,
        headers: &'a HeaderMap,
        key: &'a str,
        input: &'a FilesCommandInput,
    ) -> FilesCommandFuture<'a>;
}

pub struct FilesCommandBackendImpl {
    executor: Arc<dyn FilesCommandExecutor>,
}

impl FilesCommandBackendImpl {
    pub fn new(executor: Arc<dyn FilesCommandExecutor>) -> Self {
        Self { executor }
    }

    pub fn target(
        self: Arc<Self>,
        host: String,
        holding_slug: String,
        origin: String,
    ) -> FilesCommandTarget {
        FilesCommandTarget { host, holding_slug, origin, backend: self }
    }
}

impl FilesCommandBackend for FilesCommandBackendImpl {
    fn plan<'a>(
        &'a self,
        request: FilesCommandRequest<'a>,
    ) -> erpx_files_server::public::files_wave1b_http::FilesCommandPlanFuture<'a> {
        Box::pin(async move {
            let company = browser_company(request.headers)?;
            let company = CompanyId::new(&company).map_err(|_| invalid())?;
            let caller = caller(request.headers)?;
            plan(
                &company,
                &caller.user_id,
                &caller.assignment_id,
                request.key.as_str(),
                request.input,
            )
        })
    }

    fn execute<'a>(&'a self, request: FilesCommandRequest<'a>) -> FilesCommandFuture<'a> {
        Box::pin(async move {
            let company = browser_company(request.headers)?;
            CompanyId::new(&company).map_err(|_| invalid())?;
            validate(request.input)?;
            self.executor
                .execute(&company, request.headers, request.key.as_str(), request.input)
                .await
        })
    }
}

/// Execute the validated owner write plus receipt/audit/outbox in the unit.
pub async fn execute_on_unit(
    connection: &mut PgConnection,
    actor: &ActorContext,
    key: &str,
    input: &FilesCommandInput,
) -> Result<CommandResult, BusinessError> {
    use erpx_files_server::public::files_wave1b::FilesCommandPort as _;
    validate_for_actor(input, actor)?;
    let mut port = PostgresFilesCommandPort;
    port.execute(
        Some(connection),
        actor,
        ExecuteCall {
            key,
            operation: &format!("files.command.{}", input.kind),
            kind: &input.kind,
            values: &input.values,
            now: input.now,
        },
    )
    .await
}

/// Build the exact registered-Holding router (lead supplies targets).
pub fn mounted_router(targets: Vec<FilesCommandTarget>) -> Result<Router, BusinessError> {
    mounted_router_with_plan_executor(targets, None)
}

pub fn mounted_router_with_plan_executor(
    targets: Vec<FilesCommandTarget>,
    plan_executor: Option<Arc<dyn FilesPlanExecutePort>>,
) -> Result<Router, BusinessError> {
    files_command_router_with_plan_executor(targets, plan_executor)
}

/// Pool-per-Company executor used by the private development assembly.
pub struct FilesCommandPools {
    pools: std::collections::BTreeMap<String, erpx_platform_runtime_server::public::postgres::DatabasePool>,
    /// Single-target fallback for system callers whose Company is not in the
    /// configured owner map.
    default: Option<erpx_platform_runtime_server::public::postgres::DatabasePool>,
}

impl FilesCommandPools {
    pub fn new(
        pools: std::collections::BTreeMap<String, erpx_platform_runtime_server::public::postgres::DatabasePool>,
    ) -> Self {
        Self { pools, default: None }
    }

    pub fn with_default(
        mut self,
        default: erpx_platform_runtime_server::public::postgres::DatabasePool,
    ) -> Self {
        self.default = Some(default);
        self
    }
}

impl FilesCommandExecutor for FilesCommandPools {
    fn execute<'a>(
        &'a self,
        company_id: &'a str,
        headers: &'a HeaderMap,
        key: &'a str,
        input: &'a FilesCommandInput,
    ) -> FilesCommandFuture<'a> {
        use erpx_platform_runtime_server::public::postgres::{
            PgTransactionError, PgUnitOfWork, TransactionOptions,
        };
        let pool = self
            .pools
            .get(company_id)
            .cloned()
            .or_else(|| self.default.clone());
        let company_id = company_id.to_owned();
        let input = FilesCommandInput {
            kind: input.kind.clone(),
            values: input.values.clone(),
            now: input.now,
            company_id: input.company_id.clone(),
            operation: input.operation.clone(),
            record_id: input.record_id.clone(),
            request_hash: input.request_hash.clone(),
            result: input.result.clone(),
            authority: input.authority.clone(),
        };
        let key = key.to_owned();
        let kind_label = input.kind.clone();
        let company_label = company_id.clone();
        let caller = caller(headers);
        let caller_envelope = if input.has_envelope() {
            envelope(&input).map(Some)
        } else {
            Ok(None)
        };
        Box::pin(async move {
            let caller = caller?;
            let caller_envelope = caller_envelope?;
            let pool = pool.ok_or_else(|| {
                BusinessError::new(
                    FailureKind::Unavailable,
                    "FILES_COMMAND_UNAVAILABLE",
                    "The native Files command port is unavailable.",
                )
            })?;
            let write_envelope = caller_envelope.clone();
            let outcome = PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let company_id = company_id.clone();
                    let input = input.clone();
                    let key = key.clone();
                    let caller = caller.clone();
                    let write_envelope = write_envelope.clone();
                    Box::pin(async move {
                        let actor = ActorContext::new(
                            CompanyId::new(&company_id)
                                .map_err(|_| PgTransactionError::Business(invalid()))?,
                            &caller.user_id,
                            &caller.assignment_id,
                        )
                        .map_err(PgTransactionError::Business)?;
                        let outcome = execute_on_unit(connection, &actor, &key, &input)
                            .await
                            .map_err(PgTransactionError::Business)?;
                        if let Some(receipt) = &write_envelope {
                            ledger_envelope(connection, &caller, receipt, &key, input.now, outcome.rows)
                                .await?;
                        }
                        Ok(outcome)
                    })
                })
                .await;
            match outcome {
                Ok(value) => Ok(value),
                Err(PgTransactionError::Business(error)) => {
                    eprintln!(
                        "FILES_COMMAND_BUSINESS_ERROR kind={} company={} code={}",
                        kind_label, company_label, error.code
                    );
                    Err(error)
                }
                Err(PgTransactionError::Persistence(error)) => {
                    eprintln!(
                        "FILES_COMMAND_PERSISTENCE kind={} company={} error={:?}",
                        kind_label, company_label, error
                    );
                    Err(BusinessError::new(
                        FailureKind::Unavailable,
                        "FILES_COMMAND_PERSISTENCE",
                        "The native Files command unit is unavailable.",
                    ))
                }
            }
        })
    }
}

impl FilesPlanExecutePort for FilesCommandPools {
    fn execute_plan<'a>(
        &'a self,
        request: FilesPlanExecuteRequest<'a>,
    ) -> FilesPlanExecuteFuture<'a> {
        Box::pin(async move {
            let company = browser_company(request.headers)?;
            let pool = self
                .pools
                .get(&company)
                .cloned()
                .or_else(|| self.default.clone())
                .ok_or_else(|| {
                    BusinessError::new(
                        FailureKind::Unavailable,
                        "FILES_COMMAND_UNAVAILABLE",
                        "The native Files command port is unavailable.",
                    )
                })?;
            let executor = PgFilesPlanExecutor::new(pool);
            executor.execute_plan(request).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::HeaderValue;

    fn headers(company: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        if let Some(company) = company {
            headers.insert(
                header::HeaderName::from_static("x-erpx-context-company"),
                HeaderValue::from_str(company).unwrap(),
            );
        }
        headers
    }

    async fn execute(pools: &FilesCommandPools, headers: &HeaderMap) -> BusinessError {
        let values = vec![serde_json::json!("company-1")];
        pools
            .execute_plan(FilesPlanExecuteRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers,
                kind: "RD_FILES_USED_STORAGE",
                sql: "SELECT COALESCE(sum(bytes),0)::bigint FROM attachment_storage_ledger WHERE company_id=? AND state IN ('reserved','stored')",
                values: &values,
            })
            .await
            .unwrap_err()
    }

    #[tokio::test]
    async fn plan_read_fails_closed_without_a_pool_for_the_company() {
        let pools = FilesCommandPools::new(std::collections::BTreeMap::new());
        let error = execute(&pools, &headers(Some("company-1"))).await;
        assert_eq!(error.code, "FILES_COMMAND_UNAVAILABLE");
        let error = execute(&pools, &headers(None)).await;
        assert_eq!(error.code, "FILES_WAVE1B_REQUEST_INVALID");
    }

    #[test]
    fn mounted_router_accepts_the_pool_plan_executor() {
        let pools = Arc::new(FilesCommandPools::new(
            std::collections::BTreeMap::new(),
        ));
        let targets = vec![FilesCommandTarget {
            host: "acme.example.test".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.example.test".to_owned(),
            backend: Arc::new(FilesCommandBackendImpl::new(pools.clone())),
        }];
        assert!(mounted_router_with_plan_executor(targets, Some(pools)).is_ok());
    }
}
