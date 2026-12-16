//! In-crate Postgres implementation of the Finance options port.
//!
//! Each statement is the byte-identical owner SQL retained from the
//! replaced TypeScript chain (`inventory-landed-costs.ts` fanning
//! out to the Finance owner sources), with only `?` numbered into
//! sqlx placeholders and a `jsonb` transport wrapper. The port runs
//! on the caller's connection: no transaction is opened here and no
//! predicate is accepted from a caller.

use crate::adapters::native_landed_options::application::LandedOptionsFinancePort;
use crate::adapters::native_landed_options::domain::unavailable;
use erpx_platform_runtime_server::public::http_support::serde_json::Value;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{AssertSqlSafe, PgConnection};

/// Retained Finance kind for the posted-receipt options read.
pub const POSTED_RECEIPT_KIND: &str = "finance_rd_landed_cost_posted_receipt";
/// Retained Finance kind for the credit-accounts options read.
pub const CREDIT_ACCOUNTS_KIND: &str = "finance_rd_landed_cost_credit_accounts";

/// `finance_rd_landed_cost_posted_receipt` — binds
/// `[fulfillment_id, company_id, branch_id, branch_id]`.
pub const SQL_POSTED_RECEIPT: &str = r#"SELECT f.id,f.number,f.fulfillment_date,f.created_at,o.number order_number,o.branch_id,o.warehouse_id,c.base_currency currency,s.chart_id FROM commerce_fulfillments f JOIN commerce_orders o ON o.id=f.order_id JOIN commerce_settings s ON s.company_id=o.company_id JOIN finance_charts c ON c.id=s.chart_id AND c.company_id=s.company_id JOIN finance_journals j ON j.id=f.journal_id WHERE f.id=? AND o.company_id=? AND o.kind='purchase' AND j.status='posted' AND (?::text IS NULL OR o.branch_id=?)"#;
/// `finance_rd_landed_cost_credit_accounts` — binds
/// `[company_id, chart_id]`.
pub const SQL_CREDIT_ACCOUNTS: &str = r#"SELECT id,code,name,category FROM finance_accounts WHERE company_id=? AND chart_id=? AND status='active' AND category IN ('expense','liability') ORDER BY category,code"#;

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// Number the retained `?` placeholders in bind order.
fn numbered(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 16);
    let mut index = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

fn rows_statement(inner_sql: &str, alias: &str) -> String {
    format!(
        "SELECT COALESCE(jsonb_agg(to_jsonb({alias})),'[]'::jsonb)::text \
         FROM ({inner_sql}) {alias}"
    )
}

/// Numbered posted-receipt statement wrapped for one row.
pub fn posted_receipt_statement() -> String {
    format!(
        "SELECT to_jsonb(__landed_receipt)::text FROM ({}) __landed_receipt",
        numbered(SQL_POSTED_RECEIPT)
    )
}

/// Numbered credit-accounts statement wrapped for `Vec<Value>`.
pub fn credit_accounts_statement() -> String {
    rows_statement(&numbered(SQL_CREDIT_ACCOUNTS), "__landed_accounts")
}

async fn rows(
    connection: &mut PgConnection,
    sql: &str,
    binds: &[Option<String>],
) -> TxResult<Vec<Value>> {
    let mut query = sqlx::query_scalar::<_, String>(AssertSqlSafe(sql));
    for bind in binds {
        query = match bind {
            Some(text) => query.bind(text.clone()),
            None => query.bind(Option::<String>::None),
        };
    }
    let text: String = query
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| PgTransactionError::Business(unavailable()))?;
    serde_json::from_str(&text).map_err(|_| PgTransactionError::Business(unavailable()))
}

/// In-crate Finance options reader bound by composition: the posted
/// receipt `[fulfillment, company, branch, branch]` and the credit
/// accounts `[company, chart]`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PgLandedOptionsFinancePort;

impl PgLandedOptionsFinancePort {
    pub fn new() -> Self {
        Self
    }
}

impl LandedOptionsFinancePort for PgLandedOptionsFinancePort {
    fn posted_receipt<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        fulfillment_id: &'a str,
        company: &'a str,
        branch: Option<&'a str>,
    ) -> PgWorkFuture<'a, Option<Value>, BusinessError> {
        Box::pin(async move {
            let sql = posted_receipt_statement();
            let mut query = sqlx::query_scalar::<_, String>(AssertSqlSafe(sql.as_str()));
            query = query.bind(fulfillment_id);
            query = query.bind(company);
            query = match branch {
                Some(text) => query.bind(text),
                None => query.bind(Option::<&str>::None),
            };
            query = match branch {
                Some(text) => query.bind(text),
                None => query.bind(Option::<&str>::None),
            };
            let text: Option<String> = query
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| PgTransactionError::Business(unavailable()))?;
            text.map(|text| serde_json::from_str(&text))
                .transpose()
                .map_err(|_| PgTransactionError::Business(unavailable()))
        })
    }

    fn credit_accounts<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company: &'a str,
        chart_id: Option<&'a str>,
    ) -> PgWorkFuture<'a, Vec<Value>, BusinessError> {
        Box::pin(async move {
            let sql = credit_accounts_statement();
            let binds = [Some(company.to_owned()), chart_id.map(str::to_owned)];
            rows(connection, &sql, &binds).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn hash(value: &str) -> String {
        let mut hasher = Sha256::new();
        hasher.update(value.as_bytes());
        hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    #[test]
    fn owner_sql_is_the_byte_identical_retained_statement() {
        // Oracle: SHA-256 of the exact SQL text in `native_finance_read_sql`.
        assert_eq!(
            hash(SQL_POSTED_RECEIPT),
            "333d20e0ea3e341e6f2c6108bbca8183765df93f0d570bc59fda2236d166c933"
        );
        assert_eq!(
            hash(SQL_CREDIT_ACCOUNTS),
            "183f5f654c3bdda4766efbf29db29ab88c9832129f7eceea0e8b803ffb79ab49"
        );
        assert_eq!(POSTED_RECEIPT_KIND, "finance_rd_landed_cost_posted_receipt");
        assert_eq!(
            CREDIT_ACCOUNTS_KIND,
            "finance_rd_landed_cost_credit_accounts"
        );
        assert_eq!(SQL_POSTED_RECEIPT.matches('?').count(), 4);
        assert_eq!(SQL_CREDIT_ACCOUNTS.matches('?').count(), 2);
    }

    #[test]
    fn statements_number_placeholders_in_bind_order() {
        let receipt = posted_receipt_statement();
        assert!(receipt.contains("f.id=$1"));
        assert!(receipt.contains("o.company_id=$2"));
        assert!(receipt.contains("o.kind='purchase' AND j.status='posted'"));
        assert!(receipt.contains("($3::text IS NULL OR o.branch_id=$4)"));
        assert!(!receipt.contains('?'));
        assert_eq!(receipt.matches('$').count(), 4);

        let accounts = credit_accounts_statement();
        assert!(accounts.contains("company_id=$1"));
        assert!(accounts.contains("chart_id=$2"));
        assert!(accounts.contains("status='active' AND category IN ('expense','liability')"));
        assert!(!accounts.contains('?'));
        assert_eq!(accounts.matches('$').count(), 2);
    }

    #[test]
    fn pg_port_constructs_and_satisfies_its_trait() {
        fn finance_port<T: LandedOptionsFinancePort>() {}
        finance_port::<PgLandedOptionsFinancePort>();
        let port = PgLandedOptionsFinancePort::new();
        let _port: &dyn LandedOptionsFinancePort = &port;
        assert_eq!(
            PgLandedOptionsFinancePort,
            PgLandedOptionsFinancePort::new()
        );
    }
}
