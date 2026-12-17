use crate::application::commands::{PosFinancePort, PosFuture};
use crate::domain::commands::{
    PosBankTransaction, PosInvoiceAllocationRequest, PosInvoiceRequest, PosJournalRequest,
    PosReceiptRequest, PosRefundPaymentRequest, PosSaleMoneyRequest, period_closed,
    source_invalid,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use sqlx::{Connection, PgConnection, Row};

pub const OPEN_PERIOD_SQL: &str = "SELECT id FROM finance_periods WHERE company_id=$1 AND state='open' AND start_date<=$2 AND end_date>=$2 ORDER BY id LIMIT 1";
pub const BANK_TRANSACTION_SQL: &str = "SELECT t.id,t.version,t.match_status,s.bank_account,t.currency,t.amount_minor,t.external_id,t.transaction_date FROM finance_bank_transactions t JOIN finance_bank_statements s ON s.id=t.statement_id WHERE t.id=$1 AND t.company_id=$2 FOR UPDATE OF t";
pub const MANUAL_JOURNAL_NET_SQL: &str = "SELECT j.id,SUM(l.debit_minor-l.credit_minor)::bigint net FROM finance_journals j JOIN finance_journal_lines l ON l.journal_id=j.id WHERE j.id=$1 AND j.company_id=$2 AND j.currency=$3 AND j.status='posted' AND j.source_type='manual' AND l.account_id=$4 GROUP BY j.id";
pub const JOURNAL_LINE_NET_SQL: &str = "SELECT COALESCE(SUM(l.debit_minor-l.credit_minor),0)::bigint net FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id WHERE l.journal_id=$1 AND l.account_id=$2 AND j.company_id=$3";
pub const BANK_MATCH_TARGET_SQL: &str = "SELECT claim.journal_line_id FROM finance_bank_match_targets claim JOIN finance_journal_lines line ON line.id=claim.journal_line_id JOIN finance_journals j ON j.id=line.journal_id WHERE line.journal_id=$1 AND j.company_id=$2";
pub const MATCH_BANK_PAYOUT_SQL: &str = "UPDATE finance_bank_transactions SET match_status='matched',matched_type='pos_payout',matched_id=$1,version=version+1 WHERE id=$2 AND company_id=$3 AND match_status IN ('unmatched','proposed')";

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

pub struct PgPosSettlementFinance<'c> {
    connection: &'c mut PgConnection,
    company: CompanyId,
}

impl<'c> PgPosSettlementFinance<'c> {
    pub fn new(connection: &'c mut PgConnection, company: CompanyId) -> Self {
        Self { connection, company }
    }

    async fn ready(&mut self) -> Result<(), BusinessError> {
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
}

impl PosFinancePort for PgPosSettlementFinance<'_> {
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
            let period: Option<String> = sqlx::query_scalar(OPEN_PERIOD_SQL)
                .bind(company.as_str())
                .bind(date)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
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
}

