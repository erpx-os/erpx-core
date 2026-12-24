//! Portable Work enrichment decoration: the exact field overwrites of
//! the retained `enrichFlowWork`
//! (`modules/workflow/server/src/application/flow-work.ts` lines 4-15)
//! over one already-resolved flow fact per item.
//!
//! Census of the retained path (TS composition in
//! `modules/work-projection/server/src/adapters/work-items.ts`):
//! - The snapshot port wires `enrich: (actor, items) =>
//!   enrichFlowWork(actor, items)`; `loadSource` enriches **each
//!   source job separately**, so a rejection poisons only that job
//!   (403/404 ⇒ silently absent, anything else ⇒ the job label joins
//!   `unavailableSources`).
//! - The adapter wrapper (`adapters/flow-work.ts`) runs the owner
//!   purchase filters (`currentOwnerItems`) **before and after** the
//!   application enrichment. Those filters belong to the owning
//!   crates (Finance, Commerce, Inventory, People Payroll, …) and are
//!   not ported here; composition must still apply them around this
//!   decoration.
//! - Application enrichment short-circuits the 38 exempt kinds in
//!   [`EXEMPT_KINDS`] (their owners keep review/handoff state), reuses
//!   a pre-attached `item.flow` when present, and otherwise calls
//!   `resolveFlow(actor, workFlowKind(item.type), item.id)`.
//!
//! This module owns only the pure decoration. It performs no reads:
//! the caller supplies one [`EnrichedFlowFact`] per item (aligned by
//! index, exactly like the routing batch in
//! `application::flow_resolution`), or `None` for an item whose flow
//! could not be resolved/refused. An exempt kind or a `None` fact
//! returns the item unchanged — the retained caller instead rejects
//! the whole per-source batch on a resolve refusal, so composition
//! decides whether a `None` fact drops the item, drops its source, or
//! keeps it undecorated. This module never fabricates a fact.
//!
//! [`ResolvedFlowFact`](super::flow_resolution::ResolvedFlowFact) and
//! the routing subset `RoutingFlowFact` are **not** sufficient inputs:
//! enrichment additionally needs `flow.canAct`, the current step's
//! `action`/`teamName`, and its primary's user id/name. Producing
//! those from `PgFlowRouting` is a separate producer slice (see the
//! handoff: the routing resolver discards step action/team/primary
//! name and has no actor-permission input for `flowRoleAllowed`).

/// The exact retained exemption list (`application/flow-work.ts`),
/// in retained order: these domains own their review/handoff states
/// and `enrichFlowWork` returns their items unchanged without any
/// flow resolution.
pub const EXEMPT_KINDS: &[&str] = &[
    "finance_review",
    "customer_identity",
    "customer_duplicate",
    "customer_access",
    "support_incident",
    "support_policy",
    "support_sla_alert",
    "support_ticket",
    "support_session",
    "maintenance_work",
    "maintenance_plan",
    "project_handoff",
    "field_service",
    "collaboration_action",
    "operational_exception",
    "learning_assignment",
    "benefit_enrollment",
    "talent_application",
    "marketing_candidate",
    "manufacturing_order",
    "crm_lead",
    "crm_activity",
    "customer_followup",
    "legal",
    "people_lifecycle",
    "organization_change",
    "company_business_acceptance",
    "pos",
    "pms",
    "overtime",
    "refund",
    "supplier_batch",
    "quality_hold",
    "quality_alert",
    "inventory_transit",
    "supplier_promise",
    "procurement_rfq",
    "supplier_bill",
];

/// Whether `enrichFlowWork` returns this item kind unchanged.
pub fn is_exempt(kind: &str) -> bool {
    EXEMPT_KINDS.contains(&kind)
}

/// The retained `workFlowKind` (`domain/flow-work.ts`) composed with
/// the exemption short-circuit: exempt kinds resolve nothing (`None`);
/// service/equipment/purchase requests route as `request`; every
/// other kind casts to itself. The retained cast lets values outside
/// the eleven flow kinds through (e.g. `landed_cost`, or `task` from
/// the native approval queue's record types); their flow-record read
/// then fails per item in the producer, never here.
pub fn work_flow_kind(kind: &str) -> Option<String> {
    if is_exempt(kind) {
        return None;
    }
    match kind {
        "service_request" | "equipment_request" | "purchase_request" => Some("request".to_owned()),
        other => Some(other.to_owned()),
    }
}

/// The retained `flowWorkActionKind` (`domain/flow-work.ts`):
/// `approval` only for a submitted order and for payroll in review or
/// at the payment-draft step; `work` otherwise.
pub fn flow_work_action_kind(kind: &str, current_key: Option<&str>) -> &'static str {
    let key = current_key.unwrap_or("");
    if (kind == "order" && key == "submitted")
        || (kind == "payroll" && (key == "in_review" || key == "payment_draft"))
    {
        "approval"
    } else {
        "work"
    }
}

/// The retained Work queue values.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EnrichQueue {
    Todo,
    Waiting,
    Completed,
}

impl EnrichQueue {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Todo => "todo",
            Self::Waiting => "waiting",
            Self::Completed => "completed",
        }
    }
}

/// The retained Work item category (`operational` unless the flow is
/// blocked with no primary, when it is `setup`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EnrichCategory {
    Operational,
    Setup,
}

impl EnrichCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Operational => "operational",
            Self::Setup => "setup",
        }
    }
}

/// The current step's selected primary (retained `FlowPerson` subset).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EnrichedPrimary {
    pub user_id: String,
    pub name: String,
}

/// One resolved flow, projected to exactly the fields the retained
/// decoration reads: `canAct`, `current` (presence, `action`,
/// `teamName`, `primary`) and `blocker`. The producer guarantees
/// `current_*`/`primary` are set only when `has_current` is true and
/// `team_name` is present whenever `has_current` is true (the
/// retained `FlowStep.teamName` is always a string).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EnrichedFlowFact {
    pub can_act: bool,
    pub has_current: bool,
    pub current_action: Option<String>,
    pub current_team_name: Option<String>,
    pub current_primary: Option<EnrichedPrimary>,
    pub blocker: Option<String>,
    /// Every defined step's selected primary user id, in step
    /// order, steps with no primary omitted (retained
    /// `flow.steps.some(s => s.primary?.userId === actor.userId)`).
    pub step_primary_user_ids: Vec<String>,
    /// `flow_events.actor_name` per history row, in
    /// `created_at,id` order (the retained history bind).
    pub history_actor_names: Vec<String>,
    /// `flow_events.actor_user_id` for the same rows, aligned with
    /// `history_actor_names` (the retained read selects only the
    /// name; the id rides along so callers need no second read).
    pub history_actor_user_ids: Vec<String>,
    /// `canManage` before the batch-level `companyAuthority` read:
    /// the producer folds the document decoration (`!manage_blocked`)
    /// and `PgEnrichedFlowRouting` ANDs the live authority fact.
    /// Direct per-item calls therefore return the pre-authority
    /// upper bound, not the final value.
    pub can_manage: bool,
    /// Retained `flow.current.key`: the current step's key, `None`
    /// exactly when there is no current step (terminal or unmatched).
    pub current_key: Option<String>,
    /// Retained `flow.state`: `row.status` for expense, otherwise
    /// the first truthy of `row.state`/`row.status` (the empty
    /// string when both are absent — the producer always sets
    /// `Some`, preserving the retained string shape).
    pub state: Option<String>,
    /// Retained route `blockedReason`, **distinct** from the view
    /// `blocker` above. Source precedence mirrors retained
    /// `approvalView`: the persisted latest instance's
    /// `blocked_reason` (set from the route reason at legacy init)
    /// first, then a fresh route consumed by this read
    /// (expense/request with no saved steps). `None` elsewhere —
    /// leave route failures propagate as errors in this producer,
    /// and task/order/etc. read paths compute no route. Composition
    /// feeds its open-time route reason to the open gate directly;
    /// this field mirrors the read-time reason for parity.
    pub route_blocked_reason: Option<String>,
}

/// One retained `flow_events` history row of a resolved flow
/// (`FlowView.history` entry): action, actor display name,
/// creation millis, optional reason and step key.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FlowHistoryFact {
    pub action: String,
    pub actor_name: String,
    pub at: Option<i64>,
    pub reason: Option<String>,
    pub step: Option<String>,
}

/// The FlowView scalar facts the enriched projection deliberately
/// drops, returned beside it by the shared document read so the
/// full retained `FlowView` JSON (and the routing-attention
/// item) can be assembled owner-locally: the document record
/// version (`Number(row.version)`), the saved route version
/// (`route?.version ?? 0`), the defaults revision in force and
/// the full history rows. Separate from [`EnrichedFlowFact`] so
/// existing enriched consumers and literals are unchanged.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct FlowViewFacts {
    pub record_version: i64,
    pub route_version: i64,
    pub defaults_revision: i64,
    pub history: Vec<FlowHistoryFact>,
}

/// Retained otherFlowWork participation (`flow-work.ts` line 36):
/// any step's primary is the actor, **or** any history actor name
/// equals the actor user id (the retained comparison binds the
/// name column to the user id — preserved exactly, quirk included).
pub fn flow_participant(fact: &EnrichedFlowFact, actor_user_id: &str) -> bool {
    fact.step_primary_user_ids
        .iter()
        .any(|id| id == actor_user_id)
        || fact
            .history_actor_names
            .iter()
            .any(|name| name == actor_user_id)
}

/// Retained otherFlowWork admission gate (line 37):
/// `own || participant || (canManage && blocker)`, with JS
/// truthiness on the blocker string.
pub fn other_flow_admits(own: bool, fact: &EnrichedFlowFact, actor_user_id: &str) -> bool {
    let blocked_manager = fact.can_manage
        && fact.blocker.as_deref().is_some_and(|b| !b.is_empty());
    own || flow_participant(fact, actor_user_id) || blocked_manager
}

/// One pre-enrichment Work item, projected to the fields the retained
/// decoration reads or overwrites. `record_id` is the flow record id
/// composition resolves (the retained `item.id`); it is carried for
/// the producer's benefit and never rewritten here.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkEnrichItem {
    pub kind: String,
    pub record_id: String,
    pub queue: EnrichQueue,
    pub can_act: Option<bool>,
    pub category: Option<EnrichCategory>,
    pub setup_reason: Option<String>,
    pub next_action: Option<String>,
    pub responsible_queue: Option<String>,
    pub blocker: Option<String>,
    pub relationships: Vec<String>,
}

/// Decorate one item exactly like the retained per-item mapping
/// (`application/flow-work.ts` lines 11-13):
/// - exempt kinds and `None` facts return the item unchanged;
/// - `canAct` is `flow.canAct` with a current step, otherwise the
///   item's own `canAct ?? (queue === "todo")`;
/// - `category` is `setup` iff the flow blocker is JS-truthy and
///   there is no current primary, else `operational`;
///   `setupReason` is the flow blocker (nullish semantics);
/// - `nextAction` is the current step's action, falling back to the
///   item's; `responsibleQueue` is `"<team> / <primary name>"` with a
///   primary, else the current team's name, else the item's;
/// - `blocker` is the flow blocker, falling back to the item's;
/// - `queue` is `todo`/`waiting` by `flow.canAct` with a current
///   step, otherwise the item's queue;
/// - `relationships` drop `assigned`/`approval` unless the flow can
///   act, then gain `assigned` iff the current primary is the
///   actor (with no `canAct` condition), de-duplicated in
///   first-occurrence order.
pub fn decorate(
    actor_user_id: &str,
    item: &WorkEnrichItem,
    fact: Option<&EnrichedFlowFact>,
) -> WorkEnrichItem {
    let Some(fact) = fact else {
        return item.clone();
    };
    if is_exempt(&item.kind) {
        return item.clone();
    }
    // Retained `flow.current?.primary`: present only with a current step.
    let primary = if fact.has_current {
        fact.current_primary.as_ref()
    } else {
        None
    };
    let can_act = if fact.has_current {
        fact.can_act
    } else {
        item.can_act.unwrap_or(item.queue == EnrichQueue::Todo)
    };
    // JS truthiness for the category arm only; the `??` fallbacks
    // below keep a present-but-empty blocker string.
    let setup = fact.blocker.as_deref().is_some_and(|b| !b.is_empty()) && primary.is_none();
    let next_action = if fact.has_current {
        fact.current_action
            .clone()
            .or_else(|| item.next_action.clone())
    } else {
        item.next_action.clone()
    };
    let responsible_queue = match primary {
        Some(primary) => Some(format!(
            "{} / {}",
            fact.current_team_name.as_deref().unwrap_or(""),
            primary.name
        )),
        None if fact.has_current => fact
            .current_team_name
            .clone()
            .or_else(|| item.responsible_queue.clone()),
        None => item.responsible_queue.clone(),
    };
    let queue = if fact.has_current {
        if fact.can_act {
            EnrichQueue::Todo
        } else {
            EnrichQueue::Waiting
        }
    } else {
        item.queue
    };
    let mut relationships: Vec<String> = item
        .relationships
        .iter()
        .filter(|r| r.as_str() != "assigned" && r.as_str() != "approval" || fact.can_act)
        .cloned()
        .collect();
    if primary.is_some_and(|p| p.user_id == actor_user_id) {
        relationships.push("assigned".to_owned());
    }
    // Retained `[...new Set(...)]`: first-occurrence de-duplication.
    let mut seen: Vec<String> = Vec::with_capacity(relationships.len());
    relationships.retain(|r| {
        if seen.contains(r) {
            false
        } else {
            seen.push(r.clone());
            true
        }
    });
    WorkEnrichItem {
        kind: item.kind.clone(),
        record_id: item.record_id.clone(),
        queue,
        can_act: Some(can_act),
        category: Some(if setup {
            EnrichCategory::Setup
        } else {
            EnrichCategory::Operational
        }),
        setup_reason: fact.blocker.clone(),
        next_action,
        responsible_queue,
        blocker: fact.blocker.clone().or_else(|| item.blocker.clone()),
        relationships,
    }
}

/// Decorate a batch: one aligned fact per item, in input order.
/// A missing/short fact slice treats the remaining items as
/// unresolved (`None`, unchanged); extra facts are ignored. Callers
/// that need the retained whole-source rejection on a refusal must
/// inspect for `None` before calling — this fn never drops an item.
pub fn decorate_batch(
    actor_user_id: &str,
    items: &[WorkEnrichItem],
    facts: &[Option<EnrichedFlowFact>],
) -> Vec<WorkEnrichItem> {
    items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            decorate(
                actor_user_id,
                item,
                facts.get(index).and_then(Option::as_ref),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fact() -> EnrichedFlowFact {
        EnrichedFlowFact {
            can_act: false,
            has_current: true,
            current_action: Some("Review".to_owned()),
            current_team_name: Some("Finance".to_owned()),
            current_primary: Some(EnrichedPrimary {
                user_id: "reviewer".to_owned(),
                name: "Reviewer".to_owned(),
            }),
            blocker: None,
            step_primary_user_ids: vec!["reviewer".to_owned()],
            history_actor_names: Vec::new(),
            history_actor_user_ids: Vec::new(),
            can_manage: false,
            current_key: Some("review".to_owned()),
            state: Some("submitted".to_owned()),
            route_blocked_reason: None,
        }
    }

    fn item() -> WorkEnrichItem {
        WorkEnrichItem {
            kind: "order".to_owned(),
            record_id: "record".to_owned(),
            queue: EnrichQueue::Todo,
            can_act: None,
            category: None,
            setup_reason: None,
            next_action: None,
            responsible_queue: None,
            blocker: None,
            relationships: vec![
                "assigned".to_owned(),
                "approval".to_owned(),
                "requested".to_owned(),
            ],
        }
    }

    /// Retained unit case (`workflow-services.test.ts`): reassignment
    /// to another primary moves the item to waiting, strips stale
    /// assigned/approval relationships and names the responsible queue.
    #[test]
    fn reassignment_waits_and_strips_stale_relationships() {
        let row = decorate("owner", &item(), Some(&fact()));
        assert_eq!(row.queue, EnrichQueue::Waiting);
        assert_eq!(row.can_act, Some(false));
        assert_eq!(row.relationships, vec!["requested".to_owned()]);
        assert_eq!(row.responsible_queue.as_deref(), Some("Finance / Reviewer"));
        assert_eq!(row.next_action.as_deref(), Some("Review"));
        assert_eq!(row.category, Some(EnrichCategory::Operational));
        assert_eq!(row.setup_reason, None);
    }

    #[test]
    fn role_reassigned_primary_waits_with_assigned_relationship() {
        let mut f = fact();
        f.current_primary = Some(EnrichedPrimary {
            user_id: "owner".to_owned(),
            name: "Owner".to_owned(),
        });
        f.can_act = false;
        let row = decorate("owner", &item(), Some(&f));
        assert_eq!(row.queue, EnrichQueue::Waiting);
        assert_eq!(row.can_act, Some(false));
        assert_eq!(
            row.relationships,
            vec!["requested".to_owned(), "assigned".to_owned()]
        );
        assert_eq!(row.responsible_queue.as_deref(), Some("Finance / Owner"));
    }

    #[test]
    fn acting_primary_keeps_relationships_and_queues_todo() {
        let mut f = fact();
        f.can_act = true;
        f.current_primary = Some(EnrichedPrimary {
            user_id: "owner".to_owned(),
            name: "Owner".to_owned(),
        });
        let row = decorate("owner", &item(), Some(&f));
        assert_eq!(row.queue, EnrichQueue::Todo);
        assert_eq!(row.can_act, Some(true));
        // Retained de-duplication: the actor primary re-adds `assigned`
        // but the retained entry is already present exactly once.
        assert_eq!(
            row.relationships,
            vec![
                "assigned".to_owned(),
                "approval".to_owned(),
                "requested".to_owned()
            ]
        );
        assert_eq!(row.responsible_queue.as_deref(), Some("Finance / Owner"));
    }

    #[test]
    fn exempt_kinds_return_unchanged_without_a_fact() {
        // Retained unit case: module-owned handoffs never resolve.
        let mut owned = item();
        owned.kind = "supplier_bill".to_owned();
        assert_eq!(decorate("owner", &owned, None), owned);
        assert_eq!(decorate("owner", &owned, Some(&fact())), owned);
        assert_eq!(EXEMPT_KINDS.len(), 38);
        assert_eq!(work_flow_kind("supplier_bill"), None);
    }

    #[test]
    fn no_current_keeps_queue_and_falls_back_per_field() {
        let mut f = fact();
        f.has_current = false;
        f.current_action = None;
        f.current_team_name = None;
        f.current_primary = None;
        let mut owned = item();
        owned.queue = EnrichQueue::Completed;
        owned.next_action = Some("Keep".to_owned());
        owned.responsible_queue = Some("Requester".to_owned());
        owned.blocker = Some("Own blocker".to_owned());
        let row = decorate("owner", &owned, Some(&f));
        assert_eq!(row.queue, EnrichQueue::Completed);
        // `item.canAct ?? queue === "todo"`: None + completed => false.
        assert_eq!(row.can_act, Some(false));
        assert_eq!(row.next_action.as_deref(), Some("Keep"));
        assert_eq!(row.responsible_queue.as_deref(), Some("Requester"));
        assert_eq!(row.blocker.as_deref(), Some("Own blocker"));
        // `flow.canAct` is false without a current step, so stale
        // assigned/approval relationships are still stripped.
        assert_eq!(row.relationships, vec!["requested".to_owned()]);
        // Bare todo with no canAct resolves true by the `??` fallback.
        let mut todo = item();
        todo.can_act = None;
        assert_eq!(decorate("owner", &todo, Some(&f)).can_act, Some(true));
    }

    #[test]
    fn blocker_without_primary_is_setup_with_empty_string_truthiness() {
        let mut f = fact();
        f.current_primary = None;
        f.blocker = Some("No eligible staff member.".to_owned());
        let row = decorate("owner", &item(), Some(&f));
        assert_eq!(row.category, Some(EnrichCategory::Setup));
        assert_eq!(
            row.setup_reason.as_deref(),
            Some("No eligible staff member.")
        );
        assert_eq!(row.responsible_queue.as_deref(), Some("Finance"));
        // An empty-string blocker is JS-falsy for category but is
        // kept by the `??` blocker/setupReason fallbacks.
        f.blocker = Some(String::new());
        let row = decorate("owner", &item(), Some(&f));
        assert_eq!(row.category, Some(EnrichCategory::Operational));
        assert_eq!(row.blocker, Some(String::new()));
        assert_eq!(row.setup_reason, Some(String::new()));
    }

    #[test]
    fn kind_mapping_mirrors_work_flow_kind_and_action_kind() {
        for kind in ["service_request", "equipment_request", "purchase_request"] {
            assert_eq!(work_flow_kind(kind).as_deref(), Some("request"), "{kind}");
        }
        assert_eq!(work_flow_kind("order").as_deref(), Some("order"));
        // Retained cast edge: not exempt, maps to itself, and the
        // producer's flow-record read is what refuses it.
        assert_eq!(
            work_flow_kind("landed_cost").as_deref(),
            Some("landed_cost")
        );
        assert_eq!(
            flow_work_action_kind("order", Some("submitted")),
            "approval"
        );
        assert_eq!(flow_work_action_kind("order", Some("draft")), "work");
        assert_eq!(
            flow_work_action_kind("payroll", Some("in_review")),
            "approval"
        );
        assert_eq!(
            flow_work_action_kind("payroll", Some("payment_draft")),
            "approval"
        );
        assert_eq!(flow_work_action_kind("payroll", Some("posted")), "work");
        assert_eq!(flow_work_action_kind("invoice", Some("submitted")), "work");
        assert_eq!(flow_work_action_kind("order", None), "work");
    }

    #[test]
    fn batch_aligns_facts_and_leaves_unresolved_items_unchanged() {
        let mut exempt = item();
        exempt.kind = "legal".to_owned();
        let rows = decorate_batch(
            "owner",
            &[item(), exempt.clone(), item()],
            &[Some(fact()), None, None],
        );
        assert_eq!(rows[0].queue, EnrichQueue::Waiting);
        assert_eq!(rows[1], exempt);
        assert_eq!(rows[2], item());
        // A short fact slice leaves the tail undecorated, never panics.
        let rows = decorate_batch("owner", &[item(), item()], &[]);
        assert_eq!(rows, vec![item(), item()]);
    }

    #[test]
    fn other_flow_gate_participant_via_step_or_history_name() {
        let mut f = fact();
        // Participant via any step's primary (not only the current).
        f.step_primary_user_ids = vec!["creator".to_owned(), "reviewer".to_owned()];
        assert!(flow_participant(&f, "creator"));
        assert!(flow_participant(&f, "reviewer"));
        assert!(!flow_participant(&f, "owner"));
        // Participant via history: the retained bind compares the
        // actor NAME column to the actor user id.
        f.step_primary_user_ids = vec!["reviewer".to_owned()];
        f.history_actor_names = vec!["Owner User".to_owned(), "owner".to_owned()];
        f.history_actor_user_ids = vec!["someone-else".to_owned(), "their-id".to_owned()];
        assert!(flow_participant(&f, "owner"), "name-column quirk match");
        // The bind is the name column verbatim: a caller passing a
        // display name as the user id matches it, while the row's
        // actual actor_user_id does not participate via history.
        assert!(flow_participant(&f, "Owner User"));
        assert!(
            !flow_participant(&f, "someone-else"),
            "ids are not the retained bind"
        );
    }

    #[test]
    fn other_flow_gate_own_and_can_manage_blocker_arms() {
        let mut f = fact();
        f.step_primary_user_ids = Vec::new();
        // Nobody's flow: only own or (canManage && blocker) admits.
        assert!(!other_flow_admits(false, &f, "owner"));
        assert!(other_flow_admits(true, &f, "owner"));
        f.blocker = Some("No eligible staff member.".to_owned());
        assert!(
            !other_flow_admits(false, &f, "owner"),
            "no canManage, no admit"
        );
        f.can_manage = true;
        assert!(other_flow_admits(false, &f, "owner"));
        // JS truthiness: empty blocker never opens the manager arm.
        f.blocker = Some(String::new());
        assert!(!other_flow_admits(false, &f, "owner"));
        f.blocker = None;
        assert!(!other_flow_admits(false, &f, "owner"));
    }

    #[test]
    fn pending_approval_participant_still_admits_per_retained_gate() {
        for key in ["submitted", "in_review", "payment_draft"] {
            let mut f = fact();
            f.current_key = Some(key.to_owned());
            assert!(!f.can_act);
            assert!(flow_participant(&f, "reviewer"));
            assert!(
                other_flow_admits(false, &f, "reviewer"),
                "participant-only pending approval {key} admits per retained gate"
            );
            assert!(
                !other_flow_admits(false, &f, "stranger"),
                "non-participant pending approval {key} does not admit"
            );
            assert!(
                other_flow_admits(true, &f, "reviewer"),
                "own pending approval {key} still admits as requested"
            );
            f.can_act = true;
            assert!(
                other_flow_admits(false, &f, "reviewer"),
                "acting approver pending approval {key} admits"
            );
            f.can_act = false;
            f.can_manage = true;
            f.blocker = Some("No eligible staff member.".to_owned());
            assert!(
                other_flow_admits(false, &f, "reviewer"),
                "blocked manager pending approval {key} admits"
            );
        }
        let mut f = fact();
        f.current_key = Some("review".to_owned());
        assert!(other_flow_admits(false, &f, "reviewer"));
    }
}
