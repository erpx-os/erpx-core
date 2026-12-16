use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Context, Transport, TransportResponse};
use erpx_legal_product_ui::port::{
    Fut, HttpLegalPort, LegalDetail, LegalError, LegalPort, LegalRecord, RecordPage,
};
use erpx_legal_product_ui::screens::{
    Pick, error_line, find_record, pick_record, record_rows, retryable,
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
        Err("post is not used by reads".to_owned())
    }
}

fn sample_record(id: &str, kind: &str, title: &str) -> LegalRecord {
    LegalRecord {
        id: id.to_owned(),
        kind: kind.to_owned(),
        title: title.to_owned(),
        description: "Description".to_owned(),
        classification: "confidential".to_owned(),
        jurisdiction: "TH".to_owned(),
        priority: "high".to_owned(),
        due_date: "2026-01-31".to_owned(),
        owner_id: "u1".to_owned(),
        state: "active".to_owned(),
    }
}

struct Mock {
    requests: Vec<LegalRecord>,
    contracts: Vec<LegalRecord>,
    fail: Option<LegalError>,
}

impl Mock {
    fn sample() -> Self {
        Self {
            requests: vec![sample_record("r1", "request", "Review NDA")],
            contracts: vec![sample_record("c1", "contract", "MSA Acme")],
            fail: None,
        }
    }

    fn page(items: Vec<LegalRecord>) -> RecordPage {
        RecordPage {
            total: items.len() as i64,
            items,
            page: 1,
            has_more: false,
        }
    }
}

impl LegalPort for Mock {
    fn list_requests<'a>(&'a self, _page: i64) -> Fut<'a, RecordPage> {
        let page = Self::page(self.requests.clone());
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_request<'a>(&'a self, id: &'a str) -> Fut<'a, Option<LegalDetail>> {
        let found = self
            .requests
            .iter()
            .find(|rec| rec.id == id)
            .map(|record| LegalDetail {
                record: record.clone(),
                doc_count: 1,
                event_count: 2,
                comment_count: 0,
            });
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_contracts<'a>(&'a self, _page: i64) -> Fut<'a, RecordPage> {
        let page = Self::page(self.contracts.clone());
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_contract<'a>(&'a self, id: &'a str) -> Fut<'a, Option<LegalDetail>> {
        let found = self
            .contracts
            .iter()
            .find(|rec| rec.id == id)
            .map(|record| LegalDetail {
                record: record.clone(),
                doc_count: 0,
                event_count: 1,
                comment_count: 3,
            });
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
fn mock_request_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_requests(1)).expect("request page");
    let rows = record_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Review NDA");
    assert_eq!(rows[0].sub, "active · high");
    assert_eq!(rows[0].amount, "2026-01-31");
    assert_eq!(pick_record(&page, "r1"), Pick::Show("r1".to_owned()));
    assert_eq!(
        pick_record(&page, "gone"),
        Pick::Missing("gone".to_owned())
    );
    let found = run(mock.get_request("r1")).expect("request read");
    assert_eq!(
        found.map(|detail| detail.record.title),
        Some("Review NDA".to_owned())
    );
    let absent = run(mock.get_request("gone")).expect("missing read");
    assert_eq!(absent, None);
    assert!(find_record(&page, "r1").is_some());
}

#[test]
fn mock_contract_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_contracts(1)).expect("contract page");
    let rows = record_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "MSA Acme");
    assert_eq!(pick_record(&page, "c1"), Pick::Show("c1".to_owned()));
    assert_eq!(pick_record(&page, "nope"), Pick::Missing("nope".to_owned()));
    let found = run(mock.get_contract("c1")).expect("contract read");
    assert_eq!(
        found.map(|detail| detail.comment_count),
        Some(3)
    );
}

#[test]
fn empty_pages_have_no_rows() {
    let page = RecordPage {
        items: Vec::new(),
        total: 0,
        page: 1,
        has_more: false,
    };
    assert!(record_rows(&page).is_empty());
    assert_eq!(pick_record(&page, "x"), Pick::Missing("x".to_owned()));
}

#[test]
fn error_lines_and_retry_flags() {
    assert!(error_line(&LegalError::Unauthorized).contains("Sign-in required"));
    assert!(retryable(&LegalError::Unauthorized));
    assert_eq!(
        error_line(&LegalError::NotFound),
        "That record was not found."
    );
    assert!(!retryable(&LegalError::NotFound));
    assert_eq!(
        error_line(&LegalError::Unavailable("down".to_owned())),
        "down"
    );
    assert!(retryable(&LegalError::Unavailable("down".to_owned())));
    assert!(!retryable(&LegalError::Invalid("bad".to_owned())));
}

#[test]
fn mock_failure_surfaces_error() {
    let mut mock = Mock::sample();
    mock.fail = Some(LegalError::Unavailable("down".to_owned()));
    let err = run(mock.list_contracts(1)).expect_err("page must fail");
    assert_eq!(err, LegalError::Unavailable("down".to_owned()));
}

fn ctx() -> Context {
    Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context")
}

fn http(transport: Rec) -> HttpLegalPort<Rec> {
    HttpLegalPort::new(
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
fn http_list_requests_request_shape() {
    let rec = Rec::new(
        200,
        r#"{"data":{"records":[],"total":0,"page":1,"counts":[],"enabled":true,"can_edit":false,"can_hold":false,"can_release_hold":false,"can_share":false},"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_requests(2)).expect("page");
    assert!(page.items.is_empty());
    assert_eq!(page.page, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/legal/records?kind=request&page=2"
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
fn http_list_contracts_parse_page() {
    let rec = Rec::new(
        200,
        r#"{"data":{"records":[{"id":"c1","kind":"contract","title":"MSA Acme","description":"d","classification":"confidential","jurisdiction":"TH","priority":"high","due_date":"2026-01-31","owner_id":"u1","state":"active","version":2}],"total":31,"page":1,"counts":[{"state":"active","count":31}],"enabled":true,"can_edit":true,"can_hold":false,"can_release_hold":false,"can_share":false},"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_contracts(1)).expect("page");
    assert_eq!(page.total, 31);
    assert!(page.has_more);
    assert_eq!(page.items.len(), 1);
    let rec_row = &page.items[0];
    assert_eq!(rec_row.id, "c1");
    assert_eq!(rec_row.kind, "contract");
    assert_eq!(rec_row.title, "MSA Acme");
    assert_eq!(rec_row.state, "active");
    assert_eq!(rec_row.due_date, "2026-01-31");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/legal/records?kind=contract&page=1"
    );
}

#[test]
fn http_get_request_parse_detail() {
    let rec = Rec::new(
        200,
        r#"{"data":{"item":{"id":"r1","kind":"request","title":"Review NDA","description":"d","classification":"confidential","jurisdiction":"TH","priority":"high","due_date":null,"owner_id":"u1","state":"draft"},"documents":[{"id":"d1"},{"id":"d2"}],"events":[{"id":"e1"}],"members":[],"holds":[],"links":[],"comments":[{"id":"cm1"}],"envelopes":[],"shares":[],"submissions":[],"access":[],"can_edit":true,"can_hold":false,"can_release_hold":false,"can_share":false},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_request("r1")).expect("request");
    let detail = got.expect("some detail");
    assert_eq!(detail.record.title, "Review NDA");
    assert_eq!(detail.record.due_date, "");
    assert_eq!(detail.doc_count, 2);
    assert_eq!(detail.event_count, 1);
    assert_eq!(detail.comment_count, 1);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/legal/records/r1"
    );
}

#[test]
fn http_get_contract_kind_mismatch_is_none() {
    let rec = Rec::new(
        200,
        r#"{"data":{"item":{"id":"r1","kind":"request","title":"Review NDA","description":"d","classification":"confidential","jurisdiction":"TH","priority":"high","due_date":"2026-01-31","owner_id":"u1","state":"draft"},"documents":[],"events":[],"comments":[]},"context":{}}"#,
    );
    let port = http(rec);
    assert_eq!(run(port.get_contract("r1")).expect("read"), None);
}

#[test]
fn http_unauthorized_maps_to_error() {
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.list_requests(1)).expect_err("must be unauthorized");
    assert_eq!(err, LegalError::Unauthorized);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.get_contract("c1")).expect_err("must be unauthorized");
    assert_eq!(err, LegalError::Unauthorized);
}

#[test]
fn http_not_found_detail_is_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"LEGAL_NOT_FOUND","message":"Legal record is unavailable in your current scope."}}"#,
    ));
    assert_eq!(run(port.get_request("r9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"LEGAL_NOT_FOUND","message":"Legal record is unavailable in your current scope."}}"#,
    ));
    assert_eq!(run(port.get_contract("c9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"gone"}}"#,
    ));
    let err = run(port.list_contracts(1)).expect_err("list 404 must fail");
    assert_eq!(err, LegalError::NotFound);
}

#[test]
fn http_unavailable_on_transport_and_server_errors() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_contracts(1)).expect_err("must be unavailable");
    assert_eq!(
        err,
        LegalError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"LEGAL_READ_UNAVAILABLE","message":"The Legal register is unavailable."}}"#,
    ));
    let err = run(port.list_requests(1)).expect_err("must be unavailable");
    assert_eq!(
        err,
        LegalError::Unavailable("The Legal register is unavailable.".to_owned())
    );
}

#[test]
fn http_validation_errors_stay_local() {
    let rec = Rec::new(200, "{}");
    let port = HttpLegalPort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    let err = run(port.list_requests(1)).expect_err("empty slug must fail");
    assert_eq!(
        err,
        LegalError::Invalid("holding slug is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = http(Rec::new(200, "{}"));
    let err = run(port.list_requests(0)).expect_err("page zero must fail");
    assert_eq!(
        err,
        LegalError::Invalid("page must be at least 1".to_owned())
    );
    let err = run(port.get_request("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        LegalError::Invalid("record id is required".to_owned())
    );
    let err = run(port.get_contract("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        LegalError::Invalid("record id is required".to_owned())
    );
}

#[test]
fn http_list_missing_records_is_unavailable_not_empty() {
    let rec = Rec::new(
        200,
        r#"{"data":{"total":0,"page":1,"counts":[],"enabled":true,"can_edit":false,"can_hold":false,"can_release_hold":false,"can_share":false},"context":{}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.list_requests(1)).expect_err("missing records must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("missing records in Legal response".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let port = http(Rec::new(
        200,
        r#"{"data":{"records":{},"total":0,"page":1},"context":{}}"#,
    ));
    let err = run(port.list_contracts(1)).expect_err("non-array records must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("missing records in Legal response".to_owned())
    );
}

#[test]
fn http_list_missing_scalars_is_unavailable_not_defaulted() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"records":[],"page":1},"context":{}}"#,
    ));
    let err = run(port.list_requests(1)).expect_err("missing total must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("missing total in Legal response".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"records":[],"total":0},"context":{}}"#,
    ));
    let err = run(port.list_contracts(1)).expect_err("missing page must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("missing page in Legal response".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"records":[],"total":"0","page":1},"context":{}}"#,
    ));
    let err = run(port.list_requests(1)).expect_err("string total must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("missing total in Legal response".to_owned())
    );
}

#[test]
fn http_list_malformed_rows_are_unavailable() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"records":[{"kind":"request","title":"Review NDA","description":"d","classification":"confidential","jurisdiction":"TH","priority":"high","due_date":"2026-01-31","owner_id":"u1","state":"draft"}],"total":1,"page":1},"context":{}}"#,
    ));
    let err = run(port.list_requests(1)).expect_err("row without id must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("malformed record row in Legal response".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"records":[{"id":"c1","kind":"contract","title":7,"description":"d","classification":"confidential","jurisdiction":"TH","priority":"high","due_date":"2026-01-31","owner_id":"u1","state":"active"}],"total":1,"page":1},"context":{}}"#,
    ));
    let err = run(port.list_contracts(1)).expect_err("numeric title must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("malformed record row in Legal response".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"records":[{"id":"r1","kind":"request","title":"Review NDA","description":"d","classification":"confidential","jurisdiction":"TH","priority":"high","due_date":9,"owner_id":"u1","state":"draft"}],"total":1,"page":1},"context":{}}"#,
    ));
    let err = run(port.list_requests(1)).expect_err("numeric due_date must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("malformed record row in Legal response".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"records":[{"id":"c1","kind":"contract","title":"MSA Acme","description":"d","classification":"confidential","jurisdiction":"TH","priority":"high","due_date":"2026-01-31","owner_id":"u1","status":"active"}],"total":1,"page":1},"context":{}}"#,
    ));
    let err = run(port.list_contracts(1)).expect_err("status without state must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("malformed record row in Legal response".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"records":[{"id":"r1","kind":"request","title":"Review NDA","description":"d","classification":"confidential","jurisdiction":"TH","priority":"high","due_date":"2026-01-31","owner_id":"u1","state":"draft"}],"total":1,"page":1},"context":{}}"#,
    ));
    let err = run(port.list_contracts(1)).expect_err("wrong-kind row must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("malformed record row in Legal response".to_owned())
    );
}

#[test]
fn http_get_missing_item_is_unavailable_not_none() {
    let rec = Rec::new(
        200,
        r#"{"data":{"documents":[],"events":[],"members":[],"holds":[],"links":[],"comments":[],"envelopes":[],"shares":[],"submissions":[],"access":[],"can_edit":true,"can_hold":false,"can_release_hold":false,"can_share":false},"context":{}}"#,
    );
    let port = http(rec.clone());
    let err = run(port.get_request("r1")).expect_err("missing item must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("missing item in Legal response".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let port = http(Rec::new(
        200,
        r#"{"data":{"documents":[],"events":[],"comments":[]},"context":{}}"#,
    ));
    let err = run(port.get_contract("c1")).expect_err("missing item must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("missing item in Legal response".to_owned())
    );
}

#[test]
fn http_get_malformed_item_is_unavailable_not_none() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"item":{"kind":"request","title":"Review NDA","description":"d","classification":"confidential","jurisdiction":"TH","priority":"high","due_date":null,"owner_id":"u1","state":"draft"},"documents":[],"events":[],"comments":[]},"context":{}}"#,
    ));
    let err = run(port.get_request("r1")).expect_err("item without id must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("malformed record row in Legal response".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"item":{"id":"c1","kind":"contract","description":"d","classification":"confidential","jurisdiction":"TH","priority":"high","due_date":"2026-01-31","owner_id":"u1","state":"active"},"documents":[],"events":[],"comments":[]},"context":{}}"#,
    ));
    let err = run(port.get_contract("c1")).expect_err("item without title must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("malformed record row in Legal response".to_owned())
    );
}

#[test]
fn http_get_missing_collections_is_unavailable_not_zero() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"item":{"id":"r1","kind":"request","title":"Review NDA","description":"d","classification":"confidential","jurisdiction":"TH","priority":"high","due_date":null,"owner_id":"u1","state":"draft"},"events":[],"comments":[]},"context":{}}"#,
    ));
    let err = run(port.get_request("r1")).expect_err("missing documents must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("missing documents in Legal response".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"item":{"id":"c1","kind":"contract","title":"MSA Acme","description":"d","classification":"confidential","jurisdiction":"TH","priority":"high","due_date":"2026-01-31","owner_id":"u1","state":"active"},"documents":{},"events":[],"comments":[]},"context":{}}"#,
    ));
    let err = run(port.get_contract("c1")).expect_err("non-array documents must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("missing documents in Legal response".to_owned())
    );
    let port = http(Rec::new(
        200,
        r#"{"data":{"item":{"id":"r2","kind":"request","title":"Review NDA","description":"d","classification":"confidential","jurisdiction":"TH","priority":"high","due_date":null,"owner_id":"u1","state":"draft"},"documents":[],"events":[],"comments":[]},"context":{}}"#,
    ));
    let err = run(port.get_request("r1")).expect_err("id mismatch must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("record id mismatch in Legal response".to_owned())
    );
}

#[test]
fn http_get_generic_not_found_is_error_not_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    let err = run(port.get_request("r1")).expect_err("generic 404 must fail");
    assert_eq!(err, LegalError::NotFound);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    let err = run(port.get_contract("c1")).expect_err("generic 404 must fail");
    assert_eq!(err, LegalError::NotFound);
    let port = http(Rec::new(404, r#"{"error":{"message":"Not found."}}"#));
    let err = run(port.get_request("r1")).expect_err("codeless 404 must fail");
    assert_eq!(err, LegalError::NotFound);
}

#[test]
fn http_get_denied_and_transport_stay_errors() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
    ));
    let err = run(port.get_request("r1")).expect_err("denied detail must fail");
    assert_eq!(err, LegalError::Unauthorized);
    let err = run(port.get_contract("c1")).expect_err("denied detail must fail");
    assert_eq!(err, LegalError::Unauthorized);
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_request("r1")).expect_err("transport must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("connection refused".to_owned())
    );
    let err = run(port.get_contract("c1")).expect_err("transport must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("connection refused".to_owned())
    );
}
