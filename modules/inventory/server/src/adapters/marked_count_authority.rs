//! Owner-local marked initial-physical-stock-count authority/source proof
//! for Workflow flow reads.
//!
//! Exact Rust port of the four marked branches of the retained TypeScript
//! `readCountSourceAccess` guard (`adapters/count-purchases.ts`) as they
//! run through `require*InitialPhysicalStockHistory`
//! (`adapters/{service,pos,manufacturing,}-initial-physical-stock-count-source.ts`):
//!
//! 1. marker detection (`RD_COUNT_MARKED_EXISTS`, company-agnostic routing
//!    hint) in the retained order — service, POS, manufacturing, initial;
//! 2. scope/permission pre-checks — a department actor is
//!    `403 INVENTORY_SCOPE_REQUIRED`, an actor without `inventory.read` is
//!    `403 PERMISSION_REQUIRED` (the retained `requirePermission` codes);
//! 3. queued-command authority revalidation plus the production-module
//!    conjunction for the marker kind, bound by composition through
//!    [`MarkedCountAuthorityPort`] (the retained
//!    `requireQueuedCommandAuthority` + `assertProductionModuleEnabled`);
//! 4. the scoped source proof (`RD_*_COUNT_SOURCE_PROOF` native plan,
//!    binds `[id, companyId, branchId, branchId]`) — absent proof is
//!    `404 COUNT_NOT_FOUND`;
//! 5. enforced purchase history for every capability of the kind — any
//!    denial is `403 PACKAGE_REQUIRED` (the retained
//!    `checkPurchasedCapability(..., 'enforced', history)` code; the
//!    purchase port exposes booleans, so the draining/inactive/dependency
//!    denial codes surface as `PACKAGE_REQUIRED`, exactly as the standard
//!    branch of `flow_purchase_guard` already collapses them).
//!
//! A proven marked count returns `history: true` with
//! `new_work`/`settle_existing` taken as the conjunction over the kind's
//! capabilities (`readPurchasedAccesses(..., 'enforced', ...)` in TS).
//! Marked branches run before the commerce enforcement-mode check and so
//! admit/refuse identically in disabled, shadow, and enforced modes,
//! exactly like the retained guard. An unmarked count returns `None` and
//! the caller falls through to the standard branch unchanged.
//!
//! This module replaces the `FLOW_COUNT_MARKED_PORT_UNAVAILABLE` loud
//! refusal in `flow_purchase_guard`: composition lifts that refusal by
//! binding [`MarkedCountAuthorityPort`] alongside the existing
//! `InventoryPurchaseAccessPort` when it constructs the Workflow
//! `InventoryFlowPurchaseGuard`.
//!
//! Owner-local census for [`PgMarkedCountAuthorityPort`] (the concrete
//! PG adapter below; steps are the retained TS `require*Authority`
//! bodies in `*-initial-physical-stock-count-source.ts`):
//!
//! - covered here, over already-registered inventory plans: the
//!   current-assignment revalidation (`INVENTORY_RD_COUNT_SCOPE_ALLOWED`
//!   — assignment active, principal active, role allows
//!   `inventory.read`, holding/branch scope) refusing with the retained
//!   `403 QUEUED_AUTHORITY_CHANGED`, and — only when `NODE_ENV` is
//!   `production`, exactly like the PMS pure core — one
//!   `company_feature_rollouts` active-row probe per
//!   [`MarkedCountKind::modules`] entry over the same unbuilt rollout
//!   predicate fragment the inventory source-proof plans embed,
//!   refusing with `403 FEATURE_COMING_SOON`;
//! - not covered here (no such fact exists on
//!   [`crate::adapters::flow_purchase_guard::InventoryFlowActor`], so
//!   composition retains them): queued session/principal/version and
//!   captured-IAM/work-context comparisons, the PMS engineering
//!   verification bypass, the release-module registry and Oasis sales
//!   branch, and built-artifact `available` acceptance. Every
//!   uncovered denial direction fails closed: a production engineering
//!   company is refused here, never admitted.
//! - [`UnavailableMarkedCountAuthorityPort`] is the fail-closed default
//!   while composition has bound nothing: `503
//!   INVENTORY_MARKED_COUNT_AUTHORITY_UNAVAILABLE` for every kind.
use crate::adapters::flow_purchase_guard::{
    InventoryFlowActor, InventoryPurchaseAccessPort, InventoryPurchasedAccess, statement_sql,
};
use crate::adapters::native_command_sql::{
    INVENTORY_RD_COUNT_SCOPE_ALLOWED, RD_COUNT_MARKED_EXISTS, RD_INITIAL_COUNT_SOURCE_PROOF,
    RD_MANUFACTURING_COUNT_SOURCE_PROOF, RD_POS_COUNT_SOURCE_PROOF, RD_SERVICE_COUNT_SOURCE_PROOF,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use sqlx::{AssertSqlSafe, PgConnection};

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// One marked initial-physical-stock-count kind, in the retained
/// `readCountSourceAccess` detection order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MarkedCountKind {
    Service,
    Pos,
    Manufacturing,
    Initial,
}

impl MarkedCountKind {
    /// Retained detection order: service, POS, manufacturing, initial.
    pub const DETECTION_ORDER: [MarkedCountKind; 4] = [
        MarkedCountKind::Service,
        MarkedCountKind::Pos,
        MarkedCountKind::Manufacturing,
        MarkedCountKind::Initial,
    ];

    /// The `command_receipts.result_json` marker key the retained
    /// `*-initial-physical-stock-count-source-sql.ts` files define.
    pub fn marker(self) -> &'static str {
        match self {
            MarkedCountKind::Service => "_serviceInitialPhysicalStockCount",
            MarkedCountKind::Pos => "_posInitialPhysicalStockCount",
            MarkedCountKind::Manufacturing => "_manufacturingInitialPhysicalStockCount",
            MarkedCountKind::Initial => "_initialPhysicalStockCount",
        }
    }

    /// Capabilities whose enforced `history` purpose must all be granted
    /// and whose `new-work`/`settle-existing` conjunction forms the
    /// returned access (retained `*InitialPhysicalStockCapabilities`).
    pub fn capabilities(self) -> &'static [&'static str] {
        match self {
            MarkedCountKind::Service => &[
                "service.orders",
                "service.parts-assets",
                "finance.service-invoice",
            ],
            MarkedCountKind::Pos => &["pos.sales", "inventory.stock-core", "finance.pos-posting"],
            MarkedCountKind::Manufacturing => &[
                "manufacturing.materials",
                "manufacturing.costs",
                "inventory.stock-core",
                "finance.production-costing",
            ],
            MarkedCountKind::Initial => &[
                "sales.orders",
                "inventory.stock-core",
                "finance.sales-posting",
            ],
        }
    }

    /// Production modules the retained `require*Authority` asserts enabled
    /// for the company, in retained order.
    pub fn modules(self) -> &'static [&'static str] {
        match self {
            MarkedCountKind::Service => &["field_service", "inventory", "finance"],
            MarkedCountKind::Pos => &["pos", "inventory", "finance"],
            MarkedCountKind::Manufacturing => &["manufacturing", "inventory", "finance"],
            MarkedCountKind::Initial => &["sales", "inventory", "finance"],
        }
    }

    /// Native source-proof read plan the retained
    /// `*InitialPhysicalStockCountSource` helper executes.
    pub fn proof_kind(self) -> &'static str {
        match self {
            MarkedCountKind::Service => RD_SERVICE_COUNT_SOURCE_PROOF,
            MarkedCountKind::Pos => RD_POS_COUNT_SOURCE_PROOF,
            MarkedCountKind::Manufacturing => RD_MANUFACTURING_COUNT_SOURCE_PROOF,
            MarkedCountKind::Initial => RD_INITIAL_COUNT_SOURCE_PROOF,
        }
    }

    /// Wire `seed.kind` the generic Count create accepts for this
    /// kind (inverse of `CountSeedKind::parse` in `counts.rs`).
    pub fn seed_kind(self) -> &'static str {
        match self {
            MarkedCountKind::Service => "service",
            MarkedCountKind::Pos => "pos",
            MarkedCountKind::Manufacturing => "manufacturing",
            MarkedCountKind::Initial => "initial",
        }
    }

    /// Retained record `sourceKind` / seed-proof `kind` for this kind.
    pub fn source_kind(self) -> &'static str {
        match self {
            MarkedCountKind::Service => "service-initial-physical-stock-count",
            MarkedCountKind::Pos => "pos-initial-physical-stock-count",
            MarkedCountKind::Manufacturing => "manufacturing-initial-physical-stock-count",
            MarkedCountKind::Initial => "initial-physical-stock-count",
        }
    }
}

/// Queued-command authority revalidation and production-module checks for
/// one marked kind, bound by composition. The retained TS runs
/// `requireQueuedCommandAuthority(database, actor, 'inventory.read')`
/// (stale queued assignment/principal/session/IAM/work context is
/// `403 QUEUED_AUTHORITY_CHANGED`) and then
/// `assertProductionModuleEnabled(database, companyId, module)` for every
/// module in [`MarkedCountKind::modules`]. Inventory owns the
/// scope/permission pre-checks, the proof, and the owner-local
/// [`PgMarkedCountAuthorityPort`] over the registered scope plan and
/// rollout probes; composition may still substitute a fuller
/// identity/PMS binding (see the module census).
pub trait MarkedCountAuthorityPort: Send + Sync {
    fn require_marked_authority<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a InventoryFlowActor,
        kind: MarkedCountKind,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, (), BusinessError>;
}

pub(crate) fn scope_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "INVENTORY_SCOPE_REQUIRED",
        "Use a current Company or Branch Stock assignment.",
    )
}

pub(crate) fn permission_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

pub(crate) fn package_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PACKAGE_REQUIRED",
        "Stock counts require the Supply purchase or retained history.",
    )
}

pub(crate) fn proof_missing() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "COUNT_NOT_FOUND",
        "The original Initial Physical Stock Count is unavailable.",
    )
}

/// Retained `requireQueuedCommandAuthority` refusal for the
/// assignment/principal pair (`queued-command-authority.ts`).
pub(crate) fn queued_authority_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "QUEUED_AUTHORITY_CHANGED",
        "The original queued assignment or principal is no longer current.",
    )
}

/// Retained PMS `NOT_ACTIVATED` refusal of
/// `assertProductionModuleEnabled` (wire code shared by every
/// feature-availability denial).
pub(crate) fn module_not_activated() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FEATURE_COMING_SOON",
        "This company has not activated this workflow for the pilot",
    )
}

/// Fail-closed refusal of the unbound default port.
pub(crate) fn marked_authority_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "INVENTORY_MARKED_COUNT_AUTHORITY_UNAVAILABLE",
        "Bind the marked-count authority port.",
    )
}

/// `pms_rd_rollout_active` shape over the unbuilt predicate fragment
/// (`ROLLOUT_ACTIVE_UNBUILT`) already embedded byte-identically in the
/// inventory `RD_*_COUNT_SOURCE_PROOF` plans: binds
/// `[company_id, module_id]`; only a `pilot` row is active while the
/// release artifact is unbuilt.
const SQL_MODULE_ACTIVE: &str = "SELECT EXISTS(SELECT 1 FROM company_feature_rollouts f \
     WHERE f.company_id=$1 AND f.module_id=$2 AND \
     (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE \
     ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))";

/// Production-module half of the retained `require*Authority`, in
/// retained module order. Non-production admits without a read,
/// exactly like the PMS pure core; production refuses the first
/// module with no active rollout row. The engineering bypass, the
/// release registry, the Oasis branch and built-artifact acceptance
/// stay composition-side (see the module census): every divergence
/// fails closed.
async fn require_production_modules(
    connection: &mut PgConnection,
    company_id: &str,
    kind: MarkedCountKind,
    production: bool,
) -> TxResult<()> {
    if !production {
        return Ok(());
    }
    for module in kind.modules() {
        let active: bool = sqlx::query_scalar::<_, bool>(AssertSqlSafe(SQL_MODULE_ACTIVE))
            .bind(company_id)
            .bind(module)
            .fetch_one(&mut *connection)
            .await?;
        if !active {
            return Err(module_not_activated().into());
        }
    }
    Ok(())
}

/// Owner-local PG adapter for [`MarkedCountAuthorityPort`], bound by
/// composition wherever a `&dyn MarkedCountAuthorityPort` is consumed
/// (Workflow flow guard, stock-count attachment/source reads and the
/// native stock-count detail handler). Runs the registered
/// `INVENTORY_RD_COUNT_SCOPE_ALLOWED` plan with the same binds as
/// `require_count_current` — the plan reads the database clock, so
/// `now` is composition context only — then the production-module
/// probes. A department actor never satisfies the plan's holding/
/// branch scope CTE, so it fails closed here as well.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PgMarkedCountAuthorityPort;

impl PgMarkedCountAuthorityPort {
    pub fn new() -> Self {
        Self
    }
}

impl MarkedCountAuthorityPort for PgMarkedCountAuthorityPort {
    fn require_marked_authority<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a InventoryFlowActor,
        kind: MarkedCountKind,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move {
            let allowed: bool = sqlx::query_scalar(AssertSqlSafe(
                statement_sql(INVENTORY_RD_COUNT_SCOPE_ALLOWED).as_str(),
            ))
            .bind(&actor.assignment_id)
            .bind(&actor.user_id)
            .bind(&actor.role)
            .bind("inventory.read")
            .bind(&actor.company_id)
            .bind(actor.branch_id.as_deref())
            .fetch_one(&mut *connection)
            .await?;
            if !allowed {
                return Err(queued_authority_changed().into());
            }
            let production = std::env::var("NODE_ENV").ok().as_deref() == Some("production");
            require_production_modules(connection, &actor.company_id, kind, production).await
        })
    }
}

/// Fail-closed default used while composition has bound no marked
/// authority: every marked kind refuses `503`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct UnavailableMarkedCountAuthorityPort;

impl UnavailableMarkedCountAuthorityPort {
    pub fn new() -> Self {
        Self
    }
}

impl MarkedCountAuthorityPort for UnavailableMarkedCountAuthorityPort {
    fn require_marked_authority<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _actor: &'a InventoryFlowActor,
        _kind: MarkedCountKind,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async { Err(marked_authority_unavailable().into()) })
    }
}

/// Retained marked-branch read half of `requireCountPurchasedRead`.
/// `Ok(None)` means the count carries no marker and the standard branch
/// decides; `Ok(Some(access))` means the marker kind's queued authority,
/// production modules, scoped source proof, and enforced purchase history
/// all proved on this connection.
pub async fn require_marked_count_flow_read(
    connection: &mut PgConnection,
    actor: &InventoryFlowActor,
    id: &str,
    now: TimestampMillis,
    facts: &dyn InventoryPurchaseAccessPort,
    authority: &dyn MarkedCountAuthorityPort,
) -> TxResult<Option<InventoryPurchasedAccess>> {
    let mut kind = None;
    for candidate in MarkedCountKind::DETECTION_ORDER {
        let marked: Option<i32> = sqlx::query_scalar(AssertSqlSafe(
            statement_sql(RD_COUNT_MARKED_EXISTS).as_str(),
        ))
        .bind(candidate.marker())
        .bind(id)
        .fetch_optional(&mut *connection)
        .await?;
        if marked.is_some() {
            kind = Some(candidate);
            break;
        }
    }
    let Some(kind) = kind else {
        return Ok(None);
    };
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
    let capabilities = kind.capabilities();
    let accesses = facts
        .purchased_accesses(
            connection,
            &actor.company_id,
            capabilities,
            crate::adapters::flow_purchase_guard::InventoryEnforcementMode::Enforced,
            now,
        )
        .await?;
    let denied = InventoryPurchasedAccess {
        new_work: false,
        settle_existing: false,
        history: false,
    };
    let pick = |capability: &str| accesses.get(capability).copied().unwrap_or(denied);
    if capabilities
        .iter()
        .any(|capability| !pick(capability).history)
    {
        return Err(package_required().into());
    }
    Ok(Some(InventoryPurchasedAccess {
        new_work: capabilities
            .iter()
            .all(|capability| pick(capability).new_work),
        settle_existing: capabilities
            .iter()
            .all(|capability| pick(capability).settle_existing),
        history: true,
    }))
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use crate::adapters::flow_purchase_guard::InventoryEnforcementMode;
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

    /// Scripted purchase facts over the marked capabilities: `history`
    /// gates the marked branch; `new_work`/`settle` stay scriptable.
    struct FakeFacts {
        history: bool,
        new_work: bool,
        settle: bool,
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
            let (history, new_work, settle) = (self.history, self.new_work, self.settle);
            Box::pin(async move {
                let granted = mode == InventoryEnforcementMode::Shadow;
                Ok(capabilities
                    .iter()
                    .map(|capability| {
                        (
                            (*capability).to_owned(),
                            InventoryPurchasedAccess {
                                new_work: granted || new_work,
                                settle_existing: granted || settle,
                                history: granted || history,
                            },
                        )
                    })
                    .collect())
            })
        }
    }

    /// Scripted queued authority: allows, or refuses with the retained
    /// stale-authority code like `requireQueuedCommandAuthority`.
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

    fn granted() -> FakeFacts {
        FakeFacts {
            history: true,
            new_work: true,
            settle: true,
        }
    }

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

    // Fixture rows are inserted inside the test transaction: the reciprocal
    // initial-source constraint triggers are deferred, so the rolled-back
    // unit observes marked receipts without committing a source relation.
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
             ('prod-1','company','P1','Widget',100,'none');\
             INSERT INTO inventory_counts(id,company_id,branch_id,warehouse_id,number,count_date,reason,status,created_by,prepared_by,created_at,updated_at) VALUES \
             ('count-plain','company','branch-1','wh-1','C0','2026-01-01','Audit','draft','count-user','count-user',1,1),\
             ('count-cmd-init','company','branch-1','wh-1','CI1','2026-01-01','Initial','draft','count-user','count-user',1,1),\
             ('count-cmd-broken','company','branch-1','wh-1','CI2','2026-01-01','Initial','draft','count-user','count-user',1,1);\
             INSERT INTO inventory_count_lines(id,count_id,product_id,product_version,description,unit,snapshot_quantity_milli,snapshot_value_minor,snapshot_version,counted_quantity_milli,counted_value_minor,ordinal) VALUES \
             ('line-plain','count-plain','prod-1',1,'Widget','each',0,0,0,0,0,0),\
             ('line-init','count-cmd-init','prod-1',1,'Widget','each',0,0,0,0,0,0),\
             ('line-broken','count-cmd-broken','prod-1',1,'Widget','each',0,0,0,0,0,0);\
             INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES \
             ('cmd-init','inventory.count.create','count-user','req-init','count-cmd-init','{\"id\":\"count-cmd-init\",\"status\":\"draft\",\"version\":\"1\",\"_initialPhysicalStockCount\":{\"kind\":\"initial-physical-stock-count\",\"countId\":\"count-cmd-init\",\"companyId\":\"company\",\"branchId\":\"branch-1\",\"warehouseId\":\"wh-1\",\"productId\":\"prod-1\",\"countCommandId\":\"cmd-init\",\"goodsSetupCommandId\":\"goods-1\",\"goodsSetupRequestHash\":\"hash-goods-1\",\"chartId\":\"chart-1\",\"inventoryAccountId\":\"inv-1\",\"varianceAccountId\":\"var-1\",\"currency\":\"THB\"}}',1,'{\"companyId\":\"company\"}'),\
             ('goods-1','commerce.sales-goods-posting-setup.initialize','count-user','hash-goods-1','company','{\"id\":\"company\",\"status\":\"configured\",\"version\":\"1\"}',1,'{\"companyId\":\"company\"}'),\
             ('cmd-broken','inventory.count.create','count-user','req-broken','count-cmd-broken','{\"id\":\"count-cmd-broken\",\"status\":\"draft\",\"version\":\"1\",\"_initialPhysicalStockCount\":{\"kind\":\"initial-physical-stock-count\",\"countId\":\"count-cmd-broken\"}}',1,'{\"companyId\":\"company\"}');\
";

    fn code(error: PgTransactionError<BusinessError>) -> (FailureKind, String) {
        match error {
            PgTransactionError::Business(error) => (error.kind, error.code.to_string()),
            PgTransactionError::Persistence(_) => panic!("business error must stay business"),
        }
    }

    #[test]
    fn kind_metadata_matches_retained_ts() {
        let service = MarkedCountKind::Service;
        assert_eq!(service.marker(), "_serviceInitialPhysicalStockCount");
        assert_eq!(
            service.capabilities(),
            [
                "service.orders",
                "service.parts-assets",
                "finance.service-invoice"
            ]
        );
        assert_eq!(service.modules(), ["field_service", "inventory", "finance"]);
        assert_eq!(service.proof_kind(), RD_SERVICE_COUNT_SOURCE_PROOF);
        let pos = MarkedCountKind::Pos;
        assert_eq!(pos.marker(), "_posInitialPhysicalStockCount");
        assert_eq!(
            pos.capabilities(),
            ["pos.sales", "inventory.stock-core", "finance.pos-posting"]
        );
        assert_eq!(pos.modules(), ["pos", "inventory", "finance"]);
        assert_eq!(pos.proof_kind(), RD_POS_COUNT_SOURCE_PROOF);
        let manufacturing = MarkedCountKind::Manufacturing;
        assert_eq!(
            manufacturing.marker(),
            "_manufacturingInitialPhysicalStockCount"
        );
        assert_eq!(
            manufacturing.capabilities(),
            [
                "manufacturing.materials",
                "manufacturing.costs",
                "inventory.stock-core",
                "finance.production-costing"
            ]
        );
        assert_eq!(
            manufacturing.modules(),
            ["manufacturing", "inventory", "finance"]
        );
        assert_eq!(
            manufacturing.proof_kind(),
            RD_MANUFACTURING_COUNT_SOURCE_PROOF
        );
        let initial = MarkedCountKind::Initial;
        assert_eq!(initial.marker(), "_initialPhysicalStockCount");
        assert_eq!(
            initial.capabilities(),
            [
                "sales.orders",
                "inventory.stock-core",
                "finance.sales-posting"
            ]
        );
        assert_eq!(initial.modules(), ["sales", "inventory", "finance"]);
        assert_eq!(initial.proof_kind(), RD_INITIAL_COUNT_SOURCE_PROOF);
        assert_eq!(
            MarkedCountKind::DETECTION_ORDER,
            [
                MarkedCountKind::Service,
                MarkedCountKind::Pos,
                MarkedCountKind::Manufacturing,
                MarkedCountKind::Initial
            ]
        );
    }

    #[test]
    fn kind_seed_and_source_tables_match_count_seed_kind() {
        let cases = [
            (MarkedCountKind::Service, "service", "service-initial-physical-stock-count"),
            (MarkedCountKind::Pos, "pos", "pos-initial-physical-stock-count"),
            (
                MarkedCountKind::Manufacturing,
                "manufacturing",
                "manufacturing-initial-physical-stock-count",
            ),
            (MarkedCountKind::Initial, "initial", "initial-physical-stock-count"),
        ];
        for (kind, seed_kind, source_kind) in cases {
            assert_eq!(kind.seed_kind(), seed_kind);
            assert_eq!(kind.source_kind(), source_kind);
        }
    }

    #[tokio::test]
    async fn marked_and_unmarked_flow_reads() {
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

            // Unmarked counts fall through untouched.
            let plain = require_marked_count_flow_read(
                &mut transaction,
                &actor(),
                "count-plain",
                now,
                &granted(),
                &allow,
            )
            .await
            .unwrap();
            assert_eq!(plain, None);
            let missing = require_marked_count_flow_read(
                &mut transaction,
                &actor(),
                "count-missing",
                now,
                &granted(),
                &allow,
            )
            .await
            .unwrap();
            assert_eq!(missing, None);

            // Marked + proven: history is retained, new-work/settle are
            // the conjunction over the kind's capabilities.
            let access = require_marked_count_flow_read(
                &mut transaction,
                &actor(),
                "count-cmd-init",
                now,
                &granted(),
                &allow,
            )
            .await
            .unwrap();
            assert_eq!(
                access,
                Some(InventoryPurchasedAccess {
                    new_work: true,
                    settle_existing: true,
                    history: true,
                })
            );
            let conjunctive = FakeFacts {
                history: true,
                new_work: true,
                settle: false,
            };
            let access = require_marked_count_flow_read(
                &mut transaction,
                &actor(),
                "count-cmd-init",
                now,
                &conjunctive,
                &allow,
            )
            .await
            .unwrap();
            assert_eq!(
                access,
                Some(InventoryPurchasedAccess {
                    new_work: true,
                    settle_existing: false,
                    history: true,
                })
            );

            // Stale queued authority refuses before the proof is read.
            let error = require_marked_count_flow_read(
                &mut transaction,
                &actor(),
                "count-cmd-init",
                now,
                &granted(),
                &deny,
            )
            .await
            .unwrap_err();
            assert_eq!(
                code(error),
                (FailureKind::Forbidden, "QUEUED_AUTHORITY_CHANGED".into())
            );

            // Department scope and missing permission refuse with the
            // retained authority codes, before purchase facts.
            let mut scoped = actor();
            scoped.department_id = Some("dept-1".into());
            let error = require_marked_count_flow_read(
                &mut transaction,
                &scoped,
                "count-cmd-init",
                now,
                &granted(),
                &allow,
            )
            .await
            .unwrap_err();
            assert_eq!(
                code(error),
                (FailureKind::Forbidden, "INVENTORY_SCOPE_REQUIRED".into())
            );
            let mut unpermitted = actor();
            unpermitted.has_inventory_read = false;
            let error = require_marked_count_flow_read(
                &mut transaction,
                &unpermitted,
                "count-cmd-init",
                now,
                &granted(),
                &allow,
            )
            .await
            .unwrap_err();
            assert_eq!(
                code(error),
                (FailureKind::Forbidden, "PERMISSION_REQUIRED".into())
            );

            // A marker without its source proof is not found.
            let error = require_marked_count_flow_read(
                &mut transaction,
                &actor(),
                "count-cmd-broken",
                now,
                &granted(),
                &allow,
            )
            .await
            .unwrap_err();
            assert_eq!(
                code(error),
                (FailureKind::NotFound, "COUNT_NOT_FOUND".into())
            );

            // Foreign company / foreign branch scopes see no proof.
            let mut foreign_company = actor();
            foreign_company.company_id = "other-company".into();
            let error = require_marked_count_flow_read(
                &mut transaction,
                &foreign_company,
                "count-cmd-init",
                now,
                &granted(),
                &allow,
            )
            .await
            .unwrap_err();
            assert_eq!(
                code(error),
                (FailureKind::NotFound, "COUNT_NOT_FOUND".into())
            );
            let mut foreign_branch = actor();
            foreign_branch.branch_id = Some("branch-2".into());
            let error = require_marked_count_flow_read(
                &mut transaction,
                &foreign_branch,
                "count-cmd-init",
                now,
                &granted(),
                &allow,
            )
            .await
            .unwrap_err();
            assert_eq!(
                code(error),
                (FailureKind::NotFound, "COUNT_NOT_FOUND".into())
            );

            // Enforced history denial refuses the marked branch.
            let no_history = FakeFacts {
                history: false,
                new_work: true,
                settle: true,
            };
            let error = require_marked_count_flow_read(
                &mut transaction,
                &actor(),
                "count-cmd-init",
                now,
                &no_history,
                &allow,
            )
            .await
            .unwrap_err();
            assert_eq!(
                code(error),
                (FailureKind::Forbidden, "PACKAGE_REQUIRED".into())
            );

            transaction.rollback().await.unwrap();
        })
        .await;
    }

    #[test]
    fn pg_and_unavailable_ports_carry_exact_retained_codes() {
        let queued = queued_authority_changed();
        assert_eq!(queued.kind, FailureKind::Forbidden);
        assert_eq!(queued.code, "QUEUED_AUTHORITY_CHANGED");
        assert_eq!(
            queued.message,
            "The original queued assignment or principal is no longer current."
        );
        let module = module_not_activated();
        assert_eq!(module.kind, FailureKind::Forbidden);
        assert_eq!(module.code, "FEATURE_COMING_SOON");
        assert_eq!(
            module.message,
            "This company has not activated this workflow for the pilot"
        );
        let unavailable = marked_authority_unavailable();
        assert_eq!(unavailable.kind, FailureKind::Unavailable);
        assert_eq!(
            unavailable.code,
            "INVENTORY_MARKED_COUNT_AUTHORITY_UNAVAILABLE"
        );
        fn port<T: MarkedCountAuthorityPort>() {}
        port::<PgMarkedCountAuthorityPort>();
        port::<UnavailableMarkedCountAuthorityPort>();
        assert_eq!(
            PgMarkedCountAuthorityPort::default(),
            PgMarkedCountAuthorityPort::new()
        );
        assert_eq!(
            UnavailableMarkedCountAuthorityPort::default(),
            UnavailableMarkedCountAuthorityPort::new()
        );
        // The rollout probe binds [company, module] over the unbuilt
        // fragment embedded in the inventory proof plans.
        assert_eq!(SQL_MODULE_ACTIVE.matches('$').count(), 2);
        assert!(
            SQL_MODULE_ACTIVE
                .contains("f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)")
        );
        assert!(SQL_MODULE_ACTIVE.contains("FROM company_feature_rollouts f"));
    }

    #[tokio::test]
    async fn pg_authority_revalidates_assignment_modules_and_flow() {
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
            // Pilot rollouts for the Initial kind only; every other
            // kind's first module stays unactivated in production.
            sqlx::raw_sql(
                "INSERT INTO company_feature_rollouts(company_id,module_id,rollout_state,reason,changed_by,changed_at) VALUES \
                 ('company','sales','pilot','test','system',1),\
                 ('company','inventory','pilot','test','system',1),\
                 ('company','finance','pilot','test','system',1);",
            )
            .execute(&mut *transaction)
            .await
            .unwrap();
            let now = TimestampMillis::new(NOW);
            let pg = PgMarkedCountAuthorityPort::new();

            // Current holding assignment revalidates (module probes
            // admit off-production and are pilot-seeded on-production).
            pg.require_marked_authority(
                &mut transaction,
                &actor(),
                MarkedCountKind::Initial,
                now,
            )
            .await
            .unwrap();

            // Unknown assignment, wrong principal and department scope
            // all fail closed with the retained queued code.
            let mut stale = actor();
            stale.assignment_id = "a-missing".into();
            let error = pg
                .require_marked_authority(
                    &mut transaction,
                    &stale,
                    MarkedCountKind::Initial,
                    now,
                )
                .await
                .unwrap_err();
            assert_eq!(
                code(error),
                (FailureKind::Forbidden, "QUEUED_AUTHORITY_CHANGED".into())
            );
            let mut wrong_user = actor();
            wrong_user.user_id = "other-user".into();
            let error = pg
                .require_marked_authority(
                    &mut transaction,
                    &wrong_user,
                    MarkedCountKind::Initial,
                    now,
                )
                .await
                .unwrap_err();
            assert_eq!(
                code(error),
                (FailureKind::Forbidden, "QUEUED_AUTHORITY_CHANGED".into())
            );
            let mut department = actor();
            department.department_id = Some("dept-1".into());
            let error = pg
                .require_marked_authority(
                    &mut transaction,
                    &department,
                    MarkedCountKind::Initial,
                    now,
                )
                .await
                .unwrap_err();
            assert_eq!(
                code(error),
                (FailureKind::Forbidden, "QUEUED_AUTHORITY_CHANGED".into())
            );

            // Module probes: off-production admits with no rows;
            // production admits only the pilot-seeded Initial modules.
            require_production_modules(&mut transaction, "company", MarkedCountKind::Pos, false)
                .await
                .unwrap();
            require_production_modules(
                &mut transaction,
                "company",
                MarkedCountKind::Initial,
                true,
            )
            .await
            .unwrap();
            let error = require_production_modules(
                &mut transaction,
                "company",
                MarkedCountKind::Pos,
                true,
            )
            .await
            .unwrap_err();
            assert_eq!(
                code(error),
                (FailureKind::Forbidden, "FEATURE_COMING_SOON".into())
            );
            // An `available` (not yet acceptance-built) rollout is not
            // active under the unbuilt fragment, exactly as embedded
            // in the inventory proof plans.
            sqlx::query(
                "UPDATE company_feature_rollouts SET rollout_state='available' WHERE company_id='company' AND module_id='finance'",
            )
            .execute(&mut *transaction)
            .await
            .unwrap();
            let error = require_production_modules(
                &mut transaction,
                "company",
                MarkedCountKind::Initial,
                true,
            )
            .await
            .unwrap_err();
            assert_eq!(
                code(error),
                (FailureKind::Forbidden, "FEATURE_COMING_SOON".into())
            );
            sqlx::query(
                "UPDATE company_feature_rollouts SET rollout_state='pilot' WHERE company_id='company' AND module_id='finance'",
            )
            .execute(&mut *transaction)
            .await
            .unwrap();

            // End to end through the flow read the stock-counts
            // handler consumes: the PG authority proves the marked
            // Initial count, and the fail-closed default refuses it.
            let access = require_marked_count_flow_read(
                &mut transaction,
                &actor(),
                "count-cmd-init",
                now,
                &granted(),
                &pg,
            )
            .await
            .unwrap();
            assert_eq!(
                access,
                Some(InventoryPurchasedAccess {
                    new_work: true,
                    settle_existing: true,
                    history: true,
                })
            );
            let error = require_marked_count_flow_read(
                &mut transaction,
                &actor(),
                "count-cmd-init",
                now,
                &granted(),
                &UnavailableMarkedCountAuthorityPort::new(),
            )
            .await
            .unwrap_err();
            assert_eq!(
                code(error),
                (
                    FailureKind::Unavailable,
                    "INVENTORY_MARKED_COUNT_AUTHORITY_UNAVAILABLE".into()
                )
            );

            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
