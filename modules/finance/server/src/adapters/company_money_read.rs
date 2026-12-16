//! Native Company Money read ports backing the retired Finance TypeScript
//! rate-list and currency-scale bridges. Every SQL statement lives here; the
//! TypeScript clients carry no SQL and offer no fallback.
use std::collections::BTreeMap;

use crate::domain::company_money::{
    CurrencyDefinition, CurrencyRules, CurrencyView, ManualRate, rate_decimal_units,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::BusinessError;
use serde::Deserialize;
use serde_json::Value;
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// Normalize a stored USD quote the same way the retired `companyRates` bridge
/// did, validating its precision with the shared Finance domain rule first.
fn normalize_quote(value: &str) -> Result<String, Error> {
    rate_decimal_units(value, 18).map_err(|_| {
        BusinessError::invalid(
            "FX_RATE_PRECISION",
            "Confirm a manual USD rate with supported precision.",
        )
    })?;
    if value.contains('.') {
        let trimmed = value.trim_end_matches('0').trim_end_matches('.');
        Ok(if trimmed.is_empty() {
            "0".to_owned()
        } else {
            trimmed.to_owned()
        })
    } else {
        Ok(value.to_owned())
    }
}

/// Company currency scale row, or `None` when no scale was configured. The
/// ISO/company scale decision remains in the TS consumer, unchanged.
pub async fn company_currency_scale(
    c: &mut PgConnection,
    company: &str,
    currency: &str,
) -> Result<Option<i64>, Error> {
    sqlx::query_scalar::<_, i64>(
        "SELECT scale::bigint FROM company_currency_scales WHERE company_id=$1 AND currency=$2",
    )
    .bind(company)
    .bind(currency)
    .fetch_optional(&mut *c)
    .await
    .map_err(Into::into)
}

/// All confirmed manual FX rates for a Company, in the retained `companyRates`
/// order. The SQL is owned here; the domain `ManualRate` is the wire model.
pub async fn company_fx_rates(
    c: &mut PgConnection,
    company: &str,
) -> Result<Vec<ManualRate>, Error> {
    let rows = sqlx::query(
        "SELECT id,currency,effective_date::text effective_date,currency_per_usd::text quote,confirmed_at::bigint confirmed_at \
         FROM company_fx_rates WHERE company_id=$1 \
         ORDER BY effective_date DESC,confirmed_at DESC,id DESC",
    )
    .bind(company)
    .fetch_all(&mut *c)
    .await?;
    rows.into_iter()
        .map(|row| {
            let quote = row.try_get::<String, _>("quote")?;
            Ok(ManualRate {
                id: row.try_get("id")?,
                currency: row.try_get("currency")?,
                effective_date: row
                    .try_get::<String, _>("effective_date")?
                    .chars()
                    .take(10)
                    .collect(),
                currency_per_usd: normalize_quote(&quote)?,
                confirmed_at: row.try_get("confirmed_at")?,
            })
        })
        .collect()
}

/// Company default-currency settings row (the `finance_rd_money_settings`
/// statement with typed binds).
pub async fn company_money_settings(
    c: &mut PgConnection,
    company: &str,
) -> Result<Option<String>, Error> {
    sqlx::query_scalar::<_, String>(
        "SELECT default_currency FROM company_money_settings WHERE company_id=$1",
    )
    .bind(company)
    .fetch_optional(&mut *c)
    .await
    .map_err(Into::into)
}

/// One user's display-currency preference in a Company (the
/// `finance_rd_money_preference` statement with typed binds).
pub async fn company_display_preference(
    c: &mut PgConnection,
    company: &str,
    user: &str,
) -> Result<Option<String>, Error> {
    sqlx::query_scalar::<_, String>(
        "SELECT display_currency FROM user_currency_preferences WHERE company_id=$1 AND user_id=$2",
    )
    .bind(company)
    .bind(user)
    .fetch_optional(&mut *c)
    .await
    .map_err(Into::into)
}

/// All Company-configured currency scales (the `finance_rd_money_scales`
/// statement with typed binds), keyed by currency.
pub async fn company_currency_scales(
    c: &mut PgConnection,
    company: &str,
) -> Result<BTreeMap<String, i64>, Error> {
    let rows = sqlx::query(
        "SELECT currency,scale::bigint scale FROM company_currency_scales WHERE company_id=$1",
    )
    .bind(company)
    .fetch_all(&mut *c)
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok((
                row.try_get::<String, _>("currency")?,
                row.try_get::<i64, _>("scale")?,
            ))
        })
        .collect()
}

/// One workflow command receipt for idempotent replay. Only the identity
/// and stored result cross to the caller; permission facts stay in the unit.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MoneyCommandReceipt {
    pub operation: String,
    pub request_hash: String,
    pub record_id: String,
    pub result: Value,
}

pub async fn money_command_receipt(
    c: &mut PgConnection,
    key: &str,
) -> Result<Option<MoneyCommandReceipt>, Error> {
    let row = sqlx::query(
        "SELECT operation,request_hash,record_id,result_json::text result_text \
         FROM command_receipts WHERE command_id=$1",
    )
    .bind(key)
    .fetch_optional(&mut *c)
    .await?;
    row.map(|row| {
        let result_text: String = row.try_get("result_text")?;
        Ok(MoneyCommandReceipt {
            operation: row.try_get("operation")?,
            request_hash: row.try_get("request_hash")?,
            record_id: row.try_get("record_id")?,
            result: serde_json::from_str(&result_text).map_err(|_| {
                PgTransactionError::<BusinessError>::from(PersistenceError::new(
                    "FINANCE_MONEY_RECEIPT_INVALID",
                ))
            })?,
        })
    })
    .transpose()
}

async fn serializable(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("FINANCE_OWNER_TRANSACTION_REQUIRED").into());
    }
    let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?;
    if isolation != "serializable" {
        return Err(PersistenceError::new("FINANCE_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

/// Fence the four Company Money tables for one holdings-money unit.
pub async fn lock_company_money_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE company_money_settings,user_currency_preferences,company_currency_scales,company_fx_rates IN SHARE MODE",
    )
    .execute(&mut *c)
    .await?;
    Ok(())
}

/// Escalate the three writable Money tables inside a money write unit. The
/// caller-visible order is composition-owned; statements are fixed here.
pub async fn lock_company_money_write_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE user_currency_preferences,company_fx_rates,company_currency_scales IN SHARE ROW EXCLUSIVE MODE",
    )
    .execute(&mut *c)
    .await?;
    Ok(())
}

/// Embedded ISO 4217 catalogue views for the money context, validated with
/// the same `CurrencyRules` admission as transaction scales.
pub fn money_currency_views() -> Result<Vec<CurrencyView>, BusinessError> {
    #[derive(Deserialize)]
    struct Catalogue {
        currencies: Vec<CurrencyView>,
    }
    let catalogue: Catalogue = serde_json::from_str(include_str!(
        "../../../../../platform/catalogue/src/iso-4217-current.json"
    ))
    .map_err(|_| {
        BusinessError::invalid(
            "FINANCE_MONEY_CATALOGUE_INVALID",
            "The currency catalogue is unavailable.",
        )
    })?;
    CurrencyRules::new(
        catalogue
            .currencies
            .iter()
            .map(|view| CurrencyDefinition {
                code: view.code.clone(),
                scale: view.scale,
            })
            .collect(),
    )
    .map_err(|_| {
        BusinessError::invalid(
            "FINANCE_MONEY_CATALOGUE_INVALID",
            "The currency catalogue is unavailable.",
        )
    })?;
    Ok(catalogue.currencies)
}

#[cfg(test)]
mod tests {
    use super::normalize_quote;

    #[test]
    fn quote_trims_trailing_zeros_like_the_retired_bridge() {
        assert_eq!(normalize_quote("32.500").unwrap(), "32.5");
        assert_eq!(normalize_quote("0.000").unwrap(), "0");
        assert_eq!(normalize_quote("1").unwrap(), "1");
        assert_eq!(normalize_quote("1.0").unwrap(), "1");
    }

    #[test]
    fn malformed_quote_is_refused() {
        assert!(normalize_quote("not-a-rate").is_err());
    }

    #[test]
    fn embedded_catalogue_views_validate_and_carry_names() {
        let views = super::money_currency_views().unwrap();
        assert!(
            views
                .iter()
                .any(|view| view.code == "USD" && view.scale == Some(2))
        );
        assert!(
            views
                .iter()
                .any(|view| view.code == "XAU" && view.scale.is_none())
        );
        assert!(views.iter().all(|view| !view.name.is_empty()));
    }
}
