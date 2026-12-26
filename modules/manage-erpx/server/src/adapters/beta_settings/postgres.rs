//! sqlx execution for the native beta settings owner facts.
//!
//! Both statements are the byte-identical registered literals from
//! `native_owner_read_sql`: the policy point read binds `[company_id]` and
//! the AI-usage UNION aggregate binds `[company_id, month, company_id,
//! month]`. Projection into the pinned owner types happens here; no
//! predicate or bind order is rewritten.

use crate::adapters::beta_settings::application::{BetaSettingsFuture, BetaSettingsQuery};
use crate::adapters::beta_settings::domain::{
    BetaSettingsFacts, BetaSettingsPolicy, BetaSettingsUsage, unavailable,
};
use crate::adapters::native_owner_read_sql::{
    ME_RD_BETA_AI_USAGE, ME_RD_BETA_POLICY_POINT_ALL, read_statement,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::Row;

fn dollar_form(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut rest = sql;
    let mut index = 1_usize;
    while let Some(at) = rest.find('?') {
        out.push_str(&rest[..at]);
        out.push('$');
        out.push_str(&index.to_string());
        rest = &rest[at + 1..];
        index += 1;
    }
    out.push_str(rest);
    out
}

/// Postgres-backed settings reader. `beta_policy` is manage_erpx-owned; the
/// Company scope is the only authorization boundary this read asserts. The
/// usage aggregate keeps its closed cross-owner UNION branches.
pub struct PgBetaSettingsQuery {
    pool: DatabasePool,
}

impl PgBetaSettingsQuery {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl BetaSettingsQuery for PgBetaSettingsQuery {
    fn settings<'a>(&'a self, company: &'a str, month: &'a str) -> BetaSettingsFuture<'a> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let company = company.to_owned();
        let month = month.to_owned();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company = company.clone();
                let month = month.clone();
                Box::pin(async move {
                    let policy_statement = read_statement(ME_RD_BETA_POLICY_POINT_ALL)
                        .ok_or_else(unavailable)?;
                    let policy_row = sqlx::query_with(
                        sqlx::AssertSqlSafe(dollar_form(policy_statement.sql)),
                        sqlx::postgres::PgArguments::default(),
                    )
                    .bind(company.as_str())
                    .fetch_optional(&mut *connection)
                    .await
                    .map_err(|_| unavailable())?;
                    let policy = policy_row
                        .map(|row| {
                            Ok::<BetaSettingsPolicy, BusinessError>(BetaSettingsPolicy {
                                company_id: row
                                    .try_get::<String, _>("company_id")
                                    .map_err(|_| unavailable())?,
                                member_limit: row
                                    .try_get::<i64, _>("member_limit")
                                    .map_err(|_| unavailable())?,
                                branch_limit: row
                                    .try_get::<i64, _>("branch_limit")
                                    .map_err(|_| unavailable())?,
                                ai_monthly_limit: row
                                    .try_get::<i64, _>("ai_monthly_limit")
                                    .map_err(|_| unavailable())?,
                                storage_bytes: row
                                    .try_get::<i64, _>("storage_bytes")
                                    .map_err(|_| unavailable())?,
                                created_at: row
                                    .try_get::<i64, _>("created_at")
                                    .map_err(|_| unavailable())?,
                            })
                        })
                        .transpose()?;
                    let usage_statement =
                        read_statement(ME_RD_BETA_AI_USAGE).ok_or_else(unavailable)?;
                    let usage_row = sqlx::query_with(
                        sqlx::AssertSqlSafe(dollar_form(usage_statement.sql)),
                        sqlx::postgres::PgArguments::default(),
                    )
                    .bind(company.as_str())
                    .bind(month.as_str())
                    .bind(company.as_str())
                    .bind(month.as_str())
                    .fetch_optional(&mut *connection)
                    .await
                    .map_err(|_| unavailable())?;
                    let usage = usage_row
                        .map(|row| {
                            Ok::<BetaSettingsUsage, BusinessError>(BetaSettingsUsage {
                                requests: row
                                    .try_get::<i64, _>("requests")
                                    .map_err(|_| unavailable())?,
                                input_tokens: row
                                    .try_get::<Option<i64>, _>("inputTokens")
                                    .map_err(|_| unavailable())?,
                                output_tokens: row
                                    .try_get::<Option<i64>, _>("outputTokens")
                                    .map_err(|_| unavailable())?,
                            })
                        })
                        .transpose()?;
                    Ok(BetaSettingsFacts { policy, usage })
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::dollar_form;
    use crate::adapters::native_owner_read_sql::{
        ME_RD_BETA_AI_USAGE, ME_RD_BETA_POLICY_POINT_ALL, read_statement,
    };

    #[test]
    fn registry_binds_translate_to_positional_dollar_form() {
        let policy = read_statement(ME_RD_BETA_POLICY_POINT_ALL).expect("policy statement");
        let translated = dollar_form(policy.sql);
        assert_eq!(translated, "SELECT * FROM beta_policy WHERE company_id=$1");
        assert_eq!(translated.matches('$').count(), policy.bind_count);
        assert!(!translated.contains('?'));
        let usage = read_statement(ME_RD_BETA_AI_USAGE).expect("usage statement");
        let translated = dollar_form(usage.sql);
        assert_eq!(translated.matches('$').count(), usage.bind_count);
        assert!(!translated.contains('?'));
        assert!(translated.contains("company_id=$1 AND month=$2"));
        assert!(translated.ends_with("WHERE company_id=$3 AND month=$4)"));
    }
}
