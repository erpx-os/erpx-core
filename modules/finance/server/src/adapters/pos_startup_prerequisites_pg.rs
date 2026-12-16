//! Owner-local PostgreSQL reader for the Finance POS-startup
//! prerequisites references.
//!
//! Executes the exact retained native-read literals behind TS
//! `references()` in `adapters/pos-startup-prerequisites.ts`
//! (`?` -> `$n`): charts/accounts via `commercePostingFinanceReferences`
//! (`finance_rd_commerce_posting_charts` /
//! `finance_rd_commerce_posting_accounts`), periods
//! (`finance_rd_posting_prereq_periods`), FX rates
//! (`finance_rd_posting_prereq_fx_rates`) and the money image
//! (`finance_rd_posting_prereq_money_image`), on the caller's Holding
//! connection/transaction. Composition owns leases, authority, the
//! purchased-access reads, the cross-owner posting state and the
//! `contextKey` call; this reader only reads Finance-owned rows and
//! renders the TS `image(rows)` preimage part. The retained
//! command-path receipt probe literal is carried beside the reader
//! ([`RECEIPT_SQL`]) for the composition command slice.
use crate::application::pos_startup_prerequisites::{
    PosStartupFuture, PosStartupReferencesFacts, PosStartupReferencesPort,
};
use crate::domain::pos_startup_prerequisites::{
    AccountRef, ChartRef, PeriodRef, RateRef, data_unavailable,
};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{PgConnection, Row};

pub const CHARTS_SQL: &str = "SELECT c.id,c.name,c.base_currency,c.status,c.version,to_jsonb(c)::text source FROM finance_charts c WHERE c.company_id=$1 ORDER BY c.id";
pub const ACCOUNTS_SQL: &str = "SELECT a.id,a.chart_id,a.code,a.name,a.category,a.currency,a.control_kind,a.status,a.version,to_jsonb(a)::text source FROM finance_accounts a WHERE a.company_id=$1 ORDER BY a.id";
pub const PERIODS_SQL: &str = "SELECT p.id,p.name,p.start_date,p.end_date,p.state,p.close_version version,to_jsonb(p)::text source FROM finance_periods p WHERE p.company_id=$1 ORDER BY p.id";
pub const RATES_SQL: &str = "SELECT r.id,r.currency,r.effective_date::text effective_date,r.currency_per_usd::text currency_per_usd,r.confirmed_at,to_jsonb(r)::text source FROM company_fx_rates r WHERE r.company_id=$1 ORDER BY r.id";
pub const MONEY_SQL: &str = "SELECT 'settings' kind,to_jsonb(s)::text source FROM company_money_settings s WHERE s.company_id=$1 UNION ALL SELECT 'scale:'||s.currency kind,to_jsonb(s)::text source FROM company_currency_scales s WHERE s.company_id=$1 ORDER BY kind";
pub const RECEIPT_SQL: &str = "SELECT record_id FROM command_receipts WHERE command_id=$1 AND operation=$2 AND actor_id=$3 AND authority_json::jsonb->>'companyId'=$4";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChartRow {
    pub id: String,
    pub name: String,
    pub base_currency: String,
    pub status: String,
    pub version: i64,
    pub source: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AccountRow {
    pub id: String,
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub currency: Option<String>,
    pub control_kind: String,
    pub status: String,
    pub version: i64,
    pub source: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PeriodRow {
    pub id: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
    pub state: String,
    pub version: i64,
    pub source: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RateRow {
    pub id: String,
    pub currency: String,
    pub effective_date: String,
    pub currency_per_usd: String,
    pub confirmed_at: i64,
    pub source: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MoneyRow {
    pub kind: String,
    pub source: String,
}

/// Finance reference rows for one Company, in TS native-read key order.
/// The `source` field is the PG `to_jsonb(row)::text` rendering, carried
/// verbatim exactly as the TS rows carry it.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PosStartupFinanceRefs {
    pub charts: Vec<ChartRow>,
    pub accounts: Vec<AccountRow>,
    pub periods: Vec<PeriodRow>,
    pub rates: Vec<RateRow>,
    pub money: Vec<MoneyRow>,
}

fn json_str(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn json_opt_str(value: &Option<String>) -> String {
    match value {
        Some(value) => json_str(value),
        None => "null".to_owned(),
    }
}

fn field(name: &str, rendered: String) -> String {
    format!("\"{name}\":{rendered}")
}

fn chart_row_json(row: &ChartRow) -> String {
    format!(
        "{{{},{},{},{},{},{}}}",
        field("id", json_str(&row.id)),
        field("name", json_str(&row.name)),
        field("base_currency", json_str(&row.base_currency)),
        field("status", json_str(&row.status)),
        field("version", row.version.to_string()),
        field("source", json_str(&row.source)),
    )
}

fn account_row_json(row: &AccountRow) -> String {
    format!(
        "{{{},{},{},{},{},{},{},{},{},{}}}",
        field("id", json_str(&row.id)),
        field("chart_id", json_str(&row.chart_id)),
        field("code", json_str(&row.code)),
        field("name", json_str(&row.name)),
        field("category", json_str(&row.category)),
        field("currency", json_opt_str(&row.currency)),
        field("control_kind", json_str(&row.control_kind)),
        field("status", json_str(&row.status)),
        field("version", row.version.to_string()),
        field("source", json_str(&row.source)),
    )
}

fn period_row_json(row: &PeriodRow) -> String {
    format!(
        "{{{},{},{},{},{},{},{}}}",
        field("id", json_str(&row.id)),
        field("name", json_str(&row.name)),
        field("start_date", json_str(&row.start_date)),
        field("end_date", json_str(&row.end_date)),
        field("state", json_str(&row.state)),
        field("version", row.version.to_string()),
        field("source", json_str(&row.source)),
    )
}

fn rate_row_json(row: &RateRow) -> String {
    format!(
        "{{{},{},{},{},{},{}}}",
        field("id", json_str(&row.id)),
        field("currency", json_str(&row.currency)),
        field("effective_date", json_str(&row.effective_date)),
        field("currency_per_usd", json_str(&row.currency_per_usd)),
        field("confirmed_at", row.confirmed_at.to_string()),
        field("source", json_str(&row.source)),
    )
}

fn money_row_json(row: &MoneyRow) -> String {
    format!(
        "{{{},{}}}",
        field("kind", json_str(&row.kind)),
        field("source", json_str(&row.source)),
    )
}

fn array_json(rows: &[String]) -> String {
    format!("[{}]", rows.join(","))
}

impl PosStartupFinanceRefs {
    /// TS `image(rows)`: `JSON.stringify([chart, account, period, rate,
    /// money])` over the native-read rows (incl. `source`/`version`).
    pub fn image(&self) -> String {
        array_json(&[
            array_json(&self.charts.iter().map(chart_row_json).collect::<Vec<_>>()),
            array_json(
                &self
                    .accounts
                    .iter()
                    .map(account_row_json)
                    .collect::<Vec<_>>(),
            ),
            array_json(&self.periods.iter().map(period_row_json).collect::<Vec<_>>()),
            array_json(&self.rates.iter().map(rate_row_json).collect::<Vec<_>>()),
            array_json(&self.money.iter().map(money_row_json).collect::<Vec<_>>()),
        ])
    }

    pub fn chart_refs(&self) -> Vec<ChartRef> {
        self.charts
            .iter()
            .map(|row| ChartRef {
                id: row.id.clone(),
                name: row.name.clone(),
                base_currency: row.base_currency.clone(),
                status: row.status.clone(),
            })
            .collect()
    }

    /// Account currency stays optional: the domain builder keeps only
    /// string-currency rows, exactly like TS.
    pub fn account_refs(&self) -> Vec<AccountRef> {
        self.accounts
            .iter()
            .map(|row| AccountRef {
                id: row.id.clone(),
                chart_id: row.chart_id.clone(),
                code: row.code.clone(),
                name: row.name.clone(),
                category: row.category.clone(),
                currency: row.currency.clone(),
                control_kind: row.control_kind.clone(),
                status: row.status.clone(),
            })
            .collect()
    }

    pub fn period_refs(&self) -> Vec<PeriodRef> {
        self.periods
            .iter()
            .map(|row| PeriodRef {
                id: row.id.clone(),
                name: row.name.clone(),
                start_date: row.start_date.clone(),
                end_date: row.end_date.clone(),
                state: row.state.clone(),
                version: row.version,
            })
            .collect()
    }

    pub fn rate_refs(&self) -> Vec<RateRef> {
        self.rates
            .iter()
            .map(|row| RateRef {
                id: row.id.clone(),
                currency: row.currency.clone(),
                effective_date: row.effective_date.clone(),
                currency_per_usd: row.currency_per_usd.clone(),
                confirmed_at: row.confirmed_at,
            })
            .collect()
    }
}

fn text(row: &sqlx::postgres::PgRow, key: &str) -> Result<String, BusinessError> {
    row.try_get::<String, _>(key)
        .map_err(|_| data_unavailable())
}

fn opt_text(row: &sqlx::postgres::PgRow, key: &str) -> Result<Option<String>, BusinessError> {
    row.try_get::<Option<String>, _>(key)
        .map_err(|_| data_unavailable())
}

fn integer(row: &sqlx::postgres::PgRow, key: &str) -> Result<i64, BusinessError> {
    row.try_get::<i64, _>(key).map_err(|_| data_unavailable())
}

/// Stateless Finance POS-startup prerequisites reader. Composition
/// drives it on its Holding transaction connection after leases.
#[derive(Clone, Copy, Debug, Default)]
pub struct PgPosStartupPrerequisitesReader;

impl PgPosStartupPrerequisitesReader {
    pub fn new() -> Self {
        Self
    }

    /// Read charts, accounts, periods, rates and the money image for
    /// one Company, in TS `references()` order.
    pub async fn load(
        &self,
        connection: &mut PgConnection,
        company_id: &str,
    ) -> Result<PosStartupFinanceRefs, BusinessError> {
        let mut refs = PosStartupFinanceRefs::default();
        for row in sqlx::query(CHARTS_SQL)
            .bind(company_id)
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| data_unavailable())?
        {
            refs.charts.push(ChartRow {
                id: text(&row, "id")?,
                name: text(&row, "name")?,
                base_currency: text(&row, "base_currency")?,
                status: text(&row, "status")?,
                version: integer(&row, "version")?,
                source: text(&row, "source")?,
            });
        }
        for row in sqlx::query(ACCOUNTS_SQL)
            .bind(company_id)
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| data_unavailable())?
        {
            refs.accounts.push(AccountRow {
                id: text(&row, "id")?,
                chart_id: text(&row, "chart_id")?,
                code: text(&row, "code")?,
                name: text(&row, "name")?,
                category: text(&row, "category")?,
                currency: opt_text(&row, "currency")?,
                control_kind: text(&row, "control_kind")?,
                status: text(&row, "status")?,
                version: integer(&row, "version")?,
                source: text(&row, "source")?,
            });
        }
        for row in sqlx::query(PERIODS_SQL)
            .bind(company_id)
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| data_unavailable())?
        {
            refs.periods.push(PeriodRow {
                id: text(&row, "id")?,
                name: text(&row, "name")?,
                start_date: text(&row, "start_date")?,
                end_date: text(&row, "end_date")?,
                state: text(&row, "state")?,
                version: integer(&row, "version")?,
                source: text(&row, "source")?,
            });
        }
        for row in sqlx::query(RATES_SQL)
            .bind(company_id)
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| data_unavailable())?
        {
            refs.rates.push(RateRow {
                id: text(&row, "id")?,
                currency: text(&row, "currency")?,
                effective_date: text(&row, "effective_date")?,
                currency_per_usd: text(&row, "currency_per_usd")?,
                confirmed_at: integer(&row, "confirmed_at")?,
                source: text(&row, "source")?,
            });
        }
        for row in sqlx::query(MONEY_SQL)
            .bind(company_id)
            .bind(company_id)
            .fetch_all(&mut *connection)
            .await
            .map_err(|_| data_unavailable())?
        {
            refs.money.push(MoneyRow {
                kind: text(&row, "kind")?,
                source: text(&row, "source")?,
            });
        }
        Ok(refs)
    }
}

/// Production references-port binding for the application
/// orchestration: delegates to [`PgPosStartupPrerequisitesReader`]
/// on the caller's Holding transaction connection.
pub struct PgPosStartupReferences<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgPosStartupReferences<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }
}

impl PosStartupReferencesPort for PgPosStartupReferences<'_> {
    fn load_references<'a>(
        &'a mut self,
        company_id: &'a str,
    ) -> PosStartupFuture<'a, PosStartupReferencesFacts> {
        Box::pin(async move {
            let refs = PgPosStartupPrerequisitesReader::new()
                .load(&mut *self.connection, company_id)
                .await?;
            Ok(PosStartupReferencesFacts {
                image: refs.image(),
                charts: refs.chart_refs(),
                accounts: refs.account_refs(),
                periods: refs.period_refs(),
                rates: refs.rate_refs(),
            })
        })
    }
}

/// Retained command-path receipt probe (TS
/// `finance_rd_posting_receipt_record`), on the caller's connection.
pub async fn receipt_record_id(
    connection: &mut PgConnection,
    key: &str,
    operation: &str,
    actor_id: &str,
    company_id: &str,
) -> Result<Option<String>, BusinessError> {
    let row = sqlx::query_scalar::<_, Option<String>>(RECEIPT_SQL)
        .bind(key)
        .bind(operation)
        .bind(actor_id)
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| data_unavailable())?;
    Ok(row.flatten())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sql_matches_owner_registered_literals() {
        assert_eq!(
            CHARTS_SQL,
            "SELECT c.id,c.name,c.base_currency,c.status,c.version,to_jsonb(c)::text source FROM finance_charts c WHERE c.company_id=$1 ORDER BY c.id"
        );
        assert_eq!(
            ACCOUNTS_SQL,
            "SELECT a.id,a.chart_id,a.code,a.name,a.category,a.currency,a.control_kind,a.status,a.version,to_jsonb(a)::text source FROM finance_accounts a WHERE a.company_id=$1 ORDER BY a.id"
        );
        assert_eq!(
            PERIODS_SQL,
            "SELECT p.id,p.name,p.start_date,p.end_date,p.state,p.close_version version,to_jsonb(p)::text source FROM finance_periods p WHERE p.company_id=$1 ORDER BY p.id"
        );
        assert_eq!(
            RATES_SQL,
            "SELECT r.id,r.currency,r.effective_date::text effective_date,r.currency_per_usd::text currency_per_usd,r.confirmed_at,to_jsonb(r)::text source FROM company_fx_rates r WHERE r.company_id=$1 ORDER BY r.id"
        );
        assert_eq!(
            MONEY_SQL,
            "SELECT 'settings' kind,to_jsonb(s)::text source FROM company_money_settings s WHERE s.company_id=$1 UNION ALL SELECT 'scale:'||s.currency kind,to_jsonb(s)::text source FROM company_currency_scales s WHERE s.company_id=$1 ORDER BY kind"
        );
        assert_eq!(
            RECEIPT_SQL,
            "SELECT record_id FROM command_receipts WHERE command_id=$1 AND operation=$2 AND actor_id=$3 AND authority_json::jsonb->>'companyId'=$4"
        );
        // Literal `?` binds were translated to `$n` (money binds twice).
        assert_eq!(MONEY_SQL.matches("$1").count(), 2);
        assert!(MONEY_SQL.contains("company_currency_scales"));
    }

    fn refs() -> PosStartupFinanceRefs {
        PosStartupFinanceRefs {
            charts: vec![ChartRow {
                id: "chart-1".to_owned(),
                name: "Main".to_owned(),
                base_currency: "THB".to_owned(),
                status: "active".to_owned(),
                version: 1,
                source: "{}".to_owned(),
            }],
            accounts: vec![AccountRow {
                id: "acc-1".to_owned(),
                chart_id: "chart-1".to_owned(),
                code: "1000".to_owned(),
                name: "Cash".to_owned(),
                category: "asset".to_owned(),
                currency: None,
                control_kind: "bank".to_owned(),
                status: "active".to_owned(),
                version: 1,
                source: "{}".to_owned(),
            }],
            periods: vec![PeriodRow {
                id: "per-1".to_owned(),
                name: "2026-01".to_owned(),
                start_date: "2026-01-01".to_owned(),
                end_date: "2026-01-31".to_owned(),
                state: "open".to_owned(),
                version: 2,
                source: "{}".to_owned(),
            }],
            rates: vec![RateRow {
                id: "rate-1".to_owned(),
                currency: "EUR".to_owned(),
                effective_date: "2026-01-02".to_owned(),
                currency_per_usd: "1.08".to_owned(),
                confirmed_at: 7,
                source: "{}".to_owned(),
            }],
            money: vec![MoneyRow {
                kind: "settings".to_owned(),
                source: "{}".to_owned(),
            }],
        }
    }

    #[test]
    fn image_matches_ts_rows_rendering() {
        assert_eq!(
            refs().image(),
            r#"[[{"id":"chart-1","name":"Main","base_currency":"THB","status":"active","version":1,"source":"{}"}],[{"id":"acc-1","chart_id":"chart-1","code":"1000","name":"Cash","category":"asset","currency":null,"control_kind":"bank","status":"active","version":1,"source":"{}"}],[{"id":"per-1","name":"2026-01","start_date":"2026-01-01","end_date":"2026-01-31","state":"open","version":2,"source":"{}"}],[{"id":"rate-1","currency":"EUR","effective_date":"2026-01-02","currency_per_usd":"1.08","confirmed_at":7,"source":"{}"}],[{"kind":"settings","source":"{}"}]]"#
        );
    }

    #[test]
    fn empty_refs_image_is_ts_empty() {
        assert_eq!(PosStartupFinanceRefs::default().image(), "[[],[],[],[],[]]");
    }

    #[test]
    fn refs_preserve_optional_currency() {
        let refs = refs();
        assert_eq!(refs.account_refs()[0].currency, None);
        assert_eq!(refs.chart_refs()[0].base_currency, "THB");
        assert_eq!(refs.period_refs()[0].version, 2);
        assert_eq!(refs.rate_refs()[0].confirmed_at, 7);
    }
}
