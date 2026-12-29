use erpx_platform_shared_server::public::{BusinessError, CompanyId, TimestampMillis};
use erpx_procurement_server::public::purchase_request_progress::{
    ProgressActor, ProgressAllocation, ProgressBills, ProgressFacts, ProgressFuture, ProgressOrder,
    ProgressPayments, ProgressQuantities, ProgressRequest, ProgressRfq, PurchaseProgressRepository,
    purchase_request_progress,
};

const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

fn actor(permissions: Vec<&str>) -> ProgressActor {
    ProgressActor {
        user_id: "buyer".into(),
        holding_slug: "acme".into(),
        company_id: CompanyId::new("company").unwrap(),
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
}

impl PurchaseProgressRepository for Fake {
    fn request<'a>(
        &'a mut self,
        _company_id: &'a CompanyId,
        _id: &'a str,
    ) -> ProgressFuture<'a, Option<ProgressRequest>> {
        Box::pin(async move { Ok(self.found.clone()) })
    }

    fn facts<'a>(
        &'a mut self,
        _company_id: &'a CompanyId,
        _request: &'a ProgressRequest,
    ) -> ProgressFuture<'a, ProgressFacts> {
        Box::pin(async move { Ok(self.facts.clone()) })
    }
}

#[tokio::test]
async fn approved_request_projects_all_six_steps() {
    let actor = actor(vec!["commerce.read", "finance.read"]);
    let mut repo = Fake {
        found: Some(request("purchase")),
        facts: facts(),
    };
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
    let mut repo = Fake {
        found: Some(request("purchase")),
        facts: facts(),
    };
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
    let mut repo = Fake {
        found: Some(request("leave")),
        facts: facts(),
    };
    let error = purchase_request_progress(&actor, &mut repo, "req-1", NOW)
        .await
        .unwrap_err();
    assert_eq!(error.code, "PURCHASE_REQUEST_REQUIRED");

    let mut repo = Fake {
        found: None,
        facts: facts(),
    };
    let error = purchase_request_progress(&actor, &mut repo, "missing", NOW)
        .await
        .unwrap_err();
    assert_eq!(error.code, "PURCHASE_REQUEST_NOT_FOUND");
}

#[tokio::test]
async fn expired_actor_is_rejected_before_repository_read() {
    let mut actor = actor(vec!["commerce.read"]);
    actor.expires_at = NOW.get();
    let mut repo = Fake {
        found: Some(request("purchase")),
        facts: facts(),
    };
    let error: BusinessError = purchase_request_progress(&actor, &mut repo, "req-1", NOW)
        .await
        .unwrap_err();
    assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
}

#[test]
fn actor_holding_must_match_routed_holding() {
    let actor = actor(vec!["commerce.read"]);
    assert!(actor.require_holding("acme").is_ok());
    let error = actor.require_holding("northstar").unwrap_err();
    assert_eq!(error.code, "PURCHASE_REQUEST_PROGRESS_FORBIDDEN");
}
