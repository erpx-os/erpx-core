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
                            let query = text.read().trim().to_owned();
                            if ready(&query) {
                                picked.set(Some(query));
                            }
                        }
                    },
                }
                button {
                    class: "fin-btn fin-btn-ghost",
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
    let slug = stand.slug;
    let mut screen = use_signal(|| Screen::Home);
    let invoice_text = use_signal(String::new);
    let invoice_id = use_signal(|| None::<String>);
    let journal_text = use_signal(String::new);
    let journal_id = use_signal(|| None::<String>);
    let payment_text = use_signal(String::new);
    let payment_id = use_signal(|| None::<String>);
    let refund_text = use_signal(String::new);
    let refund_id = use_signal(|| None::<String>);
    let active = *screen.read();
    let open_invoice = invoice_id.read().clone();
    let open_journal = journal_id.read().clone();
    let open_payment = payment_id.read().clone();
    let open_refund = refund_id.read().clone();
    let view = Port(port.clone());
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
    use super::{ready, Screen};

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
    fn lookup_ready_needs_short_nonblank_text() {
        assert!(ready("INV-1"));
        assert!(ready("  INV-1  "));
        assert!(!ready(""));
        assert!(!ready("   "));
        assert!(!ready(&"x".repeat(101)));
    }
}
