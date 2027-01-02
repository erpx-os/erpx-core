//! Native PMS cutover-import write use cases.
//!
//! The owner adapter receives one caller-owned serializable Holding transaction
//! and fresh Account/IAM authority. This layer owns command ordering: typed
//! input validation, exact idempotency replay, optimistic batch transitions and
//! the command receipt/audit/outbox ledger written in the caller's transaction.
//! It never opens another transaction and writes no other owner's rows.
use crate::domain::import_simulate::{
    ImportDefinition, PricingConfig, SimulateInput, SimulateOutput, find_record,
    opening_document_id, opening_payment_id, parse_import_definition, simulate_import,
};
use crate::domain::pms_import::{
    AppliedInput, ApproveInput, BalanceInput, BatchState, DocumentInput, ImportPocket,
    PmsImportCommandKind, PmsImportInput, PreviewInput, PropertyInput, invalid, native_command_id,
    plan_batch_transition,
};
use crate::domain::property_cutover::CutoverFacts;
use crate::domain::room_board::PmsRecord;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::future::Future;
use std::pin::Pin;

pub type PmsImportCommandFuture<'a, T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub struct StoredImportReceipt {
    pub request_hash: String,
    pub result: Option<Value>,
}

/// One command receipt, audit event and outbox event written in the same
/// caller-owned transaction as the import row change.
#[derive(Clone, Debug)]
pub struct ImportLedgerEntry<'a> {
    pub key: &'a str,
    pub operation: &'a str,
    pub record_type: &'a str,
    pub record_id: &'a str,
    pub version: i64,
    pub request_hash: &'a str,
    pub result: &'a Value,
    pub state: &'a str,
    pub now: i64,
}

#[derive(Clone, Debug)]
pub struct PmsImportActor {
    pub user_id: String,
    pub assignment_id: String,
    pub company_id: String,
    pub authority_json: String,
}

impl PmsImportActor {
    pub fn new(user_id: &str, assignment_id: &str, company_id: &str, authority_json: &str) -> Self {
        Self {
            user_id: user_id.to_owned(),
            assignment_id: assignment_id.to_owned(),
            company_id: company_id.to_owned(),
            authority_json: authority_json.to_owned(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct PreviewWrite<'a> {
    pub batch_id: &'a str,
    pub company_id: &'a str,
    pub property_id: &'a str,
    pub cutover_date: &'a str,
    pub expected_version: i64,
    pub definition_json: &'a str,
    pub report_json: &'a str,
    pub user_id: &'a str,
    pub now: i64,
    pub now2: i64,
}

#[derive(Clone, Copy, Debug)]
pub struct ApproveWrite<'a> {
    pub user_id: &'a str,
    pub opening_journal_id: Option<&'a str>,
    pub now: i64,
    pub id: &'a str,
    pub version: i64,
}

#[derive(Clone, Copy, Debug)]
pub struct BalanceWrite<'a> {
    pub id: &'a str,
    pub source_key: &'a str,
    pub property_id: &'a str,
    pub guest_account_id: &'a str,
    pub entry_id: &'a str,
    pub pocket: ImportPocket,
    pub total: i64,
    pub payment_id: Option<&'a str>,
    pub invoice_id: Option<&'a str>,
}

#[derive(Clone, Copy, Debug)]
pub struct DocumentWrite<'a> {
    pub id: &'a str,
    pub property_id: &'a str,
    pub guest_account_id: &'a str,
    pub finance_id: Option<&'a str>,
    pub snapshot_json: &'a str,
    pub now: i64,
}

#[derive(Clone, Copy, Debug)]
pub struct PropertyWrite<'a> {
    pub now: i64,
    pub property_id: &'a str,
}

#[derive(Clone, Copy, Debug)]
pub struct AppliedWrite<'a> {
    pub now: i64,
    pub id: &'a str,
    pub version: i64,
}

/// One Finance customer-party write for an applied link
/// (`tx.party`, `application/import.ts:366`): the guest's Finance party,
/// created as an active THB customer. `code` is the retained `fact2`
/// (`PMS-<guestId>`); `now`/`now2` are the retained `now`/`now2` pair, both
/// the apply instant.
#[derive(Clone, Copy, Debug)]
pub struct PartyWrite<'a> {
    pub party_id: &'a str,
    pub company_id: &'a str,
    pub code: &'a str,
    pub name: &'a str,
    pub now: i64,
    pub now2: i64,
}

/// One Finance opening receipt payment for a non-due opening entry
/// (`tx.payment`, `application/import.ts:370`): a settled THB receipt whose
/// number is the retained `fact3` (`OPENING-<entryId>`), booked against the
/// batch's opening journal by the preparer and approved by the Finance
/// approver.
#[derive(Clone, Copy, Debug)]
pub struct PaymentWrite<'a> {
    pub payment_id: &'a str,
    pub company_id: &'a str,
    pub party_id: &'a str,
    pub payment_number: &'a str,
    pub cutover_date: &'a str,
    pub total: i64,
    pub journal_id: Option<&'a str>,
    pub created_by: &'a str,
    pub approved_by: &'a str,
    pub now: i64,
    pub now2: i64,
}

/// The simulated-record delta one apply persists (`tx.persist`,
/// `application/import.ts:363`): the records whose serialized form differs
/// from the initial snapshot (new or changed), in snapshot order, for one
/// property. The adapter upserts them in the retained 500-row batches.
#[derive(Clone, Copy, Debug)]
pub struct PersistRecordsWrite<'a> {
    pub property_id: &'a str,
    pub records: &'a [PmsRecord],
}

/// The stored batch facts approve/applied need before their transition: the
/// batch state/version plus the property the definition was previewed
/// against and that definition's expected property version / cutover date
/// (the `property_id`, `property_version` and `cutover_date` columns written
/// by preview), which the cutover gate consumes. `definition_json` is the
/// stored definition approve/applied re-simulate from. `created_by` is the
/// preview preparer the approver must be independent of and the actor the
/// re-simulations run as; `approved_by` is consumed by the apply approval
/// check, and `opening_journal_id` is carried for the opening verification
/// that consumes it after this slice.
#[derive(Clone, Debug)]
pub struct BatchFacts {
    pub state: BatchState,
    pub version: i64,
    pub property_id: String,
    pub expected_version: i64,
    pub cutover_date: String,
    pub definition_json: String,
    pub created_by: String,
    pub approved_by: Option<String>,
    pub opening_journal_id: Option<String>,
}

pub trait PmsImportCommandRepository: Send {
    type Error: From<BusinessError> + Send;

    /// Real adapters return the caller-owned transaction so composed ports
    /// resolve in the same unit. Owner-local fakes may return `None`.
    fn connection(&mut self) -> Option<&mut PgConnection>;

    fn lock_command<'a>(&'a mut self, key: &'a str) -> PmsImportCommandFuture<'a, (), Self::Error>;
    fn request_hash<'a>(
        &'a mut self,
        identity: &'a str,
    ) -> PmsImportCommandFuture<'a, String, Self::Error>;
    fn receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> PmsImportCommandFuture<'a, Option<StoredImportReceipt>, Self::Error>;
    fn ledger<'a>(
        &'a mut self,
        entry: &'a ImportLedgerEntry<'a>,
    ) -> PmsImportCommandFuture<'a, (), Self::Error>;
    fn batch<'a>(
        &'a mut self,
        company: &'a CompanyId,
        id: &'a str,
    ) -> PmsImportCommandFuture<'a, Option<BatchFacts>, Self::Error>;
    /// Apply the retained property-cutover gate (`checkCutover`) for one
    /// Company-scoped property on this repository's own unit and return the
    /// gated facts (business date, chart/accounts and nightly pricing the
    /// simulation consumes). Real adapters resolve the merged
    /// property-cutover port on the same connection
    /// (`PgPmsPropertyCutover::new(connection)`); no SQL lives here. Preview
    /// calls it after the replay lookup; approve/applied after the batch
    /// load but before the batch version/state comparison, matching the
    /// retained `checkCutover` position. Replays never reach it.
    fn check_property_cutover<'a>(
        &'a mut self,
        company: &'a str,
        property_id: &'a str,
        expected_version: i64,
        cutover_date: &'a str,
    ) -> PmsImportCommandFuture<'a, CutoverFacts, Self::Error>;
    /// Load the snapshot records the import simulation reads for one
    /// property on this repository's own unit: the room types, rooms,
    /// rates, guests, reservations, guest accounts, stays, blocks and
    /// tasks the pure planners inspect. Real adapters reuse the PMS
    /// room-board owner read (`adapters::room_board::import_snapshot_records`)
    /// on the same connection; no SQL lives here. Called only after the
    /// cutover gate passes, never on a replay.
    fn snapshot_records<'a>(
        &'a mut self,
        property_id: &'a str,
    ) -> PmsImportCommandFuture<'a, Vec<PmsRecord>, Self::Error>;
    /// Whether `actor_user` and `other_user` are the same person in this
    /// Company (the TS `samePerson` alias semantics). Real adapters resolve
    /// the existing `iam_same_person($1,$2,$3)` SQL function on this unit —
    /// the same probe PMS read SQL and the Finance opening-journal lock
    /// already use — so no cross-owner identity port is introduced.
    fn same_person<'a>(
        &'a mut self,
        actor_user: &'a str,
        other_user: &'a str,
        company: &'a str,
    ) -> PmsImportCommandFuture<'a, bool, Self::Error>;
    fn preview<'a>(
        &'a mut self,
        command: &'a PreviewWrite<'a>,
    ) -> PmsImportCommandFuture<'a, (), Self::Error>;
    fn approve<'a>(
        &'a mut self,
        command: &'a ApproveWrite<'a>,
    ) -> PmsImportCommandFuture<'a, (), Self::Error>;
    fn balance<'a>(
        &'a mut self,
        command: &'a BalanceWrite<'a>,
    ) -> PmsImportCommandFuture<'a, (), Self::Error>;
    fn document<'a>(
        &'a mut self,
        command: &'a DocumentWrite<'a>,
    ) -> PmsImportCommandFuture<'a, (), Self::Error>;
    fn property<'a>(
        &'a mut self,
        command: &'a PropertyWrite<'a>,
    ) -> PmsImportCommandFuture<'a, (), Self::Error>;
    fn applied<'a>(
        &'a mut self,
        command: &'a AppliedWrite<'a>,
    ) -> PmsImportCommandFuture<'a, (), Self::Error>;
    /// Arm the owner write-context guard on this unit (`tx.writeContext({})`,
    /// `application/import.ts:360`): the retained zero-bind
    /// `set_config('erpx.pms_write','on',true)` read, run before the first
    /// apply mutation so the owner-workflow triggers admit this unit's
    /// writes. Real adapters reuse the merged `PMS_RD_WRITE_CONTEXT` read
    /// plan on the same connection; no SQL lives here.
    fn write_context<'a>(&'a mut self) -> PmsImportCommandFuture<'a, (), Self::Error>;
    /// Persist the simulated record delta versus the initial snapshot
    /// (`tx.persist(snapshot, original)`, `application/import.ts:363`): the
    /// upsert of exactly the changed/new records in snapshot order. Real
    /// adapters reuse the retained `pms_w097` record-batch plan on the same
    /// connection; no new statement is added.
    fn persist_records<'a>(
        &'a mut self,
        command: &'a PersistRecordsWrite<'a>,
    ) -> PmsImportCommandFuture<'a, (), Self::Error>;
    /// Create/find the Finance customer party one applied link stamps
    /// (`tx.party`, `application/import.ts:366`). The party row is
    /// Finance-owned; the merged adapter executes the existing
    /// `finance_pms_party` plan text on this unit.
    fn party<'a>(
        &'a mut self,
        command: &'a PartyWrite<'a>,
    ) -> PmsImportCommandFuture<'a, (), Self::Error>;
    /// Create the settled opening receipt payment one non-due opening entry
    /// stamps (`tx.payment`, `application/import.ts:370`). The payment row
    /// is Finance-owned; the merged adapter executes the existing
    /// `finance_pms_payment` plan text on this unit.
    fn payment<'a>(
        &'a mut self,
        command: &'a PaymentWrite<'a>,
    ) -> PmsImportCommandFuture<'a, (), Self::Error>;
}

#[derive(Serialize)]
struct CommandIdentity<'a, I: Serialize> {
    user_id: &'a str,
    assignment_id: &'a str,
    company_id: &'a str,
    operation: &'a str,
    record_id: &'a str,
    input: &'a I,
}

async fn prepared<R: PmsImportCommandRepository, I: Serialize>(
    actor: &PmsImportActor,
    repository: &mut R,
    key: &str,
    operation: &str,
    record_id: &str,
    input: &I,
) -> Result<(String, Option<Value>), R::Error> {
    repository.lock_command(key).await?;
    let identity = serde_json::to_string(&CommandIdentity {
        user_id: &actor.user_id,
        assignment_id: &actor.assignment_id,
        company_id: &actor.company_id,
        operation,
        record_id,
        input,
    })
    .map_err(|_| R::Error::from(invalid()))?;
    let request_hash = repository.request_hash(&identity).await?;
    if let Some(receipt) = repository.receipt(key).await? {
        if receipt.request_hash != request_hash {
            return Err(crate::domain::pms_import::conflict(
                "IDEMPOTENCY_CONFLICT",
                "This command was already used for a different write. Start a new action.",
            )
            .into());
        }
        return match receipt.result {
            Some(result) => Ok((request_hash, Some(result))),
            None => Err(crate::domain::pms_import::conflict(
                "COMMAND_INCOMPLETE",
                "This command did not finish. Retry the same action.",
            )
            .into()),
        };
    }
    Ok((request_hash, None))
}

fn replay<T: serde::de::DeserializeOwned>(result: Option<Value>) -> Result<T, BusinessError> {
    match result {
        Some(value) => serde_json::from_value(value).map_err(|_| invalid()),
        None => Err(invalid()),
    }
}

struct LedgerWrite<'a> {
    key: &'a str,
    kind: PmsImportCommandKind,
    record_type: &'static str,
    record_id: &'a str,
    version: i64,
    request_hash: &'a str,
    result: &'a Value,
    state: &'static str,
    now: i64,
}

async fn write_ledger<R: PmsImportCommandRepository>(
    repository: &mut R,
    write: LedgerWrite<'_>,
) -> Result<(), R::Error> {
    let LedgerWrite {
        key,
        kind,
        record_type,
        record_id,
        version,
        request_hash,
        result,
        state,
        now,
    } = write;
    repository
        .ledger(&ImportLedgerEntry {
            key,
            operation: kind.operation(),
            record_type,
            record_id,
            version,
            request_hash,
            result,
            state,
            now,
        })
        .await
}

/// Build the one simulation input every import command runs: the batch
/// and definition cutover (the retained `checkCutover` already proved the
/// property's open business date equals it, so the engine business date
/// is the cutover), the command actor, the definition source, the
/// property pricing and the booking-policy facts (when the gated
/// property carries `config.booking`) from the gated cutover facts.
/// Deadlines resolve through the jiff-backed `LocalDeadlinePort`
/// (`domain::import_simulate::JiffLocalDeadline`).
struct Simulation<'a> {
    batch_id: &'a str,
    cutover_date: &'a str,
    user_id: &'a str,
    source: &'a str,
    pricing: PricingConfig,
    booking_policy: Option<crate::domain::import_simulate::BookingPolicyFacts<'a>>,
    now: i64,
    definition: ImportDefinition<'a>,
}

fn simulation_input<'a>(input: Simulation<'a>) -> SimulateInput<'a> {
    let Simulation {
        batch_id,
        cutover_date,
        user_id,
        source,
        pricing,
        booking_policy,
        now,
        definition,
    } = input;
    static DEADLINE_PORT: crate::domain::import_simulate::JiffLocalDeadline =
        crate::domain::import_simulate::JiffLocalDeadline;
    SimulateInput {
        batch_id,
        cutover_date,
        business_date: cutover_date,
        now,
        user_id,
        source,
        pricing,
        booking_policy,
        deadline_port: &DEADLINE_PORT,
        definition,
    }
}

/// Load the property snapshot on the command unit and run the pure
/// simulation orchestrator over it. An abort-class failure (structural
/// or missing-`existingId` row) fails the whole command with no report,
/// exactly as the retained simulation throws; collect-class failures
/// ride in `output.report` and gate at the caller.
async fn run_simulation<R: PmsImportCommandRepository>(
    repository: &mut R,
    property_id: &str,
    input: &SimulateInput<'_>,
) -> Result<SimulateOutput, R::Error> {
    Ok(run_simulation_with_initial(repository, property_id, input)
        .await?
        .1)
}

/// [`run_simulation`] plus the untouched initial snapshot records, which
/// applied needs as the baseline its record delta is computed against
/// (`tx.persist(snapshot, new Map(initial.records...))`,
/// `application/import.ts:363`). The simulation mutates its own clone, so
/// the baseline stays byte-identical to the loaded snapshot.
async fn run_simulation_with_initial<R: PmsImportCommandRepository>(
    repository: &mut R,
    property_id: &str,
    input: &SimulateInput<'_>,
) -> Result<(Vec<PmsRecord>, SimulateOutput), R::Error> {
    let records = repository.snapshot_records(property_id).await?;
    let initial = records.clone();
    let output = simulate_import(records, input)
        .map_err(|error| R::Error::from(error.abort_business_error()))?;
    Ok((initial, output))
}

/// The retained `persistPmsRecords` delta selection
/// (`application/pms.ts:2127`): every simulated record whose serialized
/// form differs from the initial snapshot (a new id, or a changed record),
/// in simulated snapshot order. Records the simulation only read are
/// excluded, exactly as the TS `original.get(row.id) !== JSON.stringify(row)`
/// filter excludes them.
fn record_delta(initial: &[PmsRecord], simulated: &[PmsRecord]) -> Vec<PmsRecord> {
    use std::collections::HashMap;
    let baseline: HashMap<&str, &PmsRecord> = initial
        .iter()
        .map(|record| (record.id.as_str(), record))
        .collect();
    simulated
        .iter()
        .filter(|record| baseline.get(record.id.as_str()) != Some(record))
        .cloned()
        .collect()
}

/// Stamp every synthetic opening entry with the batch's opening journal id
/// (`application/import.ts:361-362`): entries whose `reference` is this
/// batch get `originalId = opening_journal_id ?? ""`, in place, before the
/// delta is computed so the persisted rows carry the stamp.
fn stamp_opening_entries(
    records: &mut [PmsRecord],
    batch_id: &str,
    opening_journal_id: Option<&str>,
) {
    for record in records.iter_mut() {
        if record.kind == "entry"
            && record.data.get("reference").and_then(Value::as_str) == Some(batch_id)
            && let Some(data) = record.data.as_object_mut() {
                data.insert(
                    "originalId".to_owned(),
                    Value::String(opening_journal_id.unwrap_or_default().to_owned()),
                );
            }
    }
}

/// The retained entry-kind to pocket mapping (`application/import.ts:368`):
/// `charge` is the due pocket, `deposit` the deposit pocket, and every
/// other entry kind (the synthetic opening `payment` entries) is advance.
fn pocket_of(entry_kind: &str) -> ImportPocket {
    match entry_kind {
        "charge" => ImportPocket::Due,
        "deposit" => ImportPocket::Deposit,
        _ => ImportPocket::Advance,
    }
}

fn pocket_name(pocket: ImportPocket) -> &'static str {
    match pocket {
        ImportPocket::Advance => "advance",
        ImportPocket::Deposit => "deposit",
        ImportPocket::Due => "due",
    }
}

fn scope_company(actor: &PmsImportActor, company: &CompanyId) -> Result<(), BusinessError> {
    if actor.company_id != company.as_str() {
        return Err(crate::domain::pms_import::conflict(
            "PMS_IMPORT_SCOPE",
            "The import write is outside this company workspace.",
        ));
    }
    Ok(())
}

pub async fn preview<R: PmsImportCommandRepository>(
    actor: &PmsImportActor,
    raw: &Value,
    key: &str,
    repository: &mut R,
) -> Result<Value, R::Error> {
    let input = crate::domain::pms_import::parse_input(PmsImportCommandKind::Preview, raw)?;
    let PmsImportInput::Preview(PreviewInput {
        batch_id,
        company_id,
        property_id,
        cutover_date,
        expected_version,
        definition_json,
        report_json,
        user_id,
        now,
        now2,
    }) = input
    else {
        return Err(invalid().into());
    };
    let company = CompanyId::new(company_id)?;
    scope_company(actor, &company)?;
    // The report is caller-supplied by the retained split flow, but it is no
    // longer trusted as fact: counts/totals/canApprove must agree with the
    // definition (and its static row rules) before anything is persisted.
    // The persisted report is the simulation's own (below), cross-checked
    // by the same validation; this caller report only vouches the replay
    // backfill and the pre-replay forged-fact rejection.
    let caller_report = crate::domain::pms_import::validate_preview_report(
        definition_json,
        report_json,
        property_id,
        cutover_date,
        expected_version,
    )
    .map_err(R::Error::from)?;
    let caller_report_value =
        serde_json::to_value(&caller_report).map_err(|_| R::Error::from(invalid()))?;
    let native_key = native_command_id(key, PmsImportCommandKind::Preview);
    let (request_hash, prior) = prepared(
        actor,
        repository,
        &native_key,
        PmsImportCommandKind::Preview.operation(),
        batch_id,
        raw,
    )
    .await?;
    if let Some(mut result) = prior {
        // Receipts stored before the report was returned keep their shape;
        // backfill the just-validated report so replays answer the same
        // complete receipt the first call now returns.
        if let Some(object) = result.as_object_mut() {
            object
                .entry("report")
                .or_insert(caller_report_value.clone());
        }
        return replay(Some(result)).map_err(R::Error::from);
    }
    // Retained order (`application/import.ts:270`): replay first, then the
    // cutover gate, before any ledger or batch write.
    let facts = repository
        .check_property_cutover(
            company.as_str(),
            property_id,
            expected_version,
            cutover_date,
        )
        .await?;
    // Simulate over the property snapshot exactly as the retained preview
    // does (`application/import.ts:271`): actor user, definition source
    // and cutover, property pricing. Abort-class failures fail the whole
    // preview with no report and no write; collect-class failures ride
    // in the persisted report (`canApprove` false), as in TS.
    let definition = parse_import_definition(definition_json).map_err(R::Error::from)?;
    let borrowed = definition.borrowed_rows();
    let output = run_simulation(
        repository,
        property_id,
        &simulation_input(Simulation {
            batch_id,
            cutover_date: &definition.cutover_date,
            user_id: &actor.user_id,
            source: &definition.source,
            pricing: facts.pricing,
            booking_policy: facts
                .booking
                .as_ref()
                .map(|booking| booking.simulate_facts()),
            now,
            definition: borrowed.definition(),
        }),
    )
    .await?;
    let simulated_json =
        serde_json::to_string(&output.report).map_err(|_| R::Error::from(invalid()))?;
    let report = crate::domain::pms_import::validate_preview_report(
        definition_json,
        &simulated_json,
        property_id,
        cutover_date,
        expected_version,
    )
    .map_err(R::Error::from)?;
    let report_value = serde_json::to_value(&report).map_err(|_| R::Error::from(invalid()))?;
    let report_json =
        serde_json::to_string(&report_value).map_err(|_| R::Error::from(invalid()))?;
    let result = json!({"id": batch_id, "state": "preview", "version": 1, "report": report_value});
    write_ledger(
        repository,
        LedgerWrite {
            key: &native_key,
            kind: PmsImportCommandKind::Preview,
            record_type: "pms_import_batches",
            record_id: batch_id,
            version: 1,
            request_hash: &request_hash,
            result: &result,
            state: "preview",
            now,
        },
    )
    .await?;
    repository
        .preview(&PreviewWrite {
            batch_id,
            company_id: company.as_str(),
            property_id,
            cutover_date,
            expected_version,
            definition_json,
            report_json: &report_json,
            user_id,
            now,
            now2,
        })
        .await?;
    Ok(result)
}

pub async fn approve<R: PmsImportCommandRepository>(
    actor: &PmsImportActor,
    raw: &Value,
    key: &str,
    repository: &mut R,
) -> Result<Value, R::Error> {
    let input = crate::domain::pms_import::parse_input(PmsImportCommandKind::Approve, raw)?;
    // The caller-supplied `user_id` fact is never trusted as the approver:
    // the written `approved_by` is the composition-bound actor (below),
    // exactly as the TS flow writes `actor.userId` (`application/import.ts:340`).
    let PmsImportInput::Approve(ApproveInput {
        user_id: _caller_user_id,
        expected_version,
        opening_journal_id,
        now,
        id,
    }) = input
    else {
        return Err(invalid().into());
    };
    let company = CompanyId::new(&actor.company_id)?;
    let native_key = native_command_id(key, PmsImportCommandKind::Approve);
    let (request_hash, prior) = prepared(
        actor,
        repository,
        &native_key,
        PmsImportCommandKind::Approve.operation(),
        id,
        raw,
    )
    .await?;
    if let Some(result) = prior {
        return replay(Some(result)).map_err(R::Error::from);
    }
    let batch = repository.batch(&company, id).await?.ok_or_else(|| {
        crate::domain::pms_import::conflict("PMS_IMPORT_NOT_FOUND", "Import batch not found.")
    })?;
    // Retained gate (`application/import.ts:330`): `checkCutover` runs
    // before the batch version/state comparison below, so a stale,
    // cutover-mismatched or unapproved property wins over a state error.
    let facts = repository
        .check_property_cutover(
            company.as_str(),
            &batch.property_id,
            batch.expected_version,
            &batch.cutover_date,
        )
        .await?;
    // Retained order (`application/import.ts:331-334`), after the cutover
    // gate: optimistic stale check first, then Finance approval independence.
    // The stale check runs when the caller sent `expectedVersion`; the
    // transitional direct-fact path without it keeps the planner transition
    // guard, in the same before-independence position.
    let version = match expected_version {
        Some(expected) => {
            if batch.version != expected || batch.state != BatchState::Preview {
                return Err(crate::domain::pms_import::conflict(
                    "PMS_IMPORT_STALE",
                    "Import batch changed. Refresh it.",
                )
                .into());
            }
            batch.version + 1
        }
        None => plan_batch_transition(batch.state, batch.version, BatchState::Approved)
            .map_err(R::Error::from)?,
    };
    if repository
        .same_person(&actor.user_id, &batch.created_by, company.as_str())
        .await?
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "PMS_IMPORT_INDEPENDENT",
            "Finance approval must be independent of the preparer.",
        )
        .into());
    }
    // Retained re-simulation (`application/import.ts:335-337`): the stored
    // definition runs again over the current snapshot as the preparer
    // (`batch.created_by`), and any collect-class error blocks approval
    // before verification or any write. Abort-class failures fail the
    // whole approval, exactly as the TS simulation throws.
    let definition = parse_import_definition(&batch.definition_json).map_err(R::Error::from)?;
    let borrowed = definition.borrowed_rows();
    let output = run_simulation(
        repository,
        &batch.property_id,
        &simulation_input(Simulation {
            batch_id: id,
            cutover_date: &batch.cutover_date,
            user_id: &batch.created_by,
            source: &definition.source,
            pricing: facts.pricing,
            booking_policy: facts
                .booking
                .as_ref()
                .map(|booking| booking.simulate_facts()),
            now,
            definition: borrowed.definition(),
        }),
    )
    .await?;
    if !output.report.can_approve {
        return Err(crate::domain::pms_import::conflict(
            "PMS_IMPORT_ERRORS",
            "Correct all preview errors before approval.",
        )
        .into());
    }
    // NEXT STEP — verify_opening bind (not wired in this slice):
    // `crate::application::import_opening::verify_opening` must run here,
    // after the simulation gate and before the ledger write, with
    // `VerifyOpeningInput { company_id, chart_id: facts.chart_id,
    // business_date: batch.cutover_date, journal_id: opening_journal_id,
    // totals: &output.report.totals, guest_party_ids from the parsed
    // definition guests, receivables from its reservations (party via the
    // guest row), accounts: &facts.accounts }`. It is not a two-line bind
    // in this owner: the facts port
    // (`PmsImportOpeningFactsRepository`) must be supplied on this same
    // connection by composition, adapting the Finance-owned PG facts
    // (`PgFinancePmsImportOpeningFacts`, a sibling crate this crate does
    // not depend on) to the PMS port — see the lead handoff.
    let result = json!({"id": id, "state": "approved", "version": version});
    write_ledger(
        repository,
        LedgerWrite {
            key: &native_key,
            kind: PmsImportCommandKind::Approve,
            record_type: "pms_import_batches",
            record_id: id,
            version,
            request_hash: &request_hash,
            result: &result,
            state: "approved",
            now,
        },
    )
    .await?;
    repository
        .approve(&ApproveWrite {
            user_id: &actor.user_id,
            opening_journal_id,
            now,
            id,
            version,
        })
        .await?;
    Ok(result)
}

pub async fn balance<R: PmsImportCommandRepository>(
    actor: &PmsImportActor,
    raw: &Value,
    key: &str,
    repository: &mut R,
) -> Result<Value, R::Error> {
    let input = crate::domain::pms_import::parse_input(PmsImportCommandKind::Balance, raw)?;
    let PmsImportInput::Balance(BalanceInput {
        id,
        source_key,
        property_id,
        guest_account_id,
        entry_id,
        pocket,
        total,
        payment_id,
        invoice_id,
    }) = input
    else {
        return Err(invalid().into());
    };
    let native_key = native_command_id(key, PmsImportCommandKind::Balance);
    let (request_hash, prior) = prepared(
        actor,
        repository,
        &native_key,
        PmsImportCommandKind::Balance.operation(),
        id,
        raw,
    )
    .await?;
    if let Some(result) = prior {
        return replay(Some(result)).map_err(R::Error::from);
    }
    let result = json!({"id": id, "state": "applied", "version": 1});
    write_ledger(
        repository,
        LedgerWrite {
            key: &native_key,
            kind: PmsImportCommandKind::Balance,
            record_type: "pms_import_balances",
            record_id: id,
            version: 1,
            request_hash: &request_hash,
            result: &result,
            state: "applied",
            now: 0,
        },
    )
    .await?;
    repository
        .balance(&BalanceWrite {
            id,
            source_key,
            property_id,
            guest_account_id,
            entry_id,
            pocket,
            total,
            payment_id,
            invoice_id,
        })
        .await?;
    Ok(result)
}

pub async fn document<R: PmsImportCommandRepository>(
    actor: &PmsImportActor,
    raw: &Value,
    key: &str,
    repository: &mut R,
) -> Result<Value, R::Error> {
    let input = crate::domain::pms_import::parse_input(PmsImportCommandKind::Document, raw)?;
    let PmsImportInput::Document(DocumentInput {
        id,
        property_id,
        guest_account_id,
        finance_id,
        snapshot_json,
        now,
    }) = input
    else {
        return Err(invalid().into());
    };
    let native_key = native_command_id(key, PmsImportCommandKind::Document);
    let (request_hash, prior) = prepared(
        actor,
        repository,
        &native_key,
        PmsImportCommandKind::Document.operation(),
        id,
        raw,
    )
    .await?;
    if let Some(result) = prior {
        return replay(Some(result)).map_err(R::Error::from);
    }
    let result = json!({"id": id, "state": "applied", "version": 1});
    write_ledger(
        repository,
        LedgerWrite {
            key: &native_key,
            kind: PmsImportCommandKind::Document,
            record_type: "pms_documents",
            record_id: id,
            version: 1,
            request_hash: &request_hash,
            result: &result,
            state: "applied",
            now,
        },
    )
    .await?;
    repository
        .document(&DocumentWrite {
            id,
            property_id,
            guest_account_id,
            finance_id,
            snapshot_json,
            now,
        })
        .await?;
    Ok(result)
}

pub async fn property<R: PmsImportCommandRepository>(
    actor: &PmsImportActor,
    raw: &Value,
    key: &str,
    repository: &mut R,
) -> Result<Value, R::Error> {
    let input = crate::domain::pms_import::parse_input(PmsImportCommandKind::Property, raw)?;
    let PmsImportInput::Property(PropertyInput { now, property_id }) = input else {
        return Err(invalid().into());
    };
    let native_key = native_command_id(key, PmsImportCommandKind::Property);
    let (request_hash, prior) = prepared(
        actor,
        repository,
        &native_key,
        PmsImportCommandKind::Property.operation(),
        property_id,
        raw,
    )
    .await?;
    if let Some(result) = prior {
        return replay(Some(result)).map_err(R::Error::from);
    }
    let result = json!({"id": property_id, "state": "bumped", "version": 1});
    write_ledger(
        repository,
        LedgerWrite {
            key: &native_key,
            kind: PmsImportCommandKind::Property,
            record_type: "pms_properties",
            record_id: property_id,
            version: 1,
            request_hash: &request_hash,
            result: &result,
            state: "bumped",
            now,
        },
    )
    .await?;
    repository
        .property(&PropertyWrite { now, property_id })
        .await?;
    Ok(result)
}

pub async fn applied<R: PmsImportCommandRepository>(
    actor: &PmsImportActor,
    raw: &Value,
    key: &str,
    repository: &mut R,
) -> Result<Value, R::Error> {
    let input = crate::domain::pms_import::parse_input(PmsImportCommandKind::Applied, raw)?;
    let PmsImportInput::Applied(AppliedInput {
        now,
        expected_version,
        id,
    }) = input
    else {
        return Err(invalid().into());
    };
    let company = CompanyId::new(&actor.company_id)?;
    let native_key = native_command_id(key, PmsImportCommandKind::Applied);
    let (request_hash, prior) = prepared(
        actor,
        repository,
        &native_key,
        PmsImportCommandKind::Applied.operation(),
        id,
        raw,
    )
    .await?;
    if let Some(result) = prior {
        return replay(Some(result)).map_err(R::Error::from);
    }
    let batch = repository.batch(&company, id).await?.ok_or_else(|| {
        crate::domain::pms_import::conflict("PMS_IMPORT_NOT_FOUND", "Import batch not found.")
    })?;
    // Retained gate (`application/import.ts:353`): `checkCutover` runs
    // before the batch version/state comparison below, so a stale,
    // cutover-mismatched or unapproved property wins over a state error.
    let facts = repository
        .check_property_cutover(
            company.as_str(),
            &batch.property_id,
            batch.expected_version,
            &batch.cutover_date,
        )
        .await?;
    // Retained approval check (`application/import.ts:354`), after the
    // cutover gate and before any write: the approved preview must be
    // unchanged (`batch.version === expectedVersion`), still approved, and
    // carry its Finance approver. The version comparison runs when the
    // caller sent `expectedVersion`; the transitional direct-fact path
    // without it keeps the planner transition guard (`PMS_IMPORT_STATE`) in
    // the same post-gate position, then the same `approved_by` requirement.
    let version = match expected_version {
        Some(expected) => {
            if batch.version != expected
                || batch.state != BatchState::Approved
                || batch.approved_by.as_ref().is_none_or(|v| v.is_empty())
            {
                return Err(crate::domain::pms_import::conflict(
                    "PMS_IMPORT_APPROVAL",
                    "Finance must approve this unchanged preview before applying it.",
                )
                .into());
            }
            batch.version + 1
        }
        None => {
            let version = plan_batch_transition(batch.state, batch.version, BatchState::Applied)
                .map_err(R::Error::from)?;
            if batch.approved_by.as_ref().is_none_or(|v| v.is_empty()) {
                return Err(crate::domain::pms_import::conflict(
                    "PMS_IMPORT_APPROVAL",
                    "Finance must approve this unchanged preview before applying it.",
                )
                .into());
            }
            version
        }
    };
    // Retained re-simulation (`application/import.ts:356-358`): identical
    // to approve — the stored definition over the current snapshot as the
    // preparer (`batch.created_by`) — and any collect-class error blocks
    // the apply before verification or any write. Abort-class failures
    // fail the whole apply, exactly as the TS simulation throws. The
    // untouched initial snapshot rides along as the record-delta baseline.
    let definition = parse_import_definition(&batch.definition_json).map_err(R::Error::from)?;
    let borrowed = definition.borrowed_rows();
    let (initial, mut output) = run_simulation_with_initial(
        repository,
        &batch.property_id,
        &simulation_input(Simulation {
            batch_id: id,
            cutover_date: &batch.cutover_date,
            user_id: &batch.created_by,
            source: &definition.source,
            pricing: facts.pricing,
            booking_policy: facts
                .booking
                .as_ref()
                .map(|booking| booking.simulate_facts()),
            now,
            definition: borrowed.definition(),
        }),
    )
    .await?;
    if !output.report.can_approve {
        return Err(crate::domain::pms_import::conflict(
            "PMS_IMPORT_ERRORS",
            "Preview contains errors.",
        )
        .into());
    }
    // NEXT STEP — verify_opening bind (not wired in this slice): same
    // bind as approve (see there), with
    // `journal_id: batch.opening_journal_id` and the re-simulated totals.
    // It must run here, after the simulation gate and before the first
    // write below; it stays a composition bind because its facts port is
    // Finance-owned. The TS money-snapshot capture inside `persist`
    // (`capturePmsMoneyRecords`) likewise remains a composition-side port.
    let approved_by = batch
        .approved_by
        .as_deref()
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            R::Error::from(crate::domain::pms_import::conflict(
                "PMS_IMPORT_APPROVAL",
                "Finance must approve this unchanged preview before applying it.",
            ))
        })?;
    // Retained apply writes (`application/import.ts:360-373`), in order, all
    // on this repository's one connection/unit: arm the write context, stamp
    // the opening entries with the journal id, persist the simulated record
    // delta against the initial snapshot, then per link stamp the guest
    // party and, per opening entry, the payment (non-due pockets), balance
    // and opening document. Any failure aborts the command before the
    // ledger, the property bump or the batch transition below — and in the
    // real adapter the caller's transaction rolls every write back.
    repository.write_context().await?;
    stamp_opening_entries(&mut output.records, id, batch.opening_journal_id.as_deref());
    let delta = record_delta(&initial, &output.records);
    repository
        .persist_records(&PersistRecordsWrite {
            property_id: &batch.property_id,
            records: &delta,
        })
        .await?;
    for link in &output.links {
        let guest_account = find_record(&output.records, "guest_account", &link.guest_account_id)
            .ok_or_else(|| R::Error::from(invalid()))?;
        let guest_id = guest_account
            .data
            .get("guestId")
            .and_then(Value::as_str)
            .ok_or_else(|| R::Error::from(invalid()))?
            .to_owned();
        let guest = find_record(&output.records, "guest", &guest_id)
            .ok_or_else(|| R::Error::from(invalid()))?;
        let party_id = guest_account
            .data
            .get("partyId")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("pms-guest-{guest_id}"));
        let guest_name = guest
            .data
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| R::Error::from(invalid()))?
            .to_owned();
        let guest_data = guest.data.clone();
        let guest_account_data = guest_account.data.clone();
        let code = format!("PMS-{guest_id}");
        repository
            .party(&PartyWrite {
                party_id: &party_id,
                company_id: &actor.company_id,
                code: &code,
                name: &guest_name,
                now,
                now2: now,
            })
            .await?;
        for entry in output.records.iter().filter(|entry| {
            entry.kind == "entry"
                && entry.data.get("guestAccountId").and_then(Value::as_str)
                    == Some(link.guest_account_id.as_str())
                && entry.data.get("reference").and_then(Value::as_str) == Some(id)
        }) {
            let pocket = pocket_of(
                entry
                    .data
                    .get("kind")
                    .and_then(Value::as_str)
                    .unwrap_or_default(),
            );
            let total = entry
                .data
                .get("total")
                .and_then(Value::as_i64)
                .ok_or_else(|| R::Error::from(invalid()))?;
            let payment_id = if pocket == ImportPocket::Due {
                None
            } else {
                Some(opening_payment_id(
                    id,
                    &link.source_key,
                    pocket_name(pocket),
                ))
            };
            if let Some(payment_id) = payment_id.as_deref() {
                let payment_number = format!("OPENING-{}", entry.id);
                repository
                    .payment(&PaymentWrite {
                        payment_id,
                        company_id: &actor.company_id,
                        party_id: &party_id,
                        payment_number: &payment_number,
                        cutover_date: &batch.cutover_date,
                        total,
                        journal_id: batch.opening_journal_id.as_deref(),
                        created_by: &batch.created_by,
                        approved_by,
                        now,
                        now2: now,
                    })
                    .await?;
            }
            repository
                .balance(&BalanceWrite {
                    id,
                    source_key: &link.source_key,
                    property_id: &batch.property_id,
                    guest_account_id: &link.guest_account_id,
                    entry_id: &entry.id,
                    pocket,
                    total,
                    payment_id: payment_id.as_deref(),
                    invoice_id: if pocket == ImportPocket::Due {
                        link.opening_invoice_id.as_deref()
                    } else {
                        None
                    },
                })
                .await?;
            let document_id = opening_document_id(&entry.id);
            let finance_id = payment_id.as_deref().or(link.opening_invoice_id.as_deref());
            let mut document = serde_json::Map::new();
            document.insert(
                "property".to_owned(),
                json!({"name": facts.name, "country": "TH", "currency": "THB", "branchId": facts.branch_id}),
            );
            document.insert("guest".to_owned(), guest_data.clone());
            document.insert("guestAccount".to_owned(), guest_account_data.clone());
            document.insert(
                "entries".to_owned(),
                json!([serde_json::to_value(entry).map_err(|_| R::Error::from(invalid()))?]),
            );
            document.insert("amount".to_owned(), json!(total));
            document.insert("businessDate".to_owned(), json!(batch.cutover_date));
            document.insert("issuedBy".to_owned(), json!(batch.created_by));
            if let Some(revision) = &facts.revision {
                document.insert("accountingRevision".to_owned(), revision.clone());
            }
            document.insert(
                "openingJournalId".to_owned(),
                match &batch.opening_journal_id {
                    Some(journal_id) => json!(journal_id),
                    None => Value::Null,
                },
            );
            let snapshot_json = serde_json::to_string(&Value::Object(document))
                .map_err(|_| R::Error::from(invalid()))?;
            repository
                .document(&DocumentWrite {
                    id: &document_id,
                    property_id: &batch.property_id,
                    guest_account_id: &link.guest_account_id,
                    finance_id,
                    snapshot_json: &snapshot_json,
                    now,
                })
                .await?;
        }
    }
    // The retained result (`application/import.ts:375`): the applied batch
    // at its next version, plus the property id and the property version
    // the bump below produces (`initial.property.version + 1` — the gated
    // facts carry that same initial property version).
    let result = json!({"id": id, "state": "applied", "version": version, "propertyId": batch.property_id, "propertyVersion": facts.property_version + 1});
    write_ledger(
        repository,
        LedgerWrite {
            key: &native_key,
            kind: PmsImportCommandKind::Applied,
            record_type: "pms_import_batches",
            record_id: id,
            version,
            request_hash: &request_hash,
            result: &result,
            state: "applied",
            now,
        },
    )
    .await?;
    // The retained execute effects (`application/import.ts:376-379`), in
    // order, on this same unit: property bump, then the batch transition.
    repository
        .property(&PropertyWrite {
            now,
            property_id: &batch.property_id,
        })
        .await?;
    repository
        .applied(&AppliedWrite { now, id, version })
        .await?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::property_cutover::{
        PmsPropertyCutoverFuture, PmsPropertyCutoverRepository,
    };
    use crate::domain::import_simulate::opening_entry_id;
    use crate::domain::property_cutover::CutoverFacts;
    use serde_json::json;

    #[derive(Default)]
    struct Fake {
        previews: Vec<String>,
        ledgers: usize,
        approves: usize,
        approve_users: Vec<String>,
        applieds: usize,
        properties: usize,
        cutover_calls: usize,
        same_person_calls: usize,
        snapshot_calls: usize,
        records: Vec<PmsRecord>,
        /// Business-write order across the apply orchestration (the
        /// call-sequence the TS flow writes in): `write_context`, `persist`,
        /// then per link `party`/`payment`/`balance`/`document`, and finally
        /// `ledger`/`property`/`applied`.
        order: Vec<String>,
        persisted: Vec<PmsRecord>,
        parties: Vec<(String, String, String)>,
        payments: Vec<(String, String, String, i64, Option<String>)>,
        balances: Vec<(
            String,
            String,
            String,
            ImportPocket,
            i64,
            Option<String>,
            Option<String>,
        )>,
        documents: Vec<(String, Option<String>, String)>,
        /// When set, the payment write fails, to prove a mid-apply failure
        /// aborts before the ledger/property/applied tail.
        fail_payment: bool,
        /// The probe result the `iam_same_person` SQL would return: `true`
        /// simulates actor and creator sharing a person (directly or via a
        /// person alias).
        same_person: bool,
        batch: Option<BatchFacts>,
        cutover: Option<CutoverFacts>,
        receipt: Option<StoredImportReceipt>,
    }

    /// The passing cutover facts for `raw` below: property `p`, expected
    /// version 1, open business date 2026-01-01, THB + approved.
    fn cutover_facts() -> CutoverFacts {
        CutoverFacts {
            property_version: 1,
            business_date: "2026-01-01".into(),
            state: "open".into(),
            currency: Some("THB".into()),
            currency_scale: 2,
            chart_id: Some("chart-1".into()),
            accounts: crate::domain::property_cutover::CutoverAccounts::default(),
            approved_by: Some("reviewer".into()),
            branch_id: "north".into(),
            name: "Riverside".into(),
            revision: Some(json!(7)),
            pricing: PricingConfig::default(),
            booking: None,
        }
    }

    #[test]
    fn simulation_input_threads_cutover_booking_facts() {
        use crate::domain::import_simulate::LocalDeadlinePort as _;
        let mut facts = cutover_facts();
        facts.booking = Some(crate::domain::property_cutover::BookingSettingsFacts {
            timezone: "Asia/Bangkok".into(),
            check_in: "14:00".into(),
            cancellation_days: 2,
            cancellation_time: "12:00".into(),
        });
        let definition = crate::domain::import_simulate::ImportDefinition {
            room_types: &[],
            rooms: &[],
            rates: &[],
            guests: &[],
            reservations: &[],
        };
        let input = simulation_input(Simulation {
            batch_id: "batch-1",
            cutover_date: "2026-01-01",
            user_id: "user-1",
            source: "legacy",
            pricing: facts.pricing,
            booking_policy: facts
                .booking
                .as_ref()
                .map(|booking| booking.simulate_facts()),
            now: 42,
            definition,
        });
        let booking = input.booking_policy.expect("booking facts threaded");
        assert_eq!(booking.timezone, "Asia/Bangkok");
        assert_eq!(booking.check_in, "14:00");
        assert_eq!(booking.cancellation_days, 2);
        assert_eq!(booking.cancellation_time, "12:00");
        // The wired port is the jiff-backed one: the TS overlap golden
        // resolves through the simulation input itself.
        assert_eq!(
            input
                .deadline_port
                .local_deadline("2026-11-01", "01:30", "America/New_York")
                .unwrap(),
            1793511000000
        );
        // No `config.booking` on the property keeps the no-policy path.
        let bare = cutover_facts();
        let input = simulation_input(Simulation {
            batch_id: "batch-1",
            cutover_date: "2026-01-01",
            user_id: "user-1",
            source: "legacy",
            pricing: bare.pricing,
            booking_policy: bare
                .booking
                .as_ref()
                .map(|booking| booking.simulate_facts()),
            now: 42,
            definition,
        });
        assert_eq!(input.booking_policy, None);
    }

    fn batch(state: BatchState, version: i64) -> BatchFacts {
        BatchFacts {
            state,
            version,
            property_id: "p".into(),
            expected_version: 1,
            cutover_date: "2026-01-01".into(),
            definition_json: empty_definition(),
            // Distinct from the test actor ("user") so independence passes
            // unless a test flips `same_person` on.
            created_by: "maker".into(),
            approved_by: None,
            opening_journal_id: None,
        }
    }

    impl PmsPropertyCutoverRepository for Fake {
        type Error = BusinessError;

        fn cutover_facts<'a>(
            &'a mut self,
            _company_id: &'a str,
            _property_id: &'a str,
        ) -> PmsPropertyCutoverFuture<'a, Option<CutoverFacts>, Self::Error> {
            self.cutover_calls += 1;
            let facts = self.cutover.clone();
            Box::pin(async move { Ok(facts) })
        }
    }

    impl PmsImportCommandRepository for Fake {
        type Error = BusinessError;

        fn connection(&mut self) -> Option<&mut PgConnection> {
            None
        }
        fn lock_command<'a>(
            &'a mut self,
            _key: &'a str,
        ) -> PmsImportCommandFuture<'a, (), Self::Error> {
            Box::pin(async move { Ok(()) })
        }
        fn request_hash<'a>(
            &'a mut self,
            _identity: &'a str,
        ) -> PmsImportCommandFuture<'a, String, Self::Error> {
            Box::pin(async move { Ok("hash".to_owned()) })
        }
        fn receipt<'a>(
            &'a mut self,
            _key: &'a str,
        ) -> PmsImportCommandFuture<'a, Option<StoredImportReceipt>, Self::Error> {
            let receipt = self.receipt.clone();
            Box::pin(async move { Ok(receipt) })
        }
        fn ledger<'a>(
            &'a mut self,
            _entry: &'a ImportLedgerEntry<'a>,
        ) -> PmsImportCommandFuture<'a, (), Self::Error> {
            self.ledgers += 1;
            self.order.push("ledger".to_owned());
            Box::pin(async move { Ok(()) })
        }
        fn batch<'a>(
            &'a mut self,
            _company: &'a CompanyId,
            _id: &'a str,
        ) -> PmsImportCommandFuture<'a, Option<BatchFacts>, Self::Error> {
            let batch = self.batch.clone();
            Box::pin(async move { Ok(batch) })
        }
        fn check_property_cutover<'a>(
            &'a mut self,
            company: &'a str,
            property_id: &'a str,
            expected_version: i64,
            cutover_date: &'a str,
        ) -> PmsImportCommandFuture<'a, CutoverFacts, Self::Error> {
            Box::pin(async move {
                crate::application::property_cutover::check_property_cutover(
                    company,
                    property_id,
                    expected_version,
                    cutover_date,
                    &mut *self,
                )
                .await
            })
        }
        fn snapshot_records<'a>(
            &'a mut self,
            _property_id: &'a str,
        ) -> PmsImportCommandFuture<'a, Vec<PmsRecord>, Self::Error> {
            self.snapshot_calls += 1;
            let records = self.records.clone();
            Box::pin(async move { Ok(records) })
        }
        fn preview<'a>(
            &'a mut self,
            command: &'a PreviewWrite<'a>,
        ) -> PmsImportCommandFuture<'a, (), Self::Error> {
            self.previews.push(command.report_json.to_owned());
            Box::pin(async move { Ok(()) })
        }
        fn same_person<'a>(
            &'a mut self,
            _actor_user: &'a str,
            _other_user: &'a str,
            _company: &'a str,
        ) -> PmsImportCommandFuture<'a, bool, Self::Error> {
            self.same_person_calls += 1;
            let same = self.same_person;
            Box::pin(async move { Ok(same) })
        }
        fn approve<'a>(
            &'a mut self,
            command: &'a ApproveWrite<'a>,
        ) -> PmsImportCommandFuture<'a, (), Self::Error> {
            self.approves += 1;
            self.approve_users.push(command.user_id.to_owned());
            Box::pin(async move { Ok(()) })
        }
        fn balance<'a>(
            &'a mut self,
            command: &'a BalanceWrite<'a>,
        ) -> PmsImportCommandFuture<'a, (), Self::Error> {
            self.order.push("balance".to_owned());
            self.balances.push((
                command.source_key.to_owned(),
                command.guest_account_id.to_owned(),
                command.entry_id.to_owned(),
                command.pocket,
                command.total,
                command.payment_id.map(str::to_owned),
                command.invoice_id.map(str::to_owned),
            ));
            Box::pin(async move { Ok(()) })
        }
        fn document<'a>(
            &'a mut self,
            command: &'a DocumentWrite<'a>,
        ) -> PmsImportCommandFuture<'a, (), Self::Error> {
            self.order.push("document".to_owned());
            self.documents.push((
                command.id.to_owned(),
                command.finance_id.map(str::to_owned),
                command.snapshot_json.to_owned(),
            ));
            Box::pin(async move { Ok(()) })
        }
        fn property<'a>(
            &'a mut self,
            _command: &'a PropertyWrite<'a>,
        ) -> PmsImportCommandFuture<'a, (), Self::Error> {
            self.properties += 1;
            self.order.push("property".to_owned());
            Box::pin(async move { Ok(()) })
        }
        fn applied<'a>(
            &'a mut self,
            _command: &'a AppliedWrite<'a>,
        ) -> PmsImportCommandFuture<'a, (), Self::Error> {
            self.applieds += 1;
            self.order.push("applied".to_owned());
            Box::pin(async move { Ok(()) })
        }
        fn write_context<'a>(&'a mut self) -> PmsImportCommandFuture<'a, (), Self::Error> {
            self.order.push("write_context".to_owned());
            Box::pin(async move { Ok(()) })
        }
        fn persist_records<'a>(
            &'a mut self,
            command: &'a PersistRecordsWrite<'a>,
        ) -> PmsImportCommandFuture<'a, (), Self::Error> {
            self.order.push("persist".to_owned());
            self.persisted.extend(command.records.iter().cloned());
            Box::pin(async move { Ok(()) })
        }
        fn party<'a>(
            &'a mut self,
            command: &'a PartyWrite<'a>,
        ) -> PmsImportCommandFuture<'a, (), Self::Error> {
            self.order.push("party".to_owned());
            self.parties.push((
                command.party_id.to_owned(),
                command.code.to_owned(),
                command.name.to_owned(),
            ));
            Box::pin(async move { Ok(()) })
        }
        fn payment<'a>(
            &'a mut self,
            command: &'a PaymentWrite<'a>,
        ) -> PmsImportCommandFuture<'a, (), Self::Error> {
            self.order.push("payment".to_owned());
            if self.fail_payment {
                return Box::pin(async move {
                    Err(crate::domain::pms_import::conflict(
                        "TEST_PAYMENT_FAILED",
                        "Injected payment failure.",
                    ))
                });
            }
            self.payments.push((
                command.payment_id.to_owned(),
                command.party_id.to_owned(),
                command.payment_number.to_owned(),
                command.total,
                command.journal_id.map(str::to_owned),
            ));
            Box::pin(async move { Ok(()) })
        }
    }

    fn actor() -> PmsImportActor {
        PmsImportActor::new("user", "assignment", "company", "{}")
    }

    /// The empty definition the stored-batch fakes carry: it simulates
    /// with no rows, so existing gate tests keep their meaning.
    fn empty_definition() -> String {
        json!({
            "propertyId": "p", "expectedVersion": 1, "cutoverDate": "2026-01-01",
            "source": "legacy", "currency": "THB",
            "roomTypes": [], "rooms": [], "rates": [], "guests": [], "reservations": []
        })
        .to_string()
    }

    fn raw(report: Value) -> Value {
        let definition = empty_definition();
        json!({
            "batchId": "b", "companyId": "company", "propertyId": "p",
            "cutoverDate": "2026-01-01", "expectedVersion": 1,
            "definitionJson": definition, "reportJson": report.to_string(),
            "userId": "user", "now": 1, "now2": 1
        })
    }

    fn valid_report() -> Value {
        json!({
            "errors": [],
            "counts": {"roomTypes": 0, "rooms": 0, "rates": 0, "guests": 0, "reservations": 0},
            "totals": {"due": 0, "advance": 0, "advanceTax": 0, "deposit": 0},
            "canApprove": true
        })
    }

    #[tokio::test]
    async fn preview_returns_and_persists_the_validated_report() {
        let mut repo = Fake {
            cutover: Some(cutover_facts()),
            ..Fake::default()
        };
        let result = preview(&actor(), &raw(valid_report()), "key", &mut repo)
            .await
            .unwrap();
        assert_eq!(result["id"], "b");
        assert_eq!(result["state"], "preview");
        assert_eq!(result["version"], 1);
        assert_eq!(result["report"]["canApprove"], true);
        assert_eq!(repo.cutover_calls, 1);
        assert_eq!(repo.ledgers, 1);
        assert_eq!(repo.previews.len(), 1);
        let stored: Value = serde_json::from_str(&repo.previews[0]).unwrap();
        assert_eq!(stored["totals"]["due"], 0);
        assert_eq!(stored["canApprove"], true);
    }

    #[tokio::test]
    async fn preview_rejects_a_forged_report_before_any_write() {
        let mut forged = valid_report();
        forged["totals"]["due"] = json!(999);
        let mut repo = Fake::default();
        let error = preview(&actor(), &raw(forged), "key", &mut repo)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PMS_IMPORT_WRITE_INVALID");
        assert_eq!(repo.cutover_calls, 0);
        assert!(repo.previews.is_empty());
        assert_eq!(repo.ledgers, 0);
    }

    /// Preview after the replay lookup, before any write: every retained
    /// `checkCutover` failure (and a missing property) writes nothing.
    #[tokio::test]
    async fn preview_cutover_gate_rejects_stale_mismatch_unapproved_and_missing() {
        let mut stale = cutover_facts();
        stale.property_version = 2;
        let mut mismatch = cutover_facts();
        mismatch.business_date = "2026-01-02".into();
        let mut unapproved = cutover_facts();
        unapproved.approved_by = None;
        let mut wrong_currency = cutover_facts();
        wrong_currency.currency = Some("USD".into());
        for (facts, code) in [
            (Some(stale), "PMS_IMPORT_STALE"),
            (Some(mismatch), "PMS_IMPORT_CUTOVER"),
            (Some(unapproved), "PMS_IMPORT_ACCOUNTING"),
            (Some(wrong_currency), "PMS_IMPORT_ACCOUNTING"),
            (None, "PMS_NOT_FOUND"),
        ] {
            let mut repo = Fake {
                cutover: facts,
                ..Fake::default()
            };
            let error = preview(&actor(), &raw(valid_report()), "key", &mut repo)
                .await
                .unwrap_err();
            assert_eq!(error.code, code);
            assert_eq!(repo.cutover_calls, 1);
            assert!(repo.previews.is_empty());
            assert_eq!(repo.ledgers, 0);
        }
    }

    #[tokio::test]
    async fn preview_replay_bypasses_the_cutover_gate() {
        let mut repo = Fake {
            // Even a missing property must not gate an exact replay.
            cutover: None,
            receipt: Some(StoredImportReceipt {
                request_hash: "hash".into(),
                result: Some(json!({"id": "b", "state": "preview", "version": 1})),
            }),
            ..Fake::default()
        };
        let result = preview(&actor(), &raw(valid_report()), "key", &mut repo)
            .await
            .unwrap();
        assert_eq!(result["id"], "b");
        assert_eq!(result["report"]["canApprove"], true);
        assert_eq!(repo.cutover_calls, 0);
        assert_eq!(repo.snapshot_calls, 0, "a replay never re-simulates");
        assert!(repo.previews.is_empty());
        assert_eq!(repo.ledgers, 0);
    }

    fn approve_raw() -> Value {
        json!({"userId": "user", "expectedVersion": 1, "openingJournalId": null, "now": 1, "id": "b"})
    }

    /// The transitional direct-fact shape without `expectedVersion`.
    fn approve_raw_without_version() -> Value {
        json!({"userId": "user", "openingJournalId": null, "now": 1, "id": "b"})
    }

    fn applied_raw() -> Value {
        json!({"now": 1, "id": "b"})
    }

    /// The legitimate apply shape: `expectedVersion` is the approved batch
    /// version the applier saw.
    fn applied_raw_with_version(expected_version: i64) -> Value {
        json!({"now": 1, "id": "b", "expectedVersion": expected_version})
    }

    /// A batch carrying its Finance approver, as the TS
    /// `batch.approved_by` check requires before applying.
    fn approved_batch(state: BatchState, version: i64) -> BatchFacts {
        let mut batch = batch(state, version);
        batch.approved_by = Some("reviewer".into());
        batch
    }

    #[tokio::test]
    async fn approve_passes_the_gate_from_the_stored_batch_facts() {
        let mut repo = Fake {
            batch: Some(batch(BatchState::Preview, 1)),
            cutover: Some(cutover_facts()),
            ..Fake::default()
        };
        let result = approve(&actor(), &approve_raw(), "key", &mut repo)
            .await
            .unwrap();
        assert_eq!(result["id"], "b");
        assert_eq!(result["state"], "approved");
        assert_eq!(result["version"], 2);
        assert_eq!(repo.cutover_calls, 1);
        assert_eq!(repo.same_person_calls, 1);
        assert_eq!(
            repo.snapshot_calls, 1,
            "approve re-simulates the stored definition"
        );
        assert_eq!(repo.ledgers, 1);
        assert_eq!(repo.approves, 1);
        assert_eq!(repo.approve_users, ["user"]);
    }

    #[tokio::test]
    async fn approve_cutover_gate_rejects_a_stale_batch_definition() {
        let mut stale = cutover_facts();
        stale.property_version = 2;
        let mut repo = Fake {
            batch: Some(batch(BatchState::Preview, 1)),
            cutover: Some(stale),
            ..Fake::default()
        };
        let error = approve(&actor(), &approve_raw(), "key", &mut repo)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PMS_IMPORT_STALE");
        assert_eq!(repo.cutover_calls, 1);
        assert_eq!(repo.same_person_calls, 0);
        assert_eq!(repo.ledgers, 0);
        assert_eq!(repo.approves, 0);
    }

    /// TS precedence (`application/import.ts:330`): `checkCutover` runs
    /// before the batch version/state comparison, so a gate failure wins
    /// over the state error when both would fail.
    #[tokio::test]
    async fn approve_cutover_gate_wins_over_wrong_state() {
        let mut stale = cutover_facts();
        stale.property_version = 2;
        let mut repo = Fake {
            batch: Some(batch(BatchState::Applied, 3)),
            cutover: Some(stale),
            ..Fake::default()
        };
        let error = approve(&actor(), &approve_raw(), "key", &mut repo)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PMS_IMPORT_STALE");
        assert_eq!(repo.cutover_calls, 1);
        assert_eq!(repo.same_person_calls, 0);
        assert_eq!(repo.ledgers, 0);
        assert_eq!(repo.approves, 0);

        // With the gate and the expected version passing, the batch state
        // still rejects: TS reports this as PMS_IMPORT_STALE
        // (`batch.version !== expected || state !== 'preview'`).
        let mut repo = Fake {
            batch: Some(batch(BatchState::Approved, 1)),
            cutover: Some(cutover_facts()),
            ..Fake::default()
        };
        let error = approve(&actor(), &approve_raw(), "key", &mut repo)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PMS_IMPORT_STALE");
        assert_eq!(repo.cutover_calls, 1);
        assert_eq!(repo.same_person_calls, 0);
        assert_eq!(repo.ledgers, 0);
        assert_eq!(repo.approves, 0);

        // The transitional shape without `expectedVersion` keeps the
        // planner transition guard and its PMS_IMPORT_STATE code.
        let mut repo = Fake {
            batch: Some(batch(BatchState::Applied, 3)),
            cutover: Some(cutover_facts()),
            ..Fake::default()
        };
        let error = approve(&actor(), &approve_raw_without_version(), "key", &mut repo)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PMS_IMPORT_STATE");
        assert_eq!(repo.cutover_calls, 1);
        assert_eq!(repo.same_person_calls, 0);
        assert_eq!(repo.ledgers, 0);
        assert_eq!(repo.approves, 0);
    }

    /// TS order (`application/import.ts:331-334`): a version mismatch is
    /// stale even when the approver is also the creator — the stale check
    /// wins and the independence probe is never consulted.
    #[tokio::test]
    async fn approve_expected_version_mismatch_is_stale_before_independence() {
        let mut repo = Fake {
            batch: Some(batch(BatchState::Preview, 1)),
            cutover: Some(cutover_facts()),
            same_person: true,
            ..Fake::default()
        };
        let mut raw = approve_raw();
        raw["expectedVersion"] = json!(2);
        let error = approve(&actor(), &raw, "key", &mut repo).await.unwrap_err();
        assert_eq!(error.code, "PMS_IMPORT_STALE");
        assert_eq!(repo.cutover_calls, 1);
        assert_eq!(repo.same_person_calls, 0);
        assert_eq!(repo.ledgers, 0);
        assert_eq!(repo.approves, 0);
    }

    /// Finance approval must be independent of the preparer: when the SQL
    /// `iam_same_person` probe matches the composition actor against the
    /// batch creator (a shared person/alias), approve is 403 and writes
    /// nothing.
    #[tokio::test]
    async fn approve_by_the_creator_is_independent_forbidden() {
        let mut repo = Fake {
            batch: Some(batch(BatchState::Preview, 1)),
            cutover: Some(cutover_facts()),
            same_person: true,
            ..Fake::default()
        };
        let error = approve(&actor(), &approve_raw(), "key", &mut repo)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PMS_IMPORT_INDEPENDENT");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(repo.cutover_calls, 1);
        assert_eq!(repo.same_person_calls, 1);
        assert_eq!(repo.ledgers, 0);
        assert_eq!(repo.approves, 0);

        // The transitional shape enforces independence too, after its
        // transition guard (state is preview here, so it passes to the probe).
        let mut repo = Fake {
            batch: Some(batch(BatchState::Preview, 1)),
            cutover: Some(cutover_facts()),
            same_person: true,
            ..Fake::default()
        };
        let error = approve(&actor(), &approve_raw_without_version(), "key", &mut repo)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PMS_IMPORT_INDEPENDENT");
        assert_eq!(repo.same_person_calls, 1);
        assert_eq!(repo.approves, 0);
    }

    /// A forged caller-supplied `userId` fact never becomes `approved_by`:
    /// the write binds the composition actor, as the TS flow binds
    /// `actor.userId`.
    #[tokio::test]
    async fn approve_binds_the_actor_not_the_caller_supplied_user() {
        let mut repo = Fake {
            batch: Some(batch(BatchState::Preview, 1)),
            cutover: Some(cutover_facts()),
            ..Fake::default()
        };
        let mut raw = approve_raw();
        raw["userId"] = json!("forged-user");
        let result = approve(&actor(), &raw, "key", &mut repo).await.unwrap();
        assert_eq!(result["state"], "approved");
        assert_eq!(repo.approve_users, ["user"]);
    }

    /// Replay precedes batch load, the cutover gate, the stale check and
    /// the independence probe (existing preview replay precedence, extended
    /// to approve): an exact replay answers even for a now-applied batch
    /// whose creator is the actor.
    #[tokio::test]
    async fn approve_replay_bypasses_gate_stale_and_independence() {
        let mut repo = Fake {
            batch: Some(batch(BatchState::Applied, 3)),
            cutover: None,
            same_person: true,
            receipt: Some(StoredImportReceipt {
                request_hash: "hash".into(),
                result: Some(json!({"id": "b", "state": "approved", "version": 2})),
            }),
            ..Fake::default()
        };
        let result = approve(&actor(), &approve_raw(), "key", &mut repo)
            .await
            .unwrap();
        assert_eq!(result["state"], "approved");
        assert_eq!(result["version"], 2);
        assert_eq!(repo.cutover_calls, 0);
        assert_eq!(repo.same_person_calls, 0);
        assert_eq!(repo.ledgers, 0);
        assert_eq!(repo.approves, 0);
    }

    /// TS precedence (`application/import.ts:353`): as in approve, the
    /// gate failure wins over the applied transition's state error.
    #[tokio::test]
    async fn applied_cutover_gate_wins_over_wrong_state() {
        let mut mismatch = cutover_facts();
        mismatch.business_date = "2026-01-02".into();
        let mut repo = Fake {
            batch: Some(batch(BatchState::Preview, 1)),
            cutover: Some(mismatch),
            ..Fake::default()
        };
        let error = applied(&actor(), &applied_raw(), "key", &mut repo)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PMS_IMPORT_CUTOVER");
        assert_eq!(repo.cutover_calls, 1);
        assert_eq!(repo.ledgers, 0);
        assert_eq!(repo.applieds, 0);

        // With the gate passing, the transition check still rejects. This
        // legacy shape sends no `expectedVersion`, so the planner guard
        // keeps its `PMS_IMPORT_STATE` code in this post-gate position.
        let mut repo = Fake {
            batch: Some(batch(BatchState::Preview, 1)),
            cutover: Some(cutover_facts()),
            ..Fake::default()
        };
        let error = applied(&actor(), &applied_raw(), "key", &mut repo)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PMS_IMPORT_STATE");
        assert_eq!(repo.cutover_calls, 1);
        assert_eq!(repo.ledgers, 0);
        assert_eq!(repo.applieds, 0);
    }

    #[tokio::test]
    async fn applied_passes_the_gate_from_the_stored_batch_facts() {
        let mut repo = Fake {
            batch: Some(approved_batch(BatchState::Approved, 2)),
            cutover: Some(cutover_facts()),
            ..Fake::default()
        };
        let result = applied(&actor(), &applied_raw_with_version(2), "key", &mut repo)
            .await
            .unwrap();
        assert_eq!(result["id"], "b");
        assert_eq!(result["state"], "applied");
        assert_eq!(result["version"], 3);
        assert_eq!(result["propertyId"], "p");
        assert_eq!(result["propertyVersion"], 2);
        assert_eq!(repo.cutover_calls, 1);
        assert_eq!(
            repo.snapshot_calls, 1,
            "applied re-simulates the stored definition"
        );
        // Empty definition: write context + (empty) persist, no links, then
        // the ledger, the property bump and the batch transition.
        assert_eq!(
            repo.order,
            ["write_context", "persist", "ledger", "property", "applied"]
        );
        assert_eq!(repo.ledgers, 1);
        assert_eq!(repo.properties, 1);
        assert_eq!(repo.applieds, 1);
    }

    #[tokio::test]
    async fn applied_cutover_gate_rejects_a_cutover_mismatch() {
        let mut mismatch = cutover_facts();
        mismatch.business_date = "2026-01-02".into();
        let mut repo = Fake {
            batch: Some(batch(BatchState::Approved, 2)),
            cutover: Some(mismatch),
            ..Fake::default()
        };
        let error = applied(&actor(), &applied_raw(), "key", &mut repo)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PMS_IMPORT_CUTOVER");
        assert_eq!(repo.cutover_calls, 1);
        assert_eq!(repo.ledgers, 0);
        assert_eq!(repo.applieds, 0);
    }

    #[tokio::test]
    async fn applied_missing_batch_is_rejected_before_the_cutover_gate() {
        let mut repo = Fake::default();
        let error = applied(&actor(), &applied_raw(), "key", &mut repo)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PMS_IMPORT_NOT_FOUND");
        assert_eq!(repo.cutover_calls, 0);
        assert_eq!(repo.ledgers, 0);
        assert_eq!(repo.applieds, 0);
    }

    /// TS approval check (`application/import.ts:354`): a stale
    /// `expectedVersion` is `PMS_IMPORT_APPROVAL` even when the batch is
    /// otherwise approved — after the cutover gate, before any write.
    #[tokio::test]
    async fn applied_stale_expected_version_is_approval_rejected() {
        let mut repo = Fake {
            batch: Some(approved_batch(BatchState::Approved, 2)),
            cutover: Some(cutover_facts()),
            ..Fake::default()
        };
        let error = applied(&actor(), &applied_raw_with_version(1), "key", &mut repo)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PMS_IMPORT_APPROVAL");
        assert_eq!(
            error.message,
            "Finance must approve this unchanged preview before applying it."
        );
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(repo.cutover_calls, 1);
        assert_eq!(repo.ledgers, 0);
        assert_eq!(repo.applieds, 0);
    }

    /// Wrong state with a matching version is the same TS approval check:
    /// only an `approved` batch may be applied.
    #[tokio::test]
    async fn applied_wrong_state_is_approval_rejected() {
        let mut repo = Fake {
            batch: Some(approved_batch(BatchState::Preview, 1)),
            cutover: Some(cutover_facts()),
            ..Fake::default()
        };
        let error = applied(&actor(), &applied_raw_with_version(1), "key", &mut repo)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PMS_IMPORT_APPROVAL");
        assert_eq!(
            error.message,
            "Finance must approve this unchanged preview before applying it."
        );
        assert_eq!(repo.cutover_calls, 1);
        assert_eq!(repo.ledgers, 0);
        assert_eq!(repo.applieds, 0);
    }

    /// An approved batch with no Finance approver recorded cannot be
    /// applied, even when the version matches.
    #[tokio::test]
    async fn applied_missing_approved_by_is_approval_rejected() {
        let mut repo = Fake {
            batch: Some(batch(BatchState::Approved, 2)),
            cutover: Some(cutover_facts()),
            ..Fake::default()
        };
        let error = applied(&actor(), &applied_raw_with_version(2), "key", &mut repo)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PMS_IMPORT_APPROVAL");
        assert_eq!(
            error.message,
            "Finance must approve this unchanged preview before applying it."
        );
        assert_eq!(repo.cutover_calls, 1);
        assert_eq!(repo.ledgers, 0);
        assert_eq!(repo.applieds, 0);
    }

    /// Replay precedes batch load, the cutover gate and the approval check:
    /// an exact replay answers even for a stale, unapproved batch behind a
    /// failing gate.
    #[tokio::test]
    async fn applied_replay_bypasses_gate_and_approval_check() {
        let mut repo = Fake {
            batch: Some(batch(BatchState::Preview, 1)),
            cutover: None,
            receipt: Some(StoredImportReceipt {
                request_hash: "hash".into(),
                result: Some(json!({"id": "b", "state": "applied", "version": 3})),
            }),
            ..Fake::default()
        };
        let result = applied(&actor(), &applied_raw_with_version(99), "key", &mut repo)
            .await
            .unwrap();
        assert_eq!(result["state"], "applied");
        assert_eq!(result["version"], 3);
        assert_eq!(repo.cutover_calls, 0);
        assert_eq!(repo.ledgers, 0);
        assert_eq!(repo.applieds, 0);
    }

    /// The transitional direct-fact shape without `expectedVersion` keeps
    /// the planner transition guard and its `PMS_IMPORT_STATE` code, still
    /// requires the recorded approver, and still applies a genuinely
    /// approved batch (the planner advances its stored version).
    #[tokio::test]
    async fn applied_legacy_without_version_keeps_transition_guard_and_approver_check() {
        let mut repo = Fake {
            batch: Some(approved_batch(BatchState::Approved, 2)),
            cutover: Some(cutover_facts()),
            ..Fake::default()
        };
        let result = applied(&actor(), &applied_raw(), "key", &mut repo)
            .await
            .unwrap();
        assert_eq!(result["state"], "applied");
        assert_eq!(result["version"], 3);
        assert_eq!(repo.cutover_calls, 1);
        assert_eq!(repo.ledgers, 1);
        assert_eq!(repo.applieds, 1);

        let mut repo = Fake {
            batch: Some(approved_batch(BatchState::Preview, 1)),
            cutover: Some(cutover_facts()),
            ..Fake::default()
        };
        let error = applied(&actor(), &applied_raw(), "key", &mut repo)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PMS_IMPORT_STATE");
        assert_eq!(repo.cutover_calls, 1);
        assert_eq!(repo.ledgers, 0);
        assert_eq!(repo.applieds, 0);

        let mut repo = Fake {
            batch: Some(batch(BatchState::Approved, 2)),
            cutover: Some(cutover_facts()),
            ..Fake::default()
        };
        let error = applied(&actor(), &applied_raw(), "key", &mut repo)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PMS_IMPORT_APPROVAL");
        assert_eq!(repo.cutover_calls, 1);
        assert_eq!(repo.ledgers, 0);
        assert_eq!(repo.applieds, 0);
    }

    /// One-room/one-stay definition whose rows simulate cleanly over an
    /// empty snapshot (advance 500 in the totals).
    fn full_definition() -> Value {
        json!({
            "propertyId": "p", "expectedVersion": 1, "cutoverDate": "2026-01-01",
            "source": "legacy", "currency": "THB",
            "roomTypes": [{"key": "std", "name": "Standard", "capacity": 2}],
            "rooms": [{"key": "r1", "number": "101", "typeKey": "std"}],
            "rates": [{"key": "base", "name": "Base", "typeKey": "std",
                       "from": "2026-01-01", "to": "2026-12-31", "priceMinor": 100000}],
            "guests": [{"key": "g1", "name": "Guest One"}],
            "reservations": [{"key": "res1", "guestKey": "g1", "typeKey": "std", "rateKey": "base",
                              "roomKey": "r1", "arrival": "2026-01-02", "departure": "2026-01-05",
                              "adults": 1, "state": "reserved",
                              "opening": {"due": 0, "advance": 500, "advanceTax": 0, "deposit": 0}}]
        })
    }

    /// The caller-supplied report matching `full_definition` counts/totals.
    fn full_caller_report(rooms: i64, errors: Value) -> Value {
        let can_approve = errors.as_array().is_some_and(|rows| rows.is_empty());
        json!({
            "errors": errors,
            "counts": {"roomTypes": 1, "rooms": rooms, "rates": 1, "guests": 1, "reservations": 1},
            "totals": {"due": 0, "advance": 500, "advanceTax": 0, "deposit": 0},
            "canApprove": can_approve
        })
    }

    fn raw_full(definition: Value, report: Value) -> Value {
        json!({
            "batchId": "b", "companyId": "company", "propertyId": "p",
            "cutoverDate": "2026-01-01", "expectedVersion": 1,
            "definitionJson": definition.to_string(), "reportJson": report.to_string(),
            "userId": "user", "now": 1, "now2": 1
        })
    }

    /// A definition whose second room repeats room number `101`: a
    /// collect-class simulation error (`rooms.r2`).
    fn duplicate_room_definition() -> Value {
        let mut definition = full_definition();
        definition["rooms"] = json!([
            {"key": "r1", "number": "101", "typeKey": "std"},
            {"key": "r2", "number": "101", "typeKey": "std"}
        ]);
        definition
    }

    fn batch_with_definition(state: BatchState, version: i64, definition: &Value) -> BatchFacts {
        let mut batch = batch(state, version);
        batch.definition_json = definition.to_string();
        batch
    }

    /// Preview persists the simulation's own report, cross-checked
    /// against the definition, in the existing response shape.
    #[tokio::test]
    async fn preview_simulates_and_persists_the_simulated_report() {
        let mut repo = Fake {
            cutover: Some(cutover_facts()),
            ..Fake::default()
        };
        let result = preview(
            &actor(),
            &raw_full(full_definition(), full_caller_report(1, json!([]))),
            "key",
            &mut repo,
        )
        .await
        .unwrap();
        assert_eq!(result["id"], "b");
        assert_eq!(result["state"], "preview");
        assert_eq!(result["version"], 1);
        assert_eq!(result["report"]["canApprove"], true);
        assert_eq!(result["report"]["errors"], json!([]));
        assert_eq!(result["report"]["counts"]["reservations"], 1);
        assert_eq!(result["report"]["totals"]["advance"], 500);
        assert_eq!(repo.cutover_calls, 1);
        assert_eq!(repo.snapshot_calls, 1);
        assert_eq!(repo.ledgers, 1);
        assert_eq!(repo.previews.len(), 1);
        let stored: Value = serde_json::from_str(&repo.previews[0]).unwrap();
        assert_eq!(
            stored, result["report"],
            "persisted report equals the returned one"
        );
    }

    /// Collect-class rows do not fail preview: the simulated errors are
    /// persisted (with `canApprove` false) for the approver to correct.
    #[tokio::test]
    async fn preview_collect_class_errors_persist_the_simulated_report() {
        let mut repo = Fake {
            cutover: Some(cutover_facts()),
            ..Fake::default()
        };
        let result = preview(
            &actor(),
            &raw_full(
                duplicate_room_definition(),
                full_caller_report(2, json!([])),
            ),
            "key",
            &mut repo,
        )
        .await
        .unwrap();
        assert_eq!(result["state"], "preview");
        assert_eq!(result["report"]["canApprove"], false);
        assert_eq!(result["report"]["errors"][0]["row"], "rooms.r2");
        assert_eq!(
            result["report"]["errors"][0]["code"],
            "PMS_ROOM_NUMBER_EXISTS"
        );
        assert_eq!(repo.snapshot_calls, 1);
        assert_eq!(repo.ledgers, 1);
        assert_eq!(repo.previews.len(), 1);
        let stored: Value = serde_json::from_str(&repo.previews[0]).unwrap();
        assert_eq!(stored, result["report"]);
    }

    /// Abort-class rows (a missing `existingId` record) fail the whole
    /// preview: no report is persisted and nothing is written.
    #[tokio::test]
    async fn preview_abort_class_fails_the_whole_preview_without_a_report() {
        let mut definition = full_definition();
        definition["guests"][0]["existingId"] = json!("missing-guest");
        let mut repo = Fake {
            cutover: Some(cutover_facts()),
            ..Fake::default()
        };
        let error = preview(
            &actor(),
            &raw_full(definition, full_caller_report(1, json!([]))),
            "key",
            &mut repo,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PMS_RECORD_NOT_FOUND");
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(repo.cutover_calls, 1);
        assert_eq!(repo.snapshot_calls, 1);
        assert_eq!(repo.ledgers, 0);
        assert!(repo.previews.is_empty());
    }

    /// Approve re-simulates the stored definition as the preparer and
    /// blocks on a non-approvable report (`PMS_IMPORT_ERRORS`), before
    /// any write; abort-class failures fail the approval outright.
    #[tokio::test]
    async fn approve_re_simulation_gates_on_can_approve() {
        let mut repo = Fake {
            batch: Some(batch_with_definition(
                BatchState::Preview,
                1,
                &duplicate_room_definition(),
            )),
            cutover: Some(cutover_facts()),
            ..Fake::default()
        };
        let error = approve(&actor(), &approve_raw(), "key", &mut repo)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PMS_IMPORT_ERRORS");
        assert_eq!(error.message, "Correct all preview errors before approval.");
        assert_eq!(repo.snapshot_calls, 1);
        assert_eq!(repo.same_person_calls, 1);
        assert_eq!(repo.ledgers, 0);
        assert_eq!(repo.approves, 0);

        let mut definition = full_definition();
        definition["guests"][0]["existingId"] = json!("missing-guest");
        let mut repo = Fake {
            batch: Some(batch_with_definition(BatchState::Preview, 1, &definition)),
            cutover: Some(cutover_facts()),
            ..Fake::default()
        };
        let error = approve(&actor(), &approve_raw(), "key", &mut repo)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PMS_RECORD_NOT_FOUND");
        assert_eq!(repo.snapshot_calls, 1);
        assert_eq!(repo.ledgers, 0);
        assert_eq!(repo.approves, 0);
    }

    /// Applied re-simulates identically (as `batch.created_by`) and
    /// blocks on a non-approvable report before any write.
    #[tokio::test]
    async fn applied_re_simulation_gates_on_can_approve() {
        let mut batch =
            batch_with_definition(BatchState::Approved, 2, &duplicate_room_definition());
        batch.approved_by = Some("reviewer".into());
        let mut repo = Fake {
            batch: Some(batch),
            cutover: Some(cutover_facts()),
            ..Fake::default()
        };
        let error = applied(&actor(), &applied_raw_with_version(2), "key", &mut repo)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PMS_IMPORT_ERRORS");
        assert_eq!(error.message, "Preview contains errors.");
        assert_eq!(repo.snapshot_calls, 1);
        assert!(repo.order.is_empty(), "a gated apply writes nothing");
        assert!(repo.persisted.is_empty());
        assert_eq!(repo.ledgers, 0);
        assert_eq!(repo.properties, 0);
        assert_eq!(repo.applieds, 0);
    }

    fn record(id: &str, kind: &str, data: Value) -> PmsRecord {
        PmsRecord {
            id: id.to_owned(),
            kind: kind.to_owned(),
            version: 1,
            updated_at: 1,
            data,
        }
    }

    /// The delta is exactly the new/changed simulated records, in snapshot
    /// order — the retained `persistPmsRecords` selection.
    #[test]
    fn record_delta_selects_only_new_or_changed_records() {
        let initial = vec![
            record("a", "guest", json!({"name": "Same"})),
            record("b", "guest", json!({"name": "Before"})),
        ];
        let simulated = vec![
            record("a", "guest", json!({"name": "Same"})),
            record("b", "guest", json!({"name": "After"})),
            record("c", "entry", json!({"total": 5})),
        ];
        let delta = record_delta(&initial, &simulated);
        let ids: Vec<&str> = delta.iter().map(|record| record.id.as_str()).collect();
        assert_eq!(ids, ["b", "c"]);
    }

    /// A definition with all three opening pockets (due needs its Finance
    /// invoice id), journal-stamped, over an empty snapshot.
    fn stamped_definition() -> Value {
        let mut definition = full_definition();
        definition["reservations"][0]["opening"] =
            json!({"due": 700, "advance": 500, "advanceTax": 0, "deposit": 300});
        definition["reservations"][0]["openingInvoiceId"] = json!("inv-1");
        definition
    }

    fn applied_batch(definition: &Value) -> BatchFacts {
        let mut batch = batch_with_definition(BatchState::Approved, 2, definition);
        batch.approved_by = Some("reviewer".into());
        batch.opening_journal_id = Some("journal-1".into());
        batch
    }

    /// The full TS apply order (`application/import.ts:360-379`): write
    /// context, journal stamp, record delta persist, then per link the
    /// party and the per-entry payment/balance/document writes, then the
    /// ledger, property bump and batch transition — returning the exact
    /// retained result shape.
    #[tokio::test]
    async fn applied_orchestrates_the_retained_write_order_and_result_shape() {
        let mut repo = Fake {
            batch: Some(applied_batch(&stamped_definition())),
            cutover: Some(cutover_facts()),
            ..Fake::default()
        };
        let result = applied(&actor(), &applied_raw_with_version(2), "key", &mut repo)
            .await
            .unwrap();
        assert_eq!(
            result,
            json!({"id": "b", "state": "applied", "version": 3, "propertyId": "p", "propertyVersion": 2})
        );
        assert_eq!(
            repo.order,
            [
                "write_context",
                "persist",
                "party", //
                "balance",
                "document", //
                "payment",
                "balance",
                "document", //
                "payment",
                "balance",
                "document", //
                "ledger",
                "property",
                "applied",
            ]
        );

        let guest_account = repo
            .persisted
            .iter()
            .find(|record| record.kind == "guest_account")
            .unwrap()
            .clone();
        let guest_id = guest_account.data["guestId"].as_str().unwrap().to_owned();
        let party_id = format!("pms-guest-{guest_id}");
        assert_eq!(
            repo.parties,
            [(
                party_id.clone(),
                format!("PMS-{guest_id}"),
                "Guest One".to_owned()
            )]
        );

        // Every persisted opening entry carries the journal stamp.
        let entries: Vec<&PmsRecord> = repo
            .persisted
            .iter()
            .filter(|record| record.kind == "entry")
            .collect();
        assert_eq!(entries.len(), 3);
        for entry in &entries {
            assert_eq!(entry.data["reference"], "b");
            assert_eq!(entry.data["originalId"], "journal-1");
        }

        let due_id = opening_entry_id("b", "res1", "due");
        let advance_id = opening_entry_id("b", "res1", "advance");
        let deposit_id = opening_entry_id("b", "res1", "deposit");
        let advance_payment = opening_payment_id("b", "res1", "advance");
        let deposit_payment = opening_payment_id("b", "res1", "deposit");
        assert_eq!(
            repo.payments,
            [
                (
                    advance_payment.clone(),
                    party_id.clone(),
                    format!("OPENING-{advance_id}"),
                    500,
                    Some("journal-1".to_owned()),
                ),
                (
                    deposit_payment.clone(),
                    party_id.clone(),
                    format!("OPENING-{deposit_id}"),
                    300,
                    Some("journal-1".to_owned()),
                ),
            ]
        );
        assert_eq!(
            repo.balances,
            [
                (
                    "res1".to_owned(),
                    guest_account.id.clone(),
                    due_id.clone(),
                    ImportPocket::Due,
                    700,
                    None,
                    Some("inv-1".to_owned()),
                ),
                (
                    "res1".to_owned(),
                    guest_account.id.clone(),
                    advance_id.clone(),
                    ImportPocket::Advance,
                    500,
                    Some(advance_payment.clone()),
                    None,
                ),
                (
                    "res1".to_owned(),
                    guest_account.id.clone(),
                    deposit_id.clone(),
                    ImportPocket::Deposit,
                    300,
                    Some(deposit_payment.clone()),
                    None,
                ),
            ]
        );

        assert_eq!(repo.documents.len(), 3);
        let expected_finance = [
            Some("inv-1".to_owned()),
            Some(advance_payment),
            Some(deposit_payment),
        ];
        let expected_amounts = [700, 500, 300];
        for (index, (id, finance_id, snapshot_json)) in repo.documents.iter().enumerate() {
            assert_eq!(finance_id, &expected_finance[index]);
            let snapshot: Value = serde_json::from_str(snapshot_json).unwrap();
            assert_eq!(snapshot["property"]["name"], "Riverside");
            assert_eq!(snapshot["property"]["country"], "TH");
            assert_eq!(snapshot["property"]["currency"], "THB");
            assert_eq!(snapshot["property"]["branchId"], "north");
            assert_eq!(snapshot["guest"]["name"], "Guest One");
            assert_eq!(snapshot["guestAccount"]["guestId"], guest_id);
            assert_eq!(snapshot["entries"].as_array().unwrap().len(), 1);
            assert_eq!(snapshot["entries"][0]["data"]["originalId"], "journal-1");
            assert_eq!(snapshot["amount"], expected_amounts[index]);
            assert_eq!(snapshot["businessDate"], "2026-01-01");
            assert_eq!(snapshot["issuedBy"], "maker");
            assert_eq!(snapshot["accountingRevision"], 7);
            assert_eq!(snapshot["openingJournalId"], "journal-1");
            assert_eq!(
                id,
                &opening_document_id(&entries[index].id),
                "document id is id(entryId, \"document\")"
            );
        }
        assert_eq!(repo.ledgers, 1);
        assert_eq!(repo.properties, 1);
        assert_eq!(repo.applieds, 1);
    }

    /// An unchanged pre-existing record is not re-persisted, and with no
    /// opening journal the retained stamp writes the empty string.
    #[tokio::test]
    async fn applied_delta_skips_unchanged_records_and_stamps_empty_journal() {
        let mut definition = full_definition();
        definition["guests"][0]["existingId"] = json!("guest-existing");
        let mut batch = batch_with_definition(BatchState::Approved, 2, &definition);
        batch.approved_by = Some("reviewer".into());
        let mut repo = Fake {
            batch: Some(batch),
            cutover: Some(cutover_facts()),
            records: vec![record(
                "guest-existing",
                "guest",
                json!({"id": "guest-existing", "name": "Guest One"}),
            )],
            ..Fake::default()
        };
        let result = applied(&actor(), &applied_raw_with_version(2), "key", &mut repo)
            .await
            .unwrap();
        assert_eq!(result["state"], "applied");
        assert!(
            !repo
                .persisted
                .iter()
                .any(|record| record.id == "guest-existing"),
            "the unchanged existing guest is not in the persisted delta"
        );
        let entry = repo
            .persisted
            .iter()
            .find(|record| record.kind == "entry")
            .unwrap();
        assert_eq!(entry.data["originalId"], "", "no journal stamps empty");
        assert_eq!(
            repo.parties,
            [(
                "pms-guest-guest-existing".to_owned(),
                "PMS-guest-existing".to_owned(),
                "Guest One".to_owned(),
            )]
        );
    }

    /// A failure mid-apply (the opening payment write) aborts the command:
    /// no balance/document for that entry and no ledger, property bump or
    /// batch transition afterwards.
    #[tokio::test]
    async fn applied_failure_aborts_before_ledger_property_and_transition() {
        let mut repo = Fake {
            batch: Some(applied_batch(&full_definition())),
            cutover: Some(cutover_facts()),
            fail_payment: true,
            ..Fake::default()
        };
        let error = applied(&actor(), &applied_raw_with_version(2), "key", &mut repo)
            .await
            .unwrap_err();
        assert_eq!(error.code, "TEST_PAYMENT_FAILED");
        assert_eq!(repo.order, ["write_context", "persist", "party", "payment"]);
        assert!(repo.balances.is_empty());
        assert!(repo.documents.is_empty());
        assert_eq!(repo.ledgers, 0);
        assert_eq!(repo.properties, 0);
        assert_eq!(repo.applieds, 0);
    }
}
