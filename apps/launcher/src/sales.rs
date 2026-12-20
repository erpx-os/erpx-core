use std::sync::Arc;

use dioxus::prelude::*;
use erpx_sales_product_ui::{
    DocumentNotes, FollowupList, FollowupRecord, HttpSalesPort, InitialStockRecord,
    InitialStockSettings, InvoiceSettlement, NotificationRecord, NotificationSettings, OrderList,
    OrderRecord, PostingSettings, PricingList, PricingRecord, QuoteList, QuoteRecord,
    SalesCustomers, SalesHome, SalesPipeline, SalesPort, SalesReports, SalesReturns, SalesToday,
    ServiceCatalogue,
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
    Customers,
    Returns,
    Settlement,
    PostingSettings,
    SalesToday,
    DocumentNotes,
    InitialStockRecord,
    InitialStockSettings,
    NotificationRecord,
    NotificationSettings,
    SalesPipeline,
    SalesReports,
}

impl Screen {
    fn all() -> [Screen; 22] {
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
            Screen::Customers,
            Screen::Returns,
            Screen::Settlement,
            Screen::PostingSettings,
            Screen::SalesToday,
            Screen::DocumentNotes,
            Screen::InitialStockRecord,
            Screen::InitialStockSettings,
            Screen::NotificationRecord,
            Screen::NotificationSettings,
            Screen::SalesPipeline,
            Screen::SalesReports,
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
            Screen::Customers => "sal-customers",
            Screen::Returns => "sal-returns",
            Screen::Settlement => "sal-settlement",
            Screen::PostingSettings => "sal-posting",
            Screen::SalesToday => "sal-today",
            Screen::DocumentNotes => "sal-notes",
            Screen::InitialStockRecord => "sal-initial-stock-count",
            Screen::InitialStockSettings => "sal-initial-stock",
            Screen::NotificationRecord => "sal-notification",
            Screen::NotificationSettings => "sal-notifications",
            Screen::SalesPipeline => "sal-pipeline",
            Screen::SalesReports => "sal-reports",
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
            Screen::Customers => "Customers",
            Screen::Returns => "Returns",
            Screen::Settlement => "Invoice settlement",
            Screen::PostingSettings => "Posting settings",
            Screen::SalesToday => "Today",
            Screen::DocumentNotes => "Document notes",
            Screen::InitialStockRecord => "Initial stock count",
            Screen::InitialStockSettings => "Initial stock settings",
            Screen::NotificationRecord => "Notification",
            Screen::NotificationSettings => "Notifications",
            Screen::SalesPipeline => "Pipeline",
            Screen::SalesReports => "Reports",
        }
    }
}

fn id_ok(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty()
        && text.chars().count() <= 200
        && !text.contains('/')
        && !text.contains('\\')
        && !text
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
}

fn clean_id(text: &str) -> Option<String> {
    let text = text.trim();
    id_ok(text).then(|| text.to_owned())
}

fn slug_ok(text: &str) -> bool {
    !text.is_empty()
        && text.len() <= 128
        && text.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_' || byte == b'-'
        })
}

fn path_slug(raw: &str) -> Option<String> {
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    let mut parts = path.split('/');
    if parts.next() != Some("") || parts.next() != Some("sales") {
        return None;
    }
    let slug = parts.next()?;
    slug_ok(slug).then(|| slug.to_owned())
}

fn holding_slug(mounted: &str, raw: Option<&str>) -> Option<String> {
    let from_path = raw.and_then(path_slug);
    if slug_ok(mounted) {
        return (from_path.is_none() || from_path.as_deref() == Some(mounted))
            .then(|| mounted.to_owned());
    }
    from_path
}

fn resolve_context(
    live: Option<erpx_client::Context>,
    fallback: Option<erpx_client::Context>,
) -> Result<Option<erpx_client::Context>, ()> {
    if let (Some(live), Some(fallback)) = (&live, &fallback) {
        let contested = live.company() != fallback.company()
            || live.assignment() != fallback.assignment()
            || live.revision() != fallback.revision()
            || live.assignment_version() != fallback.assignment_version()
            || matches!((live.branch(), fallback.branch()), (Some(a), Some(b)) if a != b)
            || matches!(
                (live.department(), fallback.department()),
                (Some(a), Some(b)) if a != b
            );
        if contested {
            return Err(());
        }
    }
    Ok(live.or(fallback))
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Link {
    Quote(String),
    Order(String),
    Price(String),
    Followup(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    Nav,
    Link(Link),
    Unavailable,
}

fn entry_for(slug: &str, raw: Option<String>) -> Entry {
    let Some(raw) = raw else {
        return Entry::Nav;
    };
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    if !path.starts_with("/sales/") {
        return Entry::Nav;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 3 && parts[1] == "sales" && parts[2] == slug {
        return Entry::Nav;
    }
    if parts.len() != 5 || parts[0] != "" || parts[1] != "sales" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let id = parts[4];
    if id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    match parts[3] {
        "quote" => Entry::Link(Link::Quote(id.to_owned())),
        "order" => Entry::Link(Link::Order(id.to_owned())),
        "price" => Entry::Link(Link::Price(id.to_owned())),
        "followup" => Entry::Link(Link::Followup(id.to_owned())),
        _ => Entry::Unavailable,
    }
}

fn raw_route(slug: &str) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        let location = web_sys::window()?.location();
        let raw = format!(
            "{}{}{}",
            location.pathname().ok()?,
            location.search().unwrap_or_default(),
            location.hash().unwrap_or_default()
        );
        Some(raw)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if let Some(route) = crate::select::setting("ERPX_SALES_ROUTE") {
            return Some(route);
        }
        synthesized_route(slug)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Gate {
    Open(erpx_client::Context),
    SignInRequired,
}

fn gate(context: Option<erpx_client::Context>) -> Gate {
    match context {
        Some(context) => Gate::Open(context),
        None => Gate::SignInRequired,
    }
}

#[cfg(target_arch = "wasm32")]
fn company_selector() -> Option<String> {
    crate::select::stored_company_selector()
}

#[cfg(not(target_arch = "wasm32"))]
fn company_selector() -> Option<String> {
    None
}

fn live_context(
    base: &str,
    slug: &str,
    headers: &[(String, String)],
) -> (Option<erpx_client::Context>, Option<String>) {
    let mut inbox = erpx_client::HttpInbox::new(
        base.to_owned(),
        slug.to_owned(),
        headers.to_vec(),
        erpx_ui::live_transport(),
    )
    .with_requested_company(company_selector());
    let _ = inbox.bootstrap();
    let user_id = inbox
        .work_context()
        .and_then(|work| work.user_id().map(str::to_owned));
    (inbox.context().cloned(), user_id)
}

fn synthesized_route(slug: &str) -> Option<String> {
    if slug.is_empty() {
        return None;
    }
    if let Some(id) =
        crate::select::setting("ERPX_SALES_QUOTE_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/sales/{slug}/quote/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_SALES_ORDER_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/sales/{slug}/order/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_SALES_PRICE_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/sales/{slug}/price/{id}"));
    }
    crate::select::setting("ERPX_SALES_FOLLOWUP_ID")
        .and_then(|value| clean_id(&value))
        .map(|id| format!("/sales/{slug}/followup/{id}"))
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
                            if let Some(query) = clean_id(&text.read()) {
                                picked.set(Some(query));
                            }
                        }
                    },
                }
                button {
                    class: "sal-btn sal-btn-ghost",
                    type: "button",
                    disabled: !id_ok(&value),
                    onclick: move |_| {
                        if let Some(query) = clean_id(&text.read()) {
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
fn SalesCustomersView(port: Port, slug: String) -> Element {
    SalesCustomers(port.0, slug)
}

#[component]
fn SalesReturnsView(port: Port, slug: String) -> Element {
    SalesReturns(port.0, slug)
}

#[component]
fn InvoiceSettlementView(port: Port, slug: String) -> Element {
    InvoiceSettlement(port.0, slug)
}

#[component]
fn PostingSettingsView(port: Port, slug: String) -> Element {
    PostingSettings(port.0, slug)
}

#[component]
fn SalesTodayView(port: Port, slug: String) -> Element {
    SalesToday(port.0, slug)
}

#[component]
fn DocumentNotesView(port: Port, slug: String, id: String) -> Element {
    DocumentNotes(port.0, slug, id)
}

#[component]
fn InitialStockRecordView(port: Port, slug: String, id: String) -> Element {
    InitialStockRecord(port.0, slug, id)
}

#[component]
fn InitialStockSettingsView(port: Port, slug: String) -> Element {
    InitialStockSettings(port.0, slug)
}

#[component]
fn NotificationRecordView(port: Port, slug: String, id: String) -> Element {
    NotificationRecord(port.0, slug, id)
}

#[component]
fn NotificationSettingsView(port: Port, slug: String) -> Element {
    NotificationSettings(port.0, slug)
}

#[component]
fn SalesPipelineView(port: Port, slug: String) -> Element {
    SalesPipeline(port.0, slug)
}

#[component]
fn SalesReportsView(port: Port, slug: String) -> Element {
    SalesReports(port.0, slug)
}

#[component]
pub fn SalesStandalone() -> Element {
    let stand = crate::select::stand("SALES");
    let fallback = match crate::select::context_checked("SALES") {
        Ok(context) => context,
        Err(problem) => {
            let problem = problem.to_string();
            return rsx! {
                div { class: "sal-root",
                    section { class: "sal-card", aria_label: "Sales configuration unavailable",
                        h2 { class: "sal-h2", "Configuration unavailable" }
                        p { class: "sal-muted", "Sales configuration is incomplete or invalid ({problem}). Fix the configuration and reopen Sales." }
                    }
                }
            };
        }
    };
    let raw = raw_route(&stand.slug);
    let Some(slug) = holding_slug(&stand.slug, raw.as_deref()) else {
        return rsx! {
            div { class: "sal-root",
                section { class: "sal-card", aria_label: "Sales workspace unavailable",
                    h2 { class: "sal-h2", "Workspace unavailable" }
                    p { class: "sal-muted", "No holding workspace could be identified for Sales. Open Sales from a holding workspace link and sign in there." }
                }
            }
        };
    };
    let held = use_signal(|| live_context(&stand.base, &slug, &stand.headers));
    let (held_context, held_user) = held.read().clone();
    let context = match resolve_context(held_context, fallback) {
        Ok(context) => context,
        Err(()) => {
            return rsx! {
                div { class: "sal-root",
                    section { class: "sal-card", aria_label: "Sales sign in required",
                        h2 { class: "sal-h2", "Sign in required" }
                        p { class: "sal-muted", "The signed-in workspace and the configured workspace disagree. Sign in again and choose one company workspace to open Sales." }
                    }
                }
            };
        }
    };
    let Gate::Open(context) = gate(context) else {
        return rsx! {
            div { class: "sal-root",
                section { class: "sal-card", aria_label: "Sales sign in required",
                    h2 { class: "sal-h2", "Sign in required" }
                    p { class: "sal-muted", "Sign in and choose a company workspace to open Sales." }
                }
            }
        };
    };
    let mut http = HttpSalesPort::new(
        stand.base,
        slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    )
    .with_context(context);
    if let Some(user_id) = held_user {
        http = http.with_context_user(user_id);
    }
    let port: Arc<dyn SalesPort> = Arc::new(http);
    let entry = entry_for(&slug, raw);
    let linked_screen = match &entry {
        Entry::Link(Link::Quote(_)) => Screen::Quote,
        Entry::Link(Link::Order(_)) => Screen::Order,
        Entry::Link(Link::Price(_)) => Screen::Price,
        Entry::Link(Link::Followup(_)) => Screen::Followup,
        Entry::Nav | Entry::Unavailable => Screen::Home,
    };
    let linked_quote = match &entry {
        Entry::Link(Link::Quote(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_order = match &entry {
        Entry::Link(Link::Order(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_price = match &entry {
        Entry::Link(Link::Price(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_followup = match &entry {
        Entry::Link(Link::Followup(id)) => Some(id.clone()),
        _ => None,
    };
    let mut screen = use_signal(|| linked_screen);
    let quote_text = use_signal(|| linked_quote.clone().unwrap_or_default());
    let quote_id = use_signal(|| linked_quote.clone());
    let order_text = use_signal(|| linked_order.clone().unwrap_or_default());
    let order_id = use_signal(|| linked_order.clone());
    let price_text = use_signal(|| linked_price.clone().unwrap_or_default());
    let price_id = use_signal(|| linked_price.clone());
    let followup_text = use_signal(|| linked_followup.clone().unwrap_or_default());
    let followup_id = use_signal(|| linked_followup.clone());
    let notes_text = use_signal(String::new);
    let notes_id = use_signal(|| None::<String>);
    let notification_text = use_signal(String::new);
    let notification_id = use_signal(|| None::<String>);
    let stock_text = use_signal(String::new);
    let stock_id = use_signal(|| None::<String>);
    let active = *screen.read();
    let open_quote = quote_id.read().clone();
    let open_order = order_id.read().clone();
    let open_price = price_id.read().clone();
    let open_followup = followup_id.read().clone();
    let open_notes = notes_id.read().clone();
    let open_notification = notification_id.read().clone();
    let open_stock = stock_id.read().clone();
    let view = Port(port.clone());
    if entry == Entry::Unavailable {
        return rsx! {
            div { class: "sal-root",
                section { class: "sal-card", aria_label: "Sales record link unavailable",
                    h2 { class: "sal-h2", "Record link unavailable" }
                    p { class: "sal-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                }
            }
        };
    }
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
        Screen::Customers => rsx! {
            div { key: "{active.key()}",
                SalesCustomersView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Returns => rsx! {
            div { key: "{active.key()}",
                SalesReturnsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Settlement => rsx! {
            div { key: "{active.key()}",
                InvoiceSettlementView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::PostingSettings => rsx! {
            div { key: "{active.key()}",
                PostingSettingsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::SalesToday => rsx! {
            div { key: "{active.key()}",
                SalesTodayView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::DocumentNotes => rsx! {
            { lookup("Document notes", "Open document notes", notes_text, notes_id) }
            if let Some(id) = &open_notes {
                div { key: "sal-notes-{id}",
                    DocumentNotesView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::InitialStockRecord => rsx! {
            { lookup("Initial stock count", "Open initial stock count", stock_text, stock_id) }
            if let Some(id) = &open_stock {
                div { key: "sal-initial-stock-count-{id}",
                    InitialStockRecordView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::InitialStockSettings => rsx! {
            div { key: "{active.key()}",
                InitialStockSettingsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::NotificationRecord => rsx! {
            { lookup("Notification", "Open notification", notification_text, notification_id) }
            if let Some(id) = &open_notification {
                div { key: "sal-notification-{id}",
                    NotificationRecordView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::NotificationSettings => rsx! {
            div { key: "{active.key()}",
                NotificationSettingsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::SalesPipeline => rsx! {
            div { key: "{active.key()}",
                SalesPipelineView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::SalesReports => rsx! {
            div { key: "{active.key()}",
                SalesReportsView { port: view.clone(), slug: slug.clone() }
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
    use super::{
        Entry, Gate, Link, Screen, clean_id, entry_for, gate, holding_slug, id_ok, path_slug,
        resolve_context, slug_ok,
    };

    #[test]
    fn every_screen_has_unique_key_and_label() {
        let all = Screen::all();
        assert_eq!(all.len(), 22);
        for (index, tab) in all.iter().enumerate() {
            assert!(!tab.label().is_empty());
            assert!(!all[..index].iter().any(|seen| seen.key() == tab.key()));
            assert!(!all[..index].iter().any(|seen| seen.label() == tab.label()));
        }
    }

    #[test]
    fn lookup_open_requires_a_bounded_valid_id() {
        assert!(id_ok("QT-1"));
        assert!(id_ok("  QT-1  "));
        assert!(id_ok(&"x".repeat(200)));
        assert!(!id_ok(""));
        assert!(!id_ok("   "));
        assert!(!id_ok("QT\n1"));
        assert!(!id_ok("QT 1"));
        assert!(!id_ok("QT/1"));
        assert!(!id_ok("QT\\1"));
        assert!(!id_ok(&"x".repeat(201)));
        assert_eq!(clean_id("  QT-1  ").as_deref(), Some("QT-1"));
        assert_eq!(clean_id(""), None);
        assert_eq!(clean_id("   "), None);
        assert_eq!(clean_id("QT 1"), None);
        assert_eq!(clean_id(&"x".repeat(201)), None);
    }

    #[test]
    fn entry_links_open_typed_records_in_the_matching_workspace() {
        assert_eq!(entry_for("acme", None), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/sales/acme/quote/q1".to_owned())),
            Entry::Link(Link::Quote("q1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/sales/acme/order/o1".to_owned())),
            Entry::Link(Link::Order("o1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/sales/acme/price/p1".to_owned())),
            Entry::Link(Link::Price("p1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/sales/acme/followup/f1".to_owned())),
            Entry::Link(Link::Followup("f1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/sales/acme/quote/q1?tab=lines".to_owned())),
            Entry::Link(Link::Quote("q1".to_owned()))
        );
        assert_eq!(entry_for("acme", Some("/".to_owned())), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/sales/acme".to_owned())),
            Entry::Nav
        );
        assert_eq!(entry_for("acme", Some("/nowhere".to_owned())), Entry::Nav);
    }

    #[test]
    fn entry_fails_closed_on_unscoped_or_malformed_record_links() {
        assert_eq!(
            entry_for("acme", Some("/sales/other/quote/q1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/sales/acme/quote/".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/sales/acme/quote".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/sales/acme/bogus/record-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/sales//acme/quote/q1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/sales/acme/quote/has space".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/sales/acme/order/{}", "x".repeat(201)))
            ),
            Entry::Unavailable
        );
    }

    #[test]
    fn gate_requires_a_live_context_and_open_carries_the_four_stamps() {
        assert_eq!(gate(None), Gate::SignInRequired);
        let context =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        let Gate::Open(open) = gate(Some(context)) else {
            panic!("held context must open the gate");
        };
        assert_eq!(open.company(), "co-acme");
        assert_eq!(open.assignment(), "as-7");
        assert_eq!(open.revision(), 4);
        assert_eq!(open.assignment_version(), 2);
    }

    #[test]
    fn holding_slug_derives_from_the_link_when_the_host_carries_none() {
        assert!(slug_ok("acme"));
        assert!(slug_ok("a1-b_c"));
        assert!(slug_ok(&"x".repeat(128)));
        assert!(!slug_ok(""));
        assert!(!slug_ok("ACME"));
        assert!(!slug_ok("ac.me"));
        assert!(!slug_ok("ac me"));
        assert!(!slug_ok(&"x".repeat(129)));
        assert_eq!(path_slug("/sales/acme/quote/q1").as_deref(), Some("acme"));
        assert_eq!(path_slug("/sales/acme?x=1").as_deref(), Some("acme"));
        assert_eq!(path_slug("/sales/"), None);
        assert_eq!(path_slug("/sales//quote/q1"), None);
        assert_eq!(path_slug("/nowhere/acme"), None);
        assert_eq!(holding_slug("acme", None), Some("acme".to_owned()));
        assert_eq!(
            holding_slug("acme", Some("/sales/acme/quote/q1")),
            Some("acme".to_owned())
        );
        assert_eq!(
            holding_slug("acme", Some("/sales/acme")),
            Some("acme".to_owned())
        );
        assert_eq!(
            holding_slug("", Some("/sales/acme/quote/q1")),
            Some("acme".to_owned())
        );
        assert_eq!(
            holding_slug("ACME", Some("/sales/acme/quote/q1")),
            Some("acme".to_owned())
        );
    }

    #[test]
    fn holding_slug_fails_closed_on_conflicting_or_absent_slugs() {
        assert_eq!(holding_slug("acme", Some("/sales/other/quote/q1")), None);
        assert_eq!(holding_slug("", None), None);
        assert_eq!(holding_slug("", Some("/")), None);
        assert_eq!(holding_slug("", Some("/?product=sales")), None);
        assert_eq!(holding_slug("", Some("/sales//quote/q1")), None);
        assert_eq!(holding_slug("", Some("/sales/ACME/quote/q1")), None);
        assert_eq!(holding_slug("", Some("/sales/ac.me/quote/q1")), None);
        assert_eq!(
            entry_for(
                &holding_slug("", Some("/sales/acme/quote/q1")).expect("derived slug"),
                Some("/sales/acme/quote/q1".to_owned())
            ),
            Entry::Link(Link::Quote("q1".to_owned()))
        );
    }

    #[test]
    fn resolve_context_rejects_contested_stamps_and_keeps_agreeing_ones() {
        let live = erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("live");
        let agreeing =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, Some("main".to_owned()), None).expect("agree");
        let other_company =
            erpx_client::Context::new("co-other", "as-7", 4, 2, None, None).expect("other");
        let stale_revision =
            erpx_client::Context::new("co-acme", "as-7", 3, 2, None, None).expect("stale");
        assert_eq!(resolve_context(None, None), Ok(None));
        assert_eq!(resolve_context(Some(live.clone()), None), Ok(Some(live.clone())));
        assert_eq!(resolve_context(None, Some(live.clone())), Ok(Some(live.clone())));
        assert!(resolve_context(Some(agreeing.clone()), Some(live.clone())).is_ok());
        assert_eq!(
            resolve_context(Some(agreeing), Some(live.clone())),
            Ok(Some(
                erpx_client::Context::new("co-acme", "as-7", 4, 2, Some("main".to_owned()), None)
                    .expect("agree")
            ))
        );
        assert_eq!(resolve_context(Some(other_company), Some(live.clone())), Err(()));
        assert_eq!(resolve_context(Some(live), Some(stale_revision)), Err(()));
    }

    #[test]
    fn resolve_context_rejects_conflicting_populated_branch_and_department() {
        fn context(branch: Option<&str>, department: Option<&str>) -> erpx_client::Context {
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                branch.map(|value| value.to_owned()),
                department.map(|value| value.to_owned()),
            )
            .expect("context")
        }
        let live = context(Some("main"), Some("ops"));
        assert_eq!(
            resolve_context(Some(context(Some("east"), Some("ops"))), Some(live.clone())),
            Err(())
        );
        assert_eq!(
            resolve_context(Some(live.clone()), Some(context(Some("east"), Some("ops")))),
            Err(())
        );
        assert_eq!(
            resolve_context(
                Some(context(Some("main"), Some("sales"))),
                Some(live.clone())
            ),
            Err(())
        );
        assert_eq!(
            resolve_context(
                Some(live.clone()),
                Some(context(Some("main"), Some("sales")))
            ),
            Err(())
        );
        assert_eq!(
            resolve_context(
                Some(context(Some("east"), Some("sales"))),
                Some(live.clone())
            ),
            Err(())
        );
        assert_eq!(
            resolve_context(
                Some(context(Some("east"), None)),
                Some(context(Some("main"), None))
            ),
            Err(())
        );
        assert_eq!(
            resolve_context(
                Some(context(None, Some("sales"))),
                Some(context(None, Some("ops")))
            ),
            Err(())
        );
        assert_eq!(
            resolve_context(Some(context(Some("main"), Some("ops"))), Some(live.clone())),
            Ok(Some(live.clone()))
        );
        assert_eq!(
            resolve_context(
                Some(context(Some("main"), None)),
                Some(context(Some("main"), Some("ops")))
            ),
            Ok(Some(context(Some("main"), None)))
        );
        assert_eq!(
            resolve_context(Some(context(None, Some("ops"))), Some(live.clone())),
            Ok(Some(context(None, Some("ops"))))
        );
        assert_eq!(
            resolve_context(Some(live.clone()), Some(context(None, None))),
            Ok(Some(live.clone()))
        );
        assert_eq!(
            resolve_context(Some(context(None, None)), Some(live.clone())),
            Ok(Some(context(None, None)))
        );
        assert_eq!(
            resolve_context(Some(live.clone()), None),
            Ok(Some(live.clone()))
        );
        assert_eq!(
            resolve_context(None, Some(live.clone())),
            Ok(Some(live.clone()))
        );
    }

    #[test]
    fn standalone_mount_bootstraps_and_gates_before_any_sales_fetch() {
        let source = include_str!("sales.rs");
        let start = source.find("pub fn SalesStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot = mount.find("live_context").expect("bootstrap");
        let gate_at = mount.find("Gate::Open").expect("gate");
        let port = mount.find("HttpSalesPort::new").expect("port");
        let view = mount.find("HomeView").expect("view");
        assert!(boot < gate_at && gate_at < port && port < view);
        assert!(mount.contains(".with_context(context)"));
        assert!(mount.contains(".with_context_user(user_id)"));
        assert!(mount.contains("Sign in required"));
        let checked = mount.find("context_checked").expect("checked context");
        let derived = mount.find("holding_slug").expect("derived slug");
        let resolved = mount.find("resolve_context").expect("resolved context");
        assert!(checked < port && derived < port && resolved < gate_at);
        assert!(mount.contains("Workspace unavailable"));
        assert!(mount.contains("Configuration unavailable"));
    }

    #[test]
    fn standalone_mounts_posting_settings_behind_the_gate() {
        let source = include_str!("sales.rs");
        let start = source.find("pub fn SalesStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let at = mount.find("PostingSettingsView").expect("mounted view");
        assert!(gate_at < at, "PostingSettingsView must mount behind the gate");
        assert_eq!(Screen::PostingSettings.key(), "sal-posting");
        assert_eq!(Screen::PostingSettings.label(), "Posting settings");
    }

    #[test]
    fn standalone_mounts_sales_today_behind_the_gate() {
        let source = include_str!("sales.rs");
        let start = source.find("pub fn SalesStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        let at = mount.find("SalesTodayView").expect("mounted view");
        assert!(gate_at < at, "SalesTodayView must mount behind the gate");
        assert_eq!(Screen::SalesToday.key(), "sal-today");
        assert_eq!(Screen::SalesToday.label(), "Today");
    }

    #[test]
    fn standalone_mounts_parity_views_behind_the_gate() {
        let source = include_str!("sales.rs");
        let start = source.find("pub fn SalesStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let gate_at = mount.find("Gate::Open").expect("gate");
        for view in [
            "DocumentNotesView",
            "InitialStockRecordView",
            "InitialStockSettingsView",
            "NotificationRecordView",
            "NotificationSettingsView",
            "SalesPipelineView",
            "SalesReportsView",
        ] {
            let at = mount.find(view).expect("mounted view");
            assert!(gate_at < at, "{view} must mount behind the gate");
        }
        assert_eq!(Screen::DocumentNotes.key(), "sal-notes");
        assert_eq!(Screen::DocumentNotes.label(), "Document notes");
        assert_eq!(Screen::InitialStockRecord.key(), "sal-initial-stock-count");
        assert_eq!(Screen::InitialStockRecord.label(), "Initial stock count");
        assert_eq!(Screen::InitialStockSettings.key(), "sal-initial-stock");
        assert_eq!(Screen::InitialStockSettings.label(), "Initial stock settings");
        assert_eq!(Screen::NotificationRecord.key(), "sal-notification");
        assert_eq!(Screen::NotificationRecord.label(), "Notification");
        assert_eq!(Screen::NotificationSettings.key(), "sal-notifications");
        assert_eq!(Screen::NotificationSettings.label(), "Notifications");
        assert_eq!(Screen::SalesPipeline.key(), "sal-pipeline");
        assert_eq!(Screen::SalesPipeline.label(), "Pipeline");
        assert_eq!(Screen::SalesReports.key(), "sal-reports");
        assert_eq!(Screen::SalesReports.label(), "Reports");
    }
}
