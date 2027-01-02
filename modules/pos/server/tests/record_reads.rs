use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, StatusCode, serde_json,
};
use erpx_platform_shared_server::public::{
    BusinessError, CompanyId, FailureKind, RecordId, TimestampMillis,
};
use erpx_pos_server::public::read::{
    POS_PERMISSION_NAMES, PosCashMovementRow, PosCashSummary, PosLineRow, PosPaymentRow,
    PosReadActor, PosReadFuture, PosRegisterRow, PosSaleRow, PosSettingsRow, PosShiftRow,
    PosShiftTenderRow,
    PosWorkspaceEntitlements, PosWorkspaceQuery, PosWorkspaceRepository, PosWorkspaceSource,
    PosWorkspaceTab, pos_workspace,
};
use erpx_pos_server::public::read_http::{
    PosWorkspaceHttpBackend, PosWorkspaceHttpFuture, PosWorkspaceHttpRequest,
    PosWorkspaceHttpResponse, PosWorkspaceHttpState, PosWorkspaceHttpTarget,
};
use std::sync::{Arc, Mutex};

const NOW: TimestampMillis = TimestampMillis::new(1_800_000_000_000);
const BUSINESS_DATE: &str = "2027-01-15";

fn actor() -> PosReadActor {
    PosReadActor {
        user_id: "cashier".into(),
        company_id: CompanyId::new("company").unwrap(),
        branch_id: Some(RecordId::new("branch").unwrap()),
        department_id: None,
        permissions: vec!["pos.read".into(), "pos.sell".into()],
        modules: vec!["pos".into()],
        expires_at: NOW.get() + 60_000,
    }
}

fn register() -> PosRegisterRow {
    PosRegisterRow {
        id: "register".into(),
        company_id: "company".into(),
        branch_id: "branch".into(),
        warehouse_id: "warehouse".into(),
        name: "Retail".into(),
        mode: "retail".into(),
        active: true,
        version: 1,
        warehouse_name: "Warehouse".into(),
    }
}

fn settings() -> PosSettingsRow {
    PosSettingsRow {
        catalogue_schedules_json: "{}".into(),
        enabled: true,
        currency: "THB".into(),
        timezone: "Asia/Bangkok".into(),
        cashier_discount_bps: 500,
        version: 3,
    }
}

fn shift() -> PosShiftRow {
    PosShiftRow {
        id: "shift".into(),
        register_id: "register".into(),
        register_name: "Retail".into(),
        company_id: "company".into(),
        branch_id: "branch".into(),
        business_date: BUSINESS_DATE.into(),
        opened_by: "cashier".into(),
        opened_at: 1_700_000_000_000,
        opening_minor: 100_000,
        state: "closed".into(),
        counted_minor: Some(140_000),
        expected_minor: Some(150_000),
        variance_minor: Some(-10_000),
        closed_by: Some("cashier".into()),
        closed_at: Some(1_700_003_600_000),
        version: 2,
        cash_expected_minor: 150_000,
        tender_totals: vec![
            PosShiftTenderRow {
                method: "cash".into(),
                received_minor: 200_000,
                returned_minor: 50_000,
            },
            PosShiftTenderRow {
                method: "transfer".into(),
                received_minor: 80_000,
                returned_minor: 0,
            },
        ],
    }
}

fn movement() -> PosCashMovementRow {
    PosCashMovementRow {
        id: "movement".into(),
        shift_id: "shift".into(),
        register_id: "register".into(),
        amount_minor: 50_000,
        reason: "Opening float top-up".into(),
        created_by: "cashier".into(),
        approved_by: None,
        created_at: 1_700_000_100_000,
    }
}

fn source() -> PosWorkspaceSource {
    PosWorkspaceSource {
        registers: vec![register()],
        settings: Some(settings()),
        shifts: vec![shift()],
        cash_movements: vec![movement()],
        cash_summary: PosCashSummary {
            pending_count: 1,
            pending_minor: 50_000,
            approved_count: 0,
            approved_minor: 0,
        },
        ..PosWorkspaceSource::default()
    }
}

fn shift_query() -> PosWorkspaceQuery {
    PosWorkspaceQuery {
        tab: Some(PosWorkspaceTab::Shifts),
        shift_id: Some("shift".into()),
        ..PosWorkspaceQuery::default()
    }
}

struct Probe {
    result: PosWorkspaceSource,
    calls: usize,
}

impl PosWorkspaceRepository for Probe {
    type Error = BusinessError;

    fn business_date<'a>(
        &'a mut self,
        _: &'a CompanyId,
        _: TimestampMillis,
    ) -> PosReadFuture<'a, String, Self::Error> {
        Box::pin(async { Ok(BUSINESS_DATE.into()) })
    }

    fn workspace<'a>(
        &'a mut self,
        _: &'a PosReadActor,
        _: &'a PosWorkspaceQuery,
        _: &'a str,
    ) -> PosReadFuture<'a, PosWorkspaceSource, Self::Error> {
        self.calls += 1;
        let result = self.result.clone();
        Box::pin(async move { Ok(result) })
    }
}

#[tokio::test]
async fn shift_by_id_returns_the_full_record() {
    let mut probe = Probe {
        result: source(),
        calls: 0,
    };
    let workspace = pos_workspace(
        &actor(),
        &shift_query(),
        &PosWorkspaceEntitlements::default(),
        &mut probe,
        NOW,
    )
    .await
    .unwrap();
    assert_eq!(probe.calls, 1);
    assert_eq!(workspace.shifts.len(), 1);
    let wire = workspace.to_wire();
    let row = &wire["shifts"][0];
    assert_eq!(row["id"], "shift");
    assert_eq!(row["register_name"], "Retail");
    assert_eq!(row["business_date"], BUSINESS_DATE);
    assert_eq!(row["state"], "closed");
    assert_eq!(row["opening_minor"], 100_000);
    assert_eq!(row["counted_minor"], 140_000);
    assert_eq!(row["expected_minor"], 150_000);
    assert_eq!(row["variance_minor"], -10_000);
    assert_eq!(row["cash_expected_minor"], 150_000);
    assert_eq!(row["tender_totals"][0]["method"], "cash");
    assert_eq!(row["tender_totals"][0]["received_minor"], 200_000);
    assert_eq!(row["tender_totals"][0]["returned_minor"], 50_000);
    assert_eq!(row["tender_totals"][1]["method"], "transfer");
    assert_eq!(row["tender_totals"][1]["received_minor"], 80_000);
    assert_eq!(row["tender_totals"][1]["returned_minor"], 0);
    assert_eq!(row["version"], 2);
    assert_eq!(wire["cashMovements"][0]["id"], "movement");
}

#[tokio::test]
async fn shift_by_id_missing_is_not_found() {
    let mut result = source();
    result.shifts = Vec::new();
    result.cash_movements = Vec::new();
    let mut probe = Probe { result, calls: 0 };
    let error = pos_workspace(
        &actor(),
        &shift_query(),
        &PosWorkspaceEntitlements::default(),
        &mut probe,
        NOW,
    )
    .await
    .unwrap_err();
    assert_eq!(error.kind, FailureKind::NotFound);
    assert_eq!(error.code, "POS_NOT_FOUND");
}

#[tokio::test]
async fn shift_by_id_out_of_scope_is_not_found() {
    let mut result = source();
    result.shifts[0].branch_id = "other-branch".into();
    let mut probe = Probe { result, calls: 0 };
    let error = pos_workspace(
        &actor(),
        &shift_query(),
        &PosWorkspaceEntitlements::default(),
        &mut probe,
        NOW,
    )
    .await
    .unwrap_err();
    assert_eq!(error.kind, FailureKind::NotFound);
    assert_eq!(error.code, "POS_NOT_FOUND");
}

#[tokio::test]
async fn shift_by_id_duplicate_rows_fail_closed() {
    let mut result = source();
    let mut duplicate = shift();
    duplicate.id = "shift-2".into();
    result.shifts.push(duplicate);
    let mut probe = Probe { result, calls: 0 };
    let error = pos_workspace(
        &actor(),
        &shift_query(),
        &PosWorkspaceEntitlements::default(),
        &mut probe,
        NOW,
    )
    .await
    .unwrap_err();
    assert_eq!(error.code, "POS_SOURCE_INVALID");
}

#[tokio::test]
async fn shift_by_id_denied_and_invalid_query_never_read() {
    let mut denied = actor();
    denied.permissions = Vec::new();
    let mut probe = Probe {
        result: source(),
        calls: 0,
    };
    assert!(
        pos_workspace(
            &denied,
            &shift_query(),
            &PosWorkspaceEntitlements::default(),
            &mut probe,
            NOW,
        )
        .await
        .is_err()
    );
    assert_eq!(probe.calls, 0);
    let invalid = PosWorkspaceQuery {
        tab: Some(PosWorkspaceTab::Shifts),
        shift_id: Some("x".repeat(201)),
        ..PosWorkspaceQuery::default()
    };
    assert!(
        pos_workspace(
            &actor(),
            &invalid,
            &PosWorkspaceEntitlements::default(),
            &mut probe,
            NOW,
        )
        .await
        .is_err()
    );
    assert_eq!(probe.calls, 0);
}

#[derive(Default)]
struct HttpProbe {
    seen: Arc<Mutex<Vec<String>>>,
}

fn permissions() -> serde_json::Value {
    serde_json::json!(
        POS_PERMISSION_NAMES
            .iter()
            .map(|name| ((*name).to_owned(), serde_json::json!(name == &"pos.read")))
            .collect::<serde_json::Map<String, serde_json::Value>>()
    )
}

impl PosWorkspaceHttpBackend for HttpProbe {
    fn company_id(&self) -> &str {
        "company"
    }

    fn read<'a>(
        &'a self,
        request: PosWorkspaceHttpRequest<'a>,
    ) -> PosWorkspaceHttpFuture<'a, PosWorkspaceHttpResponse> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(format!(
                "{}|{}|{}",
                request.query.tab.map_or("-", |tab| tab.as_str()),
                request.query.shift_id.as_deref().unwrap_or("-"),
                request.query.sale_id.as_deref().unwrap_or("-")
            ));
            Ok(PosWorkspaceHttpResponse {
                data: serde_json::json!({
                    "businessDate": BUSINESS_DATE,
                    "registers": [],
                    "settings": null,
                    "shifts": [],
                    "cashMovements": [],
                    "cashSummary": {"pendingCount": 0, "pendingMinor": 0, "approvedCount": 0, "approvedMinor": 0},
                    "day": {"businessDate": BUSINESS_DATE, "state": "open", "close": null},
                    "sales": [],
                    "sale": null,
                    "lines": [],
                    "payments": [],
                    "permissions": permissions(),
                    "entitlements": {"packageEnforced": false, "roomChargeEnabled": true},
                    "purchases": null,
                    "userId": "cashier",
                    "companyId": "company",
                    "branchId": "branch"
                }),
                context: serde_json::json!({"userId": "cashier", "companyId": "company"}),
            })
        })
    }
}

fn http_state(probe: Arc<HttpProbe>) -> PosWorkspaceHttpState {
    PosWorkspaceHttpState::new(vec![PosWorkspaceHttpTarget {
        host: "acme.example.test".into(),
        holding_slug: "acme".into(),
        origin: "https://acme.example.test".into(),
        backend: probe,
    }])
    .unwrap()
}

fn http_headers() -> HeaderMap {
    let mut headers = HeaderMap::new();
    for (name, value) in [
        ("host", "acme.example.test"),
        ("origin", "https://acme.example.test"),
        ("x-erpx-context-company", "company"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    headers
}

#[tokio::test]
async fn workspace_shift_param_forwards_the_by_id_query() {
    let probe = Arc::new(HttpProbe::default());
    let state = http_state(probe.clone());
    let response = state
        .read(&http_headers(), "acme", Some("tab=shifts&shift=shift-1"))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(probe.seen.lock().unwrap().last().unwrap(), "shifts|shift-1|-");
    let response = state
        .read(&http_headers(), "acme", Some("tab=shifts"))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(probe.seen.lock().unwrap().last().unwrap(), "shifts|-|-");
}

#[tokio::test]
async fn workspace_shift_param_rejects_duplicates() {
    let state = http_state(Arc::new(HttpProbe::default()));
    let response = state
        .read(
            &http_headers(),
            "acme",
            Some("tab=shifts&shift=shift-1&shift=shift-2"),
        )
        .await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

fn sale() -> PosSaleRow {
    PosSaleRow {
        id: "sale-1".into(),
        company_id: "company".into(),
        branch_id: "branch".into(),
        register_id: "register".into(),
        shift_id: "shift".into(),
        number: "R-1001".into(),
        business_date: BUSINESS_DATE.into(),
        state: "completed".into(),
        currency: "THB".into(),
        party_id: None,
        subtotal_minor: 10_000,
        tax_minor: 700,
        discount_minor: 0,
        total_minor: 10_700,
        created_by: "cashier".into(),
        created_at: 1_700_000_100_000,
        version: 2,
    }
}

fn line() -> PosLineRow {
    PosLineRow {
        id: "line-1".into(),
        sale_id: "sale-1".into(),
        fulfillment_id: "fulfillment-1".into(),
        fulfillment_state: "delivered".into(),
        product_id: "product-1".into(),
        name: "Noodles".into(),
        quantity_milli: 1000,
        price_minor: 10_000,
        discount_minor: 0,
        subtotal_minor: 10_000,
        tax_minor: 700,
        returned_milli: 0,
        refunded_minor: 0,
    }
}

fn payment() -> PosPaymentRow {
    PosPaymentRow {
        id: "payment-1".into(),
        sale_id: "sale-1".into(),
        method: "cash".into(),
        state: "succeeded".into(),
        amount_minor: 10_700,
        tendered_minor: 11_000,
        refunded_minor: 700,
        reference: String::new(),
        payer_email: Some("payer@example.test".into()),
        checkout_url: Some("https://checkout.stripe.com/c/pay/cs_test_wire1108".into()),
        qr_data: Some("qr-data-test-123".into()),
        created_by: "cashier".into(),
        created_at: 1_700_000_200_000,
        version: 1,
        provider_confirmed: false,
    }
}

fn sale_source() -> PosWorkspaceSource {
    PosWorkspaceSource {
        sale: Some(sale()),
        lines: vec![line()],
        payments: vec![payment()],
        ..source()
    }
}

fn sale_query() -> PosWorkspaceQuery {
    PosWorkspaceQuery {
        sale_id: Some("sale-1".into()),
        ..PosWorkspaceQuery::default()
    }
}

#[tokio::test]
async fn sale_by_id_returns_sale_lines_and_payments() {
    let mut probe = Probe {
        result: sale_source(),
        calls: 0,
    };
    let workspace = pos_workspace(
        &actor(),
        &sale_query(),
        &PosWorkspaceEntitlements::default(),
        &mut probe,
        NOW,
    )
    .await
    .unwrap();
    assert_eq!(probe.calls, 1);
    let found = workspace.sale.as_ref().unwrap();
    assert_eq!(found.id, "sale-1");
    assert_eq!(found.number, "R-1001");
    assert_eq!(found.total_minor, 10_700);
    assert_eq!(found.version, 2);
    assert_eq!(workspace.lines.len(), 1);
    assert_eq!(workspace.lines[0].id, "line-1");
    assert_eq!(workspace.payments.len(), 1);
    assert_eq!(workspace.payments[0].id, "payment-1");
    assert_eq!(
        workspace.payments[0].payer_email.as_deref(),
        Some("payer@example.test")
    );
    assert_eq!(
        workspace.to_wire()["payments"][0]["payer_email"],
        "payer@example.test"
    );
    assert_eq!(workspace.payments[0].refunded_minor, 700);
    assert_eq!(workspace.to_wire()["payments"][0]["refunded_minor"], 700);
    assert_eq!(
        workspace.payments[0].checkout_url.as_deref(),
        Some("https://checkout.stripe.com/c/pay/cs_test_wire1108")
    );
    assert_eq!(workspace.payments[0].qr_data.as_deref(), Some("qr-data-test-123"));
    assert_eq!(
        workspace.to_wire()["payments"][0]["checkout_url"],
        "https://checkout.stripe.com/c/pay/cs_test_wire1108"
    );
    assert_eq!(workspace.to_wire()["payments"][0]["qr_data"], "qr-data-test-123");
}

#[tokio::test]
async fn sale_by_id_missing_is_not_found() {
    let mut result = sale_source();
    result.sale = None;
    result.lines = Vec::new();
    result.payments = Vec::new();
    let mut probe = Probe { result, calls: 0 };
    let error = pos_workspace(
        &actor(),
        &sale_query(),
        &PosWorkspaceEntitlements::default(),
        &mut probe,
        NOW,
    )
    .await
    .unwrap_err();
    assert_eq!(error.kind, FailureKind::NotFound);
    assert_eq!(error.code, "POS_NOT_FOUND");
}

#[tokio::test]
async fn sale_by_id_out_of_scope_is_not_found() {
    let mut result = sale_source();
    result.sale.as_mut().unwrap().branch_id = "other-branch".into();
    let mut probe = Probe { result, calls: 0 };
    let error = pos_workspace(
        &actor(),
        &sale_query(),
        &PosWorkspaceEntitlements::default(),
        &mut probe,
        NOW,
    )
    .await
    .unwrap_err();
    assert_eq!(error.kind, FailureKind::NotFound);
    assert_eq!(error.code, "POS_NOT_FOUND");
}

#[tokio::test]
async fn sale_by_id_denied_never_reads() {
    let mut denied = actor();
    denied.permissions = Vec::new();
    let mut probe = Probe {
        result: sale_source(),
        calls: 0,
    };
    assert!(
        pos_workspace(
            &denied,
            &sale_query(),
            &PosWorkspaceEntitlements::default(),
            &mut probe,
            NOW,
        )
        .await
        .is_err()
    );
    assert_eq!(probe.calls, 0);
}

#[tokio::test]
async fn workspace_sale_param_forwards_the_by_id_query() {
    let probe = Arc::new(HttpProbe::default());
    let state = http_state(probe.clone());
    let response = state.read(&http_headers(), "acme", Some("sale=sale-1")).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(probe.seen.lock().unwrap().last().unwrap(), "-|-|sale-1");
    let response = state
        .read(&http_headers(), "acme", Some("sale=sale-1&sale=sale-2"))
        .await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(probe.seen.lock().unwrap().len(), 1);
}
