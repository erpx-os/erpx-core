use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Context, Transport, TransportResponse};
use erpx_finance_product_ui::port::{
    Access, ApprovedRefund, BankPage, BankTransaction, CreatedJournal, DecidedPayment,
    EditedJournal, FinanceError, FinancePort, Fut, HttpFinancePort, Invoice, InvoiceDetail,
    InvoicePage, Journal, JournalDetail, JournalDraftInput, JournalLine, JournalLineDraft,
    JournalPage, Payment, PaymentCandidate, PaymentDetail, PaymentPage, PeriodRef, PostedJournal,
    Reconciled, Refund, RefundDetail, RefundPage, ReversedJournal, Voided,
};
use erpx_finance_product_ui::screens::{
    approve_basis, approve_note, approve_notice, balance_line, bank_row, bank_rows, build_approve,
    build_journal_draft, build_pay_decision, build_post, build_reconcile, build_reverse, can_approve_payment,
    can_approve_refund, can_correct, can_post, can_reconcile, can_reconcile_txn, can_release_payment,
    can_reverse, can_void, candidate_block, candidate_signed_minor, confirm_approve,
    confirm_correction, confirm_create, confirm_pay_decision, confirm_post, confirm_reconcile,
    confirm_reverse, correct_note, correction_receipt_line, create_perm_note, created_notice,
    edit_basis,
    error_line, form_totals, invoice_rows, journal_rows, line_account_label, line_desc,
    merge_invoices, merge_journals, money, pay_approve_basis, pay_approve_note, pay_decision_notice,
    pay_release_basis, pay_release_note, payment_row, payment_rows, period_date_block, post_basis,
    post_note, post_notice, reconcile_notice, reconcile_perm_note, refund_row, refund_rows,
    retryable, reverse_basis, reverse_note, reverse_notice, review_line, txn_note, void_note,
    void_notice, LineForm,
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

fn payment_row_json(id: &str) -> String {
    format!(
        r#"{{"id":"{id}","payment_number":"PAY-1","kind":"payment","payment_date":"2026-01-15","currency":"THB","amount_minor":25000,"outstanding_minor":25000,"status":"draft","party_name":"Acme"}}"#
    )
}

fn payment_detail_json(id: &str, status: &str, version: i64) -> String {
    serde_json::json!({
        "data": {
            "payment": {
                "id": id,
                "company_id": "co1",
                "party_id": "party-1",
                "kind": "payment",
                "payment_number": "PAY-1",
                "payment_date": "2026-01-15",
                "currency": "THB",
                "amount_minor": 25000,
                "outstanding_minor": 25000,
                "withheld_minor": 0,
                "bank_account": "bank-1",
                "status": status,
                "journal_id": null,
                "version": version,
                "created_by": "creator",
                "approved_by": null,
                "released_by": null,
                "created_at": 1,
                "updated_at": 1,
                "party_code": "ACME",
                "party_name": "Acme",
                "settlement_invoice_id": "inv1"
            },
            "allocations": [{
                "id": "alloc-1",
                "invoice_id": "inv1",
                "amount_minor": 10000,
                "created_at": 7,
                "invoice_number": "INV-1",
                "status": "posted"
            }],
            "reversal": null,
            "periods": [],
            "invoices": [],
            "bankTransactions": [],
            "fxAccounts": [],
            "sourcePurchase": { "capability": "finance.banking" }
        },
        "context": {
            "userId": "user-9",
            "role": "accountant",
            "permissions": ["finance.read", "finance.write", "finance.approve", "finance.pay"]
        }
    })
    .to_string()
}

#[test]
fn http_list_payments_request_shape_and_parse() {
    let body = format!(
        r#"{{"data":[{},{}]}}"#,
        payment_row_json("pay1"),
        payment_row_json("pay2")
    );
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let page = run(port.list_payments()).expect("payment page");
    assert_eq!(page.items.len(), 2);
    assert_eq!(page.items[0].number, "PAY-1");
    assert_eq!(page.items[0].counterparty, "Acme");
    assert_eq!(page.items[0].amount_minor, 25_000);
    assert_eq!(page.items[0].status, "draft");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/payments"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let malformed = http(Rec::new(
        200,
        r#"{"data":[{"id":"pay1","payment_number":"PAY-1","kind":"payment","payment_date":"2026-01-15","currency":"THB","amount_minor":0,"outstanding_minor":0,"status":"draft","party_name":"Acme"}]}"#,
    ));
    let err = run(malformed.list_payments()).expect_err("malformed row must fail");
    assert!(matches!(err, FinanceError::Unavailable(_)));
}

#[test]
fn http_get_payment_detail_workspace_and_missing() {
    let rec = Rec::new(200, &payment_detail_json("pay1", "draft", 1));
    let port = http(rec.clone());
    let detail = run(port.get_payment_detail("pay1"))
        .expect("payment")
        .expect("some payment");
    assert_eq!(detail.payment.id, "pay1");
    assert_eq!(detail.payment.number, "PAY-1");
    assert_eq!(detail.version, 1);
    assert_eq!(detail.created_by, "creator");
    assert_eq!(detail.bank_account.as_deref(), Some("bank-1"));
    assert_eq!(detail.settlement_invoice_id.as_deref(), Some("inv1"));
    assert_eq!(detail.allocations.len(), 1);
    assert_eq!(detail.allocations[0].invoice_number, "INV-1");
    assert_eq!(detail.allocations[0].created_at, 7);
    assert_eq!(detail.current_user_id.as_deref(), Some("user-9"));
    assert!(detail.access.read && detail.access.can_approve() && detail.access.can_pay());
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/payments/pay1/workspace"
    );
    let missing = http(Rec::new(
        404,
        r#"{"error":{"code":"PAYMENT_NOT_FOUND","message":"Payment not found in this company."}}"#,
    ));
    assert_eq!(run(missing.get_payment_detail("gone")).expect("missing"), None);
    let wrong = http(Rec::new(200, &payment_detail_json("pay9", "draft", 1)));
    let err = run(wrong.get_payment_detail("pay1")).expect_err("mismatch must fail");
    assert!(matches!(err, FinanceError::Unavailable(_)));
}

#[test]
fn http_approve_payment_posts_exact_shape() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"pay1","status":"approved","version":2},"context":{}}"#,
    );
    let port = HttpFinancePort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        rec.clone(),
    )
    .with_context(ctx());
    let key = erpx_finance_product_ui::port::payment_decision_key(
        true,
        "0123456789abcdef0123456789abcdef",
    )
    .expect("key");
    let decided = run(port.approve_payment("pay1", 1, "Bank advice checked", &key)).expect("approved");
    assert_eq!(decided.status, "approved");
    assert_eq!(decided.version, 2);
    assert!(!decided.bank_evidence_required);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/payments/pay1/approve"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    let sent: serde_json::Value =
        serde_json::from_str(calls[0].0.strip_prefix("POST ").expect("post body"))
            .expect("sent json");
    assert_eq!(sent["expectedVersion"], 1);
    assert_eq!(sent["proof"], "Bank advice checked");
}

#[test]
fn http_release_payment_posts_exact_shape() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"pay1","status":"released","version":3,"bankEvidenceRequired":true},"context":{}}"#,
    );
    let port = HttpFinancePort::new(
        "http://127.0.0.1:4100",
        "acme",
        Vec::new(),
        rec.clone(),
    )
    .with_context(ctx());
    let key = erpx_finance_product_ui::port::payment_decision_key(
        false,
        "fedcba9876543210fedcba9876543210",
    )
    .expect("key");
    let decided = run(port.release_payment("pay1", 2, "Treasury released", &key)).expect("released");
    assert_eq!(decided.status, "released");
    assert_eq!(decided.version, 3);
    assert!(decided.bank_evidence_required);
    let calls = rec.calls();
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/payments/pay1/release"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
}

#[test]
fn http_payment_decision_denied_and_bad_inputs() {
    let rec = PostRec::new(
        403,
        r#"{"error":{"code":"SELF_REVIEW_FORBIDDEN","message":"A different person must approve the payment."}}"#,
    );
    let port = HttpFinancePort::new(
        "http://127.0.0.1:4100",
        "acme",
        Vec::new(),
        rec.clone(),
    )
    .with_context(ctx());
    let key = erpx_finance_product_ui::port::payment_decision_key(
        true,
        "0123456789abcdef0123456789abcdef",
    )
    .expect("key");
    let err = run(port.approve_payment("pay1", 1, "Evidence", &key)).expect_err("denied must fail");
    assert_eq!(
        err,
        FinanceError::Forbidden("A different person must approve the payment.".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let err = run(port.approve_payment("pay1", 1, "   ", &key)).expect_err("blank proof must fail");
    assert!(matches!(err, FinanceError::Invalid(_)));
    assert_eq!(rec.calls().len(), 1);
    let err = run(port.release_payment("pay1", 2, "Evidence", "bad")).expect_err("bad key must fail");
    assert!(matches!(err, FinanceError::Invalid(_)));
    assert_eq!(rec.calls().len(), 1);
    assert!(
        erpx_finance_product_ui::port::payment_decision_key(true, "short").is_none()
    );
}

fn http_post(transport: PostRec) -> HttpFinancePort<PostRec> {
    HttpFinancePort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        transport,
    )
    .with_context(ctx())
}

fn sent_json(call: &(String, String, Vec<(String, String)>)) -> serde_json::Value {
    serde_json::from_str(call.0.strip_prefix("POST ").expect("post body")).expect("sent json")
}

fn draft_input() -> JournalDraftInput {
    JournalDraftInput {
        chart_id: "chart-1".to_owned(),
        period_id: "period-1".to_owned(),
        entry_date: "2026-01-15".to_owned(),
        currency: "thb".to_owned(),
        fx_rate: None,
        memo: "Opening correction".to_owned(),
        lines: vec![
            JournalLineDraft {
                account_id: "acct-cash".to_owned(),
                description: "In".to_owned(),
                debit_minor: 10_000,
                credit_minor: 0,
            },
            JournalLineDraft {
                account_id: "acct-sales".to_owned(),
                description: String::new(),
                debit_minor: 0,
                credit_minor: 10_000,
            },
        ],
    }
}

fn access_all() -> Access {
    Access {
        read: true,
        write: true,
        approve: true,
        pay: true,
        role: Some("accountant".to_owned()),
    }
}

fn journal_lines() -> Vec<JournalLine> {
    vec![
        JournalLine {
            account_id: "acct-cash".to_owned(),
            account_code: "1000".to_owned(),
            account_name: "Cash".to_owned(),
            description: "In".to_owned(),
            debit_minor: 10_000,
            credit_minor: 0,
        },
        JournalLine {
            account_id: "acct-sales".to_owned(),
            account_code: "4000".to_owned(),
            account_name: "Sales".to_owned(),
            description: String::new(),
            debit_minor: 0,
            credit_minor: 10_000,
        },
    ]
}

fn journal_detail(state: &str) -> JournalDetail {
    JournalDetail {
        journal: Journal {
            id: "j1".to_owned(),
            number: "JV-1".to_owned(),
            memo: "Opening".to_owned(),
            total_minor: 10_000,
            currency: "THB".to_owned(),
            state: state.to_owned(),
        },
        lines: journal_lines(),
        debit_total: 10_000,
        credit_total: 10_000,
        version: Some(3),
        chart_id: Some("chart-1".to_owned()),
        period_id: Some("period-1".to_owned()),
        entry_date: Some("2026-01-15".to_owned()),
        source_type: Some("manual".to_owned()),
        source_id: None,
        is_opening: Some(false),
        fx_rate_micros: Some(1_000_000),
        access: access_all(),
    }
}

fn invoice_detail(state: &str) -> InvoiceDetail {
    InvoiceDetail {
        invoice: Invoice {
            id: "inv1".to_owned(),
            number: "INV-1".to_owned(),
            counterparty: "Acme".to_owned(),
            total_minor: 500,
            currency: "THB".to_owned(),
            state: state.to_owned(),
        },
        version: 3,
        kind: "receivable".to_owned(),
        source_type: "standalone".to_owned(),
        access: access_all(),
    }
}

#[test]
fn http_void_invoice_posts_exact_shape() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"inv1","status":"voided","version":4},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let key = erpx_finance_product_ui::port::command_key("inv1", 3);
    let voided = run(port.void_invoice("inv1", 3, &key)).expect("voided");
    assert_eq!(voided.status, "voided");
    assert_eq!(voided.version, 4);
    assert_eq!(
        void_notice(&voided),
        "Voided — server confirms voided (version 4)."
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/invoices/inv1/void"
    );
    assert_eq!(calls[0].0, r#"POST {"expectedVersion":3}"#);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), Some("bkk"));
}

#[test]
fn http_void_invoice_denied_and_rejections_stay_local() {
    let key = erpx_finance_product_ui::port::command_key("inv1", 3);
    let denied = PostRec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access."},"context":{}}"#,
    );
    let port = http_post(denied.clone());
    let err = run(port.void_invoice("inv1", 3, &key)).expect_err("denied must fail");
    assert_eq!(err, FinanceError::Forbidden("No access.".to_owned()));
    assert_eq!(denied.calls().len(), 1);
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"inv1","status":"voided","version":4},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let err = run(port.void_invoice("inv1", 0, &erpx_finance_product_ui::port::command_key("inv1", 0)))
        .expect_err("stale version must fail");
    assert!(matches!(err, FinanceError::Invalid(_)));
    let err = run(port.void_invoice("", 3, &key)).expect_err("empty id must fail");
    assert_eq!(err, FinanceError::Invalid("invoice id is required".to_owned()));
    let err = run(port.void_invoice("inv1", 3, "bad")).expect_err("bad key must fail");
    assert!(matches!(err, FinanceError::Invalid(_)));
    assert!(rec.calls().is_empty());
    let mismatch = http_post(PostRec::new(
        200,
        r#"{"data":{"id":"other","status":"voided","version":4},"context":{}}"#,
    ));
    let err = run(mismatch.void_invoice("inv1", 3, &key)).expect_err("mismatch must fail");
    assert_eq!(err, FinanceError::Unavailable("malformed void result".to_owned()));
}

#[test]
fn http_create_journal_posts_exact_shape() {
    let rec = PostRec::new(
        201,
        r#"{"data":{"id":"journal-1","number":"J-1","status":"draft","version":1,"debit":"100.00","credit":"100.00","fxRateMicros":1000000,"baseCurrency":"THB"},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let key = erpx_finance_product_ui::port::create_key("0123456789abcdef0123456789abcdef")
        .expect("key");
    let created = run(port.create_journal(&draft_input(), "THB", &key)).expect("created");
    assert_eq!(created.id, "journal-1");
    assert_eq!(created.status, "draft");
    assert_eq!(created.debit_minor, 10_000);
    assert_eq!(
        created_notice(&created, "THB"),
        "Journal J-1 created — server confirms status draft (version 1), total 100.00 THB · book currency THB."
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/journals"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert_eq!(header(&calls[0].2, "content-type"), Some("application/json"));
    let sent = sent_json(&calls[0]);
    assert_eq!(sent["chartId"], "chart-1");
    assert_eq!(sent["periodId"], "period-1");
    assert_eq!(sent["currency"], "THB");
    assert_eq!(sent["lines"][0]["accountId"], "acct-cash");
    assert_eq!(sent["lines"][0]["debit"], "100.00");
    assert_eq!(sent["lines"][0]["description"], "In");
    assert_eq!(sent["lines"][1]["credit"], "100.00");
    assert!(sent["lines"][1].get("description").is_none());
    assert!(sent.get("fxRate").is_none());
}

#[test]
fn http_create_journal_rejections_stay_local_and_denied() {
    let key = erpx_finance_product_ui::port::create_key("0123456789abcdef0123456789abcdef")
        .expect("key");
    let rec = PostRec::new(
        201,
        r#"{"data":{"id":"journal-1","number":"J-1","status":"draft","version":1,"debit":"100.00","credit":"100.00","baseCurrency":"THB"},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let mut open = draft_input();
    open.lines[1].credit_minor = 1;
    let err = run(port.create_journal(&open, "THB", &key)).expect_err("unbalanced must fail");
    assert!(matches!(err, FinanceError::Invalid(_)));
    let err = run(port.create_journal(&draft_input(), "THB", "bad")).expect_err("bad key must fail");
    assert!(matches!(err, FinanceError::Invalid(_)));
    assert!(rec.calls().is_empty());
    let denied = http_post(PostRec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access."},"context":{}}"#,
    ));
    let err = run(denied.create_journal(&draft_input(), "THB", &key)).expect_err("denied must fail");
    assert_eq!(err, FinanceError::Forbidden("No access.".to_owned()));
    let split = http_post(PostRec::new(
        201,
        r#"{"data":{"id":"journal-1","number":"J-1","status":"draft","version":1,"debit":"100.00","credit":"99.99","baseCurrency":"THB"},"context":{}}"#,
    ));
    let err = run(split.create_journal(&draft_input(), "THB", &key)).expect_err("split must fail");
    assert_eq!(
        err,
        FinanceError::Unavailable("malformed created journal".to_owned())
    );
}

#[test]
fn http_edit_journal_posts_exact_shape() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"journal-1","status":"draft","version":4},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let key = erpx_finance_product_ui::port::edit_key("0123456789abcdef0123456789abcdef")
        .expect("key");
    let edited = run(port.edit_journal(
        "journal-1",
        &draft_input(),
        3,
        "  Correct a typo in the memo  ",
        &key,
    ))
    .expect("edited");
    assert_eq!(edited.version, 4);
    assert_eq!(
        correction_receipt_line(&edited, "J-1", &draft_input()),
        "Journal J-1 corrected — server confirms status draft (version 4), total 100.00 thb."
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/journals/journal-1/edit"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    let sent = sent_json(&calls[0]);
    assert_eq!(sent["expectedVersion"], 3);
    assert_eq!(sent["reason"], "Correct a typo in the memo");
    assert_eq!(sent["chartId"], "chart-1");
    assert_eq!(sent["currency"], "THB");
    assert_eq!(sent["lines"][0]["debit"], "100.00");
    assert!(sent.get("fxRate").is_none());
}

#[test]
fn http_edit_journal_rejections_stay_local_and_denied() {
    let key = erpx_finance_product_ui::port::edit_key("0123456789abcdef0123456789abcdef")
        .expect("key");
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"journal-1","status":"draft","version":4},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let err = run(port.edit_journal("journal-1", &draft_input(), 3, "short", &key))
        .expect_err("short reason must fail");
    assert!(matches!(err, FinanceError::Invalid(_)));
    let err = run(port.edit_journal("  ", &draft_input(), 3, "Correct a typo in the memo", &key))
        .expect_err("empty id must fail");
    assert_eq!(err, FinanceError::Invalid("journal id is required".to_owned()));
    let err = run(port.edit_journal(
        "journal-1",
        &draft_input(),
        3,
        "Correct a typo in the memo",
        "bad",
    ))
    .expect_err("bad key must fail");
    assert!(matches!(err, FinanceError::Invalid(_)));
    assert!(rec.calls().is_empty());
    let denied = http_post(PostRec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access."},"context":{}}"#,
    ));
    let err = run(denied.edit_journal(
        "journal-1",
        &draft_input(),
        3,
        "Correct a typo in the memo",
        &key,
    ))
    .expect_err("denied must fail");
    assert_eq!(err, FinanceError::Forbidden("No access.".to_owned()));
    let mismatch = http_post(PostRec::new(
        200,
        r#"{"data":{"id":"journal-1","status":"draft","version":3},"context":{}}"#,
    ));
    let err = run(mismatch.edit_journal(
        "journal-1",
        &draft_input(),
        3,
        "Correct a typo in the memo",
        &key,
    ))
    .expect_err("stale reply must fail");
    assert_eq!(
        err,
        FinanceError::Unavailable("malformed edited journal".to_owned())
    );
}

#[test]
fn http_reverse_journal_posts_exact_shape() {
    let key = erpx_finance_product_ui::port::reverse_key("0123456789abcdef0123456789abcdef")
        .expect("key");
    let body = format!(
        r#"{{"data":{{"reversalJournalId":"reversal-{key}","reversedJournalId":"j1"}},"context":{{}}}}"#
    );
    let rec = PostRec::new(201, &body);
    let port = http_post(rec.clone());
    let reversed = run(port.reverse_journal("j1", "period-2", "2026-02-01", "Correction posted", &key))
        .expect("reversed");
    assert_eq!(reversed.reversed_journal_id, "j1");
    assert_eq!(reversed.reversal_journal_id, format!("reversal-{key}"));
    assert_eq!(
        reverse_notice(&reversed, "JV-1", 10_000, "THB"),
        format!(
            "Journal JV-1 reversed — server confirms reversal journal reversal-{key} for the original journal, total 100.00 THB."
        )
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/journals/j1/reverse"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    let sent = sent_json(&calls[0]);
    assert_eq!(
        sent,
        serde_json::json!({"periodId": "period-2", "entryDate": "2026-02-01", "memo": "Correction posted"})
    );
}

#[test]
fn http_reverse_journal_rejections_stay_local_and_denied() {
    let key = erpx_finance_product_ui::port::reverse_key("0123456789abcdef0123456789abcdef")
        .expect("key");
    let rec = PostRec::new(201, "{}");
    let port = http_post(rec.clone());
    let err = run(port.reverse_journal("j1", "period-2", "2026-13-01", "", &key))
        .expect_err("bad date must fail");
    assert!(matches!(err, FinanceError::Invalid(_)));
    let err = run(port.reverse_journal("j1", "  ", "2026-02-01", "", &key))
        .expect_err("blank period must fail");
    assert!(matches!(err, FinanceError::Invalid(_)));
    let err = run(port.reverse_journal("j1", "period-2", "2026-02-01", "", "bad"))
        .expect_err("bad key must fail");
    assert!(matches!(err, FinanceError::Invalid(_)));
    assert!(rec.calls().is_empty());
    let denied = http_post(PostRec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access."},"context":{}}"#,
    ));
    let err = run(denied.reverse_journal("j1", "period-2", "2026-02-01", "", &key))
        .expect_err("denied must fail");
    assert_eq!(err, FinanceError::Forbidden("No access.".to_owned()));
    let foreign = http_post(PostRec::new(
        201,
        r#"{"data":{"reversalJournalId":"reversal-other","reversedJournalId":"j1"},"context":{}}"#,
    ));
    let err = run(foreign.reverse_journal("j1", "period-2", "2026-02-01", "", &key))
        .expect_err("foreign reversal must fail");
    assert_eq!(
        err,
        FinanceError::Unavailable("malformed reversed journal".to_owned())
    );
}

#[test]
fn http_post_journal_posts_exact_shape() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"j1","status":"posted","version":4},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let key = erpx_finance_product_ui::port::post_command_key("j1", 3);
    let posted = run(port.post_journal("j1", 3, &key)).expect("posted");
    assert_eq!(posted.status, "posted");
    assert_eq!(posted.version, 4);
    assert_eq!(
        post_notice(&posted, "JV-1", 10_000, "THB"),
        "Journal JV-1 posted — server confirms status posted (version 4), total 100.00 THB."
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/journals/j1/post"
    );
    assert_eq!(calls[0].0, r#"POST {"expectedVersion":3}"#);
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
}

#[test]
fn http_post_journal_denied_expired_and_rejections() {
    let key = erpx_finance_product_ui::port::post_command_key("j1", 3);
    let denied = http_post(PostRec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access."},"context":{}}"#,
    ));
    let err = run(denied.post_journal("j1", 3, &key)).expect_err("denied must fail");
    assert_eq!(err, FinanceError::Forbidden("No access.".to_owned()));
    let expired = http_post(PostRec::new(
        401,
        r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in"},"context":{}}"#,
    ));
    let err = run(expired.post_journal("j1", 3, &key)).expect_err("expired must fail");
    assert_eq!(err, FinanceError::Unauthorized);
    let rec = PostRec::new(200, "{}");
    let port = http_post(rec.clone());
    let err = run(port.post_journal("j1", 0, &erpx_finance_product_ui::port::post_command_key("j1", 0)))
        .expect_err("stale version must fail");
    assert!(matches!(err, FinanceError::Invalid(_)));
    let err = run(port.post_journal("j1", 3, "bad")).expect_err("bad key must fail");
    assert!(matches!(err, FinanceError::Invalid(_)));
    assert!(rec.calls().is_empty());
    let mismatch = http_post(PostRec::new(
        200,
        r#"{"data":{"id":"j1","status":"draft","version":4},"context":{}}"#,
    ));
    let err = run(mismatch.post_journal("j1", 3, &key)).expect_err("mismatch must fail");
    assert_eq!(
        err,
        FinanceError::Unavailable("malformed posted journal".to_owned())
    );
}

#[test]
fn http_reconcile_bank_posts_exact_shape() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"bt1","status":"matched","version":3,"matchedType":"payment","matchedId":"pay1"},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let key = erpx_finance_product_ui::port::reconcile_key("0123456789abcdef0123456789abcdef")
        .expect("key");
    let done = run(port.reconcile_bank("bt1", 2, " pay1 ", " Statement S-1 checked ", &key))
        .expect("reconciled");
    assert_eq!(done.status, "matched");
    assert_eq!(done.matched_id, "pay1");
    assert_eq!(
        reconcile_notice(&done),
        "Bank row matched — server confirms status matched (version 3), matched payment pay1."
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/bank/transactions/bt1/reconcile"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert_eq!(
        sent_json(&calls[0]),
        serde_json::json!({"expectedVersion": 2, "matchedType": "payment", "matchedId": "pay1", "proof": "Statement S-1 checked"})
    );
}

#[test]
fn http_reconcile_bank_denied_and_rejections_stay_local() {
    let key = erpx_finance_product_ui::port::reconcile_key("0123456789abcdef0123456789abcdef")
        .expect("key");
    let denied = http_post(PostRec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access."},"context":{}}"#,
    ));
    let err = run(denied.reconcile_bank("bt1", 2, "pay1", "evidence", &key))
        .expect_err("denied must fail");
    assert_eq!(err, FinanceError::Forbidden("No access.".to_owned()));
    let rec = PostRec::new(200, "{}");
    let port = http_post(rec.clone());
    let err = run(port.reconcile_bank("bt1", 0, "pay1", "evidence", &key))
        .expect_err("stale version must fail");
    assert!(matches!(err, FinanceError::Invalid(_)));
    let err = run(port.reconcile_bank("bt1", 2, "  ", "evidence", &key))
        .expect_err("blank payment must fail");
    assert!(matches!(err, FinanceError::Invalid(_)));
    let err = run(port.reconcile_bank("bt1", 2, "pay1", "  ", &key))
        .expect_err("blank proof must fail");
    assert!(matches!(err, FinanceError::Invalid(_)));
    let err = run(port.reconcile_bank("bt1", 2, "pay1", "evidence", "bad"))
        .expect_err("bad key must fail");
    assert!(matches!(err, FinanceError::Invalid(_)));
    assert!(rec.calls().is_empty());
    let mismatch = http_post(PostRec::new(
        200,
        r#"{"data":{"id":"bt1","status":"matched","version":3,"matchedType":"payment","matchedId":"pay2"},"context":{}}"#,
    ));
    let err = run(mismatch.reconcile_bank("bt1", 2, "pay1", "evidence", &key))
        .expect_err("mismatch must fail");
    assert_eq!(
        err,
        FinanceError::Unavailable("malformed reconciled result".to_owned())
    );
}

#[test]
fn http_refund_and_payment_decision_mismatches_fail_unavailable() {
    let refund_key = erpx_finance_product_ui::port::approve_key("0123456789abcdef0123456789abcdef")
        .expect("key");
    let refund_port = http_post(PostRec::new(
        200,
        r#"{"data":{"id":"rf1","status":"approved","version":9},"context":{}}"#,
    ));
    let err = run(refund_port.approve_refund("rf1", 2, "Verified return", "Acme Co", "123-456", &refund_key))
        .expect_err("version mismatch must fail");
    assert_eq!(
        err,
        FinanceError::Unavailable("malformed approved refund".to_owned())
    );
    let pay_key = erpx_finance_product_ui::port::payment_decision_key(true, "0123456789abcdef0123456789abcdef")
        .expect("key");
    let pay_port = http_post(PostRec::new(
        200,
        r#"{"data":{"id":"pay1","status":"released","version":2,"bankEvidenceRequired":true},"context":{}}"#,
    ));
    let err = run(pay_port.approve_payment("pay1", 1, "Evidence", &pay_key))
        .expect_err("status mismatch must fail");
    assert_eq!(
        err,
        FinanceError::Unavailable("malformed payment decision".to_owned())
    );
    let rel_key = erpx_finance_product_ui::port::payment_decision_key(false, "fedcba9876543210fedcba9876543210")
        .expect("key");
    let rel_port = http_post(PostRec::new(
        200,
        r#"{"data":{"id":"pay1","status":"released","version":3,"bankEvidenceRequired":false},"context":{}}"#,
    ));
    let err = run(rel_port.release_payment("pay1", 2, "Evidence", &rel_key))
        .expect_err("missing bank evidence flag must fail");
    assert_eq!(
        err,
        FinanceError::Unavailable("malformed payment decision".to_owned())
    );
}

#[test]
fn mock_default_writes_are_unavailable() {
    let mock = Mock::sample();
    let input = draft_input();
    let results: Vec<FinanceError> = vec![
        run(mock.void_invoice("inv1", 1, "k")).expect_err("void default"),
        run(mock.create_journal(&input, "THB", "k")).expect_err("create default"),
        run(mock.edit_journal("j1", &input, 1, "reason", "k")).expect_err("edit default"),
        run(mock.reverse_journal("j1", "p1", "2026-01-15", "", "k")).expect_err("reverse default"),
        run(mock.post_journal("j1", 1, "k")).expect_err("post default"),
        run(mock.reconcile_bank("bt1", 1, "pay1", "proof", "k")).expect_err("reconcile default"),
        run(mock.approve_refund("rf1", 1, "reason", "Name", "acct", "k")).expect_err("refund default"),
        run(mock.approve_payment("pay1", 1, "proof", "k")).expect_err("approve default"),
        run(mock.release_payment("pay1", 1, "proof", "k")).expect_err("release default"),
    ];
    assert_eq!(results.len(), 9);
    assert!(results.iter().all(|err| matches!(err, FinanceError::Unavailable(_))));
}

#[test]
fn void_gating_notes_and_notice() {
    let mut detail = invoice_detail("draft");
    assert!(can_void(&detail));
    assert_eq!(void_note(&detail), None);
    detail.access = Access::none();
    assert!(!can_void(&detail));
    assert_eq!(
        void_note(&detail).as_deref(),
        Some("Your role can view this invoice but cannot void it. Voiding needs the finance.write permission.")
    );
    let mut detail = invoice_detail("draft");
    detail.kind = "payable".to_owned();
    assert!(!can_void(&detail));
    assert_eq!(
        void_note(&detail).as_deref(),
        Some("Only standalone draft sales invoices can be voided here.")
    );
    let detail = invoice_detail("voided");
    assert_eq!(void_note(&detail).as_deref(), Some("This invoice was voided."));
    let detail = invoice_detail("paid");
    assert_eq!(void_note(&detail), None);
    assert_eq!(
        void_notice(&Voided {
            id: "inv1".to_owned(),
            status: "voided".to_owned(),
            version: 4,
        }),
        "Voided — server confirms voided (version 4)."
    );
}

fn line_form(account_id: &str, debit: &str, credit: &str) -> LineForm {
    LineForm {
        account_id: account_id.to_owned(),
        description: String::new(),
        debit: debit.to_owned(),
        credit: credit.to_owned(),
    }
}

fn create_lines() -> Vec<LineForm> {
    vec![
        LineForm {
            account_id: "acct-cash".to_owned(),
            description: "In".to_owned(),
            debit: "100.00".to_owned(),
            credit: String::new(),
        },
        line_form("acct-sales", "", "100.00"),
    ]
}

#[test]
fn build_journal_draft_success_and_form_gates() {
    assert_eq!(create_perm_note(&access_all()), None);
    assert_eq!(
        create_perm_note(&Access::none()).as_deref(),
        Some("Your role can view journals but cannot create them. Creating needs the finance.write permission.")
    );
    assert_eq!(form_totals(&create_lines()), Some((10_000, 10_000)));
    let bad = vec![line_form("a1", "1.234", "")];
    assert_eq!(form_totals(&bad), None);
    let input = build_journal_draft(
        " chart-1 ",
        " period-1 ",
        "2026-01-15",
        "thb",
        "",
        " Opening correction ",
        "THB",
        &create_lines(),
    )
    .expect("draft");
    assert_eq!(input.chart_id, "chart-1");
    assert_eq!(input.currency, "THB");
    assert_eq!(input.fx_rate, None);
    assert_eq!(input.memo, "Opening correction");
    assert_eq!(input.lines[0].debit_minor, 10_000);
    assert_eq!(input.lines[1].credit_minor, 10_000);
    let foreign = create_lines();
    let input = build_journal_draft(
        "chart-1",
        "period-1",
        "2026-01-15",
        "usd",
        " 31.2500 ",
        "Memo",
        "THB",
        &foreign,
    )
    .expect("foreign draft");
    assert_eq!(input.fx_rate.as_deref(), Some("31.2500"));
}

#[test]
fn build_journal_draft_rejects_each_bad_input() {
    let lines = create_lines();
    let cases: Vec<(String, String, String, String, String, String)> = vec![
        (" ".to_owned(), "period-1".to_owned(), "2026-01-15".to_owned(), "THB".to_owned(), String::new(), "Memo".to_owned()),
        ("chart-1".to_owned(), " ".to_owned(), "2026-01-15".to_owned(), "THB".to_owned(), String::new(), "Memo".to_owned()),
        ("chart-1".to_owned(), "period-1".to_owned(), "15/01/2026".to_owned(), "THB".to_owned(), String::new(), "Memo".to_owned()),
        ("chart-1".to_owned(), "period-1".to_owned(), "2026-01-15".to_owned(), "TH".to_owned(), String::new(), "Memo".to_owned()),
    ];
    for (chart, period, date, currency, fx, memo) in &cases {
        assert!(
            build_journal_draft(chart, period, date, currency, fx, memo, "THB", &lines).is_err(),
            "{chart} {period} {date} {currency}"
        );
    }
    let missing_fx = build_journal_draft(
        "chart-1",
        "period-1",
        "2026-01-15",
        "USD",
        " ",
        "Memo",
        "THB",
        &lines,
    )
    .expect_err("missing fx must fail");
    assert_eq!(missing_fx, "Enter the exchange rate to THB for USD.");
    let bad_fx = build_journal_draft(
        "chart-1",
        "period-1",
        "2026-01-15",
        "USD",
        "31.2500001",
        "Memo",
        "THB",
        &lines,
    )
    .expect_err("bad fx must fail");
    assert!(bad_fx.contains("six decimal places"), "{bad_fx}");
    let single = vec![line_form("acct-cash", "1.00", "")];
    let err = build_journal_draft("chart-1", "period-1", "2026-01-15", "THB", "", "Memo", "THB", &single)
        .expect_err("single line must fail");
    assert_eq!(err, "A journal needs at least two lines.");
    let both = vec![line_form("a1", "1.00", "1.00"), line_form("a2", "", "1.00")];
    let err = build_journal_draft("chart-1", "period-1", "2026-01-15", "THB", "", "Memo", "THB", &both)
        .expect_err("both sides must fail");
    assert_eq!(err, "Line 1: enter exactly one of debit or credit.");
    let no_account = vec![line_form(" ", "1.00", ""), line_form("a2", "", "1.00")];
    let err = build_journal_draft("chart-1", "period-1", "2026-01-15", "THB", "", "Memo", "THB", &no_account)
        .expect_err("missing account must fail");
    assert_eq!(err, "Line 1: choose an account.");
    let unbalanced = vec![line_form("a1", "2.00", ""), line_form("a2", "", "1.00")];
    let err = build_journal_draft("chart-1", "period-1", "2026-01-15", "THB", "", "Memo", "THB", &unbalanced)
        .expect_err("unbalanced must fail");
    assert_eq!(err, "Debits and credits must balance.");
}

fn created_journal() -> CreatedJournal {
    CreatedJournal {
        id: "journal-1".to_owned(),
        number: "J-1".to_owned(),
        status: "draft".to_owned(),
        version: 1,
        debit_minor: 10_000,
        credit_minor: 10_000,
        base_currency: "THB".to_owned(),
    }
}

fn created_detail() -> JournalDetail {
    let mut detail = journal_detail("draft");
    detail.journal.id = "journal-1".to_owned();
    detail.journal.number = "J-1".to_owned();
    detail
}

#[test]
fn confirm_create_accepts_match_and_rejects_mismatches() {
    let created = created_journal();
    let submitted = draft_input();
    let detail = created_detail();
    assert_eq!(confirm_create(&created, &submitted, &detail), Ok(()));
    let mut split = created.clone();
    split.credit_minor = 9_999;
    let err = confirm_create(&split, &submitted, &detail).expect_err("split must fail");
    assert!(err.contains("not balanced"), "{err}");
    let mut other = detail.clone();
    other.journal.id = "other".to_owned();
    let err = confirm_create(&created, &submitted, &other).expect_err("wrong journal must fail");
    assert!(err.contains("different journal"), "{err}");
    let mut renumbered = detail.clone();
    renumbered.journal.number = "J-9".to_owned();
    let err = confirm_create(&created, &submitted, &renumbered).expect_err("wrong number must fail");
    assert!(err.contains("record number differs"), "{err}");
    let mut wrong_lines = detail.clone();
    wrong_lines.lines[0].debit_minor = 9_999;
    let err = confirm_create(&created, &submitted, &wrong_lines).expect_err("wrong lines must fail");
    assert!(err.contains("lines do not match"), "{err}");
}

#[test]
fn correction_gating_basis_notes_and_confirm() {
    let detail = journal_detail("draft");
    let basis = edit_basis(&detail).expect("basis");
    assert_eq!(basis.version, 3);
    assert_eq!(basis.chart_id, "chart-1");
    assert!(can_correct(&detail));
    assert_eq!(correct_note(&detail), None);
    let mut denied = detail.clone();
    denied.access = Access::none();
    assert!(!can_correct(&denied));
    assert_eq!(
        correct_note(&denied).as_deref(),
        Some("Your role can view this journal but cannot correct it. Correcting needs the finance.write permission.")
    );
    let posted = journal_detail("posted");
    assert_eq!(edit_basis(&posted), None);
    assert_eq!(
        correct_note(&posted).as_deref(),
        Some("Only draft manual journals can be corrected here.")
    );
    let mut sourced = detail.clone();
    sourced.source_id = Some("doc-1".to_owned());
    assert_eq!(edit_basis(&sourced), None);
    assert!(correct_note(&sourced).is_some());
    let mut opening = detail.clone();
    opening.is_opening = Some(true);
    assert_eq!(edit_basis(&opening), None);
    let submitted = draft_input();
    let edited = EditedJournal {
        id: "j1".to_owned(),
        status: "draft".to_owned(),
        version: 4,
    };
    assert_eq!(confirm_correction(&edited, &submitted, &detail), Ok(()));
    let mut wrong_state = detail.clone();
    wrong_state.journal.state = "posted".to_owned();
    let err = confirm_correction(&edited, &submitted, &wrong_state).expect_err("not draft must fail");
    assert!(err.contains("record is not a draft"), "{err}");
    let mut wrong_status = edited.clone();
    wrong_status.status = "posted".to_owned();
    let err = confirm_correction(&wrong_status, &submitted, &detail).expect_err("not draft must fail");
    assert!(err.contains("corrected journal is not a draft"), "{err}");
    assert_eq!(
        correction_receipt_line(&edited, "JV-1", &submitted),
        "Journal JV-1 corrected — server confirms status draft (version 4), total 100.00 thb."
    );
}

#[test]
fn journal_line_labels_balance_and_review_lines() {
    let lines = journal_lines();
    assert_eq!(line_account_label(&lines[0], 0), "1000 · Cash");
    assert_eq!(line_desc(&lines[0]), "In");
    assert_eq!(line_desc(&lines[1]), "—");
    let mut bare = lines[0].clone();
    bare.account_code = String::new();
    bare.account_name = String::new();
    assert_eq!(line_account_label(&bare, 2), "acct-cash");
    bare.account_id = String::new();
    assert_eq!(line_account_label(&bare, 2), "Line 3");
    let detail = journal_detail("posted");
    assert_eq!(balance_line(&detail), "Balanced — debits equal credits.");
    assert_eq!(review_line(2, 2, true), "All lines reviewed and totals balance. Review marks stay on this device and do not post anything.");
    assert_eq!(review_line(2, 2, false), "All lines reviewed, but totals do not balance yet.");
    assert_eq!(review_line(1, 2, true), "1 of 2 lines reviewed");
    assert_eq!(review_line(0, 0, true), "Nothing to review yet.");
    let mut empty = journal_detail("draft");
    empty.lines.clear();
    assert!(balance_line(&empty).contains("cannot be checked"));
    let mut skewed = journal_detail("draft");
    skewed.credit_total = 9_000;
    assert_eq!(balance_line(&skewed), "Out of balance by 10.00 THB");
}

#[test]
fn merge_pages_dedupe_by_id() {
    let a = Invoice {
        id: "inv1".to_owned(),
        number: "INV-1".to_owned(),
        counterparty: "Acme".to_owned(),
        total_minor: 100,
        currency: "THB".to_owned(),
        state: "paid".to_owned(),
    };
    let b = Invoice {
        id: "inv2".to_owned(),
        number: "INV-2".to_owned(),
        counterparty: "Northstar".to_owned(),
        total_minor: 200,
        currency: "THB".to_owned(),
        state: "draft".to_owned(),
    };
    let c = Invoice {
        id: "inv3".to_owned(),
        number: "INV-3".to_owned(),
        counterparty: "Third".to_owned(),
        total_minor: 300,
        currency: "THB".to_owned(),
        state: "draft".to_owned(),
    };
    let merged = merge_invoices(&[a.clone()], &[b.clone()], &[a, b, c]);
    assert_eq!(merged.len(), 2);
    assert_eq!(merged[0].id, "inv2");
    assert_eq!(merged[1].id, "inv3");
    let j1 = Journal {
        id: "j1".to_owned(),
        number: "JV-1".to_owned(),
        memo: "Opening".to_owned(),
        total_minor: 100,
        currency: "THB".to_owned(),
        state: "posted".to_owned(),
    };
    let j2 = Journal {
        id: "j2".to_owned(),
        number: "JV-2".to_owned(),
        memo: "Closing".to_owned(),
        total_minor: 200,
        currency: "THB".to_owned(),
        state: "draft".to_owned(),
    };
    let j3 = Journal {
        id: "j3".to_owned(),
        number: "JV-3".to_owned(),
        memo: "Reopen".to_owned(),
        total_minor: 300,
        currency: "THB".to_owned(),
        state: "draft".to_owned(),
    };
    let merged = merge_journals(&[j1.clone()], &[j2.clone()], &[j1, j2, j3]);
    assert_eq!(merged.len(), 2);
    assert_eq!(merged[0].id, "j2");
    assert_eq!(merged[1].id, "j3");
}

fn open_period() -> PeriodRef {
    PeriodRef {
        id: "period-2".to_owned(),
        name: "Feb".to_owned(),
        start_date: "2026-02-01".to_owned(),
        end_date: "2026-02-28".to_owned(),
        state: "open".to_owned(),
    }
}

#[test]
fn reverse_gating_basis_notes_and_build() {
    let detail = journal_detail("posted");
    let basis = reverse_basis(&detail).expect("basis");
    assert_eq!(basis.version, 3);
    assert!(can_reverse(&detail));
    assert_eq!(reverse_note(&detail), None);
    let mut denied = detail.clone();
    denied.access = Access::none();
    assert!(!can_reverse(&denied));
    assert_eq!(
        reverse_note(&denied).as_deref(),
        Some("Your role can view this journal but cannot reverse it. Reversing needs the finance.write permission.")
    );
    let reversed = journal_detail("reversed");
    assert_eq!(reverse_note(&reversed).as_deref(), Some("This journal was already reversed."));
    let draft_detail = journal_detail("draft");
    assert_eq!(
        reverse_note(&draft_detail).as_deref(),
        Some("Only posted journals can be reversed here.")
    );
    let periods = vec![open_period()];
    let draft = build_reverse(&detail, &periods, " period-2 ", "2026-02-01", "  ")
        .expect("reverse draft");
    assert_eq!(draft.journal_id, "j1");
    assert_eq!(draft.expected_version, 3);
    assert_eq!(draft.memo, None);
    assert_eq!(draft.debit_minor, 10_000);
    let with_memo = build_reverse(&detail, &periods, "period-2", "2026-02-15", " Correction ")
        .expect("reverse draft with memo");
    assert_eq!(with_memo.memo.as_deref(), Some("Correction"));
    let early = build_reverse(&detail, &periods, "period-2", "2026-01-10", "")
        .expect_err("date before original must fail");
    assert!(early.contains("cannot be before the original entry date"), "{early}");
    let outside = build_reverse(&detail, &periods, "period-2", "2026-03-01", "")
        .expect_err("date outside period must fail");
    assert!(outside.contains("inside the selected period"), "{outside}");
    let closed = build_reverse(&detail, &periods, "period-9", "2026-02-01", "")
        .expect_err("unknown period must fail");
    assert!(closed.contains("not open"), "{closed}");
    let denied_draft = build_reverse(&denied, &periods, "period-2", "2026-02-01", "")
        .expect_err("denied must fail");
    assert!(denied_draft.contains("cannot reverse it"), "{denied_draft}");
    assert_eq!(period_date_block(&periods, "period-2", "2026-02-01"), None);
    assert!(period_date_block(&periods, "period-2", "2026-03-01").is_some());
    assert_eq!(period_date_block(&periods, "period-9", "2026-02-01"), None);
}

#[test]
fn confirm_reverse_accepts_inverse_and_rejects_mismatches() {
    let detail = journal_detail("posted");
    let periods = vec![open_period()];
    let draft = build_reverse(&detail, &periods, "period-2", "2026-02-01", "").expect("draft");
    let reversed = ReversedJournal {
        reversal_journal_id: "reversal-key1".to_owned(),
        reversed_journal_id: "j1".to_owned(),
    };
    let mut original = journal_detail("reversed");
    original.version = Some(4);
    let mut reversal = journal_detail("posted");
    reversal.journal.id = "reversal-key1".to_owned();
    reversal.lines = vec![
        JournalLine {
            account_id: "acct-cash".to_owned(),
            account_code: String::new(),
            account_name: String::new(),
            description: "In".to_owned(),
            debit_minor: 0,
            credit_minor: 10_000,
        },
        JournalLine {
            account_id: "acct-sales".to_owned(),
            account_code: String::new(),
            account_name: String::new(),
            description: String::new(),
            debit_minor: 10_000,
            credit_minor: 0,
        },
    ];
    assert_eq!(confirm_reverse(&reversed, &draft, &original, &reversal), Ok(()));
    let mut still_posted = original.clone();
    still_posted.journal.state = "posted".to_owned();
    let err = confirm_reverse(&reversed, &draft, &still_posted, &reversal)
        .expect_err("not reversed must fail");
    assert!(err.contains("record is not reversed"), "{err}");
    let mut same_side = reversal.clone();
    same_side.lines[0].credit_minor = 0;
    same_side.lines[0].debit_minor = 10_000;
    let err = confirm_reverse(&reversed, &draft, &original, &same_side)
        .expect_err("non-inverse must fail");
    assert!(err.contains("exact inverse"), "{err}");
}

#[test]
fn post_gating_basis_notes_build_and_confirm() {
    let detail = journal_detail("draft");
    let basis = post_basis(&detail).expect("basis");
    assert_eq!(basis.version, 3);
    assert!(can_post(&detail));
    assert_eq!(post_note(&detail), None);
    let draft = build_post(&detail).expect("post draft");
    assert_eq!(draft.journal_id, "j1");
    assert_eq!(draft.debit_minor, 10_000);
    let writer_only = {
        let mut value = journal_detail("draft");
        value.access = Access {
            read: true,
            write: true,
            approve: false,
            pay: false,
            role: Some("accountant".to_owned()),
        };
        value
    };
    assert!(!can_post(&writer_only));
    assert_eq!(
        post_note(&writer_only).as_deref(),
        Some("Your role can view this journal but cannot post it. Posting needs the finance.write and finance.approve permissions.")
    );
    let err = build_post(&writer_only).expect_err("writer only must fail");
    assert!(err.contains("cannot post it"), "{err}");
    let posted_detail = journal_detail("posted");
    assert_eq!(post_note(&posted_detail).as_deref(), Some("This journal is already posted."));
    let reversed_detail = journal_detail("reversed");
    assert_eq!(
        post_note(&reversed_detail).as_deref(),
        Some("This journal was reversed and cannot be posted.")
    );
    let posted = PostedJournal {
        id: "j1".to_owned(),
        status: "posted".to_owned(),
        version: 4,
    };
    let mut found = journal_detail("posted");
    found.version = Some(4);
    assert_eq!(confirm_post(&posted, &draft, &found), Ok(()));
    let err = confirm_post(&posted, &draft, &detail).expect_err("draft record must fail");
    assert!(err.contains("record is not posted"), "{err}");
    let mut wrong = found.clone();
    wrong.lines[0].description = "Changed".to_owned();
    let err = confirm_post(&posted, &draft, &wrong).expect_err("line mismatch must fail");
    assert!(err.contains("lines do not match"), "{err}");
}

fn bank_txn() -> BankTransaction {
    BankTransaction {
        id: "bt1".to_owned(),
        external_id: "EXT-9".to_owned(),
        description: "Refund".to_owned(),
        transaction_date: "2026-01-15".to_owned(),
        amount_minor: -5_000,
        currency: "THB".to_owned(),
        match_status: "unmatched".to_owned(),
        matched_type: None,
        matched_id: None,
        version: 2,
        bank_account: "bank-1".to_owned(),
        statement_number: "S-1".to_owned(),
    }
}

fn candidate(kind: &str) -> PaymentCandidate {
    PaymentCandidate {
        id: "pay1".to_owned(),
        number: "P-1".to_owned(),
        kind: kind.to_owned(),
        status: "released".to_owned(),
        payment_date: "2026-01-14".to_owned(),
        amount_minor: 6_000,
        withheld_minor: 1_000,
        currency: "THB".to_owned(),
        bank_account: Some("bank-1".to_owned()),
    }
}

#[test]
fn bank_rows_and_reconcile_gating() {
    let txn = bank_txn();
    let row = bank_row(&txn);
    assert_eq!(row.title, "EXT-9");
    assert_eq!(row.sub, "2026-01-15 · Refund · unmatched");
    assert_eq!(row.amount, "-50.00 THB");
    let page = BankPage {
        items: vec![txn.clone()],
        next_cursor: None,
        access: access_all(),
    };
    assert_eq!(bank_rows(&page).len(), 1);
    let mut bare = txn.clone();
    bare.external_id = "  ".to_owned();
    assert_eq!(bank_row(&bare).title, "bt1");
    assert!(can_reconcile_txn(&txn));
    assert_eq!(txn_note(&txn), None);
    assert_eq!(reconcile_perm_note(&access_all()), None);
    assert!(reconcile_perm_note(&Access::none()).is_some());
    assert!(can_reconcile(&access_all(), &txn));
    assert!(!can_reconcile(&Access::none(), &txn));
    let mut matched = txn.clone();
    matched.match_status = "matched".to_owned();
    assert!(!can_reconcile_txn(&matched));
    assert_eq!(txn_note(&matched).as_deref(), Some("This bank row is already matched."));
    let mut ignored = txn.clone();
    ignored.match_status = "ignored".to_owned();
    assert_eq!(
        txn_note(&ignored).as_deref(),
        Some("This bank row is ignored and cannot be matched.")
    );
    let mut stale = txn.clone();
    stale.version = 0;
    assert!(!can_reconcile_txn(&stale));
}

#[test]
fn candidate_signing_blocks_and_build_reconcile() {
    let txn = bank_txn();
    let mut receipt = PaymentCandidate {
        amount_minor: 5_000,
        withheld_minor: 0,
        ..candidate("receipt")
    };
    receipt.status = "settled".to_owned();
    assert_eq!(candidate_signed_minor(&candidate("payment")), Some(-5_000));
    let mut receipt_row = txn.clone();
    receipt_row.amount_minor = 5_000;
    assert_eq!(candidate_signed_minor(&receipt), Some(5_000));
    assert_eq!(candidate_block(&receipt_row, &receipt), None);
    assert_eq!(candidate_block(&txn, &candidate("payment")), None);
    let mut unreleased = candidate("payment");
    unreleased.status = "approved".to_owned();
    assert_eq!(
        candidate_block(&txn, &unreleased).as_deref(),
        Some("Payment is not released or settled.")
    );
    let mut foreign = candidate("payment");
    foreign.currency = "USD".to_owned();
    assert_eq!(
        candidate_block(&txn, &foreign).as_deref(),
        Some("Payment currency differs from this bank row.")
    );
    let mut other_bank = candidate("payment");
    other_bank.bank_account = Some("bank-9".to_owned());
    assert_eq!(
        candidate_block(&txn, &other_bank).as_deref(),
        Some("Payment uses a different bank account.")
    );
    let mut off_amount = candidate("payment");
    off_amount.amount_minor = 7_000;
    assert_eq!(
        candidate_block(&txn, &off_amount).as_deref(),
        Some("Payment amount does not match this bank row.")
    );
    let candidates = vec![candidate("payment")];
    let draft = build_reconcile(&access_all(), &txn, &candidates, " pay1 ", " Statement S-1 checked ")
        .expect("reconcile draft");
    assert_eq!(draft.matched_id, "pay1");
    assert_eq!(draft.proof, "Statement S-1 checked");
    assert_eq!(draft.expected_version, 2);
    let err = build_reconcile(&Access::none(), &txn, &candidates, "pay1", "evidence")
        .expect_err("denied must fail");
    assert!(err.contains("cannot match them"), "{err}");
    let err = build_reconcile(&access_all(), &txn, &candidates, " ", "evidence")
        .expect_err("blank candidate must fail");
    assert_eq!(err, "Choose a released payment to match.");
    let err = build_reconcile(&access_all(), &txn, &candidates, "pay9", "evidence")
        .expect_err("unknown candidate must fail");
    assert!(err.contains("no longer available"), "{err}");
    let err = build_reconcile(&access_all(), &txn, &candidates, "pay1", "  ")
        .expect_err("blank proof must fail");
    assert_eq!(err, "Add review evidence for this match.");
}

#[test]
fn confirm_reconcile_accepts_match_and_rejects_mismatches() {
    let txn = bank_txn();
    let candidates = vec![candidate("payment")];
    let draft = build_reconcile(&access_all(), &txn, &candidates, "pay1", "evidence").expect("draft");
    let reconciled = Reconciled {
        id: "bt1".to_owned(),
        status: "matched".to_owned(),
        version: 3,
        matched_type: "payment".to_owned(),
        matched_id: "pay1".to_owned(),
    };
    let mut found = bank_txn();
    found.match_status = "matched".to_owned();
    found.version = 3;
    found.matched_type = Some("payment".to_owned());
    found.matched_id = Some("pay1".to_owned());
    assert_eq!(confirm_reconcile(&reconciled, &draft, &found), Ok(()));
    let mut unmatched = found.clone();
    unmatched.match_status = "unmatched".to_owned();
    let err = confirm_reconcile(&reconciled, &draft, &unmatched).expect_err("unmatched must fail");
    assert!(err.contains("record is not matched"), "{err}");
    let mut wrong_pay = reconciled.clone();
    wrong_pay.matched_id = "pay9".to_owned();
    let err = confirm_reconcile(&wrong_pay, &draft, &found).expect_err("wrong payment must fail");
    assert!(err.contains("confirmed payment differs"), "{err}");
}

fn refund() -> Refund {
    Refund {
        id: "rf1".to_owned(),
        number: "RET-1".to_owned(),
        counterparty: "Acme".to_owned(),
        amount_minor: 12_500,
        outstanding_minor: 12_500,
        currency: "THB".to_owned(),
        status: "pending".to_owned(),
        direction: "outgoing".to_owned(),
        version: 2,
        beneficiary_name: None,
        beneficiary_account: None,
    }
}

fn refund_detail() -> RefundDetail {
    RefundDetail {
        refund: refund(),
        instructions: Vec::new(),
        can_approve: true,
        can_pay: false,
        can_review_exception: false,
        access: access_all(),
    }
}

#[test]
fn refund_rows_and_approve_gating() {
    let page = RefundPage {
        items: vec![refund()],
        access: access_all(),
    };
    let rows = refund_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "RET-1");
    assert_eq!(rows[0].sub, "Acme · pending");
    assert_eq!(rows[0].amount, "125.00 THB");
    let mut bare = refund();
    bare.number = " ".to_owned();
    assert_eq!(refund_row(&bare).title, "rf1");
    let detail = refund_detail();
    assert_eq!(approve_basis(&detail), Some(2));
    assert!(can_approve_refund(&detail));
    assert_eq!(approve_note(&detail), None);
    let mut no_access = refund_detail();
    no_access.access = Access::none();
    assert!(!can_approve_refund(&no_access));
    assert!(approve_note(&no_access)
        .is_some_and(|note| note.contains("cannot approve it")));
    let mut not_independent = refund_detail();
    not_independent.can_approve = false;
    assert_eq!(approve_basis(&not_independent), None);
    assert!(approve_note(&not_independent)
        .is_some_and(|note| note.contains("Only a reviewer other than")));
    let mut settled = refund_detail();
    settled.refund.status = "settled".to_owned();
    assert_eq!(approve_note(&settled).as_deref(), Some("This refund is settled."));
    let mut approved = refund_detail();
    approved.refund.status = "approved".to_owned();
    assert_eq!(
        approve_note(&approved).as_deref(),
        Some("This refund is already approved.")
    );
}

#[test]
fn build_approve_and_confirm_approve() {
    let detail = refund_detail();
    let draft = build_approve(&detail, " Verified return ", " Acme Co ", " 123-456 ")
        .expect("approve draft");
    assert_eq!(draft.expected_version, 2);
    assert_eq!(draft.reason, "Verified return");
    assert_eq!(draft.beneficiary_name, "Acme Co");
    assert_eq!(draft.amount_minor, 12_500);
    let err = build_approve(&detail, "ab", "Acme Co", "123-456").expect_err("short reason must fail");
    assert!(err.contains("approval reason"), "{err}");
    let err = build_approve(&detail, "Verified return", "A", "123-456")
        .expect_err("short beneficiary must fail");
    assert!(err.contains("beneficiary name"), "{err}");
    let approved = ApprovedRefund {
        id: "rf1".to_owned(),
        status: "approved".to_owned(),
        version: 3,
    };
    assert_eq!(
        approve_notice(&approved, "RET-1", 12_500, "THB"),
        "Refund RET-1 approved — server confirms status approved (version 3), amount 125.00 THB."
    );
    let mut found = refund_detail();
    found.refund.status = "approved".to_owned();
    found.refund.version = 3;
    found.refund.beneficiary_name = Some("Acme Co".to_owned());
    found.refund.beneficiary_account = Some("123-456".to_owned());
    assert_eq!(confirm_approve(&approved, &draft, &found), Ok(()));
    let mut pending = found.clone();
    pending.refund.status = "pending".to_owned();
    let err = confirm_approve(&approved, &draft, &pending).expect_err("pending must fail");
    assert!(err.contains("record is not approved"), "{err}");
    let mut wrong_name = found.clone();
    wrong_name.refund.beneficiary_name = Some("Other Co".to_owned());
    let err = confirm_approve(&approved, &draft, &wrong_name).expect_err("wrong name must fail");
    assert!(err.contains("beneficiary name differs"), "{err}");
}

fn payment() -> Payment {
    Payment {
        id: "pay1".to_owned(),
        number: "PAY-1".to_owned(),
        kind: "payment".to_owned(),
        counterparty: "Acme".to_owned(),
        payment_date: "2026-01-15".to_owned(),
        amount_minor: 25_000,
        outstanding_minor: 25_000,
        currency: "THB".to_owned(),
        status: "draft".to_owned(),
    }
}

fn payment_detail() -> PaymentDetail {
    PaymentDetail {
        payment: payment(),
        withheld_minor: 0,
        bank_account: Some("bank-1".to_owned()),
        journal_id: None,
        party_id: None,
        party_code: None,
        settlement_invoice_id: None,
        version: 1,
        created_by: "creator".to_owned(),
        approved_by: None,
        released_by: None,
        allocations: Vec::new(),
        access: access_all(),
        current_user_id: Some("reviewer".to_owned()),
    }
}

#[test]
fn payment_rows_and_decision_gating() {
    let page = PaymentPage {
        items: vec![payment()],
        access: access_all(),
    };
    let rows = payment_rows(&page);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "PAY-1");
    assert_eq!(rows[0].sub, "Acme · payment · draft");
    assert_eq!(rows[0].amount, "250.00 THB");
    let mut bare = payment();
    bare.number = String::new();
    assert_eq!(payment_row(&bare).title, "pay1");
    let detail = payment_detail();
    assert_eq!(pay_approve_basis(&detail), Some(1));
    assert!(can_approve_payment(&detail));
    assert_eq!(pay_approve_note(&detail), None);
    let mut self_review = payment_detail();
    self_review.current_user_id = Some("creator".to_owned());
    assert_eq!(pay_approve_basis(&self_review), None);
    assert!(!can_approve_payment(&self_review));
    assert!(pay_approve_note(&self_review)
        .is_some_and(|note| note.contains("Only a reviewer other than the payment creator")));
    let mut no_approve = payment_detail();
    no_approve.access = Access {
        read: true,
        write: true,
        approve: false,
        pay: false,
        role: Some("accountant".to_owned()),
    };
    assert!(!can_approve_payment(&no_approve));
    assert!(pay_approve_note(&no_approve).is_some_and(|note| note.contains("cannot approve it")));
    let mut approved = payment_detail();
    approved.payment.status = "approved".to_owned();
    approved.approved_by = Some("approver".to_owned());
    approved.version = 2;
    assert_eq!(pay_release_basis(&approved), Some(2));
    assert!(can_release_payment(&approved));
    assert_eq!(pay_release_note(&approved), None);
    let mut self_release = approved.clone();
    self_release.current_user_id = Some("approver".to_owned());
    assert_eq!(pay_release_basis(&self_release), None);
    assert!(pay_release_note(&self_release)
        .is_some_and(|note| note.contains("Only a third person")));
    let mut no_bank = approved.clone();
    no_bank.bank_account = None;
    assert_eq!(pay_release_basis(&no_bank), None);
    assert!(pay_release_note(&no_bank).is_some_and(|note| note.contains("bank ledger account")));
    let mut draft_release = payment_detail();
    draft_release.current_user_id = Some("creator".to_owned());
    assert_eq!(
        pay_release_note(&draft_release).as_deref(),
        Some("This payment must be approved before it can be released.")
    );
}

#[test]
fn build_pay_decision_and_confirm() {
    let detail = payment_detail();
    let draft = build_pay_decision(&detail, true, " Bank advice checked ").expect("approve draft");
    assert!(draft.approve);
    assert_eq!(draft.proof, "Bank advice checked");
    assert_eq!(draft.expected_version, 1);
    let err = build_pay_decision(&detail, true, "  ").expect_err("blank proof must fail");
    assert!(err.contains("approval evidence"), "{err}");
    let err = build_pay_decision(&detail, false, "Evidence").expect_err("draft cannot release");
    assert!(err.contains("must be approved"), "{err}");
    let mut approved = payment_detail();
    approved.payment.status = "approved".to_owned();
    approved.approved_by = Some("approver".to_owned());
    approved.version = 2;
    let release = build_pay_decision(&approved, false, "Treasury released").expect("release draft");
    assert!(!release.approve);
    assert_eq!(release.expected_version, 2);
    let decided = DecidedPayment {
        id: "pay1".to_owned(),
        status: "approved".to_owned(),
        version: 2,
        bank_evidence_required: false,
    };
    assert_eq!(
        pay_decision_notice(&decided, &draft),
        "Payment PAY-1 approved — server confirms status approved (version 2), amount 250.00 THB."
    );
    let mut found = payment_detail();
    found.payment.status = "approved".to_owned();
    found.version = 2;
    assert_eq!(confirm_pay_decision(&decided, &draft, &found), Ok(()));
    let err = confirm_pay_decision(&decided, &draft, &detail).expect_err("status mismatch must fail");
    assert!(err.contains("status differs"), "{err}");
    let mut wrong_amount = found.clone();
    wrong_amount.payment.amount_minor = 24_000;
    let err = confirm_pay_decision(&decided, &draft, &wrong_amount).expect_err("amount mismatch must fail");
    assert!(err.contains("amount differs"), "{err}");
}
