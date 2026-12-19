//! Finance implementations of the Commerce returns journal/invoice ports
//! (`CommerceReturnsJournalPort` / `CommerceReturnsInvoicePort` from
//! `erpx-commerce-server`), posting every TS approve effect of
//! `decideCommerceReturn` and the complete-side invoice/FX/refund writes
//! of `completeCommerceReturn` on the caller's serializable connection:
//! original-posting guard, stock journal (`return-{key}-stock`, draft),
//! credit journal via the retained `prepareReturnCredit` allocation
//! (`{key}:credit`, draft, per-account base carry), supplier goods-FX
//! journal (`{key}:goods-fx`, draft), money-snapshot reversals, stock
//! and lot balance moves, customer-return Quality holds, and the
//! return-row `base_credit_minor` / `goods_fx_journal_id` update the
//! retained Commerce service does not set.
//!
//! Complete ordering (settled per the r9 commerce-settle packet §1):
//! the invoice port runs *before* the retained `complete_return`, so it
//! computes the credit/refund split itself and applies the invoice
//! credit, refund obligation and refund notification writes first; the
//! retained service then re-derives the identical split from the same
//! carried/outstanding facts and writes only the return row + receipt.
//! The port never changes the return status or version.
//!
//! Known trait gaps (lead-owned Commerce trait extension, not fixable
//! inside Finance): `carrying()` receives no request body or command
//! key, so the realized-FX journal leg (which needs the caller's
//! gain/loss account selection and `{key}:fx` identity) fails closed
//! with the TS missing-account codes when `realizedFxMinor != 0`, and
//! the refund notification uses a return-derived key prefix instead of
//! the command key. The holding/assignment actor gap from the packet
//! is closed: `CommerceReturnsActor` now carries both facts, and
//! `FinanceCommerceReturnsJournal::with_actor_projection` projects
//! them onto the `FinanceActor` (the explicit `actor_for` closure in
//! `new` remains for mounts that need a different session mapping).
use crate::application::journal::{
    FinanceActor, JournalAuthority, JournalDraft, JournalIdentitySeed, JournalStatus,
    prepare_journal_with_seed,
};
use crate::domain::company_money::FinanceCollation;
use crate::domain::journal::{JournalError, JournalLineInput};
use crate::domain::money::units_to_decimal;
use crate::public::{PgJournalPreparation, PgJournalStore, embedded_currency_rules};
use erpx_commerce_server::public::commerce_returns_backend::{
    CommerceReturnsActor, CommerceReturnsApprovedJournals, CommerceReturnsBackendFuture,
    CommerceReturnsInvoicePort, CommerceReturnsJournalPort,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, TimestampMillis,
};
use num_bigint::BigInt;
use sqlx::{Connection, PgConnection, Row};
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMMERCE_RETURN_UNAVAILABLE",
        "The Commerce return service is unavailable.",
    )
}

fn conflict<T>(code: &'static str, message: &'static str) -> Result<T, Error> {
    Err(BusinessError::new(FailureKind::Conflict, code, message).into())
}

fn invalid<T>(code: &'static str, message: &'static str, kind: FailureKind) -> Result<T, Error> {
    Err(BusinessError::new(kind, code, message).into())
}

/// TS guard assertion failures surface through the command-assertion
/// batch; inline they are the same "source changed" conflict.
fn changed<T>() -> Result<T, Error> {
    conflict(
        "RETURN_SOURCE_CHANGED",
        "The return source changed before completion.",
    )
}

fn journal_error(error: PgTransactionError<JournalError>) -> Error {
    match error {
        PgTransactionError::Persistence(error) => PgTransactionError::Persistence(error),
        PgTransactionError::Business(error) => BusinessError::new(
            error.kind,
            error.code,
            "The return Finance journal is unavailable.",
        )
        .into(),
    }
}

fn boundary(error: Error) -> BusinessError {
    match error {
        Error::Business(error) => error,
        Error::Persistence(_) => unavailable(),
    }
}

/// Clock pinned to the approve command's `now` (the runner passes the
/// same instant it stamps on the receipt).
struct FixedClock(i64);

impl Clock for FixedClock {
    fn now(&self) -> TimestampMillis {
        TimestampMillis::new(self.0)
    }
}

/// TS `proportional(total, numerator, denominator)`: half-up scaled
/// share, refusing out-of-capacity evidence.
pub(crate) fn proportional(total: i64, numerator: i64, denominator: i64) -> Result<i64, Error> {
    if denominator <= 0 || numerator < 0 || numerator > denominator {
        return conflict(
            "RETURN_CARRYING_RECONCILIATION_REQUIRED",
            "Reconcile original return carrying evidence before posting.",
        );
    }
    let value = (BigInt::from(total) * BigInt::from(numerator) + BigInt::from(denominator / 2))
        / BigInt::from(denominator);
    i64::try_from(value).map_err(|_| {
        PgTransactionError::Business(BusinessError::new(
            FailureKind::Conflict,
            "RETURN_CARRYING_RECONCILIATION_REQUIRED",
            "Reconcile original return carrying evidence before posting.",
        ))
    })
}

/// TS `returnCompletionValues` credit/refund/FX split.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct CompletionValues {
    pub credited: i64,
    pub refund: i64,
    pub base_credited: i64,
    pub base_refund: i64,
    pub realized_fx: i64,
}

pub(crate) fn return_completion_values(
    total_minor: i64,
    base_credit_minor: i64,
    outstanding_minor: i64,
    base_outstanding_minor: i64,
) -> CompletionValues {
    let credited = total_minor.min(outstanding_minor);
    let refund = total_minor - credited;
    let share = |base: i64, part: i64, whole: i64| -> i64 {
        if whole == 0 {
            0
        } else {
            // `proportional` guards above already bound the inputs; the
            // TS helper returns 0 for a zero whole via its callers.
            proportional(base, part, whole).unwrap_or(0)
        }
    };
    let original_applied = if credited == total_minor {
        base_credit_minor
    } else {
        share(base_credit_minor, credited, total_minor)
    };
    let current_applied = if credited != 0 {
        share(base_outstanding_minor, credited, outstanding_minor)
    } else {
        0
    };
    CompletionValues {
        credited,
        refund,
        base_credited: current_applied,
        base_refund: base_credit_minor - original_applied,
        realized_fx: current_applied - original_applied,
    }
}

fn minor_decimal(minor: i64, scale: u8) -> Result<String, Error> {
    units_to_decimal(&BigInt::from(minor), scale).map_err(|_| {
        PgTransactionError::Business(BusinessError::new(
            FailureKind::InvalidInput,
            "RETURN_JOURNAL_AMOUNT_INVALID",
            "The return journal amount is invalid.",
        ))
    })
}

/// Authority bound to the one draft this port prepared (same pattern as
/// `commerce_goods_journal`): any drift between preparation and the
/// journal port revalidation refuses.
struct BoundAuthority {
    actor: FinanceActor,
    draft: JournalDraft,
}

impl JournalAuthority for BoundAuthority {
    type Error = PgTransactionError<JournalError>;

    async fn authorize(
        &mut self,
        actor: &FinanceActor,
        draft: &JournalDraft,
    ) -> Result<(), Self::Error> {
        let same_lines = draft.lines.len() == self.draft.lines.len()
            && draft
                .lines
                .iter()
                .zip(&self.draft.lines)
                .all(|(actual, expected)| {
                    actual.account_id == expected.account_id
                        && actual.debit == expected.debit
                        && actual.credit == expected.credit
                        && actual.description == expected.description
                        && actual.dimensions == expected.dimensions
                });
        if actor != &self.actor
            || !same_lines
            || draft.chart_id != self.draft.chart_id
            || draft.period_id != self.draft.period_id
            || draft.entry_date != self.draft.entry_date
            || draft.currency != self.draft.currency
            || draft.fx_rate != self.draft.fx_rate
            || draft.memo != self.draft.memo
            || draft.source_type != self.draft.source_type
            || draft.source_id != self.draft.source_id
            || draft.is_opening
        {
            return Err(JournalError {
                kind: FailureKind::Forbidden,
                code: "RETURN_JOURNAL_BINDING_REQUIRED",
                message: "Use the currently authorized return posting.".into(),
            }
            .into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct PreparedLine {
    account_id: String,
    debit: i64,
    credit: i64,
    base_debit: i64,
    base_credit: i64,
}

/// Prepare and persist one journal on the caller's unit (TS
/// `prepareJournal`): id `journal-{seed}`, number `J-{seed}`.
async fn post_journal(
    c: &mut PgConnection,
    actor: &FinanceActor,
    clock: &(impl Clock + Sync),
    draft: JournalDraft,
    seed: &str,
    status: JournalStatus,
) -> Result<(String, Vec<PreparedLine>), Error> {
    let rules = embedded_currency_rules().map_err(|_| {
        PgTransactionError::Business(BusinessError::new(
            FailureKind::InvalidInput,
            "RETURN_JOURNAL_CURRENCY_UNAVAILABLE",
            "The Finance currency rules are unavailable.",
        ))
    })?;
    let collation = FinanceCollation::english().map_err(|_| {
        PgTransactionError::Business(BusinessError::new(
            FailureKind::InvalidInput,
            "RETURN_JOURNAL_CURRENCY_UNAVAILABLE",
            "The Finance currency rules are unavailable.",
        ))
    })?;
    let mut authority = BoundAuthority {
        actor: actor.clone(),
        draft: draft.clone(),
    };
    let plan = {
        let mut ports =
            PgJournalPreparation::new(c, actor, &mut authority, clock, &rules, &collation)
                .map_err(journal_error)?;
        prepare_journal_with_seed(
            &mut ports,
            actor,
            &draft,
            &JournalIdentitySeed::from_seed(seed),
            status,
        )
        .await
        .map_err(journal_error)?
    };
    let lines: Vec<PreparedLine> = plan
        .amounts()
        .lines
        .iter()
        .map(|line| PreparedLine {
            account_id: line.account_id.clone(),
            debit: line.debit,
            credit: line.credit,
            base_debit: line.base_debit,
            base_credit: line.base_credit,
        })
        .collect();
    let journal_id = plan.journal_id().to_owned();
    PgJournalStore::new(actor.holding_id.clone(), actor.company_id.clone(), c)
        .persist(&plan)
        .await
        .map_err(journal_error)?;
    Ok((journal_id, lines))
}

#[derive(Clone, Debug)]
struct ReturnRow {
    fulfillment_id: String,
    invoice_id: String,
    kind: String,
    branch_id: Option<String>,
    department_id: Option<String>,
    warehouse_id: Option<String>,
    return_date: String,
    subtotal_minor: i64,
    tax_minor: i64,
    total_minor: i64,
    debit_account_id: String,
    credit_account_id: String,
    tax_account_id: Option<String>,
    invoice_currency: String,
    chart_id: String,
    party_id: String,
    credit_journal_id: Option<String>,
    stock_journal_id: Option<String>,
    goods_fx_journal_id: Option<String>,
    base_credit_minor: Option<i64>,
    outstanding_minor: i64,
    base_outstanding_minor: i64,
    invoice_version: i64,
    status: String,
}

async fn read_return_row(
    c: &mut PgConnection,
    company_id: &str,
    return_id: &str,
) -> Result<Option<ReturnRow>, Error> {
    let row = sqlx::query(
        "SELECT r.order_id,r.fulfillment_id,r.invoice_id,r.kind,r.branch_id,r.return_date,\
         r.subtotal_minor,r.tax_minor,r.total_minor,r.credit_journal_id,r.stock_journal_id,\
         r.goods_fx_journal_id,r.base_credit_minor,r.status,r.version,o.warehouse_id,o.department_id,\
         i.debit_account_id,i.credit_account_id,i.tax_account_id,i.currency AS invoice_currency,\
         i.party_id,i.outstanding_minor,i.base_outstanding_minor,i.version AS invoice_version,j.chart_id \
         FROM commerce_returns r \
         JOIN commerce_orders o ON o.id=r.order_id \
         JOIN finance_invoices i ON i.id=r.invoice_id \
         JOIN finance_journals j ON j.id=i.journal_id \
         WHERE r.id=$1 AND r.company_id=$2",
    )
    .bind(return_id)
    .bind(company_id)
    .fetch_optional(&mut *c)
    .await?;
    Ok(row.map(|r| ReturnRow {
        fulfillment_id: r.try_get("fulfillment_id").unwrap_or_default(),
        invoice_id: r.try_get("invoice_id").unwrap_or_default(),
        kind: r.try_get("kind").unwrap_or_default(),
        branch_id: r.try_get("branch_id").ok().flatten(),
        department_id: r.try_get("department_id").ok().flatten(),
        warehouse_id: r.try_get("warehouse_id").ok().flatten(),
        return_date: r.try_get("return_date").unwrap_or_default(),
        subtotal_minor: r.try_get("subtotal_minor").unwrap_or(0),
        tax_minor: r.try_get("tax_minor").unwrap_or(0),
        total_minor: r.try_get("total_minor").unwrap_or(0),
        debit_account_id: r.try_get("debit_account_id").unwrap_or_default(),
        credit_account_id: r.try_get("credit_account_id").unwrap_or_default(),
        tax_account_id: r.try_get("tax_account_id").ok().flatten(),
        invoice_currency: r.try_get("invoice_currency").unwrap_or_default(),
        chart_id: r.try_get("chart_id").unwrap_or_default(),
        party_id: r.try_get("party_id").unwrap_or_default(),
        credit_journal_id: r.try_get("credit_journal_id").ok().flatten(),
        stock_journal_id: r.try_get("stock_journal_id").ok().flatten(),
        goods_fx_journal_id: r.try_get("goods_fx_journal_id").ok().flatten(),
        base_credit_minor: r.try_get("base_credit_minor").ok().flatten(),
        outstanding_minor: r.try_get("outstanding_minor").unwrap_or(0),
        base_outstanding_minor: r.try_get("base_outstanding_minor").unwrap_or(0),
        invoice_version: r.try_get("invoice_version").unwrap_or(0),
        status: r.try_get("status").unwrap_or_default(),
    }))
}

#[derive(Clone, Debug)]
struct ReturnLine {
    id: String,
    fulfillment_line_id: String,
    product_id: String,
    quantity_milli: i64,
    value_minor: i64,
    expected_subtotal_minor: Option<i64>,
    item_type: String,
    condition_code: Option<String>,
    condition_note: Option<String>,
    quality_due_date: Option<String>,
}

#[derive(Clone, Copy, Debug)]
struct Posting {
    debit: i64,
    credit: i64,
}

/// TS `period()`: exactly one open Company period containing the date.
async fn open_period_id(
    c: &mut PgConnection,
    company_id: &str,
    date: &str,
) -> Result<String, Error> {
    let ids: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM finance_periods WHERE company_id=$1 AND start_date<=$2 \
         AND end_date>=$2 AND state='open'",
    )
    .bind(company_id)
    .bind(date)
    .fetch_all(&mut *c)
    .await?;
    if ids.len() != 1 {
        return conflict(
            "PERIOD_UNAVAILABLE",
            "Choose the accounting period when several open periods contain this date.",
        );
    }
    Ok(ids.into_iter().next().unwrap())
}

async fn read_return_lines(
    c: &mut PgConnection,
    return_id: &str,
) -> Result<Vec<ReturnLine>, Error> {
    let rows = sqlx::query(
        "SELECT rl.id,rl.fulfillment_line_id,rl.product_id,rl.quantity_milli,rl.value_minor,\
         rl.expected_subtotal_minor,rl.condition_code,rl.condition_note,rl.quality_due_date,ol.item_type \
         FROM commerce_return_lines rl \
         JOIN commerce_fulfillment_lines fl ON fl.id=rl.fulfillment_line_id \
         JOIN commerce_order_lines ol ON ol.id=fl.order_line_id \
         WHERE rl.return_id=$1 ORDER BY rl.ordinal",
    )
    .bind(return_id)
    .fetch_all(&mut *c)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| ReturnLine {
            id: r.try_get("id").unwrap_or_default(),
            fulfillment_line_id: r.try_get("fulfillment_line_id").unwrap_or_default(),
            product_id: r.try_get("product_id").unwrap_or_default(),
            quantity_milli: r.try_get("quantity_milli").unwrap_or(0),
            value_minor: r.try_get("value_minor").unwrap_or(0),
            expected_subtotal_minor: r.try_get("expected_subtotal_minor").ok().flatten(),
            item_type: r.try_get("item_type").unwrap_or_default(),
            condition_code: r.try_get("condition_code").ok().flatten(),
            condition_note: r.try_get("condition_note").ok().flatten(),
            quality_due_date: r.try_get("quality_due_date").ok().flatten(),
        })
        .collect())
}

#[derive(Clone, Debug)]
struct LotAllocation {
    id: String,
    lot_id: String,
    quantity_milli: i64,
    value_minor: i64,
    snapshot_quantity_milli: i64,
    snapshot_value_minor: i64,
    snapshot_version: i64,
}

async fn read_lot_allocations(
    c: &mut PgConnection,
    line_id: &str,
) -> Result<Vec<LotAllocation>, Error> {
    let rows = sqlx::query(
        "SELECT a.id,a.lot_id,a.quantity_milli,a.value_minor,a.snapshot_quantity_milli,\
         a.snapshot_value_minor,a.snapshot_version \
         FROM commerce_return_lot_allocations a WHERE a.return_line_id=$1 ORDER BY a.id",
    )
    .bind(line_id)
    .fetch_all(&mut *c)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| LotAllocation {
            id: r.try_get("id").unwrap_or_default(),
            lot_id: r.try_get("lot_id").unwrap_or_default(),
            quantity_milli: r.try_get("quantity_milli").unwrap_or(0),
            value_minor: r.try_get("value_minor").unwrap_or(0),
            snapshot_quantity_milli: r.try_get("snapshot_quantity_milli").unwrap_or(0),
            snapshot_value_minor: r.try_get("snapshot_value_minor").unwrap_or(0),
            snapshot_version: r.try_get("snapshot_version").unwrap_or(0),
        })
        .collect())
}

struct SnapshotReversal<'a> {
    company_id: &'a str,
    source_type: &'a str,
    source_id: &'a str,
    amount_kind: &'a str,
    transaction_date: &'a str,
    amount_units: i64,
    original: (&'a str, &'a str, &'a str),
    now: i64,
}

/// TS `snapshotMoneyReversal` (Finance `company-money.ts`): plan from the
/// original snapshot row (USD forced to 0, amount negated) and insert via
/// the retained `money_snapshot_insert3` shape.
async fn snapshot_money_reversal(
    c: &mut PgConnection,
    arg: SnapshotReversal<'_>,
) -> Result<(), Error> {
    let SnapshotReversal {
        company_id,
        source_type,
        source_id,
        amount_kind,
        transaction_date,
        amount_units,
        original,
        now,
    } = arg;
    if amount_units <= 0 {
        return invalid(
            "INVALID_REVERSAL_AMOUNT",
            "A reversal must have a positive amount in original minor units.",
            FailureKind::InvalidInput,
        );
    }
    let source = sqlx::query(
        "SELECT currency,currency_scale,amount_units::text AS amount_units,usd_units::text AS usd_units,\
         fx_rate_id,used_latest_fallback FROM money_transaction_snapshots \
         WHERE company_id=$1 AND source_type=$2 AND source_id=$3 AND amount_kind=$4",
    )
    .bind(company_id)
    .bind(original.0)
    .bind(original.1)
    .bind(original.2)
    .fetch_optional(&mut *c)
    .await?;
    let Some(source) = source else {
        return invalid(
            "MONEY_SOURCE_SNAPSHOT_NOT_FOUND",
            "The original money evidence is unavailable in this Company.",
            FailureKind::NotFound,
        );
    };
    let original_units: i64 = source
        .try_get::<String, _>("amount_units")
        .unwrap_or_default()
        .parse()
        .unwrap_or(0);
    let original_usd: i64 = source
        .try_get::<String, _>("usd_units")
        .unwrap_or_default()
        .parse()
        .unwrap_or(0);
    if original_units <= 0 || original_usd < 0 || amount_units > original_units {
        return invalid(
            "INVALID_REVERSAL_AMOUNT",
            "The reversal exceeds the positive original money evidence.",
            FailureKind::InvalidInput,
        );
    }
    sqlx::query(
        "INSERT INTO money_transaction_snapshots(company_id,source_type,source_id,amount_kind,\
         transaction_date,currency,currency_scale,amount_units,usd_units,fx_rate_id,\
         used_latest_fallback,captured_at,original_source_type,original_source_id,original_amount_kind) \
         VALUES($1,$2,$3,$4,$5::date,$6,$7,$8::numeric,$9::numeric,$10,$11,$12,$13,$14,$15)",
    )
    .bind(company_id)
    .bind(source_type)
    .bind(source_id)
    .bind(amount_kind)
    .bind(transaction_date)
    .bind(source.try_get::<String, _>("currency").unwrap_or_default())
    .bind(source.try_get::<i16, _>("currency_scale").unwrap_or(0))
    .bind((-amount_units).to_string())
    .bind("0")
    .bind(source.try_get::<Option<String>, _>("fx_rate_id").ok().flatten())
    .bind(source.try_get::<bool, _>("used_latest_fallback").unwrap_or(false))
    .bind(now)
    .bind(original.0)
    .bind(original.1)
    .bind(original.2)
    .execute(&mut *c)
    .await?;
    Ok(())
}

/// TS `receiptQualityHoldSteps` (Quality adapter): active spec witness,
/// hold insert, then the handoff notification fan-out.
#[allow(clippy::too_many_arguments)]
async fn quality_hold(
    c: &mut PgConnection,
    company_id: &str,
    user_id: &str,
    hold_id: &str,
    notify_key: &str,
    branch_id: &str,
    warehouse_id: &str,
    product_id: &str,
    lot_id: Option<&str>,
    quantity_milli: i64,
    reason: &str,
    due_date: &str,
    source_id: &str,
    now: i64,
) -> Result<(), Error> {
    if hold_id.is_empty() || product_id.is_empty() || quantity_milli <= 0 {
        return invalid(
            "CUSTOMER_RETURN_HOLD_INVALID",
            "Review the customer-return Quality hold request.",
            FailureKind::InvalidInput,
        );
    }
    let spec: Option<(String, i64)> = sqlx::query_as(
        "SELECT id::text,version::bigint FROM inventory_quality_specs \
         WHERE company_id=$1 AND product_id=$2 AND status='active' ORDER BY version DESC LIMIT 1",
    )
    .bind(company_id)
    .bind(product_id)
    .fetch_optional(&mut *c)
    .await?;
    sqlx::query(
        "INSERT INTO inventory_quality_holds(id,company_id,branch_id,warehouse_id,product_id,\
         reason,due_date,created_by,created_at,updated_at,lot_id,held_quantity_milli,source_type,\
         source_id,spec_id,spec_version,quantity_scope) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,'customer_return',$13,$14,$15,'partial')",
    )
    .bind(hold_id)
    .bind(company_id)
    .bind(branch_id)
    .bind(warehouse_id)
    .bind(product_id)
    .bind(reason)
    .bind(due_date)
    .bind(user_id)
    .bind(now)
    .bind(now)
    .bind(lot_id)
    .bind(quantity_milli)
    .bind(source_id)
    .bind(spec.as_ref().map(|v| v.0.as_str()))
    .bind(spec.as_ref().map(|v| v.1))
    .execute(&mut *c)
    .await?;
    sqlx::query(
        "INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at) \
         SELECT DISTINCT $1||'-'||a.user_id,h.company_id,a.user_id,'quality_hold',h.id,h.version,\
         'Quality handoff: review the source record',h.updated_at \
         FROM inventory_quality_holds h \
         JOIN assignments a ON ((a.company_id=h.company_id \
           AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=h.branch_id)) \
           AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
           AND iam_role_allows(a.role,a.company_id,CASE WHEN h.status IN ('awaiting_release','cancel_pending') \
             THEN 'quality.release' ELSE 'quality.inspect' END) \
           AND NOT iam_same_person(a.user_id,h.created_by,h.company_id) \
           AND (h.status<>'cancel_pending' OR NOT iam_same_person(a.user_id,h.cancel_requested_by,h.company_id)) \
           AND (h.status<>'awaiting_release' OR NOT iam_same_person(a.user_id,h.last_inspector,h.company_id)) \
           AND h.status NOT IN ('released','cancelled','disposed')) \
          OR (h.status IN ('released','cancelled','disposed') AND a.company_id=h.company_id \
           AND a.user_id=h.created_by \
           AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=h.branch_id)) \
           AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
           AND iam_role_allows(a.role,a.company_id,'quality.read'))) \
         WHERE h.id=$2 ON CONFLICT DO NOTHING",
    )
    .bind(notify_key)
    .bind(hold_id)
    .execute(&mut *c)
    .await?;
    Ok(())
}

/// Per-account base-carry allocation from TS `prepareReturnCredit`
/// (lines 199-226): each retained original account is consumed
/// proportionally, the control line must reproduce `base_credit`, and a
/// rounding difference moves only onto a non-control account that still
/// has source capacity.
#[derive(Clone, Debug)]
struct AccountTotals {
    account_id: String,
    transaction_amount: i64,
    base_amount: i64,
}

fn allocate_base_carry(
    prepared: &[PreparedLine],
    origin: &[AccountTotals],
    earlier: &[AccountTotals],
    control: &str,
    incoming: bool,
    base_credit: i64,
) -> Result<Vec<(i64, i64)>, Error> {
    #[derive(Clone)]
    struct Allocated {
        account_id: String,
        credit: i64,
        base_debit: i64,
        base_credit: i64,
        fully_consumed: bool,
        remaining_base: i64,
    }
    let mut allocated: Vec<Allocated> = Vec::new();
    for line in prepared {
        let transaction = line.credit - line.debit;
        let Some(source) = origin.iter().find(|r| r.account_id == line.account_id) else {
            return conflict(
                "RETURN_ACCOUNT_CARRYING_REQUIRED",
                "The credit must consume the original posted account and document amount.",
            );
        };
        let used = earlier.iter().find(|r| r.account_id == line.account_id);
        let previous_amount = used.map(|r| r.transaction_amount).unwrap_or(0);
        let previous_carrying = used.map(|r| r.base_amount).unwrap_or(0);
        let cumulative = previous_amount + transaction;
        let source_amount = source.transaction_amount;
        if source_amount == 0
            || transaction.signum() != source_amount.signum()
            || cumulative.signum() != source_amount.signum()
            || cumulative.unsigned_abs() > source_amount.unsigned_abs()
        {
            return conflict(
                "RETURN_ACCOUNT_CARRYING_REQUIRED",
                "The credit must consume the original posted account and document amount.",
            );
        }
        let carrying = source.base_amount.signum()
            * proportional(
                source.base_amount.unsigned_abs() as i64,
                cumulative.unsigned_abs() as i64,
                source_amount.unsigned_abs() as i64,
            )?
            - previous_carrying;
        if carrying != 0 && carrying.signum() != source_amount.signum() {
            return conflict(
                "RETURN_CARRYING_RECONCILIATION_REQUIRED",
                "Earlier account credits do not reconcile to the original posted source.",
            );
        }
        allocated.push(Allocated {
            account_id: line.account_id.clone(),
            credit: line.credit,
            base_debit: if line.debit != 0 {
                carrying.unsigned_abs() as i64
            } else {
                0
            },
            base_credit: if line.credit != 0 {
                carrying.unsigned_abs() as i64
            } else {
                0
            },
            fully_consumed: cumulative.unsigned_abs() == source_amount.unsigned_abs(),
            remaining_base: source.base_amount.unsigned_abs() as i64
                - previous_carrying.unsigned_abs() as i64
                - carrying.unsigned_abs() as i64,
        });
    }
    let control_line = allocated.iter().find(|l| l.account_id == control);
    let control_ok = control_line.is_some_and(|l| {
        (if incoming {
            l.base_credit
        } else {
            l.base_debit
        }) == base_credit
    });
    if !control_ok {
        return conflict(
            "RETURN_CARRYING_RECONCILIATION_REQUIRED",
            "Original control and retained account credits must agree.",
        );
    }
    let difference: i64 = allocated.iter().map(|l| l.base_debit - l.base_credit).sum();
    if difference != 0 {
        let mut candidates: Vec<usize> = allocated
            .iter()
            .enumerate()
            .filter(|(_, l)| l.account_id != control && !l.fully_consumed)
            .map(|(i, _)| i)
            .collect();
        candidates.sort_by(|&a, &b| {
            allocated[b]
                .remaining_base
                .cmp(&allocated[a].remaining_base)
                .then_with(|| {
                    (allocated[b].base_debit + allocated[b].base_credit)
                        .cmp(&(allocated[a].base_debit + allocated[a].base_credit))
                })
        });
        let mut applied = false;
        for index in candidates {
            let line = &allocated[index];
            let delta = if line.credit != 0 {
                difference
            } else {
                -difference
            };
            let amount = line.base_debit + line.base_credit + delta;
            if amount >= 0 && delta <= line.remaining_base {
                if line.credit != 0 {
                    allocated[index].base_credit += difference;
                } else {
                    allocated[index].base_debit -= difference;
                }
                applied = true;
                break;
            }
        }
        if !applied {
            return conflict(
                "RETURN_CARRYING_RECONCILIATION_REQUIRED",
                "Partial account rounding cannot consume more than the original source carrying.",
            );
        }
    }
    Ok(allocated
        .into_iter()
        .map(|l| (l.base_debit, l.base_credit))
        .collect())
}

struct OriginalControl {
    id: String,
    kind: String,
    currency: String,
    total_minor: i64,
    fx_rate_micros: i64,
    debit_account_id: String,
    credit_account_id: String,
    journal_id: String,
    chart_id: String,
    status: String,
    control_base: i64,
}

async fn read_original_control(
    c: &mut PgConnection,
    company_id: &str,
    invoice_id: &str,
) -> Result<Option<OriginalControl>, Error> {
    let row = sqlx::query(
        "SELECT i.id,i.kind,i.currency,i.total_minor,i.fx_rate_micros,i.debit_account_id,\
         i.credit_account_id,j.id AS journal_id,j.chart_id,j.status,\
         (SELECT COALESCE(SUM(CASE WHEN i.kind='receivable' THEN l.base_debit_minor-l.base_credit_minor \
           ELSE l.base_credit_minor-l.base_debit_minor END),0)::bigint \
          FROM finance_journal_lines l WHERE l.journal_id=j.id \
          AND l.account_id=CASE WHEN i.kind='receivable' THEN i.debit_account_id ELSE i.credit_account_id END) AS control_base \
         FROM finance_invoices i \
         JOIN finance_journals j ON j.id=i.journal_id AND j.company_id=i.company_id \
         JOIN finance_charts ch ON ch.id=j.chart_id \
         WHERE i.id=$1 AND i.company_id=$2",
    )
    .bind(invoice_id)
    .bind(company_id)
    .fetch_optional(&mut *c)
    .await?;
    Ok(row.map(|r| OriginalControl {
        id: r.try_get("id").unwrap_or_default(),
        kind: r.try_get("kind").unwrap_or_default(),
        currency: r.try_get("currency").unwrap_or_default(),
        total_minor: r.try_get("total_minor").unwrap_or(0),
        fx_rate_micros: r.try_get("fx_rate_micros").unwrap_or(0),
        debit_account_id: r.try_get("debit_account_id").unwrap_or_default(),
        credit_account_id: r.try_get("credit_account_id").unwrap_or_default(),
        journal_id: r.try_get("journal_id").unwrap_or_default(),
        chart_id: r.try_get("chart_id").unwrap_or_default(),
        status: r.try_get("status").unwrap_or_default(),
        control_base: r.try_get("control_base").ok().flatten().unwrap_or(0),
    }))
}

struct CreditOutcome {
    journal_id: String,
    base_credit_minor: i64,
    base_postings: Vec<(String, i64, i64)>,
}

/// TS `prepareReturnCredit`: post the draft credit journal, rewrite each
/// line's base amounts to the allocated original carrying values, and
/// verify the base balance.
#[allow(clippy::too_many_arguments)]
async fn prepare_return_credit(
    c: &mut PgConnection,
    actor: &FinanceActor,
    clock: &(impl Clock + Sync),
    company_id: &str,
    invoice_id: &str,
    return_id: &str,
    key: &str,
    period_id: &str,
    entry_date: &str,
    postings: &[(String, Posting)],
) -> Result<CreditOutcome, Error> {
    let Some(original) = read_original_control(c, company_id, invoice_id).await? else {
        return conflict(
            "RETURN_ORIGINAL_CONTROL_REQUIRED",
            "The original posted invoice control value must be reconciled before crediting.",
        );
    };
    if original.status != "posted"
        || original.debit_account_id == original.credit_account_id
        || original.control_base <= 0
    {
        return conflict(
            "RETURN_ORIGINAL_CONTROL_REQUIRED",
            "The original posted invoice control value must be reconciled before crediting.",
        );
    }
    let incoming = original.kind == "receivable";
    let control = if incoming {
        original.debit_account_id.clone()
    } else {
        original.credit_account_id.clone()
    };
    let total = postings
        .iter()
        .find(|(account, _)| *account == control)
        .map(|(_, p)| if incoming { p.credit } else { p.debit });
    let Some(total) = total.filter(|v| *v > 0) else {
        return invalid(
            "RETURN_CONTROL_MAPPING_REQUIRED",
            "The credit note must reverse the original invoice control account.",
            FailureKind::InvalidInput,
        );
    };
    let prior: (i64, i64) = sqlx::query_as(
        "SELECT COALESCE(SUM(r.total_minor),0)::bigint, \
         COALESCE(SUM((SELECT SUM(CASE WHEN $1 THEN l.base_credit_minor-l.base_debit_minor \
           ELSE l.base_debit_minor-l.base_credit_minor END) \
           FROM finance_journal_lines l WHERE l.journal_id=r.credit_journal_id AND l.account_id=$2)),0)::bigint \
         FROM commerce_returns r WHERE r.invoice_id=$3 AND r.id<>$4 AND r.status IN ('approved','posted')",
    )
    .bind(incoming)
    .bind(&control)
    .bind(&original.id)
    .bind(return_id)
    .fetch_one(&mut *c)
    .await?;
    let base_credit =
        proportional(original.control_base, prior.0 + total, original.total_minor)? - prior.1;
    if base_credit < 0 {
        return conflict(
            "RETURN_CARRYING_RECONCILIATION_REQUIRED",
            "Earlier credits do not reconcile to the original invoice value.",
        );
    }
    let mut lines = Vec::new();
    for (account, posting) in postings
        .iter()
        .filter(|(_, p)| p.debit != 0 || p.credit != 0)
    {
        lines.push(JournalLineInput {
            account_id: account.clone(),
            description: None,
            debit: minor_decimal(posting.debit, 2)?,
            credit: minor_decimal(posting.credit, 2)?,
            dimensions: None,
        });
    }
    let draft = JournalDraft {
        chart_id: original.chart_id.clone(),
        period_id: period_id.to_owned(),
        entry_date: entry_date.to_owned(),
        currency: original.currency.clone(),
        fx_rate: Some(minor_decimal(original.fx_rate_micros, 6)?),
        is_opening: false,
        memo: format!("Original carrying-value return {return_id}"),
        source_type: if incoming {
            "credit_note".into()
        } else {
            "debit_note".into()
        },
        source_id: Some(return_id.to_owned()),
        lines,
    };
    let seed = format!("{key}:credit");
    let (journal_id, prepared) =
        post_journal(c, actor, clock, draft, &seed, JournalStatus::Draft).await?;
    let origin_rows: Vec<(String, i64, i64)> = sqlx::query_as(
        "SELECT account_id,COALESCE(SUM(debit_minor-credit_minor),0)::bigint,COALESCE(SUM(base_debit_minor-base_credit_minor),0)::bigint \
         FROM finance_journal_lines WHERE journal_id=$1 GROUP BY account_id",
    )
    .bind(&original.journal_id)
    .fetch_all(&mut *c)
    .await?;
    let origin: Vec<AccountTotals> = origin_rows
        .into_iter()
        .map(
            |(account_id, transaction_amount, base_amount)| AccountTotals {
                account_id,
                transaction_amount,
                base_amount,
            },
        )
        .collect();
    let earlier_rows: Vec<(String, i64, i64)> = sqlx::query_as(
        "SELECT l.account_id,COALESCE(SUM(l.credit_minor-l.debit_minor),0)::bigint,COALESCE(SUM(l.base_credit_minor-l.base_debit_minor),0)::bigint \
         FROM commerce_returns r \
         JOIN finance_journal_lines l ON l.journal_id=r.credit_journal_id \
         WHERE r.invoice_id=$1 AND r.id<>$2 AND r.status IN ('approved','posted') GROUP BY l.account_id",
    )
    .bind(&original.id)
    .bind(return_id)
    .fetch_all(&mut *c)
    .await?;
    let earlier: Vec<AccountTotals> = earlier_rows
        .into_iter()
        .map(
            |(account_id, transaction_amount, base_amount)| AccountTotals {
                account_id,
                transaction_amount,
                base_amount,
            },
        )
        .collect();
    let allocated = allocate_base_carry(
        &prepared,
        &origin,
        &earlier,
        &control,
        incoming,
        base_credit,
    )?;
    let mut base_postings = Vec::new();
    for (ordinal, line) in prepared.iter().enumerate() {
        let (base_debit, base_credit_line) = allocated[ordinal];
        sqlx::query(
            "UPDATE finance_journal_lines SET base_debit_minor=$1,base_credit_minor=$2 \
             WHERE journal_id=$3 AND ordinal=$4 AND account_id=$5",
        )
        .bind(base_debit)
        .bind(base_credit_line)
        .bind(&journal_id)
        .bind(ordinal as i64)
        .bind(&line.account_id)
        .execute(&mut *c)
        .await?;
        base_postings.push((line.account_id.clone(), base_debit, base_credit_line));
    }
    let balanced: bool = sqlx::query_scalar(
        "SELECT COALESCE(SUM(base_debit_minor),0)=COALESCE(SUM(base_credit_minor),0) \
         FROM finance_journal_lines WHERE journal_id=$1",
    )
    .bind(&journal_id)
    .fetch_one(&mut *c)
    .await?;
    if !balanced {
        return conflict(
            "RETURN_CARRYING_RECONCILIATION_REQUIRED",
            "Original control and retained account credits must agree.",
        );
    }
    Ok(CreditOutcome {
        journal_id,
        base_credit_minor: base_credit,
        base_postings,
    })
}

/// TS `prepareReturnGoodsFx`: reverse the original invoice goods-carrying
/// difference on the reviewed gain/loss account, as a draft journal.
#[allow(clippy::too_many_arguments)]
async fn prepare_return_goods_fx(
    c: &mut PgConnection,
    actor: &FinanceActor,
    clock: &(impl Clock + Sync),
    company_id: &str,
    invoice_id: &str,
    return_id: &str,
    key: &str,
    period_id: &str,
    entry_date: &str,
    stock_base: i64,
    clearing_account_id: &str,
    credit_postings: &[(String, i64, i64)],
) -> Result<Option<String>, Error> {
    let clearing_credit: i64 = credit_postings
        .iter()
        .filter(|(account, _, _)| account == clearing_account_id)
        .map(|(_, base_debit, base_credit)| base_credit - base_debit)
        .sum();
    let difference = clearing_credit - stock_base;
    if difference == 0 {
        return Ok(None);
    }
    let source = sqlx::query(
        "SELECT chart_id,stock_currency,clearing_account_id,gain_account_id,loss_account_id,adjustment_minor \
         FROM commerce_invoice_goods_carrying WHERE invoice_id=$1 AND company_id=$2",
    )
    .bind(invoice_id)
    .bind(company_id)
    .fetch_optional(&mut *c)
    .await?;
    let Some(source) = source else {
        return conflict(
            "RETURN_GOODS_FX_REVIEW_REQUIRED",
            "Review the original independently approved goods carrying and FX mappings before returning foreign stock.",
        );
    };
    if source
        .try_get::<String, _>("clearing_account_id")
        .unwrap_or_default()
        != clearing_account_id
    {
        return conflict(
            "RETURN_GOODS_FX_REVIEW_REQUIRED",
            "Review the original independently approved goods carrying and FX mappings before returning foreign stock.",
        );
    }
    let chart_id: String = source.try_get("chart_id").unwrap_or_default();
    let stock_currency: String = source.try_get("stock_currency").unwrap_or_default();
    let gain: Option<String> = source.try_get("gain_account_id").ok().flatten();
    let loss: Option<String> = source.try_get("loss_account_id").ok().flatten();
    for (account, category) in [
        (gain.as_deref(), "other_income"),
        (loss.as_deref(), "other_expense"),
    ] {
        let Some(account) = account.filter(|v| !v.is_empty()) else {
            return invalid(
                if category == "other_income" {
                    "FX_GAIN_ACCOUNT_REQUIRED"
                } else {
                    "FX_LOSS_ACCOUNT_REQUIRED"
                },
                "Review both functional-currency FX accounts before posting a foreign goods invoice.",
                FailureKind::InvalidInput,
            );
        };
        let valid: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM finance_accounts WHERE id=$1 AND company_id=$2 \
             AND chart_id=$3 AND currency=$4 AND category=$5 AND status='active')",
        )
        .bind(account)
        .bind(company_id)
        .bind(&chart_id)
        .bind(&stock_currency)
        .bind(category)
        .fetch_one(&mut *c)
        .await?;
        if !valid {
            return invalid(
                "FX_ACCOUNT_INVALID",
                "Use active realized FX gain and loss accounts in the original Company chart and functional currency.",
                FailureKind::InvalidInput,
            );
        }
    }
    let adjustment: i64 = source.try_get("adjustment_minor").unwrap_or(0);
    let account = if adjustment >= 0 { loss } else { gain }.unwrap_or_default();
    let amount = minor_decimal(difference.unsigned_abs() as i64, 2)?;
    let (debit_account, credit_account) = if difference > 0 {
        (clearing_account_id.to_owned(), account)
    } else {
        (account, clearing_account_id.to_owned())
    };
    let draft = JournalDraft {
        chart_id,
        period_id: period_id.to_owned(),
        entry_date: entry_date.to_owned(),
        currency: stock_currency,
        fx_rate: None,
        is_opening: false,
        memo: format!("Reverse original goods carrying · {return_id}"),
        source_type: "commerce_return_goods_fx".into(),
        source_id: Some(return_id.to_owned()),
        lines: vec![
            JournalLineInput {
                account_id: debit_account,
                description: None,
                debit: amount.clone(),
                credit: "0".into(),
                dimensions: None,
            },
            JournalLineInput {
                account_id: credit_account,
                description: None,
                debit: "0".into(),
                credit: amount,
                dimensions: None,
            },
        ],
    };
    let seed = format!("{key}:goods-fx");
    let (journal_id, _) = post_journal(c, actor, clock, draft, &seed, JournalStatus::Draft).await?;
    Ok(Some(journal_id))
}

/// TS `journalSteps` for the return stock journal: raw header + lines
/// insert (base = transaction), period/account guards inline.
#[allow(clippy::too_many_arguments)]
async fn post_stock_journal(
    c: &mut PgConnection,
    company_id: &str,
    user_id: &str,
    journal_id: &str,
    chart_id: &str,
    currency: &str,
    period_id: &str,
    date: &str,
    source: &str,
    source_id: &str,
    postings: &[(String, Posting)],
    now: i64,
) -> Result<(), Error> {
    let debit: i64 = postings.iter().map(|(_, p)| p.debit).sum();
    let credit: i64 = postings.iter().map(|(_, p)| p.credit).sum();
    if debit != credit {
        return invalid(
            "UNBALANCED_JOURNAL",
            "The journal is not balanced.",
            FailureKind::InvalidInput,
        );
    }
    let period_open: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM finance_periods WHERE id=$1 AND company_id=$2 \
         AND state='open' AND start_date<=$3 AND end_date>=$3)",
    )
    .bind(period_id)
    .bind(company_id)
    .bind(date)
    .fetch_one(&mut *c)
    .await?;
    if !period_open {
        return changed();
    }
    sqlx::query(
        "INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,\
         currency,source_type,source_id,memo,status,version,created_by,posted_by,posted_at,created_at,updated_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,'draft',1,$11,NULL,NULL,$12,$13)",
    )
    .bind(journal_id)
    .bind(company_id)
    .bind(chart_id)
    .bind(period_id)
    .bind(format!("GL-{}", &journal_id[journal_id.len().saturating_sub(36)..]))
    .bind(date)
    .bind(currency)
    .bind(source)
    .bind(source_id)
    .bind(format!("{source} {source_id}"))
    .bind(user_id)
    .bind(now)
    .bind(now)
    .execute(&mut *c)
    .await?;
    for (ordinal, (account, posting)) in postings
        .iter()
        .filter(|(_, p)| p.debit != 0 || p.credit != 0)
        .enumerate()
    {
        let ordinal = ordinal as i64;
        let valid: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM finance_accounts WHERE id=$1 AND company_id=$2 \
             AND chart_id=$3 AND status='active')",
        )
        .bind(account)
        .bind(company_id)
        .bind(chart_id)
        .fetch_one(&mut *c)
        .await?;
        if !valid {
            return changed();
        }
        sqlx::query(
            "INSERT INTO finance_journal_lines(id,journal_id,account_id,debit_minor,credit_minor,\
             base_debit_minor,base_credit_minor,ordinal) VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
        )
        .bind(format!("{journal_id}-{ordinal}"))
        .bind(journal_id)
        .bind(account)
        .bind(posting.debit)
        .bind(posting.credit)
        .bind(posting.debit)
        .bind(posting.credit)
        .bind(ordinal)
        .execute(&mut *c)
        .await?;
    }
    Ok(())
}

/// Full TS approve effect sequence (`commerce.ts:1568-1627`), minus the
/// attachment evidence binding and the return-row status/version update,
/// which stay with the retained Commerce service in the same unit.
async fn approve_effects(
    c: &mut PgConnection,
    actor: &FinanceActor,
    returns_actor: &CommerceReturnsActor,
    return_id: &str,
    key: &str,
    now: i64,
) -> Result<CommerceReturnsApprovedJournals, Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("COMMERCE_RETURN_TRANSACTION_REQUIRED").into());
    }
    let clock = FixedClock(now);
    let company_id = returns_actor.company_id.clone();
    let Some(row) = read_return_row(c, &company_id, return_id).await? else {
        return invalid(
            "RETURN_NOT_FOUND",
            "Return request not found.",
            FailureKind::NotFound,
        );
    };
    // Owner row locks (return update + invoice row) before any posting.
    sqlx::query("SELECT id FROM commerce_returns WHERE id=$1 FOR UPDATE")
        .bind(return_id)
        .execute(&mut *c)
        .await?;
    sqlx::query("SELECT id FROM finance_invoices WHERE id=$1 FOR UPDATE")
        .bind(&row.invoice_id)
        .execute(&mut *c)
        .await?;
    let incoming = row.kind == "customer_return";
    let lines = read_return_lines(c, return_id).await?;
    let has_stock = lines.iter().any(|l| l.item_type != "service");
    // Original fulfillment goods journal + its two posting accounts.
    let original = if has_stock {
        sqlx::query(
            "SELECT j.id,j.chart_id,j.currency,j.status,c.base_currency \
             FROM commerce_fulfillments f \
             JOIN finance_journals j ON j.id=f.journal_id \
             JOIN finance_charts c ON c.id=j.chart_id \
             WHERE f.id=$1 AND j.company_id=$2",
        )
        .bind(&row.fulfillment_id)
        .bind(&company_id)
        .fetch_optional(&mut *c)
        .await?
    } else {
        None
    };
    let mut debit_account: Option<String> = None;
    let mut credit_account: Option<String> = None;
    let mut original_chart: Option<String> = None;
    let mut original_currency: Option<String> = None;
    if let Some(o) = &original {
        let journal_id: String = o.try_get("id").unwrap_or_default();
        original_chart = Some(o.try_get("chart_id").unwrap_or_default());
        original_currency = Some(o.try_get("base_currency").unwrap_or_default());
        let status: String = o.try_get("status").unwrap_or_default();
        let orig_lines: Vec<(String, i64, i64)> = sqlx::query_as(
            "SELECT account_id,debit_minor,credit_minor FROM finance_journal_lines \
             WHERE journal_id=$1 ORDER BY ordinal",
        )
        .bind(&journal_id)
        .fetch_all(&mut *c)
        .await?;
        debit_account = orig_lines
            .iter()
            .find(|(_, debit, _)| *debit > 0)
            .map(|(a, _, _)| a.clone());
        credit_account = orig_lines
            .iter()
            .find(|(_, _, credit)| *credit > 0)
            .map(|(a, _, _)| a.clone());
        if status != "posted"
            || orig_lines.len() != 2
            || debit_account.is_none()
            || credit_account.is_none()
        {
            return conflict(
                "ORIGINAL_POSTING_REVIEW_REQUIRED",
                "Review the original posted goods journal before reversing its stock value.",
            );
        }
    } else if has_stock {
        return conflict(
            "ORIGINAL_POSTING_REVIEW_REQUIRED",
            "Review the original posted goods journal before reversing its stock value.",
        );
    }
    let chart_currency: Option<String> = sqlx::query_scalar(
        "SELECT base_currency FROM finance_charts WHERE id=$1 AND company_id=$2",
    )
    .bind(&row.chart_id)
    .bind(&company_id)
    .fetch_optional(&mut *c)
    .await?;
    let config_chart = original_chart
        .clone()
        .unwrap_or_else(|| row.chart_id.clone());
    let config_currency = original_currency
        .clone()
        .or(chart_currency)
        .unwrap_or_else(|| row.invoice_currency.clone());
    let inventory_account: Option<String> = if incoming {
        credit_account.clone()
    } else {
        debit_account.clone()
    };
    let clearing_account: Option<String> = credit_account.clone();
    let period_id = open_period_id(c, &company_id, &row.return_date).await?;
    let value: i64 = lines.iter().map(|l| l.value_minor).sum();
    let stock_journal_id = if has_stock {
        Some(format!("return-{key}-stock"))
    } else {
        None
    };
    let stock_postings: Vec<(String, Posting)> = if incoming {
        vec![
            (
                inventory_account.clone().unwrap_or_default(),
                Posting {
                    debit: value,
                    credit: 0,
                },
            ),
            (
                debit_account.clone().unwrap_or_default(),
                Posting {
                    debit: 0,
                    credit: value,
                },
            ),
        ]
    } else {
        vec![
            (
                clearing_account.clone().unwrap_or_default(),
                Posting {
                    debit: value,
                    credit: 0,
                },
            ),
            (
                inventory_account.clone().unwrap_or_default(),
                Posting {
                    debit: 0,
                    credit: value,
                },
            ),
        ]
    };
    // Credit postings (TS 1579), with the supplier matched-bill variant.
    let mut credit_postings: Vec<(String, Posting)> = if incoming {
        let mut v = vec![(
            row.credit_account_id.clone(),
            Posting {
                debit: row.subtotal_minor,
                credit: 0,
            },
        )];
        if row.tax_minor != 0 {
            v.push((
                row.tax_account_id.clone().unwrap_or_default(),
                Posting {
                    debit: row.tax_minor,
                    credit: 0,
                },
            ));
        }
        v.push((
            row.debit_account_id.clone(),
            Posting {
                debit: 0,
                credit: row.total_minor,
            },
        ));
        v
    } else {
        let mut v = vec![(
            row.credit_account_id.clone(),
            Posting {
                debit: row.total_minor,
                credit: 0,
            },
        )];
        v.push((
            row.debit_account_id.clone(),
            Posting {
                debit: 0,
                credit: row.subtotal_minor,
            },
        ));
        if row.tax_minor != 0 {
            v.push((
                row.tax_account_id.clone().unwrap_or_default(),
                Posting {
                    debit: 0,
                    credit: row.tax_minor,
                },
            ));
        }
        v
    };
    if !incoming {
        let matched = sqlx::query(
            "SELECT payable_account_id,clearing_account_id,variance_account_id,tax_account_id \
             FROM procurement_bill_matches WHERE invoice_id=$1 AND company_id=$2 AND status='posted'",
        )
        .bind(&row.invoice_id)
        .bind(&company_id)
        .fetch_optional(&mut *c)
        .await?;
        if let Some(m) = matched {
            if lines.iter().any(|l| l.expected_subtotal_minor.is_none()) {
                return conflict(
                    "RETURN_GOODS_VALUATION_REVIEW_REQUIRED",
                    "Reconcile the original document-price basis before returning historical foreign goods.",
                );
            }
            let expected: i64 = lines
                .iter()
                .map(|l| l.expected_subtotal_minor.unwrap_or(0))
                .sum();
            let variance = row.subtotal_minor - expected;
            let variance_account: Option<String> = m.try_get("variance_account_id").ok().flatten();
            if variance != 0 && variance_account.is_none() {
                return conflict(
                    "RETURN_VARIANCE_REVIEW_REQUIRED",
                    "Review the original supplier price variance before returning goods.",
                );
            }
            let mut v = vec![(
                m.try_get::<String, _>("payable_account_id")
                    .unwrap_or_default(),
                Posting {
                    debit: row.total_minor,
                    credit: 0,
                },
            )];
            if expected != 0 {
                v.push((
                    m.try_get::<String, _>("clearing_account_id")
                        .unwrap_or_default(),
                    Posting {
                        debit: 0,
                        credit: expected,
                    },
                ));
            }
            if variance != 0 {
                v.push((
                    variance_account.clone().unwrap_or_default(),
                    Posting {
                        debit: if variance < 0 { -variance } else { 0 },
                        credit: if variance > 0 { variance } else { 0 },
                    },
                ));
            }
            if row.tax_minor != 0 {
                v.push((
                    m.try_get::<String, _>("tax_account_id").unwrap_or_default(),
                    Posting {
                        debit: 0,
                        credit: row.tax_minor,
                    },
                ));
            }
            credit_postings = v;
        }
    }
    let credit = prepare_return_credit(
        c,
        actor,
        &clock,
        &company_id,
        &row.invoice_id,
        return_id,
        key,
        &period_id,
        &row.return_date,
        &credit_postings,
    )
    .await?;
    let goods_fx = if incoming {
        None
    } else {
        prepare_return_goods_fx(
            c,
            actor,
            &clock,
            &company_id,
            &row.invoice_id,
            return_id,
            key,
            &period_id,
            &row.return_date,
            value,
            clearing_account.as_deref().unwrap_or(""),
            &credit.base_postings,
        )
        .await?
    };
    // Supplier-reservation guard (TS guardRule7 step).
    let reserved: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM finance_supplier_instructions \
         WHERE invoice_id=$1 AND status IN ('reserved','exported','unknown'))",
    )
    .bind(&row.invoice_id)
    .fetch_one(&mut *c)
    .await?;
    if reserved {
        return changed();
    }
    snapshot_money_reversal(
        c,
        SnapshotReversal {
            company_id: &company_id,
            source_type: "commerce_return",
            source_id: return_id,
            amount_kind: "credit_total",
            transaction_date: &row.return_date,
            amount_units: row.total_minor,
            original: ("finance_invoice", &row.invoice_id, "total"),
            now,
        },
    )
    .await?;
    if let Some(stock_id) = &stock_journal_id {
        post_stock_journal(
            c,
            &company_id,
            actor.user_id.as_str(),
            stock_id,
            &config_chart,
            &config_currency,
            &period_id,
            &row.return_date,
            &format!("{}_stock", row.kind),
            return_id,
            &stock_postings,
            now,
        )
        .await?;
    }
    let warehouse_id = row.warehouse_id.clone().unwrap_or_default();
    let branch_id = row.branch_id.clone().unwrap_or_default();
    for (index, line) in lines.iter().enumerate() {
        if line.item_type == "service" {
            continue;
        }
        if line.value_minor > 0 {
            snapshot_money_reversal(
                c,
                SnapshotReversal {
                    company_id: &company_id,
                    source_type: "commerce_return_line",
                    source_id: &line.id,
                    amount_kind: "stock_value",
                    transaction_date: &row.return_date,
                    amount_units: line.value_minor,
                    original: (
                        "commerce_fulfillment_line",
                        &line.fulfillment_line_id,
                        "stock_value",
                    ),
                    now,
                },
            )
            .await?;
        }
        let stock = sqlx::query(
            "SELECT quantity_milli,value_minor,version FROM commerce_stock \
             WHERE warehouse_id=$1 AND product_id=$2",
        )
        .bind(&warehouse_id)
        .bind(&line.product_id)
        .fetch_optional(&mut *c)
        .await?;
        let Some(stock) = stock else {
            return conflict(
                "STOCK_NOT_FOUND",
                "Stock record is unavailable for this return.",
            );
        };
        let stock_qty: i64 = stock.try_get("quantity_milli").unwrap_or(0);
        let stock_value: i64 = stock.try_get("value_minor").unwrap_or(0);
        let stock_version: i64 = stock.try_get("version").unwrap_or(0);
        if !incoming && (stock_qty < line.quantity_milli || stock_value < line.value_minor) {
            return conflict(
                "INSUFFICIENT_RETURN_STOCK",
                "Supplier return quantity or value exceeds current stock.",
            );
        }
        // guardRule9: no later ledger movement for this warehouse/product.
        let later: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM inventory_ledger WHERE warehouse_id=$1 \
             AND product_id=$2 AND movement_date>$3::text)",
        )
        .bind(&warehouse_id)
        .bind(&line.product_id)
        .bind(&row.return_date)
        .fetch_one(&mut *c)
        .await?;
        if later {
            return changed();
        }
        // guardRule10: stock version still the snapshot just read.
        let signed_qty = if incoming {
            line.quantity_milli
        } else {
            -line.quantity_milli
        };
        let signed_value = if incoming {
            line.value_minor
        } else {
            -line.value_minor
        };
        let updated = sqlx::query(
            "UPDATE commerce_stock SET quantity_milli=quantity_milli+$1,value_minor=value_minor+$2,\
             version=version+1 WHERE warehouse_id=$3 AND product_id=$4 AND version=$5",
        )
        .bind(signed_qty)
        .bind(signed_value)
        .bind(&warehouse_id)
        .bind(&line.product_id)
        .bind(stock_version)
        .execute(&mut *c)
        .await?
        .rows_affected();
        if updated != 1 {
            return changed();
        }
        sqlx::query(
            "INSERT INTO commerce_return_stock_moves(id,return_id,warehouse_id,product_id,\
             quantity_milli,value_minor,movement_date,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
        )
        .bind(format!("{return_id}-{index}"))
        .bind(return_id)
        .bind(&warehouse_id)
        .bind(&line.product_id)
        .bind(signed_qty)
        .bind(signed_value)
        .bind(&row.return_date)
        .bind(now)
        .execute(&mut *c)
        .await?;
        let lots = read_lot_allocations(c, &line.id).await?;
        for (lot_index, lot) in lots.iter().enumerate() {
            if lot.snapshot_version == 0 {
                let exists: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM inventory_lot_balances WHERE lot_id=$1 AND warehouse_id=$2)",
                )
                .bind(&lot.lot_id)
                .bind(&warehouse_id)
                .fetch_one(&mut *c)
                .await?;
                if exists {
                    return changed();
                }
            } else {
                let exists: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM inventory_lot_balances WHERE lot_id=$1 \
                     AND warehouse_id=$2 AND version=$3 AND quantity_milli=$4 AND value_minor=$5)",
                )
                .bind(&lot.lot_id)
                .bind(&warehouse_id)
                .bind(lot.snapshot_version)
                .bind(lot.snapshot_quantity_milli)
                .bind(lot.snapshot_value_minor)
                .fetch_one(&mut *c)
                .await?;
                if !exists {
                    return changed();
                }
            }
            if !incoming
                && (lot.snapshot_quantity_milli < lot.quantity_milli
                    || lot.snapshot_value_minor < lot.value_minor)
            {
                return conflict(
                    "RETURN_LOT_STOCK_UNAVAILABLE",
                    "The selected supplier-return lot quantity or value is no longer available.",
                );
            }
            if incoming {
                sqlx::query(
                    "INSERT INTO inventory_lot_balances(lot_id,warehouse_id,quantity_milli,value_minor) \
                     VALUES($1,$2,$3,$4) ON CONFLICT(lot_id,warehouse_id) DO UPDATE \
                     SET quantity_milli=inventory_lot_balances.quantity_milli+EXCLUDED.quantity_milli,\
                     value_minor=inventory_lot_balances.value_minor+EXCLUDED.value_minor,\
                     version=inventory_lot_balances.version+1",
                )
                .bind(&lot.lot_id)
                .bind(&warehouse_id)
                .bind(lot.quantity_milli)
                .bind(lot.value_minor)
                .execute(&mut *c)
                .await?;
                sqlx::query("UPDATE inventory_lots SET status='active' WHERE id=$1")
                    .bind(&lot.lot_id)
                    .execute(&mut *c)
                    .await?;
            } else {
                sqlx::query(
                    "UPDATE inventory_lot_balances SET quantity_milli=quantity_milli-$1,\
                     value_minor=value_minor-$2,version=version+1 WHERE lot_id=$3 AND warehouse_id=$4",
                )
                .bind(lot.quantity_milli)
                .bind(lot.value_minor)
                .bind(&lot.lot_id)
                .bind(&warehouse_id)
                .execute(&mut *c)
                .await?;
                sqlx::query(
                    "UPDATE inventory_lots SET status=CASE WHEN EXISTS(SELECT 1 FROM inventory_lot_balances \
                     WHERE lot_id=$1 AND quantity_milli>0) THEN 'active' ELSE 'returned' END WHERE id=$2",
                )
                .bind(&lot.lot_id)
                .bind(&lot.lot_id)
                .execute(&mut *c)
                .await?;
            }
            sqlx::query(
                "INSERT INTO inventory_lot_moves(id,lot_id,warehouse_id,source_type,source_id,\
                 quantity_milli,value_minor,movement_date,created_by,created_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10)",
            )
            .bind(format!("lot-return-{return_id}-{index}-{lot_index}"))
            .bind(&lot.lot_id)
            .bind(&warehouse_id)
            .bind(&row.kind)
            .bind(&lot.id)
            .bind(if incoming {
                lot.quantity_milli
            } else {
                -lot.quantity_milli
            })
            .bind(if incoming {
                lot.value_minor
            } else {
                -lot.value_minor
            })
            .bind(&row.return_date)
            .bind(&returns_actor.user_id)
            .bind(now)
            .execute(&mut *c)
            .await?;
            if incoming {
                let reason = format!(
                    "Customer return · {} · {}",
                    line.condition_code.as_deref().unwrap_or("null"),
                    line.condition_note.as_deref().unwrap_or("null")
                );
                quality_hold(
                    c,
                    &company_id,
                    &returns_actor.user_id,
                    &format!("quality-return-{key}-{index}-{lot_index}"),
                    &format!("{key}-quality-{index}-{lot_index}"),
                    &branch_id,
                    &warehouse_id,
                    &line.product_id,
                    Some(&lot.lot_id),
                    lot.quantity_milli,
                    &reason,
                    line.quality_due_date.as_deref().unwrap_or(""),
                    &lot.id,
                    now,
                )
                .await?;
            }
        }
        if incoming && lots.is_empty() {
            let reason = format!(
                "Customer return · {} · {}",
                line.condition_code.as_deref().unwrap_or("null"),
                line.condition_note.as_deref().unwrap_or("null")
            );
            quality_hold(
                c,
                &company_id,
                &returns_actor.user_id,
                &format!("quality-return-{key}-{index}"),
                &format!("{key}-quality-{index}"),
                &branch_id,
                &warehouse_id,
                &line.product_id,
                None,
                line.quantity_milli,
                &reason,
                line.quality_due_date.as_deref().unwrap_or(""),
                &line.id,
                now,
            )
            .await?;
        }
    }
    // Return-row fields the retained service does not set (TS
    // `prepareCommerceReturns4` minus its status/version update, which
    // the retained `decide_return` owns in the same unit).
    sqlx::query(
        "UPDATE commerce_returns SET base_credit_minor=$1,goods_fx_journal_id=$2 WHERE id=$3 AND company_id=$4",
    )
    .bind(credit.base_credit_minor)
    .bind(goods_fx.as_deref())
    .bind(return_id)
    .bind(&company_id)
    .execute(&mut *c)
    .await?;
    Ok(CommerceReturnsApprovedJournals {
        stock_journal_id,
        credit_journal_id: Some(credit.journal_id),
        base_credit_minor: Some(credit.base_credit_minor),
        goods_fx_journal_id: goods_fx,
    })
}

/// Complete-side writes (TS `completeCommerceReturn` minus the return
/// row/receipt, which the retained service owns): invoice credit
/// application, refund obligation + notification. Returns the
/// `(carried, outstanding, base_outstanding)` facts for the runner.
async fn complete_effects(
    c: &mut PgConnection,
    returns_actor: &CommerceReturnsActor,
    return_id: &str,
    now: i64,
) -> Result<(i64, i64, i64), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("COMMERCE_RETURN_TRANSACTION_REQUIRED").into());
    }
    let company_id = returns_actor.company_id.clone();
    let Some(row) = read_return_row(c, &company_id, return_id).await? else {
        return invalid(
            "RETURN_NOT_FOUND",
            "Return request not found.",
            FailureKind::NotFound,
        );
    };
    sqlx::query("SELECT id FROM finance_invoices WHERE id=$1 FOR UPDATE")
        .bind(&row.invoice_id)
        .execute(&mut *c)
        .await?;
    let incoming = row.kind == "customer_return";
    let control = if incoming {
        row.debit_account_id.clone()
    } else {
        row.credit_account_id.clone()
    };
    let Some(credit_journal_id) = row.credit_journal_id.clone() else {
        return conflict(
            "RETURN_CARRYING_RECONCILIATION_REQUIRED",
            "Reconcile the posted original credit-note control value before completion.",
        );
    };
    let carried: Option<i64> = sqlx::query_scalar(
        "SELECT COALESCE(SUM(CASE WHEN $1 THEN base_credit_minor-base_debit_minor \
         ELSE base_debit_minor-base_credit_minor END),0)::bigint \
         FROM finance_journal_lines WHERE journal_id=$2 AND account_id=$3",
    )
    .bind(incoming)
    .bind(&credit_journal_id)
    .bind(&control)
    .fetch_one(&mut *c)
    .await?;
    let Some(carried) = carried else {
        return conflict(
            "RETURN_CARRYING_RECONCILIATION_REQUIRED",
            "Reconcile the posted original credit-note control value before completion.",
        );
    };
    if carried < 0
        || row
            .base_credit_minor
            .is_some_and(|stored| stored != carried)
    {
        return conflict(
            "RETURN_CARRYING_RECONCILIATION_REQUIRED",
            "Reconcile the posted original credit-note control value before completion.",
        );
    }
    let values = return_completion_values(
        row.total_minor,
        carried,
        row.outstanding_minor,
        row.base_outstanding_minor,
    );
    if values.realized_fx != 0 {
        // The carrying trait receives no FX account selection or command
        // key (see module doc): fail closed exactly like the TS
        // missing-account branch until the lead extends the trait.
        let gain = if incoming {
            -values.realized_fx
        } else {
            values.realized_fx
        } > 0;
        return invalid(
            if gain {
                "FX_GAIN_ACCOUNT_REQUIRED"
            } else {
                "FX_LOSS_ACCOUNT_REQUIRED"
            },
            "Select the approved realized FX account to reconcile the current invoice carrying value.",
            FailureKind::InvalidInput,
        );
    }
    // Supplier-reservation + return-posted + journal-period guards.
    let reserved: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM finance_supplier_instructions \
         WHERE invoice_id=$1 AND status IN ('reserved','exported','unknown'))",
    )
    .bind(&row.invoice_id)
    .fetch_one(&mut *c)
    .await?;
    if reserved {
        return changed();
    }
    if row.status != "approved" {
        return changed();
    }
    let credit_posted: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM finance_journals WHERE id=$1 AND company_id=$2 AND status='posted')",
    )
    .bind(&credit_journal_id)
    .bind(&company_id)
    .fetch_one(&mut *c)
    .await?;
    let invoice_live: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM finance_invoices WHERE id=$1 AND company_id=$2 \
         AND status IN ('posted','partially_paid','paid') AND version=$3)",
    )
    .bind(&row.invoice_id)
    .bind(&company_id)
    .bind(row.invoice_version)
    .fetch_one(&mut *c)
    .await?;
    if !credit_posted || !invoice_live {
        return changed();
    }
    let periods_closed: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM finance_journals j JOIN finance_periods p ON p.id=j.period_id \
         WHERE j.id IN ($1,$2) AND (p.company_id<>$3 OR p.state<>'open'))",
    )
    .bind(row.stock_journal_id.as_deref())
    .bind(&credit_journal_id)
    .bind(&company_id)
    .fetch_one(&mut *c)
    .await?;
    if periods_closed {
        return changed();
    }
    if let Some(goods_fx_id) = &row.goods_fx_journal_id {
        let goods_open: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM finance_journals j JOIN finance_periods p ON p.id=j.period_id \
             WHERE j.id=$1 AND j.company_id=$2 AND j.status='posted' AND p.state='open')",
        )
        .bind(goods_fx_id)
        .bind(&company_id)
        .fetch_one(&mut *c)
        .await?;
        if !goods_open {
            return changed();
        }
    }
    // Invoice credit application (TS `prepareFinanceInvoices3`).
    let touched = sqlx::query(
        "UPDATE finance_invoices SET outstanding_minor=outstanding_minor-$1,\
         base_outstanding_minor=base_outstanding_minor-$2,\
         status=CASE WHEN outstanding_minor=$3 THEN 'paid' ELSE 'partially_paid' END,\
         version=version+1,updated_at=$4 WHERE id=$5",
    )
    .bind(values.credited)
    .bind(values.base_credited)
    .bind(values.credited)
    .bind(now)
    .bind(&row.invoice_id)
    .execute(&mut *c)
    .await?
    .rows_affected();
    if touched != 1 {
        return changed();
    }
    if values.refund != 0 {
        let refund_id = format!("refund-{return_id}");
        sqlx::query(
            "INSERT INTO finance_refund_obligations(id,company_id,branch_id,department_id,return_id,\
             invoice_id,party_id,direction,currency,chart_id,balance_account_id,amount_minor,\
             outstanding_minor,base_amount_minor,base_outstanding_minor,source_credit_journal_id,\
             created_by,created_at,updated_at) \
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19)",
        )
        .bind(&refund_id)
        .bind(&company_id)
        .bind(row.branch_id.as_deref())
        .bind(row.department_id.as_deref())
        .bind(return_id)
        .bind(&row.invoice_id)
        .bind(&row.party_id)
        .bind(if incoming { "outgoing" } else { "incoming" })
        .bind(&row.invoice_currency)
        .bind(&row.chart_id)
        .bind(if incoming {
            row.debit_account_id.as_str()
        } else {
            row.credit_account_id.as_str()
        })
        .bind(values.refund)
        .bind(values.refund)
        .bind(values.base_refund)
        .bind(values.base_refund)
        .bind(&credit_journal_id)
        .bind(&returns_actor.user_id)
        .bind(now)
        .bind(now)
        .execute(&mut *c)
        .await?;
        // Refund notification (approval audience, the collaboration
        // `finance_refund_notification_statement` eligibility for
        // `approval`). The trait carries no command key, so the
        // notification id prefix is return-derived until the lead
        // extends the trait (see module doc).
        sqlx::query(
            "INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,\
             record_version,message,created_at) \
             SELECT DISTINCT $1||'-'||a.user_id,o.company_id,a.user_id,'refund',o.id,o.version,$2,\
             floor(extract(epoch FROM clock_timestamp())*1000)::bigint \
             FROM finance_refund_obligations o \
             JOIN commerce_returns r ON r.id=o.return_id \
             LEFT JOIN finance_billing_corrections c ON c.id=o.billing_correction_id AND c.company_id=o.company_id \
             JOIN assignments a ON a.company_id=o.company_id \
             WHERE o.id=$3 AND a.user_id<>$4 \
             AND a.role IN ('holding_owner','finance_approver') \
             AND a.user_id<>o.created_by AND a.user_id<>COALESCE(r.requested_by,c.prepared_by) \
             AND a.revoked_at IS NULL \
             AND a.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint \
             AND a.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint \
             AND (a.scope_kind='holding' OR a.scope_kind='branch' AND a.scope_node_id=o.branch_id \
             OR a.scope_kind='department' AND a.scope_node_id=o.department_id)",
        )
        .bind(format!("commerce-return-complete-{return_id}"))
        .bind("Posted return requires independent refund approval")
        .bind(&refund_id)
        .bind(&returns_actor.user_id)
        .execute(&mut *c)
        .await?;
    }
    Ok((carried, row.outstanding_minor, row.base_outstanding_minor))
}

/// Builds the `FinanceActor` for one Commerce returns command from the
/// composition session. The mount supplies holding/assignment facts the
/// `CommerceReturnsActor` does not carry; a refusal fails closed.
pub type FinanceActorFor =
    Arc<dyn Fn(&CommerceReturnsActor) -> Result<FinanceActor, BusinessError> + Send + Sync>;

/// Real Finance journal + invoice ports for the Commerce returns
/// backend. One instance serves both traits; the mount passes clones
/// as the journal and invoice `Arc`s.
#[derive(Clone)]
pub struct FinanceCommerceReturnsJournal<C> {
    clock: Arc<C>,
    actor_for: FinanceActorFor,
}

impl<C> FinanceCommerceReturnsJournal<C> {
    pub fn new(clock: Arc<C>, actor_for: FinanceActorFor) -> Self {
        Self { clock, actor_for }
    }

    /// Production mount: project the returns actor's own
    /// holding/assignment facts onto the Finance actor.
    pub fn with_actor_projection(clock: Arc<C>) -> Self {
        Self::new(
            clock,
            Arc::new(|actor: &CommerceReturnsActor| {
                Ok(FinanceActor {
                    user_id: erpx_platform_shared_server::public::UserId::new(
                        actor.user_id.clone(),
                    )?,
                    holding_id: erpx_platform_shared_server::public::HoldingId::new(
                        actor.holding_id.clone(),
                    )?,
                    company_id: CompanyId::new(actor.company_id.clone())?,
                    assignment_id: erpx_platform_shared_server::public::AssignmentId::new(
                        actor.assignment_id.clone(),
                    )?,
                })
            }),
        )
    }
}

impl<C: Clock + Send + Sync + 'static> CommerceReturnsJournalPort
    for FinanceCommerceReturnsJournal<C>
{
    fn approve_journals<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a CommerceReturnsActor,
        return_id: &'a str,
        key: &'a str,
        now: i64,
    ) -> CommerceReturnsBackendFuture<'a, CommerceReturnsApprovedJournals> {
        Box::pin(async move {
            let finance_actor = (self.actor_for)(actor)?;
            approve_effects(connection, &finance_actor, actor, return_id, key, now)
                .await
                .map_err(boundary)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> CommerceReturnsInvoicePort
    for FinanceCommerceReturnsJournal<C>
{
    fn carrying<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a CommerceReturnsActor,
        return_id: &'a str,
    ) -> CommerceReturnsBackendFuture<'a, (i64, i64, i64)> {
        Box::pin(async move {
            let now = self.clock.now().get();
            complete_effects(connection, actor, return_id, now)
                .await
                .map_err(boundary)
        })
    }
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, PgTransactionError as TxError, load_migrations,
        migrate_database,
    };

    fn code(error: &Error) -> &'static str {
        match error {
            TxError::Business(error) => error.code,
            TxError::Persistence(error) => error.code,
        }
    }

    #[test]
    fn proportional_half_up_and_capacity() {
        assert_eq!(proportional(10000, 4000, 10000).unwrap(), 4000);
        assert_eq!(proportional(100, 1, 3).unwrap(), 33);
        assert_eq!(proportional(101, 1, 2).unwrap(), 51);
        assert_eq!(proportional(100, 3, 3).unwrap(), 100);
        for (total, num, den) in [(100, 4, 3), (100, -1, 3), (100, 1, 0)] {
            assert_eq!(
                code(&proportional(total, num, den).unwrap_err()),
                "RETURN_CARRYING_RECONCILIATION_REQUIRED"
            );
        }
    }

    #[test]
    fn completion_split_matches_ts() {
        // Full credit against a fully outstanding invoice.
        let v = return_completion_values(4000, 4000, 10000, 10000);
        assert_eq!(
            (
                v.credited,
                v.refund,
                v.base_credited,
                v.base_refund,
                v.realized_fx
            ),
            (4000, 0, 4000, 0, 0)
        );
        // Partial outstanding: remainder becomes the refund obligation.
        let v = return_completion_values(4000, 4000, 2500, 2500);
        assert_eq!(
            (
                v.credited,
                v.refund,
                v.base_credited,
                v.base_refund,
                v.realized_fx
            ),
            (2500, 1500, 2500, 1500, 0)
        );
        // Foreign invoice paid down at a moved rate realizes FX.
        let v = return_completion_values(1000, 35500, 500, 20000);
        assert_eq!(v.credited, 500);
        assert_eq!(v.base_credited, 20000);
        assert_eq!(v.realized_fx, 20000 - 17750);
    }

    fn line(account: &str, debit: i64, credit: i64) -> PreparedLine {
        PreparedLine {
            account_id: account.into(),
            debit,
            credit,
            base_debit: 0,
            base_credit: 0,
        }
    }

    fn totals(account: &str, transaction: i64, base: i64) -> AccountTotals {
        AccountTotals {
            account_id: account.into(),
            transaction_amount: transaction,
            base_amount: base,
        }
    }

    #[test]
    fn allocation_full_return_reverses_every_account() {
        // Original receivable invoice: Dr control 10000, Cr revenue 9000, Cr tax 1000 (base = transaction).
        let prepared = vec![
            line("revenue", 9000, 0),
            line("tax", 1000, 0),
            line("control", 0, 10000),
        ];
        let origin = vec![
            totals("control", 10000, 10000),
            totals("revenue", -9000, -9000),
            totals("tax", -1000, -1000),
        ];
        let allocated =
            allocate_base_carry(&prepared, &origin, &[], "control", true, 10000).unwrap();
        assert_eq!(allocated, vec![(9000, 0), (1000, 0), (0, 10000)]);
    }

    #[test]
    fn allocation_partial_rounding_moves_the_cent() {
        // Base 100 over transaction 333: a 111 partial return carries
        // round-half-up(100*111/333)=33 on control; lines must balance.
        let prepared = vec![line("revenue", 111, 0), line("control", 0, 111)];
        let origin = vec![totals("control", 333, 100), totals("revenue", -333, -100)];
        let base_credit = proportional(100, 111, 333).unwrap();
        let allocated =
            allocate_base_carry(&prepared, &origin, &[], "control", true, base_credit).unwrap();
        let (bd, bc): (i64, i64) = allocated
            .iter()
            .fold((0, 0), |(d, c), l| (d + l.0, c + l.1));
        assert_eq!(bd, bc);
        assert_eq!(allocated[1], (0, base_credit));
    }

    #[test]
    fn allocation_refuses_unknown_account_and_control_mismatch() {
        let prepared = vec![line("mystery", 100, 0), line("control", 0, 100)];
        let origin = vec![totals("control", 100, 100)];
        assert_eq!(
            code(&allocate_base_carry(&prepared, &origin, &[], "control", true, 100).unwrap_err()),
            "RETURN_ACCOUNT_CARRYING_REQUIRED"
        );
        let prepared = vec![line("revenue", 100, 0), line("control", 0, 100)];
        let origin = vec![totals("control", 100, 100), totals("revenue", -100, -100)];
        assert_eq!(
            code(&allocate_base_carry(&prepared, &origin, &[], "control", true, 99).unwrap_err()),
            "RETURN_CARRYING_RECONCILIATION_REQUIRED"
        );
    }

    struct FixedClock2(i64);
    impl Clock for FixedClock2 {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(self.0)
        }
    }

    fn returns_actor(user_id: &str) -> CommerceReturnsActor {
        CommerceReturnsActor {
            user_id: user_id.into(),
            person_user_ids: Vec::new(),
            company_id: "company".into(),
            holding_id: "h001".into(),
            assignment_id: "assignment".into(),
            branch_id: None,
            department_id: None,
            sales: true,
            purchase: true,
            approve: true,
            finance_approve: true,
        }
    }

    fn port() -> FinanceCommerceReturnsJournal<FixedClock2> {
        FinanceCommerceReturnsJournal::with_actor_projection(Arc::new(FixedClock2(
            1_800_000_000_000,
        )))
    }

    async fn setup(pool: &DatabasePool) {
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
             INSERT INTO finance_charts(id,company_id,name,base_currency,status,created_by,created_at,updated_at) VALUES('chart-1','company','Chart','THB','active','creator',0,0);\
             INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,currency,status,created_at,updated_at) VALUES\
             ('control','chart-1','company','100','Receivable','asset','THB','active',0,0),\
             ('revenue','chart-1','company','400','Revenue','revenue','THB','active',0,0),\
             ('inventory','chart-1','company','130','Inventory','asset','THB','active',0,0),\
             ('cogs','chart-1','company','500','COGS','expense','THB','active',0,0);\
             INSERT INTO finance_periods(id,company_id,name,start_date,end_date,state,created_at) VALUES('period-1','company','2026','2026-01-01','2026-12-31','open',0);\
             INSERT INTO finance_parties(id,company_id,kind,code,name,currency,payment_terms_days,credit_limit_minor,status,version,created_at,updated_at) VALUES\
             ('party-1','company','customer','C1','Customer','THB',30,0,'active',1,1,1);\
             INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,fx_rate_micros,source_type,source_id,memo,status,version,created_by,created_at,updated_at) VALUES\
             ('inv-journal','company','chart-1','period-1','J-INV','2026-11-01','THB',1000000,'invoice','inv-1','Invoice','posted',1,'creator',0,0),\
             ('goods-journal','company','chart-1','period-1','J-GOODS','2026-11-01','THB',1000000,'delivery','ful-1','Delivery','posted',1,'creator',0,0);\
             INSERT INTO finance_journal_lines(id,journal_id,account_id,debit_minor,credit_minor,base_debit_minor,base_credit_minor,ordinal) VALUES\
             ('inv-journal-0','inv-journal','control',10000,0,10000,0,0),\
             ('inv-journal-1','inv-journal','revenue',0,10000,0,10000,1),\
             ('goods-journal-0','goods-journal','cogs',10000,0,10000,0,0),\
             ('goods-journal-1','goods-journal','inventory',0,10000,0,10000,1);\
             INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,tax_minor,total_minor,base_total_minor,outstanding_minor,base_outstanding_minor,fx_rate_micros,journal_id,debit_account_id,credit_account_id,created_by,created_at,updated_at,status) VALUES\
             ('inv-1','company','party-1','receivable','I-1','2026-11-01','2026-11-02','THB',10000,0,10000,10000,10000,10000,1000000,'inv-journal','control','revenue','creator',0,0,'posted');\
             INSERT INTO commerce_products(id,company_id,sku,name,price_minor,tracking_mode) VALUES('product','company','P1','Product',1000,'none');\
             INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name) VALUES('warehouse','company','branch','W1','Warehouse');\
             INSERT INTO commerce_stock(warehouse_id,product_id,quantity_milli,value_minor,version) VALUES('warehouse','product',6000,7500,1);\
             INSERT INTO commerce_orders(id,company_id,branch_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,subtotal_minor,tax_minor,created_by,created_at,updated_at) VALUES\
             ('so-1','company','branch','sales','SO-1','party-1','warehouse','THB','2026-11-01','2026-11-02',10000,0,'creator',0,0);\
             INSERT INTO commerce_order_lines(id,order_id,product_id,description,quantity_milli,price_minor,tax_bps,subtotal_minor,tax_minor,ordinal) VALUES\
             ('so-line-1','so-1','product','Line',10000,1000,0,10000,0,0);\
             INSERT INTO commerce_fulfillments(id,order_id,number,fulfillment_date,created_by,created_at,version,invoice_id,journal_id) VALUES\
             ('ful-1','so-1','SF-1','2026-11-01','creator',0,1,'inv-1','goods-journal');\
             INSERT INTO commerce_fulfillment_lines(id,fulfillment_id,order_line_id,quantity_milli,value_minor,subtotal_minor,tax_minor) VALUES\
             ('ful-line-1','ful-1','so-line-1',10000,10000,10000,0);\
             INSERT INTO commerce_returns(id,company_id,branch_id,order_id,fulfillment_id,invoice_id,kind,number,return_date,reason,status,subtotal_minor,tax_minor,total_minor,version,requested_by,created_at,updated_at) VALUES\
             ('ret-1','company','branch','so-1','ful-1','inv-1','customer_return','RET-1','2026-11-03','reason','requested',4000,0,4000,1,'creator',0,0),\
             ('ret-2','company','branch','so-1','ful-1','inv-1','customer_return','RET-2','2026-11-04','reason','requested',4000,0,4000,1,'creator',0,0);\
             INSERT INTO commerce_return_lines(id,return_id,fulfillment_line_id,product_id,quantity_milli,value_minor,subtotal_minor,tax_minor,ordinal,condition_code,condition_note,quality_due_date,expected_subtotal_minor) VALUES\
             ('ret-1-line-0','ret-1','ful-line-1','product',4000,2500,4000,0,0,'damaged','Cracked screen','2026-11-20',4000),\
             ('ret-2-line-0','ret-2','ful-line-1','product',4000,2500,4000,0,0,'damaged','Cracked screen','2026-11-20',4000);\
             INSERT INTO money_transaction_snapshots(company_id,source_type,source_id,amount_kind,transaction_date,currency,currency_scale,amount_units,usd_units,fx_rate_id,used_latest_fallback,captured_at) VALUES\
             ('company','finance_invoice','inv-1','total','2026-11-01','THB',2,10000,10000,NULL,false,1),\
             ('company','commerce_fulfillment_line','ful-line-1','stock_value','2026-11-01','THB',2,10000,10000,NULL,false,1)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn approve_and_complete_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        super::fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            use erpx_commerce_server::public::commerce_returns_backend::{
                CommerceReturnsTx, PgCommerceReturnsTx,
            };
            use std::sync::Arc as StdArc;
            let journal = StdArc::new(port());
            let tx = PgCommerceReturnsTx::new(pool.clone(), journal.clone(), journal);
            let now = 1_700_000_000_000_i64;
            let decide_body = serde_json::json!({"expectedVersion":1,"reason":"Checked the returned goods"});
            let approved = tx
                .decide_return(&returns_actor("approver"), "ret-1", true, &decide_body, "approve-key-0001", now)
                .await
                .unwrap();
            assert_eq!(approved["status"], "approved");
            assert_eq!(approved["stockJournalId"], "return-approve-key-0001-stock");
            assert_eq!(approved["creditJournalId"], "journal-approve-key-0001:credit");
            let (base_credit, stock_qty, stock_value): (i64, i64, i64) = sqlx::query_as(
                "SELECT (SELECT base_credit_minor FROM commerce_returns WHERE id='ret-1'),\
                 (SELECT quantity_milli FROM commerce_stock WHERE warehouse_id='warehouse' AND product_id='product'),\
                 (SELECT value_minor FROM commerce_stock WHERE warehouse_id='warehouse' AND product_id='product')",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(base_credit, 4000);
            assert_eq!((stock_qty, stock_value), (10000, 10000));
            let (credit_base_debit, credit_base_credit): (i64, i64) = sqlx::query_as(
                "SELECT COALESCE(SUM(base_debit_minor),0)::bigint,COALESCE(SUM(base_credit_minor),0)::bigint FROM finance_journal_lines \
                 WHERE journal_id='journal-approve-key-0001:credit'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!((credit_base_debit, credit_base_credit), (4000, 4000));
            let holds: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM inventory_quality_holds WHERE id='quality-return-approve-key-0001-0' \
                 AND source_type='customer_return' AND held_quantity_milli=4000",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(holds, 1);
            let reversals: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM money_transaction_snapshots WHERE company_id='company' \
                 AND ((source_type='commerce_return' AND source_id='ret-1' AND amount_kind='credit_total' AND amount_units=-4000) \
                 OR (source_type='commerce_return_line' AND source_id='ret-1-line-0' AND amount_kind='stock_value' AND amount_units=-2500))",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(reversals, 2);
            // Accountant posts the draft credit journal, then Finance completes.
            sqlx::query("UPDATE finance_journals SET status='posted' WHERE id='journal-approve-key-0001:credit'")
                .execute(pool.raw())
                .await
                .unwrap();
            let complete_body = serde_json::json!({"expectedVersion":2});
            let completed = tx
                .complete_return(&returns_actor("finance-reviewer"), "ret-1", &complete_body, "complete-key-0001", now)
                .await
                .unwrap();
            assert_eq!(completed["status"], "posted");
            assert_eq!(completed["creditedMinor"], 4000);
            assert_eq!(completed["refundMinor"], 0);
            let outstanding: i64 = sqlx::query_scalar("SELECT outstanding_minor FROM finance_invoices WHERE id='inv-1'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
            assert_eq!(outstanding, 6000);
            // Second return completing against a partly paid invoice books
            // the excess as a refund obligation.
            let approved2 = tx
                .decide_return(&returns_actor("approver"), "ret-2", true, &decide_body, "approve-key-0002", now)
                .await
                .unwrap();
            let credit2 = approved2["creditJournalId"].as_str().unwrap().to_owned();
            sqlx::query("UPDATE finance_journals SET status='posted' WHERE id=$1")
                .bind(&credit2)
                .execute(pool.raw())
                .await
                .unwrap();
            sqlx::query("UPDATE finance_invoices SET outstanding_minor=2500,base_outstanding_minor=2500 WHERE id='inv-1'")
                .execute(pool.raw())
                .await
                .unwrap();
            let completed2 = tx
                .complete_return(&returns_actor("finance-reviewer"), "ret-2", &complete_body, "complete-key-0002", now)
                .await
                .unwrap();
            assert_eq!(completed2["creditedMinor"], 2500);
            assert_eq!(completed2["refundMinor"], 1500);
            assert_eq!(completed2["refundId"], "refund-ret-2");
            let (amount, base_amount, direction): (i64, i64, String) = sqlx::query_as(
                "SELECT amount_minor,base_amount_minor,direction FROM finance_refund_obligations WHERE id='refund-ret-2'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!((amount, base_amount, direction.as_str()), (1500, 1500, "outgoing"));
        })
        .await;
    }

    #[tokio::test]
    async fn approve_and_complete_replay_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        super::fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            use erpx_commerce_server::public::commerce_returns_backend::{
                CommerceReturnsTx, PgCommerceReturnsTx,
            };
            use std::sync::Arc as StdArc;
            async fn counts(pool: &DatabasePool) -> (i64, i64, i64, i64, i64, i64, i64, i64) {
                sqlx::query_as(
                    "SELECT (SELECT COUNT(*) FROM finance_journals),\
                     (SELECT COUNT(*) FROM finance_journal_lines),\
                     (SELECT COUNT(*) FROM commerce_return_stock_moves WHERE return_id='ret-1'),\
                     (SELECT COUNT(*) FROM inventory_quality_holds WHERE id='quality-return-approve-key-0001-0'),\
                     (SELECT COUNT(*) FROM command_receipts WHERE command_id='approve-key-0001'),\
                     (SELECT COUNT(*) FROM money_transaction_snapshots WHERE company_id='company' \
                     AND ((source_type='commerce_return' AND source_id='ret-1' AND amount_kind='credit_total' AND amount_units=-4000) \
                     OR (source_type='commerce_return_line' AND source_id='ret-1-line-0' AND amount_kind='stock_value' AND amount_units=-2500))),\
                     (SELECT quantity_milli FROM commerce_stock WHERE warehouse_id='warehouse' AND product_id='product'),\
                     (SELECT value_minor FROM commerce_stock WHERE warehouse_id='warehouse' AND product_id='product')",
                )
                .fetch_one(pool.raw())
                .await
                .unwrap()
            }
            async fn completion(pool: &DatabasePool, key: &str, refund: &str) -> (i64, i64, i64) {
                sqlx::query_as(
                    "SELECT (SELECT outstanding_minor FROM finance_invoices WHERE id='inv-1'),\
                     (SELECT COUNT(*) FROM finance_refund_obligations WHERE id=$1),\
                     (SELECT COUNT(*) FROM command_receipts WHERE command_id=$2)",
                )
                .bind(refund)
                .bind(key)
                .fetch_one(pool.raw())
                .await
                .unwrap()
            }
            let journal = StdArc::new(port());
            let tx = PgCommerceReturnsTx::new(pool.clone(), journal.clone(), journal);
            let now = 1_700_000_000_000_i64;
            let decide_body = serde_json::json!({"expectedVersion":1,"reason":"Checked the returned goods"});
            let approved = tx
                .decide_return(&returns_actor("approver"), "ret-1", true, &decide_body, "approve-key-0001", now)
                .await
                .unwrap();
            assert_eq!(approved["status"], "approved");
            let before = counts(&pool).await;
            assert_eq!((before.5, before.6, before.7), (2, 10000, 10000));
            let replayed = tx
                .decide_return(&returns_actor("approver"), "ret-1", true, &decide_body, "approve-key-0001", now)
                .await
                .unwrap();
            assert_eq!(replayed, approved);
            assert_eq!(replayed["stockJournalId"], "return-approve-key-0001-stock");
            assert_eq!(replayed["creditJournalId"], "journal-approve-key-0001:credit");
            assert_eq!(counts(&pool).await, before);
            sqlx::query("UPDATE finance_journals SET status='posted' WHERE id='journal-approve-key-0001:credit'")
                .execute(pool.raw())
                .await
                .unwrap();
            let complete_body = serde_json::json!({"expectedVersion":2});
            let completed = tx
                .complete_return(&returns_actor("finance-reviewer"), "ret-1", &complete_body, "complete-key-0001", now)
                .await
                .unwrap();
            assert_eq!(completed["status"], "posted");
            let before = completion(&pool, "complete-key-0001", "refund-ret-1").await;
            assert_eq!(before.0, 6000);
            let replayed = tx
                .complete_return(&returns_actor("finance-reviewer"), "ret-1", &complete_body, "complete-key-0001", now)
                .await
                .unwrap();
            assert_eq!(replayed, completed);
            assert_eq!(completion(&pool, "complete-key-0001", "refund-ret-1").await, before);
            let approved2 = tx
                .decide_return(&returns_actor("approver"), "ret-2", true, &decide_body, "approve-key-0002", now)
                .await
                .unwrap();
            let credit2 = approved2["creditJournalId"].as_str().unwrap().to_owned();
            sqlx::query("UPDATE finance_journals SET status='posted' WHERE id=$1")
                .bind(&credit2)
                .execute(pool.raw())
                .await
                .unwrap();
            sqlx::query("UPDATE finance_invoices SET outstanding_minor=2500,base_outstanding_minor=2500 WHERE id='inv-1'")
                .execute(pool.raw())
                .await
                .unwrap();
            let completed2 = tx
                .complete_return(&returns_actor("finance-reviewer"), "ret-2", &complete_body, "complete-key-0002", now)
                .await
                .unwrap();
            assert_eq!(completed2["creditedMinor"], 2500);
            assert_eq!(completed2["refundMinor"], 1500);
            assert_eq!(completed2["refundId"], "refund-ret-2");
            let before = completion(&pool, "complete-key-0002", "refund-ret-2").await;
            assert_eq!(before.1, 1);
            let replayed2 = tx
                .complete_return(&returns_actor("finance-reviewer"), "ret-2", &complete_body, "complete-key-0002", now)
                .await
                .unwrap();
            assert_eq!(replayed2, completed2);
            assert_eq!(completion(&pool, "complete-key-0002", "refund-ret-2").await, before);
        })
        .await;
    }
}
