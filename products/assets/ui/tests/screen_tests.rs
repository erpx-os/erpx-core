use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_assets_product_ui::port::{
    Asset, AssetPage, AssetsError, AssetsPort, Fut, HttpAssetsPort, Work, WorkPage,
};
use erpx_assets_product_ui::screens::{asset_rows, error_line, money, retryable, work_rows};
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
fn http_unauthorized_maps_to_error() {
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
    let err = run(port.get_work("w1")).expect_err("must be unauthorized");
    assert_eq!(err, AssetsError::Unauthorized);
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
        AssetsError::Unauthorized
    );
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    assert_eq!(
        run(port.list_work()).expect_err("denied work list must fail"),
        AssetsError::Unauthorized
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
        AssetsError::Unauthorized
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
        AssetsError::Unauthorized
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
        AssetsError::Unauthorized
    );
    let port = http(Rec::down("connection refused"));
    assert_eq!(
        run(port.get_workspace()).expect_err("down workspace must fail"),
        AssetsError::Unavailable("connection refused".to_owned())
    );
}
