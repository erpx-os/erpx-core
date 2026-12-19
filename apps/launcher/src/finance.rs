use std::sync::Arc;

use dioxus::prelude::*;
use erpx_finance_product_ui::{
    BankReconciliation, FinanceApp, FinanceHome, FinancePort, InvoiceList, InvoiceRecord,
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

const SCREEN_TAB_IDS: [&str; 12] = [
    "fx-fin-launcher-tab-0",
    "fx-fin-launcher-tab-1",
    "fx-fin-launcher-tab-2",
    "fx-fin-launcher-tab-3",
    "fx-fin-launcher-tab-4",
    "fx-fin-launcher-tab-5",
    "fx-fin-launcher-tab-6",
    "fx-fin-launcher-tab-7",
    "fx-fin-launcher-tab-8",
    "fx-fin-launcher-tab-9",
    "fx-fin-launcher-tab-10",
    "fx-fin-launcher-tab-11",
];

fn trap_next(current: usize, count: usize, reverse: bool) -> usize {
    if count == 0 {
        return 0;
    }
    if reverse {
        if current == 0 || current >= count {
            count - 1
        } else {
            current - 1
        }
    } else if current + 1 >= count {
        0
    } else {
        current + 1
    }
}

fn rove(current: usize, count: usize, key: &Key) -> Option<usize> {
    if count == 0 {
        return None;
    }
    match key {
        Key::Named(NamedKey::ArrowDown | NamedKey::ArrowRight) => {
            Some(trap_next(current, count, false))
        }
        Key::Named(NamedKey::ArrowUp | NamedKey::ArrowLeft) => {
            Some(trap_next(current, count, true))
        }
        Key::Named(NamedKey::Home) => Some(0),
        Key::Named(NamedKey::End) => Some(count - 1),
        _ => None,
    }
}

#[cfg(target_arch = "wasm32")]
fn focus_id(id: &str) {
    document::eval(&format!("document.getElementById({id:?})?.focus();"));
}

#[cfg(not(target_arch = "wasm32"))]
fn focus_id(_id: &str) {}

#[component]
pub fn FinanceStandalone() -> Element {
    let stand = crate::select::stand("FINANCE");
    let port = use_signal(|| {
        erpx_ui::standalone_finance_port(
            stand.base.clone(),
            stand.slug.clone(),
            stand.headers.clone(),
            crate::select::context("FINANCE"),
        )
    });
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
    let mut tab_focus = use_signal(|| 0usize);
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
    let view = Port(port.read().clone());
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
            onkeydown: move |evt| {
                let key = evt.key();
                let current = *tab_focus.read();
                if let Some(i) = rove(current, SCREEN_TAB_IDS.len(), &key) {
                    evt.prevent_default();
                    tab_focus.set(i);
                    focus_id(SCREEN_TAB_IDS[i]);
                }
            },
            for (i, tab) in Screen::all().into_iter().enumerate() {
                button {
                    key: "{tab.key()}",
                    id: SCREEN_TAB_IDS[i],
                    class: if tab == active { "fin-tab fin-tab-active" } else { "fin-tab" },
                    type: "button",
                    aria_pressed: if tab == active { "true" } else { "false" },
                    onfocus: move |_| tab_focus.set(i),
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
    use super::{Entry, Link, SCREEN_TAB_IDS, Screen, clean_id, entry_for, id_ok, rove};
    use dioxus::prelude::{Key, NamedKey};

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

    #[test]
    fn rove_arrow_down_and_right_move_to_the_next_tab() {
        let down = Key::Named(NamedKey::ArrowDown);
        let right = Key::Named(NamedKey::ArrowRight);

        assert_eq!(rove(0, 3, &down), Some(1));
        assert_eq!(rove(1, 3, &down), Some(2));
        assert_eq!(rove(0, 3, &right), Some(1));
        assert_eq!(rove(1, 3, &right), Some(2));
    }

    #[test]
    fn rove_arrow_down_and_right_wrap_from_the_last_tab_to_the_first() {
        let down = Key::Named(NamedKey::ArrowDown);
        let right = Key::Named(NamedKey::ArrowRight);

        assert_eq!(rove(2, 3, &down), Some(0));
        assert_eq!(rove(2, 3, &right), Some(0));
    }

    #[test]
    fn rove_arrow_up_and_left_move_to_the_previous_tab() {
        let up = Key::Named(NamedKey::ArrowUp);
        let left = Key::Named(NamedKey::ArrowLeft);

        assert_eq!(rove(2, 3, &up), Some(1));
        assert_eq!(rove(1, 3, &left), Some(0));
    }

    #[test]
    fn rove_arrow_up_and_left_wrap_from_the_first_tab_to_the_last() {
        let up = Key::Named(NamedKey::ArrowUp);
        let left = Key::Named(NamedKey::ArrowLeft);

        assert_eq!(rove(0, 3, &up), Some(2));
        assert_eq!(rove(0, 3, &left), Some(2));
    }

    #[test]
    fn rove_home_and_end_move_to_the_first_and_last_tab() {
        let home = Key::Named(NamedKey::Home);
        let end = Key::Named(NamedKey::End);

        assert_eq!(rove(1, 3, &home), Some(0));
        assert_eq!(rove(1, 3, &end), Some(2));
        assert_eq!(rove(0, 3, &home), Some(0));
        assert_eq!(rove(2, 3, &end), Some(2));
    }

    #[test]
    fn rove_ignores_keys_that_keep_their_existing_meaning() {
        for key in [
            Key::Named(NamedKey::Tab),
            Key::Named(NamedKey::Escape),
            Key::Named(NamedKey::Enter),
        ] {
            assert_eq!(rove(1, 3, &key), None);
        }
    }

    #[test]
    fn rove_on_empty_and_single_tab_groups() {
        let down = Key::Named(NamedKey::ArrowDown);
        let up = Key::Named(NamedKey::ArrowUp);
        let home = Key::Named(NamedKey::Home);
        let end = Key::Named(NamedKey::End);

        assert_eq!(rove(0, 0, &down), None);
        assert_eq!(rove(0, 0, &home), None);
        assert_eq!(rove(0, 1, &down), Some(0));
        assert_eq!(rove(0, 1, &up), Some(0));
        assert_eq!(rove(0, 1, &end), Some(0));
    }

    #[test]
    fn rove_with_a_stale_current_index_restarts_from_an_edge() {
        let down = Key::Named(NamedKey::ArrowDown);
        let up = Key::Named(NamedKey::ArrowUp);

        assert_eq!(rove(9, 3, &down), Some(0));
        assert_eq!(rove(9, 3, &up), Some(2));
    }

    #[test]
    fn rove_walks_the_screen_tab_bar_and_back() {
        let down = Key::Named(NamedKey::ArrowDown);
        let up = Key::Named(NamedKey::ArrowUp);
        let mut current = 0usize;

        for expected in (1..SCREEN_TAB_IDS.len()).chain([0]) {
            current = rove(current, SCREEN_TAB_IDS.len(), &down).unwrap();
            assert_eq!(current, expected);
        }
        for expected in (0..SCREEN_TAB_IDS.len()).rev() {
            current = rove(current, SCREEN_TAB_IDS.len(), &up).unwrap();
            assert_eq!(current, expected);
        }
    }

    #[test]
    fn standalone_mount_bootstraps_its_port_before_rendering_tiles() {
        let source = include_str!("finance.rs");
        let start = source.find("pub fn FinanceStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot = mount.find("standalone_finance_port").expect("bootstrap");
        let tiles = mount.find("HomeView").expect("tiles");
        assert!(boot < tiles);
        assert!(!mount.contains("HttpFinancePort::new"));
        assert!(!mount.contains("with_context"));
    }

    #[test]
    fn screen_tab_button_ids_are_unique_for_every_tab() {
        assert_eq!(SCREEN_TAB_IDS.len(), Screen::all().len());
        let mut seen = std::collections::HashSet::new();
        for id in SCREEN_TAB_IDS {
            assert!(
                id.starts_with("fx-fin-launcher-tab-"),
                "tab id {id} lacks fx-fin-launcher-tab- prefix"
            );
            assert!(seen.insert(id), "duplicate screen tab id {id}");
        }
    }
}
