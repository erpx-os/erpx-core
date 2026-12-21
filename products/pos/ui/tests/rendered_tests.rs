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
    FocusData, FormData, HasMouseData, HtmlEventConverter, ImageData, InteractionElementOffset,
    InteractionLocation, KeyboardData, MediaData, Modifiers, ModifiersInteraction, MountedData,
    MouseData, PlatformEventData, PointerData, PointerInteraction, ResizeData, ScrollData,
    SelectionData, ToggleData, TouchData, TransitionData, VisibleData, WheelData,
    set_event_converter,
};
use dioxus::prelude::Element;
use erpx_pos_product_ui::port::{
    DayClose, DayClosePage, DayReport, DayTotals, Fut, KitchenItem, KitchenPage, Line, OpsPage,
    Pay, PosError, PosPort, Register, Sale, SalePage, Shift, ShiftPage, Ticket,
};
use erpx_pos_product_ui::screens::{
    CashTicket, DayCloseList, DayReportRecord, HistoryList, KitchenList, PosHome, PosReadiness,
    SaleList, SaleRecord, ShiftList, ShiftRecord,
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
    can_approve: bool,
    can_kitchen: bool,
    fail: Option<PosError>,
    shifts_fail: Arc<Mutex<Option<PosError>>>,
    create_log: Arc<Mutex<Vec<(String, i64, String, Option<String>, String)>>>,
    create_fail: Arc<Mutex<Vec<PosError>>>,
    create_gate: Option<Arc<Gate>>,
    create_id: String,
    stamp: String,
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
            can_approve: true,
            can_kitchen: true,
            fail: None,
            shifts_fail: Arc::new(Mutex::new(None)),
            create_log: Arc::new(Mutex::new(Vec::new())),
            create_fail: Arc::new(Mutex::new(Vec::new())),
            create_id: "123e4567-e89b-42d3-a456-426614174000".to_owned(),
            create_gate: None,
            stamp: String::new(),
            ticket: Some(open_ticket()),
            closes: Some(vec![day_close_rec()]),
            report: Some(day_report()),
            report_fail: Arc::new(Mutex::new(None)),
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
            can_approve: true,
            can_kitchen: true,
            fail: None,
            shifts_fail: Arc::new(Mutex::new(None)),
            create_log: Arc::new(Mutex::new(Vec::new())),
            create_fail: Arc::new(Mutex::new(Vec::new())),
            create_id: "123e4567-e89b-42d3-a456-426614174000".to_owned(),
            create_gate: None,
            stamp: String::new(),
            ticket: Some(empty_ticket()),
            closes: None,
            report: None,
            report_fail: Arc::new(Mutex::new(None)),
        }
    }

    fn role_denied() -> Self {
        Self {
            can_sell: false,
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
            version: 1,
        }],
        version: 1,
        can_sell: true,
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
    }];
    ticket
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
        let page = SalePage {
            items: self.sales.clone(),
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
        let fail = self.fail.clone();
        Box::pin(async move {
            match fail {
                Some(error) => Err(error),
                None => Ok(found),
            }
        })
    }

    fn get_ticket<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Ticket>> {
        let found = self.ticket.as_ref().filter(|ticket| ticket.sale.id == id).map(|ticket| {
            let mut found = ticket.clone();
            found.can_sell = self.can_sell;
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
        let page = KitchenPage {
            items: self.kitchen.clone(),
            can_sell: self.can_sell,
            can_kitchen: self.can_kitchen,
            can_approve: self.can_approve,
        };
        let fail = self.fail.clone();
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

    fn convert_form_data(&self, _event: &PlatformEventData) -> FormData {
        panic!("unsupported test event conversion")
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

fn report_switch_root(props: SwitchProps) -> Element {
    let (port, slug) = if props.gate.load(Ordering::Relaxed) {
        (props.second.0.clone(), "northstar")
    } else {
        (props.first.0.clone(), "acme")
    };
    DayReportRecord(port, slug.to_owned(), "dc1".to_owned(), String::new())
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
fn day_close_renders_form_and_unavailable_closes() {
    let texts = render(Fake::blank().port(), day_close);
    assert!(has(&texts, "Day close"));
    assert!(has(&texts, "Day report"));
    assert!(has(&texts, "Load day report"));
    assert!(has(&texts, "Day closes are unavailable in this port."));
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
