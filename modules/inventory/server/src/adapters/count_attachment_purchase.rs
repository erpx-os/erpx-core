//! Owner-local stock-count attachment purchase witness for Files
//! operations.
//!
//! Rust port of the retained TypeScript witness chain
//! (`adapters/count-attachment-purchases.ts`):
//! `countAttachmentPurchaseScope` + `authorizeCountAttachmentPurchase`,
//! which the retained Files dispatcher runs after the generic
//! attachment scope decision:
//!
//! 1. gate: outside `stock_count` / `inventory_stock_count`, or with
//!    commerce enforcement disabled and no marked branch, there is
//!    no witness (`None`); marker detection (registered
//!    `RD_COUNT_MARKED_EXISTS`, binds `[marker, id]`) runs in
//!    retained order service → POS → manufacturing → initial even
//!    in disabled mode;
//! 2. service pre-check: a service-marked count resolves its full
//!    scope first (retained: errors surface before the purchased
//!    read);
//! 3. purchased read: the landed [`count_source_access_pg`] machinery
//!    (marked branches through the composition-bound
//!    [`MarkedCountAuthorityPort`] + scoped proof, standard branch
//!    through the current-assignment probe and Quality-disposal
//!    axes) — a resolved non-history verdict is
//!    `403 PACKAGE_REQUIRED`, then the scoped source row
//!    (`RD_COUNT_SOURCE_ROW`, binds `[id, companyId, branchId,
//!    branchId]`) must exist else `404 COUNT_NOT_FOUND`;
//! 4. scope resolution: marked kinds return their first capability
//!    plus the remaining kind capabilities with the kind witness
//!    (absent proof is the kind-specific
//!    `404 ATTACHMENT_TARGET_NOT_FOUND`); the standard branch
//!    returns `supply.counts`, or — when `supply.counts` is not
//!    granted at the operation purpose and the retained
//!    Quality-disposal image (`RD_COUNT_ATTACHMENT_QUALITY_IMAGE`)
//!    resolves — `sales.orders` + `inventory.stock-core` with the
//!    quality witness. The generic count image
//!    (`RD_COUNT_ATTACHMENT_IMAGE`, binds `[id, companyId]`) must
//!    resolve first, else the generic
//!    `404 ATTACHMENT_TARGET_NOT_FOUND`;
//! 5. capability checks in retained order (`[capability,
//!    ...additional]`) at the operation purpose (`history` for
//!    reads, `settle-existing` otherwise), in **enforced** mode for
//!    marked witnesses and the caller's commerce mode otherwise,
//!    through the composition-supplied
//!    [`InventoryPurchaseAccessPort`]; denial is
//!    `403 PACKAGE_REQUIRED` with the retained
//!    `checkPurchasedCapability` message.
//!
//! Unbound composition fails loud: bind
//! [`UnavailableInventoryPurchaseAccessPort`] only as the explicit
//! unbound default, and bind the marked authority port with its own
//! fail-loud default until identity queued-authority + PMS
//! production-module checks are composed. Source read locks, the
//! command boundary (before/after guards over the returned scope)
//! and the `23514 count-file-` failure mapping stay
//! composition-side, exactly as retained.
//!
//! Composition binding contract: after the Files generic-descriptor
//! scope decision for a `stock_count` / `inventory_stock_count`
//! target allows, call [`authorize_count_attachment_purchase_pg`]
//! on the same connection/transaction (commerce mode resolved by
//! composition), then retain the returned scope's witnesses for
//! its source locks and boundary guards.
use crate::adapters::count_source_access::{
    CountCapabilityAxes, CountPurchaseAxesResolver, PreparedCountPurchaseAxes,
    QUALITY_DISPOSAL_CAPABILITIES, count_source_access_pg,
};
use crate::adapters::flow_purchase_guard::{
    InventoryEnforcementMode, InventoryFlowActor, InventoryPurchaseAccessPort,
    InventoryPurchasedAccess, statement_sql,
};
use crate::adapters::marked_count_authority::{MarkedCountAuthorityPort, MarkedCountKind};
use crate::adapters::native_command_sql::{
    RD_COUNT_ATTACHMENT_IMAGE, RD_COUNT_ATTACHMENT_QUALITY_IMAGE, RD_COUNT_MARKED_EXISTS,
    RD_COUNT_SOURCE_ROW,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use sqlx::{AssertSqlSafe, PgConnection};
use std::collections::BTreeMap;

type Error = PgTransactionError<BusinessError>;
type TxResult<T> = Result<T, Error>;

/// Contract version of this purchase-witness port.
pub const CONTRACT_VERSION: &str = "inventory.count-attachment-purchase.v1";

/// The target types this witness covers (retained `target()` gate).
pub fn is_count_attachment_target(target_type: &str) -> bool {
    matches!(target_type, "stock_count" | "inventory_stock_count")
}

/// The standard branch's aggregate capability.
pub const COUNT_ATTACHMENT_CAPABILITY: &str = "supply.counts";

/// Attachment operation, mirroring the TypeScript
/// `AttachmentOperation` union. Only read-vs-non-read is consulted:
/// reads take the `history` purpose, every other operation takes
/// `settle-existing`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CountAttachmentOperation {
    Read,
    Write,
    Bind,
    Publish,
    Withdraw,
    Revoke,
    RevokeHistory,
}

impl CountAttachmentOperation {
    pub fn is_read(self) -> bool {
        matches!(self, Self::Read)
    }

    /// Wire spelling used by the TypeScript policy surface.
    pub fn from_wire(value: &str) -> Option<Self> {
        match value {
            "read" => Some(Self::Read),
            "write" => Some(Self::Write),
            "bind" => Some(Self::Bind),
            "publish" => Some(Self::Publish),
            "withdraw" => Some(Self::Withdraw),
            "revoke" => Some(Self::Revoke),
            "revoke-history" => Some(Self::RevokeHistory),
            _ => None,
        }
    }
}

/// The capability purpose a check runs at (retained
/// `operation === "read" ? "history" : "settle-existing"`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CountAttachmentPurpose {
    History,
    SettleExisting,
}

impl CountAttachmentPurpose {
    pub fn for_operation(operation: CountAttachmentOperation) -> Self {
        if operation.is_read() {
            Self::History
        } else {
            Self::SettleExisting
        }
    }

    /// Retained `CapabilityPurpose` wire spelling.
    pub fn wire(self) -> &'static str {
        match self {
            Self::History => "history",
            Self::SettleExisting => "settle-existing",
        }
    }

    fn granted(self, axes: &InventoryPurchasedAccess) -> bool {
        match self {
            Self::History => axes.history,
            Self::SettleExisting => axes.settle_existing,
        }
    }
}

/// The resolved witness scope (retained
/// `CountAttachmentPurchase`): headline capability first, remaining
/// kind/quality capabilities after it, and the per-kind witness
/// images composition feeds to its source locks / boundary guards.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CountAttachmentPurchaseScope {
    pub company_id: String,
    pub capability: &'static str,
    pub additional_capabilities: Vec<&'static str>,
    pub quality_witness: Option<String>,
    pub initial_witness: Option<String>,
    pub manufacturing_witness: Option<String>,
    pub pos_witness: Option<String>,
    pub service_witness: Option<String>,
    pub purpose: CountAttachmentPurpose,
    pub target_id: String,
    pub witness: String,
}

impl CountAttachmentPurchaseScope {
    /// Whether any marked initial-count witness resolved (the
    /// retained enforced-mode forcing condition).
    pub fn is_marked(&self) -> bool {
        self.initial_witness.is_some()
            || self.manufacturing_witness.is_some()
            || self.pos_witness.is_some()
            || self.service_witness.is_some()
    }

    /// Headline capability followed by the additional set, in
    /// retained check order.
    pub fn capabilities(&self) -> Vec<&'static str> {
        let mut out = Vec::with_capacity(1 + self.additional_capabilities.len());
        out.push(self.capability);
        out.extend(self.additional_capabilities.iter().copied());
        out
    }
}

/// Fail-loud purchase-access port used when composition has not
/// bound the Commercial catalogue reader.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailableInventoryPurchaseAccessPort;

impl InventoryPurchaseAccessPort for UnavailableInventoryPurchaseAccessPort {
    fn purchased_accesses<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _company: &'a str,
        _capabilities: &'a [&'a str],
        _mode: InventoryEnforcementMode,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, BTreeMap<String, InventoryPurchasedAccess>, BusinessError> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "INVENTORY_PURCHASE_ACCESS_UNAVAILABLE",
                "Bind the inventory purchase-access port.",
            )
            .into())
        })
    }
}

fn witness_missing(message: &'static str) -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "ATTACHMENT_TARGET_NOT_FOUND",
        message,
    )
}

fn kind_witness_missing(kind: MarkedCountKind) -> BusinessError {
    let message = match kind {
        MarkedCountKind::Service => "The original Service physical Count source is unavailable.",
        MarkedCountKind::Pos => "The original POS physical Count source is unavailable.",
        MarkedCountKind::Manufacturing => {
            "The original Manufacturing physical Count source is unavailable."
        }
        MarkedCountKind::Initial => {
            "The original Initial Physical Stock Count source is unavailable."
        }
    };
    witness_missing(message)
}

fn package_denied() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PACKAGE_REQUIRED",
        "This package does not permit the requested work.",
    )
}

fn history_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PACKAGE_REQUIRED",
        "Stock counts require the Supply purchase or retained history.",
    )
}

async fn detect_marked_kind(
    connection: &mut PgConnection,
    id: &str,
) -> TxResult<Option<MarkedCountKind>> {
    for candidate in MarkedCountKind::DETECTION_ORDER {
        let marked: Option<i32> = sqlx::query_scalar(AssertSqlSafe(
            statement_sql(RD_COUNT_MARKED_EXISTS).as_str(),
        ))
        .bind(candidate.marker())
        .bind(id)
        .fetch_optional(&mut *connection)
        .await?;
        if marked.is_some() {
            return Ok(Some(candidate));
        }
    }
    Ok(None)
}

/// Resolve one marked kind's retained source proof the way the
/// retained `require*InitialPhysicalStockHistory` source fns do:
/// composition authority (queued authority + production modules)
/// first, then the scoped proof plan (binds `[id, companyId,
/// branchId, branchId]`). Absent proof is the kind-specific
/// attachment 404.
async fn marked_proof(
    connection: &mut PgConnection,
    actor: &InventoryFlowActor,
    id: &str,
    kind: MarkedCountKind,
    now: TimestampMillis,
    authority: &dyn MarkedCountAuthorityPort,
) -> TxResult<String> {
    authority
        .require_marked_authority(connection, actor, kind, now)
        .await?;
    let proof: Option<String> =
        sqlx::query_scalar(AssertSqlSafe(statement_sql(kind.proof_kind()).as_str()))
            .bind(id)
            .bind(&actor.company_id)
            .bind(actor.branch_id.as_deref())
            .bind(actor.branch_id.as_deref())
            .fetch_optional(&mut *connection)
            .await?;
    proof.ok_or_else(|| Error::from(kind_witness_missing(kind)))
}

#[derive(Clone, Copy)]
pub struct CountAttachmentCtx<'a> {
    pub mode: InventoryEnforcementMode,
    pub now: TimestampMillis,
    pub facts: &'a (dyn InventoryPurchaseAccessPort + 'a),
    pub authority: &'a (dyn MarkedCountAuthorityPort + 'a),
}

/// Retained `countAttachmentPurchaseScope`: `Ok(None)` outside the
/// count target family, or unmarked in disabled enforcement;
/// otherwise the marked/quality/standard scope above. The generic
/// count image must resolve before any branch (retained order:
/// marker detection, image, then kind source).
pub async fn count_attachment_purchase_scope_pg(
    connection: &mut PgConnection,
    actor: &InventoryFlowActor,
    target_type: &str,
    id: &str,
    purpose: CountAttachmentPurpose,
    ctx: CountAttachmentCtx<'_>,
) -> TxResult<Option<CountAttachmentPurchaseScope>> {
    let CountAttachmentCtx {
        mode,
        now,
        facts,
        authority,
    } = ctx;
    if !is_count_attachment_target(target_type) {
        return Ok(None);
    }
    let kind = detect_marked_kind(connection, id).await?;
    if kind.is_none() && mode == InventoryEnforcementMode::Disabled {
        return Ok(None);
    }
    let witness: Option<String> = sqlx::query_scalar(AssertSqlSafe(
        statement_sql(RD_COUNT_ATTACHMENT_IMAGE).as_str(),
    ))
    .bind(id)
    .bind(&actor.company_id)
    .fetch_optional(&mut *connection)
    .await?;
    let Some(witness) = witness else {
        return Err(witness_missing("The original physical count source is unavailable.").into());
    };
    let base = CountAttachmentPurchaseScope {
        company_id: actor.company_id.clone(),
        capability: COUNT_ATTACHMENT_CAPABILITY,
        additional_capabilities: vec![],
        quality_witness: None,
        initial_witness: None,
        manufacturing_witness: None,
        pos_witness: None,
        service_witness: None,
        purpose,
        target_id: id.to_owned(),
        witness,
    };
    let Some(kind) = kind else {
        // Standard branch: the Quality-disposal witness substitutes
        // `sales.orders` + `inventory.stock-core` when `supply.counts`
        // is not granted at this purpose (retained
        // `codes[purpose] !== "GRANTED"` test; the port's booleans
        // carry the same verdict, shadow admitting inside the port).
        let accesses = facts
            .purchased_accesses(
                connection,
                &actor.company_id,
                &[COUNT_ATTACHMENT_CAPABILITY],
                mode,
                now,
            )
            .await?;
        let denied = InventoryPurchasedAccess {
            new_work: false,
            settle_existing: false,
            history: false,
        };
        let supply = accesses
            .get(COUNT_ATTACHMENT_CAPABILITY)
            .copied()
            .unwrap_or(denied);
        if purpose.granted(&supply) {
            return Ok(Some(base));
        }
        let quality: Option<String> = sqlx::query_scalar(AssertSqlSafe(
            statement_sql(RD_COUNT_ATTACHMENT_QUALITY_IMAGE).as_str(),
        ))
        .bind(id)
        .bind(&actor.company_id)
        .fetch_optional(&mut *connection)
        .await?;
        return Ok(Some(match quality {
            Some(quality_witness) => CountAttachmentPurchaseScope {
                capability: QUALITY_DISPOSAL_CAPABILITIES[0],
                additional_capabilities: vec![QUALITY_DISPOSAL_CAPABILITIES[1]],
                quality_witness: Some(quality_witness),
                ..base
            },
            None => base,
        }));
    };
    let proof = marked_proof(connection, actor, id, kind, now, authority).await?;
    let capabilities = kind.capabilities();
    let mut scope = CountAttachmentPurchaseScope {
        capability: capabilities[0],
        additional_capabilities: capabilities[1..].to_vec(),
        ..base
    };
    match kind {
        MarkedCountKind::Service => scope.service_witness = Some(proof),
        MarkedCountKind::Pos => scope.pos_witness = Some(proof),
        MarkedCountKind::Manufacturing => scope.manufacturing_witness = Some(proof),
        MarkedCountKind::Initial => scope.initial_witness = Some(proof),
    }
    Ok(Some(scope))
}

fn to_axes(
    accesses: &BTreeMap<String, InventoryPurchasedAccess>,
    capabilities: &[&str],
) -> BTreeMap<String, CountCapabilityAxes> {
    let mut out = BTreeMap::new();
    for capability in capabilities {
        let axes = accesses
            .get(*capability)
            .copied()
            .unwrap_or(InventoryPurchasedAccess {
                new_work: false,
                settle_existing: false,
                history: false,
            });
        out.insert(
            (*capability).to_owned(),
            CountCapabilityAxes {
                new_work: axes.new_work,
                settle_existing: axes.settle_existing,
                history: axes.history,
                revision: String::new(),
            },
        );
    }
    out
}

/// Retained `authorizeCountAttachmentPurchase`: service scope
/// pre-check, purchased read (history gate + scoped source row),
/// full scope resolution, then per-capability purchase checks
/// (enforced for marked witnesses, commerce mode otherwise).
/// `Ok(None)` outside the count family / unmarked-disabled so
/// composition falls through exactly as retained.
pub async fn authorize_count_attachment_purchase_pg(
    connection: &mut PgConnection,
    actor: &InventoryFlowActor,
    target_type: &str,
    id: &str,
    operation: CountAttachmentOperation,
    ctx: CountAttachmentCtx<'_>,
) -> TxResult<Option<CountAttachmentPurchaseScope>> {
    let CountAttachmentCtx {
        mode,
        now,
        facts,
        authority,
    } = ctx;
    if !is_count_attachment_target(target_type) {
        return Ok(None);
    }
    let kind = detect_marked_kind(connection, id).await?;
    if kind.is_none() && mode == InventoryEnforcementMode::Disabled {
        return Ok(None);
    }
    let purpose = CountAttachmentPurpose::for_operation(operation);
    // Retained service pre-check: the service scope resolves (and
    // can 404) before the purchased read.
    if kind == Some(MarkedCountKind::Service) {
        count_attachment_purchase_scope_pg(connection, actor, target_type, id, purpose, ctx)
        .await?;
    }
    // Purchased read over composition-prepared axes: marked kinds
    // in enforced mode, standard caps in the commerce mode.
    let mut marked_axes = BTreeMap::new();
    if let Some(kind) = kind {
        let accesses = facts
            .purchased_accesses(
                connection,
                &actor.company_id,
                kind.capabilities(),
                InventoryEnforcementMode::Enforced,
                now,
            )
            .await?;
        marked_axes = to_axes(&accesses, kind.capabilities());
    }
    let mut standard_caps: Vec<&str> = vec![COUNT_ATTACHMENT_CAPABILITY];
    standard_caps.extend(QUALITY_DISPOSAL_CAPABILITIES.iter().copied());
    let standard_accesses = facts
        .purchased_accesses(connection, &actor.company_id, &standard_caps, mode, now)
        .await?;
    let standard_axes = to_axes(&standard_accesses, &standard_caps);
    let prepared = PreparedCountPurchaseAxes::new(marked_axes, standard_axes);
    let resolver: &dyn CountPurchaseAxesResolver = &prepared;
    let facts_read =
        count_source_access_pg(connection, actor, Some(id), mode, now, resolver, authority).await?;
    if let Some(facts_read) = &facts_read {
        if !facts_read.history {
            return Err(history_required().into());
        }
        let source: Option<String> =
            sqlx::query_scalar(AssertSqlSafe(statement_sql(RD_COUNT_SOURCE_ROW).as_str()))
                .bind(id)
                .bind(&actor.company_id)
                .bind(actor.branch_id.as_deref())
                .bind(actor.branch_id.as_deref())
                .fetch_optional(&mut *connection)
                .await?;
        if source.is_none() {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "COUNT_NOT_FOUND",
                "Stock count not found in this workspace.",
            )
            .into());
        }
    }
    let Some(scope) =
        count_attachment_purchase_scope_pg(connection, actor, target_type, id, purpose, ctx)
    .await?
    else {
        return Ok(None);
    };
    let check_mode = if scope.is_marked() {
        InventoryEnforcementMode::Enforced
    } else {
        mode
    };
    for capability in scope.capabilities() {
        let accesses = facts
            .purchased_accesses(
                connection,
                &actor.company_id,
                &[capability],
                check_mode,
                now,
            )
            .await?;
        let denied = InventoryPurchasedAccess {
            new_work: false,
            settle_existing: false,
            history: false,
        };
        let axes = accesses.get(capability).copied().unwrap_or(denied);
        if !purpose.granted(&axes) {
            return Err(package_denied().into());
        }
    }
    Ok(Some(scope))
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use sqlx::Connection;
    use std::collections::BTreeMap;

    const NOW: i64 = 1_700_000_000_000;

    fn actor() -> InventoryFlowActor {
        InventoryFlowActor {
            user_id: "count-user".into(),
            assignment_id: "a-count".into(),
            role: "counter".into(),
            company_id: "company".into(),
            branch_id: Some("branch-1".into()),
            department_id: None,
            has_inventory_read: true,
        }
    }

    fn axes(new_work: bool, settle_existing: bool, history: bool) -> InventoryPurchasedAccess {
        InventoryPurchasedAccess {
            new_work,
            settle_existing,
            history,
        }
    }

    /// Scripted purchased axes per capability; shadow admits every
    /// purpose inside the port, exactly like retained.
    struct FakeFacts {
        map: BTreeMap<String, InventoryPurchasedAccess>,
    }

    impl FakeFacts {
        fn new(entries: &[(&str, InventoryPurchasedAccess)]) -> Self {
            Self {
                map: entries
                    .iter()
                    .map(|(cap, axes)| (cap.to_string(), *axes))
                    .collect(),
            }
        }

        fn granted() -> Self {
            Self::new(&[
                ("supply.counts", axes(true, true, true)),
                ("sales.orders", axes(true, true, true)),
                ("inventory.stock-core", axes(true, true, true)),
                ("finance.sales-posting", axes(true, true, true)),
                ("service.orders", axes(true, true, true)),
                ("service.parts-assets", axes(true, true, true)),
                ("finance.service-invoice", axes(true, true, true)),
                ("pos.sales", axes(true, true, true)),
                ("finance.pos-posting", axes(true, true, true)),
                ("manufacturing.materials", axes(true, true, true)),
                ("manufacturing.costs", axes(true, true, true)),
                ("finance.production-costing", axes(true, true, true)),
            ])
        }
    }

    impl InventoryPurchaseAccessPort for FakeFacts {
        fn purchased_accesses<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _company: &'a str,
            capabilities: &'a [&'a str],
            mode: InventoryEnforcementMode,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, BTreeMap<String, InventoryPurchasedAccess>, BusinessError> {
            let granted = mode == InventoryEnforcementMode::Shadow;
            let map = self.map.clone();
            Box::pin(async move {
                Ok(capabilities
                    .iter()
                    .map(|capability| {
                        (
                            (*capability).to_owned(),
                            if granted {
                                axes(true, true, true)
                            } else {
                                map.get(*capability)
                                    .copied()
                                    .unwrap_or(InventoryPurchasedAccess {
                                        new_work: false,
                                        settle_existing: false,
                                        history: false,
                                    })
                            },
                        )
                    })
                    .collect())
            })
        }
    }

    struct FakeAuthority {
        allowed: bool,
    }

    impl MarkedCountAuthorityPort for FakeAuthority {
        fn require_marked_authority<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _actor: &'a InventoryFlowActor,
            _kind: MarkedCountKind,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            let allowed = self.allowed;
            Box::pin(async move {
                if allowed {
                    Ok(())
                } else {
                    Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "QUEUED_AUTHORITY_CHANGED",
                        "The original queued assignment or principal is no longer current.",
                    )
                    .into())
                }
            })
        }
    }

    fn code(error: Error) -> (FailureKind, &'static str, &'static str) {
        match error {
            PgTransactionError::Business(error) => (error.kind, error.code, error.message),
            PgTransactionError::Persistence(error) => {
                panic!("business error must stay business: {error:?}")
            }
        }
    }

    #[test]
    fn target_and_purpose_gates_match_retained() {
        assert!(is_count_attachment_target("stock_count"));
        assert!(is_count_attachment_target("inventory_stock_count"));
        assert!(!is_count_attachment_target("inventory_transfer"));
        assert_eq!(
            CountAttachmentPurpose::for_operation(CountAttachmentOperation::Read),
            CountAttachmentPurpose::History
        );
        assert_eq!(
            CountAttachmentPurpose::for_operation(CountAttachmentOperation::Bind),
            CountAttachmentPurpose::SettleExisting
        );
        assert_eq!(
            CountAttachmentOperation::from_wire("revoke-history"),
            Some(CountAttachmentOperation::RevokeHistory)
        );
        assert_eq!(CountAttachmentOperation::from_wire("nope"), None);
    }

    // Seed shapes mirror `count_source_access` tests: plain count,
    // marked initial count (cmd-init + goods-1 receipts), a
    // service-marked count row without its source relations, and
    // the customer-return Quality-disposal chain.
    const FIXTURE_SQL: &str = "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('*','counter','Counter',true,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('*','counter',1,'[\"inventory.read\"]','[]','[\"holding\",\"branch\",\"department\"]','system',0);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('a-count','count-user','counter','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL);\
             INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,branch_id) VALUES \
             ('company','company','main-company','Company','company',NULL),\
             ('branch-1','branch','main','Main branch','company','branch-1');\
             INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name) VALUES \
             ('wh-1','company','branch-1','WH1','Main warehouse');\
             INSERT INTO commerce_products(id,company_id,sku,name,price_minor,tracking_mode) VALUES \
             ('prod-1','company','P1','Widget',100,'none'),\
             ('plain-product','company','P2','Plain',1000,'none');\
             INSERT INTO inventory_counts(id,company_id,branch_id,warehouse_id,number,count_date,reason,status,created_by,prepared_by,created_at,updated_at) VALUES \
             ('count-plain','company','branch-1','wh-1','C0','2026-01-01','Audit','draft','count-user','count-user',1,1),\
             ('count-cmd-init','company','branch-1','wh-1','CI1','2026-01-01','Initial','draft','count-user','count-user',1,1),\
             ('count-svc','company','branch-1','wh-1','CS1','2026-01-01','Service initial','draft','count-user','count-user',1,1);\
             INSERT INTO inventory_count_lines(id,count_id,product_id,product_version,description,unit,snapshot_quantity_milli,snapshot_value_minor,snapshot_version,counted_quantity_milli,counted_value_minor,ordinal) VALUES \
             ('line-plain','count-plain','prod-1',1,'Widget','each',0,0,0,0,0,0),\
             ('line-init','count-cmd-init','prod-1',1,'Widget','each',0,0,0,0,0,0),\
             ('line-svc','count-svc','prod-1',1,'Widget','each',0,0,0,0,0,0);\
             INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES \
             ('cmd-init','inventory.count.create','count-user','req-init','count-cmd-init','{\"id\":\"count-cmd-init\",\"status\":\"draft\",\"version\":\"1\",\"_initialPhysicalStockCount\":{\"kind\":\"initial-physical-stock-count\",\"countId\":\"count-cmd-init\",\"companyId\":\"company\",\"branchId\":\"branch-1\",\"warehouseId\":\"wh-1\",\"productId\":\"prod-1\",\"countCommandId\":\"cmd-init\",\"goodsSetupCommandId\":\"goods-1\",\"goodsSetupRequestHash\":\"hash-goods-1\",\"chartId\":\"chart-1\",\"inventoryAccountId\":\"inv-1\",\"varianceAccountId\":\"var-1\",\"currency\":\"THB\"}}',1,'{\"companyId\":\"company\"}'),\
             ('goods-1','commerce.sales-goods-posting-setup.initialize','count-user','hash-goods-1','company','{\"id\":\"company\",\"status\":\"configured\",\"version\":\"1\"}',1,'{\"companyId\":\"company\"}'),\
             ('cmd-svc-mark','inventory.count.create','count-user','req-svc','count-svc','{\"_serviceInitialPhysicalStockCount\":{\"kind\":\"service-initial-physical-stock-count\"}}',1,'{\"companyId\":\"company\"}');\
             INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES('chart','company','Chart','THB','maker',0,0);\
             INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at) VALUES('return-customer','company','customer','C1','Customer','THB',0,0);\
             INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,created_at,updated_at) VALUES('return-debit','chart','company','100','Debit','asset',0,0),('return-credit','chart','company','400','Credit','revenue',0,0);\
             INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,tax_minor,total_minor,outstanding_minor,debit_account_id,credit_account_id,created_by,created_at,updated_at) VALUES('return-invoice','company','return-customer','receivable','INV-RETURN','2026-11-01','2026-11-02','THB',2000,0,2000,2000,'return-debit','return-credit','maker',0,0);\
             INSERT INTO commerce_orders(id,company_id,branch_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,subtotal_minor,tax_minor,state,version,created_by,created_at,updated_at) VALUES('return-order','company','branch-1','sales','SO-RET','return-customer','wh-1','THB','2026-11-01','2026-11-10',2000,0,'confirmed',3,'maker',0,0);\
             INSERT INTO commerce_order_lines(id,order_id,product_id,description,quantity_milli,fulfilled_milli,price_minor,tax_bps,subtotal_minor,tax_minor,ordinal,item_type) VALUES('plain-order-line','return-order','plain-product','Plain',1000,1000,1000,0,1000,0,0,'stock');\
             INSERT INTO commerce_fulfillments(id,order_id,number,fulfillment_date,created_by,created_at,version,invoice_id) VALUES('return-fulfillment','return-order','FUL-RET','2026-11-01','maker',0,1,'return-invoice');\
             INSERT INTO commerce_fulfillment_lines(id,fulfillment_id,order_line_id,quantity_milli,value_minor,subtotal_minor,tax_minor) VALUES('plain-fulfilled','return-fulfillment','plain-order-line',1000,1000,1000,0);\
             INSERT INTO commerce_returns(id,company_id,branch_id,order_id,fulfillment_id,invoice_id,kind,number,return_date,reason,status,subtotal_minor,tax_minor,total_minor,version,requested_by,approved_by,created_at,updated_at) VALUES('return-1','company','branch-1','return-order','return-fulfillment','return-invoice','customer_return','RET-1','2026-11-01','Return','approved',2000,0,2000,2,'maker','reviewer',0,0);\
             INSERT INTO commerce_return_lines(id,return_id,fulfillment_line_id,product_id,quantity_milli,value_minor,subtotal_minor,tax_minor,ordinal) VALUES('plain-return-line','return-1','plain-fulfilled','plain-product',1000,1000,1000,0,0);\
             INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES('approval-key','commerce.return.approve','reviewer','legacy-nonhex','return-1','{}',1,'{\"companyId\":\"company\"}');\
             INSERT INTO commerce_stock(warehouse_id,product_id,quantity_milli,value_minor,version) VALUES('wh-1','plain-product',1000,1000,1);\
             INSERT INTO inventory_quality_holds(id,company_id,branch_id,warehouse_id,product_id,reason,due_date,status,created_by,created_at,updated_at,quantity_scope,held_quantity_milli,source_type,source_id,lot_id) VALUES('quality-return-approval-key-0','company','branch-1','wh-1','plain-product','Returned','2026-11-10','held','reviewer',1,1,'partial',1000,'customer_return','plain-return-line',NULL);\
             INSERT INTO inventory_counts(id,company_id,branch_id,warehouse_id,number,count_date,reason,status,quality_hold_id,created_by,prepared_by,created_at,updated_at) VALUES('quality-scrap-plain','company','branch-1','wh-1','QC-plain','2026-11-10','scrap','rejected','quality-return-approval-key-0','maker','maker',0,0);\
             INSERT INTO inventory_count_lines(id,count_id,product_id,product_version,description,unit,snapshot_quantity_milli,snapshot_value_minor,snapshot_version,counted_quantity_milli,counted_value_minor,ordinal) VALUES('line-quality','quality-scrap-plain','plain-product',1,'Product','pcs',1000,1000,1,500,500,0);\
             UPDATE inventory_quality_holds SET last_result='fail',status='disposition_pending',disposition_kind='scrap',disposition_reason='Failed',disposition_requested_by='maker',disposition_count_id='quality-scrap-plain',disposition_quantity_milli=500 WHERE id='quality-return-approval-key-0';\
             INSERT INTO inventory_quality_disposition_events(id,hold_id,count_id,action,actor_id,reviewed_version,reason,created_at) VALUES('quality-disposition-plain','quality-return-approval-key-0','quality-scrap-plain','request','maker',1,'Failed',0);\
             INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,authority_json,created_at) VALUES('plain','quality.hold.disposition.scrap','maker','legacy-nonhex','quality-return-approval-key-0','{\"countId\":\"quality-scrap-plain\"}','{\"companyId\":\"company\"}',1);\
             ";

    async fn setup(pool: &erpx_platform_runtime_server::public::postgres::DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = erpx_platform_runtime_server::public::postgres::load_migrations(
            &root,
            erpx_platform_runtime_server::public::postgres::MigrationTrack::HoldingWrite,
        )
        .await
        .unwrap();
        erpx_platform_runtime_server::public::postgres::migrate_database(
            pool,
            erpx_platform_runtime_server::public::postgres::MigrationTrack::HoldingWrite,
            &files,
        )
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn count_attachment_witness_standard_marked_quality_and_denials_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            sqlx::raw_sql(FIXTURE_SQL)
                .execute(&mut *transaction)
                .await
                .unwrap();
            let now = TimestampMillis::new(NOW);
            let allow = FakeAuthority { allowed: true };
            let deny = FakeAuthority { allowed: false };
            let enforced = InventoryEnforcementMode::Enforced;
            let write = CountAttachmentOperation::Write;

            // Outside the family: no witness, no reads.
            assert_eq!(
                authorize_count_attachment_purchase_pg(
                    &mut transaction,
                    &actor(),
                    "inventory_transfer",
                    "count-plain",
                    write,
                    CountAttachmentCtx {
                        mode: enforced,
                        now,
                        facts: &FakeFacts::granted(),
                        authority: &allow,
                    },
                )
                .await
                .unwrap(),
                None
            );
            // Unmarked + disabled enforcement: no witness even though
            // the count exists.
            assert_eq!(
                authorize_count_attachment_purchase_pg(
                    &mut transaction,
                    &actor(),
                    "stock_count",
                    "count-plain",
                    write,
                    CountAttachmentCtx {
                        mode: InventoryEnforcementMode::Disabled,
                        now,
                        facts: &FakeFacts::granted(),
                        authority: &allow,
                    },
                )
                .await
                .unwrap(),
                None
            );

            // Standard aggregate path: supply.counts headline, no
            // per-kind witnesses.
            let scope = authorize_count_attachment_purchase_pg(
                &mut transaction,
                &actor(),
                "stock_count",
                "count-plain",
                write,
                CountAttachmentCtx {
                    mode: enforced,
                    now,
                    facts: &FakeFacts::granted(),
                    authority: &allow,
                },
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(scope.capability, "supply.counts");
            assert!(scope.additional_capabilities.is_empty());
            assert!(!scope.is_marked());
            assert!(scope.quality_witness.is_none());
            assert!(!scope.witness.is_empty());

            // History denied at the purchased read (before scope):
            // retained history message.
            let no_history = FakeFacts::new(&[("supply.counts", axes(true, true, false))]);
            assert_eq!(
                code(
                    authorize_count_attachment_purchase_pg(
                        &mut transaction,
                        &actor(),
                        "stock_count",
                        "count-plain",
                        write,
                        CountAttachmentCtx {
                            mode: enforced,
                            now,
                            facts: &no_history,
                            authority: &allow,
                        },
                    )
                    .await
                    .unwrap_err()
                ),
                (
                    FailureKind::Forbidden,
                    "PACKAGE_REQUIRED",
                    "Stock counts require the Supply purchase or retained history."
                )
            );

            // Settle denied at the capability check (history passes
            // the read): retained checkPurchasedCapability message.
            let no_settle = FakeFacts::new(&[("supply.counts", axes(true, false, true))]);
            assert_eq!(
                code(
                    authorize_count_attachment_purchase_pg(
                        &mut transaction,
                        &actor(),
                        "inventory_stock_count",
                        "count-plain",
                        write,
                        CountAttachmentCtx {
                            mode: enforced,
                            now,
                            facts: &no_settle,
                            authority: &allow,
                        },
                    )
                    .await
                    .unwrap_err()
                ),
                (
                    FailureKind::Forbidden,
                    "PACKAGE_REQUIRED",
                    "This package does not permit the requested work."
                )
            );

            // Unknown count: purchased read resolves the standard
            // aggregate, then the scoped source row 404s.
            assert_eq!(
                code(
                    authorize_count_attachment_purchase_pg(
                        &mut transaction,
                        &actor(),
                        "stock_count",
                        "count-missing",
                        write,
                        CountAttachmentCtx {
                            mode: enforced,
                            now,
                            facts: &FakeFacts::granted(),
                            authority: &allow,
                        },
                    )
                    .await
                    .unwrap_err()
                ),
                (
                    FailureKind::NotFound,
                    "COUNT_NOT_FOUND",
                    "Stock count not found in this workspace."
                )
            );

            // Marked initial branch: first capability + remaining
            // kind set, enforced checks, initial witness present.
            let marked = authorize_count_attachment_purchase_pg(
                &mut transaction,
                &actor(),
                "stock_count",
                "count-cmd-init",
                write,
                CountAttachmentCtx {
                    mode: enforced,
                    now,
                    facts: &FakeFacts::granted(),
                    authority: &allow,
                },
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(marked.capability, "sales.orders");
            assert_eq!(
                marked.additional_capabilities,
                ["inventory.stock-core", "finance.sales-posting"]
            );
            assert!(marked.initial_witness.is_some());
            assert!(marked.is_marked());

            // Marked authority denial surfaces verbatim (stub port).
            assert_eq!(
                code(
                    authorize_count_attachment_purchase_pg(
                        &mut transaction,
                        &actor(),
                        "stock_count",
                        "count-cmd-init",
                        write,
                        CountAttachmentCtx {
                            mode: enforced,
                            now,
                            facts: &FakeFacts::granted(),
                            authority: &deny,
                        },
                    )
                    .await
                    .unwrap_err()
                ),
                (
                    FailureKind::Forbidden,
                    "QUEUED_AUTHORITY_CHANGED",
                    "The original queued assignment or principal is no longer current."
                )
            );

            // Service-marked without its source relations: the
            // service pre-check 404s with the kind message before
            // the purchased read.
            assert_eq!(
                code(
                    authorize_count_attachment_purchase_pg(
                        &mut transaction,
                        &actor(),
                        "stock_count",
                        "count-svc",
                        write,
                        CountAttachmentCtx {
                            mode: enforced,
                            now,
                            facts: &FakeFacts::granted(),
                            authority: &allow,
                        },
                    )
                    .await
                    .unwrap_err()
                ),
                (
                    FailureKind::NotFound,
                    "ATTACHMENT_TARGET_NOT_FOUND",
                    "The original Service physical Count source is unavailable."
                )
            );

            // Quality-disposal branch: supply.counts denies settle
            // (history granted so the read passes), the quality image
            // substitutes sales.orders + inventory.stock-core.
            let quality_facts = FakeFacts::new(&[
                ("supply.counts", axes(true, false, true)),
                ("sales.orders", axes(true, true, true)),
                ("inventory.stock-core", axes(true, true, true)),
            ]);
            let quality = authorize_count_attachment_purchase_pg(
                &mut transaction,
                &actor(),
                "stock_count",
                "quality-scrap-plain",
                write,
                CountAttachmentCtx {
                    mode: enforced,
                    now,
                    facts: &quality_facts,
                    authority: &allow,
                },
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(quality.capability, "sales.orders");
            assert_eq!(quality.additional_capabilities, ["inventory.stock-core"]);
            assert!(quality.quality_witness.is_some());
            assert!(!quality.is_marked());

            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
