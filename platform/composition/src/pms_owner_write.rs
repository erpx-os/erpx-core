//! Composition backend for the wf1a2 native PMS owner-write routes.
//!
//! Self-contained: the lead mounts `pms_owner_write_router` /
//! `pms_owner_write_company_router` alongside the other PMS routes. The owner
//! crate owns every SQL statement and the receipt/audit/outbox; this module
//! only resolves the current Company/authority and opens the caller-owned
//! serializable unit. It does not edit the shared composition files.
use erpx_pms_server::public::pms_owner_write::{
    PmsOwnerWriteActor, PmsOwnerWriteBackend, PmsOwnerWriteFuture as OwnerFuture,
    PmsOwnerWriteRequest, PmsOwnerWriteTarget, PgPmsOwnerWrite, execute_owner_write,
    pms_owner_write_company_router, pms_owner_write_router,
};
use erpx_pms_server::public::pms_command::{
    PmsCommandBackend, PmsCommandHttpFuture, PmsCommandRequest, PmsCommandTarget, PgPmsCommandLedger,
    commit_pms_command, pms_command_router,
};
use erpx_platform_runtime_server::public::http_support::Router;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use serde_json::Value;
use sqlx::PgConnection;
use std::{collections::BTreeMap, sync::Arc};

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_OWNER_WRITE_UNAVAILABLE",
        "The native hotel service is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// Execute one owner write inside an already-opened serializable unit.
pub async fn execute_on_unit(
    connection: &mut PgConnection,
    actor: &PmsOwnerWriteActor,
    kind: &str,
    values: Vec<Value>,
    now: i64,
    key: &str,
) -> Result<Value, BusinessError> {
    let mut repository = PgPmsOwnerWrite::new(connection, actor);
    execute_owner_write(actor, kind, values, now, key, &mut repository)
        .await
        .map_err(business)
}

/// Executor owned by composition: receives a resolved Company/actor and runs
/// the owner-selected statement inside the serializable unit.
pub struct PmsOwnerWriteCall<'a> {
    pub company_id: &'a str,
    pub user_id: &'a str,
    pub assignment_id: &'a str,
    pub authority_json: &'a str,
    pub kind: &'a str,
    pub values: &'a [Value],
    pub now: i64,
    pub key: &'a str,
}

pub trait PmsOwnerWriteExecutor: Send + Sync {
    fn execute<'a>(&'a self, call: &'a PmsOwnerWriteCall<'a>) -> OwnerFuture<'a, Value>;
}

pub struct PmsOwnerWriteBackendAdapter {
    executor: Arc<dyn PmsOwnerWriteExecutor>,
}

impl PmsOwnerWriteBackendAdapter {
    pub fn new(executor: Arc<dyn PmsOwnerWriteExecutor>) -> Self {
        Self { executor }
    }
}

impl PmsOwnerWriteBackend for PmsOwnerWriteBackendAdapter {
    fn execute<'a>(&'a self, request: PmsOwnerWriteRequest<'a>) -> OwnerFuture<'a, Value> {
        Box::pin(async move {
            self.executor
                .execute(&PmsOwnerWriteCall {
                    company_id: request.company_id,
                    user_id: request.user_id,
                    assignment_id: request.assignment_id,
                    authority_json: request.authority_json,
                    kind: request.kind,
                    values: request.values,
                    now: request.now,
                    key: request.key,
                })
                .await
        })
    }
}

fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "PMS_OWNER_WRITE_INVALID",
        "Review the hotel write request.",
    )
}

pub struct PmsOwnerWriteCompanyExecutor {
    companies: BTreeMap<String, DatabasePool>,
}

impl PmsOwnerWriteCompanyExecutor {
    pub fn new(companies: BTreeMap<String, DatabasePool>) -> Self {
        Self { companies }
    }
}

impl PmsOwnerWriteExecutor for PmsOwnerWriteCompanyExecutor {
    fn execute<'a>(&'a self, call: &'a PmsOwnerWriteCall<'a>) -> OwnerFuture<'a, Value> {
        Box::pin(async move {
            if CompanyId::new(call.company_id).is_err() || call.user_id.is_empty() {
                return Err(invalid());
            }
            let pool = self
                .companies
                .get(call.company_id)
                .cloned()
                .ok_or_else(unavailable)?;
            let actor = PmsOwnerWriteActor {
                user_id: call.user_id.to_owned(),
                assignment_id: call.assignment_id.to_owned(),
                company_id: call.company_id.to_owned(),
                authority_json: call.authority_json.to_owned(),
            };
            let kind = call.kind.to_owned();
            let values = call.values.to_vec();
            let key = call.key.to_owned();
            let now = call.now;
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let actor = actor.clone();
                    let kind = kind.clone();
                    let values = values.clone();
                    let key = key.clone();
                    Box::pin(async move {
                        execute_on_unit(connection, &actor, &kind, values, now, &key)
                            .await
                            .map_err(PgTransactionError::Business)
                    })
                })
                .await
                .map_err(business)
        })
    }
}

pub fn targets_router(
    targets: Vec<(String, String, String, Arc<dyn PmsOwnerWriteExecutor>)>,
) -> Result<Router, BusinessError> {
    let targets = targets
        .into_iter()
        .map(|(host, holding_slug, origin, executor)| PmsOwnerWriteTarget {
            host,
            holding_slug,
            origin,
            backend: Arc::new(PmsOwnerWriteBackendAdapter::new(executor)),
        })
        .collect();
    pms_owner_write_router(targets)
}

/// Browser-facing router with exact registered Holding host/origin targets.
pub fn browser_router(
    executor: Arc<dyn PmsOwnerWriteExecutor>,
    targets: Vec<(String, String, String)>,
) -> Result<Router, BusinessError> {
    let backend: Arc<dyn PmsOwnerWriteBackend> = Arc::new(PmsOwnerWriteBackendAdapter::new(executor));
    let targets = targets
        .into_iter()
        .map(|(host, holding_slug, origin)| PmsOwnerWriteTarget {
            host,
            holding_slug,
            origin,
            backend: backend.clone(),
        })
        .collect();
    pms_owner_write_router(targets)
}

/// Company-keyed system router for workers without a browser WorkContext.
pub fn company_router(
    executor: Arc<dyn PmsOwnerWriteExecutor>,
    companies: Vec<String>,
) -> Result<Router, BusinessError> {
    let backend: Arc<dyn PmsOwnerWriteBackend> = Arc::new(PmsOwnerWriteBackendAdapter::new(executor));
    let pairs = companies
        .into_iter()
        .map(|company| (company, backend.clone()))
        .collect();
    pms_owner_write_company_router(pairs)
}

/// Composition backend for the PMS workflow-compatible command ledger. The
/// business writes already executed through the native owner-write route; this
/// opens one serializable Holding unit for the caller receipt/audit/outbox.
pub struct PmsCommandLedgerBackend {
    pool: DatabasePool,
}

impl PmsCommandLedgerBackend {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl PmsCommandBackend for PmsCommandLedgerBackend {
    fn commit<'a>(&'a self, request: PmsCommandRequest<'a>) -> PmsCommandHttpFuture<'a, Value> {
        Box::pin(async move {
            let command = request.command.clone();
            let pool = self.pool.clone();
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let command = command.clone();
                    Box::pin(async move {
                        let mut repository = PgPmsCommandLedger::new(connection);
                        commit_pms_command(&command, &mut repository).await
                    })
                })
                .await
                .map_err(business)
        })
    }
}

/// Browser-facing command-ledger router with exact Holding host/origin targets.
pub fn command_router(
    targets: Vec<(String, String, String, DatabasePool)>,
) -> Result<Router, BusinessError> {
    pms_command_router(
        targets
            .into_iter()
            .map(|(host, holding_slug, origin, pool)| PmsCommandTarget {
                host,
                holding_slug,
                origin,
                backend: Arc::new(PmsCommandLedgerBackend::new(pool)),
            })
            .collect(),
    )
}
