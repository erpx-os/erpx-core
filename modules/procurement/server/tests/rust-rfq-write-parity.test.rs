//! Crate-local TS-parity tests for the native R3 RFQ write paths
//! (`rfq_create` / `rfq_act`).
//!
//! Every success asserts the retained acknowledgement shape
//! (`{id, version}` for create, `{id, version, status}` for act) and every
//! denial asserts the exact retained `(kind, code, message)` triple from
//! `domain/rfqs.ts` + `application/rfqs.ts`. The repository/staging fakes
//! record the guarded write family so a denial is also proven to stop
//! before any later write step.
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind, TimestampMillis};
use erpx_platform_runtime_server::public::http_support::serve;
use erpx_procurement_server::public::native_r3_rfq::{
    current_offers, fingerprint, operation_for_action, receipt_value, rfq_act, rfq_create,
    rfq_router, source_blocked, RfqHttpBackend, RfqHttpFuture, RfqHttpRequest, RfqHttpTarget,
    RfqActor, RfqAuthority, RfqCommitPlan, RfqConfigFact, RfqDemand, RfqEvidenceBinding,
    RfqFuture, RfqInsertPlan, RfqOfferInsertPlan, RfqProductFact, RfqRecordReceipt,
    RfqSource, RfqSourceAuthority, RfqSourceItem, RfqSourceRequest, RfqSupplierFact,
    RfqWarehouseFact, RfqWriteRepository, RfqWriteStaging, StoredRfqReceipt, OPERATION_CREATE,
};
use serde_json::{json, Value};

const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000); // 2027-01-15 UTC
const PERMISSION_MSG: &str = "Your selected role does not grant this permission.";

fn actor(user_id: &str, assignment_id: &str, permissions: &[&str]) -> RfqActor {
    RfqActor {
        user_id: user_id.into(),
        assignment_id: assignment_id.into(),
        company_id: CompanyId::new("company").unwrap(),
        branch_id: Some("branch".into()),
        department_id: None,
        revision: 1,
        assignment_version: 1,
        permissions: permissions.iter().map(|value| (*value).to_owned()).collect(),
        expires_at: NOW.get() + 60_000,
    }
}

fn purchase_actor() -> RfqActor {
    actor("owner", "grant-1", &["commerce.read", "commerce.purchase", "commerce.approve"])
}

fn assert_error(error: &BusinessError, kind: FailureKind, code: &str, message: &str) {
    assert_eq!(error.kind, kind, "kind for {code}");
    assert_eq!(error.code, code);
    assert_eq!(error.message, message);
}

// --- Fake repository -------------------------------------------------------

#[derive(Clone)]
struct Repo {
    stored: Option<StoredRfqReceipt>,
    config: Option<RfqConfigFact>,
    warehouse: Option<RfqWarehouseFact>,
    product: Option<RfqProductFact>,
    supplier: Option<RfqSupplierFact>,
    detail: Option<Value>,
    version_ok: bool,
    warehouse_ok: bool,
    product_ok: bool,
    supplier_ok: bool,
    request_ok: bool,
    receipt_ok: bool,
    calls: Vec<String>,
    demands: Vec<RfqDemand>,
    offer_plan: Option<RfqOfferInsertPlan>,
    events: Vec<(String, Option<String>)>,
}

impl Repo {
    fn new() -> Self {
        Self {
            stored: None,
            config: Some(RfqConfigFact { currency: "THB".into() }),
            warehouse: Some(RfqWarehouseFact { id: "w1".into(), branch_id: "branch".into(), version: 2 }),
            product: Some(RfqProductFact { id: "p1".into(), name: "Chair".into(), unit: "each".into(), version: 3 }),
            supplier: Some(RfqSupplierFact { id: "s1".into(), version: 4 }),
            detail: None,
            version_ok: true,
            warehouse_ok: true,
            product_ok: true,
            supplier_ok: true,
            request_ok: true,
            receipt_ok: true,
            calls: Vec::new(),
            demands: Vec::new(),
            offer_plan: None,
            events: Vec::new(),
        }
    }
    fn note(&mut self, name: &str) {
        self.calls.push(name.to_owned());
    }
    fn called(&self, name: &str) -> bool {
        self.calls.iter().any(|call| call == name)
    }
}

impl RfqWriteRepository for Repo {
    type Error = BusinessError;

    fn receipt<'a>(&'a mut self, _: &'a str) -> RfqFuture<'a, Option<StoredRfqReceipt>, Self::Error> {
        self.note("receipt");
        let value = self.stored.clone();
        Box::pin(async move { Ok(value) })
    }
    fn configuration<'a>(&'a mut self, _: &'a RfqActor) -> RfqFuture<'a, Option<RfqConfigFact>, Self::Error> {
        self.note("configuration");
        let value = self.config.clone();
        Box::pin(async move { Ok(value) })
    }
    fn warehouse<'a>(&'a mut self, _: &'a RfqActor, _: &'a str) -> RfqFuture<'a, Option<RfqWarehouseFact>, Self::Error> {
        self.note("warehouse");
        let value = self.warehouse.clone();
        Box::pin(async move { Ok(value) })
    }
    fn product<'a>(&'a mut self, _: &'a RfqActor, _: &'a str) -> RfqFuture<'a, Option<RfqProductFact>, Self::Error> {
        self.note("product");
        let value = self.product.clone();
        Box::pin(async move { Ok(value) })
    }
    fn supplier<'a>(&'a mut self, _: &'a RfqActor, _: &'a str, _: &'a str) -> RfqFuture<'a, Option<RfqSupplierFact>, Self::Error> {
        self.note("supplier");
        let value = self.supplier.clone();
        Box::pin(async move { Ok(value) })
    }
    fn detail_facts<'a>(&'a mut self, _: &'a RfqActor, _: &'a str) -> RfqFuture<'a, Option<Value>, Self::Error> {
        self.note("detail_facts");
        let value = self.detail.clone();
        Box::pin(async move { Ok(value) })
    }
    fn verify_version_guard<'a>(&'a mut self, _: &'a RfqActor, _: &'a str, _: i64, _: &'a str) -> RfqFuture<'a, bool, Self::Error> {
        self.note("verify_version_guard");
        let ok = self.version_ok;
        Box::pin(async move { Ok(ok) })
    }
    fn verify_warehouse_guard<'a>(&'a mut self, _: &'a RfqActor, _: &'a RfqWarehouseFact) -> RfqFuture<'a, bool, Self::Error> {
        self.note("verify_warehouse_guard");
        let ok = self.warehouse_ok;
        Box::pin(async move { Ok(ok) })
    }
    fn verify_product_guard<'a>(&'a mut self, _: &'a RfqActor, _: &'a RfqProductFact) -> RfqFuture<'a, bool, Self::Error> {
        self.note("verify_product_guard");
        let ok = self.product_ok;
        Box::pin(async move { Ok(ok) })
    }
    fn verify_supplier_guard<'a>(&'a mut self, _: &'a RfqActor, _: &'a RfqSupplierFact, _: &'a str) -> RfqFuture<'a, bool, Self::Error> {
        self.note("verify_supplier_guard");
        let ok = self.supplier_ok;
        Box::pin(async move { Ok(ok) })
    }
    fn verify_request_approval_guard<'a>(&'a mut self, _: &'a RfqActor, _: &'a str, _: i64, _: &'a str) -> RfqFuture<'a, bool, Self::Error> {
        self.note("verify_request_approval_guard");
        let ok = self.request_ok;
        Box::pin(async move { Ok(ok) })
    }
    fn insert_rfq<'a>(&'a mut self, _: &'a RfqActor, _: &'a str, _: &'a RfqInsertPlan, _: TimestampMillis) -> RfqFuture<'a, (), Self::Error> {
        self.note("insert_rfq");
        Box::pin(async move { Ok(()) })
    }
    fn insert_line<'a>(&'a mut self, _: &'a str, demand: &'a RfqDemand) -> RfqFuture<'a, (), Self::Error> {
        self.note("insert_line");
        self.demands.push(demand.clone());
        Box::pin(async move { Ok(()) })
    }
    fn insert_offer<'a>(&'a mut self, _: &'a RfqActor, plan: &'a RfqOfferInsertPlan, _: TimestampMillis) -> RfqFuture<'a, (), Self::Error> {
        self.note("insert_offer");
        self.offer_plan = Some(plan.clone());
        Box::pin(async move { Ok(()) })
    }
    fn insert_offer_line<'a>(&'a mut self, _: &'a str, _: usize, _: &'a str, _: i64, _: i64, _: i64, _: i64) -> RfqFuture<'a, (), Self::Error> {
        self.note("insert_offer_line");
        Box::pin(async move { Ok(()) })
    }
    fn apply_submit<'a>(&'a mut self, _: &'a RfqActor, _: &'a str, _: &'a str, _: &'a str) -> RfqFuture<'a, (), Self::Error> {
        self.note("apply_submit");
        Box::pin(async move { Ok(()) })
    }
    fn apply_approve<'a>(&'a mut self, _: &'a RfqActor, _: &'a str) -> RfqFuture<'a, (), Self::Error> {
        self.note("apply_approve");
        Box::pin(async move { Ok(()) })
    }
    fn apply_return<'a>(&'a mut self, _: &'a str) -> RfqFuture<'a, (), Self::Error> {
        self.note("apply_return");
        Box::pin(async move { Ok(()) })
    }
    fn apply_status<'a>(&'a mut self, _: &'a str, _: &'a str, _: TimestampMillis) -> RfqFuture<'a, (), Self::Error> {
        self.note("apply_status");
        Box::pin(async move { Ok(()) })
    }
    fn insert_event<'a>(&'a mut self, _: &'a RfqActor, _: &'a str, _: &'a str, _: i64, action: &'a str, _: &'a str, offer_id: Option<&'a str>, _: TimestampMillis) -> RfqFuture<'a, (), Self::Error> {
        self.note("insert_event");
        self.events.push((action.to_owned(), offer_id.map(ToOwned::to_owned)));
        Box::pin(async move { Ok(()) })
    }
    fn insert_receipt<'a>(&'a mut self, _: &'a RfqCommitPlan, _: &'a str, _: &'a str, _: &'a str, _: &'a str) -> RfqFuture<'a, bool, Self::Error> {
        self.note("insert_receipt");
        let ok = self.receipt_ok;
        Box::pin(async move { Ok(ok) })
    }
    fn audit<'a>(&'a mut self, _: &'a RfqCommitPlan, _: &'a RfqRecordReceipt, _: &'a str) -> RfqFuture<'a, (), Self::Error> {
        self.note("audit");
        Box::pin(async move { Ok(()) })
    }
    fn outbox<'a>(&'a mut self, _: &'a RfqCommitPlan, _: &'a RfqRecordReceipt, _: &'a str) -> RfqFuture<'a, (), Self::Error> {
        self.note("outbox");
        Box::pin(async move { Ok(()) })
    }
}

// --- Fake staging ----------------------------------------------------------

#[derive(Default)]
struct Stage {
    source: Option<RfqSource>,
    calls: Vec<String>,
}

impl RfqWriteStaging for Stage {
    type Error = BusinessError;

    fn admit<'a>(&'a mut self, _: &'a RfqActor, _: &'a str, _: &'a str) -> RfqFuture<'a, (), Self::Error> {
        self.calls.push("admit".into());
        Box::pin(async move { Ok(()) })
    }
    fn quotation_source<'a>(&'a mut self, _: &'a RfqActor, _: &'a str) -> RfqFuture<'a, RfqSource, Self::Error> {
        self.calls.push("quotation_source".into());
        let source = self.source.clone().expect("stage source");
        Box::pin(async move { Ok(source) })
    }
    fn prepare_source<'a>(&'a mut self, source: &'a RfqSource, _: &'a str) -> RfqFuture<'a, RfqSourceAuthority, Self::Error> {
        self.calls.push("prepare_source".into());
        let authority = RfqSourceAuthority {
            request_id: source.request.id.clone(),
            company_id: "company".into(),
            version: source.request.version,
            state: source.request.state.clone(),
            evidence_version: source.request.evidence_version,
        };
        Box::pin(async move { Ok(authority) })
    }
    fn stage_source_authority<'a>(&'a mut self, _: &'a RfqSourceAuthority) -> RfqFuture<'a, (), Self::Error> {
        self.calls.push("stage_source_authority".into());
        Box::pin(async move { Ok(()) })
    }
    fn prepare_evidence<'a>(&'a mut self, binding: &'a RfqEvidenceBinding) -> RfqFuture<'a, RfqEvidenceBinding, Self::Error> {
        self.calls.push("prepare_evidence".into());
        let value = binding.clone();
        Box::pin(async move { Ok(value) })
    }
    fn stage_evidence_guards<'a>(&'a mut self, _: &'a RfqEvidenceBinding) -> RfqFuture<'a, (), Self::Error> {
        self.calls.push("stage_evidence_guards".into());
        Box::pin(async move { Ok(()) })
    }
    fn stage_evidence_steps<'a>(&'a mut self, _: &'a RfqEvidenceBinding) -> RfqFuture<'a, (), Self::Error> {
        self.calls.push("stage_evidence_steps".into());
        Box::pin(async move { Ok(()) })
    }
    fn notify_rfq<'a>(&'a mut self, _: &'a RfqActor, _: &'a str, _: &'a str) -> RfqFuture<'a, (), Self::Error> {
        self.calls.push("notify_rfq".into());
        Box::pin(async move { Ok(()) })
    }
}

// --- Factories -------------------------------------------------------------

fn source() -> RfqSource {
    RfqSource {
        request: RfqSourceRequest {
            id: "req-1".into(),
            branch_id: "branch".into(),
            department_id: None,
            needed_date: Some("2027-02-01".into()),
            currency: "THB".into(),
            state: "in_progress".into(),
            version: 3,
            evidence_version: 2,
            items_json: "[]".into(),
        },
        items: vec![RfqSourceItem {
            quantity: "10".into(),
            unit: "each".into(),
            requested_milli: 10_000,
            allocated_milli: 0,
            remaining_milli: 10_000,
        }],
    }
}

fn create_input() -> Value {
    json!({
        "title": "Office chairs", "warehouseId": "w1", "neededDate": "2027-02-01",
        "demandEvidence": "New joiners need chairs",
        "lines": [{"productId": "p1", "quantity": "2"}]
    })
}

fn sourced_create_input() -> Value {
    json!({
        "requestId": "req-1", "requestVersion": 3,
        "title": "Office chairs", "warehouseId": "w1", "neededDate": "2027-02-01",
        "demandEvidence": "New joiners need chairs",
        "lines": [{
            "requestItemOrdinal": 0, "requestQuantity": "4",
            "requestUnitsPerProductUnit": "2", "productId": "p1", "quantity": "2"
        }]
    })
}

fn detail_value(status: &str) -> Value {
    json!({
        "rfq": {
            "id": "rfq-1", "status": status, "currency": "THB", "branch_id": "branch",
            "department_id": null, "created_by": "creator", "submitted_by": "proposer",
            "selected_offer_id": "o1", "request_id": null,
            "request_evidence_version": null, "request_items_json": null
        },
        "lines": [{"id": "l1", "quantity_milli": 2500}],
        "offers": [{"id": "o1", "supplier_id": "s1", "valid_until": "2999-01-01", "recorded_by": "recorder"}],
        "offerLines": [], "events": [], "current": [], "sourceBlocked": false,
        "sourceState": null
    })
}

fn linked_detail(status: &str, evidence_version: Value) -> Value {
    let mut detail = detail_value(status);
    detail["rfq"]["request_id"] = json!("req-1");
    detail["rfq"]["request_evidence_version"] = evidence_version;
    detail["rfq"]["request_items_json"] = json!("[]");
    detail["sourceState"] = json!({
        "state": "in_progress", "evidence_version": 2, "items_json": "[]",
        "approval_json": "{\"decision\":\"approved\"}"
    });
    detail
}

fn offer_input() -> Value {
    json!({
        "action": "offer", "expectedVersion": 1, "supplierId": "s1",
        "reference": "Quote Q-1", "evidence": "Supplier PDF attached",
        "arrivalDate": "2027-02-10", "validUntil": "2999-01-01",
        "lines": [{"lineId": "l1", "price": "10.00", "taxBps": 700}]
    })
}

fn transition_input(action: &str, expected_version: i64) -> Value {
    json!({"action": action, "expectedVersion": expected_version, "reason": "Reviewed comparison"})
}

fn stored_receipt(operation: &str, record_id: &str, input: &Value, result: Value) -> StoredRfqReceipt {
    StoredRfqReceipt {
        operation: operation.into(),
        actor_id: "owner".into(),
        record_id: record_id.into(),
        request_fingerprint: fingerprint(operation, record_id, input),
        authority_json: Some(serde_json::to_string(&RfqAuthority::from_actor(&purchase_actor())).unwrap()),
        result_json: Some(result.to_string()),
    }
}

// --- Create: success shapes ------------------------------------------------

#[tokio::test]
async fn create_success_returns_id_and_version_without_status() {
    let mut repo = Repo::new();
    let mut stage = Stage::default();
    let receipt = rfq_create(&purchase_actor(), &mut repo, &mut stage, &create_input(), "key-1", NOW)
        .await
        .unwrap();
    assert_eq!(receipt, RfqRecordReceipt { id: "rfq-key-1".into(), version: 1, status: None });
    assert_eq!(receipt_value(&receipt), json!({"id": "rfq-key-1", "version": 1}));
    assert_eq!(receipt_value(&receipt).get("status"), None);
    assert_eq!(
        repo.calls,
        ["receipt", "warehouse", "configuration", "product", "insert_rfq",
         "verify_warehouse_guard", "verify_product_guard", "insert_line",
         "insert_event", "insert_receipt", "audit", "outbox"]
    );
    assert_eq!(repo.events, [("create".to_owned(), None)]);
    assert_eq!(stage.calls, ["notify_rfq"]);
    let mapping = repo.demands[0].mapping.clone();
    assert_eq!(mapping, None);
    assert_eq!(repo.demands[0].quantity_milli, 2000);
}

#[tokio::test]
async fn create_with_source_success_stages_authority_and_mapping() {
    let mut repo = Repo::new();
    let mut stage = Stage { source: Some(source()), ..Stage::default() };
    let receipt = rfq_create(&purchase_actor(), &mut repo, &mut stage, &sourced_create_input(), "key-2", NOW)
        .await
        .unwrap();
    assert_eq!(receipt_value(&receipt), json!({"id": "rfq-key-2", "version": 1}));
    assert_eq!(stage.calls, ["quotation_source", "prepare_source", "stage_source_authority", "notify_rfq"]);
    let mapping = repo.demands[0].mapping.clone().unwrap();
    assert_eq!((mapping.ordinal, mapping.request_milli, mapping.request_unit.as_str(), mapping.factor_milli), (0, 4000, "each", 2000));
}

#[tokio::test]
async fn create_mapping_unit_falls_back_to_each_like_retained_ts() {
    // Retained TS: `line.requestUnit !== (item.unit || "each")`.
    let mut sourced = source();
    sourced.items[0].unit = String::new();
    let mut input = sourced_create_input();
    input["lines"][0]["requestUnit"] = json!("each");
    let mut repo = Repo::new();
    let mut stage = Stage { source: Some(sourced), ..Stage::default() };
    let receipt = rfq_create(&purchase_actor(), &mut repo, &mut stage, &input, "key-3", NOW)
        .await
        .unwrap();
    assert_eq!(receipt.version, 1);
    assert_eq!(repo.demands[0].mapping.clone().unwrap().request_unit, "each");
}

// --- Create: retained denials ----------------------------------------------

#[tokio::test]
async fn create_denials_reach_no_write_step() {
    // Short title: schema denial before any repository call.
    let mut repo = Repo::new();
    let mut stage = Stage::default();
    let mut input = create_input();
    input["title"] = json!("ab");
    let error = rfq_create(&purchase_actor(), &mut repo, &mut stage, &input, "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::InvalidInput, "PROCUREMENT_RFQ_INPUT_INVALID", "Use one bounded Procurement quotation request.");
    assert!(repo.calls.is_empty());

    // No commerce.purchase: retained PERMISSION_REQUIRED, still no calls.
    let reader = actor("owner", "grant-1", &["commerce.read"]);
    let error = rfq_create(&reader, &mut repo, &mut stage, &create_input(), "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::Forbidden, "PERMISSION_REQUIRED", PERMISSION_MSG);
    assert!(repo.calls.is_empty());

    // Expired work context.
    let mut expired = purchase_actor();
    expired.expires_at = NOW.get();
    let error = rfq_create(&expired, &mut repo, &mut stage, &create_input(), "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::Forbidden, "WORK_CONTEXT_EXPIRED", "The selected work context expired. Refresh the page and retry.");
    assert!(repo.calls.is_empty());
}

#[tokio::test]
async fn create_source_changed_denials_match_retained_ts() {
    // Stale request version.
    let mut input = sourced_create_input();
    input["requestVersion"] = json!(2);
    let mut repo = Repo::new();
    let mut stage = Stage { source: Some(source()), ..Stage::default() };
    let error = rfq_create(&purchase_actor(), &mut repo, &mut stage, &input, "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::Conflict, "RFQ_REQUEST_CHANGED", "Refresh the approved requisition and use its currency.");
    assert!(!repo.called("insert_rfq"));

    // Source currency no longer matches commerce configuration.
    let mut sourced = source();
    sourced.request.currency = "USD".into();
    let mut repo = Repo::new();
    let mut stage = Stage { source: Some(sourced), ..Stage::default() };
    let error = rfq_create(&purchase_actor(), &mut repo, &mut stage, &sourced_create_input(), "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::Conflict, "RFQ_REQUEST_CHANGED", "Refresh the approved requisition and use its currency.");
    assert!(!repo.called("insert_rfq"));
}

#[tokio::test]
async fn create_mapping_denials_match_retained_ts() {
    let dup_msg = "Map each selected requisition item at most once in this quotation request.";
    let choose_msg = "Choose an unallocated request quantity and record an exact conversion to the product purchasing unit.";

    // Same source ordinal twice.
    let mut input = sourced_create_input();
    input["lines"] = json!([
        {"requestItemOrdinal": 0, "requestQuantity": "2", "productId": "p1", "quantity": "1"},
        {"requestItemOrdinal": 0, "requestQuantity": "2", "productId": "p2", "quantity": "1"}
    ]);
    let mut repo = Repo::new();
    let mut stage = Stage { source: Some(source()), ..Stage::default() };
    let error = rfq_create(&purchase_actor(), &mut repo, &mut stage, &input, "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::InvalidInput, "RFQ_REQUEST_MAPPING_REQUIRED", dup_msg);

    // Requested more than the remaining allocation.
    let mut input = sourced_create_input();
    input["lines"][0]["requestQuantity"] = json!("20");
    input["lines"][0]["requestUnitsPerProductUnit"] = json!("2");
    input["lines"][0]["quantity"] = json!("10");
    let mut repo = Repo::new();
    let mut stage = Stage { source: Some(source()), ..Stage::default() };
    let error = rfq_create(&purchase_actor(), &mut repo, &mut stage, &input, "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::InvalidInput, "RFQ_REQUEST_MAPPING_REQUIRED", choose_msg);

    // Inexact conversion (request 4, product 2, factor 1).
    let mut input = sourced_create_input();
    input["lines"][0].as_object_mut().unwrap().remove("requestUnitsPerProductUnit");
    let mut repo = Repo::new();
    let mut stage = Stage { source: Some(source()), ..Stage::default() };
    let error = rfq_create(&purchase_actor(), &mut repo, &mut stage, &input, "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::InvalidInput, "RFQ_REQUEST_MAPPING_REQUIRED", choose_msg);

    // Request unit disagrees with the source item unit.
    let mut input = sourced_create_input();
    input["lines"][0]["requestUnit"] = json!("box");
    let mut repo = Repo::new();
    let mut stage = Stage { source: Some(source()), ..Stage::default() };
    let error = rfq_create(&purchase_actor(), &mut repo, &mut stage, &input, "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::InvalidInput, "RFQ_REQUEST_MAPPING_REQUIRED", choose_msg);
    assert!(!repo.called("insert_rfq"));
}

#[tokio::test]
async fn create_setup_and_demand_denials_match_retained_ts() {
    let setup_msg = "Choose an active warehouse and configure commerce currency.";

    // Missing warehouse.
    let mut repo = Repo::new();
    repo.warehouse = None;
    let mut stage = Stage::default();
    let error = rfq_create(&purchase_actor(), &mut repo, &mut stage, &create_input(), "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::InvalidInput, "RFQ_SETUP_REQUIRED", setup_msg);

    // Missing commerce configuration.
    let mut repo = Repo::new();
    repo.config = None;
    let mut stage = Stage::default();
    let error = rfq_create(&purchase_actor(), &mut repo, &mut stage, &create_input(), "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::InvalidInput, "RFQ_SETUP_REQUIRED", setup_msg);

    // Warehouse branch differs from the source request branch.
    let mut repo = Repo::new();
    repo.warehouse = Some(RfqWarehouseFact { id: "w1".into(), branch_id: "other".into(), version: 2 });
    let mut stage = Stage { source: Some(source()), ..Stage::default() };
    let error = rfq_create(&purchase_actor(), &mut repo, &mut stage, &sourced_create_input(), "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::InvalidInput, "RFQ_SETUP_REQUIRED", setup_msg);
    assert!(!repo.called("insert_rfq"));

    // Duplicate product lines.
    let mut input = create_input();
    input["lines"] = json!([{"productId": "p1", "quantity": "1"}, {"productId": "p1", "quantity": "1"}]);
    let mut repo = Repo::new();
    let mut stage = Stage::default();
    let error = rfq_create(&purchase_actor(), &mut repo, &mut stage, &input, "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::InvalidInput, "RFQ_DUPLICATE_PRODUCT", "Use one demand line per product.");

    // Missing/inactive product.
    let mut repo = Repo::new();
    repo.product = None;
    let mut stage = Stage::default();
    let error = rfq_create(&purchase_actor(), &mut repo, &mut stage, &create_input(), "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::InvalidInput, "RFQ_DEMAND_INVALID", "Select active products with positive quantities.");
    assert!(!repo.called("insert_rfq"));
}

#[tokio::test]
async fn create_guard_and_receipt_conflicts_match_retained_shapes() {
    let changed_msg = "The quotation request changed. Refresh and review again.";

    // Warehouse guard miss after the RFQ insert: no line/receipt writes.
    let mut repo = Repo::new();
    repo.warehouse_ok = false;
    let mut stage = Stage::default();
    let error = rfq_create(&purchase_actor(), &mut repo, &mut stage, &create_input(), "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::Conflict, "RFQ_CHANGED", changed_msg);
    assert!(repo.called("insert_rfq"));
    assert!(!repo.called("insert_line"));
    assert!(!repo.called("insert_receipt"));

    // Product guard miss.
    let mut repo = Repo::new();
    repo.product_ok = false;
    let mut stage = Stage::default();
    let error = rfq_create(&purchase_actor(), &mut repo, &mut stage, &create_input(), "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::Conflict, "RFQ_CHANGED", changed_msg);
    assert!(!repo.called("insert_line"));

    // Receipt insert loses the command-key race.
    let mut repo = Repo::new();
    repo.receipt_ok = false;
    let mut stage = Stage::default();
    let error = rfq_create(&purchase_actor(), &mut repo, &mut stage, &create_input(), "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::Conflict, "IDEMPOTENCY_CONFLICT", "This command key belongs to a different request.");
    assert!(repo.called("insert_receipt"));
    assert!(!repo.called("audit"));
}

// --- Replay shapes ---------------------------------------------------------

#[tokio::test]
async fn replay_returns_prior_receipt_without_writes() {
    let input = create_input();
    let mut repo = Repo::new();
    repo.stored = Some(stored_receipt(OPERATION_CREATE, "rfq-key-1", &input, json!({"id": "rfq-key-1", "version": 1})));
    let mut stage = Stage::default();
    let receipt = rfq_create(&purchase_actor(), &mut repo, &mut stage, &input, "key-1", NOW).await.unwrap();
    assert_eq!(receipt_value(&receipt), json!({"id": "rfq-key-1", "version": 1}));
    assert_eq!(repo.calls, ["receipt"]);
    assert!(stage.calls.is_empty());
}

#[tokio::test]
async fn replay_denials_match_retained_shapes() {
    let input = create_input();

    // Same key recorded for a different operation/input.
    let mut repo = Repo::new();
    let mut stored = stored_receipt(OPERATION_CREATE, "rfq-key-1", &input, json!({"id": "rfq-key-1", "version": 1}));
    stored.request_fingerprint = "0".into();
    repo.stored = Some(stored);
    let mut stage = Stage::default();
    let error = rfq_create(&purchase_actor(), &mut repo, &mut stage, &input, "key-1", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::Conflict, "IDEMPOTENCY_CONFLICT", "This command key belongs to a different request.");
    assert_eq!(repo.calls, ["receipt"]);

    // Authority stamp no longer matches the actor.
    let mut repo = Repo::new();
    let mut stored = stored_receipt(OPERATION_CREATE, "rfq-key-1", &input, json!({"id": "rfq-key-1", "version": 1}));
    let mut other = purchase_actor();
    other.revision = 9;
    stored.authority_json = Some(serde_json::to_string(&RfqAuthority::from_actor(&other)).unwrap());
    repo.stored = Some(stored);
    let mut stage = Stage::default();
    let error = rfq_create(&purchase_actor(), &mut repo, &mut stage, &input, "key-1", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::Conflict, "WORK_CONTEXT_CHANGED", "Your work role changed. Reload and review before retrying.");

    // Missing authority stamp.
    let mut repo = Repo::new();
    let mut stored = stored_receipt(OPERATION_CREATE, "rfq-key-1", &input, json!({"id": "rfq-key-1", "version": 1}));
    stored.authority_json = None;
    repo.stored = Some(stored);
    let mut stage = Stage::default();
    let error = rfq_create(&purchase_actor(), &mut repo, &mut stage, &input, "key-1", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::Unavailable, "COMMAND_RECEIPT_INVALID", "The Procurement command acknowledgement could not be read back.");

    // Missing result payload.
    let mut repo = Repo::new();
    let mut stored = stored_receipt(OPERATION_CREATE, "rfq-key-1", &input, json!({"id": "rfq-key-1", "version": 1}));
    stored.result_json = None;
    repo.stored = Some(stored);
    let mut stage = Stage::default();
    let error = rfq_create(&purchase_actor(), &mut repo, &mut stage, &input, "key-1", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::Unavailable, "COMMAND_RECEIPT_INCOMPLETE", "The Procurement command acknowledgement is incomplete.");

    // Malformed result payload.
    let mut repo = Repo::new();
    let mut stored = stored_receipt(OPERATION_CREATE, "rfq-key-1", &input, json!({"id": "rfq-key-1", "version": 1}));
    stored.result_json = Some("not-json".into());
    repo.stored = Some(stored);
    let mut stage = Stage::default();
    let error = rfq_create(&purchase_actor(), &mut repo, &mut stage, &input, "key-1", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::Unavailable, "COMMAND_RECEIPT_INVALID", "The Procurement command acknowledgement could not be read back.");
}

// --- Act: success shapes ---------------------------------------------------

#[tokio::test]
async fn act_offer_success_returns_bumped_version_and_status() {
    let mut repo = Repo::new();
    repo.detail = Some(detail_value("collecting"));
    let mut stage = Stage::default();
    let mut input = offer_input();
    input["attachmentSetIds"] = json!(["set-1"]);
    let receipt = rfq_act(&purchase_actor(), &mut repo, &mut stage, "rfq-1", &input, "act-1", NOW).await.unwrap();
    assert_eq!(receipt_value(&receipt), json!({"id": "rfq-1", "version": 2, "status": "collecting"}));
    let plan = repo.offer_plan.clone().unwrap();
    assert_eq!((plan.offer_id.as_str(), plan.subtotal, plan.tax), ("rfq-offer-act-1", 2500, 175));
    assert!(repo.called("insert_offer_line"));
    assert_eq!(repo.events, [("offer".to_owned(), Some("o1".to_owned()))]);
    assert_eq!(stage.calls, ["prepare_evidence", "stage_evidence_guards", "stage_evidence_steps", "notify_rfq"]);
}

#[tokio::test]
async fn act_transitions_return_their_retained_status() {
    // submit -> review
    let mut repo = Repo::new();
    repo.detail = Some(detail_value("collecting"));
    let mut stage = Stage::default();
    let mut input = transition_input("submit", 2);
    input["offerId"] = json!("o1");
    let receipt = rfq_act(&purchase_actor(), &mut repo, &mut stage, "rfq-1", &input, "act-2", NOW).await.unwrap();
    assert_eq!(receipt_value(&receipt), json!({"id": "rfq-1", "version": 3, "status": "review"}));
    assert!(repo.called("apply_submit"));
    assert_eq!(repo.events, [("submit".to_owned(), Some("o1".to_owned()))]);

    // approve -> approved (independent reviewer, unexpired selected offer)
    let mut repo = Repo::new();
    repo.detail = Some(detail_value("review"));
    let mut stage = Stage::default();
    let receipt = rfq_act(&purchase_actor(), &mut repo, &mut stage, "rfq-1", &transition_input("approve", 3), "act-3", NOW).await.unwrap();
    assert_eq!(receipt_value(&receipt), json!({"id": "rfq-1", "version": 4, "status": "approved"}));
    assert!(repo.called("apply_approve"));

    // return -> collecting, prior selection cleared in the event
    let mut repo = Repo::new();
    repo.detail = Some(detail_value("review"));
    let mut stage = Stage::default();
    let receipt = rfq_act(&purchase_actor(), &mut repo, &mut stage, "rfq-1", &transition_input("return", 4), "act-4", NOW).await.unwrap();
    assert_eq!(receipt_value(&receipt), json!({"id": "rfq-1", "version": 5, "status": "collecting"}));
    assert!(repo.called("apply_return"));
    assert_eq!(repo.events, [("return".to_owned(), None)]);

    // cancel from collecting -> cancelled, no transition statement of its own
    let mut repo = Repo::new();
    repo.detail = Some(detail_value("collecting"));
    let mut stage = Stage::default();
    let receipt = rfq_act(&purchase_actor(), &mut repo, &mut stage, "rfq-1", &transition_input("cancel", 1), "act-5", NOW).await.unwrap();
    assert_eq!(receipt_value(&receipt), json!({"id": "rfq-1", "version": 2, "status": "cancelled"}));
    assert!(!repo.called("apply_submit") && !repo.called("apply_approve") && !repo.called("apply_return"));
    assert!(repo.called("apply_status"));
}

#[tokio::test]
async fn act_replay_returns_prior_receipt_without_detail_read() {
    let input = transition_input("cancel", 3);
    let mut repo = Repo::new();
    repo.stored = Some(stored_receipt(
        &operation_for_action("cancel"), "rfq-1", &input,
        json!({"id": "rfq-1", "version": 4, "status": "cancelled"}),
    ));
    let mut stage = Stage::default();
    let receipt = rfq_act(&purchase_actor(), &mut repo, &mut stage, "rfq-1", &input, "act-6", NOW).await.unwrap();
    assert_eq!(receipt_value(&receipt), json!({"id": "rfq-1", "version": 4, "status": "cancelled"}));
    assert_eq!(repo.calls, ["receipt"]);
}

// --- Act: retained denials -------------------------------------------------

#[tokio::test]
async fn act_gate_and_not_found_denials_match_retained_ts() {
    // Unknown action: schema denial before any repository call.
    let mut repo = Repo::new();
    let mut stage = Stage::default();
    let input = json!({"action": "invite", "expectedVersion": 1, "reason": "some reason"});
    let error = rfq_act(&purchase_actor(), &mut repo, &mut stage, "rfq-1", &input, "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::InvalidInput, "PROCUREMENT_RFQ_INPUT_INVALID", "Use one bounded Procurement quotation request.");
    assert!(repo.calls.is_empty());

    // Missing RFQ in scope.
    let error = rfq_act(&purchase_actor(), &mut repo, &mut stage, "rfq-1", &transition_input("cancel", 1), "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::NotFound, "RFQ_NOT_FOUND", "Quotation request not found in this scope.");

    // Purchase gate runs before the receipt read.
    let mut repo = Repo::new();
    repo.detail = Some(detail_value("collecting"));
    let mut stage = Stage::default();
    let reader = actor("owner", "grant-1", &["commerce.read"]);
    let error = rfq_act(&reader, &mut repo, &mut stage, "rfq-1", &transition_input("cancel", 1), "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::Forbidden, "PERMISSION_REQUIRED", PERMISSION_MSG);
    assert!(repo.calls.is_empty());

    // Read gate runs after replay, before the detail read.
    let purchaser = actor("owner", "grant-1", &["commerce.purchase"]);
    let error = rfq_act(&purchaser, &mut repo, &mut stage, "rfq-1", &transition_input("cancel", 1), "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::Forbidden, "PERMISSION_REQUIRED", PERMISSION_MSG);
    assert_eq!(repo.calls, ["receipt"]);
    assert!(!repo.called("detail_facts"));
}

#[tokio::test]
async fn act_offer_denials_match_retained_ts() {
    let offer_msg = "Choose an active supplier in the RFQ currency and an unexpired quote.";
    let complete_msg = "Quote every demand line exactly once for a comparable offer.";

    // Locked: RFQ no longer collecting.
    let mut repo = Repo::new();
    repo.detail = Some(detail_value("review"));
    let mut stage = Stage::default();
    let error = rfq_act(&purchase_actor(), &mut repo, &mut stage, "rfq-1", &offer_input(), "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::Conflict, "RFQ_LOCKED", "Return the award to collection before recording another offer.");
    assert!(!repo.called("insert_offer"));

    // Missing/inactive supplier in the RFQ currency.
    let mut repo = Repo::new();
    repo.detail = Some(detail_value("collecting"));
    repo.supplier = None;
    let mut stage = Stage::default();
    let error = rfq_act(&purchase_actor(), &mut repo, &mut stage, "rfq-1", &offer_input(), "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::InvalidInput, "RFQ_OFFER_INVALID", offer_msg);

    // Expired quote (today is 2027-01-15).
    let mut repo = Repo::new();
    repo.detail = Some(detail_value("collecting"));
    let mut stage = Stage::default();
    let mut input = offer_input();
    input["validUntil"] = json!("2027-01-14");
    let error = rfq_act(&purchase_actor(), &mut repo, &mut stage, "rfq-1", &input, "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::InvalidInput, "RFQ_OFFER_INVALID", offer_msg);

    // Incomplete coverage: two demand lines, one quoted.
    let mut repo = Repo::new();
    let mut detail = detail_value("collecting");
    detail["lines"] = json!([{"id": "l1", "quantity_milli": 2500}, {"id": "l2", "quantity_milli": 1000}]);
    repo.detail = Some(detail);
    let mut stage = Stage::default();
    let error = rfq_act(&purchase_actor(), &mut repo, &mut stage, "rfq-1", &offer_input(), "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::InvalidInput, "RFQ_COMPLETE_OFFER_REQUIRED", complete_msg);

    // Duplicate quoted line.
    let mut repo = Repo::new();
    let mut detail = detail_value("collecting");
    detail["lines"] = json!([{"id": "l1", "quantity_milli": 2500}, {"id": "l2", "quantity_milli": 1000}]);
    repo.detail = Some(detail);
    let mut stage = Stage::default();
    let mut input = offer_input();
    input["lines"] = json!([
        {"lineId": "l1", "price": "10.00", "taxBps": 700},
        {"lineId": "l1", "price": "9.00", "taxBps": 700}
    ]);
    let error = rfq_act(&purchase_actor(), &mut repo, &mut stage, "rfq-1", &input, "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::InvalidInput, "RFQ_COMPLETE_OFFER_REQUIRED", complete_msg);

    // Foreign demand line.
    let mut repo = Repo::new();
    repo.detail = Some(detail_value("collecting"));
    let mut stage = Stage::default();
    let mut input = offer_input();
    input["lines"][0]["lineId"] = json!("foreign");
    let error = rfq_act(&purchase_actor(), &mut repo, &mut stage, "rfq-1", &input, "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::InvalidInput, "RFQ_FOREIGN_LINE", "Use this RFQ demand only.");
    assert!(!repo.called("insert_offer"));
}

#[tokio::test]
async fn act_transition_denials_match_retained_ts() {
    let current_msg = "Select a current unexpired supplier offer while collecting.";
    let approver_msg = "A different purchasing manager must review the creator, proposer and selected offer recorder.";

    // Submit a non-current offer.
    let mut repo = Repo::new();
    repo.detail = Some(detail_value("collecting"));
    let mut stage = Stage::default();
    let mut input = transition_input("submit", 2);
    input["offerId"] = json!("missing-offer");
    let error = rfq_act(&purchase_actor(), &mut repo, &mut stage, "rfq-1", &input, "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::Conflict, "RFQ_CURRENT_OFFER_REQUIRED", current_msg);
    assert!(!repo.called("apply_submit"));

    // Submit an expired current offer.
    let mut repo = Repo::new();
    let mut detail = detail_value("collecting");
    detail["offers"][0]["valid_until"] = json!("2027-01-14");
    repo.detail = Some(detail);
    let mut stage = Stage::default();
    let mut input = transition_input("submit", 2);
    input["offerId"] = json!("o1");
    let error = rfq_act(&purchase_actor(), &mut repo, &mut stage, "rfq-1", &input, "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::Conflict, "RFQ_CURRENT_OFFER_REQUIRED", current_msg);

    // Approve by the selected offer's recorder.
    let mut repo = Repo::new();
    repo.detail = Some(detail_value("review"));
    let mut stage = Stage::default();
    let recorder = actor("recorder", "grant-2", &["commerce.read", "commerce.purchase", "commerce.approve"]);
    let error = rfq_act(&recorder, &mut repo, &mut stage, "rfq-1", &transition_input("approve", 3), "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::Forbidden, "RFQ_INDEPENDENT_APPROVER_REQUIRED", approver_msg);

    // Approve without the approve permission: permission gate fires first.
    let mut repo = Repo::new();
    repo.detail = Some(detail_value("review"));
    let mut stage = Stage::default();
    let buyer = actor("owner", "grant-1", &["commerce.read", "commerce.purchase"]);
    let error = rfq_act(&buyer, &mut repo, &mut stage, "rfq-1", &transition_input("approve", 3), "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::Forbidden, "PERMISSION_REQUIRED", PERMISSION_MSG);

    // Approve an expired selected quote.
    let mut repo = Repo::new();
    let mut detail = detail_value("review");
    detail["offers"][0]["valid_until"] = json!("2027-01-14");
    repo.detail = Some(detail);
    let mut stage = Stage::default();
    let error = rfq_act(&purchase_actor(), &mut repo, &mut stage, "rfq-1", &transition_input("approve", 3), "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::Conflict, "RFQ_QUOTE_EXPIRED", "The selected quotation expired. Return it for a replacement.");

    // Return from collecting.
    let mut repo = Repo::new();
    repo.detail = Some(detail_value("collecting"));
    let mut stage = Stage::default();
    let error = rfq_act(&purchase_actor(), &mut repo, &mut stage, "rfq-1", &transition_input("return", 1), "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::Conflict, "RFQ_RETURN_INVALID", "Only an unconsumed review or award can return to collection.");

    // Cancel after handoff (ordered).
    let mut repo = Repo::new();
    repo.detail = Some(detail_value("ordered"));
    let mut stage = Stage::default();
    let error = rfq_act(&purchase_actor(), &mut repo, &mut stage, "rfq-1", &transition_input("cancel", 5), "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::Conflict, "RFQ_CANCEL_INVALID", "The purchase order owns cancellation after handoff.");

    // Creator cancelling an approved award.
    let mut repo = Repo::new();
    repo.detail = Some(detail_value("approved"));
    let mut stage = Stage::default();
    let creator = actor("creator", "grant-3", &["commerce.read", "commerce.purchase", "commerce.approve"]);
    let error = rfq_act(&creator, &mut repo, &mut stage, "rfq-1", &transition_input("cancel", 4), "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::Forbidden, "RFQ_INDEPENDENT_APPROVER_REQUIRED", "A different manager must cancel an approved award.");
    assert!(!repo.called("apply_status"));
}

#[tokio::test]
async fn act_blocked_source_denies_all_but_cancel() {
    let blocked_msg = "The requisition is no longer approved and ready with the same demand. Resolve the source or cancel this RFQ.";
    // Source evidence_version (2) lags the RFQ stamp (1): blocked.
    let mut repo = Repo::new();
    repo.detail = Some(linked_detail("collecting", json!(1)));
    let mut stage = Stage::default();
    let error = rfq_act(&purchase_actor(), &mut repo, &mut stage, "rfq-1", &offer_input(), "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::Conflict, "RFQ_REQUEST_CHANGED", blocked_msg);
    assert!(!repo.called("insert_offer"));

    // Cancel stays available while blocked, without the request-approval guard.
    let receipt = rfq_act(&purchase_actor(), &mut repo, &mut stage, "rfq-1", &transition_input("cancel", 1), "k2", NOW).await.unwrap();
    assert_eq!(receipt_value(&receipt), json!({"id": "rfq-1", "version": 2, "status": "cancelled"}));
    assert!(!repo.called("verify_request_approval_guard"));
}

#[tokio::test]
async fn act_guard_misses_stop_before_writes() {
    let changed_msg = "The quotation request changed. Refresh and review again.";

    // Stale version on a transition.
    let mut repo = Repo::new();
    repo.detail = Some(detail_value("collecting"));
    repo.version_ok = false;
    let mut stage = Stage::default();
    let mut input = transition_input("submit", 2);
    input["offerId"] = json!("o1");
    let error = rfq_act(&purchase_actor(), &mut repo, &mut stage, "rfq-1", &input, "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::Conflict, "RFQ_CHANGED", changed_msg);
    assert!(!repo.called("apply_submit") && !repo.called("apply_status") && !repo.called("insert_receipt"));

    // Supplier changed under an offer.
    let mut repo = Repo::new();
    repo.detail = Some(detail_value("collecting"));
    repo.supplier_ok = false;
    let mut stage = Stage::default();
    let error = rfq_act(&purchase_actor(), &mut repo, &mut stage, "rfq-1", &offer_input(), "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::Conflict, "RFQ_CHANGED", changed_msg);
    assert!(!repo.called("insert_offer"));

    // Source approval changed under a linked offer.
    let mut repo = Repo::new();
    repo.detail = Some(linked_detail("collecting", json!(2)));
    repo.request_ok = false;
    let mut stage = Stage::default();
    let error = rfq_act(&purchase_actor(), &mut repo, &mut stage, "rfq-1", &offer_input(), "k", NOW).await.unwrap_err();
    assert_error(&error, FailureKind::Conflict, "RFQ_CHANGED", changed_msg);
    assert!(repo.called("verify_request_approval_guard"));
    assert!(!repo.called("insert_offer"));
}

// --- Pure retained-helper parity -------------------------------------------

#[test]
fn current_offers_dedupes_missing_supplier_as_one_bucket() {
    // Retained TS `findIndex(prior.supplier_id === offer.supplier_id)`:
    // repeated `undefined` collapses to the first offer.
    let offers = vec![
        json!({"id": "a"}),
        json!({"id": "b"}),
        json!({"id": "c", "supplier_id": "s1"}),
        json!({"id": "d", "supplier_id": "s1"}),
        json!({"id": "e", "supplier_id": ""}),
        json!({"id": "f", "supplier_id": ""}),
    ];
    let ids: Vec<String> = current_offers(&offers).iter().map(|offer| offer["id"].as_str().unwrap().to_owned()).collect();
    assert_eq!(ids, ["a", "c", "e"]);
}

#[test]
fn source_blocked_uses_numeric_evidence_version_like_ts() {
    let current = json!({"state": "in_progress", "evidence_version": 2, "items_json": "[]", "approval_json": "{\"decision\":\"approved\"}"});
    let rfq = |evidence: Value| json!({
        "request_id": "r1", "status": "review",
        "request_evidence_version": evidence, "request_items_json": "[]"
    });
    assert!(!source_blocked(&rfq(json!(2)), Some(&current)));
    assert!(!source_blocked(&rfq(json!("2")), Some(&current)));
    assert!(!source_blocked(&rfq(json!("02")), Some(&current)));
    assert!(source_blocked(&rfq(json!(1)), Some(&current)));
    assert!(source_blocked(&rfq(json!("x")), Some(&current)));
}

// --- HTTP error shape ------------------------------------------------------

struct ConflictBackend;

impl RfqHttpBackend for ConflictBackend {
    fn workspace<'a>(&'a self, _: RfqHttpRequest<'a>) -> RfqHttpFuture<'a, Value> {
        Box::pin(async move { Ok(json!({})) })
    }
    fn create<'a>(&'a self, _: RfqHttpRequest<'a>, _: Value, _: &'a str) -> RfqHttpFuture<'a, Value> {
        Box::pin(async move {
            Err(BusinessError::new(
                FailureKind::Conflict,
                "RFQ_CHANGED",
                "The quotation request changed. Refresh and review again.",
            ))
        })
    }
    fn detail<'a>(&'a self, _: RfqHttpRequest<'a>, _: &'a str) -> RfqHttpFuture<'a, Value> {
        Box::pin(async move { Ok(json!({})) })
    }
    fn act<'a>(&'a self, _: RfqHttpRequest<'a>, _: &'a str, _: Value, _: &'a str) -> RfqHttpFuture<'a, Value> {
        Box::pin(async move { Ok(json!({})) })
    }
}

#[tokio::test]
async fn http_conflict_keeps_the_retained_error_envelope() {
    use std::sync::Arc;
    let router = rfq_router(vec![RfqHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: Arc::new(ConflictBackend),
    }])
    .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let _ = serve(listener, router).await;
    });

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let payload = "{\"title\":\"Chairs\"}";
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    stream
        .write_all(
            format!(
                "POST /api/v1/holdings/acme/procurement-rfqs HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\nIdempotency-Key: key-1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                payload.len(),
                payload
            )
            .as_bytes(),
        )
        .await
        .unwrap();
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).await.unwrap();
    let text = String::from_utf8_lossy(&bytes).into_owned();
    assert!(text.starts_with("HTTP/1.1 409"), "status line: {text}");
    assert!(text.to_lowercase().contains("cache-control: private, no-store"), "headers: {text}");
    let body: Value = serde_json::from_str(text.split("\r\n\r\n").nth(1).unwrap()).unwrap();
    assert_eq!(
        body,
        json!({"error": {"code": "RFQ_CHANGED", "message": "The quotation request changed. Refresh and review again."}})
    );
    server.abort();
}
