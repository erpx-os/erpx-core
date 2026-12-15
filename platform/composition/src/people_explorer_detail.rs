//! People explorer-detail composition assembly (register [5]): lifecycle +
//! editorNodes legs bound, aggregate fail-closed until remaining legs bind.

use erpx_people_payroll_server::public::native_r3_explorer_detail::{
    unavailable, ExplorerActor, ExplorerDetailPort, ExplorerFuture, SelectionFacts,
    SelectionKind,
};
use erpx_people_payroll_server::public::native_r3_people_core::{
    CoreFuture, DirectoryOptionsPort, LifecyclePort, PeopleCoreActor, PgDirectoryOptions,
};
use erpx_people_payroll_server::public::people_lifecycle_data::{
    PeopleLifecycleDataActor, PeopleLifecycleDataPort, PgPeopleLifecycleData,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use serde_json::{json, Map, Value};
use std::sync::Arc;

pub struct PeopleExplorerDetail {
    lifecycle: Arc<dyn PeopleLifecycleDataPort>,
    directory_options: Arc<PgDirectoryOptions>,
    // TODO(leg): bind proven owner reads before the [5] flip; each
    // unbound leg fails closed in detail() below (never silent nulls
    // on gated-on tabs). Known shapes at HEAD (r63d04 gap table):
    //   organization -> search-shaped organizationOverview (r63d04/01)
    //   privatePerson -> PgPersonDetail (r63d04/02)
    //   staff/groups/history -> direct binds (r63d04/04)
    //   branding/administration/authority -> r63d04/03 (W1-W5 gated)
}

impl PeopleExplorerDetail {
    /// Holding pool (`pools[i+1]`) runs both legs (files 01/02);
    /// control pool kept for parity with PeopleAccessData::bind
    /// (people_access_data.rs:39-46) and future control-plane legs.
    pub fn bind(
        holding: DatabasePool,
        _control: DatabasePool,
        lifecycle: Arc<dyn PeopleLifecycleDataPort>,
        directory_options: Arc<PgDirectoryOptions>,
    ) -> Self {
        let _ = holding;
        Self {
            lifecycle,
            directory_options,
        }
    }

    /// Convenience constructor for the lead's PDA block (file 04):
    /// builds both Pg legs over the holding pool.
    /// PURCHASES: None on this path, deliberately. The purchases merge
    /// needs PurchaseControlsPort over a PeopleCoreActor carrying the
    /// verified `role` (binds $3; NULL = fail-closed miss,
    /// people_purchase_controls.rs:67-82). Slice-A W1 now carries the
    /// verified role on ExplorerActor and `lifecycle_actor` passes it
    /// through, but this constructor still binds no controls port:
    /// PgPurchases needs the catalogue, which `bind_pg` does not take
    /// (r63d04 draft 05 hoists it at the PDA mount). None omits the
    /// optional `purchases` key (file 01 bind doc); detail() still
    /// fails closed overall, so no client-visible gap opens. Never
    /// synthesize a role here.

    pub fn bind_pg(holding: DatabasePool, control: DatabasePool) -> Self {
        Self::bind(
            holding.clone(),
            control,
            Arc::new(PgPeopleLifecycleData::bind(holding.clone(), None)),
            Arc::new(PgDirectoryOptions::new(holding)),
        )
    }

    fn lifecycle_actor(actor: &ExplorerActor) -> PeopleLifecycleDataActor {
        // ExplorerActor fields: domain.rs (widened). holding_id stays
        // None: the file-01 GPO leg is company-keyed direct SQL (no
        // holding needed). role passes through the verified W1 value;
        // absent header -> None -> NULL bind -> purchases miss
        // (fail-closed, people_purchase_controls.rs:67-82).
        PeopleLifecycleDataActor {
            company_id: actor.company_id.clone(),
            user_id: actor.user_id.clone(),
            assignment_id: Some(actor.assignment_id.clone()),
            role: actor.role.clone(),
            holding_id: None,
            branch_id: actor.branch_id.clone(),
            department_id: actor.department_id.clone(),
            permissions: actor.permissions.clone(),
        }
    }


    fn core_actor(actor: &ExplorerActor) -> PeopleCoreActor {
        // Projection precedent: people_access_data.rs:48-64 +
        // r62c01/02B. W1 role and W4 session pass through verified;
        // DirectoryOptionsPort itself reads only
        // company/branch/department.
        PeopleCoreActor {
            company_id: actor.company_id.clone(),
            user_id: actor.user_id.clone(),
            assignment_id: Some(actor.assignment_id.clone()),
            role: actor.role.clone(),
            branch_id: actor.branch_id.clone(),
            department_id: actor.department_id.clone(),
            holding_id: None,
            permissions: actor.permissions.clone(),
            session_id: actor.session_id.clone(),
        }
    }

    /// Retained lifecycle gate, proven twice: TS
    /// application/people-explorer-detail.ts:36 and slice-A
    /// http.rs:387-392. Sent only when can_manage && local &&
    /// ((restricted && (employment||history)) || settings).
    fn lifecycle_on_gate(actor: &ExplorerActor, facts: &SelectionFacts, tab: &str) -> bool {
        let local = facts.company_id == actor.company_id;
        let restricted = facts.person_id.is_some()
            && local
            && (actor.can_manage() || actor.can_read_pay());
        let on = |name: &str| tab.eq_ignore_ascii_case(name);
        actor.can_manage()
            && local
            && ((restricted && (on("employment") || on("history"))) || on("settings"))
    }

    /// Retained editorNodes gate, proven twice: TS
    /// application/people-explorer-detail.ts:33 and slice-A
    /// http.rs:380-383 (`restricted && can_manage && tab=="profile"`,
    /// else `[]`). Same restricted/local projection as above.
    fn editor_nodes_on_gate(actor: &ExplorerActor, facts: &SelectionFacts, tab: &str) -> bool {
        let local = facts.company_id == actor.company_id;
        let restricted = facts.person_id.is_some()
            && local
            && (actor.can_manage() || actor.can_read_pay());
        actor.can_manage() && restricted && tab.eq_ignore_ascii_case("profile")
    }
}

impl ExplorerDetailPort for PeopleExplorerDetail {
    fn detail<'a>(
        &'a self,
        actor: &'a ExplorerActor,
        _kind: SelectionKind,
        _id: &'a str,
        facts: &'a SelectionFacts,
        tab: &'a str,
        _archived: bool,
        _changes: &'a [(String, String)],
    ) -> ExplorerFuture<'a, Value> {
        Box::pin(async move {
            // Lifecycle leg (file 01): full object on-gate, Null
            // off-gate (http.rs:387-392 nulls off-gate regardless;
            // never pay the reads off-gate).
            let lifecycle = if Self::lifecycle_on_gate(actor, facts, tab) {
                self.lifecycle
                    .lifecycle_data(&Self::lifecycle_actor(actor))
                    .await?
            } else {
                Value::Null
            };
            // DirectoryOptions leg (file 02): bare array on-gate,
            // [] off-gate (TS Promise.resolve([]); http.rs:381).
            let editor_nodes = if Self::editor_nodes_on_gate(actor, facts, tab) {
                self.directory_options
                    .options(&Self::core_actor(actor))
                    .await?
            } else {
                json!([])
            };
            let mut out = Map::new();
            out.insert("lifecycle".to_owned(), lifecycle);
            out.insert("editorNodes".to_owned(), editor_nodes);
            // FAIL-CLOSED until every remaining leg binds:
            // organization / privatePerson / groups / staffOptions /
            // history / branding / authority (REPORT.md). The two
            // legs above are exercised only by owner/composition
            // unit tests until then — http.rs substitutes Null/[]
            // only for fields the port omits on its OWN gates, so
            // emitting this partial aggregate would silently null
            // gated-on tabs. Err(unavailable()) -> 503, never a
            // half-shape 200. (PDA mount in file 04 is therefore
            // safe to land before the flip: the route answers 503
            // for detail until the aggregate completes.)
            let _ = out;
            Err(unavailable())
        })
    }
}

/// People-core adapter: lets bind_people_core_ports flip
/// `lifecycle: None` -> `Some(...)` (people_hr_settings_bind.rs:269
/// at fc347cccea) over the file-01 impl. PeopleCoreActor fields:
/// native_r3_people_core/application.rs:103-116; LifecyclePort
/// trait :139-141 (Fake-only impl at HEAD :889). r64e03: `role`
/// passes through (people-core http parses x-erpx-context-role,
/// native_r3_people_core/http.rs:22,277) so the purchases merge
/// inside lifecycle_data keeps the verified role on this path.
pub struct LifecycleCoreAdapter(pub Arc<dyn PeopleLifecycleDataPort>);

impl LifecyclePort for LifecycleCoreAdapter {
    fn lifecycle(&self, actor: &PeopleCoreActor) -> CoreFuture<'_, Value> {
        let actor = PeopleLifecycleDataActor {
            company_id: actor.company_id.clone(),
            user_id: actor.user_id.clone(),
            assignment_id: actor.assignment_id.clone(),
            role: actor.role.clone(),
            holding_id: actor.holding_id.clone(),
            branch_id: actor.branch_id.clone(),
            department_id: actor.department_id.clone(),
            permissions: actor.permissions.clone(),
        };
        let port = self.0.clone();
        Box::pin(async move { port.lifecycle_data(&actor).await })
    }
}
