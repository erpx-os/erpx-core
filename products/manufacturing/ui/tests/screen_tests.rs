use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Context, Transport, TransportResponse};
use erpx_manufacturing_product_ui::port::{
    Access, CalculateScenario, CompleteOperation, CreateSpec, Fut, HttpManufacturingPort,
    ManufacturingError, ManufacturingPort, MaterialAllocation, OrderEvent, OrderEventPage,
    OutputAllocation, Recommendation, RecommendationPage, ReportOrder, Scenario, ScenarioPage,
    Spec, SpecLine, SpecOp, SpecPage,
};
use erpx_manufacturing_product_ui::screens::{
    Pick, allowed_order_actions, approved_specs, can_cancel, can_cancel_order, can_scrap_order,
    create_note, date_ok, draft_calculate, draft_complete, draft_material_allocations,
    draft_output_allocations, draft_report, draft_spec, error_line, find_scenario, find_spec,
    order_access_ok, order_action_label, order_actions, order_actions_for, order_current,
    order_event_rows, order_expected_status, order_note, pick_scenario, pick_spec, proposed_count,
    qty, qty_text_ok,
    reason_ok, rec_review_actions, rec_review_note, reserve_expiry, retryable, review_actions,
    scenario_cancel_note, scenario_rows, scenario_totals, spec_review_note, spec_rows,
};

fn run<T>(future: impl Future<Output = T>) -> T {
    let mut future = Box::pin(future);
    let waker = Waker::noop();
    let mut cx = TaskContext::from_waker(&waker);
    loop {
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(value) => return value,
            Poll::Pending => std::thread::yield_now(),
        }
    }
}

#[derive(Clone)]
struct Rec {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
    reply: Arc<Result<(u16, String), String>>,
}

impl Rec {
    fn new(status: u16, body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Ok((status, body.to_owned()))),
        }
    }

    fn down(message: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            reply: Arc::new(Err(message.to_owned())),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for Rec {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        match self.reply.as_ref() {
            Ok((status, body)) => Ok(TransportResponse {
                status: *status,
                body: body.clone(),
            }),
            Err(message) => Err(message.clone()),
        }
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            format!("POST {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        match self.reply.as_ref() {
            Ok((status, reply_body)) => Ok(TransportResponse {
                status: *status,
                body: reply_body.clone(),
            }),
            Err(message) => Err(message.clone()),
        }
    }

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            format!("PATCH {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        match self.reply.as_ref() {
            Ok((status, reply_body)) => Ok(TransportResponse {
                status: *status,
                body: reply_body.clone(),
            }),
            Err(message) => Err(message.clone()),
        }
    }
}

struct Mock {
    specs: Vec<Spec>,
    scenarios: Vec<Scenario>,
    recommendations: Vec<Recommendation>,
    order_events: Vec<OrderEvent>,
    access: Access,
    fail: Option<ManufacturingError>,
}

impl Mock {
    fn sample() -> Self {
        Self {
            specs: vec![
                Spec {
                    id: "spec1".to_owned(),
                    name: "Widget A".to_owned(),
                    mode: "make".to_owned(),
                    output_product_id: "prod1".to_owned(),
                    batch_quantity_milli: 10_000,
                    expected_yield_bps: 9_500,
                    state: "approved".to_owned(),
                    version: 3,
                    line_count: 2,
                    operation_count: 1,
                },
                Spec {
                    id: "spec2".to_owned(),
                    name: "Widget B".to_owned(),
                    mode: "make".to_owned(),
                    output_product_id: "prod2".to_owned(),
                    batch_quantity_milli: 2_500,
                    expected_yield_bps: 9_000,
                    state: "draft".to_owned(),
                    version: 1,
                    line_count: 1,
                    operation_count: 0,
                },
            ],
            scenarios: vec![Scenario {
                id: "scn1".to_owned(),
                specification_id: "spec1".to_owned(),
                specification_version: 3,
                demand_quantity_milli: 25_000,
                due_date: "2026-09-01".to_owned(),
                capacity_minutes: 480,
                state: "calculated".to_owned(),
                version: 2,
                shortage_count: 1,
            }],
            recommendations: vec![
                Recommendation {
                    id: "rec1".to_owned(),
                    scenario_id: "scn1".to_owned(),
                    scenario_version: 2,
                    recommended_quantity_milli: 25_000,
                    required_minutes: 300,
                    feasible_date: "2026-08-20".to_owned(),
                    state: "proposed".to_owned(),
                    version: 1,
                },
                Recommendation {
                    id: "rec2".to_owned(),
                    scenario_id: "scn-other".to_owned(),
                    scenario_version: 1,
                    recommended_quantity_milli: 5_000,
                    required_minutes: 60,
                    feasible_date: "2026-08-21".to_owned(),
                    state: "proposed".to_owned(),
                    version: 1,
                },
            ],
            order_events: vec![OrderEvent {
                id: "e1".to_owned(),
                order_id: "ord1".to_owned(),
                version: 1,
                action: "create".to_owned(),
                actor_id: "planner1".to_owned(),
                reason: "approved recommendation".to_owned(),
                status: "planned".to_owned(),
                created_at: 100,
            }],
            access: Access {
                read: true,
                write: true,
                review: true,
                role: Some("planner".to_owned()),
            },
            fail: None,
        }
    }
}

impl ManufacturingPort for Mock {
    fn access<'a>(&'a self) -> Fut<'a, Access> {
        let access = self.access.clone();
        Box::pin(async move { Ok(access) })
    }

    fn list_specs<'a>(&'a self) -> Fut<'a, SpecPage> {
        let page = SpecPage {
            items: self.specs.clone(),
            access: self.access.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_spec<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Spec>> {
        let found = self.specs.iter().find(|spec| spec.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_scenarios<'a>(&'a self) -> Fut<'a, ScenarioPage> {
        let page = ScenarioPage {
            items: self.scenarios.clone(),
            access: self.access.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_scenario<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Scenario>> {
        let found = self
            .scenarios
            .iter()
            .find(|scenario| scenario.id == id)
            .cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_scenario_recommendations<'a>(
        &'a self,
        scenario_id: &'a str,
    ) -> Fut<'a, RecommendationPage> {
        let items: Vec<Recommendation> = self
            .recommendations
            .iter()
            .filter(|rec| rec.scenario_id == scenario_id)
            .cloned()
            .collect();
        let access = self.access.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(RecommendationPage { items, access }),
            }
        })
    }

    fn list_order_events<'a>(&'a self, order_id: &'a str) -> Fut<'a, OrderEventPage> {
        let items: Vec<OrderEvent> = self
            .order_events
            .iter()
            .filter(|event| event.order_id == order_id)
            .cloned()
            .collect();
        let access = self.access.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(OrderEventPage { items, access }),
            }
        })
    }

    fn get_recommendation<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Recommendation>> {
        let found = self
            .recommendations
            .iter()
            .find(|rec| rec.id == id)
            .cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }
}

#[test]
fn mock_spec_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_specs()).expect("spec page");
    let rows = spec_rows(&page);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "Widget A");
    assert_eq!(rows[0].sub, "make · approved");
    assert_eq!(rows[0].amount, "10.000");
    assert_eq!(pick_spec(&page, "spec2"), Pick::Show("spec2".to_owned()));
    assert_eq!(
        pick_spec(&page, "gone"),
        Pick::Missing("gone".to_owned())
    );
    let found = run(mock.get_spec("spec2")).expect("spec read");
    assert_eq!(found.map(|spec| spec.name), Some("Widget B".to_owned()));
    let absent = run(mock.get_spec("gone")).expect("missing read");
    assert_eq!(absent, None);
    assert!(find_spec(&page, "spec1").is_some());
}

#[test]
fn mock_scenario_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_scenarios()).expect("scenario page");
    let rows = scenario_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "scn1");
    assert_eq!(rows[0].sub, "calculated · 2026-09-01");
    assert_eq!(rows[0].amount, "25.000");
    assert_eq!(pick_scenario(&page, "scn1"), Pick::Show("scn1".to_owned()));
    assert_eq!(
        pick_scenario(&page, "nope"),
        Pick::Missing("nope".to_owned())
    );
    assert!(find_scenario(&page, "scn1").is_some());
    let found = run(mock.get_scenario("scn1")).expect("scenario read");
    assert_eq!(
        found.map(|scenario| scenario.specification_id),
        Some("spec1".to_owned())
    );
    assert_eq!(run(mock.get_scenario("nope")).expect("missing read"), None);
}

#[test]
fn mock_scenario_recommendations_scope_to_scenario() {
    let mock = Mock::sample();
    let page = run(mock.list_scenario_recommendations("scn1")).expect("recommendation page");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].id, "rec1");
    let found = run(mock.get_recommendation("rec2")).expect("recommendation read");
    assert_eq!(
        found.map(|rec| rec.scenario_id),
        Some("scn-other".to_owned())
    );
    assert_eq!(run(mock.get_recommendation("gone")).expect("missing read"), None);
}

#[test]
fn empty_pages_have_no_rows() {
    let specs = SpecPage {
        items: Vec::new(),
        access: Access::none(),
    };
    let scenarios = ScenarioPage {
        items: Vec::new(),
        access: Access::none(),
    };
    assert!(spec_rows(&specs).is_empty());
    assert!(scenario_rows(&scenarios).is_empty());
    assert_eq!(pick_spec(&specs, "x"), Pick::Missing("x".to_owned()));
    assert_eq!(pick_scenario(&scenarios, "x"), Pick::Missing("x".to_owned()));
}

#[test]
fn qty_formats_milli_units() {
    assert_eq!(qty(10_000), "10.000");
    assert_eq!(qty(0), "0.000");
    assert_eq!(qty(5), "0.005");
    assert_eq!(qty(-500), "-0.500");
    assert_eq!(qty(1_234_567_890), "1,234,567.890");
}

#[test]
fn error_lines_and_retry_flags() {
    assert!(error_line(&ManufacturingError::Unauthorized).contains("Sign-in required"));
    assert!(retryable(&ManufacturingError::Unauthorized));
    assert_eq!(
        error_line(&ManufacturingError::NotFound),
        "That record was not found."
    );
    assert!(!retryable(&ManufacturingError::NotFound));
    assert_eq!(
        error_line(&ManufacturingError::Unavailable("down".to_owned())),
        "down"
    );
    assert!(retryable(&ManufacturingError::Unavailable("down".to_owned())));
    assert!(!retryable(&ManufacturingError::Invalid("bad".to_owned())));
    assert!(error_line(&ManufacturingError::Forbidden).contains("permission"));
    assert!(!error_line(&ManufacturingError::Forbidden).contains("Sign-in required"));
    assert!(retryable(&ManufacturingError::Forbidden));
}

#[test]
fn mock_failure_surfaces_error() {
    let mut mock = Mock::sample();
    mock.fail = Some(ManufacturingError::Unavailable("down".to_owned()));
    let err = run(mock.list_specs()).expect_err("page must fail");
    assert_eq!(err, ManufacturingError::Unavailable("down".to_owned()));
}

fn ctx() -> Context {
    Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context")
}

fn http(transport: Rec) -> HttpManufacturingPort<Rec> {
    HttpManufacturingPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            (
                "x-erpx-context-company".to_owned(),
                "stale".to_owned(),
            ),
        ],
        transport,
    )
    .with_context(ctx())
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

#[test]
fn http_list_specs_request_shape() {
    let rec = Rec::new(
        200,
        r#"{"data":{"specifications":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_specs()).expect("page");
    assert!(page.items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/manufacturing/specifications"
    );
    assert_eq!(header(&calls[0].2, "host"), Some("acme.jesadakorn.com"));
    assert_eq!(header(&calls[0].2, "accept"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-assignment"),
        Some("asg1")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-revision"), Some("7"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-assignment-version"),
        Some("3")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), Some("bkk"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-department"), None);
}

#[test]
fn http_list_specs_parse_page() {
    let rec = Rec::new(
        200,
        r#"{"data":{"specifications":[{"id":"spec1","name":"Widget A","mode":"make","output_product_id":"prod1","batch_quantity_milli":10000,"expected_yield_bps":9500,"status":"approved","version":3,"lines":[{"id":"l1"},{"id":"l2"}],"operations":[{"id":"o1"}]}]},"context":{}}"#,
    );
    let port = http(rec);
    let page = run(port.list_specs()).expect("page");
    assert_eq!(page.items.len(), 1);
    let spec = &page.items[0];
    assert_eq!(spec.id, "spec1");
    assert_eq!(spec.name, "Widget A");
    assert_eq!(spec.mode, "make");
    assert_eq!(spec.output_product_id, "prod1");
    assert_eq!(spec.batch_quantity_milli, 10_000);
    assert_eq!(spec.expected_yield_bps, 9_500);
    assert_eq!(spec.state, "approved");
    assert_eq!(spec.version, 3);
    assert_eq!(spec.line_count, 2);
    assert_eq!(spec.operation_count, 1);
}

#[test]
fn http_list_scenarios_parse_page() {
    let rec = Rec::new(
        200,
        r#"{"data":{"scenarios":[{"id":"scn1","specification_id":"spec1","specification_version":3,"demand_quantity_milli":25000,"due_date":"2026-09-01","capacity_minutes":480,"status":"calculated","version":2,"shortages":[{"id":"s1"}]}],"recommendations":[],"resources":[],"calendar":[],"allocations":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_scenarios()).expect("page");
    assert_eq!(page.items.len(), 1);
    let scenario = &page.items[0];
    assert_eq!(scenario.id, "scn1");
    assert_eq!(scenario.specification_id, "spec1");
    assert_eq!(scenario.specification_version, 3);
    assert_eq!(scenario.demand_quantity_milli, 25_000);
    assert_eq!(scenario.due_date, "2026-09-01");
    assert_eq!(scenario.capacity_minutes, 480);
    assert_eq!(scenario.state, "calculated");
    assert_eq!(scenario.version, 2);
    assert_eq!(scenario.shortage_count, 1);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/planning/workspace"
    );
}

#[test]
fn http_get_spec_reads_record_by_id() {
    let rec = Rec::new(
        200,
        r#"{"data":{"specifications":[{"id":"spec2","name":"Widget B","mode":"make","output_product_id":"prod2","batch_quantity_milli":2500,"expected_yield_bps":9000,"status":"draft","version":1,"lines":[],"operations":[]}]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let found = run(port.get_spec("spec2")).expect("spec record");
    let spec = found.expect("picked spec must be present");
    assert_eq!(spec.id, "spec2");
    assert_eq!(spec.name, "Widget B");
    assert_eq!(spec.output_product_id, "prod2");
    assert_eq!(spec.batch_quantity_milli, 2_500);
    assert_eq!(spec.state, "draft");
    assert_eq!(spec.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/manufacturing/specifications?specification=spec2"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_get_scenario_reads_record_by_id() {
    let rec = Rec::new(
        200,
        r#"{"data":{"scenarios":[{"id":"scn1","specification_id":"spec1","specification_version":3,"demand_quantity_milli":25000,"due_date":"2026-09-01","capacity_minutes":480,"status":"calculated","version":2,"shortages":[{"id":"s1"}]}],"recommendations":[],"resources":[],"calendar":[],"allocations":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let found = run(port.get_scenario("scn1")).expect("scenario record");
    let scenario = found.expect("picked scenario must be present");
    assert_eq!(scenario.id, "scn1");
    assert_eq!(scenario.specification_id, "spec1");
    assert_eq!(scenario.specification_version, 3);
    assert_eq!(scenario.demand_quantity_milli, 25_000);
    assert_eq!(scenario.due_date, "2026-09-01");
    assert_eq!(scenario.capacity_minutes, 480);
    assert_eq!(scenario.state, "calculated");
    assert_eq!(scenario.shortage_count, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/planning/workspace?scenario=scn1"
    );
}

#[test]
fn http_get_recommendation_reads_record_by_id() {
    let rec = Rec::new(
        200,
        r#"{"data":{"scenarios":[],"recommendations":[{"id":"rec1","scenario_id":"scn1","scenario_version":2,"recommended_quantity_milli":25000,"required_minutes":300,"feasible_date":"2026-08-20","status":"proposed","version":1}],"resources":[],"calendar":[],"allocations":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let found = run(port.get_recommendation("rec1")).expect("recommendation record");
    let recommendation = found.expect("picked recommendation must be present");
    assert_eq!(recommendation.id, "rec1");
    assert_eq!(recommendation.scenario_id, "scn1");
    assert_eq!(recommendation.scenario_version, 2);
    assert_eq!(recommendation.recommended_quantity_milli, 25_000);
    assert_eq!(recommendation.required_minutes, 300);
    assert_eq!(recommendation.feasible_date, "2026-08-20");
    assert_eq!(recommendation.state, "proposed");
    assert_eq!(recommendation.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/planning/workspace?recommendation=rec1"
    );
}

#[test]
fn http_list_scenario_recommendations_reads_by_scenario() {
    let rec = Rec::new(
        200,
        r#"{"data":{"scenarios":[{"id":"scn1","specification_id":"spec1","specification_version":3,"demand_quantity_milli":25000,"due_date":"2026-09-01","capacity_minutes":480,"status":"calculated","version":2,"shortages":[]}],"recommendations":[{"id":"rec1","scenario_id":"scn1","scenario_version":2,"recommended_quantity_milli":25000,"required_minutes":300,"feasible_date":"2026-08-20","status":"proposed","version":1}],"resources":[],"calendar":[],"allocations":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_scenario_recommendations("scn1")).expect("recommendation page");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].id, "rec1");
    assert_eq!(page.items[0].scenario_id, "scn1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/planning/workspace?scenario=scn1"
    );
}

#[test]
fn http_record_reads_escape_selector_ids() {
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    );
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_spec("spec/1")).expect("escaped spec read"),
        None
    );
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/manufacturing/specifications?specification=spec%2F1"
    );
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    );
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_recommendation("rec/1")).expect("escaped recommendation read"),
        None
    );
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/planning/workspace?recommendation=rec%2F1"
    );
}

#[test]
fn http_get_records_missing_id_is_none() {
    let not_found = || {
        http(Rec::new(
            404,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
        ))
    };
    assert_eq!(
        run(not_found().get_spec("gone")).expect("missing spec"),
        None
    );
    assert_eq!(
        run(not_found().get_scenario("gone")).expect("missing scenario"),
        None
    );
    assert_eq!(
        run(not_found().get_recommendation("gone")).expect("missing recommendation"),
        None
    );
    let err = run(not_found().list_scenario_recommendations("gone"))
        .expect_err("missing scenario recommendations must fail");
    assert_eq!(err, ManufacturingError::NotFound);
}

#[test]
fn http_get_records_transport_failure_is_error() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_spec("spec1")).expect_err("spec transport must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_scenario("scn1")).expect_err("scenario transport must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_recommendation("rec1")).expect_err("recommendation transport must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_scenario_recommendations("scn1"))
        .expect_err("scenario recommendations transport must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"UNAVAILABLE","message":"Reload the current BOM."}}"#,
    ));
    let err = run(port.get_spec("spec1")).expect_err("spec 503 must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("Reload the current BOM.".to_owned())
    );
}

#[test]
fn http_unauthorized_and_forbidden_map_distinctly() {
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.list_specs()).expect_err("must be unauthorized");
    assert_eq!(err, ManufacturingError::Unauthorized);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.list_scenarios()).expect_err("must be forbidden");
    assert_eq!(err, ManufacturingError::Forbidden);
}

#[test]
fn http_not_found_list_maps_to_error() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    let err = run(port.list_specs()).expect_err("list 404 must fail");
    assert_eq!(err, ManufacturingError::NotFound);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    let err = run(port.list_scenarios()).expect_err("list 404 must fail");
    assert_eq!(err, ManufacturingError::NotFound);
}

#[test]
fn http_unavailable_on_transport_and_server_errors() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_scenarios()).expect_err("must be unavailable");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"MANUFACTURING_BOM_SOURCE_INVALID","message":"Reload the current BOM."}}"#,
    ));
    let err = run(port.list_specs()).expect_err("must be unavailable");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("Reload the current BOM.".to_owned())
    );
}

#[test]
fn http_validation_errors_stay_local() {
    let rec = Rec::new(200, "{}");
    let port = HttpManufacturingPort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    let err = run(port.list_specs()).expect_err("empty slug must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("holding slug is required".to_owned())
    );
    let err = run(port.get_spec("spec1")).expect_err("empty slug must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("holding slug is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = http(Rec::new(200, "{}"));
    let err = run(port.get_spec("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("specification id is required".to_owned())
    );
    let err = run(port.get_scenario("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("planning scenario id is required".to_owned())
    );
    let err = run(port.get_recommendation("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("recommendation id is required".to_owned())
    );
    let err = run(port.list_scenario_recommendations("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("planning scenario id is required".to_owned())
    );
}

#[test]
fn http_missing_collection_is_unavailable() {
    let port = http(Rec::new(200, r#"{"data":{},"context":{}}"#));
    let err = run(port.list_specs()).expect_err("missing specifications must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("missing specifications list".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"specifications":{}},"context":{}}"#,
    ));
    let err = run(port.list_specs()).expect_err("non-array specifications must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("missing specifications list".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"recommendations":[],"resources":[],"calendar":[],"allocations":[]},"context":{}}"#,
    ));
    let err = run(port.list_scenarios()).expect_err("missing scenarios must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("missing scenarios list".to_owned())
    );
    let port = http(Rec::new(200, r#"{"data":{},"context":{}}"#));
    let err = run(port.get_spec("spec1")).expect_err("derived spec must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("missing specifications list".to_owned())
    );
}

#[test]
fn http_malformed_rows_are_unavailable() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"specifications":[{"id":"spec1","name":"Widget A","mode":"make","output_product_id":"prod1","batch_quantity_milli":10000,"expected_yield_bps":9500,"status":"approved","version":3,"operations":[]}]},"context":{}}"#,
    ));
    let err = run(port.list_specs()).expect_err("spec without lines must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("malformed specification row".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"specifications":[{"name":"Widget A","mode":"make","output_product_id":"prod1","batch_quantity_milli":10000,"expected_yield_bps":9500,"status":"approved","version":3,"lines":[],"operations":[]}]},"context":{}}"#,
    ));
    let err = run(port.get_spec("spec1")).expect_err("derived spec without id must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("malformed specification row".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"specifications":[{"id":"spec1","name":"Widget A","mode":"make","output_product_id":"prod1","batch_quantity_milli":"10000","expected_yield_bps":9500,"status":"approved","version":3,"lines":[],"operations":[]}]},"context":{}}"#,
    ));
    let err = run(port.list_specs()).expect_err("string quantity must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("malformed specification row".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"scenarios":[{"id":"scn1","specification_id":"spec1","specification_version":3,"demand_quantity_milli":25000,"due_date":"2026-09-01","capacity_minutes":480,"status":"calculated","version":2}]},"context":{}}"#,
    ));
    let err = run(port.list_scenarios()).expect_err("scenario without shortages must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("malformed scenario row".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"scenarios":[{"id":"scn1","specification_id":"spec1","specification_version":3,"demand_quantity_milli":25000,"capacity_minutes":480,"status":"calculated","version":2,"shortages":[]}]},"context":{}}"#,
    ));
    let err = run(port.get_scenario("scn1")).expect_err("derived scenario without due date must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("malformed scenario row".to_owned())
    );
}

#[test]
fn http_get_records_denied_is_error_not_none() {
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.get_spec("spec1")).expect_err("denied spec read must fail");
    assert_eq!(err, ManufacturingError::Unauthorized);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.get_scenario("scn1")).expect_err("denied scenario read must fail");
    assert_eq!(err, ManufacturingError::Forbidden);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.get_recommendation("rec1")).expect_err("denied recommendation read must fail");
    assert_eq!(err, ManufacturingError::Forbidden);
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.list_scenario_recommendations("scn1"))
        .expect_err("denied scenario recommendations must fail");
    assert_eq!(err, ManufacturingError::Unauthorized);
}

#[test]
fn http_record_reads_reject_mismatched_or_wrong_count_records() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"specifications":[{"id":"spec9","name":"Widget B","mode":"make","output_product_id":"prod2","batch_quantity_milli":2500,"expected_yield_bps":9000,"status":"draft","version":1,"lines":[],"operations":[]}]},"context":{}}"#,
    ));
    let err = run(port.get_spec("spec2")).expect_err("mismatched spec must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("specification id mismatch".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"specifications":[]},"context":{}}"#,
    ));
    let err = run(port.get_spec("spec2")).expect_err("empty spec record must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("malformed specification record".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"scenarios":[{"id":"scn9","specification_id":"spec1","specification_version":3,"demand_quantity_milli":25000,"due_date":"2026-09-01","capacity_minutes":480,"status":"calculated","version":2,"shortages":[]}]},"context":{}}"#,
    ));
    let err = run(port.get_scenario("scn1")).expect_err("mismatched scenario must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("planning scenario id mismatch".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"recommendations":[{"id":"rec9","scenario_id":"scn1","scenario_version":2,"recommended_quantity_milli":25000,"required_minutes":300,"feasible_date":"2026-08-20","status":"proposed","version":1},{"id":"rec1","scenario_id":"scn1","scenario_version":2,"recommended_quantity_milli":25000,"required_minutes":300,"feasible_date":"2026-08-20","status":"proposed","version":1}]},"context":{}}"#,
    ));
    let err = run(port.get_recommendation("rec1")).expect_err("two recommendations must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("malformed recommendation record".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"recommendations":[{"id":"rec1","scenario_id":"scn-other","scenario_version":2,"recommended_quantity_milli":25000,"required_minutes":300,"feasible_date":"2026-08-20","status":"proposed","version":1}]},"context":{}}"#,
    ));
    let err = run(port.list_scenario_recommendations("scn1"))
        .expect_err("foreign scenario recommendation must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("recommendation scenario mismatch".to_owned())
    );
}

#[test]
fn http_list_order_events_rejects_foreign_order_rows() {
    let port = http(Rec::new(
        200,
        r#"{"data":[{"id":"e1","order_id":"ord1","version":1,"action":"create","actor_id":"u1","reason":"planned","status":"planned","created_at":10}],"context":{}}"#,
    ));
    let page = run(port.list_order_events("ord1")).expect("matching order events");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].order_id, "ord1");
    let port = http(Rec::new(
        200,
        r#"{"data":[{"id":"e1","order_id":"ord2","version":1,"action":"create","actor_id":"u1","reason":"planned","status":"planned","created_at":10}],"context":{}}"#,
    ));
    let err = run(port.list_order_events("ord1")).expect_err("foreign order event must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("production event order mismatch".to_owned())
    );
}

#[test]
fn draft_spec_validates_and_builds_command() {
    let good = draft_spec(
        "Widget A", "bom", "prod1", "12.5", "9500", "prod2", "2.25", "", "", "", "", "",
    )
    .expect("valid spec draft");
    assert_eq!(good.name, "Widget A");
    assert_eq!(good.mode, "bom");
    assert_eq!(good.output_product_id, "prod1");
    assert_eq!(good.batch_quantity, "12.5");
    assert_eq!(good.expected_yield_bps, 9500);
    assert_eq!(good.lines.len(), 1);
    assert_eq!(good.lines[0].product_id, "prod2");
    assert_eq!(good.lines[0].quantity, "2.25");
    assert_eq!(good.lines[0].substitution_group, None);
    assert!(good.operations.is_empty());
    let with_op = draft_spec(
        "Widget A", "formula", "prod1", "10", "10000", "prod2", "1", "alt", "res1", "Mix",
        "15", "30",
    )
    .expect("valid spec draft with operation");
    assert_eq!(with_op.operations.len(), 1);
    assert_eq!(with_op.operations[0].resource_id, "res1");
    assert_eq!(with_op.operations[0].setup_minutes, 15);
    assert_eq!(with_op.operations[0].run_minutes_per_batch, 30);
    assert_eq!(with_op.lines[0].substitution_group.as_deref(), Some("alt"));
    let cases: Vec<[&str; 12]> = vec![
        ["A", "bom", "prod1", "10", "9500", "prod2", "1", "", "", "", "", ""],
        ["Widget", "other", "prod1", "10", "9500", "prod2", "1", "", "", "", "", ""],
        ["Widget", "bom", "", "10", "9500", "prod2", "1", "", "", "", "", ""],
        ["Widget", "bom", "prod1", "0", "9500", "prod2", "1", "", "", "", "", ""],
        ["Widget", "bom", "prod1", "10.0001", "9500", "prod2", "1", "", "", "", "", ""],
        ["Widget", "bom", "prod1", "10", "0", "prod2", "1", "", "", "", "", ""],
        ["Widget", "bom", "prod1", "10", "20001", "prod2", "1", "", "", "", "", ""],
        ["Widget", "bom", "prod1", "10", "9500", "prod1", "1", "", "", "", "", ""],
        ["Widget", "bom", "prod1", "10", "9500", "prod2", "x", "", "", "", "", ""],
        ["Widget", "bom", "prod1", "10", "9500", "prod2", "1", "", "res1", "", "", ""],
        ["Widget", "bom", "prod1", "10", "9500", "prod2", "1", "", "res1", "Mix", "-1", "30"],
        ["Widget", "bom", "prod1", "10", "9500", "prod2", "1", "", "res1", "Mix", "0", "0"],
    ];
    for case in cases {
        assert!(
            draft_spec(
                case[0], case[1], case[2], case[3], case[4], case[5], case[6], case[7], case[8],
                case[9], case[10], case[11],
            )
            .is_err(),
            "draft must fail for {case:?}"
        );
    }
}

#[test]
fn draft_calculate_validates_dates_quantities_and_capacity() {
    let good = draft_calculate("wh1", "spec1", 3, "25.5", "2026-09-01", "2026-08-01", "480")
        .expect("valid calculate draft");
    assert_eq!(good.warehouse_id, "wh1");
    assert_eq!(good.specification_id, "spec1");
    assert_eq!(good.specification_version, 3);
    assert_eq!(good.demand_quantity, "25.5");
    assert_eq!(good.due_date, "2026-09-01");
    assert_eq!(good.start_date.as_deref(), Some("2026-08-01"));
    assert_eq!(good.capacity_minutes, 480);
    let minimal = draft_calculate("wh1", "spec1", 1, "1", "2024-02-29", "", "")
        .expect("leap day and empty optionals must pass");
    assert_eq!(minimal.capacity_minutes, 0);
    assert_eq!(minimal.start_date, None);
    assert!(date_ok("2024-02-29"));
    assert!(!date_ok("2026-02-29"));
    assert!(!date_ok("2026-13-01"));
    assert!(!date_ok("01-09-2026"));
    assert!(qty_text_ok("0.001"));
    assert!(!qty_text_ok("0"));
    assert!(!qty_text_ok("1.0001"));
    assert!(!qty_text_ok("-1"));
    assert!(reason_ok("ok reason"));
    assert!(!reason_ok("ab"));
    let bad: Vec<(&str, &str, i64, &str, &str, &str, &str)> = vec![
        ("", "spec1", 3, "10", "2026-09-01", "", ""),
        ("wh1", "", 3, "10", "2026-09-01", "", ""),
        ("wh1", "spec1", 0, "10", "2026-09-01", "", ""),
        ("wh1", "spec1", 3, "0", "2026-09-01", "", ""),
        ("wh1", "spec1", 3, "10", "2026-02-30", "", ""),
        ("wh1", "spec1", 3, "10", "2026-09-01", "2026-09-02", ""),
        ("wh1", "spec1", 3, "10", "2026-09-01", "", "-5"),
        ("wh1", "spec1", 3, "10", "2026-09-01", "", "x"),
    ];
    for case in bad {
        assert!(
            draft_calculate(
                case.0, case.1, case.2, case.3, case.4, case.5, case.6,
            )
            .is_err(),
            "calculate draft must fail for {case:?}"
        );
    }
}

#[test]
fn qty_text_rejects_trailing_dot_quantities() {
    assert!(!qty_text_ok("12."));
    assert!(!qty_text_ok("1."));
    assert!(!qty_text_ok("0."));
    assert!(!qty_text_ok(".5"));
    assert!(qty_text_ok("12"));
    assert!(qty_text_ok("12.5"));
    assert!(qty_text_ok("12.500"));
    assert!(draft_spec(
        "Widget A", "bom", "prod1", "12.", "9500", "prod2", "2.25", "", "", "", "", "",
    )
    .is_err());
    assert!(draft_spec(
        "Widget A", "bom", "prod1", "12.5", "9500", "prod2", "2.", "", "", "", "", "",
    )
    .is_err());
    assert!(
        draft_calculate("wh1", "spec1", 3, "25.", "2026-09-01", "", "").is_err()
    );
}

#[test]
fn state_gating_helpers_match_server_transitions() {
    assert_eq!(review_actions("draft"), vec!["approve", "reject"]);
    assert_eq!(review_actions("approved"), vec!["retire"]);
    assert!(review_actions("rejected").is_empty());
    assert!(review_actions("retired").is_empty());
    assert_eq!(rec_review_actions("proposed"), vec!["approve", "reject"]);
    assert!(rec_review_actions("approved").is_empty());
    assert!(can_cancel("calculated"));
    assert!(!can_cancel("cancelled"));
    assert!(can_cancel_order("planned"));
    assert!(can_cancel_order("reserved"));
    assert!(!can_cancel_order("in_production"));
    assert!(can_scrap_order("qc_failed"));
    assert!(!can_scrap_order("planned"));
    let page = SpecPage {
        items: vec![
            Spec {
                id: "s1".to_owned(),
                name: "A".to_owned(),
                mode: "bom".to_owned(),
                output_product_id: "p1".to_owned(),
                batch_quantity_milli: 1000,
                expected_yield_bps: 9000,
                state: "approved".to_owned(),
                version: 2,
                line_count: 1,
                operation_count: 0,
            },
            Spec {
                id: "s2".to_owned(),
                name: "B".to_owned(),
                mode: "bom".to_owned(),
                output_product_id: "p2".to_owned(),
                batch_quantity_milli: 1000,
                expected_yield_bps: 9000,
                state: "draft".to_owned(),
                version: 1,
                line_count: 1,
                operation_count: 0,
            },
        ],
        access: Access::none(),
    };
    let approved = approved_specs(&page);
    assert_eq!(approved.len(), 1);
    assert_eq!(approved[0].id, "s1");
}

#[test]
fn totals_and_order_event_helpers_use_loaded_rows() {
    let page = ScenarioPage {
        items: vec![
            Scenario {
                id: "s1".to_owned(),
                specification_id: "spec1".to_owned(),
                specification_version: 1,
                demand_quantity_milli: 10_000,
                due_date: "2026-09-01".to_owned(),
                capacity_minutes: 60,
                state: "calculated".to_owned(),
                version: 1,
                shortage_count: 2,
            },
            Scenario {
                id: "s2".to_owned(),
                specification_id: "spec1".to_owned(),
                specification_version: 1,
                demand_quantity_milli: 2500,
                due_date: "2026-09-02".to_owned(),
                capacity_minutes: 60,
                state: "calculated".to_owned(),
                version: 1,
                shortage_count: 1,
            },
        ],
        access: Access::none(),
    };
    assert_eq!(scenario_totals(&page), (12_500, 3));
    let recs = RecommendationPage {
        items: vec![
            Recommendation {
                id: "r1".to_owned(),
                scenario_id: "s1".to_owned(),
                scenario_version: 1,
                recommended_quantity_milli: 1000,
                required_minutes: 10,
                feasible_date: "2026-08-01".to_owned(),
                state: "proposed".to_owned(),
                version: 1,
            },
            Recommendation {
                id: "r2".to_owned(),
                scenario_id: "s1".to_owned(),
                scenario_version: 1,
                recommended_quantity_milli: 1000,
                required_minutes: 10,
                feasible_date: "2026-08-01".to_owned(),
                state: "approved".to_owned(),
                version: 2,
            },
        ],
        access: Access::none(),
    };
    assert_eq!(proposed_count(&recs), 1);
    let events = OrderEventPage {
        items: vec![
            OrderEvent {
                id: "e2".to_owned(),
                order_id: "o1".to_owned(),
                version: 2,
                action: "reserve".to_owned(),
                actor_id: "u1".to_owned(),
                reason: "ready".to_owned(),
                status: "reserved".to_owned(),
                created_at: 20,
            },
            OrderEvent {
                id: "e1".to_owned(),
                order_id: "o1".to_owned(),
                version: 1,
                action: "create".to_owned(),
                actor_id: "u1".to_owned(),
                reason: "planned".to_owned(),
                status: "planned".to_owned(),
                created_at: 10,
            },
        ],
        access: Access::none(),
    };
    let current = order_current(&events).expect("current event");
    assert_eq!(current.id, "e2");
    assert_eq!(current.status, "reserved");
    let rows = order_event_rows(&events);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].id, "e1");
    assert_eq!(rows[1].id, "e2");
}

#[test]
fn http_create_and_calculate_post_real_commands() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"spec9","status":"draft","version":1},"context":{}}"#,
    );
    let port = http(rec.clone());
    let draft = CreateSpec {
        name: "Widget A".to_owned(),
        mode: "bom".to_owned(),
        output_product_id: "prod1".to_owned(),
        batch_quantity: "12.5".to_owned(),
        expected_yield_bps: 9500,
        lines: vec![SpecLine {
            product_id: "prod2".to_owned(),
            quantity: "2.25".to_owned(),
            substitution_group: Some("alt".to_owned()),
        }],
        operations: vec![SpecOp {
            resource_id: "res1".to_owned(),
            name: "Mix".to_owned(),
            setup_minutes: 15,
            run_minutes_per_batch: 30,
        }],
    };
    let done = run(port.create_spec(&draft, "key-create-0001")).expect("create spec");
    assert_eq!(done.id, "spec9");
    assert_eq!(done.status, "draft");
    assert_eq!(done.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""outputProductId":"prod1""#));
    assert!(calls[0].0.contains(r#""substitutionGroup":"alt""#));
    assert!(calls[0].0.contains(r#""runMinutesPerBatch":30"#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/manufacturing/specifications"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("key-create-0001")
    );
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"scn9","recommendationId":"rec9","status":"calculated","version":1,"feasibleDate":"2026-08-20","requiredMinutes":300,"shortages":[{"id":"x1"}]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let calc = CalculateScenario {
        warehouse_id: "wh1".to_owned(),
        specification_id: "spec1".to_owned(),
        specification_version: 3,
        demand_quantity: "25.5".to_owned(),
        due_date: "2026-09-01".to_owned(),
        start_date: Some("2026-08-01".to_owned()),
        capacity_minutes: 480,
    };
    let done = run(port.calculate_scenario(&calc, "key-calc-00001")).expect("calculate");
    assert_eq!(done.id, "scn9");
    assert_eq!(done.recommendation_id, "rec9");
    assert_eq!(done.shortage_count, 1);
    assert_eq!(done.required_minutes, 300);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/planning/scenarios"
    );
    assert!(calls[0].0.contains(r#""specificationVersion":3"#));
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-calc-00001"));
}

#[test]
fn http_review_cancel_and_scrap_bind_receipts() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"rec1","status":"approved","version":2,"orderId":"ord1"},"context":{}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.review_recommendation("rec1", "approve", 1, "checked plan", "key-rec-000001"))
        .expect("review recommendation");
    assert_eq!(done.status, "approved");
    assert_eq!(done.order_id.as_deref(), Some("ord1"));
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/planning/recommendations/rec1"
    );
    assert!(calls[0].0.contains(r#""expectedVersion":1"#));
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ord1","status":"cancelled","version":3,"journalId":null},"context":{}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.cancel_order("ord1", 2, "plan changed", "key-ord-000001"))
        .expect("cancel order");
    assert_eq!(done.version, 3);
    assert_eq!(done.journal_id, None);
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/manufacturing/orders/ord1/cancel"
    );
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ord1","status":"cancelled","version":4,"journalId":"jr1"},"context":{}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.scrap_order("ord1", 3, "qc failed batch", "key-ord-000002"))
        .expect("scrap order");
    assert_eq!(done.journal_id.as_deref(), Some("jr1"));
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/manufacturing/orders/ord1/scrap"
    );
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ord1","status":"cancelled","version":9,"journalId":null},"context":{}}"#,
    );
    let port = http(rec);
    let err = run(port.cancel_order("ord1", 2, "plan changed", "key-ord-000003"))
        .expect_err("version mismatch must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable(
            "work order command result does not match the submitted change".to_owned()
        )
    );
}

#[test]
fn http_command_validation_stays_local() {
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let err = run(port.review_spec("spec1", "approve", 1, "ok", "key-valid-0001"))
        .expect_err("short reason must fail locally");
    assert!(matches!(err, ManufacturingError::Invalid(_)));
    let err = run(port.review_spec("spec1", "publish", 1, "good reason", "key-valid-0001"))
        .expect_err("bad action must fail locally");
    assert!(matches!(err, ManufacturingError::Invalid(_)));
    let err = run(port.review_spec("spec1", "approve", 0, "good reason", "key-valid-0001"))
        .expect_err("zero version must fail locally");
    assert!(matches!(err, ManufacturingError::Invalid(_)));
    let err = run(port.review_spec("spec1", "approve", 1, "good reason", "bad key!"))
        .expect_err("bad idempotency key must fail locally");
    assert!(matches!(err, ManufacturingError::Invalid(_)));
    let err = run(port.cancel_scenario("scn1", 1, "ab", "key-valid-0001"))
        .expect_err("short cancel reason must fail locally");
    assert!(matches!(err, ManufacturingError::Invalid(_)));
    let err = run(port.scrap_order("ord1", 1, "good reason", ""))
        .expect_err("empty idempotency key must fail locally");
    assert!(matches!(err, ManufacturingError::Invalid(_)));
    assert!(rec.calls().is_empty());
}

#[test]
fn css_uses_horizon_pulse_tokens_and_reduced_motion() {
    let css = include_str!("../src/manufacturing.css");
    assert!(css.contains("var(--ui-brand"));
    assert!(css.contains("var(--ui-card"));
    assert!(css.contains("var(--ui-line"));
    assert!(css.contains("var(--ui-muted"));
    assert!(css.contains("var(--ui-ink-strong"));
    assert!(css.contains("var(--ui-control-height"));
    assert!(css.contains("prefers-reduced-motion"));
    assert!(css.contains(":focus-visible"));
    assert!(!css.contains(".mfg-tile{cursor:pointer"));
    assert!(css.contains("button.mfg-row{cursor:pointer}"));
    assert!(css.contains("div.mfg-row{cursor:default}"));
    assert!(css.contains("var(--ui-radius-lg,12px)"));
    assert!(css.contains("var(--ui-radius-md,8px)"));
    assert!(css.contains("var(--ui-scrim,rgba(23,32,43,.45))"));
    assert!(css.contains("var(--ui-shadow-drawer,-8px 0 24px rgba(23,32,43,.25))"));
    assert!(!css.contains("border-radius:12px;"));
    assert!(!css.contains("border-radius:8px;"));
    assert!(!css.contains("background:rgba(23,32,43,.45);z-index:40"));
    assert!(!css.contains("box-shadow:-8px 0 24px rgba(23,32,43,.25);"));
}

#[test]
fn drawer_markup_is_modal_and_keyboard_operable() {
    let src = include_str!("../src/screens.rs");
    assert_eq!(src.matches("role: \"dialog\"").count(), 2);
    assert_eq!(src.matches("aria_modal: \"true\"").count(), 2);
    assert_eq!(src.matches("Key::Named(NamedKey::Escape)").count(), 4);
    assert_eq!(src.matches("class: \"mfg-scrim\"").count(), 2);
    assert!(src.contains("aria_label: \"Close new specification\""));
    assert!(src.contains("aria_label: \"Close new planning scenario\""));
    assert!(!src.contains("aria_hidden: \"true\""));
}

#[test]
fn http_without_context_sends_no_company_or_branch_headers() {
    let rec = Rec::new(200, r#"{"data":{"specifications":[]},"context":{}}"#);
    let port = HttpManufacturingPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
            ("x-erpx-workspace-branch".to_owned(), "staleb".to_owned()),
            ("x-erpx-workspace-department".to_owned(), "staled".to_owned()),
        ],
        rec.clone(),
    );
    let page = run(port.list_specs()).expect("page without context");
    assert!(page.items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "host"), Some("acme.jesadakorn.com"));
    assert_eq!(header(&calls[0].2, "accept"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-assignment"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-revision"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-context-assignment-version"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), None);
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-department"), None);
    let rec = Rec::new(200, r#"{"data":{"specifications":[]},"context":{}}"#);
    let port = HttpManufacturingPort::new("", "acme", vec![], rec.clone());
    let page = run(port.list_specs()).expect("relative page without context");
    assert!(page.items.is_empty());
    assert_eq!(
        rec.calls()[0].1,
        "/api/v1/holdings/acme/manufacturing/specifications"
    );
}

#[test]
fn http_context_sends_branch_and_department() {
    let rec = Rec::new(200, r#"{"data":{"specifications":[]},"context":{}}"#);
    let context = Context::new(
        "co9",
        "asg9",
        11,
        5,
        Some("hnl".to_owned()),
        Some("plant-1".to_owned()),
    )
    .expect("full context");
    let port = HttpManufacturingPort::new("http://127.0.0.1:4100", "acme", vec![], rec.clone())
        .with_context(context);
    let page = run(port.list_specs()).expect("page with full context");
    assert!(page.items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co9"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-assignment"), Some("asg9"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-revision"), Some("11"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-assignment-version"),
        Some("5")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), Some("hnl"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-workspace-department"),
        Some("plant-1")
    );
}

#[test]
fn http_contexts_do_not_leak_between_ports() {
    let empty = r#"{"data":{"specifications":[]},"context":{}}"#;
    let rec_a = Rec::new(200, empty);
    let rec_b = Rec::new(200, empty);
    let port_a = HttpManufacturingPort::new("http://127.0.0.1:4100", "acme", vec![], rec_a.clone())
        .with_context(
            Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), Some("ops".to_owned()))
                .expect("context a"),
        );
    let port_b = HttpManufacturingPort::new("http://127.0.0.1:4100", "acme", vec![], rec_b.clone())
        .with_context(
            Context::new("co2", "asg2", 8, 4, Some("sin".to_owned()), Some("fin".to_owned()))
                .expect("context b"),
        );
    assert!(run(port_a.list_specs()).expect("page a").items.is_empty());
    assert!(run(port_b.list_specs()).expect("page b").items.is_empty());
    let head_a = &rec_a.calls()[0].2;
    let head_b = &rec_b.calls()[0].2;
    assert_eq!(header(head_a, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(head_a, "x-erpx-workspace-branch"), Some("bkk"));
    assert_eq!(header(head_a, "x-erpx-workspace-department"), Some("ops"));
    assert_eq!(header(head_b, "x-erpx-context-company"), Some("co2"));
    assert_eq!(header(head_b, "x-erpx-workspace-branch"), Some("sin"));
    assert_eq!(header(head_b, "x-erpx-workspace-department"), Some("fin"));
    assert_eq!(rec_a.calls()[0].1, rec_b.calls()[0].1);
}

#[test]
fn http_reserve_and_issue_post_real_commands() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ord1","status":"reserved","version":2,"journalId":null},"context":{}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.reserve_order(
        "ord1",
        1,
        1_900_000_000_000,
        "hold materials",
        None,
        "key-reserve-001",
    ))
    .expect("reserve order");
    assert_eq!(done.status, "reserved");
    assert_eq!(done.version, 2);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production"
    );
    assert!(calls[0].0.contains(r#""entity":"order""#));
    assert!(calls[0].0.contains(r#""action":"reserve""#));
    assert!(calls[0].0.contains(r#""expiresAt":1900000000000"#));
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-reserve-001"));
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ord1","status":"in_progress","version":3,"journalId":"jr-issue"},"context":{}}"#,
    );
    let port = http(rec.clone());
    let allocations = vec![MaterialAllocation {
        product_id: "prod1".to_owned(),
        lot_id: "lot1".to_owned(),
        quantity: "2.5".to_owned(),
        balance_version: 4,
    }];
    let done = run(port.issue_order(
        "ord1",
        2,
        "issue materials",
        Some("2026-12-18"),
        &allocations,
        "key-issue-00001",
    ))
    .expect("issue order");
    assert_eq!(done.status, "in_progress");
    assert_eq!(done.journal_id.as_deref(), Some("jr-issue"));
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/manufacturing/orders/ord1/issue"
    );
    assert!(calls[0].0.contains(r#""materialLotAllocations":["#));
    assert!(calls[0].0.contains(r#""productId":"prod1""#));
    assert!(calls[0].0.contains(r#""lotId":"lot1""#));
    assert!(calls[0].0.contains(r#""quantity":"2.5""#));
    assert!(calls[0].0.contains(r#""balanceVersion":4"#));
    assert!(calls[0].0.contains(r#""entryDate":"2026-12-18""#));
}

#[test]
fn http_report_qc_rework_complete_post_real_commands() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ord1","status":"awaiting_qc","version":4,"journalId":"jr-report"},"context":{}}"#,
    );
    let port = http(rec.clone());
    let report = ReportOrder {
        output_quantity: "12.5".to_owned(),
        scrap_quantity: "0.25".to_owned(),
        labor_cost: "30.00".to_owned(),
        overhead_cost: "5.5".to_owned(),
    };
    let done = run(port.report_order("ord1", 3, "run finished", None, &report, "key-report-001"))
        .expect("report order");
    assert_eq!(done.status, "awaiting_qc");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production"
    );
    assert!(calls[0].0.contains(r#""action":"report""#));
    assert!(calls[0].0.contains(r#""outputQuantity":"12.5""#));
    assert!(calls[0].0.contains(r#""laborCost":"30.00""#));
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ord1","status":"completed","version":5,"journalId":null},"context":{}}"#,
    );
    let port = http(rec.clone());
    let allocations = vec![OutputAllocation {
        quantity: "12.5".to_owned(),
        lot_code: Some("FG-1".to_owned()),
        serial_number: None,
        expiry_date: Some("2027-06-30".to_owned()),
    }];
    let done = run(port.pass_qc_order(
        "ord1",
        4,
        "qc passed",
        None,
        &allocations,
        "key-passqc-0001",
    ))
    .expect("pass qc");
    assert_eq!(done.status, "completed");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/manufacturing/orders/ord1/pass-qc"
    );
    assert!(calls[0].0.contains(r#""outputLotAllocations":["#));
    assert!(calls[0].0.contains(r#""quantity":"12.5""#));
    assert!(calls[0].0.contains(r#""lotCode":"FG-1""#));
    assert!(calls[0].0.contains(r#""expiryDate":"2027-06-30""#));
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ord1","status":"qc_failed","version":5,"journalId":null},"context":{}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.fail_qc_order("ord1", 4, "surface defects", None, "key-failqc-0001"))
        .expect("fail qc");
    assert_eq!(done.status, "qc_failed");
    assert!(rec.calls()[0].0.contains(r#""action":"fail-qc""#));
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ord1","status":"in_progress","version":6,"journalId":null},"context":{}}"#,
    );
    let port = http(rec.clone());
    let done = run(port.rework_order("ord1", 5, "rework defects", None, "key-rework-0001"))
        .expect("rework order");
    assert_eq!(done.status, "in_progress");
    assert!(rec.calls()[0].0.contains(r#""action":"rework""#));
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ord1","status":"in_progress","version":4,"journalId":null},"context":{}}"#,
    );
    let port = http(rec.clone());
    let operation = CompleteOperation {
        operation_id: "op1".to_owned(),
        labor_minutes: 45,
        machine_minutes: 60,
    };
    let done = run(port.complete_order_operation(
        "ord1",
        3,
        "mixing done",
        None,
        &operation,
        "key-complete-01",
    ))
    .expect("complete operation");
    assert_eq!(done.status, "in_progress");
    let calls = rec.calls();
    assert!(calls[0].0.contains(r#""action":"complete-operation""#));
    assert!(calls[0].0.contains(r#""operationId":"op1""#));
    assert!(calls[0].0.contains(r#""laborMinutes":45"#));
    assert!(calls[0].0.contains(r#""machineMinutes":60"#));
}

#[test]
fn http_order_execution_receipts_bind_status_version_and_id() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ord1","status":"reserved","version":3,"journalId":null},"context":{}}"#,
    );
    let port = http(rec);
    let err = run(port.issue_order("ord1", 2, "issue materials", None, &[], "key-issue-00002"))
        .expect_err("wrong status must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable(
            "work order command result does not match the submitted change".to_owned()
        )
    );
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"other","status":"in_progress","version":3,"journalId":null},"context":{}}"#,
    );
    let port = http(rec);
    let err = run(port.issue_order("ord1", 2, "issue materials", None, &[], "key-issue-00003"))
        .expect_err("wrong id must fail");
    assert!(matches!(err, ManufacturingError::Unavailable(_)));
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ord1","status":"awaiting_qc","version":9,"journalId":null},"context":{}}"#,
    );
    let port = http(rec);
    let report = ReportOrder {
        output_quantity: "1".to_owned(),
        scrap_quantity: "0".to_owned(),
        labor_cost: "0".to_owned(),
        overhead_cost: "0".to_owned(),
    };
    let err = run(port.report_order("ord1", 3, "run finished", None, &report, "key-report-002"))
        .expect_err("wrong version must fail");
    assert!(matches!(err, ManufacturingError::Unavailable(_)));
    let rec = Rec::new(403, r#"{"error":{"code":"PERMISSION_REQUIRED","message":"denied"}}"#);
    let port = http(rec);
    let err = run(port.pass_qc_order("ord1", 4, "qc passed", None, &[], "key-passqc-0002"))
        .expect_err("denied pass must fail");
    assert_eq!(err, ManufacturingError::Forbidden);
}

#[test]
fn http_order_execution_validation_stays_local() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"ord1","status":"reserved","version":2,"journalId":null},"context":{}}"#,
    );
    let port = http(rec.clone());
    assert!(matches!(
        run(port.reserve_order("ord1", 1, 0, "hold materials", None, "key-reserve-002")),
        Err(ManufacturingError::Invalid(_))
    ));
    assert!(matches!(
        run(port.reserve_order("ord1", 0, 1_900_000_000_000, "hold materials", None, "key-reserve-003")),
        Err(ManufacturingError::Invalid(_))
    ));
    assert!(matches!(
        run(port.reserve_order("ord1", 1, 1_900_000_000_000, "no", None, "key-reserve-004")),
        Err(ManufacturingError::Invalid(_))
    ));
    let bad_allocations = vec![MaterialAllocation {
        product_id: "prod1".to_owned(),
        lot_id: "lot1".to_owned(),
        quantity: "2.5".to_owned(),
        balance_version: 0,
    }];
    assert!(matches!(
        run(port.issue_order("ord1", 1, "issue materials", None, &bad_allocations, "key-issue-00004")),
        Err(ManufacturingError::Invalid(_))
    ));
    let zero_report = ReportOrder {
        output_quantity: "0".to_owned(),
        scrap_quantity: "0".to_owned(),
        labor_cost: "0".to_owned(),
        overhead_cost: "0".to_owned(),
    };
    assert!(matches!(
        run(port.report_order("ord1", 1, "run finished", None, &zero_report, "key-report-003")),
        Err(ManufacturingError::Invalid(_))
    ));
    let bad_cost = ReportOrder {
        output_quantity: "1".to_owned(),
        scrap_quantity: "0".to_owned(),
        labor_cost: "1.234".to_owned(),
        overhead_cost: "0".to_owned(),
    };
    assert!(matches!(
        run(port.report_order("ord1", 1, "run finished", None, &bad_cost, "key-report-004")),
        Err(ManufacturingError::Invalid(_))
    ));
    let bad_operation = CompleteOperation {
        operation_id: "op1".to_owned(),
        labor_minutes: -1,
        machine_minutes: 0,
    };
    assert!(matches!(
        run(port.complete_order_operation("ord1", 1, "step done", None, &bad_operation, "key-complete-02")),
        Err(ManufacturingError::Invalid(_))
    ));
    assert!(matches!(
        run(port.fail_qc_order("ord1", 1, "qc failed", Some("2026-02-30"), "key-failqc-0002")),
        Err(ManufacturingError::Invalid(_))
    ));
    assert!(rec.calls().is_empty());
}

#[test]
fn order_actions_labels_and_statuses_match_server() {
    assert_eq!(order_actions("planned"), vec!["reserve", "cancel"]);
    assert_eq!(order_actions("reserved"), vec!["issue", "cancel"]);
    assert_eq!(
        order_actions("in_progress"),
        vec!["complete-operation", "report"]
    );
    assert_eq!(order_actions("awaiting_qc"), vec!["pass-qc", "fail-qc"]);
    assert_eq!(order_actions("qc_failed"), vec!["rework", "scrap"]);
    assert!(order_actions("completed").is_empty());
    assert!(order_actions("cancelled").is_empty());
    assert!(order_actions("unknown").is_empty());
    assert_eq!(order_action_label("reserve"), "Reserve materials");
    assert_eq!(order_action_label("issue"), "Issue materials");
    assert_eq!(order_action_label("pass-qc"), "Pass QC");
    assert_eq!(order_expected_status("reserve"), Some("reserved"));
    assert_eq!(order_expected_status("issue"), Some("in_progress"));
    assert_eq!(order_expected_status("report"), Some("awaiting_qc"));
    assert_eq!(order_expected_status("pass-qc"), Some("completed"));
    assert_eq!(order_expected_status("fail-qc"), Some("qc_failed"));
    assert_eq!(order_expected_status("rework"), Some("in_progress"));
    assert_eq!(
        order_expected_status("complete-operation"),
        Some("in_progress")
    );
    assert_eq!(order_expected_status("cancel"), Some("cancelled"));
    assert_eq!(order_expected_status("scrap"), Some("cancelled"));
    assert_eq!(order_expected_status("bogus"), None);
    assert!(can_cancel_order("planned"));
    assert!(!can_cancel_order("in_progress"));
    assert!(can_scrap_order("qc_failed"));
    assert!(!can_scrap_order("awaiting_qc"));
}

#[test]
fn draft_report_complete_and_allocations_validate() {
    let report = draft_report("12.5", "0", "30.00", "5.5").expect("valid report");
    assert_eq!(report.output_quantity, "12.5");
    assert_eq!(report.scrap_quantity, "0");
    assert!(draft_report("0", "0", "0", "0").is_err());
    assert!(draft_report("1.", "0", "0", "0").is_err());
    assert!(draft_report("1", "1.2345", "0", "0").is_err());
    assert!(draft_report("1", "0", "1.234", "0").is_err());
    assert!(draft_report("1", "0", "0", "-1").is_err());
    let operation = draft_complete("op1", "45", "60").expect("valid operation");
    assert_eq!(operation.labor_minutes, 45);
    assert!(draft_complete("", "0", "0").is_err());
    assert!(draft_complete("op1", "-1", "0").is_err());
    assert!(draft_complete("op1", "1.5", "0").is_err());
    let materials = draft_material_allocations("prod1, lot1, 2.5, 4\nprod2,lot2,1,2\n")
        .expect("valid material lines");
    assert_eq!(materials.len(), 2);
    assert_eq!(materials[0].balance_version, 4);
    assert!(draft_material_allocations("").expect("empty lines").is_empty());
    assert!(draft_material_allocations("prod1,lot1,2.5").is_err());
    assert!(draft_material_allocations("prod1,lot1,0,4").is_err());
    assert!(draft_material_allocations("prod1,lot1,2.5,0").is_err());
    let outputs = draft_output_allocations("12.5, FG-1, , 2027-06-30\n1, , SN-9, \n")
        .expect("valid output lines");
    assert_eq!(outputs.len(), 2);
    assert_eq!(outputs[0].lot_code.as_deref(), Some("FG-1"));
    assert_eq!(outputs[0].expiry_date.as_deref(), Some("2027-06-30"));
    assert_eq!(outputs[1].serial_number.as_deref(), Some("SN-9"));
    assert_eq!(outputs[1].expiry_date, None);
    assert!(draft_output_allocations("").expect("empty output").is_empty());
    assert!(draft_output_allocations("12.5,FG-1,,2027-02-30").is_err());
    assert!(draft_output_allocations("0,FG-1,,").is_err());
}

#[test]
fn reserve_expiry_bounds_hold_minutes() {
    assert_eq!(reserve_expiry(1_000_000, 60), Some(1_000_000 + 3_600_000));
    assert_eq!(reserve_expiry(1_000_000, 1), Some(1_060_000));
    assert_eq!(reserve_expiry(0, 0), None);
    assert_eq!(reserve_expiry(0, -5), None);
    assert_eq!(reserve_expiry(0, 14_401), None);
    assert_eq!(reserve_expiry(i64::MAX, 1), None);
}

#[test]
fn mock_default_execution_is_unavailable() {
    let mock = Mock::sample();
    let err = run(mock.reserve_order("ord1", 1, 1_900_000_000_000, "hold materials", None, "key-reserve-005"))
        .expect_err("default reserve must refuse");
    assert_eq!(
        err,
        ManufacturingError::Invalid("work order reservation is unavailable here".to_owned())
    );
    let err = run(mock.issue_order("ord1", 1, "issue materials", None, &[], "key-issue-00005"))
        .expect_err("default issue must refuse");
    assert_eq!(
        err,
        ManufacturingError::Invalid("work order issue is unavailable here".to_owned())
    );
}

#[test]
fn http_pages_carry_context_permissions_and_role() {
    let rec = Rec::new(
        200,
        r#"{"data":{"specifications":[]},"context":{"permissions":["records.read","records.write"],"role":"planner"}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_specs()).expect("page");
    assert!(page.access.read);
    assert!(page.access.can_write());
    assert!(!page.access.can_review());
    assert_eq!(page.access.role.as_deref(), Some("planner"));
    let seen = run(port.access()).expect("cached access");
    assert_eq!(seen, page.access);
    let rec = Rec::new(
        200,
        r#"{"data":{"scenarios":[],"recommendations":[],"resources":[],"calendar":[],"allocations":[]},"context":{"permissions":["records.read","records.review"],"role":"reviewer"}}"#,
    );
    let port = http(rec);
    let page = run(port.list_scenarios()).expect("scenario page");
    assert!(page.access.can_review());
    assert!(!page.access.can_write());
    assert_eq!(page.access.role.as_deref(), Some("reviewer"));
}

#[test]
fn http_access_defaults_to_none_without_permissions() {
    let rec = Rec::new(200, r#"{"data":{"specifications":[]},"context":{}}"#);
    let port = http(rec);
    let page = run(port.list_specs()).expect("page");
    assert_eq!(page.access, Access::none());
    assert_eq!(run(port.access()).expect("cached none"), Access::none());
    let rec = Rec::new(
        200,
        r#"{"data":{"specifications":[]},"context":{"role":"planner"}}"#,
    );
    let port = http(rec);
    let page = run(port.list_specs()).expect("page without permissions");
    assert_eq!(page.access, Access::none());
}

#[test]
fn http_access_does_not_leak_between_ports() {
    let body = r#"{"data":{"specifications":[]},"context":{"permissions":["records.write"],"role":"planner"}}"#;
    let rec_a = Rec::new(200, body);
    let rec_b = Rec::new(200, body);
    let port_a = http(rec_a);
    let port_b = http(rec_b);
    assert!(run(port_a.list_specs()).expect("page a").access.can_write());
    assert_eq!(run(port_b.access()).expect("fresh port b"), Access::none());
}

#[test]
fn access_gating_helpers_follow_server_permissions() {
    let none = Access::none();
    assert!(!none.can_write() && !none.can_review());
    assert!(create_note(&none, "specifications").is_some());
    assert!(spec_review_note(&none, "draft").is_some());
    assert!(spec_review_note(&none, "retired").is_none());
    assert!(spec_review_note(&none, "approved").is_some());
    assert!(rec_review_note(&none, "proposed").is_some());
    assert!(rec_review_note(&none, "approved").is_none());
    assert!(scenario_cancel_note(&none, "calculated").is_some());
    assert!(scenario_cancel_note(&none, "cancelled").is_none());
    assert!(allowed_order_actions(&none, "planned").is_empty());
    assert!(allowed_order_actions(&none, "awaiting_qc").is_empty());
    assert!(order_note(&none, "pass-qc")
        .expect("pass note")
        .contains("records.review"));
    assert!(order_note(&none, "reserve")
        .expect("reserve note")
        .contains("records.write"));
    let writer = Access {
        read: true,
        write: true,
        review: false,
        role: None,
    };
    assert!(create_note(&writer, "specifications").is_none());
    assert!(spec_review_note(&writer, "draft").is_none());
    assert_eq!(
        allowed_order_actions(&writer, "planned"),
        vec!["reserve", "cancel"]
    );
    assert_eq!(allowed_order_actions(&writer, "awaiting_qc"), vec!["fail-qc"]);
    assert!(allowed_order_actions(&writer, "qc_failed").contains(&"rework"));
    assert!(!allowed_order_actions(&writer, "qc_failed").contains(&"scrap"));
    assert!(order_access_ok(&writer, "issue"));
    assert!(!order_access_ok(&writer, "pass-qc"));
    assert!(!order_access_ok(&writer, "scrap"));
    let reviewer = Access {
        read: true,
        write: false,
        review: true,
        role: None,
    };
    assert_eq!(
        allowed_order_actions(&reviewer, "awaiting_qc"),
        vec!["pass-qc"]
    );
    assert_eq!(allowed_order_actions(&reviewer, "qc_failed"), vec!["scrap"]);
    assert!(allowed_order_actions(&reviewer, "planned").is_empty());
    assert!(order_note(&reviewer, "reserve").is_some());
    assert!(order_note(&reviewer, "pass-qc").is_none());
    assert!(create_note(&reviewer, "planning scenarios").is_some());
    let full = Access {
        read: true,
        write: true,
        review: true,
        role: Some("admin".to_owned()),
    };
    assert_eq!(
        allowed_order_actions(&full, "in_progress"),
        vec!["complete-operation", "report"]
    );
    assert!(order_note(&full, "scrap").is_none());
    assert!(scenario_cancel_note(&full, "calculated").is_none());
    assert!(rec_review_note(&full, "proposed").is_none());
}

#[test]
fn mock_access_and_pages_carry_sample_access() {
    let mock = Mock::sample();
    let access = run(mock.access()).expect("mock access");
    assert!(access.can_write() && access.can_review());
    assert_eq!(access.role.as_deref(), Some("planner"));
    let page = run(mock.list_specs()).expect("mock specs");
    assert_eq!(page.access, access);
}

fn order_page(status: &str, access: Access) -> OrderEventPage {
    OrderEventPage {
        items: vec![OrderEvent {
            id: "e9".to_owned(),
            order_id: "ord9".to_owned(),
            version: 4,
            action: "report".to_owned(),
            actor_id: "op1".to_owned(),
            reason: "output ready".to_owned(),
            status: status.to_owned(),
            created_at: 42,
        }],
        access,
    }
}

#[test]
fn order_actions_for_gates_page_by_current_status_and_role() {
    let writer = Access {
        read: true,
        write: true,
        review: false,
        role: None,
    };
    let reviewer = Access {
        read: true,
        write: false,
        review: true,
        role: None,
    };
    let full = Access {
        read: true,
        write: true,
        review: true,
        role: Some("admin".to_owned()),
    };
    assert_eq!(
        order_actions_for(&order_page("planned", writer.clone())),
        vec!["reserve", "cancel"]
    );
    assert!(order_actions_for(&order_page("planned", reviewer.clone())).is_empty());
    assert_eq!(
        order_actions_for(&order_page("awaiting_qc", reviewer.clone())),
        vec!["pass-qc"]
    );
    assert_eq!(
        order_actions_for(&order_page("awaiting_qc", writer.clone())),
        vec!["fail-qc"]
    );
    assert_eq!(
        order_actions_for(&order_page("qc_failed", full.clone())),
        vec!["rework", "scrap"]
    );
    assert!(order_actions_for(&order_page("completed", full.clone())).is_empty());
    assert!(order_actions_for(&order_page("planned", Access::none())).is_empty());
    let mut multi = order_page("awaiting_qc", full.clone());
    multi.items.push(OrderEvent {
        id: "e10".to_owned(),
        order_id: "ord9".to_owned(),
        version: 5,
        action: "fail-qc".to_owned(),
        actor_id: "qc1".to_owned(),
        reason: "defect found".to_owned(),
        status: "qc_failed".to_owned(),
        created_at: 43,
    });
    assert_eq!(order_actions_for(&multi), vec!["rework", "scrap"]);
    let empty = OrderEventPage {
        items: Vec::new(),
        access: full,
    };
    assert!(order_actions_for(&empty).is_empty());
}

#[test]
fn mock_order_events_feed_record_panel_actions() {
    let mock = Mock::sample();
    let page = run(mock.list_order_events("ord1")).expect("order events");
    assert_eq!(page.items.len(), 1);
    let current = order_current(&page).expect("current event");
    assert_eq!(current.status, "planned");
    assert_eq!(current.version, 1);
    assert_eq!(order_actions_for(&page), vec!["reserve", "cancel"]);
    let missing = run(mock.list_order_events("ord-gone")).expect("missing order events");
    assert!(missing.items.is_empty());
    assert!(order_current(&missing).is_none());
    assert!(order_actions_for(&missing).is_empty());
}

#[test]
fn http_order_events_carry_review_only_access_gate() {
    let rec = Rec::new(
        200,
        r#"{"data":[{"id":"e1","order_id":"ord1","version":2,"action":"report","actor_id":"op1","reason":"output ready","status":"awaiting_qc","created_at":10}],"context":{"permissions":["records.read","records.review"],"role":"inspector"}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_order_events("ord1")).expect("order events");
    assert!(page.access.can_review());
    assert!(!page.access.can_write());
    assert_eq!(page.access.role.as_deref(), Some("inspector"));
    assert_eq!(order_actions_for(&page), vec!["pass-qc"]);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production/orders/ord1/events"
    );
}

fn ok_port(body: &str) -> (HttpManufacturingPort<Rec>, Rec) {
    let rec = Rec::new(200, body);
    let port = http(rec.clone());
    (port, rec)
}

fn err_port(status: u16, code: &str, message: &str) -> (HttpManufacturingPort<Rec>, Rec) {
    let rec = Rec::new(
        status,
        &format!(r#"{{"error":{{"code":"{code}","message":"{message}"}}}}"#),
    );
    let port = http(rec.clone());
    (port, rec)
}

fn down_port() -> (HttpManufacturingPort<Rec>, Rec) {
    let rec = Rec::down("connection refused");
    let port = http(rec.clone());
    (port, rec)
}

fn spec_draft() -> CreateSpec {
    CreateSpec {
        name: "Widget A".to_owned(),
        mode: "bom".to_owned(),
        output_product_id: "prod1".to_owned(),
        batch_quantity: "12.5".to_owned(),
        expected_yield_bps: 9500,
        lines: vec![SpecLine {
            product_id: "prod2".to_owned(),
            quantity: "2.25".to_owned(),
            substitution_group: Some("alt".to_owned()),
        }],
        operations: vec![SpecOp {
            resource_id: "res1".to_owned(),
            name: "Mix".to_owned(),
            setup_minutes: 15,
            run_minutes_per_batch: 30,
        }],
    }
}

fn calc_draft() -> CalculateScenario {
    CalculateScenario {
        warehouse_id: "wh1".to_owned(),
        specification_id: "spec1".to_owned(),
        specification_version: 3,
        demand_quantity: "25.5".to_owned(),
        due_date: "2026-09-01".to_owned(),
        start_date: Some("2026-08-01".to_owned()),
        capacity_minutes: 480,
    }
}

fn report_draft() -> ReportOrder {
    ReportOrder {
        output_quantity: "12.5".to_owned(),
        scrap_quantity: "0.25".to_owned(),
        labor_cost: "30.00".to_owned(),
        overhead_cost: "5.5".to_owned(),
    }
}

fn op_draft() -> CompleteOperation {
    CompleteOperation {
        operation_id: "op1".to_owned(),
        labor_minutes: 45,
        machine_minutes: 60,
    }
}

fn mat_allocs() -> Vec<MaterialAllocation> {
    vec![MaterialAllocation {
        product_id: "prod1".to_owned(),
        lot_id: "lot1".to_owned(),
        quantity: "2.5".to_owned(),
        balance_version: 4,
    }]
}

fn out_allocs() -> Vec<OutputAllocation> {
    vec![OutputAllocation {
        quantity: "12.5".to_owned(),
        lot_code: Some("FG-1".to_owned()),
        serial_number: Some("SN-1".to_owned()),
        expiry_date: Some("2027-06-30".to_owned()),
    }]
}

#[test]
fn http_create_spec_write_paths() {
    let draft = spec_draft();
    let (port, rec) = ok_port(r#"{"data":{"id":"spec9","status":"draft","version":1},"context":{}}"#);
    let done = run(port.create_spec(&draft, "key-create-1001")).expect("create spec");
    assert_eq!(done.id, "spec9");
    assert_eq!(done.status, "draft");
    assert_eq!(done.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""name":"Widget A""#));
    assert!(calls[0].0.contains(r#""mode":"bom""#));
    assert!(calls[0].0.contains(r#""outputProductId":"prod1""#));
    assert!(calls[0].0.contains(r#""batchQuantity":"12.5""#));
    assert!(calls[0].0.contains(r#""expectedYieldBps":9500"#));
    assert!(calls[0].0.contains(r#""productId":"prod2""#));
    assert!(calls[0].0.contains(r#""quantity":"2.25""#));
    assert!(calls[0].0.contains(r#""substitutionGroup":"alt""#));
    assert!(calls[0].0.contains(r#""resourceId":"res1""#));
    assert!(calls[0].0.contains(r#""setupMinutes":15"#));
    assert!(calls[0].0.contains(r#""runMinutesPerBatch":30"#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/manufacturing/specifications"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-create-1001"));
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    let (port, rec) = err_port(422, "VALIDATION", "batch quantity is required");
    let err = run(port.create_spec(&draft, "key-create-1002")).expect_err("422 must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("batch quantity is required".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = err_port(403, "FORBIDDEN", "No access");
    let err = run(port.create_spec(&draft, "key-create-1003")).expect_err("403 must fail");
    assert_eq!(err, ManufacturingError::Forbidden);
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = down_port();
    let err = run(port.create_spec(&draft, "key-create-1004")).expect_err("down must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-create-1004"));
    let (port, rec) = ok_port("{}");
    let err = run(port.create_spec(&draft, "bad key!")).expect_err("bad key must fail locally");
    assert_eq!(
        err,
        ManufacturingError::Invalid("Use a valid Idempotency-Key for this action.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_review_spec_write_paths() {
    let (port, rec) =
        ok_port(r#"{"data":{"id":"spec2","status":"approved","version":2},"context":{}}"#);
    let done = run(port.review_spec("spec2", "approve", 1, "looks correct", "key-review-1001"))
        .expect("review spec");
    assert_eq!(done.id, "spec2");
    assert_eq!(done.status, "approved");
    assert_eq!(done.version, 2);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""action":"approve""#));
    assert!(calls[0].0.contains(r#""expectedVersion":1"#));
    assert!(calls[0].0.contains(r#""reason":"looks correct""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/manufacturing/specifications/spec2"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-review-1001"));
    let (port, rec) = err_port(422, "VALIDATION", "specification is not reviewable");
    let err = run(port.review_spec("spec2", "approve", 1, "looks correct", "key-review-1002"))
        .expect_err("422 must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("specification is not reviewable".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = err_port(403, "FORBIDDEN", "No access");
    let err = run(port.review_spec("spec2", "approve", 1, "looks correct", "key-review-1003"))
        .expect_err("403 must fail");
    assert_eq!(err, ManufacturingError::Forbidden);
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = down_port();
    let err = run(port.review_spec("spec2", "approve", 1, "looks correct", "key-review-1004"))
        .expect_err("down must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-review-1004"));
    let (port, rec) = ok_port("{}");
    let err = run(port.review_spec("", "approve", 1, "looks correct", "key-review-1005"))
        .expect_err("empty id must fail locally");
    assert_eq!(
        err,
        ManufacturingError::Invalid("specification id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_calculate_scenario_write_paths() {
    let calc = calc_draft();
    let (port, rec) = ok_port(
        r#"{"data":{"id":"scn9","recommendationId":"rec9","status":"calculated","version":1,"feasibleDate":"2026-08-20","requiredMinutes":300,"shortages":[{"id":"x1"},{"id":"x2"}]},"context":{}}"#,
    );
    let done = run(port.calculate_scenario(&calc, "key-calc-1001")).expect("calculate scenario");
    assert_eq!(done.id, "scn9");
    assert_eq!(done.recommendation_id, "rec9");
    assert_eq!(done.status, "calculated");
    assert_eq!(done.version, 1);
    assert_eq!(done.feasible_date, "2026-08-20");
    assert_eq!(done.required_minutes, 300);
    assert_eq!(done.shortage_count, 2);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""warehouseId":"wh1""#));
    assert!(calls[0].0.contains(r#""specificationId":"spec1""#));
    assert!(calls[0].0.contains(r#""specificationVersion":3"#));
    assert!(calls[0].0.contains(r#""demandQuantity":"25.5""#));
    assert!(calls[0].0.contains(r#""dueDate":"2026-09-01""#));
    assert!(calls[0].0.contains(r#""startDate":"2026-08-01""#));
    assert!(calls[0].0.contains(r#""capacityMinutes":480"#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/planning/scenarios"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-calc-1001"));
    let (port, rec) = err_port(422, "VALIDATION", "specification is not approved");
    let err = run(port.calculate_scenario(&calc, "key-calc-1002")).expect_err("422 must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("specification is not approved".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = err_port(403, "FORBIDDEN", "No access");
    let err = run(port.calculate_scenario(&calc, "key-calc-1003")).expect_err("403 must fail");
    assert_eq!(err, ManufacturingError::Forbidden);
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = down_port();
    let err = run(port.calculate_scenario(&calc, "key-calc-1004")).expect_err("down must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-calc-1004"));
    let mut bad = calc_draft();
    bad.capacity_minutes = -1;
    let (port, rec) = ok_port("{}");
    let err = run(port.calculate_scenario(&bad, "key-calc-1005"))
        .expect_err("negative capacity must fail locally");
    assert_eq!(
        err,
        ManufacturingError::Invalid("capacity minutes must be zero or more".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_cancel_scenario_write_paths() {
    let (port, rec) =
        ok_port(r#"{"data":{"id":"scn1","status":"cancelled","version":3},"context":{}}"#);
    let done = run(port.cancel_scenario("scn1", 2, "plan abandoned", "key-cancel-1001"))
        .expect("cancel scenario");
    assert_eq!(done.id, "scn1");
    assert_eq!(done.status, "cancelled");
    assert_eq!(done.version, 3);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""action":"cancel""#));
    assert!(calls[0].0.contains(r#""expectedVersion":2"#));
    assert!(calls[0].0.contains(r#""reason":"plan abandoned""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/planning/scenarios/scn1"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-cancel-1001"));
    let (port, rec) = err_port(422, "VALIDATION", "scenario already cancelled");
    let err = run(port.cancel_scenario("scn1", 2, "plan abandoned", "key-cancel-1002"))
        .expect_err("422 must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("scenario already cancelled".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = err_port(403, "FORBIDDEN", "No access");
    let err = run(port.cancel_scenario("scn1", 2, "plan abandoned", "key-cancel-1003"))
        .expect_err("403 must fail");
    assert_eq!(err, ManufacturingError::Forbidden);
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = down_port();
    let err = run(port.cancel_scenario("scn1", 2, "plan abandoned", "key-cancel-1004"))
        .expect_err("down must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-cancel-1004"));
    let (port, rec) = ok_port("{}");
    let err = run(port.cancel_scenario("scn1", 0, "plan abandoned", "key-cancel-1005"))
        .expect_err("zero version must fail locally");
    assert_eq!(
        err,
        ManufacturingError::Invalid("reload the planning scenario before cancelling".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_review_recommendation_write_paths() {
    let (port, rec) = ok_port(
        r#"{"data":{"id":"rec1","status":"approved","version":2,"orderId":"ord9"},"context":{}}"#,
    );
    let done =
        run(port.review_recommendation("rec1", "approve", 1, "checked plan", "key-rec-1001"))
            .expect("approve recommendation");
    assert_eq!(done.id, "rec1");
    assert_eq!(done.status, "approved");
    assert_eq!(done.version, 2);
    assert_eq!(done.order_id.as_deref(), Some("ord9"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""action":"approve""#));
    assert!(calls[0].0.contains(r#""expectedVersion":1"#));
    assert!(calls[0].0.contains(r#""reason":"checked plan""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/planning/recommendations/rec1"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-rec-1001"));
    let (port, rec) = ok_port(
        r#"{"data":{"id":"rec1","status":"rejected","version":2,"orderId":null},"context":{}}"#,
    );
    let done =
        run(port.review_recommendation("rec1", "reject", 1, "not feasible", "key-rec-1002"))
            .expect("reject recommendation");
    assert_eq!(done.status, "rejected");
    assert_eq!(done.order_id, None);
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = err_port(422, "VALIDATION", "recommendation already reviewed");
    let err = run(port.review_recommendation("rec1", "approve", 1, "checked plan", "key-rec-1003"))
        .expect_err("422 must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("recommendation already reviewed".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = err_port(403, "FORBIDDEN", "No access");
    let err = run(port.review_recommendation("rec1", "approve", 1, "checked plan", "key-rec-1004"))
        .expect_err("403 must fail");
    assert_eq!(err, ManufacturingError::Forbidden);
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = down_port();
    let err = run(port.review_recommendation("rec1", "approve", 1, "checked plan", "key-rec-1005"))
        .expect_err("down must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-rec-1005"));
    let (port, rec) = ok_port("{}");
    let err = run(port.review_recommendation("rec1", "retire", 1, "checked plan", "key-rec-1006"))
        .expect_err("bad action must fail locally");
    assert_eq!(
        err,
        ManufacturingError::Invalid("choose approve or reject".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_cancel_order_write_paths() {
    let (port, rec) = ok_port(
        r#"{"data":{"id":"ord1","status":"cancelled","version":3,"journalId":null},"context":{}}"#,
    );
    let done = run(port.cancel_order("ord1", 2, "plan changed", "key-ocancel-1001"))
        .expect("cancel order");
    assert_eq!(done.id, "ord1");
    assert_eq!(done.status, "cancelled");
    assert_eq!(done.version, 3);
    assert_eq!(done.journal_id, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""expectedVersion":2"#));
    assert!(calls[0].0.contains(r#""reason":"plan changed""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/manufacturing/orders/ord1/cancel"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-ocancel-1001"));
    let (port, rec) = err_port(422, "VALIDATION", "order already started");
    let err = run(port.cancel_order("ord1", 2, "plan changed", "key-ocancel-1002"))
        .expect_err("422 must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("order already started".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = err_port(403, "FORBIDDEN", "No access");
    let err = run(port.cancel_order("ord1", 2, "plan changed", "key-ocancel-1003"))
        .expect_err("403 must fail");
    assert_eq!(err, ManufacturingError::Forbidden);
    assert!(retryable(&err));
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = down_port();
    let err = run(port.cancel_order("ord1", 2, "plan changed", "key-ocancel-1004"))
        .expect_err("down must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-ocancel-1004"));
    let (port, rec) = ok_port("{}");
    let err = run(port.cancel_order("", 2, "plan changed", "key-ocancel-1005"))
        .expect_err("empty id must fail locally");
    assert_eq!(
        err,
        ManufacturingError::Invalid("work order id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_scrap_order_write_paths() {
    let (port, rec) = ok_port(
        r#"{"data":{"id":"ord1","status":"cancelled","version":4,"journalId":"jr9"},"context":{}}"#,
    );
    let done = run(port.scrap_order("ord1", 3, "qc failed batch", "key-oscrap-1001"))
        .expect("scrap order");
    assert_eq!(done.id, "ord1");
    assert_eq!(done.status, "cancelled");
    assert_eq!(done.version, 4);
    assert_eq!(done.journal_id.as_deref(), Some("jr9"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""expectedVersion":3"#));
    assert!(calls[0].0.contains(r#""reason":"qc failed batch""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/manufacturing/orders/ord1/scrap"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-oscrap-1001"));
    let (port, rec) = err_port(422, "VALIDATION", "order is not scrappable");
    let err = run(port.scrap_order("ord1", 3, "qc failed batch", "key-oscrap-1002"))
        .expect_err("422 must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("order is not scrappable".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = err_port(403, "FORBIDDEN", "No access");
    let err = run(port.scrap_order("ord1", 3, "qc failed batch", "key-oscrap-1003"))
        .expect_err("403 must fail");
    assert_eq!(err, ManufacturingError::Forbidden);
    assert!(retryable(&err));
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = down_port();
    let err = run(port.scrap_order("ord1", 3, "qc failed batch", "key-oscrap-1004"))
        .expect_err("down must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-oscrap-1004"));
    let (port, rec) = ok_port("{}");
    let err = run(port.scrap_order("ord1", 3, "no", "key-oscrap-1005"))
        .expect_err("short reason must fail locally");
    assert_eq!(
        err,
        ManufacturingError::Invalid("give a scrap reason of at least 3 characters".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_reserve_order_write_paths() {
    let (port, rec) = ok_port(
        r#"{"data":{"id":"ord1","status":"reserved","version":2,"journalId":null},"context":{}}"#,
    );
    let done = run(port.reserve_order(
        "ord1",
        1,
        1_900_000_000_000,
        "hold materials",
        Some("2026-12-18"),
        "key-reserve-1001",
    ))
    .expect("reserve order");
    assert_eq!(done.id, "ord1");
    assert_eq!(done.status, "reserved");
    assert_eq!(done.version, 2);
    assert_eq!(done.journal_id, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""entity":"order""#));
    assert!(calls[0].0.contains(r#""action":"reserve""#));
    assert!(calls[0].0.contains(r#""expectedVersion":1"#));
    assert!(calls[0].0.contains(r#""expiresAt":1900000000000"#));
    assert!(calls[0].0.contains(r#""entryDate":"2026-12-18""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-reserve-1001"));
    let (port, rec) = err_port(422, "VALIDATION", "insufficient stock to reserve");
    let err = run(port.reserve_order(
        "ord1",
        1,
        1_900_000_000_000,
        "hold materials",
        None,
        "key-reserve-1002",
    ))
    .expect_err("422 must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("insufficient stock to reserve".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = err_port(403, "FORBIDDEN", "No access");
    let err = run(port.reserve_order(
        "ord1",
        1,
        1_900_000_000_000,
        "hold materials",
        None,
        "key-reserve-1003",
    ))
    .expect_err("403 must fail");
    assert_eq!(err, ManufacturingError::Forbidden);
    assert!(retryable(&err));
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = down_port();
    let err = run(port.reserve_order(
        "ord1",
        1,
        1_900_000_000_000,
        "hold materials",
        None,
        "key-reserve-1004",
    ))
    .expect_err("down must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-reserve-1004"));
    let (port, rec) = ok_port("{}");
    let err = run(port.reserve_order(
        "ord1",
        1,
        1_900_000_000_000,
        "hold materials",
        Some("2026-02-30"),
        "key-reserve-1005",
    ))
    .expect_err("bad entry date must fail locally");
    assert_eq!(
        err,
        ManufacturingError::Invalid("use a valid entry date such as 2026-12-31".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_issue_order_write_paths() {
    let allocs = mat_allocs();
    let (port, rec) = ok_port(
        r#"{"data":{"id":"ord1","status":"in_progress","version":3,"journalId":"jr-issue"},"context":{}}"#,
    );
    let done = run(port.issue_order("ord1", 2, "issue materials", None, &allocs, "key-issue-1001"))
        .expect("issue order");
    assert_eq!(done.id, "ord1");
    assert_eq!(done.status, "in_progress");
    assert_eq!(done.version, 3);
    assert_eq!(done.journal_id.as_deref(), Some("jr-issue"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""expectedVersion":2"#));
    assert!(calls[0].0.contains(r#""materialLotAllocations":["#));
    assert!(calls[0].0.contains(r#""productId":"prod1""#));
    assert!(calls[0].0.contains(r#""lotId":"lot1""#));
    assert!(calls[0].0.contains(r#""quantity":"2.5""#));
    assert!(calls[0].0.contains(r#""balanceVersion":4"#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/manufacturing/orders/ord1/issue"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-issue-1001"));
    let (port, rec) = err_port(422, "VALIDATION", "lot balance has changed");
    let err = run(port.issue_order("ord1", 2, "issue materials", None, &allocs, "key-issue-1002"))
        .expect_err("422 must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("lot balance has changed".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = err_port(403, "FORBIDDEN", "No access");
    let err = run(port.issue_order("ord1", 2, "issue materials", None, &allocs, "key-issue-1003"))
        .expect_err("403 must fail");
    assert_eq!(err, ManufacturingError::Forbidden);
    assert!(retryable(&err));
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = down_port();
    let err = run(port.issue_order("ord1", 2, "issue materials", None, &allocs, "key-issue-1004"))
        .expect_err("down must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-issue-1004"));
    let bad = vec![MaterialAllocation {
        product_id: "prod1".to_owned(),
        lot_id: "lot1".to_owned(),
        quantity: "0".to_owned(),
        balance_version: 4,
    }];
    let (port, rec) = ok_port("{}");
    let err = run(port.issue_order("ord1", 2, "issue materials", None, &bad, "key-issue-1005"))
        .expect_err("zero quantity must fail locally");
    assert_eq!(
        err,
        ManufacturingError::Invalid(
            "give each material lot a product, lot, positive quantity and current balance version"
                .to_owned()
        )
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_report_order_write_paths() {
    let report = report_draft();
    let (port, rec) = ok_port(
        r#"{"data":{"id":"ord1","status":"awaiting_qc","version":4,"journalId":null},"context":{}}"#,
    );
    let done = run(port.report_order("ord1", 3, "run finished", None, &report, "key-report-1001"))
        .expect("report order");
    assert_eq!(done.id, "ord1");
    assert_eq!(done.status, "awaiting_qc");
    assert_eq!(done.version, 4);
    assert_eq!(done.journal_id, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""entity":"order""#));
    assert!(calls[0].0.contains(r#""action":"report""#));
    assert!(calls[0].0.contains(r#""outputQuantity":"12.5""#));
    assert!(calls[0].0.contains(r#""scrapQuantity":"0.25""#));
    assert!(calls[0].0.contains(r#""laborCost":"30.00""#));
    assert!(calls[0].0.contains(r#""overheadCost":"5.5""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-report-1001"));
    let (port, rec) = err_port(422, "VALIDATION", "output exceeds planned quantity");
    let err = run(port.report_order("ord1", 3, "run finished", None, &report, "key-report-1002"))
        .expect_err("422 must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("output exceeds planned quantity".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = err_port(403, "FORBIDDEN", "No access");
    let err = run(port.report_order("ord1", 3, "run finished", None, &report, "key-report-1003"))
        .expect_err("403 must fail");
    assert_eq!(err, ManufacturingError::Forbidden);
    assert!(retryable(&err));
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = down_port();
    let err = run(port.report_order("ord1", 3, "run finished", None, &report, "key-report-1004"))
        .expect_err("down must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-report-1004"));
    let bad = ReportOrder {
        output_quantity: "12.5".to_owned(),
        scrap_quantity: "-1".to_owned(),
        labor_cost: "30.00".to_owned(),
        overhead_cost: "5.5".to_owned(),
    };
    let (port, rec) = ok_port("{}");
    let err = run(port.report_order("ord1", 3, "run finished", None, &bad, "key-report-1005"))
        .expect_err("negative scrap must fail locally");
    assert_eq!(
        err,
        ManufacturingError::Invalid("report a positive output quantity and valid scrap and costs".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_pass_qc_order_write_paths() {
    let allocs = out_allocs();
    let (port, rec) = ok_port(
        r#"{"data":{"id":"ord1","status":"completed","version":5,"journalId":null},"context":{}}"#,
    );
    let done = run(port.pass_qc_order("ord1", 4, "qc passed", None, &allocs, "key-passqc-1001"))
        .expect("pass qc order");
    assert_eq!(done.id, "ord1");
    assert_eq!(done.status, "completed");
    assert_eq!(done.version, 5);
    assert_eq!(done.journal_id, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""expectedVersion":4"#));
    assert!(calls[0].0.contains(r#""outputLotAllocations":["#));
    assert!(calls[0].0.contains(r#""quantity":"12.5""#));
    assert!(calls[0].0.contains(r#""lotCode":"FG-1""#));
    assert!(calls[0].0.contains(r#""serialNumber":"SN-1""#));
    assert!(calls[0].0.contains(r#""expiryDate":"2027-06-30""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/manufacturing/orders/ord1/pass-qc"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-passqc-1001"));
    let (port, rec) = err_port(422, "VALIDATION", "output lot already received");
    let err = run(port.pass_qc_order("ord1", 4, "qc passed", None, &allocs, "key-passqc-1002"))
        .expect_err("422 must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("output lot already received".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = err_port(403, "FORBIDDEN", "No access");
    let err = run(port.pass_qc_order("ord1", 4, "qc passed", None, &allocs, "key-passqc-1003"))
        .expect_err("403 must fail");
    assert_eq!(err, ManufacturingError::Forbidden);
    assert!(retryable(&err));
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = down_port();
    let err = run(port.pass_qc_order("ord1", 4, "qc passed", None, &allocs, "key-passqc-1004"))
        .expect_err("down must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-passqc-1004"));
    let bad = vec![OutputAllocation {
        quantity: "0".to_owned(),
        lot_code: Some("FG-1".to_owned()),
        serial_number: None,
        expiry_date: None,
    }];
    let (port, rec) = ok_port("{}");
    let err = run(port.pass_qc_order("ord1", 4, "qc passed", None, &bad, "key-passqc-1005"))
        .expect_err("zero output quantity must fail locally");
    assert_eq!(
        err,
        ManufacturingError::Invalid(
            "give each output lot a positive quantity and a valid lot identity and expiry"
                .to_owned()
        )
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_fail_qc_order_write_paths() {
    let (port, rec) = ok_port(
        r#"{"data":{"id":"ord1","status":"qc_failed","version":5,"journalId":null},"context":{}}"#,
    );
    let done = run(port.fail_qc_order("ord1", 4, "surface defects", None, "key-failqc-1001"))
        .expect("fail qc order");
    assert_eq!(done.id, "ord1");
    assert_eq!(done.status, "qc_failed");
    assert_eq!(done.version, 5);
    assert_eq!(done.journal_id, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""entity":"order""#));
    assert!(calls[0].0.contains(r#""action":"fail-qc""#));
    assert!(calls[0].0.contains(r#""expectedVersion":4"#));
    assert!(calls[0].0.contains(r#""reason":"surface defects""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-failqc-1001"));
    let (port, rec) = err_port(422, "VALIDATION", "order is not awaiting qc");
    let err = run(port.fail_qc_order("ord1", 4, "surface defects", None, "key-failqc-1002"))
        .expect_err("422 must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("order is not awaiting qc".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = err_port(403, "FORBIDDEN", "No access");
    let err = run(port.fail_qc_order("ord1", 4, "surface defects", None, "key-failqc-1003"))
        .expect_err("403 must fail");
    assert_eq!(err, ManufacturingError::Forbidden);
    assert!(retryable(&err));
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = down_port();
    let err = run(port.fail_qc_order("ord1", 4, "surface defects", None, "key-failqc-1004"))
        .expect_err("down must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-failqc-1004"));
    let (port, rec) = ok_port("{}");
    let err = run(port.fail_qc_order("ord1", 4, "no", None, "key-failqc-1005"))
        .expect_err("short reason must fail locally");
    assert_eq!(
        err,
        ManufacturingError::Invalid("give a reason of at least 3 characters".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_rework_order_write_paths() {
    let (port, rec) = ok_port(
        r#"{"data":{"id":"ord1","status":"in_progress","version":6,"journalId":null},"context":{}}"#,
    );
    let done = run(port.rework_order(
        "ord1",
        5,
        "rework defects",
        Some("2026-12-19"),
        "key-rework-1001",
    ))
    .expect("rework order");
    assert_eq!(done.id, "ord1");
    assert_eq!(done.status, "in_progress");
    assert_eq!(done.version, 6);
    assert_eq!(done.journal_id, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""entity":"order""#));
    assert!(calls[0].0.contains(r#""action":"rework""#));
    assert!(calls[0].0.contains(r#""expectedVersion":5"#));
    assert!(calls[0].0.contains(r#""entryDate":"2026-12-19""#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-rework-1001"));
    let (port, rec) = err_port(422, "VALIDATION", "order has not failed qc");
    let err = run(port.rework_order("ord1", 5, "rework defects", None, "key-rework-1002"))
        .expect_err("422 must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("order has not failed qc".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = err_port(403, "FORBIDDEN", "No access");
    let err = run(port.rework_order("ord1", 5, "rework defects", None, "key-rework-1003"))
        .expect_err("403 must fail");
    assert_eq!(err, ManufacturingError::Forbidden);
    assert!(retryable(&err));
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = down_port();
    let err = run(port.rework_order("ord1", 5, "rework defects", None, "key-rework-1004"))
        .expect_err("down must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-rework-1004"));
    let (port, rec) = ok_port("{}");
    let err = run(port.rework_order("ord1", 0, "rework defects", None, "key-rework-1005"))
        .expect_err("zero version must fail locally");
    assert_eq!(
        err,
        ManufacturingError::Invalid("reload the work order before continuing".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_complete_order_operation_write_paths() {
    let operation = op_draft();
    let (port, rec) = ok_port(
        r#"{"data":{"id":"ord1","status":"in_progress","version":4,"journalId":null},"context":{}}"#,
    );
    let done = run(port.complete_order_operation(
        "ord1",
        3,
        "mixing done",
        None,
        &operation,
        "key-complete-1001",
    ))
    .expect("complete order operation");
    assert_eq!(done.id, "ord1");
    assert_eq!(done.status, "in_progress");
    assert_eq!(done.version, 4);
    assert_eq!(done.journal_id, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].0.starts_with("POST "));
    assert!(calls[0].0.contains(r#""entity":"order""#));
    assert!(calls[0].0.contains(r#""action":"complete-operation""#));
    assert!(calls[0].0.contains(r#""operationId":"op1""#));
    assert!(calls[0].0.contains(r#""laborMinutes":45"#));
    assert!(calls[0].0.contains(r#""machineMinutes":60"#));
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/production"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-complete-1001"));
    let (port, rec) = err_port(422, "VALIDATION", "operation already completed");
    let err = run(port.complete_order_operation(
        "ord1",
        3,
        "mixing done",
        None,
        &operation,
        "key-complete-1002",
    ))
    .expect_err("422 must fail");
    assert_eq!(
        err,
        ManufacturingError::Invalid("operation already completed".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = err_port(403, "FORBIDDEN", "No access");
    let err = run(port.complete_order_operation(
        "ord1",
        3,
        "mixing done",
        None,
        &operation,
        "key-complete-1003",
    ))
    .expect_err("403 must fail");
    assert_eq!(err, ManufacturingError::Forbidden);
    assert!(retryable(&err));
    assert_eq!(rec.calls().len(), 1);
    let (port, rec) = down_port();
    let err = run(port.complete_order_operation(
        "ord1",
        3,
        "mixing done",
        None,
        &operation,
        "key-complete-1004",
    ))
    .expect_err("down must fail");
    assert_eq!(
        err,
        ManufacturingError::Unavailable("connection refused".to_owned())
    );
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some("key-complete-1004"));
    let bad = CompleteOperation {
        operation_id: "".to_owned(),
        labor_minutes: 45,
        machine_minutes: 60,
    };
    let (port, rec) = ok_port("{}");
    let err = run(port.complete_order_operation(
        "ord1",
        3,
        "mixing done",
        None,
        &bad,
        "key-complete-1005",
    ))
    .expect_err("empty operation id must fail locally");
    assert_eq!(
        err,
        ManufacturingError::Invalid(
            "give the routing operation and nonnegative labor and machine minutes".to_owned()
        )
    );
    assert!(rec.calls().is_empty());
}
