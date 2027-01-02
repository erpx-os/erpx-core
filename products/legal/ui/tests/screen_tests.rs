use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::wire::valid_command_key;
use erpx_client::{Context, Transport, TransportResponse};
use erpx_legal_product_ui::port::{
    Fut, HttpLegalPort, KINDS, RECORD_SECTIONS, LEGAL_RELEASE_SCOPE, LegalDetail, LegalError,
    LegalPort,
    LegalKnowledgeSource, LegalRecord, RELATIONS, RecordActivity, RecordFacts, RecordHold,
    RecordPage, RecordReference,
    ReleaseEvidence,
    THAILAND_PACK_VERSION,
    THAILAND_REVIEW_PACK, THAILAND_TEMPLATES,
    assign_key, checked_digest, checked_knowledge_query, checked_name, checked_owner,
    checked_reason, checked_rule_id, checked_source, checked_target, checked_text, comment_key,
    doc_key, hold_key, link_key, release_review_key, release_revoke_key, release_submit_key,
    import_commit_key, record_section, thailand_commit_key, thailand_preview_key, thailand_rows,
    transition_key, valid_citation_date, valid_kind, valid_record_section, valid_relation,
};
use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use erpx_legal_product_ui::screens::{
    ComplianceRecord, ComplianceSectionRecord, ContractRecord, CorporateRecord,
    CorporateSectionRecord, KindRecord, KindSectionRecord, LicenseRecord, LicenseSectionRecord,
    MatterRecord, ObligationRecord, ObligationSectionRecord, RequestRecord, RuleRecord,
    RuleSectionRecord,
    TemplateRecord, TemplateSectionRecord, View,
    board_kind, error_line,
    executed_review_locked, kind_title, knowledge_citation_href, read_retryable, record_list_href,
    record_rows, retryable,
    text_review_approve_locked, view,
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
        r#"{"data":{"records":[],"total":0,"page":2,"counts":[],"enabled":true,"can_edit":false,"can_hold":false,"can_release_hold":false,"can_share":false},"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_requests(2)).expect("page");
    assert!(page.items.is_empty());
    assert_eq!(page.page, 2);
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
fn http_list_wrong_page_is_unavailable() {
    let port = http(Rec::new(
        200,
        r#"{"data":{"records":[],"total":0,"page":1},"context":{}}"#,
    ));
    let err = run(port.list_requests(2)).expect_err("stale page must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("malformed page in Legal response".to_owned())
    );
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
fn http_wrong_kind_identical_id_is_none_on_bridge_activity_and_record_data() {
    let rec = Rec::new(200, &det("contract", "x1", "active"));
    let port = http(rec.clone());
    assert_eq!(run(port.get_request("x1")).expect("kind mismatch"), None);
    assert_eq!(rec.calls()[0].1, api("/records/x1"));
    for kind in KINDS {
        let port = http(Rec::new(200, &det(other(kind), "x1", "active")));
        assert_eq!(
            run(port.activity_kind(kind, "x1")).expect("kind mismatch"),
            None
        );
        let port = http(Rec::new(200, &det(other(kind), "x1", "active")));
        assert_eq!(
            run(port.record_data_kind(kind, "x1")).expect("kind mismatch"),
            None
        );
    }
}

#[test]
fn http_approval_read_scoped_to_requested_record() {
    let malformed =
        LegalError::Unavailable("malformed approval route in Legal response".to_owned());
    let scoped = r#"{"data":{"instance":{"id":"ap1","record_type":"legal","record_id":"c1","state":"pending","current_step":0},"steps":[{"ordinal":0,"approver_user_id":"u9","state":"pending"}],"history":[]},"context":{}}"#;
    let rec = Rec::new(200, scoped);
    let port = http(rec.clone());
    let state = run(port.approval_kind("contract", "c1"))
        .expect("approval read")
        .expect("route present");
    assert_eq!(state.instance_id, "ap1");
    assert_eq!(state.instance_state, "pending");
    assert_eq!(state.steps.len(), 1);
    assert_eq!(state.steps[0].approver_id, "u9");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].1.ends_with("/legal/approval/c1"));
    let wrong_record = scoped.replace("\"record_id\":\"c1\"", "\"record_id\":\"c2\"");
    let port = http(Rec::new(200, &wrong_record));
    assert_eq!(
        run(port.approval_kind("contract", "c1")).expect_err("wrong record must fail"),
        malformed
    );
    let wrong_type = scoped.replace("\"record_type\":\"legal\"", "\"record_type\":\"other\"");
    let port = http(Rec::new(200, &wrong_type));
    assert_eq!(
        run(port.approval_kind("contract", "c1")).expect_err("wrong type must fail"),
        malformed
    );
    let unscoped = scoped.replace("\"record_id\":\"c1\",", "");
    let port = http(Rec::new(200, &unscoped));
    assert_eq!(
        run(port.approval_kind("contract", "c1")).expect_err("unscoped record must fail"),
        malformed
    );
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
fn home_board_denies_every_non_kind_board() {
    for board in [
        "mine",
        "citations",
        "laws",
        "reports",
        "knowledge",
        "thailand",
        "releases",
        "citation",
        "release",
    ] {
        assert_eq!(board_kind(board), None, "{board} must not route as a kind");
    }
}

#[test]
fn record_section_identity_covers_every_section_and_denies_foreign() {
    for section in RECORD_SECTIONS {
        assert!(valid_record_section(section), "{section} must be a section");
        assert_eq!(record_section(section), Some(section));
        assert!(!valid_kind(section), "{section} must not be a kind");
        assert_eq!(board_kind(section), None, "{section} must not be a board");
    }
    for kind in KINDS {
        assert!(valid_kind(kind), "{kind} must be a kind");
        assert!(!valid_record_section(kind), "{kind} must not be a section");
        assert_eq!(record_section(kind), None);
    }
    for foreign in [
        "",
        "bogus",
        "citation",
        "citations",
        "mine",
        "knowledge",
        "laws",
        "reports",
        "thailand",
        "releases",
        "Overview",
        "OVERVIEW",
        "overview ",
        " holds",
        "holds/",
        "request ",
    ] {
        assert!(
            !valid_record_section(foreign),
            "{foreign:?} must be denied as a section"
        );
        assert_eq!(record_section(foreign), None);
        assert!(!valid_kind(foreign), "{foreign:?} must be denied as a kind");
    }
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

#[test]
fn http_switching_window_replaces_company_assignment_and_user_context() {
    let empty = r#"{"data":{"records":[],"total":0,"page":1,"counts":[],"enabled":true,"can_edit":false,"can_hold":false,"can_release_hold":false,"can_share":false},"context":{}}"#;
    let rec = Rec::new(200, empty);
    let port = http(rec.clone()).with_context_user("u1");
    run(port.list_requests(1)).expect("first window page");
    let port = port
        .with_context(
            Context::new("co2", "asg2", 11, 5, None, Some("finance".to_owned()))
                .expect("second window context"),
        )
        .with_context_user("u2");
    run(port.list_requests(1)).expect("second window page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].1, api("/records?kind=request&page=1"));
    assert_eq!(calls[1].1, calls[0].1);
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
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), Some("u1"));
    assert_eq!(
        calls[1]
            .2
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-company"))
            .count(),
        1
    );
    assert_eq!(header(&calls[1].2, "x-erpx-context-company"), Some("co2"));
    assert_eq!(
        header(&calls[1].2, "x-erpx-context-assignment"),
        Some("asg2")
    );
    assert_eq!(header(&calls[1].2, "x-erpx-context-revision"), Some("11"));
    assert_eq!(
        header(&calls[1].2, "x-erpx-context-assignment-version"),
        Some("5")
    );
    assert_eq!(header(&calls[1].2, "x-erpx-workspace-branch"), None);
    assert_eq!(
        header(&calls[1].2, "x-erpx-workspace-department"),
        Some("finance")
    );
    assert_eq!(
        calls[1]
            .2
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .count(),
        1
    );
    assert_eq!(header(&calls[1].2, "x-erpx-context-user"), Some("u2"));
}

#[derive(Clone)]
struct Turn {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
    replies: Arc<Mutex<VecDeque<(u16, String)>>>,
}

impl Turn {
    fn new(replies: Vec<(u16, String)>) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            replies: Arc::new(Mutex::new(replies.into())),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for Turn {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        match self.replies.lock().expect("replies lock").pop_front() {
            Some((status, body)) => Ok(TransportResponse { status, body }),
            None => Err("no reply queued".to_owned()),
        }
    }

    fn post(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("cutover reads do not post".to_owned())
    }

    fn patch(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("cutover reads do not patch".to_owned())
    }
}

#[test]
fn http_cutover_by_id_other_company_and_late_denial_rejected() {
    let hidden = r#"{"error":{"code":"LEGAL_NOT_FOUND","message":"Legal record is unavailable in your current scope."}}"#;
    let denied = r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#;
    let turn = Turn::new(vec![
        (200, det("matter", "m1", "active")),
        (404, hidden.to_owned()),
        (404, hidden.to_owned()),
        (403, denied.to_owned()),
        (403, denied.to_owned()),
    ]);
    let port = HttpLegalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            (
                "x-erpx-context-company".to_owned(),
                "stale".to_owned(),
            ),
        ],
        turn.clone(),
    )
    .with_context(ctx())
    .with_context_user("u1");
    let detail = run(port.get_kind("matter", "m1"))
        .expect("by-id read")
        .expect("some detail");
    assert_eq!(detail.record.title, "Title m1");
    let port = port
        .with_context(
            Context::new("co2", "asg2", 11, 5, None, Some("finance".to_owned()))
                .expect("second window context"),
        )
        .with_context_user("u2");
    assert_eq!(
        run(port.get_kind("matter", "m1")).expect("other-company read"),
        None
    );
    assert_eq!(
        run(port.facts_kind("matter", "m1")).expect("other-company facts"),
        None
    );
    assert_eq!(
        run(port.get_kind("matter", "m1")).expect_err("late denial must fail"),
        LegalError::Forbidden
    );
    assert_eq!(
        run(port.facts_kind("matter", "m1")).expect_err("late facts denial must fail"),
        LegalError::Forbidden
    );
    let calls = turn.calls();
    assert_eq!(calls.len(), 5);
    for call in &calls {
        assert_eq!(call.1, api("/records/m1"));
    }
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), Some("u1"));
    for call in &calls[1..] {
        assert_eq!(
            call.2
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-company"))
                .count(),
            1
        );
        assert_eq!(header(&call.2, "x-erpx-context-company"), Some("co2"));
        assert_eq!(
            header(&call.2, "x-erpx-context-assignment"),
            Some("asg2")
        );
        assert_eq!(header(&call.2, "x-erpx-context-user"), Some("u2"));
    }
}

#[test]
fn license_detail_valid_then_hidden_after_company_switch() {
    assert_eq!(board_kind("license"), Some("license"));
    assert_eq!(kind_title("license"), "Licenses");
    assert_eq!(record_section("overview"), Some("overview"));
    let hidden = r#"{"error":{"code":"LEGAL_NOT_FOUND","message":"Legal record is unavailable in your current scope."}}"#;
    let turn = Turn::new(vec![
        (200, det("license", "lic1", "active")),
        (200, det("license", "lic1", "active")),
        (404, hidden.to_owned()),
        (404, hidden.to_owned()),
    ]);
    let port = HttpLegalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            (
                "x-erpx-context-company".to_owned(),
                "stale".to_owned(),
            ),
        ],
        turn.clone(),
    )
    .with_context(ctx())
    .with_context_user("u1");
    let detail = run(port.get_kind("license", "lic1"))
        .expect("license read")
        .expect("some license detail");
    assert_eq!(detail.record.kind, "license");
    assert_eq!(detail.record.id, "lic1");
    assert_eq!(detail.record.title, "Title lic1");
    assert_eq!(
        (detail.doc_count, detail.event_count, detail.comment_count),
        (1, 2, 3)
    );
    let rows = record_rows(&RecordPage {
        items: vec![detail.record.clone()],
        total: 1,
        page: 1,
        has_more: false,
    });
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Title lic1");
    assert_eq!(rows[0].sub, "active · high");
    assert_eq!(rows[0].amount, "2026-01-31");
    let facts = run(port.facts_kind("license", "lic1"))
        .expect("license facts")
        .expect("some license facts");
    assert_eq!(
        facts,
        RecordFacts {
            id: "lic1".to_owned(),
            version: 2,
            state: "active".to_owned(),
            can_edit: true,
            can_hold: true,
        }
    );
    let wrong_kind = http(Rec::new(200, &det("contract", "lic1", "active")));
    assert_eq!(
        run(wrong_kind.get_kind("license", "lic1")).expect("wrong-kind read"),
        None
    );
    let stale_id = http(Rec::new(200, &det("license", "lic9", "active")));
    assert_eq!(
        run(stale_id.get_kind("license", "lic1")).expect_err("stale id must fail"),
        LegalError::Unavailable("record id mismatch in Legal response".to_owned())
    );
    let port = port
        .with_context(
            Context::new("co2", "asg2", 11, 5, None, Some("finance".to_owned()))
                .expect("second window context"),
        )
        .with_context_user("u2");
    assert_eq!(
        run(port.get_kind("license", "lic1")).expect("other-company read"),
        None
    );
    assert_eq!(
        run(port.facts_kind("license", "lic1")).expect("other-company facts"),
        None
    );
    let calls = turn.calls();
    assert_eq!(calls.len(), 4);
    for call in &calls {
        assert_eq!(call.1, api("/records/lic1"));
    }
    for call in &calls[..2] {
        assert_eq!(header(&call.2, "x-erpx-context-company"), Some("co1"));
        assert_eq!(header(&call.2, "x-erpx-context-user"), Some("u1"));
    }
    for call in &calls[2..] {
        assert_eq!(
            call.2
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-company"))
                .count(),
            1
        );
        assert_eq!(header(&call.2, "x-erpx-context-company"), Some("co2"));
        assert_eq!(header(&call.2, "x-erpx-context-user"), Some("u2"));
    }
}

#[test]
fn privacy_detail_valid_then_hidden_after_company_switch() {
    assert_eq!(board_kind("privacy"), Some("privacy"));
    assert_eq!(kind_title("privacy"), "Privacy");
    assert_eq!(record_section("overview"), Some("overview"));
    let hidden = r#"{"error":{"code":"LEGAL_NOT_FOUND","message":"Legal record is unavailable in your current scope."}}"#;
    let turn = Turn::new(vec![
        (200, det("privacy", "p1", "active")),
        (200, det("privacy", "p1", "active")),
        (404, hidden.to_owned()),
        (404, hidden.to_owned()),
    ]);
    let port = HttpLegalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            (
                "x-erpx-context-company".to_owned(),
                "stale".to_owned(),
            ),
        ],
        turn.clone(),
    )
    .with_context(ctx())
    .with_context_user("u1");
    let detail = run(port.get_kind("privacy", "p1"))
        .expect("privacy read")
        .expect("some privacy detail");
    assert_eq!(detail.record.kind, "privacy");
    assert_eq!(detail.record.id, "p1");
    assert_eq!(detail.record.title, "Title p1");
    assert_eq!(
        (detail.doc_count, detail.event_count, detail.comment_count),
        (1, 2, 3)
    );
    let rows = record_rows(&RecordPage {
        items: vec![detail.record.clone()],
        total: 1,
        page: 1,
        has_more: false,
    });
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Title p1");
    assert_eq!(rows[0].sub, "active · high");
    assert_eq!(rows[0].amount, "2026-01-31");
    let facts = run(port.facts_kind("privacy", "p1"))
        .expect("privacy facts")
        .expect("some privacy facts");
    assert_eq!(
        facts,
        RecordFacts {
            id: "p1".to_owned(),
            version: 2,
            state: "active".to_owned(),
            can_edit: true,
            can_hold: true,
        }
    );
    let stale_id = http(Rec::new(200, &det("privacy", "p9", "active")));
    assert_eq!(
        run(stale_id.get_kind("privacy", "p1")).expect_err("stale id must fail"),
        LegalError::Unavailable("record id mismatch in Legal response".to_owned())
    );
    let port = port
        .with_context(
            Context::new("co2", "asg2", 11, 5, None, Some("finance".to_owned()))
                .expect("second window context"),
        )
        .with_context_user("u2");
    assert_eq!(
        run(port.get_kind("privacy", "p1")).expect("other-company read"),
        None
    );
    assert_eq!(
        run(port.facts_kind("privacy", "p1")).expect("other-company facts"),
        None
    );
    let calls = turn.calls();
    assert_eq!(calls.len(), 4);
    for call in &calls {
        assert_eq!(call.1, api("/records/p1"));
    }
    for call in &calls[..2] {
        assert_eq!(header(&call.2, "x-erpx-context-company"), Some("co1"));
        assert_eq!(header(&call.2, "x-erpx-context-user"), Some("u1"));
    }
    for call in &calls[2..] {
        assert_eq!(
            call.2
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-company"))
                .count(),
            1
        );
        assert_eq!(header(&call.2, "x-erpx-context-company"), Some("co2"));
        assert_eq!(header(&call.2, "x-erpx-context-user"), Some("u2"));
    }
}

#[test]
fn privacy_board_list_valid_then_scoped_after_company_switch() {
    assert_eq!(
        record_list_href("acme", "privacy").as_deref(),
        Some("/holdings/acme/services/legal/privacy")
    );
    let turn = Turn::new(vec![
        (200, listb("privacy", "p1", "active", 1, 1)),
        (200, listb("privacy", "p2", "active", 1, 1)),
    ]);
    let port = HttpLegalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            (
                "x-erpx-context-company".to_owned(),
                "stale".to_owned(),
            ),
        ],
        turn.clone(),
    )
    .with_context(ctx())
    .with_context_user("u1");
    let page = run(port.list_kind("privacy", 1)).expect("privacy board page");
    assert_eq!(page.total, 1);
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].id, "p1");
    assert_eq!(page.items[0].kind, "privacy");
    let rows = record_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Title p1");
    assert_eq!(rows[0].sub, "active · high");
    assert_eq!(rows[0].amount, "2026-01-31");
    let port = port
        .with_context(
            Context::new("co2", "asg2", 11, 5, None, Some("finance".to_owned()))
                .expect("second window context"),
        )
        .with_context_user("u2");
    let scoped = run(port.list_kind("privacy", 1)).expect("scoped privacy board page");
    assert_eq!(
        scoped
            .items
            .iter()
            .map(|record| record.id.as_str())
            .collect::<Vec<_>>(),
        vec!["p2"]
    );
    assert!(scoped.items.iter().all(|record| record.id != "p1"));
    let calls = turn.calls();
    assert_eq!(calls.len(), 2);
    for call in &calls {
        assert_eq!(call.0, "GET");
        assert_eq!(call.1, api("/records?kind=privacy&page=1"));
    }
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), Some("u1"));
    assert_eq!(
        calls[1]
            .2
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-company"))
            .count(),
        1
    );
    assert_eq!(header(&calls[1].2, "x-erpx-context-company"), Some("co2"));
    assert_eq!(
        header(&calls[1].2, "x-erpx-context-assignment"),
        Some("asg2")
    );
    assert_eq!(header(&calls[1].2, "x-erpx-context-user"), Some("u2"));
}

#[test]
fn http_invalid_user_replacement_drops_stale_captured_actor() {
    fn user_values<'a>(headers: &'a [(String, String)]) -> Vec<&'a str> {
        headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .map(|(_, value)| value.as_str())
            .collect()
    }
    let empty = r#"{"data":{"records":[],"total":0,"page":1,"counts":[],"enabled":true,"can_edit":false,"can_hold":false,"can_release_hold":false,"can_share":false},"context":{}}"#;
    let long = "a".repeat(257);
    for (index, replacement) in ["", "bad\tuser", long.as_str()].into_iter().enumerate() {
        let rec = Rec::new(200, empty);
        let port = HttpLegalPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
                (
                    "X-ErPx-CoNtExT-UsEr".to_owned(),
                    "stale-user".to_owned(),
                ),
            ],
            rec.clone(),
        )
        .with_context(ctx())
        .with_context_user(replacement);
        run(port.list_requests(1)).expect("page");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(
            user_values(&calls[0].2).is_empty(),
            "invalid replacement {index} must drop stale actor"
        );
        assert_eq!(header(&calls[0].2, "x-erpx-context-user"), None);
    }
    let rec = Rec::new(200, empty);
    let port = HttpLegalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            (
                "X-ERPX-CONTEXT-USER".to_owned(),
                "stale-user".to_owned(),
            ),
        ],
        rec.clone(),
    )
    .with_context(ctx());
    run(port.list_requests(1)).expect("page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(user_values(&calls[0].2).is_empty());
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), None);
    let rec = Rec::new(200, empty);
    let port = HttpLegalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            (
                "x-ERpx-context-USER".to_owned(),
                "stale-user".to_owned(),
            ),
        ],
        rec.clone(),
    )
    .with_context(ctx())
    .with_context_user("u-valid");
    run(port.list_requests(1)).expect("page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(user_values(&calls[0].2), vec!["u-valid"]);
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), Some("u-valid"));
}

#[test]
fn http_sequential_user_switch_invalid_replacement_drops_actor_a_then_valid_actor_c_works_once() {
    fn user_values<'a>(headers: &'a [(String, String)]) -> Vec<&'a str> {
        headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .map(|(_, value)| value.as_str())
            .collect()
    }
    let empty = r#"{"data":{"records":[],"total":0,"page":1,"counts":[],"enabled":true,"can_edit":false,"can_hold":false,"can_release_hold":false,"can_share":false},"context":{}}"#;
    let rec = Rec::new(200, empty);
    let port = http(rec.clone()).with_context_user("actor-a");
    run(port.list_requests(1)).expect("actor a page");
    let port = port.with_context_user("bad\tuser");
    run(port.list_requests(1)).expect("invalid replacement page");
    let port = port.with_context_user("actor-c");
    run(port.list_requests(1)).expect("actor c page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[0].1, api("/records?kind=request&page=1"));
    assert_eq!(calls[1].1, calls[0].1);
    assert_eq!(calls[2].1, calls[0].1);
    assert_eq!(user_values(&calls[0].2), vec!["actor-a"]);
    assert!(user_values(&calls[1].2).is_empty());
    assert_eq!(header(&calls[1].2, "x-erpx-context-user"), None);
    assert!(calls[1].2.iter().all(|(_, value)| value != "actor-a"));
    assert_eq!(user_values(&calls[2].2), vec!["actor-c"]);
    assert_eq!(header(&calls[2].2, "x-erpx-context-user"), Some("actor-c"));
    assert!(calls[2].2.iter().all(|(_, value)| value != "actor-a"));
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
    let body = format!(r#"{{"data":{{"id":"r1","version":3,"state":"{state40}","ownerId":"u2"}}}}"#);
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
    let rec = CmdRec::new(200, r#"{"data":{"id":"r1","version":3,"state":"draft","targetId":"m1","relation":"evidence"}}"#);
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
        r#"{"data":{"id":"r1","version":3,"state":"draft","targetId":"m1","relation":"related"}}"#,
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
    let port = http_cmd(CmdRec::new(
        200,
        r#"{"data":{"id":"other","id":"r1","version":3,"state":"review"}}"#,
    ));
    let err = run(port.transition_exact("request", "r1", "review", "ready for review", 2, "draft", &key))
        .expect_err("duplicate id receipt must fail");
    assert_eq!(err, LegalError::Unavailable("duplicate key".to_owned()));
}

#[test]
fn http_transition_retry_reuses_held_key_and_maps_permission_loss_to_invalid() {
    let key = held_transition_key();
    let (pair, port) = pair_port(&[
        (
            503,
            r#"{"error":{"code":"LEGAL_COMMAND_UNAVAILABLE","message":"The Legal register is unavailable."}}"#,
        ),
        (200, r#"{"data":{"id":"r1","version":3,"state":"review"}}"#),
    ]);
    let err = run(port.transition_exact("request", "r1", "review", "ready for review", 2, "draft", &key))
        .expect_err("unavailable transition must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("The Legal register is unavailable.".to_owned())
    );
    assert!(retryable(&err));
    assert!(read_retryable(&err));
    let done = run(port.transition_exact("request", "r1", "review", "ready for review", 2, "draft", &key))
        .expect("retry with held key");
    assert_eq!(done.version, 3);
    assert_eq!(done.state, "review");
    let calls = pair.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].3, calls[1].3);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        header(&calls[1].2, "idempotency-key")
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert!(calls[0].3.contains("\"action\":\"transition\""));
    assert!(calls[0].3.contains("\"state\":\"review\""));
    assert!(calls[0].3.contains("\"reason\":\"ready for review\""));
    assert!(calls[0].3.contains("\"expectedVersion\":2"));

    let (pair, port) = pair_port(&[
        (
            403,
            r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
        ),
        (200, r#"{"data":{"id":"r1","version":3,"state":"review"}}"#),
    ]);
    let err = run(port.transition_exact("request", "r1", "review", "ready for review", 2, "draft", &key))
        .expect_err("denied transition must fail");
    assert_eq!(
        err,
        LegalError::Invalid("Your selected role does not grant this permission.".to_owned())
    );
    assert!(!retryable(&err));
    assert!(!read_retryable(&err));
    let nonce = erpx_client::new_intent_nonce().expect("nonce");
    let fresh = transition_key("r1", 2, "review", "ready for review", &nonce).expect("command key");
    assert_ne!(fresh, key);
    let done = run(port.transition_exact("request", "r1", "review", "ready for review", 2, "draft", &fresh))
        .expect("retry with fresh key");
    assert_eq!(done.state, "review");
    let calls = pair.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].3, calls[1].3);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some(fresh.as_str()));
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
    let rec = CmdRec::new(200, r#"{"data":{"id":"r1","version":3,"state":"draft","ownerId":"u2"}}"#);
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
        r#"{"data":{"id":"r1","version":3,"state":"draft","ownerId":"u2"}}"#,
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

fn mine_http(rec: Rec) -> HttpLegalPort<Rec> {
    http(rec).with_context_user("u1")
}

#[test]
fn http_mine_list_request_shape() {
    let rec = Rec::new(200, &listb("request", "r1", "active", 61, 2));
    let port = mine_http(rec.clone());
    let page = run(port.list_mine("request", 2)).expect("mine page");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].kind, "request");
    assert_eq!(page.items[0].id, "r1");
    assert_eq!(page.total, 61);
    assert!(page.has_more);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        api("/records?kind=request&page=2&mine=true")
    );
    assert_eq!(header(&calls[0].2, "host"), Some("acme.jesadakorn.com"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-assignment"), Some("asg1"));
}

#[test]
fn http_mine_list_every_kind_request_shape() {
    for kind in KINDS {
        let rec = Rec::new(200, &listb(kind, "x1", "active", 61, 2));
        let port = mine_http(rec.clone());
        let page = run(port.list_mine(kind, 2)).expect("mine kind page");
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].kind, kind);
        assert_eq!(page.total, 61);
        assert!(page.has_more);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].1,
            api(&format!("/records?kind={kind}&page=2&mine=true"))
        );
        let port = mine_http(Rec::new(200, &listb(other(kind), "x1", "active", 1, 1)));
        let err = run(port.list_mine(kind, 1)).expect_err("wrong-kind row must fail");
        assert_eq!(
            err,
            LegalError::Unavailable("malformed record row in Legal response".to_owned())
        );
    }
}

#[test]
fn http_mine_list_rejects_row_owned_by_another_user() {
    let own = http(Rec::new(200, &listb("request", "r1", "active", 1, 1))).with_context_user("u1");
    let page = run(own.list_mine("request", 1)).expect("own mine page");
    assert_eq!(page.items[0].owner_id, "u1");
    let foreign =
        http(Rec::new(200, &listb("request", "r1", "active", 1, 1))).with_context_user("u2");
    let err = run(foreign.list_mine("request", 1)).expect_err("other-owner mine row must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("malformed record row in Legal response".to_owned())
    );
}

#[test]
fn http_mine_list_validation_stays_local() {
    let rec = Rec::new(200, "{}");
    let port = mine_http(rec.clone());
    let err = run(port.list_mine("bogus", 1)).expect_err("bad kind must fail");
    assert_eq!(
        err,
        LegalError::Invalid("unsupported legal kind: bogus".to_owned())
    );
    let err = run(port.list_mine("matter", 0)).expect_err("page zero must fail");
    assert_eq!(
        err,
        LegalError::Invalid("page must be at least 1".to_owned())
    );
    let err = run(port.list_mine("matter", 100_001)).expect_err("page past max must fail");
    assert_eq!(
        err,
        LegalError::Invalid("choose a current Legal page".to_owned())
    );
    assert!(rec.calls().is_empty());
    let rec = Rec::new(200, "{}");
    let port = HttpLegalPort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    let err = run(port.list_mine("request", 1)).expect_err("empty slug must fail");
    assert_eq!(
        err,
        LegalError::Invalid("holding slug is required".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_mine_list_denied_and_malformed() {
    let port = mine_http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.list_mine("request", 1)).expect_err("mine must be unauthorized");
    assert_eq!(err, LegalError::Unauthorized);
    assert!(retryable(&err));
    assert!(error_line(&err).contains("Sign-in required"));
    let port = mine_http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
    ));
    let err = run(port.list_mine("contract", 1)).expect_err("mine must be forbidden");
    assert_eq!(err, LegalError::Forbidden);
    assert!(!retryable(&err));
    assert!(error_line(&err).contains("does not include Legal"));
    let port = mine_http(Rec::down("connection refused"));
    let err = run(port.list_mine("matter", 1)).expect_err("mine transport must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("connection refused".to_owned())
    );
    let port = mine_http(Rec::new(
        200,
        r#"{"data":{"total":0,"page":1},"context":{}}"#,
    ));
    let err = run(port.list_mine("request", 1)).expect_err("missing records must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("missing records in Legal response".to_owned())
    );
}

#[test]
fn mock_default_mine_fails_closed() {
    let mock = Mock::sample();
    let err = run(mock.list_mine("request", 1)).expect_err("default mine must fail");
    assert_eq!(
        err,
        LegalError::Invalid("my legal work is unavailable".to_owned())
    );
}

const CITATION_DOC: &str = r#"{"kind":"document","title":"Review NDA","name":"nda.txt","item_id":"r1","document_id":"d1","version":3,"checksum":"abc123","page":null,"page_mapping":false,"section":"","text":"Reviewed passage text","notice":"Verify the passage."}"#;

const CITATION_LAW: &str = r#"{"id":"chunk9","sourceId":"law:chunk9","kind":"law","item_id":"rule1","title":"Labour Act","document_id":"d9","version":2,"checksum":"def456","text":"Statutory quotation","excerpt":"Statutory quotation","page":4,"page_mapping":true,"section":"Section 4","revision_id":"rev1","revision_label":"2024 revision","source_url":"https://example.test/law.pdf","published_on":"2024-01-01","effective_from":"2024-02-01","effective_until":null,"asOf":"2024-02-29","href":"/legal?record=rule1","originalUrl":"https://example.test/law.pdf#page=4","notice":"Independent review required."}"#;

#[test]
fn http_citation_document_request_and_receipt() {
    let rec = Rec::new(200, CITATION_DOC);
    let port = http(rec.clone());
    let citation = run(port.get_citation("document:chunk1", ""))
        .expect("document citation")
        .expect("citation found");
    assert_eq!(citation.kind, "document");
    assert_eq!(citation.title, "Review NDA");
    assert_eq!(citation.name, "nda.txt");
    assert_eq!(citation.item_id, "r1");
    assert_eq!(citation.document_id, "d1");
    assert_eq!(citation.version, 3);
    assert_eq!(citation.checksum, "abc123");
    assert_eq!(citation.page, None);
    assert!(!citation.page_mapping);
    assert_eq!(citation.section, "");
    assert_eq!(citation.text, "Reviewed passage text");
    assert_eq!(citation.notice, "Verify the passage.");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        api("/citations?sourceId=document%3Achunk1")
    );
    assert_eq!(header(&calls[0].2, "host"), Some("acme.jesadakorn.com"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-assignment"), Some("asg1"));
    assert_eq!(header(&calls[0].2, "idempotency-key"), None);
}

#[test]
fn http_citation_law_request_and_receipt() {
    let rec = Rec::new(200, CITATION_LAW);
    let port = http(rec.clone());
    let citation = run(port.get_citation("law:chunk9", "2024-02-29"))
        .expect("law citation")
        .expect("citation found");
    assert_eq!(citation.kind, "law");
    assert_eq!(citation.title, "Labour Act");
    assert_eq!(citation.item_id, "rule1");
    assert_eq!(citation.document_id, "d9");
    assert_eq!(citation.version, 2);
    assert_eq!(citation.page, Some(4));
    assert!(citation.page_mapping);
    assert_eq!(citation.section, "Section 4");
    assert_eq!(citation.revision_label, "2024 revision");
    assert_eq!(citation.published_on, "2024-01-01");
    assert_eq!(citation.effective_from, "2024-02-01");
    assert_eq!(citation.effective_until, None);
    assert_eq!(citation.as_of, "2024-02-29");
    assert_eq!(
        citation.original_url,
        "https://example.test/law.pdf#page=4"
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        api("/citations?sourceId=law%3Achunk9&asOf=2024-02-29")
    );
}

#[test]
fn http_citation_validation_stays_local() {
    let rec = Rec::new(200, CITATION_DOC);
    let port = http(rec.clone());
    for source in ["", "   ", "bad\u{0007}source"] {
        let err = run(port.get_citation(source, "")).expect_err("bad source must fail");
        assert_eq!(
            err,
            LegalError::Invalid("choose a current Legal citation source".to_owned())
        );
    }
    let long = "x".repeat(201);
    let err = run(port.get_citation(&long, "")).expect_err("long source must fail");
    assert_eq!(
        err,
        LegalError::Invalid("choose a current Legal citation source".to_owned())
    );
    for as_of in ["2023-02-29", "2024-02-30", "2024-13-01", "2024-2-29", "2024/02/29"] {
        let err = run(port.get_citation("law:chunk9", as_of))
            .expect_err("bad as-of must fail");
        assert_eq!(
            err,
            LegalError::Invalid("use a Gregorian date in YYYY-MM-DD form".to_owned())
        );
    }
    assert!(rec.calls().is_empty());
    assert_eq!(checked_source("  law:chunk9  "), Some("law:chunk9".to_owned()));
    assert_eq!(checked_source(""), None);
    assert!(valid_citation_date("2024-02-29"));
    assert!(!valid_citation_date("2023-02-29"));
    assert!(!valid_citation_date("1900-02-29"));
    assert!(valid_citation_date("2000-02-29"));
    let rec = Rec::new(200, CITATION_DOC);
    let port = HttpLegalPort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    let err = run(port.get_citation("document:chunk1", "")).expect_err("empty slug must fail");
    assert_eq!(
        err,
        LegalError::Invalid("holding slug is required".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_citation_denied_and_malformed() {
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.get_citation("document:chunk1", "")).expect_err("citation must be unauthorized");
    assert_eq!(err, LegalError::Unauthorized);
    assert!(retryable(&err));
    assert!(error_line(&err).contains("Sign-in required"));
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
    ));
    let err = run(port.get_citation("law:chunk9", "2024-02-29")).expect_err("citation must be forbidden");
    assert_eq!(err, LegalError::Forbidden);
    assert!(!retryable(&err));
    assert!(error_line(&err).contains("does not include Legal"));
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_citation("document:chunk1", "")).expect_err("citation transport must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("connection refused".to_owned())
    );
    for code in ["LEGAL_CITATION_UNAVAILABLE", "LEGAL_NOT_FOUND"] {
        let body = format!(r#"{{"error":{{"code":"{code}","message":"gone"}}}}"#);
        let port = http(Rec::new(404, &body));
        let found = run(port.get_citation("document:chunk1", "")).expect("citation absence");
        assert_eq!(found, None);
    }
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    let err = run(port.get_citation("document:chunk1", "")).expect_err("generic 404 must fail");
    assert_eq!(err, LegalError::NotFound);
    let port = http(Rec::new(
        410,
        r#"{"error":{"code":"LEGAL_DOCUMENT_DISPOSED","message":"Document content was destroyed."}}"#,
    ));
    let err = run(port.get_citation("document:chunk1", "")).expect_err("disposed must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("Document content was destroyed.".to_owned())
    );
    let port = http(Rec::new(
        422,
        r#"{"error":{"code":"LEGAL_CITATION_VALIDATION","message":"Use a Gregorian date in YYYY-MM-DD form."}}"#,
    ));
    let err = run(port.get_citation("law:chunk9", "")).expect_err("server validation must fail");
    assert_eq!(
        err,
        LegalError::Invalid("Use a Gregorian date in YYYY-MM-DD form.".to_owned())
    );
    let malformed = "malformed citation in Legal response".to_owned();
    let port = http(Rec::new(200, "not json"));
    assert!(matches!(
        run(port.get_citation("document:chunk1", "")).expect_err("bad json must fail"),
        LegalError::Unavailable(_)
    ));
    let port = http(Rec::new(
        200,
        r#"{"kind":"document","title":"Review NDA","item_id":"r1","document_id":"d1","version":3,"page":null,"page_mapping":false,"section":"","text":"t","notice":"n"}"#,
    ));
    let err = run(port.get_citation("document:chunk1", "")).expect_err("missing checksum must fail");
    assert_eq!(err, LegalError::Unavailable(malformed.clone()));
    let port = http(Rec::new(200, CITATION_DOC));
    let err = run(port.get_citation("law:chunk9", "2024-02-29"))
        .expect_err("kind mismatch must fail");
    assert_eq!(err, LegalError::Unavailable(malformed.clone()));
    let wrong_source = CITATION_LAW.replace("law:chunk9", "law:other");
    let port = http(Rec::new(200, &wrong_source));
    let err = run(port.get_citation("law:chunk9", "2024-02-29"))
        .expect_err("source mismatch must fail");
    assert_eq!(err, LegalError::Unavailable(malformed.clone()));
    let wrong_as_of = CITATION_LAW.replace("2024-02-29", "2024-01-31");
    let port = http(Rec::new(200, &wrong_as_of));
    let err = run(port.get_citation("law:chunk9", "2024-02-29"))
        .expect_err("as-of mismatch must fail");
    assert_eq!(err, LegalError::Unavailable(malformed.clone()));
    let port = http(Rec::new(200, CITATION_DOC));
    let err = run(port.get_citation("d999", "")).expect_err("document mismatch must fail");
    assert_eq!(err, LegalError::Unavailable(malformed.clone()));
    let zero_version = CITATION_DOC.replace("\"version\":3", "\"version\":0");
    let port = http(Rec::new(200, &zero_version));
    let err = run(port.get_citation("document:chunk1", "")).expect_err("zero version must fail");
    assert_eq!(err, LegalError::Unavailable(malformed));
}

#[test]
fn http_citation_replay_is_read_only() {
    let rec = Rec::new(200, CITATION_DOC);
    let port = http(rec.clone());
    let first = run(port.get_citation("document:chunk1", "")).expect("first citation");
    let second = run(port.get_citation("document:chunk1", "")).expect("second citation");
    assert_eq!(first, second);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls.iter().all(|call| call.0 == "GET"));
}

#[test]
fn mock_default_citation_fails_closed() {
    let mock = Mock::sample();
    let err = run(mock.get_citation("document:chunk1", "")).expect_err("default citation must fail");
    assert_eq!(
        err,
        LegalError::Invalid("legal citations are unavailable".to_owned())
    );
}

#[test]
fn http_citation_allowed_then_other_company_hidden() {
    let hidden =
        r#"{"error":{"code":"LEGAL_CITATION_UNAVAILABLE","message":"Citation is unavailable in your current scope."}}"#;
    let turn = Turn::new(vec![
        (200, CITATION_DOC.to_owned()),
        (404, hidden.to_owned()),
        (404, hidden.to_owned()),
    ]);
    let port = HttpLegalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            (
                "x-erpx-context-company".to_owned(),
                "stale".to_owned(),
            ),
        ],
        turn.clone(),
    )
    .with_context(ctx())
    .with_context_user("u1");
    let citation = run(port.get_citation("document:chunk1", ""))
        .expect("allowed citation")
        .expect("citation found");
    assert_eq!(citation.title, "Review NDA");
    assert_eq!(citation.item_id, "r1");
    assert_eq!(citation.document_id, "d1");
    assert_eq!(citation.version, 3);
    assert_eq!(citation.checksum, "abc123");
    assert_eq!(
        run(port.get_citation("document:gone", "")).expect("wrong id read"),
        None
    );
    let port = port
        .with_context(
            Context::new("co2", "asg2", 11, 5, None, Some("finance".to_owned()))
                .expect("second window context"),
        )
        .with_context_user("u2");
    assert_eq!(
        run(port.get_citation("document:chunk1", "")).expect("other-company read"),
        None
    );
    let calls = turn.calls();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(calls[0].1, api("/citations?sourceId=document%3Achunk1"));
    assert_eq!(calls[1].1, api("/citations?sourceId=document%3Agone"));
    assert_eq!(calls[2].1, api("/citations?sourceId=document%3Achunk1"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-assignment"), Some("asg1"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), Some("u1"));
    assert_eq!(header(&calls[1].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[1].2, "x-erpx-context-assignment"), Some("asg1"));
    assert_eq!(header(&calls[1].2, "x-erpx-context-user"), Some("u1"));
    assert_eq!(
        calls[2]
            .2
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-company"))
            .count(),
        1
    );
    assert_eq!(header(&calls[2].2, "x-erpx-context-company"), Some("co2"));
    assert_eq!(header(&calls[2].2, "x-erpx-context-assignment"), Some("asg2"));
    assert_eq!(header(&calls[2].2, "x-erpx-context-user"), Some("u2"));
}

const KNOWLEDGE_DOC: &str = r#"{"id":"chunk1","sourceId":"document:chunk1","kind":"document","item_id":"r1","title":"Review NDA","document_id":"d1","name":"nda.txt","version":3,"checksum":"abc123","text":"Reviewed passage text","excerpt":"Reviewed passage excerpt","page":null,"page_mapping":false,"section":"","text_review_id":"t1","rank":0.5}"#;

const KNOWLEDGE_LAW: &str = r#"{"id":"chunk9","sourceId":"law:chunk9","kind":"law","item_id":"rule1","title":"Labour Act","document_id":"d9","version":2,"checksum":"def456","text":"Statutory quotation","excerpt":"Statutory quotation","page":4,"page_mapping":true,"section":"Section 4","revision_id":"rev1","revision_label":"2024 revision","source_url":"https://example.test/law.pdf","published_on":"2024-01-01","effective_from":"2024-02-01","effective_until":null,"rank":0.9}"#;

const KNOWLEDGE_AUTHORED: &str = r#"{"id":"d7","sourceId":"d7","kind":"document","item_id":"r7","title":"Authored note","document_id":"d7","name":"note.txt","version":1,"checksum":"aaa111","text":"Authored body","excerpt":"Authored excerpt","page":null,"section":""}"#;

fn knowledge_body() -> String {
    format!(
        r#"{{"query":"nda","asOf":"2024-02-29","sources":[{KNOWLEDGE_DOC},{KNOWLEDGE_LAW}],"conflicts":0,"notice":"Review each cited immutable version.","authoredItems":[{KNOWLEDGE_AUTHORED}]}}"#
    )
}

#[test]
fn http_knowledge_request_and_receipt() {
    let rec = Rec::new(200, &knowledge_body());
    let port = http(rec.clone());
    let result = run(port.search_knowledge("nda", "2024-02-29")).expect("knowledge result");
    assert_eq!(result.query, "nda");
    assert_eq!(result.as_of, "2024-02-29");
    assert_eq!(result.notice, "Review each cited immutable version.");
    assert_eq!(result.conflicts, 0);
    assert_eq!(result.sources.len(), 2);
    let doc = &result.sources[0];
    assert_eq!(doc.id, "chunk1");
    assert_eq!(doc.source_id, "document:chunk1");
    assert_eq!(doc.kind, "document");
    assert_eq!(doc.item_id, "r1");
    assert_eq!(doc.title, "Review NDA");
    assert_eq!(doc.document_id, "d1");
    assert_eq!(doc.name, "nda.txt");
    assert_eq!(doc.version, 3);
    assert_eq!(doc.checksum, "abc123");
    assert_eq!(doc.excerpt, "Reviewed passage excerpt");
    assert_eq!(doc.page, None);
    assert_eq!(doc.section, "");
    let law = &result.sources[1];
    assert_eq!(law.id, "chunk9");
    assert_eq!(law.source_id, "law:chunk9");
    assert_eq!(law.kind, "law");
    assert_eq!(law.item_id, "rule1");
    assert_eq!(law.title, "Labour Act");
    assert_eq!(law.document_id, "d9");
    assert_eq!(law.name, "");
    assert_eq!(law.revision_label, "2024 revision");
    assert_eq!(law.version, 2);
    assert_eq!(law.page, Some(4));
    assert_eq!(law.section, "Section 4");
    assert_eq!(law.effective_from, "2024-02-01");
    assert_eq!(result.authored_items.len(), 1);
    assert_eq!(result.authored_items[0].source_id, "d7");
    assert_eq!(result.authored_items[0].title, "Authored note");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        api("/knowledge?q=nda&asOf=2024-02-29")
    );
    assert_eq!(header(&calls[0].2, "host"), Some("acme.jesadakorn.com"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-assignment"), Some("asg1"));
    assert_eq!(header(&calls[0].2, "idempotency-key"), None);
}

#[test]
fn http_knowledge_without_as_of_omits_param() {
    let rec = Rec::new(200, &knowledge_body());
    let port = http(rec.clone());
    let result = run(port.search_knowledge("  nda  ", "")).expect("knowledge result");
    assert_eq!(result.query, "nda");
    assert_eq!(result.as_of, "2024-02-29");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].1, api("/knowledge?q=nda"));
}

#[test]
fn http_knowledge_validation_stays_local() {
    let rec = Rec::new(200, "{}");
    let port = http(rec.clone());
    let bad_query = "search for Legal knowledge with 2 to 200 characters".to_owned();
    for query in ["", "   ", "a", "é", "bad\u{0007}query"] {
        let err = run(port.search_knowledge(query, ""))
            .expect_err("bad knowledge query must fail");
        assert_eq!(err, LegalError::Invalid(bad_query.clone()));
    }
    let long = "x".repeat(201);
    let err = run(port.search_knowledge(&long, "")).expect_err("long knowledge query must fail");
    assert_eq!(err, LegalError::Invalid(bad_query));
    for as_of in ["2023-02-29", "2024-02-30", "2024-13-01", "2024-2-29", "2024/02/29"] {
        let err = run(port.search_knowledge("nda", as_of))
            .expect_err("bad knowledge as-of must fail");
        assert_eq!(
            err,
            LegalError::Invalid("use a Gregorian date in YYYY-MM-DD form".to_owned())
        );
    }
    assert!(rec.calls().is_empty());
    assert_eq!(checked_knowledge_query("  nda  "), Some("nda".to_owned()));
    assert_eq!(checked_knowledge_query("éé"), Some("éé".to_owned()));
    assert_eq!(checked_knowledge_query("a"), None);
    let rec = Rec::new(200, "{}");
    let port = HttpLegalPort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    let err = run(port.search_knowledge("nda", "")).expect_err("empty slug must fail");
    assert_eq!(
        err,
        LegalError::Invalid("holding slug is required".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_knowledge_denied_and_malformed() {
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.search_knowledge("nda", "")).expect_err("knowledge must be unauthorized");
    assert_eq!(err, LegalError::Unauthorized);
    assert!(retryable(&err));
    assert!(error_line(&err).contains("Sign-in required"));
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
    ));
    let err = run(port.search_knowledge("nda", "2024-02-29")).expect_err("knowledge must be forbidden");
    assert_eq!(err, LegalError::Forbidden);
    assert!(!retryable(&err));
    assert!(error_line(&err).contains("does not include Legal"));
    let port = http(Rec::down("connection refused"));
    let err = run(port.search_knowledge("nda", "")).expect_err("knowledge transport must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    let err = run(port.search_knowledge("nda", "")).expect_err("generic 404 must fail");
    assert_eq!(err, LegalError::NotFound);
    let port = http(Rec::new(
        422,
        r#"{"error":{"code":"LEGAL_REQUEST_INVALID","message":"Use a search term between 2 and 200 characters."}}"#,
    ));
    let err = run(port.search_knowledge("nda", "")).expect_err("server validation must fail");
    assert_eq!(
        err,
        LegalError::Invalid("Use a search term between 2 and 200 characters.".to_owned())
    );
    let malformed = "malformed knowledge in Legal response".to_owned();
    let port = http(Rec::new(200, "not json"));
    assert!(matches!(
        run(port.search_knowledge("nda", "")).expect_err("bad json must fail"),
        LegalError::Unavailable(_)
    ));
    for body in [
        r#"{"query":"nda","asOf":"2024-02-29","conflicts":0,"notice":"n","authoredItems":[]}"#
            .to_owned(),
        r#"{"query":"nda","asOf":"2024-02-29","sources":[],"conflicts":0,"authoredItems":[]}"#
            .to_owned(),
        r#"{"query":"nda","asOf":"2024-02-29","sources":[],"conflicts":-1,"notice":"n","authoredItems":[]}"#
            .to_owned(),
        r#"{"query":"nda","asOf":"2024-02-29","sources":[],"conflicts":0,"notice":"n"}"#.to_owned(),
        knowledge_body().replace(r#""query":"nda""#, r#""query":"other""#),
        knowledge_body().replace(r#""checksum":"abc123","#, r#""#),
        knowledge_body().replace("law:chunk9", "law:other"),
        knowledge_body().replace("document:chunk1", "document:other"),
        knowledge_body().replace(r#""kind":"law""#, r#""kind":"bogus""#),
        knowledge_body().replace(r#""version":3"#, r#""version":0"#),
    ] {
        let port = http(Rec::new(200, &body));
        let err = run(port.search_knowledge("nda", "2024-02-29"))
            .expect_err("malformed knowledge must fail");
        assert_eq!(err, LegalError::Unavailable(malformed.clone()));
    }
    let port = http(Rec::new(200, &knowledge_body()));
    let err = run(port.search_knowledge("nda", "2024-01-31"))
        .expect_err("as-of mismatch must fail");
    assert_eq!(err, LegalError::Unavailable(malformed));
}

#[test]
fn http_knowledge_wrong_source_id_and_page_rejected() {
    let malformed = "malformed knowledge in Legal response".to_owned();
    let port = http(Rec::new(200, &knowledge_body()));
    let ok = run(port.search_knowledge("nda", "2024-02-29")).expect("allowed knowledge");
    assert_eq!(ok.sources[1].source_id, "law:chunk9");
    assert_eq!(ok.authored_items[0].source_id, "d7");
    for body in [
        knowledge_body().replace(r#""sourceId":"law:chunk9""#, r#""sourceId":"chunk9""#),
        knowledge_body().replace(r#""sourceId":"d7""#, r#""sourceId":"document:other""#),
        knowledge_body().replace(r#""page":4"#, r#""page":-1"#),
        knowledge_body().replace(r#""asOf":"2024-02-29""#, r#""asOf":"2024-02-30""#),
    ] {
        let port = http(Rec::new(200, &body));
        let err =
            run(port.search_knowledge("nda", "")).expect_err("wrong source identity must fail");
        assert_eq!(err, LegalError::Unavailable(malformed.clone()));
    }
}

#[test]
fn http_knowledge_replay_is_read_only() {
    let rec = Rec::new(200, &knowledge_body());
    let port = http(rec.clone());
    let first = run(port.search_knowledge("nda", "2024-02-29")).expect("first knowledge");
    let second = run(port.search_knowledge("nda", "2024-02-29")).expect("second knowledge");
    assert_eq!(first, second);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls.iter().all(|call| call.0 == "GET"));
}

#[test]
fn knowledge_citation_href_links_document_and_law_sources() {
    let document = LegalKnowledgeSource {
        id: "chunk1".to_owned(),
        source_id: "document:chunk1".to_owned(),
        kind: "document".to_owned(),
        item_id: "r1".to_owned(),
        title: "Review NDA".to_owned(),
        document_id: "d1".to_owned(),
        name: "nda.txt".to_owned(),
        revision_label: String::new(),
        version: 3,
        checksum: "abc123".to_owned(),
        excerpt: "Reviewed passage excerpt".to_owned(),
        page: None,
        section: String::new(),
        effective_from: String::new(),
    };
    let mut law = document.clone();
    law.id = "chunk9".to_owned();
    law.source_id = "law:chunk9".to_owned();
    law.kind = "law".to_owned();
    assert_eq!(
        knowledge_citation_href("acme", &document, "2024-02-29").as_deref(),
        Some("/holdings/acme/services/legal/citations/document:chunk1?asOf=2024-02-29")
    );
    assert_eq!(
        knowledge_citation_href("acme", &law, "2024-02-29").as_deref(),
        Some("/holdings/acme/services/legal/citations/law:chunk9?asOf=2024-02-29")
    );
    assert_eq!(
        knowledge_citation_href("acme", &document, "").as_deref(),
        Some("/holdings/acme/services/legal/citations/document:chunk1")
    );
    let mut raw = document.clone();
    raw.source_id = "chunk1".to_owned();
    assert_eq!(
        knowledge_citation_href("acme", &raw, "2024-02-29").as_deref(),
        Some("/holdings/acme/services/legal/citations/chunk1?asOf=2024-02-29")
    );
    assert_eq!(knowledge_citation_href("", &document, "2024-02-29"), None);
    assert_eq!(knowledge_citation_href("acme", &document, "2024-02-30"), None);
    let mut bad = document.clone();
    bad.source_id = "document/bad".to_owned();
    assert_eq!(knowledge_citation_href("acme", &bad, "2024-02-29"), None);
}

#[test]
fn mock_default_knowledge_fails_closed() {
    let mock = Mock::sample();
    let err = run(mock.search_knowledge("nda", "")).expect_err("default knowledge must fail");
    assert_eq!(
        err,
        LegalError::Invalid("legal knowledge is unavailable".to_owned())
    );
}

const LAWS_NOTICE: &str = "Official-source changes and extracted text remain pending until independently reviewed. Existing deadlines require an explicit owner decision.";

const LAWS_SOURCE: &str = r#"{"id":"src1","company_id":"co1","rule_id":"rule1","title":"Labour Act official text","source_url":"https://example.test/labour-act.pdf","state":"active","version":2,"created_by":"u1","created_at":1700000000000,"record_title":"Labour protection rule"}"#;

const LAWS_REVISION: &str = r#"{"id":"rev1","company_id":"co1","rule_id":"rule1","source_id":"src1","document_id":"d9","document_checksum":"def456","revision_label":"2024 revision","published_on":"2024-01-01","effective_from":"2024-02-01","effective_until":null,"extraction_method":"manual","inspection_id":null,"state":"pending","version":3,"created_by":"u1","created_at":1700000000000,"reviewed_by":null,"reviewed_at":null,"review_reason":null,"record_title":"Labour protection rule"}"#;

const LAWS_APPLICABILITY: &str = r#"{"id":"app1","company_id":"co1","rule_id":"rule1","revision_id":"rev1","applies":true,"basis":"All branches in Thailand","state":"pending","version":1,"created_by":"u1","created_at":1700000000000,"reviewed_by":null,"reviewed_at":null,"record_title":"Labour protection rule"}"#;

const LAWS_TEXT_REVIEW: &str = r#"{"id":"tr1","company_id":"co1","item_id":"rule1","document_id":"d9","document_checksum":"def456","extraction_method":"manual","inspection_id":null,"state":"pending","version":1,"created_by":"u1","created_at":1700000000000,"reviewed_by":null,"reviewed_at":null,"review_reason":null,"record_title":"Labour protection rule"}"#;

const LAWS_CHECK: &str = r#"{"id":"chk1","source_id":"src1","company_id":"co1","rule_id":"rule1","check_date":"2024-03-01","state":"pending_review","attempts":2,"lease_token":null,"lease_until":null,"checked_at":1709251200000,"checksum":"abc999","object_key":null,"error":null,"candidate_revision_id":"rev1","created_at":1709251200000,"record_title":"Labour protection rule"}"#;

const LAWS_CHUNK: &str = r#"{"id":"chunk9","company_id":"co1","item_id":"rule1","document_id":"d9","document_checksum":"def456","revision_id":"rev1","text_review_id":null,"page":4,"page_mapping":true,"section":"Section 4","text":"Statutory quotation","text_checksum":"xyz","record_title":"Labour protection rule"}"#;

const LAWS_IMPACT: &str = r#"{"check_id":"chk1","item_id":"r9","title":"Review Labour Act impact","state":"active","due_date":"2026-04-01","version":5}"#;

fn laws_body() -> String {
    format!(
        r#"{{"sources":[{LAWS_SOURCE}],"revisions":[{LAWS_REVISION}],"applicability":[{LAWS_APPLICABILITY}],"textReviews":[{LAWS_TEXT_REVIEW}],"checks":[{LAWS_CHECK}],"chunks":[{LAWS_CHUNK}],"impacts":[{LAWS_IMPACT}],"notice":"{LAWS_NOTICE}"}}"#
    )
}

#[test]
fn http_laws_request_and_receipt() {
    let rec = Rec::new(200, &laws_body());
    let port = http(rec.clone());
    let corpus = run(port.list_laws("")).expect("laws corpus");
    assert_eq!(corpus.notice, LAWS_NOTICE);
    assert_eq!(corpus.sources.len(), 1);
    let source = &corpus.sources[0];
    assert_eq!(source.id, "src1");
    assert_eq!(source.rule_id, "rule1");
    assert_eq!(source.title, "Labour Act official text");
    assert_eq!(source.source_url, "https://example.test/labour-act.pdf");
    assert_eq!(source.state, "active");
    assert_eq!(source.version, 2);
    assert_eq!(source.record_title, "Labour protection rule");
    assert_eq!(corpus.revisions.len(), 1);
    let revision = &corpus.revisions[0];
    assert_eq!(revision.id, "rev1");
    assert_eq!(revision.rule_id, "rule1");
    assert_eq!(revision.source_id, "src1");
    assert_eq!(revision.document_id, "d9");
    assert_eq!(revision.revision_label, "2024 revision");
    assert_eq!(revision.published_on, "2024-01-01");
    assert_eq!(revision.effective_from, "2024-02-01");
    assert_eq!(revision.effective_until, None);
    assert_eq!(revision.state, "pending");
    assert_eq!(revision.version, 3);
    assert_eq!(corpus.applicability.len(), 1);
    let entry = &corpus.applicability[0];
    assert_eq!(entry.id, "app1");
    assert_eq!(entry.rule_id, "rule1");
    assert_eq!(entry.revision_id, "rev1");
    assert!(entry.applies);
    assert_eq!(entry.basis, "All branches in Thailand");
    assert_eq!(entry.state, "pending");
    assert_eq!(entry.version, 1);
    assert_eq!(corpus.checks.len(), 1);
    let check = &corpus.checks[0];
    assert_eq!(check.id, "chk1");
    assert_eq!(check.source_id, "src1");
    assert_eq!(check.rule_id, "rule1");
    assert_eq!(check.check_date, "2024-03-01");
    assert_eq!(check.state, "pending_review");
    assert_eq!(check.attempts, 2);
    assert_eq!(check.error, None);
    assert_eq!(check.record_title, "Labour protection rule");
    assert_eq!(corpus.impacts.len(), 1);
    let impact = &corpus.impacts[0];
    assert_eq!(impact.check_id, "chk1");
    assert_eq!(impact.item_id, "r9");
    assert_eq!(impact.title, "Review Labour Act impact");
    assert_eq!(impact.state, "active");
    assert_eq!(impact.due_date, "2026-04-01");
    assert_eq!(impact.version, 5);
    assert_eq!(corpus.text_review_count, 1);
    assert_eq!(corpus.chunk_count, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(calls[0].1, api("/laws"));
    assert_eq!(header(&calls[0].2, "host"), Some("acme.jesadakorn.com"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-assignment"), Some("asg1"));
    assert_eq!(header(&calls[0].2, "idempotency-key"), None);
}

#[test]
fn http_laws_filtered_by_rule_request_shape() {
    let rec = Rec::new(200, &laws_body());
    let port = http(rec.clone());
    let corpus = run(port.list_laws("  rule1  ")).expect("filtered laws corpus");
    assert_eq!(corpus.sources.len(), 1);
    assert_eq!(corpus.sources[0].rule_id, "rule1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(calls[0].1, api("/laws?ruleId=rule1"));
}

#[test]
fn http_laws_validation_stays_local() {
    let rec = Rec::new(200, &laws_body());
    let port = http(rec.clone());
    let bad_rule = "choose a current Legal law rule".to_owned();
    for rule_id in ["bad\u{0007}rule", "rule\u{0000}1"] {
        let err = run(port.list_laws(rule_id)).expect_err("bad law rule must fail");
        assert_eq!(err, LegalError::Invalid(bad_rule.clone()));
    }
    let long = "x".repeat(201);
    let err = run(port.list_laws(&long)).expect_err("long law rule must fail");
    assert_eq!(err, LegalError::Invalid(bad_rule));
    assert!(rec.calls().is_empty());
    assert_eq!(checked_rule_id("  rule1  "), Some("rule1".to_owned()));
    assert_eq!(checked_rule_id(""), None);
    assert_eq!(checked_rule_id("   "), None);
    let rec = Rec::new(200, &laws_body());
    let port = HttpLegalPort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    let err = run(port.list_laws("rule1")).expect_err("empty slug must fail");
    assert_eq!(
        err,
        LegalError::Invalid("holding slug is required".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_laws_denied_and_malformed() {
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.list_laws("")).expect_err("laws must be unauthorized");
    assert_eq!(err, LegalError::Unauthorized);
    assert!(retryable(&err));
    assert!(error_line(&err).contains("Sign-in required"));
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
    ));
    let err = run(port.list_laws("rule1")).expect_err("laws must be forbidden");
    assert_eq!(err, LegalError::Forbidden);
    assert!(!retryable(&err));
    assert!(error_line(&err).contains("does not include Legal"));
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_laws("")).expect_err("laws transport must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    let err = run(port.list_laws("")).expect_err("generic 404 must fail");
    assert_eq!(err, LegalError::NotFound);
    let port = http(Rec::new(
        422,
        r#"{"error":{"code":"LEGAL_REQUEST_INVALID","message":"Choose a current Legal resource."}}"#,
    ));
    let err = run(port.list_laws("rule1")).expect_err("server validation must fail");
    assert_eq!(
        err,
        LegalError::Invalid("Choose a current Legal resource.".to_owned())
    );
    let malformed = "malformed laws in Legal response".to_owned();
    let port = http(Rec::new(200, "not json"));
    assert!(matches!(
        run(port.list_laws("")).expect_err("bad json must fail"),
        LegalError::Unavailable(_)
    ));
    for body in [
        laws_body().replace(r#""state":"active""#, r#""state":"bogus""#),
        laws_body().replace(r#""version":2"#, r#""version":0"#),
        laws_body().replace(r#""published_on":"2024-01-01""#, r#""published_on":"2024-13-01""#),
        laws_body().replace(r#""effective_until":null"#, r#""effective_until":"2024-02-01""#),
        laws_body().replace(r#""applies":true,"#, r#""#),
        laws_body().replace(r#""attempts":2"#, r#""attempts":-1"#),
        laws_body().replace(r#""check_date":"2024-03-01""#, r#""check_date":"2024-02-30""#),
        laws_body().replace(r#""page":4"#, r#""page":0"#),
        laws_body().replace(r#""due_date":"2026-04-01""#, r#""due_date":"2026-04-31""#),
        laws_body().replace(r#","impacts":"#, r#","xmpacts":"#),
        laws_body().replace(
            &format!(r#""notice":"{LAWS_NOTICE}""#),
            r#""xnotice":"n""#,
        ),
        r#"{"sources":[],"revisions":[],"applicability":[],"textReviews":[],"checks":[],"chunks":[],"notice":"n"}"#
            .to_owned(),
    ] {
        let port = http(Rec::new(200, &body));
        let err = run(port.list_laws("")).expect_err("malformed laws must fail");
        assert_eq!(err, LegalError::Unavailable(malformed.clone()));
    }
    let port = http(Rec::new(200, &laws_body()));
    let err = run(port.list_laws("rule9")).expect_err("rule filter mismatch must fail");
    assert_eq!(err, LegalError::Unavailable(malformed));
}

#[test]
fn http_laws_replay_is_read_only() {
    let rec = Rec::new(200, &laws_body());
    let port = http(rec.clone());
    let first = run(port.list_laws("rule1")).expect("first laws");
    let second = run(port.list_laws("rule1")).expect("second laws");
    assert_eq!(first, second);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls.iter().all(|call| call.0 == "GET"));
}

#[test]
fn http_laws_by_rule_allowed_then_other_company_not_found() {
    let turn = Turn::new(vec![
        (200, laws_body()),
        (
            404,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#.to_owned(),
        ),
    ]);
    let port = HttpLegalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        turn.clone(),
    )
    .with_context(ctx())
    .with_context_user("u1");
    let corpus = run(port.list_laws("rule1")).expect("laws corpus");
    assert_eq!(corpus.sources.len(), 1);
    assert_eq!(corpus.sources[0].id, "src1");
    assert_eq!(corpus.sources[0].rule_id, "rule1");
    assert_eq!(corpus.revisions.len(), 1);
    assert_eq!(corpus.revisions[0].rule_id, "rule1");
    assert_eq!(corpus.text_review_count, 1);
    assert_eq!(corpus.chunk_count, 1);
    let port = port
        .with_context(
            Context::new("co2", "asg2", 11, 5, None, Some("finance".to_owned()))
                .expect("second window context"),
        )
        .with_context_user("u2");
    let hidden = run(port.list_laws("rule1")).expect_err("other-company laws must be not found");
    assert_eq!(hidden, LegalError::NotFound);
    let calls = turn.calls();
    assert_eq!(calls.len(), 2);
    for call in &calls {
        assert_eq!(call.0, "GET");
        assert_eq!(call.1, api("/laws?ruleId=rule1"));
    }
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), Some("u1"));
    assert_eq!(header(&calls[1].2, "x-erpx-context-company"), Some("co2"));
    assert_eq!(header(&calls[1].2, "x-erpx-context-user"), Some("u2"));
}

#[test]
fn mock_default_laws_fails_closed() {
    let mock = Mock::sample();
    let err = run(mock.list_laws("")).expect_err("default laws must fail");
    assert_eq!(
        err,
        LegalError::Invalid("legal laws are unavailable".to_owned())
    );
}

const THAILAND_DIGEST: &str =
    "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn thailand_rows_json(count: usize) -> String {
    (0..count)
        .map(|index| {
            format!(
                r#"{{"kind":"rule","title":"Review topic {}","ownerId":"u1","data":{{"source":"https://example.test/law{}"}}}}"#,
                index + 1,
                index + 1
            )
        })
        .collect::<Vec<_>>()
        .join(",")
}

fn thailand_preview_body(digest: &str, valid: usize, error_count: usize) -> String {
    let errors = (0..error_count)
        .map(|index| {
            format!(
                r#"{{"row":{},"message":"Official source is required."}}"#,
                index + 1
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(
        r#"{{"data":{{"rows":[{}],"errors":[{}],"digest":"{}","count":{}}}}}"#,
        thailand_rows_json(valid),
        errors,
        digest,
        valid + error_count
    )
}

fn thailand_commit_body(count: usize) -> String {
    let items = (0..count)
        .map(|index| format!(r#"{{"id":"th{}","version":1}}"#, index + 1))
        .collect::<Vec<_>>()
        .join(",");
    format!(r#"{{"data":{{"items":[{}]}}}}"#, items)
}

fn held_thailand_commit_key() -> String {
    let nonce = erpx_client::new_intent_nonce().expect("nonce");
    thailand_commit_key("u1", THAILAND_DIGEST, &nonce).expect("command key")
}

fn held_import_commit_key(rows: &serde_json::Value) -> String {
    let nonce = erpx_client::new_intent_nonce().expect("nonce");
    import_commit_key(THAILAND_DIGEST, rows, &nonce).expect("command key")
}

fn thailand_two_rows() -> serde_json::Value {
    serde_json::json!([
        {"kind": "rule", "title": "Stamp duty review", "ownerId": "u1", "data": {"source": "https://example.test/stamp"}},
        {"kind": "template", "title": "Service draft", "ownerId": "u1", "data": {"templateType": "template", "variables": "company", "body": "For {{company}}"}},
    ])
}

#[derive(Clone)]
struct Pair {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
    replies: Arc<Mutex<VecDeque<(u16, String)>>>,
    gets: Arc<Mutex<VecDeque<(u16, String)>>>,
}

impl Pair {
    fn new(replies: &[(u16, &str)]) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            replies: Arc::new(Mutex::new(
                replies
                    .iter()
                    .map(|(status, body)| (*status, (*body).to_owned()))
                    .collect(),
            )),
            gets: Arc::new(Mutex::new(VecDeque::new())),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for Pair {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
            String::new(),
        ));
        match self.gets.lock().expect("gets lock").pop_front() {
            Some((status, body)) => Ok(TransportResponse { status, body }),
            None => Err("thailand imports do not read".to_owned()),
        }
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
        match self.replies.lock().expect("replies lock").pop_front() {
            Some((status, body)) => Ok(TransportResponse { status, body }),
            None => Err("no reply queued".to_owned()),
        }
    }

    fn patch(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("thailand imports do not patch".to_owned())
    }
}

fn pair_port(replies: &[(u16, &str)]) -> (Pair, HttpLegalPort<Pair>) {
    let pair = Pair::new(replies);
    let port = HttpLegalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        pair.clone(),
    )
    .with_context(ctx());
    (pair, port)
}

fn pair_chain_port(posts: &[(u16, &str)], gets: &[(u16, &str)]) -> (Pair, HttpLegalPort<Pair>) {
    let pair = Pair::new(posts);
    *pair.gets.lock().expect("gets lock") = gets
        .iter()
        .map(|(status, body)| (*status, (*body).to_owned()))
        .collect();
    let port = HttpLegalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        pair.clone(),
    )
    .with_context(ctx());
    (pair, port)
}

#[test]
fn thailand_pack_rows_match_the_server_import_schema() {
    assert_eq!(THAILAND_REVIEW_PACK.len(), 6);
    assert!(
        THAILAND_REVIEW_PACK
            .iter()
            .all(|topic| topic.1.starts_with("https://"))
    );
    assert_eq!(THAILAND_TEMPLATES.len(), 4);
    let rows = thailand_rows("  reviewer1  ").expect("pack rows");
    let items = rows.as_array().expect("rows array");
    assert_eq!(items.len(), 10);
    let first = &items[0];
    assert_eq!(first.get("kind").and_then(|value| value.as_str()), Some("rule"));
    assert_eq!(first.get("ownerId").and_then(|value| value.as_str()), Some("reviewer1"));
    let description = first
        .get("description")
        .and_then(|value| value.as_str())
        .expect("description");
    assert!(description.contains(THAILAND_PACK_VERSION));
    let data = first.get("data").expect("rule data");
    assert!(
        data.get("source")
            .and_then(|value| value.as_str())
            .is_some_and(|source| source.starts_with("https://"))
    );
    assert_eq!(data.get("effectiveDate").and_then(|value| value.as_str()), Some(""));
    assert_eq!(data.get("reviewNote").and_then(|value| value.as_str()), Some(""));
    let last = &items[9];
    assert_eq!(last.get("kind").and_then(|value| value.as_str()), Some("template"));
    let template_data = last.get("data").expect("template data");
    assert_eq!(
        template_data
            .get("templateType")
            .and_then(|value| value.as_str()),
        Some("template")
    );
    assert!(
        template_data
            .get("body")
            .and_then(|value| value.as_str())
            .is_some_and(|body| body.contains("{{"))
    );
    assert_eq!(thailand_rows(""), None);
}

#[test]
fn thailand_digest_and_key_bounds() {
    assert_eq!(
        checked_digest(THAILAND_DIGEST),
        Some(THAILAND_DIGEST.to_owned())
    );
    assert_eq!(checked_digest("abc"), None);
    assert_eq!(checked_digest(&"a".repeat(63)), None);
    assert_eq!(checked_digest(&"g".repeat(64)), None);
    assert_eq!(thailand_preview_key("u1", "short"), None);
    assert_eq!(thailand_commit_key("u1", THAILAND_DIGEST, "short"), None);
    let nonce = "a".repeat(32);
    let preview_key = thailand_preview_key("u1", &nonce).expect("preview key");
    let commit_key =
        thailand_commit_key("u1", THAILAND_DIGEST, &nonce).expect("commit key");
    assert!(valid_command_key(&preview_key));
    assert!(valid_command_key(&commit_key));
    assert_ne!(preview_key, commit_key);
}

#[test]
fn http_thailand_preview_request_and_receipt() {
    let rec = CmdRec::new(200, &thailand_preview_body(THAILAND_DIGEST, 10, 0));
    let port = http_cmd(rec.clone());
    let preview = run(port.preview_thailand("  reviewer1  ")).expect("thailand preview");
    assert_eq!(preview.digest, THAILAND_DIGEST);
    assert_eq!(preview.count, 10);
    assert!(preview.errors.is_empty());
    assert_eq!(
        preview.rows.as_array().map(Vec::len),
        Some(10)
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(calls[0].1, api(""));
    let key = header(&calls[0].2, "idempotency-key").expect("preview key header");
    assert!(valid_command_key(key));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert!(calls[0].3.contains("\"action\":\"import.preview\""));
    assert!(calls[0].3.contains("\"ownerId\":\"reviewer1\""));
    assert_eq!(calls[0].3.matches("\"kind\":\"rule\"").count(), 6);
    assert_eq!(calls[0].3.matches("\"kind\":\"template\"").count(), 4);
    assert!(calls[0].3.contains("TH-2026-09-19.1"));
}

#[test]
fn http_thailand_preview_validation_stays_local() {
    let rec = CmdRec::new(200, &thailand_preview_body(THAILAND_DIGEST, 10, 0));
    let port = http_cmd(rec.clone());
    let message = "choose the reviewer who will verify these Thailand drafts".to_owned();
    for owner in ["", "   ", "bad\u{0007}owner", "owner\u{0000}1"] {
        let err = run(port.preview_thailand(owner)).expect_err("bad owner must fail");
        assert_eq!(err, LegalError::Invalid(message.clone()));
    }
    let long = "x".repeat(201);
    let err = run(port.preview_thailand(&long)).expect_err("long owner must fail");
    assert_eq!(err, LegalError::Invalid(message));
    assert!(rec.calls().is_empty());
    let rec = CmdRec::new(200, &thailand_preview_body(THAILAND_DIGEST, 10, 0));
    let port = HttpLegalPort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    let err = run(port.preview_thailand("u1")).expect_err("empty slug must fail");
    assert_eq!(
        err,
        LegalError::Invalid("holding slug is required".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_thailand_preview_denied_and_malformed() {
    let port = http_cmd(CmdRec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.preview_thailand("u1")).expect_err("preview must be unauthorized");
    assert_eq!(err, LegalError::Unauthorized);
    assert!(retryable(&err));
    assert!(error_line(&err).contains("Sign-in required"));
    let port = http_cmd(CmdRec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.preview_thailand("u1")).expect_err("preview must be forbidden");
    assert_eq!(err, LegalError::Forbidden);
    assert!(!retryable(&err));
    let port = http_cmd(CmdRec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
    ));
    let err = run(port.preview_thailand("u1")).expect_err("preview needs legal.create");
    assert_eq!(
        err,
        LegalError::Invalid(
            "Your selected role does not grant this permission.".to_owned()
        )
    );
    let port = http_cmd(CmdRec::down("connection refused"));
    let err = run(port.preview_thailand("u1")).expect_err("preview transport must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("connection refused".to_owned())
    );
    let port = http_cmd(CmdRec::new(
        422,
        r#"{"error":{"code":"LEGAL_INVALID","message":"Choose an owner."}}"#,
    ));
    let err = run(port.preview_thailand("u1")).expect_err("preview validation must fail");
    assert_eq!(
        err,
        LegalError::Invalid("Choose an owner.".to_owned())
    );
    let malformed = "malformed thailand preview in Legal response".to_owned();
    let port = http_cmd(CmdRec::new(200, "not json"));
    assert!(matches!(
        run(port.preview_thailand("u1")).expect_err("bad json must fail"),
        LegalError::Unavailable(_)
    ));
    let port = http_cmd(CmdRec::new(200, r#"{"rows":[]}"#));
    assert!(matches!(
        run(port.preview_thailand("u1")).expect_err("missing envelope must fail"),
        LegalError::Unavailable(_)
    ));
    for body in [
        thailand_preview_body("abc", 10, 0),
        thailand_preview_body(THAILAND_DIGEST, 9, 0),
        thailand_preview_body(THAILAND_DIGEST, 10, 0)
            .replace(r#""count":10"#, r#""count":9"#),
        thailand_preview_body(THAILAND_DIGEST, 9, 1)
            .replace(r#""row":1"#, r#""row":0"#),
        thailand_preview_body(THAILAND_DIGEST, 9, 1)
            .replace("Official source is required.", ""),
        thailand_preview_body(THAILAND_DIGEST, 10, 0).replace(r#""errors":[]"#, r#""errors":{}"#),
    ] {
        let port = http_cmd(CmdRec::new(200, &body));
        let err = run(port.preview_thailand("u1")).expect_err("malformed preview must fail");
        assert_eq!(err, LegalError::Unavailable(malformed.clone()));
    }
    let preview = run(http_cmd(CmdRec::new(
        200,
        &thailand_preview_body(THAILAND_DIGEST, 9, 1),
    ))
    .preview_thailand("u1"))
    .expect("preview with one row error");
    assert_eq!(preview.errors.len(), 1);
    assert_eq!(preview.errors[0].row, 1);
    assert_eq!(preview.errors[0].message, "Official source is required.");
    assert_eq!(preview.rows.as_array().map(Vec::len), Some(9));
}

#[test]
fn http_thailand_commit_exact_request_and_receipt() {
    let rec = CmdRec::new(200, &thailand_commit_body(2));
    let port = http_cmd(rec.clone());
    let key = held_thailand_commit_key();
    let rows = thailand_two_rows();
    let done = run(port.commit_thailand_exact(
        " u1 ",
        &rows,
        THAILAND_DIGEST,
        &key,
    ))
    .expect("thailand commit");
    assert_eq!(done.ids, vec!["th1".to_owned(), "th2".to_owned()]);
    assert_eq!(done.digest, THAILAND_DIGEST);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(calls[0].1, api(""));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(key.as_str())
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert!(calls[0].3.contains("\"action\":\"import.commit\""));
    assert!(calls[0].3.contains("\"digest\":\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\""));
    assert!(calls[0].3.contains("\"title\":\"Stamp duty review\""));
    assert!(calls[0].3.contains("\"title\":\"Service draft\""));
}

#[test]
fn http_thailand_commit_exact_validation_stays_local() {
    let rec = CmdRec::new(200, &thailand_commit_body(2));
    let port = http_cmd(rec.clone());
    let key = held_thailand_commit_key();
    let rows = thailand_two_rows();
    let owner_message =
        "choose the reviewer who will verify these Thailand drafts".to_owned();
    let err = run(port.commit_thailand_exact("", &rows, THAILAND_DIGEST, &key))
        .expect_err("bad owner must fail");
    assert_eq!(err, LegalError::Invalid(owner_message));
    let digest_message =
        "preview the Thailand drafts before importing them".to_owned();
    let short_digest = "a".repeat(63);
    let nonhex_digest = "g".repeat(64);
    for digest in ["abc", short_digest.as_str(), nonhex_digest.as_str()] {
        let err = run(port.commit_thailand_exact("u1", &rows, digest, &key))
            .expect_err("bad digest must fail");
        assert_eq!(err, LegalError::Invalid(digest_message.clone()));
    }
    let import_message = "import between 1 and 100 Thailand drafts".to_owned();
    let empty = serde_json::json!([]);
    let err = run(port.commit_thailand_exact("u1", &empty, THAILAND_DIGEST, &key))
        .expect_err("empty rows must fail");
    assert_eq!(err, LegalError::Invalid(import_message.clone()));
    let not_array = serde_json::json!({"kind": "rule"});
    let err = run(port.commit_thailand_exact("u1", &not_array, THAILAND_DIGEST, &key))
        .expect_err("non-array rows must fail");
    assert_eq!(err, LegalError::Invalid(import_message.clone()));
    let many: Vec<_> = (0..101)
        .map(|index| serde_json::json!({"kind": "rule", "title": format!("Row {index}")}))
        .collect();
    let many = serde_json::Value::Array(many);
    let err = run(port.commit_thailand_exact("u1", &many, THAILAND_DIGEST, &key))
        .expect_err("too many rows must fail");
    assert_eq!(err, LegalError::Invalid(import_message));
    let err = run(port.commit_thailand_exact("u1", &rows, THAILAND_DIGEST, "short"))
        .expect_err("bad key must fail");
    assert_eq!(
        err,
        LegalError::Unavailable(
            "secure request key is unavailable; reload the page, then try again".to_owned()
        )
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_thailand_commit_exact_unexpected_receipt_is_unavailable() {
    let key = held_thailand_commit_key();
    let rows = thailand_two_rows();
    let unexpected = "unexpected thailand import response".to_owned();
    for body in [
        r#"{"data":{}}"#.to_owned(),
        thailand_commit_body(1),
        thailand_commit_body(3),
        r#"{"data":{"items":[{"id":"th1","version":2},{"id":"th2","version":1}]}}"#.to_owned(),
        r#"{"data":{"items":[{"id":"th1","version":0},{"id":"th2","version":1}]}}"#.to_owned(),
        r#"{"data":{"items":[{"id":"th1"},{"id":"th2","version":1}]}}"#.to_owned(),
        r#"{"data":{"items":[{"id":"","version":1},{"id":"th2","version":1}]}}"#.to_owned(),
        r#"{"data":{"items":[{"version":1},{"id":"th2","version":1}]}}"#.to_owned(),
        r#"{"data":{"items":[{"id":"th1","version":1},{"id":"th1","version":1}]}}"#.to_owned(),
        format!(
            r#"{{"data":{{"digest":"{}","items":[{{"id":"th1","version":1}},{{"id":"th2","version":1}}]}}}}"#,
            "b".repeat(64)
        ),
        r#"{"data":{"digest":7,"items":[{"id":"th1","version":1},{"id":"th2","version":1}]}}"#
            .to_owned(),
        r#"{"data":{"digest":null,"items":[{"id":"th1","version":1},{"id":"th2","version":1}]}}"#
            .to_owned(),
    ] {
        let port = http_cmd(CmdRec::new(200, &body));
        let err = run(port.commit_thailand_exact("u1", &rows, THAILAND_DIGEST, &key))
            .expect_err("unexpected commit receipt must fail");
        assert_eq!(err, LegalError::Unavailable(unexpected.clone()));
    }
    let port = http_cmd(CmdRec::new(200, "not json"));
    assert!(matches!(
        run(port.commit_thailand_exact("u1", &rows, THAILAND_DIGEST, &key))
            .expect_err("bad json must fail"),
        LegalError::Unavailable(_)
    ));
}

#[test]
fn http_thailand_commit_exact_matching_digest_echo_accepted() {
    let key = held_thailand_commit_key();
    let rows = thailand_two_rows();
    let body = format!(
        r#"{{"data":{{"digest":"{}","items":[{{"id":"th1","version":1}},{{"id":"th2","version":1}}]}}}}"#,
        THAILAND_DIGEST
    );
    let port = http_cmd(CmdRec::new(200, &body));
    let done = run(port.commit_thailand_exact("u1", &rows, THAILAND_DIGEST, &key))
        .expect("matching digest echo");
    assert_eq!(done.ids, vec!["th1".to_owned(), "th2".to_owned()]);
    assert_eq!(done.digest, THAILAND_DIGEST);
}

#[test]
fn http_import_commit_exact_canonical_reply() {
    let rows = thailand_two_rows();
    let key = held_import_commit_key(&rows);
    let rec = CmdRec::new(200, &thailand_commit_body(2));
    let port = http_cmd(rec.clone());
    let done = run(port.import_commit_exact(&rows, THAILAND_DIGEST, &key))
        .expect("canonical import commit");
    assert_eq!(done.ids, vec!["th1".to_owned(), "th2".to_owned()]);
    assert_eq!(done.digest, THAILAND_DIGEST);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].3.contains("\"action\":\"import.commit\""));
    assert!(calls[0]
        .3
        .contains(&format!("\"digest\":\"{THAILAND_DIGEST}\"")));
}

#[test]
fn http_import_commit_exact_unexpected_receipt_is_unavailable() {
    let rows = thailand_two_rows();
    let key = held_import_commit_key(&rows);
    let unexpected = "unexpected Legal import response".to_owned();
    for body in [
        thailand_commit_body(1),
        thailand_commit_body(3),
        r#"{"data":{"items":[{"id":"th1","version":1},{"id":"th1","version":1}]}}"#.to_owned(),
        r#"{"data":{"items":[{"id":"th1","version":2},{"id":"th2","version":1}]}}"#.to_owned(),
        format!(
            r#"{{"data":{{"digest":"{}","items":[{{"id":"th1","version":1}},{{"id":"th2","version":1}}]}}}}"#,
            "b".repeat(64)
        ),
    ] {
        let port = http_cmd(CmdRec::new(200, &body));
        let err = run(port.import_commit_exact(&rows, THAILAND_DIGEST, &key))
            .expect_err("unexpected import receipt must fail");
        assert_eq!(err, LegalError::Unavailable(unexpected.clone()));
    }
}

#[test]
fn http_thailand_commit_exact_forbidden_and_server_validation() {
    let key = held_thailand_commit_key();
    let rows = thailand_two_rows();
    let port = http_cmd(CmdRec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.commit_thailand_exact("u1", &rows, THAILAND_DIGEST, &key))
        .expect_err("forbidden commit must fail");
    assert_eq!(err, LegalError::Forbidden);
    assert!(!retryable(&err));
    assert!(error_line(&err).contains("does not include Legal"));
    let port = http_cmd(CmdRec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
    ));
    let err = run(port.commit_thailand_exact("u1", &rows, THAILAND_DIGEST, &key))
        .expect_err("commit needs legal.create");
    assert_eq!(
        err,
        LegalError::Invalid(
            "Your selected role does not grant this permission.".to_owned()
        )
    );
    assert!(!retryable(&err));
    let port = http_cmd(CmdRec::new(
        422,
        r#"{"error":{"code":"LEGAL_INVALID","message":"Import changed or contains invalid rows. Preview it again."}}"#,
    ));
    let err = run(port.commit_thailand_exact("u1", &rows, THAILAND_DIGEST, &key))
        .expect_err("stale digest must fail");
    assert_eq!(
        err,
        LegalError::Invalid(
            "Import changed or contains invalid rows. Preview it again.".to_owned()
        )
    );
    let port = http_cmd(CmdRec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.commit_thailand_exact("u1", &rows, THAILAND_DIGEST, &key))
        .expect_err("unauthorized commit must fail");
    assert_eq!(err, LegalError::Unauthorized);
    assert!(retryable(&err));
    let port = http_cmd(CmdRec::down("connection refused"));
    let err = run(port.commit_thailand_exact("u1", &rows, THAILAND_DIGEST, &key))
        .expect_err("commit transport must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("connection refused".to_owned())
    );
}

#[test]
fn http_thailand_commit_exact_replay_same_key_same_receipt() {
    let rec = CmdRec::new(200, &thailand_commit_body(2));
    let port = http_cmd(rec.clone());
    let key = held_thailand_commit_key();
    let rows = thailand_two_rows();
    let first = run(port.commit_thailand_exact("u1", &rows, THAILAND_DIGEST, &key))
        .expect("first commit");
    let second = run(port.commit_thailand_exact("u1", &rows, THAILAND_DIGEST, &key))
        .expect("replayed commit");
    assert_eq!(first, second);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].3, calls[1].3);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        header(&calls[1].2, "idempotency-key")
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
}

#[test]
fn http_thailand_preview_replay_is_read_only() {
    let rec = CmdRec::new(200, &thailand_preview_body(THAILAND_DIGEST, 10, 0));
    let port = http_cmd(rec.clone());
    let first = run(port.preview_thailand("u1")).expect("first preview");
    let second = run(port.preview_thailand("u1")).expect("second preview");
    assert_eq!(first, second);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls.iter().all(|call| call.0 == "POST" && call.1 == api("")));
    assert_eq!(calls[0].3, calls[1].3);
}

#[test]
fn http_thailand_commit_kind_preview_then_post_round_trip() {
    let preview_body = thailand_preview_body(THAILAND_DIGEST, 10, 0);
    let commit_body = thailand_commit_body(10);
    let (pair, port) = pair_port(&[(200, &preview_body), (200, &commit_body)]);
    let done = run(port.commit_thailand("u1", THAILAND_DIGEST)).expect("thailand commit");
    assert_eq!(done.digest, THAILAND_DIGEST);
    assert_eq!(done.ids.len(), 10);
    assert_eq!(done.ids[0], "th1");
    assert_eq!(done.ids[9], "th10");
    let calls = pair.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(calls[0].1, api(""));
    assert!(calls[0].3.contains("\"action\":\"import.preview\""));
    assert_eq!(calls[1].0, "POST");
    assert_eq!(calls[1].1, api(""));
    assert!(calls[1].3.contains("\"action\":\"import.commit\""));
    assert!(calls[1].3.contains("\"digest\":\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\""));
    assert!(calls[1].3.contains("\"title\":\"Review topic 1\""));
    for call in &calls {
        let key = header(&call.2, "idempotency-key").expect("key header");
        assert!(valid_command_key(key));
        assert_eq!(header(&call.2, "x-erpx-context-company"), Some("co1"));
    }
    assert_ne!(
        header(&calls[0].2, "idempotency-key"),
        header(&calls[1].2, "idempotency-key")
    );
}

#[test]
fn http_thailand_preview_exact_commit_then_relist_counts_match() {
    let pack = thailand_rows("u1").expect("pack rows");
    let preview_body = format!(
        r#"{{"data":{{"rows":{},"errors":[],"digest":"{}","count":10}}}}"#,
        pack, THAILAND_DIGEST
    );
    let commit_body = thailand_commit_body(10);
    let rule_records = (1..=6)
        .map(|index| row("rule", &format!("th{index}"), "draft"))
        .collect::<Vec<_>>()
        .join(",");
    let rule_list = format!(
        r#"{{"data":{{"records":[{}],"total":6,"page":1}},"context":{{}}}}"#,
        rule_records
    );
    let template_records = (7..=10)
        .map(|index| row("template", &format!("th{index}"), "draft"))
        .collect::<Vec<_>>()
        .join(",");
    let template_list = format!(
        r#"{{"data":{{"records":[{}],"total":4,"page":1}},"context":{{}}}}"#,
        template_records
    );
    let (pair, port) = pair_chain_port(
        &[(200, &preview_body), (200, &commit_body)],
        &[(200, &rule_list), (200, &template_list)],
    );
    let preview = run(port.preview_thailand("u1")).expect("thailand preview");
    assert!(preview.errors.is_empty());
    assert_eq!(preview.count, 10);
    let preview_count = preview.rows.as_array().map(Vec::len).expect("preview rows");
    assert_eq!(preview_count, 10);
    let key = held_thailand_commit_key();
    let done = run(port.commit_thailand_exact("u1", &preview.rows, &preview.digest, &key))
        .expect("thailand exact commit");
    assert_eq!(done.digest, THAILAND_DIGEST);
    assert_eq!(done.ids.len(), preview_count);
    assert_eq!(done.ids[0], "th1");
    assert_eq!(done.ids[9], "th10");
    let found = run(port.relist_thailand(&done.ids)).expect("thailand relist");
    assert_eq!(found, preview_count);
    assert_eq!(found, done.ids.len());
    let calls = pair.calls();
    assert_eq!(calls.len(), 4);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(calls[0].1, api(""));
    assert!(calls[0].3.contains("\"action\":\"import.preview\""));
    assert_eq!(calls[0].3.matches("\"kind\":\"rule\"").count(), 6);
    assert_eq!(calls[0].3.matches("\"kind\":\"template\"").count(), 4);
    assert_eq!(calls[1].0, "POST");
    assert_eq!(calls[1].1, api(""));
    assert!(calls[1].3.contains("\"action\":\"import.commit\""));
    assert!(calls[1]
        .3
        .contains(&format!("\"digest\":\"{THAILAND_DIGEST}\"")));
    assert_eq!(calls[1].3.matches("\"kind\":\"rule\"").count(), 6);
    assert_eq!(calls[1].3.matches("\"kind\":\"template\"").count(), 4);
    assert_eq!(header(&calls[1].2, "idempotency-key"), Some(key.as_str()));
    assert_ne!(
        header(&calls[0].2, "idempotency-key"),
        header(&calls[1].2, "idempotency-key")
    );
    assert_eq!(calls[2].0, "GET");
    assert_eq!(calls[2].1, api("/records?kind=rule&page=1"));
    assert_eq!(calls[3].0, "GET");
    assert_eq!(calls[3].1, api("/records?kind=template&page=1"));
}

#[test]
fn http_thailand_commit_kind_changed_or_error_preview_stays_local() {
    let other_digest = "b".repeat(64);
    let preview_body = thailand_preview_body(&other_digest, 10, 0);
    let (pair, port) = pair_port(&[(200, &preview_body)]);
    let err = run(port.commit_thailand("u1", THAILAND_DIGEST))
        .expect_err("changed digest must fail");
    assert_eq!(
        err,
        LegalError::Invalid(
            "thailand drafts changed since the preview; preview them again".to_owned()
        )
    );
    assert_eq!(pair.calls().len(), 1);
    let preview_body = thailand_preview_body(THAILAND_DIGEST, 9, 1);
    let (pair, port) = pair_port(&[(200, &preview_body)]);
    let err = run(port.commit_thailand("u1", THAILAND_DIGEST))
        .expect_err("error preview must fail");
    assert_eq!(
        err,
        LegalError::Invalid(
            "thailand import preview has errors; fix them, then preview again".to_owned()
        )
    );
    assert_eq!(pair.calls().len(), 1);
    let (pair, port) = pair_port(&[]);
    let err = run(port.commit_thailand("u1", "abc")).expect_err("bad digest must fail");
    assert_eq!(
        err,
        LegalError::Invalid(
            "preview the Thailand drafts before importing them".to_owned()
        )
    );
    let err = run(port.commit_thailand("", THAILAND_DIGEST))
        .expect_err("bad owner must fail");
    assert_eq!(
        err,
        LegalError::Invalid(
            "choose the reviewer who will verify these Thailand drafts".to_owned()
        )
    );
    assert!(pair.calls().is_empty());
}

#[test]
fn mock_default_thailand_fails_closed() {
    let mock = Mock::sample();
    let err = run(mock.preview_thailand("u1")).expect_err("default preview must fail");
    assert_eq!(
        err,
        LegalError::Invalid("thailand import previews are unavailable".to_owned())
    );
    let err = run(mock.commit_thailand("u1", THAILAND_DIGEST))
        .expect_err("default commit must fail");
    assert_eq!(
        err,
        LegalError::Invalid("thailand imports are unavailable".to_owned())
    );
    let rows = thailand_two_rows();
    let err = run(mock.commit_thailand_exact("u1", &rows, THAILAND_DIGEST, "key"))
        .expect_err("default exact commit must fail");
    assert_eq!(
        err,
        LegalError::Invalid("thailand imports are unavailable".to_owned())
    );
}

fn reports_body() -> String {
    r#"{"asOf":1770000000000,"registers":[{"kind":"contract","state":"active","count":31,"overdue":2,"sla_breached":1}],"upcoming":[{"id":"c1","title":"MSA Acme renewal","kind":"contract","due_date":"2026-03-31","owner_id":"u1","state":"active"}],"workflows":[{"category":"case_event","rows":[{"state":"open","count":4,"overdue":1}]},{"category":"intake","rows":[]}],"costs":[{"currency":"THB","budget_minor":150000.0,"fees_minor":42000}],"access":[{"id":"c1","title":"MSA Acme renewal","classification":"confidential","members":3,"external_shares":1}],"jobs":[{"id":"job1","item_id":"c1","kind":"extract","state":"failed","error":"Scanner unavailable","attempts":2,"created_at":1770000000000}],"invitations":[{"id":"inv1","item_id":"c1","state":"queued","error":null,"attempts":0,"created_at":"2026-02-01T00:00:00Z"}]}"#.to_owned()
}

#[test]
fn http_reports_request_and_receipt() {
    let rec = Rec::new(200, &reports_body());
    let port = http(rec.clone());
    let reports = run(port.list_reports()).expect("legal reports");
    assert_eq!(reports.as_of, 1_770_000_000_000);
    assert_eq!(reports.registers.len(), 1);
    let register = &reports.registers[0];
    assert_eq!(register.kind, "contract");
    assert_eq!(register.state, "active");
    assert_eq!(register.count, 31);
    assert_eq!(register.overdue, 2);
    assert_eq!(register.sla_breached, 1);
    assert_eq!(reports.upcoming.len(), 1);
    let upcoming = &reports.upcoming[0];
    assert_eq!(upcoming.id, "c1");
    assert_eq!(upcoming.title, "MSA Acme renewal");
    assert_eq!(upcoming.kind, "contract");
    assert_eq!(upcoming.due_date, "2026-03-31");
    assert_eq!(upcoming.owner_id, "u1");
    assert_eq!(upcoming.state, "active");
    assert_eq!(reports.workflows.len(), 2);
    assert_eq!(reports.workflows[0].category, "case_event");
    assert_eq!(reports.workflows[0].rows.len(), 1);
    assert_eq!(reports.workflows[0].rows[0].state, "open");
    assert_eq!(reports.workflows[0].rows[0].count, 4);
    assert_eq!(reports.workflows[0].rows[0].overdue, 1);
    assert_eq!(reports.workflows[1].category, "intake");
    assert!(reports.workflows[1].rows.is_empty());
    assert_eq!(reports.costs.len(), 1);
    assert_eq!(reports.costs[0].currency, "THB");
    assert_eq!(reports.costs[0].budget_minor, 150_000);
    assert_eq!(reports.costs[0].fees_minor, 42_000);
    assert_eq!(reports.access.len(), 1);
    let access = &reports.access[0];
    assert_eq!(access.id, "c1");
    assert_eq!(access.title, "MSA Acme renewal");
    assert_eq!(access.classification, "confidential");
    assert_eq!(access.members, 3);
    assert_eq!(access.external_shares, 1);
    assert_eq!(reports.jobs.len(), 1);
    let job = &reports.jobs[0];
    assert_eq!(job.id, "job1");
    assert_eq!(job.item_id, "c1");
    assert_eq!(job.kind, "extract");
    assert_eq!(job.state, "failed");
    assert_eq!(job.error, Some("Scanner unavailable".to_owned()));
    assert_eq!(job.attempts, 2);
    assert_eq!(job.created_at, "1770000000000");
    assert_eq!(reports.invitations.len(), 1);
    let invitation = &reports.invitations[0];
    assert_eq!(invitation.id, "inv1");
    assert_eq!(invitation.item_id, "c1");
    assert_eq!(invitation.state, "queued");
    assert_eq!(invitation.error, None);
    assert_eq!(invitation.attempts, 0);
    assert_eq!(invitation.created_at, "2026-02-01T00:00:00Z");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(calls[0].1, api("/reports"));
    assert_eq!(header(&calls[0].2, "host"), Some("acme.jesadakorn.com"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-assignment"), Some("asg1"));
    assert_eq!(header(&calls[0].2, "idempotency-key"), None);
}

#[test]
fn http_reports_validation_stays_local() {
    let rec = Rec::new(200, &reports_body());
    let port = HttpLegalPort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    let err = run(port.list_reports()).expect_err("empty slug must fail");
    assert_eq!(
        err,
        LegalError::Invalid("holding slug is required".to_owned())
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_reports_denied_and_malformed() {
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.list_reports()).expect_err("reports must be unauthorized");
    assert_eq!(err, LegalError::Unauthorized);
    assert!(retryable(&err));
    assert!(error_line(&err).contains("Sign-in required"));
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
    ));
    let err = run(port.list_reports()).expect_err("reports must be forbidden");
    assert_eq!(err, LegalError::Forbidden);
    assert!(!retryable(&err));
    assert!(error_line(&err).contains("does not include Legal"));
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_reports()).expect_err("reports transport must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    let err = run(port.list_reports()).expect_err("generic 404 must fail");
    assert_eq!(err, LegalError::NotFound);
    let port = http(Rec::new(
        422,
        r#"{"error":{"code":"LEGAL_REQUEST_INVALID","message":"Choose a current Legal resource."}}"#,
    ));
    let err = run(port.list_reports()).expect_err("server validation must fail");
    assert_eq!(
        err,
        LegalError::Invalid("Choose a current Legal resource.".to_owned())
    );
    let malformed = "malformed reports in Legal response".to_owned();
    let port = http(Rec::new(200, "not json"));
    assert!(matches!(
        run(port.list_reports()).expect_err("bad json must fail"),
        LegalError::Unavailable(_)
    ));
    for body in [
        reports_body().replace(r#""count":31"#, r#""count":-1"#),
        reports_body().replace(
            r#""registers":[{"kind":"contract""#,
            r#""registers":[{"kind":"bogus""#,
        ),
        reports_body().replace(r#""due_date":"2026-03-31""#, r#""due_date":"2026-02-30""#),
        reports_body().replace(r#""category":"case_event""#, r#""category":"bogus_event""#),
        reports_body().replace(r#""category":"intake""#, r#""category":"case_event""#),
        reports_body().replace(r#""budget_minor":150000.0"#, r#""budget_minor":-5"#),
        reports_body().replace(r#""fees_minor":42000"#, r#""fees_minor":42000.5"#),
        reports_body().replace(r#""attempts":2"#, r#""attempts":-1"#),
        reports_body().replace(r#""costs":"#, r#""xosts":"#),
        reports_body().replace(r#""asOf":1770000000000"#, r#""asOf":-1"#),
        reports_body().replace(r#""created_at":1770000000000"#, r#""created_at":"""#),
        reports_body().replace(
            r#""error":"Scanner unavailable""#,
            r#""error":7"#,
        ),
    ] {
        let port = http(Rec::new(200, &body));
        let err = run(port.list_reports()).expect_err("malformed reports must fail");
        assert_eq!(err, LegalError::Unavailable(malformed.clone()));
    }
}

#[test]
fn http_reports_replay_is_read_only() {
    let rec = Rec::new(200, &reports_body());
    let port = http(rec.clone());
    let first = run(port.list_reports()).expect("first reports");
    let second = run(port.list_reports()).expect("second reports");
    assert_eq!(first, second);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls.iter().all(|call| call.0 == "GET"));
}

#[test]
fn mock_default_reports_fails_closed() {
    let mock = Mock::sample();
    let err = run(mock.list_reports()).expect_err("default reports must fail");
    assert_eq!(
        err,
        LegalError::Invalid("legal reports are unavailable".to_owned())
    );
}

fn relapi(suffix: &str) -> String {
    format!("http://127.0.0.1:4100/api/v1/holdings/acme/business-readiness/releases{suffix}")
}

const RELEASE_CRITERIA: [(&str, &str, &str, &str); 7] = [
    (
        "legal_workflows",
        "Scoped Legal UAT journeys, independent review and executed copies",
        "Legal owner / QA",
        "legal.manage",
    ),
    (
        "legal_content",
        "Named legal specialist accepts rules, templates, applicability and Company policy",
        "Thai legal specialist",
        "legal.manage",
    ),
    (
        "legal_access",
        "Current assignments, confidential membership and cross-Company denial",
        "IT / Legal reviewer",
        "organization.manage",
    ),
    (
        "legal_documents",
        "Quarantine, scanner, OCR, provenance, private files and legal holds",
        "IT / Legal reviewer",
        "legal.manage",
    ),
    (
        "legal_ai",
        "Company provider policy, citation evaluation, insufficient evidence and provider failure",
        "Legal specialist / AI owner",
        "legal.manage",
    ),
    (
        "legal_release",
        "Lint, typecheck, migration upgrade and isolated production browser acceptance",
        "Engineering / QA",
        "organization.manage",
    ),
    (
        "legal_operations",
        "Jobs, email, off-machine restore (RPO 1h / RTO 4h), rollback and alerts",
        "Operations / IT",
        "organization.manage",
    ),
];

fn release_gates_value(passed_first: bool) -> serde_json::Value {
    serde_json::Value::Array(
        RELEASE_CRITERIA
            .iter()
            .enumerate()
            .map(|(index, (id, label, owner, permission))| {
                let passed = passed_first && index == 0;
                let reviewer_id: serde_json::Value =
                    if passed { serde_json::json!("u2") } else { serde_json::Value::Null };
                let reason: serde_json::Value = if passed {
                    serde_json::json!("Evidence reviewed and accepted.")
                } else {
                    serde_json::Value::Null
                };
                let reviewed_at: serde_json::Value =
                    if passed { serde_json::json!(123) } else { serde_json::Value::Null };
                serde_json::json!({
                    "id": id,
                    "label": label,
                    "owner": owner,
                    "permission": permission,
                    "state": if passed { "passed" } else { "pending" },
                    "reviewerId": reviewer_id,
                    "reason": reason,
                    "reviewedAt": reviewed_at,
                })
            })
            .collect(),
    )
}

fn release_status_value(with_release: bool) -> serde_json::Value {
    let release = if with_release {
        serde_json::json!({
            "id": "rel-1",
            "version": 2,
            "requestedBy": "u1",
            "reason": "Ready for independent review.",
            "scopeVersion": LEGAL_RELEASE_SCOPE,
            "softwareVersion": "release-abc",
            "configurationRevision": 3,
            "setupVersion": 2,
            "evidenceSha256": "a".repeat(64),
            "evidence": [],
            "revokedAt": serde_json::Value::Null,
            "createdAt": 100,
        })
    } else {
        serde_json::Value::Null
    };
    serde_json::json!({
        "state": "pending",
        "inputs": {
            "scopeVersion": LEGAL_RELEASE_SCOPE,
            "softwareVersion": "release-abc",
            "configurationRevision": 3,
            "setupVersion": 2,
            "setupAccepted": true,
            "establishmentCount": 1,
            "currencyCompatible": true,
        },
        "release": release,
        "gates": release_gates_value(with_release),
        "blockers": ["Scoped Legal UAT journeys: independent acceptance pending."],
    })
}

fn release_status_body(with_release: bool) -> String {
    format!(
        "{{\"data\":{},\"context\":{{}}}}",
        release_status_value(with_release)
    )
}

fn runtime_health_body() -> String {
    r#"{"data":{"companyReady":true,"notice":"Legal jobs are running.","tasks":[{"task":"document_processing","heartbeat_at":200,"last_success_at":190,"failure_count":0,"last_error":null,"stale":false},{"task":"legal_worker","heartbeat_at":0,"last_success_at":90,"failure_count":2,"last_error":"boom","stale":true}]},"context":{}}"#.to_owned()
}

fn release_evidence() -> Vec<ReleaseEvidence> {
    RELEASE_CRITERIA
        .iter()
        .enumerate()
        .map(|(index, (id, ..))| ReleaseEvidence {
            criterion_id: (*id).to_owned(),
            summary: "Evidence supplied for this criterion.".to_owned(),
            reference: format!("evidence/{}.txt", index + 1),
            sha256: format!("{:064x}", index + 1),
        })
        .collect()
}

fn held_release_submit_key() -> String {
    let nonce = erpx_client::new_intent_nonce().expect("nonce");
    release_submit_key(
        LEGAL_RELEASE_SCOPE,
        "release-abc",
        3,
        2,
        "Ready for independent review.",
        &release_evidence(),
        &nonce,
    )
    .expect("submit key")
}

fn held_release_review_key() -> String {
    let nonce = erpx_client::new_intent_nonce().expect("nonce");
    release_review_key(
        "rel-1",
        2,
        "legal_workflows",
        "passed",
        "Evidence reviewed and accepted.",
        &nonce,
    )
    .expect("review key")
}

fn held_release_revoke_key() -> String {
    let nonce = erpx_client::new_intent_nonce().expect("nonce");
    release_revoke_key("rel-1", 2, "Gate closed for correction.", &nonce).expect("revoke key")
}

#[test]
fn release_key_bounds() {
    let evidence = release_evidence();
    let nonce = erpx_client::new_intent_nonce().expect("nonce");
    let key = release_submit_key(
        LEGAL_RELEASE_SCOPE,
        "release-abc",
        3,
        2,
        "Ready",
        &evidence,
        &nonce,
    )
    .expect("submit key");
    assert!(valid_command_key(&key));
    assert_eq!(
        release_submit_key(LEGAL_RELEASE_SCOPE, "release-abc", 3, 2, "Ready", &evidence, ""),
        None
    );
    assert_eq!(
        release_submit_key(LEGAL_RELEASE_SCOPE, "release-abc", 3, 2, "Ready", &evidence, "nope"),
        None
    );
    assert_eq!(release_review_key("rel-1", 2, "legal_ai", "passed", "Ok", ""), None);
    assert_eq!(release_revoke_key("rel-1", 2, "Because", "nope"), None);
}

#[test]
fn http_release_status_request_and_receipt() {
    let rec = Rec::new(200, &release_status_body(true));
    let port = http(rec.clone());
    let status = run(port.release_status()).expect("release status");
    assert_eq!(status.state, "pending");
    assert_eq!(status.inputs.scope_version, LEGAL_RELEASE_SCOPE);
    assert_eq!(status.inputs.software_version, "release-abc");
    assert_eq!(status.inputs.configuration_revision, 3);
    assert_eq!(status.inputs.setup_version, 2);
    assert!(status.inputs.setup_accepted);
    assert!(status.inputs.currency_compatible);
    let release = status.release.as_ref().expect("submitted release");
    assert_eq!(release.id, "rel-1");
    assert_eq!(release.version, 2);
    assert_eq!(release.requested_by, "u1");
    assert_eq!(release.revoked_at, None);
    assert_eq!(status.gates.len(), 7);
    assert_eq!(status.gates[0].id, "legal_workflows");
    assert_eq!(status.gates[0].state, "passed");
    assert_eq!(status.gates[0].reviewer_id.as_deref(), Some("u2"));
    assert_eq!(status.gates[0].reviewed_at, Some(123));
    assert_eq!(status.gates[1].state, "pending");
    assert_eq!(status.gates[1].reviewer_id, None);
    assert_eq!(status.blockers.len(), 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(calls[0].1, api("/release-acceptance"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_release_status_plain_body() {
    let body = release_status_value(true).to_string();
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let status = run(port.release_status()).expect("plain release status");
    assert_eq!(status.state, "pending");
    assert_eq!(status.inputs.scope_version, LEGAL_RELEASE_SCOPE);
    assert_eq!(
        status.release.as_ref().expect("submitted release").id,
        "rel-1"
    );
    assert_eq!(status.gates.len(), 7);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].1, api("/release-acceptance"));
    let port = http(Rec::new(200, "{}"));
    let err = run(port.release_status()).expect_err("empty plain status must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("malformed release status in Legal response".to_owned())
    );
}

#[test]
fn http_release_status_without_release_and_replay() {
    let rec = Rec::new(200, &release_status_body(false));
    let port = http(rec.clone());
    let first = run(port.release_status()).expect("first status");
    let second = run(port.release_status()).expect("second status");
    assert_eq!(first, second);
    assert!(first.release.is_none());
    assert!(first.gates.iter().all(|gate| gate.state == "pending"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls.iter().all(|call| call.0 == "GET"));
}

#[test]
fn http_release_status_denied_and_malformed() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.release_status()).expect_err("forbidden status must fail");
    assert_eq!(err, LegalError::Forbidden);
    assert!(!retryable(&err));
    assert!(error_line(&err).contains("does not include Legal"));
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.release_status()).expect_err("unauthorized status must fail");
    assert_eq!(err, LegalError::Unauthorized);
    assert!(retryable(&err));
    let port = http(Rec::down("connection refused"));
    let err = run(port.release_status()).expect_err("status transport must fail");
    assert_eq!(err, LegalError::Unavailable("connection refused".to_owned()));
    let malformed = "malformed release status in Legal response".to_owned();
    let mut wrong_order = release_status_value(true);
    wrong_order["gates"][0]["id"] = serde_json::json!("legal_operations");
    let mut short_gates = release_status_value(true);
    short_gates["gates"]
        .as_array_mut()
        .expect("gates array")
        .pop();
    let mut bad_state = release_status_value(true);
    bad_state["state"] = serde_json::json!("green");
    let mut bad_gate_state = release_status_value(true);
    bad_gate_state["gates"][0]["state"] = serde_json::json!("failed");
    let mut wrong_scope = release_status_value(true);
    wrong_scope["inputs"]["scopeVersion"] = serde_json::json!("thai-hotel-v1-crm-analytics");
    for value in [wrong_order, short_gates, bad_state, bad_gate_state, wrong_scope] {
        let body = format!("{{\"data\":{value}}}");
        let port = http(Rec::new(200, &body));
        let err = run(port.release_status()).expect_err("malformed status must fail");
        assert_eq!(err, LegalError::Unavailable(malformed.clone()));
    }
    let port = http(Rec::new(200, r#"{"data":{}}"#));
    let err = run(port.release_status()).expect_err("empty status must fail");
    assert_eq!(err, LegalError::Unavailable(malformed));
}

#[test]
fn http_runtime_health_request_denied_and_malformed() {
    let rec = Rec::new(200, &runtime_health_body());
    let port = http(rec.clone());
    let health = run(port.runtime_health()).expect("runtime health");
    assert!(health.company_ready);
    assert_eq!(health.notice, "Legal jobs are running.");
    assert_eq!(health.tasks.len(), 2);
    assert_eq!(health.tasks[0].task, "document_processing");
    assert!(!health.tasks[0].stale);
    assert_eq!(health.tasks[0].last_error, None);
    assert!(health.tasks[1].stale);
    assert_eq!(health.tasks[1].failure_count, 2);
    assert_eq!(health.tasks[1].last_error.as_deref(), Some("boom"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(calls[0].1, api("/runtime-health"));
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.runtime_health()).expect_err("forbidden health must fail");
    assert_eq!(err, LegalError::Forbidden);
    let port = http(Rec::new(200, r#"{"data":{"companyReady":true,"notice":"x"}}"#));
    let err = run(port.runtime_health()).expect_err("malformed health must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("malformed worker health in Legal response".to_owned())
    );
}

#[test]
fn http_runtime_health_plain_body() {
    let port = http(Rec::new(
        200,
        r#"{"companyReady":true,"notice":"Legal jobs are running.","tasks":[{"task":"document_processing","heartbeat_at":200,"last_success_at":190,"failure_count":0,"last_error":null,"stale":false},{"task":"legal_worker","heartbeat_at":0,"last_success_at":90,"failure_count":2,"last_error":"boom","stale":true}]}"#,
    ));
    let health = run(port.runtime_health()).expect("plain runtime health");
    assert!(health.company_ready);
    assert_eq!(health.notice, "Legal jobs are running.");
    assert_eq!(health.tasks.len(), 2);
    assert!(health.tasks[1].stale);
    assert_eq!(health.tasks[1].last_error.as_deref(), Some("boom"));
    let port = http(Rec::new(200, r#"{"companyReady":true,"notice":"x"}"#));
    let err = run(port.runtime_health()).expect_err("malformed plain health must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("malformed worker health in Legal response".to_owned())
    );
}

#[test]
fn mock_default_release_fails_closed() {
    let mock = Mock::sample();
    let err = run(mock.release_status()).expect_err("default status must fail");
    assert_eq!(
        err,
        LegalError::Invalid("legal release status is unavailable".to_owned())
    );
    let err = run(mock.runtime_health()).expect_err("default health must fail");
    assert_eq!(
        err,
        LegalError::Invalid("legal worker health is unavailable".to_owned())
    );
    let evidence = release_evidence();
    let err = run(mock.submit_release("Ready for review.", &evidence))
        .expect_err("default submit must fail");
    assert_eq!(
        err,
        LegalError::Invalid("release submissions are unavailable".to_owned())
    );
    let err = run(mock.submit_release_exact(
        LEGAL_RELEASE_SCOPE,
        "release-abc",
        3,
        2,
        "Ready for review.",
        &evidence,
        "key",
    ))
    .expect_err("default exact submit must fail");
    assert_eq!(
        err,
        LegalError::Invalid("release submissions are unavailable".to_owned())
    );
    let err = run(mock.review_release("rel-1", "legal_ai", "passed", "Reviewed."))
        .expect_err("default review must fail");
    assert_eq!(
        err,
        LegalError::Invalid("release reviews are unavailable".to_owned())
    );
    let err = run(mock.review_release_exact("rel-1", "legal_ai", "passed", "Reviewed.", 2, "key"))
        .expect_err("default exact review must fail");
    assert_eq!(
        err,
        LegalError::Invalid("release reviews are unavailable".to_owned())
    );
    let err = run(mock.revoke_release("rel-1", "Gate closed."))
        .expect_err("default revoke must fail");
    assert_eq!(
        err,
        LegalError::Invalid("release revocations are unavailable".to_owned())
    );
    let err = run(mock.revoke_release_exact("rel-1", "Gate closed.", 2, "key"))
        .expect_err("default exact revoke must fail");
    assert_eq!(
        err,
        LegalError::Invalid("release revocations are unavailable".to_owned())
    );
}

#[test]
fn http_submit_release_exact_request_and_receipt() {
    let rec = CmdRec::new(
        200,
        r#"{"data":{"id":"rel-9","version":1,"state":"pending"}}"#,
    );
    let port = http_cmd(rec.clone());
    let key = held_release_submit_key();
    let evidence = release_evidence();
    let done = run(port.submit_release_exact(
        LEGAL_RELEASE_SCOPE,
        " release-abc ",
        3,
        2,
        " Ready for independent review. ",
        &evidence,
        &key,
    ))
    .expect("submit release");
    assert_eq!(done.id, "rel-9");
    assert_eq!(done.version, 1);
    assert_eq!(done.state, "pending");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(calls[0].1, relapi(""));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(key.as_str())
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert!(calls[0].3.contains("\"scopeVersion\":\"legal-th-operations-v1\""));
    assert!(calls[0].3.contains("\"softwareVersion\":\"release-abc\""));
    assert!(calls[0].3.contains("\"expectedConfigurationRevision\":3"));
    assert!(calls[0].3.contains("\"expectedSetupVersion\":2"));
    assert!(calls[0].3.contains("\"reason\":\"Ready for independent review.\""));
    assert!(calls[0].3.contains("\"criterionId\":\"legal_workflows\""));
    assert!(calls[0].3.contains("\"criterionId\":\"legal_operations\""));
    assert!(calls[0].3.contains("\"reference\":\"evidence/1.txt\""));
    assert!(calls[0].3.contains(&format!("\"sha256\":\"{:064x}\"", 1)));
}

#[test]
fn http_submit_release_exact_validation_stays_local() {
    let rec = CmdRec::new(
        200,
        r#"{"data":{"id":"rel-9","version":1,"state":"pending"}}"#,
    );
    let port = http_cmd(rec.clone());
    let key = held_release_submit_key();
    let evidence = release_evidence();
    let reason_message = "record a reason between 3 and 2000 characters".to_owned();
    let evidence_message = "supply evidence for every acceptance criterion".to_owned();
    let err = run(port.submit_release_exact(
        "thai-hotel-v1-crm-analytics",
        "release-abc",
        3,
        2,
        "Ready for independent review.",
        &evidence,
        &key,
    ))
    .expect_err("bad scope must fail");
    assert_eq!(
        err,
        LegalError::Invalid("choose the legal release scope".to_owned())
    );
    for software in ["", "   "] {
        let err = run(port.submit_release_exact(
            LEGAL_RELEASE_SCOPE,
            software,
            3,
            2,
            "Ready for independent review.",
            &evidence,
            &key,
        ))
        .expect_err("bad software must fail");
        assert_eq!(
            err,
            LegalError::Invalid("review the current build before submitting".to_owned())
        );
    }
    for (revision, setup) in [(-1, 2), (3, 0)] {
        let err = run(port.submit_release_exact(
            LEGAL_RELEASE_SCOPE,
            "release-abc",
            revision,
            setup,
            "Ready for independent review.",
            &evidence,
            &key,
        ))
        .expect_err("bad revisions must fail");
        assert_eq!(
            err,
            LegalError::Invalid("review the current Company setup before submitting".to_owned())
        );
    }
    let err = run(port.submit_release_exact(
        LEGAL_RELEASE_SCOPE,
        "release-abc",
        3,
        2,
        "ab",
        &evidence,
        &key,
    ))
    .expect_err("short reason must fail");
    assert_eq!(err, LegalError::Invalid(reason_message.clone()));
    let mut missing = evidence.clone();
    missing.pop();
    let err = run(port.submit_release_exact(
        LEGAL_RELEASE_SCOPE,
        "release-abc",
        3,
        2,
        "Ready for independent review.",
        &missing,
        &key,
    ))
    .expect_err("missing criterion must fail");
    assert_eq!(err, LegalError::Invalid(evidence_message.clone()));
    let mut duplicate = evidence.clone();
    duplicate[1].criterion_id = duplicate[0].criterion_id.clone();
    let err = run(port.submit_release_exact(
        LEGAL_RELEASE_SCOPE,
        "release-abc",
        3,
        2,
        "Ready for independent review.",
        &duplicate,
        &key,
    ))
    .expect_err("duplicate criterion must fail");
    assert_eq!(err, LegalError::Invalid(evidence_message.clone()));
    let mut unknown = evidence.clone();
    unknown[0].criterion_id = "hotel".to_owned();
    let err = run(port.submit_release_exact(
        LEGAL_RELEASE_SCOPE,
        "release-abc",
        3,
        2,
        "Ready for independent review.",
        &unknown,
        &key,
    ))
    .expect_err("unknown criterion must fail");
    assert_eq!(err, LegalError::Invalid(evidence_message.clone()));
    let mut empty_ref = evidence.clone();
    empty_ref[0].reference = "  ".to_owned();
    let err = run(port.submit_release_exact(
        LEGAL_RELEASE_SCOPE,
        "release-abc",
        3,
        2,
        "Ready for independent review.",
        &empty_ref,
        &key,
    ))
    .expect_err("empty reference must fail");
    assert_eq!(err, LegalError::Invalid(evidence_message.clone()));
    for bad_sha in ["A".repeat(64), "a".repeat(63), "g".repeat(64)] {
        let mut bad = evidence.clone();
        bad[0].sha256 = bad_sha;
        let err = run(port.submit_release_exact(
            LEGAL_RELEASE_SCOPE,
            "release-abc",
            3,
            2,
            "Ready for independent review.",
            &bad,
            &key,
        ))
        .expect_err("bad sha must fail");
        assert_eq!(err, LegalError::Invalid(evidence_message.clone()));
    }
    let mut short_summary = evidence.clone();
    short_summary[0].summary = "ab".to_owned();
    let err = run(port.submit_release_exact(
        LEGAL_RELEASE_SCOPE,
        "release-abc",
        3,
        2,
        "Ready for independent review.",
        &short_summary,
        &key,
    ))
    .expect_err("short summary must fail");
    assert_eq!(err, LegalError::Invalid(evidence_message));
    let err = run(port.submit_release_exact(
        LEGAL_RELEASE_SCOPE,
        "release-abc",
        3,
        2,
        "Ready for independent review.",
        &evidence,
        "short",
    ))
    .expect_err("bad key must fail");
    assert_eq!(
        err,
        LegalError::Unavailable(
            "secure request key is unavailable; reload the page, then try again".to_owned()
        )
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_submit_release_exact_unexpected_forbidden_and_replay() {
    let key = held_release_submit_key();
    let evidence = release_evidence();
    let unexpected = "unexpected release submission response".to_owned();
    for body in [
        r#"{"data":{}}"#.to_owned(),
        r#"{"data":{"id":"rel-9","version":2,"state":"pending"}}"#.to_owned(),
        r#"{"data":{"id":"rel-9","version":1,"state":"passed"}}"#.to_owned(),
        r#"{"data":{"id":"","version":1,"state":"pending"}}"#.to_owned(),
        r#"{"data":{"version":1,"state":"pending"}}"#.to_owned(),
    ] {
        let port = http_cmd(CmdRec::new(200, &body));
        let err = run(port.submit_release_exact(
            LEGAL_RELEASE_SCOPE,
            "release-abc",
            3,
            2,
            "Ready for independent review.",
            &evidence,
            &key,
        ))
        .expect_err("unexpected submit receipt must fail");
        assert_eq!(err, LegalError::Unavailable(unexpected.clone()));
    }
    let port = http_cmd(CmdRec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.submit_release_exact(
        LEGAL_RELEASE_SCOPE,
        "release-abc",
        3,
        2,
        "Ready for independent review.",
        &evidence,
        &key,
    ))
    .expect_err("forbidden submit must fail");
    assert_eq!(err, LegalError::Forbidden);
    assert!(!retryable(&err));
    assert!(error_line(&err).contains("does not include Legal"));
    let port = http_cmd(CmdRec::new(
        422,
        r#"{"error":{"code":"RELEASE_INPUTS_CHANGED","message":"Review the current build, Company setup and configuration before submitting."}}"#,
    ));
    let err = run(port.submit_release_exact(
        LEGAL_RELEASE_SCOPE,
        "release-abc",
        3,
        2,
        "Ready for independent review.",
        &evidence,
        &key,
    ))
    .expect_err("stale inputs must fail");
    assert_eq!(
        err,
        LegalError::Invalid(
            "Review the current build, Company setup and configuration before submitting."
                .to_owned()
        )
    );
    let port = http_cmd(CmdRec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.submit_release_exact(
        LEGAL_RELEASE_SCOPE,
        "release-abc",
        3,
        2,
        "Ready for independent review.",
        &evidence,
        &key,
    ))
    .expect_err("unauthorized submit must fail");
    assert_eq!(err, LegalError::Unauthorized);
    assert!(retryable(&err));
    let port = http_cmd(CmdRec::down("connection refused"));
    let err = run(port.submit_release_exact(
        LEGAL_RELEASE_SCOPE,
        "release-abc",
        3,
        2,
        "Ready for independent review.",
        &evidence,
        &key,
    ))
    .expect_err("submit transport must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("connection refused".to_owned())
    );
    let rec = CmdRec::new(
        200,
        r#"{"data":{"id":"rel-9","version":1,"state":"pending"}}"#,
    );
    let port = http_cmd(rec.clone());
    let first = run(port.submit_release_exact(
        LEGAL_RELEASE_SCOPE,
        "release-abc",
        3,
        2,
        "Ready for independent review.",
        &evidence,
        &key,
    ))
    .expect("first submit");
    let second = run(port.submit_release_exact(
        LEGAL_RELEASE_SCOPE,
        "release-abc",
        3,
        2,
        "Ready for independent review.",
        &evidence,
        &key,
    ))
    .expect("replayed submit");
    assert_eq!(first, second);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].3, calls[1].3);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        header(&calls[1].2, "idempotency-key")
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
}

#[test]
fn http_submit_release_facts_then_post_round_trip() {
    let dual = Dual::new(
        &release_status_body(false),
        r#"{"data":{"id":"rel-9","version":1,"state":"pending"}}"#,
    );
    let port = HttpLegalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        dual.clone(),
    )
    .with_context(ctx());
    let evidence = release_evidence();
    let done = run(port.submit_release("Ready for independent review.", &evidence))
        .expect("submit via status");
    assert_eq!(done.id, "rel-9");
    assert_eq!(done.version, 1);
    let calls = dual.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(calls[0].1, api("/release-acceptance"));
    assert_eq!(calls[1].0, "POST");
    assert_eq!(calls[1].1, relapi(""));
    assert!(valid_command_key(
        header(&calls[1].2, "idempotency-key").expect("submit key header")
    ));
    assert!(calls[1].3.contains("\"expectedConfigurationRevision\":3"));
    assert!(calls[1].3.contains("\"expectedSetupVersion\":2"));
    assert!(calls[1].3.contains("\"softwareVersion\":\"release-abc\""));
}

#[test]
fn http_submit_release_unbuilt_and_setup_refused_stay_local() {
    let mut unbuilt = release_status_value(false);
    unbuilt["inputs"]["softwareVersion"] = serde_json::json!("unbuilt");
    let dual = Dual::new(
        &format!("{{\"data\":{unbuilt}}}"),
        r#"{"data":{"id":"rel-9","version":1,"state":"pending"}}"#,
    );
    let port = HttpLegalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        dual.clone(),
    )
    .with_context(ctx());
    let evidence = release_evidence();
    let err = run(port.submit_release("Ready for independent review.", &evidence))
        .expect_err("unbuilt submit must fail");
    assert_eq!(
        err,
        LegalError::Invalid(
            "Use an isolated production release build for release acceptance.".to_owned()
        )
    );
    assert_eq!(dual.calls().len(), 1);
    let mut no_setup = release_status_value(false);
    no_setup["inputs"]["setupAccepted"] = serde_json::json!(false);
    let dual = Dual::new(
        &format!("{{\"data\":{no_setup}}}"),
        r#"{"data":{"id":"rel-9","version":1,"state":"pending"}}"#,
    );
    let port = HttpLegalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        dual.clone(),
    )
    .with_context(ctx());
    let err = run(port.submit_release("Ready for independent review.", &evidence))
        .expect_err("unaccepted setup submit must fail");
    assert_eq!(
        err,
        LegalError::Invalid("Company setup needs current independent acceptance.".to_owned())
    );
    assert_eq!(dual.calls().len(), 1);
    let err = run(port.submit_release("ab", &evidence)).expect_err("short reason must fail");
    assert_eq!(
        err,
        LegalError::Invalid("record a reason between 3 and 2000 characters".to_owned())
    );
    assert_eq!(dual.calls().len(), 1);
}

#[test]
fn http_review_release_exact_request_and_receipt() {
    let rec = CmdRec::new(
        200,
        r#"{"data":{"id":"rel-1","version":3,"criterionId":"legal_workflows","state":"passed"}}"#,
    );
    let port = http_cmd(rec.clone());
    let key = held_release_review_key();
    let done = run(port.review_release_exact(
        " rel-1 ",
        "legal_workflows",
        "passed",
        " Evidence reviewed and accepted. ",
        2,
        &key,
    ))
    .expect("review release");
    assert_eq!(done.id, "rel-1");
    assert_eq!(done.version, 3);
    assert_eq!(done.criterion_id, "legal_workflows");
    assert_eq!(done.state, "passed");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(calls[0].1, relapi("/rel-1/review"));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(key.as_str())
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert!(calls[0].3.contains("\"expectedVersion\":2"));
    assert!(calls[0].3.contains("\"criterionId\":\"legal_workflows\""));
    assert!(calls[0].3.contains("\"state\":\"passed\""));
    assert!(calls[0].3.contains("\"reason\":\"Evidence reviewed and accepted.\""));
}

#[test]
fn http_review_release_exact_validation_stays_local() {
    let rec = CmdRec::new(
        200,
        r#"{"data":{"id":"rel-1","version":3,"criterionId":"legal_workflows","state":"passed"}}"#,
    );
    let port = http_cmd(rec.clone());
    let key = held_release_review_key();
    for id in ["", "   ", "rel 1"] {
        let err = run(port.review_release_exact(
            id,
            "legal_workflows",
            "passed",
            "Evidence reviewed and accepted.",
            2,
            &key,
        ))
        .expect_err("bad id must fail");
        assert_eq!(
            err,
            LegalError::Invalid("choose a current Legal release".to_owned())
        );
    }
    let err = run(port.review_release_exact(
        "rel-1",
        "hotel",
        "passed",
        "Evidence reviewed and accepted.",
        2,
        &key,
    ))
    .expect_err("bad criterion must fail");
    assert_eq!(
        err,
        LegalError::Invalid("choose a current acceptance criterion".to_owned())
    );
    for state in ["failed", "", "PASSED"] {
        let err = run(port.review_release_exact(
            "rel-1",
            "legal_workflows",
            state,
            "Evidence reviewed and accepted.",
            2,
            &key,
        ))
        .expect_err("bad state must fail");
        assert_eq!(
            err,
            LegalError::Invalid("choose an acceptance decision".to_owned())
        );
    }
    let err = run(port.review_release_exact(
        "rel-1",
        "legal_workflows",
        "passed",
        "ab",
        2,
        &key,
    ))
    .expect_err("short reason must fail");
    assert_eq!(
        err,
        LegalError::Invalid("record a review reason between 3 and 2000 characters".to_owned())
    );
    for version in [0, -1] {
        let err = run(port.review_release_exact(
            "rel-1",
            "legal_workflows",
            "passed",
            "Evidence reviewed and accepted.",
            version,
            &key,
        ))
        .expect_err("bad version must fail");
        assert_eq!(
            err,
            LegalError::Invalid("reload the release before reviewing it".to_owned())
        );
    }
    let err = run(port.review_release_exact(
        "rel-1",
        "legal_workflows",
        "passed",
        "Evidence reviewed and accepted.",
        2,
        "short",
    ))
    .expect_err("bad key must fail");
    assert_eq!(
        err,
        LegalError::Unavailable(
            "secure request key is unavailable; reload the page, then try again".to_owned()
        )
    );
    assert!(rec.calls().is_empty());
}

#[test]
fn http_review_release_exact_unexpected_forbidden_and_replay() {
    let key = held_release_review_key();
    let unexpected = "unexpected release review response".to_owned();
    for body in [
        r#"{"data":{}}"#.to_owned(),
        r#"{"data":{"id":"rel-2","version":3,"criterionId":"legal_workflows","state":"passed"}}"#
            .to_owned(),
        r#"{"data":{"id":"rel-1","version":2,"criterionId":"legal_workflows","state":"passed"}}"#
            .to_owned(),
        r#"{"data":{"id":"rel-1","version":3,"criterionId":"legal_ai","state":"passed"}}"#
            .to_owned(),
        r#"{"data":{"id":"rel-1","version":3,"criterionId":"legal_workflows","state":"pending"}}"#
            .to_owned(),
    ] {
        let port = http_cmd(CmdRec::new(200, &body));
        let err = run(port.review_release_exact(
            "rel-1",
            "legal_workflows",
            "passed",
            "Evidence reviewed and accepted.",
            2,
            &key,
        ))
        .expect_err("unexpected review receipt must fail");
        assert_eq!(err, LegalError::Unavailable(unexpected.clone()));
    }
    let port = http_cmd(CmdRec::new(
        403,
        r#"{"error":{"code":"INDEPENDENT_REVIEW_REQUIRED","message":"A different person must review the submitted release evidence."}}"#,
    ));
    let err = run(port.review_release_exact(
        "rel-1",
        "legal_workflows",
        "passed",
        "Evidence reviewed and accepted.",
        2,
        &key,
    ))
    .expect_err("same-person review must fail");
    assert_eq!(err, LegalError::Forbidden);
    assert!(!retryable(&err));
    assert!(error_line(&err).contains("does not include Legal"));
    let port = http_cmd(CmdRec::new(
        409,
        r#"{"error":{"code":"STALE_VERSION","message":"Reload the release before reviewing it."}}"#,
    ));
    let err = run(port.review_release_exact(
        "rel-1",
        "legal_workflows",
        "passed",
        "Evidence reviewed and accepted.",
        2,
        &key,
    ))
    .expect_err("stale review must fail");
    assert_eq!(
        err,
        LegalError::Conflict("Reload the release before reviewing it.".to_owned())
    );
    assert!(!retryable(&err));
    let port = http_cmd(CmdRec::down("connection refused"));
    let err = run(port.review_release_exact(
        "rel-1",
        "legal_workflows",
        "passed",
        "Evidence reviewed and accepted.",
        2,
        &key,
    ))
    .expect_err("review transport must fail");
    assert_eq!(
        err,
        LegalError::Unavailable("connection refused".to_owned())
    );
    let rec = CmdRec::new(
        200,
        r#"{"data":{"id":"rel-1","version":3,"criterionId":"legal_workflows","state":"passed"}}"#,
    );
    let port = http_cmd(rec.clone());
    let first = run(port.review_release_exact(
        "rel-1",
        "legal_workflows",
        "passed",
        "Evidence reviewed and accepted.",
        2,
        &key,
    ))
    .expect("first review");
    let second = run(port.review_release_exact(
        "rel-1",
        "legal_workflows",
        "passed",
        "Evidence reviewed and accepted.",
        2,
        &key,
    ))
    .expect("replayed review");
    assert_eq!(first, second);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].3, calls[1].3);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        header(&calls[1].2, "idempotency-key")
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
}

#[test]
fn http_review_release_facts_then_post_round_trip() {
    let dual = Dual::new(
        &release_status_body(true),
        r#"{"data":{"id":"rel-1","version":3,"criterionId":"legal_ai","state":"passed"}}"#,
    );
    let port = HttpLegalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        dual.clone(),
    )
    .with_context(ctx());
    let done = run(port.review_release(
        "rel-1",
        "legal_ai",
        "passed",
        "Evidence reviewed and accepted.",
    ))
    .expect("review via status");
    assert_eq!(done.version, 3);
    assert_eq!(done.criterion_id, "legal_ai");
    let calls = dual.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(calls[0].1, api("/release-acceptance"));
    assert_eq!(calls[1].0, "POST");
    assert_eq!(calls[1].1, relapi("/rel-1/review"));
    assert!(calls[1].3.contains("\"expectedVersion\":2"));
    let err = run(port.review_release("other", "legal_ai", "passed", "Evidence reviewed."))
        .expect_err("stale release id must fail");
    assert_eq!(
        err,
        LegalError::Invalid("reload the release before reviewing it".to_owned())
    );
}

#[test]
fn http_revoke_release_exact_request_and_receipt() {
    let rec = CmdRec::new(
        200,
        r#"{"data":{"id":"rel-1","version":3,"state":"pending"}}"#,
    );
    let port = http_cmd(rec.clone());
    let key = held_release_revoke_key();
    let done = run(port.revoke_release_exact(
        " rel-1 ",
        " Gate closed for correction. ",
        2,
        &key,
    ))
    .expect("revoke release");
    assert_eq!(done.id, "rel-1");
    assert_eq!(done.version, 3);
    assert_eq!(done.state, "pending");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "POST");
    assert_eq!(calls[0].1, relapi("/rel-1/revoke"));
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        Some(key.as_str())
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert!(calls[0].3.contains("\"expectedVersion\":2"));
    assert!(calls[0].3.contains("\"reason\":\"Gate closed for correction.\""));
}

#[test]
fn http_revoke_release_exact_validation_unexpected_forbidden_and_replay() {
    let rec = CmdRec::new(
        200,
        r#"{"data":{"id":"rel-1","version":3,"state":"pending"}}"#,
    );
    let port = http_cmd(rec.clone());
    let key = held_release_revoke_key();
    let err = run(port.revoke_release_exact("", "Gate closed for correction.", 2, &key))
        .expect_err("bad id must fail");
    assert_eq!(
        err,
        LegalError::Invalid("choose a current Legal release".to_owned())
    );
    let err = run(port.revoke_release_exact("rel-1", "ab", 2, &key))
        .expect_err("short reason must fail");
    assert_eq!(
        err,
        LegalError::Invalid("record a reason between 3 and 2000 characters".to_owned())
    );
    let err = run(port.revoke_release_exact("rel-1", "Gate closed for correction.", 0, &key))
        .expect_err("bad version must fail");
    assert_eq!(
        err,
        LegalError::Invalid("reload the release before revoking it".to_owned())
    );
    let err = run(port.revoke_release_exact("rel-1", "Gate closed for correction.", 2, "short"))
        .expect_err("bad key must fail");
    assert_eq!(
        err,
        LegalError::Unavailable(
            "secure request key is unavailable; reload the page, then try again".to_owned()
        )
    );
    assert!(rec.calls().is_empty());
    let unexpected = "unexpected release revocation response".to_owned();
    for body in [
        r#"{"data":{}}"#.to_owned(),
        r#"{"data":{"id":"rel-2","version":3,"state":"pending"}}"#.to_owned(),
        r#"{"data":{"id":"rel-1","version":2,"state":"pending"}}"#.to_owned(),
        r#"{"data":{"id":"rel-1","version":3,"state":"passed"}}"#.to_owned(),
    ] {
        let port = http_cmd(CmdRec::new(200, &body));
        let err = run(port.revoke_release_exact("rel-1", "Gate closed for correction.", 2, &key))
            .expect_err("unexpected revoke receipt must fail");
        assert_eq!(err, LegalError::Unavailable(unexpected.clone()));
    }
    let port = http_cmd(CmdRec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.revoke_release_exact("rel-1", "Gate closed for correction.", 2, &key))
        .expect_err("forbidden revoke must fail");
    assert_eq!(err, LegalError::Forbidden);
    assert!(!retryable(&err));
    let port = http_cmd(CmdRec::new(
        409,
        r#"{"error":{"code":"STALE_VERSION","message":"Reload the release before reviewing it."}}"#,
    ));
    let err = run(port.revoke_release_exact("rel-1", "Gate closed for correction.", 2, &key))
        .expect_err("stale revoke must fail");
    assert_eq!(
        err,
        LegalError::Conflict("Reload the release before reviewing it.".to_owned())
    );
    assert!(!retryable(&err));
    let rec = CmdRec::new(
        200,
        r#"{"data":{"id":"rel-1","version":3,"state":"pending"}}"#,
    );
    let port = http_cmd(rec.clone());
    let first = run(port.revoke_release_exact("rel-1", "Gate closed for correction.", 2, &key))
        .expect("first revoke");
    let second = run(port.revoke_release_exact("rel-1", "Gate closed for correction.", 2, &key))
        .expect("replayed revoke");
    assert_eq!(first, second);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].3, calls[1].3);
    assert_eq!(
        header(&calls[0].2, "idempotency-key"),
        header(&calls[1].2, "idempotency-key")
    );
}

#[test]
fn http_revoke_release_facts_then_post_round_trip() {
    let dual = Dual::new(
        &release_status_body(true),
        r#"{"data":{"id":"rel-1","version":3,"state":"pending"}}"#,
    );
    let port = HttpLegalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        dual.clone(),
    )
    .with_context(ctx());
    let done = run(port.revoke_release("rel-1", "Gate closed for correction."))
        .expect("revoke via status");
    assert_eq!(done.version, 3);
    let calls = dual.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(calls[0].1, api("/release-acceptance"));
    assert_eq!(calls[1].0, "POST");
    assert_eq!(calls[1].1, relapi("/rel-1/revoke"));
    assert!(calls[1].3.contains("\"expectedVersion\":2"));
    let mut revoked_status = release_status_value(true);
    revoked_status["release"]["revokedAt"] = serde_json::json!(555);
    let dual = Dual::new(
        &format!("{{\"data\":{revoked_status}}}"),
        r#"{"data":{"id":"rel-1","version":3,"state":"pending"}}"#,
    );
    let port = HttpLegalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        dual.clone(),
    )
    .with_context(ctx());
    let err = run(port.revoke_release("rel-1", "Gate closed for correction."))
        .expect_err("revoked release must fail");
    assert_eq!(
        err,
        LegalError::Invalid("reload the release before revoking it".to_owned())
    );
    assert_eq!(dual.calls().len(), 1);
}

fn compliance_nav_activity() -> RecordActivity {
    RecordActivity {
        id: "k1".to_owned(),
        version: 2,
        state: "active".to_owned(),
        can_edit: true,
        can_hold: true,
        can_release_hold: true,
        can_share: true,
        documents: Vec::new(),
        comments: Vec::new(),
        links: Vec::new(),
        holds: vec![RecordHold {
            id: "h1".to_owned(),
            reason: "Preserve filing".to_owned(),
            state: "active".to_owned(),
            direct: true,
            acknowledged_at: None,
        }],
        members: Vec::new(),
        shares: Vec::new(),
        events: Vec::new(),
    }
}

struct ComplianceNavFake;

impl LegalPort for ComplianceNavFake {
    fn list_kind<'a>(&'a self, _kind: &'a str, page: i64) -> Fut<'a, RecordPage> {
        Box::pin(async move {
            Ok(RecordPage {
                total: 0,
                items: Vec::new(),
                page,
                has_more: false,
            })
        })
    }

    fn get_kind<'a>(&'a self, kind: &'a str, id: &'a str) -> Fut<'a, Option<LegalDetail>> {
        let found = if kind == "compliance" && id == "k1" {
            Some(LegalDetail {
                record: sample_record("k1", "compliance", "Compliance review"),
                doc_count: 0,
                event_count: 0,
                comment_count: 0,
            })
        } else {
            None
        };
        Box::pin(async move { Ok(found) })
    }

    fn activity_kind<'a>(
        &'a self,
        _kind: &'a str,
        _id: &'a str,
    ) -> Fut<'a, Option<RecordActivity>> {
        let activity = compliance_nav_activity();
        Box::pin(async move { Ok(Some(activity)) })
    }
}

struct ComplianceNavDenied;

impl LegalPort for ComplianceNavDenied {
    fn list_kind<'a>(&'a self, _kind: &'a str, page: i64) -> Fut<'a, RecordPage> {
        Box::pin(async move {
            Ok(RecordPage {
                total: 0,
                items: Vec::new(),
                page,
                has_more: false,
            })
        })
    }

    fn get_kind<'a>(&'a self, _kind: &'a str, _id: &'a str) -> Fut<'a, Option<LegalDetail>> {
        Box::pin(async move { Err(LegalError::Forbidden) })
    }

    fn activity_kind<'a>(
        &'a self,
        _kind: &'a str,
        _id: &'a str,
    ) -> Fut<'a, Option<RecordActivity>> {
        Box::pin(async move { Ok(None) })
    }
}

#[derive(Clone)]
struct NavPort(Arc<dyn LegalPort>);

impl PartialEq for NavPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, PartialEq)]
struct NavProps {
    port: NavPort,
    id: String,
    section: String,
}

fn compliance_nav_root(props: NavProps) -> dioxus::prelude::Element {
    ComplianceSectionRecord(props.port.0, "acme".to_owned(), props.id, props.section)
}

fn nav_collect(out: &mut Vec<String>, mutations: &Mutations) {
    for edit in &mutations.edits {
        match edit {
            Mutation::CreateText { value } | Mutation::SetText { value } => {
                out.push(value.clone());
            }
            Mutation::SetAttribute {
                value: AttributeValue::Text(value),
                ..
            } => out.push(value.clone()),
            _ => {}
        }
    }
}

fn render_compliance_nav(port: Arc<dyn LegalPort>, id: &str, section: &str) -> Vec<String> {
    let props = NavProps {
        port: NavPort(port),
        id: id.to_owned(),
        section: section.to_owned(),
    };
    let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(compliance_nav_root, props);
    let mut out = Vec::new();
    nav_collect(&mut out, &dom.rebuild_to_vec());
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        nav_collect(&mut out, &mutations);
        if done {
            break;
        }
    }
    out
}

fn nav_has(texts: &[String], needle: &str) {
    assert!(
        texts.iter().any(|text| text.contains(needle)),
        "missing {needle:?} in {texts:?}"
    );
}

fn nav_lacks(texts: &[String], needle: &str) {
    assert!(
        !texts.iter().any(|text| text.contains(needle)),
        "unexpected {needle:?} in {texts:?}"
    );
}

#[test]
fn compliance_record_section_navigation_shows_requested_section() {
    let allowed: Arc<dyn LegalPort> = Arc::new(ComplianceNavFake);
    let holds = render_compliance_nav(allowed.clone(), "k1", "holds");
    nav_has(&holds, "Compliance review");
    nav_has(&holds, "Preservation hold");
    nav_has(&holds, "Hold release");
    nav_lacks(&holds, "Edit record");
    nav_lacks(&holds, "Record section not found");
    let overview = render_compliance_nav(allowed, "k1", "overview");
    nav_has(&overview, "Compliance review");
    nav_has(&overview, "Edit record");
    nav_lacks(&overview, "Preservation hold");
}

#[test]
fn compliance_record_section_navigation_denies_without_access() {
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let texts = render_compliance_nav(denied, "k1", "holds");
    nav_has(&texts, "Access denied");
    nav_lacks(&texts, "Compliance review");
    nav_lacks(&texts, "Preservation hold");
    nav_lacks(&texts, "Edit record");
    let allowed: Arc<dyn LegalPort> = Arc::new(ComplianceNavFake);
    let bogus = render_compliance_nav(allowed.clone(), "k1", "bogus");
    nav_has(&bogus, "Record section not found");
    nav_lacks(&bogus, "Compliance review");
    nav_lacks(&bogus, "Preservation hold");
    let missing = render_compliance_nav(allowed, "gone", "overview");
    nav_has(&missing, "Compliance not found");
    nav_lacks(&missing, "Compliance review");
    nav_lacks(&missing, "Edit record");
}

#[test]
fn scope_stamp_change_and_failed_reload_yield_no_actionable_facts() {
    let hidden = r#"{"error":{"code":"LEGAL_NOT_FOUND","message":"Legal record is unavailable in your current scope."}}"#;
    let denied = r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#;
    let down = r#"{"error":{"code":"LEGAL_READ_UNAVAILABLE","message":"The Legal register is unavailable."}}"#;
    let turn = Turn::new(vec![
        (200, det("contract", "c1", "active")),
        (404, hidden.to_owned()),
        (403, denied.to_owned()),
        (503, down.to_owned()),
    ]);
    let port = HttpLegalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        turn.clone(),
    )
    .with_context(ctx())
    .with_context_user("u1");
    let stamp_before = port.scope_stamp();
    let first = run(port.facts_kind("contract", "c1"));
    match view(Some(&first)) {
        View::Ready(Some(facts)) => {
            assert!(facts.id == "c1" && facts.can_edit && !executed_review_locked(false, true))
        }
        _ => panic!("first scope must yield actionable facts"),
    }
    let port = port
        .with_context(
            Context::new(
                "co2",
                "asg2",
                11,
                5,
                Some("hn".to_owned()),
                Some("finance".to_owned()),
            )
            .expect("second workspace context"),
        )
        .with_context_user("u2");
    assert_ne!(port.scope_stamp(), stamp_before);
    let hidden_reload = run(port.facts_kind("contract", "c1"));
    assert_eq!(hidden_reload, Ok(None));
    match view(Some(&hidden_reload)) {
        View::Ready(None) => {}
        _ => panic!("hidden reload must not yield actionable facts"),
    }
    assert!(text_review_approve_locked(false, false, true));
    let denied_reload = run(port.facts_kind("contract", "c1"));
    assert_eq!(denied_reload, Err(LegalError::Forbidden));
    match view(Some(&denied_reload)) {
        View::Fail(error) => {
            assert!(error_line(error).contains("does not include Legal"));
            assert!(read_retryable(error));
            assert!(!retryable(error));
        }
        _ => panic!("denied reload must fail the read view"),
    }
    assert!(executed_review_locked(false, false));
    let failed_reload = run(port.facts_kind("contract", "c1"));
    assert_eq!(
        failed_reload,
        Err(LegalError::Unavailable(
            "The Legal register is unavailable.".to_owned()
        ))
    );
    match view(Some(&failed_reload)) {
        View::Fail(error) => assert!(read_retryable(error)),
        _ => panic!("failed reload must fail the read view"),
    }
    assert!(executed_review_locked(false, false));
    assert!(text_review_approve_locked(false, false, true));
    let calls = turn.calls();
    assert_eq!(calls.len(), 4);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    for call in &calls[1..] {
        assert_eq!(header(&call.2, "x-erpx-context-company"), Some("co2"));
        assert_eq!(header(&call.2, "x-erpx-context-user"), Some("u2"));
        assert_eq!(header(&call.2, "x-erpx-workspace-branch"), Some("hn"));
    }
}

#[test]
fn http_references_scoped_facts_then_rows_and_denied() {
    let refs =
        r#"[{"target_module":"person","target_id":"p1"},{"target_module":"expense","target_id":"e9"}]"#;
    let facts_url = api("/records/r1");
    let refs_url = api("/references/r1");
    let map = Map::new(&[
        (facts_url.as_str(), 200, &det("request", "r1", "active")),
        (refs_url.as_str(), 200, refs),
    ]);
    let port = http_map(map.clone());
    let rows = run(port.references_kind("request", "r1")).expect("references");
    assert_eq!(
        rows,
        vec![
            RecordReference {
                target_module: "person".to_owned(),
                target_id: "p1".to_owned(),
            },
            RecordReference {
                target_module: "expense".to_owned(),
                target_id: "e9".to_owned(),
            },
        ]
    );
    let calls = map.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].1, facts_url);
    assert_eq!(calls[1].1, refs_url);
    for call in &calls {
        assert_eq!(call.0, "GET");
        assert_eq!(header(&call.2, "x-erpx-context-company"), Some("co1"));
        assert_eq!(header(&call.2, "x-erpx-context-assignment"), Some("asg1"));
    }
    let map = Map::new(&[
        (facts_url.as_str(), 200, &det("contract", "r1", "active")),
        (refs_url.as_str(), 200, refs),
    ]);
    let port = http_map(map.clone());
    assert_eq!(
        run(port.references_kind("request", "r1")).expect_err("kind mismatch"),
        LegalError::NotFound
    );
    assert_eq!(map.calls().len(), 1);
    let map = Map::new(&[
        (facts_url.as_str(), 200, &det("request", "r2", "active")),
        (refs_url.as_str(), 200, refs),
    ]);
    let port = http_map(map.clone());
    assert_eq!(
        run(port.references_kind("request", "r1")).expect_err("stale id"),
        LegalError::Unavailable("record id mismatch in Legal response".to_owned())
    );
    assert_eq!(map.calls().len(), 1);
    let hidden =
        r#"{"error":{"code":"LEGAL_NOT_FOUND","message":"Legal record is unavailable in your current scope."}}"#;
    let map = Map::new(&[
        (facts_url.as_str(), 404, hidden),
        (refs_url.as_str(), 200, refs),
    ]);
    let port = http_map(map.clone());
    assert_eq!(
        run(port.references_kind("request", "r1")).expect_err("hidden record"),
        LegalError::NotFound
    );
    assert_eq!(map.calls().len(), 1);
    let denied =
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#;
    let map = Map::new(&[
        (facts_url.as_str(), 403, denied),
        (refs_url.as_str(), 200, refs),
    ]);
    let port = http_map(map.clone());
    assert_eq!(
        run(port.references_kind("request", "r1")).expect_err("denied facts"),
        LegalError::Forbidden
    );
    assert_eq!(map.calls().len(), 1);
    let bad = r#"[{"target_module":"record","target_id":"x1"}]"#;
    let map = Map::new(&[
        (facts_url.as_str(), 200, &det("request", "r1", "active")),
        (refs_url.as_str(), 200, bad),
    ]);
    let port = http_map(map);
    assert_eq!(
        run(port.references_kind("request", "r1"))
            .expect_err("unknown target module"),
        LegalError::Unavailable("malformed record references in Legal response".to_owned())
    );
    let turn = Turn::new(vec![
        (200, det("request", "r1", "active")),
        (200, refs.to_owned()),
        (404, hidden.to_owned()),
    ]);
    let port = HttpLegalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        turn.clone(),
    )
    .with_context(ctx())
    .with_context_user("u1");
    assert_eq!(
        run(port.references_kind("request", "r1"))
            .expect("scoped references")
            .len(),
        2
    );
    let port = port
        .with_context(
            Context::new("co2", "asg2", 11, 5, None, Some("finance".to_owned()))
                .expect("second window context"),
        )
        .with_context_user("u2");
    assert_eq!(
        run(port.references_kind("request", "r1")).expect_err("other company"),
        LegalError::NotFound
    );
    let calls = turn.calls();
    assert_eq!(calls.len(), 3);
    assert_eq!(calls[2].1, facts_url);
    assert_eq!(header(&calls[2].2, "x-erpx-context-company"), Some("co2"));
    assert_eq!(header(&calls[2].2, "x-erpx-context-user"), Some("u2"));
}

struct CounselSectionFake;

impl LegalPort for CounselSectionFake {
    fn list_kind<'a>(&'a self, _kind: &'a str, page: i64) -> Fut<'a, RecordPage> {
        Box::pin(async move {
            Ok(RecordPage {
                total: 0,
                items: Vec::new(),
                page,
                has_more: false,
            })
        })
    }

    fn get_kind<'a>(&'a self, kind: &'a str, id: &'a str) -> Fut<'a, Option<LegalDetail>> {
        let mut record = sample_record("co1", "counsel", "Outside counsel");
        record.state = "draft".to_owned();
        let found = if kind == "counsel" && id == "co1" {
            Some(LegalDetail {
                record,
                doc_count: 0,
                event_count: 0,
                comment_count: 0,
            })
        } else {
            None
        };
        Box::pin(async move { Ok(found) })
    }

    fn activity_kind<'a>(
        &'a self,
        _kind: &'a str,
        _id: &'a str,
    ) -> Fut<'a, Option<RecordActivity>> {
        Box::pin(async move { Ok(None) })
    }
}

fn counsel_section_root(props: NavProps) -> dioxus::prelude::Element {
    KindSectionRecord(
        props.port.0,
        "acme".to_owned(),
        "counsel",
        props.id,
        props.section,
    )
}

fn render_counsel_section(port: Arc<dyn LegalPort>, id: &str, section: &str) -> Vec<String> {
    let props = NavProps {
        port: NavPort(port),
        id: id.to_owned(),
        section: section.to_owned(),
    };
    let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(counsel_section_root, props);
    let mut out = Vec::new();
    nav_collect(&mut out, &dom.rebuild_to_vec());
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        nav_collect(&mut out, &mutations);
        if done {
            break;
        }
    }
    out
}

#[test]
fn counsel_record_section_allowed_wrong_id_and_denied() {
    let allowed: Arc<dyn LegalPort> = Arc::new(CounselSectionFake);
    let overview = render_counsel_section(allowed.clone(), "co1", "overview");
    nav_has(&overview, "Outside counsel");
    nav_has(&overview, "Spending handoff");
    nav_lacks(&overview, "Record section not found");
    nav_lacks(&overview, "Counsel not found");
    let documents = render_counsel_section(allowed.clone(), "co1", "documents");
    nav_has(&documents, "Add a document…");
    nav_lacks(&documents, "Record section not found");
    nav_lacks(&documents, "Counsel not found");
    let wrong_id = render_counsel_section(allowed.clone(), "gone", "overview");
    nav_has(&wrong_id, "Counsel not found");
    nav_lacks(&wrong_id, "Outside counsel");
    nav_lacks(&wrong_id, "Spending handoff");
    let bogus = render_counsel_section(allowed, "co1", "bogus");
    nav_has(&bogus, "Record section not found");
    nav_lacks(&bogus, "Outside counsel");
    nav_lacks(&bogus, "Spending handoff");
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let texts = render_counsel_section(denied, "co1", "overview");
    nav_has(&texts, "Access denied");
    nav_lacks(&texts, "Outside counsel");
    nav_lacks(&texts, "Spending handoff");
}

struct LicenseSectionFake;

impl LegalPort for LicenseSectionFake {
    fn list_kind<'a>(&'a self, _kind: &'a str, page: i64) -> Fut<'a, RecordPage> {
        Box::pin(async move {
            Ok(RecordPage {
                total: 0,
                items: Vec::new(),
                page,
                has_more: false,
            })
        })
    }

    fn get_kind<'a>(&'a self, kind: &'a str, id: &'a str) -> Fut<'a, Option<LegalDetail>> {
        let found = if kind == "license" && id == "lic1" {
            Some(LegalDetail {
                record: sample_record("lic1", "license", "Operating license"),
                doc_count: 0,
                event_count: 0,
                comment_count: 0,
            })
        } else {
            None
        };
        Box::pin(async move { Ok(found) })
    }

    fn activity_kind<'a>(
        &'a self,
        _kind: &'a str,
        _id: &'a str,
    ) -> Fut<'a, Option<RecordActivity>> {
        Box::pin(async move { Ok(None) })
    }
}

fn license_section_root(props: NavProps) -> dioxus::prelude::Element {
    LicenseSectionRecord(
        props.port.0,
        "acme".to_owned(),
        props.id,
        props.section,
    )
}

fn render_license_section(port: Arc<dyn LegalPort>, id: &str, section: &str) -> Vec<String> {
    let props = NavProps {
        port: NavPort(port),
        id: id.to_owned(),
        section: section.to_owned(),
    };
    let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(license_section_root, props);
    let mut out = Vec::new();
    nav_collect(&mut out, &dom.rebuild_to_vec());
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        nav_collect(&mut out, &mutations);
        if done {
            break;
        }
    }
    out
}

#[test]
fn license_record_section_allowed_wrong_id_and_denied() {
    let allowed: Arc<dyn LegalPort> = Arc::new(LicenseSectionFake);
    let overview = render_license_section(allowed.clone(), "lic1", "overview");
    nav_has(&overview, "Operating license");
    nav_has(&overview, "Edit record");
    nav_lacks(&overview, "Preservation hold");
    nav_lacks(&overview, "Record section not found");
    nav_lacks(&overview, "License not found");
    let holds = render_license_section(allowed.clone(), "lic1", "holds");
    nav_has(&holds, "Operating license");
    nav_has(&holds, "Preservation hold");
    nav_has(&holds, "Hold release");
    nav_lacks(&holds, "Edit record");
    nav_lacks(&holds, "Record section not found");
    nav_lacks(&holds, "License not found");
    let wrong_id = render_license_section(allowed.clone(), "gone", "overview");
    nav_has(&wrong_id, "License not found");
    nav_lacks(&wrong_id, "Operating license");
    nav_lacks(&wrong_id, "Edit record");
    let bogus = render_license_section(allowed, "lic1", "bogus");
    nav_has(&bogus, "Record section not found");
    nav_lacks(&bogus, "Operating license");
    nav_lacks(&bogus, "Edit record");
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let texts = render_license_section(denied, "lic1", "overview");
    nav_has(&texts, "Access denied");
    nav_lacks(&texts, "Operating license");
    nav_lacks(&texts, "Edit record");
    nav_lacks(&texts, "Preservation hold");
}

#[test]
fn http_counsel_by_id_allowed_then_other_company_hidden() {
    let hidden =
        r#"{"error":{"code":"LEGAL_NOT_FOUND","message":"Legal record is unavailable in your current scope."}}"#;
    let turn = Turn::new(vec![
        (200, det("counsel", "co1", "active")),
        (404, hidden.to_owned()),
    ]);
    let port = HttpLegalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        turn.clone(),
    )
    .with_context(ctx())
    .with_context_user("u1");
    let detail = run(port.get_kind("counsel", "co1"))
        .expect("counsel read")
        .expect("some detail");
    assert_eq!(detail.record.kind, "counsel");
    assert_eq!(detail.record.title, "Title co1");
    let port = port
        .with_context(
            Context::new("co2", "asg2", 11, 5, None, Some("finance".to_owned()))
                .expect("second window context"),
        )
        .with_context_user("u2");
    assert_eq!(run(port.get_kind("counsel", "co1")).expect("hidden read"), None);
    let calls = turn.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].1, api("/records/co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(calls[1].1, api("/records/co1"));
    assert_eq!(header(&calls[1].2, "x-erpx-context-company"), Some("co2"));
    assert_eq!(header(&calls[1].2, "x-erpx-context-user"), Some("u2"));
}

#[test]
fn request_board_and_by_id_allowed_then_other_company_hidden() {
    assert_eq!(board_kind("request"), Some("request"));
    assert_eq!(kind_title("request"), "Requests");
    assert_eq!(
        record_list_href("acme", "request").as_deref(),
        Some("/holdings/acme/services/legal/request")
    );
    let hidden = r#"{"error":{"code":"LEGAL_NOT_FOUND","message":"Legal record is unavailable in your current scope."}}"#;
    let turn = Turn::new(vec![
        (200, listb("request", "r1", "active", 1, 1)),
        (200, det("request", "r1", "active")),
        (200, det("request", "r1", "active")),
        (404, hidden.to_owned()),
        (404, hidden.to_owned()),
    ]);
    let port = HttpLegalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            (
                "x-erpx-context-company".to_owned(),
                "stale".to_owned(),
            ),
        ],
        turn.clone(),
    )
    .with_context(ctx())
    .with_context_user("u1");
    let page = run(port.list_kind("request", 1)).expect("request board page");
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].kind, "request");
    let rows = record_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Title r1");
    assert_eq!(rows[0].sub, "active · high");
    assert_eq!(rows[0].amount, "2026-01-31");
    let detail = run(port.get_kind("request", "r1"))
        .expect("request read")
        .expect("some request detail");
    assert_eq!(detail.record.kind, "request");
    assert_eq!(detail.record.id, "r1");
    assert_eq!(detail.record.title, "Title r1");
    assert_eq!(
        (detail.doc_count, detail.event_count, detail.comment_count),
        (1, 2, 3)
    );
    let facts = run(port.facts_kind("request", "r1"))
        .expect("request facts")
        .expect("some request facts");
    assert_eq!(
        facts,
        RecordFacts {
            id: "r1".to_owned(),
            version: 2,
            state: "active".to_owned(),
            can_edit: true,
            can_hold: true,
        }
    );
    let wrong_kind = http(Rec::new(200, &det(other("request"), "r1", "active")));
    assert_eq!(
        run(wrong_kind.get_kind("request", "r1")).expect("wrong-kind read"),
        None
    );
    let stale_id = http(Rec::new(200, &det("request", "r9", "active")));
    assert_eq!(
        run(stale_id.get_kind("request", "r1")).expect_err("stale id must fail"),
        LegalError::Unavailable("record id mismatch in Legal response".to_owned())
    );
    let port = port
        .with_context(
            Context::new("co2", "asg2", 11, 5, None, Some("finance".to_owned()))
                .expect("second window context"),
        )
        .with_context_user("u2");
    assert_eq!(
        run(port.get_kind("request", "r1")).expect("other-company read"),
        None
    );
    assert_eq!(
        run(port.facts_kind("request", "r1")).expect("other-company facts"),
        None
    );
    let calls = turn.calls();
    assert_eq!(calls.len(), 5);
    assert_eq!(calls[0].1, api("/records?kind=request&page=1"));
    for call in &calls[1..] {
        assert_eq!(call.1, api("/records/r1"));
    }
    for call in &calls[..3] {
        assert_eq!(header(&call.2, "x-erpx-context-company"), Some("co1"));
        assert_eq!(header(&call.2, "x-erpx-context-user"), Some("u1"));
    }
    for call in &calls[3..] {
        assert_eq!(
            call.2
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-company"))
                .count(),
            1
        );
        assert_eq!(header(&call.2, "x-erpx-context-company"), Some("co2"));
        assert_eq!(header(&call.2, "x-erpx-context-user"), Some("u2"));
    }
}

struct MatterDetailFake;

impl LegalPort for MatterDetailFake {
    fn list_kind<'a>(&'a self, _kind: &'a str, page: i64) -> Fut<'a, RecordPage> {
        Box::pin(async move {
            Ok(RecordPage {
                total: 0,
                items: Vec::new(),
                page,
                has_more: false,
            })
        })
    }

    fn get_kind<'a>(&'a self, kind: &'a str, id: &'a str) -> Fut<'a, Option<LegalDetail>> {
        let found = if kind == "matter" && id == "m1" {
            Some(LegalDetail {
                record: sample_record("m1", "matter", "Labour dispute"),
                doc_count: 0,
                event_count: 0,
                comment_count: 0,
            })
        } else {
            None
        };
        Box::pin(async move { Ok(found) })
    }

    fn activity_kind<'a>(
        &'a self,
        _kind: &'a str,
        _id: &'a str,
    ) -> Fut<'a, Option<RecordActivity>> {
        Box::pin(async move { Ok(None) })
    }
}

fn matter_record_root(props: NavProps) -> dioxus::prelude::Element {
    MatterRecord(props.port.0, "acme".to_owned(), props.id)
}

fn render_matter_record(port: Arc<dyn LegalPort>, id: &str) -> Vec<String> {
    let props = NavProps {
        port: NavPort(port),
        id: id.to_owned(),
        section: "overview".to_owned(),
    };
    let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(matter_record_root, props);
    let mut out = Vec::new();
    nav_collect(&mut out, &dom.rebuild_to_vec());
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        nav_collect(&mut out, &mutations);
        if done {
            break;
        }
    }
    out
}

#[test]
fn matter_record_allowed_wrong_id_and_denied() {
    assert_eq!(
        record_list_href("acme", "matter").as_deref(),
        Some("/holdings/acme/services/legal/matter")
    );
    let allowed: Arc<dyn LegalPort> = Arc::new(MatterDetailFake);
    let detail = render_matter_record(allowed.clone(), "m1");
    nav_has(&detail, "Labour dispute");
    nav_has(&detail, "Change state");
    nav_has(&detail, "Preservation hold");
    nav_lacks(&detail, "Matter not found");
    nav_lacks(&detail, "Access denied");
    let wrong_id = render_matter_record(allowed, "gone");
    nav_has(&wrong_id, "Matter not found");
    nav_lacks(&wrong_id, "Labour dispute");
    nav_lacks(&wrong_id, "Change state");
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let texts = render_matter_record(denied, "m1");
    nav_has(&texts, "Access denied");
    nav_lacks(&texts, "Labour dispute");
    nav_lacks(&texts, "Change state");
    nav_lacks(&texts, "Matter not found");
}

struct IpDetailFake;

impl LegalPort for IpDetailFake {
    fn list_kind<'a>(&'a self, _kind: &'a str, page: i64) -> Fut<'a, RecordPage> {
        Box::pin(async move {
            Ok(RecordPage {
                total: 0,
                items: Vec::new(),
                page,
                has_more: false,
            })
        })
    }

    fn get_kind<'a>(&'a self, kind: &'a str, id: &'a str) -> Fut<'a, Option<LegalDetail>> {
        let found = if kind == "ip" && id == "ip1" {
            Some(LegalDetail {
                record: sample_record("ip1", "ip", "Trademark filing"),
                doc_count: 0,
                event_count: 0,
                comment_count: 0,
            })
        } else {
            None
        };
        Box::pin(async move { Ok(found) })
    }

    fn activity_kind<'a>(
        &'a self,
        _kind: &'a str,
        _id: &'a str,
    ) -> Fut<'a, Option<RecordActivity>> {
        Box::pin(async move { Ok(None) })
    }
}

fn ip_record_root(props: NavProps) -> dioxus::prelude::Element {
    KindRecord(props.port.0, "acme".to_owned(), "ip", props.id)
}

fn render_ip_record(port: Arc<dyn LegalPort>, id: &str) -> Vec<String> {
    let props = NavProps {
        port: NavPort(port),
        id: id.to_owned(),
        section: "overview".to_owned(),
    };
    let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(ip_record_root, props);
    let mut out = Vec::new();
    nav_collect(&mut out, &dom.rebuild_to_vec());
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        nav_collect(&mut out, &mutations);
        if done {
            break;
        }
    }
    out
}

#[test]
fn ip_record_allowed_wrong_id_and_denied() {
    assert_eq!(board_kind("ip"), Some("ip"));
    assert_eq!(kind_title("ip"), "IP");
    assert_eq!(
        record_list_href("acme", "ip").as_deref(),
        Some("/holdings/acme/services/legal/ip")
    );
    let allowed: Arc<dyn LegalPort> = Arc::new(IpDetailFake);
    let detail = render_ip_record(allowed.clone(), "ip1");
    nav_has(&detail, "Trademark filing");
    nav_has(&detail, "Change state");
    nav_has(&detail, "Preservation hold");
    nav_has(&detail, "/holdings/acme/services/legal/ip");
    nav_lacks(&detail, "IP not found");
    nav_lacks(&detail, "Access denied");
    let wrong_id = render_ip_record(allowed, "gone");
    nav_has(&wrong_id, "IP not found");
    nav_has(&wrong_id, "It may belong to another workspace");
    nav_lacks(&wrong_id, "Trademark filing");
    nav_lacks(&wrong_id, "Change state");
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let texts = render_ip_record(denied, "ip1");
    nav_has(&texts, "Access denied");
    nav_lacks(&texts, "Trademark filing");
    nav_lacks(&texts, "Change state");
    nav_lacks(&texts, "IP not found");
}

#[test]
fn http_contract_by_id_allowed_then_other_company_hidden() {
    assert_eq!(board_kind("contract"), Some("contract"));
    assert_eq!(kind_title("contract"), "Contracts");
    assert_eq!(
        record_list_href("acme", "contract").as_deref(),
        Some("/holdings/acme/services/legal/contract")
    );
    let hidden =
        r#"{"error":{"code":"LEGAL_NOT_FOUND","message":"Legal record is unavailable in your current scope."}}"#;
    let turn = Turn::new(vec![
        (200, det("contract", "c1", "active")),
        (404, hidden.to_owned()),
    ]);
    let port = HttpLegalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            (
                "x-erpx-context-company".to_owned(),
                "stale".to_owned(),
            ),
        ],
        turn.clone(),
    )
    .with_context(ctx())
    .with_context_user("u1");
    let detail = run(port.get_contract("c1"))
        .expect("contract read")
        .expect("some contract detail");
    assert_eq!(detail.record.kind, "contract");
    assert_eq!(detail.record.id, "c1");
    assert_eq!(detail.record.title, "Title c1");
    assert_eq!(
        (detail.doc_count, detail.event_count, detail.comment_count),
        (1, 2, 3)
    );
    let stale_id = http(Rec::new(200, &det("contract", "c9", "active")));
    assert_eq!(
        run(stale_id.get_contract("c1")).expect_err("stale id must fail"),
        LegalError::Unavailable("record id mismatch in Legal response".to_owned())
    );
    let port = port
        .with_context(
            Context::new("co2", "asg2", 11, 5, None, Some("finance".to_owned()))
                .expect("second window context"),
        )
        .with_context_user("u2");
    assert_eq!(
        run(port.get_contract("c1")).expect("other-company read"),
        None
    );
    let calls = turn.calls();
    assert_eq!(calls.len(), 2);
    for call in &calls {
        assert_eq!(call.1, api("/records/c1"));
    }
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), Some("u1"));
    assert_eq!(
        calls[1]
            .2
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-company"))
            .count(),
        1
    );
    assert_eq!(header(&calls[1].2, "x-erpx-context-company"), Some("co2"));
    assert_eq!(header(&calls[1].2, "x-erpx-context-user"), Some("u2"));
}

struct AliasFake {
    records: Vec<LegalRecord>,
}

fn alias_fake() -> AliasFake {
    let mut corporate = sample_record("c1", "corporate", "Board resolution");
    corporate.description = "Annual filing pack".to_owned();
    let mut rule = sample_record("ru1", "rule", "Labour protection rule");
    rule.description = "Statutory obligation register".to_owned();
    let mut template = sample_record("tpl1", "template", "Service agreement template");
    template.description = "Approved clause library".to_owned();
    AliasFake {
        records: vec![
            sample_record("k1", "compliance", "Compliance review"),
            sample_record("c1", "contract", "MSA Acme"),
            corporate,
            sample_record("co1", "counsel", "Outside counsel"),
            sample_record("ip1", "ip", "Trademark filing"),
            sample_record("lic1", "license", "Operating license"),
            sample_record("m1", "matter", "Labour dispute"),
            sample_record("o1", "obligation", "Regulatory filing"),
            sample_record("p1", "privacy", "Privacy register"),
            sample_record("r1", "request", "Review NDA"),
            rule,
            template,
        ],
    }
}

impl LegalPort for AliasFake {
    fn list_kind<'a>(&'a self, _kind: &'a str, page: i64) -> Fut<'a, RecordPage> {
        Box::pin(async move {
            Ok(RecordPage {
                total: 0,
                items: Vec::new(),
                page,
                has_more: false,
            })
        })
    }

    fn get_kind<'a>(&'a self, kind: &'a str, id: &'a str) -> Fut<'a, Option<LegalDetail>> {
        let found = self
            .records
            .iter()
            .find(|record| record.kind == kind && record.id == id)
            .map(|record| LegalDetail {
                record: record.clone(),
                doc_count: 0,
                event_count: 0,
                comment_count: 0,
            });
        Box::pin(async move { Ok(found) })
    }

    fn activity_kind<'a>(
        &'a self,
        _kind: &'a str,
        _id: &'a str,
    ) -> Fut<'a, Option<RecordActivity>> {
        Box::pin(async move { Ok(None) })
    }
}

fn nav_props(port: Arc<dyn LegalPort>, id: &str, section: &str) -> NavProps {
    NavProps {
        port: NavPort(port),
        id: id.to_owned(),
        section: section.to_owned(),
    }
}

fn render_alias<P: Clone + PartialEq + 'static>(
    root: fn(P) -> dioxus::prelude::Element,
    props: P,
) -> Vec<String> {
    let mut dom = dioxus::dioxus_vdom::VirtualDom::new_with_props(root, props);
    let mut out = Vec::new();
    nav_collect(&mut out, &dom.rebuild_to_vec());
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        nav_collect(&mut out, &mutations);
        if done {
            break;
        }
    }
    out
}

fn compliance_record_root(props: NavProps) -> dioxus::prelude::Element {
    ComplianceRecord(props.port.0, "acme".to_owned(), props.id)
}

fn contract_record_root(props: NavProps) -> dioxus::prelude::Element {
    ContractRecord(props.port.0, "acme".to_owned(), props.id)
}

fn contract_section_root(props: NavProps) -> dioxus::prelude::Element {
    KindSectionRecord(
        props.port.0,
        "acme".to_owned(),
        "contract",
        props.id,
        props.section,
    )
}

fn corporate_record_root(props: NavProps) -> dioxus::prelude::Element {
    CorporateRecord(props.port.0, "acme".to_owned(), props.id)
}

fn corporate_section_root(props: NavProps) -> dioxus::prelude::Element {
    CorporateSectionRecord(props.port.0, "acme".to_owned(), props.id, props.section)
}

fn counsel_record_root(props: NavProps) -> dioxus::prelude::Element {
    KindRecord(props.port.0, "acme".to_owned(), "counsel", props.id)
}

fn ip_section_root(props: NavProps) -> dioxus::prelude::Element {
    KindSectionRecord(
        props.port.0,
        "acme".to_owned(),
        "ip",
        props.id,
        props.section,
    )
}

fn license_record_root(props: NavProps) -> dioxus::prelude::Element {
    LicenseRecord(props.port.0, "acme".to_owned(), props.id)
}

fn matter_section_root(props: NavProps) -> dioxus::prelude::Element {
    KindSectionRecord(
        props.port.0,
        "acme".to_owned(),
        "matter",
        props.id,
        props.section,
    )
}

fn obligation_record_root(props: NavProps) -> dioxus::prelude::Element {
    ObligationRecord(props.port.0, "acme".to_owned(), props.id)
}

fn obligation_section_root(props: NavProps) -> dioxus::prelude::Element {
    ObligationSectionRecord(props.port.0, "acme".to_owned(), props.id, props.section)
}

fn privacy_record_root(props: NavProps) -> dioxus::prelude::Element {
    KindRecord(props.port.0, "acme".to_owned(), "privacy", props.id)
}

fn privacy_section_root(props: NavProps) -> dioxus::prelude::Element {
    KindSectionRecord(
        props.port.0,
        "acme".to_owned(),
        "privacy",
        props.id,
        props.section,
    )
}

fn request_record_root(props: NavProps) -> dioxus::prelude::Element {
    RequestRecord(props.port.0, "acme".to_owned(), props.id)
}

fn request_section_root(props: NavProps) -> dioxus::prelude::Element {
    KindSectionRecord(
        props.port.0,
        "acme".to_owned(),
        "request",
        props.id,
        props.section,
    )
}

fn rule_record_root(props: NavProps) -> dioxus::prelude::Element {
    RuleRecord(props.port.0, "acme".to_owned(), props.id)
}

fn rule_section_root(props: NavProps) -> dioxus::prelude::Element {
    RuleSectionRecord(props.port.0, "acme".to_owned(), props.id, props.section)
}

fn template_record_root(props: NavProps) -> dioxus::prelude::Element {
    TemplateRecord(props.port.0, "acme".to_owned(), props.id)
}

fn template_section_root(props: NavProps) -> dioxus::prelude::Element {
    TemplateSectionRecord(props.port.0, "acme".to_owned(), props.id, props.section)
}

#[test]
fn compliance_bare_record_identity_and_denied() {
    let allowed: Arc<dyn LegalPort> = Arc::new(alias_fake());
    let detail = render_alias(
        compliance_record_root,
        nav_props(allowed.clone(), "k1", "overview"),
    );
    nav_has(&detail, "Compliance review");
    nav_has(&detail, "Edit record");
    nav_has(&detail, "Change state");
    nav_has(&detail, "/holdings/acme/services/legal/compliance");
    nav_lacks(&detail, "Compliance not found");
    nav_lacks(&detail, "Close record");
    let wrong_id = render_alias(
        compliance_record_root,
        nav_props(allowed.clone(), "gone", "overview"),
    );
    nav_has(&wrong_id, "Compliance not found");
    nav_lacks(&wrong_id, "Compliance review");
    nav_lacks(&wrong_id, "Edit record");
    nav_lacks(&wrong_id, "Change state");
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let texts = render_alias(
        compliance_record_root,
        nav_props(denied, "k1", "overview"),
    );
    nav_has(&texts, "Access denied");
    nav_lacks(&texts, "Compliance review");
    nav_lacks(&texts, "Edit record");
    nav_lacks(&texts, "Change state");
}

#[test]
fn contract_bare_record_identity_and_denied() {
    let allowed: Arc<dyn LegalPort> = Arc::new(alias_fake());
    let detail = render_alias(
        contract_record_root,
        nav_props(allowed.clone(), "c1", "overview"),
    );
    nav_has(&detail, "MSA Acme");
    nav_has(&detail, "Change state");
    nav_has(&detail, "Preservation hold");
    nav_has(&detail, "/holdings/acme/services/legal/contract");
    nav_lacks(&detail, "Contract not found");
    nav_lacks(&detail, "Board resolution");
    let wrong_id = render_alias(
        contract_record_root,
        nav_props(allowed.clone(), "gone", "overview"),
    );
    nav_has(&wrong_id, "Contract not found");
    nav_lacks(&wrong_id, "MSA Acme");
    nav_lacks(&wrong_id, "Change state");
    let wrong_kind = render_alias(
        contract_record_root,
        nav_props(allowed.clone(), "k1", "overview"),
    );
    nav_has(&wrong_kind, "Contract not found");
    nav_lacks(&wrong_kind, "Compliance review");
    nav_lacks(&wrong_kind, "MSA Acme");
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let texts = render_alias(contract_record_root, nav_props(denied, "c1", "overview"));
    nav_has(&texts, "Access denied");
    nav_lacks(&texts, "MSA Acme");
    nav_lacks(&texts, "Change state");
    nav_lacks(&texts, "Preservation hold");
}

#[test]
fn contract_section_record_shows_only_requested_section() {
    let allowed: Arc<dyn LegalPort> = Arc::new(alias_fake());
    let holds = render_alias(
        contract_section_root,
        nav_props(allowed.clone(), "c1", "holds"),
    );
    nav_has(&holds, "MSA Acme");
    nav_has(&holds, "Preservation hold");
    nav_has(&holds, "Hold release");
    nav_has(&holds, "Close record");
    nav_lacks(&holds, "Edit record");
    nav_lacks(&holds, "Change state");
    nav_lacks(&holds, "Record section not found");
    let overview = render_alias(
        contract_section_root,
        nav_props(allowed.clone(), "c1", "overview"),
    );
    nav_has(&overview, "MSA Acme");
    nav_has(&overview, "Edit record");
    nav_lacks(&overview, "Preservation hold");
    nav_lacks(&overview, "Change state");
    nav_lacks(&overview, "Record section not found");
    let bogus = render_alias(
        contract_section_root,
        nav_props(allowed.clone(), "c1", "bogus"),
    );
    nav_has(&bogus, "Record section not found");
    nav_lacks(&bogus, "MSA Acme");
    nav_lacks(&bogus, "Preservation hold");
    let wrong_id = render_alias(
        contract_section_root,
        nav_props(allowed.clone(), "gone", "overview"),
    );
    nav_has(&wrong_id, "Contract not found");
    nav_lacks(&wrong_id, "MSA Acme");
    nav_lacks(&wrong_id, "Edit record");
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let texts = render_alias(contract_section_root, nav_props(denied, "c1", "holds"));
    nav_has(&texts, "Access denied");
    nav_lacks(&texts, "MSA Acme");
    nav_lacks(&texts, "Preservation hold");
}

#[test]
fn corporate_bare_record_identity_and_denied() {
    let allowed: Arc<dyn LegalPort> = Arc::new(alias_fake());
    let detail = render_alias(
        corporate_record_root,
        nav_props(allowed.clone(), "c1", "overview"),
    );
    nav_has(&detail, "Board resolution");
    nav_has(&detail, "Annual filing pack");
    nav_has(&detail, "Edit record");
    nav_has(&detail, "Change state");
    nav_has(&detail, "Preservation hold");
    nav_lacks(&detail, "Corporate not found");
    nav_lacks(&detail, "MSA Acme");
    let wrong_id = render_alias(
        corporate_record_root,
        nav_props(allowed.clone(), "gone", "overview"),
    );
    nav_has(&wrong_id, "Corporate not found");
    nav_lacks(&wrong_id, "Board resolution");
    nav_lacks(&wrong_id, "Annual filing pack");
    nav_lacks(&wrong_id, "Edit record");
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let texts = render_alias(corporate_record_root, nav_props(denied, "c1", "overview"));
    nav_has(&texts, "Access denied");
    nav_lacks(&texts, "Board resolution");
    nav_lacks(&texts, "Annual filing pack");
    nav_lacks(&texts, "Edit record");
    nav_lacks(&texts, "Change state");
}

#[test]
fn corporate_section_record_shows_only_requested_section() {
    let allowed: Arc<dyn LegalPort> = Arc::new(alias_fake());
    let overview = render_alias(
        corporate_section_root,
        nav_props(allowed.clone(), "c1", "overview"),
    );
    nav_has(&overview, "Board resolution");
    nav_has(&overview, "Annual filing pack");
    nav_has(&overview, "Edit record");
    nav_has(&overview, "Close record");
    nav_lacks(&overview, "Preservation hold");
    nav_lacks(&overview, "Record section not found");
    let holds = render_alias(
        corporate_section_root,
        nav_props(allowed.clone(), "c1", "holds"),
    );
    nav_has(&holds, "Board resolution");
    nav_has(&holds, "Preservation hold");
    nav_has(&holds, "Hold release");
    nav_lacks(&holds, "Edit record");
    nav_lacks(&holds, "Record section not found");
    let bogus = render_alias(
        corporate_section_root,
        nav_props(allowed.clone(), "c1", "bogus"),
    );
    nav_has(&bogus, "Record section not found");
    nav_lacks(&bogus, "Board resolution");
    nav_lacks(&bogus, "Annual filing pack");
    let wrong_id = render_alias(
        corporate_section_root,
        nav_props(allowed.clone(), "gone", "overview"),
    );
    nav_has(&wrong_id, "Corporate not found");
    nav_lacks(&wrong_id, "Board resolution");
    nav_lacks(&wrong_id, "Edit record");
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let texts = render_alias(corporate_section_root, nav_props(denied, "c1", "overview"));
    nav_has(&texts, "Access denied");
    nav_lacks(&texts, "Board resolution");
    nav_lacks(&texts, "Annual filing pack");
    nav_lacks(&texts, "Edit record");
}

#[test]
fn counsel_bare_record_identity_and_denied() {
    let allowed: Arc<dyn LegalPort> = Arc::new(alias_fake());
    let detail = render_alias(
        counsel_record_root,
        nav_props(allowed.clone(), "co1", "overview"),
    );
    nav_has(&detail, "Outside counsel");
    nav_has(&detail, "Spending handoff");
    nav_has(&detail, "Prepare purchase request…");
    nav_lacks(&detail, "Counsel not found");
    nav_lacks(&detail, "Trademark filing");
    let wrong_id = render_alias(
        counsel_record_root,
        nav_props(allowed.clone(), "gone", "overview"),
    );
    nav_has(&wrong_id, "Counsel not found");
    nav_lacks(&wrong_id, "Outside counsel");
    nav_lacks(&wrong_id, "Spending handoff");
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let texts = render_alias(counsel_record_root, nav_props(denied, "co1", "overview"));
    nav_has(&texts, "Access denied");
    nav_lacks(&texts, "Outside counsel");
    nav_lacks(&texts, "Spending handoff");
    nav_lacks(&texts, "Prepare purchase request…");
}

#[test]
fn ip_section_record_shows_only_requested_section() {
    let allowed: Arc<dyn LegalPort> = Arc::new(alias_fake());
    let holds = render_alias(ip_section_root, nav_props(allowed.clone(), "ip1", "holds"));
    nav_has(&holds, "Trademark filing");
    nav_has(&holds, "Preservation hold");
    nav_has(&holds, "Hold release");
    nav_has(&holds, "Close record");
    nav_lacks(&holds, "Edit record");
    nav_lacks(&holds, "Record section not found");
    nav_lacks(&holds, "IP not found");
    let overview = render_alias(
        ip_section_root,
        nav_props(allowed.clone(), "ip1", "overview"),
    );
    nav_has(&overview, "Trademark filing");
    nav_has(&overview, "Edit record");
    nav_lacks(&overview, "Preservation hold");
    nav_lacks(&overview, "Record section not found");
    let bogus = render_alias(ip_section_root, nav_props(allowed.clone(), "ip1", "bogus"));
    nav_has(&bogus, "Record section not found");
    nav_lacks(&bogus, "Trademark filing");
    nav_lacks(&bogus, "Preservation hold");
    let wrong_id = render_alias(
        ip_section_root,
        nav_props(allowed.clone(), "gone", "overview"),
    );
    nav_has(&wrong_id, "IP not found");
    nav_has(&wrong_id, "It may belong to another workspace");
    nav_lacks(&wrong_id, "Trademark filing");
    nav_lacks(&wrong_id, "Change state");
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let texts = render_alias(ip_section_root, nav_props(denied, "ip1", "holds"));
    nav_has(&texts, "Access denied");
    nav_lacks(&texts, "Trademark filing");
    nav_lacks(&texts, "Preservation hold");
    nav_lacks(&texts, "IP not found");
}

#[test]
fn license_bare_record_identity_and_denied() {
    let allowed: Arc<dyn LegalPort> = Arc::new(alias_fake());
    let detail = render_alias(
        license_record_root,
        nav_props(allowed.clone(), "lic1", "overview"),
    );
    nav_has(&detail, "Operating license");
    nav_has(&detail, "Back to Licenses");
    nav_has(&detail, "/holdings/acme/services/legal/license");
    nav_lacks(&detail, "License not found");
    nav_lacks(&detail, "Close record");
    let wrong_id = render_alias(
        license_record_root,
        nav_props(allowed.clone(), "gone", "overview"),
    );
    nav_has(&wrong_id, "License not found");
    nav_lacks(&wrong_id, "Operating license");
    let wrong_kind = render_alias(
        license_record_root,
        nav_props(allowed.clone(), "c1", "overview"),
    );
    nav_has(&wrong_kind, "License not found");
    nav_lacks(&wrong_kind, "MSA Acme");
    nav_lacks(&wrong_kind, "Operating license");
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let texts = render_alias(
        license_record_root,
        nav_props(denied, "lic1", "overview"),
    );
    nav_has(&texts, "Access denied");
    nav_has(&texts, "Back to Licenses");
    nav_lacks(&texts, "Operating license");
    nav_lacks(&texts, "License not found");
}

#[test]
fn matter_section_record_shows_only_requested_section() {
    let allowed: Arc<dyn LegalPort> = Arc::new(alias_fake());
    let holds = render_alias(
        matter_section_root,
        nav_props(allowed.clone(), "m1", "holds"),
    );
    nav_has(&holds, "Labour dispute");
    nav_has(&holds, "Preservation hold");
    nav_has(&holds, "Hold release");
    nav_has(&holds, "Close record");
    nav_lacks(&holds, "Edit record");
    nav_lacks(&holds, "Record section not found");
    nav_lacks(&holds, "Matter not found");
    let overview = render_alias(
        matter_section_root,
        nav_props(allowed.clone(), "m1", "overview"),
    );
    nav_has(&overview, "Labour dispute");
    nav_has(&overview, "Edit record");
    nav_lacks(&overview, "Preservation hold");
    nav_lacks(&overview, "Record section not found");
    let bogus = render_alias(
        matter_section_root,
        nav_props(allowed.clone(), "m1", "bogus"),
    );
    nav_has(&bogus, "Record section not found");
    nav_lacks(&bogus, "Labour dispute");
    nav_lacks(&bogus, "Preservation hold");
    let wrong_id = render_alias(
        matter_section_root,
        nav_props(allowed.clone(), "gone", "overview"),
    );
    nav_has(&wrong_id, "Matter not found");
    nav_lacks(&wrong_id, "Labour dispute");
    nav_lacks(&wrong_id, "Edit record");
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let texts = render_alias(
        matter_section_root,
        nav_props(denied, "m1", "holds"),
    );
    nav_has(&texts, "Access denied");
    nav_lacks(&texts, "Labour dispute");
    nav_lacks(&texts, "Preservation hold");
    nav_lacks(&texts, "Matter not found");
}

#[test]
fn obligation_bare_record_identity_and_denied() {
    let allowed: Arc<dyn LegalPort> = Arc::new(alias_fake());
    let detail = render_alias(
        obligation_record_root,
        nav_props(allowed.clone(), "o1", "overview"),
    );
    nav_has(&detail, "Regulatory filing");
    nav_has(&detail, "Back to Obligations");
    nav_has(&detail, "/holdings/acme/services/legal/obligation");
    nav_has(&detail, "Change state");
    nav_has(&detail, "Preservation hold");
    nav_lacks(&detail, "Obligation not found");
    nav_lacks(&detail, "Close record");
    let wrong_id = render_alias(
        obligation_record_root,
        nav_props(allowed.clone(), "gone", "overview"),
    );
    nav_has(&wrong_id, "Obligation not found");
    nav_lacks(&wrong_id, "Regulatory filing");
    nav_lacks(&wrong_id, "Change state");
    let wrong_kind = render_alias(
        obligation_record_root,
        nav_props(allowed.clone(), "c1", "overview"),
    );
    nav_has(&wrong_kind, "Obligation not found");
    nav_lacks(&wrong_kind, "MSA Acme");
    nav_lacks(&wrong_kind, "Regulatory filing");
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let texts = render_alias(
        obligation_record_root,
        nav_props(denied, "o1", "overview"),
    );
    nav_has(&texts, "Access denied");
    nav_has(&texts, "Back to Obligations");
    nav_lacks(&texts, "Regulatory filing");
    nav_lacks(&texts, "Obligation not found");
    nav_lacks(&texts, "Change state");
    nav_lacks(&texts, "Preservation hold");
}

#[test]
fn obligation_section_record_shows_only_requested_section() {
    let allowed: Arc<dyn LegalPort> = Arc::new(alias_fake());
    let holds = render_alias(
        obligation_section_root,
        nav_props(allowed.clone(), "o1", "holds"),
    );
    nav_has(&holds, "Regulatory filing");
    nav_has(&holds, "Preservation hold");
    nav_has(&holds, "Hold release");
    nav_has(&holds, "Close record");
    nav_lacks(&holds, "Edit record");
    nav_lacks(&holds, "Record section not found");
    nav_lacks(&holds, "Obligation not found");
    let overview = render_alias(
        obligation_section_root,
        nav_props(allowed.clone(), "o1", "overview"),
    );
    nav_has(&overview, "Regulatory filing");
    nav_has(&overview, "Edit record");
    nav_lacks(&overview, "Preservation hold");
    nav_lacks(&overview, "Record section not found");
    let bogus = render_alias(
        obligation_section_root,
        nav_props(allowed.clone(), "o1", "bogus"),
    );
    nav_has(&bogus, "Record section not found");
    nav_lacks(&bogus, "Regulatory filing");
    nav_lacks(&bogus, "Preservation hold");
    let wrong_id = render_alias(
        obligation_section_root,
        nav_props(allowed.clone(), "gone", "overview"),
    );
    nav_has(&wrong_id, "Obligation not found");
    nav_lacks(&wrong_id, "Regulatory filing");
    nav_lacks(&wrong_id, "Edit record");
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let texts = render_alias(
        obligation_section_root,
        nav_props(denied, "o1", "holds"),
    );
    nav_has(&texts, "Access denied");
    nav_has(&texts, "Close record");
    nav_lacks(&texts, "Regulatory filing");
    nav_lacks(&texts, "Preservation hold");
    nav_lacks(&texts, "Obligation not found");
}

#[test]
fn privacy_bare_record_identity_and_denied() {
    let allowed: Arc<dyn LegalPort> = Arc::new(alias_fake());
    let detail = render_alias(
        privacy_record_root,
        nav_props(allowed.clone(), "p1", "overview"),
    );
    nav_has(&detail, "Privacy register");
    nav_has(&detail, "Back to Privacy");
    nav_has(&detail, "/holdings/acme/services/legal/privacy");
    nav_lacks(&detail, "Privacy not found");
    nav_lacks(&detail, "Close record");
    let wrong_id = render_alias(
        privacy_record_root,
        nav_props(allowed.clone(), "gone", "overview"),
    );
    nav_has(&wrong_id, "Privacy not found");
    nav_lacks(&wrong_id, "Privacy register");
    let wrong_kind = render_alias(
        privacy_record_root,
        nav_props(allowed.clone(), "c1", "overview"),
    );
    nav_has(&wrong_kind, "Privacy not found");
    nav_lacks(&wrong_kind, "MSA Acme");
    nav_lacks(&wrong_kind, "Privacy register");
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let texts = render_alias(
        privacy_record_root,
        nav_props(denied, "p1", "overview"),
    );
    nav_has(&texts, "Access denied");
    nav_has(&texts, "Back to Privacy");
    nav_lacks(&texts, "Privacy register");
    nav_lacks(&texts, "Privacy not found");
}

#[test]
fn privacy_section_record_shows_only_requested_section() {
    let allowed: Arc<dyn LegalPort> = Arc::new(alias_fake());
    let holds = render_alias(
        privacy_section_root,
        nav_props(allowed.clone(), "p1", "holds"),
    );
    nav_has(&holds, "Privacy register");
    nav_has(&holds, "Preservation hold");
    nav_has(&holds, "Hold release");
    nav_has(&holds, "Close record");
    nav_lacks(&holds, "Edit record");
    nav_lacks(&holds, "Record section not found");
    nav_lacks(&holds, "Privacy not found");
    let overview = render_alias(
        privacy_section_root,
        nav_props(allowed.clone(), "p1", "overview"),
    );
    nav_has(&overview, "Privacy register");
    nav_has(&overview, "Edit record");
    nav_lacks(&overview, "Preservation hold");
    nav_lacks(&overview, "Record section not found");
    let bogus = render_alias(
        privacy_section_root,
        nav_props(allowed.clone(), "p1", "bogus"),
    );
    nav_has(&bogus, "Record section not found");
    nav_lacks(&bogus, "Privacy register");
    nav_lacks(&bogus, "Preservation hold");
    let wrong_id = render_alias(
        privacy_section_root,
        nav_props(allowed.clone(), "gone", "overview"),
    );
    nav_has(&wrong_id, "Privacy not found");
    nav_lacks(&wrong_id, "Privacy register");
    nav_lacks(&wrong_id, "Edit record");
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let texts = render_alias(
        privacy_section_root,
        nav_props(denied, "p1", "holds"),
    );
    nav_has(&texts, "Access denied");
    nav_lacks(&texts, "Privacy register");
    nav_lacks(&texts, "Preservation hold");
    nav_lacks(&texts, "Privacy not found");
}

#[test]
fn request_bare_record_identity_and_denied() {
    let allowed: Arc<dyn LegalPort> = Arc::new(alias_fake());
    let detail = render_alias(
        request_record_root,
        nav_props(allowed.clone(), "r1", "overview"),
    );
    nav_has(&detail, "Review NDA");
    nav_has(&detail, "Back to Requests");
    nav_has(&detail, "/holdings/acme/services/legal/request");
    nav_lacks(&detail, "Request not found");
    nav_lacks(&detail, "Close record");
    let wrong_id = render_alias(
        request_record_root,
        nav_props(allowed.clone(), "gone", "overview"),
    );
    nav_has(&wrong_id, "Request not found");
    nav_lacks(&wrong_id, "Review NDA");
    let wrong_kind = render_alias(
        request_record_root,
        nav_props(allowed.clone(), "c1", "overview"),
    );
    nav_has(&wrong_kind, "Request not found");
    nav_lacks(&wrong_kind, "MSA Acme");
    nav_lacks(&wrong_kind, "Review NDA");
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let texts = render_alias(
        request_record_root,
        nav_props(denied, "r1", "overview"),
    );
    nav_has(&texts, "Access denied");
    nav_has(&texts, "Back to Requests");
    nav_lacks(&texts, "Review NDA");
    nav_lacks(&texts, "Request not found");
}

#[test]
fn request_section_record_shows_only_requested_section() {
    let allowed: Arc<dyn LegalPort> = Arc::new(alias_fake());
    let holds = render_alias(
        request_section_root,
        nav_props(allowed.clone(), "r1", "holds"),
    );
    nav_has(&holds, "Review NDA");
    nav_has(&holds, "Preservation hold");
    nav_has(&holds, "Hold release");
    nav_has(&holds, "Close record");
    nav_lacks(&holds, "Edit record");
    nav_lacks(&holds, "Record section not found");
    nav_lacks(&holds, "Request not found");
    let overview = render_alias(
        request_section_root,
        nav_props(allowed.clone(), "r1", "overview"),
    );
    nav_has(&overview, "Review NDA");
    nav_lacks(&overview, "Preservation hold");
    nav_lacks(&overview, "Hold release");
    nav_lacks(&overview, "Record section not found");
    let bogus = render_alias(
        request_section_root,
        nav_props(allowed.clone(), "r1", "bogus"),
    );
    nav_has(&bogus, "Record section not found");
    nav_lacks(&bogus, "Review NDA");
    nav_lacks(&bogus, "Preservation hold");
    let wrong_id = render_alias(
        request_section_root,
        nav_props(allowed.clone(), "gone", "overview"),
    );
    nav_has(&wrong_id, "Request not found");
    nav_lacks(&wrong_id, "Review NDA");
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let texts = render_alias(
        request_section_root,
        nav_props(denied, "r1", "holds"),
    );
    nav_has(&texts, "Access denied");
    nav_lacks(&texts, "Review NDA");
    nav_lacks(&texts, "Preservation hold");
    nav_lacks(&texts, "Request not found");
}

#[test]
fn rule_bare_record_identity_and_denied() {
    let allowed: Arc<dyn LegalPort> = Arc::new(alias_fake());
    let detail = render_alias(rule_record_root, nav_props(allowed.clone(), "ru1", "overview"));
    nav_has(&detail, "Labour protection rule");
    nav_has(&detail, "Statutory obligation register");
    nav_has(&detail, "Edit record");
    nav_has(&detail, "Change state");
    nav_has(&detail, "Rule impact");
    nav_has(&detail, "Back to Rules");
    nav_has(&detail, "/holdings/acme/services/legal/rule");
    nav_lacks(&detail, "Rule not found");
    nav_lacks(&detail, "Close record");
    let wrong_id = render_alias(rule_record_root, nav_props(allowed.clone(), "gone", "overview"));
    nav_has(&wrong_id, "Rule not found");
    nav_lacks(&wrong_id, "Labour protection rule");
    nav_lacks(&wrong_id, "Statutory obligation register");
    nav_lacks(&wrong_id, "Rule impact");
    let wrong_kind = render_alias(rule_record_root, nav_props(allowed.clone(), "c1", "overview"));
    nav_has(&wrong_kind, "Rule not found");
    nav_lacks(&wrong_kind, "MSA Acme");
    nav_lacks(&wrong_kind, "Labour protection rule");
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let texts = render_alias(rule_record_root, nav_props(denied, "ru1", "overview"));
    nav_has(&texts, "Access denied");
    nav_has(&texts, "Back to Rules");
    nav_lacks(&texts, "Labour protection rule");
    nav_lacks(&texts, "Statutory obligation register");
    nav_lacks(&texts, "Rule impact");
    nav_lacks(&texts, "Rule not found");
}

#[test]
fn rule_section_record_shows_only_requested_section() {
    let allowed: Arc<dyn LegalPort> = Arc::new(alias_fake());
    let holds = render_alias(rule_section_root, nav_props(allowed.clone(), "ru1", "holds"));
    nav_has(&holds, "Labour protection rule");
    nav_has(&holds, "Preservation hold");
    nav_has(&holds, "Hold release");
    nav_has(&holds, "Close record");
    nav_lacks(&holds, "Edit record");
    nav_lacks(&holds, "Change state");
    nav_lacks(&holds, "Rule impact");
    nav_lacks(&holds, "Record section not found");
    nav_lacks(&holds, "Rule not found");
    let overview = render_alias(
        rule_section_root,
        nav_props(allowed.clone(), "ru1", "overview"),
    );
    nav_has(&overview, "Labour protection rule");
    nav_has(&overview, "Statutory obligation register");
    nav_has(&overview, "Edit record");
    nav_lacks(&overview, "Preservation hold");
    nav_lacks(&overview, "Rule impact");
    nav_lacks(&overview, "Record section not found");
    let bogus = render_alias(rule_section_root, nav_props(allowed.clone(), "ru1", "bogus"));
    nav_has(&bogus, "Record section not found");
    nav_lacks(&bogus, "Labour protection rule");
    nav_lacks(&bogus, "Preservation hold");
    let wrong_id = render_alias(
        rule_section_root,
        nav_props(allowed.clone(), "gone", "overview"),
    );
    nav_has(&wrong_id, "Rule not found");
    nav_lacks(&wrong_id, "Labour protection rule");
    nav_lacks(&wrong_id, "Edit record");
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let texts = render_alias(rule_section_root, nav_props(denied, "ru1", "holds"));
    nav_has(&texts, "Access denied");
    nav_has(&texts, "Close record");
    nav_lacks(&texts, "Labour protection rule");
    nav_lacks(&texts, "Preservation hold");
    nav_lacks(&texts, "Rule not found");
}

#[test]
fn template_bare_record_identity_and_denied() {
    let allowed: Arc<dyn LegalPort> = Arc::new(alias_fake());
    let detail = render_alias(
        template_record_root,
        nav_props(allowed.clone(), "tpl1", "overview"),
    );
    nav_has(&detail, "Service agreement template");
    nav_has(&detail, "Approved clause library");
    nav_has(&detail, "Template content");
    nav_has(&detail, "Back to Templates");
    nav_has(&detail, "/holdings/acme/services/legal/template");
    nav_lacks(&detail, "Template not found");
    nav_lacks(&detail, "Close record");
    let wrong_id = render_alias(
        template_record_root,
        nav_props(allowed.clone(), "gone", "overview"),
    );
    nav_has(&wrong_id, "Template not found");
    nav_lacks(&wrong_id, "Service agreement template");
    nav_lacks(&wrong_id, "Approved clause library");
    nav_lacks(&wrong_id, "Template content");
    let wrong_kind = render_alias(
        template_record_root,
        nav_props(allowed.clone(), "c1", "overview"),
    );
    nav_has(&wrong_kind, "Template not found");
    nav_lacks(&wrong_kind, "MSA Acme");
    nav_lacks(&wrong_kind, "Service agreement template");
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let texts = render_alias(
        template_record_root,
        nav_props(denied, "tpl1", "overview"),
    );
    nav_has(&texts, "Access denied");
    nav_has(&texts, "Back to Templates");
    nav_lacks(&texts, "Service agreement template");
    nav_lacks(&texts, "Approved clause library");
    nav_lacks(&texts, "Template content");
    nav_lacks(&texts, "Template not found");
}

#[test]
fn template_section_record_shows_only_requested_section() {
    let allowed: Arc<dyn LegalPort> = Arc::new(alias_fake());
    let holds = render_alias(
        template_section_root,
        nav_props(allowed.clone(), "tpl1", "holds"),
    );
    nav_has(&holds, "Service agreement template");
    nav_has(&holds, "Preservation hold");
    nav_has(&holds, "Hold release");
    nav_has(&holds, "Close record");
    nav_lacks(&holds, "Edit record");
    nav_lacks(&holds, "Template content");
    nav_lacks(&holds, "Record section not found");
    nav_lacks(&holds, "Template not found");
    let overview = render_alias(
        template_section_root,
        nav_props(allowed.clone(), "tpl1", "overview"),
    );
    nav_has(&overview, "Service agreement template");
    nav_has(&overview, "Template content");
    nav_has(&overview, "Edit record");
    nav_lacks(&overview, "Preservation hold");
    nav_lacks(&overview, "Record section not found");
    let bogus = render_alias(
        template_section_root,
        nav_props(allowed.clone(), "tpl1", "bogus"),
    );
    nav_has(&bogus, "Record section not found");
    nav_lacks(&bogus, "Service agreement template");
    nav_lacks(&bogus, "Template content");
    let wrong_id = render_alias(
        template_section_root,
        nav_props(allowed.clone(), "gone", "overview"),
    );
    nav_has(&wrong_id, "Template not found");
    nav_lacks(&wrong_id, "Service agreement template");
    nav_lacks(&wrong_id, "Edit record");
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let texts = render_alias(
        template_section_root,
        nav_props(denied, "tpl1", "holds"),
    );
    nav_has(&texts, "Access denied");
    nav_lacks(&texts, "Service agreement template");
    nav_lacks(&texts, "Preservation hold");
    nav_lacks(&texts, "Template not found");
}

use std::sync::atomic::{AtomicUsize, Ordering};

struct NavEl {
    text: String,
    kids: Vec<usize>,
    parent: Option<usize>,
}

struct NavTree {
    els: Vec<NavEl>,
    by_id: HashMap<usize, usize>,
    stack: Vec<usize>,
}

impl NavTree {
    fn new() -> Self {
        Self {
            els: vec![NavEl {
                text: String::new(),
                kids: Vec::new(),
                parent: None,
            }],
            by_id: HashMap::from([(0, 0)]),
            stack: Vec::new(),
        }
    }

    fn top(&self) -> usize {
        *self.stack.last().expect("mutation stack")
    }

    fn detach(&mut self, idx: usize) {
        if let Some(parent) = self.els[idx].parent.take() {
            self.els[parent].kids.retain(|kid| *kid != idx);
        }
    }

    fn insert(&mut self, parent: usize, at: usize, items: &[usize]) {
        for (offset, item) in items.iter().enumerate() {
            self.detach(*item);
            self.els[*item].parent = Some(parent);
            self.els[parent].kids.insert(at + offset, *item);
        }
    }

    fn clone_sub(&mut self, idx: usize) -> usize {
        let src = &self.els[idx];
        let copy = NavEl {
            text: src.text.clone(),
            kids: Vec::new(),
            parent: None,
        };
        let at = self.els.len();
        self.els.push(copy);
        let kids = self.els[idx].kids.clone();
        for kid in kids {
            let kid_copy = self.clone_sub(kid);
            self.els[kid_copy].parent = Some(at);
            self.els[at].kids.push(kid_copy);
        }
        at
    }

    fn apply(&mut self, mutations: Mutations) {
        for edit in mutations.edits {
            match edit {
                Mutation::PushId { id } => {
                    let node = self.by_id[&id.raw()];
                    self.stack.push(node);
                }
                Mutation::SetId { id } => {
                    let node = self.top();
                    self.by_id.insert(id.raw(), node);
                }
                Mutation::Child { index } => {
                    let parent = self.top();
                    let kid = self.els[parent].kids[index];
                    *self.stack.last_mut().expect("mutation stack") = kid;
                }
                Mutation::Pop => {
                    self.stack.pop();
                }
                Mutation::CreateElement { .. } | Mutation::CreateText { .. } => {
                    let text = match &edit {
                        Mutation::CreateText { value } => value.clone(),
                        _ => String::new(),
                    };
                    let at = self.els.len();
                    self.els.push(NavEl {
                        text,
                        kids: Vec::new(),
                        parent: None,
                    });
                    self.stack.push(at);
                }
                Mutation::Clone => {
                    let node = self.top();
                    let copy = self.clone_sub(node);
                    *self.stack.last_mut().expect("mutation stack") = copy;
                }
                Mutation::AppendChildren { m } => {
                    let parent_at = self.stack.len() - m - 1;
                    let parent = self.stack[parent_at];
                    let items: Vec<usize> = self.stack.drain(parent_at + 1..).collect();
                    let at = self.els[parent].kids.len();
                    self.insert(parent, at, &items);
                }
                Mutation::ReplaceWith { m } => {
                    let target_at = self.stack.len() - m - 1;
                    let target = self.stack[target_at];
                    let items: Vec<usize> = self.stack.drain(target_at + 1..).collect();
                    self.stack.pop();
                    if let Some(parent) = self.els[target].parent {
                        let at = self.els[parent]
                            .kids
                            .iter()
                            .position(|kid| *kid == target)
                            .expect("replace target");
                        self.detach(target);
                        self.insert(parent, at, &items);
                    }
                }
                Mutation::InsertAfter { m } => {
                    let anchor_at = self.stack.len() - m - 1;
                    let anchor = self.stack[anchor_at];
                    let items: Vec<usize> = self.stack.drain(anchor_at + 1..).collect();
                    if let Some(parent) = self.els[anchor].parent {
                        let at = self.els[parent]
                            .kids
                            .iter()
                            .position(|kid| *kid == anchor)
                            .expect("insert anchor")
                            + 1;
                        self.insert(parent, at, &items);
                    }
                }
                Mutation::InsertBefore { m } => {
                    let anchor_at = self.stack.len() - m - 1;
                    let anchor = self.stack[anchor_at];
                    let items: Vec<usize> = self.stack.drain(anchor_at + 1..).collect();
                    if let Some(parent) = self.els[anchor].parent {
                        let at = self.els[parent]
                            .kids
                            .iter()
                            .position(|kid| *kid == anchor)
                            .expect("insert anchor");
                        self.insert(parent, at, &items);
                    }
                }
                Mutation::SetAttribute { .. } => {}
                Mutation::SetText { value } => {
                    let node = self.top();
                    self.els[node].text = value;
                }
                Mutation::NewEventListener { .. } | Mutation::RemoveEventListener { .. } => {}
                Mutation::Remove => {
                    if let Some(node) = self.stack.pop() {
                        self.detach(node);
                    }
                }
            }
        }
    }

    fn text_of(&self, idx: usize) -> String {
        let mut out = self.els[idx].text.clone();
        for kid in self.els[idx].kids.clone() {
            out.push_str(&self.text_of(kid));
        }
        out
    }
}

type NavTarget = (NavPort, &'static str, String, String);

#[derive(Clone)]
struct AliasNavProps {
    gate: Arc<AtomicUsize>,
    targets: Vec<NavTarget>,
}

impl PartialEq for AliasNavProps {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.gate, &other.gate)
            && self.targets.len() == other.targets.len()
            && self
                .targets
                .iter()
                .zip(&other.targets)
                .all(|(a, b)| a.0 == b.0 && a.1 == b.1 && a.2 == b.2 && a.3 == b.3)
    }
}

fn alias_nav_root(props: AliasNavProps) -> dioxus::prelude::Element {
    let stage = props
        .gate
        .load(Ordering::Relaxed)
        .min(props.targets.len() - 1);
    let (port, kind, id, section) = props.targets[stage].clone();
    if section.is_empty() {
        KindRecord(port.0, "acme".to_owned(), kind, id)
    } else {
        KindSectionRecord(port.0, "acme".to_owned(), kind, id, section)
    }
}

struct AliasLive {
    dom: dioxus::dioxus_vdom::VirtualDom,
    tree: NavTree,
    gate: Arc<AtomicUsize>,
}

impl AliasLive {
    fn start(targets: Vec<NavTarget>) -> Self {
        let gate = Arc::new(AtomicUsize::new(0));
        let props = AliasNavProps {
            gate: gate.clone(),
            targets,
        };
        let mut live = Self {
            dom: dioxus::dioxus_vdom::VirtualDom::new_with_props(alias_nav_root, props),
            tree: NavTree::new(),
            gate,
        };
        let mutations = live.dom.rebuild_to_vec();
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn settle(&mut self) {
        for _ in 0..48 {
            self.dom.process_events();
            let mutations = self.dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            self.tree.apply(mutations);
            if done {
                break;
            }
        }
    }

    fn go(&mut self, stage: usize) {
        self.gate.store(stage, Ordering::Relaxed);
        self.dom.mark_all_dirty();
        self.settle();
    }

    fn showing(&self, needle: &str) -> bool {
        self.tree.text_of(0).contains(needle)
    }
}

#[test]
fn ip_section_navigation_drops_stale_context() {
    let allowed: Arc<dyn LegalPort> = Arc::new(alias_fake());
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let mut live = AliasLive::start(vec![
        (NavPort(allowed.clone()), "ip", "ip1".to_owned(), "holds".to_owned()),
        (
            NavPort(allowed.clone()),
            "ip",
            "ip1".to_owned(),
            "overview".to_owned(),
        ),
        (
            NavPort(allowed.clone()),
            "ip",
            "gone".to_owned(),
            "overview".to_owned(),
        ),
        (NavPort(denied), "ip", "ip1".to_owned(), "overview".to_owned()),
    ]);
    assert!(live.showing("Trademark filing"));
    assert!(live.showing("Preservation hold"));
    assert!(!live.showing("Edit record"));
    live.go(1);
    assert!(live.showing("Trademark filing"));
    assert!(live.showing("Edit record"));
    assert!(!live.showing("Preservation hold"));
    live.go(2);
    assert!(live.showing("IP not found"));
    assert!(!live.showing("Trademark filing"));
    assert!(!live.showing("Edit record"));
    assert!(!live.showing("Change state"));
    live.go(3);
    assert!(live.showing("Access denied"));
    assert!(!live.showing("Trademark filing"));
    assert!(!live.showing("IP not found"));
    assert!(!live.showing("Edit record"));
}

#[test]
fn contract_bare_navigation_drops_stale_context() {
    let allowed: Arc<dyn LegalPort> = Arc::new(alias_fake());
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let mut live = AliasLive::start(vec![
        (NavPort(allowed.clone()), "contract", "c1".to_owned(), String::new()),
        (
            NavPort(allowed.clone()),
            "contract",
            "gone".to_owned(),
            String::new(),
        ),
        (NavPort(denied), "contract", "c1".to_owned(), String::new()),
    ]);
    assert!(live.showing("MSA Acme"));
    assert!(live.showing("Change state"));
    assert!(live.showing("Preservation hold"));
    live.go(1);
    assert!(live.showing("Contract not found"));
    assert!(!live.showing("MSA Acme"));
    assert!(!live.showing("Change state"));
    assert!(!live.showing("Preservation hold"));
    live.go(2);
    assert!(live.showing("Access denied"));
    assert!(!live.showing("MSA Acme"));
    assert!(!live.showing("Contract not found"));
    assert!(!live.showing("Change state"));
}

#[test]
fn license_navigation_drops_stale_context() {
    let allowed: Arc<dyn LegalPort> = Arc::new(alias_fake());
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let mut live = AliasLive::start(vec![
        (
            NavPort(allowed.clone()),
            "license",
            "lic1".to_owned(),
            "holds".to_owned(),
        ),
        (
            NavPort(allowed.clone()),
            "license",
            "lic1".to_owned(),
            String::new(),
        ),
        (
            NavPort(allowed.clone()),
            "license",
            "gone".to_owned(),
            "overview".to_owned(),
        ),
        (
            NavPort(denied),
            "license",
            "lic1".to_owned(),
            "overview".to_owned(),
        ),
    ]);
    assert!(live.showing("Operating license"));
    assert!(live.showing("Preservation hold"));
    assert!(live.showing("Close record"));
    assert!(!live.showing("Edit record"));
    live.go(1);
    assert!(live.showing("Operating license"));
    assert!(live.showing("Back to Licenses"));
    assert!(!live.showing("Close record"));
    assert!(!live.showing("Full view"));
    live.go(2);
    assert!(live.showing("License not found"));
    assert!(!live.showing("Operating license"));
    assert!(!live.showing("Close record"));
    live.go(3);
    assert!(live.showing("Access denied"));
    assert!(!live.showing("Operating license"));
    assert!(!live.showing("License not found"));
}

#[test]
fn matter_section_navigation_drops_stale_context() {
    let allowed: Arc<dyn LegalPort> = Arc::new(alias_fake());
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let mut live = AliasLive::start(vec![
        (
            NavPort(allowed.clone()),
            "matter",
            "m1".to_owned(),
            "holds".to_owned(),
        ),
        (
            NavPort(allowed.clone()),
            "matter",
            "m1".to_owned(),
            "overview".to_owned(),
        ),
        (
            NavPort(allowed.clone()),
            "matter",
            "gone".to_owned(),
            "overview".to_owned(),
        ),
        (
            NavPort(denied),
            "matter",
            "m1".to_owned(),
            "overview".to_owned(),
        ),
    ]);
    assert!(live.showing("Labour dispute"));
    assert!(live.showing("Preservation hold"));
    assert!(!live.showing("Edit record"));
    live.go(1);
    assert!(live.showing("Labour dispute"));
    assert!(live.showing("Edit record"));
    assert!(!live.showing("Preservation hold"));
    live.go(2);
    assert!(live.showing("Matter not found"));
    assert!(!live.showing("Labour dispute"));
    assert!(!live.showing("Edit record"));
    live.go(3);
    assert!(live.showing("Access denied"));
    assert!(!live.showing("Labour dispute"));
    assert!(!live.showing("Matter not found"));
    assert!(!live.showing("Edit record"));
}

#[test]
fn matter_bare_navigation_drops_stale_context() {
    let allowed: Arc<dyn LegalPort> = Arc::new(alias_fake());
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let mut live = AliasLive::start(vec![
        (NavPort(allowed.clone()), "matter", "m1".to_owned(), String::new()),
        (NavPort(allowed.clone()), "matter", "c1".to_owned(), String::new()),
        (NavPort(denied), "matter", "m1".to_owned(), String::new()),
    ]);
    assert!(live.showing("Labour dispute"));
    assert!(live.showing("Back to Matters"));
    assert!(live.showing("Change state"));
    assert!(live.showing("Preservation hold"));
    live.go(1);
    assert!(live.showing("Matter not found"));
    assert!(!live.showing("Labour dispute"));
    assert!(!live.showing("MSA Acme"));
    assert!(!live.showing("Change state"));
    live.go(2);
    assert!(live.showing("Access denied"));
    assert!(!live.showing("Labour dispute"));
    assert!(!live.showing("Matter not found"));
    assert!(!live.showing("Change state"));
}

#[test]
fn obligation_section_navigation_drops_stale_context() {
    let allowed: Arc<dyn LegalPort> = Arc::new(alias_fake());
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let mut live = AliasLive::start(vec![
        (
            NavPort(allowed.clone()),
            "obligation",
            "o1".to_owned(),
            "holds".to_owned(),
        ),
        (
            NavPort(allowed.clone()),
            "obligation",
            "o1".to_owned(),
            "overview".to_owned(),
        ),
        (
            NavPort(allowed.clone()),
            "obligation",
            "gone".to_owned(),
            "overview".to_owned(),
        ),
        (
            NavPort(denied),
            "obligation",
            "o1".to_owned(),
            "overview".to_owned(),
        ),
    ]);
    assert!(live.showing("Regulatory filing"));
    assert!(live.showing("Preservation hold"));
    assert!(!live.showing("Edit record"));
    live.go(1);
    assert!(live.showing("Regulatory filing"));
    assert!(live.showing("Edit record"));
    assert!(!live.showing("Preservation hold"));
    live.go(2);
    assert!(live.showing("Obligation not found"));
    assert!(!live.showing("Regulatory filing"));
    assert!(!live.showing("Edit record"));
    live.go(3);
    assert!(live.showing("Access denied"));
    assert!(live.showing("Close record"));
    assert!(!live.showing("Regulatory filing"));
    assert!(!live.showing("Obligation not found"));
    assert!(!live.showing("Edit record"));
}

#[test]
fn obligation_bare_navigation_drops_stale_context() {
    let allowed: Arc<dyn LegalPort> = Arc::new(alias_fake());
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let mut live = AliasLive::start(vec![
        (
            NavPort(allowed.clone()),
            "obligation",
            "o1".to_owned(),
            String::new(),
        ),
        (
            NavPort(allowed.clone()),
            "obligation",
            "gone".to_owned(),
            String::new(),
        ),
        (NavPort(denied), "obligation", "o1".to_owned(), String::new()),
    ]);
    assert!(live.showing("Regulatory filing"));
    assert!(live.showing("Back to Obligations"));
    assert!(live.showing("Change state"));
    assert!(live.showing("Preservation hold"));
    live.go(1);
    assert!(live.showing("Obligation not found"));
    assert!(!live.showing("Regulatory filing"));
    assert!(!live.showing("Change state"));
    assert!(!live.showing("Preservation hold"));
    live.go(2);
    assert!(live.showing("Access denied"));
    assert!(!live.showing("Regulatory filing"));
    assert!(!live.showing("Obligation not found"));
    assert!(!live.showing("Change state"));
}

#[test]
fn privacy_navigation_drops_stale_context() {
    let allowed: Arc<dyn LegalPort> = Arc::new(alias_fake());
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let mut live = AliasLive::start(vec![
        (
            NavPort(allowed.clone()),
            "privacy",
            "p1".to_owned(),
            "holds".to_owned(),
        ),
        (
            NavPort(allowed.clone()),
            "privacy",
            "p1".to_owned(),
            String::new(),
        ),
        (
            NavPort(allowed.clone()),
            "privacy",
            "gone".to_owned(),
            "overview".to_owned(),
        ),
        (
            NavPort(denied),
            "privacy",
            "p1".to_owned(),
            "overview".to_owned(),
        ),
    ]);
    assert!(live.showing("Privacy register"));
    assert!(live.showing("Preservation hold"));
    assert!(live.showing("Close record"));
    assert!(!live.showing("Edit record"));
    live.go(1);
    assert!(live.showing("Privacy register"));
    assert!(live.showing("Back to Privacy"));
    assert!(!live.showing("Close record"));
    assert!(!live.showing("Full view"));
    live.go(2);
    assert!(live.showing("Privacy not found"));
    assert!(!live.showing("Privacy register"));
    live.go(3);
    assert!(live.showing("Access denied"));
    assert!(!live.showing("Privacy register"));
    assert!(!live.showing("Privacy not found"));
}

#[test]
fn request_navigation_drops_stale_context() {
    let allowed: Arc<dyn LegalPort> = Arc::new(alias_fake());
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let mut live = AliasLive::start(vec![
        (
            NavPort(allowed.clone()),
            "request",
            "r1".to_owned(),
            "holds".to_owned(),
        ),
        (
            NavPort(allowed.clone()),
            "request",
            "r1".to_owned(),
            String::new(),
        ),
        (
            NavPort(allowed.clone()),
            "request",
            "gone".to_owned(),
            "overview".to_owned(),
        ),
        (
            NavPort(denied),
            "request",
            "r1".to_owned(),
            "overview".to_owned(),
        ),
    ]);
    assert!(live.showing("Review NDA"));
    assert!(live.showing("Preservation hold"));
    assert!(live.showing("Close record"));
    assert!(!live.showing("Edit record"));
    live.go(1);
    assert!(live.showing("Review NDA"));
    assert!(live.showing("Back to Requests"));
    assert!(!live.showing("Close record"));
    assert!(!live.showing("Full view"));
    live.go(2);
    assert!(live.showing("Request not found"));
    assert!(!live.showing("Review NDA"));
    live.go(3);
    assert!(live.showing("Access denied"));
    assert!(!live.showing("Review NDA"));
    assert!(!live.showing("Request not found"));
}

#[test]
fn rule_navigation_drops_stale_context() {
    let allowed: Arc<dyn LegalPort> = Arc::new(alias_fake());
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let mut live = AliasLive::start(vec![
        (
            NavPort(allowed.clone()),
            "rule",
            "ru1".to_owned(),
            "holds".to_owned(),
        ),
        (
            NavPort(allowed.clone()),
            "rule",
            "ru1".to_owned(),
            String::new(),
        ),
        (
            NavPort(allowed.clone()),
            "rule",
            "gone".to_owned(),
            "overview".to_owned(),
        ),
        (
            NavPort(denied),
            "rule",
            "ru1".to_owned(),
            "overview".to_owned(),
        ),
    ]);
    assert!(live.showing("Labour protection rule"));
    assert!(live.showing("Preservation hold"));
    assert!(live.showing("Close record"));
    assert!(!live.showing("Edit record"));
    assert!(!live.showing("Rule impact"));
    live.go(1);
    assert!(live.showing("Labour protection rule"));
    assert!(live.showing("Back to Rules"));
    assert!(live.showing("Rule impact"));
    assert!(!live.showing("Close record"));
    assert!(!live.showing("Full view"));
    live.go(2);
    assert!(live.showing("Rule not found"));
    assert!(!live.showing("Labour protection rule"));
    assert!(!live.showing("Rule impact"));
    live.go(3);
    assert!(live.showing("Access denied"));
    assert!(!live.showing("Labour protection rule"));
    assert!(!live.showing("Rule not found"));
}

#[test]
fn template_navigation_drops_stale_context() {
    let allowed: Arc<dyn LegalPort> = Arc::new(alias_fake());
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let mut live = AliasLive::start(vec![
        (
            NavPort(allowed.clone()),
            "template",
            "tpl1".to_owned(),
            "holds".to_owned(),
        ),
        (
            NavPort(allowed.clone()),
            "template",
            "tpl1".to_owned(),
            String::new(),
        ),
        (
            NavPort(allowed.clone()),
            "template",
            "gone".to_owned(),
            "overview".to_owned(),
        ),
        (
            NavPort(denied),
            "template",
            "tpl1".to_owned(),
            "overview".to_owned(),
        ),
    ]);
    assert!(live.showing("Service agreement template"));
    assert!(live.showing("Preservation hold"));
    assert!(live.showing("Close record"));
    assert!(!live.showing("Edit record"));
    assert!(!live.showing("Template content"));
    live.go(1);
    assert!(live.showing("Service agreement template"));
    assert!(live.showing("Back to Templates"));
    assert!(!live.showing("Close record"));
    assert!(!live.showing("Full view"));
    live.go(2);
    assert!(live.showing("Template not found"));
    assert!(!live.showing("Service agreement template"));
    live.go(3);
    assert!(live.showing("Access denied"));
    assert!(!live.showing("Service agreement template"));
    assert!(!live.showing("Template not found"));
}

#[test]
fn compliance_section_navigation_drops_stale_context() {
    let allowed: Arc<dyn LegalPort> = Arc::new(alias_fake());
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let mut live = AliasLive::start(vec![
        (
            NavPort(allowed.clone()),
            "compliance",
            "k1".to_owned(),
            "holds".to_owned(),
        ),
        (
            NavPort(allowed.clone()),
            "compliance",
            "k1".to_owned(),
            "overview".to_owned(),
        ),
        (
            NavPort(allowed.clone()),
            "compliance",
            "gone".to_owned(),
            "overview".to_owned(),
        ),
        (
            NavPort(denied),
            "compliance",
            "k1".to_owned(),
            "overview".to_owned(),
        ),
    ]);
    assert!(live.showing("Compliance review"));
    assert!(live.showing("Preservation hold"));
    assert!(live.showing("Close record"));
    assert!(!live.showing("Edit record"));
    live.go(1);
    assert!(live.showing("Compliance review"));
    assert!(live.showing("Edit record"));
    assert!(!live.showing("Preservation hold"));
    live.go(2);
    assert!(live.showing("Compliance not found"));
    assert!(!live.showing("Compliance review"));
    assert!(!live.showing("Edit record"));
    live.go(3);
    assert!(live.showing("Access denied"));
    assert!(!live.showing("Compliance review"));
    assert!(!live.showing("Compliance not found"));
    assert!(!live.showing("Edit record"));
}

#[test]
fn contract_section_navigation_drops_stale_context() {
    let allowed: Arc<dyn LegalPort> = Arc::new(alias_fake());
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let mut live = AliasLive::start(vec![
        (
            NavPort(allowed.clone()),
            "contract",
            "c1".to_owned(),
            "holds".to_owned(),
        ),
        (
            NavPort(allowed.clone()),
            "contract",
            "c1".to_owned(),
            "overview".to_owned(),
        ),
        (
            NavPort(allowed.clone()),
            "contract",
            "gone".to_owned(),
            "overview".to_owned(),
        ),
        (
            NavPort(denied),
            "contract",
            "c1".to_owned(),
            "overview".to_owned(),
        ),
    ]);
    assert!(live.showing("MSA Acme"));
    assert!(live.showing("Preservation hold"));
    assert!(live.showing("Close record"));
    assert!(!live.showing("Edit record"));
    live.go(1);
    assert!(live.showing("MSA Acme"));
    assert!(live.showing("Edit record"));
    assert!(!live.showing("Preservation hold"));
    live.go(2);
    assert!(live.showing("Contract not found"));
    assert!(!live.showing("MSA Acme"));
    assert!(!live.showing("Edit record"));
    live.go(3);
    assert!(live.showing("Access denied"));
    assert!(!live.showing("MSA Acme"));
    assert!(!live.showing("Contract not found"));
    assert!(!live.showing("Edit record"));
}

#[test]
fn corporate_navigation_drops_stale_context() {
    let allowed: Arc<dyn LegalPort> = Arc::new(alias_fake());
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let mut live = AliasLive::start(vec![
        (
            NavPort(allowed.clone()),
            "corporate",
            "c1".to_owned(),
            "holds".to_owned(),
        ),
        (
            NavPort(allowed.clone()),
            "corporate",
            "c1".to_owned(),
            String::new(),
        ),
        (
            NavPort(allowed.clone()),
            "corporate",
            "gone".to_owned(),
            "overview".to_owned(),
        ),
        (
            NavPort(denied),
            "corporate",
            "c1".to_owned(),
            "overview".to_owned(),
        ),
    ]);
    assert!(live.showing("Board resolution"));
    assert!(live.showing("Preservation hold"));
    assert!(live.showing("Hold release"));
    assert!(!live.showing("Edit record"));
    live.go(1);
    assert!(live.showing("Board resolution"));
    assert!(live.showing("Annual filing pack"));
    assert!(!live.showing("Close record"));
    assert!(!live.showing("Full view"));
    live.go(2);
    assert!(live.showing("Corporate not found"));
    assert!(!live.showing("Board resolution"));
    assert!(!live.showing("Annual filing pack"));
    assert!(!live.showing("Edit record"));
    live.go(3);
    assert!(live.showing("Access denied"));
    assert!(!live.showing("Board resolution"));
    assert!(!live.showing("Corporate not found"));
    assert!(!live.showing("Edit record"));
}

#[test]
fn counsel_navigation_drops_stale_context() {
    let allowed: Arc<dyn LegalPort> = Arc::new(alias_fake());
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let mut live = AliasLive::start(vec![
        (
            NavPort(allowed.clone()),
            "counsel",
            "co1".to_owned(),
            "holds".to_owned(),
        ),
        (
            NavPort(allowed.clone()),
            "counsel",
            "co1".to_owned(),
            String::new(),
        ),
        (
            NavPort(allowed.clone()),
            "counsel",
            "gone".to_owned(),
            "overview".to_owned(),
        ),
        (
            NavPort(denied),
            "counsel",
            "co1".to_owned(),
            "overview".to_owned(),
        ),
    ]);
    assert!(live.showing("Outside counsel"));
    assert!(live.showing("Preservation hold"));
    assert!(!live.showing("Edit record"));
    live.go(1);
    assert!(live.showing("Outside counsel"));
    assert!(live.showing("Spending handoff"));
    assert!(!live.showing("Close record"));
    assert!(!live.showing("Full view"));
    live.go(2);
    assert!(live.showing("Counsel not found"));
    assert!(!live.showing("Outside counsel"));
    assert!(!live.showing("Spending handoff"));
    live.go(3);
    assert!(live.showing("Access denied"));
    assert!(!live.showing("Outside counsel"));
    assert!(!live.showing("Counsel not found"));
    assert!(!live.showing("Spending handoff"));
}

#[test]
fn ip_bare_navigation_drops_stale_context() {
    let allowed: Arc<dyn LegalPort> = Arc::new(alias_fake());
    let denied: Arc<dyn LegalPort> = Arc::new(ComplianceNavDenied);
    let mut live = AliasLive::start(vec![
        (NavPort(allowed.clone()), "ip", "ip1".to_owned(), String::new()),
        (NavPort(allowed.clone()), "ip", "gone".to_owned(), String::new()),
        (NavPort(denied), "ip", "ip1".to_owned(), String::new()),
    ]);
    assert!(live.showing("Trademark filing"));
    assert!(live.showing("Change state"));
    assert!(live.showing("Preservation hold"));
    live.go(1);
    assert!(live.showing("IP not found"));
    assert!(!live.showing("Trademark filing"));
    assert!(!live.showing("Change state"));
    assert!(!live.showing("Preservation hold"));
    live.go(2);
    assert!(live.showing("Access denied"));
    assert!(!live.showing("Trademark filing"));
    assert!(!live.showing("IP not found"));
    assert!(!live.showing("Change state"));
}

#[test]
fn corporate_detail_valid_then_hidden_after_company_switch() {
    assert_eq!(board_kind("corporate"), Some("corporate"));
    assert_eq!(kind_title("corporate"), "Corporate");
    assert_eq!(
        record_list_href("acme", "corporate").as_deref(),
        Some("/holdings/acme/services/legal/corporate")
    );
    let hidden = r#"{"error":{"code":"LEGAL_NOT_FOUND","message":"Legal record is unavailable in your current scope."}}"#;
    let turn = Turn::new(vec![
        (200, det("corporate", "corp1", "active")),
        (200, det("corporate", "corp1", "active")),
        (404, hidden.to_owned()),
        (404, hidden.to_owned()),
    ]);
    let port = HttpLegalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            (
                "x-erpx-context-company".to_owned(),
                "stale".to_owned(),
            ),
        ],
        turn.clone(),
    )
    .with_context(ctx())
    .with_context_user("u1");
    let detail = run(port.get_kind("corporate", "corp1"))
        .expect("corporate read")
        .expect("some corporate detail");
    assert_eq!(detail.record.kind, "corporate");
    assert_eq!(detail.record.id, "corp1");
    assert_eq!(detail.record.title, "Title corp1");
    assert_eq!(
        (detail.doc_count, detail.event_count, detail.comment_count),
        (1, 2, 3)
    );
    let rows = record_rows(&RecordPage {
        items: vec![detail.record.clone()],
        total: 1,
        page: 1,
        has_more: false,
    });
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Title corp1");
    assert_eq!(rows[0].sub, "active · high");
    assert_eq!(rows[0].amount, "2026-01-31");
    let facts = run(port.facts_kind("corporate", "corp1"))
        .expect("corporate facts")
        .expect("some corporate facts");
    assert_eq!(
        facts,
        RecordFacts {
            id: "corp1".to_owned(),
            version: 2,
            state: "active".to_owned(),
            can_edit: true,
            can_hold: true,
        }
    );
    let wrong_kind = http(Rec::new(200, &det("contract", "corp1", "active")));
    assert_eq!(
        run(wrong_kind.get_kind("corporate", "corp1")).expect("wrong-kind read"),
        None
    );
    let stale_id = http(Rec::new(200, &det("corporate", "corp9", "active")));
    assert_eq!(
        run(stale_id.get_kind("corporate", "corp1")).expect_err("stale id must fail"),
        LegalError::Unavailable("record id mismatch in Legal response".to_owned())
    );
    let port = port
        .with_context(
            Context::new("co2", "asg2", 11, 5, None, Some("finance".to_owned()))
                .expect("second window context"),
        )
        .with_context_user("u2");
    assert_eq!(
        run(port.get_kind("corporate", "corp1")).expect("other-company read"),
        None
    );
    assert_eq!(
        run(port.facts_kind("corporate", "corp1")).expect("other-company facts"),
        None
    );
    let calls = turn.calls();
    assert_eq!(calls.len(), 4);
    for call in &calls {
        assert_eq!(call.1, api("/records/corp1"));
    }
    for call in &calls[..2] {
        assert_eq!(header(&call.2, "x-erpx-context-company"), Some("co1"));
        assert_eq!(header(&call.2, "x-erpx-context-user"), Some("u1"));
    }
    for call in &calls[2..] {
        assert_eq!(
            call.2
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-company"))
                .count(),
            1
        );
        assert_eq!(header(&call.2, "x-erpx-context-company"), Some("co2"));
        assert_eq!(header(&call.2, "x-erpx-context-user"), Some("u2"));
    }
}

#[test]
fn rule_detail_valid_then_hidden_after_company_switch() {
    assert_eq!(board_kind("rule"), Some("rule"));
    assert_eq!(kind_title("rule"), "Rules");
    assert_eq!(record_section("overview"), Some("overview"));
    let hidden = r#"{"error":{"code":"LEGAL_NOT_FOUND","message":"Legal record is unavailable in your current scope."}}"#;
    let turn = Turn::new(vec![
        (200, det("rule", "ru1", "active")),
        (200, det("rule", "ru1", "active")),
        (404, hidden.to_owned()),
        (404, hidden.to_owned()),
    ]);
    let port = HttpLegalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            (
                "x-erpx-context-company".to_owned(),
                "stale".to_owned(),
            ),
        ],
        turn.clone(),
    )
    .with_context(ctx())
    .with_context_user("u1");
    let detail = run(port.get_kind("rule", "ru1"))
        .expect("rule read")
        .expect("some rule detail");
    assert_eq!(detail.record.kind, "rule");
    assert_eq!(detail.record.id, "ru1");
    assert_eq!(detail.record.title, "Title ru1");
    assert_eq!(
        (detail.doc_count, detail.event_count, detail.comment_count),
        (1, 2, 3)
    );
    let rows = record_rows(&RecordPage {
        items: vec![detail.record.clone()],
        total: 1,
        page: 1,
        has_more: false,
    });
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Title ru1");
    assert_eq!(rows[0].sub, "active · high");
    assert_eq!(rows[0].amount, "2026-01-31");
    let facts = run(port.facts_kind("rule", "ru1"))
        .expect("rule facts")
        .expect("some rule facts");
    assert_eq!(
        facts,
        RecordFacts {
            id: "ru1".to_owned(),
            version: 2,
            state: "active".to_owned(),
            can_edit: true,
            can_hold: true,
        }
    );
    let wrong_kind = http(Rec::new(200, &det("contract", "ru1", "active")));
    assert_eq!(
        run(wrong_kind.get_kind("rule", "ru1")).expect("wrong-kind read"),
        None
    );
    let stale_id = http(Rec::new(200, &det("rule", "ru9", "active")));
    assert_eq!(
        run(stale_id.get_kind("rule", "ru1")).expect_err("stale id must fail"),
        LegalError::Unavailable("record id mismatch in Legal response".to_owned())
    );
    let port = port
        .with_context(
            Context::new("co2", "asg2", 11, 5, None, Some("finance".to_owned()))
                .expect("second window context"),
        )
        .with_context_user("u2");
    assert_eq!(
        run(port.get_kind("rule", "ru1")).expect("other-company read"),
        None
    );
    assert_eq!(
        run(port.facts_kind("rule", "ru1")).expect("other-company facts"),
        None
    );
    let calls = turn.calls();
    assert_eq!(calls.len(), 4);
    for call in &calls {
        assert_eq!(call.1, api("/records/ru1"));
    }
    for call in &calls[..2] {
        assert_eq!(header(&call.2, "x-erpx-context-company"), Some("co1"));
        assert_eq!(header(&call.2, "x-erpx-context-user"), Some("u1"));
    }
    for call in &calls[2..] {
        assert_eq!(
            call.2
                .iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-company"))
                .count(),
            1
        );
        assert_eq!(header(&call.2, "x-erpx-context-company"), Some("co2"));
        assert_eq!(header(&call.2, "x-erpx-context-user"), Some("u2"));
    }
}

#[test]
fn rule_board_list_valid_then_scoped_after_company_switch() {
    assert_eq!(board_kind("rule"), Some("rule"));
    assert_eq!(kind_title("rule"), "Rules");
    assert_eq!(
        record_list_href("acme", "rule").as_deref(),
        Some("/holdings/acme/services/legal/rule")
    );
    let turn = Turn::new(vec![
        (200, listb("rule", "ru1", "active", 1, 1)),
        (200, listb("rule", "ru2", "active", 1, 1)),
    ]);
    let port = HttpLegalPort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            (
                "x-erpx-context-company".to_owned(),
                "stale".to_owned(),
            ),
        ],
        turn.clone(),
    )
    .with_context(ctx())
    .with_context_user("u1");
    let page = run(port.list_kind("rule", 1)).expect("rule board page");
    assert_eq!(page.total, 1);
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].id, "ru1");
    assert_eq!(page.items[0].kind, "rule");
    let rows = record_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Title ru1");
    assert_eq!(rows[0].sub, "active · high");
    assert_eq!(rows[0].amount, "2026-01-31");
    let port = port
        .with_context(
            Context::new("co2", "asg2", 11, 5, None, Some("finance".to_owned()))
                .expect("second window context"),
        )
        .with_context_user("u2");
    let scoped = run(port.list_kind("rule", 1)).expect("scoped rule board page");
    assert_eq!(
        scoped
            .items
            .iter()
            .map(|record| record.id.as_str())
            .collect::<Vec<_>>(),
        vec!["ru2"]
    );
    assert!(scoped.items.iter().all(|record| record.id != "ru1"));
    let calls = turn.calls();
    assert_eq!(calls.len(), 2);
    for call in &calls {
        assert_eq!(call.0, "GET");
        assert_eq!(call.1, api("/records?kind=rule&page=1"));
    }
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-user"), Some("u1"));
    assert_eq!(
        calls[1]
            .2
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-company"))
            .count(),
        1
    );
    assert_eq!(header(&calls[1].2, "x-erpx-context-company"), Some("co2"));
    assert_eq!(
        header(&calls[1].2, "x-erpx-context-assignment"),
        Some("asg2")
    );
    assert_eq!(header(&calls[1].2, "x-erpx-context-user"), Some("u2"));
}
