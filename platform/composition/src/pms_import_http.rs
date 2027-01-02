//! Composition for the native PMS cutover-import command HTTP route.
//!
//! Account session, current IAM/assignment authority and the serializable
//! Holding unit are resolved here; the owner crate owns the SQL and the command
//! planner. No SQL and no PMS business rules live in this module.
//!
//! Two ingress shapes reach this backend. The direct
//! `.../pms/import-command` route carries server-adapter write facts and is
//! unchanged. The semantic `.../pms/imports` route carries the retained
//! browser `{action, input}` body: this module translates it to the direct
//! facts (deriving the preview batch id and simulating for the preview
//! report), enforces the retained per-action permissions, binds the
//! Finance opening-facts port into `verify_opening` for approve/applied and
//! binds the Finance money-capture producers for applied — the two
//! composition binds the owner crate deliberately leaves to composition.
//! Every composition read/write runs on the command repository's own
//! connection inside the one serializable unit, so a failed bind gate
//! rolls the whole command back exactly like the retained TypeScript flow.
use crate::business_http::BusinessScopeSlugs;
use erpx_collaboration_server::public::notification_statement::{
    NotificationStatementInput, finance_pms_party_statement, finance_pms_payment_statement,
};
use erpx_finance_server::public::money_snapshot::{
    MoneySnapshotInput, lock_money_snapshot_sources,
};
use erpx_finance_server::public::pms_entry_money::{
    FinancePmsEntryMoneyRepository, PgFinancePmsEntryMoney, PmsEntryFunding as FinanceEntryFunding,
    PmsEntryMoneyInput as FinanceEntryMoneyInput,
};
use erpx_finance_server::public::pms_import_opening::{
    FinancePmsImportOpeningFactsRepository,
    PgFinancePmsImportOpeningFacts,
};
use erpx_finance_server::public::pms_money_capture::{
    FinancePmsMoneyCaptureRepository, PgFinancePmsMoneyCapture,
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::parse_inbound_account_request,
    effective_authority::{
        HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    work_context::HoldingWorkspaceRequest,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use erpx_pms_server::public::import_opening::{
    OpeningReceivable, PmsImportOpeningFactsRepository, PmsImportOpeningFuture, VerifyOpeningInput,
    verify_opening,
};
use erpx_pms_server::public::import_simulate::{
    JiffLocalDeadline, OwnedDefinition, SimulateInput, SimulateOutput, parse_import_definition,
    simulate_import,
};
use erpx_pms_server::public::money_capture::plan_simulated_money_capture;
use erpx_pms_server::public::pms_import::{
    PartyWrite, PaymentWrite, PgPmsImportCommand, PmsImportActor, PmsImportCommandFuture,
    PmsImportCommandKind, PmsImportCommandRepository, PmsImportFinanceOpeningPort,
    PmsImportHttpBackend, PmsImportHttpFuture, PmsImportHttpResponse, PmsImportHttpTarget, applied,
    approve, balance, derive_batch_id, document, native_command_id, preview, property,
};
use serde_json::Value;
use sqlx::PgConnection;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PMS_IMPORT_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_IMPORT_UNAVAILABLE",
        "The native PMS import service is unavailable.",
    )
}

fn context_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "WORK_CONTEXT_CHANGED",
        "Your selected work context changed. Review the current workspace and role.",
    )
}

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn invalid_import() -> BusinessError {
    BusinessError::invalid(
        "PMS_IMPORT_WRITE_INVALID",
        "Review the cutover-import write details.",
    )
}

fn import_conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn import_idempotency_conflict() -> BusinessError {
    import_conflict(
        "IDEMPOTENCY_CONFLICT",
        "This command was already used for a different write. Start a new action.",
    )
}

/// Clock adapter for the Finance capture producers, which take their clock
/// by value while the PMS service holds it in an `Arc` (the same shape the
/// booking composition bind uses).
struct CaptureClock<C>(Arc<C>);

impl<C: Clock> Clock for CaptureClock<C> {
    fn now(&self) -> TimestampMillis {
        self.0.now()
    }
}

/// PMS opening-facts port adapted onto the Finance-owned PG facts on the
/// import unit's own connection. The Finance adapter executes only the
/// registered Finance lock/read statements; this adapter mints no
/// authority and issues no SQL of its own.
struct FinanceOpeningFacts<'c> {
    inner: PgFinancePmsImportOpeningFacts<'c>,
}

impl PmsImportOpeningFactsRepository for FinanceOpeningFacts<'_> {
    type Error = BusinessError;

    fn customer_active_thb<'a>(
        &'a mut self,
        party_id: &'a str,
        company_id: &'a str,
    ) -> PmsImportOpeningFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            self.inner
                .customer_active_thb(party_id, company_id)
                .await
                .map_err(business)
        })
    }

    fn opening_journal_posted<'a>(
        &'a mut self,
        journal_id: &'a str,
        company_id: &'a str,
        chart_id: &'a str,
        business_date: &'a str,
    ) -> PmsImportOpeningFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            self.inner
                .opening_journal_posted(journal_id, company_id, chart_id, business_date)
                .await
                .map_err(business)
        })
    }

    fn opening_invoice_matches<'a>(
        &'a mut self,
        invoice_id: &'a str,
        company_id: &'a str,
        journal_id: &'a str,
        due_minor: i64,
        receivable_account_id: &'a str,
        party_id: &'a str,
    ) -> PmsImportOpeningFuture<'a, bool, Self::Error> {
        Box::pin(async move {
            self.inner
                .opening_invoice_matches(
                    invoice_id,
                    company_id,
                    journal_id,
                    due_minor,
                    receivable_account_id,
                    party_id,
                )
                .await
                .map_err(business)
        })
    }

    fn receivable_schedule_count<'a>(
        &'a mut self,
        company_id: &'a str,
        journal_id: &'a str,
    ) -> PmsImportOpeningFuture<'a, i64, Self::Error> {
        Box::pin(async move {
            self.inner
                .receivable_schedule_count(company_id, journal_id)
                .await
                .map_err(business)
        })
    }

    fn account_balance<'a>(
        &'a mut self,
        journal_id: &'a str,
        account_id: &'a str,
    ) -> PmsImportOpeningFuture<'a, i64, Self::Error> {
        Box::pin(async move {
            self.inner
                .account_balance(journal_id, account_id)
                .await
                .map_err(business)
        })
    }
}

struct FinanceOpeningPort;

fn party_values(command: &PartyWrite<'_>) -> Vec<Value> {
    vec![
        Value::String(command.party_id.to_owned()),
        Value::String(command.company_id.to_owned()),
        Value::String(command.code.to_owned()),
        Value::String(command.name.to_owned()),
        Value::Number(command.now.into()),
        Value::Number(command.now2.into()),
    ]
}

fn payment_values(command: &PaymentWrite<'_>) -> Vec<Value> {
    vec![
        Value::String(command.payment_id.to_owned()),
        Value::String(command.company_id.to_owned()),
        Value::String(command.party_id.to_owned()),
        Value::String(command.payment_number.to_owned()),
        Value::String(command.cutover_date.to_owned()),
        Value::Number(command.total.into()),
        match command.journal_id {
            Some(journal_id) => Value::String(journal_id.to_owned()),
            None => Value::Null,
        },
        Value::String(command.created_by.to_owned()),
        Value::String(command.approved_by.to_owned()),
        Value::Number(command.now.into()),
        Value::Number(command.now2.into()),
    ]
}

fn opening_input(
    company_id: &str,
    now: i64,
    values: Vec<Value>,
) -> Result<NotificationStatementInput, Error> {
    Ok(NotificationStatementInput {
        company_id: company_id.to_owned(),
        user_id: String::new(),
        record_type: String::new(),
        record_id: String::new(),
        record_version: 0,
        message: String::new(),
        now,
        idempotency_key: String::new(),
        values_json: Some(
            serde_json::to_string(&values).map_err(|_| Error::Business(invalid_import()))?,
        ),
        ..Default::default()
    })
}

fn renumber_opening(sql: &str) -> String {
    let mut rewritten = String::with_capacity(sql.len());
    let mut index = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            rewritten.push('$');
            rewritten.push_str(&index.to_string());
        } else {
            rewritten.push(ch);
        }
    }
    rewritten
}

fn opening_write_error(error: sqlx::Error) -> Error {
    if error
        .as_database_error()
        .and_then(|value| value.code())
        .as_deref()
        == Some("23505")
    {
        Error::Business(import_conflict(
            "CONFLICT",
            "The import record changed, a reference is unavailable, or this value already exists. Refresh and review again.",
        ))
    } else {
        error.into()
    }
}

async fn execute_opening(
    connection: &mut PgConnection,
    sql: &str,
    values: &[Value],
) -> Result<(), Error> {
    let sql = renumber_opening(sql);
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()));
    for value in values {
        query = match value {
            Value::String(text) => query.bind(text.as_str()),
            Value::Number(number) => match number.as_i64() {
                Some(int) => query.bind(int),
                None => return Err(Error::Business(unavailable())),
            },
            Value::Null => query.bind(Option::<String>::None),
            _ => return Err(Error::Business(unavailable())),
        };
    }
    query
        .execute(&mut *connection)
        .await
        .map_err(opening_write_error)?;
    Ok(())
}

impl PmsImportFinanceOpeningPort for FinanceOpeningPort {
    fn ensure_opening_party<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        command: &'a PartyWrite<'a>,
    ) -> PmsImportCommandFuture<'a, (), Error> {
        Box::pin(async move {
            let company = CompanyId::new(command.company_id)
                .map_err(|_| Error::Business(invalid_import()))?;
            let input =
                opening_input(command.company_id, command.now, party_values(command))?;
            let statement =
                finance_pms_party_statement(connection, &company, &input).await?;
            execute_opening(connection, &statement.sql, &statement.values).await
        })
    }

    fn create_opening_payment<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        command: &'a PaymentWrite<'a>,
    ) -> PmsImportCommandFuture<'a, (), Error> {
        Box::pin(async move {
            let company = CompanyId::new(command.company_id)
                .map_err(|_| Error::Business(invalid_import()))?;
            let input = opening_input(
                command.company_id,
                command.now,
                payment_values(command),
            )?;
            let statement =
                finance_pms_payment_statement(connection, &company, &input).await?;
            execute_opening(connection, &statement.sql, &statement.values).await
        })
    }
}

/// The stored batch plus its gated cutover facts, copied out of the
/// repository's opaque fact types so the bind helpers below can sequence
/// the retained gates (cutover, stale/approval, independence, simulation,
/// opening verification) in the retained order before the owner command
/// re-runs them inside the same unit.
struct OpeningContext {
    property_id: String,
    state: String,
    version: i64,
    created_by: String,
    approved_by: Option<String>,
    opening_journal_id: Option<String>,
    cutover_date: String,
    definition: OwnedDefinition,
    cutover: erpx_pms_server::public::property_cutover::CutoverFacts,
}

/// The completed native receipt for `native_key`, if the command already
/// committed under this key. Semantic retries must replay that receipt
/// (the retained TypeScript workflow replay did the same before any
/// gate), never re-run the gates that the committed command has moved
/// past — applied, for example, bumps the property version the cutover
/// gate then rejects as stale.
async fn receipt_result(
    repository: &mut PgPmsImportCommand<'_>,
    native_key: &str,
) -> Result<Option<Value>, Error> {
    repository.lock_command(native_key).await?;
    let receipt = repository.receipt(native_key).await?;
    Ok(receipt.and_then(|receipt| receipt.result))
}

/// Load the batch and run the retained cutover gate, in the owner
/// commands' order (batch load, then gate). A missing batch yields
/// `Ok(None)` so the owner command itself produces its retained
/// not-found error at its retained position.
async fn load_opening_context(
    repository: &mut PgPmsImportCommand<'_>,
    company: &CompanyId,
    id: &str,
) -> Result<Option<OpeningContext>, Error> {
    let Some(batch) = repository.batch(company, id).await? else {
        return Ok(None);
    };
    let definition = parse_import_definition(&batch.definition_json).map_err(Error::Business)?;
    let cutover = repository
        .check_property_cutover(
            company.as_str(),
            &batch.property_id,
            batch.expected_version,
            &batch.cutover_date,
        )
        .await?;
    Ok(Some(OpeningContext {
        property_id: batch.property_id,
        state: batch.state.as_str().to_owned(),
        version: batch.version,
        created_by: batch.created_by,
        approved_by: batch.approved_by,
        opening_journal_id: batch.opening_journal_id,
        cutover_date: batch.cutover_date,
        definition,
        cutover,
    }))
}

/// The party a receivable verifies against: the definition guest's Finance
/// party, falling back to the existing guest account's party in the
/// initial snapshot (the retained simulation keeps that account party
/// when the definition row carries none).
fn receivable_party<'a>(
    guest_key: &str,
    context: &'a OpeningContext,
    initial: &'a [erpx_pms_server::public::room_board::PmsRecord],
) -> Option<&'a str> {
    let guest = context
        .definition
        .guests
        .iter()
        .find(|guest| guest.key == guest_key)?;
    if let Some(party_id) = guest.party_id.as_deref() {
        return Some(party_id);
    }
    let existing_id = guest.existing_id.as_deref()?;
    initial
        .iter()
        .find(|record| {
            record.kind == "guest_account"
                && record.data.get("guestId").and_then(Value::as_str) == Some(existing_id)
        })
        .and_then(|record| record.data.get("partyId").and_then(Value::as_str))
}

struct SimulateVerify<'a> {
    company: &'a CompanyId,
    context: &'a OpeningContext,
    batch_id: &'a str,
    journal_id: Option<&'a str>,
    simulate_user: &'a str,
    now: i64,
    can_approve_message: &'static str,
}

/// Re-simulate the stored definition as the preparer, gate on
/// `canApprove`, then run `verify_opening` on the Finance facts bound to
/// this unit — the retained approve/applied order after the independence
/// or approval gate. Returns the initial snapshot and the simulation
/// output applied's money capture plans over.
async fn simulate_and_verify(
    repository: &mut PgPmsImportCommand<'_>,
    request: SimulateVerify<'_>,
) -> Result<
    (
        Vec<erpx_pms_server::public::room_board::PmsRecord>,
        SimulateOutput,
    ),
    Error,
> {
    let SimulateVerify {
        company,
        context,
        batch_id,
        journal_id,
        simulate_user,
        now,
        can_approve_message,
    } = request;
    static DEADLINE_PORT: JiffLocalDeadline = JiffLocalDeadline;
    let initial = repository.snapshot_records(&context.property_id).await?;
    let borrowed = context.definition.borrowed_rows();
    let output = simulate_import(
        initial.clone(),
        &SimulateInput {
            batch_id,
            cutover_date: &context.cutover_date,
            business_date: &context.cutover.business_date,
            now,
            user_id: simulate_user,
            source: &context.definition.source,
            pricing: context.cutover.pricing,
            booking_policy: context
                .cutover
                .booking
                .as_ref()
                .map(|booking| booking.simulate_facts()),
            deadline_port: &DEADLINE_PORT,
            definition: borrowed.definition(),
        },
    )
    .map_err(|error| Error::Business(error.abort_business_error()))?;
    if !output.report.can_approve {
        return Err(Error::Business(import_conflict(
            "PMS_IMPORT_ERRORS",
            can_approve_message,
        )));
    }
    let guest_party_ids: Vec<Option<&str>> = context
        .definition
        .guests
        .iter()
        .map(|guest| guest.party_id.as_deref())
        .collect();
    let receivables: Vec<OpeningReceivable<'_>> = context
        .definition
        .reservations
        .iter()
        .map(|row| OpeningReceivable {
            invoice_id: row.opening_invoice_id.as_deref(),
            due: row.opening_due,
            party_id: receivable_party(&row.guest_key, context, &initial),
        })
        .collect();
    let input = VerifyOpeningInput {
        company_id: company.as_str(),
        chart_id: context.cutover.chart_id.as_deref(),
        business_date: &context.cutover.business_date,
        journal_id,
        totals: &output.report.totals,
        guest_party_ids: &guest_party_ids,
        receivables: &receivables,
        accounts: &context.cutover.accounts,
    };
    let connection = repository
        .connection()
        .ok_or_else(|| Error::Business(unavailable()))?;
    let mut facts = FinanceOpeningFacts {
        inner: PgFinancePmsImportOpeningFacts::new(connection),
    };
    verify_opening(&input, &mut facts)
        .await
        .map_err(Error::Business)?;
    Ok((initial, output))
}

/// Capture the applied simulation's money evidence on this unit, in the
/// retained persist order's capture phase: lock the Finance money
/// fences, capture the changed-record quotes, then the new-entry legs.
/// The import simulation only ever stamps plain opening entries (no
/// provider/transfer/night/funding/negative legs exist in its output),
/// so any non-plain leg fails closed instead of being silently dropped;
/// the whole unit rolls back either way.
async fn capture_import_money<C: Clock + Send + Sync + 'static>(
    repository: &mut PgPmsImportCommand<'_>,
    clock: &Arc<C>,
    company: &CompanyId,
    context: &OpeningContext,
    initial: &[erpx_pms_server::public::room_board::PmsRecord],
    output: &SimulateOutput,
) -> Result<(), Error> {
    let Some(facts) = context.cutover.money_capture_facts() else {
        return Err(Error::Business(unavailable()));
    };
    let plan =
        plan_simulated_money_capture(initial, output, &facts, &[], &[]).map_err(Error::Business)?;
    for entry in &plan.entries {
        let plain = entry.total_units >= 0
            && entry.funding.is_empty()
            && entry.transfer_original_source_id.is_none()
            && entry.night_candidate_source_id.is_none()
            && entry.kind != "transfer"
            && !entry.source_key.starts_with("night:")
            && !entry.source_key.starts_with("online-payment:")
            && !entry.source_key.starts_with("counter-payment:");
        if !plain {
            return Err(Error::Business(unavailable()));
        }
    }
    if plan.quotes.is_empty() && plan.entries.is_empty() {
        return Ok(());
    }
    let connection = repository
        .connection()
        .ok_or_else(|| Error::Business(unavailable()))?;
    lock_money_snapshot_sources(connection).await?;
    if !plan.quotes.is_empty() {
        let inputs: Vec<MoneySnapshotInput> = plan
            .quotes
            .iter()
            .map(|quote| MoneySnapshotInput {
                source_type: quote.source_type.clone(),
                source_id: quote.source_id.clone(),
                amount_kind: quote.amount_kind.clone(),
                transaction_date: quote.transaction_date.clone(),
                currency: quote.currency.clone(),
                currency_scale: quote.currency_scale,
                amount_units: quote.amount_units,
            })
            .collect();
        PgFinancePmsMoneyCapture::new(&mut *connection, CaptureClock(clock.clone()))
            .capture_money_snapshots(company, &inputs)
            .await?;
    }
    if !plan.entries.is_empty() {
        let inputs: Vec<FinanceEntryMoneyInput> = plan
            .entries
            .iter()
            .map(|entry| FinanceEntryMoneyInput {
                entry_id: entry.entry_id.clone(),
                transaction_date: entry.transaction_date.clone(),
                total_units: entry.total_units,
                source_key: entry.source_key.clone(),
                kind: entry.kind.clone(),
                original_id: entry.original_id.clone(),
                funding: entry
                    .funding
                    .iter()
                    .map(|funding| FinanceEntryFunding {
                        entry_id: funding.entry_id.clone(),
                        amount_units: funding.amount_units,
                    })
                    .collect(),
                provider_payment_offset_units: entry.provider_payment_offset_units,
                transfer_original_source_id: entry.transfer_original_source_id.clone(),
                night_candidate_source_id: entry.night_candidate_source_id.clone(),
                currency: entry.currency.clone(),
                currency_scale: entry.currency_scale,
            })
            .collect();
        PgFinancePmsEntryMoney::new(&mut *connection, CaptureClock(clock.clone()))
            .capture_entry_money(company, &inputs)
            .await?;
    }
    Ok(())
}

/// One bounded strict text field of a semantic decision input, mirroring
/// the retained decision schemas (`id`/`openingJournalId` max 160).
fn semantic_text<'a>(input: &'a Value, field: &str) -> Result<&'a str, BusinessError> {
    match input.get(field) {
        Some(Value::String(value)) if !value.is_empty() && value.len() <= 160 => Ok(value),
        _ => Err(invalid_import()),
    }
}

fn semantic_expected(input: &Value) -> Result<i64, BusinessError> {
    match input.get("expectedVersion") {
        Some(Value::Number(value)) => value
            .as_i64()
            .filter(|version| *version >= 1)
            .ok_or_else(invalid_import),
        _ => Err(invalid_import()),
    }
}

fn assert_semantic_keys(input: &Value, allowed: &[&str]) -> Result<(), BusinessError> {
    let object = input.as_object().ok_or_else(invalid_import)?;
    if object.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(invalid_import());
    }
    Ok(())
}

/// Translate the retained browser approve decision to the direct approve
/// facts. The approver is always the composition-bound actor; the caller
/// user id is never trusted from the body.
fn semantic_approve_facts(
    input: &Value,
    user_id: &str,
    now: i64,
) -> Result<(String, Option<String>, i64, Value), BusinessError> {
    assert_semantic_keys(input, &["id", "expectedVersion", "openingJournalId"])?;
    let id = semantic_text(input, "id")?.to_owned();
    let expected = semantic_expected(input)?;
    let journal = match input.get("openingJournalId") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) if !value.is_empty() && value.len() <= 160 => {
            Some(value.clone())
        }
        _ => return Err(invalid_import()),
    };
    Ok((
        id.clone(),
        journal.clone(),
        expected,
        serde_json::json!({
            "userId": user_id,
            "expectedVersion": expected,
            "openingJournalId": journal,
            "now": now,
            "id": id,
        }),
    ))
}

/// Translate the retained browser apply decision to the direct applied
/// facts.
fn semantic_applied_facts(input: &Value, now: i64) -> Result<(String, i64, Value), BusinessError> {
    assert_semantic_keys(input, &["id", "expectedVersion"])?;
    let id = semantic_text(input, "id")?.to_owned();
    let expected = semantic_expected(input)?;
    Ok((
        id.clone(),
        expected,
        serde_json::json!({"now": now, "expectedVersion": expected, "id": id}),
    ))
}

struct ApprovePrepare<'a> {
    actor: &'a PmsImportActor,
    company: &'a CompanyId,
    key: &'a str,
    id: &'a str,
    expected: Option<i64>,
    journal: Option<&'a str>,
    semantic: bool,
    now: i64,
}

/// Run the approve bind gates in retained order and answer the semantic
/// replay shortcut when this key already committed. `Ok(Some(result))`
/// is the replayed receipt; `Ok(None)` means the owner approve command
/// should run (its own gates re-check everything on this unit).
async fn approve_prepare(
    repository: &mut PgPmsImportCommand<'_>,
    request: ApprovePrepare<'_>,
) -> Result<Option<Value>, Error> {
    let ApprovePrepare {
        actor,
        company,
        key,
        id,
        expected,
        journal,
        semantic,
        now,
    } = request;
    let native_key = native_command_id(key, PmsImportCommandKind::Approve);
    if let Some(result) = receipt_result(repository, &native_key).await? {
        if !semantic {
            return Ok(None);
        }
        let batch = repository.batch(company, id).await?;
        return match batch {
            Some(batch)
                if batch.state.as_str() != "preview"
                    && batch.opening_journal_id.as_deref() == journal =>
            {
                Ok(Some(result))
            }
            _ => Err(Error::Business(import_idempotency_conflict())),
        };
    }
    let Some(context) = load_opening_context(repository, company, id).await? else {
        return Ok(None);
    };
    match expected {
        Some(expected) => {
            if context.version != expected || context.state != "preview" {
                return Err(Error::Business(import_conflict(
                    "PMS_IMPORT_STALE",
                    "Import batch changed. Refresh it.",
                )));
            }
        }
        None if context.state != "preview" => return Ok(None),
        None => {}
    }
    if repository
        .same_person(&actor.user_id, &context.created_by, company.as_str())
        .await?
    {
        return Err(Error::Business(BusinessError::new(
            FailureKind::Forbidden,
            "PMS_IMPORT_INDEPENDENT",
            "Finance approval must be independent of the preparer.",
        )));
    }
    let simulate_user = context.created_by.clone();
    simulate_and_verify(
        repository,
        SimulateVerify {
            company,
            context: &context,
            batch_id: id,
            journal_id: journal,
            simulate_user: &simulate_user,
            now,
            can_approve_message: "Correct all preview errors before approval.",
        },
    )
    .await?;
    Ok(None)
}

/// Run the applied bind gates in retained order (approval gate,
/// re-simulation, opening verification, money capture) and answer the
/// semantic replay shortcut when this key already committed.
#[allow(clippy::too_many_arguments)]
async fn applied_prepare<C: Clock + Send + Sync + 'static>(
    repository: &mut PgPmsImportCommand<'_>,
    actor: &PmsImportActor,
    company: &CompanyId,
    clock: &Arc<C>,
    key: &str,
    id: &str,
    expected: Option<i64>,
    semantic: bool,
    now: i64,
) -> Result<Option<Value>, Error> {
    let native_key = native_command_id(key, PmsImportCommandKind::Applied);
    if let Some(result) = receipt_result(repository, &native_key).await? {
        if !semantic {
            return Ok(None);
        }
        let batch = repository.batch(company, id).await?;
        return match batch {
            Some(batch) if batch.state.as_str() == "applied" => Ok(Some(result)),
            _ => Err(Error::Business(import_idempotency_conflict())),
        };
    }
    let Some(context) = load_opening_context(repository, company, id).await? else {
        return Ok(None);
    };
    let approved = context
        .approved_by
        .as_ref()
        .is_some_and(|value| !value.is_empty());
    match expected {
        Some(expected) => {
            if context.version != expected || context.state != "approved" || !approved {
                return Err(Error::Business(import_conflict(
                    "PMS_IMPORT_APPROVAL",
                    "Finance must approve this unchanged preview before applying it.",
                )));
            }
        }
        None if context.state != "approved" || !approved => return Ok(None),
        None => {}
    }
    let journal = context.opening_journal_id.clone();
    let simulate_user = context.created_by.clone();
    let (initial, output) = simulate_and_verify(
        repository,
        SimulateVerify {
            company,
            context: &context,
            batch_id: id,
            journal_id: journal.as_deref(),
            simulate_user: &simulate_user,
            now,
            can_approve_message: "Preview contains errors.",
        },
    )
    .await?;
    capture_import_money(repository, clock, company, &context, &initial, &output).await?;
    let _ = actor;
    Ok(None)
}

/// Translate the retained browser preview definition to the direct preview
/// facts: derive the batch id from the Company and Idempotency-Key exactly
/// as the retained flow, run the cutover gate and the simulation for the
/// report, then hand the owner preview command the validated report it
/// re-checks and re-simulates before persisting. A committed receipt for
/// this key replays (with definition equivalence) before any gate, as the
/// retained workflow replay did.
async fn preview_semantic(
    repository: &mut PgPmsImportCommand<'_>,
    actor: &PmsImportActor,
    company: &CompanyId,
    key: &str,
    input: &Value,
    now: i64,
) -> Result<Value, Error> {
    let property_id =
        semantic_text(input, "propertyId").map_err(|_| Error::Business(invalid_import()))?;
    let expected = semantic_expected(input).map_err(Error::Business)?;
    let cutover_date =
        semantic_text(input, "cutoverDate").map_err(|_| Error::Business(invalid_import()))?;
    let definition_json =
        serde_json::to_string(input).map_err(|_| Error::Business(invalid_import()))?;
    let definition = parse_import_definition(&definition_json).map_err(Error::Business)?;
    let batch_id = derive_batch_id(company.as_str(), key);
    let native_key = native_command_id(key, PmsImportCommandKind::Preview);
    if let Some(result) = receipt_result(repository, &native_key).await? {
        let batch = repository.batch(company, &batch_id).await?;
        let equivalent = batch.is_some_and(|batch| {
            serde_json::from_str::<Value>(&batch.definition_json)
                .map(|stored| stored == *input)
                .unwrap_or(false)
        });
        if equivalent {
            return Ok(result);
        }
        return Err(Error::Business(import_idempotency_conflict()));
    }
    let facts = repository
        .check_property_cutover(company.as_str(), property_id, expected, cutover_date)
        .await?;
    static DEADLINE_PORT: JiffLocalDeadline = JiffLocalDeadline;
    let initial = repository.snapshot_records(property_id).await?;
    let borrowed = definition.borrowed_rows();
    let output = simulate_import(
        initial,
        &SimulateInput {
            batch_id: &batch_id,
            cutover_date: &definition.cutover_date,
            business_date: &facts.business_date,
            now,
            user_id: &actor.user_id,
            source: &definition.source,
            pricing: facts.pricing,
            booking_policy: facts
                .booking
                .as_ref()
                .map(|booking| booking.simulate_facts()),
            deadline_port: &DEADLINE_PORT,
            definition: borrowed.definition(),
        },
    )
    .map_err(|error| Error::Business(error.abort_business_error()))?;
    let report_json =
        serde_json::to_string(&output.report).map_err(|_| Error::Business(invalid_import()))?;
    let direct = serde_json::json!({
        "batchId": batch_id,
        "companyId": company.as_str(),
        "propertyId": property_id,
        "cutoverDate": cutover_date,
        "expectedVersion": expected,
        "definitionJson": definition_json,
        "reportJson": report_json,
        "userId": actor.user_id,
        "now": now,
        "now2": now,
    });
    preview(actor, &direct, key, repository).await
}

#[derive(Clone, Copy)]
struct PmsImportSources;

impl HoldingWorkSourcePreparation for PmsImportSources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

#[derive(Clone)]
pub struct PmsImportConfiguration {
    holding: HoldingId,
    company: CompanyId,
}

impl PmsImportConfiguration {
    pub fn new(holding: HoldingId, company: CompanyId) -> Self {
        Self { holding, company }
    }
}

pub struct PmsImportCommandRequest<'a, Input> {
    pub host: &'a str,
    pub proof: DeviceProof,
    pub input: Input,
    pub context_user_id: &'a str,
    pub context_assignment_id: &'a str,
    pub key: String,
    pub kind: PmsImportCommandKind,
    pub facts: Value,
    pub semantic: bool,
}

pub struct PmsImportService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: PmsImportConfiguration,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> PmsImportService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: PmsImportConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
        }
    }

    pub fn company(&self) -> &CompanyId {
        &self.configuration.company
    }

    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "pms.read".into(),
            module: Some("pms".into()),
            destination: "pms".into(),
            api: true,
        }
    }

    fn input<Input>(
        &self,
        input: Input,
    ) -> impl FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let company = self.configuration.company.clone();
        move || {
            let mut request = input()?;
            if request.company_id != company {
                return Err(scope());
            }
            request.mutation = false;
            Ok(request)
        }
    }

    pub async fn command<Input>(
        &self,
        request: PmsImportCommandRequest<'_, Input>,
    ) -> Result<PmsImportHttpResponse, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let PmsImportCommandRequest {
            host,
            proof,
            input,
            context_user_id,
            context_assignment_id,
            key,
            kind,
            facts,
            semantic,
        } = request;
        let holding = self.configuration.holding.clone();
        let company = self.configuration.company.clone();
        let clock = self.clock.clone();
        let context_user_id = context_user_id.to_owned();
        let context_assignment_id = context_assignment_id.to_owned();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                self.input(input),
                Self::access(),
                PmsImportSources,
                move |connection, current| {
                    let holding = holding.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let context_user_id = context_user_id.clone();
                    let context_assignment_id = context_assignment_id.clone();
                    let key = key.clone();
                    let facts = facts.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding
                            || current.selection().workspace().company_id != company
                        {
                            return Err(scope().into());
                        }
                        current.require_permission("pms.read")?;
                        // Retained per-action authority, checked before any
                        // replay or write exactly as the TypeScript flow
                        // required it at its application boundary. The
                        // standalone balance/document/property kinds keep
                        // the read gate only: they have no browser or
                        // TypeScript caller.
                        match kind {
                            PmsImportCommandKind::Preview | PmsImportCommandKind::Applied => {
                                current.require_permission("pms.configure")?;
                                current.require_permission("pms.reservations")?;
                            }
                            PmsImportCommandKind::Approve => {
                                current.require_permission("pms.accounting.approve")?;
                                current.require_permission("finance.read")?;
                            }
                            _ => {}
                        }
                        // The router's context headers are selectors, never authority.
                        // Bind them to the fresh session/assignment resolved above.
                        let selected = current.selection();
                        if context_user_id != current.user_id().as_str()
                            || context_assignment_id != selected.assignment().id.as_str()
                        {
                            return Err(context_changed().into());
                        }
                        let now = clock.now().get();
                        let actor = PmsImportActor::new(
                            current.user_id().as_str(),
                            selected.assignment().id.as_str(),
                            selected.workspace().company_id.as_str(),
                            &serde_json::json!({
                                "userId": current.user_id().as_str(),
                                "holdingId": current.holding_id().as_str(),
                                "companyId": selected.workspace().company_id.as_str(),
                                "assignmentId": selected.assignment().id.as_str(),
                                "revision": selected.revision(),
                            })
                            .to_string(),
                        );
                        let mut repository = PgPmsImportCommand::new_with_finance_opening_port(
                            connection,
                            &actor,
                            FinanceOpeningPort,
                        );
                        let data = match kind {
                            PmsImportCommandKind::Preview if semantic => {
                                preview_semantic(
                                    &mut repository,
                                    &actor,
                                    &company,
                                    &key,
                                    &facts,
                                    now,
                                )
                                .await?
                            }
                            PmsImportCommandKind::Preview => {
                                preview(&actor, &facts, &key, &mut repository).await?
                            }
                            PmsImportCommandKind::Approve => {
                                let (id, journal, expected, direct) = if semantic {
                                    let (id, journal, expected, direct) =
                                        semantic_approve_facts(&facts, &actor.user_id, now)
                                            .map_err(Error::Business)?;
                                    (id, journal, Some(expected), direct)
                                } else {
                                    (
                                        facts
                                            .get("id")
                                            .and_then(Value::as_str)
                                            .unwrap_or_default()
                                            .to_owned(),
                                        facts
                                            .get("openingJournalId")
                                            .and_then(Value::as_str)
                                            .map(ToOwned::to_owned),
                                        facts.get("expectedVersion").and_then(Value::as_i64),
                                        facts.clone(),
                                    )
                                };
                                match approve_prepare(
                                    &mut repository,
                                    ApprovePrepare {
                                        actor: &actor,
                                        company: &company,
                                        key: &key,
                                        id: &id,
                                        expected,
                                        journal: journal.as_deref(),
                                        semantic,
                                        now,
                                    },
                                )
                                .await?
                                {
                                    Some(replayed) => replayed,
                                    None => approve(&actor, &direct, &key, &mut repository).await?,
                                }
                            }
                            PmsImportCommandKind::Balance => {
                                balance(&actor, &facts, &key, &mut repository).await?
                            }
                            PmsImportCommandKind::Document => {
                                document(&actor, &facts, &key, &mut repository).await?
                            }
                            PmsImportCommandKind::Property => {
                                property(&actor, &facts, &key, &mut repository).await?
                            }
                            PmsImportCommandKind::Applied => {
                                let (id, expected, direct) = if semantic {
                                    let (id, expected, direct) =
                                        semantic_applied_facts(&facts, now)
                                            .map_err(Error::Business)?;
                                    (id, Some(expected), direct)
                                } else {
                                    (
                                        facts
                                            .get("id")
                                            .and_then(Value::as_str)
                                            .unwrap_or_default()
                                            .to_owned(),
                                        facts.get("expectedVersion").and_then(Value::as_i64),
                                        facts.clone(),
                                    )
                                };
                                match applied_prepare(
                                    &mut repository,
                                    &actor,
                                    &company,
                                    &clock,
                                    &key,
                                    &id,
                                    expected,
                                    semantic,
                                    now,
                                )
                                .await?
                                {
                                    Some(replayed) => replayed,
                                    None => applied(&actor, &direct, &key, &mut repository).await?,
                                }
                            }
                        };
                        drop(repository);
                        Ok(PmsImportHttpResponse {
                            data,
                            context: serde_json::json!({
                                "userId": current.user_id().as_str(),
                                "holdingId": current.holding_id().as_str(),
                                "companyId": selected.workspace().company_id.as_str(),
                            }),
                        })
                    })
                },
            )
            .await
    }
}

pub struct PmsImportBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<PmsImportService<C>>,
}

impl<C: Clock + Send + Sync + 'static> PmsImportBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<PmsImportService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
        }
    }

    fn context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "NOT_FOUND",
                "Not found.",
            ));
        }
        let (branch, department) = self.scopes.slugs(headers)?;
        Ok((
            inbound.into_proof(),
            HoldingWorkspaceRequest {
                company_id: self.service.company().clone(),
                branch_slug: branch,
                department_slug: department,
                expected: None,
                mutation: false,
            },
        ))
    }
}

impl<C: Clock + Send + Sync + 'static> PmsImportHttpBackend for PmsImportBackend<C> {
    fn command<'a>(
        &'a self,
        request: erpx_pms_server::public::pms_import::PmsImportHttpCommandRequest<'a>,
    ) -> PmsImportHttpFuture<'a, PmsImportHttpResponse> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .command(PmsImportCommandRequest {
                    host: request.host,
                    proof,
                    input: move || Ok(selection),
                    context_user_id: &request.context.user_id,
                    context_assignment_id: &request.context.assignment_id,
                    key: request.key.as_str().to_owned(),
                    kind: request.kind,
                    facts: request.facts,
                    semantic: request.semantic,
                })
                .await
                .map_err(business)
        })
    }
}

pub fn pms_import_router(
    host: impl Into<String>,
    holding_slug: impl Into<String>,
    origin: impl Into<String>,
    backend: Arc<dyn PmsImportHttpBackend>,
) -> Result<erpx_platform_runtime_server::public::http_support::Router, BusinessError> {
    erpx_pms_server::public::pms_import::pms_import_router(vec![PmsImportHttpTarget {
        host: host.into(),
        holding_slug: holding_slug.into(),
        origin: origin.into(),
        backend,
    }])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn semantic_approve_translation_binds_actor_and_clock() {
        let (id, journal, expected, direct) = semantic_approve_facts(
            &json!({"id": "batch-1", "expectedVersion": 1, "openingJournalId": "journal-1"}),
            "approver-1",
            42,
        )
        .unwrap();
        assert_eq!(id, "batch-1");
        assert_eq!(journal.as_deref(), Some("journal-1"));
        assert_eq!(expected, 1);
        assert_eq!(
            direct,
            json!({"userId": "approver-1", "expectedVersion": 1, "openingJournalId": "journal-1", "now": 42, "id": "batch-1"})
        );
        // Absent journal stays absent (null in the direct facts, exactly as
        // the retained decision schema defaulted it).
        let (_, journal, _, direct) = semantic_approve_facts(
            &json!({"id": "batch-1", "expectedVersion": 1}),
            "approver-1",
            42,
        )
        .unwrap();
        assert_eq!(journal, None);
        assert_eq!(direct["openingJournalId"], Value::Null);
    }

    #[test]
    fn semantic_decisions_reject_unknown_fields_and_bad_versions() {
        for input in [
            json!({"id": "b", "expectedVersion": 1, "userId": "forged"}),
            json!({"id": "b", "expectedVersion": 0}),
            json!({"id": "b"}),
            json!({"expectedVersion": 1}),
            json!({"id": "b", "expectedVersion": "1"}),
        ] {
            assert!(semantic_approve_facts(&input, "u", 1).is_err(), "{input}");
            assert!(semantic_applied_facts(&input, 1).is_err(), "{input}");
        }
        let (id, expected, direct) =
            semantic_applied_facts(&json!({"id": "b", "expectedVersion": 2}), 7).unwrap();
        assert_eq!((id.as_str(), expected), ("b", 2));
        assert_eq!(direct, json!({"now": 7, "expectedVersion": 2, "id": "b"}));
    }

    #[test]
    fn opening_party_values_keep_finance_bind_order() {
        let values = party_values(&PartyWrite {
            party_id: "party-1",
            company_id: "company-1",
            code: "PMS-guest-1",
            name: "Guest One",
            now: 11,
            now2: 12,
        });
        assert_eq!(
            values,
            vec![
                json!("party-1"),
                json!("company-1"),
                json!("PMS-guest-1"),
                json!("Guest One"),
                json!(11i64),
                json!(12i64)
            ]
        );
        let input = opening_input("company-1", 11, values.clone()).unwrap();
        let round_tripped: Vec<Value> =
            serde_json::from_str(input.values_json.as_deref().unwrap()).unwrap();
        assert_eq!(round_tripped, values);
    }

    #[test]
    fn opening_payment_values_keep_order_and_null_journal() {
        let command = PaymentWrite {
            payment_id: "payment-1",
            company_id: "company-1",
            party_id: "party-1",
            payment_number: "OPENING-entry-1",
            cutover_date: "2026-01-01",
            total: 2500,
            journal_id: Some("journal-1"),
            created_by: "preparer-1",
            approved_by: "approver-1",
            now: 11,
            now2: 12,
        };
        assert_eq!(
            payment_values(&command),
            vec![
                json!("payment-1"),
                json!("company-1"),
                json!("party-1"),
                json!("OPENING-entry-1"),
                json!("2026-01-01"),
                json!(2500i64),
                json!("journal-1"),
                json!("preparer-1"),
                json!("approver-1"),
                json!(11i64),
                json!(12i64)
            ]
        );
        let mut without_journal = command;
        without_journal.journal_id = None;
        assert_eq!(payment_values(&without_journal)[6], Value::Null);
    }

    #[test]
    fn opening_renumber_is_sequential() {
        assert_eq!(renumber_opening("VALUES(?,?,?)"), "VALUES($1,$2,$3)");
        assert_eq!(renumber_opening("VALUES('receipt',?)"), "VALUES('receipt',$1)");
    }
}
