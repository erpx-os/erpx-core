use std::sync::Arc;

use dioxus::prelude::*;
use erpx_supply_product_ui::screens::{
    BillRecordSection, InventoryQualityHome, PurchasingHome, RfqRecordSection,
    StockPositionRecordSection, bill_section, error_line, rfq_section, stock_position_section,
    transit_pending_losses, transit_section,
};
use erpx_supply_product_ui::{
    BillCaptureJourney, BillDecisionJourney, BillDetail, BillList, HttpSupplyPort,
    InventoryLotRecord, LandedCostList, LandedCostRecord, MovementRecord, PostingSetupPage,
    ProductList, ProductRecord, PurchaseOrderList, PurchaseOrderRecord, QualityHoldList,
    QualityHoldRecord, ReorderPolicyList, ReorderPolicyRecord, RequisitionProgressJourney,
    RfqActJourney, RfqCreateJourney,
    RfqDetail, RfqList, StockCountDetail, StockCountJourney, StockCountList,
    StockCountRecordSection, StockCountReviseJourney, StockCountSaveJourney,
    StockCountTransitionJourney,
    StockMovementJourney, StockRegisterList, SupplierList,
    SupplierPromiseJourney, SupplierRecord, SupplyHome, SupplyPort, Transfer,
    TransferCreateJourney, TransferJourney, TransferList, TransferRecord,
    TransferTransitionJourney, TransitCancelJourney, TransitDetail, TransitDispatchJourney,
    TransitEvent, TransitJourney, TransitList, TransitLossDecideJourney, TransitReceiveJourney,
    TransitRecordSection, WarehouseList, WarehouseRecord,
};

use crate::role_choice::{
    CHANGED, FAIL, FirstUseFail, HttpRolePort, NO_ROLE, RoleEntry, RoleError, RoleList, RoleOption,
    RolePort, RoleWrap, first_use_company_remote, first_use_unselected, go, landing_path,
    pick_still_valid, role_query, roles_revoked, select_and_store_validated, selected_still_valid,
    visible_options,
};
use crate::select::{Gate, gate, record_section_from_raw, record_section_query_ok};

#[derive(Clone)]
struct Port(Arc<dyn SupplyPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

fn stamp(context: erpx_client::Context) -> erpx_client::Context {
    stamp_with(context, crate::select::setting("ERPX_INBOX_COOKIE"))
}

fn stamp_with(context: erpx_client::Context, cookie: Option<String>) -> erpx_client::Context {
    let context = context.with_module("supply").with_destination("supply");
    match (context.proof(), cookie) {
        (None, Some(cookie)) => context.with_proof(cookie),
        _ => context,
    }
}

fn bootstrapped_supply_port<I: erpx_client::Transport, F: erpx_client::Transport>(
    mut inbox: erpx_client::HttpInbox<I>,
    supply: HttpSupplyPort<F>,
    fallback: Option<erpx_client::Context>,
) -> Option<HttpSupplyPort<F>> {
    let denied = crate::select::bootstrap_denied(&mut inbox);
    let live = inbox.context().cloned();
    let stranded = inbox.work_context().is_some() && live.is_none();
    let branch_mismatch = match (inbox.work_context(), live.as_ref()) {
        (Some(work), Some(context)) => work.branch_slug() != context.branch(),
        _ => false,
    };
    match crate::select::resolve_context(live, fallback, denied || stranded || branch_mismatch) {
        Ok(context) => match gate(context) {
            Gate::Open(context) => Some(supply.with_context(stamp(context))),
            Gate::SignInRequired => None,
        },
        Err(()) => None,
    }
}

fn session_stamp(headers: &[(String, String)]) -> String {
    let mut out = format!("{}:", headers.len());
    for (name, value) in headers {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in name.bytes().chain(value.bytes()) {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        out.push_str(&format!("{}:{name}:{}:{hash:x};", value.len(), name.len()));
    }
    out
}

fn port_key(
    base: &str,
    slug: &str,
    headers: &[(String, String)],
    context: &erpx_client::Context,
    user: Option<&str>,
) -> String {
    fn push(out: &mut String, value: &str) {
        out.push_str(&value.len().to_string());
        out.push(':');
        out.push_str(value);
        out.push(';');
    }
    fn push_opt(out: &mut String, value: Option<&str>) {
        match value {
            Some(value) => push(out, value),
            None => out.push_str("-;"),
        }
    }
    let mut out = String::new();
    push(&mut out, base);
    push(&mut out, slug);
    out.push_str(&session_stamp(headers));
    push(&mut out, context.company());
    push(&mut out, context.assignment());
    push(&mut out, &context.revision().to_string());
    push(&mut out, &context.assignment_version().to_string());
    push_opt(&mut out, context.branch());
    push_opt(&mut out, context.department());
    push_opt(&mut out, context.module());
    push_opt(&mut out, context.destination());
    push_opt(&mut out, context.proof());
    push_opt(&mut out, user);
    out
}

fn mount_key(prefix: &str, id: &str, stamp: &str) -> String {
    format!("{prefix}-{id}-{stamp}")
}

fn standalone_supply_port(
    stand: &crate::select::Stand,
    selector: Option<String>,
    fallback: Option<erpx_client::Context>,
) -> Option<Arc<dyn SupplyPort>> {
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
    let port = bootstrapped_supply_port(inbox, supply, fallback)?;
    Some(Arc::new(port))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Home,
    InventoryQualityHome,
    PurchasingHome,
    Stock,
    Rfqs,
    NewRfq,
    Rfq,
    RfqAct,
    Bills,
    Bill,
    BillCapture,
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
    TransitDispatch,
    TransitCancel,
    TransitReceive,
    TransitLoss,
    Quality,
    Lot,
    LandedCosts,
    Products,
    PurchaseOrders,
    ReorderPolicies,
    RequisitionProgress,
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
    RoleChoice,
    Launch,
}

impl Screen {
    fn all() -> [Screen; 51] {
        [
            Screen::Home,
            Screen::InventoryQualityHome,
            Screen::PurchasingHome,
            Screen::Stock,
            Screen::Rfqs,
            Screen::NewRfq,
            Screen::Rfq,
            Screen::RfqAct,
            Screen::Bills,
            Screen::Bill,
            Screen::BillCapture,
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
            Screen::TransitDispatch,
            Screen::TransitCancel,
            Screen::TransitReceive,
            Screen::TransitLoss,
            Screen::Quality,
            Screen::Lot,
            Screen::LandedCosts,
            Screen::Products,
            Screen::PurchaseOrders,
            Screen::ReorderPolicies,
            Screen::RequisitionProgress,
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
            Screen::InventoryQualityHome => "sup-inventory-quality-home",
            Screen::PurchasingHome => "sup-purchasing-home",
            Screen::Stock => "sup-stock",
            Screen::Rfqs => "sup-rfqs",
            Screen::NewRfq => "sup-rfq-new",
            Screen::Rfq => "sup-rfq",
            Screen::RfqAct => "sup-rfq-act",
            Screen::Bills => "sup-bills",
            Screen::Bill => "sup-bill",
            Screen::BillCapture => "sup-bill-capture",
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
            Screen::TransitDispatch => "sup-transit-dispatch",
            Screen::TransitCancel => "sup-transit-cancel",
            Screen::TransitReceive => "sup-transit-receive",
            Screen::TransitLoss => "sup-transit-loss",
            Screen::Quality => "sup-quality",
            Screen::Lot => "sup-lot",
            Screen::LandedCosts => "sup-landed-costs",
            Screen::Products => "sup-products",
            Screen::PurchaseOrders => "sup-purchase-orders",
            Screen::ReorderPolicies => "sup-reorder-policies",
            Screen::RequisitionProgress => "sup-requisition-progress",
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
            Screen::RoleChoice => "sup-role-choice",
            Screen::Launch => "sup-launch",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Screen::Home => "Home",
            Screen::InventoryQualityHome => "Inventory & quality",
            Screen::PurchasingHome => "Purchasing",
            Screen::Stock => "Stock movements",
            Screen::Rfqs => "RFQs",
            Screen::NewRfq => "New RFQ",
            Screen::Rfq => "RFQ record",
            Screen::RfqAct => "RFQ act",
            Screen::Bills => "Supplier bills",
            Screen::Bill => "Bill record",
            Screen::BillCapture => "Capture bill",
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
            Screen::TransitDispatch => "Transit dispatch",
            Screen::TransitCancel => "Transit cancel",
            Screen::TransitReceive => "Transit receive",
            Screen::TransitLoss => "Transit loss decision",
            Screen::Quality => "Quality holds",
            Screen::Lot => "Inventory lot",
            Screen::LandedCosts => "Landed costs",
            Screen::Products => "Products",
            Screen::PurchaseOrders => "Purchase orders",
            Screen::ReorderPolicies => "Reorder policies",
            Screen::RequisitionProgress => "Requisition progress",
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
            Screen::RoleChoice => "Work role",
            Screen::Launch => "Launch",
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

fn count_section_ok(section: &str) -> bool {
    section == "overview"
}

fn count_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"])
}

fn count_section_for(path_section: Option<&str>, raw: &str) -> Option<String> {
    if !count_query_ok(raw) || section_key_ambiguous(raw) {
        return None;
    }
    if let Some(section) = path_section {
        return count_section_ok(section).then(|| section.to_owned());
    }
    Some(
        record_section_from_raw(raw, &["overview"])
            .ok()?
            .unwrap_or_else(|| "overview".to_owned()),
    )
}

fn record_section_for(
    path_section: Option<&str>,
    raw: &str,
    canonical: fn(&str) -> Option<&'static str>,
) -> Option<String> {
    if !record_section_query_ok(raw, &["overview"]) || section_key_ambiguous(raw) {
        return None;
    }
    if let Some(section) = path_section {
        return (!section.is_empty())
            .then(|| canonical(section))
            .flatten()
            .map(str::to_owned);
    }
    Some(
        record_section_from_raw(raw, &["overview"])
            .ok()?
            .unwrap_or_else(|| "overview".to_owned()),
    )
}

fn warehouse_section_ok(section: &str) -> bool {
    section == "overview"
}

pub(crate) fn section_key_ambiguous(raw: &str) -> bool {
    fn key_ambiguous(pair: &str, exact_ok: bool) -> bool {
        let Some(key) = pair.split('=').next().and_then(pct) else {
            return false;
        };
        let trimmed = key.trim_end_matches(|ch: char| ch <= ' ');
        let record = trimmed.eq_ignore_ascii_case("recordsection");
        let section = trimmed.eq_ignore_ascii_case("section");
        if exact_ok {
            (record && key != "recordSection") || (section && key != "section")
        } else {
            record || section
        }
    }
    let bare = raw.split('#').next().unwrap_or_default();
    let mut segments = bare.split('?');
    let _ = segments.next();
    segments.any(|segment| {
        segment.split('&').any(|pair| {
            let mut parts = pair.split(';');
            let first = parts.next().unwrap_or_default();
            key_ambiguous(first, true) || parts.any(|part| key_ambiguous(part, false))
        })
    })
}

fn warehouse_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"]) && !section_key_ambiguous(raw)
}

fn transfer_section_ok(section: &str) -> bool {
    section == "overview"
}

fn transfer_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"]) && !section_key_ambiguous(raw)
}

fn stock_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"]) && !section_key_ambiguous(raw)
}

fn posting_query_ok(raw: &str) -> bool {
    record_section_query_ok(raw, &["overview"]) && !section_key_ambiguous(raw)
}

fn slug_switched(prev: &str, next: &str) -> bool {
    prev != next
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Link {
    Rfq(String, String),
    Bill(String, String),
    Transit(String, String),
    PurchaseOrder(String),
    Transfer(String),
    Count(String, String),
    LandedCost(String),
    Warehouse(String),
    QualityHold(String),
    Lot(String),
    Movement(String),
    Product(String),
    ReorderPolicy(String),
    RequisitionProgress(String),
    Supplier(String),
    StockPosition(String, String, String),
    RoleChoice(RoleEntry),
    Launch(RoleEntry),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    Nav,
    InventoryQualityHome,
    PurchasingHome,
    Stock,
    Bills,
    Quality,
    PostingSetup,
    PurchaseOrders,
    Rfqs,
    LandedCosts,
    Suppliers,
    Link(Link),
    Unavailable,
}

fn pct(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let digit = |byte: u8| -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            b'A'..=b'F' => Some(byte - b'A' + 10),
            _ => None,
        }
    };
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let hi = digit(*bytes.get(index + 1)?)?;
            let lo = digit(*bytes.get(index + 2)?)?;
            out.push(hi * 16 + lo);
            index += 3;
        } else if bytes[index] == b'+' {
            out.push(b' ');
            index += 1;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn role_entry_for(slug: &str, query: Option<&str>) -> Entry {
    let Some(query) = query else {
        return Entry::Unavailable;
    };
    let Some(role) = role_query(&format!("?{query}")) else {
        return Entry::Unavailable;
    };
    let next_slug = stripped_once(&role.next).split('/').nth(2).and_then(pct);
    if next_slug.as_deref() != Some(slug) {
        return Entry::Unavailable;
    }
    Entry::Link(Link::RoleChoice(role))
}

fn launch_entry_for(slug: &str, query: Option<&str>) -> Entry {
    let Some(query) = query else {
        return Entry::Unavailable;
    };
    let Some(role) = role_query(&format!("?{query}")) else {
        return Entry::Unavailable;
    };
    let next_slug = stripped_once(&role.next).split('/').nth(2).and_then(pct);
    if next_slug.as_deref() != Some(slug) {
        return Entry::Unavailable;
    }
    Entry::Link(Link::Launch(role))
}

fn inventory_product_query(query: Option<&str>) -> bool {
    let Some(query) = query else {
        return false;
    };
    let mut count = 0;
    let mut inventory: Option<bool> = None;
    for pair in query.split('&') {
        if pair == "product" {
            count += 1;
            inventory = None;
        } else if let Some(value) = pair.strip_prefix("product=") {
            count += 1;
            inventory = pct(value).map(|value| value == "inventory");
        }
    }
    count == 1 && inventory == Some(true)
}

fn stripped_once(path: &str) -> &str {
    for base in ["/dom", "/blitz"] {
        if let Some(rest) = path.strip_prefix(base) {
            if rest.starts_with('/') {
                return rest;
            }
        }
    }
    path
}

fn entry_for(slug: &str, raw: Option<String>) -> Entry {
    let Some(raw) = raw else {
        return Entry::Nav;
    };
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    let head = raw.split('#').next().unwrap_or_default();
    let query = head.split_once('?').map(|(_, query)| query);
    if path == "/launch" || path.starts_with("/launch/") {
        if path != "/launch" {
            return Entry::Unavailable;
        }
        return launch_entry_for(slug, query);
    }
    if path == "/choose-work-role" || path.starts_with("/choose-work-role/") {
        if path != "/choose-work-role" {
            return Entry::Unavailable;
        }
        return role_entry_for(slug, query);
    }
    if matches!(
        path,
        "/product-entry" | "/dom/product-entry" | "/blitz/product-entry"
    ) && !(!slug.is_empty() && inventory_product_query(query))
    {
        return Entry::Nav;
    }
    if path.starts_with("/product-entry/")
        || path.starts_with("/dom/product-entry/")
        || path.starts_with("/blitz/product-entry/")
    {
        return Entry::Unavailable;
    }
    let prefixed_owned;
    let path = if path.starts_with("/dom/") || path.starts_with("/blitz/") {
        let once = stripped_once(path);
        let twice = stripped_once(once);
        if twice != once && twice.starts_with("/holdings/") {
            return Entry::Unavailable;
        }
        if once.starts_with("/holdings/") {
            prefixed_owned = once.to_owned();
            &prefixed_owned
        } else {
            path
        }
    } else {
        path
    };
    if path.starts_with("/holdings/") {
        let parts: Vec<&str> = path.split('/').collect();
        if parts.len() >= 4 && parts[3] == "launch" {
            if parts.get(2) != Some(&slug) || parts.len() != 4 {
                return Entry::Unavailable;
            }
            return launch_entry_for(slug, query);
        }
        if parts.len() >= 4 && parts[3] == "choose-work-role" {
            if parts.get(2) != Some(&slug) || parts.len() != 4 {
                return Entry::Unavailable;
            }
            return role_entry_for(slug, query);
        }
        if parts.len() >= 4 && parts[3] == "product-entry" {
            if slug.is_empty() || parts.get(2) != Some(&slug) || parts.len() != 4 {
                return Entry::Unavailable;
            }
            return Entry::Nav;
        }
        let at = if parts.get(3) == Some(&"@record") { 4 } else { 3 };
        if parts.len() > at + 1
            && parts.get(at) == Some(&"inventory-quality")
            && parts.get(at + 1) == Some(&"counts")
        {
            return entry_for_holding_count(path, slug, &raw);
        }
        if parts.len() > at + 2
            && parts.get(at) == Some(&"inventory-quality")
            && parts.get(at + 1) == Some(&"records")
            && parts.get(at + 2) == Some(&"warehouse")
        {
            return entry_for_holding_warehouse(path, slug, &raw);
        }
        if parts.len() > at + 1
            && parts.get(at) == Some(&"inventory-quality")
            && parts.get(at + 1) == Some(&"transfers")
        {
            return entry_for_holding_transfer(path, slug, &raw);
        }
        let quality = entry_for_holding_quality(path, slug, &raw);
        if quality != Entry::Nav {
            return quality;
        }
        let lot = entry_for_holding_lot(path, slug, &raw);
        if lot != Entry::Nav {
            return lot;
        }
        let movement = entry_for_holding_movement(path, slug, &raw);
        if movement != Entry::Nav {
            return movement;
        }
        let product = entry_for_holding_product(path, slug, &raw);
        if product != Entry::Nav {
            return product;
        }
        let reorder = entry_for_holding_reorder(path, slug, &raw);
        if reorder != Entry::Nav {
            return reorder;
        }
        let requisition_progress =
            entry_for_holding_requisition_progress(path, slug, &raw);
        if requisition_progress != Entry::Nav {
            return requisition_progress;
        }
        let stock_position = entry_for_holding_stock_position(path, slug, &raw);
        if stock_position != Entry::Nav {
            return stock_position;
        }
        let stock = entry_for_holding_stock(path, slug, &raw);
        if stock != Entry::Nav {
            return stock;
        }
        let transit = entry_for_holding_transit(path, slug, &raw);
        if transit != Entry::Nav {
            return transit;
        }
        let purchase_order = entry_for_holding_purchase_order(path, slug, &raw);
        if purchase_order != Entry::Nav {
            return purchase_order;
        }
        let rfq = entry_for_holding_rfq(path, slug, &raw);
        if rfq != Entry::Nav {
            return rfq;
        }
        let posting = entry_for_holding_posting_setup(path, slug, &raw);
        if posting != Entry::Nav {
            return posting;
        }
        let home = entry_for_holding_inventory_quality_home(path, slug);
        if home != Entry::Nav {
            return home;
        }
        let purchasing_home = entry_for_holding_purchasing_home(path, slug);
        if purchasing_home != Entry::Nav {
            return purchasing_home;
        }
        let bills = entry_for_holding_supplier_bills(path, slug, &raw);
        if bills != Entry::Nav {
            return bills;
        }
        return entry_for_holding_landed_cost(path, slug, &raw);
    }
    let legacy = legacy_progress_entry(slug, &path, &raw);
    if legacy != Entry::Nav {
        return legacy;
    }
    if !path.starts_with("/supply/") {
        if !slug.is_empty()
            && matches!(path, "" | "/" | "/dom" | "/dom/" | "/blitz" | "/blitz/" | "/product-entry" | "/dom/product-entry" | "/blitz/product-entry")
            && inventory_product_query(query)
        {
            return Entry::InventoryQualityHome;
        }
        return Entry::Nav;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if !slug.is_empty() && parts.len() == 3 && parts[1] == "supply" && parts[2] == slug {
        return if inventory_product_query(query) {
            Entry::InventoryQualityHome
        } else {
            Entry::Nav
        };
    }
    if parts.len() == 4 && parts[1] == "supply" && parts[3] == "product-entry" {
        return if !slug.is_empty() && parts[2] == slug {
            Entry::Nav
        } else {
            Entry::Unavailable
        };
    }
    if parts.len() == 4 && parts[1] == "supply" {
        if slug.is_empty() || parts[2] != slug {
            return Entry::Unavailable;
        }
        return match parts[3] {
            "rfqs" => Entry::Rfqs,
            "bills" => Entry::Bills,
            "quality" => Entry::Quality,
            "landed-costs" => Entry::LandedCosts,
            "suppliers" => Entry::Suppliers,
            "stock" if stock_query_ok(&raw) => Entry::Stock,
            "posting-setup" if posting_query_ok(&raw) => Entry::PostingSetup,
            _ => Entry::Unavailable,
        };
    }
    if (parts.len() != 5 && parts.len() != 6)
        || slug.is_empty()
        || parts[0] != ""
        || parts[1] != "supply"
        || parts[2] != slug
    {
        return Entry::Unavailable;
    }
    let id = parts[4];
    if id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    if parts[3] == "count" {
        if slug.is_empty() {
            return Entry::Unavailable;
        }
        let section = match count_section_for(parts.get(5).copied(), &raw) {
            Some(section) => section,
            None => return Entry::Unavailable,
        };
        return Entry::Link(Link::Count(id.to_owned(), section));
    }
    if parts[3] == "rfq" {
        if slug.is_empty() {
            return Entry::Unavailable;
        }
        let section = match record_section_for(parts.get(5).copied(), &raw, rfq_section) {
            Some(section) => section,
            None => return Entry::Unavailable,
        };
        return Entry::Link(Link::Rfq(id.to_owned(), section));
    }
    if parts[3] == "transit" {
        if slug.is_empty() {
            return Entry::Unavailable;
        }
        let section =
            match record_section_for(parts.get(5).copied(), &raw, transit_section) {
                Some(section) => section,
                None => return Entry::Unavailable,
            };
        return Entry::Link(Link::Transit(id.to_owned(), section));
    }
    if parts[3] == "bill" {
        if slug.is_empty() {
            return Entry::Unavailable;
        }
        let section = match record_section_for(parts.get(5).copied(), &raw, bill_section) {
            Some(section) => section,
            None => return Entry::Unavailable,
        };
        return Entry::Link(Link::Bill(id.to_owned(), section));
    }
    if parts[3] == "movement" {
        if slug.is_empty()
            || (parts.len() == 6 && parts[5] != "overview")
            || !record_section_query_ok(&raw, &["overview"])
            || section_key_ambiguous(&raw)
        {
            return Entry::Unavailable;
        }
        return Entry::Link(Link::Movement(id.to_owned()));
    }
    if parts.len() != 5 {
        return Entry::Unavailable;
    }
    if !record_section_query_ok(&raw, &["overview"]) || section_key_ambiguous(&raw) {
        return Entry::Unavailable;
    }
    match parts[3] {
        "transfer" => Entry::Link(Link::Transfer(id.to_owned())),
        "purchase-order" => Entry::Link(Link::PurchaseOrder(id.to_owned())),
        "landed-cost" | "landed-costs" => Entry::Link(Link::LandedCost(id.to_owned())),
        "quality" => Entry::Link(Link::QualityHold(id.to_owned())),
        "requisition-progress" => Entry::Link(Link::RequisitionProgress(id.to_owned())),
        "supplier" => Entry::Link(Link::Supplier(id.to_owned())),
        "posting-setup" if id == "posting" => Entry::PostingSetup,
        _ => Entry::Unavailable,
    }
}

fn legacy_progress_entry(slug: &str, path: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let query_ok =
        record_section_query_ok(raw, &["overview"]) && !section_key_ambiguous(raw);
    let is_legacy = matches!(
        parts.as_slice(),
        ["", "procurement-rfqs", ..] | ["", "commerce", "orders", ..] | ["", "supplier-bills", ..]
    );
    if !is_legacy {
        return Entry::Nav;
    }
    if slug.is_empty() || !query_ok {
        return Entry::Unavailable;
    }
    match parts.as_slice() {
        ["", "procurement-rfqs", id] if id.trim() == *id && id_ok(id) => {
            Entry::Link(Link::Rfq((*id).to_owned(), "overview".to_owned()))
        }
        ["", "commerce", "orders", id] if id.trim() == *id && id_ok(id) => {
            Entry::Link(Link::PurchaseOrder((*id).to_owned()))
        }
        ["", "supplier-bills"] => Entry::Bills,
        _ => Entry::Unavailable,
    }
}

fn entry_for_holding_landed_cost(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let at = if parts.get(3) == Some(&"@record") { 4 } else { 3 };
    if parts.len() < at + 2
        || parts.get(at) != Some(&"purchasing")
        || parts.get(at + 1) != Some(&"landed-costs")
    {
        return Entry::Nav;
    }
    if slug.is_empty() || parts.get(2) != Some(&slug) {
        return Entry::Unavailable;
    }
    if parts.len() == at + 2 {
        return Entry::Nav;
    }
    if parts.len() > at + 4 {
        return Entry::Unavailable;
    }
    let id = parts[at + 2];
    if id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    if parts.len() == at + 4 && parts[at + 3] != "overview" {
        return Entry::Unavailable;
    }
    if !record_section_query_ok(raw, &["overview"]) || section_key_ambiguous(raw) {
        return Entry::Unavailable;
    }
    Entry::Link(Link::LandedCost(id.to_owned()))
}

fn entry_for_holding_inventory_quality_home(path: &str, slug: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let at = if parts.get(3) == Some(&"@record") { 4 } else { 3 };
    if parts.get(at) != Some(&"inventory-quality") {
        return Entry::Nav;
    }
    if parts.len() == at + 1 {
        if slug.is_empty() || parts.get(2) != Some(&slug) {
            return Entry::Unavailable;
        }
        return Entry::InventoryQualityHome;
    }
    if parts.get(at + 1) == Some(&"") {
        return Entry::Unavailable;
    }
    Entry::Nav
}

fn entry_for_holding_purchasing_home(path: &str, slug: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let at = if parts.get(3) == Some(&"@record") { 4 } else { 3 };
    if parts.get(at) != Some(&"purchasing") {
        return Entry::Nav;
    }
    if parts.len() == at + 1 {
        if slug.is_empty() || parts.get(2) != Some(&slug) {
            return Entry::Unavailable;
        }
        return Entry::PurchasingHome;
    }
    if parts.get(at + 1) == Some(&"") {
        return Entry::Unavailable;
    }
    Entry::Nav
}

fn entry_for_holding_supplier_bills(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let at = if parts.get(3) == Some(&"@record") { 4 } else { 3 };
    if parts.get(at) != Some(&"purchasing") || parts.get(at + 1) != Some(&"supplier-bills") {
        return Entry::Nav;
    }
    if parts.get(at + 2) == Some(&"") {
        return Entry::Unavailable;
    }
    if slug.is_empty() || parts.get(2) != Some(&slug) {
        return Entry::Unavailable;
    }
    let id_at = at + 2;
    if parts.len() == id_at {
        return Entry::Bills;
    }
    if parts.len() > id_at + 2 {
        return Entry::Unavailable;
    }
    let id = parts[id_at];
    if id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    let section = match record_section_for(parts.get(id_at + 1).copied(), raw, bill_section) {
        Some(section) => section,
        None => return Entry::Unavailable,
    };
    Entry::Link(Link::Bill(id.to_owned(), section))
}

fn entry_for_holding_count(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let at = if parts.get(3) == Some(&"@record") { 4 } else { 3 };
    if parts.len() < at + 2
        || parts.get(at) != Some(&"inventory-quality")
        || parts.get(at + 1) != Some(&"counts")
    {
        return Entry::Nav;
    }
    if slug.is_empty() || parts[2] != slug {
        return Entry::Unavailable;
    }
    let id_at = at + 2;
    if parts.len() == id_at {
        return Entry::Nav;
    }
    if parts.len() > id_at + 2 {
        return Entry::Unavailable;
    }
    let id = parts[id_at];
    if id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    let section = match count_section_for(parts.get(id_at + 1).copied(), raw) {
        Some(section) => section,
        None => return Entry::Unavailable,
    };
    Entry::Link(Link::Count(id.to_owned(), section))
}

fn entry_for_holding_warehouse(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let at = if parts.get(3) == Some(&"@record") { 4 } else { 3 };
    if parts.len() < at + 3
        || parts.get(at) != Some(&"inventory-quality")
        || parts.get(at + 1) != Some(&"records")
        || parts.get(at + 2) != Some(&"warehouse")
    {
        return Entry::Nav;
    }
    if slug.is_empty() || parts[2] != slug {
        return Entry::Unavailable;
    }
    let id_at = at + 3;
    if parts.len() == id_at {
        return Entry::Nav;
    }
    if parts.len() > id_at + 2 {
        return Entry::Unavailable;
    }
    let id = parts[id_at];
    if id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    if parts.len() == id_at + 2 && !warehouse_section_ok(parts[id_at + 1]) {
        return Entry::Unavailable;
    }
    if !warehouse_query_ok(raw) {
        return Entry::Unavailable;
    }
    Entry::Link(Link::Warehouse(id.to_owned()))
}

fn entry_for_holding_transfer(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let at = if parts.get(3) == Some(&"@record") { 4 } else { 3 };
    if parts.len() < at + 2
        || parts.get(at) != Some(&"inventory-quality")
        || parts.get(at + 1) != Some(&"transfers")
    {
        return Entry::Nav;
    }
    if slug.is_empty() || parts[2] != slug {
        return Entry::Unavailable;
    }
    let id_at = at + 2;
    if parts.len() == id_at {
        return Entry::Nav;
    }
    if parts.len() > id_at + 2 {
        return Entry::Unavailable;
    }
    let id = parts[id_at];
    if id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    if parts.len() == id_at + 2 && !transfer_section_ok(parts[id_at + 1]) {
        return Entry::Unavailable;
    }
    if !transfer_query_ok(raw) {
        return Entry::Unavailable;
    }
    Entry::Link(Link::Transfer(id.to_owned()))
}

fn holding_record_id(
    path: &str,
    slug: &str,
    raw: &str,
    prefix: &[&str],
) -> Result<Option<String>, ()> {
    let parts: Vec<&str> = path.split('/').collect();
    let at = if parts.get(3) == Some(&"@record") { 4 } else { 3 };
    let matched = parts.len() >= at + prefix.len()
        && prefix
            .iter()
            .enumerate()
            .all(|(index, segment)| parts.get(at + index) == Some(segment));
    if !matched {
        return Ok(None);
    }
    if slug.is_empty() || parts.get(2) != Some(&slug) {
        return Err(());
    }
    let id_at = at + prefix.len();
    if parts.len() == id_at {
        return Ok(None);
    }
    if parts.len() > id_at + 2 {
        return Err(());
    }
    let id = parts[id_at];
    if id.trim() != id || !id_ok(id) {
        return Err(());
    }
    if parts.len() == id_at + 2 && parts[id_at + 1] != "overview" {
        return Err(());
    }
    if !record_section_query_ok(raw, &["overview"]) || section_key_ambiguous(raw) {
        return Err(());
    }
    Ok(Some(id.to_owned()))
}

fn entry_for_holding_quality(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let at = if parts.get(3) == Some(&"@record") { 4 } else { 3 };
    if parts.get(at) != Some(&"inventory-quality") || parts.get(at + 1) != Some(&"quality") {
        return Entry::Nav;
    }
    if parts.get(at + 2) == Some(&"") {
        return Entry::Unavailable;
    }
    match holding_record_id(path, slug, raw, &["inventory-quality", "quality"]) {
        Ok(Some(id)) => Entry::Link(Link::QualityHold(id)),
        Ok(None) => {
            if slug.is_empty() || parts.get(2) != Some(&slug) {
                Entry::Unavailable
            } else {
                Entry::Quality
            }
        }
        Err(()) => Entry::Unavailable,
    }
}

fn entry_for_holding_lot(path: &str, slug: &str, raw: &str) -> Entry {
    match holding_record_id(
        path,
        slug,
        raw,
        &["inventory-quality", "records", "inventory_lot"],
    ) {
        Ok(Some(id)) => Entry::Link(Link::Lot(id)),
        Ok(None) => Entry::Nav,
        Err(()) => Entry::Unavailable,
    }
}

fn entry_for_holding_movement(path: &str, slug: &str, raw: &str) -> Entry {
    match holding_record_id(
        path,
        slug,
        raw,
        &["inventory-quality", "records", "inventory_movement"],
    ) {
        Ok(Some(id)) => Entry::Link(Link::Movement(id)),
        Ok(None) => Entry::Nav,
        Err(()) => Entry::Unavailable,
    }
}

fn entry_for_holding_product(path: &str, slug: &str, raw: &str) -> Entry {
    match holding_record_id(
        path,
        slug,
        raw,
        &["inventory-quality", "records", "product"],
    ) {
        Ok(Some(id)) => Entry::Link(Link::Product(id)),
        Ok(None) => Entry::Nav,
        Err(()) => Entry::Unavailable,
    }
}

fn entry_for_holding_reorder(path: &str, slug: &str, raw: &str) -> Entry {
    match holding_record_id(
        path,
        slug,
        raw,
        &["inventory-quality", "records", "reorder_policy"],
    ) {
        Ok(Some(id)) => Entry::Link(Link::ReorderPolicy(id)),
        Ok(None) => Entry::Nav,
        Err(()) => Entry::Unavailable,
    }
}

fn entry_for_holding_transit(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let at = if parts.get(3) == Some(&"@record") { 4 } else { 3 };
    if parts.len() < at + 2
        || parts.get(at) != Some(&"inventory-quality")
        || parts.get(at + 1) != Some(&"transit")
    {
        return Entry::Nav;
    }
    if slug.is_empty() || parts[2] != slug {
        return Entry::Unavailable;
    }
    let id_at = at + 2;
    if parts.len() == id_at {
        return Entry::Nav;
    }
    if parts.len() > id_at + 2 {
        return Entry::Unavailable;
    }
    let id = parts[id_at];
    if id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    let section =
        match record_section_for(parts.get(id_at + 1).copied(), raw, transit_section) {
            Some(section) => section,
            None => return Entry::Unavailable,
        };
    Entry::Link(Link::Transit(id.to_owned(), section))
}

fn entry_for_holding_purchase_order(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let at = if parts.get(3) == Some(&"@record") { 4 } else { 3 };
    if parts.get(at) != Some(&"purchasing") || parts.get(at + 1) != Some(&"orders") {
        return Entry::Nav;
    }
    if parts.get(at + 2) == Some(&"") {
        return Entry::Unavailable;
    }
    match holding_record_id(path, slug, raw, &["purchasing", "orders"]) {
        Ok(Some(id)) => Entry::Link(Link::PurchaseOrder(id)),
        Ok(None) => Entry::PurchaseOrders,
        Err(()) => Entry::Unavailable,
    }
}

fn entry_for_holding_requisition_progress(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let at = if parts.get(3) == Some(&"@record") { 4 } else { 3 };
    if parts.get(at) != Some(&"purchasing") || parts.get(at + 1) != Some(&"requisitions") {
        return Entry::Nav;
    }
    if slug.is_empty() || parts.get(2) != Some(&slug) {
        return Entry::Unavailable;
    }
    if parts.len() == at + 2 {
        return Entry::Nav;
    }
    if parts.len() != at + 4 || parts.get(at + 3) != Some(&"progress") {
        return Entry::Unavailable;
    }
    let id = parts[at + 2];
    if id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    if !record_section_query_ok(raw, &["overview"]) || section_key_ambiguous(raw) {
        return Entry::Unavailable;
    }
    Entry::Link(Link::RequisitionProgress(id.to_owned()))
}

fn entry_for_holding_rfq(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let at = if parts.get(3) == Some(&"@record") { 4 } else { 3 };
    if parts.len() < at + 2
        || parts.get(at) != Some(&"purchasing")
        || parts.get(at + 1) != Some(&"rfqs")
    {
        return Entry::Nav;
    }
    if slug.is_empty() || parts[2] != slug {
        return Entry::Unavailable;
    }
    let id_at = at + 2;
    if parts.len() == id_at {
        return Entry::Nav;
    }
    if parts.len() > id_at + 2 {
        return Entry::Unavailable;
    }
    let id = parts[id_at];
    if id.trim() != id || !id_ok(id) {
        return Entry::Unavailable;
    }
    let section = match record_section_for(parts.get(id_at + 1).copied(), raw, rfq_section) {
        Some(section) => section,
        None => return Entry::Unavailable,
    };
    Entry::Link(Link::Rfq(id.to_owned(), section))
}

fn stock_position_warehouse_id(raw: &str) -> Option<String> {
    let bare = raw.split('#').next().unwrap_or_default();
    let query = bare.split_once('?').map(|(_, query)| query)?;
    let mut warehouse = None::<String>;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (raw_key, raw_value) = pair.split_once('=').unwrap_or((pair, ""));
        let key = pct(raw_key)?;
        if key != "warehouseId" {
            if key.eq_ignore_ascii_case("warehouseId") {
                return None;
            }
            continue;
        }
        if warehouse.is_some() {
            return None;
        }
        let value = pct(raw_value)?;
        if value.trim() != value || !id_ok(&value) {
            return None;
        }
        warehouse = Some(value);
    }
    warehouse
}

fn entry_for_holding_stock(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let at = if parts.get(3) == Some(&"@record") { 4 } else { 3 };
    if parts.get(at) != Some(&"inventory-quality") || parts.get(at + 1) != Some(&"stock") {
        return Entry::Nav;
    }
    if slug.is_empty()
        || parts.get(2) != Some(&slug)
        || parts.len() != at + 2
        || !stock_query_ok(raw)
    {
        return Entry::Unavailable;
    }
    Entry::Stock
}

fn entry_for_holding_stock_position(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let at = if parts.get(3) == Some(&"@record") { 4 } else { 3 };
    if parts.len() < at + 3
        || parts.get(at) != Some(&"inventory-quality")
        || parts.get(at + 1) != Some(&"records")
        || parts.get(at + 2) != Some(&"stock_position")
    {
        return Entry::Nav;
    }
    if slug.is_empty() || parts[2] != slug {
        return Entry::Unavailable;
    }
    let id_at = at + 3;
    if parts.len() == id_at {
        return Entry::Nav;
    }
    if parts.len() > id_at + 2 {
        return Entry::Unavailable;
    }
    let product = parts[id_at];
    if product.trim() != product || !id_ok(product) {
        return Entry::Unavailable;
    }
    let section =
        match record_section_for(parts.get(id_at + 1).copied(), raw, stock_position_section) {
            Some(section) => section,
            None => return Entry::Unavailable,
        };
    match stock_position_warehouse_id(raw) {
        Some(warehouse) => {
            Entry::Link(Link::StockPosition(warehouse, product.to_owned(), section))
        }
        None => Entry::Unavailable,
    }
}

fn entry_for_holding_posting_setup(path: &str, slug: &str, raw: &str) -> Entry {
    let parts: Vec<&str> = path.split('/').collect();
    let at = if parts.get(3) == Some(&"@record") { 4 } else { 3 };
    if parts.get(at) != Some(&"purchasing") || parts.get(at + 1) != Some(&"setup") {
        return Entry::Nav;
    }
    if slug.is_empty()
        || parts.get(2) != Some(&slug)
        || !posting_query_ok(raw)
        || (parts.len() != at + 2 && parts.len() != at + 3)
        || (parts.len() == at + 3 && parts.get(at + 2) != Some(&"posting"))
    {
        return Entry::Unavailable;
    }
    Entry::PostingSetup
}

fn follow(prev: &Entry, next: &Entry) -> Option<(Screen, Option<Link>)> {
    if prev == next {
        return None;
    }
    match next {
        Entry::Nav => Some((Screen::Home, None)),
        Entry::InventoryQualityHome => Some((Screen::InventoryQualityHome, None)),
        Entry::PurchasingHome => Some((Screen::PurchasingHome, None)),
        Entry::Stock => Some((Screen::Stock, None)),
        Entry::Bills => Some((Screen::Bills, None)),
        Entry::Quality => Some((Screen::Quality, None)),
        Entry::PostingSetup => Some((Screen::PostingSetup, None)),
        Entry::PurchaseOrders => Some((Screen::PurchaseOrders, None)),
        Entry::Rfqs => Some((Screen::Rfqs, None)),
        Entry::LandedCosts => Some((Screen::LandedCosts, None)),
        Entry::Suppliers => Some((Screen::Suppliers, None)),
        Entry::Unavailable => None,
        Entry::Link(link) => Some((
            match link {
                Link::Rfq(_, _) => Screen::Rfq,
                Link::Bill(_, _) => Screen::Bill,
                Link::Transit(_, _) => Screen::Transit,
                Link::PurchaseOrder(_) => Screen::PurchaseOrder,
                Link::Transfer(_) => Screen::Transfer,
                Link::Count(_, _) => Screen::Count,
                Link::LandedCost(_) => Screen::LandedCost,
                Link::Warehouse(_) => Screen::Warehouse,
                Link::QualityHold(_) => Screen::QualityHold,
                Link::Lot(_) => Screen::Lot,
                Link::Movement(_) => Screen::InventoryMovement,
                Link::Product(_) => Screen::Product,
                Link::ReorderPolicy(_) => Screen::ReorderPolicy,
                Link::Supplier(_) => Screen::Supplier,
                Link::RequisitionProgress(_) => Screen::RequisitionProgress,
                Link::StockPosition(_, _, _) => Screen::StockPosition,
                Link::RoleChoice(_) => Screen::RoleChoice,
                Link::Launch(_) => Screen::Launch,
            },
            Some(link.clone()),
        )),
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
        if let Some(route) = synthesized_route(slug) {
            return Some(route);
        }
        crate::select::standalone_section_route(crate::select::Product::Supply)
    }
}

fn synthesized_route(slug: &str) -> Option<String> {
    if slug.is_empty() {
        return None;
    }
    if let Some(id) =
        crate::select::setting("ERPX_SUPPLY_RFQ_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/supply/{slug}/rfq/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_SUPPLY_BILL_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/supply/{slug}/bill/{id}"));
    }
    if let Some(id) =
        crate::select::setting("ERPX_SUPPLY_TRANSFER_ID").and_then(|value| clean_id(&value))
    {
        return Some(format!("/supply/{slug}/transfer/{id}"));
    }
    if let Some(id) = crate::select::setting("ERPX_SUPPLY_LANDED_COST_ID")
        .and_then(|value| clean_id(&value))
    {
        return Some(format!("/supply/{slug}/landed-cost/{id}"));
    }
    if let Some(id) = crate::select::setting("ERPX_SUPPLY_PURCHASE_ORDER_ID")
        .and_then(|value| clean_id(&value))
    {
        return Some(format!("/supply/{slug}/purchase-order/{id}"));
    }
    if let Some(id) = crate::select::setting("ERPX_SUPPLY_MOVEMENT_ID")
        .and_then(|value| clean_id(&value))
    {
        return Some(format!("/supply/{slug}/movement/{id}"));
    }
    if let Some(id) = crate::select::setting("ERPX_SUPPLY_SUPPLIER_ID")
        .and_then(|value| clean_id(&value))
    {
        return Some(format!("/supply/{slug}/supplier/{id}"));
    }
    if let Some(id) = crate::select::setting("ERPX_SUPPLY_REQUISITION_PROGRESS_ID")
        .and_then(|value| clean_id(&value))
    {
        return Some(format!("/supply/{slug}/requisition-progress/{id}"));
    }
    crate::select::setting("ERPX_SUPPLY_COUNT_ID")
        .and_then(|value| clean_id(&value))
        .map(|id| format!("/supply/{slug}/count/{id}"))
}

fn login_path(raw: Option<&str>) -> bool {
    raw.map(|raw| raw.split(['?', '#']).next().unwrap_or_default()) == Some("/login")
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn pct_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            match (hex_value(bytes[index + 1]), hex_value(bytes[index + 2])) {
                (Some(high), Some(low)) => {
                    out.push(high * 16 + low);
                    index += 3;
                }
                _ => {
                    out.push(bytes[index]);
                    index += 1;
                }
            }
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn decode_key(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                match (hex_value(bytes[index + 1]), hex_value(bytes[index + 2])) {
                    (Some(high), Some(low)) => {
                        out.push(high * 16 + low);
                        index += 3;
                    }
                    _ => {
                        out.push(bytes[index]);
                        index += 1;
                    }
                }
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn query_param(raw: &str, key: &str) -> Option<String> {
    let query = raw.split('#').next()?.split_once('?')?.1;
    let mut found: Option<String> = None;
    for pair in query.split('&') {
        let (name, value) = match pair.split_once('=') {
            Some((name, value)) => (name, value),
            None => (pair, ""),
        };
        if decode_key(name) == key {
            if found.is_some() {
                return None;
            }
            found = Some(pct_decode(value));
        }
    }
    found
}

fn login_next(raw: Option<&str>) -> Option<String> {
    let raw = raw?;
    if !login_path(Some(raw)) {
        return Some(raw.to_owned());
    }
    query_param(raw, "next").filter(|value| !value.is_empty())
}

fn login_expired(raw: Option<&str>) -> Option<bool> {
    let raw = raw?;
    if !login_path(Some(raw)) {
        return None;
    }
    (query_param(raw, "reason").as_deref() == Some("sign_in")).then_some(true)
}

fn pct_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn has_credential_param(value: &str) -> bool {
    let query = match value
        .split('#')
        .next()
        .unwrap_or_default()
        .split_once('?')
    {
        Some((_, query)) => query,
        None => return false,
    };
    query.split('&').any(|pair| {
        let name = decode_key(pair.split('=').next().unwrap_or(pair));
        let name = name.trim();
        ["code", "state", "token", "session_token", "error", "_rsc"]
            .iter()
            .any(|key| name.eq_ignore_ascii_case(key))
    })
}

fn account_login_href(next: Option<String>) -> String {
    let origin = crate::select::ACCOUNT_ORIGIN;
    match next.filter(|value| {
        if !erpx_ui::valid_return_path(value) || has_credential_param(value) {
            return false;
        }
        let decoded = pct_decode(
            value
                .split('#')
                .next()
                .unwrap_or_default()
                .split('?')
                .next()
                .unwrap_or_default(),
        );
        decoded != "/login"
            && !matches!(
                decoded.split('/').nth(1),
                Some("sso" | "api" | "login" | "product-entry")
            )
    }) {
        Some(next) => format!("{origin}/login?next={}", pct_encode(&next)),
        None => format!("{origin}/login"),
    }
}

fn sign_in_required(raw: Option<&str>) -> Element {
    let front =
        crate::select::account_origin().and_then(|origin| erpx_ui::live_front_access(&origin));
    let next = login_next(raw);
    let expired = login_expired(raw);
    match front {
        Some(port) => rsx! {
            div { class: "sup-root",
                erpx_ui::Login {
                    port: port,
                    next: next,
                    forgot_href: None,
                    verify_href: None,
                    session_expired: expired,
                }
            }
        },
        None => {
            let href = account_login_href(next);
            rsx! {
                div { class: "sup-root",
                    section { class: "sup-card", aria_label: "Supply sign in required",
                        h2 { class: "sup-h2", "Sign in required" }
                        p { class: "sup-muted", "Sign in and choose a company workspace to open Supply." }
                        a { class: "sup-btn", href: "{href}", "Sign in to Account" }
                    }
                }
            }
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
fn InventoryQualityHomeView(port: Port, slug: String) -> Element {
    InventoryQualityHome(port.0, slug)
}

#[component]
fn PurchasingHomeView(port: Port, slug: String) -> Element {
    PurchasingHome(port.0, slug)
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
fn RfqView(port: Port, slug: String, id: String, record_section: String) -> Element {
    RfqRecordSection(port.0, slug, id, record_section)
}

#[component]
fn BillsView(port: Port, slug: String) -> Element {
    BillList(port.0, slug)
}

#[component]
fn BillView(port: Port, slug: String, id: String, record_section: String) -> Element {
    BillRecordSection(port.0, slug, id, record_section)
}

#[component]
fn BillCaptureView(port: Port, on_captured: Callback<String>) -> Element {
    BillCaptureJourney(port.0, on_captured)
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
fn CountView(port: Port, slug: String, id: String, record_section: String) -> Element {
    StockCountRecordSection(port.0, slug, id, record_section)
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
fn TransitView(port: Port, slug: String, id: String, record_section: String) -> Element {
    TransitRecordSection(port.0, slug, id, record_section)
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
fn RequisitionProgressView(port: Port, slug: String, id: String) -> Element {
    RequisitionProgressJourney(port.0, slug, id)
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
    record_section: String,
) -> Element {
    StockPositionRecordSection(port.0, slug, warehouse_id, product_id, record_section)
}

#[component]
fn RfqActJourneyView(port: Port, detail: RfqDetail, on_done: Callback<String>) -> Element {
    RfqActJourney(port.0, detail, on_done)
}

#[component]
fn BillDecisionJourneyView(port: Port, detail: BillDetail, on_done: Callback<String>) -> Element {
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
fn TransitDispatchJourneyView(port: Port, detail: TransitDetail, on_done: Callback<String>) -> Element {
    TransitDispatchJourney(port.0, detail, on_done)
}

#[component]
fn TransitCancelJourneyView(port: Port, detail: TransitDetail, on_done: Callback<String>) -> Element {
    TransitCancelJourney(port.0, detail, on_done)
}

#[component]
fn TransitReceiveJourneyView(port: Port, detail: TransitDetail, on_done: Callback<String>) -> Element {
    TransitReceiveJourney(port.0, detail, on_done)
}

#[component]
fn TransitLossJourneyView(
    port: Port,
    detail: TransitDetail,
    event: TransitEvent,
    on_done: Callback<String>,
) -> Element {
    TransitLossDecideJourney(port.0, detail, event, on_done)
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
fn TransitDispatchView(port: Port, id: String, on_done: Callback<String>) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_transit_detail(&want).await }
    });
    let got = record.read();
    let done_id = id.clone();
    let on_done = on_done;
    let acted = Callback::new(move |_: String| on_done.call(done_id.clone()));
    rsx! {
        div { class: "sup-root",
            section { class: "sup-card", aria_label: "Transit dispatch",
                match (*got).as_ref() {
                    None => rsx! { p { class: "sup-muted", "Loading…" } },
                    Some(Err(error)) => rsx! {
                        p { class: "sup-error", role: "alert", "{error_line(error)}" }
                    },
                    Some(Ok(Some(detail))) => rsx! {
                        TransitDispatchJourneyView { port: port.clone(), detail: detail.clone(), on_done: acted }
                    },
                    Some(Ok(None)) => rsx! { p { class: "sup-muted", "Transport record not found" } },
                }
            }
        }
    }
}

#[component]
fn TransitCancelView(port: Port, id: String, on_done: Callback<String>) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_transit_detail(&want).await }
    });
    let got = record.read();
    let done_id = id.clone();
    let on_done = on_done;
    let acted = Callback::new(move |_: String| on_done.call(done_id.clone()));
    rsx! {
        div { class: "sup-root",
            section { class: "sup-card", aria_label: "Transit cancel",
                match (*got).as_ref() {
                    None => rsx! { p { class: "sup-muted", "Loading…" } },
                    Some(Err(error)) => rsx! {
                        p { class: "sup-error", role: "alert", "{error_line(error)}" }
                    },
                    Some(Ok(Some(detail))) => rsx! {
                        TransitCancelJourneyView { port: port.clone(), detail: detail.clone(), on_done: acted }
                    },
                    Some(Ok(None)) => rsx! { p { class: "sup-muted", "Transport record not found" } },
                }
            }
        }
    }
}

#[component]
fn TransitReceiveView(port: Port, id: String, on_done: Callback<String>) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_transit_detail(&want).await }
    });
    let got = record.read();
    let done_id = id.clone();
    let on_done = on_done;
    let acted = Callback::new(move |_: String| on_done.call(done_id.clone()));
    rsx! {
        div { class: "sup-root",
            section { class: "sup-card", aria_label: "Transit receive",
                match (*got).as_ref() {
                    None => rsx! { p { class: "sup-muted", "Loading…" } },
                    Some(Err(error)) => rsx! {
                        p { class: "sup-error", role: "alert", "{error_line(error)}" }
                    },
                    Some(Ok(Some(detail))) => rsx! {
                        TransitReceiveJourneyView { port: port.clone(), detail: detail.clone(), on_done: acted }
                    },
                    Some(Ok(None)) => rsx! { p { class: "sup-muted", "Transport record not found" } },
                }
            }
        }
    }
}

#[component]
fn TransitLossView(port: Port, id: String, on_done: Callback<String>) -> Element {
    let first = port.0.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_transit_detail(&want).await }
    });
    let got = record.read();
    let loss_event = match (*got).as_ref() {
        Some(Ok(Some(detail))) => transit_pending_losses(detail).into_iter().next(),
        _ => None,
    };
    let done_id = id.clone();
    let on_done = on_done;
    let acted = Callback::new(move |_: String| on_done.call(done_id.clone()));
    rsx! {
        div { class: "sup-root",
            section { class: "sup-card", aria_label: "Transit loss decision",
                match (*got).as_ref() {
                    None => rsx! { p { class: "sup-muted", "Loading…" } },
                    Some(Err(error)) => rsx! {
                        p { class: "sup-error", role: "alert", "{error_line(error)}" }
                    },
                    Some(Ok(Some(detail))) => rsx! {
                        if let Some(event) = &loss_event {
                            TransitLossJourneyView { port: port.clone(), detail: detail.clone(), event: event.clone(), on_done: acted }
                        } else {
                            p { class: "sup-muted", "No pending loss to decide for this transport." }
                        }
                    },
                    Some(Ok(None)) => rsx! { p { class: "sup-muted", "Transport record not found" } },
                }
            }
        }
    }
}

fn role_row_key(company: &str, option: &RoleOption) -> String {
    format!(
        "{company}\u{1f}{}\u{1f}{}\u{1f}{}",
        option.id, option.version, option.href
    )
}

fn role_choice_key(port_key: &str, role: &RoleEntry) -> String {
    format!(
        "{}-{port_key}\u{1f}{}\u{1f}{}\u{1f}{}",
        Screen::RoleChoice.key(),
        role.company,
        role.next,
        role.changed
    )
}

fn launch_selection_valid(list: &crate::role_choice::RoleList, company: &str) -> bool {
    if roles_revoked(list, company) {
        return false;
    }
    let Some(selected) = list.selected.as_deref() else {
        return false;
    };
    visible_options(list, company)
        .iter()
        .any(|option| option.id == selected && option.version == list.selected_version)
}

fn launch_key(port_key: &str, role: &RoleEntry) -> String {
    format!(
        "{}-{port_key}\u{1f}{}\u{1f}{}\u{1f}{}",
        Screen::Launch.key(),
        role.company,
        role.next,
        role.changed
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AccessGate {
    Live,
    Checking,
    Revoked,
    Unselected,
    Unavailable,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AccessTag {
    epoch: u64,
    company: String,
    stamp: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AccessResult {
    tag: AccessTag,
    result: Result<RoleList, RoleError>,
}

fn gated_screen(screen: Screen) -> bool {
    !matches!(screen, Screen::RoleChoice | Screen::Launch)
}

fn access_gate(
    got: &Option<Option<AccessResult>>,
    current: &AccessTag,
    gated: bool,
) -> AccessGate {
    if !gated {
        return AccessGate::Live;
    }
    let tagged = match got {
        None | Some(None) => return AccessGate::Checking,
        Some(Some(tagged)) => tagged,
    };
    if tagged.tag != *current {
        return AccessGate::Checking;
    }
    let company = tagged.tag.company.as_str();
    match &tagged.result {
        Ok(list) => {
            if selected_still_valid(list, company) {
                AccessGate::Live
            } else if first_use_unselected(list, company) {
                AccessGate::Unselected
            } else {
                AccessGate::Revoked
            }
        }
        Err(RoleError::Unauthenticated(_)) => AccessGate::Revoked,
        Err(_) => AccessGate::Unavailable,
    }
}

fn access_clears(
    got: &Option<Option<AccessResult>>,
    current: &AccessTag,
    gated: bool,
) -> bool {
    access_gate(got, current, gated) == AccessGate::Revoked
}

#[component]
fn RoleChoiceView(port: RoleWrap, company: String, next: String, changed: bool) -> Element {
    let first = port.0.clone();
    let confirm_port = port.0.clone();
    let confirm_company = company.clone();
    let confirm_next = next.clone();
    let mut epoch = use_signal(|| 0u64);
    let mut pick = use_signal(|| None::<RoleOption>);
    let mut failure = use_signal(String::new);
    let mut done = use_signal(|| None::<String>);
    let list = use_resource(move || {
        let p = first.clone();
        let _seen = epoch.read();
        async move { p.list() }
    });
    let got = list.read().clone();
    let company_key = company.clone();
    use_effect(move || {
        if let Some(Ok(list)) = &*list.read() {
            let held_pick = pick.read().clone();
            if held_pick.is_some() && !pick_still_valid(list, &company_key, held_pick.as_ref()) {
                pick.set(None);
            }
        }
    });
    let shown_options = match &got {
        Some(Ok(list)) => visible_options(list, &company),
        _ => Vec::new(),
    };
    let revoked = match &got {
        Some(Ok(list)) => roles_revoked(list, &company),
        _ => false,
    };
    let selected = pick.read().clone();
    let pick_valid = match &got {
        Some(Ok(list)) => pick_still_valid(list, &company, selected.as_ref()),
        _ => false,
    };
    rsx! {
        div { class: "sup-root",
            section { class: "sup-card", aria_label: "Choose a work role",
                h2 { class: "sup-h2", "Choose a work role" }
                p { class: "sup-muted", "Choose the role to use in this workspace." }
                if changed || revoked {
                    p { class: "sup-muted", role: "alert", "{CHANGED}" }
                }
                if !failure.read().is_empty() {
                    p { class: "sup-muted", role: "alert", "{failure.read().clone()}" }
                }
                match got {
                    None => rsx! { p { class: "sup-muted", "Loading…" } },
                    Some(Err(error)) => rsx! {
                        p { class: "sup-muted", role: "alert", "{error}" }
                        button {
                            class: "sup-btn sup-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                let next_epoch = epoch.read().wrapping_add(1);
                                epoch.set(next_epoch);
                            },
                            "Check again"
                        }
                    },
                    Some(Ok(_)) if shown_options.is_empty() => rsx! {
                        p { class: "sup-muted", role: "alert", "{NO_ROLE}" }
                    },
                    Some(Ok(_)) => rsx! {
                        for option in shown_options.clone() {
                            div { key: "{role_row_key(&company, &option)}", class: "sup-form",
                                strong { "{option.label}" }
                                button {
                                    class: "sup-btn sup-btn-ghost",
                                    type: "button",
                                    aria_label: "Choose {option.label}",
                                    onclick: move |_| {
                                        pick.set(Some(option.clone()));
                                        failure.set(String::new());
                                        done.set(None);
                                    },
                                    "Choose"
                                }
                            }
                        }
                    },
                }
                if let Some(option) = &selected {
                    strong { "{option.label}" }
                    if let Some(path) = done.read().clone() {
                        a { class: "sup-btn", href: "{path}", "Open workspace" }
                    } else {
                        button {
                            class: "sup-btn",
                            type: "button",
                            onclick: move |_| {
                                let picked = match pick.read().clone() {
                                    Some(picked) => picked,
                                    None => return,
                                };
                                if !pick_valid {
                                    failure.set(CHANGED.to_owned());
                                    let next_epoch = epoch.read().wrapping_add(1);
                                    epoch.set(next_epoch);
                                    pick.set(None);
                                    return;
                                }
                                failure.set(String::new());
                                match select_and_store_validated(&*confirm_port, &confirm_company, &picked) {
                                    Ok(selected) => {
                                        let path = landing_path(&confirm_company, &confirm_next, &selected.href);
                                        go(&path);
                                        done.set(Some(path));
                                    }
                                    Err(RoleError::Conflict(_)) => {
                                        failure.set(CHANGED.to_owned());
                                        let next_epoch = epoch.read().wrapping_add(1);
                                        epoch.set(next_epoch);
                                        pick.set(None);
                                    }
                                    Err(_) => failure.set(FAIL.to_owned()),
                                }
                            },
                            "Use this role"
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn LaunchView(port: RoleWrap, company: String, next: String, changed: bool) -> Element {
    let first = port.0.clone();
    let mut epoch = use_signal(|| 0u64);
    let list = use_resource(move || {
        let p = first.clone();
        let _seen = epoch.read();
        async move { p.list() }
    });
    let got = list.read().clone();
    let ready = matches!(&got, Some(Ok(list)) if launch_selection_valid(list, &company));
    let revoked = matches!(&got, Some(Ok(list)) if roles_revoked(list, &company));
    let company_effect = company.clone();
    let next_effect = next.clone();
    use_effect(move || {
        if let Some(Ok(list)) = &*list.read() {
            if launch_selection_valid(list, &company_effect) {
                go(&next_effect);
            }
        }
    });
    rsx! {
        div { class: "sup-root",
            section { class: "sup-card", aria_label: "Open Supply workspace",
                h2 { class: "sup-h2", "Open workspace" }
                match got {
                    None => rsx! { p { class: "sup-muted", "Loading…" } },
                    Some(Err(error)) => rsx! {
                        p { class: "sup-error", role: "alert", "{error}" }
                        button {
                            class: "sup-btn sup-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                let next_epoch = epoch.read().wrapping_add(1);
                                epoch.set(next_epoch);
                            },
                            "Check again"
                        }
                    },
                    Some(Ok(_)) if ready => rsx! {
                        p { class: "sup-muted", "Opening your workspace…" }
                        a { class: "sup-btn", href: "{next}", "Open workspace" }
                    },
                    Some(Ok(_)) => rsx! {
                        RoleChoiceView { port: port.clone(), company: company.clone(), next: next.clone(), changed: changed || revoked }
                    },
                }
            }
        }
    }
}

fn first_use_next(slug: &str, raw: &str) -> Option<String> {
    let role = role_query(&format!(
        "?companyId=co&next={}",
        erpx_client::wire::escape(raw)
    ))?;
    let next_slug = stripped_once(&role.next).split('/').nth(2).and_then(pct);
    (next_slug.as_deref() == Some(slug)).then_some(role.next)
}

fn first_use_home(slug: &str, raw: &str) -> bool {
    let path = raw.split(['?', '#']).next().unwrap_or_default();
    let path = stripped_once(path);
    let parts: Vec<&str> = path.split('/').collect();
    if parts.get(1) != Some(&"holdings")
        || parts.get(2).and_then(|seg| pct(seg)).as_deref() != Some(slug)
    {
        return false;
    }
    matches!(
        parts.as_slice(),
        ["", "holdings", _]
            | ["", "holdings", _, ""]
            | ["", "holdings", _, "home"]
            | ["", "holdings", _, "home", ""]
            | ["", "holdings", _, "product-entry"]
    )
}

fn first_use_supported(slug: &str, raw: &str) -> bool {
    match entry_for(slug, Some(raw.to_owned())) {
        Entry::Nav => first_use_home(slug, raw),
        Entry::Unavailable => false,
        Entry::Link(Link::RoleChoice(_)) | Entry::Link(Link::Launch(_)) => false,
        _ => true,
    }
}

fn first_use_target(
    slug: &str,
    raw: Option<&str>,
    hint: Option<String>,
) -> Option<(String, Option<String>, bool)> {
    if slug.is_empty() {
        return None;
    }
    let raw = raw?;
    match entry_for(slug, Some(raw.to_owned())) {
        Entry::Link(Link::RoleChoice(role)) => first_use_supported(slug, &role.next)
            .then_some((role.next.clone(), Some(role.company), true)),
        Entry::Link(Link::Launch(role)) => first_use_supported(slug, &role.next)
            .then_some((role.next.clone(), Some(role.company), true)),
        Entry::Unavailable => None,
        _ => first_use_supported(slug, raw)
            .then(|| first_use_next(slug, raw))
            .flatten()
            .map(|next| (next, hint, false)),
    }
}

#[component]
fn FirstUseRoleChoice(
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    raw: String,
    next: String,
    hint: Option<String>,
    explicit: bool,
) -> Element {
    let fetch_base = base.clone();
    let fetch_slug = slug.clone();
    let fetch_headers = headers.clone();
    let fetch_hint = hint.clone();
    let companies = use_resource(move || {
        let base = fetch_base.clone();
        let slug = fetch_slug.clone();
        let headers = fetch_headers.clone();
        let hint = fetch_hint.clone();
        async move {
            let transport = erpx_ui::live_transport();
            first_use_company_remote(&transport, &base, &slug, &headers, hint.as_deref(), explicit)
        }
    });
    let got = companies.read().clone();
    match &got {
        None => rsx! {
            div { class: "sup-root",
                section { class: "sup-card", aria_label: "Choose a work role",
                    p { class: "sup-muted", "Loading\u{2026}" }
                }
            }
        },
        Some(Err(FirstUseFail::Auth)) => sign_in_required(Some(&raw)),
        Some(Err(FirstUseFail::Other)) => rsx! {
            div { class: "sup-root",
                section { class: "sup-card", aria_label: "Supply work role unavailable",
                    h2 { class: "sup-h2", "Work role unavailable" }
                    p { class: "sup-muted", role: "alert", "{FAIL}" }
                }
            }
        },
        Some(Ok(None)) => rsx! {
            div { class: "sup-root",
                section { class: "sup-card", aria_label: "Supply work role unavailable",
                    h2 { class: "sup-h2", "Work role unavailable" }
                    p { class: "sup-muted", role: "alert", "{NO_ROLE}" }
                }
            }
        },
        Some(Ok(Some(company))) => {
            let role_port: Arc<dyn RolePort> = Arc::new(HttpRolePort::new(
                base.clone(),
                slug.clone(),
                headers.clone(),
                company.clone(),
                erpx_ui::live_transport(),
            ));
            rsx! {
                div { key: "{Screen::RoleChoice.key()}",
                    RoleChoiceView { port: RoleWrap(role_port), company: company.clone(), next: next.clone(), changed: false }
                }
            }
        }
    }
}

fn first_use_or_sign_in(
    stand: &crate::select::Stand,
    raw: Option<String>,
    hint: Option<String>,
) -> Element {
    match first_use_target(&stand.slug, raw.as_deref(), hint) {
        Some((next, company_hint, explicit)) => rsx! {
            FirstUseRoleChoice {
                base: stand.base.clone(),
                slug: stand.slug.clone(),
                headers: stand.headers.clone(),
                raw: raw.unwrap_or_default(),
                next,
                hint: company_hint,
                explicit,
            }
        },
        None => sign_in_required(raw.as_deref()),
    }
}

#[component]
pub fn SupplyStandalone() -> Element {
    let route_tick = crate::select::use_route_tick();
    let stand = crate::select::stand("SUPPLY");
    let selector = crate::select::company_selector();
    let fallback = crate::select::context("SUPPLY");
    let raw = raw_route(&stand.slug);
    if login_path(raw.as_deref()) {
        return sign_in_required(raw.as_deref());
    }
    let (held_context, held_user, denied) = crate::select::use_bound_context(&stand);
    let fallback_company = fallback.clone().map(|held| held.company().to_owned());
    let effective = crate::select::resolve_context(held_context, fallback, denied)
        .ok()
        .flatten();
    let Gate::Open(context) = gate(effective) else {
        let hint = selector.clone().or(fallback_company);
        return first_use_or_sign_in(&stand, raw.clone(), hint);
    };
    let key = port_key(
        &stand.base,
        &stand.slug,
        &stand.headers,
        &context,
        held_user.as_deref(),
    );
    let mut port_memo = use_signal({
        let key = key.clone();
        move || (key, None::<Arc<dyn SupplyPort>>)
    });
    let current = port_memo.read().clone();
    if current.0 != key || current.1.is_none() {
        let Some(built) = standalone_supply_port(&stand, selector, Some(context.clone())) else {
            return first_use_or_sign_in(
                &stand,
                raw.clone(),
                Some(context.company().to_owned()),
            );
        };
        port_memo.set((key.clone(), Some(built)));
    }
    let port_arc = match port_memo.read().clone().1 {
        Some(port) => port,
        None => {
            return sign_in_required(raw.as_deref());
        }
    };
    let mut role_port_memo = use_signal({
        let key = key.clone();
        move || (key, None::<Arc<dyn RolePort>>)
    });
    let role_current = role_port_memo.read().clone();
    if role_current.0 != key || role_current.1.is_none() {
        let built: Arc<dyn RolePort> = Arc::new(HttpRolePort::new(
            stand.base.clone(),
            stand.slug.clone(),
            stand.headers.clone(),
            context.company().to_owned(),
            erpx_ui::live_transport(),
        ));
        role_port_memo.set((key.clone(), Some(built)));
    }
    let role_port = match role_port_memo.read().clone().1 {
        Some(port) => port,
        None => {
            return sign_in_required(raw.as_deref());
        }
    };
    let entry = entry_for(&stand.slug, raw_route(&stand.slug));
    let slug = stand.slug;
    let linked_screen = match &entry {
        Entry::Link(Link::Rfq(_, _)) => Screen::Rfq,
        Entry::Link(Link::Bill(_, _)) => Screen::Bill,
        Entry::Link(Link::Transit(_, _)) => Screen::Transit,
        Entry::Link(Link::PurchaseOrder(_)) => Screen::PurchaseOrder,
        Entry::Link(Link::Transfer(_)) => Screen::Transfer,
        Entry::Link(Link::Count(_, _)) => Screen::Count,
        Entry::Link(Link::LandedCost(_)) => Screen::LandedCost,
        Entry::Link(Link::Warehouse(_)) => Screen::Warehouse,
        Entry::Link(Link::QualityHold(_)) => Screen::QualityHold,
        Entry::Link(Link::Lot(_)) => Screen::Lot,
        Entry::Link(Link::Movement(_)) => Screen::InventoryMovement,
        Entry::Link(Link::Product(_)) => Screen::Product,
        Entry::Link(Link::ReorderPolicy(_)) => Screen::ReorderPolicy,
        Entry::Link(Link::Supplier(_)) => Screen::Supplier,
        Entry::Link(Link::RequisitionProgress(_)) => Screen::RequisitionProgress,
        Entry::Link(Link::StockPosition(_, _, _)) => Screen::StockPosition,
        Entry::Link(Link::RoleChoice(_)) => Screen::RoleChoice,
        Entry::Link(Link::Launch(_)) => Screen::Launch,
        Entry::InventoryQualityHome => Screen::InventoryQualityHome,
        Entry::PurchasingHome => Screen::PurchasingHome,
        Entry::Stock => Screen::Stock,
        Entry::Bills => Screen::Bills,
        Entry::Quality => Screen::Quality,
        Entry::PostingSetup => Screen::PostingSetup,
        Entry::PurchaseOrders => Screen::PurchaseOrders,
        Entry::Rfqs => Screen::Rfqs,
        Entry::LandedCosts => Screen::LandedCosts,
        Entry::Suppliers => Screen::Suppliers,
        Entry::Nav | Entry::Unavailable => Screen::Home,
    };
    let linked_rfq = match &entry {
        Entry::Link(Link::Rfq(id, _)) => Some(id.clone()),
        _ => None,
    };
    let linked_rfq_section = match &entry {
        Entry::Link(Link::Rfq(_, section)) => Some(section.clone()),
        _ => None,
    };
    let linked_bill = match &entry {
        Entry::Link(Link::Bill(id, _)) => Some(id.clone()),
        _ => None,
    };
    let linked_bill_section = match &entry {
        Entry::Link(Link::Bill(_, section)) => Some(section.clone()),
        _ => None,
    };
    let linked_transit = match &entry {
        Entry::Link(Link::Transit(id, _)) => Some(id.clone()),
        _ => None,
    };
    let linked_transit_section = match &entry {
        Entry::Link(Link::Transit(_, section)) => Some(section.clone()),
        _ => None,
    };
    let linked_purchase_order = match &entry {
        Entry::Link(Link::PurchaseOrder(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_transfer = match &entry {
        Entry::Link(Link::Transfer(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_count = match &entry {
        Entry::Link(Link::Count(id, _)) => Some(id.clone()),
        _ => None,
    };
    let linked_count_section = match &entry {
        Entry::Link(Link::Count(_, section)) => Some(section.clone()),
        _ => None,
    };
    let linked_landed_cost = match &entry {
        Entry::Link(Link::LandedCost(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_warehouse = match &entry {
        Entry::Link(Link::Warehouse(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_quality_hold = match &entry {
        Entry::Link(Link::QualityHold(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_lot = match &entry {
        Entry::Link(Link::Lot(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_movement = match &entry {
        Entry::Link(Link::Movement(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_product = match &entry {
        Entry::Link(Link::Product(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_reorder_policy = match &entry {
        Entry::Link(Link::ReorderPolicy(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_supplier = match &entry {
        Entry::Link(Link::Supplier(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_requisition_progress = match &entry {
        Entry::Link(Link::RequisitionProgress(id)) => Some(id.clone()),
        _ => None,
    };
    let linked_sp = match &entry {
        Entry::Link(Link::StockPosition(warehouse, product, section)) => {
            Some((warehouse.clone(), product.clone(), section.clone()))
        }
        _ => None,
    };
    let linked_sp_wh = linked_sp.as_ref().map(|(warehouse, _, _)| warehouse.clone());
    let linked_sp_prod = linked_sp.as_ref().map(|(_, product, _)| product.clone());
    let linked_sp_section = linked_sp.as_ref().map(|(_, _, section)| section.clone());
    let role_now = match &entry {
        Entry::Link(Link::RoleChoice(role)) => Some(role.clone()),
        _ => None,
    };
    let launch_now = match &entry {
        Entry::Link(Link::Launch(role)) => Some(role.clone()),
        _ => None,
    };
    let mut screen = use_signal(|| linked_screen);
    let mut rfq_text = use_signal(|| linked_rfq.clone().unwrap_or_default());
    let mut rfq_id = use_signal(|| linked_rfq.clone());
    let mut rfq_record_section = use_signal(|| {
        linked_rfq_section
            .clone()
            .unwrap_or_else(|| "overview".to_owned())
    });
    let rfq_act_text = use_signal(String::new);
    let rfq_act_id = use_signal(|| None::<String>);
    let mut bill_text = use_signal(|| linked_bill.clone().unwrap_or_default());
    let mut bill_id = use_signal(|| linked_bill.clone());
    let mut bill_record_section = use_signal(|| {
        linked_bill_section
            .clone()
            .unwrap_or_else(|| "overview".to_owned())
    });
    let bill_decision_text = use_signal(String::new);
    let bill_decision_id = use_signal(|| None::<String>);
    let mut transfer_text = use_signal(|| linked_transfer.clone().unwrap_or_default());
    let mut transfer_id = use_signal(|| linked_transfer.clone());
    let transfer_transition_text = use_signal(String::new);
    let transfer_transition_id = use_signal(|| None::<String>);
    let mut count_text = use_signal(|| linked_count.clone().unwrap_or_default());
    let mut count_id = use_signal(|| linked_count.clone());
    let mut count_record_section = use_signal(|| {
        linked_count_section
            .clone()
            .unwrap_or_else(|| "overview".to_owned())
    });
    let count_revise_text = use_signal(String::new);
    let count_revise_id = use_signal(|| None::<String>);
    let count_transition_text = use_signal(String::new);
    let count_transition_id = use_signal(|| None::<String>);
    let mut transit_text = use_signal(|| linked_transit.clone().unwrap_or_default());
    let mut transit_id = use_signal(|| linked_transit.clone());
    let mut transit_record_section = use_signal(|| {
        linked_transit_section
            .clone()
            .unwrap_or_else(|| "overview".to_owned())
    });
    let mut transit_dispatch_text = use_signal(String::new);
    let mut transit_dispatch_id = use_signal(|| None::<String>);
    let mut transit_cancel_text = use_signal(String::new);
    let mut transit_cancel_id = use_signal(|| None::<String>);
    let mut transit_receive_text = use_signal(String::new);
    let mut transit_receive_id = use_signal(|| None::<String>);
    let mut transit_loss_text = use_signal(String::new);
    let mut transit_loss_id = use_signal(|| None::<String>);
    let mut lot_text = use_signal(|| linked_lot.clone().unwrap_or_default());
    let mut lot_id = use_signal(|| linked_lot.clone());
    let mut landed_cost_text = use_signal(|| linked_landed_cost.clone().unwrap_or_default());
    let mut landed_cost_id = use_signal(|| linked_landed_cost.clone());
    let mut movement_text = use_signal(|| linked_movement.clone().unwrap_or_default());
    let mut movement_id = use_signal(|| linked_movement.clone());
    let mut product_text = use_signal(|| linked_product.clone().unwrap_or_default());
    let mut product_id = use_signal(|| linked_product.clone());
    let mut purchase_order_text = use_signal(|| linked_purchase_order.clone().unwrap_or_default());
    let mut purchase_order_id = use_signal(|| linked_purchase_order.clone());
    let mut quality_hold_text = use_signal(|| linked_quality_hold.clone().unwrap_or_default());
    let mut quality_hold_id = use_signal(|| linked_quality_hold.clone());
    let mut reorder_policy_text =
        use_signal(|| linked_reorder_policy.clone().unwrap_or_default());
    let mut reorder_policy_id = use_signal(|| linked_reorder_policy.clone());
    let mut supplier_text = use_signal(|| linked_supplier.clone().unwrap_or_default());
    let mut supplier_id = use_signal(|| linked_supplier.clone());
    let mut requisition_progress_text =
        use_signal(|| linked_requisition_progress.clone().unwrap_or_default());
    let mut requisition_progress_id = use_signal(|| linked_requisition_progress.clone());
    let mut warehouse_text = use_signal(|| linked_warehouse.clone().unwrap_or_default());
    let mut warehouse_id = use_signal(|| linked_warehouse.clone());
    let mut stock_position_warehouse_text =
        use_signal(|| linked_sp_wh.clone().unwrap_or_default());
    let mut stock_position_warehouse_id = use_signal(|| linked_sp_wh.clone());
    let mut stock_position_product_text =
        use_signal(|| linked_sp_prod.clone().unwrap_or_default());
    let mut stock_position_product_id = use_signal(|| linked_sp_prod.clone());
    let mut stock_position_record_section = use_signal(|| {
        linked_sp_section
            .clone()
            .unwrap_or_else(|| "overview".to_owned())
    });
    let mut seen_entry = use_signal(|| entry.clone());
    let mut seen_slug = use_signal(|| slug.clone());
    if slug_switched(seen_slug.read().as_str(), &slug) {
        seen_slug.set(slug.clone());
        seen_entry.set(entry.clone());
        screen.set(linked_screen);
        rfq_text.set(linked_rfq.clone().unwrap_or_default());
        rfq_id.set(linked_rfq.clone());
        rfq_record_section.set(
            linked_rfq_section
                .clone()
                .unwrap_or_else(|| "overview".to_owned()),
        );
        bill_text.set(linked_bill.clone().unwrap_or_default());
        bill_id.set(linked_bill.clone());
        bill_record_section.set(
            linked_bill_section
                .clone()
                .unwrap_or_else(|| "overview".to_owned()),
        );
        transfer_text.set(linked_transfer.clone().unwrap_or_default());
        transfer_id.set(linked_transfer.clone());
        count_text.set(linked_count.clone().unwrap_or_default());
        count_id.set(linked_count.clone());
        count_record_section.set(
            linked_count_section
                .clone()
                .unwrap_or_else(|| "overview".to_owned()),
        );
        landed_cost_text.set(linked_landed_cost.clone().unwrap_or_default());
        landed_cost_id.set(linked_landed_cost.clone());
        let mut rfq_act_text = rfq_act_text;
        rfq_act_text.set(String::new());
        let mut rfq_act_id = rfq_act_id;
        rfq_act_id.set(None);
        let mut bill_decision_text = bill_decision_text;
        bill_decision_text.set(String::new());
        let mut bill_decision_id = bill_decision_id;
        bill_decision_id.set(None);
        let mut transfer_transition_text = transfer_transition_text;
        transfer_transition_text.set(String::new());
        let mut transfer_transition_id = transfer_transition_id;
        transfer_transition_id.set(None);
        let mut count_revise_text = count_revise_text;
        count_revise_text.set(String::new());
        let mut count_revise_id = count_revise_id;
        count_revise_id.set(None);
        let mut count_transition_text = count_transition_text;
        count_transition_text.set(String::new());
        let mut count_transition_id = count_transition_id;
        count_transition_id.set(None);
        transit_text.set(linked_transit.clone().unwrap_or_default());
        transit_id.set(linked_transit.clone());
        transit_record_section.set(
            linked_transit_section
                .clone()
                .unwrap_or_else(|| "overview".to_owned()),
        );
        transit_dispatch_text.set(String::new());
        transit_dispatch_id.set(None);
        transit_cancel_text.set(String::new());
        transit_cancel_id.set(None);
        transit_receive_text.set(String::new());
        transit_receive_id.set(None);
        transit_loss_text.set(String::new());
        transit_loss_id.set(None);
        let mut lot_text = lot_text;
        lot_text.set(linked_lot.clone().unwrap_or_default());
        let mut lot_id = lot_id;
        lot_id.set(linked_lot.clone());
        let mut movement_text = movement_text;
        movement_text.set(linked_movement.clone().unwrap_or_default());
        let mut movement_id = movement_id;
        movement_id.set(linked_movement.clone());
        let mut product_text = product_text;
        product_text.set(linked_product.clone().unwrap_or_default());
        let mut product_id = product_id;
        product_id.set(linked_product.clone());
        let mut purchase_order_text = purchase_order_text;
        purchase_order_text.set(linked_purchase_order.clone().unwrap_or_default());
        let mut purchase_order_id = purchase_order_id;
        purchase_order_id.set(linked_purchase_order.clone());
        let mut quality_hold_text = quality_hold_text;
        quality_hold_text.set(linked_quality_hold.clone().unwrap_or_default());
        let mut quality_hold_id = quality_hold_id;
        quality_hold_id.set(linked_quality_hold.clone());
        let mut reorder_policy_text = reorder_policy_text;
        reorder_policy_text.set(linked_reorder_policy.clone().unwrap_or_default());
        let mut reorder_policy_id = reorder_policy_id;
        reorder_policy_id.set(linked_reorder_policy.clone());
        let mut supplier_text = supplier_text;
        supplier_text.set(linked_supplier.clone().unwrap_or_default());
        let mut supplier_id = supplier_id;
        supplier_id.set(linked_supplier.clone());
        warehouse_text.set(linked_warehouse.clone().unwrap_or_default());
        warehouse_id.set(linked_warehouse.clone());
        requisition_progress_text.set(linked_requisition_progress.clone().unwrap_or_default());
        requisition_progress_id.set(linked_requisition_progress.clone());
        let mut stock_position_warehouse_text = stock_position_warehouse_text;
        stock_position_warehouse_text.set(linked_sp_wh.clone().unwrap_or_default());
        let mut stock_position_warehouse_id = stock_position_warehouse_id;
        stock_position_warehouse_id.set(linked_sp_wh.clone());
        let mut stock_position_product_text = stock_position_product_text;
        stock_position_product_text.set(linked_sp_prod.clone().unwrap_or_default());
        let mut stock_position_product_id = stock_position_product_id;
        stock_position_product_id.set(linked_sp_prod.clone());
        stock_position_record_section.set(
            linked_sp_section
                .clone()
                .unwrap_or_else(|| "overview".to_owned()),
        );
    }
    let _seen_route = route_tick;
    let effect_entry = entry.clone();
    use_effect(move || {
        let prev = seen_entry.read().clone();
        if prev != effect_entry {
            seen_entry.set(effect_entry.clone());
            if let Some((target, link)) = follow(&prev, &effect_entry) {
                screen.set(target);
                match link {
                    Some(Link::Rfq(id, section)) => {
                        rfq_text.set(id.clone());
                        rfq_id.set(Some(id));
                        rfq_record_section.set(section);
                    }
                    Some(Link::Bill(id, section)) => {
                        bill_text.set(id.clone());
                        bill_id.set(Some(id));
                        bill_record_section.set(section);
                    }
                    Some(Link::Transit(id, section)) => {
                        transit_text.set(id.clone());
                        transit_id.set(Some(id));
                        transit_record_section.set(section);
                    }
                    Some(Link::PurchaseOrder(id)) => {
                        purchase_order_text.set(id.clone());
                        purchase_order_id.set(Some(id));
                    }
                    Some(Link::Transfer(id)) => {
                        transfer_text.set(id.clone());
                        transfer_id.set(Some(id));
                    }
                    Some(Link::Count(id, section)) => {
                        count_text.set(id.clone());
                        count_id.set(Some(id));
                        count_record_section.set(section);
                    }
                    Some(Link::LandedCost(id)) => {
                        landed_cost_text.set(id.clone());
                        landed_cost_id.set(Some(id));
                    }
                    Some(Link::Warehouse(id)) => {
                        warehouse_text.set(id.clone());
                        warehouse_id.set(Some(id));
                    }
                    Some(Link::QualityHold(id)) => {
                        quality_hold_text.set(id.clone());
                        quality_hold_id.set(Some(id));
                    }
                    Some(Link::Lot(id)) => {
                        lot_text.set(id.clone());
                        lot_id.set(Some(id));
                    }
                    Some(Link::Movement(id)) => {
                        movement_text.set(id.clone());
                        movement_id.set(Some(id));
                    }
                    Some(Link::Product(id)) => {
                        product_text.set(id.clone());
                        product_id.set(Some(id));
                    }
                    Some(Link::ReorderPolicy(id)) => {
                        reorder_policy_text.set(id.clone());
                        reorder_policy_id.set(Some(id));
                    }
                    Some(Link::Supplier(id)) => {
                        supplier_text.set(id.clone());
                        supplier_id.set(Some(id));
                    }
                    Some(Link::RequisitionProgress(id)) => {
                        requisition_progress_text.set(id.clone());
                        requisition_progress_id.set(Some(id));
                    }
                    Some(Link::StockPosition(warehouse, product, section)) => {
                        stock_position_warehouse_text.set(warehouse.clone());
                        stock_position_warehouse_id.set(Some(warehouse));
                        stock_position_product_text.set(product.clone());
                        stock_position_product_id.set(Some(product));
                        stock_position_record_section.set(section);
                    }
                    Some(Link::RoleChoice(_)) => {}
                    Some(Link::Launch(_)) => {}
                    None => {}
                }
            }
        }
    });
    let mut access_epoch = use_signal(|| 0u64);
    let mut seen_access_stamp = use_signal(|| key.clone());
    let mut seen_access_route = use_signal(|| route_tick);
    if seen_access_stamp.read().clone() != key || *seen_access_route.read() != route_tick {
        seen_access_stamp.set(key.clone());
        seen_access_route.set(route_tick);
        let next_access = access_epoch.read().wrapping_add(1);
        access_epoch.set(next_access);
    }
    let access_memo = role_port_memo;
    let access_screen = screen;
    let access_tick = access_epoch;
    let access_stamp = key.clone();
    let access_fetch_company = context.company().to_owned();
    let access_resource = use_resource(move || {
        let p = access_memo.read().1.clone();
        let current = *access_screen.read();
        let tag = AccessTag {
            epoch: *access_tick.read(),
            company: access_fetch_company.clone(),
            stamp: access_stamp.clone(),
        };
        async move {
            if !gated_screen(current) {
                return None;
            }
            match p {
                Some(p) => Some(AccessResult {
                    tag,
                    result: p.list(),
                }),
                None => None,
            }
        }
    });
    let access_company = context.company().to_owned();
    let access_tag_now = AccessTag {
        epoch: *access_epoch.read(),
        company: access_company.clone(),
        stamp: key.clone(),
    };
    let access_got = access_resource.read().clone();
    let access_now = access_gate(
        &access_got,
        &access_tag_now,
        gated_screen(*screen.read()),
    );
    let access_fetch_company = match &access_got {
        Some(Some(tagged)) => Some(tagged.tag.company.clone()),
        _ => None,
    }
    .unwrap_or_else(|| access_company.clone());
    let access_next = raw_route(&slug).unwrap_or_default();
    let access_key = format!(
        "{}-{}-{}-{}",
        Screen::RoleChoice.key(),
        access_tag_now.epoch,
        access_tag_now.company,
        access_tag_now.stamp
    );
    let mut access_retry_epoch = access_epoch;
    let access_retry = Callback::new(move |_: ()| {
        let next_access = access_retry_epoch.read().wrapping_add(1);
        access_retry_epoch.set(next_access);
    });
    let mut clear_rfq_text = rfq_text;
    let mut clear_rfq_id = rfq_id;
    let mut clear_rfq_section = rfq_record_section;
    let mut clear_rfq_act_text = rfq_act_text;
    let mut clear_rfq_act_id = rfq_act_id;
    let mut clear_bill_text = bill_text;
    let mut clear_bill_id = bill_id;
    let mut clear_bill_section = bill_record_section;
    let mut clear_bill_decision_text = bill_decision_text;
    let mut clear_bill_decision_id = bill_decision_id;
    let mut clear_transfer_text = transfer_text;
    let mut clear_transfer_id = transfer_id;
    let mut clear_transfer_transition_text = transfer_transition_text;
    let mut clear_transfer_transition_id = transfer_transition_id;
    let mut clear_count_text = count_text;
    let mut clear_count_id = count_id;
    let mut clear_count_section = count_record_section;
    let mut clear_count_revise_text = count_revise_text;
    let mut clear_count_revise_id = count_revise_id;
    let mut clear_count_transition_text = count_transition_text;
    let mut clear_count_transition_id = count_transition_id;
    let mut clear_transit_text = transit_text;
    let mut clear_transit_id = transit_id;
    let mut clear_transit_section = transit_record_section;
    let mut clear_transit_dispatch_text = transit_dispatch_text;
    let mut clear_transit_dispatch_id = transit_dispatch_id;
    let mut clear_transit_cancel_text = transit_cancel_text;
    let mut clear_transit_cancel_id = transit_cancel_id;
    let mut clear_transit_receive_text = transit_receive_text;
    let mut clear_transit_receive_id = transit_receive_id;
    let mut clear_transit_loss_text = transit_loss_text;
    let mut clear_transit_loss_id = transit_loss_id;
    let mut clear_lot_text = lot_text;
    let mut clear_lot_id = lot_id;
    let mut clear_landed_cost_text = landed_cost_text;
    let mut clear_landed_cost_id = landed_cost_id;
    let mut clear_movement_text = movement_text;
    let mut clear_movement_id = movement_id;
    let mut clear_product_text = product_text;
    let mut clear_product_id = product_id;
    let mut clear_purchase_order_text = purchase_order_text;
    let mut clear_purchase_order_id = purchase_order_id;
    let mut clear_quality_hold_text = quality_hold_text;
    let mut clear_quality_hold_id = quality_hold_id;
    let mut clear_reorder_policy_text = reorder_policy_text;
    let mut clear_reorder_policy_id = reorder_policy_id;
    let mut clear_supplier_text = supplier_text;
    let mut clear_supplier_id = supplier_id;
    let mut clear_requisition_progress_text = requisition_progress_text;
    let mut clear_requisition_progress_id = requisition_progress_id;
    let mut clear_warehouse_text = warehouse_text;
    let mut clear_warehouse_id = warehouse_id;
    let mut clear_stock_position_warehouse_text = stock_position_warehouse_text;
    let mut clear_stock_position_warehouse_id = stock_position_warehouse_id;
    let mut clear_stock_position_product_text = stock_position_product_text;
    let mut clear_stock_position_product_id = stock_position_product_id;
    let mut clear_stock_position_section = stock_position_record_section;
    let access_clear_screen = screen;
    let access_clear_resource = access_resource;
    let access_clear_epoch = access_epoch;
    let access_clear_company = access_company.clone();
    let access_clear_stamp = key.clone();
    use_effect(move || {
        let got = access_clear_resource.read().clone();
        let current = AccessTag {
            epoch: *access_clear_epoch.read(),
            company: access_clear_company.clone(),
            stamp: access_clear_stamp.clone(),
        };
        if access_clears(
            &got,
            &current,
            gated_screen(*access_clear_screen.read()),
        ) {
            clear_rfq_text.set(String::new());
            clear_rfq_id.set(None);
            clear_rfq_section.set("overview".to_owned());
            clear_rfq_act_text.set(String::new());
            clear_rfq_act_id.set(None);
            clear_bill_text.set(String::new());
            clear_bill_id.set(None);
            clear_bill_section.set("overview".to_owned());
            clear_bill_decision_text.set(String::new());
            clear_bill_decision_id.set(None);
            clear_transfer_text.set(String::new());
            clear_transfer_id.set(None);
            clear_transfer_transition_text.set(String::new());
            clear_transfer_transition_id.set(None);
            clear_count_text.set(String::new());
            clear_count_id.set(None);
            clear_count_section.set("overview".to_owned());
            clear_count_revise_text.set(String::new());
            clear_count_revise_id.set(None);
            clear_count_transition_text.set(String::new());
            clear_count_transition_id.set(None);
            clear_transit_text.set(String::new());
            clear_transit_id.set(None);
            clear_transit_section.set("overview".to_owned());
            clear_transit_dispatch_text.set(String::new());
            clear_transit_dispatch_id.set(None);
            clear_transit_cancel_text.set(String::new());
            clear_transit_cancel_id.set(None);
            clear_transit_receive_text.set(String::new());
            clear_transit_receive_id.set(None);
            clear_transit_loss_text.set(String::new());
            clear_transit_loss_id.set(None);
            clear_lot_text.set(String::new());
            clear_lot_id.set(None);
            clear_landed_cost_text.set(String::new());
            clear_landed_cost_id.set(None);
            clear_movement_text.set(String::new());
            clear_movement_id.set(None);
            clear_product_text.set(String::new());
            clear_product_id.set(None);
            clear_purchase_order_text.set(String::new());
            clear_purchase_order_id.set(None);
            clear_quality_hold_text.set(String::new());
            clear_quality_hold_id.set(None);
            clear_reorder_policy_text.set(String::new());
            clear_reorder_policy_id.set(None);
            clear_supplier_text.set(String::new());
            clear_supplier_id.set(None);
            clear_requisition_progress_text.set(String::new());
            clear_requisition_progress_id.set(None);
            clear_warehouse_text.set(String::new());
            clear_warehouse_id.set(None);
            clear_stock_position_warehouse_text.set(String::new());
            clear_stock_position_warehouse_id.set(None);
            clear_stock_position_product_text.set(String::new());
            clear_stock_position_product_id.set(None);
            clear_stock_position_section.set("overview".to_owned());
        }
    });
    let active = *screen.read();
    let open_rfq = rfq_id.read().clone();
    let open_rfq_section = rfq_record_section.read().clone();
    let open_rfq_act = rfq_act_id.read().clone();
    let open_bill = bill_id.read().clone();
    let open_bill_section = bill_record_section.read().clone();
    let open_bill_decision = bill_decision_id.read().clone();
    let open_transfer = transfer_id.read().clone();
    let open_transfer_transition = transfer_transition_id.read().clone();
    let open_count = count_id.read().clone();
    let open_count_section = count_record_section.read().clone();
    let open_count_revise = count_revise_id.read().clone();
    let open_count_transition = count_transition_id.read().clone();
    let open_transit = transit_id.read().clone();
    let open_transit_section = transit_record_section.read().clone();
    let open_transit_dispatch = transit_dispatch_id.read().clone();
    let open_transit_cancel = transit_cancel_id.read().clone();
    let open_transit_receive = transit_receive_id.read().clone();
    let open_transit_loss = transit_loss_id.read().clone();
    let open_lot = lot_id.read().clone();
    let open_landed_cost = landed_cost_id.read().clone();
    let open_movement = movement_id.read().clone();
    let open_product = product_id.read().clone();
    let open_purchase_order = purchase_order_id.read().clone();
    let open_quality_hold = quality_hold_id.read().clone();
    let open_reorder_policy = reorder_policy_id.read().clone();
    let open_supplier = supplier_id.read().clone();
    let open_requisition_progress = requisition_progress_id.read().clone();
    let open_warehouse = warehouse_id.read().clone();
    let open_stock_position_warehouse = stock_position_warehouse_id.read().clone();
    let open_stock_position_product = stock_position_product_id.read().clone();
    let open_stock_position_section = stock_position_record_section.read().clone();
    let view = Port(port_arc);
    let port_stamp = format!("{:p}", Arc::as_ptr(&view.0) as *const ());
    let rfq_created = Callback::new(move |id: String| {
        rfq_text.set(id.clone());
        rfq_id.set(Some(id));
        rfq_record_section.set("overview".to_owned());
        screen.set(Screen::Rfq);
    });
    let rfq_acted = Callback::new(move |id: String| {
        rfq_text.set(id.clone());
        rfq_id.set(Some(id));
        rfq_record_section.set("overview".to_owned());
        screen.set(Screen::Rfq);
    });
    let bill_captured = Callback::new(move |id: String| {
        bill_text.set(id.clone());
        bill_id.set(clean_id(&id));
        bill_record_section.set("overview".to_owned());
        screen.set(Screen::Bill);
    });
    let bill_decided = Callback::new(move |id: String| {
        bill_text.set(id.clone());
        bill_id.set(Some(id));
        bill_record_section.set("overview".to_owned());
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
        count_record_section.set("overview".to_owned());
        screen.set(Screen::Count);
    });
    let count_revised = Callback::new(move |id: String| {
        count_text.set(id.clone());
        count_id.set(Some(id));
        count_record_section.set("overview".to_owned());
        screen.set(Screen::Count);
    });
    let count_transitioned = Callback::new(move |id: String| {
        count_text.set(id.clone());
        count_id.set(Some(id));
        count_record_section.set("overview".to_owned());
        screen.set(Screen::Count);
    });
    let transit_done = Callback::new(move |id: String| {
        transit_text.set(id.clone());
        transit_id.set(clean_id(&id));
        transit_record_section.set("overview".to_owned());
        screen.set(Screen::Transit);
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
        Screen::InventoryQualityHome => rsx! {
            div { key: "{Screen::InventoryQualityHome.key()}",
                InventoryQualityHomeView { port: view.clone(), slug: slug.clone() }
            }
        },
        Screen::PurchasingHome => rsx! {
            div { key: "{Screen::PurchasingHome.key()}",
                PurchasingHomeView { port: view.clone(), slug: slug.clone() }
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
                    RfqView { port: view.clone(), slug: slug.clone(), id: id.clone(), record_section: open_rfq_section.clone() }
                }
            }
        },
        Screen::RfqAct => rsx! {
            { lookup("RFQ act", "Open RFQ", rfq_act_text, rfq_act_id) }
            if let Some(id) = &open_rfq_act {
                div { key: "{mount_key(\"sup-rfq-act\", id, &port_stamp)}",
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
                    BillView { port: view.clone(), slug: slug.clone(), id: id.clone(), record_section: open_bill_section.clone() }
                }
            }
        },
        Screen::BillCapture => rsx! {
            div { key: "{Screen::BillCapture.key()}",
                BillCaptureView { port: view.clone(), on_captured: bill_captured }
            }
        },
        Screen::BillDecision => rsx! {
            { lookup("Bill decision", "Open bill", bill_decision_text, bill_decision_id) }
            if let Some(id) = &open_bill_decision {
                div { key: "{mount_key(\"sup-bill-decision\", id, &port_stamp)}",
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
                div { key: "{mount_key(\"sup-transfer-transition\", id, &port_stamp)}",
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
                    CountView { port: view.clone(), slug: slug.clone(), id: id.clone(), record_section: open_count_section.clone() }
                }
            }
        },
        Screen::CountRevise => rsx! {
            { lookup("Revise count", "Open count", count_revise_text, count_revise_id) }
            if let Some(id) = &open_count_revise {
                div { key: "{mount_key(\"sup-count-revise\", id, &port_stamp)}",
                    CountReviseView { port: view.clone(), id: id.clone(), on_done: count_revised }
                }
            }
        },
        Screen::CountTransition => rsx! {
            { lookup("Count transition", "Open count", count_transition_text, count_transition_id) }
            if let Some(id) = &open_count_transition {
                div { key: "{mount_key(\"sup-count-transition\", id, &port_stamp)}",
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
                    TransitView { port: view.clone(), slug: slug.clone(), id: id.clone(), record_section: open_transit_section.clone() }
                }
            }
        },
        Screen::TransitDispatch => rsx! {
            { lookup("Goods in transit", "Open transit", transit_dispatch_text, transit_dispatch_id) }
            if let Some(id) = &open_transit_dispatch {
                div { key: "{mount_key(\"sup-transit-dispatch\", id, &port_stamp)}",
                    TransitDispatchView { port: view.clone(), id: id.clone(), on_done: transit_done.clone() }
                }
            }
        },
        Screen::TransitCancel => rsx! {
            { lookup("Goods in transit", "Open transit", transit_cancel_text, transit_cancel_id) }
            if let Some(id) = &open_transit_cancel {
                div { key: "{mount_key(\"sup-transit-cancel\", id, &port_stamp)}",
                    TransitCancelView { port: view.clone(), id: id.clone(), on_done: transit_done.clone() }
                }
            }
        },
        Screen::TransitReceive => rsx! {
            { lookup("Goods in transit", "Open transit", transit_receive_text, transit_receive_id) }
            if let Some(id) = &open_transit_receive {
                div { key: "{mount_key(\"sup-transit-receive\", id, &port_stamp)}",
                    TransitReceiveView { port: view.clone(), id: id.clone(), on_done: transit_done.clone() }
                }
            }
        },
        Screen::TransitLoss => rsx! {
            { lookup("Goods in transit", "Open transit", transit_loss_text, transit_loss_id) }
            if let Some(id) = &open_transit_loss {
                div { key: "{mount_key(\"sup-transit-loss\", id, &port_stamp)}",
                    TransitLossView { port: view.clone(), id: id.clone(), on_done: transit_done }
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
        Screen::RequisitionProgress => rsx! {
            { lookup("Requisition progress", "Open requisition progress", requisition_progress_text, requisition_progress_id) }
            if let Some(id) = &open_requisition_progress {
                div { key: "sup-requisition-progress-{id}",
                    RequisitionProgressView { port: view.clone(), slug: slug.clone(), id: id.clone() }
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
                    StockPositionView { port: view.clone(), slug: slug.clone(), warehouse_id: warehouse_id.clone(), product_id: product_id.clone(), record_section: open_stock_position_section.clone() }
                }
            }
        },
        Screen::RoleChoice => rsx! {
            match &role_now {
                Some(role) if role.company == context.company() => rsx! {
                    div { key: "{role_choice_key(&key, role)}",
                        RoleChoiceView { port: RoleWrap(role_port.clone()), company: role.company.clone(), next: role.next.clone(), changed: role.changed }
                    }
                },
                _ => rsx! {
                    div { key: "{Screen::RoleChoice.key()}",
                        section { class: "sup-card", aria_label: "Supply work role link unavailable",
                            h2 { class: "sup-h2", "Work role link unavailable" }
                            p { class: "sup-muted", "This work role link is unavailable for the signed-in workspace. Return to Apps to choose a workspace." }
                        }
                    }
                },
            }
        },
        Screen::Launch => rsx! {
            match &launch_now {
                Some(launch) if launch.company == context.company() => rsx! {
                    div { key: "{launch_key(&key, launch)}",
                        LaunchView { port: RoleWrap(role_port.clone()), company: launch.company.clone(), next: launch.next.clone(), changed: launch.changed }
                    }
                },
                _ => rsx! {
                    div { key: "{Screen::Launch.key()}",
                        section { class: "sup-card", aria_label: "Supply work role link unavailable",
                            h2 { class: "sup-h2", "Work role link unavailable" }
                            p { class: "sup-muted", "This work role link is unavailable for the signed-in workspace. Return to Apps to choose a workspace." }
                        }
                    }
                },
            }
        },
    };
    let gated = match access_now {
        AccessGate::Live => body,
        AccessGate::Revoked => rsx! {
            div { class: "sup-card", role: "alert",
                p { class: "sup-muted", "{CHANGED}" }
            }
        },
        AccessGate::Unselected => rsx! {
            div { key: "{access_key}",
                RoleChoiceView { port: RoleWrap(role_port.clone()), company: access_fetch_company.clone(), next: access_next.clone(), changed: false }
            }
        },
        AccessGate::Checking => rsx! {
            p { class: "sup-muted", "Checking access\u{2026}" }
        },
        AccessGate::Unavailable => rsx! {
            p { class: "sup-muted", role: "alert", "{FAIL}" }
            button { class: "sup-btn sup-btn-ghost", onclick: move |_| access_retry.call(()), "Check again" }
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
        { gated }
    }
}

#[cfg(test)]
mod screen_tests {
    use super::{
        AccessGate, AccessResult, AccessTag, Entry, Gate, Link, RoleEntry, Screen,
        access_clears, access_gate, account_login_href, bootstrapped_supply_port, clean_id,
        count_query_ok, count_section_for, count_section_ok, entry_for, first_use_target, follow,
        gate, gated_screen, id_ok, launch_key, login_expired, login_next, login_path, mount_key,
        port_key, posting_query_ok, record_section_for, role_choice_key, role_row_key,
        slug_switched, stamp, stamp_with, section_key_ambiguous, stock_position_warehouse_id,
        stock_query_ok, synthesized_route, transfer_query_ok, transfer_section_ok,
        warehouse_query_ok, warehouse_section_ok,
    };
    use crate::role_choice::{FirstUseFail, first_use_companies, first_use_company};
    use crate::select::resolve_context;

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
                return ok_response(
                    r#"{"status":"ok","client":{"apiMin":1,"apiMax":1,"schemaVersion":1,"schemaMin":1,"schemaMax":1,"writesAllowed":true},"attachments":{}}"#,
                );
            }
            self.calls.lock().expect("calls").push(format!("GET {url}"));
            self.headers.lock().expect("headers").push(headers.to_vec());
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
        assert_eq!(all.len(), 51);
        for (index, tab) in all.iter().enumerate() {
            assert!(!tab.label().is_empty());
            assert!(!all[..index].iter().any(|seen| seen.key() == tab.key()));
            assert!(!all[..index].iter().any(|seen| seen.label() == tab.label()));
        }
    }

    #[test]
    fn requisition_progress_entry_is_scoped_and_follows_to_its_screen() {
        let linked = Entry::Link(Link::RequisitionProgress("req-1".to_owned()));
        assert_eq!(
            entry_for("acme", Some("/supply/acme/requisition-progress/req-1".to_owned())),
            linked
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/purchasing/requisitions/req-1/progress".to_owned())
            ),
            linked
        );
        assert_eq!(
            follow(&Entry::Nav, &linked),
            Some((
                Screen::RequisitionProgress,
                Some(Link::RequisitionProgress("req-1".to_owned()))
            ))
        );
        for route in [
            "/supply/other/requisition-progress/req-1",
            "/supply/acme/requisition-progress/req 1",
            "/holdings/other/purchasing/requisitions/req-1/progress",
            "/holdings/acme/purchasing/requisitions/req-1",
            "/holdings/acme/purchasing/requisitions/req-1/summary",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        assert!(Screen::all().contains(&Screen::RequisitionProgress));
        let source = include_str!("supply.rs");
        assert!(source.contains("RequisitionProgressJourney(port.0, slug, id)"));
        assert!(source.contains("fn entry_for_holding_requisition_progress"));
    }

    #[test]
    fn prefixed_purchasing_deep_links_dispatch_with_one_prefix_only() {
        assert_eq!(
            entry_for(
                "acme",
                Some("/dom/holdings/acme/purchasing/orders/po-1".to_owned())
            ),
            Entry::Link(Link::PurchaseOrder("po-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/blitz/holdings/acme/purchasing/orders/po-1/overview".to_owned())
            ),
            Entry::Link(Link::PurchaseOrder("po-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/dom/holdings/acme/@record/purchasing/orders".to_owned())
            ),
            Entry::PurchaseOrders
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/blitz/holdings/acme/purchasing/requisitions/req-1/progress".to_owned())
            ),
            Entry::Link(Link::RequisitionProgress("req-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/dom/holdings/acme/@record/purchasing/requisitions/req-1/progress".to_owned())
            ),
            Entry::Link(Link::RequisitionProgress("req-1".to_owned()))
        );
        for route in [
            "/dom/dom/holdings/acme/purchasing/orders/po-1",
            "/dom/blitz/holdings/acme/purchasing/orders/po-1",
            "/blitz/dom/holdings/acme/purchasing/requisitions/req-1/progress",
            "/blitz/blitz/holdings/acme/purchasing/orders",
            "/dom/holdings/other/purchasing/orders/po-1",
            "/blitz/holdings/acme/purchasing/orders/po-1/bogus",
            "/dom/holdings/acme/purchasing/orders/po 1",
            "/dom/holdings/acme/purchasing/orders/",
            "/dom/holdings/acme/purchasing/orders/po-1?recordSection=history",
            "/dom/holdings/acme/purchasing/orders/po-1?section=overview&recordSection=overview",
            "/blitz/holdings/acme/purchasing/requisitions/req-1",
            "/blitz/holdings/acme/purchasing/requisitions/req-1/summary",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        assert_eq!(
            entry_for(
                "",
                Some("/dom/holdings/acme/purchasing/orders/po-1".to_owned())
            ),
            Entry::Unavailable
        );
    }

    #[test]
    fn legacy_progress_hrefs_map_to_typed_destinations() {
        assert_eq!(
            entry_for("acme", Some("/procurement-rfqs/rfq-1".to_owned())),
            Entry::Link(Link::Rfq("rfq-1".to_owned(), "overview".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/commerce/orders/po-1".to_owned())),
            Entry::Link(Link::PurchaseOrder("po-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/supplier-bills".to_owned())),
            Entry::Bills
        );
        for route in [
            "/procurement-rfqs",
            "/procurement-rfqs/rfq 1",
            "/procurement-rfqs/rfq-1/extra",
            "/commerce/orders/",
            "/supplier-bills/bill-1",
        ] {
            assert_eq!(
                entry_for("acme", Some(route.to_owned())),
                Entry::Unavailable,
                "{route}"
            );
        }
        assert_eq!(
            entry_for("", Some("/procurement-rfqs/rfq-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(entry_for("acme", Some("/nowhere".to_owned())), Entry::Nav);
    }

    #[test]
    fn login_alias_is_exact_and_reaches_the_form_without_a_scope() {
        assert!(login_path(Some("/login")));
        assert!(login_path(Some("/login?reason=sign_in")));
        assert!(login_path(Some(
            "/login?next=%2Fsupply%2Facme%2Frfq%2Frfq-1#top"
        )));
        assert!(login_path(Some("/login?connection=not-a-directory")));
        for route in [
            "/login/",
            "/loginx",
            "/LOGIN",
            "/login/extra",
            "/supply/acme/login",
            "/supply/other/login",
            "/holdings/acme/login",
            "",
            "/",
        ] {
            assert!(!login_path(Some(route)), "{route}");
        }
        assert!(!login_path(None));
        assert_eq!(
            entry_for("acme", Some("/supply/other/rfq/rfq-1".to_owned())),
            Entry::Unavailable
        );
        let source = include_str!("supply.rs");
        let start = source.find("pub fn SupplyStandalone").expect("mount");
        let rest = &source[start..];
        let mount = &rest[..rest.find("#[cfg(test)]").expect("tests")];
        let login_at = mount.find("login_path(raw.as_deref())").expect("login alias");
        let gate_at = mount.find("Gate::Open").expect("gate");
        assert!(login_at < gate_at);
        assert!(mount.contains("return sign_in_required(raw.as_deref());"));
        assert!(source.contains("erpx_ui::Login"));
        assert!(source.contains("live_front_access"));
        assert!(source.contains("account_origin()"));
        assert!(source.contains("next: next,"));
        assert!(source.contains("session_expired: expired,"));
        assert!(source.contains("login_next(raw)"));
        assert!(source.contains("account_login_href(next)"));
    }

    #[test]
    fn login_alias_unwraps_next_and_marks_session_expired() {
        let signed_in = "/login?reason=sign_in&next=%2Fsupply%2Facme%2Frfq%2Frfq-1";
        assert_eq!(
            login_next(Some(signed_in)).as_deref(),
            Some("/supply/acme/rfq/rfq-1")
        );
        assert_eq!(login_expired(Some(signed_in)), Some(true));
        assert_eq!(
            login_next(Some("/login?next=%2Fsupply%2Facme&reason=sign_in")).as_deref(),
            Some("/supply/acme")
        );
        assert_eq!(
            login_next(Some("/login?next=%2Fsupply%2Facme#top")).as_deref(),
            Some("/supply/acme")
        );
        assert_eq!(
            login_next(Some("/login?n%65xt=%2Fsupply%2Facme")).as_deref(),
            Some("/supply/acme")
        );
        assert_eq!(
            login_next(Some("/login?next=%2Fsupply%2Facme%23top")).as_deref(),
            Some("/supply/acme#top")
        );
        assert_eq!(
            login_next(Some("/login?next=%2Fsupply%2Facme%3Ftab%3Dvisits")).as_deref(),
            Some("/supply/acme?tab=visits")
        );
        assert_eq!(
            login_next(Some("/supply/acme/rfq/rfq-1")).as_deref(),
            Some("/supply/acme/rfq/rfq-1")
        );
        assert_eq!(login_expired(Some("/supply/acme?reason=sign_in")), None);
        assert_eq!(login_next(Some("/login")), None);
        assert_eq!(login_next(Some("/login?reason=sign_in")), None);
        assert_eq!(login_next(Some("/login?next=")), None);
        assert_eq!(login_next(Some("/login#next=%2Fsupply%2Facme")), None);
        assert_eq!(
            login_next(Some("/login?next=%2Fsupply%2Facme&next=%2Flogin")),
            None
        );
        assert_eq!(
            login_expired(Some(
                "/login?reason=sign_in&reason=other&next=%2Fsupply%2Facme"
            )),
            None
        );
        assert_eq!(login_expired(Some("/login?reason=other")), None);
        assert_eq!(login_expired(Some("/login")), None);
        assert_eq!(login_next(None), None);
        assert_eq!(login_expired(None), None);
        let evil =
            login_next(Some("/login?next=https%3A%2F%2Fevil.example%2Flogin")).expect("decoded next");
        assert_eq!(evil, "https://evil.example/login");
        assert!(!erpx_ui::valid_return_path(&evil));
        let blocked =
            login_next(Some("/login?next=%2Flogin%3Fnext%3D%252Fsupply%252Facme"))
                .expect("decoded next");
        assert_eq!(blocked, "/login?next=%2Fsupply%2Facme");
        assert_eq!(
            account_login_href(Some(blocked)),
            "https://account-dev-erpx.jesadakorn.com/login"
        );
    }

    #[test]
    fn account_login_href_carries_only_validated_supply_returns() {
        let origin = crate::select::ACCOUNT_ORIGIN;
        assert_eq!(
            account_login_href(Some("/supply/acme/rfq/rfq-1".to_owned())),
            format!("{origin}/login?next=/supply/acme/rfq/rfq-1")
        );
        assert_eq!(
            account_login_href(Some("/supply/acme/rfq/rfq-1?tab=visits".to_owned())),
            format!("{origin}/login?next=/supply/acme/rfq/rfq-1%3Ftab%3Dvisits")
        );
        assert_eq!(
            account_login_href(login_next(Some(
                "/login?next=%2Fsupply%2Facme%2Frfq%2Frfq-1"
            ))),
            format!("{origin}/login?next=/supply/acme/rfq/rfq-1")
        );
        assert_eq!(
            account_login_href(Some("/holdings/acme/purchasing/rfqs/rfq-1".to_owned())),
            format!("{origin}/login?next=/holdings/acme/purchasing/rfqs/rfq-1")
        );
        for rejected in [
            None,
            Some(String::new()),
            Some("https://evil.example/login".to_owned()),
            Some("//evil.example/login".to_owned()),
            Some("/login".to_owned()),
            Some("/login?next=%2Fsupply%2Facme".to_owned()),
            Some("/sso/authorize".to_owned()),
            Some("/api/auth/sign-in".to_owned()),
            Some("/product-entry".to_owned()),
            Some("/%6cogin".to_owned()),
            Some("/login%2fextra".to_owned()),
            Some("/%73so/authorize".to_owned()),
            Some("/supply/acme/rfq/rfq-1?token=secret".to_owned()),
            Some("/supply/acme/rfq/rfq-1?code=secret".to_owned()),
            Some("/supply/acme/rfq/rfq-1?state=secret".to_owned()),
            Some("/supply/acme/rfq/rfq-1?session_token=secret".to_owned()),
            Some("/supply/acme/rfq/rfq-1?error=secret".to_owned()),
            Some("/supply/acme/rfq/rfq-1?%74oken=secret".to_owned()),
            Some("/supply/acme/rfq/rfq-1?Token=secret".to_owned()),
            Some("/has space".to_owned()),
            Some("relative/path".to_owned()),
        ] {
            assert_eq!(
                account_login_href(rejected.clone()),
                format!("{origin}/login"),
                "{rejected:?}"
            );
        }
        assert_eq!(
            account_login_href(Some("/".to_owned())),
            format!("{origin}/login?next=/")
        );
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
            Entry::Link(Link::Rfq("rfq-1".to_owned(), "overview".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/supply/acme/bill/bill-1".to_owned())),
            Entry::Link(Link::Bill("bill-1".to_owned(), "overview".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/supply/acme/transfer/transfer-1".to_owned())),
            Entry::Link(Link::Transfer("transfer-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/supply/acme/count/count-1".to_owned())),
            Entry::Link(Link::Count("count-1".to_owned(), "overview".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/supply/acme/rfq/rfq-1?tab=lines".to_owned())),
            Entry::Link(Link::Rfq("rfq-1".to_owned(), "overview".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/purchasing/landed-costs/lc-1".to_owned())
            ),
            Entry::Link(Link::LandedCost("lc-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/purchasing/landed-costs/lc-1/overview".to_owned())
            ),
            Entry::Link(Link::LandedCost("lc-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/supply/acme/landed-cost/lc-1".to_owned())),
            Entry::Link(Link::LandedCost("lc-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/supply/acme/bill/bill-1?tab=lines".to_owned())),
            Entry::Link(Link::Bill("bill-1".to_owned(), "overview".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/supply/acme/bill/bill-1/overview".to_owned())),
            Entry::Link(Link::Bill("bill-1".to_owned(), "overview".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/supply/acme/bill/bill-1?recordSection=overview#top".to_owned())
            ),
            Entry::Link(Link::Bill("bill-1".to_owned(), "overview".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/supply/acme/bill/bill-1/bogus".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/supply/acme/transfer/transfer-1?recordSection=overview".to_owned())
            ),
            Entry::Link(Link::Transfer("transfer-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/supply/acme/landed-cost/lc-1?section=overview".to_owned())
            ),
            Entry::Link(Link::LandedCost("lc-1".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/purchasing/landed-costs".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/purchasing/orders/po-1".to_owned())),
            Entry::Link(Link::PurchaseOrder("po-1".to_owned()))
        );
        assert_eq!(entry_for("acme", Some("/".to_owned())), Entry::Nav);
        assert_eq!(
            entry_for("acme", Some("/supply/acme".to_owned())),
            Entry::Nav
        );
        assert_eq!(entry_for("acme", Some("/nowhere".to_owned())), Entry::Nav);
        assert_eq!(synthesized_route(""), None);
    }

    #[test]
    fn entry_fails_closed_on_unscoped_or_malformed_record_links() {
        assert_eq!(
            entry_for("acme", Some("/supply/other".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/supply/".to_owned())),
            Entry::Unavailable
        );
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
        assert_eq!(
            entry_for(
                "acme",
                Some("/supply/acme/bill/bill-1?section=history".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/supply/acme/transfer/transfer-1?RECORDSECTION=history".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/supply/acme/landed-cost/lc-1?tab=lines;section=history".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/supply/acme/landed-costs/lc-1?recordSection=overview&section=overview"
                        .to_owned()
                )
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/other/purchasing/landed-costs/lc-1".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/purchasing/landed-costs/lc 1".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/purchasing/landed-costs/lc-1/bogus".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/purchasing/landed-costs/lc-1/overview/extra".to_owned())
            ),
            Entry::Unavailable
        );
    }

    #[test]
    fn product_entry_alias_opens_home_in_scope_and_fails_closed_outside_it() {
        for raw in [
            "/product-entry",
            "/product-entry?product=supply",
            "/product-entry#top",
            "/dom/product-entry",
            "/blitz/product-entry",
            "/supply/acme/product-entry",
            "/holdings/acme/product-entry",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Nav,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("acme", Some("/supply/acme/product-entry".to_owned())),
            entry_for("acme", Some("/supply/acme".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/product-entry".to_owned())),
            entry_for("acme", Some("/".to_owned()))
        );
        let record = entry_for("acme", Some("/supply/acme/rfq/rfq-1".to_owned()));
        let product_entry = entry_for("acme", Some("/product-entry".to_owned()));
        assert_eq!(
            follow(&record, &product_entry),
            Some((Screen::Home, None))
        );
        assert_eq!(follow(&product_entry, &product_entry), None);
        for raw in [
            "/product-entry/",
            "/product-entry/extra",
            "/dom/product-entry/",
            "/dom/product-entry/extra",
            "/blitz/product-entry/",
            "/blitz/product-entry/extra",
            "/supply/other/product-entry",
            "/supply/acme/product-entry/",
            "/supply/acme/product-entry/extra",
            "/holdings/other/product-entry",
            "/holdings/acme/product-entry/",
            "/holdings/acme/product-entry/extra",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("", Some("/supply//product-entry".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//product-entry".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            follow(
                &record,
                &entry_for("acme", Some("/holdings/other/product-entry".to_owned()))
            ),
            None
        );
    }

    #[test]
    fn landed_cost_deep_link_follows_to_record_and_back_home() {
        let legacy = entry_for(
            "acme",
            Some("/holdings/acme/purchasing/landed-costs/lc-1".to_owned()),
        );
        assert_eq!(
            follow(&Entry::Nav, &legacy),
            Some((Screen::LandedCost, Some(Link::LandedCost("lc-1".to_owned()))))
        );
        assert_eq!(
            follow(&legacy, &entry_for("acme", Some("/supply/acme".to_owned()))),
            Some((Screen::Home, None))
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/purchasing/landed-costs/lc-1".to_owned()),
        );
        assert_eq!(follow(&legacy, &foreign), None);
        let moved = entry_for(
            "acme",
            Some("/supply/acme/landed-cost/lc-2".to_owned()),
        );
        assert_eq!(
            follow(&legacy, &moved),
            Some((Screen::LandedCost, Some(Link::LandedCost("lc-2".to_owned()))))
        );
    }

    #[test]
    fn holding_landed_cost_record_prefix_opens_record_and_fails_closed() {
        let linked = Entry::Link(Link::LandedCost("lc-1".to_owned()));
        for raw in [
            "/holdings/acme/@record/purchasing/landed-costs/lc-1",
            "/holdings/acme/@record/purchasing/landed-costs/lc-1/overview",
            "/holdings/acme/@record/purchasing/landed-costs/lc-1/overview?tab=lines",
            "/holdings/acme/@record/purchasing/landed-costs/lc-1#top",
            "/holdings/acme/purchasing/landed-costs/lc-1",
            "/holdings/acme/purchasing/landed-costs/lc-1?section=overview",
            "/holdings/acme/purchasing/landed-costs/lc-1?tab=lines",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), linked, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &linked.clone()),
            Some((Screen::LandedCost, Some(Link::LandedCost("lc-1".to_owned()))))
        );
        assert_eq!(
            follow(&linked, &entry_for("acme", Some("/supply/acme".to_owned()))),
            Some((Screen::Home, None))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/purchasing/landed-costs".to_owned())
            ),
            Entry::Nav
        );
        for raw in [
            "/holdings/other/@record/purchasing/landed-costs/lc-1",
            "/holdings/ACME/@record/purchasing/landed-costs/lc-1",
            "/holdings/acme/@record/purchasing/landed-costs/lc 1",
            "/holdings/acme/@record/purchasing/landed-costs/lc-1/bogus",
            "/holdings/acme/@record/purchasing/landed-costs/lc-1/Overview",
            "/holdings/acme/@record/purchasing/landed-costs/lc-1/overview/extra",
            "/holdings/acme/@record/purchasing/landed-costs/lc-1/",
            "/holdings/acme/@record/purchasing/landed-costs/lc-1?section=history",
            "/holdings/acme/@record/purchasing/landed-costs/lc-1?RECORDSECTION=history",
            "/holdings/acme/@record/purchasing/landed-costs/lc-1?tab=lines;section=history",
            "/holdings/acme/@record/purchasing/landed-costs/lc-1?recordSection=overview&section=overview",
            "/holdings/acme/@record/@record/purchasing/landed-costs/lc-1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                if raw.contains("@record/@record") {
                    Entry::Nav
                } else {
                    Entry::Unavailable
                },
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("", Some("/holdings//purchasing/landed-costs/lc-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some("/holdings//@record/purchasing/landed-costs/lc-1/overview".to_owned())
            ),
            Entry::Unavailable
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/@record/purchasing/landed-costs/lc-1".to_owned()),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&linked, &foreign), None);
        let moved = entry_for(
            "acme",
            Some("/holdings/acme/@record/purchasing/landed-costs/lc-2/overview".to_owned()),
        );
        assert_eq!(
            follow(&linked, &moved),
            Some((Screen::LandedCost, Some(Link::LandedCost("lc-2".to_owned()))))
        );
    }

    #[test]
    fn slug_switch_resets_scope_even_when_the_entry_is_equal() {
        assert!(!slug_switched("acme", "acme"));
        assert!(slug_switched("acme", "other"));
        assert!(slug_switched("", "acme"));
        assert_eq!(
            entry_for("acme", Some("/supply/acme/rfq/rfq-1".to_owned())),
            entry_for("other", Some("/supply/other/rfq/rfq-1".to_owned()))
        );
        assert_eq!(
            entry_for("acme", Some("/supply/acme".to_owned())),
            entry_for("other", Some("/supply/other".to_owned()))
        );
        let source = include_str!("supply.rs");
        let start = source.find("pub fn SupplyStandalone").expect("mount");
        let rest = &source[start..];
        let mount = &rest[..rest.find("#[cfg(test)]").expect("tests")];
        let seen_at = mount.find("let mut seen_slug").expect("seen slug");
        let reset_at = mount
            .find("slug_switched(seen_slug.read().as_str(), &slug)")
            .expect("slug switch");
        let effect_at = mount.find("let effect_entry = entry.clone();").expect("effect entry");
        assert!(seen_at < reset_at && reset_at < effect_at);
        assert!(mount.contains("seen_slug.set(slug.clone())"));
        assert!(mount.contains("seen_entry.set(entry.clone())"));
        assert!(mount.contains("screen.set(linked_screen)"));
        assert!(mount.contains("rfq_id.set(linked_rfq.clone())"));
        assert!(mount.contains("bill_id.set(linked_bill.clone())"));
        assert!(mount.contains("transfer_id.set(linked_transfer.clone())"));
        assert!(mount.contains("count_id.set(linked_count.clone())"));
        assert!(mount.contains("landed_cost_id.set(linked_landed_cost.clone())"));
        assert!(mount.contains("transit_id.set(linked_transit.clone())"));
        assert!(mount.contains("product_id.set(linked_product.clone())"));
        assert!(mount.contains("stock_position_product_id.set(linked_sp_prod.clone())"));
    }

    #[test]
    fn holding_count_deep_link_opens_record_and_fails_closed() {
        let detail = entry_for(
            "acme",
            Some("/holdings/acme/inventory-quality/counts/count-1".to_owned()),
        );
        assert_eq!(detail, Entry::Link(Link::Count("count-1".to_owned(), "overview".to_owned())));
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/inventory-quality/counts/count-1/overview".to_owned())
            ),
            Entry::Link(Link::Count("count-1".to_owned(), "overview".to_owned()))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/inventory-quality/counts".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/inventory-quality/warehouses".to_owned())
            ),
            Entry::Nav
        );
        assert_eq!(
            follow(&Entry::Nav, &detail),
            Some((Screen::Count, Some(Link::Count("count-1".to_owned(), "overview".to_owned()))))
        );
        assert_eq!(
            follow(&detail, &entry_for("acme", Some("/supply/acme".to_owned()))),
            Some((Screen::Home, None))
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/inventory-quality/counts/count-1".to_owned()),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&detail, &foreign), None);
        for path in [
            "/holdings/acme/inventory-quality/counts/count 1",
            "/holdings/acme/inventory-quality/counts/count-1/bogus",
            "/holdings/acme/inventory-quality/counts/count-1/overview/extra",
            "/holdings/acme/inventory-quality/counts/count-1/Overview",
            "/holdings/acme/inventory-quality/counts/count-1/ overview",
            "/holdings/acme/inventory-quality/counts/count-1/%6fverview",
            "/holdings/acme/inventory-quality/counts/count-1/overview ",
        ] {
            assert_eq!(
                entry_for("acme", Some(path.to_owned())),
                Entry::Unavailable,
                "{path}"
            );
        }
        assert!(count_section_ok("overview"));
        assert!(!count_section_ok(""));
        assert!(!count_section_ok("history"));
        assert!(!count_section_ok("Overview"));
        assert!(!count_section_ok(" overview"));
        assert!(count_query_ok("/supply/acme/count/count-1"));
        assert!(count_query_ok(
            "/supply/acme/count/count-1?recordSection=overview"
        ));
        assert!(count_query_ok("/supply/acme/count/count-1?section=overview#top"));
        assert!(count_query_ok("/supply/acme/count/count-1?tab=lines"));
        assert!(count_query_ok(
            "/supply/acme/count/count-1?%72ecordSection=overview"
        ));
        assert!(count_query_ok(
            "/supply/acme/count/count-1?recordSection=%6fverview"
        ));
        assert!(!count_query_ok(
            "/supply/acme/count/count-1?recordSection=history"
        ));
        assert!(!count_query_ok("/supply/acme/count/count-1?section="));
        assert!(!count_query_ok(
            "/supply/acme/count/count-1?%72ecordSection=history"
        ));
        assert!(!count_query_ok("/supply/acme/count/count-1?section=%68istory"));
        assert!(!count_query_ok("/supply/acme/count/count-1?recordSection=%zz"));
        assert!(!count_query_ok(
            "/supply/acme/count/count-1?recordSection=%256fverview"
        ));
        for raw in [
            "/supply/acme/count/count-1?recordSection=overview",
            "/supply/acme/count/count-1?%72ecordSection=overview",
            "/supply/acme/count/count-1?recordSection=%6fverview",
            "/holdings/acme/inventory-quality/counts/count-1?recordSection=overview",
            "/holdings/acme/inventory-quality/counts/count-1/overview?section=overview#top",
            "/holdings/acme/inventory-quality/counts/count-1/overview?tab=lines",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Count("count-1".to_owned(), "overview".to_owned())),
                "{raw}"
            );
        }
        for raw in [
            "/supply/acme/count/count-1?recordSection=history",
            "/supply/acme/count/count-1?section=history",
            "/supply/acme/count/count-1?%72ecordSection=history",
            "/supply/acme/count/count-1?section=%68istory",
            "/supply/acme/count/count-1?section=overview&section=history",
            "/supply/acme/count/count-1?recordSection=overview&%72ecordSection=history",
            "/supply/acme/count/count-1?recordSection=overview&record%53ection=history",
            "/supply/acme/count/count-1?recordSection=%zz",
            "/supply/acme/count/count-1?recordSection=%256fverview",
            "/holdings/acme/inventory-quality/counts/count-1?recordSection=history",
            "/holdings/acme/inventory-quality/counts/count-1/overview?section=history",
            "/holdings/acme/inventory-quality/counts/count-1/overview?recordSection=overview&%73ection=history",
            "/holdings/acme/inventory-quality/counts/count-1/overview?record%53ection=%68istory",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            follow(
                &detail,
                &entry_for(
                    "acme",
                    Some(
                        "/holdings/acme/inventory-quality/counts/count-1/overview?recordSection=overview&%72ecordSection=history"
                            .to_owned()
                    )
                )
            ),
            None
        );
    }

    #[test]
    fn count_record_section_binds_typed_entry_and_fails_closed() {
        for raw in [
            "/holdings/acme/inventory-quality/counts/count-1",
            "/holdings/acme/@record/inventory-quality/counts/count-1",
            "/holdings/acme/inventory-quality/counts/count-1/overview",
            "/holdings/acme/inventory-quality/counts/count-1?recordSection=overview",
            "/holdings/acme/@record/inventory-quality/counts/count-1/overview?section=overview",
            "/supply/acme/count/count-1",
            "/supply/acme/count/count-1/overview",
            "/supply/acme/count/count-1?section=overview#top",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Count(
                    "count-1".to_owned(),
                    "overview".to_owned()
                )),
                "{raw}"
            );
        }
        for raw in [
            "/holdings/acme/inventory-quality/counts/count-1/history",
            "/holdings/acme/inventory-quality/counts/count-1?RecordSection=overview",
            "/holdings/acme/inventory-quality/counts/count-1?tab=lines;section=history",
            "/holdings/other/inventory-quality/counts/count-1",
            "/supply/acme/count/count-1/history",
            "/supply/acme/count/count-1?RecordSection=overview",
            "/supply/other/count/count-1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(count_section_for(Some("overview"), "/x"), Some("overview".to_owned()));
        assert_eq!(count_section_for(Some("history"), "/x"), None);
        assert_eq!(
            count_section_for(None, "/x?recordSection=overview"),
            Some("overview".to_owned())
        );
        assert_eq!(count_section_for(None, "/x?SECTION=overview"), None);
        let source = include_str!("supply.rs");
        assert!(source
            .contains("StockCountRecordSection(port.0, slug, id, record_section)"));
        assert!(source.contains("fn count_section_for(path_section: Option<&str>, raw: &str)"));
        assert!(
            source.contains("CountView { port: view.clone(), slug: slug.clone(), id: id.clone(), record_section: open_count_section.clone() }")
        );
    }

    #[test]
    fn inventory_quality_bare_root_opens_its_home_without_defaulting_other_paths() {
        for raw in [
            "/holdings/acme/inventory-quality",
            "/holdings/acme/@record/inventory-quality",
            "/holdings/acme/inventory-quality?tab=counts",
            "/holdings/acme/inventory-quality#top",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::InventoryQualityHome,
                "{raw}"
            );
        }
        let home = Entry::InventoryQualityHome;
        assert_eq!(
            follow(&Entry::Nav, &home),
            Some((Screen::InventoryQualityHome, None))
        );
        assert_eq!(
            follow(&home, &entry_for("acme", Some("/supply/acme".to_owned()))),
            Some((Screen::Home, None))
        );
        let count = entry_for(
            "acme",
            Some("/holdings/acme/inventory-quality/counts/count-1".to_owned()),
        );
        assert_eq!(count, Entry::Link(Link::Count("count-1".to_owned(), "overview".to_owned())));
        assert_eq!(
            follow(&count, &home),
            Some((Screen::InventoryQualityHome, None))
        );
        assert_eq!(
            follow(&home, &count),
            Some((Screen::Count, Some(Link::Count("count-1".to_owned(), "overview".to_owned()))))
        );
        for raw in [
            "/holdings/acme/inventory-quality/counts",
            "/holdings/acme/inventory-quality/warehouses",
            "/holdings/acme/purchasing/landed-costs",
            "/supply/acme",
            "/",
            "/nowhere",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
        }
        for raw in [
            "/holdings/other/inventory-quality",
            "/holdings/ACME/inventory-quality",
            "/holdings//inventory-quality",
            "/holdings/acme/inventory-quality/",
            "/holdings/acme/@record/inventory-quality/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("", Some("/holdings//inventory-quality".to_owned())),
            Entry::Unavailable
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/inventory-quality".to_owned()),
        );
        assert_eq!(follow(&home, &foreign), None);
        assert_eq!(follow(&count, &foreign), None);
        let source = include_str!("supply.rs");
        assert!(source.contains(
            "InventoryQualityHome, PurchasingHome, RfqRecordSection, StockPositionRecordSection,"
        ));
        assert!(source.contains("InventoryQualityHome(port.0, slug)"));
        assert!(source.contains(
            "Entry::InventoryQualityHome => Screen::InventoryQualityHome"
        ));
        assert!(source.contains("InventoryQualityHomeView { port: view.clone(), slug: slug.clone() }"));
    }

    #[test]
    fn inventory_product_query_opens_inventory_quality_home_from_bare_roots() {
        for raw in [
            "/?product=inventory",
            "?product=inventory",
            "/product-entry?product=inventory",
            "/dom/product-entry?product=inventory",
            "/blitz/product-entry?product=inventory",
            "/supply/acme?product=inventory",
            "/?product=%69nventory",
            "/?x=1&product=inventory",
            "/holdings/acme/inventory-quality?product=inventory",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::InventoryQualityHome,
                "{raw}"
            );
        }
        assert_eq!(
            follow(
                &Entry::Nav,
                &entry_for("acme", Some("/?product=inventory".to_owned()))
            ),
            Some((Screen::InventoryQualityHome, None))
        );
        for raw in [
            "/?product=supply",
            "/?product=procurement",
            "/?product=Inventory",
            "/?product=inventories",
            "/?product=inventory&product=inventory",
            "/?product",
            "/?product=",
            "/?product=%69nventory&product=supply",
            "/nowhere?product=inventory",
            "/supply/acme/product-entry?product=inventory",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
        }
        assert_eq!(
            entry_for("", Some("/?product=inventory".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            entry_for("acme", Some("/supply/other?product=inventory".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/other/inventory-quality?product=inventory".to_owned())
            ),
            Entry::Unavailable
        );
    }

    #[test]
    fn rfq_and_stock_position_sections_thread_overview_and_reject_unsupported() {
        use erpx_supply_product_ui::screens::{rfq_section, stock_position_section};
        for canonical in [rfq_section, stock_position_section] {
            assert_eq!(
                record_section_for(Some("overview"), "/x", canonical),
                Some("overview".to_owned())
            );
            assert_eq!(record_section_for(Some(""), "/x", canonical), None);
            assert_eq!(record_section_for(Some("bogus"), "/x", canonical), None);
            assert_eq!(record_section_for(Some("Overview"), "/x", canonical), None);
            assert_eq!(
                record_section_for(None, "/x", canonical),
                Some("overview".to_owned())
            );
            assert_eq!(
                record_section_for(None, "/x?recordSection=overview", canonical),
                Some("overview".to_owned())
            );
            assert_eq!(
                record_section_for(None, "/x?section=overview#top", canonical),
                Some("overview".to_owned())
            );
            assert_eq!(record_section_for(None, "/x?section=history", canonical), None);
            assert_eq!(
                record_section_for(None, "/x?RecordSection=overview", canonical),
                None
            );
            assert_eq!(
                record_section_for(Some("overview"), "/x?section=history", canonical),
                None
            );
            assert_eq!(
                record_section_for(
                    None,
                    "/x?recordSection=overview&section=overview",
                    canonical
                ),
                None
            );
        }
        let rfq = Entry::Link(Link::Rfq("rfq-1".to_owned(), "overview".to_owned()));
        for raw in [
            "/holdings/acme/purchasing/rfqs/rfq-1/bogus",
            "/holdings/acme/purchasing/rfqs/rfq-1/history",
            "/holdings/acme/purchasing/rfqs/rfq-1?recordSection=bogus",
            "/holdings/acme/purchasing/rfqs/rfq-1?section=overview&section=overview",
            "/supply/acme/rfq/rfq-1/bogus",
            "/supply/acme/rfq/rfq-1?section=history",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/supply/acme/rfq/rfq-1/overview?section=overview#top".to_owned())
            ),
            rfq
        );
        let stock = "/holdings/acme/inventory-quality/records/stock_position/prod-1";
        for raw in [
            format!("{stock}/bogus?warehouseId=wh-1"),
            format!("{stock}/overview?warehouseId=wh-1&recordSection=history"),
            format!("{stock}?warehouseId=wh-1&recordSection=overview&%72ecordSection=overview"),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            follow(&Entry::Nav, &rfq),
            Some((
                Screen::Rfq,
                Some(Link::Rfq("rfq-1".to_owned(), "overview".to_owned()))
            ))
        );
        let source = include_str!("supply.rs");
        assert!(source.contains("RfqRecordSection(port.0, slug, id, record_section)"));
        assert!(source.contains(
            "StockPositionRecordSection(port.0, slug, warehouse_id, product_id, record_section)"
        ));
        assert!(source.contains("rfq_section, stock_position_section"));
        assert!(source.contains("rfq_record_section.set(section)"));
        assert!(source.contains("stock_position_record_section.set(section)"));
        assert!(source.contains("record_section: open_rfq_section.clone()"));
        assert!(source.contains("record_section: open_stock_position_section.clone()"));
    }

    #[test]
    fn transit_record_section_threads_overview_and_rejects_unsupported() {
        use erpx_supply_product_ui::screens::transit_section;
        assert_eq!(
            record_section_for(Some("overview"), "/x", transit_section),
            Some("overview".to_owned())
        );
        assert_eq!(record_section_for(Some(""), "/x", transit_section), None);
        assert_eq!(
            record_section_for(Some("bogus"), "/x", transit_section),
            None
        );
        assert_eq!(
            record_section_for(Some("Overview"), "/x", transit_section),
            None
        );
        assert_eq!(
            record_section_for(None, "/x", transit_section),
            Some("overview".to_owned())
        );
        assert_eq!(
            record_section_for(None, "/x?recordSection=overview", transit_section),
            Some("overview".to_owned())
        );
        assert_eq!(
            record_section_for(None, "/x?section=overview#top", transit_section),
            Some("overview".to_owned())
        );
        assert_eq!(
            record_section_for(None, "/x?section=history", transit_section),
            None
        );
        assert_eq!(
            record_section_for(None, "/x?RecordSection=overview", transit_section),
            None
        );
        assert_eq!(
            record_section_for(Some("overview"), "/x?section=history", transit_section),
            None
        );
        assert_eq!(
            record_section_for(
                None,
                "/x?recordSection=overview&section=overview",
                transit_section
            ),
            None
        );
        let linked = Entry::Link(Link::Transit("tr-1".to_owned(), "overview".to_owned()));
        for raw in [
            "/holdings/acme/inventory-quality/transit/tr-1",
            "/holdings/acme/inventory-quality/transit/tr-1/overview",
            "/holdings/acme/inventory-quality/transit/tr-1?recordSection=overview",
            "/holdings/acme/inventory-quality/transit/tr-1/overview?section=overview#top",
            "/holdings/acme/@record/inventory-quality/transit/tr-1",
            "/holdings/acme/@record/inventory-quality/transit/tr-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), linked, "{raw}");
        }
        for raw in [
            "/supply/acme/transit/tr-1",
            "/supply/acme/transit/tr-1/overview",
            "/supply/acme/transit/tr-1?recordSection=overview",
            "/supply/acme/transit/tr-1/overview?section=overview#top",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), linked, "{raw}");
        }
        for raw in [
            "/supply/acme/transit/tr-1/bogus",
            "/supply/acme/transit/tr-1/history",
            "/supply/acme/transit/tr-1?section=history",
            "/supply/acme/transit/tr-1/overview/extra",
            "/supply/acme/transit/tr-1/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("", Some("/supply//transit/tr-1".to_owned())),
            Entry::Unavailable
        );
        for raw in [
            "/holdings/acme/inventory-quality/transit/tr-1/bogus",
            "/holdings/acme/inventory-quality/transit/tr-1/history",
            "/holdings/acme/inventory-quality/transit/tr-1?recordSection=bogus",
            "/holdings/acme/inventory-quality/transit/tr-1?section=history",
            "/holdings/acme/inventory-quality/transit/tr-1?section=overview&section=overview",
            "/holdings/acme/inventory-quality/transit/tr-1/%6fverview",
            "/holdings/acme/inventory-quality/transit/tr-1/overview/extra",
            "/holdings/acme/inventory-quality/transit/tr-1/",
            "/holdings/acme/inventory-quality/transit/tr-1?RecordSection=overview",
            "/holdings/acme/inventory-quality/transit/tr-1/overview?section=history",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/inventory-quality/transit".to_owned())),
            Entry::Nav
        );
        assert_eq!(
            follow(&Entry::Nav, &linked),
            Some((
                Screen::Transit,
                Some(Link::Transit("tr-1".to_owned(), "overview".to_owned())),
            ))
        );
        assert_eq!(
            follow(&linked, &entry_for("acme", Some("/supply/acme".to_owned()))),
            Some((Screen::Home, None))
        );
        let source = include_str!("supply.rs");
        let end = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..end];
        let source = production;
        assert!(source.contains(
            "fn TransitView(port: Port, slug: String, id: String, record_section: String)"
        ));
        assert!(source.contains("TransitRecordSection(port.0, slug, id, record_section)"));
        assert!(!production.contains("TransitRecord(port.0, slug, id)"));
        assert!(source.contains("transit_pending_losses, transit_section,"));
        assert!(source.contains("transit_record_section.set(section)"));
        assert!(source.contains("if parts[3] == \"transit\" {"));
        assert!(source.contains("record_section: open_transit_section.clone()"));
    }

    #[test]
    fn purchasing_bare_root_opens_purchasing_home() {
        for raw in [
            "/holdings/acme/purchasing",
            "/holdings/acme/@record/purchasing",
            "/holdings/acme/purchasing?tab=orders",
            "/holdings/acme/purchasing#top",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::PurchasingHome,
                "{raw}"
            );
        }
        let home = Entry::PurchasingHome;
        assert_eq!(
            follow(&Entry::Nav, &home),
            Some((Screen::PurchasingHome, None))
        );
        assert_eq!(
            follow(&home, &entry_for("acme", Some("/supply/acme".to_owned()))),
            Some((Screen::Home, None))
        );
        for raw in [
            "/holdings/acme/purchasing/rfqs",
            "/holdings/acme/purchasing/landed-costs",
            "/holdings/acme/purchasing/suppliers",
            "/supply/acme",
            "/",
            "/nowhere",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
        }
        for raw in [
            "/holdings/other/purchasing",
            "/holdings/ACME/purchasing",
            "/holdings//purchasing",
            "/holdings/acme/purchasing/",
            "/holdings/acme/@record/purchasing/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("", Some("/holdings//purchasing".to_owned())),
            Entry::Unavailable
        );
        let foreign = entry_for("acme", Some("/holdings/other/purchasing".to_owned()));
        assert_eq!(follow(&home, &foreign), None);
        let source = include_str!("supply.rs");
        assert!(source.contains("PurchasingHome(port.0, slug)"));
        assert!(source.contains("Entry::PurchasingHome => Screen::PurchasingHome"));
        assert!(source.contains("Entry::PurchasingHome => Some((Screen::PurchasingHome, None))"));
        assert!(source.contains(
            "PurchasingHomeView { port: view.clone(), slug: slug.clone() }"
        ));
    }

    #[test]
    fn holding_stock_list_opens_stock_and_fails_closed() {
        for raw in [
            "/holdings/acme/inventory-quality/stock",
            "/holdings/acme/@record/inventory-quality/stock",
            "/holdings/acme/inventory-quality/stock?view=stock",
            "/holdings/acme/inventory-quality/stock?tab=movements",
            "/holdings/acme/inventory-quality/stock?recordSection=overview",
            "/holdings/acme/inventory-quality/stock?section=overview#top",
            "/holdings/acme/inventory-quality/stock#top",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Stock, "{raw}");
        }
        let stock = Entry::Stock;
        assert_eq!(follow(&Entry::Nav, &stock), Some((Screen::Stock, None)));
        assert_eq!(
            follow(&stock, &entry_for("acme", Some("/supply/acme".to_owned()))),
            Some((Screen::Home, None))
        );
        let count = entry_for(
            "acme",
            Some("/holdings/acme/inventory-quality/counts/count-1".to_owned()),
        );
        assert_eq!(
            follow(&stock, &count),
            Some((Screen::Count, Some(Link::Count("count-1".to_owned(), "overview".to_owned()))))
        );
        for raw in [
            "/holdings/other/inventory-quality/stock",
            "/holdings/ACME/inventory-quality/stock",
            "/holdings//inventory-quality/stock",
            "/holdings/acme/inventory-quality/stock/",
            "/holdings/acme/inventory-quality/stock/bogus",
            "/holdings/acme/inventory-quality/stock/overview",
            "/holdings/acme/inventory-quality/stock?section=history",
            "/holdings/acme/inventory-quality/stock?RECORDSECTION=history",
            "/holdings/acme/inventory-quality/stock?tab=lines;section=history",
            "/holdings/acme/inventory-quality/stock?recordSection=history",
            "/holdings/acme/inventory-quality/stock?recordSection=overview&section=overview",
            "/holdings/acme/inventory-quality/stock?%72ecordSection=history",
            "/holdings/other/@record/inventory-quality/stock",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("", Some("/holdings//inventory-quality/stock".to_owned())),
            Entry::Unavailable
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/inventory-quality/stock".to_owned()),
        );
        assert_eq!(follow(&stock, &foreign), None);
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/inventory-quality".to_owned())),
            Entry::InventoryQualityHome
        );
        for raw in [
            "/holdings/acme/inventory-quality/counts",
            "/supply/acme",
            "/",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
        }
        let source = include_str!("supply.rs");
        assert!(source.contains("fn entry_for_holding_stock"));
        assert!(source.contains("Entry::Stock => Some((Screen::Stock, None))"));
        assert!(source.contains("Entry::Stock => Screen::Stock"));
    }

    #[test]
    fn holding_supplier_bills_list_opens_bills_and_fails_closed_on_scope() {
        for raw in [
            "/holdings/acme/purchasing/supplier-bills",
            "/holdings/acme/@record/purchasing/supplier-bills",
            "/holdings/acme/purchasing/supplier-bills?tab=reviews",
            "/holdings/acme/purchasing/supplier-bills#top",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Bills,
                "{raw}"
            );
        }
        let bills = Entry::Bills;
        assert_eq!(
            follow(&Entry::Nav, &bills),
            Some((Screen::Bills, None))
        );
        assert_eq!(
            follow(&bills, &entry_for("acme", Some("/supply/acme".to_owned()))),
            Some((Screen::Home, None))
        );
        let bill = entry_for(
            "acme",
            Some("/supply/acme/bill/bill-1".to_owned()),
        );
        assert_eq!(
            bill,
            Entry::Link(Link::Bill("bill-1".to_owned(), "overview".to_owned()))
        );
        assert_eq!(
            follow(&bills, &bill),
            Some((
                Screen::Bill,
                Some(Link::Bill("bill-1".to_owned(), "overview".to_owned()))
            ))
        );
        let linked_bill = Entry::Link(Link::Bill("bill-1".to_owned(), "overview".to_owned()));
        for raw in [
            "/holdings/acme/purchasing/supplier-bills/bill-1",
            "/holdings/acme/purchasing/supplier-bills/bill-1/overview",
            "/holdings/acme/purchasing/supplier-bills/bill-1/overview?section=overview#top",
            "/holdings/acme/purchasing/supplier-bills/bill-1?recordSection=overview",
            "/holdings/acme/purchasing/supplier-bills/bill-1?tab=lines",
            "/holdings/acme/@record/purchasing/supplier-bills/bill-1",
            "/holdings/acme/@record/purchasing/supplier-bills/bill-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), linked_bill, "{raw}");
        }
        assert_eq!(
            follow(&bills, &linked_bill),
            Some((
                Screen::Bill,
                Some(Link::Bill("bill-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(
            follow(&linked_bill, &entry_for("acme", Some("/supply/acme".to_owned()))),
            Some((Screen::Home, None))
        );
        for raw in [
            "/holdings/other/purchasing/supplier-bills/bill-1",
            "/holdings/ACME/purchasing/supplier-bills/bill-1",
            "/holdings/acme/purchasing/supplier-bills/bill 1",
            "/holdings/acme/purchasing/supplier-bills/bill-1/bogus",
            "/holdings/acme/purchasing/supplier-bills/bill-1/Overview",
            "/holdings/acme/purchasing/supplier-bills/bill-1/overview/extra",
            "/holdings/acme/purchasing/supplier-bills/bill-1/",
            "/holdings/acme/purchasing/supplier-bills/bill-1?section=history",
            "/holdings/acme/purchasing/supplier-bills/bill-1?recordSection=overview&section=overview",
            "/holdings/other/@record/purchasing/supplier-bills/bill-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/purchasing/supplier-bills/{}",
                    "x".repeat(201)
                ))
            ),
            Entry::Unavailable
        );
        let foreign_bill = entry_for(
            "acme",
            Some("/holdings/other/purchasing/supplier-bills/bill-1".to_owned()),
        );
        assert_eq!(follow(&linked_bill, &foreign_bill), None);
        let moved_bill = entry_for(
            "acme",
            Some("/holdings/acme/@record/purchasing/supplier-bills/bill-2/overview".to_owned()),
        );
        assert_eq!(
            follow(&linked_bill, &moved_bill),
            Some((
                Screen::Bill,
                Some(Link::Bill("bill-2".to_owned(), "overview".to_owned()))
            ))
        );
        for raw in [
            "/holdings/acme/purchasing/landed-costs",
            "/holdings/acme/@record/@record/purchasing/supplier-bills",
            "/supply/acme",
            "/",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
        }
        for raw in [
            "/holdings/other/purchasing/supplier-bills",
            "/holdings/other/@record/purchasing/supplier-bills",
            "/holdings/ACME/purchasing/supplier-bills",
            "/holdings//purchasing/supplier-bills",
            "/holdings/acme/purchasing/supplier-bills/",
            "/holdings/acme/@record/purchasing/supplier-bills/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("", Some("/holdings//purchasing/supplier-bills".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//@record/purchasing/supplier-bills".to_owned())),
            Entry::Unavailable
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/purchasing/supplier-bills".to_owned()),
        );
        assert_eq!(follow(&bills, &foreign), None);
        assert_eq!(follow(&Entry::Nav, &foreign), None);
        let source = include_str!("supply.rs");
        assert!(source.contains("fn entry_for_holding_supplier_bills"));
        assert!(source.contains("Entry::Bills => Screen::Bills"));
        assert!(source.contains("BillsView { port: view.clone(), slug: slug.clone() }"));
        assert!(source.contains("BillRecordSection(port.0, slug, id, record_section)"));
        assert!(source.contains("bill_record_section.set(section)"));
        assert!(source.contains("record_section: open_bill_section.clone()"));
    }

    #[test]
    fn supplier_bill_mount_keys_invalidate_prior_detail_on_record_change() {
        let source = include_str!("supply.rs");
        let start = source.find("pub fn SupplyStandalone").expect("mount");
        let rest = &source[start..];
        let mount = &rest[..rest.find("#[cfg(test)]").expect("tests")];
        assert!(mount.contains("div { key: \"sup-bill-{id}\","));
        assert!(mount.contains("mount_key(\\\"sup-bill-decision\\\", id, &port_stamp)"));
        assert!(mount.contains("Arc::as_ptr(&view.0)"));
        let first = entry_for(
            "acme",
            Some("/holdings/acme/purchasing/supplier-bills/bill-1".to_owned()),
        );
        let moved = entry_for(
            "acme",
            Some("/holdings/acme/@record/purchasing/supplier-bills/bill-2/overview".to_owned()),
        );
        assert_eq!(
            follow(&first, &moved),
            Some((
                Screen::Bill,
                Some(Link::Bill("bill-2".to_owned(), "overview".to_owned()))
            ))
        );
    }

    #[test]
    fn port_bound_action_mounts_remount_on_port_change() {
        assert_eq!(mount_key("sup-rfq-act", "rfq-1", "stamp-a"), "sup-rfq-act-rfq-1-stamp-a");
        assert_ne!(mount_key("sup-rfq-act", "rfq-1", "stamp-a"), mount_key("sup-rfq-act", "rfq-1", "stamp-b"));
        assert_ne!(mount_key("sup-rfq-act", "rfq-1", "stamp-a"), mount_key("sup-rfq-act", "rfq-2", "stamp-a"));
        let source = include_str!("supply.rs");
        let start = source.find("pub fn SupplyStandalone").expect("mount");
        let rest = &source[start..];
        let mount = &rest[..rest.find("#[cfg(test)]").expect("tests")];
        for prefix in [
            "sup-rfq-act",
            "sup-bill-decision",
            "sup-transfer-transition",
            "sup-count-revise",
            "sup-count-transition",
            "sup-transit-dispatch",
            "sup-transit-cancel",
            "sup-transit-receive",
            "sup-transit-loss",
        ] {
            assert!(
                mount.contains(&format!("mount_key(\\\"{prefix}\\\", id, &port_stamp)")),
                "{prefix}"
            );
        }
        assert!(mount.contains("key: \"{role_choice_key(&key, role)}\""));
    }

    #[test]
    fn role_choice_key_changes_on_entry_switch_with_same_port() {
        let entry = RoleEntry {
            company: "co-acme".to_owned(),
            next: "/holdings/acme/inventory-quality".to_owned(),
            changed: false,
        };
        let base = role_choice_key("port-a", &entry);
        assert_eq!(base, role_choice_key("port-a", &entry));
        assert_ne!(
            base,
            role_choice_key(
                "port-a",
                &RoleEntry {
                    company: "co-other".to_owned(),
                    next: entry.next.clone(),
                    changed: false,
                }
            )
        );
        assert_ne!(
            base,
            role_choice_key(
                "port-a",
                &RoleEntry {
                    company: entry.company.clone(),
                    next: "/holdings/acme/home".to_owned(),
                    changed: false,
                }
            )
        );
        assert_ne!(
            base,
            role_choice_key(
                "port-a",
                &RoleEntry {
                    company: entry.company.clone(),
                    next: entry.next.clone(),
                    changed: true,
                }
            )
        );
        assert_ne!(base, role_choice_key("port-b", &entry));
        let source = include_str!("supply.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let start = source.find("pub fn SupplyStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert!(mount.contains("key: \"{role_choice_key(&key, role)}\""));
        assert!(!mount.contains("Arc::as_ptr(&role_port)"));
    }

    #[test]
    fn holding_quality_list_opens_quality_and_fails_closed_on_scope() {
        for raw in [
            "/holdings/acme/inventory-quality/quality",
            "/holdings/acme/@record/inventory-quality/quality",
            "/holdings/acme/inventory-quality/quality?tab=holds",
            "/holdings/acme/inventory-quality/quality#top",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Quality,
                "{raw}"
            );
        }
        let quality = Entry::Quality;
        assert_eq!(
            follow(&Entry::Nav, &quality),
            Some((Screen::Quality, None))
        );
        assert_eq!(
            follow(&quality, &entry_for("acme", Some("/supply/acme".to_owned()))),
            Some((Screen::Home, None))
        );
        let hold = entry_for(
            "acme",
            Some("/holdings/acme/inventory-quality/quality/hold-1".to_owned()),
        );
        assert_eq!(hold, Entry::Link(Link::QualityHold("hold-1".to_owned())));
        assert_eq!(
            follow(&quality, &hold),
            Some((Screen::QualityHold, Some(Link::QualityHold("hold-1".to_owned()))))
        );
        for raw in [
            "/holdings/other/inventory-quality/quality",
            "/holdings/other/@record/inventory-quality/quality",
            "/holdings/ACME/inventory-quality/quality",
            "/holdings//inventory-quality/quality",
            "/holdings/acme/inventory-quality/quality/",
            "/holdings/acme/@record/inventory-quality/quality/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("", Some("/holdings//inventory-quality/quality".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/holdings/acme/@record/@record/inventory-quality/quality".to_owned())),
            Entry::Nav
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/inventory-quality/quality".to_owned()),
        );
        assert_eq!(follow(&quality, &foreign), None);
        let source = include_str!("supply.rs");
        assert!(source.contains("Entry::Quality => Screen::Quality"));
        assert!(source.contains("QualityView { port: view.clone(), slug: slug.clone() }"));
    }

    #[test]
    fn count_query_rejects_ambiguous_repeated_section_keys() {
        for raw in [
            "/supply/acme/count/count-1?recordSection=overview&recordSection=overview",
            "/supply/acme/count/count-1?section=overview&section=overview",
            "/supply/acme/count/count-1?recordSection=overview&section=overview",
            "/supply/acme/count/count-1?section=overview&record%53ection=overview",
            "/supply/acme/count/count-1?recordSection=over+view",
            "/supply/acme/count/count-1?recordSection=overview&recordSection=%6fverview",
        ] {
            assert!(!count_query_ok(raw), "{raw}");
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/holdings/acme/inventory-quality/counts/count-1?recordSection=overview&section=overview"
                        .to_owned()
                )
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/supply/acme/count/count-1?%72ecordSection=%6fverview".to_owned())
            ),
            Entry::Link(Link::Count("count-1".to_owned(), "overview".to_owned()))
        );
    }

    #[test]
    fn holding_warehouse_record_opens_record_and_fails_closed() {
        let linked = Entry::Link(Link::Warehouse("wh-1".to_owned()));
        for raw in [
            "/holdings/acme/inventory-quality/records/warehouse/wh-1",
            "/holdings/acme/inventory-quality/records/warehouse/wh-1/overview",
            "/holdings/acme/inventory-quality/records/warehouse/wh-1/overview?section=overview#top",
            "/holdings/acme/inventory-quality/records/warehouse/wh-1?recordSection=overview",
            "/holdings/acme/inventory-quality/records/warehouse/wh-1?tab=lines",
            "/holdings/acme/@record/inventory-quality/records/warehouse/wh-1",
            "/holdings/acme/@record/inventory-quality/records/warehouse/wh-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), linked, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &linked.clone()),
            Some((Screen::Warehouse, Some(Link::Warehouse("wh-1".to_owned()))))
        );
        assert_eq!(
            follow(&linked, &entry_for("acme", Some("/supply/acme".to_owned()))),
            Some((Screen::Home, None))
        );
        for raw in [
            "/holdings/acme/inventory-quality/records/warehouse",
            "/holdings/acme/@record/inventory-quality/records/warehouse",
            "/holdings/acme/inventory-quality/warehouses",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
        }
        assert!(warehouse_section_ok("overview"));
        assert!(!warehouse_section_ok("history"));
        assert!(!warehouse_section_ok("Overview"));
        assert!(warehouse_query_ok("/holdings/acme/inventory-quality/records/warehouse/wh-1"));
        assert!(!warehouse_query_ok(
            "/holdings/acme/inventory-quality/records/warehouse/wh-1?section=history"
        ));
        for raw in [
            "/holdings/other/inventory-quality/records/warehouse/wh-1",
            "/holdings/ACME/inventory-quality/records/warehouse/wh-1",
            "/holdings/acme/inventory-quality/records/warehouse/wh 1",
            "/holdings/acme/inventory-quality/records/warehouse/wh-1/bogus",
            "/holdings/acme/inventory-quality/records/warehouse/wh-1/Overview",
            "/holdings/acme/inventory-quality/records/warehouse/wh-1/overview/extra",
            "/holdings/acme/inventory-quality/records/warehouse/wh-1/",
            "/holdings/acme/inventory-quality/records/warehouse/wh-1?section=history",
            "/holdings/acme/inventory-quality/records/warehouse/wh-1?recordSection=overview&section=overview",
            "/holdings/other/@record/inventory-quality/records/warehouse/wh-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "",
                Some("/holdings//inventory-quality/records/warehouse/wh-1".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/inventory-quality/records/warehouse/{}",
                    "x".repeat(201)
                ))
            ),
            Entry::Unavailable
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/inventory-quality/records/warehouse/wh-1".to_owned()),
        );
        assert_eq!(follow(&linked, &foreign), None);
        let moved = entry_for(
            "acme",
            Some("/holdings/acme/@record/inventory-quality/records/warehouse/wh-2/overview".to_owned()),
        );
        assert_eq!(
            follow(&linked, &moved),
            Some((Screen::Warehouse, Some(Link::Warehouse("wh-2".to_owned()))))
        );
        let source = include_str!("supply.rs");
        assert!(source.contains("fn entry_for_holding_warehouse"));
        assert!(source.contains("Entry::Link(Link::Warehouse(_)) => Screen::Warehouse"));
        assert!(source.contains("warehouse_id.set(linked_warehouse.clone())"));
    }

    #[test]
    fn warehouse_reorder_section_query_fails_closed() {
        let warehouse = "/holdings/acme/inventory-quality/records/warehouse/wh-1";
        let reorder = "/holdings/acme/inventory-quality/records/reorder_policy/policy-1";
        let cases: [(&str, Entry); 2] = [
            (
                warehouse,
                Entry::Link(Link::Warehouse("wh-1".to_owned())),
            ),
            (
                reorder,
                Entry::Link(Link::ReorderPolicy("policy-1".to_owned())),
            ),
        ];
        for (base, linked) in cases {
            for raw in [
                format!("{base}?%72ecordSection=overview"),
                format!("{base}?recordSection=%6fverview"),
                format!("{base}?%73ection=overview"),
                format!("{base}?tab=lines"),
                format!("{base}#recordSection=history"),
                format!("{base}/overview?section=overview#top"),
            ] {
                assert_eq!(entry_for("acme", Some(raw.clone())), linked, "{raw}");
            }
            for raw in [
                format!("{base}?RECORDSECTION=history"),
                format!("{base}?Section=history"),
                format!("{base}?section=history"),
                format!("{base}?recordSection=history"),
                format!("{base}?tab=lines;recordSection=history"),
                format!("{base}?tab=lines;Section=overview"),
                format!("{base}?recordSection%20=history"),
                format!("{base}?recordSection=overview&RECORDSECTION=overview"),
                format!("{base}/bogus"),
                format!("{base}/Overview"),
                format!("{base}/%6fverview"),
                format!("{base}/overview?RECORDSECTION=history"),
            ] {
                assert_eq!(
                    entry_for("acme", Some(raw.clone())),
                    Entry::Unavailable,
                    "{raw}"
                );
            }
        }
        assert!(section_key_ambiguous("/x?RECORDSECTION=history"));
        assert!(section_key_ambiguous("/x?tab=lines;section=history"));
        assert!(section_key_ambiguous("/x?tab=lines;recordSection=overview"));
        assert!(!section_key_ambiguous("/x?recordSection=overview"));
        assert!(!section_key_ambiguous("/x?%72ecordSection=overview"));
        assert!(!section_key_ambiguous("/x?tab=lines#recordSection=history"));
        assert!(!warehouse_query_ok(
            "/holdings/acme/inventory-quality/records/warehouse/wh-1?RECORDSECTION=history"
        ));
    }

    #[test]
    fn holding_transfer_opens_record_and_fails_closed() {
        let linked = Entry::Link(Link::Transfer("tr-1".to_owned()));
        for raw in [
            "/holdings/acme/inventory-quality/transfers/tr-1",
            "/holdings/acme/inventory-quality/transfers/tr-1/overview",
            "/holdings/acme/inventory-quality/transfers/tr-1/overview?section=overview#top",
            "/holdings/acme/inventory-quality/transfers/tr-1?recordSection=overview",
            "/holdings/acme/inventory-quality/transfers/tr-1?tab=lines",
            "/holdings/acme/@record/inventory-quality/transfers/tr-1",
            "/holdings/acme/@record/inventory-quality/transfers/tr-1/overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), linked, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &linked.clone()),
            Some((Screen::Transfer, Some(Link::Transfer("tr-1".to_owned()))))
        );
        assert_eq!(
            follow(&linked, &entry_for("acme", Some("/supply/acme".to_owned()))),
            Some((Screen::Home, None))
        );
        for raw in [
            "/holdings/acme/inventory-quality/transfers",
            "/holdings/acme/@record/inventory-quality/transfers",
            "/holdings/acme/inventory-quality/counts",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
        }
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/inventory-quality/counts/count-1".to_owned())
            ),
            Entry::Link(Link::Count("count-1".to_owned(), "overview".to_owned()))
        );
        assert!(transfer_section_ok("overview"));
        assert!(!transfer_section_ok("history"));
        assert!(!transfer_section_ok("Overview"));
        assert!(transfer_query_ok("/holdings/acme/inventory-quality/transfers/tr-1"));
        assert!(!transfer_query_ok(
            "/holdings/acme/inventory-quality/transfers/tr-1?section=history"
        ));
        assert!(!transfer_query_ok(
            "/holdings/acme/inventory-quality/transfers/tr-1?RECORDSECTION=history"
        ));
        assert!(!transfer_query_ok(
            "/holdings/acme/inventory-quality/transfers/tr-1?tab=lines;section=history"
        ));
        assert!(!stock_query_ok(
            "/holdings/acme/inventory-quality/stock?RECORDSECTION=history"
        ));
        assert!(!stock_query_ok(
            "/holdings/acme/inventory-quality/stock?tab=lines;section=history"
        ));
        for raw in [
            "/holdings/other/inventory-quality/transfers/tr-1",
            "/holdings/ACME/inventory-quality/transfers/tr-1",
            "/holdings/acme/inventory-quality/transfers/tr 1",
            "/holdings/acme/inventory-quality/transfers/tr-1/bogus",
            "/holdings/acme/inventory-quality/transfers/tr-1/Overview",
            "/holdings/acme/inventory-quality/transfers/tr-1/%6fverview",
            "/holdings/acme/inventory-quality/transfers/tr-1/overview/extra",
            "/holdings/acme/inventory-quality/transfers/tr-1/",
            "/holdings/acme/inventory-quality/transfers/tr-1?section=history",
            "/holdings/acme/inventory-quality/transfers/tr-1?RECORDSECTION=history",
            "/holdings/acme/inventory-quality/transfers/tr-1?tab=lines;section=history",
            "/holdings/acme/inventory-quality/transfers/tr-1?recordSection=overview&section=overview",
            "/holdings/other/@record/inventory-quality/transfers/tr-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "",
                Some("/holdings//inventory-quality/transfers/tr-1".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/inventory-quality/transfers/{}",
                    "x".repeat(201)
                ))
            ),
            Entry::Unavailable
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/inventory-quality/transfers/tr-1".to_owned()),
        );
        assert_eq!(follow(&linked, &foreign), None);
        let moved = entry_for(
            "acme",
            Some("/holdings/acme/@record/inventory-quality/transfers/tr-2/overview".to_owned()),
        );
        assert_eq!(
            follow(&linked, &moved),
            Some((Screen::Transfer, Some(Link::Transfer("tr-2".to_owned()))))
        );
        let source = include_str!("supply.rs");
        assert!(source.contains("fn entry_for_holding_transfer"));
        assert!(source.contains("Entry::Link(Link::Transfer(_)) => Screen::Transfer"));
        assert!(source.contains("transfer_id.set(linked_transfer.clone())"));
    }

    #[test]
    fn holding_supplement_records_open_and_fail_closed() {
        let cases: [(&str, &str, &str, Entry, Screen); 5] = [
            (
                "/holdings/acme/inventory-quality/quality",
                "/holdings/acme/inventory-quality/quality/hold-1",
                "/holdings/acme/inventory-quality/quality/hold 1",
                Entry::Link(Link::QualityHold("hold-1".to_owned())),
                Screen::QualityHold,
            ),
            (
                "/holdings/acme/inventory-quality/records/inventory_lot",
                "/holdings/acme/inventory-quality/records/inventory_lot/lot-1",
                "/holdings/acme/inventory-quality/records/inventory_lot/lot 1",
                Entry::Link(Link::Lot("lot-1".to_owned())),
                Screen::Lot,
            ),
            (
                "/holdings/acme/inventory-quality/records/inventory_movement",
                "/holdings/acme/inventory-quality/records/inventory_movement/move-1",
                "/holdings/acme/inventory-quality/records/inventory_movement/move 1",
                Entry::Link(Link::Movement("move-1".to_owned())),
                Screen::InventoryMovement,
            ),
            (
                "/holdings/acme/inventory-quality/records/product",
                "/holdings/acme/inventory-quality/records/product/prod-1",
                "/holdings/acme/inventory-quality/records/product/prod 1",
                Entry::Link(Link::Product("prod-1".to_owned())),
                Screen::Product,
            ),
            (
                "/holdings/acme/inventory-quality/records/reorder_policy",
                "/holdings/acme/inventory-quality/records/reorder_policy/policy-1",
                "/holdings/acme/inventory-quality/records/reorder_policy/policy 1",
                Entry::Link(Link::ReorderPolicy("policy-1".to_owned())),
                Screen::ReorderPolicy,
            ),
        ];
        for (list, base, bad_id, linked, screen) in cases {
            let record = base.rsplit_once('/').map(|(head, _)| head).unwrap_or(base);
            for raw in [
                base.to_owned(),
                format!("{base}/overview"),
                format!("{base}/overview?section=overview#top"),
                format!("{base}?recordSection=overview"),
                format!("{base}?tab=lines"),
                base.replacen("/holdings/acme/", "/holdings/acme/@record/", 1),
                format!("{}/overview", base.replacen("/holdings/acme/", "/holdings/acme/@record/", 1)),
            ] {
                assert_eq!(entry_for("acme", Some(raw.clone())), linked, "{raw}");
            }
            let Entry::Link(expected_link) = &linked else {
                panic!("linked entry is not a link for {base}");
            };
            assert_eq!(
                follow(&Entry::Nav, &linked),
                Some((screen, Some(expected_link.clone()))),
                "{base}"
            );
            assert_eq!(
                follow(&linked, &entry_for("acme", Some("/supply/acme".to_owned()))),
                Some((Screen::Home, None)),
                "{base}"
            );
            let want = if screen == Screen::QualityHold {
                Entry::Quality
            } else {
                Entry::Nav
            };
            assert_eq!(entry_for("acme", Some(list.to_owned())), want, "{list}");
            assert_eq!(
                entry_for("acme", Some(format!("{list}/"))),
                Entry::Unavailable,
                "{list}/"
            );
            for raw in [
                base.replacen("/holdings/acme/", "/holdings/other/", 1),
                bad_id.to_owned(),
                format!("{base}/bogus"),
                format!("{base}/Overview"),
                format!("{base}/%6fverview"),
                format!("{base}/overview/extra"),
                format!("{base}/"),
                format!("{base}?section=history"),
                format!("{base}?recordSection=overview&section=overview"),
                format!("{}/overview", base.replacen("/holdings/acme/", "/holdings/other/", 1)),
            ] {
                assert_eq!(
                    entry_for("acme", Some(raw.clone())),
                    Entry::Unavailable,
                    "{raw}"
                );
            }
            assert_eq!(
                entry_for("acme", Some(format!("{record}/{}", "x".repeat(201)))),
                Entry::Unavailable,
                "{base} long id"
            );
            let foreign = entry_for(
                "acme",
                Some(base.replacen("/holdings/acme/", "/holdings/other/", 1)),
            );
            assert_eq!(follow(&linked, &foreign), None, "{base}");
        }
        assert_eq!(
            entry_for("", Some("/holdings//inventory-quality/quality/hold-1".to_owned())),
            Entry::Unavailable
        );
        let source = include_str!("supply.rs");
        assert!(source.contains("fn entry_for_holding_quality"));
        assert!(source.contains("fn entry_for_holding_lot"));
        assert!(source.contains("fn entry_for_holding_movement"));
        assert!(source.contains("fn entry_for_holding_product"));
        assert!(source.contains("fn entry_for_holding_reorder"));
        assert!(source.contains("Entry::Link(Link::QualityHold(_)) => Screen::QualityHold"));
        assert!(source.contains("quality_hold_id.set(linked_quality_hold.clone())"));
        assert!(source.contains("lot_id.set(linked_lot.clone())"));
        assert!(source.contains("movement_id.set(linked_movement.clone())"));
        assert!(source.contains("product_id.set(linked_product.clone())"));
        assert!(source.contains("reorder_policy_id.set(linked_reorder_policy.clone())"));
    }

    #[test]
    fn holding_transit_purchase_order_rfq_open_and_fail_closed() {
        let cases: [(&str, &str, &str, Entry, Screen); 3] = [
            (
                "/holdings/acme/inventory-quality/transit",
                "/holdings/acme/inventory-quality/transit/tr-1",
                "/holdings/acme/inventory-quality/transit/tr 1",
                Entry::Link(Link::Transit("tr-1".to_owned(), "overview".to_owned())),
                Screen::Transit,
            ),
            (
                "/holdings/acme/purchasing/orders",
                "/holdings/acme/purchasing/orders/po-1",
                "/holdings/acme/purchasing/orders/po 1",
                Entry::Link(Link::PurchaseOrder("po-1".to_owned())),
                Screen::PurchaseOrder,
            ),
            (
                "/holdings/acme/purchasing/rfqs",
                "/holdings/acme/purchasing/rfqs/rfq-1",
                "/holdings/acme/purchasing/rfqs/rfq 1",
                Entry::Link(Link::Rfq("rfq-1".to_owned(), "overview".to_owned())),
                Screen::Rfq,
            ),
        ];
        for (list, base, bad_id, linked, screen) in cases {
            let record = base.rsplit_once('/').map(|(head, _)| head).unwrap_or(base);
            for raw in [
                base.to_owned(),
                format!("{base}/overview"),
                format!("{base}/overview?section=overview#top"),
                format!("{base}?recordSection=overview"),
                format!("{base}?tab=lines"),
                base.replacen("/holdings/acme/", "/holdings/acme/@record/", 1),
                format!("{}/overview", base.replacen("/holdings/acme/", "/holdings/acme/@record/", 1)),
            ] {
                assert_eq!(entry_for("acme", Some(raw.clone())), linked, "{raw}");
            }
            let Entry::Link(expected_link) = &linked else {
                panic!("linked entry is not a link for {base}");
            };
            assert_eq!(
                follow(&Entry::Nav, &linked),
                Some((screen, Some(expected_link.clone()))),
                "{base}"
            );
            assert_eq!(
                follow(&linked, &entry_for("acme", Some("/supply/acme".to_owned()))),
                Some((Screen::Home, None)),
                "{base}"
            );
            let want = if screen == Screen::PurchaseOrder {
                Entry::PurchaseOrders
            } else {
                Entry::Nav
            };
            let want_screen = if screen == Screen::PurchaseOrder {
                Screen::PurchaseOrders
            } else {
                Screen::Home
            };
            assert_eq!(entry_for("acme", Some(list.to_owned())), want, "{list}");
            assert_eq!(
                follow(&linked, &want),
                Some((want_screen, None)),
                "{list}"
            );
            if screen == Screen::PurchaseOrder {
                assert_eq!(
                    follow(&Entry::Nav, &want),
                    Some((want_screen, None)),
                    "{list}"
                );
            } else {
                assert_eq!(follow(&Entry::Nav, &want), None, "{list}");
            }
            assert_eq!(
                entry_for("acme", Some(format!("{list}/"))),
                Entry::Unavailable,
                "{list}/"
            );
            for raw in [
                base.replacen("/holdings/acme/", "/holdings/other/", 1),
                bad_id.to_owned(),
                format!("{base}/bogus"),
                format!("{base}/Overview"),
                format!("{base}/%6fverview"),
                format!("{base}/overview/extra"),
                format!("{base}/"),
                format!("{base}?section=history"),
                format!("{base}?recordSection=overview&section=overview"),
                format!("{}/overview", base.replacen("/holdings/acme/", "/holdings/other/", 1)),
            ] {
                assert_eq!(
                    entry_for("acme", Some(raw.clone())),
                    Entry::Unavailable,
                    "{raw}"
                );
            }
            assert_eq!(
                entry_for("acme", Some(format!("{record}/{}", "x".repeat(201)))),
                Entry::Unavailable,
                "{base} long id"
            );
            let foreign = entry_for(
                "acme",
                Some(base.replacen("/holdings/acme/", "/holdings/other/", 1)),
            );
            assert_eq!(follow(&linked, &foreign), None, "{base}");
        }
        assert_eq!(
            entry_for("", Some("/holdings//inventory-quality/transit/tr-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//purchasing/orders/po-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/holdings//purchasing/rfqs/rfq-1".to_owned())),
            Entry::Unavailable
        );
        let source = include_str!("supply.rs");
        assert!(source.contains("fn entry_for_holding_transit"));
        assert!(source.contains("fn entry_for_holding_purchase_order"));
        assert!(source.contains("fn entry_for_holding_rfq"));
        assert!(source.contains("Entry::Link(Link::Transit(_, _)) => Screen::Transit"));
        assert!(source.contains("Entry::Link(Link::PurchaseOrder(_)) => Screen::PurchaseOrder"));
        assert!(source.contains("transit_id.set(linked_transit.clone())"));
        assert!(source.contains("purchase_order_id.set(linked_purchase_order.clone())"));
    }

    #[test]
    fn holding_purchase_orders_list_opens_and_fails_closed_on_scope() {
        for raw in [
            "/holdings/acme/purchasing/orders",
            "/holdings/acme/@record/purchasing/orders",
            "/holdings/acme/purchasing/orders?view=purchase",
            "/holdings/acme/purchasing/orders?tab=orders",
            "/holdings/acme/purchasing/orders#top",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::PurchaseOrders,
                "{raw}"
            );
        }
        let orders = Entry::PurchaseOrders;
        assert_eq!(
            follow(&Entry::Nav, &orders),
            Some((Screen::PurchaseOrders, None))
        );
        assert_eq!(
            follow(&orders, &entry_for("acme", Some("/supply/acme".to_owned()))),
            Some((Screen::Home, None))
        );
        let order = entry_for(
            "acme",
            Some("/holdings/acme/purchasing/orders/po-1".to_owned()),
        );
        assert_eq!(order, Entry::Link(Link::PurchaseOrder("po-1".to_owned())));
        assert_eq!(
            follow(&orders, &order),
            Some((
                Screen::PurchaseOrder,
                Some(Link::PurchaseOrder("po-1".to_owned()))
            ))
        );
        assert_eq!(
            follow(&order, &orders),
            Some((Screen::PurchaseOrders, None))
        );
        for raw in [
            "/holdings/other/purchasing/orders",
            "/holdings/other/@record/purchasing/orders",
            "/holdings/ACME/purchasing/orders",
            "/holdings//purchasing/orders",
            "/holdings/acme/purchasing/orders/",
            "/holdings/acme/@record/purchasing/orders/",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("", Some("/holdings//purchasing/orders".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/@record/purchasing/orders".to_owned())
            ),
            Entry::Nav
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/purchasing/orders".to_owned()),
        );
        assert_eq!(follow(&orders, &foreign), None);
    }

    #[test]
    fn standalone_purchase_order_retains_selection_and_rejects_foreign() {
        let linked = Entry::Link(Link::PurchaseOrder("po-1".to_owned()));
        for raw in [
            "/supply/acme/purchase-order/po-1",
            "/supply/acme/purchase-order/po-1?recordSection=overview",
            "/supply/acme/purchase-order/po-1?section=overview",
            "/supply/acme/purchase-order/po-1?tab=lines",
            "/supply/acme/purchase-order/po-1#top",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), linked, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &linked),
            Some((
                Screen::PurchaseOrder,
                Some(Link::PurchaseOrder("po-1".to_owned()))
            ))
        );
        assert_eq!(
            follow(&linked, &entry_for("acme", Some("/supply/acme".to_owned()))),
            Some((Screen::Home, None))
        );
        for raw in [
            "/supply/other/purchase-order/po-1",
            "/supply/ACME/purchase-order/po-1",
            "/supply/acme/purchase-order/",
            "/supply/acme/purchase-order",
            "/supply/acme/purchase-order/po 1",
            "/supply/acme/purchase-order/po-1/overview",
            "/supply/acme/purchase-order/po-1?section=history",
            "/supply/acme/purchase-order/po-1?RECORDSECTION=history",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/supply/acme/purchase-order/{}", "x".repeat(201)))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/supply//purchase-order/po-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/supply//transfer/tr-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/supply//landed-cost/lc-1".to_owned())),
            Entry::Unavailable
        );
        let foreign = entry_for(
            "acme",
            Some("/supply/other/purchase-order/po-1".to_owned()),
        );
        assert_eq!(follow(&linked, &foreign), None);
        let source = include_str!("supply.rs");
        assert!(source.contains("ERPX_SUPPLY_PURCHASE_ORDER_ID"));
        assert!(source.contains(
            "\"purchase-order\" => Entry::Link(Link::PurchaseOrder(id.to_owned()))"
        ));
        assert!(source.contains("purchase_order_id.set(linked_purchase_order.clone())"));
    }

    #[test]
    fn holding_stock_position_record_opens_and_fails_closed() {
        let linked = Entry::Link(Link::StockPosition(
            "wh-1".to_owned(),
            "prod-1".to_owned(),
            "overview".to_owned(),
        ));
        let base = "/holdings/acme/inventory-quality/records/stock_position/prod-1";
        for raw in [
            format!("{base}?warehouseId=wh-1"),
            format!("{base}/overview?warehouseId=wh-1"),
            format!("{base}?warehouseId=wh-1&recordSection=overview"),
            format!("{base}/overview?section=overview&warehouseId=wh-1#top"),
            format!("{}?warehouseId=wh-1", base.replacen("/holdings/acme/", "/holdings/acme/@record/", 1)),
            format!("{base}?%77arehouseId=wh-1"),
            format!("{base}?warehouseId=wh%2D1"),
        ] {
            assert_eq!(entry_for("acme", Some(raw.clone())), linked, "{raw}");
        }
        let Entry::Link(expected_link) = &linked else {
            panic!("linked entry is not a link");
        };
        assert_eq!(
            follow(&Entry::Nav, &linked.clone()),
            Some((Screen::StockPosition, Some(expected_link.clone())))
        );
        assert_eq!(
            follow(&linked, &entry_for("acme", Some("/supply/acme".to_owned()))),
            Some((Screen::Home, None))
        );
        assert_eq!(
            stock_position_warehouse_id("/x?warehouseId=wh-1&tab=lines"),
            Some("wh-1".to_owned())
        );
        assert_eq!(stock_position_warehouse_id("/x"), None);
        assert_eq!(entry_for("acme", Some("/holdings/acme/inventory-quality/records/stock_position".to_owned())), Entry::Nav);
        for raw in [
            base.to_owned(),
            format!("{base}?warehouseId="),
            format!("{base}?warehouseId"),
            format!("{base}?warehouseId=wh-1&warehouseId=wh-2"),
            format!("{base}?warehouseId=wh-1&%77arehouseId=wh-2"),
            format!("{base}?WarehouseId=wh-1"),
            format!("{base}?warehouseId=wh 1"),
            format!("{base}/overview?warehouseId=wh-1&section=history"),
            base.replacen("/holdings/acme/", "/holdings/other/", 1),
            format!("{base}/bogus?warehouseId=wh-1"),
            format!("{base}/overview/extra?warehouseId=wh-1"),
            format!("{base}/?warehouseId=wh-1"),
            format!("{base}?warehouseId=wh-1&recordSection=overview&section=overview"),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let foreign = entry_for(
            "acme",
            Some(format!("{}?warehouseId=wh-1", base.replacen("/holdings/acme/", "/holdings/other/", 1))),
        );
        assert_eq!(follow(&linked, &foreign), None);
        let moved = entry_for(
            "acme",
            Some("/holdings/acme/@record/inventory-quality/records/stock_position/prod-2/overview?warehouseId=wh-2".to_owned()),
        );
        assert_eq!(
            follow(&linked, &moved),
            Some((
                Screen::StockPosition,
                Some(Link::StockPosition(
                    "wh-2".to_owned(),
                    "prod-2".to_owned(),
                    "overview".to_owned(),
                ))
            ))
        );
        let source = include_str!("supply.rs");
        assert!(source.contains("fn entry_for_holding_stock_position"));
        assert!(source.contains("fn stock_position_warehouse_id"));
        assert!(source.contains("Entry::Link(Link::StockPosition(_, _, _)) => Screen::StockPosition"));
        assert!(source.contains("stock_position_warehouse_id.set(linked_sp_wh.clone())"));
        assert!(source.contains("stock_position_product_id.set(linked_sp_prod.clone())"));
    }

    #[test]
    fn holding_posting_setup_opens_and_fails_closed() {
        for raw in [
            "/holdings/acme/purchasing/setup/posting",
            "/holdings/acme/purchasing/setup",
            "/holdings/acme/@record/purchasing/setup/posting",
            "/holdings/acme/@record/purchasing/setup",
            "/holdings/acme/purchasing/setup/posting?tab=posting",
            "/holdings/acme/purchasing/setup/posting?recordSection=overview",
            "/holdings/acme/purchasing/setup/posting?section=overview#top",
            "/holdings/acme/purchasing/setup?tab=posting#top",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::PostingSetup,
                "{raw}"
            );
        }
        let linked = Entry::PostingSetup;
        assert_eq!(
            follow(&Entry::Nav, &linked),
            Some((Screen::PostingSetup, None))
        );
        assert_eq!(
            follow(&linked, &entry_for("acme", Some("/supply/acme".to_owned()))),
            Some((Screen::Home, None))
        );
        assert!(posting_query_ok("/holdings/acme/purchasing/setup/posting"));
        assert!(posting_query_ok(
            "/holdings/acme/purchasing/setup/posting?tab=posting"
        ));
        for raw in [
            "/holdings/other/purchasing/setup/posting",
            "/holdings/ACME/purchasing/setup/posting",
            "/holdings/other/purchasing/setup",
            "/holdings/acme/purchasing/setup/posting/extra",
            "/holdings/acme/purchasing/setup/posting/",
            "/holdings/acme/purchasing/setup/",
            "/holdings/acme/purchasing/setup/bogus",
            "/holdings/acme/purchasing/setup/posting?section=history",
            "/holdings/acme/purchasing/setup/posting?RECORDSECTION=history",
            "/holdings/acme/purchasing/setup/posting?tab=posting;section=overview",
            "/holdings/acme/purchasing/setup/posting?recordSection=overview&section=overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert!(!posting_query_ok(
            "/holdings/acme/purchasing/setup/posting?RECORDSECTION=history"
        ));
        assert!(!posting_query_ok(
            "/holdings/acme/purchasing/setup/posting?tab=posting;section=history"
        ));
        assert_eq!(
            entry_for(
                "",
                Some("/holdings//purchasing/setup/posting".to_owned())
            ),
            Entry::Unavailable
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/purchasing/setup/posting".to_owned()),
        );
        assert_eq!(follow(&linked, &foreign), None);
        for raw in [
            "/holdings/acme/purchasing/suppliers",
            "/holdings/acme/purchasing/rfqs",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), Entry::Nav, "{raw}");
        }
    }

    #[test]
    fn count_detail_path_section_and_record_scope_close() {
        let linked = Entry::Link(Link::Count("count-1".to_owned(), "overview".to_owned()));
        for raw in [
            "/supply/acme/count/count-1/overview",
            "/supply/acme/count/count-1/overview?recordSection=overview",
            "/supply/acme/count/count-1/overview?section=overview#top",
            "/supply/acme/count/count-1/overview?tab=lines",
            "/supply/acme/count/count-1?recordSection=overview",
            "/holdings/acme/@record/inventory-quality/counts/count-1",
            "/holdings/acme/@record/inventory-quality/counts/count-1/overview",
            "/holdings/acme/@record/inventory-quality/counts/count-1/overview?section=overview#top",
            "/holdings/acme/@record/inventory-quality/counts/count-1?%72ecordSection=overview",
        ] {
            assert_eq!(entry_for("acme", Some(raw.to_owned())), linked, "{raw}");
        }
        assert_eq!(
            follow(&Entry::Nav, &linked.clone()),
            Some((Screen::Count, Some(Link::Count("count-1".to_owned(), "overview".to_owned()))))
        );
        assert_eq!(
            follow(&linked, &entry_for("acme", Some("/supply/acme".to_owned()))),
            Some((Screen::Home, None))
        );
        assert_eq!(
            entry_for("acme", Some("/supply/acme/rfq/rfq-1/overview".to_owned())),
            Entry::Link(Link::Rfq("rfq-1".to_owned(), "overview".to_owned()))
        );
        assert_eq!(
            follow(
                &linked,
                &entry_for("acme", Some("/supply/acme/rfq/rfq-1/overview".to_owned()))
            ),
            Some((
                Screen::Rfq,
                Some(Link::Rfq("rfq-1".to_owned(), "overview".to_owned()))
            ))
        );
        assert_eq!(
            entry_for("acme", Some("/supply/other/rfq/rfq-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("acme", Some("/supply/acme/rfq/rfq-1/bogus".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/holdings/acme/@record/inventory-quality/counts".to_owned())
            ),
            Entry::Nav
        );
        for raw in [
            "/supply/acme/count/count-1/bogus",
            "/supply/acme/count/count-1/Overview",
            "/supply/acme/count/count-1/ overview",
            "/supply/acme/count/count-1/%6fverview",
            "/supply/acme/count/count-1/overview ",
            "/supply/acme/count/count-1/overview/extra",
            "/supply/acme/count//overview",
            "/supply/acme/count/count 1/overview",
            "/supply/acme/count/count-1/overview?section=history",
            "/supply/acme/count/count-1/overview?recordSection=overview&section=overview",
            "/supply/acme/count/count-1/overview?%72ecordSection=%68istory",
            "/supply/other/count/count-1/overview",
            "/supply/ACME/count/count-1/overview",
            "/supply/acme/landed-cost/lc-1/overview",
            "/holdings/acme/@record/inventory-quality/counts/count-1/bogus",
            "/holdings/acme/@record/inventory-quality/counts/count-1/Overview",
            "/holdings/acme/@record/inventory-quality/counts/count-1/overview/extra",
            "/holdings/acme/@record/inventory-quality/counts//overview",
            "/holdings/acme/@record/inventory-quality/counts/count 1",
            "/holdings/acme/@record/inventory-quality/counts/count-1?section=history",
            "/holdings/acme/@record/inventory-quality/counts/count-1/overview?recordSection=overview&%73ection=history",
            "/holdings/other/@record/inventory-quality/counts/count-1/overview",
            "/holdings/ACME/@record/inventory-quality/counts/count-1",
            "/holdings//inventory-quality/counts/count-1",
            "/holdings//@record/inventory-quality/counts/count-1/overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("acme", Some("/supply/acme/rfq/rfq-1/overview".to_owned())),
            Entry::Link(Link::Rfq("rfq-1".to_owned(), "overview".to_owned()))
        );
        assert_eq!(
            entry_for("", Some("/supply//count/count-1/overview".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for("", Some("/supply//count/count-1".to_owned())),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some("/holdings//inventory-quality/counts/count-1".to_owned())
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/supply/acme/count/{}/overview", "x".repeat(201)))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/@record/inventory-quality/counts/{}/overview",
                    "x".repeat(201)
                ))
            ),
            Entry::Unavailable
        );
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/@record/inventory-quality/counts/count-1".to_owned()),
        );
        assert_eq!(foreign, Entry::Unavailable);
        assert_eq!(follow(&linked, &foreign), None);
        let moved = entry_for(
            "acme",
            Some("/holdings/acme/@record/inventory-quality/counts/count-2/overview".to_owned()),
        );
        assert_eq!(
            follow(&linked, &moved),
            Some((Screen::Count, Some(Link::Count("count-2".to_owned(), "overview".to_owned()))))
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
        let sign_in = mount
            .find("sign_in_required(raw.as_deref())")
            .expect("sign-in card");
        assert!(sign_in < tabs);
        assert!(!mount.contains("HttpSupplyPort::new"));
        assert!(!mount.contains("with_context"));
    }

    #[test]
    fn standalone_mount_activates_authenticated_company_selection_on_both_platforms() {
        let source = include_str!("supply.rs");
        let start = source.find("pub fn SupplyStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert!(mount.contains("let selector = crate::select::company_selector();"));
        assert!(!mount.contains("stored_company_selector"));
        assert!(!mount.contains("let selector: Option<String> = None;"));
        let boot = mount.find("standalone_supply_port(&stand, selector").expect("bootstrap");
        let selector_at = mount.find("crate::select::company_selector()").expect("selector");
        assert!(selector_at < boot);
        assert!(source.contains(".with_requested_company(selector)"));
    }

    #[test]
    fn port_key_stable_until_scope_session_context_user_or_slug_changes() {
        let scoped = |company: &str, assignment: &str, revision: u64, version: u64| {
            erpx_client::Context::new(
                company,
                assignment,
                revision,
                version,
                Some("main".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context")
        };
        let context = scoped("co-acme", "as-7", 42, 3);
        let headers = vec![
            ("cookie".to_owned(), "session-secret-a".to_owned()),
            ("host".to_owned(), "acme.example".to_owned()),
        ];
        let first = port_key(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &context,
            Some("u-1"),
        );
        assert_eq!(
            first,
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &context,
                Some("u-1"),
            )
        );
        assert!(!first.contains("session-secret-a"));
        assert_ne!(
            first,
            port_key(
                "http://127.0.0.1:3101",
                "acme",
                &headers,
                &context,
                Some("u-1"),
            )
        );
        assert_ne!(
            first,
            port_key(
                "http://127.0.0.1:3100",
                "north",
                &headers,
                &context,
                Some("u-1"),
            )
        );
        assert_ne!(
            first,
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &context,
                Some("u-2"),
            )
        );
        assert_ne!(
            first,
            port_key("http://127.0.0.1:3100", "acme", &headers, &context, None)
        );
        assert!(!first.contains("u-1x"));
        let rotated = vec![
            ("cookie".to_owned(), "session-secret-b".to_owned()),
            ("host".to_owned(), "acme.example".to_owned()),
        ];
        let rotated_key = port_key(
            "http://127.0.0.1:3100",
            "acme",
            &rotated,
            &context,
            Some("u-1"),
        );
        assert_ne!(first, rotated_key);
        assert!(!rotated_key.contains("session-secret-b"));
        let collide_a = scoped("co-acme-x", "as-7", 42, 3);
        let collide_b = scoped("co-acme", "x-as-7", 42, 3);
        assert_ne!(
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &collide_a,
                Some("u-1"),
            ),
            port_key(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &collide_b,
                Some("u-1"),
            )
        );
        for changed in [
            scoped("co-other", "as-7", 42, 3),
            scoped("co-acme", "as-9", 42, 3),
            scoped("co-acme", "as-7", 43, 3),
            scoped("co-acme", "as-7", 42, 4),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                42,
                3,
                Some("east".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new("co-acme", "as-7", 42, 3, None, Some("ops".to_owned()))
                .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                42,
                3,
                Some("main".to_owned()),
                Some("sales".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new("co-acme", "as-7", 42, 3, Some("main".to_owned()), None)
                .expect("context"),
            context.clone().with_module("supply"),
            context.clone().with_destination("supply"),
            context.clone().with_proof("proof-1"),
        ] {
            assert_ne!(
                first,
                port_key(
                    "http://127.0.0.1:3100",
                    "acme",
                    &headers,
                    &changed,
                    Some("u-1"),
                )
            );
        }
        let source = include_str!("supply.rs");
        let start = source.find("pub fn SupplyStandalone").expect("mount");
        let rest = &source[start..];
        let mount = &rest[..rest.find("#[cfg(test)]").expect("tests")];
        assert!(mount.contains("let key = port_key("));
        assert!(mount.contains("&stand.headers,"));
        assert!(mount.contains("held_user.as_deref()"));
        assert!(mount.contains("crate::select::use_bound_context(&stand)"));
        assert!(mount.contains("crate::select::resolve_context(held_context, fallback, denied)"));
        assert!(mount.contains("current.0 != key || current.1.is_none()"));
        assert_eq!(
            mount
                .matches("standalone_supply_port(&stand, selector, Some(context.clone()))")
                .count(),
            1
        );
        assert!(!mount.contains("use_signal(|| standalone_supply_port"));
        assert!(!mount.contains("fallback.as_ref()"));
        let key_at = mount.find("let key = port_key").expect("port key");
        let memo_at = mount.find("let mut port_memo = use_signal").expect("port memo");
        let signin_at = mount
            .find("sign_in_required(raw.as_deref())")
            .expect("sign in view");
        assert!(key_at < memo_at && signin_at < memo_at);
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
            "fn TransitDispatchView",
            "fn TransitCancelView",
            "fn TransitReceiveView",
            "fn TransitLossView",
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
        assert!(inbox_calls.lock().expect("calls")[0].contains("work-roles/context"));
        assert!(supply_calls.lock().expect("calls").is_empty());
        run_blocking(erpx_supply_product_ui::SupplyPort::list_rfqs(&port)).expect("rfq page");
        assert!(supply_calls.lock().expect("calls")[0].contains("/procurement-rfqs"));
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
    fn stamp_keeps_selected_proof_and_fills_only_a_missing_one() {
        let selected = stamp_with(
            held_context().with_proof("live-proof"),
            Some("stale-global".to_owned()),
        );
        assert_eq!(selected.proof(), Some("live-proof"));
        assert_eq!(selected.module(), Some("supply"));
        assert_eq!(selected.destination(), Some("supply"));
        let filled = stamp_with(held_context(), Some("env-cookie".to_owned()));
        assert_eq!(filled.proof(), Some("env-cookie"));
        assert_eq!(stamp_with(held_context(), None).proof(), None);
    }

    #[test]
    fn resolve_context_prefers_live_and_fails_closed_when_stamps_contest() {
        let live = held_context();
        assert_eq!(resolve_context(None, None, false), Ok(None));
        assert_eq!(
            resolve_context(Some(held_context()), None, false),
            Ok(Some(held_context()))
        );
        assert_eq!(
            resolve_context(None, Some(held_context()), false),
            Ok(Some(held_context()))
        );
        assert_eq!(
            resolve_context(Some(live.clone()), Some(live), false),
            Ok(Some(held_context()))
        );
        for fallback in [
            erpx_client::Context::new("co-other", "as-7", 42, 3, None, None),
            erpx_client::Context::new("co-acme", "as-9", 42, 3, None, None),
            erpx_client::Context::new("co-acme", "as-7", 43, 3, None, None),
            erpx_client::Context::new("co-acme", "as-7", 42, 4, None, None),
        ] {
            assert_eq!(
                resolve_context(Some(held_context()), fallback, false),
                Err(()),
                "contested fallback must fail closed"
            );
        }
        assert_eq!(resolve_context(None, Some(held_context()), true), Err(()));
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

    const BRANCH_CONTEXT_BODY: &str = r#"{"data":{"holdingId":"ho-1","companyId":"co-acme","companySlug":"acme","userId":"us-1","valid":true,"branchSlug":null,"departmentSlug":null,"expiresAt":1893456000000,"options":[{"id":"as-7","version":3,"role":"supply_clerk","companyId":"co-acme","branchId":null,"modules":["supply"],"scopeKind":"branch","scopeNodeId":null,"label":"Supply","validUntil":1893456000000,"branchSlug":"bangkok","departmentSlug":null}],"selection":{"assignmentId":"as-7","assignmentVersion":3,"revision":42,"expiresAt":1893456000000},"context":{"iam":{"roleRevision":9,"identityVersion":4,"permissions":["supply.read"],"grantablePermissions":[],"principalId":"pr-1","personId":null,"personUserIds":[]},"modules":["supply"],"beta":false,"expiresAt":1893456000000,"sections":[{"id":"supply","label":"Supply","permission":"supply.read"}]}}}"#;

    const UNASSIGNED_CONTEXT_BODY: &str = r#"{"data":{"holdingId":"ho-1","companyId":"co-acme","companySlug":"acme","userId":"us-1","valid":true,"branchSlug":null,"departmentSlug":null,"expiresAt":1893456000000,"options":[{"id":"as-7","version":3,"role":"supply_clerk","companyId":"co-acme","branchId":null,"modules":["supply"],"scopeKind":"branch","scopeNodeId":null,"label":"Supply","validUntil":1893456000000,"branchSlug":"bangkok","departmentSlug":null}],"selection":null,"context":null}}"#;

    #[test]
    fn bootstrapped_supply_port_denies_when_live_session_has_no_assignment() {
        let (port, _inbox_calls, supply_calls, _supply_headers) =
            supply_port_with(vec![ok_response(UNASSIGNED_CONTEXT_BODY)], Some(held_context()));
        assert!(port.is_none());
        assert!(supply_calls.lock().expect("calls").is_empty());
    }

    #[test]
    fn bootstrapped_supply_port_stamps_live_branch_before_its_first_fetch() {
        let (port, _inbox_calls, supply_calls, supply_headers) =
            supply_port_with(vec![ok_response(BRANCH_CONTEXT_BODY)], None);
        let Some(port) = port else {
            panic!("branch-scoped live context must open the supply gate");
        };
        assert!(supply_calls.lock().expect("calls").is_empty());
        run_blocking(erpx_supply_product_ui::SupplyPort::list_rfqs(&port)).expect("rfq page");
        let sent = supply_headers.lock().expect("headers");
        let sent_branch = sent[0]
            .iter()
            .find(|(seen, _)| seen == "x-erpx-workspace-branch")
            .map(|(_, value)| value.as_str());
        assert_eq!(sent_branch, Some("bangkok"));
    }

    #[test]
    fn bootstrapped_supply_port_denies_when_fallback_branch_contests_live_branch() {
        let fallback = erpx_client::Context::new(
            "co-acme",
            "as-7",
            42,
            3,
            Some("east".to_owned()),
            None,
        )
        .expect("context");
        let (port, _inbox_calls, supply_calls, _supply_headers) =
            supply_port_with(vec![ok_response(BRANCH_CONTEXT_BODY)], Some(fallback));
        assert!(port.is_none());
        assert!(supply_calls.lock().expect("calls").is_empty());
    }

    #[test]
    fn launcher_covers_every_shell_supply_screen_including_transit_writes() {
        let source = include_str!("supply.rs");
        for shared in [
            "BillCaptureJourney(port.0",
            "TransitDispatchJourney(port.0",
            "TransitCancelJourney(port.0",
            "TransitReceiveJourney(port.0",
            "TransitLossDecideJourney(port.0",
            "get_transit_detail(&want)",
            "transit_pending_losses(detail)",
            "Screen::BillCapture",
            "Screen::TransitDispatch",
            "Screen::TransitCancel",
            "Screen::TransitReceive",
            "Screen::TransitLoss",
        ] {
            assert!(source.contains(shared), "missing shared Shell route {shared}");
        }
        assert_eq!(Screen::all().len(), 51);
    }

    #[test]
    fn shared_route_tick_hook_replaces_local_popstate_watch_before_gate() {
        let source = include_str!("supply.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(!production.contains("watch_popstate"));
        assert!(!production.contains("add_event_listener_with_callback"));
        let start = source.find("pub fn SupplyStandalone").expect("mount");
        let mount = &source[start..tests_at];
        let hook_at = mount
            .find("crate::select::use_route_tick()")
            .expect("shared route tick hook");
        let gate_at = mount
            .find("sign_in_required(raw.as_deref())")
            .expect("gate");
        let entry_at = mount
            .find("entry_for(&stand.slug, raw_route(&stand.slug))")
            .expect("entry");
        assert!(hook_at < gate_at && gate_at < entry_at);
        assert_eq!(mount.matches("crate::select::use_route_tick()").count(), 1);
        assert!(mount.contains("let _seen_route = route_tick;"));
        assert!(!mount.contains("route_tick.read()"));
        let first = entry_for("acme", Some("/supply/acme/rfq/rfq-1".to_owned()));
        assert_eq!(follow(&first, &first), None);
        let foreign = entry_for("acme", Some("/supply/other/rfq/rfq-1".to_owned()));
        assert_eq!(follow(&first, &foreign), None);
        let moved = entry_for("acme", Some("/supply/acme/rfq/rfq-2".to_owned()));
        assert_eq!(
            follow(&first, &moved),
            Some((Screen::Rfq, Some(Link::Rfq("rfq-2".to_owned(), "overview".to_owned()))))
        );
        assert_eq!(
            follow(&moved, &entry_for("acme", Some("/supply/acme".to_owned()))),
            Some((Screen::Home, None))
        );
        for (path, screen, link) in [
            (
                "/supply/acme/bill/bill-1",
                Screen::Bill,
                Link::Bill("bill-1".to_owned(), "overview".to_owned()),
            ),
            (
                "/supply/acme/transfer/transfer-1",
                Screen::Transfer,
                Link::Transfer("transfer-1".to_owned()),
            ),
            (
                "/supply/acme/count/count-1",
                Screen::Count,
                Link::Count("count-1".to_owned(), "overview".to_owned()),
            ),
        ] {
            let next = entry_for("acme", Some(path.to_owned()));
            assert_eq!(follow(&Entry::Nav, &next), Some((screen, Some(link))));
        }
    }

    #[test]
    fn choose_work_role_deep_link_validates_company_and_slug_before_reads() {
        let next = "%2Fholdings%2Facme%2Finventory-quality";
        let role = Entry::Link(Link::RoleChoice(RoleEntry {
            company: "co-acme".to_owned(),
            next: "/holdings/acme/inventory-quality".to_owned(),
            changed: false,
        }));
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/choose-work-role?companyId=co-acme&next={next}"))
            ),
            role.clone()
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/holdings/acme/choose-work-role?companyId=co-acme&next={next}&notice=access-changed"
                ))
            ),
            Entry::Link(Link::RoleChoice(RoleEntry {
                company: "co-acme".to_owned(),
                next: "/holdings/acme/inventory-quality".to_owned(),
                changed: true,
            }))
        );
        assert_eq!(
            entry_for(
                "northstar",
                Some(
                    "/choose-work-role?companyId=co-northstar&next=%2Fholdings%2Fnorthstar%2Fhome"
                        .to_owned()
                )
            ),
            Entry::Link(Link::RoleChoice(RoleEntry {
                company: "co-northstar".to_owned(),
                next: "/holdings/northstar/home".to_owned(),
                changed: false,
            }))
        );
        for raw in [
            "/choose-work-role".to_owned(),
            "/choose-work-role?companyId=co-acme".to_owned(),
            "/choose-work-role?next=%2Fholdings%2Facme%2Fhome".to_owned(),
            format!("/choose-work-role?companyId=co-acme&next={next}&extra=1#frag"),
            format!("/choose-work-role/extra?companyId=co-acme&next={next}"),
            "/choose-work-role?companyId=co-acme&next=%2Fholdings%2Fother%2Fhome".to_owned(),
            "/choose-work-role?companyId=co%20acme&next=%2Fholdings%2Facme%2Fhome".to_owned(),
            "/choose-work-role?companyId=co-acme&next=%2Fchoose-work-role".to_owned(),
            "/holdings/other/choose-work-role?companyId=co-acme&next=%2Fholdings%2Fother%2Fhome"
                .to_owned(),
            format!("/holdings/acme/choose-work-role/extra?companyId=co-acme&next={next}"),
            "/holdings/acme/choose-work-role".to_owned(),
            format!("/holdings/%61cme/choose-work-role?companyId=co-acme&next={next}"),
            format!("/supply/acme/choose-work-role?companyId=co-acme&next={next}"),
        ] {
            let expected = if raw.contains("extra=1") {
                role.clone()
            } else {
                Entry::Unavailable
            };
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                expected,
                "foreign or malformed work role link must fail closed: {raw}"
            );
        }
        assert_eq!(
            entry_for(
                "acme",
                Some(
                    "/choose-work-role?companyId=co-northstar&next=%2Fholdings%2Fnorthstar%2Fhome"
                        .to_owned()
                )
            ),
            Entry::Unavailable
        );
        assert_eq!(
            entry_for(
                "",
                Some(format!("/choose-work-role?companyId=co-acme&next={next}"))
            ),
            Entry::Unavailable
        );
        assert_eq!(
            follow(&Entry::Nav, &role),
            Some((
                Screen::RoleChoice,
                Some(Link::RoleChoice(RoleEntry {
                    company: "co-acme".to_owned(),
                    next: "/holdings/acme/inventory-quality".to_owned(),
                    changed: false,
                }))
            ))
        );
        assert_eq!(follow(&role, &role), None);
        let foreign = entry_for(
            "acme",
            Some("/holdings/other/choose-work-role?companyId=co-acme".to_owned()),
        );
        assert_eq!(follow(&role, &foreign), None);
        assert_eq!(
            follow(&role, &entry_for("acme", Some("/supply/acme".to_owned()))),
            Some((Screen::Home, None))
        );
        assert!(!Screen::all().contains(&Screen::RoleChoice));
        assert_eq!(Screen::RoleChoice.key(), "sup-role-choice");
        assert_eq!(Screen::RoleChoice.label(), "Work role");
        let option = crate::role_choice::RoleOption {
            id: "as-1".to_owned(),
            version: 2,
            label: "Owner".to_owned(),
            href: "/holdings/acme/home".to_owned(),
        };
        assert_ne!(
            role_row_key("co-acme", &option),
            role_row_key("co-other", &option)
        );
        let source = include_str!("supply.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("role_query(&format!(\"?{query}\"))"));
        assert!(production.contains("next_slug.as_deref() != Some(slug)"));
        let start = source.find("pub fn SupplyStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert!(mount.contains("role.company == context.company()"));
        assert!(mount.contains("RoleChoiceView"));
        assert!(mount.contains("HttpRolePort::new"));
        assert!(!mount.contains(".unwrap()"));
        assert!(!mount.contains(".expect("));
        let gate_at = mount.find("Gate::Open").expect("gate");
        let role_at = mount
            .find("role.company == context.company()")
            .expect("role gate");
        assert!(gate_at < role_at);
    }

    #[test]
    fn first_use_target_preserves_holdings_deep_link_and_chooser_company() {
        assert_eq!(
            first_use_target(
                "acme",
                Some("/holdings/acme/purchasing/rfqs/rfq-1"),
                None,
            ),
            Some(("/holdings/acme/purchasing/rfqs/rfq-1".to_owned(), None, false))
        );
        assert_eq!(
            first_use_target(
                "acme",
                Some("/holdings/acme/inventory-quality/stock"),
                Some("co-acme".to_owned()),
            ),
            Some((
                "/holdings/acme/inventory-quality/stock".to_owned(),
                Some("co-acme".to_owned()),
                false,
            ))
        );
        assert_eq!(
            first_use_target("acme", Some("/holdings/acme/home"), None),
            Some(("/holdings/acme/home".to_owned(), None, false))
        );
        assert_eq!(
            first_use_target("acme", Some("/blitz/holdings/acme/home"), None),
            Some(("/blitz/holdings/acme/home".to_owned(), None, false))
        );
        assert_eq!(
            first_use_target(
                "acme",
                Some("/dom/holdings/acme/purchasing/rfqs/rfq-1"),
                None,
            ),
            Some((
                "/dom/holdings/acme/purchasing/rfqs/rfq-1".to_owned(),
                None,
                false
            ))
        );
        assert_eq!(
            first_use_target(
                "acme",
                Some("/blitz/holdings/acme/purchasing/requisitions/req-1/progress"),
                None,
            ),
            Some((
                "/blitz/holdings/acme/purchasing/requisitions/req-1/progress".to_owned(),
                None,
                false
            ))
        );
        assert_eq!(
            first_use_target(
                "acme",
                Some("/dom/holdings/acme/purchasing/requisitions/req-1/progress"),
                None,
            ),
            Some((
                "/dom/holdings/acme/purchasing/requisitions/req-1/progress".to_owned(),
                None,
                false
            ))
        );
        assert_eq!(
            first_use_target(
                "acme",
                Some(
                    "/choose-work-role?companyId=co-acme&next=%2Fholdings%2Facme%2Fpurchasing%2Frfqs%2Frfq-1"
                ),
                None,
            ),
            Some((
                "/holdings/acme/purchasing/rfqs/rfq-1".to_owned(),
                Some("co-acme".to_owned()),
                true,
            ))
        );
        assert_eq!(
            first_use_target(
                "acme",
                Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome"),
                None,
            ),
            Some((
                "/holdings/acme/home".to_owned(),
                Some("co-acme".to_owned()),
                true,
            ))
        );
        assert_eq!(
            first_use_target(
                "acme",
                Some(
                    "/choose-work-role?companyId=co-acme&next=%2Fblitz%2Fholdings%2Facme%2Fpurchasing%2Frequisitions%2Freq-1%2Fprogress"
                ),
                None,
            ),
            Some((
                "/blitz/holdings/acme/purchasing/requisitions/req-1/progress".to_owned(),
                Some("co-acme".to_owned()),
                true,
            ))
        );
        assert_eq!(
            first_use_target(
                "acme",
                Some(
                    "/launch?companyId=co-acme&next=%2Fdom%2Fholdings%2Facme%2Fpurchasing%2Frfqs%2Frfq-1"
                ),
                None,
            ),
            Some((
                "/dom/holdings/acme/purchasing/rfqs/rfq-1".to_owned(),
                Some("co-acme".to_owned()),
                true,
            ))
        );
        for raw in [
            "/supply/acme/rfq/rfq-1",
            "/holdings/other/purchasing/rfqs/rfq-1",
            "/holdings/acme/choose-work-role/extra",
            "/holdings/acme/does-not-exist",
            "/holdings/acme/inventory-quality/does-not-exist",
            "/holdings/acme/purchasing/does-not-exist",
            "/choose-work-role?companyId=co-acme&next=%2Fholdings%2Facme%2Fdoes-not-exist",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fdoes-not-exist",
            "/blitz/holdings/other/home",
            "/dom/holdings/other/purchasing/rfqs/rfq-1",
            "/blitz/holdings/other/purchasing/requisitions/req-1/progress",
            "/dom/holdings/other/purchasing/requisitions/req-1/progress",
            "/blitz/blitz/holdings/acme/home",
            "/dom/dom/holdings/acme/purchasing/rfqs/rfq-1",
            "/blitz/dom/holdings/acme/purchasing/requisitions/req-1/progress",
            "/dom/blitz/holdings/acme/purchasing/requisitions/req-1/progress",
        ] {
            assert_eq!(
                first_use_target("acme", Some(raw), None),
                None,
                "unsupported first-use return must fail closed: {raw}"
            );
        }
        assert_eq!(first_use_target("", Some("/holdings/acme/home"), None), None);
        assert_eq!(first_use_target("acme", None, None), None);
    }

    #[test]
    fn first_use_company_requires_membership_for_explicit_hint() {
        let one = first_use_companies(
            r#"{"data":{"companies":[{"id":"co-acme","slug":"acme","name":"Acme"}]}}"#,
        )
        .expect("companies");
        assert_eq!(one, vec!["co-acme".to_owned()]);
        assert_eq!(
            first_use_company(&one, None, false),
            Some("co-acme".to_owned())
        );
        assert_eq!(
            first_use_company(&one, Some("co-other"), false),
            Some("co-acme".to_owned())
        );
        assert_eq!(first_use_company(&one, Some("co-other"), true), None);
        assert_eq!(first_use_company(&one, None, true), None);
        assert_eq!(
            first_use_company(&one, Some("co-acme"), true),
            Some("co-acme".to_owned())
        );
        assert_eq!(first_use_company(&one, Some("co acme"), true), None);
        let two = first_use_companies(
            r#"{"data":{"companies":[{"id":"co-acme"},{"id":"co-northstar"},{"id":"co-acme"}]}}"#,
        )
        .expect("companies");
        assert_eq!(two.len(), 2);
        assert_eq!(first_use_company(&two, None, false), None);
        assert_eq!(
            first_use_company(&two, Some("co-northstar"), false),
            Some("co-northstar".to_owned())
        );
        assert_eq!(
            first_use_company(&two, Some("co-northstar"), true),
            Some("co-northstar".to_owned())
        );
        assert_eq!(first_use_company(&two, Some("co-other"), true), None);
        assert_eq!(first_use_company(&[], Some("co-acme"), false), None);
        assert_eq!(first_use_company(&[], Some("co-acme"), true), None);
        assert_eq!(
            first_use_companies(r#"{"data":{"companies":[{"id":"co acme"}]}}"#),
            Err(FirstUseFail::Other)
        );
        assert_eq!(
            first_use_companies(r#"{"data":{}}"#),
            Err(FirstUseFail::Other)
        );
        let source = include_str!("supply.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        let shared = include_str!("role_choice.rs");
        assert!(shared.contains("work-roles/companies"));
        assert!(shared.contains("fn first_use_company_remote"));
        assert!(production.contains("first_use_company_remote(&transport, &base, &slug, &headers, hint.as_deref(), explicit)"));
        assert!(!production.contains("fn first_use_companies"));
        assert!(production.contains("first_use_or_sign_in(&stand, raw.clone(), hint)"));
        assert!(production.contains("fn first_use_supported(slug: &str, raw: &str) -> bool"));
        let start = source.find("pub fn SupplyStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert!(mount.contains("first_use_or_sign_in(&stand, raw.clone(), hint)"));
        assert!(!mount.contains("fallback.as_ref()"));
    }

    #[test]
    fn launch_selection_rejects_revoked_list_with_matching_option() {
        let option = crate::role_choice::RoleOption {
            id: "as-1".to_owned(),
            version: 2,
            label: "Owner".to_owned(),
            href: "/holdings/acme/home".to_owned(),
        };
        let list = |valid: bool| crate::role_choice::RoleList {
            options: vec![option.clone()],
            revision: 1,
            selected: Some("as-1".to_owned()),
            selected_version: 2,
            valid,
            company: "co-acme".to_owned(),
        };
        assert!(super::launch_selection_valid(&list(true), "co-acme"));
        let revoked = list(false);
        assert!(crate::role_choice::roles_revoked(&revoked, "co-acme"));
        assert!(!super::launch_selection_valid(&revoked, "co-acme"));
    }

    fn access_list(
        valid: bool,
        company: &str,
        selected: Option<(&str, i64)>,
    ) -> crate::role_choice::RoleList {
        crate::role_choice::RoleList {
            options: vec![crate::role_choice::RoleOption {
                id: "as-1".to_owned(),
                version: 2,
                label: "Manager".to_owned(),
                href: "/holdings/acme/home".to_owned(),
            }],
            revision: if selected.is_some() { 7 } else { 0 },
            selected: selected.map(|(id, _)| id.to_owned()),
            selected_version: selected.map(|(_, version)| version).unwrap_or(0),
            valid,
            company: company.to_owned(),
        }
    }

    fn access_tag() -> AccessTag {
        AccessTag {
            epoch: 3,
            company: "co-acme".to_owned(),
            stamp: "stamp-1".to_owned(),
        }
    }

    fn access_got(
        result: Result<crate::role_choice::RoleList, crate::role_choice::RoleError>,
    ) -> Option<Option<AccessResult>> {
        Some(Some(AccessResult {
            tag: access_tag(),
            result,
        }))
    }

    #[test]
    fn business_screens_require_live_tagged_selection_gate() {
        for screen in [Screen::Home, Screen::Rfq, Screen::Bill, Screen::StockPosition] {
            assert!(gated_screen(screen), "{screen:?}");
        }
        assert!(!gated_screen(Screen::RoleChoice));
        assert!(!gated_screen(Screen::Launch));

        let tag = access_tag();
        let live = access_list(true, "co-acme", Some(("as-1", 2)));
        assert_eq!(
            access_gate(&access_got(Ok(live.clone())), &tag, true),
            AccessGate::Live
        );
        assert_eq!(
            access_gate(&access_got(Ok(live)), &tag, false),
            AccessGate::Live
        );
        assert_eq!(access_gate(&None, &tag, true), AccessGate::Checking);
        assert_eq!(
            access_gate(&Some(None), &tag, true),
            AccessGate::Checking
        );
        assert_eq!(access_gate(&None, &tag, false), AccessGate::Live);

        let stale_epoch = Some(Some(AccessResult {
            tag: AccessTag {
                epoch: 2,
                company: "co-acme".to_owned(),
                stamp: "stamp-1".to_owned(),
            },
            result: Ok(access_list(true, "co-acme", Some(("as-1", 2)))),
        }));
        assert_eq!(
            access_gate(&stale_epoch, &tag, true),
            AccessGate::Checking
        );
        let stale_stamp = Some(Some(AccessResult {
            tag: AccessTag {
                epoch: 3,
                company: "co-acme".to_owned(),
                stamp: "stamp-0".to_owned(),
            },
            result: Ok(access_list(true, "co-acme", Some(("as-1", 2)))),
        }));
        assert_eq!(
            access_gate(&stale_stamp, &tag, true),
            AccessGate::Checking
        );

        let revoked = access_list(false, "co-acme", Some(("as-1", 2)));
        let revoked_got = access_got(Ok(revoked));
        assert_eq!(
            access_gate(&revoked_got, &tag, true),
            AccessGate::Revoked
        );
        assert!(access_clears(&revoked_got, &tag, true));
        assert_eq!(
            access_gate(
                &access_got(Ok(access_list(true, "co-other", Some(("as-1", 2))))),
                &tag,
                true,
            ),
            AccessGate::Revoked
        );
        assert_eq!(
            access_gate(
                &access_got(Ok(access_list(true, "co-acme", Some(("as-9", 1))))),
                &tag,
                true,
            ),
            AccessGate::Revoked
        );
        assert_eq!(
            access_gate(
                &access_got(Ok(access_list(true, "co-acme", None))),
                &tag,
                true,
            ),
            AccessGate::Revoked
        );
        assert_eq!(
            access_gate(
                &access_got(Err(crate::role_choice::RoleError::Unauthenticated(
                    "expired".to_owned()
                ))),
                &tag,
                true,
            ),
            AccessGate::Revoked
        );
        let unavailable = access_got(Err(crate::role_choice::RoleError::Transport(
            "offline".to_owned(),
        )));
        assert_eq!(
            access_gate(&unavailable, &tag, true),
            AccessGate::Unavailable
        );
        assert!(!access_clears(&unavailable, &tag, true));
    }

    #[test]
    fn genuine_unselected_deep_link_routes_to_chooser_without_clearing() {
        let tag = access_tag();
        let got = access_got(Ok(access_list(false, "co-acme", None)));
        assert_eq!(
            access_gate(&got, &tag, gated_screen(Screen::Rfq)),
            AccessGate::Unselected
        );
        assert!(!access_clears(&got, &tag, true));

        let mut empty = access_list(false, "co-acme", None);
        empty.options.clear();
        assert_eq!(
            access_gate(&access_got(Ok(empty)), &tag, true),
            AccessGate::Revoked
        );
        let mut expired = access_list(false, "co-acme", None);
        expired.revision = 7;
        assert_eq!(
            access_gate(&access_got(Ok(expired)), &tag, true),
            AccessGate::Revoked
        );
        let mut stamped = access_list(false, "co-acme", None);
        stamped.selected_version = 2;
        assert_eq!(
            access_gate(&access_got(Ok(stamped)), &tag, true),
            AccessGate::Revoked
        );
    }

    #[test]
    fn confirm_uses_validated_store_and_mount_gates_business_screens() {
        let source = include_str!("supply.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("select_and_store_validated(&*confirm_port, &confirm_company, &picked)"));
        assert!(production.contains("landing_path(&confirm_company, &confirm_next, &selected.href)"));
        assert!(!production.contains("confirm_port.select("));
        assert!(production.contains("first_use_unselected(list, company)"));
        assert!(production.contains("selected_still_valid(list, company)"));
        let start = source.find("pub fn SupplyStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert!(mount.contains("gated_screen(*screen.read())"));
        assert!(mount.contains("AccessGate::Revoked => rsx! {"));
        assert!(mount.contains("AccessGate::Unselected => rsx! {"));
        assert!(mount.contains("AccessGate::Checking => rsx! {"));
        assert!(mount.contains("AccessGate::Unavailable => rsx! {"));
        assert!(mount.contains("AccessGate::Live => body"));
        assert!(!mount.contains(".unwrap()"));
        assert!(!mount.contains(".expect("));
    }

    #[test]
    fn launch_deep_link_validates_company_slug_and_safe_next() {
        let next = "%2Fholdings%2Facme%2Fpurchasing%2Frfqs%2Frfq-1";
        let launch = Entry::Link(Link::Launch(RoleEntry {
            company: "co-acme".to_owned(),
            next: "/holdings/acme/purchasing/rfqs/rfq-1".to_owned(),
            changed: false,
        }));
        assert_eq!(
            entry_for("acme", Some(format!("/launch?companyId=co-acme&next={next}"))),
            launch.clone()
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!("/holdings/acme/launch?companyId=co-acme&next={next}"))
            ),
            launch.clone()
        );
        assert_eq!(
            entry_for(
                "acme",
                Some(format!(
                    "/launch?companyId=co-acme&next={next}&notice=access-changed"
                ))
            ),
            Entry::Link(Link::Launch(RoleEntry {
                company: "co-acme".to_owned(),
                next: "/holdings/acme/purchasing/rfqs/rfq-1".to_owned(),
                changed: true,
            }))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Flaunch".to_owned())
            ),
            Entry::Link(Link::Launch(RoleEntry {
                company: "co-acme".to_owned(),
                next: "/holdings/acme/home".to_owned(),
                changed: false,
            }))
        );
        for raw in [
            "/launch".to_owned(),
            "/launch?companyId=co-acme".to_owned(),
            "/launch?next=%2Fholdings%2Facme%2Fhome".to_owned(),
            format!("/launch/extra?companyId=co-acme&next={next}"),
            "/launch?companyId=co-acme&next=%2Fholdings%2Fother%2Fhome".to_owned(),
            "/launch?companyId=co%20acme&next=%2Fholdings%2Facme%2Fhome".to_owned(),
            "/launch?companyId=co-acme&next=https%3A%2F%2Fevil.example%2Fhome".to_owned(),
            "/launch?companyId=co-acme&next=%2F%2Fevil.example%2Fhome".to_owned(),
            "/holdings/other/launch?companyId=co-acme&next=%2Fholdings%2Fother%2Fhome"
                .to_owned(),
            format!("/holdings/acme/launch/extra?companyId=co-acme&next={next}"),
            format!("/holdings/%61cme/launch?companyId=co-acme&next={next}"),
            format!("/supply/acme/launch?companyId=co-acme&next={next}"),
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.clone())),
                Entry::Unavailable,
                "foreign or malformed launch link must fail closed: {raw}"
            );
        }
        assert_eq!(
            entry_for("", Some(format!("/launch?companyId=co-acme&next={next}"))),
            Entry::Unavailable
        );
        assert_eq!(
            follow(&Entry::Nav, &launch),
            Some((
                Screen::Launch,
                Some(Link::Launch(RoleEntry {
                    company: "co-acme".to_owned(),
                    next: "/holdings/acme/purchasing/rfqs/rfq-1".to_owned(),
                    changed: false,
                }))
            ))
        );
        assert_eq!(follow(&launch, &launch), None);
        assert_eq!(
            follow(&launch, &entry_for("acme", Some("/supply/acme".to_owned()))),
            Some((Screen::Home, None))
        );
        assert!(!Screen::all().contains(&Screen::Launch));
        assert_eq!(Screen::Launch.key(), "sup-launch");
        assert_eq!(Screen::Launch.label(), "Launch");
        let role = RoleEntry {
            company: "co-acme".to_owned(),
            next: "/holdings/acme/home".to_owned(),
            changed: false,
        };
        assert_ne!(launch_key("port", &role), launch_key("other-port", &role));
        assert_ne!(launch_key("port", &role), role_choice_key("port", &role));
        let source = include_str!("supply.rs");
        let tests_at = source.find("#[cfg(test)]").expect("tests");
        let production = &source[..tests_at];
        assert!(production.contains("fn launch_entry_for(slug: &str, query: Option<&str>) -> Entry"));
        assert!(production.contains("fn LaunchView"));
        assert!(production.contains("launch_selection_valid(list, &company)"));
        let start = source.find("pub fn SupplyStandalone").expect("mount");
        let mount = &source[start..tests_at];
        assert!(mount.contains("launch.company == context.company()"));
        assert!(mount.contains("LaunchView"));
        assert!(mount.contains("HttpRolePort::new"));
        assert!(!mount.contains(".unwrap()"));
        assert!(!mount.contains(".expect("));
        let gate_at = mount.find("Gate::Open").expect("gate");
        let launch_at = mount
            .find("launch.company == context.company()")
            .expect("launch gate");
        assert!(gate_at < launch_at);
    }

    #[test]
    fn standalone_section_route_opens_inventory_home_behind_existing_gates() {
        let route = crate::select::section_route(crate::select::Product::Supply, "inventory");
        assert_eq!(route.as_deref(), Some("/?product=inventory"));
        assert_eq!(
            super::entry_for("acme", route.clone()),
            super::Entry::InventoryQualityHome
        );
        assert_eq!(
            super::follow(
                &super::Entry::Nav,
                &super::entry_for("acme", route.clone())
            ),
            Some((super::Screen::InventoryQualityHome, None))
        );
        assert_eq!(super::entry_for("", route), super::Entry::Nav);
        assert_eq!(
            crate::select::section_route(crate::select::Product::Supply, "procurement"),
            None
        );
        assert_eq!(
            super::entry_for("acme", Some("/?product=procurement".to_owned())),
            super::Entry::Nav
        );
        let source = include_str!("supply.rs");
        assert!(source.contains("standalone_section_route(crate::select::Product::Supply)"));
    }

    #[test]
    fn standalone_stock_list_and_movement_record_open_and_fail_closed() {
        let stock = entry_for("acme", Some("/supply/acme/stock".to_owned()));
        assert_eq!(stock, Entry::Stock);
        assert_eq!(
            follow(&Entry::Nav, &stock),
            Some((Screen::Stock, None))
        );
        assert_eq!(
            entry_for(
                "acme",
                Some("/supply/acme/stock?recordSection=overview#top".to_owned())
            ),
            Entry::Stock
        );
        let movement = entry_for("acme", Some("/supply/acme/movement/move-1".to_owned()));
        assert_eq!(movement, Entry::Link(Link::Movement("move-1".to_owned())));
        assert_eq!(
            follow(&Entry::Nav, &movement),
            Some((
                Screen::InventoryMovement,
                Some(Link::Movement("move-1".to_owned()))
            ))
        );
        for raw in [
            "/supply/acme/movement/move-1/overview",
            "/supply/acme/movement/move-1?recordSection=overview",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Link(Link::Movement("move-1".to_owned())),
                "{raw}"
            );
        }
        for raw in [
            "/supply/other/stock",
            "/supply/acme/stock?recordSection=history",
            "/supply/acme/stock/extra",
            "/supply/acme/movement/move-1/bogus",
            "/supply/acme/movement/move-1?section=history",
            "/supply/acme/movement/has space",
            "/supply/other/movement/move-1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("", Some("/supply/acme/stock".to_owned())),
            Entry::Unavailable
        );
        let source = include_str!("supply.rs");
        assert!(source.contains("Entry::Link(Link::Movement(id.to_owned()))"));
        assert!(source.contains("ERPX_SUPPLY_MOVEMENT_ID"));
        assert!(source.contains("StockMovementJourney(port.0)"));
        assert!(source.contains("MovementRecord(port.0, slug, id)"));
    }

    #[test]
    fn standalone_rfq_and_supplier_bill_lists_open_and_fail_closed() {
        let rfqs = entry_for("acme", Some("/supply/acme/rfqs".to_owned()));
        assert_eq!(rfqs, Entry::Rfqs);
        assert_eq!(follow(&Entry::Nav, &rfqs), Some((Screen::Rfqs, None)));
        let bills = entry_for("acme", Some("/supply/acme/bills".to_owned()));
        assert_eq!(bills, Entry::Bills);
        assert_eq!(follow(&Entry::Nav, &bills), Some((Screen::Bills, None)));
        for raw in [
            "/supply/other/rfqs",
            "/supply/other/bills",
            "/supply/acme/rfqs/extra",
            "/supply/acme/bills/bill-1",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        assert_eq!(
            entry_for("", Some("/supply/acme/bills".to_owned())),
            Entry::Unavailable
        );
        let source = include_str!("supply.rs");
        assert!(source.contains("\"rfqs\" => Entry::Rfqs"));
        assert!(source.contains("\"bills\" => Entry::Bills"));
        assert!(source.contains("Entry::Rfqs => Some((Screen::Rfqs, None))"));
        assert!(source.contains("Entry::Rfqs => Screen::Rfqs"));
        assert!(source.contains("RfqList(port.0, slug)"));
        assert!(source.contains("BillList(port.0, slug)"));
    }

    #[test]
    fn standalone_quality_landed_cost_and_posting_setup_open_and_fail_closed() {
        let quality = entry_for("acme", Some("/supply/acme/quality".to_owned()));
        assert_eq!(quality, Entry::Quality);
        assert_eq!(
            follow(&Entry::Nav, &quality),
            Some((Screen::Quality, None))
        );
        let hold = entry_for("acme", Some("/supply/acme/quality/hold-1".to_owned()));
        assert_eq!(hold, Entry::Link(Link::QualityHold("hold-1".to_owned())));
        assert_eq!(
            follow(&Entry::Nav, &hold),
            Some((
                Screen::QualityHold,
                Some(Link::QualityHold("hold-1".to_owned()))
            ))
        );
        let landed = entry_for("acme", Some("/supply/acme/landed-costs".to_owned()));
        assert_eq!(landed, Entry::LandedCosts);
        assert_eq!(
            follow(&Entry::Nav, &landed),
            Some((Screen::LandedCosts, None))
        );
        for raw in [
            "/supply/acme/posting-setup",
            "/supply/acme/posting-setup/posting",
        ] {
            let posting = entry_for("acme", Some(raw.to_owned()));
            assert_eq!(posting, Entry::PostingSetup, "{raw}");
            assert_eq!(
                follow(&Entry::Nav, &posting),
                Some((Screen::PostingSetup, None)),
                "{raw}"
            );
        }
        for raw in [
            "/supply/other/quality",
            "/supply/other/landed-costs",
            "/supply/other/posting-setup",
            "/supply/acme/posting-setup/bogus",
            "/supply/acme/posting-setup/posting/extra",
            "/supply/acme/quality/hold-1/extra",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let source = include_str!("supply.rs");
        assert!(source.contains("QualityHoldList(port.0, slug)"));
        assert!(source.contains("LandedCostList(port.0, slug)"));
        assert!(source.contains("PostingSetupPage(port.0, slug)"));
        assert!(source.contains("\"quality\" => Entry::Quality"));
        assert!(source.contains("\"landed-costs\" => Entry::LandedCosts"));
        assert!(source.contains("Entry::LandedCosts => Screen::LandedCosts"));
        assert!(source.contains("Entry::PostingSetup => Screen::PostingSetup"));
    }

    #[test]
    fn standalone_supplier_list_and_record_open_and_fail_closed() {
        let suppliers = entry_for("acme", Some("/supply/acme/suppliers".to_owned()));
        assert_eq!(suppliers, Entry::Suppliers);
        assert_eq!(
            follow(&Entry::Nav, &suppliers),
            Some((Screen::Suppliers, None))
        );
        let supplier = entry_for("acme", Some("/supply/acme/supplier/sup-1".to_owned()));
        assert_eq!(supplier, Entry::Link(Link::Supplier("sup-1".to_owned())));
        assert_eq!(
            follow(&Entry::Nav, &supplier),
            Some((
                Screen::Supplier,
                Some(Link::Supplier("sup-1".to_owned()))
            ))
        );
        for raw in [
            "/supply/other/suppliers",
            "/supply/other/supplier/sup-1",
            "/supply/acme/suppliers/sup-1",
            "/supply/acme/supplier/sup-1/overview",
            "/supply/acme/supplier/has space",
        ] {
            assert_eq!(
                entry_for("acme", Some(raw.to_owned())),
                Entry::Unavailable,
                "{raw}"
            );
        }
        let source = include_str!("supply.rs");
        assert!(source.contains("\"supplier\" => Entry::Link(Link::Supplier(id.to_owned()))"));
        assert!(source.contains("Some(Link::Supplier(id))"));
        assert!(source.contains("ERPX_SUPPLY_SUPPLIER_ID"));
        assert!(source.contains("SupplierList(port.0, slug)"));
        assert!(source.contains("SupplierRecord(port.0, slug, id)"));
    }
}
