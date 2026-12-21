use crate::application::commands::{PosFinancePort, PosFuture};
use crate::domain::commands::{
    PosBankTransaction, PosInvoiceAllocationRequest, PosInvoiceRequest, PosJournalRequest,
    PosReceiptRequest, PosRefundPaymentRequest, PosSaleMoneyRequest, SettingsSaveInput,
    period_closed, source_invalid,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use sqlx::{Connection, PgConnection, Row};

pub const OPEN_PERIOD_SQL: &str = "SELECT id FROM finance_periods WHERE company_id=$1 AND state='open' AND start_date<=$2 AND end_date>=$2 ORDER BY id LIMIT 1";
pub const BANK_TRANSACTION_SQL: &str = "SELECT t.id,t.version,t.match_status,s.bank_account,t.currency,t.amount_minor,t.external_id,t.transaction_date FROM finance_bank_transactions t JOIN finance_bank_statements s ON s.id=t.statement_id WHERE t.id=$1 AND t.company_id=$2 FOR UPDATE OF t";
pub const MANUAL_JOURNAL_NET_SQL: &str = "SELECT j.id,SUM(l.debit_minor-l.credit_minor)::bigint net FROM finance_journals j JOIN finance_journal_lines l ON l.journal_id=j.id WHERE j.id=$1 AND j.company_id=$2 AND j.currency=$3 AND j.status='posted' AND j.source_type='manual' AND l.account_id=$4 GROUP BY j.id";
pub const JOURNAL_LINE_NET_SQL: &str = "SELECT COALESCE(SUM(l.debit_minor-l.credit_minor),0)::bigint net FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id WHERE l.journal_id=$1 AND l.account_id=$2 AND j.company_id=$3";
pub const BANK_MATCH_TARGET_SQL: &str = "SELECT claim.journal_line_id FROM finance_bank_match_targets claim JOIN finance_journal_lines line ON line.id=claim.journal_line_id JOIN finance_journals j ON j.id=line.journal_id WHERE line.journal_id=$1 AND j.company_id=$2";
pub const MATCH_BANK_PAYOUT_SQL: &str = "UPDATE finance_bank_transactions SET match_status='matched',matched_type='pos_payout',matched_id=$1,version=version+1 WHERE id=$2 AND company_id=$3 AND match_status IN ('unmatched','proposed')";
pub const SETUP_CHART_CURRENCY_SQL: &str = "SELECT base_currency FROM finance_charts WHERE id=$1 AND company_id=$2 AND status='active' FOR SHARE";
pub const SETUP_ACCOUNTS_SQL: &str = "SELECT id FROM finance_accounts WHERE company_id=$1 AND chart_id=$2 AND status='active' AND id=ANY($3) AND (currency IS NULL OR currency=$4) ORDER BY id FOR SHARE";
pub const SERVICE_CHARGE_ACCOUNT_SQL: &str = "SELECT EXISTS(SELECT 1 FROM finance_accounts a JOIN finance_charts c ON c.id=a.chart_id AND c.company_id=a.company_id WHERE a.id=$1 AND a.company_id=$2 AND a.chart_id=$3 AND a.status='active' AND a.category='revenue' AND (a.currency IS NULL OR a.currency=$4) AND c.status='active' AND c.base_currency=$4)";
pub const COMMERCE_CURRENCY_SQL: &str = "SELECT currency FROM commerce_settings WHERE company_id=$1";

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_SETTLEMENT_FINANCE_UNAVAILABLE",
        "The POS settlement Finance source is unavailable.",
    )
}

fn source_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_SETTLEMENT_FINANCE_SOURCE_REQUIRED",
        "This Finance effect is not part of the POS settlement source.",
    )
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SettlementFinanceMode {
    LegacySharedDb,
    Isolated,
}

fn mode_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_SETTLEMENT_FINANCE_MODE_INVALID",
        "The POS settlement Finance source is unavailable.",
    )
}

fn settlement_finance_mode_from(
    value: Option<&str>,
) -> Result<SettlementFinanceMode, BusinessError> {
    match value {
        None | Some("legacy-shared-db") => Ok(SettlementFinanceMode::LegacySharedDb),
        Some("isolated") => Ok(SettlementFinanceMode::Isolated),
        Some(_) => Err(mode_invalid()),
    }
}

fn settlement_finance_mode_from_var(
    value: Result<String, std::env::VarError>,
) -> Result<SettlementFinanceMode, BusinessError> {
    match value {
        Ok(value) => settlement_finance_mode_from(Some(&value)),
        Err(std::env::VarError::NotPresent) => settlement_finance_mode_from(None),
        Err(std::env::VarError::NotUnicode(_)) => Err(mode_invalid()),
    }
}

pub fn settlement_finance_mode() -> Result<SettlementFinanceMode, BusinessError> {
    settlement_finance_mode_from_var(std::env::var("ERPX_POS_FINANCE_FACTS_MODE"))
}

fn require_mode(error: &Option<BusinessError>) -> Result<(), BusinessError> {
    match error {
        Some(error) => Err(error.clone()),
        None => Ok(()),
    }
}

fn require_facts(mode: SettlementFinanceMode, supplied: bool) -> Result<(), BusinessError> {
    if mode == SettlementFinanceMode::Isolated && !supplied {
        return Err(source_required());
    }
    Ok(())
}

fn valid_id(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 200
}

fn require_company(prepared: &CompanyId, given: &CompanyId) -> Result<(), BusinessError> {
    if prepared == given {
        Ok(())
    } else {
        Err(source_invalid())
    }
}

fn account_invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("POS_ACCOUNT_INVALID", message)
}

fn parse_accounts(
    accounts_json: &str,
) -> Result<serde_json::Map<String, serde_json::Value>, BusinessError> {
    let value: serde_json::Value =
        serde_json::from_str(accounts_json).map_err(|_| source_invalid())?;
    value.as_object().cloned().ok_or_else(source_invalid)
}

fn account_text(
    accounts: &serde_json::Map<String, serde_json::Value>,
    key: &str,
) -> Option<String> {
    accounts
        .get(key)
        .and_then(serde_json::Value::as_str)
        .filter(|value| valid_id(value))
        .map(str::to_owned)
}

fn setup_account_ids(accounts_json: &str) -> Result<(String, Vec<String>), BusinessError> {
    let accounts = parse_accounts(accounts_json)?;
    let chart = account_text(&accounts, "chartId").ok_or_else(|| {
        account_invalid("Choose active accounts in the Company chart and currency.")
    })?;
    let mut ids = Vec::new();
    for (key, value) in &accounts {
        if key == "chartId" {
            continue;
        }
        let id = value
            .as_str()
            .filter(|value| valid_id(value))
            .ok_or_else(|| {
                account_invalid("Choose active accounts in the Company chart and currency.")
            })?;
        ids.push(id.to_owned());
    }
    if ids.is_empty() {
        return Err(account_invalid(
            "Choose active accounts in the Company chart and currency.",
        ));
    }
    Ok((chart, ids))
}

fn provider_stripe_account(accounts_json: &str) -> Result<(String, String), BusinessError> {
    let accounts = parse_accounts(accounts_json)?;
    let invalid = || {
        account_invalid("Choose an active Stripe clearing account in the bill's Company chart and currency.")
    };
    let chart = account_text(&accounts, "chartId").ok_or_else(invalid)?;
    let stripe = account_text(&accounts, "stripe").ok_or_else(invalid)?;
    Ok((chart, stripe))
}

pub trait SettlementFinanceFactsPort: Send {
    fn setup_accounts_valid<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        company: &'a CompanyId,
        chart: &'a str,
        currency: &'a str,
        account_ids: &'a [String],
    ) -> PosFuture<'a, bool>;
    fn service_charge_account_valid<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        company: &'a CompanyId,
        chart: &'a str,
        currency: &'a str,
        account: &'a str,
    ) -> PosFuture<'a, bool>;
    fn commerce_currency<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        company: &'a CompanyId,
    ) -> PosFuture<'a, Option<String>>;
    fn open_period<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        company: &'a CompanyId,
        date: &'a str,
    ) -> PosFuture<'a, Option<String>>;
    fn bank_transaction<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        company: &'a CompanyId,
        id: &'a str,
    ) -> PosFuture<'a, Option<PosBankTransaction>>;
    fn manual_journal_net<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        company: &'a CompanyId,
        journal_id: &'a str,
        currency: &'a str,
        stripe_account: &'a str,
    ) -> PosFuture<'a, Option<i64>>;
    fn journal_line_net<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        company: &'a CompanyId,
        journal_id: &'a str,
        account: &'a str,
    ) -> PosFuture<'a, i64>;
    fn bank_match_target_exists<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        company: &'a CompanyId,
        journal_id: &'a str,
    ) -> PosFuture<'a, bool>;
    fn match_bank_payout<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        company: &'a CompanyId,
        bank_transaction_id: &'a str,
        settlement_id: &'a str,
    ) -> PosFuture<'a, ()>;
}

pub struct PgPosSettlementFinance<'c> {
    connection: &'c mut PgConnection,
    company: CompanyId,
    mode: SettlementFinanceMode,
    mode_error: Option<BusinessError>,
    facts: Option<Box<dyn SettlementFinanceFactsPort>>,
}

impl<'c> PgPosSettlementFinance<'c> {
    pub fn new(connection: &'c mut PgConnection, company: CompanyId) -> Self {
        let (mode, mode_error) = match settlement_finance_mode() {
            Ok(mode) => (mode, None),
            Err(error) => (SettlementFinanceMode::Isolated, Some(error)),
        };
        Self {
            connection,
            company,
            mode,
            mode_error,
            facts: None,
        }
    }

    pub fn legacy(connection: &'c mut PgConnection, company: CompanyId) -> Self {
        Self {
            connection,
            company,
            mode: SettlementFinanceMode::LegacySharedDb,
            mode_error: None,
            facts: None,
        }
    }

    pub fn with_facts(
        connection: &'c mut PgConnection,
        company: CompanyId,
        facts: Box<dyn SettlementFinanceFactsPort>,
    ) -> Self {
        Self {
            connection,
            company,
            mode: SettlementFinanceMode::Isolated,
            mode_error: None,
            facts: Some(facts),
        }
    }

    async fn ready(&mut self) -> Result<(), BusinessError> {
        require_mode(&self.mode_error)?;
        if !self.connection.is_in_transaction()
            || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
                .fetch_one(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?
                != "serializable"
        {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "POS_SETTLEMENT_FINANCE_SERIALIZABLE_REQUIRED",
                "The POS settlement Finance source requires a serializable transaction.",
            ));
        }
        Ok(())
    }

    async fn setup_accounts_valid(
        &mut self,
        company: &CompanyId,
        chart: &str,
        currency: &str,
        account_ids: &[String],
    ) -> Result<bool, BusinessError> {
        if self.mode == SettlementFinanceMode::Isolated {
            require_facts(self.mode, self.facts.is_some())?;
            let facts = self.facts.as_deref_mut().ok_or_else(source_required)?;
            return facts
                .setup_accounts_valid(&mut *self.connection, company, chart, currency, account_ids)
                .await;
        }
        if account_ids.is_empty() {
            return Ok(false);
        }
        let chart_currency: Option<String> = sqlx::query_scalar(SETUP_CHART_CURRENCY_SQL)
            .bind(chart)
            .bind(company.as_str())
            .fetch_optional(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?;
        if chart_currency.as_deref() != Some(currency) {
            return Ok(false);
        }
        let accounts: Vec<String> = sqlx::query_scalar(SETUP_ACCOUNTS_SQL)
            .bind(company.as_str())
            .bind(chart)
            .bind(account_ids)
            .bind(currency)
            .fetch_all(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?;
        Ok(accounts.into_iter().collect::<std::collections::BTreeSet<_>>()
            == account_ids
                .iter()
                .cloned()
                .collect::<std::collections::BTreeSet<_>>())
    }
}

impl PosFinancePort for PgPosSettlementFinance<'_> {
    fn validate_settings<'a>(
        &'a mut self,
        company: &'a CompanyId,
        input: &'a SettingsSaveInput,
    ) -> PosFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            require_company(&self.company, company)?;
            if !valid_id(&input.currency) {
                return Err(source_invalid());
            }
            let (chart, ids) = setup_account_ids(&input.accounts_json)?;
            if !self
                .setup_accounts_valid(company, &chart, &input.currency, &ids)
                .await?
            {
                return Err(account_invalid(
                    "Choose active accounts in the Company chart and currency.",
                ));
            }
            let commerce_currency: Option<String> =
                if self.mode == SettlementFinanceMode::Isolated {
                    require_facts(self.mode, self.facts.is_some())?;
                    let facts = self.facts.as_deref_mut().ok_or_else(source_required)?;
                    facts.commerce_currency(&mut *self.connection, company).await?
                } else {
                    sqlx::query_scalar(COMMERCE_CURRENCY_SQL)
                        .bind(company.as_str())
                        .fetch_optional(&mut *self.connection)
                        .await
                        .map_err(|_| unavailable())?
                };
            if commerce_currency.as_deref() != Some(input.currency.as_str()) {
                return Err(BusinessError::invalid(
                    "POS_CURRENCY_MISMATCH",
                    "POS currency must match Commerce.",
                ));
            }
            Ok(())
        })
    }

    fn validate_service_policy_account<'a>(
        &'a mut self,
        company: &'a CompanyId,
        chart: &'a str,
        currency: &'a str,
        account: &'a str,
    ) -> PosFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            require_company(&self.company, company)?;
            if !valid_id(chart) || !valid_id(currency) || !valid_id(account) {
                return Err(source_invalid());
            }
            let valid: bool = if self.mode == SettlementFinanceMode::Isolated {
                require_facts(self.mode, self.facts.is_some())?;
                let facts = self.facts.as_deref_mut().ok_or_else(source_required)?;
                facts
                    .service_charge_account_valid(&mut *self.connection, company, chart, currency, account)
                    .await?
            } else {
                sqlx::query_scalar(SERVICE_CHARGE_ACCOUNT_SQL)
                    .bind(account)
                    .bind(company.as_str())
                    .bind(chart)
                    .bind(currency)
                    .fetch_one(&mut *self.connection)
                    .await
                    .map_err(|_| unavailable())?
            };
            if !valid {
                return Err(BusinessError::invalid(
                    "POS_SERVICE_CHARGE_ACCOUNT_INVALID",
                    "Choose an active revenue account in the Company chart and currency.",
                ));
            }
            Ok(())
        })
    }

    fn validate_provider_account<'a>(
        &'a mut self,
        company: &'a CompanyId,
        accounts: &'a str,
        currency: &'a str,
    ) -> PosFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            require_company(&self.company, company)?;
            if !valid_id(currency) {
                return Err(source_invalid());
            }
            let (chart, stripe) = provider_stripe_account(accounts)?;
            if !self
                .setup_accounts_valid(company, &chart, currency, &[stripe])
                .await?
            {
                return Err(account_invalid(
                    "Choose an active Stripe clearing account in the bill's Company chart and currency.",
                ));
            }
            Ok(())
        })
    }

    fn open_period<'a>(
        &'a mut self,
        company: &'a CompanyId,
        date: &'a str,
    ) -> PosFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            require_company(&self.company, company)?;
            if date.chars().count() != 10 {
                return Err(source_invalid());
            }
            let period: Option<String> = if self.mode == SettlementFinanceMode::Isolated {
                require_facts(self.mode, self.facts.is_some())?;
                let facts = self.facts.as_deref_mut().ok_or_else(source_required)?;
                facts.open_period(&mut *self.connection, company, date).await?
            } else {
                sqlx::query_scalar(OPEN_PERIOD_SQL)
                    .bind(company.as_str())
                    .bind(date)
                    .fetch_optional(&mut *self.connection)
                    .await
                    .map_err(|_| unavailable())?
            };
            if period.is_none() {
                return Err(period_closed());
            }
            Ok(())
        })
    }

    fn post_journal<'a>(
        &'a mut self,
        _request: &'a PosJournalRequest,
    ) -> PosFuture<'a, Option<String>> {
        Box::pin(async { Err(source_required()) })
    }

    fn party_exists<'a>(
        &'a mut self,
        _company: &'a CompanyId,
        _party_id: &'a str,
    ) -> PosFuture<'a, bool> {
        Box::pin(async { Err(source_required()) })
    }

    fn record_receipt<'a>(
        &'a mut self,
        _request: &'a PosReceiptRequest,
    ) -> PosFuture<'a, ()> {
        Box::pin(async { Err(source_required()) })
    }

    fn record_invoice<'a>(
        &'a mut self,
        _request: &'a PosInvoiceRequest,
    ) -> PosFuture<'a, ()> {
        Box::pin(async { Err(source_required()) })
    }

    fn bank_transaction<'a>(
        &'a mut self,
        company: &'a CompanyId,
        id: &'a str,
    ) -> PosFuture<'a, Option<PosBankTransaction>> {
        Box::pin(async move {
            self.ready().await?;
            require_company(&self.company, company)?;
            if !valid_id(id) {
                return Err(source_invalid());
            }
            if self.mode == SettlementFinanceMode::Isolated {
                require_facts(self.mode, self.facts.is_some())?;
                let facts = self.facts.as_deref_mut().ok_or_else(source_required)?;
                return facts.bank_transaction(&mut *self.connection, company, id).await;
            }
            let row = sqlx::query(BANK_TRANSACTION_SQL)
                .bind(id)
                .bind(company.as_str())
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            row.map(|row| {
                Ok::<_, sqlx::Error>(PosBankTransaction {
                    id: row.try_get::<String, _>("id")?,
                    version: row.try_get::<i64, _>("version")?,
                    match_status: row.try_get::<String, _>("match_status")?,
                    bank_account: row.try_get::<String, _>("bank_account")?,
                    currency: row.try_get::<String, _>("currency")?,
                    amount_minor: row.try_get::<i64, _>("amount_minor")?,
                    external_id: row.try_get::<String, _>("external_id")?,
                    transaction_date: row.try_get::<String, _>("transaction_date")?,
                })
            })
            .transpose()
            .map_err(|_| unavailable())
        })
    }

    fn attach_bank_payment<'a>(
        &'a mut self,
        _bank_transaction_id: &'a str,
        _finance_payment_id: &'a str,
    ) -> PosFuture<'a, ()> {
        Box::pin(async { Err(source_required()) })
    }

    fn manual_journal_net<'a>(
        &'a mut self,
        company: &'a CompanyId,
        journal_id: &'a str,
        currency: &'a str,
        stripe_account: &'a str,
    ) -> PosFuture<'a, Option<i64>> {
        Box::pin(async move {
            self.ready().await?;
            require_company(&self.company, company)?;
            if !valid_id(journal_id) || !valid_id(currency) || !valid_id(stripe_account) {
                return Err(source_invalid());
            }
            if self.mode == SettlementFinanceMode::Isolated {
                require_facts(self.mode, self.facts.is_some())?;
                let facts = self.facts.as_deref_mut().ok_or_else(source_required)?;
                return facts
                    .manual_journal_net(&mut *self.connection, company, journal_id, currency, stripe_account)
                    .await;
            }
            let row: Option<(String, Option<i64>)> =
                sqlx::query_as(MANUAL_JOURNAL_NET_SQL)
                    .bind(journal_id)
                    .bind(company.as_str())
                    .bind(currency)
                    .bind(stripe_account)
                    .fetch_optional(&mut *self.connection)
                    .await
                    .map_err(|_| unavailable())?;
            Ok(row.and_then(|(_, net)| net))
        })
    }

    fn journal_line_net<'a>(
        &'a mut self,
        journal_id: &'a str,
        account: &'a str,
    ) -> PosFuture<'a, i64> {
        Box::pin(async move {
            self.ready().await?;
            if !valid_id(journal_id) || !valid_id(account) {
                return Err(source_invalid());
            }
            if self.mode == SettlementFinanceMode::Isolated {
                require_facts(self.mode, self.facts.is_some())?;
                let facts = self.facts.as_deref_mut().ok_or_else(source_required)?;
                return facts
                    .journal_line_net(&mut *self.connection, &self.company, journal_id, account)
                    .await;
            }
            sqlx::query_scalar(JOURNAL_LINE_NET_SQL)
                .bind(journal_id)
                .bind(account)
                .bind(self.company.as_str())
                .fetch_one(&mut *self.connection)
                .await
                .map_err(|_| unavailable())
        })
    }

    fn bank_match_target_exists<'a>(
        &'a mut self,
        journal_id: &'a str,
    ) -> PosFuture<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            if !valid_id(journal_id) {
                return Err(source_invalid());
            }
            if self.mode == SettlementFinanceMode::Isolated {
                require_facts(self.mode, self.facts.is_some())?;
                let facts = self.facts.as_deref_mut().ok_or_else(source_required)?;
                return facts
                    .bank_match_target_exists(&mut *self.connection, &self.company, journal_id)
                    .await;
            }
            let row: Option<String> = sqlx::query_scalar(BANK_MATCH_TARGET_SQL)
                .bind(journal_id)
                .bind(self.company.as_str())
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(row.is_some())
        })
    }

    fn match_bank_payout<'a>(
        &'a mut self,
        bank_transaction_id: &'a str,
        settlement_id: &'a str,
    ) -> PosFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            if !valid_id(bank_transaction_id) || !valid_id(settlement_id) {
                return Err(source_invalid());
            }
            if self.mode == SettlementFinanceMode::Isolated {
                require_facts(self.mode, self.facts.is_some())?;
                let facts = self.facts.as_deref_mut().ok_or_else(source_required)?;
                return facts
                    .match_bank_payout(&mut *self.connection, &self.company, bank_transaction_id, settlement_id)
                    .await;
            }
            let rows = sqlx::query(MATCH_BANK_PAYOUT_SQL)
                .bind(settlement_id)
                .bind(bank_transaction_id)
                .bind(self.company.as_str())
                .execute(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            if rows.rows_affected() != 1 {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "POS_BANK_EVIDENCE_MISMATCH",
                    "The imported bank transaction changed before verification.",
                ));
            }
            Ok(())
        })
    }

    fn record_refund_payment<'a>(
        &'a mut self,
        _request: &'a PosRefundPaymentRequest,
    ) -> PosFuture<'a, ()> {
        Box::pin(async { Err(source_required()) })
    }

    fn capture_sale_money<'a>(
        &'a mut self,
        _request: &'a PosSaleMoneyRequest,
    ) -> PosFuture<'a, ()> {
        Box::pin(async { Err(source_required()) })
    }

    fn allocate_invoice<'a>(
        &'a mut self,
        _request: &'a PosInvoiceAllocationRequest,
    ) -> PosFuture<'a, ()> {
        Box::pin(async { Err(source_required()) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXPECTED: &[(&str, &str, usize)] = &[
        (
            OPEN_PERIOD_SQL,
            "SELECT id FROM finance_periods WHERE company_id=$1 AND state='open' AND start_date<=$2 AND end_date>=$2 ORDER BY id LIMIT 1",
            3,
        ),
        (
            BANK_TRANSACTION_SQL,
            "SELECT t.id,t.version,t.match_status,s.bank_account,t.currency,t.amount_minor,t.external_id,t.transaction_date FROM finance_bank_transactions t JOIN finance_bank_statements s ON s.id=t.statement_id WHERE t.id=$1 AND t.company_id=$2 FOR UPDATE OF t",
            2,
        ),
        (
            MANUAL_JOURNAL_NET_SQL,
            "SELECT j.id,SUM(l.debit_minor-l.credit_minor)::bigint net FROM finance_journals j JOIN finance_journal_lines l ON l.journal_id=j.id WHERE j.id=$1 AND j.company_id=$2 AND j.currency=$3 AND j.status='posted' AND j.source_type='manual' AND l.account_id=$4 GROUP BY j.id",
            4,
        ),
        (
            JOURNAL_LINE_NET_SQL,
            "SELECT COALESCE(SUM(l.debit_minor-l.credit_minor),0)::bigint net FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id WHERE l.journal_id=$1 AND l.account_id=$2 AND j.company_id=$3",
            3,
        ),
        (
            BANK_MATCH_TARGET_SQL,
            "SELECT claim.journal_line_id FROM finance_bank_match_targets claim JOIN finance_journal_lines line ON line.id=claim.journal_line_id JOIN finance_journals j ON j.id=line.journal_id WHERE line.journal_id=$1 AND j.company_id=$2",
            2,
        ),
        (
            MATCH_BANK_PAYOUT_SQL,
            "UPDATE finance_bank_transactions SET match_status='matched',matched_type='pos_payout',matched_id=$1,version=version+1 WHERE id=$2 AND company_id=$3 AND match_status IN ('unmatched','proposed')",
            3,
        ),
        (
            SETUP_CHART_CURRENCY_SQL,
            "SELECT base_currency FROM finance_charts WHERE id=$1 AND company_id=$2 AND status='active' FOR SHARE",
            2,
        ),
        (
            SETUP_ACCOUNTS_SQL,
            "SELECT id FROM finance_accounts WHERE company_id=$1 AND chart_id=$2 AND status='active' AND id=ANY($3) AND (currency IS NULL OR currency=$4) ORDER BY id FOR SHARE",
            4,
        ),
        (
            SERVICE_CHARGE_ACCOUNT_SQL,
            "SELECT EXISTS(SELECT 1 FROM finance_accounts a JOIN finance_charts c ON c.id=a.chart_id AND c.company_id=a.company_id WHERE a.id=$1 AND a.company_id=$2 AND a.chart_id=$3 AND a.status='active' AND a.category='revenue' AND (a.currency IS NULL OR a.currency=$4) AND c.status='active' AND c.base_currency=$4)",
            5,
        ),
        (
            COMMERCE_CURRENCY_SQL,
            "SELECT currency FROM commerce_settings WHERE company_id=$1",
            1,
        ),
    ];

    #[test]
    fn settlement_sql_matches_finance_shapes_with_bind_counts() {
        for (sql, expected, binds) in EXPECTED {
            assert_eq!(*sql, *expected);
            assert_eq!(sql.matches('$').count(), *binds, "bind count drifted");
        }
    }

    #[test]
    fn every_settlement_statement_is_tenant_scoped() {
        for sql in [
            OPEN_PERIOD_SQL,
            BANK_TRANSACTION_SQL,
            MANUAL_JOURNAL_NET_SQL,
            JOURNAL_LINE_NET_SQL,
            BANK_MATCH_TARGET_SQL,
            MATCH_BANK_PAYOUT_SQL,
            SETUP_CHART_CURRENCY_SQL,
            SETUP_ACCOUNTS_SQL,
            SERVICE_CHARGE_ACCOUNT_SQL,
            COMMERCE_CURRENCY_SQL,
        ] {
            assert!(sql.contains("company_id=$"), "missing tenant predicate: {sql}");
        }
    }

    #[test]
    fn reads_are_select_only_and_payout_write_is_guarded() {
        for sql in [
            OPEN_PERIOD_SQL,
            MANUAL_JOURNAL_NET_SQL,
            JOURNAL_LINE_NET_SQL,
            BANK_MATCH_TARGET_SQL,
            SETUP_CHART_CURRENCY_SQL,
            SETUP_ACCOUNTS_SQL,
            SERVICE_CHARGE_ACCOUNT_SQL,
            COMMERCE_CURRENCY_SQL,
        ] {
            assert!(sql.starts_with("SELECT "), "{sql}");
            assert!(!sql.contains("INSERT"), "{sql}");
            assert!(!sql.contains("UPDATE "), "{sql}");
            assert!(!sql.contains("DELETE"), "{sql}");
        }
        assert!(BANK_TRANSACTION_SQL.starts_with("SELECT "));
        assert!(BANK_TRANSACTION_SQL.contains("FOR UPDATE OF t"));
        assert!(!BANK_TRANSACTION_SQL.contains("INSERT"));
        assert!(!BANK_TRANSACTION_SQL.contains("DELETE"));
        assert!(MATCH_BANK_PAYOUT_SQL.starts_with("UPDATE finance_bank_transactions"));
        assert!(MATCH_BANK_PAYOUT_SQL.contains("match_status='matched'"));
        assert!(MATCH_BANK_PAYOUT_SQL.contains("matched_type='pos_payout'"));
        assert!(MATCH_BANK_PAYOUT_SQL.contains("match_status IN ('unmatched','proposed')"));
    }

    #[test]
    fn valid_id_bounds() {
        assert!(!valid_id(""));
        assert!(valid_id("journal-1"));
        assert!(valid_id(&"x".repeat(200)));
        assert!(!valid_id(&"x".repeat(201)));
        assert!(valid_id(&"é".repeat(200)));
        assert!(!valid_id(&"é".repeat(201)));
    }

    #[test]
    fn require_company_rejects_cross_tenant() {
        let prepared = CompanyId::new("company-1").unwrap();
        let same = CompanyId::new("company-1").unwrap();
        let other = CompanyId::new("company-2").unwrap();
        assert!(require_company(&prepared, &same).is_ok());
        let error = require_company(&prepared, &other).unwrap_err();
        assert_eq!(error.code, "POS_SOURCE_INVALID");
    }

    #[test]
    fn setup_account_ids_extracts_chart_and_accounts() {
        let (chart, ids) = setup_account_ids(
            r#"{"chartId":"chart-1","cash":"acct-cash","stripe":"acct-stripe","revenue":"acct-rev"}"#,
        )
        .unwrap();
        assert_eq!(chart, "chart-1");
        let mut sorted = ids;
        sorted.sort();
        assert_eq!(sorted, ["acct-cash", "acct-rev", "acct-stripe"]);
    }

    #[test]
    fn setup_account_ids_rejects_bad_shapes() {
        for input in [
            r#"{"cash":"acct-cash"}"#,
            r#"{"chartId":"","cash":"acct-cash"}"#,
            r#"{"chartId":"chart-1"}"#,
            r#"{"chartId":"chart-1","cash":""}"#,
            r#"{"chartId":"chart-1","cash":7}"#,
        ] {
            let error = setup_account_ids(input).unwrap_err();
            assert_eq!(error.code, "POS_ACCOUNT_INVALID", "input: {input}");
        }
        let error = setup_account_ids("not-json").unwrap_err();
        assert_eq!(error.code, "POS_SOURCE_INVALID");
        let error = setup_account_ids(r#"["chart-1"]"#).unwrap_err();
        assert_eq!(error.code, "POS_SOURCE_INVALID");
    }

    #[test]
    fn provider_stripe_account_extracts_chart_and_stripe() {
        let (chart, stripe) = provider_stripe_account(
            r#"{"chartId":"chart-1","stripe":"acct-stripe","cash":"acct-cash"}"#,
        )
        .unwrap();
        assert_eq!(chart, "chart-1");
        assert_eq!(stripe, "acct-stripe");
        for input in [
            r#"{"stripe":"acct-stripe"}"#,
            r#"{"chartId":"chart-1"}"#,
            r#"{"chartId":"chart-1","stripe":""}"#,
            r#"{"chartId":"chart-1","stripe":true}"#,
        ] {
            let error = provider_stripe_account(input).unwrap_err();
            assert_eq!(error.code, "POS_ACCOUNT_INVALID", "input: {input}");
        }
        let error = provider_stripe_account("not-json").unwrap_err();
        assert_eq!(error.code, "POS_SOURCE_INVALID");
    }

    #[test]
    fn validation_sql_locks_setup_reads() {
        assert!(SETUP_CHART_CURRENCY_SQL.contains("status='active' FOR SHARE"));
        assert!(SETUP_ACCOUNTS_SQL.contains("status='active'"));
        assert!(SETUP_ACCOUNTS_SQL.contains("id=ANY($3)"));
        assert!(SETUP_ACCOUNTS_SQL.contains("(currency IS NULL OR currency=$4)"));
        assert!(SERVICE_CHARGE_ACCOUNT_SQL.contains("a.category='revenue'"));
        assert!(SERVICE_CHARGE_ACCOUNT_SQL.contains("c.base_currency=$4"));
    }

    #[test]
    fn settlement_finance_mode_parses_explicit_values() {
        assert_eq!(
            settlement_finance_mode_from(None).unwrap(),
            SettlementFinanceMode::LegacySharedDb
        );
        assert_eq!(
            settlement_finance_mode_from(Some("legacy-shared-db")).unwrap(),
            SettlementFinanceMode::LegacySharedDb
        );
        assert_eq!(
            settlement_finance_mode_from(Some("isolated")).unwrap(),
            SettlementFinanceMode::Isolated
        );
        let error = settlement_finance_mode_from(Some("shared")).unwrap_err();
        assert_eq!(error.code, "POS_SETTLEMENT_FINANCE_MODE_INVALID");
    }

    #[test]
    fn settlement_finance_mode_from_var_rejects_invalid_and_non_unicode() {
        assert_eq!(
            settlement_finance_mode_from_var(Err(std::env::VarError::NotPresent)).unwrap(),
            SettlementFinanceMode::LegacySharedDb
        );
        assert_eq!(
            settlement_finance_mode_from_var(Ok("isolated".to_owned())).unwrap(),
            SettlementFinanceMode::Isolated
        );
        let error = settlement_finance_mode_from_var(Ok("shared".to_owned())).unwrap_err();
        assert_eq!(error.code, "POS_SETTLEMENT_FINANCE_MODE_INVALID");
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt;
            let value = std::ffi::OsString::from_vec(vec![0xff]);
            let error =
                settlement_finance_mode_from_var(Err(std::env::VarError::NotUnicode(value)))
                    .unwrap_err();
            assert_eq!(error.code, "POS_SETTLEMENT_FINANCE_MODE_INVALID");
        }
    }

    #[test]
    fn ready_mode_guard_surfaces_stored_mode_error() {
        assert!(require_mode(&None).is_ok());
        let error = require_mode(&Some(mode_invalid())).unwrap_err();
        assert_eq!(error.code, "POS_SETTLEMENT_FINANCE_MODE_INVALID");
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[test]
    fn isolated_without_facts_fails_closed() {
        assert!(require_facts(SettlementFinanceMode::LegacySharedDb, false).is_ok());
        assert!(require_facts(SettlementFinanceMode::Isolated, true).is_ok());
        let error = require_facts(SettlementFinanceMode::Isolated, false).unwrap_err();
        assert_eq!(error.code, "POS_SETTLEMENT_FINANCE_SOURCE_REQUIRED");
    }
}

