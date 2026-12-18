use std::sync::Arc;

use dioxus::prelude::*;
use erpx_pos_product_ui::{
    CashTicket, HistoryList, HttpPosPort, KitchenList, PosHome, PosPort, SaleList, SaleRecord,
    ShiftList, ShiftRecord,
};

#[derive(Clone)]
struct Port(Arc<dyn PosPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Home,
    Sales,
    Ticket,
    SaleRecord,
    Kitchen,
    History,
    Shifts,
    ShiftRecord,
}

impl Screen {
    fn all() -> [Screen; 8] {
        [
            Screen::Home,
            Screen::Sales,
            Screen::Ticket,
            Screen::SaleRecord,
            Screen::Kitchen,
            Screen::History,
            Screen::Shifts,
            Screen::ShiftRecord,
        ]
    }

    fn key(self) -> &'static str {
        match self {
            Screen::Home => "pos-home",
            Screen::Sales => "pos-sales",
            Screen::Ticket => "pos-ticket",
            Screen::SaleRecord => "pos-sale-record",
            Screen::Kitchen => "pos-kitchen",
            Screen::History => "pos-history",
            Screen::Shifts => "pos-shifts",
            Screen::ShiftRecord => "pos-shift-record",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Screen::Home => "Home",
            Screen::Sales => "Sales",
            Screen::Ticket => "Ticket",
            Screen::SaleRecord => "Sale record",
            Screen::Kitchen => "Kitchen",
            Screen::History => "History",
            Screen::Shifts => "Shifts",
            Screen::ShiftRecord => "Shift record",
        }
    }
}

fn lookup(
    title: &'static str,
    open: &'static str,
    mut text: Signal<String>,
    mut picked: Signal<Option<String>>,
) -> Element {
    let value = text.read().clone();
    rsx! {
        div { class: "pos-root",
            section { class: "pos-card", aria_label: "{title}",
                h2 { class: "pos-h2", "{title}" }
                div { class: "pos-lookup",
                    input {
                        class: "pos-input",
                        type: "text",
                        value: "{value}",
                        placeholder: "{title} number or ID",
                        aria_label: "{title} number or ID",
                        oninput: move |evt| text.set(evt.value()),
                        onkeydown: move |event| {
                            if event.key() == Key::Named(NamedKey::Enter) {
                                let query = text.read().trim().to_owned();
                                if erpx_pos_product_ui::screens::lookup_ready(&query) {
                                    picked.set(Some(query));
                                }
                            }
                        },
                    }
                    button {
                        class: "pos-btn pos-btn-ghost",
                        type: "button",
                        disabled: !erpx_pos_product_ui::screens::lookup_ready(&value),
                        onclick: move |_| {
                            let query = text.read().trim().to_owned();
                            if erpx_pos_product_ui::screens::lookup_ready(&query) {
                                picked.set(Some(query));
                            }
                        },
                        "{open}"
                    }
                }
            }
        }
    }
}

#[component]
fn HomeView(port: Port, slug: String) -> Element {
    PosHome(port.0, slug)
}

#[component]
fn SalesView(port: Port, slug: String) -> Element {
    SaleList(port.0, slug)
}

#[component]
fn TicketView(port: Port, id: String) -> Element {
    CashTicket(port.0, id)
}

#[component]
fn SaleRecordView(port: Port, slug: String, id: String) -> Element {
    SaleRecord(port.0, slug, id)
}

#[component]
fn KitchenView(port: Port, slug: String) -> Element {
    KitchenList(port.0, slug)
}

#[component]
fn HistoryView(port: Port, slug: String) -> Element {
    HistoryList(port.0, slug)
}

#[component]
fn ShiftsView(port: Port, slug: String) -> Element {
    ShiftList(port.0, slug)
}

#[component]
fn ShiftRecordView(port: Port, slug: String, id: String) -> Element {
    ShiftRecord(port.0, slug, id)
}

#[component]
pub fn PosStandalone() -> Element {
    let stand = crate::select::stand("POS");
    let mut http = HttpPosPort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    );
    let context = crate::select::context("POS").map(|context| {
        let context = context.with_module("pos").with_destination("pos");
        match crate::select::setting("ERPX_INBOX_COOKIE") {
            Some(cookie) => context.with_proof(cookie),
            None => context,
        }
    });
    if let Some(context) = context {
        http = http.with_context(context);
    }
    let port: Arc<dyn PosPort> = Arc::new(http);
    let slug = stand.slug;
    let mut screen = use_signal(|| Screen::Home);
    let ticket_text = use_signal(String::new);
    let ticket_id = use_signal(|| None::<String>);
    let sale_text = use_signal(String::new);
    let sale_id = use_signal(|| None::<String>);
    let shift_text = use_signal(String::new);
    let shift_id = use_signal(|| None::<String>);
    let active = *screen.read();
    let open_ticket = ticket_id.read().clone();
    let open_sale = sale_id.read().clone();
    let open_shift = shift_id.read().clone();
    let view = Port(port.clone());
    let body = match active {
        Screen::Home => rsx! {
            div { key: "{slug}-pos-home",
                HomeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Sales => rsx! {
            div { key: "{slug}-pos-sales",
                SalesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Ticket => rsx! {
            { lookup("Cashier ticket", "Open ticket", ticket_text, ticket_id) }
            if let Some(id) = &open_ticket {
                div { key: "pos-ticket-{id}",
                    TicketView { port: view.clone(), id: id.clone() }
                }
            }
        },
        Screen::SaleRecord => rsx! {
            { lookup("Sale record", "Open sale record", sale_text, sale_id) }
            if let Some(id) = &open_sale {
                div { key: "pos-sale-record-{id}",
                    SaleRecordView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Kitchen => rsx! {
            div { key: "{slug}-pos-kitchen",
                KitchenView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::History => rsx! {
            div { key: "{slug}-pos-history",
                HistoryView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Shifts => rsx! {
            div { key: "{slug}-pos-shifts",
                ShiftsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::ShiftRecord => rsx! {
            { lookup("Shift record", "Open shift record", shift_text, shift_id) }
            if let Some(id) = &open_shift {
                div { key: "pos-shift-record-{id}",
                    ShiftRecordView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
    };
    rsx! {
        nav { class: "pos-nav", aria_label: "Point of sale screens",
            for tab in Screen::all() {
                button {
                    key: "{tab.key()}",
                    class: if tab == active { "pos-btn" } else { "pos-btn pos-btn-ghost" },
                    type: "button",
                    aria_pressed: if tab == active { "true" } else { "false" },
                    onclick: move |_| screen.set(tab),
                    "{tab.label()}"
                }
            }
        }
        { body }
    }
}

#[cfg(test)]
mod tests {
    use super::Screen;

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn standalone_context_carries_pos_stamp() {
        let context = crate::select::context("POS").expect("context");
        assert_eq!(context.module(), Some("pos"));
        assert_eq!(context.destination(), Some("pos"));
    }

    #[test]
    fn every_screen_has_unique_key_and_label() {
        let all = Screen::all();
        assert_eq!(all.len(), 8);
        for (index, tab) in all.iter().enumerate() {
            assert!(!tab.label().is_empty());
            assert!(!all[..index].iter().any(|seen| seen.key() == tab.key()));
            assert!(!all[..index].iter().any(|seen| seen.label() == tab.label()));
        }
    }

    #[test]
    fn lookup_gate_rejects_blank_and_long_text() {
        assert!(erpx_pos_product_ui::screens::lookup_ready("S-1"));
        assert!(erpx_pos_product_ui::screens::lookup_ready("  S-1  "));
        assert!(!erpx_pos_product_ui::screens::lookup_ready(""));
        assert!(!erpx_pos_product_ui::screens::lookup_ready("   "));
        assert!(!erpx_pos_product_ui::screens::lookup_ready(&"x".repeat(101)));
    }
}
