use std::sync::Arc;

use dioxus::prelude::*;
use erpx_pos_product_ui::{
    HistoryList, HttpPosPort, KitchenList, PosHome, PosPort, SaleList, SaleRecord, ShiftList,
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
    Kitchen,
    History,
    Shifts,
}

impl Screen {
    fn all() -> [Screen; 6] {
        [
            Screen::Home,
            Screen::Sales,
            Screen::Ticket,
            Screen::Kitchen,
            Screen::History,
            Screen::Shifts,
        ]
    }

    fn key(self) -> &'static str {
        match self {
            Screen::Home => "pos-home",
            Screen::Sales => "pos-sales",
            Screen::Ticket => "pos-ticket",
            Screen::Kitchen => "pos-kitchen",
            Screen::History => "pos-history",
            Screen::Shifts => "pos-shifts",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Screen::Home => "Home",
            Screen::Sales => "Sales",
            Screen::Ticket => "Ticket",
            Screen::Kitchen => "Kitchen",
            Screen::History => "History",
            Screen::Shifts => "Shifts",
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
fn TicketView(port: Port, slug: String, id: String) -> Element {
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
    let mut ticket_text = use_signal(String::new);
    let mut ticket_id = use_signal(|| None::<String>);
    let active = *screen.read();
    let ticket_value = ticket_text.read().clone();
    let open_ticket = ticket_id.read().clone();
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
            div { class: "pos-root",
                section { class: "pos-card", aria_label: "Cashier ticket",
                    h2 { class: "pos-h2", "Cashier ticket" }
                    div { class: "pos-lookup",
                        input {
                            class: "pos-input",
                            type: "text",
                            value: "{ticket_value}",
                            placeholder: "Sale or receipt number",
                            aria_label: "Sale or receipt number",
                            oninput: move |evt| ticket_text.set(evt.value()),
                            onkeydown: move |event| {
                                if event.key() == Key::Named(NamedKey::Enter) {
                                    let query = ticket_text.read().trim().to_owned();
                                    if erpx_pos_product_ui::screens::lookup_ready(&query) {
                                        ticket_id.set(Some(query));
                                    }
                                }
                            },
                        }
                        button {
                            class: "pos-btn pos-btn-ghost",
                            type: "button",
                            disabled: !erpx_pos_product_ui::screens::lookup_ready(&ticket_value),
                            onclick: move |_| {
                                let query = ticket_text.read().trim().to_owned();
                                if erpx_pos_product_ui::screens::lookup_ready(&query) {
                                    ticket_id.set(Some(query));
                                }
                            },
                            "Open ticket"
                        }
                    }
                }
            }
            if let Some(id) = &open_ticket {
                div { key: "pos-ticket-{id}",
                    TicketView { port: view.clone(), slug: slug.clone(), id: id.clone() }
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
        assert_eq!(all.len(), 6);
        for (index, tab) in all.iter().enumerate() {
            assert!(!tab.label().is_empty());
            assert!(!all[..index].iter().any(|seen| seen.key() == tab.key()));
            assert!(!all[..index].iter().any(|seen| seen.label() == tab.label()));
        }
    }
}
