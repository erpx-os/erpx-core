use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Context, Transport, TransportResponse};
use erpx_finance_product_ui::port::{
    Access, FinanceError, FinancePort, Fut, HttpFinancePort, Invoice, InvoicePage, Journal,
    JournalPage,
};
use erpx_finance_product_ui::screens::{
    error_line, invoice_rows, journal_rows, money, retryable,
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
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("patch is not used by reads".to_owned())
    }
}

#[derive(Clone)]
struct Seq {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
    replies: Arc<Mutex<std::collections::VecDeque<Result<(u16, String), String>>>>,
}

impl Seq {
    fn new(replies: Vec<(u16, &str)>) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            replies: Arc::new(Mutex::new(
                replies
                    .into_iter()
                    .map(|(status, body)| Ok((status, body.to_owned())))
                    .collect(),
            )),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for Seq {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        match self.replies.lock().expect("reply lock").pop_front() {
            Some(Ok((status, body))) => Ok(TransportResponse { status, body }),
            Some(Err(message)) => Err(message),
            None => Err("no queued reply".to_owned()),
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
    invoices: Vec<Invoice>,
    journals: Vec<Journal>,
    fail: Option<FinanceError>,
}

impl Mock {
    fn sample() -> Self {
        Self {
            invoices: vec![
                Invoice {
                    id: "inv1".to_owned(),
                    number: "INV-1".to_owned(),
                    counterparty: "Acme".to_owned(),
                    total_minor: 186_400,
                    currency: "THB".to_owned(),
                    state: "paid".to_owned(),
                },
                Invoice {
                    id: "inv2".to_owned(),
                    number: "INV-2".to_owned(),
                    counterparty: "Northstar".to_owned(),
                    total_minor: 5_000,
                    currency: "THB".to_owned(),
                    state: "draft".to_owned(),
                },
            ],
            journals: vec![Journal {
                id: "j1".to_owned(),
                number: "JV-1".to_owned(),
                memo: "Opening".to_owned(),
                total_minor: 12_345,
                currency: "THB".to_owned(),
                state: "posted".to_owned(),
            }],
            fail: None,
        }
    }
}

impl FinancePort for Mock {
    fn list_invoices<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, InvoicePage> {
        let page = InvoicePage {
            items: self.invoices.clone(),
            next_cursor: None,
            access: erpx_finance_product_ui::port::Access::none(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_invoice<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Invoice>> {
        let found = self.invoices.iter().find(|inv| inv.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_journals<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, JournalPage> {
        let page = JournalPage {
            items: self.journals.clone(),
            next_cursor: None,
            access: erpx_finance_product_ui::port::Access::none(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_journal<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Journal>> {
        let found = self.journals.iter().find(|jou| jou.id == id).cloned();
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
fn mock_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_invoices(None)).expect("invoice page");
    let rows = invoice_rows(&page);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].title, "INV-1");
    assert_eq!(rows[0].sub, "Acme · paid");
    assert_eq!(rows[0].amount, "1,864.00 THB");
    let found = run(mock.get_invoice("inv2")).expect("invoice read");
    assert_eq!(found.map(|inv| inv.number), Some("INV-2".to_owned()));
    let absent = run(mock.get_invoice("gone")).expect("missing read");
    assert_eq!(absent, None);
}

#[test]
fn mock_journal_list_then_record_selection() {
    let mock = Mock::sample();
    let page = run(mock.list_journals(None)).expect("journal page");
    let rows = journal_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "JV-1");
    assert_eq!(rows[0].sub, "Opening · posted");
    assert_eq!(rows[0].amount, "123.45 THB");
    let found = run(mock.get_journal("j1")).expect("journal read");
    assert_eq!(found.map(|jou| jou.memo), Some("Opening".to_owned()));
}

#[test]
fn empty_pages_have_no_rows() {
    let invoices = InvoicePage {
        items: Vec::new(),
        next_cursor: None,
        access: erpx_finance_product_ui::port::Access::none(),
    };
    let journals = JournalPage {
        items: Vec::new(),
        next_cursor: None,
        access: erpx_finance_product_ui::port::Access::none(),
    };
    assert!(invoice_rows(&invoices).is_empty());
    assert!(journal_rows(&journals).is_empty());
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
    assert!(error_line(&FinanceError::Unauthorized).contains("Sign-in required"));
    assert!(retryable(&FinanceError::Unauthorized));
    assert_eq!(
        error_line(&FinanceError::NotFound),
        "That record was not found."
    );
    assert!(!retryable(&FinanceError::NotFound));
    assert_eq!(
        error_line(&FinanceError::Unavailable("down".to_owned())),
        "down"
    );
    assert!(retryable(&FinanceError::Unavailable("down".to_owned())));
    assert!(!retryable(&FinanceError::Invalid("bad".to_owned())));
}

#[test]
fn mock_failure_surfaces_error() {
    let mut mock = Mock::sample();
    mock.fail = Some(FinanceError::Unavailable("down".to_owned()));
    let err = run(mock.list_invoices(None)).expect_err("page must fail");
    assert_eq!(err, FinanceError::Unavailable("down".to_owned()));
}

fn ctx() -> Context {
    Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context")
}

fn http(transport: Rec) -> HttpFinancePort<Rec> {
    HttpFinancePort::new(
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

fn http_seq(transport: Seq) -> HttpFinancePort<Seq> {
    HttpFinancePort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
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
fn http_list_invoices_request_shape() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[],"nextCursor":null,"previousCursor":null,"hasMore":false},"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_invoices(Some("cur/1"))).expect("page");
    assert!(page.items.is_empty());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/invoices?cursor=cur%2F1"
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
fn http_list_invoices_parse_page() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[{"id":"inv1","invoice_number":"INV-1","status":"paid","total_minor":186400,"currency":"THB","party_name":"Acme Co"}],"nextCursor":"cur2","previousCursor":null,"hasMore":true},"context":{}}"#,
    );
    let port = http(rec);
    let page = run(port.list_invoices(None)).expect("page");
    assert_eq!(page.next_cursor.as_deref(), Some("cur2"));
    assert_eq!(page.items.len(), 1);
    let inv = &page.items[0];
    assert_eq!(inv.id, "inv1");
    assert_eq!(inv.number, "INV-1");
    assert_eq!(inv.counterparty, "Acme Co");
    assert_eq!(inv.total_minor, 186_400);
    assert_eq!(inv.currency, "THB");
    assert_eq!(inv.state, "paid");
}

#[test]
fn http_list_journals_parse_page() {
    let rec = Rec::new(
        200,
        r#"{"data":{"journals":[{"id":"j1","journal_number":"JV-1","memo":"Opening","status":"posted","debit":5000,"currency":"THB"}],"nextCursor":"jc1"},"context":{}}"#,
    );
    let port = http(rec.clone());
    let page = run(port.list_journals(None)).expect("page");
    assert_eq!(page.next_cursor.as_deref(), Some("jc1"));
    assert_eq!(page.items.len(), 1);
    let jou = &page.items[0];
    assert_eq!(jou.number, "JV-1");
    assert_eq!(jou.memo, "Opening");
    assert_eq!(jou.total_minor, 5_000);
    assert_eq!(jou.state, "posted");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/journals"
    );
}

#[test]
fn http_get_invoice_found_by_id_workspace() {
    let rec = Rec::new(
        200,
        r#"{"data":{"invoice":{"id":"inv1","invoice_number":"INV-1","status":"paid","total_minor":186400,"currency":"THB","party_name":"Acme","version":2,"kind":"receivable","source_type":"standalone"}},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_invoice("inv1")).expect("invoice");
    let inv = got.expect("some invoice");
    assert_eq!(inv.number, "INV-1");
    assert_eq!(inv.counterparty, "Acme");
    assert_eq!(inv.total_minor, 186_400);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/invoices/inv1/workspace"
    );
}

#[test]
fn http_envelope_context_carries_field_access() {
    let rec = Rec::new(
        200,
        r#"{"data":{"items":[],"nextCursor":null,"previousCursor":null,"hasMore":false},"context":{"role":"viewer","permissions":["finance.read"]}}"#,
    );
    let port = http(rec);
    let fresh = run(HttpFinancePort::new(
        "http://127.0.0.1:4100",
        "acme",
        Vec::new(),
        Rec::new(200, "{}"),
    )
    .access())
    .expect("fresh access");
    assert_eq!(fresh, Access::none());
    let page = run(port.list_invoices(None)).expect("page");
    assert!(page.access.read);
    assert!(!page.access.can_write());
    assert_eq!(page.access.role.as_deref(), Some("viewer"));
    let seen = run(port.access()).expect("cached access");
    assert_eq!(seen, page.access);

    let rec = Rec::new(
        200,
        r#"{"data":{"journal":{"id":"j1","journal_number":"JV-1","memo":"Opening","status":"draft","currency":"THB","version":2,"chart_id":"c1","period_id":"p1","entry_date":"2026-01-15","source_type":"manual","is_opening":0,"fx_rate_micros":1000000},"lines":[{"account_id":"a1","debit_minor":100},{"account_id":"a2","debit_minor":0,"credit_minor":100}],"history":[]},"context":{"role":"accountant","permissions":["finance.read","finance.write"]}}"#,
    );
    let port = http(rec);
    let detail = run(port.get_journal_detail("j1"))
        .expect("journal")
        .expect("some journal");
    assert!(detail.access.can_write());
    assert!(!detail.access.can_approve());
    assert_eq!(detail.access.role.as_deref(), Some("accountant"));

    let rec = Rec::new(
        200,
        r#"{"data":{"invoice":{"id":"inv1","invoice_number":"INV-1","status":"draft","total_minor":500,"currency":"THB","party_name":"Acme","version":3,"kind":"receivable","source_type":"standalone"}},"context":{"permissions":["finance.read","finance.write","finance.approve"]}}"#,
    );
    let port = http(rec);
    let detail = run(port.get_invoice_detail("inv1"))
        .expect("invoice")
        .expect("some invoice");
    assert!(detail.access.can_approve());
}

#[test]
fn http_get_journal_parse_detail() {
    let rec = Rec::new(
        200,
        r#"{"data":{"journal":{"id":"j1","journal_number":"JV-1","memo":"Opening","status":"posted","currency":"THB"},"lines":[{"debit_minor":10000},{"debit_minor":2345}],"history":[]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_journal("j1")).expect("journal");
    let jou = got.expect("some journal");
    assert_eq!(jou.number, "JV-1");
    assert_eq!(jou.total_minor, 12_345);
    assert_eq!(jou.memo, "Opening");
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/journals/j1"
    );
}

#[test]
fn http_unauthorized_maps_to_error() {
    let port = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"}}"#,
    ));
    let err = run(port.list_invoices(None)).expect_err("must be unauthorized");
    assert_eq!(err, FinanceError::Unauthorized);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.get_journal("j1")).expect_err("must be forbidden");
    assert_eq!(err, FinanceError::Forbidden("No access".to_owned()));
}

#[test]
fn http_get_journal_not_found_code_is_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"JOURNAL_NOT_FOUND","message":"Journal not found."}}"#,
    ));
    assert_eq!(run(port.get_journal("j9")).expect("read"), None);
}

#[test]
fn http_get_journal_generic_404_is_error() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    let err = run(port.get_journal("j9")).expect_err("generic 404 must fail");
    assert_eq!(err, FinanceError::NotFound);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"gone"}}"#,
    ));
    let err = run(port.list_journals(None)).expect_err("list 404 must fail");
    assert_eq!(err, FinanceError::NotFound);
}

#[test]
fn http_get_invoice_not_found_code_is_none() {
    let rec = Rec::new(
        404,
        r#"{"error":{"code":"INVOICE_NOT_FOUND","message":"Invoice not found in this company."}}"#,
    );
    let port = http(rec.clone());
    assert_eq!(run(port.get_invoice("inv9")).expect("read"), None);
    assert_eq!(
        rec.calls()[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/invoices/inv9/workspace"
    );
}

#[test]
fn http_get_invoice_generic_404_is_error() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    ));
    let err = run(port.get_invoice("inv9")).expect_err("list 404 must fail");
    assert_eq!(err, FinanceError::NotFound);
}

#[test]
fn http_unavailable_on_transport_and_server_errors() {
    let port = http(Rec::down("connection refused"));
    let err = run(port.list_journals(None)).expect_err("must be unavailable");
    assert_eq!(
        err,
        FinanceError::Unavailable("connection refused".to_owned())
    );
    let port = http(Rec::new(
        503,
        r#"{"error":{"code":"FINANCE_READ_UNAVAILABLE","message":"The journal list is unavailable."}}"#,
    ));
    let err = run(port.list_journals(None)).expect_err("must be unavailable");
    assert_eq!(
        err,
        FinanceError::Unavailable("The journal list is unavailable.".to_owned())
    );
}

#[test]
fn http_validation_errors_stay_local() {
    let rec = Rec::new(200, "{}");
    let port = HttpFinancePort::new("http://127.0.0.1:4100", "", vec![], rec.clone());
    let err = run(port.list_invoices(None)).expect_err("empty slug must fail");
    assert_eq!(
        err,
        FinanceError::Invalid("holding slug is required".to_owned())
    );
    assert!(rec.calls().is_empty());
    let port = http(Rec::new(200, "{}"));
    let err = run(port.get_invoice("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        FinanceError::Invalid("invoice id is required".to_owned())
    );
    let err = run(port.get_journal("")).expect_err("empty id must fail");
    assert_eq!(
        err,
        FinanceError::Invalid("journal id is required".to_owned())
    );
}

#[test]
fn http_list_invoices_malformed_bodies_fail_unavailable() {
    let valid_row = r#"{"id":"inv1","invoice_number":"INV-1","party_name":"Acme","total_minor":100,"currency":"THB","status":"paid"}"#;
    let bodies = [
        r#"{"data":{"nextCursor":null},"context":{}}"#.to_owned(),
        r#"{"data":{"items":{},"nextCursor":null},"context":{}}"#.to_owned(),
        format!(
            r#"{{"data":{{"items":[{{"id":"inv1","party_name":"Acme","total_minor":100,"currency":"THB","status":"paid"}}],"nextCursor":null}},"context":{{}}}}"#
        ),
        format!(
            r#"{{"data":{{"items":[{{"id":"inv1","invoice_number":"INV-1","party_name":"Acme","total_minor":"100","currency":"THB","status":"paid"}}],"nextCursor":null}},"context":{{}}}}"#
        ),
        format!(
            r#"{{"data":{{"items":[{{"id":"inv1","invoice_number":"INV-1","party_id":"p1","total_minor":100,"currency":"THB","status":"paid"}}],"nextCursor":null}},"context":{{}}}}"#
        ),
        format!(r#"{{"data":{{"items":[{valid_row}]}},"context":{{}}}}"#),
        format!(r#"{{"data":{{"items":[{valid_row}],"nextCursor":7}},"context":{{}}}}"#),
    ];
    for body in bodies {
        let port = http(Rec::new(200, &body));
        let err = run(port.list_invoices(None)).expect_err("malformed 200 must fail");
        assert!(
            matches!(err, FinanceError::Unavailable(_)),
            "expected unavailable, got {err:?} for {body}"
        );
    }
}

#[test]
fn http_list_journals_malformed_bodies_fail_unavailable() {
    let valid_row = r#"{"id":"j1","journal_number":"JV-1","memo":"Opening","status":"posted","debit":5000,"currency":"THB"}"#;
    let bodies = [
        r#"{"data":{"nextCursor":null},"context":{}}"#.to_owned(),
        r#"{"data":{"journals":{},"nextCursor":null},"context":{}}"#.to_owned(),
        format!(
            r#"{{"data":{{"journals":[{{"id":"j1","number":"JV-1","memo":"Opening","status":"posted","debit":5000,"currency":"THB"}}],"nextCursor":null}},"context":{{}}}}"#
        ),
        format!(
            r#"{{"data":{{"journals":[{{"id":"j1","journal_number":"JV-1","memo":"Opening","status":"posted","debit":"5000","currency":"THB"}}],"nextCursor":null}},"context":{{}}}}"#
        ),
        format!(
            r#"{{"data":{{"journals":[{{"id":"j1","journal_number":"JV-1","status":"posted","debit":5000,"currency":"THB"}}],"nextCursor":null}},"context":{{}}}}"#
        ),
        format!(r#"{{"data":{{"journals":[{valid_row}]}},"context":{{}}}}"#),
        format!(r#"{{"data":{{"journals":[{valid_row}],"nextCursor":true}},"context":{{}}}}"#),
    ];
    for body in bodies {
        let port = http(Rec::new(200, &body));
        let err = run(port.list_journals(None)).expect_err("malformed 200 must fail");
        assert!(
            matches!(err, FinanceError::Unavailable(_)),
            "expected unavailable, got {err:?} for {body}"
        );
    }
}

#[test]
fn http_get_invoice_detail_by_id_workspace() {
    let seq = Seq::new(vec![(
        200,
        r#"{"data":{"invoice":{"id":"inv1","invoice_number":"INV-1","status":"paid","total_minor":186400,"currency":"THB","party_name":"Acme","version":2,"kind":"receivable","source_type":"standalone"}},"context":{}}"#,
    )]);
    let port = http_seq(seq.clone());
    let detail = run(port.get_invoice_detail("inv1"))
        .expect("detail")
        .expect("some invoice");
    assert_eq!(detail.invoice.id, "inv1");
    assert_eq!(detail.invoice.number, "INV-1");
    assert_eq!(detail.version, 2);
    assert_eq!(detail.kind, "receivable");
    assert_eq!(detail.source_type, "standalone");
    let calls = seq.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/invoices/inv1/workspace"
    );
}

#[test]
fn http_get_invoice_detail_not_found_code_is_none() {
    let seq = Seq::new(vec![(
        404,
        r#"{"error":{"code":"INVOICE_NOT_FOUND","message":"Invoice not found in this company."}}"#,
    )]);
    let port = http_seq(seq.clone());
    assert_eq!(run(port.get_invoice_detail("inv9")).expect("read"), None);
    assert_eq!(seq.calls().len(), 1);
}

#[test]
fn http_get_invoice_detail_id_mismatch_fails_unavailable() {
    let seq = Seq::new(vec![(
        200,
        r#"{"data":{"invoice":{"id":"other","invoice_number":"INV-1","status":"paid","total_minor":186400,"currency":"THB","party_name":"Acme","version":2,"kind":"receivable","source_type":"standalone"}},"context":{}}"#,
    )]);
    let port = http_seq(seq.clone());
    let err = run(port.get_invoice_detail("inv1")).expect_err("mismatch must fail");
    assert_eq!(
        err,
        FinanceError::Unavailable("malformed invoice row".to_owned())
    );
    assert_eq!(seq.calls().len(), 1);
}

#[test]
fn http_get_invoice_denied_and_transport_fail() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.get_invoice("inv1")).expect_err("denied must fail");
    assert_eq!(err, FinanceError::Forbidden("No access".to_owned()));
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_invoice("inv1")).expect_err("transport must fail");
    assert_eq!(
        err,
        FinanceError::Unavailable("connection refused".to_owned())
    );
}

#[test]
fn http_get_journal_malformed_bodies_fail_unavailable() {
    let valid_journal = r#"{"id":"j1","journal_number":"JV-1","memo":"Opening","status":"posted","currency":"THB"}"#;
    let bodies = [
        r#"{"data":{"lines":[],"history":[]},"context":{}}"#.to_owned(),
        format!(
            r#"{{"data":{{"journal":{{"id":"j1","journal_number":"JV-1","status":"posted","currency":"THB"}},"lines":[{{"debit_minor":5}}],"history":[]}},"context":{{}}}}"#
        ),
        format!(
            r#"{{"data":{{"journal":{valid_journal},"history":[]}},"context":{{}}}}"#
        ),
        format!(
            r#"{{"data":{{"journal":{valid_journal},"lines":[{{"debit_minor":"5"}}],"history":[]}},"context":{{}}}}"#
        ),
        format!(
            r#"{{"data":{{"journal":{{"id":"other","journal_number":"JV-1","memo":"Opening","status":"posted","currency":"THB"}},"lines":[{{"debit_minor":5}}],"history":[]}},"context":{{}}}}"#
        ),
    ];
    for body in bodies {
        let port = http(Rec::new(200, &body));
        let err = run(port.get_journal("j1")).expect_err("malformed 200 must fail");
        assert!(
            matches!(err, FinanceError::Unavailable(_)),
            "expected unavailable, got {err:?} for {body}"
        );
    }
}

#[test]
fn http_list_journals_denied_and_journal_transport_fail() {
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.list_journals(None)).expect_err("denied must fail");
    assert_eq!(err, FinanceError::Forbidden("No access".to_owned()));
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_journal("j1")).expect_err("transport must fail");
    assert_eq!(
        err,
        FinanceError::Unavailable("connection refused".to_owned())
    );
}

#[test]
fn http_get_bank_match_by_id() {
    let rec = Rec::new(
        200,
        r#"{"data":{"selectedTransaction":{"id":"bt1","external_id":"EXT-9","description":"Refund","transaction_date":"2026-01-15","amount_minor":-5000,"currency":"THB","match_status":"unmatched","matched_type":null,"matched_id":null,"version":2,"bank_account":"bank-1","statement_number":"S-1"},"payments":[{"id":"pay1","payment_number":"P-1","kind":"receipt","status":"settled","payment_date":"2026-01-14","amount_minor":5000,"withheld_minor":0,"currency":"THB","bank_account":"bank-1"}]},"context":{}}"#,
    );
    let port = http(rec.clone());
    let found = run(port.get_bank_match("bt1")).expect("match");
    assert_eq!(found.selected.id, "bt1");
    assert_eq!(found.selected.version, 2);
    assert_eq!(found.payments.len(), 1);
    assert_eq!(found.payments[0].id, "pay1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/bank?match=bt1"
    );
}

#[test]
fn http_get_bank_match_not_found_and_denied_fail() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"BANK_TRANSACTION_NOT_FOUND","message":"Bank movement not found in this Company."}}"#,
    ));
    let err = run(port.get_bank_match("bt9")).expect_err("missing must fail");
    assert_eq!(err, FinanceError::NotFound);
    let port = http(Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    ));
    let err = run(port.get_bank_match("bt1")).expect_err("denied must fail");
    assert_eq!(err, FinanceError::Forbidden("No access".to_owned()));
    let port = http(Rec::down("connection refused"));
    let err = run(port.get_bank_match("bt1")).expect_err("transport must fail");
    assert_eq!(
        err,
        FinanceError::Unavailable("connection refused".to_owned())
    );
}

#[derive(Clone)]
struct PostRec {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
    status: u16,
    body: String,
}

impl PostRec {
    fn new(status: u16, body: &str) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            status,
            body: body.to_owned(),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for PostRec {
    fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
        self.log.lock().expect("log lock").push((
            "GET".to_owned(),
            url.to_owned(),
            headers.to_vec(),
        ));
        Ok(TransportResponse {
            status: self.status,
            body: self.body.clone(),
        })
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
        Ok(TransportResponse {
            status: self.status,
            body: self.body.clone(),
        })
    }

    fn patch(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("patch is not used by refunds".to_owned())
    }
}

fn refund_body(id: &str) -> String {
    format!(
        r#"{{"id":"{id}","direction":"outgoing","currency":"THB","amount_minor":12500,"outstanding_minor":12500,"status":"pending","version":2,"return_number":"RET-1","party_name":"Acme","beneficiary_name":null,"beneficiary_account":null}}"#
    )
}

#[test]
fn http_list_refunds_request_shape_and_parse() {
    let body = format!(
        r#"{{"data":[{},{}],"context":{{"role":"viewer","permissions":["finance.read"]}}}}"#,
        refund_body("rf1"),
        refund_body("rf2")
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let page = run(port.list_refunds()).expect("refund page");
    assert_eq!(page.items.len(), 2);
    assert_eq!(page.items[0].number, "RET-1");
    assert_eq!(page.items[0].amount_minor, 12_500);
    assert!(page.access.read && !page.access.can_write());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/refunds"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_get_refund_detail_workspace_and_missing() {
    let body = format!(
        r#"{{"data":{{"owner":{},"instructions":[],"accounts":[],"periods":[],"bank":[],"fxAccounts":[],"canApprove":true,"canPay":false,"canReviewException":true,"userId":"user-9"}},"context":{{"permissions":[]}}}}"#,
        refund_body("rf1")
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let detail = run(port.get_refund_detail("rf1"))
        .expect("refund")
        .expect("some refund");
    assert_eq!(detail.refund.id, "rf1");
    assert!(detail.can_approve && !detail.can_pay);
    assert!(detail.instructions.is_empty());
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/refunds/rf1"
    );
    let missing = http(Rec::new(
        404,
        r#"{"error":{"code":"REFUND_NOT_FOUND","message":"Refund obligation not found."}}"#,
    ));
    assert_eq!(run(missing.get_refund_detail("gone")).expect("missing"), None);
}

#[test]
fn http_approve_refund_posts_exact_shape() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"rf1","status":"approved","version":3},"context":{}}"#,
    );
    let port = HttpFinancePort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        rec.clone(),
    )
    .with_context(ctx());
    let key = erpx_finance_product_ui::port::approve_key("0123456789abcdef0123456789abcdef")
        .expect("key");
    let approved = run(port.approve_refund(
        "rf1",
        2,
        "Verified return",
        "Acme Co",
        "123-456",
        &key,
    ))
    .expect("approved");
    assert_eq!(approved.status, "approved");
    assert_eq!(approved.version, 3);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/refunds/rf1/approve"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    let sent: serde_json::Value =
        serde_json::from_str(calls[0].0.strip_prefix("POST ").expect("post body"))
            .expect("sent json");
    assert_eq!(sent["expectedVersion"], 2);
    assert_eq!(sent["beneficiaryName"], "Acme Co");
    assert_eq!(sent["beneficiaryAccount"], "123-456");
    assert_eq!(sent["reason"], "Verified return");
}

#[test]
fn http_approve_refund_denied_and_bad_key() {
    let rec = PostRec::new(
        403,
        r#"{"error":{"code":"INDEPENDENT_APPROVER_REQUIRED","message":"The refund requires independent review."}}"#,
    );
    let port = HttpFinancePort::new(
        "http://127.0.0.1:4100",
        "acme",
        Vec::new(),
        rec.clone(),
    )
    .with_context(ctx());
    let key = erpx_finance_product_ui::port::approve_key("0123456789abcdef0123456789abcdef")
        .expect("key");
    let err = run(port.approve_refund(
        "rf1",
        2,
        "Verified return",
        "Acme Co",
        "123-456",
        &key,
    ))
    .expect_err("denied must fail");
    assert_eq!(
        err,
        FinanceError::Forbidden("The refund requires independent review.".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let err = run(port.approve_refund("rf1", 2, "Verified return", "Acme Co", "123-456", "bad"))
        .expect_err("bad key must fail");
    assert!(matches!(err, FinanceError::Invalid(_)));
    assert_eq!(rec.calls().len(), 1);
}
