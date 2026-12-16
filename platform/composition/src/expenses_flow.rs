//! Composition binding of the people-payroll expense flow port
//! ([`ExpenseFlowPort`]) to the workflow enriched expense resolver
//! (`PgExpenseFlowResolver::resolve_enriched_item`), over the
//! people-payroll inherent facts port (`PgExpenseFlowFacts`).
//!
//! Shape (OC267 §5.2 B1–B3): the facts adapter maps the workflow
//! `ExpenseFlowFactsPort` 1:1 onto the landed people route/pool/
//! spending reads, the guard adapter binds the landed
//! `require_expense_purchased_history` composition (catalogue
//! history fact, then the assignment-image revalidation) behind
//! workflow `ExpenseFlowGuard`, and the flow adapter projects the
//! work-rows actor onto `FlowResolutionActor`, resolves the
//! enriched fact on the caller's connection, and maps
//! `can_act` / primary name / blocker onto [`ExpenseFlowFact`].
//! Guard and record refusals (`Forbidden`/`NotFound`) propagate
//! unchanged, never a fabricated `ExpenseFlowFact::NONE`.
//!
//! `STAFF_LINK_REQUIRED` folds instead of propagating, at both
//! seams the retained reads fold it: the facts adapter folds a
//! staff-link route failure into the blocked route fact (pool and
//! spending reads fold to the empty list, as the people pool code
//! folds an absent claimant), and the flow adapter folds a
//! resolver-level staff-link business error into a blocked
//! [`ExpenseFlowFact`] carrying the retained message. Every other
//! error propagates unchanged.
//!
//! The people flow signature carries no `now`, so the resolver
//! binds wall-clock milliseconds (the `PgExpensePurchase` shape).
//! When the caller passes no connection, an adapter built
//! `with_pool` opens its own short unit per call (the same
//! own-unit-per-call pattern as `PgExpensePurchase`); with
//! neither connection nor pool the call fails closed
//! `EXPENSE_APPROVAL_UNAVAILABLE`, mirroring the full approval
//! port's no-connection arm.
//!
//! Authority seam: [`ExpenseWorkActor`] carries no authority
//! context (session, assignment/role/identity versions), which
//! the guard's assignment-image revalidation binds under shadow
//! or enforced enforcement. [`ExpenseFlowAuthority`] defaults to
//! the absent fields (exact under disabled enforcement, the
//! retained no-context authority plan otherwise); the mount may
//! supply the sealed-context projection, mirroring
//! `work_probe::flow_resolution_actor`.

use erpx_people_payroll_server::public::expense_approval::ExpenseFlowPort;
use erpx_people_payroll_server::public::expense_flow_facts::{
    ExpenseFlowFactsActor, ExpenseFlowRouteFact, ExpenseFlowRouteRequest, PgExpenseFlowFacts,
};
use erpx_people_payroll_server::public::expense_route::{
    ExpensePurchaseAuthorityActor, ExpensePurchasedAccess, require_expense_purchased_history,
};
use erpx_people_payroll_server::public::expense_work::{
    ExpenseApprovalFuture, ExpenseFlowFact, ExpenseWorkActor, ExpenseWorkSourceRow,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, PgWorkFuture, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use erpx_workflow_server::public::flow_resolution::{
    EnrichedFlowItemResolver, ExpenseFlowFactsPort, ExpenseFlowGuard, ExpenseRouteFact,
    ExpenseRouteInput, ExpenseRouteStepFact, FlowResolutionActor, PgExpenseFlowResolver,
    PurchasedAccess,
};
use erpx_workflow_server::public::flow_work::EnrichedFlowFact;
use erpx_workflow_server::public::routing_attention::FlowKind;
use sqlx::PgConnection;
use std::time::{SystemTime, UNIX_EPOCH};

const STAFF_LINK: &str = "STAFF_LINK_REQUIRED";

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "EXPENSE_APPROVAL_UNAVAILABLE",
        "The expense approval view is unavailable.",
    )
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
}

/// The retained staff-link message of a `STAFF_LINK_REQUIRED`
/// business error; every other failure (incl. persistence) is
/// not a fold candidate.
fn staff_link_message(error: &PgTransactionError<BusinessError>) -> Option<String> {
    match error {
        PgTransactionError::Business(error) if error.code == STAFF_LINK => {
            Some(error.message.to_owned())
        }
        _ => None,
    }
}

/// Authority-context fields [`ExpenseWorkActor`] does not carry
/// (see module docs). All absent by default.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct ExpenseFlowAuthority {
    pub(crate) has_inventory_read: bool,
    pub(crate) has_commerce_read: bool,
    pub(crate) has_leave_evidence_read: bool,
    pub(crate) has_authority_context: bool,
    pub(crate) session_id: Option<String>,
    pub(crate) authority_revision: Option<i64>,
    pub(crate) assignment_version: Option<i64>,
    pub(crate) role_revision: Option<i64>,
    pub(crate) identity_version: Option<i64>,
    pub(crate) emergency_until: Option<i64>,
    pub(crate) hr_appointment_version: Option<i64>,
    pub(crate) display_name: Option<String>,
}

/// `ExpenseWorkActor` plus the authority projection onto the
/// workflow flow-resolution actor. Permissions stay a present
/// list (the work actor's projected effective permissions), so
/// `flow_role_allowed` evaluates the retained list form.
fn flow_actor(actor: &ExpenseWorkActor, authority: &ExpenseFlowAuthority) -> FlowResolutionActor {
    FlowResolutionActor {
        user_id: actor.user_id.clone(),
        company_id: actor.company_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        role: actor.role.clone(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
        has_inventory_read: authority.has_inventory_read,
        has_commerce_read: authority.has_commerce_read,
        has_leave_evidence_read: authority.has_leave_evidence_read,
        has_authority_context: authority.has_authority_context,
        session_id: authority.session_id.clone(),
        authority_revision: authority.authority_revision,
        assignment_version: authority.assignment_version,
        role_revision: authority.role_revision,
        identity_version: authority.identity_version,
        emergency_until: authority.emergency_until,
        hr_appointment_version: authority.hr_appointment_version,
        permissions: Some(actor.permissions.clone()),
        display_name: authority.display_name.clone(),
    }
}

/// The shared fields of the workflow actor on the people-local
/// facts actor (the people mirror carries no permission list or
/// display name; its reads consume `company_id` only).
fn facts_actor(actor: &FlowResolutionActor) -> ExpenseFlowFactsActor {
    ExpenseFlowFactsActor {
        user_id: actor.user_id.clone(),
        company_id: actor.company_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        role: actor.role.clone(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
        has_inventory_read: actor.has_inventory_read,
        has_commerce_read: actor.has_commerce_read,
        has_leave_evidence_read: actor.has_leave_evidence_read,
        has_authority_context: actor.has_authority_context,
        session_id: actor.session_id.clone(),
        authority_revision: actor.authority_revision,
        assignment_version: actor.assignment_version,
        role_revision: actor.role_revision,
        identity_version: actor.identity_version,
        emergency_until: actor.emergency_until,
        hr_appointment_version: actor.hr_appointment_version,
    }
}

/// The authority-image subset of the workflow actor on the
/// people-local purchase-authority actor.
fn purchase_actor(actor: &FlowResolutionActor) -> ExpensePurchaseAuthorityActor {
    ExpensePurchaseAuthorityActor {
        user_id: actor.user_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        role: actor.role.clone(),
        company_id: actor.company_id.clone(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
        has_authority_context: actor.has_authority_context,
        session_id: actor.session_id.clone(),
        authority_revision: actor.authority_revision,
        assignment_version: actor.assignment_version,
        role_revision: actor.role_revision,
        identity_version: actor.identity_version,
        emergency_until: actor.emergency_until,
    }
}

fn purchased_access(access: ExpensePurchasedAccess) -> PurchasedAccess {
    PurchasedAccess {
        new_work: access.new_work,
        settle_existing: access.settle_existing,
        history: access.history,
    }
}

/// The people-local fresh-route fact copied 1:1 onto the
/// workflow fact (steps and blocked reason verbatim).
fn route_fact(fact: ExpenseFlowRouteFact) -> ExpenseRouteFact {
    ExpenseRouteFact {
        steps: fact
            .steps
            .into_iter()
            .map(|step| ExpenseRouteStepFact {
                user_id: step.user_id,
                authority: step.authority,
                candidate_user_ids: step.candidate_user_ids,
                required_role: step.required_role,
                stage: step.stage,
                snapshot_department_policy: step.snapshot_department_policy,
            })
            .collect(),
        blocked_reason: fact.blocked_reason,
    }
}

/// The enriched fact's people subset: `canAct`, the current
/// primary's display name (only with a current step), and the
/// view blocker. `canAct` is copied, never recomputed.
fn flow_fact(fact: EnrichedFlowFact) -> ExpenseFlowFact {
    ExpenseFlowFact {
        can_act: fact.can_act,
        primary_name: if fact.has_current {
            fact.current_primary.map(|primary| primary.name)
        } else {
            None
        },
        blocker: fact.blocker,
    }
}

/// Workflow `ExpenseFlowFactsPort` over the people-payroll
/// inherent `PgExpenseFlowFacts` reads (B1). No SQL here.
pub(crate) struct PgExpenseFlowFactsAdapter {
    facts: PgExpenseFlowFacts,
}

impl PgExpenseFlowFactsAdapter {
    pub(crate) fn new() -> Self {
        Self {
            facts: PgExpenseFlowFacts,
        }
    }
}

impl ExpenseFlowFactsPort for PgExpenseFlowFactsAdapter {
    fn expense_route<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        input: &'a ExpenseRouteInput<'a>,
    ) -> PgWorkFuture<'a, ExpenseRouteFact, BusinessError> {
        Box::pin(async move {
            let actor = facts_actor(actor);
            match self
                .facts
                .expense_route(
                    connection,
                    ExpenseFlowRouteRequest {
                        actor: &actor,
                        company: input.company,
                        owner_user_id: input.owner_user_id,
                        excluded: input.excluded,
                        payment: input.payment,
                        now: input.now,
                    },
                )
                .await
            {
                Ok(fact) => Ok(route_fact(fact)),
                Err(error) => match staff_link_message(&error) {
                    Some(message) => Ok(ExpenseRouteFact {
                        steps: Vec::new(),
                        blocked_reason: Some(message),
                    }),
                    None => Err(error),
                },
            }
        })
    }

    fn expense_pool_candidates<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        record_id: &'a str,
        ordinal: i64,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<String>, BusinessError> {
        Box::pin(async move {
            let actor = facts_actor(actor);
            match self
                .facts
                .expense_pool_candidates(connection, &actor, record_id, ordinal, now)
                .await
            {
                Ok(candidates) => Ok(candidates),
                Err(error) => match staff_link_message(&error) {
                    Some(_) => Ok(Vec::new()),
                    None => Err(error),
                },
            }
        })
    }

    fn expense_spending_users<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
        role: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<String>, BusinessError> {
        Box::pin(async move {
            let actor = facts_actor(actor);
            match self
                .facts
                .expense_spending_users(connection, &actor, branch_id, department_id, role, now)
                .await
            {
                Ok(users) => Ok(users),
                Err(error) => match staff_link_message(&error) {
                    Some(_) => Ok(Vec::new()),
                    None => Err(error),
                },
            }
        })
    }
}

/// Workflow `ExpenseFlowGuard` over the landed
/// `require_expense_purchased_history` composition (B2):
/// disabled enforcement admits with `None`; otherwise the
/// catalogue `history` purpose is evaluated first and the
/// current assignment image revalidated, in retained order.
/// The guard is actor-scoped; the record id is not bound.
pub(crate) struct PgExpenseFlowGuardAdapter;

impl ExpenseFlowGuard for PgExpenseFlowGuardAdapter {
    fn expense_access<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        _id: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Option<PurchasedAccess>, BusinessError> {
        Box::pin(async move {
            let actor = purchase_actor(actor);
            let access = require_expense_purchased_history(connection, &actor, now).await?;
            Ok(access.map(purchased_access))
        })
    }
}

async fn resolve_on(
    connection: &mut PgConnection,
    actor: &FlowResolutionActor,
    id: &str,
    now: TimestampMillis,
) -> Result<ExpenseFlowFact, PgTransactionError<BusinessError>> {
    // The resolver is stateless over the unit guard/facts
    // adapters, so each call builds it fresh.
    let resolver =
        PgExpenseFlowResolver::new(PgExpenseFlowGuardAdapter, PgExpenseFlowFactsAdapter::new());
    match resolver
        .resolve_enriched_item(connection, actor, FlowKind::Expense, id, now)
        .await
    {
        Ok(fact) => Ok(flow_fact(fact)),
        Err(error) => match staff_link_message(&error) {
            Some(message) => Ok(ExpenseFlowFact {
                can_act: false,
                primary_name: None,
                blocker: Some(message),
            }),
            None => Err(error),
        },
    }
}

/// People-payroll `ExpenseFlowPort` over the workflow enriched
/// expense resolver (B3). See the module docs for the
/// connection, clock, staff-link fold and authority contracts.
pub(crate) struct WorkflowExpenseFlowAdapter {
    pool: Option<DatabasePool>,
    authority: ExpenseFlowAuthority,
}

impl WorkflowExpenseFlowAdapter {
    pub(crate) fn new() -> Self {
        Self {
            pool: None,
            authority: ExpenseFlowAuthority::default(),
        }
    }

    #[cfg(feature = "private-field-api")]
    pub(crate) fn with_pool(pool: DatabasePool) -> Self {
        Self {
            pool: Some(pool),
            authority: ExpenseFlowAuthority::default(),
        }
    }

    #[cfg(feature = "private-field-api")]
    pub(crate) fn with_authority(mut self, authority: ExpenseFlowAuthority) -> Self {
        self.authority = authority;
        self
    }
}

impl ExpenseFlowPort for WorkflowExpenseFlowAdapter {
    fn flow<'a>(
        &'a mut self,
        unit: Option<&'a mut PgConnection>,
        actor: &'a ExpenseWorkActor,
        row: &'a ExpenseWorkSourceRow,
    ) -> ExpenseApprovalFuture<'a, ExpenseFlowFact> {
        Box::pin(async move {
            let projected = flow_actor(actor, &self.authority);
            let id = row.id.clone();
            let now = TimestampMillis::new(now_ms());
            match unit {
                Some(connection) => resolve_on(connection, &projected, &id, now).await,
                None => match &self.pool {
                    Some(pool) => {
                        let work = PgUnitOfWork::new(pool.clone());
                        work.run::<_, BusinessError, _>(
                            TransactionOptions::default(),
                            move |connection| {
                                let projected = projected.clone();
                                let id = id.clone();
                                Box::pin(async move {
                                    resolve_on(connection, &projected, &id, now).await
                                })
                            },
                        )
                        .await
                    }
                    None => Err(unavailable().into()),
                },
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_people_payroll_server::public::expense_flow_facts::ExpenseFlowRouteStepFact;
    use erpx_workflow_server::public::flow_work::EnrichedPrimary;

    fn enriched(primary: Option<(&str, &str)>, blocker: Option<&str>) -> EnrichedFlowFact {
        EnrichedFlowFact {
            can_act: primary.is_some() && blocker.is_none(),
            has_current: primary.is_some(),
            current_action: primary.map(|_| "approve".to_owned()),
            current_team_name: primary.map(|_| "Team".to_owned()),
            current_primary: primary.map(|(user_id, name)| EnrichedPrimary {
                user_id: user_id.to_owned(),
                name: name.to_owned(),
            }),
            blocker: blocker.map(str::to_owned),
            step_primary_user_ids: Vec::new(),
            history_actor_names: Vec::new(),
            history_actor_user_ids: Vec::new(),
            can_manage: true,
            current_key: primary.map(|_| "step-1".to_owned()),
            state: Some("in_review".to_owned()),
            route_blocked_reason: None,
        }
    }

    fn flow_actor_fixture() -> FlowResolutionActor {
        FlowResolutionActor {
            user_id: "approver".into(),
            company_id: "company".into(),
            assignment_id: "assignment-1".into(),
            role: "people_manager".into(),
            branch_id: Some("branch".into()),
            department_id: Some("dept".into()),
            has_inventory_read: true,
            has_commerce_read: false,
            has_leave_evidence_read: true,
            has_authority_context: true,
            session_id: Some("session-1".into()),
            authority_revision: Some(2),
            assignment_version: Some(3),
            role_revision: Some(4),
            identity_version: Some(5),
            emergency_until: Some(6),
            hr_appointment_version: Some(7),
            permissions: Some(vec!["workflow.people_manager".into()]),
            display_name: Some("Approver Person".into()),
        }
    }

    fn work_actor() -> ExpenseWorkActor {
        ExpenseWorkActor {
            user_id: "approver".into(),
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: Some("dept".into()),
            assignment_id: "assignment-1".into(),
            role: "people_manager".into(),
            permissions: vec!["workflow.people_manager".into(), "expense.read".into()],
        }
    }

    fn source_row() -> ExpenseWorkSourceRow {
        ExpenseWorkSourceRow {
            id: "exp-1".into(),
            company_id: "company".into(),
            legal_name: "Taxi".into(),
            merchant: None,
            currency: Some("THB".into()),
            amount_minor: Some(1000),
            tax_minor: 0,
            outstanding_minor: Some(1000),
            status: "in_review".into(),
            workflow_version: 2,
            workflow_stage: Some("payment".into()),
            created_by: "claimant".into(),
            prepared_by: None,
            claimant_user_id: Some("claimant".into()),
            approved_by: None,
            cancelled_at: None,
            updated_at: 10,
            branch_id: Some("branch".into()),
            department_id: Some("dept".into()),
            expense_date: None,
            receipt_reference: None,
            business_purpose: "Travel".into(),
            category_account_id: None,
            request_kind: "expense".into(),
            accounting_json: "{}".into(),
        }
    }

    #[test]
    fn flow_fact_maps_enriched_primary_blocker_and_can_act() {
        assert_eq!(
            flow_fact(enriched(Some(("approver", "Approver Person")), None)),
            ExpenseFlowFact {
                can_act: true,
                primary_name: Some("Approver Person".into()),
                blocker: None,
            }
        );
        assert_eq!(
            flow_fact(enriched(None, Some("routing repair"))),
            ExpenseFlowFact {
                can_act: false,
                primary_name: None,
                blocker: Some("routing repair".into()),
            }
        );
        // No current step: a stray primary never surfaces.
        let mut stray = enriched(Some(("approver", "Approver Person")), None);
        stray.has_current = false;
        assert_eq!(flow_fact(stray).primary_name, None);
    }

    #[test]
    fn route_fact_copies_people_fact_1_1() {
        let people = ExpenseFlowRouteFact {
            steps: vec![ExpenseFlowRouteStepFact {
                user_id: "boss".into(),
                authority: "department".into(),
                candidate_user_ids: vec!["boss".into(), "deputy".into()],
                required_role: Some("people_manager".into()),
                stage: Some("department_approval".into()),
                snapshot_department_policy: true,
            }],
            blocked_reason: Some("blocked".into()),
        };
        assert_eq!(
            route_fact(people),
            ExpenseRouteFact {
                steps: vec![ExpenseRouteStepFact {
                    user_id: "boss".into(),
                    authority: "department".into(),
                    candidate_user_ids: vec!["boss".into(), "deputy".into()],
                    required_role: Some("people_manager".into()),
                    stage: Some("department_approval".into()),
                    snapshot_department_policy: true,
                }],
                blocked_reason: Some("blocked".into()),
            }
        );
    }

    #[test]
    fn purchased_access_maps_all_axes() {
        assert_eq!(
            purchased_access(ExpensePurchasedAccess {
                new_work: true,
                settle_existing: false,
                history: true,
            }),
            PurchasedAccess {
                new_work: true,
                settle_existing: false,
                history: true,
            }
        );
    }

    #[test]
    fn actor_projections_copy_shared_fields() {
        let actor = flow_actor_fixture();
        let facts = facts_actor(&actor);
        assert_eq!(facts.user_id, "approver");
        assert_eq!(facts.company_id, "company");
        assert_eq!(facts.assignment_id, "assignment-1");
        assert_eq!(facts.role, "people_manager");
        assert_eq!(facts.branch_id.as_deref(), Some("branch"));
        assert_eq!(facts.department_id.as_deref(), Some("dept"));
        assert!(facts.has_inventory_read && !facts.has_commerce_read);
        assert!(facts.has_leave_evidence_read && facts.has_authority_context);
        assert_eq!(facts.session_id.as_deref(), Some("session-1"));
        assert_eq!(facts.authority_revision, Some(2));
        assert_eq!(facts.assignment_version, Some(3));
        assert_eq!(facts.role_revision, Some(4));
        assert_eq!(facts.identity_version, Some(5));
        assert_eq!(facts.emergency_until, Some(6));
        assert_eq!(facts.hr_appointment_version, Some(7));

        let purchase = purchase_actor(&actor);
        assert_eq!(purchase.user_id, "approver");
        assert_eq!(purchase.assignment_id, "assignment-1");
        assert_eq!(purchase.role, "people_manager");
        assert_eq!(purchase.company_id, "company");
        assert!(purchase.has_authority_context);
        assert_eq!(purchase.session_id.as_deref(), Some("session-1"));
        assert_eq!(purchase.assignment_version, Some(3));
        assert_eq!(purchase.emergency_until, Some(6));
    }

    #[test]
    fn flow_actor_projects_work_actor_and_authority() {
        let projected = flow_actor(&work_actor(), &ExpenseFlowAuthority::default());
        assert_eq!(projected.user_id, "approver");
        assert_eq!(projected.company_id, "company");
        assert_eq!(projected.assignment_id, "assignment-1");
        assert_eq!(projected.role, "people_manager");
        assert_eq!(
            projected.permissions,
            Some(vec![
                "workflow.people_manager".to_owned(),
                "expense.read".to_owned()
            ])
        );
        assert!(!projected.has_authority_context);
        assert_eq!(projected.session_id, None);
        assert_eq!(projected.assignment_version, None);
        assert_eq!(projected.display_name, None);

        let authority = ExpenseFlowAuthority {
            has_authority_context: true,
            session_id: Some("session-1".into()),
            authority_revision: Some(2),
            assignment_version: Some(3),
            display_name: Some("Approver Person".into()),
            ..ExpenseFlowAuthority::default()
        };
        let projected = flow_actor(&work_actor(), &authority);
        assert!(projected.has_authority_context);
        assert_eq!(projected.session_id.as_deref(), Some("session-1"));
        assert_eq!(projected.authority_revision, Some(2));
        assert_eq!(projected.assignment_version, Some(3));
        assert_eq!(projected.display_name.as_deref(), Some("Approver Person"));
    }

    #[test]
    fn staff_link_message_folds_only_staff_link_business_errors() {
        let staff = PgTransactionError::Business(BusinessError::new(
            FailureKind::Conflict,
            STAFF_LINK,
            "An active employee or contractor engagement is required.",
        ));
        assert_eq!(
            staff_link_message(&staff).as_deref(),
            Some("An active employee or contractor engagement is required.")
        );
        let refused = PgTransactionError::Business(BusinessError::new(
            FailureKind::Forbidden,
            "PACKAGE_REQUIRED",
            "Denied.",
        ));
        assert_eq!(staff_link_message(&refused), None);
    }

    #[tokio::test]
    async fn unbound_flow_without_unit_or_pool_fails_closed() {
        let mut adapter = WorkflowExpenseFlowAdapter::new();
        let actor = work_actor();
        let row = source_row();
        let error = adapter.flow(None, &actor, &row).await.unwrap_err();
        match error {
            PgTransactionError::Business(error) => {
                assert_eq!(error.code, "EXPENSE_APPROVAL_UNAVAILABLE");
                assert_eq!(error.kind, FailureKind::Unavailable);
            }
            PgTransactionError::Persistence(_) => panic!("business refusal expected"),
        }
    }
}
