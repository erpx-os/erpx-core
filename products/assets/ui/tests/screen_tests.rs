use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_assets_product_ui::port::{
    Asset, AssetDetailView, AssetPage, AssetWorkspaceView, AssetsError, AssetsPort,
    ConditionRequest, CreateRequest, FinanceOption, Fut, HttpAssetsPort, LinkFinanceRequest,
    NodeOption, PersonOption, PlaceRequest, RetireRequest, Work, WorkPage,
};
use erpx_assets_product_ui::screens::{
    approve_blocker, asset_rows, condition_blocker, condition_input_error, condition_key,
    create_blocker, create_branches, create_departments, create_finance_options,
    create_input_error, create_key, custody_assets, custody_counts, custody_label, error_line,
    finance_candidate, link_blocker, link_candidates, link_input_error, link_key, money,
    named_detail, place_blocker, place_input_error, place_intent_error, place_key, retire_blocker,
    retire_input_error, retire_key, retire_renewable,
    retryable, scheduled_label, work_rows, Custody,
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
    assert_eq!(rows[0].sub, "AST-1 · Pump · high · open");
    assert_eq!(rows[0].amount, "");
    let found = run(mock.get_work("w1")).expect("work read");
    assert_eq!(found.map(|wrk| wrk.owner), Some("Sam".to_owned()));
    let absent = run(mock.get_work("nope")).expect("missing read");
    assert_eq!(absent, None);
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
    assert_eq!(err, AssetsError::NotFound);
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
    assert_eq!(
        err,
        AssetsError::Invalid("asset id is required".to_owned())
    );
    let err = run(port.get_work("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        AssetsError::Invalid("work id is required".to_owned())
    );
}

#[test]
fn http_generic_404_detail_is_error_not_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    assert_eq!(
        run(port.get_asset("ast9")).expect_err("generic 404 must fail"),
        AssetsError::NotFound
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    assert_eq!(
        run(port.get_work("w9")).expect_err("generic 404 must fail"),
        AssetsError::NotFound
    );
    let port = http(Rec::new(404, "{}"));
    assert_eq!(
        run(port.get_asset("ast9")).expect_err("codeless 404 must fail"),
        AssetsError::NotFound
    );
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
    let port = http(Rec::new(200, r#"{"data":{"canCreate":false},"context":{}}"#));
    assert_eq!(
        run(port.list_assets()).expect_err("missing asset list must fail"),
        AssetsError::Unavailable("missing asset list".to_owned())
    );
    let port = http(Rec::new(200, r#"{"data":{"canCreate":false},"context":{}}"#));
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
    r#"{"data":{"asset":{"id":"ast1","code":"AST-1","name":"Pump","category":"machinery","currency":"THB","cost_minor":186400,"condition":"good","lifecycle_status":"in_service","placement":"Bangkok bay 1","custodian_id":"u1","custodian_name":"Nok","version":3,"can_review":true,"finance_asset_id":null,"finance_asset_version":null},"canCreate":true,"canLinkFinance":true,"people":[{"id":"u1","name":"Nok"}],"financeAssets":[{"id":"fin1","asset_number":"FA-1","name":"Pump FA","currency":"THB","cost_minor":186400,"version":2,"status":"in_service"}],"actorId":"u9","history":[{"action":"retire-request","actor_id":"u9"}]},"context":{}}"#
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
        AssetsError::NotFound
    );
    let port = http(Rec::new(404, "{}"));
    assert_eq!(
        run(port.get_asset_detail("ast9")).expect_err("codeless 404 must fail"),
        AssetsError::NotFound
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
        r#"{"data":{"items":[{"id":"ast1","code":"AST-1","name":"Pump","category":"machinery","currency":"THB","cost_minor":186400,"condition":"good","lifecycle_status":"in_service","placement":null,"custodian_id":"u1","custodian_name":null}],"canCreate":true,"canLinkFinance":false,"nodes":[{"id":"b1","kind":"branch","display_name":"Bangkok","branch_id":null},{"id":"d1","kind":"department","display_name":"Ops","branch_id":"b1"}],"financeAssets":[{"id":"fin1","asset_number":"FA-1","name":"Pump FA","currency":"THB","cost_minor":186400,"version":2,"status":"in_service"}]},"context":{}}"#,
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

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for CmdRec {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log
            .lock()
            .expect("log lock")
            .push(("GET".to_owned(), url.to_owned(), headers.to_vec(), String::new()));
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
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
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
        r#"{{"data":{{"id":"asset-{key}","version":1,"status":"registered"}},"context":{{}}}}"#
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
        r#"{"data":{"id":"asset-other","version":1,"status":"registered"},"context":{}}"#,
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
    assert!(matches!(err, AssetsError::Invalid(ref message) if message.contains("Refresh to load the current record")));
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
        }],
        people: vec![PersonOption {
            id: "u1".to_owned(),
            name: "Nok".to_owned(),
        }],
        actor_id: "u9".to_owned(),
        retire_requester: String::new(),
    }
}

#[test]
fn role_blockers_match_server_permissions() {
    let mut view = sample_detail();
    view.finance_asset_id = "fin1".to_owned();
    assert_eq!(place_blocker(&view), None);
    view.can_create = false;
    assert!(place_blocker(&view).expect("blocker").contains("permission"));
    assert!(condition_blocker(&view).expect("blocker").contains("permission"));
    assert!(retire_blocker(&view).expect("blocker").contains("permission"));
    assert!(approve_blocker(&view).expect("blocker").contains("permission"));
    let mut view = sample_detail();
    view.can_link_finance = false;
    assert!(link_blocker(&view).expect("blocker").contains("permission"));
    let mut view = sample_detail();
    view.asset.condition = "unsafe".to_owned();
    assert!(place_blocker(&view).expect("blocker").contains("unsafe"));
    let mut view = sample_detail();
    view.asset.state = "retired".to_owned();
    assert!(place_blocker(&view).expect("blocker").contains("Only available"));
    assert!(condition_blocker(&view).expect("blocker").contains("retired"));
    assert!(retire_blocker(&view).expect("blocker").contains("cannot be requested"));
    let mut view = sample_detail();
    view.finance_asset_id = "fin1".to_owned();
    view.people.clear();
    assert!(place_blocker(&view).expect("blocker").contains("No active people"));
    let mut view = sample_detail();
    view.finance_asset_id = "fin1".to_owned();
    assert!(link_blocker(&view).expect("blocker").contains("cannot be replaced"));
    let mut view = sample_detail();
    view.finance_options.clear();
    assert!(link_blocker(&view).expect("blocker").contains("No recognized Finance asset"));
}

#[test]
fn place_intent_guard_blocks_changed_retry() {
    let held = PlaceRequest {
        expected_version: 3,
        placement: "Bay 1".to_owned(),
        custodian_id: "u1".to_owned(),
        reason: "Reason ok".to_owned(),
        idempotency_key: place_key("ast1", 3, "Bay 1", "u1", "Reason ok"),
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
fn place_blocker_requires_finance_link_for_cost_bearing_asset() {
    let mut view = sample_detail();
    assert!(
        place_blocker(&view)
            .expect("cost-bearing blocker")
            .contains("Finance asset")
    );
    view.finance_asset_id = "fin1".to_owned();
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
    };
    let mut view = sample_detail();
    view.finance_options = vec![
        fin("fin1", "THB", 186_400, "in_service"),
        fin("fin2", "USD", 186_400, "in_service"),
        fin("fin3", "THB", 1, "in_service"),
        fin("fin4", "THB", 186_400, "retired"),
        fin("fin5", "THB", 186_400, "draft"),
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
    assert!(approve_blocker(&view).expect("not pending").contains("not awaiting review"));
    view.asset.state = "retirement_pending".to_owned();
    view.retire_requester = "u2".to_owned();
    assert_eq!(approve_blocker(&view), None);
    assert!(retire_blocker(&view).expect("requester only").contains("original retirement requester"));
    view.retire_requester = "u9".to_owned();
    assert!(retire_renewable(&view));
    assert_eq!(retire_blocker(&view), None);
    assert!(approve_blocker(&view).expect("self approval").contains("different reviewer"));
    view.can_review = false;
    assert!(approve_blocker(&view).expect("review permission").contains("review retirements"));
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
            "b1", "AST-9", "Compressor", "machinery", "THB", "10.00", "2026-01-15", "", "", 0
        ),
        None
    );
    assert!(create_input_error(
        "", "AST-9", "Compressor", "machinery", "THB", "10.00", "2026-01-15", "", "", 0
    )
    .is_some());
    assert_eq!(
        place_key("ast1", 3, "Bay 1", "u1", "Reason ok"),
        place_key("ast1", 3, "Bay 1", "u1", "Reason ok")
    );
    assert_ne!(
        place_key("ast1", 3, "Bay 1", "u1", "Reason ok"),
        place_key("ast1", 3, "Bay 2", "u1", "Reason ok")
    );
    for (key, prefix) in [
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
            },
            FinanceOption {
                id: "fin2".to_owned(),
                asset_number: "FA-2".to_owned(),
                name: "Old FA".to_owned(),
                currency: "THB".to_owned(),
                cost_minor: 1,
                version: 1,
                status: "retired".to_owned(),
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
    assert!(create_blocker(&denied).expect("blocker").contains("permission"));
    denied.can_create = true;
    denied.nodes.clear();
    assert!(create_blocker(&denied).expect("blocker").contains("No branch"));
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
    assert_eq!(
        header(sent, "x-erpx-context-assignment-version"),
        Some("5")
    );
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
    let port_a = HttpAssetsPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![],
        rec_a.clone(),
    )
    .with_context(
        Context::new("co-a", "asg-a", 1, 1, Some("bkk".to_owned()), None).expect("context a"),
    );
    let port_b = HttpAssetsPort::new(
        "http://127.0.0.1:4100",
        "northstar",
        vec![],
        rec_b.clone(),
    )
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
    assert_eq!(header(&sent_b.2, "x-erpx-workspace-department"), Some("ops"));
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
