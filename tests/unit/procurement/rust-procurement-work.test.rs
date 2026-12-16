//! Native Procurement work-queue port tests (public surface).
//!
//! Registration note for the lead: this file (and its PostgreSQL
//! sibling) need `[[test]]` entries in
//! `modules/procurement/server/Cargo.toml` — e.g.
//! `name = "procurement_work"`,
//! `path = "../../../tests/unit/procurement/rust-procurement-work.test.rs"`,
//! and `name = "procurement_work_postgres"` for the integration
//! file. The manifest is outside this slice's claimed scope
//! (`modules/procurement/server/src/**`).
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, RecordId, TimestampMillis,
};
use erpx_procurement_server::public::procurement_work::{
    PROMISE_WORK_TYPE, ProcurementPurchasingAccess, ProcurementWorkActor, ProcurementWorkFuture,
    RD_PROMISE_WORK_ROWS, RD_RFQ_WORK_ROWS, RFQ_WORK_TYPE, RfqWorkRead, RfqWorkRow,
    SupplierPromiseWorkRead, SupplierPromiseWorkRow, purchase_visible, read_statement, rfq_work,
    supplier_promise_work,
};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);

fn actor(
    permissions: &[&str],
    modules: &[&str],
    branch: Option<&str>,
    department: Option<&str>,
) -> ProcurementWorkActor {
    ProcurementWorkActor {
        user_id: "manager".into(),
        company_id: CompanyId::new("company").unwrap(),
        branch_id: branch.map(|value| RecordId::new(value).unwrap()),
        department_id: department.map(|value| RecordId::new(value).unwrap()),
        permissions: permissions
            .iter()
            .map(|value| (*value).to_owned())
            .collect(),
        modules: modules.iter().map(|value| (*value).to_owned()).collect(),
        same_person_ids: Vec::new(),
        expires_at: NOW.get() + 60_000,
    }
}

fn reader(branch: Option<&str>, department: Option<&str>) -> ProcurementWorkActor {
    actor(
        &["commerce.read", "commerce.purchase", "commerce.approve"],
        &["procurement"],
        branch,
        department,
    )
}

fn rfq(status: &str) -> RfqWorkRow {
    RfqWorkRow {
        id: "rfq-1".into(),
        title: "Steel brackets".into(),
        demand_evidence: "Production needs brackets".into(),
        status: status.into(),
        updated_at: 100,
        needed_date: "2026-09-06".into(),
        created_by: Some("owner".into()),
        submitted_by: Some("buyer".into()),
        offer_recorder: Some("recorder".into()),
        source_ready: true,
        eligible_count: 1,
    }
}

fn promise() -> SupplierPromiseWorkRow {
    SupplierPromiseWorkRow {
        id: "order-1".into(),
        number: "PO-100".into(),
        updated_at: 200,
        due_date: "2026-09-05".into(),
        followup_date: "2026-09-08".into(),
        outstanding_milli: 6_000,
        promised_milli: 4_000,
        candidates: 1,
    }
}

struct Fake {
    rfq_result: Result<Vec<RfqWorkRow>, BusinessError>,
    promise_result: Result<Vec<SupplierPromiseWorkRow>, BusinessError>,
    rfq_calls: Arc<AtomicUsize>,
    promise_calls: Arc<AtomicUsize>,
    seen_scope: Arc<Mutex<Vec<(String, Option<String>, Option<String>)>>>,
}

impl Fake {
    fn scope(&self, actor: &ProcurementWorkActor) {
        self.seen_scope.lock().unwrap().push((
            actor.company_id.as_str().to_owned(),
            actor
                .branch_id
                .as_ref()
                .map(|value| value.as_str().to_owned()),
            actor
                .department_id
                .as_ref()
                .map(|value| value.as_str().to_owned()),
        ));
    }
}

impl RfqWorkRead for Fake {
    fn rfq_rows<'a>(
        &'a mut self,
        actor: &'a ProcurementWorkActor,
    ) -> ProcurementWorkFuture<'a, Vec<RfqWorkRow>> {
        self.rfq_calls.fetch_add(1, Ordering::SeqCst);
        self.scope(actor);
        let result = std::mem::replace(&mut self.rfq_result, Ok(Vec::new()));
        Box::pin(async move { result })
    }
}

impl SupplierPromiseWorkRead for Fake {
    fn promise_rows<'a>(
        &'a mut self,
        actor: &'a ProcurementWorkActor,
    ) -> ProcurementWorkFuture<'a, Vec<SupplierPromiseWorkRow>> {
        self.promise_calls.fetch_add(1, Ordering::SeqCst);
        self.scope(actor);
        let result = std::mem::replace(&mut self.promise_result, Ok(Vec::new()));
        Box::pin(async move { result })
    }
}

type Counter = Arc<AtomicUsize>;

fn fake(
    rfq_result: Result<Vec<RfqWorkRow>, BusinessError>,
    promise_result: Result<Vec<SupplierPromiseWorkRow>, BusinessError>,
) -> (Fake, Counter, Counter) {
    let rfq_calls = Arc::new(AtomicUsize::new(0));
    let promise_calls = Arc::new(AtomicUsize::new(0));
    (
        Fake {
            rfq_result,
            promise_result,
            rfq_calls: rfq_calls.clone(),
            promise_calls: promise_calls.clone(),
            seen_scope: Arc::new(Mutex::new(Vec::new())),
        },
        rfq_calls,
        promise_calls,
    )
}

#[tokio::test]
async fn authorized_actor_reads_both_sources_once_with_full_scope() {
    let (mut repository, rfq_calls, promise_calls) =
        fake(Ok(vec![rfq("review")]), Ok(vec![promise()]));
    let who = reader(Some("branch-1"), Some("dept-1"));

    let rows = rfq_work(&mut repository, &who, NOW).await.unwrap();
    assert_eq!(rfq_calls.load(Ordering::SeqCst), 1);
    assert_eq!(rows.len(), 1);
    let shown = rows[0].presentation(&who);
    assert_eq!(shown.item_type, RFQ_WORK_TYPE);
    assert_eq!(shown.title, "Supplier quotations · Steel brackets");
    assert_eq!(shown.href, "/procurement-rfqs/rfq-1");
    assert_eq!(shown.action_kind, "approval");
    assert_eq!(shown.due_at, 1_788_652_800_000);
    assert_eq!(
        shown.next_action,
        "Independently review supplier comparison and award"
    );
    assert_eq!(shown.relationship, "assigned");

    let rows = supplier_promise_work(&mut repository, &who, NOW)
        .await
        .unwrap();
    assert_eq!(promise_calls.load(Ordering::SeqCst), 1);
    let shown = rows[0].presentation(&who);
    assert_eq!(shown.item_type, PROMISE_WORK_TYPE);
    assert_eq!(shown.title, "Supplier follow-up · PO-100");
    assert_eq!(shown.detail, "6 outstanding · 2 not confirmed by supplier");
    assert_eq!(shown.status, "awaiting_supplier_confirmation");
    assert_eq!(shown.href, "/commerce/orders/order-1#supplier-promises");
    assert_eq!(
        repository.seen_scope.lock().unwrap().as_slice(),
        &[
            (
                "company".to_owned(),
                Some("branch-1".to_owned()),
                Some("dept-1".to_owned())
            ),
            (
                "company".to_owned(),
                Some("branch-1".to_owned()),
                Some("dept-1".to_owned())
            ),
        ]
    );
}

#[tokio::test]
async fn denied_actors_and_empty_sources_return_empty_without_reading() {
    let (mut repository, rfq_calls, promise_calls) =
        fake(Ok(vec![rfq("collecting")]), Ok(vec![promise()]));
    for who in [
        actor(&["commerce.purchase"], &["procurement"], None, None),
        actor(&["commerce.read"], &["finance"], None, None),
        actor(&[], &[], Some("branch-1"), Some("dept-1")),
    ] {
        assert!(
            rfq_work(&mut repository, &who, NOW)
                .await
                .unwrap()
                .is_empty()
        );
        assert!(
            supplier_promise_work(&mut repository, &who, NOW)
                .await
                .unwrap()
                .is_empty()
        );
    }
    assert_eq!(rfq_calls.load(Ordering::SeqCst), 0);
    assert_eq!(promise_calls.load(Ordering::SeqCst), 0);

    let (mut repository, _, _) = fake(Ok(Vec::new()), Ok(Vec::new()));
    assert!(
        rfq_work(&mut repository, &reader(None, None), NOW)
            .await
            .unwrap()
            .is_empty()
    );
    assert!(
        supplier_promise_work(&mut repository, &reader(None, None), NOW)
            .await
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn stale_context_and_unavailable_source_propagate_owner_refusals_empty() {
    let (mut repository, _, _) = fake(Ok(vec![rfq("collecting")]), Ok(vec![promise()]));
    let mut expired = reader(None, None);
    expired.expires_at = NOW.get();
    let error = rfq_work(&mut repository, &expired, NOW).await.unwrap_err();
    assert_eq!(error.kind, FailureKind::Conflict);
    assert_eq!(error.code, "WORK_CONTEXT_CHANGED");
    let error = supplier_promise_work(&mut repository, &expired, NOW)
        .await
        .unwrap_err();
    assert_eq!(error.code, "WORK_CONTEXT_CHANGED");

    for refusal in [
        BusinessError::new(
            FailureKind::Forbidden,
            "PROCUREMENT_ACCESS_CHANGED",
            "The original purchasing assignment is no longer current.",
        ),
        BusinessError::new(
            FailureKind::NotFound,
            "PROCUREMENT_SOURCE_NOT_FOUND",
            "The original purchasing source was not found in this workspace.",
        ),
    ] {
        let (mut repository, _, _) = fake(Err(refusal.clone()), Err(refusal.clone()));
        assert!(
            rfq_work(&mut repository, &reader(None, None), NOW)
                .await
                .unwrap()
                .is_empty()
        );
        assert!(
            supplier_promise_work(&mut repository, &reader(None, None), NOW)
                .await
                .unwrap()
                .is_empty()
        );
    }

    let (mut repository, _, _) = fake(
        Err(BusinessError::new(
            FailureKind::Unavailable,
            "PROCUREMENT_WORK_SOURCE_INVALID",
            "The Procurement work source is not available.",
        )),
        Ok(Vec::new()),
    );
    assert_eq!(
        rfq_work(&mut repository, &reader(None, None), NOW)
            .await
            .unwrap_err()
            .code,
        "PROCUREMENT_WORK_SOURCE_INVALID"
    );
}

#[tokio::test]
async fn malformed_rows_fail_closed_for_both_sources() {
    let mut bad_rfq = rfq("collecting");
    bad_rfq.status = "cancelled".into();
    let (mut repository, _, _) = fake(Ok(vec![bad_rfq]), Ok(Vec::new()));
    assert_eq!(
        rfq_work(&mut repository, &reader(None, None), NOW)
            .await
            .unwrap_err()
            .code,
        "PROCUREMENT_WORK_SOURCE_INVALID"
    );

    let mut bad_promise = promise();
    bad_promise.outstanding_milli = -1;
    let (mut repository, _, _) = fake(Ok(Vec::new()), Ok(vec![bad_promise]));
    assert_eq!(
        supplier_promise_work(&mut repository, &reader(None, None), NOW)
            .await
            .unwrap_err()
            .code,
        "PROCUREMENT_WORK_SOURCE_INVALID"
    );
}

#[test]
fn purchase_helpers_match_the_retained_overlays() {
    let who = reader(None, None);
    let review = rfq("review");
    let open = promise();
    let draining = ProcurementPurchasingAccess {
        new_work: false,
        settle_existing: true,
        history: true,
    };
    // History gate shared by both adapters.
    assert!(purchase_visible(None));
    assert!(purchase_visible(Some(&draining)));
    assert!(!purchase_visible(Some(&ProcurementPurchasingAccess {
        history: false,
        ..draining
    })));
    // RFQ drains without new work; promises only without settle.
    assert!(!review.purchase_can_act(&who, Some(&draining)));
    assert_eq!(review.purchase_queue(&who, Some(&draining)), "waiting");
    assert!(open.purchase_can_act(&who, Some(&draining)));
    let no_settle = ProcurementPurchasingAccess {
        new_work: true,
        settle_existing: false,
        history: true,
    };
    assert!(review.purchase_can_act(&who, Some(&no_settle)));
    assert!(!open.purchase_can_act(&who, Some(&no_settle)));
    assert_eq!(open.purchase_queue(&who, Some(&no_settle)), "waiting");
    // Disabled enforcement leaves both untouched.
    assert!(review.purchase_can_act(&who, None));
    assert!(open.purchase_can_act(&who, None));
}

#[test]
fn registered_work_plans_are_reused_verbatim_with_five_scope_binds() {
    for (kind, marker) in [
        (RD_RFQ_WORK_ROWS, "r.status NOT IN ('ordered','cancelled')"),
        (
            RD_PROMISE_WORK_ROWS,
            "o.state IN ('confirmed','partially_fulfilled')",
        ),
    ] {
        let statement = read_statement(kind).expect("registered work plan");
        assert_eq!(statement.kind, kind);
        assert_eq!(statement.bind_count, 5);
        assert_eq!(statement.scope, "holding");
        assert_eq!(statement.sql.matches('?').count(), 5);
        assert!(statement.sql.contains(marker), "{kind} lost its predicate");
        for forbidden in ["INSERT", "UPDATE ", "DELETE", "RETURNING", ";"] {
            assert!(
                !statement.sql.contains(forbidden),
                "work read must not mutate: {forbidden} in {kind}"
            );
        }
    }
    assert!(read_statement("procurement_rd_missing").is_none());
}
