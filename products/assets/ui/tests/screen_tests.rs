use std::collections::BTreeMap;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_assets_product_ui::port::{
    AccountOption, Asset, AssetDetailView, AssetEvent, AssetPage, AssetWorkspaceView, AssetsError,
    AssetsPort, ChartOption, CompleteRequest, ConditionRequest, Consumption, CreatePlanRequest,
    CreateRequest, CreateWorkRequest, DimensionOption, DimensionValueOption, DocWithdraw,
    FinanceOption,
    FinancialAccountRequest, FinancialAsset, FinancialChartRequest, FinancialCreateRequest,
    FinancialDecideRequest, FinancialDecisionRequest, FinancialDepreciateRequest,
    FinancialDepreciation, FinancialDetail,
    FinancialDetailView, FinancialDisposal, FinancialDisposalRequest, FinancialEditRequest,
    FinancialEvent, FinancialLink, FinancialPage, FinancialPeriodRequest, FinancialPrerequisites,
    FinancialRateRequest, FinancialRecognizeRequest, Fut, HttpAssetsPort, IssuePartRequest,
    LIST_PAGE_SIZE, LinkFinanceRequest, LinkedFinance, LotAllocation, MaintenanceReference,
    NodeOption, PeriodOption, PersonOption, PlaceRequest, Plan, PlanChangeRequest, PlanDetailView,
    PlanPage, RateOption, RetireOutcome, RetireRequest, RevisePlanRequest, ScheduleRequest,
    SpareLotOption,
    SpareStockOption, Work, WorkAssetOption, WorkChangeRequest, WorkDetail, WorkDetailView,
    WorkPage, WorkWorkspaceView, page_items,
};
use erpx_assets_product_ui::screens::{
    Custody, FinancialIntent, FinancialSetupIntent, PlanIntent, WorkIntent, account_row,
    approve_blocker, asset_event_row, asset_page_rows, asset_pick_after_detail, asset_rows,
    chart_row, complete_input_error,
    condition_blocker, condition_input_error, condition_key, consumption_row, create_blocker,
    create_branches, create_departments, create_finance_options, create_input_error, create_key,
    create_plan_blocker, create_work_blocker, create_work_input_error, custody_assets,
    custody_counts, custody_label, custody_row, datetime_input_text, depreciation_row,
    disposal_blocker, disposal_row, downtime_window, error_line, finance_candidate, finance_card_visible,
    financial_account_input_error, financial_account_label, financial_account_options,
    financial_action_blocker, financial_action_label, financial_asset_input_error,
    financial_chart_input_error, financial_create_blocker, financial_decision_label,
    financial_disposal_input_error, financial_error_line, financial_event_row, financial_key,
    financial_link_row,
    financial_open_periods, financial_period_input_error, financial_pick_after_detail,
    financial_rate_input_error,
    financial_recognize_input_error, financial_row, financial_rows, financial_setup_blocker,
    financial_setup_label, has_next_page, issue_blocker, issue_input_error, link_blocker,
    link_candidates, link_input_error, link_key, linked_register_rows, lot_label,
    maintenance_reference_row, milli_text,
    minor_decimal, money, named_detail, next_shown, period_row, place_blocker, place_input_error,
    place_intent_error, place_key, place_retry_blocked, place_stale_blocker, plan_action_blocker,
    plan_action_label,
    plan_after_status,
    plan_allowed_actions, plan_blocker, plan_is_owner, plan_key, plan_page_rows,
    plan_pick_after_detail, plan_row, plan_rows, plan_save_input_error, port_scope,
    prerequisites_blocker, quantity_milli_of, rate_row, record_id_ok, record_section,
    record_sections, record_unavailable, register_href, register_prompt_detail,
    register_prompt_trusted,
    register_prompt_visible,
    retire_blocker,
    retire_input_error, retire_key, retire_reload_required, retire_renewable, retire_submit,
    retire_submit_blocked, retirement_readback_confirmed, RETIRE_RELOAD_TEXT,
    retry_after_reject, retryable, revise_blocker,
    same_create_financial, same_create_plan, same_create_work, same_financial_intent,
    same_financial_setup_intent, same_plan_intent, same_revise_plan, same_work_intent,
    schedule_input_error, scheduled_label, scheduled_text, selected_asset_detail,
    selected_financial_detail, selected_plan_detail, selected_work_detail,
    shown_count, spare_choice_label,
    spare_choices, spare_lots_for, work_action_blocker, work_action_label, work_after_status,
    work_allowed_actions, work_asset_label, work_blocker, work_can_act, work_datetime_ms,
    work_is_owner, work_key, work_page_rows, work_pick_after_detail, work_reason_error,
    work_rows,
};
use erpx_client::{Context, Transport, TransportResponse};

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
        Err("post is not used by reads".to_owned())
    }

    fn patch(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("patch is not used by reads".to_owned())
    }
}

struct Mock {
    assets: Vec<Asset>,
    work: Vec<Work>,
    plans: Vec<Plan>,
    fail: Option<AssetsError>,
}

impl Mock {
    fn sample() -> Self {
        Self {
            assets: vec![
                Asset {
                    id: "ast1".to_owned(),
                    code: "AST-1".to_owned(),
                    name: "Pump".to_owned(),
                    category: "machinery".to_owned(),
                    cost_minor: 186_400,
                    currency: "THB".to_owned(),
                    condition: "good".to_owned(),
                    state: "in_service".to_owned(),
                    placement: "Bangkok bay 1".to_owned(),
                    custodian: "Nok".to_owned(),
                },
                Asset {
                    id: "ast2".to_owned(),
                    code: "AST-2".to_owned(),
                    name: "Drill".to_owned(),
                    category: "tools".to_owned(),
                    cost_minor: 5_000,
                    currency: "THB".to_owned(),
                    condition: "degraded".to_owned(),
                    state: "registered".to_owned(),
                    placement: String::new(),
                    custodian: String::new(),
                },
            ],
            work: vec![Work {
                id: "w1".to_owned(),
                title: "Fix pump".to_owned(),
                asset_code: "AST-1".to_owned(),
                asset_name: "Pump".to_owned(),
                priority: "high".to_owned(),
                state: "open".to_owned(),
                owner: "Sam".to_owned(),
                scheduled_at: Some(1_735_689_600_000),
            }],
            plans: Vec::new(),
            fail: None,
        }
    }
}

impl AssetsPort for Mock {
    fn list_assets<'a>(&'a self) -> Fut<'a, AssetPage> {
        let page = AssetPage {
            items: self.assets.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_asset<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Asset>> {
        let found = self.assets.iter().find(|ast| ast.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_work<'a>(&'a self) -> Fut<'a, WorkPage> {
        let page = WorkPage {
            items: self.work.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_work<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Work>> {
        let found = self.work.iter().find(|wrk| wrk.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_plans<'a>(&'a self) -> Fut<'a, PlanPage> {
        let page = PlanPage {
            items: self.plans.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }
}

#[test]
fn mock_asset_list_then_by_id_read() {
    let mock = Mock::sample();
    let page = run(mock.list_assets()).expect("asset page");
    let rows = asset_rows(&page);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "AST-1 · Pump");
    assert_eq!(rows[0].sub, "machinery · in_service");
    assert_eq!(rows[0].amount, "1,864.00 THB");
    let found = run(mock.get_asset("ast2")).expect("asset read");
    assert_eq!(found.map(|ast| ast.code), Some("AST-2".to_owned()));
    let absent = run(mock.get_asset("gone")).expect("missing read");
    assert_eq!(absent, None);
}

#[test]
fn mock_work_list_then_by_id_read() {
    let mock = Mock::sample();
    let page = run(mock.list_work()).expect("work page");
    let rows = work_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Fix pump");
    assert_eq!(rows[0].sub, "AST-1 · Pump · high · open · 2025-01-01 00:00 UTC");
    assert_eq!(rows[0].amount, "");
    let found = run(mock.get_work("w1")).expect("work read");
    assert_eq!(found.map(|wrk| wrk.owner), Some("Sam".to_owned()));
    let absent = run(mock.get_work("nope")).expect("missing read");
    assert_eq!(absent, None);
}

#[test]
fn work_rows_show_scheduled_time_only_when_scheduled() {
    let page = WorkPage {
        items: vec![
            Work {
                id: "w1".to_owned(),
                title: "Fix pump".to_owned(),
                asset_code: "AST-1".to_owned(),
                asset_name: "Pump".to_owned(),
                priority: "high".to_owned(),
                state: "open".to_owned(),
                owner: "Sam".to_owned(),
                scheduled_at: Some(1_735_689_600_000),
            },
            Work {
                id: "w2".to_owned(),
                title: "Inspect seal".to_owned(),
                asset_code: "AST-1".to_owned(),
                asset_name: "Pump".to_owned(),
                priority: "low".to_owned(),
                state: "open".to_owned(),
                owner: String::new(),
                scheduled_at: None,
            },
        ],
    };
    let rows = work_rows(&page);
    assert_eq!(rows[0].sub, "AST-1 · Pump · high · open · 2025-01-01 00:00 UTC");
    assert_eq!(rows[1].sub, "AST-1 · Pump · low · open");
}

#[test]
fn empty_pages_have_no_rows() {
    let assets = AssetPage { items: Vec::new() };
    let work = WorkPage { items: Vec::new() };
    assert!(asset_rows(&assets).is_empty());
    assert!(work_rows(&work).is_empty());
}

#[test]
fn money_formats_minor_units() {
    assert_eq!(money(186_400, "THB"), "1,864.00 THB");
    assert_eq!(money(0, "THB"), "0.00 THB");
    assert_eq!(money(5, ""), "0.05");
    assert_eq!(money(-500, "USD"), "-5.00 USD");
    assert_eq!(money(1_234_567_890, "THB"), "12,345,678.90 THB");
}

#[test]
fn error_lines_and_retry_flags() {
    assert!(error_line(&AssetsError::Unauthorized).contains("Sign-in required"));
    assert!(retryable(&AssetsError::Unauthorized));
    assert!(error_line(&AssetsError::Forbidden).contains("permission"));
    assert!(!error_line(&AssetsError::Forbidden).contains("Sign-in required"));
    assert!(retryable(&AssetsError::Forbidden));
    assert_eq!(
        error_line(&AssetsError::NotFound),
        "That record was not found."
    );
    assert!(!retryable(&AssetsError::NotFound));
    assert_eq!(
        error_line(&AssetsError::Unavailable("down".to_owned())),
        "down"
    );
    assert!(retryable(&AssetsError::Unavailable("down".to_owned())));
    assert!(!retryable(&AssetsError::Invalid("bad".to_owned())));
    assert_eq!(
        error_line(&AssetsError::Conflict("Stale version.".to_owned())),
        "Stale version. Refresh to load the current record, then try again."
    );
    assert!(retryable(&AssetsError::Conflict("Stale version.".to_owned())));
}

#[test]
fn mock_failure_surfaces_error() {
    let mut mock = Mock::sample();
    mock.fail = Some(AssetsError::Unavailable("down".to_owned()));
    let err = run(mock.list_assets()).expect_err("page must fail");
    assert_eq!(err, AssetsError::Unavailable("down".to_owned()));
}

fn ctx() -> Context {
    Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context")
}

fn http(transport: Rec) -> HttpAssetsPort<Rec> {
    HttpAssetsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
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
fn http_list_assets_request_shape() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[],"canCreate":false},"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_assets()).expect("page");
    assert!(page.items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/assets"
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
fn http_list_assets_parse_page() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[{"id":"ast1","code":"AST-1","name":"Pump","category":"machinery","currency":"THB","cost_minor":186400,"condition":"good","lifecycle_status":"in_service","placement":"Bangkok bay 1","custodian_name":"Nok","custodian_id":"u1"}],"canCreate":true},"context":{}}"#,
    );
    let port = http(rec);
    let page = run(port.list_assets()).expect("page");
    assert_eq!(page.items.len(), 1);
    let ast = &page.items[0];
    assert_eq!(ast.id, "ast1");
    assert_eq!(ast.code, "AST-1");
    assert_eq!(ast.name, "Pump");
    assert_eq!(ast.category, "machinery");
    assert_eq!(ast.cost_minor, 186_400);
    assert_eq!(ast.currency, "THB");
    assert_eq!(ast.condition, "good");
    assert_eq!(ast.state, "in_service");
    assert_eq!(ast.placement, "Bangkok bay 1");
    assert_eq!(ast.custodian, "Nok");
}

#[test]
fn http_list_work_parse_page() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[{"id":"w1","title":"Fix pump","asset_code":"AST-1","asset_name":"Pump","priority":"high","status":"open","owner_name":"Sam","owner_id":"u2","scheduled_at":1735689600000}],"canCreate":true},"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_work()).expect("page");
    assert_eq!(page.items.len(), 1);
    let wrk = &page.items[0];
    assert_eq!(wrk.title, "Fix pump");
    assert_eq!(wrk.asset_code, "AST-1");
    assert_eq!(wrk.asset_name, "Pump");
    assert_eq!(wrk.priority, "high");
    assert_eq!(wrk.state, "open");
    assert_eq!(wrk.owner, "Sam");
    assert_eq!(wrk.scheduled_at, Some(1_735_689_600_000));
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/maintenance"
    );
}

#[test]
fn http_get_asset_parse_detail() {
    let rec = Rec::new(
        200,
        r#"{"data":{"asset":{"id":"ast1","code":"AST-1","name":"Pump","category":"machinery","currency":"THB","cost_minor":186400,"condition":"good","lifecycle_status":"in_service","placement":"Bangkok bay 1","custodian_id":"u1","custodian_name":null},"history":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_asset("ast1")).expect("asset");
    let ast = got.expect("some asset");
    assert_eq!(ast.custodian, "");
    assert_eq!(ast.cost_minor, 186_400);
    assert_eq!(ast.state, "in_service");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/assets?id=ast1"
    );
}

#[test]
fn http_get_work_parse_detail() {
    let rec = Rec::new(
        200,
        r#"{"data":{"work":{"id":"w1","title":"Fix pump","asset_code":"AST-1","asset_name":"Pump","priority":"high","status":"in_progress","owner_id":"u2","owner_name":null,"scheduled_at":null},"history":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_work("w1")).expect("work");
    let wrk = got.expect("some work");
    assert_eq!(wrk.state, "in_progress");
    assert_eq!(wrk.owner, "");
    assert_eq!(wrk.scheduled_at, None);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/maintenance?id=w1"
    );
}

#[test]
fn http_unauthorized_and_forbidden_map_distinctly() {
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.list_assets()).expect_err("must be unauthorized");
    assert_eq!(err, AssetsError::Unauthorized);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.get_work("w1")).expect_err("must be forbidden");
    assert_eq!(err, AssetsError::Forbidden);
}

#[test]
fn http_not_found_detail_is_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"ASSET_NOT_FOUND","message":"Asset not found in this scope."}}"#,
    ));
    assert_eq!(run(port.get_asset("ast9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"MAINTENANCE_WORK_NOT_FOUND","message":"Maintenance work order not found in this scope."}}"#,
    ));
    assert_eq!(run(port.get_work("w9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"gone"}}"#,
    ));
    let err = run(port.list_work()).expect_err("list 404 must fail");
    assert_eq!(err, AssetsError::Unavailable("gone".to_owned()));
}

#[test]
fn http_unavailable_on_transport_and_server_errors() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_work()).expect_err("must be unavailable");
    assert_eq!(
        err,
        AssetsError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"NATIVE_ASSETS_UNAVAILABLE","message":"The asset register is unavailable."}}"#,
    ));
    let err = run(port.list_assets()).expect_err("must be unavailable");
    assert_eq!(
        err,
        AssetsError::Unavailable("The asset register is unavailable.".to_owned())
    );
}

#[test]
fn http_validation_errors_stay_local() {
    let rec = Rec::new(200, "{}");
    let port = HttpAssetsPort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    let err = run(port.list_assets()).expect_err("empty slug must fail");
    assert_eq!(
        err,
        AssetsError::Invalid("holding slug is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = http(Rec::new(200, "{}"));
    let err = run(port.get_asset("")).expect_err("empty id must fail");
    assert_eq!(err, AssetsError::Invalid("asset id is required".to_owned()));
    let err = run(port.get_work("")).expect_err("empty id must fail");
    assert_eq!(err, AssetsError::Invalid("work id is required".to_owned()));
}

#[test]
fn http_generic_404_detail_is_error_not_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    assert_eq!(
        run(port.get_asset("ast9")).expect_err("generic 404 must fail"),
        AssetsError::Unavailable("Not found.".to_owned())
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    assert_eq!(
        run(port.get_work("w9")).expect_err("generic 404 must fail"),
        AssetsError::Unavailable("Not found.".to_owned())
    );
    let port = http(Rec::new(404, "{}"));
    assert_eq!(
        run(port.get_asset("ast9")).expect_err("codeless 404 must fail"),
        AssetsError::Unavailable("http 404".to_owned())
    );
}

#[test]
fn http_record_missing_404_is_none_without_error_surface() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"ASSET_NOT_FOUND","message":"Asset not found in this scope."}}"#,
    ));
    assert_eq!(run(port.get_asset("ast9")).expect("asset read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"ASSET_NOT_FOUND","message":"Asset not found in this scope."}}"#,
    ));
    assert_eq!(
        run(port.get_asset_detail("ast9")).expect("asset detail read"),
        None
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"MAINTENANCE_WORK_NOT_FOUND","message":"Maintenance work order not found in this scope."}}"#,
    ));
    assert_eq!(run(port.get_work("w9")).expect("work read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"MAINTENANCE_WORK_NOT_FOUND","message":"Maintenance work order not found in this scope."}}"#,
    ));
    assert_eq!(
        run(port.get_work_detail("w9")).expect("work detail read"),
        None
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"MAINTENANCE_PLAN_NOT_FOUND","message":"Preventive plan not found in this scope."}}"#,
    ));
    assert_eq!(
        run(port.get_plan_detail("plan9")).expect("plan detail read"),
        None
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"ASSET_NOT_FOUND","message":"Asset not found."}}"#,
    ));
    assert_eq!(
        run(port.get_financial_detail("fa9")).expect("financial read"),
        None
    );
}

#[test]
fn http_route_down_404_is_visible_error_never_empty_list() {
    let generic = |code: &str, message: &str| {
        http(Rec::new(
            404,
            &format!(r#"{{"error":{{"code":"{code}","message":"{message}"}}}}"#),
        ))
    };
    let err = run(generic("NOT_FOUND", "Not found.").list_assets())
        .expect_err("asset list route-down 404 must fail");
    assert_eq!(err, AssetsError::Unavailable("Not found.".to_owned()));
    assert_eq!(error_line(&err), "Not found.");
    assert!(retryable(&err));
    let err = run(generic("NOT_FOUND", "Not found.").list_work())
        .expect_err("work list route-down 404 must fail");
    assert_eq!(err, AssetsError::Unavailable("Not found.".to_owned()));
    let err = run(generic("NOT_FOUND", "Not found.").list_plans())
        .expect_err("plan list route-down 404 must fail");
    assert_eq!(err, AssetsError::Unavailable("Not found.".to_owned()));
    let err = run(generic("NOT_FOUND", "Not found.").get_workspace())
        .expect_err("asset workspace route-down 404 must fail");
    assert_eq!(err, AssetsError::Unavailable("Not found.".to_owned()));
    let err = run(generic("NOT_FOUND", "Not found.").get_work_workspace())
        .expect_err("work workspace route-down 404 must fail");
    assert_eq!(err, AssetsError::Unavailable("Not found.".to_owned()));
    let err = run(generic("NOT_FOUND", "Not found.").list_financial())
        .expect_err("financial list route-down 404 must fail");
    assert_eq!(err, AssetsError::Unavailable("Not found.".to_owned()));
    let port = http(Rec::new(404, "<html>not found</html>"));
    let err = run(port.list_assets()).expect_err("codeless route-down 404 must fail");
    assert_eq!(err, AssetsError::Unavailable("http 404".to_owned()));
    assert!(retryable(&err));
    let err = run(generic("NOT_FOUND", "Not found.").get_work_detail("w9"))
        .expect_err("generic 404 work detail must fail");
    assert_eq!(err, AssetsError::Unavailable("Not found.".to_owned()));
    let err = run(generic(
        "MAINTENANCE_PLAN_NOT_FOUND",
        "Preventive plan not found in this scope.",
    )
    .get_asset("ast9"))
    .expect_err("cross-code 404 asset read must fail");
    assert_eq!(
        err,
        AssetsError::Unavailable("Preventive plan not found in this scope.".to_owned())
    );
    let err = run(generic("ASSET_NOT_FOUND", "Asset not found in this scope.").list_assets())
        .expect_err("record-coded list 404 must fail distinctly");
    assert_eq!(err, AssetsError::NotFound);
    assert_eq!(error_line(&err), "That record was not found.");
    assert!(!retryable(&err));
}

#[test]
fn http_denied_lists_are_errors_not_empty_pages() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.list_assets()).expect_err("denied asset list must fail"),
        AssetsError::Forbidden
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.list_work()).expect_err("denied work list must fail"),
        AssetsError::Forbidden
    );
}

#[test]
fn http_missing_list_key_is_unavailable_not_empty() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"canCreate":false},"context":{}}"#,
    ));
    assert_eq!(
        run(port.list_assets()).expect_err("missing asset list must fail"),
        AssetsError::Unavailable("missing asset list".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"canCreate":false},"context":{}}"#,
    ));
    assert_eq!(
        run(port.list_work()).expect_err("missing work list must fail"),
        AssetsError::Unavailable("missing work list".to_owned())
    );
    let port = http(Rec::new(200, r#"{"data":{"items":{}},"context":{}}"#));
    assert!(matches!(
        run(port.list_assets()).expect_err("non-array items must fail"),
        AssetsError::Unavailable(_)
    ));
}

#[test]
fn http_malformed_asset_rows_are_unavailable_not_dropped_or_defaulted() {
    let cases = [
        r#"{"data":{"items":[{"code":"AST-1","name":"Pump","category":"machinery","currency":"THB","cost_minor":1,"condition":"good","lifecycle_status":"in_service","placement":null,"custodian_name":null}]},"context":{}}"#,
        r#"{"data":{"items":[{"id":"ast1","code":"AST-1","name":"Pump","category":"machinery","currency":"THB","condition":"good","lifecycle_status":"in_service","placement":null,"custodian_name":null}]},"context":{}}"#,
        r#"{"data":{"items":[{"id":"ast1","code":"AST-1","name":"Pump","category":"machinery","currency":"THB","costMinor":186400,"condition":"good","lifecycle_status":"in_service","placement":null,"custodian_name":null}]},"context":{}}"#,
        r#"{"data":{"items":[{"id":"ast1","code":"AST-1","name":"Pump","category":"machinery","currency":"THB","cost_minor":186400,"condition":"good","lifecycleStatus":"in_service","placement":null,"custodian_name":null}]},"context":{}}"#,
        r#"{"data":{"items":[{"id":"ast1","code":"AST-1","name":"Pump","category":"machinery","currency":"THB","cost_minor":186400,"condition":"good","lifecycle_status":"in_service","placement":null,"custodianName":"Nok"}]},"context":{}}"#,
        r#"{"data":{"items":[{"id":"ast1","code":"AST-1","name":"Pump","category":"machinery","currency":"THB","cost_minor":186400,"condition":"good","lifecycle_status":"in_service","placement":null}]},"context":{}}"#,
    ];
    for body in cases {
        let port = http(Rec::new(200, body));
        assert_eq!(
            run(port.list_assets()).expect_err("malformed asset row must fail"),
            AssetsError::Unavailable("malformed asset row".to_owned())
        );
    }
}

#[test]
fn http_malformed_work_rows_are_unavailable_not_dropped_or_defaulted() {
    let cases = [
        r#"{"data":{"items":[{"title":"Fix pump","asset_code":"AST-1","asset_name":"Pump","priority":"high","status":"open","owner_name":"Sam","scheduled_at":null}]},"context":{}}"#,
        r#"{"data":{"items":[{"id":"w1","asset_code":"AST-1","asset_name":"Pump","priority":"high","status":"open","owner_name":"Sam","scheduled_at":null}]},"context":{}}"#,
        r#"{"data":{"items":[{"id":"w1","title":"Fix pump","assetCode":"AST-1","asset_name":"Pump","priority":"high","status":"open","owner_name":"Sam","scheduled_at":null}]},"context":{}}"#,
        r#"{"data":{"items":[{"id":"w1","title":"Fix pump","asset_code":"AST-1","asset_name":"Pump","priority":"high","state":"open","owner_name":"Sam","scheduled_at":null}]},"context":{}}"#,
        r#"{"data":{"items":[{"id":"w1","title":"Fix pump","asset_code":"AST-1","asset_name":"Pump","priority":"high","status":"open","owner_id":"u2","scheduled_at":null}]},"context":{}}"#,
        r#"{"data":{"items":[{"id":"w1","title":"Fix pump","asset_code":"AST-1","asset_name":"Pump","priority":"high","status":"open","owner_name":"Sam"}]},"context":{}}"#,
        r#"{"data":{"items":[{"id":"w1","title":"Fix pump","asset_code":"AST-1","asset_name":"Pump","priority":"high","status":"open","owner_name":"Sam","scheduled_at":"soon"}]},"context":{}}"#,
    ];
    for body in cases {
        let port = http(Rec::new(200, body));
        assert_eq!(
            run(port.list_work()).expect_err("malformed work row must fail"),
            AssetsError::Unavailable("malformed work row".to_owned())
        );
    }
}

#[test]
fn http_malformed_detail_is_unavailable_not_none() {
    let port = http(Rec::new(200, r#"{"data":{"items":[]},"context":{}}"#));
    assert_eq!(
        run(port.get_asset("ast1")).expect_err("missing asset detail must fail"),
        AssetsError::Unavailable("missing asset".to_owned())
    );
    let port = http(Rec::new(200, r#"{"data":{"items":[]},"context":{}}"#));
    assert_eq!(
        run(port.get_work("w1")).expect_err("missing work detail must fail"),
        AssetsError::Unavailable("missing work".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"asset":{"id":"ast1","code":"AST-1","name":"Pump","category":"machinery","currency":"THB","cost_minor":1,"condition":"good","lifecycle_status":"in_service","placement":null,"custodian_name":null}},"context":{}}"#,
    ));
    assert_eq!(
        run(port.get_asset("ast9")).expect_err("asset id mismatch must fail"),
        AssetsError::Unavailable("asset id mismatch".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"work":{"id":"w1","title":"Fix pump","asset_code":"AST-1","asset_name":"Pump","priority":"high","status":"open","owner_name":null,"scheduled_at":null}},"context":{}}"#,
    ));
    assert_eq!(
        run(port.get_work("w9")).expect_err("work id mismatch must fail"),
        AssetsError::Unavailable("work id mismatch".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"asset":{"id":"ast1","name":"Pump","category":"machinery","currency":"THB","cost_minor":1,"condition":"good","lifecycle_status":"in_service","placement":null,"custodian_name":null}},"context":{}}"#,
    ));
    assert_eq!(
        run(port.get_asset("ast1")).expect_err("malformed asset detail must fail"),
        AssetsError::Unavailable("malformed asset row".to_owned())
    );
}

#[test]
fn http_null_optional_names_are_empty_not_identifier_fallbacks() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"items":[{"id":"ast1","code":"AST-1","name":"Pump","category":"machinery","currency":"THB","cost_minor":186400,"condition":"good","lifecycle_status":"in_service","placement":null,"custodian_id":"u1","custodian_name":null}]},"context":{}}"#,
    ));
    let page = run(port.list_assets()).expect("asset page");
    assert_eq!(page.items[0].placement, "");
    assert_eq!(page.items[0].custodian, "");
    let port = http(Rec::new(
        200,
        r#"{"data":{"items":[{"id":"w1","title":"Fix pump","asset_code":"AST-1","asset_name":"Pump","priority":"high","status":"open","owner_id":"u2","owner_name":null,"scheduled_at":null}]},"context":{}}"#,
    ));
    let page = run(port.list_work()).expect("work page");
    assert_eq!(page.items[0].owner, "");
    assert_eq!(page.items[0].scheduled_at, None);
}

fn detail_body() -> &'static str {
    r#"{"data":{"asset":{"id":"ast1","code":"AST-1","name":"Pump","category":"machinery","currency":"THB","cost_minor":186400,"condition":"good","lifecycle_status":"in_service","placement":"Bangkok bay 1","custodian_id":"u1","custodian_name":"Nok","version":3,"can_review":true,"finance_asset_id":null,"finance_asset_version":null},"canCreate":true,"canLinkFinance":true,"people":[{"id":"u1","name":"Nok"}],"financeAssets":[{"id":"fin1","asset_number":"FA-1","name":"Pump FA","currency":"THB","cost_minor":186400,"version":2,"status":"in_service","activation_journal_id":"jrn-fin1"}],"actorId":"u9","history":[{"id":"ev3","asset_id":"ast1","version":3,"action":"retire-request","actor_id":"u9","reason":"End of life","condition":"degraded","lifecycle_status":"retirement_pending","placement":"Bangkok bay 1","custodian_id":"u1","created_at":1735689600000}],"maintenance":[],"finance":null},"context":{}}"#
}

#[test]
fn http_get_asset_detail_parse_by_id() {
    let rec = Rec::new(200, detail_body());
    let port = http(rec.clone());
    let got = run(port.get_asset_detail("ast1")).expect("asset detail");
    let view = got.expect("some detail");
    assert_eq!(view.asset.id, "ast1");
    assert_eq!(view.asset.code, "AST-1");
    assert_eq!(view.asset.custodian, "Nok");
    assert_eq!(view.version, 3);
    assert_eq!(view.custodian_id, "u1");
    assert!(view.can_create);
    assert!(view.can_review);
    assert!(view.can_link_finance);
    assert_eq!(view.finance_asset_id, "");
    assert_eq!(view.finance_asset_version, None);
    assert_eq!(view.people.len(), 1);
    assert_eq!(view.people[0].id, "u1");
    assert_eq!(view.people[0].name, "Nok");
    assert_eq!(view.finance_options.len(), 1);
    assert_eq!(view.finance_options[0].id, "fin1");
    assert_eq!(view.finance_options[0].version, 2);
    assert_eq!(view.actor_id, "u9");
    assert_eq!(view.retire_requester, "u9");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/assets?id=ast1"
    );
}

#[test]
fn http_get_asset_detail_semantics() {
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"ASSET_NOT_FOUND","message":"Asset not found in this scope."}}"#,
    );
    let port = http(rec.clone());
    assert_eq!(run(port.get_asset_detail("ast9")).expect("read"), None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/assets?id=ast9"
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    assert_eq!(
        run(port.get_asset_detail("ast9")).expect_err("generic 404 must fail"),
        AssetsError::Unavailable("Not found.".to_owned())
    );
    let port = http(Rec::new(404, "{}"));
    assert_eq!(
        run(port.get_asset_detail("ast9")).expect_err("codeless 404 must fail"),
        AssetsError::Unavailable("http 404".to_owned())
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.get_asset_detail("ast1")).expect_err("denied detail must fail"),
        AssetsError::Forbidden
    );
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    assert_eq!(
        run(port.get_asset_detail("ast1")).expect_err("unauthenticated detail must fail"),
        AssetsError::Unauthorized
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_asset_detail("ast1")).expect_err("down detail read must fail"),
        AssetsError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"NATIVE_ASSETS_UNAVAILABLE","message":"The asset register is unavailable."}}"#,
    ));
    assert_eq!(
        run(port.get_asset_detail("ast1")).expect_err("server detail read must fail"),
        AssetsError::Unavailable("The asset register is unavailable.".to_owned())
    );
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_asset_detail("")).expect_err("empty id must fail"),
        AssetsError::Invalid("asset id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_get_asset_detail_malformed_is_unavailable_not_none() {
    let cases: [(&str, &str); 4] = [
        (
            r#"{"data":{"asset":{"id":"ast1","code":"AST-1","name":"Pump","category":"machinery","currency":"THB","cost_minor":186400,"condition":"good","lifecycle_status":"in_service","placement":null,"custodian_id":"u1","custodian_name":null,"version":3,"can_review":true,"finance_asset_id":null,"finance_asset_version":null},"canCreate":true,"canLinkFinance":true,"financeAssets":[],"actorId":"u9","history":[]},"context":{}}"#,
            "missing people list",
        ),
        (
            r#"{"data":{"asset":{"id":"ast1","code":"AST-1","name":"Pump","category":"machinery","currency":"THB","cost_minor":186400,"condition":"good","lifecycle_status":"in_service","placement":null,"custodian_id":"u1","custodian_name":null,"version":3,"can_review":true,"finance_asset_id":null,"finance_asset_version":null},"canCreate":true,"canLinkFinance":true,"people":[],"actorId":"u9","history":[]},"context":{}}"#,
            "missing finance asset list",
        ),
        (
            r#"{"data":{"asset":{"id":"ast1","code":"AST-1","name":"Pump","category":"machinery","currency":"THB","cost_minor":186400,"condition":"good","lifecycle_status":"in_service","placement":null,"custodian_id":"u1","custodian_name":null,"can_review":true,"finance_asset_id":null,"finance_asset_version":null},"canCreate":true,"canLinkFinance":true,"people":[],"financeAssets":[],"actorId":"u9","history":[]},"context":{}}"#,
            "malformed asset row",
        ),
        (
            r#"{"data":{"asset":{"id":"ast1","code":"AST-1","name":"Pump","category":"machinery","currency":"THB","cost_minor":186400,"condition":"good","lifecycle_status":"in_service","placement":null,"custodian_id":"u1","custodian_name":null,"version":3,"can_review":true,"finance_asset_id":null,"finance_asset_version":null},"canCreate":true,"canLinkFinance":true,"people":[],"financeAssets":[{"id":"fin1","asset_number":"FA-1","name":"Pump FA","currency":"THB","cost_minor":186400,"version":0,"status":"in_service"}],"actorId":"u9","history":[]},"context":{}}"#,
            "malformed finance asset row",
        ),
    ];
    for (body, message) in cases {
        let port = http(Rec::new(200, body));
        assert_eq!(
            run(port.get_asset_detail("ast1")).expect_err("malformed detail must fail"),
            AssetsError::Unavailable(message.to_owned())
        );
    }
    let port = http(Rec::new(200, detail_body()));
    assert_eq!(
        run(port.get_asset_detail("ast9")).expect_err("detail id mismatch must fail"),
        AssetsError::Unavailable("asset id mismatch".to_owned())
    );
}

fn sections_body(history: &str, maintenance: &str, finance: &str) -> String {
    let template = r#"{"data":{"asset":{"id":"ast1","code":"AST-1","name":"Pump","category":"machinery","currency":"THB","cost_minor":186400,"condition":"good","lifecycle_status":"in_service","placement":"Bangkok bay 1","custodian_id":"u1","custodian_name":"Nok","version":3,"can_review":true,"finance_asset_id":"fin1","finance_asset_version":2},"canCreate":true,"canLinkFinance":true,"people":[{"id":"u1","name":"Nok"}],"financeAssets":[],"actorId":"u9","history":__HISTORY__,"maintenance":__MAINTENANCE__,"finance":__FINANCE__},"context":{}}"#;
    template
        .replace("__HISTORY__", history)
        .replace("__MAINTENANCE__", maintenance)
        .replace("__FINANCE__", finance)
}

fn populated_history() -> &'static str {
    r#"[{"id":"ev1","asset_id":"ast1","version":1,"action":"create","actor_id":"u9","reason":"Registered purchase","condition":"good","lifecycle_status":"registered","placement":null,"custodian_id":null,"created_at":1735680000000},{"id":"ev2","asset_id":"ast1","version":2,"action":"place","actor_id":"u9","reason":"Placed in Bangkok bay 1","condition":"good","lifecycle_status":"in_service","placement":"Bangkok bay 1","custodian_id":"u1","created_at":1735683600000},{"id":"ev3","asset_id":"ast1","version":3,"action":"condition","actor_id":"u1","reason":"Seal worn","condition":"degraded","lifecycle_status":"in_service","placement":"Bangkok bay 1","custodian_id":"u1","created_at":1735687200000},{"id":"ev4","asset_id":"ast1","version":4,"action":"retire-request","actor_id":"u9","reason":"End of life","condition":"degraded","lifecycle_status":"retirement_pending","placement":"Bangkok bay 1","custodian_id":"u1","created_at":1735689600000}]"#
}

fn populated_maintenance() -> &'static str {
    r#"[{"id":"w1","title":"Fix pump seal","status":"completed","priority":"high","owner_id":"u2","scheduled_at":1735689600000,"version":4}]"#
}

fn populated_finance() -> &'static str {
    r#"{"id":"fin1","asset_number":"FA-1","name":"Pump FA","status":"in_service","currency":"THB","cost_minor":186400,"accumulated_depreciation_minor":93100,"version":2,"activation_journal_id":"jrn-fin1","has_posted_disposal":false}"#
}

#[test]
fn http_get_asset_detail_sections_parse_populated() {
    let body = sections_body(
        populated_history(),
        populated_maintenance(),
        populated_finance(),
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let view = run(port.get_asset_detail("ast1"))
        .expect("populated detail")
        .expect("some detail");
    assert_eq!(view.history.len(), 4);
    assert_eq!(view.history[0].id, "ev1");
    assert_eq!(view.history[0].action, "create");
    assert_eq!(view.history[0].placement, None);
    assert_eq!(view.history[1].id, "ev2");
    assert_eq!(view.history[1].action, "place");
    assert_eq!(view.history[1].placement.as_deref(), Some("Bangkok bay 1"));
    assert_eq!(view.history[1].custodian_id.as_deref(), Some("u1"));
    assert_eq!(view.history[1].lifecycle_status, "in_service");
    assert_eq!(view.history[2].id, "ev3");
    assert_eq!(view.history[2].action, "condition");
    assert_eq!(view.history[2].condition, "degraded");
    assert_eq!(view.history[2].reason, "Seal worn");
    assert_eq!(view.history[2].lifecycle_status, "in_service");
    assert_eq!(view.history[3].version, 4);
    assert_eq!(view.history[3].action, "retire-request");
    assert_eq!(view.history[3].reason, "End of life");
    assert_eq!(view.history[3].lifecycle_status, "retirement_pending");
    assert_eq!(view.retire_requester, "u9");
    assert_eq!(view.maintenance.len(), 1);
    assert_eq!(view.maintenance[0].id, "w1");
    assert_eq!(view.maintenance[0].title, "Fix pump seal");
    assert_eq!(view.maintenance[0].status, "completed");
    assert_eq!(view.maintenance[0].scheduled_at, Some(1_735_689_600_000));
    assert_eq!(view.maintenance[0].version, 4);
    let finance = view.linked_finance.as_ref().expect("linked finance");
    assert_eq!(finance.id, "fin1");
    assert_eq!(finance.asset_number, "FA-1");
    assert_eq!(finance.name.as_deref(), Some("Pump FA"));
    assert_eq!(finance.status, "in_service");
    assert_eq!(finance.cost_minor, 186_400);
    assert_eq!(finance.accumulated_depreciation_minor, Some(93_100));
    assert_eq!(finance.version, 2);
    assert!(finance_card_visible(&view));
    let history_row = asset_event_row(&view.history[3]);
    assert_eq!(history_row.id, "ev4");
    assert_eq!(history_row.title, "Version 4 · retire-request");
    assert!(history_row.sub.contains("End of life"));
    assert!(history_row.sub.contains("degraded"));
    let maintenance_row = maintenance_reference_row(&view.maintenance[0]);
    assert_eq!(maintenance_row.id, "w1");
    assert_eq!(maintenance_row.title, "Fix pump seal");
    assert!(maintenance_row.sub.contains("completed"));
    assert!(maintenance_row.sub.contains("high"));
    assert!(!maintenance_row.amount.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
}

#[test]
fn http_get_asset_detail_sections_malformed_fail_closed() {
    let good_history = populated_history();
    let good_maintenance = populated_maintenance();
    let good_finance = populated_finance();
    let cases: Vec<(String, &str)> = vec![
        (
            sections_body("null", good_maintenance, good_finance),
            "missing asset history list",
        ),
        (
            sections_body(
                r#"[{"id":"ev1","asset_id":"ast1","version":0,"action":"create","actor_id":"u9","reason":"Registered purchase","condition":"good","lifecycle_status":"registered","placement":null,"custodian_id":null,"created_at":1735680000000}]"#,
                good_maintenance,
                good_finance,
            ),
            "malformed asset event row",
        ),
        (
            sections_body(
                r#"[{"id":"ev1","asset_id":"ast1","version":1,"action":"create","actor_id":"u9","condition":"good","lifecycle_status":"registered","placement":null,"custodian_id":null,"created_at":1735680000000}]"#,
                good_maintenance,
                good_finance,
            ),
            "malformed asset event row",
        ),
        (
            sections_body(
                r#"[{"id":"ev1","asset_id":"ast2","version":1,"action":"create","actor_id":"u9","reason":"Registered purchase","condition":"good","lifecycle_status":"registered","placement":null,"custodian_id":null,"created_at":1735680000000}]"#,
                good_maintenance,
                good_finance,
            ),
            "asset history asset mismatch",
        ),
        (
            sections_body(good_history, "null", good_finance),
            "missing maintenance list",
        ),
        (
            sections_body(
                good_history,
                r#"[{"id":"w1","title":"Fix pump seal","status":"completed","priority":"high","owner_id":"u2","scheduled_at":null,"version":0}]"#,
                good_finance,
            ),
            "malformed maintenance reference row",
        ),
        (
            sections_body(
                good_history,
                good_maintenance,
                r#"{"id":"fin2","asset_number":"FA-2","name":null,"status":"in_service","currency":"THB","cost_minor":186400,"accumulated_depreciation_minor":null,"version":2,"activation_journal_id":"jrn-fin2","has_posted_disposal":false}"#,
            ),
            "linked finance asset mismatch",
        ),
        (
            sections_body(
                good_history,
                good_maintenance,
                r#"{"id":"fin1","asset_number":"FA-1","name":null,"status":"in_service","currency":"THB","accumulated_depreciation_minor":null,"version":2}"#,
            ),
            "malformed finance asset row",
        ),
        (
            sections_body(good_history, good_maintenance, "\"fin1\""),
            "malformed finance asset row",
        ),
    ];
    for (body, message) in cases {
        let port = http(Rec::new(200, &body));
        assert_eq!(
            run(port.get_asset_detail("ast1")).expect_err("malformed sections must fail closed"),
            AssetsError::Unavailable(message.to_owned())
        );
    }
    let missing_finance = sections_body(good_history, good_maintenance, good_finance)
        .replace("\"finance\":{", "\"financeX\":{");
    let port = http(Rec::new(200, &missing_finance));
    assert_eq!(
        run(port.get_asset_detail("ast1")).expect_err("missing finance must fail"),
        AssetsError::Unavailable("missing finance asset".to_owned())
    );
}

#[test]
fn http_get_asset_detail_sections_decodes_has_posted_disposal() {
    fn finance(status: &str, disposal: &str) -> String {
        format!(
            r#"{{"id":"fin1","asset_number":"FA-1","name":"Pump FA","status":"{status}","currency":"THB","cost_minor":186400,"accumulated_depreciation_minor":93100,"version":2,"activation_journal_id":"jrn-fin1","has_posted_disposal":{disposal}}}"#
        )
    }
    fn decode(finance: &str) -> AssetDetailView {
        let body = sections_body(populated_history(), populated_maintenance(), finance);
        let port = http(Rec::new(200, &body));
        run(port.get_asset_detail("ast1"))
            .expect("detail read")
            .expect("some detail")
    }
    fn approvable(view: &mut AssetDetailView) {
        view.asset.state = "retirement_pending".to_owned();
        view.actor_id = "u7".to_owned();
    }
    let mut retired_posted = decode(&finance("retired", "true"));
    let linked = retired_posted
        .linked_finance
        .as_ref()
        .expect("linked finance");
    assert_eq!(linked.status, "retired");
    assert!(linked.has_posted_disposal);
    approvable(&mut retired_posted);
    assert_eq!(approve_blocker(&retired_posted), None);
    for (status, disposal) in [("retired", "false"), ("in_service", "false")] {
        let mut view = decode(&finance(status, disposal));
        let linked = view.linked_finance.as_ref().expect("linked finance");
        assert_eq!(linked.status, status);
        assert!(!linked.has_posted_disposal);
        approvable(&mut view);
        assert!(
            approve_blocker(&view)
                .expect("disposal not posted in decoded finance row")
                .contains("post the linked asset disposal")
        );
    }
    let malformed_cases = [
        finance("in_service", "true"),
        finance("retirement_pending", "true"),
        finance("", "false"),
        finance("retired", "\"true\""),
        finance("retired", "null"),
        finance("retired", "1"),
        r#"{"id":"fin1","asset_number":"FA-1","name":"Pump FA","status":"retired","currency":"THB","cost_minor":186400,"accumulated_depreciation_minor":93100,"version":2,"activation_journal_id":"jrn-fin1"}"#
            .to_owned(),
    ];
    for finance_row in malformed_cases {
        let body = sections_body(populated_history(), populated_maintenance(), &finance_row);
        let port = http(Rec::new(200, &body));
        assert_eq!(
            run(port.get_asset_detail("ast1"))
                .expect_err("malformed has_posted_disposal row must fail closed"),
            AssetsError::Unavailable("malformed finance asset row".to_owned())
        );
    }
}

#[test]
fn http_get_asset_detail_sections_forbidden_and_replay() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.get_asset_detail("ast1")).expect_err("denied sections must fail"),
        AssetsError::Forbidden
    );
    let body = sections_body(
        populated_history(),
        populated_maintenance(),
        populated_finance(),
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let first = run(port.get_asset_detail("ast1")).expect("first read");
    let second = run(port.get_asset_detail("ast1")).expect("replayed read");
    assert_eq!(first, second);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls.iter().all(|call| call.0 == "GET"));
    assert_eq!(calls[0].1, calls[1].1);
}

#[test]
fn http_asset_detail_after_role_downgrade_hides_stale_detail() {
    let picked = Some("ast1".to_owned());
    let port = http(Rec::new(200, detail_body()));
    let authorized = Ok(run(port.get_asset_detail("ast1")).expect("authorized detail read"));
    assert_eq!(
        selected_asset_detail(&picked, Some(&authorized)).map(|view| view.asset.id.as_str()),
        Some("ast1")
    );
    assert_eq!(asset_pick_after_detail(&picked, Some(&authorized)), picked);
    let downgraded_port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let downgraded_error = run(downgraded_port.get_asset_detail("ast1"))
        .expect_err("detail read after role downgrade must fail");
    assert_eq!(downgraded_error, AssetsError::Forbidden);
    assert!(record_unavailable(&downgraded_error));
    let downgraded = Err(downgraded_error);
    assert!(selected_asset_detail(&picked, Some(&downgraded)).is_none());
    assert_eq!(asset_pick_after_detail(&picked, Some(&downgraded)), None);
    let signed_out_port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let signed_out_error = run(signed_out_port.get_asset_detail("ast1"))
        .expect_err("detail read after sign-out must fail");
    assert_eq!(signed_out_error, AssetsError::Unauthorized);
    assert!(!record_unavailable(&signed_out_error));
    let signed_out = Err(signed_out_error);
    assert!(selected_asset_detail(&picked, Some(&signed_out)).is_none());
    assert_eq!(asset_pick_after_detail(&picked, Some(&signed_out)), picked);
}

#[test]
fn standalone_asset_record_hides_substituted_asset_from_saved_link() {
    let linked = Some("ast-9".to_owned());
    let substituted = Ok(Some(sample_detail()));
    assert!(selected_asset_detail(&linked, Some(&substituted)).is_none());
    let mut matching = sample_detail();
    matching.asset.id = "ast-9".to_owned();
    let matching = Ok(Some(matching));
    assert_eq!(
        selected_asset_detail(&linked, Some(&matching)).map(|view| view.asset.id.as_str()),
        Some("ast-9")
    );
}

#[test]
fn asset_detail_section_rows_and_finance_gate() {
    let mut view = sample_detail();
    assert!(view.history.is_empty());
    assert!(view.maintenance.is_empty());
    assert!(!finance_card_visible(&view));
    view.history.push(AssetEvent {
        id: "ev9".to_owned(),
        asset_id: "ast1".to_owned(),
        version: 2,
        action: "place".to_owned(),
        actor_id: "u9".to_owned(),
        reason: "Installed in bay".to_owned(),
        condition: "good".to_owned(),
        lifecycle_status: "in_service".to_owned(),
        placement: Some("Bangkok bay 1".to_owned()),
        custodian_id: Some("u1".to_owned()),
        created_at: 1_735_689_600_000,
    });
    view.maintenance.push(MaintenanceReference {
        id: "w9".to_owned(),
        title: "Inspect pump".to_owned(),
        status: "open".to_owned(),
        priority: "normal".to_owned(),
        owner_id: "u2".to_owned(),
        scheduled_at: None,
        version: 1,
    });
    assert_eq!(asset_event_row(&view.history[0]).title, "Version 2 · place");
    let row = maintenance_reference_row(&view.maintenance[0]);
    assert_eq!(row.title, "Inspect pump");
    assert_eq!(row.amount, "Not scheduled");
    view.linked_finance = Some(LinkedFinance {
        id: "fin1".to_owned(),
        asset_number: "FA-1".to_owned(),
        name: None,
        status: "in_service".to_owned(),
        currency: "THB".to_owned(),
        cost_minor: 186_400,
        accumulated_depreciation_minor: None,
        version: 2,
        activation_journal_id: Some("jrn-fin1".to_owned()),
        has_posted_disposal: false,
    });
    assert!(finance_card_visible(&view));
}

#[test]
fn http_by_id_denied_and_down_are_errors_not_none() {
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    );
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_asset("ast1")).expect_err("denied asset read must fail"),
        AssetsError::Forbidden
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/assets?id=ast1"
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_asset("ast1")).expect_err("down asset read must fail"),
        AssetsError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_work("w1")).expect_err("down work read must fail"),
        AssetsError::Unavailable("connection refused".to_owned())
    );
}

#[test]
fn http_get_workspace_parse() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[{"id":"ast1","code":"AST-1","name":"Pump","category":"machinery","currency":"THB","cost_minor":186400,"condition":"good","lifecycle_status":"in_service","placement":null,"custodian_id":"u1","custodian_name":null}],"canCreate":true,"canLinkFinance":false,"nodes":[{"id":"b1","kind":"branch","display_name":"Bangkok","branch_id":null},{"id":"d1","kind":"department","display_name":"Ops","branch_id":"b1"}],"financeAssets":[{"id":"fin1","asset_number":"FA-1","name":"Pump FA","currency":"THB","cost_minor":186400,"version":2,"status":"in_service","activation_journal_id":"jrn-fin1"}]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let view = run(port.get_workspace()).expect("workspace");
    assert_eq!(view.items.len(), 1);
    assert_eq!(view.items[0].id, "ast1");
    assert!(view.can_create);
    assert!(!view.can_link_finance);
    assert_eq!(view.nodes.len(), 2);
    assert_eq!(view.nodes[0].id, "b1");
    assert_eq!(view.nodes[0].branch_id, None);
    assert_eq!(view.nodes[1].branch_id, Some("b1".to_owned()));
    assert_eq!(view.finance_options.len(), 1);
    assert_eq!(view.finance_options[0].id, "fin1");
    assert_eq!(view.finance_options[0].version, 2);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/assets"
    );
}

#[test]
fn http_get_workspace_unrecognized_finance_candidate_is_listed_not_malformed() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[{"id":"ast1","code":"AST-1","name":"Pump","category":"machinery","currency":"THB","cost_minor":186400,"condition":"good","lifecycle_status":"in_service","placement":null,"custodian_id":"u1","custodian_name":null}],"canCreate":true,"canLinkFinance":true,"nodes":[{"id":"b1","kind":"branch","display_name":"Bangkok","branch_id":null}],"financeAssets":[{"id":"fin-live","asset_number":"FA-LIVE","name":"Live shape","currency":"THB","cost_minor":186400,"version":2,"status":"in_service","activation_journal_id":null}]},"context":{}}"#,
    );
    let port = http(rec);
    let view = run(port.get_workspace()).expect("workspace with unrecognized candidate");
    assert_eq!(view.finance_options.len(), 1);
    assert_eq!(view.finance_options[0].id, "fin-live");
    assert_eq!(view.finance_options[0].status, "in_service");
    assert_eq!(view.finance_options[0].activation_journal_id, None);
    assert!(create_finance_options(&view).is_empty());
}

#[test]
fn http_workspace_denied_and_down_are_errors_not_empty_views() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.get_workspace()).expect_err("denied workspace must fail"),
        AssetsError::Forbidden
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_workspace()).expect_err("down workspace must fail"),
        AssetsError::Unavailable("connection refused".to_owned())
    );
}

#[derive(Clone)]
struct CmdRec {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
    reply: Arc<Result<(u16, String), String>>,
}

impl CmdRec {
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

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for CmdRec {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
            String::new(),
        ));
        Err("reads are not used by command tests".to_owned())
    }

    fn patch(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("patch is not used by command tests".to_owned())
    }

    fn post(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "POST".to_owned(),
            url.to_owned(),
            headers.to_vec(),
            body.to_owned(),
        ));
        match self.reply.as_ref() {
            Ok((status, body)) => Ok(TransportResponse {
                status: *status,
                body: body.clone(),
            }),
            Err(message) => Err(message.clone()),
        }
    }
}

fn cmd_http(transport: CmdRec) -> HttpAssetsPort<CmdRec> {
    HttpAssetsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        transport,
    )
    .with_context(ctx())
}

fn ok_key() -> String {
    "assets-test-key-0001".to_owned()
}

#[derive(Clone)]
struct HistoryRec {
    stage: Arc<Mutex<usize>>,
    log: Arc<Mutex<Vec<(String, String, String)>>>,
    bodies: Vec<String>,
}

impl HistoryRec {
    fn new(bodies: Vec<String>) -> Self {
        Self {
            stage: Arc::new(Mutex::new(0)),
            log: Arc::new(Mutex::new(Vec::new())),
            bodies,
        }
    }

    fn calls(&self) -> Vec<(String, String, String)> {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for HistoryRec {
    fn get(&self, url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log
            .lock()
            .expect("log lock")
            .push(("GET".to_owned(), url.to_owned(), String::new()));
        let stage = *self.stage.lock().expect("stage lock");
        Ok(TransportResponse {
            status: 200,
            body: self.bodies[stage].clone(),
        })
    }

    fn post(
        &self,
        url: &str,
        _headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log
            .lock()
            .expect("log lock")
            .push(("POST".to_owned(), url.to_owned(), body.to_owned()));
        let mut stage = self.stage.lock().expect("stage lock");
        let receipt = if body.contains("\"action\":\"place\"") && *stage == 0 {
            *stage = 1;
            r#"{"data":{"id":"ast1","version":2,"status":"in_service"},"context":{}}"#
        } else if body.contains("\"action\":\"condition\"") && *stage == 1 {
            *stage = 2;
            r#"{"data":{"id":"ast1","version":3,"status":"in_service"},"context":{}}"#
        } else {
            return Err("unexpected asset command".to_owned());
        };
        Ok(TransportResponse {
            status: 200,
            body: receipt.to_owned(),
        })
    }

    fn patch(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("patch is not used by history commands".to_owned())
    }
}

fn chained_detail_body(
    version: i64,
    condition: &str,
    lifecycle: &str,
    placement: Option<&str>,
    custodian: Option<&str>,
    history: &str,
) -> String {
    let placement_json = placement
        .map(|value| format!("\"{value}\""))
        .unwrap_or_else(|| "null".to_owned());
    let custodian_json = custodian
        .map(|value| format!("\"{value}\""))
        .unwrap_or_else(|| "null".to_owned());
    let custodian_name = custodian.map(|_| "\"Nok\"").unwrap_or("null");
    r#"{"data":{"asset":{"id":"ast1","code":"AST-1","name":"Pump","category":"machinery","currency":"THB","cost_minor":186400,"condition":"__CONDITION__","lifecycle_status":"__LIFECYCLE__","placement":__PLACEMENT__,"custodian_id":__CUSTODIAN__,"custodian_name":__CUSTODIAN_NAME__,"version":__VERSION__,"can_review":true,"finance_asset_id":null,"finance_asset_version":null},"canCreate":true,"canLinkFinance":false,"people":[{"id":"u1","name":"Nok"}],"financeAssets":[],"actorId":"u9","history":__HISTORY__,"maintenance":[],"finance":null},"context":{}}"#
        .replace("__CONDITION__", condition)
        .replace("__LIFECYCLE__", lifecycle)
        .replace("__PLACEMENT__", &placement_json)
        .replace("__CUSTODIAN_NAME__", custodian_name)
        .replace("__CUSTODIAN__", &custodian_json)
        .replace("__VERSION__", &version.to_string())
        .replace("__HISTORY__", history)
}

#[test]
fn http_place_condition_then_reread_shows_full_history() {
    let create = r#"{"id":"ev1","asset_id":"ast1","version":1,"action":"create","actor_id":"u9","reason":"Registered purchase","condition":"good","lifecycle_status":"registered","placement":null,"custodian_id":null,"created_at":1735680000000}"#;
    let place = r#"{"id":"ev2","asset_id":"ast1","version":2,"action":"place","actor_id":"u9","reason":"Placed in Bangkok bay 1","condition":"good","lifecycle_status":"in_service","placement":"Bangkok bay 1","custodian_id":"u1","created_at":1735683600000}"#;
    let condition = r#"{"id":"ev3","asset_id":"ast1","version":3,"action":"condition","actor_id":"u1","reason":"Seal worn","condition":"degraded","lifecycle_status":"in_service","placement":"Bangkok bay 1","custodian_id":"u1","created_at":1735687200000}"#;
    let rec = HistoryRec::new(vec![
        chained_detail_body(1, "good", "registered", None, None, &format!("[{create}]")),
        chained_detail_body(
            2,
            "good",
            "in_service",
            Some("Bangkok bay 1"),
            Some("u1"),
            &format!("[{create},{place}]"),
        ),
        chained_detail_body(
            3,
            "degraded",
            "in_service",
            Some("Bangkok bay 1"),
            Some("u1"),
            &format!("[{create},{place},{condition}]"),
        ),
    ]);
    let port = HttpAssetsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        rec.clone(),
    )
    .with_context(ctx());
    let initial = run(port.get_asset_detail("ast1"))
        .expect("initial detail")
        .expect("some detail");
    assert_eq!(initial.version, 1);
    assert_eq!(initial.history.len(), 1);
    assert_eq!(initial.history[0].id, "ev1");
    assert_eq!(initial.history[0].action, "create");
    let place_request = PlaceRequest {
        expected_version: initial.version,
        placement: "Bangkok bay 1".to_owned(),
        custodian_id: "u1".to_owned(),
        reason: "Line needs the pump".to_owned(),
        idempotency_key: ok_key(),
    };
    let placed_outcome = run(port.place_asset("ast1", &place_request)).expect("place outcome");
    assert_eq!(placed_outcome.version, 2);
    assert_eq!(placed_outcome.status, "in_service");
    let placed = run(port.get_asset_detail("ast1"))
        .expect("placed detail")
        .expect("some detail");
    assert_eq!(placed.version, 2);
    assert_eq!(placed.asset.placement, "Bangkok bay 1");
    assert_eq!(
        placed.history.iter().map(|event| event.version).collect::<Vec<_>>(),
        vec![1, 2]
    );
    assert_eq!(placed.history[1].action, "place");
    assert_eq!(placed.history[1].placement.as_deref(), Some("Bangkok bay 1"));
    assert_eq!(placed.history[1].custodian_id.as_deref(), Some("u1"));
    assert_eq!(asset_event_row(&placed.history[1]).title, "Version 2 · place");
    let condition_request = ConditionRequest {
        expected_version: placed.version,
        condition: "degraded".to_owned(),
        reason: "Bearing noise noted".to_owned(),
        idempotency_key: "assets-test-key-0002".to_owned(),
    };
    let conditioned_outcome =
        run(port.record_condition("ast1", &condition_request)).expect("condition outcome");
    assert_eq!(conditioned_outcome.version, 3);
    assert_eq!(conditioned_outcome.status, "in_service");
    let reread = run(port.get_asset_detail("ast1"))
        .expect("reread detail")
        .expect("some detail");
    assert_eq!(reread.version, 3);
    assert_eq!(reread.asset.condition, "degraded");
    assert_eq!(reread.asset.placement, "Bangkok bay 1");
    assert_eq!(
        reread.history.iter().map(|event| event.version).collect::<Vec<_>>(),
        vec![1, 2, 3]
    );
    assert_eq!(
        reread.history.iter().map(|event| event.action.as_str()).collect::<Vec<_>>(),
        vec!["create", "place", "condition"]
    );
    assert_eq!(reread.history[0].id, "ev1");
    assert_eq!(reread.history[0].reason, "Registered purchase");
    assert_eq!(reread.history[2].condition, "degraded");
    assert_eq!(reread.history[2].reason, "Seal worn");
    assert_eq!(asset_event_row(&reread.history[2]).title, "Version 3 · condition");
    assert!(asset_event_row(&reread.history[2]).sub.contains("Seal worn"));
    let calls = rec.calls();
    assert_eq!(
        calls.iter().map(|call| call.0.as_str()).collect::<Vec<_>>(),
        vec!["GET", "POST", "GET", "POST", "GET"]
    );
    assert!(calls[1].2.contains("\"action\":\"place\""));
    assert!(calls[1].2.contains("\"expectedVersion\":1"));
    assert!(calls[3].2.contains("\"action\":\"condition\""));
    assert!(calls[3].2.contains("\"expectedVersion\":2"));
    assert!(calls
        .iter()
        .filter(|call| call.0 == "GET")
        .all(|call| call.1.ends_with("/assets?id=ast1")));
}

#[test]
fn http_place_asset_posts_real_command_and_receipt() {
    let rec = CmdRec::new(
        200,
        r#"{"data":{"id":"ast1","version":4,"status":"in_service"},"context":{}}"#,
    );
    let port = cmd_http(rec.clone());
    let request = PlaceRequest {
        expected_version: 3,
        placement: "Bangkok bay 1".to_owned(),
        custodian_id: "u1".to_owned(),
        reason: "Line needs the pump".to_owned(),
        idempotency_key: ok_key(),
    };
    let outcome = run(port.place_asset("ast1", &request)).expect("place outcome");
    assert_eq!(outcome.id, "ast1");
    assert_eq!(outcome.version, 4);
    assert_eq!(outcome.status, "in_service");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/assets"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("assets-test-key-0001")
    );
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let body: serde_json::Value =
        serde_json::from_str(&calls[0].3).expect("command body must be json");
    assert_eq!(body["id"], "ast1");
    assert_eq!(body["action"], "place");
    assert_eq!(body["expectedVersion"], 3);
    assert_eq!(body["placement"], "Bangkok bay 1");
    assert_eq!(body["custodianId"], "u1");
    assert_eq!(body["reason"], "Line needs the pump");
}

#[test]
fn http_place_asset_validation_stays_local() {
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    let base = PlaceRequest {
        expected_version: 3,
        placement: "Bangkok bay 1".to_owned(),
        custodian_id: "u1".to_owned(),
        reason: "Line needs the pump".to_owned(),
        idempotency_key: ok_key(),
    };
    let mut bad = base.clone();
    bad.custodian_id = String::new();
    assert_eq!(
        run(port.place_asset("ast1", &bad)).expect_err("custodian required"),
        AssetsError::Invalid("Choose a custodian.".to_owned())
    );
    let mut bad = base.clone();
    bad.placement = "x".to_owned();
    assert!(matches!(
        run(port.place_asset("ast1", &bad)).expect_err("placement length"),
        AssetsError::Invalid(_)
    ));
    let mut bad = base.clone();
    bad.expected_version = 0;
    assert!(matches!(
        run(port.place_asset("ast1", &bad)).expect_err("version required"),
        AssetsError::Invalid(_)
    ));
    let mut bad = base;
    bad.idempotency_key = "x".to_owned();
    assert!(matches!(
        run(port.place_asset("ast1", &bad)).expect_err("key required"),
        AssetsError::Invalid(_)
    ));
    assert!(rec.calls().is_empty());
}

#[test]
fn http_retire_request_and_approve_post_distinct_actions() {
    let request = RetireRequest {
        expected_version: 3,
        reason: "End of service life".to_owned(),
        idempotency_key: ok_key(),
    };
    let rec = CmdRec::new(
        200,
        r#"{"data":{"id":"ast1","version":4,"status":"retirement_pending"},"context":{}}"#,
    );
    let port = cmd_http(rec.clone());
    let outcome = run(port.request_retirement("ast1", &request)).expect("retire request");
    assert_eq!(outcome.status, "retirement_pending");
    let calls = rec.calls();
    let body: serde_json::Value = serde_json::from_str(&calls[0].3).expect("retire body");
    assert_eq!(body["action"], "retire-request");
    let rec = CmdRec::new(
        200,
        r#"{"data":{"id":"ast1","version":4,"status":"retired"},"context":{}}"#,
    );
    let port = cmd_http(rec.clone());
    let outcome = run(port.approve_retirement("ast1", &request)).expect("retire approve");
    assert_eq!(outcome.status, "retired");
    let calls = rec.calls();
    let body: serde_json::Value = serde_json::from_str(&calls[0].3).expect("approve body");
    assert_eq!(body["action"], "retire-approve");
    assert_eq!(body["expectedVersion"], 3);
}

#[test]
fn http_retire_receipt_mismatch_and_short_reason_fail() {
    let port = cmd_http(CmdRec::new(
        200,
        r#"{"data":{"id":"ast1","version":4,"status":"retired"},"context":{}}"#,
    ));
    let request = RetireRequest {
        expected_version: 3,
        reason: "End of service life".to_owned(),
        idempotency_key: ok_key(),
    };
    assert_eq!(
        run(port.request_retirement("ast1", &request)).expect_err("status mismatch"),
        AssetsError::Unavailable("asset command receipt mismatch".to_owned())
    );
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    let bad = RetireRequest {
        reason: "no".to_owned(),
        ..request
    };
    assert_eq!(
        run(port.request_retirement("ast1", &bad)).expect_err("short reason"),
        AssetsError::Invalid("Enter a reason between 3 and 2000 characters.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_condition_and_link_finance_post_real_commands() {
    let rec = CmdRec::new(
        200,
        r#"{"data":{"id":"ast1","version":4,"status":"in_service"},"context":{}}"#,
    );
    let port = cmd_http(rec.clone());
    let request = ConditionRequest {
        expected_version: 3,
        condition: "degraded".to_owned(),
        reason: "Bearing noise noted".to_owned(),
        idempotency_key: ok_key(),
    };
    let outcome = run(port.record_condition("ast1", &request)).expect("condition");
    assert_eq!(outcome.version, 4);
    let calls = rec.calls();
    let body: serde_json::Value = serde_json::from_str(&calls[0].3).expect("condition body");
    assert_eq!(body["action"], "condition");
    assert_eq!(body["condition"], "degraded");
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    let bad = ConditionRequest {
        condition: "shiny".to_owned(),
        ..request
    };
    assert!(matches!(
        run(port.record_condition("ast1", &bad)).expect_err("condition enum"),
        AssetsError::Invalid(_)
    ));
    assert!(rec.calls().is_empty());
    let rec = CmdRec::new(
        200,
        r#"{"data":{"id":"ast1","version":4,"status":"in_service"},"context":{}}"#,
    );
    let port = cmd_http(rec.clone());
    let link = LinkFinanceRequest {
        expected_version: 3,
        finance_asset_id: "fin1".to_owned(),
        finance_asset_version: 2,
        reason: "Recognized in Finance".to_owned(),
        idempotency_key: ok_key(),
    };
    let outcome = run(port.link_finance("ast1", &link)).expect("link finance");
    assert_eq!(outcome.status, "in_service");
    let calls = rec.calls();
    let body: serde_json::Value = serde_json::from_str(&calls[0].3).expect("link body");
    assert_eq!(body["action"], "link-finance");
    assert_eq!(body["financeAssetId"], "fin1");
    assert_eq!(body["financeAssetVersion"], 2);
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    let bad = LinkFinanceRequest {
        finance_asset_version: 0,
        ..link
    };
    assert_eq!(
        run(port.link_finance("ast1", &bad)).expect_err("finance version"),
        AssetsError::Invalid("Choose a Finance asset.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_create_asset_posts_real_registration() {
    let key = "assets-create-testkey1";
    let body = format!(
        r#"{{"data":{{"id":"asset-{key}","version":1,"status":"registered","cost":"1250.50","currency":"THB"}},"context":{{}}}}"#
    );
    let rec = CmdRec::new(200, &body);
    let port = cmd_http(rec.clone());
    let request = CreateRequest {
        branch_id: "b1".to_owned(),
        department_id: None,
        code: "AST-9".to_owned(),
        name: "Compressor".to_owned(),
        category: "machinery".to_owned(),
        currency: "THB".to_owned(),
        cost: "1250.50".to_owned(),
        acquired_date: "2026-01-15".to_owned(),
        warranty_end: None,
        finance_asset_id: Some("fin1".to_owned()),
        finance_asset_version: Some(2),
        idempotency_key: key.to_owned(),
    };
    let outcome = run(port.create_asset(&request)).expect("create outcome");
    assert_eq!(outcome.id, format!("asset-{key}"));
    assert_eq!(outcome.version, 1);
    assert_eq!(outcome.status, "registered");
    assert_eq!(outcome.cost, "1250.50");
    assert_eq!(outcome.currency, "THB");
    let calls = rec.calls();
    assert_eq!(calls[0].0, "POST");
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key));
    let sent: serde_json::Value = serde_json::from_str(&calls[0].3).expect("create body");
    assert_eq!(sent["branchId"], "b1");
    assert_eq!(sent["departmentId"], serde_json::Value::Null);
    assert_eq!(sent["code"], "AST-9");
    assert_eq!(sent["currency"], "THB");
    assert_eq!(sent["cost"], "1250.50");
    assert_eq!(sent["acquiredDate"], "2026-01-15");
    assert_eq!(sent["financeAssetId"], "fin1");
    assert_eq!(sent["financeAssetVersion"], 2);
}

#[test]
fn http_create_asset_validation_and_receipt_mismatch_fail_locally() {
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    let base = CreateRequest {
        branch_id: "b1".to_owned(),
        department_id: None,
        code: "AST-9".to_owned(),
        name: "Compressor".to_owned(),
        category: "machinery".to_owned(),
        currency: "THB".to_owned(),
        cost: "12.3456789012345".to_owned(),
        acquired_date: "2026-02-30".to_owned(),
        warranty_end: None,
        finance_asset_id: None,
        finance_asset_version: None,
        idempotency_key: "assets-create-testkey1".to_owned(),
    };
    assert_eq!(
        run(port.create_asset(&base)).expect_err("cost scale"),
        AssetsError::Invalid("Enter a valid acquisition cost.".to_owned())
    );
    let bad_date = CreateRequest {
        cost: "10.00".to_owned(),
        ..base.clone()
    };
    assert_eq!(
        run(port.create_asset(&bad_date)).expect_err("real date"),
        AssetsError::Invalid("Enter a real date in YYYY-MM-DD form.".to_owned())
    );
    let orphan_finance = CreateRequest {
        cost: "10.00".to_owned(),
        acquired_date: "2026-01-15".to_owned(),
        finance_asset_version: Some(2),
        ..base.clone()
    };
    assert_eq!(
        run(port.create_asset(&orphan_finance)).expect_err("finance pairing"),
        AssetsError::Invalid("Choose a Finance asset.".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = cmd_http(CmdRec::new(
        200,
        r#"{"data":{"id":"asset-other","version":1,"status":"registered","cost":"10.00","currency":"THB"},"context":{}}"#,
    ));
    let good = CreateRequest {
        cost: "10.00".to_owned(),
        acquired_date: "2026-01-15".to_owned(),
        ..base
    };
    assert_eq!(
        run(port.create_asset(&good)).expect_err("receipt mismatch"),
        AssetsError::Unavailable("asset command receipt mismatch".to_owned())
    );
}

#[test]
fn http_command_errors_map_by_status() {
    let request = RetireRequest {
        expected_version: 3,
        reason: "End of service life".to_owned(),
        idempotency_key: ok_key(),
    };
    let port = cmd_http(CmdRec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.request_retirement("ast1", &request)).expect_err("denied command"),
        AssetsError::Forbidden
    );
    let port = cmd_http(CmdRec::new(
        409,
        r#"{"error":{"code":"VERSION_CONFLICT","message":"Stale version."}}"#,
    ));
    let err = run(port.request_retirement("ast1", &request)).expect_err("conflict command");
    assert!(
        matches!(err, AssetsError::Conflict(ref message) if message.contains("Stale version"))
    );
    assert!(!matches!(err, AssetsError::Invalid(_)));
    assert!(
        error_line(&err).contains("Refresh to load the current record"),
        "conflict copy must direct a refresh"
    );
    let port = cmd_http(CmdRec::new(
        503,
        r#"{"error":{"code":"NATIVE_ASSETS_UNAVAILABLE","message":"The asset register is unavailable."}}"#,
    ));
    assert_eq!(
        run(port.request_retirement("ast1", &request)).expect_err("down command"),
        AssetsError::Unavailable("The asset register is unavailable.".to_owned())
    );
}

fn sample_detail() -> AssetDetailView {
    AssetDetailView {
        register_settle_existing: None,
        asset: Asset {
            id: "ast1".to_owned(),
            code: "AST-1".to_owned(),
            name: "Pump".to_owned(),
            category: "machinery".to_owned(),
            cost_minor: 186_400,
            currency: "THB".to_owned(),
            condition: "good".to_owned(),
            state: "in_service".to_owned(),
            placement: "Bangkok bay 1".to_owned(),
            custodian: "Nok".to_owned(),
        },
        version: 3,
        custodian_id: "u1".to_owned(),
        can_create: true,
        can_review: true,
        can_link_finance: true,
        finance_asset_id: String::new(),
        finance_asset_version: None,
        finance_options: vec![FinanceOption {
            id: "fin1".to_owned(),
            asset_number: "FA-1".to_owned(),
            name: "Pump FA".to_owned(),
            currency: "THB".to_owned(),
            cost_minor: 186_400,
            version: 2,
            status: "in_service".to_owned(),
            activation_journal_id: Some("jrn-fin1".to_owned()),
        }],
        people: vec![PersonOption {
            id: "u1".to_owned(),
            name: "Nok".to_owned(),
        }],
        actor_id: "u9".to_owned(),
        retire_requester: String::new(),
        history: Vec::new(),
        maintenance: Vec::new(),
        linked_finance: None,
    }
}

fn sample_linked_finance() -> LinkedFinance {
    LinkedFinance {
        id: "fin1".to_owned(),
        asset_number: "FA-1".to_owned(),
        name: Some("Pump FA".to_owned()),
        status: "in_service".to_owned(),
        currency: "THB".to_owned(),
        cost_minor: 186_400,
        accumulated_depreciation_minor: Some(0),
        version: 2,
        activation_journal_id: Some("jrn-fin1".to_owned()),
        has_posted_disposal: false,
    }
}

#[test]
fn role_blockers_match_server_permissions() {
    let mut view = sample_detail();
    view.finance_asset_id = "fin1".to_owned();
    view.linked_finance = Some(sample_linked_finance());
    assert_eq!(place_blocker(&view), None);
    view.can_create = false;
    assert!(
        place_blocker(&view)
            .expect("blocker")
            .contains("permission")
    );
    assert!(
        condition_blocker(&view)
            .expect("blocker")
            .contains("permission")
    );
    assert!(
        retire_blocker(&view)
            .expect("blocker")
            .contains("permission")
    );
    assert!(
        approve_blocker(&view)
            .expect("blocker")
            .contains("permission")
    );
    let mut view = sample_detail();
    view.can_link_finance = false;
    assert!(link_blocker(&view).expect("blocker").contains("permission"));
    let mut view = sample_detail();
    view.asset.condition = "unsafe".to_owned();
    assert!(place_blocker(&view).expect("blocker").contains("unsafe"));
    let mut view = sample_detail();
    view.asset.state = "retired".to_owned();
    assert!(
        place_blocker(&view)
            .expect("blocker")
            .contains("Only available")
    );
    assert!(
        condition_blocker(&view)
            .expect("blocker")
            .contains("retired")
    );
    assert!(
        retire_blocker(&view)
            .expect("blocker")
            .contains("cannot be requested")
    );
    let mut view = sample_detail();
    view.finance_asset_id = "fin1".to_owned();
    view.linked_finance = Some(sample_linked_finance());
    view.people.clear();
    assert!(
        place_blocker(&view)
            .expect("blocker")
            .contains("No active people")
    );
    let mut view = sample_detail();
    view.finance_asset_id = "fin1".to_owned();
    assert!(
        link_blocker(&view)
            .expect("blocker")
            .contains("cannot be replaced")
    );
    let mut view = sample_detail();
    view.finance_options.clear();
    assert!(
        link_blocker(&view)
            .expect("blocker")
            .contains("No recognized Finance asset")
    );
}

#[test]
fn place_intent_guard_blocks_changed_retry() {
    let held = PlaceRequest {
        expected_version: 3,
        placement: "Bay 1".to_owned(),
        custodian_id: "u1".to_owned(),
        reason: "Reason ok".to_owned(),
        idempotency_key: place_key().expect("place key"),
    };
    assert_eq!(
        place_intent_error(&held, "Bay 1", "u1", "Reason ok", 3),
        None
    );
    assert_eq!(
        place_intent_error(&held, "  Bay 1 ", " u1 ", " Reason ok ", 3),
        None
    );
    for error in [
        place_intent_error(&held, "Bay 2", "u1", "Reason ok", 3),
        place_intent_error(&held, "Bay 1", "u2", "Reason ok", 3),
        place_intent_error(&held, "Bay 1", "u1", "Other reason", 3),
        place_intent_error(&held, "Bay 1", "u1", "Reason ok", 4),
    ] {
        assert!(
            error
                .expect("changed retry")
                .contains("Retry the submitted custody assignment"),
            "guard message must name the submitted assignment"
        );
    }
}

#[test]
fn place_stale_blocker_flags_detail_refreshed_after_assignment_prepared() {
    let held = place_req();
    assert_eq!(held.expected_version, 3);
    let mut view = sample_detail();
    assert_eq!(view.version, 3);
    assert_eq!(place_stale_blocker(&view, None, None), None);
    assert_eq!(place_stale_blocker(&view, None, Some(4)), None);
    assert_eq!(place_stale_blocker(&view, Some(&held), None), None);
    assert_eq!(place_stale_blocker(&view, Some(&held), Some(4)), None);
    view.version = 4;
    let stale_intent = place_stale_blocker(&view, Some(&held), None)
        .expect("intent prepared against version 3 is stale at version 4");
    assert!(
        stale_intent.contains("Refresh the record"),
        "stale intent copy must direct a refresh: {stale_intent}"
    );
    assert_eq!(place_stale_blocker(&view, Some(&held), Some(4)), None);
    view.version = 5;
    let stale_receipt = place_stale_blocker(&view, Some(&held), Some(4))
        .expect("receipt at version 4 is stale at version 5");
    assert!(
        stale_receipt.contains("Reload the record"),
        "stale receipt copy must direct a reload: {stale_receipt}"
    );
}

#[test]
fn place_retry_after_unknown_outcome_blocks_resubmit_and_keeps_pick_until_denied() {
    let held = place_req();
    let picked = Some("ast1".to_owned());
    let rec = CmdRec::down("connection refused");
    let port = cmd_http(rec.clone());
    let err = run(port.place_asset("ast1", &held)).expect_err("place down");
    assert_eq!(
        err,
        AssetsError::Unavailable("connection refused".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    assert!(!retry_after_reject(&err));
    assert!(place_retry_blocked(false, Some(&err)));
    assert!(place_retry_blocked(true, Some(&err)));
    let failed: Result<Option<AssetDetailView>, AssetsError> = Err(err);
    assert_eq!(asset_pick_after_detail(&picked, Some(&failed)), picked);
    assert!(selected_asset_detail(&picked, Some(&failed)).is_none());
    let conflict = AssetsError::Conflict("Stale version.".to_owned());
    assert!(retry_after_reject(&conflict));
    assert!(place_retry_blocked(true, Some(&conflict)));
    assert!(!place_retry_blocked(false, Some(&conflict)));
    assert_eq!(
        place_intent_error(
            &held,
            &held.placement,
            &held.custodian_id,
            &held.reason,
            held.expected_version
        ),
        None
    );
    assert!(!place_retry_blocked(false, None));
    let denied = Err(AssetsError::Forbidden);
    assert!(retry_after_reject(&AssetsError::Forbidden));
    assert!(!place_retry_blocked(false, Some(&AssetsError::Forbidden)));
    assert_eq!(asset_pick_after_detail(&picked, Some(&denied)), None);
    let signed_out = Err(AssetsError::Unauthorized);
    assert!(retry_after_reject(&AssetsError::Unauthorized));
    assert_eq!(asset_pick_after_detail(&picked, Some(&signed_out)), picked);
}

#[test]
fn place_blocker_requires_finance_link_for_cost_bearing_asset() {
    let mut view = sample_detail();
    assert!(
        place_blocker(&view)
            .expect("cost-bearing blocker")
            .contains("Finance asset")
    );
    view.finance_asset_id = "fin1".to_owned();
    view.linked_finance = Some(sample_linked_finance());
    assert_eq!(place_blocker(&view), None);
    let mut blank = sample_detail();
    blank.finance_asset_id = "  ".to_owned();
    assert!(place_blocker(&blank).is_some());
    let mut free = sample_detail();
    free.asset.cost_minor = 0;
    assert_eq!(place_blocker(&free), None);
}

#[test]
fn link_candidates_match_server_accepted_set() {
    let fin = |id: &str, currency: &str, cost_minor: i64, status: &str| FinanceOption {
        id: id.to_owned(),
        asset_number: format!("FA-{id}"),
        name: id.to_owned(),
        currency: currency.to_owned(),
        cost_minor,
        version: 2,
        status: status.to_owned(),
        activation_journal_id: if id == "fin6" {
            None
        } else {
            Some(format!("jrn-{id}"))
        },
    };
    let mut view = sample_detail();
    view.finance_options = vec![
        fin("fin1", "THB", 186_400, "in_service"),
        fin("fin2", "USD", 186_400, "in_service"),
        fin("fin3", "THB", 1, "in_service"),
        fin("fin4", "THB", 186_400, "retired"),
        fin("fin5", "THB", 186_400, "draft"),
        fin("fin6", "THB", 186_400, "in_service"),
    ];
    fn ids<'a>(view: &'a AssetDetailView) -> Vec<&'a str> {
        link_candidates(view)
            .iter()
            .map(|option| option.id.as_str())
            .collect()
    }
    assert_eq!(ids(&view), vec!["fin1"]);
    view.asset.state = "retirement_pending".to_owned();
    assert_eq!(ids(&view), vec!["fin1", "fin4"]);
    let mut retired_only = sample_detail();
    retired_only.finance_options = vec![fin("fin4", "THB", 186_400, "retired")];
    assert!(
        link_blocker(&retired_only)
            .expect("no accepted candidate")
            .contains("No recognized Finance asset")
    );
    retired_only.asset.state = "retirement_pending".to_owned();
    assert_eq!(link_blocker(&retired_only), None);
}

#[test]
fn retirement_review_blockers_enforce_independent_reviewer() {
    let mut view = sample_detail();
    assert!(
        approve_blocker(&view)
            .expect("not pending")
            .contains("not awaiting review")
    );
    view.asset.state = "retirement_pending".to_owned();
    view.retire_requester = "u2".to_owned();
    assert!(
        approve_blocker(&view)
            .expect("disposal required")
            .contains("post the linked asset disposal")
    );
    view.finance_asset_id = "fin1".to_owned();
    view.linked_finance = Some(sample_linked_finance());
    assert!(
        approve_blocker(&view)
            .expect("disposal not posted")
            .contains("post the linked asset disposal")
    );
    view.linked_finance.as_mut().expect("linked finance").status = "retired".to_owned();
    assert!(
        approve_blocker(&view)
            .expect("retired finance asset without posted disposal")
            .contains("post the linked asset disposal")
    );
    view.linked_finance
        .as_mut()
        .expect("linked finance")
        .has_posted_disposal = true;
    assert_eq!(approve_blocker(&view), None);
    view.linked_finance
        .as_mut()
        .expect("linked finance")
        .activation_journal_id = None;
    assert_eq!(approve_blocker(&view), None);
    view.linked_finance = None;
    assert_eq!(approve_blocker(&view), None);
    view.asset.cost_minor = 0;
    view.linked_finance = None;
    view.finance_asset_id = String::new();
    assert_eq!(approve_blocker(&view), None);
    assert!(
        retire_blocker(&view)
            .expect("requester only")
            .contains("original retirement requester")
    );
    view.retire_requester = "u9".to_owned();
    assert!(retire_renewable(&view));
    assert_eq!(retire_blocker(&view), None);
    assert!(
        approve_blocker(&view)
            .expect("self approval")
            .contains("different reviewer")
    );
    view.can_review = false;
    assert!(
        approve_blocker(&view)
            .expect("review permission")
            .contains("review retirements")
    );
    view.can_review = true;
    view.retire_requester = "u2".to_owned();
    view.actor_id = "  ".to_owned();
    assert!(
        approve_blocker(&view)
            .expect("unknown reviewer")
            .contains("confirm the current reviewer")
    );
}

#[test]
fn retirement_readback_confirms_persisted_request_and_approval() {
    fn event(version: i64, action: &str, actor: &str, reason: &str) -> AssetEvent {
        AssetEvent {
            id: format!("ev{version}"),
            asset_id: "ast1".to_owned(),
            version,
            action: action.to_owned(),
            actor_id: actor.to_owned(),
            reason: reason.to_owned(),
            condition: "good".to_owned(),
            lifecycle_status: if action == "retire-approve" {
                "retired".to_owned()
            } else {
                "retirement_pending".to_owned()
            },
            placement: Some("Bangkok bay 1".to_owned()),
            custodian_id: Some("u1".to_owned()),
            created_at: 1_735_689_600_000,
        }
    }
    let mut view = sample_detail();
    view.asset.state = "retirement_pending".to_owned();
    view.version = 4;
    view.retire_requester = "u9".to_owned();
    view.history = vec![event(4, "retire-request", "u9", "End of life")];
    let requested = RetireOutcome {
        id: "ast1".to_owned(),
        version: 4,
        status: "retirement_pending".to_owned(),
    };
    assert!(retirement_readback_confirmed(&view, &requested, false));
    assert!(!retirement_readback_confirmed(&view, &requested, true));
    view.version = 5;
    assert!(!retirement_readback_confirmed(&view, &requested, false));
    view.version = 4;
    view.history = vec![event(4, "retire-request", "u2", "End of life")];
    assert!(!retirement_readback_confirmed(&view, &requested, false));
    view.retire_requester = "u2".to_owned();
    assert!(retirement_readback_confirmed(&view, &requested, false));
    view.retire_requester = "u9".to_owned();
    view.actor_id = "u7".to_owned();
    assert!(view.asset.cost_minor > 0);
    assert!(
        approve_blocker(&view)
            .expect("disposal required")
            .contains("post the linked asset disposal")
    );
    view.finance_asset_id = "fin1".to_owned();
    view.linked_finance = Some(sample_linked_finance());
    assert!(
        approve_blocker(&view)
            .expect("disposal not posted")
            .contains("post the linked asset disposal")
    );
    view.linked_finance
        .as_mut()
        .expect("linked finance")
        .status = "retired".to_owned();
    assert!(
        approve_blocker(&view)
            .expect("retired finance asset without posted disposal")
            .contains("post the linked asset disposal")
    );
    view.linked_finance
        .as_mut()
        .expect("linked finance")
        .has_posted_disposal = true;
    assert_eq!(approve_blocker(&view), None);
    view.asset.state = "retired".to_owned();
    view.version = 5;
    view.asset.placement = String::new();
    view.custodian_id = String::new();
    view.history = vec![
        event(4, "retire-request", "u9", "End of life"),
        event(5, "retire-approve", "u7", "Reviewed and approved"),
    ];
    let approved = RetireOutcome {
        id: "ast1".to_owned(),
        version: 5,
        status: "retired".to_owned(),
    };
    assert!(retirement_readback_confirmed(&view, &approved, true));
    view.asset.placement = "Bangkok bay 1".to_owned();
    assert!(!retirement_readback_confirmed(&view, &approved, true));
    view.asset.placement = String::new();
    view.history[1].actor_id = "u9".to_owned();
    assert!(!retirement_readback_confirmed(&view, &approved, true));
}

#[derive(Clone)]
struct RetireRec {
    log: Arc<Mutex<Vec<String>>>,
    detail: String,
    post_down: bool,
}

impl RetireRec {
    fn posts(&self) -> usize {
        self.log
            .lock()
            .expect("retire log lock")
            .iter()
            .filter(|call| call.as_str() == "POST")
            .count()
    }
}

impl Transport for RetireRec {
    fn get(&self, _url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log
            .lock()
            .expect("retire log lock")
            .push("GET".to_owned());
        Ok(TransportResponse {
            status: 200,
            body: self.detail.clone(),
        })
    }

    fn post(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        self.log
            .lock()
            .expect("retire log lock")
            .push("POST".to_owned());
        if self.post_down {
            return Err("connection refused".to_owned());
        }
        Ok(TransportResponse {
            status: 200,
            body: r#"{"data":{"id":"ast1","version":4,"status":"retirement_pending"},"context":{}}"#
                .to_owned(),
        })
    }

    fn patch(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("patch is not used by retirement recovery".to_owned())
    }
}

fn retire_http(transport: RetireRec) -> HttpAssetsPort<RetireRec> {
    HttpAssetsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        transport,
    )
    .with_context(ctx())
}

#[test]
fn retire_readback_mismatch_forces_reload_without_second_post() {
    let rec = RetireRec {
        log: Arc::new(Mutex::new(Vec::new())),
        detail: chained_detail_body(
            3,
            "good",
            "in_service",
            Some("Bangkok bay 1"),
            Some("u1"),
            "[]",
        ),
        post_down: false,
    };
    let port = retire_http(rec.clone());
    let error = run(retire_submit(&port, "ast1", &retire_req(), false))
        .expect_err("readback mismatch after committed post");
    assert_eq!(
        error,
        AssetsError::Unavailable("asset retirement readback mismatch".to_owned())
    );
    assert_eq!(rec.posts(), 1);
    assert!(retire_reload_required(&error));
    assert!(retire_submit_blocked(Some(&error)));
    assert!(!retire_reload_required(&AssetsError::Conflict(
        "changed".to_owned()
    )));
    assert!(!retire_submit_blocked(None));
    assert!(RETIRE_RELOAD_TEXT.contains("may already have been recorded"));
    assert!(RETIRE_RELOAD_TEXT.contains("Reload the record"));
    assert!(!RETIRE_RELOAD_TEXT.to_lowercase().contains("failed"));
    assert_eq!(rec.posts(), 1);
}

#[test]
fn retire_ambiguous_post_failure_forces_reload_without_second_post() {
    let rec = RetireRec {
        log: Arc::new(Mutex::new(Vec::new())),
        detail: chained_detail_body(
            3,
            "good",
            "in_service",
            Some("Bangkok bay 1"),
            Some("u1"),
            "[]",
        ),
        post_down: true,
    };
    let port = retire_http(rec.clone());
    let error = run(retire_submit(&port, "ast1", &retire_req(), false))
        .expect_err("ambiguous post outcome");
    assert_eq!(
        error,
        AssetsError::Unavailable("connection refused".to_owned())
    );
    assert_eq!(rec.posts(), 1);
    assert!(retire_reload_required(&error));
    assert!(retire_submit_blocked(Some(&error)));
    assert_eq!(rec.posts(), 1);
}

#[test]
fn input_errors_and_command_keys_hold_boundaries() {
    assert_eq!(place_input_error("Bay 1", "u1", "Reason ok"), None);
    assert_eq!(
        place_input_error("Bay 1", "", "Reason ok"),
        Some("Choose a custodian.")
    );
    assert!(place_input_error("x", "u1", "Reason ok").is_some());
    assert!(place_input_error("Bay 1", "u1", "no").is_some());
    assert_eq!(retire_input_error("Reason ok"), None);
    assert!(retire_input_error("  no  ").is_some());
    assert_eq!(condition_input_error("good", "Reason ok"), None);
    assert_eq!(
        condition_input_error("shiny", "Reason ok"),
        Some("Choose a condition.")
    );
    assert_eq!(link_input_error("fin1", 2, "Reason ok"), None);
    assert_eq!(
        link_input_error("fin1", 0, "Reason ok"),
        Some("Choose a Finance asset.")
    );
    assert_eq!(
        create_input_error(
            "b1",
            "AST-9",
            "Compressor",
            "machinery",
            "THB",
            "10.00",
            "2026-01-15",
            "",
            "",
            0
        ),
        None
    );
    assert!(
        create_input_error(
            "",
            "AST-9",
            "Compressor",
            "machinery",
            "THB",
            "10.00",
            "2026-01-15",
            "",
            "",
            0
        )
        .is_some()
    );
    assert_ne!(
        place_key().expect("place key"),
        place_key().expect("place key")
    );
    for (key, prefix) in [
        (place_key().expect("place key"), "assets-place-"),
        (retire_key().expect("retire key"), "assets-retire-"),
        (condition_key().expect("condition key"), "assets-condition-"),
        (link_key().expect("link key"), "assets-link-finance-"),
        (create_key().expect("create key"), "assets-create-"),
    ] {
        assert!(key.starts_with(prefix));
        let suffix = &key[prefix.len()..];
        assert_eq!(suffix.len(), 32);
        assert!(suffix.bytes().all(|byte| byte.is_ascii_hexdigit()));
    }
}

#[test]
fn workspace_filters_and_custody_counts_use_real_rows() {
    let mut view = sample_detail();
    view.asset.state = "registered".to_owned();
    let workspace = AssetWorkspaceView {
        items: vec![view.asset.clone()],
        can_create: true,
        can_link_finance: true,
        nodes: vec![
            NodeOption {
                id: "b1".to_owned(),
                kind: "branch".to_owned(),
                display_name: "Bangkok".to_owned(),
                branch_id: None,
            },
            NodeOption {
                id: "b2".to_owned(),
                kind: "headquarters".to_owned(),
                display_name: "Headquarters".to_owned(),
                branch_id: None,
            },
            NodeOption {
                id: "d1".to_owned(),
                kind: "department".to_owned(),
                display_name: "Ops".to_owned(),
                branch_id: Some("b1".to_owned()),
            },
            NodeOption {
                id: "d2".to_owned(),
                kind: "department".to_owned(),
                display_name: "Sales".to_owned(),
                branch_id: Some("b2".to_owned()),
            },
        ],
        finance_options: vec![
            FinanceOption {
                id: "fin1".to_owned(),
                asset_number: "FA-1".to_owned(),
                name: "Pump FA".to_owned(),
                currency: "THB".to_owned(),
                cost_minor: 1,
                version: 2,
                status: "in_service".to_owned(),
                activation_journal_id: Some("jrn-fin1".to_owned()),
            },
            FinanceOption {
                id: "fin2".to_owned(),
                asset_number: "FA-2".to_owned(),
                name: "Old FA".to_owned(),
                currency: "THB".to_owned(),
                cost_minor: 1,
                version: 1,
                status: "retired".to_owned(),
                activation_journal_id: Some("jrn-fin2".to_owned()),
            },
        ],
    };
    assert_eq!(create_branches(&workspace).len(), 2);
    assert_eq!(create_departments(&workspace, "b1").len(), 1);
    assert!(create_departments(&workspace, "").is_empty());
    assert_eq!(create_finance_options(&workspace).len(), 1);
    assert_eq!(create_blocker(&workspace), None);
    let mut denied = AssetWorkspaceView {
        can_create: false,
        ..workspace.clone()
    };
    assert!(
        create_blocker(&denied)
            .expect("blocker")
            .contains("permission")
    );
    denied.can_create = true;
    denied.nodes.clear();
    assert!(
        create_blocker(&denied)
            .expect("blocker")
            .contains("No branch")
    );
    let page = AssetPage {
        items: workspace.items.clone(),
    };
    assert_eq!(custody_counts(&page), (1, 0));
    assert_eq!(custody_label(&page.items[0]), "Custodian named · Nok");
    assert_eq!(custody_assets(&page, Custody::Named).len(), 1);
    assert!(custody_assets(&page, Custody::Unnamed).is_empty());
    assert!(named_detail(&view));
    assert_eq!(
        finance_candidate(&view, "fin1").map(|option| option.id.as_str()),
        Some("fin1")
    );
    assert_eq!(finance_candidate(&view, "gone"), None);
}

#[test]
fn css_consumes_tokens_and_reduced_motion() {
    let css = include_str!("../src/assets.css");
    for token in [
        "var(--ui-font-sans",
        "var(--ui-ink-strong",
        "var(--ui-muted",
        "var(--ui-card",
        "var(--ui-line",
        "var(--ui-brand",
        "var(--ui-brand-soft",
        "var(--ui-red",
        "var(--ui-green",
        "var(--ui-control-height",
        "var(--ui-radius-lg",
    ] {
        assert!(css.contains(token), "missing token {token}");
    }
    assert!(css.contains("@media (prefers-reduced-motion:reduce)"));
    assert!(css.contains(".ast-root *{transition:none!important;animation:none!important}"));
    assert!(css.contains(":focus-visible"));
    assert!(!css.contains("background:#1d5fb8"));
    assert!(!css.contains("solid #b3261e"));
    assert!(!css.contains("cursor:pointer}\n.ast-tile-label"));
}

#[test]
fn http_context_headers_carry_full_selection_and_strip_stale() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[],"canCreate":false},"context":{}}"#,
    );
    let context = Context::new(
        "co9",
        "asg9",
        11,
        5,
        Some("cnx".to_owned()),
        Some("ops".to_owned()),
    )
    .expect("context")
    .with_module("assets")
    .with_destination("assets")
    .with_proof("proof-9");
    let port = HttpAssetsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
            (
                "x-erpx-context-module".to_owned(),
                "stale-module".to_owned(),
            ),
            (
                "x-erpx-context-destination".to_owned(),
                "stale-destination".to_owned(),
            ),
            ("x-erpx-context-proof".to_owned(), "stale".to_owned()),
            ("x-erpx-workspace-branch".to_owned(), "stale".to_owned()),
        ],
        rec.clone(),
    )
    .with_context(context);
    run(port.list_assets()).expect("page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    let sent = &calls[0].2;
    assert_eq!(header(sent, "x-erpx-context-company"), Some("co9"));
    assert_eq!(header(sent, "x-erpx-context-assignment"), Some("asg9"));
    assert_eq!(header(sent, "x-erpx-context-revision"), Some("11"));
    assert_eq!(header(sent, "x-erpx-context-assignment-version"), Some("5"));
    assert_eq!(header(sent, "x-erpx-workspace-branch"), Some("cnx"));
    assert_eq!(header(sent, "x-erpx-workspace-department"), Some("ops"));
    assert_eq!(header(sent, "x-erpx-context-module"), Some("assets"));
    assert_eq!(header(sent, "x-erpx-context-destination"), Some("assets"));
    assert_eq!(header(sent, "x-erpx-context-proof"), Some("proof-9"));
    assert_eq!(
        sent.iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-module"))
            .count(),
        1
    );
}

#[test]
fn http_two_windows_keep_separate_company_and_branch_contexts() {
    let body = r#"{"data":{"items":[],"canCreate":false},"context":{}}"#;
    let rec_a = Rec::new(200, body);
    let rec_b = Rec::new(200, body);
    let port_a = HttpAssetsPort::new("http://127.0.0.1:4100", "acme", vec![], rec_a.clone())
        .with_context(
            Context::new("co-a", "asg-a", 1, 1, Some("bkk".to_owned()), None).expect("context a"),
        );
    let port_b = HttpAssetsPort::new("http://127.0.0.1:4100", "northstar", vec![], rec_b.clone())
        .with_context(
            Context::new(
                "co-b",
                "asg-b",
                2,
                4,
                Some("cnx".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context b"),
        );
    run(port_a.list_assets()).expect("page a");
    run(port_b.list_assets()).expect("page b");
    let sent_a = &rec_a.calls()[0];
    let sent_b = &rec_b.calls()[0];
    assert_eq!(
        sent_a.1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/assets"
    );
    assert_eq!(
        sent_b.1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/assets"
    );
    assert_eq!(header(&sent_a.2, "x-erpx-context-company"), Some("co-a"));
    assert_eq!(header(&sent_a.2, "x-erpx-workspace-branch"), Some("bkk"));
    assert_eq!(header(&sent_a.2, "x-erpx-workspace-department"), None);
    assert_eq!(header(&sent_b.2, "x-erpx-context-company"), Some("co-b"));
    assert_eq!(header(&sent_b.2, "x-erpx-workspace-branch"), Some("cnx"));
    assert_eq!(
        header(&sent_b.2, "x-erpx-workspace-department"),
        Some("ops")
    );
}

#[test]
fn http_switching_window_on_shared_port_replaces_company_context() {
    let body = r#"{"data":{"items":[],"canCreate":false},"context":{}}"#;
    let rec = Rec::new(200, body);
    let first = Context::new(
        "co-a",
        "asg-a",
        1,
        1,
        Some("bkk".to_owned()),
        Some("ops".to_owned()),
    )
    .expect("context a")
    .with_module("assets")
    .with_destination("assets")
    .with_proof("proof-a");
    let port = HttpAssetsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("x-erpx-context-company".to_owned(), "stale".to_owned())],
        rec.clone(),
    )
    .with_context(first);
    run(port.list_assets()).expect("page a");
    assert!(Context::new("", "asg-b", 2, 4, None, None).is_none());
    assert!(Context::new("co-b", "", 2, 4, None, None).is_none());
    assert_eq!(rec.calls().len(), 1);
    let second =
        Context::new("co-b", "asg-b", 2, 4, None, None).expect("context b");
    let port = port.with_context(second);
    run(port.list_assets()).expect("page b");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/assets"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co-a"));
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/assets"
    );
    let sent = &calls[1].2;
    assert_eq!(header(sent, "x-erpx-context-company"), Some("co-b"));
    assert_eq!(header(sent, "x-erpx-context-assignment"), Some("asg-b"));
    assert_eq!(header(sent, "x-erpx-context-revision"), Some("2"));
    assert_eq!(
        header(sent, "x-erpx-context-assignment-version"),
        Some("4")
    );
    assert_eq!(header(sent, "x-erpx-workspace-branch"), None);
    assert_eq!(header(sent, "x-erpx-workspace-department"), None);
    assert_eq!(header(sent, "x-erpx-context-module"), None);
    assert_eq!(header(sent, "x-erpx-context-destination"), None);
    assert_eq!(header(sent, "x-erpx-context-proof"), None);
    assert_eq!(
        sent.iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-company"))
            .count(),
        1
    );
    for value in ["co-a", "asg-a", "bkk", "ops", "proof-a"] {
        assert!(
            sent.iter().all(|(_, seen)| seen != value),
            "previous window value {value} leaked after switch"
        );
    }
}

#[test]
fn http_stale_context_user_never_transmitted_without_valid_replacement() {
    fn user_values(headers: &[(String, String)]) -> Vec<&str> {
        headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .map(|(_, value)| value.as_str())
            .collect()
    }
    let body = r#"{"data":{"items":[],"canCreate":false},"context":{}}"#;
    let preload = || {
        vec![
            ("X-Erpx-Context-User".to_owned(), "stale-user".to_owned()),
            ("x-erpx-context-user".to_owned(), "stale-user-2".to_owned()),
        ]
    };
    let rec = Rec::new(200, body);
    let port = HttpAssetsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        preload(),
        rec.clone(),
    )
    .with_context(ctx());
    run(port.list_assets()).expect("page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(user_values(&calls[0].2), Vec::<&str>::new());
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), None);
    let rec = Rec::new(200, body);
    let port = HttpAssetsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        preload(),
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("");
    run(port.list_assets()).expect("page");
    let calls = rec.calls();
    assert_eq!(user_values(&calls[0].2), Vec::<&str>::new());
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), None);
    let rec = Rec::new(200, body);
    let port = HttpAssetsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        preload(),
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("bad\nuser");
    run(port.list_assets()).expect("page");
    let calls = rec.calls();
    assert_eq!(user_values(&calls[0].2), Vec::<&str>::new());
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), None);
    let rec = Rec::new(200, body);
    let port = HttpAssetsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        preload(),
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("u".repeat(257));
    run(port.list_assets()).expect("page");
    let calls = rec.calls();
    assert_eq!(user_values(&calls[0].2), Vec::<&str>::new());
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), None);
    let rec = Rec::new(200, body);
    let port = HttpAssetsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        preload(),
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("u-1");
    run(port.list_assets()).expect("page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(user_values(&calls[0].2), vec!["u-1"]);
}

#[test]
fn http_context_user_replace_valid_with_invalid_then_valid() {
    fn user_values(headers: &[(String, String)]) -> Vec<&str> {
        headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .map(|(_, value)| value.as_str())
            .collect()
    }
    let body = r#"{"data":{"items":[],"canCreate":false},"context":{}}"#;
    let rec = Rec::new(200, body);
    let port = HttpAssetsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("user-a")
    .with_context_user("bad\nuser");
    run(port.list_assets()).expect("page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(user_values(&calls[0].2), Vec::<&str>::new());
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), None);
    assert!(calls[0].2.iter().all(|(_, value)| value != "user-a"));
    let port = port.with_context_user("user-c");
    run(port.list_assets()).expect("page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(user_values(&calls[1].2), vec!["user-c"]);
    assert_eq!(header(&calls[1].2, "x-erpx-context-user"), Some("user-c"));
    assert!(calls[1].2.iter().all(|(_, value)| value != "user-a"));
}

#[test]
fn scheduled_label_formats_epoch_ms_and_unscheduled() {
    let mut work = Mock::sample().work[0].clone();
    assert_eq!(scheduled_label(&work), "2025-01-01 00:00 UTC");
    work.scheduled_at = Some(1_735_689_600_000 + (13 * 3600 + 5 * 60) * 1000);
    assert_eq!(scheduled_label(&work), "2025-01-01 13:05 UTC");
    work.scheduled_at = None;
    assert_eq!(scheduled_label(&work), "Not scheduled");
}

fn work_detail_body(owner_eligible: i64) -> String {
    format!(
        r#"{{"data":{{"items":[],"assets":[{{"id":"ast1","code":"AST-1","name":"Pump","version":4,"condition":"good","lifecycle_status":"in_service"}}],"people":[{{"id":"u1","name":"Nok"}}],"nodes":[],"canCreate":true,"work":{{"id":"w1","company_id":"co1","branch_id":"br1","department_id":null,"asset_id":"ast1","title":"Fix pump","priority":"high","status":"in_progress","owner_id":"u1","scheduled_at":1735689600000,"downtime_started_at":1735689600000,"downtime_ended_at":null,"blocked_reason":null,"completion_evidence":null,"resulting_condition":null,"version":3,"created_by":"u1","created_at":1735680000000,"updated_at":1735689600000,"asset_code":"AST-1","asset_name":"Pump","owner_name":"Nok","owner_eligible":{owner_eligible},"can_review":0}},"history":[{{"id":"e1","work_order_id":"w1","version":1,"action":"create","actor_id":"u1","reason":"Pump failed","status":"open","owner_id":"u1","scheduled_at":null,"downtime_started_at":null,"downtime_ended_at":null,"created_at":1735680000000}}],"consumptions":[{{"id":"c1","company_id":"co1","warehouse_id":"wh1","product_id":"prod1","quantity_milli":1000,"value_minor":25000,"currency":"THB","movement_date":1735689600000,"journal_id":"j1","journal_status":"posted","product_name":"Bearing","reason":"Fitted","created_at":1735689600000}}],"spares":{{"stock":[{{"warehouse_id":"wh1","warehouse_name":"Main store","product_id":"prod1","sku":"BRG-1","product_name":"Bearing","unit":"pcs","tracking_mode":"lot","available_milli":5000}}],"lots":[{{"lot_id":"lot1","warehouse_id":"wh1","product_id":"prod1","lot_code":"L-1","serial_number":null,"quantity_milli":3000,"version":2,"expiry_date":"2026-12-31"}},{{"lot_id":"lot2","warehouse_id":"wh1","product_id":"prod1","lot_code":null,"serial_number":"SN-2","quantity_milli":2000,"version":1,"expiry_date":null}},{{"lot_id":"lot9","warehouse_id":"wh2","product_id":"prod1","lot_code":"L-9","serial_number":null,"quantity_milli":9000,"version":1,"expiry_date":null}}]}}}},"context":{{"userId":"u1"}}}}"#
    )
}

#[test]
fn http_get_work_detail_parses_server_view() {
    let rec = Rec::new(200, &work_detail_body(1));
    let port = http(rec.clone());
    let got = run(port.get_work_detail("w1")).expect("work detail");
    let detail = got.expect("some work detail");
    assert_eq!(detail.actor_id, "u1");
    assert!(detail.can_create);
    assert_eq!(detail.work.id, "w1");
    assert_eq!(detail.work.title, "Fix pump");
    assert_eq!(detail.work.asset_id, "ast1");
    assert_eq!(detail.work.asset_code, "AST-1");
    assert_eq!(detail.work.asset_name, "Pump");
    assert_eq!(detail.work.priority, "high");
    assert_eq!(detail.work.state, "in_progress");
    assert_eq!(detail.work.owner, "Nok");
    assert_eq!(detail.work.owner_id, "u1");
    assert_eq!(detail.work.scheduled_at, Some(1_735_689_600_000));
    assert_eq!(detail.work.downtime_started_at, Some(1_735_689_600_000));
    assert_eq!(detail.work.downtime_ended_at, None);
    assert_eq!(
        downtime_window(&detail),
        Some("2025-01-01 00:00 UTC · ongoing".to_owned())
    );
    assert_eq!(detail.work.version, 3);
    assert!(detail.work.owner_eligible);
    assert!(!detail.work.can_review);
    assert_eq!(detail.people.len(), 1);
    assert_eq!(detail.people[0].name, "Nok");
    assert_eq!(detail.assets.len(), 1);
    assert_eq!(detail.assets[0].id, "ast1");
    assert_eq!(detail.assets[0].version, 4);
    assert_eq!(detail.history.len(), 1);
    assert_eq!(detail.history[0].action, "create");
    assert_eq!(detail.history[0].status, "open");
    assert_eq!(detail.history[0].actor_id, "u1");
    assert_eq!(detail.history[0].reason, "Pump failed");
    assert_eq!(detail.history[0].version, 1);
    assert_eq!(detail.stock.len(), 1);
    assert_eq!(detail.stock[0].warehouse_id, "wh1");
    assert_eq!(detail.stock[0].warehouse_name, "Main store");
    assert_eq!(detail.stock[0].product_id, "prod1");
    assert_eq!(detail.stock[0].sku, "BRG-1");
    assert_eq!(detail.stock[0].product_name, "Bearing");
    assert_eq!(detail.stock[0].unit, "pcs");
    assert_eq!(detail.stock[0].tracking_mode, "lot");
    assert_eq!(detail.stock[0].available_milli, 5_000);
    assert_eq!(detail.lots.len(), 3);
    assert_eq!(detail.lots[0].lot_code, "L-1");
    assert_eq!(detail.lots[0].serial_number, "");
    assert_eq!(detail.lots[0].quantity_milli, 3_000);
    assert_eq!(detail.lots[0].version, 2);
    assert_eq!(detail.lots[0].expiry_date.as_deref(), Some("2026-12-31"));
    assert_eq!(detail.lots[1].serial_number, "SN-2");
    assert_eq!(detail.lots[1].expiry_date, None);
    assert_eq!(detail.lots[2].warehouse_id, "wh2");
    assert_eq!(detail.consumptions.len(), 1);
    assert_eq!(detail.consumptions[0].id, "c1");
    assert_eq!(detail.consumptions[0].product_name, "Bearing");
    assert_eq!(detail.consumptions[0].quantity_milli, 1_000);
    assert_eq!(detail.consumptions[0].value_minor, 25_000);
    assert_eq!(detail.consumptions[0].currency, "THB");
    assert_eq!(detail.consumptions[0].journal_status, "posted");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/maintenance?id=w1"
    );
}

#[test]
fn http_get_work_detail_not_found_is_none_and_bad_flag_fails() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"MAINTENANCE_WORK_NOT_FOUND","message":"Maintenance work order not found in this scope."}}"#,
    ));
    assert_eq!(run(port.get_work_detail("w9")).expect("read"), None);
    let port = http(Rec::new(200, &work_detail_body(2)));
    assert_eq!(
        run(port.get_work_detail("w1")).expect_err("flag 2 must fail"),
        AssetsError::Unavailable("malformed work row".to_owned())
    );
    let port = http(Rec::new(200, "{}"));
    assert_eq!(
        run(port.get_work_detail("w1")).expect_err("empty envelope must fail"),
        AssetsError::Unavailable("missing data envelope".to_owned())
    );
}

#[test]
fn http_get_work_workspace_parses_options() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[],"assets":[{"id":"ast1","code":"AST-1","name":"Pump","version":4,"condition":"good","lifecycle_status":"registered"}],"people":[{"id":"u1","name":"Nok"},{"id":"u2","name":"Sam"}],"nodes":[],"canCreate":true},"context":{}}"#,
    );
    let port = http(rec.clone());
    let view = run(port.get_work_workspace()).expect("workspace");
    assert!(view.can_create);
    assert_eq!(view.assets.len(), 1);
    assert_eq!(view.assets[0].code, "AST-1");
    assert_eq!(view.assets[0].version, 4);
    assert_eq!(view.people.len(), 2);
    assert_eq!(view.people[1].name, "Sam");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/maintenance"
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"items":[],"assets":[],"people":[],"nodes":[]},"context":{}}"#,
    ));
    assert_eq!(
        run(port.get_work_workspace()).expect_err("missing canCreate must fail"),
        AssetsError::Unavailable("malformed work row".to_owned())
    );
}

fn change_request() -> WorkChangeRequest {
    WorkChangeRequest {
        expected_version: 3,
        reason: "Starting the pump repair".to_owned(),
        idempotency_key: ok_key(),
    }
}

#[test]
fn http_work_lifecycle_posts_real_commands() {
    let cases: [(&str, &str); 4] = [
        ("start", "in_progress"),
        ("block", "blocked"),
        ("resume", "in_progress"),
        ("cancel", "cancelled"),
    ];
    for (action, status) in cases {
        let rec = CmdRec::new(
            200,
            &format!(r#"{{"data":{{"id":"w1","version":4,"status":"{status}"}},"context":{{}}}}"#),
        );
        let port = cmd_http(rec.clone());
        let request = change_request();
        let outcome = match action {
            "start" => run(port.start_work("w1", &request)),
            "block" => run(port.block_work("w1", &request)),
            "resume" => run(port.resume_work("w1", &request)),
            _ => run(port.cancel_work("w1", &request)),
        }
        .expect("work outcome");
        assert_eq!(outcome.id, "w1");
        assert_eq!(outcome.version, 4);
        assert_eq!(outcome.status, status);
        assert_eq!(work_after_status(action), status);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/maintenance"
        );
        assert_eq!(
            header(&calls[0].2, "idempotency-key"),
            Some("assets-test-key-0001")
        );
        let body: serde_json::Value =
            serde_json::from_str(&calls[0].3).expect("command body must be json");
        assert_eq!(body["id"], "w1");
        assert_eq!(body["action"], action);
        assert_eq!(body["expectedVersion"], 3);
        assert_eq!(body["reason"], "Starting the pump repair");
    }
}

#[test]
fn http_schedule_and_complete_post_their_fields() {
    let rec = CmdRec::new(
        200,
        r#"{"data":{"id":"w1","version":4,"status":"scheduled"},"context":{}}"#,
    );
    let port = cmd_http(rec.clone());
    let request = ScheduleRequest {
        expected_version: 3,
        owner_id: "u2".to_owned(),
        scheduled_at: 1_735_689_600_000,
        reason: "Reassign to Sam for Tuesday".to_owned(),
        idempotency_key: ok_key(),
    };
    let outcome = run(port.schedule_work("w1", &request)).expect("schedule outcome");
    assert_eq!(outcome.status, "scheduled");
    let calls = rec.calls();
    let body: serde_json::Value =
        serde_json::from_str(&calls[0].3).expect("command body must be json");
    assert_eq!(body["action"], "schedule");
    assert_eq!(body["ownerId"], "u2");
    assert_eq!(body["scheduledAt"], 1_735_689_600_000_i64);
    assert_eq!(body["reason"], "Reassign to Sam for Tuesday");

    let rec = CmdRec::new(
        200,
        r#"{"data":{"id":"w1","version":4,"status":"completed"},"context":{}}"#,
    );
    let port = cmd_http(rec.clone());
    let request = CompleteRequest {
        expected_version: 3,
        resulting_condition: "good".to_owned(),
        evidence: "Pump runs quiet after seal swap".to_owned(),
        reason: "Repair verified on site".to_owned(),
        idempotency_key: ok_key(),
    };
    let outcome = run(port.complete_work("w1", &request)).expect("complete outcome");
    assert_eq!(outcome.status, "completed");
    let calls = rec.calls();
    let body: serde_json::Value =
        serde_json::from_str(&calls[0].3).expect("command body must be json");
    assert_eq!(body["action"], "complete");
    assert_eq!(body["resultingCondition"], "good");
    assert_eq!(body["evidence"], "Pump runs quiet after seal swap");
    assert_eq!(body["reason"], "Repair verified on site");
}

#[test]
fn http_create_work_posts_open_and_scheduled() {
    let rec = CmdRec::new(
        200,
        r#"{"data":{"id":"maintenance-assets-test-key-0001","version":1,"status":"open"},"context":{}}"#,
    );
    let port = cmd_http(rec.clone());
    let request = CreateWorkRequest {
        asset_id: "ast1".to_owned(),
        asset_version: 4,
        title: "Fix pump seal".to_owned(),
        priority: "high".to_owned(),
        owner_id: "u1".to_owned(),
        scheduled_at: None,
        reason: "Seal is leaking oil".to_owned(),
        idempotency_key: ok_key(),
    };
    let outcome = run(port.create_work(&request)).expect("create outcome");
    assert_eq!(outcome.id, "maintenance-assets-test-key-0001");
    assert_eq!(outcome.version, 1);
    assert_eq!(outcome.status, "open");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/maintenance"
    );
    let body: serde_json::Value =
        serde_json::from_str(&calls[0].3).expect("command body must be json");
    assert_eq!(body["assetId"], "ast1");
    assert_eq!(body["assetVersion"], 4);
    assert_eq!(body["title"], "Fix pump seal");
    assert_eq!(body["priority"], "high");
    assert_eq!(body["ownerId"], "u1");
    assert_eq!(body["reason"], "Seal is leaking oil");
    assert!(body.get("scheduledAt").is_none());

    let rec = CmdRec::new(
        200,
        r#"{"data":{"id":"maintenance-assets-test-key-0001","version":1,"status":"scheduled"},"context":{}}"#,
    );
    let port = cmd_http(rec.clone());
    let request = CreateWorkRequest {
        scheduled_at: Some(1_735_689_600_000),
        ..CreateWorkRequest {
            asset_id: "ast1".to_owned(),
            asset_version: 4,
            title: "Fix pump seal".to_owned(),
            priority: "high".to_owned(),
            owner_id: "u1".to_owned(),
            scheduled_at: None,
            reason: "Seal is leaking oil".to_owned(),
            idempotency_key: ok_key(),
        }
    };
    let outcome = run(port.create_work(&request)).expect("scheduled create outcome");
    assert_eq!(outcome.status, "scheduled");
    let calls = rec.calls();
    let body: serde_json::Value =
        serde_json::from_str(&calls[0].3).expect("command body must be json");
    assert_eq!(body["scheduledAt"], 1_735_689_600_000_i64);
}

#[test]
fn http_work_validation_stays_local() {
    let rec = CmdRec::new(
        200,
        r#"{"data":{"id":"w1","version":4,"status":"in_progress"},"context":{}}"#,
    );
    let port = cmd_http(rec.clone());
    let short_reason = WorkChangeRequest {
        reason: "no".to_owned(),
        ..change_request()
    };
    assert_eq!(
        run(port.start_work("w1", &short_reason)).expect_err("reason length"),
        AssetsError::Invalid("Enter a reason between 3 and 2000 characters.".to_owned())
    );
    let bad_key = WorkChangeRequest {
        idempotency_key: "no".to_owned(),
        ..change_request()
    };
    assert_eq!(
        run(port.start_work("w1", &bad_key)).expect_err("key shape"),
        AssetsError::Invalid("Use a valid command key for this action.".to_owned())
    );
    let bad_version = WorkChangeRequest {
        expected_version: 0,
        ..change_request()
    };
    assert_eq!(
        run(port.start_work("w1", &bad_version)).expect_err("version required"),
        AssetsError::Invalid("Refresh to load the current work version.".to_owned())
    );
    assert!(matches!(
        run(port.start_work("", &change_request())).expect_err("id required"),
        AssetsError::Invalid(message) if message.contains("work id")
    ));
    let no_owner = ScheduleRequest {
        owner_id: String::new(),
        scheduled_at: 1_735_689_600_000,
        ..ScheduleRequest {
            expected_version: 3,
            owner_id: "u2".to_owned(),
            scheduled_at: 1_735_689_600_000,
            reason: "Reassign to Sam for Tuesday".to_owned(),
            idempotency_key: ok_key(),
        }
    };
    assert_eq!(
        run(port.schedule_work("w1", &no_owner)).expect_err("owner required"),
        AssetsError::Invalid("Choose an owner.".to_owned())
    );
    let no_time = ScheduleRequest {
        scheduled_at: 0,
        ..ScheduleRequest {
            expected_version: 3,
            owner_id: "u2".to_owned(),
            scheduled_at: 1_735_689_600_000,
            reason: "Reassign to Sam for Tuesday".to_owned(),
            idempotency_key: ok_key(),
        }
    };
    assert_eq!(
        run(port.schedule_work("w1", &no_time)).expect_err("time required"),
        AssetsError::Invalid("Enter a valid scheduled time.".to_owned())
    );
    let bad_condition = CompleteRequest {
        resulting_condition: "broken".to_owned(),
        evidence: "Pump runs quiet after seal swap".to_owned(),
        reason: "Repair verified on site".to_owned(),
        expected_version: 3,
        idempotency_key: ok_key(),
    };
    assert_eq!(
        run(port.complete_work("w1", &bad_condition)).expect_err("condition enum"),
        AssetsError::Invalid("Choose a resulting condition.".to_owned())
    );
    let short_evidence = CompleteRequest {
        evidence: "ok".to_owned(),
        ..CompleteRequest {
            resulting_condition: "good".to_owned(),
            evidence: "Pump runs quiet after seal swap".to_owned(),
            reason: "Repair verified on site".to_owned(),
            expected_version: 3,
            idempotency_key: ok_key(),
        }
    };
    assert!(matches!(
        run(port.complete_work("w1", &short_evidence)).expect_err("evidence length"),
        AssetsError::Invalid(message) if message.contains("evidence")
    ));
    let base_create = CreateWorkRequest {
        asset_id: "ast1".to_owned(),
        asset_version: 4,
        title: "Fix pump seal".to_owned(),
        priority: "high".to_owned(),
        owner_id: "u1".to_owned(),
        scheduled_at: None,
        reason: "Seal is leaking oil".to_owned(),
        idempotency_key: ok_key(),
    };
    assert_eq!(
        run(port.create_work(&CreateWorkRequest {
            title: "no".to_owned(),
            ..base_create.clone()
        }))
        .expect_err("title length"),
        AssetsError::Invalid("Enter a title between 3 and 160 characters.".to_owned())
    );
    assert_eq!(
        run(port.create_work(&CreateWorkRequest {
            priority: "urgent".to_owned(),
            ..base_create.clone()
        }))
        .expect_err("priority enum"),
        AssetsError::Invalid("Choose a priority.".to_owned())
    );
    assert_eq!(
        run(port.create_work(&CreateWorkRequest {
            asset_id: String::new(),
            ..base_create.clone()
        }))
        .expect_err("asset required"),
        AssetsError::Invalid("Choose an asset.".to_owned())
    );
    assert_eq!(
        run(port.create_work(&CreateWorkRequest {
            scheduled_at: Some(0),
            ..base_create
        }))
        .expect_err("scheduled positive"),
        AssetsError::Invalid("Enter a valid scheduled time.".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_work_receipt_mismatch_and_conflict_map() {
    let rec = CmdRec::new(
        200,
        r#"{"data":{"id":"w1","version":4,"status":"blocked"},"context":{}}"#,
    );
    let port = cmd_http(rec);
    assert_eq!(
        run(port.start_work("w1", &change_request())).expect_err("status mismatch"),
        AssetsError::Unavailable("work command receipt mismatch".to_owned())
    );
    let rec = CmdRec::new(
        200,
        r#"{"data":{"id":"maintenance-other","version":1,"status":"open"},"context":{}}"#,
    );
    let port = cmd_http(rec);
    let create = CreateWorkRequest {
        asset_id: "ast1".to_owned(),
        asset_version: 4,
        title: "Fix pump seal".to_owned(),
        priority: "normal".to_owned(),
        owner_id: "u1".to_owned(),
        scheduled_at: None,
        reason: "Seal is leaking oil".to_owned(),
        idempotency_key: ok_key(),
    };
    assert_eq!(
        run(port.create_work(&create)).expect_err("id mismatch"),
        AssetsError::Unavailable("work command receipt mismatch".to_owned())
    );
    let port = cmd_http(CmdRec::new(
        409,
        r#"{"error":{"code":"CONFLICT","message":"The record changed."}}"#,
    ));
    assert_eq!(
        run(port.start_work("w1", &change_request())).expect_err("conflict"),
        AssetsError::Conflict("The record changed.".to_owned())
    );
    let port = cmd_http(CmdRec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.cancel_work("w1", &change_request())).expect_err("forbidden"),
        AssetsError::Forbidden
    );
}

fn work_view(
    state: &str,
    actor: &str,
    owner_eligible: bool,
    can_review: bool,
    can_create: bool,
) -> WorkDetailView {
    WorkDetailView {
        maintenance_settle_existing: None,
        work: WorkDetail {
            id: "w1".to_owned(),
            title: "Fix pump".to_owned(),
            asset_id: "ast1".to_owned(),
            asset_code: "AST-1".to_owned(),
            asset_name: "Pump".to_owned(),
            priority: "high".to_owned(),
            state: state.to_owned(),
            owner: "Nok".to_owned(),
            owner_id: "u1".to_owned(),
            scheduled_at: Some(1_735_689_600_000),
            downtime_started_at: None,
            downtime_ended_at: None,
            version: 3,
            owner_eligible,
            can_review,
            blocked_reason: String::new(),
            completion_evidence: String::new(),
            resulting_condition: String::new(),
        },
        can_create,
        people: Vec::new(),
        assets: Vec::new(),
        actor_id: actor.to_owned(),
        history: Vec::new(),
        stock: Vec::new(),
        lots: Vec::new(),
        consumptions: Vec::new(),
    }
}

#[test]
fn work_role_blockers_match_owner_and_reviewer_policy() {
    let owner = work_view("open", "u1", true, false, true);
    assert!(work_can_act(&owner));
    assert_eq!(work_blocker(&owner), None);
    assert_eq!(work_action_blocker(&owner, "start"), None);
    assert_eq!(work_action_blocker(&owner, "schedule"), None);
    assert_eq!(work_action_blocker(&owner, "cancel"), None);
    assert!(
        work_action_blocker(&owner, "complete")
            .expect("wrong-state blocker")
            .contains("cannot be complete")
    );

    let reviewer = work_view("in_progress", "u9", false, true, true);
    assert!(work_can_act(&reviewer));
    assert_eq!(work_action_blocker(&reviewer, "block"), None);
    assert_eq!(work_action_blocker(&reviewer, "complete"), None);
    assert!(
        work_action_blocker(&reviewer, "start")
            .expect("wrong-state blocker")
            .contains("in_progress")
    );

    let blocked = work_view("blocked", "u9", false, true, true);
    assert_eq!(work_action_blocker(&blocked, "resume"), None);
    assert!(work_action_blocker(&blocked, "start").is_some());

    let stranger = work_view("open", "u9", false, false, true);
    assert!(!work_can_act(&stranger));
    assert!(
        work_blocker(&stranger)
            .expect("owner blocker")
            .contains("current owner or an eligible reviewer")
    );
    assert!(
        work_action_blocker(&stranger, "start")
            .expect("owner blocker")
            .contains("current owner or an eligible reviewer")
    );

    let lapsed_owner = work_view("open", "u1", false, false, true);
    assert!(!work_can_act(&lapsed_owner));

    let read_only = work_view("open", "u9", false, true, false);
    assert!(!work_can_act(&read_only));
    assert!(
        work_blocker(&read_only)
            .expect("permission blocker")
            .contains("permission to change work")
    );

    let done = work_view("completed", "u9", false, true, true);
    assert!(
        work_blocker(&done)
            .expect("terminal blocker")
            .contains("cannot change further")
    );
    assert!(work_allowed_actions("completed").is_empty());
    assert!(work_allowed_actions("cancelled").is_empty());
    assert_eq!(
        work_allowed_actions("open"),
        ["schedule", "start", "cancel"]
    );
    assert_eq!(
        work_allowed_actions("scheduled"),
        ["schedule", "start", "cancel"]
    );
    assert_eq!(
        work_allowed_actions("in_progress"),
        ["block", "issue-part", "complete", "cancel"]
    );
    assert_eq!(work_allowed_actions("blocked"), ["resume", "cancel"]);
}

#[test]
fn work_input_errors_hold_server_boundaries() {
    assert_eq!(work_reason_error("Valid reason here"), None);
    assert_eq!(
        work_reason_error("no"),
        Some("Enter a reason between 3 and 2000 characters.")
    );
    assert_eq!(
        schedule_input_error("u2", 1_735_689_600_000, "Valid reason"),
        None
    );
    assert_eq!(
        schedule_input_error("", 1_735_689_600_000, "Valid reason"),
        Some("Choose an owner.")
    );
    assert_eq!(
        schedule_input_error("u2", 0, "Valid reason"),
        Some("Enter a valid scheduled time.")
    );
    assert_eq!(
        complete_input_error("good", "Verified on site", "Repair done"),
        None
    );
    assert_eq!(
        complete_input_error("broken", "Verified on site", "Repair done"),
        Some("Choose a resulting condition.")
    );
    assert!(
        complete_input_error("good", "ok", "Repair done")
            .expect("evidence error")
            .contains("evidence")
    );
    assert!(
        complete_input_error("good", "Verified on site", "no")
            .expect("reason error")
            .contains("reason")
    );

    assert_eq!(
        create_work_input_error(
            "ast1",
            4,
            "Fix pump seal",
            "high",
            "u1",
            "",
            "Seal is leaking"
        ),
        None
    );
    assert_eq!(
        create_work_input_error(
            "ast1",
            4,
            "Fix pump seal",
            "normal",
            "u1",
            "2025-01-01T09:30",
            "Seal is leaking"
        ),
        None
    );
    assert_eq!(
        create_work_input_error("", 4, "Fix pump seal", "high", "u1", "", "Seal is leaking"),
        Some("Choose an asset.")
    );
    assert_eq!(
        create_work_input_error(
            "ast1",
            0,
            "Fix pump seal",
            "high",
            "u1",
            "",
            "Seal is leaking"
        ),
        Some("Choose an asset.")
    );
    assert!(
        create_work_input_error("ast1", 4, "no", "high", "u1", "", "Seal is leaking")
            .expect("title error")
            .contains("title")
    );
    assert_eq!(
        create_work_input_error(
            "ast1",
            4,
            "Fix pump seal",
            "urgent",
            "u1",
            "",
            "Seal is leaking"
        ),
        Some("Choose a priority.")
    );
    assert_eq!(
        create_work_input_error(
            "ast1",
            4,
            "Fix pump seal",
            "high",
            "",
            "",
            "Seal is leaking"
        ),
        Some("Choose an owner.")
    );
    assert!(
        create_work_input_error(
            "ast1",
            4,
            "Fix pump seal",
            "high",
            "u1",
            "not a time",
            "Seal is leaking"
        )
        .expect("scheduled error")
        .contains("scheduled time")
    );
}

#[test]
fn work_datetime_ms_converts_utc_wall_time() {
    assert_eq!(work_datetime_ms("1970-01-01T00:01"), Some(60_000));
    assert_eq!(work_datetime_ms("1970-01-02T00:00"), Some(86_400_000));
    assert_eq!(
        work_datetime_ms("2025-01-01T00:00"),
        Some(1_735_689_600_000)
    );
    assert_eq!(
        work_datetime_ms("2025-01-01T00:00:30"),
        Some(1_735_689_600_000 + 30_000)
    );
    assert_eq!(
        work_datetime_ms("2026-11-06T09:30"),
        Some(1_793_957_400_000)
    );
    assert_eq!(work_datetime_ms("1970-01-01T00:00"), None);
    assert_eq!(work_datetime_ms("1969-12-31T23:59"), None);
    assert_eq!(work_datetime_ms("2025-02-30T10:00"), None);
    assert_eq!(work_datetime_ms("2025-01-01 10:00"), None);
    assert_eq!(work_datetime_ms("2025-01-01T24:00"), None);
    assert_eq!(work_datetime_ms("2025-01-01T10:60"), None);
    assert_eq!(work_datetime_ms(""), None);
    assert_eq!(work_datetime_ms("2025-01-01"), None);
    assert_eq!(
        scheduled_text(Some(1_735_689_600_000)),
        "2025-01-01 00:00 UTC"
    );
    assert_eq!(scheduled_text(None), "Not scheduled");
}

#[test]
fn work_intent_guards_block_changed_retry() {
    let held = WorkIntent::Change(
        "start",
        WorkChangeRequest {
            expected_version: 3,
            reason: "Starting the pump repair".to_owned(),
            idempotency_key: "assets-work-start-aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_owned(),
        },
    );
    let same = WorkIntent::Change(
        "start",
        WorkChangeRequest {
            expected_version: 3,
            reason: " Starting the pump repair ".to_owned(),
            idempotency_key: "assets-work-start-bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".to_owned(),
        },
    );
    assert!(same_work_intent(&held, &same));
    assert_eq!(held.action(), "start");
    assert_eq!(held.expected_version(), 3);
    let changed_reason = WorkIntent::Change(
        "start",
        WorkChangeRequest {
            reason: "A different reason now".to_owned(),
            ..WorkChangeRequest {
                expected_version: 3,
                reason: "Starting the pump repair".to_owned(),
                idempotency_key: ok_key(),
            }
        },
    );
    assert!(!same_work_intent(&held, &changed_reason));
    let scheduled = WorkIntent::Schedule(ScheduleRequest {
        expected_version: 3,
        owner_id: "u2".to_owned(),
        scheduled_at: 1_735_689_600_000,
        reason: "Starting the pump repair".to_owned(),
        idempotency_key: ok_key(),
    });
    assert!(!same_work_intent(&held, &scheduled));

    let create = CreateWorkRequest {
        asset_id: "ast1".to_owned(),
        asset_version: 4,
        title: "Fix pump seal".to_owned(),
        priority: "high".to_owned(),
        owner_id: "u1".to_owned(),
        scheduled_at: None,
        reason: "Seal is leaking oil".to_owned(),
        idempotency_key: ok_key(),
    };
    assert!(same_create_work(
        &create,
        &CreateWorkRequest {
            idempotency_key: "assets-work-create-cccccccccccccccccccccccccccccccc".to_owned(),
            ..create.clone()
        }
    ));
    assert!(!same_create_work(
        &create,
        &CreateWorkRequest {
            title: "Another title".to_owned(),
            ..create.clone()
        }
    ));
}

#[test]
fn create_work_blocker_gates_on_options() {
    let people = vec![PersonOption {
        id: "u1".to_owned(),
        name: "Nok".to_owned(),
    }];
    let assets = vec![WorkAssetOption {
        id: "ast1".to_owned(),
        code: "AST-1".to_owned(),
        name: "Pump".to_owned(),
        version: 4,
        condition: String::new(),
        lifecycle_status: String::new(),
    }];
    let ready = WorkWorkspaceView {
        can_create: true,
        people: people.clone(),
        assets: assets.clone(),
    };
    assert_eq!(create_work_blocker(&ready), None);
    let denied = WorkWorkspaceView {
        can_create: false,
        ..ready.clone()
    };
    assert!(
        create_work_blocker(&denied)
            .expect("permission blocker")
            .contains("permission to open work")
    );
    let occupied = WorkWorkspaceView {
        can_create: true,
        people,
        assets: Vec::new(),
    };
    assert!(
        create_work_blocker(&occupied)
            .expect("asset blocker")
            .contains("No available asset")
    );
    let unstaffed = WorkWorkspaceView {
        can_create: true,
        people: Vec::new(),
        assets,
    };
    assert!(
        create_work_blocker(&unstaffed)
            .expect("people blocker")
            .contains("No active people")
    );
}

#[test]
fn work_key_shape_is_action_prefixed_nonce() {
    let key = work_key("complete").expect("command key");
    assert!(key.starts_with("assets-work-complete-"));
    let nonce = key
        .strip_prefix("assets-work-complete-")
        .expect("nonce part");
    assert_eq!(nonce.len(), 32);
    assert!(nonce.bytes().all(|byte| byte.is_ascii_hexdigit()));
}

fn plan_row_json() -> &'static str {
    r#"{"id":"plan1","company_id":"co1","branch_id":"b1","department_id":null,"asset_id":"ast1","title":"Weekly inspection","priority":"high","owner_id":"u2","interval_days":7,"time_zone":"Asia/Bangkok","first_due_local":"2026-01-05T09:00","next_due_local":"2026-01-05T09:00","next_due_at":1767229200000,"lead_days":7,"status":"draft","version":2,"created_by":"u9","edited_by":"u9","approved_by":null,"approved_at":null,"created_at":1767229200000,"updated_at":1767229200000,"asset_code":"AST-1","asset_name":"Pump","owner_name":"Sam","owner_eligible":1}"#
}

fn plan_detail_body() -> String {
    format!(
        r#"{{"data":{{"plan":{},"canWrite":true,"canReview":true,"assetVersion":4,"actorId":"u9","people":[{{"id":"u2","name":"Sam"}}],"history":[{{"id":"e1","plan_id":"plan1","version":1,"action":"create","actor_id":"u9","reason":"Routine care","created_at":1767229200000}}],"occurrences":[{{"id":"occ1","plan_id":"plan1","plan_version":2,"work_order_id":"w1","due_local":"2026-01-05T09:00","due_at":1767229200000,"source_asset_version":4,"generated_by":"u2","generated_at":1767229200000,"status":"generated","work_version":1,"definition_json":"{{}}"}}]}},"context":{{}}}}"#,
        plan_row_json()
    )
}

#[test]
fn http_list_plans_parse_array_and_shape() {
    let body = format!(r#"{{"data":[{}],"context":{{}}}}"#, plan_row_json());
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let page = run(port.list_plans()).expect("plan page");
    assert_eq!(page.items.len(), 1);
    let plan = &page.items[0];
    assert_eq!(plan.id, "plan1");
    assert_eq!(plan.title, "Weekly inspection");
    assert_eq!(plan.asset_code, "AST-1");
    assert_eq!(plan.state, "draft");
    assert_eq!(plan.interval_days, 7);
    assert_eq!(plan.lead_days, 7);
    assert_eq!(plan.next_due_at, 1_767_229_200_000);
    assert!(plan.owner_eligible);
    let rows = plan_rows(&page);
    assert_eq!(rows[0].title, "AST-1 · Weekly inspection");
    assert_eq!(
        rows[0].sub,
        "Preventive · every 7 days · Asia/Bangkok · high · draft"
    );
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/maintenance/plans"
    );
}

#[test]
fn http_list_plans_malformed_is_unavailable_not_empty() {
    let port = http(Rec::new(200, r#"{"data":{"items":[]},"context":{}}"#));
    assert_eq!(
        run(port.list_plans()).expect_err("object data must fail"),
        AssetsError::Unavailable("missing plan list".to_owned())
    );
    let body = format!(r#"{{"data":[{{"id":"plan1","asset_id":"ast1"}}],"context":{{}}}}"#);
    let port = http(Rec::new(200, &body));
    assert_eq!(
        run(port.list_plans()).expect_err("short row must fail"),
        AssetsError::Unavailable("malformed plan row".to_owned())
    );
    let body = format!(
        r#"{{"data":[{}],"context":{{}}}}"#,
        plan_row_json().replace("\"owner_eligible\":1", "\"owner_eligible\":2")
    );
    let port = http(Rec::new(200, &body));
    assert_eq!(
        run(port.list_plans()).expect_err("bad flag must fail"),
        AssetsError::Unavailable("malformed plan row".to_owned())
    );
}

#[test]
fn http_get_plan_detail_parse_by_id() {
    let rec = Rec::new(200, &plan_detail_body());
    let port = http(rec.clone());
    let got = run(port.get_plan_detail("plan1")).expect("plan detail");
    let view = got.expect("some detail");
    assert_eq!(view.plan.id, "plan1");
    assert_eq!(view.plan.state, "draft");
    assert!(view.can_write);
    assert!(view.can_review);
    assert_eq!(view.asset_version, Some(4));
    assert_eq!(view.actor_id, "u9");
    assert_eq!(view.people.len(), 1);
    assert_eq!(view.history.len(), 1);
    assert_eq!(view.history[0].action, "create");
    assert_eq!(view.occurrences.len(), 1);
    assert_eq!(view.occurrences[0].work_order_id, "w1");
    assert_eq!(view.occurrences[0].due_at, 1_767_229_200_000);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/maintenance/plans?id=plan1"
    );
}

#[test]
fn http_plan_detail_not_found_none_generic_and_denied_are_errors() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"MAINTENANCE_PLAN_NOT_FOUND","message":"Preventive plan not found in this scope."}}"#,
    ));
    assert_eq!(run(port.get_plan_detail("plan9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    assert_eq!(
        run(port.get_plan_detail("plan9")).expect_err("generic 404 must fail"),
        AssetsError::Unavailable("Not found.".to_owned())
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.get_plan_detail("plan1")).expect_err("denied detail must fail"),
        AssetsError::Forbidden
    );
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    assert_eq!(
        run(port.get_plan_detail("")).expect_err("empty id must fail"),
        AssetsError::Invalid("plan id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = http(Rec::new(200, &plan_detail_body()));
    assert_eq!(
        run(port.get_plan_detail("plan9")).expect_err("id mismatch must fail"),
        AssetsError::Unavailable("plan id mismatch".to_owned())
    );
}

fn create_plan_request() -> CreatePlanRequest {
    CreatePlanRequest {
        asset_id: "ast1".to_owned(),
        asset_version: 4,
        title: "Weekly inspection".to_owned(),
        priority: "high".to_owned(),
        owner_id: "u2".to_owned(),
        interval_days: 7,
        first_due_at: 1_767_229_200_000,
        time_zone: "Asia/Bangkok".to_owned(),
        lead_days: 7,
        reason: "Routine care".to_owned(),
        idempotency_key: ok_key(),
    }
}

#[test]
fn http_create_plan_posts_real_command_and_receipt() {
    let rec = CmdRec::new(
        200,
        r#"{"data":{"id":"maintenance-plan-assets-test-key-0001","version":1,"status":"draft"},"context":{}}"#,
    );
    let port = cmd_http(rec.clone());
    let outcome = run(port.create_plan(&create_plan_request())).expect("create outcome");
    assert_eq!(outcome.id, "maintenance-plan-assets-test-key-0001");
    assert_eq!(outcome.version, 1);
    assert_eq!(outcome.status, "draft");
    assert_eq!(outcome.work_order_id, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/maintenance/plans"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("assets-test-key-0001")
    );
    let body: serde_json::Value =
        serde_json::from_str(&calls[0].3).expect("command body must be json");
    assert!(body.get("id").is_none());
    assert_eq!(body["assetId"], "ast1");
    assert_eq!(body["assetVersion"], 4);
    assert_eq!(body["title"], "Weekly inspection");
    assert_eq!(body["intervalDays"], 7);
    assert_eq!(body["firstDueAt"], 1_767_229_200_000_i64);
    assert_eq!(body["timeZone"], "Asia/Bangkok");
    assert_eq!(body["leadDays"], 7);
    assert_eq!(body["reason"], "Routine care");
}

#[test]
fn http_revise_plan_posts_id_and_expected_version() {
    let rec = CmdRec::new(
        200,
        r#"{"data":{"id":"plan1","version":3,"status":"draft"},"context":{}}"#,
    );
    let port = cmd_http(rec.clone());
    let request = RevisePlanRequest {
        expected_version: 2,
        title: "Daily inspection".to_owned(),
        ..RevisePlanRequest {
            expected_version: 2,
            asset_id: "ast1".to_owned(),
            asset_version: 4,
            title: "Weekly inspection".to_owned(),
            priority: "high".to_owned(),
            owner_id: "u2".to_owned(),
            interval_days: 7,
            first_due_at: 1_767_229_200_000,
            time_zone: "Asia/Bangkok".to_owned(),
            lead_days: 7,
            reason: "Routine care".to_owned(),
            idempotency_key: ok_key(),
        }
    };
    let outcome = run(port.revise_plan("plan1", &request)).expect("revise outcome");
    assert_eq!(outcome.version, 3);
    assert_eq!(outcome.status, "draft");
    let calls = rec.calls();
    let body: serde_json::Value =
        serde_json::from_str(&calls[0].3).expect("command body must be json");
    assert_eq!(body["id"], "plan1");
    assert_eq!(body["expectedVersion"], 2);
    assert_eq!(body["title"], "Daily inspection");
    assert!(body.get("action").is_none());
}

#[test]
fn http_plan_actions_post_each_action() {
    let cases: [(&str, &str, &str); 4] = [
        (
            "activate",
            "active",
            r#"{"data":{"id":"plan1","version":3,"status":"active"},"context":{}}"#,
        ),
        (
            "generate",
            "active",
            r#"{"data":{"id":"plan1","version":3,"status":"active","workOrderId":"maintenance-assets-test-key-0001:work","nextDueAt":1767836400000,"nextDueLocal":"2026-01-12T09:00"},"context":{}}"#,
        ),
        (
            "pause",
            "paused",
            r#"{"data":{"id":"plan1","version":3,"status":"paused"},"context":{}}"#,
        ),
        (
            "cancel",
            "cancelled",
            r#"{"data":{"id":"plan1","version":3,"status":"cancelled"},"context":{}}"#,
        ),
    ];
    for (action, status, reply) in cases {
        let rec = CmdRec::new(200, reply);
        let port = cmd_http(rec.clone());
        let request = PlanChangeRequest {
            expected_version: 2,
            reason: "Reviewed plan".to_owned(),
            idempotency_key: ok_key(),
        };
        let outcome = match action {
            "activate" => run(port.activate_plan("plan1", &request)),
            "generate" => run(port.generate_plan("plan1", &request)),
            "pause" => run(port.pause_plan("plan1", &request)),
            _ => run(port.cancel_plan("plan1", &request)),
        }
        .expect("plan action outcome");
        assert_eq!(outcome.id, "plan1");
        assert_eq!(outcome.version, 3);
        assert_eq!(outcome.status, status);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        let body: serde_json::Value =
            serde_json::from_str(&calls[0].3).expect("command body must be json");
        assert_eq!(body["id"], "plan1");
        assert_eq!(body["action"], action);
        assert_eq!(body["expectedVersion"], 2);
        if action == "generate" {
            assert_eq!(
                outcome.work_order_id.as_deref(),
                Some("maintenance-assets-test-key-0001:work")
            );
            assert_eq!(outcome.next_due_at, Some(1_767_836_400_000));
            assert_eq!(outcome.next_due_local.as_deref(), Some("2026-01-12T09:00"));
        }
    }
}

#[test]
fn http_generate_plan_exact_request_and_receipt_denials() {
    let request = PlanChangeRequest {
        expected_version: 2,
        reason: "Reviewed plan".to_owned(),
        idempotency_key: ok_key(),
    };
    let rec = CmdRec::new(
        200,
        r#"{"data":{"id":"plan1","version":3,"status":"active","workOrderId":"maintenance-assets-test-key-0001:work","nextDueAt":1767836400000,"nextDueLocal":"2026-01-12T09:00"},"context":{}}"#,
    );
    let port = cmd_http(rec.clone());
    let outcome = run(port.generate_plan("plan1", &request)).expect("generate outcome");
    assert_eq!(
        outcome.work_order_id.as_deref(),
        Some("maintenance-assets-test-key-0001:work")
    );
    assert_eq!(outcome.next_due_at, Some(1_767_836_400_000));
    assert_eq!(outcome.next_due_local.as_deref(), Some("2026-01-12T09:00"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/maintenance/plans"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-assignment"),
        Some("asg1")
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("assets-test-key-0001")
    );
    let body: serde_json::Value =
        serde_json::from_str(&calls[0].3).expect("command body must be json");
    assert_eq!(body["id"], "plan1");
    assert_eq!(body["action"], "generate");
    assert_eq!(body["expectedVersion"], 2);
    assert_eq!(body["reason"], "Reviewed plan");
    assert!(body.get("companyId").is_none());
    let denied: [(&str, &str); 8] = [
        (
            "bare generate receipt",
            r#"{"data":{"id":"plan1","version":3,"status":"active"},"context":{}}"#,
        ),
        (
            "missing work order receipt",
            r#"{"data":{"id":"plan1","version":3,"status":"active","nextDueAt":1767836400000,"nextDueLocal":"2026-01-12T09:00"},"context":{}}"#,
        ),
        (
            "missing next due receipt",
            r#"{"data":{"id":"plan1","version":3,"status":"active","workOrderId":"maintenance-assets-test-key-0001:work","nextDueLocal":"2026-01-12T09:00"},"context":{}}"#,
        ),
        (
            "missing next due local receipt",
            r#"{"data":{"id":"plan1","version":3,"status":"active","workOrderId":"maintenance-assets-test-key-0001:work","nextDueAt":1767836400000},"context":{}}"#,
        ),
        (
            "empty next due local receipt",
            r#"{"data":{"id":"plan1","version":3,"status":"active","workOrderId":"maintenance-assets-test-key-0001:work","nextDueAt":1767836400000,"nextDueLocal":""},"context":{}}"#,
        ),
        (
            "generate id mismatch",
            r#"{"data":{"id":"other","version":3,"status":"active","workOrderId":"maintenance-assets-test-key-0001:work","nextDueAt":1767836400000,"nextDueLocal":"2026-01-12T09:00"},"context":{}}"#,
        ),
        (
            "generate stale version receipt",
            r#"{"data":{"id":"plan1","version":9,"status":"active","workOrderId":"maintenance-assets-test-key-0001:work","nextDueAt":1767836400000,"nextDueLocal":"2026-01-12T09:00"},"context":{}}"#,
        ),
        (
            "generate wrong work identity receipt",
            r#"{"data":{"id":"plan1","version":3,"status":"active","workOrderId":"maintenance-assets-test-key-0001","nextDueAt":1767836400000,"nextDueLocal":"2026-01-12T09:00"},"context":{}}"#,
        ),
    ];
    for (label, reply) in denied {
        let rec = CmdRec::new(200, reply);
        let port = cmd_http(rec.clone());
        assert_eq!(
            run(port.generate_plan("plan1", &request)).expect_err(label),
            AssetsError::Unavailable("plan command receipt mismatch".to_owned())
        );
        assert_eq!(rec.calls().len(), 1);
    }
}

#[test]
fn http_plan_validation_and_receipt_mismatch_fail_locally() {
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    let mut bad = create_plan_request();
    bad.interval_days = 0;
    assert!(matches!(
        run(port.create_plan(&bad)).expect_err("interval bound must fail"),
        AssetsError::Invalid(_)
    ));
    bad = create_plan_request();
    bad.lead_days = 61;
    assert!(matches!(
        run(port.create_plan(&bad)).expect_err("lead bound must fail"),
        AssetsError::Invalid(_)
    ));
    bad = create_plan_request();
    bad.time_zone = String::new();
    assert_eq!(
        run(port.create_plan(&bad)).expect_err("zone required"),
        AssetsError::Invalid("Enter a plan time zone.".to_owned())
    );
    bad = create_plan_request();
    bad.idempotency_key = "bad key!".to_owned();
    assert!(matches!(
        run(port.create_plan(&bad)).expect_err("bad key must fail"),
        AssetsError::Invalid(_)
    ));
    let request = PlanChangeRequest {
        expected_version: 0,
        reason: "Reviewed plan".to_owned(),
        idempotency_key: ok_key(),
    };
    assert_eq!(
        run(port.activate_plan("plan1", &request)).expect_err("version required"),
        AssetsError::Invalid("Refresh to load the current plan version.".to_owned())
    );
    assert!(rec.calls().is_empty());
    let rec = CmdRec::new(
        200,
        r#"{"data":{"id":"maintenance-plan-other","version":1,"status":"draft"},"context":{}}"#,
    );
    let port = cmd_http(rec);
    assert_eq!(
        run(port.create_plan(&create_plan_request())).expect_err("mismatch must fail"),
        AssetsError::Unavailable("plan command receipt mismatch".to_owned())
    );
}

fn plan_view(
    state: &str,
    actor: &str,
    can_write: bool,
    can_review: bool,
    owner_eligible: bool,
) -> PlanDetailView {
    PlanDetailView {
        plan: Plan {
            id: "plan1".to_owned(),
            title: "Weekly inspection".to_owned(),
            asset_id: "ast1".to_owned(),
            asset_code: "AST-1".to_owned(),
            asset_name: "Pump".to_owned(),
            priority: "high".to_owned(),
            owner: "Sam".to_owned(),
            owner_id: "u2".to_owned(),
            interval_days: 7,
            time_zone: "Asia/Bangkok".to_owned(),
            first_due_local: "2026-01-05T09:00".to_owned(),
            next_due_local: "2026-01-05T09:00".to_owned(),
            next_due_at: 1_767_229_200_000,
            lead_days: 7,
            state: state.to_owned(),
            version: 2,
            created_by: "u9".to_owned(),
            edited_by: "u9".to_owned(),
            owner_eligible,
        },
        can_write,
        can_review,
        asset_version: Some(4),
        people: Vec::new(),
        actor_id: actor.to_owned(),
        history: Vec::new(),
        occurrences: Vec::new(),
    }
}

#[test]
fn plan_role_gates_match_server_policy() {
    let reviewer = plan_view("draft", "rev9", true, true, true);
    assert_eq!(plan_allowed_actions(&reviewer), vec!["activate", "cancel"]);
    assert_eq!(plan_action_blocker(&reviewer, "activate"), None);
    assert_eq!(plan_blocker(&reviewer), None);
    let editor = plan_view("draft", "u9", true, true, true);
    assert!(!plan_allowed_actions(&editor).contains(&"activate"));
    assert!(
        plan_action_blocker(&editor, "activate")
            .expect("self activation blocker")
            .contains("other than the editor")
    );
    let writer = plan_view("draft", "rev9", true, false, true);
    assert!(plan_allowed_actions(&writer).is_empty());
    let stale_owner = plan_view("draft", "rev9", true, true, false);
    assert!(!plan_allowed_actions(&stale_owner).contains(&"activate"));
    let owner = plan_view("active", "u2", true, false, true);
    assert!(plan_is_owner(&owner));
    assert_eq!(plan_allowed_actions(&owner), vec!["generate"]);
    let reviewer_active = plan_view("active", "rev9", true, true, true);
    assert_eq!(
        plan_allowed_actions(&reviewer_active),
        vec!["generate", "pause", "cancel"]
    );
    let stranger = plan_view("active", "u7", true, false, true);
    assert!(plan_allowed_actions(&stranger).is_empty());
    assert!(
        plan_action_blocker(&stranger, "generate")
            .expect("generate blocker")
            .contains("assigned owner or an eligible reviewer")
    );
    let draft_owner = plan_view("draft", "u2", true, false, true);
    assert!(!plan_allowed_actions(&draft_owner).contains(&"generate"));
    let paused_reviewer = plan_view("paused", "rev9", true, true, true);
    assert!(plan_allowed_actions(&paused_reviewer).contains(&"activate"));
    assert!(!plan_allowed_actions(&paused_reviewer).contains(&"pause"));
    let cancelled = plan_view("cancelled", "rev9", true, true, true);
    assert!(plan_allowed_actions(&cancelled).is_empty());
    assert!(
        plan_blocker(&cancelled)
            .expect("cancelled blocker")
            .contains("cancelled")
    );
    let read_only = plan_view("active", "u2", false, false, true);
    assert!(plan_allowed_actions(&read_only).is_empty());
    assert!(
        plan_action_blocker(&read_only, "generate")
            .expect("write blocker")
            .contains("permission to change preventive plans")
    );
    let blank_actor = plan_view("draft", "", true, true, true);
    assert!(!plan_allowed_actions(&blank_actor).contains(&"activate"));
}

#[test]
fn revise_and_create_plan_blockers_follow_server_admission() {
    let creator = plan_view("draft", "u9", true, false, true);
    assert_eq!(revise_blocker(&creator), None);
    let reviewer = plan_view("draft", "rev9", true, true, true);
    assert_eq!(revise_blocker(&reviewer), None);
    let stranger = plan_view("draft", "u7", true, false, true);
    assert!(
        revise_blocker(&stranger)
            .expect("requester blocker")
            .contains("requester or an eligible reviewer")
    );
    let active = plan_view("active", "u9", true, true, true);
    assert!(
        revise_blocker(&active)
            .expect("pause first blocker")
            .contains("Pause this plan before revising")
    );
    let mut no_asset_version = plan_view("draft", "u9", true, false, true);
    no_asset_version.asset_version = None;
    assert!(
        revise_blocker(&no_asset_version)
            .expect("asset version blocker")
            .contains("no current asset version")
    );
    let read_only = plan_view("draft", "u9", false, false, true);
    assert!(
        revise_blocker(&read_only)
            .expect("write blocker")
            .contains("permission to revise preventive plans")
    );
    let workspace = WorkWorkspaceView {
        can_create: true,
        people: vec![PersonOption {
            id: "u2".to_owned(),
            name: "Sam".to_owned(),
        }],
        assets: vec![WorkAssetOption {
            id: "ast1".to_owned(),
            code: "AST-1".to_owned(),
            name: "Pump".to_owned(),
            version: 4,
            condition: String::new(),
            lifecycle_status: String::new(),
        }],
    };
    assert_eq!(create_plan_blocker(&workspace), None);
    let denied = WorkWorkspaceView {
        can_create: false,
        ..workspace.clone()
    };
    assert!(
        create_plan_blocker(&denied)
            .expect("permission blocker")
            .contains("permission to create preventive plans")
    );
    let unstaffed = WorkWorkspaceView {
        can_create: true,
        people: Vec::new(),
        ..workspace
    };
    assert!(
        create_plan_blocker(&unstaffed)
            .expect("people blocker")
            .contains("No active people")
    );
}

#[test]
fn plan_save_input_errors_hold_server_boundaries() {
    let valid = plan_save_input_error(
        "ast1",
        4,
        "Weekly inspection",
        "high",
        "u2",
        "7",
        "2026-01-05T09:00",
        "Asia/Bangkok",
        "7",
        "Routine care",
    );
    assert_eq!(valid, None);
    assert_eq!(
        plan_save_input_error(
            "",
            4,
            "Weekly inspection",
            "high",
            "u2",
            "7",
            "2026-01-05T09:00",
            "Asia/Bangkok",
            "7",
            "Routine care"
        ),
        Some("Choose an asset.")
    );
    assert_eq!(
        plan_save_input_error(
            "ast1",
            0,
            "Weekly inspection",
            "high",
            "u2",
            "7",
            "2026-01-05T09:00",
            "Asia/Bangkok",
            "7",
            "Routine care"
        ),
        Some("Choose an asset.")
    );
    assert_eq!(
        plan_save_input_error(
            "ast1",
            4,
            "ab",
            "high",
            "u2",
            "7",
            "2026-01-05T09:00",
            "Asia/Bangkok",
            "7",
            "Routine care"
        ),
        Some("Enter a title between 3 and 160 characters.")
    );
    assert_eq!(
        plan_save_input_error(
            "ast1",
            4,
            "Weekly inspection",
            "urgent",
            "u2",
            "7",
            "2026-01-05T09:00",
            "Asia/Bangkok",
            "7",
            "Routine care"
        ),
        Some("Choose a priority.")
    );
    assert_eq!(
        plan_save_input_error(
            "ast1",
            4,
            "Weekly inspection",
            "high",
            "",
            "7",
            "2026-01-05T09:00",
            "Asia/Bangkok",
            "7",
            "Routine care"
        ),
        Some("Choose an owner.")
    );
    for interval in ["0", "3651", "abc", ""] {
        assert_eq!(
            plan_save_input_error(
                "ast1",
                4,
                "Weekly inspection",
                "high",
                "u2",
                interval,
                "2026-01-05T09:00",
                "Asia/Bangkok",
                "7",
                "Routine care"
            ),
            Some("Enter a repeat interval between 1 and 3650 days."),
            "interval {interval}"
        );
    }
    assert_eq!(
        plan_save_input_error(
            "ast1",
            4,
            "Weekly inspection",
            "high",
            "u2",
            "3650",
            "2026-01-05T09:00",
            "Asia/Bangkok",
            "60",
            "Routine care"
        ),
        None
    );
    for due in ["2025-02-30T09:00", "not-a-date", ""] {
        assert_eq!(
            plan_save_input_error(
                "ast1",
                4,
                "Weekly inspection",
                "high",
                "u2",
                "7",
                due,
                "Asia/Bangkok",
                "7",
                "Routine care"
            ),
            Some("Enter a valid first due time."),
            "due {due}"
        );
    }
    assert_eq!(
        plan_save_input_error(
            "ast1",
            4,
            "Weekly inspection",
            "high",
            "u2",
            "7",
            "2026-01-05T09:00",
            "",
            "7",
            "Routine care"
        ),
        Some("Enter a plan time zone.")
    );
    for lead in ["-1", "61", "abc"] {
        assert_eq!(
            plan_save_input_error(
                "ast1",
                4,
                "Weekly inspection",
                "high",
                "u2",
                "7",
                "2026-01-05T09:00",
                "Asia/Bangkok",
                lead,
                "Routine care"
            ),
            Some("Enter a planning window between 0 and 60 days."),
            "lead {lead}"
        );
    }
    assert_eq!(
        plan_save_input_error(
            "ast1",
            4,
            "Weekly inspection",
            "high",
            "u2",
            "7",
            "2026-01-05T09:00",
            "Asia/Bangkok",
            "7",
            "ab"
        ),
        Some("Enter a reason between 3 and 2000 characters.")
    );
}

#[test]
fn plan_intent_guards_block_changed_retry() {
    let created = create_plan_request();
    assert!(same_create_plan(&created, &created));
    let mut changed = create_plan_request();
    changed.interval_days = 30;
    assert!(!same_create_plan(&created, &changed));
    let revise = RevisePlanRequest {
        expected_version: 2,
        asset_id: "ast1".to_owned(),
        asset_version: 4,
        title: "Weekly inspection".to_owned(),
        priority: "high".to_owned(),
        owner_id: "u2".to_owned(),
        interval_days: 7,
        first_due_at: 1_767_229_200_000,
        time_zone: "Asia/Bangkok".to_owned(),
        lead_days: 7,
        reason: "Routine care".to_owned(),
        idempotency_key: ok_key(),
    };
    assert!(same_revise_plan(&revise, &revise));
    let mut changed_revise = revise.clone();
    changed_revise.title = "Daily inspection".to_owned();
    assert!(!same_revise_plan(&revise, &changed_revise));
    let held = PlanIntent::Change(
        "activate",
        PlanChangeRequest {
            expected_version: 2,
            reason: "Reviewed plan".to_owned(),
            idempotency_key: ok_key(),
        },
    );
    assert!(same_plan_intent(&held, &held));
    let other_action = PlanIntent::Change(
        "pause",
        PlanChangeRequest {
            expected_version: 2,
            reason: "Reviewed plan".to_owned(),
            idempotency_key: ok_key(),
        },
    );
    assert!(!same_plan_intent(&held, &other_action));
    assert_eq!(held.action(), "activate");
    assert_eq!(held.expected_version(), 2);
}

#[test]
fn plan_key_shape_and_datetime_input_round_trip() {
    let key = plan_key("generate").expect("command key");
    assert!(key.starts_with("assets-plan-generate-"));
    let nonce = key
        .strip_prefix("assets-plan-generate-")
        .expect("nonce part");
    assert_eq!(nonce.len(), 32);
    assert!(nonce.bytes().all(|byte| byte.is_ascii_hexdigit()));
    let ms = work_datetime_ms("2026-03-07T02:30").expect("wall time");
    assert_eq!(datetime_input_text(ms), "2026-03-07T02:30");
    assert_eq!(work_datetime_ms(&datetime_input_text(ms)), Some(ms));
    let epoch_ms = work_datetime_ms("2025-01-01T00:00").expect("epoch wall time");
    assert_eq!(datetime_input_text(epoch_ms), "2025-01-01T00:00");
}

fn issue_request() -> IssuePartRequest {
    IssuePartRequest {
        expected_version: 3,
        warehouse_id: "wh1".to_owned(),
        product_id: "prod1".to_owned(),
        quantity_milli: 5_000,
        entry_date: "2025-01-15".to_owned(),
        allocations: vec![
            LotAllocation {
                lot_id: "lot1".to_owned(),
                quantity_milli: 3_000,
                balance_version: 2,
            },
            LotAllocation {
                lot_id: "lot2".to_owned(),
                quantity_milli: 2_000,
                balance_version: 1,
            },
        ],
        reason: "Fitted new bearing".to_owned(),
        idempotency_key: ok_key(),
    }
}

#[test]
fn http_issue_part_posts_real_command_and_receipt() {
    let rec = CmdRec::new(
        200,
        r#"{"data":{"id":"w1","version":4,"status":"in_progress"},"context":{}}"#,
    );
    let port = cmd_http(rec.clone());
    let outcome = run(port.issue_part("w1", &issue_request())).expect("issue outcome");
    assert_eq!(outcome.id, "w1");
    assert_eq!(outcome.version, 4);
    assert_eq!(outcome.status, "in_progress");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/maintenance"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(ok_key().as_str())
    );
    let body = &calls[0].3;
    for fragment in [
        r#""action":"issue-part""#,
        r#""expectedVersion":3"#,
        r#""warehouseId":"wh1""#,
        r#""productId":"prod1""#,
        r#""quantityMilli":5000"#,
        r#""entryDate":"2025-01-15""#,
        r#""lotId":"lot1","quantityMilli":3000,"balanceVersion":2"#,
        r#""lotId":"lot2","quantityMilli":2000,"balanceVersion":1"#,
        r#""reason":"Fitted new bearing""#,
    ] {
        assert!(body.contains(fragment), "missing {fragment} in {body}");
    }
}

#[test]
fn http_issue_part_validation_and_receipt_mismatch_fail_locally() {
    let mut request = issue_request();
    request.quantity_milli = 0;
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.issue_part("w1", &request)).expect_err("zero quantity must fail"),
        AssetsError::Invalid("Enter a quantity greater than zero.".to_owned())
    );
    assert!(rec.calls().is_empty());

    let mut request = issue_request();
    request.entry_date = "2025-02-30".to_owned();
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.issue_part("w1", &request)).expect_err("bad entry date must fail"),
        AssetsError::Invalid("Enter a real date in YYYY-MM-DD form.".to_owned())
    );
    assert!(rec.calls().is_empty());

    let mut request = issue_request();
    request.allocations = (0..201)
        .map(|index| LotAllocation {
            lot_id: format!("lot{index}"),
            quantity_milli: 1_000,
            balance_version: 1,
        })
        .collect();
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.issue_part("w1", &request)).expect_err("oversized allocations must fail"),
        AssetsError::Invalid("Allocate at most 200 lots.".to_owned())
    );
    assert!(rec.calls().is_empty());

    let mut request = issue_request();
    request.allocations[0].quantity_milli = 0;
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.issue_part("w1", &request)).expect_err("zero lot quantity must fail"),
        AssetsError::Invalid("Enter a lot quantity greater than zero.".to_owned())
    );
    assert!(rec.calls().is_empty());

    let mut request = issue_request();
    request.allocations[0].balance_version = 0;
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    assert!(matches!(
        run(port.issue_part("w1", &request)).expect_err("zero balance version must fail"),
        AssetsError::Invalid(_)
    ));
    assert!(rec.calls().is_empty());

    let port = cmd_http(CmdRec::new(
        200,
        r#"{"data":{"id":"w1","version":4,"status":"blocked"},"context":{}}"#,
    ));
    assert_eq!(
        run(port.issue_part("w1", &issue_request())).expect_err("wrong status must fail"),
        AssetsError::Unavailable("work command receipt mismatch".to_owned())
    );
    let port = cmd_http(CmdRec::new(
        200,
        r#"{"data":{"id":"w1","version":9,"status":"in_progress"},"context":{}}"#,
    ));
    assert_eq!(
        run(port.issue_part("w1", &issue_request())).expect_err("wrong version must fail"),
        AssetsError::Unavailable("work command receipt mismatch".to_owned())
    );
}

#[test]
fn http_work_detail_malformed_spares_are_unavailable_not_dropped() {
    let body = work_detail_body(1).replace("\"available_milli\":5000", "\"available_milli\":-1");
    let port = http(Rec::new(200, &body));
    assert_eq!(
        run(port.get_work_detail("w1")).expect_err("negative stock must fail"),
        AssetsError::Unavailable("malformed spare stock row".to_owned())
    );
    let body = work_detail_body(1).replace(
        "\"quantity_milli\":3000,\"version\":2",
        "\"quantity_milli\":3000,\"version\":0",
    );
    let port = http(Rec::new(200, &body));
    assert_eq!(
        run(port.get_work_detail("w1")).expect_err("zero lot version must fail"),
        AssetsError::Unavailable("malformed spare lot row".to_owned())
    );
    let body = work_detail_body(1).replace("\"spares\":{", "\"sparesX\":{");
    let port = http(Rec::new(200, &body));
    assert_eq!(
        run(port.get_work_detail("w1")).expect_err("missing spares must fail"),
        AssetsError::Unavailable("missing spares".to_owned())
    );
    let body = work_detail_body(1).replace("\"currency\":\"THB\",", "\"currencyX\":\"THB\",");
    let port = http(Rec::new(200, &body));
    assert_eq!(
        run(port.get_work_detail("w1")).expect_err("missing currency must fail"),
        AssetsError::Unavailable("malformed consumption row".to_owned())
    );
}

fn spare_view() -> WorkDetailView {
    let mut view = work_view("in_progress", "u1", true, false, true);
    view.stock = vec![
        SpareStockOption {
            warehouse_id: "wh1".to_owned(),
            warehouse_name: "Main store".to_owned(),
            product_id: "prod1".to_owned(),
            sku: "BRG-1".to_owned(),
            product_name: "Bearing".to_owned(),
            unit: "pcs".to_owned(),
            tracking_mode: "lot".to_owned(),
            available_milli: 5_000,
        },
        SpareStockOption {
            warehouse_id: "wh1".to_owned(),
            warehouse_name: "Main store".to_owned(),
            product_id: "prod2".to_owned(),
            sku: "SCR-2".to_owned(),
            product_name: "Screw".to_owned(),
            unit: "pcs".to_owned(),
            tracking_mode: "none".to_owned(),
            available_milli: 2_000,
        },
        SpareStockOption {
            warehouse_id: "wh1".to_owned(),
            warehouse_name: "Main store".to_owned(),
            product_id: "prod3".to_owned(),
            sku: "OLD-3".to_owned(),
            product_name: "Old part".to_owned(),
            unit: "pcs".to_owned(),
            tracking_mode: "lot".to_owned(),
            available_milli: 0,
        },
    ];
    view.lots = vec![
        SpareLotOption {
            lot_id: "lot1".to_owned(),
            warehouse_id: "wh1".to_owned(),
            product_id: "prod1".to_owned(),
            lot_code: "L-1".to_owned(),
            serial_number: String::new(),
            quantity_milli: 3_000,
            version: 2,
            expiry_date: Some("2026-12-31".to_owned()),
        },
        SpareLotOption {
            lot_id: "lot2".to_owned(),
            warehouse_id: "wh1".to_owned(),
            product_id: "prod1".to_owned(),
            lot_code: String::new(),
            serial_number: "SN-2".to_owned(),
            quantity_milli: 2_000,
            version: 1,
            expiry_date: None,
        },
        SpareLotOption {
            lot_id: "lot9".to_owned(),
            warehouse_id: "wh2".to_owned(),
            product_id: "prod1".to_owned(),
            lot_code: "L-9".to_owned(),
            serial_number: String::new(),
            quantity_milli: 9_000,
            version: 1,
            expiry_date: None,
        },
    ];
    view
}

#[test]
fn spare_quantity_and_labels_hold_milli_boundaries() {
    assert_eq!(quantity_milli_of("1"), Some(1_000));
    assert_eq!(quantity_milli_of("1.5"), Some(1_500));
    assert_eq!(quantity_milli_of("0.001"), Some(1));
    assert_eq!(quantity_milli_of(" 2.25 "), Some(2_250));
    assert_eq!(quantity_milli_of("1.2300"), Some(1_230));
    assert_eq!(quantity_milli_of("0"), None);
    assert_eq!(quantity_milli_of("0.000"), None);
    assert_eq!(quantity_milli_of("-1"), None);
    assert_eq!(quantity_milli_of("1.2345"), None);
    assert_eq!(quantity_milli_of(".5"), None);
    assert_eq!(quantity_milli_of("1."), None);
    assert_eq!(quantity_milli_of("1,000"), None);
    assert_eq!(quantity_milli_of(""), None);
    assert_eq!(quantity_milli_of("9007199254740991"), None);
    assert_eq!(milli_text(0), "0");
    assert_eq!(milli_text(1), "0.001");
    assert_eq!(milli_text(1_500), "1.5");
    assert_eq!(milli_text(2_000), "2");
    assert_eq!(milli_text(12_345), "12.345");
    assert_eq!(milli_text(-500), "-0.5");

    let view = spare_view();
    let choices = spare_choices(&view);
    assert_eq!(choices.len(), 2);
    assert_eq!(choices[0].product_id, "prod1");
    assert_eq!(
        spare_choice_label(choices[0]),
        "BRG-1 · Bearing · Main store · 5 pcs"
    );
    let lots = spare_lots_for(&view, choices[0]);
    assert_eq!(lots.len(), 2);
    assert_eq!(lot_label(lots[0], "pcs"), "L-1 · available 3 pcs");
    assert_eq!(lot_label(lots[1], "pcs"), "SN-2 · available 2 pcs");
    assert_eq!(work_after_status("issue-part"), "in_progress");
    assert_eq!(
        consumption_row(&Consumption {
            id: "c1".to_owned(),
            product_name: "Bearing".to_owned(),
            quantity_milli: 1_500,
            value_minor: 25_000,
            currency: "THB".to_owned(),
            journal_status: "posted".to_owned(),
        }),
        erpx_assets_product_ui::screens::Row {
            id: "c1".to_owned(),
            title: "Bearing · 1.5".to_owned(),
            sub: "posted".to_owned(),
            amount: "250.00 THB".to_owned(),
        }
    );
}

#[test]
fn issue_blockers_and_inputs_match_server_policy() {
    let view = spare_view();
    assert_eq!(issue_blocker(&view), None);
    assert_eq!(work_action_blocker(&view, "issue-part"), None);
    assert_eq!(
        issue_input_error(
            &view,
            "wh1",
            "prod1",
            "5",
            "2025-01-15",
            &[
                ("lot1".to_owned(), "3".to_owned()),
                ("lot2".to_owned(), "2".to_owned()),
            ],
            "Fitted new bearing"
        ),
        None
    );
    assert_eq!(
        issue_input_error(
            &view,
            "wh1",
            "prod2",
            "2",
            "2025-01-15",
            &[],
            "Used two screws"
        ),
        None
    );
    assert_eq!(
        issue_input_error(
            &view,
            "whX",
            "prod1",
            "1",
            "2025-01-15",
            &[],
            "Fitted a part"
        ),
        Some("Choose a spare part and warehouse.")
    );
    assert_eq!(
        issue_input_error(
            &view,
            "wh1",
            "prod3",
            "1",
            "2025-01-15",
            &[],
            "Fitted a part"
        ),
        Some("Choose an available spare part and warehouse.")
    );
    assert_eq!(
        issue_input_error(
            &view,
            "wh1",
            "prod1",
            "0",
            "2025-01-15",
            &[],
            "Fitted a part"
        ),
        Some("Enter a quantity greater than zero.")
    );
    assert_eq!(
        issue_input_error(
            &view,
            "wh1",
            "prod1",
            "6",
            "2025-01-15",
            &[],
            "Fitted a part"
        ),
        Some("The quantity exceeds available spare stock.")
    );
    assert_eq!(
        issue_input_error(
            &view,
            "wh1",
            "prod1",
            "1",
            "2025-02-30",
            &[],
            "Fitted a part"
        ),
        Some("Enter a real date in YYYY-MM-DD form.")
    );
    assert_eq!(
        issue_input_error(
            &view,
            "wh1",
            "prod1",
            "5",
            "2025-01-15",
            &[("lot1".to_owned(), "1".to_owned())],
            "Fitted new bearing"
        ),
        Some("Allocate the full issued quantity to the selected lots or serials.")
    );
    assert_eq!(
        issue_input_error(
            &view,
            "wh1",
            "prod1",
            "5",
            "2025-01-15",
            &[
                ("lot1".to_owned(), "4".to_owned()),
                ("lot2".to_owned(), "1".to_owned()),
            ],
            "Fitted new bearing"
        ),
        Some("A lot quantity exceeds the available lot balance.")
    );
    assert_eq!(
        issue_input_error(
            &view,
            "wh1",
            "prod1",
            "2",
            "2025-01-15",
            &[
                ("lot1".to_owned(), "1".to_owned()),
                ("lot1".to_owned(), "1".to_owned()),
            ],
            "Fitted new bearing"
        ),
        Some("Allocate each lot once.")
    );
    assert_eq!(
        issue_input_error(
            &view,
            "wh1",
            "prod1",
            "1",
            "2025-01-15",
            &[("lot9".to_owned(), "1".to_owned())],
            "Fitted new bearing"
        ),
        Some("Choose lots from the selected warehouse and product.")
    );
    assert_eq!(
        issue_input_error(
            &view,
            "wh1",
            "prod1",
            "1",
            "2025-01-15",
            &[("lot1".to_owned(), "abc".to_owned())],
            "Fitted new bearing"
        ),
        Some("Enter a lot quantity greater than zero, or leave it empty.")
    );
    assert_eq!(
        issue_input_error(
            &view,
            "wh1",
            "prod1",
            "5",
            "2025-01-15",
            &[
                ("lot1".to_owned(), "3".to_owned()),
                ("lot2".to_owned(), "2".to_owned()),
            ],
            "no"
        ),
        Some("Enter a reason between 3 and 2000 characters.")
    );
    let many: Vec<(String, String)> = (0..201)
        .map(|index| (format!("lot{index}"), "1".to_owned()))
        .collect();
    assert_eq!(
        issue_input_error(
            &view,
            "wh1",
            "prod1",
            "1",
            "2025-01-15",
            &many,
            "Fitted a part"
        ),
        Some("Allocate at most 200 lots.")
    );

    let empty = work_view("in_progress", "u1", true, false, true);
    assert!(
        issue_blocker(&empty)
            .expect("stock blocker")
            .contains("No available spare stock")
    );
    let stranger = spare_view();
    let mut stranger = stranger;
    stranger.actor_id = "u9".to_owned();
    stranger.work.owner_id = "u1".to_owned();
    assert!(
        issue_blocker(&stranger)
            .expect("owner blocker")
            .contains("current owner or an eligible reviewer")
    );
    let open = spare_view();
    let mut open = open;
    open.work.state = "open".to_owned();
    assert!(
        issue_blocker(&open)
            .expect("state blocker")
            .contains("cannot be issue-part")
    );
}

#[test]
fn issue_intent_guard_blocks_changed_retry() {
    let held = WorkIntent::IssuePart(issue_request());
    assert_eq!(held.action(), "issue-part");
    assert_eq!(held.expected_version(), 3);
    let mut same_request = issue_request();
    same_request.warehouse_id = " wh1 ".to_owned();
    same_request.reason = " Fitted new bearing ".to_owned();
    same_request.idempotency_key =
        "assets-work-issue-part-dddddddddddddddddddddddddddddddd".to_owned();
    assert!(same_work_intent(
        &held,
        &WorkIntent::IssuePart(same_request)
    ));
    let mut changed = issue_request();
    changed.quantity_milli = 4_000;
    assert!(!same_work_intent(&held, &WorkIntent::IssuePart(changed)));
    let mut changed = issue_request();
    changed.allocations[0].balance_version = 9;
    assert!(!same_work_intent(&held, &WorkIntent::IssuePart(changed)));
    assert!(!same_work_intent(
        &held,
        &WorkIntent::Change(
            "block",
            WorkChangeRequest {
                expected_version: 3,
                reason: "Fitted new bearing".to_owned(),
                idempotency_key: ok_key(),
            }
        )
    ));
}

const FIN_PAGE: &str = r#"{"data":{"workspace":{"companyId":"co1","available":true,"contextKey":null,"canCreate":true,"canReadPhysicalRegister":true,"canRegisterPhysical":false,"assets":[{"id":"fa1","assetNumber":"FA-1","name":"Pump","status":"in_service","version":3,"currency":"THB","costMinor":186400,"bookValueMinor":150000}],"detail":null,"accounts":[{"id":"acc1","chartId":"ch1","code":"1010","name":"Equipment","category":"asset","status":"active","currency":"THB"}],"periods":[{"id":"per1","name":"2026-01","startDate":"2026-01-01","endDate":"2026-01-31","state":"open"}],"dimensions":[{"id":"dim1","code":"dept","name":"Department","required":true}],"dimensionValues":[{"dimensionId":"dim1","code":"ops","name":"Ops"}],"unavailableReason":null},"prerequisites":{"companyId":"co1","available":true,"contextKey":null,"canCreateChart":false,"canCreateAccount":true,"canCreatePeriod":false,"canConfirmRate":false,"charts":[{"id":"ch1","name":"Thai GAAP","baseCurrency":"THB"}],"accounts":[{"id":"acc1","chartId":"ch1","code":"1010","name":"Equipment","category":"asset","currency":null,"controlKind":"none"}],"periods":[{"id":"per1","name":"2026-01","startDate":"2026-01-01","endDate":"2026-01-31","state":"open","version":2}],"rates":[{"id":"fx1","currency":"USD","effectiveDate":"2026-01-01","currencyPerUsd":"35.5","confirmedAt":1735689600}],"unavailableReason":null}},"context":{}}"#;

const FIN_DETAIL: &str = r#"{"data":{"workspace":{"companyId":"co1","available":true,"contextKey":null,"canCreate":true,"canReadPhysicalRegister":true,"canRegisterPhysical":false,"assets":[],"detail":{"asset":{"id":"fa1","assetNumber":"FA-1","name":"Pump","status":"draft","version":2,"currency":"THB","costMinor":186400,"bookValueMinor":186400,"chartId":"ch1","accountId":"acc1","depreciationAccountId":null,"depreciationExpenseAccountId":null,"residualMinor":0,"usefulLifeMonths":60,"inServiceDate":"2026-01-15","accumulatedDepreciationMinor":0,"activationJournalId":null,"canEdit":false,"canCancel":true,"canRecognize":true,"canPrepareDisposal":false},"disposals":[{"id":"d1","assetId":"fa1","status":"draft","version":1,"assetVersion":2,"entryDate":"2026-02-01","proceedsMinor":50000,"journalId":null,"canPost":true,"canCancel":false}],"events":[{"id":"e1","action":"create","assetVersion":1,"createdAt":1735689600}],"depreciations":[{"id":"dep1","month":"2026-02","entryDate":"2026-02-28","amountMinor":3106,"journalId":"jrn1"}],"physicalLinks":[{"id":"ast1","code":"AST-1","name":"Pump","status":"in_service","version":4}]},"accounts":[],"periods":[],"dimensions":[],"dimensionValues":[],"unavailableReason":null},"prerequisites":{"companyId":"co1","available":true,"contextKey":null,"canCreateChart":false,"canCreateAccount":true,"canCreatePeriod":false,"canConfirmRate":false,"charts":[],"accounts":[],"periods":[],"rates":[],"unavailableReason":null}},"context":{}}"#;

#[test]
fn http_list_financial_request_shape() {
    let rec = Rec::new(200, FIN_PAGE);
    let port = http(rec.clone());
    let page = run(port.list_financial()).expect("financial page");
    assert_eq!(page.items.len(), 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/assets/financial-assets"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "accept"), Some("application/json"));
}

#[test]
fn http_list_financial_parse_page_and_prerequisites() {
    let port = http(Rec::new(200, FIN_PAGE));
    let page = run(port.list_financial()).expect("financial page");
    assert!(page.available);
    assert!(page.can_create);
    assert!(page.can_read_physical_register);
    assert!(!page.can_register_physical);
    assert_eq!(page.unavailable_reason, None);
    let asset = &page.items[0];
    assert_eq!(asset.id, "fa1");
    assert_eq!(asset.asset_number, "FA-1");
    assert_eq!(asset.cost_minor, 186_400);
    assert_eq!(asset.book_value_minor, 150_000);
    let rows = financial_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "FA-1 · Pump");
    assert_eq!(rows[0].sub, "in_service · THB");
    assert_eq!(rows[0].amount, "1,500.00 THB");
    assert_eq!(page.accounts.len(), 1);
    assert_eq!(page.accounts[0].currency.as_deref(), Some("THB"));
    assert_eq!(page.accounts[0].control_kind, None);
    assert_eq!(page.periods.len(), 1);
    assert_eq!(page.periods[0].version, None);
    assert_eq!(page.dimensions.len(), 1);
    assert!(page.dimensions[0].required);
    assert_eq!(page.dimension_values[0].dimension_id, "dim1");
    let prereq = &page.prerequisites;
    assert!(prereq.available);
    assert!(prereq.can_create_account);
    assert!(!prereq.can_create_chart);
    assert_eq!(prereq.charts[0].base_currency, "THB");
    assert_eq!(prereq.accounts[0].control_kind.as_deref(), Some("none"));
    assert_eq!(prereq.periods[0].version, Some(2));
    assert_eq!(prereq.rates[0].currency_per_usd, "35.5");
    assert_eq!(chart_row(&prereq.charts[0]).title, "Thai GAAP · THB");
    assert_eq!(account_row(&prereq.accounts[0]).title, "1010 · Equipment");
    assert_eq!(period_row(&prereq.periods[0]).title, "2026-01 · open");
    assert_eq!(rate_row(&prereq.rates[0]).sub, "35.5");
}

#[test]
fn http_list_financial_unavailable_fails_closed() {
    let body = r#"{"data":{"workspace":{"companyId":"co1","available":false,"contextKey":null,"canCreate":false,"canReadPhysicalRegister":false,"canRegisterPhysical":false,"assets":[],"detail":null,"accounts":[],"periods":[],"dimensions":[],"dimensionValues":[],"unavailableReason":"purchase-required"},"prerequisites":{"companyId":"co1","available":false,"contextKey":null,"canCreateChart":false,"canCreateAccount":false,"canCreatePeriod":false,"canConfirmRate":false,"charts":[],"accounts":[],"periods":[],"rates":[],"unavailableReason":"authority-required"}},"context":{}}"#;
    let port = http(Rec::new(200, body));
    let page = run(port.list_financial()).expect("unavailable page still parses");
    assert!(!page.available);
    assert!(financial_rows(&page).is_empty());
    assert_eq!(
        financial_create_blocker(&page).as_deref(),
        Some("purchase-required")
    );
    assert_eq!(
        prerequisites_blocker(&page.prerequisites).as_deref(),
        Some("authority-required")
    );
}

#[test]
fn http_get_financial_detail_parse_caps() {
    let rec = Rec::new(200, FIN_DETAIL);
    let port = http(rec.clone());
    let view = run(port.get_financial_detail("fa1"))
        .expect("detail read")
        .expect("some detail");
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/assets/financial-assets/fa1"
    );
    let detail = &view.detail;
    assert_eq!(detail.asset_number, "FA-1");
    assert_eq!(detail.status, "draft");
    assert_eq!(detail.useful_life_months, 60);
    assert_eq!(detail.depreciation_account_id, None);
    assert_eq!(detail.activation_journal_id, None);
    assert!(!detail.can_edit);
    assert!(detail.can_cancel);
    assert!(detail.can_recognize);
    assert!(!detail.can_prepare_disposal);
    assert_eq!(view.disposals.len(), 1);
    assert!(view.disposals[0].can_post);
    assert!(!view.disposals[0].can_cancel);
    assert_eq!(view.disposals[0].journal_id, None);
    assert_eq!(disposal_row(&view.disposals[0]).amount, "500.00");
    assert_eq!(view.depreciations[0].journal_id, "jrn1");
    assert_eq!(depreciation_row(&view.depreciations[0]).amount, "31.06");
    assert_eq!(view.physical_links[0].code, "AST-1");
    assert_eq!(financial_link_row(&view.physical_links[0]).amount, "v4");
    assert_eq!(financial_event_row(&view.events[0]).amount, "v1");
    assert!(view.prerequisites.available);
}

#[test]
fn http_get_financial_detail_denied_register_read_with_links_fails_closed() {
    let denied = FIN_DETAIL.replace(
        "\"canReadPhysicalRegister\":true",
        "\"canReadPhysicalRegister\":false",
    );
    let port = http(Rec::new(200, &denied));
    assert_eq!(
        run(port.get_financial_detail("fa1")).expect_err("denied register read with links"),
        AssetsError::Unavailable("financial physical link register mismatch".to_owned())
    );
    let denied_empty = denied.replace(
        "\"physicalLinks\":[{\"id\":\"ast1\",\"code\":\"AST-1\",\"name\":\"Pump\",\"status\":\"in_service\",\"version\":4}]",
        "\"physicalLinks\":[]",
    );
    let port = http(Rec::new(200, &denied_empty));
    let view = run(port.get_financial_detail("fa1"))
        .expect("detail read")
        .expect("some detail");
    assert!(view.physical_links.is_empty());
}

#[test]
fn http_get_financial_detail_unrecognized_in_service_row_is_listed_not_malformed() {
    let body = r#"{"data":{"workspace":{"companyId":"co1","available":true,"contextKey":null,"canCreate":true,"canReadPhysicalRegister":true,"canRegisterPhysical":false,"assets":[],"detail":{"asset":{"id":"fa-live","assetNumber":"FA-LIVE","name":"Live shape","status":"in_service","version":2,"currency":"THB","costMinor":186400,"bookValueMinor":186400,"chartId":"ch1","accountId":"acc1","depreciationAccountId":null,"depreciationExpenseAccountId":null,"residualMinor":0,"usefulLifeMonths":60,"inServiceDate":"2026-01-15","accumulatedDepreciationMinor":0,"activationJournalId":null,"canEdit":false,"canCancel":false,"canRecognize":false,"canPrepareDisposal":false},"disposals":[],"events":[],"depreciations":[],"physicalLinks":[]},"accounts":[],"periods":[],"dimensions":[],"dimensionValues":[],"unavailableReason":null},"prerequisites":{"companyId":"co1","available":true,"contextKey":null,"canCreateChart":false,"canCreateAccount":true,"canCreatePeriod":false,"canConfirmRate":false,"charts":[],"accounts":[],"periods":[],"rates":[],"unavailableReason":null}},"context":{}}"#;
    let rec = Rec::new(200, body);
    let port = http(rec.clone());
    let view = run(port.get_financial_detail("fa-live"))
        .expect("detail read")
        .expect("some detail");
    assert_eq!(view.detail.status, "in_service");
    assert_eq!(view.detail.activation_journal_id, None);
    assert!(!view.detail.can_recognize);
    assert!(!view.detail.can_prepare_disposal);
}

#[test]
fn http_financial_errors_map_deterministically() {
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    assert_eq!(
        run(port.list_financial()).expect_err("must be unauthorized"),
        AssetsError::Unauthorized
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.get_financial_detail("fa1")).expect_err("must be forbidden"),
        AssetsError::Forbidden
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"ASSET_NOT_FOUND","message":"Asset not found."}}"#,
    ));
    assert_eq!(
        run(port.get_financial_detail("gone")).expect("missing detail"),
        None
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Workspace not found."}}"#,
    ));
    assert_eq!(
        run(port.get_financial_detail("fa1")).expect_err("workspace 404 must fail"),
        AssetsError::Unavailable("Workspace not found.".to_owned())
    );
    let rec = Rec::new(200, FIN_DETAIL);
    let port = http(rec.clone());
    let err = run(port.get_financial_detail("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        AssetsError::Invalid("financial asset id is required".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_financial_503_renders_unavailable_not_sign_in() {
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"ASSETS_FINANCIAL_READ_UNAVAILABLE","message":"The native Assets financial read is unavailable."}}"#,
    ));
    let err = run(port.list_financial()).expect_err("503 must fail");
    assert_eq!(
        err,
        AssetsError::Unavailable("The native Assets financial read is unavailable.".to_owned())
    );
    let line = error_line(&err);
    assert_eq!(line, "The native Assets financial read is unavailable.");
    assert!(!line.contains("Sign-in required"), "{line}");
    assert!(retryable(&err));
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in to continue."}}"#,
    ));
    let err = run(port.list_financial()).expect_err("401 must fail");
    assert_eq!(err, AssetsError::Unauthorized);
    assert!(error_line(&err).contains("Sign-in required"));
    let port = http(Rec::new(200, FIN_PAGE));
    let page = run(port.list_financial()).expect("200 unaffected");
    assert!(page.available);
    assert_eq!(page.items.len(), 1);
}

#[test]
fn http_financial_unstamped_401_renders_sign_in_without_expiry() {
    let rec = Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in to continue."}}"#,
    );
    let port = HttpAssetsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        rec.clone(),
    );
    let err = run(port.list_financial()).expect_err("unstamped 401 must fail");
    assert_eq!(err, AssetsError::Unauthorized);
    assert!(rec.calls()[0]
        .2
        .iter()
        .all(|(name, _)| !name.eq_ignore_ascii_case("x-erpx-context-company")));
    let line = financial_error_line(&err);
    assert_eq!(
        line,
        "Sign-in required. Sign in to view financial assets, then try again."
    );
    assert!(!line.contains("expired"), "{line}");
    assert!(!line.contains("session has expired"), "{line}");
    assert!(retryable(&err));
    assert!(error_line(&err).contains("session has expired"));
    let rec = Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in to continue."}}"#,
    );
    let port = HttpAssetsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        rec,
    );
    let err = run(port.get_financial_detail("fa1")).expect_err("unstamped detail 401 must fail");
    assert_eq!(err, AssetsError::Unauthorized);
    assert_eq!(
        financial_error_line(&err),
        "Sign-in required. Sign in to view financial assets, then try again."
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"ASSETS_FINANCIAL_READ_UNAVAILABLE","message":"The native Assets financial read is unavailable."}}"#,
    ));
    let err = run(port.list_financial()).expect_err("stamped 503 must fail");
    assert_eq!(
        err,
        AssetsError::Unavailable("The native Assets financial read is unavailable.".to_owned())
    );
    assert_eq!(
        financial_error_line(&err),
        "The native Assets financial read is unavailable."
    );
    assert!(!financial_error_line(&err).contains("Sign-in required"));
    assert!(retryable(&err));
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access."}}"#,
    ));
    let err = run(port.list_financial()).expect_err("403 must fail");
    assert_eq!(err, AssetsError::Forbidden);
    assert_eq!(financial_error_line(&err), error_line(&err));
    assert!(financial_error_line(&err).contains("permission"));
    let port = http(Rec::new(
        400,
        r#"{"error":{"code":"BAD_REQUEST","message":"Bad financial request."}}"#,
    ));
    let err = run(port.list_financial()).expect_err("400 must fail");
    assert_eq!(
        err,
        AssetsError::Invalid("Bad financial request.".to_owned())
    );
    assert_eq!(financial_error_line(&err), "Bad financial request.");
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_financial()).expect_err("transport must fail");
    assert_eq!(
        err,
        AssetsError::Unavailable("connection refused".to_owned())
    );
    assert_eq!(financial_error_line(&err), "connection refused");
}

fn fin_page(available: bool, can_create: bool, reason: Option<&str>) -> FinancialPage {
    FinancialPage {
        available,
        context_key: None,
        unavailable_reason: reason.map(str::to_owned),
        can_create,
        can_read_physical_register: false,
        can_register_physical: false,
        items: vec![FinancialAsset {
            id: "fa1".to_owned(),
            asset_number: "FA-1".to_owned(),
            name: "Pump".to_owned(),
            status: "draft".to_owned(),
            version: 1,
            currency: "THB".to_owned(),
            cost_minor: 100,
            book_value_minor: 100,
        }],
        accounts: Vec::new(),
        periods: Vec::new(),
        dimensions: Vec::new(),
        dimension_values: Vec::new(),
        prerequisites: fin_prereq(false),
    }
}

fn fin_prereq(available: bool) -> FinancialPrerequisites {
    FinancialPrerequisites {
        available,
        context_key: None,
        unavailable_reason: (!available).then(|| "authority-required".to_owned()),
        can_create_chart: false,
        can_create_account: false,
        can_create_period: false,
        can_confirm_rate: false,
        charts: Vec::new(),
        accounts: Vec::new(),
        periods: Vec::new(),
        rates: Vec::new(),
    }
}

fn fin_view(
    can_edit: bool,
    can_cancel: bool,
    can_recognize: bool,
    can_prepare: bool,
    can_register_physical: bool,
) -> FinancialDetailView {
    FinancialDetailView {
        detail: FinancialDetail {
            id: "fa1".to_owned(),
            asset_number: "FA-1".to_owned(),
            name: "Pump".to_owned(),
            status: "draft".to_owned(),
            version: 1,
            currency: "THB".to_owned(),
            cost_minor: 100,
            book_value_minor: 100,
            chart_id: "ch1".to_owned(),
            account_id: "acc1".to_owned(),
            depreciation_account_id: None,
            depreciation_expense_account_id: None,
            residual_minor: 0,
            useful_life_months: 60,
            in_service_date: "2026-01-15".to_owned(),
            accumulated_depreciation_minor: 0,
            activation_journal_id: None,
            can_edit,
            can_cancel,
            can_recognize,
            can_prepare_disposal: can_prepare,
        },
        disposals: vec![FinancialDisposal {
            id: "d1".to_owned(),
            asset_id: "fa1".to_owned(),
            status: "draft".to_owned(),
            version: 1,
            asset_version: 1,
            entry_date: "2026-02-01".to_owned(),
            proceeds_minor: 100,
            journal_id: None,
            period_id: None,
            proceeds_account_id: None,
            evidence_ref: None,
            created_by: None,
            decided_by: None,
            can_post: false,
            can_cancel: true,
        }],
        events: Vec::new(),
        depreciations: Vec::new(),
        physical_links: Vec::new(),
        context_key: None,
        can_register_physical,
        accounts: Vec::new(),
        periods: Vec::new(),
        dimensions: Vec::new(),
        dimension_values: Vec::new(),
        prerequisites: fin_prereq(true),
    }
}

#[test]
fn financial_create_blocker_gates_roles() {
    assert_eq!(financial_create_blocker(&fin_page(true, true, None)), None);
    let denied = financial_create_blocker(&fin_page(true, false, None)).expect("no-create blocker");
    assert!(denied.contains("permission"));
    let down = financial_create_blocker(&fin_page(false, true, Some("purchase-required")))
        .expect("unavailable blocker");
    assert_eq!(down, "purchase-required");
    assert!(financial_rows(&fin_page(false, true, None)).is_empty());
    assert_eq!(
        financial_row(&fin_page(true, true, None).items[0]).title,
        "FA-1 · Pump"
    );
}

#[test]
fn financial_action_blockers_gate_independent_roles() {
    let allowed = fin_view(true, true, true, true, true);
    for action in ["edit", "cancel", "recognize", "prepare-disposal"] {
        assert_eq!(financial_action_blocker(&allowed, action), None);
    }
    let denied = fin_view(false, false, false, false, false);
    assert!(
        financial_action_blocker(&denied, "edit")
            .expect("edit blocker")
            .contains("preparer")
    );
    assert!(financial_action_blocker(&denied, "cancel").is_some());
    assert!(
        financial_action_blocker(&denied, "recognize")
            .expect("recognize blocker")
            .contains("different")
    );
    assert!(
        financial_action_blocker(&denied, "prepare-disposal")
            .expect("disposal blocker")
            .contains("in-service")
    );
    assert!(financial_action_blocker(&denied, "unknown").is_some());
    let disposal = &denied.disposals[0];
    assert!(
        disposal_blocker(disposal, "post")
            .expect("post blocker")
            .contains("different")
    );
    assert_eq!(disposal_blocker(disposal, "cancel"), None);
    assert!(disposal_blocker(disposal, "unknown").is_some());
    assert_eq!(
        prerequisites_blocker(&fin_view(false, false, false, false, false).prerequisites),
        None
    );
    assert!(prerequisites_blocker(&fin_prereq(false)).is_some());
}

#[test]
fn fin_view_register_prompt_gates_on_flag_status_and_links() {
    let mut ready = fin_view(false, false, false, false, true);
    ready.detail.status = "in_service".to_owned();
    assert!(register_prompt_visible(true, &ready));
    assert!(register_prompt_detail(&ready));
    assert!(!register_prompt_visible(false, &ready));
    let mut unflagged = fin_view(false, false, false, false, false);
    unflagged.detail.status = "in_service".to_owned();
    assert!(!register_prompt_detail(&unflagged));
    let draft = fin_view(false, false, false, false, true);
    assert!(!register_prompt_visible(true, &draft));
    assert!(!register_prompt_detail(&draft));
    let mut linked = ready;
    linked.physical_links.push(FinancialLink {
        id: "ast1".to_owned(),
        code: "AST-1".to_owned(),
        name: "Pump".to_owned(),
        status: "in_service".to_owned(),
        version: 4,
    });
    assert!(!register_prompt_detail(&linked));
}

#[test]
fn financial_fixture_rows_render_deterministically() {
    let chart = ChartOption {
        id: "ch1".to_owned(),
        name: "Thai GAAP".to_owned(),
        base_currency: "THB".to_owned(),
    };
    assert_eq!(chart_row(&chart).sub, "Chart");
    let account = AccountOption {
        id: "acc1".to_owned(),
        chart_id: "ch1".to_owned(),
        code: "1010".to_owned(),
        name: "Equipment".to_owned(),
        category: "asset".to_owned(),
        currency: Some("THB".to_owned()),
        control_kind: None,
        status: Some("active".to_owned()),
    };
    assert_eq!(account_row(&account).amount, "THB");
    let period = PeriodOption {
        id: "per1".to_owned(),
        name: "2026-01".to_owned(),
        start_date: "2026-01-01".to_owned(),
        end_date: "2026-01-31".to_owned(),
        state: "open".to_owned(),
        version: Some(2),
    };
    assert_eq!(period_row(&period).sub, "2026-01-01 · 2026-01-31");
    let rate = RateOption {
        id: "fx1".to_owned(),
        currency: "USD".to_owned(),
        effective_date: "2026-01-01".to_owned(),
        currency_per_usd: "35.5".to_owned(),
        confirmed_at: 1_735_689_600,
    };
    assert_eq!(rate_row(&rate).title, "USD · 2026-01-01");
    let event = FinancialEvent {
        id: "e1".to_owned(),
        action: "create".to_owned(),
        asset_version: 1,
        created_at: 1_735_689_600,
    };
    assert_eq!(financial_event_row(&event).title, "create");
    let link = FinancialLink {
        id: "ast1".to_owned(),
        code: "AST-1".to_owned(),
        name: "Pump".to_owned(),
        status: "in_service".to_owned(),
        version: 4,
    };
    assert_eq!(financial_link_row(&link).sub, "in_service");
    let depreciation = FinancialDepreciation {
        id: "dep1".to_owned(),
        month: "2026-02".to_owned(),
        entry_date: "2026-02-28".to_owned(),
        amount_minor: 3106,
        journal_id: "jrn1".to_owned(),
    };
    assert_eq!(depreciation_row(&depreciation).title, "2026-02 · jrn1");
    let dimension = DimensionOption {
        id: "dim1".to_owned(),
        code: "dept".to_owned(),
        name: "Department".to_owned(),
        required: true,
    };
    assert!(dimension.required);
    let value = DimensionValueOption {
        dimension_id: "dim1".to_owned(),
        code: "ops".to_owned(),
        name: "Ops".to_owned(),
    };
    assert_eq!(value.dimension_id, dimension.id);
}

fn fin_ctx_key() -> String {
    "a".repeat(64)
}

fn fin_create_request() -> FinancialCreateRequest {
    FinancialCreateRequest {
        asset_number: "FA-9".to_owned(),
        name: "Pump".to_owned(),
        account_id: "acc1".to_owned(),
        depreciation_account_id: Some("acc2".to_owned()),
        depreciation_expense_account_id: Some("acc3".to_owned()),
        currency: "thb".to_owned(),
        cost: "1864".to_owned(),
        residual: "0".to_owned(),
        useful_life_months: 60,
        in_service_date: "2026-01-15".to_owned(),
        idempotency_key: ok_key(),
    }
}

#[test]
fn http_create_financial_posts_real_command_and_receipt() {
    let rec = CmdRec::new(
        201,
        r#"{"data":{"companyId":"co1","id":"asset-assets-test-key-0001","status":"draft","version":1,"cost":"1864.00"},"context":{}}"#,
    );
    let port = cmd_http(rec.clone());
    let outcome = run(port.create_financial(&fin_create_request())).expect("create outcome");
    assert_eq!(outcome.id, "asset-assets-test-key-0001");
    assert_eq!(outcome.version, 1);
    assert_eq!(outcome.status, "draft");
    assert_eq!(outcome.cost, "1864.00");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/assets/financial-assets"
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some("assets-test-key-0001")
    );
    assert_eq!(
        header(&calls[0].2, "origin"),
        Some("https://acme.jesadakorn.com")
    );
    let body: serde_json::Value =
        serde_json::from_str(&calls[0].3).expect("command body must be json");
    assert_eq!(body["assetNumber"], "FA-9");
    assert_eq!(body["accountId"], "acc1");
    assert_eq!(body["depreciationAccountId"], "acc2");
    assert_eq!(body["depreciationExpenseAccountId"], "acc3");
    assert_eq!(body["currency"], "THB");
    assert_eq!(body["cost"], "1864");
    assert_eq!(body["usefulLifeMonths"], 60);
    assert_eq!(body["inServiceDate"], "2026-01-15");
    assert!(body.get("expectedVersion").is_none());
}

#[test]
fn http_create_financial_validation_and_receipt_fail_locally() {
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    let mut bad = fin_create_request();
    bad.cost = "1.1234567".to_owned();
    assert!(matches!(
        run(port.create_financial(&bad)).expect_err("money schema"),
        AssetsError::Invalid(_)
    ));
    let mut bad = fin_create_request();
    bad.in_service_date = "2026-02-30".to_owned();
    assert!(matches!(
        run(port.create_financial(&bad)).expect_err("calendar date"),
        AssetsError::Invalid(_)
    ));
    let mut bad = fin_create_request();
    bad.useful_life_months = 0;
    assert!(matches!(
        run(port.create_financial(&bad)).expect_err("useful life"),
        AssetsError::Invalid(_)
    ));
    let mut bad = fin_create_request();
    bad.account_id = String::new();
    assert_eq!(
        run(port.create_financial(&bad)).expect_err("account required"),
        AssetsError::Invalid("Choose an account.".to_owned())
    );
    let mut bad = fin_create_request();
    bad.idempotency_key = "x".to_owned();
    assert!(matches!(
        run(port.create_financial(&bad)).expect_err("key required"),
        AssetsError::Invalid(_)
    ));
    assert!(rec.calls().is_empty());
    let port = cmd_http(CmdRec::new(
        201,
        r#"{"data":{"companyId":"co1","id":"asset-assets-test-key-0001","status":"draft","version":1,"cost":"999.00"},"context":{}}"#,
    ));
    assert_eq!(
        run(port.create_financial(&fin_create_request())).expect_err("cost mismatch"),
        AssetsError::Unavailable("financial asset command receipt mismatch".to_owned())
    );
}

#[test]
fn http_edit_cancel_recognize_post_real_commands() {
    let edit = FinancialEditRequest {
        asset_number: "FA-9".to_owned(),
        name: "Pump revised".to_owned(),
        account_id: "acc1".to_owned(),
        depreciation_account_id: Some("acc2".to_owned()),
        depreciation_expense_account_id: Some("acc3".to_owned()),
        currency: "THB".to_owned(),
        cost: "1900.00".to_owned(),
        residual: "10".to_owned(),
        useful_life_months: 60,
        in_service_date: "2026-01-15".to_owned(),
        expected_version: 1,
        reason: "Correct the reviewed cost".to_owned(),
        idempotency_key: ok_key(),
    };
    let rec = CmdRec::new(
        201,
        r#"{"data":{"companyId":"co1","id":"fa1","status":"draft","version":2,"cost":"1900.00"},"context":{}}"#,
    );
    let port = cmd_http(rec.clone());
    let outcome = run(port.edit_financial("fa1", &edit)).expect("edit outcome");
    assert_eq!(outcome.version, 2);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/assets/financial-assets/fa1/edit"
    );
    let body: serde_json::Value =
        serde_json::from_str(&calls[0].3).expect("edit body must be json");
    assert_eq!(body["expectedVersion"], 1);
    assert_eq!(body["reason"], "Correct the reviewed cost");
    assert_eq!(body["name"], "Pump revised");

    let cancel = FinancialDecisionRequest {
        expected_version: 2,
        reason: "Prepared in error".to_owned(),
        idempotency_key: ok_key(),
    };
    let rec = CmdRec::new(
        201,
        r#"{"data":{"companyId":"co1","id":"fa1","status":"retired","version":3,"cancelled":true},"context":{}}"#,
    );
    let port = cmd_http(rec.clone());
    let outcome = run(port.cancel_financial("fa1", &cancel)).expect("cancel outcome");
    assert!(outcome.cancelled);
    assert_eq!(outcome.status, "retired");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/assets/financial-assets/fa1/cancel"
    );

    let mut dimensions = BTreeMap::new();
    dimensions.insert("dept".to_owned(), "ops".to_owned());
    let recognize = FinancialRecognizeRequest {
        expected_version: 1,
        period_id: "per1".to_owned(),
        entry_date: "2026-01-15".to_owned(),
        offset_account_id: "acc9".to_owned(),
        evidence_ref: "Invoice INV-1 reviewed".to_owned(),
        dimensions,
        idempotency_key: ok_key(),
    };
    let rec = CmdRec::new(
        201,
        r#"{"data":{"companyId":"co1","id":"fa1","status":"in_service","version":2,"journalId":"jrn1"},"context":{}}"#,
    );
    let port = cmd_http(rec.clone());
    let outcome = run(port.recognize_financial("fa1", &recognize)).expect("recognize outcome");
    assert_eq!(outcome.journal_id, "jrn1");
    assert_eq!(outcome.status, "in_service");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/assets/financial-assets/fa1/recognize"
    );
    let body: serde_json::Value =
        serde_json::from_str(&calls[0].3).expect("recognize body must be json");
    assert_eq!(body["periodId"], "per1");
    assert_eq!(body["offsetAccountId"], "acc9");
    assert_eq!(body["dimensions"]["dept"], "ops");
}

#[test]
fn http_prepare_and_decide_disposal_post_real_commands() {
    let prepare = FinancialDisposalRequest {
        expected_version: 3,
        period_id: "per1".to_owned(),
        entry_date: "2026-02-01".to_owned(),
        proceeds: "0".to_owned(),
        proceeds_account_id: None,
        gain_account_id: "accG".to_owned(),
        loss_account_id: "accL".to_owned(),
        evidence_ref: "Disposal approved by operations".to_owned(),
        idempotency_key: ok_key(),
    };
    let rec = CmdRec::new(
        201,
        r#"{"data":{"companyId":"co1","id":"asset-disposal-assets-test-key-0001","assetId":"fa1","status":"draft","version":1},"context":{}}"#,
    );
    let port = cmd_http(rec.clone());
    let outcome = run(port.prepare_financial_disposal("fa1", &prepare)).expect("prepare outcome");
    assert_eq!(outcome.asset_id, "fa1");
    assert_eq!(outcome.version, 1);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/assets/financial-assets/fa1/disposals"
    );
    let body: serde_json::Value =
        serde_json::from_str(&calls[0].3).expect("prepare body must be json");
    assert_eq!(body["proceeds"], "0");
    assert!(body.get("proceedsAccountId").is_none());

    let decide = FinancialDecideRequest {
        asset_id: "fa1".to_owned(),
        asset_version: 2,
        expected_version: 1,
        reason: "Reviewed disposal evidence".to_owned(),
        idempotency_key: ok_key(),
    };
    let rec = CmdRec::new(
        201,
        r#"{"data":{"companyId":"co1","id":"d1","assetId":"fa1","status":"posted","version":2,"journalId":"jrn9","assetVersion":3,"secondaryJournalIds":["jrn10"]},"context":{}}"#,
    );
    let port = cmd_http(rec.clone());
    let outcome = run(port.decide_financial_disposal("d1", true, &decide)).expect("post outcome");
    assert_eq!(outcome.journal_id.as_deref(), Some("jrn9"));
    assert_eq!(outcome.asset_version, 3);
    assert_eq!(outcome.secondary_journal_ids, vec!["jrn10".to_owned()]);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/assets/financial-assets/disposals/d1/post"
    );

    let rec = CmdRec::new(
        201,
        r#"{"data":{"companyId":"co1","id":"d1","assetId":"fa1","status":"cancelled","version":2,"journalId":null,"assetVersion":2,"secondaryJournalIds":[]},"context":{}}"#,
    );
    let port = cmd_http(rec.clone());
    let outcome =
        run(port.decide_financial_disposal("d1", false, &decide)).expect("cancel outcome");
    assert_eq!(outcome.journal_id, None);
    assert_eq!(outcome.asset_version, 2);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/assets/financial-assets/disposals/d1/cancel"
    );
}

#[test]
fn http_disposal_validation_stays_local() {
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    let mut bad = FinancialDisposalRequest {
        expected_version: 3,
        period_id: "per1".to_owned(),
        entry_date: "2026-02-01".to_owned(),
        proceeds: "10".to_owned(),
        proceeds_account_id: None,
        gain_account_id: "accG".to_owned(),
        loss_account_id: "accL".to_owned(),
        evidence_ref: "Disposal proceeds reviewed".to_owned(),
        idempotency_key: ok_key(),
    };
    assert_eq!(
        run(port.prepare_financial_disposal("fa1", &bad)).expect_err("proceeds account"),
        AssetsError::Invalid("Choose a proceeds account for positive proceeds.".to_owned())
    );
    bad.proceeds = "-1".to_owned();
    bad.proceeds_account_id = Some("acc1".to_owned());
    assert!(matches!(
        run(port.prepare_financial_disposal("fa1", &bad)).expect_err("negative proceeds"),
        AssetsError::Invalid(_)
    ));
    bad.proceeds = "1.001".to_owned();
    assert!(matches!(
        run(port.prepare_financial_disposal("fa1", &bad)).expect_err("proceeds scale"),
        AssetsError::Invalid(_)
    ));
    assert!(rec.calls().is_empty());
}

#[test]
fn http_financial_setups_post_wrapped_commands() {
    let chart = FinancialChartRequest {
        context_key: fin_ctx_key(),
        name: "Thai GAAP".to_owned(),
        base_currency: "thb".to_owned(),
        accounting_basis: "IFRS".to_owned(),
        idempotency_key: ok_key(),
    };
    let rec = CmdRec::new(
        201,
        r#"{"data":{"id":"chart-assets-test-key-0001","name":"Thai GAAP","baseCurrency":"THB","accountingBasis":"IFRS","companyId":"co1","version":1},"context":{}}"#,
    );
    let port = cmd_http(rec.clone());
    let outcome = run(port.create_financial_chart(&chart)).expect("chart outcome");
    assert_eq!(outcome.version, 1);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/assets/financial-assets/charts"
    );
    let body: serde_json::Value =
        serde_json::from_str(&calls[0].3).expect("chart body must be json");
    assert_eq!(body["expectedVersion"], 0);
    assert_eq!(body["contextKey"], fin_ctx_key());
    assert_eq!(body["input"]["name"], "Thai GAAP");
    assert_eq!(body["input"]["baseCurrency"], "THB");

    let account = FinancialAccountRequest {
        context_key: fin_ctx_key(),
        chart_id: "ch1".to_owned(),
        code: "1010".to_owned(),
        name: "Equipment".to_owned(),
        category: "asset".to_owned(),
        currency: None,
        control_kind: "none".to_owned(),
        is_control: false,
        idempotency_key: ok_key(),
    };
    let rec = CmdRec::new(
        201,
        r#"{"data":{"id":"acct-assets-test-key-0001","chartId":"ch1","code":"1010","name":"Equipment","category":"asset","currency":"THB","isControl":false,"controlKind":"none","companyId":"co1","version":1},"context":{}}"#,
    );
    let port = cmd_http(rec.clone());
    let outcome = run(port.create_financial_account(&account)).expect("account outcome");
    assert_eq!(outcome.currency, "THB");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/assets/financial-assets/accounts"
    );
    let body: serde_json::Value =
        serde_json::from_str(&calls[0].3).expect("account body must be json");
    assert!(body["input"].get("currency").is_none());
    assert_eq!(body["input"]["controlKind"], "none");
    assert_eq!(body["input"]["isControl"], false);

    let period = FinancialPeriodRequest {
        context_key: fin_ctx_key(),
        name: "2026-02".to_owned(),
        start_date: "2026-02-01".to_owned(),
        end_date: "2026-02-28".to_owned(),
        idempotency_key: ok_key(),
    };
    let rec = CmdRec::new(
        201,
        r#"{"data":{"id":"period-assets-test-key-0001","name":"2026-02","startDate":"2026-02-01","endDate":"2026-02-28","state":"open","companyId":"co1","version":0},"context":{}}"#,
    );
    let port = cmd_http(rec.clone());
    let outcome = run(port.create_financial_period(&period)).expect("period outcome");
    assert_eq!(outcome.version, 0);
    assert_eq!(outcome.state, "open");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/assets/financial-assets/periods"
    );

    let rate = FinancialRateRequest {
        context_key: fin_ctx_key(),
        currency: "eur".to_owned(),
        effective_date: "2026-01-01".to_owned(),
        currency_per_usd: "0.92".to_owned(),
        note: String::new(),
        idempotency_key: ok_key(),
    };
    let rec = CmdRec::new(
        201,
        r#"{"data":{"companyId":"co1","id":"fx-1","currency":"EUR","effectiveDate":"2026-01-01","currencyPerUsd":"0.92","confirmedAt":1735689600},"context":{}}"#,
    );
    let port = cmd_http(rec.clone());
    let outcome = run(port.confirm_financial_rate(&rate)).expect("rate outcome");
    assert_eq!(outcome.id, "fx-1");
    assert_eq!(outcome.confirmed_at, 1_735_689_600);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/assets/financial-assets/rates"
    );
    let body: serde_json::Value =
        serde_json::from_str(&calls[0].3).expect("rate body must be json");
    assert_eq!(body["input"]["currency"], "EUR");
    assert_eq!(body["input"]["currencyPerUsd"], "0.92");
}

#[test]
fn http_financial_setup_validation_and_receipt_fail_locally() {
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    let mut bad_chart = FinancialChartRequest {
        context_key: "short".to_owned(),
        name: "Thai GAAP".to_owned(),
        base_currency: "THB".to_owned(),
        accounting_basis: "IFRS".to_owned(),
        idempotency_key: ok_key(),
    };
    assert_eq!(
        run(port.create_financial_chart(&bad_chart)).expect_err("context key"),
        AssetsError::Invalid("Review current posting references, then try again.".to_owned())
    );
    bad_chart.context_key = fin_ctx_key();
    bad_chart.base_currency = "TH".to_owned();
    assert!(matches!(
        run(port.create_financial_chart(&bad_chart)).expect_err("currency length"),
        AssetsError::Invalid(_)
    ));
    let bad_account = FinancialAccountRequest {
        context_key: fin_ctx_key(),
        chart_id: "ch1".to_owned(),
        code: "1010".to_owned(),
        name: "Equipment".to_owned(),
        category: "bogus".to_owned(),
        currency: None,
        control_kind: "none".to_owned(),
        is_control: false,
        idempotency_key: ok_key(),
    };
    assert!(matches!(
        run(port.create_financial_account(&bad_account)).expect_err("category"),
        AssetsError::Invalid(_)
    ));
    let mut bad_rate = FinancialRateRequest {
        context_key: fin_ctx_key(),
        currency: "USD".to_owned(),
        effective_date: "2026-01-01".to_owned(),
        currency_per_usd: "1".to_owned(),
        note: String::new(),
        idempotency_key: ok_key(),
    };
    assert!(matches!(
        run(port.confirm_financial_rate(&bad_rate)).expect_err("usd rate"),
        AssetsError::Invalid(_)
    ));
    bad_rate.currency = "EUR".to_owned();
    bad_rate.currency_per_usd = "abc".to_owned();
    assert!(matches!(
        run(port.confirm_financial_rate(&bad_rate)).expect_err("quote shape"),
        AssetsError::Invalid(_)
    ));
    assert!(rec.calls().is_empty());
    let port = cmd_http(CmdRec::new(
        201,
        r#"{"data":{"id":"chart-assets-test-key-0001","name":"Other","baseCurrency":"THB","accountingBasis":"IFRS","companyId":"co1","version":1},"context":{}}"#,
    ));
    let chart = FinancialChartRequest {
        context_key: fin_ctx_key(),
        name: "Thai GAAP".to_owned(),
        base_currency: "THB".to_owned(),
        accounting_basis: "IFRS".to_owned(),
        idempotency_key: ok_key(),
    };
    assert_eq!(
        run(port.create_financial_chart(&chart)).expect_err("chart name mismatch"),
        AssetsError::Unavailable("financial asset command receipt mismatch".to_owned())
    );
}

#[test]
fn http_financial_context_key_and_detail_lists_parse() {
    let key = fin_ctx_key();
    let body = FIN_PAGE.replace("\"contextKey\":null", &format!("\"contextKey\":\"{key}\""));
    let port = http(Rec::new(200, &body));
    let page = run(port.list_financial()).expect("financial page");
    assert_eq!(page.context_key.as_deref(), Some(key.as_str()));
    assert_eq!(
        page.prerequisites.context_key.as_deref(),
        Some(key.as_str())
    );

    let detail_body = FIN_DETAIL.replace(
        "\"accounts\":[],\"periods\":[],\"dimensions\":[],\"dimensionValues\":[]",
        "\"accounts\":[{\"id\":\"acc1\",\"chartId\":\"ch1\",\"code\":\"1010\",\"name\":\"Equipment\",\"category\":\"asset\",\"status\":\"active\",\"currency\":\"THB\"}],\"periods\":[{\"id\":\"per1\",\"name\":\"2026-01\",\"startDate\":\"2026-01-01\",\"endDate\":\"2026-01-31\",\"state\":\"open\"}],\"dimensions\":[{\"id\":\"dim1\",\"code\":\"dept\",\"name\":\"Department\",\"required\":true}],\"dimensionValues\":[{\"dimensionId\":\"dim1\",\"code\":\"ops\",\"name\":\"Ops\"}]",
    );
    let detail_body =
        detail_body.replace("\"contextKey\":null", &format!("\"contextKey\":\"{key}\""));
    let port = http(Rec::new(200, &detail_body));
    let view = run(port.get_financial_detail("fa1"))
        .expect("detail read")
        .expect("some detail");
    assert_eq!(view.context_key.as_deref(), Some(key.as_str()));
    assert_eq!(view.accounts.len(), 1);
    assert_eq!(view.accounts[0].code, "1010");
    assert_eq!(view.periods.len(), 1);
    assert_eq!(view.dimensions.len(), 1);
    assert_eq!(view.dimension_values[0].code, "ops");

    let bad_body = FIN_PAGE.replace("\"contextKey\":null", "\"contextKey\":\"XYZ\"");
    let port = http(Rec::new(200, &bad_body));
    assert_eq!(
        run(port.list_financial()).expect_err("malformed context key"),
        AssetsError::Unavailable("malformed financial workspace row".to_owned())
    );
}

#[test]
fn financial_setup_blockers_gate_each_kind() {
    let mut prereq = fin_prereq(true);
    prereq.context_key = Some(fin_ctx_key());
    prereq.can_create_chart = true;
    prereq.can_create_account = true;
    prereq.can_create_period = true;
    prereq.can_confirm_rate = true;
    for kind in ["charts", "accounts", "periods", "rates"] {
        assert_eq!(financial_setup_blocker(&prereq, kind), None);
    }
    prereq.can_create_chart = false;
    assert!(
        financial_setup_blocker(&prereq, "charts")
            .expect("chart blocker")
            .contains("permission")
    );
    assert_eq!(financial_setup_blocker(&prereq, "accounts"), None);
    assert!(financial_setup_blocker(&prereq, "bogus").is_some());
    assert_eq!(
        financial_setup_blocker(&fin_prereq(false), "rates").as_deref(),
        Some("authority-required")
    );
    assert_eq!(financial_setup_label("charts"), "Create a chart");
    assert_eq!(financial_setup_label("rates"), "Confirm a rate");
    assert_eq!(financial_setup_label("bogus"), "Record setup");
}

#[test]
fn financial_asset_input_errors_cover_each_field() {
    let valid = |number: &str,
                 name: &str,
                 currency: &str,
                 cost: &str,
                 residual: &str,
                 life: &str,
                 date: &str,
                 account: &str,
                 depreciation: &str,
                 expense: &str| {
        financial_asset_input_error(
            number,
            name,
            currency,
            cost,
            residual,
            life,
            date,
            account,
            depreciation,
            expense,
        )
    };
    assert_eq!(
        valid(
            "FA-9",
            "Pump",
            "THB",
            "1864.00",
            "0",
            "60",
            "2026-01-15",
            "acc1",
            "acc2",
            "acc3"
        ),
        None
    );
    assert!(
        valid(
            "",
            "Pump",
            "THB",
            "1",
            "0",
            "60",
            "2026-01-15",
            "a",
            "b",
            "c"
        )
        .is_some()
    );
    assert!(
        valid(
            "FA-9",
            "",
            "THB",
            "1",
            "0",
            "60",
            "2026-01-15",
            "a",
            "b",
            "c"
        )
        .is_some()
    );
    assert!(
        valid(
            "FA-9",
            "Pump",
            "THB",
            "1",
            "0",
            "60",
            "2026-01-15",
            "",
            "b",
            "c"
        )
        .is_some()
    );
    assert!(
        valid(
            "FA-9",
            "Pump",
            "THB",
            "1",
            "0",
            "60",
            "2026-01-15",
            "a",
            "",
            "c"
        )
        .is_some()
    );
    assert!(
        valid(
            "FA-9",
            "Pump",
            "THB",
            "1",
            "0",
            "60",
            "2026-01-15",
            "a",
            "b",
            ""
        )
        .is_some()
    );
    assert!(
        valid(
            "FA-9",
            "Pump",
            "TH",
            "1",
            "0",
            "60",
            "2026-01-15",
            "a",
            "b",
            "c"
        )
        .is_some()
    );
    assert!(
        valid(
            "FA-9",
            "Pump",
            "THB",
            "1.1234567",
            "0",
            "60",
            "2026-01-15",
            "a",
            "b",
            "c"
        )
        .is_some()
    );
    assert!(
        valid(
            "FA-9",
            "Pump",
            "THB",
            "1",
            "0",
            "0",
            "2026-01-15",
            "a",
            "b",
            "c"
        )
        .is_some()
    );
    assert!(
        valid(
            "FA-9",
            "Pump",
            "THB",
            "1",
            "0",
            "abc",
            "2026-01-15",
            "a",
            "b",
            "c"
        )
        .is_some()
    );
    assert!(
        valid(
            "FA-9",
            "Pump",
            "THB",
            "1",
            "0",
            "60",
            "2026-02-30",
            "a",
            "b",
            "c"
        )
        .is_some()
    );
}

#[test]
fn financial_recognize_and_disposal_input_errors_gate_roles() {
    let mut view = fin_view(false, false, true, true, false);
    view.dimensions = vec![DimensionOption {
        id: "dim1".to_owned(),
        code: "dept".to_owned(),
        name: "Department".to_owned(),
        required: true,
    }];
    let empty = BTreeMap::new();
    assert!(
        financial_recognize_input_error(
            &view,
            "per1",
            "2026-01-15",
            "acc9",
            "Invoice INV-1 reviewed",
            &empty
        )
        .is_some()
    );
    let mut dims = BTreeMap::new();
    dims.insert("dept".to_owned(), "ops".to_owned());
    assert_eq!(
        financial_recognize_input_error(
            &view,
            "per1",
            "2026-01-15",
            "acc9",
            "Invoice INV-1 reviewed",
            &dims
        ),
        None
    );
    assert!(
        financial_recognize_input_error(
            &view,
            "",
            "2026-01-15",
            "acc9",
            "Invoice INV-1 reviewed",
            &dims
        )
        .is_some()
    );
    assert!(
        financial_recognize_input_error(
            &view,
            "per1",
            "2026-02-30",
            "acc9",
            "Invoice INV-1 reviewed",
            &dims
        )
        .is_some()
    );
    assert!(
        financial_recognize_input_error(
            &view,
            "per1",
            "2026-01-15",
            "",
            "Invoice INV-1 reviewed",
            &dims
        )
        .is_some()
    );
    assert!(
        financial_recognize_input_error(&view, "per1", "2026-01-15", "acc9", "no", &dims).is_some()
    );

    assert_eq!(
        financial_disposal_input_error(
            "per1",
            "2026-02-01",
            "0",
            "",
            "accG",
            "accL",
            "Disposal evidence reviewed"
        ),
        None
    );
    assert_eq!(
        financial_disposal_input_error(
            "per1",
            "2026-02-01",
            "10",
            "acc1",
            "accG",
            "accL",
            "Disposal evidence reviewed"
        ),
        None
    );
    assert!(
        financial_disposal_input_error(
            "per1",
            "2026-02-01",
            "10",
            "",
            "accG",
            "accL",
            "Disposal evidence reviewed"
        )
        .is_some()
    );
    assert!(
        financial_disposal_input_error(
            "per1",
            "2026-02-01",
            "-1",
            "acc1",
            "accG",
            "accL",
            "Disposal evidence reviewed"
        )
        .is_some()
    );
    assert!(
        financial_disposal_input_error(
            "per1",
            "2026-02-01",
            "1.001",
            "acc1",
            "accG",
            "accL",
            "Disposal evidence reviewed"
        )
        .is_some()
    );
    assert!(
        financial_disposal_input_error(
            "per1",
            "2026-02-01",
            "0",
            "",
            "",
            "accL",
            "Disposal evidence reviewed"
        )
        .is_some()
    );
}

#[test]
fn financial_setup_input_errors_cover_each_kind() {
    assert_eq!(
        financial_chart_input_error("Thai GAAP", "THB", "IFRS"),
        None
    );
    assert!(financial_chart_input_error("", "THB", "IFRS").is_some());
    assert!(financial_chart_input_error("Thai GAAP", "TH", "IFRS").is_some());
    assert_eq!(
        financial_account_input_error("ch1", "1010", "Equipment", "asset", "", "none"),
        None
    );
    assert!(financial_account_input_error("", "1010", "Equipment", "asset", "", "none").is_some());
    assert!(
        financial_account_input_error("ch1", "1010", "Equipment", "bogus", "", "none").is_some()
    );
    assert!(
        financial_account_input_error("ch1", "1010", "Equipment", "asset", "TH", "none").is_some()
    );
    assert!(
        financial_account_input_error("ch1", "1010", "Equipment", "asset", "", "bogus").is_some()
    );
    assert_eq!(
        financial_period_input_error("2026-02", "2026-02-01", "2026-02-28"),
        None
    );
    assert!(financial_period_input_error("2026-02", "2026-02-30", "2026-02-28").is_some());
    assert_eq!(
        financial_rate_input_error("EUR", "2026-01-01", "0.92", ""),
        None
    );
    assert_eq!(
        financial_rate_input_error("eur", "2026-01-01", "0.92", ""),
        None
    );
    assert!(financial_rate_input_error("USD", "2026-01-01", "1", "").is_some());
    assert!(financial_rate_input_error("EUR", "2026-01-01", "abc", "").is_some());
    assert!(financial_rate_input_error("EUR", "2026-02-30", "0.92", "").is_some());
}

#[test]
fn financial_intents_retain_original_request_only() {
    let held = fin_create_request();
    let mut same = fin_create_request();
    same.name = "  Pump  ".to_owned();
    same.currency = "THB".to_owned();
    assert!(same_create_financial(&held, &same));
    same.cost = "1900".to_owned();
    assert!(!same_create_financial(&held, &same));

    let edit = FinancialIntent::Edit(FinancialEditRequest {
        asset_number: "FA-9".to_owned(),
        name: "Pump".to_owned(),
        account_id: "acc1".to_owned(),
        depreciation_account_id: Some("acc2".to_owned()),
        depreciation_expense_account_id: Some("acc3".to_owned()),
        currency: "THB".to_owned(),
        cost: "1864.00".to_owned(),
        residual: "0".to_owned(),
        useful_life_months: 60,
        in_service_date: "2026-01-15".to_owned(),
        expected_version: 1,
        reason: "Correct the reviewed cost".to_owned(),
        idempotency_key: ok_key(),
    });
    let mut edit_same = match &edit {
        FinancialIntent::Edit(request) => FinancialIntent::Edit(request.clone()),
        _ => unreachable!(),
    };
    if let FinancialIntent::Edit(request) = &mut edit_same {
        request.reason = "  Correct the reviewed cost  ".to_owned();
        request.idempotency_key = "assets-test-key-9999".to_owned();
    }
    assert!(same_financial_intent(&edit, &edit_same));
    assert_eq!(edit.action(), "edit");
    assert_eq!(edit.expected_version(), 1);
    let cancel = FinancialIntent::Cancel(FinancialDecisionRequest {
        expected_version: 1,
        reason: "Correct the reviewed cost".to_owned(),
        idempotency_key: ok_key(),
    });
    assert!(!same_financial_intent(&edit, &cancel));

    let setup_a = FinancialSetupIntent::Rate(FinancialRateRequest {
        context_key: fin_ctx_key(),
        currency: "EUR".to_owned(),
        effective_date: "2026-01-01".to_owned(),
        currency_per_usd: "0.92".to_owned(),
        note: String::new(),
        idempotency_key: ok_key(),
    });
    let mut setup_b = setup_a.clone();
    if let FinancialSetupIntent::Rate(request) = &mut setup_b {
        request.currency = "eur".to_owned();
        request.idempotency_key = "assets-test-key-9999".to_owned();
    }
    assert!(same_financial_setup_intent(&setup_a, &setup_b));
    assert_eq!(setup_a.kind(), "rates");
}

#[test]
fn financial_key_pick_helpers_and_minor_decimal() {
    let key = financial_key().expect("financial key");
    assert!(key.starts_with("assets-financial-"));
    assert_eq!(key.len(), "assets-financial-".len() + 32);
    assert!(
        key["assets-financial-".len()..]
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit())
    );
    assert_eq!(minor_decimal(186_400), "1864.00");
    assert_eq!(minor_decimal(-500), "-5.00");
    assert_eq!(minor_decimal(5), "0.05");
    assert_eq!(minor_decimal(0), "0.00");
    let accounts = vec![
        AccountOption {
            id: "a1".to_owned(),
            chart_id: "ch1".to_owned(),
            code: "1010".to_owned(),
            name: "Equipment".to_owned(),
            category: "asset".to_owned(),
            currency: Some("THB".to_owned()),
            control_kind: None,
            status: None,
        },
        AccountOption {
            id: "a2".to_owned(),
            chart_id: "ch2".to_owned(),
            code: "2010".to_owned(),
            name: "Other chart".to_owned(),
            category: "asset".to_owned(),
            currency: None,
            control_kind: None,
            status: None,
        },
        AccountOption {
            id: "a3".to_owned(),
            chart_id: "ch1".to_owned(),
            code: "5010".to_owned(),
            name: "Depreciation".to_owned(),
            category: "expense".to_owned(),
            currency: None,
            control_kind: None,
            status: None,
        },
    ];
    let picked = financial_account_options(&accounts, "ch1", &["asset"]);
    assert_eq!(picked.len(), 1);
    assert_eq!(picked[0].id, "a1");
    assert_eq!(
        financial_account_label(&accounts[0]),
        "1010 · Equipment · THB"
    );
    assert_eq!(
        financial_account_options(&accounts, "", &["expense"]).len(),
        1
    );
    let periods = vec![
        PeriodOption {
            id: "p1".to_owned(),
            name: "2026-01".to_owned(),
            start_date: "2026-01-01".to_owned(),
            end_date: "2026-01-31".to_owned(),
            state: "open".to_owned(),
            version: None,
        },
        PeriodOption {
            id: "p2".to_owned(),
            name: "2025-12".to_owned(),
            start_date: "2025-12-01".to_owned(),
            end_date: "2025-12-31".to_owned(),
            state: "closed".to_owned(),
            version: None,
        },
    ];
    let open = financial_open_periods(&periods);
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].id, "p1");
}

fn place_req() -> PlaceRequest {
    PlaceRequest {
        expected_version: 3,
        placement: "Bangkok bay 1".to_owned(),
        custodian_id: "u1".to_owned(),
        reason: "Line needs the pump".to_owned(),
        idempotency_key: ok_key(),
    }
}

fn retire_req() -> RetireRequest {
    RetireRequest {
        expected_version: 3,
        reason: "End of service life".to_owned(),
        idempotency_key: ok_key(),
    }
}

fn condition_req() -> ConditionRequest {
    ConditionRequest {
        expected_version: 3,
        condition: "degraded".to_owned(),
        reason: "Bearing noise noted".to_owned(),
        idempotency_key: ok_key(),
    }
}

fn link_req() -> LinkFinanceRequest {
    LinkFinanceRequest {
        expected_version: 3,
        finance_asset_id: "fin1".to_owned(),
        finance_asset_version: 2,
        reason: "Recognized in Finance".to_owned(),
        idempotency_key: ok_key(),
    }
}

fn create_req() -> CreateRequest {
    CreateRequest {
        branch_id: "b1".to_owned(),
        department_id: None,
        code: "AST-9".to_owned(),
        name: "Compressor".to_owned(),
        category: "machinery".to_owned(),
        currency: "THB".to_owned(),
        cost: "10.00".to_owned(),
        acquired_date: "2026-01-15".to_owned(),
        warranty_end: None,
        finance_asset_id: None,
        finance_asset_version: None,
        idempotency_key: "assets-create-testkey1".to_owned(),
    }
}

fn schedule_req() -> ScheduleRequest {
    ScheduleRequest {
        expected_version: 3,
        owner_id: "u2".to_owned(),
        scheduled_at: 1_735_689_600_000,
        reason: "Reassign to Sam for Tuesday".to_owned(),
        idempotency_key: ok_key(),
    }
}

fn complete_req() -> CompleteRequest {
    CompleteRequest {
        expected_version: 3,
        resulting_condition: "good".to_owned(),
        evidence: "Pump runs quiet after seal swap".to_owned(),
        reason: "Repair verified on site".to_owned(),
        idempotency_key: ok_key(),
    }
}

fn create_work_req() -> CreateWorkRequest {
    CreateWorkRequest {
        asset_id: "ast1".to_owned(),
        asset_version: 4,
        title: "Fix pump seal".to_owned(),
        priority: "high".to_owned(),
        owner_id: "u1".to_owned(),
        scheduled_at: None,
        reason: "Seal is leaking oil".to_owned(),
        idempotency_key: ok_key(),
    }
}

fn plan_change_req() -> PlanChangeRequest {
    PlanChangeRequest {
        expected_version: 2,
        reason: "Reviewed plan".to_owned(),
        idempotency_key: ok_key(),
    }
}

fn revise_req() -> RevisePlanRequest {
    RevisePlanRequest {
        expected_version: 2,
        asset_id: "ast1".to_owned(),
        asset_version: 4,
        title: "Weekly inspection".to_owned(),
        priority: "high".to_owned(),
        owner_id: "u2".to_owned(),
        interval_days: 7,
        first_due_at: 1_767_229_200_000,
        time_zone: "Asia/Bangkok".to_owned(),
        lead_days: 7,
        reason: "Routine care".to_owned(),
        idempotency_key: ok_key(),
    }
}

fn fin_edit_req() -> FinancialEditRequest {
    FinancialEditRequest {
        asset_number: "FA-9".to_owned(),
        name: "Pump revised".to_owned(),
        account_id: "acc1".to_owned(),
        depreciation_account_id: Some("acc2".to_owned()),
        depreciation_expense_account_id: Some("acc3".to_owned()),
        currency: "THB".to_owned(),
        cost: "1900.00".to_owned(),
        residual: "10".to_owned(),
        useful_life_months: 60,
        in_service_date: "2026-01-15".to_owned(),
        expected_version: 1,
        reason: "Correct the reviewed cost".to_owned(),
        idempotency_key: ok_key(),
    }
}

fn fin_cancel_req() -> FinancialDecisionRequest {
    FinancialDecisionRequest {
        expected_version: 2,
        reason: "Prepared in error".to_owned(),
        idempotency_key: ok_key(),
    }
}

fn fin_recognize_req() -> FinancialRecognizeRequest {
    FinancialRecognizeRequest {
        expected_version: 1,
        period_id: "per1".to_owned(),
        entry_date: "2026-01-15".to_owned(),
        offset_account_id: "acc9".to_owned(),
        evidence_ref: "Invoice INV-1 reviewed".to_owned(),
        dimensions: BTreeMap::new(),
        idempotency_key: ok_key(),
    }
}

fn fin_depreciate_req() -> FinancialDepreciateRequest {
    FinancialDepreciateRequest {
        expected_version: 1,
        period_id: "per1".to_owned(),
        entry_date: "2026-02-15".to_owned(),
        dimensions: BTreeMap::new(),
        idempotency_key: ok_key(),
    }
}

fn fin_prepare_req() -> FinancialDisposalRequest {
    FinancialDisposalRequest {
        expected_version: 3,
        period_id: "per1".to_owned(),
        entry_date: "2026-02-01".to_owned(),
        proceeds: "0".to_owned(),
        proceeds_account_id: None,
        gain_account_id: "accG".to_owned(),
        loss_account_id: "accL".to_owned(),
        evidence_ref: "Disposal approved by operations".to_owned(),
        idempotency_key: ok_key(),
    }
}

fn fin_decide_req() -> FinancialDecideRequest {
    FinancialDecideRequest {
        asset_id: "fa1".to_owned(),
        asset_version: 2,
        expected_version: 1,
        reason: "Reviewed disposal evidence".to_owned(),
        idempotency_key: ok_key(),
    }
}

fn chart_req() -> FinancialChartRequest {
    FinancialChartRequest {
        context_key: fin_ctx_key(),
        name: "Thai GAAP".to_owned(),
        base_currency: "THB".to_owned(),
        accounting_basis: "IFRS".to_owned(),
        idempotency_key: ok_key(),
    }
}

fn account_req() -> FinancialAccountRequest {
    FinancialAccountRequest {
        context_key: fin_ctx_key(),
        chart_id: "ch1".to_owned(),
        code: "1010".to_owned(),
        name: "Equipment".to_owned(),
        category: "asset".to_owned(),
        currency: None,
        control_kind: "none".to_owned(),
        is_control: false,
        idempotency_key: ok_key(),
    }
}

fn period_req() -> FinancialPeriodRequest {
    FinancialPeriodRequest {
        context_key: fin_ctx_key(),
        name: "2026-02".to_owned(),
        start_date: "2026-02-01".to_owned(),
        end_date: "2026-02-28".to_owned(),
        idempotency_key: ok_key(),
    }
}

fn rate_req() -> FinancialRateRequest {
    FinancialRateRequest {
        context_key: fin_ctx_key(),
        currency: "EUR".to_owned(),
        effective_date: "2026-01-01".to_owned(),
        currency_per_usd: "0.92".to_owned(),
        note: String::new(),
        idempotency_key: ok_key(),
    }
}

#[test]
fn mock_write_defaults_fail_closed() {
    let mock = Mock::sample();
    let unavailable = |message: &str| AssetsError::Unavailable(message.to_owned());
    assert_eq!(
        run(mock.place_asset("ast1", &place_req())).expect_err("place default"),
        unavailable("Custody assignment is unavailable in this view.")
    );
    assert_eq!(
        run(mock.request_retirement("ast1", &retire_req())).expect_err("retire default"),
        unavailable("Retirement requests are unavailable in this view.")
    );
    assert_eq!(
        run(mock.approve_retirement("ast1", &retire_req())).expect_err("approve default"),
        unavailable("Retirement approval is unavailable in this view.")
    );
    assert_eq!(
        run(mock.record_condition("ast1", &condition_req())).expect_err("condition default"),
        unavailable("Condition recording is unavailable in this view.")
    );
    assert_eq!(
        run(mock.link_finance("ast1", &link_req())).expect_err("link default"),
        unavailable("Finance linking is unavailable in this view.")
    );
    assert_eq!(
        run(mock.create_asset(&create_req())).expect_err("create asset default"),
        unavailable("Asset registration is unavailable in this view.")
    );
    assert_eq!(
        run(mock.create_work(&create_work_req())).expect_err("create work default"),
        unavailable("Opening work is unavailable in this view.")
    );
    assert_eq!(
        run(mock.schedule_work("w1", &schedule_req())).expect_err("schedule default"),
        unavailable("Scheduling work is unavailable in this view.")
    );
    assert_eq!(
        run(mock.start_work("w1", &change_request())).expect_err("start default"),
        unavailable("Starting work is unavailable in this view.")
    );
    assert_eq!(
        run(mock.block_work("w1", &change_request())).expect_err("block default"),
        unavailable("Blocking work is unavailable in this view.")
    );
    assert_eq!(
        run(mock.resume_work("w1", &change_request())).expect_err("resume default"),
        unavailable("Resuming work is unavailable in this view.")
    );
    assert_eq!(
        run(mock.complete_work("w1", &complete_req())).expect_err("complete default"),
        unavailable("Completing work is unavailable in this view.")
    );
    assert_eq!(
        run(mock.cancel_work("w1", &change_request())).expect_err("cancel work default"),
        unavailable("Cancelling work is unavailable in this view.")
    );
    assert_eq!(
        run(mock.issue_part("w1", &issue_request())).expect_err("issue default"),
        unavailable("Issuing spare parts is unavailable in this view.")
    );
    assert_eq!(
        run(mock.create_plan(&create_plan_request())).expect_err("create plan default"),
        unavailable("Creating preventive plans is unavailable in this view.")
    );
    assert_eq!(
        run(mock.revise_plan("plan1", &revise_req())).expect_err("revise default"),
        unavailable("Revising preventive plans is unavailable in this view.")
    );
    assert_eq!(
        run(mock.activate_plan("plan1", &plan_change_req())).expect_err("activate default"),
        unavailable("Activating preventive plans is unavailable in this view.")
    );
    assert_eq!(
        run(mock.generate_plan("plan1", &plan_change_req())).expect_err("generate default"),
        unavailable("Generating preventive work is unavailable in this view.")
    );
    assert_eq!(
        run(mock.pause_plan("plan1", &plan_change_req())).expect_err("pause default"),
        unavailable("Pausing preventive plans is unavailable in this view.")
    );
    assert_eq!(
        run(mock.cancel_plan("plan1", &plan_change_req())).expect_err("cancel plan default"),
        unavailable("Cancelling preventive plans is unavailable in this view.")
    );
    assert_eq!(
        run(mock.create_financial(&fin_create_request())).expect_err("create financial default"),
        unavailable("Preparing financial assets is unavailable in this view.")
    );
    assert_eq!(
        run(mock.edit_financial("fa1", &fin_edit_req())).expect_err("edit financial default"),
        unavailable("Editing financial assets is unavailable in this view.")
    );
    assert_eq!(
        run(mock.cancel_financial("fa1", &fin_cancel_req())).expect_err("cancel financial default"),
        unavailable("Cancelling financial assets is unavailable in this view.")
    );
    assert_eq!(
        run(mock.recognize_financial("fa1", &fin_recognize_req())).expect_err("recognize default"),
        unavailable("Recognising financial assets is unavailable in this view.")
    );
    assert_eq!(
        run(mock.prepare_financial_disposal("fa1", &fin_prepare_req()))
            .expect_err("prepare disposal default"),
        unavailable("Preparing disposals is unavailable in this view.")
    );
    assert_eq!(
        run(mock.decide_financial_disposal("d1", true, &fin_decide_req()))
            .expect_err("decide disposal default"),
        unavailable("Deciding disposals is unavailable in this view.")
    );
    assert_eq!(
        run(mock.create_financial_chart(&chart_req())).expect_err("chart default"),
        unavailable("Creating charts is unavailable in this view.")
    );
    assert_eq!(
        run(mock.create_financial_account(&account_req())).expect_err("account default"),
        unavailable("Creating accounts is unavailable in this view.")
    );
    assert_eq!(
        run(mock.create_financial_period(&period_req())).expect_err("period default"),
        unavailable("Creating periods is unavailable in this view.")
    );
    assert_eq!(
        run(mock.confirm_financial_rate(&rate_req())).expect_err("rate default"),
        unavailable("Confirming rates is unavailable in this view.")
    );
}

#[test]
fn http_asset_and_work_writes_transport_down_map_unavailable() {
    let down = || AssetsError::Unavailable("connection refused".to_owned());
    let rec = CmdRec::down("connection refused");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.place_asset("ast1", &place_req())).expect_err("place down"),
        down()
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = CmdRec::down("connection refused");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.request_retirement("ast1", &retire_req())).expect_err("retire down"),
        down()
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = CmdRec::down("connection refused");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.approve_retirement("ast1", &retire_req())).expect_err("approve down"),
        down()
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = CmdRec::down("connection refused");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.record_condition("ast1", &condition_req())).expect_err("condition down"),
        down()
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = CmdRec::down("connection refused");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.link_finance("ast1", &link_req())).expect_err("link down"),
        down()
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = CmdRec::down("connection refused");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.create_asset(&create_req())).expect_err("create asset down"),
        down()
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = CmdRec::down("connection refused");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.create_work(&create_work_req())).expect_err("create work down"),
        down()
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = CmdRec::down("connection refused");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.schedule_work("w1", &schedule_req())).expect_err("schedule down"),
        down()
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = CmdRec::down("connection refused");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.start_work("w1", &change_request())).expect_err("start down"),
        down()
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = CmdRec::down("connection refused");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.block_work("w1", &change_request())).expect_err("block down"),
        down()
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = CmdRec::down("connection refused");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.resume_work("w1", &change_request())).expect_err("resume down"),
        down()
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = CmdRec::down("connection refused");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.complete_work("w1", &complete_req())).expect_err("complete down"),
        down()
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = CmdRec::down("connection refused");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.cancel_work("w1", &change_request())).expect_err("cancel work down"),
        down()
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = CmdRec::down("connection refused");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.issue_part("w1", &issue_request())).expect_err("issue down"),
        down()
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_plan_and_financial_writes_transport_down_map_unavailable() {
    let down = || AssetsError::Unavailable("connection refused".to_owned());
    let rec = CmdRec::down("connection refused");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.create_plan(&create_plan_request())).expect_err("create plan down"),
        down()
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = CmdRec::down("connection refused");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.revise_plan("plan1", &revise_req())).expect_err("revise down"),
        down()
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = CmdRec::down("connection refused");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.activate_plan("plan1", &plan_change_req())).expect_err("activate down"),
        down()
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = CmdRec::down("connection refused");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.generate_plan("plan1", &plan_change_req())).expect_err("generate down"),
        down()
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = CmdRec::down("connection refused");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.pause_plan("plan1", &plan_change_req())).expect_err("pause down"),
        down()
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = CmdRec::down("connection refused");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.cancel_plan("plan1", &plan_change_req())).expect_err("cancel plan down"),
        down()
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = CmdRec::down("connection refused");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.create_financial(&fin_create_request())).expect_err("create financial down"),
        down()
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = CmdRec::down("connection refused");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.edit_financial("fa1", &fin_edit_req())).expect_err("edit financial down"),
        down()
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = CmdRec::down("connection refused");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.cancel_financial("fa1", &fin_cancel_req())).expect_err("cancel financial down"),
        down()
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = CmdRec::down("connection refused");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.recognize_financial("fa1", &fin_recognize_req())).expect_err("recognize down"),
        down()
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = CmdRec::down("connection refused");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.prepare_financial_disposal("fa1", &fin_prepare_req()))
            .expect_err("prepare disposal down"),
        down()
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = CmdRec::down("connection refused");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.decide_financial_disposal("d1", true, &fin_decide_req()))
            .expect_err("decide disposal down"),
        down()
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = CmdRec::down("connection refused");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.create_financial_chart(&chart_req())).expect_err("chart down"),
        down()
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = CmdRec::down("connection refused");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.create_financial_account(&account_req())).expect_err("account down"),
        down()
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = CmdRec::down("connection refused");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.create_financial_period(&period_req())).expect_err("period down"),
        down()
    );
    assert_eq!(rec.calls().len(), 1);
    let rec = CmdRec::down("connection refused");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.confirm_financial_rate(&rate_req())).expect_err("rate down"),
        down()
    );
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn http_write_status_mapping_covers_auth_not_found_conflict_and_validation() {
    let port = cmd_http(CmdRec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    assert_eq!(
        run(port.place_asset("ast1", &place_req())).expect_err("place unauthorized"),
        AssetsError::Unauthorized
    );
    let port = cmd_http(CmdRec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    assert_eq!(
        run(port.approve_retirement("ast1", &retire_req())).expect_err("approve unauthorized"),
        AssetsError::Unauthorized
    );
    let port = cmd_http(CmdRec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Asset not found."}}"#,
    ));
    assert_eq!(
        run(port.link_finance("ast1", &link_req())).expect_err("link missing"),
        AssetsError::NotFound
    );
    let port = cmd_http(CmdRec::new(
        422,
        r#"{"error":{"code":"VALIDATION","message":"Bad code."}}"#,
    ));
    assert_eq!(
        run(port.create_asset(&create_req())).expect_err("create rejected"),
        AssetsError::Invalid("Bad code.".to_owned())
    );
    let port = cmd_http(CmdRec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Plan not found."}}"#,
    ));
    assert_eq!(
        run(port.create_plan(&create_plan_request())).expect_err("create plan missing"),
        AssetsError::NotFound
    );
    let port = cmd_http(CmdRec::new(
        409,
        r#"{"error":{"code":"CONFLICT","message":"Stale plan."}}"#,
    ));
    assert_eq!(
        run(port.generate_plan("plan1", &plan_change_req())).expect_err("generate conflict"),
        AssetsError::Conflict("Stale plan.".to_owned())
    );
    let port = cmd_http(CmdRec::new(
        409,
        r#"{"error":{"code":"CONFLICT","message":"Stale work."}}"#,
    ));
    assert_eq!(
        run(port.block_work("w1", &change_request())).expect_err("block conflict"),
        AssetsError::Conflict("Stale work.".to_owned())
    );
    let port = cmd_http(CmdRec::new(
        422,
        r#"{"error":{"code":"VALIDATION","message":"Insufficient stock."}}"#,
    ));
    assert_eq!(
        run(port.issue_part("w1", &issue_request())).expect_err("issue rejected"),
        AssetsError::Invalid("Insufficient stock.".to_owned())
    );
    let port = cmd_http(CmdRec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    assert_eq!(
        run(port.create_financial(&fin_create_request()))
            .expect_err("create financial unauthorized"),
        AssetsError::Unauthorized
    );
    let port = cmd_http(CmdRec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.edit_financial("fa1", &fin_edit_req())).expect_err("edit forbidden"),
        AssetsError::Forbidden
    );
    let port = cmd_http(CmdRec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Asset not found."}}"#,
    ));
    assert_eq!(
        run(port.recognize_financial("fa1", &fin_recognize_req())).expect_err("recognize missing"),
        AssetsError::NotFound
    );
    let port = cmd_http(CmdRec::new(
        409,
        r#"{"error":{"code":"CONFLICT","message":"Stale disposal."}}"#,
    ));
    assert_eq!(
        run(port.decide_financial_disposal("d1", false, &fin_decide_req()))
            .expect_err("decide conflict"),
        AssetsError::Conflict("Stale disposal.".to_owned())
    );
    let port = cmd_http(CmdRec::new(
        422,
        r#"{"error":{"code":"VALIDATION","message":"Duplicate chart."}}"#,
    ));
    assert_eq!(
        run(port.create_financial_chart(&chart_req())).expect_err("chart rejected"),
        AssetsError::Invalid("Duplicate chart.".to_owned())
    );
}

#[test]
fn http_write_empty_slug_fails_locally_without_post() {
    let rec = CmdRec::new(200, "{}");
    let port = HttpAssetsPort::new(
        "http://127.0.0.1:4100",
        "",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        rec.clone(),
    )
    .with_context(ctx());
    assert_eq!(
        run(port.place_asset("ast1", &place_req())).expect_err("place slug"),
        AssetsError::Invalid("holding slug is required".to_owned())
    );
    let rec = CmdRec::new(200, "{}");
    let port = HttpAssetsPort::new(
        "http://127.0.0.1:4100",
        "",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        rec.clone(),
    )
    .with_context(ctx());
    assert_eq!(
        run(port.create_financial(&fin_create_request())).expect_err("financial slug"),
        AssetsError::Invalid("holding slug is required".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_place_asset_residual_validation_and_receipts() {
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.place_asset("", &place_req())).expect_err("id required"),
        AssetsError::Invalid("asset id is required".to_owned())
    );
    let mut bad = place_req();
    bad.placement = "x".repeat(201);
    assert_eq!(
        run(port.place_asset("ast1", &bad)).expect_err("placement too long"),
        AssetsError::Invalid("Enter a placement between 2 and 200 characters.".to_owned())
    );
    let mut bad = place_req();
    bad.reason = "no".to_owned();
    assert_eq!(
        run(port.place_asset("ast1", &bad)).expect_err("short reason"),
        AssetsError::Invalid("Enter a reason between 3 and 2000 characters.".to_owned())
    );
    let mut bad = place_req();
    bad.reason = "r".repeat(2001);
    assert_eq!(
        run(port.place_asset("ast1", &bad)).expect_err("long reason"),
        AssetsError::Invalid("Enter a reason between 3 and 2000 characters.".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = cmd_http(CmdRec::new(
        200,
        r#"{"data":{"id":"ast1","version":4,"status":"registered"},"context":{}}"#,
    ));
    assert_eq!(
        run(port.place_asset("ast1", &place_req())).expect_err("status mismatch"),
        AssetsError::Unavailable("asset command receipt mismatch".to_owned())
    );
    let port = cmd_http(CmdRec::new(
        200,
        r#"{"data":{"id":"other","version":4,"status":"in_service"},"context":{}}"#,
    ));
    assert_eq!(
        run(port.place_asset("ast1", &place_req())).expect_err("id mismatch"),
        AssetsError::Unavailable("asset command receipt mismatch".to_owned())
    );
    let port = cmd_http(CmdRec::new(
        200,
        r#"{"data":{"id":"ast1","status":"in_service"},"context":{}}"#,
    ));
    assert_eq!(
        run(port.place_asset("ast1", &place_req())).expect_err("missing version"),
        AssetsError::Unavailable("malformed asset command row".to_owned())
    );
    let port = cmd_http(CmdRec::new(
        200,
        r#"{"data":{"id":"ast1","version":9,"status":"in_service"},"context":{}}"#,
    ));
    assert_eq!(
        run(port.place_asset("ast1", &place_req())).expect_err("version mismatch"),
        AssetsError::Unavailable("asset command receipt mismatch".to_owned())
    );
}

#[test]
fn http_retire_and_condition_residual_validation_and_receipts() {
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.request_retirement("", &retire_req())).expect_err("retire id"),
        AssetsError::Invalid("asset id is required".to_owned())
    );
    let mut bad = retire_req();
    bad.expected_version = 0;
    assert_eq!(
        run(port.request_retirement("ast1", &bad)).expect_err("retire version"),
        AssetsError::Invalid("Refresh to load the current asset version.".to_owned())
    );
    let mut bad = retire_req();
    bad.idempotency_key = "x".to_owned();
    assert_eq!(
        run(port.request_retirement("ast1", &bad)).expect_err("retire key"),
        AssetsError::Invalid("Use a valid command key for this action.".to_owned())
    );
    let mut bad = retire_req();
    bad.reason = "r".repeat(2001);
    assert_eq!(
        run(port.request_retirement("ast1", &bad)).expect_err("retire long reason"),
        AssetsError::Invalid("Enter a reason between 3 and 2000 characters.".to_owned())
    );
    let mut bad = retire_req();
    bad.expected_version = 0;
    assert_eq!(
        run(port.approve_retirement("ast1", &bad)).expect_err("approve version"),
        AssetsError::Invalid("Refresh to load the current asset version.".to_owned())
    );
    let mut bad = retire_req();
    bad.reason = "no".to_owned();
    assert_eq!(
        run(port.approve_retirement("ast1", &bad)).expect_err("approve reason"),
        AssetsError::Invalid("Enter a reason between 3 and 2000 characters.".to_owned())
    );
    assert_eq!(
        run(port.record_condition("", &condition_req())).expect_err("condition id"),
        AssetsError::Invalid("asset id is required".to_owned())
    );
    let mut bad = condition_req();
    bad.expected_version = 0;
    assert_eq!(
        run(port.record_condition("ast1", &bad)).expect_err("condition version"),
        AssetsError::Invalid("Refresh to load the current asset version.".to_owned())
    );
    let mut bad = condition_req();
    bad.condition = String::new();
    assert_eq!(
        run(port.record_condition("ast1", &bad)).expect_err("empty condition"),
        AssetsError::Invalid("Choose a condition.".to_owned())
    );
    let mut bad = condition_req();
    bad.idempotency_key = "bad key!".to_owned();
    assert_eq!(
        run(port.record_condition("ast1", &bad)).expect_err("condition key"),
        AssetsError::Invalid("Use a valid command key for this action.".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = cmd_http(CmdRec::new(
        200,
        r#"{"data":{"id":"ast1","version":4,"status":"retirement_pending"},"context":{}}"#,
    ));
    assert_eq!(
        run(port.approve_retirement("ast1", &retire_req())).expect_err("approve status mismatch"),
        AssetsError::Unavailable("asset command receipt mismatch".to_owned())
    );
    let port = cmd_http(CmdRec::new(
        200,
        r#"{"data":{"id":"ast1","version":9,"status":"retired"},"context":{}}"#,
    ));
    assert_eq!(
        run(port.approve_retirement("ast1", &retire_req())).expect_err("approve version mismatch"),
        AssetsError::Unavailable("asset command receipt mismatch".to_owned())
    );
    let port = cmd_http(CmdRec::new(
        200,
        r#"{"data":{"id":"ast1","version":4,"status":"retired"},"context":{}}"#,
    ));
    assert_eq!(
        run(port.record_condition("ast1", &condition_req()))
            .expect_err("condition status mismatch"),
        AssetsError::Unavailable("asset command receipt mismatch".to_owned())
    );
    let port = cmd_http(CmdRec::new(
        200,
        r#"{"data":{"id":"other","version":4,"status":"in_service"},"context":{}}"#,
    ));
    assert_eq!(
        run(port.record_condition("ast1", &condition_req())).expect_err("condition id mismatch"),
        AssetsError::Unavailable("asset command receipt mismatch".to_owned())
    );
}

#[test]
fn http_link_finance_residual_validation_and_receipts() {
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.link_finance("", &link_req())).expect_err("link id"),
        AssetsError::Invalid("asset id is required".to_owned())
    );
    let mut bad = link_req();
    bad.expected_version = 0;
    assert_eq!(
        run(port.link_finance("ast1", &bad)).expect_err("link version"),
        AssetsError::Invalid("Refresh to load the current asset version.".to_owned())
    );
    let mut bad = link_req();
    bad.finance_asset_id = "  ".to_owned();
    assert_eq!(
        run(port.link_finance("ast1", &bad)).expect_err("link blank finance"),
        AssetsError::Invalid("Choose a Finance asset.".to_owned())
    );
    let mut bad = link_req();
    bad.reason = "no".to_owned();
    assert_eq!(
        run(port.link_finance("ast1", &bad)).expect_err("link reason"),
        AssetsError::Invalid("Enter a reason between 3 and 2000 characters.".to_owned())
    );
    let mut bad = link_req();
    bad.idempotency_key = "x".to_owned();
    assert_eq!(
        run(port.link_finance("ast1", &bad)).expect_err("link key"),
        AssetsError::Invalid("Use a valid command key for this action.".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = cmd_http(CmdRec::new(
        200,
        r#"{"data":{"id":"ast1","version":9,"status":"in_service"},"context":{}}"#,
    ));
    assert_eq!(
        run(port.link_finance("ast1", &link_req())).expect_err("link version mismatch"),
        AssetsError::Unavailable("asset command receipt mismatch".to_owned())
    );
    let port = cmd_http(CmdRec::new(
        200,
        r#"{"data":{"id":"other","version":4,"status":"in_service"},"context":{}}"#,
    ));
    assert_eq!(
        run(port.link_finance("ast1", &link_req())).expect_err("link id mismatch"),
        AssetsError::Unavailable("asset command receipt mismatch".to_owned())
    );
}

#[test]
fn http_create_asset_residual_validation_and_receipts() {
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    let mut bad = create_req();
    bad.branch_id = String::new();
    assert_eq!(
        run(port.create_asset(&bad)).expect_err("branch required"),
        AssetsError::Invalid("Choose a branch.".to_owned())
    );
    let mut bad = create_req();
    bad.department_id = Some(String::new());
    assert_eq!(
        run(port.create_asset(&bad)).expect_err("blank department"),
        AssetsError::Invalid("Choose a department, or leave it empty.".to_owned())
    );
    let mut bad = create_req();
    bad.code = String::new();
    assert_eq!(
        run(port.create_asset(&bad)).expect_err("code required"),
        AssetsError::Invalid("Enter an asset code of at most 80 characters.".to_owned())
    );
    let mut bad = create_req();
    bad.name = "x".to_owned();
    assert_eq!(
        run(port.create_asset(&bad)).expect_err("short name"),
        AssetsError::Invalid("Enter an asset name between 2 and 160 characters.".to_owned())
    );
    let mut bad = create_req();
    bad.category = "x".to_owned();
    assert_eq!(
        run(port.create_asset(&bad)).expect_err("short category"),
        AssetsError::Invalid("Enter an asset category between 2 and 80 characters.".to_owned())
    );
    let mut bad = create_req();
    bad.currency = "TH".to_owned();
    assert_eq!(
        run(port.create_asset(&bad)).expect_err("currency length"),
        AssetsError::Invalid("Use a three-letter ISO currency.".to_owned())
    );
    let mut bad = create_req();
    bad.warranty_end = Some("2026-02-30".to_owned());
    assert_eq!(
        run(port.create_asset(&bad)).expect_err("warranty date"),
        AssetsError::Invalid("Enter a real date in YYYY-MM-DD form.".to_owned())
    );
    let mut bad = create_req();
    bad.finance_asset_id = Some("fin1".to_owned());
    bad.finance_asset_version = Some(0);
    assert_eq!(
        run(port.create_asset(&bad)).expect_err("finance version zero"),
        AssetsError::Invalid("Choose a Finance asset.".to_owned())
    );
    let mut bad = create_req();
    bad.finance_asset_id = Some(String::new());
    bad.finance_asset_version = Some(2);
    assert_eq!(
        run(port.create_asset(&bad)).expect_err("finance blank id"),
        AssetsError::Invalid("Choose a Finance asset.".to_owned())
    );
    let mut bad = create_req();
    bad.idempotency_key = "x".to_owned();
    assert_eq!(
        run(port.create_asset(&bad)).expect_err("create key"),
        AssetsError::Invalid("Use a valid command key for this action.".to_owned())
    );
    assert!(rec.calls().is_empty());
    let key = "assets-create-testkey1";
    let port = cmd_http(CmdRec::new(
        200,
        &format!(
            r#"{{"data":{{"id":"asset-{key}","version":1,"status":"in_service","cost":"10.00","currency":"THB"}},"context":{{}}}}"#
        ),
    ));
    assert_eq!(
        run(port.create_asset(&create_req())).expect_err("create status mismatch"),
        AssetsError::Unavailable("asset command receipt mismatch".to_owned())
    );
    let port = cmd_http(CmdRec::new(
        200,
        &format!(
            r#"{{"data":{{"id":"asset-{key}","version":2,"status":"registered","cost":"10.00","currency":"THB"}},"context":{{}}}}"#
        ),
    ));
    assert_eq!(
        run(port.create_asset(&create_req())).expect_err("create version mismatch"),
        AssetsError::Unavailable("asset command receipt mismatch".to_owned())
    );
}

#[test]
fn http_work_residual_validation_and_receipts() {
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    let reason_msg = "Enter a reason between 3 and 2000 characters.".to_owned();
    let key_msg = "Use a valid command key for this action.".to_owned();
    let version_msg = "Refresh to load the current work version.".to_owned();
    let mut bad = change_request();
    bad.reason = "no".to_owned();
    assert_eq!(
        run(port.block_work("w1", &bad)).expect_err("block reason"),
        AssetsError::Invalid(reason_msg.clone())
    );
    let mut bad = change_request();
    bad.idempotency_key = "x".to_owned();
    assert_eq!(
        run(port.resume_work("w1", &bad)).expect_err("resume key"),
        AssetsError::Invalid(key_msg.clone())
    );
    let mut bad = change_request();
    bad.expected_version = 0;
    assert_eq!(
        run(port.cancel_work("w1", &bad)).expect_err("cancel version"),
        AssetsError::Invalid(version_msg.clone())
    );
    let mut bad = schedule_req();
    bad.expected_version = 0;
    assert_eq!(
        run(port.schedule_work("w1", &bad)).expect_err("schedule version"),
        AssetsError::Invalid(version_msg.clone())
    );
    let mut bad = schedule_req();
    bad.reason = "no".to_owned();
    assert_eq!(
        run(port.schedule_work("w1", &bad)).expect_err("schedule reason"),
        AssetsError::Invalid(reason_msg.clone())
    );
    let mut bad = complete_req();
    bad.expected_version = 0;
    assert_eq!(
        run(port.complete_work("w1", &bad)).expect_err("complete version"),
        AssetsError::Invalid(version_msg.clone())
    );
    let mut bad = complete_req();
    bad.evidence = "e".repeat(4001);
    assert_eq!(
        run(port.complete_work("w1", &bad)).expect_err("evidence too long"),
        AssetsError::Invalid("Enter completion evidence between 3 and 4000 characters.".to_owned())
    );
    let mut bad = create_work_req();
    bad.owner_id = String::new();
    assert_eq!(
        run(port.create_work(&bad)).expect_err("create owner"),
        AssetsError::Invalid("Choose an owner.".to_owned())
    );
    let mut bad = create_work_req();
    bad.asset_version = 0;
    assert_eq!(
        run(port.create_work(&bad)).expect_err("create asset version"),
        AssetsError::Invalid("Choose an asset.".to_owned())
    );
    let mut bad = create_work_req();
    bad.reason = "no".to_owned();
    assert_eq!(
        run(port.create_work(&bad)).expect_err("create reason"),
        AssetsError::Invalid(reason_msg.clone())
    );
    let mut bad = create_work_req();
    bad.idempotency_key = "bad key!".to_owned();
    assert_eq!(
        run(port.create_work(&bad)).expect_err("create key"),
        AssetsError::Invalid(key_msg)
    );
    assert!(rec.calls().is_empty());
    let port = cmd_http(CmdRec::new(
        200,
        r#"{"data":{"id":"w1","version":4,"status":"in_progress"},"context":{}}"#,
    ));
    assert_eq!(
        run(port.block_work("w1", &change_request())).expect_err("block status mismatch"),
        AssetsError::Unavailable("work command receipt mismatch".to_owned())
    );
    let port = cmd_http(CmdRec::new(
        200,
        r#"{"data":{"id":"w1","version":9,"status":"in_progress"},"context":{}}"#,
    ));
    assert_eq!(
        run(port.resume_work("w1", &change_request())).expect_err("resume version mismatch"),
        AssetsError::Unavailable("work command receipt mismatch".to_owned())
    );
    let port = cmd_http(CmdRec::new(
        200,
        r#"{"data":{"id":"other","version":4,"status":"cancelled"},"context":{}}"#,
    ));
    assert_eq!(
        run(port.cancel_work("w1", &change_request())).expect_err("cancel id mismatch"),
        AssetsError::Unavailable("work command receipt mismatch".to_owned())
    );
    let port = cmd_http(CmdRec::new(
        200,
        r#"{"data":{"id":"w1","version":4,"status":"open"},"context":{}}"#,
    ));
    assert_eq!(
        run(port.schedule_work("w1", &schedule_req())).expect_err("schedule status mismatch"),
        AssetsError::Unavailable("work command receipt mismatch".to_owned())
    );
    let port = cmd_http(CmdRec::new(
        200,
        r#"{"data":{"id":"w1","version":4,"status":"in_progress"},"context":{}}"#,
    ));
    assert_eq!(
        run(port.complete_work("w1", &complete_req())).expect_err("complete status mismatch"),
        AssetsError::Unavailable("work command receipt mismatch".to_owned())
    );
    let port = cmd_http(CmdRec::new(
        200,
        r#"{"data":{"id":"maintenance-assets-test-key-0001","version":1,"status":"scheduled"},"context":{}}"#,
    ));
    assert_eq!(
        run(port.create_work(&create_work_req())).expect_err("create status mismatch"),
        AssetsError::Unavailable("work command receipt mismatch".to_owned())
    );
    let port = cmd_http(CmdRec::new(
        200,
        r#"{"data":{"id":"maintenance-assets-test-key-0001","version":2,"status":"open"},"context":{}}"#,
    ));
    assert_eq!(
        run(port.create_work(&create_work_req())).expect_err("create version mismatch"),
        AssetsError::Unavailable("work command receipt mismatch".to_owned())
    );
}

#[test]
fn http_issue_part_residual_validation_and_empty_allocations() {
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    let mut bad = issue_request();
    bad.warehouse_id = String::new();
    assert_eq!(
        run(port.issue_part("w1", &bad)).expect_err("warehouse required"),
        AssetsError::Invalid("Choose a warehouse.".to_owned())
    );
    let mut bad = issue_request();
    bad.product_id = String::new();
    assert_eq!(
        run(port.issue_part("w1", &bad)).expect_err("product required"),
        AssetsError::Invalid("Choose a spare part.".to_owned())
    );
    let mut bad = issue_request();
    bad.quantity_milli = 9_007_199_254_740_992;
    assert_eq!(
        run(port.issue_part("w1", &bad)).expect_err("quantity ceiling"),
        AssetsError::Invalid("Enter a quantity greater than zero.".to_owned())
    );
    let mut bad = issue_request();
    bad.allocations[0].lot_id = String::new();
    assert_eq!(
        run(port.issue_part("w1", &bad)).expect_err("lot required"),
        AssetsError::Invalid("Choose a source lot.".to_owned())
    );
    let mut bad = issue_request();
    bad.allocations[0].quantity_milli = -5;
    assert_eq!(
        run(port.issue_part("w1", &bad)).expect_err("negative lot quantity"),
        AssetsError::Invalid("Enter a lot quantity greater than zero.".to_owned())
    );
    let mut bad = issue_request();
    bad.reason = "no".to_owned();
    assert_eq!(
        run(port.issue_part("w1", &bad)).expect_err("issue reason"),
        AssetsError::Invalid("Enter a reason between 3 and 2000 characters.".to_owned())
    );
    let mut bad = issue_request();
    bad.expected_version = 0;
    assert_eq!(
        run(port.issue_part("w1", &bad)).expect_err("issue version"),
        AssetsError::Invalid("Refresh to load the current work version.".to_owned())
    );
    assert!(rec.calls().is_empty());
    let rec = CmdRec::new(
        200,
        r#"{"data":{"id":"w1","version":4,"status":"in_progress"},"context":{}}"#,
    );
    let port = cmd_http(rec.clone());
    let mut bare = issue_request();
    bare.allocations = Vec::new();
    let outcome = run(port.issue_part("w1", &bare)).expect("bare issue outcome");
    assert_eq!(outcome.status, "in_progress");
    let calls = rec.calls();
    assert!(calls[0].3.contains(r#""allocations":[]"#));
}

#[test]
fn http_plan_residual_validation_and_receipts() {
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    let mut bad = create_plan_request();
    bad.asset_id = String::new();
    assert_eq!(
        run(port.create_plan(&bad)).expect_err("plan asset"),
        AssetsError::Invalid("Choose an asset.".to_owned())
    );
    let mut bad = create_plan_request();
    bad.asset_version = 0;
    assert_eq!(
        run(port.create_plan(&bad)).expect_err("plan asset version"),
        AssetsError::Invalid("Choose an asset.".to_owned())
    );
    let mut bad = create_plan_request();
    bad.title = "no".to_owned();
    assert_eq!(
        run(port.create_plan(&bad)).expect_err("plan short title"),
        AssetsError::Invalid("Enter a title between 3 and 160 characters.".to_owned())
    );
    let mut bad = create_plan_request();
    bad.title = "t".repeat(161);
    assert_eq!(
        run(port.create_plan(&bad)).expect_err("plan long title"),
        AssetsError::Invalid("Enter a title between 3 and 160 characters.".to_owned())
    );
    let mut bad = create_plan_request();
    bad.priority = "urgent".to_owned();
    assert_eq!(
        run(port.create_plan(&bad)).expect_err("plan priority"),
        AssetsError::Invalid("Choose a priority.".to_owned())
    );
    let mut bad = create_plan_request();
    bad.owner_id = String::new();
    assert_eq!(
        run(port.create_plan(&bad)).expect_err("plan owner"),
        AssetsError::Invalid("Choose an owner.".to_owned())
    );
    let mut bad = create_plan_request();
    bad.interval_days = 3651;
    assert_eq!(
        run(port.create_plan(&bad)).expect_err("plan interval ceiling"),
        AssetsError::Invalid("Enter a repeat interval between 1 and 3650 days.".to_owned())
    );
    let mut bad = create_plan_request();
    bad.first_due_at = 0;
    assert_eq!(
        run(port.create_plan(&bad)).expect_err("plan first due"),
        AssetsError::Invalid("Enter a valid first due time.".to_owned())
    );
    let mut bad = create_plan_request();
    bad.lead_days = -1;
    assert_eq!(
        run(port.create_plan(&bad)).expect_err("plan negative lead"),
        AssetsError::Invalid("Enter a planning window between 0 and 60 days.".to_owned())
    );
    let mut bad = create_plan_request();
    bad.reason = "no".to_owned();
    assert_eq!(
        run(port.create_plan(&bad)).expect_err("plan reason"),
        AssetsError::Invalid("Enter a reason between 3 and 2000 characters.".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = cmd_http(CmdRec::new(
        200,
        r#"{"data":{"id":"maintenance-plan-assets-test-key-0001","version":2,"status":"draft"},"context":{}}"#,
    ));
    assert_eq!(
        run(port.create_plan(&create_plan_request())).expect_err("create plan version mismatch"),
        AssetsError::Unavailable("plan command receipt mismatch".to_owned())
    );
    let port = cmd_http(CmdRec::new(
        200,
        r#"{"data":{"id":"maintenance-plan-assets-test-key-0001","version":1,"status":"active"},"context":{}}"#,
    ));
    assert_eq!(
        run(port.create_plan(&create_plan_request())).expect_err("create plan status mismatch"),
        AssetsError::Unavailable("plan command receipt mismatch".to_owned())
    );
}

#[test]
fn http_revise_and_plan_action_residual_validation_and_receipts() {
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.revise_plan("", &revise_req())).expect_err("revise id"),
        AssetsError::Invalid("plan id is required".to_owned())
    );
    let mut bad = revise_req();
    bad.expected_version = 0;
    assert_eq!(
        run(port.revise_plan("plan1", &bad)).expect_err("revise version"),
        AssetsError::Invalid("Refresh to load the current plan version.".to_owned())
    );
    let mut bad = revise_req();
    bad.interval_days = 0;
    assert_eq!(
        run(port.revise_plan("plan1", &bad)).expect_err("revise interval"),
        AssetsError::Invalid("Enter a repeat interval between 1 and 3650 days.".to_owned())
    );
    assert_eq!(
        run(port.activate_plan("", &plan_change_req())).expect_err("activate id"),
        AssetsError::Invalid("plan id is required".to_owned())
    );
    let mut bad = plan_change_req();
    bad.expected_version = 0;
    assert_eq!(
        run(port.generate_plan("plan1", &bad)).expect_err("generate version"),
        AssetsError::Invalid("Refresh to load the current plan version.".to_owned())
    );
    let mut bad = plan_change_req();
    bad.reason = "no".to_owned();
    assert_eq!(
        run(port.pause_plan("plan1", &bad)).expect_err("pause reason"),
        AssetsError::Invalid("Enter a reason between 3 and 2000 characters.".to_owned())
    );
    let mut bad = plan_change_req();
    bad.idempotency_key = "x".to_owned();
    assert_eq!(
        run(port.cancel_plan("plan1", &bad)).expect_err("cancel key"),
        AssetsError::Invalid("Use a valid command key for this action.".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = cmd_http(CmdRec::new(
        200,
        r#"{"data":{"id":"plan1","version":3,"status":"active"},"context":{}}"#,
    ));
    assert_eq!(
        run(port.revise_plan("plan1", &revise_req())).expect_err("revise status mismatch"),
        AssetsError::Unavailable("plan command receipt mismatch".to_owned())
    );
    let port = cmd_http(CmdRec::new(
        200,
        r#"{"data":{"id":"plan1","version":9,"status":"draft"},"context":{}}"#,
    ));
    assert_eq!(
        run(port.revise_plan("plan1", &revise_req())).expect_err("revise version mismatch"),
        AssetsError::Unavailable("plan command receipt mismatch".to_owned())
    );
    let port = cmd_http(CmdRec::new(
        200,
        r#"{"data":{"id":"plan1","version":3,"status":"draft"},"context":{}}"#,
    ));
    assert_eq!(
        run(port.activate_plan("plan1", &plan_change_req())).expect_err("activate status mismatch"),
        AssetsError::Unavailable("plan command receipt mismatch".to_owned())
    );
    let port = cmd_http(CmdRec::new(
        200,
        r#"{"data":{"id":"plan1","version":9,"status":"paused"},"context":{}}"#,
    ));
    assert_eq!(
        run(port.pause_plan("plan1", &plan_change_req())).expect_err("pause version mismatch"),
        AssetsError::Unavailable("plan command receipt mismatch".to_owned())
    );
    let port = cmd_http(CmdRec::new(
        200,
        r#"{"data":{"id":"other","version":3,"status":"cancelled"},"context":{}}"#,
    ));
    assert_eq!(
        run(port.cancel_plan("plan1", &plan_change_req())).expect_err("cancel id mismatch"),
        AssetsError::Unavailable("plan command receipt mismatch".to_owned())
    );
    let port = cmd_http(CmdRec::new(
        200,
        r#"{"data":{"id":"plan1","version":3,"status":"active","workOrderId":5},"context":{}}"#,
    ));
    assert_eq!(
        run(port.generate_plan("plan1", &plan_change_req()))
            .expect_err("generate malformed work order"),
        AssetsError::Unavailable("malformed plan command row".to_owned())
    );
    let port = cmd_http(CmdRec::new(
        200,
        r#"{"data":{"id":"plan1","version":3,"status":"active","nextDueAt":"soon"},"context":{}}"#,
    ));
    assert_eq!(
        run(port.generate_plan("plan1", &plan_change_req())).expect_err("generate malformed due"),
        AssetsError::Unavailable("malformed plan command row".to_owned())
    );
}

#[test]
fn http_create_financial_residual_validation_and_receipts() {
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    let number_msg = "Enter an asset number between 1 and 64 characters.".to_owned();
    let name_msg = "Enter a name between 1 and 200 characters.".to_owned();
    let mut bad = fin_create_request();
    bad.asset_number = String::new();
    assert_eq!(
        run(port.create_financial(&bad)).expect_err("blank number"),
        AssetsError::Invalid(number_msg.clone())
    );
    let mut bad = fin_create_request();
    bad.asset_number = "a".repeat(65);
    assert_eq!(
        run(port.create_financial(&bad)).expect_err("long number"),
        AssetsError::Invalid(number_msg)
    );
    let mut bad = fin_create_request();
    bad.name = String::new();
    assert_eq!(
        run(port.create_financial(&bad)).expect_err("blank name"),
        AssetsError::Invalid(name_msg.clone())
    );
    let mut bad = fin_create_request();
    bad.name = "n".repeat(201);
    assert_eq!(
        run(port.create_financial(&bad)).expect_err("long name"),
        AssetsError::Invalid(name_msg)
    );
    let mut bad = fin_create_request();
    bad.depreciation_account_id = Some(String::new());
    assert_eq!(
        run(port.create_financial(&bad)).expect_err("blank depreciation account"),
        AssetsError::Invalid("Choose a valid account.".to_owned())
    );
    let mut bad = fin_create_request();
    bad.depreciation_expense_account_id = Some("  ".to_owned());
    assert_eq!(
        run(port.create_financial(&bad)).expect_err("blank expense account"),
        AssetsError::Invalid("Choose a valid account.".to_owned())
    );
    let mut bad = fin_create_request();
    bad.currency = "TH".to_owned();
    assert_eq!(
        run(port.create_financial(&bad)).expect_err("currency length"),
        AssetsError::Invalid("Enter a three-letter currency code.".to_owned())
    );
    let mut bad = fin_create_request();
    bad.residual = "abc".to_owned();
    assert_eq!(
        run(port.create_financial(&bad)).expect_err("residual money"),
        AssetsError::Invalid("Enter decimal money amounts.".to_owned())
    );
    let mut bad = fin_create_request();
    bad.useful_life_months = 1201;
    assert_eq!(
        run(port.create_financial(&bad)).expect_err("useful ceiling"),
        AssetsError::Invalid("Enter a useful life between 1 and 1200 months.".to_owned())
    );
    assert!(rec.calls().is_empty());
    let mismatch = AssetsError::Unavailable("financial asset command receipt mismatch".to_owned());
    let port = cmd_http(CmdRec::new(
        201,
        r#"{"data":{"id":"asset-other","status":"draft","version":1,"cost":"1864.00"},"context":{}}"#,
    ));
    assert_eq!(
        run(port.create_financial(&fin_create_request())).expect_err("create id mismatch"),
        mismatch.clone()
    );
    let port = cmd_http(CmdRec::new(
        201,
        r#"{"data":{"companyId":"co1","id":"asset-assets-test-key-0001","status":"in_service","version":1,"cost":"1864.00"},"context":{}}"#,
    ));
    assert_eq!(
        run(port.create_financial(&fin_create_request())).expect_err("create status mismatch"),
        mismatch.clone()
    );
    let port = cmd_http(CmdRec::new(
        201,
        r#"{"data":{"companyId":"co1","id":"asset-assets-test-key-0001","status":"draft","version":2,"cost":"1864.00"},"context":{}}"#,
    ));
    assert_eq!(
        run(port.create_financial(&fin_create_request())).expect_err("create version mismatch"),
        mismatch
    );
}

#[test]
fn http_financial_edit_residual_validation_and_receipts() {
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    let version_msg = "Refresh to load the current asset version.".to_owned();
    let reason_msg = "Enter a reason between 3 and 2000 characters.".to_owned();
    let key_msg = "Use a valid command key for this action.".to_owned();
    assert_eq!(
        run(port.edit_financial("", &fin_edit_req())).expect_err("edit id"),
        AssetsError::Invalid("financial asset id is required".to_owned())
    );
    let mut bad = fin_edit_req();
    bad.expected_version = 0;
    assert_eq!(
        run(port.edit_financial("fa1", &bad)).expect_err("edit version"),
        AssetsError::Invalid(version_msg)
    );
    let mut bad = fin_edit_req();
    bad.reason = "no".to_owned();
    assert_eq!(
        run(port.edit_financial("fa1", &bad)).expect_err("edit reason"),
        AssetsError::Invalid(reason_msg)
    );
    let mut bad = fin_edit_req();
    bad.idempotency_key = "x".to_owned();
    assert_eq!(
        run(port.edit_financial("fa1", &bad)).expect_err("edit key"),
        AssetsError::Invalid(key_msg)
    );
    let mut bad = fin_edit_req();
    bad.asset_number = String::new();
    assert_eq!(
        run(port.edit_financial("fa1", &bad)).expect_err("edit number"),
        AssetsError::Invalid("Enter an asset number between 1 and 64 characters.".to_owned())
    );
    let mut bad = fin_edit_req();
    bad.account_id = String::new();
    assert_eq!(
        run(port.edit_financial("fa1", &bad)).expect_err("edit account"),
        AssetsError::Invalid("Choose an account.".to_owned())
    );
    let mut bad = fin_edit_req();
    bad.currency = "THB1".to_owned();
    assert_eq!(
        run(port.edit_financial("fa1", &bad)).expect_err("edit currency"),
        AssetsError::Invalid("Enter a three-letter currency code.".to_owned())
    );
    let mut bad = fin_edit_req();
    bad.cost = "abc".to_owned();
    assert_eq!(
        run(port.edit_financial("fa1", &bad)).expect_err("edit money"),
        AssetsError::Invalid("Enter decimal money amounts.".to_owned())
    );
    let mut bad = fin_edit_req();
    bad.in_service_date = "2026-02-30".to_owned();
    assert_eq!(
        run(port.edit_financial("fa1", &bad)).expect_err("edit date"),
        AssetsError::Invalid("Enter a valid in-service date.".to_owned())
    );
    let mut bad = fin_edit_req();
    bad.useful_life_months = 0;
    assert_eq!(
        run(port.edit_financial("fa1", &bad)).expect_err("edit useful life"),
        AssetsError::Invalid("Enter a useful life between 1 and 1200 months.".to_owned())
    );
    assert!(rec.calls().is_empty());
    let mismatch = AssetsError::Unavailable("financial asset command receipt mismatch".to_owned());
    for reply in [
        r#"{"data":{"id":"other","status":"draft","version":2,"cost":"1900.00"},"context":{}}"#,
        r#"{"data":{"companyId":"co1","id":"fa1","status":"in_service","version":2,"cost":"1900.00"},"context":{}}"#,
        r#"{"data":{"companyId":"co1","id":"fa1","status":"draft","version":3,"cost":"1900.00"},"context":{}}"#,
        r#"{"data":{"companyId":"co1","id":"fa1","status":"draft","version":2,"cost":"999.00"},"context":{}}"#,
    ] {
        let port = cmd_http(CmdRec::new(201, reply));
        assert_eq!(
            run(port.edit_financial("fa1", &fin_edit_req())).expect_err("edit receipt mismatch"),
            mismatch.clone()
        );
    }
}

#[test]
fn http_financial_cancel_residual_validation_and_receipts() {
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.cancel_financial("", &fin_cancel_req())).expect_err("cancel id"),
        AssetsError::Invalid("financial asset id is required".to_owned())
    );
    let mut bad = fin_cancel_req();
    bad.expected_version = 0;
    assert_eq!(
        run(port.cancel_financial("fa1", &bad)).expect_err("cancel version"),
        AssetsError::Invalid("Refresh to load the current asset version.".to_owned())
    );
    let mut bad = fin_cancel_req();
    bad.reason = "no".to_owned();
    assert_eq!(
        run(port.cancel_financial("fa1", &bad)).expect_err("cancel reason"),
        AssetsError::Invalid("Enter a reason between 3 and 2000 characters.".to_owned())
    );
    let mut bad = fin_cancel_req();
    bad.idempotency_key = "bad key!".to_owned();
    assert_eq!(
        run(port.cancel_financial("fa1", &bad)).expect_err("cancel key"),
        AssetsError::Invalid("Use a valid command key for this action.".to_owned())
    );
    assert!(rec.calls().is_empty());
    let mismatch = AssetsError::Unavailable("financial asset command receipt mismatch".to_owned());
    let port = cmd_http(CmdRec::new(
        201,
        r#"{"data":{"companyId":"co1","id":"fa1","status":"retired","version":3,"cancelled":false},"context":{}}"#,
    ));
    assert_eq!(
        run(port.cancel_financial("fa1", &fin_cancel_req())).expect_err("cancel flag mismatch"),
        mismatch.clone()
    );
    let port = cmd_http(CmdRec::new(
        201,
        r#"{"data":{"companyId":"co1","id":"fa1","status":"draft","version":3,"cancelled":true},"context":{}}"#,
    ));
    assert_eq!(
        run(port.cancel_financial("fa1", &fin_cancel_req())).expect_err("cancel status mismatch"),
        mismatch
    );
    let port = cmd_http(CmdRec::new(
        201,
        r#"{"data":{"companyId":"co1","id":"fa1","status":"retired","version":3},"context":{}}"#,
    ));
    assert_eq!(
        run(port.cancel_financial("fa1", &fin_cancel_req())).expect_err("cancel missing flag"),
        AssetsError::Unavailable("malformed financial asset command row".to_owned())
    );
}

#[test]
fn http_financial_recognize_residual_validation_and_receipts() {
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.recognize_financial("", &fin_recognize_req())).expect_err("recognize id"),
        AssetsError::Invalid("financial asset id is required".to_owned())
    );
    let mut bad = fin_recognize_req();
    bad.expected_version = 0;
    assert_eq!(
        run(port.recognize_financial("fa1", &bad)).expect_err("recognize version"),
        AssetsError::Invalid("Refresh to load the current asset version.".to_owned())
    );
    let mut bad = fin_recognize_req();
    bad.period_id = String::new();
    assert_eq!(
        run(port.recognize_financial("fa1", &bad)).expect_err("recognize period"),
        AssetsError::Invalid("Choose an open period.".to_owned())
    );
    let mut bad = fin_recognize_req();
    bad.entry_date = "2026-02-30".to_owned();
    assert_eq!(
        run(port.recognize_financial("fa1", &bad)).expect_err("recognize entry date"),
        AssetsError::Invalid("Enter a valid entry date.".to_owned())
    );
    let mut bad = fin_recognize_req();
    bad.offset_account_id = String::new();
    assert_eq!(
        run(port.recognize_financial("fa1", &bad)).expect_err("recognize offset"),
        AssetsError::Invalid("Choose an offset account.".to_owned())
    );
    let mut bad = fin_recognize_req();
    bad.evidence_ref = "no".to_owned();
    assert_eq!(
        run(port.recognize_financial("fa1", &bad)).expect_err("recognize evidence"),
        AssetsError::Invalid("Enter a reason between 3 and 2000 characters.".to_owned())
    );
    let mut bad = fin_recognize_req();
    bad.dimensions.insert("k".repeat(81), "ops".to_owned());
    assert_eq!(
        run(port.recognize_financial("fa1", &bad)).expect_err("recognize dimension key"),
        AssetsError::Invalid("Dimension values are too long.".to_owned())
    );
    let mut bad = fin_recognize_req();
    bad.dimensions.insert("dept".to_owned(), "v".repeat(161));
    assert_eq!(
        run(port.recognize_financial("fa1", &bad)).expect_err("recognize dimension value"),
        AssetsError::Invalid("Dimension values are too long.".to_owned())
    );
    let mut bad = fin_recognize_req();
    bad.idempotency_key = "x".to_owned();
    assert_eq!(
        run(port.recognize_financial("fa1", &bad)).expect_err("recognize key"),
        AssetsError::Invalid("Use a valid command key for this action.".to_owned())
    );
    assert!(rec.calls().is_empty());
    let rec = CmdRec::new(
        201,
        r#"{"data":{"companyId":"co1","id":"fa1","status":"in_service","version":2,"journalId":"jrn1"},"context":{}}"#,
    );
    let port = cmd_http(rec.clone());
    let outcome =
        run(port.recognize_financial("fa1", &fin_recognize_req())).expect("bare recognize outcome");
    assert_eq!(outcome.journal_id, "jrn1");
    let calls = rec.calls();
    assert!(calls[0].3.contains(r#""periodId":"per1""#));
    assert!(!calls[0].3.contains("dimensions"));
    let mismatch = AssetsError::Unavailable("financial asset command receipt mismatch".to_owned());
    for reply in [
        r#"{"data":{"companyId":"co1","id":"fa1","status":"draft","version":2,"journalId":"jrn1"},"context":{}}"#,
        r#"{"data":{"companyId":"co1","id":"fa1","status":"in_service","version":2,"journalId":""},"context":{}}"#,
        r#"{"data":{"companyId":"co1","id":"fa1","status":"in_service","version":9,"journalId":"jrn1"},"context":{}}"#,
        r#"{"data":{"id":"other","status":"in_service","version":2,"journalId":"jrn1"},"context":{}}"#,
    ] {
        let port = cmd_http(CmdRec::new(201, reply));
        assert_eq!(
            run(port.recognize_financial("fa1", &fin_recognize_req()))
                .expect_err("recognize receipt mismatch"),
            mismatch.clone()
        );
    }
}

#[test]
fn http_depreciate_financial_posts_real_command() {
    let mut dimensions = BTreeMap::new();
    dimensions.insert("dept".to_owned(), "ops".to_owned());
    let mut request = fin_depreciate_req();
    request.dimensions = dimensions;
    let rec = CmdRec::new(
        200,
        r#"{"data":{"companyId":"co1","id":"fa1","status":"posted","version":2,"journalId":"jrn-dep-1","amount":"31.07"},"context":{}}"#,
    );
    let port = cmd_http(rec.clone());
    let outcome =
        run(port.depreciate_financial("fa1", &request)).expect("depreciate outcome");
    assert_eq!(outcome.id, "fa1");
    assert_eq!(outcome.status, "posted");
    assert_eq!(outcome.version, 2);
    assert_eq!(outcome.journal_id, "jrn-dep-1");
    assert_eq!(outcome.amount, "31.07");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/assets/fa1/depreciate"
    );
    let body: serde_json::Value =
        serde_json::from_str(&calls[0].3).expect("depreciate body must be json");
    assert_eq!(body["expectedVersion"], 1);
    assert_eq!(body["periodId"], "per1");
    assert_eq!(body["entryDate"], "2026-02-15");
    assert_eq!(body["dimensions"]["dept"], "ops");
    let key = ok_key();
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(key.as_str())
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_depreciate_financial_residual_validation_and_receipts() {
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.depreciate_financial("", &fin_depreciate_req()))
            .expect_err("depreciate id"),
        AssetsError::Invalid("financial asset id is required".to_owned())
    );
    let mut bad = fin_depreciate_req();
    bad.expected_version = 0;
    assert_eq!(
        run(port.depreciate_financial("fa1", &bad)).expect_err("depreciate version"),
        AssetsError::Invalid("Refresh to load the current asset version.".to_owned())
    );
    let mut bad = fin_depreciate_req();
    bad.period_id = String::new();
    assert_eq!(
        run(port.depreciate_financial("fa1", &bad)).expect_err("depreciate period"),
        AssetsError::Invalid("Choose an open period.".to_owned())
    );
    let mut bad = fin_depreciate_req();
    bad.entry_date = "2026-02-30".to_owned();
    assert_eq!(
        run(port.depreciate_financial("fa1", &bad)).expect_err("depreciate entry date"),
        AssetsError::Invalid("Enter a valid entry date.".to_owned())
    );
    let mut bad = fin_depreciate_req();
    bad.dimensions.insert("k".repeat(81), "ops".to_owned());
    assert_eq!(
        run(port.depreciate_financial("fa1", &bad)).expect_err("depreciate dimension key"),
        AssetsError::Invalid("Dimension values are too long.".to_owned())
    );
    let mut bad = fin_depreciate_req();
    bad.dimensions.insert("dept".to_owned(), "v".repeat(161));
    assert_eq!(
        run(port.depreciate_financial("fa1", &bad)).expect_err("depreciate dimension value"),
        AssetsError::Invalid("Dimension values are too long.".to_owned())
    );
    let mut bad = fin_depreciate_req();
    bad.idempotency_key = "x".to_owned();
    assert_eq!(
        run(port.depreciate_financial("fa1", &bad)).expect_err("depreciate key"),
        AssetsError::Invalid("Use a valid command key for this action.".to_owned())
    );
    assert!(rec.calls().is_empty());
    let mismatch =
        AssetsError::Unavailable("financial asset command receipt mismatch".to_owned());
    for reply in [
        r#"{"data":{"companyId":"co1","id":"fa1","status":"in_service","version":2,"journalId":"jrn1","amount":"31.07"},"context":{}}"#,
        r#"{"data":{"companyId":"co1","id":"fa1","status":"posted","version":2,"journalId":"","amount":"31.07"},"context":{}}"#,
        r#"{"data":{"companyId":"co1","id":"fa1","status":"posted","version":2,"journalId":"jrn1","amount":"0.00"},"context":{}}"#,
        r#"{"data":{"companyId":"co1","id":"fa1","status":"posted","version":2,"journalId":"jrn1","amount":"abc"},"context":{}}"#,
        r#"{"data":{"companyId":"co1","id":"fa1","status":"posted","version":9,"journalId":"jrn1","amount":"31.07"},"context":{}}"#,
        r#"{"data":{"companyId":"co1","id":"other","status":"posted","version":2,"journalId":"jrn1","amount":"31.07"},"context":{}}"#,
        r#"{"data":{"companyId":"co2","id":"fa1","status":"posted","version":2,"journalId":"jrn1","amount":"31.07"},"context":{}}"#,
        r#"{"data":{"id":"fa1","status":"posted","version":2,"journalId":"jrn1","amount":"31.07"},"context":{}}"#,
    ] {
        let port = cmd_http(CmdRec::new(200, reply));
        assert_eq!(
            run(port.depreciate_financial("fa1", &fin_depreciate_req()))
                .expect_err("depreciate receipt mismatch"),
            mismatch.clone()
        );
    }
    let port = cmd_http(CmdRec::new(
        200,
        r#"{"data":{"companyId":"co1","id":"fa1","status":"posted","version":2,"journalId":"jrn1"},"context":{}}"#,
    ));
    assert_eq!(
        run(port.depreciate_financial("fa1", &fin_depreciate_req()))
            .expect_err("depreciate missing amount"),
        AssetsError::Unavailable("malformed financial asset command row".to_owned())
    );
}

#[test]
fn http_financial_prepare_disposal_residual_validation_and_receipts() {
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.prepare_financial_disposal("", &fin_prepare_req())).expect_err("prepare id"),
        AssetsError::Invalid("financial asset id is required".to_owned())
    );
    let mut bad = fin_prepare_req();
    bad.expected_version = 0;
    assert_eq!(
        run(port.prepare_financial_disposal("fa1", &bad)).expect_err("prepare version"),
        AssetsError::Invalid("Refresh to load the current asset version.".to_owned())
    );
    let mut bad = fin_prepare_req();
    bad.period_id = String::new();
    assert_eq!(
        run(port.prepare_financial_disposal("fa1", &bad)).expect_err("prepare period"),
        AssetsError::Invalid("Choose an open period.".to_owned())
    );
    let mut bad = fin_prepare_req();
    bad.entry_date = "2026-02-30".to_owned();
    assert_eq!(
        run(port.prepare_financial_disposal("fa1", &bad)).expect_err("prepare entry date"),
        AssetsError::Invalid("Enter a valid entry date.".to_owned())
    );
    let mut bad = fin_prepare_req();
    bad.proceeds = "abc".to_owned();
    assert_eq!(
        run(port.prepare_financial_disposal("fa1", &bad)).expect_err("prepare money"),
        AssetsError::Invalid("Enter decimal money amounts.".to_owned())
    );
    let mut bad = fin_prepare_req();
    bad.proceeds = "-1".to_owned();
    assert_eq!(
        run(port.prepare_financial_disposal("fa1", &bad)).expect_err("prepare negative proceeds"),
        AssetsError::Invalid("Enter disposal proceeds of zero or more.".to_owned())
    );
    let mut bad = fin_prepare_req();
    bad.proceeds = "1.001".to_owned();
    bad.proceeds_account_id = Some("acc1".to_owned());
    assert_eq!(
        run(port.prepare_financial_disposal("fa1", &bad)).expect_err("prepare scale"),
        AssetsError::Invalid("Enter proceeds with at most two decimal places.".to_owned())
    );
    let mut bad = fin_prepare_req();
    bad.proceeds_account_id = Some(String::new());
    assert_eq!(
        run(port.prepare_financial_disposal("fa1", &bad))
            .expect_err("prepare blank proceeds account"),
        AssetsError::Invalid("Choose a valid account.".to_owned())
    );
    let mut bad = fin_prepare_req();
    bad.gain_account_id = String::new();
    assert_eq!(
        run(port.prepare_financial_disposal("fa1", &bad)).expect_err("prepare gain"),
        AssetsError::Invalid("Choose a gain account.".to_owned())
    );
    let mut bad = fin_prepare_req();
    bad.loss_account_id = String::new();
    assert_eq!(
        run(port.prepare_financial_disposal("fa1", &bad)).expect_err("prepare loss"),
        AssetsError::Invalid("Choose a loss account.".to_owned())
    );
    let mut bad = fin_prepare_req();
    bad.evidence_ref = "no".to_owned();
    assert_eq!(
        run(port.prepare_financial_disposal("fa1", &bad)).expect_err("prepare evidence"),
        AssetsError::Invalid("Enter a reason between 3 and 2000 characters.".to_owned())
    );
    let mut bad = fin_prepare_req();
    bad.idempotency_key = "x".to_owned();
    assert_eq!(
        run(port.prepare_financial_disposal("fa1", &bad)).expect_err("prepare key"),
        AssetsError::Invalid("Use a valid command key for this action.".to_owned())
    );
    assert!(rec.calls().is_empty());
    let mismatch = AssetsError::Unavailable("financial asset command receipt mismatch".to_owned());
    for reply in [
        r#"{"data":{"companyId":"co1","id":"asset-disposal-other","assetId":"fa1","status":"draft","version":1},"context":{}}"#,
        r#"{"data":{"companyId":"co1","id":"asset-disposal-assets-test-key-0001","assetId":"other","status":"draft","version":1},"context":{}}"#,
        r#"{"data":{"companyId":"co1","id":"asset-disposal-assets-test-key-0001","assetId":"fa1","status":"posted","version":1},"context":{}}"#,
        r#"{"data":{"companyId":"co1","id":"asset-disposal-assets-test-key-0001","assetId":"fa1","status":"draft","version":2},"context":{}}"#,
    ] {
        let port = cmd_http(CmdRec::new(201, reply));
        assert_eq!(
            run(port.prepare_financial_disposal("fa1", &fin_prepare_req()))
                .expect_err("prepare receipt mismatch"),
            mismatch.clone()
        );
    }
}

#[test]
fn http_financial_decide_disposal_residual_validation_and_receipts() {
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    assert_eq!(
        run(port.decide_financial_disposal("", true, &fin_decide_req())).expect_err("decide id"),
        AssetsError::Invalid("disposal id is required".to_owned())
    );
    let mut bad = fin_decide_req();
    bad.asset_id = String::new();
    assert_eq!(
        run(port.decide_financial_disposal("d1", true, &bad)).expect_err("decide blank asset"),
        AssetsError::Invalid("Refresh to load the current disposal.".to_owned())
    );
    let mut bad = fin_decide_req();
    bad.asset_version = 0;
    assert_eq!(
        run(port.decide_financial_disposal("d1", true, &bad)).expect_err("decide asset version"),
        AssetsError::Invalid("Refresh to load the current disposal.".to_owned())
    );
    let mut bad = fin_decide_req();
    bad.expected_version = 0;
    assert_eq!(
        run(port.decide_financial_disposal("d1", true, &bad)).expect_err("decide version"),
        AssetsError::Invalid("Refresh to load the current asset version.".to_owned())
    );
    let mut bad = fin_decide_req();
    bad.reason = "no".to_owned();
    assert_eq!(
        run(port.decide_financial_disposal("d1", false, &bad)).expect_err("decide reason"),
        AssetsError::Invalid("Enter a reason between 3 and 2000 characters.".to_owned())
    );
    let mut bad = fin_decide_req();
    bad.idempotency_key = "x".to_owned();
    assert_eq!(
        run(port.decide_financial_disposal("d1", true, &bad)).expect_err("decide key"),
        AssetsError::Invalid("Use a valid command key for this action.".to_owned())
    );
    assert!(rec.calls().is_empty());
    let malformed = AssetsError::Unavailable("malformed financial asset command row".to_owned());
    for (post, reply) in [
        (
            true,
            r#"{"data":{"companyId":"co1","id":"d1","assetId":"fa1","status":"posted","version":2,"journalId":null,"assetVersion":3,"secondaryJournalIds":[]},"context":{}}"#,
        ),
        (
            false,
            r#"{"data":{"companyId":"co1","id":"d1","assetId":"fa1","status":"cancelled","version":2,"journalId":"jrn1","assetVersion":2,"secondaryJournalIds":[]},"context":{}}"#,
        ),
        (
            true,
            r#"{"data":{"companyId":"co1","id":"d1","assetId":"fa1","status":"posted","version":2,"journalId":"","assetVersion":3,"secondaryJournalIds":[]},"context":{}}"#,
        ),
        (
            true,
            r#"{"data":{"companyId":"co1","id":"d1","assetId":"fa1","status":"posted","version":2,"journalId":"jrn9","assetVersion":3},"context":{}}"#,
        ),
        (
            true,
            r#"{"data":{"companyId":"co1","id":"d1","assetId":"fa1","status":"posted","version":2,"journalId":"jrn9","assetVersion":3,"secondaryJournalIds":[""]},"context":{}}"#,
        ),
    ] {
        let port = cmd_http(CmdRec::new(201, reply));
        assert_eq!(
            run(port.decide_financial_disposal("d1", post, &fin_decide_req()))
                .expect_err("decide malformed receipt"),
            malformed.clone()
        );
    }
    let mismatch = AssetsError::Unavailable("financial asset command receipt mismatch".to_owned());
    let port = cmd_http(CmdRec::new(
        201,
        r#"{"data":{"companyId":"co1","id":"d1","assetId":"fa1","status":"cancelled","version":2,"journalId":"jrn9","assetVersion":3,"secondaryJournalIds":[]},"context":{}}"#,
    ));
    assert_eq!(
        run(port.decide_financial_disposal("d1", true, &fin_decide_req()))
            .expect_err("decide status mismatch"),
        mismatch.clone()
    );
    let port = cmd_http(CmdRec::new(
        201,
        r#"{"data":{"companyId":"co1","id":"d1","assetId":"fa1","status":"posted","version":2,"journalId":"jrn9","assetVersion":9,"secondaryJournalIds":[]},"context":{}}"#,
    ));
    assert_eq!(
        run(port.decide_financial_disposal("d1", true, &fin_decide_req()))
            .expect_err("decide asset version mismatch"),
        mismatch
    );
}

#[test]
fn http_financial_chart_residual_validation_and_receipts() {
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    let mut bad = chart_req();
    bad.name = String::new();
    assert_eq!(
        run(port.create_financial_chart(&bad)).expect_err("chart blank name"),
        AssetsError::Invalid("Enter a chart name between 1 and 160 characters.".to_owned())
    );
    let mut bad = chart_req();
    bad.name = "c".repeat(161);
    assert_eq!(
        run(port.create_financial_chart(&bad)).expect_err("chart long name"),
        AssetsError::Invalid("Enter a chart name between 1 and 160 characters.".to_owned())
    );
    let mut bad = chart_req();
    bad.accounting_basis = "b".repeat(41);
    assert_eq!(
        run(port.create_financial_chart(&bad)).expect_err("chart basis"),
        AssetsError::Invalid("Enter an accounting basis of at most 40 characters.".to_owned())
    );
    let mut bad = chart_req();
    bad.idempotency_key = "x".to_owned();
    assert_eq!(
        run(port.create_financial_chart(&bad)).expect_err("chart key"),
        AssetsError::Invalid("Use a valid command key for this action.".to_owned())
    );
    assert!(rec.calls().is_empty());
    let mismatch = AssetsError::Unavailable("financial asset command receipt mismatch".to_owned());
    for reply in [
        r#"{"data":{"id":"chart-assets-test-key-0001","name":"Thai GAAP","baseCurrency":"THB","accountingBasis":"IFRS","companyId":"other","version":1},"context":{}}"#,
        r#"{"data":{"id":"chart-assets-test-key-0001","name":"Thai GAAP","baseCurrency":"THB","accountingBasis":"IFRS","companyId":"co1","version":2},"context":{}}"#,
        r#"{"data":{"id":"chart-assets-test-key-0001","name":"Thai GAAP","baseCurrency":"USD","accountingBasis":"IFRS","companyId":"co1","version":1},"context":{}}"#,
        r#"{"data":{"id":"chart-other","name":"Thai GAAP","baseCurrency":"THB","accountingBasis":"IFRS","companyId":"co1","version":1},"context":{}}"#,
    ] {
        let port = cmd_http(CmdRec::new(201, reply));
        assert_eq!(
            run(port.create_financial_chart(&chart_req())).expect_err("chart receipt mismatch"),
            mismatch.clone()
        );
    }
}

#[test]
fn http_financial_account_residual_validation_and_receipts() {
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    let mut bad = account_req();
    bad.chart_id = String::new();
    assert_eq!(
        run(port.create_financial_account(&bad)).expect_err("account chart"),
        AssetsError::Invalid("Choose a chart.".to_owned())
    );
    let mut bad = account_req();
    bad.code = String::new();
    assert_eq!(
        run(port.create_financial_account(&bad)).expect_err("account blank code"),
        AssetsError::Invalid("Enter an account code between 1 and 40 characters.".to_owned())
    );
    let mut bad = account_req();
    bad.code = "c".repeat(41);
    assert_eq!(
        run(port.create_financial_account(&bad)).expect_err("account long code"),
        AssetsError::Invalid("Enter an account code between 1 and 40 characters.".to_owned())
    );
    let mut bad = account_req();
    bad.name = String::new();
    assert_eq!(
        run(port.create_financial_account(&bad)).expect_err("account blank name"),
        AssetsError::Invalid("Enter an account name between 1 and 160 characters.".to_owned())
    );
    let mut bad = account_req();
    bad.name = "n".repeat(161);
    assert_eq!(
        run(port.create_financial_account(&bad)).expect_err("account long name"),
        AssetsError::Invalid("Enter an account name between 1 and 160 characters.".to_owned())
    );
    let mut bad = account_req();
    bad.currency = Some("TH".to_owned());
    assert_eq!(
        run(port.create_financial_account(&bad)).expect_err("account currency"),
        AssetsError::Invalid("Enter a three-letter currency code.".to_owned())
    );
    let mut bad = account_req();
    bad.control_kind = "bogus".to_owned();
    assert_eq!(
        run(port.create_financial_account(&bad)).expect_err("account control"),
        AssetsError::Invalid("Choose a control role.".to_owned())
    );
    let mut bad = account_req();
    bad.idempotency_key = "x".to_owned();
    assert_eq!(
        run(port.create_financial_account(&bad)).expect_err("account key"),
        AssetsError::Invalid("Use a valid command key for this action.".to_owned())
    );
    assert!(rec.calls().is_empty());
    let mismatch = AssetsError::Unavailable("financial asset command receipt mismatch".to_owned());
    let port = cmd_http(CmdRec::new(
        201,
        r#"{"data":{"id":"acct-assets-test-key-0001","chartId":"ch1","code":"1010","name":"Equipment","category":"asset","currency":"THB","isControl":false,"controlKind":"bank","companyId":"co1","version":1},"context":{}}"#,
    ));
    let mut bank = account_req();
    bank.control_kind = "bank".to_owned();
    assert_eq!(
        run(port.create_financial_account(&bank)).expect_err("account control flag mismatch"),
        mismatch.clone()
    );
    let port = cmd_http(CmdRec::new(
        201,
        r#"{"data":{"id":"acct-assets-test-key-0001","chartId":"ch1","code":"1010","name":"Equipment","category":"asset","currency":"THB","isControl":false,"controlKind":"none","companyId":"other","version":1},"context":{}}"#,
    ));
    assert_eq!(
        run(port.create_financial_account(&account_req())).expect_err("account company mismatch"),
        mismatch
    );
}

#[test]
fn http_financial_period_residual_validation_and_receipts() {
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    let name_msg = "Enter a period name between 1 and 100 characters.".to_owned();
    let mut bad = period_req();
    bad.name = String::new();
    assert_eq!(
        run(port.create_financial_period(&bad)).expect_err("period blank name"),
        AssetsError::Invalid(name_msg.clone())
    );
    let mut bad = period_req();
    bad.name = "p".repeat(101);
    assert_eq!(
        run(port.create_financial_period(&bad)).expect_err("period long name"),
        AssetsError::Invalid(name_msg)
    );
    let mut bad = period_req();
    bad.start_date = "2026-02-30".to_owned();
    assert_eq!(
        run(port.create_financial_period(&bad)).expect_err("period start date"),
        AssetsError::Invalid("Enter valid period dates.".to_owned())
    );
    let mut bad = period_req();
    bad.end_date = "bad".to_owned();
    assert_eq!(
        run(port.create_financial_period(&bad)).expect_err("period end date"),
        AssetsError::Invalid("Enter valid period dates.".to_owned())
    );
    let mut bad = period_req();
    bad.idempotency_key = "x".to_owned();
    assert_eq!(
        run(port.create_financial_period(&bad)).expect_err("period key"),
        AssetsError::Invalid("Use a valid command key for this action.".to_owned())
    );
    assert!(rec.calls().is_empty());
    let mismatch = AssetsError::Unavailable("financial asset command receipt mismatch".to_owned());
    for reply in [
        r#"{"data":{"id":"period-assets-test-key-0001","name":"2026-02","startDate":"2026-02-01","endDate":"2026-02-28","state":"closed","companyId":"co1","version":0},"context":{}}"#,
        r#"{"data":{"id":"period-assets-test-key-0001","name":"2026-02","startDate":"2026-02-01","endDate":"2026-02-28","state":"open","companyId":"co1","version":1},"context":{}}"#,
        r#"{"data":{"id":"period-assets-test-key-0001","name":"2026-02","startDate":"2026-02-01","endDate":"2026-02-28","state":"open","companyId":"other","version":0},"context":{}}"#,
    ] {
        let port = cmd_http(CmdRec::new(201, reply));
        assert_eq!(
            run(port.create_financial_period(&period_req())).expect_err("period receipt mismatch"),
            mismatch.clone()
        );
    }
}

#[test]
fn http_financial_rate_residual_validation_and_receipts() {
    let rec = CmdRec::new(200, "{}");
    let port = cmd_http(rec.clone());
    let currency_msg = "Enter a non-USD three-letter currency code.".to_owned();
    let mut bad = rate_req();
    bad.currency = "EU1".to_owned();
    assert_eq!(
        run(port.confirm_financial_rate(&bad)).expect_err("rate digit currency"),
        AssetsError::Invalid(currency_msg.clone())
    );
    let mut bad = rate_req();
    bad.currency = "EURO".to_owned();
    assert_eq!(
        run(port.confirm_financial_rate(&bad)).expect_err("rate long currency"),
        AssetsError::Invalid(currency_msg)
    );
    let mut bad = rate_req();
    bad.effective_date = "2026-02-30".to_owned();
    assert_eq!(
        run(port.confirm_financial_rate(&bad)).expect_err("rate date"),
        AssetsError::Invalid("Enter a valid effective date.".to_owned())
    );
    let mut bad = rate_req();
    bad.note = "n".repeat(501);
    assert_eq!(
        run(port.confirm_financial_rate(&bad)).expect_err("rate note"),
        AssetsError::Invalid("Enter a note of at most 500 characters.".to_owned())
    );
    let mut bad = rate_req();
    bad.idempotency_key = "x".to_owned();
    assert_eq!(
        run(port.confirm_financial_rate(&bad)).expect_err("rate key"),
        AssetsError::Invalid("Use a valid command key for this action.".to_owned())
    );
    assert!(rec.calls().is_empty());
    let mismatch = AssetsError::Unavailable("financial asset command receipt mismatch".to_owned());
    for reply in [
        r#"{"data":{"companyId":"co1","id":"fx-1","currency":"USD","effectiveDate":"2026-01-01","currencyPerUsd":"0.92","confirmedAt":1735689600},"context":{}}"#,
        r#"{"data":{"companyId":"co1","id":"fx-1","currency":"EUR","effectiveDate":"2026-01-01","currencyPerUsd":"0.95","confirmedAt":1735689600},"context":{}}"#,
        r#"{"data":{"id":"","currency":"EUR","effectiveDate":"2026-01-01","currencyPerUsd":"0.92","confirmedAt":1735689600},"context":{}}"#,
        r#"{"data":{"companyId":"co1","id":"fx-1","currency":"EUR","effectiveDate":"2026-01-02","currencyPerUsd":"0.92","confirmedAt":1735689600},"context":{}}"#,
    ] {
        let port = cmd_http(CmdRec::new(201, reply));
        assert_eq!(
            run(port.confirm_financial_rate(&rate_req())).expect_err("rate receipt mismatch"),
            mismatch.clone()
        );
    }
}

#[test]
fn custody_row_and_plan_row_render_real_fields() {
    let mock = Mock::sample();
    let named_row = custody_row(&mock.assets[0]);
    assert_eq!(named_row.id, "ast1");
    assert_eq!(named_row.title, "AST-1 · Pump");
    assert_eq!(
        named_row.sub,
        "Custodian named · Nok · Bangkok bay 1 · in_service"
    );
    assert_eq!(named_row.amount, "");
    let bare_row = custody_row(&mock.assets[1]);
    assert_eq!(bare_row.id, "ast2");
    assert_eq!(bare_row.title, "AST-2 · Drill");
    assert_eq!(bare_row.sub, "No custodian named · registered");
    assert_eq!(bare_row.amount, "");
    let plan = plan_view("draft", "u9", true, true, true).plan;
    let row = plan_row(&plan);
    assert_eq!(row.id, "plan1");
    assert_eq!(row.title, "AST-1 · Weekly inspection");
    assert_eq!(
        row.sub,
        "Preventive · every 7 days · Asia/Bangkok · high · draft"
    );
    assert_eq!(row.amount, "");
}

#[test]
fn action_labels_and_after_status_cover_every_action() {
    assert_eq!(work_action_label("schedule"), "Schedule work");
    assert_eq!(work_action_label("start"), "Start work");
    assert_eq!(work_action_label("block"), "Block work");
    assert_eq!(work_action_label("resume"), "Resume work");
    assert_eq!(work_action_label("issue-part"), "Issue spare parts");
    assert_eq!(work_action_label("complete"), "Complete work");
    assert_eq!(work_action_label("cancel"), "Cancel work");
    assert_eq!(work_action_label("bogus"), "Record action");
    assert_eq!(work_after_status("schedule"), "scheduled");
    assert_eq!(work_after_status("start"), "in_progress");
    assert_eq!(work_after_status("block"), "blocked");
    assert_eq!(work_after_status("resume"), "in_progress");
    assert_eq!(work_after_status("issue-part"), "in_progress");
    assert_eq!(work_after_status("complete"), "completed");
    assert_eq!(work_after_status("cancel"), "cancelled");
    assert_eq!(work_after_status("bogus"), "");
    assert_eq!(plan_action_label("activate"), "Review and activate");
    assert_eq!(plan_action_label("generate"), "Generate due work");
    assert_eq!(plan_action_label("pause"), "Pause for revision");
    assert_eq!(plan_action_label("cancel"), "Cancel future occurrences");
    assert_eq!(plan_action_label("bogus"), "Record action");
    assert_eq!(plan_after_status("activate"), "active");
    assert_eq!(plan_after_status("generate"), "active");
    assert_eq!(plan_after_status("pause"), "paused");
    assert_eq!(plan_after_status("cancel"), "cancelled");
    assert_eq!(plan_after_status("bogus"), "");
    assert_eq!(financial_action_label("edit"), "Edit draft");
    assert_eq!(financial_action_label("cancel"), "Cancel draft");
    assert_eq!(financial_action_label("recognize"), "Recognise acquisition");
    assert_eq!(
        financial_action_label("prepare-disposal"),
        "Prepare disposal"
    );
    assert_eq!(financial_action_label("bogus"), "Prepare disposal");
    assert_eq!(financial_decision_label(true), "Post disposal");
    assert_eq!(financial_decision_label(false), "Cancel disposal");
    let option = WorkAssetOption {
        id: "ast1".to_owned(),
        code: "AST-1".to_owned(),
        name: "Pump".to_owned(),
        version: 4,
        condition: String::new(),
        lifecycle_status: String::new(),
    };
    assert_eq!(work_asset_label(&option), "AST-1 · Pump");
    let codeless = WorkAssetOption {
        id: "ast2".to_owned(),
        code: "AST-2".to_owned(),
        name: String::new(),
        version: 1,
        condition: String::new(),
        lifecycle_status: String::new(),
    };
    assert_eq!(work_asset_label(&codeless), "AST-2");
    let blank = WorkAssetOption {
        id: "ast3".to_owned(),
        code: String::new(),
        name: String::new(),
        version: 1,
        condition: String::new(),
        lifecycle_status: String::new(),
    };
    assert_eq!(work_asset_label(&blank), "");
}

#[test]
fn work_is_owner_requires_matching_actor() {
    assert!(work_is_owner(&work_view("open", "u1", true, false, true)));
    assert!(!work_is_owner(&work_view("open", "u9", true, false, true)));
    assert!(!work_is_owner(&work_view("open", "", true, false, true)));
    assert!(!work_is_owner(&work_view("open", " ", true, false, true)));
}

fn many_assets(count: usize) -> Vec<Asset> {
    (0..count)
        .map(|i| Asset {
            id: format!("ast-{i}"),
            code: format!("AST-{i}"),
            name: format!("Asset {i}"),
            category: "machinery".to_owned(),
            cost_minor: 100,
            currency: "THB".to_owned(),
            condition: "good".to_owned(),
            state: "in_service".to_owned(),
            placement: String::new(),
            custodian: if i % 2 == 0 {
                "Nok".to_owned()
            } else {
                String::new()
            },
        })
        .collect()
}

fn many_work(count: usize) -> Vec<Work> {
    (0..count)
        .map(|i| Work {
            id: format!("w-{i}"),
            title: format!("Work {i}"),
            asset_code: format!("AST-{i}"),
            asset_name: format!("Asset {i}"),
            priority: "normal".to_owned(),
            state: "open".to_owned(),
            owner: "Sam".to_owned(),
            scheduled_at: None,
        })
        .collect()
}

fn many_plans(count: usize) -> Vec<Plan> {
    (0..count)
        .map(|i| Plan {
            id: format!("p-{i}"),
            title: format!("Plan {i}"),
            asset_id: format!("ast-{i}"),
            asset_code: format!("AST-{i}"),
            asset_name: format!("Asset {i}"),
            priority: "normal".to_owned(),
            owner: "Sam".to_owned(),
            owner_id: "u2".to_owned(),
            interval_days: 7,
            time_zone: "Asia/Bangkok".to_owned(),
            first_due_local: "2026-01-05T09:00".to_owned(),
            next_due_local: "2026-01-05T09:00".to_owned(),
            next_due_at: 1_767_229_200_000,
            lead_days: 7,
            state: "draft".to_owned(),
            version: 1,
            created_by: "u9".to_owned(),
            edited_by: "u9".to_owned(),
            owner_eligible: false,
        })
        .collect()
}

fn paged_mock() -> Mock {
    let mut mock = Mock::sample();
    mock.assets = many_assets(30);
    mock.work = many_work(30);
    mock.plans = many_plans(30);
    mock
}

#[test]
fn asset_second_page_loads_populated_slice() {
    let mock = paged_mock();
    let first = run(mock.list_assets_page(0)).expect("first asset page");
    assert_eq!(first.items.len(), LIST_PAGE_SIZE);
    assert_eq!(first.items[0].id, "ast-0");
    assert_eq!(first.items[LIST_PAGE_SIZE - 1].id, "ast-24");
    let second = run(mock.list_assets_page(LIST_PAGE_SIZE)).expect("second asset page");
    assert_eq!(second.items.len(), 5);
    assert_eq!(second.items[0].id, "ast-25");
    assert_eq!(second.items[4].id, "ast-29");
    let page = AssetPage {
        items: many_assets(30),
    };
    let rows = asset_page_rows(&page, Custody::All, LIST_PAGE_SIZE);
    assert_eq!(rows.len(), LIST_PAGE_SIZE);
    assert_eq!(rows[LIST_PAGE_SIZE - 1].id, "ast-24");
    assert!(has_next_page(30, LIST_PAGE_SIZE));
    let shown = next_shown(30, LIST_PAGE_SIZE);
    assert_eq!(shown, 30);
    let rows = asset_page_rows(&page, Custody::All, shown);
    assert_eq!(rows.len(), 30);
    assert_eq!(rows[29].id, "ast-29");
    assert_eq!(rows[29].title, "AST-29 · Asset 29");
    assert!(!has_next_page(30, shown));
    let named_rows = asset_page_rows(&page, Custody::Named, LIST_PAGE_SIZE);
    assert_eq!(named_rows.len(), 15);
}

#[test]
fn work_and_plan_second_pages_load_populated_slices() {
    let mock = paged_mock();
    let second_work = run(mock.list_work_page(LIST_PAGE_SIZE)).expect("second work page");
    assert_eq!(second_work.items.len(), 5);
    assert_eq!(second_work.items[0].id, "w-25");
    assert_eq!(second_work.items[4].id, "w-29");
    let second_plan = run(mock.list_plans_page(LIST_PAGE_SIZE)).expect("second plan page");
    assert_eq!(second_plan.items.len(), 5);
    assert_eq!(second_plan.items[0].id, "p-25");
    assert_eq!(second_plan.items[4].id, "p-29");
    let work_page = WorkPage {
        items: many_work(30),
    };
    let work_rows = work_page_rows(&work_page, LIST_PAGE_SIZE);
    assert_eq!(work_rows.len(), LIST_PAGE_SIZE);
    assert_eq!(work_rows[LIST_PAGE_SIZE - 1].id, "w-24");
    let work_rows = work_page_rows(&work_page, next_shown(30, LIST_PAGE_SIZE));
    assert_eq!(work_rows.len(), 30);
    assert_eq!(work_rows[29].title, "Work 29");
    let plan_page = PlanPage {
        items: many_plans(30),
    };
    let plan_rows = plan_page_rows(&plan_page, LIST_PAGE_SIZE);
    assert_eq!(plan_rows.len(), LIST_PAGE_SIZE);
    assert_eq!(plan_rows[LIST_PAGE_SIZE - 1].id, "p-24");
    let plan_rows = plan_page_rows(&plan_page, next_shown(30, LIST_PAGE_SIZE));
    assert_eq!(plan_rows.len(), 30);
    assert_eq!(plan_rows[29].title, "AST-29 · Plan 29");
}

#[test]
fn second_page_past_end_is_empty_and_stops() {
    let mock = paged_mock();
    assert_eq!(page_items(&many_assets(30), 25).len(), 5);
    assert!(page_items(&many_assets(30), 30).is_empty());
    assert!(page_items(&many_assets(30), 999).is_empty());
    assert!(
        run(mock.list_assets_page(30))
            .expect("asset end page")
            .items
            .is_empty()
    );
    assert!(
        run(mock.list_work_page(30))
            .expect("work end page")
            .items
            .is_empty()
    );
    assert!(
        run(mock.list_plans_page(31))
            .expect("plan end page")
            .items
            .is_empty()
    );
    assert!(!has_next_page(30, 30));
    assert!(!has_next_page(0, LIST_PAGE_SIZE));
    assert_eq!(next_shown(30, 30), 30);
    assert_eq!(next_shown(0, LIST_PAGE_SIZE), 0);
    assert_eq!(shown_count(10, 999), 10);
    assert_eq!(shown_count(30, 0), LIST_PAGE_SIZE);
    assert_eq!(shown_count(0, LIST_PAGE_SIZE), 0);
    let empty = AssetPage { items: Vec::new() };
    assert!(asset_page_rows(&empty, Custody::All, LIST_PAGE_SIZE).is_empty());
}

#[test]
fn second_page_denied_surfaces_forbidden() {
    let mut mock = paged_mock();
    mock.fail = Some(AssetsError::Forbidden);
    assert_eq!(
        run(mock.list_assets_page(LIST_PAGE_SIZE)).expect_err("asset page denied"),
        AssetsError::Forbidden
    );
    assert_eq!(
        run(mock.list_work_page(LIST_PAGE_SIZE)).expect_err("work page denied"),
        AssetsError::Forbidden
    );
    assert_eq!(
        run(mock.list_plans_page(LIST_PAGE_SIZE)).expect_err("plan page denied"),
        AssetsError::Forbidden
    );
    let rec = Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access."}}"#,
    );
    let port = http(rec.clone());
    assert_eq!(
        run(port.list_assets_page(LIST_PAGE_SIZE)).expect_err("http asset page denied"),
        AssetsError::Forbidden
    );
    let calls = rec.calls();
    assert!(calls[0].1.ends_with("/assets"));
    assert!(!calls[0].1.contains("page"));
    assert!(!calls[0].1.contains("offset"));
}

#[test]
fn parsed_financial_detail_links_to_register_and_restores_selected_pick() {
    let body = FIN_DETAIL.replace(
        "\"id\":\"ast1\",\"code\":\"AST-1\"",
        "\"id\":\"ast:1.2\",\"code\":\"AST-1\"",
    );
    let port = http(Rec::new(200, &body));
    let view = run(port.get_financial_detail("fa1"))
        .expect("detail read")
        .expect("some detail");
    let rows = linked_register_rows("acme", &view.physical_links);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, "ast:1.2");
    assert_eq!(
        rows[0].amount,
        "/holdings/acme/services/assets/register/ast%3A1%2E2"
    );
    let picked = Some("fa1".to_owned());
    let current = Ok(Some(view));
    assert_eq!(
        selected_financial_detail(&picked, Some(&current))
            .map(|restored| restored.detail.id.as_str()),
        Some("fa1")
    );
    let foreign = Some("fa-other".to_owned());
    assert!(selected_financial_detail(&foreign, Some(&current)).is_none());
    let denied = Err(AssetsError::Forbidden);
    assert!(selected_financial_detail(&picked, Some(&denied)).is_none());
    let down = Err(AssetsError::Unavailable("down".to_owned()));
    assert!(selected_financial_detail(&picked, Some(&down)).is_none());
}

#[test]
fn parsed_financial_page_and_detail_trust_register_prompt_only_on_matching_context() {
    let key = fin_ctx_key();
    let page_body = FIN_PAGE
        .replace("\"contextKey\":null", &format!("\"contextKey\":\"{key}\""))
        .replace(
            "\"canRegisterPhysical\":false",
            "\"canRegisterPhysical\":true",
        );
    let port = http(Rec::new(200, &page_body));
    let page = run(port.list_financial()).expect("financial page");
    assert!(page.available);
    assert!(page.can_read_physical_register);
    assert!(page.can_register_physical);
    assert_eq!(page.context_key.as_deref(), Some(key.as_str()));
    assert_eq!(
        register_href("acme", None),
        Some("/holdings/acme/services/assets/register".to_owned())
    );
    let detail_body = FIN_DETAIL
        .replace("\"contextKey\":null", &format!("\"contextKey\":\"{key}\""))
        .replace(
            "\"canRegisterPhysical\":false",
            "\"canRegisterPhysical\":true",
        )
        .replace(
            "\"assetNumber\":\"FA-1\",\"name\":\"Pump\",\"status\":\"draft\"",
            "\"assetNumber\":\"FA-1\",\"name\":\"Pump\",\"status\":\"in_service\"",
        )
        .replace(
            "\"physicalLinks\":[{\"id\":\"ast1\",\"code\":\"AST-1\",\"name\":\"Pump\",\"status\":\"in_service\",\"version\":4}]",
            "\"physicalLinks\":[]",
        );
    let port = http(Rec::new(200, &detail_body));
    let view = run(port.get_financial_detail("fa1"))
        .expect("detail read")
        .expect("some detail");
    assert_eq!(view.detail.status, "in_service");
    assert!(view.can_register_physical);
    assert!(view.physical_links.is_empty());
    assert_eq!(view.context_key.as_deref(), Some(key.as_str()));
    assert!(register_prompt_trusted(Some(&page), &view));
    assert!(register_prompt_detail(&view));
    assert!(!register_prompt_trusted(None, &view));
    let foreign_key = "b".repeat(64);
    let foreign_body = FIN_PAGE
        .replace(
            "\"contextKey\":null",
            &format!("\"contextKey\":\"{foreign_key}\""),
        )
        .replace(
            "\"canRegisterPhysical\":false",
            "\"canRegisterPhysical\":true",
        );
    let port = http(Rec::new(200, &foreign_body));
    let foreign_page = run(port.list_financial()).expect("foreign financial page");
    assert!(!register_prompt_trusted(Some(&foreign_page), &view));
}

#[test]
fn work_record_pick_identity_navigation_and_forbidden_clear_stale() {
    let port = http(Rec::new(200, &work_detail_body(1)));
    let view = run(port.get_work_detail("w1"))
        .expect("work detail")
        .expect("some work detail");
    let picked = Some("w1".to_owned());
    let current = Ok(Some(view));
    assert_eq!(
        selected_work_detail(&picked, Some(&current)).map(|view| view.work.id.as_str()),
        Some("w1")
    );
    assert_eq!(work_pick_after_detail(&picked, Some(&current)), picked);
    let navigated = Some("w2".to_owned());
    assert!(selected_work_detail(&navigated, Some(&current)).is_none());
    let denied = Err(AssetsError::Forbidden);
    assert!(record_unavailable(&AssetsError::Forbidden));
    assert!(selected_work_detail(&picked, Some(&denied)).is_none());
    assert_eq!(work_pick_after_detail(&picked, Some(&denied)), None);
    let missing = Err(AssetsError::NotFound);
    assert_eq!(work_pick_after_detail(&picked, Some(&missing)), None);
    let gone = Ok(None);
    assert!(selected_work_detail(&picked, Some(&gone)).is_none());
    assert_eq!(work_pick_after_detail(&picked, Some(&gone)), None);
    let signed_out = Err(AssetsError::Unauthorized);
    assert!(selected_work_detail(&picked, Some(&signed_out)).is_none());
    assert_eq!(work_pick_after_detail(&picked, Some(&signed_out)), picked);
}

#[test]
fn plan_record_pick_identity_navigation_and_forbidden_clear_stale() {
    let port = http(Rec::new(200, &plan_detail_body()));
    let view = run(port.get_plan_detail("plan1"))
        .expect("plan detail")
        .expect("some plan detail");
    let picked = Some("plan1".to_owned());
    let current = Ok(Some(view));
    assert_eq!(
        selected_plan_detail(&picked, Some(&current)).map(|view| view.plan.id.as_str()),
        Some("plan1")
    );
    assert_eq!(plan_pick_after_detail(&picked, Some(&current)), picked);
    let navigated = Some("plan2".to_owned());
    assert!(selected_plan_detail(&navigated, Some(&current)).is_none());
    let denied = Err(AssetsError::Forbidden);
    assert!(selected_plan_detail(&picked, Some(&denied)).is_none());
    assert_eq!(plan_pick_after_detail(&picked, Some(&denied)), None);
    let missing = Err(AssetsError::NotFound);
    assert_eq!(plan_pick_after_detail(&picked, Some(&missing)), None);
    let gone = Ok(None);
    assert!(selected_plan_detail(&picked, Some(&gone)).is_none());
    assert_eq!(plan_pick_after_detail(&picked, Some(&gone)), None);
    let signed_out = Err(AssetsError::Unauthorized);
    assert!(selected_plan_detail(&picked, Some(&signed_out)).is_none());
    assert_eq!(plan_pick_after_detail(&picked, Some(&signed_out)), picked);
}

#[test]
fn financial_record_pick_clears_on_forbidden_missing_and_keeps_on_sign_out() {
    let picked = Some("fa1".to_owned());
    let denied = Err(AssetsError::Forbidden);
    assert_eq!(financial_pick_after_detail(&picked, Some(&denied)), None);
    let missing = Err(AssetsError::NotFound);
    assert_eq!(financial_pick_after_detail(&picked, Some(&missing)), None);
    let gone: Result<Option<FinancialDetailView>, AssetsError> = Ok(None);
    assert_eq!(financial_pick_after_detail(&picked, Some(&gone)), None);
    let signed_out = Err(AssetsError::Unauthorized);
    assert_eq!(financial_pick_after_detail(&picked, Some(&signed_out)), picked);
    let port = http(Rec::new(200, FIN_DETAIL));
    let current = Ok(run(port.get_financial_detail("fa1")).expect("financial detail"));
    assert_eq!(financial_pick_after_detail(&picked, Some(&current)), picked);
}

#[test]
fn record_sections_visible_overview_and_blank_id_rejected() {
    for kind in ["asset", "maintenance", "maintenance_plan"] {
        assert_eq!(record_sections(kind), vec!["overview"]);
        assert_eq!(record_section(kind, None), Some("overview"));
        assert_eq!(record_section(kind, Some("overview")), Some("overview"));
        assert_eq!(record_section(kind, Some("unknown")), None);
    }
    assert!(record_sections("financial").is_empty());
    assert_eq!(record_section("financial", Some("overview")), None);
    assert!(record_id_ok("w1"));
    assert!(!record_id_ok(""));
    assert!(!record_id_ok("   "));
}

#[test]
fn record_port_scope_changes_with_record_and_holding_navigation() {
    let port: Arc<dyn AssetsPort> = Arc::new(Mock::sample());
    let first = port_scope("acme", &port, "w1");
    assert_eq!(first, port_scope("acme", &port, "w1"));
    assert_ne!(first, port_scope("acme", &port, "w2"));
    assert_ne!(first, port_scope("northstar", &port, "w1"));
    let http_port: Arc<dyn AssetsPort> = Arc::new(http(Rec::new(200, "{}")));
    let scoped = port_scope("acme", &http_port, "plan1");
    assert_eq!(scoped, port_scope("acme", &http_port, "plan1"));
    assert_ne!(scoped, port_scope("acme", &http_port, "plan2"));
    assert_ne!(scoped, port_scope("northstar", &http_port, "plan1"));
}

mod record_rendered {
    use std::sync::{Arc, Mutex};

    use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
    use dioxus::prelude::*;
    use erpx_assets_product_ui::port::{AssetsError, AssetsPort, CreateRequest};
    use erpx_assets_product_ui::screens::{
        AssetRecord, FinancialList, PlanRecord, RECORD_UNAVAILABLE_TEXT, WorkRecord,
    };

    use super::{
        CmdRec, FIN_PAGE, Rec, cmd_http, detail_body, header, http, ok_key, plan_detail_body, run,
        work_detail_body,
    };

    #[derive(Clone)]
    struct RPort(Arc<dyn AssetsPort>);

    impl PartialEq for RPort {
        fn eq(&self, other: &Self) -> bool {
            Arc::ptr_eq(&self.0, &other.0)
        }
    }

    #[derive(Clone, PartialEq, Props)]
    struct RootProps {
        port: RPort,
        holding_slug: String,
        id: String,
    }

    fn work_record_root(props: RootProps) -> Element {
        WorkRecord(props.port.0, props.holding_slug, props.id)
    }

    fn plan_record_root(props: RootProps) -> Element {
        PlanRecord(props.port.0, props.holding_slug, props.id)
    }

    fn asset_record_root(props: RootProps) -> Element {
        AssetRecord(props.port.0, props.holding_slug, props.id)
    }

    fn financial_list_root(props: RootProps) -> Element {
        FinancialList(props.port.0, props.holding_slug)
    }

    #[derive(Clone)]
    struct NavProps {
        port: RPort,
        holding_slug: String,
        first: String,
        slot: Arc<Mutex<Option<Signal<String>>>>,
    }

    impl PartialEq for NavProps {
        fn eq(&self, other: &Self) -> bool {
            self.port == other.port
        }
    }

    fn work_nav_root(props: NavProps) -> Element {
        let first = props.first.clone();
        let live = use_signal(move || first.clone());
        *props.slot.lock().expect("nav slot") = Some(live);
        let current = live.read().clone();
        let key = format!("work-nav-{current}");
        rsx! {
            div { key: "{key}",
                { WorkRecord(props.port.0, props.holding_slug, current) }
            }
        }
    }

    fn plan_nav_root(props: NavProps) -> Element {
        let first = props.first.clone();
        let live = use_signal(move || first.clone());
        *props.slot.lock().expect("nav slot") = Some(live);
        let current = live.read().clone();
        let key = format!("plan-nav-{current}");
        rsx! {
            div { key: "{key}",
                { PlanRecord(props.port.0, props.holding_slug, current) }
            }
        }
    }

    fn asset_nav_root(props: NavProps) -> Element {
        let first = props.first.clone();
        let live = use_signal(move || first.clone());
        *props.slot.lock().expect("nav slot") = Some(live);
        let current = live.read().clone();
        let key = format!("asset-nav-{current}");
        rsx! {
            div { key: "{key}",
                { AssetRecord(props.port.0, props.holding_slug, current) }
            }
        }
    }

    #[derive(Default)]
    struct Rendered {
        texts: Vec<String>,
    }

    impl Rendered {
        fn has(&self, needle: &str) -> bool {
            self.texts.iter().any(|text| text.contains(needle))
        }
    }

    fn collect(out: &mut Rendered, mutations: &Mutations) {
        for edit in &mutations.edits {
            match edit {
                Mutation::CreateText { value } | Mutation::SetText { value } => {
                    out.texts.push(value.clone());
                }
                Mutation::SetAttribute {
                    value: AttributeValue::Text(value),
                    ..
                } => out.texts.push(value.clone()),
                _ => {}
            }
        }
    }

    fn drain(dom: &mut VirtualDom, out: &mut Rendered) {
        for _ in 0..48 {
            dom.process_events();
            let mutations = dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            collect(out, &mutations);
            if done {
                break;
            }
        }
    }

    fn render<P: Clone + PartialEq + 'static>(root: fn(P) -> Element, props: P) -> Rendered {
        let mut dom = VirtualDom::new_with_props(root, props);
        let mut out = Rendered::default();
        collect(&mut out, &dom.rebuild_to_vec());
        drain(&mut dom, &mut out);
        out
    }

    fn navigate(
        root: fn(NavProps) -> Element,
        port: Arc<dyn AssetsPort>,
        first: &str,
        next: &str,
    ) -> (Rendered, Rendered) {
        let slot: Arc<Mutex<Option<Signal<String>>>> = Arc::new(Mutex::new(None));
        let mut dom = VirtualDom::new_with_props(
            root,
            NavProps {
                port: RPort(port),
                holding_slug: "acme".to_owned(),
                first: first.to_owned(),
                slot: slot.clone(),
            },
        );
        let mut before = Rendered::default();
        collect(&mut before, &dom.rebuild_to_vec());
        drain(&mut dom, &mut before);
        let mut live = slot
            .lock()
            .expect("nav slot")
            .expect("nav signal present");
        live.set(next.to_owned());
        drop(live);
        let mut after = Rendered::default();
        drain(&mut dom, &mut after);
        (before, after)
    }

    fn props(port: Arc<dyn AssetsPort>, id: &str) -> RootProps {
        RootProps {
            port: RPort(port),
            holding_slug: "acme".to_owned(),
            id: id.to_owned(),
        }
    }

    fn http_port(status: u16, body: &str) -> Arc<dyn AssetsPort> {
        Arc::new(http(Rec::new(status, body)))
    }

    const LIVE_DENIED: &str =
        include_str!("../../../../tests/integration/assets/fixtures/live-denied.json");

    fn live_denied() -> std::collections::BTreeMap<String, (u16, String)> {
        let value: serde_json::Value =
            serde_json::from_str(LIVE_DENIED).expect("live-denied fixture must parse as JSON");
        let scenarios = value
            .as_object()
            .expect("live-denied fixture must be an object keyed by scenario");
        scenarios
            .iter()
            .map(|(key, entry)| {
                let status = entry
                    .get("status")
                    .and_then(serde_json::Value::as_u64)
                    .expect("live-denied scenario status must be a number");
                let body = entry
                    .get("body")
                    .expect("live-denied scenario body is required");
                assert!(
                    body.is_object(),
                    "live-denied scenario body must be a JSON object"
                );
                let status =
                    u16::try_from(status).expect("live-denied scenario status must fit u16");
                (key.clone(), (status, body.to_string()))
            })
            .collect()
    }

    fn live_code(key: &str) -> &'static str {
        match key {
            "no_maintenance_maintenance" => "MODULE_UNAVAILABLE",
            "no_records_read_assets" | "no_records_read_maintenance" | "no_records_read_native" => {
                "PERMISSION_REQUIRED"
            }
            "purchase_required_enforced_assets"
            | "purchase_required_enforced_maintenance"
            | "purchase_required_enforced_native" => "PACKAGE_REQUIRED",
            "purchase_required_enforced_create" => "PACKAGE_INACTIVE",
            other => panic!("live-denied fixture unexpected key: {other}"),
        }
    }

    fn live(key: &str) -> (u16, String) {
        let scenario = live_denied()
            .get(key)
            .cloned()
            .unwrap_or_else(|| panic!("live-denied fixture missing key: {key}"));
        assert_eq!(scenario.0, 403, "live-denied {key} status");
        let body: serde_json::Value =
            serde_json::from_str(&scenario.1).expect("live-denied scenario body must parse");
        assert_eq!(
            body.pointer("/error/code").and_then(serde_json::Value::as_str),
            Some(live_code(key)),
            "live-denied {key} error code"
        );
        scenario
    }

    fn live_message(body: &str) -> String {
        let value: serde_json::Value =
            serde_json::from_str(body).expect("live-denied scenario body must parse");
        value
            .pointer("/error/message")
            .and_then(serde_json::Value::as_str)
            .expect("live-denied scenario message is required")
            .to_owned()
    }

    fn denied_port(status: u16, body: &str) -> (Rec, Arc<dyn AssetsPort>) {
        let rec = Rec::new(status, body);
        (rec.clone(), Arc::new(http(rec)))
    }

    fn assert_get(rec: &Rec, url: &str, wrong: &[&str]) {
        let calls = rec.calls();
        assert_eq!(calls.len(), 1, "expected exactly one request: {calls:?}");
        assert_eq!(calls[0].0, "GET", "expected GET: {calls:?}");
        assert_eq!(calls[0].1, url, "wrong endpoint: {calls:?}");
        for bad in wrong {
            assert!(
                !calls[0].1.contains(bad),
                "wrong endpoint fragment {bad} in {}",
                calls[0].1
            );
        }
    }

    fn assert_no_leak(rendered: &Rendered, key: &str, body: &str, needles: &[&str]) {
        for needle in needles {
            assert!(!rendered.has(needle), "{key} leaked {needle:?}: {:?}", rendered.texts);
        }
        assert!(
            !rendered.has(live_code(key)),
            "{key} leaked error code: {:?}",
            rendered.texts
        );
        assert!(
            !rendered.has(&live_message(body)),
            "{key} leaked error message: {:?}",
            rendered.texts
        );
    }

    #[test]
    fn synthetic_work_record_forbidden_renders_unavailable_without_detail() {
        let rendered = render(
            work_record_root,
            props(
                http_port(403, r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#),
                "w1",
            ),
        );
        assert!(
            rendered.has("This record is unavailable in your current work scope."),
            "{:?}",
            rendered.texts
        );
        assert!(!rendered.has("Fix pump"), "{:?}", rendered.texts);
        assert!(!rendered.has("Spare parts issued"), "{:?}", rendered.texts);
    }

    #[test]
    fn synthetic_plan_record_forbidden_renders_unavailable_without_detail() {
        let rendered = render(
            plan_record_root,
            props(
                http_port(403, r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#),
                "plan1",
            ),
        );
        assert!(
            rendered.has("This record is unavailable in your current work scope."),
            "{:?}",
            rendered.texts
        );
        assert!(!rendered.has("Weekly inspection"), "{:?}", rendered.texts);
        assert!(!rendered.has("Generated work"), "{:?}", rendered.texts);
    }

    #[test]
    fn work_record_substituted_id_renders_mismatch_without_detail() {
        let rendered = render(
            work_record_root,
            props(http_port(200, &work_detail_body(1)), "w-other"),
        );
        assert!(rendered.has("work id mismatch"), "{:?}", rendered.texts);
        assert!(!rendered.has("Fix pump"), "{:?}", rendered.texts);
    }

    #[test]
    fn plan_record_substituted_id_renders_mismatch_without_detail() {
        let rendered = render(
            plan_record_root,
            props(http_port(200, &plan_detail_body()), "plan-other"),
        );
        assert!(rendered.has("plan id mismatch"), "{:?}", rendered.texts);
        assert!(!rendered.has("Weekly inspection"), "{:?}", rendered.texts);
    }

    #[test]
    fn asset_record_happy_shows_identity_and_visible_section() {
        let rendered = render(
            asset_record_root,
            props(http_port(200, detail_body()), "ast1"),
        );
        assert!(rendered.has("AST-1"), "{:?}", rendered.texts);
        assert!(rendered.has("Pump"), "{:?}", rendered.texts);
        assert!(rendered.has("Maintenance history"), "{:?}", rendered.texts);
    }

    #[test]
    fn synthetic_asset_record_forbidden_renders_unavailable_without_detail() {
        let rendered = render(
            asset_record_root,
            props(
                http_port(403, r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#),
                "ast1",
            ),
        );
        assert!(
            rendered.has("This record is unavailable in your current work scope."),
            "{:?}",
            rendered.texts
        );
        assert!(!rendered.has("AST-1"), "{:?}", rendered.texts);
        assert!(!rendered.has("Maintenance history"), "{:?}", rendered.texts);
    }

    #[test]
    fn asset_record_substituted_id_renders_mismatch_without_detail() {
        let rendered = render(
            asset_record_root,
            props(http_port(200, detail_body()), "ast-other"),
        );
        assert!(rendered.has("asset id mismatch"), "{:?}", rendered.texts);
        assert!(!rendered.has("AST-1"), "{:?}", rendered.texts);
    }

    #[test]
    fn work_record_happy_shows_identity_and_visible_section() {
        let rendered = render(
            work_record_root,
            props(http_port(200, &work_detail_body(1)), "w1"),
        );
        assert!(rendered.has("Fix pump"), "{:?}", rendered.texts);
        assert!(rendered.has("Spare parts issued"), "{:?}", rendered.texts);
    }

    #[test]
    fn work_record_blocked_shows_blocked_reason_from_http_detail() {
        let body = work_detail_body(1)
            .replace(r#""status":"in_progress""#, r#""status":"blocked""#)
            .replace(
                r#""blocked_reason":null"#,
                r#""blocked_reason":"Waiting on seal""#,
            );
        let rendered = render(work_record_root, props(http_port(200, &body), "w1"));
        assert!(
            rendered.has("Blocked: Waiting on seal"),
            "{:?}",
            rendered.texts
        );
        assert!(!rendered.has("Completion evidence:"), "{:?}", rendered.texts);
    }

    #[test]
    fn work_record_resumed_keeps_blocker_reason_in_history_from_http_detail() {
        let body = work_detail_body(1).replace(
            r#"{"id":"e1","work_order_id":"w1","version":1,"action":"create","actor_id":"u1","reason":"Pump failed","status":"open","owner_id":"u1","scheduled_at":null,"downtime_started_at":null,"downtime_ended_at":null,"created_at":1735680000000}"#,
            r#"{"id":"e1","work_order_id":"w1","version":1,"action":"create","actor_id":"u1","reason":"Pump failed","status":"open","owner_id":"u1","scheduled_at":null,"downtime_started_at":null,"downtime_ended_at":null,"created_at":1735680000000},{"id":"e2","work_order_id":"w1","version":2,"action":"block","actor_id":"u1","reason":"Waiting on seal","status":"blocked","owner_id":"u1","scheduled_at":null,"downtime_started_at":null,"downtime_ended_at":null,"created_at":1735680600000},{"id":"e3","work_order_id":"w1","version":3,"action":"resume","actor_id":"u1","reason":"Seal arrived","status":"in_progress","owner_id":"u1","scheduled_at":null,"downtime_started_at":null,"downtime_ended_at":null,"created_at":1735681200000}"#,
        );
        let rendered = render(work_record_root, props(http_port(200, &body), "w1"));
        assert!(!rendered.has("Blocked:"), "{:?}", rendered.texts);
        assert!(rendered.has("block \u{00b7} blocked"), "{:?}", rendered.texts);
        assert!(rendered.has("Waiting on seal"), "{:?}", rendered.texts);
        assert!(rendered.has("resume \u{00b7} in_progress"), "{:?}", rendered.texts);
        assert!(rendered.has("Seal arrived"), "{:?}", rendered.texts);
    }

    #[test]
    fn plan_record_happy_shows_identity_and_visible_section() {
        let rendered = render(
            plan_record_root,
            props(http_port(200, &plan_detail_body()), "plan1"),
        );
        assert!(rendered.has("Weekly inspection"), "{:?}", rendered.texts);
        assert!(rendered.has("Generated work"), "{:?}", rendered.texts);
    }

    #[test]
    fn financial_list_happy_shows_accounting_rows() {
        let rendered = render(financial_list_root, props(http_port(200, FIN_PAGE), ""));
        assert!(rendered.has("Financial assets"), "{:?}", rendered.texts);
        assert!(rendered.has("FA-1"), "{:?}", rendered.texts);
    }

    #[test]
    fn synthetic_financial_list_forbidden_renders_permission_error_without_rows() {
        let rendered = render(
            financial_list_root,
            props(
                http_port(403, r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#),
                "",
            ),
        );
        assert!(
            rendered.has("permission to view assets"),
            "{:?}",
            rendered.texts
        );
        assert!(!rendered.has("FA-1"), "{:?}", rendered.texts);
    }

    #[test]
    fn record_navigation_drops_stale_detail_after_id_change() {
        let (before, after) = navigate(
            work_nav_root,
            http_port(200, &work_detail_body(1)),
            "w1",
            "w-other",
        );
        assert!(before.has("Fix pump"), "{:?}", before.texts);
        assert!(after.has("work id mismatch"), "{:?}", after.texts);
        assert!(!after.has("Fix pump"), "{:?}", after.texts);
        let (before, after) = navigate(
            plan_nav_root,
            http_port(200, &plan_detail_body()),
            "plan1",
            "plan-other",
        );
        assert!(before.has("Weekly inspection"), "{:?}", before.texts);
        assert!(after.has("plan id mismatch"), "{:?}", after.texts);
        assert!(!after.has("Weekly inspection"), "{:?}", after.texts);
        let (before, after) = navigate(
            asset_nav_root,
            http_port(200, detail_body()),
            "ast1",
            "ast-other",
        );
        assert!(before.has("AST-1"), "{:?}", before.texts);
        assert!(after.has("asset id mismatch"), "{:?}", after.texts);
        assert!(!after.has("AST-1"), "{:?}", after.texts);
    }

    #[test]
    fn live_denied_fixture_has_exact_b_c_and_enforced_purchase_keys() {
        let map = live_denied();
        let keys: Vec<&str> = map.keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            vec![
                "no_maintenance_maintenance",
                "no_records_read_assets",
                "no_records_read_maintenance",
                "no_records_read_native",
                "purchase_required_enforced_assets",
                "purchase_required_enforced_create",
                "purchase_required_enforced_maintenance",
                "purchase_required_enforced_native",
            ]
        );
        for (key, (status, body)) in &map {
            assert_eq!(*status, 403, "{key} status");
            let value: serde_json::Value =
                serde_json::from_str(body).expect("live-denied scenario body must parse");
            assert_eq!(
                value.pointer("/error/code").and_then(serde_json::Value::as_str),
                Some(live_code(key)),
                "{key} error code"
            );
            assert!(
                !live_message(body).is_empty(),
                "{key} error message must be present"
            );
        }
    }

    fn asset_denied(key: &str) {
        let (status, body) = live(key);
        let (rec, port) = denied_port(status, &body);
        let rendered = render(asset_record_root, props(port, "ast1"));
        assert_get(
            &rec,
            "http://127.0.0.1:4100/api/v1/holdings/acme/assets?id=ast1",
            &["/maintenance", "/financial"],
        );
        assert!(
            rendered.has(RECORD_UNAVAILABLE_TEXT),
            "{key} {:?}",
            rendered.texts
        );
        assert_no_leak(
            &rendered,
            key,
            &body,
            &["AST-1", "Pump", "Maintenance history"],
        );
        let control = render(
            asset_record_root,
            props(http_port(200, detail_body()), "ast1"),
        );
        assert!(control.has("AST-1"), "{key} {:?}", control.texts);
        assert!(control.has("Pump"), "{key} {:?}", control.texts);
    }

    fn work_denied(key: &str) {
        let (status, body) = live(key);
        let url = "http://127.0.0.1:4100/api/v1/holdings/acme/maintenance?id=w1";
        let (rec, port) = denied_port(status, &body);
        let rendered = render(work_record_root, props(port, "w1"));
        assert_get(&rec, url, &["/assets", "/financial", "/maintenance/plans"]);
        assert!(
            rendered.has(RECORD_UNAVAILABLE_TEXT),
            "{key} {:?}",
            rendered.texts
        );
        assert_no_leak(
            &rendered,
            key,
            &body,
            &["Fix pump", "Spare parts issued"],
        );
        let (direct_rec, direct_port) = denied_port(status, &body);
        assert_eq!(
            run(direct_port.get_work_detail("w1"))
                .expect_err("denied work detail must be Err, not Ok(None)"),
            AssetsError::Forbidden,
            "{key} work detail"
        );
        assert_get(&direct_rec, url, &["/assets", "/financial", "/maintenance/plans"]);
        let missing_rec = Rec::new(
            404,
            r#"{"error":{"code":"MAINTENANCE_WORK_NOT_FOUND","message":"Work not found in this scope."}}"#,
        );
        assert_eq!(
            run(http(missing_rec.clone()).get_work_detail("w1"))
                .expect("missing work detail must be Ok"),
            None,
            "{key} missing work detail contrasts with denied"
        );
        assert_get(
            &missing_rec,
            url,
            &["/assets", "/financial", "/maintenance/plans"],
        );
        let control = render(
            work_record_root,
            props(http_port(200, &work_detail_body(1)), "w1"),
        );
        assert!(control.has("Fix pump"), "{key} {:?}", control.texts);
        assert!(
            control.has("Spare parts issued"),
            "{key} {:?}",
            control.texts
        );
    }

    fn plan_denied(key: &str) {
        let (status, body) = live(key);
        let url = "http://127.0.0.1:4100/api/v1/holdings/acme/maintenance/plans?id=plan1";
        let (rec, port) = denied_port(status, &body);
        let rendered = render(plan_record_root, props(port, "plan1"));
        assert_get(&rec, url, &["/assets", "/financial", "/maintenance?id="]);
        assert!(
            rendered.has(RECORD_UNAVAILABLE_TEXT),
            "{key} {:?}",
            rendered.texts
        );
        assert_no_leak(
            &rendered,
            key,
            &body,
            &["Weekly inspection", "Generated work"],
        );
        let (direct_rec, direct_port) = denied_port(status, &body);
        assert_eq!(
            run(direct_port.get_plan_detail("plan1"))
                .expect_err("denied plan detail must be Err, not Ok(None)"),
            AssetsError::Forbidden,
            "{key} plan detail"
        );
        assert_get(&direct_rec, url, &["/assets", "/financial", "/maintenance?id="]);
        let missing_rec = Rec::new(
            404,
            r#"{"error":{"code":"MAINTENANCE_PLAN_NOT_FOUND","message":"Plan not found in this scope."}}"#,
        );
        assert_eq!(
            run(http(missing_rec.clone()).get_plan_detail("plan1"))
                .expect("missing plan detail must be Ok"),
            None,
            "{key} missing plan detail contrasts with denied"
        );
        assert_get(
            &missing_rec,
            url,
            &["/assets", "/financial", "/maintenance?id="],
        );
        let control = render(
            plan_record_root,
            props(http_port(200, &plan_detail_body()), "plan1"),
        );
        assert!(
            control.has("Weekly inspection"),
            "{key} {:?}",
            control.texts
        );
        assert!(control.has("Generated work"), "{key} {:?}", control.texts);
    }

    #[test]
    fn live_no_records_read_assets_renders_unavailable_without_data() {
        asset_denied("no_records_read_assets");
    }

    #[test]
    fn live_no_records_read_maintenance_work_renders_unavailable_without_data() {
        work_denied("no_records_read_maintenance");
    }

    #[test]
    fn live_no_records_read_maintenance_plan_renders_unavailable_without_data() {
        plan_denied("no_records_read_maintenance");
    }

    #[test]
    fn live_no_maintenance_work_renders_unavailable_without_data() {
        work_denied("no_maintenance_maintenance");
    }

    #[test]
    fn live_no_maintenance_plan_renders_unavailable_without_data() {
        plan_denied("no_maintenance_maintenance");
    }

    #[test]
    fn live_purchase_required_enforced_assets_renders_unavailable_without_data() {
        asset_denied("purchase_required_enforced_assets");
    }

    #[test]
    fn live_purchase_required_enforced_maintenance_work_renders_unavailable_without_data() {
        work_denied("purchase_required_enforced_maintenance");
    }

    #[test]
    fn live_purchase_required_enforced_maintenance_plan_renders_unavailable_without_data() {
        plan_denied("purchase_required_enforced_maintenance");
    }

    #[test]
    fn live_purchase_required_enforced_create_posts_once_and_maps_forbidden() {
        let (status, body) = live("purchase_required_enforced_create");
        let rec = CmdRec::new(status, &body);
        let port = cmd_http(rec.clone());
        let key = ok_key();
        let request = CreateRequest {
            branch_id: "b1".to_owned(),
            department_id: None,
            code: "AST-9".to_owned(),
            name: "Compressor".to_owned(),
            category: "machinery".to_owned(),
            currency: "THB".to_owned(),
            cost: "1250.50".to_owned(),
            acquired_date: "2026-01-15".to_owned(),
            warranty_end: None,
            finance_asset_id: None,
            finance_asset_version: None,
            idempotency_key: key.clone(),
        };
        assert_eq!(
            run(port.create_asset(&request))
                .expect_err("purchase-required create must be Err, not a receipt"),
            AssetsError::Forbidden
        );
        let calls = rec.calls();
        assert_eq!(calls.len(), 1, "expected exactly one request: {calls:?}");
        assert_eq!(calls[0].0, "POST", "expected POST: {calls:?}");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/assets",
            "wrong endpoint: {calls:?}"
        );
        assert!(!calls[0].1.contains("/maintenance"), "wrong endpoint: {}", calls[0].1);
        assert!(!calls[0].1.contains("/financial"), "wrong endpoint: {}", calls[0].1);
        assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
        let sent: serde_json::Value =
            serde_json::from_str(&calls[0].3).expect("create body must parse");
        assert_eq!(sent["branchId"], "b1");
        assert_eq!(sent["code"], "AST-9");
        assert_eq!(sent["name"], "Compressor");
        assert_eq!(sent["currency"], "THB");
        assert_eq!(sent["cost"], "1250.50");
        assert_eq!(sent["acquiredDate"], "2026-01-15");
    }

    const SIGNED_HEAD: usize = 64 * 1024;
    const SIGNED_BODY: usize = 16 * 1024 * 1024;

    struct SignedActor {
        cookie: String,
        assignment: String,
        revision: u64,
        version: u64,
    }

    struct SignedSeed {
        asset_id: String,
        asset_code: String,
        asset_name: String,
        work_id: String,
        work_title: String,
        plan_id: String,
        plan_title: String,
        finance_id: String,
        finance_number: String,
        finance_name: String,
        purchase_code: String,
        purchase_name: String,
        purchase_key: String,
        branch_id: String,
    }

    impl SignedSeed {
        fn tokens(&self) -> Vec<&str> {
            vec![
                &self.asset_id,
                &self.asset_code,
                &self.asset_name,
                &self.work_id,
                &self.work_title,
                &self.plan_id,
                &self.plan_title,
                &self.finance_id,
                &self.finance_number,
                &self.finance_name,
                &self.purchase_code,
                &self.purchase_name,
                &self.purchase_key,
            ]
        }
    }

    struct SignedLease {
        authority: String,
        connect: std::net::IpAddr,
        port: u16,
        host: String,
        company: String,
        purchase: String,
        mode: String,
        seed: SignedSeed,
        positive: SignedActor,
        no_records: SignedActor,
        no_maintenance: SignedActor,
        purchase_actor: SignedActor,
    }

    fn signed_text(value: &str, max: usize) -> bool {
        !value.is_empty()
            && value.len() <= max
            && value.trim() == value
            && value.bytes().all(|byte| (0x20..=0x7e).contains(&byte))
    }

    fn signed_field<'a>(
        object: &'a serde_json::Map<String, serde_json::Value>,
        key: &str,
    ) -> &'a str {
        object
            .get(key)
            .and_then(serde_json::Value::as_str)
            .unwrap_or_else(|| panic!("ASSETS_SIGNED_DENIAL_LEASE_FIELD: {key}"))
    }

    fn signed_num(digits: &str) -> u16 {
        assert!(
            !digits.is_empty() && digits.len() <= 5 && digits.bytes().all(|byte| byte.is_ascii_digit()),
            "ASSETS_SIGNED_DENIAL_PORT"
        );
        let port: u16 = digits
            .parse()
            .unwrap_or_else(|_| panic!("ASSETS_SIGNED_DENIAL_PORT"));
        assert!(port != 0, "ASSETS_SIGNED_DENIAL_PORT");
        port
    }

    fn signed_actor(
        object: &serde_json::Map<String, serde_json::Value>,
        key: &str,
    ) -> SignedActor {
        let actor = object
            .get(key)
            .and_then(serde_json::Value::as_object)
            .unwrap_or_else(|| panic!("ASSETS_SIGNED_DENIAL_LEASE_ACTOR: {key}"));
        let cookie = signed_field(actor, "cookie").to_owned();
        let assignment = signed_field(actor, "assignment").to_owned();
        let revision: u64 = signed_field(actor, "revision")
            .parse()
            .unwrap_or_else(|_| panic!("ASSETS_SIGNED_DENIAL_LEASE_REVISION: {key}"));
        let version: u64 = signed_field(actor, "assignment_version")
            .parse()
            .unwrap_or_else(|_| panic!("ASSETS_SIGNED_DENIAL_LEASE_VERSION: {key}"));
        assert!(
            signed_text(&cookie, 8192) && signed_text(&assignment, 256) && version > 0,
            "ASSETS_SIGNED_DENIAL_LEASE_ACTOR_INVALID: {key}"
        );
        SignedActor {
            cookie,
            assignment,
            revision,
            version,
        }
    }

    fn signed_lease() -> SignedLease {
        let path = std::env::var("ERPX_ASSETS_LIVE_LEASE_FILE").unwrap_or_default();
        assert!(!path.is_empty(), "ASSETS_SIGNED_DENIAL_LEASE_FILE_REQUIRED");
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|_| panic!("ASSETS_SIGNED_DENIAL_LEASE_UNREADABLE"));
        let value: serde_json::Value = serde_json::from_str(&text)
            .unwrap_or_else(|_| panic!("ASSETS_SIGNED_DENIAL_LEASE_JSON"));
        let object = value
            .as_object()
            .unwrap_or_else(|| panic!("ASSETS_SIGNED_DENIAL_LEASE_OBJECT"));
        let base = signed_field(object, "base_url");
        let rest = base
            .strip_prefix("http://")
            .unwrap_or_else(|| panic!("ASSETS_SIGNED_DENIAL_BASE_LOOPBACK"));
        let authority = rest.strip_suffix('/').unwrap_or(rest);
        assert!(
            !authority.is_empty()
                && !authority.contains('/')
                && !authority.contains('@')
                && !authority.contains('?')
                && !authority.contains('#')
                && !authority.contains('\\'),
            "ASSETS_SIGNED_DENIAL_BASE_LOOPBACK"
        );
        let (connect, port) = match authority.rsplit_once(':') {
            Some(("127.0.0.1", digits)) | Some(("localhost", digits)) => {
                (std::net::IpAddr::from([127, 0, 0, 1]), signed_num(digits))
            }
            _ => panic!("ASSETS_SIGNED_DENIAL_BASE_LOOPBACK"),
        };
        assert_eq!(signed_field(object, "slug"), "acme", "ASSETS_SIGNED_DENIAL_SLUG");
        let host = signed_field(object, "host").to_owned();
        assert!(
            signed_text(&host, 253) && !host.contains('/'),
            "ASSETS_SIGNED_DENIAL_HOST"
        );
        let company = signed_field(object, "company_id").to_owned();
        assert!(signed_text(&company, 256), "ASSETS_SIGNED_DENIAL_COMPANY");
        let purchase = signed_field(object, "purchase_state").to_owned();
        assert!(
            purchase == "active" || purchase == "inactive",
            "ASSETS_SIGNED_DENIAL_PURCHASE_STATE"
        );
        let mode = signed_field(object, "package_mode").to_owned();
        assert!(
            mode == "enforced" || mode == "shadow" || mode == "disabled",
            "ASSETS_SIGNED_DENIAL_PACKAGE_MODE"
        );
        let seed_object = object
            .get("seed")
            .and_then(serde_json::Value::as_object)
            .unwrap_or_else(|| panic!("ASSETS_SIGNED_DENIAL_SEED"));
        let seed = SignedSeed {
            asset_id: signed_field(seed_object, "asset_id").to_owned(),
            asset_code: signed_field(seed_object, "asset_code").to_owned(),
            asset_name: signed_field(seed_object, "asset_name").to_owned(),
            work_id: signed_field(seed_object, "work_id").to_owned(),
            work_title: signed_field(seed_object, "work_title").to_owned(),
            plan_id: signed_field(seed_object, "plan_id").to_owned(),
            plan_title: signed_field(seed_object, "plan_title").to_owned(),
            finance_id: signed_field(seed_object, "finance_id").to_owned(),
            finance_number: signed_field(seed_object, "finance_number").to_owned(),
            finance_name: signed_field(seed_object, "finance_name").to_owned(),
            purchase_code: signed_field(seed_object, "purchase_code").to_owned(),
            purchase_name: signed_field(seed_object, "purchase_name").to_owned(),
            purchase_key: signed_field(seed_object, "purchase_key").to_owned(),
            branch_id: signed_field(seed_object, "branch_id").to_owned(),
        };
        let mut all: Vec<&str> = seed.tokens();
        all.push(&seed.branch_id);
        let mut distinct = all.clone();
        distinct.sort();
        distinct.dedup();
        assert!(
            distinct.len() == all.len() && all.iter().all(|token| signed_text(token, 256)),
            "ASSETS_SIGNED_DENIAL_SEED_TOKENS"
        );
        let positive = signed_actor(object, "positive");
        let no_records = signed_actor(object, "no_records_read");
        let no_maintenance = signed_actor(object, "no_maintenance");
        let purchase_actor = signed_actor(object, "purchase_required");
        let actors = [&positive, &no_records, &no_maintenance, &purchase_actor];
        let mut assignments: Vec<&str> =
            actors.iter().map(|actor| actor.assignment.as_str()).collect();
        assignments.sort();
        assignments.dedup();
        let mut cookies: Vec<&str> =
            actors.iter().map(|actor| actor.cookie.as_str()).collect();
        cookies.sort();
        cookies.dedup();
        assert!(
            assignments.len() == 4 && cookies.len() == 4,
            "ASSETS_SIGNED_DENIAL_ACTORS_NOT_DISTINCT"
        );
        SignedLease {
            authority: authority.to_owned(),
            connect,
            port,
            host,
            company,
            purchase,
            mode,
            seed,
            positive,
            no_records,
            no_maintenance,
            purchase_actor,
        }
    }

    type SignedSeen = Arc<Mutex<Vec<(String, String, u16, String)>>>;

    struct SignedTransport {
        authority: String,
        connect: std::net::IpAddr,
        port: u16,
        host: String,
        seen: SignedSeen,
    }

    struct SignedReader {
        stream: std::net::TcpStream,
        buffer: Vec<u8>,
        offset: usize,
    }

    fn signed_find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
        haystack.windows(needle.len()).position(|window| window == needle)
    }

    impl SignedReader {
        fn fill(&mut self) -> Result<bool, String> {
            use std::io::Read;
            if self.offset > 0 {
                self.buffer.drain(..self.offset);
                self.offset = 0;
            }
            let mut chunk = [0u8; 8192];
            let read = self
                .stream
                .read(&mut chunk)
                .map_err(|error| error.to_string())?;
            if read == 0 {
                return Ok(false);
            }
            self.buffer.extend_from_slice(&chunk[..read]);
            Ok(true)
        }

        fn head(&mut self) -> Result<(u16, Vec<(String, String)>), String> {
            loop {
                if let Some(end) = signed_find(&self.buffer[self.offset..], b"\r\n\r\n") {
                    let head_end = self.offset + end;
                    let text = String::from_utf8(self.buffer[self.offset..head_end].to_vec())
                        .map_err(|error| error.to_string())?;
                    self.offset = head_end + 4;
                    let mut lines = text.split("\r\n");
                    let status_line = lines
                        .next()
                        .ok_or_else(|| "ASSETS_SIGNED_DENIAL_HTTP".to_owned())?;
                    let status: u16 = status_line
                        .split_whitespace()
                        .nth(1)
                        .and_then(|token| token.parse().ok())
                        .ok_or_else(|| "ASSETS_SIGNED_DENIAL_HTTP_STATUS".to_owned())?;
                    let mut headers = Vec::new();
                    for line in lines {
                        if let Some((name, value)) = line.split_once(':') {
                            headers.push((
                                name.trim().to_ascii_lowercase(),
                                value.trim().to_owned(),
                            ));
                        }
                    }
                    return Ok((status, headers));
                }
                if self.buffer.len() - self.offset > SIGNED_HEAD {
                    return Err("ASSETS_SIGNED_DENIAL_HTTP_HEAD".to_owned());
                }
                if !self.fill()? {
                    return Err("ASSETS_SIGNED_DENIAL_HTTP".to_owned());
                }
            }
        }

        fn exact(&mut self, count: usize, out: &mut Vec<u8>) -> Result<(), String> {
            let mut remaining = count;
            while remaining > 0 {
                let available = self.buffer.len() - self.offset;
                if available == 0 {
                    if !self.fill()? {
                        return Err("ASSETS_SIGNED_DENIAL_HTTP_BODY".to_owned());
                    }
                    continue;
                }
                let take = available.min(remaining);
                out.extend_from_slice(&self.buffer[self.offset..self.offset + take]);
                self.offset += take;
                remaining -= take;
            }
            Ok(())
        }

        fn line(&mut self) -> Result<String, String> {
            loop {
                if let Some(end) = signed_find(&self.buffer[self.offset..], b"\n") {
                    let stop = self.offset + end + 1;
                    let text = String::from_utf8(self.buffer[self.offset..stop].to_vec())
                        .map_err(|error| error.to_string())?;
                    self.offset = stop;
                    return Ok(text.trim_end_matches(['\r', '\n']).to_owned());
                }
                if self.buffer.len() - self.offset > SIGNED_HEAD {
                    return Err("ASSETS_SIGNED_DENIAL_HTTP_LINE".to_owned());
                }
                if !self.fill()? {
                    return Err("ASSETS_SIGNED_DENIAL_HTTP_BODY".to_owned());
                }
            }
        }
    }

    impl SignedReader {
        fn body(&mut self, headers: &[(String, String)]) -> Result<Vec<u8>, String> {
            let chunked = headers.iter().any(|(name, value)| {
                name == "transfer-encoding" && value.to_ascii_lowercase().contains("chunked")
            });
            if chunked {
                return self.chunked_body();
            }
            if let Some((_, value)) = headers.iter().find(|(name, _)| name == "content-length") {
                let count: usize = value
                    .trim()
                    .parse()
                    .map_err(|_| "ASSETS_SIGNED_DENIAL_HTTP_LENGTH".to_owned())?;
                if count > SIGNED_BODY {
                    return Err("ASSETS_SIGNED_DENIAL_HTTP_BODY_SIZE".to_owned());
                }
                let mut out = Vec::with_capacity(count);
                self.exact(count, &mut out)?;
                return Ok(out);
            }
            let mut out = Vec::new();
            loop {
                let available = self.buffer.len() - self.offset;
                if available > 0 {
                    if out.len() + available > SIGNED_BODY {
                        return Err("ASSETS_SIGNED_DENIAL_HTTP_BODY_SIZE".to_owned());
                    }
                    out.extend_from_slice(&self.buffer[self.offset..]);
                    self.offset = self.buffer.len();
                }
                if !self.fill()? {
                    return Ok(out);
                }
            }
        }

        fn chunked_body(&mut self) -> Result<Vec<u8>, String> {
            let mut out = Vec::new();
            loop {
                let size_line = self.line()?;
                let size_text = size_line.split(';').next().unwrap_or_default().trim();
                let size = usize::from_str_radix(size_text, 16)
                    .map_err(|_| "ASSETS_SIGNED_DENIAL_HTTP_CHUNK".to_owned())?;
                if size == 0 {
                    loop {
                        if self.line()?.is_empty() {
                            return Ok(out);
                        }
                    }
                }
                if out.len() + size > SIGNED_BODY {
                    return Err("ASSETS_SIGNED_DENIAL_HTTP_BODY_SIZE".to_owned());
                }
                self.exact(size, &mut out)?;
                let ending = self.line()?;
                if !ending.is_empty() {
                    return Err("ASSETS_SIGNED_DENIAL_HTTP_CHUNK".to_owned());
                }
            }
        }
    }

    impl SignedTransport {
        fn call(
            &self,
            method: &str,
            url: &str,
            headers: &[(String, String)],
            body: Option<&str>,
        ) -> Result<erpx_client::TransportResponse, String> {
            use std::io::Write;
            let rest = url
                .strip_prefix("http://")
                .ok_or_else(|| "ASSETS_SIGNED_DENIAL_URL".to_owned())?;
            let (authority, path) = match rest.find('/') {
                Some(index) => (&rest[..index], &rest[index..]),
                None => (rest, "/"),
            };
            if authority != self.authority
                || url.bytes().any(|byte| byte <= 0x20 || byte == 0x7f)
                || path.contains('#')
                || path.contains('\\')
            {
                return Err("ASSETS_SIGNED_DENIAL_URL".to_owned());
            }
            let address = std::net::SocketAddr::new(self.connect, self.port);
            let mut stream = std::net::TcpStream::connect_timeout(
                &address,
                std::time::Duration::from_secs(10),
            )
            .map_err(|error| error.to_string())?;
            stream
                .set_read_timeout(Some(std::time::Duration::from_secs(120)))
                .map_err(|error| error.to_string())?;
            stream
                .set_write_timeout(Some(std::time::Duration::from_secs(120)))
                .map_err(|error| error.to_string())?;
            let mut request: Vec<u8> =
                format!("{method} {path} HTTP/1.1\r\nhost: {}\r\n", self.host).into_bytes();
            for (name, value) in headers {
                if name.eq_ignore_ascii_case("host")
                    || name.eq_ignore_ascii_case("content-length")
                    || name.eq_ignore_ascii_case("connection")
                    || name.eq_ignore_ascii_case("transfer-encoding")
                {
                    continue;
                }
                if name.contains(['\r', '\n']) || value.contains(['\r', '\n']) {
                    return Err("ASSETS_SIGNED_DENIAL_HEADER".to_owned());
                }
                request.extend_from_slice(format!("{name}: {value}\r\n").as_bytes());
            }
            request.extend_from_slice(b"connection: close\r\n");
            if let Some(body) = body {
                request.extend_from_slice(format!("content-length: {}\r\n", body.len()).as_bytes());
            }
            request.extend_from_slice(b"\r\n");
            if let Some(body) = body {
                request.extend_from_slice(body.as_bytes());
            }
            stream
                .write_all(&request)
                .map_err(|error| error.to_string())?;
            let mut reader = SignedReader {
                stream,
                buffer: Vec::new(),
                offset: 0,
            };
            let (status, response_headers) = reader.head()?;
            let bytes = reader.body(&response_headers)?;
            let text = String::from_utf8(bytes).map_err(|error| error.to_string())?;
            self.seen.lock().expect("signed seen lock").push((
                method.to_owned(),
                url.to_owned(),
                status,
                text.clone(),
            ));
            Ok(erpx_client::TransportResponse { status, body: text })
        }
    }

    impl erpx_client::Transport for SignedTransport {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<erpx_client::TransportResponse, String> {
            self.call("GET", url, headers, None)
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<erpx_client::TransportResponse, String> {
            self.call("POST", url, headers, Some(body))
        }

        fn patch(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<erpx_client::TransportResponse, String> {
            self.call("PATCH", url, headers, Some(body))
        }
    }

    fn signed_port(
        lease: &SignedLease,
        actor: &SignedActor,
    ) -> (SignedSeen, Arc<dyn AssetsPort>) {
        let seen: SignedSeen = Arc::new(Mutex::new(Vec::new()));
        let transport = SignedTransport {
            authority: lease.authority.clone(),
            connect: lease.connect,
            port: lease.port,
            host: lease.host.clone(),
            seen: seen.clone(),
        };
        let context = erpx_client::Context::new(
            lease.company.clone(),
            actor.assignment.clone(),
            actor.revision,
            actor.version,
            None,
            None,
        )
        .expect("ASSETS_SIGNED_DENIAL_CONTEXT");
        let port: Arc<dyn AssetsPort> = Arc::new(
            erpx_assets_product_ui::port::HttpAssetsPort::new(
                format!("http://{}", lease.authority),
                "acme",
                vec![
                    ("host".to_owned(), lease.host.clone()),
                    ("cookie".to_owned(), actor.cookie.clone()),
                    (
                        "x-erpx-maintenance-presentation".to_owned(),
                        "owned".to_owned(),
                    ),
                ],
                transport,
            )
            .with_context(context),
        );
        (seen, port)
    }

    fn signed_take(seen: &SignedSeen) -> Vec<(String, String, u16, String)> {
        let mut taken = seen.lock().expect("signed seen lock");
        std::mem::take(&mut *taken)
    }

    fn signed_check(entry: &(String, String, u16, String), key: &str, tokens: &[&str]) {
        let (want_status, want_body) = live(key);
        assert_eq!(
            entry.2, want_status,
            "ASSETS_SIGNED_DENIAL_WIRE_STATUS: {key}"
        );
        let got: serde_json::Value = serde_json::from_str(&entry.3)
            .unwrap_or_else(|_| panic!("ASSETS_SIGNED_DENIAL_WIRE_JSON: {key}"));
        let want: serde_json::Value =
            serde_json::from_str(&want_body).expect("live-denied scenario body must parse");
        assert_eq!(got, want, "ASSETS_SIGNED_DENIAL_WIRE_BODY: {key}");
        for token in tokens {
            assert!(
                !entry.3.contains(token),
                "ASSETS_SIGNED_DENIAL_WIRE_LEAK: {key}"
            );
        }
    }

    fn signed_expect(seen: &SignedSeen, fragments: &[(&str, &str)], tokens: &[&str]) {
        let entries = signed_take(seen);
        assert!(!entries.is_empty(), "ASSETS_SIGNED_DENIAL_WIRE_EMPTY");
        for entry in &entries {
            let key = fragments
                .iter()
                .find(|(fragment, _)| entry.1.contains(fragment))
                .map(|(_, key)| *key)
                .unwrap_or_else(|| {
                    panic!("ASSETS_SIGNED_DENIAL_WIRE_URL: {} {}", entry.0, entry.1)
                });
            signed_check(entry, key, tokens);
        }
    }

    fn signed_expect_one(seen: &SignedSeen, fragment: &str, key: &str, tokens: &[&str]) {
        let entries = signed_take(seen);
        let hits: Vec<&(String, String, u16, String)> = entries
            .iter()
            .filter(|entry| entry.1.contains(fragment))
            .collect();
        assert!(
            !hits.is_empty(),
            "ASSETS_SIGNED_DENIAL_WIRE_EMPTY: {fragment}"
        );
        for entry in hits {
            signed_check(entry, key, tokens);
        }
    }

    fn signed_no_leak(rendered: &Rendered, tokens: &[&str]) {
        for token in tokens {
            assert!(!rendered.has(token), "ASSETS_SIGNED_DENIAL_RENDER_LEAK");
        }
    }

    fn signed_positive(lease: &SignedLease, port: &Arc<dyn AssetsPort>) {
        let seed = &lease.seed;
        let asset = render(asset_record_root, props(port.clone(), &seed.asset_id));
        assert!(
            asset.has(&seed.asset_code) && asset.has(&seed.asset_name),
            "ASSETS_SIGNED_DENIAL_POSITIVE_ASSET: {:?}",
            asset.texts
        );
        let work = render(work_record_root, props(port.clone(), &seed.work_id));
        assert!(
            work.has(&seed.work_title),
            "ASSETS_SIGNED_DENIAL_POSITIVE_WORK: {:?}",
            work.texts
        );
        let plan = render(plan_record_root, props(port.clone(), &seed.plan_id));
        assert!(
            plan.has(&seed.plan_title),
            "ASSETS_SIGNED_DENIAL_POSITIVE_PLAN: {:?}",
            plan.texts
        );
        let detail = run(port.get_asset_detail(&seed.asset_id))
            .expect("ASSETS_SIGNED_DENIAL_POSITIVE_DETAIL")
            .expect("ASSETS_SIGNED_DENIAL_POSITIVE_DETAIL_SOME");
        assert_eq!(detail.asset.code, seed.asset_code);
        assert!(
            detail
                .maintenance
                .iter()
                .any(|row| row.id == seed.work_id),
            "ASSETS_SIGNED_DENIAL_POSITIVE_MAINTENANCE: {}",
            detail.maintenance.len()
        );
    }

    fn signed_denied_render(lease: &SignedLease, port: &Arc<dyn AssetsPort>) {
        let seed = &lease.seed;
        let tokens = seed.tokens();
        for rendered in [
            render(asset_record_root, props(port.clone(), &seed.asset_id)),
            render(work_record_root, props(port.clone(), &seed.work_id)),
            render(plan_record_root, props(port.clone(), &seed.plan_id)),
        ] {
            assert!(
                rendered.has(RECORD_UNAVAILABLE_TEXT),
                "ASSETS_SIGNED_DENIAL_RENDER: {:?}",
                rendered.texts
            );
            signed_no_leak(&rendered, &tokens);
        }
        assert_eq!(
            run(port.get_asset_detail(&seed.asset_id))
                .expect_err("ASSETS_SIGNED_DENIAL_ASSET_ERR"),
            AssetsError::Forbidden
        );
        assert_eq!(
            run(port.get_work_detail(&seed.work_id))
                .expect_err("ASSETS_SIGNED_DENIAL_WORK_ERR"),
            AssetsError::Forbidden
        );
        assert_eq!(
            run(port.get_plan_detail(&seed.plan_id))
                .expect_err("ASSETS_SIGNED_DENIAL_PLAN_ERR"),
            AssetsError::Forbidden
        );
    }

    #[test]
    #[ignore = "requires leased PostgreSQL Assets server through ERPX_ASSETS_LIVE_LEASE_FILE with purchase_state active"]
    fn signed_denial_roles_live_pg_renders_without_data() {
        let lease = signed_lease();
        assert_eq!(
            lease.purchase, "active",
            "ASSETS_SIGNED_DENIAL_PHASE_ACTIVE_REQUIRED"
        );
        let tokens = lease.seed.tokens();
        let (_, positive) = signed_port(&lease, &lease.positive);
        signed_positive(&lease, &positive);
        let (seen, port) = signed_port(&lease, &lease.no_records);
        signed_denied_render(&lease, &port);
        signed_expect(
            &seen,
            &[
                ("/maintenance", "no_records_read_maintenance"),
                ("/assets", "no_records_read_assets"),
            ],
            &tokens,
        );
        signed_positive(&lease, &positive);
        let (seen, port) = signed_port(&lease, &lease.no_maintenance);
        let asset = render(asset_record_root, props(port.clone(), &lease.seed.asset_id));
        assert!(
            asset.has(&lease.seed.asset_code) && asset.has(&lease.seed.asset_name),
            "ASSETS_SIGNED_DENIAL_NO_MAINTENANCE_ASSET: {:?}",
            asset.texts
        );
        assert!(
            !asset.has(&lease.seed.work_title) && !asset.has(&lease.seed.plan_title),
            "ASSETS_SIGNED_DENIAL_NO_MAINTENANCE_ASSET_LEAK: {:?}",
            asset.texts
        );
        let detail = run(port.get_asset_detail(&lease.seed.asset_id))
            .expect("ASSETS_SIGNED_DENIAL_NO_MAINTENANCE_DETAIL")
            .expect("ASSETS_SIGNED_DENIAL_NO_MAINTENANCE_DETAIL_SOME");
        assert_eq!(detail.asset.code, lease.seed.asset_code);
        assert!(
            detail.maintenance.is_empty(),
            "ASSETS_SIGNED_DENIAL_NO_MAINTENANCE_PROJECTION: {}",
            detail.maintenance.len()
        );
        let work = render(work_record_root, props(port.clone(), &lease.seed.work_id));
        assert!(
            work.has(RECORD_UNAVAILABLE_TEXT),
            "ASSETS_SIGNED_DENIAL_NO_MAINTENANCE_WORK: {:?}",
            work.texts
        );
        signed_no_leak(&work, &tokens);
        let plan = render(plan_record_root, props(port.clone(), &lease.seed.plan_id));
        assert!(
            plan.has(RECORD_UNAVAILABLE_TEXT),
            "ASSETS_SIGNED_DENIAL_NO_MAINTENANCE_PLAN: {:?}",
            plan.texts
        );
        signed_no_leak(&plan, &tokens);
        assert_eq!(
            run(port.get_work_detail(&lease.seed.work_id))
                .expect_err("ASSETS_SIGNED_DENIAL_NO_MAINTENANCE_WORK_ERR"),
            AssetsError::Forbidden
        );
        assert_eq!(
            run(port.get_plan_detail(&lease.seed.plan_id))
                .expect_err("ASSETS_SIGNED_DENIAL_NO_MAINTENANCE_PLAN_ERR"),
            AssetsError::Forbidden
        );
        signed_expect_one(&seen, "/maintenance", "no_maintenance_maintenance", &tokens);
        signed_positive(&lease, &positive);
        let (_, purchase_port) = signed_port(&lease, &lease.purchase_actor);
        signed_positive(&lease, &purchase_port);
        eprintln!("ASSETS_SIGNED_DENIAL_ROLES_OBSERVED");
    }

    #[test]
    #[ignore = "requires leased PostgreSQL Assets server through ERPX_ASSETS_LIVE_LEASE_FILE with purchase_state inactive and package_mode enforced"]
    fn signed_purchase_required_live_pg_enforced_denies_without_data() {
        let lease = signed_lease();
        assert_eq!(
            lease.purchase, "inactive",
            "ASSETS_SIGNED_DENIAL_PHASE_INACTIVE_REQUIRED"
        );
        assert_eq!(
            lease.mode, "enforced",
            "ASSETS_SIGNED_DENIAL_MODE_ENFORCED_REQUIRED"
        );
        let tokens = lease.seed.tokens();
        let (seen, port) = signed_port(&lease, &lease.purchase_actor);
        signed_denied_render(&lease, &port);
        signed_expect(
            &seen,
            &[
                ("/maintenance", "purchase_required_enforced_maintenance"),
                ("/assets", "purchase_required_enforced_assets"),
            ],
            &tokens,
        );
        let request = CreateRequest {
            branch_id: lease.seed.branch_id.clone(),
            department_id: None,
            code: lease.seed.purchase_code.clone(),
            name: lease.seed.purchase_name.clone(),
            category: "machinery".to_owned(),
            currency: "THB".to_owned(),
            cost: "1250.50".to_owned(),
            acquired_date: "2026-01-15".to_owned(),
            warranty_end: None,
            finance_asset_id: None,
            finance_asset_version: None,
            idempotency_key: lease.seed.purchase_key.clone(),
        };
        assert_eq!(
            run(port.create_asset(&request))
                .expect_err("ASSETS_SIGNED_DENIAL_CREATE_ERR"),
            AssetsError::Forbidden
        );
        let entries = signed_take(&seen);
        assert_eq!(
            entries.len(),
            1,
            "ASSETS_SIGNED_DENIAL_CREATE_COUNT: {entries:?}"
        );
        assert_eq!(entries[0].0, "POST", "ASSETS_SIGNED_DENIAL_CREATE_METHOD");
        signed_check(
            &entries[0],
            "purchase_required_enforced_create",
            &tokens,
        );
        eprintln!("ASSETS_SIGNED_DENIAL_PURCHASE_ENFORCED_OBSERVED");
    }
}

#[test]
fn http_financial_reads_reject_mismatched_company_scope() {
    let mismatch = AssetsError::Unavailable("financial workspace company mismatch".to_owned());
    for (page, detail) in [
        (
            FIN_PAGE.replace(
                "\"workspace\":{\"companyId\":\"co1\"",
                "\"workspace\":{\"companyId\":\"co2\"",
            ),
            FIN_DETAIL.replace(
                "\"workspace\":{\"companyId\":\"co1\"",
                "\"workspace\":{\"companyId\":\"co2\"",
            ),
        ),
        (
            FIN_PAGE.replace(
                "\"prerequisites\":{\"companyId\":\"co1\"",
                "\"prerequisites\":{\"companyId\":\"co2\"",
            ),
            FIN_DETAIL.replace(
                "\"prerequisites\":{\"companyId\":\"co1\"",
                "\"prerequisites\":{\"companyId\":\"co2\"",
            ),
        ),
        (
            FIN_PAGE.replace("\"workspace\":{\"companyId\":\"co1\",", "\"workspace\":{"),
            FIN_DETAIL.replace("\"workspace\":{\"companyId\":\"co1\",", "\"workspace\":{"),
        ),
    ] {
        assert_ne!(page, FIN_PAGE);
        assert_ne!(detail, FIN_DETAIL);
        assert_eq!(
            run(http(Rec::new(200, &page)).list_financial()).expect_err("foreign financial list"),
            mismatch
        );
        assert_eq!(
            run(http(Rec::new(200, &detail)).get_financial_detail("fa1"))
                .expect_err("foreign financial detail"),
            mismatch
        );
    }
    let page = run(http(Rec::new(200, FIN_PAGE)).list_financial()).expect("matching company list");
    assert!(page.available);
    let view = run(http(Rec::new(200, FIN_DETAIL)).get_financial_detail("fa1"))
        .expect("matching company detail")
        .expect("financial detail present");
    assert_eq!(view.detail.id, "fa1");
}

#[test]
fn http_withdraw_doc_rejects_unwithdrawn_receipts() {
    let request = DocWithdraw {
        link_id: "link1".to_owned(),
        reason: "Wrong manual version".to_owned(),
        key: "assets-doc-test-0005".to_owned(),
    };
    let mismatch = AssetsError::Unavailable("document withdrawal receipt mismatch".to_owned());
    for body in [
        r#"{"data":{"linkId":"link1","setId":"set1","sourceId":"src1","sourceState":"available","linkState":"bound","previewAvailable":false,"boundAt":25,"withdrawnAt":null},"context":{}}"#,
        r#"{"data":{"linkId":"link1","setId":"set1","sourceId":"src1","sourceState":"available","linkState":"withdrawn","previewAvailable":false,"boundAt":null,"withdrawnAt":null},"context":{}}"#,
    ] {
        let rec = CmdRec::new(200, body);
        let port = cmd_http(rec.clone());
        assert_eq!(
            run(port.withdraw_doc(&request)).expect_err("unwithdrawn acknowledgement"),
            mismatch
        );
        assert_eq!(rec.calls().len(), 1);
    }
    let rec = CmdRec::new(
        200,
        r#"{"data":{"linkId":"link1","setId":"set1","sourceId":"src1","sourceState":"available","linkState":"withdrawn","previewAvailable":false,"boundAt":null,"withdrawnAt":30},"context":{}}"#,
    );
    let port = cmd_http(rec.clone());
    let status = run(port.withdraw_doc(&request)).expect("withdrawn acknowledgement");
    assert_eq!(status.link_state, "withdrawn");
    assert_eq!(status.withdrawn_at, Some(30));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].1.ends_with("/attachment-links/link1/withdraw"));
    let foreign = CmdRec::new(
        200,
        r#"{"data":{"linkId":"link2","setId":"set1","sourceId":"src1","sourceState":"available","linkState":"withdrawn","previewAvailable":false,"boundAt":null,"withdrawnAt":30},"context":{}}"#,
    );
    assert_eq!(
        run(cmd_http(foreign).withdraw_doc(&request)).expect_err("foreign link acknowledgement"),
        AssetsError::Unavailable("malformed document status row".to_owned())
    );
}

#[test]
fn http_list_plans_rejects_rows_outside_owner_contract() {
    let malformed = AssetsError::Unavailable("malformed plan row".to_owned());
    let valid = plan_row_json();
    for body in [
        valid.replace("\"priority\":\"high\"", "\"priority\":\"urgent\""),
        valid.replace("\"status\":\"draft\"", "\"status\":\"archived\""),
        valid.replace("\"interval_days\":7", "\"interval_days\":0"),
        valid.replace("\"lead_days\":7", "\"lead_days\":-1"),
        valid.replace("\"asset_id\":\"ast1\"", "\"asset_id\":\"\""),
    ] {
        assert_ne!(body, valid);
        let reply = format!("{{\"data\":[{body}],\"context\":{{}}}}");
        assert_eq!(
            run(http(Rec::new(200, &reply)).list_plans()).expect_err("contract violation"),
            malformed
        );
    }
    let rows = vec![valid; 301].join(",");
    let reply = format!("{{\"data\":[{rows}],\"context\":{{}}}}");
    assert_eq!(
        run(http(Rec::new(200, &reply)).list_plans()).expect_err("over-bound plan list"),
        malformed
    );
}
