//! Inventory attachment custody read wrapper: Rust port of
//! `withInventoryAttachmentContentRead`
//! (`adapters/attachment-read.ts`) over
//! `inventoryAttachmentReadSourceImage` /
//! `inventoryAttachmentReadSourceLocks`
//! (`adapters/attachment-read-sources.ts`), executed on the
//! caller's already-open fresh owned transaction connection in
//! retained order:
//!
//! 1. target allowlist (`stock_count`, `inventory_stock_count`,
//!    `stock_transfer`, `inventory_transfer`,
//!    `inventory_transit`, `landed_cost`, `inventory_lot`), else
//!    `409 INVENTORY_FILE_READ_CHANGED`;
//! 2. fresh-owned-transaction gate, else
//!    `503 INVENTORY_FILE_READ_TRANSACTION_REQUIRED` — before any
//!    lock, snapshot, or byte read;
//! 3. query-free leases before any snapshot: package-settlement,
//!    the two Inventory table locks
//!    (`inventory_lock_count_source_receipts`,
//!    `inventory_lock_attachment_read_sources`), the dependent
//!    Commerce/Quality/Finance/Files/denial batch, queued-command
//!    authority, scheduled-feature sources, then the company
//!    purchase locks tail (retained `slice(1)`);
//! 4. route re-read + assert, then the before-image (native / lot /
//!    Commerce / Finance / Quality / manufacturing fragments);
//! 5. current-assignment snapshot (one of the four registered
//!    `RD_ATTACHMENT_CURRENT_*` kinds by authority × HR
//!    appointment); when not current, the denial-authority witness
//!    is captured instead, plus the denied-audit checkpoint;
//! 6. the caller's inner read runs; its bytes are already
//!    materialized by the Rust Files reader (no lazy store object,
//!    so retained `bufferedAttachmentRead` has no counterpart);
//! 7. success: deferred Finance effects flush, then `check`
//!    (actor freeze, current-authority recheck, the caller's
//!    complete Files-policy `authorize` callback, after
//!    route/witness/image equality);
//! 8. denial: only `403`/`404`, `ATTACHMENT_NOT_AVAILABLE`
//!    (wire 423), or `503 FILE_UNAVAILABLE` enter audit
//!    verification — exactly one new denied audit with
//!    `reason == error.code` must exist since the checkpoint,
//!    its witness must survive the flush + denial `check`, and
//!    the outcome returns [`AttachmentReadOutcome::Denied`] so
//!    the caller's unit commits the single audit row before
//!    composition rethrows the original error (retained
//!    `{kind:'denied'}` unwrapping).
//!
//! Inventory-owned locks/images/current reads execute here from
//! the `native_command_sql` registry on the caller's connection.
//! Cross-owner leases, the Commerce/Finance image fragments, the
//! Files private source + denied audits, the reader-current
//! guards, the denial-authority witness, and the deferred Finance
//! flush arrive through [`InventoryAttachmentReadPorts`]; every
//! default fails loud. Composition binding contract: open one
//! fresh owned unit, pass `fresh_owned_transaction: true` only
//! for that unit's connection (a nested/already-owned unit passes
//! `false`), supply the Files inner read and policy callback as
//! retained, and unwrap `Denied` after the unit commits.
use crate::adapters::flow_purchase_guard::{numbered, statement_sql};
use crate::adapters::native_command_sql::{
    LOCK_ATTACHMENT_READ_SOURCES, LOCK_COUNT_SOURCE_RECEIPTS, RD_ATTACHMENT_CURRENT_AUTHORITY,
    RD_ATTACHMENT_CURRENT_AUTHORITY_HR, RD_ATTACHMENT_CURRENT_HR, RD_ATTACHMENT_CURRENT_PLAIN,
    RD_ATTACHMENT_IMAGE_LANDED_COST, RD_ATTACHMENT_IMAGE_LOT, RD_ATTACHMENT_IMAGE_STOCK_COUNT,
    RD_ATTACHMENT_IMAGE_TRANSIT, RD_ATTACHMENT_IMAGE_TRANSFER, RD_ATTACHMENT_LOT_IMAGE,
    RD_ATTACHMENT_MANUFACTURING_COUNT_IMAGE, RD_ATTACHMENT_QUALITY_IMAGE, lock_statement,
    read_statement,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{AssertSqlSafe, PgConnection, Row};
use std::collections::BTreeSet;

type Error = PgTransactionError<BusinessError>;
type TxResult<T> = Result<T, Error>;

/// Contract version of this custody-read port.
pub const CONTRACT_VERSION: &str = "inventory.attachment-read.v1";

/// TS `attachment-read.ts:17` error constructor.
pub fn inventory_file_read_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "INVENTORY_FILE_READ_CHANGED",
        "The actual Inventory identity, stock document, private evidence or selected authority changed during its read.",
    )
}

/// TS `attachment-read.ts:22` error constructor.
pub fn inventory_file_read_transaction_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "INVENTORY_FILE_READ_TRANSACTION_REQUIRED",
        "Private Inventory bytes require their complete fresh owned read transaction.",
    )
}

/// TS `private-attachment-reads.ts:29` error constructor (route
/// assert failures surface this code, never the Inventory one).
pub fn attachment_file_read_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "ATTACHMENT_FILE_READ_CHANGED",
        "The private file routing, evidence or current authority changed while it was being read.",
    )
}

fn ports_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "INVENTORY_FILE_READ_PORTS_UNAVAILABLE",
        "Bind the inventory attachment read ports.",
    )
}

/// TS `attachment-read-sources.ts:9-11` allowlist.
pub const INVENTORY_ATTACHMENT_READ_TARGETS: [&str; 7] = [
    "stock_count",
    "inventory_stock_count",
    "stock_transfer",
    "inventory_transfer",
    "inventory_transit",
    "landed_cost",
    "inventory_lot",
];

pub fn is_inventory_attachment_read_target(target_type: &str) -> bool {
    INVENTORY_ATTACHMENT_READ_TARGETS.contains(&target_type)
}

/// Retained `AttachmentReadRoute` fields (Files
/// `private-attachment-reads.ts:16`); a pool observation only,
/// never an authorization.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AttachmentReadRoute {
    pub set_id: String,
    pub target_type: String,
    pub target_id: String,
    pub purpose_key: String,
    pub component_kind: String,
    pub component_ref: Option<String>,
}

/// Retained `AttachmentReadSource`: the route plus the opaque
/// witness (Files `read_private_attachment_source` twin).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AttachmentReadSource {
    pub set_id: String,
    pub target_type: String,
    pub target_id: String,
    pub purpose_key: String,
    pub component_kind: String,
    pub component_ref: Option<String>,
    pub witness: String,
}

impl AttachmentReadSource {
    pub fn route(&self) -> AttachmentReadRoute {
        AttachmentReadRoute {
            set_id: self.set_id.clone(),
            target_type: self.target_type.clone(),
            target_id: self.target_id.clone(),
            purpose_key: self.purpose_key.clone(),
            component_kind: self.component_kind.clone(),
            component_ref: self.component_ref.clone(),
        }
    }
}

/// Retained `assertAttachmentReadRoute`: both absent is the link
/// 404; any absent side or any of the six route fields differing
/// is `409 ATTACHMENT_FILE_READ_CHANGED`.
pub fn assert_attachment_read_route(
    selected: Option<&AttachmentReadRoute>,
    actual: Option<&AttachmentReadRoute>,
) -> Result<(), BusinessError> {
    match (selected, actual) {
        (None, None) => Err(BusinessError::new(
            FailureKind::NotFound,
            "ATTACHMENT_LINK_NOT_FOUND",
            "File link not found.",
        )),
        (Some(selected), Some(actual)) if selected == actual => Ok(()),
        _ => Err(attachment_file_read_changed()),
    }
}

/// One retained denied-read audit row (`attachmentDeniedReadAudits`:
/// `{id, reason, witness}`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AttachmentDeniedReadAudit {
    pub id: String,
    pub reason: String,
    pub witness: String,
}

/// The Commerce fragment of the source image plus the receipt
/// journal the Finance fragment must union in (retained
/// `{image, journalId}`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AttachmentCommerceImage {
    pub image: String,
    pub journal_id: Option<String>,
}

/// Wrapper outcome mirroring retained `{kind:'read'}` /
/// `{kind:'denied'}`: `Denied` returns inside the caller's unit
/// so the verified single audit commits; composition rethrows
/// the original error after commit.
pub enum AttachmentReadOutcome<R> {
    Read(R),
    Denied(BusinessError),
}

/// Retained denied-error gate (`attachment-read.ts:31`): 403 /
/// 404, 423 `ATTACHMENT_NOT_AVAILABLE`, or 503
/// `FILE_UNAVAILABLE`. Rust mints the 423 code on
/// Conflict/NotFound kinds, so the code is the stable signal;
/// `FILE_UNAVAILABLE` keeps its 503 Unavailable kind check.
pub fn is_denied_read_error(error: &BusinessError) -> bool {
    matches!(error.kind, FailureKind::Forbidden | FailureKind::NotFound)
        || error.code == "ATTACHMENT_NOT_AVAILABLE"
        || (error.kind == FailureKind::Unavailable && error.code == "FILE_UNAVAILABLE")
}

/// Frozen caller facts: the `WorkContext` slice the wrapper
/// reads. The authority/IAM fields are exactly the inputs of
/// retained `currentAssignmentReadScopeArgs`
/// (`record-source-authority.ts:21-28`); composition fills them
/// from its current actor without new scope logic here.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AttachmentReadActor {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub authority: Option<AttachmentReadAuthority>,
    pub queued_assignment_version: Option<i64>,
    pub role_revision: Option<i32>,
    pub identity_version: Option<i32>,
    pub emergency_until: Option<i64>,
    pub hr_appointment_version: Option<i64>,
}

/// Retained `actor.authority` slice.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AttachmentReadAuthority {
    pub session_id: String,
    pub revision: i64,
    pub assignment_version: i64,
}

/// One typed current-assignment scope bind. The retained SQL
/// binds the same logical values at `?::integer` and
/// `?::bigint` positions, so the variant carries the position
/// type (bind counts 19/25/23/29 with the company/branch/
/// department prefix).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AttachmentScopeArg {
    Text(Option<String>),
    Int(Option<i32>),
    BigInt(Option<i64>),
}

/// Retained `currentAssignmentReadScopeArgs(actor,
/// 'workforce_actor_scope')` (no permission argument): 16 base
/// args, +6 with authority, +4 with an HR appointment.
pub fn attachment_current_scope_args(actor: &AttachmentReadActor) -> Vec<AttachmentScopeArg> {
    let authority = actor.authority.as_ref();
    let assignment_version = authority
        .map(|authority| authority.assignment_version)
        .or(actor.queued_assignment_version);
    let text = |value: &str| AttachmentScopeArg::Text(Some(value.to_owned()));
    let mut args = vec![
        text(&actor.assignment_id),
        text(&actor.user_id),
        text(&actor.role),
        AttachmentScopeArg::Int(assignment_version.map(|v| v as i32)),
        AttachmentScopeArg::BigInt(assignment_version),
        AttachmentScopeArg::Int(actor.role_revision),
        AttachmentScopeArg::BigInt(actor.role_revision.map(i64::from)),
        AttachmentScopeArg::Text(authority.map(|a| a.session_id.clone())),
        text(&actor.company_id),
        text(&actor.user_id),
        AttachmentScopeArg::Int(actor.identity_version),
        text(&actor.company_id),
        text(&actor.user_id),
        AttachmentScopeArg::Int(actor.identity_version),
        AttachmentScopeArg::BigInt(actor.emergency_until),
        AttachmentScopeArg::BigInt(actor.emergency_until),
    ];
    if let Some(authority) = authority {
        args.push(text(&authority.session_id));
        args.push(text(&actor.company_id));
        args.push(text(&actor.user_id));
        args.push(text(&actor.assignment_id));
        args.push(AttachmentScopeArg::BigInt(Some(authority.revision)));
        args.push(AttachmentScopeArg::BigInt(Some(authority.assignment_version)));
    }
    if let Some(hr_version) = actor.hr_appointment_version {
        args.push(text(&actor.company_id));
        args.push(text(&actor.company_id));
        args.push(AttachmentScopeArg::BigInt(Some(hr_version)));
        args.push(text(&actor.user_id));
    }
    args
}

/// Retained current-kind selection (`attachment-read.ts:29`):
/// authority × HR-appointment presence.
pub fn attachment_current_kind(actor: &AttachmentReadActor) -> &'static str {
    match (actor.authority.is_some(), actor.hr_appointment_version.is_some()) {
        (true, true) => RD_ATTACHMENT_CURRENT_AUTHORITY_HR,
        (true, false) => RD_ATTACHMENT_CURRENT_AUTHORITY,
        (false, true) => RD_ATTACHMENT_CURRENT_HR,
        (false, false) => RD_ATTACHMENT_CURRENT_PLAIN,
    }
}

/// Retained `imageKind` selection (`attachment-read-sources.ts:19`).
pub fn attachment_image_kind(target: &str) -> &'static str {
    match target {
        "stock_count" | "inventory_stock_count" => RD_ATTACHMENT_IMAGE_STOCK_COUNT,
        "landed_cost" => RD_ATTACHMENT_IMAGE_LANDED_COST,
        "inventory_lot" => RD_ATTACHMENT_IMAGE_LOT,
        "inventory_transit" => RD_ATTACHMENT_IMAGE_TRANSIT,
        _ => RD_ATTACHMENT_IMAGE_TRANSFER,
    }
}

/// Cross-owner ports bound by composition. Every default fails
/// loud; nothing fabricates a lease, image, or guard. Methods
/// run in retained wrapper order (see module docs); the two
/// Inventory table locks between the settlement lease and
/// `lock_dependent_read_sources` execute in-crate.
pub trait InventoryAttachmentReadPorts: Send + Sync {
    /// Retained `lockPackageSettlementSources` (Commercial),
    /// first lease, before the batch.
    fn lock_package_settlement_sources<'a>(
        &'a self,
        _c: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(ports_unavailable().into()) })
    }

    /// Batch tail after the in-crate Inventory locks, in
    /// retained order: Commerce inventory-attachment locks,
    /// Quality purchase source locks, Finance
    /// inventory-attachment locks, Files private-read source
    /// locks, Identity denial-authority source locks.
    fn lock_dependent_read_sources<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _actor: &'a AttachmentReadActor,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(ports_unavailable().into()) })
    }

    /// Retained `lockQueuedCommandAuthority` (Identity).
    fn lock_queued_command_authority<'a>(
        &'a self,
        _c: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(ports_unavailable().into()) })
    }

    /// Retained `lockScheduledFeatureSources` (PMS).
    fn lock_scheduled_feature_sources<'a>(
        &'a self,
        _c: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(ports_unavailable().into()) })
    }

    /// Retained `companyPurchaseReadLocks(company).slice(1)`
    /// tail (Commercial; the head lease is the settlement lock
    /// already taken).
    fn lock_company_purchase_reads_tail<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _company_id: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(ports_unavailable().into()) })
    }

    /// Retained `attachmentReadSource` (Files private source +
    /// opaque witness).
    fn read_source<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _company_id: &'a str,
        _link_id: &'a str,
    ) -> PgWorkFuture<'a, Option<AttachmentReadSource>, BusinessError> {
        Box::pin(async move { Err(ports_unavailable().into()) })
    }

    /// Retained `attachmentDeniedReadAudits` for one actor/link.
    fn denied_read_audits<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _actor: &'a AttachmentReadActor,
        _link_id: &'a str,
    ) -> PgWorkFuture<'a, Vec<AttachmentDeniedReadAudit>, BusinessError> {
        Box::pin(async move { Err(ports_unavailable().into()) })
    }

    /// Retained `requirePrivateAttachmentReaderCurrent`
    /// (workflow + IAM guards). The retained `23514` cause-chain
    /// mapping to `ATTACHMENT_FILE_READ_CHANGED` lives in the
    /// composition implementation, per scout §2.4.
    fn require_reader_current<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _actor: &'a AttachmentReadActor,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(ports_unavailable().into()) })
    }

    /// Retained `privateFileDenialAuthorityWitness` (Identity).
    fn denial_authority_witness<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _actor: &'a AttachmentReadActor,
    ) -> PgWorkFuture<'a, Option<String>, BusinessError> {
        Box::pin(async move { Err(ports_unavailable().into()) })
    }

    /// Retained `inventoryAttachmentCommerceSourceImage`
    /// (warehouses/products/stock/receipt point images).
    fn commerce_source_image<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _actor: &'a AttachmentReadActor,
        _warehouse_ids: &'a [String],
        _product_ids: &'a [String],
        _receipt_id: Option<&'a str>,
    ) -> PgWorkFuture<'a, AttachmentCommerceImage, BusinessError> {
        Box::pin(async move { Err(ports_unavailable().into()) })
    }

    /// Retained `inventoryAttachmentFinanceSourceImage` over
    /// the sorted deduped union of native + Commerce receipt
    /// journal ids (the wrapper computes that union).
    fn finance_source_image<'a>(
        &'a self,
        _c: &'a mut PgConnection,
        _company_id: &'a str,
        _journal_ids: &'a [String],
    ) -> PgWorkFuture<'a, Option<String>, BusinessError> {
        Box::pin(async move { Err(ports_unavailable().into()) })
    }

    /// Retained `flushFinanceDeferredEffects` (Finance public
    /// flush, position: after byte consumption / denial
    /// verification, before `check`).
    fn flush_finance_deferred_effects<'a>(
        &'a self,
        _c: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Err(ports_unavailable().into()) })
    }
}

fn lock_sql(kind: &str) -> String {
    let statement =
        lock_statement(kind).expect("inventory attachment read lock plan must be registered");
    assert_eq!(
        statement.sql.matches('?').count(),
        statement.bind_count,
        "{kind} lock plan bind count drift"
    );
    numbered(statement.sql)
}

async fn execute_table_lock(c: &mut PgConnection, kind: &str) -> TxResult<()> {
    sqlx::query(sqlx::AssertSqlSafe(lock_sql(kind)))
        .execute(&mut *c)
        .await?;
    Ok(())
}

struct NativeAttachmentImage {
    image: Option<String>,
    warehouse_ids: Vec<String>,
    product_ids: Vec<String>,
    lot_ids: Vec<String>,
    journal_ids: Vec<String>,
    receipt_id: Option<String>,
    quality_hold_id: Option<String>,
}

fn flat(values: Option<Vec<Option<String>>>) -> Vec<String> {
    values
        .unwrap_or_default()
        .into_iter()
        .filter_map(|value| value)
        .collect()
}

async fn native_attachment_image(
    c: &mut PgConnection,
    kind: &str,
    target_id: &str,
    company_id: &str,
) -> TxResult<Option<NativeAttachmentImage>> {
    let row = sqlx::query(AssertSqlSafe(statement_sql(kind)))
        .bind(target_id)
        .bind(company_id)
        .fetch_optional(&mut *c)
        .await?;
    Ok(row.map(|row| NativeAttachmentImage {
        image: row.try_get("image").unwrap_or_default(),
        warehouse_ids: flat(row.try_get("warehouse_ids").unwrap_or_default()),
        product_ids: flat(row.try_get("product_ids").unwrap_or_default()),
        lot_ids: flat(row.try_get("lot_ids").unwrap_or_default()),
        journal_ids: flat(row.try_get("journal_ids").unwrap_or_default()),
        receipt_id: row.try_get("receipt_id").unwrap_or_default(),
        quality_hold_id: row.try_get("quality_hold_id").unwrap_or_default(),
    }))
}

async fn scalar_image(
    c: &mut PgConnection,
    kind: &str,
    binds: [&str; 2],
) -> TxResult<Option<String>> {
    let image: Option<Option<String>> = sqlx::query_scalar(AssertSqlSafe(statement_sql(kind)))
        .bind(binds[0])
        .bind(binds[1])
        .fetch_optional(&mut *c)
        .await?;
    Ok(image.flatten())
}

/// Retained `inventoryAttachmentReadSourceImage`
/// (`attachment-read-sources.ts:26-36`): native image (kind by
/// target, binds `[target_id, company_id]`), lot image, Commerce
/// + Finance fragments, Quality image when the native row carries
/// a quality hold, manufacturing count image for stock-count
/// targets only — assembled as the same JSON tuple string and
/// compared by equality. A missing native row is a null image.
/// `target` must be an allowlisted read target (the wrapper
/// checks; the transfer kind is the retained fallback).
pub async fn inventory_attachment_read_source_image(
    c: &mut PgConnection,
    ports: &dyn InventoryAttachmentReadPorts,
    actor: &AttachmentReadActor,
    target: &str,
    target_id: &str,
) -> TxResult<Option<String>> {
    let Some(native) =
        native_attachment_image(c, attachment_image_kind(target), target_id, &actor.company_id)
            .await?
    else {
        return Ok(None);
    };
    let lot_image = scalar_image(
        c,
        RD_ATTACHMENT_LOT_IMAGE,
        [
            &actor.company_id,
            &serde_json::to_string(&native.lot_ids)
                .expect("lot id list serializes as JSON text"),
        ],
    )
    .await?;
    let commerce = ports
        .commerce_source_image(
            c,
            actor,
            &native.warehouse_ids,
            &native.product_ids,
            native.receipt_id.as_deref(),
        )
        .await?;
    let journals: Vec<String> = native
        .journal_ids
        .iter()
        .cloned()
        .chain(commerce.journal_id.iter().cloned())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let finance = ports
        .finance_source_image(c, &actor.company_id, &journals)
        .await?;
    let quality = if native.quality_hold_id.is_some() {
        scalar_image(c, RD_ATTACHMENT_QUALITY_IMAGE, [target_id, &actor.company_id]).await?
    } else {
        None
    };
    let manufacturing = if matches!(target, "stock_count" | "inventory_stock_count") {
        scalar_image(
            c,
            RD_ATTACHMENT_MANUFACTURING_COUNT_IMAGE,
            [target_id, &actor.company_id],
        )
        .await?
    } else {
        None
    };
    Ok(Some(
        serde_json::json!([
            native.image,
            lot_image,
            commerce.image,
            finance,
            quality,
            manufacturing
        ])
        .to_string(),
    ))
}

async fn attachment_currently_current(
    c: &mut PgConnection,
    actor: &AttachmentReadActor,
) -> TxResult<bool> {
    let kind = attachment_current_kind(actor);
    let statement =
        read_statement(kind).expect("inventory attachment current plan must be registered");
    assert_eq!(
        statement.sql.matches('?').count(),
        statement.bind_count,
        "{kind} current plan bind count drift"
    );
    let mut query = sqlx::query(AssertSqlSafe(statement_sql(kind)))
        .bind(&actor.company_id)
        .bind(actor.branch_id.as_deref())
        .bind(actor.department_id.as_deref());
    for arg in attachment_current_scope_args(actor) {
        query = match arg {
            AttachmentScopeArg::Text(value) => query.bind(value),
            AttachmentScopeArg::Int(value) => query.bind(value),
            AttachmentScopeArg::BigInt(value) => query.bind(value),
        };
    }
    Ok(query.fetch_optional(&mut *c).await?.is_some())
}

async fn check_read_source<AF>(
    c: &mut PgConnection,
    ports: &dyn InventoryAttachmentReadPorts,
    frozen_actor: &AttachmentReadActor,
    actor: &AttachmentReadActor,
    link_id: &str,
    source: &AttachmentReadSource,
    before: &Option<String>,
    target: &str,
    initially_current: bool,
    denied_authority: &Option<String>,
    authorize_source: bool,
    denial: bool,
    authorize: Option<AF>,
) -> TxResult<()>
where
    AF: for<'a> FnOnce(&'a mut PgConnection, &'a AttachmentReadSource) -> PgWorkFuture<'a, (), BusinessError>
        + Send,
{
    if frozen_actor != actor {
        return Err(inventory_file_read_changed().into());
    }
    if denial && !initially_current {
        if ports.denial_authority_witness(c, actor).await? != *denied_authority {
            return Err(inventory_file_read_changed().into());
        }
    } else {
        ports.require_reader_current(c, actor).await?;
    }
    if authorize_source {
        if before.is_none() {
            return Err(inventory_file_read_changed().into());
        }
        let authorize =
            authorize.ok_or_else(|| Error::from(inventory_file_read_changed()))?;
        authorize(c, source).await?;
    }
    let after = ports.read_source(c, &actor.company_id, link_id).await?;
    assert_attachment_read_route(
        Some(&source.route()),
        after.as_ref().map(AttachmentReadSource::route).as_ref(),
    )
    .map_err(Error::from)?;
    let after = after.expect("route assert admits only a present source");
    if after.witness != source.witness {
        return Err(inventory_file_read_changed().into());
    }
    let after_image = inventory_attachment_read_source_image(
        c,
        ports,
        actor,
        target,
        &source.target_id,
    )
    .await?;
    if after_image != *before {
        return Err(inventory_file_read_changed().into());
    }
    Ok(())
}

/// TS `attachment-read.ts:20-34`, step for step. The transaction
/// is the caller's fresh owned unit (`PgUnitOfWork`-style):
/// `fresh_owned_transaction` is that unit's ownership marker —
/// `true` only when the unit was just opened for this read
/// (retained `isTransactionalSqlDatabase(owner)`), `false` for a
/// nested/already-owned unit, which refuses before any SQL.
pub async fn with_inventory_attachment_content_read<R, RF, AF>(
    connection: &mut PgConnection,
    ports: &dyn InventoryAttachmentReadPorts,
    fresh_owned_transaction: bool,
    actor: &AttachmentReadActor,
    link_id: &str,
    selected: &AttachmentReadRoute,
    read: RF,
    authorize: AF,
) -> TxResult<AttachmentReadOutcome<R>>
where
    R: Send + 'static,
    RF: for<'a> FnOnce(&'a mut PgConnection) -> PgWorkFuture<'a, R, BusinessError> + Send,
    AF: for<'a> FnOnce(&'a mut PgConnection, &'a AttachmentReadSource) -> PgWorkFuture<'a, (), BusinessError>
        + Send,
{
    if !is_inventory_attachment_read_target(&selected.target_type) {
        return Err(inventory_file_read_changed().into());
    }
    let target = selected.target_type.clone();
    if !fresh_owned_transaction {
        return Err(inventory_file_read_transaction_required().into());
    }
    let frozen_actor = actor.clone();
    ports.lock_package_settlement_sources(connection).await?;
    execute_table_lock(connection, LOCK_COUNT_SOURCE_RECEIPTS).await?;
    execute_table_lock(connection, LOCK_ATTACHMENT_READ_SOURCES).await?;
    ports.lock_dependent_read_sources(connection, actor).await?;
    ports.lock_queued_command_authority(connection).await?;
    ports.lock_scheduled_feature_sources(connection).await?;
    ports
        .lock_company_purchase_reads_tail(connection, &actor.company_id)
        .await?;
    let source = ports
        .read_source(connection, &actor.company_id, link_id)
        .await?;
    assert_attachment_read_route(
        Some(selected),
        source.as_ref().map(AttachmentReadSource::route).as_ref(),
    )
    .map_err(Error::from)?;
    let source = source.expect("route assert admits only a present source");
    let before = inventory_attachment_read_source_image(
        connection,
        ports,
        actor,
        &target,
        &source.target_id,
    )
    .await?;
    let initially_current = attachment_currently_current(connection, actor).await?;
    let denied_authority = if initially_current {
        None
    } else {
        ports.denial_authority_witness(connection, actor).await?
    };
    let checkpoint: BTreeSet<String> = ports
        .denied_read_audits(connection, actor, link_id)
        .await?
        .into_iter()
        .map(|event| event.id)
        .collect();
    match read(connection).await {
        Err(PgTransactionError::Business(error)) => {
            if !is_denied_read_error(&error) {
                return Err(error.into());
            }
            let denied: Vec<AttachmentDeniedReadAudit> = ports
                .denied_read_audits(connection, actor, link_id)
                .await?
                .into_iter()
                .filter(|event| !checkpoint.contains(&event.id))
                .collect();
            if denied.len() != 1 || denied[0].reason != error.code {
                return Err(error.into());
            }
            ports.flush_finance_deferred_effects(connection).await?;
            check_read_source(
                connection,
                ports,
                &frozen_actor,
                actor,
                link_id,
                &source,
                &before,
                &target,
                initially_current,
                &denied_authority,
                false,
                true,
                None::<AF>,
            )
            .await?;
            let witness = ports
                .denied_read_audits(connection, actor, link_id)
                .await?
                .into_iter()
                .find(|event| event.id == denied[0].id)
                .map(|event| event.witness);
            if witness.as_deref() != Some(denied[0].witness.as_str()) {
                return Err(inventory_file_read_changed().into());
            }
            Ok(AttachmentReadOutcome::Denied(error))
        }
        Err(error) => Err(error),
        Ok(result) => {
            ports.flush_finance_deferred_effects(connection).await?;
            check_read_source(
                connection,
                ports,
                &frozen_actor,
                actor,
                link_id,
                &source,
                &before,
                &target,
                initially_current,
                &denied_authority,
                true,
                false,
                Some(authorize),
            )
            .await?;
            Ok(AttachmentReadOutcome::Read(result))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(authority: bool, hr: bool) -> AttachmentReadActor {
        AttachmentReadActor {
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: None,
            user_id: "user".into(),
            assignment_id: "assignment".into(),
            role: "role".into(),
            authority: authority.then(|| AttachmentReadAuthority {
                session_id: "session".into(),
                revision: 7,
                assignment_version: 3,
            }),
            queued_assignment_version: Some(3),
            role_revision: Some(2),
            identity_version: Some(5),
            emergency_until: Some(9_999),
            hr_appointment_version: hr.then_some(11),
        }
    }

    fn route(target_type: &str) -> AttachmentReadRoute {
        AttachmentReadRoute {
            set_id: "set".into(),
            target_type: target_type.into(),
            target_id: "target".into(),
            purpose_key: "purpose".into(),
            component_kind: "record".into(),
            component_ref: Some("ref".into()),
        }
    }

    #[test]
    fn attachment_read_target_allowlist_matches_retained() {
        assert_eq!(
            INVENTORY_ATTACHMENT_READ_TARGETS,
            [
                "stock_count",
                "inventory_stock_count",
                "stock_transfer",
                "inventory_transfer",
                "inventory_transit",
                "landed_cost",
                "inventory_lot",
            ]
        );
        for target in INVENTORY_ATTACHMENT_READ_TARGETS {
            assert!(is_inventory_attachment_read_target(target), "{target}");
        }
        for target in ["", "project", "Stock_Count", "inventory_lots", "transfer"] {
            assert!(!is_inventory_attachment_read_target(target), "{target}");
        }
    }

    #[test]
    fn attachment_read_error_codes_match_retained() {
        let changed = inventory_file_read_changed();
        assert_eq!(changed.kind, FailureKind::Conflict);
        assert_eq!(changed.code, "INVENTORY_FILE_READ_CHANGED");
        assert_eq!(
            changed.message,
            "The actual Inventory identity, stock document, private evidence or selected authority changed during its read."
        );
        let required = inventory_file_read_transaction_required();
        assert_eq!(required.kind, FailureKind::Unavailable);
        assert_eq!(required.code, "INVENTORY_FILE_READ_TRANSACTION_REQUIRED");
        assert_eq!(
            required.message,
            "Private Inventory bytes require their complete fresh owned read transaction."
        );
        let route_changed = attachment_file_read_changed();
        assert_eq!(route_changed.kind, FailureKind::Conflict);
        assert_eq!(route_changed.code, "ATTACHMENT_FILE_READ_CHANGED");
        assert_eq!(
            route_changed.message,
            "The private file routing, evidence or current authority changed while it was being read."
        );
    }

    #[test]
    fn attachment_route_assert_matches_retained() {
        let both_absent = assert_attachment_read_route(None, None).unwrap_err();
        assert_eq!(both_absent.kind, FailureKind::NotFound);
        assert_eq!(both_absent.code, "ATTACHMENT_LINK_NOT_FOUND");
        let selected = route("stock_count");
        assert!(assert_attachment_read_route(Some(&selected), Some(&selected)).is_ok());
        for absent in [
            assert_attachment_read_route(Some(&selected), None),
            assert_attachment_read_route(None, Some(&selected)),
        ] {
            let error = absent.unwrap_err();
            assert_eq!(error.kind, FailureKind::Conflict);
            assert_eq!(error.code, "ATTACHMENT_FILE_READ_CHANGED");
        }
        let mut drifted = selected.clone();
        drifted.target_id = "other".into();
        let error = assert_attachment_read_route(Some(&selected), Some(&drifted)).unwrap_err();
        assert_eq!(error.code, "ATTACHMENT_FILE_READ_CHANGED");
    }

    #[test]
    fn denied_read_error_gate_matches_retained() {
        let denied = |kind: FailureKind, code: &'static str| {
            is_denied_read_error(&BusinessError::new(kind, code, "x"))
        };
        assert!(denied(FailureKind::Forbidden, "ATTACHMENT_SCOPE_FORBIDDEN"));
        assert!(denied(FailureKind::NotFound, "ATTACHMENT_TARGET_NOT_FOUND"));
        assert!(denied(FailureKind::Conflict, "ATTACHMENT_NOT_AVAILABLE"));
        assert!(denied(FailureKind::NotFound, "ATTACHMENT_NOT_AVAILABLE"));
        assert!(denied(FailureKind::Unavailable, "FILE_UNAVAILABLE"));
        assert!(!denied(FailureKind::Unavailable, "ATTACHMENT_CONTENT_UNAVAILABLE"));
        assert!(!denied(FailureKind::Conflict, "INVENTORY_FILE_READ_CHANGED"));
        assert!(!denied(FailureKind::InvalidInput, "FILE_UNAVAILABLE"));
    }

    #[test]
    fn current_kind_and_scope_args_match_registry_binds() {
        for (authority, hr, kind, binds) in [
            (false, false, RD_ATTACHMENT_CURRENT_PLAIN, 19),
            (true, false, RD_ATTACHMENT_CURRENT_AUTHORITY, 25),
            (false, true, RD_ATTACHMENT_CURRENT_HR, 23),
            (true, true, RD_ATTACHMENT_CURRENT_AUTHORITY_HR, 29),
        ] {
            let actor = actor(authority, hr);
            assert_eq!(attachment_current_kind(&actor), kind);
            let args = attachment_current_scope_args(&actor);
            assert_eq!(args.len() + 3, binds, "{kind}");
            let statement = read_statement(kind).expect("current kind registered");
            assert_eq!(statement.bind_count, binds, "{kind}");
            assert_eq!(statement.sql.matches('?').count(), binds, "{kind}");
        }
    }

    #[test]
    fn scope_args_typed_positions_match_retained_order() {
        use AttachmentScopeArg::{BigInt, Int, Text};
        let text = |v: &str| Text(Some(v.to_owned()));
        assert_eq!(
            attachment_current_scope_args(&actor(true, true)),
            vec![
                text("assignment"),
                text("user"),
                text("role"),
                Int(Some(3)),
                BigInt(Some(3)),
                Int(Some(2)),
                BigInt(Some(2)),
                text("session"),
                text("company"),
                text("user"),
                Int(Some(5)),
                text("company"),
                text("user"),
                Int(Some(5)),
                BigInt(Some(9_999)),
                BigInt(Some(9_999)),
                text("session"),
                text("company"),
                text("user"),
                text("assignment"),
                BigInt(Some(7)),
                BigInt(Some(3)),
                text("company"),
                text("company"),
                BigInt(Some(11)),
                text("user"),
            ]
        );
        let mut plain = actor(false, false);
        plain.authority = None;
        plain.queued_assignment_version = None;
        let args = attachment_current_scope_args(&plain);
        assert_eq!(args[3], Int(None));
        assert_eq!(args[4], BigInt(None));
        assert_eq!(args[7], Text(None));
    }

    #[test]
    fn image_and_lock_kinds_are_registered() {
        for (target, kind) in [
            ("stock_count", RD_ATTACHMENT_IMAGE_STOCK_COUNT),
            ("inventory_stock_count", RD_ATTACHMENT_IMAGE_STOCK_COUNT),
            ("landed_cost", RD_ATTACHMENT_IMAGE_LANDED_COST),
            ("inventory_lot", RD_ATTACHMENT_IMAGE_LOT),
            ("inventory_transit", RD_ATTACHMENT_IMAGE_TRANSIT),
            ("stock_transfer", RD_ATTACHMENT_IMAGE_TRANSFER),
            ("inventory_transfer", RD_ATTACHMENT_IMAGE_TRANSFER),
        ] {
            assert_eq!(attachment_image_kind(target), kind, "{target}");
            assert_eq!(
                read_statement(kind).expect("image kind registered").bind_count,
                2,
                "{kind}"
            );
        }
        for kind in [
            RD_ATTACHMENT_LOT_IMAGE,
            RD_ATTACHMENT_QUALITY_IMAGE,
            RD_ATTACHMENT_MANUFACTURING_COUNT_IMAGE,
        ] {
            assert_eq!(read_statement(kind).expect("kind registered").bind_count, 2, "{kind}");
        }
        for kind in [LOCK_COUNT_SOURCE_RECEIPTS, LOCK_ATTACHMENT_READ_SOURCES] {
            let lock = lock_statement(kind).expect("lock kind registered");
            assert_eq!(lock.bind_count, 0, "{kind}");
            assert_eq!(lock.sql.matches('?').count(), 0, "{kind}");
        }
    }
}
