//! Pure domain for the owner-local Assets executive metrics.
//!
//! This is the closed table and selection logic retired from the
//! TypeScript `metric-purchases` and `executive-metric-projections`
//! adapters: the six metric ids, their module/table/capability facts, the
//! open-or-enforced source kind, and the collapsed executive breakdown
//! kind. No I/O, session, purchase or SQL execution lives here; the
//! application layer resolves those facts and the Postgres adapter runs
//! the registered statements from `public::native_read`.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// Metric source rows retired from the TypeScript `assetMetricSource`
/// composition (lane 915). Open mode is the fixed all-rows projection;
/// enforced mode is the metric-clock CTE over current assignment authority
/// and the history purchase predicate, per source table.
pub const RD_METRIC_SOURCE_OPEN_ASSETS: &str = "asset-metric-source-open-operational-assets";
pub const RD_METRIC_SOURCE_OPEN_WORK: &str = "asset-metric-source-open-maintenance-work";
pub const RD_METRIC_SOURCE_ENFORCED_ASSETS: &str = "asset-metric-source-enforced-operational-assets";
pub const RD_METRIC_SOURCE_ENFORCED_WORK: &str = "asset-metric-source-enforced-maintenance-work";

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

/// The six metric ids the retained TypeScript `assetMetricSource` accepts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AssetMetricId {
    ActiveAssets,
    AssetConditionLocation,
    AssetRetirements,
    OpenWorkOrders,
    BlockedMaintenance,
    AssetDowntime,
}

/// Owner table a metric source reads.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MetricTable {
    OperationalAssets,
    MaintenanceWorkOrders,
}

impl MetricTable {
    pub fn table_name(self) -> &'static str {
        match self {
            Self::OperationalAssets => "operational_assets",
            Self::MaintenanceWorkOrders => "maintenance_work_orders",
        }
    }
}

/// Fixed owner facts for one metric. `module` is the catalogue module the
/// actor must hold; `capability` is the purchased capability whose
/// history right gates the metric in enforced mode.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MetricDefinition {
    pub module: &'static str,
    pub table: MetricTable,
    pub capability: &'static str,
}

/// Retained TypeScript package enforcement mode for Assets.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EnforcementMode {
    Disabled,
    Shadow,
    Enforced,
}

impl AssetMetricId {
    pub const ALL: [Self; 6] = [
        Self::ActiveAssets,
        Self::AssetConditionLocation,
        Self::AssetRetirements,
        Self::OpenWorkOrders,
        Self::BlockedMaintenance,
        Self::AssetDowntime,
    ];

    pub fn parse(id: &str) -> Option<Self> {
        Some(match id {
            "active-assets" => Self::ActiveAssets,
            "asset-condition-location" => Self::AssetConditionLocation,
            "asset-retirements" => Self::AssetRetirements,
            "open-work-orders" => Self::OpenWorkOrders,
            "blocked-maintenance" => Self::BlockedMaintenance,
            "asset-downtime" => Self::AssetDowntime,
            _ => return None,
        })
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::ActiveAssets => "active-assets",
            Self::AssetConditionLocation => "asset-condition-location",
            Self::AssetRetirements => "asset-retirements",
            Self::OpenWorkOrders => "open-work-orders",
            Self::BlockedMaintenance => "blocked-maintenance",
            Self::AssetDowntime => "asset-downtime",
        }
    }

    pub fn definition(self) -> MetricDefinition {
        match self {
            Self::ActiveAssets | Self::AssetConditionLocation | Self::AssetRetirements => {
                MetricDefinition {
                    module: "assets",
                    table: MetricTable::OperationalAssets,
                    capability: "assets.register",
                }
            }
            Self::OpenWorkOrders | Self::BlockedMaintenance => MetricDefinition {
                module: "maintenance",
                table: MetricTable::MaintenanceWorkOrders,
                capability: "assets.maintenance",
            },
            Self::AssetDowntime => MetricDefinition {
                module: "maintenance",
                table: MetricTable::MaintenanceWorkOrders,
                capability: "assets.downtime",
            },
        }
    }

    /// The retained Assets executive projection handles only these three;
    /// every other accepted source metric plans no executive kind and
    /// fails closed in the bridge, exactly as the TypeScript dispatch did.
    pub fn has_executive_projection(self) -> bool {
        matches!(
            self,
            Self::ActiveAssets | Self::AssetConditionLocation | Self::AssetRetirements
        )
    }
}

impl EnforcementMode {
    pub fn parse(mode: &str) -> Option<Self> {
        Some(match mode {
            "disabled" => Self::Disabled,
            "shadow" => Self::Shadow,
            "enforced" => Self::Enforced,
            _ => return None,
        })
    }

    pub fn is_enforced(self) -> bool {
        self == Self::Enforced
    }
}

/// Retained `METRIC_UNSUPPORTED` (422) for an id with no owner source.
pub fn metric_unsupported() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "METRIC_UNSUPPORTED",
        "This Assets metric has no owner source.",
    )
}

/// Retained `METRIC_SOURCE_UNAVAILABLE` (403) when purchased history or
/// current source authority is missing in enforced mode.
pub fn metric_source_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "METRIC_SOURCE_UNAVAILABLE",
        "This metric requires purchased Assets history and current source authority.",
    )
}

/// Retained bridge failure for a dispatch with no registered kind (503).
pub fn read_plan_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ASSETS_READ_PLAN_INVALID",
        "Review the Assets owner read plan.",
    )
}

pub fn invalid_request() -> BusinessError {
    BusinessError::invalid(
        "ASSETS_METRIC_REQUEST_INVALID",
        "Use one unambiguous Assets metric request.",
    )
}

/// Enforced-mode history gate for one metric. Outside enforced mode the
/// retained TypeScript returned history for every metric; in enforced
/// mode current `records.read` authority, module access and the purchased
/// history right for the metric capability must all hold.
pub fn history_granted(
    enforced: bool,
    current_authority: bool,
    module_access: bool,
    purchased_history: bool,
) -> bool {
    !enforced || (current_authority && module_access && purchased_history)
}

/// Registered source kind for one metric definition. The enforced
/// variants carry the assignment witnesses and the history purchase
/// predicate; the open variants carry neither, exactly as the retired
/// TypeScript `assetMetricSource` planned them.
pub fn source_kind(definition: MetricDefinition, enforced: bool) -> &'static str {
    match (definition.table, enforced) {
        (MetricTable::OperationalAssets, true) => RD_METRIC_SOURCE_ENFORCED_ASSETS,
        (MetricTable::OperationalAssets, false) => RD_METRIC_SOURCE_OPEN_ASSETS,
        (MetricTable::MaintenanceWorkOrders, true) => RD_METRIC_SOURCE_ENFORCED_WORK,
        (MetricTable::MaintenanceWorkOrders, false) => RD_METRIC_SOURCE_OPEN_WORK,
    }
}

/// Registered executive kind for one handled metric. In-service collapses
/// every breakdown except branch and department onto the default;
/// retirements collapses month and default onto the default and every
/// other breakdown onto the retired-assets label. Unhandled metrics
/// return `None` and fail closed.
pub fn exec_kind(metric: AssetMetricId, enforced: bool, breakdown: &str) -> Option<&'static str> {
    Some(match (metric, enforced, breakdown) {
        (AssetMetricId::ActiveAssets | AssetMetricId::AssetConditionLocation, true, "branch") => {
            RD_EXEC_METRIC_IN_SERVICE_ENFORCED_BRANCH
        }
        (
            AssetMetricId::ActiveAssets | AssetMetricId::AssetConditionLocation,
            true,
            "department",
        ) => RD_EXEC_METRIC_IN_SERVICE_ENFORCED_DEPARTMENT,
        (AssetMetricId::ActiveAssets | AssetMetricId::AssetConditionLocation, true, _) => {
            RD_EXEC_METRIC_IN_SERVICE_ENFORCED_DEFAULT
        }
        (AssetMetricId::ActiveAssets | AssetMetricId::AssetConditionLocation, false, "branch") => {
            RD_EXEC_METRIC_IN_SERVICE_OPEN_BRANCH
        }
        (
            AssetMetricId::ActiveAssets | AssetMetricId::AssetConditionLocation,
            false,
            "department",
        ) => RD_EXEC_METRIC_IN_SERVICE_OPEN_DEPARTMENT,
        (AssetMetricId::ActiveAssets | AssetMetricId::AssetConditionLocation, false, _) => {
            RD_EXEC_METRIC_IN_SERVICE_OPEN_DEFAULT
        }
        (AssetMetricId::AssetRetirements, true, "branch") => {
            RD_EXEC_METRIC_RETIREMENTS_ENFORCED_BRANCH
        }
        (AssetMetricId::AssetRetirements, true, "month" | "default") => {
            RD_EXEC_METRIC_RETIREMENTS_ENFORCED_DEFAULT
        }
        (AssetMetricId::AssetRetirements, true, _) => {
            RD_EXEC_METRIC_RETIREMENTS_ENFORCED_RETIRED
        }
        (AssetMetricId::AssetRetirements, false, "branch") => {
            RD_EXEC_METRIC_RETIREMENTS_OPEN_BRANCH
        }
        (AssetMetricId::AssetRetirements, false, "month" | "default") => {
            RD_EXEC_METRIC_RETIREMENTS_OPEN_DEFAULT
        }
        (AssetMetricId::AssetRetirements, false, _) => RD_EXEC_METRIC_RETIREMENTS_OPEN_RETIRED,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_metric_table_matches_retained_typescript_definitions() {
        let expected = [
            ("active-assets", "assets", "operational_assets", "assets.register"),
            (
                "asset-condition-location",
                "assets",
                "operational_assets",
                "assets.register",
            ),
            ("asset-retirements", "assets", "operational_assets", "assets.register"),
            (
                "open-work-orders",
                "maintenance",
                "maintenance_work_orders",
                "assets.maintenance",
            ),
            (
                "blocked-maintenance",
                "maintenance",
                "maintenance_work_orders",
                "assets.maintenance",
            ),
            (
                "asset-downtime",
                "maintenance",
                "maintenance_work_orders",
                "assets.downtime",
            ),
        ];
        assert_eq!(AssetMetricId::ALL.len(), expected.len());
        for (metric, (id, module, table, capability)) in
            AssetMetricId::ALL.iter().zip(expected)
        {
            assert_eq!(metric.id(), id);
            assert_eq!(AssetMetricId::parse(id), Some(*metric));
            let definition = metric.definition();
            assert_eq!(definition.module, module, "{id}");
            assert_eq!(definition.table.table_name(), table, "{id}");
            assert_eq!(definition.capability, capability, "{id}");
        }
        assert_eq!(AssetMetricId::parse("unknown-metric"), None);
        assert_eq!(AssetMetricId::parse(""), None);
        assert_eq!(AssetMetricId::parse("ACTIVE-ASSETS"), None);
    }

    #[test]
    fn source_kind_selects_open_or_enforced_by_table() {
        for metric in AssetMetricId::ALL {
            let definition = metric.definition();
            let open = source_kind(definition, false);
            let enforced = source_kind(definition, true);
            assert_ne!(open, enforced, "{}", metric.id());
            match definition.table {
                MetricTable::OperationalAssets => {
                    assert_eq!(open, RD_METRIC_SOURCE_OPEN_ASSETS);
                    assert_eq!(enforced, RD_METRIC_SOURCE_ENFORCED_ASSETS);
                }
                MetricTable::MaintenanceWorkOrders => {
                    assert_eq!(open, RD_METRIC_SOURCE_OPEN_WORK);
                    assert_eq!(enforced, RD_METRIC_SOURCE_ENFORCED_WORK);
                }
            }
        }
    }

    #[test]
    fn exec_kind_collapses_breakdowns_exactly_as_retained_dispatch() {
        for metric in [AssetMetricId::ActiveAssets, AssetMetricId::AssetConditionLocation] {
            assert_eq!(
                exec_kind(metric, true, "branch"),
                Some(RD_EXEC_METRIC_IN_SERVICE_ENFORCED_BRANCH)
            );
            assert_eq!(
                exec_kind(metric, true, "department"),
                Some(RD_EXEC_METRIC_IN_SERVICE_ENFORCED_DEPARTMENT)
            );
            for other in ["month", "default", "status", ""] {
                assert_eq!(
                    exec_kind(metric, true, other),
                    Some(RD_EXEC_METRIC_IN_SERVICE_ENFORCED_DEFAULT),
                    "{other}"
                );
                assert_eq!(
                    exec_kind(metric, false, other),
                    Some(RD_EXEC_METRIC_IN_SERVICE_OPEN_DEFAULT),
                    "{other}"
                );
            }
            assert_eq!(
                exec_kind(metric, false, "branch"),
                Some(RD_EXEC_METRIC_IN_SERVICE_OPEN_BRANCH)
            );
            assert_eq!(
                exec_kind(metric, false, "department"),
                Some(RD_EXEC_METRIC_IN_SERVICE_OPEN_DEPARTMENT)
            );
        }
        assert_eq!(
            exec_kind(AssetMetricId::AssetRetirements, true, "branch"),
            Some(RD_EXEC_METRIC_RETIREMENTS_ENFORCED_BRANCH)
        );
        for collapsed in ["month", "default"] {
            assert_eq!(
                exec_kind(AssetMetricId::AssetRetirements, false, collapsed),
                Some(RD_EXEC_METRIC_RETIREMENTS_OPEN_DEFAULT),
                "{collapsed}"
            );
        }
        for retired in ["department", "status", ""] {
            assert_eq!(
                exec_kind(AssetMetricId::AssetRetirements, true, retired),
                Some(RD_EXEC_METRIC_RETIREMENTS_ENFORCED_RETIRED),
                "{retired}"
            );
            assert_eq!(
                exec_kind(AssetMetricId::AssetRetirements, false, retired),
                Some(RD_EXEC_METRIC_RETIREMENTS_OPEN_RETIRED),
                "{retired}"
            );
        }
        for metric in [
            AssetMetricId::OpenWorkOrders,
            AssetMetricId::BlockedMaintenance,
            AssetMetricId::AssetDowntime,
        ] {
            assert!(!metric.has_executive_projection());
            assert_eq!(exec_kind(metric, true, "branch"), None);
            assert_eq!(exec_kind(metric, false, "default"), None);
        }
    }

    #[test]
    fn history_gate_and_mode_parse_match_retained_rules() {
        assert!(history_granted(false, false, false, false));
        assert!(history_granted(true, true, true, true));
        assert!(!history_granted(true, false, true, true));
        assert!(!history_granted(true, true, false, true));
        assert!(!history_granted(true, true, true, false));
        assert_eq!(EnforcementMode::parse("disabled"), Some(EnforcementMode::Disabled));
        assert_eq!(EnforcementMode::parse("shadow"), Some(EnforcementMode::Shadow));
        assert_eq!(EnforcementMode::parse("enforced"), Some(EnforcementMode::Enforced));
        assert_eq!(EnforcementMode::parse("on"), None);
        assert!(EnforcementMode::Enforced.is_enforced());
        assert!(!EnforcementMode::Shadow.is_enforced());
    }

    #[test]
    fn retained_error_codes_and_kinds_are_exact() {
        let unsupported = metric_unsupported();
        assert_eq!(unsupported.code, "METRIC_UNSUPPORTED");
        assert_eq!(unsupported.kind, FailureKind::InvalidInput);
        let unavailable_error = metric_source_unavailable();
        assert_eq!(unavailable_error.code, "METRIC_SOURCE_UNAVAILABLE");
        assert_eq!(unavailable_error.kind, FailureKind::Forbidden);
        let plan = read_plan_invalid();
        assert_eq!(plan.code, "ASSETS_READ_PLAN_INVALID");
        assert_eq!(plan.kind, FailureKind::Unavailable);
    }
}

