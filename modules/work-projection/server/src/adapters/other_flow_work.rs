//! Native Work Projection `otherFlowWork` source (Workflow F4 tail).
//!
//! Port of the retained `otherFlowWork(actor, reference)`
//! (`modules/workflow/server/src/application/flow-work.ts:18-50`):
//! commercial/financial owner documents (order, invoice, journal,
//! payroll) that belong in My Work. The retained per-kind gates are
//! preserved exactly: beta actors read nothing, a 403/404 from a
//! kind's owner rows skips only that kind, archived rows and
//! expense-claim invoices are skipped, reference mode additionally
//! requires per-row flow access (403/404 skips the row), and a row
//! is admitted only when the actor created it, participates in its
//! flow, or can manage it while it is blocked.
//!
//! Work Projection owns the gates and the fact mapping here; the
//! binding (composition) owns only the owner reads behind
//! [`OtherFlowWorkProbe`]: per-kind rows on the caller's connection
//! (Order via the registered commerce sales-order work-rows plan,
//! Invoice/Journal via the registered finance work-rows /
//! workflow-reference plans, Payroll via the native payroll owned
//! rows), the enriched flow resolution (the Workflow producer,
//! `PgEnrichedFlowRouting`), and the per-row reference access read
//! (the retained owner detail reads). The retained `prepare` and
//! per-row `policyRead` snapshot-cache steps are composition loci
//! around the probe calls and have no effect on the returned facts.

use crate::domain::work_card_availability::{WorkItemFact, WorkItemPresentation, WorkQueue};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use erpx_workflow_server::public::flow_work::{
    EnrichedFlowFact, flow_participant as workflow_flow_participant, flow_work_action_kind,
};
use sqlx::PgConnection;

type Error = PgTransactionError<BusinessError>;

/// One retained source kind, in retained evaluation order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OtherFlowKind {
    Order,
    Invoice,
    Journal,
    Payroll,
}

/// Retained source order (`otherFlowWork` sources array).
pub const OTHER_FLOW_KINDS: [OtherFlowKind; 4] = [
    OtherFlowKind::Order,
    OtherFlowKind::Invoice,
    OtherFlowKind::Journal,
    OtherFlowKind::Payroll,
];

impl OtherFlowKind {
    /// Retained Work item `type` / flow kind spelling.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Order => "order",
            Self::Invoice => "invoice",
            Self::Journal => "journal",
            Self::Payroll => "payroll",
        }
    }

    /// Owner row field the retained item title reads
    /// (`number` / `invoice_number` / `journal_number` / `pay_date`).
    pub fn title_field(self) -> &'static str {
        match self {
            Self::Order => "number",
            Self::Invoice => "invoice_number",
            Self::Journal => "journal_number",
            Self::Payroll => "pay_date",
        }
    }

    /// Owner row field the retained item `updatedAt` reads
    /// (`updated_at`, except journals read `created_at`).
    pub fn updated_field(self) -> &'static str {
        match self {
            Self::Journal => "created_at",
            _ => "updated_at",
        }
    }

    /// Retained item href for one row id. Payroll interpolates with
    /// `encodeURIComponent` exactly as retained.
    pub fn href(self, id: &str) -> String {
        match self {
            Self::Order => format!("/commerce/orders/{id}"),
            Self::Invoice => format!("/finance/invoices/{id}"),
            Self::Journal => format!("/finance/journals/{id}"),
            Self::Payroll => format!("/people/payroll/runs/{}", encode_uri_component(id)),
        }
    }
}

/// Percent-encodes one path segment exactly like `encodeURIComponent`.
fn encode_uri_component(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            )
        {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// Selected-work actor facts the source binds, projected by the
/// snapshot wiring from the authorized context (the retained
/// `WorkContext` fields the owner reads and gates consult).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OtherFlowWorkActor {
    pub holding_id: String,
    pub company_id: String,
    pub user_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub role: String,
    pub beta: bool,
}

/// One owner row projected to exactly the fields the retained source
/// reads: identity, title/updated values (already extracted from the
/// kind's title/updated columns by the binding), archive and
/// expense-claim skip facts, and the creator for the own gate.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OtherFlowWorkRow {
    pub kind: OtherFlowKind,
    pub id: String,
    pub title: String,
    pub updated_at: i64,
    pub archived_at: Option<String>,
    pub source_type: Option<String>,
    pub created_by: Option<String>,
}

/// One resolved flow aligned with a row: the enriched producer
/// fact. The v3 fact carries the current step key
/// (`flowWorkActionKind` reads `flow.current.key`) and the flow
/// state (`item.status = flow.state`) directly, so the mapping
/// needs no producer-wrapper projections.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OtherFlowResolved {
    pub fact: EnrichedFlowFact,
}

/// Retained per-row skip (`flow-work.ts` line 32): archived rows,
/// and expense-claim invoices, never reach flow resolution.
pub fn other_flow_skipped(row: &OtherFlowWorkRow) -> bool {
    row.archived_at
        .as_deref()
        .is_some_and(|value| !value.is_empty())
        || (row.kind == OtherFlowKind::Invoice
            && row.source_type.as_deref() == Some("expense_claim"))
}

/// Retained participation, delegated to the Workflow domain predicate.
pub fn other_flow_participant(fact: &EnrichedFlowFact, actor_user_id: &str) -> bool {
    workflow_flow_participant(fact, actor_user_id)
}

/// Retained admission gate (`flow-work.ts` line 37).
pub fn other_flow_admits(own: bool, fact: &EnrichedFlowFact, actor_user_id: &str) -> bool {
    own || workflow_flow_participant(fact, actor_user_id)
        || (fact.can_manage
            && fact.blocker.as_deref().is_some_and(|blocker| !blocker.is_empty()))
}

/// Retained queue derivation (`flow-work.ts` line 39).
pub fn other_flow_queue(fact: &EnrichedFlowFact) -> WorkQueue {
    if fact.can_act {
        WorkQueue::Todo
    } else if fact.has_current {
        WorkQueue::Waiting
    } else {
        WorkQueue::Completed
    }
}

/// Map one admitted row + resolved flow onto the shared availability
/// fact, mirroring the retained item construction (line 39). The
/// retained `category`/`setupReason` have no availability-fact slot
/// and are dropped here (exactly as the other sources); the
/// enrichment decoration overwrites responsible queue / next action
/// / blocker at assembly, so they stay vacant on the raw fact.
pub fn other_flow_item(
    row: &OtherFlowWorkRow,
    resolved: &OtherFlowResolved,
    actor_user_id: &str,
) -> Option<WorkItemFact> {
    if other_flow_skipped(row) {
        return None;
    }
    let own = row.created_by.as_deref() == Some(actor_user_id);
    if !other_flow_admits(own, &resolved.fact, actor_user_id) {
        return None;
    }
    let mut relationships = Vec::new();
    if own {
        relationships.push("requested".to_owned());
    }
    if resolved.fact.can_act {
        relationships.push("assigned".to_owned());
    }
    Some(WorkItemFact {
        category: None,
        setup_reason: None,
        id: row.id.clone(),
        kind: row.kind.as_str().to_owned(),
        queue: other_flow_queue(&resolved.fact),
        can_act: Some(resolved.fact.can_act),
        action_kind: Some(
            flow_work_action_kind(row.kind.as_str(), resolved.fact.current_key.as_deref())
                .to_owned(),
        ),
        relationships,
        updated_at: row.updated_at,
        source_id: Some(row.id.clone()),
        presentation: Some(WorkItemPresentation {
            title: row.title.clone(),
            detail: resolved
                .fact
                .current_action
                .clone()
                .unwrap_or_else(|| "No pending action".to_owned()),
            status: resolved.fact.state.clone().unwrap_or_default(),
            due_at: None,
            responsible_queue: String::new(),
            next_action: String::new(),
            blocker: None,
        }),
        href: row.kind.href(&row.id),
    })
}

/// Exact owner-unavailability error an unbound probe method returns,
/// so the snapshot degrades this source by its label instead of
/// publishing a fake-empty success (the `DomainWorkProbe` contract).
fn unbound_other_flow<T>() -> PgWorkFuture<'static, T, BusinessError> {
    Box::pin(async {
        Err(PgTransactionError::Business(BusinessError::new(
            FailureKind::Unavailable,
            "WORK_PROJECTION_SOURCE_UNBOUND",
            "The Work Projection probe is not bound for this source.",
        )))
    })
}

/// Cross-owner reads bound by composition on the caller's own Holding
/// connection. Exact contract: `other_flow_rows` returns the
/// owner-visible rows for one kind (reference rows in reference
/// mode); an owner refusal the retained source skips (403/404
/// `Business` errors) must arrive as an empty row list for that
/// kind's caller-side skip to be unnecessary — the source fn itself
/// also skips a kind whose rows read fails 403/404, so bindings may
/// either shape. `other_flow_facts` returns one resolved flow per
/// ref, aligned by index; a resolution failure is an `Err` that
/// fails the source read (the retained job-level policy).
/// `other_flow_require_access` is the reference-mode per-row owner
/// detail read; its 403/404 refusals skip the row in the source fn.
pub trait OtherFlowWorkProbe: Send + Sync {
    fn other_flow_rows<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _actor: &'a OtherFlowWorkActor,
        _now: TimestampMillis,
        _kind: OtherFlowKind,
        _reference: bool,
    ) -> PgWorkFuture<'a, Vec<OtherFlowWorkRow>, BusinessError> {
        unbound_other_flow()
    }

    fn other_flow_facts<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _actor: &'a OtherFlowWorkActor,
        _now: TimestampMillis,
        _refs: &'a [(OtherFlowKind, String)],
    ) -> PgWorkFuture<'a, Vec<OtherFlowResolved>, BusinessError> {
        unbound_other_flow()
    }

    fn other_flow_require_access<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _actor: &'a OtherFlowWorkActor,
        _kind: OtherFlowKind,
        _id: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        unbound_other_flow()
    }
}

fn skip_error(error: &BusinessError) -> bool {
    matches!(error.kind, FailureKind::Forbidden | FailureKind::NotFound)
}

/// The `otherFlowWork` source in retained order. Beta actors read
/// nothing. Each kind's rows read failing 403/404 skips only that
/// kind; every other failure propagates (the snapshot degradation
/// policy decides the label). Skipped rows never reach flow
/// resolution; reference mode additionally gates each surviving row
/// through the owner access read, skipping on 403/404.
pub async fn other_flow_work<P>(
    connection: &mut PgConnection,
    probe: &P,
    actor: &OtherFlowWorkActor,
    now: TimestampMillis,
    reference: bool,
) -> Result<Vec<WorkItemFact>, Error>
where
    P: OtherFlowWorkProbe,
{
    if actor.beta {
        return Ok(Vec::new());
    }
    let mut items = Vec::new();
    for kind in OTHER_FLOW_KINDS {
        let rows = match probe
            .other_flow_rows(connection, actor, now, kind, reference)
            .await
        {
            Ok(rows) => rows,
            Err(PgTransactionError::Business(error)) if skip_error(&error) => continue,
            Err(error) => return Err(error),
        };
        let mut survivors: Vec<OtherFlowWorkRow> = Vec::new();
        for row in rows {
            if other_flow_skipped(&row) {
                continue;
            }
            if reference {
                match probe
                    .other_flow_require_access(connection, actor, kind, &row.id)
                    .await
                {
                    Ok(()) => {}
                    Err(PgTransactionError::Business(error)) if skip_error(&error) => continue,
                    Err(error) => return Err(error),
                }
            }
            survivors.push(row);
        }
        if survivors.is_empty() {
            continue;
        }
        let refs: Vec<(OtherFlowKind, String)> =
            survivors.iter().map(|row| (kind, row.id.clone())).collect();
        let facts = probe
            .other_flow_facts(connection, actor, now, &refs)
            .await?;
        if facts.len() != survivors.len() {
            return Err(PgTransactionError::Business(BusinessError::new(
                FailureKind::Unavailable,
                "WORK_PROJECTION_OTHER_FLOW_FACTS_INCOMPLETE",
                "The Work Projection probe returned fewer resolved flows than requested.",
            )));
        }
        for (row, resolved) in survivors.iter().zip(facts.iter()) {
            if let Some(item) = other_flow_item(row, resolved, &actor.user_id) {
                items.push(item);
            }
        }
    }
    Ok(items)
}

#[cfg(test)]
#[path = "../../../../../tests/support/rust-postgres.rs"]
mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_workflow_server::public::flow_work::EnrichedPrimary;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn actor(beta: bool) -> OtherFlowWorkActor {
        OtherFlowWorkActor {
            holding_id: "holding".into(),
            company_id: "company".into(),
            user_id: "user-1".into(),
            branch_id: Some("branch-1".into()),
            department_id: None,
            role: "employee".into(),
            beta,
        }
    }

    fn row(kind: OtherFlowKind) -> OtherFlowWorkRow {
        OtherFlowWorkRow {
            kind,
            id: "row-1".into(),
            title: "Title".into(),
            updated_at: 42,
            archived_at: None,
            source_type: None,
            created_by: Some("user-1".into()),
        }
    }

    fn fact() -> EnrichedFlowFact {
        EnrichedFlowFact {
            can_act: true,
            has_current: true,
            current_action: Some("Approve".into()),
            current_team_name: Some("Team".into()),
            current_primary: Some(EnrichedPrimary {
                user_id: "user-1".into(),
                name: "User One".into(),
            }),
            blocker: None,
            step_primary_user_ids: vec!["user-1".into()],
            history_actor_names: vec![],
            history_actor_user_ids: vec![],
            can_manage: false,
            current_key: Some("submitted".into()),
            state: Some("in_review".into()),
            route_blocked_reason: None,
        }
    }

    fn resolved() -> OtherFlowResolved {
        OtherFlowResolved { fact: fact() }
    }

    #[test]
    fn kind_table_matches_retained_sources() {
        assert_eq!(
            OTHER_FLOW_KINDS.map(|k| k.as_str()),
            ["order", "invoice", "journal", "payroll"]
        );
        assert_eq!(OtherFlowKind::Order.title_field(), "number");
        assert_eq!(OtherFlowKind::Invoice.title_field(), "invoice_number");
        assert_eq!(OtherFlowKind::Journal.title_field(), "journal_number");
        assert_eq!(OtherFlowKind::Payroll.title_field(), "pay_date");
        assert_eq!(OtherFlowKind::Journal.updated_field(), "created_at");
        assert_eq!(OtherFlowKind::Order.updated_field(), "updated_at");
        assert_eq!(OtherFlowKind::Invoice.updated_field(), "updated_at");
        assert_eq!(OtherFlowKind::Payroll.updated_field(), "updated_at");
    }

    #[test]
    fn hrefs_match_retained_routes() {
        assert_eq!(OtherFlowKind::Order.href("o1"), "/commerce/orders/o1");
        assert_eq!(OtherFlowKind::Invoice.href("i1"), "/finance/invoices/i1");
        assert_eq!(OtherFlowKind::Journal.href("j1"), "/finance/journals/j1");
        assert_eq!(
            OtherFlowKind::Payroll.href("run 1/2"),
            "/people/payroll/runs/run%201%2F2"
        );
    }

    #[test]
    fn skip_predicate_covers_archived_and_expense_claim_invoices() {
        let mut archived = row(OtherFlowKind::Order);
        archived.archived_at = Some("2026-01-01".into());
        assert!(other_flow_skipped(&archived));
        let mut empty_archive = row(OtherFlowKind::Order);
        empty_archive.archived_at = Some(String::new());
        assert!(!other_flow_skipped(&empty_archive));
        let mut expense = row(OtherFlowKind::Invoice);
        expense.source_type = Some("expense_claim".into());
        assert!(other_flow_skipped(&expense));
        let mut sales = row(OtherFlowKind::Invoice);
        sales.source_type = Some("sales".into());
        assert!(!other_flow_skipped(&sales));
        let mut order_expense = row(OtherFlowKind::Order);
        order_expense.source_type = Some("expense_claim".into());
        assert!(!other_flow_skipped(&order_expense));
    }

    #[test]
    fn admission_gate_matrix() {
        let mut f = fact();
        // Participant via step primary.
        assert!(other_flow_admits(false, &f, "user-1"));
        // Participation quirk: history actor *name* compared to user id.
        f.step_primary_user_ids = vec![];
        f.history_actor_names = vec!["user-1".into()];
        assert!(other_flow_admits(false, &f, "user-1"));
        assert!(!other_flow_admits(false, &f, "other"));
        // Manager with a truthy blocker admits; empty blocker does not.
        f.history_actor_names = vec![];
        f.can_manage = true;
        f.blocker = Some("setup".into());
        assert!(other_flow_admits(false, &f, "other"));
        f.blocker = Some(String::new());
        assert!(!other_flow_admits(false, &f, "other"));
        // Own always admits.
        assert!(other_flow_admits(true, &f, "other"));
        for key in ["submitted", "in_review", "payment_draft"] {
            let mut p = fact();
            p.current_key = Some(key.to_owned());
            p.can_act = false;
            assert!(other_flow_admits(false, &p, "user-1"), "{key}");
            assert!(!other_flow_admits(false, &p, "other"), "{key}");
            assert!(other_flow_admits(true, &p, "user-1"), "{key}");
            p.can_act = true;
            assert!(other_flow_admits(false, &p, "user-1"), "{key}");
            p.can_act = false;
            p.can_manage = true;
            p.blocker = Some("setup".into());
            assert!(other_flow_admits(false, &p, "user-1"), "{key}");
        }
        let mut p = fact();
        p.current_key = Some("review".to_owned());
        p.can_act = false;
        assert!(other_flow_admits(false, &p, "user-1"));
    }

    #[test]
    fn item_mapping_mirrors_retained_item() {
        let item = other_flow_item(&row(OtherFlowKind::Order), &resolved(), "user-1").unwrap();
        assert_eq!(item.id, "row-1");
        assert_eq!(item.kind, "order");
        assert_eq!(item.queue, WorkQueue::Todo);
        assert_eq!(item.can_act, Some(true));
        assert_eq!(item.action_kind.as_deref(), Some("approval"));
        assert_eq!(item.relationships, ["requested", "assigned"]);
        assert_eq!(item.updated_at, 42);
        assert_eq!(item.source_id.as_deref(), Some("row-1"));
        assert_eq!(item.href, "/commerce/orders/row-1");
        let presentation = item.presentation.unwrap();
        assert_eq!(presentation.title, "Title");
        assert_eq!(presentation.detail, "Approve");
        assert_eq!(presentation.status, "in_review");
        assert_eq!(presentation.responsible_queue, "");
        assert_eq!(presentation.blocker, None);
    }

    #[test]
    fn item_mapping_queue_and_detail_fallbacks() {
        let mut r = resolved();
        r.fact.can_act = false;
        r.fact.has_current = true;
        r.fact.current_key = None;
        let item = other_flow_item(&row(OtherFlowKind::Invoice), &r, "user-1").unwrap();
        assert_eq!(item.queue, WorkQueue::Waiting);
        assert_eq!(item.action_kind.as_deref(), Some("work"));
        assert_eq!(item.relationships, ["requested"]);
        let mut done = resolved();
        done.fact.can_act = false;
        done.fact.has_current = false;
        done.fact.current_action = None;
        done.fact.state = None;
        let item = other_flow_item(&row(OtherFlowKind::Payroll), &done, "user-1").unwrap();
        assert_eq!(item.queue, WorkQueue::Completed);
        let presentation = item.presentation.unwrap();
        assert_eq!(presentation.detail, "No pending action");
        // No producer state reads as the retained empty status.
        assert_eq!(presentation.status, "");
    }

    /// Stub probe over scripted rows/facts; counts every read so the
    /// source order and skip behaviour are provable without a database.
    struct Stub {
        rows_by_kind: Vec<(OtherFlowKind, Result<Vec<OtherFlowWorkRow>, BusinessError>)>,
        reads: AtomicUsize,
        facts_calls: AtomicUsize,
        facts_short: bool,
        access_calls: AtomicUsize,
        access_error: Option<BusinessError>,
    }

    impl Stub {
        fn new() -> Self {
            Self {
                rows_by_kind: OTHER_FLOW_KINDS
                    .iter()
                    .map(|kind| (*kind, Ok(vec![row(*kind)])))
                    .collect(),
                reads: AtomicUsize::new(0),
                facts_calls: AtomicUsize::new(0),
                facts_short: false,
                access_calls: AtomicUsize::new(0),
                access_error: None,
            }
        }
    }

    impl OtherFlowWorkProbe for Stub {
        fn other_flow_rows<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a OtherFlowWorkActor,
            _now: TimestampMillis,
            kind: OtherFlowKind,
            _reference: bool,
        ) -> PgWorkFuture<'a, Vec<OtherFlowWorkRow>, BusinessError> {
            Box::pin(async move {
                self.reads.fetch_add(1, Ordering::SeqCst);
                for (scripted_kind, result) in &self.rows_by_kind {
                    if *scripted_kind == kind {
                        return match result {
                            Ok(rows) => Ok(rows.clone()),
                            Err(error) => Err(PgTransactionError::Business(error.clone())),
                        };
                    }
                }
                Ok(Vec::new())
            })
        }

        fn other_flow_facts<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a OtherFlowWorkActor,
            _now: TimestampMillis,
            refs: &'a [(OtherFlowKind, String)],
        ) -> PgWorkFuture<'a, Vec<OtherFlowResolved>, BusinessError> {
            Box::pin(async move {
                self.facts_calls.fetch_add(1, Ordering::SeqCst);
                assert!(refs.iter().all(|(_, id)| id == "row-1"));
                let mut facts: Vec<OtherFlowResolved> =
                    refs.iter().map(|_| resolved()).collect();
                if self.facts_short {
                    facts.truncate(facts.len().saturating_sub(1));
                }
                Ok(facts)
            })
        }

        fn other_flow_require_access<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a OtherFlowWorkActor,
            _kind: OtherFlowKind,
            _id: &'a str,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async move {
                self.access_calls.fetch_add(1, Ordering::SeqCst);
                match &self.access_error {
                    Some(error) => Err(PgTransactionError::Business(error.clone())),
                    None => Ok(()),
                }
            })
        }
    }

    // The stub ports never touch the connection, so the source proofs
    // run on a leased fixture database handle (skipped when no test
    // admin URL is configured, like every other DB-gated proof).
    use super::fixture;

    #[tokio::test]
    async fn source_beta_kind_skip_and_reference_gate_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            let mut connection = pool.raw().acquire().await.unwrap();
            let now = TimestampMillis::new(1);

            // Beta: no reads at all.
            let stub = Stub::new();
            let items = other_flow_work(&mut connection, &stub, &actor(true), now, false)
                .await
                .unwrap();
            assert!(items.is_empty());
            assert_eq!(stub.reads.load(Ordering::SeqCst), 0);

            // Invoice kind 404 skips only that kind; others flow through.
            let mut stub = Stub::new();
            stub.rows_by_kind[1] = (
                OtherFlowKind::Invoice,
                Err(BusinessError::new(
                    FailureKind::NotFound,
                    "INVOICE_NOT_FOUND",
                    "gone",
                )),
            );
            let items = other_flow_work(&mut connection, &stub, &actor(false), now, false)
                .await
                .unwrap();
            assert_eq!(items.len(), 3);
            assert!(items.iter().all(|item| item.kind != "invoice"));
            assert_eq!(stub.access_calls.load(Ordering::SeqCst), 0);

            // Reference mode: access 403 skips every row.
            let mut stub = Stub::new();
            stub.access_error = Some(BusinessError::new(
                FailureKind::Forbidden,
                "FORBIDDEN",
                "no",
            ));
            let items = other_flow_work(&mut connection, &stub, &actor(false), now, true)
                .await
                .unwrap();
            assert!(items.is_empty());
            assert_eq!(stub.facts_calls.load(Ordering::SeqCst), 0);

            // A short fact list fails the source instead of dropping rows.
            let mut stub = Stub::new();
            stub.facts_short = true;
            assert!(matches!(
                other_flow_work(&mut connection, &stub, &actor(false), now, false).await,
                Err(PgTransactionError::Business(ref error))
                    if matches!(error.kind, FailureKind::Unavailable)
            ));
        })
        .await;
    }
}
