use std::sync::Arc;

use dioxus::prelude::*;
use erpx_supply_product_ui::screens::error_line;
use erpx_supply_product_ui::{
    BillDecisionJourney, BillList, BillRecord, HttpSupplyPort, RfqActJourney, RfqCreateJourney,
    RfqList, RfqRecord, StockCountJourney, StockCountList, StockCountRecord,
    StockCountReviseJourney, StockCountSaveJourney, StockCountTransitionJourney,
    StockMovementJourney, SupplierPromiseJourney, SupplyHome, SupplyPort, TransferCreateJourney,
    TransferJourney, TransferList, TransferRecord, TransferTransitionJourney,
};

#[derive(Clone)]
struct Port(Arc<dyn SupplyPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Home,
    Stock,
    Rfqs,
    NewRfq,
    Rfq,
    RfqAct,
    Bills,
    Bill,
    BillDecision,
    Transfers,
    TransferJourney,
    NewTransfer,
    Transfer,
    TransferTransition,
    Counts,
    CountJourney,
    NewCount,
    Count,
    CountRevise,
    CountTransition,
    Promise,
}

impl Screen {
    fn all() -> [Screen; 21] {
        [
            Screen::Home,
            Screen::Stock,
            Screen::Rfqs,
            Screen::NewRfq,
            Screen::Rfq,
            Screen::RfqAct,
            Screen::Bills,
            Screen::Bill,
            Screen::BillDecision,
            Screen::Transfers,
            Screen::TransferJourney,
            Screen::NewTransfer,
            Screen::Transfer,
            Screen::TransferTransition,
            Screen::Counts,
            Screen::CountJourney,
            Screen::NewCount,
            Screen::Count,
            Screen::CountRevise,
            Screen::CountTransition,
            Screen::Promise,
        ]
    }

    fn key(self) -> &'static str {
        match self {
            Screen::Home => "sup-home",
            Screen::Stock => "sup-stock",
            Screen::Rfqs => "sup-rfqs",
            Screen::NewRfq => "sup-rfq-new",
            Screen::Rfq => "sup-rfq",
            Screen::RfqAct => "sup-rfq-act",
            Screen::Bills => "sup-bills",
            Screen::Bill => "sup-bill",
            Screen::BillDecision => "sup-bill-decision",
            Screen::Transfers => "sup-transfers",
            Screen::TransferJourney => "sup-transfer-journey",
            Screen::NewTransfer => "sup-transfer-new",
            Screen::Transfer => "sup-transfer",
            Screen::TransferTransition => "sup-transfer-transition",
            Screen::Counts => "sup-counts",
            Screen::CountJourney => "sup-count-journey",
            Screen::NewCount => "sup-count-new",
            Screen::Count => "sup-count",
            Screen::CountRevise => "sup-count-revise",
            Screen::CountTransition => "sup-count-transition",
            Screen::Promise => "sup-promise",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Screen::Home => "Home",
            Screen::Stock => "Stock movements",
            Screen::Rfqs => "RFQs",
            Screen::NewRfq => "New RFQ",
            Screen::Rfq => "RFQ record",
            Screen::RfqAct => "RFQ act",
            Screen::Bills => "Supplier bills",
            Screen::Bill => "Bill record",
            Screen::BillDecision => "Bill decision",
            Screen::Transfers => "Transfers",
            Screen::TransferJourney => "Transfer journey",
            Screen::NewTransfer => "New transfer",
            Screen::Transfer => "Transfer record",
            Screen::TransferTransition => "Transfer transition",
            Screen::Counts => "Stock counts",
            Screen::CountJourney => "Stock count journey",
            Screen::NewCount => "New stock count",
            Screen::Count => "Stock count record",
            Screen::CountRevise => "Revise count",
            Screen::CountTransition => "Count transition",
            Screen::Promise => "Supplier promise",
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
        div { class: "sup-root",
            section { class: "sup-card", aria_label: "{title}",
                h2 { class: "sup-h2", "{title}" }
                input {
                    class: "sup-search-input",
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
                    class: "sup-btn sup-btn-ghost",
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
    SupplyHome(port.0, slug)
}

#[component]
fn StockView(port: Port) -> Element {
    StockMovementJourney(port.0)
}

#[component]
fn RfqsView(port: Port, slug: String) -> Element {
    RfqList(port.0, slug)
}

#[component]
fn NewRfqView(port: Port, on_created: Callback<String>) -> Element {
    RfqCreateJourney(port.0, on_created)
}

#[component]
fn RfqView(port: Port, slug: String, id: String) -> Element {
    RfqRecord(port.0, slug, id)
}

#[component]
fn BillsView(port: Port, slug: String) -> Element {
    BillList(port.0, slug)
}

#[component]
fn BillView(port: Port, slug: String, id: String) -> Element {
    BillRecord(port.0, slug, id)
}

#[component]
fn TransfersView(port: Port, slug: String) -> Element {
    TransferList(port.0, slug)
}

#[component]
fn TransferJourneyView(port: Port) -> Element {
    TransferJourney(port.0)
}

#[component]
fn NewTransferView(port: Port, on_created: Callback<String>) -> Element {
    TransferCreateJourney(port.0, on_created)
}

#[component]
fn TransferView(port: Port, slug: String, id: String) -> Element {
    TransferRecord(port.0, slug, id)
}

#[component]
fn CountsView(port: Port, slug: String) -> Element {
    StockCountList(port.0, slug)
}

#[component]
fn CountJourneyView(port: Port) -> Element {
    StockCountJourney(port.0)
}

#[component]
fn NewCountView(port: Port, on_saved: Callback<String>) -> Element {
    StockCountSaveJourney(port.0, on_saved)
}

#[component]
fn CountView(port: Port, slug: String, id: String) -> Element {
    StockCountRecord(port.0, slug, id)
}

#[component]
fn PromiseView(port: Port) -> Element {
    SupplierPromiseJourney(port.0)
}

#[component]
fn RfqActView(port: Port, id: String, on_done: Callback<String>) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_rfq_detail(&want).await }
    });
    let got = record.read();
    let done_id = id.clone();
    let on_done = on_done;
    let acted = Callback::new(move |_: String| on_done.call(done_id.clone()));
    rsx! {
        div { class: "sup-root",
            section { class: "sup-card", aria_label: "RFQ act",
                match (*got).as_ref() {
                    None => rsx! { p { class: "sup-muted", "Loading…" } },
                    Some(Err(error)) => rsx! {
                        p { class: "sup-error", role: "alert", "{error_line(error)}" }
                    },
                    Some(Ok(Some(detail))) => rsx! {
                        { RfqActJourney(port.0.clone(), detail.clone(), acted) }
                    },
                    Some(Ok(None)) => rsx! { p { class: "sup-muted", "Request not found" } },
                }
            }
        }
    }
}

#[component]
fn BillDecisionView(port: Port, id: String, on_done: Callback<String>) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_bill_detail(&want).await }
    });
    let got = record.read();
    let done_id = id.clone();
    let on_done = on_done;
    let decided = Callback::new(move |_: String| on_done.call(done_id.clone()));
    rsx! {
        div { class: "sup-root",
            section { class: "sup-card", aria_label: "Bill decision",
                match (*got).as_ref() {
                    None => rsx! { p { class: "sup-muted", "Loading…" } },
                    Some(Err(error)) => rsx! {
                        p { class: "sup-error", role: "alert", "{error_line(error)}" }
                    },
                    Some(Ok(Some(detail))) => rsx! {
                        { BillDecisionJourney(port.0.clone(), detail.clone(), decided) }
                    },
                    Some(Ok(None)) => rsx! { p { class: "sup-muted", "Bill not found" } },
                }
            }
        }
    }
}

#[component]
fn TransferTransitionView(port: Port, id: String, on_done: Callback<String>) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_transfer(&want).await }
    });
    let got = record.read();
    let done_id = id.clone();
    let on_done = on_done;
    let transitioned = Callback::new(move |_: String| on_done.call(done_id.clone()));
    rsx! {
        div { class: "sup-root",
            section { class: "sup-card", aria_label: "Transfer transition",
                match (*got).as_ref() {
                    None => rsx! { p { class: "sup-muted", "Loading…" } },
                    Some(Err(error)) => rsx! {
                        p { class: "sup-error", role: "alert", "{error_line(error)}" }
                    },
                    Some(Ok(Some(transfer))) => rsx! {
                        { TransferTransitionJourney(port.0.clone(), transfer.clone(), transitioned) }
                    },
                    Some(Ok(None)) => rsx! { p { class: "sup-muted", "Warehouse transfer not found" } },
                }
            }
        }
    }
}

#[component]
fn CountReviseView(port: Port, id: String, on_done: Callback<String>) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_stock_count_detail(&want).await }
    });
    let got = record.read();
    let done_id = id.clone();
    let on_done = on_done;
    let saved = Callback::new(move |_: String| on_done.call(done_id.clone()));
    rsx! {
        div { class: "sup-root",
            section { class: "sup-card", aria_label: "Revise count",
                match (*got).as_ref() {
                    None => rsx! { p { class: "sup-muted", "Loading…" } },
                    Some(Err(error)) => rsx! {
                        p { class: "sup-error", role: "alert", "{error_line(error)}" }
                    },
                    Some(Ok(Some(detail))) => rsx! {
                        { StockCountReviseJourney(port.0.clone(), detail.clone(), saved) }
                    },
                    Some(Ok(None)) => rsx! { p { class: "sup-muted", "Stock count not found" } },
                }
            }
        }
    }
}

#[component]
fn CountTransitionView(port: Port, id: String, on_done: Callback<String>) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_stock_count_detail(&want).await }
    });
    let got = record.read();
    let done_id = id.clone();
    let on_done = on_done;
    let transitioned = Callback::new(move |_: String| on_done.call(done_id.clone()));
    rsx! {
        div { class: "sup-root",
            section { class: "sup-card", aria_label: "Count transition",
                match (*got).as_ref() {
                    None => rsx! { p { class: "sup-muted", "Loading…" } },
                    Some(Err(error)) => rsx! {
                        p { class: "sup-error", role: "alert", "{error_line(error)}" }
                    },
                    Some(Ok(Some(detail))) => rsx! {
                        { StockCountTransitionJourney(port.0.clone(), detail.clone(), transitioned) }
                    },
                    Some(Ok(None)) => rsx! { p { class: "sup-muted", "Stock count not found" } },
                }
            }
        }
    }
}

#[component]
pub fn SupplyStandalone() -> Element {
    let stand = crate::select::stand("SUPPLY");
    let mut http = HttpSupplyPort::new(
        stand.base,
        stand.slug.clone(),
        stand.headers,
        erpx_ui::live_transport(),
    );
    if let Some(context) = crate::select::context("SUPPLY") {
        http = http.with_context(context);
    }
    let port: Arc<dyn SupplyPort> = Arc::new(http);
    let slug = stand.slug;
    let mut screen = use_signal(|| Screen::Home);
    let mut rfq_text = use_signal(String::new);
    let mut rfq_id = use_signal(|| None::<String>);
    let rfq_act_text = use_signal(String::new);
    let rfq_act_id = use_signal(|| None::<String>);
    let mut bill_text = use_signal(String::new);
    let mut bill_id = use_signal(|| None::<String>);
    let bill_decision_text = use_signal(String::new);
    let bill_decision_id = use_signal(|| None::<String>);
    let mut transfer_text = use_signal(String::new);
    let mut transfer_id = use_signal(|| None::<String>);
    let transfer_transition_text = use_signal(String::new);
    let transfer_transition_id = use_signal(|| None::<String>);
    let mut count_text = use_signal(String::new);
    let mut count_id = use_signal(|| None::<String>);
    let count_revise_text = use_signal(String::new);
    let count_revise_id = use_signal(|| None::<String>);
    let count_transition_text = use_signal(String::new);
    let count_transition_id = use_signal(|| None::<String>);
    let active = *screen.read();
    let open_rfq = rfq_id.read().clone();
    let open_rfq_act = rfq_act_id.read().clone();
    let open_bill = bill_id.read().clone();
    let open_bill_decision = bill_decision_id.read().clone();
    let open_transfer = transfer_id.read().clone();
    let open_transfer_transition = transfer_transition_id.read().clone();
    let open_count = count_id.read().clone();
    let open_count_revise = count_revise_id.read().clone();
    let open_count_transition = count_transition_id.read().clone();
    let view = Port(port.clone());
    let rfq_created = Callback::new(move |id: String| {
        rfq_text.set(id.clone());
        rfq_id.set(Some(id));
        screen.set(Screen::Rfq);
    });
    let rfq_acted = Callback::new(move |id: String| {
        rfq_text.set(id.clone());
        rfq_id.set(Some(id));
        screen.set(Screen::Rfq);
    });
    let bill_decided = Callback::new(move |id: String| {
        bill_text.set(id.clone());
        bill_id.set(Some(id));
        screen.set(Screen::Bill);
    });
    let transfer_created = Callback::new(move |id: String| {
        transfer_text.set(id.clone());
        transfer_id.set(Some(id));
        screen.set(Screen::Transfer);
    });
    let transfer_transitioned = Callback::new(move |id: String| {
        transfer_text.set(id.clone());
        transfer_id.set(Some(id));
        screen.set(Screen::Transfer);
    });
    let count_saved = Callback::new(move |id: String| {
        count_text.set(id.clone());
        count_id.set(Some(id));
        screen.set(Screen::Count);
    });
    let count_revised = Callback::new(move |id: String| {
        count_text.set(id.clone());
        count_id.set(Some(id));
        screen.set(Screen::Count);
    });
    let count_transitioned = Callback::new(move |id: String| {
        count_text.set(id.clone());
        count_id.set(Some(id));
        screen.set(Screen::Count);
    });
    let body = match active {
        Screen::Home => rsx! {
            div { key: "{Screen::Home.key()}",
                HomeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Stock => rsx! {
            div { key: "{Screen::Stock.key()}",
                StockView { port: view.clone() }
            }
        },
        Screen::Rfqs => rsx! {
            div { key: "{Screen::Rfqs.key()}",
                RfqsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::NewRfq => rsx! {
            div { key: "{Screen::NewRfq.key()}",
                NewRfqView { port: view.clone(), on_created: rfq_created }
            }
        },
        Screen::Rfq => rsx! {
            { lookup("Request for quotation", "Open RFQ", rfq_text, rfq_id) }
            if let Some(id) = &open_rfq {
                div { key: "sup-rfq-{id}",
                    RfqView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::RfqAct => rsx! {
            { lookup("RFQ act", "Open RFQ", rfq_act_text, rfq_act_id) }
            if let Some(id) = &open_rfq_act {
                div { key: "sup-rfq-act-{id}",
                    RfqActView { port: view.clone(), id: id.clone(), on_done: rfq_acted }
                }
            }
        },
        Screen::Bills => rsx! {
            div { key: "{Screen::Bills.key()}",
                BillsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Bill => rsx! {
            { lookup("Supplier bill", "Open bill", bill_text, bill_id) }
            if let Some(id) = &open_bill {
                div { key: "sup-bill-{id}",
                    BillView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::BillDecision => rsx! {
            { lookup("Bill decision", "Open bill", bill_decision_text, bill_decision_id) }
            if let Some(id) = &open_bill_decision {
                div { key: "sup-bill-decision-{id}",
                    BillDecisionView { port: view.clone(), id: id.clone(), on_done: bill_decided }
                }
            }
        },
        Screen::Transfers => rsx! {
            div { key: "{Screen::Transfers.key()}",
                TransfersView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::TransferJourney => rsx! {
            div { key: "{Screen::TransferJourney.key()}",
                TransferJourneyView { port: view.clone() }
            }
        },
        Screen::NewTransfer => rsx! {
            div { key: "{Screen::NewTransfer.key()}",
                NewTransferView { port: view.clone(), on_created: transfer_created }
            }
        },
        Screen::Transfer => rsx! {
            { lookup("Warehouse transfer", "Open transfer", transfer_text, transfer_id) }
            if let Some(id) = &open_transfer {
                div { key: "sup-transfer-{id}",
                    TransferView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::TransferTransition => rsx! {
            { lookup("Transfer transition", "Open transfer", transfer_transition_text, transfer_transition_id) }
            if let Some(id) = &open_transfer_transition {
                div { key: "sup-transfer-transition-{id}",
                    TransferTransitionView { port: view.clone(), id: id.clone(), on_done: transfer_transitioned }
                }
            }
        },
        Screen::Counts => rsx! {
            div { key: "{Screen::Counts.key()}",
                CountsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::CountJourney => rsx! {
            div { key: "{Screen::CountJourney.key()}",
                CountJourneyView { port: view.clone() }
            }
        },
        Screen::NewCount => rsx! {
            div { key: "{Screen::NewCount.key()}",
                NewCountView { port: view.clone(), on_saved: count_saved }
            }
        },
        Screen::Count => rsx! {
            { lookup("Stock count", "Open count", count_text, count_id) }
            if let Some(id) = &open_count {
                div { key: "sup-count-{id}",
                    CountView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::CountRevise => rsx! {
            { lookup("Revise count", "Open count", count_revise_text, count_revise_id) }
            if let Some(id) = &open_count_revise {
                div { key: "sup-count-revise-{id}",
                    CountReviseView { port: view.clone(), id: id.clone(), on_done: count_revised }
                }
            }
        },
        Screen::CountTransition => rsx! {
            { lookup("Count transition", "Open count", count_transition_text, count_transition_id) }
            if let Some(id) = &open_count_transition {
                div { key: "sup-count-transition-{id}",
                    CountTransitionView { port: view.clone(), id: id.clone(), on_done: count_transitioned }
                }
            }
        },
        Screen::Promise => rsx! {
            div { key: "{Screen::Promise.key()}",
                PromiseView { port: view.clone() }
            }
        },
    };
    rsx! {
        nav { class: "sup-actions", aria_label: "Supply screens",
            for tab in Screen::all() {
                button {
                    key: "{tab.key()}",
                    class: if tab == active { "sup-btn" } else { "sup-btn sup-btn-ghost" },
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
    use super::{Screen, ready};

    #[test]
    fn every_screen_has_unique_key_and_label() {
        let all = Screen::all();
        assert_eq!(all.len(), 21);
        for (index, tab) in all.iter().enumerate() {
            assert!(!tab.label().is_empty());
            assert!(!all[..index].iter().any(|seen| seen.key() == tab.key()));
            assert!(!all[..index].iter().any(|seen| seen.label() == tab.label()));
        }
    }

    #[test]
    fn lookup_ready_needs_short_nonblank_text() {
        assert!(ready("rfq-1"));
        assert!(ready("  rfq-1  "));
        assert!(!ready(""));
        assert!(!ready("   "));
        assert!(!ready(&"x".repeat(101)));
    }
}
