//! Owner-local `CommerceReturnsHttpBackend`: the retained TS
//! `requestCommerceReturn` / `decideCommerceReturn` /
//! `completeCommerceReturn` steps (`application/commerce.ts`) behind the
//! returns HTTP trait, delegating Commerce-owned state to
//! `crate::adapters::commerce_returns` on one serializable unit.
//!
//! The router owns only transport facts. This backend owns the remaining
//! TS steps behind three composition ports, each fail-closed by default:
//! - session: resolve the WorkContext actor (company/branch/department
//!   scope plus `commerce.sales` / `commerce.purchase` / `commerce.approve`
//!   / `finance.approve` permission facts). No actor -> 401.
//! - journals (approve only): the Finance stock/credit journal ids the TS
//!   approve path posts in the same unit, prepared by the port on the
//!   unit's own connection after the replay probe and approver guard.
//!   No credit journal -> unavailable. Stock/lot moves and Quality holds
//!   for an approved return also remain composition effects in the mount
//!   unit (see the service doc).
//! - invoice (complete only): the carried base credit and invoice
//!   outstanding amounts the TS completion reads from the posted credit
//!   journal and invoice, read by the port on the unit's own connection
//!   after the replay probe and finance guard. No facts ->
//!   unavailable; a negative or mismatching carry fails with the TS
//!   `RETURN_CARRYING_RECONCILIATION_REQUIRED` conflict.
//!
//! Kind permission (`sales`/`purchase`), independent-approver
//! (`commerce.approve` + different person) and independent finance review
//! (`finance.approve` + different person) are rechecked here against the
//! locked return/fulfillment row inside the transaction, mirroring the TS
//! `allowed(...)` / `samePerson(...)` guards. Attachment bindings,
//! purchased-capability admission and production module enablement remain
//! composition responsibilities in the mount unit.
//!
//! Binding map for the lead mount:
//! - `session`: `requireWorkContext(holdingSlug)` + permission facts.
//! - `journals`: prepare the return stock/credit journals on the passed
//!   connection inside the same serializable unit and return their ids
//!   with the proportional base credit and any goods-FX journal id,
//!   which the retained service binds on the return row. The runner
//!   probes the command receipt first, so an exact replay never
//!   re-posts journals.
//! - `invoice`: read the credit-journal control carry and invoice
//!   outstanding/base-outstanding for the return's invoice on the passed
//!   connection inside the same unit.
//! - pool: the Holding write pool; [`PgCommerceReturnsTx`] runs the
//!   retained `request_return` / `decide_return` / `complete_return`
//!   services on one serializable unit per operation.
use crate::adapters::commerce_returns::{
    CompleteReturn, DecideReturn, complete_return, decide_return, request_return,
};
use crate::adapters::commerce_returns_http::{
    CommerceReturnsHttpBackend, CommerceReturnsHttpFuture, CommerceReturnsHttpRequest,
};
use crate::domain::commerce_returns::{
    APPROVE_OPERATION, COMPLETE_OPERATION, REJECT_OPERATION, REQUEST_OPERATION,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::PgConnection;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

pub type CommerceReturnsBackendFuture<'a, T> =
    std::pin::Pin<Box<dyn std::future::Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub fn session_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "COMMERCE_RETURN_SESSION_REQUIRED",
        "Use a current Commerce work session.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMMERCE_RETURN_UNAVAILABLE",
        "The Commerce return service is unavailable.",
    )
}

fn forbidden(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, code, message)
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
}

/// Resolved WorkContext facts for one return command. Composition builds
/// this from the session; the backend never mints it. `holding_id` and
/// `assignment_id` are carried verbatim so the composition journal port
/// can build a Finance actor (`user_id`/`holding_id`/`company_id`/
/// `assignment_id`) without re-resolving the session.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommerceReturnsActor {
    pub user_id: String,
    /// Aliases of the same person (TS `samePerson` compares the actor's
    /// person ids against `requested_by`).
    pub person_user_ids: Vec<String>,
    pub company_id: String,
    pub holding_id: String,
    pub assignment_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub sales: bool,
    pub purchase: bool,
    pub approve: bool,
    pub finance_approve: bool,
}

impl CommerceReturnsActor {
    fn same_person(&self, user_id: &str) -> bool {
        self.user_id == user_id || self.person_user_ids.iter().any(|id| id == user_id)
    }
}

fn valid_id(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 200 && !value.chars().any(char::is_control)
}

fn valid_actor(actor: &CommerceReturnsActor) -> bool {
    valid_id(&actor.user_id)
        && valid_id(&actor.company_id)
        && valid_id(&actor.holding_id)
        && valid_id(&actor.assignment_id)
}

/// Session port: TS `requireWorkContext` + permission facts. The default
/// fails closed.
pub trait CommerceReturnsSessionPort: Send + Sync {
    fn resolve<'a>(
        &'a self,
        _request: CommerceReturnsHttpRequest<'a>,
    ) -> CommerceReturnsBackendFuture<'a, CommerceReturnsActor> {
        Box::pin(async { Err(session_required()) })
    }
}

/// Fail-closed session port: the trait default, verbatim.
#[derive(Clone, Copy, Debug, Default)]
pub struct DenyCommerceReturnsSession;

impl CommerceReturnsSessionPort for DenyCommerceReturnsSession {}

/// Journals posted by the approve port for the TS approve path.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CommerceReturnsApprovedJournals {
    pub stock_journal_id: Option<String>,
    pub credit_journal_id: Option<String>,
    /// Proportional base credit (TS `credit.baseCreditMinor`) bound on
    /// the return row by the retained service.
    pub base_credit_minor: Option<i64>,
    /// Supplier-return goods-FX journal id, when one was posted.
    pub goods_fx_journal_id: Option<String>,
}

/// Approve journal port: the TS approve journals, prepared on the
/// caller's serializable connection so the postings commit or roll
/// back with the return decision. The default fails closed; a missing
/// credit journal also fails closed in the transaction runner.
pub trait CommerceReturnsJournalPort: Send + Sync {
    fn approve_journals<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _actor: &'a CommerceReturnsActor,
        _return_id: &'a str,
        _key: &'a str,
        _now: i64,
    ) -> CommerceReturnsBackendFuture<'a, CommerceReturnsApprovedJournals> {
        Box::pin(async { Err(unavailable()) })
    }
}

/// Fail-closed journal port: the trait default, verbatim.
#[derive(Clone, Copy, Debug, Default)]
pub struct DenyCommerceReturnsJournals;

impl CommerceReturnsJournalPort for DenyCommerceReturnsJournals {}

/// Complete carrying port: `(carriedBaseCreditMinor,
/// invoiceOutstandingMinor, invoiceBaseOutstandingMinor)` for the TS
/// completion reconciliation, read on the caller's serializable
/// connection inside the completion unit. The default fails closed.
pub trait CommerceReturnsInvoicePort: Send + Sync {
    fn carrying<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _actor: &'a CommerceReturnsActor,
        _return_id: &'a str,
    ) -> CommerceReturnsBackendFuture<'a, (i64, i64, i64)> {
        Box::pin(async { Err(unavailable()) })
    }
}

/// Fail-closed invoice port: the trait default, verbatim.
#[derive(Clone, Copy, Debug, Default)]
pub struct DenyCommerceReturnsInvoice;

impl CommerceReturnsInvoicePort for DenyCommerceReturnsInvoice {}

/// Owner transaction port: the retained serializable return services on
/// the caller's Holding pool, with the TS permission guards applied
/// against the locked rows inside the same unit.
pub trait CommerceReturnsTx: Send + Sync {
    fn request_return<'a>(
        &'a self,
        actor: &'a CommerceReturnsActor,
        fulfillment_id: &'a str,
        body: &'a Value,
        key: &'a str,
        now: i64,
    ) -> CommerceReturnsBackendFuture<'a, Value>;
    fn decide_return<'a>(
        &'a self,
        actor: &'a CommerceReturnsActor,
        return_id: &'a str,
        approve: bool,
        body: &'a Value,
        key: &'a str,
        now: i64,
    ) -> CommerceReturnsBackendFuture<'a, Value>;
    fn complete_return<'a>(
        &'a self,
        actor: &'a CommerceReturnsActor,
        return_id: &'a str,
        body: &'a Value,
        key: &'a str,
        now: i64,
    ) -> CommerceReturnsBackendFuture<'a, Value>;
}

/// Fail-closed transaction port: no pool, no rows.
#[derive(Clone, Copy, Debug, Default)]
pub struct DenyCommerceReturnsTx;

impl CommerceReturnsTx for DenyCommerceReturnsTx {
    fn request_return<'a>(
        &'a self,
        _actor: &'a CommerceReturnsActor,
        _fulfillment_id: &'a str,
        _body: &'a Value,
        _key: &'a str,
        _now: i64,
    ) -> CommerceReturnsBackendFuture<'a, Value> {
        Box::pin(async { Err(unavailable()) })
    }
    fn decide_return<'a>(
        &'a self,
        _actor: &'a CommerceReturnsActor,
        _return_id: &'a str,
        _approve: bool,
        _body: &'a Value,
        _key: &'a str,
        _now: i64,
    ) -> CommerceReturnsBackendFuture<'a, Value> {
        Box::pin(async { Err(unavailable()) })
    }
    fn complete_return<'a>(
        &'a self,
        _actor: &'a CommerceReturnsActor,
        _return_id: &'a str,
        _body: &'a Value,
        _key: &'a str,
        _now: i64,
    ) -> CommerceReturnsBackendFuture<'a, Value> {
        Box::pin(async { Err(unavailable()) })
    }
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(business) => business,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// TS `allowed(actor, purchase|sales)` by fulfillment kind: purchase
/// fulfillments need `commerce.purchase`, all others `commerce.sales`.
async fn require_return_kind(
    c: &mut PgConnection,
    actor: &CommerceReturnsActor,
    fulfillment_id: &str,
) -> Result<(), PgTransactionError<BusinessError>> {
    let kind: Option<String> = sqlx::query_scalar(
        "SELECT o.kind FROM commerce_fulfillments f \
         JOIN commerce_orders o ON o.id=f.order_id \
         WHERE f.id=$1 AND o.company_id=$2 AND ($3::text IS NULL OR o.branch_id=$3) \
           AND ($4::text IS NULL OR o.department_id=$4)",
    )
    .bind(fulfillment_id)
    .bind(&actor.company_id)
    .bind(actor.branch_id.as_deref())
    .bind(actor.department_id.as_deref())
    .fetch_optional(&mut *c)
    .await?;
    if let Some(kind) = kind {
        let allowed = if kind == "purchase" {
            actor.purchase
        } else {
            actor.sales
        };
        if !allowed {
            return Err(forbidden(
                "PERMISSION_REQUIRED",
                "Your selected role does not grant this permission.",
            )
            .into());
        }
        return Ok(());
    }
    Err(BusinessError::new(
        FailureKind::NotFound,
        "INVOICED_FULFILLMENT_NOT_FOUND",
        "An invoiced receipt or delivery was not found.",
    )
    .into())
}

fn require_return_kind_permission(
    actor: &CommerceReturnsActor,
    return_kind: &str,
) -> Result<(), PgTransactionError<BusinessError>> {
    let allowed = if return_kind == "supplier_return" {
        actor.purchase
    } else {
        actor.sales
    };
    if !allowed {
        return Err(forbidden(
            "PERMISSION_REQUIRED",
            "Your selected role does not grant this permission.",
        )
        .into());
    }
    Ok(())
}

async fn require_requested_by(
    c: &mut PgConnection,
    actor: &CommerceReturnsActor,
    return_id: &str,
) -> Result<(String, String), PgTransactionError<BusinessError>> {
    use sqlx::Row;
    let row = sqlx::query(
        "SELECT r.requested_by,r.kind FROM commerce_returns r WHERE r.id=$1 AND r.company_id=$2 \
         AND ($3::text IS NULL OR r.branch_id=$3)",
    )
    .bind(return_id)
    .bind(&actor.company_id)
    .bind(actor.branch_id.as_deref())
    .fetch_optional(&mut *c)
    .await?;
    if let Some(row) = row {
        return Ok((row.try_get("requested_by")?, row.try_get("kind")?));
    }
    Err(BusinessError::new(
        FailureKind::NotFound,
        "RETURN_NOT_FOUND",
        "Return request not found.",
    )
    .into())
}

/// Receipt existence probe with the service's own predicates. A hit
/// means the service returns the prior result (or its hash conflict)
/// without any journal/invoice port work, mirroring the TS replay-first
/// order for port effects.
async fn replay_exists(
    c: &mut PgConnection,
    actor: &CommerceReturnsActor,
    key: &str,
    operation: &str,
    return_id: &str,
) -> Result<bool, PgTransactionError<BusinessError>> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM command_receipts WHERE command_id=$1 AND operation=$2 \
         AND record_id=$3 AND actor_id=$4 AND authority_json::jsonb->>'companyId'=$5)",
    )
    .bind(key)
    .bind(operation)
    .bind(return_id)
    .bind(&actor.user_id)
    .bind(&actor.company_id)
    .fetch_one(&mut *c)
    .await?)
}

/// PostgreSQL transaction runner: one serializable unit per operation.
/// The journal and invoice ports run on the unit's connection, after the
/// permission guards and the replay probe, so their effects commit or
/// roll back with the return state.
pub struct PgCommerceReturnsTx {
    pool: DatabasePool,
    journals: Arc<dyn CommerceReturnsJournalPort>,
    invoice: Arc<dyn CommerceReturnsInvoicePort>,
}

impl PgCommerceReturnsTx {
    pub fn new(
        pool: DatabasePool,
        journals: Arc<dyn CommerceReturnsJournalPort>,
        invoice: Arc<dyn CommerceReturnsInvoicePort>,
    ) -> Self {
        Self {
            pool,
            journals,
            invoice,
        }
    }
}

impl CommerceReturnsTx for PgCommerceReturnsTx {
    fn request_return<'a>(
        &'a self,
        actor: &'a CommerceReturnsActor,
        fulfillment_id: &'a str,
        body: &'a Value,
        key: &'a str,
        now: i64,
    ) -> CommerceReturnsBackendFuture<'a, Value> {
        let actor = actor.clone();
        let fulfillment_id = fulfillment_id.to_owned();
        let body = body.clone();
        let key = key.to_owned();
        let unit = PgUnitOfWork::new(self.pool.clone());
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let fulfillment_id = fulfillment_id.clone();
                let body = body.clone();
                let key = key.clone();
                Box::pin(async move {
                    // TS order: replay first, kind guard second.
                    let return_id = format!("return-{key}");
                    let replayed = replay_exists(
                        &mut *connection,
                        &actor,
                        &key,
                        REQUEST_OPERATION,
                        &return_id,
                    )
                    .await?;
                    if !replayed {
                        require_return_kind(&mut *connection, &actor, &fulfillment_id).await?;
                    }
                    request_return(
                        &mut *connection,
                        &actor.company_id,
                        &actor.user_id,
                        &fulfillment_id,
                        &body,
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

    fn decide_return<'a>(
        &'a self,
        actor: &'a CommerceReturnsActor,
        return_id: &'a str,
        approve: bool,
        body: &'a Value,
        key: &'a str,
        now: i64,
    ) -> CommerceReturnsBackendFuture<'a, Value> {
        let actor = actor.clone();
        let return_id = return_id.to_owned();
        let body = body.clone();
        let key = key.to_owned();
        let journals = self.journals.clone();
        let unit = PgUnitOfWork::new(self.pool.clone());
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let return_id = return_id.clone();
                let body = body.clone();
                let key = key.clone();
                let journals = journals.clone();
                Box::pin(async move {
                    // TS order: replay first, approver guard and journal
                    // ports only for a fresh decision. A replay returns
                    // the prior result inside `decide_return`.
                    let operation = if approve {
                        APPROVE_OPERATION
                    } else {
                        REJECT_OPERATION
                    };
                    let replayed =
                        replay_exists(&mut *connection, &actor, &key, operation, &return_id)
                            .await?;
                    let prepared_journals = if replayed {
                        CommerceReturnsApprovedJournals::default()
                    } else {
                        let (requested, return_kind) =
                            require_requested_by(&mut *connection, &actor, &return_id).await?;
                        require_return_kind_permission(&actor, &return_kind)?;
                        if !actor.approve || actor.same_person(&requested) {
                            return Err(forbidden(
                                "INDEPENDENT_APPROVER_REQUIRED",
                                "A different commerce manager must review the return.",
                            )
                            .into());
                        }
                        if approve {
                            let prepared = journals
                                .approve_journals(&mut *connection, &actor, &return_id, &key, now)
                                .await
                                .map_err(PgTransactionError::Business)?;
                            if prepared.credit_journal_id.is_none()
                                || prepared.base_credit_minor.is_some_and(|value| value < 0)
                            {
                                return Err(unavailable().into());
                            }
                            prepared
                        } else {
                            CommerceReturnsApprovedJournals::default()
                        }
                    };
                    decide_return(
                        &mut *connection,
                        DecideReturn {
                            company_id: &actor.company_id,
                            actor_id: &actor.user_id,
                            return_id: &return_id,
                            approve,
                            raw: &body,
                            key: &key,
                            now,
                            stock_journal_id: prepared_journals.stock_journal_id.as_deref(),
                            credit_journal_id: prepared_journals.credit_journal_id.as_deref(),
                            base_credit_minor: prepared_journals.base_credit_minor,
                            goods_fx_journal_id: prepared_journals.goods_fx_journal_id.as_deref(),
                        },
                    )
                    .await
                })
            })
            .await
            .map_err(business)
        })
    }

    fn complete_return<'a>(
        &'a self,
        actor: &'a CommerceReturnsActor,
        return_id: &'a str,
        body: &'a Value,
        key: &'a str,
        now: i64,
    ) -> CommerceReturnsBackendFuture<'a, Value> {
        let actor = actor.clone();
        let return_id = return_id.to_owned();
        let body = body.clone();
        let key = key.to_owned();
        let invoice = self.invoice.clone();
        let unit = PgUnitOfWork::new(self.pool.clone());
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let return_id = return_id.clone();
                let body = body.clone();
                let key = key.clone();
                let invoice = invoice.clone();
                Box::pin(async move {
                    // TS order: replay first, finance guard and invoice
                    // port only for a fresh completion.
                    let replayed = replay_exists(
                        &mut *connection,
                        &actor,
                        &key,
                        COMPLETE_OPERATION,
                        &return_id,
                    )
                    .await?;
                    let (carried, outstanding, base_outstanding) = if replayed {
                        (0, 0, 0)
                    } else {
                        let (requested, return_kind) =
                            require_requested_by(&mut *connection, &actor, &return_id).await?;
                        require_return_kind_permission(&actor, &return_kind)?;
                        if !actor.finance_approve || actor.same_person(&requested) {
                            return Err(forbidden(
                                "INDEPENDENT_FINANCE_REVIEW_REQUIRED",
                                "A different finance approver must complete the credit or debit note.",
                            )
                            .into());
                        }
                        let facts = invoice
                            .carrying(&mut *connection, &actor, &return_id)
                            .await
                            .map_err(PgTransactionError::Business)?;
                        let base: Option<i64> = sqlx::query_scalar::<_, Option<i64>>(
                            "SELECT base_credit_minor FROM commerce_returns \
                             WHERE id=$1 AND company_id=$2",
                        )
                        .bind(&return_id)
                        .bind(&actor.company_id)
                        .fetch_optional(&mut *connection)
                        .await?
                        .flatten();
                        if facts.0 < 0 || base.is_some_and(|value| value != facts.0) {
                            return Err(BusinessError::new(
                                FailureKind::Conflict,
                                "RETURN_CARRYING_RECONCILIATION_REQUIRED",
                                "Reconcile the posted original credit-note control value before completion.",
                            )
                            .into());
                        }
                        facts
                    };
                    complete_return(
                        &mut *connection,
                        CompleteReturn {
                            company_id: &actor.company_id,
                            actor_id: &actor.user_id,
                            return_id: &return_id,
                            raw: &body,
                            key: &key,
                            now,
                            carried_base_credit_minor: carried,
                            invoice_outstanding_minor: outstanding,
                            invoice_base_outstanding_minor: base_outstanding,
                        },
                    )
                    .await
                })
            })
            .await
            .map_err(business)
        })
    }
}

/// Owner-local backend behind the returns router trait. Composition pairs
/// one instance with each registered Holding target; `fail_closed()` is
/// safe to mount before any port exists.
pub struct CommerceReturnsBackend {
    tx: Arc<dyn CommerceReturnsTx>,
    session: Arc<dyn CommerceReturnsSessionPort>,
}

impl CommerceReturnsBackend {
    /// Production wiring: PostgreSQL serializable runner (carrying the
    /// journal and invoice ports on its unit connection) plus the
    /// session gate port.
    pub fn new(
        pool: DatabasePool,
        session: Arc<dyn CommerceReturnsSessionPort>,
        journals: Arc<dyn CommerceReturnsJournalPort>,
        invoice: Arc<dyn CommerceReturnsInvoicePort>,
    ) -> Self {
        Self::with_tx(
            Arc::new(PgCommerceReturnsTx::new(pool, journals, invoice)),
            session,
        )
    }

    /// Injected transaction runner (owner tests, single-pool mounts).
    pub fn with_tx(
        tx: Arc<dyn CommerceReturnsTx>,
        session: Arc<dyn CommerceReturnsSessionPort>,
    ) -> Self {
        Self { tx, session }
    }

    /// No pool and deny-by-default ports: every path fails closed.
    pub fn fail_closed() -> Self {
        Self::with_tx(
            Arc::new(DenyCommerceReturnsTx),
            Arc::new(DenyCommerceReturnsSession),
        )
    }

    async fn resolve_actor(
        &self,
        request: CommerceReturnsHttpRequest<'_>,
    ) -> Result<CommerceReturnsActor, BusinessError> {
        let actor = self.session.resolve(request).await?;
        if !valid_actor(&actor) {
            return Err(session_required());
        }
        Ok(actor)
    }
}

fn request_key(request: &CommerceReturnsHttpRequest<'_>) -> Result<String, BusinessError> {
    request.key.map(|k| k.as_str().to_owned()).ok_or_else(|| {
        BusinessError::invalid(
            "COMMAND_KEY_REQUIRED",
            "Use a valid Idempotency-Key for this action.",
        )
    })
}

fn request_body(request: &CommerceReturnsHttpRequest<'_>) -> Result<Value, BusinessError> {
    request.body.cloned().ok_or_else(|| {
        BusinessError::invalid(
            "COMMERCE_RETURN_REQUEST_INVALID",
            "Use one bounded Commerce return request.",
        )
    })
}

impl CommerceReturnsHttpBackend for CommerceReturnsBackend {
    fn request_return<'a>(
        &'a self,
        request: CommerceReturnsHttpRequest<'a>,
    ) -> CommerceReturnsHttpFuture<'a, Value> {
        Box::pin(async move {
            let key = request_key(&request)?;
            let body = request_body(&request)?;
            let id = request.id;
            let actor = self.resolve_actor(request).await?;
            self.tx
                .request_return(&actor, id, &body, &key, now_millis())
                .await
        })
    }

    fn decide_return<'a>(
        &'a self,
        approve: bool,
        request: CommerceReturnsHttpRequest<'a>,
    ) -> CommerceReturnsHttpFuture<'a, Value> {
        Box::pin(async move {
            let key = request_key(&request)?;
            let body = request_body(&request)?;
            let id = request.id;
            let actor = self.resolve_actor(request).await?;
            self.tx
                .decide_return(&actor, id, approve, &body, &key, now_millis())
                .await
        })
    }

    fn complete_return<'a>(
        &'a self,
        request: CommerceReturnsHttpRequest<'a>,
    ) -> CommerceReturnsHttpFuture<'a, Value> {
        Box::pin(async move {
            let key = request_key(&request)?;
            let body = request_body(&request)?;
            let id = request.id;
            let actor = self.resolve_actor(request).await?;
            self.tx
                .complete_return(&actor, id, &body, &key, now_millis())
                .await
        })
    }
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::HeaderMap;
    use erpx_platform_runtime_server::public::postgres::DatabasePool;
    use erpx_platform_shared_server::public::CommandKey;
    use sqlx::PgConnection;

    fn actor() -> CommerceReturnsActor {
        CommerceReturnsActor {
            user_id: "user-1".into(),
            person_user_ids: Vec::new(),
            company_id: "company-1".into(),
            holding_id: "holding-1".into(),
            assignment_id: "assignment-1".into(),
            branch_id: None,
            department_id: None,
            sales: true,
            purchase: true,
            approve: true,
            finance_approve: true,
        }
    }

    struct FixedSession;
    impl CommerceReturnsSessionPort for FixedSession {
        fn resolve<'a>(
            &'a self,
            _request: CommerceReturnsHttpRequest<'a>,
        ) -> CommerceReturnsBackendFuture<'a, CommerceReturnsActor> {
            Box::pin(async move { Ok(actor()) })
        }
    }

    fn request<'a>(
        headers: &'a HeaderMap,
        key: &'a CommandKey,
        body: &'a Value,
    ) -> CommerceReturnsHttpRequest<'a> {
        CommerceReturnsHttpRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            headers,
            body: Some(body),
            key: Some(key),
            id: "return-1",
        }
    }

    #[tokio::test]
    async fn fail_closed_backend_requires_session_on_every_op() {
        let backend = CommerceReturnsBackend::fail_closed();
        let headers = HeaderMap::new();
        let key = CommandKey::new("return-key-0001").unwrap();
        let body = serde_json::json!({"expectedVersion":1});
        for error in [
            backend
                .request_return(request(&headers, &key, &body))
                .await
                .unwrap_err(),
            backend
                .decide_return(true, request(&headers, &key, &body))
                .await
                .unwrap_err(),
            backend
                .complete_return(request(&headers, &key, &body))
                .await
                .unwrap_err(),
        ] {
            assert_eq!(error.code, "COMMERCE_RETURN_SESSION_REQUIRED");
            assert_eq!(error.kind, FailureKind::Unauthenticated);
        }
    }

    #[tokio::test]
    async fn resolved_actor_still_fails_closed_at_tx_port() {
        let backend = CommerceReturnsBackend::with_tx(
            Arc::new(DenyCommerceReturnsTx),
            Arc::new(FixedSession),
        );
        let headers = HeaderMap::new();
        let key = CommandKey::new("return-key-0002").unwrap();
        let body = serde_json::json!({"expectedVersion":1,"reason":"Checked the returned goods"});
        // Every op reaches the deny tx port. All unavailable.
        for error in [
            backend
                .decide_return(true, request(&headers, &key, &body))
                .await
                .unwrap_err(),
            backend
                .complete_return(request(&headers, &key, &body))
                .await
                .unwrap_err(),
            backend
                .decide_return(false, request(&headers, &key, &body))
                .await
                .unwrap_err(),
        ] {
            assert_eq!(error.code, "COMMERCE_RETURN_UNAVAILABLE");
            assert_eq!(error.kind, FailureKind::Unavailable);
        }
    }

    #[test]
    fn actor_carries_holding_and_assignment_for_finance_actor() {
        use erpx_finance_server::public::FinanceActor;
        use erpx_platform_shared_server::public::{AssignmentId, CompanyId, HoldingId, UserId};
        let actor = actor();
        assert!(valid_actor(&actor));
        let finance = FinanceActor {
            user_id: UserId::new(&actor.user_id).unwrap(),
            holding_id: HoldingId::new(&actor.holding_id).unwrap(),
            company_id: CompanyId::new(&actor.company_id).unwrap(),
            assignment_id: AssignmentId::new(&actor.assignment_id).unwrap(),
        };
        assert_eq!(finance.user_id.as_str(), "user-1");
        assert_eq!(finance.holding_id.as_str(), "holding-1");
        assert_eq!(finance.company_id.as_str(), "company-1");
        assert_eq!(finance.assignment_id.as_str(), "assignment-1");
    }

    #[test]
    fn actor_without_holding_or_assignment_is_rejected() {
        let mut no_holding = actor();
        no_holding.holding_id.clear();
        assert!(!valid_actor(&no_holding));
        let mut no_assignment = actor();
        no_assignment.assignment_id.clear();
        assert!(!valid_actor(&no_assignment));
        let mut control_assignment = actor();
        control_assignment.assignment_id = "bad\nid".into();
        assert!(!valid_actor(&control_assignment));
        let mut long_holding = actor();
        long_holding.holding_id = "h".repeat(201);
        assert!(!valid_actor(&long_holding));
    }

    fn pg_actor(user_id: &str) -> CommerceReturnsActor {
        CommerceReturnsActor {
            user_id: user_id.into(),
            person_user_ids: Vec::new(),
            company_id: "company".into(),
            holding_id: "holding-1".into(),
            assignment_id: "assignment-1".into(),
            branch_id: None,
            department_id: None,
            sales: true,
            purchase: true,
            approve: true,
            finance_approve: true,
        }
    }

    struct FixedJournals;
    impl CommerceReturnsJournalPort for FixedJournals {
        fn approve_journals<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _actor: &'a CommerceReturnsActor,
            _return_id: &'a str,
            _key: &'a str,
            _now: i64,
        ) -> CommerceReturnsBackendFuture<'a, CommerceReturnsApprovedJournals> {
            Box::pin(async move {
                Ok(CommerceReturnsApprovedJournals {
                    stock_journal_id: Some("ret-2-stock".into()),
                    credit_journal_id: Some("ret-2-credit".into()),
                    base_credit_minor: Some(555),
                    goods_fx_journal_id: Some("ret-2-goods-fx".into()),
                })
            })
        }
    }

    struct FixedCarrying;
    impl CommerceReturnsInvoicePort for FixedCarrying {
        fn carrying<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _actor: &'a CommerceReturnsActor,
            _return_id: &'a str,
        ) -> CommerceReturnsBackendFuture<'a, (i64, i64, i64)> {
            Box::pin(async move { Ok((0, 555, 555)) })
        }
    }

    async fn setup_returns(pool: &DatabasePool) {
        use erpx_platform_runtime_server::public::postgres::{
            MigrationTrack, load_migrations, migrate_database,
        };
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(&root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES\
             ('company','company','company','Company',NULL,'company',NULL,'active',1),\
             ('branch','branch','branch','Branch',NULL,'company',NULL,'active',1);\
             INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES('chart-1','company','Chart','THB','creator',0,0);\
             INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,created_at,updated_at) VALUES('debit','chart-1','company','100','Debit','asset',0,0),('credit','chart-1','company','400','Credit','revenue',0,0);\
             INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) VALUES('period-1','company','2026-01','2026-01-01','2026-12-31',0);\
             INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,status,created_by,created_at,updated_at) VALUES\
             ('ret-2-stock','company','chart-1','period-1','RET-2-STOCK','2026-11-02','THB','draft','creator',0,0),\
             ('ret-2-credit','company','chart-1','period-1','RET-2-CREDIT','2026-11-02','THB','draft','creator',0,0),\
             ('ret-2-goods-fx','company','chart-1','period-1','RET-2-GOODS-FX','2026-11-02','THB','draft','creator',0,0);\
             INSERT INTO finance_parties(id,company_id,kind,code,name,currency,payment_terms_days,credit_limit_minor,status,version,created_at,updated_at) VALUES\
             ('party-1','company','customer','C1','Customer','THB',30,0,'active',1,1,1);\
             INSERT INTO commerce_products(id,company_id,sku,name,price_minor,tracking_mode) VALUES('product','company','P1','Product',1000,'none');\
             INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name) VALUES('warehouse','company','branch','W1','Warehouse');\
             INSERT INTO commerce_stock(warehouse_id,product_id) VALUES('warehouse','product');\
             INSERT INTO commerce_orders(id,company_id,branch_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,subtotal_minor,tax_minor,created_by,created_at,updated_at) VALUES\
             ('so-1','company','branch','sales','SO-1','party-1','warehouse','THB','2026-11-01','2026-11-02',10000,0,'creator',0,0);\
             INSERT INTO commerce_order_lines(id,order_id,product_id,description,quantity_milli,price_minor,tax_bps,subtotal_minor,tax_minor,ordinal) VALUES\
             ('so-line-1','so-1','product','Line',10000,1000,0,10000,0,0);\
             INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,tax_minor,total_minor,outstanding_minor,debit_account_id,credit_account_id,created_by,created_at,updated_at) VALUES\
             ('inv-1','company','party-1','receivable','I-1','2026-11-01','2026-11-02','THB',10000,0,10000,10000,'debit','credit','creator',0,0);\
             INSERT INTO commerce_fulfillments(id,order_id,number,fulfillment_date,created_by,created_at,version,invoice_id) VALUES\
             ('so-ful-1','so-1','SF-1','2026-11-01','creator',0,1,'inv-1');\
             INSERT INTO commerce_fulfillment_lines(id,fulfillment_id,order_line_id,quantity_milli,value_minor,subtotal_minor,tax_minor) VALUES\
             ('so-fline-1','so-ful-1','so-line-1',10000,10000,10000,0);\
             INSERT INTO commerce_returns(id,company_id,branch_id,order_id,fulfillment_id,invoice_id,kind,number,return_date,reason,status,subtotal_minor,tax_minor,total_minor,version,requested_by,approved_by,created_at,updated_at) VALUES\
             ('ret-1','company','branch','so-1','so-ful-1','inv-1','customer_return','RET-1','2026-11-02','reason','requested',555,0,555,1,'creator',NULL,0,0),\
             ('ret-2','company','branch','so-1','so-ful-1','inv-1','customer_return','RET-2','2026-11-02','reason','requested',555,0,555,1,'creator',NULL,0,0),\
             ('ret-3','company','branch','so-1','so-ful-1','inv-1','customer_return','RET-3','2026-11-02','reason','approved',555,0,555,2,'creator','reviewer',0,0)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn reject_and_complete_replay_before_guards_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        super::fixture::with_database(2, |pool| async move {
            setup_returns(&pool).await;
            let tx = PgCommerceReturnsTx::new(
                pool.clone(),
                Arc::new(DenyCommerceReturnsJournals),
                Arc::new(DenyCommerceReturnsInvoice),
            );
            let now = 1_700_000_000_000_i64;
            let decide_body =
                serde_json::json!({"expectedVersion":1,"reason":"Checked the returned goods"});
            // Reject needs no journal port: served with deny-by-default ports.
            let rejected = tx
                .decide_return(&pg_actor("reviewer"), "ret-1", false, &decide_body, "reject-key-0001", now)
                .await
                .unwrap();
            assert_eq!(rejected["status"], "rejected");
            assert_eq!(rejected["version"], 2);
            assert_eq!(rejected["orderId"], "so-1");
            // Replay wins over a later permission loss (TS replay-first order).
            let mut lost = pg_actor("reviewer");
            lost.approve = false;
            let replayed = tx
                .decide_return(&lost, "ret-1", false, &decide_body, "reject-key-0001", now)
                .await
                .unwrap();
            assert_eq!(replayed, rejected);
            // Approve still fails closed on the deny journal port.
            let approve_error = tx
                .decide_return(&pg_actor("reviewer"), "ret-2", true, &decide_body, "approve-key-0001", now)
                .await
                .unwrap_err();
            assert_eq!(approve_error.code, "COMMERCE_RETURN_UNAVAILABLE");
            assert_eq!(approve_error.kind, FailureKind::Unavailable);
            // Approve with posted journals binds the base credit and
            // goods-FX journal id on the retained return row.
            let tx_journals = PgCommerceReturnsTx::new(
                pool.clone(),
                Arc::new(FixedJournals),
                Arc::new(DenyCommerceReturnsInvoice),
            );
            let approved = tx_journals
                .decide_return(&pg_actor("reviewer"), "ret-2", true, &decide_body, "approve-key-0002", now)
                .await
                .unwrap();
            assert_eq!(approved["status"], "approved");
            assert_eq!(approved["stockJournalId"], "ret-2-stock");
            assert_eq!(approved["creditJournalId"], "ret-2-credit");
            assert_eq!(approved["goodsFxJournalId"], "ret-2-goods-fx");
            let bound: (Option<i64>, Option<String>, Option<String>) = sqlx::query_as(
                "SELECT base_credit_minor,goods_fx_journal_id,credit_journal_id FROM commerce_returns WHERE id='ret-2'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(bound, (Some(555), Some("ret-2-goods-fx".into()), Some("ret-2-credit".into())));
            // Complete replay also wins over finance-guard loss.
            let tx2 = PgCommerceReturnsTx::new(
                pool.clone(),
                Arc::new(DenyCommerceReturnsJournals),
                Arc::new(FixedCarrying),
            );
            let complete_body = serde_json::json!({"expectedVersion":2});
            let completed = tx2
                .complete_return(&pg_actor("finance-reviewer"), "ret-3", &complete_body, "complete-key-0001", now)
                .await
                .unwrap();
            assert_eq!(completed["status"], "posted");
            let mut lost_finance = pg_actor("finance-reviewer");
            lost_finance.finance_approve = false;
            let replayed_complete = tx2
                .complete_return(&lost_finance, "ret-3", &complete_body, "complete-key-0001", now)
                .await
                .unwrap();
            assert_eq!(replayed_complete, completed);
        })
        .await;
    }

    #[tokio::test]
    async fn request_return_kind_guard_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        super::fixture::with_database(3, |pool| async move {
            setup_returns(&pool).await;
            sqlx::raw_sql(
                "UPDATE finance_invoices SET status='posted' WHERE id='inv-1';\
                 INSERT INTO finance_parties(id,company_id,kind,code,name,currency,payment_terms_days,credit_limit_minor,status,version,created_at,updated_at) VALUES\
                 ('party-2','company','supplier','S1','Supplier','THB',30,0,'active',1,1,1);\
                 INSERT INTO commerce_orders(id,company_id,branch_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,subtotal_minor,tax_minor,created_by,created_at,updated_at) VALUES\
                 ('po-1','company','branch','purchase','PO-1','party-2','warehouse','THB','2026-11-01','2026-11-02',10000,0,'creator',0,0);\
                 INSERT INTO commerce_order_lines(id,order_id,product_id,description,quantity_milli,price_minor,tax_bps,subtotal_minor,tax_minor,ordinal) VALUES\
                 ('po-line-1','po-1','product','Line',10000,1000,0,10000,0,0);\
                 INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,tax_minor,total_minor,outstanding_minor,debit_account_id,credit_account_id,status,created_by,created_at,updated_at) VALUES\
                 ('inv-po','company','party-2','payable','P-1','2026-11-01','2026-11-02','THB',10000,0,10000,10000,'debit','credit','posted','creator',0,0);\
                 INSERT INTO commerce_fulfillments(id,order_id,number,fulfillment_date,created_by,created_at,version,invoice_id) VALUES\
                 ('po-ful-1','po-1','PF-1','2026-11-01','creator',0,1,'inv-po');\
                 INSERT INTO commerce_fulfillment_lines(id,fulfillment_id,order_line_id,quantity_milli,value_minor,subtotal_minor,tax_minor) VALUES\
                 ('po-fline-1','po-ful-1','po-line-1',10000,10000,10000,0)",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let tx = PgCommerceReturnsTx::new(
                pool.clone(),
                Arc::new(DenyCommerceReturnsJournals),
                Arc::new(DenyCommerceReturnsInvoice),
            );
            let now = 1_700_000_000_000_i64;
            let mut sales_only = pg_actor("sales-user");
            sales_only.purchase = false;
            let mut purchase_only = pg_actor("purchase-user");
            purchase_only.sales = false;
            let sales_body = serde_json::json!({
                "expectedVersion":1,"date":"2026-11-02","reason":"Customer changed mind",
                "lines":[{"lineId":"so-fline-1","quantity":"1","conditionNote":"Scratched corner","qualityDueDate":"2026-11-05"}]
            });
            let denied_purchase = tx
                .request_return(&sales_only, "po-ful-1", &sales_body, "kind-deny-po-0001", now)
                .await
                .unwrap_err();
            assert_eq!(denied_purchase.code, "PERMISSION_REQUIRED");
            assert_eq!(denied_purchase.kind, FailureKind::Forbidden);
            let denied_sales = tx
                .request_return(&purchase_only, "so-ful-1", &sales_body, "kind-deny-so-0001", now)
                .await
                .unwrap_err();
            assert_eq!(denied_sales.code, "PERMISSION_REQUIRED");
            assert_eq!(denied_sales.kind, FailureKind::Forbidden);
            let sales_result = tx
                .request_return(&sales_only, "so-ful-1", &sales_body, "kind-sales-0001", now)
                .await
                .unwrap();
            assert_eq!(sales_result["status"], "requested");
            assert_eq!(sales_result["orderId"], "so-1");
            let purchase_body = serde_json::json!({
                "expectedVersion":1,"date":"2026-11-02","reason":"Supplier short delivery",
                "lines":[{"lineId":"po-fline-1","quantity":"1"}]
            });
            let purchase_result = tx
                .request_return(&purchase_only, "po-ful-1", &purchase_body, "kind-purchase-0001", now)
                .await
                .unwrap();
            assert_eq!(purchase_result["status"], "requested");
            assert_eq!(purchase_result["orderId"], "po-1");
            let kinds: Vec<(String, Option<String>)> = sqlx::query_as(
                "SELECT kind,branch_id FROM commerce_returns WHERE id IN ('return-kind-sales-0001','return-kind-purchase-0001') ORDER BY id",
            )
            .fetch_all(pool.raw())
            .await
            .unwrap();
            assert_eq!(
                kinds,
                vec![
                    ("supplier_return".to_owned(), Some("branch".to_owned())),
                    ("customer_return".to_owned(), Some("branch".to_owned())),
                ]
            );
        })
        .await;
    }
}
