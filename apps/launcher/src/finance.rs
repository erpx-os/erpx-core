use std::sync::Arc;

use dioxus::prelude::*;
use erpx_finance_product_ui::{
    BankReconciliation, FinanceApp, FinanceHome, FinancePort, HttpFinancePort, InvoiceList,
    InvoiceRecord, JournalCreate, JournalList, JournalRecord, PaymentList, PaymentRecord,
    RefundList, RefundRecord,
};

#[derive(Clone)]
struct Port(Arc<dyn FinancePort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Home,
    Invoices,
    Invoice,
    Journals,
    NewJournal,
    Journal,
    Bank,
    Payments,
    Payment,
    Refunds,
    Refund,
    App,
}

impl Screen {
    fn all() -> [Screen; 12] {
        [
            Screen::Home,
            Screen::Invoices,
            Screen::Invoice,
            Screen::Journals,
            Screen::NewJournal,
            Screen::Journal,
            Screen::Bank,
            Screen::Payments,
            Screen::Payment,
            Screen::Refunds,
            Screen::Refund,
            Screen::App,
        ]
    }

    fn key(self) -> &'static str {
        match self {
            Screen::Home => "fin-home",
            Screen::Invoices => "fin-invoices",
            Screen::Invoice => "fin-invoice",
            Screen::Journals => "fin-journals",
            Screen::NewJournal => "fin-new-journal",
            Screen::Journal => "fin-journal",
            Screen::Bank => "fin-bank",
            Screen::Payments => "fin-payments",
            Screen::Payment => "fin-payment",
            Screen::Refunds => "fin-refunds",
            Screen::Refund => "fin-refund",
            Screen::App => "fin-app",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Screen::Home => "Home",
            Screen::Invoices => "Invoices",
            Screen::Invoice => "Invoice",
            Screen::Journals => "Journals",
            Screen::NewJournal => "New journal",
            Screen::Journal => "Journal",
            Screen::Bank => "Bank reconciliation",
            Screen::Payments => "Payments",
            Screen::Payment => "Payment",
            Screen::Refunds => "Refunds",
            Screen::Refund => "Refund",
            Screen::App => "Finance app",
        }
    }
}

fn id_ok(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty()
        && text.len() <= 128
        && text.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || byte == b'-'
                || byte == b'_'
                || byte == b'.'
                || byte == b':'
        })
}

fn clean_id(text: &str) -> Option<String> {
    let text = text.trim();
    id_ok(text).then(|| text.to_owned())
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Link {
    Invoice(String),
    Journal(String),
    Payment(String),
    Refund(String),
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
    if !path.starts_with("/finance/") {
        return Entry::Nav;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 3 && parts[1] == "finance" && parts[2] == slug {
        return Entry::Nav;
    }
    if parts.len() != 5 || parts[0] != "" || parts[1] != "finance" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let id = parts[4];
    if id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    match parts[3] {
        "invoice" => Entry::Link(Link::Invoice(id.to_owned())),
        "journal" => Entry::Link(Link::Journal(id.to_owned())),
        "payment" => Entry::Link(Link::Payment(id.to_owned())),
        "refund" => Entry::Link(Link::Refund(id.to_owned())),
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
        if let Some(route) = crate::select::setting("ERPX_FINANCE_ROUTE") {
            return Some(route);
        }
        synthesized_route(slug)
    }
}

fn synthesized_route(slug: &str) -> Option<String> {
    if slug.is_empty() {
        return None;
    }
    if let Some(id) = crate::select::setting("ERPX_FINANCE_INVOICE_ID")
        .and_then(|value| clean_id(&value))
    {
        return Some(format!("/finance/{slug}/invoice/{id}"));
    }
    if let Some(id) = crate::select::setting("ERPX_FINANCE_JOURNAL_ID")
        .and_then(|value| clean_id(&value))
    {
        return Some(format!("/finance/{slug}/journal/{id}"));
    }
    if let Some(id) = crate::select::setting("ERPX_FINANCE_PAYMENT_ID")
        .and_then(|value| clean_id(&value))
    {
        return Some(format!("/finance/{slug}/payment/{id}"));
    }
    crate::select::setting("ERPX_FINANCE_REFUND_ID")
        .and_then(|value| clean_id(&value))
        .map(|id| format!("/finance/{slug}/refund/{id}"))
}

fn lookup(
    title: &'static str,
    open: &'static str,
    mut text: Signal<String>,
    mut picked: Signal<Option<String>>,
) -> Element {
    let value = text.read().clone();
    rsx! {
        div { class: "fin-root",
            section { class: "fin-card", aria_label: "{title}",
                h2 { class: "fin-h2", "{title}" }
                input {
                    class: "fin-input",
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
                    class: "fin-btn fin-btn-ghost",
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
    FinanceHome(port.0, slug)
}

#[component]
fn InvoicesView(port: Port, slug: String) -> Element {
    InvoiceList(port.0, slug)
}

#[component]
fn InvoiceView(port: Port, slug: String, id: String) -> Element {
    InvoiceRecord(port.0, slug, id)
}

#[component]
fn JournalsView(port: Port, slug: String) -> Element {
    JournalList(port.0, slug)
}

#[component]
fn NewJournalView(port: Port, slug: String) -> Element {
    JournalCreate(port.0, slug)
}

#[component]
fn JournalView(port: Port, slug: String, id: String) -> Element {
    JournalRecord(port.0, slug, id)
}

#[component]
fn BankView(port: Port, slug: String) -> Element {
    BankReconciliation(port.0, slug)
}

#[component]
fn PaymentsView(port: Port, slug: String) -> Element {
    PaymentList(port.0, slug)
}

#[component]
fn PaymentView(port: Port, slug: String, id: String) -> Element {
    PaymentRecord(port.0, slug, id)
}

#[component]
fn RefundsView(port: Port, slug: String) -> Element {
    RefundList(port.0, slug)
}

#[component]
fn RefundView(port: Port, slug: String, id: String) -> Element {
    RefundRecord(port.0, slug, id)
}

#[component]
fn AppView(port: Port, slug: String) -> Element {
    FinanceApp(port.0, slug)
}

#[component]
pub fn FinanceStandalone() -> Element {
    let stand = crate::select::stand("FINANCE");
    let mut http = HttpFinancePort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    );
    if let Some(context) = crate::select::context("FINANCE") {
        http = http.with_context(context);
    }
    let port: Arc<dyn FinancePort> = Arc::new(http);
    let entry = entry_for(&stand.slug, raw_route(&stand.slug));
    let slug = stand.slug;
    let linked_screen = match &entry {
        Entry::Link(Link::Invoice(_)) => Screen::Invoice,
        Entry::Link(Link::Journal(_)) => Screen::Journal,
        Entry::Link(Link::Payment(_)) => Screen::Payment,
        Entry::Link(Link::Refund(_)) => Screen::Refund,
        Entry::Nav | Entry::Unavailable => Screen::Home,
    };
    let linked_invoice = match &entry {
        Entry::Link(Link::Invoice(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_journal = match &entry {
        Entry::Link(Link::Journal(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_payment = match &entry {
        Entry::Link(Link::Payment(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_refund = match &entry {
        Entry::Link(Link::Refund(id)) => Some(id.clone()),
        _ => None,
    };
    let mut screen = use_signal(|| linked_screen);
    let invoice_text = use_signal(|| linked_invoice.clone().unwrap_or_default());
    let invoice_id = use_signal(|| linked_invoice.clone());
    let journal_text = use_signal(|| linked_journal.clone().unwrap_or_default());
    let journal_id = use_signal(|| linked_journal.clone());
    let payment_text = use_signal(|| linked_payment.clone().unwrap_or_default());
    let payment_id = use_signal(|| linked_payment.clone());
    let refund_text = use_signal(|| linked_refund.clone().unwrap_or_default());
    let refund_id = use_signal(|| linked_refund.clone());
    let active = *screen.read();
    let open_invoice = invoice_id.read().clone();
    let open_journal = journal_id.read().clone();
    let open_payment = payment_id.read().clone();
    let open_refund = refund_id.read().clone();
    let view = Port(port.clone());
    if entry == Entry::Unavailable {
        return rsx! {
            div { class: "fin-root",
                section { class: "fin-card", aria_label: "Finance record link unavailable",
                    h2 { class: "fin-h2", "Record link unavailable" }
                    p { class: "fin-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
                }
            }
        };
    }
    let body = match active {
        Screen::Home => rsx! {
            div { key: "{Screen::Home.key()}",
                HomeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Invoices => rsx! {
            div { key: "{Screen::Invoices.key()}",
                InvoicesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Invoice => rsx! {
            { lookup("Invoice", "Open invoice", invoice_text, invoice_id) }
            if let Some(id) = &open_invoice {
                div { key: "fin-invoice-{id}",
                    InvoiceView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Journals => rsx! {
            div { key: "{Screen::Journals.key()}",
                JournalsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::NewJournal => rsx! {
            div { key: "{Screen::NewJournal.key()}",
                NewJournalView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Journal => rsx! {
            { lookup("Journal", "Open journal", journal_text, journal_id) }
            if let Some(id) = &open_journal {
                div { key: "fin-journal-{id}",
                    JournalView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Bank => rsx! {
            div { key: "{Screen::Bank.key()}",
                BankView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Payments => rsx! {
            div { key: "{Screen::Payments.key()}",
                PaymentsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Payment => rsx! {
            { lookup("Payment", "Open payment", payment_text, payment_id) }
            if let Some(id) = &open_payment {
                div { key: "fin-payment-{id}",
                    PaymentView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Refunds => rsx! {
            div { key: "{Screen::Refunds.key()}",
                RefundsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Refund => rsx! {
            { lookup("Refund", "Open refund", refund_text, refund_id) }
            if let Some(id) = &open_refund {
                div { key: "fin-refund-{id}",
                    RefundView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::App => rsx! {
            div { key: "{Screen::App.key()}",
                AppView { port: view.clone(), slug: slug.clone() }
            }
        },
    };
    rsx! {
        nav { class: "fin-tabs", aria_label: "Finance screens",
            for tab in Screen::all() {
                button {
                    key: "{tab.key()}",
                    class: if tab == active { "fin-tab fin-tab-active" } else { "fin-tab" },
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
mod screen_tests {
    use super::{Entry, Link, Screen, clean_id, entry_for, id_ok};

    #[test]
    fn every_screen_has_unique_key_and_label() {
        let all = Screen::all();
        assert_eq!(all.len(), 12);
        for (index, tab) in all.iter().enumerate() {
            assert!(!tab.label().is_empty());
            assert!(!all[..index].iter().any(|seen| seen.key() == tab.key()));
            assert!(!all[..index].iter().any(|seen| seen.label() == tab.label()));
        }
    }

    #[test]
    fn lookup_open_requires_a_bounded_valid_id() {
        assert!(id_ok("INV-1"));
        assert!(id_ok("  INV-1  "));
        assert!(id_ok("journal:2026.01_1"));
        assert!(id_ok(&"x".repeat(128)));
        assert!(!id_ok(""));
        assert!(!id_ok("   "));
        assert!(!id_ok("INV\n1"));
        assert!(!id_ok("INV 1"));
        assert!(!id_ok("INV/1"));
        assert!(!id_ok(&"x".repeat(129)));
        assert_eq!(clean_id("  INV-1  ").as_deref(), Some("INV-1"));
        assert_eq!(clean_id(""), None);
        assert_eq!(clean_id("   "), None);
        assert_eq!(clean_id("INV 1"), None);
        assert_eq!(clean_id(&"x".repeat(129)), None);
    }

    #[test]
    fn entry_links_open_typed_records_in_the_matching_workspace() {
        assert_eq!(entry_for("acme", None), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/finance/acme/invoice/inv-1".to_owned())),
            Entry::Link(Link::Invoice("inv-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/journal/jrn-1".to_owned())),
            Entry::Link(Link::Journal("jrn-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/payment/pay-1".to_owned())),
            Entry::Link(Link::Payment("pay-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/refund/ref-1".to_owned())),
            Entry::Link(Link::Refund("ref-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/invoice/inv-1?tab=pay".to_owned())),
            Entry::Link(Link::Invoice("inv-1".to_owned()))
        );
        assert_eq!(entry_for("acme", Some("/".to_owned())), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/finance/acme".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/nowhere".to_owned())),
            Entry::Nav
        );
    }

    #[test]
    fn entry_fails_closed_on_unscoped_or_malformed_record_links() {
        assert_eq!(
            entry_for("acme", Some("/finance/other/invoice/inv-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/invoice/".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/invoice".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/bogus/record-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/finance//acme/invoice/inv-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/finance/acme/invoice/has space".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/finance/acme/journal/{}", "x".repeat(129)))
            ),
            Entry::Unavailable
        );
    }
}
