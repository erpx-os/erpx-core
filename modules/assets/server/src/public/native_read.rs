//! Owner-local native read plans for the Assets SELECT tail
//! (`G4 / migrate.assets.read-ports`).
//!
//! A plan carries the byte-exact SQL of a retained TypeScript read, its ordered
//! binds and the cross-owner fragments inlined by that read. This is a registry,
//! not a consumer cutover. The caller runs a bound plan or the typed attachment
//! witness on its own transaction. Field-service reference guards and package
//! obligation locks remain separate from the attachment witness.
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, RecordId};
use sqlx::{Connection, PgConnection};

/// Operation id a future native owner-read transport will advertise.
pub const OWNER_READ_OPERATION: &str = "assets.owner-read.v1";

pub const RD_FS_ASSET_SOURCE_ROWS: &str = "field-service-asset-source-rows";
pub const RD_FS_ASSET_ATTACHMENT_IMAGE: &str = "field-service-asset-attachment-image";
pub const RD_PKG_ASSET_SOURCES: &str = "package-asset-sources";
pub const RD_PKG_LINKS: &str = "package-finance-links";
pub const RD_OBLIGATIONS_BASE: &str = "package-obligations-base";
pub const RD_OBLIGATIONS_PREVENTIVE: &str = "package-obligations-preventive";
pub const RD_OBLIGATIONS_PARTS: &str = "package-obligations-parts";
/// Cross-owner package clock scalar, inlined by the retired Assets clock CTE.
pub const RD_PACKAGE_CLOCK: &str = "package-clock-now-ms";

/// Fixed owner reads retired from the attachment, Finance and source probes.
pub const RD_ATTACHMENT_DESCRIPTOR: &str = "asset-attachment-descriptor";
pub const RD_FINANCIAL_PHYSICAL_SOURCE: &str = "asset-financial-physical-source";
pub const RD_FINANCIAL_PHYSICAL_LINKS: &str = "asset-financial-physical-links";
pub const RD_METRIC_PERMISSION: &str = "asset-metric-permission";
/// Metric source rows retired from the TypeScript `assetMetricSource`
/// composition (lane 915). Open mode is the fixed all-rows projection;
/// enforced mode is the metric-clock CTE over current assignment authority
/// and the history purchase predicate, per source table.
pub const RD_METRIC_SOURCE_OPEN_ASSETS: &str = "asset-metric-source-open-operational-assets";
pub const RD_METRIC_SOURCE_OPEN_WORK: &str = "asset-metric-source-open-maintenance-work";
pub const RD_METRIC_SOURCE_ENFORCED_ASSETS: &str = "asset-metric-source-enforced-operational-assets";
pub const RD_METRIC_SOURCE_ENFORCED_WORK: &str = "asset-metric-source-enforced-maintenance-work";
pub const RD_PURCHASE_PERMISSION_READ: &str = "asset-purchase-permission-read";
pub const RD_PURCHASE_PERMISSION_WRITE: &str = "asset-purchase-permission-write";
pub const RD_ASSET_EXISTS: &str = "asset-source-exists";
pub const RD_WORK_EXISTS: &str = "maintenance-work-source-exists";
pub const RD_PLAN_EXISTS: &str = "maintenance-plan-source-exists";
/// Closed per-source record reads retired from the workspace source predicate.
pub const RD_RECORD_ASSET_SOURCE: &str = "asset-record-source-read";
pub const RD_RECORD_WORK_SOURCE: &str = "maintenance-work-record-source-read";
pub const RD_RECORD_PLAN_SOURCE: &str = "maintenance-plan-record-source-read";
pub const RD_OWNER_SOURCE: &str = "asset-owner-source";
pub const RD_OWNER_FILE_SOURCE: &str = "asset-owner-file-source";
/// Maintenance Work/Plan purchase-source owner images retired from the
/// `maintenancePurchaseSourceQuery` TypeScript composition (r18).
pub const RD_WORK_OWNER_SOURCE: &str = "maintenance-work-owner-source";
pub const RD_WORK_OWNER_FILE_SOURCE: &str = "maintenance-work-owner-file-source";
pub const RD_PLAN_OWNER_SOURCE: &str = "maintenance-plan-owner-source";
pub const RD_PLAN_OWNER_FILE_SOURCE: &str = "maintenance-plan-owner-file-source";

// Executive metric breakdown reads (misc12 census: mode x collapsed label;
// active-assets and asset-condition-location share the in-service branch).
pub const RD_EXEC_METRIC_IN_SERVICE_OPEN_DEFAULT: &str = "asset-exec-metric-in-service-open-default";
pub const RD_EXEC_METRIC_IN_SERVICE_OPEN_BRANCH: &str = "asset-exec-metric-in-service-open-branch";
pub const RD_EXEC_METRIC_IN_SERVICE_OPEN_DEPARTMENT: &str = "asset-exec-metric-in-service-open-department";
pub const RD_EXEC_METRIC_IN_SERVICE_ENFORCED_DEFAULT: &str = "asset-exec-metric-in-service-enforced-default";
pub const RD_EXEC_METRIC_IN_SERVICE_ENFORCED_BRANCH: &str = "asset-exec-metric-in-service-enforced-branch";
pub const RD_EXEC_METRIC_IN_SERVICE_ENFORCED_DEPARTMENT: &str = "asset-exec-metric-in-service-enforced-department";

// Executive retirements breakdown reads. The RETIRED label kind serves the
// department breakdown and every other unhandled breakdown; epoch range
// bounds ride the honest FromMs/ToMs channels after the scope binds.
pub const RD_EXEC_METRIC_RETIREMENTS_OPEN_DEFAULT: &str = "asset-exec-metric-retirements-open-default";
pub const RD_EXEC_METRIC_RETIREMENTS_OPEN_BRANCH: &str = "asset-exec-metric-retirements-open-branch";
pub const RD_EXEC_METRIC_RETIREMENTS_OPEN_RETIRED: &str = "asset-exec-metric-retirements-open-retired";
pub const RD_EXEC_METRIC_RETIREMENTS_ENFORCED_DEFAULT: &str = "asset-exec-metric-retirements-enforced-default";
pub const RD_EXEC_METRIC_RETIREMENTS_ENFORCED_BRANCH: &str = "asset-exec-metric-retirements-enforced-branch";
pub const RD_EXEC_METRIC_RETIREMENTS_ENFORCED_RETIRED: &str = "asset-exec-metric-retirements-enforced-retired";

// Private attachment actor-current probe (authority x HR appointment),
// mirroring the Manufacturing nullable-channel slice: SessionId and the
// version/revision/epoch channels bind SQL NULL when absent; Revision is
// required on the authority variants.
pub const RD_ATTACHMENT_ACTOR_CURRENT_BASE: &str = "asset-attachment-actor-current-base";
pub const RD_ATTACHMENT_ACTOR_CURRENT_AUTHORITY: &str = "asset-attachment-actor-current-authority";
pub const RD_ATTACHMENT_ACTOR_CURRENT_HR: &str = "asset-attachment-actor-current-hr";
pub const RD_ATTACHMENT_ACTOR_CURRENT_AUTHORITY_HR: &str = "asset-attachment-actor-current-authority-hr";

/// Fixed owner guards retired from TypeScript assertions.
pub const GD_FILE_AUTHORITY: &str = "asset-file-authority-guard";
pub const GD_OWNER_SOURCE: &str = "asset-owner-source-guard";
pub const GD_OWNER_FILE_SOURCE: &str = "asset-owner-file-source-guard";
pub const GD_WORK_OWNER_SOURCE: &str = "maintenance-work-owner-source-guard";
pub const GD_WORK_OWNER_FILE_SOURCE: &str = "maintenance-work-owner-file-source-guard";
pub const GD_PLAN_OWNER_SOURCE: &str = "maintenance-plan-owner-source-guard";
pub const GD_PLAN_OWNER_FILE_SOURCE: &str = "maintenance-plan-owner-file-source-guard";

/// Fixed caller-unit locks retired from TypeScript `LOCK TABLE`/`FOR SHARE`.
pub const LK_ASSIGNMENT: &str = "asset-lock-assignment";
pub const LK_ATTACHMENT_READ: &str = "asset-lock-attachment-read";
pub const LK_PACKAGE_OBLIGATION: &str = "asset-lock-package-obligation";
pub const LK_PURCHASE: &str = "asset-lock-purchase";
pub const LK_FINANCE_ASSET: &str = "asset-lock-finance-asset";

/// Embedded predicate fragments retired from the TypeScript
/// `assetSourcePredicate`/`assetSourceReadScope` composition (r36). The caller
/// embeds the exact fragment in its own query; the closed alias set is the
/// calendar `s`, the native-scope aliases and the record-source alias.
pub const PD_S_MAINTENANCE_WORK: &str = "asset-source-predicate-s-maintenance-work";
pub const PD_S_MAINTENANCE_PLAN: &str = "asset-source-predicate-s-maintenance-plan";
pub const PD_NATIVE_ASSET: &str = "asset-source-predicate-native-asset";
pub const PD_NATIVE_MAINTENANCE_WORK: &str = "asset-source-predicate-native-maintenance-work";
pub const PD_NATIVE_MAINTENANCE_PLAN: &str = "asset-source-predicate-native-maintenance-plan";
pub const PD_RECORD_OPEN: &str = "asset-source-predicate-record-open";
pub const PD_S_OPEN: &str = "asset-source-predicate-s-open";
pub const PD_NATIVE_ASSET_OPEN: &str = "asset-source-predicate-native-asset-open";
pub const PD_NATIVE_MAINTENANCE_WORK_OPEN: &str =
    "asset-source-predicate-native-maintenance-work-open";
pub const PD_NATIVE_MAINTENANCE_PLAN_OPEN: &str =
    "asset-source-predicate-native-maintenance-plan-open";
pub const PD_VISIBLE_RECORDS_ASSET: &str = "asset-source-visible-records-asset";
pub const PD_VISIBLE_RECORDS_MAINTENANCE_WORK: &str = "asset-source-visible-records-maintenance-work";
pub const PD_VISIBLE_RECORDS_MAINTENANCE_PLAN: &str = "asset-source-visible-records-maintenance-plan";
pub const PD_VISIBLE_STAFF_ASSET: &str = "asset-source-visible-staff-asset";
pub const PD_VISIBLE_STAFF_MAINTENANCE_WORK: &str = "asset-source-visible-staff-maintenance-work";
pub const PD_VISIBLE_STAFF_MAINTENANCE_PLAN: &str = "asset-source-visible-staff-maintenance-plan";
pub const PD_VISIBLE_INBOX_ASSET: &str = "asset-source-visible-inbox-asset";
pub const PD_VISIBLE_INBOX_MAINTENANCE_WORK: &str = "asset-source-visible-inbox-maintenance-work";
pub const PD_VISIBLE_INBOX_MAINTENANCE_PLAN: &str = "asset-source-visible-inbox-maintenance-plan";
pub const PD_DENIED_RECORDS_ASSET: &str = "asset-source-denied-records-asset";
pub const PD_DENIED_RECORDS_MAINTENANCE_WORK: &str = "asset-source-denied-records-maintenance-work";
pub const PD_DENIED_RECORDS_MAINTENANCE_PLAN: &str = "asset-source-denied-records-maintenance-plan";
pub const PD_DENIED_STAFF_ASSET: &str = "asset-source-denied-staff-asset";
pub const PD_DENIED_STAFF_MAINTENANCE_WORK: &str = "asset-source-denied-staff-maintenance-work";
pub const PD_DENIED_STAFF_MAINTENANCE_PLAN: &str = "asset-source-denied-staff-maintenance-plan";
pub const PD_DENIED_INBOX_ASSET: &str = "asset-source-denied-inbox-asset";
pub const PD_DENIED_INBOX_MAINTENANCE_WORK: &str = "asset-source-denied-inbox-maintenance-work";
pub const PD_DENIED_INBOX_MAINTENANCE_PLAN: &str = "asset-source-denied-inbox-maintenance-plan";
pub const PD_ACTUAL_ASSET: &str = "asset-source-actual-asset";
pub const PD_ACTUAL_MAINTENANCE_WORK: &str = "asset-source-actual-maintenance-work";
pub const PD_ACTUAL_MAINTENANCE_PLAN: &str = "asset-source-actual-maintenance-plan";

/// A bind position in a planned statement, in wire order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BindField {
    AssetId,
    CompanyId,
    /// `packageId === 'assets'`; bound as a PG boolean literal.
    IsBase,
    TargetId,
    AssignmentId,
    UserId,
    Role,
    /// Nullable scope node; absent binds SQL `NULL`.
    BranchId,
    /// Nullable scope node; absent binds SQL `NULL`.
    DepartmentId,
    FinanceAssetId,
    Witness,
    /// Executive retirements range lower bound, epoch milliseconds; bound as a PG integer.
    FromMs,
    /// Executive retirements range upper bound (exclusive), epoch milliseconds; bound as a PG integer.
    ToMs,
    /// Optional: a `None` scope binds SQL NULL behind the assignment-version guard.
    AssignmentVersion,
    /// Optional: a `None` scope binds SQL NULL behind the role-revision guard.
    RoleRevision,
    /// Optional: a `None` scope binds SQL NULL in the revoked-session probe.
    SessionId,
    /// Optional: a `None` scope binds SQL NULL behind the identity-version guard.
    IdentityVersion,
    /// Optional: a `None` scope binds SQL NULL behind the emergency-expiry guard.
    EmergencyUntil,
    /// Current work-context revision (required when bound).
    Revision,
    /// Optional: a `None` scope binds SQL NULL in the HR-seat probe.
    HrAppointmentVersion,
}

/// Scope facts a kind needs from its caller before its plan can be bound.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScopeRequirement {
    pub asset: bool,
    pub company: bool,
    pub is_base: bool,
}

/// One caller-unit read plan: exact SQL, ordered binds and the retained
/// authority facts that must survive a later cutover.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReadPlan {
    pub kind: &'static str,
    pub caller: &'static str,
    pub sql: &'static str,
    pub binds: &'static [BindField],
    pub scope: ScopeRequirement,
    /// Cross-owner fragments inlined verbatim by the TypeScript authority.
    pub cross_owner: &'static [&'static str],
    /// Source locks the retained TypeScript caller still acquires.
    pub authority: &'static str,
}

// Verbatim source fragments from the cross-owner TypeScript adapters that the
// Assets obligation source inlines. Macros (rather than named consts) let
// `concat!` build byte-exact statements without a Rust dependency on another
// owner's crate.
macro_rules! placements {
    () => {
        "SELECT id,company_id,branch_id,kind,status FROM organization_nodes"
    };
}
macro_rules! financial {
    () => {
        "SELECT id,company_id,status,currency,cost_minor,residual_minor,accumulated_depreciation_minor,activation_journal_id,version FROM finance_assets"
    };
}
macro_rules! links {
    () => {
        "SELECT * FROM operational_asset_finance_links"
    };
}
macro_rules! consumptions {
    () => {
        "SELECT * FROM operational_inventory_consumptions WHERE source_kind='maintenance'"
    };
}
macro_rules! preventive_refs {
    () => {
        "SELECT company_id,asset_id FROM maintenance_preventive_plans"
    };
}
macro_rules! parts_refs {
    () => {
        concat!(
            "SELECT consumption.company_id,work.asset_id FROM (",
            consumptions!(),
            ") consumption LEFT JOIN maintenance_work_orders work ON work.id=consumption.source_id AND work.company_id=consumption.company_id"
        )
    };
}

/// Verbatim cross-owner clock expression from the Commercial read authority.
macro_rules! package_clock {
    () => {
        "floor(extract(epoch FROM clock_timestamp())*1000)::bigint"
    };
}
const PLAN_PACKAGE_CLOCK: &str =
    "SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms";
const PLAN_FS_SOURCE_ROWS: &str =
    "SELECT id,company_id,branch_id,department_id,lifecycle_status,warranty_end,version FROM operational_assets WHERE company_id=?";
const PLAN_PKG_LINKS: &str = "SELECT link.* FROM operational_asset_finance_links link JOIN operational_assets asset ON asset.id=link.asset_id WHERE asset.company_id=?";
macro_rules! field_service_asset_attachment_source_sql {
    ($asset:literal, $company:literal) => {
        concat!(
            "SELECT to_jsonb(source)::text image FROM operational_assets source WHERE source.id=",
            $asset,
            " AND source.company_id=",
            $company
        )
    };
}
const PLAN_FS_IMAGE: &str = field_service_asset_attachment_source_sql!("?", "?");

/// Exact Asset row image for comparison on the enclosing Files read unit.
#[derive(Eq, PartialEq)]
pub struct FieldServiceAssetAttachmentSource(String);

/// Fence the Assets relation before the caller's first data snapshot.
pub async fn lock_field_service_asset_attachment_source(
    connection: &mut PgConnection,
) -> Result<(), PgTransactionError<BusinessError>> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("ASSET_ATTACHMENT_TRANSACTION_REQUIRED").into());
    }
    sqlx::query("LOCK TABLE operational_assets IN SHARE ROW EXCLUSIVE MODE NOWAIT")
        .execute(connection)
        .await
        .map_err(PersistenceError::pre_snapshot_lock_conflict)?;
    Ok(())
}

/// Observe the full Company-scoped Asset referenced by the original ticket.
/// The enclosing unit separately fences Support, identity, and Files sources.
pub async fn read_field_service_asset_attachment_source(
    connection: &mut PgConnection,
    company: &CompanyId,
    asset: &RecordId,
) -> Result<Option<FieldServiceAssetAttachmentSource>, sqlx::Error> {
    let image = sqlx::query_scalar(field_service_asset_attachment_source_sql!("$1", "$2"))
        .bind(asset.as_str())
        .bind(company.as_str())
        .fetch_optional(connection)
        .await?;
    Ok(image.map(FieldServiceAssetAttachmentSource))
}
macro_rules! asset_sources {
    () => {
        concat!(
            "SELECT asset.*,COALESCE(EXISTS(SELECT 1 FROM (",
            placements!(),
            ") branch WHERE branch.id=asset.branch_id AND branch.company_id=asset.company_id AND branch.kind IN ('branch','headquarters')) AND (asset.department_id IS NULL OR EXISTS(SELECT 1 FROM (",
            placements!(),
            ") department WHERE department.id=asset.department_id AND department.company_id=asset.company_id AND department.branch_id=asset.branch_id AND department.kind='department')),false) source_valid FROM operational_assets asset"
        )
    };
}
const PLAN_ASSET_SOURCES: &str = asset_sources!();
const PLAN_ASSET_SOURCES_SCOPED: &str = concat!(asset_sources!(), " WHERE asset.company_id=?");

macro_rules! obligations {
    ($refs:expr) => {
        concat!(
            "WITH scope AS(SELECT ?::text company_id,?::boolean is_base),assets AS MATERIALIZED(SELECT asset.* FROM (",
            asset_sources!(),
            ") asset,scope WHERE asset.company_id=scope.company_id AND (scope.is_base OR EXISTS(SELECT 1 FROM (",
            $refs,
            ") source WHERE source.asset_id=asset.id AND source.company_id=asset.company_id)))\n SELECT 'asset' kind,asset.id,asset.version,asset.lifecycle_status state,NOT asset.source_valid OR (SELECT is_base FROM scope) AND (asset.lifecycle_status IN ('maintenance','retirement_pending') OR asset.cost_minor>0 AND NOT EXISTS(SELECT 1 FROM (",
            financial!(),
            ") financial JOIN (",
            links!(),
            ") link ON link.asset_id=asset.id AND link.finance_asset_id=financial.id WHERE financial.id=asset.finance_asset_id AND financial.company_id=asset.company_id AND financial.currency=asset.currency AND financial.cost_minor=asset.cost_minor AND link.cost_minor=asset.cost_minor AND link.currency=asset.currency AND link.asset_version<=asset.version AND link.finance_asset_version<=financial.version AND financial.activation_journal_id IS NOT NULL AND (asset.lifecycle_status='retired' AND financial.status='retired' OR asset.lifecycle_status<>'retired' AND financial.status='in_service'))) FROM assets asset\n UNION ALL SELECT 'asset-link',link.id,link.asset_version,'ambiguous-source',true FROM (",
            links!(),
            ") link JOIN assets asset ON asset.id=link.asset_id LEFT JOIN (",
            financial!(),
            ") financial ON financial.id=link.finance_asset_id AND financial.company_id=asset.company_id WHERE financial.id IS NULL OR link.currency<>asset.currency OR link.cost_minor<>asset.cost_minor OR financial.cost_minor<>link.cost_minor OR financial.currency<>link.currency OR link.asset_version>asset.version OR link.finance_asset_version>financial.version\n ORDER BY kind,id"
        )
    };
}

const PLAN_OBLIGATIONS_BASE: &str = obligations!(parts_refs!());
const PLAN_OBLIGATIONS_PREVENTIVE: &str = obligations!(preventive_refs!());
const PLAN_OBLIGATIONS_PARTS: &str = obligations!(parts_refs!());

const NO_SCOPE: ScopeRequirement = ScopeRequirement {
    asset: false,
    company: false,
    is_base: false,
};
const IMAGE_SCOPE: ScopeRequirement = ScopeRequirement {
    asset: true,
    company: true,
    is_base: false,
};
const OBLIGATION_SCOPE: ScopeRequirement = ScopeRequirement {
    asset: false,
    company: true,
    is_base: true,
};
const COMPANY_SCOPE: ScopeRequirement = ScopeRequirement {
    asset: false,
    company: true,
    is_base: false,
};
const FS_CROSS: &[&str] = &[];
const PKG_CROSS_PREVENTIVE: &[&str] = &[
    placements!(),
    financial!(),
    links!(),
    preventive_refs!(),
];
const PKG_CROSS_PARTS: &[&str] = &[
    placements!(),
    financial!(),
    links!(),
    consumptions!(),
];
// Fixed reads, guards and locks retired from the Assets TypeScript tail. Each
// literal is byte-identical to the pre-retirement call site; only the owner
// selects it from the kind.
macro_rules! physical_agg {
    ($alias:literal, $from:literal) => {
        concat!(
            "(SELECT jsonb_agg(to_jsonb(",
            $alias,
            ") ORDER BY ",
            $alias,
            ".id) FROM ",
            $from,
            ")"
        )
    };
}
const PLAN_FINANCIAL_PHYSICAL_SOURCE: &str = concat!(
    "WITH physical AS MATERIALIZED(SELECT a.* FROM operational_assets a WHERE a.company_id=? AND a.finance_asset_id=?)\n SELECT jsonb_build_object('assets',",
    physical_agg!("a", "physical a"),
    ",'events',",
    physical_agg!("e", "operational_asset_events e JOIN physical a ON a.id=e.asset_id"),
    ",'links',",
    physical_agg!("l", "operational_asset_finance_links l WHERE l.finance_asset_id=?"),
    ",'work',",
    physical_agg!("w", "maintenance_work_orders w JOIN physical a ON a.id=w.asset_id"),
    ")::text image,\n  EXISTS(SELECT 1 FROM operational_asset_finance_links l LEFT JOIN physical a ON a.id=l.asset_id WHERE l.finance_asset_id=? AND a.id IS NULL)\n  OR EXISTS(SELECT 1 FROM maintenance_work_orders w JOIN physical a ON a.id=w.asset_id WHERE w.company_id<>a.company_id) invalid"
);
const PLAN_FINANCIAL_PHYSICAL_LINKS: &str = "SELECT id,code,name,lifecycle_status status,version FROM operational_assets WHERE company_id=? AND finance_asset_id=? AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?) ORDER BY id";
const PLAN_ATTACHMENT_DESCRIPTOR: &str = "SELECT company_id,branch_id AS branch_id,department_id AS department_id,version AS version FROM operational_assets WHERE id=? AND company_id=?";
macro_rules! assignment_read {
    ($alias:literal, $permission:literal) => {
        concat!(
            "EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=",
            $alias,
            ".company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'",
            $permission,
            "')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=",
            $alias,
            ".branch_id OR g.scope_kind='department' AND g.scope_node_id=",
            $alias,
            ".department_id))"
        )
    };
}
/// Exact workspace record-source probe retired from `assetSourceReadSql` with
/// the purchase predicate disabled by the retained caller. The assignment
/// fragment is the cross-owner read authority inlined byte-identically.
macro_rules! record_source_read {
    ($table:literal) => {
        concat!(
            "SELECT 1 FROM ",
            $table,
            " asset_record_source WHERE id=? AND asset_record_source.company_id=? AND (?::text IS NULL OR asset_record_source.branch_id=?) AND (?::text IS NULL OR asset_record_source.department_id=?) AND ",
            assignment_read!("asset_record_source", "records.read"),
            " AND TRUE"
        )
    };
}
const PLAN_RECORD_ASSET_SOURCE: &str = record_source_read!("operational_assets");
const PLAN_RECORD_WORK_SOURCE: &str = record_source_read!("maintenance_work_orders");
const PLAN_RECORD_PLAN_SOURCE: &str = record_source_read!("maintenance_preventive_plans");
const RECORD_SOURCE_BINDS: &[BindField] = &[
    BindField::TargetId,
    BindField::CompanyId,
    BindField::BranchId,
    BindField::BranchId,
    BindField::DepartmentId,
    BindField::DepartmentId,
    BindField::AssignmentId,
    BindField::UserId,
    BindField::Role,
];
const PLAN_METRIC_PERMISSION: &str = concat!(
    "SELECT ",
    assignment_read!("asset_metric_scope", "records.read"),
    " allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) asset_metric_scope"
);
const PLAN_METRIC_SOURCE_OPEN_ASSETS: &str = "SELECT * FROM operational_assets WHERE company_id=?";
const PLAN_METRIC_SOURCE_OPEN_WORK: &str = "SELECT * FROM maintenance_work_orders WHERE company_id=?";
/// Byte-exact enforced metric source retired from TypeScript: metric clock
/// CTE, assignment-read authority and the history purchase predicate (the
/// `assets` base package v1 for register, maintenance and downtime alike).
macro_rules! metric_source_enforced {
    ($table:literal) => {
        concat!(
            "WITH asset_metric_clock AS MATERIALIZED (SELECT ",
            package_clock!(),
            " now_ms) SELECT asset_metric_owned.* FROM ",
            $table,
            " asset_metric_owned CROSS JOIN asset_metric_clock WHERE ",
            assignment_read!("asset_metric_owned", "records.read"),
            " AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_metric_owned.company_id AND starts_at<=asset_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_metric_owned.company_id AND retained_at<=asset_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets' AND purchase.package_version=1)))"
        )
    };
}
const PLAN_METRIC_SOURCE_ENFORCED_ASSETS: &str = metric_source_enforced!("operational_assets");
const PLAN_METRIC_SOURCE_ENFORCED_WORK: &str = metric_source_enforced!("maintenance_work_orders");
const PLAN_PURCHASE_PERMISSION_READ: &str = concat!(
    "SELECT ",
    assignment_read!("assets_scope", "records.read"),
    " allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) assets_scope"
);
const PLAN_PURCHASE_PERMISSION_WRITE: &str = concat!(
    "SELECT ",
    assignment_read!("assets_scope", "records.write"),
    " allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) assets_scope"
);
macro_rules! owner_links_aggregate {
    () => {
        "(SELECT jsonb_agg(to_jsonb(link) ORDER BY link.id) FROM operational_asset_finance_links link WHERE link.asset_id=r.id)"
    };
}
macro_rules! owner_source {
    ($asset:literal) => {
        concat!(
            "SELECT jsonb_build_object('asset',",
            $asset,
            ",'finance',to_jsonb(f),'links',",
            owner_links_aggregate!(),
            ")::text image FROM operational_assets r LEFT JOIN finance_assets f ON f.id=r.finance_asset_id AND f.company_id=r.company_id WHERE r.id=? AND r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?)"
        )
    };
}
const PLAN_OWNER_SOURCE: &str = owner_source!("to_jsonb(r)");
const PLAN_OWNER_FILE_SOURCE: &str = owner_source!("to_jsonb(r)-'version'-'updated_at'");
const PLAN_OWNER_SOURCE_GUARD: &str = concat!("(", owner_source!("to_jsonb(r)"), ")=?");
const PLAN_OWNER_FILE_SOURCE_GUARD: &str = concat!("(", owner_source!("to_jsonb(r)-'version'-'updated_at'"), ")=?");
/// Byte-exact `ownerEligible` EXISTS witness composed by the retired
/// Maintenance `iamScopeGuardSql` for the Work/Plan purchase source.
macro_rules! maintenance_owner_eligible {
    () => {
        "EXISTS(SELECT 1 FROM assignments assignment JOIN hr_people person ON person.user_id=assignment.user_id AND person.company_id=assignment.company_id JOIN hr_engagements engagement ON engagement.person_id=person.id AND engagement.company_id=person.company_id WHERE assignment.company_id=r.company_id AND assignment.user_id=r.owner_id AND iam_assignment_active(assignment.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(assignment.user_id,assignment.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(assignment.role,assignment.company_id,'records.write') AND (assignment.scope_kind='holding' OR assignment.scope_kind='branch' AND assignment.scope_node_id=r.branch_id OR assignment.scope_kind='department' AND assignment.scope_node_id=r.department_id) AND person.status='active' AND person.merged_into_id IS NULL AND engagement.status='active' AND engagement.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (engagement.end_date IS NULL OR engagement.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))"
    };
}
macro_rules! maintenance_owner_source {
    ($table:literal, $record:literal) => {
        concat!(
            "SELECT jsonb_build_object('record',",
            $record,
            ",'asset',to_jsonb(a),'ownerEligible',",
            maintenance_owner_eligible!(),
            ")::text image FROM ",
            $table,
            " r JOIN operational_assets a ON a.id=r.asset_id AND a.company_id=r.company_id AND a.branch_id=r.branch_id AND a.department_id IS NOT DISTINCT FROM r.department_id WHERE r.id=? AND r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?)"
        )
    };
}
const PLAN_WORK_OWNER_SOURCE: &str = maintenance_owner_source!("maintenance_work_orders", "to_jsonb(r)");
const PLAN_WORK_OWNER_FILE_SOURCE: &str =
    maintenance_owner_source!("maintenance_work_orders", "to_jsonb(r)-'version'-'updated_at'");
const PLAN_PLAN_OWNER_SOURCE: &str = maintenance_owner_source!("maintenance_preventive_plans", "to_jsonb(r)");
const PLAN_PLAN_OWNER_FILE_SOURCE: &str =
    maintenance_owner_source!("maintenance_preventive_plans", "to_jsonb(r)-'version'-'updated_at'");
const PLAN_WORK_OWNER_SOURCE_GUARD: &str =
    concat!("(", maintenance_owner_source!("maintenance_work_orders", "to_jsonb(r)"), ")=?");
const PLAN_WORK_OWNER_FILE_SOURCE_GUARD: &str = concat!(
    "(",
    maintenance_owner_source!("maintenance_work_orders", "to_jsonb(r)-'version'-'updated_at'"),
    ")=?"
);
const PLAN_PLAN_OWNER_SOURCE_GUARD: &str =
    concat!("(", maintenance_owner_source!("maintenance_preventive_plans", "to_jsonb(r)"), ")=?");
const PLAN_PLAN_OWNER_FILE_SOURCE_GUARD: &str = concat!(
    "(",
    maintenance_owner_source!("maintenance_preventive_plans", "to_jsonb(r)-'version'-'updated_at'"),
    ")=?"
);
const MAINTENANCE_OWNER_BINDS: &[BindField] = &[
    BindField::TargetId,
    BindField::CompanyId,
    BindField::BranchId,
    BindField::BranchId,
    BindField::DepartmentId,
    BindField::DepartmentId,
];
const MAINTENANCE_OWNER_GUARD_BINDS: &[BindField] = &[
    BindField::TargetId,
    BindField::CompanyId,
    BindField::BranchId,
    BindField::BranchId,
    BindField::DepartmentId,
    BindField::DepartmentId,
    BindField::Witness,
];
const PLAN_FILE_AUTHORITY_GUARD: &str = concat!(
    "(SELECT ",
    assignment_read!("asset_file_scope", "records.write"),
    " FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) asset_file_scope)"
);

const ORG_NODES_LABEL: &str = "SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes";
const PLAN_RD_EXEC_METRIC_IN_SERVICE_OPEN_DEFAULT: &str = r#"SELECT a.condition label,count(*)::text value FROM (SELECT * FROM operational_assets) a WHERE a.company_id=? AND (?::text IS NULL OR a.branch_id=?) AND (?::text IS NULL OR a.department_id=?) AND a.lifecycle_status='in_service' GROUP BY 1 ORDER BY 1"#;
const PLAN_RD_EXEC_METRIC_IN_SERVICE_OPEN_BRANCH: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=a.branch_id AND n.company_id=a.company_id),'Company-wide') label,count(*)::text value FROM (SELECT * FROM operational_assets) a WHERE a.company_id=? AND (?::text IS NULL OR a.branch_id=?) AND (?::text IS NULL OR a.department_id=?) AND a.lifecycle_status='in_service' GROUP BY 1 ORDER BY 1"#;
const PLAN_RD_EXEC_METRIC_IN_SERVICE_OPEN_DEPARTMENT: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=a.department_id AND n.company_id=a.company_id),'Unassigned') label,count(*)::text value FROM (SELECT * FROM operational_assets) a WHERE a.company_id=? AND (?::text IS NULL OR a.branch_id=?) AND (?::text IS NULL OR a.department_id=?) AND a.lifecycle_status='in_service' GROUP BY 1 ORDER BY 1"#;
const PLAN_RD_EXEC_METRIC_IN_SERVICE_ENFORCED_DEFAULT: &str = r#"SELECT a.condition label,count(*)::text value FROM (WITH asset_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT asset_metric_owned.* FROM operational_assets asset_metric_owned CROSS JOIN asset_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_metric_owned.company_id AND starts_at<=asset_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_metric_owned.company_id AND retained_at<=asset_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets' AND purchase.package_version=1)))) a WHERE a.company_id=? AND (?::text IS NULL OR a.branch_id=?) AND (?::text IS NULL OR a.department_id=?) AND a.lifecycle_status='in_service' GROUP BY 1 ORDER BY 1"#;
const PLAN_RD_EXEC_METRIC_IN_SERVICE_ENFORCED_BRANCH: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=a.branch_id AND n.company_id=a.company_id),'Company-wide') label,count(*)::text value FROM (WITH asset_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT asset_metric_owned.* FROM operational_assets asset_metric_owned CROSS JOIN asset_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_metric_owned.company_id AND starts_at<=asset_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_metric_owned.company_id AND retained_at<=asset_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets' AND purchase.package_version=1)))) a WHERE a.company_id=? AND (?::text IS NULL OR a.branch_id=?) AND (?::text IS NULL OR a.department_id=?) AND a.lifecycle_status='in_service' GROUP BY 1 ORDER BY 1"#;
const PLAN_RD_EXEC_METRIC_IN_SERVICE_ENFORCED_DEPARTMENT: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=a.department_id AND n.company_id=a.company_id),'Unassigned') label,count(*)::text value FROM (WITH asset_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT asset_metric_owned.* FROM operational_assets asset_metric_owned CROSS JOIN asset_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_metric_owned.company_id AND starts_at<=asset_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_metric_owned.company_id AND retained_at<=asset_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets' AND purchase.package_version=1)))) a WHERE a.company_id=? AND (?::text IS NULL OR a.branch_id=?) AND (?::text IS NULL OR a.department_id=?) AND a.lifecycle_status='in_service' GROUP BY 1 ORDER BY 1"#;
// Verbatim retirements breakdown and attachment actor-current statements
// rendered by the retired TypeScript compositions.
const PLAN_RD_EXEC_METRIC_RETIREMENTS_OPEN_DEFAULT: &str = r#"SELECT to_char(to_timestamp(e.created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') label,count(*)::text value FROM operational_asset_events e
      JOIN (SELECT * FROM operational_assets) a ON a.id=e.asset_id
      WHERE a.company_id=? AND (?::text IS NULL OR a.branch_id=?) AND (?::text IS NULL OR a.department_id=?) AND e.action IN ('retire','retire-approve') AND e.lifecycle_status='retired' AND e.created_at>=? AND e.created_at<?
      GROUP BY 1 ORDER BY 1"#;
const PLAN_RD_EXEC_METRIC_RETIREMENTS_OPEN_BRANCH: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=a.branch_id AND n.company_id=a.company_id),'Company-wide') label,count(*)::text value FROM operational_asset_events e
      JOIN (SELECT * FROM operational_assets) a ON a.id=e.asset_id
      WHERE a.company_id=? AND (?::text IS NULL OR a.branch_id=?) AND (?::text IS NULL OR a.department_id=?) AND e.action IN ('retire','retire-approve') AND e.lifecycle_status='retired' AND e.created_at>=? AND e.created_at<?
      GROUP BY 1 ORDER BY 1"#;
const PLAN_RD_EXEC_METRIC_RETIREMENTS_OPEN_RETIRED: &str = r#"SELECT 'Retired assets' label,count(*)::text value FROM operational_asset_events e
      JOIN (SELECT * FROM operational_assets) a ON a.id=e.asset_id
      WHERE a.company_id=? AND (?::text IS NULL OR a.branch_id=?) AND (?::text IS NULL OR a.department_id=?) AND e.action IN ('retire','retire-approve') AND e.lifecycle_status='retired' AND e.created_at>=? AND e.created_at<?
      GROUP BY 1 ORDER BY 1"#;
const PLAN_RD_EXEC_METRIC_RETIREMENTS_ENFORCED_DEFAULT: &str = r#"SELECT to_char(to_timestamp(e.created_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') label,count(*)::text value FROM operational_asset_events e
      JOIN (WITH asset_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT asset_metric_owned.* FROM operational_assets asset_metric_owned CROSS JOIN asset_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_metric_owned.company_id AND starts_at<=asset_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_metric_owned.company_id AND retained_at<=asset_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets' AND purchase.package_version=1)))) a ON a.id=e.asset_id
      WHERE a.company_id=? AND (?::text IS NULL OR a.branch_id=?) AND (?::text IS NULL OR a.department_id=?) AND e.action IN ('retire','retire-approve') AND e.lifecycle_status='retired' AND e.created_at>=? AND e.created_at<?
      GROUP BY 1 ORDER BY 1"#;
const PLAN_RD_EXEC_METRIC_RETIREMENTS_ENFORCED_BRANCH: &str = r#"SELECT COALESCE((SELECT n.display_name FROM (SELECT "id","kind","slug","display_name","parent_id","company_id","branch_id","status","hierarchy_revision" FROM organization_nodes) n WHERE n.id=a.branch_id AND n.company_id=a.company_id),'Company-wide') label,count(*)::text value FROM operational_asset_events e
      JOIN (WITH asset_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT asset_metric_owned.* FROM operational_assets asset_metric_owned CROSS JOIN asset_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_metric_owned.company_id AND starts_at<=asset_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_metric_owned.company_id AND retained_at<=asset_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets' AND purchase.package_version=1)))) a ON a.id=e.asset_id
      WHERE a.company_id=? AND (?::text IS NULL OR a.branch_id=?) AND (?::text IS NULL OR a.department_id=?) AND e.action IN ('retire','retire-approve') AND e.lifecycle_status='retired' AND e.created_at>=? AND e.created_at<?
      GROUP BY 1 ORDER BY 1"#;
const PLAN_RD_EXEC_METRIC_RETIREMENTS_ENFORCED_RETIRED: &str = r#"SELECT 'Retired assets' label,count(*)::text value FROM operational_asset_events e
      JOIN (WITH asset_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT asset_metric_owned.* FROM operational_assets asset_metric_owned CROSS JOIN asset_metric_clock WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_metric_owned.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_metric_owned.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_metric_owned.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_metric_owned.company_id AND starts_at<=asset_metric_clock.now_ms AND state<>'inactive'
      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_metric_owned.company_id AND retained_at<=asset_metric_clock.now_ms
        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets' AND purchase.package_version=1)))) a ON a.id=e.asset_id
      WHERE a.company_id=? AND (?::text IS NULL OR a.branch_id=?) AND (?::text IS NULL OR a.department_id=?) AND e.action IN ('retire','retire-approve') AND e.lifecycle_status='retired' AND e.created_at>=? AND e.created_at<?
      GROUP BY 1 ORDER BY 1"#;
const PLAN_RD_ATTACHMENT_ACTOR_CURRENT_BASE: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)"#;
const PLAN_RD_ATTACHMENT_ACTOR_CURRENT_AUTHORITY: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)"#;
const PLAN_RD_ATTACHMENT_ACTOR_CURRENT_HR: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))"#;
const PLAN_RD_ATTACHMENT_ACTOR_CURRENT_AUTHORITY_HR: &str = r#"SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id) workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))
 AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)
 AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)
 AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT "company_id","kind","scope_id","version","position_id","person_id","effective_at" FROM authority_seats) s JOIN (SELECT "id", "user_id", "company_id", "legal_name", "preferred_name", "email", "phone", "country_code", "status", "version", "created_by", "created_at", "updated_at", "merged_into_id", "work_email", "work_phone" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT "id", "person_id", "company_id", "branch_id", "department_id", "worker_type", "employment_type", "status", "start_date", "end_date", "manager_person_id", "job_title", "currency", "version", "created_by", "created_at", "updated_at", "pay_group_id", "level_id", "position_id", "self_service_top_level" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))"#;
const FS_LOCKS: &str = "operational_assets";
const PKG_LOCKS: &str = "operational_assets,operational_asset_events,operational_asset_finance_links,organization_nodes,finance_assets,maintenance_work_orders,maintenance_preventive_plans,operational_inventory_consumptions";
const CLOCK_AUTHORITY: &str = "package-clock-no-locks";

/// Exact cross-owner clock scalar retired from the TypeScript clock CTE. The
/// caller embeds the returned statement as a materialized CTE body; no TS
/// statement token remains on the purchase/metric read paths.
pub const PLAN_PACKAGE_CLOCK_READ: ReadPlan = ReadPlan {
    kind: RD_PACKAGE_CLOCK,
    caller: "assets.package-clock",
    sql: PLAN_PACKAGE_CLOCK,
    binds: &[],
    scope: NO_SCOPE,
    cross_owner: &[package_clock!()],
    authority: CLOCK_AUTHORITY,
};

/// Exact live read of `fieldServiceAssetSourceRows`.
pub const PLAN_FS_SOURCE_ROWS_READ: ReadPlan = ReadPlan {
    kind: RD_FS_ASSET_SOURCE_ROWS,
    caller: "field_service.asset-source",
    sql: PLAN_FS_SOURCE_ROWS,
    binds: &[BindField::CompanyId],
    scope: COMPANY_SCOPE,
    cross_owner: FS_CROSS,
    authority: FS_LOCKS,
};
/// Exact live read of `fieldServiceAssetAttachmentSourceImage`.
pub const PLAN_FS_IMAGE_READ: ReadPlan = ReadPlan {
    kind: RD_FS_ASSET_ATTACHMENT_IMAGE,
    caller: "field_service.attachment-source",
    sql: PLAN_FS_IMAGE,
    binds: &[BindField::AssetId, BindField::CompanyId],
    scope: IMAGE_SCOPE,
    cross_owner: FS_CROSS,
    authority: FS_LOCKS,
};
pub const PLAN_ASSET_SOURCES_READ: ReadPlan = ReadPlan {
    kind: RD_PKG_ASSET_SOURCES,
    caller: "assets.package-obligations",
    sql: PLAN_ASSET_SOURCES_SCOPED,
    binds: &[BindField::CompanyId],
    scope: COMPANY_SCOPE,
    cross_owner: &[placements!()],
    authority: PKG_LOCKS,
};
pub const PLAN_LINKS_READ: ReadPlan = ReadPlan {
    kind: RD_PKG_LINKS,
    caller: "assets.package-obligations",
    sql: PLAN_PKG_LINKS,
    binds: &[BindField::CompanyId],
    scope: COMPANY_SCOPE,
    cross_owner: &[],
    authority: PKG_LOCKS,
};
pub const PLAN_OBLIGATIONS_BASE_READ: ReadPlan = ReadPlan {
    kind: RD_OBLIGATIONS_BASE,
    caller: "assets.package-obligations",
    sql: PLAN_OBLIGATIONS_BASE,
    binds: &[BindField::CompanyId, BindField::IsBase],
    scope: OBLIGATION_SCOPE,
    cross_owner: PKG_CROSS_PARTS,
    authority: PKG_LOCKS,
};
pub const PLAN_OBLIGATIONS_PREVENTIVE_READ: ReadPlan = ReadPlan {
    kind: RD_OBLIGATIONS_PREVENTIVE,
    caller: "assets.package-obligations",
    sql: PLAN_OBLIGATIONS_PREVENTIVE,
    binds: &[BindField::CompanyId, BindField::IsBase],
    scope: OBLIGATION_SCOPE,
    cross_owner: PKG_CROSS_PREVENTIVE,
    authority: PKG_LOCKS,
};
pub const PLAN_OBLIGATIONS_PARTS_READ: ReadPlan = ReadPlan {
    kind: RD_OBLIGATIONS_PARTS,
    caller: "assets.package-obligations",
    sql: PLAN_OBLIGATIONS_PARTS,
    binds: &[BindField::CompanyId, BindField::IsBase],
    scope: OBLIGATION_SCOPE,
    cross_owner: PKG_CROSS_PARTS,
    authority: PKG_LOCKS,
};

const ATTACHMENT_LOCKS: &str = "operational_assets,operational_asset_finance_links";
const PACKAGE_LOCKS_READ: &str = "operational_assets,operational_asset_events,operational_asset_finance_links";
const FINANCE_LOCKS: &str = "finance_assets";
const EMPTY_AUTHORITY: &str = "no-locks";

pub const PLAN_ATTACHMENT_DESCRIPTOR_READ: ReadPlan = ReadPlan {
    kind: RD_ATTACHMENT_DESCRIPTOR,
    caller: "files.attachment-descriptor",
    sql: PLAN_ATTACHMENT_DESCRIPTOR,
    binds: &[BindField::TargetId, BindField::CompanyId],
    scope: NO_SCOPE,
    cross_owner: &[],
    authority: EMPTY_AUTHORITY,
};
pub const PLAN_FINANCIAL_PHYSICAL_SOURCE_READ: ReadPlan = ReadPlan {
    kind: RD_FINANCIAL_PHYSICAL_SOURCE,
    caller: "finance.asset-physical-source",
    sql: PLAN_FINANCIAL_PHYSICAL_SOURCE,
    binds: &[
        BindField::CompanyId,
        BindField::FinanceAssetId,
        BindField::FinanceAssetId,
        BindField::FinanceAssetId,
    ],
    scope: NO_SCOPE,
    cross_owner: &[],
    authority: ATTACHMENT_LOCKS,
};
pub const PLAN_FINANCIAL_PHYSICAL_LINKS_READ: ReadPlan = ReadPlan {
    kind: RD_FINANCIAL_PHYSICAL_LINKS,
    caller: "finance.asset-physical-links",
    sql: PLAN_FINANCIAL_PHYSICAL_LINKS,
    binds: &[
        BindField::CompanyId,
        BindField::FinanceAssetId,
        BindField::BranchId,
        BindField::BranchId,
        BindField::DepartmentId,
        BindField::DepartmentId,
    ],
    scope: NO_SCOPE,
    cross_owner: &[],
    authority: ATTACHMENT_LOCKS,
};
pub const PLAN_METRIC_PERMISSION_READ: ReadPlan = ReadPlan {
    kind: RD_METRIC_PERMISSION,
    caller: "assets.metric-permission",
    sql: PLAN_METRIC_PERMISSION,
    binds: &[
        BindField::AssignmentId,
        BindField::UserId,
        BindField::Role,
        BindField::CompanyId,
        BindField::BranchId,
        BindField::DepartmentId,
    ],
    scope: NO_SCOPE,
    cross_owner: &[assignment_read!("asset_metric_scope", "records.read")],
    authority: EMPTY_AUTHORITY,
};
pub const PLAN_METRIC_SOURCE_OPEN_ASSETS_READ: ReadPlan = ReadPlan {
    kind: RD_METRIC_SOURCE_OPEN_ASSETS,
    caller: "assets.metric-source",
    sql: PLAN_METRIC_SOURCE_OPEN_ASSETS,
    binds: &[BindField::CompanyId],
    scope: COMPANY_SCOPE,
    cross_owner: &[],
    authority: "operational_assets",
};
pub const PLAN_METRIC_SOURCE_OPEN_WORK_READ: ReadPlan = ReadPlan {
    kind: RD_METRIC_SOURCE_OPEN_WORK,
    caller: "assets.metric-source",
    sql: PLAN_METRIC_SOURCE_OPEN_WORK,
    binds: &[BindField::CompanyId],
    scope: COMPANY_SCOPE,
    cross_owner: &[],
    authority: "maintenance_work_orders",
};
pub const PLAN_METRIC_SOURCE_ENFORCED_ASSETS_READ: ReadPlan = ReadPlan {
    kind: RD_METRIC_SOURCE_ENFORCED_ASSETS,
    caller: "assets.metric-source",
    sql: PLAN_METRIC_SOURCE_ENFORCED_ASSETS,
    binds: &[BindField::AssignmentId, BindField::UserId, BindField::Role],
    scope: NO_SCOPE,
    cross_owner: &[assignment_read!("asset_metric_owned", "records.read"), package_clock!()],
    authority: "operational_assets,company_package_grants,company_package_history_rights,assignments",
};
pub const PLAN_METRIC_SOURCE_ENFORCED_WORK_READ: ReadPlan = ReadPlan {
    kind: RD_METRIC_SOURCE_ENFORCED_WORK,
    caller: "assets.metric-source",
    sql: PLAN_METRIC_SOURCE_ENFORCED_WORK,
    binds: &[BindField::AssignmentId, BindField::UserId, BindField::Role],
    scope: NO_SCOPE,
    cross_owner: &[assignment_read!("asset_metric_owned", "records.read"), package_clock!()],
    authority: "maintenance_work_orders,company_package_grants,company_package_history_rights,assignments",
};
pub const PLAN_PURCHASE_PERMISSION_READ_READ: ReadPlan = ReadPlan {
    kind: RD_PURCHASE_PERMISSION_READ,
    caller: "assets.purchase-permission",
    sql: PLAN_PURCHASE_PERMISSION_READ,
    binds: &[
        BindField::AssignmentId,
        BindField::UserId,
        BindField::Role,
        BindField::CompanyId,
        BindField::BranchId,
        BindField::DepartmentId,
    ],
    scope: NO_SCOPE,
    cross_owner: &[assignment_read!("assets_scope", "records.read")],
    authority: EMPTY_AUTHORITY,
};
pub const PLAN_PURCHASE_PERMISSION_WRITE_READ: ReadPlan = ReadPlan {
    kind: RD_PURCHASE_PERMISSION_WRITE,
    caller: "assets.purchase-permission",
    sql: PLAN_PURCHASE_PERMISSION_WRITE,
    binds: &[
        BindField::AssignmentId,
        BindField::UserId,
        BindField::Role,
        BindField::CompanyId,
        BindField::BranchId,
        BindField::DepartmentId,
    ],
    scope: NO_SCOPE,
    cross_owner: &[assignment_read!("assets_scope", "records.write")],
    authority: EMPTY_AUTHORITY,
};
pub const PLAN_ASSET_EXISTS_READ: ReadPlan = ReadPlan {
    kind: RD_ASSET_EXISTS,
    caller: "records.asset-source-exists",
    sql: "SELECT 1 FROM operational_assets WHERE id=? AND company_id=?",
    binds: &[BindField::TargetId, BindField::CompanyId],
    scope: COMPANY_SCOPE,
    cross_owner: &[],
    authority: EMPTY_AUTHORITY,
};
pub const PLAN_WORK_EXISTS_READ: ReadPlan = ReadPlan {
    kind: RD_WORK_EXISTS,
    caller: "records.maintenance-work-source-exists",
    sql: "SELECT 1 FROM maintenance_work_orders WHERE id=? AND company_id=?",
    binds: &[BindField::TargetId, BindField::CompanyId],
    scope: COMPANY_SCOPE,
    cross_owner: &[],
    authority: EMPTY_AUTHORITY,
};
pub const PLAN_PLAN_EXISTS_READ: ReadPlan = ReadPlan {
    kind: RD_PLAN_EXISTS,
    caller: "records.maintenance-plan-source-exists",
    sql: "SELECT 1 FROM maintenance_preventive_plans WHERE id=? AND company_id=?",
    binds: &[BindField::TargetId, BindField::CompanyId],
    scope: COMPANY_SCOPE,
    cross_owner: &[],
    authority: EMPTY_AUTHORITY,
};
pub const PLAN_RECORD_ASSET_SOURCE_READ: ReadPlan = ReadPlan {
    kind: RD_RECORD_ASSET_SOURCE,
    caller: "records.asset-record-source",
    sql: PLAN_RECORD_ASSET_SOURCE,
    binds: RECORD_SOURCE_BINDS,
    scope: NO_SCOPE,
    cross_owner: &[assignment_read!("asset_record_source", "records.read")],
    authority: EMPTY_AUTHORITY,
};
pub const PLAN_RECORD_WORK_SOURCE_READ: ReadPlan = ReadPlan {
    kind: RD_RECORD_WORK_SOURCE,
    caller: "records.maintenance-work-record-source",
    sql: PLAN_RECORD_WORK_SOURCE,
    binds: RECORD_SOURCE_BINDS,
    scope: NO_SCOPE,
    cross_owner: &[assignment_read!("asset_record_source", "records.read")],
    authority: EMPTY_AUTHORITY,
};
pub const PLAN_RECORD_PLAN_SOURCE_READ: ReadPlan = ReadPlan {
    kind: RD_RECORD_PLAN_SOURCE,
    caller: "records.maintenance-plan-record-source",
    sql: PLAN_RECORD_PLAN_SOURCE,
    binds: RECORD_SOURCE_BINDS,
    scope: NO_SCOPE,
    cross_owner: &[assignment_read!("asset_record_source", "records.read")],
    authority: EMPTY_AUTHORITY,
};
pub const PLAN_OWNER_SOURCE_READ: ReadPlan = ReadPlan {
    kind: RD_OWNER_SOURCE,
    caller: "assets.owner-source",
    sql: PLAN_OWNER_SOURCE,
    binds: &[
        BindField::TargetId,
        BindField::CompanyId,
        BindField::BranchId,
        BindField::BranchId,
        BindField::DepartmentId,
        BindField::DepartmentId,
    ],
    scope: NO_SCOPE,
    cross_owner: &[],
    authority: ATTACHMENT_LOCKS,
};
pub const PLAN_OWNER_FILE_SOURCE_READ: ReadPlan = ReadPlan {
    kind: RD_OWNER_FILE_SOURCE,
    caller: "assets.owner-file-source",
    sql: PLAN_OWNER_FILE_SOURCE,
    binds: &[
        BindField::TargetId,
        BindField::CompanyId,
        BindField::BranchId,
        BindField::BranchId,
        BindField::DepartmentId,
        BindField::DepartmentId,
    ],
    scope: NO_SCOPE,
    cross_owner: &[],
    authority: ATTACHMENT_LOCKS,
};
pub const PLAN_WORK_OWNER_SOURCE_READ: ReadPlan = ReadPlan {
    kind: RD_WORK_OWNER_SOURCE,
    caller: "assets.maintenance-work-owner-source",
    sql: PLAN_WORK_OWNER_SOURCE,
    binds: MAINTENANCE_OWNER_BINDS,
    scope: NO_SCOPE,
    cross_owner: &[maintenance_owner_eligible!()],
    authority: EMPTY_AUTHORITY,
};
pub const PLAN_WORK_OWNER_FILE_SOURCE_READ: ReadPlan = ReadPlan {
    kind: RD_WORK_OWNER_FILE_SOURCE,
    caller: "assets.maintenance-work-owner-file-source",
    sql: PLAN_WORK_OWNER_FILE_SOURCE,
    binds: MAINTENANCE_OWNER_BINDS,
    scope: NO_SCOPE,
    cross_owner: &[maintenance_owner_eligible!()],
    authority: EMPTY_AUTHORITY,
};
pub const PLAN_PLAN_OWNER_SOURCE_READ: ReadPlan = ReadPlan {
    kind: RD_PLAN_OWNER_SOURCE,
    caller: "assets.maintenance-plan-owner-source",
    sql: PLAN_PLAN_OWNER_SOURCE,
    binds: MAINTENANCE_OWNER_BINDS,
    scope: NO_SCOPE,
    cross_owner: &[maintenance_owner_eligible!()],
    authority: EMPTY_AUTHORITY,
};
pub const PLAN_PLAN_OWNER_FILE_SOURCE_READ: ReadPlan = ReadPlan {
    kind: RD_PLAN_OWNER_FILE_SOURCE,
    caller: "assets.maintenance-plan-owner-file-source",
    sql: PLAN_PLAN_OWNER_FILE_SOURCE,
    binds: MAINTENANCE_OWNER_BINDS,
    scope: NO_SCOPE,
    cross_owner: &[maintenance_owner_eligible!()],
    authority: EMPTY_AUTHORITY,
};

pub const PLAN_FILE_AUTHORITY_GUARD_READ: ReadPlan = ReadPlan {
    kind: GD_FILE_AUTHORITY,
    caller: "files.asset-file-authority",
    sql: PLAN_FILE_AUTHORITY_GUARD,
    binds: &[
        BindField::AssignmentId,
        BindField::UserId,
        BindField::Role,
        BindField::CompanyId,
        BindField::BranchId,
        BindField::DepartmentId,
    ],
    scope: NO_SCOPE,
    cross_owner: &[assignment_read!("asset_file_scope", "records.write")],
    authority: EMPTY_AUTHORITY,
};
pub const PLAN_OWNER_SOURCE_GUARD_READ: ReadPlan = ReadPlan {
    kind: GD_OWNER_SOURCE,
    caller: "assets.owner-source-guard",
    sql: PLAN_OWNER_SOURCE_GUARD,
    binds: &[
        BindField::TargetId,
        BindField::CompanyId,
        BindField::BranchId,
        BindField::BranchId,
        BindField::DepartmentId,
        BindField::DepartmentId,
        BindField::Witness,
    ],
    scope: NO_SCOPE,
    cross_owner: &[],
    authority: ATTACHMENT_LOCKS,
};
pub const PLAN_OWNER_FILE_SOURCE_GUARD_READ: ReadPlan = ReadPlan {
    kind: GD_OWNER_FILE_SOURCE,
    caller: "assets.owner-file-source-guard",
    sql: PLAN_OWNER_FILE_SOURCE_GUARD,
    binds: &[
        BindField::TargetId,
        BindField::CompanyId,
        BindField::BranchId,
        BindField::BranchId,
        BindField::DepartmentId,
        BindField::DepartmentId,
        BindField::Witness,
    ],
    scope: NO_SCOPE,
    cross_owner: &[],
    authority: ATTACHMENT_LOCKS,
};
pub const PLAN_WORK_OWNER_SOURCE_GUARD_READ: ReadPlan = ReadPlan {
    kind: GD_WORK_OWNER_SOURCE,
    caller: "assets.maintenance-work-owner-source-guard",
    sql: PLAN_WORK_OWNER_SOURCE_GUARD,
    binds: MAINTENANCE_OWNER_GUARD_BINDS,
    scope: NO_SCOPE,
    cross_owner: &[maintenance_owner_eligible!()],
    authority: EMPTY_AUTHORITY,
};
pub const PLAN_WORK_OWNER_FILE_SOURCE_GUARD_READ: ReadPlan = ReadPlan {
    kind: GD_WORK_OWNER_FILE_SOURCE,
    caller: "assets.maintenance-work-owner-file-source-guard",
    sql: PLAN_WORK_OWNER_FILE_SOURCE_GUARD,
    binds: MAINTENANCE_OWNER_GUARD_BINDS,
    scope: NO_SCOPE,
    cross_owner: &[maintenance_owner_eligible!()],
    authority: EMPTY_AUTHORITY,
};
pub const PLAN_PLAN_OWNER_SOURCE_GUARD_READ: ReadPlan = ReadPlan {
    kind: GD_PLAN_OWNER_SOURCE,
    caller: "assets.maintenance-plan-owner-source-guard",
    sql: PLAN_PLAN_OWNER_SOURCE_GUARD,
    binds: MAINTENANCE_OWNER_GUARD_BINDS,
    scope: NO_SCOPE,
    cross_owner: &[maintenance_owner_eligible!()],
    authority: EMPTY_AUTHORITY,
};
pub const PLAN_PLAN_OWNER_FILE_SOURCE_GUARD_READ: ReadPlan = ReadPlan {
    kind: GD_PLAN_OWNER_FILE_SOURCE,
    caller: "assets.maintenance-plan-owner-file-source-guard",
    sql: PLAN_PLAN_OWNER_FILE_SOURCE_GUARD,
    binds: MAINTENANCE_OWNER_GUARD_BINDS,
    scope: NO_SCOPE,
    cross_owner: &[maintenance_owner_eligible!()],
    authority: EMPTY_AUTHORITY,
};

pub const PLAN_RD_EXEC_METRIC_IN_SERVICE_OPEN_DEFAULT_READ: ReadPlan = ReadPlan {
    kind: RD_EXEC_METRIC_IN_SERVICE_OPEN_DEFAULT,
    caller: "assets.exec-metric.in-service",
    sql: PLAN_RD_EXEC_METRIC_IN_SERVICE_OPEN_DEFAULT,
    binds: &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId],
    scope: NO_SCOPE,
    cross_owner: &[],
    authority: "operational_assets,organization_nodes",
};
pub const PLAN_RD_EXEC_METRIC_IN_SERVICE_OPEN_BRANCH_READ: ReadPlan = ReadPlan {
    kind: RD_EXEC_METRIC_IN_SERVICE_OPEN_BRANCH,
    caller: "assets.exec-metric.in-service",
    sql: PLAN_RD_EXEC_METRIC_IN_SERVICE_OPEN_BRANCH,
    binds: &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId],
    scope: NO_SCOPE,
    cross_owner: &[ORG_NODES_LABEL],
    authority: "operational_assets,organization_nodes",
};
pub const PLAN_RD_EXEC_METRIC_IN_SERVICE_OPEN_DEPARTMENT_READ: ReadPlan = ReadPlan {
    kind: RD_EXEC_METRIC_IN_SERVICE_OPEN_DEPARTMENT,
    caller: "assets.exec-metric.in-service",
    sql: PLAN_RD_EXEC_METRIC_IN_SERVICE_OPEN_DEPARTMENT,
    binds: &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId],
    scope: NO_SCOPE,
    cross_owner: &[ORG_NODES_LABEL],
    authority: "operational_assets,organization_nodes",
};
pub const PLAN_RD_EXEC_METRIC_IN_SERVICE_ENFORCED_DEFAULT_READ: ReadPlan = ReadPlan {
    kind: RD_EXEC_METRIC_IN_SERVICE_ENFORCED_DEFAULT,
    caller: "assets.exec-metric.in-service",
    sql: PLAN_RD_EXEC_METRIC_IN_SERVICE_ENFORCED_DEFAULT,
    binds: &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId],
    scope: NO_SCOPE,
    cross_owner: &[assignment_read!("asset_metric_owned", "records.read")],
    authority: "operational_assets,company_package_grants,company_package_history_rights,assignments,organization_nodes",
};
pub const PLAN_RD_EXEC_METRIC_IN_SERVICE_ENFORCED_BRANCH_READ: ReadPlan = ReadPlan {
    kind: RD_EXEC_METRIC_IN_SERVICE_ENFORCED_BRANCH,
    caller: "assets.exec-metric.in-service",
    sql: PLAN_RD_EXEC_METRIC_IN_SERVICE_ENFORCED_BRANCH,
    binds: &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId],
    scope: NO_SCOPE,
    cross_owner: &[assignment_read!("asset_metric_owned", "records.read"), ORG_NODES_LABEL],
    authority: "operational_assets,company_package_grants,company_package_history_rights,assignments,organization_nodes",
};
pub const PLAN_RD_EXEC_METRIC_IN_SERVICE_ENFORCED_DEPARTMENT_READ: ReadPlan = ReadPlan {
    kind: RD_EXEC_METRIC_IN_SERVICE_ENFORCED_DEPARTMENT,
    caller: "assets.exec-metric.in-service",
    sql: PLAN_RD_EXEC_METRIC_IN_SERVICE_ENFORCED_DEPARTMENT,
    binds: &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId],
    scope: NO_SCOPE,
    cross_owner: &[assignment_read!("asset_metric_owned", "records.read"), ORG_NODES_LABEL],
    authority: "operational_assets,company_package_grants,company_package_history_rights,assignments,organization_nodes",
};
pub const PLAN_RD_EXEC_METRIC_RETIREMENTS_OPEN_DEFAULT_READ: ReadPlan = ReadPlan {
    kind: RD_EXEC_METRIC_RETIREMENTS_OPEN_DEFAULT,
    caller: "assets.exec-metric.retirements",
    sql: PLAN_RD_EXEC_METRIC_RETIREMENTS_OPEN_DEFAULT,
    binds: &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::FromMs, BindField::ToMs],
    scope: NO_SCOPE,
    cross_owner: &[],
    authority: "operational_assets,operational_asset_events,organization_nodes",
};
pub const PLAN_RD_EXEC_METRIC_RETIREMENTS_OPEN_BRANCH_READ: ReadPlan = ReadPlan {
    kind: RD_EXEC_METRIC_RETIREMENTS_OPEN_BRANCH,
    caller: "assets.exec-metric.retirements",
    sql: PLAN_RD_EXEC_METRIC_RETIREMENTS_OPEN_BRANCH,
    binds: &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::FromMs, BindField::ToMs],
    scope: NO_SCOPE,
    cross_owner: &[ORG_NODES_LABEL],
    authority: "operational_assets,operational_asset_events,organization_nodes",
};
pub const PLAN_RD_EXEC_METRIC_RETIREMENTS_OPEN_RETIRED_READ: ReadPlan = ReadPlan {
    kind: RD_EXEC_METRIC_RETIREMENTS_OPEN_RETIRED,
    caller: "assets.exec-metric.retirements",
    sql: PLAN_RD_EXEC_METRIC_RETIREMENTS_OPEN_RETIRED,
    binds: &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::FromMs, BindField::ToMs],
    scope: NO_SCOPE,
    cross_owner: &[],
    authority: "operational_assets,operational_asset_events,organization_nodes",
};
pub const PLAN_RD_EXEC_METRIC_RETIREMENTS_ENFORCED_DEFAULT_READ: ReadPlan = ReadPlan {
    kind: RD_EXEC_METRIC_RETIREMENTS_ENFORCED_DEFAULT,
    caller: "assets.exec-metric.retirements",
    sql: PLAN_RD_EXEC_METRIC_RETIREMENTS_ENFORCED_DEFAULT,
    binds: &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::FromMs, BindField::ToMs],
    scope: NO_SCOPE,
    cross_owner: &[assignment_read!("asset_metric_owned", "records.read")],
    authority: "operational_assets,operational_asset_events,company_package_grants,company_package_history_rights,assignments,organization_nodes",
};
pub const PLAN_RD_EXEC_METRIC_RETIREMENTS_ENFORCED_BRANCH_READ: ReadPlan = ReadPlan {
    kind: RD_EXEC_METRIC_RETIREMENTS_ENFORCED_BRANCH,
    caller: "assets.exec-metric.retirements",
    sql: PLAN_RD_EXEC_METRIC_RETIREMENTS_ENFORCED_BRANCH,
    binds: &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::FromMs, BindField::ToMs],
    scope: NO_SCOPE,
    cross_owner: &[assignment_read!("asset_metric_owned", "records.read"), ORG_NODES_LABEL],
    authority: "operational_assets,operational_asset_events,company_package_grants,company_package_history_rights,assignments,organization_nodes",
};
pub const PLAN_RD_EXEC_METRIC_RETIREMENTS_ENFORCED_RETIRED_READ: ReadPlan = ReadPlan {
    kind: RD_EXEC_METRIC_RETIREMENTS_ENFORCED_RETIRED,
    caller: "assets.exec-metric.retirements",
    sql: PLAN_RD_EXEC_METRIC_RETIREMENTS_ENFORCED_RETIRED,
    binds: &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::FromMs, BindField::ToMs],
    scope: NO_SCOPE,
    cross_owner: &[assignment_read!("asset_metric_owned", "records.read")],
    authority: "operational_assets,operational_asset_events,company_package_grants,company_package_history_rights,assignments,organization_nodes",
};
pub const PLAN_RD_ATTACHMENT_ACTOR_CURRENT_BASE_READ: ReadPlan = ReadPlan {
    kind: RD_ATTACHMENT_ACTOR_CURRENT_BASE,
    caller: "files.asset-attachment-current",
    sql: PLAN_RD_ATTACHMENT_ACTOR_CURRENT_BASE,
    binds: &[BindField::CompanyId, BindField::BranchId, BindField::DepartmentId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentVersion, BindField::AssignmentVersion, BindField::RoleRevision, BindField::RoleRevision, BindField::SessionId, BindField::CompanyId, BindField::UserId, BindField::IdentityVersion, BindField::CompanyId, BindField::UserId, BindField::IdentityVersion, BindField::EmergencyUntil, BindField::EmergencyUntil],
    scope: NO_SCOPE,
    cross_owner: &["FROM assignments g WHERE g.id=?", "FROM iam_roles role", "FROM iam_revoked_sessions"],
    authority: "assignments,iam_roles,iam_revoked_sessions,iam_members",
};
pub const PLAN_RD_ATTACHMENT_ACTOR_CURRENT_AUTHORITY_READ: ReadPlan = ReadPlan {
    kind: RD_ATTACHMENT_ACTOR_CURRENT_AUTHORITY,
    caller: "files.asset-attachment-current",
    sql: PLAN_RD_ATTACHMENT_ACTOR_CURRENT_AUTHORITY,
    binds: &[BindField::CompanyId, BindField::BranchId, BindField::DepartmentId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentVersion, BindField::AssignmentVersion, BindField::RoleRevision, BindField::RoleRevision, BindField::SessionId, BindField::CompanyId, BindField::UserId, BindField::IdentityVersion, BindField::CompanyId, BindField::UserId, BindField::IdentityVersion, BindField::EmergencyUntil, BindField::EmergencyUntil, BindField::SessionId, BindField::CompanyId, BindField::UserId, BindField::AssignmentId, BindField::Revision, BindField::AssignmentVersion],
    scope: NO_SCOPE,
    cross_owner: &["FROM assignments g WHERE g.id=?", "FROM active_work_contexts c"],
    authority: "assignments,iam_roles,iam_revoked_sessions,iam_members,active_work_contexts",
};
pub const PLAN_RD_ATTACHMENT_ACTOR_CURRENT_HR_READ: ReadPlan = ReadPlan {
    kind: RD_ATTACHMENT_ACTOR_CURRENT_HR,
    caller: "files.asset-attachment-current",
    sql: PLAN_RD_ATTACHMENT_ACTOR_CURRENT_HR,
    binds: &[BindField::CompanyId, BindField::BranchId, BindField::DepartmentId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentVersion, BindField::AssignmentVersion, BindField::RoleRevision, BindField::RoleRevision, BindField::SessionId, BindField::CompanyId, BindField::UserId, BindField::IdentityVersion, BindField::CompanyId, BindField::UserId, BindField::IdentityVersion, BindField::EmergencyUntil, BindField::EmergencyUntil, BindField::CompanyId, BindField::CompanyId, BindField::HrAppointmentVersion, BindField::UserId],
    scope: NO_SCOPE,
    cross_owner: &["FROM assignments g WHERE g.id=?", "iam_same_person"],
    authority: "assignments,iam_roles,iam_revoked_sessions,iam_members,authority_seats,hr_people,hr_engagements",
};
pub const PLAN_RD_ATTACHMENT_ACTOR_CURRENT_AUTHORITY_HR_READ: ReadPlan = ReadPlan {
    kind: RD_ATTACHMENT_ACTOR_CURRENT_AUTHORITY_HR,
    caller: "files.asset-attachment-current",
    sql: PLAN_RD_ATTACHMENT_ACTOR_CURRENT_AUTHORITY_HR,
    binds: &[BindField::CompanyId, BindField::BranchId, BindField::DepartmentId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentVersion, BindField::AssignmentVersion, BindField::RoleRevision, BindField::RoleRevision, BindField::SessionId, BindField::CompanyId, BindField::UserId, BindField::IdentityVersion, BindField::CompanyId, BindField::UserId, BindField::IdentityVersion, BindField::EmergencyUntil, BindField::EmergencyUntil, BindField::SessionId, BindField::CompanyId, BindField::UserId, BindField::AssignmentId, BindField::Revision, BindField::AssignmentVersion, BindField::CompanyId, BindField::CompanyId, BindField::HrAppointmentVersion, BindField::UserId],
    scope: NO_SCOPE,
    cross_owner: &["FROM assignments g WHERE g.id=?", "FROM active_work_contexts c", "iam_same_person"],
    authority: "assignments,iam_roles,iam_revoked_sessions,iam_members,active_work_contexts,authority_seats,hr_people,hr_engagements",
};
pub const PLAN_ASSIGNMENT_LOCK: ReadPlan = ReadPlan {
    kind: LK_ASSIGNMENT,
    caller: "files.asset-assignment-lock",
    sql: "SELECT id FROM assignments WHERE id=? AND company_id=? FOR SHARE",
    binds: &[BindField::AssignmentId, BindField::CompanyId],
    scope: NO_SCOPE,
    cross_owner: &[],
    authority: "assignments",
};
pub const PLAN_ATTACHMENT_READ_LOCK: ReadPlan = ReadPlan {
    kind: LK_ATTACHMENT_READ,
    caller: "files.asset-attachment-lock",
    sql: "LOCK TABLE operational_assets,operational_asset_finance_links IN SHARE ROW EXCLUSIVE MODE",
    binds: &[],
    scope: NO_SCOPE,
    cross_owner: &[],
    authority: ATTACHMENT_LOCKS,
};
pub const PLAN_PACKAGE_OBLIGATION_LOCK: ReadPlan = ReadPlan {
    kind: LK_PACKAGE_OBLIGATION,
    caller: "assets.package-obligation-lock",
    sql: "LOCK TABLE operational_assets,operational_asset_events,operational_asset_finance_links IN SHARE MODE",
    binds: &[],
    scope: NO_SCOPE,
    cross_owner: &[],
    authority: PACKAGE_LOCKS_READ,
};
pub const PLAN_PURCHASE_LOCK: ReadPlan = ReadPlan {
    kind: LK_PURCHASE,
    caller: "assets.purchase-lock",
    sql: "LOCK TABLE operational_assets,operational_asset_finance_links IN SHARE ROW EXCLUSIVE MODE",
    binds: &[],
    scope: NO_SCOPE,
    cross_owner: &[],
    authority: ATTACHMENT_LOCKS,
};
pub const PLAN_FINANCE_ASSET_LOCK: ReadPlan = ReadPlan {
    kind: LK_FINANCE_ASSET,
    caller: "assets.finance-asset-lock",
    sql: "LOCK TABLE finance_assets IN SHARE MODE",
    binds: &[],
    scope: NO_SCOPE,
    cross_owner: &[],
    authority: FINANCE_LOCKS,
};

/// Verbatim Commercial history sources (`packageSourceProjection` over the
/// grants and retained-history tables) for the retired purchase predicate.
macro_rules! history_sources {
    ($company:literal, $now:literal) => {
        concat!(
            "SELECT package_id,package_version FROM company_package_grants WHERE company_id=",
            $company,
            " AND starts_at<=",
            $now,
            " AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=",
            $company,
            " AND retained_at<=",
            $now,
            "\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>''"
        )
    };
}
/// Verbatim `packageSourceProbe` over the history sources.
macro_rules! history_probe {
    ($company:literal, $now:literal, $alias:literal, $package:literal, $version:literal) => {
        concat!(
            "EXISTS(SELECT 1 FROM (",
            history_sources!($company, $now),
            ") ",
            $alias,
            " WHERE ",
            $alias,
            ".package_id='",
            $package,
            "' AND ",
            $alias,
            ".package_version",
            $version,
            ")"
        )
    };
}
/// History purchase predicate for the `assets` base package (register and
/// maintenance capabilities share the one candidate).
macro_rules! purchase_base {
    ($company:literal, $now:literal) => {
        concat!(
            "((",
            history_probe!($company, $now, "purchase", "assets", "=1"),
            "))"
        )
    };
}
/// History purchase predicate for the `assets-preventive` addon plus its
/// `assets` dependency probe.
macro_rules! purchase_preventive {
    ($company:literal, $now:literal) => {
        concat!(
            "((",
            history_probe!($company, $now, "purchase", "assets-preventive", "=1"),
            " AND ",
            history_probe!($company, $now, "parent", "assets", " IN (1)"),
            "))"
        )
    };
}
/// Retired `assetSourcePredicate` purchase EXISTS over the clock CTE.
macro_rules! source_purchase_base {
    ($company:literal) => {
        concat!(
            "EXISTS(WITH asset_source_clock AS MATERIALIZED (SELECT ",
            package_clock!(),
            " now_ms) SELECT 1 FROM asset_source_clock WHERE ",
            purchase_base!($company, "asset_source_clock.now_ms"),
            ")"
        )
    };
}
macro_rules! source_purchase_preventive {
    ($company:literal) => {
        concat!(
            "EXISTS(WITH asset_source_clock AS MATERIALIZED (SELECT ",
            package_clock!(),
            " now_ms) SELECT 1 FROM asset_source_clock WHERE ",
            purchase_preventive!($company, "asset_source_clock.now_ms"),
            ")"
        )
    };
}
/// Retired `assetSourcePredicate` scope fragment for one closed alias.
macro_rules! source_predicate {
    ($alias:literal, $purchase:expr) => {
        concat!(
            $alias,
            ".company_id=? AND (?::text IS NULL OR ",
            $alias,
            ".branch_id=?) AND (?::text IS NULL OR ",
            $alias,
            ".department_id=?) AND ",
            assignment_read!($alias, "records.read"),
            " AND ",
            $purchase
        )
    };
}
/// Retired `assetSourceReadScope` per-source visibility probe.
macro_rules! source_visible {
    ($table:literal, $alias:literal, $id:literal, $company:literal, $tail:expr) => {
        concat!(
            "EXISTS(SELECT 1 FROM ",
            $table,
            " ",
            $alias,
            " WHERE ",
            $alias,
            ".id=",
            $id,
            " AND ",
            $alias,
            ".company_id=",
            $company,
            " AND ",
            $tail,
            ")"
        )
    };
}
const SOURCE_PREDICATE_BINDS: &[BindField] = &[
    BindField::CompanyId,
    BindField::BranchId,
    BindField::BranchId,
    BindField::DepartmentId,
    BindField::DepartmentId,
    BindField::AssignmentId,
    BindField::UserId,
    BindField::Role,
];
const PLAN_PRED_S_MAINTENANCE_WORK: &str = source_predicate!(
    "s",
    source_purchase_base!("s.company_id")
);
const PLAN_PRED_S_MAINTENANCE_PLAN: &str = source_predicate!(
    "s",
    source_purchase_preventive!("s.company_id")
);
const PLAN_PRED_NATIVE_ASSET: &str = source_predicate!(
    "asset_native_asset",
    source_purchase_base!("asset_native_asset.company_id")
);
const PLAN_PRED_NATIVE_MAINTENANCE_WORK: &str = source_predicate!(
    "asset_native_maintenance_work",
    source_purchase_base!("asset_native_maintenance_work.company_id")
);
const PLAN_PRED_NATIVE_MAINTENANCE_PLAN: &str = source_predicate!(
    "asset_native_maintenance_plan",
    source_purchase_preventive!("asset_native_maintenance_plan.company_id")
);
const PLAN_PRED_RECORD_OPEN: &str = source_predicate!("asset_record_source", "TRUE");
const PLAN_PRED_S_OPEN: &str = source_predicate!("s", "TRUE");
const PLAN_PRED_NATIVE_ASSET_OPEN: &str = source_predicate!("asset_native_asset", "TRUE");
const PLAN_PRED_NATIVE_MAINTENANCE_WORK_OPEN: &str =
    source_predicate!("asset_native_maintenance_work", "TRUE");
const PLAN_PRED_NATIVE_MAINTENANCE_PLAN_OPEN: &str =
    source_predicate!("asset_native_maintenance_plan", "TRUE");
const PLAN_VISIBLE_RECORDS_ASSET: &str = source_visible!(
    "operational_assets",
    "asset_native_asset",
    "workspace_records.id",
    "workspace_records.company_id",
    source_predicate!(
        "asset_native_asset",
        source_purchase_base!("asset_native_asset.company_id")
    )
);
const PLAN_VISIBLE_RECORDS_MAINTENANCE_WORK: &str = source_visible!(
    "maintenance_work_orders",
    "asset_native_maintenance_work",
    "workspace_records.id",
    "workspace_records.company_id",
    source_predicate!(
        "asset_native_maintenance_work",
        source_purchase_base!("asset_native_maintenance_work.company_id")
    )
);
const PLAN_VISIBLE_RECORDS_MAINTENANCE_PLAN: &str = source_visible!(
    "maintenance_preventive_plans",
    "asset_native_maintenance_plan",
    "workspace_records.id",
    "workspace_records.company_id",
    source_predicate!(
        "asset_native_maintenance_plan",
        source_purchase_preventive!("asset_native_maintenance_plan.company_id")
    )
);
const PLAN_VISIBLE_STAFF_ASSET: &str = source_visible!(
    "operational_assets",
    "asset_native_asset",
    "staff_notifications.record_id",
    "staff_notifications.company_id",
    source_predicate!(
        "asset_native_asset",
        source_purchase_base!("asset_native_asset.company_id")
    )
);
const PLAN_VISIBLE_STAFF_MAINTENANCE_WORK: &str = source_visible!(
    "maintenance_work_orders",
    "asset_native_maintenance_work",
    "staff_notifications.record_id",
    "staff_notifications.company_id",
    source_predicate!(
        "asset_native_maintenance_work",
        source_purchase_base!("asset_native_maintenance_work.company_id")
    )
);
const PLAN_VISIBLE_STAFF_MAINTENANCE_PLAN: &str = source_visible!(
    "maintenance_preventive_plans",
    "asset_native_maintenance_plan",
    "staff_notifications.record_id",
    "staff_notifications.company_id",
    source_predicate!(
        "asset_native_maintenance_plan",
        source_purchase_preventive!("asset_native_maintenance_plan.company_id")
    )
);
const PLAN_VISIBLE_INBOX_ASSET: &str = source_visible!(
    "operational_assets",
    "asset_native_asset",
    "e.source_id",
    "e.company_id",
    source_predicate!(
        "asset_native_asset",
        source_purchase_base!("asset_native_asset.company_id")
    )
);
const PLAN_VISIBLE_INBOX_MAINTENANCE_WORK: &str = source_visible!(
    "maintenance_work_orders",
    "asset_native_maintenance_work",
    "e.source_id",
    "e.company_id",
    source_predicate!(
        "asset_native_maintenance_work",
        source_purchase_base!("asset_native_maintenance_work.company_id")
    )
);
const PLAN_VISIBLE_INBOX_MAINTENANCE_PLAN: &str = source_visible!(
    "maintenance_preventive_plans",
    "asset_native_maintenance_plan",
    "e.source_id",
    "e.company_id",
    source_predicate!(
        "asset_native_maintenance_plan",
        source_purchase_preventive!("asset_native_maintenance_plan.company_id")
    )
);
const PLAN_DENIED_RECORDS_ASSET: &str = source_visible!(
    "operational_assets",
    "asset_native_asset",
    "workspace_records.id",
    "workspace_records.company_id",
    "FALSE"
);
const PLAN_DENIED_RECORDS_MAINTENANCE_WORK: &str = source_visible!(
    "maintenance_work_orders",
    "asset_native_maintenance_work",
    "workspace_records.id",
    "workspace_records.company_id",
    "FALSE"
);
const PLAN_DENIED_RECORDS_MAINTENANCE_PLAN: &str = source_visible!(
    "maintenance_preventive_plans",
    "asset_native_maintenance_plan",
    "workspace_records.id",
    "workspace_records.company_id",
    "FALSE"
);
const PLAN_DENIED_STAFF_ASSET: &str = source_visible!(
    "operational_assets",
    "asset_native_asset",
    "staff_notifications.record_id",
    "staff_notifications.company_id",
    "FALSE"
);
const PLAN_DENIED_STAFF_MAINTENANCE_WORK: &str = source_visible!(
    "maintenance_work_orders",
    "asset_native_maintenance_work",
    "staff_notifications.record_id",
    "staff_notifications.company_id",
    "FALSE"
);
const PLAN_DENIED_STAFF_MAINTENANCE_PLAN: &str = source_visible!(
    "maintenance_preventive_plans",
    "asset_native_maintenance_plan",
    "staff_notifications.record_id",
    "staff_notifications.company_id",
    "FALSE"
);
const PLAN_DENIED_INBOX_ASSET: &str = source_visible!(
    "operational_assets",
    "asset_native_asset",
    "e.source_id",
    "e.company_id",
    "FALSE"
);
const PLAN_DENIED_INBOX_MAINTENANCE_WORK: &str = source_visible!(
    "maintenance_work_orders",
    "asset_native_maintenance_work",
    "e.source_id",
    "e.company_id",
    "FALSE"
);
const PLAN_DENIED_INBOX_MAINTENANCE_PLAN: &str = source_visible!(
    "maintenance_preventive_plans",
    "asset_native_maintenance_plan",
    "e.source_id",
    "e.company_id",
    "FALSE"
);
const PLAN_ACTUAL_ASSET: &str =
    "EXISTS(SELECT 1 FROM operational_assets actual_asset_source WHERE actual_asset_source.id=workspace_records.id)";
const PLAN_ACTUAL_MAINTENANCE_WORK: &str =
    "EXISTS(SELECT 1 FROM maintenance_work_orders actual_asset_source WHERE actual_asset_source.id=workspace_records.id)";
const PLAN_ACTUAL_MAINTENANCE_PLAN: &str =
    "EXISTS(SELECT 1 FROM maintenance_preventive_plans actual_asset_source WHERE actual_asset_source.id=workspace_records.id)";

macro_rules! predicate_plan {
    ($kind:expr, $caller:literal, $sql:expr, $binds:expr, $cross:expr) => {
        ReadPlan {
            kind: $kind,
            caller: $caller,
            sql: $sql,
            binds: $binds,
            scope: NO_SCOPE,
            cross_owner: $cross,
            authority: EMPTY_AUTHORITY,
        }
    };
}
pub const PLAN_PRED_S_MAINTENANCE_WORK_READ: ReadPlan = predicate_plan!(
    PD_S_MAINTENANCE_WORK,
    "records.asset-source-predicate",
    PLAN_PRED_S_MAINTENANCE_WORK,
    SOURCE_PREDICATE_BINDS,
    &[assignment_read!("s", "records.read"), package_clock!()]
);
pub const PLAN_PRED_S_MAINTENANCE_PLAN_READ: ReadPlan = predicate_plan!(
    PD_S_MAINTENANCE_PLAN,
    "records.asset-source-predicate",
    PLAN_PRED_S_MAINTENANCE_PLAN,
    SOURCE_PREDICATE_BINDS,
    &[assignment_read!("s", "records.read"), package_clock!()]
);
pub const PLAN_PRED_NATIVE_ASSET_READ: ReadPlan = predicate_plan!(
    PD_NATIVE_ASSET,
    "records.asset-source-predicate",
    PLAN_PRED_NATIVE_ASSET,
    SOURCE_PREDICATE_BINDS,
    &[
        assignment_read!("asset_native_asset", "records.read"),
        package_clock!()
    ]
);
pub const PLAN_PRED_NATIVE_MAINTENANCE_WORK_READ: ReadPlan = predicate_plan!(
    PD_NATIVE_MAINTENANCE_WORK,
    "records.asset-source-predicate",
    PLAN_PRED_NATIVE_MAINTENANCE_WORK,
    SOURCE_PREDICATE_BINDS,
    &[
        assignment_read!("asset_native_maintenance_work", "records.read"),
        package_clock!()
    ]
);
pub const PLAN_PRED_NATIVE_MAINTENANCE_PLAN_READ: ReadPlan = predicate_plan!(
    PD_NATIVE_MAINTENANCE_PLAN,
    "records.asset-source-predicate",
    PLAN_PRED_NATIVE_MAINTENANCE_PLAN,
    SOURCE_PREDICATE_BINDS,
    &[
        assignment_read!("asset_native_maintenance_plan", "records.read"),
        package_clock!()
    ]
);
pub const PLAN_PRED_RECORD_OPEN_READ: ReadPlan = predicate_plan!(
    PD_RECORD_OPEN,
    "records.asset-source-predicate",
    PLAN_PRED_RECORD_OPEN,
    SOURCE_PREDICATE_BINDS,
    &[assignment_read!("asset_record_source", "records.read")]
);
pub const PLAN_PRED_S_OPEN_READ: ReadPlan = predicate_plan!(
    PD_S_OPEN,
    "records.asset-source-predicate",
    PLAN_PRED_S_OPEN,
    SOURCE_PREDICATE_BINDS,
    &[assignment_read!("s", "records.read")]
);
pub const PLAN_PRED_NATIVE_ASSET_OPEN_READ: ReadPlan = predicate_plan!(
    PD_NATIVE_ASSET_OPEN,
    "records.asset-source-predicate",
    PLAN_PRED_NATIVE_ASSET_OPEN,
    SOURCE_PREDICATE_BINDS,
    &[assignment_read!("asset_native_asset", "records.read")]
);
pub const PLAN_PRED_NATIVE_MAINTENANCE_WORK_OPEN_READ: ReadPlan = predicate_plan!(
    PD_NATIVE_MAINTENANCE_WORK_OPEN,
    "records.asset-source-predicate",
    PLAN_PRED_NATIVE_MAINTENANCE_WORK_OPEN,
    SOURCE_PREDICATE_BINDS,
    &[assignment_read!("asset_native_maintenance_work", "records.read")]
);
pub const PLAN_PRED_NATIVE_MAINTENANCE_PLAN_OPEN_READ: ReadPlan = predicate_plan!(
    PD_NATIVE_MAINTENANCE_PLAN_OPEN,
    "records.asset-source-predicate",
    PLAN_PRED_NATIVE_MAINTENANCE_PLAN_OPEN,
    SOURCE_PREDICATE_BINDS,
    &[assignment_read!("asset_native_maintenance_plan", "records.read")]
);
pub const PLAN_VISIBLE_RECORDS_ASSET_READ: ReadPlan = predicate_plan!(
    PD_VISIBLE_RECORDS_ASSET,
    "records.asset-source-visible",
    PLAN_VISIBLE_RECORDS_ASSET,
    SOURCE_PREDICATE_BINDS,
    &[
        assignment_read!("asset_native_asset", "records.read"),
        package_clock!()
    ]
);
pub const PLAN_VISIBLE_RECORDS_MAINTENANCE_WORK_READ: ReadPlan = predicate_plan!(
    PD_VISIBLE_RECORDS_MAINTENANCE_WORK,
    "records.asset-source-visible",
    PLAN_VISIBLE_RECORDS_MAINTENANCE_WORK,
    SOURCE_PREDICATE_BINDS,
    &[
        assignment_read!("asset_native_maintenance_work", "records.read"),
        package_clock!()
    ]
);
pub const PLAN_VISIBLE_RECORDS_MAINTENANCE_PLAN_READ: ReadPlan = predicate_plan!(
    PD_VISIBLE_RECORDS_MAINTENANCE_PLAN,
    "records.asset-source-visible",
    PLAN_VISIBLE_RECORDS_MAINTENANCE_PLAN,
    SOURCE_PREDICATE_BINDS,
    &[
        assignment_read!("asset_native_maintenance_plan", "records.read"),
        package_clock!()
    ]
);
pub const PLAN_VISIBLE_STAFF_ASSET_READ: ReadPlan = predicate_plan!(
    PD_VISIBLE_STAFF_ASSET,
    "records.asset-source-visible",
    PLAN_VISIBLE_STAFF_ASSET,
    SOURCE_PREDICATE_BINDS,
    &[
        assignment_read!("asset_native_asset", "records.read"),
        package_clock!()
    ]
);
pub const PLAN_VISIBLE_STAFF_MAINTENANCE_WORK_READ: ReadPlan = predicate_plan!(
    PD_VISIBLE_STAFF_MAINTENANCE_WORK,
    "records.asset-source-visible",
    PLAN_VISIBLE_STAFF_MAINTENANCE_WORK,
    SOURCE_PREDICATE_BINDS,
    &[
        assignment_read!("asset_native_maintenance_work", "records.read"),
        package_clock!()
    ]
);
pub const PLAN_VISIBLE_STAFF_MAINTENANCE_PLAN_READ: ReadPlan = predicate_plan!(
    PD_VISIBLE_STAFF_MAINTENANCE_PLAN,
    "records.asset-source-visible",
    PLAN_VISIBLE_STAFF_MAINTENANCE_PLAN,
    SOURCE_PREDICATE_BINDS,
    &[
        assignment_read!("asset_native_maintenance_plan", "records.read"),
        package_clock!()
    ]
);
pub const PLAN_VISIBLE_INBOX_ASSET_READ: ReadPlan = predicate_plan!(
    PD_VISIBLE_INBOX_ASSET,
    "records.asset-source-visible",
    PLAN_VISIBLE_INBOX_ASSET,
    SOURCE_PREDICATE_BINDS,
    &[
        assignment_read!("asset_native_asset", "records.read"),
        package_clock!()
    ]
);
pub const PLAN_VISIBLE_INBOX_MAINTENANCE_WORK_READ: ReadPlan = predicate_plan!(
    PD_VISIBLE_INBOX_MAINTENANCE_WORK,
    "records.asset-source-visible",
    PLAN_VISIBLE_INBOX_MAINTENANCE_WORK,
    SOURCE_PREDICATE_BINDS,
    &[
        assignment_read!("asset_native_maintenance_work", "records.read"),
        package_clock!()
    ]
);
pub const PLAN_VISIBLE_INBOX_MAINTENANCE_PLAN_READ: ReadPlan = predicate_plan!(
    PD_VISIBLE_INBOX_MAINTENANCE_PLAN,
    "records.asset-source-visible",
    PLAN_VISIBLE_INBOX_MAINTENANCE_PLAN,
    SOURCE_PREDICATE_BINDS,
    &[
        assignment_read!("asset_native_maintenance_plan", "records.read"),
        package_clock!()
    ]
);
pub const PLAN_DENIED_RECORDS_ASSET_READ: ReadPlan = predicate_plan!(
    PD_DENIED_RECORDS_ASSET,
    "records.asset-source-denied",
    PLAN_DENIED_RECORDS_ASSET,
    &[],
    &[]
);
pub const PLAN_DENIED_RECORDS_MAINTENANCE_WORK_READ: ReadPlan = predicate_plan!(
    PD_DENIED_RECORDS_MAINTENANCE_WORK,
    "records.asset-source-denied",
    PLAN_DENIED_RECORDS_MAINTENANCE_WORK,
    &[],
    &[]
);
pub const PLAN_DENIED_RECORDS_MAINTENANCE_PLAN_READ: ReadPlan = predicate_plan!(
    PD_DENIED_RECORDS_MAINTENANCE_PLAN,
    "records.asset-source-denied",
    PLAN_DENIED_RECORDS_MAINTENANCE_PLAN,
    &[],
    &[]
);
pub const PLAN_DENIED_STAFF_ASSET_READ: ReadPlan = predicate_plan!(
    PD_DENIED_STAFF_ASSET,
    "records.asset-source-denied",
    PLAN_DENIED_STAFF_ASSET,
    &[],
    &[]
);
pub const PLAN_DENIED_STAFF_MAINTENANCE_WORK_READ: ReadPlan = predicate_plan!(
    PD_DENIED_STAFF_MAINTENANCE_WORK,
    "records.asset-source-denied",
    PLAN_DENIED_STAFF_MAINTENANCE_WORK,
    &[],
    &[]
);
pub const PLAN_DENIED_STAFF_MAINTENANCE_PLAN_READ: ReadPlan = predicate_plan!(
    PD_DENIED_STAFF_MAINTENANCE_PLAN,
    "records.asset-source-denied",
    PLAN_DENIED_STAFF_MAINTENANCE_PLAN,
    &[],
    &[]
);
pub const PLAN_DENIED_INBOX_ASSET_READ: ReadPlan = predicate_plan!(
    PD_DENIED_INBOX_ASSET,
    "records.asset-source-denied",
    PLAN_DENIED_INBOX_ASSET,
    &[],
    &[]
);
pub const PLAN_DENIED_INBOX_MAINTENANCE_WORK_READ: ReadPlan = predicate_plan!(
    PD_DENIED_INBOX_MAINTENANCE_WORK,
    "records.asset-source-denied",
    PLAN_DENIED_INBOX_MAINTENANCE_WORK,
    &[],
    &[]
);
pub const PLAN_DENIED_INBOX_MAINTENANCE_PLAN_READ: ReadPlan = predicate_plan!(
    PD_DENIED_INBOX_MAINTENANCE_PLAN,
    "records.asset-source-denied",
    PLAN_DENIED_INBOX_MAINTENANCE_PLAN,
    &[],
    &[]
);
pub const PLAN_ACTUAL_ASSET_READ: ReadPlan = predicate_plan!(
    PD_ACTUAL_ASSET,
    "records.asset-source-actual",
    PLAN_ACTUAL_ASSET,
    &[],
    &[]
);
pub const PLAN_ACTUAL_MAINTENANCE_WORK_READ: ReadPlan = predicate_plan!(
    PD_ACTUAL_MAINTENANCE_WORK,
    "records.asset-source-actual",
    PLAN_ACTUAL_MAINTENANCE_WORK,
    &[],
    &[]
);
pub const PLAN_ACTUAL_MAINTENANCE_PLAN_READ: ReadPlan = predicate_plan!(
    PD_ACTUAL_MAINTENANCE_PLAN,
    "records.asset-source-actual",
    PLAN_ACTUAL_MAINTENANCE_PLAN,
    &[],
    &[]
);

/// Embedded predicate fragments in stable wire order.
pub const PREDICATES: &[ReadPlan] = &[
    PLAN_PRED_S_MAINTENANCE_WORK_READ,
    PLAN_PRED_S_MAINTENANCE_PLAN_READ,
    PLAN_PRED_NATIVE_ASSET_READ,
    PLAN_PRED_NATIVE_MAINTENANCE_WORK_READ,
    PLAN_PRED_NATIVE_MAINTENANCE_PLAN_READ,
    PLAN_PRED_RECORD_OPEN_READ,
    PLAN_PRED_S_OPEN_READ,
    PLAN_PRED_NATIVE_ASSET_OPEN_READ,
    PLAN_PRED_NATIVE_MAINTENANCE_WORK_OPEN_READ,
    PLAN_PRED_NATIVE_MAINTENANCE_PLAN_OPEN_READ,
    PLAN_VISIBLE_RECORDS_ASSET_READ,
    PLAN_VISIBLE_RECORDS_MAINTENANCE_WORK_READ,
    PLAN_VISIBLE_RECORDS_MAINTENANCE_PLAN_READ,
    PLAN_VISIBLE_STAFF_ASSET_READ,
    PLAN_VISIBLE_STAFF_MAINTENANCE_WORK_READ,
    PLAN_VISIBLE_STAFF_MAINTENANCE_PLAN_READ,
    PLAN_VISIBLE_INBOX_ASSET_READ,
    PLAN_VISIBLE_INBOX_MAINTENANCE_WORK_READ,
    PLAN_VISIBLE_INBOX_MAINTENANCE_PLAN_READ,
    PLAN_DENIED_RECORDS_ASSET_READ,
    PLAN_DENIED_RECORDS_MAINTENANCE_WORK_READ,
    PLAN_DENIED_RECORDS_MAINTENANCE_PLAN_READ,
    PLAN_DENIED_STAFF_ASSET_READ,
    PLAN_DENIED_STAFF_MAINTENANCE_WORK_READ,
    PLAN_DENIED_STAFF_MAINTENANCE_PLAN_READ,
    PLAN_DENIED_INBOX_ASSET_READ,
    PLAN_DENIED_INBOX_MAINTENANCE_WORK_READ,
    PLAN_DENIED_INBOX_MAINTENANCE_PLAN_READ,
    PLAN_ACTUAL_ASSET_READ,
    PLAN_ACTUAL_MAINTENANCE_WORK_READ,
    PLAN_ACTUAL_MAINTENANCE_PLAN_READ,
];

/// The closed read registry, in stable wire order.
pub const PLANS: &[ReadPlan] = &[
    PLAN_PACKAGE_CLOCK_READ,
    PLAN_FS_SOURCE_ROWS_READ,
    PLAN_FS_IMAGE_READ,
    PLAN_ASSET_SOURCES_READ,
    PLAN_LINKS_READ,
    PLAN_OBLIGATIONS_BASE_READ,
    PLAN_OBLIGATIONS_PREVENTIVE_READ,
    PLAN_OBLIGATIONS_PARTS_READ,
    PLAN_ATTACHMENT_DESCRIPTOR_READ,
    PLAN_FINANCIAL_PHYSICAL_SOURCE_READ,
    PLAN_FINANCIAL_PHYSICAL_LINKS_READ,
    PLAN_METRIC_PERMISSION_READ,
    PLAN_METRIC_SOURCE_OPEN_ASSETS_READ,
    PLAN_METRIC_SOURCE_OPEN_WORK_READ,
    PLAN_METRIC_SOURCE_ENFORCED_ASSETS_READ,
    PLAN_METRIC_SOURCE_ENFORCED_WORK_READ,
    PLAN_PURCHASE_PERMISSION_READ_READ,
    PLAN_PURCHASE_PERMISSION_WRITE_READ,
    PLAN_ASSET_EXISTS_READ,
    PLAN_WORK_EXISTS_READ,
    PLAN_PLAN_EXISTS_READ,
    PLAN_RECORD_ASSET_SOURCE_READ,
    PLAN_RECORD_WORK_SOURCE_READ,
    PLAN_RECORD_PLAN_SOURCE_READ,
    PLAN_OWNER_SOURCE_READ,
    PLAN_OWNER_FILE_SOURCE_READ,
    PLAN_WORK_OWNER_SOURCE_READ,
    PLAN_WORK_OWNER_FILE_SOURCE_READ,
    PLAN_PLAN_OWNER_SOURCE_READ,
    PLAN_PLAN_OWNER_FILE_SOURCE_READ,
    PLAN_RD_EXEC_METRIC_IN_SERVICE_OPEN_DEFAULT_READ,
    PLAN_RD_EXEC_METRIC_IN_SERVICE_OPEN_BRANCH_READ,
    PLAN_RD_EXEC_METRIC_IN_SERVICE_OPEN_DEPARTMENT_READ,
    PLAN_RD_EXEC_METRIC_IN_SERVICE_ENFORCED_DEFAULT_READ,
    PLAN_RD_EXEC_METRIC_IN_SERVICE_ENFORCED_BRANCH_READ,
    PLAN_RD_EXEC_METRIC_IN_SERVICE_ENFORCED_DEPARTMENT_READ,
    PLAN_RD_EXEC_METRIC_RETIREMENTS_OPEN_DEFAULT_READ,
    PLAN_RD_EXEC_METRIC_RETIREMENTS_OPEN_BRANCH_READ,
    PLAN_RD_EXEC_METRIC_RETIREMENTS_OPEN_RETIRED_READ,
    PLAN_RD_EXEC_METRIC_RETIREMENTS_ENFORCED_DEFAULT_READ,
    PLAN_RD_EXEC_METRIC_RETIREMENTS_ENFORCED_BRANCH_READ,
    PLAN_RD_EXEC_METRIC_RETIREMENTS_ENFORCED_RETIRED_READ,
    PLAN_RD_ATTACHMENT_ACTOR_CURRENT_BASE_READ,
    PLAN_RD_ATTACHMENT_ACTOR_CURRENT_AUTHORITY_READ,
    PLAN_RD_ATTACHMENT_ACTOR_CURRENT_HR_READ,
    PLAN_RD_ATTACHMENT_ACTOR_CURRENT_AUTHORITY_HR_READ,
];
pub const GUARDS: &[ReadPlan] = &[
    PLAN_FILE_AUTHORITY_GUARD_READ,
    PLAN_OWNER_SOURCE_GUARD_READ,
    PLAN_OWNER_FILE_SOURCE_GUARD_READ,
    PLAN_WORK_OWNER_SOURCE_GUARD_READ,
    PLAN_WORK_OWNER_FILE_SOURCE_GUARD_READ,
    PLAN_PLAN_OWNER_SOURCE_GUARD_READ,
    PLAN_PLAN_OWNER_FILE_SOURCE_GUARD_READ,
];
pub const LOCKS: &[ReadPlan] = &[
    PLAN_ASSIGNMENT_LOCK,
    PLAN_ATTACHMENT_READ_LOCK,
    PLAN_PACKAGE_OBLIGATION_LOCK,
    PLAN_PURCHASE_LOCK,
    PLAN_FINANCE_ASSET_LOCK,
];

pub fn plan(kind: &str) -> Option<&'static ReadPlan> {
    PLANS
        .iter()
        .chain(GUARDS)
        .chain(LOCKS)
        .chain(PREDICATES)
        .find(|entry| entry.kind == kind)
}

pub fn is_owner_read(kind: &str) -> bool {
    PLANS.iter().any(|entry| entry.kind == kind)
}

pub fn is_owner_guard(kind: &str) -> bool {
    GUARDS.iter().any(|entry| entry.kind == kind)
}

pub fn is_owner_lock(kind: &str) -> bool {
    LOCKS.iter().any(|entry| entry.kind == kind)
}

pub fn is_owner_predicate(kind: &str) -> bool {
    PREDICATES.iter().any(|entry| entry.kind == kind)
}

pub fn kinds() -> impl Iterator<Item = &'static str> {
    PLANS.iter().map(|entry| entry.kind)
}

pub fn guard_kinds() -> impl Iterator<Item = &'static str> {
    GUARDS.iter().map(|entry| entry.kind)
}

pub fn lock_kinds() -> impl Iterator<Item = &'static str> {
    LOCKS.iter().map(|entry| entry.kind)
}

pub fn predicate_kinds() -> impl Iterator<Item = &'static str> {
    PREDICATES.iter().map(|entry| entry.kind)
}

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "ASSETS_READ_PLAN_INVALID",
        "Review the Assets owner read plan.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_registry_has_unique_read_guard_and_lock_kinds() {
        assert_eq!(PLANS.len(), 46);
        assert_eq!(kinds().count(), 46);
        assert_eq!(GUARDS.len(), 7);
        assert_eq!(LOCKS.len(), 5);
        assert_eq!(PREDICATES.len(), 31);
        assert_eq!(predicate_kinds().count(), 31);
        let all = kinds()
            .chain(guard_kinds())
            .chain(lock_kinds())
            .chain(predicate_kinds())
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(all.len(), 89, "kinds must be unique");
        for kind in kinds() {
            assert!(plan(kind).is_some(), "{kind}");
            assert!(is_owner_read(kind), "{kind}");
            assert!(!is_owner_guard(kind), "{kind}");
            assert!(!is_owner_lock(kind), "{kind}");
        }
        for kind in guard_kinds() {
            assert!(is_owner_guard(kind), "{kind}");
            assert!(!is_owner_read(kind), "{kind}");
        }
        for kind in lock_kinds() {
            assert!(is_owner_lock(kind), "{kind}");
            assert!(!is_owner_read(kind), "{kind}");
        }
        for kind in predicate_kinds() {
            assert!(is_owner_predicate(kind), "{kind}");
            assert!(!is_owner_read(kind), "{kind}");
            assert!(!is_owner_guard(kind), "{kind}");
            assert!(!is_owner_lock(kind), "{kind}");
        }
        assert_eq!(plan("bogus.read"), None);
        assert!(!is_owner_read("asset-write"));
    }

    #[test]
    fn retired_guards_and_locks_keep_their_exact_bytes() {
        assert_eq!(
            plan(GD_FILE_AUTHORITY).unwrap().sql,
            PLAN_FILE_AUTHORITY_GUARD
        );
        assert!(PLAN_FILE_AUTHORITY_GUARD.starts_with("(SELECT EXISTS("));
        assert!(PLAN_OWNER_SOURCE_GUARD.ends_with(")=?"));
        assert_eq!(PLAN_OWNER_SOURCE_GUARD.matches('?').count(), 7);
        assert_eq!(PLAN_OWNER_FILE_SOURCE_GUARD.matches('?').count(), 7);
        assert_eq!(
            plan(LK_ASSIGNMENT).unwrap().sql,
            "SELECT id FROM assignments WHERE id=? AND company_id=? FOR SHARE"
        );
        for entry in LOCKS.iter().filter(|entry| entry.kind != LK_ASSIGNMENT) {
            assert!(entry.sql.starts_with("LOCK TABLE "), "{}", entry.kind);
            assert!(entry.binds.is_empty(), "{}", entry.kind);
        }
    }

    #[test]
    fn plans_are_select_only_and_bind_counts_match() {
        // The three obligation variants share one statement body.
        for entry in PLANS {
            let sql = entry.sql;
            assert!(sql.starts_with("SELECT ") || sql.starts_with("WITH "), "{}", entry.kind);
            assert!(!sql.contains(';'), "{}", entry.kind);
            for banned in ["INSERT", "UPDATE ", "DELETE", "FOR UPDATE", "503"] {
                assert!(!sql.contains(banned), "{} contains {banned}", entry.kind);
            }
            assert_eq!(
                sql.matches('?').count(),
                entry.binds.len(),
                "{} bind count",
                entry.kind
            );
            assert!(!entry.caller.is_empty(), "{}", entry.kind);
            assert!(!entry.authority.is_empty(), "{}", entry.kind);
            for fragment in entry.cross_owner {
                assert!(sql.contains(fragment), "{} missing {fragment}", entry.kind);
            }
        }
    }

    #[test]
    fn clock_plan_carries_the_cross_owner_scalar_without_binds() {
        let clock = plan(RD_PACKAGE_CLOCK).expect("clock plan");
        assert_eq!(
            clock.sql,
            concat!("SELECT ", package_clock!(), " now_ms")
        );
        assert!(clock.sql.contains(package_clock!()));
        assert!(clock.binds.is_empty());
        assert!(clock.cross_owner.contains(&package_clock!()));
    }

    #[test]
    fn attachment_witness_retains_scoped_plan_sql() {
        assert_eq!(
            PLAN_FS_IMAGE,
            "SELECT to_jsonb(source)::text image FROM operational_assets source WHERE source.id=? AND source.company_id=?"
        );
        assert_eq!(
            field_service_asset_attachment_source_sql!("$1", "$2"),
            "SELECT to_jsonb(source)::text image FROM operational_assets source WHERE source.id=$1 AND source.company_id=$2"
        );
        assert_eq!(PLAN_FS_IMAGE_READ.binds, [BindField::AssetId, BindField::CompanyId]);
    }


    #[test]
    fn retired_read_guard_and_source_plans_are_byte_exact() {
        assert_eq!(PLAN_FINANCIAL_PHYSICAL_SOURCE, "WITH physical AS MATERIALIZED(SELECT a.* FROM operational_assets a WHERE a.company_id=? AND a.finance_asset_id=?)\n SELECT jsonb_build_object('assets',(SELECT jsonb_agg(to_jsonb(a) ORDER BY a.id) FROM physical a),'events',(SELECT jsonb_agg(to_jsonb(e) ORDER BY e.id) FROM operational_asset_events e JOIN physical a ON a.id=e.asset_id),'links',(SELECT jsonb_agg(to_jsonb(l) ORDER BY l.id) FROM operational_asset_finance_links l WHERE l.finance_asset_id=?),'work',(SELECT jsonb_agg(to_jsonb(w) ORDER BY w.id) FROM maintenance_work_orders w JOIN physical a ON a.id=w.asset_id))::text image,\n  EXISTS(SELECT 1 FROM operational_asset_finance_links l LEFT JOIN physical a ON a.id=l.asset_id WHERE l.finance_asset_id=? AND a.id IS NULL)\n  OR EXISTS(SELECT 1 FROM maintenance_work_orders w JOIN physical a ON a.id=w.asset_id WHERE w.company_id<>a.company_id) invalid");
        assert_eq!(PLAN_FINANCIAL_PHYSICAL_LINKS, "SELECT id,code,name,lifecycle_status status,version FROM operational_assets WHERE company_id=? AND finance_asset_id=? AND (?::text IS NULL OR branch_id=?) AND (?::text IS NULL OR department_id=?) ORDER BY id");
        assert_eq!(PLAN_ATTACHMENT_DESCRIPTOR, "SELECT company_id,branch_id AS branch_id,department_id AS department_id,version AS version FROM operational_assets WHERE id=? AND company_id=?");
        assert_eq!(PLAN_METRIC_PERMISSION, "SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_metric_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_metric_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_metric_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) asset_metric_scope");
        assert_eq!(PLAN_PURCHASE_PERMISSION_WRITE, "SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=assets_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.write')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=assets_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=assets_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) assets_scope");
        assert_eq!(PLAN_OWNER_SOURCE, "SELECT jsonb_build_object('asset',to_jsonb(r),'finance',to_jsonb(f),'links',(SELECT jsonb_agg(to_jsonb(link) ORDER BY link.id) FROM operational_asset_finance_links link WHERE link.asset_id=r.id))::text image FROM operational_assets r LEFT JOIN finance_assets f ON f.id=r.finance_asset_id AND f.company_id=r.company_id WHERE r.id=? AND r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?)");
        assert_eq!(PLAN_OWNER_FILE_SOURCE, "SELECT jsonb_build_object('asset',to_jsonb(r)-'version'-'updated_at','finance',to_jsonb(f),'links',(SELECT jsonb_agg(to_jsonb(link) ORDER BY link.id) FROM operational_asset_finance_links link WHERE link.asset_id=r.id))::text image FROM operational_assets r LEFT JOIN finance_assets f ON f.id=r.finance_asset_id AND f.company_id=r.company_id WHERE r.id=? AND r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?)");
        assert_eq!(PLAN_FILE_AUTHORITY_GUARD, "(SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_file_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.write')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_file_scope.department_id)) FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) asset_file_scope)");
    }

    #[test]
    fn company_scoped_full_table_and_exists_plans_bind_company() {
        for kind in [
            RD_FS_ASSET_SOURCE_ROWS,
            RD_PKG_ASSET_SOURCES,
            RD_PKG_LINKS,
            RD_METRIC_SOURCE_OPEN_ASSETS,
            RD_METRIC_SOURCE_OPEN_WORK,
        ] {
            let entry = plan(kind).unwrap();
            assert_eq!(entry.binds, [BindField::CompanyId], "{kind}");
            assert_eq!(entry.sql.matches('?').count(), 1, "{kind}");
            assert!(entry.sql.contains("company_id=?"), "{kind}");
            assert!(entry.scope.company, "{kind}");
        }
        for (kind, table) in [
            (RD_ASSET_EXISTS, "operational_assets"),
            (RD_WORK_EXISTS, "maintenance_work_orders"),
            (RD_PLAN_EXISTS, "maintenance_preventive_plans"),
        ] {
            let entry = plan(kind).unwrap();
            assert_eq!(
                entry.sql,
                format!("SELECT 1 FROM {table} WHERE id=? AND company_id=?"),
                "{kind}"
            );
            assert_eq!(
                entry.binds,
                [BindField::TargetId, BindField::CompanyId],
                "{kind}"
            );
            assert!(entry.scope.company, "{kind}");
        }
        assert!(plan(RD_PKG_LINKS)
            .unwrap()
            .sql
            .contains("JOIN operational_assets asset ON asset.id=link.asset_id"));
        assert!(plan(RD_FS_ASSET_SOURCE_ROWS)
            .unwrap()
            .sql
            .ends_with("WHERE company_id=?"));
    }

    #[test]
    fn record_source_reads_are_byte_exact_and_bind_in_scope_order() {
        for (plan, table) in [
            (PLAN_RECORD_ASSET_SOURCE_READ, "operational_assets"),
            (PLAN_RECORD_WORK_SOURCE_READ, "maintenance_work_orders"),
            (PLAN_RECORD_PLAN_SOURCE_READ, "maintenance_preventive_plans"),
        ] {
            let expected = format!(
                "SELECT 1 FROM {table} asset_record_source WHERE id=? AND asset_record_source.company_id=? AND (?::text IS NULL OR asset_record_source.branch_id=?) AND (?::text IS NULL OR asset_record_source.department_id=?) AND {} AND TRUE",
                assignment_read!("asset_record_source", "records.read")
            );
            assert_eq!(plan.sql, expected, "{}", plan.kind);
            assert_eq!(plan.binds, RECORD_SOURCE_BINDS, "{}", plan.kind);
            assert_eq!(plan.sql.matches('?').count(), 9, "{}", plan.kind);
            assert_eq!(plan.binds.len(), 9, "{}", plan.kind);
            assert!(plan
                .cross_owner
                .contains(&assignment_read!("asset_record_source", "records.read")));
        }
        assert_eq!(plan(RD_RECORD_ASSET_SOURCE).unwrap().kind, RD_RECORD_ASSET_SOURCE);
        assert_eq!(plan(RD_RECORD_WORK_SOURCE).unwrap().kind, RD_RECORD_WORK_SOURCE);
        assert_eq!(plan(RD_RECORD_PLAN_SOURCE).unwrap().kind, RD_RECORD_PLAN_SOURCE);
    }

    #[test]
    fn maintenance_owner_source_plans_are_byte_exact() {
        let eligible = "EXISTS(SELECT 1 FROM assignments assignment JOIN hr_people person ON person.user_id=assignment.user_id AND person.company_id=assignment.company_id JOIN hr_engagements engagement ON engagement.person_id=person.id AND engagement.company_id=person.company_id WHERE assignment.company_id=r.company_id AND assignment.user_id=r.owner_id AND iam_assignment_active(assignment.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(assignment.user_id,assignment.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(assignment.role,assignment.company_id,'records.write') AND (assignment.scope_kind='holding' OR assignment.scope_kind='branch' AND assignment.scope_node_id=r.branch_id OR assignment.scope_kind='department' AND assignment.scope_node_id=r.department_id) AND person.status='active' AND person.merged_into_id IS NULL AND engagement.status='active' AND engagement.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD') AND (engagement.end_date IS NULL OR engagement.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')))";
        for (entry, table, record) in [
            (PLAN_WORK_OWNER_SOURCE_READ, "maintenance_work_orders", "to_jsonb(r)"),
            (PLAN_WORK_OWNER_FILE_SOURCE_READ, "maintenance_work_orders", "to_jsonb(r)-'version'-'updated_at'"),
            (PLAN_PLAN_OWNER_SOURCE_READ, "maintenance_preventive_plans", "to_jsonb(r)"),
            (PLAN_PLAN_OWNER_FILE_SOURCE_READ, "maintenance_preventive_plans", "to_jsonb(r)-'version'-'updated_at'"),
        ] {
            let expected = format!(
                "SELECT jsonb_build_object('record',{record},'asset',to_jsonb(a),'ownerEligible',{eligible})::text image FROM {table} r JOIN operational_assets a ON a.id=r.asset_id AND a.company_id=r.company_id AND a.branch_id=r.branch_id AND a.department_id IS NOT DISTINCT FROM r.department_id WHERE r.id=? AND r.company_id=? AND (?::text IS NULL OR r.branch_id=?) AND (?::text IS NULL OR r.department_id=?)"
            );
            assert_eq!(entry.sql, expected, "{}", entry.kind);
            assert_eq!(entry.binds, MAINTENANCE_OWNER_BINDS, "{}", entry.kind);
            assert_eq!(entry.sql.matches('?').count(), 6, "{}", entry.kind);
            assert!(is_owner_read(entry.kind), "{}", entry.kind);
        }
        for entry in [
            PLAN_WORK_OWNER_SOURCE_GUARD_READ,
            PLAN_WORK_OWNER_FILE_SOURCE_GUARD_READ,
            PLAN_PLAN_OWNER_SOURCE_GUARD_READ,
            PLAN_PLAN_OWNER_FILE_SOURCE_GUARD_READ,
        ] {
            assert!(entry.sql.starts_with('(') && entry.sql.ends_with(")=?"), "{}", entry.kind);
            assert_eq!(entry.sql.matches('?').count(), 7, "{}", entry.kind);
            assert_eq!(entry.binds, MAINTENANCE_OWNER_GUARD_BINDS, "{}", entry.kind);
            assert!(is_owner_guard(entry.kind), "{}", entry.kind);
        }
        assert_eq!(maintenance_owner_eligible!(), eligible);
    }

    #[test]
    fn obligation_variants_share_one_authority_body() {
        assert_ne!(PLAN_OBLIGATIONS_BASE, PLAN_OBLIGATIONS_PREVENTIVE);
        assert_eq!(PLAN_OBLIGATIONS_BASE, PLAN_OBLIGATIONS_PARTS);
    }

    #[test]
    fn executive_in_service_metric_plans_bind_scope_in_order() {
        let open: &[BindField] = &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId];
        let enforced: &[BindField] = &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId];
        for (kind, binds) in [
            (RD_EXEC_METRIC_IN_SERVICE_OPEN_DEFAULT, open),
            (RD_EXEC_METRIC_IN_SERVICE_OPEN_BRANCH, open),
            (RD_EXEC_METRIC_IN_SERVICE_OPEN_DEPARTMENT, open),
            (RD_EXEC_METRIC_IN_SERVICE_ENFORCED_DEFAULT, enforced),
            (RD_EXEC_METRIC_IN_SERVICE_ENFORCED_BRANCH, enforced),
            (RD_EXEC_METRIC_IN_SERVICE_ENFORCED_DEPARTMENT, enforced),
        ] {
            let entry = plan(kind).unwrap();
            assert_eq!(entry.binds, binds, "{kind}");
            assert!(entry.sql.contains("AND a.lifecycle_status='in_service'"), "{kind}");
            assert!(entry.sql.ends_with(" GROUP BY 1 ORDER BY 1"), "{kind}");
            for fragment in entry.cross_owner { assert!(entry.sql.contains(fragment), "{kind} missing {fragment}"); }
        }
        assert!(plan(RD_EXEC_METRIC_IN_SERVICE_OPEN_DEFAULT).unwrap().sql.contains("SELECT a.condition label"));
        assert!(plan(RD_EXEC_METRIC_IN_SERVICE_OPEN_BRANCH).unwrap().sql.contains("'Company-wide')"));
        assert!(plan(RD_EXEC_METRIC_IN_SERVICE_OPEN_DEPARTMENT).unwrap().sql.contains("'Unassigned')"));
        assert!(plan(RD_EXEC_METRIC_IN_SERVICE_OPEN_DEFAULT).unwrap().sql.contains("(SELECT * FROM operational_assets) a"));
        assert!(plan(RD_EXEC_METRIC_IN_SERVICE_ENFORCED_DEFAULT).unwrap().sql.contains("asset_metric_owned"));
        assert!(plan(RD_EXEC_METRIC_IN_SERVICE_ENFORCED_DEFAULT).unwrap().sql.contains(assignment_read!("asset_metric_owned", "records.read")));
    }

    #[test]
    fn executive_retirements_plans_bind_scope_and_range_in_order() {
        let open: &[BindField] = &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::FromMs, BindField::ToMs];
        let enforced: &[BindField] = &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::DepartmentId, BindField::DepartmentId, BindField::FromMs, BindField::ToMs];
        for (kind, binds) in [
            (RD_EXEC_METRIC_RETIREMENTS_OPEN_DEFAULT, open),
            (RD_EXEC_METRIC_RETIREMENTS_OPEN_BRANCH, open),
            (RD_EXEC_METRIC_RETIREMENTS_OPEN_RETIRED, open),
            (RD_EXEC_METRIC_RETIREMENTS_ENFORCED_DEFAULT, enforced),
            (RD_EXEC_METRIC_RETIREMENTS_ENFORCED_BRANCH, enforced),
            (RD_EXEC_METRIC_RETIREMENTS_ENFORCED_RETIRED, enforced),
        ] {
            let entry = plan(kind).unwrap();
            assert_eq!(entry.binds, binds, "{kind}");
            assert!(entry.sql.contains("operational_asset_events e"), "{kind}");
            assert!(entry.sql.contains("e.action IN ('retire','retire-approve')"), "{kind}");
            assert!(entry.sql.contains("AND e.created_at>=? AND e.created_at<?"), "{kind}");
            for fragment in entry.cross_owner { assert!(entry.sql.contains(fragment), "{kind} missing {fragment}"); }
        }
        assert!(plan(RD_EXEC_METRIC_RETIREMENTS_OPEN_DEFAULT).unwrap().sql.contains("to_char(to_timestamp(e.created_at/1000.0)"));
        assert!(plan(RD_EXEC_METRIC_RETIREMENTS_OPEN_BRANCH).unwrap().sql.contains("'Company-wide')"));
        assert!(plan(RD_EXEC_METRIC_RETIREMENTS_OPEN_RETIRED).unwrap().sql.contains("'Retired assets'"));
        assert!(plan(RD_EXEC_METRIC_RETIREMENTS_ENFORCED_DEFAULT).unwrap().sql.contains("asset_metric_owned"));
    }

    #[test]
    fn attachment_actor_current_plans_bind_nullable_and_required_channels_in_order() {
        let base: &[BindField] = &[BindField::CompanyId, BindField::BranchId, BindField::DepartmentId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentVersion, BindField::AssignmentVersion, BindField::RoleRevision, BindField::RoleRevision, BindField::SessionId, BindField::CompanyId, BindField::UserId, BindField::IdentityVersion, BindField::CompanyId, BindField::UserId, BindField::IdentityVersion, BindField::EmergencyUntil, BindField::EmergencyUntil];
        let authority: &[BindField] = &[BindField::CompanyId, BindField::BranchId, BindField::DepartmentId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentVersion, BindField::AssignmentVersion, BindField::RoleRevision, BindField::RoleRevision, BindField::SessionId, BindField::CompanyId, BindField::UserId, BindField::IdentityVersion, BindField::CompanyId, BindField::UserId, BindField::IdentityVersion, BindField::EmergencyUntil, BindField::EmergencyUntil, BindField::SessionId, BindField::CompanyId, BindField::UserId, BindField::AssignmentId, BindField::Revision, BindField::AssignmentVersion];
        let hr: &[BindField] = &[BindField::CompanyId, BindField::BranchId, BindField::DepartmentId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentVersion, BindField::AssignmentVersion, BindField::RoleRevision, BindField::RoleRevision, BindField::SessionId, BindField::CompanyId, BindField::UserId, BindField::IdentityVersion, BindField::CompanyId, BindField::UserId, BindField::IdentityVersion, BindField::EmergencyUntil, BindField::EmergencyUntil, BindField::CompanyId, BindField::CompanyId, BindField::HrAppointmentVersion, BindField::UserId];
        let authority_hr: &[BindField] = &[BindField::CompanyId, BindField::BranchId, BindField::DepartmentId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentVersion, BindField::AssignmentVersion, BindField::RoleRevision, BindField::RoleRevision, BindField::SessionId, BindField::CompanyId, BindField::UserId, BindField::IdentityVersion, BindField::CompanyId, BindField::UserId, BindField::IdentityVersion, BindField::EmergencyUntil, BindField::EmergencyUntil, BindField::SessionId, BindField::CompanyId, BindField::UserId, BindField::AssignmentId, BindField::Revision, BindField::AssignmentVersion, BindField::CompanyId, BindField::CompanyId, BindField::HrAppointmentVersion, BindField::UserId];
        for (kind, binds) in [
            (RD_ATTACHMENT_ACTOR_CURRENT_BASE, base),
            (RD_ATTACHMENT_ACTOR_CURRENT_AUTHORITY, authority),
            (RD_ATTACHMENT_ACTOR_CURRENT_HR, hr),
            (RD_ATTACHMENT_ACTOR_CURRENT_AUTHORITY_HR, authority_hr),
        ] {
            let entry = plan(kind).unwrap();
            assert_eq!(entry.binds, binds, "{kind}");
            assert!(entry.sql.starts_with("SELECT 1 FROM(SELECT ?::text company_id"), "{kind}");
            assert!(entry.sql.contains("workforce_actor_scope"), "{kind}");
            for fragment in entry.cross_owner { assert!(entry.sql.contains(fragment), "{kind} missing {fragment}"); }
        }
        assert!(!plan(RD_ATTACHMENT_ACTOR_CURRENT_BASE).unwrap().sql.contains("active_work_contexts"));
        assert!(plan(RD_ATTACHMENT_ACTOR_CURRENT_AUTHORITY).unwrap().sql.contains("c.revision=? AND c.assignment_version=?"));
        assert!(plan(RD_ATTACHMENT_ACTOR_CURRENT_HR).unwrap().sql.contains("iam_same_person"));
        assert_eq!(plan(RD_ATTACHMENT_ACTOR_CURRENT_BASE).unwrap().sql.matches('?').count(), 19);
        assert_eq!(plan(RD_ATTACHMENT_ACTOR_CURRENT_AUTHORITY).unwrap().sql.matches('?').count(), 25);
        assert_eq!(plan(RD_ATTACHMENT_ACTOR_CURRENT_HR).unwrap().sql.matches('?').count(), 23);
        assert_eq!(plan(RD_ATTACHMENT_ACTOR_CURRENT_AUTHORITY_HR).unwrap().sql.matches('?').count(), 29);
    }

    #[test]
    fn metric_source_plans_are_byte_exact_to_the_retired_typescript_composition() {
        const TS_METRIC: &str = include_str!("../adapters/metric-purchases.ts");
        assert_eq!(plan(RD_METRIC_SOURCE_OPEN_ASSETS).unwrap().sql, "SELECT * FROM operational_assets WHERE company_id=?");
        assert_eq!(plan(RD_METRIC_SOURCE_OPEN_WORK).unwrap().sql, "SELECT * FROM maintenance_work_orders WHERE company_id=?");
        assert_eq!(plan(RD_METRIC_SOURCE_OPEN_ASSETS).unwrap().binds, [BindField::CompanyId]);
        assert_eq!(plan(RD_METRIC_SOURCE_OPEN_WORK).unwrap().binds, [BindField::CompanyId]);
        let enforced_binds: &[BindField] = &[BindField::AssignmentId, BindField::UserId, BindField::Role];
        for kind in [RD_METRIC_SOURCE_ENFORCED_ASSETS, RD_METRIC_SOURCE_ENFORCED_WORK] {
            let entry = plan(kind).unwrap();
            assert_eq!(entry.binds, enforced_binds, "{kind}");
            assert_eq!(entry.sql.matches('?').count(), 3, "{kind}");
            assert!(entry.sql.contains(assignment_read!("asset_metric_owned", "records.read")), "{kind}");
            assert!(entry.sql.contains(package_clock!()), "{kind}");
            assert!(entry.sql.ends_with("purchase.package_version=1)))"), "{kind}");
        }
        // The enforced assets source is byte-identical to the inner source
        // subquery of the frozen enforced executive metric plan; the work
        // variant differs only by its source table.
        let inner = &PLAN_RD_EXEC_METRIC_IN_SERVICE_ENFORCED_DEFAULT[
            PLAN_RD_EXEC_METRIC_IN_SERVICE_ENFORCED_DEFAULT.find("WITH asset_metric_clock").unwrap()
                ..PLAN_RD_EXEC_METRIC_IN_SERVICE_ENFORCED_DEFAULT.find(") a WHERE").unwrap()
        ];
        assert_eq!(plan(RD_METRIC_SOURCE_ENFORCED_ASSETS).unwrap().sql, inner);
        assert_eq!(
            plan(RD_METRIC_SOURCE_ENFORCED_WORK).unwrap().sql,
            inner.replacen("FROM operational_assets asset_metric_owned", "FROM maintenance_work_orders asset_metric_owned", 1)
        );
        // The TypeScript composition is retired: no cross-owner fragment
        // helpers, no clock scalar embedding, no all-rows helper.
        for retired in ["assignmentReadSql", "purchasedCapabilityPredicate", "assetAllRowsSql", "assetProjectionFromSql", "nativeAssetsClockScalar"] {
            assert!(!TS_METRIC.contains(retired), "metric-purchases.ts still composes via {retired}");
        }
        for kind in [RD_METRIC_SOURCE_OPEN_ASSETS, RD_METRIC_SOURCE_OPEN_WORK, RD_METRIC_SOURCE_ENFORCED_ASSETS, RD_METRIC_SOURCE_ENFORCED_WORK] {
            assert!(TS_METRIC.contains(kind), "metric-purchases.ts missing {kind}");
        }
        assert!(TS_METRIC.contains("nativeAssetsPlan"));
    }
    #[test]
    fn record_source_predicate_plans_are_byte_exact() {
        assert_eq!(PLAN_ACTUAL_ASSET, "EXISTS(SELECT 1 FROM operational_assets actual_asset_source WHERE actual_asset_source.id=workspace_records.id)", "actual-asset");
        assert_eq!(PLAN_ACTUAL_MAINTENANCE_PLAN, "EXISTS(SELECT 1 FROM maintenance_preventive_plans actual_asset_source WHERE actual_asset_source.id=workspace_records.id)", "actual-maintenance_plan");
        assert_eq!(PLAN_ACTUAL_MAINTENANCE_WORK, "EXISTS(SELECT 1 FROM maintenance_work_orders actual_asset_source WHERE actual_asset_source.id=workspace_records.id)", "actual-maintenance_work");
        assert_eq!(PLAN_DENIED_INBOX_ASSET, "EXISTS(SELECT 1 FROM operational_assets asset_native_asset WHERE asset_native_asset.id=e.source_id AND asset_native_asset.company_id=e.company_id AND FALSE)", "denied-inbox-asset");
        assert_eq!(PLAN_DENIED_INBOX_MAINTENANCE_PLAN, "EXISTS(SELECT 1 FROM maintenance_preventive_plans asset_native_maintenance_plan WHERE asset_native_maintenance_plan.id=e.source_id AND asset_native_maintenance_plan.company_id=e.company_id AND FALSE)", "denied-inbox-maintenance_plan");
        assert_eq!(PLAN_DENIED_INBOX_MAINTENANCE_WORK, "EXISTS(SELECT 1 FROM maintenance_work_orders asset_native_maintenance_work WHERE asset_native_maintenance_work.id=e.source_id AND asset_native_maintenance_work.company_id=e.company_id AND FALSE)", "denied-inbox-maintenance_work");
        assert_eq!(PLAN_DENIED_RECORDS_ASSET, "EXISTS(SELECT 1 FROM operational_assets asset_native_asset WHERE asset_native_asset.id=workspace_records.id AND asset_native_asset.company_id=workspace_records.company_id AND FALSE)", "denied-records-asset");
        assert_eq!(PLAN_DENIED_RECORDS_MAINTENANCE_PLAN, "EXISTS(SELECT 1 FROM maintenance_preventive_plans asset_native_maintenance_plan WHERE asset_native_maintenance_plan.id=workspace_records.id AND asset_native_maintenance_plan.company_id=workspace_records.company_id AND FALSE)", "denied-records-maintenance_plan");
        assert_eq!(PLAN_DENIED_RECORDS_MAINTENANCE_WORK, "EXISTS(SELECT 1 FROM maintenance_work_orders asset_native_maintenance_work WHERE asset_native_maintenance_work.id=workspace_records.id AND asset_native_maintenance_work.company_id=workspace_records.company_id AND FALSE)", "denied-records-maintenance_work");
        assert_eq!(PLAN_DENIED_STAFF_ASSET, "EXISTS(SELECT 1 FROM operational_assets asset_native_asset WHERE asset_native_asset.id=staff_notifications.record_id AND asset_native_asset.company_id=staff_notifications.company_id AND FALSE)", "denied-staff-asset");
        assert_eq!(PLAN_DENIED_STAFF_MAINTENANCE_PLAN, "EXISTS(SELECT 1 FROM maintenance_preventive_plans asset_native_maintenance_plan WHERE asset_native_maintenance_plan.id=staff_notifications.record_id AND asset_native_maintenance_plan.company_id=staff_notifications.company_id AND FALSE)", "denied-staff-maintenance_plan");
        assert_eq!(PLAN_DENIED_STAFF_MAINTENANCE_WORK, "EXISTS(SELECT 1 FROM maintenance_work_orders asset_native_maintenance_work WHERE asset_native_maintenance_work.id=staff_notifications.record_id AND asset_native_maintenance_work.company_id=staff_notifications.company_id AND FALSE)", "denied-staff-maintenance_work");
        assert_eq!(PLAN_PRED_NATIVE_ASSET, "asset_native_asset.company_id=? AND (?::text IS NULL OR asset_native_asset.branch_id=?) AND (?::text IS NULL OR asset_native_asset.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_native_asset.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_native_asset.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_native_asset.department_id)) AND EXISTS(WITH asset_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM asset_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_native_asset.company_id AND starts_at<=asset_source_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_native_asset.company_id AND retained_at<=asset_source_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets' AND purchase.package_version=1))))", "pred-native-asset");
        assert_eq!(PLAN_PRED_NATIVE_MAINTENANCE_PLAN, "asset_native_maintenance_plan.company_id=? AND (?::text IS NULL OR asset_native_maintenance_plan.branch_id=?) AND (?::text IS NULL OR asset_native_maintenance_plan.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_native_maintenance_plan.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_native_maintenance_plan.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_native_maintenance_plan.department_id)) AND EXISTS(WITH asset_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM asset_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_native_maintenance_plan.company_id AND starts_at<=asset_source_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_native_maintenance_plan.company_id AND retained_at<=asset_source_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets-preventive' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_native_maintenance_plan.company_id AND starts_at<=asset_source_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_native_maintenance_plan.company_id AND retained_at<=asset_source_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='assets' AND parent.package_version IN (1)))))", "pred-native-maintenance_plan");
        assert_eq!(PLAN_PRED_NATIVE_MAINTENANCE_WORK, "asset_native_maintenance_work.company_id=? AND (?::text IS NULL OR asset_native_maintenance_work.branch_id=?) AND (?::text IS NULL OR asset_native_maintenance_work.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_native_maintenance_work.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_native_maintenance_work.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_native_maintenance_work.department_id)) AND EXISTS(WITH asset_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM asset_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_native_maintenance_work.company_id AND starts_at<=asset_source_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_native_maintenance_work.company_id AND retained_at<=asset_source_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets' AND purchase.package_version=1))))", "pred-native-maintenance_work");
        assert_eq!(PLAN_PRED_RECORD_OPEN, "asset_record_source.company_id=? AND (?::text IS NULL OR asset_record_source.branch_id=?) AND (?::text IS NULL OR asset_record_source.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_record_source.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_record_source.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_record_source.department_id)) AND TRUE", "pred-record-open");
        assert_eq!(PLAN_PRED_S_OPEN, "s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND (?::text IS NULL OR s.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=s.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=s.branch_id OR g.scope_kind='department' AND g.scope_node_id=s.department_id)) AND TRUE", "pred-open-s");
        assert_eq!(PLAN_PRED_NATIVE_ASSET_OPEN, "asset_native_asset.company_id=? AND (?::text IS NULL OR asset_native_asset.branch_id=?) AND (?::text IS NULL OR asset_native_asset.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_native_asset.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_native_asset.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_native_asset.department_id)) AND TRUE", "pred-open-native-asset");
        assert_eq!(PLAN_PRED_NATIVE_MAINTENANCE_WORK_OPEN, "asset_native_maintenance_work.company_id=? AND (?::text IS NULL OR asset_native_maintenance_work.branch_id=?) AND (?::text IS NULL OR asset_native_maintenance_work.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_native_maintenance_work.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_native_maintenance_work.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_native_maintenance_work.department_id)) AND TRUE", "pred-open-native-maintenance-work");
        assert_eq!(PLAN_PRED_NATIVE_MAINTENANCE_PLAN_OPEN, "asset_native_maintenance_plan.company_id=? AND (?::text IS NULL OR asset_native_maintenance_plan.branch_id=?) AND (?::text IS NULL OR asset_native_maintenance_plan.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_native_maintenance_plan.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_native_maintenance_plan.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_native_maintenance_plan.department_id)) AND TRUE", "pred-open-native-maintenance-plan");
        assert_eq!(PLAN_PRED_S_MAINTENANCE_PLAN, "s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND (?::text IS NULL OR s.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=s.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=s.branch_id OR g.scope_kind='department' AND g.scope_node_id=s.department_id)) AND EXISTS(WITH asset_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM asset_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=s.company_id AND starts_at<=asset_source_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=s.company_id AND retained_at<=asset_source_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets-preventive' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=s.company_id AND starts_at<=asset_source_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=s.company_id AND retained_at<=asset_source_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='assets' AND parent.package_version IN (1)))))", "pred-s-maintenance-plan");
        assert_eq!(PLAN_PRED_S_MAINTENANCE_WORK, "s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND (?::text IS NULL OR s.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=s.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=s.branch_id OR g.scope_kind='department' AND g.scope_node_id=s.department_id)) AND EXISTS(WITH asset_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM asset_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=s.company_id AND starts_at<=asset_source_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=s.company_id AND retained_at<=asset_source_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets' AND purchase.package_version=1))))", "pred-s-maintenance-work");
        assert_eq!(PLAN_VISIBLE_INBOX_ASSET, "EXISTS(SELECT 1 FROM operational_assets asset_native_asset WHERE asset_native_asset.id=e.source_id AND asset_native_asset.company_id=e.company_id AND asset_native_asset.company_id=? AND (?::text IS NULL OR asset_native_asset.branch_id=?) AND (?::text IS NULL OR asset_native_asset.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_native_asset.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_native_asset.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_native_asset.department_id)) AND EXISTS(WITH asset_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM asset_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_native_asset.company_id AND starts_at<=asset_source_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_native_asset.company_id AND retained_at<=asset_source_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets' AND purchase.package_version=1)))))", "visible-inbox-asset");
        assert_eq!(PLAN_VISIBLE_INBOX_MAINTENANCE_PLAN, "EXISTS(SELECT 1 FROM maintenance_preventive_plans asset_native_maintenance_plan WHERE asset_native_maintenance_plan.id=e.source_id AND asset_native_maintenance_plan.company_id=e.company_id AND asset_native_maintenance_plan.company_id=? AND (?::text IS NULL OR asset_native_maintenance_plan.branch_id=?) AND (?::text IS NULL OR asset_native_maintenance_plan.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_native_maintenance_plan.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_native_maintenance_plan.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_native_maintenance_plan.department_id)) AND EXISTS(WITH asset_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM asset_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_native_maintenance_plan.company_id AND starts_at<=asset_source_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_native_maintenance_plan.company_id AND retained_at<=asset_source_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets-preventive' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_native_maintenance_plan.company_id AND starts_at<=asset_source_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_native_maintenance_plan.company_id AND retained_at<=asset_source_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='assets' AND parent.package_version IN (1))))))", "visible-inbox-maintenance_plan");
        assert_eq!(PLAN_VISIBLE_INBOX_MAINTENANCE_WORK, "EXISTS(SELECT 1 FROM maintenance_work_orders asset_native_maintenance_work WHERE asset_native_maintenance_work.id=e.source_id AND asset_native_maintenance_work.company_id=e.company_id AND asset_native_maintenance_work.company_id=? AND (?::text IS NULL OR asset_native_maintenance_work.branch_id=?) AND (?::text IS NULL OR asset_native_maintenance_work.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_native_maintenance_work.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_native_maintenance_work.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_native_maintenance_work.department_id)) AND EXISTS(WITH asset_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM asset_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_native_maintenance_work.company_id AND starts_at<=asset_source_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_native_maintenance_work.company_id AND retained_at<=asset_source_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets' AND purchase.package_version=1)))))", "visible-inbox-maintenance_work");
        assert_eq!(PLAN_VISIBLE_RECORDS_ASSET, "EXISTS(SELECT 1 FROM operational_assets asset_native_asset WHERE asset_native_asset.id=workspace_records.id AND asset_native_asset.company_id=workspace_records.company_id AND asset_native_asset.company_id=? AND (?::text IS NULL OR asset_native_asset.branch_id=?) AND (?::text IS NULL OR asset_native_asset.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_native_asset.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_native_asset.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_native_asset.department_id)) AND EXISTS(WITH asset_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM asset_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_native_asset.company_id AND starts_at<=asset_source_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_native_asset.company_id AND retained_at<=asset_source_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets' AND purchase.package_version=1)))))", "visible-records-asset");
        assert_eq!(PLAN_VISIBLE_RECORDS_MAINTENANCE_PLAN, "EXISTS(SELECT 1 FROM maintenance_preventive_plans asset_native_maintenance_plan WHERE asset_native_maintenance_plan.id=workspace_records.id AND asset_native_maintenance_plan.company_id=workspace_records.company_id AND asset_native_maintenance_plan.company_id=? AND (?::text IS NULL OR asset_native_maintenance_plan.branch_id=?) AND (?::text IS NULL OR asset_native_maintenance_plan.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_native_maintenance_plan.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_native_maintenance_plan.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_native_maintenance_plan.department_id)) AND EXISTS(WITH asset_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM asset_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_native_maintenance_plan.company_id AND starts_at<=asset_source_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_native_maintenance_plan.company_id AND retained_at<=asset_source_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets-preventive' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_native_maintenance_plan.company_id AND starts_at<=asset_source_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_native_maintenance_plan.company_id AND retained_at<=asset_source_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='assets' AND parent.package_version IN (1))))))", "visible-records-maintenance_plan");
        assert_eq!(PLAN_VISIBLE_RECORDS_MAINTENANCE_WORK, "EXISTS(SELECT 1 FROM maintenance_work_orders asset_native_maintenance_work WHERE asset_native_maintenance_work.id=workspace_records.id AND asset_native_maintenance_work.company_id=workspace_records.company_id AND asset_native_maintenance_work.company_id=? AND (?::text IS NULL OR asset_native_maintenance_work.branch_id=?) AND (?::text IS NULL OR asset_native_maintenance_work.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_native_maintenance_work.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_native_maintenance_work.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_native_maintenance_work.department_id)) AND EXISTS(WITH asset_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM asset_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_native_maintenance_work.company_id AND starts_at<=asset_source_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_native_maintenance_work.company_id AND retained_at<=asset_source_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets' AND purchase.package_version=1)))))", "visible-records-maintenance_work");
        assert_eq!(PLAN_VISIBLE_STAFF_ASSET, "EXISTS(SELECT 1 FROM operational_assets asset_native_asset WHERE asset_native_asset.id=staff_notifications.record_id AND asset_native_asset.company_id=staff_notifications.company_id AND asset_native_asset.company_id=? AND (?::text IS NULL OR asset_native_asset.branch_id=?) AND (?::text IS NULL OR asset_native_asset.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_native_asset.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_native_asset.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_native_asset.department_id)) AND EXISTS(WITH asset_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM asset_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_native_asset.company_id AND starts_at<=asset_source_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_native_asset.company_id AND retained_at<=asset_source_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets' AND purchase.package_version=1)))))", "visible-staff-asset");
        assert_eq!(PLAN_VISIBLE_STAFF_MAINTENANCE_PLAN, "EXISTS(SELECT 1 FROM maintenance_preventive_plans asset_native_maintenance_plan WHERE asset_native_maintenance_plan.id=staff_notifications.record_id AND asset_native_maintenance_plan.company_id=staff_notifications.company_id AND asset_native_maintenance_plan.company_id=? AND (?::text IS NULL OR asset_native_maintenance_plan.branch_id=?) AND (?::text IS NULL OR asset_native_maintenance_plan.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_native_maintenance_plan.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_native_maintenance_plan.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_native_maintenance_plan.department_id)) AND EXISTS(WITH asset_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM asset_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_native_maintenance_plan.company_id AND starts_at<=asset_source_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_native_maintenance_plan.company_id AND retained_at<=asset_source_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets-preventive' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_native_maintenance_plan.company_id AND starts_at<=asset_source_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_native_maintenance_plan.company_id AND retained_at<=asset_source_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='assets' AND parent.package_version IN (1))))))", "visible-staff-maintenance_plan");
        assert_eq!(PLAN_VISIBLE_STAFF_MAINTENANCE_WORK, "EXISTS(SELECT 1 FROM maintenance_work_orders asset_native_maintenance_work WHERE asset_native_maintenance_work.id=staff_notifications.record_id AND asset_native_maintenance_work.company_id=staff_notifications.company_id AND asset_native_maintenance_work.company_id=? AND (?::text IS NULL OR asset_native_maintenance_work.branch_id=?) AND (?::text IS NULL OR asset_native_maintenance_work.department_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=asset_native_maintenance_work.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=asset_native_maintenance_work.branch_id OR g.scope_kind='department' AND g.scope_node_id=asset_native_maintenance_work.department_id)) AND EXISTS(WITH asset_source_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT 1 FROM asset_source_clock WHERE ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=asset_native_maintenance_work.company_id AND starts_at<=asset_source_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=asset_native_maintenance_work.company_id AND retained_at<=asset_source_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='assets' AND purchase.package_version=1)))))", "visible-staff-maintenance_work");
    }
}

