//! Owner-local per-count source-access resolution for Work Projection
//! stock-count rows.
//!
//! Rust port of the retained TypeScript `readCountSourceAccess`
//! (`adapters/count-purchases.ts`), the read half behind
//! `countSourceAccess(id)` / `requireCountPurchasedRead`:
//!
//! 1. marked initial-physical branches (service, POS, manufacturing,
//!    initial — retained detection order) run before the commerce
//!    enforcement-mode check, exactly like retained:
//!    marker detection via the registered `RD_COUNT_MARKED_EXISTS`
//!    plan (company-agnostic routing hint), scope/permission
//!    pre-checks (`INVENTORY_SCOPE_REQUIRED` / `PERMISSION_REQUIRED`),
//!    the composition-bound [`MarkedCountAuthorityPort`] (the retained
//!    `requireQueuedCommandAuthority` + production-module revalidation
//!    inside `require*InitialPhysicalStockHistory`), the scoped native
//!    source proof (`RD_*_COUNT_SOURCE_PROOF`, binds
//!    `[id, companyId, branchId, branchId]`; absent proof is
//!    `404 COUNT_NOT_FOUND`), and the enforced `history` purpose over
//!    every capability of the kind (any denial is `403
//!    PACKAGE_REQUIRED`, the retained `checkPurchasedCapability`
//!    history code). Proven marked rows return `history: true` with
//!    `new_work` / `settle_existing` as the conjunction over the
//!    kind's capability set and `revision` from its first capability.
//! 2. the standard branch: disabled enforcement returns `None` with
//!    no further read (the retained `undefined`); otherwise the
//!    retained `current()` revalidation runs (non-department
//!    `inventory.read` actor whose assignment still passes the
//!    registered `INVENTORY_RD_COUNT_SCOPE_ALLOWED` probe, else
//!    `403 COUNT_ACCESS_CHANGED`), the Quality-disposal source probe
//!    (`INVENTORY_RD_QUALITY_COUNT_SOURCE`, the retained
//!    `qualityDisposalCountSource` — customer-return-kind disposal
//!    rows only, capabilities `sales.orders` +
//!    `inventory.stock-core`), and the `supply.counts` aggregation:
//!    `new_work` verbatim, `settle_existing` / `history` additionally
//!    admitted when every Quality-disposal capability grants that
//!    purpose, `revision` from `supply.counts`.
//!
//! Axes split (the `quality_purchase_source` precedent): the PG half
//! below resolves only owner-side facts (marker, proof, current
//! verdict, Quality-disposal probe) on the caller's connection; the
//! purchased axes themselves come from the composition-supplied
//! [`CountPurchaseAxesResolver`] (prepared `readPurchasedAccesses`
//! facts for the union of count capabilities, keyed by branch
//! context because marked branches read enforced axes while the
//! standard branch reads commerce-mode axes). Aggregation is pure
//! and fail-loud: a capability the resolver has not resolved errors
//! `COUNT_PURCHASE_AXES_UNAVAILABLE` instead of silently denying or
//! admitting — bind [`PreparedCountPurchaseAxes`], never
//! [`UnavailableCountPurchaseAxesResolver`], in production wiring.
//!
//! Source-row existence is deliberately not decided here, exactly
//! like the retained reader: `requireCountPurchasedRead` checks the
//! scoped source row after this read, and Work Projection rows
//! already come from the scoped count-history list plans. An unknown
//! unmarked id therefore resolves to the standard aggregate in
//! shadow/enforced modes and `None` in disabled mode.
//!
//! Composition wiring for `stock_count_rows`: after
//! `read_stock_count_work_rows` returns rows carrying the aggregate
//! `supply.counts` axes, resolve this port per row id on the same
//! connection (see [`count_source_accesses_pg`]) and overwrite each
//! row's `purchase_new_work` / `purchase_settle_existing` from
//! [`CountSourceAccessFacts::source_access`]; a `None` fact (disabled
//! enforcement, unmarked row) leaves the aggregate axes untouched,
//! mirroring `access?.<axis> !== false`.
use crate::adapters::flow_purchase_guard::{
    InventoryEnforcementMode, InventoryFlowActor, require_count_current, statement_sql,
};
use crate::adapters::marked_count_authority::{
    MarkedCountAuthorityPort, MarkedCountKind, package_required, permission_required,
    proof_missing, scope_required,
};
use crate::adapters::native_command_sql::{
    INVENTORY_RD_QUALITY_COUNT_SOURCE, RD_COUNT_MARKED_EXISTS,
};
use crate::adapters::stock_count_work::StockCountSourceAccess;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use sqlx::{AssertSqlSafe, PgConnection};
use std::collections::BTreeMap;

type Error = PgTransactionError<BusinessError>;
type TxResult<T> = Result<T, Error>;

/// Contract version of this count-source-access port.
pub const CONTRACT_VERSION: &str = "inventory.count-source-access.v1";

/// The aggregate capability of the standard branch.
pub const COUNT_CAPABILITY: &str = "supply.counts";

/// Retained `qualityDisposalCountSource` capability set: a proven
/// Quality-disposal count also settles / retains history through
/// `sales.orders` + `inventory.stock-core`.
pub const QUALITY_DISPOSAL_CAPABILITIES: [&str; 2] = ["sales.orders", "inventory.stock-core"];

/// One capability's purchased axes plus the revision the retained
/// `readPurchasedAccesses` stamps on it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CountCapabilityAxes {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
    pub revision: String,
}

impl CountCapabilityAxes {
    /// Denied axes with an empty revision (prepared-resolver filler
    /// for capabilities composition resolved as denied).
    pub fn denied() -> Self {
        Self {
            new_work: false,
            settle_existing: false,
            history: false,
            revision: String::new(),
        }
    }
}

/// Which retained branch is asking for purchased axes. The marked
/// branches always read `readPurchasedAccesses` in enforced mode;
/// the standard branch reads it in the commerce enforcement mode —
/// and `inventory.stock-core` appears in both, so one capability can
/// legitimately carry different axes per branch (shadow standard
/// axes admit while enforced marked axes follow grants).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CountAxesContext {
    Marked,
    Standard,
}

/// Composition-supplied purchased-access surface: prepared
/// `readPurchasedAccesses` facts keyed by capability and branch
/// context. `None` means the capability was not resolved for this
/// unit — aggregation fails loud instead of guessing.
pub trait CountPurchaseAxesResolver: Send + Sync {
    fn purchased(&self, capability: &str, context: CountAxesContext)
    -> Option<CountCapabilityAxes>;
}

impl CountPurchaseAxesResolver for BTreeMap<String, CountCapabilityAxes> {
    /// Single-map form: both branch contexts read the same facts.
    /// Correct when the commerce mode is enforced (the retained
    /// branches then coincide), or when composition deliberately
    /// unified the maps; otherwise bind
    /// [`PreparedCountPurchaseAxes`] with per-branch maps.
    fn purchased(
        &self,
        capability: &str,
        _context: CountAxesContext,
    ) -> Option<CountCapabilityAxes> {
        self.get(capability).cloned()
    }
}

/// Prepared axes resolver composition binds after resolving, on its
/// Holding connection, the marked-branch capabilities in enforced
/// mode and the standard-branch capabilities (`supply.counts` plus
/// the Quality-disposal set) in the commerce enforcement mode.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PreparedCountPurchaseAxes {
    pub marked_axes: BTreeMap<String, CountCapabilityAxes>,
    pub standard_axes: BTreeMap<String, CountCapabilityAxes>,
}

impl PreparedCountPurchaseAxes {
    pub fn new(
        marked_axes: BTreeMap<String, CountCapabilityAxes>,
        standard_axes: BTreeMap<String, CountCapabilityAxes>,
    ) -> Self {
        Self {
            marked_axes,
            standard_axes,
        }
    }

    /// Both branch contexts read the same facts (enforced commerce
    /// mode, where the retained branches coincide).
    pub fn unified(axes: BTreeMap<String, CountCapabilityAxes>) -> Self {
        Self {
            marked_axes: axes.clone(),
            standard_axes: axes,
        }
    }
}

impl CountPurchaseAxesResolver for PreparedCountPurchaseAxes {
    fn purchased(
        &self,
        capability: &str,
        context: CountAxesContext,
    ) -> Option<CountCapabilityAxes> {
        let map = match context {
            CountAxesContext::Marked => &self.marked_axes,
            CountAxesContext::Standard => &self.standard_axes,
        };
        map.get(capability).cloned()
    }
}

/// Fail-loud resolver used when composition has not bound the
/// purchased-access surface: every aggregation errors
/// `COUNT_PURCHASE_AXES_UNAVAILABLE`.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailableCountPurchaseAxesResolver;

impl CountPurchaseAxesResolver for UnavailableCountPurchaseAxesResolver {
    fn purchased(
        &self,
        _capability: &str,
        _context: CountAxesContext,
    ) -> Option<CountCapabilityAxes> {
        None
    }
}

fn axes_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COUNT_PURCHASE_AXES_UNAVAILABLE",
        "Resolve the count purchase axes before reading count source access.",
    )
}

/// Which retained branch resolved a count's source access.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CountSourceAccessKind {
    Marked(MarkedCountKind),
    QualityDisposal,
    Standard,
}

/// Resolved per-count source access (retained
/// `{newWork, settleExisting, history, revision}` plus the branch
/// classification and the enforced-mode flag
/// [`StockCountSourceAccess`] consumes).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CountSourceAccessFacts {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
    pub revision: String,
    pub enforced: bool,
    pub kind: CountSourceAccessKind,
    pub capabilities: Vec<String>,
}

impl CountSourceAccessFacts {
    /// The `StockCountSourceAccess`-compatible axes composition
    /// stamps onto a stock-count work row.
    pub fn source_access(&self) -> StockCountSourceAccess {
        StockCountSourceAccess {
            new_work: self.new_work,
            settle_existing: self.settle_existing,
            history: self.history,
            enforced: self.enforced,
        }
    }

    pub fn marked_kind(&self) -> Option<MarkedCountKind> {
        match self.kind {
            CountSourceAccessKind::Marked(kind) => Some(kind),
            _ => None,
        }
    }
}

fn pick(
    axes: &dyn CountPurchaseAxesResolver,
    capability: &str,
    context: CountAxesContext,
) -> Result<CountCapabilityAxes, BusinessError> {
    axes.purchased(capability, context)
        .ok_or_else(axes_unavailable)
}

/// Retained marked-branch aggregation: enforced `history` over every
/// capability of the kind (else `PACKAGE_REQUIRED`, the
/// `require*InitialPhysicalStockHistory` history code), then
/// `new_work` / `settle_existing` conjunctions and the first
/// capability's revision; `history` is retained `true`.
pub fn aggregate_marked_count_axes(
    kind: MarkedCountKind,
    axes: &dyn CountPurchaseAxesResolver,
) -> Result<CountSourceAccessFacts, BusinessError> {
    let capabilities = kind.capabilities();
    let mut picked = Vec::with_capacity(capabilities.len());
    for capability in capabilities {
        picked.push(pick(axes, capability, CountAxesContext::Marked)?);
    }
    if picked.iter().any(|axes| !axes.history) {
        return Err(package_required());
    }
    Ok(CountSourceAccessFacts {
        new_work: picked.iter().all(|axes| axes.new_work),
        settle_existing: picked.iter().all(|axes| axes.settle_existing),
        history: true,
        revision: picked[0].revision.clone(),
        enforced: true,
        kind: CountSourceAccessKind::Marked(kind),
        capabilities: capabilities
            .iter()
            .map(|capability| (*capability).to_owned())
            .collect(),
    })
}

/// Retained standard-branch aggregation: `supply.counts` axes
/// verbatim, with `settle_existing` / `history` additionally admitted
/// when every Quality-disposal capability grants that purpose.
pub fn aggregate_standard_count_axes(
    quality_disposal: bool,
    axes: &dyn CountPurchaseAxesResolver,
) -> Result<CountSourceAccessFacts, BusinessError> {
    let supply = pick(axes, COUNT_CAPABILITY, CountAxesContext::Standard)?;
    let mut capabilities = vec![COUNT_CAPABILITY.to_owned()];
    let (settle_existing, history) = if quality_disposal {
        let mut quality = Vec::with_capacity(QUALITY_DISPOSAL_CAPABILITIES.len());
        for capability in QUALITY_DISPOSAL_CAPABILITIES {
            quality.push(pick(axes, capability, CountAxesContext::Standard)?);
            capabilities.push(capability.to_owned());
        }
        (
            supply.settle_existing || quality.iter().all(|axes| axes.settle_existing),
            supply.history || quality.iter().all(|axes| axes.history),
        )
    } else {
        (supply.settle_existing, supply.history)
    };
    Ok(CountSourceAccessFacts {
        new_work: supply.new_work,
        settle_existing,
        history,
        revision: supply.revision.clone(),
        enforced: false,
        kind: if quality_disposal {
            CountSourceAccessKind::QualityDisposal
        } else {
            CountSourceAccessKind::Standard
        },
        capabilities,
    })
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

/// Retained `readCountSourceAccess` for one count (or the workspace
/// aggregate when `id` is `None`) on the caller's connection.
///
/// `mode` is the caller's resolved commerce enforcement mode
/// (disabled admits with `None` on the standard branch but marked
/// branches still run, exactly like retained); `axes` is the
/// composition-prepared purchased-access surface for this unit;
/// `authority` is the composition-bound queued-authority /
/// production-module port the marked `require*History` checks run
/// through. No transaction is opened, locked or committed here.
pub async fn count_source_access_pg(
    connection: &mut PgConnection,
    actor: &InventoryFlowActor,
    id: Option<&str>,
    mode: InventoryEnforcementMode,
    now: TimestampMillis,
    axes: &dyn CountPurchaseAxesResolver,
    authority: &dyn MarkedCountAuthorityPort,
) -> TxResult<Option<CountSourceAccessFacts>> {
    if let Some(id) = id {
        if let Some(kind) = detect_marked_kind(connection, id).await? {
            if actor.department_id.is_some() {
                return Err(scope_required().into());
            }
            if !actor.has_inventory_read {
                return Err(permission_required().into());
            }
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
            if proof.is_none() {
                return Err(proof_missing().into());
            }
            let facts = aggregate_marked_count_axes(kind, axes).map_err(Error::from)?;
            return Ok(Some(facts));
        }
    }
    if mode == InventoryEnforcementMode::Disabled {
        return Ok(None);
    }
    require_count_current(connection, actor).await?;
    let quality_disposal = match id {
        Some(id) => {
            let source: Option<String> = sqlx::query_scalar(AssertSqlSafe(
                statement_sql(INVENTORY_RD_QUALITY_COUNT_SOURCE).as_str(),
            ))
            .bind(id)
            .bind(&actor.company_id)
            .bind(actor.branch_id.as_deref())
            .bind(actor.branch_id.as_deref())
            .fetch_optional(&mut *connection)
            .await?;
            source.is_some()
        }
        None => false,
    };
    let mut facts = aggregate_standard_count_axes(quality_disposal, axes).map_err(Error::from)?;
    facts.enforced = mode == InventoryEnforcementMode::Enforced;
    Ok(Some(facts))
}

/// Per-row form for Work Projection stock-count rows: resolve
/// [`count_source_access_pg`] for every id on the caller's
/// connection, in input order. Composition stamps
/// [`CountSourceAccessFacts::source_access`] axes onto each row that
/// resolves to `Some` facts.
pub async fn count_source_accesses_pg(
    connection: &mut PgConnection,
    actor: &InventoryFlowActor,
    ids: &[String],
    mode: InventoryEnforcementMode,
    now: TimestampMillis,
    axes: &dyn CountPurchaseAxesResolver,
    authority: &dyn MarkedCountAuthorityPort,
) -> TxResult<Vec<(String, Option<CountSourceAccessFacts>)>> {
    let mut resolved = Vec::with_capacity(ids.len());
    for id in ids {
        let facts =
            count_source_access_pg(connection, actor, Some(id), mode, now, axes, authority).await?;
        resolved.push((id.clone(), facts));
    }
    Ok(resolved)
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use erpx_platform_runtime_server::public::postgres::PgWorkFuture;
    use sqlx::Connection;
    use std::collections::BTreeMap;

    const NOW: i64 = 1_700_000_000_000;

    fn axes_of(entry: (&str, bool, bool, bool, &str)) -> (String, CountCapabilityAxes) {
        (
            entry.0.to_owned(),
            CountCapabilityAxes {
                new_work: entry.1,
                settle_existing: entry.2,
                history: entry.3,
                revision: entry.4.to_owned(),
            },
        )
    }

    /// supply.counts denies settle/history; each marked kind mixes
    /// axes so conjunctions are observable per capability set. The
    /// Quality-disposal pair (`sales.orders`,
    /// `inventory.stock-core`) grants settle+history while core
    /// denies new-work.
    fn prepared_map() -> BTreeMap<String, CountCapabilityAxes> {
        BTreeMap::from([
            axes_of(("supply.counts", true, false, false, "rev-counts")),
            axes_of(("sales.orders", true, true, true, "rev-sales")),
            axes_of(("inventory.stock-core", false, true, true, "rev-core")),
            axes_of(("finance.sales-posting", true, true, true, "rev-fin-sales")),
            axes_of(("service.orders", true, false, true, "rev-svc-orders")),
            axes_of(("service.parts-assets", true, true, true, "rev-svc-parts")),
            axes_of(("finance.service-invoice", false, true, true, "rev-fin-svc")),
            axes_of(("pos.sales", true, true, true, "rev-pos-sales")),
            axes_of(("finance.pos-posting", false, false, true, "rev-fin-pos")),
            axes_of(("manufacturing.materials", true, true, true, "rev-mfg-mat")),
            axes_of(("manufacturing.costs", false, true, true, "rev-mfg-costs")),
            axes_of((
                "finance.production-costing",
                true,
                false,
                true,
                "rev-fin-prod",
            )),
        ])
    }

    fn prepared() -> PreparedCountPurchaseAxes {
        PreparedCountPurchaseAxes::unified(prepared_map())
    }

    #[test]
    fn marked_aggregation_conjoins_each_kind_capability_set() {
        let axes = prepared();
        let service = aggregate_marked_count_axes(MarkedCountKind::Service, &axes).unwrap();
        assert_eq!(
            (service.new_work, service.settle_existing, service.history),
            (false, false, true)
        );
        assert_eq!(service.revision, "rev-svc-orders");
        assert!(service.enforced);
        assert_eq!(
            service.capabilities,
            [
                "service.orders",
                "service.parts-assets",
                "finance.service-invoice"
            ]
        );

        let pos = aggregate_marked_count_axes(MarkedCountKind::Pos, &axes).unwrap();
        assert_eq!(
            (pos.new_work, pos.settle_existing, pos.history),
            (false, false, true)
        );
        assert_eq!(pos.revision, "rev-pos-sales");

        let manufacturing =
            aggregate_marked_count_axes(MarkedCountKind::Manufacturing, &axes).unwrap();
        assert_eq!(
            (
                manufacturing.new_work,
                manufacturing.settle_existing,
                manufacturing.history
            ),
            (false, false, true)
        );
        assert_eq!(manufacturing.revision, "rev-mfg-mat");
        assert_eq!(manufacturing.capabilities.len(), 4);

        let initial = aggregate_marked_count_axes(MarkedCountKind::Initial, &axes).unwrap();
        assert_eq!(
            (initial.new_work, initial.settle_existing, initial.history),
            (false, true, true)
        );
        assert_eq!(initial.revision, "rev-sales");
        assert_eq!(initial.source_access().enforced, true);
    }

    #[test]
    fn marked_aggregation_requires_enforced_history_and_resolved_axes() {
        let mut denied_map = prepared_map();
        denied_map.insert(
            "sales.orders".into(),
            CountCapabilityAxes {
                history: false,
                ..CountCapabilityAxes::denied()
            },
        );
        let denied = PreparedCountPurchaseAxes::unified(denied_map);
        let error = aggregate_marked_count_axes(MarkedCountKind::Initial, &denied).unwrap_err();
        assert_eq!(error.code, "PACKAGE_REQUIRED");

        let error = aggregate_marked_count_axes(
            MarkedCountKind::Service,
            &UnavailableCountPurchaseAxesResolver,
        )
        .unwrap_err();
        assert_eq!(error.code, "COUNT_PURCHASE_AXES_UNAVAILABLE");
        let error = aggregate_standard_count_axes(false, &UnavailableCountPurchaseAxesResolver)
            .unwrap_err();
        assert_eq!(error.code, "COUNT_PURCHASE_AXES_UNAVAILABLE");
    }

    #[test]
    fn standard_aggregation_applies_quality_disposal_or_semantics() {
        let axes = prepared();
        let plain = aggregate_standard_count_axes(false, &axes).unwrap();
        assert_eq!(
            (plain.new_work, plain.settle_existing, plain.history),
            (true, false, false)
        );
        assert_eq!(plain.revision, "rev-counts");
        assert_eq!(plain.kind, CountSourceAccessKind::Standard);
        assert_eq!(plain.capabilities, ["supply.counts"]);

        let quality = aggregate_standard_count_axes(true, &axes).unwrap();
        assert_eq!(
            (quality.new_work, quality.settle_existing, quality.history),
            (true, true, true)
        );
        assert_eq!(quality.kind, CountSourceAccessKind::QualityDisposal);
        assert_eq!(
            quality.capabilities,
            ["supply.counts", "sales.orders", "inventory.stock-core"]
        );

        // One Quality-disposal capability denying history removes the
        // history OR-branch while settle still passes.
        let mut partial_map = prepared_map();
        partial_map.insert(
            "inventory.stock-core".into(),
            CountCapabilityAxes {
                new_work: false,
                settle_existing: true,
                history: false,
                revision: "rev-core".into(),
            },
        );
        let partial = PreparedCountPurchaseAxes::unified(partial_map);
        let quality = aggregate_standard_count_axes(true, &partial).unwrap();
        assert_eq!(
            (quality.new_work, quality.settle_existing, quality.history),
            (true, true, false)
        );
    }

    #[test]
    fn branch_contexts_read_separate_prepared_maps() {
        // `inventory.stock-core` denies history in the enforced
        // marked map but grants it in the standard map: the marked
        // aggregation refuses while the Quality-disposal standard
        // aggregation still admits history through the standard map.
        let mut marked_map = prepared_map();
        marked_map.insert(
            "inventory.stock-core".into(),
            CountCapabilityAxes {
                history: false,
                ..CountCapabilityAxes::denied()
            },
        );
        let split = PreparedCountPurchaseAxes::new(marked_map, prepared_map());
        let error = aggregate_marked_count_axes(MarkedCountKind::Pos, &split).unwrap_err();
        assert_eq!(error.code, "PACKAGE_REQUIRED");
        let quality = aggregate_standard_count_axes(true, &split).unwrap();
        assert!(quality.history);
        assert_eq!(quality.kind, CountSourceAccessKind::QualityDisposal);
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

    fn code(error: Error) -> (FailureKind, String) {
        match error {
            PgTransactionError::Business(error) => (error.kind, error.code.to_string()),
            PgTransactionError::Persistence(error) => {
                panic!("business error must stay business: {error:?}")
            }
        }
    }

    // Fixture rows land inside the test transaction: the reciprocal
    // initial-source constraint triggers are deferred, so the
    // rolled-back unit observes marked receipts / Quality-disposal
    // rows without committing a source relation (same pattern as
    // `marked_count_authority` tests). The Quality-disposal chain
    // mirrors `seed_customer_return` + `seed_return_count` from
    // `tests/integration/inventory/rust-quality-count-origin-postgres.test.rs`
    // on the branch-1 scope.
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
             ('count-cmd-init','company','branch-1','wh-1','CI1','2026-01-01','Initial','draft','count-user','count-user',1,1);\
             INSERT INTO inventory_count_lines(id,count_id,product_id,product_version,description,unit,snapshot_quantity_milli,snapshot_value_minor,snapshot_version,counted_quantity_milli,counted_value_minor,ordinal) VALUES \
             ('line-plain','count-plain','prod-1',1,'Widget','each',0,0,0,0,0,0),\
             ('line-init','count-cmd-init','prod-1',1,'Widget','each',0,0,0,0,0,0);\
             INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES \
             ('cmd-init','inventory.count.create','count-user','req-init','count-cmd-init','{\"id\":\"count-cmd-init\",\"status\":\"draft\",\"version\":\"1\",\"_initialPhysicalStockCount\":{\"kind\":\"initial-physical-stock-count\",\"countId\":\"count-cmd-init\",\"companyId\":\"company\",\"branchId\":\"branch-1\",\"warehouseId\":\"wh-1\",\"productId\":\"prod-1\",\"countCommandId\":\"cmd-init\",\"goodsSetupCommandId\":\"goods-1\",\"goodsSetupRequestHash\":\"hash-goods-1\",\"chartId\":\"chart-1\",\"inventoryAccountId\":\"inv-1\",\"varianceAccountId\":\"var-1\",\"currency\":\"THB\"}}',1,'{\"companyId\":\"company\"}'),\
             ('goods-1','commerce.sales-goods-posting-setup.initialize','count-user','hash-goods-1','company','{\"id\":\"company\",\"status\":\"configured\",\"version\":\"1\"}',1,'{\"companyId\":\"company\"}'),\
             ('cmd-svc-mark','inventory.count.create','count-user','req-svc','count-svc','{\"_serviceInitialPhysicalStockCount\":{\"kind\":\"service-initial-physical-stock-count\"}}',1,'{\"companyId\":\"company\"}'),\
             ('cmd-pos-mark','inventory.count.create','count-user','req-pos','count-pos','{\"_posInitialPhysicalStockCount\":{\"kind\":\"pos-initial-physical-stock-count\"}}',1,'{\"companyId\":\"company\"}'),\
             ('cmd-mfg-mark','inventory.count.create','count-user','req-mfg','count-mfg','{\"_manufacturingInitialPhysicalStockCount\":{\"kind\":\"manufacturing-initial-physical-stock-count\"}}',1,'{\"companyId\":\"company\"}');\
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

    fn triple(facts: &CountSourceAccessFacts) -> (bool, bool, bool) {
        (facts.new_work, facts.settle_existing, facts.history)
    }

    #[tokio::test]
    async fn count_source_access_end_to_end_over_postgres() {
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
            let axes = prepared();
            let enforced = InventoryEnforcementMode::Enforced;

            // Unmarked aggregate: supply.counts axes verbatim.
            let plain = count_source_access_pg(
                &mut transaction,
                &actor(),
                Some("count-plain"),
                enforced,
                now,
                &axes,
                &allow,
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(triple(&plain), (true, false, false));
            assert_eq!(plain.revision, "rev-counts");
            assert_eq!(plain.kind, CountSourceAccessKind::Standard);
            assert!(plain.enforced);

            // No id resolves the same aggregate; unknown unmarked ids
            // resolve to it too (retained reader decides no source
            // existence), and disabled mode admits with no facts.
            for id in [None, Some("count-missing")] {
                let facts = count_source_access_pg(
                    &mut transaction,
                    &actor(),
                    id,
                    enforced,
                    now,
                    &axes,
                    &allow,
                )
                .await
                .unwrap()
                .unwrap();
                assert_eq!(triple(&facts), (true, false, false));
            }
            assert_eq!(
                count_source_access_pg(
                    &mut transaction,
                    &actor(),
                    Some("count-plain"),
                    InventoryEnforcementMode::Disabled,
                    now,
                    &axes,
                    &allow,
                )
                .await
                .unwrap(),
                None
            );
            let shadow = count_source_access_pg(
                &mut transaction,
                &actor(),
                Some("count-plain"),
                InventoryEnforcementMode::Shadow,
                now,
                &axes,
                &allow,
            )
            .await
            .unwrap()
            .unwrap();
            assert!(!shadow.enforced);

            // Initial-physical marked row: proven history, kind
            // conjunction, first-capability revision — in enforced
            // and disabled modes alike (marked runs before mode).
            for mode in [enforced, InventoryEnforcementMode::Disabled] {
                let marked = count_source_access_pg(
                    &mut transaction,
                    &actor(),
                    Some("count-cmd-init"),
                    mode,
                    now,
                    &axes,
                    &allow,
                )
                .await
                .unwrap()
                .unwrap();
                assert_eq!(triple(&marked), (false, true, true));
                assert_eq!(marked.revision, "rev-sales");
                assert_eq!(marked.marked_kind(), Some(MarkedCountKind::Initial));
                assert!(marked.enforced);
            }

            // Service / POS / manufacturing markers route to their
            // marked branch (before mode + standard aggregation):
            // marker-only receipts carry no scoped proof -> 404.
            for id in ["count-svc", "count-pos", "count-mfg"] {
                for mode in [enforced, InventoryEnforcementMode::Disabled] {
                    let error = count_source_access_pg(
                        &mut transaction,
                        &actor(),
                        Some(id),
                        mode,
                        now,
                        &axes,
                        &allow,
                    )
                    .await
                    .unwrap_err();
                    assert_eq!(
                        code(error),
                        (FailureKind::NotFound, "COUNT_NOT_FOUND".into()),
                        "{id}"
                    );
                }
            }

            // Quality-disposal row: supply axes gain settle/history
            // through sales.orders + inventory.stock-core.
            let quality = count_source_access_pg(
                &mut transaction,
                &actor(),
                Some("quality-scrap-plain"),
                enforced,
                now,
                &axes,
                &allow,
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(triple(&quality), (true, true, true));
            assert_eq!(quality.revision, "rev-counts");
            assert_eq!(quality.kind, CountSourceAccessKind::QualityDisposal);

            // Batch form resolves rows in input order.
            let batch = count_source_accesses_pg(
                &mut transaction,
                &actor(),
                &["count-plain".into(), "quality-scrap-plain".into()],
                enforced,
                now,
                &axes,
                &allow,
            )
            .await
            .unwrap();
            assert_eq!(batch.len(), 2);
            assert_eq!(batch[0].1.as_ref().map(triple), Some((true, false, false)));
            assert_eq!(batch[1].1.as_ref().map(triple), Some((true, true, true)));

            // Stale queued authority refuses the marked branch.
            let error = count_source_access_pg(
                &mut transaction,
                &actor(),
                Some("count-cmd-init"),
                enforced,
                now,
                &axes,
                &deny,
            )
            .await
            .unwrap_err();
            assert_eq!(
                code(error),
                (FailureKind::Forbidden, "QUEUED_AUTHORITY_CHANGED".into())
            );

            // Department scope: marked branch reports the scope code;
            // the standard branch reports the current-assignment code.
            let mut scoped = actor();
            scoped.department_id = Some("dept-1".into());
            let error = count_source_access_pg(
                &mut transaction,
                &scoped,
                Some("count-cmd-init"),
                enforced,
                now,
                &axes,
                &allow,
            )
            .await
            .unwrap_err();
            assert_eq!(
                code(error),
                (FailureKind::Forbidden, "INVENTORY_SCOPE_REQUIRED".into())
            );
            let error = count_source_access_pg(
                &mut transaction,
                &scoped,
                Some("count-plain"),
                enforced,
                now,
                &axes,
                &allow,
            )
            .await
            .unwrap_err();
            assert_eq!(
                code(error),
                (FailureKind::Forbidden, "COUNT_ACCESS_CHANGED".into())
            );

            // Unbound axes fail loud instead of guessing.
            let error = count_source_access_pg(
                &mut transaction,
                &actor(),
                Some("count-plain"),
                enforced,
                now,
                &UnavailableCountPurchaseAxesResolver,
                &allow,
            )
            .await
            .unwrap_err();
            assert_eq!(
                code(error),
                (
                    FailureKind::Unavailable,
                    "COUNT_PURCHASE_AXES_UNAVAILABLE".into()
                )
            );

            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
