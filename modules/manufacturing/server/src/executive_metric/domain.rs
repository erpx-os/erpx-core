use erpx_platform_shared_server::public::BusinessError;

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
pub const RD_METRIC_PRODUCTION_COST_BRANCH_ENFORCED: &str =
    "metric-production-cost-branch-enforced";
pub const RD_METRIC_PRODUCTION_COST_PRODUCT: &str = "metric-production-cost-product";
pub const RD_METRIC_PRODUCTION_COST_PRODUCT_ENFORCED: &str =
    "metric-production-cost-product-enforced";
pub const RD_METRIC_PRODUCTION_COST_WAREHOUSE: &str = "metric-production-cost-warehouse";
pub const RD_METRIC_PRODUCTION_COST_WAREHOUSE_ENFORCED: &str =
    "metric-production-cost-warehouse-enforced";
pub const RD_METRIC_PRODUCTION_COST_TOTAL: &str = "metric-production-cost-total";
pub const RD_METRIC_PRODUCTION_COST_TOTAL_ENFORCED: &str = "metric-production-cost-total-enforced";

pub const DAY_MS: i64 = 86_400_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MetricId {
    CompletedOrders,
    OrdersWithScrap,
    ProductionCost,
    PlanningShortageScenarios,
    ProposedPlanningRecommendations,
    CapacityFeasibleRecommendations,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MetricDefinition {
    pub module: &'static str,
    pub capabilities: &'static [&'static str],
}

impl MetricId {
    pub const ALL: [Self; 6] = [
        Self::CompletedOrders,
        Self::OrdersWithScrap,
        Self::ProductionCost,
        Self::PlanningShortageScenarios,
        Self::ProposedPlanningRecommendations,
        Self::CapacityFeasibleRecommendations,
    ];

    pub fn parse(id: &str) -> Option<Self> {
        Some(match id {
            "completed-manufacturing-orders" => Self::CompletedOrders,
            "manufacturing-orders-with-scrap" => Self::OrdersWithScrap,
            "production-cost" => Self::ProductionCost,
            "planning-shortage-scenarios" => Self::PlanningShortageScenarios,
            "proposed-planning-recommendations" => Self::ProposedPlanningRecommendations,
            "capacity-feasible-recommendations" => Self::CapacityFeasibleRecommendations,
            _ => return None,
        })
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::CompletedOrders => "completed-manufacturing-orders",
            Self::OrdersWithScrap => "manufacturing-orders-with-scrap",
            Self::ProductionCost => "production-cost",
            Self::PlanningShortageScenarios => "planning-shortage-scenarios",
            Self::ProposedPlanningRecommendations => "proposed-planning-recommendations",
            Self::CapacityFeasibleRecommendations => "capacity-feasible-recommendations",
        }
    }

    pub fn definition(self) -> MetricDefinition {
        source_definition(self.id())
    }

    pub fn has_executive_projection(self) -> bool {
        matches!(
            self,
            Self::CompletedOrders | Self::OrdersWithScrap | Self::ProductionCost
        )
    }
}

pub fn source_definition(id: &str) -> MetricDefinition {
    match id {
        "planning-shortage-scenarios"
        | "proposed-planning-recommendations"
        | "capacity-feasible-recommendations" => MetricDefinition {
            module: "planning",
            capabilities: &["planning.basic"],
        },
        "production-cost" => MetricDefinition {
            module: "manufacturing",
            capabilities: &["manufacturing.costs", "finance.production-costing"],
        },
        _ => MetricDefinition {
            module: "manufacturing",
            capabilities: &["manufacturing.execution"],
        },
    }
}

pub fn read_plan_invalid() -> BusinessError {
    BusinessError::invalid(
        "MANUFACTURING_READ_PLAN_INVALID",
        "Review the Manufacturing owner read plan.",
    )
}

pub fn history_granted(enforced: bool, module_access: bool, purchased_history: bool) -> bool {
    !enforced || (module_access && purchased_history)
}

pub fn source_args<'a>(
    enforced: bool,
    department_id: Option<&'a str>,
    assignment_id: &'a str,
    user_id: &'a str,
    role: &'a str,
) -> Vec<Option<&'a str>> {
    if enforced {
        vec![
            department_id,
            Some(assignment_id),
            Some(user_id),
            Some(role),
        ]
    } else {
        Vec::new()
    }
}

pub fn exec_kind(metric: MetricId, enforced: bool, breakdown: &str) -> Option<&'static str> {
    Some(match (metric, enforced, breakdown) {
        (MetricId::CompletedOrders, true, "branch") => RD_METRIC_ORDERS_BRANCH_ENFORCED,
        (MetricId::CompletedOrders, true, _) => RD_METRIC_ORDERS_MONTH_ENFORCED,
        (MetricId::CompletedOrders, false, "branch") => RD_METRIC_ORDERS_BRANCH,
        (MetricId::CompletedOrders, false, _) => RD_METRIC_ORDERS_MONTH,
        (MetricId::OrdersWithScrap, true, "branch") => RD_METRIC_ORDERS_BRANCH_SCRAP_ENFORCED,
        (MetricId::OrdersWithScrap, true, _) => RD_METRIC_ORDERS_MONTH_SCRAP_ENFORCED,
        (MetricId::OrdersWithScrap, false, "branch") => RD_METRIC_ORDERS_BRANCH_SCRAP,
        (MetricId::OrdersWithScrap, false, _) => RD_METRIC_ORDERS_MONTH_SCRAP,
        (MetricId::ProductionCost, true, "month") => RD_METRIC_PRODUCTION_COST_MONTH_ENFORCED,
        (MetricId::ProductionCost, true, "branch") => RD_METRIC_PRODUCTION_COST_BRANCH_ENFORCED,
        (MetricId::ProductionCost, true, "product") => {
            RD_METRIC_PRODUCTION_COST_PRODUCT_ENFORCED
        }
        (MetricId::ProductionCost, true, "warehouse") => {
            RD_METRIC_PRODUCTION_COST_WAREHOUSE_ENFORCED
        }
        (MetricId::ProductionCost, true, _) => RD_METRIC_PRODUCTION_COST_TOTAL_ENFORCED,
        (MetricId::ProductionCost, false, "month") => RD_METRIC_PRODUCTION_COST_MONTH,
        (MetricId::ProductionCost, false, "branch") => RD_METRIC_PRODUCTION_COST_BRANCH,
        (MetricId::ProductionCost, false, "product") => RD_METRIC_PRODUCTION_COST_PRODUCT,
        (MetricId::ProductionCost, false, "warehouse") => RD_METRIC_PRODUCTION_COST_WAREHOUSE,
        (MetricId::ProductionCost, false, _) => RD_METRIC_PRODUCTION_COST_TOTAL,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_parse_and_round_trip_in_history_order() {
        let ids: Vec<&str> = MetricId::ALL.iter().map(|m| m.id()).collect();
        assert_eq!(
            ids,
            [
                "completed-manufacturing-orders",
                "manufacturing-orders-with-scrap",
                "production-cost",
                "planning-shortage-scenarios",
                "proposed-planning-recommendations",
                "capacity-feasible-recommendations",
            ]
        );
        for m in MetricId::ALL {
            assert_eq!(MetricId::parse(m.id()), Some(m));
        }
        assert_eq!(MetricId::parse("production-costs"), None);
        assert_eq!(MetricId::parse(""), None);
    }

    #[test]
    fn source_definition_matches_metric_purchases() {
        for id in [
            "planning-shortage-scenarios",
            "proposed-planning-recommendations",
            "capacity-feasible-recommendations",
        ] {
            let d = source_definition(id);
            assert_eq!(d.module, "planning");
            assert_eq!(d.capabilities, &["planning.basic"]);
            assert_eq!(MetricId::parse(id).unwrap().definition(), d);
        }
        assert_eq!(
            source_definition("production-cost"),
            MetricDefinition {
                module: "manufacturing",
                capabilities: &["manufacturing.costs", "finance.production-costing"],
            }
        );
        for id in ["completed-manufacturing-orders", "anything-else", ""] {
            let d = source_definition(id);
            assert_eq!(d.module, "manufacturing");
            assert_eq!(d.capabilities, &["manufacturing.execution"]);
        }
    }

    #[test]
    fn exec_kind_covers_all_eighteen_plans_and_fails_closed() {
        let cases = [
            (MetricId::CompletedOrders, true, "branch", "metric-orders-branch-enforced"),
            (MetricId::CompletedOrders, true, "month", "metric-orders-month-enforced"),
            (MetricId::CompletedOrders, true, "product", "metric-orders-month-enforced"),
            (MetricId::CompletedOrders, false, "branch", "metric-orders-branch"),
            (MetricId::CompletedOrders, false, "month", "metric-orders-month"),
            (MetricId::CompletedOrders, false, "", "metric-orders-month"),
            (MetricId::OrdersWithScrap, true, "branch", "metric-orders-branch-scrap-enforced"),
            (MetricId::OrdersWithScrap, true, "month", "metric-orders-month-scrap-enforced"),
            (MetricId::OrdersWithScrap, false, "branch", "metric-orders-branch-scrap"),
            (MetricId::OrdersWithScrap, false, "default", "metric-orders-month-scrap"),
            (MetricId::ProductionCost, true, "month", "metric-production-cost-month-enforced"),
            (MetricId::ProductionCost, true, "branch", "metric-production-cost-branch-enforced"),
            (MetricId::ProductionCost, true, "product", "metric-production-cost-product-enforced"),
            (MetricId::ProductionCost, true, "warehouse", "metric-production-cost-warehouse-enforced"),
            (MetricId::ProductionCost, true, "department", "metric-production-cost-total-enforced"),
            (MetricId::ProductionCost, false, "month", "metric-production-cost-month"),
            (MetricId::ProductionCost, false, "branch", "metric-production-cost-branch"),
            (MetricId::ProductionCost, false, "product", "metric-production-cost-product"),
            (MetricId::ProductionCost, false, "warehouse", "metric-production-cost-warehouse"),
            (MetricId::ProductionCost, false, "default", "metric-production-cost-total"),
        ];
        for (metric, enforced, breakdown, expected) in cases {
            assert_eq!(exec_kind(metric, enforced, breakdown), Some(expected));
        }
        for m in [
            MetricId::PlanningShortageScenarios,
            MetricId::ProposedPlanningRecommendations,
            MetricId::CapacityFeasibleRecommendations,
        ] {
            assert_eq!(exec_kind(m, true, "month"), None);
            assert_eq!(exec_kind(m, false, "branch"), None);
            assert!(!m.has_executive_projection());
        }
        assert!(MetricId::CompletedOrders.has_executive_projection());
        assert!(MetricId::ProductionCost.has_executive_projection());
    }

    #[test]
    fn history_gate_and_source_args_match_the_ts_matrix() {
        assert!(history_granted(false, false, false));
        assert!(!history_granted(true, false, true));
        assert!(!history_granted(true, true, false));
        assert!(history_granted(true, true, true));
        assert_eq!(
            source_args(true, Some("d1"), "a1", "u1", "operator"),
            [Some("d1"), Some("a1"), Some("u1"), Some("operator")]
        );
        assert_eq!(
            source_args(true, None, "a1", "u1", "operator"),
            [None, Some("a1"), Some("u1"), Some("operator")]
        );
        assert!(source_args(false, Some("d1"), "a1", "u1", "operator").is_empty());
        assert_eq!(read_plan_invalid().code, "MANUFACTURING_READ_PLAN_INVALID");
        assert_eq!(
            read_plan_invalid(),
            BusinessError::invalid(
                "MANUFACTURING_READ_PLAN_INVALID",
                "Review the Manufacturing owner read plan.",
            )
        );
    }
}
