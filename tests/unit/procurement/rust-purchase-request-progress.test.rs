use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, TimestampMillis,
};
use erpx_procurement_server::public::purchase_request_progress::{
    ProgressActor, ProgressAllocation, ProgressBills, ProgressFacts, ProgressFuture, ProgressOrder,
    ProgressPayments, ProgressQuantities, ProgressRequest, ProgressRfq, PurchaseProgressRepository,
    purchase_request_progress,
};

const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

fn actor(permissions: Vec<&str>) -> ProgressActor {
    scoped_actor(permissions, None, None)
}

fn scoped_actor(
    permissions: Vec<&str>,
    branch_id: Option<&str>,
    department_id: Option<&str>,
) -> ProgressActor {
    ProgressActor {
        user_id: "buyer".into(),
        holding_slug: "acme".into(),
        company_id: CompanyId::new("company").unwrap(),
        branch_id: branch_id.map(str::to_owned),
        department_id: department_id.map(str::to_owned),
        person_user_ids: vec!["buyer".into()],
        role: "buyer".into(),
        role_revision: 1,
        assignment_id: "a-1".into(),
        permissions: permissions.into_iter().map(str::to_owned).collect(),
        expires_at: NOW.get() + 60_000,
    }
}

fn request(kind: &str) -> ProgressRequest {
    ProgressRequest {
        id: "req-1".into(),
        kind: kind.into(),
        state: "in_progress".into(),
        blocked_reason: None,
        approval_json: r#"{"decision":"approved"}"#.into(),
        items_json: r#"[{"quantity":"10"}]"#.into(),
        purchase_order_id: Some("order-1".into()),
    }
}

fn facts() -> ProgressFacts {
    ProgressFacts {
        rfqs: vec![ProgressRfq {
            id: "rfq-1".into(),
            status: "ordered".into(),
        }],
        orders: vec![ProgressOrder {
            id: "order-1".into(),
            number: "PO-1".into(),
            state: "confirmed".into(),
        }],
        quantities: Some(ProgressQuantities {
            ordered_milli: 10_000,
            received_milli: 10_000,
        }),
        receipt_count: 1,
        bills: Some(ProgressBills {
            bill_count: 1,
            posted_count: 1,
            invoice_count: 1,
            paid_count: 1,
            matched_receipt_count: 1,
        }),
        payments: Some(ProgressPayments {
            instruction_count: 1,
            confirmed_count: 1,
            batch_id: Some("batch-1".into()),
        }),
        allocations: vec![ProgressAllocation {
            ordinal: 0,
            allocated_milli: 10_000,
        }],
    }
}

struct Fake {
    found: Option<ProgressRequest>,
    facts: ProgressFacts,
    access_error: Option<BusinessError>,
    access_calls: usize,
    request_calls: usize,
    facts_calls: usize,
    order: Vec<&'static str>,
    seen_actor: Option<ProgressActor>,
    seen_branch: Option<Option<String>>,
    seen_department: Option<Option<String>>,
}

impl Fake {
    fn new(found: Option<ProgressRequest>) -> Self {
        Self {
            found,
            facts: facts(),
            access_error: None,
            access_calls: 0,
            request_calls: 0,
            facts_calls: 0,
            order: Vec::new(),
            seen_actor: None,
            seen_branch: None,
            seen_department: None,
        }
    }
}

impl PurchaseProgressRepository for Fake {
    fn access<'a>(
        &'a mut self,
        actor: &'a ProgressActor,
        _id: &'a str,
        _now: TimestampMillis,
    ) -> ProgressFuture<'a, ()> {
        self.access_calls += 1;
        self.order.push("access");
        self.seen_actor = Some(actor.clone());
        let error = self.access_error.clone();
        Box::pin(async move {
            match error {
                None => Ok(()),
                Some(error) => Err(error),
            }
        })
    }

    fn request<'a>(
        &'a mut self,
        _company_id: &'a CompanyId,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
        _id: &'a str,
    ) -> ProgressFuture<'a, Option<ProgressRequest>> {
        self.request_calls += 1;
        self.order.push("request");
        self.seen_branch = Some(branch_id.map(str::to_owned));
        self.seen_department = Some(department_id.map(str::to_owned));
        Box::pin(async move { Ok(self.found.clone()) })
    }

    fn facts<'a>(
        &'a mut self,
        _company_id: &'a CompanyId,
        _request: &'a ProgressRequest,
    ) -> ProgressFuture<'a, ProgressFacts> {
        self.facts_calls += 1;
        self.order.push("facts");
        Box::pin(async move { Ok(self.facts.clone()) })
    }
}

#[tokio::test]
async fn approved_request_projects_all_six_steps() {
    let actor = actor(vec!["commerce.read", "finance.read"]);
    let mut repo = Fake::new(Some(request("purchase")));
    let progress = purchase_request_progress(&actor, &mut repo, "req-1", NOW)
        .await
        .unwrap();
    assert_eq!(progress.total, 6);
    assert_eq!(progress.completed, 6);
    assert_eq!(
        progress.steps[1].detail,
        "1 quotation request; approved demand is fully allocated. Latest is ordered."
    );
    assert_eq!(progress.steps[1].href.as_deref(), Some("/procurement-rfqs/rfq-1"));
    assert_eq!(progress.steps[2].href.as_deref(), Some("/commerce/orders/order-1"));
    assert_eq!(progress.steps[3].detail, "10 of 10 units received across 1 receipt.");
    assert_eq!(
        progress.steps[5].href.as_deref(),
        Some("/finance/supplier-batches/batch-1")
    );
}

#[tokio::test]
async fn hrefs_follow_purchase_and_finance_permissions() {
    let actor = actor(vec![]);
    let mut repo = Fake::new(Some(request("purchase")));
    let progress = purchase_request_progress(&actor, &mut repo, "req-1", NOW)
        .await
        .unwrap();
    assert_eq!(progress.completed, 6);
    for step in &progress.steps {
        assert_eq!(step.href, None);
    }
}

#[tokio::test]
async fn non_purchase_and_missing_requests_fail_closed() {
    let actor = actor(vec!["commerce.read"]);
    let mut repo = Fake::new(Some(request("leave")));
    let error = purchase_request_progress(&actor, &mut repo, "req-1", NOW)
        .await
        .unwrap_err();
    assert_eq!(error.code, "PURCHASE_REQUEST_REQUIRED");

    let mut repo = Fake::new(None);
    let error = purchase_request_progress(&actor, &mut repo, "missing", NOW)
        .await
        .unwrap_err();
    assert_eq!(error.code, "PURCHASE_REQUEST_NOT_FOUND");
}

#[tokio::test]
async fn expired_actor_is_rejected_before_repository_read() {
    let mut actor = actor(vec!["commerce.read"]);
    actor.expires_at = NOW.get();
    let mut repo = Fake::new(Some(request("purchase")));
    let error: BusinessError = purchase_request_progress(&actor, &mut repo, "req-1", NOW)
        .await
        .unwrap_err();
    assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
    assert_eq!(repo.access_calls, 0);
    assert_eq!(repo.request_calls, 0);
    assert_eq!(repo.facts_calls, 0);
}

#[tokio::test]
async fn relationship_access_revoked_in_transaction_blocks_found_request_and_facts() {
    let actor = scoped_actor(vec!["commerce.read"], Some("branch-1"), Some("dept-1"));
    let mut repo = Fake::new(Some(request("purchase")));
    repo.access_error = Some(BusinessError::new(
        FailureKind::NotFound,
        "PURCHASE_REQUEST_NOT_FOUND",
        "The purchase request was not found.",
    ));
    let error = purchase_request_progress(&actor, &mut repo, "req-1", NOW)
        .await
        .unwrap_err();
    assert_eq!(error.kind, FailureKind::NotFound);
    assert_eq!(error.code, "PURCHASE_REQUEST_NOT_FOUND");
    assert_eq!(repo.access_calls, 1);
    assert_eq!(repo.request_calls, 0);
    assert_eq!(repo.facts_calls, 0);
    assert_eq!(repo.order, vec!["access"]);
    let seen = repo.seen_actor.expect("access port received the actor");
    assert_eq!(seen.user_id, "buyer");
    assert_eq!(seen.company_id.as_str(), "company");
    assert_eq!(seen.branch_id.as_deref(), Some("branch-1"));
    assert_eq!(seen.department_id.as_deref(), Some("dept-1"));
    assert_eq!(seen.person_user_ids, vec!["buyer".to_owned()]);
    assert_eq!(seen.role, "buyer");
    assert_eq!(seen.assignment_id, "a-1");
}

#[tokio::test]
async fn relationship_access_precedes_request_and_facts_in_same_call() {
    let actor = scoped_actor(vec!["commerce.read"], Some("branch-1"), Some("dept-1"));
    let mut repo = Fake::new(Some(request("purchase")));
    let progress = purchase_request_progress(&actor, &mut repo, "req-1", NOW)
        .await
        .unwrap();
    assert_eq!(progress.completed, 6);
    assert_eq!(repo.order, vec!["access", "request", "facts"]);
    assert_eq!(repo.access_calls, 1);
    assert_eq!(repo.request_calls, 1);
    assert_eq!(repo.facts_calls, 1);
}

#[tokio::test]
async fn cross_branch_actor_is_denied_to_not_found_without_facts() {
    let actor = scoped_actor(vec!["commerce.read"], Some("branch-1"), Some("dept-1"));
    let mut repo = Fake::new(None);
    let error = purchase_request_progress(&actor, &mut repo, "req-1", NOW)
        .await
        .unwrap_err();
    assert_eq!(error.kind, FailureKind::NotFound);
    assert_eq!(error.code, "PURCHASE_REQUEST_NOT_FOUND");
    assert_eq!(repo.facts_calls, 0);
    assert_eq!(repo.seen_branch, Some(Some("branch-1".to_owned())));
    assert_eq!(repo.seen_department, Some(Some("dept-1".to_owned())));
}

#[tokio::test]
async fn cross_department_actor_is_denied_to_not_found_without_facts() {
    let actor = scoped_actor(vec!["commerce.read"], None, Some("dept-1"));
    let mut repo = Fake::new(None);
    let error = purchase_request_progress(&actor, &mut repo, "req-1", NOW)
        .await
        .unwrap_err();
    assert_eq!(error.kind, FailureKind::NotFound);
    assert_eq!(error.code, "PURCHASE_REQUEST_NOT_FOUND");
    assert_eq!(repo.facts_calls, 0);
    assert_eq!(repo.seen_branch, Some(None));
    assert_eq!(repo.seen_department, Some(Some("dept-1".to_owned())));
}

#[tokio::test]
async fn scoped_actor_reads_own_branch_and_department_request() {
    let actor = scoped_actor(vec!["commerce.read"], Some("branch-1"), Some("dept-1"));
    let mut repo = Fake::new(Some(request("purchase")));
    let progress = purchase_request_progress(&actor, &mut repo, "req-1", NOW)
        .await
        .unwrap();
    assert_eq!(progress.completed, 6);
    assert_eq!(repo.facts_calls, 1);
    assert_eq!(repo.seen_branch, Some(Some("branch-1".to_owned())));
    assert_eq!(repo.seen_department, Some(Some("dept-1".to_owned())));
}

#[tokio::test]
async fn company_scope_actor_reads_request_subject_to_relationship_gate() {
    let actor = scoped_actor(vec!["commerce.read"], None, None);
    let mut repo = Fake::new(Some(request("purchase")));
    let progress = purchase_request_progress(&actor, &mut repo, "req-1", NOW)
        .await
        .unwrap();
    assert_eq!(progress.completed, 6);
    assert_eq!(repo.facts_calls, 1);
    assert_eq!(repo.seen_branch, Some(None));
    assert_eq!(repo.seen_department, Some(None));
}

#[test]
fn role_revision_must_match_published_revision() {
    let actor = actor(vec!["commerce.read"]);
    assert!(actor.require_role_revision(1).is_ok());
    let error = actor.require_role_revision(2).unwrap_err();
    assert_eq!(error.kind, FailureKind::Conflict);
    assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
}

#[test]
fn actor_holding_must_match_routed_holding() {
    let actor = actor(vec!["commerce.read"]);
    assert!(actor.require_holding("acme").is_ok());
    let error = actor.require_holding("northstar").unwrap_err();
    assert_eq!(error.code, "PURCHASE_REQUEST_PROGRESS_FORBIDDEN");
}
