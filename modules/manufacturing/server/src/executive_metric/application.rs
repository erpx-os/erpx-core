use crate::executive_metric::domain::{DAY_MS, MetricId, exec_kind, read_plan_invalid, source_args};
use erpx_platform_shared_server::public::BusinessError;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MetricActor<'a> {
    pub company_id: &'a str,
    pub branch_id: Option<&'a str>,
    pub department_id: Option<&'a str>,
    pub assignment_id: &'a str,
    pub user_id: &'a str,
    pub role: &'a str,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MetricFilters<'a> {
    pub currency: &'a str,
    pub from_ms: i64,
    pub to_ms: i64,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MetricScope<'a> {
    pub company_id: Option<&'a str>,
    pub branch_id: Option<&'a str>,
    pub department_id: Option<&'a str>,
    pub assignment_id: Option<&'a str>,
    pub user_id: Option<&'a str>,
    pub role: Option<&'a str>,
    pub currency: Option<&'a str>,
    pub from_ms: Option<i64>,
    pub to_ms: Option<i64>,
}

#[derive(Clone, Debug)]
pub struct MetricPlan<'a> {
    pub kind: &'static str,
    pub scope: MetricScope<'a>,
    pub values: Vec<Option<String>>,
}

pub fn exec_plan<'a>(
    actor: &MetricActor<'a>,
    filters: &MetricFilters<'a>,
    enforced: bool,
    metric: MetricId,
    breakdown: &str,
) -> Result<MetricPlan<'a>, BusinessError> {
    let kind = exec_kind(metric, enforced, breakdown).ok_or_else(read_plan_invalid)?;
    let to_ms = filters
        .to_ms
        .checked_add(DAY_MS)
        .ok_or_else(read_plan_invalid)?;
    let mut scope = MetricScope {
        company_id: Some(actor.company_id),
        branch_id: actor.branch_id,
        from_ms: Some(filters.from_ms),
        to_ms: Some(to_ms),
        ..Default::default()
    };
    if enforced {
        scope.department_id = actor.department_id;
        scope.assignment_id = Some(actor.assignment_id);
        scope.user_id = Some(actor.user_id);
        scope.role = Some(actor.role);
    }
    if metric == MetricId::ProductionCost {
        scope.currency = Some(filters.currency);
    }
    let mut values: Vec<Option<String>> = source_args(
        enforced,
        actor.department_id,
        actor.assignment_id,
        actor.user_id,
        actor.role,
    )
    .into_iter()
    .map(|value| value.map(str::to_owned))
    .collect();
    let tail: Vec<Option<String>> = match metric {
        MetricId::ProductionCost => vec![
            Some(filters.currency.to_owned()),
            Some(actor.company_id.to_owned()),
            actor.branch_id.map(str::to_owned),
            actor.branch_id.map(str::to_owned),
            Some(filters.from_ms.to_string()),
            Some(to_ms.to_string()),
        ],
        MetricId::CompletedOrders | MetricId::OrdersWithScrap => vec![
            Some(actor.company_id.to_owned()),
            actor.branch_id.map(str::to_owned),
            actor.branch_id.map(str::to_owned),
            Some(filters.from_ms.to_string()),
            Some(to_ms.to_string()),
        ],
        _ => Vec::new(),
    };
    values.extend(tail);
    Ok(MetricPlan { kind, scope, values })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> MetricActor<'static> {
        MetricActor {
            company_id: "c1",
            branch_id: Some("b1"),
            department_id: Some("d1"),
            assignment_id: "a1",
            user_id: "u1",
            role: "operator",
        }
    }

    #[test]
    fn enforced_cost_plan_carries_scope_prefix_and_currency() {
        let filters = MetricFilters {
            currency: "THB",
            from_ms: 1_000,
            to_ms: 2_000,
        };
        let plan = exec_plan(
            &actor(),
            &filters,
            true,
            MetricId::ProductionCost,
            "month",
        )
        .unwrap();
        assert_eq!(plan.kind, "metric-production-cost-month-enforced");
        assert_eq!(plan.scope.company_id, Some("c1"));
        assert_eq!(plan.scope.branch_id, Some("b1"));
        assert_eq!(plan.scope.department_id, Some("d1"));
        assert_eq!(plan.scope.assignment_id, Some("a1"));
        assert_eq!(plan.scope.user_id, Some("u1"));
        assert_eq!(plan.scope.role, Some("operator"));
        assert_eq!(plan.scope.currency, Some("THB"));
        assert_eq!(plan.scope.from_ms, Some(1_000));
        assert_eq!(plan.scope.to_ms, Some(2_000 + DAY_MS));
        assert_eq!(
            plan.values,
            [
                Some("d1".to_owned()),
                Some("a1".to_owned()),
                Some("u1".to_owned()),
                Some("operator".to_owned()),
                Some("THB".to_owned()),
                Some("c1".to_owned()),
                Some("b1".to_owned()),
                Some("b1".to_owned()),
                Some("1000".to_owned()),
                Some((2_000 + DAY_MS).to_string()),
            ]
        );
    }

    #[test]
    fn open_orders_plan_omits_enforced_scope_and_prefix() {
        let actor = MetricActor {
            branch_id: None,
            ..actor()
        };
        let filters = MetricFilters {
            currency: "THB",
            from_ms: 1_000,
            to_ms: 2_000,
        };
        let plan = exec_plan(
            &actor,
            &filters,
            false,
            MetricId::OrdersWithScrap,
            "branch",
        )
        .unwrap();
        assert_eq!(plan.kind, "metric-orders-branch-scrap");
        assert_eq!(plan.scope.department_id, None);
        assert_eq!(plan.scope.assignment_id, None);
        assert_eq!(plan.scope.user_id, None);
        assert_eq!(plan.scope.role, None);
        assert_eq!(plan.scope.currency, None);
        assert_eq!(plan.scope.branch_id, None);
        assert_eq!(
            plan.values,
            [
                Some("c1".to_owned()),
                None,
                None,
                Some("1000".to_owned()),
                Some((2_000 + DAY_MS).to_string()),
            ]
        );
    }

    #[test]
    fn unhandled_metric_and_overflow_fail_closed() {
        let filters = MetricFilters {
            currency: "THB",
            from_ms: 1_000,
            to_ms: 2_000,
        };
        let err = exec_plan(
            &actor(),
            &filters,
            true,
            MetricId::PlanningShortageScenarios,
            "month",
        )
        .unwrap_err();
        assert_eq!(err, read_plan_invalid());
        let filters = MetricFilters {
            to_ms: i64::MAX,
            ..filters
        };
        let err = exec_plan(
            &actor(),
            &filters,
            false,
            MetricId::CompletedOrders,
            "month",
        )
        .unwrap_err();
        assert_eq!(err, read_plan_invalid());
    }
}
