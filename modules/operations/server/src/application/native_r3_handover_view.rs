//! Application port and handler for the native handover-view GET read.
//!
//! Mirrors the retained `handoverView` sequencing exactly: the snapshot,
//! daily-plan, staff-directory and PMS-recipient facts are composition
//! ports; staff-task versions come from the owner read port; every PMS
//! snapshot item resolves its readable source version in order and a
//! 404 skip drops only that item. This layer validates identities, runs
//! the ports in the retained order and assembles the exact view; it
//! contains no SQL, connection or transport.

use crate::domain::native_r3_handover_view::{
    HandoverPerson, HandoverView, SnapshotItem, StaffPersonFacts, bangkok_today, project,
    validate_actor,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{future::Future, pin::Pin, sync::Arc};

pub type ViewFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// The signed actor scope the retained application reads. Branch and
/// department are optional exactly as on `WorkContext`.
#[derive(Clone, Debug)]
pub struct HandoverActor {
    pub company_id: String,
    pub user_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

/// Composition facts port: the authorized work snapshot, the reader's
/// daily-plan staff-task ids for one date, the staff directory, the PMS
/// recipient list and per-item PMS source versions. The owner never mints
/// a permission, snapshot row or recipient from the wire.
pub trait HandoverViewFacts: Send + Sync {
    /// `(items, unavailable_sources)` of the signed actor's work snapshot.
    fn snapshot<'a>(
        &'a self,
        actor: &'a HandoverActor,
        now_ms: i64,
    ) -> ViewFuture<'a, (Vec<SnapshotItem>, Vec<String>)>;

    /// Staff-task ids in the actor's daily plan for `date`, resolved
    /// against the snapshot exactly as the retained `readDailyPlan`.
    fn planned_task_ids<'a>(
        &'a self,
        actor: &'a HandoverActor,
        date: &'a str,
        snapshot: &'a [SnapshotItem],
    ) -> ViewFuture<'a, Vec<String>>;

    /// Every staff-directory person in the company (`staffPeople`).
    fn staff_people<'a>(
        &'a self,
        actor: &'a HandoverActor,
    ) -> ViewFuture<'a, Vec<StaffPersonFacts>>;

    /// PMS source recipients for the actor (`pmsSourceRecipients`).
    fn pms_recipients<'a>(
        &'a self,
        actor: &'a HandoverActor,
    ) -> ViewFuture<'a, Vec<HandoverPerson>>;

    /// Readable PMS source version for one snapshot item. `Ok(None)` is
    /// the retained 404 skip; any other failure propagates.
    fn pms_source_version<'a>(
        &'a self,
        actor: &'a HandoverActor,
        id: &'a str,
    ) -> ViewFuture<'a, Option<i64>>;
}

/// Owner reader for staff-task versions (`readHandoverViewVersions`).
/// Implementations are the only layer allowed to execute owner SQL.
pub trait HandoverVersionsRead: Send + Sync {
    fn versions<'a>(
        &'a self,
        company: &'a str,
        ids: &'a [String],
    ) -> ViewFuture<'a, Vec<(String, i64)>>;
}

/// Validation and sequencing live here; the axum handler only transports
/// the resulting view.
#[derive(Clone)]
pub struct HandoverViewHandler {
    facts: Arc<dyn HandoverViewFacts>,
    versions: Arc<dyn HandoverVersionsRead>,
}

impl HandoverViewHandler {
    pub fn new(
        facts: Arc<dyn HandoverViewFacts>,
        versions: Arc<dyn HandoverVersionsRead>,
    ) -> Self {
        Self { facts, versions }
    }

    pub fn read<'a>(
        &'a self,
        actor: HandoverActor,
        now_ms: i64,
    ) -> ViewFuture<'a, HandoverView> {
        Box::pin(async move {
            validate_actor(&actor.company_id, &actor.user_id)?;
            for scope in [&actor.branch_id, &actor.department_id]
                .into_iter()
                .flatten()
            {
                validate_actor(&actor.company_id, scope)?;
            }
            let date = bangkok_today(now_ms);
            let (snapshot, unavailable_sources) = self.facts.snapshot(&actor, now_ms).await?;
            // Retained Promise.all([readDailyPlan, staffPeople,
            // pmsSourceRecipients]) after the snapshot is loaded.
            let planned_ids = self
                .facts
                .planned_task_ids(&actor, &date, &snapshot)
                .await?;
            let staff_people = self.facts.staff_people(&actor).await?;
            let pms_people = self.facts.pms_recipients(&actor).await?;

            let task_ids: Vec<String> = snapshot
                .iter()
                .filter(|item| {
                    item.item_type == "staff_task"
                        && item.status != "cancelled"
                        && item.status != "draft"
                })
                .map(|item| item.id.clone())
                .collect();
            let mut resolved: Vec<(String, i64)> = if task_ids.is_empty() {
                Vec::new()
            } else {
                self.versions.versions(&actor.company_id, &task_ids).await?
            };
            for item in snapshot.iter().filter(|item| {
                item.item_type == "pms" && item.status != "cancelled" && item.status != "draft"
            }) {
                match self.facts.pms_source_version(&actor, &item.id).await {
                    Ok(Some(version)) => resolved.push((item.id.clone(), version)),
                    Ok(None) => {}
                    Err(error) if error.kind == FailureKind::NotFound => {}
                    Err(error) => return Err(error),
                }
            }
            Ok(project(
                &date,
                &actor.company_id,
                &actor.user_id,
                &snapshot,
                &planned_ids,
                &resolved,
                &staff_people,
                actor.department_id.as_deref(),
                actor.branch_id.as_deref(),
                &pms_people,
                &unavailable_sources,
            ))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone)]
    struct Facts;

    impl HandoverViewFacts for Facts {
        fn snapshot<'a>(
            &'a self,
            _actor: &'a HandoverActor,
            _now_ms: i64,
        ) -> ViewFuture<'a, (Vec<SnapshotItem>, Vec<String>)> {
            Box::pin(async move {
                Ok((
                    vec![
                        SnapshotItem {
                            id: "task-1".into(),
                            item_type: "staff_task".into(),
                            title: "Task".into(),
                            status: "open".into(),
                            updated_at: 10,
                            href: "/staff-tasks/task-1".into(),
                            next_action: None,
                            blocker: None,
                            queue: "todo".into(),
                        },
                        SnapshotItem {
                            id: "pms-1".into(),
                            item_type: "pms".into(),
                            title: "Room".into(),
                            status: "open".into(),
                            updated_at: 20,
                            href: "/pms/pms-1".into(),
                            next_action: None,
                            blocker: None,
                            queue: "todo".into(),
                        },
                        SnapshotItem {
                            id: "pms-gone".into(),
                            item_type: "pms".into(),
                            title: "Gone".into(),
                            status: "open".into(),
                            updated_at: 30,
                            href: "/pms/pms-gone".into(),
                            next_action: None,
                            blocker: None,
                            queue: "todo".into(),
                        },
                    ],
                    Vec::new(),
                ))
            })
        }

        fn planned_task_ids<'a>(
            &'a self,
            _actor: &'a HandoverActor,
            _date: &'a str,
            _snapshot: &'a [SnapshotItem],
        ) -> ViewFuture<'a, Vec<String>> {
            Box::pin(async move { Ok(Vec::new()) })
        }

        fn staff_people<'a>(
            &'a self,
            _actor: &'a HandoverActor,
        ) -> ViewFuture<'a, Vec<StaffPersonFacts>> {
            Box::pin(async move { Ok(Vec::new()) })
        }

        fn pms_recipients<'a>(
            &'a self,
            _actor: &'a HandoverActor,
        ) -> ViewFuture<'a, Vec<HandoverPerson>> {
            Box::pin(async move { Ok(Vec::new()) })
        }

        fn pms_source_version<'a>(
            &'a self,
            _actor: &'a HandoverActor,
            id: &'a str,
        ) -> ViewFuture<'a, Option<i64>> {
            Box::pin(async move { Ok(if id == "pms-1" { Some(7) } else { None }) })
        }
    }

    #[derive(Clone)]
    struct Versions;

    impl HandoverVersionsRead for Versions {
        fn versions<'a>(
            &'a self,
            company: &'a str,
            ids: &'a [String],
        ) -> ViewFuture<'a, Vec<(String, i64)>> {
            assert_eq!(company, "acme:001");
            assert_eq!(ids, &["task-1".to_owned()]);
            Box::pin(async move { Ok(vec![("task-1".into(), 3)]) })
        }
    }

    fn actor() -> HandoverActor {
        HandoverActor {
            company_id: "acme:001".into(),
            user_id: "u-1".into(),
            branch_id: None,
            department_id: None,
        }
    }

    #[tokio::test]
    async fn read_resolves_versions_and_skips_unreadable_pms_items() {
        let handler = HandoverViewHandler::new(Arc::new(Facts), Arc::new(Versions));
        let view = handler.read(actor(), 1_767_225_600_000).await.unwrap();
        let ids: Vec<&str> = view.items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, ["pms-1", "task-1"]);
        assert_eq!(view.items[0].source_version, 7);
        assert_eq!(view.items[1].source_version, 3);
        assert_eq!(view.date, "2026-01-01");
    }

    #[tokio::test]
    async fn invalid_actor_scope_fails_before_any_fact_read() {
        let handler = HandoverViewHandler::new(Arc::new(Facts), Arc::new(Versions));
        let mut bad = actor();
        bad.branch_id = Some("bad branch".into());
        assert!(handler.read(bad, 0).await.is_err());
    }
}
