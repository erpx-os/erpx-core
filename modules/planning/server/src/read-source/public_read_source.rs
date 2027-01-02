//! Owner-local native read ports for the Planning SELECT tail
//! (`G4 / migrate.planning.read-source-port`).
//!
//! A plan carries the byte-exact SQL of a retained TypeScript read, its ordered
//! bind positions and the authority facts of the caller. This is a registry,
//! not a transport: no route is mounted here and no connection is opened. The
//! caller runs a bound plan on its own Holding transaction. Retired kinds are
//! executed by the owner-native lane-36 route and their TypeScript SQL is
//! deleted; the registry keeps their statement as the cutover oracle.
//!
//! Two retained readers are covered (W304 cutover; TS helpers deleted,
//! slices inlined in `adapters/scenarios.ts`, guards in `adapters/resources.rs`):
//!   - command-sources reads (16 SELECT tokens);
//!   - resources guards (7 SELECT tokens).
//!
//! The 23 tokens map to the 16 caller-unit plans: each executive projection
//! folds its lateral shortage SELECT into the one statement the caller
//! executes (registered in the tail), and the recommendation's runtime
//! eligibility branch is registered as two variants. The full closed registry
//! is 47 kinds (16 caller-unit + 30 tail + 1 write). The scenarios list was
//! the first plan cut over to the native owner route; its TypeScript SQL
//! helper is deleted.
//!
//! The two executive projections are assembled from owner fragments at call
//! time in TypeScript. They are registered as full statements for execution
//! and their constituent literals are registered in [`executive`] so the
//! compile-time source-parity test can bind each piece to its retained text.
//! The cross-owner join fragments stay inside the caller's transaction until
//! their own owner exposes a native subquery.
use erpx_platform_shared_server::public::BusinessError;

/// Operation id a future native owner-read transport will advertise.
pub const OWNER_READ_OPERATION: &str = "planning.read-source-port.v1";

pub const CATEGORY_COMMAND_SOURCES: &str = "planning.command-sources";
pub const CATEGORY_RESOURCES: &str = "planning.resources";

// -- command-sources reads (inlined in adapters/scenarios.ts, W304) ---------

pub const RD_SCENARIOS: &str = "command-sources.scenarios";
pub const RD_RECOMMENDATIONS: &str = "command-sources.recommendations";
pub const RD_RESOURCES: &str = "command-sources.resources";
pub const RD_CALENDAR: &str = "command-sources.calendar";
pub const RD_GUARD_ROUTING_RESOURCE: &str = "command-sources.guard-routing-resource";
pub const RD_GUARD_COMPARISON: &str = "command-sources.guard-comparison";
pub const RD_GUARD_UNRELEASED_SCENARIO: &str = "command-sources.guard-unreleased-scenario";
pub const RD_GUARD_INDEPENDENT_RECOMMENDATION: &str =
    "command-sources.guard-independent-recommendation";
pub const RD_GUARD_CAPACITY_RESERVATION: &str = "command-sources.guard-capacity-reservation";

// -- resources guards (native adapters/resources.rs, W304) -------------------

pub const RD_GUARD_RESOURCE_VERSION: &str = "resources.guard-resource-version";
pub const RD_GUARD_NO_ACTIVE_ALLOCATION: &str = "resources.guard-no-active-allocation";
pub const RD_GUARD_ACTIVE_RESOURCE_VERSION: &str = "resources.guard-active-resource-version";
pub const RD_GUARD_CALENDAR_VERSION: &str = "resources.guard-calendar-version";
pub const RD_GUARD_RELEASED_CAPACITY: &str = "resources.guard-released-capacity";
pub const RD_GUARD_ALLOCATED_RESOURCE_VERSION: &str =
    "resources.guard-allocated-resource-version";
pub const RD_GUARD_ALLOCATED_CALENDAR_VERSION: &str =
    "resources.guard-allocated-calendar-version";

// -- r3 fixed tail reads and version step ------------------------------------

pub const CATEGORY_ATTACHMENTS: &str = "planning.attachments";
pub const CATEGORY_CAPACITY: &str = "planning.capacity";
pub const CATEGORY_PACKAGES: &str = "planning.packages";

pub const RD_ATTACHMENT_SCENARIO_DESCRIPTOR: &str =
    "attachments.planning-scenario-descriptor";
pub const RD_ATTACHMENT_SCENARIO_OPERATIONAL: &str =
    "attachments.planning-scenario-operational";
pub const RD_CAPACITY_OPERATIONS: &str = "capacity.operations";
pub const RD_CAPACITY_CALENDAR: &str = "capacity.calendar";
pub const RD_CAPACITY_ALLOCATED_MINUTES: &str = "capacity.allocated-minutes";
pub const RD_PACKAGE_OBLIGATIONS: &str = "package.obligations";
/// Bindless snapshot source fragments retained in TS as
/// `attachment-read-sources.ts` (image rows) and `purchase-sources.ts`
/// (witness rows): the registered statement is their `planningSourceRows`
/// expansion, embedded by callers as a subquery.
pub const CATEGORY_PURCHASES: &str = "planning.purchases";
pub const RD_ATTACHMENT_SCENARIO_SOURCE: &str = "attachments.planning-scenario-source-rows";
pub const RD_ATTACHMENT_RECOMMENDATION_SOURCE: &str =
    "attachments.planning-recommendation-source-rows";
pub const RD_PURCHASE_SCENARIO_SOURCE: &str = "purchases.planning-scenario-rows";
pub const RD_PURCHASE_RECOMMENDATION_SOURCE: &str = "purchases.planning-recommendation-rows";
pub const RD_PURCHASE_RESOURCE_SOURCE: &str = "purchases.planning-resource-rows";
pub const WR_ATTACHMENT_SCENARIO_VERSION_STEP: &str =
    "attachments.planning-scenario-version-step";
/// Atomic version guard for `planning_scenario` attachment binds. The TS
/// allow-list in `native-planning-read.ts` already admits this kind; without
/// a registry entry the owner plan route rejects it, so the retired guard
/// statement is registered here byte-exactly like its version step sibling.
pub const RD_GUARD_ATTACHMENT_SCENARIO_VERSION: &str =
    "attachments.planning-scenario-version-guard";
pub const CATEGORY_EXECUTIVE_METRICS: &str = "planning.executive-metrics";

pub const RD_EXEC_METRIC_SHORTAGE_OPEN_MONTH: &str = "executive-metrics.planning-shortage-scenarios.open.month";
pub const RD_EXEC_METRIC_SHORTAGE_OPEN_STATUS: &str = "executive-metrics.planning-shortage-scenarios.open.status";
pub const RD_EXEC_METRIC_SHORTAGE_OPEN_BRANCH: &str = "executive-metrics.planning-shortage-scenarios.open.branch";
pub const RD_EXEC_METRIC_PROPOSED_RECOMMENDATIONS_OPEN_MONTH: &str = "executive-metrics.proposed-planning-recommendations.open.month";
pub const RD_EXEC_METRIC_PROPOSED_RECOMMENDATIONS_OPEN_STATUS: &str = "executive-metrics.proposed-planning-recommendations.open.status";
pub const RD_EXEC_METRIC_PROPOSED_RECOMMENDATIONS_OPEN_BRANCH: &str = "executive-metrics.proposed-planning-recommendations.open.branch";
pub const RD_EXEC_METRIC_CAPACITY_FEASIBLE_RECOMMENDATIONS_OPEN_MONTH: &str = "executive-metrics.capacity-feasible-recommendations.open.month";
pub const RD_EXEC_METRIC_CAPACITY_FEASIBLE_RECOMMENDATIONS_OPEN_STATUS: &str = "executive-metrics.capacity-feasible-recommendations.open.status";
pub const RD_EXEC_METRIC_CAPACITY_FEASIBLE_RECOMMENDATIONS_OPEN_BRANCH: &str = "executive-metrics.capacity-feasible-recommendations.open.branch";
pub const RD_EXEC_METRIC_SHORTAGE_ENFORCED_MONTH: &str = "executive-metrics.planning-shortage-scenarios.enforced.month";
pub const RD_EXEC_METRIC_SHORTAGE_ENFORCED_STATUS: &str = "executive-metrics.planning-shortage-scenarios.enforced.status";
pub const RD_EXEC_METRIC_SHORTAGE_ENFORCED_BRANCH: &str = "executive-metrics.planning-shortage-scenarios.enforced.branch";
pub const RD_EXEC_METRIC_PROPOSED_RECOMMENDATIONS_ENFORCED_MONTH: &str = "executive-metrics.proposed-planning-recommendations.enforced.month";
pub const RD_EXEC_METRIC_PROPOSED_RECOMMENDATIONS_ENFORCED_STATUS: &str = "executive-metrics.proposed-planning-recommendations.enforced.status";
pub const RD_EXEC_METRIC_PROPOSED_RECOMMENDATIONS_ENFORCED_BRANCH: &str = "executive-metrics.proposed-planning-recommendations.enforced.branch";
pub const RD_EXEC_METRIC_CAPACITY_FEASIBLE_RECOMMENDATIONS_ENFORCED_MONTH: &str = "executive-metrics.capacity-feasible-recommendations.enforced.month";
pub const RD_EXEC_METRIC_CAPACITY_FEASIBLE_RECOMMENDATIONS_ENFORCED_STATUS: &str = "executive-metrics.capacity-feasible-recommendations.enforced.status";
pub const RD_EXEC_METRIC_CAPACITY_FEASIBLE_RECOMMENDATIONS_ENFORCED_BRANCH: &str = "executive-metrics.capacity-feasible-recommendations.enforced.branch";

/// A bind position in a planned statement, in wire order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BindField {
    /// Record id (`scenario`/`recommendation` caller id).
    RecordId,
    CompanyId,
    /// Optional: a `None` scope binds SQL NULL and keeps the unscoped predicate.
    BranchId,
    SpecificationId,
    ResourceId,
    WorkDate,
    From,
    To,
    Version,
    UserId,
    Minutes,
    AvailableMinutes,
    /// Boolean package selector (`manufacturing` full-obligation scope).
    Full,
    /// Caller clock for an optimistic version step.
    Now,
    /// Actor department scope (`?::text department_id` metric source bind).
    DepartmentId,
    /// Actor assignment id (purchased-metric source bind).
    AssignmentId,
    /// Actor role (purchased-metric source bind).
    Role,
}

/// Fields a kind needs from its caller before its plan can be bound.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ScopeRequirement {
    pub record: bool,
    pub company: bool,
    pub branch: bool,
    pub specification: bool,
    pub resource: bool,
    pub work_date: bool,
    pub from: bool,
    pub to: bool,
    pub version: bool,
    pub user: bool,
    pub minutes: bool,
    pub available_minutes: bool,
    pub full: bool,
    pub now: bool,
    pub department: bool,
    pub assignment: bool,
    pub role: bool,
}

/// One caller-unit read plan: exact SQL, ordered binds and the retained
/// authority facts that must survive a later cutover.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReadPlan {
    pub kind: &'static str,
    pub category: &'static str,
    pub caller: &'static str,
    pub sql: &'static str,
    pub binds: &'static [BindField],
    pub scope: ScopeRequirement,
    /// Authority the retained caller already enforces. A cutover must not drop it.
    pub authority: &'static str,
    /// Cross-owner fragments still inlined in the SQL. They stay inside the
    /// caller's transaction until their owner exposes a native subquery.
    pub cross_owner: &'static [&'static str],
}

/// A literal owned by another owner or assembled by the retained caller. Not
/// bindable on its own; registered so the exact text stays auditable.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReadFragment {
    pub name: &'static str,
    pub sql: &'static str,
    /// The `${...}` interpolation in the TypeScript read source.
    pub token: &'static str,
    /// Owner of the literal.
    pub source: &'static str,
}

impl ScopeRequirement {
    const fn of(fields: &[BindField]) -> Self {
        let mut scope = Self {
            record: false,
            company: false,
            branch: false,
            specification: false,
            resource: false,
            work_date: false,
            from: false,
            to: false,
            version: false,
            user: false,
            minutes: false,
            available_minutes: false,
            full: false,
            now: false,
            department: false,
            assignment: false,
            role: false,
        };
        let mut index = 0;
        while index < fields.len() {
            match fields[index] {
                BindField::RecordId => scope.record = true,
                BindField::CompanyId => scope.company = true,
                BindField::BranchId => scope.branch = true,
                BindField::SpecificationId => scope.specification = true,
                BindField::ResourceId => scope.resource = true,
                BindField::WorkDate => scope.work_date = true,
                BindField::From => scope.from = true,
                BindField::To => scope.to = true,
                BindField::Version => scope.version = true,
                BindField::UserId => scope.user = true,
                BindField::Minutes => scope.minutes = true,
                BindField::AvailableMinutes => scope.available_minutes = true,
                BindField::Full => scope.full = true,
                BindField::Now => scope.now = true,
                BindField::DepartmentId => scope.department = true,
                BindField::AssignmentId => scope.assignment = true,
                BindField::Role => scope.role = true,
            }
            index += 1;
        }
        scope
    }
}

const READ: &str = "records.read + planning module; company_id=actor; optional (branch IS NULL OR branch_id=branch); caller serializable Holding transaction";
const RESOURCE_WRITE_READ: &str = "records.read + records.write + records.review + planning module; company_id=actor; optional branch scope; caller serializable Holding transaction with native owner-write flush";

// -- cross-owner fragments, inlined verbatim ---------------------------------

const MFG_SCENARIO_SPEC: &str = "JOIN manufacturing_specifications s ON s.id=p.specification_id";
const MFG_EXECUTIVE_SPEC: &str =
    "LEFT JOIN manufacturing_specifications spec ON spec.id=s.specification_id AND spec.company_id=s.company_id";
const COM_EXECUTIVE_OUTPUT: &str =
    "LEFT JOIN commerce_products output ON output.id=spec.output_product_id AND output.company_id=s.company_id";
const COM_EXECUTIVE_WAREHOUSE: &str =
    "LEFT JOIN commerce_warehouses w ON w.id=s.warehouse_id AND w.company_id=s.company_id";
const ORG_EXECUTIVE_BRANCH: &str =
    "LEFT JOIN organization_nodes branch ON branch.id=s.branch_id AND branch.company_id=s.company_id";
const COM_EXECUTIVE_SHORTAGE_PRODUCT: &str =
    "LEFT JOIN commerce_products p ON p.id=entry.value->>'productId' AND p.company_id=s.company_id";

pub const FRAGMENTS: &[ReadFragment] = &[
    ReadFragment {
        name: "scenarioSpecification",
        sql: MFG_SCENARIO_SPEC,
        token: "${productionmanufacturingProjection.scenarioSpecification}",
        source: "server-manufacturing/production-read-projections",
    },
    ReadFragment {
        name: "executiveSpecification",
        sql: MFG_EXECUTIVE_SPEC,
        token: "${productionmanufacturingProjection.executiveSpecification}",
        source: "server-manufacturing/production-read-projections",
    },
    ReadFragment {
        name: "executiveOutput",
        sql: COM_EXECUTIVE_OUTPUT,
        token: "${productioncommerceProjection.executiveOutput}",
        source: "server-commerce/production-read-projections",
    },
    ReadFragment {
        name: "executiveWarehouse",
        sql: COM_EXECUTIVE_WAREHOUSE,
        token: "${productioncommerceProjection.executiveWarehouse}",
        source: "server-commerce/production-read-projections",
    },
    ReadFragment {
        name: "executiveBranch",
        sql: ORG_EXECUTIVE_BRANCH,
        token: "${productionorganizationProjection.executiveBranch}",
        source: "server-organization/production-read-projections",
    },
    ReadFragment {
        name: "executiveShortageProduct",
        sql: COM_EXECUTIVE_SHORTAGE_PRODUCT,
        token: "${productioncommerceProjection.executiveShortageProduct}",
        source: "server-commerce/production-read-projections",
    },
    ReadFragment {
        name: "routingOperations",
        sql: "manufacturing_specification_operations o",
        token: "${productionmanufacturingProjection.routingOperations}",
        source: "server-manufacturing/production-read-projections",
    },
];

/// Literals the retained caller assembles into the executive projection. The
/// `*_SOURCE` pieces are contiguous in the TypeScript read and are checked
/// against it at compile time; the full SQL constants are those pieces with
/// the cross-owner fragments inlined exactly as the caller executes them.
macro_rules! source_joins_sql {
    () => {
        concat!(
            "LEFT JOIN manufacturing_specifications spec ON spec.id=s.specification_id AND spec.company_id=s.company_id ",
            "LEFT JOIN commerce_products output ON output.id=spec.output_product_id AND output.company_id=s.company_id ",
            "LEFT JOIN commerce_warehouses w ON w.id=s.warehouse_id AND w.company_id=s.company_id ",
            "LEFT JOIN organization_nodes branch ON branch.id=s.branch_id AND branch.company_id=s.company_id ",
            "LEFT JOIN planning_recommendations r ON r.scenario_id=s.id"
        )
    };
}

macro_rules! projection_sql {
    () => {
        concat!(
            "SELECT s.id scenario_id,s.company_id,s.branch_id,branch.display_name branch_name,",
            "s.warehouse_id,w.name warehouse_name,s.specification_id,spec.name specification_name,",
            "spec.output_product_id,output.name output_product_name,s.specification_version,",
            "s.demand_quantity_milli::text demand_quantity_milli,s.due_date,s.capacity_minutes::text capacity_minutes,",
            "s.status scenario_status,s.version scenario_version,s.created_at scenario_created_at,s.updated_at scenario_updated_at,",
            "r.id recommendation_id,r.status recommendation_status,r.recommended_quantity_milli::text recommended_quantity_milli,",
            "r.required_minutes::text required_minutes,r.feasible_date,r.version recommendation_version,",
            "r.scenario_version,r.created_at recommendation_created_at,r.updated_at recommendation_updated_at,",
            "COALESCE(shortage.shortage_count,'0') shortage_count,COALESCE(shortage.shortage_items_json,'[]') shortage_items_json",
            " FROM planning_scenarios s ",
            source_joins_sql!()
        )
    };
}

macro_rules! shortage_projection_sql {
    () => {
        concat!(
            "LEFT JOIN LATERAL (",
            "SELECT COALESCE(jsonb_agg(jsonb_build_object(",
            "'product_name',COALESCE(p.name,'Unknown product'),",
            "'required_milli',(entry.value->>'requiredMilli')::numeric::text,",
            "'available_milli',(entry.value->>'availableMilli')::numeric::text,",
            "'shortage_milli',(entry.value->>'shortageMilli')::numeric::text",
            ") ORDER BY COALESCE(p.name,entry.value->>'productId')) FILTER (WHERE (entry.value->>'shortageMilli')::numeric>0),'[]'::jsonb)::text shortage_items_json,",
            "count(*) FILTER (WHERE (entry.value->>'shortageMilli')::numeric>0)::text shortage_count ",
            "FROM jsonb_array_elements(COALESCE(s.shortages_json::jsonb,'[]'::jsonb)) AS entry(value) ",
            "LEFT JOIN commerce_products p ON p.id=entry.value->>'productId' AND p.company_id=s.company_id",
            ") shortage ON TRUE"
        )
    };
}

macro_rules! executive_sql {
    ($where:ident) => {
        concat!(
            projection_sql!(),
            " ",
            shortage_projection_sql!(),
            " ",
            $where!()
        )
    };
}

pub mod executive {
    macro_rules! where_shortage_sql {
        () => {
            concat!(
                "WHERE s.id=? AND s.company_id=? AND (?::text IS NULL OR s.branch_id=?)",
                " AND s.due_date BETWEEN ? AND ?",
                " AND jsonb_path_exists(COALESCE(s.shortages_json::jsonb,'[]'::jsonb),'$[*] ? (@.shortageMilli > 0)') LIMIT 1"
            )
        };
    }

    macro_rules! where_proposed_sql {
        () => {
            concat!(
                "WHERE r.id=? AND s.company_id=? AND (?::text IS NULL OR s.branch_id=?)",
                " AND r.feasible_date BETWEEN ? AND ? AND r.status='proposed' LIMIT 1"
            )
        };
    }

    macro_rules! where_capacity_sql {
        () => {
            concat!(
                "WHERE r.id=? AND s.company_id=? AND (?::text IS NULL OR s.branch_id=?)",
                " AND r.feasible_date BETWEEN ? AND ?",
                " AND r.status IN ('proposed','approved') AND r.required_minutes<=s.capacity_minutes LIMIT 1"
            )
        };
    }

    pub const BRANCH_SCOPE: &str = "(?::text IS NULL OR s.branch_id=?)";

    /// Contiguous TypeScript literal for the assembled projection template.
    pub const PROJECTION_SOURCE: &str = concat!(
        "SELECT s.id scenario_id,s.company_id,s.branch_id,branch.display_name branch_name,",
        "s.warehouse_id,w.name warehouse_name,s.specification_id,spec.name specification_name,",
        "spec.output_product_id,output.name output_product_name,s.specification_version,",
        "s.demand_quantity_milli::text demand_quantity_milli,s.due_date,s.capacity_minutes::text capacity_minutes,",
        "s.status scenario_status,s.version scenario_version,s.created_at scenario_created_at,s.updated_at scenario_updated_at,",
        "r.id recommendation_id,r.status recommendation_status,r.recommended_quantity_milli::text recommended_quantity_milli,",
        "r.required_minutes::text required_minutes,r.feasible_date,r.version recommendation_version,",
        "r.scenario_version,r.created_at recommendation_created_at,r.updated_at recommendation_updated_at,",
        "COALESCE(shortage.shortage_count,'0') shortage_count,COALESCE(shortage.shortage_items_json,'[]') shortage_items_json",
        " FROM planning_scenarios s ${sourceJoins} ${shortageProjection}"
    );

    /// Contiguous TypeScript literal for the assembled shortage projection.
    pub const SHORTAGE_SOURCE: &str = concat!(
        "LEFT JOIN LATERAL (",
        "SELECT COALESCE(jsonb_agg(jsonb_build_object(",
        "'product_name',COALESCE(p.name,'Unknown product'),",
        "'required_milli',(entry.value->>'requiredMilli')::numeric::text,",
        "'available_milli',(entry.value->>'availableMilli')::numeric::text,",
        "'shortage_milli',(entry.value->>'shortageMilli')::numeric::text",
        ") ORDER BY COALESCE(p.name,entry.value->>'productId')) FILTER (WHERE (entry.value->>'shortageMilli')::numeric>0),'[]'::jsonb)::text shortage_items_json,",
        "count(*) FILTER (WHERE (entry.value->>'shortageMilli')::numeric>0)::text shortage_count",
        "FROM jsonb_array_elements(COALESCE(s.shortages_json::jsonb,'[]'::jsonb)) AS entry(value)",
        "${productioncommerceProjection.executiveShortageProduct}",
        ") shortage ON TRUE"
    );

    pub const SOURCE_JOINS: &str = source_joins_sql!();
    pub const SHORTAGE_SQL: &str = shortage_projection_sql!();
    pub const PROJECTION_SQL: &str = projection_sql!();
    pub const WHERE_SHORTAGE: &str = where_shortage_sql!();
    pub const WHERE_PROPOSED: &str = where_proposed_sql!();
    pub const WHERE_CAPACITY: &str = where_capacity_sql!();

    pub const SHORTAGE_EXEC_SQL: &str = executive_sql!(where_shortage_sql);
    pub const PROPOSED_EXEC_SQL: &str = executive_sql!(where_proposed_sql);
    pub const CAPACITY_EXEC_SQL: &str = executive_sql!(where_capacity_sql);

    /// The retained statement pieces, each contiguous in the TypeScript source.
    /// The projection and lateral heads are assembled by `planningSelectFrom`,
    /// so the authority is its two arguments (columns and FROM tail), not the
    /// concatenated statement with the builder-supplied `SELECT`/`FROM`.
    pub fn source_chunks(where_clause: &str) -> Vec<String> {
        let where_source = where_clause
            .replace(BRANCH_SCOPE, "${branchScope}")
            .replace(
                "r.status IN ('proposed','approved') AND r.required_minutes<=s.capacity_minutes",
                "${eligibility}",
            )
            .replace("r.status='proposed'", "${eligibility}");
        let projection = PROJECTION_SOURCE
            .strip_prefix("SELECT ")
            .and_then(|value| value.split_once(" FROM "))
            .expect("projection source has a SELECT head and FROM tail");
        let shortage = SHORTAGE_SOURCE
            .strip_prefix("LEFT JOIN LATERAL (SELECT ")
            .and_then(|value| value.strip_suffix(") shortage ON TRUE"))
            .and_then(|value| value.split_once("FROM "))
            .expect("shortage source has a SELECT head and FROM tail");
        vec![
            super::norm(projection.0),
            super::norm(projection.1),
            super::norm(shortage.0),
            super::norm(shortage.1),
            super::norm(&where_source),
        ]
    }
}

// -- exact retained statements ----------------------------------------------

const SQL_SCENARIOS: &str = concat!(
    "SELECT p.*,s.name specification_name FROM planning_scenarios p ",
    "JOIN manufacturing_specifications s ON s.id=p.specification_id ",
    "WHERE p.company_id=? AND (?::text IS NULL OR p.branch_id=?) ORDER BY p.updated_at DESC"
);
const SQL_RECOMMENDATIONS: &str = concat!(
    "SELECT r.*,s.company_id,s.branch_id FROM planning_recommendations r ",
    "JOIN planning_scenarios s ON s.id=r.scenario_id ",
    "WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?) ORDER BY r.updated_at DESC"
);
const SQL_RESOURCES: &str =
    "SELECT * FROM production_resources WHERE company_id=? AND (?::text IS NULL OR branch_id=?) ORDER BY name";
const SQL_CALENDAR: &str = concat!(
    "SELECT c.* FROM production_resource_calendar c JOIN production_resources r ON r.id=c.resource_id ",
    "WHERE r.company_id=? AND (?::text IS NULL OR r.branch_id=?) ORDER BY c.work_date DESC LIMIT 500"
);
const SQL_GUARD_ROUTING_RESOURCE: &str = concat!(
    "EXISTS(SELECT 1 FROM production_resources WHERE id=? AND company_id=? ",
    "AND status='active' AND (?::text IS NULL OR branch_id=?))"
);
const SQL_GUARD_COMPARISON: &str = concat!(
    "EXISTS(SELECT 1 FROM planning_scenarios WHERE id=? AND company_id=? ",
    "AND branch_id=? AND specification_id=? AND version=?)"
);
const SQL_GUARD_UNRELEASED_SCENARIO: &str = concat!(
    "EXISTS(SELECT 1 FROM planning_scenarios WHERE id=? AND company_id=? ",
    "AND version=? AND status='calculated')"
);
const SQL_GUARD_INDEPENDENT_RECOMMENDATION: &str = concat!(
    "EXISTS(SELECT 1 FROM planning_recommendations WHERE id=? AND version=? ",
    "AND status='proposed' AND created_by<>?)"
);
const SQL_GUARD_CAPACITY_RESERVATION: &str = concat!(
    "COALESCE((SELECT sum(minutes) FROM planning_resource_allocations ",
    "WHERE resource_id=? AND work_date=? AND released_at IS NULL),0)+?<=?"
);

const SQL_GUARD_RESOURCE_VERSION: &str = concat!(
    "EXISTS(SELECT 1 FROM production_resources WHERE id=? AND company_id=? ",
    "AND branch_id=? AND version=?)"
);
const SQL_GUARD_NO_ACTIVE_ALLOCATION: &str =
    "NOT EXISTS(SELECT 1 FROM planning_resource_allocations WHERE resource_id=? AND released_at IS NULL)";
const SQL_GUARD_ACTIVE_RESOURCE_VERSION: &str = concat!(
    "EXISTS(SELECT 1 FROM production_resources WHERE id=? AND company_id=? ",
    "AND status='active' AND version=? AND (?::text IS NULL OR branch_id=?))"
);
const SQL_GUARD_CALENDAR_VERSION: &str = concat!(
    "COALESCE((SELECT version FROM production_resource_calendar WHERE resource_id=? ",
    "AND work_date=?),0)=?"
);
const SQL_GUARD_RELEASED_CAPACITY: &str = concat!(
    "COALESCE((SELECT sum(minutes) FROM planning_resource_allocations ",
    "WHERE resource_id=? AND work_date=? AND released_at IS NULL),0)<=?"
);
const SQL_GUARD_ALLOCATED_RESOURCE_VERSION: &str = concat!(
    "EXISTS(SELECT 1 FROM production_resources WHERE id=? AND company_id=? ",
    "AND version=? AND status='active')"
);
const SQL_GUARD_ALLOCATED_CALENDAR_VERSION: &str = SQL_GUARD_CALENDAR_VERSION;

// -- r3 fixed tail statements ------------------------------------------------

const SQL_ATTACHMENT_SCENARIO_DESCRIPTOR: &str = concat!(
    "SELECT company_id,branch_id AS branch_id,NULL AS department_id,version AS version ",
    "FROM planning_scenarios WHERE id=? AND company_id=?"
);
const SQL_ATTACHMENT_SCENARIO_OPERATIONAL: &str = concat!(
    "SELECT company_id,branch_id branch_id,NULL::text department_id,version ",
    "FROM planning_scenarios WHERE id=? AND company_id=?"
);
const SQL_CAPACITY_OPERATIONS: &str = concat!(
    "SELECT o.*,r.version resource_version,r.status,r.daily_minutes,r.work_weekdays_json,r.branch_id ",
    "FROM manufacturing_specification_operations o ",
    "JOIN production_resources r ON r.id=o.resource_id ",
    "WHERE o.specification_id=? AND r.company_id=? ORDER BY o.ordinal"
);
const SQL_CAPACITY_CALENDAR: &str = concat!(
    "SELECT available_minutes,version FROM production_resource_calendar ",
    "WHERE resource_id=? AND work_date=?"
);
const SQL_CAPACITY_ALLOCATED_MINUTES: &str = concat!(
    "SELECT COALESCE(sum(minutes),0) minutes FROM planning_resource_allocations ",
    "WHERE resource_id=? AND work_date=? AND released_at IS NULL"
);
const SQL_PACKAGE_OBLIGATIONS: &str = concat!(
    "WITH scope AS(SELECT ?::text company_id,?::boolean full),scenarios AS MATERIALIZED(SELECT s.*,valid.id IS NOT NULL source_valid FROM planning_scenarios s LEFT JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n",
    " (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n",
    " jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n",
    " FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n",
    " AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n",
    " AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n",
    " WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) valid ON valid.id=s.id AND valid.company_id=s.company_id,scope WHERE s.company_id=scope.company_id AND (scope.full OR COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison') OR valid.id IS NULL))\n",
    " SELECT 'scenario' kind,s.id,to_jsonb(s)::text fact FROM scenarios s WHERE s.status NOT IN ('released','cancelled') OR NOT s.source_valid\n",
    " UNION ALL SELECT 'recommendation',r.id,to_jsonb(r)::text FROM planning_recommendations r JOIN scenarios s ON s.id=r.scenario_id WHERE r.status NOT IN ('approved','rejected')\n",
    " UNION ALL SELECT 'capacity',a.id,to_jsonb(a)::text FROM planning_resource_allocations a JOIN scenarios s ON s.id=a.scenario_id WHERE a.released_at IS NULL\n",
    " ORDER BY kind,id",
);
const SQL_WRITE_ATTACHMENT_SCENARIO_VERSION_STEP: &str = concat!(
    "UPDATE planning_scenarios SET version=version+1,updated_at=? ",
    "WHERE id=? AND company_id=? AND version=?"
);
const SQL_GUARD_ATTACHMENT_SCENARIO_VERSION: &str =
    "EXISTS(SELECT 1 FROM planning_scenarios WHERE id=? AND company_id=? AND version=?)";
const SQL_ATTACHMENT_SCENARIO_SOURCE: &str = concat!(
    "SELECT scenario.id,scenario.company_id,scenario.specification_id,scenario.warehouse_id,\n",
    " jsonb_build_object('scenario',to_jsonb(scenario),\n",
    " 'comparison',(SELECT to_jsonb(comparison) FROM planning_scenarios comparison WHERE comparison.id=CASE WHEN scenario.context_json IS JSON OBJECT THEN scenario.context_json::jsonb->>'comparisonScenarioId' END AND comparison.company_id=scenario.company_id),\n",
    " 'recommendation',(SELECT to_jsonb(recommendation) FROM planning_recommendations recommendation WHERE recommendation.scenario_id=scenario.id),\n",
    " 'resources',(SELECT jsonb_agg(jsonb_build_object('allocation',to_jsonb(allocation),'resource',to_jsonb(resource),\n",
    " 'calendar',(SELECT jsonb_agg(to_jsonb(calendar) ORDER BY calendar.work_date) FROM production_resource_calendar calendar WHERE calendar.resource_id=resource.id)) ORDER BY allocation.id)\n",
    " FROM planning_resource_allocations allocation LEFT JOIN production_resources resource ON resource.id=allocation.resource_id AND resource.company_id=scenario.company_id WHERE allocation.scenario_id=scenario.id)) image\n",
    " FROM planning_scenarios scenario",
);
const SQL_ATTACHMENT_RECOMMENDATION_SOURCE: &str = concat!(
    "SELECT recommendation.id,recommendation.scenario_id,scenario.company_id,\n",
    " jsonb_build_object('recommendation',to_jsonb(recommendation),'scenario',scenario.image) image\n",
    " FROM planning_recommendations recommendation LEFT JOIN (SELECT scenario.id,scenario.company_id,scenario.specification_id,scenario.warehouse_id,\n",
    " jsonb_build_object('scenario',to_jsonb(scenario),\n",
    " 'comparison',(SELECT to_jsonb(comparison) FROM planning_scenarios comparison WHERE comparison.id=CASE WHEN scenario.context_json IS JSON OBJECT THEN scenario.context_json::jsonb->>'comparisonScenarioId' END AND comparison.company_id=scenario.company_id),\n",
    " 'recommendation',(SELECT to_jsonb(recommendation) FROM planning_recommendations recommendation WHERE recommendation.scenario_id=scenario.id),\n",
    " 'resources',(SELECT jsonb_agg(jsonb_build_object('allocation',to_jsonb(allocation),'resource',to_jsonb(resource),\n",
    " 'calendar',(SELECT jsonb_agg(to_jsonb(calendar) ORDER BY calendar.work_date) FROM production_resource_calendar calendar WHERE calendar.resource_id=resource.id)) ORDER BY allocation.id)\n",
    " FROM planning_resource_allocations allocation LEFT JOIN production_resources resource ON resource.id=allocation.resource_id AND resource.company_id=scenario.company_id WHERE allocation.scenario_id=scenario.id)) image\n",
    " FROM planning_scenarios scenario) scenario ON scenario.id=recommendation.scenario_id",
);
const SQL_PURCHASE_SCENARIO_SOURCE: &str = concat!(
    "SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n",
    " (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n",
    " jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n",
    " FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n",
    " AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n",
    " AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n",
    " WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL",
);
const SQL_PURCHASE_RECOMMENDATION_SOURCE: &str = concat!(
    "SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n",
    " jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n",
    " FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n",
    " (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n",
    " jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n",
    " FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n",
    " AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n",
    " AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n",
    " WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id",
);
const SQL_PURCHASE_RESOURCE_SOURCE: &str = "SELECT id,company_id,branch_id,false advanced,jsonb_build_array(id,company_id,branch_id,created_by,created_at) witness FROM production_resources";

const SQL_EXEC_METRIC_SHORTAGE_OPEN_MONTH: &str = concat!(
    "SELECT substring(s.due_date,1,7) label,count(*)::text value FROM planning_scenarios s JOIN",
    " (SELECT id FROM planning_scenarios) purchased_production ON purchased_production.id=s.id ",
    "WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND s.due_date BETWEEN ? AND ?",
    " AND jsonb_path_exists(COALESCE(s.shortages_json::jsonb,'[]'::jsonb),'$[*] ? (@.shortageMi",
    "lli > 0)') GROUP BY 1 ORDER BY 1",
);
const SQL_EXEC_METRIC_SHORTAGE_OPEN_STATUS: &str = concat!(
    "SELECT s.status label,count(*)::text value FROM planning_scenarios s JOIN (SELECT id FROM ",
    "planning_scenarios) purchased_production ON purchased_production.id=s.id WHERE s.company_i",
    "d=? AND (?::text IS NULL OR s.branch_id=?) AND s.due_date BETWEEN ? AND ? AND jsonb_path_e",
    "xists(COALESCE(s.shortages_json::jsonb,'[]'::jsonb),'$[*] ? (@.shortageMilli > 0)') GROUP ",
    "BY 1 ORDER BY 1",
);
const SQL_EXEC_METRIC_SHORTAGE_OPEN_BRANCH: &str = concat!(
    "SELECT COALESCE((SELECT n.display_name FROM (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"par",
    "ent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) n ",
    "WHERE n.id=s.branch_id AND n.company_id=s.company_id),'Branch') label,count(*)::text value",
    " FROM planning_scenarios s JOIN (SELECT id FROM planning_scenarios) purchased_production O",
    "N purchased_production.id=s.id WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?)",
    " AND s.due_date BETWEEN ? AND ? AND jsonb_path_exists(COALESCE(s.shortages_json::jsonb,'[]",
    "'::jsonb),'$[*] ? (@.shortageMilli > 0)') GROUP BY 1 ORDER BY 1",
);
const SQL_EXEC_METRIC_PROPOSED_RECOMMENDATIONS_OPEN_MONTH: &str = concat!(
    "SELECT substring(r.feasible_date,1,7) label,count(*)::text value FROM planning_recommendat",
    "ions r JOIN planning_scenarios s ON s.id=r.scenario_id JOIN (SELECT id FROM planning_scena",
    "rios) purchased_production ON purchased_production.id=s.id WHERE s.company_id=? AND (?::te",
    "xt IS NULL OR s.branch_id=?) AND r.status='proposed' AND r.feasible_date BETWEEN ? AND ? G",
    "ROUP BY 1 ORDER BY 1",
);
const SQL_EXEC_METRIC_PROPOSED_RECOMMENDATIONS_OPEN_STATUS: &str = concat!(
    "SELECT r.status label,count(*)::text value FROM planning_recommendations r JOIN planning_s",
    "cenarios s ON s.id=r.scenario_id JOIN (SELECT id FROM planning_scenarios) purchased_produc",
    "tion ON purchased_production.id=s.id WHERE s.company_id=? AND (?::text IS NULL OR s.branch",
    "_id=?) AND r.status='proposed' AND r.feasible_date BETWEEN ? AND ? GROUP BY 1 ORDER BY 1",
);
const SQL_EXEC_METRIC_PROPOSED_RECOMMENDATIONS_OPEN_BRANCH: &str = concat!(
    "SELECT COALESCE((SELECT n.display_name FROM (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"par",
    "ent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) n ",
    "WHERE n.id=s.branch_id AND n.company_id=s.company_id),'Branch') label,count(*)::text value",
    " FROM planning_recommendations r JOIN planning_scenarios s ON s.id=r.scenario_id JOIN (SEL",
    "ECT id FROM planning_scenarios) purchased_production ON purchased_production.id=s.id WHERE",
    " s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND r.status='proposed' AND r.feasi",
    "ble_date BETWEEN ? AND ? GROUP BY 1 ORDER BY 1",
);
const SQL_EXEC_METRIC_CAPACITY_FEASIBLE_RECOMMENDATIONS_OPEN_MONTH: &str = concat!(
    "SELECT substring(r.feasible_date,1,7) label,count(*)::text value FROM planning_recommendat",
    "ions r JOIN planning_scenarios s ON s.id=r.scenario_id JOIN (SELECT id FROM planning_scena",
    "rios) purchased_production ON purchased_production.id=s.id WHERE s.company_id=? AND (?::te",
    "xt IS NULL OR s.branch_id=?) AND r.status IN ('proposed','approved') AND r.required_minute",
    "s<=s.capacity_minutes AND r.feasible_date BETWEEN ? AND ? GROUP BY 1 ORDER BY 1",
);
const SQL_EXEC_METRIC_CAPACITY_FEASIBLE_RECOMMENDATIONS_OPEN_STATUS: &str = concat!(
    "SELECT r.status label,count(*)::text value FROM planning_recommendations r JOIN planning_s",
    "cenarios s ON s.id=r.scenario_id JOIN (SELECT id FROM planning_scenarios) purchased_produc",
    "tion ON purchased_production.id=s.id WHERE s.company_id=? AND (?::text IS NULL OR s.branch",
    "_id=?) AND r.status IN ('proposed','approved') AND r.required_minutes<=s.capacity_minutes ",
    "AND r.feasible_date BETWEEN ? AND ? GROUP BY 1 ORDER BY 1",
);
const SQL_EXEC_METRIC_CAPACITY_FEASIBLE_RECOMMENDATIONS_OPEN_BRANCH: &str = concat!(
    "SELECT COALESCE((SELECT n.display_name FROM (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"par",
    "ent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) n ",
    "WHERE n.id=s.branch_id AND n.company_id=s.company_id),'Branch') label,count(*)::text value",
    " FROM planning_recommendations r JOIN planning_scenarios s ON s.id=r.scenario_id JOIN (SEL",
    "ECT id FROM planning_scenarios) purchased_production ON purchased_production.id=s.id WHERE",
    " s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND r.status IN ('proposed','approv",
    "ed') AND r.required_minutes<=s.capacity_minutes AND r.feasible_date BETWEEN ? AND ? GROUP ",
    "BY 1 ORDER BY 1",
);
const SQL_EXEC_METRIC_SHORTAGE_ENFORCED_MONTH: &str = concat!(
    "SELECT substring(s.due_date,1,7) label,count(*)::text value FROM planning_scenarios s JOIN",
    " (WITH production_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_time",
    "stamp())*1000)::bigint now_ms) SELECT production_metric.id FROM (SELECT source.*,?::text d",
    "epartment_id FROM (SELECT 'specification'::text kind,'manufacturing_spec'::text record_typ",
    "e,'manufacturing'::text module_id,'manufacturing.bom'::text capability,id,company_id,branc",
    "h_id,advanced,witness FROM (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n",
    " jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_",
    "by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing",
    "_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALES",
    "CE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,sta",
    "tus,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (p",
    "roduct.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specif",
    "ication_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT js",
    "onb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operat",
    "ions operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufact",
    "uring_specifications s) spec\n UNION ALL SELECT 'order','manufacturing_order','manufacturin",
    "g','manufacturing.execution',id,company_id,branch_id,advanced,witness FROM (SELECT o.id,o.",
    "company_id,o.branch_id,o.warehouse_id,recommendation.advanced,\n jsonb_build_object('order'",
    ",jsonb_build_array(o.id,o.company_id,o.branch_id,o.warehouse_id,o.recommendation_id,o.spec",
    "ification_id,o.specification_version,o.planned_quantity_milli,o.created_by,o.created_at),'",
    "recommendation',recommendation.witness,'specification',specification.witness,'warehouse',j",
    "sonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) witness\n FROM man",
    "ufacturing_orders o JOIN (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specificat",
    "ion_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r",
    ")-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planni",
    "ng_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specifica",
    "tion_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId'",
    ",'')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_objec",
    "t('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison",
    ".id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,compariso",
    "n.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_sc",
    "enarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->",
    ">'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenario",
    "Id' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND compar",
    "ison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->",
    "'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparis",
    "onScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR compari",
    "son.id IS NOT NULL) s ON s.id=r.scenario_id) recommendation ON recommendation.id=o.recomme",
    "ndation_id AND recommendation.company_id=o.company_id AND recommendation.branch_id=o.branc",
    "h_id AND recommendation.warehouse_id=o.warehouse_id AND recommendation.specification_id=o.",
    "specification_id AND recommendation.specification_version=o.specification_version\n JOIN (S",
    "ELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specific",
    "ation',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT ",
    "jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHE",
    "RE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb",
    "(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_p",
    "roducts) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id",
    " OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specifica",
    "tion_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) O",
    "RDER BY operation.id) FROM manufacturing_specification_operations operation WHERE operatio",
    "n.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) speci",
    "fication ON specification.id=o.specification_id AND specification.company_id=o.company_id\n",
    " JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON wareho",
    "use.id=o.warehouse_id AND warehouse.company_id=o.company_id AND warehouse.branch_id=o.bran",
    "ch_id) production\n UNION ALL SELECT 'scenario','planning_scenario','planning','planning.ba",
    "sic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_o",
    "bject('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_",
    "build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (S",
    "ELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_vers",
    "ion,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.c",
    "ontext_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'st",
    "atus'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE j",
    "sonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.speci",
    "fication_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning",
    "_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND",
    " comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_i",
    "d=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.spec",
    "ification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersio",
    "n')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT",
    "(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) planning",
    " JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('",
    "specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE(",
    "(SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines ",
    "line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(",
    "to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM co",
    "mmerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_pr",
    "oduct_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE s",
    "pecification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(oper",
    "ation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE ",
    "operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications ",
    "s) specification ON specification.id=planning.specification_id AND specification.company_i",
    "d=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses",
    ") warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.compan",
    "y_id AND warehouse.branch_id=planning.branch_id) scenario\n UNION ALL SELECT 'recommendatio",
    "n','planning_recommendation','planning','planning.basic',id,company_id,branch_id,advanced,",
    "source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'spe",
    "cification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.com",
    "pany_id,warehouse.branch_id)) source_witness FROM (SELECT r.id,s.company_id,s.branch_id,s.",
    "warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('r",
    "ecommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witn",
    "ess) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s",
    ".warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb",
    "->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) adv",
    "anced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','compari",
    "son',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,compar",
    "ison.company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) ",
    "witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.i",
    "d=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb-",
    ">'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_",
    "id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>",
    "=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.contex",
    "t_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'",
    "comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) planning JOIN (SELEC",
    "T s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specificatio",
    "n',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT json",
    "b_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE l",
    "ine.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(pro",
    "duct) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_produ",
    "cts) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR ",
    "product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification",
    "_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER",
    " BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.sp",
    "ecification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specifica",
    "tion ON specification.id=planning.specification_id AND specification.company_id=planning.c",
    "ompany_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ",
    "ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND war",
    "ehouse.branch_id=planning.branch_id) recommendation) source) production_metric CROSS JOIN ",
    "production_metric_clock WHERE production_metric.kind='scenario' AND EXISTS(SELECT 1 FROM a",
    "ssignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=production_metric.",
    "company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*",
    "1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FRO",
    "M clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.r",
    "ead')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=product",
    "ion_metric.branch_id OR g.scope_kind='department' AND g.scope_node_id=production_metric.de",
    "partment_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_p",
    "ackage_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metr",
    "ic_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM c",
    "ompany_package_history_rights WHERE company_id=production_metric.company_id AND retained_a",
    "t<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=900719925474",
    "0991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_i",
    "d='manufacturing' AND purchase.package_version=1))) AND (NOT production_metric.advanced OR",
    " ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHE",
    "RE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms A",
    "ND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_hi",
    "story_rights WHERE company_id=production_metric.company_id AND retained_at<=production_met",
    "ric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_g",
    "rant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing-",
    "mrp' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_v",
    "ersion FROM company_package_grants WHERE company_id=production_metric.company_id AND start",
    "s_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,p",
    "ackage_version FROM company_package_history_rights WHERE company_id=production_metric.comp",
    "any_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND reta",
    "ined_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE",
    " parent.package_id='manufacturing' AND parent.package_version IN (1)))))) purchased_produc",
    "tion ON purchased_production.id=s.id WHERE s.company_id=? AND (?::text IS NULL OR s.branch",
    "_id=?) AND s.due_date BETWEEN ? AND ? AND jsonb_path_exists(COALESCE(s.shortages_json::jso",
    "nb,'[]'::jsonb),'$[*] ? (@.shortageMilli > 0)') GROUP BY 1 ORDER BY 1",
);
const SQL_EXEC_METRIC_SHORTAGE_ENFORCED_STATUS: &str = concat!(
    "SELECT s.status label,count(*)::text value FROM planning_scenarios s JOIN (WITH production",
    "_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::b",
    "igint now_ms) SELECT production_metric.id FROM (SELECT source.*,?::text department_id FROM",
    " (SELECT 'specification'::text kind,'manufacturing_spec'::text record_type,'manufacturing'",
    "::text module_id,'manufacturing.bom'::text capability,id,company_id,branch_id,advanced,wit",
    "ness FROM (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_obje",
    "ct('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALE",
    "SCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_li",
    "nes line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_",
    "agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FRO",
    "M commerce_products) product WHERE product.company_id=s.company_id AND (product.id=s.outpu",
    "t_product_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHE",
    "RE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(",
    "operation) ORDER BY operation.id) FROM manufacturing_specification_operations operation WH",
    "ERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specificati",
    "ons s) spec\n UNION ALL SELECT 'order','manufacturing_order','manufacturing','manufacturing",
    ".execution',id,company_id,branch_id,advanced,witness FROM (SELECT o.id,o.company_id,o.bran",
    "ch_id,o.warehouse_id,recommendation.advanced,\n jsonb_build_object('order',jsonb_build_arra",
    "y(o.id,o.company_id,o.branch_id,o.warehouse_id,o.recommendation_id,o.specification_id,o.sp",
    "ecification_version,o.planned_quantity_milli,o.created_by,o.created_at),'recommendation',r",
    "ecommendation.witness,'specification',specification.witness,'warehouse',jsonb_build_array(",
    "warehouse.id,warehouse.company_id,warehouse.branch_id)) witness\n FROM manufacturing_orders",
    " o JOIN (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specific",
    "ation_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'versi",
    "on'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendation",
    "s r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specifi",
    "cation_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb",
    "_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_j",
    "sonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN ",
    "NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,compa",
    "rison.specification_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JO",
    "IN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScena",
    "rioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND compariso",
    "n.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specificatio",
    "n_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'s",
    "ourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')",
    "='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NUL",
    "L) s ON s.id=r.scenario_id) recommendation ON recommendation.id=o.recommendation_id AND re",
    "commendation.company_id=o.company_id AND recommendation.branch_id=o.branch_id AND recommen",
    "dation.warehouse_id=o.warehouse_id AND recommendation.specification_id=o.specification_id ",
    "AND recommendation.specification_version=o.specification_version\n JOIN (SELECT s.id,s.comp",
    "any_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s",
    ")-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_json",
    "b(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specifica",
    "tion_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER B",
    "Y product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product ",
    "WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN",
    "(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'",
    "[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation",
    ".id) FROM manufacturing_specification_operations operation WHERE operation.specification_i",
    "d=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON speci",
    "fication.id=o.specification_id AND specification.company_id=o.company_id\n JOIN (SELECT id,",
    "company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=o.warehous",
    "e_id AND warehouse.company_id=o.company_id AND warehouse.branch_id=o.branch_id) production",
    "\n UNION ALL SELECT 'scenario','planning_scenario','planning','planning.basic',id,company_i",
    "d,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',",
    "planning.witness,'specification',specification.witness,'warehouse',jsonb_build_array(wareh",
    "ouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT s.id,s.comp",
    "any_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s",
    ".context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::json",
    "b,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'",
    "updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(",
    "comparison.id,comparison.company_id,comparison.branch_id,comparison.specification_id,compa",
    "rison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios compar",
    "ison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.",
    "context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AN",
    "D comparison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND",
    " comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHER",
    "E (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.c",
    "ontext_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) planning JOIN (SELECT s.i",
    "d,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to",
    "_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg",
    "(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.s",
    "pecification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product)",
    " ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) ",
    "product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR produ",
    "ct.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s",
    ".id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY o",
    "peration.id) FROM manufacturing_specification_operations operation WHERE operation.specifi",
    "cation_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ",
    "ON specification.id=planning.specification_id AND specification.company_id=planning.compan",
    "y_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON wa",
    "rehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehous",
    "e.branch_id=planning.branch_id) scenario\n UNION ALL SELECT 'recommendation','planning_reco",
    "mmendation','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FR",
    "OM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',speci",
    "fication.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse",
    ".branch_id)) source_witness FROM (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.sp",
    "ecification_id,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to",
    "_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FRO",
    "M planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.s",
    "pecification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonSce",
    "narioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_bui",
    "ld_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN co",
    "mparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,c",
    "omparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM pla",
    "nning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json:",
    ":jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'",
    "scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AN",
    "D comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json:",
    ":jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'",
    "comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR",
    " comparison.id IS NOT NULL) s ON s.id=r.scenario_id) planning JOIN (SELECT s.id,s.company_",
    "id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'s",
    "tatus'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(li",
    "ne) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification",
    "_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY pr",
    "oduct.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHER",
    "E product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SEL",
    "ECT product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]':",
    ":jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id)",
    " FROM manufacturing_specification_operations operation WHERE operation.specification_id=s.",
    "id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specifica",
    "tion.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (S",
    "ELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=p",
    "lanning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=",
    "planning.branch_id) recommendation) source) production_metric CROSS JOIN production_metric",
    "_clock WHERE production_metric.kind='scenario' AND EXISTS(SELECT 1 FROM assignments g WHER",
    "E g.id=? AND g.user_id=? AND g.role=? AND g.company_id=production_metric.company_id\n    AN",
    "D iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n  ",
    "  AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp",
    "())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.",
    "scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=production_metric.branch",
    "_id OR g.scope_kind='department' AND g.scope_node_id=production_metric.department_id)) AND",
    " ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHE",
    "RE company_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms A",
    "ND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_hi",
    "story_rights WHERE company_id=production_metric.company_id AND retained_at<=production_met",
    "ric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_g",
    "rant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing'",
    " AND purchase.package_version=1))) AND (NOT production_metric.advanced OR ((EXISTS(SELECT ",
    "1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=pro",
    "duction_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inacti",
    "ve'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WHER",
    "E company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n",
    "        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AN",
    "D source_event_id<>'') purchase WHERE purchase.package_id='manufacturing-mrp' AND purchase",
    ".package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM compa",
    "ny_package_grants WHERE company_id=production_metric.company_id AND starts_at<=production_",
    "metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FR",
    "OM company_package_history_rights WHERE company_id=production_metric.company_id AND retain",
    "ed_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=90071992",
    "54740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_i",
    "d='manufacturing' AND parent.package_version IN (1)))))) purchased_production ON purchased",
    "_production.id=s.id WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND s.due_",
    "date BETWEEN ? AND ? AND jsonb_path_exists(COALESCE(s.shortages_json::jsonb,'[]'::jsonb),'",
    "$[*] ? (@.shortageMilli > 0)') GROUP BY 1 ORDER BY 1",
);
const SQL_EXEC_METRIC_SHORTAGE_ENFORCED_BRANCH: &str = concat!(
    "SELECT COALESCE((SELECT n.display_name FROM (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"par",
    "ent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) n ",
    "WHERE n.id=s.branch_id AND n.company_id=s.company_id),'Branch') label,count(*)::text value",
    " FROM planning_scenarios s JOIN (WITH production_metric_clock AS MATERIALIZED (SELECT floo",
    "r(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT production_metric.id ",
    "FROM (SELECT source.*,?::text department_id FROM (SELECT 'specification'::text kind,'manuf",
    "acturing_spec'::text record_type,'manufacturing'::text module_id,'manufacturing.bom'::text",
    " capability,id,company_id,branch_id,advanced,witness FROM (SELECT s.id,s.company_id,NULL::",
    "text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'v",
    "ersion'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER",
    " BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id)",
    ",'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id)",
    " FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product",
    ".company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT produ",
    "ct_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'",
    "operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM man",
    "ufacturing_specification_operations operation WHERE operation.specification_id=s.id),'[]':",
    ":jsonb)) witness\n FROM manufacturing_specifications s) spec\n UNION ALL SELECT 'order','man",
    "ufacturing_order','manufacturing','manufacturing.execution',id,company_id,branch_id,advanc",
    "ed,witness FROM (SELECT o.id,o.company_id,o.branch_id,o.warehouse_id,recommendation.advanc",
    "ed,\n jsonb_build_object('order',jsonb_build_array(o.id,o.company_id,o.branch_id,o.warehous",
    "e_id,o.recommendation_id,o.specification_id,o.specification_version,o.planned_quantity_mil",
    "li,o.created_by,o.created_at),'recommendation',recommendation.witness,'specification',spec",
    "ification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehous",
    "e.branch_id)) witness\n FROM manufacturing_orders o JOIN (SELECT r.id,s.company_id,s.branch",
    "_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_obj",
    "ect('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',",
    "s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branc",
    "h_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json:",
    ":jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison'",
    ")) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','c",
    "omparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,",
    "comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version)",
    " END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON compar",
    "ison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::",
    "jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.b",
    "ranch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.ve",
    "rsion>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.",
    "context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::j",
    "sonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) recommendation",
    " ON recommendation.id=o.recommendation_id AND recommendation.company_id=o.company_id AND r",
    "ecommendation.branch_id=o.branch_id AND recommendation.warehouse_id=o.warehouse_id AND rec",
    "ommendation.specification_id=o.specification_id AND recommendation.specification_version=o",
    ".specification_version\n JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced",
    ",\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewe",
    "d_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturi",
    "ng_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COAL",
    "ESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,s",
    "tatus,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND ",
    "(product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_spec",
    "ification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT ",
    "jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_oper",
    "ations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufa",
    "cturing_specifications s) specification ON specification.id=o.specification_id AND specifi",
    "cation.company_id=o.company_id\n JOIN (SELECT id,company_id,branch_id,status FROM commerce_",
    "warehouses) warehouse ON warehouse.id=o.warehouse_id AND warehouse.company_id=o.company_id",
    " AND warehouse.branch_id=o.branch_id) production\n UNION ALL SELECT 'scenario','planning_sc",
    "enario','planning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (",
    "SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',specifica",
    "tion.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.bra",
    "nch_id)) source_witness FROM (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specif",
    "ication_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenario",
    "Id','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_ob",
    "ject('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN compari",
    "son.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,compar",
    "ison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning",
    "_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::json",
    "b->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scena",
    "rioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND com",
    "parison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json::json",
    "b->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'compa",
    "risonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comp",
    "arison.id IS NOT NULL) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false ",
    "advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-",
    "'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM man",
    "ufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'produc",
    "ts',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,comp",
    "any_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company",
    "_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufactur",
    "ing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE(",
    "(SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specificat",
    "ion_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FRO",
    "M manufacturing_specifications s) specification ON specification.id=planning.specification",
    "_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,",
    "status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND wareh",
    "ouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) scenario\n ",
    "UNION ALL SELECT 'recommendation','planning_recommendation','planning','planning.basic',id",
    ",company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object('",
    "planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build_a",
    "rray(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT r",
    ".id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.a",
    "dvanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-",
    "'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT ",
    "s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n ",
    "(COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context",
    "_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-",
    "'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_b",
    "uild_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specificati",
    "on_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scena",
    "rios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND compa",
    "rison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.co",
    "mpany_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specificat",
    "ion_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::b",
    "igint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb",
    "_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.sc",
    "enario_id) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n j",
    "sonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by",
    "','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_s",
    "pecification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE",
    "((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,statu",
    "s,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (pro",
    "duct.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specific",
    "ation_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT json",
    "b_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operatio",
    "ns operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufactur",
    "ing_specifications s) specification ON specification.id=planning.specification_id AND spec",
    "ification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status FROM ",
    "commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.company",
    "_id=planning.company_id AND warehouse.branch_id=planning.branch_id) recommendation) source",
    ") production_metric CROSS JOIN production_metric_clock WHERE production_metric.kind='scena",
    "rio' AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND ",
    "g.company_id=production_metric.company_id\n    AND iam_assignment_active(g.id,floor(extract",
    "(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.com",
    "pany_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows",
    "(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind='bran",
    "ch' AND g.scope_node_id=production_metric.branch_id OR g.scope_kind='department' AND g.sco",
    "pe_node_id=production_metric.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id",
    ",package_version FROM company_package_grants WHERE company_id=production_metric.company_id",
    " AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT pa",
    "ckage_id,package_version FROM company_package_history_rights WHERE company_id=production_m",
    "etric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=",
    "0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') pu",
    "rchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) AND (NO",
    "T production_metric.advanced OR ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version ",
    "FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<=p",
    "roduction_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_",
    "version FROM company_package_history_rights WHERE company_id=production_metric.company_id ",
    "AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at",
    "<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purc",
    "hase.package_id='manufacturing-mrp' AND purchase.package_version=1) AND EXISTS(SELECT 1 FR",
    "OM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=product",
    "ion_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n",
    "      UNION SELECT package_id,package_version FROM company_package_history_rights WHERE co",
    "mpany_id=production_metric.company_id AND retained_at<=production_metric_clock.now_ms\n    ",
    "    AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND so",
    "urce_event_id<>'') parent WHERE parent.package_id='manufacturing' AND parent.package_versi",
    "on IN (1)))))) purchased_production ON purchased_production.id=s.id WHERE s.company_id=? A",
    "ND (?::text IS NULL OR s.branch_id=?) AND s.due_date BETWEEN ? AND ? AND jsonb_path_exists",
    "(COALESCE(s.shortages_json::jsonb,'[]'::jsonb),'$[*] ? (@.shortageMilli > 0)') GROUP BY 1 ",
    "ORDER BY 1",
);
const SQL_EXEC_METRIC_PROPOSED_RECOMMENDATIONS_ENFORCED_MONTH: &str = concat!(
    "SELECT substring(r.feasible_date,1,7) label,count(*)::text value FROM planning_recommendat",
    "ions r JOIN planning_scenarios s ON s.id=r.scenario_id JOIN (WITH production_metric_clock ",
    "AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) ",
    "SELECT production_metric.id FROM (SELECT source.*,?::text department_id FROM (SELECT 'spec",
    "ification'::text kind,'manufacturing_spec'::text record_type,'manufacturing'::text module_",
    "id,'manufacturing.bom'::text capability,id,company_id,branch_id,advanced,witness FROM (SEL",
    "ECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specificat",
    "ion',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT js",
    "onb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE",
    " line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(p",
    "roduct) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_pro",
    "ducts) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id O",
    "R product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specificati",
    "on_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORD",
    "ER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.",
    "specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) spec\n U",
    "NION ALL SELECT 'order','manufacturing_order','manufacturing','manufacturing.execution',id",
    ",company_id,branch_id,advanced,witness FROM (SELECT o.id,o.company_id,o.branch_id,o.wareho",
    "use_id,recommendation.advanced,\n jsonb_build_object('order',jsonb_build_array(o.id,o.compa",
    "ny_id,o.branch_id,o.warehouse_id,o.recommendation_id,o.specification_id,o.specification_ve",
    "rsion,o.planned_quantity_milli,o.created_by,o.created_at),'recommendation',recommendation.",
    "witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,w",
    "arehouse.company_id,warehouse.branch_id)) witness\n FROM manufacturing_orders o JOIN (SELEC",
    "T r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,",
    "s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_a",
    "t'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELE",
    "CT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version",
    ",\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.cont",
    "ext_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'statu",
    "s'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE json",
    "b_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specific",
    "ation_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_sc",
    "enarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND co",
    "mparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s",
    ".company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specifi",
    "cation_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')",
    "::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(js",
    "onb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r",
    ".scenario_id) recommendation ON recommendation.id=o.recommendation_id AND recommendation.c",
    "ompany_id=o.company_id AND recommendation.branch_id=o.branch_id AND recommendation.warehou",
    "se_id=o.warehouse_id AND recommendation.specification_id=o.specification_id AND recommenda",
    "tion.specification_version=o.specification_version\n JOIN (SELECT s.id,s.company_id,NULL::t",
    "ext branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'ve",
    "rsion'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER ",
    "BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),",
    "'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) ",
    "FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.",
    "company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT produc",
    "t_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'o",
    "perations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manu",
    "facturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::",
    "jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=o.",
    "specification_id AND specification.company_id=o.company_id\n JOIN (SELECT id,company_id,bra",
    "nch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=o.warehouse_id AND wareh",
    "ouse.company_id=o.company_id AND warehouse.branch_id=o.branch_id) production\n UNION ALL SE",
    "LECT 'scenario','planning_scenario','planning','planning.basic',id,company_id,branch_id,ad",
    "vanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witne",
    "ss,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,wareho",
    "use.company_id,warehouse.branch_id)) source_witness FROM (SELECT s.id,s.company_id,s.branc",
    "h_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json:",
    ":jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison'",
    ")) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','c",
    "omparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,",
    "comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version)",
    " END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON compar",
    "ison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::",
    "jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.b",
    "ranch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.ve",
    "rsion>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.",
    "context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::j",
    "sonb,'comparison'))) OR comparison.id IS NOT NULL) planning JOIN (SELECT s.id,s.company_id",
    ",NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'sta",
    "tus'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line",
    ") ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_i",
    "d=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY prod",
    "uct.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE ",
    "product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELEC",
    "T product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::j",
    "sonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) F",
    "ROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id",
    "),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specificati",
    "on.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SEL",
    "ECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=pla",
    "nning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=pl",
    "anning.branch_id) scenario\n UNION ALL SELECT 'recommendation','planning_recommendation','p",
    "lanning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT pla",
    "nning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witne",
    "ss,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) s",
    "ource_witness FROM (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id",
    ",s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'sta",
    "tus'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_rec",
    "ommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_i",
    "d,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>",
    "'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('sce",
    "nario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS",
    " NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.bran",
    "ch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenario",
    "s s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comp",
    "arisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AN",
    "D comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.s",
    "pecification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'compa",
    "rison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScen",
    "arioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id",
    " IS NOT NULL) s ON s.id=r.scenario_id) planning JOIN (SELECT s.id,s.company_id,NULL::text ",
    "branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'versio",
    "n'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY l",
    "ine.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'",
    "::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM",
    " (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.comp",
    "any_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id",
    " FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'opera",
    "tions',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufact",
    "uring_specification_operations operation WHERE operation.specification_id=s.id),'[]'::json",
    "b)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planni",
    "ng.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,compa",
    "ny_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.wareho",
    "use_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branc",
    "h_id) recommendation) source) production_metric CROSS JOIN production_metric_clock WHERE p",
    "roduction_metric.kind='scenario' AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g",
    ".user_id=? AND g.role=? AND g.company_id=production_metric.company_id\n    AND iam_assignme",
    "nt_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_prin",
    "cipal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::big",
    "int)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='ho",
    "lding' OR g.scope_kind='branch' AND g.scope_node_id=production_metric.branch_id OR g.scope",
    "_kind='department' AND g.scope_node_id=production_metric.department_id)) AND ((EXISTS(SELE",
    "CT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=",
    "production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'ina",
    "ctive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights W",
    "HERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_",
    "ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0",
    " AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.",
    "package_version=1))) AND (NOT production_metric.advanced OR ((EXISTS(SELECT 1 FROM (SELECT",
    " package_id,package_version FROM company_package_grants WHERE company_id=production_metric",
    ".company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNIO",
    "N SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p",
    "roduction_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND re",
    "tained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event",
    "_id<>'') purchase WHERE purchase.package_id='manufacturing-mrp' AND purchase.package_versi",
    "on=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_gra",
    "nts WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.n",
    "ow_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_pac",
    "kage_history_rights WHERE company_id=production_metric.company_id AND retained_at<=product",
    "ion_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND s",
    "ource_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='manufacturi",
    "ng' AND parent.package_version IN (1)))))) purchased_production ON purchased_production.id",
    "=s.id WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND r.status='proposed' ",
    "AND r.feasible_date BETWEEN ? AND ? GROUP BY 1 ORDER BY 1",
);
const SQL_EXEC_METRIC_PROPOSED_RECOMMENDATIONS_ENFORCED_STATUS: &str = concat!(
    "SELECT r.status label,count(*)::text value FROM planning_recommendations r JOIN planning_s",
    "cenarios s ON s.id=r.scenario_id JOIN (WITH production_metric_clock AS MATERIALIZED (SELEC",
    "T floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT production_metr",
    "ic.id FROM (SELECT source.*,?::text department_id FROM (SELECT 'specification'::text kind,",
    "'manufacturing_spec'::text record_type,'manufacturing'::text module_id,'manufacturing.bom'",
    "::text capability,id,company_id,branch_id,advanced,witness FROM (SELECT s.id,s.company_id,",
    "NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'stat",
    "us'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line)",
    " ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id",
    "=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY produ",
    "ct.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE p",
    "roduct.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT",
    " product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::js",
    "onb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FR",
    "OM manufacturing_specification_operations operation WHERE operation.specification_id=s.id)",
    ",'[]'::jsonb)) witness\n FROM manufacturing_specifications s) spec\n UNION ALL SELECT 'order",
    "','manufacturing_order','manufacturing','manufacturing.execution',id,company_id,branch_id,",
    "advanced,witness FROM (SELECT o.id,o.company_id,o.branch_id,o.warehouse_id,recommendation.",
    "advanced,\n jsonb_build_object('order',jsonb_build_array(o.id,o.company_id,o.branch_id,o.wa",
    "rehouse_id,o.recommendation_id,o.specification_id,o.specification_version,o.planned_quanti",
    "ty_milli,o.created_by,o.created_at),'recommendation',recommendation.witness,'specification",
    "',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,wa",
    "rehouse.branch_id)) witness\n FROM manufacturing_orders o JOIN (SELECT r.id,s.company_id,s.",
    "branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_bui",
    "ld_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scen",
    "ario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s",
    ".branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context",
    "_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'compa",
    "rison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_",
    "at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparis",
    "on.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.ve",
    "rsion) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON ",
    "comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_",
    "json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND compar",
    "ison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND compari",
    "son.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALE",
    "SCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_j",
    "son::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) recommen",
    "dation ON recommendation.id=o.recommendation_id AND recommendation.company_id=o.company_id",
    " AND recommendation.branch_id=o.branch_id AND recommendation.warehouse_id=o.warehouse_id A",
    "ND recommendation.specification_id=o.specification_id AND recommendation.specification_ver",
    "sion=o.specification_version\n JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false ad",
    "vanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'r",
    "eviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manuf",
    "acturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products",
    "',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,compan",
    "y_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_i",
    "d AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturin",
    "g_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((S",
    "ELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specificatio",
    "n_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM ",
    "manufacturing_specifications s) specification ON specification.id=o.specification_id AND s",
    "pecification.company_id=o.company_id\n JOIN (SELECT id,company_id,branch_id,status FROM com",
    "merce_warehouses) warehouse ON warehouse.id=o.warehouse_id AND warehouse.company_id=o.comp",
    "any_id AND warehouse.branch_id=o.branch_id) production\n UNION ALL SELECT 'scenario','plann",
    "ing_scenario','planning','planning.basic',id,company_id,branch_id,advanced,source_witness ",
    "FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',spe",
    "cification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehou",
    "se.branch_id)) source_witness FROM (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.",
    "specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonSc",
    "enarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_bu",
    "ild_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN c",
    "omparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,",
    "comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM pl",
    "anning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json",
    "::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>",
    "'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id A",
    "ND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json",
    "::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>",
    "'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) O",
    "R comparison.id IS NOT NULL) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,",
    "false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'update",
    "d_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FR",
    "OM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'",
    "products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT i",
    "d,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.c",
    "ompany_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manu",
    "facturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COA",
    "LESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_spec",
    "ification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witnes",
    "s\n FROM manufacturing_specifications s) specification ON specification.id=planning.specifi",
    "cation_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,bran",
    "ch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND",
    " warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) scen",
    "ario\n UNION ALL SELECT 'recommendation','planning_recommendation','planning','planning.bas",
    "ic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_ob",
    "ject('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_b",
    "uild_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SE",
    "LECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_versi",
    "on,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'update",
    "d_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (S",
    "ELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_vers",
    "ion,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.c",
    "ontext_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'st",
    "atus'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE j",
    "sonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.speci",
    "fication_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning",
    "_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND",
    " comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_i",
    "d=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.spec",
    "ification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersio",
    "n')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT",
    "(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.i",
    "d=r.scenario_id) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanc",
    "ed,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'revie",
    "wed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufactu",
    "ring_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',CO",
    "ALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id",
    ",status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AN",
    "D (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_sp",
    "ecification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELEC",
    "T jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_op",
    "erations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manu",
    "facturing_specifications s) specification ON specification.id=planning.specification_id AN",
    "D specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status",
    " FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.c",
    "ompany_id=planning.company_id AND warehouse.branch_id=planning.branch_id) recommendation) ",
    "source) production_metric CROSS JOIN production_metric_clock WHERE production_metric.kind=",
    "'scenario' AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=",
    "? AND g.company_id=production_metric.company_id\n    AND iam_assignment_active(g.id,floor(e",
    "xtract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id",
    ",g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_",
    "allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind",
    "='branch' AND g.scope_node_id=production_metric.branch_id OR g.scope_kind='department' AND",
    " g.scope_node_id=production_metric.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT pack",
    "age_id,package_version FROM company_package_grants WHERE company_id=production_metric.comp",
    "any_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SEL",
    "ECT package_id,package_version FROM company_package_history_rights WHERE company_id=produc",
    "tion_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retaine",
    "d_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>",
    "'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) A",
    "ND (NOT production_metric.advanced OR ((EXISTS(SELECT 1 FROM (SELECT package_id,package_ve",
    "rsion FROM company_package_grants WHERE company_id=production_metric.company_id AND starts",
    "_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,pa",
    "ckage_version FROM company_package_history_rights WHERE company_id=production_metric.compa",
    "ny_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retai",
    "ned_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHER",
    "E purchase.package_id='manufacturing-mrp' AND purchase.package_version=1) AND EXISTS(SELEC",
    "T 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p",
    "roduction_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inac",
    "tive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WH",
    "ERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_m",
    "s\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 ",
    "AND source_event_id<>'') parent WHERE parent.package_id='manufacturing' AND parent.package",
    "_version IN (1)))))) purchased_production ON purchased_production.id=s.id WHERE s.company_",
    "id=? AND (?::text IS NULL OR s.branch_id=?) AND r.status='proposed' AND r.feasible_date BE",
    "TWEEN ? AND ? GROUP BY 1 ORDER BY 1",
);
const SQL_EXEC_METRIC_PROPOSED_RECOMMENDATIONS_ENFORCED_BRANCH: &str = concat!(
    "SELECT COALESCE((SELECT n.display_name FROM (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"par",
    "ent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) n ",
    "WHERE n.id=s.branch_id AND n.company_id=s.company_id),'Branch') label,count(*)::text value",
    " FROM planning_recommendations r JOIN planning_scenarios s ON s.id=r.scenario_id JOIN (WIT",
    "H production_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp",
    "())*1000)::bigint now_ms) SELECT production_metric.id FROM (SELECT source.*,?::text depart",
    "ment_id FROM (SELECT 'specification'::text kind,'manufacturing_spec'::text record_type,'ma",
    "nufacturing'::text module_id,'manufacturing.bom'::text capability,id,company_id,branch_id,",
    "advanced,witness FROM (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n json",
    "b_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','",
    "lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_spec",
    "ification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((S",
    "ELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,i",
    "tem_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (produc",
    "t.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specificati",
    "on_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_a",
    "gg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations ",
    "operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing",
    "_specifications s) spec\n UNION ALL SELECT 'order','manufacturing_order','manufacturing','m",
    "anufacturing.execution',id,company_id,branch_id,advanced,witness FROM (SELECT o.id,o.compa",
    "ny_id,o.branch_id,o.warehouse_id,recommendation.advanced,\n jsonb_build_object('order',json",
    "b_build_array(o.id,o.company_id,o.branch_id,o.warehouse_id,o.recommendation_id,o.specifica",
    "tion_id,o.specification_version,o.planned_quantity_milli,o.created_by,o.created_at),'recom",
    "mendation',recommendation.witness,'specification',specification.witness,'warehouse',jsonb_",
    "build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) witness\n FROM manufact",
    "uring_orders o JOIN (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_i",
    "d,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'st",
    "atus'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_re",
    "commendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_",
    "id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<",
    ">'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('sc",
    "enario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id I",
    "S NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.bra",
    "nch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenari",
    "os s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'com",
    "parisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' A",
    "ND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.",
    "specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comp",
    "arison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonSce",
    "narioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.i",
    "d IS NOT NULL) s ON s.id=r.scenario_id) recommendation ON recommendation.id=o.recommendati",
    "on_id AND recommendation.company_id=o.company_id AND recommendation.branch_id=o.branch_id ",
    "AND recommendation.warehouse_id=o.warehouse_id AND recommendation.specification_id=o.speci",
    "fication_id AND recommendation.specification_version=o.specification_version\n JOIN (SELECT",
    " s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification",
    "',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb",
    "_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE li",
    "ne.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(prod",
    "uct) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_produc",
    "ts) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR p",
    "roduct.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_",
    "id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER ",
    "BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.spe",
    "cification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specificat",
    "ion ON specification.id=o.specification_id AND specification.company_id=o.company_id\n JOIN",
    " (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.i",
    "d=o.warehouse_id AND warehouse.company_id=o.company_id AND warehouse.branch_id=o.branch_id",
    ") production\n UNION ALL SELECT 'scenario','planning_scenario','planning','planning.basic',",
    "id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object",
    "('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build",
    "_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT",
    " s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n",
    " (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.contex",
    "t_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'",
    "-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_",
    "build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specificat",
    "ion_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scen",
    "arios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comp",
    "arison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.c",
    "ompany_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specifica",
    "tion_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::",
    "bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(json",
    "b_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) planning JOIN",
    " (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('speci",
    "fication',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELE",
    "CT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line ",
    "WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_js",
    "onb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerc",
    "e_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product",
    "_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specif",
    "ication_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation",
    ") ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE opera",
    "tion.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) sp",
    "ecification ON specification.id=planning.specification_id AND specification.company_id=pla",
    "nning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) war",
    "ehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id ",
    "AND warehouse.branch_id=planning.branch_id) scenario\n UNION ALL SELECT 'recommendation','p",
    "lanning_recommendation','planning','planning.basic',id,company_id,branch_id,advanced,sourc",
    "e_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specific",
    "ation',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_",
    "id,warehouse.branch_id)) source_witness FROM (SELECT r.id,s.company_id,s.branch_id,s.wareh",
    "ouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recomm",
    "endation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) ",
    "witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.ware",
    "house_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'c",
    "omparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced",
    ",\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',",
    "CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.",
    "company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witne",
    "ss\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.c",
    "ontext_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'com",
    "parison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.",
    "branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.c",
    "ontext_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_jso",
    "n::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'compa",
    "rison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) planning JOIN (SELECT s.i",
    "d,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to",
    "_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg",
    "(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.s",
    "pecification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product)",
    " ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) ",
    "product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR produ",
    "ct.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s",
    ".id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY o",
    "peration.id) FROM manufacturing_specification_operations operation WHERE operation.specifi",
    "cation_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ",
    "ON specification.id=planning.specification_id AND specification.company_id=planning.compan",
    "y_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON wa",
    "rehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehous",
    "e.branch_id=planning.branch_id) recommendation) source) production_metric CROSS JOIN produ",
    "ction_metric_clock WHERE production_metric.kind='scenario' AND EXISTS(SELECT 1 FROM assign",
    "ments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=production_metric.compa",
    "ny_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)",
    "::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clo",
    "ck_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')",
    "\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=production_m",
    "etric.branch_id OR g.scope_kind='department' AND g.scope_node_id=production_metric.departm",
    "ent_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_packag",
    "e_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_cl",
    "ock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM compan",
    "y_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=pr",
    "oduction_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 ",
    "AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='ma",
    "nufacturing' AND purchase.package_version=1))) AND (NOT production_metric.advanced OR ((EX",
    "ISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE co",
    "mpany_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND st",
    "ate<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history",
    "_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_c",
    "lock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_",
    "version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing-mrp' ",
    "AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_versio",
    "n FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<",
    "=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,packag",
    "e_version FROM company_package_history_rights WHERE company_id=production_metric.company_i",
    "d AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_",
    "at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE pare",
    "nt.package_id='manufacturing' AND parent.package_version IN (1)))))) purchased_production ",
    "ON purchased_production.id=s.id WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?",
    ") AND r.status='proposed' AND r.feasible_date BETWEEN ? AND ? GROUP BY 1 ORDER BY 1",
);
const SQL_EXEC_METRIC_CAPACITY_FEASIBLE_RECOMMENDATIONS_ENFORCED_MONTH: &str = concat!(
    "SELECT substring(r.feasible_date,1,7) label,count(*)::text value FROM planning_recommendat",
    "ions r JOIN planning_scenarios s ON s.id=r.scenario_id JOIN (WITH production_metric_clock ",
    "AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) ",
    "SELECT production_metric.id FROM (SELECT source.*,?::text department_id FROM (SELECT 'spec",
    "ification'::text kind,'manufacturing_spec'::text record_type,'manufacturing'::text module_",
    "id,'manufacturing.bom'::text capability,id,company_id,branch_id,advanced,witness FROM (SEL",
    "ECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specificat",
    "ion',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT js",
    "onb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE",
    " line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(p",
    "roduct) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_pro",
    "ducts) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id O",
    "R product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specificati",
    "on_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORD",
    "ER BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.",
    "specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) spec\n U",
    "NION ALL SELECT 'order','manufacturing_order','manufacturing','manufacturing.execution',id",
    ",company_id,branch_id,advanced,witness FROM (SELECT o.id,o.company_id,o.branch_id,o.wareho",
    "use_id,recommendation.advanced,\n jsonb_build_object('order',jsonb_build_array(o.id,o.compa",
    "ny_id,o.branch_id,o.warehouse_id,o.recommendation_id,o.specification_id,o.specification_ve",
    "rsion,o.planned_quantity_milli,o.created_by,o.created_at),'recommendation',recommendation.",
    "witness,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,w",
    "arehouse.company_id,warehouse.branch_id)) witness\n FROM manufacturing_orders o JOIN (SELEC",
    "T r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,",
    "s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_a",
    "t'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (SELE",
    "CT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version",
    ",\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.cont",
    "ext_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'statu",
    "s'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE json",
    "b_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specific",
    "ation_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_sc",
    "enarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND co",
    "mparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s",
    ".company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specifi",
    "cation_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')",
    "::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(js",
    "onb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r",
    ".scenario_id) recommendation ON recommendation.id=o.recommendation_id AND recommendation.c",
    "ompany_id=o.company_id AND recommendation.branch_id=o.branch_id AND recommendation.warehou",
    "se_id=o.warehouse_id AND recommendation.specification_id=o.specification_id AND recommenda",
    "tion.specification_version=o.specification_version\n JOIN (SELECT s.id,s.company_id,NULL::t",
    "ext branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'ve",
    "rsion'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER ",
    "BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),",
    "'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) ",
    "FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.",
    "company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT produc",
    "t_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'o",
    "perations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manu",
    "facturing_specification_operations operation WHERE operation.specification_id=s.id),'[]'::",
    "jsonb)) witness\n FROM manufacturing_specifications s) specification ON specification.id=o.",
    "specification_id AND specification.company_id=o.company_id\n JOIN (SELECT id,company_id,bra",
    "nch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=o.warehouse_id AND wareh",
    "ouse.company_id=o.company_id AND warehouse.branch_id=o.branch_id) production\n UNION ALL SE",
    "LECT 'scenario','planning_scenario','planning','planning.basic',id,company_id,branch_id,ad",
    "vanced,source_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witne",
    "ss,'specification',specification.witness,'warehouse',jsonb_build_array(warehouse.id,wareho",
    "use.company_id,warehouse.branch_id)) source_witness FROM (SELECT s.id,s.company_id,s.branc",
    "h_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json:",
    ":jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison'",
    ")) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','c",
    "omparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,",
    "comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.version)",
    " END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON compar",
    "ison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::",
    "jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.b",
    "ranch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND comparison.ve",
    "rsion>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.",
    "context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::j",
    "sonb,'comparison'))) OR comparison.id IS NOT NULL) planning JOIN (SELECT s.id,s.company_id",
    ",NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'sta",
    "tus'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line",
    ") ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_i",
    "d=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY prod",
    "uct.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE ",
    "product.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELEC",
    "T product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::j",
    "sonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) F",
    "ROM manufacturing_specification_operations operation WHERE operation.specification_id=s.id",
    "),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ON specificati",
    "on.id=planning.specification_id AND specification.company_id=planning.company_id JOIN (SEL",
    "ECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=pla",
    "nning.warehouse_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=pl",
    "anning.branch_id) scenario\n UNION ALL SELECT 'recommendation','planning_recommendation','p",
    "lanning','planning.basic',id,company_id,branch_id,advanced,source_witness FROM (SELECT pla",
    "nning.*,jsonb_build_object('planning',planning.witness,'specification',specification.witne",
    "ss,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) s",
    "ource_witness FROM (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id",
    ",s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'sta",
    "tus'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_rec",
    "ommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_i",
    "d,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>",
    "'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('sce",
    "nario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS",
    " NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.bran",
    "ch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenario",
    "s s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comp",
    "arisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AN",
    "D comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.s",
    "pecification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'compa",
    "rison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScen",
    "arioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id",
    " IS NOT NULL) s ON s.id=r.scenario_id) planning JOIN (SELECT s.id,s.company_id,NULL::text ",
    "branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'versio",
    "n'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY l",
    "ine.id) FROM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'",
    "::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM",
    " (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE product.comp",
    "any_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id",
    " FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'opera",
    "tions',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufact",
    "uring_specification_operations operation WHERE operation.specification_id=s.id),'[]'::json",
    "b)) witness\n FROM manufacturing_specifications s) specification ON specification.id=planni",
    "ng.specification_id AND specification.company_id=planning.company_id JOIN (SELECT id,compa",
    "ny_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.wareho",
    "use_id AND warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branc",
    "h_id) recommendation) source) production_metric CROSS JOIN production_metric_clock WHERE p",
    "roduction_metric.kind='scenario' AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g",
    ".user_id=? AND g.role=? AND g.company_id=production_metric.company_id\n    AND iam_assignme",
    "nt_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_prin",
    "cipal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::big",
    "int)\n    AND iam_role_allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='ho",
    "lding' OR g.scope_kind='branch' AND g.scope_node_id=production_metric.branch_id OR g.scope",
    "_kind='department' AND g.scope_node_id=production_metric.department_id)) AND ((EXISTS(SELE",
    "CT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=",
    "production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'ina",
    "ctive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights W",
    "HERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_",
    "ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0",
    " AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing' AND purchase.",
    "package_version=1))) AND (NOT production_metric.advanced OR ((EXISTS(SELECT 1 FROM (SELECT",
    " package_id,package_version FROM company_package_grants WHERE company_id=production_metric",
    ".company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNIO",
    "N SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=p",
    "roduction_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND re",
    "tained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event",
    "_id<>'') purchase WHERE purchase.package_id='manufacturing-mrp' AND purchase.package_versi",
    "on=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_gra",
    "nts WHERE company_id=production_metric.company_id AND starts_at<=production_metric_clock.n",
    "ow_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM company_pac",
    "kage_history_rights WHERE company_id=production_metric.company_id AND retained_at<=product",
    "ion_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND s",
    "ource_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='manufacturi",
    "ng' AND parent.package_version IN (1)))))) purchased_production ON purchased_production.id",
    "=s.id WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?) AND r.status IN ('propos",
    "ed','approved') AND r.required_minutes<=s.capacity_minutes AND r.feasible_date BETWEEN ? A",
    "ND ? GROUP BY 1 ORDER BY 1",
);
const SQL_EXEC_METRIC_CAPACITY_FEASIBLE_RECOMMENDATIONS_ENFORCED_STATUS: &str = concat!(
    "SELECT r.status label,count(*)::text value FROM planning_recommendations r JOIN planning_s",
    "cenarios s ON s.id=r.scenario_id JOIN (WITH production_metric_clock AS MATERIALIZED (SELEC",
    "T floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) SELECT production_metr",
    "ic.id FROM (SELECT source.*,?::text department_id FROM (SELECT 'specification'::text kind,",
    "'manufacturing_spec'::text record_type,'manufacturing'::text module_id,'manufacturing.bom'",
    "::text capability,id,company_id,branch_id,advanced,witness FROM (SELECT s.id,s.company_id,",
    "NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'stat",
    "us'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line)",
    " ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.specification_id",
    "=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY produ",
    "ct.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) product WHERE p",
    "roduct.company_id=s.company_id AND (product.id=s.output_product_id OR product.id IN(SELECT",
    " product_id FROM manufacturing_specification_lines WHERE specification_id=s.id))),'[]'::js",
    "onb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FR",
    "OM manufacturing_specification_operations operation WHERE operation.specification_id=s.id)",
    ",'[]'::jsonb)) witness\n FROM manufacturing_specifications s) spec\n UNION ALL SELECT 'order",
    "','manufacturing_order','manufacturing','manufacturing.execution',id,company_id,branch_id,",
    "advanced,witness FROM (SELECT o.id,o.company_id,o.branch_id,o.warehouse_id,recommendation.",
    "advanced,\n jsonb_build_object('order',jsonb_build_array(o.id,o.company_id,o.branch_id,o.wa",
    "rehouse_id,o.recommendation_id,o.specification_id,o.specification_version,o.planned_quanti",
    "ty_milli,o.created_by,o.created_at),'recommendation',recommendation.witness,'specification",
    "',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,wa",
    "rehouse.branch_id)) witness\n FROM manufacturing_orders o JOIN (SELECT r.id,s.company_id,s.",
    "branch_id,s.warehouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_bui",
    "ld_object('recommendation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scen",
    "ario',s.witness) witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s",
    ".branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n (COALESCE(s.context",
    "_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'compa",
    "rison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_",
    "at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparis",
    "on.id,comparison.company_id,comparison.branch_id,comparison.specification_id,comparison.ve",
    "rsion) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON ",
    "comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_",
    "json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.company_id AND compar",
    "ison.branch_id=s.branch_id AND comparison.specification_id=s.specification_id\n AND compari",
    "son.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALE",
    "SCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_j",
    "son::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) recommen",
    "dation ON recommendation.id=o.recommendation_id AND recommendation.company_id=o.company_id",
    " AND recommendation.branch_id=o.branch_id AND recommendation.warehouse_id=o.warehouse_id A",
    "ND recommendation.specification_id=o.specification_id AND recommendation.specification_ver",
    "sion=o.specification_version\n JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false ad",
    "vanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'r",
    "eviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manuf",
    "acturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products",
    "',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,compan",
    "y_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.company_i",
    "d AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturin",
    "g_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((S",
    "ELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specificatio",
    "n_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM ",
    "manufacturing_specifications s) specification ON specification.id=o.specification_id AND s",
    "pecification.company_id=o.company_id\n JOIN (SELECT id,company_id,branch_id,status FROM com",
    "merce_warehouses) warehouse ON warehouse.id=o.warehouse_id AND warehouse.company_id=o.comp",
    "any_id AND warehouse.branch_id=o.branch_id) production\n UNION ALL SELECT 'scenario','plann",
    "ing_scenario','planning','planning.basic',id,company_id,branch_id,advanced,source_witness ",
    "FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specification',spe",
    "cification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_id,warehou",
    "se.branch_id)) source_witness FROM (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.",
    "specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonSc",
    "enarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_bu",
    "ild_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN c",
    "omparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,",
    "comparison.branch_id,comparison.specification_id,comparison.version) END) witness\n FROM pl",
    "anning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json",
    "::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>",
    "'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id A",
    "ND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.context_json",
    "::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>",
    "'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) O",
    "R comparison.id IS NOT NULL) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,",
    "false advanced,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'update",
    "d_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FR",
    "OM manufacturing_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'",
    "products',COALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT i",
    "d,company_id,status,item_type FROM commerce_products) product WHERE product.company_id=s.c",
    "ompany_id AND (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manu",
    "facturing_specification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COA",
    "LESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_spec",
    "ification_operations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witnes",
    "s\n FROM manufacturing_specifications s) specification ON specification.id=planning.specifi",
    "cation_id AND specification.company_id=planning.company_id JOIN (SELECT id,company_id,bran",
    "ch_id,status FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND",
    " warehouse.company_id=planning.company_id AND warehouse.branch_id=planning.branch_id) scen",
    "ario\n UNION ALL SELECT 'recommendation','planning_recommendation','planning','planning.bas",
    "ic',id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_ob",
    "ject('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_b",
    "uild_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SE",
    "LECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_versi",
    "on,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'status'-'version'-'update",
    "d_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_recommendations r JOIN (S",
    "ELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_vers",
    "ion,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.c",
    "ontext_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'st",
    "atus'-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE j",
    "sonb_build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.speci",
    "fication_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning",
    "_scenarios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND",
    " comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_i",
    "d=s.company_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.spec",
    "ification_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersio",
    "n')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT",
    "(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) s ON s.i",
    "d=r.scenario_id) planning JOIN (SELECT s.id,s.company_id,NULL::text branch_id,false advanc",
    "ed,\n jsonb_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'revie",
    "wed_by','lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufactu",
    "ring_specification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',CO",
    "ALESCE((SELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id",
    ",status,item_type FROM commerce_products) product WHERE product.company_id=s.company_id AN",
    "D (product.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_sp",
    "ecification_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELEC",
    "T jsonb_agg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_op",
    "erations operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manu",
    "facturing_specifications s) specification ON specification.id=planning.specification_id AN",
    "D specification.company_id=planning.company_id JOIN (SELECT id,company_id,branch_id,status",
    " FROM commerce_warehouses) warehouse ON warehouse.id=planning.warehouse_id AND warehouse.c",
    "ompany_id=planning.company_id AND warehouse.branch_id=planning.branch_id) recommendation) ",
    "source) production_metric CROSS JOIN production_metric_clock WHERE production_metric.kind=",
    "'scenario' AND EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=",
    "? AND g.company_id=production_metric.company_id\n    AND iam_assignment_active(g.id,floor(e",
    "xtract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id",
    ",g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_",
    "allows(g.role,g.company_id,'records.read')\n    AND (g.scope_kind='holding' OR g.scope_kind",
    "='branch' AND g.scope_node_id=production_metric.branch_id OR g.scope_kind='department' AND",
    " g.scope_node_id=production_metric.department_id)) AND ((EXISTS(SELECT 1 FROM (SELECT pack",
    "age_id,package_version FROM company_package_grants WHERE company_id=production_metric.comp",
    "any_id AND starts_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SEL",
    "ECT package_id,package_version FROM company_package_history_rights WHERE company_id=produc",
    "tion_metric.company_id AND retained_at<=production_metric_clock.now_ms\n        AND retaine",
    "d_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>",
    "'') purchase WHERE purchase.package_id='manufacturing' AND purchase.package_version=1))) A",
    "ND (NOT production_metric.advanced OR ((EXISTS(SELECT 1 FROM (SELECT package_id,package_ve",
    "rsion FROM company_package_grants WHERE company_id=production_metric.company_id AND starts",
    "_at<=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,pa",
    "ckage_version FROM company_package_history_rights WHERE company_id=production_metric.compa",
    "ny_id AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retai",
    "ned_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHER",
    "E purchase.package_id='manufacturing-mrp' AND purchase.package_version=1) AND EXISTS(SELEC",
    "T 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=p",
    "roduction_metric.company_id AND starts_at<=production_metric_clock.now_ms AND state<>'inac",
    "tive'\n      UNION SELECT package_id,package_version FROM company_package_history_rights WH",
    "ERE company_id=production_metric.company_id AND retained_at<=production_metric_clock.now_m",
    "s\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 ",
    "AND source_event_id<>'') parent WHERE parent.package_id='manufacturing' AND parent.package",
    "_version IN (1)))))) purchased_production ON purchased_production.id=s.id WHERE s.company_",
    "id=? AND (?::text IS NULL OR s.branch_id=?) AND r.status IN ('proposed','approved') AND r.",
    "required_minutes<=s.capacity_minutes AND r.feasible_date BETWEEN ? AND ? GROUP BY 1 ORDER ",
    "BY 1",
);
const SQL_EXEC_METRIC_CAPACITY_FEASIBLE_RECOMMENDATIONS_ENFORCED_BRANCH: &str = concat!(
    "SELECT COALESCE((SELECT n.display_name FROM (SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"par",
    "ent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes) n ",
    "WHERE n.id=s.branch_id AND n.company_id=s.company_id),'Branch') label,count(*)::text value",
    " FROM planning_recommendations r JOIN planning_scenarios s ON s.id=r.scenario_id JOIN (WIT",
    "H production_metric_clock AS MATERIALIZED (SELECT floor(extract(epoch FROM clock_timestamp",
    "())*1000)::bigint now_ms) SELECT production_metric.id FROM (SELECT source.*,?::text depart",
    "ment_id FROM (SELECT 'specification'::text kind,'manufacturing_spec'::text record_type,'ma",
    "nufacturing'::text module_id,'manufacturing.bom'::text capability,id,company_id,branch_id,",
    "advanced,witness FROM (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n json",
    "b_build_object('specification',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','",
    "lines',COALESCE((SELECT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_spec",
    "ification_lines line WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((S",
    "ELECT jsonb_agg(to_jsonb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,i",
    "tem_type FROM commerce_products) product WHERE product.company_id=s.company_id AND (produc",
    "t.id=s.output_product_id OR product.id IN(SELECT product_id FROM manufacturing_specificati",
    "on_lines WHERE specification_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_a",
    "gg(to_jsonb(operation) ORDER BY operation.id) FROM manufacturing_specification_operations ",
    "operation WHERE operation.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing",
    "_specifications s) spec\n UNION ALL SELECT 'order','manufacturing_order','manufacturing','m",
    "anufacturing.execution',id,company_id,branch_id,advanced,witness FROM (SELECT o.id,o.compa",
    "ny_id,o.branch_id,o.warehouse_id,recommendation.advanced,\n jsonb_build_object('order',json",
    "b_build_array(o.id,o.company_id,o.branch_id,o.warehouse_id,o.recommendation_id,o.specifica",
    "tion_id,o.specification_version,o.planned_quantity_milli,o.created_by,o.created_at),'recom",
    "mendation',recommendation.witness,'specification',specification.witness,'warehouse',jsonb_",
    "build_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) witness\n FROM manufact",
    "uring_orders o JOIN (SELECT r.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_i",
    "d,s.specification_version,s.advanced,\n jsonb_build_object('recommendation',to_jsonb(r)-'st",
    "atus'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) witness\n FROM planning_re",
    "commendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_",
    "id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<",
    ">'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced,\n jsonb_build_object('sc",
    "enario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',CASE WHEN comparison.id I",
    "S NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.company_id,comparison.bra",
    "nch_id,comparison.specification_id,comparison.version) END) witness\n FROM planning_scenari",
    "os s LEFT JOIN planning_scenarios comparison ON comparison.id=s.context_json::jsonb->>'com",
    "parisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'comparison'->>'scenarioId' A",
    "ND comparison.company_id=s.company_id AND comparison.branch_id=s.branch_id AND comparison.",
    "specification_id=s.specification_id\n AND comparison.version>=(s.context_json::jsonb->'comp",
    "arison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonSce",
    "narioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'comparison'))) OR comparison.i",
    "d IS NOT NULL) s ON s.id=r.scenario_id) recommendation ON recommendation.id=o.recommendati",
    "on_id AND recommendation.company_id=o.company_id AND recommendation.branch_id=o.branch_id ",
    "AND recommendation.warehouse_id=o.warehouse_id AND recommendation.specification_id=o.speci",
    "fication_id AND recommendation.specification_version=o.specification_version\n JOIN (SELECT",
    " s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification",
    "',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb",
    "_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE li",
    "ne.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(prod",
    "uct) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_produc",
    "ts) product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR p",
    "roduct.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_",
    "id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER ",
    "BY operation.id) FROM manufacturing_specification_operations operation WHERE operation.spe",
    "cification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specificat",
    "ion ON specification.id=o.specification_id AND specification.company_id=o.company_id\n JOIN",
    " (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON warehouse.i",
    "d=o.warehouse_id AND warehouse.company_id=o.company_id AND warehouse.branch_id=o.branch_id",
    ") production\n UNION ALL SELECT 'scenario','planning_scenario','planning','planning.basic',",
    "id,company_id,branch_id,advanced,source_witness FROM (SELECT planning.*,jsonb_build_object",
    "('planning',planning.witness,'specification',specification.witness,'warehouse',jsonb_build",
    "_array(warehouse.id,warehouse.company_id,warehouse.branch_id)) source_witness FROM (SELECT",
    " s.id,s.company_id,s.branch_id,s.warehouse_id,s.specification_id,s.specification_version,\n",
    " (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')<>'' OR jsonb_exists(s.contex",
    "t_json::jsonb,'comparison')) advanced,\n jsonb_build_object('scenario',to_jsonb(s)-'status'",
    "-'version'-'updated_at','comparison',CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_",
    "build_array(comparison.id,comparison.company_id,comparison.branch_id,comparison.specificat",
    "ion_id,comparison.version) END) witness\n FROM planning_scenarios s LEFT JOIN planning_scen",
    "arios comparison ON comparison.id=s.context_json::jsonb->>'comparisonScenarioId'\n AND comp",
    "arison.id=s.context_json::jsonb->'comparison'->>'scenarioId' AND comparison.company_id=s.c",
    "ompany_id AND comparison.branch_id=s.branch_id AND comparison.specification_id=s.specifica",
    "tion_id\n AND comparison.version>=(s.context_json::jsonb->'comparison'->>'sourceVersion')::",
    "bigint\n WHERE (COALESCE(s.context_json::jsonb->>'comparisonScenarioId','')='' AND NOT(json",
    "b_exists(s.context_json::jsonb,'comparison'))) OR comparison.id IS NOT NULL) planning JOIN",
    " (SELECT s.id,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('speci",
    "fication',to_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELE",
    "CT jsonb_agg(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line ",
    "WHERE line.specification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_js",
    "onb(product) ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerc",
    "e_products) product WHERE product.company_id=s.company_id AND (product.id=s.output_product",
    "_id OR product.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specif",
    "ication_id=s.id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation",
    ") ORDER BY operation.id) FROM manufacturing_specification_operations operation WHERE opera",
    "tion.specification_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) sp",
    "ecification ON specification.id=planning.specification_id AND specification.company_id=pla",
    "nning.company_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) war",
    "ehouse ON warehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id ",
    "AND warehouse.branch_id=planning.branch_id) scenario\n UNION ALL SELECT 'recommendation','p",
    "lanning_recommendation','planning','planning.basic',id,company_id,branch_id,advanced,sourc",
    "e_witness FROM (SELECT planning.*,jsonb_build_object('planning',planning.witness,'specific",
    "ation',specification.witness,'warehouse',jsonb_build_array(warehouse.id,warehouse.company_",
    "id,warehouse.branch_id)) source_witness FROM (SELECT r.id,s.company_id,s.branch_id,s.wareh",
    "ouse_id,s.specification_id,s.specification_version,s.advanced,\n jsonb_build_object('recomm",
    "endation',to_jsonb(r)-'status'-'version'-'updated_at'-'reviewed_by','scenario',s.witness) ",
    "witness\n FROM planning_recommendations r JOIN (SELECT s.id,s.company_id,s.branch_id,s.ware",
    "house_id,s.specification_id,s.specification_version,\n (COALESCE(s.context_json::jsonb->>'c",
    "omparisonScenarioId','')<>'' OR jsonb_exists(s.context_json::jsonb,'comparison')) advanced",
    ",\n jsonb_build_object('scenario',to_jsonb(s)-'status'-'version'-'updated_at','comparison',",
    "CASE WHEN comparison.id IS NULL THEN NULL ELSE jsonb_build_array(comparison.id,comparison.",
    "company_id,comparison.branch_id,comparison.specification_id,comparison.version) END) witne",
    "ss\n FROM planning_scenarios s LEFT JOIN planning_scenarios comparison ON comparison.id=s.c",
    "ontext_json::jsonb->>'comparisonScenarioId'\n AND comparison.id=s.context_json::jsonb->'com",
    "parison'->>'scenarioId' AND comparison.company_id=s.company_id AND comparison.branch_id=s.",
    "branch_id AND comparison.specification_id=s.specification_id\n AND comparison.version>=(s.c",
    "ontext_json::jsonb->'comparison'->>'sourceVersion')::bigint\n WHERE (COALESCE(s.context_jso",
    "n::jsonb->>'comparisonScenarioId','')='' AND NOT(jsonb_exists(s.context_json::jsonb,'compa",
    "rison'))) OR comparison.id IS NOT NULL) s ON s.id=r.scenario_id) planning JOIN (SELECT s.i",
    "d,s.company_id,NULL::text branch_id,false advanced,\n jsonb_build_object('specification',to",
    "_jsonb(s)-'status'-'version'-'updated_at'-'reviewed_by','lines',COALESCE((SELECT jsonb_agg",
    "(to_jsonb(line) ORDER BY line.id) FROM manufacturing_specification_lines line WHERE line.s",
    "pecification_id=s.id),'[]'::jsonb),'products',COALESCE((SELECT jsonb_agg(to_jsonb(product)",
    " ORDER BY product.id) FROM (SELECT id,company_id,status,item_type FROM commerce_products) ",
    "product WHERE product.company_id=s.company_id AND (product.id=s.output_product_id OR produ",
    "ct.id IN(SELECT product_id FROM manufacturing_specification_lines WHERE specification_id=s",
    ".id))),'[]'::jsonb),'operations',COALESCE((SELECT jsonb_agg(to_jsonb(operation) ORDER BY o",
    "peration.id) FROM manufacturing_specification_operations operation WHERE operation.specifi",
    "cation_id=s.id),'[]'::jsonb)) witness\n FROM manufacturing_specifications s) specification ",
    "ON specification.id=planning.specification_id AND specification.company_id=planning.compan",
    "y_id JOIN (SELECT id,company_id,branch_id,status FROM commerce_warehouses) warehouse ON wa",
    "rehouse.id=planning.warehouse_id AND warehouse.company_id=planning.company_id AND warehous",
    "e.branch_id=planning.branch_id) recommendation) source) production_metric CROSS JOIN produ",
    "ction_metric_clock WHERE production_metric.kind='scenario' AND EXISTS(SELECT 1 FROM assign",
    "ments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=production_metric.compa",
    "ny_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)",
    "::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clo",
    "ck_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'records.read')",
    "\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id=production_m",
    "etric.branch_id OR g.scope_kind='department' AND g.scope_node_id=production_metric.departm",
    "ent_id)) AND ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_packag",
    "e_grants WHERE company_id=production_metric.company_id AND starts_at<=production_metric_cl",
    "ock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,package_version FROM compan",
    "y_package_history_rights WHERE company_id=production_metric.company_id AND retained_at<=pr",
    "oduction_metric_clock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 ",
    "AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='ma",
    "nufacturing' AND purchase.package_version=1))) AND (NOT production_metric.advanced OR ((EX",
    "ISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE co",
    "mpany_id=production_metric.company_id AND starts_at<=production_metric_clock.now_ms AND st",
    "ate<>'inactive'\n      UNION SELECT package_id,package_version FROM company_package_history",
    "_rights WHERE company_id=production_metric.company_id AND retained_at<=production_metric_c",
    "lock.now_ms\n        AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_",
    "version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='manufacturing-mrp' ",
    "AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_versio",
    "n FROM company_package_grants WHERE company_id=production_metric.company_id AND starts_at<",
    "=production_metric_clock.now_ms AND state<>'inactive'\n      UNION SELECT package_id,packag",
    "e_version FROM company_package_history_rights WHERE company_id=production_metric.company_i",
    "d AND retained_at<=production_metric_clock.now_ms\n        AND retained_at>=0 AND retained_",
    "at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE pare",
    "nt.package_id='manufacturing' AND parent.package_version IN (1)))))) purchased_production ",
    "ON purchased_production.id=s.id WHERE s.company_id=? AND (?::text IS NULL OR s.branch_id=?",
    ") AND r.status IN ('proposed','approved') AND r.required_minutes<=s.capacity_minutes AND r",
    ".feasible_date BETWEEN ? AND ? GROUP BY 1 ORDER BY 1",
);

macro_rules! plan {
    ($kind:expr, $category:expr, $caller:expr, $sql:expr, [$($bind:expr),* $(,)?], $authority:expr, [$($cross:expr),* $(,)?]) => {
        ReadPlan {
            kind: $kind,
            category: $category,
            caller: $caller,
            sql: $sql,
            binds: &[$($bind),*],
            scope: ScopeRequirement::of(&[$($bind),*]),
            authority: $authority,
            cross_owner: &[$($cross),*],
        }
    };
}

/// The closed read registry, in stable wire order.
pub const PLANS: &[ReadPlan] = &[
    plan!(RD_SCENARIOS, CATEGORY_COMMAND_SOURCES, "productionCommandSources.scenarios", SQL_SCENARIOS, [BindField::CompanyId, BindField::BranchId, BindField::BranchId], READ, [MFG_SCENARIO_SPEC]),
    plan!(RD_RECOMMENDATIONS, CATEGORY_COMMAND_SOURCES, "productionCommandSources.recommendations", SQL_RECOMMENDATIONS, [BindField::CompanyId, BindField::BranchId, BindField::BranchId], READ, []),
    plan!(RD_RESOURCES, CATEGORY_COMMAND_SOURCES, "productionCommandSources.resources", SQL_RESOURCES, [BindField::CompanyId, BindField::BranchId, BindField::BranchId], READ, []),
    plan!(RD_CALENDAR, CATEGORY_COMMAND_SOURCES, "productionCommandSources.calendar", SQL_CALENDAR, [BindField::CompanyId, BindField::BranchId, BindField::BranchId], READ, []),
    plan!(RD_GUARD_ROUTING_RESOURCE, CATEGORY_COMMAND_SOURCES, "productionCommandSources.guardRoutingResource", SQL_GUARD_ROUTING_RESOURCE, [BindField::ResourceId, BindField::CompanyId, BindField::BranchId, BindField::BranchId], RESOURCE_WRITE_READ, []),
    plan!(RD_GUARD_COMPARISON, CATEGORY_COMMAND_SOURCES, "productionCommandSources.guardComparison", SQL_GUARD_COMPARISON, [BindField::RecordId, BindField::CompanyId, BindField::BranchId, BindField::SpecificationId, BindField::Version], RESOURCE_WRITE_READ, []),
    plan!(RD_GUARD_UNRELEASED_SCENARIO, CATEGORY_COMMAND_SOURCES, "productionCommandSources.guardUnreleasedScenario", SQL_GUARD_UNRELEASED_SCENARIO, [BindField::RecordId, BindField::CompanyId, BindField::Version], RESOURCE_WRITE_READ, []),
    plan!(RD_GUARD_INDEPENDENT_RECOMMENDATION, CATEGORY_COMMAND_SOURCES, "productionCommandSources.guardIndependentRecommendation", SQL_GUARD_INDEPENDENT_RECOMMENDATION, [BindField::RecordId, BindField::Version, BindField::UserId], RESOURCE_WRITE_READ, []),
    plan!(RD_GUARD_CAPACITY_RESERVATION, CATEGORY_COMMAND_SOURCES, "productionCommandSources.guardCapacityReservation", SQL_GUARD_CAPACITY_RESERVATION, [BindField::ResourceId, BindField::WorkDate, BindField::Minutes, BindField::AvailableMinutes], RESOURCE_WRITE_READ, []),
    plan!(RD_GUARD_RESOURCE_VERSION, CATEGORY_RESOURCES, "resources.guardResourceVersion", SQL_GUARD_RESOURCE_VERSION, [BindField::ResourceId, BindField::CompanyId, BindField::BranchId, BindField::Version], RESOURCE_WRITE_READ, []),
    plan!(RD_GUARD_NO_ACTIVE_ALLOCATION, CATEGORY_RESOURCES, "resources.guardNoActiveAllocation", SQL_GUARD_NO_ACTIVE_ALLOCATION, [BindField::ResourceId], RESOURCE_WRITE_READ, []),
    plan!(RD_GUARD_ACTIVE_RESOURCE_VERSION, CATEGORY_RESOURCES, "resources.guardActiveResourceVersion", SQL_GUARD_ACTIVE_RESOURCE_VERSION, [BindField::ResourceId, BindField::CompanyId, BindField::Version, BindField::BranchId, BindField::BranchId], RESOURCE_WRITE_READ, []),
    plan!(RD_GUARD_CALENDAR_VERSION, CATEGORY_RESOURCES, "resources.guardCalendarVersion", SQL_GUARD_CALENDAR_VERSION, [BindField::ResourceId, BindField::WorkDate, BindField::Version], RESOURCE_WRITE_READ, []),
    plan!(RD_GUARD_RELEASED_CAPACITY, CATEGORY_RESOURCES, "resources.guardReleasedCapacity", SQL_GUARD_RELEASED_CAPACITY, [BindField::ResourceId, BindField::WorkDate, BindField::AvailableMinutes], RESOURCE_WRITE_READ, []),
    plan!(RD_GUARD_ALLOCATED_RESOURCE_VERSION, CATEGORY_RESOURCES, "resources.guardAllocatedResourceVersion", SQL_GUARD_ALLOCATED_RESOURCE_VERSION, [BindField::ResourceId, BindField::CompanyId, BindField::Version], RESOURCE_WRITE_READ, []),
    plan!(RD_GUARD_ALLOCATED_CALENDAR_VERSION, CATEGORY_RESOURCES, "resources.guardAllocatedCalendarVersion", SQL_GUARD_ALLOCATED_CALENDAR_VERSION, [BindField::ResourceId, BindField::WorkDate, BindField::Version], RESOURCE_WRITE_READ, []),
];

/// r3 fixed tail reads. They are caller-unit statements like [`PLANS`] but
/// retired later, so their parity is asserted by the r3 native tests rather
/// than the original 22-plan TypeScript oracle.
pub const TAIL_PLANS: &[ReadPlan] = &[
    plan!(RD_ATTACHMENT_SCENARIO_DESCRIPTOR, CATEGORY_ATTACHMENTS, "policyPlanningFacts.readDescriptor", SQL_ATTACHMENT_SCENARIO_DESCRIPTOR, [BindField::RecordId, BindField::CompanyId], READ, []),
    plan!(RD_ATTACHMENT_SCENARIO_OPERATIONAL, CATEGORY_ATTACHMENTS, "OperationalAttachmentPlanningFacts.readModuleScoped", SQL_ATTACHMENT_SCENARIO_OPERATIONAL, [BindField::RecordId, BindField::CompanyId], READ, []),
    plan!(RD_GUARD_ATTACHMENT_SCENARIO_VERSION, CATEGORY_ATTACHMENTS, "attachmentServicePlanningFacts.versionGuard", SQL_GUARD_ATTACHMENT_SCENARIO_VERSION, [BindField::RecordId, BindField::CompanyId, BindField::Version], RESOURCE_WRITE_READ, []),
    plan!(RD_CAPACITY_OPERATIONS, CATEGORY_CAPACITY, "calculateProductionCapacity.operations", SQL_CAPACITY_OPERATIONS, [BindField::SpecificationId, BindField::CompanyId], READ, ["manufacturing_specification_operations o"]),
    plan!(RD_CAPACITY_CALENDAR, CATEGORY_CAPACITY, "calculateProductionCapacity.calendar", SQL_CAPACITY_CALENDAR, [BindField::ResourceId, BindField::WorkDate], READ, []),
    plan!(RD_CAPACITY_ALLOCATED_MINUTES, CATEGORY_CAPACITY, "calculateProductionCapacity.allocatedMinutes", SQL_CAPACITY_ALLOCATED_MINUTES, [BindField::ResourceId, BindField::WorkDate], READ, []),
    plan!(RD_PACKAGE_OBLIGATIONS, CATEGORY_PACKAGES, "manufacturingPlanningPackageObligations", SQL_PACKAGE_OBLIGATIONS, [BindField::CompanyId, BindField::Full], READ, []),
    plan!(RD_EXEC_METRIC_SHORTAGE_OPEN_MONTH, CATEGORY_EXECUTIVE_METRICS, "readExecutiveMetricProjection.planning-shortage-scenarios:open:month", SQL_EXEC_METRIC_SHORTAGE_OPEN_MONTH, [BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::From, BindField::To], READ, []),
    plan!(RD_EXEC_METRIC_SHORTAGE_OPEN_STATUS, CATEGORY_EXECUTIVE_METRICS, "readExecutiveMetricProjection.planning-shortage-scenarios:open:status", SQL_EXEC_METRIC_SHORTAGE_OPEN_STATUS, [BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::From, BindField::To], READ, []),
    plan!(RD_EXEC_METRIC_SHORTAGE_OPEN_BRANCH, CATEGORY_EXECUTIVE_METRICS, "readExecutiveMetricProjection.planning-shortage-scenarios:open:branch", SQL_EXEC_METRIC_SHORTAGE_OPEN_BRANCH, [BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::From, BindField::To], READ, []),
    plan!(RD_EXEC_METRIC_PROPOSED_RECOMMENDATIONS_OPEN_MONTH, CATEGORY_EXECUTIVE_METRICS, "readExecutiveMetricProjection.proposed-planning-recommendations:open:month", SQL_EXEC_METRIC_PROPOSED_RECOMMENDATIONS_OPEN_MONTH, [BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::From, BindField::To], READ, []),
    plan!(RD_EXEC_METRIC_PROPOSED_RECOMMENDATIONS_OPEN_STATUS, CATEGORY_EXECUTIVE_METRICS, "readExecutiveMetricProjection.proposed-planning-recommendations:open:status", SQL_EXEC_METRIC_PROPOSED_RECOMMENDATIONS_OPEN_STATUS, [BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::From, BindField::To], READ, []),
    plan!(RD_EXEC_METRIC_PROPOSED_RECOMMENDATIONS_OPEN_BRANCH, CATEGORY_EXECUTIVE_METRICS, "readExecutiveMetricProjection.proposed-planning-recommendations:open:branch", SQL_EXEC_METRIC_PROPOSED_RECOMMENDATIONS_OPEN_BRANCH, [BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::From, BindField::To], READ, []),
    plan!(RD_EXEC_METRIC_CAPACITY_FEASIBLE_RECOMMENDATIONS_OPEN_MONTH, CATEGORY_EXECUTIVE_METRICS, "readExecutiveMetricProjection.capacity-feasible-recommendations:open:month", SQL_EXEC_METRIC_CAPACITY_FEASIBLE_RECOMMENDATIONS_OPEN_MONTH, [BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::From, BindField::To], READ, []),
    plan!(RD_EXEC_METRIC_CAPACITY_FEASIBLE_RECOMMENDATIONS_OPEN_STATUS, CATEGORY_EXECUTIVE_METRICS, "readExecutiveMetricProjection.capacity-feasible-recommendations:open:status", SQL_EXEC_METRIC_CAPACITY_FEASIBLE_RECOMMENDATIONS_OPEN_STATUS, [BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::From, BindField::To], READ, []),
    plan!(RD_EXEC_METRIC_CAPACITY_FEASIBLE_RECOMMENDATIONS_OPEN_BRANCH, CATEGORY_EXECUTIVE_METRICS, "readExecutiveMetricProjection.capacity-feasible-recommendations:open:branch", SQL_EXEC_METRIC_CAPACITY_FEASIBLE_RECOMMENDATIONS_OPEN_BRANCH, [BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::From, BindField::To], READ, []),
    plan!(RD_EXEC_METRIC_SHORTAGE_ENFORCED_MONTH, CATEGORY_EXECUTIVE_METRICS, "readExecutiveMetricProjection.planning-shortage-scenarios:enforced:month", SQL_EXEC_METRIC_SHORTAGE_ENFORCED_MONTH, [BindField::DepartmentId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::From, BindField::To], READ, []),
    plan!(RD_EXEC_METRIC_SHORTAGE_ENFORCED_STATUS, CATEGORY_EXECUTIVE_METRICS, "readExecutiveMetricProjection.planning-shortage-scenarios:enforced:status", SQL_EXEC_METRIC_SHORTAGE_ENFORCED_STATUS, [BindField::DepartmentId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::From, BindField::To], READ, []),
    plan!(RD_EXEC_METRIC_SHORTAGE_ENFORCED_BRANCH, CATEGORY_EXECUTIVE_METRICS, "readExecutiveMetricProjection.planning-shortage-scenarios:enforced:branch", SQL_EXEC_METRIC_SHORTAGE_ENFORCED_BRANCH, [BindField::DepartmentId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::From, BindField::To], READ, []),
    plan!(RD_EXEC_METRIC_PROPOSED_RECOMMENDATIONS_ENFORCED_MONTH, CATEGORY_EXECUTIVE_METRICS, "readExecutiveMetricProjection.proposed-planning-recommendations:enforced:month", SQL_EXEC_METRIC_PROPOSED_RECOMMENDATIONS_ENFORCED_MONTH, [BindField::DepartmentId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::From, BindField::To], READ, []),
    plan!(RD_EXEC_METRIC_PROPOSED_RECOMMENDATIONS_ENFORCED_STATUS, CATEGORY_EXECUTIVE_METRICS, "readExecutiveMetricProjection.proposed-planning-recommendations:enforced:status", SQL_EXEC_METRIC_PROPOSED_RECOMMENDATIONS_ENFORCED_STATUS, [BindField::DepartmentId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::From, BindField::To], READ, []),
    plan!(RD_EXEC_METRIC_PROPOSED_RECOMMENDATIONS_ENFORCED_BRANCH, CATEGORY_EXECUTIVE_METRICS, "readExecutiveMetricProjection.proposed-planning-recommendations:enforced:branch", SQL_EXEC_METRIC_PROPOSED_RECOMMENDATIONS_ENFORCED_BRANCH, [BindField::DepartmentId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::From, BindField::To], READ, []),
    plan!(RD_EXEC_METRIC_CAPACITY_FEASIBLE_RECOMMENDATIONS_ENFORCED_MONTH, CATEGORY_EXECUTIVE_METRICS, "readExecutiveMetricProjection.capacity-feasible-recommendations:enforced:month", SQL_EXEC_METRIC_CAPACITY_FEASIBLE_RECOMMENDATIONS_ENFORCED_MONTH, [BindField::DepartmentId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::From, BindField::To], READ, []),
    plan!(RD_EXEC_METRIC_CAPACITY_FEASIBLE_RECOMMENDATIONS_ENFORCED_STATUS, CATEGORY_EXECUTIVE_METRICS, "readExecutiveMetricProjection.capacity-feasible-recommendations:enforced:status", SQL_EXEC_METRIC_CAPACITY_FEASIBLE_RECOMMENDATIONS_ENFORCED_STATUS, [BindField::DepartmentId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::From, BindField::To], READ, []),
    plan!(RD_EXEC_METRIC_CAPACITY_FEASIBLE_RECOMMENDATIONS_ENFORCED_BRANCH, CATEGORY_EXECUTIVE_METRICS, "readExecutiveMetricProjection.capacity-feasible-recommendations:enforced:branch", SQL_EXEC_METRIC_CAPACITY_FEASIBLE_RECOMMENDATIONS_ENFORCED_BRANCH, [BindField::DepartmentId, BindField::AssignmentId, BindField::UserId, BindField::Role, BindField::CompanyId, BindField::BranchId, BindField::BranchId, BindField::From, BindField::To], READ, []),
    plan!(RD_ATTACHMENT_SCENARIO_SOURCE, CATEGORY_ATTACHMENTS, "planningAttachmentScenarioSourceRows", SQL_ATTACHMENT_SCENARIO_SOURCE, [], READ, []),
    plan!(RD_ATTACHMENT_RECOMMENDATION_SOURCE, CATEGORY_ATTACHMENTS, "planningAttachmentRecommendationSourceRows", SQL_ATTACHMENT_RECOMMENDATION_SOURCE, [], READ, []),
    plan!(RD_PURCHASE_SCENARIO_SOURCE, CATEGORY_PURCHASES, "planningPurchaseScenarioRows", SQL_PURCHASE_SCENARIO_SOURCE, [], READ, []),
    plan!(RD_PURCHASE_RECOMMENDATION_SOURCE, CATEGORY_PURCHASES, "planningPurchaseRecommendationRows", SQL_PURCHASE_RECOMMENDATION_SOURCE, [], READ, []),
    plan!(RD_PURCHASE_RESOURCE_SOURCE, CATEGORY_PURCHASES, "planningPurchaseResourceRows", SQL_PURCHASE_RESOURCE_SOURCE, [], READ, []),
];

/// One fixed optimistic version step owned by the Planning attachment facts.
/// The plan is served by the same caller-unit plan route and executed by the
/// caller inside its open unit; the route itself never executes or commits.
pub const WRITE_PLANS: &[ReadPlan] = &[plan!(
    WR_ATTACHMENT_SCENARIO_VERSION_STEP,
    CATEGORY_ATTACHMENTS,
    "attachmentServicePlanningFacts.versionStep",
    SQL_WRITE_ATTACHMENT_SCENARIO_VERSION_STEP,
    [
        BindField::Now,
        BindField::RecordId,
        BindField::CompanyId,
        BindField::Version
    ],
    RESOURCE_WRITE_READ,
    []
)];

/// Resolve a registered read, tail read or version-step kind. Unknown kinds are
/// rejected at planning time; they never cause a live read to fail or fall back
/// to a status marker.
pub fn plan(kind: &str) -> Option<&'static ReadPlan> {
    PLANS
        .iter()
        .chain(TAIL_PLANS)
        .chain(WRITE_PLANS)
        .find(|entry| entry.kind == kind)
}

/// Byte-exact registered statement for one executive-metric executed read.
/// `metric` is one of the three MetricIds, `shape` is `month`, `status` or
/// `branch`, and `enforced` selects the purchased-source variant (whose first
/// four binds are the actor department, assignment, user and role scope).
/// The lane-36 executed adapter rebinds `?` to positional form; this registry
/// stays the cutover oracle for all eighteen variants.
pub fn exec_metric_sql(metric: &str, shape: &str, enforced: bool) -> Option<&'static str> {
    Some(match (metric, shape, enforced) {
        ("planning-shortage-scenarios", "month", false) => SQL_EXEC_METRIC_SHORTAGE_OPEN_MONTH,
        ("planning-shortage-scenarios", "status", false) => SQL_EXEC_METRIC_SHORTAGE_OPEN_STATUS,
        ("planning-shortage-scenarios", "branch", false) => SQL_EXEC_METRIC_SHORTAGE_OPEN_BRANCH,
        ("proposed-planning-recommendations", "month", false) => {
            SQL_EXEC_METRIC_PROPOSED_RECOMMENDATIONS_OPEN_MONTH
        }
        ("proposed-planning-recommendations", "status", false) => {
            SQL_EXEC_METRIC_PROPOSED_RECOMMENDATIONS_OPEN_STATUS
        }
        ("proposed-planning-recommendations", "branch", false) => {
            SQL_EXEC_METRIC_PROPOSED_RECOMMENDATIONS_OPEN_BRANCH
        }
        ("capacity-feasible-recommendations", "month", false) => {
            SQL_EXEC_METRIC_CAPACITY_FEASIBLE_RECOMMENDATIONS_OPEN_MONTH
        }
        ("capacity-feasible-recommendations", "status", false) => {
            SQL_EXEC_METRIC_CAPACITY_FEASIBLE_RECOMMENDATIONS_OPEN_STATUS
        }
        ("capacity-feasible-recommendations", "branch", false) => {
            SQL_EXEC_METRIC_CAPACITY_FEASIBLE_RECOMMENDATIONS_OPEN_BRANCH
        }
        ("planning-shortage-scenarios", "month", true) => SQL_EXEC_METRIC_SHORTAGE_ENFORCED_MONTH,
        ("planning-shortage-scenarios", "status", true) => SQL_EXEC_METRIC_SHORTAGE_ENFORCED_STATUS,
        ("planning-shortage-scenarios", "branch", true) => SQL_EXEC_METRIC_SHORTAGE_ENFORCED_BRANCH,
        ("proposed-planning-recommendations", "month", true) => {
            SQL_EXEC_METRIC_PROPOSED_RECOMMENDATIONS_ENFORCED_MONTH
        }
        ("proposed-planning-recommendations", "status", true) => {
            SQL_EXEC_METRIC_PROPOSED_RECOMMENDATIONS_ENFORCED_STATUS
        }
        ("proposed-planning-recommendations", "branch", true) => {
            SQL_EXEC_METRIC_PROPOSED_RECOMMENDATIONS_ENFORCED_BRANCH
        }
        ("capacity-feasible-recommendations", "month", true) => {
            SQL_EXEC_METRIC_CAPACITY_FEASIBLE_RECOMMENDATIONS_ENFORCED_MONTH
        }
        ("capacity-feasible-recommendations", "status", true) => {
            SQL_EXEC_METRIC_CAPACITY_FEASIBLE_RECOMMENDATIONS_ENFORCED_STATUS
        }
        ("capacity-feasible-recommendations", "branch", true) => {
            SQL_EXEC_METRIC_CAPACITY_FEASIBLE_RECOMMENDATIONS_ENFORCED_BRANCH
        }
        _ => return None,
    })
}

pub fn is_owner_read(kind: &str) -> bool {
    PLANS.iter().chain(TAIL_PLANS).any(|entry| entry.kind == kind)
}

pub fn kinds() -> impl Iterator<Item = &'static str> {
    PLANS.iter().map(|entry| entry.kind)
}

pub fn tail_kinds() -> impl Iterator<Item = &'static str> {
    TAIL_PLANS.iter().map(|entry| entry.kind)
}

pub fn write_kinds() -> impl Iterator<Item = &'static str> {
    WRITE_PLANS.iter().map(|entry| entry.kind)
}

/// Invalid-kind validation error for a future native owner-read transport.
pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "PLANNING_READ_SOURCE_INVALID",
        "Review the Planning owner read-source registry.",
    )
}

/// Remove whitespace so TypeScript template indentation cannot change token
/// identity when a retained literal is compared to a registered statement.
pub fn norm(value: &str) -> String {
    value.chars().filter(|c| !c.is_whitespace()).collect()
}

/// Count `?` bind placeholders, ignoring `?` inside single-quoted literals
/// such as the retained jsonpath `'$[*] ? (@.shortageMilli > 0)'`.
pub fn placeholder_count(sql: &str) -> usize {
    let mut count = 0;
    let mut quoted = false;
    let mut chars = sql.chars().peekable();
    while let Some(ch) = chars.next() {
        if quoted {
            if ch == '\'' {
                if chars.peek() == Some(&'\'') {
                    chars.next();
                } else {
                    quoted = false;
                }
            }
        } else if ch == '\'' {
            quoted = true;
        } else if ch == '?' {
            count += 1;
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    // W304: the retained TS helpers were deleted; their lane-36 call sites
    // and guard kinds now live inline in adapters/scenarios.ts.
    const TS_COMMANDS: &str = include_str!("../adapters/scenarios.ts");
    const TS_RESOURCES: &str = include_str!("../adapters/scenarios.ts");
    const NATIVE_RESOURCES: &str = include_str!("../resources/resources.rs");
    const TS_MFG_PROJECTION: &str = r##"/** Owner-native joined facts retain the caller's single SQL snapshot and transaction. */export const productionReadProjection={
  "scenarioSpecification": "JOIN manufacturing_specifications s ON s.id=p.specification_id",
  "executiveSpecification": "LEFT JOIN manufacturing_specifications spec ON spec.id=s.specification_id AND spec.company_id=s.company_id",
  "materialSpecification": "JOIN manufacturing_specification_lines ml ON ml.product_id=l.product_id",
  "routingOperations": "FROM manufacturing_specification_operations o"
} as const;"##;
    // The retired TS projection modules were deleted owner-side; their exact
    // snapshot text stays here as the byte oracle, as with TS_MFG_PROJECTION.
    const TS_COM_PROJECTION: &str = r##"/** Owner-native joined facts retain the caller's single SQL snapshot and transaction. */ export const productionReadProjection = {
    "outputProduct": "JOIN commerce_products p ON p.id=s.output_product_id",
    "materialProduct": "JOIN commerce_products p ON p.id=l.product_id",
    "reservationProduct": "JOIN commerce_products p ON p.id=r.product_id",
    "executiveOutput": "LEFT JOIN commerce_products output ON output.id=spec.output_product_id AND output.company_id=s.company_id",
    "executiveWarehouse": "LEFT JOIN commerce_warehouses w ON w.id=s.warehouse_id AND w.company_id=s.company_id",
    "executiveShortageProduct": "LEFT JOIN commerce_products p ON p.id=entry.value->>'productId' AND p.company_id=s.company_id",
    "chartSettings": "JOIN commerce_settings s ON s.chart_id=a.chart_id"
} as const;"##;
    const TS_ORG_PROJECTION: &str = r##"/** Owner-native joined facts retain the caller's single SQL snapshot and transaction. */export const productionReadProjection={
  "executiveBranch": "LEFT JOIN organization_nodes branch ON branch.id=s.branch_id AND branch.company_id=s.company_id"
} as const;"##;
    /// Retired kinds are owner-native: their retired TS SQL is gone, so the
    /// byte oracle is the exact statement in the native Postgres adapter.
    const NATIVE_POSTGRES: &str = include_str!("../native-lane-36/native_lane_36/postgres.rs");

    /// Translate the registry's `?` markers to the native driver's positional
    /// form, leaving the `?` inside the retained jsonpath literal untouched.
    fn native_binds(sql: &str) -> String {
        let mut out = String::with_capacity(sql.len());
        let mut quoted = false;
        let mut index = 0usize;
        let mut chars = sql.chars().peekable();
        while let Some(ch) = chars.next() {
            if quoted {
                out.push(ch);
                if ch == '\'' {
                    if chars.peek() == Some(&'\'') {
                        out.push(chars.next().unwrap());
                    } else {
                        quoted = false;
                    }
                }
            } else if ch == '\'' {
                quoted = true;
                out.push(ch);
            } else if ch == '?' {
                index += 1;
                out.push('$');
                out.push_str(&index.to_string());
            } else {
                out.push(ch);
            }
        }
        out
    }

    #[test]
    fn closed_registry_of_sixteen_caller_unit_reads() {
        assert_eq!(PLANS.len(), 16);
        assert_eq!(kinds().count(), 16);
        for kind in kinds() {
            assert!(plan(kind).is_some(), "{kind}");
            assert!(is_owner_read(kind), "{kind}");
        }
        assert_eq!(
            kinds().collect::<std::collections::BTreeSet<_>>().len(),
            16,
            "read kinds must be unique"
        );
        assert_eq!(plan("bogus.read"), None);
        assert!(!is_owner_read("scenario-prune"));
    }

    #[test]
    fn r3_tail_registry_is_closed_and_exact() {
        assert_eq!(TAIL_PLANS.len(), 30);
        assert_eq!(WRITE_PLANS.len(), 1);
        for kind in tail_kinds() {
            assert!(plan(kind).is_some(), "{kind}");
            assert!(is_owner_read(kind), "{kind}");
            assert_eq!(kinds().filter(|registered| *registered == kind).count(), 0);
        }
        let step = plan(WR_ATTACHMENT_SCENARIO_VERSION_STEP).expect("version step");
        assert_eq!(
            step.sql,
            "UPDATE planning_scenarios SET version=version+1,updated_at=? WHERE id=? AND company_id=? AND version=?"
        );
        assert_eq!(
            step.binds,
            &[
                BindField::Now,
                BindField::RecordId,
                BindField::CompanyId,
                BindField::Version
            ]
        );
        assert!(!is_owner_read(WR_ATTACHMENT_SCENARIO_VERSION_STEP));
        let guard = plan(RD_GUARD_ATTACHMENT_SCENARIO_VERSION).expect("version guard");
        assert_eq!(
            guard.sql,
            "EXISTS(SELECT 1 FROM planning_scenarios WHERE id=? AND company_id=? AND version=?)"
        );
        assert_eq!(
            guard.binds,
            &[BindField::RecordId, BindField::CompanyId, BindField::Version]
        );
        assert!(is_owner_read(RD_GUARD_ATTACHMENT_SCENARIO_VERSION));
        assert!(plan("bogus.tail").is_none());
    }

    #[test]
    fn r3_tail_reads_are_select_only_and_disclose_cross_owner_fragments() {
        for entry in TAIL_PLANS {
            assert!(
                entry.sql.starts_with("SELECT ")
                    || entry.sql.starts_with("WITH ")
                    || entry.sql.starts_with("EXISTS("),
                "{}: {}",
                entry.kind,
                entry.sql
            );
            for banned in ["INSERT ", "UPDATE ", "DELETE ", "FOR UPDATE", "LOCK TABLE"] {
                assert!(!entry.sql.contains(banned), "{} contains {banned}", entry.kind);
            }
            assert_eq!(
                placeholder_count(entry.sql),
                entry.binds.len(),
                "{} bind count",
                entry.kind
            );
            assert!(entry.authority.contains("records.read"), "{}", entry.kind);
            for fragment in entry.cross_owner {
                assert!(
                    FRAGMENTS.iter().any(|item| item.sql == *fragment),
                    "{} undisclosed fragment {fragment}",
                    entry.kind
                );
                assert!(entry.sql.contains(fragment), "{} missing {fragment}", entry.kind);
            }
        }
        assert_eq!(
            plan(RD_CAPACITY_OPERATIONS).unwrap().sql,
            concat!(
                "SELECT o.*,r.version resource_version,r.status,r.daily_minutes,r.work_weekdays_json,r.branch_id ",
                "FROM manufacturing_specification_operations o ",
                "JOIN production_resources r ON r.id=o.resource_id ",
                "WHERE o.specification_id=? AND r.company_id=? ORDER BY o.ordinal"
            )
        );
        assert_eq!(
            plan(RD_PACKAGE_OBLIGATIONS).unwrap().sql,
            SQL_PACKAGE_OBLIGATIONS
        );
    }

    #[test]
    fn every_plan_is_select_only_with_exact_bind_count() {
        for entry in PLANS {
            let statement = entry.sql;
            assert!(
                statement.starts_with("SELECT ") || statement.starts_with("EXISTS(")
                    || statement.starts_with("NOT EXISTS(")
                    || statement.starts_with("COALESCE("),
                "{}: {statement}",
                entry.kind
            );
            for banned in [
                "INSERT ", "UPDATE ", "DELETE ", "FOR UPDATE", "503", "UNAVAILABLE",
            ] {
                assert!(!statement.contains(banned), "{} contains {banned}", entry.kind);
            }
            assert_eq!(
                placeholder_count(statement),
                entry.binds.len(),
                "{} bind count",
                entry.kind
            );
        }
    }

    #[test]
    fn every_plan_carries_authority_and_cross_owner_disclosure() {
        for entry in PLANS {
            assert!(!entry.caller.is_empty(), "{}", entry.kind);
            assert!(entry.authority.contains("records.read"), "{}", entry.kind);
            for fragment in entry.cross_owner {
                assert!(
                    FRAGMENTS.iter().any(|item| item.sql == *fragment),
                    "{} undisclosed fragment {fragment}",
                    entry.kind
                );
                assert!(
                    entry.sql.contains(fragment),
                    "{} missing {fragment}",
                    entry.kind
                );
            }
        }
    }

    #[test]
    fn executive_statements_keep_sql_token_separators() {
        // Whitespace-removing source parity cannot catch a missing space
        // between concatenated SQL tokens; PostgreSQL can.
        for statement in [
            executive::SHORTAGE_EXEC_SQL,
            executive::PROPOSED_EXEC_SQL,
            executive::CAPACITY_EXEC_SQL,
        ] {
            assert!(statement.contains("shortage_count FROM jsonb_array_elements("));
            assert!(statement.contains("AS entry(value) LEFT JOIN commerce_products"));
            assert!(statement.contains(") shortage ON TRUE WHERE "));
        }
        assert!(
            executive::SHORTAGE_EXEC_SQL.contains("'$[*] ? (@.shortageMilli > 0)'")
        );
    }

    #[test]
    fn cross_owner_fragments_match_their_owner_sources() {
        for fragment in FRAGMENTS {
            let source = match fragment.source {
                "server-manufacturing/production-read-projections" => TS_MFG_PROJECTION,
                "server-commerce/production-read-projections" => TS_COM_PROJECTION,
                "server-organization/production-read-projections" => TS_ORG_PROJECTION,
                other => panic!("unknown fragment source {other}"),
            };
            assert!(
                norm(source).contains(&norm(fragment.sql)),
                "{}: fragment missing from owner source",
                fragment.name
            );
        }
    }

    /// Kinds whose literal is assembled by a TS builder at call time rather
    /// than written as one contiguous statement. The builder argument (or the
    /// native call site) is the surviving source authority.
    fn folded_authority(kind: &str) -> Option<&'static str> {
        Some(match kind {
            RD_RECOMMENDATIONS => "nativePlanningLane36Recommendations(companyId,branchId)",
            RD_GUARD_INDEPENDENT_RECOMMENDATION => {
                "'command-sources.guard-independent-recommendation'"
            }
            RD_GUARD_ROUTING_RESOURCE => {
                "'command-sources.guard-routing-resource'"
            }
            RD_GUARD_COMPARISON => {
                "'command-sources.guard-comparison'"
            }
            RD_GUARD_UNRELEASED_SCENARIO => {
                "'command-sources.guard-unreleased-scenario'"
            }
            RD_GUARD_CAPACITY_RESERVATION => {
                "'command-sources.guard-capacity-reservation'"
            }
            RD_GUARD_RESOURCE_VERSION => "'resources.guard-resource-version'",
            RD_GUARD_NO_ACTIVE_ALLOCATION => "'resources.guard-no-active-allocation'",
            RD_GUARD_ACTIVE_RESOURCE_VERSION => {
                "'resources.guard-active-resource-version'"
            }
            RD_GUARD_CALENDAR_VERSION => "'resources.guard-calendar-version'",
            RD_GUARD_RELEASED_CAPACITY => "'resources.guard-released-capacity'",
            RD_GUARD_ALLOCATED_RESOURCE_VERSION => {
                "'resources.guard-allocated-resource-version'"
            }
            RD_GUARD_ALLOCATED_CALENDAR_VERSION => {
                "'resources.guard-allocated-calendar-version'"
            }
            _ => return None,
        })
    }

    #[test]
    fn exec_metric_sql_covers_all_eighteen_variants_with_exact_binds() {
        let metrics = [
            "planning-shortage-scenarios",
            "proposed-planning-recommendations",
            "capacity-feasible-recommendations",
        ];
        for enforced in [false, true] {
            for metric in metrics {
                for shape in ["month", "status", "branch"] {
                    let sql = exec_metric_sql(metric, shape, enforced)
                        .unwrap_or_else(|| panic!("{metric} {shape} {enforced}"));
                    assert_eq!(
                        placeholder_count(sql),
                        if enforced { 9 } else { 5 },
                        "{metric} {shape} {enforced}"
                    );
                    assert!(sql.starts_with("SELECT "), "{metric} {shape}");
                    assert!(sql.contains("count(*)::text value"), "{metric} {shape}");
                }
            }
        }
        assert_eq!(exec_metric_sql("bogus", "month", false), None);
        assert_eq!(exec_metric_sql("planning-shortage-scenarios", "default", false), None);
        // The accessor statement is the registered plan statement.
        assert_eq!(
            exec_metric_sql("planning-shortage-scenarios", "month", false),
            Some(
                plan(RD_EXEC_METRIC_SHORTAGE_OPEN_MONTH)
                    .unwrap()
                    .sql
            )
        );
        assert_eq!(
            exec_metric_sql("capacity-feasible-recommendations", "branch", true),
            Some(
                plan(RD_EXEC_METRIC_CAPACITY_FEASIBLE_RECOMMENDATIONS_ENFORCED_BRANCH)
                    .unwrap()
                    .sql
            )
        );
    }

    #[test]
    fn byte_parity_with_retained_typescript_statements() {
        let mut missing = Vec::new();
        let ts = norm(TS_COMMANDS);
        for entry in PLANS {
            let expected = if entry.category == CATEGORY_RESOURCES {
                norm(TS_RESOURCES)
            } else {
                ts.clone()
            };
            if entry.category == CATEGORY_RESOURCES {
                // W304: save-path guards are native in adapters/resources.rs;
                // the allocated guards retained in scenarios.ts fall through
                // to the folded TS needle below when absent there. Native
                // sites use line-continuation backslashes, `SELECT EXISTS`
                // for `NOT EXISTS` (negated in Rust code) and compare a
                // COALESCE version in Rust instead of `=?` in SQL.
                let haystack = norm(NATIVE_RESOURCES).replace('\\', "");
                let native = norm(&native_binds(entry.sql));
                let folded = native.strip_prefix("NOT").unwrap_or(&native);
                let compared = match folded.rsplit_once('=') {
                    Some((head, tail)) if tail.starts_with('$') => head,
                    _ => folded,
                };
                if haystack.contains(&native)
                    || haystack.contains(folded)
                    || haystack.contains(compared)
                {
                    continue;
                }
            }
            if matches!(entry.kind, RD_SCENARIOS | RD_RESOURCES | RD_CALENDAR) {
                // These statements are written literally in the native
                // adapter and must carry the registered SQL exactly.
                let native = norm(&native_binds(entry.sql));
                assert!(
                    norm(NATIVE_POSTGRES).contains(&native),
                    "{}: registered SQL missing from native owner statement\n{native}",
                    entry.kind
                );
                continue;
            }
            let needles = {
                let mut value = entry.sql.to_owned();
                for fragment in FRAGMENTS {
                    value = value.replace(fragment.sql, fragment.token);
                }
                vec![norm(&value)]
            };
            let needles = match folded_authority(entry.kind) {
                Some(fragment) => vec![norm(fragment)],
                None => needles,
            };
            for needle in needles {
                if !expected.contains(&needle) {
                    missing.push(format!("{} (needed {needle})", entry.kind));
                }
            }
        }
        assert!(missing.is_empty(), "TS source authority missing: {}", missing.join(" | "));
        // Both eligibility branches are now closed native scope facts, asserted
        // by the lane-36 domain and Postgres tests rather than TS literals.
        // The assembled statement really is built from the registered pieces.
        assert!(executive::SHORTAGE_EXEC_SQL.contains(executive::SOURCE_JOINS));
        assert!(executive::SHORTAGE_EXEC_SQL.contains(executive::SHORTAGE_SQL));
    }
}
