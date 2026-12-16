//! Owner fact providers for the native Work summary read.
//!
//! Completes the port shape of the retained TS adapter `work-summary.ts`
//! (`snapshot`, `capabilities`, `preferences`, `destinations`) on the Rust
//! side: rich snapshot items are projected from the native snapshot facts,
//! capabilities and preferences reuse the owner PostgreSQL reads, and the
//! destination list is fenced to the visible shortcut catalogue. Missing
//! presentation facts are never synthesized; the Account session, current
//! work authority and the Holding transaction stay composition duties.
use crate::adapters::work_capability_probes::{
    InventoryPreparation, WorkCapabilityScope, read_work_capabilities,
};
use crate::adapters::work_card_preferences::read_work_card_preferences;
use crate::adapters::work_snapshot_read::{
    DomainWorkProbe, NativeWorkSnapshot, read_native_work_snapshot_with_domain_probe,
};
use crate::adapters::work_summary_http::WorkSummarySnapshotFacts;
use crate::domain::navigation_destinations::{NavigationShortcutFacts, shortcut_destination_ids};
use crate::domain::work_card_availability::{WorkCapabilitiesFact, WorkItemFact, WorkQueue};
use crate::domain::work_card_preferences::WorkCardPreferences;
use crate::domain::work_summary::WorkDestinationFact;
use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use erpx_workflow_server::public::commands::CommandActor;
use serde_json::{Value, json};
use sqlx::PgConnection;

type Error = PgTransactionError<BusinessError>;

fn queue_name(queue: WorkQueue) -> &'static str {
    match queue {
        WorkQueue::Todo => "todo",
        WorkQueue::Waiting => "waiting",
        WorkQueue::Completed => "completed",
    }
}

/// Projects one native snapshot fact onto the retained rich `WorkItem`
/// wire shape the summary assembly consumes. Base fields always render;
/// `category`/`setupReason` and the presentation fields render only when
/// the owning source supplied them, exactly like
/// `native_work_snapshot_json` for the availability snapshot.
pub fn work_item_json(item: &WorkItemFact) -> Value {
    let mut value = json!({
        "id": item.id,
        "type": item.kind,
        "queue": queue_name(item.queue),
        "canAct": item.can_act,
        "actionKind": item.action_kind,
        "relationships": item.relationships,
        "updatedAt": item.updated_at,
        "sourceId": item.source_id,
        "href": item.href,
    });
    if let Some(category) = &item.category {
        value["category"] = json!(category);
    }
    if let Some(setup_reason) = &item.setup_reason {
        value["setupReason"] = json!(setup_reason);
    }
    if let Some(presentation) = &item.presentation {
        value["title"] = json!(presentation.title);
        value["detail"] = json!(presentation.detail);
        value["status"] = json!(presentation.status);
        value["dueAt"] = presentation.due_at.map_or(Value::Null, |due| json!(due));
        value["responsibleQueue"] = json!(presentation.responsible_queue);
        value["nextAction"] = json!(presentation.next_action);
        value["blocker"] = presentation
            .blocker
            .as_ref()
            .map_or(Value::Null, |blocker| json!(blocker));
    }
    value
}

/// The `snapshot` port facts for one native snapshot: rich items plus the
/// exact unavailable-source labels, in snapshot order.
pub fn snapshot_facts(snapshot: &NativeWorkSnapshot) -> WorkSummarySnapshotFacts {
    WorkSummarySnapshotFacts {
        items: snapshot.items.iter().map(work_item_json).collect(),
        unavailable_sources: snapshot
            .unavailable_sources
            .iter()
            .map(|label| (*label).to_owned())
            .collect(),
    }
}

/// Reads the native snapshot on the caller's Holding transaction and
/// projects it onto the summary `snapshot` port facts.
pub async fn read_snapshot_facts(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    now: TimestampMillis,
    probe: Option<&dyn DomainWorkProbe>,
) -> Result<WorkSummarySnapshotFacts, Error> {
    let snapshot =
        read_native_work_snapshot_with_domain_probe(connection, current, now, probe).await?;
    Ok(snapshot_facts(&snapshot))
}

/// Capability probe scope for the sealed work context, mirroring the
/// scope construction of the native navigation read.
pub fn capability_scope<'a>(current: &'a AuthorizedWorkContext) -> WorkCapabilityScope<'a> {
    let workspace = current.selection().workspace();
    WorkCapabilityScope {
        company_id: workspace.company_id.as_str(),
        user_id: current.user_id().as_str(),
        branch_id: workspace.branch_id.as_ref().map(|id| id.as_str()),
        department_id: workspace.department_id.as_ref().map(|id| id.as_str()),
        beta: current.beta(),
    }
}

/// The `capabilities` port: owner probes on the caller's transaction.
/// `expense_available` is the purchased `people.expenses` decision; the
/// summary assembly applies the same gate again when expanding creation
/// entries, which is idempotent — composition passes one decision to both.
pub async fn read_capabilities(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    now: i64,
    inventory: InventoryPreparation,
    expense_available: bool,
) -> Result<WorkCapabilitiesFact, Error> {
    let scope = capability_scope(current);
    read_work_capabilities(connection, &scope, now, inventory, expense_available)
        .await
        .map_err(Error::from)
}

fn preferences_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORK_CARD_PREFERENCES_UNAVAILABLE",
        "The work-card preference is unavailable.",
    )
}

/// Maps the owner preference read onto the summary `preferences` port:
/// a business refusal degrades to the flagged empty preference set in the
/// HTTP layer; a persistence failure fails the port call itself.
pub fn preferences_outcome(
    result: Result<WorkCardPreferences, Error>,
) -> Result<Result<WorkCardPreferences, BusinessError>, BusinessError> {
    match result {
        Ok(preferences) => Ok(Ok(preferences)),
        Err(PgTransactionError::Business(error)) => Ok(Err(error)),
        Err(PgTransactionError::Persistence(_)) => Err(preferences_unavailable()),
    }
}

/// The `preferences` port: current saved pins on the caller's transaction.
pub async fn read_preferences(
    connection: &mut PgConnection,
    actor: &CommandActor,
    now: i64,
) -> Result<Result<WorkCardPreferences, BusinessError>, BusinessError> {
    preferences_outcome(read_work_card_preferences(connection, actor, now).await)
}

/// The `destinations` port fence: keeps only the shortcut destinations
/// visible for these facts, in the supplied navigation-search order —
/// the retained `buildDestinationCards` selection, before the domain
/// card projection re-checks the registered shortcut IDs.
pub fn visible_destinations(
    destinations: Vec<WorkDestinationFact>,
    facts: &NavigationShortcutFacts<'_>,
) -> Vec<WorkDestinationFact> {
    let visible = shortcut_destination_ids(facts);
    destinations
        .into_iter()
        .filter(|destination| visible.iter().any(|id| id == &destination.id))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::work_card_availability::WorkItemPresentation;

    fn fact(presentation: Option<WorkItemPresentation>) -> WorkItemFact {
        WorkItemFact {
            id: "e1".into(),
            kind: "expense".into(),
            queue: WorkQueue::Todo,
            can_act: Some(true),
            action_kind: Some("approval".into()),
            category: Some("operational".into()),
            setup_reason: None,
            relationships: vec!["approval".into()],
            updated_at: 7,
            source_id: Some("src-1".into()),
            presentation,
            href: "/holdings/acme/expenses/e1".into(),
        }
    }

    #[test]
    fn item_json_renders_presentation_fields_when_supplied() {
        let value = work_item_json(&fact(Some(WorkItemPresentation {
            title: "Lunch".into(),
            detail: "Team lunch".into(),
            status: "open".into(),
            due_at: Some(99),
            responsible_queue: "finance".into(),
            next_action: "Approve it".into(),
            blocker: None,
        })));
        assert_eq!(value["type"], "expense");
        assert_eq!(value["queue"], "todo");
        assert_eq!(value["title"], "Lunch");
        assert_eq!(value["dueAt"], 99);
        assert_eq!(value["blocker"], Value::Null);
        assert_eq!(value["category"], "operational");
        assert_eq!(value["sourceId"], "src-1");
        assert!(value.get("setupReason").is_none());
    }

    #[test]
    fn item_json_never_synthesizes_missing_presentation() {
        let value = work_item_json(&fact(None));
        assert_eq!(value["id"], "e1");
        assert!(value.get("title").is_none());
        assert!(value.get("dueAt").is_none());
        assert!(value.get("blocker").is_none());
    }

    #[test]
    fn snapshot_facts_keep_labels_in_order() {
        let snapshot = NativeWorkSnapshot {
            items: vec![fact(None)],
            unavailable_sources: vec!["otherFlowWork"],
        };
        let facts = snapshot_facts(&snapshot);
        assert_eq!(facts.items.len(), 1);
        assert_eq!(facts.unavailable_sources, ["otherFlowWork"]);
    }

    #[test]
    fn preferences_outcome_degrades_business_refusals_only() {
        let saved = WorkCardPreferences {
            pinned_ids: None,
            version: 3,
        };
        assert_eq!(preferences_outcome(Ok(saved.clone())).unwrap(), Ok(saved));
        let refused = BusinessError::invalid("WORK_CARD_MEMBER_REQUIRED", "member");
        assert_eq!(
            preferences_outcome(Err(Error::Business(refused)))
                .unwrap()
                .unwrap_err()
                .code,
            "WORK_CARD_MEMBER_REQUIRED"
        );
    }

    #[test]
    fn visible_destinations_keep_search_order_and_drop_hidden() {
        let modules = vec!["assets".to_owned()];
        let facts = NavigationShortcutFacts {
            beta: false,
            scope_is_department: false,
            executive_visible: false,
            commerce_read: true,
            inventory_read: false,
            finance_read: false,
            support_read: false,
            quality_read: false,
            records_read: true,
            active_modules: &modules,
        };
        let destination = |id: &str| WorkDestinationFact {
            id: id.into(),
            label: id.into(),
            href: format!("/{id}"),
            objective: None,
        };
        let visible = visible_destinations(
            vec![
                destination("assets"),
                destination("finance-ledger"),
                destination("crm-pipeline"),
                destination("not-a-shortcut"),
            ],
            &facts,
        );
        let ids: Vec<&str> = visible.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(ids, ["assets", "crm-pipeline"]);
    }
}
