use std::sync::Arc;

use dioxus::prelude::*;
use erpx_supply_product_ui::screens::error_line;
use erpx_supply_product_ui::{
    BillDecisionJourney, BillDetail, BillList, BillRecord, HttpSupplyPort, InventoryLotRecord,
    LandedCostList, LandedCostRecord, MovementRecord, PostingSetupPage, ProductList,
    ProductRecord, PurchaseOrderList, PurchaseOrderRecord, QualityHoldList, QualityHoldRecord,
    ReorderPolicyList, ReorderPolicyRecord, RfqActJourney, RfqCreateJourney, RfqDetail, RfqList,
    RfqRecord, StockCountDetail, StockCountJourney, StockCountList, StockCountRecord,
    StockCountReviseJourney, StockCountSaveJourney, StockCountTransitionJourney,
    StockMovementJourney, StockPositionRecord, StockRegisterList, SupplierList,
    SupplierPromiseJourney, SupplierRecord, SupplyHome, SupplyPort, Transfer,
    TransferCreateJourney, TransferJourney, TransferList, TransferRecord,
    TransferTransitionJourney, TransitJourney, TransitList, TransitRecord, WarehouseList,
    WarehouseRecord,
};

#[derive(Clone)]
struct Port(Arc<dyn SupplyPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

fn stamp(context: erpx_client::Context) -> erpx_client::Context {
    let context = context.with_module("supply").with_destination("supply");
    match crate::select::setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => context.with_proof(cookie),
        None => context,
    }
}

fn resolve_context(
    live: Option<erpx_client::Context>,
    fallback: Option<erpx_client::Context>,
) -> Result<Option<erpx_client::Context>, ()> {
    if let (Some(live), Some(fallback)) = (&live, &fallback) {
        let contested = live.company() != fallback.company()
            || live.assignment() != fallback.assignment()
            || live.revision() != fallback.revision()
            || live.assignment_version() != fallback.assignment_version();
        if contested {
            return Err(());
        }
    }
    Ok(live.or(fallback))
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

fn bootstrapped_supply_port<I: erpx_client::Transport, F: erpx_client::Transport>(
    mut inbox: erpx_client::HttpInbox<I>,
    supply: HttpSupplyPort<F>,
    fallback: Option<erpx_client::Context>,
) -> Option<HttpSupplyPort<F>> {
    let _ = inbox.bootstrap();
    match resolve_context(inbox.context().cloned(), fallback) {
        Ok(context) => match gate(context) {
            Gate::Open(context) => Some(supply.with_context(stamp(context))),
            Gate::SignInRequired => None,
        },
        Err(()) => None,
    }
}

fn standalone_supply_port(stand: &crate::select::Stand) -> Option<Arc<dyn SupplyPort>> {
    #[cfg(target_arch = "wasm32")]
    let selector = crate::select::stored_company_selector();
    #[cfg(not(target_arch = "wasm32"))]
    let selector: Option<String> = None;
    let inbox = erpx_client::HttpInbox::new(
        stand.base.clone(),
        stand.slug.clone(),
        stand.headers.clone(),
        erpx_ui::live_transport(),
    )
    .with_requested_company(selector);
    let supply = HttpSupplyPort::new(
        stand.base.clone(),
        stand.slug.clone(),
        stand.headers.clone(),
        erpx_ui::live_transport(),
    );
    let port = bootstrapped_supply_port(inbox, supply, crate::select::context("SUPPLY"))?;
    Some(Arc::new(port))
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
    Transits,
    TransitJourney,
    Transit,
    Quality,
    Lot,
    LandedCosts,
    Products,
    PurchaseOrders,
    ReorderPolicies,
    StockRegister,
    Suppliers,
    Warehouses,
    PostingSetup,
    LandedCost,
    InventoryMovement,
    Product,
    PurchaseOrder,
    QualityHold,
    ReorderPolicy,
    Supplier,
    Warehouse,
    StockPosition,
}

impl Screen {
    fn all() -> [Screen; 43] {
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
            Screen::Transits,
            Screen::TransitJourney,
            Screen::Transit,
            Screen::Quality,
            Screen::Lot,
            Screen::LandedCosts,
            Screen::Products,
            Screen::PurchaseOrders,
            Screen::ReorderPolicies,
            Screen::StockRegister,
            Screen::Suppliers,
            Screen::Warehouses,
            Screen::PostingSetup,
            Screen::LandedCost,
            Screen::InventoryMovement,
            Screen::Product,
            Screen::PurchaseOrder,
            Screen::QualityHold,
            Screen::ReorderPolicy,
            Screen::Supplier,
            Screen::Warehouse,
            Screen::StockPosition,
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
            Screen::Transits => "sup-transits",
            Screen::TransitJourney => "sup-transit-journey",
            Screen::Transit => "sup-transit",
            Screen::Quality => "sup-quality",
            Screen::Lot => "sup-lot",
            Screen::LandedCosts => "sup-landed-costs",
            Screen::Products => "sup-products",
            Screen::PurchaseOrders => "sup-purchase-orders",
            Screen::ReorderPolicies => "sup-reorder-policies",
            Screen::StockRegister => "sup-stock-register",
            Screen::Suppliers => "sup-suppliers",
            Screen::Warehouses => "sup-warehouses",
            Screen::PostingSetup => "sup-posting-setup",
            Screen::LandedCost => "sup-landed-cost",
            Screen::InventoryMovement => "sup-inventory-movement",
            Screen::Product => "sup-product",
            Screen::PurchaseOrder => "sup-purchase-order",
            Screen::QualityHold => "sup-quality-hold",
            Screen::ReorderPolicy => "sup-reorder-policy",
            Screen::Supplier => "sup-supplier",
            Screen::Warehouse => "sup-warehouse",
            Screen::StockPosition => "sup-stock-position",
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
            Screen::Transits => "Goods in transit",
            Screen::TransitJourney => "Transit journey",
            Screen::Transit => "Transit record",
            Screen::Quality => "Quality holds",
            Screen::Lot => "Inventory lot",
            Screen::LandedCosts => "Landed costs",
            Screen::Products => "Products",
            Screen::PurchaseOrders => "Purchase orders",
            Screen::ReorderPolicies => "Reorder policies",
            Screen::StockRegister => "Stock register",
            Screen::Suppliers => "Suppliers",
            Screen::Warehouses => "Warehouses",
            Screen::PostingSetup => "Posting setup",
            Screen::LandedCost => "Landed cost",
            Screen::InventoryMovement => "Inventory movement",
            Screen::Product => "Product",
            Screen::PurchaseOrder => "Purchase order",
            Screen::QualityHold => "Quality hold",
            Screen::ReorderPolicy => "Reorder policy",
            Screen::Supplier => "Supplier",
            Screen::Warehouse => "Warehouse",
            Screen::StockPosition => "Stock position",
        }
    }
}

fn id_ok(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty()
        && text.len() <= 200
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
    Rfq(String),
    Bill(String),
    Transfer(String),
    Count(String),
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
    if !path.starts_with("/supply/") {
        return Entry::Nav;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() == 3 && parts[1] == "supply" && parts[2] == slug {
        return Entry::Nav;
    }
    if parts.len() != 5 || parts[0] != "" || parts[1] != "supply" || parts[2] != slug {
        return Entry::Unavailable;
    }
    let id = parts[4];
    if id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    match parts[3] {
        "rfq" => Entry::Link(Link::Rfq(id.to_owned())),
        "bill" => Entry::Link(Link::Bill(id.to_owned())),
        "transfer" => Entry::Link(Link::Transfer(id.to_owned())),
        "count" => Entry::Link(Link::Count(id.to_owned())),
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
        if let Some(route) = crate::select::setting("ERPX_SUPPLY_ROUTE") {
            return Some(route);
        }
        synthesized_route(slug)
    }
}

fn synthesized_route(slug: &str) -> Option<String> {
    if slug.is_empty() {
        return None;
    }
    if let Some(id) = crate::select::setting("ERPX_SUPPLY_RFQ_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/supply/{slug}/rfq/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_SUPPLY_BILL_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/supply/{slug}/bill/{id}"));
    }
    if let Some(id) = crate::select::setting("ERPX_SUPPLY_TRANSFER_ID")
        .and_then(|value| clean_id(&value))
    {
        return Some(format!("/supply/{slug}/transfer/{id}"));
    }
    crate::select::setting("ERPX_SUPPLY_COUNT_ID")
        .and_then(|value| clean_id(&value))
        .map(|id| format!("/supply/{slug}/count/{id}"))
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
                            if let Some(query) = clean_id(&text.read()) {
                                picked.set(Some(query));
                            }
                        }
                    },
                }
                button {
                    class: "sup-btn sup-btn-ghost",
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
fn TransitsView(port: Port, slug: String) -> Element {
    TransitList(port.0, slug)
}

#[component]
fn TransitJourneyView(port: Port) -> Element {
    TransitJourney(port.0)
}

#[component]
fn TransitView(port: Port, slug: String, id: String) -> Element {
    TransitRecord(port.0, slug, id)
}

#[component]
fn QualityView(port: Port, slug: String) -> Element {
    QualityHoldList(port.0, slug)
}

#[component]
fn LotView(port: Port, slug: String, id: String) -> Element {
    InventoryLotRecord(port.0, slug, id)
}

#[component]
fn LandedCostsView(port: Port, slug: String) -> Element {
    LandedCostList(port.0, slug)
}

#[component]
fn ProductsView(port: Port, slug: String) -> Element {
    ProductList(port.0, slug)
}

#[component]
fn PurchaseOrdersView(port: Port, slug: String) -> Element {
    PurchaseOrderList(port.0, slug)
}

#[component]
fn ReorderPoliciesView(port: Port, slug: String) -> Element {
    ReorderPolicyList(port.0, slug)
}

#[component]
fn StockRegisterView(port: Port, slug: String) -> Element {
    StockRegisterList(port.0, slug)
}

#[component]
fn SuppliersView(port: Port, slug: String) -> Element {
    SupplierList(port.0, slug)
}

#[component]
fn WarehousesView(port: Port, slug: String) -> Element {
    WarehouseList(port.0, slug)
}

#[component]
fn PostingSetupView(port: Port, slug: String) -> Element {
    PostingSetupPage(port.0, slug)
}

#[component]
fn LandedCostView(port: Port, slug: String, id: String) -> Element {
    LandedCostRecord(port.0, slug, id)
}

#[component]
fn InventoryMovementView(port: Port, slug: String, id: String) -> Element {
    MovementRecord(port.0, slug, id)
}

#[component]
fn ProductView(port: Port, slug: String, id: String) -> Element {
    ProductRecord(port.0, slug, id)
}

#[component]
fn PurchaseOrderView(port: Port, slug: String, id: String) -> Element {
    PurchaseOrderRecord(port.0, slug, id)
}

#[component]
fn QualityHoldView(port: Port, slug: String, id: String) -> Element {
    QualityHoldRecord(port.0, slug, id)
}

#[component]
fn ReorderPolicyView(port: Port, slug: String, id: String) -> Element {
    ReorderPolicyRecord(port.0, slug, id)
}

#[component]
fn SupplierView(port: Port, slug: String, id: String) -> Element {
    SupplierRecord(port.0, slug, id)
}

#[component]
fn WarehouseView(port: Port, slug: String, id: String) -> Element {
    WarehouseRecord(port.0, slug, id)
}

#[component]
fn StockPositionView(
    port: Port,
    slug: String,
    warehouse_id: String,
    product_id: String,
) -> Element {
    StockPositionRecord(port.0, slug, warehouse_id, product_id)
}

#[component]
fn RfqActJourneyView(
    port: Port,
    detail: RfqDetail,
    on_done: Callback<String>,
) -> Element {
    RfqActJourney(port.0, detail, on_done)
}

#[component]
fn BillDecisionJourneyView(
    port: Port,
    detail: BillDetail,
    on_done: Callback<String>,
) -> Element {
    BillDecisionJourney(port.0, detail, on_done)
}

#[component]
fn TransferTransitionJourneyView(
    port: Port,
    detail: Transfer,
    on_done: Callback<String>,
) -> Element {
    TransferTransitionJourney(port.0, detail, on_done)
}

#[component]
fn StockCountReviseJourneyView(
    port: Port,
    detail: StockCountDetail,
    on_done: Callback<String>,
) -> Element {
    StockCountReviseJourney(port.0, detail, on_done)
}

#[component]
fn StockCountTransitionJourneyView(
    port: Port,
    detail: StockCountDetail,
    on_done: Callback<String>,
) -> Element {
    StockCountTransitionJourney(port.0, detail, on_done)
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
                        RfqActJourneyView { port: port.clone(), detail: detail.clone(), on_done: acted }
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
                        BillDecisionJourneyView { port: port.clone(), detail: detail.clone(), on_done: decided }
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
                        TransferTransitionJourneyView { port: port.clone(), detail: transfer.clone(), on_done: transitioned }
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
                        StockCountReviseJourneyView { port: port.clone(), detail: detail.clone(), on_done: saved }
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
                        StockCountTransitionJourneyView { port: Port(port.0.clone()), detail: detail.clone(), on_done: transitioned }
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
    let port = use_signal(|| standalone_supply_port(&stand));
    let Some(port_arc) = port.read().clone() else {
        return rsx! {
            div { class: "sup-root",
                section { class: "sup-card", aria_label: "Supply sign in required",
                    h2 { class: "sup-h2", "Sign in required" }
                    p { class: "sup-muted", "Sign in and choose a company workspace to open Supply." }
                }
            }
        };
    };
    let entry = entry_for(&stand.slug, raw_route(&stand.slug));
    let slug = stand.slug;
    let linked_screen = match &entry {
        Entry::Link(Link::Rfq(_)) => Screen::Rfq,
        Entry::Link(Link::Bill(_)) => Screen::Bill,
        Entry::Link(Link::Transfer(_)) => Screen::Transfer,
        Entry::Link(Link::Count(_)) => Screen::Count,
        Entry::Nav | Entry::Unavailable => Screen::Home,
    };
    let linked_rfq = match &entry {
        Entry::Link(Link::Rfq(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_bill = match &entry {
        Entry::Link(Link::Bill(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_transfer = match &entry {
        Entry::Link(Link::Transfer(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_count = match &entry {
        Entry::Link(Link::Count(id)) => Some(id.clone()),
        _ => None,
    };
    let mut screen = use_signal(|| linked_screen);
    let mut rfq_text = use_signal(|| linked_rfq.clone().unwrap_or_default());
    let mut rfq_id = use_signal(|| linked_rfq.clone());
    let rfq_act_text = use_signal(String::new);
    let rfq_act_id = use_signal(|| None::<String>);
    let mut bill_text = use_signal(|| linked_bill.clone().unwrap_or_default());
    let mut bill_id = use_signal(|| linked_bill.clone());
    let bill_decision_text = use_signal(String::new);
    let bill_decision_id = use_signal(|| None::<String>);
    let mut transfer_text = use_signal(|| linked_transfer.clone().unwrap_or_default());
    let mut transfer_id = use_signal(|| linked_transfer.clone());
    let transfer_transition_text = use_signal(String::new);
    let transfer_transition_id = use_signal(|| None::<String>);
    let mut count_text = use_signal(|| linked_count.clone().unwrap_or_default());
    let mut count_id = use_signal(|| linked_count.clone());
    let count_revise_text = use_signal(String::new);
    let count_revise_id = use_signal(|| None::<String>);
    let count_transition_text = use_signal(String::new);
    let count_transition_id = use_signal(|| None::<String>);
    let transit_text = use_signal(String::new);
    let transit_id = use_signal(|| None::<String>);
    let lot_text = use_signal(String::new);
    let lot_id = use_signal(|| None::<String>);
    let landed_cost_text = use_signal(String::new);
    let landed_cost_id = use_signal(|| None::<String>);
    let movement_text = use_signal(String::new);
    let movement_id = use_signal(|| None::<String>);
    let product_text = use_signal(String::new);
    let product_id = use_signal(|| None::<String>);
    let purchase_order_text = use_signal(String::new);
    let purchase_order_id = use_signal(|| None::<String>);
    let quality_hold_text = use_signal(String::new);
    let quality_hold_id = use_signal(|| None::<String>);
    let reorder_policy_text = use_signal(String::new);
    let reorder_policy_id = use_signal(|| None::<String>);
    let supplier_text = use_signal(String::new);
    let supplier_id = use_signal(|| None::<String>);
    let warehouse_text = use_signal(String::new);
    let warehouse_id = use_signal(|| None::<String>);
    let stock_position_warehouse_text = use_signal(String::new);
    let stock_position_warehouse_id = use_signal(|| None::<String>);
    let stock_position_product_text = use_signal(String::new);
    let stock_position_product_id = use_signal(|| None::<String>);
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
    let open_transit = transit_id.read().clone();
    let open_lot = lot_id.read().clone();
    let open_landed_cost = landed_cost_id.read().clone();
    let open_movement = movement_id.read().clone();
    let open_product = product_id.read().clone();
    let open_purchase_order = purchase_order_id.read().clone();
    let open_quality_hold = quality_hold_id.read().clone();
    let open_reorder_policy = reorder_policy_id.read().clone();
    let open_supplier = supplier_id.read().clone();
    let open_warehouse = warehouse_id.read().clone();
    let open_stock_position_warehouse = stock_position_warehouse_id.read().clone();
    let open_stock_position_product = stock_position_product_id.read().clone();
    let view = Port(port_arc);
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
    if entry == Entry::Unavailable {
        return rsx! {
            div { class: "sup-root",
                section { class: "sup-card", aria_label: "Supply record link unavailable",
                    h2 { class: "sup-h2", "Record link unavailable" }
                    p { class: "sup-muted", "This record link is unavailable. It may belong to another workspace, or the record id is invalid." }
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
        Screen::Transits => rsx! {
            div { key: "{Screen::Transits.key()}",
                TransitsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::TransitJourney => rsx! {
            div { key: "{Screen::TransitJourney.key()}",
                TransitJourneyView { port: view.clone() }
            }
        },
        Screen::Transit => rsx! {
            { lookup("Goods in transit", "Open transit", transit_text, transit_id) }
            if let Some(id) = &open_transit {
                div { key: "sup-transit-{id}",
                    TransitView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Quality => rsx! {
            div { key: "{Screen::Quality.key()}",
                QualityView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Lot => rsx! {
            { lookup("Inventory lot", "Open lot", lot_text, lot_id) }
            if let Some(id) = &open_lot {
                div { key: "sup-lot-{id}",
                    LotView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::LandedCosts => rsx! {
            div { key: "{Screen::LandedCosts.key()}",
                LandedCostsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Products => rsx! {
            div { key: "{Screen::Products.key()}",
                ProductsView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::PurchaseOrders => rsx! {
            div { key: "{Screen::PurchaseOrders.key()}",
                PurchaseOrdersView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::ReorderPolicies => rsx! {
            div { key: "{Screen::ReorderPolicies.key()}",
                ReorderPoliciesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::StockRegister => rsx! {
            div { key: "{Screen::StockRegister.key()}",
                StockRegisterView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Suppliers => rsx! {
            div { key: "{Screen::Suppliers.key()}",
                SuppliersView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::Warehouses => rsx! {
            div { key: "{Screen::Warehouses.key()}",
                WarehousesView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::PostingSetup => rsx! {
            div { key: "{Screen::PostingSetup.key()}",
                PostingSetupView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::LandedCost => rsx! {
            { lookup("Landed cost", "Open landed cost", landed_cost_text, landed_cost_id) }
            if let Some(id) = &open_landed_cost {
                div { key: "sup-landed-cost-{id}",
                    LandedCostView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::InventoryMovement => rsx! {
            { lookup("Inventory movement", "Open movement", movement_text, movement_id) }
            if let Some(id) = &open_movement {
                div { key: "sup-inventory-movement-{id}",
                    InventoryMovementView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Product => rsx! {
            { lookup("Product", "Open product", product_text, product_id) }
            if let Some(id) = &open_product {
                div { key: "sup-product-{id}",
                    ProductView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::PurchaseOrder => rsx! {
            { lookup("Purchase order", "Open purchase order", purchase_order_text, purchase_order_id) }
            if let Some(id) = &open_purchase_order {
                div { key: "sup-purchase-order-{id}",
                    PurchaseOrderView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::QualityHold => rsx! {
            { lookup("Quality hold", "Open quality hold", quality_hold_text, quality_hold_id) }
            if let Some(id) = &open_quality_hold {
                div { key: "sup-quality-hold-{id}",
                    QualityHoldView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::ReorderPolicy => rsx! {
            { lookup("Reorder policy", "Open reorder policy", reorder_policy_text, reorder_policy_id) }
            if let Some(id) = &open_reorder_policy {
                div { key: "sup-reorder-policy-{id}",
                    ReorderPolicyView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Supplier => rsx! {
            { lookup("Supplier", "Open supplier", supplier_text, supplier_id) }
            if let Some(id) = &open_supplier {
                div { key: "sup-supplier-{id}",
                    SupplierView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::Warehouse => rsx! {
            { lookup("Warehouse", "Open warehouse", warehouse_text, warehouse_id) }
            if let Some(id) = &open_warehouse {
                div { key: "sup-warehouse-{id}",
                    WarehouseView { port: view.clone(), slug: slug.clone(), id: id.clone() }
                }
            }
        },
        Screen::StockPosition => rsx! {
            { lookup("Warehouse", "Open stock position", stock_position_warehouse_text, stock_position_warehouse_id) }
            { lookup("Product", "Open stock position", stock_position_product_text, stock_position_product_id) }
            if let (Some(warehouse_id), Some(product_id)) = (&open_stock_position_warehouse, &open_stock_position_product) {
                div { key: "sup-stock-position-{warehouse_id}-{product_id}",
                    StockPositionView { port: view.clone(), slug: slug.clone(), warehouse_id: warehouse_id.clone(), product_id: product_id.clone() }
                }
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
    use super::{
        Entry, Gate, Link, Screen, bootstrapped_supply_port, clean_id, entry_for, gate, id_ok,
        resolve_context, stamp, synthesized_route,
    };

    struct Nop;

    impl std::task::Wake for Nop {
        fn wake(self: std::sync::Arc<Self>) {}
    }

    fn run_blocking<F: std::future::Future>(future: F) -> F::Output {
        let waker = std::sync::Arc::new(Nop).into();
        let mut cx = std::task::Context::from_waker(&waker);
        let mut future = Box::pin(future);
        loop {
            match future.as_mut().poll(&mut cx) {
                std::task::Poll::Ready(value) => return value,
                std::task::Poll::Pending => panic!("future pending"),
            }
        }
    }

    fn ok_response(body: &str) -> Result<erpx_client::TransportResponse, String> {
        Ok(erpx_client::TransportResponse {
            status: 200,
            body: body.to_owned(),
        })
    }

    struct SyncMock {
        get: std::sync::Arc<
            std::sync::Mutex<
                std::collections::VecDeque<Result<erpx_client::TransportResponse, String>>,
            >,
        >,
        calls: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
        headers: std::sync::Arc<std::sync::Mutex<Vec<Vec<(String, String)>>>>,
    }

    impl SyncMock {
        fn new(get: Vec<Result<erpx_client::TransportResponse, String>>) -> Self {
            Self {
                get: std::sync::Arc::new(std::sync::Mutex::new(get.into())),
                calls: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
                headers: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
            }
        }
    }

    impl erpx_client::Transport for SyncMock {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<erpx_client::TransportResponse, String> {
            if url.ends_with("/api/health") {
                return ok_response(r#"{"status":"ok","client":{"apiMin":1,"apiMax":1,"schemaVersion":1,"schemaMin":1,"schemaMax":1,"writesAllowed":true},"attachments":{}}"#);
            }
            self.calls.lock().expect("calls").push(format!("GET {url}"));
            self.headers
                .lock()
                .expect("headers")
                .push(headers.to_vec());
            self.get
                .lock()
                .expect("queue")
                .pop_front()
                .expect("canned GET response")
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<erpx_client::TransportResponse, String> {
            Err("post is not used here".into())
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<erpx_client::TransportResponse, String> {
            Err("patch is not used here".into())
        }
    }

    const CONTEXT_BODY: &str = r#"{"data":{"holdingId":"ho-1","companyId":"co-acme","companySlug":"acme","userId":"us-1","valid":true,"branchSlug":null,"departmentSlug":null,"expiresAt":1893456000000,"options":[{"id":"as-7","version":3,"role":"payroll_approver","companyId":"co-acme","branchId":null,"modules":["people_payroll"],"scopeKind":"holding","scopeNodeId":null,"label":"Payroll","validUntil":1893456000000,"branchSlug":null,"departmentSlug":null}],"selection":{"assignmentId":"as-7","assignmentVersion":3,"revision":42,"expiresAt":1893456000000},"context":{"iam":{"roleRevision":9,"identityVersion":4,"permissions":["payroll.read"],"grantablePermissions":[],"principalId":"pr-1","personId":null,"personUserIds":[]},"modules":["people_payroll"],"beta":false,"expiresAt":1893456000000,"sections":[{"id":"payroll","label":"Payroll","permission":"payroll.read"}]}}}"#;

    fn held_context() -> erpx_client::Context {
        erpx_client::Context::new("co-acme", "as-7", 42, 3, None, None).expect("context")
    }

    fn supply_port_with(
        inbox_get: Vec<Result<erpx_client::TransportResponse, String>>,
        fallback: Option<erpx_client::Context>,
    ) -> (
        Option<erpx_supply_product_ui::HttpSupplyPort<SyncMock>>,
        std::sync::Arc<std::sync::Mutex<Vec<String>>>,
        std::sync::Arc<std::sync::Mutex<Vec<String>>>,
        std::sync::Arc<std::sync::Mutex<Vec<Vec<(String, String)>>>>,
    ) {
        let inbox_mock = SyncMock::new(inbox_get);
        let inbox_calls = inbox_mock.calls.clone();
        let inbox = erpx_client::HttpInbox::new(
            "https://acme.example.test",
            "acme",
            Vec::new(),
            inbox_mock,
        );
        let supply_mock = SyncMock::new(vec![ok_response(r#"{"data":{"rfqs":[]}}"#)]);
        let supply_calls = supply_mock.calls.clone();
        let supply_headers = supply_mock.headers.clone();
        let supply = erpx_supply_product_ui::HttpSupplyPort::new(
            "https://acme.example.test",
            "acme",
            Vec::new(),
            supply_mock,
        );
        (
            bootstrapped_supply_port(inbox, supply, fallback),
            inbox_calls,
            supply_calls,
            supply_headers,
        )
    }

    #[test]
    fn every_screen_has_unique_key_and_label() {
        let all = Screen::all();
        assert_eq!(all.len(), 43);
        for (index, tab) in all.iter().enumerate() {
            assert!(!tab.label().is_empty());
            assert!(!all[..index].iter().any(|seen| seen.key() == tab.key()));
            assert!(!all[..index].iter().any(|seen| seen.label() == tab.label()));
        }
    }

    #[test]
    fn lookup_open_requires_a_bounded_valid_id() {
        assert!(id_ok("rfq-1"));
        assert!(id_ok("  rfq-1  "));
        assert!(id_ok("bill:2026.01_1"));
        assert!(id_ok(&"x".repeat(200)));
        assert!(!id_ok(""));
        assert!(!id_ok("   "));
        assert!(!id_ok("rfq\n1"));
        assert!(!id_ok("rfq 1"));
        assert!(!id_ok("rfq/1"));
        assert!(!id_ok(&"x".repeat(201)));
        assert_eq!(clean_id("  rfq-1  ").as_deref(), Some("rfq-1"));
        assert_eq!(clean_id(""), None);
        assert_eq!(clean_id("   "), None);
        assert_eq!(clean_id("rfq 1"), None);
        assert_eq!(clean_id(&"x".repeat(201)), None);
    }

    #[test]
    fn entry_links_open_typed_records_in_the_matching_workspace() {
        assert_eq!(entry_for("acme", None), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/supply/acme/rfq/rfq-1".to_owned())),
            Entry::Link(Link::Rfq("rfq-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/supply/acme/bill/bill-1".to_owned())),
            Entry::Link(Link::Bill("bill-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/supply/acme/transfer/transfer-1".to_owned())),
            Entry::Link(Link::Transfer("transfer-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/supply/acme/count/count-1".to_owned())),
            Entry::Link(Link::Count("count-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/supply/acme/rfq/rfq-1?tab=lines".to_owned())),
            Entry::Link(Link::Rfq("rfq-1".to_owned()))
        );
        assert_eq!(entry_for("acme", Some("/".to_owned())), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/supply/acme".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/nowhere".to_owned())),
            Entry::Nav
        );
        assert_eq!(synthesized_route(""), None);
    }

    #[test]
    fn entry_fails_closed_on_unscoped_or_malformed_record_links() {
        assert_eq!(
            entry_for("acme", Some("/supply/other/rfq/rfq-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/supply/acme/rfq/".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/supply/acme/rfq".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/supply/acme/bogus/record-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/supply//acme/rfq/rfq-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/supply/acme/bill/has space".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/supply/acme/transfer/{}", "x".repeat(201)))
            ),
            Entry::Unavailable
        );
    }

    #[test]
    fn standalone_mount_bootstraps_its_port_before_rendering_tabs() {
        let source = include_str!("supply.rs");
        let start = source.find("pub fn SupplyStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot = mount.find("standalone_supply_port").expect("bootstrap");
        let tabs = mount.find("HomeView").expect("tabs");
        assert!(boot < tabs);
        let sign_in = mount.find("Sign in required").expect("sign-in card");
        assert!(sign_in < tabs);
        assert!(!mount.contains("HttpSupplyPort::new"));
        assert!(!mount.contains("with_context"));
    }

    #[test]
    fn mount_views_render_read_errors_instead_of_unwrapping() {
        let source = include_str!("supply.rs");
        for view in [
            "fn RfqActView",
            "fn BillDecisionView",
            "fn TransferTransitionView",
            "fn CountReviseView",
            "fn CountTransitionView",
        ] {
            let start = source.find(view).expect("wrapper view");
            let body = &source[start..start + 1400];
            assert!(
                body.contains("Some(Err(error))") && body.contains("error_line(error)"),
                "{view} must render the port error surface"
            );
            assert!(!body.contains(".unwrap()"), "{view} must not unwrap reads");
        }
        let start = source.find("pub fn SupplyStandalone").expect("mount");
        let rest = &source[start..];
        let mount = &rest[..rest.find("#[cfg(test)]").expect("tests")];
        assert!(!mount.contains(".unwrap()"));
        assert!(!mount.contains(".expect("));
    }

    #[test]
    fn bootstrapped_supply_port_holds_context_before_its_first_fetch() {
        let (port, inbox_calls, supply_calls, supply_headers) =
            supply_port_with(vec![ok_response(CONTEXT_BODY)], None);
        let Some(port) = port else {
            panic!("live context must open the supply gate");
        };

        assert_eq!(inbox_calls.lock().expect("calls").len(), 1);
        assert!(
            inbox_calls.lock().expect("calls")[0].contains("work-roles/context")
        );
        assert!(supply_calls.lock().expect("calls").is_empty());
        run_blocking(erpx_supply_product_ui::SupplyPort::list_rfqs(&port)).expect("rfq page");
        assert!(
            supply_calls.lock().expect("calls")[0].contains("/procurement-rfqs")
        );
        let sent = supply_headers.lock().expect("headers");
        let sent_stamp = |name: &str| {
            sent[0]
                .iter()
                .find(|(seen, _)| seen == name)
                .map(|(_, value)| value.as_str())
        };
        assert_eq!(sent_stamp("x-erpx-context-company"), Some("co-acme"));
        assert_eq!(sent_stamp("x-erpx-context-assignment"), Some("as-7"));
        assert_eq!(sent_stamp("x-erpx-context-revision"), Some("42"));
        assert_eq!(sent_stamp("x-erpx-context-assignment-version"), Some("3"));
        assert_eq!(sent_stamp("x-erpx-context-module"), Some("supply"));
        assert_eq!(sent_stamp("x-erpx-context-destination"), Some("supply"));
    }

    #[test]
    fn gate_requires_a_context_and_open_carries_the_four_stamps() {
        assert_eq!(gate(None), Gate::SignInRequired);
        let Gate::Open(open) = gate(Some(held_context())) else {
            panic!("held context must open the gate");
        };
        assert_eq!(open.company(), "co-acme");
        assert_eq!(open.assignment(), "as-7");
        assert_eq!(open.revision(), 42);
        assert_eq!(open.assignment_version(), 3);
        let stamped = stamp(held_context());
        assert_eq!(stamped.module(), Some("supply"));
        assert_eq!(stamped.destination(), Some("supply"));
    }

    #[test]
    fn resolve_context_prefers_live_and_fails_closed_when_stamps_contest() {
        let live = held_context();
        assert_eq!(resolve_context(None, None), Ok(None));
        assert_eq!(
            resolve_context(Some(held_context()), None),
            Ok(Some(held_context()))
        );
        assert_eq!(
            resolve_context(None, Some(held_context())),
            Ok(Some(held_context()))
        );
        assert_eq!(
            resolve_context(Some(live.clone()), Some(live)),
            Ok(Some(held_context()))
        );
        for fallback in [
            erpx_client::Context::new("co-other", "as-7", 42, 3, None, None),
            erpx_client::Context::new("co-acme", "as-9", 42, 3, None, None),
            erpx_client::Context::new("co-acme", "as-7", 43, 3, None, None),
            erpx_client::Context::new("co-acme", "as-7", 42, 4, None, None),
        ] {
            assert_eq!(
                resolve_context(Some(held_context()), fallback),
                Err(()),
                "contested fallback must fail closed"
            );
        }
    }

    #[test]
    fn bootstrapped_supply_port_denies_without_a_live_or_fallback_context() {
        let (port, _inbox_calls, supply_calls, _supply_headers) =
            supply_port_with(vec![Err("unauthorized".into())], None);
        assert!(port.is_none());
        assert!(supply_calls.lock().expect("calls").is_empty());
    }

    #[test]
    fn bootstrapped_supply_port_denies_when_live_and_fallback_contest() {
        let fallback =
            erpx_client::Context::new("co-acme", "as-7", 43, 3, None, None).expect("context");
        let (port, _inbox_calls, supply_calls, _supply_headers) =
            supply_port_with(vec![ok_response(CONTEXT_BODY)], Some(fallback));
        assert!(port.is_none());
        assert!(supply_calls.lock().expect("calls").is_empty());
    }

    #[test]
    fn bootstrapped_supply_port_opens_on_fallback_context_without_live_session() {
        let (port, _inbox_calls, supply_calls, supply_headers) =
            supply_port_with(vec![Err("unauthorized".into())], Some(held_context()));
        let Some(port) = port else {
            panic!("fallback context must open the supply gate");
        };
        assert!(supply_calls.lock().expect("calls").is_empty());
        run_blocking(erpx_supply_product_ui::SupplyPort::list_rfqs(&port)).expect("rfq page");
        let sent = supply_headers.lock().expect("headers");
        let sent_stamp = |name: &str| {
            sent[0]
                .iter()
                .find(|(seen, _)| seen == name)
                .map(|(_, value)| value.as_str())
        };
        assert_eq!(sent_stamp("x-erpx-context-company"), Some("co-acme"));
        assert_eq!(sent_stamp("x-erpx-context-assignment"), Some("as-7"));
        assert_eq!(sent_stamp("x-erpx-context-revision"), Some("42"));
        assert_eq!(sent_stamp("x-erpx-context-assignment-version"), Some("3"));
        assert_eq!(sent_stamp("x-erpx-context-module"), Some("supply"));
        assert_eq!(sent_stamp("x-erpx-context-destination"), Some("supply"));
    }
}
