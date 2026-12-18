use std::sync::Arc;

use dioxus::prelude::*;
use erpx_sales_product_ui::{
    FollowupList, FollowupRecord, HttpSalesPort, OrderList, OrderRecord, PricingList,
    PricingRecord, QuoteList, QuoteRecord, SalesHome, SalesPort, ServiceCatalogue,
};

#[derive(Clone)]
struct Port(Arc<dyn SalesPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Home,
    Quotes,
    Quote,
    Orders,
    Order,
    Pricing,
    Price,
    Services,
    Followups,
    Followup,
}

impl Screen {
    fn all() -> [Screen; 10] {
        [
            Screen::Home,
            Screen::Quotes,
            Screen::Quote,
            Screen::Orders,
            Screen::Order,
            Screen::Pricing,
            Screen::Price,
            Screen::Services,
            Screen::Followups,
            Screen::Followup,
        ]
    }

    fn key(self) -> &'static str {
        match self {
            Screen::Home => "sal-home",
            Screen::Quotes => "sal-quotes",
            Screen::Quote => "sal-quote",
            Screen::Orders => "sal-orders",
            Screen::Order => "sal-order",
            Screen::Pricing => "sal-pricing",
            Screen::Price => "sal-price",
            Screen::Services => "sal-services",
            Screen::Followups => "sal-followups",
            Screen::Followup => "sal-followup",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Screen::Home => "Home",
            Screen::Quotes => "Quotations",
            Screen::Quote => "Quotation",
            Screen::Orders => "Sales orders",
            Screen::Order => "Sales order",
            Screen::Pricing => "Pricing",
            Screen::Price => "Price list",
            Screen::Services => "Services",
            Screen::Followups => "Follow-ups",
            Screen::Followup => "Follow-up",
        }
    }
}

fn ready(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty() && text.chars().count() <= 100
}

fn lookup(
    title: &'static str,
    open: &'static str,
    mut text: Signal<String>,
    mut picked: Signal<Option<String>>,
) -> Element {
    let value = text.read().clone();
    rsx! {
        div { class: "sal-root",
            section { class: "sal-card", aria_label: "{title}",
                h2 { class: "sal-h2", "{title}" }
                input {
                    class: "sal-input",
                    type: "text",
                    value: "{value}",
                    placeholder: "{title} number or ID",
                    aria_label: "{title} number or ID",
                    oninput: move |evt| text.set(evt.value()),
                    onkeydown: move |event| {
                        if event.key() == Key::Named(NamedKey::Enter) {
                            let query = text.read().trim().to_owned();
                            if ready(&query) {
                                picked.set(Some(query));
                            }
                        }
                    },
                }
                button {
                    class: "sal-btn sal-btn-ghost",
                    type: "button",
                    disabled: !ready(&value),
                    onclick: move |_| {
                        let query = text.read().trim().to_owned();
                        if ready(&query) {
                            picked.set(Some(query));
                        }
                    },
                    "{open}"
                }
            }
        }
    }
}

#[component]
fn HomeView(port: Port, slug: String) -> Element {
    SalesHome(port.0, slug)
}

#[component]
fn QuotesView(port: Port, slug: String) -> Element {
    QuoteList(port.0, slug)
}

#[component]
fn QuoteView(port: Port, slug: String, id: String) -> Element {
    QuoteRecord(port.0, slug, id)
}

#[component]
fn OrdersView(port: Port, slug: String) -> Element {
    OrderList(port.0, slug)
}

#[component]
fn OrderView(port: Port, slug: String, id: String) -> Element {
    OrderRecord(port.0, slug, id)
}

#[component]
fn PricingView(port: Port, slug: String) -> Element {
    PricingList(port.0, slug)
}

#[component]
fn PriceView(port: Port, slug: String, id: String) -> Element {
    PricingRecord(port.0, slug, id)
}

#[component]
fn ServicesView(port: Port, slug: String) -> Element {
    ServiceCatalogue(port.0, slug)
}

#[component]
fn FollowupsView(port: Port, slug: String) -> Element {
    FollowupList(port.0, slug)
}

#[component]
fn FollowupView(port: Port, slug: String, id: String) -> Element {
    FollowupRecord(port.0, slug, id)
}

#[component]
pub fn SalesStandalone() -> Element {
    let stand = crate::select::stand("SALES");
    let mut http = HttpSalesPort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    );
    if let Some(context) = crate::select::context("SALES") {
        http = http.with_context(context);
    }
    let port: Arc<dyn SalesPort> = Arc::new(http);
    let slug = stand.slug;
    let mut screen = use_signal(|| Screen::Home);
    let quote_text = use_signal(String::new);
    let quote_id = use_signal(|| None::<String>);
    let order_text = use_signal(String::new);
    let order_id = use_signal(|| None::<String>);
    let price_text = use_signal(String::new);
    let price_id = use_signal(|| None::<String>);
    let followup_text = use_signal(String::new);
    let followup_id = use_signal(|| None::<String>);
    let active = *screen.read();
    let open_quote = quote_id.read().clone();
    let open_order = order_id.read().clone();
    let open_price = price_id.read().clone();
    let open_followup = followup_id.read().clone();
    let view = Port(port.clone());
    let body = match active {
        Screen::Home => rsx! {
            div { key: "{active.key()}",
                HomeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Quotes => rsx! {
            div { key: "{active.key()}",
                QuotesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Quote => rsx! {
            { lookup("Quotation", "Open quotation", quote_text, quote_id) }
            if let Some(id) = &open_quote {
                div { key: "sal-quote-{id}",
                    QuoteView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Orders => rsx! {
            div { key: "{active.key()}",
                OrdersView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Order => rsx! {
            { lookup("Sales order", "Open sales order", order_text, order_id) }
            if let Some(id) = &open_order {
                div { key: "sal-order-{id}",
                    OrderView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Pricing => rsx! {
            div { key: "{active.key()}",
                PricingView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Price => rsx! {
            { lookup("Price list", "Open price list", price_text, price_id) }
            if let Some(id) = &open_price {
                div { key: "sal-price-{id}",
                    PriceView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Services => rsx! {
            div { key: "{active.key()}",
                ServicesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Followups => rsx! {
            div { key: "{active.key()}",
                FollowupsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Followup => rsx! {
            { lookup("Follow-up", "Open follow-up", followup_text, followup_id) }
            if let Some(id) = &open_followup {
                div { key: "sal-followup-{id}",
                    FollowupView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
    };
    rsx! {
        nav { aria_label: "Sales screens",
            for tab in Screen::all() {
                button {
                    key: "{tab.key()}",
                    class: if tab == active { "sal-btn" } else { "sal-btn sal-btn-ghost" },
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
    use super::{Screen, ready};

    #[test]
    fn every_screen_has_unique_key_and_label() {
        let all = Screen::all();
        assert_eq!(all.len(), 10);
        for (index, tab) in all.iter().enumerate() {
            assert!(!tab.label().is_empty());
            assert!(!all[..index].iter().any(|seen| seen.key() == tab.key()));
            assert!(!all[..index].iter().any(|seen| seen.label() == tab.label()));
        }
    }

    #[test]
    fn lookup_ready_needs_short_nonblank_text() {
        assert!(ready("QT-1"));
        assert!(ready("  QT-1  "));
        assert!(!ready(""));
        assert!(!ready("   "));
        assert!(!ready(&"x".repeat(101)));
    }
}
