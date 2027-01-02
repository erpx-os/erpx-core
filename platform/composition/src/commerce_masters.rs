//! Composition binds for the native Commerce masters router
//! (`POST commerce/products|parties[/{id}]`): session (Holding work
//! authorizer, via the posting-prerequisites adapter, same D1 reuse as
//! `commerce_invoicing`), company posting-settings currency, and the
//! serializable owner unit behind the owner-local save services.
//!
//! Money-snapshot step (TS `saveMaster`): inside the same serializable
//! unit, after the `settings()` gate and the owner replay probe
//! (`application/commerce.ts:2010`), the `commerceMoney` snapshot
//! (`commerce_product_revision` / `commerce_party_revision`,
//! source `${record}:${version}`) prepares and persists via Finance
//! `prepare_money_snapshot` before the owner write — TS collects the
//! snapshot statement pre-write (`:2019` / `:2031`) and executes the
//! steps atomically in `executeCommand` (`:2055`). A replay returns
//! the previous result before any snapshot posts, so the retained
//! snapshot row (unique per source) never double-posts. Permission
//! and settings gates mirror TS order: schema parse, `allowed(...)`,
//! then the unit.
use erpx_commerce_server::public::commerce_masters::{
    SavePartyMaster, parse_party_master, parse_warehouse_master, party_master_probe,
    product_master_probe, save_party_master, save_product_master, save_warehouse_master,
};
use erpx_commerce_server::public::commerce_masters_http::{
    CommerceMastersHttpBackend, CommerceMastersHttpFuture, CommerceMastersHttpRequest,
    CommerceMastersHttpTarget, commerce_masters_http_router,
};
use erpx_finance_server::public::money_snapshot::{
    MoneySnapshotInput, RetainedMoneySnapshot, lock_money_snapshot_sources,
    prepare_money_snapshot,
};
use erpx_finance_server::public::native_r3_posting_prereq::PostingPrereqSessionPort;
use erpx_identity_access_server::public::AccountPolicy;
use erpx_identity_access_server::public::effective_authority::HoldingWorkAuthorizer;
use erpx_platform_runtime_server::public::http_support::Router;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, TimestampMillis,
};
use serde_json::Value;
use sqlx::{PgConnection, Row};
use std::sync::Arc;

type PgResult<T> = Result<T, PgTransactionError<BusinessError>>;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMMERCE_MASTER_UNAVAILABLE",
        "The Commerce master catalogue is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn permission_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

fn setup_required() -> PgTransactionError<BusinessError> {
    PgTransactionError::Business(BusinessError::new(
        FailureKind::Conflict,
        "COMMERCE_SETUP_REQUIRED",
        "Configure the company posting accounts before processing orders.",
    ))
}

fn command_key(request: &CommerceMastersHttpRequest<'_>) -> Result<String, BusinessError> {
    request
        .key
        .map(|key| key.as_str().to_owned())
        .ok_or_else(|| {
            BusinessError::invalid(
                "COMMAND_KEY_REQUIRED",
                "Use a valid Idempotency-Key for this action.",
            )
        })
}

/// TS `settings(write, actor)`: the Company posting currency; no row
/// fails closed with `COMMERCE_SETUP_REQUIRED`.
async fn settings_currency(connection: &mut PgConnection, company_id: &str) -> PgResult<String> {
    let row = sqlx::query("SELECT currency FROM commerce_settings WHERE company_id=$1")
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await?;
    match row {
        Some(row) => Ok(row.try_get::<String, _>("currency")?),
        None => Err(setup_required()),
    }
}

const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

struct FixedClock(TimestampMillis);

impl Clock for FixedClock {
    fn now(&self) -> TimestampMillis {
        self.0
    }
}

/// TS `new Date(clock.now()).toISOString().slice(0, 10)`: UTC date.
fn utc_date(ms: i64) -> String {
    let days = ms.div_euclid(86_400_000);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let y = y + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

struct MoneySnapshotRequest<'a> {
    company_id: &'a str,
    source_type: &'a str,
    source_id: &'a str,
    amount_kind: &'a str,
    transaction_date: &'a str,
    currency: &'a str,
    amount_units: i64,
    now: i64,
}

/// TS `commerceMoney`: safe-integer guard, then the Finance
/// `snapshotMoney` plan (scale 2) persisted in-unit.
async fn money_snapshot(
    connection: &mut PgConnection,
    request: &MoneySnapshotRequest<'_>,
) -> PgResult<RetainedMoneySnapshot> {
    if !(-MAX_SAFE_INTEGER..=MAX_SAFE_INTEGER).contains(&request.amount_units) {
        return Err(PgTransactionError::Business(BusinessError::invalid(
            "MONEY_OVERFLOW",
            "The commerce amount exceeds supported ledger precision.",
        )));
    }
    let company = CompanyId::new(request.company_id.to_owned())
        .map_err(|_| PgTransactionError::Business(unavailable()))?;
    lock_money_snapshot_sources(connection).await?;
    let prepared = prepare_money_snapshot(
        connection,
        &company,
        MoneySnapshotInput {
            source_type: request.source_type.to_owned(),
            source_id: request.source_id.to_owned(),
            amount_kind: request.amount_kind.to_owned(),
            transaction_date: request.transaction_date.to_owned(),
            currency: request.currency.to_owned(),
            currency_scale: Some(2),
            amount_units: request.amount_units,
        },
        &FixedClock(TimestampMillis::new(request.now)),
    )
    .await?;
    prepared.persist(connection).await
}

/// Commerce masters backend for one Holding pool.
pub(crate) struct CommerceMastersBackend {
    pool: DatabasePool,
    clock: Arc<dyn Clock + Send + Sync>,
    sessions: Arc<dyn PostingPrereqSessionPort>,
}

impl CommerceMastersBackend {
    pub(crate) fn new(
        pool: DatabasePool,
        clock: Arc<dyn Clock + Send + Sync>,
        sessions: Arc<dyn PostingPrereqSessionPort>,
    ) -> Self {
        Self {
            pool,
            clock,
            sessions,
        }
    }
}

impl CommerceMastersHttpBackend for CommerceMastersBackend {
    fn save_product<'a>(
        &'a self,
        request: CommerceMastersHttpRequest<'a>,
    ) -> CommerceMastersHttpFuture<'a, Value> {
        Box::pin(async move {
            let raw = request.body.cloned().unwrap_or(Value::Null);
            let key = command_key(&request)?;
            let session = self
                .sessions
                .resolve(request.host, request.holding_slug, request.headers)
                .await?;
            // TS: products require `allowed(actor, "stock")`.
            if !session.has_permission("inventory.prepare") {
                return Err(permission_required());
            }
            let company_id = session.actor.company_id.clone();
            let actor_id = session.actor.user_id.clone();
            let id = request.id.map(str::to_owned);
            let now = self.clock.now().get();
            PgUnitOfWork::new(self.pool.clone())
                .run::<Value, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let company_id = company_id.clone();
                    let actor_id = actor_id.clone();
                    let id = id.clone();
                    let raw = raw.clone();
                    let key = key.clone();
                    Box::pin(async move {
                        // TS `settings()` gate runs before the kind branch.
                        let currency = settings_currency(connection, &company_id).await?;
                        // TS replay probe (`commerce.ts:2010`) precedes the
                        // snapshot step (`:2019`): a replay posts no money.
                        let probe = product_master_probe(
                            connection,
                            &company_id,
                            &actor_id,
                            id.as_deref(),
                            &raw,
                            &key,
                        )
                        .await?;
                        if let Some(result) = probe.replay {
                            return Ok(result);
                        }
                        let retained = money_snapshot(
                            connection,
                            &MoneySnapshotRequest {
                                company_id: &company_id,
                                source_type: "commerce_product_revision",
                                source_id: &format!("{}:{}", probe.record, probe.version),
                                amount_kind: "unit_price",
                                transaction_date: &utc_date(now),
                                currency: &currency,
                                amount_units: probe.amount_minor,
                                now,
                            },
                        )
                        .await?;
                        let result = save_product_master(
                            connection,
                            &company_id,
                            &actor_id,
                            id.as_deref(),
                            &raw,
                            &key,
                            now,
                        )
                        .await?;
                        retained.require_current(connection).await?;
                        Ok(result)
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn save_party<'a>(
        &'a self,
        request: CommerceMastersHttpRequest<'a>,
    ) -> CommerceMastersHttpFuture<'a, Value> {
        Box::pin(async move {
            let raw = request.body.cloned().unwrap_or(Value::Null);
            // TS parses the schema before `allowed(actor, kind)`.
            let input = parse_party_master(&raw)?;
            let key = command_key(&request)?;
            let session = self
                .sessions
                .resolve(request.host, request.holding_slug, request.headers)
                .await?;
            // TS: supplier -> purchase, otherwise sales.
            let required = if input.kind == "supplier" {
                "commerce.purchase"
            } else {
                "commerce.sales"
            };
            if !session.has_permission(required) {
                return Err(permission_required());
            }
            let company_id = session.actor.company_id.clone();
            let actor_id = session.actor.user_id.clone();
            let id = request.id.map(str::to_owned);
            let now = self.clock.now().get();
            PgUnitOfWork::new(self.pool.clone())
                .run::<Value, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let company_id = company_id.clone();
                    let actor_id = actor_id.clone();
                    let id = id.clone();
                    let raw = raw.clone();
                    let key = key.clone();
                    Box::pin(async move {
                        let currency = settings_currency(connection, &company_id).await?;
                        // TS replay probe (`commerce.ts:2010`) precedes the
                        // snapshot step (`:2031`): a replay posts no money.
                        let probe = party_master_probe(
                            connection,
                            &company_id,
                            &actor_id,
                            id.as_deref(),
                            &raw,
                            &key,
                        )
                        .await?;
                        if let Some(result) = probe.replay {
                            return Ok(result);
                        }
                        let retained = money_snapshot(
                            connection,
                            &MoneySnapshotRequest {
                                company_id: &company_id,
                                source_type: "commerce_party_revision",
                                source_id: &format!("{}:{}", probe.record, probe.version),
                                amount_kind: "credit_limit",
                                transaction_date: &utc_date(now),
                                currency: &currency,
                                amount_units: probe.amount_minor,
                                now,
                            },
                        )
                        .await?;
                        let result = save_party_master(
                            connection,
                            SavePartyMaster {
                                company_id: &company_id,
                                actor_id: &actor_id,
                                currency: &currency,
                                id: id.as_deref(),
                                raw: &raw,
                                key: &key,
                                now,
                            },
                        )
                        .await?;
                        retained.require_current(connection).await?;
                        Ok(result)
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn save_warehouse<'a>(
        &'a self,
        request: CommerceMastersHttpRequest<'a>,
    ) -> CommerceMastersHttpFuture<'a, Value> {
        Box::pin(async move {
            let raw = request.body.cloned().unwrap_or(Value::Null);
            let key = command_key(&request)?;
            let session = self
                .sessions
                .resolve(request.host, request.holding_slug, request.headers)
                .await?;
            // TS: warehouses require `allowed(actor, "stock")`.
            if !session.has_permission("inventory.prepare") {
                return Err(permission_required());
            }
            let company_id = session.actor.company_id.clone();
            let actor_id = session.actor.user_id.clone();
            let actor_branch_id = session.actor.branch_id.clone();
            let id = request.id.map(str::to_owned);
            let now = self.clock.now().get();
            PgUnitOfWork::new(self.pool.clone())
                .run::<Value, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let company_id = company_id.clone();
                    let actor_id = actor_id.clone();
                    let actor_branch_id = actor_branch_id.clone();
                    let id = id.clone();
                    let raw = raw.clone();
                    let key = key.clone();
                    Box::pin(async move {
                        // TS `settings()` gate runs before the kind branch.
                        let _currency = settings_currency(connection, &company_id).await?;
                        // TS branch scope (`commerce.ts:2042`): the schema
                        // parse precedes the scope check, and the permission
                        // above precedes both.
                        let input = parse_warehouse_master(&raw)?;
                        if let Some(branch_id) = &actor_branch_id
                            && branch_id != &input.branch_id {
                                return Err(PgTransactionError::Business(BusinessError::new(
                                    FailureKind::Forbidden,
                                    "SCOPE_FORBIDDEN",
                                    "Choose your assigned branch.",
                                )));
                            }
                        // Warehouses have no money snapshot; replay is
                        // handled inside `save_warehouse_master`.
                        save_warehouse_master(
                            connection,
                            &company_id,
                            &actor_id,
                            id.as_deref(),
                            &raw,
                            &key,
                            now,
                        )
                        .await
                    })
                })
                .await
                .map_err(business)
        })
    }
}

pub(crate) fn commerce_masters_backend(
    pool: DatabasePool,
    clock: Arc<dyn Clock + Send + Sync>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    policy: Arc<AccountPolicy>,
) -> Arc<CommerceMastersBackend> {
    Arc::new(CommerceMastersBackend::new(
        pool,
        clock,
        // D1: reuse the finance prerequisites session bind as-is.
        Arc::new(crate::posting_prereq_bind::PostingPrereqSessionAdapter::new(authorizer, policy)),
    ))
}

pub fn commerce_masters_composed_router(
    host: impl Into<String>,
    holding_slug: impl Into<String>,
    origin: impl Into<String>,
    pool: DatabasePool,
    clock: Arc<dyn Clock + Send + Sync>,
    authorizer: Arc<HoldingWorkAuthorizer>,
    policy: Arc<AccountPolicy>,
) -> Result<Router, BusinessError> {
    commerce_masters_http_router(vec![CommerceMastersHttpTarget {
        host: host.into(),
        holding_slug: holding_slug.into(),
        origin: origin.into(),
        backend: commerce_masters_backend(pool, clock, authorizer, policy),
    }])
}
