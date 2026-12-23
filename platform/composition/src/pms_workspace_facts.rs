//! PMS bare-workspace cross-owner facts (`PmsWorkspaceCrossOwner` binding).
//!
//! Precompute-cache shape after the night-audit guard precedent
//! (`pms_night_audit_guard`): every fact is read on the caller's
//! authorizer-bound connection before `PgPmsWorkspaceRead` borrows it,
//! then served from cache. Statements are the owning crates' frozen
//! reads renumbered `?` -> `$n` (Organization lane-24 branch options,
//! Finance lane-4 reference options and `finance_rd_pms_*`, Commerce
//! `commerce_rd_*`); day-control counts reuse the guard's sequential
//! reads, partitioned by owner in split mode. POS-owned facts follow the explicit `PmsWorkspacePosReads`
//! binding: `Split(pool)` reads them on a POS-pool connection bound
//! to the actor company and propagates failures as `PMS_UNAVAILABLE`
//! with no holding-database fallback; `LegacyHolding` reads them on
//! the caller connection; `Unconfigured` serves the no-data fallback
//! (`false`, `0`, `day_controls: None`). In split mode POS-only counts
//! and POS sides of cross-owner counts run on the POS connection,
//! PMS/Finance/Commerce counts run on the caller connection inside a
//! savepoint, and the parts merge in memory; any owner failure serves
//! `day_controls: None` instead of partial facts. Legacy guard counts
//! run inside a savepoint on the caller connection, so an unavailable
//! count serves `day_controls: None` after rollback instead of
//! aborting the author's transaction.
//!
//! Keying: env/bool and company-only facts are cached unconditionally
//! (the owner calls `booking_email_configured` and `connect_ready` on
//! every view, and company-only reads on views with no selected
//! property); property-keyed facts (`journal_lines`,
//! `bank_transactions`, `day_controls`) require the full property
//! scope. A scope mismatch fails closed.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_pms_server::public::night_audit::{PmsNightControlScope, PmsNightDayControlFacts};
use erpx_pms_server::public::pms_workspace::PmsWorkspaceCrossOwner;
use erpx_pms_server::public::room_board::{PmsBoardActor, PmsBoardFuture, PmsPropertyRow};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use serde_json::{Map, Value};
use sqlx::postgres::PgRow;
use sqlx::{Column, PgConnection, Row};
use std::collections::{HashMap, HashSet};

use crate::pms_night_audit_guard::{night_day_controls, property_timezone};

/// Same closed shape as the composition `unavailable()` helper (`pms.rs`).
fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_UNAVAILABLE",
        "The PMS workspace is unavailable.",
    )
}

// Organization lane-24 branch options (`native_lane_24/postgres.rs` PG forms).
const BRANCHES_ALL_SQL: &str = "SELECT id,display_name name FROM organization_nodes WHERE company_id=$1 AND kind='branch' AND status='active'";
const BRANCHES_SCOPED_SQL: &str = "SELECT id,display_name name FROM organization_nodes WHERE company_id=$1 AND kind='branch' AND status='active' AND id=$2";
// Finance lane-4 reference options (`native_lane_4/postgres.rs` PG forms).
const ACCOUNTS_SQL: &str = "SELECT id,name,code,chart_id,category FROM finance_accounts WHERE company_id=$1 AND status='active' AND currency='THB' ORDER BY code";
const CHARTS_SQL: &str = "SELECT id,name FROM finance_charts WHERE company_id=$1 AND base_currency='THB' AND status='active'";
const PARTIES_SQL: &str = "SELECT id,name FROM finance_parties WHERE company_id=$1 AND kind='customer' AND status='active' AND currency='THB' AND person_id IS NULL";
// Commerce (`native_commerce_read_sql.rs` frozen statements, renumbered).
const PRODUCTS_SQL: &str =
    "SELECT id,name FROM commerce_products WHERE company_id=$1 AND status='active'";
const WAREHOUSES_SQL: &str = "SELECT id,name FROM commerce_warehouses WHERE company_id=$1 AND branch_id=$2 AND status='active'";
// Finance `finance_rd_pms_journal_lines`: HEAD registry SQL is a fragment
// starting at `,SUM(l.credit_minor) credit`; the `SELECT l.account_id,
// SUM(l.debit_minor) debit` prefix is reconstructed from the TS result
// shape {account_id, debit, credit}. Lead confirms before landing.
const JOURNAL_LINES_SQL: &str = r#"SELECT l.account_id,SUM(l.debit_minor)::bigint debit,SUM(l.credit_minor)::bigint credit FROM finance_journal_lines l JOIN (SELECT property_id,journal_id FROM (SELECT "id","property_id","source_key","record_id","journal_id","business_date" FROM pms_postings) pms_postings UNION SELECT property_id,opening_journal_id FROM (SELECT "id","company_id","property_id","cutover_date","property_version","definition_json","report_json","state","created_by","approved_by","opening_journal_id","version","created_at","updated_at" FROM pms_import_batches) pms_import_batches WHERE state='applied' AND opening_journal_id IS NOT NULL) p ON p.journal_id=l.journal_id JOIN finance_journals j ON j.id=l.journal_id WHERE p.property_id=$1 AND j.status='posted' GROUP BY l.account_id"#;
// Finance `finance_rd_pms_bank_transactions`: same fragment situation;
// prefix reconstructed from the TS result shape {id, transaction_date,
// external_id, amount_minor, currency, version}.
const BANK_TRANSACTIONS_SQL: &str = r#"SELECT t.id,t.transaction_date,t.external_id,t.amount_minor,t.currency,t.version
        FROM finance_bank_transactions t JOIN finance_bank_statements b ON b.id=t.statement_id
        WHERE t.company_id=$1 AND b.bank_account=$2 AND t.currency=$3 AND t.amount_minor>0 AND t.match_status IN ('unmatched','proposed')
        ORDER BY t.transaction_date DESC,t.id LIMIT 100"#;
const STRIPE_CONNECTION_SQL: &str = "SELECT 1 FROM pos_connections WHERE company_id=$1 AND state='ready' AND promptpay_enabled=true AND thb_bank_ready=true AND payout_interval='daily'";
const CONNECT_READY_SQL: &str = "SELECT 1 FROM pos_connections WHERE company_id=$1 AND state='ready' AND charges_enabled=true AND payouts_enabled=true AND (card_enabled=true OR promptpay_enabled=true) AND (livemode=false OR $2='true')";
const TOTALS_SQL: &str = concat!(
    "SELECT\n",
    "    COALESCE(SUM(CASE WHEN s.invoice_id IS NOT NULL THEN s.total_minor ELSE 0 END),0)::bigint direct_total,\n",
    "    COALESCE(SUM(CASE WHEN s.invoice_id IS NULL THEN s.total_minor ELSE 0 END),0)::bigint room_total,\n",
    "    COALESCE(SUM((SELECT SUM(p.amount_minor) FROM pos_payments p WHERE p.sale_id=s.id AND p.method='cash' AND p.state='succeeded')),0)::bigint cash_received,\n",
    "    COALESCE(SUM((SELECT SUM(p.amount_minor) FROM pos_payments p WHERE p.sale_id=s.id AND p.method='transfer' AND p.state='succeeded')),0)::bigint transfer_verified\n",
    "    FROM pos_sales s WHERE s.company_id=$1 AND s.branch_id=$2 AND s.business_date=$3 AND s.register_id IN (SELECT id FROM pos_registers WHERE property_id=$4) AND s.state='completed'\n",
    "      AND NOT EXISTS(SELECT 1 FROM pos_room_charge_reversals rr WHERE rr.sale_id=s.id)",
);
const GUARD_SAVEPOINT_SQL: &str = "SAVEPOINT pms_workspace_guard";
const GUARD_ROLLBACK_SQL: &str = "ROLLBACK TO SAVEPOINT pms_workspace_guard";
const GUARD_RELEASE_SQL: &str = "RELEASE SAVEPOINT pms_workspace_guard";

/// Generic JSON row decode, copied from the owner narrowing
/// (`pms_workspace_postgres.rs` `row_value`): jsonb, text, bigint,
/// double, boolean, null — in that order.
fn row_value(row: &PgRow) -> Result<Value, BusinessError> {
    let mut map = Map::new();
    for column in row.columns() {
        let name = column.name().to_owned();
        let index = column.ordinal();
        let value = if let Ok(Some(v)) = row.try_get::<Option<Value>, _>(index) {
            v
        } else if let Ok(Some(v)) = row.try_get::<Option<String>, _>(index) {
            Value::String(v)
        } else if let Ok(Some(v)) = row.try_get::<Option<i64>, _>(index) {
            Value::from(v)
        } else if let Ok(Some(v)) = row.try_get::<Option<f64>, _>(index) {
            match serde_json::Number::from_f64(v) {
                Some(number) => Value::Number(number),
                None => return Err(unavailable()),
            }
        } else if let Ok(Some(v)) = row.try_get::<Option<bool>, _>(index) {
            Value::from(v)
        } else if row
            .try_get::<Option<Value>, _>(index)
            .map_err(|_| unavailable())?
            .is_none()
            && row
                .try_get::<Option<String>, _>(index)
                .map_err(|_| unavailable())?
                .is_none()
        {
            Value::Null
        } else {
            return Err(unavailable());
        };
        map.insert(name, value);
    }
    Ok(Value::Object(map))
}

async fn value_rows(
    c: &mut PgConnection,
    sql: &'static str,
    binds: &[&str],
) -> Result<Vec<Value>, BusinessError> {
    let mut query = sqlx::query(sql);
    for bind in binds {
        query = query.bind(*bind);
    }
    let rows = query.fetch_all(&mut *c).await.map_err(|_| unavailable())?;
    rows.iter().map(row_value).collect()
}

const POS_TABLES_SQL: &str = "SELECT to_regclass('public.pos_shifts') IS NOT NULL AND to_regclass('public.pos_registers') IS NOT NULL AND to_regclass('public.pos_sales') IS NOT NULL AND to_regclass('public.pos_payments') IS NOT NULL AND to_regclass('public.pos_refunds') IS NOT NULL AND to_regclass('public.pos_jobs') IS NOT NULL AND to_regclass('public.pos_postings') IS NOT NULL AND to_regclass('public.pos_lines') IS NOT NULL AND to_regclass('public.pos_stock_moves') IS NOT NULL AND to_regclass('public.pos_room_charge_reversals') IS NOT NULL AND to_regclass('public.pos_room_charge_reversal_requests') IS NOT NULL AND to_regclass('public.pos_refund_payments') IS NOT NULL present";

async fn pos_tables_present(c: &mut PgConnection) -> Result<bool, BusinessError> {
    let row = sqlx::query(POS_TABLES_SQL)
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| unavailable())?
        .ok_or_else(unavailable)?;
    row.try_get("present").map_err(|_| unavailable())
}

async fn exists(
    c: &mut PgConnection,
    sql: &'static str,
    binds: &[&str],
) -> Result<bool, BusinessError> {
    let mut query = sqlx::query(sql);
    for bind in binds {
        query = query.bind(*bind);
    }
    Ok(query
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| unavailable())?
        .is_some())
}

async fn pos_totals(
    c: &mut PgConnection,
    company: &str,
    branch: &str,
    date: &str,
    property: &str,
) -> Result<(i64, i64, i64, i64), BusinessError> {
    let row = sqlx::query(TOTALS_SQL)
        .bind(company)
        .bind(branch)
        .bind(date)
        .bind(property)
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| unavailable())?
        .ok_or_else(unavailable)?;
    let amount =
        |column: &str| -> Result<i64, BusinessError> { row.try_get(column).map_err(|_| unavailable()) };
    Ok((
        amount("direct_total")?,
        amount("room_total")?,
        amount("cash_received")?,
        amount("transfer_verified")?,
    ))
}

async fn guarded_pos_totals(
    c: &mut PgConnection,
    company: &str,
    branch: &str,
    date: &str,
    property: &str,
    tx_bound: bool,
) -> Option<(i64, i64, i64, i64)> {
    if tx_bound {
        sqlx::query(GUARD_SAVEPOINT_SQL)
            .execute(&mut *c)
            .await
            .ok()?;
    }
    let counted = match pos_tables_present(c).await {
        Ok(true) => pos_totals(c, company, branch, date, property).await.ok(),
        _ => None,
    };
    if tx_bound {
        if counted.is_none() {
            sqlx::query(GUARD_ROLLBACK_SQL)
                .execute(&mut *c)
                .await
                .ok()?;
        }
        sqlx::query(GUARD_RELEASE_SQL)
            .execute(&mut *c)
            .await
            .ok()?;
    }
    counted
}

async fn guarded_exists(
    c: &mut PgConnection,
    sql: &'static str,
    binds: &[&str],
) -> bool {
    if sqlx::query(GUARD_SAVEPOINT_SQL).execute(&mut *c).await.is_err() {
        return false;
    }
    let found = exists(c, sql, binds).await.ok();
    if found.is_none()
        && sqlx::query(GUARD_ROLLBACK_SQL)
            .execute(&mut *c)
            .await
            .is_err()
    {
        return false;
    }
    if sqlx::query(GUARD_RELEASE_SQL).execute(&mut *c).await.is_err() {
        return false;
    }
    found.unwrap_or(false)
}

async fn guarded_day_controls(
    c: &mut PgConnection,
    scope: &PmsNightControlScope,
    timezone: &str,
    business_date: &str,
    totals: (i64, i64, i64, i64),
    tx_bound: bool,
) -> Result<Option<Value>, BusinessError> {
    if tx_bound {
        sqlx::query(GUARD_SAVEPOINT_SQL)
            .execute(&mut *c)
            .await
            .map_err(|_| unavailable())?;
    }
    let counted = match pos_tables_present(c).await {
        Ok(true) => night_day_controls(c, scope, timezone).await.ok(),
        _ => None,
    };
    if tx_bound {
        if counted.is_none() {
            sqlx::query(GUARD_ROLLBACK_SQL)
                .execute(&mut *c)
                .await
                .map_err(|_| unavailable())?;
        }
        sqlx::query(GUARD_RELEASE_SQL)
            .execute(&mut *c)
            .await
            .map_err(|_| unavailable())?;
    }
    Ok(counted.map(|facts| day_controls_value(&facts, business_date, totals)))
}

fn day_controls_value(
    facts: &PmsNightDayControlFacts,
    business_date: &str,
    totals: (i64, i64, i64, i64),
) -> Value {
    let (direct, room, cash, transfer) = totals;
    serde_json::json!({
        "businessDate": business_date,
        "blockers": facts.blockers(),
        "openShifts": facts.open_shifts,
        "unreviewedVariances": facts.unreviewed_variances,
        "openBills": facts.open_bills,
        "pendingPayments": facts.pending_payments,
        "pendingHotelTransfers": facts.pending_hotel_transfers,
        "pendingChargeCorrections": facts.pending_charge_corrections,
        "unpostedBookingReceipts": facts.unposted_booking_receipts,
        "failedBookingRefunds": facts.failed_booking_refunds,
        "unpostedCounterReceipts": facts.unposted_counter_receipts,
        "failedCounterRefunds": facts.failed_counter_refunds,
        "unresolvedRefunds": facts.unresolved_refunds,
        "failedJobs": facts.failed_jobs,
        "missingRoomCharges": facts.missing_room_charges,
        "missingDirectInvoices": facts.missing_direct_invoices,
        "unmatchedVerifiedTransfers": facts.unmatched_verified_transfers,
        "unmatchedVerifiedHotelTransfers": facts.unmatched_verified_hotel_transfers,
        "unbalancedJournals": facts.unbalanced_journals,
        "directSalesMinor": direct,
        "roomChargesMinor": room,
        "cashReceivedMinor": cash,
        "verifiedTransferMinor": transfer,
        "stockValueMinor": facts.stock_value_minor,
        "stockLedgerMinor": facts.stock_ledger_minor,
    })
}

const OPEN_SHIFTS_SQL: &str = "SELECT count(*) n FROM pos_shifts WHERE company_id=$1 AND branch_id=$2 AND register_id IN (SELECT id FROM pos_registers WHERE property_id=$3) AND state='open'";
const UNREVIEWED_VARIANCES_SQL: &str = "SELECT count(*) n FROM pos_shifts WHERE company_id=$1 AND branch_id=$2 AND register_id IN (SELECT id FROM pos_registers WHERE property_id=$3) AND state='closed' AND COALESCE(variance_minor,0)<>0";
const OPEN_BILLS_SQL: &str = "SELECT count(*) n FROM pos_sales WHERE company_id=$1 AND branch_id=$2 AND business_date=$3 AND register_id IN (SELECT id FROM pos_registers WHERE property_id=$4) AND state IN ('open','held','payment_pending')";
const PENDING_PAYMENTS_SQL: &str = "SELECT count(*) n FROM pos_payments p JOIN pos_sales s ON s.id=p.sale_id WHERE s.company_id=$1 AND s.branch_id=$2 AND s.business_date=$3 AND s.register_id IN (SELECT id FROM pos_registers WHERE property_id=$4) AND p.state IN ('requested','pending','exception')";
const PENDING_REVERSALS_SQL: &str = "SELECT count(*) n FROM pos_room_charge_reversal_requests WHERE company_id=$1 AND property_id=$2 AND state IN ('requested','pos_approved')";
const UNRESOLVED_REFUNDS_SQL: &str = "SELECT count(*) n FROM pos_refunds WHERE company_id=$1 AND branch_id=$2 AND accounting_date=$3 AND sale_id IN (SELECT s.id FROM pos_sales s JOIN pos_registers r ON r.id=s.register_id WHERE r.property_id=$4) AND state IN ('requested','approved','processing','exception')";
const FAILED_JOBS_SQL: &str = "SELECT count(*) n FROM pos_jobs WHERE company_id=$1 AND EXISTS(SELECT 1 FROM pos_sales s JOIN pos_registers r ON r.id=s.register_id WHERE r.property_id=$2 AND (s.id=pos_jobs.record_id OR EXISTS(SELECT 1 FROM pos_payments pay WHERE pay.sale_id=s.id AND pay.id=pos_jobs.record_id) OR EXISTS(SELECT 1 FROM pos_refunds refund WHERE refund.sale_id=s.id AND refund.id=pos_jobs.record_id) OR EXISTS(SELECT 1 FROM pos_refund_payments rp JOIN pos_refunds rf ON rf.id=rp.refund_id WHERE rp.id=pos_jobs.record_id AND rf.sale_id=s.id))) AND state='exception' AND kind NOT IN ('connect','connect_refresh')";
const ROOM_CANDIDATES_SQL: &str = "SELECT s.id,s.total_minor FROM pos_sales s WHERE s.company_id=$1 AND s.branch_id=$2 AND s.business_date=$3 AND s.register_id IN (SELECT id FROM pos_registers WHERE property_id=$4) AND s.state='completed' AND s.invoice_id IS NULL AND NOT EXISTS(SELECT 1 FROM pos_room_charge_reversals rr WHERE rr.sale_id=s.id)";
const DIRECT_CANDIDATES_SQL: &str = "SELECT s.id,s.invoice_id,s.total_minor,s.tax_minor,s.currency FROM pos_sales s WHERE s.company_id=$1 AND s.branch_id=$2 AND s.business_date=$3 AND s.state='completed' AND s.register_id IN (SELECT id FROM pos_registers WHERE property_id=$4) AND s.invoice_id IS NOT NULL";
const DIRECT_POSTING_SQL: &str = "SELECT 1 FROM pos_postings WHERE company_id=$1 AND source_key=$2";
const TRANSFER_CANDIDATES_SQL: &str = "SELECT p.finance_payment_id,p.reference,p.amount_minor,s.currency FROM pos_payments p JOIN pos_sales s ON s.id=p.sale_id WHERE s.company_id=$1 AND s.branch_id=$2 AND s.business_date=$3 AND s.register_id IN (SELECT id FROM pos_registers WHERE property_id=$4) AND p.method='transfer' AND p.state='succeeded'";
const STOCK_MOVES_POS_SQL: &str = "SELECT m.warehouse_id,m.value_minor FROM pos_stock_moves m WHERE m.company_id=$1 AND m.movement_date=$2 AND EXISTS(SELECT 1 FROM pos_sales s JOIN pos_registers r ON r.id=s.register_id WHERE r.property_id=$3 AND (s.id=m.source_id OR EXISTS(SELECT 1 FROM pos_lines l WHERE l.sale_id=s.id AND l.fulfillment_id=m.fulfillment_id)))";
const INVENTORY_ACCOUNTS_SQL: &str = "SELECT DISTINCT s.accounts_json::jsonb->>'inventory' inv FROM pos_sales s WHERE s.company_id=$1 AND s.branch_id=$2";
const SALE_SOURCE_IDS_SQL: &str = "SELECT s.id FROM pos_sales s JOIN pos_registers r ON r.id=s.register_id WHERE r.property_id=$1 AND s.company_id=$2";
const FULFILLMENT_SOURCE_IDS_SQL: &str = "SELECT l.fulfillment_id id FROM pos_lines l JOIN pos_sales s ON s.id=l.sale_id JOIN pos_registers r ON r.id=s.register_id WHERE r.property_id=$1 AND s.company_id=$2 AND l.fulfillment_id IS NOT NULL";
const REFUND_SOURCE_IDS_SQL: &str = "SELECT rf.id FROM pos_refunds rf JOIN pos_sales s ON s.id=rf.sale_id JOIN pos_registers r ON r.id=s.register_id WHERE r.property_id=$1 AND s.company_id=$2";
const SHIFT_SOURCE_IDS_SQL: &str = "SELECT sh.id FROM pos_shifts sh JOIN pos_registers r ON r.id=sh.register_id WHERE r.property_id=$1 AND sh.company_id=$2";
const PENDING_HOTEL_TRANSFERS_SQL: &str = "SELECT count(*) n FROM pms_transfer_requests WHERE company_id=$1 AND property_id=$2 AND business_date=$3 AND state='pending'";
const CHARGE_CORRECTION_PENDING_SQL: &str = "SELECT count(*) n FROM pms_charge_corrections WHERE company_id=$1 AND property_id=$2 AND status='pending'";
const UNPOSTED_BOOKING_RECEIPTS_SQL: &str = "SELECT count(*) n FROM pms_booking_payments WHERE property_id=$1 AND company_id=$2 AND paid_at IS NOT NULL AND status IN ('payment_pending','expired') AND to_char(to_timestamp(paid_at/1000.0) AT TIME ZONE $3,'YYYY-MM-DD')<=$4";
const FAILED_BOOKING_REFUNDS_SQL: &str = "SELECT count(*) n FROM pms_booking_refund_requests r JOIN pms_booking_payments p ON p.id=r.payment_id WHERE p.property_id=$1 AND p.company_id=$2 AND (r.state='failed' OR (r.state IN ('approved','processing','requires_action') AND r.last_error IS NOT NULL)) AND to_char(to_timestamp(r.created_at/1000.0) AT TIME ZONE $3,'YYYY-MM-DD')<=$4";
const UNPOSTED_COUNTER_RECEIPTS_SQL: &str = "SELECT count(*) n FROM pms_stripe_payments WHERE property_id=$1 AND company_id=$2 AND received_at IS NOT NULL AND state IN ('requested','pending','cancelled') AND to_char(to_timestamp(received_at/1000.0) AT TIME ZONE $3,'YYYY-MM-DD')<=$4";
const FAILED_COUNTER_REFUNDS_SQL: &str = "SELECT count(*) n FROM pms_stripe_payments WHERE property_id=$1 AND company_id=$2 AND (refund_state='failed' OR (refund_state IN ('approved','processing','requires_action') AND last_error IS NOT NULL)) AND to_char(to_timestamp(COALESCE(received_at,created_at)/1000.0) AT TIME ZONE $3,'YYYY-MM-DD')<=$4";
const UNMATCHED_HOTEL_TRANSFERS_SQL: &str = "SELECT count(*) n FROM pms_transfer_requests r WHERE r.company_id=$1 AND r.property_id=$2 AND r.business_date=$3 AND r.state='verified' AND NOT EXISTS(SELECT 1 FROM finance_bank_transactions t JOIN finance_bank_statements b ON b.id=t.statement_id WHERE t.id=r.bank_transaction_id AND t.company_id=r.company_id AND t.match_status='matched' AND t.matched_type='payment' AND t.matched_id=r.finance_payment_id AND t.external_id=r.reference AND t.amount_minor=r.amount_minor AND t.currency=r.currency AND b.bank_account=(SELECT p.config_json::jsonb->'accounts'->>'bank' FROM pms_properties p WHERE p.id=r.property_id))";
const ROOM_ENTRIES_SQL: &str = "SELECT ps.source_key,(e.data_json::jsonb->>'total')::bigint total FROM pms_sources ps JOIN (SELECT \"id\",\"property_id\",\"source_key\",\"record_id\",\"journal_id\",\"business_date\" FROM pms_postings) pp ON pp.property_id=ps.property_id AND pp.record_id=ps.record_id JOIN (SELECT \"id\",\"property_id\",\"kind\",\"data_json\",\"version\",\"updated_at\" FROM pms_records) e ON e.id=ps.record_id AND e.property_id=ps.property_id AND e.kind='entry' WHERE ps.property_id=$1 AND ps.source_key LIKE 'pos:%'";
const FINANCE_INVOICE_SQL: &str = "SELECT source_id,total_minor,tax_minor,currency,status FROM finance_invoices WHERE company_id=$1 AND source_type='pos' AND id=$2";
const MATCHED_TRANSFER_SQL: &str = "SELECT 1 FROM finance_bank_transactions t WHERE t.company_id=$1 AND t.matched_type='payment' AND t.matched_id=$2 AND t.match_status='matched' AND t.external_id=$3 AND t.amount_minor=$4 AND t.currency=$5";
const WAREHOUSE_IDS_SQL: &str = "SELECT id FROM commerce_warehouses WHERE branch_id=$1";
const STOCK_LEDGER_LINES_SQL: &str = "SELECT j.source_id,l.account_id,l.debit_minor,l.credit_minor FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id WHERE j.company_id=$1 AND j.entry_date=$2 AND j.source_type='pos' AND j.status='posted' AND l.dimension_json::jsonb->>'branchId'=$3";
const JOURNALS_SQL: &str = "SELECT id,source_type,source_id FROM finance_journals WHERE company_id=$1 AND entry_date=$2 AND status='posted'";
const JOURNAL_AGG_SQL: &str = "SELECT l.journal_id,COALESCE(SUM(l.debit_minor),0)::bigint debit,COALESCE(SUM(l.credit_minor),0)::bigint credit,COALESCE(BOOL_OR(l.dimension_json::jsonb->>'branchId'=$3),false) scoped FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id WHERE j.company_id=$1 AND j.entry_date=$2 AND j.status='posted' GROUP BY l.journal_id";
const PMS_JOURNAL_IDS_SQL: &str = "SELECT DISTINCT journal_id FROM pms_postings WHERE property_id=$1";

fn text_field(row: &Value, field: &str) -> Option<String> {
    row.get(field).and_then(Value::as_str).map(str::to_owned)
}

fn int_field(row: &Value, field: &str) -> Option<i64> {
    row.get(field).and_then(Value::as_i64)
}

async fn count1(
    c: &mut PgConnection,
    sql: &'static str,
    binds: &[&str],
) -> Result<i64, BusinessError> {
    let mut query = sqlx::query(sql);
    for bind in binds {
        query = query.bind(*bind);
    }
    let row = query
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| unavailable())?
        .ok_or_else(unavailable)?;
    row.try_get::<i64, _>("n").map_err(|_| unavailable())
}

async fn id_set(
    c: &mut PgConnection,
    sql: &'static str,
    binds: &[&str],
    field: &str,
) -> Result<HashSet<String>, BusinessError> {
    Ok(value_rows(c, sql, binds)
        .await?
        .iter()
        .filter_map(|row| text_field(row, field))
        .collect())
}

#[derive(Clone, Copy, Default)]
struct PosDayCounts {
    open_shifts: i64,
    unreviewed_variances: i64,
    open_bills: i64,
    pending_payments: i64,
    pending_reversals: i64,
    unresolved_refunds: i64,
    failed_jobs: i64,
}

#[derive(Clone, Copy, Default)]
struct HoldingDayCounts {
    pending_hotel_transfers: i64,
    charge_corrections: i64,
    unposted_booking_receipts: i64,
    failed_booking_refunds: i64,
    unposted_counter_receipts: i64,
    failed_counter_refunds: i64,
    unmatched_verified_hotel_transfers: i64,
}

#[derive(Clone, Copy, Default)]
struct CrossDayCounts {
    missing_room_charges: i64,
    missing_direct_invoices: i64,
    unmatched_verified_transfers: i64,
    stock_value_minor: i64,
    stock_ledger_minor: i64,
    unbalanced_journals: i64,
}

fn merge_day_controls(
    pos: Option<PosDayCounts>,
    holding: Option<HoldingDayCounts>,
    cross: Option<CrossDayCounts>,
) -> Option<PmsNightDayControlFacts> {
    let pos = pos?;
    let holding = holding?;
    let cross = cross?;
    Some(PmsNightDayControlFacts {
        open_shifts: pos.open_shifts,
        unreviewed_variances: pos.unreviewed_variances,
        open_bills: pos.open_bills,
        pending_payments: pos.pending_payments,
        pending_hotel_transfers: holding.pending_hotel_transfers,
        pending_charge_corrections: holding
            .charge_corrections
            .checked_add(pos.pending_reversals)?,
        unposted_booking_receipts: holding.unposted_booking_receipts,
        failed_booking_refunds: holding.failed_booking_refunds,
        unposted_counter_receipts: holding.unposted_counter_receipts,
        failed_counter_refunds: holding.failed_counter_refunds,
        unresolved_refunds: pos.unresolved_refunds,
        failed_jobs: pos.failed_jobs,
        missing_room_charges: cross.missing_room_charges,
        missing_direct_invoices: cross.missing_direct_invoices,
        unmatched_verified_transfers: cross.unmatched_verified_transfers,
        unmatched_verified_hotel_transfers: holding.unmatched_verified_hotel_transfers,
        unbalanced_journals: cross.unbalanced_journals,
        stock_value_minor: cross.stock_value_minor,
        stock_ledger_minor: cross.stock_ledger_minor,
    })
}

async fn pos_day_counts(
    c: &mut PgConnection,
    s: &PmsNightControlScope,
) -> Result<PosDayCounts, BusinessError> {
    let (company, branch, property, date) = (
        s.company_id.as_str(),
        s.branch_id.as_str(),
        s.property_id.as_str(),
        s.business_date.as_str(),
    );
    Ok(PosDayCounts {
        open_shifts: count1(c, OPEN_SHIFTS_SQL, &[company, branch, property]).await?,
        unreviewed_variances: count1(c, UNREVIEWED_VARIANCES_SQL, &[company, branch, property])
            .await?,
        open_bills: count1(c, OPEN_BILLS_SQL, &[company, branch, date, property]).await?,
        pending_payments: count1(c, PENDING_PAYMENTS_SQL, &[company, branch, date, property])
            .await?,
        pending_reversals: count1(c, PENDING_REVERSALS_SQL, &[company, property]).await?,
        unresolved_refunds: count1(
            c,
            UNRESOLVED_REFUNDS_SQL,
            &[company, branch, date, property],
        )
        .await?,
        failed_jobs: count1(c, FAILED_JOBS_SQL, &[company, property]).await?,
    })
}

async fn holding_day_counts(
    c: &mut PgConnection,
    s: &PmsNightControlScope,
    tz: &str,
) -> Result<HoldingDayCounts, BusinessError> {
    let (company, property, date) = (
        s.company_id.as_str(),
        s.property_id.as_str(),
        s.business_date.as_str(),
    );
    Ok(HoldingDayCounts {
        pending_hotel_transfers: count1(
            c,
            PENDING_HOTEL_TRANSFERS_SQL,
            &[company, property, date],
        )
        .await?,
        charge_corrections: count1(c, CHARGE_CORRECTION_PENDING_SQL, &[company, property])
            .await?,
        unposted_booking_receipts: count1(
            c,
            UNPOSTED_BOOKING_RECEIPTS_SQL,
            &[property, company, tz, date],
        )
        .await?,
        failed_booking_refunds: count1(
            c,
            FAILED_BOOKING_REFUNDS_SQL,
            &[property, company, tz, date],
        )
        .await?,
        unposted_counter_receipts: count1(
            c,
            UNPOSTED_COUNTER_RECEIPTS_SQL,
            &[property, company, tz, date],
        )
        .await?,
        failed_counter_refunds: count1(
            c,
            FAILED_COUNTER_REFUNDS_SQL,
            &[property, company, tz, date],
        )
        .await?,
        unmatched_verified_hotel_transfers: count1(
            c,
            UNMATCHED_HOTEL_TRANSFERS_SQL,
            &[company, property, date],
        )
        .await?,
    })
}

struct PosCrossParts {
    room_candidates: Vec<Value>,
    direct_candidates: Vec<Value>,
    direct_posted: HashSet<String>,
    transfer_candidates: Vec<Value>,
    stock_moves: Vec<Value>,
    inventory_accounts: HashSet<String>,
    source_ids: HashSet<String>,
}

async fn pos_cross_parts(
    c: &mut PgConnection,
    s: &PmsNightControlScope,
) -> Result<PosCrossParts, BusinessError> {
    let (company, branch, property, date) = (
        s.company_id.as_str(),
        s.branch_id.as_str(),
        s.property_id.as_str(),
        s.business_date.as_str(),
    );
    let room_candidates = value_rows(
        c,
        ROOM_CANDIDATES_SQL,
        &[company, branch, date, property],
    )
    .await?;
    let direct_candidates = value_rows(
        c,
        DIRECT_CANDIDATES_SQL,
        &[company, branch, date, property],
    )
    .await?;
    let mut direct_posted = HashSet::new();
    for candidate in &direct_candidates {
        let id = text_field(candidate, "id").unwrap_or_default();
        let key = format!("sale:{id}");
        if exists(c, DIRECT_POSTING_SQL, &[company, key.as_str()]).await? {
            direct_posted.insert(id);
        }
    }
    let transfer_candidates = value_rows(
        c,
        TRANSFER_CANDIDATES_SQL,
        &[company, branch, date, property],
    )
    .await?;
    let stock_moves = value_rows(c, STOCK_MOVES_POS_SQL, &[company, date, property]).await?;
    let inventory_accounts = id_set(c, INVENTORY_ACCOUNTS_SQL, &[company, branch], "inv").await?;
    let mut source_ids = id_set(c, SALE_SOURCE_IDS_SQL, &[property, company], "id").await?;
    source_ids.extend(
        id_set(c, FULFILLMENT_SOURCE_IDS_SQL, &[property, company], "id").await?,
    );
    source_ids.extend(id_set(c, REFUND_SOURCE_IDS_SQL, &[property, company], "id").await?);
    source_ids.extend(id_set(c, SHIFT_SOURCE_IDS_SQL, &[property, company], "id").await?);
    Ok(PosCrossParts {
        room_candidates,
        direct_candidates,
        direct_posted,
        transfer_candidates,
        stock_moves,
        inventory_accounts,
        source_ids,
    })
}

async fn holding_cross_counts(
    c: &mut PgConnection,
    s: &PmsNightControlScope,
    parts: &PosCrossParts,
) -> Result<CrossDayCounts, BusinessError> {
    let (company, branch, property, date) = (
        s.company_id.as_str(),
        s.branch_id.as_str(),
        s.property_id.as_str(),
        s.business_date.as_str(),
    );
    let entries = value_rows(c, ROOM_ENTRIES_SQL, &[property]).await?;
    let mut room_entries = HashSet::new();
    for entry in &entries {
        room_entries.insert(format!(
            "{}|{:?}",
            text_field(entry, "source_key").unwrap_or_default(),
            int_field(entry, "total")
        ));
    }
    let mut missing_room_charges = 0i64;
    for candidate in &parts.room_candidates {
        let id = text_field(candidate, "id").unwrap_or_default();
        let key = format!(
            "pos:{id}:{id}|{:?}",
            int_field(candidate, "total_minor")
        );
        if !room_entries.contains(&key) {
            missing_room_charges += 1;
        }
    }
    let mut missing_direct_invoices = 0i64;
    for candidate in &parts.direct_candidates {
        let id = text_field(candidate, "id").unwrap_or_default();
        let invoice_id = text_field(candidate, "invoice_id").unwrap_or_default();
        let invoices = value_rows(c, FINANCE_INVOICE_SQL, &[company, invoice_id.as_str()]).await?;
        let invoice_ok = invoices.iter().any(|invoice| {
            text_field(invoice, "source_id").as_deref() == Some(id.as_str())
                && int_field(invoice, "total_minor") == int_field(candidate, "total_minor")
                && int_field(invoice, "tax_minor") == int_field(candidate, "tax_minor")
                && text_field(invoice, "currency") == text_field(candidate, "currency")
                && text_field(invoice, "status").as_deref() == Some("paid")
        });
        if !invoice_ok || !parts.direct_posted.contains(&id) {
            missing_direct_invoices += 1;
        }
    }
    let mut unmatched_verified_transfers = 0i64;
    for candidate in &parts.transfer_candidates {
        let matched = match (
            text_field(candidate, "finance_payment_id"),
            text_field(candidate, "reference"),
            int_field(candidate, "amount_minor"),
            text_field(candidate, "currency"),
        ) {
            (Some(matched_id), Some(reference), Some(amount), Some(currency)) => sqlx::query(
                MATCHED_TRANSFER_SQL,
            )
            .bind(company)
            .bind(matched_id)
            .bind(reference)
            .bind(amount)
            .bind(currency)
            .fetch_optional(&mut *c)
            .await
            .map_err(|_| unavailable())?
            .is_some(),
            _ => false,
        };
        if !matched {
            unmatched_verified_transfers += 1;
        }
    }
    let warehouse_ids = id_set(c, WAREHOUSE_IDS_SQL, &[branch], "id").await?;
    let mut stock_value_minor = 0i64;
    for movement in &parts.stock_moves {
        if warehouse_ids.contains(&text_field(movement, "warehouse_id").unwrap_or_default()) {
            if let Some(value) = int_field(movement, "value_minor") {
                stock_value_minor = stock_value_minor
                    .checked_add(value)
                    .ok_or_else(unavailable)?;
            }
        }
    }
    let ledger_lines = value_rows(c, STOCK_LEDGER_LINES_SQL, &[company, date, branch]).await?;
    let mut stock_ledger_minor = 0i64;
    for line in &ledger_lines {
        let account_ok = text_field(line, "account_id")
            .is_some_and(|account| parts.inventory_accounts.contains(&account));
        let source_ok = text_field(line, "source_id")
            .is_some_and(|source| parts.source_ids.contains(&source));
        if account_ok && source_ok {
            if let (Some(debit), Some(credit)) =
                (int_field(line, "debit_minor"), int_field(line, "credit_minor"))
            {
                let delta = debit.checked_sub(credit).ok_or_else(unavailable)?;
                stock_ledger_minor = stock_ledger_minor
                    .checked_add(delta)
                    .ok_or_else(unavailable)?;
            }
        }
    }
    let journals = value_rows(c, JOURNALS_SQL, &[company, date]).await?;
    let mut journal_scope: HashMap<String, (Option<String>, Option<String>)> = HashMap::new();
    for journal in &journals {
        if let Some(id) = text_field(journal, "id") {
            journal_scope.insert(
                id,
                (
                    text_field(journal, "source_type"),
                    text_field(journal, "source_id"),
                ),
            );
        }
    }
    let pms_journals = id_set(c, PMS_JOURNAL_IDS_SQL, &[property], "journal_id").await?;
    let aggregates = value_rows(c, JOURNAL_AGG_SQL, &[company, date, branch]).await?;
    let mut unbalanced_journals = 0i64;
    for line in &aggregates {
        let journal_id = text_field(line, "journal_id").unwrap_or_default();
        let Some((source_type, source_id)) = journal_scope.get(&journal_id) else {
            continue;
        };
        let scoped = line.get("scoped").and_then(Value::as_bool).unwrap_or(false);
        let qualifies = pms_journals.contains(&journal_id)
            || (source_type.as_deref() == Some("pos")
                && scoped
                && source_id
                    .as_ref()
                    .is_some_and(|source| parts.source_ids.contains(source)));
        if qualifies && int_field(line, "debit") != int_field(line, "credit") {
            unbalanced_journals += 1;
        }
    }
    Ok(CrossDayCounts {
        missing_room_charges,
        missing_direct_invoices,
        unmatched_verified_transfers,
        stock_value_minor,
        stock_ledger_minor,
        unbalanced_journals,
    })
}

async fn split_controls_once(
    pos_c: &mut PgConnection,
    holding_c: &mut PgConnection,
    scope: &PmsNightControlScope,
    timezone: &str,
) -> Result<Option<PmsNightDayControlFacts>, BusinessError> {
    let pos_counts = match pos_day_counts(pos_c, scope).await {
        Ok(counts) => counts,
        Err(_) => return Ok(None),
    };
    let pos_cross = match pos_cross_parts(pos_c, scope).await {
        Ok(parts) => parts,
        Err(_) => return Ok(None),
    };
    sqlx::query(GUARD_SAVEPOINT_SQL)
        .execute(&mut *holding_c)
        .await
        .map_err(|_| unavailable())?;
    let merged = match holding_day_counts(holding_c, scope, timezone).await {
        Ok(holding) => match holding_cross_counts(holding_c, scope, &pos_cross).await {
            Ok(cross) => merge_day_controls(Some(pos_counts), Some(holding), Some(cross)),
            Err(_) => None,
        },
        Err(_) => None,
    };
    if merged.is_none() {
        sqlx::query(GUARD_ROLLBACK_SQL)
            .execute(&mut *holding_c)
            .await
            .map_err(|_| unavailable())?;
    }
    sqlx::query(GUARD_RELEASE_SQL)
        .execute(&mut *holding_c)
        .await
        .map_err(|_| unavailable())?;
    Ok(merged)
}

pub(crate) async fn split_night_day_controls(
    pos_c: &mut PgConnection,
    holding_c: &mut PgConnection,
    scope: &PmsNightControlScope,
    timezone: &str,
) -> Result<PmsNightDayControlFacts, BusinessError> {
    split_controls_once(pos_c, holding_c, scope, timezone)
        .await?
        .ok_or_else(unavailable)
}

async fn split_day_controls(
    pos_c: &mut PgConnection,
    holding_c: &mut PgConnection,
    scope: &PmsNightControlScope,
    timezone: &str,
    business_date: &str,
    totals: (i64, i64, i64, i64),
) -> Result<Option<Value>, BusinessError> {
    Ok(split_controls_once(pos_c, holding_c, scope, timezone)
        .await?
        .map(|facts| day_controls_value(&facts, business_date, totals)))
}

#[derive(Clone, PartialEq)]
struct PmsWorkspaceFactsScope {
    property_id: String,
    branch_id: String,
    business_date: String,
    bank: String,
    currency: String,
}

#[derive(Clone)]
pub enum PmsWorkspacePosReads {
    Split(DatabasePool),
    LegacyHolding,
    Unconfigured,
}

pub fn resolve_workspace_pos_reads(
    pos_pool: Option<DatabasePool>,
    legacy_holding: bool,
) -> PmsWorkspacePosReads {
    match (pos_pool, legacy_holding) {
        (Some(pool), _) => PmsWorkspacePosReads::Split(pool),
        (None, true) => PmsWorkspacePosReads::LegacyHolding,
        (None, false) => PmsWorkspacePosReads::Unconfigured,
    }
}

/// Cached cross-owner facts. `company_id` keys the company-only facts;
/// `actor_branch_id` keys `branches`; `warehouse_branch_id` is the
/// selected branch else the actor branch else `""` (owner/TS bind);
/// `property_scope` keys the property-bound facts and is `None` when
/// no property is selected.
pub struct PmsWorkspaceCrossOwnerImpl {
    company_id: String,
    actor_branch_id: Option<String>,
    warehouse_branch_id: String,
    property_scope: Option<PmsWorkspaceFactsScope>,
    branches: Vec<Value>,
    accounts: Vec<Value>,
    charts: Vec<Value>,
    parties: Vec<Value>,
    products: Vec<Value>,
    warehouses: Vec<Value>,
    journal_lines: Vec<Value>,
    bank_transactions: Vec<Value>,
    stripe_connection: bool,
    connect_ready: bool,
    booking_email_configured: bool,
    day_controls: Option<Value>,
}

impl PmsWorkspaceCrossOwnerImpl {
    fn company(&self, company_id: &str) -> Result<(), BusinessError> {
        if self.company_id == company_id {
            Ok(())
        } else {
            Err(unavailable())
        }
    }
}

impl PmsWorkspaceCrossOwner for PmsWorkspaceCrossOwnerImpl {
    type Error = BusinessError;

    fn branches<'a>(
        &'a mut self,
        company_id: &'a str,
        branch_id: Option<&'a str>,
    ) -> PmsBoardFuture<'a, Vec<Value>, Self::Error> {
        let out = match self.company(company_id) {
            Ok(()) if self.actor_branch_id.as_deref() == branch_id => Ok(self.branches.clone()),
            Ok(()) => Err(unavailable()),
            Err(error) => Err(error),
        };
        Box::pin(async move { out })
    }

    fn accounts<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<Value>, Self::Error> {
        let out = self.company(company_id).map(|()| self.accounts.clone());
        Box::pin(async move { out })
    }

    fn charts<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<Value>, Self::Error> {
        let out = self.company(company_id).map(|()| self.charts.clone());
        Box::pin(async move { out })
    }

    fn parties<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<Value>, Self::Error> {
        let out = self.company(company_id).map(|()| self.parties.clone());
        Box::pin(async move { out })
    }

    fn products<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<Value>, Self::Error> {
        let out = self.company(company_id).map(|()| self.products.clone());
        Box::pin(async move { out })
    }

    fn warehouses<'a>(
        &'a mut self,
        company_id: &'a str,
        branch_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<Value>, Self::Error> {
        let out = match self.company(company_id) {
            Ok(()) if self.warehouse_branch_id == branch_id => Ok(self.warehouses.clone()),
            Ok(()) => Err(unavailable()),
            Err(error) => Err(error),
        };
        Box::pin(async move { out })
    }

    fn journal_lines<'a>(
        &'a mut self,
        property_id: &'a str,
    ) -> PmsBoardFuture<'a, Vec<Value>, Self::Error> {
        let out = match &self.property_scope {
            Some(scope) if scope.property_id == property_id => Ok(self.journal_lines.clone()),
            _ => Err(unavailable()),
        };
        Box::pin(async move { out })
    }

    fn bank_transactions<'a>(
        &'a mut self,
        company_id: &'a str,
        bank_account: &'a str,
        currency: &'a str,
    ) -> PmsBoardFuture<'a, Vec<Value>, Self::Error> {
        let out = match (&self.property_scope, self.company(company_id)) {
            (Some(scope), Ok(())) if scope.bank == bank_account && scope.currency == currency => {
                Ok(self.bank_transactions.clone())
            }
            _ => Err(unavailable()),
        };
        Box::pin(async move { out })
    }

    fn stripe_connection<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, bool, Self::Error> {
        let out = self.company(company_id).map(|()| self.stripe_connection);
        Box::pin(async move { out })
    }

    fn connect_ready<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> PmsBoardFuture<'a, bool, Self::Error> {
        let out = self.company(company_id).map(|()| self.connect_ready);
        Box::pin(async move { out })
    }

    fn booking_email_configured<'a>(&'a mut self) -> PmsBoardFuture<'a, bool, Self::Error> {
        let out = Ok(self.booking_email_configured);
        Box::pin(async move { out })
    }

    fn day_controls<'a>(
        &'a mut self,
        company_id: &'a str,
        branch_id: &'a str,
        property_id: &'a str,
        business_date: &'a str,
    ) -> PmsBoardFuture<'a, Option<Value>, Self::Error> {
        let out = match (&self.property_scope, self.company(company_id)) {
            (Some(scope), Ok(()))
                if scope.branch_id == branch_id
                    && scope.property_id == property_id
                    && scope.business_date == business_date =>
            {
                Ok(self.day_controls.clone())
            }
            _ => Err(unavailable()),
        };
        Box::pin(async move { out })
    }
}

/// Read every cross-owner fact on this connection before the workspace
/// repository borrows it. Any failure collapses to `PMS_UNAVAILABLE`.
pub async fn precompute_workspace_cross_owner(
    connection: &mut PgConnection,
    actor: &PmsBoardActor,
    selected: Option<&PmsPropertyRow>,
    pos_reads: &PmsWorkspacePosReads,
) -> Result<PmsWorkspaceCrossOwnerImpl, BusinessError> {
    let company = actor.company_id.as_str();
    let branches = match actor.branch_id.as_deref() {
        Some(branch) => value_rows(connection, BRANCHES_SCOPED_SQL, &[company, branch]).await?,
        None => value_rows(connection, BRANCHES_ALL_SQL, &[company]).await?,
    };
    let accounts = value_rows(connection, ACCOUNTS_SQL, &[company]).await?;
    let charts = value_rows(connection, CHARTS_SQL, &[company]).await?;
    let parties = value_rows(connection, PARTIES_SQL, &[company]).await?;
    let products = value_rows(connection, PRODUCTS_SQL, &[company]).await?;
    let warehouse_branch_id = selected
        .map(|row| row.branch_id.clone())
        .or_else(|| actor.branch_id.clone())
        .unwrap_or_default();
    let warehouses = value_rows(
        connection,
        WAREHOUSES_SQL,
        &[company, warehouse_branch_id.as_str()],
    )
    .await?;
    let mut pos_connection = match pos_reads {
        PmsWorkspacePosReads::Split(pool) => Some(
            pool.raw()
                .acquire()
                .await
                .map_err(|_| unavailable())?,
        ),
        PmsWorkspacePosReads::LegacyHolding | PmsWorkspacePosReads::Unconfigured => None,
    };
    let stripe_live =
        std::env::var("PMS_STRIPE_LIVE_ENABLED").unwrap_or_else(|_| "false".to_owned());
    let stripe_connection = match &mut pos_connection {
        Some(pos) => exists(&mut *pos, STRIPE_CONNECTION_SQL, &[company]).await?,
        None if matches!(pos_reads, PmsWorkspacePosReads::LegacyHolding) => {
            guarded_exists(connection, STRIPE_CONNECTION_SQL, &[company]).await
        }
        None => false,
    };
    let connect_ready = match &mut pos_connection {
        Some(pos) => {
            exists(&mut *pos, CONNECT_READY_SQL, &[company, stripe_live.as_str()]).await?
        }
        None if matches!(pos_reads, PmsWorkspacePosReads::LegacyHolding) => {
            guarded_exists(connection, CONNECT_READY_SQL, &[company, stripe_live.as_str()]).await
        }
        None => false,
    };
    let booking_email_configured = std::env::var("RESEND_API_KEY")
        .map(|value| !value.is_empty())
        .unwrap_or(false)
        && std::env::var("RESEND_FROM")
            .map(|value| !value.is_empty())
            .unwrap_or(false);
    let (property_scope, journal_lines, bank_transactions, day_controls) = match selected {
        Some(row) => {
            let property = row.view().map_err(|_| unavailable())?;
            let bank = property
                .config
                .get("accounts")
                .and_then(|value| value.get("bank"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let currency = property
                .config
                .get("currency")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let scope = PmsWorkspaceFactsScope {
                property_id: row.id.clone(),
                branch_id: row.branch_id.clone(),
                business_date: row.business_date.clone(),
                bank: bank.clone(),
                currency: currency.clone(),
            };
            let journal_lines =
                value_rows(connection, JOURNAL_LINES_SQL, &[row.id.as_str()]).await?;
            let bank_transactions = value_rows(
                connection,
                BANK_TRANSACTIONS_SQL,
                &[company, bank.as_str(), currency.as_str()],
            )
            .await?;
            let control_scope = PmsNightControlScope {
                company_id: company.to_owned(),
                branch_id: row.branch_id.clone(),
                property_id: row.id.clone(),
                business_date: row.business_date.clone(),
            };
            let timezone = property_timezone(&row.config_json)?;
            let totals = match &mut pos_connection {
                Some(pos) => {
                    guarded_pos_totals(
                        &mut *pos,
                        company,
                        &row.branch_id,
                        &row.business_date,
                        &row.id,
                        false,
                    )
                    .await
                }
                None if matches!(pos_reads, PmsWorkspacePosReads::LegacyHolding) => {
                    guarded_pos_totals(
                        connection,
                        company,
                        &row.branch_id,
                        &row.business_date,
                        &row.id,
                        true,
                    )
                    .await
                }
                None => None,
            };
            let day_controls = match totals {
                None => None,
                Some(totals) => match &mut pos_connection {
                    Some(pos) => {
                        split_day_controls(
                            &mut *pos,
                            connection,
                            &control_scope,
                            &timezone,
                            &row.business_date,
                            totals,
                        )
                        .await?
                    }
                    None if matches!(pos_reads, PmsWorkspacePosReads::LegacyHolding) => {
                        guarded_day_controls(
                            connection,
                            &control_scope,
                            &timezone,
                            &row.business_date,
                            totals,
                            true,
                        )
                        .await?
                    }
                    None => None,
                },
            };
            (
                Some(scope),
                journal_lines,
                bank_transactions,
                day_controls,
            )
        }
        None => (None, Vec::new(), Vec::new(), None),
    };
    Ok(PmsWorkspaceCrossOwnerImpl {
        company_id: company.to_owned(),
        actor_branch_id: actor.branch_id.clone(),
        warehouse_branch_id,
        property_scope,
        branches,
        accounts,
        charts,
        parties,
        products,
        warehouses,
        journal_lines,
        bank_transactions,
        stripe_connection,
        connect_ready,
        booking_email_configured,
        day_controls,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::postgres::{
        DatabaseConfig, PoolLimits, connect_pool_lazy,
    };

    fn cross_owner() -> PmsWorkspaceCrossOwnerImpl {
        PmsWorkspaceCrossOwnerImpl {
            company_id: "company-1".into(),
            actor_branch_id: None,
            warehouse_branch_id: String::new(),
            property_scope: Some(PmsWorkspaceFactsScope {
                property_id: "property-1".into(),
                branch_id: "branch-1".into(),
                business_date: "2026-09-02".into(),
                bank: "bank-1".into(),
                currency: "THB".into(),
            }),
            branches: Vec::new(),
            accounts: Vec::new(),
            charts: Vec::new(),
            parties: Vec::new(),
            products: Vec::new(),
            warehouses: Vec::new(),
            journal_lines: Vec::new(),
            bank_transactions: Vec::new(),
            stripe_connection: false,
            connect_ready: false,
            booking_email_configured: false,
            day_controls: None,
        }
    }

    fn closed(error: &BusinessError) {
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "PMS_UNAVAILABLE");
    }

    #[test]
    fn journal_sums_decode_as_i64() {
        assert_eq!(JOURNAL_LINES_SQL.matches("::bigint").count(), 2);
    }

    #[test]
    fn day_controls_value_serves_pos_totals() {
        let facts = PmsNightDayControlFacts {
            open_shifts: 3,
            ..PmsNightDayControlFacts::default()
        };
        let value = day_controls_value(&facts, "2026-09-02", (11, 22, 33, 44));
        assert_eq!(value["businessDate"].as_str(), Some("2026-09-02"));
        assert_eq!(value["openShifts"].as_i64(), Some(3));
        assert_eq!(value["directSalesMinor"].as_i64(), Some(11));
        assert_eq!(value["roomChargesMinor"].as_i64(), Some(22));
        assert_eq!(value["cashReceivedMinor"].as_i64(), Some(33));
        assert_eq!(value["verifiedTransferMinor"].as_i64(), Some(44));
    }

    #[test]
    fn split_pos_sql_keeps_ready_predicates() {
        assert!(STRIPE_CONNECTION_SQL.contains("state='ready'"));
        assert!(CONNECT_READY_SQL.contains("charges_enabled=true"));
        assert!(CONNECT_READY_SQL.contains("payouts_enabled=true"));
        assert!(TOTALS_SQL.contains("pos_sales"));
        assert_eq!(TOTALS_SQL.matches("::bigint").count(), 4);
    }

    #[tokio::test]
    async fn unconfigured_pos_facts_serve_no_data() {
        assert!(matches!(
            resolve_workspace_pos_reads(None, false),
            PmsWorkspacePosReads::Unconfigured
        ));
        assert!(matches!(
            resolve_workspace_pos_reads(None, true),
            PmsWorkspacePosReads::LegacyHolding
        ));
        let url = "postgres://user@localhost/owner_pos".to_owned();
        let config = DatabaseConfig::from_url(&url).unwrap();
        let pool = connect_pool_lazy(&config, PoolLimits::default()).unwrap();
        assert!(matches!(
            resolve_workspace_pos_reads(Some(pool), true),
            PmsWorkspacePosReads::Split(_)
        ));
        let mut owner = cross_owner();
        assert!(!owner.stripe_connection("company-1").await.unwrap());
        assert!(!owner.connect_ready("company-1").await.unwrap());
        closed(&owner.stripe_connection("company-2").await.unwrap_err());
        closed(&owner.connect_ready("company-2").await.unwrap_err());
        assert_eq!(
            owner
                .day_controls("company-1", "branch-1", "property-1", "2026-09-02")
                .await
                .unwrap(),
            None
        );
        closed(
            &owner
                .day_controls("company-1", "branch-1", "property-2", "2026-09-02")
                .await
                .unwrap_err(),
        );
        closed(
            &owner
                .day_controls("company-2", "branch-1", "property-1", "2026-09-02")
                .await
                .unwrap_err(),
        );
    }

    #[test]
    fn absent_pos_tables_degrade_totals_to_no_day_controls() {
        let source = include_str!("pms_workspace_facts.rs");
        let impl_source = source.split("\n#[cfg(test)]").next().unwrap();
        assert_eq!(impl_source.matches("guarded_pos_totals(").count(), 3);
        assert_eq!(impl_source.matches("fn pos_totals(").count(), 1);
        assert_eq!(impl_source.matches("pos_totals(c, company").count(), 1);
        let precompute = impl_source
            .split("pub async fn precompute_workspace_cross_owner")
            .nth(1)
            .unwrap();
        assert!(!precompute.contains("pos_totals(&mut *pos"));
        assert!(!precompute.contains("pos_totals(connection"));
        assert!(precompute.contains("None => None,\n                Some(totals) => match &mut pos_connection"));
    }

    #[test]
    fn legacy_pos_connections_degrade_to_false() {
        let source = include_str!("pms_workspace_facts.rs");
        let impl_source = source.split("\n#[cfg(test)]").next().unwrap();
        let helper = impl_source
            .split("async fn guarded_exists(")
            .nth(1)
            .unwrap()
            .split("async fn guarded_day_controls(")
            .next()
            .unwrap();
        assert!(helper.contains("GUARD_SAVEPOINT_SQL"));
        assert!(helper.contains("GUARD_ROLLBACK_SQL"));
        assert!(helper.contains("GUARD_RELEASE_SQL"));
        assert!(helper.contains("found.unwrap_or(false)"));
        let precompute = impl_source
            .split("pub async fn precompute_workspace_cross_owner")
            .nth(1)
            .unwrap();
        assert_eq!(precompute.matches("guarded_exists(connection").count(), 2);
        assert_eq!(
            precompute
                .matches("exists(connection, STRIPE_CONNECTION_SQL")
                .count(),
            1
        );
        assert_eq!(
            precompute
                .matches("exists(connection, CONNECT_READY_SQL")
                .count(),
            1
        );
        assert_eq!(
            precompute.matches("exists(&mut *pos, STRIPE_CONNECTION_SQL").count(),
            1
        );
        assert_eq!(
            precompute.matches("exists(&mut *pos, CONNECT_READY_SQL").count(),
            1
        );
    }

    fn pos_part() -> PosDayCounts {
        PosDayCounts {
            open_shifts: 1,
            unreviewed_variances: 2,
            open_bills: 3,
            pending_payments: 4,
            pending_reversals: 5,
            unresolved_refunds: 6,
            failed_jobs: 7,
        }
    }

    fn holding_part() -> HoldingDayCounts {
        HoldingDayCounts {
            pending_hotel_transfers: 11,
            charge_corrections: 12,
            unposted_booking_receipts: 13,
            failed_booking_refunds: 14,
            unposted_counter_receipts: 15,
            failed_counter_refunds: 16,
            unmatched_verified_hotel_transfers: 17,
        }
    }

    fn cross_part() -> CrossDayCounts {
        CrossDayCounts {
            missing_room_charges: 21,
            missing_direct_invoices: 22,
            unmatched_verified_transfers: 23,
            stock_value_minor: 24,
            stock_ledger_minor: 25,
            unbalanced_journals: 26,
        }
    }

    #[test]
    fn merge_day_controls_merges_owner_parts() {
        let facts = merge_day_controls(Some(pos_part()), Some(holding_part()), Some(cross_part()))
            .unwrap();
        assert_eq!(facts.open_shifts, 1);
        assert_eq!(facts.unreviewed_variances, 2);
        assert_eq!(facts.open_bills, 3);
        assert_eq!(facts.pending_payments, 4);
        assert_eq!(facts.pending_hotel_transfers, 11);
        assert_eq!(facts.pending_charge_corrections, 17);
        assert_eq!(facts.unposted_booking_receipts, 13);
        assert_eq!(facts.failed_booking_refunds, 14);
        assert_eq!(facts.unposted_counter_receipts, 15);
        assert_eq!(facts.failed_counter_refunds, 16);
        assert_eq!(facts.unresolved_refunds, 6);
        assert_eq!(facts.failed_jobs, 7);
        assert_eq!(facts.missing_room_charges, 21);
        assert_eq!(facts.missing_direct_invoices, 22);
        assert_eq!(facts.unmatched_verified_transfers, 23);
        assert_eq!(facts.unmatched_verified_hotel_transfers, 17);
        assert_eq!(facts.unbalanced_journals, 26);
        assert_eq!(facts.stock_value_minor, 24);
        assert_eq!(facts.stock_ledger_minor, 25);
    }

    #[test]
    fn merge_day_controls_partial_overflow_serves_no_facts() {
        let mut pos = pos_part();
        pos.pending_reversals = i64::MAX;
        assert!(
            merge_day_controls(Some(pos), Some(holding_part()), Some(cross_part())).is_none()
        );
    }

    #[test]
    fn split_controls_run_once_on_the_right_connection() {
        let source = include_str!("pms_workspace_facts.rs");
        let impl_source = source.split("\n#[cfg(test)]").next().unwrap();
        assert_eq!(
            impl_source
                .matches("pub(crate) async fn split_night_day_controls(")
                .count(),
            1
        );
        assert_eq!(impl_source.matches("pos_day_counts(pos_c").count(), 1);
        assert_eq!(impl_source.matches("pos_cross_parts(pos_c").count(), 1);
        assert_eq!(impl_source.matches("holding_day_counts(holding_c").count(), 1);
        assert_eq!(
            impl_source.matches("holding_cross_counts(holding_c").count(),
            1
        );
        assert_eq!(impl_source.matches("split_controls_once(pos_c").count(), 2);
    }

    #[test]
    fn mixed_owner_failure_serves_no_facts() {
        assert!(merge_day_controls(None, Some(holding_part()), Some(cross_part())).is_none());
        assert!(merge_day_controls(Some(pos_part()), None, Some(cross_part())).is_none());
        assert!(merge_day_controls(Some(pos_part()), Some(holding_part()), None).is_none());
        assert!(merge_day_controls(None, None, None).is_none());
    }

    #[test]
    fn split_sql_keeps_owners_separate() {
        for sql in [
            OPEN_SHIFTS_SQL,
            UNREVIEWED_VARIANCES_SQL,
            OPEN_BILLS_SQL,
            PENDING_PAYMENTS_SQL,
            PENDING_REVERSALS_SQL,
            UNRESOLVED_REFUNDS_SQL,
            FAILED_JOBS_SQL,
            ROOM_CANDIDATES_SQL,
            DIRECT_CANDIDATES_SQL,
            DIRECT_POSTING_SQL,
            TRANSFER_CANDIDATES_SQL,
            STOCK_MOVES_POS_SQL,
            INVENTORY_ACCOUNTS_SQL,
            SALE_SOURCE_IDS_SQL,
            FULFILLMENT_SOURCE_IDS_SQL,
            REFUND_SOURCE_IDS_SQL,
            SHIFT_SOURCE_IDS_SQL,
        ] {
            assert!(!sql.contains("pms_"), "{sql}");
            assert!(!sql.replace("p.finance_payment_id", "").contains("finance_"), "{sql}");
            assert!(!sql.contains("JOIN finance_"), "{sql}");
            assert!(!sql.contains("FROM finance_"), "{sql}");
            assert!(!sql.contains("commerce_"), "{sql}");
        }
        for sql in [
            PENDING_HOTEL_TRANSFERS_SQL,
            CHARGE_CORRECTION_PENDING_SQL,
            UNPOSTED_BOOKING_RECEIPTS_SQL,
            FAILED_BOOKING_REFUNDS_SQL,
            UNPOSTED_COUNTER_RECEIPTS_SQL,
            FAILED_COUNTER_REFUNDS_SQL,
            UNMATCHED_HOTEL_TRANSFERS_SQL,
            ROOM_ENTRIES_SQL,
            FINANCE_INVOICE_SQL,
            MATCHED_TRANSFER_SQL,
            WAREHOUSE_IDS_SQL,
            STOCK_LEDGER_LINES_SQL,
            JOURNALS_SQL,
            JOURNAL_AGG_SQL,
            PMS_JOURNAL_IDS_SQL,
        ] {
            assert!(!sql.contains("pos_sales"), "{sql}");
            assert!(!sql.contains("pos_registers"), "{sql}");
            assert!(!sql.contains("pos_payments"), "{sql}");
            assert!(!sql.contains("pos_shifts"), "{sql}");
        }
    }
}
