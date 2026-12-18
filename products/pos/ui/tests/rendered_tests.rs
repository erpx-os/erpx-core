use std::sync::Arc;

use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations, VirtualDom};
use dioxus::prelude::Element;
use erpx_pos_product_ui::port::{
    Fut, KitchenItem, KitchenPage, PosError, PosPort, Register, Sale, SalePage, Shift, ShiftPage,
};
use erpx_pos_product_ui::screens::{KitchenList, PosHome, SaleList, ShiftList};

const PERMISSION_TEXT: &str =
    "You don't have permission to do this in this workspace. Ask an administrator if you need access.";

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

struct Fake {
    sales: Vec<Sale>,
    shifts: Vec<Shift>,
    registers: Vec<Register>,
    kitchen: Vec<KitchenItem>,
    can_sell: bool,
    can_approve: bool,
    can_kitchen: bool,
    fail: Option<PosError>,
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

    fn port(self) -> Arc<dyn PosPort> {
        Arc::new(self)
    }
}

impl PosPort for Fake {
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
        let fail = self.fail.clone();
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
