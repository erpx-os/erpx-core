use std::any::Any;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use dioxus::dioxus_vdom::{AttributeValue, ElementId, Event, Mutation, Mutations, RenderTargetId, VirtualDom};
use dioxus::html::geometry::{ClientPoint, ElementPoint, PagePoint, ScreenPoint};
use dioxus::html::input_data::{MouseButton, MouseButtonSet};
use dioxus::html::{
    AnimationData, BeforeInputData, CancelData, ClipboardData, CompositionData, DragData,
    FileData, FocusData, FormData, FormValue, HasFileData, HasFormData, HasMouseData, HtmlEventConverter, ImageData, InteractionElementOffset,
    InteractionLocation, KeyboardData, MediaData, Modifiers, ModifiersInteraction, MountedData,
    MouseData, PlatformEventData, PointerData, PointerInteraction, ResizeData, ScrollData,
    SelectionData, ToggleData, TouchData, TransitionData, VisibleData, WheelData,
    set_event_converter,
};
use dioxus::prelude::Element;
use erpx_pos_product_ui::port::{
    DayClose, DayClosePage, DayReport, DayTotals, Fut, KitchenItem, KitchenPage, Line, OpsPage,
    Pay, PosError, PosPort, ReceiptLine, ReceiptPay, ReceiptSnapshot, Register, Sale, SalePage,
    Shift, ShiftPage, Ticket,
};
use erpx_pos_product_ui::screens::{
    CashTicket, DayCloseList, DayReportRecord, FrontAccessLogin, FrontDeskRecord, HistoryList,
    KitchenList, PosHome, PosReadiness, ReceiptRecord, ReservationRecord, Reservations, SaleList,
    SaleRecord, ShiftList, ShiftRecord,
};

const PERMISSION_TEXT: &str =
    "You don't have permission to do this in this workspace. Ask an administrator if you need access.";
const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";
const NOT_FOUND_TEXT: &str = "That record was not found.";
const MISSING_TEXT: &str = "It may belong to another workspace, or it may no longer exist.";

fn home(port: Arc<dyn PosPort>) -> Element {
    PosHome(port, "acme".to_owned())
}

fn sales(port: Arc<dyn PosPort>) -> Element {
    SaleList(port, "acme".to_owned())
}

fn kitchen(port: Arc<dyn PosPort>) -> Element {
    KitchenList(port, "acme".to_owned())
}

fn shifts(port: Arc<dyn PosPort>) -> Element {
    ShiftList(port, "acme".to_owned())
}

fn ticket(port: Arc<dyn PosPort>) -> Element {
    CashTicket(port, "s1".to_owned())
}

fn ticket_missing(port: Arc<dyn PosPort>) -> Element {
    CashTicket(port, "missing".to_owned())
}

fn sale_rec(port: Arc<dyn PosPort>) -> Element {
    SaleRecord(port, "acme".to_owned(), "s1".to_owned())
}

fn sale_rec_missing(port: Arc<dyn PosPort>) -> Element {
    SaleRecord(port, "acme".to_owned(), "missing".to_owned())
}

fn shift_rec(port: Arc<dyn PosPort>) -> Element {
    ShiftRecord(port, "acme".to_owned(), "sh1".to_owned())
}

fn shift_rec_missing(port: Arc<dyn PosPort>) -> Element {
    ShiftRecord(port, "acme".to_owned(), "missing".to_owned())
}

fn history(port: Arc<dyn PosPort>) -> Element {
    HistoryList(port, "acme".to_owned())
}

fn day_close(port: Arc<dyn PosPort>) -> Element {
    DayCloseList(port, "acme".to_owned())
}

fn readiness(port: Arc<dyn PosPort>) -> Element {
    PosReadiness(port, "acme".to_owned())
}

fn reservations(port: Arc<dyn PosPort>) -> Element {
    Reservations(port, "acme".to_owned())
}

fn reservation_rec(port: Arc<dyn PosPort>) -> Element {
    ReservationRecord(
        port,
        "acme".to_owned(),
        "pms_record".to_owned(),
        "r1".to_owned(),
        "overview".to_owned(),
    )
}

fn reservation_rec_wrong_tenant(port: Arc<dyn PosPort>) -> Element {
    ReservationRecord(
        port,
        "northstar".to_owned(),
        "pms_record".to_owned(),
        "r1".to_owned(),
        "overview".to_owned(),
    )
}

fn reservation_rec_wrong_id(port: Arc<dyn PosPort>) -> Element {
    ReservationRecord(
        port,
        "acme".to_owned(),
        "pms_record".to_owned(),
        "missing".to_owned(),
        "overview".to_owned(),
    )
}

fn front_sale(port: Arc<dyn PosPort>) -> Element {
    FrontDeskRecord(
        port,
        "acme".to_owned(),
        "pos_sale".to_owned(),
        "s1".to_owned(),
        "overview".to_owned(),
    )
}

fn front_sale_missing(port: Arc<dyn PosPort>) -> Element {
    FrontDeskRecord(
        port,
        "acme".to_owned(),
        "pos_sale".to_owned(),
        "missing".to_owned(),
        "overview".to_owned(),
    )
}

fn front_sale_bad_section(port: Arc<dyn PosPort>) -> Element {
    FrontDeskRecord(
        port,
        "acme".to_owned(),
        "pos_sale".to_owned(),
        "s1".to_owned(),
        "details".to_owned(),
    )
}

fn front_shift(port: Arc<dyn PosPort>) -> Element {
    FrontDeskRecord(
        port,
        "acme".to_owned(),
        "pos_shift".to_owned(),
        "sh1".to_owned(),
        "overview".to_owned(),
    )
}

fn front_shift_missing(port: Arc<dyn PosPort>) -> Element {
    FrontDeskRecord(
        port,
        "acme".to_owned(),
        "pos_shift".to_owned(),
        "missing".to_owned(),
        "overview".to_owned(),
    )
}

fn front_pms_record(port: Arc<dyn PosPort>) -> Element {
    FrontDeskRecord(
        port,
        "acme".to_owned(),
        "pms_record".to_owned(),
        "s1".to_owned(),
        "overview".to_owned(),
    )
}

fn front_pms_entry(port: Arc<dyn PosPort>) -> Element {
    FrontDeskRecord(
        port,
        "acme".to_owned(),
        "pms_entry".to_owned(),
        "s1".to_owned(),
        "overview".to_owned(),
    )
}

fn front_pms_sources(port: Arc<dyn PosPort>) -> Element {
    FrontDeskRecord(
        port,
        "acme".to_owned(),
        "pms_hotel_sources".to_owned(),
        "s1".to_owned(),
        "overview".to_owned(),
    )
}

fn front_pms_hotel(port: Arc<dyn PosPort>) -> Element {
    FrontDeskRecord(
        port,
        "acme".to_owned(),
        "pms_hotel_record".to_owned(),
        "s1".to_owned(),
        "overview".to_owned(),
    )
}

fn receipt_rec(port: Arc<dyn PosPort>) -> Element {
    ReceiptRecord(port, "acme".to_owned(), "s1".to_owned())
}

fn receipt_rec_missing(port: Arc<dyn PosPort>) -> Element {
    ReceiptRecord(port, "acme".to_owned(), "missing".to_owned())
}

fn front_receipt(port: Arc<dyn PosPort>) -> Element {
    FrontDeskRecord(
        port,
        "acme".to_owned(),
        "pos_receipt".to_owned(),
        "s1".to_owned(),
        "overview".to_owned(),
    )
}

fn front_receipt_missing(port: Arc<dyn PosPort>) -> Element {
    FrontDeskRecord(
        port,
        "acme".to_owned(),
        "pos_receipt".to_owned(),
        "missing".to_owned(),
        "overview".to_owned(),
    )
}

fn front_receipt_bad_section(port: Arc<dyn PosPort>) -> Element {
    FrontDeskRecord(
        port,
        "acme".to_owned(),
        "pos_receipt".to_owned(),
        "s1".to_owned(),
        "details".to_owned(),
    )
}

fn front_login_pos(port: Arc<dyn PosPort>) -> Element {
    FrontAccessLogin(
        port,
        "pos".to_owned(),
        Some("/acme/sales".to_owned()),
        None,
    )
}

fn front_login_pos_expired(port: Arc<dyn PosPort>) -> Element {
    FrontAccessLogin(
        port,
        "pos".to_owned(),
        Some("/acme/sales".to_owned()),
        Some("expired".to_owned()),
    )
}

fn front_login_wrong_app(port: Arc<dyn PosPort>) -> Element {
    FrontAccessLogin(
        port,
        "pms".to_owned(),
        Some("/acme/sales".to_owned()),
        Some("expired".to_owned()),
    )
}

fn report_rec(port: Arc<dyn PosPort>) -> Element {
    DayReportRecord(
        port,
        "acme".to_owned(),
        "dc1".to_owned(),
        "overview".to_owned(),
    )
}

fn report_bad(port: Arc<dyn PosPort>) -> Element {
    DayReportRecord(
        port,
        "acme".to_owned(),
        "dc1".to_owned(),
        "details".to_owned(),
    )
}

fn report_rec_missing(port: Arc<dyn PosPort>) -> Element {
    DayReportRecord(
        port,
        "acme".to_owned(),
        "missing".to_owned(),
        "overview".to_owned(),
    )
}

fn collect(texts: &mut Vec<String>, mutations: Mutations) {
    for edit in mutations.edits {
        match edit {
            Mutation::CreateText { value } | Mutation::SetText { value } => texts.push(value),
            Mutation::SetAttribute {
                value: AttributeValue::Text(value),
                ..
            } => texts.push(value),
            Mutation::SetAttribute {
                value: AttributeValue::Int(value),
                ..
            } => texts.push(value.to_string()),
            _ => {}
        }
    }
}

fn render(port: Arc<dyn PosPort>, root: fn(Arc<dyn PosPort>) -> Element) -> Vec<String> {
    let mut dom = VirtualDom::new_with_props(root, port);
    let mut texts = Vec::new();
    collect(&mut texts, dom.rebuild_to_vec());
    for _ in 0..64 {
        dom.process_events();
        let mutations = dom.render_immediate_to_vec();
        let done = mutations.edits.is_empty();
        collect(&mut texts, mutations);
        if done {
            break;
        }
    }
    texts
}

fn has(texts: &[String], needle: &str) -> bool {
    texts.iter().any(|text| text == needle)
}

fn has_part(texts: &[String], needle: &str) -> bool {
    texts.concat().contains(needle)
}

struct Gate {
    open: Mutex<bool>,
    waker: Mutex<Option<std::task::Waker>>,
}

impl Gate {
    fn new_closed() -> Arc<Self> {
        Arc::new(Self {
            open: Mutex::new(false),
            waker: Mutex::new(None),
        })
    }

    fn open(&self) {
        *self.open.lock().expect("gate lock") = true;
        let waker = self.waker.lock().expect("gate waker lock").take();
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    fn poll(&self, cx: &mut std::task::Context<'_>) -> std::task::Poll<()> {
        *self.waker.lock().expect("gate waker lock") = Some(cx.waker().clone());
        if *self.open.lock().expect("gate lock") {
            std::task::Poll::Ready(())
        } else {
            std::task::Poll::Pending
        }
    }
}

struct Fake {
    sales: Vec<Sale>,
    shifts: Vec<Shift>,
    registers: Vec<Register>,
    kitchen: Vec<KitchenItem>,
    ticket: Option<Ticket>,
    closes: Option<Vec<DayClose>>,
    report: Option<DayReport>,
    report_fail: Arc<Mutex<Option<PosError>>>,
    can_sell: bool,
    can_read: bool,
    can_approve: bool,
    can_kitchen: bool,
    fail: Option<PosError>,
    sales_fail: Arc<Mutex<Option<PosError>>>,
    shifts_fail: Arc<Mutex<Option<PosError>>>,
    shift_fail: Arc<Mutex<Option<PosError>>>,
    kitchen_fail: Arc<Mutex<Option<PosError>>>,
    pend: bool,
    create_log: Arc<Mutex<Vec<(String, i64, String, Option<String>, String)>>>,
    create_fail: Arc<Mutex<Vec<PosError>>>,
    create_gate: Option<Arc<Gate>>,
    create_id: String,
    tender_log: Arc<Mutex<Vec<(String, i64, String, i64, String, String)>>>,
    tender_fail: Arc<Mutex<Vec<PosError>>>,
    tender_gate: Option<Arc<Gate>>,
    swap: Arc<Mutex<Option<Ticket>>>,
    stamp: String,
    receipt: Option<ReceiptSnapshot>,
}

impl Fake {
    fn full() -> Self {
        Self {
            sales: vec![
                Sale {
                    id: "s1".to_owned(),
                    number: "S-1".to_owned(),
                    state: "completed".to_owned(),
                    total_minor: 12_345,
                    currency: "THB".to_owned(),
                    business_date: "2026-12-16".to_owned(),
                },
                Sale {
                    id: "s2".to_owned(),
                    number: "S-2".to_owned(),
                    state: "open".to_owned(),
                    total_minor: 5_000,
                    currency: "THB".to_owned(),
                    business_date: "2026-12-16".to_owned(),
                },
            ],
            shifts: vec![Shift {
                id: "sh1".to_owned(),
                register_id: "r1".to_owned(),
                register_name: "Counter 1".to_owned(),
                business_date: "2026-12-16".to_owned(),
                state: "open".to_owned(),
                opening_minor: 10_000,
                counted_minor: None,
                expected_minor: None,
                variance_minor: None,
                tender_totals: Vec::new(),
                cash_expected_minor: None,
                version: 1,
            }],
            registers: vec![Register {
                id: "r1".to_owned(),
                name: "Counter 1".to_owned(),
                active: true,
            }],
            kitchen: vec![KitchenItem {
                id: "k1".to_owned(),
                state: "queued".to_owned(),
                station: "Grill".to_owned(),
                product_name: "Tom Yum".to_owned(),
                sale_numbers: "S-1".to_owned(),
                note: "Less spicy".to_owned(),
                modifiers_json: String::new(),
                quantity_milli: 2_000,
                business_date: "2026-12-16".to_owned(),
                version: 1,
            }],
            can_sell: true,
            can_read: true,
            can_approve: true,
            can_kitchen: true,
            fail: None,
            sales_fail: Arc::new(Mutex::new(None)),
            shifts_fail: Arc::new(Mutex::new(None)),
            shift_fail: Arc::new(Mutex::new(None)),
            kitchen_fail: Arc::new(Mutex::new(None)),
            pend: false,
            create_log: Arc::new(Mutex::new(Vec::new())),
            create_fail: Arc::new(Mutex::new(Vec::new())),
            create_id: "123e4567-e89b-42d3-a456-426614174000".to_owned(),
            create_gate: None,
            tender_log: Arc::new(Mutex::new(Vec::new())),
            tender_fail: Arc::new(Mutex::new(Vec::new())),
            tender_gate: None,
            swap: Arc::new(Mutex::new(None)),
            stamp: String::new(),
            ticket: Some(open_ticket()),
            closes: Some(vec![day_close_rec()]),
            report: Some(day_report()),
            report_fail: Arc::new(Mutex::new(None)),
            receipt: Some(receipt_snap()),
        }
    }

    fn blank() -> Self {
        Self {
            sales: Vec::new(),
            shifts: Vec::new(),
            registers: vec![Register {
                id: "r1".to_owned(),
                name: "Counter 1".to_owned(),
                active: true,
            }],
            kitchen: Vec::new(),
            can_sell: true,
            can_read: true,
            can_approve: true,
            can_kitchen: true,
            fail: None,
            sales_fail: Arc::new(Mutex::new(None)),
            shifts_fail: Arc::new(Mutex::new(None)),
            shift_fail: Arc::new(Mutex::new(None)),
            kitchen_fail: Arc::new(Mutex::new(None)),
            pend: false,
            create_log: Arc::new(Mutex::new(Vec::new())),
            create_fail: Arc::new(Mutex::new(Vec::new())),
            create_id: "123e4567-e89b-42d3-a456-426614174000".to_owned(),
            create_gate: None,
            tender_log: Arc::new(Mutex::new(Vec::new())),
            tender_fail: Arc::new(Mutex::new(Vec::new())),
            tender_gate: None,
            swap: Arc::new(Mutex::new(None)),
            stamp: String::new(),
            ticket: Some(empty_ticket()),
            closes: None,
            report: None,
            report_fail: Arc::new(Mutex::new(None)),
            receipt: None,
        }
    }

    fn role_denied() -> Self {
        Self {
            can_sell: false,
            can_read: false,
            can_approve: false,
            can_kitchen: false,
            ..Self::full()
        }
    }

    fn forbidden() -> Self {
        Self {
            fail: Some(PosError::Forbidden),
            ..Self::full()
        }
    }

    fn unauthorized() -> Self {
        Self {
            fail: Some(PosError::Unauthorized),
            ..Self::full()
        }
    }

    fn not_found() -> Self {
        Self {
            fail: Some(PosError::NotFound),
            ..Self::full()
        }
    }

    fn pending() -> Self {
        Self {
            pend: true,
            ..Self::full()
        }
    }

    fn report_forbidden() -> Self {
        let fake = Self::full();
        *fake.report_fail.lock().expect("report fail lock") = Some(PosError::Forbidden);
        fake
    }

    fn completed() -> Self {
        Self {
            ticket: Some(completed_ticket()),
            ..Self::full()
        }
    }

    fn port(self) -> Arc<dyn PosPort> {
        Arc::new(self)
    }
}

fn receipt_snap() -> ReceiptSnapshot {
    ReceiptSnapshot {
        sale_id: "s1".to_owned(),
        number: "S-1".to_owned(),
        currency: "THB".to_owned(),
        business_date: "2026-12-16".to_owned(),
        company_name: "Acme Co".to_owned(),
        register_name: "Counter 1".to_owned(),
        customer_name: String::new(),
        customer_phone: String::new(),
        customer_email: String::new(),
        customer_address: String::new(),
        lines: vec![ReceiptLine {
            id: "l1".to_owned(),
            name: "Pad Thai".to_owned(),
            quantity_milli: 2_000,
            subtotal_minor: 12_000,
            tax_minor: 0,
            modifiers_json: String::new(),
            note: String::new(),
        }],
        payments: vec![ReceiptPay {
            method: "cash".to_owned(),
            amount_minor: 12_345,
            tendered_minor: Some(13_000),
        }],
        discount_minor: 0,
        subtotal_minor: 12_000,
        tax_minor: 345,
        total_minor: 12_345,
        room_charge: false,
    }
}

fn open_ticket() -> Ticket {
    Ticket {
        sale: Sale {
            id: "s1".to_owned(),
            number: "S-1".to_owned(),
            state: "open".to_owned(),
            total_minor: 12_345,
            currency: "THB".to_owned(),
            business_date: "2026-12-16".to_owned(),
        },
        lines: vec![
            Line {
                id: "l1".to_owned(),
                fulfillment_state: "draft".to_owned(),
                name: "Pad Thai".to_owned(),
                quantity_milli: 2_000,
                returned_milli: 0,
                price_minor: 6_000,
                discount_minor: 0,
                subtotal_minor: 12_000,
                note: String::new(),
                modifiers: Vec::new(),
            },
            Line {
                id: "l2".to_owned(),
                fulfillment_state: "draft".to_owned(),
                name: "Iced Tea".to_owned(),
                quantity_milli: 1_000,
                returned_milli: 0,
                price_minor: 345,
                discount_minor: 0,
                subtotal_minor: 345,
                note: String::new(),
                modifiers: Vec::new(),
            },
        ],
        payments: Vec::new(),
        shifts: vec![Shift {
            id: "sh1".to_owned(),
            register_id: "r1".to_owned(),
            register_name: "Counter 1".to_owned(),
            business_date: "2026-12-16".to_owned(),
            state: "open".to_owned(),
            opening_minor: 10_000,
            counted_minor: None,
            expected_minor: None,
            variance_minor: None,
            tender_totals: Vec::new(),
            cash_expected_minor: None,
            version: 1,
        }],
        version: 1,
        can_sell: true,
        can_read: true,
        can_approve: true,
        room_charge_enabled: true,
        refunds: Vec::new(),
        refunds_known: true,
    }
}

fn empty_ticket() -> Ticket {
    let mut ticket = open_ticket();
    ticket.sale.total_minor = 0;
    ticket.lines = Vec::new();
    ticket
}

fn completed_ticket() -> Ticket {
    let mut ticket = open_ticket();
    ticket.sale.state = "completed".to_owned();
    ticket.payments = vec![Pay {
        state: "succeeded".to_owned(),
        method: "cash".to_owned(),
        amount_minor: 12_345,
        refunded_minor: 0,
        id: "pay-1".to_owned(),
        version: 1,
        payer_email: String::new(),
        checkout_url: String::new(),
        qr_data: String::new(),
        provider_confirmed: false,
    }];
    ticket
}

fn tender_pending_ticket() -> Ticket {
    let mut ticket = open_ticket();
    ticket.version = 2;
    ticket.payments = vec![Pay {
        state: "pending".to_owned(),
        method: "stripe_card".to_owned(),
        amount_minor: 12_345,
        refunded_minor: 0,
        id: "pay-1".to_owned(),
        version: 1,
        payer_email: String::new(),
        checkout_url: String::new(),
        qr_data: String::new(),
        provider_confirmed: false,
    }];
    ticket
}

fn provider_link_ticket(confirmed: bool) -> Ticket {
    let mut ticket = open_ticket();
    ticket.version = 2;
    ticket.payments = vec![Pay {
        state: "pending".to_owned(),
        method: "stripe_promptpay".to_owned(),
        amount_minor: 12_345,
        refunded_minor: 0,
        id: "pay-1".to_owned(),
        version: 1,
        payer_email: "payer@example.test".to_owned(),
        checkout_url: "https://checkout.stripe.com/c/pay/cs_test_wire1108".to_owned(),
        qr_data: "qr-data-wire1108-test".to_owned(),
        provider_confirmed: confirmed,
    }];
    ticket
}

#[test]
fn ticket_provider_refresh_surfaces_confirmed_status_and_amount_due() {
    let mut fake = Fake::full();
    let tender_log = fake.tender_log.clone();
    let swap = fake.swap.clone();
    *swap.lock().expect("ticket swap lock") = Some(provider_link_ticket(false));
    let mut live = Live::start(fake.port(), ticket);
    let shown = live.tree.text_of(0);
    assert!(shown.contains("Refresh payment status"));
    assert!(shown.contains("Amount due 123.45 THB"));
    assert!(shown.contains("qr-data-wire1108-test"));
    assert!(!shown.contains("without charging again"));
    *swap.lock().expect("ticket swap lock") = Some(provider_link_ticket(true));
    live.click(&["Refresh payment status"]);
    let shown = live.tree.text_of(0);
    assert!(shown.contains("Stripe payment confirmed \u{00b7} accounting pending"));
    assert!(shown.contains("without charging again"));
    assert!(shown.contains("Amount due 123.45 THB"));
    assert!(!shown.contains("qr-data-wire1108-test"));
    assert_eq!(tender_log.lock().expect("tender log lock").len(), 0);
}

#[test]
fn ticket_provider_link_shows_checkout_and_qr_until_confirmed() {
    let mut fake = Fake::full();
    let swap = fake.swap.clone();
    *swap.lock().expect("ticket swap lock") = Some(provider_link_ticket(false));
    let texts = render(fake.port(), ticket);
    assert!(has(&texts, "Open Stripe checkout"));
    assert!(has_part(&texts, "qr-data-wire1108-test"));
    assert!(has(&texts, "Check result / cancel wait"));
    let mut fake = Fake::full();
    let swap = fake.swap.clone();
    *swap.lock().expect("ticket swap lock") = Some(provider_link_ticket(true));
    let texts = render(fake.port(), ticket);
    assert!(has_part(&texts, "Stripe payment confirmed · accounting pending"));
    assert!(has(&texts, "Check accounting result"));
    assert!(!has(&texts, "Open Stripe checkout"));
    assert!(!has_part(&texts, "qr-data-wire1108-test"));
    assert!(!has(&texts, "Check result / cancel wait"));
}

fn day_close_rec() -> DayClose {
    DayClose {
        id: "dc1".to_owned(),
        company_id: "co1".to_owned(),
        branch_id: "bkk-old".to_owned(),
        business_date: "2026-12-17".to_owned(),
        currency: "THB".to_owned(),
        state: "prepared".to_owned(),
        prepared_by: "old-preparer".to_owned(),
        confirmed_by: None,
        version: 1,
    }
}

fn day_report() -> DayReport {
    DayReport {
        company_id: "co1".to_owned(),
        branch_id: "bkk-old".to_owned(),
        business_date: "2026-12-17".to_owned(),
        currency: "THB".to_owned(),
        totals: DayTotals {
            bills: 3,
            gross_minor: 107_000,
            discount_minor: 7_000,
            sales_minor: 100_000,
            tax_minor: 7_000,
            refund_minor: 1_000,
            refund_tax_minor: 70,
            net_minor: 106_000,
            net_tax_minor: 6_930,
            cost_minor: 40_000,
            waste_minor: 500,
            cash_variance_minor: -250,
            room_charge_minor: 0,
            received: vec![("cash".to_owned(), 50_000)],
            returned: Vec::new(),
        },
        blockers: Vec::new(),
        digest: "old-report-digest".to_owned(),
        can_prepare: true,
        can_confirm: false,
    }
}

impl PosPort for Fake {
    fn scope_stamp(&self) -> String {
        self.stamp.clone()
    }

    fn list_sales<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, SalePage> {
        if self.pend {
            return Box::pin(std::future::pending());
        }
        let page = SalePage {
            items: self.sales.clone(),
            next_cursor: None,
        };
        let fail = self
            .sales_fail
            .lock()
            .expect("sales fail lock")
            .clone()
            .or_else(|| self.fail.clone());
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_sale<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Sale>> {
        let found = self.sales.iter().find(|sale| sale.id == id).cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_shifts<'a>(&'a self) -> Fut<'a, ShiftPage> {
        if self.pend {
            return Box::pin(std::future::pending());
        }
        let page = ShiftPage {
            items: self.shifts.clone(),
            next_cursor: None,
            registers: self.registers.clone(),
            movements: Vec::new(),
            can_sell: self.can_sell,
            can_approve: self.can_approve,
        };
        let fail = self
            .shifts_fail
            .lock()
            .expect("shifts fail lock")
            .clone()
            .or_else(|| self.fail.clone());
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn get_shift<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Shift>> {
        let found = self.shifts.iter().find(|shift| shift.id == id).cloned();
        let fail = self
            .shift_fail
            .lock()
            .expect("shift fail lock")
            .clone()
            .or_else(|| self.fail.clone());
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_ticket<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Ticket>> {
        let held = self.swap.lock().expect("ticket swap lock").clone();
        let source = held.or_else(|| self.ticket.clone());
        let found = source.filter(|ticket| ticket.sale.id == id).map(|ticket| {
            let mut found = ticket;
            found.can_sell = self.can_sell;
            found.can_read = self.can_read;
            found.can_approve = self.can_approve;
            found
        });
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_receipt<'a>(&'a self, id: &'a str) -> Fut<'a, Option<ReceiptSnapshot>> {
        let found = self
            .receipt
            .as_ref()
            .filter(|snapshot| snapshot.sale_id == id)
            .cloned();
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn list_day_closes<'a>(&'a self) -> Fut<'a, DayClosePage> {
        let fail = self.fail.clone();
        let closes = self.closes.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => match closes {
                    Some(items) => Ok(DayClosePage {
                        items,
                        next_cursor: None,
                    }),
                    None => Err(PosError::Unavailable(
                        "Day closes are unavailable in this port.".to_owned(),
                    )),
                },
            }
        })
    }

    fn get_day_report<'a>(
        &'a self,
        branch: &'a str,
        date: &'a str,
    ) -> Fut<'a, Option<DayReport>> {
        let fail = self
            .report_fail
            .lock()
            .expect("report fail lock")
            .clone()
            .or_else(|| self.fail.clone());
        let configured = self.report.is_some();
        let found = self
            .report
            .as_ref()
            .filter(|report| report.branch_id == branch && report.business_date == date)
            .cloned();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => match configured {
                    true => Ok(found),
                    false => Err(PosError::Unavailable(
                        "Day report is unavailable in this port.".to_owned(),
                    )),
                },
            }
        })
    }

    fn list_kitchen<'a>(&'a self) -> Fut<'a, KitchenPage> {
        if self.pend {
            return Box::pin(std::future::pending());
        }
        let page = KitchenPage {
            items: self.kitchen.clone(),
            can_sell: self.can_sell,
            can_kitchen: self.can_kitchen,
            can_approve: self.can_approve,
        };
        let fail = self
            .kitchen_fail
            .lock()
            .expect("kitchen fail lock")
            .clone()
            .or_else(|| self.fail.clone());
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(page),
            }
        })
    }

    fn create_sale<'a>(
        &'a self,
        shift: &'a str,
        guests: i64,
        service_mode: &'a str,
        currency: Option<&'a str>,
        nonce: &'a str,
    ) -> Fut<'a, String> {
        self.create_log
            .lock()
            .expect("create log lock")
            .push((
                shift.to_owned(),
                guests,
                service_mode.to_owned(),
                currency.map(str::to_owned),
                nonce.to_owned(),
            ));
        let fail = {
            let mut errors = self.create_fail.lock().expect("create fail lock");
            if errors.is_empty() {
                None
            } else {
                Some(errors.remove(0))
            }
        };
        let id = self.create_id.clone();
        let gate = self.create_gate.clone();
        Box::pin(async move {
            if let Some(gate) = gate {
                std::future::poll_fn(|cx| gate.poll(cx)).await;
            }
            match fail {
                Some(error) => Err(error),
                None => Ok(id),
            }
        })
    }

    fn record_payment<'a>(
        &'a self,
        sale: &'a str,
        version: i64,
        method: &'a str,
        amount_minor: i64,
        reference: &'a str,
        payer_email: &'a str,
    ) -> Fut<'a, ()> {
        self.tender_log.lock().expect("tender log lock").push((
            sale.to_owned(),
            version,
            method.to_owned(),
            amount_minor,
            reference.to_owned(),
            payer_email.to_owned(),
        ));
        let fail = {
            let mut errors = self.tender_fail.lock().expect("tender fail lock");
            if errors.is_empty() {
                None
            } else {
                Some(errors.remove(0))
            }
        };
        let gate = self.tender_gate.clone();
        Box::pin(async move {
            if let Some(gate) = gate {
                std::future::poll_fn(|cx| gate.poll(cx)).await;
            }
            match fail {
                Some(error) => Err(error),
                None => Ok(()),
            }
        })
    }
}

#[test]
fn home_renders_journey_tiles() {
    let texts = render(Fake::full().port(), home);
    assert!(has(&texts, "Point of sale home"));
    assert!(has_part(&texts, "Point of sale · acme"));
    assert!(has(&texts, "Sales"));
    assert!(has(&texts, "Shifts"));
    assert!(has(&texts, "2"));
    assert!(has(&texts, "1"));
    assert!(has(&texts, "First page"));
}

#[test]
fn home_renders_zero_tiles_when_empty() {
    let texts = render(Fake::blank().port(), home);
    assert!(has(&texts, "Point of sale home"));
    assert!(has(&texts, "0"));
    assert!(has(&texts, "First page"));
    assert!(!has(&texts, "2"));
}

#[test]
fn home_renders_permission_tile_when_denied() {
    let texts = render(Fake::forbidden().port(), home);
    assert!(has(&texts, "Point of sale home"));
    assert!(has(&texts, "!"));
    assert!(has(&texts, PERMISSION_TEXT));
    assert!(!has_part(&texts, "First page"));
}

#[test]
fn sales_renders_rows_and_create_journey() {
    let texts = render(Fake::full().port(), sales);
    assert!(has(&texts, "Sales"));
    assert!(has(&texts, "New sale"));
    assert!(has(&texts, "Create sale"));
    assert!(has(&texts, "Look up receipt"));
    assert!(has(&texts, "Retail"));
    assert!(has(&texts, "Dine in"));
    assert!(has(&texts, "Takeaway"));
    assert!(has(&texts, "Counter 1"));
    assert!(has_part(&texts, "Choose the open cash session for this sale."));
    assert!(has(&texts, "S-1"));
    assert!(has(&texts, "S-2"));
    assert!(has(&texts, "123.45 THB"));
    assert!(has(&texts, "2026-12-16 · completed"));
    assert!(has(&texts, "2026-12-16 · open"));
}

#[test]
fn sales_renders_empty_state() {
    let texts = render(Fake::blank().port(), sales);
    assert!(has(&texts, "Sales"));
    assert!(has(&texts, "No sales yet"));
    assert!(has(
        &texts,
        "New sales will appear here as soon as they arrive."
    ));
    assert!(has_part(
        &texts,
        "Open a cash session before creating a sale."
    ));
}

#[test]
fn sales_renders_role_denied_create_state() {
    let texts = render(Fake::role_denied().port(), sales);
    assert!(has(
        &texts,
        "Your role cannot create sales in this workspace."
    ));
    assert!(has(&texts, "S-1"));
    assert!(has(&texts, "Create sale"));
}

#[test]
fn sales_renders_permission_state_when_forbidden() {
    let texts = render(Fake::forbidden().port(), sales);
    assert!(has(&texts, "Sales"));
    assert!(has(&texts, "No permission"));
    assert!(has(&texts, PERMISSION_TEXT));
    assert!(!has(&texts, "No sales yet"));
}

#[test]
fn kitchen_renders_queue_and_station_action() {
    let texts = render(Fake::full().port(), kitchen);
    assert!(has(&texts, "Kitchen"));
    assert!(has(&texts, "Kitchen queue"));
    assert!(has(&texts, "All stations"));
    assert!(has(&texts, "Grill"));
    assert!(has_part(&texts, "Tom Yum"));
    assert!(has(&texts, "Kitchen pending"));
    assert!(has(&texts, "Less spicy"));
    assert!(has(&texts, "Start · consume ingredients"));
    assert!(has(&texts, "Cancel / record waste"));
    assert!(has(&texts, "Refresh queue"));
}

#[test]
fn kitchen_renders_empty_state() {
    let texts = render(Fake::blank().port(), kitchen);
    assert!(has(&texts, "Kitchen queue"));
    assert!(has(&texts, "No kitchen items pending"));
    assert!(has(
        &texts,
        "New kitchen work will appear here as soon as it arrives."
    ));
}

#[test]
fn kitchen_renders_role_denied_view_only_state() {
    let texts = render(Fake::role_denied().port(), kitchen);
    assert!(has(
        &texts,
        "Your role can view the queue but cannot update kitchen items."
    ));
    assert!(has_part(&texts, "Tom Yum"));
    assert!(!has_part(&texts, "Start · consume ingredients"));
    assert!(!has_part(&texts, "Cancel / record waste"));
}

#[test]
fn kitchen_renders_permission_state_when_forbidden() {
    let texts = render(Fake::forbidden().port(), kitchen);
    assert!(has(&texts, "Kitchen"));
    assert!(has(&texts, "No permission"));
    assert!(has(&texts, PERMISSION_TEXT));
}

#[test]
fn shifts_renders_rows_and_open_journey() {
    let texts = render(Fake::full().port(), shifts);
    assert!(has(&texts, "Shifts"));
    assert!(has(&texts, "Counter 1"));
    assert!(has(&texts, "2026-12-16 · open"));
    assert!(has(&texts, "100.00"));
    assert!(has(&texts, "Open cash session"));
    assert!(has(&texts, "Opening float"));
    assert!(has(&texts, "Refresh shifts"));
}

#[test]
fn shifts_renders_empty_state() {
    let texts = render(Fake::blank().port(), shifts);
    assert!(has(&texts, "Shifts"));
    assert!(has(&texts, "No shifts yet"));
    assert!(has(
        &texts,
        "New shifts will appear here as soon as they arrive."
    ));
    assert!(has(&texts, "Open cash session"));
}

#[test]
fn shifts_renders_role_denied_view_only_state() {
    let texts = render(Fake::role_denied().port(), shifts);
    assert!(has(
        &texts,
        "Your role can view cash sessions but cannot change them."
    ));
    assert!(has(&texts, "Counter 1"));
}

#[test]
fn shifts_renders_permission_state_when_forbidden() {
    let texts = render(Fake::forbidden().port(), shifts);
    assert!(has(&texts, "Shifts"));
    assert!(has(&texts, "No permission"));
    assert!(has(&texts, PERMISSION_TEXT));
    assert!(!has(&texts, "No shifts yet"));
}

#[test]
fn ticket_renders_populated_details_and_lines() {
    let texts = render(Fake::full().port(), ticket);
    assert!(has(&texts, "Cashier ticket"));
    assert!(has(&texts, "Number"));
    assert!(has(&texts, "S-1"));
    assert!(has(&texts, "Business date"));
    assert!(has(&texts, "2026-12-16"));
    assert!(has(&texts, "Total"));
    assert!(has(&texts, "123.45 THB"));
    assert!(has(&texts, "State"));
    assert!(has(&texts, "open"));
    assert!(has(&texts, "Receipt timeline"));
    assert!(has_part(&texts, "S-1 · 2026-12-16 · open"));
    assert!(has(&texts, "Sale lines"));
    assert!(has(&texts, "Pad Thai"));
    assert!(has(&texts, "Iced Tea"));
    assert!(has(&texts, "120.00 THB"));
    assert!(has(&texts, "3.45 THB"));
    assert!(has(&texts, "Add item"));
    assert!(has(&texts, "Checkout"));
    assert!(has_part(&texts, "Paid 0.00 THB of 123.45 THB"));
    assert!(has(&texts, "Payment is incomplete."));
    assert!(has_part(&texts, "Record cash payment"));
    assert!(has(&texts, "Hold sale"));
    assert!(has(&texts, "Complete sale"));
}

#[test]
fn ticket_renders_empty_lines_state() {
    let texts = render(Fake::blank().port(), ticket);
    assert!(has(&texts, "Cashier ticket"));
    assert!(has(&texts, "S-1"));
    assert!(has(&texts, "No lines yet"));
    assert!(has(
        &texts,
        "Items added to this sale will appear here."
    ));
    assert!(has(&texts, "Add at least one item before checkout."));
    assert!(has(&texts, "Add item"));
}

#[test]
fn ticket_renders_permission_state_when_forbidden() {
    let texts = render(Fake::forbidden().port(), ticket);
    assert!(has(&texts, "Cashier ticket"));
    assert!(has(&texts, "No permission"));
    assert!(has(&texts, PERMISSION_TEXT));
    assert!(!has(&texts, "Sale lines"));
}

#[test]
fn ticket_forbidden_hides_sale_values_and_actions() {
    let texts = render(Fake::forbidden().port(), ticket);
    assert!(!has(&texts, "S-1"));
    assert!(!has(&texts, "123.45 THB"));
    assert!(!has(&texts, "Pad Thai"));
    assert!(!has(&texts, "Add line"));
    assert!(!has(&texts, "Checkout"));
    assert!(!has_part(&texts, "Record cash payment"));
    assert!(!has(&texts, "Hold sale"));
    assert!(!has(&texts, "Complete sale"));
    let texts = render(Fake::full().port(), ticket);
    assert!(has(&texts, "Add line"));
}

#[test]
fn ticket_room_charge_panel_shows_when_ready_and_suppresses_otherwise() {
    let texts = render(Fake::full().port(), ticket);
    assert!(has(&texts, "Charge a room"));
    assert!(has(&texts, "Room charge"));
    assert!(has(&texts, "Submit room charge"));
    assert!(has(&texts, "Command identifier"));
    let mut disabled = Fake::full();
    disabled
        .ticket
        .as_mut()
        .expect("ticket")
        .room_charge_enabled = false;
    let texts = render(disabled.port(), ticket);
    assert!(!has(&texts, "Charge a room"));
    assert!(!has(&texts, "Submit room charge"));
    let texts = render(Fake::role_denied().port(), ticket);
    assert!(!has(&texts, "Submit room charge"));
    let texts = render(Fake::completed().port(), ticket);
    assert!(!has(&texts, "Submit room charge"));
    let texts = render(Fake::blank().port(), ticket);
    assert!(!has(&texts, "Submit room charge"));
}

#[test]
fn ticket_renders_sign_in_state_when_unauthorized() {
    let texts = render(Fake::unauthorized().port(), ticket);
    assert!(has(&texts, "Cashier ticket"));
    assert!(has(&texts, "Sign-in required"));
    assert!(has(&texts, SIGN_IN_TEXT));
    assert!(!has(&texts, "Sale lines"));
}

#[test]
fn ticket_renders_not_found_state() {
    let texts = render(Fake::full().port(), ticket_missing);
    assert!(has(&texts, "Cashier ticket"));
    assert!(has(&texts, "Sale not found"));
    assert!(has(&texts, MISSING_TEXT));
    assert!(!has(&texts, "Sale lines"));
}

#[test]
fn sale_rec_renders_populated_ticket() {
    let texts = render(Fake::completed().port(), sale_rec);
    assert!(has(&texts, "Sale"));
    assert!(has_part(&texts, "Point of sale · acme"));
    assert!(has(&texts, "Cashier ticket"));
    assert!(has(&texts, "S-1"));
    assert!(has(&texts, "completed"));
    assert!(has(&texts, "Pad Thai"));
    assert!(has(&texts, "Sale lines"));
    assert!(has(&texts, "Completed"));
    assert!(has(&texts, "Returns"));
    assert!(has_part(&texts, "Choose the items coming back."));
}

#[test]
fn sale_rec_renders_empty_lines_state() {
    let texts = render(Fake::blank().port(), sale_rec);
    assert!(has(&texts, "Sale"));
    assert!(has(&texts, "Cashier ticket"));
    assert!(has(&texts, "No lines yet"));
    assert!(has(
        &texts,
        "Items added to this sale will appear here."
    ));
}

#[test]
fn sale_rec_renders_permission_state_when_forbidden() {
    let texts = render(Fake::forbidden().port(), sale_rec);
    assert!(has(&texts, "Sale"));
    assert!(has(&texts, "No permission"));
    assert!(has(&texts, PERMISSION_TEXT));
    assert!(!has(&texts, "Sale lines"));
}

#[test]
fn sale_rec_renders_sign_in_state_when_unauthorized() {
    let texts = render(Fake::unauthorized().port(), sale_rec);
    assert!(has(&texts, "Sale"));
    assert!(has(&texts, "Sign-in required"));
    assert!(has(&texts, SIGN_IN_TEXT));
    assert!(!has(&texts, "Sale lines"));
}

#[test]
fn sale_rec_renders_not_found_state() {
    let texts = render(Fake::full().port(), sale_rec_missing);
    assert!(has(&texts, "Sale"));
    assert!(has(&texts, "Sale not found"));
    assert!(has(&texts, MISSING_TEXT));
    assert!(!has(&texts, "Sale lines"));
}

#[test]
fn sale_rec_renders_read_only_ticket() {
    let mut fake = Fake::full();
    fake.can_sell = false;
    let texts = render(fake.port(), sale_rec);
    assert!(has(&texts, "Sale"));
    assert!(has(&texts, "Cashier ticket"));
    assert!(has(&texts, "S-1"));
    assert!(has(&texts, "Pad Thai"));
    assert!(has(&texts, "Sale lines"));
    assert!(!has(&texts, "Sale not found"));
}

#[test]
fn sale_rec_hides_ticket_from_approve_only_user() {
    let mut fake = Fake::full();
    fake.can_sell = false;
    fake.can_read = false;
    let texts = render(fake.port(), sale_rec);
    assert!(has(&texts, "Sale"));
    assert!(has(&texts, "Cashier ticket"));
    assert!(has(&texts, "Sale not found"));
    assert!(has(&texts, MISSING_TEXT));
    assert!(!has(&texts, "Sale lines"));
    assert!(!has(&texts, "S-1"));
    assert!(!has(&texts, "Pad Thai"));
}

#[test]
fn shift_rec_renders_populated_details() {
    let mut fake = Fake::full();
    fake.shifts = vec![Shift {
        id: "sh1".to_owned(),
        register_id: "r1".to_owned(),
        register_name: "Counter 1".to_owned(),
        business_date: "2026-12-16".to_owned(),
        state: "closed".to_owned(),
        opening_minor: 10_000,
        counted_minor: Some(9_900),
        expected_minor: Some(10_000),
        variance_minor: Some(-100),
        tender_totals: Vec::new(),
        cash_expected_minor: None,
        version: 2,
    }];
    let texts = render(fake.port(), shift_rec);
    assert!(has(&texts, "Shift"));
    assert!(has_part(&texts, "Point of sale · acme"));
    assert!(has(&texts, "Register"));
    assert!(has(&texts, "Counter 1"));
    assert!(has(&texts, "Business date"));
    assert!(has(&texts, "2026-12-16"));
    assert!(has(&texts, "State"));
    assert!(has(&texts, "closed"));
    assert!(has(&texts, "Opening"));
    assert!(has(&texts, "Counted"));
    assert!(has(&texts, "99.00"));
    assert!(has(&texts, "Expected"));
    assert!(has(&texts, "100.00"));
    assert!(has(&texts, "Variance"));
    assert!(has(&texts, "-1.00"));
}

#[test]
fn shift_rec_renders_dashes_when_counts_missing() {
    let texts = render(Fake::full().port(), shift_rec);
    assert!(has(&texts, "Shift"));
    assert!(has(&texts, "Counter 1"));
    assert!(has(&texts, "open"));
    assert!(has(&texts, "100.00"));
    assert!(has(&texts, "—"));
}

#[test]
fn shift_rec_renders_permission_state_when_forbidden() {
    let texts = render(Fake::forbidden().port(), shift_rec);
    assert!(has(&texts, "Shift"));
    assert!(has(&texts, "No permission"));
    assert!(has(&texts, PERMISSION_TEXT));
    assert!(!has(&texts, "Counter 1"));
}

#[test]
fn shift_rec_renders_sign_in_state_when_unauthorized() {
    let texts = render(Fake::unauthorized().port(), shift_rec);
    assert!(has(&texts, "Shift"));
    assert!(has(&texts, "Sign-in required"));
    assert!(has(&texts, SIGN_IN_TEXT));
    assert!(!has(&texts, "Counter 1"));
}

#[test]
fn shift_rec_renders_not_found_state() {
    let texts = render(Fake::full().port(), shift_rec_missing);
    assert!(has(&texts, "Shift"));
    assert!(has(&texts, "Shift not found"));
    assert!(has(&texts, MISSING_TEXT));
    assert!(!has(&texts, "Counter 1"));
}

#[test]
fn history_renders_completed_rows_only() {
    let texts = render(Fake::full().port(), history);
    assert!(has(&texts, "History"));
    assert!(has(&texts, "Completed sales"));
    assert!(has(&texts, "Look up receipt"));
    assert!(has(&texts, "S-1"));
    assert!(has(&texts, "123.45 THB"));
    assert!(has(&texts, "2026-12-16 · completed"));
    assert!(!has(&texts, "S-2"));
    assert!(!has(&texts, "No completed sales yet"));
}

#[test]
fn history_renders_empty_state_when_no_completed_sales() {
    let texts = render(Fake::blank().port(), history);
    assert!(has(&texts, "History"));
    assert!(has(&texts, "Completed sales"));
    assert!(has(&texts, "No completed sales yet"));
    assert!(has(
        &texts,
        "Completed receipts will appear here as soon as they arrive."
    ));
    assert!(!has(&texts, "S-1"));
}

#[test]
fn history_renders_permission_state_when_forbidden() {
    let texts = render(Fake::forbidden().port(), history);
    assert!(has(&texts, "History"));
    assert!(has(&texts, "Completed sales"));
    assert!(has(&texts, "No permission"));
    assert!(has(&texts, PERMISSION_TEXT));
    assert!(!has(&texts, "No completed sales yet"));
}

#[test]
fn history_renders_sign_in_state_when_unauthorized() {
    let texts = render(Fake::unauthorized().port(), history);
    assert!(has(&texts, "History"));
    assert!(has(&texts, "Sign-in required"));
    assert!(has(&texts, SIGN_IN_TEXT));
    assert!(!has(&texts, "No completed sales yet"));
}

#[test]
fn history_renders_not_found_error_state() {
    let texts = render(Fake::not_found().port(), history);
    assert!(has(&texts, "History"));
    assert!(has(&texts, NOT_FOUND_TEXT));
    assert!(!has(&texts, "No completed sales yet"));
}

#[test]
fn history_record_clears_after_wrong_tenant_switch_denial() {
    let mut old = Fake::full();
    old.stamp = "acme\u{1f}u-old".to_owned();
    let mut new = Fake::forbidden();
    new.stamp = "northstar\u{1f}u-new".to_owned();
    let mut live = Live::start_switch_with(old.port(), new.port(), history_switch_root);
    let shown = live.tree.text_of(0);
    assert!(shown.contains("Point of sale · acme"));
    assert!(shown.contains("History"));
    assert!(shown.contains("S-1"));
    assert!(shown.contains("123.45 THB"));
    assert!(!shown.contains("S-2"));
    assert!(!shown.contains("No permission"));
    live.click(&["S-1", "123.45 THB"]);
    let shown = live.tree.text_of(0);
    assert!(shown.contains("Cashier ticket"));
    assert!(shown.contains("Pad Thai"));
    assert!(shown.contains("Sale lines"));
    live.switch();
    let shown = live.tree.text_of(0);
    assert!(shown.contains("Point of sale · northstar"));
    assert!(shown.contains("History"));
    assert!(shown.contains("No permission"));
    assert!(shown.contains(PERMISSION_TEXT));
    assert!(!shown.contains("S-1"));
    assert!(!shown.contains("123.45 THB"));
    assert!(!shown.contains("Cashier ticket"));
    assert!(!shown.contains("Pad Thai"));
    assert!(!shown.contains("Sale lines"));
}

#[test]
fn history_ticket_clears_after_list_denied_switch_and_recovers_on_retry() {
    let mut old = Fake::full();
    old.stamp = "acme\u{1f}u-old".to_owned();
    let mut new = Fake::full();
    new.stamp = "northstar\u{1f}u-new".to_owned();
    let sales_fail = new.sales_fail.clone();
    *sales_fail.lock().expect("sales fail lock") = Some(PosError::Forbidden);
    let mut live = Live::start_switch_with(old.port(), new.port(), history_switch_root);
    let shown = live.tree.text_of(0);
    assert!(shown.contains("Point of sale · acme"));
    assert!(shown.contains("History"));
    assert!(shown.contains("S-1"));
    assert!(!shown.contains("No permission"));
    live.click(&["S-1", "123.45 THB"]);
    let shown = live.tree.text_of(0);
    assert!(shown.contains("Cashier ticket"));
    assert!(shown.contains("Pad Thai"));
    assert!(shown.contains("Sale lines"));
    live.switch();
    let shown = live.tree.text_of(0);
    assert!(shown.contains("Point of sale · northstar"));
    assert!(shown.contains("History"));
    assert!(shown.contains("No permission"));
    assert!(shown.contains(PERMISSION_TEXT));
    assert!(!shown.contains("S-1"));
    assert!(!shown.contains("123.45 THB"));
    assert!(!shown.contains("Cashier ticket"));
    assert!(!shown.contains("Pad Thai"));
    assert!(!shown.contains("Sale lines"));
    *sales_fail.lock().expect("sales fail lock") = None;
    live.click(&["Try again"]);
    let shown = live.tree.text_of(0);
    assert!(shown.contains("S-1"));
    assert!(shown.contains("123.45 THB"));
    assert!(!shown.contains("No permission"));
    live.click(&["S-1", "123.45 THB"]);
    let shown = live.tree.text_of(0);
    assert!(shown.contains("Cashier ticket"));
    assert!(shown.contains("Pad Thai"));
    assert!(shown.contains("Sale lines"));
}

#[test]
fn receipt_renders_allowed_record_and_rejects_wrong_id_and_section() {
    for root in [receipt_rec, front_receipt] {
        let texts = render(Fake::full().port(), root);
        assert!(has(&texts, "Receipt"));
        assert!(has_part(&texts, "Point of sale · acme"));
        assert!(has(&texts, "Acme Co"));
        assert!(has_part(&texts, "Counter 1 · S-1 · 2026-12-16"));
        assert!(has_part(&texts, "Pad Thai × 2 · 120.00 THB"));
        assert!(has_part(&texts, "Discount · 0.00 THB"));
        assert!(has_part(&texts, "Subtotal · 120.00 THB"));
        assert!(has_part(&texts, "Tax · 3.45 THB"));
        assert!(has_part(&texts, "Total · 123.45 THB"));
        assert!(has_part(&texts, "Cash · 123.45 THB"));
        assert!(has_part(&texts, "Tendered · 130.00 THB · Change · 6.55 THB"));
        assert!(has(&texts, "This document is not a tax invoice"));
        assert!(!has(&texts, MISSING_TEXT));
    }
    let texts = render(Fake::full().port(), receipt_rec_missing);
    assert!(has(&texts, "Receipt"));
    assert!(has(&texts, MISSING_TEXT));
    assert!(!has(&texts, "Acme Co"));
    assert!(!has_part(&texts, "Pad Thai"));
    assert!(!has_part(&texts, "Total ·"));
    let texts = render(Fake::full().port(), front_receipt_missing);
    assert!(has(&texts, "Receipt"));
    assert!(has(&texts, MISSING_TEXT));
    assert!(!has(&texts, "Acme Co"));
    assert!(!has_part(&texts, "Pad Thai"));
    assert!(!has_part(&texts, "Total ·"));
    let texts = render(Fake::full().port(), front_receipt_bad_section);
    assert!(has(&texts, "Front-desk record"));
    assert!(has(&texts, MISSING_TEXT));
    assert!(!has(&texts, "Acme Co"));
    assert!(!has_part(&texts, "Pad Thai"));
    let texts = render(Fake::forbidden().port(), receipt_rec);
    assert!(has(&texts, "Receipt"));
    assert!(has(&texts, "No permission"));
    assert!(has(&texts, PERMISSION_TEXT));
    assert!(!has(&texts, "Acme Co"));
    assert!(!has_part(&texts, "Pad Thai"));
}

#[test]
fn receipt_clears_after_wrong_tenant_switch_denial() {
    let mut old = Fake::full();
    old.stamp = "acme\u{1f}u-old".to_owned();
    let mut new = Fake::forbidden();
    new.stamp = "northstar\u{1f}u-new".to_owned();
    let mut live = Live::start_switch_with(old.port(), new.port(), receipt_switch_root);
    let shown = live.tree.text_of(0);
    assert!(shown.contains("Point of sale · acme"));
    assert!(shown.contains("Receipt"));
    assert!(shown.contains("Acme Co"));
    assert!(shown.contains("S-1"));
    assert!(shown.contains("Total · 123.45 THB"));
    assert!(!shown.contains("No permission"));
    live.switch();
    let shown = live.tree.text_of(0);
    assert!(shown.contains("Point of sale · northstar"));
    assert!(shown.contains("Receipt"));
    assert!(shown.contains("No permission"));
    assert!(shown.contains(PERMISSION_TEXT));
    assert!(!shown.contains("Acme Co"));
    assert!(!shown.contains("S-1"));
    assert!(!shown.contains("Pad Thai"));
    assert!(!shown.contains("Total ·"));
}

#[test]
fn receipt_rec_renders_sign_in_state_when_unauthorized() {
    let texts = render(Fake::unauthorized().port(), receipt_rec);
    assert!(has(&texts, "Receipt"));
    assert!(has(&texts, "Sign-in required"));
    assert!(has(&texts, SIGN_IN_TEXT));
    assert!(!has(&texts, "Acme Co"));
    assert!(!has_part(&texts, "Pad Thai"));
    assert!(!has_part(&texts, "Total ·"));
}

#[test]
fn receipt_rec_renders_not_found_error_state() {
    let texts = render(Fake::not_found().port(), receipt_rec);
    assert!(has(&texts, "Receipt"));
    assert!(has(&texts, NOT_FOUND_TEXT));
    assert!(!has(&texts, "Acme Co"));
    assert!(!has_part(&texts, "Pad Thai"));
    assert!(!has_part(&texts, "Total ·"));
}

struct El {
    tag: String,
    text: String,
    attrs: Vec<(String, String)>,
    on: Vec<String>,
    kids: Vec<usize>,
    parent: Option<usize>,
}

impl El {
    fn blank(tag: &str) -> Self {
        Self {
            tag: tag.to_owned(),
            text: String::new(),
            attrs: Vec::new(),
            on: Vec::new(),
            kids: Vec::new(),
            parent: None,
        }
    }
}

struct Tree {
    els: Vec<El>,
    by_id: HashMap<usize, usize>,
    stack: Vec<usize>,
}

impl Tree {
    fn new() -> Self {
        Self {
            els: vec![El::blank("#root")],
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
        let copy = El {
            tag: src.tag.clone(),
            text: src.text.clone(),
            attrs: src.attrs.clone(),
            on: src.on.clone(),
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
                Mutation::CreateElement { tag, .. } => {
                    let at = self.els.len();
                    self.els.push(El::blank(&tag));
                    self.stack.push(at);
                }
                Mutation::CreateText { value } => {
                    let at = self.els.len();
                    let mut el = El::blank("");
                    el.text = value;
                    self.els.push(el);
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
                        let at = self
                            .els[parent]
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
                        let at = self
                            .els[parent]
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
                        let at = self
                            .els[parent]
                            .kids
                            .iter()
                            .position(|kid| *kid == anchor)
                            .expect("insert anchor");
                        self.insert(parent, at, &items);
                    }
                }
                Mutation::SetAttribute { name, value, .. } => {
                    let node = self.top();
                    let text = match value {
                        AttributeValue::Text(found) => Some(found),
                        AttributeValue::Int(found) => Some(found.to_string()),
                        AttributeValue::Float(found) => Some(found.to_string()),
                        AttributeValue::Bool(found) => Some(found.to_string()),
                        AttributeValue::None | AttributeValue::Any(_) | AttributeValue::Listener(_) => None,
                    };
                    self.els[node].attrs.retain(|(key, _)| *key != name);
                    if let Some(text) = text {
                        self.els[node].attrs.push((name, text));
                    }
                }
                Mutation::SetText { value } => {
                    let node = self.top();
                    self.els[node].text = value;
                    let kids = std::mem::take(&mut self.els[node].kids);
                    for kid in kids {
                        self.els[kid].parent = None;
                    }
                }
                Mutation::NewEventListener { name } => {
                    let node = self.top();
                    if !self.els[node].on.contains(&name) {
                        self.els[node].on.push(name);
                    }
                }
                Mutation::RemoveEventListener { name } => {
                    let node = self.top();
                    self.els[node].on.retain(|on| *on != name);
                }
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

    fn attr(&self, idx: usize, name: &str) -> Option<&str> {
        self.els[idx]
            .attrs
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    fn id_of(&self, idx: usize) -> Option<ElementId> {
        self.by_id
            .iter()
            .find(|(_, node)| **node == idx)
            .map(|(raw, _)| ElementId::from_raw(*raw))
    }
}

fn live_els(tree: &Tree) -> Vec<usize> {
    fn walk(tree: &Tree, idx: usize, out: &mut Vec<usize>) {
        out.push(idx);
        for kid in tree.els[idx].kids.clone() {
            walk(tree, kid, out);
        }
    }
    let mut out = Vec::new();
    walk(tree, 0, &mut out);
    out
}

fn button_at(tree: &Tree, needles: &[&str]) -> usize {
    live_els(tree)
        .into_iter()
        .find(|idx| {
            tree.els[*idx].tag == "button"
                && needles
                    .iter()
                    .all(|needle| tree.text_of(*idx).contains(needle))
        })
        .expect("button not found")
}

fn button_id(tree: &Tree, needles: &[&str]) -> ElementId {
    tree.id_of(button_at(tree, needles))
        .expect("button element id")
}

fn button_disabled(tree: &Tree, needles: &[&str]) -> bool {
    tree.attr(button_at(tree, needles), "disabled") == Some("true")
}

fn input_disabled(tree: &Tree, label: &str) -> bool {
    let idx = live_els(tree)
        .into_iter()
        .find(|idx| {
            tree.els[*idx].tag == "input" && tree.attr(*idx, "aria-label") == Some(label)
        })
        .expect("input not found");
    tree.attr(idx, "disabled") == Some("true")
}

struct Text {
    value: String,
}

impl HasFileData for Text {
    fn files(&self) -> Vec<FileData> {
        Vec::new()
    }
}

impl HasFormData for Text {
    fn value(&self) -> String {
        self.value.clone()
    }

    fn valid(&self) -> bool {
        true
    }

    fn values(&self) -> Vec<(String, FormValue)> {
        vec![("value".to_owned(), FormValue::Text(self.value.clone()))]
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct ClickData;

impl InteractionLocation for ClickData {
    fn client_coordinates(&self) -> ClientPoint {
        ClientPoint::new(0.0, 0.0)
    }

    fn screen_coordinates(&self) -> ScreenPoint {
        ScreenPoint::new(0.0, 0.0)
    }

    fn page_coordinates(&self) -> PagePoint {
        PagePoint::new(0.0, 0.0)
    }
}

impl InteractionElementOffset for ClickData {
    fn element_coordinates(&self) -> ElementPoint {
        ElementPoint::new(0.0, 0.0)
    }
}

impl ModifiersInteraction for ClickData {
    fn modifiers(&self) -> Modifiers {
        Modifiers::empty()
    }
}

impl PointerInteraction for ClickData {
    fn trigger_button(&self) -> Option<MouseButton> {
        Some(MouseButton::Primary)
    }

    fn held_buttons(&self) -> MouseButtonSet {
        MouseButtonSet::new()
    }
}

impl HasMouseData for ClickData {
    fn as_any(&self) -> &dyn Any {
        self
    }
}

struct TestConverter;

impl HtmlEventConverter for TestConverter {
    fn convert_animation_data(&self, _event: &PlatformEventData) -> AnimationData {
        panic!("unsupported test event conversion")
    }

    fn convert_before_input_data(&self, _event: &PlatformEventData) -> BeforeInputData {
        panic!("unsupported test event conversion")
    }

    fn convert_cancel_data(&self, _event: &PlatformEventData) -> CancelData {
        panic!("unsupported test event conversion")
    }

    fn convert_clipboard_data(&self, _event: &PlatformEventData) -> ClipboardData {
        panic!("unsupported test event conversion")
    }

    fn convert_composition_data(&self, _event: &PlatformEventData) -> CompositionData {
        panic!("unsupported test event conversion")
    }

    fn convert_drag_data(&self, _event: &PlatformEventData) -> DragData {
        panic!("unsupported test event conversion")
    }

    fn convert_focus_data(&self, _event: &PlatformEventData) -> FocusData {
        panic!("unsupported test event conversion")
    }

    fn convert_form_data(&self, event: &PlatformEventData) -> FormData {
        let data = event.downcast::<Text>().expect("test text events carry text");
        FormData::new(Text {
            value: data.value.clone(),
        })
    }

    fn convert_image_data(&self, _event: &PlatformEventData) -> ImageData {
        panic!("unsupported test event conversion")
    }

    fn convert_keyboard_data(&self, _event: &PlatformEventData) -> KeyboardData {
        panic!("unsupported test event conversion")
    }

    fn convert_media_data(&self, _event: &PlatformEventData) -> MediaData {
        panic!("unsupported test event conversion")
    }

    fn convert_mounted_data(&self, _event: &PlatformEventData) -> MountedData {
        panic!("unsupported test event conversion")
    }

    fn convert_mouse_data(&self, event: &PlatformEventData) -> MouseData {
        event
            .downcast::<MouseData>()
            .expect("test clicks carry mouse data");
        MouseData::new(ClickData)
    }

    fn convert_pointer_data(&self, _event: &PlatformEventData) -> PointerData {
        panic!("unsupported test event conversion")
    }

    fn convert_resize_data(&self, _event: &PlatformEventData) -> ResizeData {
        panic!("unsupported test event conversion")
    }

    fn convert_scroll_data(&self, _event: &PlatformEventData) -> ScrollData {
        panic!("unsupported test event conversion")
    }

    fn convert_selection_data(&self, _event: &PlatformEventData) -> SelectionData {
        panic!("unsupported test event conversion")
    }

    fn convert_toggle_data(&self, _event: &PlatformEventData) -> ToggleData {
        panic!("unsupported test event conversion")
    }

    fn convert_touch_data(&self, _event: &PlatformEventData) -> TouchData {
        panic!("unsupported test event conversion")
    }

    fn convert_transition_data(&self, _event: &PlatformEventData) -> TransitionData {
        panic!("unsupported test event conversion")
    }

    fn convert_visible_data(&self, _event: &PlatformEventData) -> VisibleData {
        panic!("unsupported test event conversion")
    }

    fn convert_wheel_data(&self, _event: &PlatformEventData) -> WheelData {
        panic!("unsupported test event conversion")
    }
}

fn install_converter() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| set_event_converter(Box::new(TestConverter)));
}

#[derive(Clone)]
struct SwitchPort(Arc<dyn PosPort>);

impl PartialEq for SwitchPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone)]
struct SwitchProps {
    first: SwitchPort,
    second: SwitchPort,
    gate: Arc<AtomicBool>,
}

impl PartialEq for SwitchProps {
    fn eq(&self, other: &Self) -> bool {
        self.first == other.first
            && self.second == other.second
            && Arc::ptr_eq(&self.gate, &other.gate)
    }
}

fn sales_switch_root(props: SwitchProps) -> Element {
    let port = if props.gate.load(Ordering::Relaxed) {
        props.second.0.clone()
    } else {
        props.first.0.clone()
    };
    SaleList(port, "acme".to_owned())
}

fn home_switch_root(props: SwitchProps) -> Element {
    let port = if props.gate.load(Ordering::Relaxed) {
        props.second.0.clone()
    } else {
        props.first.0.clone()
    };
    PosHome(port, "acme".to_owned())
}

fn report_switch_root(props: SwitchProps) -> Element {
    let (port, slug) = if props.gate.load(Ordering::Relaxed) {
        (props.second.0.clone(), "northstar")
    } else {
        (props.first.0.clone(), "acme")
    };
    DayReportRecord(port, slug.to_owned(), "dc1".to_owned(), String::new())
}

fn ticket_switch_root(props: SwitchProps) -> Element {
    let port = if props.gate.load(Ordering::Relaxed) {
        props.second.0.clone()
    } else {
        props.first.0.clone()
    };
    CashTicket(port, "s1".to_owned())
}

fn receipt_switch_root(props: SwitchProps) -> Element {
    let (port, slug) = if props.gate.load(Ordering::Relaxed) {
        (props.second.0.clone(), "northstar")
    } else {
        (props.first.0.clone(), "acme")
    };
    ReceiptRecord(port, slug.to_owned(), "s1".to_owned())
}

fn shift_switch_root(props: SwitchProps) -> Element {
    let (port, slug) = if props.gate.load(Ordering::Relaxed) {
        (props.second.0.clone(), "northstar")
    } else {
        (props.first.0.clone(), "acme")
    };
    ShiftRecord(port, slug.to_owned(), "sh1".to_owned())
}

fn front_sale_switch_root(props: SwitchProps) -> Element {
    let (port, slug) = if props.gate.load(Ordering::Relaxed) {
        (props.second.0.clone(), "northstar")
    } else {
        (props.first.0.clone(), "acme")
    };
    FrontDeskRecord(
        port,
        slug.to_owned(),
        "pos_sale".to_owned(),
        "s1".to_owned(),
        "overview".to_owned(),
    )
}

fn history_switch_root(props: SwitchProps) -> Element {
    let (port, slug) = if props.gate.load(Ordering::Relaxed) {
        (props.second.0.clone(), "northstar")
    } else {
        (props.first.0.clone(), "acme")
    };
    HistoryList(port, slug.to_owned())
}

struct Live {
    dom: VirtualDom,
    tree: Tree,
    texts: Vec<String>,
    gate: Option<Arc<AtomicBool>>,
}

impl Live {
    fn start(port: Arc<dyn PosPort>, root: fn(Arc<dyn PosPort>) -> Element) -> Self {
        install_converter();
        let mut live = Self {
            dom: VirtualDom::new_with_props(root, port),
            tree: Tree::new(),
            texts: Vec::new(),
            gate: None,
        };
        let mutations = live.dom.rebuild_to_vec();
        live.collect(&mutations);
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn start_switch(first: Arc<dyn PosPort>, second: Arc<dyn PosPort>) -> Self {
        Self::start_switch_with(first, second, sales_switch_root)
    }

    fn start_report_switch(first: Arc<dyn PosPort>, second: Arc<dyn PosPort>) -> Self {
        Self::start_switch_with(first, second, report_switch_root)
    }

    fn start_switch_with(
        first: Arc<dyn PosPort>,
        second: Arc<dyn PosPort>,
        root: fn(SwitchProps) -> Element,
    ) -> Self {
        install_converter();
        let gate = Arc::new(AtomicBool::new(false));
        let props = SwitchProps {
            first: SwitchPort(first),
            second: SwitchPort(second),
            gate: gate.clone(),
        };
        let mut live = Self {
            dom: VirtualDom::new_with_props(root, props),
            tree: Tree::new(),
            texts: Vec::new(),
            gate: Some(gate),
        };
        let mutations = live.dom.rebuild_to_vec();
        live.collect(&mutations);
        live.tree.apply(mutations);
        live.settle();
        live
    }

    fn switch(&mut self) {
        if let Some(gate) = &self.gate {
            gate.store(true, Ordering::Relaxed);
        }
        self.dom.mark_all_dirty();
        self.settle();
    }

    fn collect(&mut self, mutations: &Mutations) {
        for edit in &mutations.edits {
            match edit {
                Mutation::CreateText { value } | Mutation::SetText { value } => {
                    self.texts.push(value.clone());
                }
                Mutation::SetAttribute {
                    value: AttributeValue::Text(value),
                    ..
                } => self.texts.push(value.clone()),
                Mutation::SetAttribute {
                    value: AttributeValue::Int(value),
                    ..
                } => self.texts.push(value.to_string()),
                _ => {}
            }
        }
    }

    fn settle(&mut self) {
        for _ in 0..64 {
            self.dom.process_events();
            let mutations = self.dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            self.collect(&mutations);
            self.tree.apply(mutations);
            if done {
                break;
            }
        }
    }

    fn click(&mut self, needles: &[&str]) {
        let id = button_id(&self.tree, needles);
        let event = Event::new(
            Rc::new(PlatformEventData::new(Box::new(MouseData::new(
                ClickData,
            )))) as Rc<dyn Any>,
            true,
        );
        self.dom
            .runtime()
            .handle_event_for_target(RenderTargetId::ROOT, "click", event, id);
        self.settle();
    }

    fn guests(&mut self, value: &str) {
        let field = live_els(&self.tree)
            .into_iter()
            .find(|i| self.tree.attr(*i, "aria-label") == Some("Guests"))
            .expect("guest count input");
        let id = self.tree.id_of(field).expect("guest field element");
        let event = Event::new(
            Rc::new(PlatformEventData::new(Box::new(Text { value: value.to_owned() }))) as Rc<dyn Any>,
            true,
        );
        self.dom.runtime().handle_event_for_target(RenderTargetId::ROOT, "input", event, id);
        self.settle();
    }

    fn click_shift(&mut self) {
        self.click(&["Counter 1", "2026-12-16"]);
    }
}

#[test]
fn sales_create_click_success_unlocks_after_receipt() {
    let fake = Fake::full();
    let log = fake.create_log.clone();
    let mut live = Live::start(fake.port(), sales);
    assert!(button_disabled(&live.tree, &["Create sale"]));
    live.click_shift();
    assert!(!button_disabled(&live.tree, &["Create sale"]));
    live.click(&["Create sale"]);
    let calls = log.lock().expect("create log lock").clone();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "sh1");
    assert_eq!(calls[0].1, 1);
    assert_eq!(calls[0].2, "retail");
    assert_eq!(calls[0].3, None);
    assert!(!calls[0].4.is_empty());
    assert!(has(&live.texts, "Sale created."));
    assert!(!button_disabled(&live.tree, &["Create sale"]));
    assert!(!input_disabled(&live.tree, "Guests"));
}

#[test]
fn sales_create_validation_failure_unlocks() {
    let fake = Fake::full();
    let log = fake.create_log.clone();
    fake.create_fail
        .lock()
        .expect("create fail lock")
        .push(PosError::Invalid("Sale guests are out of range.".to_owned()));
    let mut live = Live::start(fake.port(), sales);
    live.click_shift();
    live.click(&["Create sale"]);
    let calls = log.lock().expect("create log lock").clone();
    assert_eq!(calls.len(), 1);
    assert!(has(&live.texts, "Sale guests are out of range."));
    assert!(!button_disabled(&live.tree, &["Create sale"]));
    assert!(!input_disabled(&live.tree, "Guests"));
    assert!(!input_disabled(&live.tree, "Currency"));
}

#[test]
fn sales_create_forbidden_unlocks_with_permission_text() {
    let fake = Fake::full();
    let log = fake.create_log.clone();
    fake.create_fail
        .lock()
        .expect("create fail lock")
        .push(PosError::Forbidden);
    let mut live = Live::start(fake.port(), sales);
    live.click_shift();
    live.click(&["Create sale"]);
    let calls = log.lock().expect("create log lock").clone();
    assert_eq!(calls.len(), 1);
    assert!(has(&live.texts, "No permission"));
    assert!(has(&live.texts, PERMISSION_TEXT));
    assert!(!button_disabled(&live.tree, &["Create sale"]));
    assert!(!input_disabled(&live.tree, "Guests"));
}

#[test]
fn sales_create_lost_response_locks_then_retry_reuses_nonce() {
    let fake = Fake::full();
    let log = fake.create_log.clone();
    fake.create_fail
        .lock()
        .expect("create fail lock")
        .push(PosError::Unavailable("connection lost".to_owned()));
    let mut live = Live::start(fake.port(), sales);
    live.click_shift();
    live.click(&["Create sale"]);
    let calls = log.lock().expect("create log lock").clone();
    assert_eq!(calls.len(), 1);
    assert!(has_part(
        &live.texts,
        "The connection broke before an answer arrived."
    ));
    assert!(button_disabled(&live.tree, &["Create sale"]));
    assert!(button_disabled(&live.tree, &["Counter 1", "2026-12-16"]));
    assert!(button_disabled(&live.tree, &["Retail"]));
    assert!(input_disabled(&live.tree, "Guests"));
    assert!(input_disabled(&live.tree, "Currency"));
    live.click(&["Try again"]);
    let calls = log.lock().expect("create log lock").clone();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0], calls[1]);
    assert!(has(&live.texts, "Sale created."));
    assert!(!button_disabled(&live.tree, &["Create sale"]));
    assert!(!input_disabled(&live.tree, "Guests"));
}

#[test]
fn pos_windows_keep_cart_and_sale_draft_when_another_company_opens() {
    let mut first = Fake::full();
    first.stamp = "acme/company-a/branch-a/cashier".into();
    let log = first.create_log.clone();
    let mut second = Fake::full();
    second.stamp = first.stamp.clone();
    let mut third = Fake::blank();
    third.stamp = "northstar/company-b/branch-b/cashier".into();
    let foreign = third.create_log.clone();
    let mut a = Live::start(first.port(), sales);
    let mut b = Live::start_switch(second.port(), third.port());
    for window in [&mut a, &mut b] {
        window.click_shift();
        window.click(&["S-1", "123.45 THB"]);
        assert!(window.tree.text_of(0).contains("Pad Thai"));
        assert!(!button_disabled(&window.tree, &["Create sale"]));
    }
    a.guests("4");
    b.guests("9");
    let before = a.tree.text_of(0);
    b.switch();
    a.dom.mark_all_dirty();
    a.settle();
    assert!(!b.tree.text_of(0).contains("Pad Thai"));
    assert_eq!(a.tree.text_of(0), before);
    a.click(&["Create sale"]);
    assert_eq!(log.lock().unwrap()[0].0, "sh1");
    assert_eq!(log.lock().unwrap()[0].1, 4);
    assert!(foreign.lock().unwrap().is_empty());
}

#[test]
fn sales_row_ticket_clears_after_revoked_shifts_reload() {
    let fake = Fake::full();
    let log = fake.create_log.clone();
    let shifts_fail = fake.shifts_fail.clone();
    let mut live = Live::start(fake.port(), sales);
    assert!(button_disabled(&live.tree, &["Create sale"]));
    live.click_shift();
    assert!(!button_disabled(&live.tree, &["Create sale"]));
    live.click(&["Create sale"]);
    let calls = log.lock().expect("create log lock").clone();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "sh1");
    assert_eq!(calls[0].1, 1);
    assert_eq!(calls[0].2, "retail");
    assert_eq!(calls[0].3, None);
    assert!(!calls[0].4.is_empty());
    assert!(has(&live.texts, "Sale created."));
    live.click(&["S-1", "123.45 THB"]);
    let shown = live.tree.text_of(0);
    assert!(shown.contains("Cashier ticket"));
    assert!(shown.contains("Pad Thai"));
    assert!(shown.contains("Sale lines"));
    *shifts_fail.lock().expect("shifts fail lock") = Some(PosError::Forbidden);
    live.click(&["Reload sales"]);
    let shown = live.tree.text_of(0);
    assert!(shown.contains("No permission"));
    assert!(shown.contains(PERMISSION_TEXT));
    assert!(shown.contains("S-1"));
    assert!(!shown.contains("Cashier ticket"));
    assert!(!shown.contains("Pad Thai"));
    assert!(!shown.contains("Sale lines"));
    let calls = log.lock().expect("create log lock").clone();
    assert_eq!(calls.len(), 1);
}

#[test]
fn sales_row_ticket_clears_after_list_denied_reload_and_recovers() {
    let fake = Fake::full();
    let sales_fail = fake.sales_fail.clone();
    let mut live = Live::start(fake.port(), sales);
    live.click_shift();
    live.click(&["Create sale"]);
    assert!(has(&live.texts, "Sale created."));
    live.click(&["S-1", "123.45 THB"]);
    let shown = live.tree.text_of(0);
    assert!(shown.contains("Cashier ticket"));
    assert!(shown.contains("Pad Thai"));
    assert!(shown.contains("Sale lines"));
    *sales_fail.lock().expect("sales fail lock") = Some(PosError::Forbidden);
    live.click(&["Reload sales"]);
    let shown = live.tree.text_of(0);
    assert!(shown.contains("No permission"));
    assert!(shown.contains(PERMISSION_TEXT));
    assert!(!shown.contains("S-1"));
    assert!(!shown.contains("123.45 THB"));
    assert!(!shown.contains("Cashier ticket"));
    assert!(!shown.contains("Pad Thai"));
    assert!(!shown.contains("Sale lines"));
    *sales_fail.lock().expect("sales fail lock") = None;
    live.click(&["Try again"]);
    let shown = live.tree.text_of(0);
    assert!(shown.contains("S-1"));
    assert!(shown.contains("Cashier ticket"));
    assert!(shown.contains("Pad Thai"));
    assert!(shown.contains("Sale lines"));
    assert!(!shown.contains("No permission"));
}

#[test]
fn day_close_renders_form_and_unavailable_closes() {
    let texts = render(Fake::blank().port(), day_close);
    assert!(has(&texts, "Day close"));
    assert!(has(&texts, "Day report"));
    assert!(has(&texts, "Load day report"));
    assert!(has(&texts, "Day closes are unavailable in this port."));
}

#[test]
fn day_close_renders_allowed_recent_close() {
    let texts = render(Fake::full().port(), day_close);
    assert!(has(&texts, "Day close"));
    assert!(has(&texts, "Day report"));
    assert!(has_part(&texts, "2026-12-17 · bkk-old"));
    assert!(has_part(&texts, "old-preparer"));
    assert!(!has(&texts, "Day closes are unavailable in this port."));
    assert!(!has(&texts, "No day closes yet"));
}

struct ReadyStub;

impl PosPort for ReadyStub {
    fn list_sales<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, SalePage> {
        Box::pin(async move { Err(PosError::Unavailable("sales unavailable".to_owned())) })
    }

    fn get_sale<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Sale>> {
        Box::pin(async move { Err(PosError::Unavailable("sale unavailable".to_owned())) })
    }

    fn get_shift<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Shift>> {
        Box::pin(async move { Err(PosError::Unavailable("shift unavailable".to_owned())) })
    }

    fn get_ops<'a>(&'a self) -> Fut<'a, OpsPage> {
        Box::pin(async move {
            Ok(OpsPage {
                company_id: "co1".to_owned(),
                enabled: true,
                cashier_discount_bps: 0,
                schedules_json: "{}".to_owned(),
                policy_json: "{}".to_owned(),
                version: 1,
                can_configure: true,
                can_accounting: true,
            })
        })
    }

    fn list_shifts<'a>(&'a self) -> Fut<'a, ShiftPage> {
        Box::pin(async move {
            Ok(ShiftPage {
                items: vec![Shift {
                    id: "sh1".to_owned(),
                    register_id: "r1".to_owned(),
                    register_name: "Counter 1".to_owned(),
                    business_date: "2026-12-16".to_owned(),
                    state: "open".to_owned(),
                    opening_minor: 10_000,
                    counted_minor: None,
                    expected_minor: None,
                    variance_minor: None,
                    tender_totals: Vec::new(),
                    cash_expected_minor: None,
                    version: 1,
                }],
                next_cursor: None,
                registers: Vec::new(),
                movements: Vec::new(),
                can_sell: true,
                can_approve: true,
            })
        })
    }
}

#[test]
fn readiness_settings_failure_blocks_ready_and_surfaces_error() {
    let texts = render(Arc::new(ReadyStub), readiness);
    assert!(has(
        &texts,
        "POS settings are unavailable in this port."
    ));
    assert!(!has(&texts, "Ready"));
}

#[test]
fn sales_create_pending_and_uncertain_repeats_keep_single_intent() {
    let gate = Gate::new_closed();
    let mut fake = Fake::full();
    fake.create_gate = Some(gate.clone());
    let log = fake.create_log.clone();
    fake.create_fail
        .lock()
        .expect("create fail lock")
        .push(PosError::Unavailable("connection lost".to_owned()));
    let mut live = Live::start(fake.port(), sales);
    live.click_shift();
    live.click(&["Create sale"]);
    let calls = log.lock().expect("create log lock").clone();
    assert_eq!(calls.len(), 1);
    assert!(button_disabled(&live.tree, &["Create sale"]));
    assert!(!live.tree.text_of(0).contains("Sale created."));
    live.click(&["Create sale"]);
    live.click_shift();
    live.click(&["Create sale"]);
    let calls = log.lock().expect("create log lock").clone();
    assert!(calls.iter().all(|call| *call == calls[0]));
    assert!(button_disabled(&live.tree, &["Create sale"]));
    gate.open();
    live.settle();
    let calls = log.lock().expect("create log lock").clone();
    assert!(calls.iter().all(|call| *call == calls[0]));
    assert!(has_part(
        &live.texts,
        "The connection broke before an answer arrived."
    ));
    assert!(button_disabled(&live.tree, &["Create sale"]));
    assert!(button_disabled(&live.tree, &["Dine in"]));
    assert!(input_disabled(&live.tree, "Guests"));
    live.click(&["Dine in"]);
    live.click(&["Create sale"]);
    let calls = log.lock().expect("create log lock").clone();
    assert!(calls.iter().all(|call| *call == calls[0]));
    live.click(&["S-1", "123.45 THB"]);
    let shown = live.tree.text_of(0);
    assert!(shown.contains("Cashier ticket"));
    assert!(shown.contains("Pad Thai"));
    let calls = log.lock().expect("create log lock").clone();
    assert!(calls.iter().all(|call| *call == calls[0]));
    live.click(&["Try again"]);
    let calls = log.lock().expect("create log lock").clone();
    assert!(calls.len() >= 2);
    assert!(calls.iter().all(|call| *call == calls[0]));
    assert!(has(&live.texts, "Sale created."));
}

#[test]
fn sales_create_deferred_old_actor_never_presents_after_port_switch() {
    let mut old = Fake::full();
    old.sales[0].number = "S-OLD".to_owned();
    old.shifts[0].id = "sh-old".to_owned();
    old.shifts[0].register_name = "Old Counter".to_owned();
    old.stamp = "acme\u{1f}u-old".to_owned();
    let old_gate = Gate::new_closed();
    old.create_gate = Some(old_gate.clone());
    let old_log = old.create_log.clone();
    let mut new = Fake::full();
    new.sales[0].number = "S-NEW".to_owned();
    new.shifts[0].id = "sh-new".to_owned();
    new.shifts[0].register_name = "New Counter".to_owned();
    new.stamp = "acme\u{1f}u-new".to_owned();
    let new_log = new.create_log.clone();
    let mut live = Live::start_switch(old.port(), new.port());
    let shown = live.tree.text_of(0);
    assert!(shown.contains("S-OLD"));
    assert!(shown.contains("Old Counter"));
    live.click(&["Old Counter", "2026-12-16"]);
    assert!(!button_disabled(&live.tree, &["Create sale"]));
    live.click(&["Create sale"]);
    let old_calls = old_log.lock().expect("create log lock").clone();
    assert_eq!(old_calls.len(), 1);
    assert_eq!(old_calls[0].0, "sh-old");
    assert!(button_disabled(&live.tree, &["Create sale"]));
    assert!(!live.tree.text_of(0).contains("Sale created."));
    live.switch();
    let shown = live.tree.text_of(0);
    assert!(shown.contains("S-NEW"));
    assert!(shown.contains("New Counter"));
    assert!(!shown.contains("S-OLD"));
    assert!(!shown.contains("Old Counter"));
    assert!(!shown.contains("Sale created."));
    assert!(!shown.contains("The connection broke before an answer arrived."));
    assert!(button_disabled(&live.tree, &["Create sale"]));
    old_gate.open();
    live.settle();
    let shown = live.tree.text_of(0);
    assert!(shown.contains("S-NEW"));
    assert!(shown.contains("New Counter"));
    assert!(!shown.contains("S-OLD"));
    assert!(!shown.contains("Old Counter"));
    assert!(!shown.contains("Sale created."));
    assert!(!shown.contains("The connection broke before an answer arrived."));
    assert_eq!(old_log.lock().expect("create log lock").len(), 1);
    live.click(&["New Counter", "2026-12-16"]);
    assert!(!button_disabled(&live.tree, &["Create sale"]));
    live.click(&["Create sale"]);
    let new_calls = new_log.lock().expect("create log lock").clone();
    assert_eq!(new_calls.len(), 1);
    assert_eq!(new_calls[0].0, "sh-new");
    assert_eq!(new_calls[0].1, 1);
    assert_eq!(new_calls[0].2, "retail");
    assert_eq!(new_calls[0].3, None);
    assert!(!new_calls[0].4.is_empty());
    assert_ne!(new_calls[0].4, old_calls[0].4);
    let shown = live.tree.text_of(0);
    assert!(shown.contains("Sale created."));
    assert!(shown.contains("S-NEW"));
    assert!(!shown.contains("S-OLD"));
    assert!(!shown.contains("Old Counter"));
    assert!(!button_disabled(&live.tree, &["Create sale"]));
    assert_eq!(old_log.lock().expect("create log lock").len(), 1);
}

#[test]
fn sales_selection_and_deferred_create_clear_after_role_denied_switch() {
    let mut old = Fake::full();
    old.sales[0].number = "S-OLD".to_owned();
    old.shifts[0].register_name = "Old Counter".to_owned();
    old.stamp = "acme\u{1f}u-old".to_owned();
    let old_gate = Gate::new_closed();
    old.create_gate = Some(old_gate.clone());
    let old_log = old.create_log.clone();
    let mut new = Fake::role_denied();
    new.sales[0].number = "S-NEW".to_owned();
    new.shifts[0].register_name = "Denied Counter".to_owned();
    new.stamp = "acme\u{1f}u-denied".to_owned();
    let new_log = new.create_log.clone();
    let mut live = Live::start_switch(old.port(), new.port());
    let shown = live.tree.text_of(0);
    assert!(shown.contains("S-OLD"));
    assert!(shown.contains("Old Counter"));
    assert!(!shown.contains("Your role cannot create sales in this workspace."));
    live.click(&["Old Counter", "2026-12-16"]);
    assert!(!button_disabled(&live.tree, &["Create sale"]));
    live.click(&["Create sale"]);
    let old_calls = old_log.lock().expect("create log lock").clone();
    assert_eq!(old_calls.len(), 1);
    assert_eq!(old_calls[0].0, "sh1");
    assert!(button_disabled(&live.tree, &["Create sale"]));
    assert!(!live.tree.text_of(0).contains("Sale created."));
    live.switch();
    let shown = live.tree.text_of(0);
    assert!(shown.contains("S-NEW"));
    assert!(shown.contains("Denied Counter"));
    assert!(shown.contains("Your role cannot create sales in this workspace."));
    assert!(!shown.contains("S-OLD"));
    assert!(!shown.contains("Old Counter"));
    assert!(!shown.contains("Sale created."));
    assert!(button_disabled(&live.tree, &["Create sale"]));
    assert!(button_disabled(&live.tree, &["Denied Counter", "2026-12-16"]));
    assert_eq!(
        live.tree.attr(
            button_at(&live.tree, &["Denied Counter", "2026-12-16"]),
            "aria-pressed"
        ),
        Some("false")
    );
    assert!(input_disabled(&live.tree, "Guests"));
    old_gate.open();
    live.settle();
    let shown = live.tree.text_of(0);
    assert!(shown.contains("S-NEW"));
    assert!(shown.contains("Your role cannot create sales in this workspace."));
    assert!(!shown.contains("S-OLD"));
    assert!(!shown.contains("Old Counter"));
    assert!(!shown.contains("Sale created."));
    assert!(button_disabled(&live.tree, &["Create sale"]));
    live.click(&["Create sale"]);
    assert!(new_log.lock().expect("create log lock").is_empty());
    assert_eq!(old_log.lock().expect("create log lock").len(), 1);
}

#[test]
fn report_detail_clears_after_holding_switch_denial() {
    let mut old = Fake::full();
    old.stamp = "acme\u{1f}u-old".to_owned();
    let mut new = Fake::report_forbidden();
    new.stamp = "northstar\u{1f}u-new".to_owned();
    new.closes = Some(vec![DayClose {
        branch_id: "bkk-new".to_owned(),
        prepared_by: "new-preparer".to_owned(),
        ..day_close_rec()
    }]);
    new.report = Some(DayReport {
        branch_id: "bkk-new".to_owned(),
        digest: "new-report-digest".to_owned(),
        ..day_report()
    });
    let mut live = Live::start_report_switch(old.port(), new.port());
    let shown = live.tree.text_of(0);
    assert!(shown.contains("Point of sale · acme"));
    assert!(shown.contains("POS report"));
    assert!(shown.contains("bkk-old"));
    assert!(shown.contains("old-preparer"));
    assert!(shown.contains("1,070.00 THB"));
    assert!(shown.contains("old-report-digest"));
    assert!(!shown.contains("No permission"));
    live.switch();
    let shown = live.tree.text_of(0);
    assert!(shown.contains("Point of sale · northstar"));
    assert!(shown.contains("POS report"));
    assert!(shown.contains("No permission"));
    assert!(shown.contains(PERMISSION_TEXT));
    assert!(!shown.contains("bkk-old"));
    assert!(!shown.contains("old-preparer"));
    assert!(!shown.contains("old-report-digest"));
    assert!(!shown.contains("1,070.00 THB"));
    assert!(!shown.contains("bkk-new"));
    assert!(!shown.contains("new-preparer"));
    assert!(!shown.contains("new-report-digest"));
    assert!(!shown.contains("Report digest"));
}

#[test]
fn ticket_clears_after_holding_switch_denial() {
    let mut old = Fake::full();
    old.stamp = "acme\u{1f}u-old".to_owned();
    let mut new = Fake::forbidden();
    new.stamp = "northstar\u{1f}u-new".to_owned();
    let mut live = Live::start_switch_with(old.port(), new.port(), ticket_switch_root);
    let shown = live.tree.text_of(0);
    assert!(shown.contains("Cashier ticket"));
    assert!(shown.contains("S-1"));
    assert!(shown.contains("Pad Thai"));
    assert!(!shown.contains("No permission"));
    live.switch();
    let shown = live.tree.text_of(0);
    assert!(shown.contains("Cashier ticket"));
    assert!(shown.contains("No permission"));
    assert!(shown.contains(PERMISSION_TEXT));
    assert!(!shown.contains("S-1"));
    assert!(!shown.contains("Pad Thai"));
    assert!(!shown.contains("123.45 THB"));
    assert!(!shown.contains("Sale lines"));
}

#[test]
fn shift_record_clears_after_holding_switch_denial_and_recovers_on_retry() {
    let mut old = Fake::full();
    old.stamp = "acme\u{1f}u-old".to_owned();
    let mut new = Fake::full();
    new.stamp = "northstar\u{1f}u-new".to_owned();
    new.shifts = vec![Shift {
        id: "sh1".to_owned(),
        register_id: "r9".to_owned(),
        register_name: "Counter 9".to_owned(),
        business_date: "2026-12-17".to_owned(),
        state: "closed".to_owned(),
        opening_minor: 20_000,
        counted_minor: Some(19_800),
        expected_minor: Some(20_000),
        variance_minor: Some(-200),
        tender_totals: Vec::new(),
        cash_expected_minor: None,
        version: 3,
    }];
    *new.shift_fail.lock().expect("shift fail lock") = Some(PosError::Forbidden);
    let shift_fail = new.shift_fail.clone();
    let mut live = Live::start_switch_with(old.port(), new.port(), shift_switch_root);
    let shown = live.tree.text_of(0);
    assert!(shown.contains("Point of sale · acme"));
    assert!(shown.contains("Shift"));
    assert!(shown.contains("Counter 1"));
    assert!(shown.contains("2026-12-16"));
    assert!(shown.contains("100.00"));
    assert!(!shown.contains("Counter 9"));
    assert!(!shown.contains("No permission"));
    live.switch();
    let shown = live.tree.text_of(0);
    assert!(shown.contains("Point of sale · northstar"));
    assert!(shown.contains("Shift"));
    assert!(shown.contains("No permission"));
    assert!(shown.contains(PERMISSION_TEXT));
    assert!(!shown.contains("Counter 1"));
    assert!(!shown.contains("Counter 9"));
    assert!(!shown.contains("2026-12-16"));
    assert!(!shown.contains("2026-12-17"));
    assert!(!shown.contains("Opening"));
    assert!(!shown.contains("Variance"));
    assert!(!shown.contains("100.00"));
    assert!(!shown.contains("198.00"));
    let buttons = live_els(&live.tree)
        .into_iter()
        .filter(|idx| live.tree.els[*idx].tag == "button")
        .count();
    assert_eq!(buttons, 1);
    live.click(&["Try again"]);
    let shown = live.tree.text_of(0);
    assert!(shown.contains("No permission"));
    assert!(!shown.contains("Counter 1"));
    assert!(!shown.contains("Counter 9"));
    *shift_fail.lock().expect("shift fail lock") = None;
    live.click(&["Try again"]);
    let shown = live.tree.text_of(0);
    assert!(shown.contains("Point of sale · northstar"));
    assert!(shown.contains("Shift"));
    assert!(shown.contains("Counter 9"));
    assert!(shown.contains("2026-12-17"));
    assert!(shown.contains("closed"));
    assert!(shown.contains("198.00"));
    assert!(shown.contains("-2.00"));
    assert!(!shown.contains("No permission"));
    assert!(!shown.contains("Counter 1"));
    assert!(!shown.contains("2026-12-16"));
    assert!(!shown.contains("100.00"));
}

#[test]
fn report_wrong_scope_denied_without_prior_totals() {
    let texts = render(Fake::full().port(), report_rec);
    assert!(has(&texts, "POS report"));
    assert!(has(&texts, "1,070.00 THB"));
    assert!(has(&texts, "1,000.00 THB"));
    assert!(has(&texts, "old-report-digest"));
    let mut fake = Fake::full();
    fake.report = Some(DayReport {
        company_id: "co2".to_owned(),
        ..day_report()
    });
    let texts = render(fake.port(), report_rec);
    assert!(has(&texts, "POS report"));
    assert!(has(&texts, MISSING_TEXT));
    assert!(!has(&texts, "Report digest"));
    assert!(!has(&texts, "old-report-digest"));
    assert!(!has_part(&texts, "1,070.00 THB"));
    assert!(!has_part(&texts, "1,000.00 THB"));
}

#[test]
fn report_malformed_section_denied_without_prior_totals() {
    let texts = render(Fake::full().port(), report_rec);
    assert!(has(&texts, "1,070.00 THB"));
    assert!(has(&texts, "1,000.00 THB"));
    let texts = render(Fake::full().port(), report_bad);
    assert!(has(&texts, "POS report section"));
    assert!(has(&texts, MISSING_TEXT));
    assert!(!has(&texts, "Report digest"));
    assert!(!has(&texts, "old-report-digest"));
    assert!(!has_part(&texts, "1,070.00 THB"));
    assert!(!has_part(&texts, "1,000.00 THB"));
}

#[test]
fn report_rec_renders_allowed_and_rejects_wrong_id() {
    let texts = render(Fake::full().port(), report_rec);
    assert!(has(&texts, "POS report"));
    assert!(has(&texts, "bkk-old"));
    assert!(has(&texts, "old-preparer"));
    assert!(has(&texts, "old-report-digest"));
    assert!(!has(&texts, MISSING_TEXT));
    let texts = render(Fake::full().port(), report_rec_missing);
    assert!(has(&texts, "POS report"));
    assert!(has(&texts, MISSING_TEXT));
    assert!(!has(&texts, "Report digest"));
    assert!(!has(&texts, "old-preparer"));
    assert!(!has_part(&texts, "1,070.00 THB"));
    assert!(!has_part(&texts, "old-report-digest"));
}

#[test]
fn report_rec_saturated_miss_shows_retry_not_not_found() {
    let mut fake = Fake::full();
    fake.closes = Some(
        (0..90)
            .map(|index| DayClose {
                id: format!("dc-{index}"),
                ..day_close_rec()
            })
            .collect(),
    );
    let texts = render(fake.port(), report_rec);
    assert!(has(&texts, "POS report"));
    assert!(has(&texts, "day close beyond the newest 90 closes"));
    assert!(has(&texts, "Try again"));
    assert!(!has(&texts, NOT_FOUND_TEXT));
    assert!(!has(&texts, MISSING_TEXT));
    assert!(!has(&texts, "Report digest"));
    assert!(!has(&texts, "old-preparer"));
}

#[test]
fn home_denied_tiles_blank_caption_with_deduped_fail_blocks() {
    let mut fake = Fake::forbidden();
    *fake
        .kitchen_fail
        .lock()
        .expect("kitchen fail lock") = Some(PosError::Unavailable(
        "connection lost".to_owned(),
    ));
    let live = Live::start(fake.port(), home);
    let shown = live.tree.text_of(0);
    assert!(shown.contains("Point of sale home"));
    assert!(shown.contains("No permission"));
    assert_eq!(shown.matches("No permission").count(), 1);
    assert_eq!(shown.matches(PERMISSION_TEXT).count(), 1);
    assert!(shown.contains("connection lost"));
    assert_eq!(shown.matches("connection lost").count(), 1);
    assert!(shown.contains("Try again"));
    assert!(!shown.contains("First page"));
    assert!(!shown.contains("Loading…"));
}

#[test]
fn home_pending_tiles_show_loading_without_counts() {
    let live = Live::start(Fake::pending().port(), home);
    let shown = live.tree.text_of(0);
    assert!(shown.contains("Point of sale home"));
    assert!(shown.contains("Loading…"));
    assert!(shown.contains("Loading"));
    assert!(!shown.contains("First page"));
    assert!(!shown.contains(PERMISSION_TEXT));
    assert!(!shown.contains("No permission"));
}

#[test]
fn home_switch_clears_stale_denied_tiles() {
    let mut old = Fake::forbidden();
    old.stamp = "acme\u{1f}u-old".to_owned();
    let mut new = Fake::full();
    new.stamp = "acme\u{1f}u-new".to_owned();
    let mut live = Live::start_switch_with(old.port(), new.port(), home_switch_root);
    let shown = live.tree.text_of(0);
    assert!(shown.contains("No permission"));
    assert!(shown.contains(PERMISSION_TEXT));
    assert!(!shown.contains("First page"));
    live.switch();
    let shown = live.tree.text_of(0);
    assert!(shown.contains("First page"));
    assert!(!shown.contains("No permission"));
    assert!(!shown.contains(PERMISSION_TEXT));
    assert!(!shown.contains("Loading…"));
}

#[test]
fn reservations_renders_denied_not_found_without_port_data() {
    let texts = render(Fake::full().port(), reservations);
    assert!(has_part(&texts, "Point of sale · acme"));
    assert!(has(&texts, "Reservations"));
    assert!(has(&texts, MISSING_TEXT));
    assert!(!has(&texts, "No permission"));
    assert!(!has(&texts, "S-1"));
}

#[test]
fn reservation_record_renders_denied_not_found_without_port_data() {
    let texts = render(Fake::full().port(), reservation_rec);
    assert!(has_part(&texts, "Point of sale · acme"));
    assert!(has(&texts, "Reservation"));
    assert!(has(&texts, MISSING_TEXT));
    assert!(!has(&texts, "No permission"));
    assert!(!has(&texts, "S-1"));
    assert!(!has_part(&texts, "Pad Thai"));
    let texts = render(Fake::full().port(), reservation_rec_wrong_tenant);
    assert!(has_part(&texts, "Point of sale · northstar"));
    assert!(has(&texts, "Reservation"));
    assert!(has(&texts, MISSING_TEXT));
    assert!(!has(&texts, "S-1"));
    assert!(!has_part(&texts, "Pad Thai"));
    let texts = render(Fake::full().port(), reservation_rec_wrong_id);
    assert!(has_part(&texts, "Point of sale · acme"));
    assert!(has(&texts, "Reservation"));
    assert!(has(&texts, MISSING_TEXT));
    assert!(!has(&texts, "S-1"));
    assert!(!has_part(&texts, "Pad Thai"));
}

#[test]
fn front_desk_guest_record_denies_pms_kinds_and_renders_allowed_sale() {
    let texts = render(Fake::completed().port(), front_sale);
    assert!(has(&texts, "Cashier ticket"));
    assert!(has(&texts, "S-1"));
    assert!(has(&texts, "Pad Thai"));
    let texts = render(Fake::full().port(), front_sale_missing);
    assert!(has(&texts, "Sale not found"));
    assert!(has(&texts, MISSING_TEXT));
    assert!(!has(&texts, "Cashier ticket"));
    for root in [
        front_pms_record,
        front_pms_entry,
        front_pms_sources,
        front_pms_hotel,
    ] {
        let texts = render(Fake::full().port(), root);
        assert!(has(&texts, "Front-desk record"));
        assert!(has(&texts, MISSING_TEXT));
        assert!(!has(&texts, "Cashier ticket"));
        assert!(!has(&texts, "S-1"));
        assert!(!has_part(&texts, "Pad Thai"));
    }
}

#[test]
fn front_sale_record_rejects_wrong_section_and_clears_on_tenant_switch() {
    let texts = render(Fake::full().port(), front_sale_bad_section);
    assert!(has(&texts, "Front-desk record"));
    assert!(has(&texts, MISSING_TEXT));
    assert!(!has(&texts, "Cashier ticket"));
    assert!(!has(&texts, "S-1"));
    assert!(!has_part(&texts, "Pad Thai"));
    let mut old = Fake::completed();
    old.stamp = "acme\u{1f}u-old".to_owned();
    let mut new = Fake::forbidden();
    new.stamp = "northstar\u{1f}u-new".to_owned();
    let mut live = Live::start_switch_with(old.port(), new.port(), front_sale_switch_root);
    let shown = live.tree.text_of(0);
    assert!(shown.contains("Point of sale · acme"));
    assert!(shown.contains("Cashier ticket"));
    assert!(shown.contains("S-1"));
    assert!(shown.contains("Pad Thai"));
    assert!(!shown.contains("No permission"));
    live.switch();
    let shown = live.tree.text_of(0);
    assert!(shown.contains("Point of sale · northstar"));
    assert!(shown.contains("No permission"));
    assert!(shown.contains(PERMISSION_TEXT));
    assert!(!shown.contains("S-1"));
    assert!(!shown.contains("Pad Thai"));
    assert!(!shown.contains("Sale lines"));
}

#[test]
fn ticket_tender_unknown_refresh_landed_pending_clears_lock() {
    let gate = Gate::new_closed();
    let mut fake = Fake::full();
    fake.tender_gate = Some(gate.clone());
    let log = fake.tender_log.clone();
    let swap = fake.swap.clone();
    fake.tender_fail
        .lock()
        .expect("tender fail lock")
        .push(PosError::Unavailable("connection lost".to_owned()));
    let mut live = Live::start(fake.port(), ticket);
    live.click(&["Card · Stripe"]);
    assert!(!button_disabled(&live.tree, &["Record Card"]));
    live.click(&["Record Card"]);
    let calls = log.lock().expect("tender log lock").clone();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "s1");
    assert_eq!(calls[0].1, 1);
    assert_eq!(calls[0].2, "stripe_card");
    assert_eq!(calls[0].3, 12_345);
    assert_eq!(calls[0].4, "");
    assert_eq!(calls[0].5, "");
    assert!(button_disabled(&live.tree, &["Record Card"]));
    gate.open();
    live.settle();
    let shown = live.tree.text_of(0);
    assert!(shown.contains("Refresh this ticket and check the Receipt timeline manually"));
    assert!(shown.contains("Refresh status"));
    assert!(!shown.contains("Record Card"));
    assert!(button_disabled(&live.tree, &["Complete sale"]));
    *swap.lock().expect("ticket swap lock") = Some(tender_pending_ticket());
    live.click(&["Refresh status"]);
    let shown = live.tree.text_of(0);
    assert!(shown.contains("Payment recorded."));
    assert!(!shown.contains("Refresh this ticket and check the Receipt timeline manually"));
    assert!(!shown.contains("Refresh status"));
    assert!(shown.contains("Wait for the payment result before checkout."));
    assert!(shown.contains("Check result / cancel wait"));
    assert!(button_disabled(&live.tree, &["Complete sale"]));
    assert_eq!(log.lock().expect("tender log lock").len(), 1);
}

#[test]
fn ticket_tender_denied_stays_unlocked() {
    let mut fake = Fake::full();
    let log = fake.tender_log.clone();
    fake.tender_fail
        .lock()
        .expect("tender fail lock")
        .push(PosError::Forbidden);
    let mut live = Live::start(fake.port(), ticket);
    live.click(&["Card · Stripe"]);
    live.click(&["Record Card"]);
    assert_eq!(log.lock().expect("tender log lock").len(), 1);
    let shown = live.tree.text_of(0);
    assert!(!shown.contains("Refresh this ticket and check the Receipt timeline manually"));
    assert!(!shown.contains("Refresh status"));
    assert!(shown.contains(PERMISSION_TEXT));
    assert!(!button_disabled(&live.tree, &["Record Card"]));
}

#[test]
fn front_access_login_renders_allowed_pos_and_rejects_wrong_app() {
    let texts = render(Fake::full().port(), front_login_pos);
    assert!(has(&texts, "Staff sign in"));
    assert!(has(&texts, "POINT OF SALE"));
    assert!(has(
        &texts,
        "Ready for the next sale today? Sign in with your staff account to pick up work at a location you are authorized to use."
    ));
    assert!(has(
        &texts,
        "Staff sign-in is handled by the shared front-access handler."
    ));
    assert!(has(&texts, "Continue"));
    assert!(has(&texts, "/acme/sales"));
    assert!(has(&texts, "Forgot password?"));
    assert!(has(&texts, "/forgot-password"));
    assert!(!has(&texts, MISSING_TEXT));
    assert!(!has(&texts, "Your session has expired. Please sign in again."));
    let texts = render(Fake::full().port(), front_login_pos_expired);
    assert!(has(&texts, "Your session has expired. Please sign in again."));
    assert!(has(&texts, "Continue"));
    assert!(has(&texts, "/acme/sales"));
    assert!(!has(&texts, MISSING_TEXT));
    let texts = render(Fake::full().port(), front_login_wrong_app);
    assert!(has_part(&texts, "Point of sale · pms"));
    assert!(has(&texts, "Staff sign in"));
    assert!(has(&texts, MISSING_TEXT));
    assert!(!has(&texts, "POINT OF SALE"));
    assert!(!has_part(&texts, "Ready for the next sale"));
    assert!(!has(&texts, "Continue"));
    assert!(!has(&texts, "/acme/sales"));
    assert!(!has(&texts, "Your session has expired. Please sign in again."));
}

#[test]
fn front_shift_record_missing_and_forbidden_show_no_other_shift() {
    let texts = render(Fake::full().port(), front_shift);
    assert!(has(&texts, "Shift"));
    assert!(has(&texts, "Register"));
    assert!(has(&texts, "Counter 1"));
    let texts = render(Fake::full().port(), front_shift_missing);
    assert!(has(&texts, "Shift"));
    assert!(has(&texts, "Shift not found"));
    assert!(has(&texts, MISSING_TEXT));
    assert!(!has(&texts, "Front-desk record"));
    assert!(!has(&texts, "Register"));
    assert!(!has(&texts, "Counter 1"));
    assert!(!has(&texts, "Initial stock count"));
    assert!(!has(&texts, "S-1"));
    assert!(!has_part(&texts, "Pad Thai"));
    let texts = render(Fake::forbidden().port(), front_shift);
    assert!(has(&texts, "Shift"));
    assert!(has(&texts, "No permission"));
    assert!(has(&texts, PERMISSION_TEXT));
    assert!(!has(&texts, "Register"));
    assert!(!has(&texts, "Counter 1"));
    assert!(!has(&texts, "Initial stock count"));
}
