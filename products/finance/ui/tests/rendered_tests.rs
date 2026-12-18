use std::sync::Arc;

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
use dioxus::prelude::*;
use erpx_finance_product_ui::port::{
    Access, AccountRef, BankMatch, BankPage, BankTransaction, ChartRef, FinanceError, FinancePort,
    Fut, Invoice, InvoiceDetail, InvoicePage, Journal, JournalDetail, JournalLine, JournalPage,
    Payment, PaymentAllocation, PaymentCandidate, PaymentDetail, PaymentPage, PeriodRef, Refund,
    RefundDetail, RefundInstruction, RefundPage,
};
use erpx_finance_product_ui::screens::{
    BankReconciliation, FinanceApp, FinanceHome, FinanceTab, InvoiceList, InvoiceRecord,
    JournalCreate, JournalList, JournalRecord, PaymentList, PaymentRecord, RefundList,
    RefundRecord,
};

#[derive(Clone)]
struct Port(Arc<dyn FinancePort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, PartialEq, Props)]
struct RootProps {
    port: Port,
    holding_slug: String,
    id: String,
}

fn home_root(props: RootProps) -> Element {
    FinanceHome(props.port.0, props.holding_slug)
}

fn app_root(props: RootProps) -> Element {
    FinanceApp(props.port.0, props.holding_slug)
}

fn invoice_list_root(props: RootProps) -> Element {
    InvoiceList(props.port.0, props.holding_slug)
}

fn invoice_record_root(props: RootProps) -> Element {
    InvoiceRecord(props.port.0, props.holding_slug, props.id)
}

fn journal_list_root(props: RootProps) -> Element {
    JournalList(props.port.0, props.holding_slug)
}

fn journal_record_root(props: RootProps) -> Element {
    JournalRecord(props.port.0, props.holding_slug, props.id)
}

fn journal_create_root(props: RootProps) -> Element {
    JournalCreate(props.port.0, props.holding_slug)
}

fn bank_root(props: RootProps) -> Element {
    BankReconciliation(props.port.0, props.holding_slug)
}

fn refund_list_root(props: RootProps) -> Element {
    RefundList(props.port.0, props.holding_slug)
}

fn refund_record_root(props: RootProps) -> Element {
    RefundRecord(props.port.0, props.holding_slug, props.id)
}

fn payment_list_root(props: RootProps) -> Element {
    PaymentList(props.port.0, props.holding_slug)
}

fn payment_record_root(props: RootProps) -> Element {
    PaymentRecord(props.port.0, props.holding_slug, props.id)
}

#[derive(Default)]
struct Rendered {
    texts: Vec<String>,
    tags: Vec<String>,
}

impl Rendered {
    fn has(&self, needle: &str) -> bool {
        self.texts.iter().any(|text| text.contains(needle))
    }

    fn short_texts(&self) -> Vec<&str> {
        self.texts
            .iter()
            .map(String::as_str)
            .filter(|text| text.len() <= 160)
            .collect()
    }
}

fn collect(out: &mut Rendered, mutations: &Mutations) {
    for edit in &mutations.edits {
        match edit {
            Mutation::CreateText { value } | Mutation::SetText { value } => {
                out.texts.push(value.clone());
            }
            Mutation::CreateElement { tag, .. } => out.tags.push(tag.clone()),
            Mutation::SetAttribute {
                value: AttributeValue::Text(value),
                ..
            } => out.texts.push(value.clone()),
            _ => {}
        }
    }
}

fn render<P: Clone + PartialEq + 'static>(root: fn(P) -> Element, props: P) -> Rendered {
    let mut dom = VirtualDom::new_with_props(root, props);
    let mut out = Rendered::default();
    collect(&mut out, &dom.rebuild_to_vec());
    for _ in 0..48 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect(&mut out, &mutations);
        if done {
            break;
        }
    }
    out
}

fn assert_has(rendered: &Rendered, needle: &str) {
    assert!(
        rendered.has(needle),
        "missing {needle:?} in texts {:?} tags {:?}",
        rendered.short_texts(),
        rendered.tags
    );
}

fn assert_lacks(rendered: &Rendered, needle: &str) {
    assert!(
        !rendered.has(needle),
        "unexpected {needle:?} in texts {:?} tags {:?}",
        rendered.short_texts(),
        rendered.tags
    );
}

fn props(fake: Fake, id: &str) -> RootProps {
    RootProps {
        port: Port(Arc::new(fake)),
        holding_slug: "acme".to_owned(),
        id: id.to_owned(),
    }
}

fn full_access() -> Access {
    Access {
        read: true,
        write: true,
        approve: true,
        pay: true,
        role: Some("accountant".to_owned()),
    }
}

fn sample_invoice_detail() -> InvoiceDetail {
    InvoiceDetail {
        invoice: Invoice {
            id: "inv1".to_owned(),
            number: "INV-901".to_owned(),
            counterparty: "Acme Co".to_owned(),
            total_minor: 186_400,
            currency: "THB".to_owned(),
            state: "paid".to_owned(),
        },
        version: 2,
        kind: "receivable".to_owned(),
        source_type: "standalone".to_owned(),
        access: full_access(),
    }
}

fn sample_journal_detail() -> JournalDetail {
    JournalDetail {
        journal: Journal {
            id: "j1".to_owned(),
            number: "JV-901".to_owned(),
            memo: "Opening balance".to_owned(),
            total_minor: 100_000,
            currency: "THB".to_owned(),
            state: "posted".to_owned(),
        },
        lines: vec![
            JournalLine {
                account_id: "acct-cash".to_owned(),
                account_code: "1000".to_owned(),
                account_name: "Cash".to_owned(),
                description: "Cash in".to_owned(),
                debit_minor: 100_000,
                credit_minor: 0,
            },
            JournalLine {
                account_id: "acct-sales".to_owned(),
                account_code: "4000".to_owned(),
                account_name: "Sales".to_owned(),
                description: "Sales income".to_owned(),
                debit_minor: 0,
                credit_minor: 100_000,
            },
        ],
        debit_total: 100_000,
        credit_total: 100_000,
        version: Some(2),
        chart_id: Some("chart1".to_owned()),
        period_id: Some("period1".to_owned()),
        entry_date: Some("2026-01-15".to_owned()),
        source_type: Some("manual".to_owned()),
        source_id: None,
        is_opening: Some(false),
        fx_rate_micros: Some(1_000_000),
        access: full_access(),
    }
}

fn sample_refund_detail() -> RefundDetail {
    RefundDetail {
        refund: Refund {
            id: "ref1".to_owned(),
            number: "RF-901".to_owned(),
            counterparty: "Acme Co".to_owned(),
            amount_minor: 25_000,
            outstanding_minor: 25_000,
            currency: "THB".to_owned(),
            status: "pending".to_owned(),
            direction: "outbound".to_owned(),
            version: 3,
            beneficiary_name: Some("Niran".to_owned()),
            beneficiary_account: Some("123-4".to_owned()),
        },
        instructions: vec![RefundInstruction {
            id: "ri1".to_owned(),
            amount_minor: 25_000,
            planned_date: "2026-12-20".to_owned(),
            bank_account: "KBANK 123".to_owned(),
            status: "planned".to_owned(),
            version: 1,
        }],
        can_approve: true,
        can_pay: true,
        can_review_exception: false,
        access: full_access(),
    }
}

fn sample_payment() -> Payment {
    Payment {
        id: "pay1".to_owned(),
        number: "PAY-901".to_owned(),
        kind: "outgoing".to_owned(),
        counterparty: "Northstar".to_owned(),
        payment_date: "2026-12-18".to_owned(),
        amount_minor: 75_000,
        outstanding_minor: 75_000,
        currency: "THB".to_owned(),
        status: "draft".to_owned(),
    }
}

fn sample_payment_detail() -> PaymentDetail {
    PaymentDetail {
        payment: sample_payment(),
        withheld_minor: 0,
        bank_account: Some("KBANK 123".to_owned()),
        journal_id: Some("j1".to_owned()),
        party_id: Some("party1".to_owned()),
        party_code: Some("NS-01".to_owned()),
        settlement_invoice_id: Some("inv1".to_owned()),
        version: 2,
        created_by: "u-creator".to_owned(),
        approved_by: None,
        released_by: None,
        allocations: vec![PaymentAllocation {
            id: "alloc1".to_owned(),
            invoice_id: "inv1".to_owned(),
            invoice_number: "INV-901".to_owned(),
            status: "applied".to_owned(),
            amount_minor: 75_000,
            created_at: 1_700_000_000,
        }],
        access: full_access(),
        current_user_id: Some("u-reviewer".to_owned()),
    }
}

#[derive(Clone)]
struct Fake {
    invoices: Vec<Invoice>,
    journals: Vec<Journal>,
    invoice_detail: Option<InvoiceDetail>,
    journal_detail: Option<JournalDetail>,
    refunds: Vec<Refund>,
    refund_detail: Option<RefundDetail>,
    payments: Vec<Payment>,
    payment_detail: Option<PaymentDetail>,
    bank: Vec<BankTransaction>,
    charts: Vec<ChartRef>,
    periods: Vec<PeriodRef>,
    accounts: Vec<AccountRef>,
    access: Access,
    fail: Option<FinanceError>,
}

impl Fake {
    fn sample() -> Self {
        let invoice_detail = sample_invoice_detail();
        let journal_detail = sample_journal_detail();
        let refund_detail = sample_refund_detail();
        Self {
            invoices: vec![
                invoice_detail.invoice.clone(),
                Invoice {
                    id: "inv2".to_owned(),
                    number: "INV-902".to_owned(),
                    counterparty: "Northstar".to_owned(),
                    total_minor: 5_000,
                    currency: "THB".to_owned(),
                    state: "draft".to_owned(),
                },
            ],
            journals: vec![journal_detail.journal.clone()],
            invoice_detail: Some(invoice_detail),
            journal_detail: Some(journal_detail),
            refunds: vec![refund_detail.refund.clone()],
            refund_detail: Some(refund_detail),
            payments: vec![sample_payment()],
            payment_detail: Some(sample_payment_detail()),
            bank: vec![BankTransaction {
                id: "bank1".to_owned(),
                external_id: "EXT-901".to_owned(),
                description: "Customer receipt".to_owned(),
                transaction_date: "2026-12-18".to_owned(),
                amount_minor: -50_000,
                currency: "THB".to_owned(),
                match_status: "unmatched".to_owned(),
                matched_type: None,
                matched_id: None,
                version: 2,
                bank_account: "KBANK 123".to_owned(),
                statement_number: "ST-1".to_owned(),
            }],
            charts: vec![ChartRef {
                id: "chart1".to_owned(),
                name: "Main chart".to_owned(),
                base_currency: "THB".to_owned(),
                status: "active".to_owned(),
            }],
            periods: vec![PeriodRef {
                id: "period1".to_owned(),
                name: "Jan 2026".to_owned(),
                start_date: "2026-01-01".to_owned(),
                end_date: "2026-01-31".to_owned(),
                state: "open".to_owned(),
            }],
            accounts: vec![
                AccountRef {
                    id: "acct-cash".to_owned(),
                    code: "1000".to_owned(),
                    name: "Cash".to_owned(),
                    status: "active".to_owned(),
                    currency: Some("THB".to_owned()),
                },
                AccountRef {
                    id: "acct-sales".to_owned(),
                    code: "4000".to_owned(),
                    name: "Sales".to_owned(),
                    status: "active".to_owned(),
                    currency: Some("THB".to_owned()),
                },
            ],
            access: full_access(),
            fail: None,
        }
    }

    fn empty() -> Self {
        let mut fake = Self::sample();
        fake.invoices.clear();
        fake.journals.clear();
        fake.invoice_detail = None;
        fake.journal_detail = None;
        fake.refunds.clear();
        fake.refund_detail = None;
        fake.payments.clear();
        fake.payment_detail = None;
        fake.bank.clear();
        fake
    }

    fn failing(error: FinanceError) -> Self {
        let mut fake = Self::sample();
        fake.fail = Some(error);
        fake
    }
}

impl FinancePort for Fake {
    fn list_invoices<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, InvoicePage> {
        let page = InvoicePage {
            items: self.invoices.clone(),
            next_cursor: None,
            access: self.access.clone(),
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
            access: self.access.clone(),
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

    fn access<'a>(&'a self) -> Fut<'a, Access> {
        let access = self.access.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(access),
            }
        })
    }

    fn get_journal_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<JournalDetail>> {
        let found = self
            .journal_detail
            .clone()
            .filter(|detail| detail.journal.id == id);
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_invoice_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<InvoiceDetail>> {
        let found = self
            .invoice_detail
            .clone()
            .filter(|detail| detail.invoice.id == id);
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_charts<'a>(&'a self) -> Fut<'a, Vec<ChartRef>> {
        let charts = self.charts.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(charts),
            }
        })
    }

    fn list_periods<'a>(&'a self) -> Fut<'a, Vec<PeriodRef>> {
        let periods = self.periods.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(periods),
            }
        })
    }

    fn list_accounts<'a>(&'a self, _chart_id: &'a str) -> Fut<'a, Vec<AccountRef>> {
        let accounts = self.accounts.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(accounts),
            }
        })
    }

    fn list_bank_transactions<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, BankPage> {
        let page = BankPage {
            items: self.bank.clone(),
            next_cursor: None,
            access: self.access.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_bank_match<'a>(&'a self, id: &'a str) -> Fut<'a, BankMatch> {
        let selected = self.bank.iter().find(|txn| txn.id == id).cloned();
        let access = self.access.clone();
        let fail = self.fail.clone();
        Box::pin(async move {
            if let Some(error) = fail {
                return Err(error);
            }
            match selected {
                Some(selected) => Ok(BankMatch {
                    selected,
                    payments: vec![PaymentCandidate {
                        id: "pay1".to_owned(),
                        number: "PAY-901".to_owned(),
                        kind: "outgoing".to_owned(),
                        status: "draft".to_owned(),
                        payment_date: "2026-12-18".to_owned(),
                        amount_minor: 75_000,
                        withheld_minor: 0,
                        currency: "THB".to_owned(),
                        bank_account: Some("KBANK 123".to_owned()),
                    }],
                    access,
                }),
                None => Err(FinanceError::NotFound),
            }
        })
    }

    fn list_refunds<'a>(&'a self) -> Fut<'a, RefundPage> {
        let page = RefundPage {
            items: self.refunds.clone(),
            access: self.access.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_refund_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<RefundDetail>> {
        let found = self
            .refund_detail
            .clone()
            .filter(|detail| detail.refund.id == id);
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_payments<'a>(&'a self) -> Fut<'a, PaymentPage> {
        let page = PaymentPage {
            items: self.payments.clone(),
            access: self.access.clone(),
        };
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_payment_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<PaymentDetail>> {
        let found = self
            .payment_detail
            .clone()
            .filter(|detail| detail.payment.id == id);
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
fn finance_home_renders_tiles() {
    let rendered = render(home_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Finance · acme");
    assert_has(&rendered, "Finance home");
    assert_has(&rendered, "Invoices");
    assert_has(&rendered, "Journals");
    assert_has(&rendered, "Refunds");
    assert_has(&rendered, "Payments");
    assert_has(&rendered, "First page");
    assert!(rendered.tags.iter().any(|tag| tag == "button"));
}

#[test]
fn finance_app_renders_tabs_and_home() {
    let rendered = render(app_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Home");
    assert_has(&rendered, "New journal");
    assert_has(&rendered, "Bank reconciliation");
    assert_has(&rendered, "Finance home");
}

#[test]
fn finance_app_tab_buttons_carry_fx_fin_roving_ids() {
    let rendered = render(app_root, props(Fake::sample(), ""));
    for i in 0..FinanceTab::ALL.len() {
        assert_has(&rendered, &format!("fx-fin-tab-{i}"));
    }
}

#[test]
fn invoice_list_renders_rows() {
    let rendered = render(invoice_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Finance · acme");
    assert_has(&rendered, "INV-901");
    assert_has(&rendered, "Acme Co · paid");
    assert_has(&rendered, "1,864.00 THB");
    assert_has(&rendered, "INV-902");
    assert_has(&rendered, "Northstar · draft");
}

#[test]
fn invoice_record_renders_detail() {
    let rendered = render(invoice_record_root, props(Fake::sample(), "inv1"));
    assert_has(&rendered, "INV-901");
    assert_has(&rendered, "Acme Co");
    assert_has(&rendered, "1,864.00 THB");
    assert_has(&rendered, "paid");
}

#[test]
fn journal_list_renders_rows() {
    let rendered = render(journal_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "JV-901");
    assert_has(&rendered, "Opening balance · posted");
    assert_has(&rendered, "1,000.00 THB");
    assert_has(&rendered, "New manual journal");
}

#[test]
fn journal_record_renders_detail_lines_and_balance() {
    let rendered = render(journal_record_root, props(Fake::sample(), "j1"));
    assert_has(&rendered, "JV-901");
    assert_has(&rendered, "Opening balance");
    assert_has(&rendered, "1000 · Cash");
    assert_has(&rendered, "Cash in");
    assert_has(&rendered, "4000 · Sales");
    assert_has(&rendered, "Sales income");
    assert_has(&rendered, "Balanced — debits equal credits.");
    assert_has(&rendered, "posted");
}

#[test]
fn journal_create_renders_chart_and_period_options() {
    let rendered = render(journal_create_root, props(Fake::sample(), ""));
    assert_has(&rendered, "New manual journal");
    assert_has(&rendered, "Main chart (THB)");
    assert_has(&rendered, "Jan 2026 · 2026-01-01 to 2026-01-31");
    assert_has(&rendered, "Memo");
}

#[test]
fn bank_reconciliation_renders_rows() {
    let rendered = render(bank_root, props(Fake::sample(), ""));
    assert_has(&rendered, "Bank reconciliation");
    assert_has(&rendered, "EXT-901");
    assert_has(&rendered, "Customer receipt");
    assert_has(&rendered, "unmatched");
    assert_has(&rendered, "-500.00 THB");
}

#[test]
fn refund_list_renders_rows() {
    let rendered = render(refund_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "RF-901");
    assert_has(&rendered, "Acme Co · pending");
    assert_has(&rendered, "250.00 THB");
}

#[test]
fn refund_record_renders_detail() {
    let rendered = render(refund_record_root, props(Fake::sample(), "ref1"));
    assert_has(&rendered, "RF-901");
    assert_has(&rendered, "Acme Co");
    assert_has(&rendered, "250.00 THB");
    assert_has(&rendered, "pending");
    assert_has(&rendered, "outbound");
    assert_has(&rendered, "Niran · 123-4");
    assert_has(&rendered, "2026-12-20");
    assert_has(&rendered, "KBANK 123");
}

#[test]
fn payment_list_renders_rows() {
    let rendered = render(payment_list_root, props(Fake::sample(), ""));
    assert_has(&rendered, "PAY-901");
    assert_has(&rendered, "Northstar · outgoing · draft");
    assert_has(&rendered, "750.00 THB");
}

#[test]
fn payment_record_renders_detail() {
    let rendered = render(payment_record_root, props(Fake::sample(), "pay1"));
    assert_has(&rendered, "PAY-901");
    assert_has(&rendered, "Northstar");
    assert_has(&rendered, "outgoing");
    assert_has(&rendered, "2026-12-18");
    assert_has(&rendered, "750.00 THB");
    assert_has(&rendered, "KBANK 123");
    assert_has(&rendered, "INV-901");
    assert_has(&rendered, "applied");
}

#[test]
fn invoice_list_empty_shows_empty_state() {
    let rendered = render(invoice_list_root, props(Fake::empty(), ""));
    assert_has(&rendered, "No invoices yet");
    assert_lacks(&rendered, "INV-901");
}

#[test]
fn journal_list_empty_shows_empty_state() {
    let rendered = render(journal_list_root, props(Fake::empty(), ""));
    assert_has(&rendered, "No journals yet");
    assert_lacks(&rendered, "JV-901");
}

#[test]
fn refund_list_empty_shows_empty_state() {
    let rendered = render(refund_list_root, props(Fake::empty(), ""));
    assert_has(&rendered, "No refunds yet");
    assert_lacks(&rendered, "RF-901");
}

#[test]
fn payment_list_empty_shows_empty_state() {
    let rendered = render(payment_list_root, props(Fake::empty(), ""));
    assert_has(&rendered, "No payments yet");
    assert_lacks(&rendered, "PAY-901");
}

#[test]
fn invoice_list_unauthorized_shows_sign_in_message() {
    let rendered = render(
        invoice_list_root,
        props(Fake::failing(FinanceError::Unauthorized), ""),
    );
    assert_has(&rendered, "Sign-in required");
    assert_has(&rendered, "session has expired");
    assert_lacks(&rendered, "INV-901");
}

#[test]
fn refund_list_forbidden_shows_message() {
    let rendered = render(
        refund_list_root,
        props(
            Fake::failing(FinanceError::Forbidden(
                "Finance access is denied for your role".to_owned(),
            )),
            "",
        ),
    );
    assert_has(&rendered, "Finance access is denied for your role");
    assert_lacks(&rendered, "RF-901");
}

#[test]
fn invoice_record_missing_shows_not_found() {
    let rendered = render(invoice_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Invoice not found");
    assert_lacks(&rendered, "INV-901");
}

#[test]
fn journal_record_missing_shows_not_found() {
    let rendered = render(journal_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Journal not found");
    assert_lacks(&rendered, "Opening balance");
}

#[test]
fn refund_record_missing_shows_not_found() {
    let rendered = render(refund_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Refund not found");
    assert_lacks(&rendered, "RF-901");
}

#[test]
fn payment_record_missing_shows_not_found() {
    let rendered = render(payment_record_root, props(Fake::sample(), "gone"));
    assert_has(&rendered, "Payment not found");
    assert_lacks(&rendered, "PAY-901");
}
