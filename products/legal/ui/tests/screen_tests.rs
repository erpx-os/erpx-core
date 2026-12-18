use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::wire::valid_command_key;
use erpx_client::{Context, Transport, TransportResponse};
use erpx_legal_product_ui::port::{
    Fut, HttpLegalPort, KINDS, LegalDetail, LegalError, LegalPort, LegalRecord, RELATIONS,
    RecordFacts, RecordPage, assign_key, checked_name, checked_owner, checked_reason,
    checked_target, checked_text, comment_key, doc_key, hold_key, link_key, transition_key,
    valid_relation,
};
use erpx_legal_product_ui::screens::{board_kind, error_line, kind_title, record_rows, retryable};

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
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            format!("PATCH {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        Err("patch is not used by reads".to_owned())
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
    fn list_kind<'a>(&'a self, kind: &'a str, _page: i64) -> Fut<'a, RecordPage> {
        let items = match kind {
            "request" => self.requests.clone(),
            "contract" => self.contracts.clone(),
            _ => Vec::new(),
        };
        let page = Self::page(items);
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_kind<'a>(&'a self, kind: &'a str, id: &'a str) -> Fut<'a, Option<LegalDetail>> {
        let found = self
            .requests
            .iter()
            .chain(self.contracts.iter())
            .find(|rec| rec.kind == kind && rec.id == id)
            .map(|record| {
                let (doc_count, event_count, comment_count) = if record.kind == "contract" {
                    (0, 1, 3)
                } else {
                    (1, 2, 0)
                };
                LegalDetail {
                    record: record.clone(),
                    doc_count,
                    event_count,
                    comment_count,
                }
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
fn mock_request_list_then_by_id_record() {
    let mock = Mock::sample();
    let page = run(mock.list_requests(1)).expect("request page");
    let rows = record_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Review NDA");
    assert_eq!(rows[0].sub, "active · high");
    assert_eq!(rows[0].amount, "2026-01-31");
    let found = run(mock.get_kind("request", "r1")).expect("request read");
    assert_eq!(
        found.map(|detail| detail.record.title),
        Some("Review NDA".to_owned())
    );
    let bridged = run(mock.get_request("r1")).expect("request bridge read");
    assert_eq!(
        bridged.map(|detail| detail.record.title),
        Some("Review NDA".to_owned())
    );
    let absent = run(mock.get_kind("request", "gone")).expect("missing read");
    assert_eq!(absent, None);
    let wrong_kind = run(mock.get_kind("contract", "r1")).expect("wrong kind read");
    assert_eq!(wrong_kind, None);
}

#[test]
fn mock_contract_list_then_by_id_record() {
    let mock = Mock::sample();
    let page = run(mock.list_contracts(1)).expect("contract page");
    let rows = record_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "MSA Acme");
    let found = run(mock.get_kind("contract", "c1")).expect("contract read");
    assert_eq!(found.map(|detail| detail.comment_count), Some(3));
    let absent = run(mock.get_kind("contract", "nope")).expect("missing read");
    assert_eq!(absent, None);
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
    let mock = Mock {
        requests: Vec::new(),
        contracts: Vec::new(),
        fail: None,
    };
    assert_eq!(run(mock.get_kind("matter", "x")).expect("missing read"), None);
}

#[test]
fn error_lines_and_retry_flags() {
    assert!(error_line(&LegalError::Unauthorized).contains("Sign-in required"));
    assert!(retryable(&LegalError::Unauthorized));
    assert!(error_line(&LegalError::Forbidden).contains("does not include Legal"));
    assert!(!error_line(&LegalError::Forbidden).contains("Sign-in required"));
    assert!(!retryable(&LegalError::Forbidden));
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
    let err = run(port.get_contract("c1")).expect_err("must be forbidden");
    assert_eq!(err, LegalError::Forbidden);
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
    assert_eq!(err, LegalError::Forbidden);
    let err = run(port.get_contract("c1")).expect_err("denied detail must fail");
    assert_eq!(err, LegalError::Forbidden);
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

#[derive(Clone)]
struct Map {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
    by: Arc<HashMap<String, (u16, String)>>,
}

impl Map {
    fn new(pairs: &[(&str, u16, &str)]) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            by: Arc::new(
                pairs
                    .iter()
                    .map(|(url, status, body)| {
                        ((*url).to_owned(), (*status, (*body).to_owned()))
                    })
                    .collect(),
            ),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for Map {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        match self.by.get(url) {
            Some((status, body)) => Ok(TransportResponse {
                status: *status,
                body: body.clone(),
            }),
            None => Ok(TransportResponse {
                status: 404,
                body: r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#.to_owned(),
            }),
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
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            format!("PATCH {body}"),
            url.to_owned(),
            headers.to_vec(),
        ));
        Err("patch is not used by reads".to_owned())
    }
}

fn http_map(map: Map) -> HttpLegalPort<Map> {
    HttpLegalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        map,
    )
    .with_context(ctx())
}

const ROW_T: &str = r#"{"id":"%id%","kind":"%kind%","title":"Title %id%","description":"d","classification":"confidential","jurisdiction":"TH","priority":"high","due_date":"2026-01-31","owner_id":"u1","state":"%state%","version":2}"#;
const DET_T: &str = r#"{"data":{"item":%row%,"documents":[{"id":"d1"}],"events":[{"id":"e1"},{"id":"e2"}],"comments":[{"id":"c1"},{"id":"c2"},{"id":"c3"}],"can_edit":true,"can_hold":true},"context":{}}"#;
const LIST_T: &str =
    r#"{"data":{"records":[%row%],"total":%total%,"page":%page%},"context":{}}"#;

fn row(kind: &str, id: &str, state: &str) -> String {
    ROW_T.replace("%kind%", kind)
        .replace("%id%", id)
        .replace("%state%", state)
}

fn det(kind: &str, id: &str, state: &str) -> String {
    DET_T.replace("%row%", &row(kind, id, state))
}

fn listb(kind: &str, id: &str, state: &str, total: i64, page: i64) -> String {
    LIST_T.replace("%row%", &row(kind, id, state))
        .replace("%total%", &total.to_string())
        .replace("%page%", &page.to_string())
}

fn api(suffix: &str) -> String {
    format!("http://127.0.0.1:4100/api/v1/holdings/acme/legal{suffix}")
}

fn other(kind: &str) -> &'static str {
    KINDS
        .iter()
        .copied()
        .find(|seen| *seen != kind)
        .expect("other kind")
}

#[test]
fn http_by_id_detail_is_not_bounded_list() {
    let list_url = api("/records?kind=matter&page=1");
    let det_url = api("/records/m1");
    let map = Map::new(&[
        (list_url.as_str(), 200, &listb("matter", "other", "active", 1, 1)),
        (det_url.as_str(), 200, &det("matter", "m1", "active")),
    ]);
    let port = http_map(map.clone());
    let page = run(port.list_kind("matter", 1)).expect("matter page");
    assert_eq!(page.items[0].id, "other");
    let detail = run(port.get_kind("matter", "m1"))
        .expect("by-id read")
        .expect("some detail");
    assert_eq!(detail.record.title, "Title m1");
    assert_eq!(detail.doc_count, 1);
    assert_eq!(detail.event_count, 2);
    assert_eq!(detail.comment_count, 3);
    let calls = map.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].1, list_url);
    assert_eq!(calls[1].1, det_url);
    let solo = Map::new(&[(det_url.as_str(), 200, &det("matter", "m1", "active"))]);
    let port = http_map(solo.clone());
    assert!(run(port.get_kind("matter", "m1"))
        .expect("by-id read")
        .is_some());
    let calls = solo.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].1, det_url);
}

#[test]
fn http_list_every_kind_request_shape() {
    for kind in KINDS {
        let rec = Rec::new(200, &listb(kind, "x1", "active", 61, 2));
        let port = http(rec.clone());
        let page = run(port.list_kind(kind, 2)).expect("kind page");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].kind, kind);
        assert_eq!(page.items[0].id, "x1");
        assert_eq!(page.total, 61);
        assert!(page.has_more);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].1, api(&format!("/records?kind={kind}&page=2")));
        let rec = Rec::new(200, &listb(other(kind), "x1", "active", 1, 1));
        let port = http(rec);
        let err = run(port.list_kind(kind, 1)).expect_err("wrong-kind row must fail");
        assert_eq!(
            err,
            LegalError::Unavailable("malformed record row in Legal response".to_owned())
        );
    }
}

#[test]
fn http_get_every_kind_by_id_and_errors() {
    for kind in KINDS {
        let rec = Rec::new(200, &det(kind, "x1", "active"));
        let port = http(rec.clone());
        let detail = run(port.get_kind(kind, "x1"))
            .expect("by-id read")
            .expect("some detail");
        assert_eq!(detail.record.kind, kind);
        assert_eq!(detail.doc_count, 1);
        assert_eq!(detail.event_count, 2);
        assert_eq!(detail.comment_count, 3);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].1, api("/records/x1"));
        let port = http(Rec::new(200, &det(other(kind), "x1", "active")));
        assert_eq!(run(port.get_kind(kind, "x1")).expect("kind mismatch"), None);
        let port = http(Rec::new(200, &det(kind, "x2", "active")));
        let err = run(port.get_kind(kind, "x1")).expect_err("id mismatch must fail");
        assert_eq!(
            err,
            LegalError::Unavailable("record id mismatch in Legal response".to_owned())
        );
        let port = http(Rec::new(
            404,
            r#"{"error":{"code":"LEGAL_NOT_FOUND","message":"Legal record is unavailable in your current scope."}}"#,
        ));
        assert_eq!(run(port.get_kind(kind, "x1")).expect("not found"), None);
        let port = http(Rec::new(
            404,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
        ));
        let err = run(port.get_kind(kind, "x1")).expect_err("generic 404 must fail");
        assert_eq!(err, LegalError::NotFound);
        let port = http(Rec::new(
            403,
            r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
        ));
        let err = run(port.get_kind(kind, "x1")).expect_err("denied detail must fail");
        assert_eq!(err, LegalError::Forbidden);
        let port = http(Rec::down("connection refused"));
        let err = run(port.get_kind(kind, "x1")).expect_err("transport must fail");
        assert_eq!(
            err,
            LegalError::Unavailable("connection refused".to_owned())
        );
    }
}

#[test]
fn http_facts_every_kind_by_id_and_errors() {
    for kind in KINDS {
        let rec = Rec::new(200, &det(kind, "x1", "active"));
        let port = http(rec.clone());
        let facts = run(port.facts_kind(kind, "x1"))
            .expect("facts read")
            .expect("some facts");
        assert_eq!(
            facts,
            RecordFacts {
                id: "x1".to_owned(),
                version: 2,
                state: "active".to_owned(),
                can_edit: true,
                can_hold: true,
            }
        );
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].1, api("/records/x1"));
        let port = http(Rec::new(200, &det(other(kind), "x1", "active")));
        assert_eq!(run(port.facts_kind(kind, "x1")).expect("kind mismatch"), None);
        let port = http(Rec::new(
            404,
            r#"{"error":{"code":"LEGAL_NOT_FOUND","message":"Legal record is unavailable in your current scope."}}"#,
        ));
        assert_eq!(run(port.facts_kind(kind, "x1")).expect("not found"), None);
        let port = http(Rec::new(
            403,
            r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
        ));
        let err = run(port.facts_kind(kind, "x1")).expect_err("denied facts must fail");
        assert_eq!(err, LegalError::Forbidden);
        let port = http(Rec::down("connection refused"));
        let err = run(port.facts_kind(kind, "x1")).expect_err("transport must fail");
        assert_eq!(
            err,
            LegalError::Unavailable("connection refused".to_owned())
        );
        let body = det(kind, "x1", "active").replace(",\"version\":2", "");
        let port = http(Rec::new(200, &body));
        let err = run(port.facts_kind(kind, "x1")).expect_err("missing version must fail");
        assert_eq!(
            err,
            LegalError::Unavailable("missing version in Legal response".to_owned())
        );
        let body = det(kind, "x1", "active").replace(",\"can_edit\":true", "");
        let port = http(Rec::new(200, &body));
        let err = run(port.facts_kind(kind, "x1")).expect_err("missing can_edit must fail");
        assert_eq!(
            err,
            LegalError::Unavailable("missing can_edit in Legal response".to_owned())
        );
        let body = det(kind, "x1", "active").replace(",\"can_hold\":true", "");
        let port = http(Rec::new(200, &body));
        let err = run(port.facts_kind(kind, "x1")).expect_err("missing can_hold must fail");
        assert_eq!(
            err,
            LegalError::Unavailable("missing can_hold in Legal response".to_owned())
        );
    }
}

#[test]
fn http_filtered_contracts_use_server_state() {
    for state in ["active", "expired", "terminated"] {
        let rec = Rec::new(200, &listb("contract", "c1", state, 5, 2));
        let port = http(rec.clone());
        let page = run(port.list_filtered("contract", 2, state)).expect("filtered page");
        assert_eq!(page.items[0].state, state);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].1,
            api(&format!("/records?kind=contract&page=2&state={state}"))
        );
    }
    let rec = Rec::new(200, &listb("contract", "c1", "active", 1, 1));
    let port = http(rec.clone());
    let err = run(port.list_filtered("contract", 1, "expired")).expect_err("state mismatch");
    assert_eq!(
        err,
        LegalError::Unavailable("malformed record row in Legal response".to_owned())
    );
    assert_eq!(rec.calls()[0].1, api("/records?kind=contract&page=1&state=expired"));
    let rec = Rec::new(200, &listb("contract", "c1", "active", 1, 1));
    let port = http(rec.clone());
    assert!(run(port.list_filtered("contract", 1, "")).is_ok());
    assert_eq!(rec.calls()[0].1, api("/records?kind=contract&page=1"));
}

#[test]
fn http_kind_read_validation_stays_local() {
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let err = run(port.list_kind("bogus", 1)).expect_err("bad kind must fail");
    assert_eq!(
        err,
        LegalError::Invalid("unsupported legal kind: bogus".to_owned())
    );
    let err = run(port.get_kind("bogus", "x1")).expect_err("bad kind must fail");
    assert_eq!(
        err,
        LegalError::Invalid("unsupported legal kind: bogus".to_owned())
    );
    let err = run(port.facts_kind("bogus", "x1")).expect_err("bad kind must fail");
    assert_eq!(
        err,
        LegalError::Invalid("unsupported legal kind: bogus".to_owned())
    );
    let err = run(port.list_filtered("bogus", 1, "active")).expect_err("bad kind must fail");
    assert_eq!(
        err,
        LegalError::Invalid("unsupported legal kind: bogus".to_owned())
    );
    let err = run(port.get_kind("matter", "")).expect_err("empty id must fail");
    assert_eq!(
        err,
        LegalError::Invalid("record id is required".to_owned())
    );
    let long = "a".repeat(201);
    let err = run(port.get_kind("matter", &long)).expect_err("long id must fail");
    assert_eq!(
        err,
        LegalError::Invalid("choose a current Legal record".to_owned())
    );
    let err = run(port.get_kind("matter", "a\u{0001}b")).expect_err("control id must fail");
    assert_eq!(
        err,
        LegalError::Invalid("choose a current Legal record".to_owned())
    );
    let err = run(port.facts_kind("matter", &long)).expect_err("long facts id must fail");
    assert_eq!(
        err,
        LegalError::Invalid("choose a current Legal record".to_owned())
    );
    let err = run(port.list_kind("matter", 0)).expect_err("page zero must fail");
    assert_eq!(
        err,
        LegalError::Invalid("page must be at least 1".to_owned())
    );
    let err = run(port.list_kind("matter", 100_001)).expect_err("page past max must fail");
    assert_eq!(
        err,
        LegalError::Invalid("choose a current Legal page".to_owned())
    );
    assert!(rec.calls().is_empty());
    let rec = Rec::new(200, &listb("matter", "x1", "active", 1, 100_000));
    let port = http(rec.clone());
    let page = run(port.list_kind("matter", 100_000)).expect("max page");
    assert_eq!(page.page, 100_000);
    assert_eq!(rec.calls().len(), 1);
    let id = "a".repeat(200);
    let rec = Rec::new(200, &det("matter", &id, "active"));
    let port = http(rec.clone());
    assert!(run(port.get_kind("matter", &id))
        .expect("max id read")
        .is_some());
    assert_eq!(rec.calls().len(), 1);
}

#[test]
fn home_board_covers_every_kind() {
    for kind in KINDS {
        assert_eq!(board_kind(kind), Some(kind));
        assert_ne!(kind_title(kind), "Records");
    }
    assert_eq!(board_kind(""), None);
    assert_eq!(board_kind("bogus"), None);
    assert_eq!(board_kind("deadlines"), None);
}

#[test]
fn http_context_department_present_and_absent_without_context() {
    let full = Context::new(
        "co1",
        "asg1",
        7,
        3,
        Some("bkk".to_owned()),
        Some("legal".to_owned()),
    )
    .expect("context");
    let empty = r#"{"data":{"records":[],"total":0,"page":1},"context":{}}"#;
    let rec = Rec::new(200, empty);
    let port = HttpLegalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![(
            "x-erpx-workspace-department".to_owned(),
            "stale".to_owned(),
        )],
        rec.clone(),
    )
    .with_context(full);
    run(port.list_requests(1)).expect("page");
    let calls = rec.calls();
    assert_eq!(
        header(&calls[0].2, "x-erpx-workspace-department"),
        Some("legal")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), Some("bkk"));
    let rec = Rec::new(200, empty);
    let port = HttpLegalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
            ("x-erpx-workspace-branch".to_owned(), "stale".to_owned()),
        ],
        rec.clone(),
    );
    run(port.list_requests(1)).expect("page");
    let calls = rec.calls();
    for name in [
        "x-erpx-context-company",
        "x-erpx-context-assignment",
        "x-erpx-context-revision",
        "x-erpx-context-assignment-version",
        "x-erpx-workspace-branch",
        "x-erpx-workspace-department",
    ] {
        assert_eq!(
            header(&calls[0].2, name),
            None,
            "{name} must be absent without a context"
        );
    }
    assert_eq!(header(&calls[0].2, "accept"), Some("application/json"));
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
    fn get(&self, _url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
        Err("exact transitions do not read".to_owned())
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

    fn patch(
        &self,
        url: &str,
        headers: &[(String, String)],
        body: &str,
    ) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "PATCH".to_owned(),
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

#[test]
fn http_command_carries_context_and_key() {
    let rec = CmdRec::new(200, r#"{"data":{"id":"r1","version":3,"state":"review"}}"#);
    let port = HttpLegalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        rec.clone(),
    )
    .with_context(ctx());
    let nonce = erpx_client::new_intent_nonce().expect("nonce");
    let key =
        transition_key("r1", 2, "review", "ready for review", &nonce).expect("command key");
    assert!(valid_command_key(&key));
    let done = run(port.transition_exact(
        "request",
        "r1",
        "review",
        "ready for review",
        2,
        "draft",
        &key,
    ))
    .expect("transition");
    assert_eq!(done.id, "r1");
    assert_eq!(done.version, 3);
    assert_eq!(done.state, "review");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(calls[0].1, api("/commands"));
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(key.as_str())
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-assignment"),
        Some("asg1")
    );
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), Some("bkk"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-department"), None);
    assert!(calls[0].3.contains("\"action\":\"transition\""));
    assert!(calls[0].3.contains("\"expectedVersion\":2"));
}

#[test]
fn css_fallbacks_match_canonical_horizon_pulse_tokens() {
    let css = include_str!("../src/legal.css");
    for value in [
        "var(--ui-font-sans,\"Noto Sans Thai\",system-ui,-apple-system,\"Segoe UI\",Arial,sans-serif)",
        "var(--ui-ink-strong,#182534)",
        "var(--ui-muted,#586577)",
        "var(--ui-line,#dce2e9)",
        "var(--ui-line-strong,#b9c4d1)",
        "var(--ui-radius-lg,12px)",
        "var(--ui-radius-md,9px)",
        "var(--ui-control-height,44px)",
        "var(--ui-motion-fast,140ms)",
        "var(--ui-ease-standard,cubic-bezier(0.2,0,0,1))",
        "var(--ui-brand,#2f69f5)",
        "var(--ui-brand-strong,#2457d6)",
        "var(--ui-brand-soft,#eaf0ff)",
        "var(--ui-red,#a43f39)",
    ] {
        assert!(css.contains(value), "{value}");
    }
    for stale in [
        "#1d5fb8",
        "#eef4fc",
        "#17202b",
        "#62748a",
        "#d8e0ea",
        "#e6ecf2",
        "#b9cbdf",
        "#b3261e",
        "var(--ui-radius-md,8px)",
        "var(--ui-ease-standard,ease)",
        "var(--ui-font-sans,system-ui",
        "var(--ui-font-sans,system-ui,sans-serif)",
    ] {
        assert!(!css.contains(stale), "{stale}");
    }
}

#[test]
fn text_bounds_use_unicode_scalars_not_bytes() {
    let owner = "ก".repeat(200);
    assert_eq!(checked_owner(&owner), Some(owner.clone()));
    assert_eq!(checked_owner(&"ก".repeat(201)), None);
    let reason = "ก".repeat(4000);
    assert_eq!(checked_reason(&reason), Some(reason));
    assert_eq!(checked_reason(&"ก".repeat(4001)), None);
}

#[test]
fn state_bounds_use_unicode_scalars_not_bytes() {
    let state40 = "ก".repeat(40);
    let body = format!(r#"{{"data":{{"id":"r1","version":3,"state":"{state40}"}}}}"#);
    let rec = CmdRec::new(200, &body);
    let port = HttpLegalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        rec.clone(),
    )
    .with_context(ctx());
    let nonce = erpx_client::new_intent_nonce().expect("nonce");
    let key = assign_key("r1", 2, "u2", "ready for review", &nonce).expect("command key");
    let done = run(port.assign_exact(
        "request",
        "r1",
        "u2",
        "ready for review",
        2,
        &state40,
        &key,
    ))
    .expect("assign with 40-scalar state");
    assert_eq!(done.state, state40);
    assert_eq!(rec.calls().len(), 1);
    let rec = CmdRec::new(200, r#"{"data":{"id":"r1","version":3,"state":"review"}}"#);
    let port = HttpLegalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        rec.clone(),
    )
    .with_context(ctx());
    let state41 = "ก".repeat(41);
    let nonce = erpx_client::new_intent_nonce().expect("nonce");
    let key =
        transition_key("r1", 2, &state41, "ready for review", &nonce).expect("command key");
    let err = run(port.transition_exact(
        "request",
        "r1",
        &state41,
        "ready for review",
        2,
        "draft",
        &key,
    ))
    .expect_err("41-scalar state must fail");
    assert_eq!(err, LegalError::Invalid("choose the next state".to_owned()));
    assert!(rec.calls().is_empty());
}

#[test]
fn command_keys_are_fresh_and_fail_closed() {
    let first = erpx_client::new_intent_nonce().expect("nonce");
    let second = erpx_client::new_intent_nonce().expect("nonce");
    let key1 =
        transition_key("r1", 2, "review", "ready for review", &first).expect("command key");
    let key2 =
        transition_key("r1", 2, "review", "ready for review", &second).expect("command key");
    assert_ne!(key1, key2);
    assert!(valid_command_key(&key1));
    assert_eq!(
        key1,
        transition_key("r1", 2, "review", "ready for review", &first).expect("held key")
    );
    let assign1 = assign_key("r1", 2, "u2", "ready for review", &first).expect("command key");
    assert_ne!(assign1, key1);
    assert!(valid_command_key(&assign1));
    let comment1 = comment_key("r1", 2, "a comment", &first).expect("command key");
    assert_ne!(comment1, key1);
    assert!(valid_command_key(&comment1));
    assert_eq!(transition_key("r1", 2, "review", "ready for review", ""), None);
    assert_eq!(transition_key("r1", 2, "review", "ready for review", "zzzz"), None);
    assert_eq!(assign_key("r1", 2, "u2", "ready for review", "not a nonce"), None);
    assert_eq!(comment_key("r1", 2, "a comment", "bad nonce!"), None);
    let rec = CmdRec::new(200, "{}");
    let port = HttpLegalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        rec.clone(),
    )
    .with_context(ctx());
    let err = run(port.transition_exact(
        "request",
        "r1",
        "review",
        "ready for review",
        2,
        "draft",
        "",
    ))
    .expect_err("empty key must fail");
    assert_eq!(
        err,
        LegalError::Unavailable(
            "secure request key is unavailable; reload the page, then try again".to_owned()
        )
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn can_edit_false_blocks_all_commands_without_post() {
    let det_url = api("/records/r1");
    let denied = det("request", "r1", "active").replace("\"can_edit\":true", "\"can_edit\":false");
    let map = Map::new(&[(det_url.as_str(), 200, &denied)]);
    let port = http_map(map.clone());
    let err = run(port.transition_kind("request", "r1", "completed", "ready for review"))
        .expect_err("transition must be blocked");
    assert_eq!(
        err,
        LegalError::Invalid("your role cannot change this record's state".to_owned())
    );
    let err = run(port.assign_kind("request", "r1", "u2", "ready for review"))
        .expect_err("assign must be blocked");
    assert_eq!(
        err,
        LegalError::Invalid("your role cannot change this record's owner".to_owned())
    );
    let err = run(port.comment_kind("request", "r1", "a comment"))
        .expect_err("comment must be blocked");
    assert_eq!(
        err,
        LegalError::Invalid("your role cannot comment on this record".to_owned())
    );
    let calls = map.calls();
    assert_eq!(calls.len(), 3);
    assert!(calls.iter().all(|call| call.0 == "GET"));
}

#[test]
fn link_relations_and_target_bounds() {
    assert_eq!(RELATIONS, ["related", "evidence", "amends", "obligation", "derived"]);
    for relation in RELATIONS {
        assert!(valid_relation(relation), "{relation}");
    }
    assert!(!valid_relation(""));
    assert!(!valid_relation("Related"));
    assert!(!valid_relation("bogus"));
    assert_eq!(checked_target(" m1 "), Some("m1".to_owned()));
    assert_eq!(checked_target(""), None);
    assert_eq!(checked_target("   "), None);
    assert_eq!(checked_target("a\u{0001}b"), None);
    let target = "ก".repeat(200);
    assert_eq!(checked_target(&target), Some(target));
    assert_eq!(checked_target(&"ก".repeat(201)), None);
}

#[test]
fn link_keys_are_fresh_and_fail_closed() {
    let first = erpx_client::new_intent_nonce().expect("nonce");
    let second = erpx_client::new_intent_nonce().expect("nonce");
    let key1 = link_key("r1", 2, "m1", "evidence", &first).expect("command key");
    let key2 = link_key("r1", 2, "m1", "evidence", &second).expect("command key");
    assert_ne!(key1, key2);
    assert!(valid_command_key(&key1));
    assert_eq!(
        key1,
        link_key("r1", 2, "m1", "evidence", &first).expect("held key")
    );
    assert_eq!(
        key1,
        link_key("r1", 2, " m1 ", " evidence ", &first).expect("trimmed held key")
    );
    let transition = transition_key("r1", 2, "evidence", "ready for review", &first)
        .expect("command key");
    assert_ne!(key1, transition);
    let assign = assign_key("r1", 2, "m1", "ready for review", &first).expect("command key");
    assert_ne!(key1, assign);
    let comment = comment_key("r1", 2, "evidence", &first).expect("command key");
    assert_ne!(key1, comment);
    assert_eq!(link_key("r1", 2, "m1", "evidence", ""), None);
    assert_eq!(link_key("r1", 2, "m1", "evidence", "zzzz"), None);
    assert_eq!(link_key("r1", 2, "m1", "evidence", "not a nonce"), None);
}

fn http_cmd(rec: CmdRec) -> HttpLegalPort<CmdRec> {
    HttpLegalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        rec,
    )
    .with_context(ctx())
}

fn held_link_key() -> String {
    let nonce = erpx_client::new_intent_nonce().expect("nonce");
    link_key("r1", 2, "m1", "evidence", &nonce).expect("command key")
}

#[test]
fn http_link_exact_request_and_receipt() {
    let rec = CmdRec::new(200, r#"{"data":{"id":"r1","version":3,"state":"draft"}}"#);
    let port = http_cmd(rec.clone());
    let key = held_link_key();
    let done = run(port.link_exact("request", "r1", " m1 ", "evidence", 2, "draft", &key))
        .expect("link");
    assert_eq!(done.id, "r1");
    assert_eq!(done.version, 3);
    assert_eq!(done.state, "draft");
    assert_eq!(done.target_id, "m1");
    assert_eq!(done.relation, "evidence");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(calls[0].1, api("/commands"));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(key.as_str())
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert!(calls[0].3.contains("\"action\":\"link\""));
    assert!(calls[0].3.contains("\"targetId\":\"m1\""));
    assert!(calls[0].3.contains("\"relation\":\"evidence\""));
    assert!(calls[0].3.contains("\"expectedVersion\":2"));
}

#[test]
fn http_link_exact_validation_stays_local() {
    let rec = CmdRec::new(200, r#"{"data":{"id":"r1","version":3,"state":"draft"}}"#);
    let port = http_cmd(rec.clone());
    let key = held_link_key();
    let err = run(port.link_exact("request", "r1", "m1", "bogus", 2, "draft", &key))
        .expect_err("bad relation must fail");
    assert_eq!(
        err,
        LegalError::Invalid("choose how the records relate".to_owned())
    );
    let err = run(port.link_exact("request", "r1", "r1", "related", 2, "draft", &key))
        .expect_err("self link must fail");
    assert_eq!(err, LegalError::Invalid("choose another record".to_owned()));
    let err = run(port.link_exact("request", "r1", "", "related", 2, "draft", &key))
        .expect_err("empty target must fail");
    assert_eq!(
        err,
        LegalError::Invalid("choose a record to link".to_owned())
    );
    let err = run(port.link_exact(
        "request",
        "r1",
        "a\u{0001}b",
        "related",
        2,
        "draft",
        &key,
    ))
    .expect_err("control target must fail");
    assert_eq!(
        err,
        LegalError::Invalid("choose a record to link".to_owned())
    );
    let err = run(port.link_exact("bogus", "r1", "m1", "related", 2, "draft", &key))
        .expect_err("bad kind must fail");
    assert_eq!(
        err,
        LegalError::Invalid("unsupported legal kind: bogus".to_owned())
    );
    let err = run(port.link_exact("request", "r1", "m1", "related", 2, "draft", ""))
        .expect_err("empty key must fail");
    assert_eq!(
        err,
        LegalError::Unavailable(
            "secure request key is unavailable; reload the page, then try again".to_owned()
        )
    );
    let err = run(port.link_exact("request", "r1", "m1", "related", 0, "draft", &key))
        .expect_err("zero version must fail");
    assert_eq!(
        err,
        LegalError::Invalid("check this record before trying again".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_link_unexpected_receipt_is_unavailable() {
    let rec = CmdRec::new(200, r#"{"data":{"id":"r1","version":9,"state":"draft"}}"#);
    let port = http_cmd(rec);
    let key = held_link_key();
    let err = run(port.link_exact("request", "r1", "m1", "evidence", 2, "draft", &key))
        .expect_err("wrong version must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("unexpected Legal link response".to_owned())
    );
}

#[test]
fn can_edit_false_blocks_link_without_post() {
    let det_url = api("/records/r1");
    let denied = det("request", "r1", "active").replace("\"can_edit\":true", "\"can_edit\":false");
    let map = Map::new(&[(det_url.as_str(), 200, &denied)]);
    let port = http_map(map.clone());
    let err = run(port.link_kind("request", "r1", "m1", "related"))
        .expect_err("link must be blocked");
    assert_eq!(
        err,
        LegalError::Invalid("your role cannot link this record".to_owned())
    );
    let calls = map.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls.iter().all(|call| call.0 == "GET"));
}

#[derive(Clone)]
struct Dual {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
    get_body: Arc<String>,
    post_body: Arc<String>,
}

impl Dual {
    fn new(get_body: &str, post_body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            get_body: Arc::new(get_body.to_owned()),
            post_body: Arc::new(post_body.to_owned()),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for Dual {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
            String::new(),
        ));
        Ok(TransportResponse {
            status: 200,
            body: (*self.get_body).clone(),
        })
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
        Ok(TransportResponse {
            status: 200,
            body: (*self.post_body).clone(),
        })
    }

    fn patch(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("patch is not used by link".to_owned())
    }
}

#[test]
fn http_link_kind_facts_then_post_round_trip() {
    let dual = Dual::new(
        &det("request", "r1", "draft"),
        r#"{"data":{"id":"r1","version":3,"state":"draft"}}"#,
    );
    let port = HttpLegalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        dual.clone(),
    )
    .with_context(ctx());
    let done = run(port.link_kind("request", "r1", "m1", "related")).expect("link");
    assert_eq!(done.target_id, "m1");
    assert_eq!(done.relation, "related");
    assert_eq!(done.version, 3);
    assert_eq!(done.state, "draft");
    let calls = dual.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(calls[0].1, api("/records/r1"));
    assert_eq!(calls[1].0, "POST");
    assert_eq!(calls[1].1, api("/commands"));
    assert!(header(&calls[1].2, "idempotency-key").is_some());
    assert!(calls[1].3.contains("\"action\":\"link\""));
    assert!(calls[1].3.contains("\"expectedVersion\":2"));
}

#[test]
fn mock_default_link_fails_closed() {
    let mock = Mock::sample();
    let err = run(mock.link_kind("request", "r1", "m1", "related"))
        .expect_err("default link must fail");
    assert_eq!(
        err,
        LegalError::Invalid("record links are unavailable".to_owned())
    );
    let err = run(mock.link_exact("request", "r1", "m1", "related", 2, "draft", "held"))
        .expect_err("default exact link must fail");
    assert_eq!(
        err,
        LegalError::Invalid("record links are unavailable".to_owned())
    );
}

#[test]
fn doc_name_and_text_bounds() {
    assert_eq!(checked_name(" Agreement "), Some("Agreement".to_owned()));
    assert_eq!(checked_name(""), None);
    assert_eq!(checked_name("   "), None);
    assert_eq!(checked_name("a\u{0001}b"), None);
    let name = "ก".repeat(200);
    assert_eq!(checked_name(&name), Some(name));
    assert_eq!(checked_name(&"ก".repeat(201)), None);
    assert_eq!(checked_text("hello"), Some("hello".to_owned()));
    assert_eq!(checked_text(""), None);
    assert_eq!(checked_text("  "), None);
    let text = "ก".repeat(200_000);
    assert_eq!(checked_text(&text), Some(text));
    assert_eq!(checked_text(&"ก".repeat(200_001)), None);
}

#[test]
fn doc_keys_are_fresh_and_fail_closed() {
    let first = erpx_client::new_intent_nonce().expect("nonce");
    let second = erpx_client::new_intent_nonce().expect("nonce");
    let key1 = doc_key("r1", 2, "Agreement", "body text", &first).expect("command key");
    let key2 = doc_key("r1", 2, "Agreement", "body text", &second).expect("command key");
    assert_ne!(key1, key2);
    assert!(valid_command_key(&key1));
    assert_eq!(
        key1,
        doc_key("r1", 2, "Agreement", "body text", &first).expect("held key")
    );
    assert_eq!(
        key1,
        doc_key("r1", 2, " Agreement ", " body text ", &first).expect("trimmed held key")
    );
    let comment = comment_key("r1", 2, "body text", &first).expect("command key");
    assert_ne!(key1, comment);
    assert_eq!(doc_key("r1", 2, "Agreement", "body text", ""), None);
    assert_eq!(doc_key("r1", 2, "Agreement", "body text", "zzzz"), None);
    assert_eq!(doc_key("r1", 2, "Agreement", "body text", "not a nonce"), None);
}

fn held_doc_key() -> String {
    let nonce = erpx_client::new_intent_nonce().expect("nonce");
    doc_key("r1", 2, "Agreement", "body text", &nonce).expect("command key")
}

#[test]
fn http_doc_exact_request_and_receipt() {
    let rec = CmdRec::new(
        200,
        r#"{"data":{"id":"r1","version":3,"state":"draft","documentId":"legal-document-1"}}"#,
    );
    let port = http_cmd(rec.clone());
    let key = held_doc_key();
    let done = run(port.doc_exact(
        "request",
        "r1",
        " Agreement ",
        "body text",
        2,
        "draft",
        &key,
    ))
    .expect("document");
    assert_eq!(done.id, "r1");
    assert_eq!(done.version, 3);
    assert_eq!(done.state, "draft");
    assert_eq!(done.document_id, "legal-document-1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(calls[0].1, api("/commands"));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(key.as_str())
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert!(calls[0].3.contains("\"action\":\"document\""));
    assert!(calls[0].3.contains("\"name\":\"Agreement\""));
    assert!(calls[0].3.contains("\"body\":\"body text\""));
    assert!(calls[0].3.contains("\"expectedVersion\":2"));
}

#[test]
fn http_doc_exact_validation_stays_local() {
    let rec = CmdRec::new(
        200,
        r#"{"data":{"id":"r1","version":3,"state":"draft","documentId":"d1"}}"#,
    );
    let port = http_cmd(rec.clone());
    let key = held_doc_key();
    let err = run(port.doc_exact("request", "r1", "", "body text", 2, "draft", &key))
        .expect_err("empty name must fail");
    assert_eq!(
        err,
        LegalError::Invalid("Name the document version, at most 200 characters".to_owned())
    );
    let err = run(port.doc_exact("request", "r1", "Agreement", "", 2, "draft", &key))
        .expect_err("empty text must fail");
    assert_eq!(
        err,
        LegalError::Invalid("Write document text of at most 200000 characters".to_owned())
    );
    let err = run(port.doc_exact(
        "request",
        "r1",
        "Agreement",
        &"a".repeat(200_001),
        2,
        "draft",
        &key,
    ))
    .expect_err("oversized text must fail");
    assert_eq!(
        err,
        LegalError::Invalid("Write document text of at most 200000 characters".to_owned())
    );
    let err = run(port.doc_exact("bogus", "r1", "Agreement", "body text", 2, "draft", &key))
        .expect_err("bad kind must fail");
    assert_eq!(
        err,
        LegalError::Invalid("unsupported legal kind: bogus".to_owned())
    );
    let err = run(port.doc_exact("request", "r1", "Agreement", "body text", 2, "draft", ""))
        .expect_err("empty key must fail");
    assert_eq!(
        err,
        LegalError::Unavailable(
            "secure request key is unavailable; reload the page, then try again".to_owned()
        )
    );
    let err = run(port.doc_exact("request", "r1", "Agreement", "body text", 0, "draft", &key))
        .expect_err("zero version must fail");
    assert_eq!(
        err,
        LegalError::Invalid("check this record before trying again".to_owned())
    );
    let err = run(port.doc_exact("request", "r1", "Agreement", "body text", 2, "active", &key))
        .expect_err("non-draft must fail");
    assert_eq!(
        err,
        LegalError::Invalid("new content requires a draft record".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_doc_unexpected_receipt_is_unavailable() {
    let port = http_cmd(CmdRec::new(
        200,
        r#"{"data":{"id":"r1","version":3,"state":"draft"}}"#,
    ));
    let key = held_doc_key();
    let err = run(port.doc_exact("request", "r1", "Agreement", "body text", 2, "draft", &key))
        .expect_err("missing document id must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("unexpected Legal document response".to_owned())
    );
    let port = http_cmd(CmdRec::new(
        200,
        r#"{"data":{"id":"r1","version":9,"state":"draft","documentId":"d1"}}"#,
    ));
    let err = run(port.doc_exact("request", "r1", "Agreement", "body text", 2, "draft", &key))
        .expect_err("wrong version must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("unexpected Legal document response".to_owned())
    );
}

#[test]
fn can_edit_false_blocks_doc_without_post() {
    let det_url = api("/records/r1");
    let denied = det("request", "r1", "draft").replace("\"can_edit\":true", "\"can_edit\":false");
    let map = Map::new(&[(det_url.as_str(), 200, &denied)]);
    let port = http_map(map.clone());
    let err = run(port.doc_kind("request", "r1", "Agreement", "body text"))
        .expect_err("document must be blocked");
    assert_eq!(
        err,
        LegalError::Invalid("your role cannot add a document to this record".to_owned())
    );
    let calls = map.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls.iter().all(|call| call.0 == "GET"));
}

#[test]
fn non_draft_blocks_doc_without_post() {
    let det_url = api("/records/r1");
    let map = Map::new(&[(det_url.as_str(), 200, &det("request", "r1", "active"))]);
    let port = http_map(map.clone());
    let err = run(port.doc_kind("request", "r1", "Agreement", "body text"))
        .expect_err("non-draft document must be blocked");
    assert_eq!(
        err,
        LegalError::Invalid("new content requires a draft record".to_owned())
    );
    let calls = map.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls.iter().all(|call| call.0 == "GET"));
}

#[test]
fn http_doc_kind_facts_then_post_round_trip() {
    let dual = Dual::new(
        &det("request", "r1", "draft"),
        r#"{"data":{"id":"r1","version":3,"state":"draft","documentId":"legal-document-1"}}"#,
    );
    let port = HttpLegalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        dual.clone(),
    )
    .with_context(ctx());
    let done = run(port.doc_kind("request", "r1", "Agreement", "body text")).expect("document");
    assert_eq!(done.document_id, "legal-document-1");
    assert_eq!(done.version, 3);
    assert_eq!(done.state, "draft");
    let calls = dual.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(calls[0].1, api("/records/r1"));
    assert_eq!(calls[1].0, "POST");
    assert_eq!(calls[1].1, api("/commands"));
    assert!(header(&calls[1].2, "idempotency-key").is_some());
    assert!(calls[1].3.contains("\"action\":\"document\""));
    assert!(calls[1].3.contains("\"expectedVersion\":2"));
}

#[test]
fn mock_default_doc_fails_closed() {
    let mock = Mock::sample();
    let err = run(mock.doc_kind("request", "r1", "Agreement", "body text"))
        .expect_err("default document must fail");
    assert_eq!(
        err,
        LegalError::Invalid("record documents are unavailable".to_owned())
    );
    let err = run(mock.doc_exact(
        "request",
        "r1",
        "Agreement",
        "body text",
        2,
        "draft",
        "held",
    ))
    .expect_err("default exact document must fail");
    assert_eq!(
        err,
        LegalError::Invalid("record documents are unavailable".to_owned())
    );
}

#[test]
fn hold_keys_are_fresh_and_fail_closed() {
    let first = erpx_client::new_intent_nonce().expect("nonce");
    let second = erpx_client::new_intent_nonce().expect("nonce");
    let key1 = hold_key("r1", 2, "preserve for review", &first).expect("command key");
    let key2 = hold_key("r1", 2, "preserve for review", &second).expect("command key");
    assert_ne!(key1, key2);
    assert!(valid_command_key(&key1));
    assert_eq!(
        key1,
        hold_key("r1", 2, "preserve for review", &first).expect("held key")
    );
    assert_eq!(
        key1,
        hold_key("r1", 2, " preserve for review ", &first).expect("trimmed held key")
    );
    let transition =
        transition_key("r1", 2, "preserve for review", "ready for review", &first)
            .expect("command key");
    assert_ne!(key1, transition);
    assert_eq!(hold_key("r1", 2, "preserve for review", ""), None);
    assert_eq!(hold_key("r1", 2, "preserve for review", "zzzz"), None);
    assert_eq!(hold_key("r1", 2, "preserve for review", "not a nonce"), None);
}

fn held_hold_key() -> String {
    let nonce = erpx_client::new_intent_nonce().expect("nonce");
    hold_key("r1", 2, "preserve for review", &nonce).expect("command key")
}

#[test]
fn http_hold_exact_request_and_receipt() {
    let rec = CmdRec::new(
        200,
        r#"{"data":{"id":"r1","version":3,"state":"active","holdId":"legal-hold-1"}}"#,
    );
    let port = http_cmd(rec.clone());
    let key = held_hold_key();
    let done = run(port.hold_exact(
        "request",
        "r1",
        " preserve for review ",
        2,
        "active",
        &key,
    ))
    .expect("hold");
    assert_eq!(done.id, "r1");
    assert_eq!(done.version, 3);
    assert_eq!(done.state, "active");
    assert_eq!(done.hold_id, "legal-hold-1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(calls[0].1, api("/commands"));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(key.as_str())
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert!(calls[0].3.contains("\"action\":\"hold.create\""));
    assert!(calls[0].3.contains("\"reason\":\"preserve for review\""));
    assert!(calls[0].3.contains("\"expectedVersion\":2"));
}

#[test]
fn http_hold_exact_validation_stays_local() {
    let rec = CmdRec::new(
        200,
        r#"{"data":{"id":"r1","version":3,"state":"active","holdId":"legal-hold-1"}}"#,
    );
    let port = http_cmd(rec.clone());
    let key = held_hold_key();
    let err = run(port.hold_exact("request", "r1", "no", 2, "active", &key))
        .expect_err("short reason must fail");
    assert_eq!(
        err,
        LegalError::Invalid("record a reason between 3 and 4000 characters".to_owned())
    );
    let err = run(port.hold_exact("bogus", "r1", "preserve for review", 2, "active", &key))
        .expect_err("bad kind must fail");
    assert_eq!(
        err,
        LegalError::Invalid("unsupported legal kind: bogus".to_owned())
    );
    let err = run(port.hold_exact("request", "", "preserve for review", 2, "active", &key))
        .expect_err("empty id must fail");
    assert_eq!(
        err,
        LegalError::Invalid("record id is required".to_owned())
    );
    let err = run(port.hold_exact("request", "r1", "preserve for review", 2, "active", ""))
        .expect_err("empty key must fail");
    assert_eq!(
        err,
        LegalError::Unavailable(
            "secure request key is unavailable; reload the page, then try again".to_owned()
        )
    );
    let err = run(port.hold_exact("request", "r1", "preserve for review", 0, "active", &key))
        .expect_err("zero version must fail");
    assert_eq!(
        err,
        LegalError::Invalid("check this record before trying again".to_owned())
    );
    let err = run(port.hold_exact("request", "r1", "preserve for review", 2, "", &key))
        .expect_err("empty state must fail");
    assert_eq!(
        err,
        LegalError::Invalid("check this record before trying again".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_hold_unexpected_receipt_is_unavailable() {
    let port = http_cmd(CmdRec::new(
        200,
        r#"{"data":{"id":"r1","version":3,"state":"active"}}"#,
    ));
    let key = held_hold_key();
    let err = run(port.hold_exact("request", "r1", "preserve for review", 2, "active", &key))
        .expect_err("missing hold id must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("unexpected Legal hold response".to_owned())
    );
    let port = http_cmd(CmdRec::new(
        200,
        r#"{"data":{"id":"r1","version":9,"state":"active","holdId":"legal-hold-1"}}"#,
    ));
    let err = run(port.hold_exact("request", "r1", "preserve for review", 2, "active", &key))
        .expect_err("wrong version must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("unexpected Legal hold response".to_owned())
    );
    let port = http_cmd(CmdRec::new(
        200,
        r#"{"data":{"id":"r1","version":3,"state":"draft","holdId":"legal-hold-1"}}"#,
    ));
    let err = run(port.hold_exact("request", "r1", "preserve for review", 2, "active", &key))
        .expect_err("wrong state must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("unexpected Legal hold response".to_owned())
    );
}

#[test]
fn can_hold_false_blocks_hold_without_post() {
    let det_url = api("/records/r1");
    let denied = det("request", "r1", "active").replace("\"can_hold\":true", "\"can_hold\":false");
    let map = Map::new(&[(det_url.as_str(), 200, &denied)]);
    let port = http_map(map.clone());
    let err = run(port.hold_kind("request", "r1", "preserve for review"))
        .expect_err("hold must be blocked");
    assert_eq!(
        err,
        LegalError::Invalid("your role cannot place this record on hold".to_owned())
    );
    let calls = map.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls.iter().all(|call| call.0 == "GET"));
}

#[test]
fn http_hold_kind_facts_then_post_round_trip() {
    let dual = Dual::new(
        &det("request", "r1", "draft"),
        r#"{"data":{"id":"r1","version":3,"state":"draft","holdId":"legal-hold-1"}}"#,
    );
    let port = HttpLegalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        dual.clone(),
    )
    .with_context(ctx());
    let done = run(port.hold_kind("request", "r1", "preserve for review")).expect("hold");
    assert_eq!(done.hold_id, "legal-hold-1");
    assert_eq!(done.version, 3);
    assert_eq!(done.state, "draft");
    let calls = dual.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(calls[0].1, api("/records/r1"));
    assert_eq!(calls[1].0, "POST");
    assert_eq!(calls[1].1, api("/commands"));
    assert!(header(&calls[1].2, "idempotency-key").is_some());
    assert!(calls[1].3.contains("\"action\":\"hold.create\""));
    assert!(calls[1].3.contains("\"expectedVersion\":2"));
}

#[test]
fn mock_default_hold_fails_closed() {
    let mock = Mock::sample();
    let err = run(mock.hold_kind("request", "r1", "preserve for review"))
        .expect_err("default hold must fail");
    assert_eq!(
        err,
        LegalError::Invalid("record holds are unavailable".to_owned())
    );
    let err = run(mock.hold_exact(
        "request",
        "r1",
        "preserve for review",
        2,
        "draft",
        "held",
    ))
    .expect_err("default exact hold must fail");
    assert_eq!(
        err,
        LegalError::Invalid("record holds are unavailable".to_owned())
    );
}

fn held_transition_key() -> String {
    let nonce = erpx_client::new_intent_nonce().expect("nonce");
    transition_key("r1", 2, "review", "ready for review", &nonce).expect("command key")
}

fn held_assign_key() -> String {
    let nonce = erpx_client::new_intent_nonce().expect("nonce");
    assign_key("r1", 2, "u2", "ready for review", &nonce).expect("command key")
}

fn held_comment_key() -> String {
    let nonce = erpx_client::new_intent_nonce().expect("nonce");
    comment_key("r1", 2, "a comment", &nonce).expect("command key")
}

fn dual_port(get_body: &str, post_body: &str) -> (Dual, HttpLegalPort<Dual>) {
    let dual = Dual::new(get_body, post_body);
    let port = HttpLegalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        dual.clone(),
    )
    .with_context(ctx());
    (dual, port)
}

#[test]
fn http_transition_kind_facts_then_post_round_trip() {
    let (dual, port) = dual_port(
        &det("request", "r1", "draft"),
        r#"{"data":{"id":"r1","version":3,"state":"review"}}"#,
    );
    let done = run(port.transition_kind("request", "r1", "review", "ready for review"))
        .expect("transition");
    assert_eq!(done.id, "r1");
    assert_eq!(done.version, 3);
    assert_eq!(done.state, "review");
    let calls = dual.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(calls[0].1, api("/records/r1"));
    assert_eq!(calls[1].0, "POST");
    assert_eq!(calls[1].1, api("/commands"));
    assert!(header(&calls[1].2, "idempotency-key").is_some());
    assert_eq!(header(&calls[1].2, "x-erpx-context-company"), Some("co1"));
    assert!(calls[1].3.contains("\"action\":\"transition\""));
    assert!(calls[1].3.contains("\"state\":\"review\""));
    assert!(calls[1].3.contains("\"reason\":\"ready for review\""));
    assert!(calls[1].3.contains("\"expectedVersion\":2"));
}

#[test]
fn http_transition_exact_validation_stays_local() {
    let rec = CmdRec::new(200, r#"{"data":{"id":"r1","version":3,"state":"review"}}"#);
    let port = http_cmd(rec.clone());
    let key = held_transition_key();
    let err = run(port.transition_exact("bogus", "r1", "review", "ready for review", 2, "draft", &key))
        .expect_err("bad kind must fail");
    assert_eq!(err, LegalError::Invalid("unsupported legal kind: bogus".to_owned()));
    let err = run(port.transition_exact("request", "", "review", "ready for review", 2, "draft", &key))
        .expect_err("empty id must fail");
    assert_eq!(err, LegalError::Invalid("record id is required".to_owned()));
    let err = run(port.transition_exact("request", "r1", "", "ready for review", 2, "draft", &key))
        .expect_err("empty state must fail");
    assert_eq!(err, LegalError::Invalid("choose the next state".to_owned()));
    let err = run(port.transition_exact("request", "r1", "review", "no", 2, "draft", &key))
        .expect_err("short reason must fail");
    assert_eq!(
        err,
        LegalError::Invalid("record a reason between 3 and 4000 characters".to_owned())
    );
    let err = run(port.transition_exact("request", "r1", "active", "ready for review", 2, "draft", &key))
        .expect_err("illegal transition must fail");
    assert_eq!(
        err,
        LegalError::Invalid("this record cannot move to active from draft".to_owned())
    );
    let err = run(port.transition_exact("request", "r1", "review", "ready for review", 0, "draft", &key))
        .expect_err("zero version must fail");
    assert_eq!(err, LegalError::Invalid("check this record before trying again".to_owned()));
    let err = run(port.transition_exact("request", "r1", "review", "ready for review", 2, "draft", ""))
        .expect_err("empty key must fail");
    assert_eq!(
        err,
        LegalError::Unavailable(
            "secure request key is unavailable; reload the page, then try again".to_owned()
        )
    );
    assert!(retryable(&err));
    assert!(rec.calls().is_empty());
}

#[test]
fn http_transition_kind_validation_stays_local() {
    let (dual, port) = dual_port(
        &det("request", "r1", "draft"),
        r#"{"data":{"id":"r1","version":3,"state":"review"}}"#,
    );
    let err = run(port.transition_kind("request", "r1", "review", "no"))
        .expect_err("short reason must fail");
    assert_eq!(
        err,
        LegalError::Invalid("record a reason between 3 and 4000 characters".to_owned())
    );
    let err = run(port.transition_kind("bogus", "r1", "review", "ready for review"))
        .expect_err("bad kind must fail");
    assert_eq!(err, LegalError::Invalid("unsupported legal kind: bogus".to_owned()));
    let err = run(port.transition_kind("request", "", "review", "ready for review"))
        .expect_err("empty id must fail");
    assert_eq!(err, LegalError::Invalid("record id is required".to_owned()));
    assert!(dual.calls().is_empty());
    let (dual, port) = dual_port(
        &det("request", "r1", "draft"),
        r#"{"data":{"id":"r1","version":3,"state":"active"}}"#,
    );
    let err = run(port.transition_kind("request", "r1", "active", "ready for review"))
        .expect_err("illegal transition must fail");
    assert_eq!(
        err,
        LegalError::Invalid("this record cannot move to active from draft".to_owned())
    );
    let calls = dual.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
}

#[test]
fn http_transition_exact_forbidden_and_server_validation() {
    let key = held_transition_key();
    let port = http_cmd(CmdRec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.transition_exact("request", "r1", "review", "ready for review", 2, "draft", &key))
        .expect_err("forbidden transition must fail");
    assert_eq!(err, LegalError::Forbidden);
    assert!(!retryable(&err));
    let port = http_cmd(CmdRec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
    ));
    let err = run(port.transition_exact("request", "r1", "review", "ready for review", 2, "draft", &key))
        .expect_err("permission transition must fail");
    assert_eq!(
        err,
        LegalError::Invalid("Your selected role does not grant this permission.".to_owned())
    );
    assert!(!retryable(&err));
    let port = http_cmd(CmdRec::new(
        403,
        r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"This origin cannot change Legal records."}}"#,
    ));
    let err = run(port.transition_exact("request", "r1", "review", "ready for review", 2, "draft", &key))
        .expect_err("origin transition must fail");
    assert_eq!(
        err,
        LegalError::Invalid("This origin cannot change Legal records.".to_owned())
    );
    let port = http_cmd(CmdRec::new(
        400,
        r#"{"error":{"code":"LEGAL_INVALID","message":"Transition is not allowed."}}"#,
    ));
    let err = run(port.transition_exact("request", "r1", "review", "ready for review", 2, "draft", &key))
        .expect_err("invalid transition must fail");
    assert_eq!(err, LegalError::Invalid("Transition is not allowed.".to_owned()));
    assert!(!retryable(&err));
    let port = http_cmd(CmdRec::new(
        422,
        r#"{"error":{"code":"LEGAL_INVALID","message":"Record state is stale."}}"#,
    ));
    let err = run(port.transition_exact("request", "r1", "review", "ready for review", 2, "draft", &key))
        .expect_err("stale transition must fail");
    assert_eq!(err, LegalError::Invalid("Record state is stale.".to_owned()));
    let port = http_cmd(CmdRec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.transition_exact("request", "r1", "review", "ready for review", 2, "draft", &key))
        .expect_err("unauthorized transition must fail");
    assert_eq!(err, LegalError::Unauthorized);
}

#[test]
fn http_transition_exact_result_unknown_and_unexpected_lock() {
    let key = held_transition_key();
    let rec = CmdRec::down("connection refused");
    let port = http_cmd(rec.clone());
    let err = run(port.transition_exact("request", "r1", "review", "ready for review", 2, "draft", &key))
        .expect_err("down transition must fail");
    assert_eq!(err, LegalError::Unavailable("connection refused".to_owned()));
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(calls[0].1, api("/commands"));
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    let port = http_cmd(CmdRec::new(
        503,
        r#"{"error":{"code":"LEGAL_COMMAND_UNAVAILABLE","message":"The Legal register is unavailable."}}"#,
    ));
    let err = run(port.transition_exact("request", "r1", "review", "ready for review", 2, "draft", &key))
        .expect_err("unavailable transition must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("The Legal register is unavailable.".to_owned())
    );
    assert!(retryable(&err));
    let port = http_cmd(CmdRec::new(
        200,
        r#"{"data":{"id":"r1","version":9,"state":"review"}}"#,
    ));
    let err = run(port.transition_exact("request", "r1", "review", "ready for review", 2, "draft", &key))
        .expect_err("wrong version receipt must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("unexpected Legal transition response".to_owned())
    );
    assert!(retryable(&err));
    let port = http_cmd(CmdRec::new(
        200,
        r#"{"data":{"id":"r2","version":3,"state":"review"}}"#,
    ));
    let err = run(port.transition_exact("request", "r1", "review", "ready for review", 2, "draft", &key))
        .expect_err("wrong id receipt must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("unexpected Legal transition response".to_owned())
    );
}

#[test]
fn mock_default_transition_fails_closed() {
    let mock = Mock::sample();
    let err = run(mock.transition_kind("request", "r1", "review", "ready for review"))
        .expect_err("default transition must fail");
    assert_eq!(
        err,
        LegalError::Invalid("record state changes are unavailable".to_owned())
    );
    let err = run(mock.transition_exact("request", "r1", "review", "ready for review", 2, "draft", "held"))
        .expect_err("default exact transition must fail");
    assert_eq!(
        err,
        LegalError::Invalid("record state changes are unavailable".to_owned())
    );
}

#[test]
fn http_assign_exact_request_and_receipt() {
    let rec = CmdRec::new(200, r#"{"data":{"id":"r1","version":3,"state":"draft"}}"#);
    let port = http_cmd(rec.clone());
    let key = held_assign_key();
    let done = run(port.assign_exact("request", "r1", " u2 ", "ready for review", 2, "draft", &key))
        .expect("assign");
    assert_eq!(done.id, "r1");
    assert_eq!(done.version, 3);
    assert_eq!(done.state, "draft");
    assert_eq!(done.owner_id, "u2");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(calls[0].1, api("/commands"));
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert!(calls[0].3.contains("\"action\":\"assign\""));
    assert!(calls[0].3.contains("\"ownerId\":\"u2\""));
    assert!(calls[0].3.contains("\"reason\":\"ready for review\""));
    assert!(calls[0].3.contains("\"expectedVersion\":2"));
}

#[test]
fn http_assign_kind_facts_then_post_round_trip() {
    let (dual, port) = dual_port(
        &det("request", "r1", "draft"),
        r#"{"data":{"id":"r1","version":3,"state":"draft"}}"#,
    );
    let done = run(port.assign_kind("request", "r1", "u2", "ready for review")).expect("assign");
    assert_eq!(done.id, "r1");
    assert_eq!(done.version, 3);
    assert_eq!(done.state, "draft");
    assert_eq!(done.owner_id, "u2");
    let calls = dual.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(calls[0].1, api("/records/r1"));
    assert_eq!(calls[1].0, "POST");
    assert_eq!(calls[1].1, api("/commands"));
    assert!(header(&calls[1].2, "idempotency-key").is_some());
    assert!(calls[1].3.contains("\"action\":\"assign\""));
    assert!(calls[1].3.contains("\"ownerId\":\"u2\""));
    assert!(calls[1].3.contains("\"expectedVersion\":2"));
}

#[test]
fn http_assign_exact_validation_stays_local() {
    let rec = CmdRec::new(200, r#"{"data":{"id":"r1","version":3,"state":"draft"}}"#);
    let port = http_cmd(rec.clone());
    let key = held_assign_key();
    let err = run(port.assign_exact("bogus", "r1", "u2", "ready for review", 2, "draft", &key))
        .expect_err("bad kind must fail");
    assert_eq!(err, LegalError::Invalid("unsupported legal kind: bogus".to_owned()));
    let err = run(port.assign_exact("request", "", "u2", "ready for review", 2, "draft", &key))
        .expect_err("empty id must fail");
    assert_eq!(err, LegalError::Invalid("record id is required".to_owned()));
    let err = run(port.assign_exact("request", "r1", "  ", "ready for review", 2, "draft", &key))
        .expect_err("empty owner must fail");
    assert_eq!(
        err,
        LegalError::Invalid("choose an active person to own this record".to_owned())
    );
    let err = run(port.assign_exact("request", "r1", "u2", "no", 2, "draft", &key))
        .expect_err("short reason must fail");
    assert_eq!(
        err,
        LegalError::Invalid("record a reason between 3 and 4000 characters".to_owned())
    );
    let err = run(port.assign_exact("request", "r1", "u2", "ready for review", 2, "closed", &key))
        .expect_err("closed record must fail");
    assert_eq!(
        err,
        LegalError::Invalid("reopen this record before changing its owner".to_owned())
    );
    let err = run(port.assign_exact("request", "r1", "u2", "ready for review", 0, "draft", &key))
        .expect_err("zero version must fail");
    assert_eq!(err, LegalError::Invalid("check this record before trying again".to_owned()));
    let err = run(port.assign_exact("request", "r1", "u2", "ready for review", 2, "draft", ""))
        .expect_err("empty key must fail");
    assert_eq!(
        err,
        LegalError::Unavailable(
            "secure request key is unavailable; reload the page, then try again".to_owned()
        )
    );
    assert!(retryable(&err));
    assert!(rec.calls().is_empty());
}

#[test]
fn http_assign_kind_validation_stays_local() {
    let (dual, port) = dual_port(
        &det("request", "r1", "draft"),
        r#"{"data":{"id":"r1","version":3,"state":"draft"}}"#,
    );
    let err = run(port.assign_kind("request", "r1", "", "ready for review"))
        .expect_err("empty owner must fail");
    assert_eq!(
        err,
        LegalError::Invalid("choose an active person to own this record".to_owned())
    );
    let err = run(port.assign_kind("request", "r1", "u2", "no"))
        .expect_err("short reason must fail");
    assert_eq!(
        err,
        LegalError::Invalid("record a reason between 3 and 4000 characters".to_owned())
    );
    assert!(dual.calls().is_empty());
    let (dual, port) = dual_port(
        &det("request", "r1", "closed"),
        r#"{"data":{"id":"r1","version":3,"state":"closed"}}"#,
    );
    let err = run(port.assign_kind("request", "r1", "u2", "ready for review"))
        .expect_err("closed record must fail");
    assert_eq!(
        err,
        LegalError::Invalid("reopen this record before changing its owner".to_owned())
    );
    let calls = dual.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
}

#[test]
fn http_assign_exact_forbidden_and_server_validation() {
    let key = held_assign_key();
    let port = http_cmd(CmdRec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.assign_exact("request", "r1", "u2", "ready for review", 2, "draft", &key))
        .expect_err("forbidden assign must fail");
    assert_eq!(err, LegalError::Forbidden);
    assert!(!retryable(&err));
    let port = http_cmd(CmdRec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
    ));
    let err = run(port.assign_exact("request", "r1", "u2", "ready for review", 2, "draft", &key))
        .expect_err("permission assign must fail");
    assert_eq!(
        err,
        LegalError::Invalid("Your selected role does not grant this permission.".to_owned())
    );
    assert!(!retryable(&err));
    let port = http_cmd(CmdRec::new(
        422,
        r#"{"error":{"code":"LEGAL_INVALID","message":"Owner is not active."}}"#,
    ));
    let err = run(port.assign_exact("request", "r1", "u2", "ready for review", 2, "draft", &key))
        .expect_err("invalid assign must fail");
    assert_eq!(err, LegalError::Invalid("Owner is not active.".to_owned()));
    assert!(!retryable(&err));
    let port = http_cmd(CmdRec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.assign_exact("request", "r1", "u2", "ready for review", 2, "draft", &key))
        .expect_err("unauthorized assign must fail");
    assert_eq!(err, LegalError::Unauthorized);
}

#[test]
fn http_assign_exact_result_unknown_and_unexpected_lock() {
    let key = held_assign_key();
    let rec = CmdRec::down("connection refused");
    let port = http_cmd(rec.clone());
    let err = run(port.assign_exact("request", "r1", "u2", "ready for review", 2, "draft", &key))
        .expect_err("down assign must fail");
    assert_eq!(err, LegalError::Unavailable("connection refused".to_owned()));
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    let port = http_cmd(CmdRec::new(
        503,
        r#"{"error":{"code":"LEGAL_COMMAND_UNAVAILABLE","message":"The Legal register is unavailable."}}"#,
    ));
    let err = run(port.assign_exact("request", "r1", "u2", "ready for review", 2, "draft", &key))
        .expect_err("unavailable assign must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("The Legal register is unavailable.".to_owned())
    );
    assert!(retryable(&err));
    let port = http_cmd(CmdRec::new(
        200,
        r#"{"data":{"id":"r1","version":3,"state":"review"}}"#,
    ));
    let err = run(port.assign_exact("request", "r1", "u2", "ready for review", 2, "draft", &key))
        .expect_err("wrong state receipt must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("unexpected Legal owner change response".to_owned())
    );
    assert!(retryable(&err));
    let port = http_cmd(CmdRec::new(
        200,
        r#"{"data":{"id":"r1","version":9,"state":"draft"}}"#,
    ));
    let err = run(port.assign_exact("request", "r1", "u2", "ready for review", 2, "draft", &key))
        .expect_err("wrong version receipt must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("unexpected Legal owner change response".to_owned())
    );
}

#[test]
fn mock_default_assign_fails_closed() {
    let mock = Mock::sample();
    let err = run(mock.assign_kind("request", "r1", "u2", "ready for review"))
        .expect_err("default assign must fail");
    assert_eq!(
        err,
        LegalError::Invalid("record owner changes are unavailable".to_owned())
    );
    let err = run(mock.assign_exact("request", "r1", "u2", "ready for review", 2, "draft", "held"))
        .expect_err("default exact assign must fail");
    assert_eq!(
        err,
        LegalError::Invalid("record owner changes are unavailable".to_owned())
    );
}

#[test]
fn http_comment_exact_request_and_receipt() {
    let rec = CmdRec::new(200, r#"{"data":{"id":"r1","version":3,"state":"draft"}}"#);
    let port = http_cmd(rec.clone());
    let key = held_comment_key();
    let done = run(port.comment_exact("request", "r1", " a comment ", 2, "draft", &key))
        .expect("comment");
    assert_eq!(done.id, "r1");
    assert_eq!(done.version, 3);
    assert_eq!(done.state, "draft");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(calls[0].1, api("/commands"));
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert!(calls[0].3.contains("\"action\":\"comment\""));
    assert!(calls[0].3.contains("\"body\":\"a comment\""));
    assert!(calls[0].3.contains("\"visibility\":\"internal\""));
    assert!(calls[0].3.contains("\"expectedVersion\":2"));
}

#[test]
fn http_comment_kind_facts_then_post_round_trip() {
    let (dual, port) = dual_port(
        &det("request", "r1", "draft"),
        r#"{"data":{"id":"r1","version":3,"state":"draft"}}"#,
    );
    let done = run(port.comment_kind("request", "r1", "a comment")).expect("comment");
    assert_eq!(done.id, "r1");
    assert_eq!(done.version, 3);
    assert_eq!(done.state, "draft");
    let calls = dual.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(calls[0].1, api("/records/r1"));
    assert_eq!(calls[1].0, "POST");
    assert_eq!(calls[1].1, api("/commands"));
    assert!(header(&calls[1].2, "idempotency-key").is_some());
    assert!(calls[1].3.contains("\"action\":\"comment\""));
    assert!(calls[1].3.contains("\"expectedVersion\":2"));
}

#[test]
fn http_comment_exact_validation_stays_local() {
    let rec = CmdRec::new(200, r#"{"data":{"id":"r1","version":3,"state":"draft"}}"#);
    let port = http_cmd(rec.clone());
    let key = held_comment_key();
    let err = run(port.comment_exact("bogus", "r1", "a comment", 2, "draft", &key))
        .expect_err("bad kind must fail");
    assert_eq!(err, LegalError::Invalid("unsupported legal kind: bogus".to_owned()));
    let err = run(port.comment_exact("request", "", "a comment", 2, "draft", &key))
        .expect_err("empty id must fail");
    assert_eq!(err, LegalError::Invalid("record id is required".to_owned()));
    let err = run(port.comment_exact("request", "r1", "  ", 2, "draft", &key))
        .expect_err("empty body must fail");
    assert_eq!(
        err,
        LegalError::Invalid("Write a comment of at most 20000 characters".to_owned())
    );
    let err = run(port.comment_exact("request", "r1", "a\u{0001}b", 2, "draft", &key))
        .expect_err("control body must fail");
    assert_eq!(
        err,
        LegalError::Invalid("Write a comment of at most 20000 characters".to_owned())
    );
    let err = run(port.comment_exact("request", "r1", &"a".repeat(20_001), 2, "draft", &key))
        .expect_err("oversized body must fail");
    assert_eq!(
        err,
        LegalError::Invalid("Write a comment of at most 20000 characters".to_owned())
    );
    let err = run(port.comment_exact("request", "r1", "a comment", 0, "draft", &key))
        .expect_err("zero version must fail");
    assert_eq!(err, LegalError::Invalid("check this record before trying again".to_owned()));
    let err = run(port.comment_exact("request", "r1", "a comment", 2, "draft", ""))
        .expect_err("empty key must fail");
    assert_eq!(
        err,
        LegalError::Unavailable(
            "secure request key is unavailable; reload the page, then try again".to_owned()
        )
    );
    assert!(retryable(&err));
    assert!(rec.calls().is_empty());
}

#[test]
fn http_comment_kind_validation_stays_local() {
    let (dual, port) = dual_port(
        &det("request", "r1", "draft"),
        r#"{"data":{"id":"r1","version":3,"state":"draft"}}"#,
    );
    let err = run(port.comment_kind("request", "r1", "")).expect_err("empty body must fail");
    assert_eq!(
        err,
        LegalError::Invalid("Write a comment of at most 20000 characters".to_owned())
    );
    let err = run(port.comment_kind("bogus", "r1", "a comment")).expect_err("bad kind must fail");
    assert_eq!(err, LegalError::Invalid("unsupported legal kind: bogus".to_owned()));
    let err = run(port.comment_kind("request", "", "a comment")).expect_err("empty id must fail");
    assert_eq!(err, LegalError::Invalid("record id is required".to_owned()));
    assert!(dual.calls().is_empty());
}

#[test]
fn http_comment_exact_forbidden_and_server_validation() {
    let key = held_comment_key();
    let port = http_cmd(CmdRec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.comment_exact("request", "r1", "a comment", 2, "draft", &key))
        .expect_err("forbidden comment must fail");
    assert_eq!(err, LegalError::Forbidden);
    assert!(!retryable(&err));
    let port = http_cmd(CmdRec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
    ));
    let err = run(port.comment_exact("request", "r1", "a comment", 2, "draft", &key))
        .expect_err("permission comment must fail");
    assert_eq!(
        err,
        LegalError::Invalid("Your selected role does not grant this permission.".to_owned())
    );
    assert!(!retryable(&err));
    let port = http_cmd(CmdRec::new(
        400,
        r#"{"error":{"code":"LEGAL_INVALID","message":"Comment is not allowed."}}"#,
    ));
    let err = run(port.comment_exact("request", "r1", "a comment", 2, "draft", &key))
        .expect_err("invalid comment must fail");
    assert_eq!(err, LegalError::Invalid("Comment is not allowed.".to_owned()));
    assert!(!retryable(&err));
    let port = http_cmd(CmdRec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.comment_exact("request", "r1", "a comment", 2, "draft", &key))
        .expect_err("unauthorized comment must fail");
    assert_eq!(err, LegalError::Unauthorized);
}

#[test]
fn http_comment_exact_result_unknown_and_unexpected_lock() {
    let key = held_comment_key();
    let rec = CmdRec::down("connection refused");
    let port = http_cmd(rec.clone());
    let err = run(port.comment_exact("request", "r1", "a comment", 2, "draft", &key))
        .expect_err("down comment must fail");
    assert_eq!(err, LegalError::Unavailable("connection refused".to_owned()));
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    let port = http_cmd(CmdRec::new(
        503,
        r#"{"error":{"code":"LEGAL_COMMAND_UNAVAILABLE","message":"The Legal register is unavailable."}}"#,
    ));
    let err = run(port.comment_exact("request", "r1", "a comment", 2, "draft", &key))
        .expect_err("unavailable comment must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("The Legal register is unavailable.".to_owned())
    );
    assert!(retryable(&err));
    let port = http_cmd(CmdRec::new(
        200,
        r#"{"data":{"id":"r1","version":9,"state":"draft"}}"#,
    ));
    let err = run(port.comment_exact("request", "r1", "a comment", 2, "draft", &key))
        .expect_err("wrong version receipt must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("unexpected Legal comment response".to_owned())
    );
    assert!(retryable(&err));
    let port = http_cmd(CmdRec::new(
        200,
        r#"{"data":{"id":"r1","version":3,"state":"review"}}"#,
    ));
    let err = run(port.comment_exact("request", "r1", "a comment", 2, "draft", &key))
        .expect_err("wrong state receipt must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("unexpected Legal comment response".to_owned())
    );
}

#[test]
fn mock_default_comment_fails_closed() {
    let mock = Mock::sample();
    let err = run(mock.comment_kind("request", "r1", "a comment"))
        .expect_err("default comment must fail");
    assert_eq!(
        err,
        LegalError::Invalid("record comments are unavailable".to_owned())
    );
    let err = run(mock.comment_exact("request", "r1", "a comment", 2, "draft", "held"))
        .expect_err("default exact comment must fail");
    assert_eq!(
        err,
        LegalError::Invalid("record comments are unavailable".to_owned())
    );
}

#[test]
fn http_link_exact_forbidden_and_server_validation() {
    let key = held_link_key();
    let port = http_cmd(CmdRec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.link_exact("request", "r1", "m1", "evidence", 2, "draft", &key))
        .expect_err("forbidden link must fail");
    assert_eq!(err, LegalError::Forbidden);
    assert!(!retryable(&err));
    let port = http_cmd(CmdRec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
    ));
    let err = run(port.link_exact("request", "r1", "m1", "evidence", 2, "draft", &key))
        .expect_err("permission link must fail");
    assert_eq!(
        err,
        LegalError::Invalid("Your selected role does not grant this permission.".to_owned())
    );
    assert!(!retryable(&err));
    let port = http_cmd(CmdRec::new(
        422,
        r#"{"error":{"code":"LEGAL_INVALID","message":"Linked record is unavailable."}}"#,
    ));
    let err = run(port.link_exact("request", "r1", "m1", "evidence", 2, "draft", &key))
        .expect_err("invalid link must fail");
    assert_eq!(err, LegalError::Invalid("Linked record is unavailable.".to_owned()));
    assert!(!retryable(&err));
    let port = http_cmd(CmdRec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.link_exact("request", "r1", "m1", "evidence", 2, "draft", &key))
        .expect_err("unauthorized link must fail");
    assert_eq!(err, LegalError::Unauthorized);
}

#[test]
fn http_link_exact_result_unknown_and_unexpected_lock() {
    let key = held_link_key();
    let rec = CmdRec::down("connection refused");
    let port = http_cmd(rec.clone());
    let err = run(port.link_exact("request", "r1", "m1", "evidence", 2, "draft", &key))
        .expect_err("down link must fail");
    assert_eq!(err, LegalError::Unavailable("connection refused".to_owned()));
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    let port = http_cmd(CmdRec::new(
        503,
        r#"{"error":{"code":"LEGAL_COMMAND_UNAVAILABLE","message":"The Legal register is unavailable."}}"#,
    ));
    let err = run(port.link_exact("request", "r1", "m1", "evidence", 2, "draft", &key))
        .expect_err("unavailable link must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("The Legal register is unavailable.".to_owned())
    );
    assert!(retryable(&err));
    let port = http_cmd(CmdRec::new(
        200,
        r#"{"data":{"id":"r1","version":9,"state":"draft"}}"#,
    ));
    let err = run(port.link_exact("request", "r1", "m1", "evidence", 2, "draft", &key))
        .expect_err("wrong version receipt must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("unexpected Legal link response".to_owned())
    );
    assert!(retryable(&err));
}

#[test]
fn http_doc_exact_forbidden_and_server_validation() {
    let key = held_doc_key();
    let port = http_cmd(CmdRec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.doc_exact("request", "r1", "Agreement", "body text", 2, "draft", &key))
        .expect_err("forbidden document must fail");
    assert_eq!(err, LegalError::Forbidden);
    assert!(!retryable(&err));
    let port = http_cmd(CmdRec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
    ));
    let err = run(port.doc_exact("request", "r1", "Agreement", "body text", 2, "draft", &key))
        .expect_err("permission document must fail");
    assert_eq!(
        err,
        LegalError::Invalid("Your selected role does not grant this permission.".to_owned())
    );
    assert!(!retryable(&err));
    let port = http_cmd(CmdRec::new(
        400,
        r#"{"error":{"code":"LEGAL_INVALID","message":"Document text is not allowed."}}"#,
    ));
    let err = run(port.doc_exact("request", "r1", "Agreement", "body text", 2, "draft", &key))
        .expect_err("invalid document must fail");
    assert_eq!(err, LegalError::Invalid("Document text is not allowed.".to_owned()));
    assert!(!retryable(&err));
    let port = http_cmd(CmdRec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.doc_exact("request", "r1", "Agreement", "body text", 2, "draft", &key))
        .expect_err("unauthorized document must fail");
    assert_eq!(err, LegalError::Unauthorized);
}

#[test]
fn http_doc_exact_result_unknown_and_unexpected_lock() {
    let key = held_doc_key();
    let rec = CmdRec::down("connection refused");
    let port = http_cmd(rec.clone());
    let err = run(port.doc_exact("request", "r1", "Agreement", "body text", 2, "draft", &key))
        .expect_err("down document must fail");
    assert_eq!(err, LegalError::Unavailable("connection refused".to_owned()));
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    let port = http_cmd(CmdRec::new(
        503,
        r#"{"error":{"code":"LEGAL_COMMAND_UNAVAILABLE","message":"The Legal register is unavailable."}}"#,
    ));
    let err = run(port.doc_exact("request", "r1", "Agreement", "body text", 2, "draft", &key))
        .expect_err("unavailable document must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("The Legal register is unavailable.".to_owned())
    );
    assert!(retryable(&err));
    let port = http_cmd(CmdRec::new(
        200,
        r#"{"data":{"id":"r1","version":9,"state":"draft","documentId":"d1"}}"#,
    ));
    let err = run(port.doc_exact("request", "r1", "Agreement", "body text", 2, "draft", &key))
        .expect_err("wrong version receipt must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("unexpected Legal document response".to_owned())
    );
    assert!(retryable(&err));
}

#[test]
fn http_hold_exact_forbidden_and_server_validation() {
    let key = held_hold_key();
    let port = http_cmd(CmdRec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.hold_exact("request", "r1", "preserve for review", 2, "active", &key))
        .expect_err("forbidden hold must fail");
    assert_eq!(err, LegalError::Forbidden);
    assert!(!retryable(&err));
    let port = http_cmd(CmdRec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
    ));
    let err = run(port.hold_exact("request", "r1", "preserve for review", 2, "active", &key))
        .expect_err("permission hold must fail");
    assert_eq!(
        err,
        LegalError::Invalid("Your selected role does not grant this permission.".to_owned())
    );
    assert!(!retryable(&err));
    let port = http_cmd(CmdRec::new(
        422,
        r#"{"error":{"code":"LEGAL_INVALID","message":"Hold is not allowed."}}"#,
    ));
    let err = run(port.hold_exact("request", "r1", "preserve for review", 2, "active", &key))
        .expect_err("invalid hold must fail");
    assert_eq!(err, LegalError::Invalid("Hold is not allowed.".to_owned()));
    assert!(!retryable(&err));
    let port = http_cmd(CmdRec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.hold_exact("request", "r1", "preserve for review", 2, "active", &key))
        .expect_err("unauthorized hold must fail");
    assert_eq!(err, LegalError::Unauthorized);
}

#[test]
fn http_hold_exact_result_unknown_and_unexpected_lock() {
    let key = held_hold_key();
    let rec = CmdRec::down("connection refused");
    let port = http_cmd(rec.clone());
    let err = run(port.hold_exact("request", "r1", "preserve for review", 2, "active", &key))
        .expect_err("down hold must fail");
    assert_eq!(err, LegalError::Unavailable("connection refused".to_owned()));
    assert!(retryable(&err));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    let port = http_cmd(CmdRec::new(
        503,
        r#"{"error":{"code":"LEGAL_COMMAND_UNAVAILABLE","message":"The Legal register is unavailable."}}"#,
    ));
    let err = run(port.hold_exact("request", "r1", "preserve for review", 2, "active", &key))
        .expect_err("unavailable hold must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("The Legal register is unavailable.".to_owned())
    );
    assert!(retryable(&err));
    let port = http_cmd(CmdRec::new(
        200,
        r#"{"data":{"id":"r1","version":9,"state":"active","holdId":"legal-hold-1"}}"#,
    ));
    let err = run(port.hold_exact("request", "r1", "preserve for review", 2, "active", &key))
        .expect_err("wrong version receipt must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("unexpected Legal hold response".to_owned())
    );
    assert!(retryable(&err));
}
