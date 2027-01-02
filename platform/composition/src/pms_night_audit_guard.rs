//! Production `PmsNightAuditGuardPort`: day-close facts precomputed on the
//! caller's connection before the repository borrows it, then served from
//! cache. Any failure collapses to `Unavailable` — never an all-valid
//! default, which would silently authorize the close.
//!
//! Statements are byte-identical copies of the owner constants
//! (`pos_daycontrol_*`, `pms_rd_*`, `finance_rd_pms_day_*`, Finance setup
//! reads), renumbered from `?` to `$n` in textual order because production
//! runs on `sqlx::PgConnection`. No SQL is built from caller input.

use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_pms_server::public::night_audit::{
    PmsBoardFuture, PmsNightAuditCommand, PmsNightAuditGuardPort, PmsNightAuditOperation,
    PmsNightControlScope, PmsNightDayControlFacts, PmsNightSetupFacts, PmsNightSetupScope,
};
use erpx_pms_server::public::room_board::{PmsBoardActor, PmsPropertyRow};
use sqlx::{PgConnection, Row};

use crate::pms_workspace_facts::{PmsWorkspacePosReads, split_night_day_controls};

/// Same closed shape as the composition `unavailable()` helper (`pms.rs`).
fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_UNAVAILABLE",
        "The PMS workspace is unavailable.",
    )
}

const PROPERTY_SQL: &str = "SELECT id,company_id,branch_id,name,business_date,state,config_json,version \
     FROM pms_properties WHERE id=$1 AND company_id=$2 \
     AND ($3::text IS NULL OR branch_id=$3)";

// POS owner (`day_control_reads.rs`).
const OPEN_SHIFTS_SQL: &str = "SELECT count(*) n FROM pos_shifts WHERE company_id=$1 AND branch_id=$2 AND register_id IN (SELECT id FROM pos_registers WHERE property_id=$3) AND state='open'";
const UNREVIEWED_VARIANCES_SQL: &str = "SELECT count(*) n FROM pos_shifts WHERE company_id=$1 AND branch_id=$2 AND register_id IN (SELECT id FROM pos_registers WHERE property_id=$3) AND state='closed' AND COALESCE(variance_minor,0)<>0";
const OPEN_BILLS_SQL: &str = "SELECT count(*) n FROM pos_sales WHERE company_id=$1 AND branch_id=$2 AND business_date=$3 AND register_id IN (SELECT id FROM pos_registers WHERE property_id=$4) AND state IN ('open','held','payment_pending')";
const PENDING_PAYMENTS_SQL: &str = "SELECT count(*) n FROM pos_payments p JOIN pos_sales s ON s.id=p.sale_id WHERE s.company_id=$1 AND s.branch_id=$2 AND s.business_date=$3 AND s.register_id IN (SELECT id FROM pos_registers WHERE property_id=$4) AND p.state IN ('requested','pending','exception')";
const UNRESOLVED_REFUNDS_SQL: &str = "SELECT count(*) n FROM pos_refunds WHERE company_id=$1 AND branch_id=$2 AND accounting_date=$3 AND sale_id IN (SELECT s.id FROM pos_sales s JOIN pos_registers r ON r.id=s.register_id WHERE r.property_id=$4) AND state IN ('requested','approved','processing','exception')";
const FAILED_JOBS_SQL: &str = "SELECT count(*) n FROM pos_jobs WHERE company_id=$1 AND EXISTS(SELECT 1 FROM pos_sales s JOIN pos_registers r ON r.id=s.register_id WHERE r.property_id=$2 AND (s.id=pos_jobs.record_id OR EXISTS(SELECT 1 FROM pos_payments pay WHERE pay.sale_id=s.id AND pay.id=pos_jobs.record_id) OR EXISTS(SELECT 1 FROM pos_refunds refund WHERE refund.sale_id=s.id AND refund.id=pos_jobs.record_id) OR EXISTS(SELECT 1 FROM pos_refund_payments rp JOIN pos_refunds rf ON rf.id=rp.refund_id WHERE rp.id=pos_jobs.record_id AND rf.sale_id=s.id))) AND state='exception' AND kind NOT IN ('connect','connect_refresh')";
const MISSING_ROOM_CHARGES_SQL: &str = concat!(
    "SELECT count(*) n FROM pos_sales s WHERE s.company_id=$1 AND s.branch_id=$2 AND s.business_date=$3 AND s.register_id IN (SELECT id FROM pos_registers WHERE property_id=$4) AND s.state='completed' AND s.invoice_id IS NULL\n",
    "      AND NOT EXISTS(SELECT 1 FROM pos_room_charge_reversals rr WHERE rr.sale_id=s.id)\n",
    "      AND NOT EXISTS(SELECT 1 FROM (SELECT \"property_id\",\"source_key\",\"record_id\" FROM pms_sources) ps JOIN (SELECT \"id\",\"property_id\",\"source_key\",\"record_id\",\"journal_id\",\"business_date\" FROM pms_postings) pp ON pp.property_id=ps.property_id AND pp.record_id=ps.record_id\n",
    "        JOIN (SELECT \"id\",\"property_id\",\"kind\",\"data_json\",\"version\",\"updated_at\" FROM pms_records) e ON e.id=ps.record_id AND e.property_id=ps.property_id AND e.kind='entry'\n",
    "        WHERE ps.property_id=$5 AND ps.source_key='pos:'||s.id||':'||s.id AND (e.data_json::jsonb->>'total')::bigint=s.total_minor)",
);
const STOCK_MOVES_SQL: &str = concat!(
    "SELECT COALESCE(SUM(m.value_minor),0)::bigint n FROM pos_stock_moves m JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"code\",\"name\",\"status\",\"version\" FROM commerce_warehouses) w ON w.id=m.warehouse_id\n",
    "    WHERE m.company_id=$1 AND w.branch_id=$2 AND m.movement_date=$3 AND EXISTS(SELECT 1 FROM pos_sales s JOIN pos_registers r ON r.id=s.register_id WHERE r.property_id=$4 AND (s.id=m.source_id OR EXISTS(SELECT 1 FROM pos_lines l WHERE l.sale_id=s.id AND l.fulfillment_id=m.fulfillment_id)))",
);
const PENDING_REVERSALS_SQL: &str = "SELECT count(*) n FROM pos_room_charge_reversal_requests WHERE company_id=$1 AND property_id=$2 AND state IN ('requested','pos_approved')";

// PMS owner (`native_read_sql.rs`).
const PENDING_HOTEL_TRANSFERS_SQL: &str = "SELECT count(*) n FROM pms_transfer_requests WHERE company_id=$1 AND property_id=$2 AND business_date=$3 AND state='pending'";
const CHARGE_CORRECTION_PENDING_COUNT_SQL: &str = "SELECT count(*) n FROM pms_charge_corrections WHERE company_id=$1 AND property_id=$2 AND status='pending'";
const UNPOSTED_BOOKING_RECEIPTS_SQL: &str = "SELECT count(*) n FROM pms_booking_payments\n    WHERE property_id=$1 AND company_id=$2 AND paid_at IS NOT NULL AND status IN ('payment_pending','expired')\n    AND to_char(to_timestamp(paid_at/1000.0) AT TIME ZONE $3,'YYYY-MM-DD')<=$4";
const FAILED_BOOKING_REFUNDS_SQL: &str = "SELECT count(*) n FROM pms_booking_refund_requests r\n    JOIN pms_booking_payments p ON p.id=r.payment_id WHERE p.property_id=$1 AND p.company_id=$2\n    AND (r.state='failed' OR (r.state IN ('approved','processing','requires_action') AND r.last_error IS NOT NULL))\n    AND to_char(to_timestamp(r.created_at/1000.0) AT TIME ZONE $3,'YYYY-MM-DD')<=$4";
const UNPOSTED_COUNTER_RECEIPTS_SQL: &str = "SELECT count(*) n FROM pms_stripe_payments\n    WHERE property_id=$1 AND company_id=$2 AND received_at IS NOT NULL AND state IN ('requested','pending','cancelled')\n    AND to_char(to_timestamp(received_at/1000.0) AT TIME ZONE $3,'YYYY-MM-DD')<=$4";
const FAILED_COUNTER_REFUNDS_SQL: &str = "SELECT count(*) n FROM pms_stripe_payments\n    WHERE property_id=$1 AND company_id=$2 AND (refund_state='failed' OR (refund_state IN ('approved','processing','requires_action') AND last_error IS NOT NULL))\n    AND to_char(to_timestamp(COALESCE(received_at,created_at)/1000.0) AT TIME ZONE $3,'YYYY-MM-DD')<=$4";

// Finance owner (`native_finance_read_sql.rs` day family + setup reads).
const MISSING_DIRECT_INVOICES_SQL: &str = "SELECT count(*) n FROM pos_sales s WHERE s.company_id=$1 AND s.branch_id=$2 AND s.business_date=$3 AND s.state='completed'\n      AND s.register_id IN (SELECT id FROM pos_registers WHERE property_id=$4) AND s.invoice_id IS NOT NULL AND (NOT EXISTS(SELECT 1 FROM finance_invoices i WHERE i.id=s.invoice_id AND i.company_id=s.company_id AND i.source_type='pos' AND i.source_id=s.id AND i.total_minor=s.total_minor AND i.tax_minor=s.tax_minor AND i.currency=s.currency AND i.status='paid')\n        OR NOT EXISTS(SELECT 1 FROM pos_postings pp WHERE pp.company_id=s.company_id AND pp.source_key='sale:'||s.id))";
const UNMATCHED_TRANSFERS_SQL: &str = "SELECT count(*) n FROM pos_payments p JOIN pos_sales s ON s.id=p.sale_id\n    WHERE s.company_id=$1 AND s.branch_id=$2 AND s.business_date=$3 AND p.method='transfer' AND p.state='succeeded'\n      AND s.register_id IN (SELECT id FROM pos_registers WHERE property_id=$4) AND NOT EXISTS(SELECT 1 FROM finance_bank_transactions t WHERE t.company_id=s.company_id AND t.matched_type='payment'\n        AND t.matched_id=p.finance_payment_id AND t.match_status='matched' AND t.external_id=p.reference\n        AND t.amount_minor=p.amount_minor AND t.currency=s.currency)";
const UNMATCHED_HOTEL_TRANSFERS_SQL: &str = "SELECT count(*) n FROM pms_transfer_requests r WHERE r.company_id=$1 AND r.property_id=$2 AND r.business_date=$3 AND r.state='verified'\n    AND NOT EXISTS(SELECT 1 FROM finance_bank_transactions t JOIN finance_bank_statements b ON b.id=t.statement_id\n      WHERE t.id=r.bank_transaction_id AND t.company_id=r.company_id AND t.match_status='matched' AND t.matched_type='payment'\n        AND t.matched_id=r.finance_payment_id AND t.external_id=r.reference AND t.amount_minor=r.amount_minor AND t.currency=r.currency\n        AND b.bank_account=(SELECT p.config_json::jsonb->'accounts'->>'bank' FROM pms_properties p WHERE p.id=r.property_id))";
const STOCK_LEDGER_SQL: &str = "SELECT COALESCE(SUM(l.debit_minor-l.credit_minor),0)::bigint n FROM finance_journal_lines l\n    JOIN finance_journals j ON j.id=l.journal_id\n    WHERE j.company_id=$1 AND j.entry_date=$2 AND j.source_type='pos' AND j.status='posted'\n      AND l.dimension_json::jsonb->>'branchId'=$3\n      AND l.account_id IN (SELECT DISTINCT s.accounts_json::jsonb->>'inventory' FROM pos_sales s WHERE s.company_id=j.company_id AND s.branch_id=$4) AND EXISTS(SELECT 1 FROM pos_registers r WHERE r.property_id=$5 AND (EXISTS(SELECT 1 FROM pos_sales s WHERE s.register_id=r.id AND s.company_id=j.company_id AND (s.id=j.source_id OR EXISTS(SELECT 1 FROM pos_lines li WHERE li.sale_id=s.id AND li.fulfillment_id=j.source_id) OR EXISTS(SELECT 1 FROM pos_refunds rf WHERE rf.sale_id=s.id AND rf.id=j.source_id))) OR EXISTS(SELECT 1 FROM pos_shifts sh WHERE sh.register_id=r.id AND sh.id=j.source_id AND sh.company_id=j.company_id)))";
const UNBALANCED_JOURNALS_SQL: &str = r#"SELECT count(*) n FROM (
      SELECT j.id FROM finance_journals j JOIN finance_journal_lines l ON l.journal_id=j.id
      WHERE j.company_id=$1 AND j.entry_date=$2 AND j.status='posted'
        AND ((j.source_type='pos' AND EXISTS(SELECT 1 FROM pos_registers r WHERE r.property_id=$3 AND (EXISTS(SELECT 1 FROM pos_sales s WHERE s.register_id=r.id AND s.company_id=j.company_id AND (s.id=j.source_id OR EXISTS(SELECT 1 FROM pos_lines li WHERE li.sale_id=s.id AND li.fulfillment_id=j.source_id) OR EXISTS(SELECT 1 FROM pos_refunds rf WHERE rf.sale_id=s.id AND rf.id=j.source_id))) OR EXISTS(SELECT 1 FROM pos_shifts sh WHERE sh.register_id=r.id AND sh.id=j.source_id AND sh.company_id=j.company_id))) AND EXISTS(SELECT 1 FROM finance_journal_lines scoped WHERE scoped.journal_id=j.id AND scoped.dimension_json::jsonb->>'branchId'=$4))
          OR EXISTS(SELECT 1 FROM pms_postings pp WHERE pp.journal_id=j.id AND pp.property_id=$5))
      GROUP BY j.id HAVING SUM(l.debit_minor)<>SUM(l.credit_minor)
    ) unbalanced"#;
const CHART_ACTIVE_SQL: &str = "SELECT id FROM finance_charts WHERE id=$1 AND company_id=$2 AND status='active' AND base_currency=$3";
const ACCOUNT_CATEGORY_SQL: &str = "SELECT category FROM finance_accounts WHERE id=$1 AND company_id=$2 AND chart_id=$3 AND currency=$4 AND status='active' FOR SHARE";
const REVENUE_ACCOUNT_SQL: &str = "SELECT id FROM finance_accounts WHERE id=$1 AND company_id=$2 AND chart_id=$3 AND currency=$4 AND category='revenue' AND status='active'";
const ACCOUNT_LIABILITY_SQL: &str = "SELECT id FROM finance_accounts WHERE id=$1 AND company_id=$2 AND chart_id=$3 AND currency=$4 AND category='liability' AND status='active'";

async fn first_row(
    c: &mut PgConnection,
    sql: &'static str,
    binds: &[&str],
) -> Result<Option<sqlx::postgres::PgRow>, BusinessError> {
    let mut q = sqlx::query(sql);
    for bind in binds {
        q = q.bind(*bind);
    }
    q.fetch_optional(&mut *c).await.map_err(|_| unavailable())
}

async fn count(
    c: &mut PgConnection,
    sql: &'static str,
    binds: &[&str],
) -> Result<i64, BusinessError> {
    let row = first_row(c, sql, binds).await?.ok_or_else(unavailable)?;
    row.try_get::<i64, _>("n").map_err(|_| unavailable())
}

async fn exists(
    c: &mut PgConnection,
    sql: &'static str,
    binds: &[&str],
) -> Result<bool, BusinessError> {
    Ok(first_row(c, sql, binds).await?.is_some())
}

async fn category(
    c: &mut PgConnection,
    sql: &'static str,
    binds: &[&str],
) -> Result<Option<String>, BusinessError> {
    match first_row(c, sql, binds).await? {
        Some(row) => row
            .try_get::<String, _>("category")
            .map(Some)
            .map_err(|_| unavailable()),
        None => Ok(None),
    }
}

/// Retained timezone: configured non-empty value, else the TS default.
/// Malformed JSON fails closed (the TS `JSON.parse` throws too).
pub(crate) fn property_timezone(config_json: &str) -> Result<String, BusinessError> {
    let value: serde_json::Value = serde_json::from_str(config_json).map_err(|_| unavailable())?;
    Ok(value
        .get("timezone")
        .and_then(serde_json::Value::as_str)
        .filter(|zone| !zone.is_empty())
        .unwrap_or("Asia/Bangkok")
        .to_owned())
}

/// Sequential `hospitalityDayControls` counts in TS order, start only.
/// Display totals are not part of the guard and are not read.
pub(crate) async fn night_day_controls(
    c: &mut PgConnection,
    s: &PmsNightControlScope,
    tz: &str,
) -> Result<PmsNightDayControlFacts, BusinessError> {
    let (company, branch, property, date) = (
        s.company_id.as_str(),
        s.branch_id.as_str(),
        s.property_id.as_str(),
        s.business_date.as_str(),
    );
    let open_shifts = count(c, OPEN_SHIFTS_SQL, &[company, branch, property]).await?;
    let unreviewed_variances =
        count(c, UNREVIEWED_VARIANCES_SQL, &[company, branch, property]).await?;
    let open_bills = count(c, OPEN_BILLS_SQL, &[company, branch, date, property]).await?;
    let pending_payments =
        count(c, PENDING_PAYMENTS_SQL, &[company, branch, date, property]).await?;
    let pending_hotel_transfers =
        count(c, PENDING_HOTEL_TRANSFERS_SQL, &[company, property, date]).await?;
    let corrections = count(c, CHARGE_CORRECTION_PENDING_COUNT_SQL, &[company, property]).await?;
    let reversals = count(c, PENDING_REVERSALS_SQL, &[company, property]).await?;
    let pending_charge_corrections = corrections.checked_add(reversals).ok_or_else(unavailable)?;
    let unposted_booking_receipts = count(
        c,
        UNPOSTED_BOOKING_RECEIPTS_SQL,
        &[property, company, tz, date],
    )
    .await?;
    let failed_booking_refunds = count(
        c,
        FAILED_BOOKING_REFUNDS_SQL,
        &[property, company, tz, date],
    )
    .await?;
    let unposted_counter_receipts = count(
        c,
        UNPOSTED_COUNTER_RECEIPTS_SQL,
        &[property, company, tz, date],
    )
    .await?;
    let failed_counter_refunds = count(
        c,
        FAILED_COUNTER_REFUNDS_SQL,
        &[property, company, tz, date],
    )
    .await?;
    let unresolved_refunds = count(
        c,
        UNRESOLVED_REFUNDS_SQL,
        &[company, branch, date, property],
    )
    .await?;
    let failed_jobs = count(c, FAILED_JOBS_SQL, &[company, property]).await?;
    let missing_room_charges = count(
        c,
        MISSING_ROOM_CHARGES_SQL,
        &[company, branch, date, property, property],
    )
    .await?;
    let missing_direct_invoices = count(
        c,
        MISSING_DIRECT_INVOICES_SQL,
        &[company, branch, date, property],
    )
    .await?;
    let unmatched_verified_transfers = count(
        c,
        UNMATCHED_TRANSFERS_SQL,
        &[company, branch, date, property],
    )
    .await?;
    let unmatched_verified_hotel_transfers =
        count(c, UNMATCHED_HOTEL_TRANSFERS_SQL, &[company, property, date]).await?;
    let stock_value_minor = count(c, STOCK_MOVES_SQL, &[company, branch, date, property]).await?;
    let stock_ledger_minor = count(
        c,
        STOCK_LEDGER_SQL,
        &[company, date, branch, branch, property],
    )
    .await?;
    // TS bind order is property-twice, branch-fourth; do not "fix" it.
    let unbalanced_journals = count(
        c,
        UNBALANCED_JOURNALS_SQL,
        &[company, date, property, branch, property],
    )
    .await?;
    Ok(PmsNightDayControlFacts {
        open_shifts,
        unreviewed_variances,
        open_bills,
        pending_payments,
        pending_hotel_transfers,
        pending_charge_corrections,
        unposted_booking_receipts,
        failed_booking_refunds,
        unposted_counter_receipts,
        failed_counter_refunds,
        unresolved_refunds,
        failed_jobs,
        missing_room_charges,
        missing_direct_invoices,
        unmatched_verified_transfers,
        unmatched_verified_hotel_transfers,
        unbalanced_journals,
        stock_value_minor,
        stock_ledger_minor,
    })
}

/// Retained category per control-account kind (`validSetup`).
fn expected_category(kind: &str) -> &'static str {
    match kind {
        "revenue" | "service" => "revenue",
        "advance" | "deposit" | "tax" => "liability",
        "consumption" | "commission" | "cashDifference" => "expense",
        _ => "asset",
    }
}

/// `validSetup` facts. Absent rows are `false` facts, never errors; the
/// domain renders the 422s.
async fn night_setup_facts(
    c: &mut PgConnection,
    s: &PmsNightSetupScope,
) -> Result<PmsNightSetupFacts, BusinessError> {
    let chart_valid = exists(
        c,
        CHART_ACTIVE_SQL,
        &[&s.chart_id, &s.company_id, &s.currency],
    )
    .await?;
    let mut accounts_valid = Vec::with_capacity(s.accounts.len());
    for (kind, id) in &s.accounts {
        let found = category(
            c,
            ACCOUNT_CATEGORY_SQL,
            &[id, &s.company_id, &s.chart_id, &s.currency],
        )
        .await?;
        accounts_valid.push(found.as_deref() == Some(expected_category(kind)));
    }
    let booking_fee_account_valid = match &s.booking_fee_account {
        None => true,
        Some(account) => {
            exists(
                c,
                REVENUE_ACCOUNT_SQL,
                &[account, &s.company_id, &s.chart_id, &s.currency],
            )
            .await?
        }
    };
    let online_accounts_valid = if s.online_accounts.is_empty() {
        true
    } else {
        let mut valid = true;
        for id in &s.online_accounts {
            valid &= exists(
                c,
                ACCOUNT_LIABILITY_SQL,
                &[id, &s.company_id, &s.chart_id, &s.currency],
            )
            .await?;
        }
        valid
    };
    Ok(PmsNightSetupFacts {
        chart_valid,
        accounts_valid,
        booking_fee_account_valid,
        online_accounts_valid,
    })
}

async fn property_row(
    c: &mut PgConnection,
    board: &PmsBoardActor,
    property_id: &str,
) -> Result<Option<PmsPropertyRow>, BusinessError> {
    let row = sqlx::query(PROPERTY_SQL)
        .bind(property_id)
        .bind(&board.company_id)
        .bind(board.branch_id.as_deref())
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    row.as_ref()
        .map(|row| -> Result<PmsPropertyRow, sqlx::Error> {
            Ok(PmsPropertyRow {
                id: row.try_get("id")?,
                company_id: row.try_get("company_id")?,
                branch_id: row.try_get("branch_id")?,
                name: row.try_get("name")?,
                business_date: row.try_get("business_date")?,
                state: row.try_get("state")?,
                config_json: row.try_get("config_json")?,
                version: row.try_get("version")?,
            })
        })
        .transpose()
        .map_err(|_: sqlx::Error| unavailable())
}

/// Facts precomputed before the repository borrows the connection.
/// `None` = not computed or unavailable; the port fails closed either way.
#[derive(Clone, Debug, Default)]
pub struct PmsNightAuditGuardImpl {
    controls_scope: Option<PmsNightControlScope>,
    controls: Option<PmsNightDayControlFacts>,
    setup_scope: Option<PmsNightSetupScope>,
    setup: Option<PmsNightSetupFacts>,
}

fn same_scope(a: &PmsNightControlScope, b: &PmsNightControlScope) -> bool {
    a.company_id == b.company_id
        && a.branch_id == b.branch_id
        && a.property_id == b.property_id
        && a.business_date == b.business_date
}

impl PmsNightAuditGuardPort for PmsNightAuditGuardImpl {
    type Error = BusinessError;

    fn day_controls<'a>(
        &'a mut self,
        scope: &'a PmsNightControlScope,
        _now: i64,
    ) -> PmsBoardFuture<'a, PmsNightDayControlFacts, Self::Error> {
        let out = match (&self.controls, &self.controls_scope) {
            (Some(controls), Some(cached)) if same_scope(cached, scope) => Ok(*controls),
            _ => Err(unavailable()),
        };
        Box::pin(async move { out })
    }

    fn setup<'a>(
        &'a mut self,
        scope: &'a PmsNightSetupScope,
        _now: i64,
    ) -> PmsBoardFuture<'a, PmsNightSetupFacts, Self::Error> {
        let out = match (&self.setup, &self.setup_scope) {
            (Some(facts), Some(cached)) if cached == scope => Ok(facts.clone()),
            _ => Err(unavailable()),
        };
        Box::pin(async move { out })
    }
}

/// Read the property row and precompute both facts on this connection.
/// Infallible by construction: any failure returns the all-`None` guard, so
/// a missing property still 404s in the repository `load` and a replay hit
/// still returns its retained result without touching the guard.
async fn acquire_pos(
    pool: &DatabasePool,
) -> Result<sqlx::pool::PoolConnection<sqlx::Postgres>, BusinessError> {
    pool.raw().acquire().await.map_err(|_| unavailable())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NightControlsSource {
    Split,
    LegacyHolding,
}

fn night_controls_source(pos_reads: &PmsWorkspacePosReads) -> Option<NightControlsSource> {
    match pos_reads {
        PmsWorkspacePosReads::Split(_) => Some(NightControlsSource::Split),
        PmsWorkspacePosReads::LegacyHolding => Some(NightControlsSource::LegacyHolding),
        PmsWorkspacePosReads::Unconfigured => None,
    }
}

async fn start_controls(
    c: &mut PgConnection,
    scope: &PmsNightControlScope,
    tz: &str,
    pos_reads: &PmsWorkspacePosReads,
) -> Result<PmsNightDayControlFacts, BusinessError> {
    match (night_controls_source(pos_reads), pos_reads) {
        (Some(NightControlsSource::Split), PmsWorkspacePosReads::Split(pool)) => {
            let mut pos = acquire_pos(pool).await?;
            split_night_day_controls(&mut *pos, c, scope, tz).await
        }
        (Some(NightControlsSource::LegacyHolding), _) => night_day_controls(c, scope, tz).await,
        _ => Err(unavailable()),
    }
}

pub async fn precompute_night_guard(
    c: &mut PgConnection,
    board: &PmsBoardActor,
    command: &PmsNightAuditCommand,
    pos_pool: Option<&DatabasePool>,
) -> PmsNightAuditGuardImpl {
    let pos_reads = match pos_pool {
        Some(pool) => PmsWorkspacePosReads::Split(pool.clone()),
        None => PmsWorkspacePosReads::LegacyHolding,
    };
    precompute_night_guard_with_pos_reads(c, board, command, &pos_reads).await
}

pub async fn precompute_night_guard_with_pos_reads(
    c: &mut PgConnection,
    board: &PmsBoardActor,
    command: &PmsNightAuditCommand,
    pos_reads: &PmsWorkspacePosReads,
) -> PmsNightAuditGuardImpl {
    let row = match property_row(c, board, &command.property_id).await {
        Ok(Some(row)) => row,
        _ => return PmsNightAuditGuardImpl::default(),
    };
    let property = match row.view() {
        Ok(property) => property,
        Err(_) => return PmsNightAuditGuardImpl::default(),
    };
    let setup_scope = PmsNightSetupScope::from_property(&property);
    let controls_scope = PmsNightControlScope {
        company_id: row.company_id.clone(),
        branch_id: row.branch_id.clone(),
        property_id: row.id.clone(),
        business_date: row.business_date.clone(),
    };
    let controls = if command.operation() == PmsNightAuditOperation::Start {
        let tz = match property_timezone(&row.config_json) {
            Ok(tz) => tz,
            Err(_) => return PmsNightAuditGuardImpl::default(),
        };
        match start_controls(c, &controls_scope, &tz, pos_reads).await {
            Ok(controls) => Some(controls),
            Err(_) => return PmsNightAuditGuardImpl::default(),
        }
    } else {
        None
    };
    let setup = match night_setup_facts(c, &setup_scope).await {
        Ok(setup) => setup,
        Err(_) => return PmsNightAuditGuardImpl::default(),
    };
    PmsNightAuditGuardImpl {
        controls_scope: if controls.is_some() {
            Some(controls_scope)
        } else {
            None
        },
        controls,
        setup_scope: Some(setup_scope),
        setup: Some(setup),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_pms_server::public::night_audit::NIGHT_ACCOUNT_KINDS;

    fn control_scope() -> PmsNightControlScope {
        PmsNightControlScope {
            company_id: "company-1".into(),
            branch_id: "branch-1".into(),
            property_id: "property-1".into(),
            business_date: "2026-09-02".into(),
        }
    }

    fn setup_scope() -> PmsNightSetupScope {
        PmsNightSetupScope {
            company_id: "company-1".into(),
            chart_id: "chart-1".into(),
            currency: "THB".into(),
            accounts: NIGHT_ACCOUNT_KINDS
                .iter()
                .map(|kind| ((*kind).to_owned(), format!("acct-{kind}")))
                .collect(),
            booking_fee_account: Some("acct-fee".into()),
            online_accounts: vec!["acct-refund".into(), "acct-unallocated".into()],
        }
    }

    fn cached() -> PmsNightAuditGuardImpl {
        PmsNightAuditGuardImpl {
            controls_scope: Some(control_scope()),
            controls: Some(PmsNightDayControlFacts {
                open_shifts: 2,
                ..PmsNightDayControlFacts::default()
            }),
            setup_scope: Some(setup_scope()),
            setup: Some(PmsNightSetupFacts {
                chart_valid: true,
                accounts_valid: vec![true; NIGHT_ACCOUNT_KINDS.len()],
                booking_fee_account_valid: true,
                online_accounts_valid: false,
            }),
        }
    }

    fn closed(error: &BusinessError) {
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "PMS_UNAVAILABLE");
    }

    #[tokio::test]
    async fn empty_guard_fails_closed() {
        let mut guard = PmsNightAuditGuardImpl::default();
        closed(&guard.day_controls(&control_scope(), 1).await.unwrap_err());
        closed(&guard.setup(&setup_scope(), 1).await.unwrap_err());
    }

    #[tokio::test]
    async fn matching_scope_returns_cached_facts() {
        let mut guard = cached();
        let controls = guard.day_controls(&control_scope(), 1).await.unwrap();
        assert_eq!(controls.open_shifts, 2);
        let mut setup = guard.setup(&setup_scope(), 1).await.unwrap();
        assert!(setup.chart_valid);
        assert!(!setup.online_accounts_valid);
        setup.chart_valid = false;
        let again = guard.setup(&setup_scope(), 1).await.unwrap();
        assert!(
            again.chart_valid,
            "returned facts are clones, not cache views"
        );
    }

    #[tokio::test]
    async fn scope_mismatch_fails_closed() {
        let mut guard = cached();
        let mut other = control_scope();
        other.business_date = "2026-09-03".into();
        closed(&guard.day_controls(&other, 1).await.unwrap_err());
        let mut other_setup = setup_scope();
        other_setup.chart_id = "chart-2".into();
        closed(&guard.setup(&other_setup, 1).await.unwrap_err());
    }

    #[tokio::test]
    async fn resume_shape_never_serves_controls() {
        let mut guard = cached();
        guard.controls = None;
        guard.controls_scope = None;
        closed(&guard.day_controls(&control_scope(), 1).await.unwrap_err());
        assert!(guard.setup(&setup_scope(), 1).await.is_ok());
    }

    #[test]
    fn retained_account_categories() {
        let expected = [
            ("cash", "asset"),
            ("bank", "asset"),
            ("edc", "asset"),
            ("receivable", "asset"),
            ("advance", "liability"),
            ("deposit", "liability"),
            ("revenue", "revenue"),
            ("service", "revenue"),
            ("tax", "liability"),
            ("prepaidTax", "asset"),
            ("inventory", "asset"),
            ("consumption", "expense"),
            ("commission", "expense"),
            ("cashDifference", "expense"),
        ];
        assert_eq!(expected.len(), NIGHT_ACCOUNT_KINDS.len());
        for (kind, category) in expected {
            assert_eq!(expected_category(kind), category, "{kind}");
        }
    }

    #[tokio::test]
    async fn split_pos_pool_unreachable_fails_closed() {
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool_lazy,
        };
        let config = DatabaseConfig::from_url("postgres://user@127.0.0.1:1/owner_pos").unwrap();
        let pool = connect_pool_lazy(&config, PoolLimits::default()).unwrap();
        closed(&acquire_pos(&pool).await.unwrap_err());
    }

    fn lazy_pos_pool() -> DatabasePool {
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool_lazy,
        };
        let config = DatabaseConfig::from_url("postgres://user@127.0.0.1:1/owner_pos").unwrap();
        connect_pool_lazy(&config, PoolLimits::default()).unwrap()
    }

    #[tokio::test]
    async fn missing_separate_pos_owner_dispatch_refused() {
        assert_eq!(
            night_controls_source(&PmsWorkspacePosReads::Unconfigured),
            None
        );
        assert_eq!(
            night_controls_source(&PmsWorkspacePosReads::Split(lazy_pos_pool())),
            Some(NightControlsSource::Split)
        );
        assert_eq!(
            night_controls_source(&PmsWorkspacePosReads::LegacyHolding),
            Some(NightControlsSource::LegacyHolding)
        );
    }

    #[tokio::test]
    async fn split_result_refused_when_pos_owner_unreachable() {
        closed(&acquire_pos(&lazy_pos_pool()).await.unwrap_err());
    }

    #[test]
    fn controls_scope_requires_every_field() {
        let base = control_scope();
        let fields: [fn(&mut PmsNightControlScope); 4] = [
            |s| s.company_id = "company-2".into(),
            |s| s.branch_id = "branch-2".into(),
            |s| s.property_id = "property-2".into(),
            |s| s.business_date = "2026-09-03".into(),
        ];
        for field in fields {
            let mut other = base.clone();
            field(&mut other);
            assert!(!same_scope(&base, &other));
        }
        assert!(same_scope(&base, &control_scope()));
    }

    #[test]
    fn timezone_parse_and_default() {
        assert_eq!(
            property_timezone(r#"{"timezone":"Asia/Singapore"}"#).unwrap(),
            "Asia/Singapore"
        );
        for config in [r#"{}"#, r#"{"timezone":""}"#, r#"{"timezone":7}"#] {
            assert_eq!(property_timezone(config).unwrap(), "Asia/Bangkok");
        }
        closed(&property_timezone("{").unwrap_err());
    }

    #[test]
    fn stock_sums_cast_to_bigint() {
        for sql in [STOCK_MOVES_SQL, STOCK_LEDGER_SQL] {
            assert_eq!(sql.matches("::bigint").count(), 1, "{sql}");
            assert!(sql.contains(")::bigint n"), "{sql}");
        }
        let info = <i64 as sqlx::Type<sqlx::Postgres>>::type_info();
        assert_eq!(info.oid().map(|oid| oid.0), Some(20));
    }

    #[test]
    fn statements_are_pg_numbered_without_gaps() {
        let statements: &[(&str, usize)] = &[
            (PROPERTY_SQL, 3),
            (OPEN_SHIFTS_SQL, 3),
            (UNREVIEWED_VARIANCES_SQL, 3),
            (OPEN_BILLS_SQL, 4),
            (PENDING_PAYMENTS_SQL, 4),
            (UNRESOLVED_REFUNDS_SQL, 4),
            (FAILED_JOBS_SQL, 2),
            (MISSING_ROOM_CHARGES_SQL, 5),
            (STOCK_MOVES_SQL, 4),
            (PENDING_REVERSALS_SQL, 2),
            (PENDING_HOTEL_TRANSFERS_SQL, 3),
            (CHARGE_CORRECTION_PENDING_COUNT_SQL, 2),
            (UNPOSTED_BOOKING_RECEIPTS_SQL, 4),
            (FAILED_BOOKING_REFUNDS_SQL, 4),
            (UNPOSTED_COUNTER_RECEIPTS_SQL, 4),
            (FAILED_COUNTER_REFUNDS_SQL, 4),
            (MISSING_DIRECT_INVOICES_SQL, 4),
            (UNMATCHED_TRANSFERS_SQL, 4),
            (UNMATCHED_HOTEL_TRANSFERS_SQL, 3),
            (STOCK_LEDGER_SQL, 5),
            (UNBALANCED_JOURNALS_SQL, 5),
            (CHART_ACTIVE_SQL, 3),
            (ACCOUNT_CATEGORY_SQL, 4),
            (REVENUE_ACCOUNT_SQL, 4),
            (ACCOUNT_LIABILITY_SQL, 4),
        ];
        for (sql, binds) in statements {
            assert!(!sql.contains('?'), "unrenumbered placeholder: {sql}");
            let mut seen = Vec::new();
            let mut chars = sql.chars().peekable();
            while let Some(ch) = chars.next() {
                if ch == '$' {
                    let digits: String = chars.by_ref().take_while(char::is_ascii_digit).collect();
                    if !digits.is_empty() {
                        seen.push(digits.parse::<usize>().unwrap());
                    }
                }
            }
            seen.sort_unstable();
            seen.dedup();
            let expected: Vec<usize> = (1..=*binds).collect();
            assert_eq!(seen, expected, "{sql}");
        }
    }
}
