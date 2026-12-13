//! Native Work Projection navigation read.
//!
//! Composes the existing native snapshot and capability reads on the caller's
//! retained serializable Holding transaction. The Home unread count is
//! supplied by the caller; routing attention is either the caller-supplied
//! fact or, when a routing probe is bound, resolved over the composed
//! snapshot items' flows on this same transaction. This module opens no
//! transaction, reads no HTTP request and grants no authority.
use crate::adapters::work_capability_probes::{
    InventoryPreparation, RoutingAttentionProbe, WorkCapabilityScope, read_work_capabilities,
    routing_attention_available, routing_item_refs,
};
use crate::adapters::work_snapshot_read::{
    DomainWorkProbe, NativeWorkSnapshot, read_native_work_snapshot_with_domain_probe,
};
use crate::domain::work_card_availability::WorkSnapshotFact;
use crate::domain::work_navigation::{WorkNavigationFact, WorkNavigationFacts, work_navigation};
use crate::domain::work_navigation_wire::navigation_snapshot_json;
use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
use erpx_platform_runtime_server::public::http_support::serde_json::Value;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, TimestampMillis};
use sqlx::PgConnection;

type Error = PgTransactionError<BusinessError>;

/// Owner facts still unwired when composition has bound the Expense
/// creation probe but not the routing probe (see
/// `work_capability_probes::RoutingAttentionProbe`): only cross-owner flow
/// routing remains an explicit source gap.
pub const UNAVAILABLE_WORK_OWNER_FACTS_WITH_EXPENSE_PROBE: &'static [&'static str] =
    &["workflowRoutingWork"];

/// The mirror gap list while only the routing probe is bound: the expense
/// creation fact alone stays an explicit source gap.
pub const UNAVAILABLE_WORK_OWNER_FACTS_WITH_ROUTING_PROBE: &'static [&'static str] =
    &["expenseCreationWork"];

/// Both owner facts while neither probe is bound. Publishing a fabricated
/// expense admission or routing flag would turn an unavailable owner into
/// a successful-looking Work count, so both facts stay explicit source
/// gaps until their probes are bound on the caller's connection.
pub const UNAVAILABLE_WORK_OWNER_FACTS_WITHOUT_PROBES: &'static [&'static str] =
    &["expenseCreationWork", "workflowRoutingWork"];

/// No owner-fact gaps once both probes are bound: a bound probe that
/// returns `false` is an exact denial, never a missing source.
pub const UNAVAILABLE_WORK_OWNER_FACTS_WITH_BOTH_PROBES: &'static [&'static str] = &[];

/// Selects the exact retained gap list for the bound-probe state. A bound
/// probe that returns `false` drops the `expense` creation kind inside the
/// capability facts (and leaves routing `false`); it does not re-add its
/// source gap.
pub fn unavailable_work_owner_facts(
    expense_probe_bound: bool,
    routing_probe_bound: bool,
) -> &'static [&'static str] {
    match (expense_probe_bound, routing_probe_bound) {
        (true, true) => UNAVAILABLE_WORK_OWNER_FACTS_WITH_BOTH_PROBES,
        (true, false) => UNAVAILABLE_WORK_OWNER_FACTS_WITH_EXPENSE_PROBE,
        (false, true) => UNAVAILABLE_WORK_OWNER_FACTS_WITH_ROUTING_PROBE,
        (false, false) => UNAVAILABLE_WORK_OWNER_FACTS_WITHOUT_PROBES,
    }
}

/// Keep unwired owner facts in the explicit gap list. An absent owner is never
/// converted into an empty successful read.
fn extend_unavailable_sources(
    mut sources: Vec<&'static str>,
    owner_facts: &'static [&'static str],
) -> Vec<&'static str> {
    sources.extend_from_slice(owner_facts);
    sources
}

/// Already-authorized facts for one selected Work context.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativeWorkNavigationRequest {
    pub beta: bool,
    pub inventory: InventoryPreparation,
    pub expense_available: bool,
    /// Owner facts that are not wired to a real port yet. Never synthesized.
    pub unavailable_owner_facts: &'static [&'static str],
    /// `unreadHomeCount` from the Collaboration Home cursor owner read.
    pub home_unread: i64,
    pub include_attention: bool,
    /// `work.items.some(item => workMatchesView(item, "routing"))` from the
    /// owner flow enrichment; the availability snapshot carries no flow.
    /// Used only when no routing probe is bound; a bound probe resolves
    /// this fact over the composed snapshot items instead.
    pub routing_attention: bool,
}

/// The exact `navigationSnapshot` shape without page authority.
pub async fn read_native_work_navigation(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    request: NativeWorkNavigationRequest,
    now: TimestampMillis,
) -> Result<WorkNavigationFact, Error> {
    read_native_work_navigation_with_routing_probe(connection, current, request, None, now).await
}

/// Same read with the composition-bound routing probe applied. When bound,
/// routing attention is resolved over the composed (merged) snapshot items
/// exactly like the retained flow enrichment — exempt item kinds are never
/// resolved, so they can never match — and `request.routing_attention` is
/// ignored. When unbound, the caller-supplied fact stands and the caller
/// keeps `workflowRoutingWork` in its explicit gap list. A probe error
/// fails the read; per-item refusals arrive as `None` facts and skip.
pub(crate) async fn read_native_work_navigation_with_routing_probe(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    request: NativeWorkNavigationRequest,
    routing_probe: Option<&dyn RoutingAttentionProbe>,
    now: TimestampMillis,
) -> Result<WorkNavigationFact, Error> {
    read_native_work_navigation_with_probes(connection, current, request, None, routing_probe, now)
        .await
}

/// Same read with the composition-bound probes applied. When a domain
/// probe is bound, the snapshot composes the F3/F4 owner sources through
/// it (a failed owner read degrades by its exact label, exactly like the
/// native snapshot backend); when unbound, every applicable domain
/// source stays an explicit label gap and the navigation fact stays
/// incomplete. An absent owner is never converted into an empty read.
pub(crate) async fn read_native_work_navigation_with_probes(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    request: NativeWorkNavigationRequest,
    domain_probe: Option<&dyn DomainWorkProbe>,
    routing_probe: Option<&dyn RoutingAttentionProbe>,
    now: TimestampMillis,
) -> Result<WorkNavigationFact, Error> {
    let snapshot =
        read_native_work_snapshot_with_domain_probe(connection, current, now, domain_probe).await?;
    let NativeWorkSnapshot {
        items,
        unavailable_sources,
    } = snapshot;
    let routing_attention = match routing_probe {
        Some(probe) => {
            let refs = routing_item_refs(&items);
            routing_attention_available(probe, connection, current, &refs, now).await?
        }
        None => request.routing_attention,
    };
    let workspace = current.selection().workspace();
    let scope = WorkCapabilityScope {
        company_id: workspace.company_id.as_str(),
        user_id: current.user_id().as_str(),
        branch_id: workspace.branch_id.as_ref().map(|id| id.as_str()),
        department_id: workspace.department_id.as_ref().map(|id| id.as_str()),
        beta: request.beta,
    };
    let capabilities = read_work_capabilities(
        connection,
        &scope,
        now.get(),
        request.inventory,
        request.expense_available,
    )
    .await?;
    let unavailable_sources =
        extend_unavailable_sources(unavailable_sources, request.unavailable_owner_facts);
    let facts = WorkSnapshotFact { items };
    Ok(work_navigation(WorkNavigationFacts {
        snapshot: &facts,
        unavailable_sources: &unavailable_sources,
        capabilities: &capabilities,
        home_unread: request.home_unread,
        include_attention: request.include_attention,
        routing_attention,
    }))
}

/// Executes the owner SQL reader and renders the selected navigation cards.
pub async fn read_work_navigation_snapshot(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    request: NativeWorkNavigationRequest,
    now: TimestampMillis,
) -> Result<Value, Error> {
    let fact = read_native_work_navigation(connection, current, request, now).await?;
    Ok(navigation_snapshot_json(&fact, now.get()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unwired_owner_facts_remain_explicit_source_gaps() {
        assert_eq!(
            extend_unavailable_sources(
                vec!["supportWork"],
                UNAVAILABLE_WORK_OWNER_FACTS_WITHOUT_PROBES
            ),
            vec!["supportWork", "expenseCreationWork", "workflowRoutingWork"]
        );
        assert_eq!(
            extend_unavailable_sources(vec!["supportWork"], &[]),
            vec!["supportWork"]
        );
    }

    #[test]
    fn bound_probes_close_only_their_own_gaps() {
        assert_eq!(
            unavailable_work_owner_facts(false, false),
            &["expenseCreationWork", "workflowRoutingWork"]
        );
        assert_eq!(
            unavailable_work_owner_facts(true, false),
            &["workflowRoutingWork"]
        );
        assert_eq!(
            unavailable_work_owner_facts(false, true),
            &["expenseCreationWork"]
        );
        assert_eq!(
            unavailable_work_owner_facts(true, true),
            UNAVAILABLE_WORK_OWNER_FACTS_WITH_BOTH_PROBES
        );
        assert!(
            unavailable_work_owner_facts(true, true).is_empty(),
            "both bound probes must leave no owner-fact gap open"
        );
        assert!(
            !unavailable_work_owner_facts(true, false).contains(&"expenseCreationWork"),
            "a bound expense probe must never leave the expense source gap open"
        );
        assert!(
            !unavailable_work_owner_facts(false, true).contains(&"workflowRoutingWork"),
            "a bound routing probe must never leave the routing source gap open"
        );
    }
}
