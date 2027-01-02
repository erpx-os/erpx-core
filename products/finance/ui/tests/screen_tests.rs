use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Waker};

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::*;

use erpx_client::{Context, Transport, TransportResponse};
use erpx_finance_product_ui::port::{
    Access, ApprovedRefund, BankPage, BankTransaction, BookAccount, BookAdjustment,
    BookAdjustmentLineInput, BookAdjustmentPage, BookAdjustmentPrepareInput, BookChart,
    BookMapping, BookPeriod, BookRecord, BookRule, BookRuleMappingInput, BookRulePrepareInput,
    BookWorkspace,
    CashForecast, CashForecastMonth, ChartRef,
    CreatedExpense, CreatedJournal, CreatedStarter, DecidedBookAdjustment, DecidedBookRule, DecidedDueDraft,
    DecidedPayment,
    DimensionDefinition, DimensionValue, DueDraft, DueDraftPage, DueDraftScheduleInput,
    EditedJournal, ExpenseCreateInput, FinanceError, FinancePort, Fut,
    GroupEditionSourceJournalOutcome, HttpFinancePort, Invoice,
    InvoiceDetail,
    InvoicePage, Journal, JournalDetail, JournalDraftInput, JournalLine, JournalLineDraft,
    JournalPage, Payment, PaymentCandidate, PaymentDetail, PaymentPage, PeriodRef, PostedJournal,
    PmsBookingRefund, PmsBookingRefundOutcome, PmsBookingRefundPage, PmsCounterRefund,
    PmsCounterRefundOutcome, PmsCounterRefundPage, PmsRefundAccess,
    PreparedBookAdjustment, PreparedBookRule, Reconciled, Refund, RefundDetail, RefundPage,
    SalesDefaultsWorkspaceData, SalesInvoiceListData, SalesInvoiceRow, SalesListFilters,
    SalesMoneyRow, StarterCreateInput, StatementPackage,
    ThaiDocument, ThaiDocumentDetail, ThaiDocumentEvent, ThaiDocumentItem, ThaiDocumentParty,
    ThaiDocumentSnapshot,
    ReversedBookAdjustment, ReversedJournal, ScheduledDueDraft, TodayAttention, Voided,
};
use erpx_finance_product_ui::screens::{
    AccrualRunRecordSection, AccrualScheduleRecordSection, AssetPolicies, AssetPolicyRecordSection,
    BankProfileRecordPane, BankProfileRecordPaneSection,
    BankTransactionRecordPane, BankTransactionRecordPaneSection, BusinessBillRecord, CashForecastRecord, CollectionCaseRecord, ContractRecordPane,
    HOTEL_OVERVIEW_UNAVAILABLE, HOSPITALITY_SETTINGS_UNAVAILABLE, HotelFinanceDocument,
    HotelFinanceException, HotelFinanceHotel, HotelFinanceOverview, HotelOverviewBody,
    HotelTransferReview, Hotels, Sales, Setup, business_bill_denied_note, held_sales_line,
    hospitality_settings_denied_note, hospitality_settings_write_note, hotel_dates_differ,
    hotel_denied_note, hotel_rows, sales_invoice_row_line, sales_permission_note,
    ContractRecordPaneSection, FinanceObligationRecord, FinanceObligationRecordSection,
    FinanceRecognitionRecord, FinanceRecognitionRecordSection,
    FinanceReportRowRecord, FinanceReportRowRecordPane, FinanceReportRowRecordPaneSection, FinanceReportRowRecordSection,
    FinanceTab, FixedAssetRecordPane, FixedAssetRecordPaneSection, InvoiceRecordPane,
    InvoiceRecordPaneSection, JournalRecordPane,
    JournalRecordPaneSection, JournalRecordSection, LineForm, RefundRecordPane,
    RefundRecordPaneSection, StatementPackageRecordPane, StatementPackageRecordPaneSection, View,
    adjustment_decide_note, asset_policy_row,
    adjustment_decision_notice,
    adjustment_prepare_notice, adjustment_reverse_note, adjustment_reverse_notice, adjustment_row,
    adjustment_rows, adjustment_summary, adjustment_write_note, approve_basis, approve_note,
    approve_notice, balance_line, bank_row, bank_rows, book_account_label, book_decide_note,
    book_decision_notice, book_prepare_notice, book_rows, book_rule_row, book_summary,
    book_write_note, build_adjustment_decision, build_adjustment_prepare, build_adjustment_reverse,
    build_approve, build_book_decision, build_book_prepare, build_due_decision, build_due_schedule, build_expense_new, create_expense_new, expense_new_input, expense_new_key, ExpenseNewDraft,
    build_journal_draft, build_pay_decision, build_post, build_reconcile, build_reverse,
    build_pms_booking_recovery, build_pms_counter_recovery, can_approve_payment, can_approve_refund, can_correct, can_create_expense, can_decide_adjustment, can_decide_book,
    confirm_pms_booking_refund, confirm_pms_counter_refund, PmsBookingAction,
    PmsBookingRecovery, pms_booking_can_approve,
    pms_booking_recovery, pms_booking_recovery_action, pms_booking_row, pms_booking_rows,
    pms_counter_amount_minor, pms_counter_can_approve, pms_counter_can_recover, pms_counter_row,
    pms_refund_status_text, pms_short_id,
    can_decide_due, can_post, can_prepare_sales_defaults, can_reconcile, can_reconcile_txn, can_release_payment, can_reverse,
    can_reverse_adjustment, can_void, candidate_block, candidate_signed_minor,
    confirm_adjustment_decision, confirm_adjustment_prepare, confirm_adjustment_reverse,
    confirm_approve, confirm_book_decision, confirm_book_prepare, confirm_correction,
    confirm_create, confirm_due_decision, confirm_due_schedule, confirm_pay_decision, confirm_post,
    confirm_reconcile, confirm_reverse, correct_note, correction_receipt_line, create_perm_note,
    created_notice, ctx_scope, due_decide_note, due_decision_notice, due_kind_label, due_row, due_rows,
    due_schedule_notice, due_summary, due_write_note, edit_basis, error_line, expense_new_denied_note, finance_tab,
    form_totals, fresh, group_source_denied_note, group_source_journal, InvoiceList, InvoiceRecord, invoice_denied_note, invoice_rows, journal_rows, line_account_label, line_desc, load_expense_access, mapping_count,
    mappings_for, merge_invoices, merge_journals, money, pay_approve_basis, pay_approve_note,
    pay_decision_notice, pay_release_basis, pay_release_note, PaymentRecord, PaymentRecordPane,
    PaymentRecordPaneSection, PaymentRecordSection, payment_row,
    payment_rows,
    period_date_block, post_basis, post_note, post_notice, post_period_block, reconcile_notice,
    reconcile_perm_note, record_section,
    refund_row, refund_rows, retryable, reverse_basis, reverse_note, reverse_notice, review_line, sales_defaults_edition_line, usable_sales_default,
    setup_checks, setup_context_line, setup_denied_note, setup_ready, setup_starter_visible, setup_visible,
    build_starter_create, confirm_starter_create, starter_create_notice,
    TaxPackageRecord, TaxCorrectionRecordPane, TaxCorrectionRecordPaneSection, ThaiDocumentRecordSection, TodayFilter, TodayOpen, today_open, today_tab, txn_note, view,
    void_note, void_notice,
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
                    due_date: None,
                    outstanding_minor: None,
                },
                Invoice {
                    id: "inv2".to_owned(),
                    number: "INV-2".to_owned(),
                    counterparty: "Northstar".to_owned(),
                    total_minor: 5_000,
                    currency: "THB".to_owned(),
                    state: "draft".to_owned(),
                    due_date: None,
                    outstanding_minor: None,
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
        r#"{"data":{"journals":[{"id":"j1","journal_number":"JV-1","memo":"Opening","status":"posted","debit":5000,"currency":"THB"}],"nextCursor":"jc1"},"context":{"companyId":"co1","permissions":["finance.read"]}}"#,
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
fn http_list_journals_rejects_foreign_company_and_ungranted_replies() {
    let row = r#"{"id":"j1","journal_number":"JV-1","memo":"Opening","status":"posted","debit":5000,"currency":"THB"}"#;
    let foreign = format!(
        r#"{{"data":{{"journals":[{row}],"nextCursor":null}},"context":{{"companyId":"co-b","permissions":["finance.read"]}}}}"#
    );
    let err = run(http(Rec::new(200, &foreign)).list_journals(None))
        .expect_err("foreign company reply must fail");
    assert_eq!(
        err,
        FinanceError::Unavailable(
            "work context changed (WORK_CONTEXT_CHANGED): reload before reading or writing"
                .to_owned()
        )
    );
    let ungranted = format!(
        r#"{{"data":{{"journals":[{row}],"nextCursor":null}},"context":{{"companyId":"co1"}}}}"#
    );
    let err = run(http(Rec::new(200, &ungranted)).list_journals(None))
        .expect_err("reply without grants must fail");
    assert_eq!(
        err,
        FinanceError::Unavailable("malformed journal row".to_owned())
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
        r#"{"data":{"invoice":{"id":"inv1","invoice_number":"INV-1","status":"paid","total_minor":186400,"currency":"THB","party_name":"Acme","version":2,"kind":"receivable","source_type":"standalone"}},"context":{"companyId":"co1","permissions":["finance.read"]}}"#,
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
        r#"{"data":{"journal":{"id":"j1","journal_number":"JV-1","memo":"Opening","status":"posted","currency":"THB"},"lines":[{"account_id":"cash","debit_minor":10000},{"account_id":"sales","debit_minor":2345}],"history":[]},"context":{"companyId":"co1","permissions":["finance.read"]}}"#,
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
        r#"{"data":{"nextCursor":null},"context":{"companyId":"co1","permissions":["finance.read"]}}"#.to_owned(),
        r#"{"data":{"journals":{},"nextCursor":null},"context":{"companyId":"co1","permissions":["finance.read"]}}"#.to_owned(),
        format!(
            r#"{{"data":{{"journals":[{{"id":"j1","number":"JV-1","memo":"Opening","status":"posted","debit":5000,"currency":"THB"}}],"nextCursor":null}},"context":{{"companyId":"co1","permissions":["finance.read"]}}}}"#
        ),
        format!(
            r#"{{"data":{{"journals":[{{"id":"j1","journal_number":"JV-1","memo":"Opening","status":"posted","debit":"5000","currency":"THB"}}],"nextCursor":null}},"context":{{"companyId":"co1","permissions":["finance.read"]}}}}"#
        ),
        format!(
            r#"{{"data":{{"journals":[{{"id":"j1","journal_number":"JV-1","status":"posted","debit":5000,"currency":"THB"}}],"nextCursor":null}},"context":{{"companyId":"co1","permissions":["finance.read"]}}}}"#
        ),
        format!(r#"{{"data":{{"journals":[{valid_row}]}},"context":{{"companyId":"co1","permissions":["finance.read"]}}}}"#),
        format!(r#"{{"data":{{"journals":[{valid_row}],"nextCursor":true}},"context":{{"companyId":"co1","permissions":["finance.read"]}}}}"#),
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
        r#"{"data":{"invoice":{"id":"inv1","invoice_number":"INV-1","status":"paid","total_minor":186400,"currency":"THB","party_name":"Acme","version":2,"kind":"receivable","source_type":"standalone"}},"context":{"companyId":"co1","permissions":["finance.read"]}}"#,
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
    let seq = Seq::new(vec![
        (
            404,
            r#"{"error":{"code":"INVOICE_NOT_FOUND","message":"Invoice not found in this company."}}"#,
        ),
        (
            404,
            r#"{"error":{"code":"INVOICE_NOT_FOUND","message":"Invoice not found in this company."}}"#,
        ),
    ]);
    let port = http_seq(seq.clone());
    assert_eq!(run(port.get_invoice_detail("inv9")).expect("read"), None);
    assert_eq!(seq.calls().len(), 2);
}

#[test]
fn http_get_invoice_detail_id_mismatch_fails_unavailable() {
    let seq = Seq::new(vec![(
        200,
        r#"{"data":{"invoice":{"id":"other","invoice_number":"INV-1","status":"paid","total_minor":186400,"currency":"THB","party_name":"Acme","version":2,"kind":"receivable","source_type":"standalone"}},"context":{"companyId":"co1","permissions":["finance.read"]}}"#,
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
        r#"{"data":{"lines":[],"history":[]},"context":{"companyId":"co1","permissions":["finance.read"]}}"#.to_owned(),
        format!(
            r#"{{"data":{{"journal":{{"id":"j1","journal_number":"JV-1","status":"posted","currency":"THB"}},"lines":[{{"debit_minor":5}}],"history":[]}},"context":{{"companyId":"co1","permissions":["finance.read"]}}}}"#
        ),
        format!(r#"{{"data":{{"journal":{valid_journal},"history":[]}},"context":{{"companyId":"co1","permissions":["finance.read"]}}}}"#),
        format!(
            r#"{{"data":{{"journal":{valid_journal},"lines":[{{"debit_minor":"5"}}],"history":[]}},"context":{{"companyId":"co1","permissions":["finance.read"]}}}}"#
        ),
        format!(
            r#"{{"data":{{"journal":{{"id":"other","journal_number":"JV-1","memo":"Opening","status":"posted","currency":"THB"}},"lines":[{{"debit_minor":5}}],"history":[]}},"context":{{"companyId":"co1","permissions":["finance.read"]}}}}"#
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
    let foreign = Rec::new(
        200,
        r#"{"data":{"selectedTransaction":{"id":"bt1","external_id":"EXT-9","description":"Refund","transaction_date":"2026-01-15","amount_minor":-5000,"currency":"THB","match_status":"unmatched","matched_type":null,"matched_id":null,"version":2,"bank_account":"bank-1","statement_number":"S-1"},"payments":[]},"context":{}}"#,
    );
    let port = http(foreign.clone());
    let err = run(port.get_bank_match("foreign-1")).expect_err("foreign must fail");
    assert_eq!(
        err,
        FinanceError::Unavailable("malformed bank match".to_owned())
    );
    let calls = foreign.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/bank?match=foreign-1"
    );
    let blank = Rec::new(200, "{}");
    let port = http(blank.clone());
    let err = run(port.get_bank_match("  ")).expect_err("blank must fail");
    assert_eq!(
        err,
        FinanceError::Invalid("bank transaction id is required".to_owned())
    );
    assert!(blank.calls().is_empty());
}

#[test]
fn http_list_bank_transactions_denied_surfaces_as_forbidden() {
    let denied = Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access."}}"#,
    );
    let port = http(denied.clone());
    let err = run(port.list_bank_transactions(None)).expect_err("denied must fail");
    assert_eq!(err, FinanceError::Forbidden("No access.".to_owned()));
    let calls = denied.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/bank?view=unmatched"
    );
    let unauthenticated = http(Rec::new(
        401,
        r#"{"error":{"code":"UNAUTHORIZED","message":"Sign in."}}"#,
    ));
    let err = run(unauthenticated.list_bank_transactions(None))
        .expect_err("unauthenticated must fail");
    assert_eq!(err, FinanceError::Unauthorized);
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
            "companyId": "co1",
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
            due_date: None,
            outstanding_minor: None,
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
    let partial = http_post(PostRec::new(
        200,
        r#"{"data":{"id":"bt1","status":"matched","version":3,"matchedType":"payment"},"context":{}}"#,
    ));
    let err = run(partial.reconcile_bank("bt1", 2, "pay1", "evidence", &key))
        .expect_err("missing matchedId must fail");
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
        due_date: None,
        outstanding_minor: None,
    };
    let b = Invoice {
        id: "inv2".to_owned(),
        number: "INV-2".to_owned(),
        counterparty: "Northstar".to_owned(),
        total_minor: 200,
        currency: "THB".to_owned(),
        state: "draft".to_owned(),
        due_date: None,
        outstanding_minor: None,
    };
    let c = Invoice {
        id: "inv3".to_owned(),
        number: "INV-3".to_owned(),
        counterparty: "Third".to_owned(),
        total_minor: 300,
        currency: "THB".to_owned(),
        state: "draft".to_owned(),
        due_date: None,
        outstanding_minor: None,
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
        return_date: None,
        source_purchase: None,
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
                company_id: "co1".to_owned(),
                prepared_by: "user-1".to_owned(),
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
                company_id: "co1".to_owned(),
                prepared_by: "user-1".to_owned(),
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
        current_user_id: Some("user-2".to_owned()),
    }
}

fn book_body() -> String {
    r#"{"data":{"definitions":[{"id":"dim-1","code":"region","name":"Region","required":1,"status":"active","version":1}],"values":[{"id":"val-1","dimension_id":"dim-1","code":"north","name":"North","status":"active","version":1}],"rules":[{"id":"rule-1","company_id":"co1","prepared_by":"user-1","primary_chart_id":"chart-1","secondary_chart_id":"chart-2","primary_name":"Main","secondary_name":"Second","effective_date":"2026-01-01","status":"approved","version":2}],"mappings":[{"rule_id":"rule-1","primary_account_id":"acct-1","secondary_account_id":"acct-2"}],"charts":[{"id":"chart-1","name":"Main","base_currency":"THB"},{"id":"chart-2","name":"Second","base_currency":"THB"}],"accounts":[{"id":"acct-1","chart_id":"chart-1","code":"1000","name":"Cash"},{"id":"acct-2","chart_id":"chart-2","code":"1000","name":"Cash"}],"periods":[{"id":"per-1","name":"2026-01","start_date":"2026-01-01","end_date":"2026-01-31"}]},"context":{"role":"viewer","permissions":["finance.read"]}}"#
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
    assert_eq!(workspace.current_user_id, None);
    let with_user = http(Rec::new(
        200,
        &book_body().replace(
            r#""role":"viewer""#,
            r#""userId":"user-9","role":"viewer""#,
        ),
    ));
    let workspace = run(with_user.get_book_workspace()).expect("book workspace with user");
    assert_eq!(workspace.current_user_id.as_deref(), Some("user-9"));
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
    assert!(can_decide_book(
        draft_rule,
        &workspace.access,
        workspace.current_user_id.as_deref()
    ));
    assert_eq!(
        book_decide_note(
            draft_rule,
            &workspace.access,
            workspace.current_user_id.as_deref()
        ),
        None
    );
    let viewer = Access {
        read: true,
        write: true,
        approve: false,
        pay: false,
        role: Some("preparer".to_owned()),
    };
    assert!(!can_decide_book(
        draft_rule,
        &viewer,
        workspace.current_user_id.as_deref()
    ));
    let note = book_decide_note(draft_rule, &viewer, workspace.current_user_id.as_deref())
        .expect("viewer note");
    assert!(note.contains("finance.approve"), "{note}");
    let approved_rule = &workspace.rules[0];
    assert!(!can_decide_book(
        approved_rule,
        &workspace.access,
        workspace.current_user_id.as_deref()
    ));
    assert!(
        book_decide_note(
            approved_rule,
            &workspace.access,
            workspace.current_user_id.as_deref()
        )
        .expect("approved note")
        .contains("already approved")
    );
    let record = BookRecord {
        rule: draft_rule.clone(),
        mappings: Vec::new(),
        accounts: Vec::new(),
        access: workspace.access.clone(),
    };
    assert!(record.can_approve(workspace.current_user_id.as_deref()));
    assert!(!record.can_approve(Some("user-1")));
    assert!(!record.can_approve(None));
    assert!(!can_decide_book(draft_rule, &workspace.access, Some("user-1")));
    assert!(
        book_decide_note(draft_rule, &workspace.access, Some("user-1"))
            .expect("self-review note")
            .contains("self-review")
    );
    assert!(!can_decide_book(draft_rule, &workspace.access, None));
    assert!(
        book_decide_note(draft_rule, &workspace.access, None)
            .expect("unknown-viewer note")
            .contains("identity")
    );
    assert!(
        build_book_decision(
            draft_rule,
            &viewer,
            workspace.current_user_id.as_deref(),
            true,
            "Reviewed the opening"
        )
        .is_err()
    );
    assert!(
        build_book_decision(
            draft_rule,
            &workspace.access,
            workspace.current_user_id.as_deref(),
            true,
            "no"
        )
        .is_err()
    );
    assert!(
        build_book_decision(draft_rule, &workspace.access, Some("user-1"), true, "Reviewed the opening.")
            .is_err()
    );
    assert!(build_book_decision(draft_rule, &workspace.access, None, true, "Reviewed the opening.").is_err());
    let draft = build_book_decision(
        draft_rule,
        &workspace.access,
        workspace.current_user_id.as_deref(),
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
        company_id: "co1".to_owned(),
        prepared_by: "user-1".to_owned(),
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
    assert_eq!(FinanceTab::ALL.len(), 27);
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
    assert_eq!(FinanceTab::ALL.len(), 27);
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
    for section in [None, Some("overview")] {
        assert_eq!(record_section(section), Some("overview"));
    }
    for section in [
        Some(""),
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

#[test]
fn expense_new_http_allowed_record_and_wrong_tenant_fail_closed() {
    let body = |company: &str| {
        serde_json::json!({
            "data": {"expenses": [], "options": {}},
            "context": {
                "companyId": company,
                "role": "accountant",
                "permissions": ["expense.read", "expense.prepare"]
            }
        })
        .to_string()
    };
    let rec = Rec::new(200, &body("co1"));
    let port = http(rec.clone()).with_context_user("u-1");
    let loaded = run(load_expense_access(&port)).expect("allowed expense access");
    assert_eq!(
        loaded,
        Access {
            read: true,
            write: true,
            approve: false,
            pay: false,
            role: Some("accountant".to_owned()),
        }
    );
    assert!(can_create_expense(&loaded));
    assert_eq!(expense_new_denied_note(&loaded), None);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/expenses"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let foreign = Rec::new(200, &body("co-b"));
    let port = http(foreign.clone()).with_context_user("u-1");
    let loaded = run(load_expense_access(&port)).expect("foreign tenant reply fails closed");
    assert_eq!(loaded, Access::none());
    assert!(!can_create_expense(&loaded));
    assert_eq!(
        expense_new_denied_note(&loaded).as_deref(),
        Some("Your role cannot create expenses.")
    );
    let calls = foreign.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/expenses"
    );
}

#[test]
fn invoice_callers_gate_denied_read_and_fail_closed_on_reload_errors() {
    let record_actionable =
        |got: &Option<Result<Option<InvoiceDetail>, FinanceError>>| -> bool {
            match view(got.as_ref()) {
                View::Ready(Some(detail)) => {
                    invoice_denied_note(&detail.access).is_none() && can_void(detail)
                }
                _ => false,
            }
        };
    let list_actionable =
        |came: &Option<(String, Result<Option<InvoiceDetail>, FinanceError>)>, id: &str| -> bool {
            match fresh(came, id) {
                Some(Ok(Some(detail))) => {
                    detail.invoice.id == id
                        && invoice_denied_note(&detail.access).is_none()
                        && can_void(detail)
                }
                _ => false,
            }
        };
    let baseline = invoice_detail("draft");
    assert!(can_void(&baseline));
    assert_eq!(invoice_denied_note(&baseline.access), None);
    let record_got: Option<Result<Option<InvoiceDetail>, FinanceError>> =
        Some(Ok(Some(baseline.clone())));
    assert!(record_actionable(&record_got));
    let list_came: Option<(String, Result<Option<InvoiceDetail>, FinanceError>)> =
        Some(("inv1".to_owned(), Ok(Some(baseline))));
    assert!(list_actionable(&list_came, "inv1"));
    assert!(fresh(&list_came, "inv2").is_none());
    assert!(!list_actionable(&list_came, "inv2"));
    let pending_record: Option<Result<Option<InvoiceDetail>, FinanceError>> = None;
    assert!(matches!(view(pending_record.as_ref()), View::Wait));
    assert!(!record_actionable(&pending_record));
    let pending_list: Option<(String, Result<Option<InvoiceDetail>, FinanceError>)> = None;
    assert!(!list_actionable(&pending_list, "inv1"));
    let mut mismatch = invoice_detail("draft");
    mismatch.invoice.id = "inv2".to_owned();
    assert!(can_void(&mismatch));
    let mismatch_came: Option<(String, Result<Option<InvoiceDetail>, FinanceError>)> =
        Some(("inv1".to_owned(), Ok(Some(mismatch))));
    assert!(!list_actionable(&mismatch_came, "inv1"));
    let mut viewer = invoice_detail("draft");
    viewer.access.write = false;
    assert_eq!(invoice_denied_note(&viewer.access), None);
    assert!(!can_void(&viewer));
    let viewer_record: Option<Result<Option<InvoiceDetail>, FinanceError>> =
        Some(Ok(Some(viewer.clone())));
    assert!(!record_actionable(&viewer_record));
    let viewer_list: Option<(String, Result<Option<InvoiceDetail>, FinanceError>)> =
        Some(("inv1".to_owned(), Ok(Some(viewer))));
    assert!(!list_actionable(&viewer_list, "inv1"));
    for error in [
        FinanceError::Unauthorized,
        FinanceError::Forbidden("denied".to_owned()),
        FinanceError::Unavailable("down".to_owned()),
    ] {
        let record_got: Option<Result<Option<InvoiceDetail>, FinanceError>> =
            Some(Err(error.clone()));
        assert!(matches!(view(record_got.as_ref()), View::Fail(_)));
        assert!(!record_actionable(&record_got));
        let list_came: Option<(String, Result<Option<InvoiceDetail>, FinanceError>)> =
            Some(("inv1".to_owned(), Err(error)));
        assert!(matches!(fresh(&list_came, "inv1"), Some(Err(_))));
        assert!(!list_actionable(&list_came, "inv1"));
    }
    let mut write_only = invoice_detail("draft");
    write_only.access = Access {
        read: false,
        write: true,
        approve: false,
        pay: false,
        role: Some("accountant".to_owned()),
    };
    assert!(can_void(&write_only));
    let mut denied_none = invoice_detail("draft");
    denied_none.access = Access::none();
    for denied in [write_only, denied_none] {
        assert_eq!(
            invoice_denied_note(&denied.access).as_deref(),
            Some("Your role cannot view this invoice.")
        );
        let record_got: Option<Result<Option<InvoiceDetail>, FinanceError>> =
            Some(Ok(Some(denied.clone())));
        assert!(!record_actionable(&record_got));
        let list_came: Option<(String, Result<Option<InvoiceDetail>, FinanceError>)> =
            Some(("inv1".to_owned(), Ok(Some(denied))));
        assert!(!list_actionable(&list_came, "inv1"));
    }
}

#[test]
fn group_source_record_allowed_mismatch_missing_and_tenant_denied() {
    let body = r#"{"data":{"journal":{"id":"j1","journal_number":"JV-1","memo":"Retained","status":"posted","currency":"THB","version":2,"chart_id":"c1","period_id":"p1","entry_date":"2026-01-15","source_type":"manual","is_opening":0,"fx_rate_micros":1000000},"lines":[{"account_id":"a1","debit_minor":100},{"account_id":"a2","debit_minor":0,"credit_minor":100}],"history":[]},"context":{"role":"accountant","permissions":["finance.read"]}}"#;
    let rec = Rec::new(200, body);
    let port = http(rec.clone());
    let detail = run(port.get_journal_detail("j1"))
        .expect("journal read")
        .expect("some journal");
    assert_eq!(group_source_denied_note(&detail.access), None);
    let detail_opt = Some(detail);
    let shown = group_source_journal(&detail_opt, "j1").expect("source journal");
    assert_eq!(shown.journal.id, "j1");
    assert_eq!(shown.journal.number, "JV-1");
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/journals/j1"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(
        header(&calls[0].2, "x-erpx-context-assignment"),
        Some("asg1")
    );
    let mismatch = http(Rec::new(200, body));
    let err = run(mismatch.get_journal_detail("j-other")).expect_err("foreign id must fail");
    assert_eq!(
        err,
        FinanceError::Unavailable("journal id mismatch".to_owned())
    );
    let missing = http(Rec::new(
        404,
        r#"{"error":{"code":"JOURNAL_NOT_FOUND","message":"Journal not found."}}"#,
    ));
    let absent = run(missing.get_journal_detail("j-gone")).expect("missing read");
    assert_eq!(absent, None);
    assert_eq!(group_source_journal(&absent, "j-gone"), None);
    let denied = http(Rec::new(
        200,
        r#"{"data":{"journal":{"id":"j1","journal_number":"JV-1","memo":"Retained","status":"posted","currency":"THB","version":2,"chart_id":"c1","period_id":"p1","entry_date":"2026-01-15","source_type":"manual","is_opening":0,"fx_rate_micros":1000000},"lines":[{"account_id":"a1","debit_minor":100},{"account_id":"a2","debit_minor":0,"credit_minor":100}],"history":[]},"context":{"role":"accountant","permissions":[]}}"#,
    ));
    let detail = run(denied.get_journal_detail("j1"))
        .expect("journal read")
        .expect("some journal");
    assert_eq!(
        group_source_denied_note(&detail.access).as_deref(),
        Some("Your role cannot view retained group journals.")
    );
    let foreign = Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    );
    let port = http(foreign.clone());
    let err = run(port.get_journal_detail("j1")).expect_err("tenant denied must fail");
    assert_eq!(err, FinanceError::Forbidden("No access".to_owned()));
    let calls = foreign.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/journals/j1"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn group_edition_source_journal_allowed_wrong_id_and_wrong_tenant_denied() {
    let line = |id: &str, debit: i64, credit: i64| {
        serde_json::json!({
            "id": id, "account_id": format!("acct-{id}"), "code": "1000", "name": "Cash",
            "debit_minor": debit, "credit_minor": credit,
            "base_debit_minor": debit, "base_credit_minor": credit,
            "dimension_json": "{\"costCenter\":\"ops\"}", "journal_id": "journal-1",
            "version": 2, "entry_date": "2026-01-15", "status": "posted",
            "source_type": "manual", "source_id": null, "currency": "THB",
            "memo": "Opening retained journal"
        })
    };
    let proof = serde_json::json!({
        "entities": [{
            "registration": {"company_id": "co-1", "reporting_name": "Acme Holding",
                "chart_name": "Standard chart", "base_currency": "THB"},
            "lines": [line("line-1", 10_000, 0), line("line-2", 0, 10_000)]
        }]
    });
    let body = serde_json::json!({
        "data": {"editions": [{
            "id": "edition-1", "holding_id": "holding-1", "company_id": "co-1",
            "edition": 1, "status": "approved", "currency": "THB", "version": 2,
            "source_json": proof.to_string()
        }]},
        "context": {"role": "accountant", "userId": "user-9", "permissions": ["finance.read"]}
    })
    .to_string();
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let outcome = run(port.get_group_edition_source_journal("edition-1", "journal-1"))
        .expect("allowed source journal");
    let GroupEditionSourceJournalOutcome::Found(detail) = outcome else {
        panic!("expected found group edition source journal");
    };
    assert_eq!(detail.edition_id, "edition-1");
    assert_eq!(detail.journal_id, "journal-1");
    assert_eq!(detail.company_id, "co-1");
    assert_eq!(detail.memo, "Opening retained journal");
    assert_eq!(detail.lines.len(), 2);
    assert_eq!(detail.lines[0].debit_minor, 10_000);
    assert!(detail.access.read);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/group-editions"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let port = http(Rec::new(200, &body));
    assert_eq!(
        run(port.get_group_edition_source_journal("edition-1", "journal-404"))
            .expect("wrong journal id"),
        GroupEditionSourceJournalOutcome::Missing
    );
    let port = http(Rec::new(200, &body));
    assert_eq!(
        run(port.get_group_edition_source_journal("edition-404", "journal-1"))
            .expect("wrong edition id"),
        GroupEditionSourceJournalOutcome::Missing
    );
    let foreign = Rec::new(
        403,
        r#"{"error":{"code":"HOLDING_FINANCE_REQUIRED","message":"Group reporting requires Holding Finance authority."}}"#,
    );
    let port = http(foreign);
    assert_eq!(
        run(port.get_group_edition_source_journal("edition-1", "journal-1"))
            .expect("wrong tenant denied"),
        GroupEditionSourceJournalOutcome::Denied
    );
}

#[test]
fn group_edition_flow_builders_and_gates() {
    use erpx_finance_product_ui::port::{
        Access, GroupDocumentLine, GroupOwnership, GroupPair, GroupPeriodOption,
    };
    use erpx_finance_product_ui::screens::{
        build_acquisition_prepare, build_group_pair_prepare, build_ownership_prepare,
        group_can_revise_evidence, group_effective_periods, group_evidence_can_decide,
        group_mapping_default, group_pair_actions, group_pair_can_decide, group_percent_text,
    };
    let document = |company: &str, journal: &str, account: &str, amount: i64| GroupDocumentLine {
        journal_id: journal.into(),
        company_id: company.into(),
        chart_id: "chart-1".into(),
        entry_date: "2026-01-15".into(),
        currency: "THB".into(),
        source_type: "manual".into(),
        source_id: None,
        memo: Some("Wire".into()),
        reporting_name: "Co".into(),
        account_id: account.into(),
        code: "1000".into(),
        name: "Cash".into(),
        category: "asset".into(),
        amount_minor: amount,
    };
    let documents = vec![
        document("co-1", "journal-1", "acct-1", -5000),
        document("co-2", "journal-2", "acct-2", 5000),
    ];
    let pair = build_group_pair_prepare(
        &documents,
        "0",
        "1",
        "IC-1",
        "Matching wires",
    )
    .expect("pair input");
    assert_eq!(pair.currency, "THB");
    assert_eq!(pair.amount, "50.00");
    assert_eq!(pair.source.journal_id, "journal-1");
    assert_eq!(pair.target.company_id, "co-2");
    assert!(build_group_pair_prepare(&documents, "0", "0", "IC-1", "Matching wires").is_err());
    assert!(build_group_pair_prepare(&documents, "9", "1", "IC-1", "Matching wires").is_err());
    let ownership_input = build_ownership_prepare(
        "co-1",
        "co-2",
        "subsidiary",
        "75",
        "75.00",
        "Controls the board",
        "2026-02-01",
        "",
        Some(("own-1".into(), 2)),
        "Dated revision",
    )
    .expect("ownership input");
    assert_eq!(ownership_input.ownership_bps, 7500);
    assert_eq!(ownership_input.effective_to, None);
    assert_eq!(ownership_input.parent_version, Some(2));
    assert!(build_ownership_prepare(
        "co-1",
        "co-2",
        "equity",
        "0",
        "0",
        "Controls the board",
        "2026-02-01",
        "",
        None,
        "Equity interest",
    )
    .is_err());
    let ownership_row = GroupOwnership {
        id: "own-1".into(),
        investor_company: "co-1".into(),
        investee_company: "co-2".into(),
        investor_name: "Acme".into(),
        investee_name: "Sub".into(),
        accounting_method: "subsidiary".into(),
        ownership_bps: 7500,
        voting_bps: 7500,
        effective_from: "2026-01-01".into(),
        effective_to: None,
        status: "approved".into(),
        version: 3,
        control_assessment: "Controls the board".into(),
        prepared_by: Some("user-1".into()),
        source_hash: Some("hash".into()),
        source_json: None,
    };
    let acquisition_input = build_acquisition_prepare(
        std::slice::from_ref(&ownership_row),
        "own-1",
        "2026-01-01",
        "thb",
        "1000.00",
        "",
        "proportionate",
        "",
        "800.00",
        "0.00",
        "CGU-1",
        None,
        "Initial acquisition",
    )
    .expect("acquisition input");
    assert_eq!(acquisition_input.ownership_version, 3);
    assert_eq!(acquisition_input.previous_interest, "0.00");
    assert!(build_acquisition_prepare(
        std::slice::from_ref(&ownership_row),
        "own-404",
        "2026-01-01",
        "THB",
        "1.00",
        "0.00",
        "proportionate",
        "0.00",
        "1.00",
        "0.00",
        "CGU-1",
        None,
        "Initial acquisition",
    )
    .is_err());
    assert_eq!(group_pair_actions("draft"), ["confirm", "reject"]);
    assert_eq!(group_pair_actions("confirmed"), ["reverse"]);
    assert!(group_pair_actions("reversed").is_empty());
    let approve = Access {
        read: true,
        write: true,
        approve: true,
        pay: false,
        role: None,
    };
    let pair_row = GroupPair {
        id: "pair-1".into(),
        reference: "IC-1".into(),
        status: "draft".into(),
        version: 1,
        currency: "THB".into(),
        amount_minor: 5000,
        prepared_by: Some("user-1".into()),
        source_company_id: "co-1".into(),
        target_company_id: "co-2".into(),
    };
    assert!(group_pair_can_decide(&pair_row, &approve, Some("user-2")));
    assert!(!group_pair_can_decide(&pair_row, &approve, Some("user-1")));
    assert!(!group_pair_can_decide(&pair_row, &approve, None));
    assert!(group_evidence_can_decide("draft", Some("user-1"), &approve, Some("user-2")));
    assert!(!group_evidence_can_decide("approved", Some("user-1"), &approve, Some("user-2")));
    assert!(group_can_revise_evidence("approved", Some("hash")));
    assert!(!group_can_revise_evidence("approved", None));
    assert!(!group_can_revise_evidence("draft", Some("hash")));
    assert_eq!(group_percent_text(7500), "75");
    assert_eq!(group_percent_text(6000), "60");
    assert_eq!(group_percent_text(6025), "60.25");
    assert_eq!(group_percent_text(6050), "60.5");
    let account = erpx_finance_product_ui::port::GroupAccountOption {
        id: "acct-1".into(),
        company_id: "co-1".into(),
        chart_id: "chart-1".into(),
        code: "4000/1".into(),
        name: "Sales".into(),
        category: "revenue".into(),
        reporting_name: "Acme".into(),
        status: "active".into(),
    };
    let (code, name, fx) = group_mapping_default(&account);
    assert_eq!(code, "revenue_4000_1");
    assert_eq!(name, "Sales");
    assert_eq!(fx, "average");
    let periods = vec![
        GroupPeriodOption {
            id: "p1".into(),
            company_id: "co-1".into(),
            name: "Jan".into(),
            start_date: "2026-01-01".into(),
            end_date: "2026-01-31".into(),
        },
        GroupPeriodOption {
            id: "p2".into(),
            company_id: "co-1".into(),
            name: "Feb".into(),
            start_date: "2026-02-01".into(),
            end_date: "2026-02-28".into(),
        },
    ];
    assert_eq!(
        group_effective_periods(&periods, None, "2026-01-01", "2026-02-28"),
        ["p1", "p2"]
    );
    assert_eq!(
        group_effective_periods(
            &periods,
            Some(&vec!["p2".to_owned()]),
            "2026-01-01",
            "2026-02-28",
        ),
        ["p2"]
    );
}

#[test]
fn sales_settings_allowed_edition_foreign_context_unknown_usable_denied() {
    let value = serde_json::json!({
        "data": {
            "editions": [
                {"id":"def-1","company_id":"co1","chart_id":"chart-1","currency":"THB","receivable_account_id":"acct-ar","revenue_account_id":"acct-rev","tax_account_id":"acct-tax","status":"approved","version":2,"reason":"Approved company sales accounts","created_by":"user-1","reviewed_by":"user-9","created_at":1,"updated_at":2,"review_reason":"Checked against the chart"}
            ],
            "options": {
                "charts": [{"id":"chart-1","name":"Primary","base_currency":"THB","status":"active"}],
                "accounts": [{"id":"acct-ar","chart_id":"chart-1","code":"1100","name":"Receivables","category":"asset","currency":"THB","status":"active","control_kind":"receivable"}],
                "parties": [{"id":"party-1","name":"Acme Co","kind":"customer","status":"active"}]
            },
            "usableDefaults": ["def-1"],
            "issues": [{"currency":"USD","message":"No approved sales defaults for USD."}]
        },
        "context": {"companyId": "co1", "permissions": ["finance.read"], "userId": "user-9"}
    });
    let body = value.to_string();
    let rec = Rec::new(200, &body);
    let port = http(rec.clone());
    let ws = run(port.get_sales_defaults_workspace()).expect("allowed sales defaults workspace");
    let picked = ws
        .editions
        .iter()
        .find(|edition| edition.id == "def-1")
        .expect("allowed edition");
    assert_eq!(
        sales_defaults_edition_line(picked),
        "THB | approved | v2 | Approved company sales accounts"
    );
    assert_eq!(
        usable_sales_default(&ws, "THB").map(|edition| edition.id.as_str()),
        Some("def-1")
    );
    assert_eq!(ws.viewer_id.as_deref(), Some("user-9"));
    assert_eq!(
        ws.access,
        Access {
            read: true,
            write: false,
            approve: false,
            pay: false,
            role: None,
        }
    );
    assert!(!can_prepare_sales_defaults(&ws.access));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/sales/defaults"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    assert_eq!(usable_sales_default(&ws, "USD"), None);
    assert_eq!(ws.issues[0].currency, "USD");
    let foreign = Rec::new(
        403,
        r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
    );
    let port = http(foreign.clone());
    let err = run(port.get_sales_defaults_workspace()).expect_err("wrong tenant denied");
    assert_eq!(err, FinanceError::Forbidden("No access".to_owned()));
    let calls = foreign.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/sales/defaults"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let stale = FinanceError::Unavailable(
        "work context changed (WORK_CONTEXT_CHANGED): reload before reading or writing".to_owned(),
    );
    let mut foreign_company = value.clone();
    foreign_company["context"]["companyId"] = serde_json::json!("co-b");
    assert_eq!(
        run(http(Rec::new(200, &foreign_company.to_string())).get_sales_defaults_workspace())
            .expect_err("foreign company denied"),
        stale
    );
    let mut foreign_user = value.clone();
    foreign_user["context"]["userId"] = serde_json::json!("user-2");
    assert_eq!(
        run(
            http(Rec::new(200, &foreign_user.to_string()))
                .with_context_user("user-9")
                .get_sales_defaults_workspace()
        )
        .expect_err("foreign user denied"),
        stale
    );
    let mut unknown_usable = value;
    unknown_usable["data"]["usableDefaults"] = serde_json::json!(["def-404"]);
    assert_eq!(
        run(http(Rec::new(200, &unknown_usable.to_string())).get_sales_defaults_workspace())
            .expect_err("unknown usable denied"),
        FinanceError::Unavailable("malformed sales defaults workspace".to_owned())
    );
}

#[derive(Clone)]
struct CasePort(Arc<dyn FinancePort>);

impl PartialEq for CasePort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, PartialEq, Props)]
struct CaseRecordProps {
    port: CasePort,
    holding_slug: String,
    id: String,
}

fn case_record_root(props: CaseRecordProps) -> Element {
    CollectionCaseRecord(props.port.0, props.holding_slug, props.id)
}

fn collect_case_texts(out: &mut Vec<String>, mutations: &Mutations) {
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

fn render_case(port: HttpFinancePort<Rec>, id: &str) -> Vec<String> {
    let mut dom = VirtualDom::new_with_props(
        case_record_root,
        CaseRecordProps {
            port: CasePort(Arc::new(port)),
            holding_slug: "acme".to_owned(),
            id: id.to_owned(),
        },
    );
    let mut texts = Vec::new();
    collect_case_texts(&mut texts, &dom.rebuild_to_vec());
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect_case_texts(&mut texts, &mutations);
        if done {
            break;
        }
    }
    texts
}

fn case_has(texts: &[String], needle: &str) -> bool {
    texts.iter().any(|text| text.contains(needle))
}

#[test]
fn collection_case_record_allowed_and_rejects_wrong_id_and_tenant() {
    let body = r#"{"data":{"asOf":"2026-02-10","invoices":[{"id":"inv-1","invoice_number":"INV-1","due_date":"2026-01-01","currency":"THB","outstanding_minor":107000,"version":3,"party_name":"Acme Co"}],"cases":[{"id":"case-1","company_id":"co1","invoice_id":"inv-1","invoice_version":3,"current_invoice_version":3,"as_of_date":"2026-02-10","stage":"overdue_7","amount_minor":107000,"currency":"THB","message":"Please settle invoice INV-1.","status":"draft","version":1,"prepared_by":"user-1","reviewed_by":null,"review_reason":null,"parent_case_id":null,"revision_number":null,"revision_reason":null,"is_current":1}],"pages":{"invoices":{"nextCursor":null,"previousCursor":null},"cases":{"nextCursor":null,"previousCursor":null}}},"context":{"companyId":"co1","permissions":["finance.read"],"userId":"user-9"}}"#;
    let rec = Rec::new(200, body);
    let ws = run(http(rec.clone()).get_collection_workspace(None, None, None))
        .expect("collection workspace");
    let allowed = ws
        .cases
        .iter()
        .find(|case| case.id == "case-1")
        .expect("allowed case");
    assert_eq!(allowed.invoice_id, "inv-1");
    assert_eq!(allowed.status, "draft");
    assert_eq!(allowed.amount_minor, 107000);
    let allowed_texts = render_case(http(Rec::new(200, body)), "case-1");
    assert!(case_has(&allowed_texts, "Case case-1"));
    assert!(case_has(
        &allowed_texts,
        "Invoice inv-1 · stage overdue_7 · draft · version 1"
    ));
    assert!(case_has(&allowed_texts, "Please settle invoice INV-1."));
    assert!(!case_has(
        &allowed_texts,
        "It may belong to another workspace, or it may no longer exist."
    ));
    let wrong_texts = render_case(http(Rec::new(200, body)), "case-404");
    assert!(case_has(
        &wrong_texts,
        "It may belong to another workspace, or it may no longer exist."
    ));
    assert!(!case_has(&wrong_texts, "Case case-1"));
    assert!(!case_has(&wrong_texts, "Please settle invoice INV-1."));
    assert!(!case_has(&wrong_texts, "1,070.00 THB"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/collection-cases"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let foreign = Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    );
    let port = HttpFinancePort::new(
        "http://127.0.0.1:4100",
        "northstar",
        vec![("host".to_owned(), "northstar.jesadakorn.com".to_owned())],
        foreign.clone(),
    )
    .with_context(ctx());
    let err = run(port.get_collection_workspace(None, None, None))
        .expect_err("wrong tenant denied");
    assert_eq!(err, FinanceError::NotFound);
    let calls = foreign.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/finance/collection-cases"
    );
}

#[derive(Clone, PartialEq, Props)]
struct BillRecordProps {
    port: CasePort,
    holding_slug: String,
    id: String,
}

fn bill_record_root(props: BillRecordProps) -> Element {
    BusinessBillRecord(props.port.0, props.holding_slug, props.id)
}

fn render_bill(port: HttpFinancePort<Rec>, id: &str) -> Vec<String> {
    let mut dom = VirtualDom::new_with_props(
        bill_record_root,
        BillRecordProps {
            port: CasePort(Arc::new(port)),
            holding_slug: "acme".to_owned(),
            id: id.to_owned(),
        },
    );
    let mut texts = Vec::new();
    collect_case_texts(&mut texts, &dom.rebuild_to_vec());
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect_case_texts(&mut texts, &mutations);
        if done {
            break;
        }
    }
    texts
}

#[test]
fn business_bill_record_allowed_and_rejects_wrong_id_and_tenant() {
    assert_eq!(record_section(None), Some("overview"));
    assert_eq!(record_section(Some("overview")), Some("overview"));
    assert_eq!(record_section(Some("history")), None);
    let body = r#"{"data":{"contracts":[],"bills":[{"id":"bill-1","contract_id":"contract-1","root_id":"contract-1","contract_version":2,"billing_key":"2026-09","service_from":"2026-09-16","service_to":"2026-09-30","invoice_id":"inv-1","invoice_number":"INV-1","invoice_status":"draft","current_invoice_version":1,"source_hash":"bhash","is_current":1,"result_json":"{\"subtotal\":\"100.01\",\"tax\":\"7.00\",\"total\":\"107.01\"}","input_json":"{\"month\":\"2026-09\",\"invoiceDate\":\"2026-09-16\",\"dueDate\":\"2026-09-30\",\"usageUnits\":0,\"usageEvidence\":\"\"}","version":1,"created_by":"user-1"}],"recognitions":[],"accounts":[],"parties":[],"charts":[],"periods":[],"corrections":[]},"context":{"permissions":["finance.read"],"userId":"user-9"}}"#;
    let rec = Rec::new(200, body);
    let ws = run(http(rec.clone()).get_business_contract_workspace()).expect("contract workspace");
    assert_eq!(ws.bills.len(), 1);
    assert_eq!(ws.bills[0].id, "bill-1");
    assert_eq!(ws.bills[0].contract_id, "contract-1");
    assert_eq!(ws.bills[0].total, "107.01");
    let allowed_texts = render_bill(http(Rec::new(200, body)), "bill-1");
    assert!(case_has(&allowed_texts, "Business bill"));
    assert!(case_has(
        &allowed_texts,
        "INV-1 | draft | 2026-09-16 to 2026-09-30 | subtotal 100.01 | VAT 7.00 | total 107.01 | edition 1"
    ));
    assert!(case_has(
        &allowed_texts,
        "Contract contract-1 · billing key 2026-09 · contract version 2"
    ));
    assert!(case_has(&allowed_texts, "Evidence bhash"));
    assert!(case_has(&allowed_texts, "Invoice inv-1"));
    assert!(!case_has(
        &allowed_texts,
        "It may belong to another workspace, or it may no longer exist."
    ));
    let wrong_texts = render_bill(http(Rec::new(200, body)), "bill-404");
    assert!(case_has(
        &wrong_texts,
        "It may belong to another workspace, or it may no longer exist."
    ));
    assert!(!case_has(&wrong_texts, "INV-1 | draft"));
    assert!(!case_has(&wrong_texts, "Evidence bhash"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/business-contracts"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let foreign = Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    );
    let port = HttpFinancePort::new(
        "http://127.0.0.1:4100",
        "northstar",
        vec![("host".to_owned(), "northstar.jesadakorn.com".to_owned())],
        foreign.clone(),
    )
    .with_context(ctx());
    let err = run(port.get_business_contract_workspace()).expect_err("wrong tenant denied");
    assert_eq!(err, FinanceError::NotFound);
    let calls = foreign.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/finance/business-contracts"
    );
}

#[test]
fn business_bill_recognition_actions_gate_by_role_and_maker_checker() {
    let recognition_body = |prepared_by: &str, permissions: serde_json::Value, user_id: &str| {
        serde_json::json!({
            "data": {
                "contracts": [],
                "bills": [{
                    "id": "bill-1", "contract_id": "contract-1", "root_id": "contract-1",
                    "contract_version": 2, "billing_key": "2026-09",
                    "service_from": "2026-09-16", "service_to": "2026-09-30",
                    "invoice_id": "inv-1", "invoice_number": "INV-1", "invoice_status": "posted",
                    "current_invoice_version": 1, "source_hash": "bhash", "is_current": 1,
                    "result_json": serde_json::json!({
                        "subtotal": "100.01", "tax": "7.00", "total": "107.01",
                        "items": [
                            {"key": "support:2026-09-30", "obligationKey": "support", "name": "Support", "date": "2026-09-30", "accountId": "acct-rev", "amount": "37.51"},
                            {"key": "setup:2026-09-16", "obligationKey": "setup", "name": "Setup", "date": "2026-09-16", "accountId": "acct-rev", "amount": "62.50"},
                            {"key": "hosting:2026-09-30", "obligationKey": "hosting", "name": "Hosting", "date": "2026-09-30", "accountId": "acct-rev", "amount": "10.00"}
                        ]
                    }).to_string(),
                    "input_json": "{\"invoiceDate\":\"2026-09-16\",\"dueDate\":\"2026-09-30\",\"usageUnits\":0,\"usageEvidence\":\"\"}",
                    "version": 1, "created_by": "user-2"
                }],
                "recognitions": [
                    {"id": "recognition-1", "billing_run_id": "bill-1", "item_key": "support:2026-09-30", "due_date": "2026-09-30", "entry_date": "2026-09-30", "period_id": "period-1", "amount_minor": 3751, "account_id": "acct-rev", "status": "draft", "version": 1, "prepared_by": prepared_by, "reviewed_by": null, "reason": "September service allocation", "journal_id": null, "reversal_journal_id": null},
                    {"id": "recognition-2", "billing_run_id": "bill-1", "item_key": "setup:2026-09-16", "due_date": "2026-09-16", "entry_date": "2026-09-16", "period_id": "period-1", "amount_minor": 6250, "account_id": "acct-rev", "status": "posted", "version": 2, "prepared_by": prepared_by, "reviewed_by": "user-9", "reason": "Setup delivered", "journal_id": "journal-1", "reversal_journal_id": null}
                ],
                "accounts": [], "parties": [], "charts": [],
                "periods": [{"id": "period-1", "name": "Sep 2026", "start_date": "2026-09-01", "end_date": "2026-09-30"}],
                "corrections": []
            },
            "context": {"permissions": permissions, "userId": user_id}
        })
        .to_string()
    };
    let full = render_bill(http(Rec::new(200, &recognition_body("user-2", serde_json::json!(["finance.read", "finance.write", "finance.approve"]), "user-9"))), "bill-1");
    assert!(case_has(&full, "Decide recognition"), "{:?}", full);
    assert!(case_has(&full, "Post recognition"));
    assert!(case_has(&full, "Reverse recognition"));
    assert!(case_has(&full, "Prepare reversal"));
    assert!(case_has(&full, "Posted journal journal-1"));
    assert!(case_has(&full, "Prepare recognition"));
    assert!(case_has(&full, "hosting:2026-09-30"));
    let maker = render_bill(http(Rec::new(200, &recognition_body("user-9", serde_json::json!(["finance.read", "finance.write", "finance.approve"]), "user-9"))), "bill-1");
    assert!(case_has(&maker, "No recognition decision is available for your role on this recognition."));
    assert!(case_has(&maker, "No recognition reversal is available for your role on this recognition."));
    assert!(!case_has(&maker, "Post recognition"));
    let reader = render_bill(http(Rec::new(200, &recognition_body("user-2", serde_json::json!(["finance.read"]), "user-9"))), "bill-1");
    assert!(!case_has(&reader, "Prepare recognition"));
    assert!(case_has(&reader, "No recognition decision is available for your role on this recognition."));
}

#[derive(Clone, PartialEq, Props)]
struct AssetPolicyProps {
    port: CasePort,
    holding_slug: String,
}

fn asset_policies_root(props: AssetPolicyProps) -> Element {
    AssetPolicies(props.port.0, props.holding_slug)
}

fn render_asset_policies(port: HttpFinancePort<Rec>, slug: &str) -> Vec<String> {
    let mut dom = VirtualDom::new_with_props(
        asset_policies_root,
        AssetPolicyProps {
            port: CasePort(Arc::new(port)),
            holding_slug: slug.to_owned(),
        },
    );
    let mut texts = Vec::new();
    collect_case_texts(&mut texts, &dom.rebuild_to_vec());
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect_case_texts(&mut texts, &mutations);
        if done {
            break;
        }
    }
    texts
}

#[derive(Clone, PartialEq, Props)]
struct AssetPolicyRecordProps {
    port: CasePort,
    holding_slug: String,
    id: String,
    section: Option<String>,
}

fn asset_policy_record_root(props: AssetPolicyRecordProps) -> Element {
    AssetPolicyRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn render_asset_policy_record(
    port: HttpFinancePort<Rec>,
    slug: &str,
    id: &str,
    section: Option<&str>,
) -> Vec<String> {
    let mut dom = VirtualDom::new_with_props(
        asset_policy_record_root,
        AssetPolicyRecordProps {
            port: CasePort(Arc::new(port)),
            holding_slug: slug.to_owned(),
            id: id.to_owned(),
            section: section.map(str::to_owned),
        },
    );
    let mut texts = Vec::new();
    collect_case_texts(&mut texts, &dom.rebuild_to_vec());
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect_case_texts(&mut texts, &mutations);
        if done {
            break;
        }
    }
    texts
}

#[test]
fn asset_policy_record_allowed_and_rejects_wrong_id_and_tenant() {
    assert_eq!(record_section(None), Some("overview"));
    assert_eq!(record_section(Some("overview")), Some("overview"));
    assert_eq!(record_section(Some("history")), None);
    let content = serde_json::json!({
        "assetId": "asset-1",
        "expectedVersion": 3,
        "books": [
            {"chartId": "chart-1", "policy": {"method": "straight_line"}},
            {"chartId": "chart-2", "policy": {"method": "units_of_production", "totalUnits": 10000}}
        ],
        "dimensions": {"region": "central"},
        "reason": "Reviewed useful life and residual now"
    });
    let basis = serde_json::json!({
        "ordinal": 4,
        "throughDate": "2026-04-30",
        "books": [{"chartId": "chart-1", "accumulated": "40.00", "units": 0}]
    });
    let result = serde_json::json!({
        "ordinal": 5,
        "units": 0,
        "books": [{"chartId": "chart-1", "amount": "10.00", "accumulated": "50.00", "units": 0}]
    });
    let body = serde_json::json!({
        "data": {
            "policies": [{
                "id": "pol-1", "company_id": "co-1", "asset_id": "asset-1",
                "parent_id": null, "version": 1, "status": "active",
                "content_json": content.to_string(), "source_hash": "hash-1",
                "prepared_by": "preparer-1", "reviewed_by": "reviewer-1",
                "reason": "Reviewed useful life and residual now",
                "basis_json": basis.to_string(), "created_at": 1, "updated_at": 2
            }],
            "runs": [{
                "id": "run-1", "company_id": "co-1", "asset_id": "asset-1",
                "policy_id": "pol-1", "ordinal": 5, "entry_date": "2026-05-31",
                "version": 2, "status": "posted", "input_json": "{}",
                "result_json": result.to_string(), "source_hash": "hash-2",
                "journal_ids_json": "[{\"id\":\"journal-1\",\"sourceType\":\"asset_policy\"}]",
                "reversal_ids_json": "[]",
                "prepared_by": "preparer-1", "reviewed_by": "reviewer-1",
                "reason": "Monthly depreciation", "created_at": 3, "updated_at": 4
            }],
            "assets": [{
                "id": "asset-1", "company_id": "co-1", "asset_number": "A-1",
                "name": "Machine", "account_id": "acct-1", "chart_id": "chart-1",
                "currency": "THB", "status": "in_service", "version": 3,
                "in_service_date": "2026-01-15", "accumulated_depreciation_minor": 4000,
                "completed_depreciation_months": 4
            }],
            "books": [
                {"id": "chart-1", "name": "Primary", "primary_chart_id": null},
                {"id": "chart-2", "name": "Secondary", "primary_chart_id": "chart-1"}
            ],
            "periods": [{
                "id": "period-1", "name": "May 2026",
                "start_date": "2026-05-01", "end_date": "2026-05-31"
            }]
        },
        "context": {
            "userId": "reviewer-1", "role": "accountant",
            "permissions": ["finance.read", "finance.write", "finance.approve"]
        }
    })
    .to_string();
    let rec = Rec::new(200, &body);
    let ws = run(http(rec.clone()).get_asset_policy_workspace()).expect("asset policy workspace");
    let rows: Vec<_> = ws
        .policies
        .iter()
        .map(|policy| asset_policy_row(policy, &ws))
        .collect();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, "pol-1");
    assert_eq!(rows[0].title, "A-1 · Machine");
    assert_eq!(
        rows[0].sub,
        "active · Primary Straight line · Secondary Units of production"
    );
    assert_eq!(rows[0].amount, "v1");
    let allowed_texts = render_asset_policies(http(Rec::new(200, &body)), "acme");
    assert!(case_has(&allowed_texts, "A-1 · Machine"));
    assert!(case_has(
        &allowed_texts,
        "active · Primary Straight line · Secondary Units of production"
    ));
    assert!(!case_has(&allowed_texts, "That record was not found."));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/asset-policies"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let foreign = Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    );
    let port = HttpFinancePort::new(
        "http://127.0.0.1:4100",
        "northstar",
        vec![("host".to_owned(), "northstar.jesadakorn.com".to_owned())],
        foreign.clone(),
    )
    .with_context(ctx());
    let err = run(port.get_asset_policy_workspace()).expect_err("wrong tenant denied");
    assert_eq!(err, FinanceError::NotFound);
    let calls = foreign.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/finance/asset-policies"
    );
    let denied_port = HttpFinancePort::new(
        "http://127.0.0.1:4100",
        "northstar",
        vec![("host".to_owned(), "northstar.jesadakorn.com".to_owned())],
        Rec::new(
            404,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
        ),
    )
    .with_context(ctx());
    let denied_texts = render_asset_policies(denied_port, "northstar");
    assert!(case_has(&denied_texts, "That record was not found."));
    assert!(!case_has(&denied_texts, "A-1 · Machine"));
    let policy_tokens = [
        "hash-1",
        "preparer-1",
        "reviewer-1",
        "Reviewed useful life and residual now",
        "asset-1",
    ];
    let shows_policy = |texts: &[String]| {
        policy_tokens
            .iter()
            .any(|token| case_has(texts, token))
    };
    let shows_missing = |texts: &[String]| {
        case_has(texts, "not found") || case_has(texts, "cannot view")
    };
    let found_rec = Rec::new(200, &body);
    let found_texts = render_asset_policy_record(
        http(found_rec.clone()),
        "acme",
        "pol-1",
        Some("overview"),
    );
    assert!(shows_policy(&found_texts));
    assert!(!shows_missing(&found_texts));
    let calls = found_rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/asset-policies"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let missing_rec = Rec::new(200, &body);
    let missing_texts =
        render_asset_policy_record(http(missing_rec.clone()), "acme", "pol-404", None);
    assert!(!shows_policy(&missing_texts));
    assert!(shows_missing(&missing_texts));
    let calls = missing_rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/asset-policies"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let section_rec = Rec::new(200, &body);
    let section_texts = render_asset_policy_record(
        http(section_rec.clone()),
        "acme",
        "pol-1",
        Some("history"),
    );
    assert!(!shows_policy(&section_texts));
    assert!(shows_missing(&section_texts));
    assert!(section_rec.calls().is_empty());
    let tenant_rec = Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    );
    let tenant_port = HttpFinancePort::new(
        "http://127.0.0.1:4100",
        "northstar",
        vec![("host".to_owned(), "northstar.jesadakorn.com".to_owned())],
        tenant_rec.clone(),
    )
    .with_context(ctx());
    let tenant_texts =
        render_asset_policy_record(tenant_port, "northstar", "pol-1", None);
    assert!(!shows_policy(&tenant_texts));
    assert!(shows_missing(&tenant_texts));
    let calls = tenant_rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/finance/asset-policies"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[derive(Clone, PartialEq, Props)]
struct PayRecordProps {
    port: CasePort,
    holding_slug: String,
    id: String,
}

fn pay_record_root(props: PayRecordProps) -> Element {
    PaymentRecord(props.port.0, props.holding_slug, props.id)
}

fn render_pay(port: HttpFinancePort<Rec>, slug: &str, id: &str) -> Vec<String> {
    let mut dom = VirtualDom::new_with_props(
        pay_record_root,
        PayRecordProps {
            port: CasePort(Arc::new(port)),
            holding_slug: slug.to_owned(),
            id: id.to_owned(),
        },
    );
    let mut texts = Vec::new();
    collect_case_texts(&mut texts, &dom.rebuild_to_vec());
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect_case_texts(&mut texts, &mutations);
        if done {
            break;
        }
    }
    texts
}

#[test]
fn payment_record_allowed_and_rejects_wrong_id_and_tenant() {
    let body = payment_detail_json("pay1", "draft", 1);
    let allowed_texts = render_pay(http(Rec::new(200, &body)), "acme", "pay1");
    assert!(case_has(&allowed_texts, "acme"));
    assert!(case_has(&allowed_texts, "PAY-1"));
    assert!(case_has(&allowed_texts, "Acme"));
    assert!(case_has(&allowed_texts, "250.00 THB"));
    assert!(case_has(&allowed_texts, "bank-1"));
    assert!(case_has(&allowed_texts, "INV-1"));
    assert!(!case_has(&allowed_texts, "Payment not found"));
    assert!(!case_has(
        &allowed_texts,
        "It may belong to another workspace, or it may no longer exist."
    ));
    let not_found = r#"{"error":{"code":"PAYMENT_NOT_FOUND","message":"Payment not found in this company."}}"#;
    let wrong_texts = render_pay(http(Rec::new(404, not_found)), "acme", "pay-404");
    assert!(case_has(&wrong_texts, "Payment not found"));
    assert!(case_has(
        &wrong_texts,
        "It may belong to another workspace, or it may no longer exist."
    ));
    assert!(!case_has(&wrong_texts, "PAY-1"));
    assert!(!case_has(&wrong_texts, "250.00 THB"));
    assert!(!case_has(&wrong_texts, "bank-1"));
    assert!(!case_has(&wrong_texts, "INV-1"));
    let foreign = Rec::new(404, not_found);
    let port = HttpFinancePort::new(
        "http://127.0.0.1:4100",
        "northstar",
        vec![("host".to_owned(), "northstar.jesadakorn.com".to_owned())],
        foreign.clone(),
    )
    .with_context(ctx());
    assert_eq!(
        run(port.get_payment_detail("pay1")).expect("wrong tenant read"),
        None
    );
    let calls = foreign.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/finance/payments/pay1/workspace"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let tenant_texts = render_pay(
        HttpFinancePort::new(
            "http://127.0.0.1:4100",
            "northstar",
            vec![("host".to_owned(), "northstar.jesadakorn.com".to_owned())],
            Rec::new(404, not_found),
        )
        .with_context(ctx()),
        "northstar",
        "pay1",
    );
    assert!(case_has(&tenant_texts, "northstar"));
    assert!(case_has(&tenant_texts, "Payment not found"));
    assert!(!case_has(&tenant_texts, "PAY-1"));
    assert!(!case_has(&tenant_texts, "250.00 THB"));
    assert!(!case_has(&tenant_texts, "bank-1"));
    assert!(!case_has(&tenant_texts, "INV-1"));
}

struct ThaiGateFake {
    access: Access,
}

impl FinancePort for ThaiGateFake {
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

    fn access<'a>(&'a self) -> Fut<'a, Access> {
        let access = self.access.clone();
        Box::pin(async move { Ok(access) })
    }

    fn get_thai_document_detail<'a>(
        &'a self,
        id: &'a str,
    ) -> Fut<'a, Option<ThaiDocumentDetail>> {
        let access = self.access.clone();
        let id = id.to_owned();
        Box::pin(async move {
            if id.trim() != "doc-1" {
                return Ok(None);
            }
            let payer = ThaiDocumentParty {
                id: "party-payer".to_owned(),
                legal_name: "Payer Co., Ltd.".to_owned(),
                tax_id: "0105559000001".to_owned(),
                address: "Bangkok".to_owned(),
                branch_code: "00000".to_owned(),
                signer_name: None,
            };
            Ok(Some(ThaiDocumentDetail {
                document: ThaiDocument {
                    id: "doc-1".to_owned(),
                    company_id: "company-1".to_owned(),
                    kind: "withholding_certificate".to_owned(),
                    document_number: "WT-2026-1".to_owned(),
                    issue_date: "2026-09-30".to_owned(),
                    payment_id: None,
                    invoice_id: None,
                    assessment_id: None,
                    previous_document_id: None,
                    edition: 1,
                    payer_identity_id: "identity-payer".to_owned(),
                    payee_identity_id: "identity-payee".to_owned(),
                    source_fingerprint: "fingerprint".to_owned(),
                    export_sha256: "0".repeat(64),
                    reason: String::new(),
                    issued_by: "user-1".to_owned(),
                    created_at: 0,
                },
                snapshot: ThaiDocumentSnapshot {
                    kind: "withholding_certificate".to_owned(),
                    document_number: "WT-2026-1".to_owned(),
                    issue_date: "2026-09-30".to_owned(),
                    payment_date: None,
                    form_kind: Some("50".to_owned()),
                    payer,
                    payee: ThaiDocumentParty {
                        id: "party-payee".to_owned(),
                        legal_name: "Payee Co., Ltd.".to_owned(),
                        tax_id: "0105559000002".to_owned(),
                        address: "Bangkok".to_owned(),
                        branch_code: "00000".to_owned(),
                        signer_name: None,
                    },
                    income_minor: 100000,
                    tax_minor: 7000,
                    gross_minor: 107000,
                    items: vec![ThaiDocumentItem {
                        description: "Service fee".to_owned(),
                        quantity: None,
                        unit_price_minor: None,
                        income_minor: 100000,
                        tax_minor: 7000,
                        section: None,
                        category: None,
                        rate_bps: None,
                    }],
                    edition: 1,
                    reason: String::new(),
                    previous_document_number: None,
                },
                source_party_id: None,
                events: vec![ThaiDocumentEvent {
                    id: "event-1".to_owned(),
                    company_id: "company-1".to_owned(),
                    document_id: "doc-1".to_owned(),
                    action: "issued".to_owned(),
                    replacement_document_id: None,
                    reason: "first issue".to_owned(),
                    actor_id: "user-1".to_owned(),
                    created_at: 0,
                }],
                changes: Vec::new(),
                identities: Vec::new(),
                access,
                viewer_id: None,
            }))
        })
    }
}

fn thai_port(access: Access) -> Arc<dyn FinancePort> {
    Arc::new(ThaiGateFake { access })
}

#[derive(Clone, PartialEq, Props)]
struct ThaiRecordProps {
    port: CasePort,
    holding_slug: String,
    id: String,
    section: Option<String>,
}

fn thai_record_root(props: ThaiRecordProps) -> Element {
    ThaiDocumentRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn render_thai(
    port: Arc<dyn FinancePort>,
    slug: &str,
    id: &str,
    section: Option<&str>,
) -> Vec<String> {
    let mut dom = VirtualDom::new_with_props(
        thai_record_root,
        ThaiRecordProps {
            port: CasePort(port),
            holding_slug: slug.to_owned(),
            id: id.to_owned(),
            section: section.map(str::to_owned),
        },
    );
    let mut texts = Vec::new();
    collect_case_texts(&mut texts, &dom.rebuild_to_vec());
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect_case_texts(&mut texts, &mutations);
        if done {
            break;
        }
    }
    texts
}

#[test]
fn thai_document_record_allowed_denied_and_wrong_id_fail_closed() {
    let allowed = Access {
        read: true,
        write: false,
        approve: false,
        pay: false,
        role: Some("accountant".to_owned()),
    };
    let allowed_texts = render_thai(thai_port(allowed.clone()), "acme", "doc-1", None);
    assert!(case_has(&allowed_texts, "WT-2026-1"));
    assert!(case_has(
        &allowed_texts,
        "Payer Co., Ltd. \u{00b7} 0105559000001"
    ));
    assert!(case_has(
        &allowed_texts,
        "Payee Co., Ltd. \u{00b7} 0105559000002"
    ));
    assert!(case_has(
        &allowed_texts,
        "Service fee \u{00b7} income 1,000.00 THB \u{00b7} tax 70.00 THB"
    ));
    assert!(case_has(&allowed_texts, "SHA256"));
    assert!(!case_has(&allowed_texts, "Thai tax document not found"));
    assert!(!case_has(
        &allowed_texts,
        "Your role cannot view Thai tax documents."
    ));
    assert!(!case_has(
        &allowed_texts,
        "Nothing was loaded for the issued document"
    ));
    let denied_texts = render_thai(thai_port(Access::none()), "acme", "doc-1", None);
    assert!(case_has(
        &denied_texts,
        "Your role cannot view Thai tax documents."
    ));
    assert!(!case_has(&denied_texts, "WT-2026-1"));
    assert!(!case_has(&denied_texts, "Payer Co., Ltd."));
    assert!(!case_has(
        &denied_texts,
        "Nothing was loaded for the issued document"
    ));
    let wrong_id_texts = render_thai(thai_port(allowed.clone()), "acme", "  ", None);
    assert!(case_has(&wrong_id_texts, "Thai tax document not found"));
    assert!(case_has(
        &wrong_id_texts,
        "It may belong to another workspace, or it may no longer exist."
    ));
    assert!(!case_has(&wrong_id_texts, "WT-2026-1"));
    let bad_section_texts =
        render_thai(thai_port(allowed.clone()), "acme", "doc-1", Some("history"));
    assert!(case_has(
        &bad_section_texts,
        "Thai tax document not found"
    ));
    assert!(case_has(
        &bad_section_texts,
        "It may belong to another workspace, or it may no longer exist."
    ));
    assert!(!case_has(&bad_section_texts, "WT-2026-1"));
    let tenant_texts = render_thai(thai_port(allowed), "northstar", "doc-1", None);
    assert!(case_has(&tenant_texts, "northstar"));
    assert!(case_has(&tenant_texts, "WT-2026-1"));
    assert!(!case_has(&tenant_texts, "Thai tax document not found"));
    assert!(!case_has(
        &tenant_texts,
        "Nothing was loaded for the issued document"
    ));
}

#[derive(Clone, PartialEq, Props)]
struct InvProps {
    port: CasePort,
    holding_slug: String,
    id: String,
}

fn inv_list_root(props: InvProps) -> Element {
    InvoiceList(props.port.0, props.holding_slug)
}

fn inv_record_root(props: InvProps) -> Element {
    InvoiceRecord(props.port.0, props.holding_slug, props.id)
}

fn render_inv(
    root: fn(InvProps) -> Element,
    port: HttpFinancePort<Rec>,
    slug: &str,
    id: &str,
) -> Vec<String> {
    let mut dom = VirtualDom::new_with_props(
        root,
        InvProps {
            port: CasePort(Arc::new(port)),
            holding_slug: slug.to_owned(),
            id: id.to_owned(),
        },
    );
    let mut texts = Vec::new();
    collect_case_texts(&mut texts, &dom.rebuild_to_vec());
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect_case_texts(&mut texts, &mutations);
        if done {
            break;
        }
    }
    texts
}

#[test]
fn invoice_documents_allowed_and_rejects_wrong_id_and_tenant() {
    let list_body = r#"{"data":{"items":[{"id":"inv1","invoice_number":"INV-1","status":"paid","total_minor":186400,"currency":"THB","party_name":"Acme"}],"nextCursor":null,"previousCursor":null,"hasMore":false},"context":{"permissions":["finance.read"]}}"#;
    let rec = Rec::new(200, list_body);
    let allowed_list = render_inv(inv_list_root, http(rec.clone()), "acme", "");
    assert!(case_has(&allowed_list, "Finance · acme"));
    assert!(case_has(&allowed_list, "INV-1"));
    assert!(case_has(&allowed_list, "Acme · paid"));
    assert!(case_has(&allowed_list, "1,864.00 THB"));
    assert!(!case_has(&allowed_list, "Invoice not found"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 2);
    assert!(calls.iter().any(|call| call.1.ends_with("/finance/charts")));
    let invoice_call = calls
        .iter()
        .find(|call| {
            call.1 == "http://127.0.0.1:4100/api/v1/holdings/acme/finance/invoices"
        })
        .expect("invoice list call");
    assert_eq!(invoice_call.0, "GET");
    assert_eq!(header(&invoice_call.2, "x-erpx-context-company"), Some("co1"));
    let record_body = r#"{"data":{"invoice":{"id":"inv1","invoice_number":"INV-1","status":"paid","total_minor":186400,"currency":"THB","party_name":"Acme","version":2,"kind":"receivable","source_type":"standalone"}},"context":{"permissions":["finance.read"]}}"#;
    let allowed_record = render_inv(inv_record_root, http(Rec::new(200, record_body)), "acme", "inv1");
    assert!(case_has(&allowed_record, "Finance · acme"));
    assert!(case_has(&allowed_record, "INV-1"));
    assert!(case_has(&allowed_record, "Acme"));
    assert!(case_has(&allowed_record, "1,864.00 THB"));
    assert!(case_has(&allowed_record, "paid"));
    assert!(!case_has(&allowed_record, "Invoice not found"));
    assert!(!case_has(
        &allowed_record,
        "Your role cannot view this invoice."
    ));
    let not_found =
        r#"{"error":{"code":"INVOICE_NOT_FOUND","message":"Invoice not found in this company."}}"#;
    let wrong_id = render_inv(
        inv_record_root,
        http(Rec::new(404, not_found)),
        "acme",
        "inv-404",
    );
    assert!(case_has(&wrong_id, "Invoice not found"));
    assert!(case_has(
        &wrong_id,
        "It may belong to another workspace, or it may no longer exist."
    ));
    assert!(!case_has(&wrong_id, "INV-1"));
    assert!(!case_has(&wrong_id, "1,864.00 THB"));
    let tenant_list = render_inv(
        inv_list_root,
        HttpFinancePort::new(
            "http://127.0.0.1:4100",
            "northstar",
            vec![("host".to_owned(), "northstar.jesadakorn.com".to_owned())],
            Rec::new(
                404,
                r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
            ),
        )
        .with_context(ctx()),
        "northstar",
        "",
    );
    assert!(case_has(&tenant_list, "Finance · northstar"));
    assert!(case_has(&tenant_list, "That record was not found."));
    assert!(!case_has(&tenant_list, "INV-1"));
    assert!(!case_has(&tenant_list, "1,864.00 THB"));
    let foreign = Rec::new(404, not_found);
    let tenant_record = render_inv(
        inv_record_root,
        HttpFinancePort::new(
            "http://127.0.0.1:4100",
            "northstar",
            vec![("host".to_owned(), "northstar.jesadakorn.com".to_owned())],
            foreign.clone(),
        )
        .with_context(ctx()),
        "northstar",
        "inv1",
    );
    assert!(case_has(&tenant_record, "Finance · northstar"));
    assert!(case_has(&tenant_record, "Invoice not found"));
    assert!(case_has(
        &tenant_record,
        "It may belong to another workspace, or it may no longer exist."
    ));
    assert!(!case_has(&tenant_record, "INV-1"));
    assert!(!case_has(&tenant_record, "Acme"));
    assert!(!case_has(&tenant_record, "1,864.00 THB"));
    let calls = foreign.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/finance/invoices/inv1/workspace"
    );
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/finance/invoices/inv1"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[derive(Clone, PartialEq, Props)]
struct TaxPkgRecordProps {
    port: CasePort,
    holding_slug: String,
    id: String,
}

fn tax_pkg_record_root(props: TaxPkgRecordProps) -> Element {
    TaxPackageRecord(props.port.0, props.holding_slug, props.id)
}

fn render_tax_pkg(port: HttpFinancePort<Rec>, slug: &str, id: &str) -> Vec<String> {
    let mut dom = VirtualDom::new_with_props(
        tax_pkg_record_root,
        TaxPkgRecordProps {
            port: CasePort(Arc::new(port)),
            holding_slug: slug.to_owned(),
            id: id.to_owned(),
        },
    );
    let mut texts = Vec::new();
    collect_case_texts(&mut texts, &dom.rebuild_to_vec());
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect_case_texts(&mut texts, &mutations);
        if done {
            break;
        }
    }
    texts
}

#[test]
fn tax_package_record_allowed_and_rejects_wrong_id_and_tenant() {
    let body = r#"{"data":{"package":{"id":"pkg-1","filing_kind":"original","filing_month":"2026-02","chart_id":"chart-1","status":"prepared","version":1,"prepared_by":"user-1","reviewed_by":null,"approved_by":null,"review_reason":null,"filing_reference":null,"export_hash":null,"original_package_id":null,"evidence_json":"{\"reason\":\"Monthly PP30 preparation\"}"},"snapshot":{"result":{"outputVatMinor":7000,"inputVatMinor":3500,"deductibleInputMinor":3500,"disallowedInputMinor":0,"netMinor":3500,"payableMinor":3500,"creditMinor":0},"register":[{"id":"entry-1","chart_id":"chart-1","source_type":"invoice","source_id":"inv-1","source_version":2,"direction":"output","document_date":"2026-02-01","accounting_date":"2026-02-01","tax_point_date":"2026-02-01","claim_month":"2026-02","document_reference":"INV-1","treatment":"standard","deductible_bps":10000,"taxable_minor":100000,"tax_minor":7000,"deductible_minor":0,"status":"prepared","version":1,"prepared_by":"user-1","reviewed_by":null,"review_reason":null,"correction_id":null,"replaces_entry_id":null,"original_entry_id":null,"evidence_json":"{\"facts\":{\"legalBasis\":\"Revenue Code section 82\",\"taxPointEvidence\":\"Delivered on 1 Feb\",\"documentEvidence\":\"Original tax invoice held\"}}"}]},"events":[{"id":"evt-1","version":1,"action":"prepared","actor_id":"user-1"}],"currentRegisterMatches":true,"pendingCorrections":0},"context":{"companyId":"co1","permissions":["finance.read","finance.write"],"userId":"user-9"}}"#;
    let rec = Rec::new(200, body);
    let detail = run(http(rec.clone()).get_tax_package_detail("pkg-1"))
        .expect("allowed read")
        .expect("allowed package");
    assert_eq!(detail.package.id, "pkg-1");
    assert_eq!(detail.package.reason.as_deref(), Some("Monthly PP30 preparation"));
    assert_eq!(detail.result.payable_minor, 3500);
    assert_eq!(detail.register.len(), 1);
    assert_eq!(detail.register[0].id, "entry-1");
    assert_eq!(detail.events.len(), 1);
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/vat-packages/pkg-1"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let allowed_texts = render_tax_pkg(http(Rec::new(200, body)), "acme", "pkg-1");
    assert!(case_has(&allowed_texts, "Finance · acme"));
    assert!(case_has(&allowed_texts, "VAT workpaper package"));
    assert!(case_has(&allowed_texts, "PP30 workpaper · original · prepared"));
    assert!(case_has(&allowed_texts, "original · 2026-02 · prepared"));
    assert!(case_has(&allowed_texts, "Monthly PP30 preparation"));
    assert!(case_has(&allowed_texts, "user-1"));
    assert!(case_has(&allowed_texts, "70.00 THB"));
    assert!(case_has(&allowed_texts, "35.00 THB"));
    assert!(case_has(&allowed_texts, "Frozen register snapshot"));
    assert!(case_has(&allowed_texts, "INV-1"));
    assert!(case_has(&allowed_texts, "claim 2026-02"));
    assert!(case_has(&allowed_texts, "Package events"));
    assert!(case_has(&allowed_texts, "Version 1 · prepared · user-1"));
    assert!(!case_has(&allowed_texts, "VAT workpaper package not found"));
    assert!(!case_has(
        &allowed_texts,
        "It may belong to another workspace, or it may no longer exist."
    ));
    let not_found = r#"{"error":{"code":"VAT_PACKAGE_NOT_FOUND","message":"VAT package not found in this company."}}"#;
    assert_eq!(
        run(http(Rec::new(404, not_found)).get_tax_package_detail("pkg-404"))
            .expect("wrong id read"),
        None
    );
    assert_eq!(
        run(http(Rec::new(200, body)).get_tax_package_detail("pkg-999"))
            .expect_err("mismatched package id must fail closed"),
        FinanceError::Unavailable("malformed tax package detail".to_owned())
    );
    let wrong_texts = render_tax_pkg(http(Rec::new(404, not_found)), "acme", "pkg-404");
    assert!(case_has(&wrong_texts, "VAT workpaper package not found"));
    assert!(case_has(
        &wrong_texts,
        "It may belong to another workspace, or it may no longer exist."
    ));
    assert!(!case_has(&wrong_texts, "PP30 workpaper"));
    assert!(!case_has(&wrong_texts, "Monthly PP30 preparation"));
    assert!(!case_has(&wrong_texts, "35.00 THB"));
    assert!(!case_has(&wrong_texts, "INV-1"));
    let foreign = Rec::new(404, not_found);
    let port = HttpFinancePort::new(
        "http://127.0.0.1:4100",
        "northstar",
        vec![("host".to_owned(), "northstar.jesadakorn.com".to_owned())],
        foreign.clone(),
    )
    .with_context(ctx());
    assert_eq!(
        run(port.get_tax_package_detail("pkg-1")).expect("wrong tenant read"),
        None
    );
    let calls = foreign.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/finance/vat-packages/pkg-1"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let tenant_texts = render_tax_pkg(
        HttpFinancePort::new(
            "http://127.0.0.1:4100",
            "northstar",
            vec![("host".to_owned(), "northstar.jesadakorn.com".to_owned())],
            Rec::new(404, not_found),
        )
        .with_context(ctx()),
        "northstar",
        "pkg-1",
    );
    assert!(case_has(&tenant_texts, "Finance · northstar"));
    assert!(case_has(&tenant_texts, "VAT workpaper package not found"));
    assert!(!case_has(&tenant_texts, "PP30 workpaper"));
    assert!(!case_has(&tenant_texts, "Monthly PP30 preparation"));
    assert!(!case_has(&tenant_texts, "35.00 THB"));
    assert!(!case_has(&tenant_texts, "INV-1"));
}

#[derive(Clone, PartialEq, Props)]
struct FixedRecordProps {
    port: CasePort,
    holding_slug: String,
    id: String,
    section: Option<String>,
}

fn fixed_pane_section_root(props: FixedRecordProps) -> Element {
    FixedAssetRecordPaneSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn fixed_pane_root(props: FixedRecordProps) -> Element {
    FixedAssetRecordPane(props.port.0, props.holding_slug, props.id)
}

fn render_fixed_pane_section(
    port: HttpFinancePort<Rec>,
    slug: &str,
    id: &str,
    section: Option<&str>,
) -> Vec<String> {
    let mut dom = VirtualDom::new_with_props(
        fixed_pane_section_root,
        FixedRecordProps {
            port: CasePort(Arc::new(port)),
            holding_slug: slug.to_owned(),
            id: id.to_owned(),
            section: section.map(str::to_owned),
        },
    );
    let mut texts = Vec::new();
    collect_case_texts(&mut texts, &dom.rebuild_to_vec());
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect_case_texts(&mut texts, &mutations);
        if done {
            break;
        }
    }
    texts
}

fn render_fixed_pane(port: HttpFinancePort<Rec>, slug: &str, id: &str) -> Vec<String> {
    let mut dom = VirtualDom::new_with_props(
        fixed_pane_root,
        FixedRecordProps {
            port: CasePort(Arc::new(port)),
            holding_slug: slug.to_owned(),
            id: id.to_owned(),
            section: None,
        },
    );
    let mut texts = Vec::new();
    collect_case_texts(&mut texts, &dom.rebuild_to_vec());
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect_case_texts(&mut texts, &mutations);
        if done {
            break;
        }
    }
    texts
}

#[test]
fn fixed_asset_record_pane_section_identity_section_and_fallbacks() {
    assert_ne!(ctx_scope("acme", 111, "asset-1"), ctx_scope("acme", 111, "asset-2"));
    assert_ne!(
        ctx_scope("acme", 111, "asset-1"),
        ctx_scope("northstar", 111, "asset-1")
    );
    let body = |asset_id: &str| {
        serde_json::json!({
            "data": {
                "asset": {
                    "id": asset_id,
                    "asset_number": "FA-1",
                    "name": "Delivery van",
                    "account_id": "acct-cost",
                    "depreciation_account_id": "acct-accum",
                    "depreciation_expense_account_id": "acct-expense",
                    "currency": "THB",
                    "cost_minor": 120000,
                    "residual_minor": 10000,
                    "useful_life_months": 60,
                    "in_service_date": "2026-01-01",
                    "accumulated_depreciation_minor": 0,
                    "activation_journal_id": null,
                    "status": "draft",
                    "created_by": "user-1",
                    "version": 1
                },
                "events": [],
                "depreciations": [],
                "disposals": []
            },
            "context": {"permissions": ["finance.read"], "userId": "user-9"}
        })
        .to_string()
    };
    let ok_body = body("asset-1");
    let found_rec = Rec::new(200, &ok_body);
    let found_texts =
        render_fixed_pane_section(http(found_rec.clone()), "acme", "asset-1", Some("overview"));
    assert!(case_has(&found_texts, "FA-1 · Delivery van"));
    assert!(case_has(&found_texts, "1,200.00 THB"));
    assert!(case_has(&found_texts, "Retained asset history"));
    assert!(!case_has(&found_texts, "Fixed asset not found"));
    let calls = found_rec.calls();
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/assets/asset-1"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let pane_texts = render_fixed_pane(http(Rec::new(200, &ok_body)), "acme", "asset-1");
    assert!(case_has(&pane_texts, "FA-1 · Delivery van"));
    assert!(!case_has(&pane_texts, "Fixed asset not found"));
    let section_rec = Rec::new(200, &ok_body);
    let section_texts =
        render_fixed_pane_section(http(section_rec.clone()), "acme", "asset-1", Some("history"));
    assert!(case_has(&section_texts, "Fixed asset not found"));
    assert!(!case_has(&section_texts, "FA-1 · Delivery van"));
    assert!(section_rec.calls().is_empty());
    let missing_texts = render_fixed_pane_section(
        http(Rec::new(
            404,
            r#"{"error":{"code":"ASSET_NOT_FOUND","message":"Asset not found."}}"#,
        )),
        "acme",
        "asset-404",
        Some("overview"),
    );
    assert!(case_has(&missing_texts, "Fixed asset not found"));
    assert!(!case_has(&missing_texts, "Delivery van"));
    assert!(!case_has(&missing_texts, "1,200.00 THB"));
    let swapped_texts =
        render_fixed_pane_section(http(Rec::new(200, &body("asset-other"))), "acme", "asset-1", None);
    assert!(case_has(&swapped_texts, "malformed fixed asset detail"));
    assert!(!case_has(&swapped_texts, "FA-1 · Delivery van"));
    assert!(!case_has(&swapped_texts, "1,200.00 THB"));
    let denied_texts = render_fixed_pane_section(
        http(Rec::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No fixed asset access for this holding."}}"#,
        )),
        "acme",
        "asset-1",
        Some("overview"),
    );
    assert!(case_has(
        &denied_texts,
        "No fixed asset access for this holding."
    ));
    assert!(!case_has(&denied_texts, "FA-1 · Delivery van"));
    assert!(!case_has(&denied_texts, "Fixed asset not found"));
    let mut envelope_root: serde_json::Value =
        serde_json::from_str(&ok_body).expect("fixed asset body");
    envelope_root["context"]["permissions"] = serde_json::json!(["finance.write"]);
    let envelope_body = envelope_root.to_string();
    let envelope_denied_texts = render_fixed_pane_section(
        http(Rec::new(200, &envelope_body)),
        "acme",
        "asset-1",
        Some("overview"),
    );
    assert!(case_has(
        &envelope_denied_texts,
        "Your role cannot view this fixed asset."
    ));
    assert!(!case_has(&envelope_denied_texts, "FA-1 · Delivery van"));
    assert!(!case_has(&envelope_denied_texts, "1,200.00 THB"));
    assert!(!case_has(&envelope_denied_texts, "Fixed asset not found"));
    let tenant_rec = Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    );
    let tenant_port = HttpFinancePort::new(
        "http://127.0.0.1:4100",
        "northstar",
        vec![("host".to_owned(), "northstar.jesadakorn.com".to_owned())],
        tenant_rec.clone(),
    )
    .with_context(ctx());
    let tenant_texts =
        render_fixed_pane_section(tenant_port, "northstar", "asset-1", Some("overview"));
    assert!(case_has(&tenant_texts, "That record was not found."));
    assert!(!case_has(&tenant_texts, "FA-1 · Delivery van"));
    let calls = tenant_rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/finance/assets/asset-1"
    );
}

#[derive(Clone, PartialEq, Props)]
struct JournalRecordProps {
    port: CasePort,
    holding_slug: String,
    id: String,
    section: Option<String>,
}

fn journal_section_root(props: JournalRecordProps) -> Element {
    JournalRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn journal_pane_root(props: JournalRecordProps) -> Element {
    JournalRecordPane(props.port.0, props.holding_slug, props.id)
}

fn journal_pane_section_root(props: JournalRecordProps) -> Element {
    JournalRecordPaneSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn render_journal_record(
    root: fn(JournalRecordProps) -> Element,
    port: HttpFinancePort<Rec>,
    slug: &str,
    id: &str,
    section: Option<&str>,
) -> Vec<String> {
    let mut dom = VirtualDom::new_with_props(
        root,
        JournalRecordProps {
            port: CasePort(Arc::new(port)),
            holding_slug: slug.to_owned(),
            id: id.to_owned(),
            section: section.map(str::to_owned),
        },
    );
    let mut texts = Vec::new();
    collect_case_texts(&mut texts, &dom.rebuild_to_vec());
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect_case_texts(&mut texts, &mutations);
        if done {
            break;
        }
    }
    texts
}

#[test]
fn journal_record_section_pane_identity_section_and_fallbacks() {
    let body = |journal_id: &str| {
        format!(
            r#"{{"data":{{"journal":{{"id":"{}","journal_number":"JV-1","memo":"Opening","status":"draft","currency":"THB","version":2,"chart_id":"c1","period_id":"p1","entry_date":"2026-01-15","source_type":"manual","is_opening":0,"fx_rate_micros":1000000}},"lines":[{{"account_id":"a1","debit_minor":100}},{{"account_id":"a2","debit_minor":0,"credit_minor":100}}],"history":[]}},"context":{{"role":"accountant","permissions":["finance.read","finance.write"]}}}}"#,
            journal_id
        )
    };
    let ok_body = body("j1");
    let found_rec = Rec::new(200, &ok_body);
    for section in [None, Some("overview")] {
        let texts = render_journal_record(
            journal_section_root,
            http(Rec::new(200, &ok_body)),
            "acme",
            "j1",
            section,
        );
        assert!(case_has(&texts, "JV-1"));
        assert!(case_has(&texts, "Opening"));
        assert!(!case_has(&texts, "Journal not found"));
    }
    let allowed_texts = render_journal_record(
        journal_section_root,
        http(found_rec.clone()),
        "acme",
        "j1",
        Some("overview"),
    );
    assert!(case_has(&allowed_texts, "JV-1"));
    let calls = found_rec.calls();
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/journals/j1"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let pane_texts = render_journal_record(
        journal_pane_root,
        http(Rec::new(200, &ok_body)),
        "acme",
        "j1",
        None,
    );
    assert!(case_has(&pane_texts, "JV-1"));
    assert!(case_has(&pane_texts, "Opening"));
    assert!(!case_has(&pane_texts, "Journal not found"));
    let section_rec = Rec::new(200, &ok_body);
    let section_texts = render_journal_record(
        journal_pane_section_root,
        http(section_rec.clone()),
        "acme",
        "j1",
        Some("history"),
    );
    assert!(case_has(&section_texts, "Journal not found"));
    assert!(!case_has(&section_texts, "JV-1"));
    assert!(section_rec.calls().is_empty());
    let missing_texts = render_journal_record(
        journal_section_root,
        http(Rec::new(
            404,
            r#"{"error":{"code":"JOURNAL_NOT_FOUND","message":"Journal not found."}}"#,
        )),
        "acme",
        "j-404",
        Some("overview"),
    );
    assert!(case_has(&missing_texts, "Journal not found"));
    assert!(!case_has(&missing_texts, "JV-1"));
    assert!(!case_has(&missing_texts, "Opening"));
    let swapped_texts = render_journal_record(
        journal_section_root,
        http(Rec::new(200, &body("j-other"))),
        "acme",
        "j1",
        Some("overview"),
    );
    assert!(case_has(&swapped_texts, "journal id mismatch"));
    assert!(!case_has(&swapped_texts, "JV-1"));
    let denied_texts = render_journal_record(
        journal_pane_section_root,
        http(Rec::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No journal access for this holding."}}"#,
        )),
        "acme",
        "j1",
        Some("overview"),
    );
    assert!(case_has(&denied_texts, "No journal access for this holding."));
    assert!(!case_has(&denied_texts, "JV-1"));
    assert!(!case_has(&denied_texts, "Journal not found"));
    let mut envelope_root: serde_json::Value =
        serde_json::from_str(&ok_body).expect("journal body");
    envelope_root["context"]["permissions"] = serde_json::json!(["finance.write"]);
    let envelope_body = envelope_root.to_string();
    let envelope_denied_texts = render_journal_record(
        journal_section_root,
        http(Rec::new(200, &envelope_body)),
        "acme",
        "j1",
        Some("overview"),
    );
    assert!(case_has(
        &envelope_denied_texts,
        "Your role cannot view this journal."
    ));
    assert!(!case_has(&envelope_denied_texts, "JV-1"));
    assert!(!case_has(&envelope_denied_texts, "Opening"));
    assert!(!case_has(&envelope_denied_texts, "Journal not found"));
    let tenant_rec = Rec::new(
        404,
        r#"{"error":{"code":"JOURNAL_NOT_FOUND","message":"Journal not found."}}"#,
    );
    let tenant_port = HttpFinancePort::new(
        "http://127.0.0.1:4100",
        "northstar",
        vec![("host".to_owned(), "northstar.jesadakorn.com".to_owned())],
        tenant_rec.clone(),
    )
    .with_context(ctx());
    let tenant_texts = render_journal_record(
        journal_section_root,
        tenant_port,
        "northstar",
        "j1",
        Some("overview"),
    );
    assert!(case_has(&tenant_texts, "Journal not found"));
    assert!(!case_has(&tenant_texts, "JV-1"));
    let calls = tenant_rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/finance/journals/j1"
    );
}

#[test]
fn business_bill_record_forbidden_fallback_hides_bill() {
    let texts = render_bill(
        http(Rec::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No business bill access for this holding."}}"#,
        )),
        "bill-1",
    );
    assert!(case_has(&texts, "No business bill access for this holding."));
    assert!(!case_has(&texts, "INV-1 | draft"));
    assert!(!case_has(&texts, "Evidence bhash"));
    assert!(!case_has(&texts, "Contract contract-1"));
    let body = r#"{"data":{"contracts":[],"bills":[{"id":"bill-1","contract_id":"contract-1","root_id":"contract-1","contract_version":2,"billing_key":"2026-09","service_from":"2026-09-16","service_to":"2026-09-30","invoice_id":"inv-1","invoice_number":"INV-1","invoice_status":"draft","current_invoice_version":1,"source_hash":"bhash","is_current":1,"result_json":"{\"subtotal\":\"100.01\",\"tax\":\"7.00\",\"total\":\"107.01\"}","input_json":"{\"month\":\"2026-09\",\"invoiceDate\":\"2026-09-16\",\"dueDate\":\"2026-09-30\",\"usageUnits\":0,\"usageEvidence\":\"\"}","version":1,"created_by":"user-1"}],"recognitions":[],"accounts":[],"parties":[],"charts":[],"periods":[],"corrections":[]},"context":{"permissions":["finance.write"],"userId":"user-9"}}"#;
    let envelope_denied_texts = render_bill(http(Rec::new(200, body)), "bill-1");
    assert!(case_has(
        &envelope_denied_texts,
        "Your role cannot view this business bill."
    ));
    assert!(!case_has(&envelope_denied_texts, "INV-1 | draft"));
    assert!(!case_has(&envelope_denied_texts, "Evidence bhash"));
    assert!(!case_has(&envelope_denied_texts, "Contract contract-1"));
}

#[derive(Clone, PartialEq, Props)]
struct ContractRecordProps {
    port: CasePort,
    holding_slug: String,
    id: String,
    section: Option<String>,
}

fn contract_pane_root(props: ContractRecordProps) -> Element {
    ContractRecordPane(props.port.0, props.holding_slug, props.id)
}

fn contract_pane_section_root(props: ContractRecordProps) -> Element {
    ContractRecordPaneSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn render_contract_pane_section(
    port: HttpFinancePort<Rec>,
    slug: &str,
    id: &str,
    section: Option<&str>,
) -> Vec<String> {
    let mut dom = VirtualDom::new_with_props(
        contract_pane_section_root,
        ContractRecordProps {
            port: CasePort(Arc::new(port)),
            holding_slug: slug.to_owned(),
            id: id.to_owned(),
            section: section.map(str::to_owned),
        },
    );
    let mut texts = Vec::new();
    collect_case_texts(&mut texts, &dom.rebuild_to_vec());
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect_case_texts(&mut texts, &mutations);
        if done {
            break;
        }
    }
    texts
}

fn render_contract_pane(port: HttpFinancePort<Rec>, slug: &str, id: &str) -> Vec<String> {
    let mut dom = VirtualDom::new_with_props(
        contract_pane_root,
        ContractRecordProps {
            port: CasePort(Arc::new(port)),
            holding_slug: slug.to_owned(),
            id: id.to_owned(),
            section: None,
        },
    );
    let mut texts = Vec::new();
    collect_case_texts(&mut texts, &dom.rebuild_to_vec());
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect_case_texts(&mut texts, &mutations);
        if done {
            break;
        }
    }
    texts
}

#[test]
fn contract_record_pane_section_identity_section_and_fallbacks() {
    let body = serde_json::json!({
        "data": {
            "contracts": [{
                "id": "contract-1",
                "root_id": "contract-1",
                "parent_id": null,
                "number": "BC-1001",
                "name": "Managed support agreement",
                "chart_id": "chart1",
                "party_id": "party-1",
                "start_date": "2026-01-01",
                "end_date": "2026-12-31",
                "edition": 1,
                "version": 2,
                "status": "draft",
                "content_json": "{\"currency\":\"THB\",\"cycle\":\"monthly\"}",
                "source_hash": "evidence-hash-1",
                "prepared_by": "user-1",
                "reviewed_by": null,
                "reason": "Signed order form filed"
            }],
            "bills": [],
            "recognitions": [],
            "accounts": [],
            "parties": [],
            "charts": [],
            "periods": [],
            "corrections": []
        },
        "context": {"permissions": ["finance.read"], "userId": "user-9"}
    })
    .to_string();
    let found_rec = Rec::new(200, &body);
    let found_texts = render_contract_pane_section(
        http(found_rec.clone()),
        "acme",
        "contract-1",
        Some("overview"),
    );
    assert!(case_has(&found_texts, "BC-1001 · Managed support agreement"));
    assert!(case_has(
        &found_texts,
        "2026-01-01 to 2026-12-31 · draft · edition 1 · version 2 · monthly · THB"
    ));
    assert!(case_has(&found_texts, "Evidence evidence-hash-1"));
    assert!(!case_has(&found_texts, "Business contract not found"));
    let calls = found_rec.calls();
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/business-contracts"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let pane_texts = render_contract_pane(http(Rec::new(200, &body)), "acme", "contract-1");
    assert!(case_has(&pane_texts, "BC-1001 · Managed support agreement"));
    assert!(!case_has(&pane_texts, "Business contract not found"));
    let section_rec = Rec::new(200, &body);
    let section_texts = render_contract_pane_section(
        http(section_rec.clone()),
        "acme",
        "contract-1",
        Some("history"),
    );
    assert!(case_has(&section_texts, "Business contract not found"));
    assert!(!case_has(&section_texts, "BC-1001"));
    assert!(section_rec.calls().is_empty());
    let wrong_texts =
        render_contract_pane_section(http(Rec::new(200, &body)), "acme", "contract-404", None);
    assert!(case_has(&wrong_texts, "Business contract not found"));
    assert!(!case_has(&wrong_texts, "BC-1001"));
    assert!(!case_has(&wrong_texts, "Evidence evidence-hash-1"));
    let denied_texts = render_contract_pane_section(
        http(Rec::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No business contract access for this holding."}}"#,
        )),
        "acme",
        "contract-1",
        Some("overview"),
    );
    assert!(case_has(
        &denied_texts,
        "No business contract access for this holding."
    ));
    assert!(!case_has(&denied_texts, "BC-1001"));
    assert!(!case_has(&denied_texts, "Business contract not found"));
    let mut envelope_root: serde_json::Value =
        serde_json::from_str(&body).expect("contract body");
    envelope_root["context"]["permissions"] = serde_json::json!(["finance.write"]);
    let envelope_body = envelope_root.to_string();
    let envelope_denied_texts = render_contract_pane_section(
        http(Rec::new(200, &envelope_body)),
        "acme",
        "contract-1",
        Some("overview"),
    );
    assert!(case_has(
        &envelope_denied_texts,
        "Your role cannot view this business contract."
    ));
    assert!(!case_has(&envelope_denied_texts, "BC-1001"));
    assert!(!case_has(&envelope_denied_texts, "Business contract not found"));
    let tenant_rec = Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    );
    let tenant_port = HttpFinancePort::new(
        "http://127.0.0.1:4100",
        "northstar",
        vec![("host".to_owned(), "northstar.jesadakorn.com".to_owned())],
        tenant_rec.clone(),
    )
    .with_context(ctx());
    let tenant_texts =
        render_contract_pane_section(tenant_port, "northstar", "contract-1", Some("overview"));
    assert!(case_has(&tenant_texts, "That record was not found."));
    assert!(!case_has(&tenant_texts, "BC-1001"));
    let calls = tenant_rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/finance/business-contracts"
    );
}

#[derive(Clone, PartialEq, Props)]
struct ScreenRecordProps {
    port: CasePort,
    holding_slug: String,
    id: String,
    section: Option<String>,
}

fn recognition_record_root(props: ScreenRecordProps) -> Element {
    FinanceRecognitionRecord(props.port.0, props.holding_slug, props.id)
}

fn recognition_section_root(props: ScreenRecordProps) -> Element {
    FinanceRecognitionRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn obligation_record_root(props: ScreenRecordProps) -> Element {
    FinanceObligationRecord(props.port.0, props.holding_slug, props.id)
}

fn obligation_section_root(props: ScreenRecordProps) -> Element {
    FinanceObligationRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn report_row_section_root(props: ScreenRecordProps) -> Element {
    FinanceReportRowRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn report_row_pane_root(props: ScreenRecordProps) -> Element {
    FinanceReportRowRecordPane(props.port.0, props.holding_slug, props.id)
}

fn report_row_pane_section_root(props: ScreenRecordProps) -> Element {
    FinanceReportRowRecordPaneSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn render_screen_record(
    root: fn(ScreenRecordProps) -> Element,
    port: HttpFinancePort<Rec>,
    slug: &str,
    id: &str,
    section: Option<&str>,
) -> Vec<String> {
    let mut dom = VirtualDom::new_with_props(
        root,
        ScreenRecordProps {
            port: CasePort(Arc::new(port)),
            holding_slug: slug.to_owned(),
            id: id.to_owned(),
            section: section.map(str::to_owned),
        },
    );
    let mut texts = Vec::new();
    collect_case_texts(&mut texts, &dom.rebuild_to_vec());
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect_case_texts(&mut texts, &mutations);
        if done {
            break;
        }
    }
    texts
}

fn contract_workspace_body(read: bool) -> String {
    let permissions: Vec<&str> = if read { vec!["finance.read"] } else { Vec::new() };
    serde_json::json!({
        "data": {
            "contracts": [{
                "id": "contract-1",
                "root_id": "contract-1",
                "parent_id": null,
                "number": "BC-1001",
                "name": "Managed support agreement",
                "chart_id": "chart1",
                "party_id": "party-1",
                "start_date": "2026-01-01",
                "end_date": "2026-12-31",
                "edition": 1,
                "version": 2,
                "status": "draft",
                "content_json": "{\"currency\":\"THB\",\"cycle\":\"monthly\",\"obligations\":[{\"key\":\"support\",\"name\":\"Support\",\"standalonePrice\":\"100.01\",\"revenueAccountId\":\"acct-rev\",\"mode\":\"monthly\",\"milestones\":[]}]}",
                "source_hash": "evidence-hash-1",
                "prepared_by": "user-1",
                "reviewed_by": null,
                "reason": "Signed order form filed"
            }],
            "bills": [{
                "id": "bill-1",
                "contract_id": "contract-1",
                "root_id": "contract-1",
                "contract_version": 2,
                "billing_key": "2026-09",
                "service_from": "2026-09-16",
                "service_to": "2026-09-30",
                "invoice_id": "inv-1",
                "invoice_number": "INV-1",
                "invoice_status": "draft",
                "current_invoice_version": 1,
                "source_hash": "bhash",
                "is_current": 1,
                "result_json": "{\"subtotal\":\"100.01\",\"tax\":\"7.00\",\"total\":\"107.01\"}",
                "input_json": "{\"month\":\"2026-09\",\"invoiceDate\":\"2026-09-16\",\"dueDate\":\"2026-09-30\",\"usageUnits\":0,\"usageEvidence\":\"\"}",
                "version": 1,
                "created_by": "user-1"
            }],
            "recognitions": [{
                "id": "recognition-1",
                "billing_run_id": "bill-1",
                "item_key": "support",
                "due_date": "2026-10-31",
                "entry_date": "2026-09-30",
                "period_id": "period-1",
                "amount_minor": 1500,
                "account_id": "acct-rev",
                "status": "draft",
                "version": 1,
                "prepared_by": "user-1",
                "reviewed_by": null,
                "reason": "September service allocation"
            }],
            "accounts": [{
                "id": "acct-rev",
                "chart_id": "chart1",
                "code": "4000",
                "name": "Sales",
                "category": "revenue",
                "currency": "THB",
                "control_kind": null
            }],
            "parties": [],
            "charts": [],
            "periods": [],
            "corrections": []
        },
        "context": {"permissions": permissions, "userId": "user-9"}
    })
    .to_string()
}

fn financial_report_body(company: &str, read: bool) -> String {
    let permissions: Vec<&str> = if read { vec!["finance.read"] } else { Vec::new() };
    serde_json::json!({
        "data": {
            "dates": {"startDate": "2026-09-01", "endDate": "2026-09-30"},
            "balanceSheet": {
                "assets": "100.00",
                "liabilities": "25.00",
                "equity": "75.00",
                "recordedEquity": "75.00",
                "unclosedProfit": "0.00"
            },
            "profitAndLoss": {
                "revenue": "10.00",
                "expenses": "3.00",
                "otherIncome": "0.00",
                "otherExpenses": "0.00",
                "netProfit": "7.00"
            },
            "trialBalance": [{
                "id": "row-1",
                "code": "1000",
                "name": "Cash and equivalents",
                "category": "asset",
                "debit": "10000",
                "credit": "2500",
                "balance": "7500"
            }]
        },
        "context": {"companyId": company, "permissions": permissions, "userId": "user-9"}
    })
    .to_string()
}

fn tenant_port(rec: Rec, slug: &str) -> HttpFinancePort<Rec> {
    HttpFinancePort::new(
        "http://127.0.0.1:4100",
        slug,
        vec![("host".to_owned(), format!("{slug}.jesadakorn.com"))],
        rec,
    )
    .with_context(ctx())
}

#[test]
fn finance_recognition_record_identity_section_and_http_fallbacks() {
    assert_ne!(
        ctx_scope("acme", 111, "recognition-1"),
        ctx_scope("acme", 111, "recognition-2")
    );
    assert_ne!(
        ctx_scope("acme", 111, "recognition-1"),
        ctx_scope("northstar", 111, "recognition-1")
    );
    let body = contract_workspace_body(true);
    let found_rec = Rec::new(200, &body);
    for section in [None, Some("overview")] {
        let texts = render_screen_record(
            recognition_section_root,
            http(Rec::new(200, &body)),
            "acme",
            "recognition-1",
            section,
        );
        assert!(case_has(&texts, "Recognition support"));
        assert!(case_has(&texts, "4000 Sales"));
        assert!(case_has(&texts, "15.00 THB"));
        assert!(!case_has(&texts, "Finance recognition not found"));
    }
    let allowed_texts = render_screen_record(
        recognition_section_root,
        http(found_rec.clone()),
        "acme",
        "recognition-1",
        Some("overview"),
    );
    assert!(case_has(&allowed_texts, "Recognition support"));
    let calls = found_rec.calls();
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/business-contracts"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let trimmed_texts = render_screen_record(
        recognition_record_root,
        http(Rec::new(200, &body)),
        "acme",
        " recognition-1 ",
        None,
    );
    assert!(case_has(&trimmed_texts, "Recognition support"));
    let section_rec = Rec::new(200, &body);
    let section_texts = render_screen_record(
        recognition_section_root,
        http(section_rec.clone()),
        "acme",
        "recognition-1",
        Some("history"),
    );
    assert!(case_has(&section_texts, "Finance recognition not found"));
    assert!(!case_has(&section_texts, "Recognition support"));
    assert!(section_rec.calls().is_empty());
    let wrong_texts = render_screen_record(
        recognition_record_root,
        http(Rec::new(200, &body)),
        "acme",
        "recognition-404",
        None,
    );
    assert!(case_has(&wrong_texts, "Finance recognition not found"));
    assert!(!case_has(&wrong_texts, "Recognition support"));
    assert!(!case_has(&wrong_texts, "September service allocation"));
    let mut stale: serde_json::Value = serde_json::from_str(&body).expect("body json");
    stale["data"]["recognitions"][0]["company_id"] = serde_json::json!("co-other");
    let stale_texts = render_screen_record(
        recognition_section_root,
        http(Rec::new(200, &stale.to_string())),
        "acme",
        "recognition-1",
        Some("overview"),
    );
    assert!(case_has(&stale_texts, "work context changed"));
    assert!(!case_has(&stale_texts, "Recognition support"));
    let denied_texts = render_screen_record(
        recognition_section_root,
        http(Rec::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No finance recognition access for this holding."}}"#,
        )),
        "acme",
        "recognition-1",
        Some("overview"),
    );
    assert!(case_has(
        &denied_texts,
        "No finance recognition access for this holding."
    ));
    assert!(!case_has(&denied_texts, "Recognition support"));
    assert!(!case_has(&denied_texts, "Finance recognition not found"));
    let tenant_rec = Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    );
    let tenant_texts = render_screen_record(
        recognition_section_root,
        tenant_port(tenant_rec.clone(), "northstar"),
        "northstar",
        "recognition-1",
        Some("overview"),
    );
    assert!(case_has(&tenant_texts, "That record was not found."));
    assert!(!case_has(&tenant_texts, "Recognition support"));
    let calls = tenant_rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/finance/business-contracts"
    );
}

#[test]
fn finance_obligation_record_identity_section_and_fallbacks() {
    assert_ne!(
        ctx_scope("acme", 111, "bill-1"),
        ctx_scope("acme", 111, "bill-2")
    );
    assert_ne!(
        ctx_scope("acme", 111, "bill-1"),
        ctx_scope("northstar", 111, "bill-1")
    );
    let body = contract_workspace_body(true);
    let found_rec = Rec::new(200, &body);
    for section in [None, Some("overview")] {
        let texts = render_screen_record(
            obligation_section_root,
            http(Rec::new(200, &body)),
            "acme",
            "bill-1",
            section,
        );
        assert!(case_has(&texts, "Finance obligation 2026-09"));
        assert!(case_has(&texts, "BC-1001 · Managed support agreement"));
        assert!(case_has(
            &texts,
            "support · Support · monthly · standalone 100.01 · revenue 4000 Sales"
        ));
        assert!(!case_has(&texts, "Finance obligation not found"));
    }
    let allowed_texts = render_screen_record(
        obligation_section_root,
        http(found_rec.clone()),
        "acme",
        "bill-1",
        Some("overview"),
    );
    assert!(case_has(&allowed_texts, "Finance obligation 2026-09"));
    assert!(case_has(&allowed_texts, "107.01 THB"));
    let calls = found_rec.calls();
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/business-contracts"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let section_rec = Rec::new(200, &body);
    let section_texts = render_screen_record(
        obligation_section_root,
        http(section_rec.clone()),
        "acme",
        "bill-1",
        Some("history"),
    );
    assert!(case_has(&section_texts, "Finance obligation not found"));
    assert!(!case_has(&section_texts, "Finance obligation 2026-09"));
    assert!(section_rec.calls().is_empty());
    let wrong_texts = render_screen_record(
        obligation_record_root,
        http(Rec::new(200, &body)),
        "acme",
        "bill-404",
        None,
    );
    assert!(case_has(&wrong_texts, "Finance obligation not found"));
    assert!(!case_has(&wrong_texts, "Finance obligation 2026-09"));
    assert!(!case_has(&wrong_texts, "standalone 100.01"));
    let denied_body = contract_workspace_body(false);
    let denied_texts = render_screen_record(
        obligation_section_root,
        http(Rec::new(200, &denied_body)),
        "acme",
        "bill-1",
        Some("overview"),
    );
    assert!(case_has(
        &denied_texts,
        "Your role cannot view this finance obligation."
    ));
    assert!(!case_has(&denied_texts, "Finance obligation 2026-09"));
    assert!(!case_has(&denied_texts, "Finance obligation not found"));
    let forbidden_texts = render_screen_record(
        obligation_section_root,
        http(Rec::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No finance obligation access for this holding."}}"#,
        )),
        "acme",
        "bill-1",
        Some("overview"),
    );
    assert!(case_has(
        &forbidden_texts,
        "No finance obligation access for this holding."
    ));
    assert!(!case_has(&forbidden_texts, "Finance obligation 2026-09"));
    assert!(!case_has(&forbidden_texts, "Finance obligation not found"));
    let mut stale: serde_json::Value = serde_json::from_str(&body).expect("body json");
    stale["data"]["bills"][0]["company_id"] = serde_json::json!("co-other");
    let stale_texts = render_screen_record(
        obligation_section_root,
        http(Rec::new(200, &stale.to_string())),
        "acme",
        "bill-1",
        Some("overview"),
    );
    assert!(case_has(&stale_texts, "work context changed"));
    assert!(!case_has(&stale_texts, "Finance obligation 2026-09"));
    let tenant_rec = Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    );
    let tenant_texts = render_screen_record(
        obligation_section_root,
        tenant_port(tenant_rec.clone(), "northstar"),
        "northstar",
        "bill-1",
        Some("overview"),
    );
    assert!(case_has(&tenant_texts, "That record was not found."));
    assert!(!case_has(&tenant_texts, "Finance obligation 2026-09"));
    let calls = tenant_rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/finance/business-contracts"
    );
}

#[test]
fn finance_report_row_record_pane_section_identity_section_and_fallbacks() {
    assert_ne!(ctx_scope("acme", 111, "1000"), ctx_scope("acme", 111, "1001"));
    assert_ne!(
        ctx_scope("acme", 111, "1000"),
        ctx_scope("northstar", 111, "1000")
    );
    let body = financial_report_body("co1", true);
    let found_rec = Rec::new(200, &body);
    for section in [None, Some("overview")] {
        let texts = render_screen_record(
            report_row_pane_section_root,
            http(Rec::new(200, &body)),
            "acme",
            "1000",
            section,
        );
        assert!(case_has(&texts, "Report row 1000"));
        assert!(case_has(&texts, "Cash and equivalents"));
        assert!(case_has(&texts, "2026-09-01 to 2026-09-30"));
        assert!(!case_has(&texts, "Report row not found"));
    }
    let allowed_texts = render_screen_record(
        report_row_pane_section_root,
        http(found_rec.clone()),
        "acme",
        "1000",
        Some("overview"),
    );
    assert!(case_has(&allowed_texts, "Report row 1000"));
    assert!(case_has(&allowed_texts, "100.00"));
    assert!(case_has(&allowed_texts, "25.00"));
    assert!(case_has(&allowed_texts, "75.00"));
    let calls = found_rec.calls();
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/statements"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let pane_texts = render_screen_record(
        report_row_pane_root,
        http(Rec::new(200, &body)),
        "acme",
        "1000",
        None,
    );
    assert!(case_has(&pane_texts, "Report row 1000"));
    assert!(case_has(&pane_texts, "Cash and equivalents"));
    assert!(!case_has(&pane_texts, "Report row not found"));
    let trimmed_texts = render_screen_record(
        report_row_section_root,
        http(Rec::new(200, &body)),
        "acme",
        " 1000 ",
        Some("overview"),
    );
    assert!(case_has(&trimmed_texts, "Report row 1000"));
    let section_rec = Rec::new(200, &body);
    let section_texts = render_screen_record(
        report_row_pane_section_root,
        http(section_rec.clone()),
        "acme",
        "1000",
        Some("history"),
    );
    assert!(case_has(&section_texts, "Report row not found"));
    assert!(!case_has(&section_texts, "Report row 1000"));
    assert!(section_rec.calls().is_empty());
    for id in ["100", "9999"] {
        let wrong_texts = render_screen_record(
            report_row_section_root,
            http(Rec::new(200, &body)),
            "acme",
            id,
            Some("overview"),
        );
        assert!(case_has(&wrong_texts, "Report row not found"));
        assert!(!case_has(&wrong_texts, "Cash and equivalents"));
    }
    let denied_body = financial_report_body("co1", false);
    let denied_texts = render_screen_record(
        report_row_pane_section_root,
        http(Rec::new(200, &denied_body)),
        "acme",
        "1000",
        Some("overview"),
    );
    assert!(case_has(
        &denied_texts,
        "Your role cannot view this report row."
    ));
    assert!(!case_has(&denied_texts, "Report row 1000"));
    assert!(!case_has(&denied_texts, "Report row not found"));
    let forbidden_texts = render_screen_record(
        report_row_pane_section_root,
        http(Rec::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No report access for this holding."}}"#,
        )),
        "acme",
        "1000",
        Some("overview"),
    );
    assert!(case_has(&forbidden_texts, "No report access for this holding."));
    assert!(!case_has(&forbidden_texts, "Report row 1000"));
    assert!(!case_has(&forbidden_texts, "Report row not found"));
    let stale_body = financial_report_body("co-other", true);
    let stale_texts = render_screen_record(
        report_row_pane_section_root,
        http(Rec::new(200, &stale_body)),
        "acme",
        "1000",
        Some("overview"),
    );
    assert!(case_has(&stale_texts, "work context changed"));
    assert!(!case_has(&stale_texts, "Report row 1000"));
    let tenant_rec = Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    );
    let tenant_texts = render_screen_record(
        report_row_pane_section_root,
        tenant_port(tenant_rec.clone(), "northstar"),
        "northstar",
        "1000",
        Some("overview"),
    );
    assert!(case_has(&tenant_texts, "That record was not found."));
    assert!(!case_has(&tenant_texts, "Report row 1000"));
    let calls = tenant_rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/finance/statements"
    );
}

fn tax_correction_pane_root(props: ScreenRecordProps) -> Element {
    TaxCorrectionRecordPane(props.port.0, props.holding_slug, props.id)
}

fn tax_correction_pane_section_root(props: ScreenRecordProps) -> Element {
    TaxCorrectionRecordPaneSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn bank_txn_pane_root(props: ScreenRecordProps) -> Element {
    BankTransactionRecordPane(props.port.0, props.holding_slug, props.id)
}

fn bank_txn_pane_section_root(props: ScreenRecordProps) -> Element {
    BankTransactionRecordPaneSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn bank_profile_pane_root(props: ScreenRecordProps) -> Element {
    BankProfileRecordPane(props.port.0, props.holding_slug, props.id)
}

fn bank_profile_pane_section_root(props: ScreenRecordProps) -> Element {
    BankProfileRecordPaneSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn payment_pane_root(props: ScreenRecordProps) -> Element {
    PaymentRecordPane(props.port.0, props.holding_slug, props.id)
}

fn payment_pane_section_root(props: ScreenRecordProps) -> Element {
    PaymentRecordPaneSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn tax_correction_entry_json(
    id: &str,
    reference: &str,
    claim_month: &str,
    tax_minor: i64,
    status: &str,
) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "chart_id": "chart-1",
        "source_type": "invoice",
        "source_id": "inv-1",
        "source_version": 2,
        "direction": "output",
        "document_date": "2026-01-01",
        "accounting_date": "2026-01-01",
        "tax_point_date": "2026-01-01",
        "claim_month": claim_month,
        "document_reference": reference,
        "treatment": "standard",
        "deductible_bps": 10000,
        "taxable_minor": 100000,
        "tax_minor": tax_minor,
        "deductible_minor": 0,
        "status": status,
        "version": 1,
        "prepared_by": "user-1",
        "reviewed_by": null,
        "review_reason": null,
        "correction_id": null,
        "replaces_entry_id": null,
        "original_entry_id": null,
        "evidence_json": "{\"facts\":{\"legalBasis\":\"Revenue Code section 82\",\"taxPointEvidence\":\"Delivered in January\",\"documentEvidence\":\"Original tax invoice held\"}}"
    })
}

fn tax_correction_body(correction_id: &str) -> String {
    serde_json::json!({
        "data": {
            "correction": {
                "id": correction_id,
                "root_entry_id": "entry-root-9",
                "family_source_id": "inv-source-9",
                "reason": "Correct the claim month",
                "status": "approved",
                "version": 2,
                "prepared_by": "user-1",
                "reviewed_by": "user-2",
                "review_reason": null
            },
            "entries": [{
                "previous": tax_correction_entry_json("entry-prev-9", "TAX-901", "2026-01", 7000, "approved"),
                "replacement": tax_correction_entry_json("entry-repl-9", "TAX-902", "2026-02", 7500, "prepared")
            }]
        },
        "context": {"companyId": "co1", "permissions": ["finance.read", "finance.write", "finance.approve"], "userId": "user-9"}
    })
    .to_string()
}

#[test]
fn tax_correction_record_pane_section_identity_section_and_fallbacks() {
    assert_ne!(
        ctx_scope("acme", 111, "corr-1"),
        ctx_scope("acme", 111, "corr-2")
    );
    assert_ne!(
        ctx_scope("acme", 111, "corr-1"),
        ctx_scope("northstar", 111, "corr-1")
    );
    let body = tax_correction_body("corr-1");
    let found_rec = Rec::new(200, &body);
    for section in [None, Some("overview")] {
        let texts = render_screen_record(
            tax_correction_pane_section_root,
            http(Rec::new(200, &body)),
            "acme",
            "corr-1",
            section,
        );
        assert!(case_has(&texts, "VAT correction · approved"));
        assert!(case_has(&texts, "Correct the claim month"));
        assert!(case_has(&texts, "entry-root-9"));
        assert!(case_has(&texts, "inv-source-9"));
        assert!(case_has(&texts, "TAX-901"));
        assert!(case_has(&texts, "TAX-902"));
        assert!(case_has(&texts, "2026-01"));
        assert!(case_has(&texts, "2026-02"));
        assert!(!case_has(&texts, "VAT correction not found"));
    }
    let allowed_texts = render_screen_record(
        tax_correction_pane_section_root,
        http(found_rec.clone()),
        "acme",
        "corr-1",
        Some("overview"),
    );
    assert!(case_has(&allowed_texts, "Correct the claim month"));
    let calls = found_rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/vat-corrections/corr-1"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let pane_texts = render_screen_record(
        tax_correction_pane_root,
        http(Rec::new(200, &body)),
        "acme",
        "corr-1",
        None,
    );
    assert!(case_has(&pane_texts, "Correct the claim month"));
    assert!(!case_has(&pane_texts, "VAT correction not found"));
    let trimmed_texts = render_screen_record(
        tax_correction_pane_root,
        http(Rec::new(200, &body)),
        "acme",
        " corr-1 ",
        None,
    );
    assert!(case_has(&trimmed_texts, "Correct the claim month"));
    let section_rec = Rec::new(200, &body);
    let section_texts = render_screen_record(
        tax_correction_pane_section_root,
        http(section_rec.clone()),
        "acme",
        "corr-1",
        Some("history"),
    );
    assert!(case_has(&section_texts, "VAT correction not found"));
    assert!(!case_has(&section_texts, "Correct the claim month"));
    assert!(section_rec.calls().is_empty());
    let not_found =
        r#"{"error":{"code":"VAT_CORRECTION_NOT_FOUND","message":"VAT correction not found in this company."}}"#;
    let wrong_texts = render_screen_record(
        tax_correction_pane_section_root,
        http(Rec::new(404, not_found)),
        "acme",
        "corr-404",
        Some("overview"),
    );
    assert!(case_has(&wrong_texts, "VAT correction not found"));
    assert!(!case_has(&wrong_texts, "Correct the claim month"));
    assert!(!case_has(&wrong_texts, "TAX-901"));
    let stale_texts = render_screen_record(
        tax_correction_pane_section_root,
        http(Rec::new(200, &tax_correction_body("corr-999"))),
        "acme",
        "corr-1",
        Some("overview"),
    );
    assert!(case_has(&stale_texts, "malformed tax correction detail"));
    assert!(!case_has(&stale_texts, "Correct the claim month"));
    let forbidden_texts = render_screen_record(
        tax_correction_pane_section_root,
        http(Rec::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No VAT correction access for this holding."}}"#,
        )),
        "acme",
        "corr-1",
        Some("overview"),
    );
    assert!(case_has(
        &forbidden_texts,
        "No VAT correction access for this holding."
    ));
    assert!(!case_has(&forbidden_texts, "Correct the claim month"));
    assert!(!case_has(&forbidden_texts, "VAT correction not found"));
    let tenant_rec = Rec::new(404, not_found);
    let tenant_texts = render_screen_record(
        tax_correction_pane_section_root,
        tenant_port(tenant_rec.clone(), "northstar"),
        "northstar",
        "corr-1",
        Some("overview"),
    );
    assert!(case_has(&tenant_texts, "VAT correction not found"));
    assert!(!case_has(&tenant_texts, "Correct the claim month"));
    let calls = tenant_rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/finance/vat-corrections/corr-1"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

fn bank_match_body(read: bool) -> String {
    let permissions: Vec<&str> = if read { vec!["finance.read"] } else { Vec::new() };
    serde_json::json!({
        "data": {
            "selectedTransaction": {
                "id": "bt1",
                "external_id": "EXT-9",
                "description": "Refund",
                "transaction_date": "2026-01-15",
                "amount_minor": -5000,
                "currency": "THB",
                "match_status": "unmatched",
                "matched_type": null,
                "matched_id": null,
                "version": 2,
                "bank_account": "bank-1",
                "statement_number": "S-1"
            },
            "payments": [{
                "id": "pay1",
                "payment_number": "P-1",
                "kind": "receipt",
                "status": "settled",
                "payment_date": "2026-01-14",
                "amount_minor": 5000,
                "withheld_minor": 0,
                "currency": "THB",
                "bank_account": "bank-1"
            }]
        },
        "context": {"permissions": permissions, "userId": "user-9"}
    })
    .to_string()
}

#[test]
fn bank_transaction_record_pane_section_identity_section_and_fallbacks() {
    assert_ne!(ctx_scope("acme", 111, "bt1"), ctx_scope("acme", 111, "bt2"));
    assert_ne!(
        ctx_scope("acme", 111, "bt1"),
        ctx_scope("northstar", 111, "bt1")
    );
    let body = bank_match_body(true);
    let found_rec = Rec::new(200, &body);
    for section in [None, Some("overview")] {
        let texts = render_screen_record(
            bank_txn_pane_section_root,
            http(Rec::new(200, &body)),
            "acme",
            "bt1",
            section,
        );
        assert!(case_has(&texts, "EXT-9"));
        assert!(case_has(&texts, "Refund"));
        assert!(case_has(&texts, "2026-01-15"));
        assert!(case_has(&texts, "-50.00 THB"));
        assert!(case_has(&texts, "unmatched"));
        assert!(case_has(&texts, "bank-1"));
        assert!(case_has(&texts, "S-1"));
        assert!(case_has(&texts, "Payment candidates"));
        assert!(case_has(&texts, "P-1"));
        assert!(!case_has(&texts, "Bank transaction not found"));
    }
    let allowed_texts = render_screen_record(
        bank_txn_pane_section_root,
        http(found_rec.clone()),
        "acme",
        "bt1",
        Some("overview"),
    );
    assert!(case_has(&allowed_texts, "EXT-9"));
    let calls = found_rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/bank?match=bt1"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let pane_texts = render_screen_record(
        bank_txn_pane_root,
        http(Rec::new(200, &body)),
        "acme",
        "bt1",
        None,
    );
    assert!(case_has(&pane_texts, "EXT-9"));
    assert!(!case_has(&pane_texts, "Bank transaction not found"));
    let section_rec = Rec::new(200, &body);
    let section_texts = render_screen_record(
        bank_txn_pane_section_root,
        http(section_rec.clone()),
        "acme",
        "bt1",
        Some("history"),
    );
    assert!(case_has(&section_texts, "Bank transaction not found"));
    assert!(!case_has(&section_texts, "EXT-9"));
    assert!(section_rec.calls().is_empty());
    let not_found = r#"{"error":{"code":"BANK_TRANSACTION_NOT_FOUND","message":"Bank movement not found in this Company."}}"#;
    let wrong_texts = render_screen_record(
        bank_txn_pane_section_root,
        http(Rec::new(404, not_found)),
        "acme",
        "bt-404",
        Some("overview"),
    );
    assert!(case_has(&wrong_texts, "Bank transaction not found"));
    assert!(!case_has(&wrong_texts, "EXT-9"));
    assert!(!case_has(&wrong_texts, "Refund"));
    let stale_texts = render_screen_record(
        bank_txn_pane_section_root,
        http(Rec::new(200, &body)),
        "acme",
        "bt-999",
        Some("overview"),
    );
    assert!(case_has(&stale_texts, "malformed bank match"));
    assert!(!case_has(&stale_texts, "Refund"));
    let denied_texts = render_screen_record(
        bank_txn_pane_section_root,
        http(Rec::new(200, &bank_match_body(false))),
        "acme",
        "bt1",
        Some("overview"),
    );
    assert!(case_has(
        &denied_texts,
        "Your role cannot view this bank transaction."
    ));
    assert!(!case_has(&denied_texts, "EXT-9"));
    assert!(!case_has(&denied_texts, "Refund"));
    assert!(!case_has(&denied_texts, "P-1"));
    let forbidden_texts = render_screen_record(
        bank_txn_pane_section_root,
        http(Rec::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No bank transaction access for this holding."}}"#,
        )),
        "acme",
        "bt1",
        Some("overview"),
    );
    assert!(case_has(
        &forbidden_texts,
        "No bank transaction access for this holding."
    ));
    assert!(!case_has(&forbidden_texts, "EXT-9"));
    assert!(!case_has(&forbidden_texts, "Bank transaction not found"));
    let tenant_rec = Rec::new(404, not_found);
    let tenant_texts = render_screen_record(
        bank_txn_pane_section_root,
        tenant_port(tenant_rec.clone(), "northstar"),
        "northstar",
        "bt1",
        Some("overview"),
    );
    assert!(case_has(&tenant_texts, "Bank transaction not found"));
    assert!(!case_has(&tenant_texts, "EXT-9"));
    let calls = tenant_rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/finance/bank?match=bt1"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

fn bank_profile_workspace_body(read: bool) -> String {
    let permissions: Vec<&str> = if read { vec!["finance.read"] } else { Vec::new() };
    serde_json::json!({
        "data": {
            "mappings": [
                {"id": "map-1", "name": "Kasikorn", "columns_json": "{}", "created_by": "user-1", "created_at": 1},
                {"id": "map-2", "name": "Bangkok Bank", "columns_json": "{}", "created_by": "user-1", "created_at": 2}
            ],
            "groups": [],
            "suggestions": [],
            "rows": [],
            "targets": [],
            "suggestionTargets": [],
            "pages": {
                "bank": {"nextCursor": null, "previousCursor": null},
                "cash": {"nextCursor": null, "previousCursor": null},
                "groups": {"nextCursor": null, "previousCursor": null}
            }
        },
        "context": {"permissions": permissions, "userId": "user-9"}
    })
    .to_string()
}

#[test]
fn bank_profile_record_pane_section_identity_section_and_fallbacks() {
    assert_ne!(
        ctx_scope("acme", 111, "map-1"),
        ctx_scope("acme", 111, "map-2")
    );
    assert_ne!(
        ctx_scope("acme", 111, "map-1"),
        ctx_scope("northstar", 111, "map-1")
    );
    let body = bank_profile_workspace_body(true);
    let found_rec = Rec::new(200, &body);
    for section in [None, Some("overview")] {
        let texts = render_screen_record(
            bank_profile_pane_section_root,
            http(Rec::new(200, &body)),
            "acme",
            "map-1",
            section,
        );
        assert!(case_has(&texts, "Kasikorn"));
        assert!(case_has(&texts, "map-1"));
        assert!(!case_has(&texts, "Bangkok Bank"));
        assert!(!case_has(&texts, "Bank profile not found"));
    }
    let allowed_texts = render_screen_record(
        bank_profile_pane_section_root,
        http(found_rec.clone()),
        "acme",
        "map-1",
        Some("overview"),
    );
    assert!(case_has(&allowed_texts, "Kasikorn"));
    let calls = found_rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/bank-match-groups"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let pane_texts = render_screen_record(
        bank_profile_pane_root,
        http(Rec::new(200, &body)),
        "acme",
        "map-1",
        None,
    );
    assert!(case_has(&pane_texts, "Kasikorn"));
    assert!(!case_has(&pane_texts, "Bank profile not found"));
    let section_rec = Rec::new(200, &body);
    let section_texts = render_screen_record(
        bank_profile_pane_section_root,
        http(section_rec.clone()),
        "acme",
        "map-1",
        Some("history"),
    );
    assert!(case_has(&section_texts, "Bank profile not found"));
    assert!(!case_has(&section_texts, "Kasikorn"));
    assert!(section_rec.calls().is_empty());
    let wrong_texts = render_screen_record(
        bank_profile_pane_section_root,
        http(Rec::new(200, &body)),
        "acme",
        "map-404",
        Some("overview"),
    );
    assert!(case_has(&wrong_texts, "Bank profile not found"));
    assert!(!case_has(&wrong_texts, "Kasikorn"));
    assert!(!case_has(&wrong_texts, "map-1"));
    let denied_texts = render_screen_record(
        bank_profile_pane_section_root,
        http(Rec::new(200, &bank_profile_workspace_body(false))),
        "acme",
        "map-1",
        Some("overview"),
    );
    assert!(case_has(
        &denied_texts,
        "Your role cannot view this bank profile."
    ));
    assert!(!case_has(&denied_texts, "Kasikorn"));
    assert!(!case_has(&denied_texts, "map-1"));
    assert!(!case_has(&denied_texts, "Bank profile not found"));
    let forbidden_texts = render_screen_record(
        bank_profile_pane_section_root,
        http(Rec::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No bank profile access for this holding."}}"#,
        )),
        "acme",
        "map-1",
        Some("overview"),
    );
    assert!(case_has(
        &forbidden_texts,
        "No bank profile access for this holding."
    ));
    assert!(!case_has(&forbidden_texts, "Kasikorn"));
    assert!(!case_has(&forbidden_texts, "Bank profile not found"));
    let tenant_rec = Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    );
    let tenant_texts = render_screen_record(
        bank_profile_pane_section_root,
        tenant_port(tenant_rec.clone(), "northstar"),
        "northstar",
        "map-1",
        Some("overview"),
    );
    assert!(case_has(&tenant_texts, "That record was not found."));
    assert!(!case_has(&tenant_texts, "Kasikorn"));
    let calls = tenant_rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/finance/bank-match-groups"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn payment_record_pane_section_identity_section_and_http_fallbacks() {
    assert_ne!(
        ctx_scope("acme", 111, "pay1"),
        ctx_scope("acme", 111, "pay2")
    );
    assert_ne!(
        ctx_scope("acme", 111, "pay1"),
        ctx_scope("northstar", 111, "pay1")
    );
    let body = payment_detail_json("pay1", "draft", 1);
    let found_rec = Rec::new(200, &body);
    for section in [None, Some("overview")] {
        let texts = render_screen_record(
            payment_pane_section_root,
            http(Rec::new(200, &body)),
            "acme",
            "pay1",
            section,
        );
        assert!(case_has(&texts, "PAY-1"));
        assert!(case_has(&texts, "Acme"));
        assert!(case_has(&texts, "250.00 THB"));
        assert!(case_has(&texts, "bank-1"));
        assert!(case_has(&texts, "INV-1"));
        assert!(!case_has(&texts, "Payment not found"));
    }
    let allowed_texts = render_screen_record(
        payment_pane_section_root,
        http(found_rec.clone()),
        "acme",
        "pay1",
        Some("overview"),
    );
    assert!(case_has(&allowed_texts, "PAY-1"));
    let calls = found_rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/payments/pay1/workspace"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let pane_texts = render_screen_record(
        payment_pane_root,
        http(Rec::new(200, &body)),
        "acme",
        "pay1",
        None,
    );
    assert!(case_has(&pane_texts, "PAY-1"));
    assert!(!case_has(&pane_texts, "Payment not found"));
    let section_rec = Rec::new(200, &body);
    let section_texts = render_screen_record(
        payment_pane_section_root,
        http(section_rec.clone()),
        "acme",
        "pay1",
        Some("history"),
    );
    assert!(case_has(&section_texts, "Payment not found"));
    assert!(!case_has(&section_texts, "PAY-1"));
    assert!(section_rec.calls().is_empty());
    let mut denied: serde_json::Value = serde_json::from_str(&body).expect("body json");
    denied["context"]["permissions"] = serde_json::json!([]);
    let denied_texts = render_screen_record(
        payment_pane_section_root,
        http(Rec::new(200, &denied.to_string())),
        "acme",
        "pay1",
        Some("overview"),
    );
    assert!(case_has(
        &denied_texts,
        "Your role cannot view this payment."
    ));
    assert!(!case_has(&denied_texts, "PAY-1"));
    assert!(!case_has(&denied_texts, "250.00 THB"));
    assert!(!case_has(&denied_texts, "Payment not found"));
    let mut stale: serde_json::Value = serde_json::from_str(&body).expect("body json");
    stale["data"]["payment"]["company_id"] = serde_json::json!("co-other");
    let stale_texts = render_screen_record(
        payment_pane_section_root,
        http(Rec::new(200, &stale.to_string())),
        "acme",
        "pay1",
        Some("overview"),
    );
    assert!(case_has(&stale_texts, "work context changed"));
    assert!(!case_has(&stale_texts, "PAY-1"));
    let forbidden_texts = render_screen_record(
        payment_pane_section_root,
        http(Rec::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No payment access for this holding."}}"#,
        )),
        "acme",
        "pay1",
        Some("overview"),
    );
    assert!(case_has(
        &forbidden_texts,
        "No payment access for this holding."
    ));
    assert!(!case_has(&forbidden_texts, "PAY-1"));
    assert!(!case_has(&forbidden_texts, "Payment not found"));
    let not_found =
        r#"{"error":{"code":"PAYMENT_NOT_FOUND","message":"Payment not found in this company."}}"#;
    let tenant_rec = Rec::new(404, not_found);
    let tenant_texts = render_screen_record(
        payment_pane_section_root,
        tenant_port(tenant_rec.clone(), "northstar"),
        "northstar",
        "pay1",
        Some("overview"),
    );
    assert!(case_has(&tenant_texts, "Payment not found"));
    assert!(!case_has(&tenant_texts, "PAY-1"));
    let calls = tenant_rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/finance/payments/pay1/workspace"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn tax_package_record_forbidden_fallback_hides_package() {
    let texts = render_tax_pkg(
        http(Rec::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No VAT package access for this holding."}}"#,
        )),
        "acme",
        "pkg-1",
    );
    assert!(case_has(
        &texts,
        "No VAT package access for this holding."
    ));
    assert!(!case_has(&texts, "PP30 workpaper"));
    assert!(!case_has(&texts, "Monthly PP30 preparation"));
    assert!(!case_has(&texts, "INV-1"));
    assert!(!case_has(&texts, "VAT workpaper package not found"));
}

fn invoice_pane_root(props: ScreenRecordProps) -> Element {
    InvoiceRecordPane(props.port.0, props.holding_slug, props.id)
}

fn invoice_pane_section_root(props: ScreenRecordProps) -> Element {
    InvoiceRecordPaneSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn refund_pane_root(props: ScreenRecordProps) -> Element {
    RefundRecordPane(props.port.0, props.holding_slug, props.id)
}

fn refund_pane_section_root(props: ScreenRecordProps) -> Element {
    RefundRecordPaneSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn stmt_pane_root(props: ScreenRecordProps) -> Element {
    StatementPackageRecordPane(props.port.0, props.holding_slug, props.id)
}

fn stmt_pane_section_root(props: ScreenRecordProps) -> Element {
    StatementPackageRecordPaneSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn case_screen_root(props: ScreenRecordProps) -> Element {
    CollectionCaseRecord(props.port.0, props.holding_slug, props.id)
}

fn forecast_screen_root(props: ScreenRecordProps) -> Element {
    CashForecastRecord(props.port.0, props.holding_slug, props.id)
}

fn render_port_record(
    root: fn(ScreenRecordProps) -> Element,
    port: Arc<dyn FinancePort>,
    slug: &str,
    id: &str,
    section: Option<&str>,
) -> Vec<String> {
    let mut dom = VirtualDom::new_with_props(
        root,
        ScreenRecordProps {
            port: CasePort(port),
            holding_slug: slug.to_owned(),
            id: id.to_owned(),
            section: section.map(str::to_owned),
        },
    );
    let mut texts = Vec::new();
    collect_case_texts(&mut texts, &dom.rebuild_to_vec());
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect_case_texts(&mut texts, &mutations);
        if done {
            break;
        }
    }
    texts
}

#[test]
fn invoice_record_pane_section_identity_section_and_http_fallbacks() {
    assert_ne!(ctx_scope("acme", 111, "inv1"), ctx_scope("acme", 111, "inv2"));
    assert_ne!(
        ctx_scope("acme", 111, "inv1"),
        ctx_scope("northstar", 111, "inv1")
    );
    let body = r#"{"data":{"invoice":{"id":"inv1","invoice_number":"INV-1","status":"paid","total_minor":186400,"currency":"THB","party_name":"Acme","version":2,"kind":"receivable","source_type":"standalone"}},"context":{"permissions":["finance.read"]}}"#;
    let found_rec = Rec::new(200, body);
    for section in [None, Some("overview")] {
        let texts = render_screen_record(
            invoice_pane_section_root,
            http(Rec::new(200, body)),
            "acme",
            "inv1",
            section,
        );
        assert!(case_has(&texts, "INV-1"));
        assert!(case_has(&texts, "Acme"));
        assert!(case_has(&texts, "1,864.00 THB"));
        assert!(case_has(&texts, "paid"));
        assert!(!case_has(&texts, "Invoice not found"));
    }
    let allowed_texts = render_screen_record(
        invoice_pane_section_root,
        http(found_rec.clone()),
        "acme",
        "inv1",
        Some("overview"),
    );
    assert!(case_has(&allowed_texts, "INV-1"));
    let calls = found_rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/invoices/inv1/workspace"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let pane_texts = render_screen_record(
        invoice_pane_root,
        http(Rec::new(200, body)),
        "acme",
        "inv1",
        None,
    );
    assert!(case_has(&pane_texts, "INV-1"));
    assert!(!case_has(&pane_texts, "Invoice not found"));
    let section_rec = Rec::new(200, body);
    let section_texts = render_screen_record(
        invoice_pane_section_root,
        http(section_rec.clone()),
        "acme",
        "inv1",
        Some("history"),
    );
    assert!(case_has(&section_texts, "Invoice not found"));
    assert!(!case_has(&section_texts, "INV-1"));
    assert!(section_rec.calls().is_empty());
    let mut denied: serde_json::Value = serde_json::from_str(body).expect("body json");
    denied["context"]["permissions"] = serde_json::json!([]);
    let denied_texts = render_screen_record(
        invoice_pane_section_root,
        http(Rec::new(200, &denied.to_string())),
        "acme",
        "inv1",
        Some("overview"),
    );
    assert!(case_has(&denied_texts, "Your role cannot view this invoice."));
    assert!(!case_has(&denied_texts, "INV-1"));
    assert!(!case_has(&denied_texts, "1,864.00 THB"));
    assert!(!case_has(&denied_texts, "Invoice not found"));
    let mut stale: serde_json::Value = serde_json::from_str(body).expect("body json");
    stale["data"]["invoice"]["id"] = serde_json::json!("inv-other");
    let stale_texts = render_screen_record(
        invoice_pane_section_root,
        http(Rec::new(200, &stale.to_string())),
        "acme",
        "inv1",
        Some("overview"),
    );
    assert!(case_has(&stale_texts, "malformed invoice row"));
    assert!(!case_has(&stale_texts, "INV-1"));
    assert!(!case_has(&stale_texts, "1,864.00 THB"));
    let forbidden_texts = render_screen_record(
        invoice_pane_section_root,
        http(Rec::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No invoice access for this holding."}}"#,
        )),
        "acme",
        "inv1",
        Some("overview"),
    );
    assert!(case_has(
        &forbidden_texts,
        "No invoice access for this holding."
    ));
    assert!(!case_has(&forbidden_texts, "INV-1"));
    assert!(!case_has(&forbidden_texts, "Invoice not found"));
    let tenant_rec = Rec::new(
        404,
        r#"{"error":{"code":"INVOICE_NOT_FOUND","message":"Invoice not found in this company."}}"#,
    );
    let tenant_texts = render_screen_record(
        invoice_pane_section_root,
        tenant_port(tenant_rec.clone(), "northstar"),
        "northstar",
        "inv1",
        Some("overview"),
    );
    assert!(case_has(&tenant_texts, "Invoice not found"));
    assert!(!case_has(&tenant_texts, "INV-1"));
    let calls = tenant_rec.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/finance/invoices/inv1/workspace"
    );
    assert_eq!(
        calls[1].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/finance/invoices/inv1"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn refund_record_pane_section_identity_section_and_http_fallbacks() {
    assert_ne!(ctx_scope("acme", 111, "rf1"), ctx_scope("acme", 111, "rf2"));
    assert_ne!(
        ctx_scope("acme", 111, "rf1"),
        ctx_scope("northstar", 111, "rf1")
    );
    let body = format!(
        r#"{{"data":{{"owner":{},"instructions":[],"accounts":[],"periods":[],"bank":[],"fxAccounts":[],"canApprove":true,"canPay":false,"canReviewException":true,"userId":"user-9"}},"context":{{"permissions":["finance.read"]}}}}"#,
        refund_body("rf1")
    );
    let found_rec = Rec::new(200, &body);
    for section in [None, Some("overview")] {
        let texts = render_screen_record(
            refund_pane_section_root,
            http(Rec::new(200, &body)),
            "acme",
            "rf1",
            section,
        );
        assert!(case_has(&texts, "RET-1"));
        assert!(case_has(&texts, "Acme"));
        assert!(case_has(&texts, "125.00 THB"));
        assert!(case_has(&texts, "pending"));
        assert!(case_has(&texts, "No payment instructions yet."));
        assert!(!case_has(&texts, "Refund not found"));
    }
    let allowed_texts = render_screen_record(
        refund_pane_section_root,
        http(found_rec.clone()),
        "acme",
        "rf1",
        Some("overview"),
    );
    assert!(case_has(&allowed_texts, "RET-1"));
    let calls = found_rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/refunds/rf1"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let pane_texts = render_screen_record(
        refund_pane_root,
        http(Rec::new(200, &body)),
        "acme",
        "rf1",
        None,
    );
    assert!(case_has(&pane_texts, "RET-1"));
    assert!(!case_has(&pane_texts, "Refund not found"));
    let section_rec = Rec::new(200, &body);
    let section_texts = render_screen_record(
        refund_pane_section_root,
        http(section_rec.clone()),
        "acme",
        "rf1",
        Some("history"),
    );
    assert!(case_has(&section_texts, "Refund not found"));
    assert!(!case_has(&section_texts, "RET-1"));
    assert!(section_rec.calls().is_empty());
    let mut denied: serde_json::Value = serde_json::from_str(&body).expect("body json");
    denied["context"]["permissions"] = serde_json::json!([]);
    let denied_texts = render_screen_record(
        refund_pane_section_root,
        http(Rec::new(200, &denied.to_string())),
        "acme",
        "rf1",
        Some("overview"),
    );
    assert!(case_has(&denied_texts, "Your role cannot view this refund."));
    assert!(!case_has(&denied_texts, "RET-1"));
    assert!(!case_has(&denied_texts, "125.00 THB"));
    assert!(!case_has(&denied_texts, "Refund not found"));
    let mismatched = format!(
        r#"{{"data":{{"owner":{},"instructions":[],"canApprove":true,"canPay":false,"canReviewException":true}},"context":{{"permissions":["finance.read"]}}}}"#,
        refund_body("rf-other")
    );
    let stale_texts = render_screen_record(
        refund_pane_section_root,
        http(Rec::new(200, &mismatched)),
        "acme",
        "rf1",
        Some("overview"),
    );
    assert!(case_has(&stale_texts, "malformed refund workspace"));
    assert!(!case_has(&stale_texts, "RET-1"));
    assert!(!case_has(&stale_texts, "125.00 THB"));
    let forbidden_texts = render_screen_record(
        refund_pane_section_root,
        http(Rec::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No refund access for this holding."}}"#,
        )),
        "acme",
        "rf1",
        Some("overview"),
    );
    assert!(case_has(
        &forbidden_texts,
        "No refund access for this holding."
    ));
    assert!(!case_has(&forbidden_texts, "RET-1"));
    assert!(!case_has(&forbidden_texts, "Refund not found"));
    let tenant_rec = Rec::new(
        404,
        r#"{"error":{"code":"REFUND_NOT_FOUND","message":"Refund obligation not found."}}"#,
    );
    let tenant_texts = render_screen_record(
        refund_pane_section_root,
        tenant_port(tenant_rec.clone(), "northstar"),
        "northstar",
        "rf1",
        Some("overview"),
    );
    assert!(case_has(&tenant_texts, "Refund not found"));
    assert!(!case_has(&tenant_texts, "RET-1"));
    let calls = tenant_rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/finance/refunds/rf1"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn refund_record_blank_id_not_found_without_load() {
    for id in ["", " "] {
        let rec = Rec::new(200, "{}");
        let texts = render_screen_record(
            refund_pane_root,
            http(rec.clone()),
            "acme",
            id,
            None,
        );
        assert!(case_has(&texts, "Refund not found"), "{texts:?}");
        assert!(!case_has(&texts, "RET-1"), "{texts:?}");
        assert!(rec.calls().is_empty(), "{:?}", rec.calls());
    }
}

struct StmtFake {
    access: Access,
    charts: Vec<ChartRef>,
    packages: Vec<StatementPackage>,
    log: Arc<Mutex<Vec<String>>>,
}

impl FinancePort for StmtFake {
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

    fn access<'a>(&'a self) -> Fut<'a, Access> {
        let access = self.access.clone();
        Box::pin(async move { Ok(access) })
    }

    fn list_charts<'a>(&'a self) -> Fut<'a, Vec<ChartRef>> {
        self.log.lock().expect("log lock").push("charts".to_owned());
        let charts = self.charts.clone();
        Box::pin(async move { Ok(charts) })
    }

    fn list_statement_packages<'a>(
        &'a self,
        chart_id: &'a str,
    ) -> Fut<'a, Vec<StatementPackage>> {
        self.log
            .lock()
            .expect("log lock")
            .push(format!("packages:{chart_id}"));
        let packages = self.packages.clone();
        Box::pin(async move { Ok(packages) })
    }
}

fn stmt_port(access: Access, log: Arc<Mutex<Vec<String>>>) -> Arc<dyn FinancePort> {
    Arc::new(StmtFake {
        access,
        charts: vec![ChartRef {
            id: "chart-1".to_owned(),
            name: "Main".to_owned(),
            base_currency: "THB".to_owned(),
            status: "active".to_owned(),
        }],
        packages: vec![StatementPackage {
            id: "pkg-1".to_owned(),
            start_date: "2026-01-01".to_owned(),
            end_date: "2026-01-31".to_owned(),
            comparative_start_date: "2025-01-01".to_owned(),
            comparative_end_date: "2025-01-31".to_owned(),
            edition: 1,
            previous_package_id: None,
            status: "issued".to_owned(),
            version: 2,
            prepared_by: "user-1".to_owned(),
        }],
        log,
    })
}

fn stmt_read_access() -> Access {
    Access {
        read: true,
        write: false,
        approve: false,
        pay: false,
        role: Some("accountant".to_owned()),
    }
}

#[test]
fn statement_package_record_pane_section_identity_section_and_fallbacks() {
    assert_ne!(
        ctx_scope("acme", 111, "pkg-1"),
        ctx_scope("acme", 111, "pkg-2")
    );
    assert_ne!(
        ctx_scope("acme", 111, "pkg-1"),
        ctx_scope("northstar", 111, "pkg-1")
    );
    let found_log = Arc::new(Mutex::new(Vec::new()));
    for section in [None, Some("overview")] {
        let texts = render_port_record(
            stmt_pane_section_root,
            stmt_port(stmt_read_access(), Arc::new(Mutex::new(Vec::new()))),
            "acme",
            "pkg-1",
            section,
        );
        assert!(case_has(&texts, "Financial statement edition 1"));
        assert!(case_has(&texts, "2026-01-01 to 2026-01-31"));
        assert!(case_has(&texts, "2025-01-01 to 2025-01-31"));
        assert!(case_has(&texts, "issued"));
        assert!(case_has(&texts, "user-1"));
        assert!(case_has(
            &texts,
            "This edition is issued. Download the retained statement from the workspace app."
        ));
        assert!(case_has(&texts, "Prepare retained HTML"));
        assert!(!case_has(&texts, "not available on this connection"));
        assert!(!case_has(&texts, "Financial statement edition not found"));
    }
    let allowed_texts = render_port_record(
        stmt_pane_section_root,
        stmt_port(stmt_read_access(), found_log.clone()),
        "acme",
        "pkg-1",
        Some("overview"),
    );
    assert!(case_has(&allowed_texts, "Financial statement edition 1"));
    let log = found_log.lock().expect("log lock").clone();
    assert!(log.iter().any(|entry| entry == "charts"), "{log:?}");
    assert!(
        log.iter().any(|entry| entry == "packages:chart-1"),
        "{log:?}"
    );
    let pane_texts = render_port_record(
        stmt_pane_root,
        stmt_port(stmt_read_access(), Arc::new(Mutex::new(Vec::new()))),
        "acme",
        "pkg-1",
        None,
    );
    assert!(case_has(&pane_texts, "Financial statement edition 1"));
    assert!(!case_has(&pane_texts, "Financial statement edition not found"));
    let section_log = Arc::new(Mutex::new(Vec::new()));
    let section_texts = render_port_record(
        stmt_pane_section_root,
        stmt_port(stmt_read_access(), section_log.clone()),
        "acme",
        "pkg-1",
        Some("history"),
    );
    assert!(case_has(
        &section_texts,
        "Financial statement edition not found"
    ));
    assert!(!case_has(&section_texts, "Financial statement edition 1"));
    assert!(section_log.lock().expect("log lock").is_empty());
    let denied_log = Arc::new(Mutex::new(Vec::new()));
    let denied_texts = render_port_record(
        stmt_pane_section_root,
        stmt_port(Access::none(), denied_log.clone()),
        "acme",
        "pkg-1",
        Some("overview"),
    );
    assert!(case_has(
        &denied_texts,
        "Your role cannot view financial statement editions."
    ));
    assert!(!case_has(&denied_texts, "Financial statement edition 1"));
    assert!(!case_has(&denied_texts, "2026-01-01 to 2026-01-31"));
    assert!(!case_has(&denied_texts, "Financial statement edition not found"));
    assert!(denied_log.lock().expect("log lock").is_empty());
    let wrong_texts = render_port_record(
        stmt_pane_section_root,
        stmt_port(stmt_read_access(), Arc::new(Mutex::new(Vec::new()))),
        "acme",
        "pkg-404",
        Some("overview"),
    );
    assert!(case_has(
        &wrong_texts,
        "Financial statement edition not found"
    ));
    assert!(case_has(
        &wrong_texts,
        "It may belong to another workspace, or it may no longer exist."
    ));
    assert!(!case_has(&wrong_texts, "2026-01-01 to 2026-01-31"));
    assert!(!case_has(&wrong_texts, "user-1"));
}

struct ForecastFake {
    charts: Vec<ChartRef>,
    forecast: Result<CashForecast, FinanceError>,
    log: Arc<Mutex<Vec<String>>>,
}

impl FinancePort for ForecastFake {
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

    fn list_charts<'a>(&'a self) -> Fut<'a, Vec<ChartRef>> {
        self.log.lock().expect("log lock").push("charts".to_owned());
        let charts = self.charts.clone();
        Box::pin(async move { Ok(charts) })
    }

    fn get_cash_forecast<'a>(
        &'a self,
        chart_id: &'a str,
        _as_of: Option<&'a str>,
    ) -> Fut<'a, CashForecast> {
        self.log
            .lock()
            .expect("log lock")
            .push(format!("forecast:{chart_id}"));
        let forecast = self.forecast.clone();
        Box::pin(async move { forecast })
    }
}

fn forecast_port(
    forecast: Result<CashForecast, FinanceError>,
    log: Arc<Mutex<Vec<String>>>,
) -> Arc<dyn FinancePort> {
    Arc::new(ForecastFake {
        charts: vec![ChartRef {
            id: "chart-1".to_owned(),
            name: "Main".to_owned(),
            base_currency: "THB".to_owned(),
            status: "active".to_owned(),
        }],
        forecast,
        log,
    })
}

fn forecast_sample() -> CashForecast {
    CashForecast {
        chart_id: "chart-1".to_owned(),
        as_of: "2026-02-10".to_owned(),
        currency: "THB".to_owned(),
        opening: "500.00".to_owned(),
        basis: "Due dates and recorded amounts.".to_owned(),
        months: vec![CashForecastMonth {
            month: "2026-02".to_owned(),
            movement: "1070.00".to_owned(),
            closing: "1570.00".to_owned(),
            invoice_ids: vec!["inv-1".to_owned()],
        }],
        access: stmt_read_access(),
    }
}

#[test]
fn cash_forecast_record_identity_and_http_fallbacks() {
    assert_ne!(
        ctx_scope("acme", 111, "2026-02"),
        ctx_scope("acme", 111, "2026-03")
    );
    assert_ne!(
        ctx_scope("acme", 111, "2026-02"),
        ctx_scope("northstar", 111, "2026-02")
    );
    let found_log = Arc::new(Mutex::new(Vec::new()));
    let allowed_texts = render_port_record(
        forecast_screen_root,
        forecast_port(Ok(forecast_sample()), found_log.clone()),
        "acme",
        "2026-02",
        None,
    );
    assert!(case_has(&allowed_texts, "2026-02"));
    assert!(case_has(
        &allowed_texts,
        "Movement 1070.00 · closing 1570.00 THB"
    ));
    assert!(case_has(&allowed_texts, "Chart chart-1"));
    assert!(case_has(&allowed_texts, "as of 2026-02-10"));
    assert!(case_has(&allowed_texts, "inv-1"));
    assert!(case_has(&allowed_texts, "Invoices through this month"));
    assert!(!case_has(&allowed_texts, "No invoices fall through this month."));
    let log = found_log.lock().expect("log lock").clone();
    assert!(log.iter().any(|entry| entry == "charts"), "{log:?}");
    assert!(
        log.iter().any(|entry| entry == "forecast:chart-1"),
        "{log:?}"
    );
    let wrong_texts = render_port_record(
        forecast_screen_root,
        forecast_port(Ok(forecast_sample()), Arc::new(Mutex::new(Vec::new()))),
        "acme",
        "2026-03",
        None,
    );
    assert!(case_has(&wrong_texts, "Cash forecast month"));
    assert!(case_has(
        &wrong_texts,
        "It may belong to another workspace, or it may no longer exist."
    ));
    assert!(!case_has(&wrong_texts, "Movement 1070.00"));
    assert!(!case_has(&wrong_texts, "inv-1"));
    let forbidden_texts = render_port_record(
        forecast_screen_root,
        forecast_port(
            Err(FinanceError::Forbidden(
                "No cash forecast access for this holding.".to_owned(),
            )),
            Arc::new(Mutex::new(Vec::new())),
        ),
        "acme",
        "2026-02",
        None,
    );
    assert!(case_has(
        &forbidden_texts,
        "No cash forecast access for this holding."
    ));
    assert!(!case_has(&forbidden_texts, "Movement 1070.00"));
}

fn collection_case_value(company: &str) -> serde_json::Value {
    serde_json::json!({
        "data": {
            "asOf": "2026-02-10",
            "invoices": [{"id": "inv-1", "invoice_number": "INV-1", "due_date": "2026-01-01", "currency": "THB", "outstanding_minor": 107000, "version": 3, "party_name": "Acme Co"}],
            "cases": [{"id": "case-1", "company_id": company, "invoice_id": "inv-1", "invoice_version": 3, "current_invoice_version": 3, "as_of_date": "2026-02-10", "stage": "overdue_7", "amount_minor": 107000, "currency": "THB", "message": "Please settle invoice INV-1.", "status": "draft", "version": 1, "prepared_by": "user-1", "reviewed_by": null, "review_reason": null, "parent_case_id": null, "revision_number": null, "revision_reason": null, "is_current": 1}],
            "pages": {"invoices": {"nextCursor": null, "previousCursor": null}, "cases": {"nextCursor": null, "previousCursor": null}}
        },
        "context": {"companyId": "co1", "permissions": ["finance.read"], "userId": "user-9"}
    })
}

#[test]
fn collection_case_record_http_fallbacks_hide_case() {
    let forbidden_texts = render_screen_record(
        case_screen_root,
        http(Rec::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No collection access for this holding."}}"#,
        )),
        "acme",
        "case-1",
        None,
    );
    assert!(case_has(
        &forbidden_texts,
        "No collection access for this holding."
    ));
    assert!(!case_has(&forbidden_texts, "Case case-1"));
    assert!(!case_has(&forbidden_texts, "Please settle invoice INV-1."));
    assert!(!case_has(&forbidden_texts, "1,070.00 THB"));
    let stale_body = collection_case_value("co-other").to_string();
    let stale_texts = render_screen_record(
        case_screen_root,
        http(Rec::new(200, &stale_body)),
        "acme",
        "case-1",
        None,
    );
    assert!(case_has(&stale_texts, "work context changed"));
    assert!(!case_has(&stale_texts, "Case case-1"));
    assert!(!case_has(&stale_texts, "Please settle invoice INV-1."));
    assert!(!case_has(&stale_texts, "1,070.00 THB"));
    let tenant_rec = Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    );
    let tenant_texts = render_screen_record(
        case_screen_root,
        tenant_port(tenant_rec.clone(), "northstar"),
        "northstar",
        "case-1",
        None,
    );
    assert!(case_has(&tenant_texts, "That record was not found."));
    assert!(!case_has(&tenant_texts, "Case case-1"));
    assert!(!case_has(&tenant_texts, "Please settle invoice INV-1."));
    let calls = tenant_rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/finance/collection-cases"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

fn accrual_run_section_root(props: ScreenRecordProps) -> Element {
    AccrualRunRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn accrual_schedule_section_root(props: ScreenRecordProps) -> Element {
    AccrualScheduleRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn bill_record_screen_root(props: ScreenRecordProps) -> Element {
    BusinessBillRecord(props.port.0, props.holding_slug, props.id)
}

fn accrual_workspace_body(read: bool) -> String {
    let permissions: Vec<&str> = if read {
        vec!["finance.read", "finance.write"]
    } else {
        vec!["finance.write"]
    };
    serde_json::json!({
        "data": {
            "schedules": [{
                "id": "sched-1",
                "description": "Monthly rent accrual",
                "debit_account_id": "acct-debit",
                "credit_account_id": "acct-credit",
                "debit_code": "6100",
                "debit_name": "Rent expense",
                "credit_code": "2100",
                "credit_name": "Accrued liabilities",
                "currency": "THB",
                "total_minor": 120050,
                "start_date": "2025-01-01",
                "end_date": "2025-12-01",
                "next_run_date": "2025-01-01",
                "frequency": "monthly",
                "status": "draft",
                "version": 1,
                "created_by": "user-1"
            }],
            "runs": [{
                "id": "run-1",
                "schedule_id": "sched-1",
                "description": "Monthly rent accrual",
                "period_start": "2025-01-01",
                "period_end": "2025-01-31",
                "amount_minor": 10004,
                "currency": "THB",
                "journal_id": "journal-1",
                "schedule_version": 1,
                "status": "prepared",
                "version": 1,
                "prepared_by": "user-2"
            }],
            "accounts": [
                {"id": "acct-debit", "code": "6100", "name": "Rent expense", "currency": "THB"},
                {"id": "acct-credit", "code": "2100", "name": "Accrued liabilities", "currency": "THB"}
            ]
        },
        "context": {"role": "accountant", "userId": "user-9", "permissions": permissions}
    })
    .to_string()
}

#[test]
fn accrual_run_record_section_identity_section_and_fallbacks() {
    assert_ne!(
        ctx_scope("acme", 111, "run-1"),
        ctx_scope("acme", 111, "run-2")
    );
    assert_ne!(
        ctx_scope("acme", 111, "run-1"),
        ctx_scope("northstar", 111, "run-1")
    );
    let body = accrual_workspace_body(true);
    for section in [None, Some("overview")] {
        let texts = render_screen_record(
            accrual_run_section_root,
            http(Rec::new(200, &body)),
            "acme",
            "run-1",
            section,
        );
        assert!(case_has(&texts, "Accrual run 2025-01-01 to 2025-01-31"));
        assert!(case_has(&texts, "100.04 THB"));
        assert!(case_has(&texts, "journal-1"));
        assert!(!case_has(&texts, "Accrual run not found"));
    }
    let found_rec = Rec::new(200, &body);
    let allowed_texts = render_screen_record(
        accrual_run_section_root,
        http(found_rec.clone()),
        "acme",
        "run-1",
        Some("overview"),
    );
    assert!(case_has(&allowed_texts, "Accrual run 2025-01-01 to 2025-01-31"));
    let calls = found_rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/accrual-schedules"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let section_rec = Rec::new(200, &body);
    let section_texts = render_screen_record(
        accrual_run_section_root,
        http(section_rec.clone()),
        "acme",
        "run-1",
        Some("history"),
    );
    assert!(case_has(&section_texts, "Accrual run not found"));
    assert!(!case_has(&section_texts, "100.04 THB"));
    assert!(section_rec.calls().is_empty());
    let wrong_texts = render_screen_record(
        accrual_run_section_root,
        http(Rec::new(200, &body)),
        "acme",
        "run-404",
        Some("overview"),
    );
    assert!(case_has(&wrong_texts, "Accrual run not found"));
    assert!(case_has(
        &wrong_texts,
        "It may belong to another workspace, or it may no longer exist."
    ));
    assert!(!case_has(&wrong_texts, "100.04 THB"));
    assert!(!case_has(&wrong_texts, "journal-1"));
    let mut duplicate_root: serde_json::Value =
        serde_json::from_str(&body).expect("accrual body");
    let duplicate_run = duplicate_root["data"]["runs"][0].clone();
    duplicate_root["data"]["runs"]
        .as_array_mut()
        .expect("runs")
        .push(duplicate_run);
    let duplicate_texts = render_screen_record(
        accrual_run_section_root,
        http(Rec::new(200, &duplicate_root.to_string())),
        "acme",
        "run-1",
        Some("overview"),
    );
    assert!(case_has(
        &duplicate_texts,
        "Accrual run data is inconsistent and could not be shown."
    ));
    assert!(!case_has(&duplicate_texts, "100.04 THB"));
    assert!(!case_has(&duplicate_texts, "journal-1"));
    let denied_texts = render_screen_record(
        accrual_run_section_root,
        http(Rec::new(200, &accrual_workspace_body(false))),
        "acme",
        "run-1",
        Some("overview"),
    );
    assert!(case_has(
        &denied_texts,
        "Your role cannot view this accrual run."
    ));
    assert!(!case_has(&denied_texts, "100.04 THB"));
    assert!(!case_has(&denied_texts, "journal-1"));
    assert!(!case_has(&denied_texts, "Accrual run not found"));
    let forbidden_texts = render_screen_record(
        accrual_run_section_root,
        http(Rec::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No accrual run access for this holding."}}"#,
        )),
        "acme",
        "run-1",
        Some("overview"),
    );
    assert!(case_has(
        &forbidden_texts,
        "Your role cannot view this accrual run."
    ));
    assert!(!case_has(&forbidden_texts, "100.04 THB"));
    assert!(!case_has(&forbidden_texts, "journal-1"));
    assert!(!case_has(&forbidden_texts, "Accrual run not found"));
    let tenant_rec = Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    );
    let tenant_texts = render_screen_record(
        accrual_run_section_root,
        tenant_port(tenant_rec.clone(), "northstar"),
        "northstar",
        "run-1",
        Some("overview"),
    );
    assert!(case_has(&tenant_texts, "That record was not found."));
    assert!(!case_has(&tenant_texts, "100.04 THB"));
    assert!(!case_has(&tenant_texts, "journal-1"));
    let calls = tenant_rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/finance/accrual-schedules"
    );
}

#[test]
fn accrual_schedule_record_section_identity_section_and_fallbacks() {
    assert_ne!(
        ctx_scope("acme", 111, "sched-1"),
        ctx_scope("acme", 111, "sched-2")
    );
    assert_ne!(
        ctx_scope("acme", 111, "sched-1"),
        ctx_scope("northstar", 111, "sched-1")
    );
    let body = accrual_workspace_body(true);
    for section in [None, Some("overview")] {
        let texts = render_screen_record(
            accrual_schedule_section_root,
            http(Rec::new(200, &body)),
            "acme",
            "sched-1",
            section,
        );
        assert!(case_has(&texts, "Monthly rent accrual"));
        assert!(case_has(&texts, "1,200.50 THB"));
        assert!(case_has(&texts, "2025-01-01 to 2025-12-01"));
        assert!(case_has(&texts, "Rent expense"));
        assert!(case_has(&texts, "Accrued liabilities"));
        assert!(case_has(&texts, "Accrual run 2025-01-01 to 2025-01-31"));
        assert!(!case_has(&texts, "Accrual schedule not found"));
    }
    let found_rec = Rec::new(200, &body);
    let allowed_texts = render_screen_record(
        accrual_schedule_section_root,
        http(found_rec.clone()),
        "acme",
        "sched-1",
        Some("overview"),
    );
    assert!(case_has(&allowed_texts, "Monthly rent accrual"));
    let calls = found_rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/accrual-schedules"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let section_rec = Rec::new(200, &body);
    let section_texts = render_screen_record(
        accrual_schedule_section_root,
        http(section_rec.clone()),
        "acme",
        "sched-1",
        Some("history"),
    );
    assert!(case_has(&section_texts, "Accrual schedule not found"));
    assert!(!case_has(&section_texts, "Monthly rent accrual"));
    assert!(!case_has(&section_texts, "1,200.50 THB"));
    assert!(section_rec.calls().is_empty());
    let wrong_texts = render_screen_record(
        accrual_schedule_section_root,
        http(Rec::new(200, &body)),
        "acme",
        "sched-404",
        Some("overview"),
    );
    assert!(case_has(&wrong_texts, "Accrual schedule not found"));
    assert!(case_has(
        &wrong_texts,
        "It may belong to another workspace, or it may no longer exist."
    ));
    assert!(!case_has(&wrong_texts, "Monthly rent accrual"));
    assert!(!case_has(&wrong_texts, "1,200.50 THB"));
    let forbidden_texts = render_screen_record(
        accrual_schedule_section_root,
        http(Rec::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No accrual access for this holding."}}"#,
        )),
        "acme",
        "sched-1",
        Some("overview"),
    );
    assert!(case_has(&forbidden_texts, "No accrual access for this holding."));
    assert!(!case_has(&forbidden_texts, "Monthly rent accrual"));
    assert!(!case_has(&forbidden_texts, "1,200.50 THB"));
    assert!(!case_has(&forbidden_texts, "Accrual schedule not found"));
    let tenant_rec = Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    );
    let tenant_texts = render_screen_record(
        accrual_schedule_section_root,
        tenant_port(tenant_rec.clone(), "northstar"),
        "northstar",
        "sched-1",
        Some("overview"),
    );
    assert!(case_has(&tenant_texts, "That record was not found."));
    assert!(!case_has(&tenant_texts, "Monthly rent accrual"));
    assert!(!case_has(&tenant_texts, "1,200.50 THB"));
    let calls = tenant_rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/finance/accrual-schedules"
    );
}

#[test]
fn business_bill_record_identity_and_tenant_navigation() {
    assert_ne!(
        ctx_scope("acme", 111, "bill-1"),
        ctx_scope("acme", 111, "bill-2")
    );
    assert_ne!(
        ctx_scope("acme", 111, "bill-1"),
        ctx_scope("northstar", 111, "bill-1")
    );
    let tenant_rec = Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    );
    let tenant_texts = render_screen_record(
        bill_record_screen_root,
        tenant_port(tenant_rec.clone(), "northstar"),
        "northstar",
        "bill-1",
        None,
    );
    assert!(case_has(&tenant_texts, "That record was not found."));
    assert!(!case_has(&tenant_texts, "INV-1 | draft"));
    assert!(!case_has(&tenant_texts, "Evidence bhash"));
    assert!(!case_has(&tenant_texts, "Contract contract-1"));
    let calls = tenant_rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/finance/business-contracts"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

fn payment_section_root(props: ScreenRecordProps) -> Element {
    PaymentRecordSection(props.port.0, props.holding_slug, props.id, props.section)
}

fn report_row_root(props: ScreenRecordProps) -> Element {
    FinanceReportRowRecord(props.port.0, props.holding_slug, props.id)
}

#[test]
fn payment_record_section_full_page_identity_section_and_http_fallbacks() {
    assert_ne!(
        ctx_scope("acme", 111, "pay1"),
        ctx_scope("acme", 111, "pay2")
    );
    assert_ne!(
        ctx_scope("acme", 111, "pay1"),
        ctx_scope("northstar", 111, "pay1")
    );
    let body = payment_detail_json("pay1", "draft", 1);
    let found_rec = Rec::new(200, &body);
    for section in [None, Some("overview")] {
        let texts = render_screen_record(
            payment_section_root,
            http(Rec::new(200, &body)),
            "acme",
            "pay1",
            section,
        );
        assert!(case_has(&texts, "PAY-1"));
        assert!(case_has(&texts, "Acme"));
        assert!(case_has(&texts, "250.00 THB"));
        assert!(case_has(&texts, "bank-1"));
        assert!(case_has(&texts, "INV-1"));
        assert!(!case_has(&texts, "Payment not found"));
    }
    let allowed_texts = render_screen_record(
        payment_section_root,
        http(found_rec.clone()),
        "acme",
        "pay1",
        Some("overview"),
    );
    assert!(case_has(&allowed_texts, "PAY-1"));
    let calls = found_rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/payments/pay1/workspace"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let section_rec = Rec::new(200, &body);
    let section_texts = render_screen_record(
        payment_section_root,
        http(section_rec.clone()),
        "acme",
        "pay1",
        Some("history"),
    );
    assert!(case_has(&section_texts, "Payment not found"));
    assert!(!case_has(&section_texts, "PAY-1"));
    assert!(section_rec.calls().is_empty());
    let mut denied: serde_json::Value = serde_json::from_str(&body).expect("body json");
    denied["context"]["permissions"] = serde_json::json!([]);
    let denied_texts = render_screen_record(
        payment_section_root,
        http(Rec::new(200, &denied.to_string())),
        "acme",
        "pay1",
        Some("overview"),
    );
    assert!(case_has(
        &denied_texts,
        "Your role cannot view this payment."
    ));
    assert!(!case_has(&denied_texts, "PAY-1"));
    assert!(!case_has(&denied_texts, "250.00 THB"));
    assert!(!case_has(&denied_texts, "Payment not found"));
    let mut stale: serde_json::Value = serde_json::from_str(&body).expect("body json");
    stale["data"]["payment"]["company_id"] = serde_json::json!("co-other");
    let stale_texts = render_screen_record(
        payment_section_root,
        http(Rec::new(200, &stale.to_string())),
        "acme",
        "pay1",
        Some("overview"),
    );
    assert!(case_has(&stale_texts, "work context changed"));
    assert!(!case_has(&stale_texts, "PAY-1"));
    let forbidden_texts = render_screen_record(
        payment_section_root,
        http(Rec::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No payment access for this holding."}}"#,
        )),
        "acme",
        "pay1",
        Some("overview"),
    );
    assert!(case_has(
        &forbidden_texts,
        "No payment access for this holding."
    ));
    assert!(!case_has(&forbidden_texts, "PAY-1"));
    assert!(!case_has(&forbidden_texts, "Payment not found"));
    let not_found =
        r#"{"error":{"code":"PAYMENT_NOT_FOUND","message":"Payment not found in this company."}}"#;
    let tenant_rec = Rec::new(404, not_found);
    let tenant_texts = render_screen_record(
        payment_section_root,
        tenant_port(tenant_rec.clone(), "northstar"),
        "northstar",
        "pay1",
        Some("overview"),
    );
    assert!(case_has(&tenant_texts, "Payment not found"));
    assert!(!case_has(&tenant_texts, "PAY-1"));
    let calls = tenant_rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/finance/payments/pay1/workspace"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
}

#[test]
fn finance_report_row_record_full_identity_and_http_fallbacks() {
    assert_ne!(ctx_scope("acme", 111, "1000"), ctx_scope("acme", 111, "1001"));
    assert_ne!(
        ctx_scope("acme", 111, "1000"),
        ctx_scope("northstar", 111, "1000")
    );
    let body = financial_report_body("co1", true);
    let found_rec = Rec::new(200, &body);
    let texts = render_screen_record(
        report_row_root,
        http(Rec::new(200, &body)),
        "acme",
        "1000",
        None,
    );
    assert!(case_has(&texts, "Report row 1000"));
    assert!(case_has(&texts, "Cash and equivalents"));
    assert!(case_has(&texts, "2026-09-01 to 2026-09-30"));
    assert!(!case_has(&texts, "Report row not found"));
    let allowed_texts = render_screen_record(
        report_row_root,
        http(found_rec.clone()),
        "acme",
        "1000",
        None,
    );
    assert!(case_has(&allowed_texts, "Report row 1000"));
    assert!(case_has(&allowed_texts, "100.00"));
    assert!(case_has(&allowed_texts, "25.00"));
    assert!(case_has(&allowed_texts, "75.00"));
    let calls = found_rec.calls();
    assert_eq!(calls[0].0, "GET");
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/finance/statements"
    );
    assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    let trimmed_texts = render_screen_record(
        report_row_root,
        http(Rec::new(200, &body)),
        "acme",
        " 1000 ",
        None,
    );
    assert!(case_has(&trimmed_texts, "Report row 1000"));
    let wrong_texts = render_screen_record(
        report_row_root,
        http(Rec::new(200, &body)),
        "acme",
        "9999",
        None,
    );
    assert!(case_has(&wrong_texts, "Report row not found"));
    assert!(!case_has(&wrong_texts, "Cash and equivalents"));
    let denied_body = financial_report_body("co1", false);
    let denied_texts = render_screen_record(
        report_row_root,
        http(Rec::new(200, &denied_body)),
        "acme",
        "1000",
        None,
    );
    assert!(case_has(
        &denied_texts,
        "Your role cannot view this report row."
    ));
    assert!(!case_has(&denied_texts, "Report row 1000"));
    assert!(!case_has(&denied_texts, "Report row not found"));
    let forbidden_texts = render_screen_record(
        report_row_root,
        http(Rec::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No report access for this holding."}}"#,
        )),
        "acme",
        "1000",
        None,
    );
    assert!(case_has(&forbidden_texts, "No report access for this holding."));
    assert!(!case_has(&forbidden_texts, "Report row 1000"));
    assert!(!case_has(&forbidden_texts, "Report row not found"));
    let stale_body = financial_report_body("co-other", true);
    let stale_texts = render_screen_record(
        report_row_root,
        http(Rec::new(200, &stale_body)),
        "acme",
        "1000",
        None,
    );
    assert!(case_has(&stale_texts, "work context changed"));
    assert!(!case_has(&stale_texts, "Report row 1000"));
    let tenant_rec = Rec::new(
        404,
        r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#,
    );
    let tenant_texts = render_screen_record(
        report_row_root,
        tenant_port(tenant_rec.clone(), "northstar"),
        "northstar",
        "1000",
        None,
    );
    assert!(case_has(&tenant_texts, "That record was not found."));
    assert!(!case_has(&tenant_texts, "Report row 1000"));
    let calls = tenant_rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/northstar/finance/statements"
    );
}

#[test]
fn setup_opening_gates_checks_context_and_starter() {
    let reader = Access {
        read: true,
        write: false,
        approve: false,
        pay: false,
        role: Some("accountant".to_owned()),
    };
    let writer = Access {
        read: true,
        write: true,
        approve: false,
        pay: false,
        role: Some("accountant".to_owned()),
    };
    let write_only = Access {
        read: false,
        write: true,
        approve: false,
        pay: false,
        role: Some("accountant".to_owned()),
    };
    assert_eq!(
        setup_denied_note(&Access::none()).as_deref(),
        Some("Your role cannot view finance setup.")
    );
    assert_eq!(setup_denied_note(&reader), None);
    assert!(!setup_visible(None));
    assert!(!setup_visible(Some(&Access::none())));
    assert!(setup_visible(Some(&reader)));
    assert!(setup_denied_note(&write_only).is_some());
    assert!(!setup_visible(Some(&write_only)));
    assert!(!setup_starter_visible(Some(&[]), &write_only, true));
    let empty = setup_checks(Some(&[]), None, Some(0), None, Some(0), None, Some(0), None);
    assert_eq!(empty.len(), 4);
    assert!(empty.iter().all(|check| !check.complete));
    assert_eq!(empty[0].label, "Chart of accounts");
    assert_eq!(
        setup_ready(&empty),
        ("0/4".to_owned(), "Setup still required".to_owned())
    );
    assert_eq!(setup_context_line(Some(&[])), "Company setup");
    assert_eq!(setup_context_line(None), "Company setup");
    let chart = ChartRef {
        id: "chart-1".to_owned(),
        name: "Main".to_owned(),
        base_currency: "THB".to_owned(),
        status: "active".to_owned(),
    };
    let ready = setup_checks(
        Some(std::slice::from_ref(&chart)),
        None,
        Some(2),
        None,
        Some(1),
        None,
        Some(3),
        None,
    );
    assert!(ready.iter().all(|check| check.complete));
    assert_eq!(ready[0].detail, "Main · THB");
    assert_eq!(
        setup_ready(&ready),
        ("4/4".to_owned(), "Ready to test the workflow".to_owned())
    );
    assert_eq!(setup_context_line(Some(&[chart.clone()])), "Main · THB");
    let failed = setup_checks(
        None,
        Some(&FinanceError::Forbidden("No setup access.".to_owned())),
        None,
        None,
        None,
        None,
        None,
        None,
    );
    assert!(!failed[0].complete);
    assert_eq!(failed[0].detail, "No setup access.");
    assert!(setup_starter_visible(Some(&[]), &writer, true));
    assert!(!setup_starter_visible(Some(&[]), &reader, true));
    assert!(!setup_starter_visible(Some(&[]), &writer, false));
    assert!(!setup_starter_visible(Some(&[chart]), &writer, true));
    assert!(!setup_starter_visible(None, &writer, true));
}

#[test]
fn starter_create_build_notice_and_confirm() {
    let writer = Access {
        read: true,
        write: true,
        approve: false,
        pay: false,
        role: Some("accountant".to_owned()),
    };
    let reader = Access {
        read: true,
        write: false,
        approve: false,
        pay: false,
        role: Some("accountant".to_owned()),
    };
    let draft = build_starter_create(
        &writer,
        "  Company THB ledger  ",
        "2026-01",
        true,
        "Opening the Company books",
    )
    .expect("starter draft");
    assert_eq!(
        draft.input,
        StarterCreateInput {
            name: "Company THB ledger".to_owned(),
            first_month: "2026-01".to_owned(),
            organization_dimensions: true,
            reason: "Opening the Company books".to_owned(),
        }
    );
    assert!(build_starter_create(
        &reader,
        "Company THB ledger",
        "2026-01",
        true,
        "Opening the Company books",
    )
    .is_err());
    assert!(build_starter_create(
        &writer,
        "Company THB ledger",
        "2026-13",
        true,
        "Opening the Company books",
    )
    .is_err());
    assert!(build_starter_create(
        &writer,
        "Company THB ledger",
        "2026-01",
        true,
        "short",
    )
    .is_err());
    let created = CreatedStarter {
        id: "starter-chart-1".to_owned(),
        period_id: "starter-period-1".to_owned(),
        currency: "THB".to_owned(),
        preset: "thai_services_v1".to_owned(),
        version: 1,
        account_count: 23,
        policy_review_required: true,
    };
    assert!(starter_create_notice(&created, &draft).contains("Company THB ledger"));
    let found = vec![ChartRef {
        id: "starter-chart-1".to_owned(),
        name: "Company THB ledger".to_owned(),
        base_currency: "THB".to_owned(),
        status: "active".to_owned(),
    }];
    assert!(confirm_starter_create(&created, &draft, &found).is_ok());
    assert!(confirm_starter_create(&created, &draft, &[]).is_err());
    let mut drifted = found.clone();
    drifted[0].base_currency = "USD".to_owned();
    assert!(confirm_starter_create(&created, &draft, &drifted).is_err());
}

#[test]
fn expense_new_build_input_key_and_fail_closed_dispatch() {
    let build = |kind: &str,
                 date: &str,
                 merchant: &str,
                 purpose: &str,
                 category: &str,
                 currency: &str,
                 amount: &str,
                 tax: &str| {
        build_expense_new(
            kind, "", "", date, merchant, "RCPT-1", purpose, category, currency, amount, tax,
        )
    };
    let draft = build(
        "",
        "2026-01-05",
        " Cafe ",
        "Team lunch",
        " acct-6100 ",
        "thb",
        "250.00",
        "12.50",
    )
    .expect("valid expense draft");
    assert_eq!(draft.request_kind, "expense");
    assert_eq!(draft.payee_party_id, None);
    assert_eq!(draft.merchant, "Cafe");
    assert_eq!(draft.currency, "THB");
    assert_eq!(draft.amount_minor, 25_000);
    assert_eq!(draft.tax_minor, Some(1_250));
    assert_eq!(draft.category_account_id.as_deref(), Some("acct-6100"));
    let input = expense_new_input(&draft);
    assert_eq!(input.request_kind, "expense");
    assert_eq!(input.amount, "250.00");
    assert_eq!(input.tax.as_deref(), Some("12.50"));
    assert_eq!(input.merchant.as_deref(), Some("Cafe"));
    assert_eq!(input.category_account_id.as_deref(), Some("acct-6100"));
    assert_eq!(input.payee_party_id, None);
    assert_eq!(input.expense_date.as_deref(), Some("2026-01-05"));
    let payment = build_expense_new(
        "payment",
        "",
        " party-9 ",
        "2026-01-05",
        "Cafe",
        "RCPT-1",
        "Team lunch",
        "acct-6100",
        "THB",
        "10.00",
        "",
    )
    .expect("valid payment draft");
    assert_eq!(payment.payee_party_id.as_deref(), Some("party-9"));
    assert_eq!(payment.tax_minor, None);
    let rejects: Vec<(String, &str)> = vec![
        (
            build(
                "refund",
                "2026-01-05",
                "Cafe",
                "Team lunch",
                "acct-6100",
                "THB",
                "10.00",
                "",
            )
            .expect_err("bad kind must fail"),
            "Choose expense or payment.",
        ),
        (
            build(
                "expense",
                "2026-13-40",
                "Cafe",
                "Team lunch",
                "acct-6100",
                "THB",
                "10.00",
                "",
            )
            .expect_err("bad date must fail"),
            "Enter the expense date",
        ),
        (
            build(
                "expense",
                "2026-01-05",
                " ",
                "Team lunch",
                "acct-6100",
                "THB",
                "10.00",
                "",
            )
            .expect_err("blank merchant must fail"),
            "Enter the merchant",
        ),
        (
            build(
                "expense",
                "2026-01-05",
                "Cafe",
                "Tea",
                "acct-6100",
                "THB",
                "10.00",
                "",
            )
            .expect_err("short purpose must fail"),
            "at least 5 characters",
        ),
        (
            build(
                "expense",
                "2026-01-05",
                "Cafe",
                "Team lunch",
                "",
                "THB",
                "10.00",
                "",
            )
            .expect_err("blank category must fail"),
            "Choose the expense category",
        ),
        (
            build(
                "expense",
                "2026-01-05",
                "Cafe",
                "Team lunch",
                "acct-6100",
                "TH",
                "10.00",
                "",
            )
            .expect_err("bad currency must fail"),
            "three-letter currency",
        ),
        (
            build(
                "expense",
                "2026-01-05",
                "Cafe",
                "Team lunch",
                "acct-6100",
                "THB",
                "0.00",
                "",
            )
            .expect_err("zero amount must fail"),
            "amount above zero",
        ),
        (
            build(
                "expense",
                "2026-01-05",
                "Cafe",
                "Team lunch",
                "acct-6100",
                "THB",
                "10.00",
                "1.234",
            )
            .expect_err("bad tax must fail"),
            "recoverable tax",
        ),
    ];
    for (err, needle) in rejects {
        assert!(err.contains(needle), "{err}");
    }
    assert!(expense_new_key("0123456789abcdef0123456789abcdef").is_some());
    assert_eq!(expense_new_key("short"), None);
    assert_eq!(expense_new_key("gggggggggggggggggggggggggggggggg"), None);
    let fake = ExpenseGateFake::new(Ok(expense_write_access(true)));
    let key = expense_new_key("0123456789abcdef0123456789abcdef").expect("expense key");
    let created = run(create_expense_new(&fake, &draft, &key)).expect("created expense");
    assert_eq!(created.id, "expense-1");
    assert_eq!(created.status, "draft");
    assert_eq!(fake.seen_calls(), vec!["create_expense"]);
    let blocked = ExpenseGateFake::new(Ok(expense_write_access(true)));
    let invalid = ExpenseNewDraft {
        request_kind: "expense".to_owned(),
        person_id: None,
        payee_party_id: None,
        expense_date: "2026-01-05".to_owned(),
        merchant: "Cafe".to_owned(),
        receipt_reference: "RCPT-1".to_owned(),
        business_purpose: "Team lunch".to_owned(),
        category_account_id: Some("acct-6100".to_owned()),
        currency: "THB".to_owned(),
        amount_minor: 0,
        tax_minor: None,
    };
    let err = run(create_expense_new(&blocked, &invalid, &key)).expect_err("invalid must fail");
    assert!(
        matches!(&err, FinanceError::Invalid(message) if message.contains("amount greater than zero")),
        "{err:?}"
    );
    assert!(blocked.seen_calls().is_empty());
}

struct AccessFake {
    result: Result<Access, FinanceError>,
    calls: Arc<Mutex<Vec<&'static str>>>,
}

impl AccessFake {
    fn new(result: Result<Access, FinanceError>) -> Self {
        Self {
            result,
            calls: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn seen(&self) -> Vec<&'static str> {
        self.calls.lock().expect("calls lock").clone()
    }
}

impl FinancePort for AccessFake {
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

    fn access<'a>(&'a self) -> Fut<'a, Access> {
        self.calls.lock().expect("calls lock").push("access");
        let result = self.result.clone();
        Box::pin(async move { result })
    }
}

#[derive(Clone, PartialEq, Props)]
struct SlugProps {
    port: CasePort,
    holding_slug: String,
    kind: String,
}

fn slug_root(props: SlugProps) -> Element {
    match props.kind.as_str() {
        "setup" => Setup(props.port.0, props.holding_slug),
        "sales" => Sales(props.port.0, props.holding_slug),
        _ => Hotels(props.port.0, props.holding_slug),
    }
}

fn render_slug(port: Arc<dyn FinancePort>, kind: &str) -> Vec<String> {
    let mut dom = VirtualDom::new_with_props(
        slug_root,
        SlugProps {
            port: CasePort(port),
            holding_slug: "acme".to_owned(),
            kind: kind.to_owned(),
        },
    );
    let mut texts = Vec::new();
    collect_case_texts(&mut texts, &dom.rebuild_to_vec());
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect_case_texts(&mut texts, &mutations);
        if done {
            break;
        }
    }
    texts
}

fn hotel_fixture(id: &str, name: &str, date: &str) -> HotelFinanceHotel {
    HotelFinanceHotel {
        id: id.to_owned(),
        name: name.to_owned(),
        business_date: date.to_owned(),
        currency: "THB".to_owned(),
        receivable: Some(15_000),
        advance: None,
        deposit: Some(0),
        ledger_receivable: 10_000,
        ledger_advance: 10_000,
        ledger_deposit: 0,
        online_refund_payable: 2_500,
        online_unallocated: 0,
        ledger_refund_payable: 0,
        ledger_unallocated: 2_500,
    }
}

fn read_access(write: bool, approve: bool) -> Access {
    Access {
        read: true,
        write,
        approve,
        pay: false,
        role: Some("accountant".to_owned()),
    }
}

#[test]
fn exit_next_map_hotels_home_allow_deny_failure_and_overview() {
    let hotel = hotel_fixture("hotel-1", "Harbor Inn", "2026-01-16");
    let rows = hotel_rows(&hotel);
    assert_eq!(rows.len(), 5);
    assert_eq!(rows[0].label, "Receivables");
    assert_eq!(rows[0].difference_minor, 5_000);
    assert_eq!(rows[1].pms_minor, 0);
    assert_eq!(rows[1].difference_minor, -10_000);
    assert_eq!(rows[3].label, "Refunds payable");
    assert!(!hotel_dates_differ(&[hotel.clone()]));
    assert!(!hotel_dates_differ(&[]));
    assert!(hotel_dates_differ(&[
        hotel.clone(),
        hotel_fixture("hotel-2", "Garden Hotel", "2026-01-17"),
    ]));
    assert_eq!(hotel_denied_note(&Access::none()).as_deref(), Some("Your role cannot view hotel source reconciliation."));
    assert_eq!(hotel_denied_note(&read_access(false, false)), None);
    let allowed_fake = AccessFake::new(Ok(read_access(false, false)));
    let allowed = render_slug(Arc::new(AccessFake {
        result: allowed_fake.result.clone(),
        calls: allowed_fake.calls.clone(),
    }), "hotels");
    assert!(case_has(&allowed, HOTEL_OVERVIEW_UNAVAILABLE));
    assert!(case_has(&allowed, "Hotel source reconciliation"));
    assert!(case_has(&allowed, "No accessible hotels."));
    assert!(case_has(&allowed, "No bank transfer records."));
    assert!(!case_has(&allowed, "Your role cannot view hotel source reconciliation."));
    assert_eq!(allowed_fake.seen(), vec!["access"]);
    let denied_fake = AccessFake::new(Ok(Access::none()));
    let denied = render_slug(Arc::new(AccessFake {
        result: denied_fake.result.clone(),
        calls: denied_fake.calls.clone(),
    }), "hotels");
    assert!(case_has(&denied, "Your role cannot view hotel source reconciliation."));
    assert!(!case_has(&denied, HOTEL_OVERVIEW_UNAVAILABLE));
    assert!(!case_has(&denied, "No accessible hotels."));
    assert_eq!(denied_fake.seen(), vec!["access"]);
    let failed_fake = AccessFake::new(Err(FinanceError::Unavailable("hotel access down".to_owned())));
    let failed = render_slug(Arc::new(AccessFake {
        result: failed_fake.result.clone(),
        calls: failed_fake.calls.clone(),
    }), "hotels");
    assert!(case_has(&failed, "hotel access down"));
    assert!(!case_has(&failed, HOTEL_OVERVIEW_UNAVAILABLE));
    assert!(!case_has(&failed, "Your role cannot view hotel source reconciliation."));
    assert_eq!(failed_fake.seen(), vec!["access"]);
}

#[derive(Clone, PartialEq, Props)]
struct OvProps {
    overview: HotelFinanceOverview,
    access: Access,
    user: Option<String>,
}

fn ov_root(props: OvProps) -> Element {
    HotelOverviewBody(&props.overview, &props.access, props.user.as_deref())
}

fn render_ov(overview: HotelFinanceOverview, access: Access, user: Option<&str>) -> Vec<String> {
    let mut dom = VirtualDom::new_with_props(
        ov_root,
        OvProps {
            overview,
            access,
            user: user.map(str::to_owned),
        },
    );
    let mut texts = Vec::new();
    collect_case_texts(&mut texts, &dom.rebuild_to_vec());
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect_case_texts(&mut texts, &mutations);
        if done {
            break;
        }
    }
    texts
}

fn hotel_overview() -> HotelFinanceOverview {
    HotelFinanceOverview {
        hotels: vec![
            hotel_fixture("hotel-1", "Harbor Inn", "2026-01-16"),
            hotel_fixture("hotel-2", "Garden Hotel", "2026-01-17"),
        ],
        reviews: vec![HotelTransferReview {
            id: "review-1".to_owned(),
            reference: "TR-1".to_owned(),
            state: "pending".to_owned(),
            amount_minor: 5_000,
            currency: "THB".to_owned(),
            guest_account_id: "guest-1".to_owned(),
            recorded_by: "cashier-1".to_owned(),
            finance_payment_id: None,
            bank_transaction_id: None,
        }],
        exceptions: vec![HotelFinanceException {
            id: "exc-1".to_owned(),
            guest_account_id: "guest-1".to_owned(),
            description: "Missing journal".to_owned(),
            kind: "receivable".to_owned(),
        }],
        documents: vec![HotelFinanceDocument {
            id: "1234567890abcdef".to_owned(),
            guest_account_id: "guest-1".to_owned(),
            kind: "folio".to_owned(),
            finance_id: None,
            finance_kind: String::new(),
            journal_id: None,
        }],
    }
}

#[test]
fn exit_next_map_hotel_overview_body_lines_and_verify_gate() {
    let approver = read_access(false, true);
    let allowed = render_ov(hotel_overview(), approver.clone(), Some("approver-1"));
    assert!(case_has(&allowed, "Business dates differ across hotels. Each row is as of its hotel's business date."));
    assert!(case_has(&allowed, "Harbor Inn · Receivables — PMS 150.00 THB · Posted GL 100.00 THB · Difference 50.00 THB"));
    assert!(case_has(&allowed, "TR-1 · pending · guest-1 · 50.00 THB"));
    assert!(!case_has(&allowed, "A different person must verify this transfer."));
    assert!(case_has(&allowed, "Missing journal · receivable · guest-1"));
    assert!(case_has(&allowed, "folio · 90abcdef · guest-1"));
    let same_user = render_ov(hotel_overview(), approver.clone(), Some("cashier-1"));
    assert!(case_has(&same_user, "TR-1 · pending · guest-1 · 50.00 THB — A different person must verify this transfer."));
    let no_approve = render_ov(hotel_overview(), read_access(false, false), Some("approver-1"));
    assert!(case_has(&no_approve, "The selected assignment requires finance.approve."));
    let denied = render_ov(hotel_overview(), Access::none(), Some("approver-1"));
    assert!(case_has(&denied, "Your role cannot view hotel source reconciliation."));
    assert!(!case_has(&denied, "Harbor Inn"));
    assert!(!case_has(&denied, "TR-1"));
}

#[test]
fn exit_next_map_hospitality_settings_allow_deny_failure() {
    assert_eq!(hospitality_settings_denied_note(&Access::none()).as_deref(), Some("Your role cannot view hotel accounting settings."));
    assert_eq!(hospitality_settings_denied_note(&read_access(false, false)), None);
    assert_eq!(hospitality_settings_write_note(&read_access(false, false)).as_deref(), Some("Preparing hotel posting accounts needs the finance.write permission."));
    assert_eq!(hospitality_settings_write_note(&read_access(true, false)).as_deref(), Some("A different reviewer with the finance.approve permission approves the prepared settings."));
    assert_eq!(hospitality_settings_write_note(&read_access(true, true)), None);
    let denied_fake = AccessFake::new(Ok(Access::none()));
    let denied = render_slug(Arc::new(AccessFake {
        result: denied_fake.result.clone(),
        calls: denied_fake.calls.clone(),
    }), "setup");
    assert!(case_has(&denied, "Hotel accounting settings"));
    assert!(case_has(&denied, "Your role cannot view hotel accounting settings."));
    assert!(!case_has(&denied, HOSPITALITY_SETTINGS_UNAVAILABLE));
    assert!(!case_has(&denied, "Preparing hotel posting accounts needs the finance.write permission."));
    assert!(denied_fake.seen().contains(&"access"));
    let reader_fake = AccessFake::new(Ok(read_access(false, false)));
    let reader = render_slug(Arc::new(AccessFake {
        result: reader_fake.result.clone(),
        calls: reader_fake.calls.clone(),
    }), "setup");
    assert!(case_has(&reader, HOSPITALITY_SETTINGS_UNAVAILABLE));
    assert!(case_has(&reader, "Preparing hotel posting accounts needs the finance.write permission."));
    assert!(!case_has(&reader, "Your role cannot view hotel accounting settings."));
    let writer_fake = AccessFake::new(Ok(read_access(true, false)));
    let writer = render_slug(Arc::new(AccessFake {
        result: writer_fake.result.clone(),
        calls: writer_fake.calls.clone(),
    }), "setup");
    assert!(case_has(&writer, HOSPITALITY_SETTINGS_UNAVAILABLE));
    assert!(case_has(&writer, "A different reviewer with the finance.approve permission approves the prepared settings."));
    let failed_fake = AccessFake::new(Err(FinanceError::Unavailable("access down".to_owned())));
    let failed = render_slug(Arc::new(AccessFake {
        result: failed_fake.result.clone(),
        calls: failed_fake.calls.clone(),
    }), "setup");
    assert!(case_has(&failed, "access down"));
    assert!(!case_has(&failed, HOSPITALITY_SETTINGS_UNAVAILABLE));
    assert!(!case_has(&failed, "Your role cannot view hotel accounting settings."));
}

struct SalesFake {
    list: Result<SalesInvoiceListData, FinanceError>,
    defaults: Result<SalesDefaultsWorkspaceData, FinanceError>,
    calls: Arc<Mutex<Vec<&'static str>>>,
}

impl SalesFake {
    fn seen(&self) -> Vec<&'static str> {
        self.calls.lock().expect("calls lock").clone()
    }
}

impl FinancePort for SalesFake {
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

    fn get_sales_invoice_list<'a>(
        &'a self,
        _filters: &'a SalesListFilters,
    ) -> Fut<'a, SalesInvoiceListData> {
        self.calls.lock().expect("calls lock").push("sales_list");
        let list = self.list.clone();
        Box::pin(async move { list })
    }

    fn get_sales_defaults_workspace<'a>(
        &'a self,
    ) -> Fut<'a, SalesDefaultsWorkspaceData> {
        self.calls.lock().expect("calls lock").push("sales_defaults");
        let defaults = self.defaults.clone();
        Box::pin(async move { defaults })
    }
}

fn sales_list(permission: Option<&str>) -> SalesInvoiceListData {
    SalesInvoiceListData {
        items: vec![SalesInvoiceRow {
            id: "inv-9".to_owned(),
            number: "INV-9".to_owned(),
            party_id: "party-1".to_owned(),
            party_name: "Acme".to_owned(),
            invoice_date: "2026-01-05".to_owned(),
            due_date: "2026-02-04".to_owned(),
            currency: "THB".to_owned(),
            subtotal_minor: 10_000,
            tax_minor: 701,
            total_minor: 10_701,
            outstanding_minor: 10_701,
            status: "posted".to_owned(),
            version: 1,
        }],
        summary: vec![SalesMoneyRow {
            currency: "THB".to_owned(),
            awaiting_minor: Some(10_701),
            overdue_minor: Some(0),
            received_minor: None,
        }],
        received: vec![SalesMoneyRow {
            currency: "THB".to_owned(),
            awaiting_minor: None,
            overdue_minor: None,
            received_minor: Some(5_000),
        }],
        next_cursor: None,
        previous_cursor: None,
        has_more: false,
        permission_required: permission.map(str::to_owned),
        access: read_access(false, false),
    }
}

fn sales_defaults() -> SalesDefaultsWorkspaceData {
    SalesDefaultsWorkspaceData {
        editions: Vec::new(),
        charts: Vec::new(),
        accounts: Vec::new(),
        parties: Vec::new(),
        usable_defaults: Vec::new(),
        issues: Vec::new(),
        access: read_access(false, false),
        viewer_id: None,
    }
}

fn sales_fake(list: Result<SalesInvoiceListData, FinanceError>) -> Arc<SalesFake> {
    Arc::new(SalesFake {
        list,
        defaults: Ok(sales_defaults()),
        calls: Arc::new(Mutex::new(Vec::new())),
    })
}

#[test]
fn exit_next_map_sales_list_allow_permission_gate_and_failure() {
    let allowed_list = sales_list(None);
    assert_eq!(sales_permission_note(&allowed_list), None);
    assert_eq!(held_sales_line(&allowed_list), "1 invoices on this page");
    assert_eq!(sales_invoice_row_line(&allowed_list.items[0]), "INV-9 | Acme | 2026-01-05 | posted | total 107.01 THB | outstanding 107.01 THB");
    assert_eq!(sales_permission_note(&sales_list(Some("commerce.read"))).as_deref(), Some("A Commerce read assignment is required to view quotations and sales orders."));
    let allowed_fake = sales_fake(Ok(sales_list(None)));
    let allowed = render_slug(allowed_fake.clone(), "sales");
    assert!(case_has(&allowed, "1 invoices on this page"));
    assert!(case_has(&allowed, "INV-9 | Acme | 2026-01-05 | posted | total 107.01 THB | outstanding 107.01 THB"));
    assert!(case_has(&allowed, "THB awaiting 107.01 THB · overdue 0.00 THB"));
    assert!(case_has(&allowed, "THB received 50.00 THB"));
    assert!(!case_has(&allowed, "A Commerce read assignment is required"));
    assert!(allowed_fake.seen().contains(&"sales_list"));
    assert!(allowed_fake.seen().contains(&"sales_defaults"));
    let gated_fake = sales_fake(Ok(sales_list(Some("commerce.read"))));
    let gated = render_slug(gated_fake.clone(), "sales");
    assert!(case_has(&gated, "A Commerce read assignment is required to view quotations and sales orders."));
    assert!(!case_has(&gated, "INV-9 | Acme"));
    assert!(!case_has(&gated, "THB awaiting 107.01 THB"));
    assert!(gated_fake.seen().contains(&"sales_list"));
    let failed_fake = sales_fake(Err(FinanceError::Unavailable("sales list down".to_owned())));
    let failed = render_slug(failed_fake.clone(), "sales");
    assert!(case_has(&failed, "sales list down"));
    assert!(!case_has(&failed, "INV-9 | Acme"));
    assert!(!case_has(&failed, "invoices on this page"));
    assert!(failed_fake.seen().contains(&"sales_list"));
}

#[test]
fn exit_next_map_business_bill_record_denied_and_failure() {
    assert_eq!(business_bill_denied_note(&Access::none()).as_deref(), Some("Your role cannot view this business bill."));
    assert_eq!(business_bill_denied_note(&read_access(false, false)), None);
    let denied_body = r#"{"data":{"contracts":[],"bills":[{"id":"bill-1","contract_id":"contract-1","root_id":"contract-1","contract_version":2,"billing_key":"2026-09","service_from":"2026-09-16","service_to":"2026-09-30","invoice_id":"inv-1","invoice_number":"INV-1","invoice_status":"draft","current_invoice_version":1,"source_hash":"bhash","is_current":1,"result_json":"{\"subtotal\":\"100.01\",\"tax\":\"7.00\",\"total\":\"107.01\"}","input_json":"{\"month\":\"2026-09\",\"invoiceDate\":\"2026-09-16\",\"dueDate\":\"2026-09-30\",\"usageUnits\":0,\"usageEvidence\":\"\"}","version":1,"created_by":"user-1"}],"recognitions":[],"accounts":[],"parties":[],"charts":[],"periods":[],"corrections":[]},"context":{"permissions":[],"userId":"user-9"}}"#;
    let rec = Rec::new(200, denied_body);
    let ws = run(http(rec.clone()).get_business_contract_workspace()).expect("contract workspace");
    assert_eq!(ws.bills.len(), 1);
    assert!(!ws.access.read);
    let denied_texts = render_bill(http(Rec::new(200, denied_body)), "bill-1");
    assert!(case_has(&denied_texts, "Your role cannot view this business bill."));
    assert!(!case_has(&denied_texts, "Evidence bhash"));
    assert!(!case_has(&denied_texts, "INV-1 | draft"));
    assert!(!case_has(&denied_texts, "Contract contract-1"));
    let calls = rec.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].1, "http://127.0.0.1:4100/api/v1/holdings/acme/finance/business-contracts");
    let failed_texts = render_bill(http(Rec::down("connection refused")), "bill-1");
    assert!(case_has(&failed_texts, "connection refused"));
    assert!(!case_has(&failed_texts, "Your role cannot view this business bill."));
    assert!(!case_has(&failed_texts, "Evidence bhash"));
}

#[derive(Clone)]
struct PostSeq {
    log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>)>>>,
    replies: Arc<Mutex<std::collections::VecDeque<Result<(u16, String), String>>>>,
}

impl PostSeq {
    fn new(replies: Vec<Result<(u16, String), String>>) -> Self {
        Self {
            log: Arc::new(Mutex::new(Vec::new())),
            replies: Arc::new(Mutex::new(replies.into_iter().collect())),
        }
    }

    fn calls(&self) -> Vec<(String, String, Vec<(String, String)>)> {
        self.log.lock().expect("log lock").clone()
    }
}

impl Transport for PostSeq {
    fn get(&self, _url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
        Err("get is not used by expense create".to_owned())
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
        match self.replies.lock().expect("reply lock").pop_front() {
            Some(Ok((status, body))) => Ok(TransportResponse { status, body }),
            Some(Err(message)) => Err(message),
            None => Err("no queued reply".to_owned()),
        }
    }

    fn patch(
        &self,
        _url: &str,
        _headers: &[(String, String)],
        _body: &str,
    ) -> Result<TransportResponse, String> {
        Err("patch is not used by expense create".to_owned())
    }
}

#[test]
fn exit_next_map_expense_create_retry_after_failure_replays_same_key() {
    let draft = build_expense_new(
        "expense",
        "",
        "",
        "2026-01-05",
        "Cafe",
        "RCPT-1",
        "Team lunch",
        "acct-6100",
        "THB",
        "250.00",
        "12.50",
    )
    .expect("valid expense draft");
    let before = draft.clone();
    let key = expense_new_key("0123456789abcdef0123456789abcdef").expect("expense key");
    let created_body = serde_json::json!({
        "data": {"id": format!("expense-{key}"), "status": "draft", "stage": "draft", "version": 1},
        "context": {}
    })
    .to_string();
    let seq = PostSeq::new(vec![
        Err("connection refused".to_owned()),
        Ok((201, created_body)),
    ]);
    let port = HttpFinancePort::new(
        "http://127.0.0.1:4100",
        "acme",
        vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
        seq.clone(),
    )
    .with_context(ctx())
    .with_context_user("u-1");
    let err = run(create_expense_new(&port, &draft, &key)).expect_err("first send must fail");
    assert!(
        matches!(&err, FinanceError::Unavailable(message) if message.contains("outcome unknown") && message.contains("same idempotency key")),
        "{err:?}"
    );
    assert_eq!(draft, before);
    assert_eq!(
        expense_new_input(&draft).category_account_id.as_deref(),
        Some("acct-6100")
    );
    let created = run(create_expense_new(&port, &draft, &key)).expect("retry creates the draft");
    assert_eq!(created.id, format!("expense-{key}"));
    assert_eq!(created.status, "draft");
    assert_eq!(created.version, 1);
    let calls = seq.calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
    assert_eq!(
        calls[0].1,
        "http://127.0.0.1:4100/api/v1/holdings/acme/expenses"
    );
    assert_eq!(header(&calls[0].2, "idempotency-key"), Some(key.as_str()));
    let sent = sent_json(&calls[0]);
    assert_eq!(sent["categoryAccountId"], "acct-6100");
    assert_eq!(sent["amount"], "250.00");
    assert_eq!(sent["tax"], "12.50");
    assert_eq!(sent_json(&calls[1]), sent);
}

fn pms_booking(state: &str, needs_receipt: bool) -> PmsBookingRefund {
    PmsBookingRefund {
        id: "req-1234abcd".to_owned(),
        payment_id: "pay-1".to_owned(),
        property_id: "prop-1".to_owned(),
        amount_minor: 25000,
        status: "refund_review".to_owned(),
        refund_state: state.to_owned(),
        last_error: Some("Provider timeout".to_owned()),
        reason: "Guest cancelled".to_owned(),
        created_at: 1700000000,
        needs_receipt_recovery: needs_receipt,
    }
}

fn pms_access(read: bool, approve: bool, finance_approve: bool) -> PmsRefundAccess {
    PmsRefundAccess {
        read,
        approve,
        finance_approve,
    }
}

#[test]
fn pms_booking_row_and_status_text_mirror_presenter() {
    let row = pms_booking("failed", false);
    let rendered = pms_booking_row(&row);
    assert_eq!(rendered.title, "req-1234");
    assert_eq!(rendered.sub, "failed · Provider timeout");
    assert_eq!(rendered.amount, "250.00 THB");
    assert_eq!(pms_short_id("req-1234abcd"), "req-1234");
    let page = PmsBookingRefundPage {
        items: vec![row],
        access: pms_access(true, false, false),
    };
    assert_eq!(pms_booking_rows(&page).len(), 1);
    assert_eq!(pms_refund_status_text("requires_action"), "Waiting for guest bank details");
    assert_eq!(pms_refund_status_text("processing"), "Waiting for Stripe");
    assert_eq!(pms_refund_status_text("succeeded"), "Confirmed by Stripe");
    assert_eq!(pms_refund_status_text("requested"), "Finance review");
    assert_eq!(pms_refund_status_text("failed"), "Finance review");
}

#[test]
fn pms_booking_gates_mirror_component_permissions() {
    let requested = pms_booking("requested", false);
    assert!(pms_booking_can_approve(&requested, &pms_access(true, true, false)));
    assert!(!pms_booking_can_approve(&requested, &pms_access(true, false, true)));
    assert!(!pms_booking_can_approve(
        &pms_booking("failed", false),
        &pms_access(true, true, false)
    ));
    let failed = pms_booking("failed", false);
    assert_eq!(
        pms_booking_recovery(&failed, &pms_access(true, true, false)),
        Some(PmsBookingRecovery::Retry)
    );
    assert_eq!(pms_booking_recovery(&failed, &pms_access(true, false, true)), None);
    let receipt = pms_booking("requested", true);
    assert_eq!(
        pms_booking_recovery(&receipt, &pms_access(true, false, true)),
        Some(PmsBookingRecovery::RecoverReceipt)
    );
    assert_eq!(pms_booking_recovery(&receipt, &pms_access(true, true, false)), None);
    assert_eq!(
        pms_booking_recovery_action(PmsBookingRecovery::Retry),
        "Approve retry"
    );
    assert_eq!(
        pms_booking_recovery_action(PmsBookingRecovery::RecoverReceipt),
        "Recover original receipt"
    );
}

#[test]
fn pms_booking_recovery_draft_validates_gate_and_reason() {
    let failed = pms_booking("failed", false);
    let draft = build_pms_booking_recovery(&failed, &pms_access(true, true, false), "  Guest chased  ")
        .expect("draft");
    assert_eq!(draft.kind, PmsBookingRecovery::Retry);
    assert_eq!(draft.reason, "Guest chased");
    assert_eq!(draft.amount_minor, 25000);
    assert!(build_pms_booking_recovery(&failed, &pms_access(true, true, false), "no").is_err());
    let denied = build_pms_booking_recovery(&failed, &pms_access(true, false, false), "Guest chased")
        .expect_err("denied");
    assert!(denied.contains("pms.approve"), "{denied}");
    let receipt = pms_booking("requested", true);
    let denied = build_pms_booking_recovery(&receipt, &pms_access(true, true, false), "Receipt posted")
        .expect_err("denied");
    assert!(denied.contains("finance.approve"), "{denied}");
}

#[test]
fn pms_booking_confirm_matches_refreshed_list_per_action() {
    let outcome = PmsBookingRefundOutcome {
        id: "req-1234abcd".to_owned(),
        state: "approved".to_owned(),
    };
    let approved_page = PmsBookingRefundPage {
        items: vec![pms_booking("approved", false)],
        access: pms_access(true, true, false),
    };
    assert!(confirm_pms_booking_refund(&approved_page, &outcome, PmsBookingAction::Approve).is_ok());
    assert!(confirm_pms_booking_refund(&approved_page, &outcome, PmsBookingAction::Retry).is_ok());
    let requested_page = PmsBookingRefundPage {
        items: vec![pms_booking("requested", false)],
        access: pms_access(true, true, false),
    };
    assert!(confirm_pms_booking_refund(&requested_page, &outcome, PmsBookingAction::Approve).is_err());
    let receipt_outcome = PmsBookingRefundOutcome {
        id: "req-1234abcd".to_owned(),
        state: "receipt_recovered".to_owned(),
    };
    let recovered_page = PmsBookingRefundPage {
        items: vec![pms_booking("requested", false)],
        access: pms_access(true, false, true),
    };
    assert!(
        confirm_pms_booking_refund(&recovered_page, &receipt_outcome, PmsBookingAction::RecoverReceipt)
            .is_ok()
    );
    let still_needs = PmsBookingRefundPage {
        items: vec![pms_booking("requested", true)],
        access: pms_access(true, false, true),
    };
    assert!(
        confirm_pms_booking_refund(&still_needs, &receipt_outcome, PmsBookingAction::RecoverReceipt)
            .is_err()
    );
}

fn pms_counter(state: &str) -> PmsCounterRefund {
    PmsCounterRefund {
        id: "pay-9876dcba".to_owned(),
        property_id: "prop-1".to_owned(),
        guest_account_id: "guest-1".to_owned(),
        amount_minor: 30000,
        refund_amount_minor: None,
        refund_state: state.to_owned(),
        last_error: None,
        refund_reason: None,
        payer_email: Some("guest@example.test".to_owned()),
    }
}

#[test]
fn pms_counter_gates_amount_and_recovery_mirror_presenter() {
    let mut row = pms_counter("requested");
    assert_eq!(pms_counter_amount_minor(&row), 30000);
    row.refund_amount_minor = Some(12000);
    assert_eq!(pms_counter_amount_minor(&row), 12000);
    let rendered = pms_counter_row(&row);
    assert_eq!(rendered.title, "pay-9876");
    assert_eq!(rendered.sub, "Late payment review · requested");
    assert_eq!(rendered.amount, "120.00 THB");
    assert!(pms_counter_can_approve(&row, &pms_access(true, true, false)));
    assert!(!pms_counter_can_approve(&row, &pms_access(true, false, false)));
    for state in ["approved", "processing", "requires_action", "failed"] {
        assert!(
            pms_counter_can_recover(&pms_counter(state), &pms_access(true, true, false)),
            "{state}"
        );
    }
    assert!(!pms_counter_can_recover(&pms_counter("succeeded"), &pms_access(true, true, false)));
    assert!(!pms_counter_can_recover(&pms_counter("failed"), &pms_access(true, false, true)));
    let draft = build_pms_counter_recovery(
        &pms_counter("failed"),
        &pms_access(true, true, false),
        "Guest bank details received",
        " guest@example.test ",
    )
    .expect("draft");
    assert_eq!(draft.payer_email.as_deref(), Some("guest@example.test"));
    assert_eq!(draft.amount_minor, 30000);
    let no_email = build_pms_counter_recovery(
        &pms_counter("failed"),
        &pms_access(true, true, false),
        "Guest bank details received",
        "",
    )
    .expect("draft without email");
    assert_eq!(no_email.payer_email, None);
    assert!(build_pms_counter_recovery(
        &pms_counter("failed"),
        &pms_access(true, true, false),
        "Guest bank details received",
        "not an email",
    )
    .is_err());
    assert!(build_pms_counter_recovery(
        &pms_counter("failed"),
        &pms_access(true, true, false),
        "no",
        "",
    )
    .is_err());
    assert!(pms_counter_row(&row).amount.contains("120.00"));
}

#[test]
fn pms_counter_confirm_matches_refreshed_list_per_action() {
    let approved = PmsCounterRefundOutcome {
        id: "pay-9876dcba".to_owned(),
        state: "approved".to_owned(),
    };
    let approved_page = PmsCounterRefundPage {
        items: vec![pms_counter("approved")],
        access: pms_access(true, true, false),
    };
    assert!(confirm_pms_counter_refund(&approved_page, &approved, false).is_ok());
    let requested_page = PmsCounterRefundPage {
        items: vec![pms_counter("requested")],
        access: pms_access(true, true, false),
    };
    assert!(confirm_pms_counter_refund(&requested_page, &approved, false).is_err());
    let recovered = PmsCounterRefundOutcome {
        id: "pay-9876dcba".to_owned(),
        state: "recovery_approved".to_owned(),
    };
    let failed_page = PmsCounterRefundPage {
        items: vec![pms_counter("approved")],
        access: pms_access(true, true, false),
    };
    assert!(confirm_pms_counter_refund(&failed_page, &recovered, true).is_ok());
    assert!(confirm_pms_counter_refund(&failed_page, &approved, true).is_err());
    let missing_page = PmsCounterRefundPage {
        items: Vec::new(),
        access: pms_access(true, true, false),
    };
    assert!(confirm_pms_counter_refund(&missing_page, &recovered, true).is_err());
}

use erpx_finance_product_ui::port::{
    PlanEdition, PlanningAccount, PlanningWorkspace, StatementEditionNotes,
    StatementEditionWorkspace, YearClosingAccount,
};
use erpx_finance_product_ui::screens::{
    ReportRowDraft, build_budget_csv, build_forecast, build_plan_decision,
    build_report_definition, build_statement_decision, build_statement_prepare, can_decide_plan,
    can_decide_statement, confirm_plan_decision, confirm_plan_prepare, confirm_statement_decision,
    confirm_statement_prepare, csv_table, forecast_lines_from_csv, plan_amendment_parents,
    plan_decide_note, plan_edition_rows, plan_prepare_notice, plan_write_note,
    reports_write_section_visible, snapshot_row_amount, statement_decide_note,
};

fn reports_access(read: bool, write: bool, approve: bool) -> Access {
    Access {
        read,
        write,
        approve,
        pay: false,
        role: Some("accountant".to_owned()),
    }
}

fn reports_package(status: &str, prepared_by: &str, version: i64) -> StatementPackage {
    StatementPackage {
        id: "pkg-1".to_owned(),
        start_date: "2026-01-01".to_owned(),
        end_date: "2026-12-31".to_owned(),
        comparative_start_date: "2025-01-01".to_owned(),
        comparative_end_date: "2025-12-31".to_owned(),
        edition: 2,
        previous_package_id: None,
        status: status.to_owned(),
        version,
        prepared_by: prepared_by.to_owned(),
    }
}

fn reports_stmt_workspace(access: Access, user: Option<&str>) -> StatementEditionWorkspace {
    StatementEditionWorkspace {
        packages: vec![
            reports_package("draft", "user-1", 1),
            StatementPackage {
                id: "pkg-0".to_owned(),
                status: "issued".to_owned(),
                edition: 1,
                ..reports_package("issued", "user-1", 2)
            },
        ],
        accounts: vec![
            YearClosingAccount {
                id: "account-1".to_owned(),
                code: "1000".to_owned(),
                name: "Cash".to_owned(),
                category: "asset".to_owned(),
                status: "active".to_owned(),
            },
            YearClosingAccount {
                id: "account-2".to_owned(),
                code: "3200".to_owned(),
                name: "Retained earnings".to_owned(),
                category: "equity".to_owned(),
                status: "active".to_owned(),
            },
        ],
        access,
        current_user_id: user.map(str::to_owned),
    }
}

fn reports_notes() -> StatementEditionNotes {
    StatementEditionNotes {
        basis: "Basis of preparation text".to_owned(),
        policies: "Significant policies text here".to_owned(),
        going_concern: "Going concern text here".to_owned(),
        judgments: "Material judgments text".to_owned(),
        disclosures: "Disclosures and commitments".to_owned(),
    }
}

#[test]
fn statement_decide_gates_mirror_server_rules() {
    let pkg = reports_package("draft", "user-1", 1);
    let reviewer = reports_stmt_workspace(reports_access(true, true, true), Some("user-2"));
    assert!(can_decide_statement(&pkg, &reviewer, "issue"));
    assert!(can_decide_statement(&pkg, &reviewer, "reject"));
    assert!(can_decide_statement(&pkg, &reviewer, "cancel"));
    let preparer = reports_stmt_workspace(reports_access(true, true, true), Some("user-1"));
    assert!(!can_decide_statement(&pkg, &preparer, "issue"));
    assert!(!can_decide_statement(&pkg, &preparer, "reject"));
    assert!(can_decide_statement(&pkg, &preparer, "cancel"));
    assert!(statement_decide_note(&pkg, &preparer, "issue")
        .expect("note")
        .contains("other than the preparer"));
    let outsider = reports_stmt_workspace(reports_access(true, true, false), Some("user-2"));
    assert!(!can_decide_statement(&pkg, &outsider, "issue"));
    assert!(!can_decide_statement(&pkg, &outsider, "cancel"));
    assert!(can_decide_statement(&pkg, &preparer, "cancel"));
    let anonymous = reports_stmt_workspace(reports_access(true, true, true), None);
    assert!(!can_decide_statement(&pkg, &anonymous, "issue"));
    assert!(!can_decide_statement(&pkg, &anonymous, "cancel"));
    let issued = reports_package("issued", "user-1", 2);
    assert!(!can_decide_statement(&issued, &reviewer, "issue"));
    assert!(statement_decide_note(&issued, &reviewer, "issue")
        .expect("note")
        .contains("already issued"));
    let draft = build_statement_decision(
        &pkg,
        &reviewer,
        "issue",
        "Independent review complete",
    )
    .expect("draft");
    assert_eq!(draft.expected_version, 1);
    assert!(build_statement_decision(&pkg, &preparer, "issue", "Independent review complete")
        .is_err());
    assert!(build_statement_decision(&pkg, &reviewer, "issue", "short").is_err());
    assert!(build_statement_decision(&pkg, &reviewer, "bogus", "Independent review complete")
        .is_err());
}

#[test]
fn statement_prepare_builds_only_with_write_and_valid_presentation() {
    let writer = reports_stmt_workspace(reports_access(true, true, false), Some("user-2"));
    let presentation = vec![
        ("account-1".to_owned(), "cash_equivalents".to_owned()),
        ("account-2".to_owned(), String::new()),
    ];
    let draft = build_statement_prepare(
        &writer,
        "chart-1",
        "2026-01-01",
        "2026-12-31",
        "2025-01-01",
        "2025-12-31",
        Some("pkg-0"),
        &presentation,
        &reports_notes(),
        "Prepare the annual statement edition",
    )
    .expect("draft");
    assert_eq!(draft.input.presentation.len(), 1);
    assert_eq!(draft.input.previous_package_id.as_deref(), Some("pkg-0"));
    let reader = reports_stmt_workspace(reports_access(true, false, false), Some("user-2"));
    assert!(build_statement_prepare(
        &reader,
        "chart-1",
        "2026-01-01",
        "2026-12-31",
        "2025-01-01",
        "2025-12-31",
        None,
        &presentation,
        &reports_notes(),
        "Prepare the annual statement edition",
    )
    .expect_err("read only")
    .contains("finance.write"));
    let wrong_line = vec![("account-1".to_owned(), "trade_payables".to_owned())];
    assert!(build_statement_prepare(
        &writer,
        "chart-1",
        "2026-01-01",
        "2026-12-31",
        "2025-01-01",
        "2025-12-31",
        None,
        &wrong_line,
        &reports_notes(),
        "Prepare the annual statement edition",
    )
    .is_err());
    assert!(build_statement_prepare(
        &writer,
        "chart-1",
        "2026-01-01",
        "2026-12-31",
        "2025-01-01",
        "2025-12-31",
        Some("pkg-1"),
        &presentation,
        &reports_notes(),
        "Prepare the annual statement edition",
    )
    .is_err());
    let prepared = erpx_finance_product_ui::port::PreparedStatementEdition {
        id: "pkg-9".to_owned(),
        status: "draft".to_owned(),
        version: 1,
        edition: 3,
        source_fingerprint: "b".repeat(64),
    };
    let mut found = writer.clone();
    found.packages = vec![StatementPackage {
        id: "pkg-9".to_owned(),
        previous_package_id: Some("pkg-0".to_owned()),
        edition: 3,
        ..reports_package("draft", "user-2", 1)
    }];
    assert!(confirm_statement_prepare(&prepared, &draft, &found).is_ok());
    found.packages[0].edition = 4;
    assert!(confirm_statement_prepare(&prepared, &draft, &found).is_err());
    let decided = erpx_finance_product_ui::port::DecidedStatementEdition {
        id: "pkg-1".to_owned(),
        status: "issued".to_owned(),
        version: 2,
        edition: 2,
        sha256: Some("c".repeat(64)),
    };
    let decision = build_statement_decision(
        &reports_package("draft", "user-1", 1),
        &reports_stmt_workspace(reports_access(true, true, true), Some("user-2")),
        "issue",
        "Independent review complete",
    )
    .expect("decision");
    let mut after = reports_stmt_workspace(reports_access(true, true, true), Some("user-2"));
    after.packages[0].status = "issued".to_owned();
    after.packages[0].version = 2;
    assert!(confirm_statement_decision(&decided, &decision, &after).is_ok());
}

fn reports_plan(kind: &str, status: &str, prepared_by: &str) -> PlanEdition {
    PlanEdition {
        id: format!("plan-{kind}"),
        kind: kind.to_owned(),
        name: format!("{kind} plan"),
        parent_id: None,
        edition: 1,
        status: status.to_owned(),
        version: 1,
        content_json: "{}".to_owned(),
        prepared_by: prepared_by.to_owned(),
    }
}

fn reports_plan_workspace(access: Access, user: Option<&str>) -> PlanningWorkspace {
    PlanningWorkspace {
        accounts: vec![
            PlanningAccount {
                id: "account-1".to_owned(),
                code: "4000".to_owned(),
                name: "Sales".to_owned(),
                category: "revenue".to_owned(),
            },
            PlanningAccount {
                id: "account-2".to_owned(),
                code: "1000".to_owned(),
                name: "Cash".to_owned(),
                category: "asset".to_owned(),
            },
        ],
        editions: vec![
            reports_plan("budget", "draft", "user-1"),
            PlanEdition {
                id: "plan-old".to_owned(),
                status: "approved".to_owned(),
                ..reports_plan("budget", "approved", "user-1")
            },
            PlanEdition {
                id: "plan-child".to_owned(),
                parent_id: Some("plan-old".to_owned()),
                status: "rejected".to_owned(),
                ..reports_plan("budget", "rejected", "user-1")
            },
        ],
        snapshots: Vec::new(),
        access,
        current_user_id: user.map(str::to_owned),
    }
}

#[test]
fn planning_gates_parents_and_csv_builders() {
    let writer = reports_plan_workspace(reports_access(true, true, false), Some("user-2"));
    assert!(plan_write_note(&writer, false).expect("note").contains("not enabled"));
    assert!(plan_write_note(&writer, true).is_none());
    let reader = reports_plan_workspace(reports_access(true, false, false), Some("user-2"));
    assert!(plan_write_note(&reader, true)
        .expect("note")
        .contains("finance.write"));
    let parents = plan_amendment_parents(&writer, "budget");
    assert_eq!(parents.len(), 1);
    assert_eq!(parents[0].id, "plan-old");
    let budget = build_budget_csv(
        &writer,
        "chart-1",
        "Budget 2027",
        Some("plan-old"),
        2027,
        "account,month,amount\n4000,2027-01,5000.00",
    )
    .expect("budget");
    assert_eq!(budget.expected_version, Some(1));
    assert!(build_budget_csv(&writer, "chart-1", "Budget", Some("plan-budget"), 2027, "x").is_err());
    let lines = forecast_lines_from_csv(
        &writer.accounts,
        "account,amount,growth_bps\n4000,10000.00,50",
    )
    .expect("lines");
    assert_eq!(lines[0].account_id, "account-1");
    assert_eq!(lines[0].good_bps, 1000);
    assert_eq!(lines[0].monthly_growth_bps, 50);
    assert!(forecast_lines_from_csv(&writer.accounts, "account,amount\n9999,1.00").is_err());
    assert!(forecast_lines_from_csv(&writer.accounts, "amount\n1.00").is_err());
    assert!(csv_table("").is_err());
    assert!(csv_table("account,amount\n4000").is_err());
    let forecast = build_forecast(
        &writer,
        "chart-1",
        "Forecast 2027",
        None,
        "2027-01",
        "Steady growth assumed",
        "account,amount\n4000,10000.00",
    )
    .expect("forecast");
    assert_eq!(forecast.lines.len(), 1);
    let report = build_report_definition(
        &writer,
        "chart-1",
        "Report 2026",
        None,
        &[
            ReportRowDraft {
                key: "sales".to_owned(),
                label: "Sales".to_owned(),
                kind: "accounts".to_owned(),
                accounts: "4000".to_owned(),
                references: String::new(),
                basis: "period".to_owned(),
                sign: "credit".to_owned(),
            },
            ReportRowDraft {
                key: "double".to_owned(),
                label: "Double sales".to_owned(),
                kind: "sum".to_owned(),
                accounts: String::new(),
                references: "sales,sales".to_owned(),
                basis: String::new(),
                sign: String::new(),
            },
        ],
        "1000",
        "account,kind\n4000,operating",
    )
    .expect("report");
    assert_eq!(report.rows[0].account_ids, vec!["account-1".to_owned()]);
    assert!(report.cash_flow.is_some());
    assert!(build_report_definition(
        &writer,
        "chart-1",
        "Report",
        None,
        &[ReportRowDraft {
            key: "x".to_owned(),
            label: "X".to_owned(),
            kind: "accounts".to_owned(),
            accounts: "9999".to_owned(),
            ..ReportRowDraft::default()
        }],
        "",
        "",
    )
    .is_err());
}

#[test]
fn plan_decision_gates_and_confirmations() {
    let edition = reports_plan("forecast", "draft", "user-1");
    let reviewer = reports_plan_workspace(reports_access(true, true, true), Some("user-2"));
    assert!(can_decide_plan(&edition, &reviewer, "approve"));
    let preparer = reports_plan_workspace(reports_access(true, true, true), Some("user-1"));
    assert!(!can_decide_plan(&edition, &preparer, "approve"));
    assert!(plan_decide_note(&edition, &preparer, "approve")
        .expect("note")
        .contains("other than the preparer"));
    let draft = build_plan_decision(&edition, &reviewer, "approve", "Reviewed and approved")
        .expect("draft");
    assert_eq!(draft.family, "forecasts");
    let decided = erpx_finance_product_ui::port::DecidedPlanEdition {
        id: edition.id.clone(),
        status: "approved".to_owned(),
        version: 2,
    };
    let mut found = reviewer.clone();
    found.editions = vec![PlanEdition {
        status: "approved".to_owned(),
        version: 2,
        ..edition.clone()
    }];
    assert!(confirm_plan_decision(&decided, &draft, &found).is_ok());
    let prepared = erpx_finance_product_ui::port::PreparedPlanEdition {
        id: edition.id.clone(),
        version: 1,
        status: "draft".to_owned(),
        edition: 1,
        content_hash: "f".repeat(64),
    };
    let mut found_draft = reviewer.clone();
    found_draft.editions = vec![edition.clone()];
    assert!(confirm_plan_prepare(&prepared, &found_draft).is_ok());
    assert!(plan_prepare_notice(&prepared).contains("edition 1"));
    assert_eq!(plan_edition_rows(&found_draft.editions).len(), 1);
    assert!(reports_write_section_visible(Some(&FinanceError::Unavailable(
        "down".to_owned()
    ))));
    assert!(!reports_write_section_visible(Some(&FinanceError::Forbidden(
        "denied".to_owned()
    ))));
    assert!(!reports_write_section_visible(Some(&FinanceError::Unauthorized)));
    assert!(reports_write_section_visible(None));
    let row = erpx_finance_product_ui::port::SnapshotValueRow {
        key: "sales".to_owned(),
        label: "Sales".to_owned(),
        value: Some("100.00".to_owned()),
        minor: Some(10000),
        unit: "money".to_owned(),
        journal_ids: Vec::new(),
    };
    assert_eq!(snapshot_row_amount(&row), "100.00");
    let bare = erpx_finance_product_ui::port::SnapshotValueRow {
        value: None,
        minor: None,
        ..row
    };
    assert_eq!(snapshot_row_amount(&bare), "-");
}
