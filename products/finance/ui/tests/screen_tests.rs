use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Context, Transport, TransportResponse};
use erpx_finance_product_ui::port::{
    FinanceError, FinancePort, Fut, HttpFinancePort, Invoice, InvoicePage, Journal, JournalPage,
};
use erpx_finance_product_ui::screens::{
    Pick, error_line, find_invoice, find_journal, invoice_rows, journal_rows, money, pick_invoice,
    pick_journal, retryable,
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
    assert_eq!(pick_invoice(&page, "inv2"), Pick::Show("inv2".to_owned()));
    assert_eq!(
        pick_invoice(&page, "gone"),
        Pick::Missing("gone".to_owned())
    );
    let found = run(mock.get_invoice("inv2")).expect("invoice read");
    assert_eq!(found.map(|inv| inv.number), Some("INV-2".to_owned()));
    let absent = run(mock.get_invoice("gone")).expect("missing read");
    assert_eq!(absent, None);
    assert!(find_invoice(&page, "inv1").is_some());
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
    assert_eq!(pick_journal(&page, "j1"), Pick::Show("j1".to_owned()));
    assert_eq!(pick_journal(&page, "nope"), Pick::Missing("nope".to_owned()));
    assert!(find_journal(&page, "j1").is_some());
    let found = run(mock.get_journal("j1")).expect("journal read");
    assert_eq!(found.map(|jou| jou.memo), Some("Opening".to_owned()));
}

#[test]
fn empty_pages_have_no_rows() {
    let invoices = InvoicePage {
        items: Vec::new(),
        next_cursor: None,
    };
    let journals = JournalPage {
        items: Vec::new(),
        next_cursor: None,
    };
    assert!(invoice_rows(&invoices).is_empty());
    assert!(journal_rows(&journals).is_empty());
    assert_eq!(pick_invoice(&invoices, "x"), Pick::Missing("x".to_owned()));
    assert_eq!(pick_journal(&journals, "x"), Pick::Missing("x".to_owned()));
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
        r#"{"data":{"items":[{"id":"inv1","number":"INV-1","status":"paid","total_minor":186400,"currency":"THB","party_id":"p1"}],"nextCursor":"cur2","previousCursor":null,"hasMore":true},"context":{}}"#,
    );
    let port = http(rec);
    let page = run(port.list_invoices(None)).expect("page");
    assert_eq!(page.next_cursor.as_deref(), Some("cur2"));
    assert_eq!(page.items.len(), 1);
    let inv = &page.items[0];
    assert_eq!(inv.id, "inv1");
    assert_eq!(inv.number, "INV-1");
    assert_eq!(inv.counterparty, "p1");
    assert_eq!(inv.total_minor, 186_400);
    assert_eq!(inv.currency, "THB");
    assert_eq!(inv.state, "paid");
}

#[test]
fn http_list_journals_parse_page() {
    let rec = Rec::new(
        200,
        r#"{"data":{"journals":[{"id":"j1","number":"JV-1","memo":"Opening","status":"posted","debit":5000,"currency":"THB"}],"nextCursor":"jc1"},"context":{}}"#,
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
fn http_get_invoice_parse_workspace() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"inv1","number":"INV-1","status":"paid","total_minor":186400,"currency":"THB","counterparty":"Acme"},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_invoice("inv1")).expect("invoice");
    let inv = got.expect("some invoice");
    assert_eq!(inv.counterparty, "Acme");
    assert_eq!(inv.total_minor, 186_400);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/invoices/inv1/workspace"
    );
}

#[test]
fn http_get_journal_parse_detail() {
    let rec = Rec::new(
        200,
        r#"{"data":{"id":"j1","number":"JV-1","memo":"Opening","status":"posted","debit":12345,"currency":"THB"},"context":{}}"#,
    );
    let port = http(rec.clone());
    let got = run(port.get_journal("j1")).expect("journal");
    let jou = got.expect("some journal");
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
    let err = run(port.get_journal("j1")).expect_err("must be unauthorized");
    assert_eq!(err, FinanceError::Unauthorized);
}

#[test]
fn http_not_found_detail_is_none() {
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Invoice not found"}}"#,
    ));
    assert_eq!(run(port.get_invoice("inv9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Journal not found"}}"#,
    ));
    assert_eq!(run(port.get_journal("j9")).expect("read"), None);
    let port = http(Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"gone"}}"#,
    ));
    let err = run(port.list_journals(None)).expect_err("list 404 must fail");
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
