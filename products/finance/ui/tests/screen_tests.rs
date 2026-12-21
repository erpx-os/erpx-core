use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use erpx_client::{Context, Transport, TransportResponse};
use erpx_finance_product_ui::port::{
    Access, ApprovedRefund, BankPage, BankTransaction, BookAccount, BookAdjustment,
    BookAdjustmentLineInput, BookAdjustmentPage, BookAdjustmentPrepareInput, BookChart,
    BookMapping, BookPeriod, BookRule, BookRuleMappingInput, BookRulePrepareInput, BookWorkspace,
    CreatedExpense, CreatedJournal, DecidedBookAdjustment, DecidedBookRule, DecidedDueDraft,
    DecidedPayment,
    DimensionDefinition, DimensionValue, DueDraft, DueDraftPage, DueDraftScheduleInput,
    EditedJournal, ExpenseCreateInput, FinanceError, FinancePort, Fut, HttpFinancePort, Invoice,
    InvoiceDetail,
    InvoicePage, Journal, JournalDetail, JournalDraftInput, JournalLine, JournalLineDraft,
    JournalPage, Payment, PaymentCandidate, PaymentDetail, PaymentPage, PeriodRef, PostedJournal,
    PreparedBookAdjustment, PreparedBookRule, Reconciled, Refund, RefundDetail, RefundPage,
    ReversedBookAdjustment, ReversedJournal, ScheduledDueDraft, TodayAttention, Voided,
};
use erpx_finance_product_ui::screens::{
    FinanceTab, LineForm, adjustment_decide_note, adjustment_decision_notice,
    adjustment_prepare_notice, adjustment_reverse_note, adjustment_reverse_notice, adjustment_row,
    adjustment_rows, adjustment_summary, adjustment_write_note, approve_basis, approve_note,
    approve_notice, balance_line, bank_row, bank_rows, book_account_label, book_decide_note,
    book_decision_notice, book_prepare_notice, book_rows, book_rule_row, book_summary,
    book_write_note, build_adjustment_decision, build_adjustment_prepare, build_adjustment_reverse,
    build_approve, build_book_decision, build_book_prepare, build_due_decision, build_due_schedule,
    build_journal_draft, build_pay_decision, build_post, build_reconcile, build_reverse,
    can_approve_payment, can_approve_refund, can_correct, can_create_expense, can_decide_adjustment, can_decide_book,
    can_decide_due, can_post, can_reconcile, can_reconcile_txn, can_release_payment, can_reverse,
    can_reverse_adjustment, can_void, candidate_block, candidate_signed_minor,
    confirm_adjustment_decision, confirm_adjustment_prepare, confirm_adjustment_reverse,
    confirm_approve, confirm_book_decision, confirm_book_prepare, confirm_correction,
    confirm_create, confirm_due_decision, confirm_due_schedule, confirm_pay_decision, confirm_post,
    confirm_reconcile, confirm_reverse, correct_note, correction_receipt_line, create_perm_note,
    created_notice, ctx_scope, due_decide_note, due_decision_notice, due_kind_label, due_row, due_rows,
    due_schedule_notice, due_summary, due_write_note, edit_basis, error_line, expense_new_denied_note, finance_tab,
    form_totals, fresh, invoice_rows, journal_rows, line_account_label, line_desc, load_expense_access, mapping_count,
    mappings_for, merge_invoices, merge_journals, money, pay_approve_basis, pay_approve_note,
    pay_decision_notice, pay_release_basis, pay_release_note, payment_row, payment_rows,
    period_date_block, post_basis, post_note, post_notice, post_period_block, reconcile_notice,
    reconcile_perm_note, record_section,
    refund_row, refund_rows, retryable, reverse_basis, reverse_note, reverse_notice, review_line,
    TodayFilter, TodayOpen, today_open, today_tab, txn_note, void_note, void_notice,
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
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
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
fn http_mixed_case_stale_actor_never_leaks_and_valid_user_stamps_once() {
    fn actors(headers: &[(String, String)]) -> Vec<&str> {
        headers
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-user"))
            .map(|(_, value)| value.as_str())
            .collect()
    }
    fn stale_port(rec: Rec) -> HttpFinancePort<Rec> {
        HttpFinancePort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("X-ErPx-CoNtExT-UsEr".to_owned(), "stale-user".to_owned()),
                ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            ],
            rec,
        )
        .with_context(ctx())
    }
    let page =
        r#"{"data":{"items":[],"nextCursor":null,"previousCursor":null,"hasMore":false},"context":{}}"#;
    for replacement in [None, Some(""), Some("bad\nuser")] {
        let rec = Rec::new(200, page);
        let mut port = stale_port(rec.clone());
        if let Some(user) = replacement {
            port = port.with_context_user(user);
        }
        run(port.list_invoices(None)).expect("page");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(
            actors(&calls[0].2).is_empty(),
            "replacement {:?} leaked a context user",
            replacement
        );
    }
    for second in ["", "bad\nuser"] {
        let rec = Rec::new(200, page);
        let port = stale_port(rec.clone())
            .with_context_user("u-1")
            .with_context_user(second);
        run(port.list_invoices(None)).expect("page");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(
            actors(&calls[0].2).is_empty(),
            "replacement {:?} kept a stale context user",
            second
        );
    }
    let rec = Rec::new(200, page);
    let port = stale_port(rec.clone()).with_context_user("u-1");
    run(port.list_invoices(None)).expect("page");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(actors(&calls[0].2), vec!["u-1"]);
    for (user, want) in [("", None), ("u-1", Some("u-1"))] {
        let rec = PostRec::new(
            200,
            r#"{"data":{"id":"inv1","status":"voided","version":4},"context":{}}"#,
        );
        let port = HttpFinancePort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![
                ("X-ErPx-CoNtExT-UsEr".to_owned(), "stale-user".to_owned()),
                ("host".to_owned(), "acme.jesadakorn.com".to_owned()),
            ],
            rec.clone(),
        )
        .with_context(ctx())
        .with_context_user(user);
        let key = erpx_finance_product_ui::port::command_key("inv1", 3);
        run(port.void_invoice("inv1", 3, &key)).expect("voided");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.starts_with("POST "));
        match want {
            None => assert!(actors(&calls[0].2).is_empty()),
            Some(user) => assert_eq!(actors(&calls[0].2), vec![user]),
        }
    }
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
fn http_cash_forecast_rejects_wrong_scope_reply() {
    fn body(chart_id: &str, as_of: &str) -> String {
        let mut text = String::from(r#"{"data":{"chartId":""#);
        text.push_str(chart_id);
        text.push_str(r#"","asOf":""#);
        text.push_str(as_of);
        text.push_str(
            r#"","currency":"THB","opening":"500.00","basis":"Due dates and recorded amounts.","months":[{"month":"2026-02","movement":"1070.00","closing":"1570.00","invoiceIds":["inv-1"]}]},"context":{"permissions":["finance.read"]}}"#,
        );
        text
    }
    let denied = FinanceError::Unavailable("malformed cash forecast".to_owned());
    let rec = Rec::new(200, &body("chart-2", "2026-02-10"));
    let port = http(rec.clone());
    let err = run(port.get_cash_forecast("chart-1", Some("2026-02-10")))
        .expect_err("wrong chart scope must be denied");
    assert_eq!(err, denied);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert!(
        calls[0]
            .1
            .ends_with("/finance/cash-forecast?chartId=chart-1&asOf=2026-02-10"),
        "{}",
        calls[0].1
    );
    let port = http(Rec::new(200, &body("chart-1", "2026-02-11")));
    let err = run(port.get_cash_forecast("chart-1", Some("2026-02-10")))
        .expect_err("wrong as-of scope must be denied");
    assert_eq!(err, denied);
    let port = http(Rec::new(200, &body("chart-1", "2026-02-10")));
    let forecast =
        run(port.get_cash_forecast("chart-1", Some("2026-02-10"))).expect("matching scope");
    assert_eq!(forecast.chart_id, "chart-1");
    assert_eq!(forecast.as_of, "2026-02-10");
    assert_eq!(forecast.opening, "500.00");
    assert_eq!(forecast.months.len(), 1);
    assert_eq!(forecast.months[0].invoice_ids, vec!["inv-1".to_owned()]);
    assert!(forecast.access.read);
    let port = http(Rec::new(200, &body("chart-1", "2026-02-11")));
    let forecast = run(port.get_cash_forecast("chart-1", None)).expect("unrequested as-of");
    assert_eq!(forecast.as_of, "2026-02-11");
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
        r#"{"data":{"journal":{"id":"j1","journal_number":"JV-1","memo":"Opening","status":"posted","currency":"THB"},"lines":[{"account_id":"cash","debit_minor":10000},{"account_id":"sales","debit_minor":2345}],"history":[]},"context":{}}"#,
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
        format!(r#"{{"data":{{"journal":{valid_journal},"history":[]}},"context":{{}}}}"#),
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
    assert_eq!(
        run(missing.get_refund_detail("gone")).expect("missing"),
        None
    );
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
    let approved =
        run(port.approve_refund("rf1", 2, "Verified return", "Acme Co", "123-456", &key))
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
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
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
    let port = HttpFinancePort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
        .with_context(ctx());
    let key = erpx_finance_product_ui::port::approve_key("0123456789abcdef0123456789abcdef")
        .expect("key");
    let err = run(port.approve_refund("rf1", 2, "Verified return", "Acme Co", "123-456", &key))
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
    assert_eq!(
        run(missing.get_payment_detail("gone")).expect("missing"),
        None
    );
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
    let decided =
        run(port.approve_payment("pay1", 1, "Bank advice checked", &key)).expect("approved");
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
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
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
    let port = HttpFinancePort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
        .with_context(ctx());
    let key = erpx_finance_product_ui::port::payment_decision_key(
        false,
        "fedcba9876543210fedcba9876543210",
    )
    .expect("key");
    let decided =
        run(port.release_payment("pay1", 2, "Treasury released", &key)).expect("released");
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
    let port = HttpFinancePort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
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
    let err =
        run(port.release_payment("pay1", 2, "Evidence", "bad")).expect_err("bad key must fail");
    assert!(matches!(err, FinanceError::Invalid(_)));
    assert_eq!(rec.calls().len(), 1);
    assert!(erpx_finance_product_ui::port::payment_decision_key(true, "short").is_none());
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
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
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
    let err = run(port.void_invoice(
        "inv1",
        0,
        &erpx_finance_product_ui::port::command_key("inv1", 0),
    ))
    .expect_err("stale version must fail");
    assert!(matches!(err, FinanceError::Invalid(_)));
    let err = run(port.void_invoice("", 3, &key)).expect_err("empty id must fail");
    assert_eq!(
        err,
        FinanceError::Invalid("invoice id is required".to_owned())
    );
    let err = run(port.void_invoice("inv1", 3, "bad")).expect_err("bad key must fail");
    assert!(matches!(err, FinanceError::Invalid(_)));
    assert!(rec.calls().is_empty());
    let mismatch = http_post(PostRec::new(
        200,
        r#"{"data":{"id":"other","status":"voided","version":4},"context":{}}"#,
    ));
    let err = run(mismatch.void_invoice("inv1", 3, &key)).expect_err("mismatch must fail");
    assert_eq!(
        err,
        FinanceError::Unavailable("malformed void result".to_owned())
    );
}

#[test]
fn http_create_journal_posts_exact_shape() {
    let key =
        erpx_finance_product_ui::port::create_key("0123456789abcdef0123456789abcdef").expect("key");
    let body = format!(
        r#"{{"data":{{"id":"journal-{key}","number":"J-{key}","status":"draft","version":1,"debit":"100.00","credit":"100.00","fxRateMicros":1000000,"baseCurrency":"THB"}},"context":{{}}}}"#
    );
    let rec = PostRec::new(201, &body);
    let port = http_post(rec.clone());
    let created = run(port.create_journal(&draft_input(), "THB", &key)).expect("created");
    assert_eq!(created.id, format!("journal-{key}"));
    assert_eq!(created.status, "draft");
    assert_eq!(created.debit_minor, 10_000);
    assert_eq!(
        created_notice(&created, "THB"),
        format!("Journal J-{key} created — server confirms status draft (version 1), total 100.00 THB · book currency THB.")
    );
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/journals"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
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
    let key =
        erpx_finance_product_ui::port::create_key("0123456789abcdef0123456789abcdef").expect("key");
    let rec = PostRec::new(
        201,
        r#"{"data":{"id":"journal-1","number":"J-1","status":"draft","version":1,"debit":"100.00","credit":"100.00","baseCurrency":"THB"},"context":{}}"#,
    );
    let port = http_post(rec.clone());
    let mut open = draft_input();
    open.lines[1].credit_minor = 1;
    let err = run(port.create_journal(&open, "THB", &key)).expect_err("unbalanced must fail");
    assert!(matches!(err, FinanceError::Invalid(_)));
    let err =
        run(port.create_journal(&draft_input(), "THB", "bad")).expect_err("bad key must fail");
    assert!(matches!(err, FinanceError::Invalid(_)));
    assert!(rec.calls().is_empty());
    let denied = http_post(PostRec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access."},"context":{}}"#,
    ));
    let err =
        run(denied.create_journal(&draft_input(), "THB", &key)).expect_err("denied must fail");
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
    let key =
        erpx_finance_product_ui::port::edit_key("0123456789abcdef0123456789abcdef").expect("key");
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
    let key =
        erpx_finance_product_ui::port::edit_key("0123456789abcdef0123456789abcdef").expect("key");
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
    assert_eq!(
        err,
        FinanceError::Invalid("journal id is required".to_owned())
    );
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
    let reversed =
        run(port.reverse_journal("j1", 3, "period-2", "2026-02-01", "Correction posted", &key))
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
        serde_json::json!({"expectedVersion": 3, "periodId": "period-2", "entryDate": "2026-02-01", "memo": "Correction posted"})
    );
}

#[test]
fn http_reverse_journal_rejections_stay_local_and_denied() {
    let key = erpx_finance_product_ui::port::reverse_key("0123456789abcdef0123456789abcdef")
        .expect("key");
    let rec = PostRec::new(201, "{}");
    let port = http_post(rec.clone());
    let err = run(port.reverse_journal("j1", 3, "period-2", "2026-13-01", "", &key))
        .expect_err("bad date must fail");
    assert!(matches!(err, FinanceError::Invalid(_)));
    let err = run(port.reverse_journal("j1", 3, "  ", "2026-02-01", "", &key))
        .expect_err("blank period must fail");
    assert!(matches!(err, FinanceError::Invalid(_)));
    let err = run(port.reverse_journal("j1", 0, "period-2", "2026-02-01", "", &key))
        .expect_err("stale version must fail");
    assert!(matches!(err, FinanceError::Invalid(_)));
    let err = run(port.reverse_journal("j1", 3, "period-2", "2026-02-01", "", "bad"))
        .expect_err("bad key must fail");
    assert!(matches!(err, FinanceError::Invalid(_)));
    assert!(rec.calls().is_empty());
    let denied = http_post(PostRec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access."},"context":{}}"#,
    ));
    let err = run(denied.reverse_journal("j1", 3, "period-2", "2026-02-01", "", &key))
        .expect_err("denied must fail");
    assert_eq!(err, FinanceError::Forbidden("No access.".to_owned()));
    let foreign = http_post(PostRec::new(
        201,
        r#"{"data":{"reversalJournalId":"reversal-other","reversedJournalId":"j1"},"context":{}}"#,
    ));
    let err = run(foreign.reverse_journal("j1", 3, "period-2", "2026-02-01", "", &key))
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
    let err = run(port.post_journal(
        "j1",
        0,
        &erpx_finance_product_ui::port::post_command_key("j1", 0),
    ))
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
    let err =
        run(port.reconcile_bank("bt1", 2, "pay1", "  ", &key)).expect_err("blank proof must fail");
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
    let err = run(refund_port.approve_refund(
        "rf1",
        2,
        "Verified return",
        "Acme Co",
        "123-456",
        &refund_key,
    ))
    .expect_err("version mismatch must fail");
    assert_eq!(
        err,
        FinanceError::Unavailable("malformed approved refund".to_owned())
    );
    let pay_key = erpx_finance_product_ui::port::payment_decision_key(
        true,
        "0123456789abcdef0123456789abcdef",
    )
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
    let rel_key = erpx_finance_product_ui::port::payment_decision_key(
        false,
        "fedcba9876543210fedcba9876543210",
    )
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
        run(mock.reverse_journal("j1", 1, "p1", "2026-01-15", "", "k"))
            .expect_err("reverse default"),
        run(mock.post_journal("j1", 1, "k")).expect_err("post default"),
        run(mock.reconcile_bank("bt1", 1, "pay1", "proof", "k")).expect_err("reconcile default"),
        run(mock.approve_refund("rf1", 1, "reason", "Name", "acct", "k"))
            .expect_err("refund default"),
        run(mock.approve_payment("pay1", 1, "proof", "k")).expect_err("approve default"),
        run(mock.release_payment("pay1", 1, "proof", "k")).expect_err("release default"),
    ];
    assert_eq!(results.len(), 9);
    assert!(
        results
            .iter()
            .all(|err| matches!(err, FinanceError::Unavailable(_)))
    );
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
        Some(
            "Your role can view this invoice but cannot void it. Voiding needs the finance.write permission."
        )
    );
    let mut detail = invoice_detail("draft");
    detail.kind = "payable".to_owned();
    assert!(!can_void(&detail));
    assert_eq!(
        void_note(&detail).as_deref(),
        Some("Only standalone draft sales invoices can be voided here.")
    );
    let detail = invoice_detail("voided");
    assert_eq!(
        void_note(&detail).as_deref(),
        Some("This invoice was voided.")
    );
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
        Some(
            "Your role can view journals but cannot create them. Creating needs the finance.write permission."
        )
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
        (
            " ".to_owned(),
            "period-1".to_owned(),
            "2026-01-15".to_owned(),
            "THB".to_owned(),
            String::new(),
            "Memo".to_owned(),
        ),
        (
            "chart-1".to_owned(),
            " ".to_owned(),
            "2026-01-15".to_owned(),
            "THB".to_owned(),
            String::new(),
            "Memo".to_owned(),
        ),
        (
            "chart-1".to_owned(),
            "period-1".to_owned(),
            "15/01/2026".to_owned(),
            "THB".to_owned(),
            String::new(),
            "Memo".to_owned(),
        ),
        (
            "chart-1".to_owned(),
            "period-1".to_owned(),
            "2026-01-15".to_owned(),
            "TH".to_owned(),
            String::new(),
            "Memo".to_owned(),
        ),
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
    let err = build_journal_draft(
        "chart-1",
        "period-1",
        "2026-01-15",
        "THB",
        "",
        "Memo",
        "THB",
        &single,
    )
    .expect_err("single line must fail");
    assert_eq!(err, "A journal needs at least two lines.");
    let both = vec![line_form("a1", "1.00", "1.00"), line_form("a2", "", "1.00")];
    let err = build_journal_draft(
        "chart-1",
        "period-1",
        "2026-01-15",
        "THB",
        "",
        "Memo",
        "THB",
        &both,
    )
    .expect_err("both sides must fail");
    assert_eq!(err, "Line 1: enter exactly one of debit or credit.");
    let no_account = vec![line_form(" ", "1.00", ""), line_form("a2", "", "1.00")];
    let err = build_journal_draft(
        "chart-1",
        "period-1",
        "2026-01-15",
        "THB",
        "",
        "Memo",
        "THB",
        &no_account,
    )
    .expect_err("missing account must fail");
    assert_eq!(err, "Line 1: choose an account.");
    let unbalanced = vec![line_form("a1", "2.00", ""), line_form("a2", "", "1.00")];
    let err = build_journal_draft(
        "chart-1",
        "period-1",
        "2026-01-15",
        "THB",
        "",
        "Memo",
        "THB",
        &unbalanced,
    )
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
    let err =
        confirm_create(&created, &submitted, &renumbered).expect_err("wrong number must fail");
    assert!(err.contains("record number differs"), "{err}");
    let mut wrong_lines = detail.clone();
    wrong_lines.lines[0].debit_minor = 9_999;
    let err =
        confirm_create(&created, &submitted, &wrong_lines).expect_err("wrong lines must fail");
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
        Some(
            "Your role can view this journal but cannot correct it. Correcting needs the finance.write permission."
        )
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
    let err =
        confirm_correction(&edited, &submitted, &wrong_state).expect_err("not draft must fail");
    assert!(err.contains("record is not a draft"), "{err}");
    let mut wrong_status = edited.clone();
    wrong_status.status = "posted".to_owned();
    let err =
        confirm_correction(&wrong_status, &submitted, &detail).expect_err("not draft must fail");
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
    assert_eq!(
        review_line(2, 2, true),
        "All lines reviewed and totals balance. Review marks stay on this device and do not post anything."
    );
    assert_eq!(
        review_line(2, 2, false),
        "All lines reviewed, but totals do not balance yet."
    );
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
        Some(
            "Your role can view this journal but cannot reverse it. Reversing needs the finance.write permission."
        )
    );
    let reversed = journal_detail("reversed");
    assert_eq!(
        reverse_note(&reversed).as_deref(),
        Some("This journal was already reversed.")
    );
    let draft_detail = journal_detail("draft");
    assert_eq!(
        reverse_note(&draft_detail).as_deref(),
        Some("Only posted journals can be reversed here.")
    );
    let periods = vec![open_period()];
    let draft =
        build_reverse(&detail, &periods, " period-2 ", "2026-02-01", "  ").expect("reverse draft");
    assert_eq!(draft.journal_id, "j1");
    assert_eq!(draft.expected_version, 3);
    assert_eq!(draft.memo, None);
    assert_eq!(draft.debit_minor, 10_000);
    let with_memo = build_reverse(&detail, &periods, "period-2", "2026-02-15", " Correction ")
        .expect("reverse draft with memo");
    assert_eq!(with_memo.memo.as_deref(), Some("Correction"));
    let early = build_reverse(&detail, &periods, "period-2", "2026-01-10", "")
        .expect_err("date before original must fail");
    assert!(
        early.contains("cannot be before the original entry date"),
        "{early}"
    );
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
    assert_eq!(
        confirm_reverse(&reversed, &draft, &original, &reversal),
        Ok(())
    );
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
        Some(
            "Your role can view this journal but cannot post it. Posting needs the finance.write and finance.approve permissions."
        )
    );
    let err = build_post(&writer_only).expect_err("writer only must fail");
    assert!(err.contains("cannot post it"), "{err}");
    let posted_detail = journal_detail("posted");
    assert_eq!(
        post_note(&posted_detail).as_deref(),
        Some("This journal is already posted.")
    );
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

#[test]
fn post_period_block_mirrors_owner_closed_period_refusal() {
    fn period(id: &str, state: &str, start: &str, end: &str) -> PeriodRef {
        PeriodRef {
            id: id.to_owned(),
            name: format!("Period {id}"),
            start_date: start.to_owned(),
            end_date: end.to_owned(),
            state: state.to_owned(),
        }
    }
    let detail = journal_detail("draft");
    let open = vec![period("period-1", "open", "2026-01-01", "2026-01-31")];
    assert_eq!(post_period_block(&detail, &open), None);
    let closed_own = vec![period("period-1", "closed", "2026-01-01", "2026-01-31")];
    let blocked = post_period_block(&detail, &closed_own).expect("own closed period must block");
    assert!(blocked.contains("closed"), "{blocked}");
    assert!(blocked.contains("reopen"), "{blocked}");
    let closing_own = vec![period("period-1", "closing", "2026-01-01", "2026-01-31")];
    let blocked = post_period_block(&detail, &closing_own).expect("own closing period must block");
    assert!(blocked.contains("closing"), "{blocked}");
    let covered = vec![
        period("period-1", "open", "2026-01-01", "2026-01-31"),
        period("period-9", "closed", "2026-01-10", "2026-01-20"),
    ];
    let blocked = post_period_block(&detail, &covered).expect("closed cover must block");
    assert!(blocked.contains("covered by a closed"), "{blocked}");
    let outside = vec![period("period-1", "open", "2026-02-01", "2026-02-28")];
    let blocked = post_period_block(&detail, &outside).expect("outside bounds must block");
    assert!(blocked.contains("outside its open period"), "{blocked}");
    let missing = vec![period("period-2", "open", "2026-01-01", "2026-01-31")];
    let blocked = post_period_block(&detail, &missing).expect("unlisted period must block");
    assert!(blocked.contains("not found"), "{blocked}");
    assert!(!blocked.contains("reopen the period"), "{blocked}");
    assert!(!blocked.contains("is not open"), "{blocked}");
    let mut unknown_period = journal_detail("draft");
    unknown_period.period_id = None;
    let blocked = post_period_block(&unknown_period, &closed_own).expect("closed cover must block");
    assert!(blocked.contains("covered by a closed"), "{blocked}");
    assert_eq!(post_period_block(&unknown_period, &open), None);
    let mut unknown_date = journal_detail("draft");
    unknown_date.entry_date = None;
    assert_eq!(post_period_block(&unknown_date, &closed_own), None);
}

#[test]
fn post_period_block_clears_when_refreshed_period_reopens() {
    fn period(state: &str) -> PeriodRef {
        PeriodRef {
            id: "period-1".to_owned(),
            name: "Period period-1".to_owned(),
            start_date: "2026-01-01".to_owned(),
            end_date: "2026-01-31".to_owned(),
            state: state.to_owned(),
        }
    }
    let detail = journal_detail("draft");
    assert!(post_period_block(&detail, &[period("closed")]).is_some());
    assert_eq!(post_period_block(&detail, &[period("open")]), None);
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
    assert_eq!(
        txn_note(&matched).as_deref(),
        Some("This bank row is already matched.")
    );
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
    let draft = build_reconcile(
        &access_all(),
        &txn,
        &candidates,
        " pay1 ",
        " Statement S-1 checked ",
    )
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
    let draft =
        build_reconcile(&access_all(), &txn, &candidates, "pay1", "evidence").expect("draft");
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
    assert!(approve_note(&no_access).is_some_and(|note| note.contains("cannot approve it")));
    let mut not_independent = refund_detail();
    not_independent.can_approve = false;
    assert_eq!(approve_basis(&not_independent), None);
    assert!(
        approve_note(&not_independent)
            .is_some_and(|note| note.contains("Only a reviewer other than"))
    );
    let mut settled = refund_detail();
    settled.refund.status = "settled".to_owned();
    assert_eq!(
        approve_note(&settled).as_deref(),
        Some("This refund is settled.")
    );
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
    let err =
        build_approve(&detail, "ab", "Acme Co", "123-456").expect_err("short reason must fail");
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
    assert!(
        pay_approve_note(&self_review)
            .is_some_and(|note| note.contains("Only a reviewer other than the payment creator"))
    );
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
    assert!(
        pay_release_note(&self_release).is_some_and(|note| note.contains("Only a third person"))
    );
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
    let err =
        confirm_pay_decision(&decided, &draft, &detail).expect_err("status mismatch must fail");
    assert!(err.contains("status differs"), "{err}");
    let mut wrong_amount = found.clone();
    wrong_amount.payment.amount_minor = 24_000;
    let err = confirm_pay_decision(&decided, &draft, &wrong_amount)
        .expect_err("amount mismatch must fail");
    assert!(err.contains("amount differs"), "{err}");
}

fn book_sample() -> BookWorkspace {
    BookWorkspace {
        rules: vec![
            BookRule {
                id: "rule-1".to_owned(),
                primary_chart_id: "chart-1".to_owned(),
                secondary_chart_id: "chart-2".to_owned(),
                primary_name: "Main".to_owned(),
                secondary_name: "Second".to_owned(),
                effective_date: "2026-01-01".to_owned(),
                status: "approved".to_owned(),
                version: 2,
            },
            BookRule {
                id: "rule-2".to_owned(),
                primary_chart_id: "chart-1".to_owned(),
                secondary_chart_id: "chart-3".to_owned(),
                primary_name: "Main".to_owned(),
                secondary_name: "Tax".to_owned(),
                effective_date: "2026-02-01".to_owned(),
                status: "draft".to_owned(),
                version: 1,
            },
        ],
        mappings: vec![
            BookMapping {
                rule_id: "rule-1".to_owned(),
                primary_account_id: "acct-1".to_owned(),
                secondary_account_id: "acct-2".to_owned(),
            },
            BookMapping {
                rule_id: "rule-1".to_owned(),
                primary_account_id: "acct-3".to_owned(),
                secondary_account_id: "acct-4".to_owned(),
            },
            BookMapping {
                rule_id: "rule-2".to_owned(),
                primary_account_id: "acct-1".to_owned(),
                secondary_account_id: "acct-5".to_owned(),
            },
        ],
        definitions: vec![DimensionDefinition {
            id: "dim-1".to_owned(),
            code: "region".to_owned(),
            name: "Region".to_owned(),
            required: true,
            status: "active".to_owned(),
            version: 1,
        }],
        values: vec![DimensionValue {
            id: "val-1".to_owned(),
            dimension_id: "dim-1".to_owned(),
            code: "north".to_owned(),
            name: "North".to_owned(),
            status: "active".to_owned(),
            version: 1,
        }],
        charts: vec![
            BookChart {
                id: "chart-1".to_owned(),
                name: "Main".to_owned(),
                base_currency: "THB".to_owned(),
            },
            BookChart {
                id: "chart-2".to_owned(),
                name: "Second".to_owned(),
                base_currency: "THB".to_owned(),
            },
        ],
        accounts: vec![
            BookAccount {
                id: "acct-1".to_owned(),
                chart_id: "chart-1".to_owned(),
                code: "1000".to_owned(),
                name: "Cash".to_owned(),
            },
            BookAccount {
                id: "acct-2".to_owned(),
                chart_id: "chart-2".to_owned(),
                code: "1000".to_owned(),
                name: "Cash".to_owned(),
            },
        ],
        periods: vec![BookPeriod {
            id: "per-1".to_owned(),
            name: "2026-01".to_owned(),
            start_date: "2026-01-01".to_owned(),
            end_date: "2026-01-31".to_owned(),
        }],
        access: Access {
            read: true,
            write: false,
            approve: false,
            pay: false,
            role: Some("viewer".to_owned()),
        },
    }
}

fn book_body() -> String {
    r#"{"data":{"definitions":[{"id":"dim-1","code":"region","name":"Region","required":1,"status":"active","version":1}],"values":[{"id":"val-1","dimension_id":"dim-1","code":"north","name":"North","status":"active","version":1}],"rules":[{"id":"rule-1","primary_chart_id":"chart-1","secondary_chart_id":"chart-2","primary_name":"Main","secondary_name":"Second","effective_date":"2026-01-01","status":"approved","version":2}],"mappings":[{"rule_id":"rule-1","primary_account_id":"acct-1","secondary_account_id":"acct-2"}],"charts":[{"id":"chart-1","name":"Main","base_currency":"THB"},{"id":"chart-2","name":"Second","base_currency":"THB"}],"accounts":[{"id":"acct-1","chart_id":"chart-1","code":"1000","name":"Cash"},{"id":"acct-2","chart_id":"chart-2","code":"1000","name":"Cash"}],"periods":[{"id":"per-1","name":"2026-01","start_date":"2026-01-01","end_date":"2026-01-31"}]},"context":{"role":"viewer","permissions":["finance.read"]}}"#
        .to_owned()
}

#[test]
fn http_get_book_workspace_request_shape_and_parse() {
    let rec = Rec::new(200, &book_body());
    let port = http(rec.clone());
    let workspace = run(port.get_book_workspace()).expect("book workspace");
    assert_eq!(workspace.rules.len(), 1);
    assert_eq!(workspace.rules[0].id, "rule-1");
    assert_eq!(workspace.rules[0].primary_name, "Main");
    assert_eq!(workspace.rules[0].secondary_name, "Second");
    assert_eq!(workspace.rules[0].status, "approved");
    assert_eq!(workspace.mappings.len(), 1);
    assert_eq!(workspace.mappings[0].secondary_account_id, "acct-2");
    assert_eq!(workspace.charts.len(), 2);
    assert_eq!(workspace.accounts.len(), 2);
    assert_eq!(workspace.periods.len(), 1);
    assert!(workspace.definitions[0].required);
    assert_eq!(workspace.values[0].code, "north");
    assert!(workspace.access.read && !workspace.access.can_write());
    assert_eq!(workspace.access.role.as_deref(), Some("viewer"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/book-mappings"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_get_book_workspace_malformed_denied_and_down() {
    let same_chart = book_body().replace(
        r#""secondary_chart_id":"chart-2""#,
        r#""secondary_chart_id":"chart-1""#,
    );
    let malformed = http(Rec::new(200, &same_chart));
    let err = run(malformed.get_book_workspace()).expect_err("same chart must fail");
    assert!(matches!(err, FinanceError::Unavailable(_)), "{err}");
    let missing_section = http(Rec::new(
        200,
        r#"{"data":{"rules":[],"mappings":[]},"context":{"permissions":["finance.read"]}}"#,
    ));
    let err = run(missing_section.get_book_workspace()).expect_err("missing section must fail");
    assert!(matches!(err, FinanceError::Unavailable(_)), "{err}");
    let denied = http(Rec::new(
        403,
        r#"{"error":{"code":"PACKAGE_REQUIRED","message":"An accounting product is required."}}"#,
    ));
    assert_eq!(
        run(denied.get_book_workspace()).expect_err("denied must fail"),
        FinanceError::Forbidden("An accounting product is required.".to_owned())
    );
    let signed_out = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHORIZED","message":"Sign in required."}}"#,
    ));
    assert_eq!(
        run(signed_out.get_book_workspace()).expect_err("signed out must fail"),
        FinanceError::Unauthorized
    );
    let down = http(Rec::down("connection refused"));
    let err = run(down.get_book_workspace()).expect_err("transport failure must fail");
    assert!(matches!(err, FinanceError::Unavailable(_)), "{err}");
}

#[test]
fn book_helpers_rows_counts_labels_and_summary() {
    let workspace = book_sample();
    let row = book_rule_row(&workspace, &workspace.rules[0]);
    assert_eq!(row.id, "rule-1");
    assert_eq!(row.title, "Main → Second");
    assert_eq!(row.sub, "2026-01-01 · approved");
    assert_eq!(row.amount, "2 mappings");
    let single = book_rule_row(&workspace, &workspace.rules[1]);
    assert_eq!(single.title, "Main → Tax");
    assert_eq!(single.amount, "1 mapping");
    let rows = book_rows(&workspace);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1].id, "rule-2");
    assert_eq!(mapping_count(&workspace, "rule-1"), 2);
    assert_eq!(mapping_count(&workspace, "rule-2"), 1);
    assert_eq!(mapping_count(&workspace, "gone"), 0);
    let found: Vec<&str> = mappings_for(&workspace, "rule-1")
        .iter()
        .map(|mapping| mapping.secondary_account_id.as_str())
        .collect();
    assert_eq!(found, vec!["acct-2", "acct-4"]);
    assert!(mappings_for(&workspace, "gone").is_empty());
    assert_eq!(book_account_label(&workspace, "acct-1"), "1000 · Cash");
    assert_eq!(book_account_label(&workspace, "acct-9"), "acct-9");
    assert_eq!(
        book_summary(&workspace),
        "2 charts · 2 accounts · 1 open periods · 1 dimensions · 1 dimension values"
    );
}

#[test]
fn books_tab_round_trips() {
    assert_eq!(FinanceTab::Books.id(), "books");
    assert_eq!(FinanceTab::Books.label(), "Books");
    assert_eq!(finance_tab("books"), Some(FinanceTab::Books));
    assert!(FinanceTab::ALL.contains(&FinanceTab::Books));
    assert_eq!(finance_tab("book"), None);
}

#[test]
fn mock_default_book_workspace_is_unavailable() {
    let mock = Mock::sample();
    let err = run(mock.get_book_workspace()).expect_err("book default must fail");
    assert!(matches!(err, FinanceError::Unavailable(_)));
}

fn book_input() -> BookRulePrepareInput {
    BookRulePrepareInput {
        primary_chart_id: "chart-1".to_owned(),
        secondary_chart_id: "chart-2".to_owned(),
        effective_date: "2026-03-01".to_owned(),
        opening_period_id: "per-1".to_owned(),
        reason: "  Open the secondary book.  ".to_owned(),
        mappings: vec![
            BookRuleMappingInput {
                primary_account_id: "acct-1".to_owned(),
                secondary_account_id: "acct-2".to_owned(),
            },
            BookRuleMappingInput {
                primary_account_id: "acct-3".to_owned(),
                secondary_account_id: "acct-4".to_owned(),
            },
        ],
    }
}

fn writer_book() -> BookWorkspace {
    let mut workspace = book_sample();
    workspace.accounts.push(BookAccount {
        id: "acct-3".to_owned(),
        chart_id: "chart-1".to_owned(),
        code: "1001".to_owned(),
        name: "Petty cash".to_owned(),
    });
    workspace.accounts.push(BookAccount {
        id: "acct-4".to_owned(),
        chart_id: "chart-2".to_owned(),
        code: "1001".to_owned(),
        name: "Petty cash".to_owned(),
    });
    workspace.access = Access {
        read: true,
        write: true,
        approve: true,
        pay: false,
        role: Some("accountant".to_owned()),
    };
    workspace
}

#[test]
fn http_create_book_rule_posts_exact_shape() {
    let rec = PostRec::new(
        201,
        r#"{"data":{"id":"rule-9","status":"draft","version":1,"openingHash":"hash-9","opening":[{"accountId":"acct-1","dimensions":"{}","minor":0},{"accountId":"acct-3","dimensions":"{}","minor":1250}]},"context":{}}"#,
    );
    let port = HttpFinancePort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
        .with_context(ctx());
    let key = erpx_finance_product_ui::port::book_prepare_key("0123456789abcdef0123456789abcdef")
        .expect("key");
    let prepared = run(port.create_book_rule(&book_input(), &key)).expect("prepared");
    assert_eq!(prepared.id, "rule-9");
    assert_eq!(prepared.status, "draft");
    assert_eq!(prepared.version, 1);
    assert_eq!(prepared.opening_hash, "hash-9");
    assert_eq!(prepared.opening.len(), 2);
    assert_eq!(prepared.opening[1].minor, 1250);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/book-mappings"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    let sent: serde_json::Value =
        serde_json::from_str(calls[0].0.strip_prefix("POST ").expect("post body"))
            .expect("sent json");
    assert_eq!(sent["primaryChartId"], "chart-1");
    assert_eq!(sent["secondaryChartId"], "chart-2");
    assert_eq!(sent["effectiveDate"], "2026-03-01");
    assert_eq!(sent["openingPeriodId"], "per-1");
    assert_eq!(sent["reason"], "Open the secondary book.");
    assert_eq!(sent["mappings"].as_array().expect("mappings").len(), 2);
    assert_eq!(sent["mappings"][1]["primaryAccountId"], "acct-3");
    assert_eq!(sent["mappings"][1]["secondaryAccountId"], "acct-4");
}

#[test]
fn http_create_book_rule_validation_denied_and_replay() {
    let rec = PostRec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
    );
    let port = HttpFinancePort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
        .with_context(ctx());
    let key = erpx_finance_product_ui::port::book_prepare_key("0123456789abcdef0123456789abcdef")
        .expect("key");
    let mut one_mapping = book_input();
    one_mapping.mappings.pop();
    let err = run(port.create_book_rule(&one_mapping, &key)).expect_err("one mapping must fail");
    assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
    let mut dup = book_input();
    dup.mappings[1].primary_account_id = "acct-1".to_owned();
    let err = run(port.create_book_rule(&dup, &key)).expect_err("duplicate primary must fail");
    assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
    let mut bad_date = book_input();
    bad_date.effective_date = "2026-02-30".to_owned();
    let err = run(port.create_book_rule(&bad_date, &key)).expect_err("bad date must fail");
    assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
    let mut short_reason = book_input();
    short_reason.reason = "no".to_owned();
    let err = run(port.create_book_rule(&short_reason, &key)).expect_err("short reason must fail");
    assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
    let err = run(port.create_book_rule(&book_input(), "bad")).expect_err("bad key must fail");
    assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
    assert!(rec.calls().is_empty());
    let err = run(port.create_book_rule(&book_input(), &key)).expect_err("denied must fail");
    assert_eq!(
        err,
        FinanceError::Forbidden("Your selected role does not grant this permission.".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        erpx_finance_product_ui::port::book_prepare_key("0123456789abcdef0123456789abcdef"),
        Some(key.clone())
    );
    assert_ne!(
        erpx_finance_product_ui::port::book_prepare_key("fedcba9876543210fedcba9876543210")
            .expect("other key"),
        key
    );
    assert!(erpx_finance_product_ui::port::book_prepare_key("short").is_none());
}

#[test]
fn http_approve_book_rule_posts_exact_shape() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"rule-2","status":"approved","version":2},"context":{}}"#,
    );
    let port = HttpFinancePort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
        .with_context(ctx());
    let key =
        erpx_finance_product_ui::port::book_decision_key(true, "0123456789abcdef0123456789abcdef")
            .expect("key");
    let decided = run(port.approve_book_rule("rule-2", 1, "  Reviewed the opening.  ", &key))
        .expect("approved");
    assert_eq!(decided.status, "approved");
    assert_eq!(decided.version, 2);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/book-mappings/rule-2/approve"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    let sent: serde_json::Value =
        serde_json::from_str(calls[0].0.strip_prefix("POST ").expect("post body"))
            .expect("sent json");
    assert_eq!(sent["expectedVersion"], 1);
    assert_eq!(sent["reason"], "Reviewed the opening.");
}

#[test]
fn http_reject_book_rule_posts_and_replays_identically() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"rule-2","status":"rejected","version":2},"context":{}}"#,
    );
    let port = HttpFinancePort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
        .with_context(ctx());
    let key =
        erpx_finance_product_ui::port::book_decision_key(false, "fedcba9876543210fedcba9876543210")
            .expect("key");
    let first = run(port.reject_book_rule("rule-2", 1, "Opening does not balance", &key))
        .expect("rejected");
    let replay = run(port.reject_book_rule("rule-2", 1, "Opening does not balance", &key))
        .expect("replay returns the stored decision");
    assert_eq!(first, replay);
    assert_eq!(first.status, "rejected");
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/book-mappings/rule-2/reject"
    );
    assert_ne!(
        erpx_finance_product_ui::port::book_decision_key(true, "fedcba9876543210fedcba9876543210")
            .expect("approve key"),
        key
    );
    assert!(erpx_finance_product_ui::port::book_decision_key(true, "short").is_none());
}

#[test]
fn http_book_decision_denied_validation_and_malformed_receipts() {
    let denied = PostRec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
    );
    let port = HttpFinancePort::new("http://127.0.0.1:4100", "acme", Vec::new(), denied.clone())
        .with_context(ctx());
    let key =
        erpx_finance_product_ui::port::book_decision_key(true, "0123456789abcdef0123456789abcdef")
            .expect("key");
    let err = run(port.approve_book_rule("rule-2", 1, "Reviewed the opening", &key))
        .expect_err("denied must fail");
    assert_eq!(
        err,
        FinanceError::Forbidden("Your selected role does not grant this permission.".to_owned())
    );
    assert_eq!(denied.calls().len(), 1);
    let err = run(port.approve_book_rule("rule-2", 1, "   ", &key)).expect_err("blank reason");
    assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
    let err = run(port.approve_book_rule("rule-2", 0, "Reviewed the opening", &key))
        .expect_err("zero version");
    assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
    let err = run(port.reject_book_rule("rule-2", 1, "Reviewed the opening", "bad"))
        .expect_err("bad key");
    assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
    assert_eq!(denied.calls().len(), 1);
    for body in [
        r#"{"data":{"id":"rule-9","status":"approved","version":2},"context":{}}"#,
        r#"{"data":{"id":"rule-2","status":"rejected","version":2},"context":{}}"#,
        r#"{"data":{"id":"rule-2","status":"approved","version":3},"context":{}}"#,
        r#"{"data":{"id":"rule-2","status":"approved"},"context":{}}"#,
    ] {
        let rec = PostRec::new(200, body);
        let port = HttpFinancePort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
            .with_context(ctx());
        let err = run(port.approve_book_rule("rule-2", 1, "Reviewed the opening", &key))
            .expect_err("malformed receipt must fail closed");
        assert!(
            matches!(err, FinanceError::Unavailable(_)),
            "{err} for {body}"
        );
    }
    let rec = PostRec::new(
        201,
        r#"{"data":{"id":"rule-9","status":"approved","version":1,"openingHash":"h","opening":[]},"context":{}}"#,
    );
    let port = HttpFinancePort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
        .with_context(ctx());
    let pkey = erpx_finance_product_ui::port::book_prepare_key("0123456789abcdef0123456789abcdef")
        .expect("key");
    let err = run(port.create_book_rule(&book_input(), &pkey))
        .expect_err("non-draft prepare receipt must fail closed");
    assert!(matches!(err, FinanceError::Unavailable(_)), "{err}");
}

#[test]
fn book_decision_gating_build_notice_and_confirm() {
    let workspace = writer_book();
    let draft_rule = &workspace.rules[1];
    assert!(can_decide_book(draft_rule, &workspace.access));
    assert_eq!(book_decide_note(draft_rule, &workspace.access), None);
    let viewer = Access {
        read: true,
        write: true,
        approve: false,
        pay: false,
        role: Some("preparer".to_owned()),
    };
    assert!(!can_decide_book(draft_rule, &viewer));
    let note = book_decide_note(draft_rule, &viewer).expect("viewer note");
    assert!(note.contains("finance.approve"), "{note}");
    let approved_rule = &workspace.rules[0];
    assert!(!can_decide_book(approved_rule, &workspace.access));
    assert!(
        book_decide_note(approved_rule, &workspace.access)
            .expect("approved note")
            .contains("already approved")
    );
    assert!(build_book_decision(draft_rule, &viewer, true, "Reviewed the opening").is_err());
    assert!(build_book_decision(draft_rule, &workspace.access, true, "no").is_err());
    let draft = build_book_decision(
        draft_rule,
        &workspace.access,
        true,
        "  Reviewed the opening.  ",
    )
    .expect("draft");
    assert_eq!(draft.expected_version, 1);
    assert_eq!(draft.reason, "Reviewed the opening.");
    let decided = DecidedBookRule {
        id: "rule-2".to_owned(),
        status: "approved".to_owned(),
        version: 2,
    };
    assert!(book_decision_notice(&decided, &draft).contains("approved"));
    let mut after = workspace.clone();
    after.rules[1].status = "approved".to_owned();
    after.rules[1].version = 2;
    assert!(confirm_book_decision(&decided, &draft, &after).is_ok());
    assert!(confirm_book_decision(&decided, &draft, &workspace).is_err());
    let wrong = DecidedBookRule {
        id: "rule-9".to_owned(),
        ..decided.clone()
    };
    assert!(confirm_book_decision(&wrong, &draft, &after).is_err());
}

#[test]
fn book_prepare_build_gates_notice_and_confirm() {
    let mut workspace = writer_book();
    let pairs = vec![
        ("acct-1".to_owned(), "acct-2".to_owned()),
        ("acct-3".to_owned(), "acct-4".to_owned()),
    ];
    let draft = build_book_prepare(
        &workspace,
        "chart-1",
        "chart-2",
        "2026-03-01",
        "per-1",
        "  Open the secondary book.  ",
        &pairs,
    )
    .expect("draft");
    assert_eq!(draft.primary_name, "Main");
    assert_eq!(draft.secondary_name, "Second");
    assert_eq!(draft.input.reason, "Open the secondary book.");
    assert_eq!(draft.input.mappings.len(), 2);
    assert!(
        build_book_prepare(
            &workspace,
            "chart-1",
            "chart-1",
            "2026-03-01",
            "per-1",
            "Open the book",
            &pairs,
        )
        .is_err()
    );
    assert!(
        build_book_prepare(
            &workspace,
            "chart-1",
            "chart-2",
            "2026-03-01",
            "per-1",
            "Open the book",
            &[
                ("acct-2".to_owned(), "acct-2".to_owned()),
                ("acct-3".to_owned(), "acct-4".to_owned())
            ],
        )
        .is_err()
    );
    assert!(
        build_book_prepare(
            &workspace,
            "chart-1",
            "chart-2",
            "2026-02-30",
            "per-1",
            "Open the book",
            &pairs,
        )
        .is_err()
    );
    assert!(
        build_book_prepare(
            &workspace,
            "chart-1",
            "chart-2",
            "2026-03-01",
            "per-9",
            "Open the book",
            &pairs,
        )
        .is_err()
    );
    workspace.access.write = false;
    assert!(
        book_write_note(&workspace.access)
            .expect("write note")
            .contains("finance.write")
    );
    assert!(
        build_book_prepare(
            &workspace,
            "chart-1",
            "chart-2",
            "2026-03-01",
            "per-1",
            "Open the book",
            &pairs,
        )
        .is_err()
    );
    workspace.access.write = true;
    let prepared = PreparedBookRule {
        id: "rule-9".to_owned(),
        status: "draft".to_owned(),
        version: 1,
        opening_hash: "hash-9".to_owned(),
        opening: Vec::new(),
    };
    assert!(book_prepare_notice(&prepared, &draft).contains("prepared"));
    let mut after = workspace.clone();
    after.rules.push(BookRule {
        id: "rule-9".to_owned(),
        primary_chart_id: "chart-1".to_owned(),
        secondary_chart_id: "chart-2".to_owned(),
        primary_name: "Main".to_owned(),
        secondary_name: "Second".to_owned(),
        effective_date: "2026-03-01".to_owned(),
        status: "draft".to_owned(),
        version: 1,
    });
    after.mappings.push(BookMapping {
        rule_id: "rule-9".to_owned(),
        primary_account_id: "acct-1".to_owned(),
        secondary_account_id: "acct-2".to_owned(),
    });
    assert!(confirm_book_prepare(&prepared, &draft, &after).is_err());
    after.mappings.push(BookMapping {
        rule_id: "rule-9".to_owned(),
        primary_account_id: "acct-3".to_owned(),
        secondary_account_id: "acct-4".to_owned(),
    });
    assert!(confirm_book_prepare(&prepared, &draft, &after).is_ok());
    assert!(confirm_book_prepare(&prepared, &draft, &workspace).is_err());
}

#[test]
fn mock_default_book_writes_are_unavailable() {
    let mock = Mock::sample();
    let err = run(mock.create_book_rule(&book_input(), "any-key-at-all"))
        .expect_err("create default must fail");
    assert!(matches!(err, FinanceError::Unavailable(_)));
    let err = run(mock.approve_book_rule("rule-2", 1, "Reviewed the opening", "any-key-at-all"))
        .expect_err("approve default must fail");
    assert!(matches!(err, FinanceError::Unavailable(_)));
    let err = run(mock.reject_book_rule("rule-2", 1, "Reviewed the opening", "any-key-at-all"))
        .expect_err("reject default must fail");
    assert!(matches!(err, FinanceError::Unavailable(_)));
}

fn due_sample() -> DueDraftPage {
    DueDraftPage {
        items: vec![
            DueDraft {
                id: "draft-1".to_owned(),
                kind: "billing".to_owned(),
                source_id: "contract-1".to_owned(),
                run_on: "2026-03-05".to_owned(),
                status: "scheduled".to_owned(),
                version: 1,
                reason: "Quarter billing run".to_owned(),
            },
            DueDraft {
                id: "draft-2".to_owned(),
                kind: "recognition".to_owned(),
                source_id: "run-9".to_owned(),
                run_on: "2026-03-01".to_owned(),
                status: "blocked".to_owned(),
                version: 2,
                reason: "Waiting for source".to_owned(),
            },
            DueDraft {
                id: "draft-3".to_owned(),
                kind: "asset_depreciation".to_owned(),
                source_id: "policy-7".to_owned(),
                run_on: "2026-02-15".to_owned(),
                status: "cancelled".to_owned(),
                version: 3,
                reason: "Superseded schedule".to_owned(),
            },
        ],
        access: Access {
            read: true,
            write: true,
            approve: false,
            pay: false,
            role: Some("writer".to_owned()),
        },
    }
}

fn due_body() -> String {
    r#"{"data":[{"id":"draft-1","kind":"billing","source_id":"contract-1","run_on":"2026-03-05","status":"scheduled","version":1,"reason":"Quarter billing run"},{"id":"draft-2","kind":"recognition","source_id":"run-9","run_on":"2026-03-01","status":"blocked","version":2,"reason":"Waiting for source"}]}"#
        .to_owned()
}

#[test]
fn http_list_due_drafts_request_shape_and_parse() {
    let rec = Rec::new(200, &due_body());
    let port = http(rec.clone());
    let page = run(port.list_due_drafts()).expect("due drafts");
    assert_eq!(page.items.len(), 2);
    assert_eq!(page.items[0].id, "draft-1");
    assert_eq!(page.items[0].kind, "billing");
    assert_eq!(page.items[0].source_id, "contract-1");
    assert_eq!(page.items[0].run_on, "2026-03-05");
    assert_eq!(page.items[0].status, "scheduled");
    assert_eq!(page.items[0].version, 1);
    assert_eq!(page.items[0].reason, "Quarter billing run");
    assert_eq!(page.items[1].kind, "recognition");
    assert_eq!(page.items[1].status, "blocked");
    assert_eq!(page.items[1].version, 2);
    assert_eq!(page.access, Access::none());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/due-drafts"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_list_due_drafts_malformed_denied_and_down() {
    let bad_kind = due_body().replace(r#""kind":"billing""#, r#""kind":"mystery""#);
    let malformed = http(Rec::new(200, &bad_kind));
    let err = run(malformed.list_due_drafts()).expect_err("unknown kind must fail");
    assert!(matches!(err, FinanceError::Unavailable(_)), "{err}");
    let no_version = due_body().replace(r#","version":1"#, "");
    let malformed = http(Rec::new(200, &no_version));
    let err = run(malformed.list_due_drafts()).expect_err("missing version must fail");
    assert!(matches!(err, FinanceError::Unavailable(_)), "{err}");
    let bad_date = due_body().replace("2026-03-05", "2026-02-30");
    let malformed = http(Rec::new(200, &bad_date));
    let err = run(malformed.list_due_drafts()).expect_err("invalid run date must fail");
    assert!(matches!(err, FinanceError::Unavailable(_)), "{err}");
    let denied = http(Rec::new(
        403,
        r#"{"error":{"code":"PACKAGE_REQUIRED","message":"An accounting product is required."}}"#,
    ));
    assert_eq!(
        run(denied.list_due_drafts()).expect_err("denied must fail"),
        FinanceError::Forbidden("An accounting product is required.".to_owned())
    );
    let signed_out = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHORIZED","message":"Sign in required."}}"#,
    ));
    assert_eq!(
        run(signed_out.list_due_drafts()).expect_err("signed out must fail"),
        FinanceError::Unauthorized
    );
    let down = http(Rec::down("connection refused"));
    let err = run(down.list_due_drafts()).expect_err("transport failure must fail");
    assert!(matches!(err, FinanceError::Unavailable(_)), "{err}");
}

#[test]
fn due_helpers_rows_summary_and_labels() {
    let page = due_sample();
    let row = due_row(&page.items[0]);
    assert_eq!(row.id, "draft-1");
    assert_eq!(row.title, "Billing");
    assert_eq!(row.sub, "2026-03-05 · scheduled");
    assert_eq!(row.amount, "contract-1");
    let rows = due_rows(&page);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[1].title, "Recognition");
    assert_eq!(rows[1].sub, "2026-03-01 · blocked");
    assert_eq!(rows[2].title, "Asset depreciation");
    assert_eq!(due_kind_label("instrument_payment"), "Instrument payment");
    assert_eq!(due_kind_label("mystery"), "mystery");
    assert_eq!(due_summary(&page), "3 due drafts · 1 scheduled · 1 blocked");
}

#[test]
fn due_tab_round_trips() {
    assert_eq!(FinanceTab::DueDrafts.id(), "due-drafts");
    assert_eq!(FinanceTab::DueDrafts.label(), "Due drafts");
    assert_eq!(finance_tab("due-drafts"), Some(FinanceTab::DueDrafts));
    assert_eq!(finance_tab("due_drafts"), None);
    assert_eq!(FinanceTab::ALL.len(), 26);
}

#[test]
fn mock_default_due_drafts_are_unavailable() {
    let mock = Mock::sample();
    let err = run(mock.list_due_drafts()).expect_err("list default must fail");
    assert!(matches!(err, FinanceError::Unavailable(_)));
    let input = DueDraftScheduleInput {
        kind: "billing".to_owned(),
        source_id: "contract-1".to_owned(),
        run_on: "2026-04-01".to_owned(),
        input_json: "{}".to_owned(),
        reason: "Quarter billing run".to_owned(),
    };
    let err = run(mock.schedule_due_draft(&input, "any-key-at-all"))
        .expect_err("schedule default must fail");
    assert!(matches!(err, FinanceError::Unavailable(_)));
    let err = run(mock.retry_due_draft("draft-1", 1, "Retry the draft", "any-key-at-all"))
        .expect_err("retry default must fail");
    assert!(matches!(err, FinanceError::Unavailable(_)));
    let err = run(mock.cancel_due_draft("draft-1", 1, "Cancel the draft", "any-key-at-all"))
        .expect_err("cancel default must fail");
    assert!(matches!(err, FinanceError::Unavailable(_)));
}

fn due_input() -> DueDraftScheduleInput {
    DueDraftScheduleInput {
        kind: "recognition".to_owned(),
        source_id: "run-9".to_owned(),
        run_on: "2026-04-01".to_owned(),
        input_json: r#"{"billingRunId":"run-9","expectedVersion":4}"#.to_owned(),
        reason: "  Schedule recognition run.  ".to_owned(),
    }
}

#[test]
fn http_schedule_due_draft_posts_exact_shape() {
    let rec = PostRec::new(
        201,
        r#"{"data":{"id":"finance-due-key-1","status":"scheduled","version":1}}"#,
    );
    let port = HttpFinancePort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
        .with_context(ctx());
    let key = erpx_finance_product_ui::port::due_schedule_key("0123456789abcdef0123456789abcdef")
        .expect("key");
    let scheduled = run(port.schedule_due_draft(&due_input(), &key)).expect("scheduled");
    assert_eq!(scheduled.id, "finance-due-key-1");
    assert_eq!(scheduled.status, "scheduled");
    assert_eq!(scheduled.version, 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/due-drafts"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    let sent: serde_json::Value =
        serde_json::from_str(calls[0].0.strip_prefix("POST ").expect("post body"))
            .expect("sent json");
    assert_eq!(sent["kind"], "recognition");
    assert_eq!(sent["sourceId"], "run-9");
    assert_eq!(sent["runOn"], "2026-04-01");
    assert_eq!(sent["reason"], "Schedule recognition run.");
    assert_eq!(sent["input"]["billingRunId"], "run-9");
    assert_eq!(sent["input"]["expectedVersion"], 4);
}

#[test]
fn http_schedule_due_draft_validation_denied_and_replay() {
    let rec = PostRec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
    );
    let port = HttpFinancePort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
        .with_context(ctx());
    let key = erpx_finance_product_ui::port::due_schedule_key("0123456789abcdef0123456789abcdef")
        .expect("key");
    let mut bad_kind = due_input();
    bad_kind.kind = "mystery".to_owned();
    let err = run(port.schedule_due_draft(&bad_kind, &key)).expect_err("bad kind must fail");
    assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
    let mut no_source = due_input();
    no_source.source_id = "   ".to_owned();
    let err = run(port.schedule_due_draft(&no_source, &key)).expect_err("empty source must fail");
    assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
    let mut bad_date = due_input();
    bad_date.run_on = "2026-02-30".to_owned();
    let err = run(port.schedule_due_draft(&bad_date, &key)).expect_err("bad date must fail");
    assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
    let mut short_reason = due_input();
    short_reason.reason = "no".to_owned();
    let err =
        run(port.schedule_due_draft(&short_reason, &key)).expect_err("short reason must fail");
    assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
    let mut list_input = due_input();
    list_input.kind = "billing".to_owned();
    list_input.input_json = "[1,2]".to_owned();
    let err =
        run(port.schedule_due_draft(&list_input, &key)).expect_err("non-object input must fail");
    assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
    let mut unbound = due_input();
    unbound.input_json = r#"{"billingRunId":"run-8"}"#.to_owned();
    let err =
        run(port.schedule_due_draft(&unbound, &key)).expect_err("recognition mismatch must fail");
    assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
    let mut bad_version = due_input();
    bad_version.kind = "billing".to_owned();
    bad_version.input_json = r#"{"expectedVersion":0}"#.to_owned();
    let err = run(port.schedule_due_draft(&bad_version, &key))
        .expect_err("zero payload version must fail");
    assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
    let err = run(port.schedule_due_draft(&due_input(), "bad")).expect_err("bad key must fail");
    assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
    assert!(rec.calls().is_empty());
    let err = run(port.schedule_due_draft(&due_input(), &key)).expect_err("denied must fail");
    assert_eq!(
        err,
        FinanceError::Forbidden("Your selected role does not grant this permission.".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    assert_eq!(
        erpx_finance_product_ui::port::due_schedule_key("0123456789abcdef0123456789abcdef"),
        Some(key.clone())
    );
    assert_ne!(
        erpx_finance_product_ui::port::due_schedule_key("fedcba9876543210fedcba9876543210")
            .expect("other key"),
        key
    );
    assert!(erpx_finance_product_ui::port::due_schedule_key("short").is_none());
}

#[test]
fn http_schedule_due_draft_rejects_wrong_receipt() {
    let key = erpx_finance_product_ui::port::due_schedule_key("0123456789abcdef0123456789abcdef")
        .expect("key");
    for body in [
        r#"{"data":{"id":"finance-due-key-1","status":"cancelled","version":1}}"#,
        r#"{"data":{"id":"finance-due-key-1","status":"scheduled","version":2}}"#,
        r#"{"data":{"id":"finance-due-key-1","status":"scheduled"}}"#,
    ] {
        let rec = PostRec::new(201, body);
        let port = HttpFinancePort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
            .with_context(ctx());
        let err = run(port.schedule_due_draft(&due_input(), &key))
            .expect_err("wrong receipt must fail closed");
        assert!(
            matches!(err, FinanceError::Unavailable(_)),
            "{err} for {body}"
        );
    }
}

#[test]
fn http_retry_due_draft_posts_and_replays_identically() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"draft-2","status":"scheduled","version":3}}"#,
    );
    let port = HttpFinancePort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
        .with_context(ctx());
    let key =
        erpx_finance_product_ui::port::due_decision_key(true, "0123456789abcdef0123456789abcdef")
            .expect("key");
    let first = run(port.retry_due_draft("draft-2", 2, "  Source is active again.  ", &key))
        .expect("retried");
    let replay = run(port.retry_due_draft("draft-2", 2, "  Source is active again.  ", &key))
        .expect("replay returns the stored decision");
    assert_eq!(first, replay);
    assert_eq!(first.status, "scheduled");
    assert_eq!(first.version, 3);
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/due-drafts/draft-2/retry"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    let sent: serde_json::Value =
        serde_json::from_str(calls[0].0.strip_prefix("POST ").expect("post body"))
            .expect("sent json");
    assert_eq!(sent["expectedVersion"], 2);
    assert_eq!(sent["reason"], "Source is active again.");
    assert_ne!(
        erpx_finance_product_ui::port::due_decision_key(false, "0123456789abcdef0123456789abcdef")
            .expect("cancel key"),
        key
    );
    assert!(erpx_finance_product_ui::port::due_decision_key(true, "short").is_none());
}

#[test]
fn http_cancel_due_draft_posts_exact_shape() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"draft-1","status":"cancelled","version":2}}"#,
    );
    let port = HttpFinancePort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
        .with_context(ctx());
    let key =
        erpx_finance_product_ui::port::due_decision_key(false, "fedcba9876543210fedcba9876543210")
            .expect("key");
    let decided = run(port.cancel_due_draft("draft-1", 1, "Superseded by a new plan", &key))
        .expect("cancelled");
    assert_eq!(decided.status, "cancelled");
    assert_eq!(decided.version, 2);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/due-drafts/draft-1/cancel"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    let sent: serde_json::Value =
        serde_json::from_str(calls[0].0.strip_prefix("POST ").expect("post body"))
            .expect("sent json");
    assert_eq!(sent["expectedVersion"], 1);
    assert_eq!(sent["reason"], "Superseded by a new plan");
}

#[test]
fn http_due_decision_denied_validation_and_malformed_receipts() {
    let denied = PostRec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
    );
    let port = HttpFinancePort::new("http://127.0.0.1:4100", "acme", Vec::new(), denied.clone())
        .with_context(ctx());
    let key =
        erpx_finance_product_ui::port::due_decision_key(true, "0123456789abcdef0123456789abcdef")
            .expect("key");
    let err = run(port.retry_due_draft("draft-2", 2, "Source is active again", &key))
        .expect_err("denied must fail");
    assert_eq!(
        err,
        FinanceError::Forbidden("Your selected role does not grant this permission.".to_owned())
    );
    assert_eq!(denied.calls().len(), 1);
    let err = run(port.retry_due_draft("draft-2", 2, "   ", &key)).expect_err("blank reason");
    assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
    let err = run(port.retry_due_draft("draft-2", 0, "Source is active again", &key))
        .expect_err("zero version");
    assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
    let err = run(port.cancel_due_draft("draft-2", 2, "Cancel the blocked draft", "bad"))
        .expect_err("bad key");
    assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
    let err =
        run(port.retry_due_draft("  ", 2, "Source is active again", &key)).expect_err("blank id");
    assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
    assert_eq!(denied.calls().len(), 1);
    for body in [
        r#"{"data":{"id":"draft-9","status":"scheduled","version":3}}"#,
        r#"{"data":{"id":"draft-2","status":"cancelled","version":3}}"#,
        r#"{"data":{"id":"draft-2","status":"scheduled","version":4}}"#,
        r#"{"data":{"id":"draft-2","status":"scheduled"}}"#,
    ] {
        let rec = PostRec::new(200, body);
        let port = HttpFinancePort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
            .with_context(ctx());
        let err = run(port.retry_due_draft("draft-2", 2, "Source is active again", &key))
            .expect_err("malformed receipt must fail closed");
        assert!(
            matches!(err, FinanceError::Unavailable(_)),
            "{err} for {body}"
        );
    }
}

#[test]
fn due_decision_gating_build_notice_and_confirm() {
    let page = due_sample();
    let blocked = &page.items[1];
    assert!(can_decide_due(blocked, &page.access));
    assert_eq!(due_decide_note(blocked, &page.access), None);
    let viewer = Access {
        read: true,
        write: false,
        approve: false,
        pay: false,
        role: Some("viewer".to_owned()),
    };
    assert!(!can_decide_due(blocked, &viewer));
    let note = due_decide_note(blocked, &viewer).expect("viewer note");
    assert!(note.contains("finance.write"), "{note}");
    let cancelled = &page.items[2];
    assert!(!can_decide_due(cancelled, &page.access));
    assert!(
        due_decide_note(cancelled, &page.access)
            .expect("cancelled note")
            .contains("cancelled")
    );
    assert!(build_due_decision(blocked, &viewer, true, "Source is active again").is_err());
    assert!(build_due_decision(blocked, &page.access, true, "no").is_err());
    let draft = build_due_decision(blocked, &page.access, true, "  Source is active again.  ")
        .expect("draft");
    assert_eq!(draft.expected_version, 2);
    assert_eq!(draft.reason, "Source is active again.");
    assert!(draft.retry);
    let decided = DecidedDueDraft {
        id: "draft-2".to_owned(),
        status: "scheduled".to_owned(),
        version: 3,
    };
    assert!(due_decision_notice(&decided, &draft).contains("retried"));
    let cancel_draft = build_due_decision(
        &page.items[0],
        &page.access,
        false,
        "Superseded by a new plan",
    )
    .expect("cancel draft");
    let cancelled_decision = DecidedDueDraft {
        id: "draft-1".to_owned(),
        status: "cancelled".to_owned(),
        version: 2,
    };
    assert!(due_decision_notice(&cancelled_decision, &cancel_draft).contains("cancelled"));
    let mut after = page.clone();
    after.items[1].status = "scheduled".to_owned();
    after.items[1].version = 3;
    assert!(confirm_due_decision(&decided, &draft, &after).is_ok());
    assert!(confirm_due_decision(&decided, &draft, &page).is_err());
    let wrong = DecidedDueDraft {
        id: "draft-9".to_owned(),
        ..decided.clone()
    };
    assert!(confirm_due_decision(&wrong, &draft, &after).is_err());
}

#[test]
fn due_schedule_build_gates_notice_and_confirm() {
    let page = due_sample();
    let draft = build_due_schedule(
        &page.access,
        "recognition",
        "  run-9  ",
        "2026-04-01",
        r#"{"billingRunId":"run-9","expectedVersion":4}"#,
        "  Schedule recognition run.  ",
    )
    .expect("draft");
    assert_eq!(draft.kind_label, "Recognition");
    assert_eq!(draft.input.source_id, "run-9");
    assert_eq!(draft.input.reason, "Schedule recognition run.");
    assert!(
        build_due_schedule(
            &page.access,
            "mystery",
            "run-9",
            "2026-04-01",
            "{}",
            "Schedule the run",
        )
        .is_err()
    );
    assert!(
        build_due_schedule(
            &page.access,
            "recognition",
            "run-9",
            "2026-04-01",
            r#"{"billingRunId":"run-8"}"#,
            "Schedule the run",
        )
        .is_err()
    );
    assert!(
        build_due_schedule(
            &page.access,
            "billing",
            "contract-1",
            "2026-04-01",
            "[1,2]",
            "Schedule the run",
        )
        .is_err()
    );
    assert!(
        build_due_schedule(
            &page.access,
            "billing",
            "contract-1",
            "2026-02-30",
            "{}",
            "Schedule the run",
        )
        .is_err()
    );
    let viewer = Access {
        read: true,
        write: false,
        approve: false,
        pay: false,
        role: Some("viewer".to_owned()),
    };
    assert!(
        due_write_note(&viewer)
            .expect("write note")
            .contains("finance.write")
    );
    assert!(
        build_due_schedule(
            &viewer,
            "billing",
            "contract-1",
            "2026-04-01",
            "{}",
            "Schedule the run",
        )
        .is_err()
    );
    let scheduled = ScheduledDueDraft {
        id: "finance-due-key-1".to_owned(),
        status: "scheduled".to_owned(),
        version: 1,
    };
    assert!(due_schedule_notice(&scheduled, &draft).contains("scheduled"));
    let mut after = page.clone();
    after.items.push(DueDraft {
        id: "finance-due-key-1".to_owned(),
        kind: "recognition".to_owned(),
        source_id: "run-9".to_owned(),
        run_on: "2026-04-01".to_owned(),
        status: "scheduled".to_owned(),
        version: 1,
        reason: "Schedule recognition run.".to_owned(),
    });
    assert!(confirm_due_schedule(&scheduled, &draft, &after).is_ok());
    assert!(confirm_due_schedule(&scheduled, &draft, &page).is_err());
    let mut wrong_date = after.clone();
    wrong_date.items[3].run_on = "2026-04-02".to_owned();
    assert!(confirm_due_schedule(&scheduled, &draft, &wrong_date).is_err());
}

fn adjustment_sample() -> BookAdjustmentPage {
    BookAdjustmentPage {
        items: vec![
            BookAdjustment {
                id: "adj-1".to_owned(),
                chart_id: "secondary".to_owned(),
                primary_journal_id: "primary-journal-1".to_owned(),
                source_version: 3,
                status: "draft".to_owned(),
                version: 1,
                journal_id: None,
                reversal_journal_id: None,
                reason: "Correct the secondary projection.".to_owned(),
                source_hash: "hash-1".to_owned(),
            },
            BookAdjustment {
                id: "adj-2".to_owned(),
                chart_id: "secondary".to_owned(),
                primary_journal_id: "primary-journal-2".to_owned(),
                source_version: 2,
                status: "posted".to_owned(),
                version: 2,
                journal_id: Some("journal-9".to_owned()),
                reversal_journal_id: None,
                reason: "Correct the secondary projection.".to_owned(),
                source_hash: "hash-2".to_owned(),
            },
            BookAdjustment {
                id: "adj-3".to_owned(),
                chart_id: "secondary".to_owned(),
                primary_journal_id: "primary-journal-3".to_owned(),
                source_version: 1,
                status: "rejected".to_owned(),
                version: 2,
                journal_id: None,
                reversal_journal_id: None,
                reason: "Projection does not tie out.".to_owned(),
                source_hash: "hash-3".to_owned(),
            },
        ],
        access: Access {
            read: true,
            write: true,
            approve: true,
            pay: false,
            role: Some("approver".to_owned()),
        },
    }
}

fn adjustment_body() -> String {
    r#"{"data":[{"id":"adj-1","chart_id":"secondary","primary_journal_id":"primary-journal-1","source_version":3,"status":"draft","version":1,"journal_id":null,"reversal_journal_id":null,"reason":"Correct the secondary projection.","source_hash":"hash-1"},{"id":"adj-2","chart_id":"secondary","primary_journal_id":"primary-journal-2","source_version":2,"status":"posted","version":2,"journal_id":"journal-9","reversal_journal_id":null,"reason":"Correct the secondary projection.","source_hash":"hash-2"}]}"#
        .to_owned()
}

#[test]
fn http_list_book_adjustments_request_shape_and_parse() {
    let rec = Rec::new(200, &adjustment_body());
    let port = http(rec.clone());
    let page = run(port.list_book_adjustments()).expect("book adjustments");
    assert_eq!(page.items.len(), 2);
    assert_eq!(page.items[0].id, "adj-1");
    assert_eq!(page.items[0].chart_id, "secondary");
    assert_eq!(page.items[0].primary_journal_id, "primary-journal-1");
    assert_eq!(page.items[0].source_version, 3);
    assert_eq!(page.items[0].status, "draft");
    assert_eq!(page.items[0].version, 1);
    assert_eq!(page.items[0].journal_id, None);
    assert_eq!(page.items[0].reversal_journal_id, None);
    assert_eq!(page.items[0].reason, "Correct the secondary projection.");
    assert_eq!(page.items[0].source_hash, "hash-1");
    assert_eq!(page.items[1].status, "posted");
    assert_eq!(page.items[1].journal_id.as_deref(), Some("journal-9"));
    assert_eq!(page.access, Access::none());
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/book-adjustments"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn http_list_book_adjustments_malformed_denied_and_down() {
    let bad_status = adjustment_body().replace(r#""status":"draft""#, r#""status":"pending""#);
    let malformed = http(Rec::new(200, &bad_status));
    let err = run(malformed.list_book_adjustments()).expect_err("unknown status must fail");
    assert!(matches!(err, FinanceError::Unavailable(_)), "{err}");
    let no_version = adjustment_body().replace(r#","version":1"#, "");
    let malformed = http(Rec::new(200, &no_version));
    let err = run(malformed.list_book_adjustments()).expect_err("missing version must fail");
    assert!(matches!(err, FinanceError::Unavailable(_)), "{err}");
    let bad_journal = adjustment_body().replace(r#""journal_id":"journal-9""#, r#""journal_id":9"#);
    let malformed = http(Rec::new(200, &bad_journal));
    let err = run(malformed.list_book_adjustments()).expect_err("numeric journal must fail");
    assert!(matches!(err, FinanceError::Unavailable(_)), "{err}");
    let not_array = http(Rec::new(200, r#"{"data":{"items":[]}}"#));
    let err = run(not_array.list_book_adjustments()).expect_err("object data must fail");
    assert!(matches!(err, FinanceError::Unavailable(_)), "{err}");
    let denied = http(Rec::new(
        403,
        r#"{"error":{"code":"PACKAGE_REQUIRED","message":"An accounting product is required."}}"#,
    ));
    assert_eq!(
        run(denied.list_book_adjustments()).expect_err("denied must fail"),
        FinanceError::Forbidden("An accounting product is required.".to_owned())
    );
    let signed_out = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHORIZED","message":"Sign in required."}}"#,
    ));
    assert_eq!(
        run(signed_out.list_book_adjustments()).expect_err("signed out must fail"),
        FinanceError::Unauthorized
    );
    let down = http(Rec::down("connection refused"));
    let err = run(down.list_book_adjustments()).expect_err("transport failure must fail");
    assert!(matches!(err, FinanceError::Unavailable(_)), "{err}");
}

#[test]
fn adjustment_helpers_rows_and_summary() {
    let page = adjustment_sample();
    let row = adjustment_row(&page.items[0]);
    assert_eq!(row.id, "adj-1");
    assert_eq!(row.title, "primary-journal-1");
    assert_eq!(row.sub, "secondary · draft");
    assert_eq!(row.amount, "v1");
    let rows = adjustment_rows(&page);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[1].sub, "secondary · posted");
    assert_eq!(rows[1].amount, "v2");
    assert_eq!(
        adjustment_summary(&page),
        "3 book adjustments · 1 draft · 1 posted"
    );
}

#[test]
fn adjustment_tab_round_trips() {
    assert_eq!(FinanceTab::BookAdjustments.id(), "book-adjustments");
    assert_eq!(FinanceTab::BookAdjustments.label(), "Book adjustments");
    assert_eq!(
        finance_tab("book-adjustments"),
        Some(FinanceTab::BookAdjustments)
    );
    assert_eq!(finance_tab("book_adjustments"), None);
    assert_eq!(FinanceTab::ALL.len(), 26);
}

#[test]
fn mock_default_book_adjustments_are_unavailable() {
    let mock = Mock::sample();
    let err = run(mock.list_book_adjustments()).expect_err("list default must fail");
    assert!(matches!(err, FinanceError::Unavailable(_)));
    let input = adjustment_input();
    let err = run(mock.create_book_adjustment(&input, "any-key-at-all"))
        .expect_err("create default must fail");
    assert!(matches!(err, FinanceError::Unavailable(_)));
    let err =
        run(mock.post_book_adjustment("adj-1", 1, "Reviewed the projection", "any-key-at-all"))
            .expect_err("post default must fail");
    assert!(matches!(err, FinanceError::Unavailable(_)));
    let err =
        run(mock.reject_book_adjustment("adj-1", 1, "Reviewed the projection", "any-key-at-all"))
            .expect_err("reject default must fail");
    assert!(matches!(err, FinanceError::Unavailable(_)));
    let err = run(mock.reverse_book_adjustment(
        "adj-2",
        2,
        "Reverse the posted adjustment",
        "period-2",
        "2026-03-01",
        "any-key-at-all",
    ))
    .expect_err("reverse default must fail");
    assert!(matches!(err, FinanceError::Unavailable(_)));
}

fn adjustment_input() -> BookAdjustmentPrepareInput {
    BookAdjustmentPrepareInput {
        chart_id: "secondary".to_owned(),
        period_id: "period-1".to_owned(),
        entry_date: "2026-02-01".to_owned(),
        lines: vec![
            BookAdjustmentLineInput {
                account_id: "cash-s".to_owned(),
                description: None,
                debit_minor: 12_550,
                credit_minor: 0,
            },
            BookAdjustmentLineInput {
                account_id: "suspense-s".to_owned(),
                description: Some("Projection correction".to_owned()),
                debit_minor: 0,
                credit_minor: 12_550,
            },
        ],
        primary_journal_id: "primary-journal-1".to_owned(),
        reason: "  Correct the secondary projection.  ".to_owned(),
    }
}

#[test]
fn http_create_book_adjustment_posts_exact_shape() {
    let rec = PostRec::new(
        201,
        r#"{"data":{"id":"adj-9","status":"draft","version":1,"sourceHash":"hash-9"}}"#,
    );
    let port = HttpFinancePort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
        .with_context(ctx());
    let key =
        erpx_finance_product_ui::port::adjustment_prepare_key("0123456789abcdef0123456789abcdef")
            .expect("key");
    let prepared = run(port.create_book_adjustment(&adjustment_input(), &key)).expect("prepared");
    assert_eq!(prepared.id, "adj-9");
    assert_eq!(prepared.status, "draft");
    assert_eq!(prepared.version, 1);
    assert_eq!(prepared.source_hash, "hash-9");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/book-adjustments"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    assert_eq!(
        header(&calls[0].2, "content-type"),
        Some("application/json")
    );
    let sent: serde_json::Value =
        serde_json::from_str(calls[0].0.strip_prefix("POST ").expect("post body"))
            .expect("sent json");
    assert_eq!(sent["chartId"], "secondary");
    assert_eq!(sent["periodId"], "period-1");
    assert_eq!(sent["entryDate"], "2026-02-01");
    assert_eq!(sent["primaryJournalId"], "primary-journal-1");
    assert_eq!(sent["reason"], "Correct the secondary projection.");
    assert_eq!(sent["lines"][0]["accountId"], "cash-s");
    assert_eq!(sent["lines"][0]["debit"], "125.50");
    assert_eq!(sent["lines"][0]["credit"], "0.00");
    assert!(sent["lines"][0].get("description").is_none());
    assert_eq!(sent["lines"][1]["accountId"], "suspense-s");
    assert_eq!(sent["lines"][1]["debit"], "0.00");
    assert_eq!(sent["lines"][1]["credit"], "125.50");
    assert_eq!(sent["lines"][1]["description"], "Projection correction");
}

#[test]
fn http_create_book_adjustment_validation_denied_and_replay() {
    let rec = PostRec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
    );
    let port = HttpFinancePort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
        .with_context(ctx());
    let key =
        erpx_finance_product_ui::port::adjustment_prepare_key("0123456789abcdef0123456789abcdef")
            .expect("key");
    let mut unbalanced = adjustment_input();
    unbalanced.lines[1].credit_minor = 100;
    let err =
        run(port.create_book_adjustment(&unbalanced, &key)).expect_err("unbalanced must fail");
    assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
    let mut both_sides = adjustment_input();
    both_sides.lines[0].credit_minor = 12_550;
    let err =
        run(port.create_book_adjustment(&both_sides, &key)).expect_err("both-sides line must fail");
    assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
    let mut one_line = adjustment_input();
    one_line.lines.truncate(1);
    let err = run(port.create_book_adjustment(&one_line, &key)).expect_err("one line must fail");
    assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
    let mut bad_date = adjustment_input();
    bad_date.entry_date = "2026-02-30".to_owned();
    let err = run(port.create_book_adjustment(&bad_date, &key)).expect_err("bad date must fail");
    assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
    let mut short_reason = adjustment_input();
    short_reason.reason = "no".to_owned();
    let err =
        run(port.create_book_adjustment(&short_reason, &key)).expect_err("short reason must fail");
    assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
    let mut empty_chart = adjustment_input();
    empty_chart.chart_id = String::new();
    let err =
        run(port.create_book_adjustment(&empty_chart, &key)).expect_err("empty chart must fail");
    assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
    let mut empty_primary = adjustment_input();
    empty_primary.primary_journal_id = "   ".to_owned();
    let err = run(port.create_book_adjustment(&empty_primary, &key))
        .expect_err("blank primary journal must fail locally");
    assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
    let err = run(port.create_book_adjustment(&adjustment_input(), "bad"))
        .expect_err("bad key must fail");
    assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
    assert!(rec.calls().is_empty());
    let err =
        run(port.create_book_adjustment(&adjustment_input(), &key)).expect_err("denied must fail");
    assert_eq!(
        err,
        FinanceError::Forbidden("Your selected role does not grant this permission.".to_owned())
    );
    assert_eq!(rec.calls().len(), 1);
    let replay_rec = PostRec::new(
        201,
        r#"{"data":{"id":"adj-9","status":"draft","version":1,"sourceHash":"hash-9"}}"#,
    );
    let replay_port = HttpFinancePort::new(
        "http://127.0.0.1:4100",
        "acme",
        Vec::new(),
        replay_rec.clone(),
    )
    .with_context(ctx());
    let first =
        run(replay_port.create_book_adjustment(&adjustment_input(), &key)).expect("first prepare");
    let replay = run(replay_port.create_book_adjustment(&adjustment_input(), &key))
        .expect("replay returns the stored draft");
    assert_eq!(first, replay);
    let calls = replay_rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
    assert_eq!(
        erpx_finance_product_ui::port::adjustment_prepare_key("0123456789abcdef0123456789abcdef"),
        Some(key.clone())
    );
    assert_ne!(
        erpx_finance_product_ui::port::adjustment_prepare_key("fedcba9876543210fedcba9876543210")
            .expect("other key"),
        key
    );
    assert!(erpx_finance_product_ui::port::adjustment_prepare_key("short").is_none());
}

#[test]
fn http_create_book_adjustment_rejects_wrong_receipt() {
    let key =
        erpx_finance_product_ui::port::adjustment_prepare_key("0123456789abcdef0123456789abcdef")
            .expect("key");
    for body in [
        r#"{"data":{"id":"adj-9","status":"posted","version":1,"sourceHash":"hash-9"}}"#,
        r#"{"data":{"id":"adj-9","status":"draft","version":2,"sourceHash":"hash-9"}}"#,
        r#"{"data":{"id":"adj-9","status":"draft","version":1}}"#,
    ] {
        let rec = PostRec::new(201, body);
        let port = HttpFinancePort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
            .with_context(ctx());
        let err = run(port.create_book_adjustment(&adjustment_input(), &key))
            .expect_err("wrong receipt must fail closed");
        assert!(
            matches!(err, FinanceError::Unavailable(_)),
            "{err} for {body}"
        );
    }
}

#[test]
fn http_post_book_adjustment_posts_and_replays_identically() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"adj-1","status":"posted","version":2,"journalId":"journal-1"}}"#,
    );
    let port = HttpFinancePort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
        .with_context(ctx());
    let key = erpx_finance_product_ui::port::adjustment_decision_key(
        true,
        "0123456789abcdef0123456789abcdef",
    )
    .expect("key");
    let first = run(port.post_book_adjustment("adj-1", 1, "  Reviewed the projection.  ", &key))
        .expect("posted");
    let replay = run(port.post_book_adjustment("adj-1", 1, "  Reviewed the projection.  ", &key))
        .expect("replay returns the stored posting");
    assert_eq!(first, replay);
    assert_eq!(first.status, "posted");
    assert_eq!(first.version, 2);
    assert_eq!(first.journal_id.as_deref(), Some("journal-1"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/book-adjustments/adj-1/post"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    let sent: serde_json::Value =
        serde_json::from_str(calls[0].0.strip_prefix("POST ").expect("post body"))
            .expect("sent json");
    assert_eq!(sent["expectedVersion"], 1);
    assert_eq!(sent["reason"], "Reviewed the projection.");
    assert_ne!(
        erpx_finance_product_ui::port::adjustment_decision_key(
            false,
            "0123456789abcdef0123456789abcdef"
        )
        .expect("reject key"),
        key
    );
    assert!(erpx_finance_product_ui::port::adjustment_decision_key(true, "short").is_none());
}

#[test]
fn http_reject_book_adjustment_posts_exact_shape() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"adj-1","status":"rejected","version":2,"journalId":null}}"#,
    );
    let port = HttpFinancePort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
        .with_context(ctx());
    let key = erpx_finance_product_ui::port::adjustment_decision_key(
        false,
        "fedcba9876543210fedcba9876543210",
    )
    .expect("key");
    let decided = run(port.reject_book_adjustment("adj-1", 1, "Projection does not tie out", &key))
        .expect("rejected");
    assert_eq!(decided.status, "rejected");
    assert_eq!(decided.version, 2);
    assert_eq!(decided.journal_id, None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/book-adjustments/adj-1/reject"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    let sent: serde_json::Value =
        serde_json::from_str(calls[0].0.strip_prefix("POST ").expect("post body"))
            .expect("sent json");
    assert_eq!(sent["expectedVersion"], 1);
    assert_eq!(sent["reason"], "Projection does not tie out");
}

#[test]
fn http_reverse_book_adjustment_posts_exact_shape() {
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"adj-2","status":"reversed","version":3,"reversalJournalId":"owned-reversal-1"}}"#,
    );
    let port = HttpFinancePort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
        .with_context(ctx());
    let key =
        erpx_finance_product_ui::port::adjustment_reverse_key("0123456789abcdef0123456789abcdef")
            .expect("key");
    let reversed = run(port.reverse_book_adjustment(
        "adj-2",
        2,
        "  Reverse the posted adjustment.  ",
        "period-2",
        "2026-03-01",
        &key,
    ))
    .expect("reversed");
    assert_eq!(reversed.status, "reversed");
    assert_eq!(reversed.version, 3);
    assert_eq!(reversed.reversal_journal_id, "owned-reversal-1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/book-adjustments/adj-2/reverse"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    let sent: serde_json::Value =
        serde_json::from_str(calls[0].0.strip_prefix("POST ").expect("post body"))
            .expect("sent json");
    assert_eq!(sent["expectedVersion"], 2);
    assert_eq!(sent["reason"], "Reverse the posted adjustment.");
    assert_eq!(sent["periodId"], "period-2");
    assert_eq!(sent["entryDate"], "2026-03-01");
    assert!(erpx_finance_product_ui::port::adjustment_reverse_key("short").is_none());
}

#[test]
fn http_adjustment_decision_denied_validation_and_malformed_receipts() {
    let denied = PostRec::new(
        403,
        r#"{"error":{"code":"PERMISSION_REQUIRED","message":"Your selected role does not grant this permission."}}"#,
    );
    let port = HttpFinancePort::new("http://127.0.0.1:4100", "acme", Vec::new(), denied.clone())
        .with_context(ctx());
    let key = erpx_finance_product_ui::port::adjustment_decision_key(
        true,
        "0123456789abcdef0123456789abcdef",
    )
    .expect("key");
    let err = run(port.post_book_adjustment("adj-1", 1, "Reviewed the projection", &key))
        .expect_err("denied must fail");
    assert_eq!(
        err,
        FinanceError::Forbidden("Your selected role does not grant this permission.".to_owned())
    );
    assert_eq!(denied.calls().len(), 1);
    let err = run(port.post_book_adjustment("adj-1", 1, "   ", &key))
        .expect_err("blank reason must fail");
    assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
    let err = run(port.post_book_adjustment("adj-1", 0, "Reviewed the projection", &key))
        .expect_err("zero version must fail");
    assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
    let err = run(port.reject_book_adjustment("adj-1", 1, "Reviewed the projection", "bad"))
        .expect_err("bad key must fail");
    assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
    let err = run(port.post_book_adjustment("  ", 1, "Reviewed the projection", &key))
        .expect_err("blank id must fail");
    assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
    let err = run(port.reverse_book_adjustment(
        "adj-2",
        2,
        "Reverse the posted adjustment",
        "  ",
        "2026-03-01",
        &key,
    ))
    .expect_err("blank reversal period must fail");
    assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
    let err = run(port.reverse_book_adjustment(
        "adj-2",
        2,
        "Reverse the posted adjustment",
        "period-2",
        "2026-02-30",
        &key,
    ))
    .expect_err("bad reversal date must fail");
    assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
    assert_eq!(denied.calls().len(), 1);
    for body in [
        r#"{"data":{"id":"adj-9","status":"posted","version":2,"journalId":"journal-1"}}"#,
        r#"{"data":{"id":"adj-1","status":"rejected","version":2,"journalId":null}}"#,
        r#"{"data":{"id":"adj-1","status":"posted","version":3,"journalId":"journal-1"}}"#,
        r#"{"data":{"id":"adj-1","status":"posted","version":2}}"#,
        r#"{"data":{"id":"adj-1","status":"posted","version":2,"journalId":null}}"#,
    ] {
        let rec = PostRec::new(200, body);
        let port = HttpFinancePort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
            .with_context(ctx());
        let err = run(port.post_book_adjustment("adj-1", 1, "Reviewed the projection", &key))
            .expect_err("malformed receipt must fail closed");
        assert!(
            matches!(err, FinanceError::Unavailable(_)),
            "{err} for {body}"
        );
    }
    let reject_key = erpx_finance_product_ui::port::adjustment_decision_key(
        false,
        "0123456789abcdef0123456789abcdef",
    )
    .expect("reject key");
    let rec = PostRec::new(
        200,
        r#"{"data":{"id":"adj-1","status":"rejected","version":2,"journalId":"journal-1"}}"#,
    );
    let port = HttpFinancePort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
        .with_context(ctx());
    let err =
        run(port.reject_book_adjustment("adj-1", 1, "Projection does not tie out", &reject_key))
            .expect_err("reject carrying a journal must fail closed");
    assert!(matches!(err, FinanceError::Unavailable(_)), "{err}");
    let reverse_key =
        erpx_finance_product_ui::port::adjustment_reverse_key("0123456789abcdef0123456789abcdef")
            .expect("reverse key");
    for body in [
        r#"{"data":{"id":"adj-2","status":"posted","version":3,"reversalJournalId":"owned-reversal-1"}}"#,
        r#"{"data":{"id":"adj-2","status":"reversed","version":3}}"#,
        r#"{"data":{"id":"adj-9","status":"reversed","version":3,"reversalJournalId":"owned-reversal-1"}}"#,
    ] {
        let rec = PostRec::new(200, body);
        let port = HttpFinancePort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
            .with_context(ctx());
        let err = run(port.reverse_book_adjustment(
            "adj-2",
            2,
            "Reverse the posted adjustment",
            "period-2",
            "2026-03-01",
            &reverse_key,
        ))
        .expect_err("malformed reversal receipt must fail closed");
        assert!(
            matches!(err, FinanceError::Unavailable(_)),
            "{err} for {body}"
        );
    }
}

#[test]
fn adjustment_decision_gating_build_notice_and_confirm() {
    let page = adjustment_sample();
    let draft = &page.items[0];
    assert!(can_decide_adjustment(draft, &page.access));
    assert_eq!(adjustment_decide_note(draft, &page.access), None);
    let viewer = Access {
        read: true,
        write: true,
        approve: false,
        pay: false,
        role: Some("writer".to_owned()),
    };
    assert!(!can_decide_adjustment(draft, &viewer));
    let note = adjustment_decide_note(draft, &viewer).expect("viewer note");
    assert!(note.contains("finance.approve"), "{note}");
    let posted = &page.items[1];
    assert!(!can_decide_adjustment(posted, &page.access));
    assert!(
        adjustment_decide_note(posted, &page.access)
            .expect("posted note")
            .contains("reversed")
    );
    assert!(build_adjustment_decision(draft, &viewer, true, "Reviewed the projection").is_err());
    assert!(build_adjustment_decision(draft, &page.access, true, "no").is_err());
    let built =
        build_adjustment_decision(draft, &page.access, true, "  Reviewed the projection.  ")
            .expect("draft");
    assert_eq!(built.expected_version, 1);
    assert_eq!(built.reason, "Reviewed the projection.");
    assert!(built.post);
    let decided = DecidedBookAdjustment {
        id: "adj-1".to_owned(),
        status: "posted".to_owned(),
        version: 2,
        journal_id: Some("journal-1".to_owned()),
    };
    assert!(adjustment_decision_notice(&decided, &built).contains("posted"));
    let mut after = page.clone();
    after.items[0].status = "posted".to_owned();
    after.items[0].version = 2;
    after.items[0].journal_id = Some("journal-1".to_owned());
    assert!(confirm_adjustment_decision(&decided, &built, &after).is_ok());
    assert!(confirm_adjustment_decision(&decided, &built, &page).is_err());
    let wrong = DecidedBookAdjustment {
        id: "adj-9".to_owned(),
        ..decided.clone()
    };
    assert!(confirm_adjustment_decision(&wrong, &built, &after).is_err());
}

#[test]
fn adjustment_reverse_gating_build_notice_and_confirm() {
    let page = adjustment_sample();
    let posted = &page.items[1];
    assert!(can_reverse_adjustment(posted, &page.access));
    assert_eq!(adjustment_reverse_note(posted, &page.access), None);
    let draft = &page.items[0];
    assert!(!can_reverse_adjustment(draft, &page.access));
    assert!(
        adjustment_reverse_note(draft, &page.access)
            .expect("draft note")
            .contains("Post it")
    );
    let viewer = Access {
        read: true,
        write: true,
        approve: false,
        pay: false,
        role: Some("writer".to_owned()),
    };
    assert!(!can_reverse_adjustment(posted, &viewer));
    let note = adjustment_reverse_note(posted, &viewer).expect("viewer note");
    assert!(note.contains("finance.approve"), "{note}");
    assert!(
        build_adjustment_reverse(
            posted,
            &viewer,
            "Reverse the posted adjustment",
            "period-2",
            "2026-03-01",
        )
        .is_err()
    );
    assert!(
        build_adjustment_reverse(
            posted,
            &page.access,
            "Reverse the posted adjustment",
            "",
            "2026-03-01",
        )
        .is_err()
    );
    let built = build_adjustment_reverse(
        posted,
        &page.access,
        "  Reverse the posted adjustment.  ",
        "  period-2  ",
        "2026-03-01",
    )
    .expect("draft");
    assert_eq!(built.expected_version, 2);
    assert_eq!(built.period_id, "period-2");
    assert_eq!(built.reason, "Reverse the posted adjustment.");
    let reversed = ReversedBookAdjustment {
        id: "adj-2".to_owned(),
        status: "reversed".to_owned(),
        version: 3,
        reversal_journal_id: "owned-reversal-1".to_owned(),
    };
    assert!(adjustment_reverse_notice(&reversed, &built).contains("owned-reversal-1"));
    let mut after = page.clone();
    after.items[1].status = "reversed".to_owned();
    after.items[1].version = 3;
    after.items[1].reversal_journal_id = Some("owned-reversal-1".to_owned());
    assert!(confirm_adjustment_reverse(&reversed, &built, &after).is_ok());
    assert!(confirm_adjustment_reverse(&reversed, &built, &page).is_err());
    let wrong = ReversedBookAdjustment {
        id: "adj-9".to_owned(),
        ..reversed.clone()
    };
    assert!(confirm_adjustment_reverse(&wrong, &built, &after).is_err());
}

fn adjustment_lines() -> Vec<LineForm> {
    vec![
        LineForm {
            account_id: "cash-s".to_owned(),
            description: String::new(),
            debit: "125.50".to_owned(),
            credit: String::new(),
        },
        LineForm {
            account_id: "suspense-s".to_owned(),
            description: "Projection correction".to_owned(),
            debit: String::new(),
            credit: "125.50".to_owned(),
        },
    ]
}

#[test]
fn adjustment_prepare_build_gates_notice_and_confirm() {
    let page = adjustment_sample();
    let draft = build_adjustment_prepare(
        &page.access,
        "  secondary  ",
        "period-1",
        "2026-02-01",
        "  primary-journal-1  ",
        "  Correct the secondary projection.  ",
        &adjustment_lines(),
    )
    .expect("draft");
    assert_eq!(draft.input.chart_id, "secondary");
    assert_eq!(draft.input.primary_journal_id, "primary-journal-1");
    assert_eq!(draft.input.lines.len(), 2);
    assert_eq!(draft.input.lines[0].debit_minor, 12_550);
    assert_eq!(draft.input.lines[0].description, None);
    assert_eq!(
        draft.input.lines[1].description.as_deref(),
        Some("Projection correction")
    );
    let mut unbalanced = adjustment_lines();
    unbalanced[1].credit = "1.00".to_owned();
    assert!(
        build_adjustment_prepare(
            &page.access,
            "secondary",
            "period-1",
            "2026-02-01",
            "primary-journal-1",
            "Correct the projection",
            &unbalanced,
        )
        .is_err()
    );
    let mut both_sides = adjustment_lines();
    both_sides[0].credit = "125.50".to_owned();
    assert!(
        build_adjustment_prepare(
            &page.access,
            "secondary",
            "period-1",
            "2026-02-01",
            "primary-journal-1",
            "Correct the projection",
            &both_sides,
        )
        .is_err()
    );
    assert!(
        build_adjustment_prepare(
            &page.access,
            "secondary",
            "period-1",
            "2026-02-01",
            "primary-journal-1",
            "Correct the projection",
            &adjustment_lines()[..1],
        )
        .is_err()
    );
    assert!(
        build_adjustment_prepare(
            &page.access,
            "secondary",
            "period-1",
            "2026-02-30",
            "primary-journal-1",
            "Correct the projection",
            &adjustment_lines(),
        )
        .is_err()
    );
    assert!(
        build_adjustment_prepare(
            &page.access,
            "secondary",
            "period-1",
            "2026-02-01",
            "  ",
            "Correct the projection",
            &adjustment_lines(),
        )
        .is_err()
    );
    let viewer = Access {
        read: true,
        write: false,
        approve: false,
        pay: false,
        role: Some("viewer".to_owned()),
    };
    assert!(
        adjustment_write_note(&viewer)
            .expect("write note")
            .contains("finance.write")
    );
    assert!(
        build_adjustment_prepare(
            &viewer,
            "secondary",
            "period-1",
            "2026-02-01",
            "primary-journal-1",
            "Correct the projection",
            &adjustment_lines(),
        )
        .is_err()
    );
    let prepared = PreparedBookAdjustment {
        id: "adj-9".to_owned(),
        status: "draft".to_owned(),
        version: 1,
        source_hash: "hash-9".to_owned(),
    };
    assert!(adjustment_prepare_notice(&prepared, &draft).contains("prepared"));
    let mut after = page.clone();
    after.items.push(BookAdjustment {
        id: "adj-9".to_owned(),
        chart_id: "secondary".to_owned(),
        primary_journal_id: "primary-journal-1".to_owned(),
        source_version: 3,
        status: "draft".to_owned(),
        version: 1,
        journal_id: None,
        reversal_journal_id: None,
        reason: "Correct the secondary projection.".to_owned(),
        source_hash: "hash-9".to_owned(),
    });
    assert!(confirm_adjustment_prepare(&prepared, &draft, &after).is_ok());
    assert!(confirm_adjustment_prepare(&prepared, &draft, &page).is_err());
    let mut wrong_hash = after.clone();
    wrong_hash.items[3].source_hash = "hash-x".to_owned();
    assert!(confirm_adjustment_prepare(&prepared, &draft, &wrong_hash).is_err());
}

#[test]
fn http_switching_window_context_replaces_company_branch_and_access() {
    let empty = r#"{"data":{"items":[],"nextCursor":null,"previousCursor":null,"hasMore":false},"context":{"role":"viewer","permissions":["finance.read"]}}"#;
    let accountant = r#"{"data":{"items":[],"nextCursor":null,"previousCursor":null,"hasMore":false},"context":{"role":"accountant","permissions":["finance.read","finance.write"]}}"#;
    let seq = Seq::new(vec![(200, empty), (200, accountant)]);
    let port = HttpFinancePort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![
            ("x-erpx-context-company".to_owned(), "stale".to_owned()),
            ("x-erpx-workspace-branch".to_owned(), "stale-branch".to_owned()),
            ("x-erpx-workspace-department".to_owned(), "stale-dept".to_owned()),
        ],
        seq.clone(),
    )
    .with_context(ctx());
    let rec_b = Rec::new(
        200,
        r#"{"data":{"items":[],"nextCursor":null,"previousCursor":null,"hasMore":false},"context":{}}"#,
    );
    let port_b = HttpFinancePort::new(
        "http://127.0.0.1:4100",
        "northstar",
        vec![("x-erpx-context-company".to_owned(), "stale".to_owned())],
        rec_b.clone(),
    )
    .with_context(
        Context::new("co2", "asg9", 11, 5, None, Some("ops".to_owned())).expect("window b"),
    );
    let first = run(port.list_invoices(None)).expect("window a page");
    assert_eq!(first.access.role.as_deref(), Some("viewer"));
    assert!(!first.access.can_write());
    assert!(
        run(port_b.list_invoices(None))
            .expect("window b page")
            .items
            .is_empty()
    );
    port.set_context(Some(
        Context::new(
            "co3",
            "asg3",
            13,
            2,
            Some("hkt".to_owned()),
            Some("fin".to_owned()),
        )
        .expect("window c"),
    ));
    assert_eq!(run(port.access()), Ok(Access::none()));
    let second = run(port.list_invoices(None)).expect("switched window page");
    assert_eq!(second.access.role.as_deref(), Some("accountant"));
    assert!(second.access.can_write());
    let calls = seq.calls();
    assert_eq!(calls.len(), 2);
    let url = "http://127.0.0.1:4100/api/v1/holdings/acme/finance/invoices";
    assert_eq!(calls[0].1, url);
    assert_eq!(calls[1].1, url);
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-assignment"), Some("asg1"));
    assert_eq!(header(&calls[0].2, "x-erpx-context-revision"), Some("7"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-branch"), Some("bkk"));
    assert_eq!(header(&calls[0].2, "x-erpx-workspace-department"), None);
    assert_eq!(
        calls[0]
            .2
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-company"))
            .count(),
        1
    );
    assert_eq!(header(&calls[1].2, "x-erpx-context-company"), Some("co3"));
    assert_eq!(header(&calls[1].2, "x-erpx-context-assignment"), Some("asg3"));
    assert_eq!(header(&calls[1].2, "x-erpx-context-revision"), Some("13"));
    assert_eq!(
        header(&calls[1].2, "x-erpx-context-assignment-version"),
        Some("2")
    );
    assert_eq!(header(&calls[1].2, "x-erpx-workspace-branch"), Some("hkt"));
    assert_eq!(header(&calls[1].2, "x-erpx-workspace-department"), Some("fin"));
    assert_eq!(
        calls[1]
            .2
            .iter()
            .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-company"))
            .count(),
        1
    );
    let calls_b = rec_b.calls();
    assert_eq!(calls_b.len(), 1);
    assert_eq!(
        calls_b[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/finance/invoices"
    );
    assert_eq!(header(&calls_b[0].2, "x-erpx-context-company"), Some("co2"));
    assert_eq!(header(&calls_b[0].2, "x-erpx-workspace-branch"), None);
    assert_eq!(header(&calls_b[0].2, "x-erpx-workspace-department"), Some("ops"));
}

#[test]
fn launcher_section_tabs_restore_from_url_ids() {
    for (tab, id, label) in [
        (FinanceTab::Invoices, "invoices", "Invoices"),
        (FinanceTab::Journals, "journals", "Journals"),
        (FinanceTab::Bank, "bank", "Bank reconciliation"),
        (FinanceTab::Payments, "payments", "Payments"),
    ] {
        assert_eq!(tab.id(), id);
        assert_eq!(tab.label(), label);
        assert_eq!(finance_tab(id), Some(tab));
    }
}

#[test]
fn finance_tab_denies_foreign_alias_and_malformed_ids() {
    for id in [
        "accounting",
        "close",
        "expenses",
        "INVOICES",
        " invoices",
        "finance/invoices",
    ] {
        assert_eq!(finance_tab(id), None, "{id}");
    }
    let mut seen = std::collections::HashSet::new();
    for tab in FinanceTab::ALL {
        assert!(seen.insert(tab.id()), "duplicate finance tab id {}", tab.id());
    }
}

#[test]
fn journal_deep_link_rejects_mixed_scope_and_stale_selection() {
    for section in [None, Some(""), Some("overview")] {
        assert_eq!(record_section(section), Some("overview"));
    }
    for section in [
        Some("lines"),
        Some("corrections"),
        Some("Overview"),
        Some(" overview"),
        Some("journals/j1"),
    ] {
        assert_eq!(record_section(section), None, "{section:?}");
    }
    let current = ctx_scope("acme", 111, "j1");
    let came: Option<(String, Result<Option<JournalDetail>, FinanceError>)> =
        Some((current.clone(), Ok(Some(journal_detail("posted")))));
    let kept = fresh(&came, &current).expect("current scope");
    assert_eq!(
        kept.as_ref()
            .expect("current record result")
            .as_ref()
            .expect("current record")
            .journal
            .id,
        "j1"
    );
    for stale in [
        ctx_scope("northstar", 111, "j1"),
        ctx_scope("acme", 222, "j1"),
        ctx_scope("northstar", 222, "j1"),
        ctx_scope("acme", 111, "j2"),
        "j1".to_owned(),
        String::new(),
        format!("{current} "),
    ] {
        assert!(fresh(&came, &stale).is_none(), "{stale:?}");
    }
    let denied: Option<(String, Result<Option<JournalDetail>, FinanceError>)> =
        Some((current.clone(), Err(FinanceError::Unauthorized)));
    assert_eq!(
        fresh(&denied, &current),
        Some(&Err(FinanceError::Unauthorized))
    );
    let missing: Option<(String, Result<Option<JournalDetail>, FinanceError>)> =
        Some((current.clone(), Ok(None)));
    assert_eq!(fresh(&missing, &current), Some(&Ok(None)));
    let absent: Option<(String, Result<Option<JournalDetail>, FinanceError>)> = None;
    assert!(fresh(&absent, &current).is_none());
}

#[test]
fn expense_new_link_rejects_foreign_scope_and_opens_valid_create() {
    let item = |href: &str| TodayAttention {
        id: "x".to_owned(),
        label: "x".to_owned(),
        description: String::new(),
        count: 1,
        amount_minor: None,
        currency: None,
        amounts: Vec::new(),
        href: href.to_owned(),
        tone: "urgent".to_owned(),
    };
    let create = Some(TodayOpen {
        tab: FinanceTab::Invoices,
        filter: TodayFilter::All,
        create: true,
    });
    assert_eq!(today_open(&item("finance/invoices?new=1")), create);
    assert_eq!(
        today_open(&item("/finance/invoices?new=1&kind=receivable")),
        create
    );
    assert_eq!(
        today_tab(&item("finance/invoices?new=1")),
        Some(FinanceTab::Invoices)
    );
    assert_eq!(finance_tab("new-journal"), Some(FinanceTab::NewJournal));
    assert_eq!(FinanceTab::NewJournal.id(), "new-journal");
    assert_eq!(FinanceTab::NewJournal.label(), "New journal");
    for href in [
        "finance/documents/expenses/new",
        "finance/documents/expenses/new?new=1",
        "finance/expenses/new",
        "expenses/new",
        "holdings/acme/finance/documents/expenses/new",
        "/holdings/northstar/finance/invoices?new=1",
        "northstar/finance/invoices?new=1",
        "FINANCE/invoices?new=1",
        "finance/invoices?new=1&return=expenses",
        "finance/invoices?new=1&new=1",
        "finance/documents/expenses/new#top",
    ] {
        assert_eq!(today_open(&item(href)), None, "{href}");
        assert_eq!(today_tab(&item(href)), None, "{href}");
    }
}

struct ExpenseGateFake {
    access_result: Result<Access, FinanceError>,
    calls: Arc<Mutex<Vec<&'static str>>>,
}

impl ExpenseGateFake {
    fn new(access_result: Result<Access, FinanceError>) -> Self {
        Self {
            access_result,
            calls: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn record(&self, call: &'static str) {
        self.calls.lock().expect("calls lock").push(call);
    }

    fn seen_calls(&self) -> Vec<&'static str> {
        self.calls.lock().expect("calls lock").clone()
    }
}

impl FinancePort for ExpenseGateFake {
    fn list_invoices<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, InvoicePage> {
        Box::pin(async move {
            Ok(InvoicePage {
                items: Vec::new(),
                next_cursor: None,
                access: Access::none(),
            })
        })
    }

    fn get_invoice<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Invoice>> {
        Box::pin(async move { Ok(None) })
    }

    fn list_journals<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, JournalPage> {
        Box::pin(async move {
            Ok(JournalPage {
                items: Vec::new(),
                next_cursor: None,
                access: Access::none(),
            })
        })
    }

    fn get_journal<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Journal>> {
        Box::pin(async move { Ok(None) })
    }

    fn expense_access<'a>(&'a self) -> Fut<'a, Access> {
        self.record("expense_access");
        let result = self.access_result.clone();
        Box::pin(async move { result })
    }

    fn create_expense<'a>(
        &'a self,
        _input: &'a ExpenseCreateInput,
        _key: &'a str,
    ) -> Fut<'a, CreatedExpense> {
        self.record("create_expense");
        Box::pin(async move {
            Ok(CreatedExpense {
                id: "expense-1".to_owned(),
                status: "draft".to_owned(),
                stage: Some("draft".to_owned()),
                version: 1,
            })
        })
    }
}

fn expense_write_access(writable: bool) -> Access {
    Access {
        read: true,
        write: writable,
        approve: false,
        pay: false,
        role: Some("accountant".to_owned()),
    }
}

#[test]
fn expense_new_cold_unavailable_fails_closed_without_writes() {
    let fake = ExpenseGateFake::new(Err(FinanceError::Unavailable(
        "expense access is not available on this connection".to_owned(),
    )));
    let loaded = run(load_expense_access(&fake)).expect("cold unavailable tolerated as denied");
    assert_eq!(loaded, Access::none());
    assert!(!can_create_expense(&loaded));
    assert_eq!(
        expense_new_denied_note(&loaded).as_deref(),
        Some("Your role cannot create expenses.")
    );
    assert_eq!(fake.seen_calls(), vec!["expense_access"]);
    let denied = ExpenseGateFake::new(Ok(expense_write_access(false)));
    let loaded = run(load_expense_access(&denied)).expect("read-only access");
    assert!(!can_create_expense(&loaded));
    assert_eq!(
        expense_new_denied_note(&loaded).as_deref(),
        Some("Your role cannot create expenses.")
    );
    assert_eq!(denied.seen_calls(), vec!["expense_access"]);
}

#[test]
fn expense_new_authorization_errors_surface_without_writes() {
    for expected in [
        FinanceError::Unauthorized,
        FinanceError::Forbidden("No expense access.".to_owned()),
    ] {
        let fake = ExpenseGateFake::new(Err(expected.clone()));
        assert_eq!(run(load_expense_access(&fake)), Err(expected));
        assert_eq!(fake.seen_calls(), vec!["expense_access"]);
    }
    let writable = ExpenseGateFake::new(Ok(expense_write_access(true)));
    let loaded = run(load_expense_access(&writable)).expect("writable access");
    assert!(can_create_expense(&loaded));
    assert_eq!(expense_new_denied_note(&loaded), None);
    assert_eq!(writable.seen_calls(), vec!["expense_access"]);
}
