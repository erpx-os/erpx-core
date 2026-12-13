//! Caller-unit native Manufacturing read plan (`G4 / migrate.manufacturing.read-plan`).
//!
//! This is a **plan registry**, not a consumer cutover. It records the exact
//! reads that live Manufacturing, Planning and Records callers perform today,
//! so a future native owner-read route can serve those callers without
//! replacing a working read with a fail-closed 503 marker. Nothing here is
//! mounted on a route, nothing is fetched over HTTP, and no live TypeScript
//! read is changed by this module.
//!
//! # Live caller inventory (source of truth at this slice)
//!
//! | Caller unit | Live source | Read methods / joins |
//! | --- | --- | --- |
//! | `planning.scenarios` | `server-planning/adapters/production-command-sources-read.ts` | `scenarios`, `recommendations`, `executiveShortage`, `executiveRecommendation`, `comparison`, `scenario`, `scopedRecommendation`; join `manufacturing_specifications` via the manufacturing `scenarioSpecification` / `executiveSpecification` fragments |
//! | `manufacturing.workspace` | `server-manufacturing/adapters/production-command-sources.ts` | `specifications`, `orders`, `openOrders`, `accountingProfiles`; `orders` joins the specification and Commerce output product |
//! | `records.detail` / `production.detail` | same owner source + `adapters/production.ts` | `specification`, `specificationLines`, `detailedOrder`, `scopedOrder`, `orderSpecificationLines`, `orderReservations`, `orderEvents`, `costSnapshot`, `productGenealogy`, `orderPostings`, `orderOperations`, `lotGenealogy`, `materialReservation` |
//! | `product.get` | `server-manufacturing/adapters/production-command-sources.ts` | `specification`, `specificationLines`, `orderSpecificationLines`; material lines join Commerce product tracking mode |
//!
//! # Authority and scoping facts (from `adapters/purchases.ts`)
//!
//! Every production read is resolved on the caller's already-open Holding
//! transaction. `manufacturingSourceAccess` -> `current` requires: the current
//! original `production_scope` assignment still matches the actor
//! (`assignmentId`, `userId`, `role`, `companyId`, `branchId`, `departmentId`),
//! the assignment still selects the `planning` or `manufacturing` module, and
//! `records.read` (plus `records.write` for `records.review`). Company isolation
//! is `company_id = actor.companyId`; branch scoping is the optional
//! `(?::text IS NULL OR branch_id = ?)` predicate with `actor.branchId`. A
//! source witness decides whether `planning.advanced-mrp` is required. On a
//! transient source-view miss a read falls back to the base capabilities: it
//! never turns that miss into a 404, and it never substitutes a 503 marker.
//!
//! The SQL below is the *exact* projection/join of each live caller (the
//! cross-owner fragments are inlined verbatim). Owner SQL stays SELECT-only,
//! carries no transaction control and no fail-closed status literal. The
//! caller keeps its own binds, locks and single SQL snapshot, exactly as it
//! does today. A read is cut over only after a native transport and per-caller
//! parity gate described in `tests/unit/manufacturing/native-read-plan.spec.md`.
use erpx_platform_shared_server::public::BusinessError;

/// Operation id a future native owner-read route will advertise.
pub const OWNER_READ_OPERATION: &str = "manufacturing.owner-read.v1";

// Closed RD_* read-kind identifiers. These names are stable wire values for a
// future native owner-read route; callers never send SQL.
pub const RD_SPECIFICATION: &str = "specification";
pub const RD_SPECIFICATION_VERSION: &str = "specification-version";
pub const RD_SPECIFICATION_LINES: &str = "specification-lines";
pub const RD_ORDER_SPECIFICATION_LINES: &str = "order-specification-lines";
pub const RD_ORDERS: &str = "orders";
pub const RD_ORDER_DETAIL: &str = "order-detail";
pub const RD_MATERIAL_RESERVATIONS: &str = "material-reservations";
pub const RD_ORDER_EVENTS: &str = "order-events";
pub const RD_ORDER_POSTINGS: &str = "order-postings";
pub const RD_ORDER_OPERATIONS: &str = "order-operations";
pub const RD_LOT_GENEALOGY: &str = "lot-genealogy";
pub const RD_PRODUCT_GENEALOGY: &str = "product-genealogy";
pub const RD_ACCOUNTING_PROFILES: &str = "accounting-profiles";
pub const RD_SPECIFICATIONS: &str = "specifications";
pub const RD_OPEN_ORDERS: &str = "open-orders";
pub const RD_SPECIFICATION_OPERATION: &str = "specification-operation";
pub const RD_COST_SNAPSHOT: &str = "cost-snapshot";
pub const RD_ACCOUNTING_PROFILE_APPROVED: &str = "accounting-profile-approved";
pub const RD_ACCOUNTING_PROFILES_SOURCE: &str = "accounting-profiles-source";
pub const RD_REPORT_ACTOR_VERSION: &str = "report-actor-version";
pub const RD_POSTING_SOURCE_STATE: &str = "posting-source-state";
pub const RD_ATTACHMENT_ORDER_DESCRIPTOR: &str = "attachment-order-descriptor";
pub const RD_ATTACHMENT_SPECIFICATION_DESCRIPTOR: &str = "attachment-specification-descriptor";
pub const RD_ATTACHMENT_ORDER_DESCRIPTOR_ALIASED: &str = "attachment-order-descriptor-aliased";
pub const RD_PRODUCTION_MODULE_CURRENT: &str = "production-module-current";
pub const RD_COMMAND_RECEIPT: &str = "command-receipt";
pub const RD_NATIVE_PRODUCTION_PROBE: &str = "native-production-probe";
pub const RD_SCOPED_ORDER: &str = "scoped-order";
pub const RD_ATTACHMENT_SPECIFICATION_IMAGE: &str = "attachment-specification-image";
pub const RD_ATTACHMENT_SCENARIO_IMAGE: &str = "attachment-scenario-image";
pub const RD_ATTACHMENT_ORDER_IMAGE: &str = "attachment-order-image";
pub const RD_EXECUTIVE_COST_SEARCH: &str = "executive-cost-search";
pub const RD_EXECUTIVE_COST_SEARCH_QUERY: &str = "executive-cost-search-query";
pub const RD_EXECUTIVE_COST_SEARCH_CURSOR: &str = "executive-cost-search-cursor";
pub const RD_EXECUTIVE_COST_SEARCH_QUERY_CURSOR: &str = "executive-cost-search-query-cursor";
pub const RD_EXECUTIVE_COST_SEARCH_ENFORCED: &str = "executive-cost-search-enforced";
pub const RD_EXECUTIVE_COST_SEARCH_QUERY_ENFORCED: &str = "executive-cost-search-query-enforced";
pub const RD_EXECUTIVE_COST_SEARCH_CURSOR_ENFORCED: &str = "executive-cost-search-cursor-enforced";
pub const RD_EXECUTIVE_COST_SEARCH_QUERY_CURSOR_ENFORCED: &str =
    "executive-cost-search-query-cursor-enforced";
pub const RD_EXECUTIVE_COST_READ: &str = "executive-cost-read";
pub const RD_EXECUTIVE_COST_READ_ENFORCED: &str = "executive-cost-read-enforced";
pub const RD_PURCHASE_ASSIGNMENT_READ: &str = "purchase-assignment-read";
pub const RD_PURCHASE_ASSIGNMENT_WRITE: &str = "purchase-assignment-write";
pub const RD_PURCHASE_ASSIGNMENT_REVIEW: &str = "purchase-assignment-review";
pub const RD_PURCHASE_SOURCE_SPECIFICATION: &str = "purchase-source-specification";
pub const RD_PURCHASE_SOURCE_SCENARIO: &str = "purchase-source-scenario";
pub const RD_PURCHASE_SOURCE_RECOMMENDATION: &str = "purchase-source-recommendation";
pub const RD_PURCHASE_SOURCE_ORDER: &str = "purchase-source-order";
pub const RD_PURCHASE_SOURCE_RESOURCE: &str = "purchase-source-resource";
pub const RD_PURCHASE_SOURCE_ACCOUNTING: &str = "purchase-source-accounting";
pub const RD_PURCHASE_APPROVED_SCENARIO: &str = "purchase-approved-scenario";
pub const RD_PURCHASE_APPROVED_RECOMMENDATION: &str = "purchase-approved-recommendation";
pub const RD_PURCHASE_WORKSPACE_RECORDS: &str = "purchase-workspace-records";
pub const RD_ATTACHMENT_PURCHASE_RECORD: &str = "attachment-purchase-record";
pub const RD_ATTACHMENT_PURCHASE_ALLOWED_READ: &str = "attachment-purchase-allowed-read";
pub const RD_ATTACHMENT_PURCHASE_ALLOWED_WRITE: &str = "attachment-purchase-allowed-write";
pub const RD_PURCHASE_WORKSPACE_RECORD: &str = "purchase-workspace-record";
pub const RD_POSTING_SETUP_ENTRY: &str = "posting-setup-entry";
pub const RD_POSTING_SETUP_ENTRY_SCHEDULED: &str = "posting-setup-entry-scheduled";
pub const RD_METRIC_ORDERS_MONTH: &str = "metric-orders-month";
pub const RD_METRIC_ORDERS_MONTH_ENFORCED: &str = "metric-orders-month-enforced";
pub const RD_METRIC_ORDERS_MONTH_SCRAP: &str = "metric-orders-month-scrap";
pub const RD_METRIC_ORDERS_MONTH_SCRAP_ENFORCED: &str = "metric-orders-month-scrap-enforced";
pub const RD_METRIC_ORDERS_BRANCH: &str = "metric-orders-branch";
pub const RD_METRIC_ORDERS_BRANCH_ENFORCED: &str = "metric-orders-branch-enforced";
pub const RD_METRIC_ORDERS_BRANCH_SCRAP: &str = "metric-orders-branch-scrap";
pub const RD_METRIC_ORDERS_BRANCH_SCRAP_ENFORCED: &str = "metric-orders-branch-scrap-enforced";
pub const RD_METRIC_PRODUCTION_COST_MONTH: &str = "metric-production-cost-month";
pub const RD_METRIC_PRODUCTION_COST_MONTH_ENFORCED: &str = "metric-production-cost-month-enforced";
pub const RD_METRIC_PRODUCTION_COST_BRANCH: &str = "metric-production-cost-branch";
pub const RD_METRIC_PRODUCTION_COST_BRANCH_ENFORCED: &str = "metric-production-cost-branch-enforced";
pub const RD_METRIC_PRODUCTION_COST_PRODUCT: &str = "metric-production-cost-product";
pub const RD_METRIC_PRODUCTION_COST_PRODUCT_ENFORCED: &str = "metric-production-cost-product-enforced";
pub const RD_METRIC_PRODUCTION_COST_WAREHOUSE: &str = "metric-production-cost-warehouse";
pub const RD_METRIC_PRODUCTION_COST_WAREHOUSE_ENFORCED: &str = "metric-production-cost-warehouse-enforced";
pub const RD_METRIC_PRODUCTION_COST_TOTAL: &str = "metric-production-cost-total";
pub const RD_METRIC_PRODUCTION_COST_TOTAL_ENFORCED: &str = "metric-production-cost-total-enforced";
pub const RD_PACKAGE_OBLIGATIONS_FACTS: &str = "package-obligations-facts";
pub const RD_ATTACHMENT_ACTOR_CURRENT_BASE: &str = "attachment-actor-current-base";
pub const RD_ATTACHMENT_ACTOR_CURRENT_AUTHORITY: &str = "attachment-actor-current-authority";
pub const RD_ATTACHMENT_ACTOR_CURRENT_HR: &str = "attachment-actor-current-hr";
pub const RD_ATTACHMENT_ACTOR_CURRENT_AUTHORITY_HR: &str = "attachment-actor-current-authority-hr";
pub const RD_POSTING_SETUP_ENTRY_ENG: &str = "posting-setup-entry-eng";
pub const RD_FINANCE_JOURNAL_SOURCES: &str = "finance-journal-sources";

// Closed caller-unit guard kinds. A guard plans one exact read-only condition
// that the Workflow assertion writer records and executes on the caller's unit.
pub const GUARD_APPROVED_SPECIFICATION: &str = "guard-approved-specification";
pub const GUARD_INDEPENDENT_QC: &str = "guard-independent-qc";
pub const GUARD_ORDER_VERSION: &str = "guard-order-version";
pub const GUARD_APPROVED_ACCOUNTING_PROFILE: &str = "guard-approved-accounting-profile";
pub const GUARD_COMPLETED_ROUTING: &str = "guard-completed-routing";
pub const GUARD_ROUTING_SEQUENCE: &str = "guard-routing-sequence";
pub const GUARD_ATTACHMENT_ORDER_VERSION: &str = "guard-attachment-order-version";
pub const GUARD_ATTACHMENT_SPECIFICATION_VERSION: &str = "guard-attachment-specification-version";
pub const GUARD_ATTACHMENT_PURCHASE_SOURCE: &str = "guard-attachment-purchase-source";

// Closed caller-unit lock kinds. The lock-plan route returns one fixed lock or
// row-lock statement; the caller batches it on its already-open unit so order
// and transaction scope are unchanged.
pub const LOCK_SOURCES: &str = "manufacturing_lock_sources";
pub const LOCK_SOURCES_ROW_SHARE: &str = "manufacturing_lock_sources_row_share";
pub const LOCK_PLANNING_SOURCES: &str = "manufacturing_lock_planning_sources";
pub const LOCK_PLANNING_SOURCES_ROW_SHARE: &str = "manufacturing_lock_planning_sources_row_share";
pub const LOCK_ATTACHMENT_SOURCES: &str = "manufacturing_lock_attachment_sources";
pub const LOCK_INITIAL_PHYSICAL_STOCK: &str = "manufacturing_lock_initial_physical_stock";
pub const LOCK_PACKAGE_OBLIGATIONS: &str = "manufacturing_lock_package_obligations";
pub const LOCK_ORDER: &str = "manufacturing_lock_order";

/// One fixed owner lock statement and its positional bind count.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LockPlan {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
}

pub const LOCKS: &[LockPlan] = &[
    LockPlan {
        kind: LOCK_SOURCES,
        sql: "LOCK TABLE manufacturing_specifications,manufacturing_specification_lines,manufacturing_specification_operations,manufacturing_orders,manufacturing_order_events,manufacturing_accounting_profiles,manufacturing_order_postings,manufacturing_cost_movements IN SHARE MODE",
        bind_count: 0,
    },
    LockPlan {
        kind: LOCK_SOURCES_ROW_SHARE,
        sql: "LOCK TABLE manufacturing_specifications,manufacturing_specification_lines,manufacturing_specification_operations,manufacturing_orders,manufacturing_order_events,manufacturing_accounting_profiles,manufacturing_order_postings,manufacturing_cost_movements IN ROW SHARE MODE",
        bind_count: 0,
    },
    LockPlan {
        kind: LOCK_PLANNING_SOURCES,
        sql: "LOCK TABLE planning_scenarios,planning_recommendations,planning_scenario_events,planning_resource_allocations,production_resources,production_resource_calendar IN SHARE MODE",
        bind_count: 0,
    },
    LockPlan {
        kind: LOCK_PLANNING_SOURCES_ROW_SHARE,
        sql: "LOCK TABLE planning_scenarios,planning_recommendations,planning_scenario_events,planning_resource_allocations,production_resources,production_resource_calendar IN ROW SHARE MODE",
        bind_count: 0,
    },
    LockPlan {
        kind: LOCK_ATTACHMENT_SOURCES,
        sql: "LOCK TABLE manufacturing_material_reservations,manufacturing_genealogy,manufacturing_cost_snapshots,manufacturing_operation_events IN SHARE ROW EXCLUSIVE MODE",
        bind_count: 0,
    },
    LockPlan {
        kind: LOCK_INITIAL_PHYSICAL_STOCK,
        sql: "LOCK TABLE manufacturing_orders,manufacturing_material_reservations,manufacturing_inventory_moves IN SHARE MODE",
        bind_count: 0,
    },
    LockPlan {
        kind: LOCK_PACKAGE_OBLIGATIONS,
        sql: "LOCK TABLE manufacturing_material_reservations,manufacturing_genealogy,manufacturing_cost_snapshots,manufacturing_operation_events,manufacturing_material_lot_issues,manufacturing_output_lots,manufacturing_lot_genealogy,manufacturing_inventory_moves,manufacturing_cost_pools,manufacturing_cost_allocations IN SHARE MODE",
        bind_count: 0,
    },
    LockPlan {
        kind: LOCK_ORDER,
        sql: "SELECT id FROM manufacturing_orders WHERE id=? FOR UPDATE",
        bind_count: 1,
    },
];

/// A bind position in a planned statement, in wire order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BindField {
    /// Generic record id (`specification`/`order-detail` caller id).
    Id,
    CompanyId,
    /// Optional: a `None` scope binds SQL NULL and keeps the unscoped branch predicate.
    BranchId,
    SpecificationId,
    OrderId,
    Version,
    ProductId,
    Status,
    UserId,
    Now,
    Ordinal,
    AssignmentId,
    Module,
    CommandId,
    Operation,
    RecordId,
    ActorId,
    Currency,
    FromMs,
    ToMs,
    Query,
    CursorPostedAt,
    CursorId,
    /// Optional: a `None` scope binds SQL NULL and keeps the unscoped department predicate.
    DepartmentId,
    Role,
    Limit,
    /// Closed purchased-record kind (`specification`/`order`/`scenario`).
    Kind,
    /// Source witness JSON text of the purchased production record.
    Witness,
    /// Selected-module list of the current assignment, as JSON text.
    ModulesJson,
    /// Typed boolean package-scope fact (`?::boolean full` bind).
    Full,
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

/// Fields a kind needs from the caller unit before its plan can be bound.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScopeRequirement {
    pub company: bool,
    pub branch: bool,
    pub order: bool,
    pub specification: bool,
    pub version: bool,
}

/// Authority facts the live caller already enforces, restated on the plan so a
/// cutover cannot silently drop a module, permission or source witness check.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Authority {
    pub permission: &'static str,
    /// `planning`, `manufacturing` or `planning|manufacturing`.
    pub module: &'static str,
    /// Purchase source witness capability family.
    pub source: &'static str,
}

/// One caller-unit read plan: exact SQL, ordered binds and the authority facts
/// that must remain true when a caller is eventually switched to it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReadPlan {
    pub kind: &'static str,
    pub caller: &'static str,
    pub sql: &'static str,
    pub binds: &'static [BindField],
    pub scope: ScopeRequirement,
    pub authority: Authority,
    /// Cross-owner fragments still present in the SQL. They stay inside the
    /// caller's transaction until their owner exposes a native subquery.
    pub cross_owner: &'static [&'static str],
}

const READ: Authority = Authority {
    permission: "records.read",
    module: "planning|manufacturing",
    source: "records.source",
};
const WRITE_REVIEW: Authority = Authority {
    permission: "records.write+records.review",
    module: "manufacturing",
    source: "manufacturing.execution",
};

/// Exact live SQL for `productionCommandSources.specification`.
pub const PLAN_SPECIFICATION: ReadPlan = ReadPlan {
    kind: RD_SPECIFICATION,
    caller: "records.detail|product.get|planning.scenarios",
    sql: "SELECT * FROM manufacturing_specifications WHERE id=? AND company_id=?",
    binds: &[BindField::Id, BindField::CompanyId],
    scope: ScopeRequirement {
        company: true,
        branch: false,
        order: false,
        specification: false,
        version: false,
    },
    authority: READ,
    cross_owner: &[],
};

/// Exact live SQL for `productionCommandSources.specification` with a version.
pub const PLAN_SPECIFICATION_VERSION: ReadPlan = ReadPlan {
    kind: RD_SPECIFICATION_VERSION,
    caller: "planning.scenarios|manufacturing.release",
    sql: "SELECT * FROM manufacturing_specifications WHERE id=? AND company_id=? AND version=?",
    binds: &[BindField::Id, BindField::CompanyId, BindField::Version],
    scope: ScopeRequirement {
        company: true,
        branch: false,
        order: false,
        specification: false,
        version: true,
    },
    authority: WRITE_REVIEW,
    cross_owner: &[],
};

/// Exact live SQL for `productionCommandSources.specificationLines`.
pub const PLAN_SPECIFICATION_LINES: ReadPlan = ReadPlan {
    kind: RD_SPECIFICATION_LINES,
    caller: "product.get|records.detail",
    sql: "SELECT * FROM manufacturing_specification_lines WHERE specification_id=? ORDER BY ordinal",
    binds: &[BindField::SpecificationId],
    scope: ScopeRequirement {
        company: false,
        branch: false,
        order: false,
        specification: true,
        version: false,
    },
    authority: READ,
    cross_owner: &[],
};

/// Exact live SQL for `productionCommandSources.orderSpecificationLines`
/// (Commerce material-product fragment inlined). This is the fifth r22 detail
/// select; unlike `specification-lines` it joins the material product tracking
/// mode, so it needs its own closed kind rather than the plain line list.
pub const PLAN_ORDER_SPECIFICATION_LINES: ReadPlan = ReadPlan {
    kind: RD_ORDER_SPECIFICATION_LINES,
    caller: "records.detail|production.detail|product.get",
    sql: "SELECT l.*,p.tracking_mode FROM manufacturing_specification_lines l JOIN commerce_products p ON p.id=l.product_id WHERE l.specification_id=? ORDER BY l.ordinal",
    binds: &[BindField::SpecificationId],
    scope: ScopeRequirement {
        company: false,
        branch: false,
        order: false,
        specification: true,
        version: false,
    },
    authority: READ,
    cross_owner: &["JOIN commerce_products p ON p.id=l.product_id"],
};

/// Exact live SQL for `productionCommandSources.orders` (Commerce fragments inlined).
pub const PLAN_ORDERS: ReadPlan = ReadPlan {
    kind: RD_ORDERS,
    caller: "manufacturing.workspace",
    sql: "SELECT o.*,s.name specification_name,p.name output_name FROM manufacturing_orders o JOIN manufacturing_specifications s ON s.id=o.specification_id JOIN commerce_products p ON p.id=s.output_product_id WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) ORDER BY o.updated_at DESC",
    binds: &[
        BindField::CompanyId,
        BindField::BranchId,
        BindField::BranchId,
    ],
    scope: ScopeRequirement {
        company: true,
        branch: true,
        order: false,
        specification: false,
        version: false,
    },
    authority: READ,
    cross_owner: &["JOIN commerce_products p ON p.id=s.output_product_id"],
};

/// Exact live SQL for `productionCommandSources.detailedOrder`.
pub const PLAN_ORDER_DETAIL: ReadPlan = ReadPlan {
    kind: RD_ORDER_DETAIL,
    caller: "records.detail|production.detail",
    sql: "SELECT o.*,s.name specification_name,s.mode,p.name output_name,p.tracking_mode output_tracking_mode FROM manufacturing_orders o JOIN manufacturing_specifications s ON s.id=o.specification_id JOIN commerce_products p ON p.id=s.output_product_id WHERE o.id=? AND o.company_id=? AND (?::text IS NULL OR o.branch_id=?)",
    binds: &[
        BindField::Id,
        BindField::CompanyId,
        BindField::BranchId,
        BindField::BranchId,
    ],
    scope: ScopeRequirement {
        company: true,
        branch: true,
        order: false,
        specification: false,
        version: false,
    },
    authority: READ,
    cross_owner: &["JOIN commerce_products p ON p.id=s.output_product_id"],
};

/// Exact live SQL for `productionCommandSources.orderReservations`.
pub const PLAN_MATERIAL_RESERVATIONS: ReadPlan = ReadPlan {
    kind: RD_MATERIAL_RESERVATIONS,
    caller: "records.detail|production.detail",
    sql: "SELECT r.*,p.name product_name,p.tracking_mode FROM manufacturing_material_reservations r JOIN commerce_products p ON p.id=r.product_id WHERE r.order_id=? ORDER BY p.name",
    binds: &[BindField::OrderId],
    scope: ScopeRequirement {
        company: false,
        branch: false,
        order: true,
        specification: false,
        version: false,
    },
    authority: READ,
    cross_owner: &["JOIN commerce_products p ON p.id=r.product_id"],
};

/// Exact live SQL for `productionCommandSources.orderEvents`.
pub const PLAN_ORDER_EVENTS: ReadPlan = ReadPlan {
    kind: RD_ORDER_EVENTS,
    caller: "records.detail|production.detail",
    sql: "SELECT * FROM manufacturing_order_events WHERE order_id=? ORDER BY version",
    binds: &[BindField::OrderId],
    scope: ScopeRequirement {
        company: false,
        branch: false,
        order: true,
        specification: false,
        version: false,
    },
    authority: READ,
    cross_owner: &[],
};

/// Exact live SQL for `productionCommandSources.orderPostings` (Finance journal fragment inlined).
pub const PLAN_ORDER_POSTINGS: ReadPlan = ReadPlan {
    kind: RD_ORDER_POSTINGS,
    caller: "records.detail|finance.reconciliation",
    sql: "SELECT p.*,j.status journal_status FROM manufacturing_order_postings p JOIN finance_journals j ON j.id=p.journal_id WHERE p.order_id=? ORDER BY p.source_order_version",
    binds: &[BindField::OrderId],
    scope: ScopeRequirement {
        company: false,
        branch: false,
        order: true,
        specification: false,
        version: false,
    },
    authority: READ,
    cross_owner: &["JOIN finance_journals j ON j.id=p.journal_id"],
};

/// Exact live SQL for `productionCommandSources.orderOperations` (Planning resource + operation events).
pub const PLAN_ORDER_OPERATIONS: ReadPlan = ReadPlan {
    kind: RD_ORDER_OPERATIONS,
    caller: "records.detail|production.detail",
    sql: "SELECT op.*,r.name resource_name,e.labor_minutes,e.machine_minutes,e.evidence,e.created_at completed_at FROM manufacturing_specification_operations op JOIN production_resources r ON r.id=op.resource_id LEFT JOIN manufacturing_operation_events e ON e.operation_id=op.id AND e.order_id=? WHERE op.specification_id=? ORDER BY op.ordinal",
    binds: &[BindField::OrderId, BindField::SpecificationId],
    scope: ScopeRequirement {
        company: false,
        branch: false,
        order: true,
        specification: true,
        version: false,
    },
    authority: READ,
    cross_owner: &["JOIN production_resources r ON r.id=op.resource_id"],
};

/// Exact live SQL for `productionCommandSources.lotGenealogy` (Inventory lot fragments inlined).
pub const PLAN_LOT_GENEALOGY: ReadPlan = ReadPlan {
    kind: RD_LOT_GENEALOGY,
    caller: "records.detail|production.detail",
    sql: "SELECT g.*,i.lot_id input_lot_id,il.lot_code input_lot_code,il.serial_number input_serial_number,ol.lot_id output_lot_id,l.lot_code output_lot_code,l.serial_number output_serial_number FROM manufacturing_lot_genealogy g JOIN manufacturing_material_lot_issues i ON i.id=g.input_issue_id JOIN inventory_lots il ON il.id=i.lot_id JOIN manufacturing_output_lots ol ON ol.id=g.output_lot_id JOIN inventory_lots l ON l.id=ol.lot_id WHERE g.order_id=? ORDER BY g.id",
    binds: &[BindField::OrderId],
    scope: ScopeRequirement {
        company: false,
        branch: false,
        order: true,
        specification: false,
        version: false,
    },
    authority: READ,
    cross_owner: &[
        "JOIN inventory_lots il ON il.id=i.lot_id",
        "JOIN inventory_lots l ON l.id=ol.lot_id",
    ],
};

/// Exact live SQL for `productionCommandSources.productGenealogy`.
pub const PLAN_PRODUCT_GENEALOGY: ReadPlan = ReadPlan {
    kind: RD_PRODUCT_GENEALOGY,
    caller: "records.detail|production.detail",
    sql: "SELECT * FROM manufacturing_genealogy WHERE order_id=?",
    binds: &[BindField::OrderId],
    scope: ScopeRequirement {
        company: false,
        branch: false,
        order: true,
        specification: false,
        version: false,
    },
    authority: READ,
    cross_owner: &[],
};

/// Exact live SQL for `productionCommandSources.accountingProfiles`.
pub const PLAN_ACCOUNTING_PROFILES: ReadPlan = ReadPlan {
    kind: RD_ACCOUNTING_PROFILES,
    caller: "manufacturing.workspace|costing.setup",
    sql: "SELECT id,status,version,currency,chart_id,inventory_account_id,wip_account_id,labor_account_id,overhead_account_id FROM manufacturing_accounting_profiles WHERE company_id=? ORDER BY updated_at DESC",
    binds: &[BindField::CompanyId],
    scope: ScopeRequirement {
        company: true,
        branch: false,
        order: false,
        specification: false,
        version: false,
    },
    authority: READ,
    cross_owner: &[],
};

/// Exact live SQL for `productionCommandSources.specifications`.
pub const PLAN_SPECIFICATIONS: ReadPlan = ReadPlan {
    kind: RD_SPECIFICATIONS,
    caller: "manufacturing.workspace",
    sql: "SELECT * FROM manufacturing_specifications WHERE company_id=? ORDER BY updated_at DESC",
    binds: &[BindField::CompanyId],
    scope: ScopeRequirement {
        company: true,
        branch: false,
        order: false,
        specification: false,
        version: false,
    },
    authority: READ,
    cross_owner: &[],
};

/// Exact live SQL for `productionCommandSources.openOrders`.
pub const PLAN_OPEN_ORDERS: ReadPlan = ReadPlan {
    kind: RD_OPEN_ORDERS,
    caller: "manufacturing.workspace",
    sql: "SELECT o.*,s.name specification_name FROM manufacturing_orders o JOIN manufacturing_specifications s ON s.id=o.specification_id WHERE o.company_id=? AND o.status NOT IN ('completed','cancelled') AND (?::text IS NULL OR o.branch_id=?) ORDER BY o.updated_at DESC",
    binds: &[
        BindField::CompanyId,
        BindField::BranchId,
        BindField::BranchId,
    ],
    scope: ScopeRequirement {
        company: true,
        branch: true,
        order: false,
        specification: false,
        version: false,
    },
    authority: READ,
    cross_owner: &[],
};

/// Exact live SQL for `productionCommandSources.operation`.
pub const PLAN_SPECIFICATION_OPERATION: ReadPlan = ReadPlan {
    kind: RD_SPECIFICATION_OPERATION,
    caller: "production.detail",
    sql: "SELECT * FROM manufacturing_specification_operations WHERE id=? AND specification_id=?",
    binds: &[BindField::Id, BindField::SpecificationId],
    scope: ScopeRequirement {
        company: false,
        branch: false,
        order: false,
        specification: true,
        version: false,
    },
    authority: READ,
    cross_owner: &[],
};

/// Exact live SQL for `productionCommandSources.costSnapshot`.
pub const PLAN_COST_SNAPSHOT: ReadPlan = ReadPlan {
    kind: RD_COST_SNAPSHOT,
    caller: "production.detail",
    sql: "SELECT * FROM manufacturing_cost_snapshots WHERE order_id=?",
    binds: &[BindField::OrderId],
    scope: ScopeRequirement {
        company: false,
        branch: false,
        order: true,
        specification: false,
        version: false,
    },
    authority: READ,
    cross_owner: &[],
};

/// Exact live SQL for `accounting.approvedProfile`.
pub const PLAN_ACCOUNTING_PROFILE_APPROVED: ReadPlan = ReadPlan {
    kind: RD_ACCOUNTING_PROFILE_APPROVED,
    caller: "production.accounting",
    sql: "SELECT * FROM manufacturing_accounting_profiles WHERE company_id=? AND status='approved'",
    binds: &[BindField::CompanyId],
    scope: ScopeRequirement {
        company: true,
        branch: false,
        order: false,
        specification: false,
        version: false,
    },
    authority: READ,
    cross_owner: &[],
};

/// Exact live SQL for `posting-profiles.profiles`.
pub const PLAN_ACCOUNTING_PROFILES_SOURCE: ReadPlan = ReadPlan {
    kind: RD_ACCOUNTING_PROFILES_SOURCE,
    caller: "posting.setup|costing.setup",
    sql: "SELECT p.*,to_jsonb(p)::text source FROM manufacturing_accounting_profiles p WHERE company_id=? ORDER BY id",
    binds: &[BindField::CompanyId],
    scope: ScopeRequirement {
        company: true,
        branch: false,
        order: false,
        specification: false,
        version: false,
    },
    authority: READ,
    cross_owner: &[],
};

/// Exact live SQL for `productionCommandSources.currentReportActor`.
pub const PLAN_REPORT_ACTOR_VERSION: ReadPlan = ReadPlan {
    kind: RD_REPORT_ACTOR_VERSION,
    caller: "production.qc",
    sql: "SELECT actor_id FROM manufacturing_order_events WHERE order_id=? AND action='report' AND version=?",
    binds: &[BindField::OrderId, BindField::Version],
    scope: ScopeRequirement {
        company: false,
        branch: false,
        order: true,
        specification: false,
        version: true,
    },
    authority: WRITE_REVIEW,
    cross_owner: &[],
};

/// Exact assertion condition for the approved-specification purchase guard.
pub const GUARD_PLAN_APPROVED_SPECIFICATION: ReadPlan = ReadPlan {
    kind: GUARD_APPROVED_SPECIFICATION,
    caller: "planning.scenarios|manufacturing.release",
    sql: "EXISTS(SELECT 1 FROM manufacturing_specifications WHERE id=? AND company_id=? AND version=? AND status='approved')",
    binds: &[BindField::Id, BindField::CompanyId, BindField::Version],
    scope: ScopeRequirement {
        company: true,
        branch: false,
        order: false,
        specification: false,
        version: true,
    },
    authority: WRITE_REVIEW,
    cross_owner: &[],
};

/// Exact assertion condition for the independent-QC witness.
pub const GUARD_PLAN_INDEPENDENT_QC: ReadPlan = ReadPlan {
    kind: GUARD_INDEPENDENT_QC,
    caller: "production.qc",
    sql: "EXISTS(SELECT 1 FROM manufacturing_order_events WHERE order_id=? AND action='report' AND version=? AND actor_id<>?)",
    binds: &[BindField::OrderId, BindField::Version, BindField::UserId],
    scope: ScopeRequirement {
        company: false,
        branch: false,
        order: true,
        specification: false,
        version: true,
    },
    authority: WRITE_REVIEW,
    cross_owner: &[],
};

/// Exact assertion condition for the current-order version witness.
pub const GUARD_PLAN_ORDER_VERSION: ReadPlan = ReadPlan {
    kind: GUARD_ORDER_VERSION,
    caller: "production.transition",
    sql: "EXISTS(SELECT 1 FROM manufacturing_orders WHERE id=? AND version=? AND status=?)",
    binds: &[BindField::Id, BindField::Version, BindField::Status],
    scope: ScopeRequirement {
        company: false,
        branch: false,
        order: false,
        specification: false,
        version: true,
    },
    authority: WRITE_REVIEW,
    cross_owner: &[],
};

/// Exact assertion condition for the approved-accounting-profile witness.
pub const GUARD_PLAN_APPROVED_ACCOUNTING_PROFILE: ReadPlan = ReadPlan {
    kind: GUARD_APPROVED_ACCOUNTING_PROFILE,
    caller: "production.accounting",
    sql: "EXISTS(SELECT 1 FROM manufacturing_accounting_profiles WHERE id=? AND company_id=? AND status='approved' AND version=?)",
    binds: &[BindField::Id, BindField::CompanyId, BindField::Version],
    scope: ScopeRequirement {
        company: true,
        branch: false,
        order: false,
        specification: false,
        version: true,
    },
    authority: WRITE_REVIEW,
    cross_owner: &[],
};

/// Exact assertion condition for the completed-routing witness.
pub const GUARD_PLAN_COMPLETED_ROUTING: ReadPlan = ReadPlan {
    kind: GUARD_COMPLETED_ROUTING,
    caller: "production.routing",
    sql: "NOT EXISTS(SELECT 1 FROM manufacturing_specification_operations op WHERE op.specification_id=? )AND NOT EXISTS(SELECT 1 FROM manufacturing_operation_events e WHERE e.order_id=? AND e.operation_id=op.id))",
    binds: &[BindField::SpecificationId, BindField::OrderId],
    scope: ScopeRequirement {
        company: false,
        branch: false,
        order: true,
        specification: true,
        version: false,
    },
    authority: WRITE_REVIEW,
    cross_owner: &[],
};

/// Exact assertion condition for the operation-sequence witness.
pub const GUARD_PLAN_ROUTING_SEQUENCE: ReadPlan = ReadPlan {
    kind: GUARD_ROUTING_SEQUENCE,
    caller: "production.routing",
    sql: "NOT EXISTS(SELECT 1 FROM manufacturing_specification_operations op WHERE op.specification_id=? AND op.ordinal<? )AND NOT EXISTS(SELECT 1 FROM manufacturing_operation_events e WHERE e.order_id=? AND e.operation_id=op.id))",
    binds: &[
        BindField::SpecificationId,
        BindField::Ordinal,
        BindField::OrderId,
    ],
    scope: ScopeRequirement {
        company: false,
        branch: false,
        order: true,
        specification: true,
        version: false,
    },
    authority: WRITE_REVIEW,
    cross_owner: &[],
};

/// Exact live SQL for `posting-setup-sources.manufacturingPostingSourceState`.
pub const PLAN_POSTING_SOURCE_STATE: ReadPlan = ReadPlan {
    kind: RD_POSTING_SOURCE_STATE,
    caller: "posting.setup|costing.setup",
    sql: "WITH scope AS(SELECT ?::text company_id),orders AS MATERIALIZED(SELECT o.* FROM manufacturing_orders o,scope WHERE o.company_id=scope.company_id),postings AS MATERIALIZED(SELECT p.* FROM manufacturing_order_postings p,scope WHERE p.company_id=scope.company_id),movements AS MATERIALIZED(SELECT m.* FROM manufacturing_cost_movements m,scope WHERE m.company_id=scope.company_id)\n SELECT EXISTS(SELECT 1 FROM postings) OR EXISTS(SELECT 1 FROM movements) OR EXISTS(SELECT 1 FROM orders WHERE material_cost_minor<>0 OR labor_cost_minor<>0 OR overhead_cost_minor<>0 OR reported_output_milli<>0 OR reported_scrap_milli<>0) economics,\n jsonb_build_array((SELECT jsonb_agg(to_jsonb(o) ORDER BY o.id) FROM orders o),(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM postings p),(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.id) FROM movements m))::text economic_image,\n jsonb_build_array((SELECT jsonb_agg(to_jsonb(o) ORDER BY o.id) FROM orders o),(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM postings p),(SELECT jsonb_agg(to_jsonb(m) ORDER BY m.id) FROM movements m),(SELECT jsonb_agg(to_jsonb(p) ORDER BY p.id) FROM manufacturing_accounting_profiles p,scope WHERE p.company_id=scope.company_id))::text image",
    binds: &[BindField::CompanyId],
    scope: ScopeRequirement {
        company: true,
        branch: false,
        order: false,
        specification: false,
        version: false,
    },
    authority: READ,
    cross_owner: &[],
};

/// Exact descriptor read for the operational attachment order target.
pub const PLAN_ATTACHMENT_ORDER_DESCRIPTOR: ReadPlan = ReadPlan {
    kind: RD_ATTACHMENT_ORDER_DESCRIPTOR,
    caller: "files.attachments|manufacturing.files",
    sql: "SELECT company_id,branch_id branch_id,NULL::text department_id,version FROM manufacturing_orders WHERE id=? AND company_id=?",
    binds: &[BindField::Id, BindField::CompanyId],
    scope: ScopeRequirement {
        company: true,
        branch: false,
        order: false,
        specification: false,
        version: false,
    },
    authority: READ,
    cross_owner: &[],
};

/// Exact descriptor read for the operational attachment specification target.
pub const PLAN_ATTACHMENT_SPECIFICATION_DESCRIPTOR: ReadPlan = ReadPlan {
    kind: RD_ATTACHMENT_SPECIFICATION_DESCRIPTOR,
    caller: "files.attachments|manufacturing.files",
    sql: "SELECT company_id,NULL::text branch_id,NULL::text department_id,version FROM manufacturing_specifications WHERE id=? AND company_id=?",
    binds: &[BindField::Id, BindField::CompanyId],
    scope: ScopeRequirement {
        company: true,
        branch: false,
        order: false,
        specification: false,
        version: false,
    },
    authority: READ,
    cross_owner: &[],
};

/// Exact descriptor read for the attachment policy order target, which keeps
/// the prior aliased projection head.
pub const PLAN_ATTACHMENT_ORDER_DESCRIPTOR_ALIASED: ReadPlan = ReadPlan {
    kind: RD_ATTACHMENT_ORDER_DESCRIPTOR_ALIASED,
    caller: "files.attachments.policy|manufacturing.files",
    sql: "SELECT company_id,branch_id AS branch_id,NULL AS department_id,version AS version FROM manufacturing_orders WHERE id=? AND company_id=?",
    binds: &[BindField::Id, BindField::CompanyId],
    scope: ScopeRequirement {
        company: true,
        branch: false,
        order: false,
        specification: false,
        version: false,
    },
    authority: READ,
    cross_owner: &[],
};

/// Exact current-assignment module-selection guard projection.
pub const PLAN_PRODUCTION_MODULE_CURRENT: ReadPlan = ReadPlan {
    kind: RD_PRODUCTION_MODULE_CURRENT,
    caller: "manufacturing.purchase|planning.purchase",
    sql: "SELECT (jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> jsonb_build_array(?::text)) allowed FROM assignments WHERE id=?",
    binds: &[BindField::Module, BindField::AssignmentId],
    scope: ScopeRequirement {
        company: false,
        branch: false,
        order: false,
        specification: false,
        version: false,
    },
    authority: READ,
    cross_owner: &[],
};

/// Exact purchased-command replay receipt probe.
pub const PLAN_COMMAND_RECEIPT: ReadPlan = ReadPlan {
    kind: RD_COMMAND_RECEIPT,
    caller: "manufacturing.purchase|planning.purchase",
    sql: "SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND record_id=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?",
    binds: &[
        BindField::CommandId,
        BindField::Operation,
        BindField::RecordId,
        BindField::ActorId,
        BindField::CompanyId,
    ],
    scope: ScopeRequirement {
        company: true,
        branch: false,
        order: false,
        specification: false,
        version: false,
    },
    authority: READ,
    cross_owner: &[],
};

/// Exact native production identity probe shared by workspace records.
pub const PLAN_NATIVE_PRODUCTION_PROBE: ReadPlan = ReadPlan {
    kind: RD_NATIVE_PRODUCTION_PROBE,
    caller: "manufacturing.records|planning.records",
    sql: "SELECT 1 FROM (SELECT id FROM manufacturing_specifications UNION ALL SELECT id FROM manufacturing_orders UNION ALL SELECT id FROM planning_scenarios UNION ALL SELECT id FROM planning_recommendations) native_production WHERE id=?",
    binds: &[BindField::Id],
    scope: ScopeRequirement {
        company: false,
        branch: false,
        order: false,
        specification: false,
        version: false,
    },
    authority: READ,
    cross_owner: &[],
};

/// Exact production order reader used before a purchased order command.
pub const PLAN_SCOPED_ORDER: ReadPlan = ReadPlan {
    kind: RD_SCOPED_ORDER,
    caller: "manufacturing.order.transition",
    sql: "SELECT o.*,s.output_product_id,s.batch_quantity_milli,p.tracking_mode output_tracking_mode FROM manufacturing_orders o JOIN manufacturing_specifications s ON s.id=o.specification_id JOIN commerce_products p ON p.id=s.output_product_id WHERE o.id=? AND o.company_id=? AND (?::text IS NULL OR o.branch_id=?)",
    binds: &[
        BindField::Id,
        BindField::CompanyId,
        BindField::BranchId,
        BindField::BranchId,
    ],
    scope: ScopeRequirement {
        company: true,
        branch: true,
        order: false,
        specification: false,
        version: false,
    },
    authority: READ,
    cross_owner: &["JOIN commerce_products p ON p.id=s.output_product_id"],
};

/// Exact attachment-source image for the manufacturing_spec target.
pub const PLAN_ATTACHMENT_SPECIFICATION_IMAGE: ReadPlan = ReadPlan {
    kind: RD_ATTACHMENT_SPECIFICATION_IMAGE,
    caller: "files.attachments|manufacturing.files",
    sql: "SELECT record.image::text image FROM (SELECT specification.id,specification.company_id,\n jsonb_build_object('specification',to_jsonb(specification),'lines',\n (SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=specification.id),\n 'operations',(SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=specification.id),\n 'products',(SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=specification.company_id AND (product.id=specification.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=specification.id))))) image\n FROM manufacturing_specifications specification) record WHERE record.id=? AND record.company_id=?",
    binds: &[BindField::Id, BindField::CompanyId],
    scope: ScopeRequirement {
        company: true,
        branch: false,
        order: false,
        specification: false,
        version: false,
    },
    authority: READ,
    cross_owner: &["(SELECT id,company_id,status,item_type FROM commerce_products) product"],
};

/// Exact attachment-source image for the planning_scenario target.
pub const PLAN_ATTACHMENT_SCENARIO_IMAGE: ReadPlan = ReadPlan {
    kind: RD_ATTACHMENT_SCENARIO_IMAGE,
    caller: "files.attachments|manufacturing.files",
    sql: "SELECT jsonb_build_object('native',record.image,'specification',specification.image,'warehouse',to_jsonb(warehouse))::text image\n FROM (SELECT scenario.id,scenario.company_id,scenario.specification_id,scenario.warehouse_id,\n jsonb_build_object('scenario',to_jsonb(scenario),\n 'comparison',(SELECT to_jsonb(comparison) FROM planning_scenarios comparison WHERE comparison.id=CASE WHEN scenario.context_json IS JSON OBJECT THEN scenario.context_json::jsonb->>'comparisonScenarioId' END AND comparison.company_id=scenario.company_id),\n 'recommendation',(SELECT to_jsonb(recommendation) FROM planning_recommendations recommendation WHERE recommendation.scenario_id=scenario.id),\n 'resources',(SELECT jsonb_agg(jsonb_build_object('allocation',to_jsonb(allocation),'resource',to_jsonb(resource),\n 'calendar',(SELECT jsonb_agg(to_jsonb(calendar) ORDER BY calendar.work_date) FROM production_resource_calendar calendar WHERE calendar.resource_id=resource.id)) ORDER BY allocation.id)\n FROM planning_resource_allocations allocation LEFT JOIN production_resources resource ON resource.id=allocation.resource_id AND resource.company_id=scenario.company_id WHERE allocation.scenario_id=scenario.id)) image\n FROM planning_scenarios scenario) record LEFT JOIN (SELECT specification.id,specification.company_id,\n jsonb_build_object('specification',to_jsonb(specification),'lines',\n (SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=specification.id),\n 'operations',(SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=specification.id),\n 'products',(SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=specification.company_id AND (product.id=specification.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=specification.id))))) image\n FROM manufacturing_specifications specification) specification ON specification.id=record.specification_id AND specification.company_id=record.company_id LEFT JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=record.warehouse_id AND warehouse.company_id=record.company_id WHERE record.id=? AND record.company_id=?",
    binds: &[BindField::Id, BindField::CompanyId],
    scope: ScopeRequirement {
        company: true,
        branch: false,
        order: false,
        specification: false,
        version: false,
    },
    authority: READ,
    cross_owner: &[
        "(SELECT id,company_id,status,item_type FROM commerce_products) product",
        "FROM planning_scenarios scenario",
        "LEFT JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse",
    ],
};

/// Exact attachment-source image for the production_run target.
pub const PLAN_ATTACHMENT_ORDER_IMAGE: ReadPlan = ReadPlan {
    kind: RD_ATTACHMENT_ORDER_IMAGE,
    caller: "files.attachments|manufacturing.files",
    sql: "SELECT jsonb_build_object('order',to_jsonb(record),'specification',specification.image,'recommendation',recommendation.image,'warehouse',to_jsonb(warehouse),\n 'reservations',(SELECT jsonb_agg(to_jsonb(reservation) ORDER BY reservation.id) FROM manufacturing_material_reservations reservation WHERE reservation.order_id=record.id),\n 'genealogy',(SELECT jsonb_agg(to_jsonb(genealogy) ORDER BY genealogy.id) FROM manufacturing_genealogy genealogy WHERE genealogy.order_id=record.id),\n 'costSnapshot',(SELECT to_jsonb(snapshot) FROM manufacturing_cost_snapshots snapshot WHERE snapshot.order_id=record.id),\n 'costMovements',(SELECT jsonb_agg(to_jsonb(movement) ORDER BY movement.id) FROM manufacturing_cost_movements movement WHERE movement.order_id=record.id AND movement.company_id=record.company_id),\n 'postings',(SELECT jsonb_agg(jsonb_build_object('posting',to_jsonb(posting),'profile',to_jsonb(profile)) ORDER BY posting.id) FROM manufacturing_order_postings posting LEFT JOIN manufacturing_accounting_profiles profile ON profile.id=posting.profile_id AND profile.company_id=posting.company_id WHERE posting.order_id=record.id AND posting.company_id=record.company_id),\n 'operations',(SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_operation_events operation WHERE operation.order_id=record.id))::text image\n FROM manufacturing_orders record LEFT JOIN (SELECT specification.id,specification.company_id,\n jsonb_build_object('specification',to_jsonb(specification),'lines',\n (SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=specification.id),\n 'operations',(SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=specification.id),\n 'products',(SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=specification.company_id AND (product.id=specification.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=specification.id))))) image\n FROM manufacturing_specifications specification) specification ON specification.id=record.specification_id AND specification.company_id=record.company_id\n LEFT JOIN (SELECT recommendation.id,recommendation.scenario_id,scenario.company_id,\n jsonb_build_object('recommendation',to_jsonb(recommendation),'scenario',scenario.image) image\n FROM planning_recommendations recommendation LEFT JOIN (SELECT scenario.id,scenario.company_id,scenario.specification_id,scenario.warehouse_id,\n jsonb_build_object('scenario',to_jsonb(scenario),\n 'comparison',(SELECT to_jsonb(comparison) FROM planning_scenarios comparison WHERE comparison.id=CASE WHEN scenario.context_json IS JSON OBJECT THEN scenario.context_json::jsonb->>'comparisonScenarioId' END AND comparison.company_id=scenario.company_id),\n 'recommendation',(SELECT to_jsonb(recommendation) FROM planning_recommendations recommendation WHERE recommendation.scenario_id=scenario.id),\n 'resources',(SELECT jsonb_agg(jsonb_build_object('allocation',to_jsonb(allocation),'resource',to_jsonb(resource),\n 'calendar',(SELECT jsonb_agg(to_jsonb(calendar) ORDER BY calendar.work_date) FROM production_resource_calendar calendar WHERE calendar.resource_id=resource.id)) ORDER BY allocation.id)\n FROM planning_resource_allocations allocation LEFT JOIN production_resources resource ON resource.id=allocation.resource_id AND resource.company_id=scenario.company_id WHERE allocation.scenario_id=scenario.id)) image\n FROM planning_scenarios scenario) scenario ON scenario.id=recommendation.scenario_id) recommendation ON recommendation.id=record.recommendation_id AND recommendation.company_id=record.company_id LEFT JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=record.warehouse_id AND warehouse.company_id=record.company_id WHERE record.id=? AND record.company_id=?",
    binds: &[BindField::Id, BindField::CompanyId],
    scope: ScopeRequirement {
        company: true,
        branch: false,
        order: false,
        specification: false,
        version: false,
    },
    authority: READ,
    cross_owner: &[
        "(SELECT id,company_id,status,item_type FROM commerce_products) product",
        "FROM planning_scenarios scenario",
        "LEFT JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse",
    ],
};

/// Exact executive production-cost evidence search (no query, no cursor, unenforced probe).
pub const PLAN_EXECUTIVE_COST_SEARCH: ReadPlan = ReadPlan {
    kind: RD_EXECUTIVE_COST_SEARCH,
    caller: "executive.main-evidence|manufacturing.evidence",
    sql: "SELECT m.id,m.order_id,m.movement_kind,m.amount_minor::text amount_minor,j.posted_at,m.version,m.journal_id,\n      j.status journal_status,j.currency,o.status order_status,o.version order_version,p.name product_name,w.name warehouse_name\n    FROM manufacturing_cost_movements m\n    JOIN manufacturing_orders o ON o.id=m.order_id AND o.company_id=m.company_id\n    JOIN manufacturing_specifications s ON s.id=o.specification_id\n    JOIN (SELECT \"id\",\"company_id\",\"sku\",\"name\",\"unit\",\"price_minor\",\"tax_bps\",\"status\",\"version\",\"tracking_mode\",\"item_type\" FROM commerce_products) p ON p.id=s.output_product_id AND p.company_id=o.company_id\n    JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"code\",\"name\",\"status\",\"version\" FROM commerce_warehouses) w ON w.id=o.warehouse_id AND w.company_id=o.company_id\n    JOIN (SELECT \"id\",\"company_id\",\"chart_id\",\"period_id\",\"journal_number\",\"entry_date\",\"currency\",\"fx_rate_micros\",\"source_type\",\"source_id\",\"memo\",\"status\",\"is_opening\",\"version\",\"created_by\",\"posted_by\",\"posted_at\",\"reversed_by\",\"reversed_at\",\"created_at\",\"updated_at\" FROM finance_journals) j ON j.id=m.journal_id AND j.company_id=m.company_id\n    JOIN (SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings) cs ON cs.company_id=o.company_id\n    WHERE m.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND o.status='completed' AND m.movement_kind IN ('material_issue','material_return','labor') AND j.status='posted' AND j.currency=? AND j.posted_at>=? AND j.posted_at<? AND cs.currency=j.currency AND EXISTS(SELECT 1 FROM (SELECT id FROM manufacturing_orders) purchased_production WHERE purchased_production.id=o.id)\n    ORDER BY j.posted_at DESC,m.id DESC LIMIT ?",
    binds: &[
        BindField::CompanyId,
        BindField::BranchId,
        BindField::BranchId,
        BindField::Currency,
        BindField::FromMs,
        BindField::ToMs,
        BindField::Limit,
    ],
    scope: ScopeRequirement {
        company: true,
        branch: true,
        order: false,
        specification: false,
        version: false,
    },
    authority: READ,
    cross_owner: &[
        "FROM commerce_products) p ON p.id=s.output_product_id",
        "FROM commerce_warehouses) w ON w.id=o.warehouse_id",
        "FROM finance_journals) j ON j.id=m.journal_id",
        "FROM commerce_settings) cs ON cs.company_id=o.company_id",
    ],
};

/// Exact executive production-cost evidence search (query, no cursor, unenforced probe).
pub const PLAN_EXECUTIVE_COST_SEARCH_QUERY: ReadPlan = ReadPlan {
    kind: RD_EXECUTIVE_COST_SEARCH_QUERY,
    caller: "executive.main-evidence|manufacturing.evidence",
    sql: "SELECT m.id,m.order_id,m.movement_kind,m.amount_minor::text amount_minor,j.posted_at,m.version,m.journal_id,\n      j.status journal_status,j.currency,o.status order_status,o.version order_version,p.name product_name,w.name warehouse_name\n    FROM manufacturing_cost_movements m\n    JOIN manufacturing_orders o ON o.id=m.order_id AND o.company_id=m.company_id\n    JOIN manufacturing_specifications s ON s.id=o.specification_id\n    JOIN (SELECT \"id\",\"company_id\",\"sku\",\"name\",\"unit\",\"price_minor\",\"tax_bps\",\"status\",\"version\",\"tracking_mode\",\"item_type\" FROM commerce_products) p ON p.id=s.output_product_id AND p.company_id=o.company_id\n    JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"code\",\"name\",\"status\",\"version\" FROM commerce_warehouses) w ON w.id=o.warehouse_id AND w.company_id=o.company_id\n    JOIN (SELECT \"id\",\"company_id\",\"chart_id\",\"period_id\",\"journal_number\",\"entry_date\",\"currency\",\"fx_rate_micros\",\"source_type\",\"source_id\",\"memo\",\"status\",\"is_opening\",\"version\",\"created_by\",\"posted_by\",\"posted_at\",\"reversed_by\",\"reversed_at\",\"created_at\",\"updated_at\" FROM finance_journals) j ON j.id=m.journal_id AND j.company_id=m.company_id\n    JOIN (SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings) cs ON cs.company_id=o.company_id\n    WHERE m.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND o.status='completed' AND m.movement_kind IN ('material_issue','material_return','labor') AND j.status='posted' AND j.currency=? AND j.posted_at>=? AND j.posted_at<? AND cs.currency=j.currency AND (position(lower(?) in lower(m.id))>0 OR position(lower(?) in lower(m.order_id))>0 OR position(lower(?) in lower(m.movement_kind))>0 OR position(lower(?) in lower(p.name))>0) AND EXISTS(SELECT 1 FROM (SELECT id FROM manufacturing_orders) purchased_production WHERE purchased_production.id=o.id)\n    ORDER BY j.posted_at DESC,m.id DESC LIMIT ?",
    binds: &[
        BindField::CompanyId,
        BindField::BranchId,
        BindField::BranchId,
        BindField::Currency,
        BindField::FromMs,
        BindField::ToMs,
        BindField::Query,
        BindField::Query,
        BindField::Query,
        BindField::Query,
        BindField::Limit,
    ],
    scope: ScopeRequirement {
        company: true,
        branch: true,
        order: false,
        specification: false,
        version: false,
    },
    authority: READ,
    cross_owner: &[
        "FROM commerce_products) p ON p.id=s.output_product_id",
        "FROM commerce_warehouses) w ON w.id=o.warehouse_id",
        "FROM finance_journals) j ON j.id=m.journal_id",
        "FROM commerce_settings) cs ON cs.company_id=o.company_id",
    ],
};

/// Exact executive production-cost evidence search (cursor, unenforced probe).
pub const PLAN_EXECUTIVE_COST_SEARCH_CURSOR: ReadPlan = ReadPlan {
    kind: RD_EXECUTIVE_COST_SEARCH_CURSOR,
    caller: "executive.main-evidence|manufacturing.evidence",
    sql: "SELECT m.id,m.order_id,m.movement_kind,m.amount_minor::text amount_minor,j.posted_at,m.version,m.journal_id,\n      j.status journal_status,j.currency,o.status order_status,o.version order_version,p.name product_name,w.name warehouse_name\n    FROM manufacturing_cost_movements m\n    JOIN manufacturing_orders o ON o.id=m.order_id AND o.company_id=m.company_id\n    JOIN manufacturing_specifications s ON s.id=o.specification_id\n    JOIN (SELECT \"id\",\"company_id\",\"sku\",\"name\",\"unit\",\"price_minor\",\"tax_bps\",\"status\",\"version\",\"tracking_mode\",\"item_type\" FROM commerce_products) p ON p.id=s.output_product_id AND p.company_id=o.company_id\n    JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"code\",\"name\",\"status\",\"version\" FROM commerce_warehouses) w ON w.id=o.warehouse_id AND w.company_id=o.company_id\n    JOIN (SELECT \"id\",\"company_id\",\"chart_id\",\"period_id\",\"journal_number\",\"entry_date\",\"currency\",\"fx_rate_micros\",\"source_type\",\"source_id\",\"memo\",\"status\",\"is_opening\",\"version\",\"created_by\",\"posted_by\",\"posted_at\",\"reversed_by\",\"reversed_at\",\"created_at\",\"updated_at\" FROM finance_journals) j ON j.id=m.journal_id AND j.company_id=m.company_id\n    JOIN (SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings) cs ON cs.company_id=o.company_id\n    WHERE m.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND o.status='completed' AND m.movement_kind IN ('material_issue','material_return','labor') AND j.status='posted' AND j.currency=? AND j.posted_at>=? AND j.posted_at<? AND cs.currency=j.currency AND (j.posted_at,m.id)<(?,?) AND EXISTS(SELECT 1 FROM (SELECT id FROM manufacturing_orders) purchased_production WHERE purchased_production.id=o.id)\n    ORDER BY j.posted_at DESC,m.id DESC LIMIT ?",
    binds: &[
        BindField::CompanyId,
        BindField::BranchId,
        BindField::BranchId,
        BindField::Currency,
        BindField::FromMs,
        BindField::ToMs,
        BindField::CursorPostedAt,
        BindField::CursorId,
        BindField::Limit,
    ],
    scope: ScopeRequirement {
        company: true,
        branch: true,
        order: false,
        specification: false,
        version: false,
    },
    authority: READ,
    cross_owner: &[
        "FROM commerce_products) p ON p.id=s.output_product_id",
        "FROM commerce_warehouses) w ON w.id=o.warehouse_id",
        "FROM finance_journals) j ON j.id=m.journal_id",
        "FROM commerce_settings) cs ON cs.company_id=o.company_id",
    ],
};

/// Exact executive production-cost evidence search (query and cursor, unenforced probe).
pub const PLAN_EXECUTIVE_COST_SEARCH_QUERY_CURSOR: ReadPlan = ReadPlan {
    kind: RD_EXECUTIVE_COST_SEARCH_QUERY_CURSOR,
    caller: "executive.main-evidence|manufacturing.evidence",
    sql: "SELECT m.id,m.order_id,m.movement_kind,m.amount_minor::text amount_minor,j.posted_at,m.version,m.journal_id,\n      j.status journal_status,j.currency,o.status order_status,o.version order_version,p.name product_name,w.name warehouse_name\n    FROM manufacturing_cost_movements m\n    JOIN manufacturing_orders o ON o.id=m.order_id AND o.company_id=m.company_id\n    JOIN manufacturing_specifications s ON s.id=o.specification_id\n    JOIN (SELECT \"id\",\"company_id\",\"sku\",\"name\",\"unit\",\"price_minor\",\"tax_bps\",\"status\",\"version\",\"tracking_mode\",\"item_type\" FROM commerce_products) p ON p.id=s.output_product_id AND p.company_id=o.company_id\n    JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"code\",\"name\",\"status\",\"version\" FROM commerce_warehouses) w ON w.id=o.warehouse_id AND w.company_id=o.company_id\n    JOIN (SELECT \"id\",\"company_id\",\"chart_id\",\"period_id\",\"journal_number\",\"entry_date\",\"currency\",\"fx_rate_micros\",\"source_type\",\"source_id\",\"memo\",\"status\",\"is_opening\",\"version\",\"created_by\",\"posted_by\",\"posted_at\",\"reversed_by\",\"reversed_at\",\"created_at\",\"updated_at\" FROM finance_journals) j ON j.id=m.journal_id AND j.company_id=m.company_id\n    JOIN (SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings) cs ON cs.company_id=o.company_id\n    WHERE m.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND o.status='completed' AND m.movement_kind IN ('material_issue','material_return','labor') AND j.status='posted' AND j.currency=? AND j.posted_at>=? AND j.posted_at<? AND cs.currency=j.currency AND (position(lower(?) in lower(m.id))>0 OR position(lower(?) in lower(m.order_id))>0 OR position(lower(?) in lower(m.movement_kind))>0 OR position(lower(?) in lower(p.name))>0) AND (j.posted_at,m.id)<(?,?) AND EXISTS(SELECT 1 FROM (SELECT id FROM manufacturing_orders) purchased_production WHERE purchased_production.id=o.id)\n    ORDER BY j.posted_at DESC,m.id DESC LIMIT ?",
    binds: &[
        BindField::CompanyId,
        BindField::BranchId,
        BindField::BranchId,
        BindField::Currency,
        BindField::FromMs,
        BindField::ToMs,
        BindField::Query,
        BindField::Query,
        BindField::Query,
        BindField::Query,
        BindField::CursorPostedAt,
        BindField::CursorId,
        BindField::Limit,
    ],
    scope: ScopeRequirement {
        company: true,
        branch: true,
        order: false,
        specification: false,
        version: false,
    },
    authority: READ,
    cross_owner: &[
        "FROM commerce_products) p ON p.id=s.output_product_id",
        "FROM commerce_warehouses) w ON w.id=o.warehouse_id",
        "FROM finance_journals) j ON j.id=m.journal_id",
        "FROM commerce_settings) cs ON cs.company_id=o.company_id",
    ],
};

/// Exact executive production-cost evidence search (no query, no cursor, enforced purchased probe).
pub const PLAN_EXECUTIVE_COST_SEARCH_ENFORCED: ReadPlan = ReadPlan {
    kind: RD_EXECUTIVE_COST_SEARCH_ENFORCED,
    caller: "executive.main-evidence|manufacturing.evidence",
    sql: "SELECT m.id,m.order_id,m.movement_kind,m.amount_minor::text amount_minor,j.posted_at,m.version,m.journal_id,\n      j.status journal_status,j.currency,o.status order_status,o.version order_version,p.name product_name,w.name warehouse_name\n    FROM manufacturing_cost_movements m\n    JOIN manufacturing_orders o ON o.id=m.order_id AND o.company_id=m.company_id\n    JOIN manufacturing_specifications s ON s.id=o.specification_id\n    JOIN (SELECT \"id\",\"company_id\",\"sku\",\"name\",\"unit\",\"price_minor\",\"tax_bps\",\"status\",\"version\",\"tracking_mode\",\"item_type\" FROM commerce_products) p ON p.id=s.output_product_id AND p.company_id=o.company_id\n    JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"code\",\"name\",\"status\",\"version\" FROM commerce_warehouses) w ON w.id=o.warehouse_id AND w.company_id=o.company_id\n    JOIN (SELECT \"id\",\"company_id\",\"chart_id\",\"period_id\",\"journal_number\",\"entry_date\",\"currency\",\"fx_rate_micros\",\"source_type\",\"source_id\",\"memo\",\"status\",\"is_opening\",\"version\",\"created_by\",\"posted_by\",\"posted_at\",\"reversed_by\",\"reversed_at\",\"created_at\",\"updated_at\" FROM finance_journals) j ON j.id=m.journal_id AND j.company_id=m.company_id\n    JOIN (SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings) cs ON cs.company_id=o.company_id\n    WHERE m.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND o.status='completed' AND m.movement_kind IN ('material_issue','material_return','labor') AND j.status='posted' AND j.currency=? AND j.posted_at>=? AND j.posted_at<? AND cs.currency=j.currency AND EXISTS(SELECT 1 FROM (WITH production_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT production_metric.id FROM (SELECT source.*,?::text department_id FROM (SELECT 'specification'::text kind,'manufacturing_spec'::text record_type,'manufacturing'::text module_id,'manufacturing.bom'::text capability,id,company_id,branch_id,advanced,witness FROM (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) spec\n UNION ALL SELECT 'order','manufacturing_order','manufacturing','manufacturing.execution',id,company_id,branch_id,advanced,witness FROM (SELECT o.id,o.company_id,o.branch_id,o.warehouse_id,recommendation.advanced,\n jsonb_build_object('order',jsonb_build_array(o.id,o.company_id,o.branch_id,o.warehouse_id,o.recommendation_id,o.specification_id,o.specification_version,o.planned_quantity_milli,o.created_by,o.created_at),'recommendation',recommendation.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) witness\n FROM manufacturing_orders o JOIN (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) recommendation ON recommendation.id=o.recommendation_id AND recommendation.company_id=o.company_id AND recommendation.branch_id=o.branch_id AND recommendation.warehouse_id=o.warehouse_id AND recommendation.specification_id=o.specification_id AND recommendation.specification_version=o.specification_version\n JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=o.specification_id AND specification.company_id=o.company_id\n JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=o.warehouse_id AND warehouse.company_id=o.company_id AND warehouse.branch_id=o.branch_id) production\n UNION ALL SELECT 'scenario','planning_scenario','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) scenario\n UNION ALL SELECT 'recommendation','planning_recommendation','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) recommendation) source) production_metric CROSS JOIN production_metric_clock WHERE production_metric.kind='order' AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=production_metric.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'finance.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=production_metric.branch_id OR g.scope_kind='department' AND g.scope_node_id=production_metric.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND (NOT production_metric.advanced OR ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing-mrp' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='manufacturing' AND parent.package_version IN (1)))))) purchased_production WHERE purchased_production.id=o.id)\n    ORDER BY j.posted_at DESC,m.id DESC LIMIT ?",
    binds: &[
        BindField::CompanyId,
        BindField::BranchId,
        BindField::BranchId,
        BindField::Currency,
        BindField::FromMs,
        BindField::ToMs,
        BindField::DepartmentId,
        BindField::AssignmentId,
        BindField::UserId,
        BindField::Role,
        BindField::Limit,
    ],
    scope: ScopeRequirement {
        company: true,
        branch: true,
        order: false,
        specification: false,
        version: false,
    },
    authority: READ,
    cross_owner: &[
        "FROM commerce_products) p ON p.id=s.output_product_id",
        "FROM commerce_warehouses) w ON w.id=o.warehouse_id",
        "FROM finance_journals) j ON j.id=m.journal_id",
        "FROM commerce_settings) cs ON cs.company_id=o.company_id",
        "EXISTS(SELECT 1 FROM (WITH production_metric_clock AS MATERIALIZED",
    ],
};

/// Exact executive production-cost evidence search (query, enforced purchased probe).
pub const PLAN_EXECUTIVE_COST_SEARCH_QUERY_ENFORCED: ReadPlan = ReadPlan {
    kind: RD_EXECUTIVE_COST_SEARCH_QUERY_ENFORCED,
    caller: "executive.main-evidence|manufacturing.evidence",
    sql: "SELECT m.id,m.order_id,m.movement_kind,m.amount_minor::text amount_minor,j.posted_at,m.version,m.journal_id,\n      j.status journal_status,j.currency,o.status order_status,o.version order_version,p.name product_name,w.name warehouse_name\n    FROM manufacturing_cost_movements m\n    JOIN manufacturing_orders o ON o.id=m.order_id AND o.company_id=m.company_id\n    JOIN manufacturing_specifications s ON s.id=o.specification_id\n    JOIN (SELECT \"id\",\"company_id\",\"sku\",\"name\",\"unit\",\"price_minor\",\"tax_bps\",\"status\",\"version\",\"tracking_mode\",\"item_type\" FROM commerce_products) p ON p.id=s.output_product_id AND p.company_id=o.company_id\n    JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"code\",\"name\",\"status\",\"version\" FROM commerce_warehouses) w ON w.id=o.warehouse_id AND w.company_id=o.company_id\n    JOIN (SELECT \"id\",\"company_id\",\"chart_id\",\"period_id\",\"journal_number\",\"entry_date\",\"currency\",\"fx_rate_micros\",\"source_type\",\"source_id\",\"memo\",\"status\",\"is_opening\",\"version\",\"created_by\",\"posted_by\",\"posted_at\",\"reversed_by\",\"reversed_at\",\"created_at\",\"updated_at\" FROM finance_journals) j ON j.id=m.journal_id AND j.company_id=m.company_id\n    JOIN (SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings) cs ON cs.company_id=o.company_id\n    WHERE m.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND o.status='completed' AND m.movement_kind IN ('material_issue','material_return','labor') AND j.status='posted' AND j.currency=? AND j.posted_at>=? AND j.posted_at<? AND cs.currency=j.currency AND (position(lower(?) in lower(m.id))>0 OR position(lower(?) in lower(m.order_id))>0 OR position(lower(?) in lower(m.movement_kind))>0 OR position(lower(?) in lower(p.name))>0) AND EXISTS(SELECT 1 FROM (WITH production_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT production_metric.id FROM (SELECT source.*,?::text department_id FROM (SELECT 'specification'::text kind,'manufacturing_spec'::text record_type,'manufacturing'::text module_id,'manufacturing.bom'::text capability,id,company_id,branch_id,advanced,witness FROM (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) spec\n UNION ALL SELECT 'order','manufacturing_order','manufacturing','manufacturing.execution',id,company_id,branch_id,advanced,witness FROM (SELECT o.id,o.company_id,o.branch_id,o.warehouse_id,recommendation.advanced,\n jsonb_build_object('order',jsonb_build_array(o.id,o.company_id,o.branch_id,o.warehouse_id,o.recommendation_id,o.specification_id,o.specification_version,o.planned_quantity_milli,o.created_by,o.created_at),'recommendation',recommendation.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) witness\n FROM manufacturing_orders o JOIN (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) recommendation ON recommendation.id=o.recommendation_id AND recommendation.company_id=o.company_id AND recommendation.branch_id=o.branch_id AND recommendation.warehouse_id=o.warehouse_id AND recommendation.specification_id=o.specification_id AND recommendation.specification_version=o.specification_version\n JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=o.specification_id AND specification.company_id=o.company_id\n JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=o.warehouse_id AND warehouse.company_id=o.company_id AND warehouse.branch_id=o.branch_id) production\n UNION ALL SELECT 'scenario','planning_scenario','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) scenario\n UNION ALL SELECT 'recommendation','planning_recommendation','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) recommendation) source) production_metric CROSS JOIN production_metric_clock WHERE production_metric.kind='order' AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=production_metric.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'finance.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=production_metric.branch_id OR g.scope_kind='department' AND g.scope_node_id=production_metric.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND (NOT production_metric.advanced OR ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing-mrp' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='manufacturing' AND parent.package_version IN (1)))))) purchased_production WHERE purchased_production.id=o.id)\n    ORDER BY j.posted_at DESC,m.id DESC LIMIT ?",
    binds: &[
        BindField::CompanyId,
        BindField::BranchId,
        BindField::BranchId,
        BindField::Currency,
        BindField::FromMs,
        BindField::ToMs,
        BindField::Query,
        BindField::Query,
        BindField::Query,
        BindField::Query,
        BindField::DepartmentId,
        BindField::AssignmentId,
        BindField::UserId,
        BindField::Role,
        BindField::Limit,
    ],
    scope: ScopeRequirement {
        company: true,
        branch: true,
        order: false,
        specification: false,
        version: false,
    },
    authority: READ,
    cross_owner: &[
        "FROM commerce_products) p ON p.id=s.output_product_id",
        "FROM commerce_warehouses) w ON w.id=o.warehouse_id",
        "FROM finance_journals) j ON j.id=m.journal_id",
        "FROM commerce_settings) cs ON cs.company_id=o.company_id",
        "EXISTS(SELECT 1 FROM (WITH production_metric_clock AS MATERIALIZED",
    ],
};

/// Exact executive production-cost evidence search (cursor, enforced purchased probe).
pub const PLAN_EXECUTIVE_COST_SEARCH_CURSOR_ENFORCED: ReadPlan = ReadPlan {
    kind: RD_EXECUTIVE_COST_SEARCH_CURSOR_ENFORCED,
    caller: "executive.main-evidence|manufacturing.evidence",
    sql: "SELECT m.id,m.order_id,m.movement_kind,m.amount_minor::text amount_minor,j.posted_at,m.version,m.journal_id,\n      j.status journal_status,j.currency,o.status order_status,o.version order_version,p.name product_name,w.name warehouse_name\n    FROM manufacturing_cost_movements m\n    JOIN manufacturing_orders o ON o.id=m.order_id AND o.company_id=m.company_id\n    JOIN manufacturing_specifications s ON s.id=o.specification_id\n    JOIN (SELECT \"id\",\"company_id\",\"sku\",\"name\",\"unit\",\"price_minor\",\"tax_bps\",\"status\",\"version\",\"tracking_mode\",\"item_type\" FROM commerce_products) p ON p.id=s.output_product_id AND p.company_id=o.company_id\n    JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"code\",\"name\",\"status\",\"version\" FROM commerce_warehouses) w ON w.id=o.warehouse_id AND w.company_id=o.company_id\n    JOIN (SELECT \"id\",\"company_id\",\"chart_id\",\"period_id\",\"journal_number\",\"entry_date\",\"currency\",\"fx_rate_micros\",\"source_type\",\"source_id\",\"memo\",\"status\",\"is_opening\",\"version\",\"created_by\",\"posted_by\",\"posted_at\",\"reversed_by\",\"reversed_at\",\"created_at\",\"updated_at\" FROM finance_journals) j ON j.id=m.journal_id AND j.company_id=m.company_id\n    JOIN (SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings) cs ON cs.company_id=o.company_id\n    WHERE m.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND o.status='completed' AND m.movement_kind IN ('material_issue','material_return','labor') AND j.status='posted' AND j.currency=? AND j.posted_at>=? AND j.posted_at<? AND cs.currency=j.currency AND (j.posted_at,m.id)<(?,?) AND EXISTS(SELECT 1 FROM (WITH production_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT production_metric.id FROM (SELECT source.*,?::text department_id FROM (SELECT 'specification'::text kind,'manufacturing_spec'::text record_type,'manufacturing'::text module_id,'manufacturing.bom'::text capability,id,company_id,branch_id,advanced,witness FROM (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) spec\n UNION ALL SELECT 'order','manufacturing_order','manufacturing','manufacturing.execution',id,company_id,branch_id,advanced,witness FROM (SELECT o.id,o.company_id,o.branch_id,o.warehouse_id,recommendation.advanced,\n jsonb_build_object('order',jsonb_build_array(o.id,o.company_id,o.branch_id,o.warehouse_id,o.recommendation_id,o.specification_id,o.specification_version,o.planned_quantity_milli,o.created_by,o.created_at),'recommendation',recommendation.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) witness\n FROM manufacturing_orders o JOIN (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) recommendation ON recommendation.id=o.recommendation_id AND recommendation.company_id=o.company_id AND recommendation.branch_id=o.branch_id AND recommendation.warehouse_id=o.warehouse_id AND recommendation.specification_id=o.specification_id AND recommendation.specification_version=o.specification_version\n JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=o.specification_id AND specification.company_id=o.company_id\n JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=o.warehouse_id AND warehouse.company_id=o.company_id AND warehouse.branch_id=o.branch_id) production\n UNION ALL SELECT 'scenario','planning_scenario','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) scenario\n UNION ALL SELECT 'recommendation','planning_recommendation','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) recommendation) source) production_metric CROSS JOIN production_metric_clock WHERE production_metric.kind='order' AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=production_metric.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'finance.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=production_metric.branch_id OR g.scope_kind='department' AND g.scope_node_id=production_metric.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND (NOT production_metric.advanced OR ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing-mrp' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='manufacturing' AND parent.package_version IN (1)))))) purchased_production WHERE purchased_production.id=o.id)\n    ORDER BY j.posted_at DESC,m.id DESC LIMIT ?",
    binds: &[
        BindField::CompanyId,
        BindField::BranchId,
        BindField::BranchId,
        BindField::Currency,
        BindField::FromMs,
        BindField::ToMs,
        BindField::CursorPostedAt,
        BindField::CursorId,
        BindField::DepartmentId,
        BindField::AssignmentId,
        BindField::UserId,
        BindField::Role,
        BindField::Limit,
    ],
    scope: ScopeRequirement {
        company: true,
        branch: true,
        order: false,
        specification: false,
        version: false,
    },
    authority: READ,
    cross_owner: &[
        "FROM commerce_products) p ON p.id=s.output_product_id",
        "FROM commerce_warehouses) w ON w.id=o.warehouse_id",
        "FROM finance_journals) j ON j.id=m.journal_id",
        "FROM commerce_settings) cs ON cs.company_id=o.company_id",
        "EXISTS(SELECT 1 FROM (WITH production_metric_clock AS MATERIALIZED",
    ],
};

/// Exact executive production-cost evidence search (query and cursor, enforced purchased probe).
pub const PLAN_EXECUTIVE_COST_SEARCH_QUERY_CURSOR_ENFORCED: ReadPlan = ReadPlan {
    kind: RD_EXECUTIVE_COST_SEARCH_QUERY_CURSOR_ENFORCED,
    caller: "executive.main-evidence|manufacturing.evidence",
    sql: "SELECT m.id,m.order_id,m.movement_kind,m.amount_minor::text amount_minor,j.posted_at,m.version,m.journal_id,\n      j.status journal_status,j.currency,o.status order_status,o.version order_version,p.name product_name,w.name warehouse_name\n    FROM manufacturing_cost_movements m\n    JOIN manufacturing_orders o ON o.id=m.order_id AND o.company_id=m.company_id\n    JOIN manufacturing_specifications s ON s.id=o.specification_id\n    JOIN (SELECT \"id\",\"company_id\",\"sku\",\"name\",\"unit\",\"price_minor\",\"tax_bps\",\"status\",\"version\",\"tracking_mode\",\"item_type\" FROM commerce_products) p ON p.id=s.output_product_id AND p.company_id=o.company_id\n    JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"code\",\"name\",\"status\",\"version\" FROM commerce_warehouses) w ON w.id=o.warehouse_id AND w.company_id=o.company_id\n    JOIN (SELECT \"id\",\"company_id\",\"chart_id\",\"period_id\",\"journal_number\",\"entry_date\",\"currency\",\"fx_rate_micros\",\"source_type\",\"source_id\",\"memo\",\"status\",\"is_opening\",\"version\",\"created_by\",\"posted_by\",\"posted_at\",\"reversed_by\",\"reversed_at\",\"created_at\",\"updated_at\" FROM finance_journals) j ON j.id=m.journal_id AND j.company_id=m.company_id\n    JOIN (SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings) cs ON cs.company_id=o.company_id\n    WHERE m.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND o.status='completed' AND m.movement_kind IN ('material_issue','material_return','labor') AND j.status='posted' AND j.currency=? AND j.posted_at>=? AND j.posted_at<? AND cs.currency=j.currency AND (position(lower(?) in lower(m.id))>0 OR position(lower(?) in lower(m.order_id))>0 OR position(lower(?) in lower(m.movement_kind))>0 OR position(lower(?) in lower(p.name))>0) AND (j.posted_at,m.id)<(?,?) AND EXISTS(SELECT 1 FROM (WITH production_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT production_metric.id FROM (SELECT source.*,?::text department_id FROM (SELECT 'specification'::text kind,'manufacturing_spec'::text record_type,'manufacturing'::text module_id,'manufacturing.bom'::text capability,id,company_id,branch_id,advanced,witness FROM (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) spec\n UNION ALL SELECT 'order','manufacturing_order','manufacturing','manufacturing.execution',id,company_id,branch_id,advanced,witness FROM (SELECT o.id,o.company_id,o.branch_id,o.warehouse_id,recommendation.advanced,\n jsonb_build_object('order',jsonb_build_array(o.id,o.company_id,o.branch_id,o.warehouse_id,o.recommendation_id,o.specification_id,o.specification_version,o.planned_quantity_milli,o.created_by,o.created_at),'recommendation',recommendation.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) witness\n FROM manufacturing_orders o JOIN (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) recommendation ON recommendation.id=o.recommendation_id AND recommendation.company_id=o.company_id AND recommendation.branch_id=o.branch_id AND recommendation.warehouse_id=o.warehouse_id AND recommendation.specification_id=o.specification_id AND recommendation.specification_version=o.specification_version\n JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=o.specification_id AND specification.company_id=o.company_id\n JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=o.warehouse_id AND warehouse.company_id=o.company_id AND warehouse.branch_id=o.branch_id) production\n UNION ALL SELECT 'scenario','planning_scenario','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) scenario\n UNION ALL SELECT 'recommendation','planning_recommendation','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) recommendation) source) production_metric CROSS JOIN production_metric_clock WHERE production_metric.kind='order' AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=production_metric.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'finance.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=production_metric.branch_id OR g.scope_kind='department' AND g.scope_node_id=production_metric.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND (NOT production_metric.advanced OR ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing-mrp' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='manufacturing' AND parent.package_version IN (1)))))) purchased_production WHERE purchased_production.id=o.id)\n    ORDER BY j.posted_at DESC,m.id DESC LIMIT ?",
    binds: &[
        BindField::CompanyId,
        BindField::BranchId,
        BindField::BranchId,
        BindField::Currency,
        BindField::FromMs,
        BindField::ToMs,
        BindField::Query,
        BindField::Query,
        BindField::Query,
        BindField::Query,
        BindField::CursorPostedAt,
        BindField::CursorId,
        BindField::DepartmentId,
        BindField::AssignmentId,
        BindField::UserId,
        BindField::Role,
        BindField::Limit,
    ],
    scope: ScopeRequirement {
        company: true,
        branch: true,
        order: false,
        specification: false,
        version: false,
    },
    authority: READ,
    cross_owner: &[
        "FROM commerce_products) p ON p.id=s.output_product_id",
        "FROM commerce_warehouses) w ON w.id=o.warehouse_id",
        "FROM finance_journals) j ON j.id=m.journal_id",
        "FROM commerce_settings) cs ON cs.company_id=o.company_id",
        "EXISTS(SELECT 1 FROM (WITH production_metric_clock AS MATERIALIZED",
    ],
};

/// Exact executive production-cost evidence single-record read (unenforced probe).
pub const PLAN_EXECUTIVE_COST_READ: ReadPlan = ReadPlan {
    kind: RD_EXECUTIVE_COST_READ,
    caller: "executive.main-evidence|manufacturing.evidence",
    sql: "SELECT m.id,m.order_id,m.movement_kind,m.amount_minor::text amount_minor,j.posted_at,m.version,m.journal_id,\n      j.status journal_status,j.currency,o.status order_status,o.version order_version,p.name product_name,w.name warehouse_name\n    FROM manufacturing_cost_movements m\n    JOIN manufacturing_orders o ON o.id=m.order_id AND o.company_id=m.company_id\n    JOIN manufacturing_specifications s ON s.id=o.specification_id\n    JOIN (SELECT \"id\",\"company_id\",\"sku\",\"name\",\"unit\",\"price_minor\",\"tax_bps\",\"status\",\"version\",\"tracking_mode\",\"item_type\" FROM commerce_products) p ON p.id=s.output_product_id AND p.company_id=o.company_id\n    JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"code\",\"name\",\"status\",\"version\" FROM commerce_warehouses) w ON w.id=o.warehouse_id AND w.company_id=o.company_id\n    JOIN (SELECT \"id\",\"company_id\",\"chart_id\",\"period_id\",\"journal_number\",\"entry_date\",\"currency\",\"fx_rate_micros\",\"source_type\",\"source_id\",\"memo\",\"status\",\"is_opening\",\"version\",\"created_by\",\"posted_by\",\"posted_at\",\"reversed_by\",\"reversed_at\",\"created_at\",\"updated_at\" FROM finance_journals) j ON j.id=m.journal_id AND j.company_id=m.company_id\n    JOIN (SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings) cs ON cs.company_id=o.company_id\n    WHERE m.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND o.status='completed' AND m.movement_kind IN ('material_issue','material_return','labor') AND j.status='posted' AND j.currency=? AND j.posted_at>=? AND j.posted_at<? AND cs.currency=j.currency AND m.id=? AND EXISTS(SELECT 1 FROM (SELECT id FROM manufacturing_orders) purchased_production WHERE purchased_production.id=o.id)\n    ORDER BY j.posted_at DESC,m.id DESC LIMIT ?",
    binds: &[
        BindField::CompanyId,
        BindField::BranchId,
        BindField::BranchId,
        BindField::Currency,
        BindField::FromMs,
        BindField::ToMs,
        BindField::RecordId,
        BindField::Limit,
    ],
    scope: ScopeRequirement {
        company: true,
        branch: true,
        order: false,
        specification: false,
        version: false,
    },
    authority: READ,
    cross_owner: &[
        "FROM commerce_products) p ON p.id=s.output_product_id",
        "FROM commerce_warehouses) w ON w.id=o.warehouse_id",
        "FROM finance_journals) j ON j.id=m.journal_id",
        "FROM commerce_settings) cs ON cs.company_id=o.company_id",
    ],
};

/// Exact executive production-cost evidence single-record read (enforced purchased probe).
pub const PLAN_EXECUTIVE_COST_READ_ENFORCED: ReadPlan = ReadPlan {
    kind: RD_EXECUTIVE_COST_READ_ENFORCED,
    caller: "executive.main-evidence|manufacturing.evidence",
    sql: "SELECT m.id,m.order_id,m.movement_kind,m.amount_minor::text amount_minor,j.posted_at,m.version,m.journal_id,\n      j.status journal_status,j.currency,o.status order_status,o.version order_version,p.name product_name,w.name warehouse_name\n    FROM manufacturing_cost_movements m\n    JOIN manufacturing_orders o ON o.id=m.order_id AND o.company_id=m.company_id\n    JOIN manufacturing_specifications s ON s.id=o.specification_id\n    JOIN (SELECT \"id\",\"company_id\",\"sku\",\"name\",\"unit\",\"price_minor\",\"tax_bps\",\"status\",\"version\",\"tracking_mode\",\"item_type\" FROM commerce_products) p ON p.id=s.output_product_id AND p.company_id=o.company_id\n    JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"code\",\"name\",\"status\",\"version\" FROM commerce_warehouses) w ON w.id=o.warehouse_id AND w.company_id=o.company_id\n    JOIN (SELECT \"id\",\"company_id\",\"chart_id\",\"period_id\",\"journal_number\",\"entry_date\",\"currency\",\"fx_rate_micros\",\"source_type\",\"source_id\",\"memo\",\"status\",\"is_opening\",\"version\",\"created_by\",\"posted_by\",\"posted_at\",\"reversed_by\",\"reversed_at\",\"created_at\",\"updated_at\" FROM finance_journals) j ON j.id=m.journal_id AND j.company_id=m.company_id\n    JOIN (SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings) cs ON cs.company_id=o.company_id\n    WHERE m.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND o.status='completed' AND m.movement_kind IN ('material_issue','material_return','labor') AND j.status='posted' AND j.currency=? AND j.posted_at>=? AND j.posted_at<? AND cs.currency=j.currency AND m.id=? AND EXISTS(SELECT 1 FROM (WITH production_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT production_metric.id FROM (SELECT source.*,?::text department_id FROM (SELECT 'specification'::text kind,'manufacturing_spec'::text record_type,'manufacturing'::text module_id,'manufacturing.bom'::text capability,id,company_id,branch_id,advanced,witness FROM (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) spec\n UNION ALL SELECT 'order','manufacturing_order','manufacturing','manufacturing.execution',id,company_id,branch_id,advanced,witness FROM (SELECT o.id,o.company_id,o.branch_id,o.warehouse_id,recommendation.advanced,\n jsonb_build_object('order',jsonb_build_array(o.id,o.company_id,o.branch_id,o.warehouse_id,o.recommendation_id,o.specification_id,o.specification_version,o.planned_quantity_milli,o.created_by,o.created_at),'recommendation',recommendation.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) witness\n FROM manufacturing_orders o JOIN (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) recommendation ON recommendation.id=o.recommendation_id AND recommendation.company_id=o.company_id AND recommendation.branch_id=o.branch_id AND recommendation.warehouse_id=o.warehouse_id AND recommendation.specification_id=o.specification_id AND recommendation.specification_version=o.specification_version\n JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=o.specification_id AND specification.company_id=o.company_id\n JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=o.warehouse_id AND warehouse.company_id=o.company_id AND warehouse.branch_id=o.branch_id) production\n UNION ALL SELECT 'scenario','planning_scenario','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) scenario\n UNION ALL SELECT 'recommendation','planning_recommendation','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) recommendation) source) production_metric CROSS JOIN production_metric_clock WHERE production_metric.kind='order' AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=production_metric.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'finance.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=production_metric.branch_id OR g.scope_kind='department' AND g.scope_node_id=production_metric.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND (NOT production_metric.advanced OR ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing-mrp' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='manufacturing' AND parent.package_version IN (1)))))) purchased_production WHERE purchased_production.id=o.id)\n    ORDER BY j.posted_at DESC,m.id DESC LIMIT ?",
    binds: &[
        BindField::CompanyId,
        BindField::BranchId,
        BindField::BranchId,
        BindField::Currency,
        BindField::FromMs,
        BindField::ToMs,
        BindField::RecordId,
        BindField::DepartmentId,
        BindField::AssignmentId,
        BindField::UserId,
        BindField::Role,
        BindField::Limit,
    ],
    scope: ScopeRequirement {
        company: true,
        branch: true,
        order: false,
        specification: false,
        version: false,
    },
    authority: READ,
    cross_owner: &[
        "FROM commerce_products) p ON p.id=s.output_product_id",
        "FROM commerce_warehouses) w ON w.id=o.warehouse_id",
        "FROM finance_journals) j ON j.id=m.journal_id",
        "FROM commerce_settings) cs ON cs.company_id=o.company_id",
        "EXISTS(SELECT 1 FROM (WITH production_metric_clock AS MATERIALIZED",
    ],
};

/// Exact purchase assignment-current guard projection for records.read (purchases.ts current).
pub const PLAN_PURCHASE_ASSIGNMENT_READ: ReadPlan = ReadPlan {
    kind: RD_PURCHASE_ASSIGNMENT_READ,
    caller: "manufacturing.purchase|planning.purchase",
    sql: "SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=production_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=production_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=production_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) production_scope",
    binds: &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::CompanyId, BindField::BranchId, BindField::DepartmentId],
    scope: ScopeRequirement { company: true, branch: true, order: false, specification: false, version: false },
    authority: READ,
    cross_owner: &[
        "FROM assignments g WHERE g.id=?",
        "iam_role_allows(g.role,g.company_id,'records.read')",
    ],
};

/// Exact purchase assignment-current guard projection for records.write (purchases.ts current).
pub const PLAN_PURCHASE_ASSIGNMENT_WRITE: ReadPlan = ReadPlan {
    kind: RD_PURCHASE_ASSIGNMENT_WRITE,
    caller: "manufacturing.purchase|planning.purchase",
    sql: "SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=production_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.write')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=production_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=production_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) production_scope",
    binds: &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::CompanyId, BindField::BranchId, BindField::DepartmentId],
    scope: ScopeRequirement { company: true, branch: true, order: false, specification: false, version: false },
    authority: Authority { permission: "records.write", module: "planning|manufacturing", source: "records.source" },
    cross_owner: &[
        "FROM assignments g WHERE g.id=?",
        "iam_role_allows(g.role,g.company_id,'records.write')",
    ],
};

/// Exact purchase assignment-current guard projection for records.review (purchases.ts current).
pub const PLAN_PURCHASE_ASSIGNMENT_REVIEW: ReadPlan = ReadPlan {
    kind: RD_PURCHASE_ASSIGNMENT_REVIEW,
    caller: "manufacturing.purchase|planning.purchase",
    sql: "SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=production_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.review')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=production_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=production_scope.department_id)) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) production_scope",
    binds: &[BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::CompanyId, BindField::BranchId, BindField::DepartmentId],
    scope: ScopeRequirement { company: true, branch: true, order: false, specification: false, version: false },
    authority: Authority { permission: "records.review", module: "planning|manufacturing", source: "records.source" },
    cross_owner: &[
        "FROM assignments g WHERE g.id=?",
        "iam_role_allows(g.role,g.company_id,'records.review')",
    ],
};

/// Exact purchase source witness read for the specification target (purchases.ts source).
pub const PLAN_PURCHASE_SOURCE_SPECIFICATION: ReadPlan = ReadPlan {
    kind: RD_PURCHASE_SOURCE_SPECIFICATION,
    caller: "manufacturing.purchase|planning.purchase",
    sql: "SELECT id,advanced,witness::text witness FROM (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) actual_production WHERE id=? AND company_id=? AND (branch_id IS NULL OR ?::text IS NULL OR branch_id=?)",
    binds: &[BindField::Id, BindField::CompanyId, BindField::BranchId, BindField::BranchId],
    scope: ScopeRequirement { company: true, branch: true, order: false, specification: false, version: false },
    authority: READ,
    cross_owner: &[
        "(SELECT id,company_id,status,item_type FROM commerce_products) product",
    ],
};

/// Exact purchase source witness read for the scenario target (purchases.ts source).
pub const PLAN_PURCHASE_SOURCE_SCENARIO: ReadPlan = ReadPlan {
    kind: RD_PURCHASE_SOURCE_SCENARIO,
    caller: "manufacturing.purchase|planning.purchase",
    sql: "SELECT id,advanced,source_witness::text witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) actual_production WHERE id=? AND company_id=? AND (branch_id IS NULL OR ?::text IS NULL OR branch_id=?)",
    binds: &[BindField::Id, BindField::CompanyId, BindField::BranchId, BindField::BranchId],
    scope: ScopeRequirement { company: true, branch: true, order: false, specification: false, version: false },
    authority: READ,
    cross_owner: &[
        "FROM planning_scenarios s",
        "(SELECT id,company_id,status,item_type FROM commerce_products) product",
        "(SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse",
    ],
};

/// Exact purchase source witness read for the recommendation target (purchases.ts source).
pub const PLAN_PURCHASE_SOURCE_RECOMMENDATION: ReadPlan = ReadPlan {
    kind: RD_PURCHASE_SOURCE_RECOMMENDATION,
    caller: "manufacturing.purchase|planning.purchase",
    sql: "SELECT id,advanced,source_witness::text witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) actual_production WHERE id=? AND company_id=? AND (branch_id IS NULL OR ?::text IS NULL OR branch_id=?)",
    binds: &[BindField::Id, BindField::CompanyId, BindField::BranchId, BindField::BranchId],
    scope: ScopeRequirement { company: true, branch: true, order: false, specification: false, version: false },
    authority: READ,
    cross_owner: &[
        "FROM planning_recommendations r",
        "(SELECT id,company_id,status,item_type FROM commerce_products) product",
        "(SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse",
    ],
};

/// Exact purchase source witness read for the order target (purchases.ts source).
pub const PLAN_PURCHASE_SOURCE_ORDER: ReadPlan = ReadPlan {
    kind: RD_PURCHASE_SOURCE_ORDER,
    caller: "manufacturing.purchase|planning.purchase",
    sql: "SELECT id,advanced,witness::text witness FROM (SELECT o.id,o.company_id,o.branch_id,o.warehouse_id,recommendation.advanced,\n jsonb_build_object('order',jsonb_build_array(o.id,o.company_id,o.branch_id,o.warehouse_id,o.recommendation_id,o.specification_id,o.specification_version,o.planned_quantity_milli,o.created_by,o.created_at),'recommendation',recommendation.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) witness\n FROM manufacturing_orders o JOIN (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) recommendation ON recommendation.id=o.recommendation_id AND recommendation.company_id=o.company_id AND recommendation.branch_id=o.branch_id AND recommendation.warehouse_id=o.warehouse_id AND recommendation.specification_id=o.specification_id AND recommendation.specification_version=o.specification_version\n JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=o.specification_id AND specification.company_id=o.company_id\n JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=o.warehouse_id AND warehouse.company_id=o.company_id AND warehouse.branch_id=o.branch_id) actual_production WHERE id=? AND company_id=? AND (branch_id IS NULL OR ?::text IS NULL OR branch_id=?)",
    binds: &[BindField::Id, BindField::CompanyId, BindField::BranchId, BindField::BranchId],
    scope: ScopeRequirement { company: true, branch: true, order: false, specification: false, version: false },
    authority: READ,
    cross_owner: &[
        "FROM planning_recommendations r",
        "FROM planning_scenarios s",
        "(SELECT id,company_id,status,item_type FROM commerce_products) product",
        "(SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse",
    ],
};

/// Exact purchase source witness read for the resource target (purchases.ts source).
pub const PLAN_PURCHASE_SOURCE_RESOURCE: ReadPlan = ReadPlan {
    kind: RD_PURCHASE_SOURCE_RESOURCE,
    caller: "manufacturing.purchase|planning.purchase",
    sql: "SELECT id,advanced,witness::text witness FROM (SELECT id,company_id,branch_id,false advanced,jsonb_build_array(id,company_id,branch_id,created_by,created_at) witness FROM production_resources) actual_production WHERE id=? AND company_id=? AND (branch_id IS NULL OR ?::text IS NULL OR branch_id=?)",
    binds: &[BindField::Id, BindField::CompanyId, BindField::BranchId, BindField::BranchId],
    scope: ScopeRequirement { company: true, branch: true, order: false, specification: false, version: false },
    authority: READ,
    cross_owner: &[
        "FROM production_resources) actual_production",
    ],
};

/// Exact purchase source witness read for the accounting target (purchases.ts source).
pub const PLAN_PURCHASE_SOURCE_ACCOUNTING: ReadPlan = ReadPlan {
    kind: RD_PURCHASE_SOURCE_ACCOUNTING,
    caller: "manufacturing.purchase|planning.purchase",
    sql: "SELECT id,advanced,witness::text witness FROM (SELECT id,company_id,NULL::text branch_id,false advanced,to_jsonb(profile)-'status'-'version'-'updated_at'-'reviewed_by' witness FROM manufacturing_accounting_profiles profile) actual_production WHERE id=? AND company_id=? AND (branch_id IS NULL OR ?::text IS NULL OR branch_id=?)",
    binds: &[BindField::Id, BindField::CompanyId, BindField::BranchId, BindField::BranchId],
    scope: ScopeRequirement { company: true, branch: true, order: false, specification: false, version: false },
    authority: READ,
    cross_owner: &[],
};

/// Exact approved-specification probe for the scenario target (purchases.ts currentPlanningSpecification).
pub const PLAN_PURCHASE_APPROVED_SCENARIO: ReadPlan = ReadPlan {
    kind: RD_PURCHASE_APPROVED_SCENARIO,
    caller: "manufacturing.purchase|planning.purchase",
    sql: "SELECT 1 FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) source JOIN manufacturing_specifications spec ON spec.id=source.specification_id AND spec.company_id=source.company_id AND spec.version=source.specification_version AND spec.status='approved' WHERE source.id=? AND source.company_id=?",
    binds: &[BindField::Id, BindField::CompanyId],
    scope: ScopeRequirement { company: true, branch: false, order: false, specification: false, version: false },
    authority: WRITE_REVIEW,
    cross_owner: &[
        "FROM planning_scenarios s",
        "(SELECT id,company_id,status,item_type FROM commerce_products) product",
        "(SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse",
    ],
};

/// Exact approved-specification probe for the recommendation target (purchases.ts currentPlanningSpecification).
pub const PLAN_PURCHASE_APPROVED_RECOMMENDATION: ReadPlan = ReadPlan {
    kind: RD_PURCHASE_APPROVED_RECOMMENDATION,
    caller: "manufacturing.purchase|planning.purchase",
    sql: "SELECT 1 FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) source JOIN manufacturing_specifications spec ON spec.id=source.specification_id AND spec.company_id=source.company_id AND spec.version=source.specification_version AND spec.status='approved' WHERE source.id=? AND source.company_id=?",
    binds: &[BindField::Id, BindField::CompanyId],
    scope: ScopeRequirement { company: true, branch: false, order: false, specification: false, version: false },
    authority: WRITE_REVIEW,
    cross_owner: &[
        "FROM planning_recommendations r",
        "(SELECT id,company_id,status,item_type FROM commerce_products) product",
        "(SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse",
    ],
};

/// Exact workspace purchase record snapshot (purchases.ts manufacturingWorkspacePurchases).
pub const PLAN_PURCHASE_WORKSPACE_RECORDS: ReadPlan = ReadPlan {
    kind: RD_PURCHASE_WORKSPACE_RECORDS,
    caller: "manufacturing.purchase|planning.purchase",
    sql: "SELECT id,capability,advanced FROM (SELECT 'specification'::text kind,'manufacturing_spec'::text record_type,'manufacturing'::text module_id,'manufacturing.bom'::text capability,id,company_id,branch_id,advanced,witness FROM (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) spec\n UNION ALL SELECT 'order','manufacturing_order','manufacturing','manufacturing.execution',id,company_id,branch_id,advanced,witness FROM (SELECT o.id,o.company_id,o.branch_id,o.warehouse_id,recommendation.advanced,\n jsonb_build_object('order',jsonb_build_array(o.id,o.company_id,o.branch_id,o.warehouse_id,o.recommendation_id,o.specification_id,o.specification_version,o.planned_quantity_milli,o.created_by,o.created_at),'recommendation',recommendation.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) witness\n FROM manufacturing_orders o JOIN (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) recommendation ON recommendation.id=o.recommendation_id AND recommendation.company_id=o.company_id AND recommendation.branch_id=o.branch_id AND recommendation.warehouse_id=o.warehouse_id AND recommendation.specification_id=o.specification_id AND recommendation.specification_version=o.specification_version\n JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=o.specification_id AND specification.company_id=o.company_id\n JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=o.warehouse_id AND warehouse.company_id=o.company_id AND warehouse.branch_id=o.branch_id) production\n UNION ALL SELECT 'scenario','planning_scenario','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) scenario\n UNION ALL SELECT 'recommendation','planning_recommendation','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) recommendation) production_workspace_source WHERE company_id=? AND (branch_id IS NULL OR ?::text IS NULL OR branch_id=?)",
    binds: &[BindField::CompanyId, BindField::BranchId, BindField::BranchId],
    scope: ScopeRequirement { company: true, branch: true, order: false, specification: false, version: false },
    authority: READ,
    cross_owner: &[
        "(SELECT id,company_id,status,item_type FROM commerce_products) product",
        "(SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse",
        "FROM planning_scenarios s",
        "FROM planning_recommendations r",
    ],
};

/// Exact attachment purchase record read (attachment-purchases.ts scope).
pub const PLAN_ATTACHMENT_PURCHASE_RECORD: ReadPlan = ReadPlan {
    kind: RD_ATTACHMENT_PURCHASE_RECORD,
    caller: "files.attachments|manufacturing.files",
    sql: "SELECT capability,advanced,witness::text witness FROM (SELECT 'specification'::text kind,'manufacturing_spec'::text record_type,'manufacturing'::text module_id,'manufacturing.bom'::text capability,id,company_id,branch_id,advanced,witness FROM (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,
 jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness
 FROM manufacturing_specifications s) spec
 UNION ALL SELECT 'order','manufacturing_order','manufacturing','manufacturing.execution',id,company_id,branch_id,advanced,witness FROM (SELECT o.id,o.company_id,o.branch_id,o.warehouse_id,recommendation.advanced,
 jsonb_build_object('order',jsonb_build_array(o.id,o.company_id,o.branch_id,o.warehouse_id,o.recommendation_id,o.specification_id,o.specification_version,o.planned_quantity_milli,o.created_by,o.created_at),'recommendation',recommendation.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) witness
 FROM manufacturing_orders o JOIN (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,
 jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness
 FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,
 (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,
 jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness
 FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'
 AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id
 AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint
 WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) recommendation ON recommendation.id=o.recommendation_id AND recommendation.company_id=o.company_id AND recommendation.branch_id=o.branch_id AND recommendation.warehouse_id=o.warehouse_id AND recommendation.specification_id=o.specification_id AND recommendation.specification_version=o.specification_version
 JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,
 jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness
 FROM manufacturing_specifications s) specification ON specification.id=o.specification_id AND specification.company_id=o.company_id
 JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=o.warehouse_id AND warehouse.company_id=o.company_id AND warehouse.branch_id=o.branch_id) production
 UNION ALL SELECT 'scenario','planning_scenario','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,
 (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,
 jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness
 FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'
 AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id
 AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint
 WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,
 jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness
 FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) scenario
 UNION ALL SELECT 'recommendation','planning_recommendation','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,
 jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness
 FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,
 (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,
 jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness
 FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'
 AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id
 AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint
 WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,
 jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness
 FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) recommendation) actual_production_file WHERE id=? AND company_id=? AND kind=?",
    binds: &[BindField::Id, BindField::CompanyId, BindField::Kind],
    scope: ScopeRequirement { company: true, branch: false, order: false, specification: false, version: false },
    authority: READ,
    cross_owner: &[
        "(SELECT id,company_id,status,item_type FROM commerce_products) product",
        "(SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse",
        "FROM planning_scenarios s",
        "FROM planning_recommendations r",
    ],
};

/// Exact attachment purchase allowed read for records.read (attachment-purchases.ts authorize).
pub const PLAN_ATTACHMENT_PURCHASE_ALLOWED_READ: ReadPlan = ReadPlan {
    kind: RD_ATTACHMENT_PURCHASE_ALLOWED_READ,
    caller: "files.attachments|manufacturing.files",
    sql: "SELECT EXISTS(SELECT 1 FROM (SELECT source.*,?::text department_id FROM (SELECT 'specification'::text kind,'manufacturing_spec'::text record_type,'manufacturing'::text module_id,'manufacturing.bom'::text capability,id,company_id,branch_id,advanced,witness FROM (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,
 jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness
 FROM manufacturing_specifications s) spec
 UNION ALL SELECT 'order','manufacturing_order','manufacturing','manufacturing.execution',id,company_id,branch_id,advanced,witness FROM (SELECT o.id,o.company_id,o.branch_id,o.warehouse_id,recommendation.advanced,
 jsonb_build_object('order',jsonb_build_array(o.id,o.company_id,o.branch_id,o.warehouse_id,o.recommendation_id,o.specification_id,o.specification_version,o.planned_quantity_milli,o.created_by,o.created_at),'recommendation',recommendation.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) witness
 FROM manufacturing_orders o JOIN (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,
 jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness
 FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,
 (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,
 jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness
 FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'
 AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id
 AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint
 WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) recommendation ON recommendation.id=o.recommendation_id AND recommendation.company_id=o.company_id AND recommendation.branch_id=o.branch_id AND recommendation.warehouse_id=o.warehouse_id AND recommendation.specification_id=o.specification_id AND recommendation.specification_version=o.specification_version
 JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,
 jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness
 FROM manufacturing_specifications s) specification ON specification.id=o.specification_id AND specification.company_id=o.company_id
 JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=o.warehouse_id AND warehouse.company_id=o.company_id AND warehouse.branch_id=o.branch_id) production
 UNION ALL SELECT 'scenario','planning_scenario','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,
 (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,
 jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness
 FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'
 AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id
 AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint
 WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,
 jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness
 FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) scenario
 UNION ALL SELECT 'recommendation','planning_recommendation','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,
 jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness
 FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,
 (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,
 jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness
 FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'
 AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id
 AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint
 WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,
 jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness
 FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) recommendation) source) production_file_scope WHERE id=? AND company_id=? AND kind=? AND witness::text=? AND (branch_id IS NULL OR ?::text IS NULL OR branch_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=production_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=production_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=production_file_scope.department_id)) AND ?::jsonb @> jsonb_build_array(production_file_scope.module_id) AND EXISTS(SELECT 1 FROM assignments selected WHERE selected.id=? AND (jsonb_array_length(selected.modules_json::jsonb)=0 OR selected.modules_json::jsonb @> jsonb_build_array(production_file_scope.module_id)))) allowed",
    binds: &[BindField::DepartmentId, BindField::Id, BindField::CompanyId, BindField::Kind, BindField::Witness, BindField::BranchId, BindField::BranchId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::ModulesJson, BindField::AssignmentId],
    scope: ScopeRequirement { company: true, branch: true, order: false, specification: false, version: false },
    authority: READ,
    cross_owner: &[
        "(SELECT id,company_id,status,item_type FROM commerce_products) product",
        "(SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse",
        "FROM planning_scenarios s",
        "FROM planning_recommendations r",
        "FROM assignments g WHERE g.id=?",
        "FROM assignments selected WHERE selected.id=?",
    ],
};

/// Exact attachment purchase allowed read for records.write (attachment-purchases.ts authorize).
pub const PLAN_ATTACHMENT_PURCHASE_ALLOWED_WRITE: ReadPlan = ReadPlan {
    kind: RD_ATTACHMENT_PURCHASE_ALLOWED_WRITE,
    caller: "files.attachments|manufacturing.files",
    sql: "SELECT EXISTS(SELECT 1 FROM (SELECT source.*,?::text department_id FROM (SELECT 'specification'::text kind,'manufacturing_spec'::text record_type,'manufacturing'::text module_id,'manufacturing.bom'::text capability,id,company_id,branch_id,advanced,witness FROM (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,
 jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness
 FROM manufacturing_specifications s) spec
 UNION ALL SELECT 'order','manufacturing_order','manufacturing','manufacturing.execution',id,company_id,branch_id,advanced,witness FROM (SELECT o.id,o.company_id,o.branch_id,o.warehouse_id,recommendation.advanced,
 jsonb_build_object('order',jsonb_build_array(o.id,o.company_id,o.branch_id,o.warehouse_id,o.recommendation_id,o.specification_id,o.specification_version,o.planned_quantity_milli,o.created_by,o.created_at),'recommendation',recommendation.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) witness
 FROM manufacturing_orders o JOIN (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,
 jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness
 FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,
 (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,
 jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness
 FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'
 AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id
 AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint
 WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) recommendation ON recommendation.id=o.recommendation_id AND recommendation.company_id=o.company_id AND recommendation.branch_id=o.branch_id AND recommendation.warehouse_id=o.warehouse_id AND recommendation.specification_id=o.specification_id AND recommendation.specification_version=o.specification_version
 JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,
 jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness
 FROM manufacturing_specifications s) specification ON specification.id=o.specification_id AND specification.company_id=o.company_id
 JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=o.warehouse_id AND warehouse.company_id=o.company_id AND warehouse.branch_id=o.branch_id) production
 UNION ALL SELECT 'scenario','planning_scenario','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,
 (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,
 jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness
 FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'
 AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id
 AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint
 WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,
 jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness
 FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) scenario
 UNION ALL SELECT 'recommendation','planning_recommendation','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,
 jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness
 FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,
 (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,
 jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness
 FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'
 AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id
 AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint
 WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,
 jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness
 FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) recommendation) source) production_file_scope WHERE id=? AND company_id=? AND kind=? AND witness::text=? AND (branch_id IS NULL OR ?::text IS NULL OR branch_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=production_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.write')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=production_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=production_file_scope.department_id)) AND ?::jsonb @> jsonb_build_array(production_file_scope.module_id) AND EXISTS(SELECT 1 FROM assignments selected WHERE selected.id=? AND (jsonb_array_length(selected.modules_json::jsonb)=0 OR selected.modules_json::jsonb @> jsonb_build_array(production_file_scope.module_id)))) allowed",
    binds: &[BindField::DepartmentId, BindField::Id, BindField::CompanyId, BindField::Kind, BindField::Witness, BindField::BranchId, BindField::BranchId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::ModulesJson, BindField::AssignmentId],
    scope: ScopeRequirement { company: true, branch: true, order: false, specification: false, version: false },
    authority: Authority { permission: "records.write", module: "planning|manufacturing", source: "records.source" },
    cross_owner: &[
        "(SELECT id,company_id,status,item_type FROM commerce_products) product",
        "(SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse",
        "FROM planning_scenarios s",
        "FROM planning_recommendations r",
        "FROM assignments g WHERE g.id=?",
        "FROM assignments selected WHERE selected.id=?",
    ],
};

/// The closed registry, in stable wire order.
/// Census-frozen statement for `purchase-workspace-record` (closure over the five-file slice).
pub const PLAN_PURCHASE_WORKSPACE_RECORD: ReadPlan = ReadPlan {
    kind: RD_PURCHASE_WORKSPACE_RECORD,
    caller: "workspace.record-read",
    sql: "SELECT kind,module_id FROM (SELECT 'specification'::text kind,'manufacturing_spec'::text record_type,'manufacturing'::text module_id,'manufacturing.bom'::text capability,id,company_id,branch_id,advanced,witness FROM (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) spec\n UNION ALL SELECT 'order','manufacturing_order','manufacturing','manufacturing.execution',id,company_id,branch_id,advanced,witness FROM (SELECT o.id,o.company_id,o.branch_id,o.warehouse_id,recommendation.advanced,\n jsonb_build_object('order',jsonb_build_array(o.id,o.company_id,o.branch_id,o.warehouse_id,o.recommendation_id,o.specification_id,o.specification_version,o.planned_quantity_milli,o.created_by,o.created_at),'recommendation',recommendation.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) witness\n FROM manufacturing_orders o JOIN (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) recommendation ON recommendation.id=o.recommendation_id AND recommendation.company_id=o.company_id AND recommendation.branch_id=o.branch_id AND recommendation.warehouse_id=o.warehouse_id AND recommendation.specification_id=o.specification_id AND recommendation.specification_version=o.specification_version\n JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=o.specification_id AND specification.company_id=o.company_id\n JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=o.warehouse_id AND warehouse.company_id=o.company_id AND warehouse.branch_id=o.branch_id) production\n UNION ALL SELECT 'scenario','planning_scenario','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) scenario\n UNION ALL SELECT 'recommendation','planning_recommendation','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) recommendation) production_record WHERE id=? AND company_id=?",
    binds: &[BindField::Id, BindField::CompanyId],
    scope: ScopeRequirement { company: true, branch: false, order: false, specification: false, version: false },
    authority: READ,
    cross_owner: &["(SELECT id,company_id,status,item_type FROM commerce_products) product", "(SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse", "FROM planning_scenarios s", "FROM planning_recommendations r"],
};
/// Census-frozen statement for `posting-setup-entry` (closure over the five-file slice).
pub const PLAN_POSTING_SETUP_ENTRY: ReadPlan = ReadPlan {
    kind: RD_POSTING_SETUP_ENTRY,
    caller: "posting.setup-entry",
    sql: "WITH manufacturing_setup_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT a.id FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a CROSS JOIN (SELECT ?::text company_id,NULL::text branch_id,NULL::text department_id) manufacturing_setup_scope CROSS JOIN manufacturing_setup_clock\n WHERE a.id=? AND a.user_id=? AND a.company_id=manufacturing_setup_scope.company_id AND a.role=? AND a.version=? AND a.scope_kind='holding'\n AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=manufacturing_setup_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'finance.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=manufacturing_setup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=manufacturing_setup_scope.department_id)) AND (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=manufacturing_setup_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'finance.write')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=manufacturing_setup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=manufacturing_setup_scope.department_id)) OR EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=manufacturing_setup_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'finance.approve')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=manufacturing_setup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=manufacturing_setup_scope.department_id)))\n AND TRUE AND TRUE AND TRUE\n AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=manufacturing_setup_scope.company_id AND starts_at<=manufacturing_setup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=manufacturing_setup_scope.company_id AND retained_at<=manufacturing_setup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=manufacturing_setup_scope.company_id AND starts_at<=manufacturing_setup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=manufacturing_setup_scope.company_id AND retained_at<=manufacturing_setup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=manufacturing_setup_scope.company_id AND starts_at<=manufacturing_setup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=manufacturing_setup_scope.company_id AND retained_at<=manufacturing_setup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=manufacturing_setup_scope.company_id AND starts_at<=manufacturing_setup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=manufacturing_setup_scope.company_id AND retained_at<=manufacturing_setup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=manufacturing_setup_scope.company_id AND starts_at<=manufacturing_setup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=manufacturing_setup_scope.company_id AND retained_at<=manufacturing_setup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=manufacturing_setup_scope.company_id AND starts_at<=manufacturing_setup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=manufacturing_setup_scope.company_id AND retained_at<=manufacturing_setup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=manufacturing_setup_scope.company_id AND starts_at<=manufacturing_setup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=manufacturing_setup_scope.company_id AND retained_at<=manufacturing_setup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1)))",
    binds: &[BindField::CompanyId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::Version, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::UserId, BindField::Role],
    scope: ScopeRequirement { company: true, branch: false, order: false, specification: false, version: true },
    authority: Authority { permission: "finance.read+finance.write+finance.approve", module: "manufacturing", source: "posting.setup" },
    cross_owner: &["FROM assignments g WHERE g.id=?", "company_package_grants", "company_package_history_rights"],
};
/// Census-frozen statement for `posting-setup-entry-scheduled` (closure over the five-file slice).
pub const PLAN_POSTING_SETUP_ENTRY_SCHEDULED: ReadPlan = ReadPlan {
    kind: RD_POSTING_SETUP_ENTRY_SCHEDULED,
    caller: "posting.setup-entry",
    sql: "WITH manufacturing_setup_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT a.id FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a CROSS JOIN (SELECT ?::text company_id,NULL::text branch_id,NULL::text department_id) manufacturing_setup_scope CROSS JOIN manufacturing_setup_clock\n WHERE a.id=? AND a.user_id=? AND a.company_id=manufacturing_setup_scope.company_id AND a.role=? AND a.version=? AND a.scope_kind='holding'\n AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=manufacturing_setup_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'finance.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=manufacturing_setup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=manufacturing_setup_scope.department_id)) AND (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=manufacturing_setup_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'finance.write')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=manufacturing_setup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=manufacturing_setup_scope.department_id)) OR EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=manufacturing_setup_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'finance.approve')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=manufacturing_setup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=manufacturing_setup_scope.department_id)))\n AND FALSE AND EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=manufacturing_setup_scope.company_id AND f.module_id='inventory' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)) AND EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=manufacturing_setup_scope.company_id AND f.module_id='finance' AND (CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END))\n AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=manufacturing_setup_scope.company_id AND starts_at<=manufacturing_setup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=manufacturing_setup_scope.company_id AND retained_at<=manufacturing_setup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=manufacturing_setup_scope.company_id AND starts_at<=manufacturing_setup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=manufacturing_setup_scope.company_id AND retained_at<=manufacturing_setup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=manufacturing_setup_scope.company_id AND starts_at<=manufacturing_setup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=manufacturing_setup_scope.company_id AND retained_at<=manufacturing_setup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=manufacturing_setup_scope.company_id AND starts_at<=manufacturing_setup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=manufacturing_setup_scope.company_id AND retained_at<=manufacturing_setup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=manufacturing_setup_scope.company_id AND starts_at<=manufacturing_setup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=manufacturing_setup_scope.company_id AND retained_at<=manufacturing_setup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=manufacturing_setup_scope.company_id AND starts_at<=manufacturing_setup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=manufacturing_setup_scope.company_id AND retained_at<=manufacturing_setup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=manufacturing_setup_scope.company_id AND starts_at<=manufacturing_setup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=manufacturing_setup_scope.company_id AND retained_at<=manufacturing_setup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1)))",
    binds: &[BindField::CompanyId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::Version, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::UserId, BindField::Role],
    scope: ScopeRequirement { company: true, branch: false, order: false, specification: false, version: true },
    authority: Authority { permission: "finance.read+finance.write+finance.approve", module: "manufacturing", source: "posting.setup" },
    cross_owner: &["FROM assignments g WHERE g.id=?", "company_package_grants", "company_package_history_rights", "FROM company_feature_rollouts f WHERE f.company_id=manufacturing_setup_scope.company_id AND f.module_id='inventory'"],
};
/// Census-frozen statement for `metric-orders-month` (closure over the five-file slice).
pub const PLAN_METRIC_ORDERS_MONTH: ReadPlan = ReadPlan {
    kind: RD_METRIC_ORDERS_MONTH,
    caller: "executive.metric-orders",
    sql: "SELECT to_char(to_timestamp(o.updated_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') label,count(*)::text value FROM manufacturing_orders o JOIN (SELECT id FROM manufacturing_orders) purchased_production ON purchased_production.id=o.id WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND o.status='completed' AND o.updated_at>=? AND o.updated_at<?  GROUP BY 1 ORDER BY 1",
    binds: &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::FromMs, BindField::ToMs],
    scope: ScopeRequirement { company: true, branch: true, order: false, specification: false, version: false },
    authority: READ,
    cross_owner: &[],
};
/// Census-frozen statement for `metric-orders-month-enforced` (closure over the five-file slice).
pub const PLAN_METRIC_ORDERS_MONTH_ENFORCED: ReadPlan = ReadPlan {
    kind: RD_METRIC_ORDERS_MONTH_ENFORCED,
    caller: "executive.metric-orders",
    sql: "SELECT to_char(to_timestamp(o.updated_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') label,count(*)::text value FROM manufacturing_orders o JOIN (WITH production_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT production_metric.id FROM (SELECT source.*,?::text department_id FROM (SELECT 'specification'::text kind,'manufacturing_spec'::text record_type,'manufacturing'::text module_id,'manufacturing.bom'::text capability,id,company_id,branch_id,advanced,witness FROM (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) spec\n UNION ALL SELECT 'order','manufacturing_order','manufacturing','manufacturing.execution',id,company_id,branch_id,advanced,witness FROM (SELECT o.id,o.company_id,o.branch_id,o.warehouse_id,recommendation.advanced,\n jsonb_build_object('order',jsonb_build_array(o.id,o.company_id,o.branch_id,o.warehouse_id,o.recommendation_id,o.specification_id,o.specification_version,o.planned_quantity_milli,o.created_by,o.created_at),'recommendation',recommendation.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) witness\n FROM manufacturing_orders o JOIN (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) recommendation ON recommendation.id=o.recommendation_id AND recommendation.company_id=o.company_id AND recommendation.branch_id=o.branch_id AND recommendation.warehouse_id=o.warehouse_id AND recommendation.specification_id=o.specification_id AND recommendation.specification_version=o.specification_version\n JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=o.specification_id AND specification.company_id=o.company_id\n JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=o.warehouse_id AND warehouse.company_id=o.company_id AND warehouse.branch_id=o.branch_id) production\n UNION ALL SELECT 'scenario','planning_scenario','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) scenario\n UNION ALL SELECT 'recommendation','planning_recommendation','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) recommendation) source) production_metric CROSS JOIN production_metric_clock WHERE production_metric.kind='order' AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=production_metric.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=production_metric.branch_id OR g.scope_kind='department' AND g.scope_node_id=production_metric.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND (NOT production_metric.advanced OR ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing-mrp' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='manufacturing' AND parent.package_version IN (1)))))) purchased_production ON purchased_production.id=o.id WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND o.status='completed' AND o.updated_at>=? AND o.updated_at<?  GROUP BY 1 ORDER BY 1",
    binds: &[BindField::DepartmentId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::FromMs, BindField::ToMs],
    scope: ScopeRequirement { company: true, branch: true, order: false, specification: false, version: false },
    authority: READ,
    cross_owner: &["FROM assignments g WHERE g.id=?", "FROM planning_scenarios s", "company_package_grants"],
};
/// Census-frozen statement for `metric-orders-month-scrap` (closure over the five-file slice).
pub const PLAN_METRIC_ORDERS_MONTH_SCRAP: ReadPlan = ReadPlan {
    kind: RD_METRIC_ORDERS_MONTH_SCRAP,
    caller: "executive.metric-orders",
    sql: "SELECT to_char(to_timestamp(o.updated_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') label,count(*)::text value FROM manufacturing_orders o JOIN (SELECT id FROM manufacturing_orders) purchased_production ON purchased_production.id=o.id WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND o.status='completed' AND o.updated_at>=? AND o.updated_at<? AND o.reported_scrap_milli>0 GROUP BY 1 ORDER BY 1",
    binds: &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::FromMs, BindField::ToMs],
    scope: ScopeRequirement { company: true, branch: true, order: false, specification: false, version: false },
    authority: READ,
    cross_owner: &[],
};
/// Census-frozen statement for `metric-orders-month-scrap-enforced` (closure over the five-file slice).
pub const PLAN_METRIC_ORDERS_MONTH_SCRAP_ENFORCED: ReadPlan = ReadPlan {
    kind: RD_METRIC_ORDERS_MONTH_SCRAP_ENFORCED,
    caller: "executive.metric-orders",
    sql: "SELECT to_char(to_timestamp(o.updated_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') label,count(*)::text value FROM manufacturing_orders o JOIN (WITH production_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT production_metric.id FROM (SELECT source.*,?::text department_id FROM (SELECT 'specification'::text kind,'manufacturing_spec'::text record_type,'manufacturing'::text module_id,'manufacturing.bom'::text capability,id,company_id,branch_id,advanced,witness FROM (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) spec\n UNION ALL SELECT 'order','manufacturing_order','manufacturing','manufacturing.execution',id,company_id,branch_id,advanced,witness FROM (SELECT o.id,o.company_id,o.branch_id,o.warehouse_id,recommendation.advanced,\n jsonb_build_object('order',jsonb_build_array(o.id,o.company_id,o.branch_id,o.warehouse_id,o.recommendation_id,o.specification_id,o.specification_version,o.planned_quantity_milli,o.created_by,o.created_at),'recommendation',recommendation.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) witness\n FROM manufacturing_orders o JOIN (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) recommendation ON recommendation.id=o.recommendation_id AND recommendation.company_id=o.company_id AND recommendation.branch_id=o.branch_id AND recommendation.warehouse_id=o.warehouse_id AND recommendation.specification_id=o.specification_id AND recommendation.specification_version=o.specification_version\n JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=o.specification_id AND specification.company_id=o.company_id\n JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=o.warehouse_id AND warehouse.company_id=o.company_id AND warehouse.branch_id=o.branch_id) production\n UNION ALL SELECT 'scenario','planning_scenario','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) scenario\n UNION ALL SELECT 'recommendation','planning_recommendation','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) recommendation) source) production_metric CROSS JOIN production_metric_clock WHERE production_metric.kind='order' AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=production_metric.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=production_metric.branch_id OR g.scope_kind='department' AND g.scope_node_id=production_metric.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND (NOT production_metric.advanced OR ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing-mrp' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='manufacturing' AND parent.package_version IN (1)))))) purchased_production ON purchased_production.id=o.id WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND o.status='completed' AND o.updated_at>=? AND o.updated_at<? AND o.reported_scrap_milli>0 GROUP BY 1 ORDER BY 1",
    binds: &[BindField::DepartmentId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::FromMs, BindField::ToMs],
    scope: ScopeRequirement { company: true, branch: true, order: false, specification: false, version: false },
    authority: READ,
    cross_owner: &["FROM assignments g WHERE g.id=?", "FROM planning_scenarios s", "company_package_grants"],
};
/// Census-frozen statement for `metric-orders-branch` (closure over the five-file slice).
pub const PLAN_METRIC_ORDERS_BRANCH: ReadPlan = ReadPlan {
    kind: RD_METRIC_ORDERS_BRANCH,
    caller: "executive.metric-orders",
    sql: "SELECT COALESCE((SELECT n.display_name FROM (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) n WHERE n.id=o.branch_id AND n.company_id=o.company_id),'Branch') label,count(*)::text value FROM manufacturing_orders o JOIN (SELECT id FROM manufacturing_orders) purchased_production ON purchased_production.id=o.id WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND o.status='completed' AND o.updated_at>=? AND o.updated_at<?  GROUP BY 1 ORDER BY 1",
    binds: &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::FromMs, BindField::ToMs],
    scope: ScopeRequirement { company: true, branch: true, order: false, specification: false, version: false },
    authority: READ,
    cross_owner: &["organization_nodes"],
};
/// Census-frozen statement for `metric-orders-branch-enforced` (closure over the five-file slice).
pub const PLAN_METRIC_ORDERS_BRANCH_ENFORCED: ReadPlan = ReadPlan {
    kind: RD_METRIC_ORDERS_BRANCH_ENFORCED,
    caller: "executive.metric-orders",
    sql: "SELECT COALESCE((SELECT n.display_name FROM (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) n WHERE n.id=o.branch_id AND n.company_id=o.company_id),'Branch') label,count(*)::text value FROM manufacturing_orders o JOIN (WITH production_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT production_metric.id FROM (SELECT source.*,?::text department_id FROM (SELECT 'specification'::text kind,'manufacturing_spec'::text record_type,'manufacturing'::text module_id,'manufacturing.bom'::text capability,id,company_id,branch_id,advanced,witness FROM (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) spec\n UNION ALL SELECT 'order','manufacturing_order','manufacturing','manufacturing.execution',id,company_id,branch_id,advanced,witness FROM (SELECT o.id,o.company_id,o.branch_id,o.warehouse_id,recommendation.advanced,\n jsonb_build_object('order',jsonb_build_array(o.id,o.company_id,o.branch_id,o.warehouse_id,o.recommendation_id,o.specification_id,o.specification_version,o.planned_quantity_milli,o.created_by,o.created_at),'recommendation',recommendation.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) witness\n FROM manufacturing_orders o JOIN (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) recommendation ON recommendation.id=o.recommendation_id AND recommendation.company_id=o.company_id AND recommendation.branch_id=o.branch_id AND recommendation.warehouse_id=o.warehouse_id AND recommendation.specification_id=o.specification_id AND recommendation.specification_version=o.specification_version\n JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=o.specification_id AND specification.company_id=o.company_id\n JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=o.warehouse_id AND warehouse.company_id=o.company_id AND warehouse.branch_id=o.branch_id) production\n UNION ALL SELECT 'scenario','planning_scenario','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) scenario\n UNION ALL SELECT 'recommendation','planning_recommendation','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) recommendation) source) production_metric CROSS JOIN production_metric_clock WHERE production_metric.kind='order' AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=production_metric.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=production_metric.branch_id OR g.scope_kind='department' AND g.scope_node_id=production_metric.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND (NOT production_metric.advanced OR ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing-mrp' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='manufacturing' AND parent.package_version IN (1)))))) purchased_production ON purchased_production.id=o.id WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND o.status='completed' AND o.updated_at>=? AND o.updated_at<?  GROUP BY 1 ORDER BY 1",
    binds: &[BindField::DepartmentId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::FromMs, BindField::ToMs],
    scope: ScopeRequirement { company: true, branch: true, order: false, specification: false, version: false },
    authority: READ,
    cross_owner: &["FROM assignments g WHERE g.id=?", "FROM planning_scenarios s", "company_package_grants"],
};
/// Census-frozen statement for `metric-orders-branch-scrap` (closure over the five-file slice).
pub const PLAN_METRIC_ORDERS_BRANCH_SCRAP: ReadPlan = ReadPlan {
    kind: RD_METRIC_ORDERS_BRANCH_SCRAP,
    caller: "executive.metric-orders",
    sql: "SELECT COALESCE((SELECT n.display_name FROM (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) n WHERE n.id=o.branch_id AND n.company_id=o.company_id),'Branch') label,count(*)::text value FROM manufacturing_orders o JOIN (SELECT id FROM manufacturing_orders) purchased_production ON purchased_production.id=o.id WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND o.status='completed' AND o.updated_at>=? AND o.updated_at<? AND o.reported_scrap_milli>0 GROUP BY 1 ORDER BY 1",
    binds: &[BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::FromMs, BindField::ToMs],
    scope: ScopeRequirement { company: true, branch: true, order: false, specification: false, version: false },
    authority: READ,
    cross_owner: &["organization_nodes"],
};
/// Census-frozen statement for `metric-orders-branch-scrap-enforced` (closure over the five-file slice).
pub const PLAN_METRIC_ORDERS_BRANCH_SCRAP_ENFORCED: ReadPlan = ReadPlan {
    kind: RD_METRIC_ORDERS_BRANCH_SCRAP_ENFORCED,
    caller: "executive.metric-orders",
    sql: "SELECT COALESCE((SELECT n.display_name FROM (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) n WHERE n.id=o.branch_id AND n.company_id=o.company_id),'Branch') label,count(*)::text value FROM manufacturing_orders o JOIN (WITH production_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT production_metric.id FROM (SELECT source.*,?::text department_id FROM (SELECT 'specification'::text kind,'manufacturing_spec'::text record_type,'manufacturing'::text module_id,'manufacturing.bom'::text capability,id,company_id,branch_id,advanced,witness FROM (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) spec\n UNION ALL SELECT 'order','manufacturing_order','manufacturing','manufacturing.execution',id,company_id,branch_id,advanced,witness FROM (SELECT o.id,o.company_id,o.branch_id,o.warehouse_id,recommendation.advanced,\n jsonb_build_object('order',jsonb_build_array(o.id,o.company_id,o.branch_id,o.warehouse_id,o.recommendation_id,o.specification_id,o.specification_version,o.planned_quantity_milli,o.created_by,o.created_at),'recommendation',recommendation.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) witness\n FROM manufacturing_orders o JOIN (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) recommendation ON recommendation.id=o.recommendation_id AND recommendation.company_id=o.company_id AND recommendation.branch_id=o.branch_id AND recommendation.warehouse_id=o.warehouse_id AND recommendation.specification_id=o.specification_id AND recommendation.specification_version=o.specification_version\n JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=o.specification_id AND specification.company_id=o.company_id\n JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=o.warehouse_id AND warehouse.company_id=o.company_id AND warehouse.branch_id=o.branch_id) production\n UNION ALL SELECT 'scenario','planning_scenario','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) scenario\n UNION ALL SELECT 'recommendation','planning_recommendation','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) recommendation) source) production_metric CROSS JOIN production_metric_clock WHERE production_metric.kind='order' AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=production_metric.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=production_metric.branch_id OR g.scope_kind='department' AND g.scope_node_id=production_metric.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND (NOT production_metric.advanced OR ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing-mrp' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='manufacturing' AND parent.package_version IN (1)))))) purchased_production ON purchased_production.id=o.id WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND o.status='completed' AND o.updated_at>=? AND o.updated_at<? AND o.reported_scrap_milli>0 GROUP BY 1 ORDER BY 1",
    binds: &[BindField::DepartmentId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::FromMs, BindField::ToMs],
    scope: ScopeRequirement { company: true, branch: true, order: false, specification: false, version: false },
    authority: READ,
    cross_owner: &["FROM assignments g WHERE g.id=?", "FROM planning_scenarios s", "company_package_grants"],
};
/// Census-frozen statement for `metric-production-cost-month` (closure over the five-file slice).
pub const PLAN_METRIC_PRODUCTION_COST_MONTH: ReadPlan = ReadPlan {
    kind: RD_METRIC_PRODUCTION_COST_MONTH,
    caller: "executive.metric-production-cost",
    sql: "SELECT to_char(to_timestamp(j.posted_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') label,COALESCE(sum(m.amount_minor::numeric),0)::text value\n      FROM manufacturing_cost_movements m\n      JOIN manufacturing_orders o ON o.id=m.order_id AND o.company_id=m.company_id\n      JOIN (SELECT id FROM manufacturing_orders) purchased_production ON purchased_production.id=o.id\n      JOIN manufacturing_specifications s ON s.id=o.specification_id\n      JOIN (SELECT \"id\",\"company_id\",\"sku\",\"name\",\"unit\",\"price_minor\",\"tax_bps\",\"status\",\"version\",\"tracking_mode\",\"item_type\" FROM commerce_products) p ON p.id=s.output_product_id AND p.company_id=o.company_id\n      JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"code\",\"name\",\"status\",\"version\" FROM commerce_warehouses) w ON w.id=o.warehouse_id AND w.company_id=o.company_id\n      JOIN (SELECT \"id\",\"company_id\",\"chart_id\",\"period_id\",\"journal_number\",\"entry_date\",\"currency\",\"fx_rate_micros\",\"source_type\",\"source_id\",\"memo\",\"status\",\"is_opening\",\"version\",\"created_by\",\"posted_by\",\"posted_at\",\"reversed_by\",\"reversed_at\",\"created_at\",\"updated_at\" FROM finance_journals) j ON j.id=m.journal_id AND j.company_id=m.company_id AND j.status='posted' AND j.currency=?\n      JOIN (SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings) cs ON cs.company_id=o.company_id AND cs.currency=j.currency\n      WHERE m.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND o.status='completed'\n        AND m.movement_kind IN ('material_issue','material_return','labor') AND j.posted_at>=? AND j.posted_at<?\n      GROUP BY 1 ORDER BY 1",
    binds: &[BindField::Currency, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::FromMs, BindField::ToMs],
    scope: ScopeRequirement { company: true, branch: true, order: false, specification: false, version: false },
    authority: Authority { permission: "finance.read", module: "manufacturing", source: "manufacturing.costs" },
    cross_owner: &["FROM commerce_products) p", "FROM finance_journals) j"],
};
/// Census-frozen statement for `metric-production-cost-month-enforced` (closure over the five-file slice).
pub const PLAN_METRIC_PRODUCTION_COST_MONTH_ENFORCED: ReadPlan = ReadPlan {
    kind: RD_METRIC_PRODUCTION_COST_MONTH_ENFORCED,
    caller: "executive.metric-production-cost",
    sql: "SELECT to_char(to_timestamp(j.posted_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM') label,COALESCE(sum(m.amount_minor::numeric),0)::text value\n      FROM manufacturing_cost_movements m\n      JOIN manufacturing_orders o ON o.id=m.order_id AND o.company_id=m.company_id\n      JOIN (WITH production_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT production_metric.id FROM (SELECT source.*,?::text department_id FROM (SELECT 'specification'::text kind,'manufacturing_spec'::text record_type,'manufacturing'::text module_id,'manufacturing.bom'::text capability,id,company_id,branch_id,advanced,witness FROM (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) spec\n UNION ALL SELECT 'order','manufacturing_order','manufacturing','manufacturing.execution',id,company_id,branch_id,advanced,witness FROM (SELECT o.id,o.company_id,o.branch_id,o.warehouse_id,recommendation.advanced,\n jsonb_build_object('order',jsonb_build_array(o.id,o.company_id,o.branch_id,o.warehouse_id,o.recommendation_id,o.specification_id,o.specification_version,o.planned_quantity_milli,o.created_by,o.created_at),'recommendation',recommendation.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) witness\n FROM manufacturing_orders o JOIN (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) recommendation ON recommendation.id=o.recommendation_id AND recommendation.company_id=o.company_id AND recommendation.branch_id=o.branch_id AND recommendation.warehouse_id=o.warehouse_id AND recommendation.specification_id=o.specification_id AND recommendation.specification_version=o.specification_version\n JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=o.specification_id AND specification.company_id=o.company_id\n JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=o.warehouse_id AND warehouse.company_id=o.company_id AND warehouse.branch_id=o.branch_id) production\n UNION ALL SELECT 'scenario','planning_scenario','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) scenario\n UNION ALL SELECT 'recommendation','planning_recommendation','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) recommendation) source) production_metric CROSS JOIN production_metric_clock WHERE production_metric.kind='order' AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=production_metric.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'finance.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=production_metric.branch_id OR g.scope_kind='department' AND g.scope_node_id=production_metric.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND (NOT production_metric.advanced OR ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing-mrp' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='manufacturing' AND parent.package_version IN (1)))))) purchased_production ON purchased_production.id=o.id\n      JOIN manufacturing_specifications s ON s.id=o.specification_id\n      JOIN (SELECT \"id\",\"company_id\",\"sku\",\"name\",\"unit\",\"price_minor\",\"tax_bps\",\"status\",\"version\",\"tracking_mode\",\"item_type\" FROM commerce_products) p ON p.id=s.output_product_id AND p.company_id=o.company_id\n      JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"code\",\"name\",\"status\",\"version\" FROM commerce_warehouses) w ON w.id=o.warehouse_id AND w.company_id=o.company_id\n      JOIN (SELECT \"id\",\"company_id\",\"chart_id\",\"period_id\",\"journal_number\",\"entry_date\",\"currency\",\"fx_rate_micros\",\"source_type\",\"source_id\",\"memo\",\"status\",\"is_opening\",\"version\",\"created_by\",\"posted_by\",\"posted_at\",\"reversed_by\",\"reversed_at\",\"created_at\",\"updated_at\" FROM finance_journals) j ON j.id=m.journal_id AND j.company_id=m.company_id AND j.status='posted' AND j.currency=?\n      JOIN (SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings) cs ON cs.company_id=o.company_id AND cs.currency=j.currency\n      WHERE m.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND o.status='completed'\n        AND m.movement_kind IN ('material_issue','material_return','labor') AND j.posted_at>=? AND j.posted_at<?\n      GROUP BY 1 ORDER BY 1",
    binds: &[BindField::DepartmentId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::Currency, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::FromMs, BindField::ToMs],
    scope: ScopeRequirement { company: true, branch: true, order: false, specification: false, version: false },
    authority: Authority { permission: "finance.read", module: "manufacturing", source: "manufacturing.costs" },
    cross_owner: &["FROM assignments g WHERE g.id=?", "FROM planning_scenarios s", "company_package_grants", "FROM commerce_products) p", "FROM finance_journals) j"],
};
/// Census-frozen statement for `metric-production-cost-branch` (closure over the five-file slice).
pub const PLAN_METRIC_PRODUCTION_COST_BRANCH: ReadPlan = ReadPlan {
    kind: RD_METRIC_PRODUCTION_COST_BRANCH,
    caller: "executive.metric-production-cost",
    sql: "SELECT COALESCE((SELECT n.display_name FROM (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) n WHERE n.id=o.branch_id AND n.company_id=o.company_id),'Branch') label,COALESCE(sum(m.amount_minor::numeric),0)::text value\n      FROM manufacturing_cost_movements m\n      JOIN manufacturing_orders o ON o.id=m.order_id AND o.company_id=m.company_id\n      JOIN (SELECT id FROM manufacturing_orders) purchased_production ON purchased_production.id=o.id\n      JOIN manufacturing_specifications s ON s.id=o.specification_id\n      JOIN (SELECT \"id\",\"company_id\",\"sku\",\"name\",\"unit\",\"price_minor\",\"tax_bps\",\"status\",\"version\",\"tracking_mode\",\"item_type\" FROM commerce_products) p ON p.id=s.output_product_id AND p.company_id=o.company_id\n      JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"code\",\"name\",\"status\",\"version\" FROM commerce_warehouses) w ON w.id=o.warehouse_id AND w.company_id=o.company_id\n      JOIN (SELECT \"id\",\"company_id\",\"chart_id\",\"period_id\",\"journal_number\",\"entry_date\",\"currency\",\"fx_rate_micros\",\"source_type\",\"source_id\",\"memo\",\"status\",\"is_opening\",\"version\",\"created_by\",\"posted_by\",\"posted_at\",\"reversed_by\",\"reversed_at\",\"created_at\",\"updated_at\" FROM finance_journals) j ON j.id=m.journal_id AND j.company_id=m.company_id AND j.status='posted' AND j.currency=?\n      JOIN (SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings) cs ON cs.company_id=o.company_id AND cs.currency=j.currency\n      WHERE m.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND o.status='completed'\n        AND m.movement_kind IN ('material_issue','material_return','labor') AND j.posted_at>=? AND j.posted_at<?\n      GROUP BY 1,o.branch_id ORDER BY 1",
    binds: &[BindField::Currency, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::FromMs, BindField::ToMs],
    scope: ScopeRequirement { company: true, branch: true, order: false, specification: false, version: false },
    authority: Authority { permission: "finance.read", module: "manufacturing", source: "manufacturing.costs" },
    cross_owner: &["FROM commerce_products) p", "FROM finance_journals) j", "organization_nodes"],
};
/// Census-frozen statement for `metric-production-cost-branch-enforced` (closure over the five-file slice).
pub const PLAN_METRIC_PRODUCTION_COST_BRANCH_ENFORCED: ReadPlan = ReadPlan {
    kind: RD_METRIC_PRODUCTION_COST_BRANCH_ENFORCED,
    caller: "executive.metric-production-cost",
    sql: "SELECT COALESCE((SELECT n.display_name FROM (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) n WHERE n.id=o.branch_id AND n.company_id=o.company_id),'Branch') label,COALESCE(sum(m.amount_minor::numeric),0)::text value\n      FROM manufacturing_cost_movements m\n      JOIN manufacturing_orders o ON o.id=m.order_id AND o.company_id=m.company_id\n      JOIN (WITH production_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT production_metric.id FROM (SELECT source.*,?::text department_id FROM (SELECT 'specification'::text kind,'manufacturing_spec'::text record_type,'manufacturing'::text module_id,'manufacturing.bom'::text capability,id,company_id,branch_id,advanced,witness FROM (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) spec\n UNION ALL SELECT 'order','manufacturing_order','manufacturing','manufacturing.execution',id,company_id,branch_id,advanced,witness FROM (SELECT o.id,o.company_id,o.branch_id,o.warehouse_id,recommendation.advanced,\n jsonb_build_object('order',jsonb_build_array(o.id,o.company_id,o.branch_id,o.warehouse_id,o.recommendation_id,o.specification_id,o.specification_version,o.planned_quantity_milli,o.created_by,o.created_at),'recommendation',recommendation.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) witness\n FROM manufacturing_orders o JOIN (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) recommendation ON recommendation.id=o.recommendation_id AND recommendation.company_id=o.company_id AND recommendation.branch_id=o.branch_id AND recommendation.warehouse_id=o.warehouse_id AND recommendation.specification_id=o.specification_id AND recommendation.specification_version=o.specification_version\n JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=o.specification_id AND specification.company_id=o.company_id\n JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=o.warehouse_id AND warehouse.company_id=o.company_id AND warehouse.branch_id=o.branch_id) production\n UNION ALL SELECT 'scenario','planning_scenario','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) scenario\n UNION ALL SELECT 'recommendation','planning_recommendation','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) recommendation) source) production_metric CROSS JOIN production_metric_clock WHERE production_metric.kind='order' AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=production_metric.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'finance.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=production_metric.branch_id OR g.scope_kind='department' AND g.scope_node_id=production_metric.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND (NOT production_metric.advanced OR ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing-mrp' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='manufacturing' AND parent.package_version IN (1)))))) purchased_production ON purchased_production.id=o.id\n      JOIN manufacturing_specifications s ON s.id=o.specification_id\n      JOIN (SELECT \"id\",\"company_id\",\"sku\",\"name\",\"unit\",\"price_minor\",\"tax_bps\",\"status\",\"version\",\"tracking_mode\",\"item_type\" FROM commerce_products) p ON p.id=s.output_product_id AND p.company_id=o.company_id\n      JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"code\",\"name\",\"status\",\"version\" FROM commerce_warehouses) w ON w.id=o.warehouse_id AND w.company_id=o.company_id\n      JOIN (SELECT \"id\",\"company_id\",\"chart_id\",\"period_id\",\"journal_number\",\"entry_date\",\"currency\",\"fx_rate_micros\",\"source_type\",\"source_id\",\"memo\",\"status\",\"is_opening\",\"version\",\"created_by\",\"posted_by\",\"posted_at\",\"reversed_by\",\"reversed_at\",\"created_at\",\"updated_at\" FROM finance_journals) j ON j.id=m.journal_id AND j.company_id=m.company_id AND j.status='posted' AND j.currency=?\n      JOIN (SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings) cs ON cs.company_id=o.company_id AND cs.currency=j.currency\n      WHERE m.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND o.status='completed'\n        AND m.movement_kind IN ('material_issue','material_return','labor') AND j.posted_at>=? AND j.posted_at<?\n      GROUP BY 1,o.branch_id ORDER BY 1",
    binds: &[BindField::DepartmentId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::Currency, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::FromMs, BindField::ToMs],
    scope: ScopeRequirement { company: true, branch: true, order: false, specification: false, version: false },
    authority: Authority { permission: "finance.read", module: "manufacturing", source: "manufacturing.costs" },
    cross_owner: &["FROM assignments g WHERE g.id=?", "FROM planning_scenarios s", "company_package_grants", "FROM commerce_products) p", "FROM finance_journals) j"],
};
/// Census-frozen statement for `metric-production-cost-product` (closure over the five-file slice).
pub const PLAN_METRIC_PRODUCTION_COST_PRODUCT: ReadPlan = ReadPlan {
    kind: RD_METRIC_PRODUCTION_COST_PRODUCT,
    caller: "executive.metric-production-cost",
    sql: "SELECT p.name label,COALESCE(sum(m.amount_minor::numeric),0)::text value\n      FROM manufacturing_cost_movements m\n      JOIN manufacturing_orders o ON o.id=m.order_id AND o.company_id=m.company_id\n      JOIN (SELECT id FROM manufacturing_orders) purchased_production ON purchased_production.id=o.id\n      JOIN manufacturing_specifications s ON s.id=o.specification_id\n      JOIN (SELECT \"id\",\"company_id\",\"sku\",\"name\",\"unit\",\"price_minor\",\"tax_bps\",\"status\",\"version\",\"tracking_mode\",\"item_type\" FROM commerce_products) p ON p.id=s.output_product_id AND p.company_id=o.company_id\n      JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"code\",\"name\",\"status\",\"version\" FROM commerce_warehouses) w ON w.id=o.warehouse_id AND w.company_id=o.company_id\n      JOIN (SELECT \"id\",\"company_id\",\"chart_id\",\"period_id\",\"journal_number\",\"entry_date\",\"currency\",\"fx_rate_micros\",\"source_type\",\"source_id\",\"memo\",\"status\",\"is_opening\",\"version\",\"created_by\",\"posted_by\",\"posted_at\",\"reversed_by\",\"reversed_at\",\"created_at\",\"updated_at\" FROM finance_journals) j ON j.id=m.journal_id AND j.company_id=m.company_id AND j.status='posted' AND j.currency=?\n      JOIN (SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings) cs ON cs.company_id=o.company_id AND cs.currency=j.currency\n      WHERE m.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND o.status='completed'\n        AND m.movement_kind IN ('material_issue','material_return','labor') AND j.posted_at>=? AND j.posted_at<?\n      GROUP BY 1,p.id ORDER BY 1",
    binds: &[BindField::Currency, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::FromMs, BindField::ToMs],
    scope: ScopeRequirement { company: true, branch: true, order: false, specification: false, version: false },
    authority: Authority { permission: "finance.read", module: "manufacturing", source: "manufacturing.costs" },
    cross_owner: &["FROM commerce_products) p", "FROM finance_journals) j"],
};
/// Census-frozen statement for `metric-production-cost-product-enforced` (closure over the five-file slice).
pub const PLAN_METRIC_PRODUCTION_COST_PRODUCT_ENFORCED: ReadPlan = ReadPlan {
    kind: RD_METRIC_PRODUCTION_COST_PRODUCT_ENFORCED,
    caller: "executive.metric-production-cost",
    sql: "SELECT p.name label,COALESCE(sum(m.amount_minor::numeric),0)::text value\n      FROM manufacturing_cost_movements m\n      JOIN manufacturing_orders o ON o.id=m.order_id AND o.company_id=m.company_id\n      JOIN (WITH production_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT production_metric.id FROM (SELECT source.*,?::text department_id FROM (SELECT 'specification'::text kind,'manufacturing_spec'::text record_type,'manufacturing'::text module_id,'manufacturing.bom'::text capability,id,company_id,branch_id,advanced,witness FROM (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) spec\n UNION ALL SELECT 'order','manufacturing_order','manufacturing','manufacturing.execution',id,company_id,branch_id,advanced,witness FROM (SELECT o.id,o.company_id,o.branch_id,o.warehouse_id,recommendation.advanced,\n jsonb_build_object('order',jsonb_build_array(o.id,o.company_id,o.branch_id,o.warehouse_id,o.recommendation_id,o.specification_id,o.specification_version,o.planned_quantity_milli,o.created_by,o.created_at),'recommendation',recommendation.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) witness\n FROM manufacturing_orders o JOIN (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) recommendation ON recommendation.id=o.recommendation_id AND recommendation.company_id=o.company_id AND recommendation.branch_id=o.branch_id AND recommendation.warehouse_id=o.warehouse_id AND recommendation.specification_id=o.specification_id AND recommendation.specification_version=o.specification_version\n JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=o.specification_id AND specification.company_id=o.company_id\n JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=o.warehouse_id AND warehouse.company_id=o.company_id AND warehouse.branch_id=o.branch_id) production\n UNION ALL SELECT 'scenario','planning_scenario','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) scenario\n UNION ALL SELECT 'recommendation','planning_recommendation','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) recommendation) source) production_metric CROSS JOIN production_metric_clock WHERE production_metric.kind='order' AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=production_metric.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'finance.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=production_metric.branch_id OR g.scope_kind='department' AND g.scope_node_id=production_metric.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND (NOT production_metric.advanced OR ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing-mrp' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='manufacturing' AND parent.package_version IN (1)))))) purchased_production ON purchased_production.id=o.id\n      JOIN manufacturing_specifications s ON s.id=o.specification_id\n      JOIN (SELECT \"id\",\"company_id\",\"sku\",\"name\",\"unit\",\"price_minor\",\"tax_bps\",\"status\",\"version\",\"tracking_mode\",\"item_type\" FROM commerce_products) p ON p.id=s.output_product_id AND p.company_id=o.company_id\n      JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"code\",\"name\",\"status\",\"version\" FROM commerce_warehouses) w ON w.id=o.warehouse_id AND w.company_id=o.company_id\n      JOIN (SELECT \"id\",\"company_id\",\"chart_id\",\"period_id\",\"journal_number\",\"entry_date\",\"currency\",\"fx_rate_micros\",\"source_type\",\"source_id\",\"memo\",\"status\",\"is_opening\",\"version\",\"created_by\",\"posted_by\",\"posted_at\",\"reversed_by\",\"reversed_at\",\"created_at\",\"updated_at\" FROM finance_journals) j ON j.id=m.journal_id AND j.company_id=m.company_id AND j.status='posted' AND j.currency=?\n      JOIN (SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings) cs ON cs.company_id=o.company_id AND cs.currency=j.currency\n      WHERE m.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND o.status='completed'\n        AND m.movement_kind IN ('material_issue','material_return','labor') AND j.posted_at>=? AND j.posted_at<?\n      GROUP BY 1,p.id ORDER BY 1",
    binds: &[BindField::DepartmentId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::Currency, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::FromMs, BindField::ToMs],
    scope: ScopeRequirement { company: true, branch: true, order: false, specification: false, version: false },
    authority: Authority { permission: "finance.read", module: "manufacturing", source: "manufacturing.costs" },
    cross_owner: &["FROM assignments g WHERE g.id=?", "FROM planning_scenarios s", "company_package_grants", "FROM commerce_products) p", "FROM finance_journals) j"],
};
/// Census-frozen statement for `metric-production-cost-warehouse` (closure over the five-file slice).
pub const PLAN_METRIC_PRODUCTION_COST_WAREHOUSE: ReadPlan = ReadPlan {
    kind: RD_METRIC_PRODUCTION_COST_WAREHOUSE,
    caller: "executive.metric-production-cost",
    sql: "SELECT w.name label,COALESCE(sum(m.amount_minor::numeric),0)::text value\n      FROM manufacturing_cost_movements m\n      JOIN manufacturing_orders o ON o.id=m.order_id AND o.company_id=m.company_id\n      JOIN (SELECT id FROM manufacturing_orders) purchased_production ON purchased_production.id=o.id\n      JOIN manufacturing_specifications s ON s.id=o.specification_id\n      JOIN (SELECT \"id\",\"company_id\",\"sku\",\"name\",\"unit\",\"price_minor\",\"tax_bps\",\"status\",\"version\",\"tracking_mode\",\"item_type\" FROM commerce_products) p ON p.id=s.output_product_id AND p.company_id=o.company_id\n      JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"code\",\"name\",\"status\",\"version\" FROM commerce_warehouses) w ON w.id=o.warehouse_id AND w.company_id=o.company_id\n      JOIN (SELECT \"id\",\"company_id\",\"chart_id\",\"period_id\",\"journal_number\",\"entry_date\",\"currency\",\"fx_rate_micros\",\"source_type\",\"source_id\",\"memo\",\"status\",\"is_opening\",\"version\",\"created_by\",\"posted_by\",\"posted_at\",\"reversed_by\",\"reversed_at\",\"created_at\",\"updated_at\" FROM finance_journals) j ON j.id=m.journal_id AND j.company_id=m.company_id AND j.status='posted' AND j.currency=?\n      JOIN (SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings) cs ON cs.company_id=o.company_id AND cs.currency=j.currency\n      WHERE m.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND o.status='completed'\n        AND m.movement_kind IN ('material_issue','material_return','labor') AND j.posted_at>=? AND j.posted_at<?\n      GROUP BY 1,w.id ORDER BY 1",
    binds: &[BindField::Currency, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::FromMs, BindField::ToMs],
    scope: ScopeRequirement { company: true, branch: true, order: false, specification: false, version: false },
    authority: Authority { permission: "finance.read", module: "manufacturing", source: "manufacturing.costs" },
    cross_owner: &["FROM commerce_products) p", "FROM finance_journals) j"],
};
/// Census-frozen statement for `metric-production-cost-warehouse-enforced` (closure over the five-file slice).
pub const PLAN_METRIC_PRODUCTION_COST_WAREHOUSE_ENFORCED: ReadPlan = ReadPlan {
    kind: RD_METRIC_PRODUCTION_COST_WAREHOUSE_ENFORCED,
    caller: "executive.metric-production-cost",
    sql: "SELECT w.name label,COALESCE(sum(m.amount_minor::numeric),0)::text value\n      FROM manufacturing_cost_movements m\n      JOIN manufacturing_orders o ON o.id=m.order_id AND o.company_id=m.company_id\n      JOIN (WITH production_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT production_metric.id FROM (SELECT source.*,?::text department_id FROM (SELECT 'specification'::text kind,'manufacturing_spec'::text record_type,'manufacturing'::text module_id,'manufacturing.bom'::text capability,id,company_id,branch_id,advanced,witness FROM (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) spec\n UNION ALL SELECT 'order','manufacturing_order','manufacturing','manufacturing.execution',id,company_id,branch_id,advanced,witness FROM (SELECT o.id,o.company_id,o.branch_id,o.warehouse_id,recommendation.advanced,\n jsonb_build_object('order',jsonb_build_array(o.id,o.company_id,o.branch_id,o.warehouse_id,o.recommendation_id,o.specification_id,o.specification_version,o.planned_quantity_milli,o.created_by,o.created_at),'recommendation',recommendation.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) witness\n FROM manufacturing_orders o JOIN (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) recommendation ON recommendation.id=o.recommendation_id AND recommendation.company_id=o.company_id AND recommendation.branch_id=o.branch_id AND recommendation.warehouse_id=o.warehouse_id AND recommendation.specification_id=o.specification_id AND recommendation.specification_version=o.specification_version\n JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=o.specification_id AND specification.company_id=o.company_id\n JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=o.warehouse_id AND warehouse.company_id=o.company_id AND warehouse.branch_id=o.branch_id) production\n UNION ALL SELECT 'scenario','planning_scenario','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) scenario\n UNION ALL SELECT 'recommendation','planning_recommendation','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) recommendation) source) production_metric CROSS JOIN production_metric_clock WHERE production_metric.kind='order' AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=production_metric.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'finance.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=production_metric.branch_id OR g.scope_kind='department' AND g.scope_node_id=production_metric.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND (NOT production_metric.advanced OR ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing-mrp' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='manufacturing' AND parent.package_version IN (1)))))) purchased_production ON purchased_production.id=o.id\n      JOIN manufacturing_specifications s ON s.id=o.specification_id\n      JOIN (SELECT \"id\",\"company_id\",\"sku\",\"name\",\"unit\",\"price_minor\",\"tax_bps\",\"status\",\"version\",\"tracking_mode\",\"item_type\" FROM commerce_products) p ON p.id=s.output_product_id AND p.company_id=o.company_id\n      JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"code\",\"name\",\"status\",\"version\" FROM commerce_warehouses) w ON w.id=o.warehouse_id AND w.company_id=o.company_id\n      JOIN (SELECT \"id\",\"company_id\",\"chart_id\",\"period_id\",\"journal_number\",\"entry_date\",\"currency\",\"fx_rate_micros\",\"source_type\",\"source_id\",\"memo\",\"status\",\"is_opening\",\"version\",\"created_by\",\"posted_by\",\"posted_at\",\"reversed_by\",\"reversed_at\",\"created_at\",\"updated_at\" FROM finance_journals) j ON j.id=m.journal_id AND j.company_id=m.company_id AND j.status='posted' AND j.currency=?\n      JOIN (SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings) cs ON cs.company_id=o.company_id AND cs.currency=j.currency\n      WHERE m.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND o.status='completed'\n        AND m.movement_kind IN ('material_issue','material_return','labor') AND j.posted_at>=? AND j.posted_at<?\n      GROUP BY 1,w.id ORDER BY 1",
    binds: &[BindField::DepartmentId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::Currency, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::FromMs, BindField::ToMs],
    scope: ScopeRequirement { company: true, branch: true, order: false, specification: false, version: false },
    authority: Authority { permission: "finance.read", module: "manufacturing", source: "manufacturing.costs" },
    cross_owner: &["FROM assignments g WHERE g.id=?", "FROM planning_scenarios s", "company_package_grants", "FROM commerce_products) p", "FROM finance_journals) j"],
};
/// Census-frozen statement for `metric-production-cost-total` (closure over the five-file slice).
pub const PLAN_METRIC_PRODUCTION_COST_TOTAL: ReadPlan = ReadPlan {
    kind: RD_METRIC_PRODUCTION_COST_TOTAL,
    caller: "executive.metric-production-cost",
    sql: "SELECT 'Posted production costs' label,COALESCE(sum(m.amount_minor::numeric),0)::text value\n      FROM manufacturing_cost_movements m\n      JOIN manufacturing_orders o ON o.id=m.order_id AND o.company_id=m.company_id\n      JOIN (SELECT id FROM manufacturing_orders) purchased_production ON purchased_production.id=o.id\n      JOIN manufacturing_specifications s ON s.id=o.specification_id\n      JOIN (SELECT \"id\",\"company_id\",\"sku\",\"name\",\"unit\",\"price_minor\",\"tax_bps\",\"status\",\"version\",\"tracking_mode\",\"item_type\" FROM commerce_products) p ON p.id=s.output_product_id AND p.company_id=o.company_id\n      JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"code\",\"name\",\"status\",\"version\" FROM commerce_warehouses) w ON w.id=o.warehouse_id AND w.company_id=o.company_id\n      JOIN (SELECT \"id\",\"company_id\",\"chart_id\",\"period_id\",\"journal_number\",\"entry_date\",\"currency\",\"fx_rate_micros\",\"source_type\",\"source_id\",\"memo\",\"status\",\"is_opening\",\"version\",\"created_by\",\"posted_by\",\"posted_at\",\"reversed_by\",\"reversed_at\",\"created_at\",\"updated_at\" FROM finance_journals) j ON j.id=m.journal_id AND j.company_id=m.company_id AND j.status='posted' AND j.currency=?\n      JOIN (SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings) cs ON cs.company_id=o.company_id AND cs.currency=j.currency\n      WHERE m.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND o.status='completed'\n        AND m.movement_kind IN ('material_issue','material_return','labor') AND j.posted_at>=? AND j.posted_at<?\n      GROUP BY 1 ORDER BY 1",
    binds: &[BindField::Currency, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::FromMs, BindField::ToMs],
    scope: ScopeRequirement { company: true, branch: true, order: false, specification: false, version: false },
    authority: Authority { permission: "finance.read", module: "manufacturing", source: "manufacturing.costs" },
    cross_owner: &["FROM commerce_products) p", "FROM finance_journals) j"],
};
/// Census-frozen statement for `metric-production-cost-total-enforced` (closure over the five-file slice).
pub const PLAN_METRIC_PRODUCTION_COST_TOTAL_ENFORCED: ReadPlan = ReadPlan {
    kind: RD_METRIC_PRODUCTION_COST_TOTAL_ENFORCED,
    caller: "executive.metric-production-cost",
    sql: "SELECT 'Posted production costs' label,COALESCE(sum(m.amount_minor::numeric),0)::text value\n      FROM manufacturing_cost_movements m\n      JOIN manufacturing_orders o ON o.id=m.order_id AND o.company_id=m.company_id\n      JOIN (WITH production_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT production_metric.id FROM (SELECT source.*,?::text department_id FROM (SELECT 'specification'::text kind,'manufacturing_spec'::text record_type,'manufacturing'::text module_id,'manufacturing.bom'::text capability,id,company_id,branch_id,advanced,witness FROM (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) spec\n UNION ALL SELECT 'order','manufacturing_order','manufacturing','manufacturing.execution',id,company_id,branch_id,advanced,witness FROM (SELECT o.id,o.company_id,o.branch_id,o.warehouse_id,recommendation.advanced,\n jsonb_build_object('order',jsonb_build_array(o.id,o.company_id,o.branch_id,o.warehouse_id,o.recommendation_id,o.specification_id,o.specification_version,o.planned_quantity_milli,o.created_by,o.created_at),'recommendation',recommendation.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) witness\n FROM manufacturing_orders o JOIN (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) recommendation ON recommendation.id=o.recommendation_id AND recommendation.company_id=o.company_id AND recommendation.branch_id=o.branch_id AND recommendation.warehouse_id=o.warehouse_id AND recommendation.specification_id=o.specification_id AND recommendation.specification_version=o.specification_version\n JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=o.specification_id AND specification.company_id=o.company_id\n JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=o.warehouse_id AND warehouse.company_id=o.company_id AND warehouse.branch_id=o.branch_id) production\n UNION ALL SELECT 'scenario','planning_scenario','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) scenario\n UNION ALL SELECT 'recommendation','planning_recommendation','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) recommendation) source) production_metric CROSS JOIN production_metric_clock WHERE production_metric.kind='order' AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=production_metric.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'finance.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=production_metric.branch_id OR g.scope_kind='department' AND g.scope_node_id=production_metric.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND (NOT production_metric.advanced OR ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing-mrp' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='manufacturing' AND parent.package_version IN (1)))))) purchased_production ON purchased_production.id=o.id\n      JOIN manufacturing_specifications s ON s.id=o.specification_id\n      JOIN (SELECT \"id\",\"company_id\",\"sku\",\"name\",\"unit\",\"price_minor\",\"tax_bps\",\"status\",\"version\",\"tracking_mode\",\"item_type\" FROM commerce_products) p ON p.id=s.output_product_id AND p.company_id=o.company_id\n      JOIN (SELECT \"id\",\"company_id\",\"branch_id\",\"code\",\"name\",\"status\",\"version\" FROM commerce_warehouses) w ON w.id=o.warehouse_id AND w.company_id=o.company_id\n      JOIN (SELECT \"id\",\"company_id\",\"chart_id\",\"period_id\",\"journal_number\",\"entry_date\",\"currency\",\"fx_rate_micros\",\"source_type\",\"source_id\",\"memo\",\"status\",\"is_opening\",\"version\",\"created_by\",\"posted_by\",\"posted_at\",\"reversed_by\",\"reversed_at\",\"created_at\",\"updated_at\" FROM finance_journals) j ON j.id=m.journal_id AND j.company_id=m.company_id AND j.status='posted' AND j.currency=?\n      JOIN (SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings) cs ON cs.company_id=o.company_id AND cs.currency=j.currency\n      WHERE m.company_id=? AND (?::text IS NULL OR o.branch_id=?) AND o.status='completed'\n        AND m.movement_kind IN ('material_issue','material_return','labor') AND j.posted_at>=? AND j.posted_at<?\n      GROUP BY 1 ORDER BY 1",
    binds: &[BindField::DepartmentId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::Currency, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::FromMs, BindField::ToMs],
    scope: ScopeRequirement { company: true, branch: true, order: false, specification: false, version: false },
    authority: Authority { permission: "finance.read", module: "manufacturing", source: "manufacturing.costs" },
    cross_owner: &["FROM assignments g WHERE g.id=?", "FROM planning_scenarios s", "company_package_grants", "FROM commerce_products) p", "FROM finance_journals) j"],
};

/// Census-frozen statement for `package-obligations-facts` (bool/actor BindField slice).
pub const PLAN_PACKAGE_OBLIGATIONS_FACTS: ReadPlan = ReadPlan {
    kind: RD_PACKAGE_OBLIGATIONS_FACTS,
    caller: "package.obligations",
    sql: "WITH scope AS(SELECT ?::text company_id,?::boolean full),orders AS MATERIALIZED(SELECT o.* FROM (SELECT o.*,COALESCE(valid.advanced,false) advanced,valid.id IS NOT NULL source_valid FROM manufacturing_orders o LEFT JOIN (SELECT o.id,o.company_id,o.branch_id,o.warehouse_id,recommendation.advanced,\n jsonb_build_object('order',jsonb_build_array(o.id,o.company_id,o.branch_id,o.warehouse_id,o.recommendation_id,o.specification_id,o.specification_version,o.planned_quantity_milli,o.created_by,o.created_at),'recommendation',recommendation.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) witness\n FROM manufacturing_orders o JOIN (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) recommendation ON recommendation.id=o.recommendation_id AND recommendation.company_id=o.company_id AND recommendation.branch_id=o.branch_id AND recommendation.warehouse_id=o.warehouse_id AND recommendation.specification_id=o.specification_id AND recommendation.specification_version=o.specification_version\n JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=o.specification_id AND specification.company_id=o.company_id\n JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=o.warehouse_id AND warehouse.company_id=o.company_id AND warehouse.branch_id=o.branch_id) valid ON valid.id=o.id AND valid.company_id=o.company_id) o,scope WHERE o.company_id=scope.company_id AND (scope.full OR o.advanced OR NOT o.source_valid))\n SELECT 'order' kind,o.id,to_jsonb(o)::text fact FROM orders o WHERE o.status NOT IN ('completed','cancelled') OR NOT o.source_valid\n UNION ALL SELECT 'specification',s.id,to_jsonb(s)::text FROM manufacturing_specifications s,scope WHERE scope.full AND s.company_id=scope.company_id AND s.status NOT IN ('approved','rejected','retired')\n UNION ALL SELECT 'accounting-profile',p.id,to_jsonb(p)::text FROM manufacturing_accounting_profiles p,scope WHERE scope.full AND p.company_id=scope.company_id AND p.status NOT IN ('approved','rejected','retired')\n UNION ALL SELECT 'material-reservation',r.id,to_jsonb(r)::text FROM manufacturing_material_reservations r JOIN orders o ON o.id=r.order_id WHERE r.quantity_milli>r.consumed_milli+r.released_milli\n UNION ALL SELECT 'cost-pool',pool.id,to_jsonb(pool)::text FROM manufacturing_cost_pools pool,scope WHERE pool.company_id=scope.company_id AND pool.status NOT IN ('allocated','reversed') AND (scope.full OR EXISTS(${probeJoined}) OR NOT EXISTS(${probePlain}))\n UNION ALL SELECT 'completed-cost',o.id,to_jsonb(o)::text FROM orders o LEFT JOIN manufacturing_cost_snapshots cost ON cost.order_id=o.id WHERE o.status='completed' AND (cost.id IS NULL OR cost.total_minor<>o.material_cost_minor+o.labor_cost_minor+o.overhead_cost_minor OR cost.output_quantity_milli IS DISTINCT FROM o.reported_output_milli)\n ORDER BY kind,id",
    binds: &[BindField::CompanyId, BindField::Full],
    scope: ScopeRequirement { company: true, branch: false, order: false, specification: false, version: false },
    authority: Authority { permission: "package.settlement", module: "manufacturing", source: "package.obligations" },
    cross_owner: &["FROM planning_recommendations r", "(SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse"],
};
/// Census-frozen statement for `attachment-actor-current-base` (bool/actor BindField slice).
pub const PLAN_ATTACHMENT_ACTOR_CURRENT_BASE: ReadPlan = ReadPlan {
    kind: RD_ATTACHMENT_ACTOR_CURRENT_BASE,
    caller: "manufacturing.attachment-read",
    sql: "SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))\n AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)\n AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)\n AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)",
    binds: &[BindField::CompanyId, BindField::BranchId, BindField::DepartmentId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentVersion, BindField::AssignmentVersion, BindField::RoleRevision, BindField::RoleRevision, BindField::SessionId, BindField::CompanyId, BindField::UserId, BindField::IdentityVersion, BindField::CompanyId, BindField::UserId, BindField::IdentityVersion, BindField::EmergencyUntil, BindField::EmergencyUntil],
    scope: ScopeRequirement { company: true, branch: true, order: false, specification: false, version: false },
    authority: READ,
    cross_owner: &["FROM assignments g WHERE g.id=?", "FROM iam_roles role", "FROM iam_revoked_sessions"],
};
/// Census-frozen statement for `attachment-actor-current-authority` (bool/actor BindField slice).
pub const PLAN_ATTACHMENT_ACTOR_CURRENT_AUTHORITY: ReadPlan = ReadPlan {
    kind: RD_ATTACHMENT_ACTOR_CURRENT_AUTHORITY,
    caller: "manufacturing.attachment-read",
    sql: "SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))\n AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)\n AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)\n AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint)",
    binds: &[BindField::CompanyId, BindField::BranchId, BindField::DepartmentId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentVersion, BindField::AssignmentVersion, BindField::RoleRevision, BindField::RoleRevision, BindField::SessionId, BindField::CompanyId, BindField::UserId, BindField::IdentityVersion, BindField::CompanyId, BindField::UserId, BindField::IdentityVersion, BindField::EmergencyUntil, BindField::EmergencyUntil, BindField::SessionId, BindField::CompanyId, BindField::UserId, BindField::AssignmentId, BindField::Revision, BindField::AssignmentVersion],
    scope: ScopeRequirement { company: true, branch: true, order: false, specification: false, version: false },
    authority: READ,
    cross_owner: &["FROM assignments g WHERE g.id=?", "FROM active_work_contexts c"],
};
/// Census-frozen statement for `attachment-actor-current-hr` (bool/actor BindField slice).
pub const PLAN_ATTACHMENT_ACTOR_CURRENT_HR: ReadPlan = ReadPlan {
    kind: RD_ATTACHMENT_ACTOR_CURRENT_HR,
    caller: "manufacturing.attachment-read",
    sql: "SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))\n AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)\n AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)\n AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT \"company_id\",\"kind\",\"scope_id\",\"version\",\"position_id\",\"person_id\",\"effective_at\" FROM authority_seats) s JOIN (SELECT \"id\", \"user_id\", \"company_id\", \"legal_name\", \"preferred_name\", \"email\", \"phone\", \"country_code\", \"status\", \"version\", \"created_by\", \"created_at\", \"updated_at\", \"merged_into_id\", \"work_email\", \"work_phone\" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT \"id\", \"person_id\", \"company_id\", \"branch_id\", \"department_id\", \"worker_type\", \"employment_type\", \"status\", \"start_date\", \"end_date\", \"manager_person_id\", \"job_title\", \"currency\", \"version\", \"created_by\", \"created_at\", \"updated_at\", \"pay_group_id\", \"level_id\", \"position_id\", \"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))",
    binds: &[BindField::CompanyId, BindField::BranchId, BindField::DepartmentId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentVersion, BindField::AssignmentVersion, BindField::RoleRevision, BindField::RoleRevision, BindField::SessionId, BindField::CompanyId, BindField::UserId, BindField::IdentityVersion, BindField::CompanyId, BindField::UserId, BindField::IdentityVersion, BindField::EmergencyUntil, BindField::EmergencyUntil, BindField::CompanyId, BindField::CompanyId, BindField::HrAppointmentVersion, BindField::UserId],
    scope: ScopeRequirement { company: true, branch: true, order: false, specification: false, version: false },
    authority: READ,
    cross_owner: &["FROM assignments g WHERE g.id=?", "iam_same_person"],
};
/// Census-frozen statement for `attachment-actor-current-authority-hr` (bool/actor BindField slice).
pub const PLAN_ATTACHMENT_ACTOR_CURRENT_AUTHORITY_HR: ReadPlan = ReadPlan {
    kind: RD_ATTACHMENT_ACTOR_CURRENT_AUTHORITY_HR,
    caller: "manufacturing.attachment-read",
    sql: "SELECT 1 FROM(SELECT ?::text company_id,?::text branch_id,?::text department_id)workforce_actor_scope WHERE EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=workforce_actor_scope.company_id AND (?::integer IS NULL OR g.version=?) AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=workforce_actor_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=workforce_actor_scope.department_id) AND EXISTS(SELECT 1 FROM iam_roles role WHERE role.id=g.role AND role.company_id IN ('*',g.company_id) AND role.status='active' AND (?::integer IS NULL OR role.published_revision=?)))\n AND NOT EXISTS(SELECT 1 FROM iam_revoked_sessions WHERE session_id=? AND company_id=? AND user_id=?)\n AND (?::integer IS NULL OR COALESCE((SELECT version FROM iam_members WHERE company_id=? AND user_id=?),0)=?)\n AND (?::bigint IS NULL OR ?::bigint>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM active_work_contexts c WHERE c.session_id=? AND c.company_id=? AND c.user_id=? AND c.assignment_id=? AND c.revision=? AND c.assignment_version=? AND c.expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND EXISTS(SELECT 1 FROM (SELECT \"company_id\",\"kind\",\"scope_id\",\"version\",\"position_id\",\"person_id\",\"effective_at\" FROM authority_seats) s JOIN (SELECT \"id\", \"user_id\", \"company_id\", \"legal_name\", \"preferred_name\", \"email\", \"phone\", \"country_code\", \"status\", \"version\", \"created_by\", \"created_at\", \"updated_at\", \"merged_into_id\", \"work_email\", \"work_phone\" FROM hr_people) p ON p.id=s.person_id AND p.company_id=s.company_id AND p.status='active' AND p.merged_into_id IS NULL JOIN (SELECT \"id\", \"person_id\", \"company_id\", \"branch_id\", \"department_id\", \"worker_type\", \"employment_type\", \"status\", \"start_date\", \"end_date\", \"manager_person_id\", \"job_title\", \"currency\", \"version\", \"created_by\", \"created_at\", \"updated_at\", \"pay_group_id\", \"level_id\", \"position_id\", \"self_service_top_level\" FROM hr_engagements) e ON e.person_id=p.id AND e.company_id=p.company_id AND e.status='active' WHERE s.company_id=? AND s.kind='hr' AND s.scope_id=? AND s.version=? AND s.effective_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint AND iam_same_person(p.user_id,?,s.company_id))",
    binds: &[BindField::CompanyId, BindField::BranchId, BindField::DepartmentId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentVersion, BindField::AssignmentVersion, BindField::RoleRevision, BindField::RoleRevision, BindField::SessionId, BindField::CompanyId, BindField::UserId, BindField::IdentityVersion, BindField::CompanyId, BindField::UserId, BindField::IdentityVersion, BindField::EmergencyUntil, BindField::EmergencyUntil, BindField::SessionId, BindField::CompanyId, BindField::UserId, BindField::AssignmentId, BindField::Revision, BindField::AssignmentVersion, BindField::CompanyId, BindField::CompanyId, BindField::HrAppointmentVersion, BindField::UserId],
    scope: ScopeRequirement { company: true, branch: true, order: false, specification: false, version: false },
    authority: READ,
    cross_owner: &["FROM assignments g WHERE g.id=?", "FROM active_work_contexts c", "iam_same_person"],
};

/// Census-frozen eng template for `posting-setup-entry-eng`: the prod scheduled
/// segment is replaced once by the validated `__ENG_SCHEDULED__` slot.
pub const PLAN_POSTING_SETUP_ENTRY_ENG: ReadPlan = ReadPlan {
    kind: RD_POSTING_SETUP_ENTRY_ENG,
    caller: "posting.setup-entry",
    sql: "WITH manufacturing_setup_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT a.id FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) a CROSS JOIN (SELECT ?::text company_id,NULL::text branch_id,NULL::text department_id) manufacturing_setup_scope CROSS JOIN manufacturing_setup_clock\n WHERE a.id=? AND a.user_id=? AND a.company_id=manufacturing_setup_scope.company_id AND a.role=? AND a.version=? AND a.scope_kind='holding'\n AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=manufacturing_setup_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'finance.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=manufacturing_setup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=manufacturing_setup_scope.department_id)) AND (EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=manufacturing_setup_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'finance.write')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=manufacturing_setup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=manufacturing_setup_scope.department_id)) OR EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=manufacturing_setup_scope.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'finance.approve')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=manufacturing_setup_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=manufacturing_setup_scope.department_id)))\n AND __ENG_SCHEDULED__\n AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=manufacturing_setup_scope.company_id AND starts_at<=manufacturing_setup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=manufacturing_setup_scope.company_id AND retained_at<=manufacturing_setup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=manufacturing_setup_scope.company_id AND starts_at<=manufacturing_setup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=manufacturing_setup_scope.company_id AND retained_at<=manufacturing_setup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=manufacturing_setup_scope.company_id AND starts_at<=manufacturing_setup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=manufacturing_setup_scope.company_id AND retained_at<=manufacturing_setup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pos' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=manufacturing_setup_scope.company_id AND starts_at<=manufacturing_setup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=manufacturing_setup_scope.company_id AND retained_at<=manufacturing_setup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='pms' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=manufacturing_setup_scope.company_id AND starts_at<=manufacturing_setup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=manufacturing_setup_scope.company_id AND retained_at<=manufacturing_setup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='sales' AND purchase.package_version=1)) OR (EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=manufacturing_setup_scope.company_id AND starts_at<=manufacturing_setup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=manufacturing_setup_scope.company_id AND retained_at<=manufacturing_setup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=manufacturing_setup_scope.company_id AND starts_at<=manufacturing_setup_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=manufacturing_setup_scope.company_id AND retained_at<=manufacturing_setup_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1)))",
    binds: &[BindField::CompanyId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::Version, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::AssignmentId, BindField::UserId, BindField::Role],
    scope: ScopeRequirement { company: true, branch: false, order: false, specification: false, version: true },
    authority: Authority { permission: "finance.read+finance.write+finance.approve", module: "manufacturing", source: "posting.setup" },
    cross_owner: &["FROM assignments g WHERE g.id=?", "company_package_grants", "company_package_history_rights"],
};

/// Exact live SQL for the native finance journal owner source (zero
/// binds; byte-identical to
/// `crate::adapters::finance_record_sources::JOURNAL_SQL`, the successor
/// to the deleted TS `manufacturingJournalSelect(...)` render). The
/// Finance consumer splices this text under
/// `rootOwnerExistsSql(roots, journal, 'owner_source')`; planned through
/// the owner read-plan route it needs no TypeScript SQL text.
pub const PLAN_FINANCE_JOURNAL_SOURCES: ReadPlan = ReadPlan {
    kind: RD_FINANCE_JOURNAL_SOURCES,
    caller: "finance.document-purchases",
    sql: crate::adapters::finance_record_sources::JOURNAL_SQL,
    binds: &[],
    scope: ScopeRequirement {
        company: false,
        branch: false,
        order: false,
        specification: false,
        version: false,
    },
    authority: Authority {
        permission: "finance.read",
        module: "manufacturing",
        source: "finance.production-costing",
    },
    cross_owner: &[
        "JOIN planning_recommendations recommendation",
        "JOIN planning_scenarios scenario",
        "JOIN command_receipts receipt",
        "JOIN finance_journals journal",
        "FROM finance_journal_lines",
        "FROM manufacturing_cost_movements movement",
    ],
};

pub const PLANS: &[ReadPlan] = &[
    PLAN_SPECIFICATION,
    PLAN_SPECIFICATION_VERSION,
    PLAN_SPECIFICATION_LINES,
    PLAN_ORDER_SPECIFICATION_LINES,
    PLAN_ORDERS,
    PLAN_ORDER_DETAIL,
    PLAN_MATERIAL_RESERVATIONS,
    PLAN_ORDER_EVENTS,
    PLAN_ORDER_POSTINGS,
    PLAN_ORDER_OPERATIONS,
    PLAN_LOT_GENEALOGY,
    PLAN_PRODUCT_GENEALOGY,
    PLAN_ACCOUNTING_PROFILES,
    PLAN_SPECIFICATIONS,
    PLAN_OPEN_ORDERS,
    PLAN_SPECIFICATION_OPERATION,
    PLAN_COST_SNAPSHOT,
    PLAN_ACCOUNTING_PROFILE_APPROVED,
    PLAN_ACCOUNTING_PROFILES_SOURCE,
    PLAN_REPORT_ACTOR_VERSION,
    PLAN_POSTING_SOURCE_STATE,
    PLAN_ATTACHMENT_ORDER_DESCRIPTOR,
    PLAN_ATTACHMENT_SPECIFICATION_DESCRIPTOR,
    PLAN_ATTACHMENT_ORDER_DESCRIPTOR_ALIASED,
    PLAN_PRODUCTION_MODULE_CURRENT,
    PLAN_COMMAND_RECEIPT,
    PLAN_NATIVE_PRODUCTION_PROBE,
    PLAN_SCOPED_ORDER,
    PLAN_ATTACHMENT_SPECIFICATION_IMAGE,
    PLAN_ATTACHMENT_SCENARIO_IMAGE,
    PLAN_ATTACHMENT_ORDER_IMAGE,
    PLAN_EXECUTIVE_COST_SEARCH,
    PLAN_EXECUTIVE_COST_SEARCH_QUERY,
    PLAN_EXECUTIVE_COST_SEARCH_CURSOR,
    PLAN_EXECUTIVE_COST_SEARCH_QUERY_CURSOR,
    PLAN_EXECUTIVE_COST_SEARCH_ENFORCED,
    PLAN_EXECUTIVE_COST_SEARCH_QUERY_ENFORCED,
    PLAN_EXECUTIVE_COST_SEARCH_CURSOR_ENFORCED,
    PLAN_EXECUTIVE_COST_SEARCH_QUERY_CURSOR_ENFORCED,
    PLAN_EXECUTIVE_COST_READ,
    PLAN_EXECUTIVE_COST_READ_ENFORCED,
    PLAN_PURCHASE_ASSIGNMENT_READ,
    PLAN_PURCHASE_ASSIGNMENT_WRITE,
    PLAN_PURCHASE_ASSIGNMENT_REVIEW,
    PLAN_PURCHASE_SOURCE_SPECIFICATION,
    PLAN_PURCHASE_SOURCE_SCENARIO,
    PLAN_PURCHASE_SOURCE_RECOMMENDATION,
    PLAN_PURCHASE_SOURCE_ORDER,
    PLAN_PURCHASE_SOURCE_RESOURCE,
    PLAN_PURCHASE_SOURCE_ACCOUNTING,
    PLAN_PURCHASE_APPROVED_SCENARIO,
    PLAN_PURCHASE_APPROVED_RECOMMENDATION,
    PLAN_PURCHASE_WORKSPACE_RECORDS,
    PLAN_ATTACHMENT_PURCHASE_RECORD,
    PLAN_ATTACHMENT_PURCHASE_ALLOWED_READ,
    PLAN_ATTACHMENT_PURCHASE_ALLOWED_WRITE,
    PLAN_PURCHASE_WORKSPACE_RECORD,
    PLAN_POSTING_SETUP_ENTRY,
    PLAN_POSTING_SETUP_ENTRY_SCHEDULED,
    PLAN_METRIC_ORDERS_MONTH,
    PLAN_METRIC_ORDERS_MONTH_ENFORCED,
    PLAN_METRIC_ORDERS_MONTH_SCRAP,
    PLAN_METRIC_ORDERS_MONTH_SCRAP_ENFORCED,
    PLAN_METRIC_ORDERS_BRANCH,
    PLAN_METRIC_ORDERS_BRANCH_ENFORCED,
    PLAN_METRIC_ORDERS_BRANCH_SCRAP,
    PLAN_METRIC_ORDERS_BRANCH_SCRAP_ENFORCED,
    PLAN_METRIC_PRODUCTION_COST_MONTH,
    PLAN_METRIC_PRODUCTION_COST_MONTH_ENFORCED,
    PLAN_METRIC_PRODUCTION_COST_BRANCH,
    PLAN_METRIC_PRODUCTION_COST_BRANCH_ENFORCED,
    PLAN_METRIC_PRODUCTION_COST_PRODUCT,
    PLAN_METRIC_PRODUCTION_COST_PRODUCT_ENFORCED,
    PLAN_METRIC_PRODUCTION_COST_WAREHOUSE,
    PLAN_METRIC_PRODUCTION_COST_WAREHOUSE_ENFORCED,
    PLAN_METRIC_PRODUCTION_COST_TOTAL,
    PLAN_METRIC_PRODUCTION_COST_TOTAL_ENFORCED,
    PLAN_PACKAGE_OBLIGATIONS_FACTS,
    PLAN_ATTACHMENT_ACTOR_CURRENT_BASE,
    PLAN_ATTACHMENT_ACTOR_CURRENT_AUTHORITY,
    PLAN_ATTACHMENT_ACTOR_CURRENT_HR,
    PLAN_ATTACHMENT_ACTOR_CURRENT_AUTHORITY_HR,
    PLAN_POSTING_SETUP_ENTRY_ENG,
    PLAN_FINANCE_JOURNAL_SOURCES,
];

/// Exact assertion condition for the attachment order version witness.
pub const GUARD_PLAN_ATTACHMENT_ORDER_VERSION: ReadPlan = ReadPlan {
    kind: GUARD_ATTACHMENT_ORDER_VERSION,
    caller: "files.attachments|manufacturing.files",
    sql: "EXISTS(SELECT 1 FROM manufacturing_orders WHERE id=? AND company_id=? AND version=?)",
    binds: &[BindField::Id, BindField::CompanyId, BindField::Version],
    scope: ScopeRequirement {
        company: true,
        branch: false,
        order: false,
        specification: false,
        version: true,
    },
    authority: WRITE_REVIEW,
    cross_owner: &[],
};

/// Exact assertion condition for the attachment specification version witness.
pub const GUARD_PLAN_ATTACHMENT_SPECIFICATION_VERSION: ReadPlan = ReadPlan {
    kind: GUARD_ATTACHMENT_SPECIFICATION_VERSION,
    caller: "files.attachments|manufacturing.files",
    sql: "EXISTS(SELECT 1 FROM manufacturing_specifications WHERE id=? AND company_id=? AND version=?)",
    binds: &[BindField::Id, BindField::CompanyId, BindField::Version],
    scope: ScopeRequirement {
        company: true,
        branch: false,
        order: false,
        specification: false,
        version: true,
    },
    authority: WRITE_REVIEW,
    cross_owner: &[],
};

/// Exact assertion condition for the attachment purchase source witness
/// (two purchased-scope predicates, records.read and records.write).
pub const GUARD_PLAN_ATTACHMENT_PURCHASE_SOURCE: ReadPlan = ReadPlan {
    kind: GUARD_ATTACHMENT_PURCHASE_SOURCE,
    caller: "files.attachments|manufacturing.files",
    sql: "EXISTS(SELECT 1 FROM (SELECT source.*,?::text department_id FROM (SELECT 'specification'::text kind,'manufacturing_spec'::text record_type,'manufacturing'::text module_id,'manufacturing.bom'::text capability,id,company_id,branch_id,advanced,witness FROM (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,
 jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness
 FROM manufacturing_specifications s) spec
 UNION ALL SELECT 'order','manufacturing_order','manufacturing','manufacturing.execution',id,company_id,branch_id,advanced,witness FROM (SELECT o.id,o.company_id,o.branch_id,o.warehouse_id,recommendation.advanced,
 jsonb_build_object('order',jsonb_build_array(o.id,o.company_id,o.branch_id,o.warehouse_id,o.recommendation_id,o.specification_id,o.specification_version,o.planned_quantity_milli,o.created_by,o.created_at),'recommendation',recommendation.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) witness
 FROM manufacturing_orders o JOIN (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,
 jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness
 FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,
 (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,
 jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness
 FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'
 AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id
 AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint
 WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) recommendation ON recommendation.id=o.recommendation_id AND recommendation.company_id=o.company_id AND recommendation.branch_id=o.branch_id AND recommendation.warehouse_id=o.warehouse_id AND recommendation.specification_id=o.specification_id AND recommendation.specification_version=o.specification_version
 JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,
 jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness
 FROM manufacturing_specifications s) specification ON specification.id=o.specification_id AND specification.company_id=o.company_id
 JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=o.warehouse_id AND warehouse.company_id=o.company_id AND warehouse.branch_id=o.branch_id) production
 UNION ALL SELECT 'scenario','planning_scenario','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,
 (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,
 jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness
 FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'
 AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id
 AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint
 WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,
 jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness
 FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) scenario
 UNION ALL SELECT 'recommendation','planning_recommendation','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,
 jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness
 FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,
 (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,
 jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness
 FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'
 AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id
 AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint
 WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,
 jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness
 FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) recommendation) source) production_file_scope WHERE id=? AND company_id=? AND kind=? AND witness::text=? AND (branch_id IS NULL OR ?::text IS NULL OR branch_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=production_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.read')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=production_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=production_file_scope.department_id)) AND ?::jsonb @> jsonb_build_array(production_file_scope.module_id) AND EXISTS(SELECT 1 FROM assignments selected WHERE selected.id=? AND (jsonb_array_length(selected.modules_json::jsonb)=0 OR selected.modules_json::jsonb @> jsonb_build_array(production_file_scope.module_id)))) AND EXISTS(SELECT 1 FROM (SELECT source.*,?::text department_id FROM (SELECT 'specification'::text kind,'manufacturing_spec'::text record_type,'manufacturing'::text module_id,'manufacturing.bom'::text capability,id,company_id,branch_id,advanced,witness FROM (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,
 jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness
 FROM manufacturing_specifications s) spec
 UNION ALL SELECT 'order','manufacturing_order','manufacturing','manufacturing.execution',id,company_id,branch_id,advanced,witness FROM (SELECT o.id,o.company_id,o.branch_id,o.warehouse_id,recommendation.advanced,
 jsonb_build_object('order',jsonb_build_array(o.id,o.company_id,o.branch_id,o.warehouse_id,o.recommendation_id,o.specification_id,o.specification_version,o.planned_quantity_milli,o.created_by,o.created_at),'recommendation',recommendation.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) witness
 FROM manufacturing_orders o JOIN (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,
 jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness
 FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,
 (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,
 jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness
 FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'
 AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id
 AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint
 WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) recommendation ON recommendation.id=o.recommendation_id AND recommendation.company_id=o.company_id AND recommendation.branch_id=o.branch_id AND recommendation.warehouse_id=o.warehouse_id AND recommendation.specification_id=o.specification_id AND recommendation.specification_version=o.specification_version
 JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,
 jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness
 FROM manufacturing_specifications s) specification ON specification.id=o.specification_id AND specification.company_id=o.company_id
 JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=o.warehouse_id AND warehouse.company_id=o.company_id AND warehouse.branch_id=o.branch_id) production
 UNION ALL SELECT 'scenario','planning_scenario','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,
 (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,
 jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness
 FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'
 AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id
 AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint
 WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,
 jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness
 FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) scenario
 UNION ALL SELECT 'recommendation','planning_recommendation','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,
 jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness
 FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,
 (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,
 jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness
 FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'
 AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id
 AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint
 WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,
 jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness
 FROM manufacturing_specifications s) specification ON specification.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) recommendation) source) production_file_scope WHERE id=? AND company_id=? AND kind=? AND witness::text=? AND (branch_id IS NULL OR ?::text IS NULL OR branch_id=?) AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=production_file_scope.company_id
    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)
    AND iam_role_allows(g.role,g.company_id,'records.write')
    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=production_file_scope.branch_id OR g.scope_kind='department' AND g.scope_node_id=production_file_scope.department_id)) AND ?::jsonb @> jsonb_build_array(production_file_scope.module_id) AND EXISTS(SELECT 1 FROM assignments selected WHERE selected.id=? AND (jsonb_array_length(selected.modules_json::jsonb)=0 OR selected.modules_json::jsonb @> jsonb_build_array(production_file_scope.module_id))))",
    binds: &[BindField::DepartmentId, BindField::Id, BindField::CompanyId, BindField::Kind, BindField::Witness, BindField::BranchId, BindField::BranchId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::ModulesJson, BindField::AssignmentId, BindField::DepartmentId, BindField::Id, BindField::CompanyId, BindField::Kind, BindField::Witness, BindField::BranchId, BindField::BranchId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::ModulesJson, BindField::AssignmentId],
    scope: ScopeRequirement { company: true, branch: true, order: false, specification: false, version: false },
    authority: Authority { permission: "records.read+records.write", module: "planning|manufacturing", source: "records.source" },
    cross_owner: &[
        "(SELECT id,company_id,status,item_type FROM commerce_products) product",
        "(SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse",
        "FROM planning_scenarios s",
        "FROM planning_recommendations r",
        "FROM assignments g WHERE g.id=?",
        "FROM assignments selected WHERE selected.id=?",
    ],
};

/// Closed caller-unit guard registry. Guard plans are read-only conditions
/// executed by the Workflow assertion writer, never projections.
pub const GUARDS: &[ReadPlan] = &[
    GUARD_PLAN_APPROVED_SPECIFICATION,
    GUARD_PLAN_INDEPENDENT_QC,
    GUARD_PLAN_ORDER_VERSION,
    GUARD_PLAN_APPROVED_ACCOUNTING_PROFILE,
    GUARD_PLAN_COMPLETED_ROUTING,
    GUARD_PLAN_ROUTING_SEQUENCE,
    GUARD_PLAN_ATTACHMENT_ORDER_VERSION,
    GUARD_PLAN_ATTACHMENT_SPECIFICATION_VERSION,
    GUARD_PLAN_ATTACHMENT_PURCHASE_SOURCE,
];

/// Resolve a registered read kind. Unknown kinds are rejected at planning time;
/// they never cause a live read to fail or fall back to a 503 marker.
pub fn plan(kind: &str) -> Option<&'static ReadPlan> {
    PLANS.iter().find(|entry| entry.kind == kind)
}

/// Alias of [`plan`] matching the `read_statement` resolver name other owners expose.
pub fn read_statement(kind: &str) -> Option<&'static ReadPlan> {
    plan(kind)
}

pub fn is_owner_read(kind: &str) -> bool {
    plan(kind).is_some()
}

/// Resolve a registered caller-unit guard kind.
pub fn guard_plan(kind: &str) -> Option<&'static ReadPlan> {
    GUARDS.iter().find(|entry| entry.kind == kind)
}

pub fn is_owner_guard(kind: &str) -> bool {
    guard_plan(kind).is_some()
}

pub fn kinds() -> impl Iterator<Item = &'static str> {
    PLANS.iter().map(|entry| entry.kind)
}

pub fn guard_kinds() -> impl Iterator<Item = &'static str> {
    GUARDS.iter().map(|entry| entry.kind)
}

pub fn lock_plan(kind: &str) -> Option<&'static LockPlan> {
    LOCKS.iter().find(|entry| entry.kind == kind)
}

pub fn is_owner_lock(kind: &str) -> bool {
    lock_plan(kind).is_some()
}

pub fn lock_kinds() -> impl Iterator<Item = &'static str> {
    LOCKS.iter().map(|entry| entry.kind)
}

/// Invalid-kind validation error for a future native owner-read transport.
pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "MANUFACTURING_READ_PLAN_INVALID",
        "Review the Manufacturing owner read plan.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_registry_of_caller_unit_reads_and_guards() {
        assert_eq!(PLANS.len(), 84);
        assert_eq!(kinds().count(), 84);
        assert_eq!(GUARDS.len(), 9);
        assert_eq!(guard_kinds().count(), 9);
        assert_eq!(LOCKS.len(), 8);
        assert_eq!(lock_kinds().count(), 8);
        for kind in kinds() {
            assert!(plan(kind).is_some(), "{kind}");
            assert!(is_owner_read(kind), "{kind}");
        }
        for kind in guard_kinds() {
            assert!(guard_plan(kind).is_some(), "{kind}");
            assert!(is_owner_guard(kind), "{kind}");
        }
        for kind in lock_kinds() {
            assert!(lock_plan(kind).is_some(), "{kind}");
            assert!(is_owner_lock(kind), "{kind}");
        }
        assert_eq!(
            kinds().collect::<std::collections::BTreeSet<_>>().len(),
            84,
            "read kinds must be unique"
        );
        assert_eq!(
            guard_kinds()
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            9,
            "guard kinds must be unique"
        );
        assert_eq!(
            lock_kinds()
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            8,
            "lock kinds must be unique"
        );
        assert_eq!(plan("bogus.read"), None);
        assert!(!is_owner_read("specification-prune"));
        assert!(!is_owner_guard("bogus.guard"));
        assert!(!is_owner_lock("bogus.lock"));
    }

    #[test]
    fn plans_are_select_only_without_fail_closed_markers() {
        for entry in PLANS {
            let sql = entry.sql;
            assert!(
                sql.starts_with("SELECT ") || sql.starts_with("WITH "),
                "{}",
                entry.kind
            );
            assert!(!sql.contains(';'), "{}", entry.kind);
            for banned in [
                "INSERT",
                "UPDATE ",
                "DELETE",
                "FOR UPDATE",
                "503",
                "UNAVAILABLE",
                "fail closed",
            ] {
                assert!(!sql.contains(banned), "{} contains {banned}", entry.kind);
            }
            assert_eq!(
                sql.matches('?').count(),
                entry.binds.len(),
                "{} bind count",
                entry.kind
            );
        }
    }

    #[test]
    fn guards_are_read_only_conditions_without_fail_closed_markers() {
        for entry in GUARDS {
            let sql = entry.sql;
            assert!(
                sql.starts_with("EXISTS(") || sql.starts_with("NOT EXISTS("),
                "{}",
                entry.kind
            );
            assert!(!sql.contains(';'), "{}", entry.kind);
            for banned in [
                "INSERT",
                "UPDATE ",
                "DELETE",
                "FOR UPDATE",
                "LOCK TABLE",
                "503",
                "UNAVAILABLE",
                "fail closed",
            ] {
                assert!(!sql.contains(banned), "{} contains {banned}", entry.kind);
            }
            assert_eq!(
                sql.matches('?').count(),
                entry.binds.len(),
                "{} bind count",
                entry.kind
            );
        }
    }

    #[test]
    fn locks_are_fixed_owner_statements_with_exact_bind_counts() {
        for entry in LOCKS {
            let sql = entry.sql;
            assert!(
                sql.starts_with("LOCK TABLE ") || sql.ends_with(" FOR UPDATE"),
                "{}",
                entry.kind
            );
            assert!(!sql.contains(';'), "{}", entry.kind);
            assert_eq!(
                sql.matches('?').count(),
                entry.bind_count,
                "{} bind count",
                entry.kind
            );
        }
    }

    #[test]
    fn lock_registry_matches_the_owner_lock_contract() {
        let source = include_str!("../adapters/manufacturing-lock-plan-sources.json");
        let contract: std::collections::BTreeMap<String, String> =
            serde_json::from_str(source).expect("lock contract");
        assert_eq!(contract.len(), LOCKS.len());
        for entry in LOCKS {
            assert_eq!(
                contract.get(entry.kind).map(String::as_str),
                Some(entry.sql),
                "{}",
                entry.kind
            );
        }
    }

    #[test]
    fn every_plan_carries_authority_and_cross_owner_disclosure() {
        for entry in PLANS {
            assert!(!entry.caller.is_empty(), "{}", entry.kind);
            assert!(!entry.authority.permission.is_empty(), "{}", entry.kind);
            assert!(!entry.authority.module.is_empty(), "{}", entry.kind);
            assert!(!entry.authority.source.is_empty(), "{}", entry.kind);
            for fragment in entry.cross_owner {
                assert!(
                    entry.sql.contains(fragment),
                    "{} missing {fragment}",
                    entry.kind
                );
            }
        }
    }

    #[test]
    fn byte_parity_with_live_caller_sql() {
        assert_eq!(
            plan(RD_SPECIFICATION).unwrap().sql,
            "SELECT * FROM manufacturing_specifications WHERE id=? AND company_id=?"
        );
        assert_eq!(
            plan(RD_SPECIFICATION_VERSION).unwrap().sql,
            "SELECT * FROM manufacturing_specifications WHERE id=? AND company_id=? AND version=?"
        );
        assert_eq!(
            plan(RD_SPECIFICATION_LINES).unwrap().sql,
            "SELECT * FROM manufacturing_specification_lines WHERE specification_id=? ORDER BY ordinal"
        );
        assert_eq!(
            plan(RD_ORDER_SPECIFICATION_LINES).unwrap().sql,
            "SELECT l.*,p.tracking_mode FROM manufacturing_specification_lines l JOIN commerce_products p ON p.id=l.product_id WHERE l.specification_id=? ORDER BY l.ordinal"
        );
        assert_eq!(
            plan(RD_ORDERS).unwrap().sql,
            "SELECT o.*,s.name specification_name,p.name output_name FROM manufacturing_orders o JOIN manufacturing_specifications s ON s.id=o.specification_id JOIN commerce_products p ON p.id=s.output_product_id WHERE o.company_id=? AND (?::text IS NULL OR o.branch_id=?) ORDER BY o.updated_at DESC"
        );
        assert_eq!(
            plan(RD_ORDER_DETAIL).unwrap().sql,
            "SELECT o.*,s.name specification_name,s.mode,p.name output_name,p.tracking_mode output_tracking_mode FROM manufacturing_orders o JOIN manufacturing_specifications s ON s.id=o.specification_id JOIN commerce_products p ON p.id=s.output_product_id WHERE o.id=? AND o.company_id=? AND (?::text IS NULL OR o.branch_id=?)"
        );
        assert_eq!(
            plan(RD_MATERIAL_RESERVATIONS).unwrap().sql,
            "SELECT r.*,p.name product_name,p.tracking_mode FROM manufacturing_material_reservations r JOIN commerce_products p ON p.id=r.product_id WHERE r.order_id=? ORDER BY p.name"
        );
        assert_eq!(
            plan(RD_ORDER_EVENTS).unwrap().sql,
            "SELECT * FROM manufacturing_order_events WHERE order_id=? ORDER BY version"
        );
        assert_eq!(
            plan(RD_ORDER_POSTINGS).unwrap().sql,
            "SELECT p.*,j.status journal_status FROM manufacturing_order_postings p JOIN finance_journals j ON j.id=p.journal_id WHERE p.order_id=? ORDER BY p.source_order_version"
        );
        assert_eq!(
            plan(RD_ORDER_OPERATIONS).unwrap().sql,
            "SELECT op.*,r.name resource_name,e.labor_minutes,e.machine_minutes,e.evidence,e.created_at completed_at FROM manufacturing_specification_operations op JOIN production_resources r ON r.id=op.resource_id LEFT JOIN manufacturing_operation_events e ON e.operation_id=op.id AND e.order_id=? WHERE op.specification_id=? ORDER BY op.ordinal"
        );
        assert_eq!(
            plan(RD_LOT_GENEALOGY).unwrap().sql,
            "SELECT g.*,i.lot_id input_lot_id,il.lot_code input_lot_code,il.serial_number input_serial_number,ol.lot_id output_lot_id,l.lot_code output_lot_code,l.serial_number output_serial_number FROM manufacturing_lot_genealogy g JOIN manufacturing_material_lot_issues i ON i.id=g.input_issue_id JOIN inventory_lots il ON il.id=i.lot_id JOIN manufacturing_output_lots ol ON ol.id=g.output_lot_id JOIN inventory_lots l ON l.id=ol.lot_id WHERE g.order_id=? ORDER BY g.id"
        );
        assert_eq!(
            plan(RD_PRODUCT_GENEALOGY).unwrap().sql,
            "SELECT * FROM manufacturing_genealogy WHERE order_id=?"
        );
        assert_eq!(
            plan(RD_ACCOUNTING_PROFILES).unwrap().sql,
            "SELECT id,status,version,currency,chart_id,inventory_account_id,wip_account_id,labor_account_id,overhead_account_id FROM manufacturing_accounting_profiles WHERE company_id=? ORDER BY updated_at DESC"
        );
        assert_eq!(
            plan(RD_SPECIFICATIONS).unwrap().sql,
            "SELECT * FROM manufacturing_specifications WHERE company_id=? ORDER BY updated_at DESC"
        );
        assert_eq!(
            plan(RD_OPEN_ORDERS).unwrap().sql,
            "SELECT o.*,s.name specification_name FROM manufacturing_orders o JOIN manufacturing_specifications s ON s.id=o.specification_id WHERE o.company_id=? AND o.status NOT IN ('completed','cancelled') AND (?::text IS NULL OR o.branch_id=?) ORDER BY o.updated_at DESC"
        );
        assert_eq!(
            plan(RD_SPECIFICATION_OPERATION).unwrap().sql,
            "SELECT * FROM manufacturing_specification_operations WHERE id=? AND specification_id=?"
        );
        assert_eq!(
            plan(RD_COST_SNAPSHOT).unwrap().sql,
            "SELECT * FROM manufacturing_cost_snapshots WHERE order_id=?"
        );
        assert_eq!(
            plan(RD_ACCOUNTING_PROFILE_APPROVED).unwrap().sql,
            "SELECT * FROM manufacturing_accounting_profiles WHERE company_id=? AND status='approved'"
        );
        assert_eq!(
            plan(RD_ACCOUNTING_PROFILES_SOURCE).unwrap().sql,
            "SELECT p.*,to_jsonb(p)::text source FROM manufacturing_accounting_profiles p WHERE company_id=? ORDER BY id"
        );
        assert_eq!(
            plan(RD_REPORT_ACTOR_VERSION).unwrap().sql,
            "SELECT actor_id FROM manufacturing_order_events WHERE order_id=? AND action='report' AND version=?"
        );
        assert_eq!(
            guard_plan(GUARD_APPROVED_SPECIFICATION).unwrap().sql,
            "EXISTS(SELECT 1 FROM manufacturing_specifications WHERE id=? AND company_id=? AND version=? AND status='approved')"
        );
        assert_eq!(
            guard_plan(GUARD_INDEPENDENT_QC).unwrap().sql,
            "EXISTS(SELECT 1 FROM manufacturing_order_events WHERE order_id=? AND action='report' AND version=? AND actor_id<>?)"
        );
        assert_eq!(
            guard_plan(GUARD_ORDER_VERSION).unwrap().sql,
            "EXISTS(SELECT 1 FROM manufacturing_orders WHERE id=? AND version=? AND status=?)"
        );
        assert_eq!(
            guard_plan(GUARD_APPROVED_ACCOUNTING_PROFILE).unwrap().sql,
            "EXISTS(SELECT 1 FROM manufacturing_accounting_profiles WHERE id=? AND company_id=? AND status='approved' AND version=?)"
        );
        assert_eq!(
            guard_plan(GUARD_COMPLETED_ROUTING).unwrap().sql,
            "NOT EXISTS(SELECT 1 FROM manufacturing_specification_operations op WHERE op.specification_id=? )AND NOT EXISTS(SELECT 1 FROM manufacturing_operation_events e WHERE e.order_id=? AND e.operation_id=op.id))"
        );
        assert_eq!(
            guard_plan(GUARD_ROUTING_SEQUENCE).unwrap().sql,
            "NOT EXISTS(SELECT 1 FROM manufacturing_specification_operations op WHERE op.specification_id=? AND op.ordinal<? )AND NOT EXISTS(SELECT 1 FROM manufacturing_operation_events e WHERE e.order_id=? AND e.operation_id=op.id))"
        );
        assert_eq!(
            plan(RD_ATTACHMENT_ORDER_DESCRIPTOR).unwrap().sql,
            "SELECT company_id,branch_id branch_id,NULL::text department_id,version FROM manufacturing_orders WHERE id=? AND company_id=?"
        );
        assert_eq!(
            plan(RD_ATTACHMENT_SPECIFICATION_DESCRIPTOR).unwrap().sql,
            "SELECT company_id,NULL::text branch_id,NULL::text department_id,version FROM manufacturing_specifications WHERE id=? AND company_id=?"
        );
        assert_eq!(
            plan(RD_ATTACHMENT_ORDER_DESCRIPTOR_ALIASED).unwrap().sql,
            "SELECT company_id,branch_id AS branch_id,NULL AS department_id,version AS version FROM manufacturing_orders WHERE id=? AND company_id=?"
        );
        assert_eq!(
            plan(RD_PRODUCTION_MODULE_CURRENT).unwrap().sql,
            "SELECT (jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> jsonb_build_array(?::text)) allowed FROM assignments WHERE id=?"
        );
        assert_eq!(
            plan(RD_COMMAND_RECEIPT).unwrap().sql,
            "SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND record_id=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?"
        );
        assert_eq!(
            plan(RD_NATIVE_PRODUCTION_PROBE).unwrap().sql,
            "SELECT 1 FROM (SELECT id FROM manufacturing_specifications UNION ALL SELECT id FROM manufacturing_orders UNION ALL SELECT id FROM planning_scenarios UNION ALL SELECT id FROM planning_recommendations) native_production WHERE id=?"
        );
        assert_eq!(
            plan(RD_SCOPED_ORDER).unwrap().sql,
            "SELECT o.*,s.output_product_id,s.batch_quantity_milli,p.tracking_mode output_tracking_mode FROM manufacturing_orders o JOIN manufacturing_specifications s ON s.id=o.specification_id JOIN commerce_products p ON p.id=s.output_product_id WHERE o.id=? AND o.company_id=? AND (?::text IS NULL OR o.branch_id=?)"
        );
        assert_eq!(
            guard_plan(GUARD_ATTACHMENT_ORDER_VERSION).unwrap().sql,
            "EXISTS(SELECT 1 FROM manufacturing_orders WHERE id=? AND company_id=? AND version=?)"
        );
        assert_eq!(
            guard_plan(GUARD_ATTACHMENT_SPECIFICATION_VERSION)
                .unwrap()
                .sql,
            "EXISTS(SELECT 1 FROM manufacturing_specifications WHERE id=? AND company_id=? AND version=?)"
        );
    }

    #[test]
    fn attachment_image_plans_keep_the_rendered_image_statements() {
        let specification = plan(RD_ATTACHMENT_SPECIFICATION_IMAGE).unwrap();
        assert_eq!(specification.kind, "attachment-specification-image");
        assert_eq!(specification.sql.len(), 947);
        assert_eq!(specification.sql.matches('?').count(), 2);
        assert_eq!(specification.binds.len(), 2);
        assert_eq!(specification.binds[0], BindField::Id);
        assert_eq!(specification.binds[1], BindField::CompanyId);
        assert!(specification
            .sql
            .starts_with("SELECT record.image::text image FROM (SELECT specification.id,specification.company_id,"));
        assert!(specification.sql.ends_with(
            "FROM manufacturing_specifications specification) record WHERE record.id=? AND record.company_id=?"
        ));
        let scenario = plan(RD_ATTACHMENT_SCENARIO_IMAGE).unwrap();
        assert_eq!(scenario.kind, "attachment-scenario-image");
        assert_eq!(scenario.sql.len(), 2417);
        assert_eq!(scenario.sql.matches('?').count(), 2);
        assert_eq!(scenario.binds.len(), 2);
        assert_eq!(scenario.binds[0], BindField::Id);
        assert_eq!(scenario.binds[1], BindField::CompanyId);
        assert!(scenario.sql.starts_with(
            "SELECT jsonb_build_object('native',record.image,'specification',specification.image,"
        ));
        assert!(scenario.sql.ends_with(
            "AND warehouse.company_id=record.company_id WHERE record.id=? AND record.company_id=?"
        ));
        let order = plan(RD_ATTACHMENT_ORDER_IMAGE).unwrap();
        assert_eq!(order.kind, "attachment-order-image");
        assert_eq!(order.sql.len(), 4048);
        assert_eq!(order.sql.matches('?').count(), 2);
        assert_eq!(order.binds.len(), 2);
        assert_eq!(order.binds[0], BindField::Id);
        assert_eq!(order.binds[1], BindField::CompanyId);
        assert!(order
            .sql
            .starts_with("SELECT jsonb_build_object('order',to_jsonb(record),'specification',specification.image,"));
        assert!(order.sql.ends_with(
            "AND warehouse.company_id=record.company_id WHERE record.id=? AND record.company_id=?"
        ));
    }

    #[test]
    fn executive_cost_plans_keep_the_census_statements() {
        let cases: &[(&str, usize, usize)] = &[
            (RD_EXECUTIVE_COST_SEARCH, 1875, 7),
            (RD_EXECUTIVE_COST_SEARCH_QUERY, 2053, 11),
            (RD_EXECUTIVE_COST_SEARCH_CURSOR, 1904, 9),
            (RD_EXECUTIVE_COST_SEARCH_QUERY_CURSOR, 2082, 13),
            (RD_EXECUTIVE_COST_SEARCH_ENFORCED, 15265, 11),
            (RD_EXECUTIVE_COST_SEARCH_QUERY_ENFORCED, 15443, 15),
            (RD_EXECUTIVE_COST_SEARCH_CURSOR_ENFORCED, 15294, 13),
            (RD_EXECUTIVE_COST_SEARCH_QUERY_CURSOR_ENFORCED, 15472, 17),
            (RD_EXECUTIVE_COST_READ, 1886, 8),
            (RD_EXECUTIVE_COST_READ_ENFORCED, 15276, 12),
        ];
        for &(kind, len, binds) in cases {
            let entry = plan(kind).unwrap();
            assert_eq!(entry.sql.len(), len, "{kind}");
            assert_eq!(entry.binds.len(), binds, "{kind}");
            assert_eq!(entry.sql.matches('?').count(), binds, "{kind}");
            assert_eq!(entry.binds[0], BindField::CompanyId, "{kind}");
            assert_eq!(entry.binds[1], BindField::BranchId, "{kind}");
            assert_eq!(entry.binds[2], BindField::BranchId, "{kind}");
            assert_eq!(entry.binds[3], BindField::Currency, "{kind}");
            assert_eq!(entry.binds[4], BindField::FromMs, "{kind}");
            assert_eq!(entry.binds[5], BindField::ToMs, "{kind}");
            assert_eq!(entry.binds[binds - 1], BindField::Limit, "{kind}");
            assert!(
                entry.sql.starts_with(
                    "SELECT m.id,m.order_id,m.movement_kind,m.amount_minor::text amount_minor,"
                ),
                "{kind}"
            );
            assert!(
                entry
                    .sql
                    .ends_with("ORDER BY j.posted_at DESC,m.id DESC LIMIT ?"),
                "{kind}"
            );
        }
        let read = plan(RD_EXECUTIVE_COST_READ_ENFORCED).unwrap();
        assert_eq!(read.binds[6], BindField::RecordId);
        assert_eq!(read.binds[7], BindField::DepartmentId);
        assert_eq!(read.binds[8], BindField::AssignmentId);
        assert_eq!(read.binds[9], BindField::UserId);
        assert_eq!(read.binds[10], BindField::Role);
        let search = plan(RD_EXECUTIVE_COST_SEARCH_QUERY_CURSOR_ENFORCED).unwrap();
        assert_eq!(search.binds[6], BindField::Query);
        assert_eq!(search.binds[10], BindField::CursorPostedAt);
        assert_eq!(search.binds[11], BindField::CursorId);
        assert_eq!(search.binds[12], BindField::DepartmentId);
    }

    #[test]
    fn purchase_plans_keep_the_census_statements() {
        let cases: &[(&str, usize, usize)] = &[
            (RD_PURCHASE_ASSIGNMENT_READ, 677, 6),
            (RD_PURCHASE_ASSIGNMENT_WRITE, 678, 6),
            (RD_PURCHASE_ASSIGNMENT_REVIEW, 679, 6),
            (RD_PURCHASE_SOURCE_SPECIFICATION, 1046, 4),
            (RD_PURCHASE_SOURCE_SCENARIO, 2667, 4),
            (RD_PURCHASE_SOURCE_RECOMMENDATION, 2963, 4),
            (RD_PURCHASE_SOURCE_ORDER, 3501, 4),
            (RD_PURCHASE_SOURCE_RESOURCE, 296, 4),
            (RD_PURCHASE_SOURCE_ACCOUNTING, 327, 4),
            (RD_PURCHASE_APPROVED_SCENARIO, 2758, 2),
            (RD_PURCHASE_APPROVED_RECOMMENDATION, 3054, 2),
            (RD_PURCHASE_WORKSPACE_RECORDS, 10344, 3),
            (RD_ATTACHMENT_PURCHASE_RECORD, 10320, 3),
            (RD_ATTACHMENT_PURCHASE_ALLOWED_READ, 11301, 12),
            (RD_ATTACHMENT_PURCHASE_ALLOWED_WRITE, 11302, 12),
            (RD_PURCHASE_WORKSPACE_RECORD, 10277, 2),
        ];
        for &(kind, len, binds) in cases {
            let entry = plan(kind).unwrap();
            assert_eq!(entry.sql.len(), len, "{kind}");
            assert_eq!(entry.binds.len(), binds, "{kind}");
            assert_eq!(entry.sql.matches('?').count(), binds, "{kind}");
        }
        let read = plan(RD_PURCHASE_ASSIGNMENT_READ).unwrap();
        assert_eq!(read.binds[0], BindField::AssignmentId);
        assert_eq!(read.binds[3], BindField::CompanyId);
        assert_eq!(read.binds[5], BindField::DepartmentId);
        assert!(read.sql.contains("iam_role_allows(g.role,g.company_id,'records.read')"));
        let source = plan(RD_PURCHASE_SOURCE_ORDER).unwrap();
        assert_eq!(source.binds[0], BindField::Id);
        assert_eq!(source.binds[2], BindField::BranchId);
        assert_eq!(source.binds[3], BindField::BranchId);
        let approved = plan(RD_PURCHASE_APPROVED_SCENARIO).unwrap();
        assert_eq!(approved.binds.len(), 2);
        let workspace = plan(RD_PURCHASE_WORKSPACE_RECORDS).unwrap();
        assert_eq!(workspace.binds[0], BindField::CompanyId);
        assert_eq!(workspace.binds.len(), 3);
        let allowed = plan(RD_ATTACHMENT_PURCHASE_ALLOWED_READ).unwrap();
        assert_eq!(allowed.binds[0], BindField::DepartmentId);
        assert_eq!(allowed.binds[4], BindField::Witness);
        assert_eq!(allowed.binds[10], BindField::ModulesJson);
        assert_eq!(allowed.binds[11], BindField::AssignmentId);
        assert!(allowed.sql.contains("iam_role_allows(g.role,g.company_id,'records.read')"));
    }

    #[test]
    fn attachment_purchase_source_guard_keeps_the_census_statement() {
        let entry = guard_plan(GUARD_ATTACHMENT_PURCHASE_SOURCE).unwrap();
        assert_eq!(entry.sql.len(), 22578);
        assert_eq!(entry.binds.len(), 24);
        assert_eq!(entry.sql.matches('?').count(), 24);
        assert_eq!(entry.binds[0], BindField::DepartmentId);
        assert_eq!(entry.binds[4], BindField::Witness);
        assert_eq!(entry.binds[10], BindField::ModulesJson);
        assert_eq!(entry.binds[12], BindField::DepartmentId);
        assert_eq!(entry.binds[16], BindField::Witness);
        assert_eq!(entry.binds[22], BindField::ModulesJson);
        assert_eq!(entry.binds[23], BindField::AssignmentId);
        assert!(entry.sql.starts_with("EXISTS("));
        assert!(entry.sql.contains("iam_role_allows(g.role,g.company_id,'records.read')"));
        assert!(entry.sql.contains("iam_role_allows(g.role,g.company_id,'records.write')"));
    }

    #[test]
    fn five_file_plans_keep_the_census_statements() {
        let cases: &[(&str, usize, usize)] = &[
            (RD_POSTING_SETUP_ENTRY, 6623, 14),
            (RD_POSTING_SETUP_ENTRY_SCHEDULED, 7218, 14),
            (RD_METRIC_ORDERS_MONTH, 376, 5),
            (RD_METRIC_ORDERS_MONTH_ENFORCED, 13188, 9),
            (RD_METRIC_ORDERS_MONTH_SCRAP, 404, 5),
            (RD_METRIC_ORDERS_MONTH_SCRAP_ENFORCED, 13216, 9),
            (RD_METRIC_ORDERS_BRANCH, 541, 5),
            (RD_METRIC_ORDERS_BRANCH_ENFORCED, 13353, 9),
            (RD_METRIC_ORDERS_BRANCH_SCRAP, 569, 5),
            (RD_METRIC_ORDERS_BRANCH_SCRAP_ENFORCED, 13381, 9),
            (RD_METRIC_PRODUCTION_COST_MONTH, 1760, 6),
            (RD_METRIC_PRODUCTION_COST_MONTH_ENFORCED, 15150, 10),
            (RD_METRIC_PRODUCTION_COST_BRANCH, 1938, 6),
            (RD_METRIC_PRODUCTION_COST_BRANCH_ENFORCED, 15328, 10),
            (RD_METRIC_PRODUCTION_COST_PRODUCT, 1701, 6),
            (RD_METRIC_PRODUCTION_COST_PRODUCT_ENFORCED, 15091, 10),
            (RD_METRIC_PRODUCTION_COST_WAREHOUSE, 1701, 6),
            (RD_METRIC_PRODUCTION_COST_WAREHOUSE_ENFORCED, 15091, 10),
            (RD_METRIC_PRODUCTION_COST_TOTAL, 1715, 6),
            (RD_METRIC_PRODUCTION_COST_TOTAL_ENFORCED, 15105, 10),
        ];
        for &(kind, len, binds) in cases {
            let entry = plan(kind).unwrap();
            assert_eq!(entry.sql.len(), len, "{kind}");
            assert_eq!(entry.binds.len(), binds, "{kind}");
            assert_eq!(entry.sql.matches('?').count(), binds, "{kind}");
        }
        let posting = plan(RD_POSTING_SETUP_ENTRY).unwrap();
        assert_eq!(posting.binds[0], BindField::CompanyId);
        assert_eq!(posting.binds[4], BindField::Version);
        assert_eq!(posting.binds[13], BindField::Role);
        assert!(posting.sql.starts_with("WITH manufacturing_setup_clock AS MATERIALIZED"));
        assert!(plan(RD_POSTING_SETUP_ENTRY_SCHEDULED)
            .unwrap()
            .sql
            .contains("FROM company_feature_rollouts f WHERE f.company_id=manufacturing_setup_scope.company_id AND f.module_id='inventory'"));
        let orders = plan(RD_METRIC_ORDERS_MONTH).unwrap();
        assert_eq!(orders.binds[0], BindField::CompanyId);
        assert_eq!(orders.binds[4], BindField::ToMs);
        let orders_enf = plan(RD_METRIC_ORDERS_MONTH_ENFORCED).unwrap();
        assert_eq!(orders_enf.binds[0], BindField::DepartmentId);
        assert_eq!(orders_enf.binds[8], BindField::ToMs);
        let cost = plan(RD_METRIC_PRODUCTION_COST_MONTH).unwrap();
        assert_eq!(cost.binds[0], BindField::Currency);
        let cost_enf = plan(RD_METRIC_PRODUCTION_COST_MONTH_ENFORCED).unwrap();
        assert_eq!(cost_enf.binds[4], BindField::Currency);
        assert_eq!(cost_enf.binds[9], BindField::ToMs);
        assert!(plan(RD_PURCHASE_WORKSPACE_RECORD)
            .unwrap()
            .sql
            .starts_with("SELECT kind,module_id FROM ("));
    }

    #[test]
    fn package_and_attachment_actor_plans_keep_the_census_statements() {
        let cases: &[(&str, usize, usize)] = &[
            (RD_PACKAGE_OBLIGATIONS_FACTS, 5094, 2),
            (RD_ATTACHMENT_ACTOR_CURRENT_BASE, 1154, 19),
            (RD_ATTACHMENT_ACTOR_CURRENT_AUTHORITY, 1400, 25),
            (RD_ATTACHMENT_ACTOR_CURRENT_HR, 2233, 23),
            (RD_ATTACHMENT_ACTOR_CURRENT_AUTHORITY_HR, 2479, 29),
        ];
        for &(kind, len, binds) in cases {
            let entry = plan(kind).unwrap();
            assert_eq!(entry.sql.len(), len, "{kind}");
            assert_eq!(entry.binds.len(), binds, "{kind}");
            assert_eq!(entry.sql.matches('?').count(), binds, "{kind}");
        }
        let facts = plan(RD_PACKAGE_OBLIGATIONS_FACTS).unwrap();
        assert_eq!(facts.binds[0], BindField::CompanyId);
        assert_eq!(facts.binds[1], BindField::Full);
        assert!(facts.sql.starts_with("WITH scope AS(SELECT ?::text company_id,?::boolean full),"));
        let base = plan(RD_ATTACHMENT_ACTOR_CURRENT_BASE).unwrap();
        assert_eq!(base.binds[0], BindField::CompanyId);
        assert_eq!(base.binds[1], BindField::BranchId);
        assert_eq!(base.binds[3], BindField::AssignmentId);
        assert_eq!(base.binds[6], BindField::AssignmentVersion);
        assert_eq!(base.binds[8], BindField::RoleRevision);
        assert_eq!(base.binds[10], BindField::SessionId);
        assert_eq!(base.binds[13], BindField::IdentityVersion);
        assert_eq!(base.binds[17], BindField::EmergencyUntil);
        assert_eq!(base.binds[18], BindField::EmergencyUntil);
        let authority = plan(RD_ATTACHMENT_ACTOR_CURRENT_AUTHORITY).unwrap();
        assert_eq!(authority.binds[19], BindField::SessionId);
        assert_eq!(authority.binds[23], BindField::Revision);
        assert_eq!(authority.binds[24], BindField::AssignmentVersion);
        let hr = plan(RD_ATTACHMENT_ACTOR_CURRENT_HR).unwrap();
        assert_eq!(hr.binds[21], BindField::HrAppointmentVersion);
        assert_eq!(hr.binds[22], BindField::UserId);
    }

    #[test]
    fn posting_eng_template_keeps_one_slot_and_frozen_purchases() {
        let entry = plan(RD_POSTING_SETUP_ENTRY_ENG).unwrap();
        assert_eq!(entry.sql.len(), 6618);
        assert_eq!(entry.binds.len(), 14);
        assert_eq!(entry.sql.matches('?').count(), 14);
        assert_eq!(entry.sql.matches("__ENG_SCHEDULED__").count(), 1);
        assert!(entry.sql.starts_with("WITH manufacturing_setup_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT a.id FROM ("));
        assert!(entry.sql.contains("AND __ENG_SCHEDULED__\n AND (("));
        assert_eq!(entry.binds[0], BindField::CompanyId);
        assert_eq!(entry.binds[4], BindField::Version);
        assert_eq!(entry.binds[13], BindField::Role);
    }

    #[test]
    fn finance_journal_sources_plan_is_the_zero_bind_journal_sql() {
        let entry = plan(RD_FINANCE_JOURNAL_SOURCES).unwrap();
        assert_eq!(
            entry.sql,
            crate::adapters::finance_record_sources::JOURNAL_SQL
        );
        assert_eq!(entry.sql.len(), 2685);
        assert_eq!(entry.binds.len(), 0);
        assert_eq!(entry.sql.matches('?').count(), 0);
        assert!(entry
            .sql
            .starts_with("SELECT posting.company_id,posting.journal_id id FROM manufacturing_order_postings posting"));
        assert_eq!(entry.sql.matches("(SELECT sum(").count(), 3);
    }
}
