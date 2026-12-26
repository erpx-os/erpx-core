//! Pin/parity tests for the native Holding target billing read
//! (`GET /api/v1/holdings/{holding_slug}/billing/target`) against the
//! retained TypeScript route projection. The exact owner dispatch is
//! exercised without opening a socket; mounting the router into composition
//! remains the lead's integration step.
use erpx_billing_server::public::holding_target_http::{
    BillingHoldingTargetHttpBackend, BillingHoldingTargetHttpFuture,
    BillingHoldingTargetHttpRequest, BillingHoldingTargetHttpResponse,
    BillingHoldingTargetHttpState, BillingHoldingTargetHttpTarget, holding_target_data,
};
use erpx_billing_server::public::target::{
    MeasuredActiveNow, MeasuredAi, MeasuredOperatingCosts, MeasuredSeats, MeasuredStorage,
    OperatingCategories, OperatingCategory, PeriodApproval, PeriodCompleteness,
    TargetBillingPeriodView, TargetMeasuredEvidence, TargetMeasuredEvidenceSnapshot,
    TargetRatedLine,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, StatusCode, body::to_bytes, header, serde_json,
};
use serde_json::json;
use std::sync::{Arc, Mutex};

fn line(kind: &str, source_key: Option<&str>, reconciliation: &str) -> TargetRatedLine {
    TargetRatedLine {
        kind: kind.to_owned(),
        description: format!("rated {kind}"),
        amount_satang: Some(250),
        source_key: source_key.map(str::to_owned),
        measured_quantity: Some("2".to_owned()),
        verified_provider_cost_satang: None,
        evidence_id: None,
        statement_id: None,
        reconciliation_status: reconciliation.to_owned(),
        provider: None,
        funding_source: None,
        request_status: None,
        provider_units: None,
    }
}

fn fixture() -> TargetBillingPeriodView {
    TargetBillingPeriodView {
        holding_id: "h042".into(),
        month: "2027-02".into(),
        assignment: None,
        price: None,
        measured_evidence: TargetMeasuredEvidence {
            snapshot: Some(TargetMeasuredEvidenceSnapshot {
                id: "snapshot-9".into(),
                refreshed_at: 1798761600000,
                source_count: 3,
                seat_source_count: 1,
                ai_coverage: "partial".into(),
                storage_coverage: "measured".into(),
                seat_coverage: "unavailable".into(),
            }),
            ai: MeasuredAi {
                requests: None,
                input_tokens: None,
                output_tokens: None,
                platform_succeeded: 1,
                platform_verified: 1,
                platform_pending: 0,
                byok: 0,
                failed: 2,
                simulation: 0,
                unknown: 3,
                verified_provider_cost_satang: None,
                chargeable_verified_provider_cost_satang: None,
                total_provider_cost_satang: None,
                sources: vec![],
            },
            storage: MeasuredStorage {
                original_count: None,
                active_bytes_at_end: None,
                byte_milliseconds: None,
                coverage: "unavailable".into(),
            },
            seats: MeasuredSeats {
                distinct_users: None,
                active_seat_milliseconds: None,
                coverage: "unavailable".into(),
                active_now: MeasuredActiveNow {
                    status: "unavailable".into(),
                    count: None,
                    as_of: None,
                },
            },
            operating_costs: MeasuredOperatingCosts {
                categories: OperatingCategories {
                    infrastructure: OperatingCategory {
                        status: "unavailable".into(),
                        amount_satang: None,
                    },
                    backup: OperatingCategory {
                        status: "unavailable".into(),
                        amount_satang: None,
                    },
                    stripe: OperatingCategory {
                        status: "unavailable".into(),
                        amount_satang: None,
                    },
                    support: OperatingCategory {
                        status: "unavailable".into(),
                        amount_satang: None,
                    },
                },
                total_verified_satang: None,
            },
        },
        completeness: PeriodCompleteness {
            ready: false,
            missing: vec![
                "provider_cost_missing:stripe".into(),
                "provider_cost_missing:adyen".into(),
                "snapshot_missing".into(),
            ],
            meter_snapshot_id: None,
        },
        approval: PeriodApproval {
            eligible: false,
            blockers: vec![],
        },
        lines: vec![
            line("seat", Some("seat-source"), "not_required"),
            line("storage", None, "not_required"),
        ],
        sources: vec![
            line("ai", Some("a1"), "verified"),
            line("ai", Some("a2"), "verified"),
            line("ai", Some("a3"), "not_required"),
        ],
        statement_reconciliation: vec![],
        total_satang: None,
        invoice: None,
        state: "unassigned".into(),
    }
}

#[test]
fn projection_pins_the_retained_route_shape() {
    let data = holding_target_data(&fixture()).unwrap();
    assert_eq!(data.as_object().unwrap().len(), 12);
    assert_eq!(data["holdingId"], json!("h042"));
    assert_eq!(data["month"], json!("2027-02"));
    assert!(data["assignment"].is_null());
    assert!(data["price"].is_null());
    assert!(data["invoice"].is_null());
    assert!(data["totalSatang"].is_null());
    assert_eq!(data["measuredSourceCount"], json!(3));
    assert_eq!(
        data["completeness"]["missing"],
        json!(["provider_cost_missing", "snapshot_missing"])
    );
    assert_eq!(data["verification"], json!({"required": 2, "verified": 2}));
    let lines = data["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["kind"], json!("storage"));
    assert_eq!(
        data["measuredEvidence"]["snapshot"]["sourceCount"],
        json!(3)
    );
    assert_eq!(data["measuredEvidence"]["ai"]["unknown"], json!(3));
    assert_eq!(data["state"], json!("unassigned"));
}

struct Probe {
    seen: Arc<Mutex<Vec<String>>>,
}

impl BillingHoldingTargetHttpBackend for Probe {
    fn target<'a>(
        &'a self,
        request: BillingHoldingTargetHttpRequest<'a>,
    ) -> BillingHoldingTargetHttpFuture<'a, BillingHoldingTargetHttpResponse> {
        Box::pin(async move {
            self.seen.lock().unwrap().push(format!(
                "{}:{}:{}",
                request.host, request.holding_slug, request.month
            ));
            Ok(BillingHoldingTargetHttpResponse {
                view: fixture(),
                context: json!({"userId": "owner-9", "holdingId": "h042"}),
            })
        })
    }
}

#[tokio::test]
async fn handler_pins_month_forwarding_and_envelope() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let backend: Arc<dyn BillingHoldingTargetHttpBackend> = Arc::new(Probe { seen: seen.clone() });
    let state = BillingHoldingTargetHttpState::new(vec![BillingHoldingTargetHttpTarget {
        host: "holding.erpxbrowser.test:3102".into(),
        holding_slug: "acme".into(),
        company_id: "acme-co".into(),
        origin: "http://127.0.0.1:3102".into(),
        backend,
    }])
    .unwrap();
    let mut headers = HeaderMap::new();
    headers.insert("host", "holding.erpxbrowser.test:3102".parse().unwrap());
    headers.insert("origin", "http://127.0.0.1:3102".parse().unwrap());

    let response = state
        .holding_target(&headers, "acme", Some("month=2027-02"))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers().get(header::CACHE_CONTROL).unwrap(),
        "private, no-store"
    );
    assert_eq!(
        seen.lock().unwrap().as_slice(),
        ["holding.erpxbrowser.test:3102:acme:2027-02"]
    );
    let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
    let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["data"]["month"], json!("2027-02"));
    assert_eq!(body["context"]["userId"], json!("owner-9"));

    let rejected = state
        .holding_target(&headers, "acme", Some("month=2027-2"))
        .await;
    assert_eq!(rejected.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let bytes = to_bytes(rejected.into_body(), 64 * 1024).await.unwrap();
    let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body["error"]["code"], json!("INVALID_MONTH"));
    assert_eq!(seen.lock().unwrap().len(), 1);
}
