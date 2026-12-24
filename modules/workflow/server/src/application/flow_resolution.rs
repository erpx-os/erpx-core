//! Native flow-resolution batch application for routing attention.
//!
//! Applies the exact retained failure contract over one
//! `resolveFlow(actor, kind, id)` batch (the navigation enrichment in
//! `application/flow-work.ts` over `adapters/flow-routing.ts`):
//!
//! - one aligned fact per input ref, in input order;
//! - an unknown kind (outside the eleven) yields `None` without a read:
//!   its retained flow-record read 404s and the owner skips the item;
//! - a per-item `Forbidden`/`NotFound` business error (the retained
//!   403/404 skip, including purchase-guard refusals) yields `None` for
//!   that item only;
//! - any other error — business or persistence, from an item read or
//!   from `companyAuthority` — fails the whole batch unchanged;
//! - `canManage` is the single `companyAuthority(actor)` result (the
//!   retained read re-derives it per flow, but it depends only on the
//!   actor) and is read once, after the item reads, exactly where
//!   `readFlow` awaits it; when no item resolved there is nothing to
//!   attach it to and it is not read.
//!
//! The per-item read itself (purchase guard, flow record, step
//! definitions, document decoration) stays behind
//! [`FlowItemResolver`]: those owner reads have no native port yet and
//! composition binds them. This module owns only the batch contract.
//! Reads are sequential: one transaction on one client stays
//! deterministic (the retained pooled fan-out observes the same facts).
use crate::domain::flow_resolution::{
    ExpenseRouteFact, FlowResolutionActor, FlowResolutionRef, InvoiceRequestFact, MarkedCountKind,
    OrderFlowFacts, PurchasedAccess, RequestRouteStepFact, ResolvedFlowFact, RoutingFlowFact,
    assemble,
};
use crate::domain::flow_work::EnrichedFlowFact;
use crate::domain::routing_attention::FlowKind;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use std::future::Future;
use std::pin::Pin;

/// One retained `resolveFlow` read, projected to its routing subset.
/// Implementations run the kind's purchase guard first (see
/// `domain::flow_resolution::purchase_guard`), then the flow read, on
/// the caller's connection; a guard or record refusal surfaces as a
/// `Forbidden`/`NotFound` business error so the batch driver skips the
/// item. Any other error fails the batch.
pub trait FlowItemResolver: Send + Sync {
    fn resolve_flow_item<'a>(
        &'a self,
        connection: &'a mut sqlx::PgConnection,
        actor: &'a FlowResolutionActor,
        kind: FlowKind,
        id: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, ResolvedFlowFact, BusinessError>;
}

/// One retained `resolveFlow` read, projected to the enrichment
/// subset (`EnrichedFlowFact`: `canAct`, current action/team/primary,
/// blocker). Same contract as [`FlowItemResolver`] — purchase guard
/// first, refusals as `Forbidden`/`NotFound` business errors — over
/// the parallel enriched batch below. The routing batch never reads
/// this trait, so existing resolvers are unaffected until they also
/// implement it.
pub trait EnrichedFlowItemResolver: Send + Sync {
    fn resolve_enriched_item<'a>(
        &'a self,
        connection: &'a mut sqlx::PgConnection,
        actor: &'a FlowResolutionActor,
        kind: FlowKind,
        id: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, EnrichedFlowFact, BusinessError>;
}

/// The unbound default: a composition that reaches the enriched
/// batch without binding a resolver fails loudly per item (a
/// non-skip error, so the whole batch fails) instead of silently
/// dropping items or fabricating `canAct`.
impl EnrichedFlowItemResolver for () {
    fn resolve_enriched_item<'a>(
        &'a self,
        _connection: &'a mut sqlx::PgConnection,
        _actor: &'a FlowResolutionActor,
        _kind: FlowKind,
        _id: &'a str,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, EnrichedFlowFact, BusinessError> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "FLOW_ENRICHED_PORT_UNAVAILABLE",
                "This flow resolver does not produce enriched flow facts.",
            )
            .into())
        })
    }
}

/// The Inventory purchase guards the retained flow-routing adapter
/// runs before resolving `stock_count`/`transfer`
/// (`requireCountPurchasedRead` / `requireTransferPurchasedRead`):
/// disabled enforcement admits with `None` and no source check;
/// otherwise a missing history fact is `Forbidden PACKAGE_REQUIRED`
/// and a missing scoped source row is `NotFound` — both skip the item
/// in the batch driver. Composition binds the Inventory owner port
/// (`require_count_flow_read` / `require_transfer_flow_read`) here.
/// Marked initial-physical-stock authority revalidation, bound by
/// composition to the Inventory owner port
/// (`MarkedCountAuthorityPort`): current queued authority, source
/// proof, and per-kind history purchases for marked counts. The
/// `()` implementation is the unbound default: it refuses every
/// marked count with the retained loud code.
pub trait MarkedCountAuthorityPort: Send + Sync {
    fn require_marked_authority<'a>(
        &'a self,
        connection: &'a mut sqlx::PgConnection,
        actor: &'a FlowResolutionActor,
        kind: MarkedCountKind,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, (), BusinessError>;
}

impl MarkedCountAuthorityPort for () {
    fn require_marked_authority<'a>(
        &'a self,
        _connection: &'a mut sqlx::PgConnection,
        _actor: &'a FlowResolutionActor,
        _kind: MarkedCountKind,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "FLOW_COUNT_MARKED_PORT_UNAVAILABLE",
                "Marked initial physical stock counts are not covered by this flow port yet.",
            )
            .into())
        })
    }
}

pub trait InventoryFlowPurchaseGuard: Send + Sync {
    fn count_access<'a>(
        &'a self,
        connection: &'a mut sqlx::PgConnection,
        actor: &'a FlowResolutionActor,
        id: &'a str,
        authority: &'a dyn MarkedCountAuthorityPort,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Option<PurchasedAccess>, BusinessError>;

    fn transfer_access<'a>(
        &'a self,
        connection: &'a mut sqlx::PgConnection,
        actor: &'a FlowResolutionActor,
        id: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Option<PurchasedAccess>, BusinessError>;
}

/// The People Payroll workforce purchase guard the retained
/// flow-routing adapter runs before resolving `leave`
/// (`requireWorkforceFlowHistory`): disabled enforcement admits with
/// `None`; otherwise the scoped source must be visible
/// (`NotFound WORKFORCE_SOURCE_NOT_FOUND`) and the `history` purpose
/// must be granted (`Forbidden` purchase code) — both skip the item
/// in the batch driver. Composition binds the People Payroll owner
/// port (`require_leave_flow_read`) here.
pub trait WorkforceFlowPurchaseGuard: Send + Sync {
    /// Payroll purchased-access read for the decoration
    /// (`payrollPurchasedAccess`): disabled enforcement admits with
    /// `None` and no authority check; otherwise the current
    /// assignment must still be valid (`PAYROLL_ACCESS_CHANGED`)
    /// and the `people.payroll` facts are returned for the
    /// decoration's history/settle rules. Composition binds the
    /// People Payroll owner port here (to be landed; see the
    /// payroll resolver documentation).
    fn payroll_access<'a>(
        &'a self,
        connection: &'a mut sqlx::PgConnection,
        actor: &'a FlowResolutionActor,
        id: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Option<PurchasedAccess>, BusinessError>;

    fn leave_access<'a>(
        &'a self,
        connection: &'a mut sqlx::PgConnection,
        actor: &'a FlowResolutionActor,
        id: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Option<PurchasedAccess>, BusinessError>;
}

/// The Finance legacy-journal fence the retained flow-routing
/// adapter runs before resolving `journal`
/// (`requireLegacyFinanceJournal`): a native Field-owned journal is
/// refused `Unavailable`, which fails the whole batch (it is neither
/// `Forbidden` nor `NotFound`). There is no access fact and no
/// decoration for journal. Composition binds the Finance owner port
/// (`require_journal_flow_read`) here.
pub trait JournalFlowGuard: Send + Sync {
    fn journal_guard<'a>(
        &'a self,
        connection: &'a mut sqlx::PgConnection,
        actor: &'a FlowResolutionActor,
        id: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, (), BusinessError>;
}

/// The Commerce purchase guard the retained flow-routing adapter
/// runs before resolving `order` (`requireCommerceFlowHistory`):
/// disabled enforcement admits with `None`; otherwise a missing
/// source is `NotFound FLOW_NOT_FOUND`, a scoped mismatch is
/// `NotFound ORDER_NOT_FOUND`, a stale assignment is `Forbidden
/// COMMERCE_ACCESS_CHANGED`, and an enforced history denial is the
/// catalogue decision code — the `NotFound`/`Forbidden` arms skip
/// the item in the batch driver. Composition binds the Commerce
/// owner port (`require_order_flow_read`) here.
pub trait CommerceFlowPurchaseGuard: Send + Sync {
    fn order_access<'a>(
        &'a self,
        connection: &'a mut sqlx::PgConnection,
        actor: &'a FlowResolutionActor,
        id: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Option<PurchasedAccess>, BusinessError>;
}

/// The per-item Commerce facts read for `order` (record subset,
/// service-order witness, pending/ready/stock-GL fulfillment
/// witnesses). Composition binds the Commerce owner port
/// (`read_order_flow_facts`) here; `None` mirrors its absent-record
/// arm and resolves the item as `FLOW_NOT_FOUND`.
pub trait CommerceOrderFlowFactsPort: Send + Sync {
    fn order_facts<'a>(
        &'a self,
        connection: &'a mut sqlx::PgConnection,
        actor: &'a FlowResolutionActor,
        id: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Option<OrderFlowFacts>, BusinessError>;
}

/// The Finance legacy-invoice fence the retained flow-routing
/// adapter runs before resolving `invoice`
/// (`requireLegacyFinanceInvoiceFlow`): a native Field-owned invoice
/// is refused `Unavailable` (`NATIVE_SERVICE_INVOICE_FLOW_REQUIRED`),
/// which fails the whole batch (it is neither `Forbidden` nor
/// `NotFound`). The landed Finance port carries no purchase access
/// fact, so a passed fence admits with `None` and there is no
/// invoice decoration (`manage_blocked` stays false). Composition
/// binds the Finance owner port (`require_invoice_flow_read`) here.
pub trait InvoiceFlowGuard: Send + Sync {
    fn invoice_access<'a>(
        &'a self,
        connection: &'a mut sqlx::PgConnection,
        actor: &'a FlowResolutionActor,
        id: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Option<PurchasedAccess>, BusinessError>;
}

/// The per-item invoice facts the bound owner ports read: the
/// Records linked-request fact (only for `commerce_fulfillment`
/// sources), the Finance linked-journal `posted_by` (only when the
/// invoice carries a journal), and the People Payroll
/// `spendingUsers` pools by role (strict snapshots and payable
/// invoices). Composition binds `read_definitions_request`,
/// `read_workflow_journal_posted_by` and `spending_users` here.
pub trait InvoiceFlowFactsPort: Send + Sync {
    fn invoice_request<'a>(
        &'a self,
        connection: &'a mut sqlx::PgConnection,
        actor: &'a FlowResolutionActor,
        source_id: Option<&'a str>,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Option<InvoiceRequestFact>, BusinessError>;

    fn invoice_journal_posted_by<'a>(
        &'a self,
        connection: &'a mut sqlx::PgConnection,
        actor: &'a FlowResolutionActor,
        journal_id: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Option<String>, BusinessError>;

    fn invoice_spending_users<'a>(
        &'a self,
        connection: &'a mut sqlx::PgConnection,
        actor: &'a FlowResolutionActor,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
        role: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<String>, BusinessError>;
}

/// The People Payroll expense purchase guard the retained
/// flow-routing adapter runs before resolving `expense`
/// (`requireExpensePurchasedHistory`, actor-scoped): disabled
/// enforcement admits with `None`; otherwise the `history` purpose
/// must be granted (`Forbidden` catalogue denial) and the current
/// assignment must still be valid. Composition binds the People
/// Payroll owner port here.
pub trait ExpenseFlowGuard: Send + Sync {
    fn expense_access<'a>(
        &'a self,
        connection: &'a mut sqlx::PgConnection,
        actor: &'a FlowResolutionActor,
        id: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Option<PurchasedAccess>, BusinessError>;
}

/// The expense route-stack reads the retained `definitions()`
/// expense branch consumes: the fresh spending route (only when no
/// approval steps are saved), pool-candidate revalidation for saved
/// steps carrying an approver pool, and strict `spendingUsers`
/// pools. Composition binds the People Payroll route ports here.
pub struct ExpenseRouteInput<'a> {
    pub company: &'a str,
    pub owner_user_id: &'a str,
    pub excluded: &'a [&'a str],
    pub payment: bool,
    pub now: TimestampMillis,
}

pub trait ExpenseFlowFactsPort: Send + Sync {
    fn expense_route<'a>(
        &'a self,
        connection: &'a mut sqlx::PgConnection,
        actor: &'a FlowResolutionActor,
        input: &'a ExpenseRouteInput<'a>,
    ) -> PgWorkFuture<'a, ExpenseRouteFact, BusinessError>;

    fn expense_pool_candidates<'a>(
        &'a self,
        connection: &'a mut sqlx::PgConnection,
        actor: &'a FlowResolutionActor,
        record_id: &'a str,
        ordinal: i64,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<String>, BusinessError>;

    fn expense_spending_users<'a>(
        &'a self,
        connection: &'a mut sqlx::PgConnection,
        actor: &'a FlowResolutionActor,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
        role: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<String>, BusinessError>;
}

/// The People Payroll spending-route reads the retained
/// `definitions()` request branch consumes for non-service rows:
/// the fresh purchase route (`expenseRoute` purchase kind), the
/// department-only fallback route, and per-step spending
/// candidates for undecided saved-route steps. Composition binds
/// the landed People Payroll route ports here.
pub struct RequestSpendingStepInput<'a> {
    pub branch_id: Option<&'a str>,
    pub department_id: Option<&'a str>,
    pub owner: &'a str,
    pub preparers: &'a [&'a str],
    pub step: &'a RequestRouteStepFact,
    pub decisions: &'a [&'a str],
    pub now: TimestampMillis,
}

pub trait RequestFlowFactsPort: Send + Sync {
    fn request_purchase_route<'a>(
        &'a self,
        connection: &'a mut sqlx::PgConnection,
        actor: &'a FlowResolutionActor,
        company: &'a str,
        owner: &'a str,
        excluded: &'a [&'a str],
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, ExpenseRouteFact, BusinessError>;

    fn request_department_route<'a>(
        &'a self,
        connection: &'a mut sqlx::PgConnection,
        actor: &'a FlowResolutionActor,
        company: &'a str,
        owner: &'a str,
        excluded: &'a [&'a str],
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, ExpenseRouteFact, BusinessError>;

    fn request_spending_step_candidates<'a>(
        &'a self,
        connection: &'a mut sqlx::PgConnection,
        actor: &'a FlowResolutionActor,
        input: &'a RequestSpendingStepInput<'a>,
    ) -> PgWorkFuture<'a, Vec<String>, BusinessError>;
}

/// The retained `companyAuthority(actor)` read for the default
/// `organization.manage` permission. A `false` result is a fact, never
/// an error: scoped or non-manager actors simply resolve
/// `can_manage=false` on every flow.
pub trait CompanyAuthorityReader: Send + Sync {
    fn company_authority<'a>(
        &'a self,
        connection: &'a mut sqlx::PgConnection,
        actor: &'a FlowResolutionActor,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, bool, BusinessError>;
}

/// The two reads the batch driver needs over one opaque connection
/// handle `C`. Production binds `C = PgConnection` (see
/// `adapters::flow_resolution`); tests bind a unit handle and scripted
/// reads, so the exact contract is verified without a database.
/// Per-call borrows keep every future inside its own iteration.
pub(crate) trait FlowReads<C> {
    fn resolve_item<'a>(
        &'a mut self,
        connection: &'a mut C,
        kind: FlowKind,
        id: &'a str,
    ) -> Pin<
        Box<
            dyn Future<Output = Result<ResolvedFlowFact, PgTransactionError<BusinessError>>>
                + Send
                + 'a,
        >,
    >;

    fn read_authority<'a>(
        &'a mut self,
        connection: &'a mut C,
    ) -> Pin<Box<dyn Future<Output = Result<bool, PgTransactionError<BusinessError>>> + Send + 'a>>;
}

fn skipped(error: &BusinessError) -> bool {
    matches!(error.kind, FailureKind::Forbidden | FailureKind::NotFound)
}

/// Resolve every ref in input order under the exact batch contract.
pub(crate) async fn resolve_flow_batch_with<C>(
    connection: &mut C,
    reads: &mut impl FlowReads<C>,
    items: &[FlowResolutionRef],
) -> Result<Vec<Option<RoutingFlowFact>>, PgTransactionError<BusinessError>> {
    if items.is_empty() {
        return Ok(Vec::new());
    }
    let mut facts: Vec<Option<ResolvedFlowFact>> = Vec::with_capacity(items.len());
    for item in items {
        let Some(kind) = item.kind() else {
            facts.push(None);
            continue;
        };
        match reads.resolve_item(connection, kind, &item.id).await {
            Ok(fact) => facts.push(Some(fact)),
            Err(PgTransactionError::Business(error)) if skipped(&error) => facts.push(None),
            Err(error) => return Err(error),
        }
    }
    if facts.iter().all(Option::is_none) {
        return Ok(facts.into_iter().map(|_| None).collect());
    }
    let can_manage = reads.read_authority(connection).await?;
    Ok(assemble(can_manage, facts))
}

/// The enriched counterpart of [`FlowReads`]: one resolved enriched
/// fact per item plus the single `companyAuthority` read the batch
/// uses to finalize `can_manage` (`authority && !manage_blocked`,
/// the producer leaving `can_manage` pre-authority).
pub(crate) trait EnrichedFlowReads<C> {
    fn resolve_enriched<'a>(
        &'a mut self,
        connection: &'a mut C,
        kind: FlowKind,
        id: &'a str,
    ) -> Pin<
        Box<
            dyn Future<Output = Result<EnrichedFlowFact, PgTransactionError<BusinessError>>>
                + Send
                + 'a,
        >,
    >;

    fn read_authority<'a>(
        &'a mut self,
        connection: &'a mut C,
    ) -> Pin<Box<dyn Future<Output = Result<bool, PgTransactionError<BusinessError>>> + Send + 'a>>;
}

/// Resolve every ref to its enriched fact under the same failure
/// contract as the routing batch (`resolve_flow_batch_with`): one
/// aligned fact per input ref, unknown kinds and per-item
/// `Forbidden`/`NotFound` refusals yield `None`, any other error
/// fails the whole batch unchanged. When at least one item
/// resolved, the single `companyAuthority` read finalizes every
/// fact's `can_manage` (ANDed with the producer's pre-authority
/// value, which already folds the document decoration); an
/// all-skipped batch never reads it. Reads are sequential on the
/// caller's connection.
pub(crate) async fn resolve_enriched_batch_with<C>(
    connection: &mut C,
    reads: &mut impl EnrichedFlowReads<C>,
    items: &[FlowResolutionRef],
) -> Result<Vec<Option<EnrichedFlowFact>>, PgTransactionError<BusinessError>> {
    let mut facts: Vec<Option<EnrichedFlowFact>> = Vec::with_capacity(items.len());
    for item in items {
        let Some(kind) = item.kind() else {
            facts.push(None);
            continue;
        };
        match reads.resolve_enriched(connection, kind, &item.id).await {
            Ok(fact) => facts.push(Some(fact)),
            Err(PgTransactionError::Business(error)) if skipped(&error) => facts.push(None),
            Err(error) => return Err(error),
        }
    }
    if facts.iter().all(Option::is_none) {
        return Ok(facts);
    }
    let can_manage = reads.read_authority(connection).await?;
    for fact in facts.iter_mut().flatten() {
        fact.can_manage = fact.can_manage && can_manage;
    }
    Ok(facts)
}

/// Authority-finalized single-item enriched resolve: exactly the
/// batch-of-one (`resolve_enriched_batch_with` over one ref), so
/// per-item composition consumers share the batch finalization
/// semantics by construction — one `companyAuthority` read when
/// the item resolves, `false` zeroes `can_manage`, a
/// decoration-blocked fact stays `false`, unknown/refused items
/// resolve `None` with no authority read, other errors propagate
/// unchanged. Direct `resolve_enriched_item` calls keep returning
/// the pre-authority fact for existing callers.
pub(crate) async fn resolve_enriched_one_with<C>(
    connection: &mut C,
    reads: &mut impl EnrichedFlowReads<C>,
    item: &FlowResolutionRef,
) -> Result<Option<EnrichedFlowFact>, PgTransactionError<BusinessError>> {
    let facts = resolve_enriched_batch_with(connection, reads, std::slice::from_ref(item)).await?;
    Ok(facts.into_iter().next().unwrap_or(None))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::flow_resolution::RoutingFlowFact;
    use erpx_platform_runtime_server::public::postgres::PersistenceError;
    use std::collections::HashMap;
    use std::pin::Pin;

    type ItemResult = Result<ResolvedFlowFact, PgTransactionError<BusinessError>>;
    type ItemFut<'a> = Pin<Box<dyn Future<Output = ItemResult> + Send + 'a>>;
    type AuthFut<'a> =
        Pin<Box<dyn Future<Output = Result<bool, PgTransactionError<BusinessError>>> + Send + 'a>>;

    #[derive(Clone)]
    enum Scripted {
        Fact(ResolvedFlowFact),
        Business(FailureKind, &'static str),
        Persistence(&'static str),
    }

    impl Scripted {
        fn resolve(&self) -> ItemResult {
            match self {
                Scripted::Fact(fact) => Ok(fact.clone()),
                Scripted::Business(kind, code) => {
                    Err(BusinessError::new(*kind, code, "Refused.").into())
                }
                Scripted::Persistence(code) => Err(PersistenceError::new(code).into()),
            }
        }
    }

    fn fact(has_current: bool, blocker: Option<&str>) -> Scripted {
        Scripted::Fact(ResolvedFlowFact {
            has_current,
            blocker: blocker.map(str::to_owned),
            manage_blocked: false,
        })
    }

    /// Unscripted items resolve to a blocked current fact.
    #[derive(Default)]
    struct Script {
        items: HashMap<(String, String), Scripted>,
        authority: Option<Result<bool, Scripted>>,
        calls: Vec<(String, String)>,
        authority_calls: usize,
    }

    impl Script {
        fn new(entries: Vec<((&str, &str), Scripted)>) -> Self {
            Self {
                items: entries
                    .into_iter()
                    .map(|((kind, id), result)| ((kind.to_owned(), id.to_owned()), result))
                    .collect(),
                ..Script::default()
            }
        }

        fn with_authority(mut self, authority: Result<bool, Scripted>) -> Self {
            self.authority = Some(authority);
            self
        }
    }

    impl FlowReads<()> for Script {
        fn resolve_item<'a>(
            &'a mut self,
            _connection: &'a mut (),
            kind: FlowKind,
            id: &'a str,
        ) -> ItemFut<'a> {
            self.calls.push((kind.as_str().to_owned(), id.to_owned()));
            let scripted = self
                .items
                .get(&(kind.as_str().to_owned(), id.to_owned()))
                .cloned()
                .unwrap_or_else(|| fact(true, Some("No eligible staff member.")));
            Box::pin(async move { scripted.resolve() })
        }

        fn read_authority<'a>(&'a mut self, _connection: &'a mut ()) -> AuthFut<'a> {
            self.authority_calls += 1;
            let authority = self.authority.clone().unwrap_or(Ok(true));
            Box::pin(async move {
                authority.map_err(|error| match error {
                    Scripted::Business(kind, code) => {
                        PgTransactionError::Business(BusinessError::new(kind, code, "Refused."))
                    }
                    Scripted::Persistence(code) => PersistenceError::new(code).into(),
                    Scripted::Fact(_) => unreachable!("authority scripts carry no fact"),
                })
            })
        }
    }

    async fn run(
        script: &mut Script,
        items: &[FlowResolutionRef],
    ) -> Result<Vec<Option<RoutingFlowFact>>, PgTransactionError<BusinessError>> {
        resolve_flow_batch_with(&mut (), script, items).await
    }

    fn reference(kind: &str, id: &str) -> FlowResolutionRef {
        FlowResolutionRef {
            flow_kind: kind.into(),
            id: id.into(),
        }
    }

    fn routing(
        can_manage: bool,
        has_current: bool,
        blocker: Option<&str>,
    ) -> Option<RoutingFlowFact> {
        Some(RoutingFlowFact {
            can_manage,
            has_current,
            blocker: blocker.map(str::to_owned),
        })
    }

    #[tokio::test]
    async fn empty_batch_reads_nothing() {
        let mut script = Script::default();
        let facts = run(&mut script, &[]).await.unwrap();
        assert!(facts.is_empty());
        assert!(script.calls.is_empty());
        assert_eq!(script.authority_calls, 0);
    }

    #[tokio::test]
    async fn batch_aligns_facts_and_skips_refused_and_unknown_items() {
        let mut script = Script::new(vec![
            (
                ("expense", "exp-1"),
                fact(true, Some("No eligible staff member.")),
            ),
            (
                ("leave", "leave-1"),
                Scripted::Business(FailureKind::Forbidden, "PURCHASE_REQUIRED"),
            ),
            (
                ("order", "order-1"),
                Scripted::Business(FailureKind::NotFound, "FLOW_NOT_FOUND"),
            ),
            (("payroll", "run-1"), fact(false, None)),
        ]);
        let items = vec![
            reference("expense", "exp-1"),
            reference("leave", "leave-1"),
            // Retained cast edge: never reaches the resolver.
            reference("landed_cost", "landed-1"),
            reference("order", "order-1"),
            reference("payroll", "run-1"),
        ];
        let facts = run(&mut script, &items).await.unwrap();
        assert_eq!(
            facts,
            vec![
                routing(true, true, Some("No eligible staff member.")),
                None,
                None,
                None,
                routing(true, false, None),
            ]
        );
        assert_eq!(
            script.calls,
            vec![
                ("expense".to_owned(), "exp-1".to_owned()),
                ("leave".to_owned(), "leave-1".to_owned()),
                ("order".to_owned(), "order-1".to_owned()),
                ("payroll".to_owned(), "run-1".to_owned()),
            ]
        );
        assert_eq!(script.authority_calls, 1);
    }

    #[tokio::test]
    async fn can_manage_false_is_attached_to_every_fact() {
        let mut script = Script::default().with_authority(Ok(false));
        let items = vec![
            reference("expense", "exp-1"),
            reference("staff_task", "task-1"),
        ];
        let facts = run(&mut script, &items).await.unwrap();
        assert_eq!(
            facts,
            vec![
                routing(false, true, Some("No eligible staff member.")),
                routing(false, true, Some("No eligible staff member.")),
            ]
        );
        assert_eq!(script.authority_calls, 1);
    }

    #[tokio::test]
    async fn all_skipped_batch_never_reads_authority() {
        let mut script = Script::new(vec![(
            ("expense", "exp-1"),
            Scripted::Business(FailureKind::NotFound, "FLOW_NOT_FOUND"),
        )]);
        let items = vec![
            reference("expense", "exp-1"),
            reference("landed_cost", "landed-1"),
        ];
        let facts = run(&mut script, &items).await.unwrap();
        assert_eq!(facts, vec![None, None]);
        assert_eq!(script.authority_calls, 0);
    }

    #[tokio::test]
    async fn non_skip_item_error_fails_the_batch_before_authority() {
        let mut script = Script::new(vec![(
            ("expense", "exp-1"),
            Scripted::Business(FailureKind::Unavailable, "FLOW_READ_UNAVAILABLE"),
        )]);
        let items = vec![reference("expense", "exp-1"), reference("leave", "leave-1")];
        let error = run(&mut script, &items).await.unwrap_err();
        match error {
            PgTransactionError::Business(error) => {
                assert_eq!(error.code, "FLOW_READ_UNAVAILABLE");
                assert_eq!(error.kind, FailureKind::Unavailable);
            }
            PgTransactionError::Persistence(_) => panic!("business error must stay business"),
        }
        assert_eq!(script.calls.len(), 1, "later items are not read");
        assert_eq!(script.authority_calls, 0);
    }

    #[tokio::test]
    async fn persistence_item_error_propagates_as_persistence() {
        let mut script = Script::new(vec![(
            ("expense", "exp-1"),
            Scripted::Persistence("WORKFLOW_FLOW_READ_FAILED"),
        )]);
        let items = vec![reference("expense", "exp-1")];
        let error = run(&mut script, &items).await.unwrap_err();
        match error {
            PgTransactionError::Persistence(error) => {
                assert_eq!(error.code, "WORKFLOW_FLOW_READ_FAILED");
            }
            PgTransactionError::Business(_) => panic!("persistence error must stay persistence"),
        }
        assert_eq!(script.authority_calls, 0);
    }

    #[tokio::test]
    async fn authority_error_propagates_unchanged() {
        let mut script = Script::default().with_authority(Err(Scripted::Business(
            FailureKind::Unavailable,
            "AUTHORITY_UNAVAILABLE",
        )));
        let items = vec![reference("expense", "exp-1")];
        let error = run(&mut script, &items).await.unwrap_err();
        match error {
            PgTransactionError::Business(error) => {
                assert_eq!(error.code, "AUTHORITY_UNAVAILABLE");
            }
            PgTransactionError::Persistence(_) => panic!("business error must stay business"),
        }
        assert_eq!(script.authority_calls, 1);
    }

    #[tokio::test]
    async fn decoration_blocked_fact_never_manages_under_authority() {
        let mut script = Script::new(vec![(
            ("stock_count", "count-1"),
            Scripted::Fact(ResolvedFlowFact {
                has_current: true,
                blocker: Some("No eligible staff member.".into()),
                manage_blocked: true,
            }),
        )]);
        let items = vec![
            reference("stock_count", "count-1"),
            reference("expense", "exp-1"),
        ];
        let facts = run(&mut script, &items).await.unwrap();
        assert_eq!(
            facts,
            vec![
                routing(false, true, Some("No eligible staff member.")),
                routing(true, true, Some("No eligible staff member.")),
            ]
        );
    }

    // --- enriched batch driver ---

    #[derive(Clone)]
    enum EnrichedScripted {
        Fact(Box<EnrichedFlowFact>),
        Business(FailureKind, &'static str),
    }

    #[derive(Default)]
    struct EnrichedScript {
        items: HashMap<(String, String), EnrichedScripted>,
        calls: Vec<(String, String)>,
        authority: Option<Result<bool, EnrichedScripted>>,
        authority_calls: usize,
    }

    impl EnrichedScript {
        fn new(entries: Vec<((&str, &str), EnrichedScripted)>) -> Self {
            Self {
                items: entries
                    .into_iter()
                    .map(|((kind, id), result)| ((kind.to_owned(), id.to_owned()), result))
                    .collect(),
                ..EnrichedScript::default()
            }
        }

        fn with_authority(mut self, authority: Result<bool, EnrichedScripted>) -> Self {
            self.authority = Some(authority);
            self
        }
    }

    impl EnrichedFlowReads<()> for EnrichedScript {
        fn resolve_enriched<'a>(
            &'a mut self,
            _connection: &'a mut (),
            kind: FlowKind,
            id: &'a str,
        ) -> Pin<
            Box<
                dyn Future<Output = Result<EnrichedFlowFact, PgTransactionError<BusinessError>>>
                    + Send
                    + 'a,
            >,
        > {
            self.calls.push((kind.as_str().to_owned(), id.to_owned()));
            let scripted = self
                .items
                .get(&(kind.as_str().to_owned(), id.to_owned()))
                .cloned()
                .expect("enriched items are scripted");
            Box::pin(async move {
                match scripted {
                    EnrichedScripted::Fact(fact) => Ok(*fact),
                    EnrichedScripted::Business(kind, code) => {
                        Err(BusinessError::new(kind, code, "Refused.").into())
                    }
                }
            })
        }

        fn read_authority<'a>(
            &'a mut self,
            _connection: &'a mut (),
        ) -> Pin<
            Box<dyn Future<Output = Result<bool, PgTransactionError<BusinessError>>> + Send + 'a>,
        > {
            self.authority_calls += 1;
            let authority = self.authority.clone().unwrap_or(Ok(true));
            Box::pin(async move {
                authority.map_err(|error| match error {
                    EnrichedScripted::Business(kind, code) => {
                        PgTransactionError::Business(BusinessError::new(kind, code, "Refused."))
                    }
                    EnrichedScripted::Fact(_) => unreachable!("authority scripts carry no fact"),
                })
            })
        }
    }

    fn enriched_fact(can_act: bool) -> EnrichedFlowFact {
        EnrichedFlowFact {
            can_act,
            has_current: true,
            current_action: Some("Review".to_owned()),
            current_team_name: Some("Finance".to_owned()),
            current_primary: Some(crate::domain::flow_work::EnrichedPrimary {
                user_id: "reviewer".to_owned(),
                name: "Reviewer".to_owned(),
            }),
            blocker: None,
            step_primary_user_ids: vec!["reviewer".to_owned()],
            history_actor_names: Vec::new(),
            history_actor_user_ids: Vec::new(),
            can_manage: true,
            current_key: Some("review".to_owned()),
            state: Some("submitted".to_owned()),
            route_blocked_reason: None,
        }
    }

    #[tokio::test]
    async fn enriched_batch_aligns_and_skips_refused_and_unknown_items() {
        let mut script = EnrichedScript::new(vec![
            (
                ("expense", "exp-1"),
                EnrichedScripted::Fact(Box::new(enriched_fact(true))),
            ),
            (
                ("leave", "leave-1"),
                EnrichedScripted::Business(FailureKind::Forbidden, "PACKAGE_REQUIRED"),
            ),
            (
                ("payroll", "run-1"),
                EnrichedScripted::Business(FailureKind::NotFound, "FLOW_NOT_FOUND"),
            ),
        ]);
        let items = vec![
            reference("expense", "exp-1"),
            reference("landed_cost", "landed-1"),
            reference("leave", "leave-1"),
            reference("payroll", "run-1"),
        ];
        let facts = resolve_enriched_batch_with(&mut (), &mut script, &items)
            .await
            .unwrap();
        assert_eq!(facts, vec![Some(enriched_fact(true)), None, None, None]);
        assert_eq!(
            script.calls,
            vec![
                ("expense".to_owned(), "exp-1".to_owned()),
                ("leave".to_owned(), "leave-1".to_owned()),
                ("payroll".to_owned(), "run-1".to_owned()),
            ]
        );
    }

    #[tokio::test]
    async fn enriched_batch_non_skip_error_fails_whole_batch() {
        let mut script = EnrichedScript::new(vec![(
            ("expense", "exp-1"),
            EnrichedScripted::Business(FailureKind::Unavailable, "FLOW_READ_UNAVAILABLE"),
        )]);
        let items = vec![reference("expense", "exp-1"), reference("leave", "leave-1")];
        let error = resolve_enriched_batch_with(&mut (), &mut script, &items)
            .await
            .unwrap_err();
        match error {
            PgTransactionError::Business(error) => {
                assert_eq!(error.code, "FLOW_READ_UNAVAILABLE");
            }
            PgTransactionError::Persistence(_) => panic!("business error must stay business"),
        }
        assert_eq!(script.calls.len(), 1, "later items are not read");
    }

    #[tokio::test]
    async fn enriched_batch_authority_error_fails_whole_batch() {
        let mut script = EnrichedScript::new(vec![(
            ("expense", "exp-1"),
            EnrichedScripted::Fact(Box::new(enriched_fact(true))),
        )])
        .with_authority(Err(EnrichedScripted::Business(
            FailureKind::Unavailable,
            "AUTHORITY_UNAVAILABLE",
        )));
        let items = vec![reference("expense", "exp-1")];
        let error = resolve_enriched_batch_with(&mut (), &mut script, &items)
            .await
            .unwrap_err();
        match error {
            PgTransactionError::Business(error) => {
                assert_eq!(error.code, "AUTHORITY_UNAVAILABLE");
                assert_eq!(error.kind, FailureKind::Unavailable);
            }
            PgTransactionError::Persistence(_) => panic!("business error must stay business"),
        }
        assert_eq!(script.authority_calls, 1);
    }

    #[tokio::test]
    async fn enriched_batch_empty_reads_nothing() {
        let mut script = EnrichedScript::default();
        let facts = resolve_enriched_batch_with(&mut (), &mut script, &[])
            .await
            .unwrap();
        assert!(facts.is_empty());
        assert!(script.calls.is_empty());
        assert_eq!(script.authority_calls, 0);
    }

    #[tokio::test]
    async fn enriched_batch_finalizes_can_manage_with_one_authority_read() {
        let mut decoration_blocked = enriched_fact(true);
        decoration_blocked.can_manage = false;
        let mut script = EnrichedScript::new(vec![
            (
                ("expense", "exp-1"),
                EnrichedScripted::Fact(Box::new(enriched_fact(true))),
            ),
            (
                ("leave", "leave-1"),
                EnrichedScripted::Fact(Box::new(decoration_blocked)),
            ),
        ]);
        let items = vec![reference("expense", "exp-1"), reference("leave", "leave-1")];
        let facts = resolve_enriched_batch_with(&mut (), &mut script, &items)
            .await
            .unwrap();
        assert!(facts[0].as_ref().unwrap().can_manage);
        assert!(
            !facts[1].as_ref().unwrap().can_manage,
            "decoration-blocked facts never manage under authority"
        );
        assert_eq!(script.authority_calls, 1);

        // Authority false zeroes every fact; the read happens once.
        let mut script = EnrichedScript::new(vec![(
            ("expense", "exp-1"),
            EnrichedScripted::Fact(Box::new(enriched_fact(true))),
        )])
        .with_authority(Ok(false));
        let facts =
            resolve_enriched_batch_with(&mut (), &mut script, &[reference("expense", "exp-1")])
                .await
                .unwrap();
        assert!(!facts[0].as_ref().unwrap().can_manage);
        assert_eq!(script.authority_calls, 1);
    }

    #[tokio::test]
    async fn enriched_batch_all_skipped_never_reads_authority() {
        let mut script = EnrichedScript::new(vec![(
            ("expense", "exp-1"),
            EnrichedScripted::Business(FailureKind::NotFound, "FLOW_NOT_FOUND"),
        )]);
        let facts = resolve_enriched_batch_with(
            &mut (),
            &mut script,
            &[reference("expense", "exp-1"), reference("landed_cost", "x")],
        )
        .await
        .unwrap();
        assert_eq!(facts, vec![None, None]);
        assert_eq!(script.authority_calls, 0);
    }

    #[tokio::test]
    async fn enriched_one_matches_batch_of_one() {
        let make = || {
            EnrichedScript::new(vec![(
                ("expense", "exp-1"),
                EnrichedScripted::Fact(Box::new(enriched_fact(true))),
            )])
        };
        let item = reference("expense", "exp-1");
        let mut batch_script = make();
        let batch =
            resolve_enriched_batch_with(&mut (), &mut batch_script, std::slice::from_ref(&item))
                .await
                .unwrap();
        let mut one_script = make();
        let one = resolve_enriched_one_with(&mut (), &mut one_script, &item)
            .await
            .unwrap();
        assert_eq!(one, batch.into_iter().next().unwrap());
        assert!(one.as_ref().unwrap().can_manage);
        assert_eq!(one_script.authority_calls, 1);
        assert_eq!(batch_script.authority_calls, 1);
    }

    #[tokio::test]
    async fn enriched_one_authority_false_and_decoration_blocked_stay_false() {
        // Authority false zeroes even a granted fact.
        let mut script = EnrichedScript::new(vec![(
            ("expense", "exp-1"),
            EnrichedScripted::Fact(Box::new(enriched_fact(true))),
        )])
        .with_authority(Ok(false));
        let one = resolve_enriched_one_with(&mut (), &mut script, &reference("expense", "exp-1"))
            .await
            .unwrap();
        assert!(!one.unwrap().can_manage);
        assert_eq!(script.authority_calls, 1);

        // Decoration-blocked (pre-authority false) stays false.
        let mut blocked = enriched_fact(true);
        blocked.can_manage = false;
        let mut script = EnrichedScript::new(vec![(
            ("expense", "exp-1"),
            EnrichedScripted::Fact(Box::new(blocked)),
        )]);
        let one = resolve_enriched_one_with(&mut (), &mut script, &reference("expense", "exp-1"))
            .await
            .unwrap();
        assert!(!one.unwrap().can_manage);
        assert_eq!(script.authority_calls, 1);
    }

    #[tokio::test]
    async fn enriched_one_unknown_and_refused_skip_without_authority() {
        let mut script = EnrichedScript::new(vec![(
            ("expense", "exp-1"),
            EnrichedScripted::Business(FailureKind::NotFound, "FLOW_NOT_FOUND"),
        )]);
        assert_eq!(
            resolve_enriched_one_with(&mut (), &mut script, &reference("expense", "exp-1"))
                .await
                .unwrap(),
            None
        );
        assert_eq!(
            resolve_enriched_one_with(&mut (), &mut script, &reference("landed_cost", "x"))
                .await
                .unwrap(),
            None
        );
        assert_eq!(script.authority_calls, 0);
        assert_eq!(
            script.calls.len(),
            1,
            "unknown kind never reaches the resolver"
        );
    }

    #[test]
    fn only_forbidden_and_not_found_skip() {
        for kind in [FailureKind::Forbidden, FailureKind::NotFound] {
            assert!(skipped(&BusinessError::new(kind, "X", "x.")));
        }
        for kind in [
            FailureKind::InvalidInput,
            FailureKind::Unauthenticated,
            FailureKind::Conflict,
            FailureKind::Unavailable,
        ] {
            assert!(!skipped(&BusinessError::new(kind, "X", "x.")));
        }
    }
}
