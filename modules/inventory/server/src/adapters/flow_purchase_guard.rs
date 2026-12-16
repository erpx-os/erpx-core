//! Owner-local purchase-access port for Workflow flow reads.
//!
//! Exact Rust port of the read half of the retained TypeScript guards
//! `requireCountPurchasedRead` / `requireTransferPurchasedRead`
//! (`adapters/count-purchases.ts`, `adapters/transfer-purchases.ts`)
//! as the Workflow flow-routing adapter invokes them:
//!
//! 1. commerce package-enforcement mode (disabled admits with no
//!    access fact and no source check, exactly like the retained
//!    `undefined` return);
//! 2. current-assignment revalidation (`inventory.read`, non-department
//!    actor, scoped assignment still allowed) — `COUNT_ACCESS_CHANGED`
//!    / `TRANSFER_ACCESS_CHANGED`;
//! 3. purchased accesses for `supply.counts` / `supply.transfers` via
//!    the bound [`InventoryPurchaseAccessPort`] (composition binds the
//!    Commercial catalogue reader; shadow admits every purpose) — a
//!    missing `history` fact is `PACKAGE_REQUIRED`;
//! 4. the scoped source row read — `COUNT_NOT_FOUND` /
//!    `TRANSFER_NOT_FOUND`.
//!
//! The count quality-disposal branch is included (its combined
//! settle/history semantics over `sales.orders` +
//! `inventory.stock-core`). The four marked initial-physical-stock
//! branches (service/POS/manufacturing/initial) run through
//! `marked_count_authority::require_marked_count_flow_read` before the
//! enforcement-mode check, exactly like the retained TS guard: marker
//! detection, scope/permission, the composition-bound
//! `MarkedCountAuthorityPort` (queued authority + production modules),
//! the scoped native source proof, and enforced purchase history.
//! Command guards (`workContextGuards`/`iamMutationGuards` batches)
//! are write-path assertions and are not part of this read.
use crate::adapters::marked_count_authority::{
    MarkedCountAuthorityPort, require_marked_count_flow_read,
};
use crate::adapters::native_command_sql::{
    INVENTORY_RD_COUNT_SCOPE_ALLOWED, INVENTORY_RD_QUALITY_COUNT_SOURCE,
    INVENTORY_RD_TRANSFER_SCOPE_ALLOWED, RD_COUNT_SOURCE_ROW, RD_TRANSFER_PURCHASE_SOURCE,
    read_statement,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use sqlx::{AssertSqlSafe, PgConnection};
use std::collections::BTreeMap;

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// The actor facts the retained guards read. Composition projects its
/// authorized context onto these fields; `has_inventory_read` is the
/// retained `hasPermission(actor, "inventory.read")` result.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InventoryFlowActor {
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub has_inventory_read: bool,
}

/// The purchased-access subset the flow decoration consumes
/// (`undefined` in TS when enforcement is disabled).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InventoryPurchasedAccess {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
}

/// Retained commerce enforcement modes (`ERPX_COMMERCE_PACKAGE_ENFORCEMENT`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InventoryEnforcementMode {
    Disabled,
    Shadow,
    Enforced,
}

/// Commercial purchase facts bound by composition: per-capability
/// new-work/settle-existing/history decisions for one company at
/// `now`, exactly the retained `readPurchasedAccesses` result
/// (shadow admits every purpose without evaluating grants).
pub trait InventoryPurchaseAccessPort: Send + Sync {
    fn purchased_accesses<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company: &'a str,
        capabilities: &'a [&'a str],
        mode: InventoryEnforcementMode,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, BTreeMap<String, InventoryPurchasedAccess>, BusinessError>;
}

/// One purchase decision code, mirroring the Commercial
/// `PackageDecisionCode` wire values one-to-one. Unlike the boolean
/// axes above, codes stay **raw decisions** in every non-disabled
/// mode (shadow admits the booleans but still reports the raw code,
/// exactly like retained `readPurchasedAccesses`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InventoryPackageDecisionCode {
    Granted,
    PackageRequired,
    PackageDraining,
    PackageInactive,
    DependencyRequired,
}

impl InventoryPackageDecisionCode {
    /// Retained wire spelling (`decision.code`).
    pub fn wire(self) -> &'static str {
        match self {
            Self::Granted => "GRANTED",
            Self::PackageRequired => "PACKAGE_REQUIRED",
            Self::PackageDraining => "PACKAGE_DRAINING",
            Self::PackageInactive => "PACKAGE_INACTIVE",
            Self::DependencyRequired => "DEPENDENCY_REQUIRED",
        }
    }

    pub fn from_wire(value: &str) -> Option<Self> {
        match value {
            "GRANTED" => Some(Self::Granted),
            "PACKAGE_REQUIRED" => Some(Self::PackageRequired),
            "PACKAGE_DRAINING" => Some(Self::PackageDraining),
            "PACKAGE_INACTIVE" => Some(Self::PackageInactive),
            "DEPENDENCY_REQUIRED" => Some(Self::DependencyRequired),
            _ => None,
        }
    }

    pub fn is_granted(self) -> bool {
        matches!(self, Self::Granted)
    }
}

/// Per-purpose raw decision codes for one capability (retained
/// `PurchasedAccess.codes`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InventoryPurchasedAccessCodes {
    pub new_work: InventoryPackageDecisionCode,
    pub settle_existing: InventoryPackageDecisionCode,
    pub history: InventoryPackageDecisionCode,
}

/// Codes-aware Commercial purchase facts bound by composition,
/// alongside [`InventoryPurchaseAccessPort`]: per-capability raw
/// decision codes for one company at `now`. Composition maps the
/// Commercial reader's `PurchasedAccess.codes` one-to-one
/// (`GRANTED`/`PACKAGE_REQUIRED`/`PACKAGE_DRAINING`/`PACKAGE_INACTIVE`/
/// `DEPENDENCY_REQUIRED`); decisions that hinge on the code itself
/// (retained lot capability selection) consume this port instead
/// of the boolean axes.
pub trait InventoryPurchasedAccessCodesPort: Send + Sync {
    fn purchased_access_codes<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company: &'a str,
        capabilities: &'a [&'a str],
        mode: InventoryEnforcementMode,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, BTreeMap<String, InventoryPurchasedAccessCodes>, BusinessError>;
}

/// Fail-loud codes port used when composition has not bound the
/// Commercial catalogue reader.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailableInventoryPurchasedAccessCodesPort;

impl InventoryPurchasedAccessCodesPort for UnavailableInventoryPurchasedAccessCodesPort {
    fn purchased_access_codes<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _company: &'a str,
        _capabilities: &'a [&'a str],
        _mode: InventoryEnforcementMode,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, BTreeMap<String, InventoryPurchasedAccessCodes>, BusinessError> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "INVENTORY_PURCHASE_ACCESS_UNAVAILABLE",
                "Bind the inventory purchased-access codes port.",
            )
            .into())
        })
    }
}

pub(crate) fn numbered(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0_usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

pub(crate) fn statement_sql(kind: &str) -> String {
    let statement =
        read_statement(kind).expect("inventory flow guard statement must be registered");
    numbered(statement.sql)
}

/// Retained `commercePackageEnforcementMode` mirror (same shape as the
/// other owner resolvers: unknown values fail closed with the
/// configuration code, non-disabled modes require the local
/// environment).
fn commerce_enforcement_mode() -> Result<InventoryEnforcementMode, BusinessError> {
    let mode = match std::env::var("ERPX_COMMERCE_PACKAGE_ENFORCEMENT")
        .ok()
        .as_deref()
        .unwrap_or("disabled")
    {
        "disabled" => InventoryEnforcementMode::Disabled,
        "shadow" => InventoryEnforcementMode::Shadow,
        "enforced" => InventoryEnforcementMode::Enforced,
        _ => {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "PACKAGE_ENFORCEMENT_CONFIGURATION",
                "Package enforcement is unavailable.",
            ));
        }
    };
    if mode != InventoryEnforcementMode::Disabled
        && std::env::var("ERPX_ENVIRONMENT").ok().as_deref() != Some("local")
    {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "PACKAGE_ENFORCEMENT_ENVIRONMENT",
            "Package enforcement is unavailable in this environment.",
        ));
    }
    Ok(mode)
}

fn count_access_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COUNT_ACCESS_CHANGED",
        "Choose a current inventory assignment.",
    )
}

pub(crate) async fn require_count_current(
    connection: &mut PgConnection,
    actor: &InventoryFlowActor,
) -> TxResult<()> {
    if actor.department_id.is_some() || !actor.has_inventory_read {
        return Err(count_access_changed().into());
    }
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
        return Err(count_access_changed().into());
    }
    Ok(())
}

async fn require_transfer_current(
    connection: &mut PgConnection,
    actor: &InventoryFlowActor,
) -> TxResult<()> {
    if actor.department_id.is_some() || !actor.has_inventory_read {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "TRANSFER_ACCESS_CHANGED",
            "Choose a current authorized warehouse assignment.",
        )
        .into());
    }
    let allowed: bool = sqlx::query_scalar(AssertSqlSafe(
        statement_sql(INVENTORY_RD_TRANSFER_SCOPE_ALLOWED).as_str(),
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
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "TRANSFER_ACCESS_CHANGED",
            "The original warehouse assignment is no longer current.",
        )
        .into());
    }
    Ok(())
}

/// Retained `requireCountPurchasedRead(database, actor, id)` read half.
/// Marked initial-physical counts are proven through
/// `require_marked_count_flow_read` before the enforcement-mode check,
/// exactly like the retained TS guard; `authority` is composition-bound.
pub async fn require_count_flow_read(
    connection: &mut PgConnection,
    actor: &InventoryFlowActor,
    id: &str,
    now: TimestampMillis,
    facts: &dyn InventoryPurchaseAccessPort,
    authority: &dyn MarkedCountAuthorityPort,
) -> TxResult<Option<InventoryPurchasedAccess>> {
    count_flow_read(
        connection,
        actor,
        id,
        now,
        commerce_enforcement_mode()?,
        facts,
        authority,
    )
    .await
}

async fn count_flow_read(
    connection: &mut PgConnection,
    actor: &InventoryFlowActor,
    id: &str,
    now: TimestampMillis,
    mode: InventoryEnforcementMode,
    facts: &dyn InventoryPurchaseAccessPort,
    authority: &dyn MarkedCountAuthorityPort,
) -> TxResult<Option<InventoryPurchasedAccess>> {
    if let Some(access) =
        require_marked_count_flow_read(connection, actor, id, now, facts, authority).await?
    {
        return Ok(Some(access));
    }
    if mode == InventoryEnforcementMode::Disabled {
        return Ok(None);
    }
    require_count_current(connection, actor).await?;
    let quality: Option<String> = sqlx::query_scalar(AssertSqlSafe(
        statement_sql(INVENTORY_RD_QUALITY_COUNT_SOURCE).as_str(),
    ))
    .bind(id)
    .bind(&actor.company_id)
    .bind(actor.branch_id.as_deref())
    .bind(actor.branch_id.as_deref())
    .fetch_optional(&mut *connection)
    .await?;
    let mut capabilities = vec!["supply.counts"];
    if quality.is_some() {
        capabilities.extend(["sales.orders", "inventory.stock-core"]);
    }
    let accesses = facts
        .purchased_accesses(connection, &actor.company_id, &capabilities, mode, now)
        .await?;
    let supply = accesses["supply.counts"];
    let quality_all = |pick: fn(&InventoryPurchasedAccess) -> bool| {
        quality.is_some()
            && ["sales.orders", "inventory.stock-core"]
                .iter()
                .all(|capability| pick(&accesses[*capability]))
    };
    let access = InventoryPurchasedAccess {
        new_work: supply.new_work,
        settle_existing: supply.settle_existing || quality_all(|access| access.settle_existing),
        history: supply.history || quality_all(|access| access.history),
    };
    if !access.history {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "PACKAGE_REQUIRED",
            "Stock counts require the Supply purchase or retained history.",
        )
        .into());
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
    Ok(Some(access))
}

/// Retained `requireTransferPurchasedRead(database, actor, {kind:"transfer",id})` read half.
pub async fn require_transfer_flow_read(
    connection: &mut PgConnection,
    actor: &InventoryFlowActor,
    id: &str,
    now: TimestampMillis,
    facts: &dyn InventoryPurchaseAccessPort,
) -> TxResult<Option<InventoryPurchasedAccess>> {
    transfer_flow_read(
        connection,
        actor,
        id,
        now,
        commerce_enforcement_mode()?,
        facts,
    )
    .await
}

async fn transfer_flow_read(
    connection: &mut PgConnection,
    actor: &InventoryFlowActor,
    id: &str,
    now: TimestampMillis,
    mode: InventoryEnforcementMode,
    facts: &dyn InventoryPurchaseAccessPort,
) -> TxResult<Option<InventoryPurchasedAccess>> {
    if mode == InventoryEnforcementMode::Disabled {
        return Ok(None);
    }
    require_transfer_current(connection, actor).await?;
    let accesses = facts
        .purchased_accesses(
            connection,
            &actor.company_id,
            &["supply.transfers", "finance.inventory-valuation"],
            mode,
            now,
        )
        .await?;
    let access = accesses["supply.transfers"];
    if !access.history {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "PACKAGE_REQUIRED",
            "Warehouse transfers require the Supply purchase or retained history.",
        )
        .into());
    }
    let source: Option<String> = sqlx::query_scalar(AssertSqlSafe(
        statement_sql(RD_TRANSFER_PURCHASE_SOURCE).as_str(),
    ))
    .bind(id)
    .bind(&actor.company_id)
    .bind(actor.branch_id.as_deref())
    .bind(actor.branch_id.as_deref())
    .bind(actor.branch_id.as_deref())
    .fetch_optional(&mut *connection)
    .await?;
    if source.is_none() {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "TRANSFER_NOT_FOUND",
            "This warehouse movement is unavailable in the current workspace.",
        )
        .into());
    }
    Ok(Some(access))
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::fixture;
    use super::*;
    use sqlx::Connection;

    const NOW: i64 = 1_700_000_000_000;

    fn actor() -> InventoryFlowActor {
        InventoryFlowActor {
            user_id: "count-user".into(),
            assignment_id: "a-count".into(),
            role: "counter".into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            has_inventory_read: true,
        }
    }

    /// Scripted purchase facts: history denied unless `history` is set;
    /// shadow admits everything like the retained read.
    struct FakeFacts {
        history: bool,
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
            let history = self.history;
            Box::pin(async move {
                let granted = mode == InventoryEnforcementMode::Shadow || history;
                Ok(capabilities
                    .iter()
                    .map(|capability| {
                        (
                            (*capability).to_owned(),
                            InventoryPurchasedAccess {
                                new_work: granted,
                                settle_existing: granted,
                                history: granted,
                            },
                        )
                    })
                    .collect())
            })
        }
    }

    /// Scripted queued authority: the marked branch's composition-bound
    /// port, allowing here so the flow test exercises proof/purchase.
    struct FakeAuthority;

    impl MarkedCountAuthorityPort for FakeAuthority {
        fn require_marked_authority<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _actor: &'a InventoryFlowActor,
            _kind: crate::adapters::marked_count_authority::MarkedCountKind,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move { Ok(()) })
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
        sqlx::raw_sql(
            "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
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
             INSERT INTO inventory_counts(id,company_id,branch_id,warehouse_id,number,count_date,reason,status,created_by,prepared_by,created_at,updated_at) VALUES \
             ('count-1','company','branch-1','wh-1','C1','2026-01-01','Audit','draft','count-user','count-user',1,1);\
",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn count_and_transfer_flow_guards() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let now = TimestampMillis::new(NOW);
            // Deferred reciprocal-source triggers only fire at commit;
            // this transaction rolls back, so the marked receipt is
            // visible to detection without a full initial-count fixture.
            sqlx::query("INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at) VALUES ('cmd-marked','inventory.count.create','count-user','hash','count-marked','{\"_initialPhysicalStockCount\":{}}',1)")
                .execute(&mut *transaction)
                .await
                .unwrap();
            let denied = FakeFacts { history: false };
            let granted = FakeFacts { history: true };
            let authority = FakeAuthority;

            // Disabled admits without any source read.
            let access = count_flow_read(
                &mut transaction,
                &actor(),
                "count-missing",
                now,
                InventoryEnforcementMode::Disabled,
                &denied,
                &authority,
            )
            .await
            .unwrap();
            assert_eq!(access, None);
            let access = transfer_flow_read(
                &mut transaction,
                &actor(),
                "transfer-missing",
                now,
                InventoryEnforcementMode::Disabled,
                &denied,
            )
            .await
            .unwrap();
            assert_eq!(access, None);

            // Marked counts are detected before every other branch —
            // even in disabled mode — and then need their scoped source
            // proof, which this marker-only receipt does not carry.
            let error = count_flow_read(
                &mut transaction,
                &actor(),
                "count-marked",
                now,
                InventoryEnforcementMode::Disabled,
                &denied,
                &authority,
            )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::NotFound);
                    assert_eq!(error.code, "COUNT_NOT_FOUND");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }

            // Department-scoped and permissionless actors are refused
            // before purchase facts are read.
            let mut scoped = actor();
            scoped.department_id = Some("dept-1".into());
            let error = count_flow_read(
                &mut transaction,
                &scoped,
                "count-1",
                now,
                InventoryEnforcementMode::Enforced,
                &granted,
                &authority,
            )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "COUNT_ACCESS_CHANGED")
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }
            let mut unpermitted = actor();
            unpermitted.has_inventory_read = false;
            let error = transfer_flow_read(
                &mut transaction,
                &unpermitted,
                "transfer-1",
                now,
                InventoryEnforcementMode::Enforced,
                &granted,
            )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "TRANSFER_ACCESS_CHANGED")
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }

            // Enforced with no history right: PACKAGE_REQUIRED.
            for result in [
                count_flow_read(
                    &mut transaction,
                    &actor(),
                    "count-1",
                    now,
                    InventoryEnforcementMode::Enforced,
                    &denied,
                    &authority,
                )
                .await,
                transfer_flow_read(
                    &mut transaction,
                    &actor(),
                    "transfer-1",
                    now,
                    InventoryEnforcementMode::Enforced,
                    &denied,
                )
                .await,
            ] {
                match result.unwrap_err() {
                    PgTransactionError::Business(error) => {
                        assert_eq!(error.kind, FailureKind::Forbidden);
                        assert_eq!(error.code, "PACKAGE_REQUIRED");
                    }
                    PgTransactionError::Persistence(_) => {
                        panic!("business error must stay business")
                    }
                }
            }

            // Granted facts admit; the scoped source read then decides
            // existence per kind.
            let access = count_flow_read(
                &mut transaction,
                &actor(),
                "count-1",
                now,
                InventoryEnforcementMode::Enforced,
                &granted,
                &authority,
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
            for (kind_is_count, id) in [(true, "count-missing"), (false, "transfer-missing")] {
                let result = if kind_is_count {
                    count_flow_read(
                        &mut transaction,
                        &actor(),
                        id,
                        now,
                        InventoryEnforcementMode::Enforced,
                        &granted,
                        &authority,
                    )
                    .await
                } else {
                    transfer_flow_read(
                        &mut transaction,
                        &actor(),
                        id,
                        now,
                        InventoryEnforcementMode::Enforced,
                        &granted,
                    )
                    .await
                };
                match result.unwrap_err() {
                    PgTransactionError::Business(error) => {
                        assert_eq!(error.kind, FailureKind::NotFound);
                        assert_eq!(
                            error.code,
                            if kind_is_count {
                                "COUNT_NOT_FOUND"
                            } else {
                                "TRANSFER_NOT_FOUND"
                            }
                        );
                    }
                    PgTransactionError::Persistence(_) => {
                        panic!("business error must stay business")
                    }
                }
            }
            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
