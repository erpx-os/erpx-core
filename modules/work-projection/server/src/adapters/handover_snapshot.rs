//! Work-projection facts for the collaboration handover view
//! (`GET /api/v1/holdings/{holding_slug}/handover`, retained TS
//! `workSnapshot(actor)` + `readDailyPlan(actor, date, snapshot)`).
//!
//! Authority stays with composition: [`HandoverSnapshotSource`] takes
//! the caller's resolved `AuthorizedWorkContext` and Holding
//! connection, exactly like `read_native_work_snapshot_with_domain_probe`;
//! this module mints no context, permission or transaction. The
//! mapping keeps the collaboration projection contract: raw source
//! ids (the staff-task versions read binds them against
//! `staff_tasks.id`), presentation title/status/next-action/blocker,
//! and the retained unavailable-source labels (`"Tasks"` included).

use super::daily_plan::{DailyPlanActor, DailyPlanFuture, DailyPlanStore};
use super::daily_plan_postgres::PgDailyPlanStore;
use super::work_snapshot_read::{
    DomainWorkProbe, NativeWorkSnapshot, read_native_work_snapshot_with_domain_probe,
};
use crate::domain::work_card_availability::WorkQueue;
use erpx_collaboration_server::public::social_http::HandoverSnapshotItem;
use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use sqlx::PgConnection;
use std::sync::Arc;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORK_HANDOVER_UNAVAILABLE",
        "The native handover facts are unavailable.",
    )
}

/// Authorized snapshot for one handover read, on the caller's Holding
/// connection (the composition-held serializable unit), as
/// `(items, unavailable_sources)` for the collaboration projection.
pub trait HandoverSnapshotSource: Send + Sync {
    fn snapshot<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, (Vec<HandoverSnapshotItem>, Vec<String>), BusinessError>;
}

/// Daily-plan planned staff-task ids for one actor/date, resolved
/// against the handover snapshot (retained `readDailyPlan` heads).
pub trait HandoverPlannedIdsSource: Send + Sync {
    fn planned_task_ids<'a>(
        &'a self,
        company_id: &'a str,
        user_id: &'a str,
        date: &'a str,
        snapshot: &'a [HandoverSnapshotItem],
    ) -> DailyPlanFuture<'a, Vec<String>>;
}

/// Postgres-backed snapshot source over the native work snapshot.
/// `probe` is the composition-bound domain probe (`None` keeps every
/// probe source an explicit unavailable label, never a fake empty).
pub struct PgHandoverSnapshot {
    probe: Option<Arc<dyn DomainWorkProbe>>,
}

impl PgHandoverSnapshot {
    pub fn new(probe: Option<Arc<dyn DomainWorkProbe>>) -> Self {
        Self { probe }
    }

    pub fn unbound() -> Self {
        Self { probe: None }
    }
}

impl HandoverSnapshotSource for PgHandoverSnapshot {
    fn snapshot<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, (Vec<HandoverSnapshotItem>, Vec<String>), BusinessError> {
        let probe = self.probe.as_deref();
        Box::pin(async move {
            let snapshot =
                read_native_work_snapshot_with_domain_probe(connection, current, now, probe)
                    .await?;
            Ok(handover_snapshot_items(&snapshot))
        })
    }
}

/// Postgres-backed planned-ids source over the Work-owned daily-plan
/// store (`PgDailyPlanStore`, `staff_daily_plans`).
pub struct PgHandoverPlannedIds {
    store: PgDailyPlanStore,
}

impl PgHandoverPlannedIds {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            store: PgDailyPlanStore::new(pool),
        }
    }
}

impl HandoverPlannedIdsSource for PgHandoverPlannedIds {
    fn planned_task_ids<'a>(
        &'a self,
        company_id: &'a str,
        user_id: &'a str,
        date: &'a str,
        snapshot: &'a [HandoverSnapshotItem],
    ) -> DailyPlanFuture<'a, Vec<String>> {
        let actor = DailyPlanActor {
            company_id: company_id.to_owned(),
            user_id: user_id.to_owned(),
        };
        let date = date.to_owned();
        let snapshot = snapshot.to_vec();
        Box::pin(async move {
            match self.store.read(&actor, &date).await? {
                None => Ok(Vec::new()),
                Some(row) => planned_ids_from_plan(&row.items_json, &snapshot),
            }
        })
    }
}

/// One snapshot fact in the shape the handover projection reads.
/// Only `staff_task` / `pms` facts with presentation qualify (the
/// retained producers always present both); a fact without
/// presentation is skipped, never given fabricated fields — the
/// `snapshot_work_from_fact` convention. The id is the raw source id
/// (`source_id`, else the `{kind}:` prefix stripped from the fact
/// id): staff-task versions and stored-plan references key on it.
/// An empty presentation `next_action` is the retained
/// "no nextAction field" sentinel and maps to `None`.
pub fn handover_snapshot_items(
    snapshot: &NativeWorkSnapshot,
) -> (Vec<HandoverSnapshotItem>, Vec<String>) {
    let items = snapshot
        .items
        .iter()
        .filter(|fact| matches!(fact.kind.as_str(), "staff_task" | "pms"))
        .filter_map(|fact| {
            let presentation = fact.presentation.as_ref()?;
            let id = fact.source_id.clone().unwrap_or_else(|| {
                fact.id
                    .strip_prefix(fact.kind.as_str())
                    .and_then(|rest| rest.strip_prefix(':'))
                    .map(str::to_owned)
                    .unwrap_or_else(|| fact.id.clone())
            });
            Some(HandoverSnapshotItem {
                id,
                item_type: fact.kind.clone(),
                title: presentation.title.clone(),
                status: presentation.status.clone(),
                updated_at: fact.updated_at,
                href: fact.href.clone(),
                next_action: (!presentation.next_action.is_empty())
                    .then(|| presentation.next_action.clone()),
                blocker: presentation.blocker.clone(),
                queue: match fact.queue {
                    WorkQueue::Todo => "todo".into(),
                    WorkQueue::Waiting => "waiting".into(),
                    WorkQueue::Completed => "completed".into(),
                },
            })
        })
        .collect();
    let unavailable_sources = snapshot
        .unavailable_sources
        .iter()
        .map(|label| (*label).to_owned())
        .collect();
    (items, unavailable_sources)
}

/// Resolve a stored `staff_daily_plans.items_json` against the
/// handover snapshot: `staff_task` references only, first occurrence
/// wins, snapshot membership required — the retained `readDailyPlan`
/// planned-id resolution the collaboration projection consumes.
pub fn planned_ids_from_plan(
    items_json: &str,
    snapshot: &[HandoverSnapshotItem],
) -> Result<Vec<String>, BusinessError> {
    let stored: Vec<serde_json::Value> =
        serde_json::from_str(items_json).map_err(|_| unavailable())?;
    let mut planned: Vec<String> = Vec::new();
    for raw in &stored {
        let Some(item_type) = raw.get("type").and_then(serde_json::Value::as_str) else {
            continue;
        };
        let Some(id) = raw.get("id").and_then(serde_json::Value::as_str) else {
            continue;
        };
        if item_type != "staff_task" || planned.iter().any(|seen| seen == id) {
            continue;
        }
        if snapshot
            .iter()
            .any(|item| item.item_type == "staff_task" && item.id == id)
        {
            planned.push(id.to_owned());
        }
    }
    Ok(planned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::work_card_availability::{WorkItemFact, WorkItemPresentation};

    fn fact(
        kind: &str,
        id: &str,
        source_id: Option<&str>,
        queue: WorkQueue,
        title: &str,
        status: &str,
        next_action: &str,
        blocker: Option<&str>,
    ) -> WorkItemFact {
        WorkItemFact {
            category: None,
            setup_reason: None,
            id: id.into(),
            kind: kind.into(),
            queue,
            can_act: Some(true),
            action_kind: Some("work".into()),
            relationships: Vec::new(),
            updated_at: 42,
            source_id: source_id.map(str::to_owned),
            presentation: Some(WorkItemPresentation {
                title: title.into(),
                detail: "detail".into(),
                status: status.into(),
                due_at: None,
                responsible_queue: "queue".into(),
                next_action: next_action.into(),
                blocker: blocker.map(str::to_owned),
            }),
            href: format!("/{kind}/{id}"),
        }
    }

    fn snapshot(items: Vec<WorkItemFact>) -> NativeWorkSnapshot {
        NativeWorkSnapshot {
            items,
            unavailable_sources: vec!["Tasks"],
        }
    }

    #[test]
    fn maps_only_presented_staff_and_pms_facts_with_raw_ids() {
        let mut bare = fact(
            "staff_task",
            "staff_task:bare",
            Some("bare"),
            WorkQueue::Todo,
            "Bare",
            "open",
            "",
            None,
        );
        bare.presentation = None;
        let (items, unavailable) = handover_snapshot_items(&snapshot(vec![
            fact(
                "staff_task",
                "staff_task:t-1",
                Some("t-1"),
                WorkQueue::Todo,
                "Task One",
                "open",
                "",
                Some("blocked on parts"),
            ),
            fact(
                "pms",
                "pms:p-1",
                None,
                WorkQueue::Waiting,
                "Stay 1",
                "open",
                "Check in",
                None,
            ),
            fact(
                "leave",
                "leave:l-1",
                Some("l-1"),
                WorkQueue::Todo,
                "Leave",
                "open",
                "",
                None,
            ),
            bare,
        ]));
        assert_eq!(unavailable, ["Tasks"]);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, "t-1");
        assert_eq!(items[0].item_type, "staff_task");
        assert_eq!(items[0].title, "Task One");
        assert_eq!(items[0].status, "open");
        assert_eq!(items[0].next_action, None);
        assert_eq!(items[0].blocker.as_deref(), Some("blocked on parts"));
        assert_eq!(items[0].queue, "todo");
        assert_eq!(items[1].id, "p-1");
        assert_eq!(items[1].item_type, "pms");
        assert_eq!(items[1].next_action.as_deref(), Some("Check in"));
        assert_eq!(items[1].queue, "waiting");
    }

    fn planned_item(id: &str, item_type: &str) -> HandoverSnapshotItem {
        HandoverSnapshotItem {
            id: id.into(),
            item_type: item_type.into(),
            ..HandoverSnapshotItem::default()
        }
    }

    #[test]
    fn planned_ids_resolve_against_snapshot_first_occurrence_wins() {
        let snapshot = vec![
            planned_item("t-1", "staff_task"),
            planned_item("t-2", "staff_task"),
            planned_item("p-1", "pms"),
        ];
        let stored = r#"[
            {"type":"staff_task","id":"t-2"},
            {"type":"pms","id":"p-1"},
            {"type":"staff_task","id":"t-2"},
            {"type":"staff_task","id":"gone"},
            {"type":"staff_task","id":"t-1"},
            {"id":"t-9"}
        ]"#;
        assert_eq!(
            planned_ids_from_plan(stored, &snapshot).unwrap(),
            ["t-2", "t-1"]
        );
        assert_eq!(
            planned_ids_from_plan("[]", &snapshot).unwrap(),
            Vec::<String>::new()
        );
        let error = planned_ids_from_plan("not json", &snapshot).unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "WORK_HANDOVER_UNAVAILABLE");
    }

    #[test]
    fn pg_constructors_are_one_liners_and_unbound_is_probe_free() {
        let source = PgHandoverSnapshot::unbound();
        let _ = source;
        let source = PgHandoverSnapshot::new(None);
        let _ = source;
    }
}
