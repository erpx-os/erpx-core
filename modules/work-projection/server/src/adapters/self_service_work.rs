//! Owner-side work facts for the Records self-service summary (r16w38).
//!
//! The retained `workSnapshot(actor)` composition runs on the caller's
//! serializable Holding transaction under the sealed authorized work
//! context, so this module executes on a caller-supplied connection
//! ([`PgSelfServiceWorkSnapshot::work_facts_on`]) instead of opening
//! its own unit. Composition runs it inside its authorizer unit and
//! adapts the result to the Records `WorkPort` (see lane REPORT):
//! the Records trait method receives only ids, never the host,
//! headers or proof the authorizer needs.
//!
//! Item mapping keeps the retained slices exact: `my_action` is the
//! work-projection domain `is_my_action` verdict, `wire` carries the
//! retained item JSON built from the fact (plus presentation fields
//! when the fact carries them), and unavailable sources pass through.

use super::work_snapshot_read::{
    DomainWorkProbe, NativeWorkSnapshot, read_native_work_snapshot_with_domain_probe,
};
use crate::domain::work_card_availability::{WorkItemFact, WorkQueue, is_my_action};
use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use erpx_records_server::public::native_r3_self_service_summary::{WorkFacts, WorkItemFacts};
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::sync::Arc;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORK_PROJECTION_SELF_SERVICE_UNAVAILABLE",
        "The Work snapshot is unavailable.",
    )
}

fn queue_name(queue: WorkQueue) -> &'static str {
    match queue {
        WorkQueue::Todo => "todo",
        WorkQueue::Waiting => "waiting",
        WorkQueue::Completed => "completed",
    }
}

/// Retained `WorkItem` JSON for one snapshot fact: identity, href,
/// queue and relationships always; presentation (`title`, `detail`,
/// `status`, `responsibleQueue`, `nextAction`, `dueAt`, `blocker`)
/// only when the fact carries it, and the optional `canAct`,
/// `actionKind`, `category`, `setupReason` keys only when set (the
/// retained optional fields). Facts without presentation keep the
/// reduced native shape; nothing is synthesized.
pub fn work_item_wire(item: &WorkItemFact) -> Value {
    let mut value = json!({
        "id": item.id,
        "type": item.kind,
        "href": item.href,
        "updatedAt": item.updated_at,
        "queue": queue_name(item.queue),
        "relationships": item.relationships,
    });
    if let Some(presentation) = &item.presentation {
        value["title"] = json!(presentation.title);
        value["detail"] = json!(presentation.detail);
        value["status"] = json!(presentation.status);
        value["responsibleQueue"] = json!(presentation.responsible_queue);
        value["nextAction"] = json!(presentation.next_action);
        value["dueAt"] = json!(presentation.due_at);
        value["blocker"] = json!(presentation.blocker);
    }
    if let Some(can_act) = item.can_act {
        value["canAct"] = json!(can_act);
    }
    if let Some(action_kind) = &item.action_kind {
        value["actionKind"] = json!(action_kind);
    }
    if let Some(category) = &item.category {
        value["category"] = json!(category);
    }
    if let Some(setup_reason) = &item.setup_reason {
        value["setupReason"] = json!(setup_reason);
    }
    value
}

/// Map one native snapshot onto the Records work facts, preserving
/// snapshot order (the Records assembly slices attention/recent from
/// this order) with `my_action` from domain `is_my_action`.
pub fn work_facts_from_snapshot(snapshot: &NativeWorkSnapshot) -> WorkFacts {
    WorkFacts {
        items: snapshot
            .items
            .iter()
            .map(|item| WorkItemFacts {
                my_action: is_my_action(item),
                queue: Some(queue_name(item.queue).to_owned()),
                relationships: item.relationships.clone(),
                updated_at: item.updated_at,
                wire: work_item_wire(item),
            })
            .collect(),
        unavailable_sources: snapshot
            .unavailable_sources
            .iter()
            .map(|source| (*source).to_owned())
            .collect(),
    }
}

/// Snapshot executor for the Records self-service Work source.
/// Composition constructs it per Holding pool (binding the domain
/// probe where the snapshot route binds one) and runs
/// [`Self::work_facts_on`] inside its authorizer transaction.
pub struct PgSelfServiceWorkSnapshot {
    pool: DatabasePool,
    probe: Option<Arc<dyn DomainWorkProbe>>,
}

impl PgSelfServiceWorkSnapshot {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool, probe: None }
    }

    pub fn with_domain_probe(pool: DatabasePool, probe: Arc<dyn DomainWorkProbe>) -> Self {
        Self {
            pool,
            probe: Some(probe),
        }
    }

    /// The Holding pool this executor was constructed for (probe
    /// construction and diagnostics stay composition-side).
    pub fn pool(&self) -> &DatabasePool {
        &self.pool
    }

    /// Read the native snapshot on the caller's transaction under the
    /// sealed context and map it to Records work facts. Tenant,
    /// permission and stale-context business errors propagate (the
    /// Records assembly settles them as a failed Work source);
    /// persistence failures become unavailable.
    pub async fn work_facts_on(
        &self,
        connection: &mut PgConnection,
        current: &AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> Result<WorkFacts, BusinessError> {
        let snapshot = read_native_work_snapshot_with_domain_probe(
            connection,
            current,
            now,
            self.probe.as_deref(),
        )
        .await
        .map_err(|error| match error {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(_) => unavailable(),
        })?;
        Ok(work_facts_from_snapshot(&snapshot))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::work_card_availability::WorkItemPresentation;

    fn fact(queue: WorkQueue, can_act: Option<bool>) -> WorkItemFact {
        WorkItemFact {
            id: "w-1".into(),
            kind: "leave".into(),
            queue,
            can_act,
            action_kind: None,
            category: None,
            setup_reason: None,
            relationships: vec!["requested".into()],
            updated_at: 42,
            source_id: None,
            presentation: None,
            href: "/leave/w-1".into(),
        }
    }

    #[test]
    fn my_action_uses_domain_is_my_action() {
        let snapshot = NativeWorkSnapshot {
            items: vec![
                fact(WorkQueue::Todo, None),
                fact(WorkQueue::Todo, Some(false)),
                fact(WorkQueue::Waiting, None),
                fact(WorkQueue::Completed, Some(true)),
            ],
            unavailable_sources: vec!["otherFlowWork"],
        };
        let facts = work_facts_from_snapshot(&snapshot);
        let verdicts: Vec<bool> = facts.items.iter().map(|item| item.my_action).collect();
        assert_eq!(verdicts, vec![true, false, false, false]);
        assert_eq!(facts.items[0].queue.as_deref(), Some("todo"));
        assert_eq!(facts.items[0].relationships, vec!["requested"]);
        assert_eq!(facts.items[0].updated_at, 42);
        assert_eq!(facts.unavailable_sources, vec!["otherFlowWork"]);
    }

    #[test]
    fn wire_omits_unset_optional_and_carries_presentation() {
        let bare = work_item_wire(&fact(WorkQueue::Todo, None));
        assert_eq!(bare["id"], "w-1");
        assert_eq!(bare["type"], "leave");
        assert_eq!(bare["href"], "/leave/w-1");
        assert_eq!(bare["updatedAt"], 42);
        assert_eq!(bare["queue"], "todo");
        assert!(bare.get("canAct").is_none());
        assert!(bare.get("title").is_none());

        let mut presented = fact(WorkQueue::Todo, Some(true));
        presented.presentation = Some(WorkItemPresentation {
            title: "Leave".into(),
            detail: "Two days".into(),
            status: "pending".into(),
            due_at: Some(7),
            responsible_queue: "Manager".into(),
            next_action: "Review".into(),
            blocker: None,
        });
        presented.category = Some("operational".into());
        let wire = work_item_wire(&presented);
        assert_eq!(wire["title"], "Leave");
        assert_eq!(wire["status"], "pending");
        assert_eq!(wire["dueAt"], 7);
        assert_eq!(wire["blocker"], Value::Null);
        assert_eq!(wire["canAct"], true);
        assert_eq!(wire["category"], "operational");
    }
}
