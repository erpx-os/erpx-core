//! Finance-owned validation of POS accounting setup on the caller transaction.
use erpx_platform_shared_server::public::CompanyId;
use sqlx::PgConnection;
use std::collections::BTreeSet;

pub async fn validate_pos_setup_accounts(
    connection: &mut PgConnection,
    company: &CompanyId,
    chart: &str,
    currency: &str,
    account_ids: &[String],
) -> Result<bool, sqlx::Error> {
    let chart_currency: Option<String> = sqlx::query_scalar(
        "SELECT base_currency FROM finance_charts WHERE id=$1 AND company_id=$2 AND status='active' FOR SHARE",
    )
    .bind(chart)
    .bind(company.as_str())
    .fetch_optional(&mut *connection)
    .await?;
    if chart_currency.as_deref() != Some(currency) || account_ids.is_empty() {
        return Ok(false);
    }
    let accounts: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM finance_accounts WHERE company_id=$1 AND chart_id=$2 AND status='active' AND id=ANY($3) AND (currency IS NULL OR currency=$4) ORDER BY id FOR SHARE",
    )
    .bind(company.as_str())
    .bind(chart)
    .bind(account_ids)
    .bind(currency)
    .fetch_all(connection)
    .await?;
    Ok(accounts.into_iter().collect::<BTreeSet<_>>() == account_ids.iter().cloned().collect())
}

/// Exact active revenue account for an independently reviewed POS gratuity
/// policy. The caller owns the Finance/Company locks and transaction.
pub async fn validate_pos_service_charge_account(
    connection: &mut PgConnection,
    company: &CompanyId,
    chart: &str,
    currency: &str,
    account: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM finance_accounts a JOIN finance_charts c ON c.id=a.chart_id AND c.company_id=a.company_id WHERE a.id=$1 AND a.company_id=$2 AND a.chart_id=$3 AND a.status='active' AND a.category='revenue' AND (a.currency IS NULL OR a.currency=$4) AND c.status='active' AND c.base_currency=$4)")
        .bind(account).bind(company.as_str()).bind(chart).bind(currency).fetch_one(connection).await
}
