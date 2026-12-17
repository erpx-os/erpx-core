//! PMS bare-workspace cross-owner facts (`PmsWorkspaceCrossOwner` binding).
//!
//! Precompute-cache shape after the night-audit guard precedent
//! (`pms_night_audit_guard`): every fact is read on the caller's
//! authorizer-bound connection before `PgPmsWorkspaceRead` borrows it,
//! then served from cache. Statements are the owning crates' frozen
//! reads renumbered `?` -> `$n` (Organization lane-24 branch options,
//! Finance lane-4 reference options and `finance_rd_pms_*`, Commerce
//! `commerce_rd_*`, POS connection probes and `pos_daycontrol_totals`);
//! day-control counts reuse the guard's sequential reads. Any failure
//! collapses to `PMS_UNAVAILABLE` — the retained TS companion reads
//! `await` identically, so a failed read aborts the whole GET rather
//! than serving an empty section.
//!
//! Keying: env/bool and company-only facts are cached unconditionally
//! (the owner calls `booking_email_configured` and `connect_ready` on
//! every view, and company-only reads on views with no selected
//! property); property-keyed facts (`journal_lines`,
//! `bank_transactions`, `day_controls`) require the full property
//! scope. A scope mismatch fails closed.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use erpx_pms_server::public::night_audit::PmsNightControlScope;
use erpx_pms_server::public::pms_workspace::PmsWorkspaceCrossOwner;
use erpx_pms_server::public::room_board::{PmsBoardActor, PmsBoardFuture, PmsPropertyRow};
use serde_json::{Map, Value};
use sqlx::postgres::PgRow;
use sqlx::{Column, PgConnection, Row};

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
// POS connection probes (`owner_writes.rs` 533/534, renumbered).
const STRIPE_CONNECTION_SQL: &str = "SELECT 1 FROM pos_connections WHERE company_id=$1 AND state='ready' AND promptpay_enabled=true AND thb_bank_ready=true AND payout_interval='daily'";
const CONNECT_READY_SQL: &str = "SELECT 1 FROM pos_connections WHERE company_id=$1 AND state='ready' AND charges_enabled=true AND payouts_enabled=true AND (card_enabled=true OR promptpay_enabled=true) AND (livemode=false OR $2='true')";
// POS `pos_daycontrol_totals` (`day_control_reads.rs`, renumbered;
// embedded newlines preserved from the frozen literal).
const TOTALS_SQL: &str = concat!(
    "SELECT\n",
    "    COALESCE(SUM(CASE WHEN s.invoice_id IS NOT NULL THEN s.total_minor ELSE 0 END),0)::bigint direct_total,\n",
    "    COALESCE(SUM(CASE WHEN s.invoice_id IS NULL THEN s.total_minor ELSE 0 END),0)::bigint room_total,\n",
    "    COALESCE(SUM((SELECT SUM(p.amount_minor) FROM pos_payments p WHERE p.sale_id=s.id AND p.method='cash' AND p.state='succeeded')),0)::bigint cash_received,\n",
    "    COALESCE(SUM((SELECT SUM(p.amount_minor) FROM pos_payments p WHERE p.sale_id=s.id AND p.method='transfer' AND p.state='succeeded')),0)::bigint transfer_verified\n",
    "    FROM pos_sales s WHERE s.company_id=$1 AND s.branch_id=$2 AND s.business_date=$3 AND s.register_id IN (SELECT id FROM pos_registers WHERE property_id=$4) AND s.state='completed'\n",
    "      AND NOT EXISTS(SELECT 1 FROM pos_room_charge_reversals rr WHERE rr.sale_id=s.id)",
);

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

async fn totals(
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

#[derive(Clone, PartialEq)]
struct PmsWorkspaceFactsScope {
    property_id: String,
    branch_id: String,
    business_date: String,
    bank: String,
    currency: String,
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
    let stripe_connection = exists(connection, STRIPE_CONNECTION_SQL, &[company]).await?;
    let stripe_live =
        std::env::var("PMS_STRIPE_LIVE_ENABLED").unwrap_or_else(|_| "false".to_owned());
    let connect_ready = exists(
        connection,
        CONNECT_READY_SQL,
        &[company, stripe_live.as_str()],
    )
    .await?;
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
            let facts = night_day_controls(connection, &control_scope, &timezone).await?;
            let (direct, room, cash, transfer) = totals(
                connection,
                company,
                &row.branch_id,
                &row.business_date,
                &row.id,
            )
            .await?;
            let day_controls = serde_json::json!({
                "businessDate": row.business_date,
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
            });
            (
                Some(scope),
                journal_lines,
                bank_transactions,
                Some(day_controls),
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
    use super::{JOURNAL_LINES_SQL, TOTALS_SQL};

    #[test]
    fn workspace_sums_decode_as_i64() {
        assert_eq!(JOURNAL_LINES_SQL.matches("::bigint").count(), 2);
        assert_eq!(TOTALS_SQL.matches("::bigint").count(), 4);
    }
}
