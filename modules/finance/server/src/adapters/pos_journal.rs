//! POS owner journal posting on the Finance unit. POS proves its own register
//! session command authority; this adapter rechecks the exact captured draft
//! and writes the canonical Finance journal inside the same serializable
//! transaction. A caller-supplied journal id is derived from the POS source key
//! so its deferred posting cannot silently change identity.
use crate::application::journal::{
    FinanceActor, JournalAuthority, JournalDraft, JournalStatus, prepare_journal,
};
use crate::domain::journal::{JournalError, JournalLineInput};
use crate::domain::money::units_to_decimal;
use crate::public::{
    FinanceCollation, PgJournalPreparation, PgJournalStore, embedded_currency_rules,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, Clock, CommandKey, FailureKind};
use num_bigint::BigInt;
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};

type Error = PgTransactionError<BusinessError>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosJournalLine {
    pub account_id: String,
    pub debit_minor: i64,
    pub credit_minor: i64,
}

/// Exact POS-owned posting facts. The POS command supplies them from its own
/// retained settings/session read; they are not provider or request authority.
#[derive(Clone, Debug)]
pub struct PosJournalPosting {
    pub journal_id: String,
    pub actor: FinanceActor,
    pub chart_id: String,
    pub currency: String,
    pub business_date: String,
    pub source_key: String,
    pub source_id: String,
    pub branch_id: String,
    pub memo: String,
    pub lines: Vec<PosJournalLine>,
}

struct BoundAuthority {
    actor: FinanceActor,
    draft: JournalDraft,
}

impl JournalAuthority for BoundAuthority {
    type Error = PgTransactionError<JournalError>;

    async fn authorize(
        &mut self,
        actor: &FinanceActor,
        draft: &JournalDraft,
    ) -> Result<(), Self::Error> {
        let lines = draft.lines.len() == self.draft.lines.len()
            && draft.lines.iter().zip(&self.draft.lines).all(|(a, b)| {
                a.account_id == b.account_id
                    && a.debit == b.debit
                    && a.credit == b.credit
                    && a.description == b.description
                    && a.dimensions == b.dimensions
            });
        if actor != &self.actor
            || !lines
            || draft.chart_id != self.draft.chart_id
            || draft.period_id != self.draft.period_id
            || draft.entry_date != self.draft.entry_date
            || draft.currency != self.draft.currency
            || draft.fx_rate != self.draft.fx_rate
            || draft.memo != self.draft.memo
            || draft.source_type != self.draft.source_type
            || draft.source_id != self.draft.source_id
            || draft.is_opening
        {
            return Err(JournalError {
                kind: FailureKind::Forbidden,
                code: "POS_FINANCE_BINDING_REQUIRED",
                message: "Use the currently authorized POS posting.".into(),
            }
            .into());
        }
        Ok(())
    }
}

fn journal_error(error: PgTransactionError<JournalError>) -> Error {
    match error {
        PgTransactionError::Persistence(error) => PgTransactionError::Persistence(error),
        PgTransactionError::Business(error) => BusinessError::new(
            error.kind,
            error.code,
            "The POS Finance posting is unavailable.",
        )
        .into(),
    }
}

fn invalid(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Conflict, code, message).into()
}

/// Post the POS journal on the caller's open Finance transaction. The entry
/// date must fall in an open period; the canonical preparation revalidates the
/// chart, accounts, currency and functional FX evidence. Never commits.
pub async fn post_pos_journal<C: Clock + Sync>(
    c: &mut PgConnection,
    clock: &C,
    posting: &PosJournalPosting,
) -> Result<String, Error> {
    if posting.branch_id.is_empty() || posting.branch_id.chars().count() > 200 {
        return Err(invalid(
            "POS_FINANCE_BRANCH_REQUIRED",
            "The POS source branch is required.",
        ));
    }
    if !c.is_in_transaction() {
        return Err(
            erpx_platform_runtime_server::public::postgres::PersistenceError::new(
                "POS_FINANCE_TRANSACTION_REQUIRED",
            )
            .into(),
        );
    }
    let period_id: Option<String> = sqlx::query_scalar(
        "SELECT id FROM finance_periods WHERE company_id=$1 AND state='open' \
         AND start_date<=$2 AND end_date>=$2 ORDER BY start_date DESC, id LIMIT 1",
    )
    .bind(posting.actor.company_id.as_str())
    .bind(&posting.business_date)
    .fetch_optional(&mut *c)
    .await?;
    let Some(period_id) = period_id else {
        return Err(invalid(
            "POS_PERIOD_CLOSED",
            "An open accounting period is required for this date.",
        ));
    };
    let lines = posting
        .lines
        .iter()
        .map(|line| {
            Ok(JournalLineInput {
                account_id: line.account_id.clone(),
                description: None,
                debit: units_to_decimal(&BigInt::from(line.debit_minor), 2).map_err(|_| {
                    invalid(
                        "POS_FINANCE_LINE_INVALID",
                        "The POS posting amount is invalid.",
                    )
                })?,
                credit: units_to_decimal(&BigInt::from(line.credit_minor), 2).map_err(|_| {
                    invalid(
                        "POS_FINANCE_LINE_INVALID",
                        "The POS posting amount is invalid.",
                    )
                })?,
                dimensions: Some(std::collections::BTreeMap::from([(
                    "branchId".to_owned(),
                    posting.branch_id.clone(),
                )])),
            })
        })
        .collect::<Result<Vec<_>, Error>>()?;
    let draft = JournalDraft {
        chart_id: posting.chart_id.clone(),
        period_id,
        entry_date: posting.business_date.clone(),
        currency: posting.currency.clone(),
        fx_rate: None,
        is_opening: false,
        memo: posting.memo.clone(),
        source_type: "pos".into(),
        source_id: Some(posting.source_id.clone()),
        lines,
    };
    let key = CommandKey::new(posting.source_key.clone()).map_err(|_| {
        invalid(
            "POS_FINANCE_SOURCE_KEY_INVALID",
            "The POS posting source key is invalid.",
        )
    })?;
    let mut authority = BoundAuthority {
        actor: posting.actor.clone(),
        draft: draft.clone(),
    };
    let rules = embedded_currency_rules().map_err(|_| {
        invalid(
            "POS_FINANCE_CURRENCY_UNAVAILABLE",
            "The Finance currency rules are unavailable.",
        )
    })?;
    let collation = FinanceCollation::english().map_err(|_| {
        invalid(
            "POS_FINANCE_COLLATION_UNAVAILABLE",
            "The Finance collation is unavailable.",
        )
    })?;
    let plan = {
        let mut ports =
            PgJournalPreparation::new(c, &posting.actor, &mut authority, clock, &rules, &collation)
                .map_err(journal_error)?;
        prepare_journal(
            &mut ports,
            &posting.actor,
            &draft,
            &key,
            JournalStatus::Posted,
        )
        .await
        .map_err(journal_error)?
    };
    if plan.journal_id() != posting.journal_id {
        return Err(invalid(
            "POS_FINANCE_JOURNAL_ID_CHANGED",
            "The POS journal identity changed before posting.",
        ));
    }
    PgJournalStore::new(
        posting.actor.holding_id.clone(),
        posting.actor.company_id.clone(),
        c,
    )
    .persist(&plan)
    .await
    .map_err(journal_error)?;
    let persisted: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM finance_journals WHERE id=$1 AND company_id=$2 AND status='posted')",
    )
    .bind(plan.journal_id())
    .bind(posting.actor.company_id.as_str())
    .fetch_one(&mut *c)
    .await?;
    if !persisted {
        return Err(invalid(
            "POS_FINANCE_JOURNAL_UNAVAILABLE",
            "The POS journal was not persisted.",
        ));
    }
    Ok(plan.journal_id().to_owned())
}

/// Exact Finance receipt facts supplied by the authorized POS payment command.
#[derive(Clone, Debug)]
pub struct PosReceiptRecord {
    pub finance_payment_id: String,
    pub company_id: String,
    pub party_id: Option<String>,
    pub payment_number: String,
    pub payment_date: String,
    pub currency: String,
    pub amount_minor: i64,
    pub account_id: String,
    pub journal_id: String,
    pub actor_id: String,
    pub now: i64,
}

/// Write the settled receipt row on the caller's open Finance transaction. The
/// journal keeps the deterministic id and is posted separately by
/// `post_pos_journal`; the payment row remains the owner receipt evidence.
pub async fn insert_pos_receipt(
    c: &mut PgConnection,
    receipt: &PosReceiptRecord,
) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(
            erpx_platform_runtime_server::public::postgres::PersistenceError::new(
                "POS_FINANCE_TRANSACTION_REQUIRED",
            )
            .into(),
        );
    }
    if receipt.amount_minor <= 0
        || receipt.company_id.is_empty()
        || receipt.payment_number.is_empty()
        || receipt.journal_id.is_empty()
    {
        return Err(invalid(
            "POS_FINANCE_RECEIPT_INVALID",
            "The POS receipt facts are invalid.",
        ));
    }
    sqlx::query(
        "INSERT INTO finance_payments(id,company_id,party_id,kind,payment_number,payment_date,currency,amount_minor,outstanding_minor,bank_account,status,journal_id,created_by,approved_by,created_at,updated_at) \
         VALUES($1,$2,$3,'receipt',$4,$5,$6,$7,0,$8,'settled',$9,$10,$10,$11,$11)",
    )
    .bind(&receipt.finance_payment_id)
    .bind(&receipt.company_id)
    .bind(&receipt.party_id)
    .bind(&receipt.payment_number)
    .bind(&receipt.payment_date)
    .bind(&receipt.currency)
    .bind(receipt.amount_minor)
    .bind(&receipt.account_id)
    .bind(&receipt.journal_id)
    .bind(&receipt.actor_id)
    .bind(receipt.now)
    .execute(&mut *c)
    .await?;
    Ok(())
}

/// Named POS producer port: menu rows and the separately captured service
/// charge. Finance validates totals and captures its own account/party facts.
#[derive(Clone, Debug)]
pub struct PosInvoiceLineRecord {
    pub source_line_id: String,
    pub description: String,
    pub quantity_milli: i64,
    pub unit_price_minor: i64,
    pub tax_bps: i64,
    pub subtotal_minor: i64,
    pub tax_minor: i64,
    pub account_id: String,
    pub source_snapshot: Value,
}
/// Exact Finance invoice facts supplied by the authorized POS completion.
#[derive(Clone, Debug)]
pub struct PosInvoiceRecord {
    pub lines: Vec<PosInvoiceLineRecord>,
    pub invoice_id: String,
    pub company_id: String,
    pub party_id: Option<String>,
    pub number: String,
    pub invoice_date: String,
    pub currency: String,
    pub subtotal_minor: i64,
    pub tax_minor: i64,
    pub total_minor: i64,
    pub receivable_account_id: String,
    pub revenue_account_id: String,
    pub tax_account_id: String,
    pub journal_id: String,
    pub source_id: String,
    pub actor_id: String,
    pub now: i64,
}

/// Write the paid POS receivable invoice on the caller's open Finance
/// transaction. The deterministic sale journal must already be posted.
pub async fn insert_pos_invoice(
    c: &mut PgConnection,
    invoice: &PosInvoiceRecord,
) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(
            erpx_platform_runtime_server::public::postgres::PersistenceError::new(
                "POS_FINANCE_TRANSACTION_REQUIRED",
            )
            .into(),
        );
    }
    if invoice.subtotal_minor < 0
        || invoice.tax_minor < 0
        || invoice.total_minor < 0
        || invoice.subtotal_minor.checked_add(invoice.tax_minor) != Some(invoice.total_minor)
        || invoice.invoice_id.is_empty()
        || invoice.company_id.is_empty()
        || invoice.journal_id.is_empty()
    {
        return Err(invalid(
            "POS_FINANCE_INVOICE_INVALID",
            "The POS invoice facts are invalid.",
        ));
    }
    const SAFE: i64 = 9_007_199_254_740_991;
    let mut net = 0i128;
    let mut tax = 0i128;
    if invoice.lines.is_empty() || invoice.lines.len() > 201 {
        return Err(invalid(
            "POS_FINANCE_INVOICE_LINES_INVALID",
            "The POS invoice must contain its captured lines.",
        ));
    }
    let mut identities = std::collections::BTreeSet::new();
    for line in &invoice.lines {
        if line.source_line_id.is_empty()
            || !identities.insert(&line.source_line_id)
            || line.description.trim().is_empty()
            || line.description.chars().count() > 2000
            || !(1..=SAFE).contains(&line.quantity_milli)
            || !(0..=SAFE).contains(&line.unit_price_minor)
            || !(0..=10000).contains(&line.tax_bps)
            || !(0..=SAFE).contains(&line.subtotal_minor)
            || !(0..=SAFE).contains(&line.tax_minor)
            || !line.source_snapshot.is_object()
        {
            return Err(invalid(
                "POS_FINANCE_INVOICE_LINES_INVALID",
                "The captured POS invoice lines are invalid.",
            ));
        }
        net += i128::from(line.subtotal_minor);
        tax += i128::from(line.tax_minor);
    }
    if net != i128::from(invoice.subtotal_minor)
        || tax != i128::from(invoice.tax_minor)
        || i128::from(invoice.total_minor) > i128::from(SAFE)
    {
        return Err(invalid(
            "POS_FINANCE_INVOICE_LINES_INVALID",
            "The captured POS invoice lines do not balance.",
        ));
    }
    let party = match invoice
        .party_id
        .as_deref()
        .filter(|value| !value.is_empty())
    {
        Some(party) => party.to_owned(),
        None => {
            let party = format!("pos-walkin-{}", invoice.company_id);
            sqlx::query(
                "INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,created_at,updated_at) \
                 VALUES($1,$2,'customer','POS-WALKIN','POS walk-in customer',$3,'active',$4,$4) \
                 ON CONFLICT(id) DO NOTHING",
            )
            .bind(&party)
            .bind(&invoice.company_id)
            .bind(&invoice.currency)
            .bind(invoice.now)
            .execute(&mut *c)
            .await?;
            party
        }
    };
    sqlx::query(
        "INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,tax_minor,total_minor,outstanding_minor,debit_account_id,credit_account_id,tax_account_id,source_type,source_id,status,journal_id,created_by,approved_by,posted_at,created_at,updated_at) \
         VALUES($1,$2,$3,'receivable',$4,$5,$5,$6,$7,$8,$9,0,$10,$11,$12,'pos',$13,'draft',$14,$15,$15,$16,$16,$16)",
    )
    .bind(&invoice.invoice_id)
    .bind(&invoice.company_id)
    .bind(&party)
    .bind(&invoice.number)
    .bind(&invoice.invoice_date)
    .bind(&invoice.currency)
    .bind(invoice.subtotal_minor)
    .bind(invoice.tax_minor)
    .bind(invoice.total_minor)
    .bind(&invoice.receivable_account_id)
    .bind(&invoice.revenue_account_id)
    .bind(&invoice.tax_account_id)
    .bind(&invoice.source_id)
    .bind(&invoice.journal_id)
    .bind(&invoice.actor_id)
    .bind(invoice.now)
    .execute(&mut *c)
    .await?;
    sqlx::query(
        "UPDATE finance_invoices SET line_mode='native_lines' WHERE id=$1 AND company_id=$2",
    )
    .bind(&invoice.invoice_id)
    .bind(&invoice.company_id)
    .execute(&mut *c)
    .await?;
    let party_value:Value=sqlx::query_scalar("SELECT to_jsonb(r) FROM (SELECT id,code,name,kind,currency,tax_registration,version,status FROM finance_parties WHERE id=$1 AND company_id=$2 AND kind IN ('customer','both')) r").bind(&party).bind(&invoice.company_id).fetch_optional(&mut *c).await?.ok_or_else(||invalid("POS_FINANCE_PARTY_INVALID","The invoice customer must belong to this Company."))?;
    let account_value = async |c: &mut PgConnection, id: &str| -> Result<Value, Error> {
        sqlx::query_scalar("SELECT to_jsonb(r) FROM (SELECT id,chart_id,code,name,category,currency,version,status FROM finance_accounts WHERE id=$1 AND company_id=$2 AND status='active' AND (currency IS NULL OR currency=$3)) r").bind(id).bind(&invoice.company_id).bind(&invoice.currency).fetch_optional(c).await?.ok_or_else(||invalid("POS_FINANCE_ACCOUNT_INVALID","The invoice account must be active in this Company and currency."))
    };
    let control = account_value(&mut *c, &invoice.receivable_account_id).await?;
    let tax_account = account_value(&mut *c, &invoice.tax_account_id).await?;
    for (ordinal, line) in invoice.lines.iter().enumerate() {
        let account = account_value(&mut *c, &line.account_id).await?;
        if account["category"] != "revenue"
            || account["chart_id"] != control["chart_id"]
            || tax_account["chart_id"] != control["chart_id"]
        {
            return Err(invalid(
                "POS_FINANCE_ACCOUNT_INVALID",
                "POS invoice accounts must use the same reviewed chart.",
            ));
        }
        let snapshot = json!({"schema":"finance.invoice.line.v1","companyId":invoice.company_id,"invoiceDate":invoice.invoice_date,"invoiceNumber":invoice.number,"kind":"receivable","taxCode":null,"party":party_value,"netAccount":account,"taxAccount":tax_account,"controlAccount":control,"posSourceId":invoice.source_id,"posLineId":line.source_line_id,"posSource":line.source_snapshot});
        let native = line.unit_price_minor > 0;
        sqlx::query("INSERT INTO finance_invoice_line_versions(id,company_id,invoice_id,source_version,ordinal,description,quantity_millis,unit_price_minor,tax_bps,subtotal_minor,tax_minor,total_minor,currency,account_id,tax_account_id,source_snapshot_json,origin_kind,created_by,created_at) VALUES($1,$2,$3,1,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18)")
            .bind(format!("{}:v1:{ordinal}",invoice.invoice_id)).bind(&invoice.company_id).bind(&invoice.invoice_id).bind(i32::try_from(ordinal).map_err(|_|invalid("POS_FINANCE_INVOICE_LINES_INVALID","Too many invoice lines."))?).bind(&line.description).bind(line.quantity_milli).bind(if native{Some(line.unit_price_minor)}else{None}).bind(i32::try_from(line.tax_bps).map_err(|_|invalid("POS_FINANCE_INVOICE_LINES_INVALID","Invalid invoice tax."))?).bind(line.subtotal_minor).bind(line.tax_minor).bind(line.subtotal_minor+line.tax_minor).bind(&invoice.currency).bind(&line.account_id).bind(&invoice.tax_account_id).bind(snapshot.to_string()).bind(if native{"native_line"}else{"whole_document"}).bind(&invoice.actor_id).bind(invoice.now).execute(&mut *c).await?;
    }
    sqlx::query("UPDATE finance_invoices SET status='paid' WHERE id=$1 AND company_id=$2 AND status='draft'").bind(&invoice.invoice_id).bind(&invoice.company_id).execute(&mut *c).await?;
    Ok(())
}

/// Write the settled refund payment row on the caller's open Finance
/// transaction. The refund journal must already be posted.
pub async fn insert_pos_refund_payment(
    c: &mut PgConnection,
    receipt: &PosReceiptRecord,
) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(
            erpx_platform_runtime_server::public::postgres::PersistenceError::new(
                "POS_FINANCE_TRANSACTION_REQUIRED",
            )
            .into(),
        );
    }
    if receipt.amount_minor <= 0
        || receipt.company_id.is_empty()
        || receipt.payment_number.is_empty()
        || receipt.journal_id.is_empty()
    {
        return Err(invalid(
            "POS_FINANCE_REFUND_INVALID",
            "The POS refund payment facts are invalid.",
        ));
    }
    sqlx::query(
        "INSERT INTO finance_payments(id,company_id,party_id,kind,payment_number,payment_date,currency,amount_minor,outstanding_minor,bank_account,status,journal_id,created_by,approved_by,created_at,updated_at) \
         VALUES($1,$2,$3,'refund',$4,$5,$6,$7,0,$8,'settled',$9,$10,$10,$11,$11)",
    )
    .bind(&receipt.finance_payment_id)
    .bind(&receipt.company_id)
    .bind(&receipt.party_id)
    .bind(&receipt.payment_number)
    .bind(&receipt.payment_date)
    .bind(&receipt.currency)
    .bind(receipt.amount_minor)
    .bind(&receipt.account_id)
    .bind(&receipt.journal_id)
    .bind(&receipt.actor_id)
    .bind(receipt.now)
    .execute(&mut *c)
    .await?;
    Ok(())
}
