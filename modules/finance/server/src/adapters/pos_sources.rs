//! Finance-owned read ports for POS register/cash dependencies. POS never
//! constructs Finance SQL; these bounded reads stay on the caller transaction.
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{Connection, PgConnection};

type Error = PgTransactionError<BusinessError>;

pub async fn lock_pos_finance_sources(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("POS_FINANCE_TRANSACTION_REQUIRED").into());
    }
    sqlx::query("LOCK TABLE finance_periods,finance_parties,finance_bank_transactions,finance_bank_statements IN SHARE MODE")
        .execute(c)
        .await?;
    Ok(())
}

pub async fn read_open_period_for_date(
    c: &mut PgConnection,
    company: &str,
    date: &str,
) -> Result<Option<String>, Error> {
    if !c.is_in_transaction() || company.is_empty() || date.chars().count() != 10 {
        return Err(PersistenceError::new("POS_FINANCE_SOURCE_INVALID").into());
    }
    let period = sqlx::query_scalar(
        "SELECT id FROM finance_periods WHERE company_id=$1 AND state='open' AND start_date<=$2 AND end_date>=$2 ORDER BY id LIMIT 1",
    )
    .bind(company)
    .bind(date)
    .fetch_optional(c)
    .await?;
    Ok(period)
}

pub async fn finance_party_exists(
    c: &mut PgConnection,
    company: &str,
    party_id: &str,
) -> Result<bool, Error> {
    if !c.is_in_transaction() || company.is_empty() || party_id.is_empty() || party_id.chars().count() > 200 {
        return Err(PersistenceError::new("POS_FINANCE_SOURCE_INVALID").into());
    }
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM finance_parties WHERE id=$1 AND company_id=$2)",
    )
    .bind(party_id)
    .bind(company)
    .fetch_one(c)
    .await?)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosBankTransaction {
    pub id: String,
    pub version: i64,
    pub match_status: String,
    pub bank_account: String,
    pub currency: String,
    pub amount_minor: i64,
    pub external_id: String,
    pub transaction_date: String,
}

type PosBankTransactionRow = (String, i64, String, String, String, i64, String, String);

/// Read the imported bank transaction for transfer verification. The caller
/// has already locked the Finance sources and owns the serializable unit.
pub async fn read_pos_bank_transaction(
    c: &mut PgConnection,
    company: &str,
    id: &str,
) -> Result<Option<PosBankTransaction>, Error> {
    if !c.is_in_transaction() || company.is_empty() || id.is_empty() || id.chars().count() > 200 {
        return Err(PersistenceError::new("POS_FINANCE_SOURCE_INVALID").into());
    }
    let row: Option<PosBankTransactionRow> = sqlx::query_as(
        "SELECT t.id,t.version,t.match_status,s.bank_account,t.currency,t.amount_minor,t.external_id,t.transaction_date \
         FROM finance_bank_transactions t JOIN finance_bank_statements s ON s.id=t.statement_id \
         WHERE t.id=$1 AND t.company_id=$2 FOR UPDATE OF t",
    )
    .bind(id)
    .bind(company)
    .fetch_optional(c)
    .await?;
    Ok(row.map(
        |(
            id,
            version,
            match_status,
            bank_account,
            currency,
            amount_minor,
            external_id,
            transaction_date,
        )| {
            PosBankTransaction {
                id,
                version,
                match_status,
                bank_account,
                currency,
                amount_minor,
                external_id,
                transaction_date,
            }
        },
    ))
}

/// Match the verified bank transaction to the Finance receipt payment.
pub async fn attach_pos_bank_payment(
    c: &mut PgConnection,
    bank_transaction_id: &str,
    finance_payment_id: &str,
) -> Result<(), Error> {
    if !c.is_in_transaction() || bank_transaction_id.is_empty() || finance_payment_id.is_empty() {
        return Err(PersistenceError::new("POS_FINANCE_SOURCE_INVALID").into());
    }
    let rows = sqlx::query(
        "UPDATE finance_bank_transactions SET match_status='matched',matched_type='payment',matched_id=$1,version=version+1 \
         WHERE id=$2 AND match_status IN ('unmatched','proposed') AND matched_id IS NULL",
    )
    .bind(finance_payment_id)
    .bind(bank_transaction_id)
    .execute(c)
    .await?;
    if rows.rows_affected() != 1 {
        return Err(BusinessError::new(
            erpx_platform_shared_server::public::FailureKind::Conflict,
            "POS_BANK_EVIDENCE_MISMATCH",
            "The imported bank transaction changed before verification.",
        )
        .into());
    }
    Ok(())
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct PosFrontCustomerSource {
    pub id: String,
    pub name: String,
    pub phone: Option<String>,
    pub notification_email: Option<String>,
    pub address_json: String,
    pub version: i64,
}

/// Initial front customer picker on the already-authorized Company snapshot.
/// Search continues through the bounded native customer-search endpoint.
pub async fn read_pos_front_customers(
    c: &mut PgConnection,
    company: &str,
) -> Result<Vec<PosFrontCustomerSource>, Error> {
    use sqlx::Row;
    if !c.is_in_transaction() || company.is_empty() {
        return Err(PersistenceError::new("POS_FINANCE_SOURCE_INVALID").into());
    }
    let rows=sqlx::query("SELECT id,name,phone,notification_email,address_json::text address_json,version FROM finance_parties WHERE company_id=$1 AND kind='customer' AND status='active' ORDER BY name,id LIMIT 100")
        .bind(company).fetch_all(c).await?;
    rows.into_iter()
        .map(|r| {
            Ok(PosFrontCustomerSource {
                id: r.try_get("id")?,
                name: r.try_get("name")?,
                phone: r.try_get("phone")?,
                notification_email: r.try_get("notification_email")?,
                address_json: r.try_get("address_json")?,
                version: r.try_get("version")?,
            })
        })
        .collect()
}

/// Finance labels needed by POS configuration and reconciliation. Explicit
/// projections exclude credentials, bank imports and provider payloads.
#[derive(Default)]
pub struct PosBackofficeFinanceSource {
    pub accounts: Vec<serde_json::Value>,
    pub charts: Vec<serde_json::Value>,
    pub bank_accounts: Vec<serde_json::Value>,
    pub bank_transactions: Vec<serde_json::Value>,
}
pub async fn read_pos_backoffice_finance(
    c: &mut PgConnection,
    company: &str,
    accounting: bool,
    reconciliation: bool,
) -> Result<PosBackofficeFinanceSource, Error> {
    if !c.is_in_transaction() || company.is_empty() {
        return Err(PersistenceError::new("POS_FINANCE_SOURCE_INVALID").into());
    }
    let mut source = PosBackofficeFinanceSource::default();
    if accounting {
        source.accounts=sqlx::query_scalar("SELECT to_jsonb(r) FROM (SELECT id,code,name,chart_id,category,currency,control_kind FROM finance_accounts WHERE company_id=$1 AND status='active' ORDER BY code,id LIMIT 1001) r")
            .bind(company).fetch_all(&mut *c).await?;
        source.charts=sqlx::query_scalar("SELECT to_jsonb(r) FROM (SELECT id,name,base_currency,status FROM finance_charts WHERE company_id=$1 ORDER BY name,id LIMIT 1001) r")
            .bind(company).fetch_all(&mut *c).await?;
        source.bank_accounts = source
            .accounts
            .iter()
            .filter(|r| r["category"] == "asset" && r["control_kind"] == "bank")
            .cloned()
            .collect();
    }
    if reconciliation {
        source.bank_transactions=sqlx::query_scalar("SELECT to_jsonb(r) FROM (SELECT id,transaction_date,description,amount_minor,currency,version FROM finance_bank_transactions WHERE company_id=$1 AND match_status IN ('unmatched','proposed') ORDER BY transaction_date DESC,id LIMIT 200) r")
            .bind(company).fetch_all(&mut *c).await?;
    }
    Ok(source)
}

/// Ordered Finance witnesses for the POS immutable daily digest. Account IDs
/// come from POS's current settings; Finance executes its own bounded queries.
pub struct PosDayFinanceSource {
    pub journal_rows: Vec<String>,
    pub cost_minor: i64,
    pub waste_minor: i64,
    pub stripe_clearing_minor: i64,
}
pub async fn read_pos_day_finance(
    c: &mut PgConnection,
    company: &str,
    branch: &str,
    date: &str,
    cogs: Option<&str>,
    waste: Option<&str>,
    stripe: Option<&str>,
) -> Result<PosDayFinanceSource, Error> {
    use sqlx::Row;
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("POS_FINANCE_TRANSACTION_REQUIRED").into());
    }
    let rows=sqlx::query("SELECT j.id,j.status,j.entry_date,j.source_id,j.memo,j.version FROM finance_journals j WHERE j.company_id=$1 AND j.entry_date=$2 AND j.source_type='pos' AND EXISTS(SELECT 1 FROM finance_journal_lines l WHERE l.journal_id=j.id AND l.dimension_json::jsonb->>'branchId'=$3) ORDER BY j.id LIMIT 10001").bind(company).bind(date).bind(branch).fetch_all(&mut *c).await?;
    if rows.len() > 10000 {
        return Err(PersistenceError::new("POS_DAY_SOURCE_LIMIT").into());
    }
    let mut journal_rows = Vec::with_capacity(rows.len());
    for row in rows {
        let text = |key: &str| -> Result<String, Error> {
            let value: Option<String> = row.try_get(key)?;
            serde_json::to_string(&value)
                .map_err(|_| PersistenceError::new("POS_FINANCE_SOURCE_INVALID").into())
        };
        let version: i64 = row.try_get("version")?;
        journal_rows.push(format!("{{\"id\":{},\"status\":{},\"entry_date\":{},\"source_id\":{},\"memo\":{},\"version\":{}}}",text("id")?,text("status")?,text("entry_date")?,text("source_id")?,text("memo")?,version));
    }
    let mut amounts = Vec::new();
    for account in [cogs, waste] {
        // PostgreSQL SUM(bigint) is numeric. Cast the verified integral sum
        // explicitly; SQLx must not attempt to decode numeric as an int8.
        amounts.push(sqlx::query_scalar::<_,i64>("SELECT COALESCE(SUM(l.debit_minor-l.credit_minor),0)::bigint FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id WHERE j.company_id=$1 AND j.entry_date=$2 AND j.status='posted' AND j.source_type='pos' AND l.dimension_json::jsonb->>'branchId'=$3 AND l.account_id=$4").bind(company).bind(date).bind(branch).bind(account).fetch_one(&mut *c).await?);
    }
    let stripe_clearing_minor=sqlx::query_scalar("SELECT COALESCE(SUM(l.base_debit_minor-l.base_credit_minor),0)::bigint FROM finance_journal_lines l JOIN finance_journals j ON j.id=l.journal_id WHERE j.company_id=$1 AND j.status='posted' AND l.account_id=$2").bind(company).bind(stripe).fetch_one(c).await?;
    Ok(PosDayFinanceSource {
        journal_rows,
        cost_minor: amounts[0],
        waste_minor: amounts[1],
        stripe_clearing_minor,
    })
}

/// Exact pending-transfer candidates, scoped to the sale's captured bank and
/// reference. Finance approval is enforced by the current caller authority.
pub async fn read_pos_transfer_evidence(
    c: &mut PgConnection,
    company: &str,
    bank: &str,
    currency: &str,
    amount: i64,
    reference: &str,
    date: &str,
) -> Result<Vec<serde_json::Value>, Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("POS_FINANCE_TRANSACTION_REQUIRED").into());
    }
    Ok(sqlx::query_scalar("SELECT to_jsonb(r) FROM (SELECT t.id,t.transaction_date,t.external_id,t.amount_minor,t.currency,t.version FROM finance_bank_transactions t JOIN finance_bank_statements s ON s.id=t.statement_id WHERE t.company_id=$1 AND s.bank_account=$2 AND t.currency=$3 AND t.amount_minor=$4 AND t.external_id=$5 AND t.transaction_date>=$6 AND t.match_status IN ('unmatched','proposed') ORDER BY t.transaction_date DESC,t.id LIMIT 10) r").bind(company).bind(bank).bind(currency).bind(amount).bind(reference).bind(date).fetch_all(c).await?)
}

/// Exact Finance evidence for a newly completed POS sale document. The paid
/// invoice and assigned customer are resolved on the caller's transaction;
/// inactive assigned customers remain valid immutable receipt witnesses.
pub struct PosReceiptFinanceInput {
    pub company_id: String,
    pub sale_id: String,
    pub invoice_id: String,
    pub party_id: Option<String>,
    pub currency: String,
    pub invoice_date: String,
    pub subtotal_minor: i64,
    pub tax_minor: i64,
    pub total_minor: i64,
}
pub async fn read_pos_receipt_finance(
    c: &mut PgConnection,
    input: &PosReceiptFinanceInput,
) -> Result<Option<serde_json::Value>, Error> {
    use erpx_platform_shared_server::public::FailureKind;
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("POS_FINANCE_TRANSACTION_REQUIRED").into());
    }
    let walkin = format!("pos-walkin-{}", input.company_id);
    let invoice_party = input.party_id.as_deref().unwrap_or(&walkin);
    let valid:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM finance_invoices i JOIN finance_journals j ON j.id=i.journal_id AND j.company_id=i.company_id JOIN finance_parties p ON p.id=i.party_id AND p.company_id=i.company_id WHERE i.id=$1 AND i.company_id=$2 AND i.source_type='pos' AND i.source_id=$3 AND i.status='paid' AND i.outstanding_minor=0 AND i.party_id IS NOT DISTINCT FROM $4 AND i.currency=$5 AND i.invoice_date=$6 AND i.subtotal_minor=$7 AND i.tax_minor=$8 AND i.total_minor=$9 AND j.status='posted' AND COALESCE((SELECT SUM(a.amount_minor) FROM finance_allocations a JOIN finance_payments p ON p.id=a.payment_id WHERE a.invoice_id=i.id AND a.company_id=i.company_id AND p.company_id=i.company_id AND p.kind='receipt' AND p.status='settled' AND p.currency=i.currency),0)>=i.total_minor)").bind(&input.invoice_id).bind(&input.company_id).bind(&input.sale_id).bind(invoice_party).bind(&input.currency).bind(&input.invoice_date).bind(input.subtotal_minor).bind(input.tax_minor).bind(input.total_minor).fetch_one(&mut *c).await?;
    if !valid {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "POS_RECEIPT_FINANCE_REQUIRED",
            "The completed sale's Finance invoice could not be verified.",
        )
        .into());
    }
    let Some(party) = input.party_id.as_deref() else {
        return Ok(None);
    };
    let customer=sqlx::query_scalar("SELECT to_jsonb(r) FROM (SELECT id,company_id,name,phone,notification_email,address_json::text,tax_registration::text FROM finance_parties WHERE id=$1 AND company_id=$2) r").bind(party).bind(&input.company_id).fetch_optional(c).await?;
    customer.map(Some).ok_or_else(|| {
        BusinessError::new(
            FailureKind::Unavailable,
            "POS_RECEIPT_CUSTOMER_REQUIRED",
            "The assigned customer could not be verified for this receipt.",
        )
        .into()
    })
}

/// Net of a posted manual journal on the Stripe clearing account, for
/// `settlement.map_external`. Kind `finance_rd_pos_manual_journal_net`.
/// `SUM(bigint)` is cast to `bigint` for sqlx (see `read_pos_day_finance`).
/// `None` means no such posted manual journal line exists.
pub async fn read_pos_manual_journal_net(
    c: &mut PgConnection,
    company: &str,
    journal_id: &str,
    currency: &str,
    stripe_account: &str,
) -> Result<Option<i64>, Error> {
    if !c.is_in_transaction()
        || company.is_empty()
        || journal_id.is_empty()
        || journal_id.chars().count() > 200
        || currency.is_empty()
        || currency.chars().count() > 200
        || stripe_account.is_empty()
        || stripe_account.chars().count() > 200
    {
        return Err(PersistenceError::new("POS_FINANCE_SOURCE_INVALID").into());
    }
    let row: Option<(String, Option<i64>)> = sqlx::query_as(
        "SELECT j.id,SUM(l.debit_minor-l.credit_minor)::bigint net \
         FROM finance_journals j JOIN finance_journal_lines l ON l.journal_id=j.id \
         WHERE j.id=$1 AND j.company_id=$2 AND j.currency=$3 AND j.status='posted' \
         AND j.source_type='manual' AND l.account_id=$4 GROUP BY j.id",
    )
    .bind(journal_id)
    .bind(company)
    .bind(currency)
    .bind(stripe_account)
    .fetch_optional(c)
    .await?;
    Ok(row.and_then(|(_, net)| net))
}

/// Debit-minus-credit net of one journal on one account, for POS
/// settlement bank-evidence checks. Kind `finance_rd_pos_journal_line_net`;
/// `COALESCE` yields `0` when the journal has no line on that account.
pub async fn read_pos_journal_line_net(
    c: &mut PgConnection,
    journal_id: &str,
    account_id: &str,
) -> Result<i64, Error> {
    if !c.is_in_transaction()
        || journal_id.is_empty()
        || journal_id.chars().count() > 200
        || account_id.is_empty()
        || account_id.chars().count() > 200
    {
        return Err(PersistenceError::new("POS_FINANCE_SOURCE_INVALID").into());
    }
    Ok(sqlx::query_scalar(
        "SELECT COALESCE(SUM(debit_minor-credit_minor),0)::bigint net \
         FROM finance_journal_lines WHERE journal_id=$1 AND account_id=$2",
    )
    .bind(journal_id)
    .bind(account_id)
    .fetch_one(c)
    .await?)
}

/// Whether any bank-match target claims a line of this journal, for
/// `settlement.match`. Kind `finance_rd_pos_bank_match_target_line`.
pub async fn pos_bank_match_target_exists(
    c: &mut PgConnection,
    journal_id: &str,
) -> Result<bool, Error> {
    if !c.is_in_transaction() || journal_id.is_empty() || journal_id.chars().count() > 200 {
        return Err(PersistenceError::new("POS_FINANCE_SOURCE_INVALID").into());
    }
    Ok(sqlx::query_scalar::<_, String>(
        "SELECT claim.journal_line_id FROM finance_bank_match_targets claim \
         JOIN finance_journal_lines line ON line.id=claim.journal_line_id \
         WHERE line.journal_id=$1",
    )
    .bind(journal_id)
    .fetch_optional(c)
    .await?
    .is_some())
}

/// Match the imported bank transaction to a paid POS payout settlement.
/// Owner-write kind `pos_bank_match_payout`; settlement id binds first.
pub async fn match_pos_bank_payout(
    c: &mut PgConnection,
    bank_transaction_id: &str,
    settlement_id: &str,
) -> Result<(), Error> {
    if !c.is_in_transaction()
        || bank_transaction_id.is_empty()
        || bank_transaction_id.chars().count() > 200
        || settlement_id.is_empty()
        || settlement_id.chars().count() > 200
    {
        return Err(PersistenceError::new("POS_FINANCE_SOURCE_INVALID").into());
    }
    let rows = sqlx::query(
        "UPDATE finance_bank_transactions \
         SET match_status='matched',matched_type='pos_payout',matched_id=$1,version=version+1 \
         WHERE id=$2",
    )
    .bind(settlement_id)
    .bind(bank_transaction_id)
    .execute(c)
    .await?;
    if rows.rows_affected() != 1 {
        return Err(BusinessError::new(
            erpx_platform_shared_server::public::FailureKind::Conflict,
            "POS_BANK_EVIDENCE_MISMATCH",
            "The imported bank transaction changed before verification.",
        )
        .into());
    }
    Ok(())
}
