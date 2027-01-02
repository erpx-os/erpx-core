//! Native R3 RFQ owner query and create/act write use cases.
//!
//! The query path is read-only with no transaction boundary and no
//! idempotency key. The write path mirrors the retained TypeScript
//! application exactly: purchase gate, receipt replay before any fresh
//! write, source/setup validation, then the guarded insert/update family and
//! the command receipt/audit/outbox evidence in the same caller-owned
//! serializable unit. Composition supplies the actor, the purchased-package
//! admission ahead of this port, the caller-owned Holding connection and the
//! cross-owner staging (Records quotation source and version authority,
//! Files evidence binding, Collaboration notification); the adapter owns SQL.
use crate::domain::native_r3_rfq::{
    assert_rfq_setup, current_offers, current_request_version, fingerprint, idempotency_conflict,
    incomplete_receipt, independent_rfq_reviewer, invalid_receipt, map_rfq_demand, not_found,
    operation_for_action, prepare_rfq_offer, rfq_changed, rfq_demand, source_blocked, today,
    validate_detail, validate_workspace, RfqActionCommand, RfqActor, RfqAuthority, RfqConfigFact,
    RfqDemand, RfqOfferCommand, RfqProductFact, RfqRecordReceipt, RfqSource, RfqSupplierFact,
    RfqWarehouseFact, OPERATION_CREATE,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, TimestampMillis};
use serde_json::{json, Value};
use sqlx::PgConnection;
use std::{future::Future, pin::Pin};

pub type RfqFuture<'a, T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

/// The single owner read port. Each method returns the exact owner-owned JSON
/// facts; the command writes stay a composition/workflow responsibility.
pub trait RfqReadRepository: Send {
    type Error: From<BusinessError> + Send;

    fn workspace<'a>(
        &'a mut self,
        company: &'a CompanyId,
        branch: Option<&'a str>,
        department: Option<&'a str>,
    ) -> RfqFuture<'a, Value, Self::Error>;

    fn detail<'a>(
        &'a mut self,
        company: &'a CompanyId,
        branch: Option<&'a str>,
        department: Option<&'a str>,
        id: &'a str,
    ) -> RfqFuture<'a, Value, Self::Error>;
}

/// Project the bounded RFQ workspace for the selected work context.
pub async fn rfq_workspace<R: RfqReadRepository>(
    actor: &RfqActor,
    repository: &mut R,
    now: TimestampMillis,
) -> Result<Value, R::Error> {
    actor.require_read(now)?;
    let mut data = repository
        .workspace(&actor.company_id, actor.branch_id.as_deref(), actor.department_id.as_deref())
        .await?;
    validate_workspace(&data)?;
    if let Some(object) = data.as_object_mut() {
        object.insert("canPrepare".into(), json!(actor.can_purchase()));
    }
    Ok(data)
}

/// Project the bounded RFQ detail for one id in the selected work context.
pub async fn rfq_detail<R: RfqReadRepository>(
    actor: &RfqActor,
    repository: &mut R,
    now: TimestampMillis,
    id: &str,
) -> Result<Value, R::Error> {
    actor.require_read(now)?;
    let mut data = repository
        .detail(&actor.company_id, actor.branch_id.as_deref(), actor.department_id.as_deref(), id)
        .await?;
    validate_detail(&data)?;
    let can_prepare = actor.can_purchase();
    let blocked = data.get("sourceBlocked").and_then(Value::as_bool).unwrap_or(false);
    let rfq = data.get("rfq").cloned().unwrap_or(Value::Null);
    let offers: Vec<Value> = data
        .get("offers")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let can_approve = can_prepare
        && actor.can_approve()
        && independent_rfq_reviewer(&rfq, &offers, |candidate| actor.same_person(candidate))
        && !blocked;
    let settle_existing = match data.get("purchase") {
        None => true,
        Some(purchase) => purchase
            .get("settleExisting")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    };
    let can_cancel = rfq_can_cancel(actor, &rfq, settle_existing);
    let version = current_request_version(&rfq, data.get("sourceState"), can_prepare);
    if let Some(object) = data.as_object_mut() {
        object.insert("canPrepare".into(), json!(can_prepare));
        object.insert("canApprove".into(), json!(can_approve));
        object.insert("canCancel".into(), json!(can_cancel));
        object.insert("currentRequestVersion".into(), json!(version));
    }
    Ok(data)
}

fn rfq_can_cancel(actor: &RfqActor, rfq: &Value, settle_existing: bool) -> bool {
    if !actor.can_purchase() || !settle_existing {
        return false;
    }
    match row_text(rfq, "status").as_str() {
        "collecting" | "review" => true,
        "approved" => {
            actor.can_approve() && !actor.same_person(&row_text(rfq, "created_by"))
        }
        _ => false,
    }
}

/// Stored command receipt row, exactly as the retained replay reads it.
#[derive(Clone, Debug)]
pub struct StoredRfqReceipt {
    pub operation: String,
    pub actor_id: String,
    pub record_id: String,
    pub request_fingerprint: String,
    pub authority_json: Option<String>,
    pub result_json: Option<String>,
}

/// Receipt/audit/outbox commit facts for one RFQ command. `branch_id` and
/// `department_id` are the retained commit scope (warehouse/source scope on
/// create, the RFQ row scope on act).
#[derive(Clone, Debug)]
pub struct RfqCommitPlan {
    pub key: String,
    pub operation: String,
    pub company_id: CompanyId,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub actor_id: String,
    pub assignment_id: String,
    pub now: TimestampMillis,
}

/// Binds for the retained `procurement_stmt_13` RFQ insert.
#[derive(Clone, Debug)]
pub struct RfqInsertPlan {
    pub id: String,
    pub department_id: Option<String>,
    pub warehouse_id: String,
    pub currency: String,
    pub title: String,
    pub demand_evidence: String,
    pub needed_date: String,
    pub source_request_id: Option<String>,
    pub source_request_version: Option<i64>,
    pub source_evidence_version: Option<i64>,
    pub source_items_json: Option<String>,
}

/// Binds for the retained `procurement_stmt_15` offer insert.
#[derive(Clone, Debug)]
pub struct RfqOfferInsertPlan {
    pub offer_id: String,
    pub rfq_id: String,
    pub supplier_id: String,
    pub rfq_version: i64,
    pub reference: String,
    pub evidence: String,
    pub arrival_date: String,
    pub valid_until: String,
    pub currency: String,
    pub subtotal: i64,
    pub tax: i64,
}

pub struct RfqOfferLineInsert<'a> {
    pub offer_id: &'a str,
    pub index: usize,
    pub line_id: &'a str,
    pub price_minor: i64,
    pub tax_bps: i64,
    pub subtotal: i64,
    pub tax: i64,
}

pub struct RfqEventInsert<'a> {
    pub actor: &'a RfqActor,
    pub key: &'a str,
    pub id: &'a str,
    pub version: i64,
    pub action: &'a str,
    pub evidence: &'a str,
    pub offer_id: Option<&'a str>,
    pub now: TimestampMillis,
}

/// Owner persistence for the RFQ writes. Every method runs on the caller's
/// serializable Holding transaction; `verify_*` methods are the retained
/// assertion guards and return `false` on a miss (the application maps the
/// miss to `RFQ_CHANGED` and the caller discards the unit).
pub trait RfqWriteRepository: Send {
    type Error: From<BusinessError> + Send;

    fn receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> RfqFuture<'a, Option<StoredRfqReceipt>, Self::Error>;

    fn configuration<'a>(
        &'a mut self,
        actor: &'a RfqActor,
    ) -> RfqFuture<'a, Option<RfqConfigFact>, Self::Error>;

    fn warehouse<'a>(
        &'a mut self,
        actor: &'a RfqActor,
        id: &'a str,
    ) -> RfqFuture<'a, Option<RfqWarehouseFact>, Self::Error>;

    fn product<'a>(
        &'a mut self,
        actor: &'a RfqActor,
        id: &'a str,
    ) -> RfqFuture<'a, Option<RfqProductFact>, Self::Error>;

    fn supplier<'a>(
        &'a mut self,
        actor: &'a RfqActor,
        id: &'a str,
        currency: &'a str,
    ) -> RfqFuture<'a, Option<RfqSupplierFact>, Self::Error>;

    /// Assembled detail facts (RFQ row, lines, offers, raw source state and
    /// the pure `current`/`sourceBlocked` overlay), scoped to the actor.
    fn detail_facts<'a>(
        &'a mut self,
        actor: &'a RfqActor,
        id: &'a str,
    ) -> RfqFuture<'a, Option<Value>, Self::Error>;

    fn verify_version_guard<'a>(
        &'a mut self,
        actor: &'a RfqActor,
        id: &'a str,
        version: i64,
        status: &'a str,
    ) -> RfqFuture<'a, bool, Self::Error>;

    fn verify_warehouse_guard<'a>(
        &'a mut self,
        actor: &'a RfqActor,
        warehouse: &'a RfqWarehouseFact,
    ) -> RfqFuture<'a, bool, Self::Error>;

    fn verify_product_guard<'a>(
        &'a mut self,
        actor: &'a RfqActor,
        product: &'a RfqProductFact,
    ) -> RfqFuture<'a, bool, Self::Error>;

    fn verify_supplier_guard<'a>(
        &'a mut self,
        actor: &'a RfqActor,
        supplier: &'a RfqSupplierFact,
        currency: &'a str,
    ) -> RfqFuture<'a, bool, Self::Error>;

    fn verify_request_approval_guard<'a>(
        &'a mut self,
        actor: &'a RfqActor,
        request_id: &'a str,
        evidence_version: i64,
        items_json: &'a str,
    ) -> RfqFuture<'a, bool, Self::Error>;

    fn insert_rfq<'a>(
        &'a mut self,
        actor: &'a RfqActor,
        warehouse_branch_id: &'a str,
        plan: &'a RfqInsertPlan,
        now: TimestampMillis,
    ) -> RfqFuture<'a, (), Self::Error>;

    fn insert_line<'a>(
        &'a mut self,
        rfq_id: &'a str,
        demand: &'a RfqDemand,
    ) -> RfqFuture<'a, (), Self::Error>;

    fn insert_offer<'a>(
        &'a mut self,
        actor: &'a RfqActor,
        plan: &'a RfqOfferInsertPlan,
        now: TimestampMillis,
    ) -> RfqFuture<'a, (), Self::Error>;

    fn insert_offer_line<'a>(
        &'a mut self,
        line: &'a RfqOfferLineInsert<'a>,
    ) -> RfqFuture<'a, (), Self::Error>;

    fn apply_submit<'a>(
        &'a mut self,
        actor: &'a RfqActor,
        id: &'a str,
        offer_id: &'a str,
        reason: &'a str,
    ) -> RfqFuture<'a, (), Self::Error>;

    fn apply_approve<'a>(
        &'a mut self,
        actor: &'a RfqActor,
        id: &'a str,
    ) -> RfqFuture<'a, (), Self::Error>;

    fn apply_return<'a>(&'a mut self, id: &'a str) -> RfqFuture<'a, (), Self::Error>;

    fn apply_status<'a>(
        &'a mut self,
        id: &'a str,
        status: &'a str,
        now: TimestampMillis,
    ) -> RfqFuture<'a, (), Self::Error>;

    fn insert_event<'a>(
        &'a mut self,
        event: &'a RfqEventInsert<'a>,
    ) -> RfqFuture<'a, (), Self::Error>;

    fn insert_receipt<'a>(
        &'a mut self,
        plan: &'a RfqCommitPlan,
        request_fingerprint: &'a str,
        record_id: &'a str,
        result_json: &'a str,
        authority_json: &'a str,
    ) -> RfqFuture<'a, bool, Self::Error>;

    fn audit<'a>(
        &'a mut self,
        plan: &'a RfqCommitPlan,
        receipt: &'a RfqRecordReceipt,
        authority_json: &'a str,
    ) -> RfqFuture<'a, (), Self::Error>;

    fn outbox<'a>(
        &'a mut self,
        plan: &'a RfqCommitPlan,
        receipt: &'a RfqRecordReceipt,
        authority_json: &'a str,
    ) -> RfqFuture<'a, (), Self::Error>;

    /// The caller transaction's own connection, lent reborrowed to the
    /// cross-owner staging hooks so every hook runs on the same
    /// connection and commits or rolls back with this repository.
    /// Connection-free repositories (fakes) return `None` and staging
    /// runs its plain hooks instead.
    fn staging_connection(&mut self) -> Option<&mut PgConnection> {
        None
    }
}

/// Records version-authority token (the retained `requestVersionGuard`
/// binds: request id, Company, version, state, evidence version).
#[derive(Clone, Debug)]
pub struct RfqSourceAuthority {
    pub request_id: String,
    pub company_id: String,
    pub version: i64,
    pub state: String,
    pub evidence_version: i64,
}

/// Files evidence-binding token (the retained `prepareAttachmentBinding`
/// target/version/command facts for the `supplier_quotation` binding).
#[derive(Clone, Debug)]
pub struct RfqEvidenceBinding {
    pub target_id: String,
    pub offer_id: String,
    pub expected_version: i64,
    pub command_id: String,
    pub attachment_set_ids: Vec<String>,
}

/// Files `supplier_quotation` attachment-binding port, run on the RFQ
/// write unit's own connection. Mirrors the retained TypeScript
/// `prepareAttachmentBinding(db, actor, {attachmentSetIds,
/// bindingContract: {targetType: "procurement_rfq",
/// bindingType: "procurement_rfq_offer", contexts: [{purposeKey:
/// "supplier_quotation", componentKind: "action", componentRef:
/// "supplier-offer"}]}, targetId, expectedTargetVersion, commandId,
/// bindingId})` from `adapters/rfqs.ts`, split at the exact retained
/// commit positions in `act_offer`:
///
/// - `prepare_evidence_on` validates and authorizes every set before
///   any write: deduped 1–20 sets scoped to the RFQ's Company, each
///   `target_type = "procurement_rfq"` with `target_id = binding.
///   target_id`, matching the `supplier_quotation` / `action` /
///   `supplier-offer` context, still `draft`, prepared against
///   `binding.expected_version`, with at least the required count of
///   `available` (scan-passed) links, and the target authorized for
///   bind (`commerce.purchase`). It returns the normalized binding
///   (deduped ids) the guards and steps then consume.
/// - `stage_evidence_guards_on` re-asserts the set/link guards
///   (legacy-writer, target-version, set-state and link-checksum
///   guards) at the retained position before the supplier guard and
///   the offer insert.
/// - `stage_evidence_steps_on` binds at the retained position after
///   the offer lines: links bound under `bindingType
///   "procurement_rfq_offer"` / `bindingId = binding.offer_id`, sets
///   marked bound, and the `set.bound` event with the manifest.
///
/// The implementation executes only on the supplied connection inside
/// the caller's serializable unit; it never opens a connection or
/// transaction of its own. Company scope is re-derived from the RFQ
/// row (`binding.target_id`) on that connection, since the binding
/// carries no company or actor facts.
pub trait RfqEvidenceBindingPort: Send + Sync {
    fn prepare_evidence_on<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        binding: &'a RfqEvidenceBinding,
    ) -> RfqFuture<'a, RfqEvidenceBinding, PgTransactionError<BusinessError>>;

    fn stage_evidence_guards_on<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        binding: &'a RfqEvidenceBinding,
    ) -> RfqFuture<'a, (), PgTransactionError<BusinessError>>;

    fn stage_evidence_steps_on<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        binding: &'a RfqEvidenceBinding,
    ) -> RfqFuture<'a, (), PgTransactionError<BusinessError>>;
}

/// Collaboration RFQ notice port, run on the RFQ write unit's own
/// connection at the retained notify position (after the event
/// insert, before the receipt/audit/outbox commit evidence, on
/// create, offer and every transition).
///
/// Retained TypeScript semantics (`nativeRfqNotification` →
/// Collaboration `rfq_notification_statement`): one
/// `staff_notifications` row per recipient with
/// `id = "{key}-{user_id}"`, `company_id` / `record_id` /
/// `record_version` / `created_at` taken from the current RFQ row
/// (`company_id`, `id`, `version`, `updated_at` on this connection,
/// not the TS placeholder version 1), `record_type =
/// "procurement_rfq"`, message "Supplier quotation review changed:
/// review the next action", `ON CONFLICT DO NOTHING`. Recipients are
/// the user ids of active IAM assignments in the RFQ's Company whose
/// role allows `commerce.purchase` and whose scope is holding, the
/// RFQ's branch, or the RFQ's department. `actor` is the
/// proof-derived [`RfqActor`] (Company scope authority); `key` is the
/// command idempotency key. The implementation reads the RFQ row and
/// the IAM assignments and inserts the rows only on the supplied
/// connection inside the caller's serializable unit.
pub trait RfqNoticePort: Send + Sync {
    fn notify_rfq_on<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a RfqActor,
        rfq_id: &'a str,
        key: &'a str,
    ) -> RfqFuture<'a, (), PgTransactionError<BusinessError>>;
}

/// Cross-owner staging for the RFQ writes. Composition must supply the
/// Records quotation-source port, the Records/service source authority, the
/// Files attachment binding and the Collaboration notification fan-out;
/// every hook runs inside the same caller-owned transaction at the exact
/// retained commit position.
pub trait RfqWriteStaging: Send {
    type Error: From<BusinessError> + Send;

    /// Retained purchased-package admission (`withProcurementPurchasedCommand`)
    /// for this operation, run first inside the same unit by the Pg backend.
    fn admit<'a>(
        &'a mut self,
        actor: &'a RfqActor,
        operation: &'a str,
        key: &'a str,
    ) -> RfqFuture<'a, (), Self::Error>;

    fn quotation_source<'a>(
        &'a mut self,
        actor: &'a RfqActor,
        request_id: &'a str,
    ) -> RfqFuture<'a, RfqSource, Self::Error>;

    fn prepare_source<'a>(
        &'a mut self,
        source: &'a RfqSource,
        key: &'a str,
    ) -> RfqFuture<'a, RfqSourceAuthority, Self::Error>;

    fn stage_source_authority<'a>(
        &'a mut self,
        authority: &'a RfqSourceAuthority,
    ) -> RfqFuture<'a, (), Self::Error>;

    fn prepare_evidence<'a>(
        &'a mut self,
        binding: &'a RfqEvidenceBinding,
    ) -> RfqFuture<'a, RfqEvidenceBinding, Self::Error>;

    fn stage_evidence_guards<'a>(
        &'a mut self,
        binding: &'a RfqEvidenceBinding,
    ) -> RfqFuture<'a, (), Self::Error>;

    fn stage_evidence_steps<'a>(
        &'a mut self,
        binding: &'a RfqEvidenceBinding,
    ) -> RfqFuture<'a, (), Self::Error>;

    fn notify_rfq<'a>(
        &'a mut self,
        actor: &'a RfqActor,
        rfq_id: &'a str,
        key: &'a str,
    ) -> RfqFuture<'a, (), Self::Error>;

    /// Same-connection variants, run on the backend unit's own
    /// connection (lent by [`RfqWriteRepository::staging_connection`])
    /// instead of any connection captured inside the staging value.
    /// The defaults delegate to the plain hooks, so connection-free
    /// staging keeps its existing behavior; Pg staging overrides these
    /// to run every hook inside the RFQ write transaction.
    fn admit_on<'a>(
        &'a mut self,
        _connection: &'a mut PgConnection,
        actor: &'a RfqActor,
        operation: &'a str,
        key: &'a str,
    ) -> RfqFuture<'a, (), Self::Error> {
        self.admit(actor, operation, key)
    }

    fn quotation_source_on<'a>(
        &'a mut self,
        _connection: &'a mut PgConnection,
        actor: &'a RfqActor,
        request_id: &'a str,
    ) -> RfqFuture<'a, RfqSource, Self::Error> {
        self.quotation_source(actor, request_id)
    }

    fn stage_source_authority_on<'a>(
        &'a mut self,
        _connection: &'a mut PgConnection,
        authority: &'a RfqSourceAuthority,
    ) -> RfqFuture<'a, (), Self::Error> {
        self.stage_source_authority(authority)
    }

    fn prepare_evidence_on<'a>(
        &'a mut self,
        _connection: &'a mut PgConnection,
        binding: &'a RfqEvidenceBinding,
    ) -> RfqFuture<'a, RfqEvidenceBinding, Self::Error> {
        self.prepare_evidence(binding)
    }

    fn stage_evidence_guards_on<'a>(
        &'a mut self,
        _connection: &'a mut PgConnection,
        binding: &'a RfqEvidenceBinding,
    ) -> RfqFuture<'a, (), Self::Error> {
        self.stage_evidence_guards(binding)
    }

    fn stage_evidence_steps_on<'a>(
        &'a mut self,
        _connection: &'a mut PgConnection,
        binding: &'a RfqEvidenceBinding,
    ) -> RfqFuture<'a, (), Self::Error> {
        self.stage_evidence_steps(binding)
    }

    fn notify_rfq_on<'a>(
        &'a mut self,
        _connection: &'a mut PgConnection,
        actor: &'a RfqActor,
        rfq_id: &'a str,
        key: &'a str,
    ) -> RfqFuture<'a, (), Self::Error> {
        self.notify_rfq(actor, rfq_id, key)
    }
}

fn authority_matches(saved: &str, current: &RfqAuthority) -> bool {
    serde_json::from_str::<RfqAuthority>(saved).is_ok_and(|saved| saved == *current)
}

fn replay(
    stored: Option<StoredRfqReceipt>,
    actor: &RfqActor,
    record_id: &str,
    request_fingerprint: &str,
    operation: &str,
) -> Result<Option<RfqRecordReceipt>, BusinessError> {
    let Some(stored) = stored else {
        return Ok(None);
    };
    if stored.operation != operation
        || stored.actor_id != actor.user_id
        || stored.record_id != record_id
        || stored.request_fingerprint != request_fingerprint
    {
        return Err(idempotency_conflict());
    }
    let Some(authority) = stored.authority_json else {
        return Err(invalid_receipt());
    };
    if !authority_matches(&authority, &RfqAuthority::from_actor(actor)) {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "WORK_CONTEXT_CHANGED",
            "Your work role changed. Reload and review before retrying.",
        ));
    }
    let Some(result) = stored.result_json else {
        return Err(incomplete_receipt());
    };
    let receipt: RfqRecordReceipt = serde_json::from_str(&result).map_err(|_| invalid_receipt())?;
    if receipt.id != record_id || receipt.version < 1 {
        return Err(invalid_receipt());
    }
    Ok(Some(receipt))
}

async fn commit_evidence<R: RfqWriteRepository>(
    repository: &mut R,
    plan: &RfqCommitPlan,
    receipt: &RfqRecordReceipt,
    request_fingerprint: &str,
    authority_json: &str,
) -> Result<(), R::Error> {
    if !repository
        .insert_receipt(
            plan,
            request_fingerprint,
            &receipt.id,
            &serde_json::to_string(receipt).map_err(|_| invalid_receipt())?,
            authority_json,
        )
        .await?
    {
        return Err(idempotency_conflict().into());
    }
    repository.audit(plan, receipt, authority_json).await?;
    repository.outbox(plan, receipt, authority_json).await?;
    Ok(())
}

/// Retained purchased-package admission, on the unit connection when
/// the repository lends one. The Pg backend builds its repository
/// before admitting so admission shares the write transaction.
pub(crate) async fn admit_on_unit<R, S>(
    repository: &mut R,
    staging: &mut S,
    actor: &RfqActor,
    operation: &str,
    key: &str,
) -> Result<(), R::Error>
where
    R: RfqWriteRepository,
    S: RfqWriteStaging<Error = R::Error>,
{
    match repository.staging_connection() {
        Some(connection) => staging.admit_on(connection, actor, operation, key).await,
        None => staging.admit(actor, operation, key).await,
    }
}

async fn quotation_source_on_unit<R, S>(
    repository: &mut R,
    staging: &mut S,
    actor: &RfqActor,
    request_id: &str,
) -> Result<RfqSource, R::Error>
where
    R: RfqWriteRepository,
    S: RfqWriteStaging<Error = R::Error>,
{
    match repository.staging_connection() {
        Some(connection) => staging.quotation_source_on(connection, actor, request_id).await,
        None => staging.quotation_source(actor, request_id).await,
    }
}

async fn source_authority_on_unit<R, S>(
    repository: &mut R,
    staging: &mut S,
    authority: &RfqSourceAuthority,
) -> Result<(), R::Error>
where
    R: RfqWriteRepository,
    S: RfqWriteStaging<Error = R::Error>,
{
    match repository.staging_connection() {
        Some(connection) => staging.stage_source_authority_on(connection, authority).await,
        None => staging.stage_source_authority(authority).await,
    }
}

async fn prepare_evidence_on_unit<R, S>(
    repository: &mut R,
    staging: &mut S,
    binding: &RfqEvidenceBinding,
) -> Result<RfqEvidenceBinding, R::Error>
where
    R: RfqWriteRepository,
    S: RfqWriteStaging<Error = R::Error>,
{
    match repository.staging_connection() {
        Some(connection) => staging.prepare_evidence_on(connection, binding).await,
        None => staging.prepare_evidence(binding).await,
    }
}

async fn evidence_guards_on_unit<R, S>(
    repository: &mut R,
    staging: &mut S,
    binding: &RfqEvidenceBinding,
) -> Result<(), R::Error>
where
    R: RfqWriteRepository,
    S: RfqWriteStaging<Error = R::Error>,
{
    match repository.staging_connection() {
        Some(connection) => staging.stage_evidence_guards_on(connection, binding).await,
        None => staging.stage_evidence_guards(binding).await,
    }
}

async fn evidence_steps_on_unit<R, S>(
    repository: &mut R,
    staging: &mut S,
    binding: &RfqEvidenceBinding,
) -> Result<(), R::Error>
where
    R: RfqWriteRepository,
    S: RfqWriteStaging<Error = R::Error>,
{
    match repository.staging_connection() {
        Some(connection) => staging.stage_evidence_steps_on(connection, binding).await,
        None => staging.stage_evidence_steps(binding).await,
    }
}

async fn notify_on_unit<R, S>(
    repository: &mut R,
    staging: &mut S,
    actor: &RfqActor,
    rfq_id: &str,
    key: &str,
) -> Result<(), R::Error>
where
    R: RfqWriteRepository,
    S: RfqWriteStaging<Error = R::Error>,
{
    match repository.staging_connection() {
        Some(connection) => staging.notify_rfq_on(connection, actor, rfq_id, key).await,
        None => staging.notify_rfq(actor, rfq_id, key).await,
    }
}

fn commit_plan(
    actor: &RfqActor,
    key: &str,
    operation: &str,
    branch_id: Option<String>,
    department_id: Option<String>,
    now: TimestampMillis,
) -> RfqCommitPlan {
    RfqCommitPlan {
        key: key.to_owned(),
        operation: operation.to_owned(),
        company_id: actor.company_id.clone(),
        branch_id,
        department_id,
        actor_id: actor.user_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        now,
    }
}

fn row_text(row: &Value, key: &str) -> String {
    match row.get(key) {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        _ => String::new(),
    }
}

/// Retained `createRfq`/`create` use case. Composition runs the retained
/// purchased-package admission (`withProcurementPurchasedCommand`) ahead of
/// this port in the same unit.
pub async fn rfq_create<R: RfqWriteRepository, S: RfqWriteStaging<Error = R::Error>>(
    actor: &RfqActor,
    repository: &mut R,
    staging: &mut S,
    raw: &Value,
    key: &str,
    now: TimestampMillis,
) -> Result<RfqRecordReceipt, R::Error> {
    let input = crate::domain::native_r3_rfq::RfqCreateCommand::parse(raw)?;
    actor.require_purchase(now)?;
    let id = format!("rfq-{key}");
    let request_fingerprint = fingerprint(OPERATION_CREATE, &id, raw);
    if let Some(receipt) = replay(
        repository.receipt(key).await?,
        actor,
        &id,
        &request_fingerprint,
        OPERATION_CREATE,
    )? {
        return Ok(receipt);
    }
    let source = match &input.request_id {
        Some(request_id) => Some(quotation_source_on_unit(repository, staging, actor, request_id).await?),
        None => None,
    };
    let mut config = None;
    if let Some(source) = &source {
        let changed = input.request_version != Some(source.request.version)
            || (!source.request.currency.is_empty() && {
                let current = repository.configuration(actor).await?;
                config = current;
                source.request.currency
                    != config.as_ref().map(|row| row.currency.as_str()).unwrap_or("")
            });
        if changed {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "RFQ_REQUEST_CHANGED",
                "Refresh the approved requisition and use its currency.",
            )
            .into());
        }
    }
    let mapped = map_rfq_demand(&input, source.as_ref())?;
    let warehouse = repository.warehouse(actor, &input.warehouse_id).await?;
    if config.is_none() {
        config = repository.configuration(actor).await?;
    }
    assert_rfq_setup(&input, source.as_ref(), warehouse.as_ref(), config.as_ref())?;
    let (warehouse, config) = (
        warehouse.expect("setup checked"),
        config.expect("setup checked"),
    );
    let authority = match &source {
        Some(source) => Some(staging.prepare_source(source, key).await?),
        None => None,
    };
    let mut demands = Vec::with_capacity(input.lines.len());
    for (ordinal, line) in input.lines.iter().enumerate() {
        let product = repository.product(actor, &line.product_id).await?;
        let mapping = mapped.get(ordinal).cloned();
        demands.push(rfq_demand(line, product, ordinal, mapping)?);
    }
    let department_id = source
        .as_ref()
        .map(|source| source.request.department_id.clone())
        .unwrap_or_else(|| actor.department_id.clone());
    let plan = RfqInsertPlan {
        id: id.clone(),
        department_id: department_id.clone(),
        warehouse_id: input.warehouse_id.clone(),
        currency: config.currency.clone(),
        title: input.title.clone(),
        demand_evidence: input.demand_evidence.clone(),
        needed_date: input.needed_date.clone(),
        source_request_id: source.as_ref().map(|source| source.request.id.clone()),
        source_request_version: source.as_ref().map(|source| source.request.version),
        source_evidence_version: source.as_ref().map(|source| source.request.evidence_version),
        source_items_json: source.as_ref().map(|source| source.request.items_json.clone()),
    };
    repository.insert_rfq(actor, &warehouse.branch_id, &plan, now).await?;
    if !repository.verify_warehouse_guard(actor, &warehouse).await? {
        return Err(rfq_changed().into());
    }
    if let Some(authority) = &authority {
        source_authority_on_unit(repository, staging, authority).await?;
    }
    for demand in &demands {
        if !repository.verify_product_guard(actor, &demand.product).await? {
            return Err(rfq_changed().into());
        }
        repository.insert_line(&id, demand).await?;
    }
    repository
        .insert_event(&RfqEventInsert {
            actor,
            key,
            id: &id,
            version: 1,
            action: "create",
            evidence: &input.demand_evidence,
            offer_id: None,
            now,
        })
        .await?;
    notify_on_unit(repository, staging, actor, &id, key).await?;
    let receipt = RfqRecordReceipt { id: id.clone(), version: 1, status: None };
    let plan = commit_plan(
        actor,
        key,
        OPERATION_CREATE,
        Some(warehouse.branch_id.clone()),
        department_id,
        now,
    );
    let authority_json = serde_json::to_string(&RfqAuthority::from_actor(actor))
        .map_err(|_| invalid_receipt())?;
    commit_evidence(repository, &plan, &receipt, &request_fingerprint, &authority_json).await?;
    Ok(receipt)
}

async fn verify_version<R: RfqWriteRepository>(
    repository: &mut R,
    actor: &RfqActor,
    id: &str,
    version: i64,
    status: &str,
) -> Result<(), R::Error> {
    if !repository.verify_version_guard(actor, id, version, status).await? {
        return Err(rfq_changed().into());
    }
    Ok(())
}

async fn verify_request_approval<R: RfqWriteRepository>(
    repository: &mut R,
    actor: &RfqActor,
    rfq: &Value,
) -> Result<(), R::Error> {
    let request_id = row_text(rfq, "request_id");
    if request_id.is_empty() {
        return Ok(());
    }
    let evidence_version = match rfq.get("request_evidence_version") {
        Some(Value::Number(number)) => number.as_i64().unwrap_or(0),
        Some(Value::String(text)) => text.trim().parse().unwrap_or(0),
        _ => 0,
    };
    if !repository
        .verify_request_approval_guard(
            actor,
            &request_id,
            evidence_version,
            &row_text(rfq, "request_items_json"),
        )
        .await?
    {
        return Err(rfq_changed().into());
    }
    Ok(())
}

/// Retained `actRfq`/`act` use case for offer and submit/approve/return/
/// cancel. Composition runs the retained purchased-package admission ahead
/// of this port in the same unit.
pub async fn rfq_act<R: RfqWriteRepository, S: RfqWriteStaging<Error = R::Error>>(
    actor: &RfqActor,
    repository: &mut R,
    staging: &mut S,
    id: &str,
    raw: &Value,
    key: &str,
    now: TimestampMillis,
) -> Result<RfqRecordReceipt, R::Error> {
    let parsed = RfqActionCommand::parse(raw)?;
    actor.require_purchase(now)?;
    let operation = operation_for_action(parsed.action());
    let request_fingerprint = fingerprint(&operation, id, raw);
    if let Some(receipt) = replay(
        repository.receipt(key).await?,
        actor,
        id,
        &request_fingerprint,
        &operation,
    )? {
        return Ok(receipt);
    }
    // Retained `detail()` runs its read gate after the replay check.
    actor.require_read(now)?;
    let data = repository.detail_facts(actor, id).await?.ok_or_else(not_found)?;
    validate_detail(&data)?;
    let rfq = data.get("rfq").cloned().unwrap_or(Value::Null);
    let lines: Vec<Value> = data
        .get("lines")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let offers: Vec<Value> = data
        .get("offers")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let blocked = source_blocked(&rfq, data.get("sourceState"));
    let status = row_text(&rfq, "status");
    let initial_offer = {
        let selected = row_text(&rfq, "selected_offer_id");
        if selected.is_empty() { None } else { Some(selected) }
    };
    if blocked && parsed.action() != "cancel" {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "RFQ_REQUEST_CHANGED",
            "The requisition is no longer approved and ready with the same demand. Resolve the source or cancel this RFQ.",
        )
        .into());
    }
    let today = today(now);
    let branch_id = {
        let branch = row_text(&rfq, "branch_id");
        if branch.is_empty() { None } else { Some(branch) }
    };
    let department_id = {
        let department = row_text(&rfq, "department_id");
        if department.is_empty() { None } else { Some(department) }
    };
    match &parsed {
        RfqActionCommand::Offer(offer) => {
            let authority_json = serde_json::to_string(&RfqAuthority::from_actor(actor))
                .map_err(|_| invalid_receipt())?;
            act_offer(
                actor, repository, staging, key, id, now, &rfq, &lines, offer, &status,
                initial_offer.as_deref(), &today, &request_fingerprint, &authority_json,
                branch_id, department_id,
            )
            .await
        }
        RfqActionCommand::Transition(transition) => {
            let plan = commit_plan(
                actor,
                key,
                &operation,
                branch_id,
                department_id,
                now,
            );
            let authority_json = serde_json::to_string(&RfqAuthority::from_actor(actor))
                .map_err(|_| invalid_receipt())?;
            act_transition(
                actor,
                repository,
                staging,
                &plan,
                &request_fingerprint,
                &authority_json,
                id,
                now,
                &rfq,
                &offers,
                transition,
                &status,
                initial_offer.as_deref(),
                blocked,
                &today,
            )
            .await
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn act_offer<R: RfqWriteRepository, S: RfqWriteStaging<Error = R::Error>>(
    actor: &RfqActor,
    repository: &mut R,
    staging: &mut S,
    key: &str,
    id: &str,
    now: TimestampMillis,
    rfq: &Value,
    lines: &[Value],
    offer: &RfqOfferCommand,
    status: &str,
    initial_offer: Option<&str>,
    today: &str,
    request_fingerprint: &str,
    authority_json: &str,
    branch_id: Option<String>,
    department_id: Option<String>,
) -> Result<RfqRecordReceipt, R::Error> {
    if status != "collecting" {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "RFQ_LOCKED",
            "Return the award to collection before recording another offer.",
        )
        .into());
    }
    let currency = row_text(rfq, "currency");
    let supplier = repository.supplier(actor, &offer.supplier_id, &currency).await?;
    let prepared = prepare_rfq_offer(offer, lines, supplier, today)?;
    let offer_id = format!("rfq-offer-{key}");
    let binding = if offer.attachment_set_ids.is_empty() {
        None
    } else {
        Some(
            prepare_evidence_on_unit(
                repository,
                staging,
                &RfqEvidenceBinding {
                    target_id: id.to_owned(),
                    offer_id: offer_id.clone(),
                    expected_version: offer.expected_version,
                    command_id: key.to_owned(),
                    attachment_set_ids: offer.attachment_set_ids.clone(),
                },
            )
            .await?,
        )
    };
    verify_version(repository, actor, id, offer.expected_version, status).await?;
    verify_request_approval(repository, actor, rfq).await?;
    if let Some(binding) = &binding {
        evidence_guards_on_unit(repository, staging, binding).await?;
    }
    if !repository.verify_supplier_guard(actor, &prepared.supplier, &currency).await? {
        return Err(rfq_changed().into());
    }
    repository
        .insert_offer(
            actor,
            &RfqOfferInsertPlan {
                offer_id: offer_id.clone(),
                rfq_id: id.to_owned(),
                supplier_id: offer.supplier_id.clone(),
                rfq_version: offer.expected_version,
                reference: offer.reference.clone(),
                evidence: offer.evidence.clone(),
                arrival_date: offer.arrival_date.clone(),
                valid_until: offer.valid_until.clone(),
                currency: currency.clone(),
                subtotal: prepared.subtotal,
                tax: prepared.tax,
            },
            now,
        )
        .await?;
    for line in &prepared.lines {
        repository
            .insert_offer_line(&RfqOfferLineInsert {
                offer_id: &offer_id,
                index: line.index,
                line_id: &line.line_id,
                price_minor: line.price_minor,
                tax_bps: line.tax_bps,
                subtotal: line.subtotal,
                tax: line.tax,
            })
            .await?;
    }
    if let Some(binding) = &binding {
        evidence_steps_on_unit(repository, staging, binding).await?;
    }
    repository.apply_status(id, status, now).await?;
    repository
        .insert_event(&RfqEventInsert {
            actor,
            key,
            id,
            version: offer.expected_version + 1,
            action: "offer",
            evidence: &offer.evidence,
            offer_id: initial_offer,
            now,
        })
        .await?;
    notify_on_unit(repository, staging, actor, id, key).await?;
    let receipt = RfqRecordReceipt {
        id: id.to_owned(),
        version: offer.expected_version + 1,
        status: Some(status.to_owned()),
    };
    let plan = commit_plan(
        actor,
        key,
        &operation_for_action("offer"),
        branch_id,
        department_id,
        now,
    );
    commit_evidence(repository, &plan, &receipt, request_fingerprint, authority_json).await?;
    Ok(receipt)
}

#[allow(clippy::too_many_arguments)]
async fn act_transition<R: RfqWriteRepository, S: RfqWriteStaging<Error = R::Error>>(
    actor: &RfqActor,
    repository: &mut R,
    staging: &mut S,
    plan: &RfqCommitPlan,
    request_fingerprint: &str,
    authority_json: &str,
    id: &str,
    now: TimestampMillis,
    rfq: &Value,
    offers: &[Value],
    transition: &crate::domain::native_r3_rfq::RfqTransitionCommand,
    status: &str,
    initial_offer: Option<&str>,
    blocked: bool,
    today: &str,
) -> Result<RfqRecordReceipt, R::Error> {
    let current = current_offers(offers);
    let mut event_offer: Option<String> = initial_offer.map(ToOwned::to_owned);
    let new_status: &str = match transition.action.as_str() {
        "submit" => {
            let chosen = current
                .iter()
                .find(|offer| Some(row_text(offer, "id")) == transition.offer_id);
            if status != "collecting"
                || chosen.is_none_or(|offer| row_text(offer, "valid_until").as_str() < today)
            {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "RFQ_CURRENT_OFFER_REQUIRED",
                    "Select a current unexpired supplier offer while collecting.",
                )
                .into());
            }
            event_offer = transition.offer_id.clone();
            "review"
        }
        "approve" => {
            actor.require_approve(now)?;
            let can_approve = independent_rfq_reviewer(rfq, offers, |candidate| {
                actor.same_person(candidate)
            }) && !blocked;
            if status != "review" || !can_approve {
                return Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "RFQ_INDEPENDENT_APPROVER_REQUIRED",
                    "A different purchasing manager must review the creator, proposer and selected offer recorder.",
                )
                .into());
            }
            let selected = current
                .iter()
                .find(|offer| Some(row_text(offer, "id")) == initial_offer.map(ToOwned::to_owned));
            if selected.is_none_or(|offer| row_text(offer, "valid_until").as_str() < today) {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "RFQ_QUOTE_EXPIRED",
                    "The selected quotation expired. Return it for a replacement.",
                )
                .into());
            }
            "approved"
        }
        "return" => {
            actor.require_approve(now)?;
            if !matches!(status, "review" | "approved") {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "RFQ_RETURN_INVALID",
                    "Only an unconsumed review or award can return to collection.",
                )
                .into());
            }
            event_offer = None;
            "collecting"
        }
        _ => {
            if !matches!(status, "collecting" | "review" | "approved") {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "RFQ_CANCEL_INVALID",
                    "The purchase order owns cancellation after handoff.",
                )
                .into());
            }
            if status == "approved" {
                actor.require_approve(now)?;
                let creator = row_text(rfq, "created_by");
                if actor.same_person(&creator) {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "RFQ_INDEPENDENT_APPROVER_REQUIRED",
                        "A different manager must cancel an approved award.",
                    )
                    .into());
                }
            }
            "cancelled"
        }
    };
    verify_version(repository, actor, id, transition.expected_version, status).await?;
    if transition.action != "cancel" {
        verify_request_approval(repository, actor, rfq).await?;
    }
    match transition.action.as_str() {
        "submit" => {
            repository
                .apply_submit(
                    actor,
                    id,
                    transition.offer_id.as_deref().unwrap_or_default(),
                    &transition.reason,
                )
                .await?;
        }
        "approve" => repository.apply_approve(actor, id).await?,
        "return" => repository.apply_return(id).await?,
        _ => {}
    }
    repository.apply_status(id, new_status, now).await?;
    repository
        .insert_event(&RfqEventInsert {
            actor,
            key: plan.key.as_str(),
            id,
            version: transition.expected_version + 1,
            action: &transition.action,
            evidence: &transition.reason,
            offer_id: event_offer.as_deref(),
            now,
        })
        .await?;
    notify_on_unit(repository, staging, actor, id, plan.key.as_str()).await?;
    let receipt = RfqRecordReceipt {
        id: id.to_owned(),
        version: transition.expected_version + 1,
        status: Some(new_status.to_owned()),
    };
    commit_evidence(repository, plan, &receipt, request_fingerprint, authority_json).await?;
    Ok(receipt)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::native_r3_rfq::RfqActor;
    use erpx_platform_shared_server::public::FailureKind;
    use serde_json::json;

    const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

    fn actor(permissions: &[&str]) -> RfqActor {
        RfqActor {
            user_id: "owner".into(),
            assignment_id: "grant-1".into(),
            company_id: CompanyId::new("company").unwrap(),
            branch_id: Some("branch".into()),
            department_id: None,
            revision: 1,
            assignment_version: 1,
            permissions: permissions.iter().map(|value| (*value).to_owned()).collect(),
            expires_at: NOW.get() + 60_000,
        }
    }

    struct Repo {
        value: Value,
        calls: usize,
    }

    impl RfqReadRepository for Repo {
        type Error = BusinessError;

        fn workspace<'a>(
            &'a mut self,
            _: &'a CompanyId,
            _: Option<&'a str>,
            _: Option<&'a str>,
        ) -> RfqFuture<'a, Value, Self::Error> {
            self.calls += 1;
            let value = self.value.clone();
            Box::pin(async move { Ok(value) })
        }

        fn detail<'a>(
            &'a mut self,
            _: &'a CompanyId,
            _: Option<&'a str>,
            _: Option<&'a str>,
            _: &'a str,
        ) -> RfqFuture<'a, Value, Self::Error> {
            self.calls += 1;
            let value = self.value.clone();
            Box::pin(async move { Ok(value) })
        }
    }

    fn workspace_value() -> Value {
        json!({"rfqs": [], "products": [], "warehouses": [], "suppliers": [], "currency": "THB"})
    }

    #[tokio::test]
    async fn workspace_runs_after_the_read_gate() {
        let mut repo = Repo { value: workspace_value(), calls: 0 };
        let data = rfq_workspace(&actor(&["commerce.read"]), &mut repo, NOW).await.unwrap();
        let mut expected = workspace_value();
        expected
            .as_object_mut()
            .unwrap()
            .insert("canPrepare".into(), json!(false));
        assert_eq!(data, expected);
        assert_eq!(repo.calls, 1);
    }

    #[tokio::test]
    async fn workspace_can_prepare_follows_purchase_permission() {
        let mut repo = Repo { value: workspace_value(), calls: 0 };
        let data = rfq_workspace(&actor(&["commerce.read", "commerce.purchase"]), &mut repo, NOW)
            .await
            .unwrap();
        assert_eq!(data["canPrepare"], json!(true));
    }

    #[tokio::test]
    async fn forbidden_actor_never_runs_sql() {
        let mut repo = Repo { value: workspace_value(), calls: 0 };
        let error = rfq_workspace(&actor(&[]), &mut repo, NOW).await.unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(repo.calls, 0);
    }

    #[tokio::test]
    async fn malformed_projection_is_rejected() {
        let mut repo = Repo { value: json!({"currency": "THB"}), calls: 0 };
        let error = rfq_workspace(&actor(&["commerce.read"]), &mut repo, NOW).await.unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
    }

    #[tokio::test]
    async fn detail_runs_after_the_read_gate() {
        let detail = json!({"rfq": {"id": "rfq-1"}, "lines": [], "offers": [], "offerLines": [], "events": [], "current": [], "sourceBlocked": false});
        let mut repo = Repo { value: detail.clone(), calls: 0 };
        let data = rfq_detail(&actor(&["commerce.read"]), &mut repo, NOW, "rfq-1").await.unwrap();
        let mut expected = detail;
        let object = expected.as_object_mut().unwrap();
        object.insert("canPrepare".into(), json!(false));
        object.insert("canApprove".into(), json!(false));
        object.insert("canCancel".into(), json!(false));
        object.insert("currentRequestVersion".into(), Value::Null);
        assert_eq!(data, expected);
    }

    #[tokio::test]
    async fn detail_returns_full_payload_for_independent_approver() {
        let detail = json!({
            "rfq": {"id": "rfq-1", "status": "approved", "request_id": "req-1", "request_evidence_version": 2, "request_items_json": "[]", "created_by": "maker", "selected_offer_id": "offer-1"},
            "lines": [], "offerLines": [], "events": [], "current": [],
            "offers": [{"id": "offer-1", "supplier_id": "s1", "recorded_by": "recorder"}],
            "sourceBlocked": false,
            "purchase": {"settleExisting": true},
            "sourceState": {"evidence_version": 2, "items_json": "[]", "version": 9}
        });
        let mut repo = Repo { value: detail, calls: 0 };
        let who = actor(&["commerce.read", "commerce.purchase", "commerce.approve"]);
        let data = rfq_detail(&who, &mut repo, NOW, "rfq-1").await.unwrap();
        assert_eq!(data["canPrepare"], json!(true));
        assert_eq!(data["canApprove"], json!(true));
        assert_eq!(data["canCancel"], json!(true));
        assert_eq!(data["currentRequestVersion"], json!(9));
        let mut own_repo = Repo { value: data.clone(), calls: 0 };
        let mut own = actor(&["commerce.read", "commerce.purchase", "commerce.approve"]);
        own.user_id = "maker".into();
        let denied = rfq_detail(&own, &mut own_repo, NOW, "rfq-1").await.unwrap();
        assert_eq!(denied["canApprove"], json!(false));
        assert_eq!(denied["canCancel"], json!(false));
        let mut stale_repo = Repo { value: data, calls: 0 };
        let reader = actor(&["commerce.read"]);
        let read_only = rfq_detail(&reader, &mut stale_repo, NOW, "rfq-1").await.unwrap();
        assert_eq!(read_only["canPrepare"], json!(false));
        assert_eq!(read_only["canCancel"], json!(false));
        assert_eq!(read_only["currentRequestVersion"], Value::Null);
    }

    #[tokio::test]
    async fn detail_can_cancel_matches_the_cancel_act() {
        fn detail(status: &str, created_by: &str, blocked: bool, settle: Option<bool>) -> Value {
            let mut value = json!({
                "rfq": {"id": "rfq-1", "status": status, "created_by": created_by},
                "lines": [], "offers": [], "offerLines": [], "events": [], "current": [],
                "sourceBlocked": blocked
            });
            if let Some(settle) = settle {
                value.as_object_mut().unwrap().insert("purchase".into(), json!({"settleExisting": settle}));
            }
            value
        }
        async fn can_cancel(who: &RfqActor, value: Value) -> Value {
            let mut repo = Repo { value, calls: 0 };
            rfq_detail(who, &mut repo, NOW, "rfq-1").await.unwrap()["canCancel"].clone()
        }
        let buyer = actor(&["commerce.read", "commerce.purchase"]);
        let manager = actor(&["commerce.read", "commerce.purchase", "commerce.approve"]);
        let reader = actor(&["commerce.read"]);
        assert_eq!(can_cancel(&buyer, detail("collecting", "owner", false, None)).await, json!(true));
        assert_eq!(can_cancel(&buyer, detail("review", "owner", true, Some(true))).await, json!(true));
        assert_eq!(can_cancel(&buyer, detail("approved", "maker", false, Some(true))).await, json!(false));
        assert_eq!(can_cancel(&manager, detail("approved", "owner", false, Some(true))).await, json!(false));
        assert_eq!(can_cancel(&manager, detail("approved", "maker", false, Some(true))).await, json!(true));
        assert_eq!(can_cancel(&manager, detail("approved", "maker", false, None)).await, json!(true));
        assert_eq!(can_cancel(&buyer, detail("ordered", "maker", false, Some(true))).await, json!(false));
        assert_eq!(can_cancel(&buyer, detail("cancelled", "maker", false, Some(true))).await, json!(false));
        assert_eq!(can_cancel(&reader, detail("collecting", "maker", false, Some(true))).await, json!(false));
        assert_eq!(can_cancel(&buyer, detail("collecting", "maker", false, Some(false))).await, json!(false));
        assert_eq!(can_cancel(&buyer, detail("collecting", "maker", false, Some(true))).await, json!(true));
        let mut malformed = detail("collecting", "maker", false, Some(true));
        malformed
            .as_object_mut()
            .unwrap()
            .insert("purchase".into(), json!({"settleExisting": "true"}));
        assert_eq!(can_cancel(&buyer, malformed).await, json!(false));
    }

    // --- Write-path fakes -------------------------------------------------

    #[derive(Default)]
    struct WriteRepo {
        stored: Option<StoredRfqReceipt>,
        detail: Option<Value>,
        calls: Vec<String>,
        guard_ok: bool,
        receipt_ok: bool,
    }

    impl WriteRepo {
        fn new() -> Self {
            Self { guard_ok: true, receipt_ok: true, ..Self::default() }
        }
        fn note(&mut self, name: &str) {
            self.calls.push(name.to_owned());
        }
    }

    impl RfqWriteRepository for WriteRepo {
        type Error = BusinessError;

        fn receipt<'a>(&'a mut self, _: &'a str) -> RfqFuture<'a, Option<StoredRfqReceipt>, Self::Error> {
            self.note("receipt");
            let value = self.stored.clone();
            Box::pin(async move { Ok(value) })
        }
        fn configuration<'a>(&'a mut self, _: &'a RfqActor) -> RfqFuture<'a, Option<RfqConfigFact>, Self::Error> {
            self.note("configuration");
            Box::pin(async move { Ok(Some(RfqConfigFact { currency: "THB".into() })) })
        }
        fn warehouse<'a>(&'a mut self, _: &'a RfqActor, _: &'a str) -> RfqFuture<'a, Option<RfqWarehouseFact>, Self::Error> {
            self.note("warehouse");
            Box::pin(async move {
                Ok(Some(RfqWarehouseFact { id: "w1".into(), branch_id: "branch".into(), version: 2 }))
            })
        }
        fn product<'a>(&'a mut self, _: &'a RfqActor, _: &'a str) -> RfqFuture<'a, Option<RfqProductFact>, Self::Error> {
            self.note("product");
            Box::pin(async move {
                Ok(Some(RfqProductFact { id: "p1".into(), name: "Chair".into(), unit: "each".into(), version: 3 }))
            })
        }
        fn supplier<'a>(&'a mut self, _: &'a RfqActor, _: &'a str, _: &'a str) -> RfqFuture<'a, Option<RfqSupplierFact>, Self::Error> {
            self.note("supplier");
            Box::pin(async move { Ok(Some(RfqSupplierFact { id: "s1".into(), version: 4 })) })
        }
        fn detail_facts<'a>(&'a mut self, _: &'a RfqActor, _: &'a str) -> RfqFuture<'a, Option<Value>, Self::Error> {
            self.note("detail_facts");
            let value = self.detail.clone();
            Box::pin(async move { Ok(value) })
        }
        fn verify_version_guard<'a>(&'a mut self, _: &'a RfqActor, _: &'a str, _: i64, _: &'a str) -> RfqFuture<'a, bool, Self::Error> {
            self.note("verify_version_guard");
            let ok = self.guard_ok;
            Box::pin(async move { Ok(ok) })
        }
        fn verify_warehouse_guard<'a>(&'a mut self, _: &'a RfqActor, _: &'a RfqWarehouseFact) -> RfqFuture<'a, bool, Self::Error> {
            self.note("verify_warehouse_guard");
            let ok = self.guard_ok;
            Box::pin(async move { Ok(ok) })
        }
        fn verify_product_guard<'a>(&'a mut self, _: &'a RfqActor, _: &'a RfqProductFact) -> RfqFuture<'a, bool, Self::Error> {
            self.note("verify_product_guard");
            let ok = self.guard_ok;
            Box::pin(async move { Ok(ok) })
        }
        fn verify_supplier_guard<'a>(&'a mut self, _: &'a RfqActor, _: &'a RfqSupplierFact, _: &'a str) -> RfqFuture<'a, bool, Self::Error> {
            self.note("verify_supplier_guard");
            let ok = self.guard_ok;
            Box::pin(async move { Ok(ok) })
        }
        fn verify_request_approval_guard<'a>(&'a mut self, _: &'a RfqActor, _: &'a str, _: i64, _: &'a str) -> RfqFuture<'a, bool, Self::Error> {
            self.note("verify_request_approval_guard");
            let ok = self.guard_ok;
            Box::pin(async move { Ok(ok) })
        }
        fn insert_rfq<'a>(&'a mut self, _: &'a RfqActor, _: &'a str, _: &'a RfqInsertPlan, _: TimestampMillis) -> RfqFuture<'a, (), Self::Error> {
            self.note("insert_rfq");
            Box::pin(async move { Ok(()) })
        }
        fn insert_line<'a>(&'a mut self, _: &'a str, _: &'a RfqDemand) -> RfqFuture<'a, (), Self::Error> {
            self.note("insert_line");
            Box::pin(async move { Ok(()) })
        }
        fn insert_offer<'a>(&'a mut self, _: &'a RfqActor, _: &'a RfqOfferInsertPlan, _: TimestampMillis) -> RfqFuture<'a, (), Self::Error> {
            self.note("insert_offer");
            Box::pin(async move { Ok(()) })
        }
        fn insert_offer_line<'a>(&'a mut self, _: &'a RfqOfferLineInsert<'a>) -> RfqFuture<'a, (), Self::Error> {
            self.note("insert_offer_line");
            Box::pin(async move { Ok(()) })
        }
        fn apply_submit<'a>(&'a mut self, _: &'a RfqActor, _: &'a str, _: &'a str, _: &'a str) -> RfqFuture<'a, (), Self::Error> {
            self.note("apply_submit");
            Box::pin(async move { Ok(()) })
        }
        fn apply_approve<'a>(&'a mut self, _: &'a RfqActor, _: &'a str) -> RfqFuture<'a, (), Self::Error> {
            self.note("apply_approve");
            Box::pin(async move { Ok(()) })
        }
        fn apply_return<'a>(&'a mut self, _: &'a str) -> RfqFuture<'a, (), Self::Error> {
            self.note("apply_return");
            Box::pin(async move { Ok(()) })
        }
        fn apply_status<'a>(&'a mut self, _: &'a str, _: &'a str, _: TimestampMillis) -> RfqFuture<'a, (), Self::Error> {
            self.note("apply_status");
            Box::pin(async move { Ok(()) })
        }
        fn insert_event<'a>(&'a mut self, _: &'a RfqEventInsert<'a>) -> RfqFuture<'a, (), Self::Error> {
            self.note("insert_event");
            Box::pin(async move { Ok(()) })
        }
        fn insert_receipt<'a>(&'a mut self, _: &'a RfqCommitPlan, _: &'a str, _: &'a str, _: &'a str, _: &'a str) -> RfqFuture<'a, bool, Self::Error> {
            self.note("insert_receipt");
            let ok = self.receipt_ok;
            Box::pin(async move { Ok(ok) })
        }
        fn audit<'a>(&'a mut self, _: &'a RfqCommitPlan, _: &'a RfqRecordReceipt, _: &'a str) -> RfqFuture<'a, (), Self::Error> {
            self.note("audit");
            Box::pin(async move { Ok(()) })
        }
        fn outbox<'a>(&'a mut self, _: &'a RfqCommitPlan, _: &'a RfqRecordReceipt, _: &'a str) -> RfqFuture<'a, (), Self::Error> {
            self.note("outbox");
            Box::pin(async move { Ok(()) })
        }
    }

    #[derive(Default)]
    struct Stage {
        calls: Vec<String>,
    }

    impl RfqWriteStaging for Stage {
        type Error = BusinessError;

        fn admit<'a>(&'a mut self, _: &'a RfqActor, _: &'a str, _: &'a str) -> RfqFuture<'a, (), Self::Error> {
            self.calls.push("admit".into());
            Box::pin(async move { Ok(()) })
        }
        fn quotation_source<'a>(&'a mut self, _: &'a RfqActor, _: &'a str) -> RfqFuture<'a, RfqSource, Self::Error> {
            self.calls.push("quotation_source".into());
            Box::pin(async move {
                Ok(RfqSource {
                    request: crate::domain::native_r3_rfq::RfqSourceRequest {
                        id: "req-1".into(), branch_id: "branch".into(), department_id: None,
                        needed_date: Some("2027-02-01".into()), currency: "THB".into(),
                        state: "in_progress".into(), version: 3, evidence_version: 2,
                        items_json: "[]".into(),
                    },
                    items: vec![crate::domain::native_r3_rfq::RfqSourceItem {
                        quantity: "10".into(), unit: "each".into(), requested_milli: 10_000,
                        allocated_milli: 0, remaining_milli: 10_000,
                    }],
                })
            })
        }
        fn prepare_source<'a>(&'a mut self, source: &'a RfqSource, _: &'a str) -> RfqFuture<'a, RfqSourceAuthority, Self::Error> {
            self.calls.push("prepare_source".into());
            let authority = RfqSourceAuthority {
                request_id: source.request.id.clone(),
                company_id: "company".into(),
                version: source.request.version,
                state: source.request.state.clone(),
                evidence_version: source.request.evidence_version,
            };
            Box::pin(async move { Ok(authority) })
        }
        fn stage_source_authority<'a>(&'a mut self, _: &'a RfqSourceAuthority) -> RfqFuture<'a, (), Self::Error> {
            self.calls.push("stage_source_authority".into());
            Box::pin(async move { Ok(()) })
        }
        fn prepare_evidence<'a>(&'a mut self, binding: &'a RfqEvidenceBinding) -> RfqFuture<'a, RfqEvidenceBinding, Self::Error> {
            self.calls.push("prepare_evidence".into());
            let value = binding.clone();
            Box::pin(async move { Ok(value) })
        }
        fn stage_evidence_guards<'a>(&'a mut self, _: &'a RfqEvidenceBinding) -> RfqFuture<'a, (), Self::Error> {
            self.calls.push("stage_evidence_guards".into());
            Box::pin(async move { Ok(()) })
        }
        fn stage_evidence_steps<'a>(&'a mut self, _: &'a RfqEvidenceBinding) -> RfqFuture<'a, (), Self::Error> {
            self.calls.push("stage_evidence_steps".into());
            Box::pin(async move { Ok(()) })
        }
        fn notify_rfq<'a>(&'a mut self, _: &'a RfqActor, _: &'a str, _: &'a str) -> RfqFuture<'a, (), Self::Error> {
            self.calls.push("notify_rfq".into());
            Box::pin(async move { Ok(()) })
        }
    }

    fn purchase_actor() -> RfqActor {
        actor(&["commerce.read", "commerce.purchase", "commerce.approve"])
    }

    fn stored_receipt(operation: &str, record_id: &str, input: &Value, result: Value) -> StoredRfqReceipt {
        let fp = fingerprint(operation, record_id, input);
        StoredRfqReceipt {
            operation: operation.into(),
            actor_id: "owner".into(),
            record_id: record_id.into(),
            request_fingerprint: fp,
            authority_json: Some(
                serde_json::to_string(&RfqAuthority::from_actor(&purchase_actor())).unwrap(),
            ),
            result_json: Some(result.to_string()),
        }
    }

    fn create_input() -> Value {
        json!({
            "title": "Office chairs", "warehouseId": "w1", "neededDate": "2027-02-01",
            "demandEvidence": "New joiners need chairs",
            "lines": [{"productId": "p1", "quantity": "2"}]
        })
    }

    fn detail_value(status: &str) -> Value {
        json!({
            "rfq": {
                "id": "rfq-1", "status": status, "currency": "THB", "branch_id": "branch",
                "department_id": null, "created_by": "creator", "submitted_by": "proposer",
                "selected_offer_id": "o1", "request_id": null,
                "request_evidence_version": null, "request_items_json": null
            },
            "lines": [{"id": "l1", "quantity_milli": 2500}],
            "offers": [{"id": "o1", "supplier_id": "s1", "valid_until": "2999-01-01", "recorded_by": "recorder"}],
            "offerLines": [], "events": [], "current": [], "sourceBlocked": false,
            "sourceState": null
        })
    }

    #[tokio::test]
    async fn create_writes_guarded_family_then_receipt() {
        let mut repo = WriteRepo::new();
        let mut stage = Stage::default();
        let receipt = rfq_create(&purchase_actor(), &mut repo, &mut stage, &create_input(), "key-1", NOW)
            .await
            .unwrap();
        assert_eq!(receipt.id, "rfq-key-1");
        assert_eq!(receipt.version, 1);
        assert_eq!(receipt.status, None);
        assert_eq!(
            repo.calls,
            ["receipt", "warehouse", "configuration", "product", "insert_rfq",
             "verify_warehouse_guard", "verify_product_guard", "insert_line",
             "insert_event", "insert_receipt", "audit", "outbox"]
        );
        assert_eq!(stage.calls, ["notify_rfq"]);
    }

    #[tokio::test]
    async fn create_replay_returns_prior_without_writes() {
        let input = create_input();
        let mut repo = WriteRepo::new();
        repo.stored = Some(stored_receipt(
            OPERATION_CREATE, "rfq-key-1", &input, json!({"id": "rfq-key-1", "version": 1}),
        ));
        let mut stage = Stage::default();
        let receipt = rfq_create(&purchase_actor(), &mut repo, &mut stage, &input, "key-1", NOW)
            .await
            .unwrap();
        assert_eq!(receipt.version, 1);
        assert_eq!(repo.calls, ["receipt"]);
        assert!(stage.calls.is_empty());
    }

    #[tokio::test]
    async fn create_replay_mismatch_is_a_conflict() {
        let mut repo = WriteRepo::new();
        repo.stored = Some(StoredRfqReceipt {
            operation: "procurement.rfq.cancel".into(),
            actor_id: "owner".into(),
            record_id: "rfq-key-1".into(),
            request_fingerprint: "0".into(),
            authority_json: None,
            result_json: None,
        });
        let mut stage = Stage::default();
        let error = rfq_create(&purchase_actor(), &mut repo, &mut stage, &create_input(), "key-1", NOW)
            .await
            .unwrap_err();
        assert_eq!(error.code, "IDEMPOTENCY_CONFLICT");
        assert_eq!(error.kind, FailureKind::Conflict);
    }

    #[tokio::test]
    async fn create_without_source_keeps_null_mapping_and_setup_denials() {
        let mut repo = WriteRepo::new();
        let mut stage = Stage::default();
        let duplicate = json!({
            "title": "Office chairs", "warehouseId": "w1", "neededDate": "2027-02-01",
            "demandEvidence": "New joiners need chairs",
            "lines": [{"productId": "p1", "quantity": "1"}, {"productId": "p1", "quantity": "1"}]
        });
        let error = rfq_create(&purchase_actor(), &mut repo, &mut stage, &duplicate, "key-1", NOW)
            .await
            .unwrap_err();
        assert_eq!(error.code, "RFQ_DUPLICATE_PRODUCT");
        assert!(!repo.calls.contains(&"insert_rfq".to_owned()));
    }

    #[tokio::test]
    async fn act_offer_records_offer_and_bumps_version() {
        let mut repo = WriteRepo::new();
        repo.detail = Some(detail_value("collecting"));
        let mut stage = Stage::default();
        let input = json!({
            "action": "offer", "expectedVersion": 1, "supplierId": "s1",
            "reference": "Quote Q-1", "evidence": "Supplier PDF attached",
            "arrivalDate": "2027-02-10", "validUntil": "2999-01-01",
            "lines": [{"lineId": "l1", "price": "10.00", "taxBps": 700}]
        });
        let receipt = rfq_act(&purchase_actor(), &mut repo, &mut stage, "rfq-1", &input, "act-1", NOW)
            .await
            .unwrap();
        assert_eq!(receipt.version, 2);
        assert_eq!(receipt.status.as_deref(), Some("collecting"));
        assert!(repo.calls.contains(&"insert_offer".to_owned()));
        assert!(repo.calls.contains(&"insert_offer_line".to_owned()));
        assert!(repo.calls.contains(&"apply_status".to_owned()));
        assert!(!repo.calls.contains(&"apply_submit".to_owned()));
    }

    #[tokio::test]
    async fn act_submit_requires_current_unexpired_offer() {
        let mut repo = WriteRepo::new();
        repo.detail = Some(detail_value("collecting"));
        let mut stage = Stage::default();
        let input = json!({
            "action": "submit", "expectedVersion": 2, "offerId": "missing-offer",
            "reason": "Best price and lead time"
        });
        let error = rfq_act(&purchase_actor(), &mut repo, &mut stage, "rfq-1", &input, "act-2", NOW)
            .await
            .unwrap_err();
        assert_eq!(error.code, "RFQ_CURRENT_OFFER_REQUIRED");
    }

    #[tokio::test]
    async fn act_approve_requires_independent_reviewer() {
        let mut repo = WriteRepo::new();
        repo.detail = Some(detail_value("review"));
        let mut stage = Stage::default();
        let mut reviewer = purchase_actor();
        reviewer.user_id = "recorder".into();
        reviewer.assignment_id = "grant-2".into();
        let input = json!({
            "action": "approve", "expectedVersion": 3, "reason": "Reviewed comparison"
        });
        let error = rfq_act(&reviewer, &mut repo, &mut stage, "rfq-1", &input, "act-3", NOW)
            .await
            .unwrap_err();
        assert_eq!(error.code, "RFQ_INDEPENDENT_APPROVER_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
    }

    #[tokio::test]
    async fn act_cancel_blocks_creator_of_approved_award() {
        let mut repo = WriteRepo::new();
        repo.detail = Some(detail_value("approved"));
        let mut stage = Stage::default();
        let mut creator = purchase_actor();
        creator.user_id = "creator".into();
        creator.assignment_id = "grant-3".into();
        let input = json!({
            "action": "cancel", "expectedVersion": 4, "reason": "No longer needed"
        });
        let error = rfq_act(&creator, &mut repo, &mut stage, "rfq-1", &input, "act-4", NOW)
            .await
            .unwrap_err();
        assert_eq!(error.code, "RFQ_INDEPENDENT_APPROVER_REQUIRED");
    }

    #[tokio::test]
    async fn act_cancel_allows_independent_manager_of_approved_award() {
        let mut repo = WriteRepo::new();
        repo.detail = Some(detail_value("approved"));
        let mut stage = Stage::default();
        let input = json!({
            "action": "cancel", "expectedVersion": 4, "reason": "No longer needed"
        });
        let receipt = rfq_act(&purchase_actor(), &mut repo, &mut stage, "rfq-1", &input, "act-5", NOW)
            .await
            .unwrap();
        assert_eq!(receipt.status.as_deref(), Some("cancelled"));
        assert!(repo.calls.contains(&"apply_status".to_owned()));
    }

    #[tokio::test]
    async fn act_without_read_permission_never_reads_detail() {
        let mut repo = WriteRepo::new();
        repo.detail = Some(detail_value("collecting"));
        let mut stage = Stage::default();
        let input = json!({
            "action": "cancel", "expectedVersion": 1, "reason": "No longer needed"
        });
        let error = rfq_act(&actor(&["commerce.purchase"]), &mut repo, &mut stage, "rfq-1", &input, "act-6", NOW)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PERMISSION_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert!(!repo.calls.contains(&"detail_facts".to_owned()));
    }

    #[tokio::test]
    async fn act_transition_replay_skips_detail_and_writes() {
        let input = json!({
            "action": "cancel", "expectedVersion": 3, "reason": "No longer needed"
        });
        let mut repo = WriteRepo::new();
        repo.stored = Some(stored_receipt(
            "procurement.rfq.cancel", "rfq-1", &input,
            json!({"id": "rfq-1", "version": 4, "status": "cancelled"}),
        ));
        let mut stage = Stage::default();
        let receipt = rfq_act(&purchase_actor(), &mut repo, &mut stage, "rfq-1", &input, "act-5", NOW)
            .await
            .unwrap();
        assert_eq!(receipt.status.as_deref(), Some("cancelled"));
        assert_eq!(repo.calls, ["receipt"]);
    }
}
