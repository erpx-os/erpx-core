use super::postgres_journal::PgJournalStore;
use super::postgres_journal_facts::{
    PgJournalPreparation, PgManualJournalCreateSources, embedded_currency_rules,
};
use super::sales_invoice_create::{SalesInvoiceCommandActor, authority_json, fingerprint, receipt};
use crate::application::journal::{
    FinanceActor, JournalAuthority, JournalDraft, JournalStatus, prepare_journal,
};
use crate::application::receivable_post::{
    ReceivableAccountFacts, ReceivablePostAmounts, receivable_credit_allowed,
    receivable_debit_allowed, receivable_post_lines, receivable_tax_allowed,
    require_receivable_poster, validate_receivable_post_amounts, validate_receivable_post_request,
};
use crate::domain::{
    company_money::FinanceCollation,
    journal::{JournalError, JournalLineInput, convert_at_fx},
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, Clock, CommandKey, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection, Row};
use std::future::Future;

type Error = PgTransactionError<BusinessError>;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReceivablePostInput {
    pub period_id: String,
    pub entry_date: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_version: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fx_rate: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[cfg_attr(feature = "contracts", derive(ts_rs::TS, utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct ReceivablePostResult {
    pub id: String,
    pub status: String,
    pub journal_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReceivablePostSourceFacts {
    pub source_type: String,
    pub source_id: String,
    pub source_version: i64,
    pub status: String,
    pub invoice_id: Option<String>,
    pub posted: bool,
}

pub trait PgReceivablePostSource: Send {
    fn load(
        &mut self,
        c: &mut PgConnection,
        company_id: &str,
        source_type: &str,
        source_id: &str,
    ) -> impl Future<Output = Result<Option<ReceivablePostSourceFacts>, Error>> + Send;
}

struct UnmountedReceivablePostSource;

impl PgReceivablePostSource for UnmountedReceivablePostSource {
    async fn load(
        &mut self,
        _c: &mut PgConnection,
        _company_id: &str,
        _source_type: &str,
        _source_id: &str,
    ) -> Result<Option<ReceivablePostSourceFacts>, Error> {
        Err(invalid(
            "RECEIVABLE_POST_SOURCE_UNSUPPORTED",
            "This receivable source is unavailable in this assembly.",
        ))
    }
}

struct Account {
    id: String,
    chart_id: String,
    category: String,
    status: String,
    control_kind: String,
}

impl Account {
    fn facts(&self) -> ReceivableAccountFacts<'_> {
        ReceivableAccountFacts {
            status: &self.status,
            category: &self.category,
            control_kind: &self.control_kind,
        }
    }
}

struct Invoice {
    id: String,
    kind: String,
    status: String,
    version: i64,
    source_type: Option<String>,
    source_id: Option<String>,
    source_version: Option<i64>,
    invoice_number: String,
    invoice_date: String,
    currency: String,
    subtotal_minor: i64,
    tax_minor: i64,
    total_minor: i64,
    outstanding_minor: i64,
    debit_account_id: String,
    credit_account_id: String,
    tax_account_id: Option<String>,
    line_revision: i64,
    created_by: String,
}

fn invalid(code: &'static str, message: &'static str) -> Error {
    BusinessError::invalid(code, message).into()
}

fn conflict(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Conflict, code, message).into()
}

fn not_postable() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "INVOICE_NOT_FOUND",
        "A postable receivable draft was not found.",
    )
    .into()
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_RECEIVABLE_POST_UNAVAILABLE",
        "The receivable invoice could not be posted.",
    )
    .into()
}

fn minor_decimal(value: i64) -> String {
    format!("{}.{:02}", value / 100, value % 100)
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

pub async fn lock_receivable_post_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    super::field_service_invoice_read::lock_service_invoice_sources(c).await?;
    Ok(())
}

fn company_actor(actor: &SalesInvoiceCommandActor) -> Result<(), Error> {
    if actor.company_id.is_empty()
        || actor.user_id.is_empty()
        || actor.assignment_id.is_empty()
        || actor.branch_id.is_some()
        || actor.department_id.is_some()
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "COMPANY_SCOPE_REQUIRED",
            "Use a Company Finance assignment to post a receivable invoice.",
        )
        .into());
    }
    Ok(())
}

async fn account(
    c: &mut PgConnection,
    company: &str,
    chart: &str,
    currency: &str,
    id: &str,
) -> Result<Account, Error> {
    let row = sqlx::query(
        "SELECT id,chart_id,category,status,COALESCE(control_kind,'none') control_kind \
         FROM finance_accounts WHERE company_id=$1 AND chart_id=$2 AND currency=$3 AND id=$4 FOR SHARE",
    )
    .bind(company)
    .bind(chart)
    .bind(currency)
    .bind(id)
    .fetch_optional(&mut *c)
    .await?
    .ok_or_else(|| {
        invalid(
            "RECEIVABLE_ACCOUNTS_INVALID",
            "Use active receivable, revenue and output tax accounts on one Company ledger.",
        )
    })?;
    Ok(Account {
        id: row.try_get("id")?,
        chart_id: row.try_get("chart_id")?,
        category: row.try_get("category")?,
        status: row.try_get("status")?,
        control_kind: row.try_get("control_kind")?,
    })
}

async fn chart_for_debit(
    c: &mut PgConnection,
    company: &str,
    debit_account_id: &str,
) -> Result<String, Error> {
    let chart_id: String =
        sqlx::query_scalar("SELECT chart_id FROM finance_accounts WHERE company_id=$1 AND id=$2")
            .bind(company)
            .bind(debit_account_id)
            .fetch_optional(&mut *c)
            .await?
            .ok_or_else(|| {
                invalid(
                    "RECEIVABLE_ACCOUNTS_INVALID",
                    "Use active receivable, revenue and output tax accounts on one Company ledger.",
                )
            })?;
    let chart_status: Option<String> = sqlx::query_scalar(
        "SELECT status FROM finance_charts WHERE id=$1 AND company_id=$2 FOR SHARE",
    )
    .bind(&chart_id)
    .bind(company)
    .fetch_optional(&mut *c)
    .await?;
    if chart_status.as_deref() != Some("active") {
        return Err(invalid(
            "RECEIVABLE_ACCOUNTS_INVALID",
            "Use active receivable, revenue and output tax accounts on one Company ledger.",
        ));
    }
    Ok(chart_id)
}

async fn existing_invoice(
    c: &mut PgConnection,
    company: &str,
    id: &str,
) -> Result<Option<Invoice>, Error> {
    let row = sqlx::query(
        "SELECT id,kind,status,version,source_type,source_id,source_version,invoice_number,\
         invoice_date,currency,subtotal_minor,tax_minor,total_minor,outstanding_minor,\
         debit_account_id,credit_account_id,tax_account_id,line_revision,created_by \
         FROM finance_invoices WHERE id=$1 AND company_id=$2 FOR UPDATE",
    )
    .bind(id)
    .bind(company)
    .fetch_optional(&mut *c)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    Ok(Some(Invoice {
        id: row.try_get("id")?,
        kind: row.try_get("kind")?,
        status: row.try_get("status")?,
        version: row.try_get("version")?,
        source_type: row.try_get("source_type")?,
        source_id: row.try_get("source_id")?,
        source_version: row.try_get("source_version")?,
        invoice_number: row.try_get("invoice_number")?,
        invoice_date: row.try_get("invoice_date")?,
        currency: row.try_get("currency")?,
        subtotal_minor: row.try_get("subtotal_minor")?,
        tax_minor: row.try_get("tax_minor")?,
        total_minor: row.try_get("total_minor")?,
        outstanding_minor: row.try_get("outstanding_minor")?,
        debit_account_id: row.try_get("debit_account_id")?,
        credit_account_id: row.try_get("credit_account_id")?,
        tax_account_id: row.try_get("tax_account_id")?,
        line_revision: row.try_get("line_revision")?,
        created_by: row.try_get("created_by")?,
    }))
}

async fn posting_lines(
    c: &mut PgConnection,
    actor: &SalesInvoiceCommandActor,
    invoice: &Invoice,
) -> Result<(String, Vec<JournalLineInput>), Error> {
    let amounts = ReceivablePostAmounts {
        subtotal_minor: invoice.subtotal_minor,
        tax_minor: invoice.tax_minor,
        total_minor: invoice.total_minor,
        outstanding_minor: invoice.outstanding_minor,
    };
    invoice.subtotal_minor.checked_add(invoice.tax_minor).ok_or_else(super::invoice_post_revision::changed)?;
    validate_receivable_post_amounts(&amounts).map_err(Error::from)?;
    let chart = chart_for_debit(c, &actor.company_id, &invoice.debit_account_id).await?;
    let debit = account(
        c,
        &actor.company_id,
        &chart,
        &invoice.currency,
        &invoice.debit_account_id,
    )
    .await?;
    let credit = account(
        c,
        &actor.company_id,
        &chart,
        &invoice.currency,
        &invoice.credit_account_id,
    )
    .await?;
    let tax = match invoice.tax_account_id.as_deref() {
        Some(id) => Some(
            account(c, &actor.company_id, &chart, &invoice.currency, id).await?,
        ),
        None => None,
    };
    if !receivable_debit_allowed(&debit.facts())
        || !receivable_credit_allowed(&credit.facts())
        || tax.as_ref().is_some_and(|value| {
            !receivable_tax_allowed(&value.facts())
                || value.id == debit.id
                || value.id == credit.id
        })
        || debit.id == credit.id
    {
        return Err(invalid(
            "RECEIVABLE_ACCOUNTS_INVALID",
            "Use active receivable, revenue and output tax accounts on one Company ledger.",
        ));
    }
    if invoice.source_type.as_deref() == Some("standalone") {
        let revision = super::invoice_post_revision::locked_revision(
            c, &actor.company_id, &invoice.id, invoice.line_revision, false,
        )
        .await?;
        for (id, is_tax) in revision.accounts {
            let value = account(c, &actor.company_id, &chart, &invoice.currency, &id).await?;
            let allowed = if is_tax {
                receivable_tax_allowed(&value.facts())
            } else {
                receivable_credit_allowed(&value.facts())
            };
            if !allowed {
                return Err(super::invoice_post_revision::changed());
            }
        }
        return Ok((chart, revision.lines));
    }
    let integer_lines = receivable_post_lines(
        &debit.id,
        &credit.id,
        tax.as_ref().map(|value| value.id.as_str()),
        &amounts,
    )
    .map_err(Error::from)?;
    let description = Some(format!("Invoice {}", invoice.invoice_number));
    let lines = integer_lines
        .into_iter()
        .map(|(account_id, debit_minor, credit_minor)| JournalLineInput {
            account_id,
            description: description.clone(),
            debit: minor_decimal(debit_minor),
            credit: minor_decimal(credit_minor),
            dimensions: None,
        })
        .collect();
    Ok((chart, lines))
}

fn journal_error(error: PgTransactionError<JournalError>) -> Error {
    match error {
        PgTransactionError::Persistence(error) => PgTransactionError::Persistence(error),
        PgTransactionError::Business(error) => BusinessError::new(
            error.kind,
            error.code,
            "The receivable journal could not be posted.",
        )
        .into(),
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn post_receivable_invoice<A, C>(
    c: &mut PgConnection,
    actor: &SalesInvoiceCommandActor,
    journal_actor: &FinanceActor,
    command: &CommandKey,
    id: &str,
    same_person_as_creator: bool,
    input: &ReceivablePostInput,
    clock: &C,
    authority: &mut A,
) -> Result<ReceivablePostResult, Error>
where
    A: JournalAuthority<Error = PgTransactionError<JournalError>> + Send,
    C: Clock + Sync,
{
    post_receivable_invoice_with_source(
        c,
        actor,
        journal_actor,
        command,
        id,
        same_person_as_creator,
        input,
        clock,
        authority,
        &mut UnmountedReceivablePostSource,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn post_receivable_invoice_with_source<A, C, S>(
    c: &mut PgConnection,
    actor: &SalesInvoiceCommandActor,
    journal_actor: &FinanceActor,
    command: &CommandKey,
    id: &str,
    same_person_as_creator: bool,
    input: &ReceivablePostInput,
    clock: &C,
    authority: &mut A,
    source: &mut S,
) -> Result<ReceivablePostResult, Error>
where
    A: JournalAuthority<Error = PgTransactionError<JournalError>> + Send,
    C: Clock + Sync,
    S: PgReceivablePostSource,
{
    serializable(c).await?;
    company_actor(actor)?;
    if journal_actor.user_id.as_str() != actor.user_id
        || journal_actor.company_id.as_str() != actor.company_id
        || journal_actor.assignment_id.as_str() != actor.assignment_id
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "FINANCE_CURRENT_AUTHORITY_REQUIRED",
            "Choose the current Finance approver.",
        )
        .into());
    }
    validate_receivable_post_request(
        &input.period_id,
        &input.entry_date,
        input.expected_version,
        input.fx_rate.as_deref(),
    )
    .map_err(Error::from)?;
    let input_json = serde_json::to_string(input).map_err(|_| unavailable())?;
    let request_hash = fingerprint(actor, "finance.invoice.post", id, &input_json);
    let authority_evidence = authority_json(actor);
    let saved = sqlx::query(
        "SELECT request_hash,result_json FROM command_receipts WHERE command_id=$1 FOR UPDATE",
    )
    .bind(command.as_str())
    .fetch_optional(&mut *c)
    .await?;
    if let Some(row) = saved {
        let saved_hash: String = row.try_get("request_hash")?;
        if saved_hash != request_hash {
            return Err(conflict(
                "IDEMPOTENCY_CONFLICT",
                "This command key belongs to a different request.",
            ));
        }
        let raw: Option<String> = row.try_get("result_json")?;
        return raw
            .and_then(|value| serde_json::from_str::<ReceivablePostResult>(&value).ok())
            .ok_or_else(unavailable);
    }
    let invoice = existing_invoice(c, &actor.company_id, id)
        .await?
        .ok_or_else(not_postable)?;
    let source_type = invoice
        .source_type
        .as_deref()
        .filter(|value| matches!(*value, "standalone" | "commerce_fulfillment"))
        .ok_or_else(not_postable)?;
    if invoice.kind != "receivable" {
        return Err(not_postable());
    }
    if source_type != "standalone" {
        let source_id = invoice
            .source_id
            .as_deref()
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                conflict(
                    "RECEIVABLE_POST_SOURCE_REQUIRED",
                    "The receivable invoice has no current owner source.",
                )
            })?;
        let facts = source
            .load(c, &actor.company_id, source_type, source_id)
            .await?
            .ok_or_else(|| {
                conflict(
                    "RECEIVABLE_POST_SOURCE_CHANGED",
                    "The receivable invoice source is no longer current.",
                )
            })?;
        if facts.source_type != source_type
            || facts.source_id != source_id
            || facts.invoice_id.as_deref() != Some(id)
            || facts.source_version < 1
            || invoice.source_version != Some(facts.source_version)
            || facts.status != "sales"
            || !facts.posted
        {
            return Err(conflict(
                "RECEIVABLE_POST_SOURCE_CHANGED",
                "The receivable invoice source is no longer current.",
            ));
        }
    }
    if invoice.status != "draft" {
        return Err(not_postable());
    }
    require_receivable_poster(
        same_person_as_creator || invoice.created_by == journal_actor.user_id.as_str(),
        input.expected_version,
        invoice.version,
    )
    .map_err(Error::from)?;
    let (chart, lines) = posting_lines(c, actor, &invoice).await?;
    let draft = JournalDraft {
        chart_id: chart.clone(),
        period_id: input.period_id.trim().into(),
        entry_date: input.entry_date.clone(),
        currency: invoice.currency.clone(),
        fx_rate: input.fx_rate.clone(),
        is_opening: false,
        memo: format!("Invoice {}", invoice.invoice_number),
        source_type: "invoice".into(),
        source_id: Some(id.into()),
        lines,
    };
    let sources = PgManualJournalCreateSources::capture(c, journal_actor, &draft)
        .await
        .map_err(journal_error)?;
    let rules = embedded_currency_rules().map_err(|_| unavailable())?;
    let collation = FinanceCollation::english().map_err(|_| unavailable())?;
    let mut ports =
        PgJournalPreparation::new(c, journal_actor, authority, clock, &rules, &collation)
            .map_err(journal_error)?;
    let plan = prepare_journal(
        &mut ports,
        journal_actor,
        &draft,
        command,
        JournalStatus::Posted,
    )
    .await
    .map_err(journal_error)?;
    sources.require_current(c).await.map_err(journal_error)?;
    if plan.actor() != journal_actor
        || !matches!(plan.result().status, JournalStatus::Posted)
        || plan.draft().source_type != "invoice"
        || plan.draft().source_id.as_deref() != Some(id)
        || plan.draft().is_opening
        || plan.draft().currency != invoice.currency
        || plan.draft().lines != draft.lines
    {
        return Err(conflict(
            "INVOICE_SOURCE_CHANGED",
            "The receivable invoice changed. Refresh it before posting.",
        ));
    }
    let base_total = convert_at_fx(invoice.total_minor, plan.fx()).map_err(|error| {
        BusinessError::new(
            error.kind,
            error.code,
            "The receivable journal could not be posted.",
        )
    })?;
    let before: Value = sqlx::query_scalar(
        "SELECT to_jsonb(i) FROM finance_invoices i WHERE company_id=$1 AND id=$2",
    )
    .bind(&actor.company_id)
    .bind(id)
    .fetch_one(&mut *c)
    .await?;
    let mut expected = before.clone();
    let map = expected.as_object_mut().ok_or_else(unavailable)?;
    for (key, value) in [
        ("status", json!("posted")),
        ("journal_id", json!(plan.journal_id())),
        ("fx_rate_micros", json!(plan.fx())),
        ("base_total_minor", json!(base_total)),
        ("base_outstanding_minor", json!(base_total)),
        ("approved_by", json!(journal_actor.user_id.as_str())),
        ("posted_at", json!(plan.now().get())),
        ("version", json!(invoice.version + 1)),
        ("updated_at", json!(plan.now().get())),
    ] {
        map.insert(key.into(), value);
    }
    PgJournalStore::new(
        journal_actor.holding_id.clone(),
        journal_actor.company_id.clone(),
        c,
    )
    .persist(&plan)
    .await
    .map_err(journal_error)?;
    let changed = sqlx::query(
        "UPDATE finance_invoices SET status='posted',journal_id=$3,fx_rate_micros=$4,\
         base_total_minor=$5,base_outstanding_minor=$5,approved_by=$6,posted_at=$7,\
         version=version+1,updated_at=$7 \
         WHERE company_id=$1 AND id=$2 AND kind='receivable' AND status='draft' AND version=$8 \
         AND to_jsonb(finance_invoices)=$9",
    )
    .bind(&actor.company_id)
    .bind(id)
    .bind(plan.journal_id())
    .bind(plan.fx())
    .bind(base_total)
    .bind(journal_actor.user_id.as_str())
    .bind(plan.now().get())
    .bind(invoice.version)
    .bind(&before)
    .execute(&mut *c)
    .await?;
    if changed.rows_affected() != 1 {
        return Err(conflict(
            "INVOICE_SOURCE_CHANGED",
            "The receivable invoice changed. Refresh it before posting.",
        ));
    }
    let actual: Value = sqlx::query_scalar(
        "SELECT to_jsonb(i) FROM finance_invoices i WHERE company_id=$1 AND id=$2",
    )
    .bind(&actor.company_id)
    .bind(id)
    .fetch_one(&mut *c)
    .await?;
    if actual != expected {
        return Err(conflict(
            "INVOICE_SOURCE_CHANGED",
            "The receivable invoice changed. Refresh it before posting.",
        ));
    }
    let money = sqlx::query(
        "INSERT INTO money_transaction_snapshots(company_id,source_type,source_id,amount_kind,\
         transaction_date,currency,currency_scale,amount_units,usd_units,fx_rate_id,\
         used_latest_fallback,captured_at,carried_source_type,carried_source_id,carried_amount_kind) \
         SELECT s.company_id,'finance_invoice',$2,'total',$3::date,s.currency,s.currency_scale,\
         s.amount_units,s.usd_units,s.fx_rate_id,s.used_latest_fallback,$4,s.source_type,\
         s.source_id,s.amount_kind \
         FROM money_transaction_snapshots s \
         WHERE s.company_id=$1 AND s.source_type='finance_invoice' AND s.source_id=$2 \
         AND s.amount_kind=$5 AND s.amount_units=$6::numeric",
    )
    .bind(&actor.company_id)
    .bind(id)
    .bind(&invoice.invoice_date)
    .bind(plan.now().get())
    .bind(format!("draft:v{}", invoice.line_revision))
    .bind(invoice.total_minor.to_string())
    .execute(&mut *c)
    .await?;
    let mut affected = money.rows_affected();
    if affected == 0 && invoice.source_type.as_deref() == Some("commerce_fulfillment") {
        affected = sqlx::query(
            "INSERT INTO money_transaction_snapshots(company_id,source_type,source_id,amount_kind,\
             transaction_date,currency,currency_scale,amount_units,usd_units,fx_rate_id,\
             used_latest_fallback,captured_at,carried_source_type,carried_source_id,carried_amount_kind) \
             SELECT s.company_id,'finance_invoice',$2,'total',$3::date,s.currency,s.currency_scale,\
             s.amount_units,s.usd_units,s.fx_rate_id,s.used_latest_fallback,$4,s.source_type,\
             s.source_id,s.amount_kind \
             FROM money_transaction_snapshots s \
             WHERE s.company_id=$1 AND s.source_type='commerce_invoice_source' AND s.source_id=$2 \
             AND s.amount_kind='total' AND s.amount_units=$5::numeric AND s.currency=$6 \
             AND s.transaction_date=$3::date",
        )
        .bind(&actor.company_id)
        .bind(id)
        .bind(&invoice.invoice_date)
        .bind(plan.now().get())
        .bind(invoice.total_minor.to_string())
        .bind(&invoice.currency)
        .execute(&mut *c)
        .await?
        .rows_affected();
    }
    if affected != 1 {
        return Err(conflict(
            "MONEY_SOURCE_REQUIRED",
            "Retain the receivable invoice's draft Money evidence before posting it.",
        ));
    }
    let result = ReceivablePostResult {
        id: id.into(),
        status: "posted".into(),
        journal_id: plan.journal_id().into(),
    };
    receipt(
        c,
        actor,
        &authority_evidence,
        command.as_str(),
        "finance.invoice.post",
        &request_hash,
        id,
        &serde_json::to_value(&result).map_err(|_| unavailable())?,
        invoice.version + 1,
        plan.now().get(),
    )
    .await?;
    Ok(result)
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use crate::application::receivable_post::receivable_settle_ready;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use erpx_platform_shared_server::public::{CompanyId, HoldingId, TimestampMillis, UserId};
    use sqlx::Connection;

    struct FixedClock(TimestampMillis);

    impl Clock for FixedClock {
        fn now(&self) -> TimestampMillis {
            self.0
        }
    }

    struct AllowJournal;

    impl JournalAuthority for AllowJournal {
        type Error = PgTransactionError<JournalError>;
        async fn authorize(
            &mut self,
            _: &FinanceActor,
            _: &JournalDraft,
        ) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    struct StubSource(Option<ReceivablePostSourceFacts>);

    impl PgReceivablePostSource for StubSource {
        async fn load(
            &mut self,
            _c: &mut PgConnection,
            _company_id: &str,
            _source_type: &str,
            _source_id: &str,
        ) -> Result<Option<ReceivablePostSourceFacts>, Error> {
            Ok(self.0.clone())
        }
    }

    fn actors(user: &str) -> (SalesInvoiceCommandActor, FinanceActor) {
        let assignment = format!("assignment-{user}");
        (
            SalesInvoiceCommandActor {
                user_id: user.into(),
                assignment_id: assignment.clone(),
                role: "custom_finance_review".into(),
                session_id: format!("session-{user}"),
                revision: 7,
                assignment_version: 3,
                company_id: "company".into(),
                branch_id: None,
                department_id: None,
                scope_kind: "holding".into(),
                scope_node_id: "company".into(),
                iam_json: "{}".into(),
            },
            FinanceActor {
                user_id: UserId::new(user).unwrap(),
                holding_id: HoldingId::new("h001").unwrap(),
                company_id: CompanyId::new("company").unwrap(),
                assignment_id: erpx_platform_shared_server::public::AssignmentId::new(assignment)
                    .unwrap(),
            },
        )
    }

    fn input(expected_version: Option<i64>) -> ReceivablePostInput {
        ReceivablePostInput {
            period_id: "period".into(),
            entry_date: "2026-01-10".into(),
            expected_version,
            fx_rate: None,
        }
    }

    fn business<T: std::fmt::Debug>(result: Result<T, Error>, code: &str) {
        match result {
            Err(PgTransactionError::Business(error)) => assert_eq!(error.code, code),
            other => panic!("expected {code}, got {other:?}"),
        }
    }

    async fn attempt(
        pool: &DatabasePool,
        user: &str,
        key: &str,
        id: &str,
        same_person: bool,
        input: &ReceivablePostInput,
    ) -> Result<ReceivablePostResult, Error> {
        let (actor, journal_actor) = actors(user);
        let clock = FixedClock(TimestampMillis::new(1_768_000_000_000));
        let mut connection = pool.raw().acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .unwrap();
        let result = post_receivable_invoice(
            &mut tx,
            &actor,
            &journal_actor,
            &CommandKey::new(key).unwrap(),
            id,
            same_person,
            input,
            &clock,
            &mut AllowJournal,
        )
        .await;
        match result {
            Ok(value) => {
                tx.commit().await.unwrap();
                Ok(value)
            }
            Err(error) => {
                let _ = tx.rollback().await;
                Err(error)
            }
        }
    }

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(&root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO finance_charts(id,company_id,name,base_currency,status,created_by,created_at,updated_at) VALUES('chart-ar','company','Main chart','THB','active','system',0,0);\
             INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) VALUES('period','company','January','2026-01-01','2026-01-31',0);\
             INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,currency,is_control,control_kind,status,version,created_at,updated_at) VALUES\
             ('acct-ar','company','chart-ar','1100','Trade receivables','asset','THB',1,'receivable','active',1,0,0),\
             ('acct-rev','company','chart-ar','4000','Service revenue','revenue','THB',0,'none','active',1,0,0),\
             ('acct-vat-out','company','chart-ar','2150','Output VAT','liability','THB',0,'none','active',1,0,0);\
             INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,version,created_at,updated_at) VALUES('party-cust','company','customer','C-AR-1','Customer One','THB','active',1,0,0);\
             INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at) VALUES('rate-ar','company','THB','2026-01-01',35,'fixture-a',1);\
             INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,tax_minor,total_minor,outstanding_minor,debit_account_id,credit_account_id,tax_account_id,source_type,source_id,source_version,status,version,line_revision,line_mode,created_by,created_at,updated_at) VALUES\
             ('inv-ar-draft','company','party-cust','receivable','INV-AR-1','2026-01-02','2026-02-01','THB',25000,1750,26750,26750,'acct-ar','acct-rev','acct-vat-out','standalone',NULL,NULL,'draft',1,1,'native_lines','creator-user',0,0),\
             ('inv-ar-field','company','party-cust','receivable','INV-AR-2','2026-01-02','2026-02-01','THB',10000,0,10000,10000,'acct-ar','acct-rev',NULL,'field_service','order-9',1,'draft',1,1,'whole_document','creator-user',0,0),\
             ('inv-pay-draft','company','party-cust','payable','BILL-AR-1','2026-01-02','2026-02-01','THB',25000,1750,26750,26750,'acct-rev','acct-ar','acct-vat-out','standalone',NULL,NULL,'draft',1,1,'native_lines','creator-user',0,0),\
             ('inv-ar-commerce','company','party-cust','receivable','INV-AR-3','2026-01-02','2026-02-01','THB',25000,1750,26750,26750,'acct-ar','acct-rev','acct-vat-out','commerce_fulfillment','ful-1',3,'draft',1,1,'whole_document','creator-user',0,0),\
             ('inv-ar-commerce2','company','party-cust','receivable','INV-AR-4','2026-01-02','2026-02-01','THB',25000,1750,26750,26750,'acct-ar','acct-rev','acct-vat-out','commerce_fulfillment','ful-2',3,'draft',1,1,'whole_document','creator-user',0,0);\
             INSERT INTO finance_invoice_line_versions(id,company_id,invoice_id,source_version,ordinal,description,quantity_millis,unit_price_minor,tax_bps,subtotal_minor,tax_minor,total_minor,currency,account_id,tax_account_id,source_snapshot_json,origin_kind,created_by,created_at) VALUES\
             ('inv-ar-draft:v1:0','company','inv-ar-draft',1,0,'Service',1000,25000,700,25000,1750,26750,'THB','acct-rev','acct-vat-out','{\"companyId\":\"company\",\"party\":{\"id\":\"party-cust\",\"version\":1},\"netAccount\":{\"id\":\"acct-rev\",\"version\":1},\"taxAccount\":{\"id\":\"acct-vat-out\",\"version\":1},\"controlAccount\":{\"id\":\"acct-ar\",\"version\":1}}','native_line','creator-user',0);\
             INSERT INTO money_transaction_snapshots(company_id,source_type,source_id,amount_kind,transaction_date,currency,currency_scale,amount_units,usd_units,captured_at) VALUES\
             ('company','finance_invoice','inv-ar-draft','draft:v1','2026-01-02','THB',2,26750,26750,0),\
             ('company','commerce_invoice_source','inv-ar-commerce','total','2026-01-02','THB',2,26750,26750,0);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn concurrent_receivable_posts_commit_one_journal_and_one_receipt() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        async fn post(
            mut tx: sqlx::Transaction<'_, sqlx::Postgres>,
            key: &str,
        ) -> Result<ReceivablePostResult, Error> {
            let (actor, journal_actor) = actors("poster-user");
            let clock = FixedClock(TimestampMillis::new(1_768_000_000_000));
            let outcome = post_receivable_invoice(
                &mut tx,
                &actor,
                &journal_actor,
                &CommandKey::new(key).unwrap(),
                "inv-ar-draft",
                false,
                &input(Some(1)),
                &clock,
                &mut AllowJournal,
            )
            .await;
            match outcome {
                Ok(value) => {
                    tx.commit().await?;
                    Ok(value)
                }
                Err(error) => {
                    tx.rollback().await.unwrap();
                    Err(error)
                }
            }
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut first = pool.raw().begin().await.unwrap();
            let mut second = pool.raw().begin().await.unwrap();
            for tx in [&mut first, &mut second] {
                sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
                    .execute(&mut **tx)
                    .await
                    .unwrap();
                lock_receivable_post_sources(&mut **tx).await.unwrap();
                let version: i64 = sqlx::query_scalar(
                        "SELECT version FROM finance_invoices WHERE id='inv-ar-draft' AND company_id='company' AND status='draft'",
                    )
                    .fetch_one(&mut **tx)
                    .await
                    .unwrap();
                assert_eq!(version, 1);
            }
            let keys = ["ar-post-concurrent-a", "ar-post-concurrent-b"];
            let outcomes = tokio::join!(post(first, keys[0]), post(second, keys[1]));
            let (winner, posted, rejected) = match outcomes {
                (Ok(posted), Err(error)) => (0, posted, error),
                (Err(error), Ok(posted)) => (1, posted, error),
                _ => panic!("expected one committed invoice and one rejected contender"),
            };
            assert!(
                matches!(rejected, PgTransactionError::Persistence(ref error) if error.retryable()),
                "{rejected:?}"
            );
            let replay = attempt(
                &pool,
                "poster-user",
                keys[winner],
                "inv-ar-draft",
                false,
                &input(Some(1)),
            )
            .await
            .unwrap();
            assert_eq!(replay, posted);
            business(
                attempt(
                    &pool,
                    "poster-user",
                    keys[1 - winner],
                    "inv-ar-draft",
                    false,
                    &input(Some(1)),
                )
                .await,
                "INVOICE_NOT_FOUND",
            );
            let row: (i64, String, i64, i64, i64, i64) = sqlx::query_as(
                    "SELECT i.version,i.journal_id,
                     (SELECT COUNT(*) FROM finance_journals j WHERE j.company_id=i.company_id AND j.source_type='invoice' AND j.source_id=i.id),
                     (SELECT COUNT(*) FROM command_receipts WHERE command_id IN ($1,$2)),
                     (SELECT SUM(debit_minor)::bigint FROM finance_journal_lines WHERE journal_id=i.journal_id),
                     (SELECT SUM(credit_minor)::bigint FROM finance_journal_lines WHERE journal_id=i.journal_id)
                     FROM finance_invoices i WHERE i.id='inv-ar-draft' AND i.company_id='company' AND i.status='posted'"
                )
                .bind(keys[0])
                .bind(keys[1])
                .fetch_one(pool.raw())
                .await
                .unwrap();
            assert_eq!(row, (2, posted.journal_id, 1, 1, 26750, 26750));
        }).await;
    }

    #[tokio::test]
    async fn receivable_post_draft_to_posted_guards_and_settle_ready_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            assert!(!receivable_settle_ready("draft"));

            business(
                attempt(&pool, "poster-user", "ar-post-same-0001", "inv-ar-draft", true, &input(Some(1))).await,
                "INDEPENDENT_APPROVER_REQUIRED",
            );
            business(
                attempt(&pool, "creator-user", "ar-post-creator-01", "inv-ar-draft", false, &input(Some(1))).await,
                "INDEPENDENT_APPROVER_REQUIRED",
            );
            business(
                attempt(&pool, "poster-user", "ar-post-version-001", "inv-ar-draft", false, &input(Some(9))).await,
                "VERSION_CONFLICT",
            );
            business(
                attempt(&pool, "poster-user", "ar-post-payable-001", "inv-pay-draft", false, &input(Some(1))).await,
                "INVOICE_NOT_FOUND",
            );
            business(
                attempt(&pool, "poster-user", "ar-post-field-0001", "inv-ar-field", false, &input(Some(1))).await,
                "INVOICE_NOT_FOUND",
            );
            business(
                attempt(&pool, "poster-user", "ar-post-missing-001", "inv-ar-missing", false, &input(Some(1))).await,
                "INVOICE_NOT_FOUND",
            );

            sqlx::query("UPDATE finance_accounts SET version=2 WHERE id='acct-rev' AND company_id='company'")
                .execute(pool.raw()).await.unwrap();
            business(
                attempt(&pool, "poster-user", "ar-post-success-01", "inv-ar-draft", false, &input(Some(1))).await,
                "INVOICE_LINES_CHANGED",
            );
            sqlx::query("UPDATE finance_accounts SET version=1 WHERE id='acct-rev' AND company_id='company'")
                .execute(pool.raw()).await.unwrap();

            let posted = attempt(&pool, "poster-user", "ar-post-success-01", "inv-ar-draft", false, &input(Some(1)))
                .await
                .unwrap();
            assert_eq!(posted.id, "inv-ar-draft");
            assert_eq!(posted.status, "posted");
            assert!(!posted.journal_id.is_empty());

            let row = sqlx::query(
                "SELECT status,version,journal_id,approved_by,base_total_minor FROM finance_invoices WHERE id='inv-ar-draft' AND company_id='company'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(row.try_get::<String, _>("status").unwrap(), "posted");
            assert_eq!(row.try_get::<i64, _>("version").unwrap(), 2);
            assert_eq!(row.try_get::<String, _>("journal_id").unwrap(), posted.journal_id);
            assert_eq!(row.try_get::<String, _>("approved_by").unwrap(), "poster-user");
            assert_eq!(row.try_get::<i64, _>("base_total_minor").unwrap(), 26_750);
            assert!(receivable_settle_ready("posted"));

            let journal = sqlx::query(
                "SELECT source_type,source_id,status FROM finance_journals WHERE id=$1 AND company_id='company'",
            )
            .bind(&posted.journal_id)
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(journal.try_get::<String, _>("source_type").unwrap(), "invoice");
            assert_eq!(journal.try_get::<String, _>("source_id").unwrap(), "inv-ar-draft");
            assert_eq!(journal.try_get::<String, _>("status").unwrap(), "posted");

            let lines: Vec<(String, i64, i64)> = sqlx::query_as(
                "SELECT account_id,debit_minor,credit_minor FROM finance_journal_lines WHERE journal_id=$1 ORDER BY debit_minor DESC,credit_minor DESC",
            )
            .bind(&posted.journal_id)
            .fetch_all(pool.raw())
            .await
            .unwrap();
            assert_eq!(
                lines,
                vec![
                    ("acct-ar".to_owned(), 26_750, 0),
                    ("acct-rev".to_owned(), 0, 25_000),
                    ("acct-vat-out".to_owned(), 0, 1_750),
                ]
            );

            let money_total: i64 = sqlx::query_scalar(
                "SELECT COUNT(*) FROM money_transaction_snapshots WHERE company_id='company' AND source_type='finance_invoice' AND source_id='inv-ar-draft' AND amount_kind='total'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(money_total, 1);

            let replay = attempt(&pool, "poster-user", "ar-post-success-01", "inv-ar-draft", false, &input(Some(1)))
                .await
                .unwrap();
            assert_eq!(replay, posted);
            let version_after_replay: i64 = sqlx::query_scalar(
                "SELECT version FROM finance_invoices WHERE id='inv-ar-draft'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(version_after_replay, 2);

            business(
                attempt(&pool, "poster-user", "ar-post-again-000001", "inv-ar-draft", false, &input(Some(2))).await,
                "INVOICE_NOT_FOUND",
            );
            business(
                attempt(&pool, "poster-user", "ar-post-success-01", "inv-ar-draft", false, &input(Some(2))).await,
                "IDEMPOTENCY_CONFLICT",
            );
            business(
                attempt(&pool, "other-user", "ar-post-success-01", "inv-ar-draft", false, &input(Some(1))).await,
                "IDEMPOTENCY_CONFLICT",
            );
            business(
                attempt(&pool, "poster-user", "ar-post-success-01", "inv-ar-commerce", false, &input(Some(1))).await,
                "IDEMPOTENCY_CONFLICT",
            );
        })
        .await;
    }

    #[tokio::test]
    async fn receivable_post_commerce_source_witness_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let (actor, journal_actor) = actors("poster-user");
            let clock = FixedClock(TimestampMillis::new(1_768_000_000_000));

            async fn with_source(
                pool: &DatabasePool,
                actor: &SalesInvoiceCommandActor,
                journal_actor: &FinanceActor,
                clock: &FixedClock,
                key: &str,
                id: &str,
                facts: Option<ReceivablePostSourceFacts>,
            ) -> Result<ReceivablePostResult, Error> {
                let mut connection = pool.raw().acquire().await.unwrap();
                let mut tx = connection.begin().await.unwrap();
                sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
                    .execute(&mut *tx)
                    .await
                    .unwrap();
                let result = post_receivable_invoice_with_source(
                    &mut tx,
                    actor,
                    journal_actor,
                    &CommandKey::new(key).unwrap(),
                    id,
                    false,
                    &input(Some(1)),
                    clock,
                    &mut AllowJournal,
                    &mut StubSource(facts),
                )
                .await;
                match result {
                    Ok(value) => {
                        tx.commit().await.unwrap();
                        Ok(value)
                    }
                    Err(error) => {
                        let _ = tx.rollback().await;
                        Err(error)
                    }
                }
            }

            business(
                with_source(&pool, &actor, &journal_actor, &clock, "ar-comm-none-00001", "inv-ar-commerce", None).await,
                "RECEIVABLE_POST_SOURCE_CHANGED",
            );
            let stale = ReceivablePostSourceFacts {
                source_type: "commerce_fulfillment".into(),
                source_id: "ful-1".into(),
                source_version: 2,
                status: "sales".into(),
                invoice_id: Some("inv-ar-commerce".into()),
                posted: true,
            };
            business(
                with_source(&pool, &actor, &journal_actor, &clock, "ar-comm-stale-0001", "inv-ar-commerce", Some(stale)).await,
                "RECEIVABLE_POST_SOURCE_CHANGED",
            );
            let current = ReceivablePostSourceFacts {
                source_version: 3,
                ..ReceivablePostSourceFacts {
                    source_type: "commerce_fulfillment".into(),
                    source_id: "ful-1".into(),
                    source_version: 3,
                    status: "sales".into(),
                    invoice_id: Some("inv-ar-commerce".into()),
                    posted: true,
                }
            };
            let wrong_kind = ReceivablePostSourceFacts {
                status: "purchase".into(),
                ..current.clone()
            };
            business(
                with_source(&pool, &actor, &journal_actor, &clock, "ar-comm-kind-00001", "inv-ar-commerce", Some(wrong_kind)).await,
                "RECEIVABLE_POST_SOURCE_CHANGED",
            );
            let missing = ReceivablePostSourceFacts {
                source_id: "ful-2".into(),
                invoice_id: Some("inv-ar-commerce2".into()),
                ..current.clone()
            };
            business(
                with_source(&pool, &actor, &journal_actor, &clock, "ar-comm-money-0001", "inv-ar-commerce2", Some(missing)).await,
                "MONEY_SOURCE_REQUIRED",
            );
            let posted = with_source(&pool, &actor, &journal_actor, &clock, "ar-comm-post-00001", "inv-ar-commerce", Some(current))
                .await
                .unwrap();
            assert_eq!(posted.status, "posted");
            let status: String = sqlx::query_scalar(
                "SELECT status FROM finance_invoices WHERE id='inv-ar-commerce'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(status, "posted");
            assert!(receivable_settle_ready(&status));
        })
        .await;
    }
}




