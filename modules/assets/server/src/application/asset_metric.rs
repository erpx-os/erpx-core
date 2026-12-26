//! Application queries for the owner-local Assets executive metrics.
//!
//! This layer owns the gates the retained TypeScript split across
//! `metric-purchases.ts` and `executive-metric-projections.ts`: unknown
//! ids fail with `METRIC_UNSUPPORTED`, enforced history requires current
//! authority plus module access plus the purchased history right, and
//! the executive dispatch runs only after the source gate passes.
//! Session permission, module access and purchased history are
//! composition facts from the Identity and Commercial owners; the
//! assignment permission probe and statement execution stay in the
//! Postgres adapter behind [`AssetMetricFacts`].
use crate::domain::asset_metric::{
    AssetMetricId, EnforcementMode, MetricDefinition, exec_kind, history_granted,
    invalid_request, metric_source_unavailable, metric_unsupported, read_plan_invalid,
    source_kind,
};
use erpx_platform_shared_server::public::BusinessError;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

/// One day in milliseconds; the retained retirements range binds
/// `to + 86400000` as its exclusive upper bound.
pub const RETIREMENT_RANGE_PADDING_MS: i64 = 86_400_000;

pub type AssetMetricFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Actor scope and composition-resolved session facts. No Company or
/// module access is minted here; composition supplies both.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AssetMetricActor {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub assignment_id: Option<String>,
    pub user_id: Option<String>,
    pub role: Option<String>,
    /// Session holds the `records.read` permission (Identity owner).
    pub has_records_read_permission: bool,
    /// Catalogue module access by module id (Identity owner).
    pub module_access: BTreeMap<String, bool>,
}

impl AssetMetricActor {
    pub fn has_module(&self, module: &str) -> bool {
        self.module_access.get(module).copied().unwrap_or(false)
    }

    fn validate(&self, enforced: bool) -> Result<(), BusinessError> {
        if self.company_id.is_empty()
            || self.company_id.chars().any(char::is_control)
            || self.company_id.chars().count() > 200
        {
            return Err(invalid_request());
        }
        for value in [&self.branch_id, &self.department_id].into_iter().flatten() {
            if value.is_empty()
                || value.chars().count() > 200
                || value.chars().any(char::is_control)
            {
                return Err(invalid_request());
            }
        }
        if enforced {
            for value in [&self.assignment_id, &self.user_id, &self.role] {
                let Some(value) = value else {
                    return Err(invalid_request());
                };
                if value.is_empty()
                    || value.chars().count() > 200
                    || value.chars().any(char::is_control)
                {
                    return Err(invalid_request());
                }
            }
        }
        Ok(())
    }
}

/// Composition/Postgres facts port. Implementations resolve the
/// package enforcement mode and purchased history from their owners and
/// run the registered metric permission probe; they mint no actor.
pub trait AssetMetricFacts: Send + Sync {
    fn enforcement_mode<'a>(&'a self) -> AssetMetricFuture<'a, EnforcementMode>;
    fn metric_permission<'a>(
        &'a self,
        actor: &'a AssetMetricActor,
    ) -> AssetMetricFuture<'a, bool>;
    fn purchased_history<'a>(
        &'a self,
        actor: &'a AssetMetricActor,
    ) -> AssetMetricFuture<'a, BTreeMap<String, bool>>;
}

/// One gated metric source: the registered kind and whether the
/// enforced assignment witnesses are bound (the discriminator the
/// retired TypeScript read as `args.length` 3 versus 0).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MetricSource {
    pub metric: AssetMetricId,
    pub definition: MetricDefinition,
    pub kind: &'static str,
    pub enforced: bool,
}

/// One gated executive projection, with the retirements exclusive
/// upper bound already padded by one day.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExecMetricPlan {
    pub source: MetricSource,
    pub kind: &'static str,
    pub from_ms: Option<i64>,
    pub to_ms_exclusive: Option<i64>,
}

#[derive(Clone)]
pub struct AssetMetricHandler {
    facts: Arc<dyn AssetMetricFacts>,
}

impl AssetMetricHandler {
    pub fn new(facts: Arc<dyn AssetMetricFacts>) -> Self {
        Self { facts }
    }

    async fn history_map(
        &self,
        actor: &AssetMetricActor,
        mode: EnforcementMode,
    ) -> Result<BTreeMap<&'static str, bool>, BusinessError> {
        let enforced = mode.is_enforced();
        actor.validate(enforced)?;
        if !enforced {
            // The retained TypeScript resolved purchased accesses here
            // too but discarded them outside enforced mode; the return
            // value is identical when neither probe nor purchase is read.
            return Ok(AssetMetricId::ALL
                .into_iter()
                .map(|metric| (metric.id(), true))
                .collect());
        }
        let probe_allowed = self.facts.metric_permission(actor).await?;
        let purchased = self.facts.purchased_history(actor).await?;
        let current = actor.has_records_read_permission && probe_allowed;
        Ok(AssetMetricId::ALL
            .into_iter()
            .map(|metric| {
                let definition = metric.definition();
                let history = purchased
                    .get(definition.capability)
                    .copied()
                    .unwrap_or(false);
                (
                    metric.id(),
                    history_granted(
                        true,
                        current,
                        actor.has_module(definition.module),
                        history,
                    ),
                )
            })
            .collect())
    }

    /// Retained `assetMetricHistoryAccess`: every metric id mapped to
    /// its history grant.
    pub async fn history_access(
        &self,
        actor: &AssetMetricActor,
    ) -> Result<BTreeMap<&'static str, bool>, BusinessError> {
        let mode = self.facts.enforcement_mode().await?;
        self.history_map(actor, mode).await
    }

    /// Retained `assetMetricSource` gate and kind selection, without
    /// execution. Unknown ids fail unsupported before any fact is read,
    /// exactly as the retained TypeScript checked its closed table.
    pub async fn source(
        &self,
        actor: &AssetMetricActor,
        metric_id: &str,
    ) -> Result<MetricSource, BusinessError> {
        let metric = AssetMetricId::parse(metric_id).ok_or_else(metric_unsupported)?;
        let mode = self.facts.enforcement_mode().await?;
        let history = self.history_map(actor, mode).await?;
        if !history.get(metric.id()).copied().unwrap_or(false) {
            return Err(metric_source_unavailable());
        }
        let definition = metric.definition();
        Ok(MetricSource {
            metric,
            definition,
            kind: source_kind(definition, mode.is_enforced()),
            enforced: mode.is_enforced(),
        })
    }

    /// Retained executive dispatch: the source gate runs first, then
    /// the closed (metric, mode, breakdown) kind is selected. Metrics
    /// with no executive kind fail closed with the retained plan error.
    /// `range` is `(from_ms, to_ms)`; only retirements binds it, with
    /// the upper bound padded by one day.
    pub async fn exec_plan(
        &self,
        actor: &AssetMetricActor,
        metric_id: &str,
        breakdown: &str,
        range: Option<(i64, i64)>,
    ) -> Result<ExecMetricPlan, BusinessError> {
        let source = self.source(actor, metric_id).await?;
        let kind = exec_kind(source.metric, source.enforced, breakdown)
            .ok_or_else(read_plan_invalid)?;
        let (from_ms, to_ms_exclusive) = if source.metric == AssetMetricId::AssetRetirements {
            let (from, to) = range.ok_or_else(invalid_request)?;
            let exclusive = to
                .checked_add(RETIREMENT_RANGE_PADDING_MS)
                .ok_or_else(invalid_request)?;
            (Some(from), Some(exclusive))
        } else {
            (None, None)
        };
        Ok(ExecMetricPlan {
            source,
            kind,
            from_ms,
            to_ms_exclusive,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::asset_metric::AssetMetricId;
    use crate::public::native_read::{
        RD_EXEC_METRIC_RETIREMENTS_ENFORCED_DEFAULT, RD_EXEC_METRIC_RETIREMENTS_OPEN_BRANCH,
        RD_METRIC_SOURCE_ENFORCED_WORK, RD_METRIC_SOURCE_OPEN_ASSETS,
    };
    use std::sync::Mutex;

    struct FakeFacts {
        mode: EnforcementMode,
        probe_allowed: bool,
        purchased: BTreeMap<String, bool>,
        calls: Arc<Mutex<Vec<&'static str>>>,
    }

    impl AssetMetricFacts for FakeFacts {
        fn enforcement_mode<'a>(&'a self) -> AssetMetricFuture<'a, EnforcementMode> {
            Box::pin(async move { Ok(self.mode) })
        }
        fn metric_permission<'a>(
            &'a self,
            _actor: &'a AssetMetricActor,
        ) -> AssetMetricFuture<'a, bool> {
            self.calls.lock().unwrap().push("probe");
            Box::pin(async move { Ok(self.probe_allowed) })
        }
        fn purchased_history<'a>(
            &'a self,
            _actor: &'a AssetMetricActor,
        ) -> AssetMetricFuture<'a, BTreeMap<String, bool>> {
            self.calls.lock().unwrap().push("purchase");
            let purchased = self.purchased.clone();
            Box::pin(async move { Ok(purchased) })
        }
    }

    fn actor() -> AssetMetricActor {
        AssetMetricActor {
            company_id: "company-1".into(),
            branch_id: Some("branch-1".into()),
            department_id: None,
            assignment_id: Some("assignment-1".into()),
            user_id: Some("user-1".into()),
            role: Some("owner".into()),
            has_records_read_permission: true,
            module_access: BTreeMap::from([
                ("assets".to_owned(), true),
                ("maintenance".to_owned(), true),
            ]),
        }
    }

    fn build_handler(
        mode: EnforcementMode,
        probe_allowed: bool,
        purchased: BTreeMap<String, bool>,
    ) -> (AssetMetricHandler, Arc<Mutex<Vec<&'static str>>>) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let facts = FakeFacts {
            mode,
            probe_allowed,
            purchased,
            calls: calls.clone(),
        };
        (AssetMetricHandler::new(Arc::new(facts)), calls)
    }

    fn all_purchased() -> BTreeMap<String, bool> {
        BTreeMap::from([
            ("assets.register".to_owned(), true),
            ("assets.maintenance".to_owned(), true),
            ("assets.downtime".to_owned(), true),
        ])
    }

    #[tokio::test]
    async fn non_enforced_modes_grant_all_history_without_probe_or_purchase() {
        for mode in [EnforcementMode::Disabled, EnforcementMode::Shadow] {
            let (handler, calls) = build_handler(mode, false, BTreeMap::new());
            let mut denied_actor = actor();
            denied_actor.has_records_read_permission = false;
            denied_actor.module_access.clear();
            let history = handler.history_access(&denied_actor).await.unwrap();
            assert_eq!(history.len(), 6);
            assert!(history.values().all(|granted| *granted), "{mode:?}");
            assert!(calls.lock().unwrap().is_empty(), "{mode:?}");
            let source = handler.source(&denied_actor, "active-assets").await.unwrap();
            assert_eq!(source.kind, RD_METRIC_SOURCE_OPEN_ASSETS);
            assert!(!source.enforced);
        }
    }

    #[tokio::test]
    async fn enforced_history_requires_permission_probe_module_and_purchase() {
        let (handler, calls) = build_handler(EnforcementMode::Enforced, true, all_purchased());
        let history = handler.history_access(&actor()).await.unwrap();
        assert!(history.values().all(|granted| *granted));
        assert_eq!(*calls.lock().unwrap(), vec!["probe", "purchase"]);

        // Probe denied: every metric loses history.
        let (handler, _) = build_handler(EnforcementMode::Enforced, false, all_purchased());
        let history = handler.history_access(&actor()).await.unwrap();
        assert!(history.values().all(|granted| !*granted));

        // Session permission denied: probe still runs, grant still fails.
        let (handler, _) = build_handler(EnforcementMode::Enforced, true, all_purchased());
        let mut no_permission = actor();
        no_permission.has_records_read_permission = false;
        let history = handler.history_access(&no_permission).await.unwrap();
        assert!(history.values().all(|granted| !*granted));

        // Only the downtime purchase missing: only asset-downtime fails.
        let mut purchased = all_purchased();
        purchased.insert("assets.downtime".into(), false);
        let (handler, _) = build_handler(EnforcementMode::Enforced, true, purchased);
        let history = handler.history_access(&actor()).await.unwrap();
        assert!(!history["asset-downtime"]);
        assert!(history["open-work-orders"]);
        assert!(history["active-assets"]);

        // Maintenance module missing: the three maintenance metrics fail.
        let (handler, _) = build_handler(EnforcementMode::Enforced, true, all_purchased());
        let mut assets_only = actor();
        assets_only.module_access.remove("maintenance");
        let history = handler.history_access(&assets_only).await.unwrap();
        assert!(history["active-assets"]);
        assert!(!history["open-work-orders"]);
        assert!(!history["blocked-maintenance"]);
        assert!(!history["asset-downtime"]);
    }

    #[tokio::test]
    async fn source_rejects_unknown_then_unavailable_in_retained_order() {
        let (handler, _) = build_handler(EnforcementMode::Enforced, true, all_purchased());
        let error = handler.source(&actor(), "nope").await.unwrap_err();
        assert_eq!(error.code, "METRIC_UNSUPPORTED");

        let mut purchased = all_purchased();
        purchased.insert("assets.register".into(), false);
        let (handler, _) = build_handler(EnforcementMode::Enforced, true, purchased);
        let error = handler.source(&actor(), "active-assets").await.unwrap_err();
        assert_eq!(error.code, "METRIC_SOURCE_UNAVAILABLE");
        // A maintenance metric stays available on its own capability.
        let source = handler.source(&actor(), "open-work-orders").await.unwrap();
        assert_eq!(source.kind, RD_METRIC_SOURCE_ENFORCED_WORK);
        assert!(source.enforced);
        assert_eq!(
            source.definition.capability, "assets.maintenance"
        );
    }

    #[tokio::test]
    async fn exec_plan_gates_first_collapses_and_pads_retirements_range() {
        let (handler, _) = build_handler(EnforcementMode::Shadow, false, BTreeMap::new());
        let plan = handler
            .exec_plan(&actor(), "asset-retirements", "branch", Some((1_000, 2_000)))
            .await
            .unwrap();
        assert_eq!(plan.kind, RD_EXEC_METRIC_RETIREMENTS_OPEN_BRANCH);
        assert_eq!(plan.from_ms, Some(1_000));
        assert_eq!(plan.to_ms_exclusive, Some(2_000 + RETIREMENT_RANGE_PADDING_MS));

        // Missing retirements range is invalid; other metrics ignore it.
        let error = handler
            .exec_plan(&actor(), "asset-retirements", "month", None)
            .await
            .unwrap_err();
        assert_eq!(error.code, "ASSETS_METRIC_REQUEST_INVALID");
        let plan = handler
            .exec_plan(&actor(), "active-assets", "status", None)
            .await
            .unwrap();
        assert_eq!(plan.from_ms, None);
        assert_eq!(plan.to_ms_exclusive, None);

        // Unhandled executive metric fails closed after the source gate.
        let error = handler
            .exec_plan(&actor(), "asset-downtime", "default", None)
            .await
            .unwrap_err();
        assert_eq!(error.code, "ASSETS_READ_PLAN_INVALID");

        // Enforced retirements default collapse.
        let (handler, _) = build_handler(EnforcementMode::Enforced, true, all_purchased());
        let plan = handler
            .exec_plan(&actor(), "asset-retirements", "default", Some((0, 0)))
            .await
            .unwrap();
        assert_eq!(plan.kind, RD_EXEC_METRIC_RETIREMENTS_ENFORCED_DEFAULT);
        assert_eq!(plan.source.metric, AssetMetricId::AssetRetirements);
    }

    #[tokio::test]
    async fn enforced_actor_without_assignment_witnesses_is_invalid() {
        let (handler, _) = build_handler(EnforcementMode::Enforced, true, all_purchased());
        let mut missing_assignment = actor();
        missing_assignment.assignment_id = None;
        let error = handler.history_access(&missing_assignment).await.unwrap_err();
        assert_eq!(error.code, "ASSETS_METRIC_REQUEST_INVALID");
        let mut empty_company = actor();
        empty_company.company_id = String::new();
        let error = handler.history_access(&empty_company).await.unwrap_err();
        assert_eq!(error.code, "ASSETS_METRIC_REQUEST_INVALID");
    }

    #[tokio::test]
    async fn actor_bound_counts_unicode_scalars() {
        let (handler, _) = build_handler(EnforcementMode::Enforced, true, all_purchased());
        let mut wide = actor();
        wide.company_id = "é".repeat(200);
        assert!(handler.history_access(&wide).await.is_ok());
        wide.company_id = "é".repeat(201);
        let error = handler.history_access(&wide).await.unwrap_err();
        assert_eq!(error.code, "ASSETS_METRIC_REQUEST_INVALID");
    }
}
