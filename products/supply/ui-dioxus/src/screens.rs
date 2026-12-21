use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use dioxus::prelude::*;

use crate::port::{
    Availability, Bill, BillAccount, BillCaptureInput, BillCaptureLine, BillDecisionInput,
    BillDetail, BillPage, BillPolicyEvent, BillPolicyInput, BillPolicyView, CaptureReceiptRef,
    CountStockOption, LandedAccount, LandedCost,
    LandedCostDetail, LandedCreateInput, LandedOptions, LandedTransitionInput, Movement,
    PostingAccount, PostingReceipt, PostingSetupInput, PostingSetupView, PromiseDetail,
    PromiseHistory,
    PromiseLine, PromiseOpenLine, PromiseScheduleLine,
    PromiseReceipt, PromiseRecordInput, PromiseRecordLine, Product, ProductPage,
    ProductSaveInput, PurchaseOrder, PurchaseOrderDetail,
    PurchaseOrderPage, PurchaseOrderSaveInput, PurchaseOrderSaveLine,
    PurchaseOrderTransitionInput, ReceiptAllocationInput, ReceiptInput,
    ReceiptLineInput, ReceiptSource, ReorderActionInput, ReorderPolicy,
    ReorderSaveInput,
    QualityAlertAckInput, QualityAlertRow, QualityCancellationCursor, QualityCancellationPage,
    QualityCancellationRow, QualityCancelInput, QualityDetail, QualityDispositionInput,
    QualityHoldCreateInput, QualityHoldRow, QualityInspectInput, QualityMeasurementInput,
    QualityProductOption, QualityReleaseInput, QualitySpec, QualitySpecActionInput,
    QualitySpecMetricInput, QualitySpecSaveInput, QualityWorkspace, Rfq,
    RfqActInput, RfqCreateInput, RfqCreateLine, RfqDetail, RfqDetailLine, RfqOfferInput,
    RfqOfferLineInput, RfqPage, RfqReceipt, RfqSupplierOption, RfqTransitionInput, StockCount,
    StockCountDetail, StockCountLine, StockCountOptions, StockCountPage, StockCountSaveAllocation,
    StockCountSaveInput, StockCountSaveLine, StockCountSaveSeed, StockCountTransitionInput,
    StockRegister, StockRegisterCount, StockRegisterLot, Supplier, SupplierPage,
    SupplierSaveInput, SupplyError, SupplyPort, Transit, TransitActInput,
    TransitCancelInput,
    TransitDetail, TransitDispatchInput, TransitEvent, TransitLine, TransitLossDecisionInput,
    TransitLossInput, TransitLot, TransitLotAllocationInput, TransitPage, TransitReceiveInput,
    TransitReceiveLineInput, Transfer, TransferLotOption, TransferOptions, TransferPage,
    TransferSaveAllocation, TransferSaveInput, TransferSaveLine, TransferStockOption,
    TransferTransitionInput, Warehouse, WarehousePage, WarehouseSaveInput,
};

const CSS: &str = include_str!("supply.css");
const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";
const ENTROPY_ERROR: &str = "Secure request key is unavailable. Reload the page, then try again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub sub: String,
    pub tag: String,
}

pub enum View<'a, T> {
    Wait,
    Fail(&'a SupplyError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, SupplyError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn scoped_view<'a, T>(
    value: Option<&'a (String, Result<T, SupplyError>)>,
    scope: &str,
) -> View<'a, T> {
    match value {
        Some((tag, result)) if tag == scope => view(Some(result)),
        _ => View::Wait,
    }
}

static PORT_SCOPES: OnceLock<Mutex<HashMap<usize, (usize, Weak<dyn SupplyPort>)>>> =
    OnceLock::new();
static NEXT_PORT_SCOPE: AtomicUsize = AtomicUsize::new(1);

pub fn port_scope(port: &Arc<dyn SupplyPort>) -> usize {
    let key = Arc::as_ptr(port).cast::<()>() as usize;
    let mut scopes = PORT_SCOPES
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    scopes.retain(|_, (_, weak)| weak.upgrade().is_some());
    if let Some((id, weak)) = scopes.get(&key) {
        if let Some(live) = weak.upgrade() {
            if Arc::ptr_eq(&live, port) {
                return *id;
            }
        }
    }
    let id = NEXT_PORT_SCOPE.fetch_add(1, Ordering::Relaxed);
    scopes.insert(key, (id, Arc::downgrade(port)));
    id
}

pub fn scope_key(holding_slug: &str, port: &Arc<dyn SupplyPort>, extra: &str) -> String {
    format!("{holding_slug}\u{1f}{}\u{1f}{extra}", port_scope(port))
}

pub fn money(minor: i64, currency: &str) -> String {
    let sign = if minor < 0 { "-" } else { "" };
    let abs = minor.unsigned_abs();
    let whole = grouped(abs / 100);
    let text = format!("{sign}{whole}.{:02}", abs % 100);
    if currency.trim().is_empty() {
        text
    } else {
        format!("{text} {currency}")
    }
}

fn grouped(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub fn error_line(error: &SupplyError) -> String {
    match error {
        SupplyError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        SupplyError::Forbidden => {
            "You don't have permission to do this in this workspace. Ask an administrator if you need access."
                .to_owned()
        }
        SupplyError::NotFound => "That record was not found.".to_owned(),
        SupplyError::Unavailable(message) => message.clone(),
        SupplyError::Invalid(message) => message.clone(),
        SupplyError::Conflict { message, .. } => format!(
            "This record changed since you loaded it. Refresh and review it before trying again. {message}"
        ),
    }
}

pub fn retryable(error: &SupplyError) -> bool {
    matches!(
        error,
        SupplyError::Unauthorized | SupplyError::Forbidden | SupplyError::Unavailable(_)
    )
}

pub fn rfq_row(rfq: &Rfq) -> Row {
    Row {
        id: rfq.id.clone(),
        title: if rfq.title.trim().is_empty() {
            rfq.id.clone()
        } else {
            rfq.title.clone()
        },
        sub: join_bits(&[&rfq.status, &rfq.currency]),
        tag: rfq.needed_date.clone(),
    }
}

pub fn bill_row(bill: &Bill) -> Row {
    Row {
        id: bill.id.clone(),
        title: if bill.reference.trim().is_empty() {
            bill.id.clone()
        } else {
            bill.reference.clone()
        },
        sub: join_bits(&[&bill.supplier, &bill.state]),
        tag: money(bill.total_minor, &bill.currency),
    }
}

fn join_bits(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<&str>>()
        .join(" · ")
}

pub fn rfq_rows(page: &RfqPage) -> Vec<Row> {
    page.items.iter().map(rfq_row).collect()
}

pub fn bill_rows(page: &BillPage) -> Vec<Row> {
    page.items.iter().map(bill_row).collect()
}

pub fn qty_text(milli: i64, unit: &str) -> String {
    let sign = if milli < 0 { "-" } else { "" };
    let abs = milli.unsigned_abs();
    let whole = grouped(abs / 1000);
    let frac = abs % 1000;
    let text = if frac == 0 {
        format!("{sign}{whole}")
    } else {
        let mut tail = format!("{frac:03}");
        while tail.ends_with('0') {
            tail.pop();
        }
        format!("{sign}{whole}.{tail}")
    };
    if unit.trim().is_empty() {
        text
    } else {
        format!("{text} {unit}")
    }
}

pub fn available_milli(quantity_milli: i64, reserved_milli: i64, quarantined_milli: i64) -> i64 {
    quantity_milli
        .saturating_sub(reserved_milli.max(quarantined_milli))
        .max(0)
}

pub fn stock_key(product_id: &str, warehouse_id: &str) -> String {
    format!("{product_id}\u{1f}{warehouse_id}")
}

pub fn stock_refs(key: &str) -> Option<(String, String)> {
    let (product_id, warehouse_id) = key.split_once('\u{1f}')?;
    if product_id.is_empty() || warehouse_id.is_empty() || warehouse_id.contains('\u{1f}') {
        return None;
    }
    Some((warehouse_id.to_owned(), product_id.to_owned()))
}

pub fn stock_row(item: &Availability) -> Row {
    let title = if !item.name.trim().is_empty() {
        item.name.clone()
    } else if !item.sku.trim().is_empty() {
        item.sku.clone()
    } else {
        item.product_id.clone()
    };
    Row {
        id: stock_key(&item.product_id, &item.warehouse_id),
        title,
        sub: join_bits(&[&item.warehouse_name, &item.sku]),
        tag: qty_text(item.available_milli, &item.unit),
    }
}

pub fn movement_row(item: &Movement) -> Row {
    Row {
        id: item.id.clone(),
        title: if item.sku.trim().is_empty() {
            item.product_id.clone()
        } else {
            item.sku.clone()
        },
        sub: join_bits(&[&item.warehouse_name, &item.source_type]),
        tag: qty_text(item.quantity_milli, ""),
    }
}

pub fn filter_stocks(items: &[Availability], query: &str) -> Vec<Availability> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return items.to_vec();
    }
    items
        .iter()
        .filter(|item| {
            item.sku.to_lowercase().contains(&needle)
                || item.name.to_lowercase().contains(&needle)
                || item.warehouse_name.to_lowercase().contains(&needle)
                || item.product_id.to_lowercase().contains(&needle)
        })
        .cloned()
        .collect()
}

pub fn register_lot_row(lot: &StockRegisterLot) -> Row {
    let title = lot
        .lot_code
        .clone()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| lot.serial_number.clone())
        .unwrap_or_else(|| lot.id.clone());
    Row {
        id: lot.id.clone(),
        title,
        sub: join_bits(&[&lot.sku, &lot.warehouse_name, &lot.status]),
        tag: qty_text(lot.quantity_milli, ""),
    }
}

pub fn register_count_row(count: &StockRegisterCount, currency: &str) -> Row {
    Row {
        id: count.id.clone(),
        title: if count.number.trim().is_empty() {
            count.id.clone()
        } else {
            count.number.clone()
        },
        sub: join_bits(&[&count.warehouse_name, &count.status, &count.count_date]),
        tag: money(count.net_value_minor, currency),
    }
}

pub fn register_lots_for(
    register: &StockRegister,
    warehouse_id: &str,
    product_id: &str,
) -> Vec<StockRegisterLot> {
    register
        .lots
        .iter()
        .filter(|lot| lot.warehouse_id == warehouse_id && lot.product_id == product_id)
        .cloned()
        .collect()
}

pub fn register_lot_by_id<'a>(
    register: &'a StockRegister,
    id: &str,
) -> Option<&'a StockRegisterLot> {
    register.lots.iter().find(|lot| lot.id == id)
}

pub fn register_counts_for(
    register: &StockRegister,
    warehouse_id: &str,
) -> Vec<StockRegisterCount> {
    register
        .counts
        .iter()
        .filter(|count| count.warehouse_id == warehouse_id)
        .cloned()
        .collect()
}

pub fn filter_register_lots(
    items: &[StockRegisterLot],
    query: &str,
) -> Vec<StockRegisterLot> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return items.to_vec();
    }
    items
        .iter()
        .filter(|item| {
            item.id.to_lowercase().contains(&needle)
                || item.sku.to_lowercase().contains(&needle)
                || item.warehouse_name.to_lowercase().contains(&needle)
                || item.status.to_lowercase().contains(&needle)
                || item
                    .lot_code
                    .as_ref()
                    .is_some_and(|value| value.to_lowercase().contains(&needle))
                || item
                    .serial_number
                    .as_ref()
                    .is_some_and(|value| value.to_lowercase().contains(&needle))
        })
        .cloned()
        .collect()
}

pub fn filter_register_counts(
    items: &[StockRegisterCount],
    query: &str,
) -> Vec<StockRegisterCount> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return items.to_vec();
    }
    items
        .iter()
        .filter(|item| {
            item.number.to_lowercase().contains(&needle)
                || item.warehouse_name.to_lowercase().contains(&needle)
                || item.status.to_lowercase().contains(&needle)
                || item.count_date.to_lowercase().contains(&needle)
                || item.reason.to_lowercase().contains(&needle)
        })
        .cloned()
        .collect()
}

pub fn register_totals_line(register: &StockRegister) -> String {
    let totals = &register.totals;
    let verdict = if totals.consistent {
        "Reconciled"
    } else {
        "Does not reconcile"
    };
    format!(
        "{} · tracked {} · lots {} · tracked value {} · lot value {} · {verdict}",
        register.currency,
        qty_text(totals.tracked_quantity_milli, ""),
        qty_text(totals.lot_quantity_milli, ""),
        money(totals.tracked_value_minor, &register.currency),
        money(totals.lot_value_minor, &register.currency),
    )
}

pub fn warehouse_options(items: &[Availability]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for item in items {
        if out.iter().any(|(id, _)| id == &item.warehouse_id) {
            continue;
        }
        let name = if item.warehouse_name.trim().is_empty() {
            item.warehouse_id.clone()
        } else {
            item.warehouse_name.clone()
        };
        out.push((item.warehouse_id.clone(), name));
    }
    out
}

pub fn product_options(items: &[Availability]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for item in items {
        if out.iter().any(|(id, _)| id == &item.product_id) {
            continue;
        }
        let label = join_bits(&[&item.sku, &item.name]);
        let label = if label.is_empty() {
            item.product_id.clone()
        } else {
            label
        };
        out.push((item.product_id.clone(), label));
    }
    out
}

pub fn quantity_ok(value: &str) -> bool {
    let (head, tail) = match value.split_once('.') {
        Some((head, tail)) => (head, Some(tail)),
        None => (value, None),
    };
    !head.is_empty()
        && head.len() <= 12
        && head.bytes().all(|byte| byte.is_ascii_digit())
        && tail.is_none_or(|fraction| {
            !fraction.is_empty()
                && fraction.len() <= 3
                && fraction.bytes().all(|byte| byte.is_ascii_digit())
        })
}

pub fn money_ok(value: &str) -> bool {
    let (head, tail) = match value.split_once('.') {
        Some((head, tail)) => (head, Some(tail)),
        None => (value, None),
    };
    !head.is_empty()
        && head.len() <= 12
        && head.bytes().all(|byte| byte.is_ascii_digit())
        && tail.is_none_or(|fraction| {
            !fraction.is_empty()
                && fraction.len() <= 2
                && fraction.bytes().all(|byte| byte.is_ascii_digit())
        })
}

pub fn date_ok(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if !bytes
        .iter()
        .enumerate()
        .all(|(index, byte)| matches!(index, 4 | 7) || byte.is_ascii_digit())
    {
        return false;
    }
    let year = u32::from(bytes[0] - b'0') * 1000
        + u32::from(bytes[1] - b'0') * 100
        + u32::from(bytes[2] - b'0') * 10
        + u32::from(bytes[3] - b'0');
    let month = (bytes[5] - b'0') * 10 + (bytes[6] - b'0');
    let day = (bytes[8] - b'0') * 10 + (bytes[9] - b'0');
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&day)
}

pub fn plain_milli(milli: i64) -> String {
    let sign = if milli < 0 { "-" } else { "" };
    let abs = milli.unsigned_abs();
    let frac = abs % 1000;
    if frac == 0 {
        format!("{sign}{}", abs / 1000)
    } else {
        let mut tail = format!("{frac:03}");
        while tail.ends_with('0') {
            tail.pop();
        }
        format!("{sign}{}.{}", abs / 1000, tail)
    }
}

pub fn plain_minor(minor: i64) -> String {
    let sign = if minor < 0 { "-" } else { "" };
    let abs = minor.unsigned_abs();
    let frac = abs % 100;
    if frac == 0 {
        format!("{sign}{}", abs / 100)
    } else {
        let mut tail = format!("{frac:02}");
        while tail.ends_with('0') {
            tail.pop();
        }
        format!("{sign}{}.{}", abs / 100, tail)
    }
}

fn parse_scaled(value: &str, scale: usize) -> Option<i64> {
    let (head, tail) = match value.split_once('.') {
        Some((head, tail)) => (head, Some(tail)),
        None => (value, None),
    };
    let whole: i64 = head.parse().ok()?;
    let fraction = tail.unwrap_or("");
    let scaled: i64 = if fraction.is_empty() {
        0
    } else {
        fraction.parse::<i64>().ok()? * 10_i64.pow((scale - fraction.len()) as u32)
    };
    whole
        .checked_mul(10_i64.pow(scale as u32))?
        .checked_add(scaled)
}

pub fn parse_milli(value: &str) -> Option<i64> {
    if quantity_ok(value) {
        parse_scaled(value, 3)
    } else {
        None
    }
}

pub fn parse_minor(value: &str) -> Option<i64> {
    if money_ok(value) {
        parse_scaled(value, 2)
    } else {
        None
    }
}

pub fn create_problems(
    title: &str,
    warehouse_id: &str,
    needed_date: &str,
    demand_evidence: &str,
    lines: &[(String, String)],
) -> Vec<String> {
    let mut problems = Vec::new();
    if !(3..=2000).contains(&title.trim().chars().count()) {
        problems.push("Title needs at least 3 characters.".to_owned());
    }
    if warehouse_id.trim().is_empty() {
        problems.push("Choose a warehouse.".to_owned());
    }
    if !date_ok(needed_date.trim()) {
        problems.push("Choose a valid needed date.".to_owned());
    }
    if !(3..=2000).contains(&demand_evidence.trim().chars().count()) {
        problems.push("Demand evidence needs at least 3 characters.".to_owned());
    }
    if lines.is_empty() || lines.len() > 20 {
        problems.push("Add between 1 and 20 product lines.".to_owned());
    }
    let mut seen: Vec<String> = Vec::new();
    for (product_id, quantity) in lines {
        if product_id.trim().is_empty() {
            problems.push("Each line needs a product.".to_owned());
        } else if seen.iter().any(|seen_id| seen_id == product_id.trim()) {
            problems.push("Add each product once.".to_owned());
        } else {
            seen.push(product_id.trim().to_owned());
        }
        if !quantity_ok(quantity) || parse_milli(quantity) == Some(0) {
            problems
                .push("Quantity must be a positive number with up to 3 decimal places.".to_owned());
        }
    }
    problems
}

pub fn create_input(
    title: &str,
    warehouse_id: &str,
    needed_date: &str,
    demand_evidence: &str,
    lines: &[(String, String)],
) -> RfqCreateInput {
    RfqCreateInput {
        title: title.trim().to_owned(),
        warehouse_id: warehouse_id.trim().to_owned(),
        needed_date: needed_date.trim().to_owned(),
        demand_evidence: demand_evidence.trim().to_owned(),
        lines: lines
            .iter()
            .map(|(product_id, quantity)| RfqCreateLine {
                product_id: product_id.trim().to_owned(),
                quantity: quantity.trim().to_owned(),
            })
            .collect(),
    }
}

pub fn rfq_create_ok(key: &str, receipt: &RfqReceipt) -> bool {
    receipt.id == format!("rfq-{key}") && receipt.version == 1
}

pub fn decide_ready(detail: &BillDetail) -> bool {
    detail.can_review && detail.version >= 1
}

pub fn decide_replay_held(
    held_id: Option<&str>,
    bill_id: &str,
    error: Option<&SupplyError>,
) -> bool {
    held_id == Some(bill_id) && error.is_some_and(retryable)
}

pub fn account_options(accounts: &[BillAccount]) -> Vec<(String, String)> {
    accounts
        .iter()
        .map(|account| {
            let label = join_bits(&[&account.code, &account.name]);
            let label = if label.is_empty() {
                account.id.clone()
            } else {
                label
            };
            (account.id.clone(), label)
        })
        .collect()
}

pub fn decide_problems(
    action: &str,
    version: i64,
    reason: &str,
    variance_account_id: &str,
) -> Vec<String> {
    let mut problems = Vec::new();
    if action != "approve" && action != "return" {
        problems.push("Choose approve or return.".to_owned());
    }
    if version < 1 {
        problems.push("Refresh the bill before deciding.".to_owned());
    }
    if !(3..=2000).contains(&reason.trim().chars().count()) {
        problems.push("Reason needs at least 3 characters.".to_owned());
    }
    if variance_account_id.len() > 200 {
        problems.push("Choose a valid variance account.".to_owned());
    }
    problems
}

pub fn decide_input(
    action: &str,
    version: i64,
    reason: &str,
    variance_account_id: &str,
) -> BillDecisionInput {
    let variance = variance_account_id.trim();
    BillDecisionInput {
        action: action.trim().to_owned(),
        expected_version: version,
        reason: reason.trim().to_owned(),
        variance_account_id: if variance.is_empty() {
            None
        } else {
            Some(variance.to_owned())
        },
    }
}

fn mint_bill_key(attempt: u64) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("supply-bill-{nonce}-{attempt}"))
}

pub fn bill_policy_problems(view: &BillPolicyView, mode: &str, reason: &str) -> Vec<String> {
    let mut problems = Vec::new();
    if !view.can_manage {
        problems.push("Only a company Finance approver can change this policy.".to_owned());
        return problems;
    }
    let mode = mode.trim();
    if mode != "optional" && mode != "required" {
        problems.push("Choose whether matching is required.".to_owned());
    } else if mode == view.matching_mode {
        problems.push(format!("Supplier invoice matching is already {mode}."));
    }
    if !(3..=2000).contains(&reason.trim().chars().count()) {
        problems.push("Enter a policy change reason between 3 and 2000 characters.".to_owned());
    }
    problems
}

pub fn bill_policy_input(view: &BillPolicyView, mode: &str, reason: &str) -> Option<BillPolicyInput> {
    let mode = mode.trim();
    if mode != "optional" && mode != "required" {
        return None;
    }
    Some(BillPolicyInput {
        matching_mode: mode.to_owned(),
        expected_version: view.version,
        reason: reason.trim().to_owned(),
    })
}

pub fn bill_policy_row(event: &BillPolicyEvent) -> Row {
    let actor = event
        .actor_name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or(event.actor_id.as_str());
    Row {
        id: event.id.clone(),
        title: format!("Version {} — {}", event.version, event.matching_mode),
        sub: join_bits(&[actor, &event.reason]),
        tag: event.previous_mode.clone(),
    }
}

pub fn bill_policy_rows(events: &[BillPolicyEvent]) -> Vec<Row> {
    events.iter().map(bill_policy_row).collect()
}

pub fn bill_policy_replay_held(held: bool, error: Option<&SupplyError>) -> bool {
    held && error.is_some_and(retryable)
}

fn mint_bill_policy_key(attempt: u64) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("supply-bill-policy-{nonce}-{attempt}"))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillCaptureLineDraft {
    pub fulfillment_line_id: String,
    pub quantity: String,
    pub price: String,
    pub tax_bps: String,
}

impl BillCaptureLineDraft {
    pub fn empty() -> Self {
        Self {
            fulfillment_line_id: String::new(),
            quantity: String::new(),
            price: String::new(),
            tax_bps: String::new(),
        }
    }
}

pub fn capture_input(
    reference: &str,
    invoice_date: &str,
    due_date: &str,
    evidence: &str,
    receipts: &[(String, String)],
    lines: &[BillCaptureLineDraft],
) -> BillCaptureInput {
    BillCaptureInput {
        receipts: receipts
            .iter()
            .map(|(fulfillment_id, expected_version)| CaptureReceiptRef {
                fulfillment_id: fulfillment_id.trim().to_owned(),
                expected_version: expected_version.trim().parse().unwrap_or(0),
            })
            .collect(),
        reference: reference.trim().to_owned(),
        invoice_date: invoice_date.trim().to_owned(),
        due_date: due_date.trim().to_owned(),
        evidence: evidence.trim().to_owned(),
        lines: lines
            .iter()
            .map(|line| BillCaptureLine {
                fulfillment_line_id: line.fulfillment_line_id.trim().to_owned(),
                quantity: line.quantity.trim().to_owned(),
                price: line.price.trim().to_owned(),
                tax_bps: line.tax_bps.trim().parse().unwrap_or(-1),
            })
            .collect(),
    }
}

fn capture_id_ok(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

pub fn capture_problems(input: &BillCaptureInput) -> Vec<String> {
    let mut problems = Vec::new();
    if !(1..=50).contains(&input.receipts.len()) {
        problems.push("Add between 1 and 50 goods receipts.".to_owned());
    }
    let mut seen_receipts: Vec<&str> = Vec::new();
    for receipt in &input.receipts {
        if !capture_id_ok(&receipt.fulfillment_id) {
            problems.push("Each goods receipt needs an id.".to_owned());
        }
        if receipt.expected_version < 1 {
            problems.push("Refresh each goods receipt before capturing the bill.".to_owned());
        }
        if seen_receipts.contains(&receipt.fulfillment_id.as_str()) {
            problems.push("Select each goods receipt once.".to_owned());
        }
        seen_receipts.push(receipt.fulfillment_id.as_str());
    }
    if !(2..=160).contains(&input.reference.trim().chars().count()) {
        problems.push("Invoice reference needs between 2 and 160 characters.".to_owned());
    }
    if !date_ok(&input.invoice_date) || !date_ok(&input.due_date) {
        problems.push("Choose valid invoice and due dates.".to_owned());
    }
    if !(3..=2000).contains(&input.evidence.trim().chars().count()) {
        problems.push("Evidence needs at least 3 characters.".to_owned());
    }
    if !(1..=200).contains(&input.lines.len()) {
        problems.push("Add between 1 and 200 bill lines.".to_owned());
    }
    let mut seen_lines: Vec<&str> = Vec::new();
    for line in &input.lines {
        if !capture_id_ok(&line.fulfillment_line_id) {
            problems.push("Each line needs a receipt line.".to_owned());
        }
        if seen_lines.contains(&line.fulfillment_line_id.as_str()) {
            problems.push("Match each receipt line once.".to_owned());
        }
        seen_lines.push(line.fulfillment_line_id.as_str());
        if !quantity_ok(&line.quantity)
            || !line
                .quantity
                .bytes()
                .any(|byte| byte.is_ascii_digit() && byte != b'0')
        {
            problems
                .push("Quantity must be a positive number with up to 3 decimal places.".to_owned());
        }
        if !money_ok(&line.price) {
            problems.push("Price must be a number with up to 2 decimal places.".to_owned());
        }
        if !(0..=10_000).contains(&line.tax_bps) {
            problems.push("Tax rate must be between 0 and 10,000 basis points.".to_owned());
        }
    }
    problems
}

pub fn capture_replay_held(held: bool, error: Option<&SupplyError>) -> bool {
    held && error.is_some_and(retryable)
}

fn mint_capture_key(attempt: u64) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("supply-capture-{nonce}-{attempt}"))
}

fn mint_key(attempt: u64) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("supply-rfq-{nonce}-{attempt}"))
}

pub fn count_row(count: &StockCount) -> Row {
    Row {
        id: count.id.clone(),
        title: if count.number.trim().is_empty() {
            count.id.clone()
        } else {
            count.number.clone()
        },
        sub: join_bits(&[&count.warehouse_name, &count.status]),
        tag: count.count_date.clone(),
    }
}

pub fn count_rows(page: &StockCountPage) -> Vec<Row> {
    page.items.iter().map(count_row).collect()
}

pub fn count_actions(status: &str) -> Vec<(String, String)> {
    let owned = |pairs: &[(&str, &str)]| {
        pairs
            .iter()
            .map(|(value, label)| ((*value).to_owned(), (*label).to_owned()))
            .collect::<Vec<(String, String)>>()
    };
    match status {
        "draft" | "rejected" => {
            owned(&[("submit", "Submit for review"), ("cancel", "Cancel count")])
        }
        "submitted" => owned(&[("approve", "Approve"), ("reject", "Reject")]),
        "approved" => owned(&[("post", "Post adjustment"), ("reject", "Reject")]),
        _ => Vec::new(),
    }
}

pub fn next_count_status(action: &str) -> Option<&'static str> {
    match action {
        "submit" => Some("submitted"),
        "approve" => Some("approved"),
        "post" => Some("posted"),
        "reject" => Some("rejected"),
        "cancel" => Some("cancelled"),
        _ => None,
    }
}

pub fn count_ready(detail: &StockCountDetail) -> bool {
    detail.count.version >= 1
        && detail.quality_hold_id.is_none()
        && !count_actions(&detail.count.status).is_empty()
}

pub fn count_section(section: &str) -> Option<&'static str> {
    match section {
        "" | "overview" => Some("overview"),
        _ => None,
    }
}

pub fn count_section_ok(section: &str) -> bool {
    section == "overview"
}

pub fn count_problems(action: &str, status: &str, version: i64, reason: &str) -> Vec<String> {
    let mut problems = Vec::new();
    if !count_actions(status)
        .iter()
        .any(|(value, _)| value == action)
    {
        problems.push("Choose an action allowed for this count status.".to_owned());
    }
    if version < 1 {
        problems.push("Refresh the stock count before continuing.".to_owned());
    }
    let trimmed = reason.trim();
    let chars = trimmed.chars().count();
    if action == "submit" {
        if !trimmed.is_empty() && !(3..=2000).contains(&chars) {
            problems.push("Reason needs between 3 and 2000 characters.".to_owned());
        }
    } else if !(3..=2000).contains(&chars) {
        problems.push("Reason needs between 3 and 2000 characters.".to_owned());
    }
    problems
}

pub fn count_input(action: &str, version: i64, reason: &str) -> StockCountTransitionInput {
    let trimmed = reason.trim();
    StockCountTransitionInput {
        action: action.trim().to_owned(),
        expected_version: version,
        reason: if action == "submit" && trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_owned())
        },
    }
}

pub fn transfer_row(transfer: &Transfer) -> Row {
    Row {
        id: transfer.id.clone(),
        title: if transfer.number.trim().is_empty() {
            transfer.id.clone()
        } else {
            transfer.number.clone()
        },
        sub: join_bits(&[
            &transfer.source_warehouse_name,
            &transfer.target_warehouse_name,
            &transfer.status,
        ]),
        tag: money(transfer.total_value_minor, &transfer.currency),
    }
}

pub fn transfer_rows(page: &TransferPage) -> Vec<Row> {
    page.items.iter().map(transfer_row).collect()
}

pub fn transfer_actions(status: &str) -> Vec<(String, String)> {
    let owned = |pairs: &[(&str, &str)]| {
        pairs
            .iter()
            .map(|(value, label)| ((*value).to_owned(), (*label).to_owned()))
            .collect::<Vec<(String, String)>>()
    };
    match status {
        "draft" | "rejected" => owned(&[
            ("submit", "Submit for review"),
            ("cancel", "Cancel transfer"),
        ]),
        "submitted" => owned(&[
            ("post", "Post transfer"),
            ("reject", "Reject transfer"),
            ("cancel", "Cancel transfer"),
        ]),
        _ => Vec::new(),
    }
}

pub fn next_transfer_status(action: &str) -> Option<&'static str> {
    match action {
        "submit" => Some("submitted"),
        "post" => Some("posted"),
        "reject" => Some("rejected"),
        "cancel" => Some("cancelled"),
        _ => None,
    }
}

pub fn transfer_ready(transfer: &Transfer) -> bool {
    transfer.version >= 1 && !transfer_actions(&transfer.status).is_empty()
}

pub fn transfer_problems(action: &str, status: &str, version: i64, reason: &str) -> Vec<String> {
    let mut problems = Vec::new();
    if !transfer_actions(status)
        .iter()
        .any(|(value, _)| value == action)
    {
        problems.push("Choose an action allowed for this transfer status.".to_owned());
    }
    if version < 1 {
        problems.push("Refresh the warehouse transfer before continuing.".to_owned());
    }
    let trimmed = reason.trim();
    let chars = trimmed.chars().count();
    if action == "submit" {
        if !trimmed.is_empty() && !(3..=2000).contains(&chars) {
            problems.push("Reason needs between 3 and 2000 characters.".to_owned());
        }
    } else if !(3..=2000).contains(&chars) {
        problems.push("Reason needs between 3 and 2000 characters.".to_owned());
    }
    problems
}

pub fn transfer_input(action: &str, version: i64, reason: &str) -> TransferTransitionInput {
    let trimmed = reason.trim();
    let action = action.trim();
    TransferTransitionInput {
        action: action.to_owned(),
        expected_version: version,
        reason: if action == "submit" && trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_owned())
        },
    }
}

fn mint_transfer_key(attempt: u64) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("supply-transfer-{nonce}-{attempt}"))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferSaveAllocationDraft {
    pub lot_id: String,
    pub quantity: String,
}

impl TransferSaveAllocationDraft {
    pub fn empty() -> Self {
        Self {
            lot_id: String::new(),
            quantity: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferSaveLineDraft {
    pub product_id: String,
    pub quantity: String,
    pub allocations: Vec<TransferSaveAllocationDraft>,
}

impl TransferSaveLineDraft {
    pub fn empty() -> Self {
        Self {
            product_id: String::new(),
            quantity: String::new(),
            allocations: Vec::new(),
        }
    }
}

pub fn transfer_source_options(options: &TransferOptions) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for item in &options.sources {
        if out.iter().any(|(id, _)| id == &item.id) {
            continue;
        }
        let label = if item.name.trim().is_empty() {
            item.id.clone()
        } else {
            item.name.clone()
        };
        out.push((item.id.clone(), label));
    }
    out
}

pub fn transfer_warehouse_options(options: &TransferOptions) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for item in &options.warehouses {
        if out.iter().any(|(id, _)| id == &item.id) {
            continue;
        }
        let label = if item.name.trim().is_empty() {
            item.id.clone()
        } else {
            item.name.clone()
        };
        out.push((item.id.clone(), label));
    }
    out
}

pub fn transfer_stock_at<'a>(
    options: &'a TransferOptions,
    warehouse_id: &str,
    product_id: &str,
) -> Option<&'a TransferStockOption> {
    options
        .stock
        .iter()
        .find(|item| item.warehouse_id == warehouse_id && item.product_id == product_id)
}

pub fn transfer_tracking(options: &TransferOptions, product_id: &str) -> String {
    options
        .stock
        .iter()
        .find(|item| item.product_id == product_id)
        .map(|item| item.tracking_mode.clone())
        .unwrap_or_default()
}

pub fn transfer_product_options(
    options: &TransferOptions,
    source_id: &str,
    used: &[String],
) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for item in &options.stock {
        if item.warehouse_id != source_id
            || used.iter().any(|seen| seen == &item.product_id)
            || out.iter().any(|(id, _)| id == &item.product_id)
        {
            continue;
        }
        let label = join_bits(&[&item.sku, &item.name]);
        let label = if label.is_empty() {
            item.product_id.clone()
        } else {
            label
        };
        out.push((item.product_id.clone(), label));
    }
    out
}

pub fn transfer_lot_label(lot: &TransferLotOption) -> String {
    let base = lot
        .serial_number
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| lot.lot_code.as_deref().filter(|value| !value.trim().is_empty()))
        .unwrap_or(lot.id.as_str())
        .to_owned();
    let mut text = format!("{base} · {} available", plain_milli(lot.quantity_milli));
    if let Some(expiry) = &lot.expiry_date {
        text.push_str(&format!(" · expires {expiry}"));
    }
    text
}

pub fn transfer_lot_free<'a>(
    options: &'a TransferOptions,
    source_id: &str,
    product_id: &str,
    lot_id: &str,
) -> Option<&'a TransferLotOption> {
    options.lots.iter().find(|item| {
        item.id == lot_id
            && item.warehouse_id == source_id
            && item.product_id == product_id
            && !item.quality_held
            && item.quantity_milli > 0
    })
}

pub fn transfer_lot_options(
    options: &TransferOptions,
    source_id: &str,
    product_id: &str,
    used: &[String],
) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for item in &options.lots {
        if item.warehouse_id != source_id
            || item.product_id != product_id
            || item.quality_held
            || item.quantity_milli <= 0
            || used.iter().any(|seen| seen == &item.id)
            || out.iter().any(|(id, _)| id == &item.id)
        {
            continue;
        }
        out.push((item.id.clone(), transfer_lot_label(item)));
    }
    out
}

pub fn transfer_save_problems(
    input: &TransferSaveInput,
    options: &TransferOptions,
) -> Vec<String> {
    let mut problems = Vec::new();
    let source_id = input.source_warehouse_id.trim();
    let target_id = input.target_warehouse_id.trim();
    if source_id.is_empty() {
        problems.push("Choose a source warehouse.".to_owned());
    }
    if target_id.is_empty() {
        problems.push("Choose a receiving warehouse.".to_owned());
    }
    if !source_id.is_empty() && source_id == target_id {
        problems.push("Choose different source and receiving warehouses.".to_owned());
    }
    let transfer_date = input.transfer_date.trim();
    let date_valid = date_ok(transfer_date);
    if !date_valid {
        problems.push("Choose a valid transfer date.".to_owned());
    }
    let mode = input.delivery_mode.trim();
    if mode != "direct" && mode != "transit" {
        problems.push("Choose a delivery mode.".to_owned());
    }
    let due = input.arrival_due_date.as_deref().unwrap_or_default().trim();
    if !due.is_empty() && !date_ok(due) {
        problems.push("Choose a valid arrival date.".to_owned());
    }
    if mode == "transit" && (due.is_empty() || !date_ok(due) || (date_valid && due < transfer_date))
    {
        problems.push("Choose an arrival date on or after the transfer date.".to_owned());
    }
    if !(5..=2000).contains(&input.reason.trim().chars().count()) {
        problems.push("Reason needs between 5 and 2000 characters.".to_owned());
    }
    if input.lines.is_empty() || input.lines.len() > 20 {
        problems.push("Transfer between one and twenty product lines.".to_owned());
    }
    let mut seen: Vec<String> = Vec::new();
    for line in &input.lines {
        let product_id = line.product_id.trim();
        if product_id.is_empty() {
            problems.push("Each line needs a product.".to_owned());
            continue;
        }
        if seen.iter().any(|seen_id| seen_id == product_id) {
            problems.push("Use one line per product.".to_owned());
        }
        seen.push(product_id.to_owned());
        let Some(stock) = transfer_stock_at(options, source_id, product_id) else {
            problems.push(
                "Choose a product with stock at the source warehouse.".to_owned(),
            );
            continue;
        };
        let quantity = parse_milli(line.quantity.trim());
        match quantity {
            Some(value) if value > 0 => {
                if value > stock.available_milli {
                    problems
                        .push("Transfer quantity must be within available source stock.".to_owned());
                }
            }
            _ => {
                problems.push(
                    "Quantity must be a positive number with up to 3 decimal places.".to_owned(),
                );
            }
        }
        if stock.tracking_mode == "none" {
            if !line.allocations.is_empty() {
                problems.push(
                    "Remove lot allocations — this product is not lot or serial tracked."
                        .to_owned(),
                );
            }
            continue;
        }
        if line.allocations.is_empty() || line.allocations.len() > 200 {
            problems
                .push("Allocate the full transfer quantity to lots or serial numbers.".to_owned());
            continue;
        }
        let mut lots_seen: Vec<String> = Vec::new();
        let mut total: i64 = 0;
        let mut totals_ok = quantity.is_some();
        for allocation in &line.allocations {
            let lot_id = allocation.lot_id.trim();
            if lot_id.is_empty() {
                problems.push("Choose a lot or serial for each allocation.".to_owned());
                continue;
            }
            if lots_seen.iter().any(|seen_lot| seen_lot == lot_id) {
                problems.push("Use each lot or serial once per transfer line.".to_owned());
            }
            lots_seen.push(lot_id.to_owned());
            let lot = transfer_lot_free(options, source_id, product_id, lot_id);
            if lot.is_none() {
                problems.push(
                    "The selected lot or serial is unavailable in this source warehouse."
                        .to_owned(),
                );
            }
            let allocated = parse_milli(allocation.quantity.trim());
            match allocated {
                Some(value) if value > 0 => total = total.saturating_add(value),
                _ => {
                    totals_ok = false;
                    problems.push(
                        "Allocation quantity must be positive with up to 3 decimal places."
                            .to_owned(),
                    );
                }
            }
            if let (Some(lot), Some(value)) = (lot, allocated) {
                if value > lot.quantity_milli {
                    problems.push(
                        "The selected lot or serial is unavailable in this source warehouse."
                            .to_owned(),
                    );
                }
                if stock.tracking_mode == "serial" && value != 1000 {
                    problems.push("Each serial allocation must be exactly one unit.".to_owned());
                }
            }
        }
        if totals_ok && Some(total) != quantity {
            problems
                .push("Allocate the full transfer quantity to lots or serial numbers.".to_owned());
        }
    }
    problems
}

pub fn transfer_save_input(
    source_id: &str,
    target_id: &str,
    transfer_date: &str,
    delivery_mode: &str,
    arrival_due_date: &str,
    reason: &str,
    lines: &[TransferSaveLineDraft],
) -> TransferSaveInput {
    TransferSaveInput {
        source_warehouse_id: source_id.trim().to_owned(),
        target_warehouse_id: target_id.trim().to_owned(),
        transfer_date: transfer_date.trim().to_owned(),
        delivery_mode: delivery_mode.trim().to_owned(),
        arrival_due_date: opt_trimmed(arrival_due_date),
        reason: reason.trim().to_owned(),
        lines: lines
            .iter()
            .map(|line| TransferSaveLine {
                product_id: line.product_id.trim().to_owned(),
                quantity: line.quantity.trim().to_owned(),
                allocations: line
                    .allocations
                    .iter()
                    .map(|allocation| TransferSaveAllocation {
                        lot_id: allocation.lot_id.trim().to_owned(),
                        quantity: allocation.quantity.trim().to_owned(),
                    })
                    .collect(),
            })
            .collect(),
    }
}

pub fn transit_row(transit: &Transit) -> Row {
    Row {
        id: transit.id.clone(),
        title: if transit.number.trim().is_empty() {
            transit.id.clone()
        } else {
            transit.number.clone()
        },
        sub: join_bits(&[
            &transit.source_name,
            &transit.target_name,
            &transit.status,
        ]),
        tag: transit.due_date.clone(),
    }
}

pub fn transit_rows(page: &TransitPage) -> Vec<Row> {
    page.items.iter().map(transit_row).collect()
}

pub fn transit_line_unresolved(line: &TransitLine) -> i64 {
    line.quantity_milli
        .saturating_sub(line.received_milli)
        .saturating_sub(line.lost_milli)
        .saturating_sub(line.pending_loss_milli)
}

pub fn transit_receivable_lines(detail: &TransitDetail) -> Vec<TransitLine> {
    detail
        .lines
        .iter()
        .filter(|line| transit_line_unresolved(line) > 0)
        .cloned()
        .collect()
}

pub fn transit_lot_available(lot: &TransitLot) -> i64 {
    lot.quantity_milli
        .saturating_sub(lot.received_milli)
        .saturating_sub(lot.lost_milli)
        .saturating_sub(lot.pending_loss_milli)
}

pub fn transit_lots_for(detail: &TransitDetail, line_id: &str) -> Vec<TransitLot> {
    detail
        .lots
        .iter()
        .filter(|lot| lot.transit_line_id == line_id && transit_lot_available(lot) > 0)
        .cloned()
        .collect()
}

pub fn transit_pending_losses(detail: &TransitDetail) -> Vec<TransitEvent> {
    detail
        .events
        .iter()
        .filter(|event| event.kind == "loss_requested" && event.resolution.is_none())
        .cloned()
        .collect()
}

pub fn transit_dispatch_ready(detail: &TransitDetail) -> bool {
    detail.transit.version >= 1 && detail.transit.status == "awaiting_dispatch"
}

pub fn transit_receive_ready(detail: &TransitDetail) -> bool {
    detail.transit.version >= 1
        && detail.transit.status == "in_transit"
        && !transit_receivable_lines(detail).is_empty()
}

pub fn transit_dispatch_input(
    version: i64,
    date: &str,
    tracking_reference: &str,
    evidence: &str,
) -> TransitDispatchInput {
    TransitDispatchInput {
        expected_version: version,
        date: date.trim().to_owned(),
        tracking_reference: tracking_reference.trim().to_owned(),
        evidence: evidence.trim().to_owned(),
    }
}

pub fn transit_dispatch_problems(detail: &TransitDetail, input: &TransitDispatchInput) -> Vec<String> {
    let mut problems = Vec::new();
    if detail.transit.status != "awaiting_dispatch" {
        problems.push("Dispatch an approved transport record once.".to_owned());
    }
    if detail.transit.version < 1 || input.expected_version != detail.transit.version {
        problems.push("Refresh the transport record before continuing.".to_owned());
    }
    if !date_ok(&input.date) {
        problems.push("Choose a valid dispatch date.".to_owned());
    }
    if !(3..=160).contains(&input.tracking_reference.trim().chars().count()) {
        problems.push("Tracking reference needs between 3 and 160 characters.".to_owned());
    }
    if !(5..=2000).contains(&input.evidence.trim().chars().count()) {
        problems.push("Evidence needs between 5 and 2000 characters.".to_owned());
    }
    problems
}

pub fn transit_cancel_input(version: i64, reason: &str) -> TransitCancelInput {
    TransitCancelInput {
        expected_version: version,
        reason: reason.trim().to_owned(),
    }
}

pub fn transit_cancel_problems(detail: &TransitDetail, input: &TransitCancelInput) -> Vec<String> {
    let mut problems = Vec::new();
    if detail.transit.status != "awaiting_dispatch" {
        problems.push("Only a transport awaiting dispatch can be cancelled.".to_owned());
    }
    if detail.transit.version < 1 || input.expected_version != detail.transit.version {
        problems.push("Refresh the transport record before continuing.".to_owned());
    }
    if !(5..=2000).contains(&input.reason.trim().chars().count()) {
        problems.push("Cancellation reason needs between 5 and 2000 characters.".to_owned());
    }
    problems
}

fn transit_outcome_problems(
    detail: &TransitDetail,
    date: &str,
    evidence: &str,
    line_id: &str,
    quantity: &str,
    allocations: &[TransitLotAllocationInput],
) -> Vec<String> {
    let mut problems = Vec::new();
    if detail.transit.status != "in_transit" {
        problems.push("Record outcomes only against goods in transit.".to_owned());
    }
    if detail.transit.version < 1 {
        problems.push("Refresh the transport record before continuing.".to_owned());
    }
    if !date_ok(date) {
        problems.push("Choose a valid business date.".to_owned());
    } else if let Some(dispatched) = &detail.transit.dispatch_date {
        if date < dispatched.as_str() {
            problems.push("The date cannot precede dispatch.".to_owned());
        }
    }
    if !(5..=2000).contains(&evidence.trim().chars().count()) {
        problems.push("Evidence needs between 5 and 2000 characters.".to_owned());
    }
    let Some(line) = detail.lines.iter().find(|item| item.id == line_id.trim()) else {
        problems.push("Choose a current transport line.".to_owned());
        return problems;
    };
    let unresolved = transit_line_unresolved(line);
    let parsed = parse_milli(quantity.trim());
    match parsed {
        Some(value) if value > 0 => {
            if value > unresolved {
                problems.push(
                    "Quantity must be within the unresolved transport balance.".to_owned(),
                );
            }
        }
        _ => problems.push(
            "Quantity must be a positive number with up to 3 decimal places.".to_owned(),
        ),
    }
    let lots = transit_lots_for(detail, &line.id);
    if lots.is_empty() {
        if !allocations.is_empty() {
            problems.push(
                "Remove lot allocations — this product is not lot or serial tracked.".to_owned(),
            );
        }
        return problems;
    }
    if allocations.is_empty() {
        problems.push("Select the physical lot or serial quantities.".to_owned());
        return problems;
    }
    let mut seen: Vec<String> = Vec::new();
    let mut total: i64 = 0;
    let mut totals_ok = parsed.is_some();
    for allocation in allocations {
        let lot_id = allocation.transit_lot_id.trim();
        if seen.iter().any(|seen_id| seen_id == lot_id) {
            problems.push("Use each lot or serial once.".to_owned());
        }
        seen.push(lot_id.to_owned());
        let lot = lots.iter().find(|item| item.id == lot_id);
        if lot.is_none() {
            problems.push("Choose a lot or serial assigned to this transport line.".to_owned());
        }
        match parse_milli(allocation.quantity.trim()) {
            Some(value) if value > 0 => {
                total = total.saturating_add(value);
                if let Some(lot) = lot {
                    if value > transit_lot_available(lot) {
                        problems.push(
                            "Lot quantity must be within its undisputed transport balance."
                                .to_owned(),
                        );
                    }
                    if line.tracking_mode == "serial" && value != 1000 {
                        problems.push("Each serial must be exactly one unit.".to_owned());
                    }
                }
            }
            _ => {
                totals_ok = false;
                problems.push(
                    "Allocation quantity must be positive with up to 3 decimal places.".to_owned(),
                );
            }
        }
    }
    if totals_ok && Some(total) != parsed {
        problems.push("Lot quantities must equal the outcome quantity.".to_owned());
    }
    problems
}

fn transit_allocations_input(
    allocations: &[(String, String)],
) -> Vec<TransitLotAllocationInput> {
    allocations
        .iter()
        .map(|(lot_id, quantity)| TransitLotAllocationInput {
            transit_lot_id: lot_id.trim().to_owned(),
            quantity: quantity.trim().to_owned(),
        })
        .collect()
}

pub fn transit_receive_input(
    version: i64,
    date: &str,
    evidence: &str,
    line_id: &str,
    quantity: &str,
    allocations: &[(String, String)],
) -> TransitReceiveInput {
    TransitReceiveInput {
        expected_version: version,
        date: date.trim().to_owned(),
        evidence: evidence.trim().to_owned(),
        lines: vec![TransitReceiveLineInput {
            line_id: line_id.trim().to_owned(),
            quantity: quantity.trim().to_owned(),
            allocations: transit_allocations_input(allocations),
        }],
    }
}

pub fn transit_receive_problems(detail: &TransitDetail, input: &TransitReceiveInput) -> Vec<String> {
    let mut problems = Vec::new();
    if detail.transit.version < 1 || input.expected_version != detail.transit.version {
        problems.push("Refresh the transport record before continuing.".to_owned());
    }
    if !(1..=20).contains(&input.lines.len()) {
        problems.push("Receive between one and twenty transport lines.".to_owned());
        return problems;
    }
    let mut seen: Vec<String> = Vec::new();
    for line in &input.lines {
        if seen.iter().any(|seen_id| seen_id == line.line_id.trim()) {
            problems.push("Receive each transport line once.".to_owned());
        }
        seen.push(line.line_id.trim().to_owned());
        problems.extend(transit_outcome_problems(
            detail,
            &input.date,
            &input.evidence,
            &line.line_id,
            &line.quantity,
            &line.allocations,
        ));
    }
    problems
}

pub fn transit_loss_input(
    version: i64,
    date: &str,
    evidence: &str,
    line_id: &str,
    quantity: &str,
    allocations: &[(String, String)],
) -> TransitLossInput {
    TransitLossInput {
        expected_version: version,
        date: date.trim().to_owned(),
        line_id: line_id.trim().to_owned(),
        quantity: quantity.trim().to_owned(),
        allocations: transit_allocations_input(allocations),
        evidence: evidence.trim().to_owned(),
    }
}

pub fn transit_loss_problems(detail: &TransitDetail, input: &TransitLossInput) -> Vec<String> {
    let mut problems = Vec::new();
    if detail.transit.version < 1 || input.expected_version != detail.transit.version {
        problems.push("Refresh the transport record before continuing.".to_owned());
    }
    problems.extend(transit_outcome_problems(
        detail,
        &input.date,
        &input.evidence,
        &input.line_id,
        &input.quantity,
        &input.allocations,
    ));
    problems
}

pub fn transit_decide_input(
    version: i64,
    date: &str,
    proposal_id: &str,
    decision: &str,
    period_id: &str,
    expense_account_id: &str,
    evidence: &str,
) -> TransitLossDecisionInput {
    let period = period_id.trim();
    let account = expense_account_id.trim();
    TransitLossDecisionInput {
        expected_version: version,
        date: date.trim().to_owned(),
        proposal_id: proposal_id.trim().to_owned(),
        decision: decision.trim().to_owned(),
        expense_account_id: if account.is_empty() {
            None
        } else {
            Some(account.to_owned())
        },
        period_id: if period.is_empty() {
            None
        } else {
            Some(period.to_owned())
        },
        evidence: evidence.trim().to_owned(),
    }
}

pub fn transit_decide_problems(
    detail: &TransitDetail,
    input: &TransitLossDecisionInput,
) -> Vec<String> {
    let mut problems = Vec::new();
    if detail.transit.status != "in_transit" {
        problems.push("Decide discrepancies only while goods are in transit.".to_owned());
    }
    if detail.transit.version < 1 || input.expected_version != detail.transit.version {
        problems.push("Refresh the transport record before continuing.".to_owned());
    }
    if !date_ok(&input.date) {
        problems.push("Choose a valid decision date.".to_owned());
    } else if let Some(dispatched) = &detail.transit.dispatch_date {
        if input.date.as_str() < dispatched.as_str() {
            problems.push("The decision cannot precede dispatch.".to_owned());
        }
    }
    let proposal = transit_pending_losses(detail)
        .iter()
        .find(|event| event.id == input.proposal_id.trim())
        .cloned();
    match &proposal {
        Some(event) => {
            if date_ok(&input.date) && input.date.as_str() < event.movement_date.as_str() {
                problems.push("The decision cannot precede its proposal.".to_owned());
            }
        }
        None => problems.push("Refresh the pending discrepancy before continuing.".to_owned()),
    }
    if !matches!(input.decision.as_str(), "approve" | "reject") {
        problems.push("Choose approve or reject.".to_owned());
    }
    if input.decision == "approve" {
        let period_ok = input
            .period_id
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty() && value.trim().len() <= 200);
        let account_ok = input
            .expense_account_id
            .as_deref()
            .is_some_and(|value| !value.trim().is_empty() && value.trim().len() <= 200);
        if !period_ok || !account_ok {
            problems.push("Select the open period and loss expense account.".to_owned());
        }
    }
    if !(5..=2000).contains(&input.evidence.trim().chars().count()) {
        problems.push("Evidence needs between 5 and 2000 characters.".to_owned());
    }
    problems
}

pub fn transit_lot_label(lot: &TransitLot) -> String {
    let base = lot
        .serial_number
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| lot.lot_code.as_deref().filter(|value| !value.trim().is_empty()))
        .unwrap_or(lot.id.as_str())
        .to_owned();
    let mut text = format!("{base} · {} available", plain_milli(transit_lot_available(lot)));
    if let Some(expiry) = &lot.expiry_date {
        text.push_str(&format!(" · expires {expiry}"));
    }
    text
}

fn mint_transit_key(attempt: u64) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("supply-transit-{nonce}-{attempt}"))
}

pub fn promise_ready(detail: &PromiseDetail) -> bool {
    detail.can_record && detail.order.version >= 1
}

pub fn promise_replay_held(
    held_id: Option<&str>,
    order_id: &str,
    error: Option<&SupplyError>,
) -> bool {
    held_id == Some(order_id) && error.is_some_and(retryable)
}

pub fn promise_line_label(line: &PromiseLine) -> String {
    let label = join_bits(&[&line.description, &line.sku]);
    if label.is_empty() {
        line.product_id.clone()
    } else {
        label
    }
}

pub fn promise_open_lines(history: &PromiseHistory) -> Vec<PromiseOpenLine> {
    history
        .open
        .iter()
        .filter(|line| line.remaining_milli > 0)
        .cloned()
        .collect()
}

pub fn promise_schedule_for(
    history: &PromiseHistory,
    promise_id: &str,
) -> Vec<PromiseScheduleLine> {
    history
        .schedule
        .iter()
        .filter(|line| line.promise_id == promise_id)
        .cloned()
        .collect()
}

pub fn promise_open_late(line: &PromiseOpenLine, due_date: &str) -> bool {
    line.promised_date.as_str() > due_date
}

pub fn promise_problems(
    kind: &str,
    version: i64,
    confirmation_date: &str,
    supplier_reference: &str,
    evidence: &str,
    lines: &[(String, String, String)],
) -> Vec<String> {
    let mut problems = Vec::new();
    if kind != "confirmed" && kind != "withdrawn" {
        problems.push("Choose a supplier confirmation or withdrawal.".to_owned());
    }
    if version < 1 {
        problems.push("Refresh the purchase order before recording a promise.".to_owned());
    }
    if !date_ok(confirmation_date) {
        problems.push("Choose a valid supplier confirmation date.".to_owned());
    }
    if !(3..=160).contains(&supplier_reference.trim().chars().count()) {
        problems.push("Enter a supplier reference between 3 and 160 characters.".to_owned());
    }
    if !(5..=2000).contains(&evidence.trim().chars().count()) {
        problems.push("Enter supplier evidence between 5 and 2000 characters.".to_owned());
    }
    if kind == "withdrawn" && !lines.is_empty() {
        problems.push("A supplier withdrawal must not carry promised quantities.".to_owned());
    }
    if kind == "confirmed" {
        if lines.is_empty() || lines.len() > 100 {
            problems.push("Record at least one promised quantity.".to_owned());
        }
        for (_, quantity, promised_date) in lines {
            if !quantity_ok(quantity) || parse_milli(quantity) == Some(0) {
                problems.push(
                    "Promised quantity must be a positive number with up to 3 decimal places."
                        .to_owned(),
                );
            }
            if !date_ok(promised_date)
                || (date_ok(confirmation_date) && promised_date.trim() < confirmation_date.trim())
            {
                problems.push(
                    "Each promised date must be on or after the supplier confirmation date."
                        .to_owned(),
                );
            }
        }
    }
    problems
}

pub fn promise_input(
    kind: &str,
    version: i64,
    confirmation_date: &str,
    supplier_reference: &str,
    evidence: &str,
    lines: &[(String, String, String)],
) -> PromiseRecordInput {
    PromiseRecordInput {
        expected_version: version,
        kind: kind.trim().to_owned(),
        confirmation_date: confirmation_date.trim().to_owned(),
        supplier_reference: supplier_reference.trim().to_owned(),
        evidence: evidence.trim().to_owned(),
        lines: if kind.trim() == "confirmed" {
            lines
                .iter()
                .map(
                    |(order_line_id, quantity, promised_date)| PromiseRecordLine {
                        order_line_id: order_line_id.trim().to_owned(),
                        quantity: quantity.trim().to_owned(),
                        promised_date: promised_date.trim().to_owned(),
                    },
                )
                .collect()
        } else {
            Vec::new()
        },
    }
}

fn mint_promise_key(attempt: u64) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("supply-promise-{nonce}-{attempt}"))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CountSaveAllocationDraft {
    pub lot_id: String,
    pub lot_code: String,
    pub serial_number: String,
    pub manufactured_date: String,
    pub expiry_date: String,
    pub counted_quantity: String,
    pub unit_cost: String,
}

impl CountSaveAllocationDraft {
    pub fn empty() -> Self {
        Self {
            lot_id: String::new(),
            lot_code: String::new(),
            serial_number: String::new(),
            manufactured_date: String::new(),
            expiry_date: String::new(),
            counted_quantity: String::new(),
            unit_cost: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CountSaveLineDraft {
    pub product_id: String,
    pub counted_quantity: String,
    pub unit_cost: String,
    pub allocations: Vec<CountSaveAllocationDraft>,
}

impl CountSaveLineDraft {
    pub fn empty() -> Self {
        Self {
            product_id: String::new(),
            counted_quantity: String::new(),
            unit_cost: String::new(),
            allocations: Vec::new(),
        }
    }
}

pub fn count_warehouse_options(options: &StockCountOptions) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for item in &options.warehouses {
        if out.iter().any(|(id, _)| id == &item.id) {
            continue;
        }
        let label = if item.name.trim().is_empty() {
            item.id.clone()
        } else {
            item.name.clone()
        };
        out.push((item.id.clone(), label));
    }
    out
}

pub fn count_product_options(options: &StockCountOptions) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for item in &options.products {
        if out.iter().any(|(id, _)| id == &item.id) {
            continue;
        }
        let label = join_bits(&[&item.sku, &item.name]);
        let label = if label.is_empty() {
            item.id.clone()
        } else {
            label
        };
        out.push((item.id.clone(), label));
    }
    out
}

pub fn count_tracking(options: &StockCountOptions, product_id: &str) -> String {
    options
        .products
        .iter()
        .find(|item| item.id == product_id)
        .map(|item| item.tracking_mode.clone())
        .unwrap_or_default()
}

pub fn count_stock<'a>(
    options: &'a StockCountOptions,
    warehouse_id: &str,
    product_id: &str,
) -> Option<&'a CountStockOption> {
    options
        .stock
        .iter()
        .find(|item| item.warehouse_id == warehouse_id && item.product_id == product_id)
}

pub fn count_save_ready(detail: &StockCountDetail) -> bool {
    matches!(detail.count.status.as_str(), "draft" | "rejected")
        && detail.count.version >= 1
        && detail.quality_hold_id.is_none()
}

pub fn count_seed_drafts(seed: &StockCountSaveSeed) -> Vec<CountSaveLineDraft> {
    seed.lines
        .iter()
        .map(|line| CountSaveLineDraft {
            product_id: line.product_id.clone(),
            counted_quantity: plain_milli(line.counted_quantity_milli),
            unit_cost: line.unit_cost_minor.map(plain_minor).unwrap_or_default(),
            allocations: line
                .lots
                .iter()
                .map(|lot| CountSaveAllocationDraft {
                    lot_id: lot.lot_id.clone().unwrap_or_default(),
                    lot_code: lot.lot_code.clone().unwrap_or_default(),
                    serial_number: lot.serial_number.clone().unwrap_or_default(),
                    manufactured_date: lot.manufactured_date.clone().unwrap_or_default(),
                    expiry_date: lot.expiry_date.clone().unwrap_or_default(),
                    counted_quantity: plain_milli(lot.counted_quantity_milli),
                    unit_cost: lot.unit_cost_minor.map(plain_minor).unwrap_or_default(),
                })
                .collect(),
        })
        .collect()
}

pub fn count_save_problems(
    warehouse_id: &str,
    count_date: &str,
    reason: &str,
    expected_version: Option<i64>,
    revising: bool,
    lines: &[CountSaveLineDraft],
    options: &StockCountOptions,
) -> Vec<String> {
    let mut problems = Vec::new();
    if warehouse_id.trim().is_empty() {
        problems.push("Choose a warehouse.".to_owned());
    }
    if !date_ok(count_date.trim()) {
        problems.push("Choose a valid count date.".to_owned());
    }
    if !(5..=2000).contains(&reason.trim().chars().count()) {
        problems.push("Reason needs between 5 and 2000 characters.".to_owned());
    }
    let version_ok = match (revising, expected_version) {
        (true, Some(version)) => version >= 1,
        (false, None) => true,
        _ => false,
    };
    if !version_ok {
        problems.push("Refresh the stock count before continuing.".to_owned());
    }
    if lines.is_empty() || lines.len() > 50 {
        problems.push("Count between one and fifty products.".to_owned());
    }
    let mut seen: Vec<String> = Vec::new();
    for line in lines {
        let product_id = line.product_id.trim();
        if product_id.is_empty() {
            problems.push("Each line needs a product.".to_owned());
            continue;
        }
        if seen.iter().any(|seen_id| seen_id == product_id) {
            problems.push("Count each product once.".to_owned());
        }
        seen.push(product_id.to_owned());
        let tracking = count_tracking(options, product_id);
        if tracking.is_empty() {
            problems.push("Choose a product from the current options.".to_owned());
            continue;
        }
        let counted = parse_milli(line.counted_quantity.trim());
        if counted.is_none() {
            problems
                .push("Counted quantity must be a number with up to 3 decimal places.".to_owned());
        }
        let cost = line.unit_cost.trim();
        if !cost.is_empty() && parse_minor(cost).is_none() {
            problems.push("Unit cost must be a number with up to 2 decimal places.".to_owned());
        }
        if tracking == "none" {
            if !line.allocations.is_empty() {
                problems.push(
                    "Remove lot allocations — this product is not lot or serial tracked."
                        .to_owned(),
                );
            }
            if matches!(counted, Some(value) if value > 0) {
                let on_hand = count_stock(options, warehouse_id.trim(), product_id)
                    .map(|stock| stock.quantity_milli)
                    .unwrap_or(0);
                if on_hand == 0 && parse_minor(cost).is_none_or(|minor| minor <= 0) {
                    problems.push(
                        "Enter a verified unit cost for stock without an existing value."
                            .to_owned(),
                    );
                }
            }
            continue;
        }
        if line.allocations.is_empty() || line.allocations.len() > 500 {
            problems.push("Add each lot or serial counted for this product.".to_owned());
            continue;
        }
        let mut identities: Vec<String> = Vec::new();
        let mut total: i64 = 0;
        let mut totals_ok = counted.is_some();
        for allocation in &line.allocations {
            let alloc_counted = parse_milli(allocation.counted_quantity.trim());
            match alloc_counted {
                Some(value) => total = total.saturating_add(value),
                None => {
                    totals_ok = false;
                    problems.push(
                        "Each lot or serial quantity must be a number with up to 3 decimal places."
                            .to_owned(),
                    );
                }
            }
            let identity = if tracking == "serial" {
                allocation.serial_number.trim()
            } else {
                allocation.lot_code.trim()
            };
            if identity.is_empty() {
                problems.push(
                    if tracking == "serial" {
                        "Enter the serial number found during the count."
                    } else {
                        "Enter the lot code found during the count."
                    }
                    .to_owned(),
                );
            } else if identities
                .iter()
                .any(|seen_id| seen_id == &identity.to_lowercase())
            {
                problems
                    .push("Each lot code or serial number may appear once per product.".to_owned());
            } else {
                identities.push(identity.to_lowercase());
            }
            if tracking == "serial" {
                if let Some(value) = alloc_counted {
                    if value != 0 && value != 1000 {
                        problems.push(
                            "Each serial number must be counted as zero or one unit.".to_owned(),
                        );
                    }
                }
            }
            let alloc_cost = allocation.unit_cost.trim();
            if !alloc_cost.is_empty() && parse_minor(alloc_cost).is_none() {
                problems
                    .push("Lot unit cost must be a number with up to 2 decimal places.".to_owned());
            }
            if !allocation.manufactured_date.trim().is_empty()
                && !date_ok(allocation.manufactured_date.trim())
            {
                problems.push("Use a valid manufactured date.".to_owned());
            }
            if !allocation.expiry_date.trim().is_empty() && !date_ok(allocation.expiry_date.trim())
            {
                problems.push("Use a valid expiry date.".to_owned());
            }
            if allocation.lot_id.trim().is_empty() {
                if alloc_counted == Some(0) {
                    problems.push(
                        "A newly found lot or serial must have a positive counted quantity."
                            .to_owned(),
                    );
                } else if matches!(alloc_counted, Some(value) if value > 0)
                    && parse_minor(alloc_cost).is_none_or(|minor| minor <= 0)
                {
                    problems.push(
                        "Enter a verified unit cost for a newly found lot or serial.".to_owned(),
                    );
                }
            }
        }
        if totals_ok && Some(total) != counted {
            problems.push("The lot or serial quantities must equal the product count.".to_owned());
        }
    }
    problems
}

fn opt_trimmed(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

pub fn count_save_input(
    warehouse_id: &str,
    count_date: &str,
    reason: &str,
    expected_version: Option<i64>,
    lines: &[CountSaveLineDraft],
) -> StockCountSaveInput {
    StockCountSaveInput {
        warehouse_id: warehouse_id.trim().to_owned(),
        count_date: count_date.trim().to_owned(),
        reason: reason.trim().to_owned(),
        expected_version,
        lines: lines
            .iter()
            .map(|line| StockCountSaveLine {
                product_id: line.product_id.trim().to_owned(),
                counted_quantity: line.counted_quantity.trim().to_owned(),
                unit_cost: opt_trimmed(&line.unit_cost),
                allocations: line
                    .allocations
                    .iter()
                    .map(|allocation| StockCountSaveAllocation {
                        lot_id: opt_trimmed(&allocation.lot_id),
                        lot_code: opt_trimmed(&allocation.lot_code),
                        serial_number: opt_trimmed(&allocation.serial_number),
                        manufactured_date: opt_trimmed(&allocation.manufactured_date),
                        expiry_date: opt_trimmed(&allocation.expiry_date),
                        counted_quantity: allocation.counted_quantity.trim().to_owned(),
                        unit_cost: opt_trimmed(&allocation.unit_cost),
                    })
                    .collect(),
            })
            .collect(),
    }
}

fn mint_save_key(attempt: u64) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("supply-count-save-{nonce}-{attempt}"))
}

fn mint_count_key(attempt: u64) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("supply-count-{nonce}-{attempt}"))
}

fn tile<T>(value: View<T>, of: impl Fn(&T) -> usize) -> (String, String) {
    match value {
        View::Wait => ("…".to_owned(), "Loading".to_owned()),
        View::Fail(error) => ("!".to_owned(), error_line(error)),
        View::Ready(page) => (of(page).to_string(), "Loaded".to_owned()),
    }
}

fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "sup-head",
            p { class: "sup-eyebrow", "Supply · {slug}" }
            h1 { class: "sup-title", "{title}" }
        }
    }
}

fn fail_block(error: &SupplyError, retry: Callback<()>) -> Element {
    if *error == SupplyError::Forbidden {
        rsx! {
            div { class: "sup-signin", role: "alert",
                p { class: "sup-signin-title", "No permission" }
                p { class: "sup-muted", "{error_line(error)}" }
                button {
                    class: "sup-btn sup-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else if *error == SupplyError::Unauthorized {
        rsx! {
            div { class: "sup-signin", role: "alert",
                p { class: "sup-signin-title", "Sign-in required" }
                p { class: "sup-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "sup-btn sup-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "sup-load-error",
                p { class: "sup-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "sup-btn sup-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

fn rfq_detail(rfq: &Rfq) -> Element {
    rsx! {
        dl { class: "sup-fields",
            div { class: "sup-field", dt { "Title" } dd { "{rfq.title}" } }
            div { class: "sup-field", dt { "Status" } dd { "{rfq.status}" } }
            div { class: "sup-field", dt { "Currency" } dd { "{rfq.currency}" } }
            div { class: "sup-field", dt { "Needed" } dd { "{rfq.needed_date}" } }
        }
    }
}

fn bill_detail(bill: &Bill) -> Element {
    rsx! {
        dl { class: "sup-fields",
            div { class: "sup-field", dt { "Reference" } dd { "{bill.reference}" } }
            div { class: "sup-field", dt { "Supplier" } dd { "{bill.supplier}" } }
            div { class: "sup-field", dt { "Order" } dd { "{bill.order_number}" } }
            div { class: "sup-field", dt { "Total" } dd { "{money(bill.total_minor, &bill.currency)}" } }
            div { class: "sup-field", dt { "State" } dd { "{bill.state}" } }
        }
    }
}

fn stock_detail_view(item: &Availability) -> Element {
    rsx! {
        dl { class: "sup-fields",
            div { class: "sup-field", dt { "Product" } dd { "{item.name}" } }
            div { class: "sup-field", dt { "SKU" } dd { "{item.sku}" } }
            div { class: "sup-field", dt { "Warehouse" } dd { "{item.warehouse_name}" } }
            div { class: "sup-field", dt { "Unit" } dd { "{item.unit}" } }
            div { class: "sup-field", dt { "Tracking" } dd { "{item.tracking_mode}" } }
            div { class: "sup-field", dt { "On hand" } dd { "{qty_text(item.quantity_milli, &item.unit)}" } }
            div { class: "sup-field", dt { "Reserved" } dd { "{qty_text(item.reserved_milli, &item.unit)}" } }
            div { class: "sup-field", dt { "Quarantined" } dd { "{qty_text(item.quarantined_milli, &item.unit)}" } }
            div { class: "sup-field", dt { "In transit" } dd { "{qty_text(item.in_transit_milli, &item.unit)}" } }
            div { class: "sup-field", dt { "Available" } dd { "{qty_text(item.available_milli, &item.unit)}" } }
            div { class: "sup-field", dt { "Value" } dd { "{plain_minor(item.value_minor)}" } }
            div { class: "sup-field", dt { "Version" } dd { "{item.version}" } }
        }
    }
}

fn movement_detail_view(item: &Movement) -> Element {
    rsx! {
        dl { class: "sup-fields",
            div { class: "sup-field", dt { "SKU" } dd { "{item.sku}" } }
            div { class: "sup-field", dt { "Warehouse" } dd { "{item.warehouse_name}" } }
            div { class: "sup-field", dt { "Quantity" } dd { "{qty_text(item.quantity_milli, \"\")}" } }
            div { class: "sup-field", dt { "Value" } dd { "{plain_minor(item.value_minor)}" } }
            div { class: "sup-field", dt { "Movement date" } dd { "{item.movement_date}" } }
            div { class: "sup-field", dt { "Source" } dd { "{item.source_type}" } }
            div { class: "sup-field", dt { "Source record" } dd { "{item.source_id}" } }
            div { class: "sup-field", dt { "Order" } dd { "{item.order_number}" } }
            div { class: "sup-field", dt { "Fulfilled" } dd { "{item.fulfillment_date}" } }
        }
    }
}

fn lot_detail_view(lot: &StockRegisterLot, currency: &str) -> Element {
    let code = lot
        .lot_code
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or("—");
    let serial = lot
        .serial_number
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or("—");
    let manufactured = lot
        .manufactured_date
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or("—");
    let expiry = lot
        .expiry_date
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or("—");
    let quality = lot
        .quality_status
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or("—");
    rsx! {
        dl { class: "sup-fields",
            div { class: "sup-field", dt { "SKU" } dd { "{lot.sku}" } }
            div { class: "sup-field", dt { "Warehouse" } dd { "{lot.warehouse_name}" } }
            div { class: "sup-field", dt { "Tracking" } dd { "{lot.tracking_mode}" } }
            div { class: "sup-field", dt { "Lot code" } dd { "{code}" } }
            div { class: "sup-field", dt { "Serial" } dd { "{serial}" } }
            div { class: "sup-field", dt { "Manufactured" } dd { "{manufactured}" } }
            div { class: "sup-field", dt { "Expiry" } dd { "{expiry}" } }
            div { class: "sup-field", dt { "Status" } dd { "{lot.status}" } }
            div { class: "sup-field", dt { "Quality status" } dd { "{quality}" } }
            div { class: "sup-field", dt { "On hand" } dd { "{qty_text(lot.quantity_milli, \"\")}" } }
            div { class: "sup-field", dt { "Quality held" } dd { "{qty_text(lot.quality_hold_milli, \"\")}" } }
            div { class: "sup-field", dt { "Value" } dd { "{money(lot.value_minor, currency)}" } }
            div { class: "sup-field", dt { "Version" } dd { "{lot.version}" } }
        }
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "sup-empty",
            p { class: "sup-empty-title", "{title}" }
            p { class: "sup-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

fn movement_rows_view(
    items: Vec<Movement>,
    picked: Option<String>,
    on_pick: Callback<String>,
) -> Element {
    rsx! {
        div { class: "sup-rows",
            for item in items {
                {
                    let row = movement_row(&item);
                    let id = item.id.clone();
                    let active = picked.as_ref() == Some(&item.id);
                    rsx! {
                        button {
                            key: "{item.id}",
                            class: if active { "sup-row sup-row-active" } else { "sup-row" },
                            aria_pressed: if active { "true" } else { "false" },
                            onclick: move |_| on_pick.call(id.clone()),
                            span {
                                span { class: "sup-row-title", "{row.title}" }
                                span { class: "sup-row-sub", "{row.sub}" }
                            }
                            span { class: "sup-row-tag", "{row.tag}" }
                        }
                    }
                }
            }
        }
    }
}

pub fn rfq_actions(detail: &RfqDetail) -> Vec<(String, String)> {
    let mut actions: Vec<(String, String)> = Vec::new();
    let status = detail.rfq.status.as_str();
    if status == "collecting" && detail.can_prepare && !detail.current.is_empty() {
        actions.push(("submit".to_owned(), "Submit award for independent review".to_owned()));
    }
    if status == "review" && detail.can_approve {
        actions.push(("approve".to_owned(), "Approve supplier award".to_owned()));
    }
    if matches!(status, "review" | "approved") && detail.can_approve {
        actions.push(("return".to_owned(), "Return to collect revised offers".to_owned()));
    }
    if matches!(status, "collecting" | "review" | "approved") && detail.can_cancel != Some(false) {
        actions.push(("cancel".to_owned(), "Cancel quotation request".to_owned()));
    }
    actions
}

pub fn rfq_offer_ready(detail: &RfqDetail) -> bool {
    detail.can_prepare
        && detail.rfq.status == "collecting"
        && detail.version >= 1
        && !detail.source_blocked
        && !detail.lines.is_empty()
}

pub fn rfq_act_replay_held(
    held_id: Option<&str>,
    rfq_id: &str,
    error: Option<&SupplyError>,
) -> bool {
    held_id == Some(rfq_id) && error.is_some_and(retryable)
}

pub fn rfq_act_pending_blocked(held_id: Option<&str>, rfq_id: &str, pending: bool) -> bool {
    held_id == Some(rfq_id) && pending
}

pub fn tax_bps_of(percent: &str) -> Option<i64> {
    let trimmed = percent.trim();
    if !money_ok(trimmed) {
        return None;
    }
    parse_minor(trimmed).filter(|bps| (0..=10_000).contains(bps))
}

pub fn supplier_options(items: &[RfqSupplierOption]) -> Vec<(String, String)> {
    items
        .iter()
        .map(|item| {
            let label = if item.name.trim().is_empty() {
                item.id.clone()
            } else {
                item.name.clone()
            };
            (item.id.clone(), label)
        })
        .collect()
}

pub fn current_offer_options(detail: &RfqDetail) -> Vec<(String, String)> {
    detail
        .current
        .iter()
        .map(|offer| {
            let label = join_bits(&[&offer.supplier_name, &offer.reference]);
            let label = if label.is_empty() {
                offer.id.clone()
            } else {
                label
            };
            (offer.id.clone(), label)
        })
        .collect()
}

pub fn rfq_offer_line_label(line: &RfqDetailLine) -> String {
    let title = if !line.description.trim().is_empty() {
        line.description.clone()
    } else if !line.product_id.trim().is_empty() {
        line.product_id.clone()
    } else {
        line.id.clone()
    };
    format!("{title} · {}", qty_text(line.quantity_milli, &line.unit))
}

pub fn rfq_transition_problems(
    detail: &RfqDetail,
    action: &str,
    offer_id: &str,
    reason: &str,
) -> Vec<String> {
    let mut problems = Vec::new();
    let allowed = rfq_actions(detail)
        .iter()
        .any(|(value, _)| value == action.trim());
    if !allowed {
        problems.push("Choose an available action.".to_owned());
    }
    if detail.version < 1 {
        problems.push("Refresh the request before deciding.".to_owned());
    }
    if action.trim() == "submit"
        && !detail
            .current
            .iter()
            .any(|offer| offer.id == offer_id.trim())
    {
        problems.push("Select a current supplier offer.".to_owned());
    }
    if !(3..=2000).contains(&reason.trim().chars().count()) {
        problems.push("Reason needs at least 3 characters.".to_owned());
    }
    problems
}

pub fn rfq_transition_input(
    action: &str,
    version: i64,
    offer_id: &str,
    reason: &str,
) -> RfqTransitionInput {
    let offer = offer_id.trim();
    RfqTransitionInput {
        action: action.trim().to_owned(),
        expected_version: version,
        offer_id: if offer.is_empty() { None } else { Some(offer.to_owned()) },
        reason: reason.trim().to_owned(),
    }
}

pub fn rfq_offer_problems(
    detail: &RfqDetail,
    supplier_id: &str,
    reference: &str,
    evidence: &str,
    arrival_date: &str,
    valid_until: &str,
    lines: &[(String, String, i64)],
) -> Vec<String> {
    let mut problems = Vec::new();
    if detail.version < 1 {
        problems.push("Refresh the request before recording an offer.".to_owned());
    }
    if supplier_id.trim().is_empty() {
        problems.push("Choose a supplier.".to_owned());
    }
    if !(3..=2000).contains(&reference.trim().chars().count()) {
        problems.push("Reference needs at least 3 characters.".to_owned());
    }
    if !(3..=2000).contains(&evidence.trim().chars().count()) {
        problems.push("Evidence needs at least 3 characters.".to_owned());
    }
    if !date_ok(arrival_date.trim()) {
        problems.push("Choose a valid arrival date.".to_owned());
    }
    if !date_ok(valid_until.trim()) {
        problems.push("Choose a valid quote expiry date.".to_owned());
    }
    let mut wanted: Vec<&str> = detail.lines.iter().map(|line| line.id.as_str()).collect();
    let mut quoted: Vec<&str> = lines.iter().map(|(line_id, _, _)| line_id.trim()).collect();
    wanted.sort_unstable();
    quoted.sort_unstable();
    if quoted != wanted {
        problems.push("Quote every demand line exactly once.".to_owned());
    }
    for (_, price, tax_bps) in lines {
        if !money_ok(price.trim()) {
            problems.push("Offer price must be an amount with up to 2 decimal places.".to_owned());
        }
        if !(0..=10_000).contains(tax_bps) {
            problems.push("Offer tax must be between 0 and 100 percent.".to_owned());
        }
    }
    problems
}

pub fn rfq_offer_input(
    version: i64,
    supplier_id: &str,
    reference: &str,
    evidence: &str,
    arrival_date: &str,
    valid_until: &str,
    lines: &[(String, String, i64)],
) -> RfqOfferInput {
    RfqOfferInput {
        expected_version: version,
        supplier_id: supplier_id.trim().to_owned(),
        reference: reference.trim().to_owned(),
        evidence: evidence.trim().to_owned(),
        arrival_date: arrival_date.trim().to_owned(),
        valid_until: valid_until.trim().to_owned(),
        lines: lines
            .iter()
            .map(|(line_id, price, tax_bps)| RfqOfferLineInput {
                line_id: line_id.trim().to_owned(),
                price: price.trim().to_owned(),
                tax_bps: *tax_bps,
            })
            .collect(),
    }
}

pub fn landed_row(cost: &LandedCost) -> Row {
    Row {
        id: cost.id.clone(),
        title: if cost.number.trim().is_empty() {
            cost.id.clone()
        } else {
            cost.number.clone()
        },
        sub: join_bits(&[&cost.order_number, &cost.status]),
        tag: money(cost.amount_minor, &cost.currency),
    }
}

pub fn landed_rows(items: &[LandedCost]) -> Vec<Row> {
    items.iter().map(landed_row).collect()
}

pub fn landed_actions(status: &str) -> Vec<(String, String)> {
    match status {
        "submitted" => vec![
            ("approve".to_owned(), "Approve".to_owned()),
            ("reject".to_owned(), "Reject".to_owned()),
            ("cancel".to_owned(), "Cancel".to_owned()),
        ],
        "approved" => vec![("post".to_owned(), "Post".to_owned())],
        _ => Vec::new(),
    }
}

pub fn next_landed_status(action: &str) -> Option<&'static str> {
    match action {
        "approve" => Some("approved"),
        "reject" => Some("rejected"),
        "cancel" => Some("cancelled"),
        "post" => Some("posted"),
        _ => None,
    }
}

pub fn landed_ready(detail: &LandedCostDetail) -> bool {
    detail.cost.version >= 1
}

pub fn landed_transition_problems(action: &str, status: &str, version: i64, reason: &str) -> Vec<String> {
    let mut problems = Vec::new();
    if !landed_actions(status).iter().any(|(value, _)| value == action) {
        problems.push("This landed cost cannot take that action from its current status.".to_owned());
    }
    if version < 1 {
        problems.push("Refresh the landed cost before reviewing.".to_owned());
    }
    if !(3..=1000).contains(&reason.trim().chars().count()) {
        problems.push("Record a review reason between three and one thousand characters.".to_owned());
    }
    problems
}

pub fn landed_transition_input(action: &str, version: i64, reason: &str) -> LandedTransitionInput {
    LandedTransitionInput {
        action: action.trim().to_owned(),
        expected_version: version,
        reason: reason.trim().to_owned(),
    }
}

pub fn landed_create_problems(
    fulfillment_id: &str,
    cost_date: &str,
    description: &str,
    allocation_method: &str,
    amount: &str,
    credit_account_id: &str,
    blocker: Option<&str>,
    fulfillment_date: Option<&str>,
) -> Vec<String> {
    let mut problems = Vec::new();
    if fulfillment_id.trim().is_empty() {
        problems.push("Choose a posted purchase receipt.".to_owned());
    }
    if !date_ok(cost_date.trim()) {
        problems.push("Choose a valid landed cost date.".to_owned());
    } else if let Some(day) = fulfillment_date {
        if cost_date.trim() < day {
            problems.push("Landed cost date cannot precede the receipt.".to_owned());
        }
    }
    if !(5..=500).contains(&description.trim().chars().count()) {
        problems.push("Describe the landed cost between five and five hundred characters.".to_owned());
    }
    if !matches!(allocation_method.trim(), "quantity" | "receipt_value") {
        problems.push("Choose the quantity or receipt-value allocation basis.".to_owned());
    }
    let amount = amount.trim();
    let amount_ok = money_ok(amount)
        && amount.bytes().any(|byte| (b'1'..=b'9').contains(&byte));
    if !amount_ok {
        problems.push("Enter a positive landed cost amount with at most two decimal places.".to_owned());
    }
    if credit_account_id.trim().is_empty() {
        problems.push("Choose a credit account.".to_owned());
    }
    if let Some(message) = blocker {
        if !message.trim().is_empty() {
            problems.push(message.trim().to_owned());
        }
    }
    problems
}

pub fn landed_create_input(
    fulfillment_id: &str,
    cost_date: &str,
    description: &str,
    allocation_method: &str,
    amount: &str,
    credit_account_id: &str,
) -> LandedCreateInput {
    LandedCreateInput {
        fulfillment_id: fulfillment_id.trim().to_owned(),
        cost_date: cost_date.trim().to_owned(),
        description: description.trim().to_owned(),
        allocation_method: allocation_method.trim().to_owned(),
        amount: amount.trim().to_owned(),
        credit_account_id: credit_account_id.trim().to_owned(),
    }
}

pub fn landed_account_options(accounts: &[LandedAccount]) -> Vec<(String, String)> {
    accounts
        .iter()
        .map(|account| {
            let label = join_bits(&[&account.code, &account.name]);
            let label = if label.is_empty() { account.id.clone() } else { label };
            (account.id.clone(), label)
        })
        .collect()
}

pub fn reorder_status(policy: &ReorderPolicy) -> &'static str {
    if policy.proposed_reorder_point_milli.is_some() {
        "pending"
    } else if policy.retired_at.is_some() {
        "retired"
    } else if policy.current_reorder_point_milli.is_some() {
        "approved"
    } else {
        "unconfigured"
    }
}

pub fn reorder_actions(policy: &ReorderPolicy) -> Vec<(String, String)> {
    match reorder_status(policy) {
        "pending" => vec![
            ("approve".to_owned(), "Approve".to_owned()),
            ("reject".to_owned(), "Reject".to_owned()),
            ("withdraw".to_owned(), "Withdraw".to_owned()),
        ],
        "approved" => vec![("retire".to_owned(), "Retire".to_owned())],
        _ => Vec::new(),
    }
}

pub fn reorder_ready(policy: &ReorderPolicy) -> bool {
    policy.version >= 1
}

pub fn reorder_outcome_ok(action: &str, status: &str) -> bool {
    match action {
        "approve" => status == "approved",
        "retire" => status == "retired",
        "reject" | "withdraw" => matches!(status, "approved" | "unconfigured"),
        _ => false,
    }
}

pub fn reorder_existing<'a>(
    items: &'a [ReorderPolicy],
    warehouse_id: &str,
    product_id: &str,
) -> Option<&'a ReorderPolicy> {
    items.iter().find(|item| {
        item.warehouse_id == warehouse_id.trim() && item.product_id == product_id.trim()
    })
}

pub fn reorder_row(policy: &ReorderPolicy) -> Row {
    let title = join_bits(&[&policy.sku, &policy.product_name]);
    let title = if title.is_empty() {
        policy.product_id.clone()
    } else {
        title
    };
    let tag = match (
        policy.current_reorder_point_milli,
        policy.proposed_reorder_point_milli,
    ) {
        (_, Some(proposed)) => format!("proposed {}", qty_text(proposed, &policy.unit)),
        (Some(current), None) => qty_text(current, &policy.unit),
        (None, None) => "not set".to_owned(),
    };
    Row {
        id: policy.id.clone(),
        title,
        sub: join_bits(&[&policy.warehouse_name, reorder_status(policy)]),
        tag,
    }
}

pub fn reorder_rows(items: &[ReorderPolicy]) -> Vec<Row> {
    items.iter().map(reorder_row).collect()
}

pub fn filter_reorder_policies(items: &[ReorderPolicy], query: &str) -> Vec<ReorderPolicy> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return items.to_vec();
    }
    items
        .iter()
        .filter(|item| {
            item.sku.to_lowercase().contains(&needle)
                || item.product_name.to_lowercase().contains(&needle)
                || item.warehouse_name.to_lowercase().contains(&needle)
                || item.product_id.to_lowercase().contains(&needle)
                || reorder_status(item).contains(&needle)
        })
        .cloned()
        .collect()
}

pub fn reorder_save_problems(
    warehouse_id: &str,
    product_id: &str,
    reorder_point: &str,
    reason: &str,
    expected_version: Option<i64>,
    existing: Option<&ReorderPolicy>,
) -> Vec<String> {
    let mut problems = Vec::new();
    if warehouse_id.trim().is_empty() {
        problems.push("Choose a warehouse.".to_owned());
    }
    if product_id.trim().is_empty() {
        problems.push("Choose a product.".to_owned());
    }
    let point = reorder_point.trim();
    if parse_milli(point).is_none_or(|value| value <= 0) {
        problems
            .push("Reorder point must be a positive number with up to 3 decimal places.".to_owned());
    }
    if !(5..=2000).contains(&reason.trim().chars().count()) {
        problems.push("Reason needs at least 5 characters.".to_owned());
    }
    if let Some(policy) = existing {
        if policy.proposed_reorder_point_milli.is_some() {
            problems.push(
                "A reorder point for this product and warehouse is already awaiting review."
                    .to_owned(),
            );
        }
        if expected_version != Some(policy.version) {
            problems.push(
                "Refresh the reorder policies before proposing another value.".to_owned(),
            );
        }
    } else if expected_version.is_some() {
        problems.push("Refresh the reorder policies before proposing.".to_owned());
    }
    problems
}

pub fn reorder_save_input(
    warehouse_id: &str,
    product_id: &str,
    reorder_point: &str,
    reason: &str,
    expected_version: Option<i64>,
) -> ReorderSaveInput {
    ReorderSaveInput {
        warehouse_id: warehouse_id.trim().to_owned(),
        product_id: product_id.trim().to_owned(),
        reorder_point: reorder_point.trim().to_owned(),
        reason: reason.trim().to_owned(),
        expected_version,
    }
}

pub fn reorder_transition_problems(
    action: &str,
    policy: &ReorderPolicy,
    reason: &str,
) -> Vec<String> {
    let mut problems = Vec::new();
    if !reorder_actions(policy)
        .iter()
        .any(|(value, _)| value == action)
    {
        problems.push(
            "This reorder policy cannot take that action in its current state.".to_owned(),
        );
    }
    if policy.version < 1 {
        problems.push("Refresh the reorder policy before continuing.".to_owned());
    }
    if !(5..=2000).contains(&reason.trim().chars().count()) {
        problems.push("Reason needs at least 5 characters.".to_owned());
    }
    problems
}

pub fn reorder_transition_input(
    action: &str,
    version: i64,
    reason: &str,
) -> ReorderActionInput {
    ReorderActionInput {
        action: action.trim().to_owned(),
        expected_version: version,
        reason: reason.trim().to_owned(),
    }
}

pub fn reorder_replay_held(
    held_id: Option<&str>,
    policy_id: &str,
    error: Option<&SupplyError>,
) -> bool {
    held_id == Some(policy_id) && error.is_some_and(retryable)
}

fn mint_reorder_key(attempt: u64) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("supply-reorder-{nonce}-{attempt}"))
}

pub fn po_row(order: &PurchaseOrder) -> Row {
    Row {
        id: order.id.clone(),
        title: if order.number.trim().is_empty() {
            order.id.clone()
        } else {
            order.number.clone()
        },
        sub: join_bits(&[&order.party_name, &order.state]),
        tag: money(
            order.subtotal_minor.saturating_add(order.tax_minor),
            &order.currency,
        ),
    }
}

pub fn po_rows(page: &PurchaseOrderPage) -> Vec<Row> {
    page.items.iter().map(po_row).collect()
}

pub fn filter_purchase_orders(items: &[PurchaseOrder], query: &str) -> Vec<PurchaseOrder> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return items.to_vec();
    }
    items
        .iter()
        .filter(|item| {
            item.number.to_lowercase().contains(&needle)
                || item.party_name.to_lowercase().contains(&needle)
                || item.state.to_lowercase().contains(&needle)
                || item.id.to_lowercase().contains(&needle)
        })
        .cloned()
        .collect()
}

pub fn po_actions(state: &str) -> Vec<(String, String)> {
    match state {
        "draft" => vec![
            ("submit".to_owned(), "Submit for approval".to_owned()),
            ("cancel".to_owned(), "Cancel order".to_owned()),
        ],
        "submitted" => vec![
            ("approve".to_owned(), "Approve".to_owned()),
            ("return".to_owned(), "Return to draft".to_owned()),
        ],
        "confirmed" => vec![("cancel".to_owned(), "Cancel order".to_owned())],
        _ => Vec::new(),
    }
}

pub fn next_po_status(action: &str) -> Option<&'static str> {
    match action {
        "submit" => Some("submitted"),
        "approve" => Some("confirmed"),
        "return" => Some("draft"),
        "cancel" => Some("cancelled"),
        _ => None,
    }
}

pub fn po_ready(detail: &PurchaseOrderDetail) -> bool {
    detail.version >= 1 && !detail.lines.is_empty()
}

pub fn po_transition_problems(
    action: &str,
    detail: &PurchaseOrderDetail,
    reason: &str,
) -> Vec<String> {
    let mut problems = Vec::new();
    if !po_actions(&detail.state).iter().any(|(value, _)| value == action) {
        problems.push("This purchase order cannot take that action from its current status.".to_owned());
    }
    if detail.version < 1 {
        problems.push("Refresh the purchase order before continuing.".to_owned());
    }
    let trimmed = reason.trim();
    let chars = trimmed.chars().count();
    if trimmed
        .chars()
        .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t'))
    {
        problems.push("Reason must not contain control characters.".to_owned());
    }
    if action == "approve" && detail.discount_approval_required {
        if !(5..=1000).contains(&chars) {
            problems.push("Approval with a discount needs a reason between 5 and 1000 characters.".to_owned());
        }
    } else if !trimmed.is_empty() && chars > 1000 {
        problems.push("Reason needs at most 1000 characters.".to_owned());
    }
    problems
}

pub fn po_transition_input(
    action: &str,
    version: i64,
    reason: &str,
) -> PurchaseOrderTransitionInput {
    let trimmed = reason.trim();
    PurchaseOrderTransitionInput {
        action: action.trim().to_owned(),
        expected_version: version,
        reason: if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_owned())
        },
    }
}

pub fn po_transition_stale(error: &SupplyError) -> bool {
    matches!(error, SupplyError::Conflict { .. })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PurchaseOrderSaveLineDraft {
    pub product_id: String,
    pub quantity: String,
    pub price: String,
    pub tax_bps: String,
}

impl PurchaseOrderSaveLineDraft {
    pub fn empty() -> Self {
        Self {
            product_id: String::new(),
            quantity: "1".to_owned(),
            price: String::new(),
            tax_bps: String::new(),
        }
    }
}

pub fn po_save_supplier_options(items: &[Supplier]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for item in items {
        if item.status != "active" || out.iter().any(|(id, _)| id == &item.id) {
            continue;
        }
        let label = if item.name.trim().is_empty() {
            item.id.clone()
        } else {
            item.name.clone()
        };
        out.push((item.id.clone(), label));
    }
    out
}

pub fn po_save_warehouse_options(items: &[Warehouse]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for item in items {
        if item.status != "active" || out.iter().any(|(id, _)| id == &item.id) {
            continue;
        }
        let label = if item.name.trim().is_empty() {
            item.id.clone()
        } else {
            item.name.clone()
        };
        out.push((item.id.clone(), label));
    }
    out
}

pub fn po_save_product_options(items: &[Product]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for item in items {
        if item.status != "active"
            || item.item_type != "stock"
            || out.iter().any(|(id, _)| id == &item.id)
        {
            continue;
        }
        let label = if !item.sku.trim().is_empty() && !item.name.trim().is_empty() {
            format!("{} · {}", item.sku, item.name)
        } else if !item.name.trim().is_empty() {
            item.name.clone()
        } else if !item.sku.trim().is_empty() {
            item.sku.clone()
        } else {
            item.id.clone()
        };
        out.push((item.id.clone(), label));
    }
    out
}

pub fn po_save_seed_drafts(detail: &PurchaseOrderDetail) -> Vec<PurchaseOrderSaveLineDraft> {
    detail
        .lines
        .iter()
        .map(|line| PurchaseOrderSaveLineDraft {
            product_id: line.product_id.clone(),
            quantity: plain_milli(line.quantity_milli),
            price: plain_minor(line.price_minor),
            tax_bps: line.tax_bps.to_string(),
        })
        .collect()
}

pub fn po_save_problems(
    party_id: &str,
    warehouse_id: &str,
    order_date: &str,
    due_date: &str,
    note: &str,
    lines: &[PurchaseOrderSaveLineDraft],
    products: &[Product],
    expected: Option<i64>,
    revising: bool,
) -> Vec<String> {
    let mut problems = Vec::new();
    if party_id.trim().is_empty() {
        problems.push("Choose a supplier.".to_owned());
    }
    let order_now = order_date.trim();
    let due_now = due_date.trim();
    let order_ok = date_ok(order_now);
    let due_ok = date_ok(due_now);
    if !order_ok {
        problems.push("Order date needs to be YYYY-MM-DD.".to_owned());
    }
    if !due_ok {
        problems.push("Due date needs to be YYYY-MM-DD.".to_owned());
    }
    if order_ok && due_ok && due_now < order_now {
        problems.push("Due date must be on or after order date.".to_owned());
    }
    let note_now = note.trim();
    if note_now.chars().count() > 2000
        || note_now
            .chars()
            .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t'))
    {
        problems.push("Note needs at most 2000 characters.".to_owned());
    }
    if lines.is_empty() {
        problems.push("Add at least one product line.".to_owned());
    }
    if lines.len() > 20 {
        problems.push("A purchase order needs at most 20 lines.".to_owned());
    }
    if !lines.is_empty() && warehouse_id.trim().is_empty() {
        problems.push("Choose a warehouse for stock items.".to_owned());
    }
    let mut seen: Vec<&str> = Vec::new();
    let mut any_positive = false;
    let mut every_line_priced = !lines.is_empty();
    for (index, line) in lines.iter().enumerate() {
        let label = index + 1;
        let product_id = line.product_id.trim();
        if product_id.is_empty() {
            problems.push(format!("Line {label}: choose a product."));
        } else {
            match products.iter().find(|item| item.id == product_id) {
                Some(item) if item.item_type == "service" => {
                    problems
                        .push("Record purchased services through supplier bills.".to_owned());
                }
                Some(item) if item.status != "active" => {
                    problems.push("Choose an active product.".to_owned());
                }
                Some(_) => {}
                None => problems.push("Choose an active product.".to_owned()),
            }
            if seen.contains(&product_id) {
                problems.push("Use one line per product.".to_owned());
            } else {
                seen.push(product_id);
            }
        }
        let quantity_ok_now = parse_milli(line.quantity.trim()).is_some_and(|value| value > 0);
        if !quantity_ok_now {
            problems.push(format!(
                "Line {label}: quantity must be positive with up to three decimal places."
            ));
        }
        let price_minor = parse_minor(line.price.trim());
        if price_minor.is_none() {
            problems.push(format!("Line {label}: price needs up to two decimal places."));
        }
        if quantity_ok_now && price_minor.is_some_and(|value| value > 0) {
            any_positive = true;
        }
        if !quantity_ok_now || price_minor.is_none() {
            every_line_priced = false;
        }
        if !line
            .tax_bps
            .trim()
            .parse::<i64>()
            .is_ok_and(|value| (0..=10000).contains(&value))
        {
            problems.push(format!(
                "Line {label}: tax rate must be between 0 and 10000 basis points."
            ));
        }
    }
    if every_line_priced && !any_positive {
        problems.push("Order total must be positive and within supported limits.".to_owned());
    }
    if revising && expected.is_none_or(|version| version < 1) {
        problems.push("Refresh the purchase order before saving.".to_owned());
    }
    problems
}

pub fn po_save_input(
    party_id: &str,
    warehouse_id: &str,
    order_date: &str,
    due_date: &str,
    note: &str,
    lines: &[PurchaseOrderSaveLineDraft],
    expected: Option<i64>,
) -> PurchaseOrderSaveInput {
    let warehouse_now = warehouse_id.trim();
    PurchaseOrderSaveInput {
        party_id: party_id.trim().to_owned(),
        warehouse_id: if warehouse_now.is_empty() {
            None
        } else {
            Some(warehouse_now.to_owned())
        },
        order_date: order_date.trim().to_owned(),
        due_date: due_date.trim().to_owned(),
        note: note.trim().to_owned(),
        lines: lines
            .iter()
            .map(|line| PurchaseOrderSaveLine {
                product_id: line.product_id.trim().to_owned(),
                quantity: line.quantity.trim().to_owned(),
                price: line.price.trim().to_owned(),
                tax_bps: line.tax_bps.trim().parse().unwrap_or(0),
            })
            .collect(),
        expected_version: expected,
    }
}

pub fn po_save_replay_held(
    held_id: Option<&str>,
    order_id: &str,
    error: Option<&SupplyError>,
) -> bool {
    held_id == Some(order_id) && error.is_some_and(retryable)
}

fn mint_po_key(attempt: u64) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("supply-po-{nonce}-{attempt}"))
}

pub fn receipt_ready(source: &ReceiptSource) -> bool {
    source.order.kind == "purchase"
        && matches!(source.order.state.as_str(), "confirmed" | "partially_fulfilled")
        && source.order.version >= 1
        && source.lines.iter().any(|line| line.remaining_milli > 0)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReceiptAllocationDraft {
    pub identity: String,
    pub quantity: String,
    pub disposition: String,
    pub manufactured_date: String,
    pub expiry_date: String,
    pub quarantine_reason: String,
    pub quarantine_due_date: String,
}

impl ReceiptAllocationDraft {
    pub fn empty() -> Self {
        Self {
            identity: String::new(),
            quantity: String::new(),
            disposition: "available".to_owned(),
            manufactured_date: String::new(),
            expiry_date: String::new(),
            quarantine_reason: String::new(),
            quarantine_due_date: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReceiptLineDraft {
    pub line_id: String,
    pub quantity: String,
    pub allocations: Vec<ReceiptAllocationDraft>,
}

pub fn receipt_seed_drafts(source: &ReceiptSource) -> Vec<ReceiptLineDraft> {
    source
        .lines
        .iter()
        .map(|line| {
            let allocations = match line.tracking_mode.as_str() {
                "lot" if line.remaining_milli > 0 => vec![ReceiptAllocationDraft {
                    quantity: plain_milli(line.remaining_milli),
                    ..ReceiptAllocationDraft::empty()
                }],
                "serial" if line.remaining_milli > 0 => vec![ReceiptAllocationDraft {
                    quantity: "1".to_owned(),
                    ..ReceiptAllocationDraft::empty()
                }],
                _ => Vec::new(),
            };
            ReceiptLineDraft {
                line_id: line.id.clone(),
                quantity: plain_milli(line.remaining_milli),
                allocations,
            }
        })
        .collect()
}

fn receipt_selected(drafts: &[ReceiptLineDraft]) -> Vec<&ReceiptLineDraft> {
    drafts
        .iter()
        .filter(|draft| {
            parse_milli(draft.quantity.trim()).is_some_and(|value| value > 0)
        })
        .collect()
}

pub fn receipt_problems(
    source: &ReceiptSource,
    date: &str,
    drafts: &[ReceiptLineDraft],
) -> Vec<String> {
    let mut problems = Vec::new();
    if !receipt_ready(source) {
        problems.push(
            "This purchase order cannot receive goods from its current status.".to_owned(),
        );
    }
    if source.order.version < 1 {
        problems.push("Refresh the purchase order before receiving goods.".to_owned());
    }
    if !date_ok(date.trim()) {
        problems.push("Choose a valid receipt date.".to_owned());
    }
    let selected = receipt_selected(drafts);
    if selected.is_empty() || selected.len() > 20 {
        problems.push("Receive between one and twenty purchase order lines.".to_owned());
        return problems;
    }
    let mut seen_lines: Vec<&str> = Vec::new();
    for draft in drafts {
        let quantity_text = draft.quantity.trim();
        if quantity_text.is_empty() {
            continue;
        }
        let parsed = parse_milli(quantity_text);
        match parsed {
            Some(0) => continue,
            Some(value) if value > 0 => {}
            _ => {
                problems.push(
                    "Received quantity must be positive with up to 3 decimal places."
                        .to_owned(),
                );
                continue;
            }
        }
        let line_id = draft.line_id.trim();
        if seen_lines.iter().any(|seen| *seen == line_id) {
            problems.push("Receive each purchase order line once.".to_owned());
        }
        seen_lines.push(line_id);
        let Some(line) = source.lines.iter().find(|item| item.id == line_id) else {
            problems.push("Refresh the purchase order before receiving goods.".to_owned());
            continue;
        };
        let received = parsed.unwrap_or_default();
        if received > line.remaining_milli {
            problems.push(
                "Received quantity cannot exceed what is still owed on this line.".to_owned(),
            );
        }
        if line.tracking_mode == "none" {
            if !draft.allocations.is_empty() {
                problems.push(
                    "Remove lot allocations — this product is not lot or serial tracked."
                        .to_owned(),
                );
            }
            continue;
        }
        if draft.allocations.is_empty() || draft.allocations.len() > 200 {
            problems.push("Allocate the full received quantity to lots or serial numbers.".to_owned());
            continue;
        }
        let mut seen_identities: Vec<String> = Vec::new();
        let mut total: i64 = 0;
        let mut totals_ok = true;
        for allocation in &draft.allocations {
            let identity = allocation.identity.trim();
            let max = if line.tracking_mode == "serial" { 160 } else { 100 };
            if identity.is_empty() || identity.chars().count() > max {
                problems.push("Enter the lot or serial identity for every allocation.".to_owned());
            }
            if seen_identities.iter().any(|seen| seen == identity) {
                problems.push("Use each lot or serial once per received line.".to_owned());
            }
            seen_identities.push(identity.to_owned());
            match parse_milli(allocation.quantity.trim()) {
                Some(value) if value > 0 => {
                    total = total.saturating_add(value);
                    if line.tracking_mode == "serial" && value != 1000 {
                        problems.push("Each serial allocation must be exactly one unit.".to_owned());
                    }
                }
                _ => {
                    totals_ok = false;
                    problems.push(
                        "Allocation quantity must be positive with up to 3 decimal places."
                            .to_owned(),
                    );
                }
            }
            if !matches!(allocation.disposition.as_str(), "available" | "quarantine") {
                problems.push("Choose a receipt disposition.".to_owned());
            }
            if allocation.disposition == "quarantine"
                && (!matches!(
                    allocation.quarantine_reason.trim().chars().count(),
                    1..=2000
                ) || !date_ok(allocation.quarantine_due_date.trim()))
            {
                problems.push(
                    "Quarantined goods need a reason and a review due date.".to_owned(),
                );
            }
            if !allocation.manufactured_date.trim().is_empty()
                && !date_ok(allocation.manufactured_date.trim())
            {
                problems.push("Use a valid manufactured date.".to_owned());
            }
            if !allocation.expiry_date.trim().is_empty()
                && !date_ok(allocation.expiry_date.trim())
            {
                problems.push("Use a valid expiry date.".to_owned());
            }
        }
        if totals_ok && total != received {
            problems.push("Lot quantities must equal the received quantity.".to_owned());
        }
    }
    problems
}

pub fn receipt_input(
    source: &ReceiptSource,
    date: &str,
    drafts: &[ReceiptLineDraft],
) -> ReceiptInput {
    let lines = receipt_selected(drafts)
        .iter()
        .map(|draft| {
            let tracking = source
                .lines
                .iter()
                .find(|item| item.id == draft.line_id.trim())
                .map(|item| item.tracking_mode.as_str())
                .unwrap_or("none");
            ReceiptLineInput {
                line_id: draft.line_id.trim().to_owned(),
                quantity: draft.quantity.trim().to_owned(),
                allocations: draft
                    .allocations
                    .iter()
                    .map(|allocation| {
                        let identity = allocation.identity.trim();
                        let quarantine = allocation.disposition.trim() == "quarantine";
                        ReceiptAllocationInput {
                            lot_code: (tracking == "lot" && !identity.is_empty())
                                .then(|| identity.to_owned()),
                            serial_number: (tracking == "serial" && !identity.is_empty())
                                .then(|| identity.to_owned()),
                            quantity: allocation.quantity.trim().to_owned(),
                            disposition: allocation.disposition.trim().to_owned(),
                            quarantine_reason: quarantine.then(|| {
                                allocation.quarantine_reason.trim().to_owned()
                            }),
                            quarantine_due_date: quarantine.then(|| {
                                allocation.quarantine_due_date.trim().to_owned()
                            }),
                            manufactured_date: Some(
                                allocation.manufactured_date.trim().to_owned(),
                            ),
                            expiry_date: Some(allocation.expiry_date.trim().to_owned()),
                        }
                    })
                    .collect(),
            }
        })
        .collect();
    ReceiptInput {
        expected_version: source.order.version,
        date: date.trim().to_owned(),
        lines,
    }
}

pub fn receipt_replay_held(
    held_id: Option<&str>,
    order_id: &str,
    error: Option<&SupplyError>,
) -> bool {
    held_id == Some(order_id) && error.is_some_and(retryable)
}

fn mint_receipt_key(attempt: u64) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("supply-receipt-{nonce}-{attempt}"))
}

pub fn supplier_row(supplier: &Supplier) -> Row {
    Row {
        id: supplier.id.clone(),
        title: if supplier.name.trim().is_empty() {
            supplier.id.clone()
        } else {
            supplier.name.clone()
        },
        sub: join_bits(&[&supplier.code, &supplier.status]),
        tag: supplier.currency.clone(),
    }
}

pub fn supplier_rows(page: &SupplierPage) -> Vec<Row> {
    page.items.iter().map(supplier_row).collect()
}

pub fn filter_suppliers(items: &[Supplier], query: &str) -> Vec<Supplier> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return items.to_vec();
    }
    items
        .iter()
        .filter(|item| {
            item.name.to_lowercase().contains(&needle)
                || item.code.to_lowercase().contains(&needle)
                || item.status.to_lowercase().contains(&needle)
                || item.id.to_lowercase().contains(&needle)
        })
        .cloned()
        .collect()
}

pub fn supplier_by_id<'a>(items: &'a [Supplier], id: &str) -> Option<&'a Supplier> {
    items.iter().find(|item| item.id == id)
}

pub fn supplier_save_ready(supplier: &Supplier) -> bool {
    supplier.version >= 1
}

fn supplier_email_ok(value: &str) -> bool {
    if value.is_empty() {
        return true;
    }
    if value.chars().count() > 320
        || value.chars().any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return false;
    }
    let mut parts = value.split('@');
    let local = parts.next().unwrap_or_default();
    let domain = parts.next().unwrap_or_default();
    parts.next().is_none()
        && !local.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
}

pub fn supplier_save_problems(
    code: &str,
    name: &str,
    terms: &str,
    credit: &str,
    status: &str,
    email: &str,
    consent: &str,
    expected: Option<i64>,
    revising: bool,
) -> Vec<String> {
    let mut problems = Vec::new();
    let code_now = code.trim();
    if !(2..=40).contains(&code_now.chars().count()) || code_now.chars().any(char::is_control) {
        problems.push("Code needs between 2 and 40 characters.".to_owned());
    }
    let name_now = name.trim();
    if !(2..=160).contains(&name_now.chars().count()) || name_now.chars().any(char::is_control) {
        problems.push("Name needs between 2 and 160 characters.".to_owned());
    }
    let terms_now = terms.trim();
    if !terms_now.is_empty()
        && !terms_now
            .parse::<i64>()
            .is_ok_and(|value| (0..=365).contains(&value))
    {
        problems.push("Payment terms must be between 0 and 365 days.".to_owned());
    }
    let credit_now = credit.trim();
    if credit_now.is_empty() || !money_ok(credit_now) {
        problems.push("Enter a credit limit with up to two decimal places.".to_owned());
    }
    if !matches!(status.trim(), "active" | "blocked") {
        problems.push("Choose a supplier status.".to_owned());
    }
    if !supplier_email_ok(email.trim()) {
        problems.push("Use a valid notification email address.".to_owned());
    }
    if !matches!(consent.trim(), "unknown" | "granted" | "revoked") {
        problems.push("Choose a notification consent state.".to_owned());
    }
    if revising && expected.is_none_or(|version| version < 1) {
        problems.push("Refresh the supplier before saving.".to_owned());
    }
    problems
}

pub fn supplier_save_input(
    code: &str,
    name: &str,
    terms: &str,
    credit: &str,
    status: &str,
    email: &str,
    consent: &str,
    expected: Option<i64>,
) -> SupplierSaveInput {
    let credit_now = credit.trim();
    SupplierSaveInput {
        code: code.trim().to_owned(),
        name: name.trim().to_owned(),
        payment_terms_days: terms.trim().parse().unwrap_or(30),
        credit_limit: if credit_now.is_empty() {
            "0".to_owned()
        } else {
            credit_now.to_owned()
        },
        status: status.trim().to_owned(),
        notification_email: email.trim().to_owned(),
        notification_consent: consent.trim().to_owned(),
        expected_version: expected,
    }
}

pub fn supplier_replay_held(
    held_id: Option<&str>,
    supplier_id: &str,
    error: Option<&SupplyError>,
) -> bool {
    held_id == Some(supplier_id) && error.is_some_and(retryable)
}

fn mint_supplier_key(attempt: u64) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("supply-supplier-{nonce}-{attempt}"))
}

pub fn product_row(product: &Product, currency: &str) -> Row {
    Row {
        id: product.id.clone(),
        title: if product.name.trim().is_empty() {
            product.id.clone()
        } else {
            product.name.clone()
        },
        sub: join_bits(&[&product.sku, &product.status]),
        tag: money(product.price_minor, currency),
    }
}

pub fn product_rows(page: &ProductPage) -> Vec<Row> {
    page.items
        .iter()
        .map(|product| product_row(product, &page.currency))
        .collect()
}

pub fn filter_products(items: &[Product], query: &str) -> Vec<Product> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return items.to_vec();
    }
    items
        .iter()
        .filter(|item| {
            item.sku.to_lowercase().contains(&needle)
                || item.name.to_lowercase().contains(&needle)
                || item.status.to_lowercase().contains(&needle)
                || item.id.to_lowercase().contains(&needle)
        })
        .cloned()
        .collect()
}

pub fn product_by_id<'a>(items: &'a [Product], id: &str) -> Option<&'a Product> {
    items.iter().find(|item| item.id == id)
}

pub fn product_save_ready(product: &Product) -> bool {
    product.version >= 1
}

pub fn product_save_problems(
    item_type: &str,
    sku: &str,
    name: &str,
    unit: &str,
    tracking: &str,
    price: &str,
    tax: &str,
    status: &str,
    expected: Option<i64>,
    revising: bool,
) -> Vec<String> {
    let mut problems = Vec::new();
    if !matches!(item_type.trim(), "stock" | "service") {
        problems.push("Choose a product type.".to_owned());
    }
    if !matches!(tracking.trim(), "none" | "lot" | "serial") {
        problems.push("Choose a tracking mode.".to_owned());
    }
    if item_type.trim() == "service" && matches!(tracking.trim(), "lot" | "serial") {
        problems.push("Services cannot use lot or serial tracking.".to_owned());
    }
    let sku_now = sku.trim();
    if !(2..=40).contains(&sku_now.chars().count()) || sku_now.chars().any(char::is_control) {
        problems.push("SKU needs between 2 and 40 characters.".to_owned());
    }
    let name_now = name.trim();
    if !(2..=160).contains(&name_now.chars().count()) || name_now.chars().any(char::is_control) {
        problems.push("Name needs between 2 and 160 characters.".to_owned());
    }
    let unit_now = unit.trim();
    if !unit_now.is_empty()
        && (!(1..=30).contains(&unit_now.chars().count())
            || unit_now.chars().any(char::is_control))
    {
        problems.push("Unit needs between 1 and 30 characters.".to_owned());
    }
    if !money_ok(price.trim()) {
        problems.push("Enter a price with up to two decimal places.".to_owned());
    }
    let tax_now = tax.trim();
    if !tax_now.is_empty()
        && !tax_now
            .parse::<i64>()
            .is_ok_and(|value| (0..=10000).contains(&value))
    {
        problems.push("Tax rate must be between 0 and 10000 basis points.".to_owned());
    }
    if !matches!(status.trim(), "active" | "archived") {
        problems.push("Choose a product status.".to_owned());
    }
    if revising && expected.is_none_or(|version| version < 1) {
        problems.push("Refresh the product before saving.".to_owned());
    }
    problems
}

pub fn product_save_input(
    item_type: &str,
    sku: &str,
    name: &str,
    unit: &str,
    tracking: &str,
    price: &str,
    tax: &str,
    status: &str,
    expected: Option<i64>,
) -> ProductSaveInput {
    let unit_now = unit.trim();
    ProductSaveInput {
        item_type: item_type.trim().to_owned(),
        sku: sku.trim().to_owned(),
        name: name.trim().to_owned(),
        unit: if unit_now.is_empty() {
            "each".to_owned()
        } else {
            unit_now.to_owned()
        },
        tracking_mode: tracking.trim().to_owned(),
        price: price.trim().to_owned(),
        tax_bps: tax.trim().parse().unwrap_or(0),
        status: status.trim().to_owned(),
        expected_version: expected,
    }
}

pub fn product_replay_held(
    held_id: Option<&str>,
    product_id: &str,
    error: Option<&SupplyError>,
) -> bool {
    held_id == Some(product_id) && error.is_some_and(retryable)
}

fn mint_product_key(attempt: u64) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("supply-product-{nonce}-{attempt}"))
}

pub fn warehouse_row(warehouse: &Warehouse) -> Row {
    Row {
        id: warehouse.id.clone(),
        title: if warehouse.name.trim().is_empty() {
            warehouse.id.clone()
        } else {
            warehouse.name.clone()
        },
        sub: join_bits(&[&warehouse.code, &warehouse.branch_id]),
        tag: warehouse.status.clone(),
    }
}

pub fn warehouse_rows(page: &WarehousePage) -> Vec<Row> {
    page.items.iter().map(warehouse_row).collect()
}

pub fn filter_warehouses(items: &[Warehouse], query: &str) -> Vec<Warehouse> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return items.to_vec();
    }
    items
        .iter()
        .filter(|item| {
            item.name.to_lowercase().contains(&needle)
                || item.code.to_lowercase().contains(&needle)
                || item.branch_id.to_lowercase().contains(&needle)
                || item.status.to_lowercase().contains(&needle)
                || item.id.to_lowercase().contains(&needle)
        })
        .cloned()
        .collect()
}

pub fn warehouse_by_id<'a>(items: &'a [Warehouse], id: &str) -> Option<&'a Warehouse> {
    items.iter().find(|item| item.id == id)
}

pub fn warehouse_save_ready(warehouse: &Warehouse) -> bool {
    warehouse.version >= 1
}

pub fn warehouse_save_problems(
    code: &str,
    name: &str,
    branch: &str,
    status: &str,
    expected: Option<i64>,
    revising: bool,
) -> Vec<String> {
    let mut problems = Vec::new();
    let code_now = code.trim();
    if !(2..=40).contains(&code_now.chars().count()) || code_now.chars().any(char::is_control) {
        problems.push("Code needs between 2 and 40 characters.".to_owned());
    }
    let name_now = name.trim();
    if !(2..=160).contains(&name_now.chars().count()) || name_now.chars().any(char::is_control) {
        problems.push("Name needs between 2 and 160 characters.".to_owned());
    }
    if branch.is_empty() || branch.chars().any(char::is_control) {
        problems.push("Choose a branch.".to_owned());
    }
    if !matches!(status.trim(), "active" | "archived") {
        problems.push("Choose a warehouse status.".to_owned());
    }
    if revising && expected.is_none_or(|version| version < 1) {
        problems.push("Refresh the warehouse before saving.".to_owned());
    }
    problems
}

pub fn warehouse_save_input(
    code: &str,
    name: &str,
    branch: &str,
    status: &str,
    expected: Option<i64>,
) -> WarehouseSaveInput {
    WarehouseSaveInput {
        code: code.trim().to_owned(),
        name: name.trim().to_owned(),
        branch_id: branch.to_owned(),
        status: status.trim().to_owned(),
        expected_version: expected,
    }
}

pub fn warehouse_replay_held(
    held_id: Option<&str>,
    warehouse_id: &str,
    error: Option<&SupplyError>,
) -> bool {
    held_id == Some(warehouse_id) && error.is_some_and(retryable)
}

fn mint_warehouse_key(attempt: u64) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("supply-warehouse-{nonce}-{attempt}"))
}

fn mint_landed_key(attempt: u64) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("supply-landed-{nonce}-{attempt}"))
}

pub fn quality_row(hold: &QualityHoldRow) -> Row {
    Row {
        id: hold.id.clone(),
        title: if hold.product_name.trim().is_empty() {
            hold.product_id.clone()
        } else {
            hold.product_name.clone()
        },
        sub: join_bits(&[&hold.warehouse_name, &hold.status]),
        tag: hold.due_date.clone(),
    }
}

pub fn quality_rows(holds: &[QualityHoldRow]) -> Vec<Row> {
    holds.iter().map(quality_row).collect()
}

pub fn filter_quality_holds(holds: &[QualityHoldRow], query: &str) -> Vec<QualityHoldRow> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return holds.to_vec();
    }
    holds
        .iter()
        .filter(|item| {
            item.product_name.to_lowercase().contains(&needle)
                || item.warehouse_name.to_lowercase().contains(&needle)
                || item.status.to_lowercase().contains(&needle)
                || item.id.to_lowercase().contains(&needle)
                || item.lot_code.to_lowercase().contains(&needle)
                || item.serial_number.to_lowercase().contains(&needle)
        })
        .cloned()
        .collect()
}

pub fn quality_stock_options(workspace: &QualityWorkspace) -> Vec<(String, String)> {
    workspace
        .stock
        .iter()
        .map(|stock| {
            let label = join_bits(&[
                &stock.product_name,
                &stock.warehouse_name,
                &qty_text(stock.quantity_milli, ""),
            ]);
            let label = if label.is_empty() { stock.product_id.clone() } else { label };
            (stock_key(&stock.product_id, &stock.warehouse_id), label)
        })
        .collect()
}

pub fn quality_stock_at<'a>(
    workspace: &'a QualityWorkspace,
    warehouse_id: &str,
    product_id: &str,
) -> Option<&'a crate::port::QualityStockOption> {
    workspace
        .stock
        .iter()
        .find(|stock| stock.warehouse_id == warehouse_id && stock.product_id == product_id)
}

pub fn quality_lot_options(
    workspace: &QualityWorkspace,
    warehouse_id: &str,
    product_id: &str,
) -> Vec<(String, String)> {
    workspace
        .lots
        .iter()
        .filter(|lot| {
            lot.warehouse_id == warehouse_id && lot.product_id == product_id && !lot.quality_held
        })
        .map(|lot| {
            let code = if lot.serial_number.trim().is_empty() {
                lot.lot_code.clone()
            } else {
                lot.serial_number.clone()
            };
            let label = join_bits(&[&code, &qty_text(lot.quantity_milli, "")]);
            let label = if label.is_empty() { lot.id.clone() } else { label };
            (lot.id.clone(), label)
        })
        .collect()
}

pub fn quality_create_problems(
    workspace: &QualityWorkspace,
    warehouse_id: &str,
    product_id: &str,
    lot_id: Option<&str>,
    due_date: &str,
    reason: &str,
) -> Vec<String> {
    let mut problems = Vec::new();
    let stock = quality_stock_at(workspace, warehouse_id.trim(), product_id.trim());
    if stock.is_none() {
        problems.push("Choose stock to hold.".to_owned());
    }
    if let Some(lot) = lot_id {
        let lot = lot.trim();
        if !lot.is_empty() {
            let found = workspace.lots.iter().any(|row| {
                row.id == lot
                    && row.warehouse_id == warehouse_id.trim()
                    && row.product_id == product_id.trim()
                    && !row.quality_held
            });
            if !found {
                problems.push("Choose a current lot or serial for that stock.".to_owned());
            }
        }
    }
    if !date_ok(due_date.trim()) {
        problems.push("Choose a valid quality review due date.".to_owned());
    }
    if !(3..=2000).contains(&reason.trim().chars().count()) {
        problems.push("Enter a hold reason between 3 and 2000 characters.".to_owned());
    }
    problems
}

pub fn quality_create_input(
    workspace: &QualityWorkspace,
    warehouse_id: &str,
    product_id: &str,
    lot_id: Option<&str>,
    due_date: &str,
    reason: &str,
) -> Option<QualityHoldCreateInput> {
    let warehouse_id = warehouse_id.trim();
    let product_id = product_id.trim();
    let stock = quality_stock_at(workspace, warehouse_id, product_id)?;
    let lot_id = lot_id.map(str::trim).filter(|value| !value.is_empty());
    let (lot_id, expected_lot_version) = match lot_id {
        Some(lot) => {
            let row = workspace.lots.iter().find(|row| {
                row.id == lot
                    && row.warehouse_id == warehouse_id
                    && row.product_id == product_id
                    && !row.quality_held
            })?;
            (Some(lot.to_owned()), Some(row.balance_version))
        }
        None => (None, None),
    };
    Some(QualityHoldCreateInput {
        warehouse_id: warehouse_id.to_owned(),
        product_id: product_id.to_owned(),
        lot_id,
        expected_stock_version: stock.version,
        expected_lot_version,
        due_date: due_date.trim().to_owned(),
        reason: reason.trim().to_owned(),
    })
}

pub fn measured_value_ok(value: &str) -> bool {
    let bytes = value.as_bytes();
    let mut at = usize::from(bytes.first() == Some(&b'-'));
    let start = at;
    while at < bytes.len() && bytes[at].is_ascii_digit() {
        at += 1;
    }
    if !(1..=12).contains(&(at - start)) {
        return false;
    }
    if at == bytes.len() {
        return true;
    }
    if bytes[at] != b'.' {
        return false;
    }
    at += 1;
    let frac = at;
    while at < bytes.len() && bytes[at].is_ascii_digit() {
        at += 1;
    }
    at == bytes.len() && (1..=6).contains(&(at - frac))
}

pub fn quality_inspect_problems(
    detail: &QualityDetail,
    result: Option<&str>,
    evidence: &str,
    measurements: &[(String, String)],
) -> Vec<String> {
    let mut problems = Vec::new();
    if detail.hold.version < 1 {
        problems.push("Refresh the quality hold before inspecting.".to_owned());
    }
    if !(3..=2000).contains(&evidence.trim().chars().count()) {
        problems.push("Describe the inspection evidence between 3 and 2000 characters.".to_owned());
    }
    if detail.spec_metrics.is_empty() {
        if !measurements.is_empty() {
            problems.push("This hold has no measurement specification.".to_owned());
        }
        if !matches!(result, Some("pass") | Some("fail")) {
            problems.push("Choose pass or fail for a hold without a structured specification.".to_owned());
        }
    } else {
        let mut wanted: Vec<&str> = detail.spec_metrics.iter().map(|metric| metric.id.as_str()).collect();
        let mut given: Vec<&str> = measurements.iter().map(|(id, _)| id.trim()).collect();
        wanted.sort_unstable();
        given.sort_unstable();
        if given != wanted {
            problems.push("Record one value for every measurement in the held specification.".to_owned());
        }
        for (_, value) in measurements {
            if !measured_value_ok(value.trim()) {
                problems.push("Record one valid value for every measurement.".to_owned());
                break;
            }
        }
        if matches!(result, Some(value) if !matches!(value, "pass" | "fail")) {
            problems.push("The inspection result is calculated from the recorded limits.".to_owned());
        }
    }
    problems
}

pub fn quality_inspect_input(
    version: i64,
    result: Option<&str>,
    evidence: &str,
    measurements: &[(String, String)],
) -> QualityInspectInput {
    QualityInspectInput {
        expected_version: version,
        result: result.filter(|value| matches!(*value, "pass" | "fail")).map(str::to_owned),
        evidence: evidence.trim().to_owned(),
        measurements: measurements
            .iter()
            .map(|(metric_id, value)| QualityMeasurementInput {
                metric_id: metric_id.trim().to_owned(),
                value: value.trim().to_owned(),
            })
            .collect(),
    }
}

pub fn quality_release_problems(version: i64, reason: &str) -> Vec<String> {
    let mut problems = Vec::new();
    if version < 1 {
        problems.push("Refresh the quality hold before releasing.".to_owned());
    }
    if !(3..=2000).contains(&reason.trim().chars().count()) {
        problems.push("Enter a release reason between 3 and 2000 characters.".to_owned());
    }
    problems
}

pub fn quality_release_input(version: i64, reason: &str) -> QualityReleaseInput {
    QualityReleaseInput {
        expected_version: version,
        reason: reason.trim().to_owned(),
    }
}

pub fn quality_cancel_actions(hold: &QualityHoldRow) -> Vec<(String, String)> {
    if hold.decision.can_cancel {
        vec![("request".to_owned(), "Request cancellation".to_owned())]
    } else if hold.decision.can_review_cancellation {
        vec![
            ("approve".to_owned(), "Approve cancellation".to_owned()),
            ("reject".to_owned(), "Reject cancellation".to_owned()),
        ]
    } else {
        Vec::new()
    }
}

pub fn quality_cancel_problems(action: &str, version: i64, reason: &str) -> Vec<String> {
    let mut problems = Vec::new();
    if !matches!(action.trim(), "request" | "approve" | "reject") {
        problems.push("Choose a cancellation action.".to_owned());
    }
    if version < 1 {
        problems.push("Refresh the quality hold before continuing.".to_owned());
    }
    if !(3..=2000).contains(&reason.trim().chars().count()) {
        problems.push("Enter a cancellation reason between 3 and 2000 characters.".to_owned());
    }
    problems
}

pub fn quality_disposition_problems(
    version: i64,
    disposition_date: &str,
    quantity: &str,
    reason: &str,
    held_milli: Option<i64>,
) -> Vec<String> {
    let mut problems = Vec::new();
    if version < 1 {
        problems.push("Refresh the quality hold before requesting disposal.".to_owned());
    }
    if !date_ok(disposition_date.trim()) {
        problems.push("Choose a valid disposition date.".to_owned());
    }
    match parse_milli(quantity.trim()) {
        Some(milli) if milli > 0 => {
            if held_milli.is_some_and(|held| milli > held) {
                problems.push("Quantity cannot exceed the held quantity.".to_owned());
            }
        }
        _ => problems.push("Enter a positive quantity to scrap.".to_owned()),
    }
    if !(5..=2000).contains(&reason.trim().chars().count()) {
        problems.push("Enter a scrap reason between 5 and 2000 characters.".to_owned());
    }
    problems
}

pub fn quality_disposition_input(
    version: i64,
    disposition_date: &str,
    quantity: &str,
    reason: &str,
) -> QualityDispositionInput {
    QualityDispositionInput {
        expected_version: version,
        disposition_date: disposition_date.trim().to_owned(),
        quantity: quantity.trim().to_owned(),
        reason: reason.trim().to_owned(),
    }
}

pub fn quality_cancel_input(action: &str, version: i64, reason: &str) -> QualityCancelInput {
    QualityCancelInput {
        expected_version: version,
        action: action.trim().to_owned(),
        reason: reason.trim().to_owned(),
    }
}

pub fn quality_alert_row(alert: &QualityAlertRow) -> Row {
    Row {
        id: alert.id.clone(),
        title: if alert.product_name.trim().is_empty() {
            alert.hold_id.clone()
        } else {
            alert.product_name.clone()
        },
        sub: join_bits(&[&alert.warehouse_name, &alert.status, &alert.phase]),
        tag: alert.due_date.clone(),
    }
}

pub fn quality_alert_rows(items: &[QualityAlertRow]) -> Vec<Row> {
    items.iter().map(quality_alert_row).collect()
}

pub fn filter_quality_alerts(items: &[QualityAlertRow], query: &str) -> Vec<QualityAlertRow> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return items.to_vec();
    }
    items
        .iter()
        .filter(|item| {
            item.product_name.to_lowercase().contains(&needle)
                || item.warehouse_name.to_lowercase().contains(&needle)
                || item.status.to_lowercase().contains(&needle)
                || item.phase.to_lowercase().contains(&needle)
                || item.id.to_lowercase().contains(&needle)
                || item.hold_id.to_lowercase().contains(&needle)
                || item.due_date.to_lowercase().contains(&needle)
        })
        .cloned()
        .collect()
}

pub fn quality_alert_ack_ready(alert: &QualityAlertRow) -> bool {
    alert.can_ack
        && alert.acknowledged_by.is_none()
        && !matches!(alert.status.as_str(), "released" | "cancelled" | "disposed")
}

pub fn quality_alert_ack_problems(
    alert: &QualityAlertRow,
    version: i64,
    reason: &str,
) -> Vec<String> {
    let mut problems = Vec::new();
    if alert.acknowledged_by.is_some() {
        problems.push("This escalation has already been acknowledged.".to_owned());
    } else if matches!(alert.status.as_str(), "released" | "cancelled" | "disposed") {
        problems.push("This escalation belongs to a closed quality hold.".to_owned());
    } else if !alert.can_ack {
        problems.push(
            "A quality inspector or manager must acknowledge this escalation.".to_owned(),
        );
    }
    if version < 1 || version != alert.version {
        problems.push("Refresh the quality escalation before acknowledging.".to_owned());
    }
    if !(3..=2000).contains(&reason.trim().chars().count()) {
        problems.push("Enter an acknowledgement reason between 3 and 2000 characters.".to_owned());
    }
    problems
}

pub fn quality_alert_ack_input(version: i64, reason: &str) -> QualityAlertAckInput {
    QualityAlertAckInput {
        expected_version: version,
        reason: reason.trim().to_owned(),
    }
}

pub fn quality_spec_metrics_for(
    workspace: &QualityWorkspace,
    spec_id: &str,
) -> Vec<QualitySpecMetricInput> {
    workspace
        .spec_metrics
        .iter()
        .filter(|metric| metric.spec_id == spec_id)
        .map(|metric| QualitySpecMetricInput {
            code: metric.code.clone(),
            label: metric.label.clone(),
            unit: metric.unit.clone(),
            minimum: metric.minimum.clone(),
            maximum: metric.maximum.clone(),
        })
        .collect()
}

pub fn quality_spec_row(workspace: &QualityWorkspace, spec: &QualitySpec) -> Row {
    let limits = workspace
        .spec_metrics
        .iter()
        .filter(|metric| metric.spec_id == spec.id)
        .map(|metric| {
            format!(
                "{} {}–{} {}",
                metric.label,
                metric.minimum.as_deref().unwrap_or("–"),
                metric.maximum.as_deref().unwrap_or("–"),
                metric.unit
            )
        })
        .collect::<Vec<String>>()
        .join("; ");
    Row {
        id: spec.id.clone(),
        title: join_bits(&[&spec.product_name, &spec.name]),
        sub: join_bits(&[&spec.status, &format!("version {}", spec.version), &limits]),
        tag: spec.sku.clone(),
    }
}

pub fn quality_spec_rows(workspace: &QualityWorkspace) -> Vec<Row> {
    workspace
        .specifications
        .iter()
        .map(|spec| quality_spec_row(workspace, spec))
        .collect()
}

pub fn quality_spec_actions(spec: &QualitySpec) -> Vec<(String, String)> {
    if spec.status == "draft" {
        vec![
            ("activate".to_owned(), "Activate for new holds".to_owned()),
            ("cancel".to_owned(), "Cancel draft".to_owned()),
        ]
    } else {
        Vec::new()
    }
}

pub fn quality_spec_metric_lines(text: &str) -> Result<Vec<QualitySpecMetricInput>, String> {
    let mut metrics = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let parts: Vec<String> = line.split('|').map(|part| part.trim().to_owned()).collect();
        if parts.len() > 5 {
            return Err(
                "Use code | label | unit | minimum | maximum for every measurement.".to_owned(),
            );
        }
        let mut fields = parts;
        while fields.len() < 5 {
            fields.push(String::new());
        }
        metrics.push(QualitySpecMetricInput {
            code: fields[0].clone(),
            label: fields[1].clone(),
            unit: fields[2].clone(),
            minimum: Some(fields[3].clone()),
            maximum: Some(fields[4].clone()),
        });
    }
    Ok(metrics)
}

pub fn quality_spec_metric_problems(metrics: &[QualitySpecMetricInput]) -> Vec<String> {
    let mut problems = Vec::new();
    if metrics.is_empty() || metrics.len() > 50 {
        problems.push("Add between one and fifty measurements.".to_owned());
    }
    let mut seen: Vec<String> = Vec::new();
    for metric in metrics {
        let code = metric.code.trim();
        if code.is_empty()
            || code.chars().count() > 40
            || !code
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        {
            problems.push(
                "Use a measurement code between 1 and 40 characters with letters, digits, underscore or hyphen."
                    .to_owned(),
            );
        }
        let lowered = code.to_ascii_lowercase();
        if !lowered.is_empty() && seen.contains(&lowered) {
            problems.push("Each measurement code must be unique.".to_owned());
        } else if !lowered.is_empty() {
            seen.push(lowered);
        }
        if !(2..=120).contains(&metric.label.trim().chars().count()) {
            problems.push("Use a measurement label between 2 and 120 characters.".to_owned());
        }
        if !(1..=40).contains(&metric.unit.trim().chars().count()) {
            problems.push("Use a measurement unit between 1 and 40 characters.".to_owned());
        }
        let low = metric.minimum.as_deref().map(str::trim).unwrap_or_default();
        let high = metric.maximum.as_deref().map(str::trim).unwrap_or_default();
        let low_ok = low.is_empty() || measured_value_ok(low);
        let high_ok = high.is_empty() || measured_value_ok(high);
        if !low_ok || !high_ok {
            problems.push(
                "Use a plain decimal inspection limit with at most six decimal places.".to_owned(),
            );
        } else if low.is_empty() && high.is_empty() {
            problems.push("Every measurement needs a minimum or maximum.".to_owned());
        } else if !low.is_empty() && !high.is_empty() {
            let ordered = match (low.parse::<f64>(), high.parse::<f64>()) {
                (Ok(low), Ok(high)) => low.is_finite() && high.is_finite() && low <= high,
                _ => false,
            };
            if !ordered {
                problems.push("A measurement minimum cannot exceed its maximum.".to_owned());
            }
        }
    }
    problems
}

pub fn quality_spec_save_problems(
    products: &[QualityProductOption],
    product_id: &str,
    name: &str,
    metrics: &[QualitySpecMetricInput],
) -> Vec<String> {
    let mut problems = Vec::new();
    if !products.iter().any(|row| row.id == product_id.trim()) {
        problems.push("Choose a product for the specification.".to_owned());
    }
    if !(3..=160).contains(&name.trim().chars().count()) {
        problems.push("Enter a specification name between 3 and 160 characters.".to_owned());
    }
    problems.extend(quality_spec_metric_problems(metrics));
    problems
}

pub fn quality_spec_save_input(
    product_id: &str,
    name: &str,
    expected_version: Option<i64>,
    metrics: &[QualitySpecMetricInput],
) -> QualitySpecSaveInput {
    let bound = |value: &Option<String>| {
        value
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    QualitySpecSaveInput {
        product_id: product_id.trim().to_owned(),
        name: name.trim().to_owned(),
        expected_version,
        metrics: metrics
            .iter()
            .map(|metric| QualitySpecMetricInput {
                code: metric.code.trim().to_owned(),
                label: metric.label.trim().to_owned(),
                unit: metric.unit.trim().to_owned(),
                minimum: bound(&metric.minimum),
                maximum: bound(&metric.maximum),
            })
            .collect(),
    }
}

pub fn quality_spec_lines_text(metrics: &[QualitySpecMetricInput]) -> String {
    metrics
        .iter()
        .map(|metric| {
            format!(
                "{} | {} | {} | {} | {}",
                metric.code,
                metric.label,
                metric.unit,
                metric.minimum.as_deref().unwrap_or_default(),
                metric.maximum.as_deref().unwrap_or_default()
            )
        })
        .collect::<Vec<String>>()
        .join("\n")
}

pub fn quality_spec_action_problems(action: &str, version: i64, reason: &str) -> Vec<String> {
    let mut problems = Vec::new();
    if !matches!(action.trim(), "activate" | "cancel") {
        problems.push(
            "Choose whether to activate or cancel the draft specification.".to_owned(),
        );
    }
    if version < 1 {
        problems.push("Refresh the draft specification before editing.".to_owned());
    }
    if !(5..=2000).contains(&reason.trim().chars().count()) {
        problems.push("Enter a specification decision reason between 5 and 2000 characters.".to_owned());
    }
    problems
}

pub fn quality_spec_action_input(
    action: &str,
    version: i64,
    reason: &str,
) -> QualitySpecActionInput {
    QualitySpecActionInput {
        expected_version: version,
        action: action.trim().to_owned(),
        reason: reason.trim().to_owned(),
    }
}

pub fn quality_cancellation_row(row: &QualityCancellationRow) -> Row {
    Row {
        id: row.id.clone(),
        title: format!("Version {} · {}", row.version, row.action),
        sub: row.reason.clone(),
        tag: row.actor_id.clone(),
    }
}

pub fn quality_cancellation_rows(items: &[QualityCancellationRow]) -> Vec<Row> {
    items.iter().map(quality_cancellation_row).collect()
}

pub fn quality_cancellation_cursor(page: &QualityCancellationPage) -> Option<QualityCancellationCursor> {
    page.next_before.map(|before| QualityCancellationCursor {
        before,
        head: page.head_version,
        revision: page.history_revision.clone(),
    })
}

pub fn quality_cancellation_merge(
    current: &QualityCancellationPage,
    next: &QualityCancellationPage,
) -> Option<QualityCancellationPage> {
    let before = current.next_before?;
    if next.items.is_empty()
        || next.head_version != current.head_version
        || next.history_revision != current.history_revision
        || next.items.iter().any(|item| item.version >= before)
        || next
            .items
            .iter()
            .any(|item| current.items.iter().any(|held| held.id == item.id))
    {
        return None;
    }
    let mut items = current.items.clone();
    items.extend(next.items.iter().cloned());
    Some(QualityCancellationPage {
        items,
        next_before: next.next_before,
        head_version: next.head_version,
        history_revision: next.history_revision.clone(),
    })
}

pub fn quality_history_changed(error: &SupplyError) -> bool {
    matches!(
        error,
        SupplyError::Conflict { code: Some(code), .. } if code == "QUALITY_HISTORY_CHANGED"
    )
}

pub fn posting_company_ok(view: &PostingSetupView) -> bool {
    let company_id = &view.company_id;
    !company_id.is_empty()
        && company_id.len() <= 200
        && company_id.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
        })
}

pub fn posting_ready(view: &PostingSetupView) -> bool {
    posting_company_ok(view)
        && view.available
        && view.can_configure
        && view.configured != Some(true)
        && view.context_key.as_deref().is_some_and(|key| {
            key.len() == 64
                && key.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        })
}

pub fn posting_create_ok(company_id: &str, key: &str, receipt: &PostingReceipt) -> bool {
    !company_id.is_empty()
        && !key.is_empty()
        && receipt.id == company_id
        && receipt.version == 1
}

pub fn posting_replay_held(
    held: Option<(&str, &str)>,
    view: Option<&PostingSetupView>,
    error: Option<&SupplyError>,
) -> bool {
    let bound = matches!(held, Some((company_id, context_key)) if view.is_some_and(|view| {
        view.company_id == company_id && view.context_key.as_deref() == Some(context_key)
    }));
    bound && error.is_some_and(retryable)
}

pub const POSTING_ACCOUNT_FIELDS: [(&str, &str, &str, &str); 9] = [
    ("receivable", "Receivable account", "asset", "receivable"),
    ("payable", "Payable account", "liability", "payable"),
    ("revenue", "Revenue account", "revenue", "none"),
    ("inventory", "Inventory account", "asset", "none"),
    ("clearing", "Clearing account", "liability", "none"),
    ("cogs", "Cost of goods account", "expense", "none"),
    ("inputTax", "Input tax account", "asset", "none"),
    ("outputTax", "Output tax account", "liability", "none"),
    ("cash", "Cash account", "asset", "bank"),
];

pub fn posting_account_options(
    view: &PostingSetupView,
    chart_id: &str,
    currency: &str,
    category: &str,
    control_kind: &str,
) -> Vec<(String, String)> {
    view.accounts
        .iter()
        .filter(|account| {
            account.chart_id == chart_id
                && account.currency == currency
                && account.category == category
                && account.control_kind == control_kind
        })
        .map(|account: &PostingAccount| {
            let label = join_bits(&[&account.code, &account.name]);
            let label = if label.is_empty() { account.id.clone() } else { label };
            (account.id.clone(), label)
        })
        .collect()
}

pub fn posting_problems(
    view: &PostingSetupView,
    chart_id: &str,
    currency: &str,
    reason: &str,
    selections: &[String],
) -> Vec<String> {
    let mut problems = Vec::new();
    if !posting_ready(view) {
        problems.push("Posting setup is not available for this assignment.".to_owned());
        return problems;
    }
    let chart = view.charts.iter().find(|chart| chart.id == chart_id.trim());
    match chart {
        Some(chart) => {
            if currency.trim() != chart.base_currency {
                problems.push("Choose the chart currency.".to_owned());
            }
        }
        None => problems.push("Choose a chart.".to_owned()),
    }
    if !(3..=1000).contains(&reason.trim().chars().count()) {
        problems.push("Enter a setup reason between 3 and 1000 characters.".to_owned());
    }
    if selections.len() != POSTING_ACCOUNT_FIELDS.len() {
        problems.push("Choose every posting account.".to_owned());
        return problems;
    }
    for ((_, label, category, control), selected) in
        POSTING_ACCOUNT_FIELDS.iter().zip(selections.iter())
    {
        let found = view.accounts.iter().any(|account| {
            account.id == selected.trim()
                && account.chart_id == chart_id.trim()
                && account.currency == currency.trim()
                && account.category == *category
                && account.control_kind == *control
        });
        if !found {
            problems.push(format!("Choose a valid {label}."));
        }
    }
    problems
}

pub fn posting_input(
    view: &PostingSetupView,
    chart_id: &str,
    currency: &str,
    reason: &str,
    selections: &[String],
) -> Option<PostingSetupInput> {
    let context_key = view.context_key.clone()?;
    let get = |index: usize| selections.get(index).map(|value| value.trim().to_owned());
    Some(PostingSetupInput {
        context_key,
        chart_id: chart_id.trim().to_owned(),
        currency: currency.trim().to_owned(),
        reason: reason.trim().to_owned(),
        receivable_account_id: get(0)?,
        payable_account_id: get(1)?,
        revenue_account_id: get(2)?,
        inventory_account_id: get(3)?,
        clearing_account_id: get(4)?,
        cogs_account_id: get(5)?,
        input_tax_account_id: get(6)?,
        output_tax_account_id: get(7)?,
        cash_account_id: get(8)?,
    })
}

fn mint_quality_key(attempt: u64) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("supply-quality-{nonce}-{attempt}"))
}

fn mint_posting_key(attempt: u64) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("supply-posting-{nonce}-{attempt}"))
}

#[allow(non_snake_case)]
#[allow(non_snake_case)]
pub fn StockRegisterJourney(port: Arc<dyn SupplyPort>) -> Element {
    let scope = scope_key("", &port, "stock-register");
    rsx! {
        StockRegisterJourneyScopedView { key: "{scope}", port: Port(port) }
    }
}

#[component]
fn StockRegisterJourneyScopedView(port: Port) -> Element {
    stock_register_journey_body(port.0)
}

fn stock_register_journey_body(port: Arc<dyn SupplyPort>) -> Element {
    let first = port.clone();
    let register_res = use_resource(move || {
        let p = first.clone();
        async move { p.list_stock_register().await }
    });
    let mut query = use_signal(String::new);
    let mut picked = use_signal(|| None::<String>);
    let got = register_res.read();
    let (register, reg_error, reg_waiting) = match view((*got).as_ref()) {
        View::Ready(page) => (Some(page.clone()), None, false),
        View::Fail(error) => (None, Some(error.clone()), false),
        View::Wait => (None, None, true),
    };
    let retry_register = Callback::new(move |_: ()| {
        let mut r = register_res;
        r.restart();
    });
    let search_text = query.read().clone();
    let want = picked.read().clone();
    let stock_items = register
        .as_ref()
        .map(|page| filter_stocks(&page.stock, &search_text))
        .unwrap_or_default();
    let lot_items = register
        .as_ref()
        .map(|page| filter_register_lots(&page.lots, &search_text))
        .unwrap_or_default();
    let count_items = register
        .as_ref()
        .map(|page| filter_register_counts(&page.counts, &search_text))
        .unwrap_or_default();
    let picked_lots = match (&register, &want) {
        (Some(page), Some(key)) => match stock_refs(key) {
            Some((warehouse_id, product_id)) => {
                register_lots_for(page, &warehouse_id, &product_id)
            }
            None => Vec::new(),
        },
        _ => Vec::new(),
    };
    rsx! {
        section { class: "sup-card", aria_label: "Stock register",
            h2 { class: "sup-h2", "Stock register" }
            div { class: "sup-search",
                label { class: "sup-search-label", "Search register" }
                input {
                    id: "sup-register-search",
                    class: "sup-search-input",
                    aria_label: "Search register",
                    r#type: "search",
                    value: "{search_text}",
                    placeholder: "SKU, product, lot or warehouse",
                    oninput: move |evt| query.set(evt.value()),
                }
            }
            if reg_waiting {
                p { class: "sup-muted", "Loading…" }
            }
            if let Some(error) = &reg_error {
                {fail_block(error, retry_register)}
            }
            if let Some(page) = &register {
                p { class: "sup-muted", "{register_totals_line(page)}" }
                if !page.totals.consistent {
                    p { class: "sup-muted", "Tracked stock and lot balances do not reconcile. Review the lots below before relying on these totals." }
                }
                if page.stock.is_empty() && page.lots.is_empty() && page.counts.is_empty() {
                    div { class: "sup-empty",
                        p { class: "sup-empty-title", "No stock register entries" }
                        p { class: "sup-muted", "Stock, lots and counts will appear here as soon as they are recorded." }
                    }
                }
                if !page.stock.is_empty() {
                    h3 { "Stock" }
                    if stock_items.is_empty() {
                        p { class: "sup-muted", "No stock matches your search." }
                    }
                    div { class: "sup-rows",
                        for item in stock_items.clone() {
                            {
                                let row = stock_row(&item);
                                let key = row.id.clone();
                                let active = want.as_ref() == Some(&key);
                                rsx! {
                                    button {
                                        key: "{row.id}",
                                        class: if active { "sup-row sup-row-active" } else { "sup-row" },
                                        aria_pressed: if active { "true" } else { "false" },
                                        onclick: move |_| picked.set(Some(key.clone())),
                                        span {
                                            span { class: "sup-row-title", "{row.title}" }
                                            span { class: "sup-row-sub", "{row.sub}" }
                                        }
                                        span { class: "sup-row-tag", "{row.tag}" }
                                    }
                                }
                            }
                        }
                    }
                }
                if !page.lots.is_empty() {
                    h3 { "Lots" }
                    if lot_items.is_empty() {
                        p { class: "sup-muted", "No lots match your search." }
                    }
                    div { class: "sup-rows",
                        for lot in lot_items.clone() {
                            {
                                let row = register_lot_row(&lot);
                                rsx! {
                                    div {
                                        key: "{row.id}",
                                        class: "sup-row",
                                        span {
                                            span { class: "sup-row-title", "{row.title}" }
                                            span { class: "sup-row-sub", "{row.sub}" }
                                        }
                                        span { class: "sup-row-tag", "{row.tag}" }
                                    }
                                }
                            }
                        }
                    }
                }
                if !page.counts.is_empty() {
                    h3 { "Counts" }
                    if count_items.is_empty() {
                        p { class: "sup-muted", "No counts match your search." }
                    }
                    div { class: "sup-rows",
                        for count in count_items.clone() {
                            {
                                let row = register_count_row(&count, &page.currency);
                                rsx! {
                                    div {
                                        key: "{row.id}",
                                        class: "sup-row",
                                        span {
                                            span { class: "sup-row-title", "{row.title}" }
                                            span { class: "sup-row-sub", "{row.sub}" }
                                        }
                                        span { class: "sup-row-tag", "{row.tag}" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        if want.is_some() {
            section { class: "sup-card", aria_label: "Lots for selected stock",
                h2 { class: "sup-h2", "Lots for selected stock" }
                if picked_lots.is_empty() {
                    p { class: "sup-muted", "No tracked lots for this stock position." }
                }
                div { class: "sup-rows",
                    for lot in picked_lots.clone() {
                        {
                            let row = register_lot_row(&lot);
                            rsx! {
                                div {
                                    key: "{row.id}",
                                    class: "sup-row",
                                    span {
                                        span { class: "sup-row-title", "{row.title}" }
                                        span { class: "sup-row-sub", "{row.sub}" }
                                    }
                                    span { class: "sup-row-tag", "{row.tag}" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn StockRegisterList(port: Arc<dyn SupplyPort>, holding_slug: String) -> Element {
    let scope = scope_key(&holding_slug, &port, "stock-register-list");
    rsx! {
        StockRegisterListView { key: "{scope}", port: Port(port), holding_slug: holding_slug }
    }
}

#[component]
fn StockRegisterListView(port: Port, holding_slug: String) -> Element {
    stock_register_list_body(port.0, holding_slug)
}

fn stock_register_list_body(port: Arc<dyn SupplyPort>, holding_slug: String) -> Element {
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Stock register", &holding_slug)}
            {StockRegisterJourney(port)}
        }
    }
}

pub fn StockMovementJourney(port: Arc<dyn SupplyPort>) -> Element {
    let scope = scope_key("", &port, "stock-movement");
    rsx! {
        StockMovementJourneyScopedView { key: "{scope}", port: Port(port) }
    }
}

#[component]
fn StockMovementJourneyScopedView(port: Port) -> Element {
    stock_movement_journey_body(port.0)
}

fn stock_movement_journey_body(port: Arc<dyn SupplyPort>) -> Element {
    let first = port.clone();
    let avail = use_resource(move || {
        let p = first.clone();
        async move { p.list_availability().await }
    });
    let mut query = use_signal(String::new);
    let mut stack = use_signal(|| vec![None::<String>]);
    let second = port.clone();
    let moves = use_resource(move || {
        let p = second.clone();
        async move {
            let cur = stack.read().last().cloned().unwrap_or_default();
            let out = match cur.as_deref() {
                Some(c) => p.list_movements(Some(c)).await,
                None => p.list_movements(None).await,
            };
            (cur.unwrap_or_default(), out)
        }
    });
    let mut picked_stock = use_signal(|| None::<String>);
    let mut picked_movement = use_signal(|| None::<String>);
    let third = port.clone();
    let stock_record = use_resource(move || {
        let p = third.clone();
        async move {
            let picked = picked_stock.read().clone();
            let out = match &picked {
                Some(key) => match stock_refs(key) {
                    Some((warehouse_id, product_id)) => {
                        p.get_availability_detail(&warehouse_id, &product_id).await
                    }
                    None => Ok(None),
                },
                None => Ok(None),
            };
            (picked.unwrap_or_default(), out)
        }
    });
    let fourth = port.clone();
    let movement_record = use_resource(move || {
        let p = fourth.clone();
        async move {
            let picked = picked_movement.read().clone();
            let out = match &picked {
                Some(id) => p.get_movement(id).await,
                None => Ok(None),
            };
            (picked.unwrap_or_default(), out)
        }
    });
    let got_avail = avail.read();
    let (stock_items, avail_error, avail_waiting) = match view((*got_avail).as_ref()) {
        View::Ready(page) => (page.items.clone(), None, false),
        View::Fail(error) => (Vec::new(), Some(error.clone()), false),
        View::Wait => (Vec::new(), None, true),
    };
    let moves_scope = stack
        .read()
        .last()
        .cloned()
        .flatten()
        .unwrap_or_default();
    let got_moves = moves.read();
    let (move_items, move_error, move_waiting) =
        match scoped_view((*got_moves).as_ref(), &moves_scope) {
        View::Ready(page) => (page.items.clone(), None, false),
        View::Fail(error) => (Vec::new(), Some(error.clone()), false),
        View::Wait => (Vec::new(), None, true),
    };
    let next_cursor = match scoped_view((*got_moves).as_ref(), &moves_scope) {
        View::Ready(page) => page.next_cursor.clone(),
        _ => None,
    };
    let can_back = stack.read().len() > 1;
    let search_text = query.read().clone();
    let visible = filter_stocks(&stock_items, &search_text);
    let stock_rows: Vec<Row> = visible.iter().map(stock_row).collect();
    let retry_avail = Callback::new(move |_: ()| {
        let mut r = avail;
        r.restart();
    });
    let retry_moves = Callback::new(move |_: ()| {
        let mut r = moves;
        r.restart();
    });
    let next_for_more = next_cursor.clone();
    let want_stock = picked_stock.read().clone();
    let want_movement = picked_movement.read().clone();
    let got_stock_record = stock_record.read();
    let got_movement_record = movement_record.read();
    let stock_scope = want_stock.clone().unwrap_or_default();
    let movement_scope = want_movement.clone().unwrap_or_default();
    let retry_stock_record = Callback::new(move |_: ()| {
        let mut r = stock_record;
        r.restart();
    });
    let retry_movement_record = Callback::new(move |_: ()| {
        let mut r = movement_record;
        r.restart();
    });
    let pick_movement = Callback::new(move |id: String| picked_movement.set(Some(id)));
    rsx! {
        section { class: "sup-card", aria_label: "Stock on hand",
            h2 { class: "sup-h2", "Stock on hand" }
            div { class: "sup-search",
                label { class: "sup-search-label", "Search stock" }
                input {
                    id: "sup-stock-search",
                    class: "sup-search-input",
                    aria_label: "Search stock",
                    r#type: "search",
                    value: "{search_text}",
                    placeholder: "SKU, product or warehouse",
                    oninput: move |evt| query.set(evt.value()),
                }
            }
            if avail_waiting {
                p { class: "sup-muted", "Loading…" }
            }
            if let Some(error) = &avail_error {
                {fail_block(error, retry_avail)}
            }
            if !avail_waiting && avail_error.is_none() && stock_items.is_empty() {
                div { class: "sup-empty",
                    p { class: "sup-empty-title", "No stock recorded" }
                    p { class: "sup-muted", "On-hand stock will appear here as soon as it is recorded." }
                }
            }
            if !avail_waiting && avail_error.is_none() && !stock_items.is_empty() && visible.is_empty() {
                p { class: "sup-muted", "No stock matches your search." }
            }
            div { class: "sup-rows",
                for row in stock_rows.clone() {
                    button {
                        key: "{row.id}",
                        class: if want_stock.as_ref() == Some(&row.id) { "sup-row sup-row-active" } else { "sup-row" },
                        aria_pressed: if want_stock.as_ref() == Some(&row.id) { "true" } else { "false" },
                        onclick: move |_| picked_stock.set(Some(row.id.clone())),
                        span {
                            span { class: "sup-row-title", "{row.title}" }
                            span { class: "sup-row-sub", "{row.sub}" }
                        }
                        span { class: "sup-row-tag", "{row.tag}" }
                    }
                }
            }
        }
        if want_stock.is_some() {
            section { class: "sup-card", aria_label: "Stock position record",
                h2 { class: "sup-h2", "Stock position record" }
                match scoped_view((*got_stock_record).as_ref(), &stock_scope) {
                    View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_stock_record),
                    View::Ready(Some(item)) => rsx! { {stock_detail_view(item)} },
                    View::Ready(None) => not_found("Stock position not found"),
                }
            }
        }
        section { class: "sup-card", aria_label: "Stock movements",
            h2 { class: "sup-h2", "Stock movements" }
            if move_waiting {
                p { class: "sup-muted", "Loading…" }
            }
            if let Some(error) = &move_error {
                {fail_block(error, retry_moves)}
            }
            if !move_waiting && move_error.is_none() && move_items.is_empty() {
                div { class: "sup-empty",
                    p { class: "sup-empty-title", "No movements yet" }
                    p { class: "sup-muted", "Stock movements will appear here as soon as they are recorded." }
                }
            }
            if !move_items.is_empty() {
                {movement_rows_view(move_items.clone(), want_movement.clone(), pick_movement)}
            }
            div { class: "sup-actions",
                if can_back {
                    button {
                        class: "sup-btn sup-btn-ghost",
                        onclick: move |_| {
                            let mut pages = stack.write();
                            if pages.len() > 1 {
                                pages.pop();
                            }
                        },
                        "Back"
                    }
                }
                if next_cursor.is_some() {
                    button {
                        class: "sup-btn sup-btn-ghost",
                        onclick: move |_| {
                            if let Some(c) = next_for_more.clone() {
                                stack.write().push(Some(c));
                            }
                        },
                        "Load next page"
                    }
                }
            }
        }
        if let Some(id) = &want_movement {
            section { class: "sup-card", aria_label: "Inventory movement record",
                h2 { class: "sup-h2", "Inventory movement {id}" }
                match scoped_view((*got_movement_record).as_ref(), &movement_scope) {
                    View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_movement_record),
                    View::Ready(Some(item)) => rsx! { {movement_detail_view(item)} },
                    View::Ready(None) => not_found("Inventory movement not found"),
                }
            }
        }
    }
}

#[derive(Clone)]
struct Port(Arc<dyn SupplyPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
fn StockMovementJourneyView(port: Port) -> Element {
    StockMovementJourney(port.0)
}

#[component]
fn StockRegisterJourneyView(port: Port) -> Element {
    StockRegisterJourney(port.0)
}

#[component]
fn TransferJourneyView(port: Port) -> Element {
    TransferJourney(port.0)
}

#[component]
fn TransitJourneyView(port: Port) -> Element {
    TransitJourney(port.0)
}

#[component]
fn StockCountJourneyView(port: Port) -> Element {
    StockCountJourney(port.0)
}

#[component]
fn SupplierPromiseJourneyView(port: Port) -> Element {
    SupplierPromiseJourney(port.0)
}

#[component]
fn PurchaseOrderListJourneyView(port: Port) -> Element {
    PurchaseOrderListJourney(port.0)
}

#[component]
fn SupplierJourneyView(port: Port) -> Element {
    SupplierJourney(port.0)
}

#[component]
fn ProductJourneyView(port: Port) -> Element {
    ProductJourney(port.0)
}

#[component]
fn WarehouseJourneyView(port: Port) -> Element {
    WarehouseJourney(port.0)
}

#[component]
fn QualityJourneyView(port: Port) -> Element {
    QualityJourney(port.0)
}

#[component]
fn LandedJourneyView(port: Port) -> Element {
    LandedJourney(port.0)
}

#[component]
fn ReorderJourneyView(port: Port) -> Element {
    ReorderJourney(port.0)
}

#[component]
fn PostingSetupJourneyView(port: Port) -> Element {
    PostingSetupJourney(port.0)
}

#[allow(non_snake_case)]
pub fn SupplyHome(port: Arc<dyn SupplyPort>, holding_slug: String) -> Element {
    let scope = scope_key(&holding_slug, &port, "home");
    rsx! {
        SupplyHomeView { key: "{scope}", port: Port(port), holding_slug: holding_slug }
    }
}

#[component]
fn SupplyHomeView(port: Port, holding_slug: String) -> Element {
    supply_home_body(port.0, holding_slug)
}

fn supply_home_body(port: Arc<dyn SupplyPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let rfqs = use_resource(move || {
        let p = first.clone();
        async move { p.list_rfqs().await }
    });
    let second = port.clone();
    let bills = use_resource(move || {
        let p = second.clone();
        async move { p.list_bills().await }
    });
    let got_rfqs = rfqs.read();
    let (rfq_value, rfq_caption) = tile(view((*got_rfqs).as_ref()), |page: &RfqPage| {
        page.items.len()
    });
    let got_bills = bills.read();
    let (bill_value, bill_caption) = tile(view((*got_bills).as_ref()), |page: &BillPage| {
        page.items.len()
    });
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Supply home", &holding_slug)}
            section { class: "sup-tiles", aria_label: "Supply summary",
                div { class: "sup-tile",
                    span { class: "sup-tile-label", "Requests for quotation" }
                    span { class: "sup-tile-value", "{rfq_value}" }
                    span { class: "sup-tile-caption", "{rfq_caption}" }
                }
                div { class: "sup-tile",
                    span { class: "sup-tile-label", "Supplier bills" }
                    span { class: "sup-tile-value", "{bill_value}" }
                    span { class: "sup-tile-caption", "{bill_caption}" }
                }
            }
            StockMovementJourneyView { port: Port(port.clone()) }
            StockRegisterJourneyView { port: Port(port.clone()) }
            TransferJourneyView { port: Port(port.clone()) }
            TransitJourneyView { port: Port(port.clone()) }
            StockCountJourneyView { port: Port(port.clone()) }
            SupplierPromiseJourneyView { port: Port(port.clone()) }
            PurchaseOrderListJourneyView { port: Port(port.clone()) }
            SupplierJourneyView { port: Port(port.clone()) }
            ProductJourneyView { port: Port(port.clone()) }
            WarehouseJourneyView { port: Port(port.clone()) }
            QualityJourneyView { port: Port(port.clone()) }
            LandedJourneyView { port: Port(port.clone()) }
            ReorderJourneyView { port: Port(port.clone()) }
            PostingSetupJourneyView { port: Port(port.clone()) }
        }
    }
}

pub fn inventory_quality_pages() -> Vec<Row> {
    [
        ("stock", "Stock & movements"),
        ("counts", "Stock counts"),
        ("transfers", "Transfers & receiving"),
        ("transit", "Stock in transit"),
        ("products", "Products"),
        ("warehouses", "Warehouses"),
        ("quality", "Quality"),
    ]
    .into_iter()
    .map(|(segment, title)| Row {
        id: segment.to_owned(),
        title: title.to_owned(),
        sub: format!("inventory-quality/{segment}"),
        tag: String::new(),
    })
    .collect()
}

#[allow(non_snake_case)]
pub fn InventoryQualityHome(port: Arc<dyn SupplyPort>, holding_slug: String) -> Element {
    let scope = scope_key(&holding_slug, &port, "inventory-quality-home");
    rsx! {
        InventoryQualityHomeView { key: "{scope}", port: Port(port), holding_slug: holding_slug }
    }
}

#[component]
fn InventoryQualityHomeView(port: Port, holding_slug: String) -> Element {
    inventory_quality_home_body(port.0, holding_slug)
}

fn inventory_quality_home_body(port: Arc<dyn SupplyPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let gate = use_resource(move || {
        let p = first.clone();
        async move { p.list_availability().await }
    });
    let got = gate.read();
    let retry = Callback::new(move |_: ()| {
        let mut g = gate;
        g.restart();
    });
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Inventory & quality", &holding_slug)}
            match view((*got).as_ref()) {
                View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                View::Fail(error) => fail_block(error, retry),
                View::Ready(_) => rsx! {
                    StockMovementJourneyView { port: Port(port.clone()) }
                    StockRegisterJourneyView { port: Port(port.clone()) }
                    TransferJourneyView { port: Port(port.clone()) }
                    TransitJourneyView { port: Port(port.clone()) }
                    StockCountJourneyView { port: Port(port.clone()) }
                    ProductJourneyView { port: Port(port.clone()) }
                    WarehouseJourneyView { port: Port(port.clone()) }
                    QualityJourneyView { port: Port(port.clone()) }
                },
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn RfqCreateJourney(port: Arc<dyn SupplyPort>, on_created: Callback<String>) -> Element {
    let scope = scope_key("", &port, "rfq-create");
    rsx! {
        RfqCreateJourneyScopedView { key: "{scope}", port: Port(port), on_created: on_created }
    }
}

#[component]
fn RfqCreateJourneyScopedView(port: Port, on_created: Callback<String>) -> Element {
    rfq_create_journey_body(port.0, on_created)
}

fn rfq_create_journey_body(port: Arc<dyn SupplyPort>, on_created: Callback<String>) -> Element {
    let first = port.clone();
    let options_src = use_resource(move || {
        let p = first.clone();
        async move { p.list_availability().await }
    });
    let mut draft = use_signal(|| None::<(RfqCreateInput, String)>);
    let second = port.clone();
    let made = use_resource(move || {
        let p = second.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((input, key)) => p.create_rfq(&input, &key).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut announced = use_signal(|| None::<String>);
    let mut open = use_signal(|| false);
    let mut title = use_signal(String::new);
    let mut warehouse = use_signal(String::new);
    let mut needed_date = use_signal(String::new);
    let mut demand_evidence = use_signal(String::new);
    let mut form_lines = use_signal(|| vec![(String::new(), String::new())]);
    let got_options = options_src.read();
    let stock_items = match view((*got_options).as_ref()) {
        View::Ready(page) => page.items.clone(),
        _ => Vec::new(),
    };
    let warehouses = warehouse_options(&stock_items);
    let products = product_options(&stock_items);
    let got_made = made.read();
    let held_now = draft.read().clone();
    let created = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt))
            if matches!(&held_now, Some((_, key)) if rfq_create_ok(key, receipt)) =>
        {
            Some(receipt.clone())
        }
        _ => None,
    };
    let create_error = match view((*got_made).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving = draft.read().is_some() && (*got_made).is_none();
    let replay_held = draft.read().is_some() && create_error.as_ref().is_some_and(retryable);
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            let held_now = draft.read().clone();
            if matches!(&held_now, Some((_, key)) if rfq_create_ok(key, receipt))
                && announced.read().as_deref() != Some(receipt.id.as_str())
            {
                announced.set(Some(receipt.id.clone()));
                on_created.call(receipt.id.clone());
            }
        }
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving {
            return;
        }
        let input = create_input(
            &title.read().clone(),
            &warehouse.read().clone(),
            &needed_date.read().clone(),
            &demand_evidence.read().clone(),
            &form_lines.read().clone(),
        );
        let found = create_problems(
            &input.title,
            &input.warehouse_id,
            &input.needed_date,
            &input.demand_evidence,
            &input
                .lines
                .iter()
                .map(|line| (line.product_id.clone(), line.quantity.clone()))
                .collect::<Vec<(String, String)>>(),
        );
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        problems.set(Vec::new());
        let held = draft.read().clone();
        if let Some((held_input, _)) = &held {
            if *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((input, key)));
    });
    let dismiss = Callback::new(move |_: ()| {
        draft.set(None);
        announced.set(None);
    });
    let title_now = title.read().clone();
    let warehouse_now = warehouse.read().clone();
    let date_now = needed_date.read().clone();
    let evidence_now = demand_evidence.read().clone();
    let lines_now = form_lines.read().clone();
    let problems_now = problems.read().clone();
    let is_open = open.read().clone();
    rsx! {
        section { class: "sup-card", aria_label: "New quotation request",
            div { class: "sup-form-head",
                h2 { class: "sup-h2", "New quotation request" }
                button {
                    class: "sup-btn sup-btn-ghost",
                    aria_expanded: if is_open { "true" } else { "false" },
                    onclick: move |_| {
                        let now = open.read().clone();
                        open.set(!now);
                    },
                    if is_open { "Close form" } else { "New request" }
                }
            }
            if is_open {
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-rfq-title", "Title" }
                    input {
                        id: "sup-rfq-title",
                        class: "sup-search-input",
                        r#type: "text",
                        value: "{title_now}",
                        disabled: saving,
                        placeholder: "What do you need quoted?",
                        oninput: move |evt| title.set(evt.value()),
                    }
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-rfq-warehouse", "Warehouse" }
                    if warehouses.is_empty() {
                        input {
                            id: "sup-rfq-warehouse",
                            class: "sup-search-input",
                            r#type: "text",
                            value: "{warehouse_now}",
                            disabled: saving,
                            placeholder: "Warehouse id",
                            oninput: move |evt| warehouse.set(evt.value()),
                        }
                    } else {
                        select {
                            id: "sup-rfq-warehouse",
                            class: "sup-search-input",
                            value: "{warehouse_now}",
                            disabled: saving,
                            onchange: move |evt| warehouse.set(evt.value()),
                            option { value: "", "Select warehouse" }
                            for (id, name) in warehouses.clone() {
                                option { key: "{id}", value: "{id}", "{name}" }
                            }
                        }
                    }
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-rfq-date", "Needed date" }
                    input {
                        id: "sup-rfq-date",
                        class: "sup-search-input",
                        r#type: "date",
                        value: "{date_now}",
                        disabled: saving,
                        oninput: move |evt| needed_date.set(evt.value()),
                    }
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-rfq-evidence", "Demand evidence" }
                    textarea {
                        id: "sup-rfq-evidence",
                        class: "sup-search-input",
                        rows: "3",
                        value: "{evidence_now}",
                        disabled: saving,
                        placeholder: "Why is this needed?",
                        oninput: move |evt| demand_evidence.set(evt.value()),
                    }
                }
                h3 { class: "sup-h3", "Products" }
                for (index, line) in lines_now.clone().into_iter().enumerate() {
                    div { class: "sup-line-row", key: "{index}",
                        if products.is_empty() {
                            input {
                                class: "sup-search-input",
                                r#type: "text",
                                value: "{line.0}",
                                disabled: saving,
                                placeholder: "Product id",
                                aria_label: "Product",
                                oninput: move |evt| {
                                    let mut next = form_lines.read().clone();
                                    next[index].0 = evt.value();
                                    form_lines.set(next);
                                },
                            }
                        } else {
                            select {
                                class: "sup-search-input",
                                value: "{line.0}",
                                disabled: saving,
                                aria_label: "Product",
                                onchange: move |evt| {
                                    let mut next = form_lines.read().clone();
                                    next[index].0 = evt.value();
                                    form_lines.set(next);
                                },
                                option { value: "", "Select product" }
                                for (id, label) in products.clone() {
                                    option { key: "{id}", value: "{id}", "{label}" }
                                }
                            }
                        }
                        input {
                            class: "sup-search-input",
                            r#type: "text",
                            inputmode: "decimal",
                            value: "{line.1}",
                            disabled: saving,
                            placeholder: "Quantity",
                            aria_label: "Quantity",
                            oninput: move |evt| {
                                let mut next = form_lines.read().clone();
                                next[index].1 = evt.value();
                                form_lines.set(next);
                            },
                        }
                        if lines_now.len() > 1 {
                            button {
                                class: "sup-btn sup-btn-ghost",
                                disabled: saving,
                                aria_label: "Remove line",
                                onclick: move |_| {
                                    let mut next = form_lines.read().clone();
                                    next.remove(index);
                                    form_lines.set(next);
                                },
                                "Remove"
                            }
                        }
                    }
                }
                div { class: "sup-actions",
                    button {
                        class: "sup-btn sup-btn-ghost",
                        disabled: saving || lines_now.len() >= 20,
                        onclick: move |_| {
                            let mut next = form_lines.read().clone();
                            if next.len() < 20 {
                                next.push((String::new(), String::new()));
                                form_lines.set(next);
                            }
                        },
                        "Add product line"
                    }
                    button {
                        class: "sup-btn",
                        disabled: saving,
                        onclick: move |_| submit.call(()),
                        if saving { "Creating…" } else { "Create request" }
                    }
                }
                if !problems_now.is_empty() {
                    div { class: "sup-problems", role: "alert",
                        for problem in problems_now.clone() {
                            p { class: "sup-error", "{problem}" }
                        }
                    }
                }
                if saving {
                    p { class: "sup-muted", "Creating your quotation request…" }
                }
                if let Some(error) = &create_error {
                    {fail_block(error, retry_made)}
                }
                if let Some(receipt) = &created {
                    div { class: "sup-created", role: "status",
                        p { "Quotation request created — {receipt.id} (version {receipt.version}). It is selected in the list below." }
                        button {
                            class: "sup-btn sup-btn-ghost",
                            onclick: move |_| dismiss.call(()),
                            "Dismiss"
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn RfqList(port: Arc<dyn SupplyPort>, holding_slug: String) -> Element {
    let scope = scope_key(&holding_slug, &port, "rfq-list");
    rsx! {
        RfqListView { key: "{scope}", port: Port(port), holding_slug: holding_slug }
    }
}

#[component]
fn RfqListView(port: Port, holding_slug: String) -> Element {
    rfq_list_body(port.0, holding_slug)
}

fn rfq_list_body(port: Arc<dyn SupplyPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_rfqs().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            let out = match &want {
                Some(id) => p.get_rfq_detail(id).await,
                None => Ok(None),
            };
            (want.unwrap_or_default(), out)
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (rfq_rows(page), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let got_record = record.read();
    let record_scope = want.clone().unwrap_or_default();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let on_created = Callback::new(move |id: String| {
        picked.set(Some(id));
        let mut l = list;
        l.restart();
    });
    let on_acted = Callback::new(move |_: String| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Requests for quotation", &holding_slug)}
            {RfqCreateJourney(port.clone(), on_created)}
            section { class: "sup-card", aria_label: "Requests for quotation",
                h2 { class: "sup-h2", "Requests for quotation" }
                if waiting {
                    p { class: "sup-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "sup-empty",
                        p { class: "sup-empty-title", "No requests yet" }
                        p { class: "sup-muted", "New requests for quotation will appear here as soon as they arrive." }
                    }
                }
                div { class: "sup-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "sup-row sup-row-active" } else { "sup-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "sup-row-title", "{row.title}" }
                                span { class: "sup-row-sub", "{row.sub}" }
                            }
                            span { class: "sup-row-tag", "{row.tag}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "sup-card", aria_label: "Quotation request record",
                    h2 { class: "sup-h2", "Request {id}" }
                    match scoped_view((*got_record).as_ref(), &record_scope) {
                        View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! {
                            {rfq_detail(&detail.rfq)}
                            RfqActJourneyView { port: Port(port.clone()), detail: detail.clone(), on_acted }
                        },
                        View::Ready(None) => not_found("Request not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn RfqRecord(port: Arc<dyn SupplyPort>, holding_slug: String, id: String) -> Element {
    let scope = scope_key(&holding_slug, &port, &id);
    rsx! {
        RfqRecordView { key: "{scope}", port: Port(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn RfqRecordView(port: Port, holding_slug: String, id: String) -> Element {
    rfq_record_body(port.0, holding_slug, id)
}

fn rfq_record_body(port: Arc<dyn SupplyPort>, holding_slug: String, id: String) -> Element {
    let mut held = use_signal(|| (port.clone(), id.clone()));
    let held_now = held.read().clone();
    if held_now.1 != id || !Arc::ptr_eq(&held_now.0, &port) {
        held.set((port.clone(), id.clone()));
    }
    let record = use_resource(move || {
        async move {
            let (p, want) = held.read().clone();
            let out = p.get_rfq_detail(&want).await;
            (want, out)
        }
    });
    let want = held.read().clone().1;
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let on_acted = Callback::new(move |_: String| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Request for quotation", &holding_slug)}
            section { class: "sup-card", aria_label: "Quotation request record",
                match scoped_view((*got).as_ref(), &want) {
                    View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! {
                        {rfq_detail(&detail.rfq)}
                        RfqActJourneyView { port: Port(port.clone()), detail: detail.clone(), on_acted }
                    },
                    View::Ready(None) => not_found("Request not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn RfqActJourney(
    port: Arc<dyn SupplyPort>,
    detail: RfqDetail,
    on_acted: Callback<String>,
) -> Element {
    let scope = scope_key("", &port, &format!("rfq-act\u{1f}{}", detail.rfq.id));
    rsx! {
        RfqActJourneyScopedView { key: "{scope}", port: Port(port), detail: detail, on_acted: on_acted }
    }
}

#[component]
fn RfqActJourneyScopedView(port: Port, detail: RfqDetail, on_acted: Callback<String>) -> Element {
    rfq_act_journey_body(port.0, detail, on_acted)
}

fn rfq_act_journey_body(
    port: Arc<dyn SupplyPort>,
    detail: RfqDetail,
    on_acted: Callback<String>,
) -> Element {
    let first = port.clone();
    let suppliers_src = use_resource(move || {
        let p = first.clone();
        async move { p.list_rfq_suppliers().await }
    });
    let mut draft = use_signal(|| None::<(String, RfqActInput, String)>);
    let second = port.clone();
    let made = use_resource(move || {
        let p = second.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((rfq_id, input, key)) => p.act_rfq(&rfq_id, &input, &key).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut announced = use_signal(|| None::<String>);
    let mut offer_problems = use_signal(Vec::<String>::new);
    let mut transition_problems = use_signal(Vec::<String>::new);
    let mut supplier = use_signal(String::new);
    let mut reference = use_signal(String::new);
    let mut evidence = use_signal(String::new);
    let mut arrival = use_signal(String::new);
    let mut valid_until = use_signal(String::new);
    let line_count = detail.lines.len();
    let mut offer_lines =
        use_signal(move || vec![(String::new(), "0".to_owned()); line_count]);
    let first_action = rfq_actions(&detail)
        .first()
        .map(|(value, _)| value.clone())
        .unwrap_or_else(|| "cancel".to_owned());
    let mut t_action = use_signal(move || first_action.clone());
    let first_offer = detail
        .current
        .first()
        .map(|offer| offer.id.clone())
        .unwrap_or_default();
    let mut t_offer = use_signal(move || first_offer.clone());
    let mut t_reason = use_signal(String::new);
    let rfq_id_now = detail.rfq.id.clone();
    let got_suppliers = suppliers_src.read();
    let got_made = made.read();
    let acted = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt)) if receipt.id == rfq_id_now => Some(receipt.clone()),
        _ => None,
    };
    let held_id = draft.read().as_ref().map(|(held_id, _, _)| held_id.clone());
    let held_for_rfq = held_id.as_deref() == Some(rfq_id_now.as_str());
    let act_error = if held_for_rfq {
        match view((*got_made).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        }
    } else {
        None
    };
    let saving = held_for_rfq && made.pending() && acted.is_none();
    let replay_held = rfq_act_replay_held(
        held_id.as_deref(),
        &rfq_id_now,
        act_error.as_ref(),
    );
    let rfq_id_then = rfq_id_now.clone();
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            let held_now = draft.read().clone();
            let held_here =
                matches!(&held_now, Some((held_id, _, _)) if held_id.as_str() == rfq_id_then.as_str());
            if held_here && receipt.id.as_str() == rfq_id_then.as_str() {
                let tag = format!("{}:{}", receipt.id, receipt.version);
                if announced.read().as_deref() != Some(tag.as_str()) {
                    announced.set(Some(tag));
                    on_acted.call(receipt.id.clone());
                }
            }
        }
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let retry_suppliers = Callback::new(move |_: ()| {
        let mut r = suppliers_src;
        r.restart();
    });
    let detail_now = detail.clone();
    let submit_offer = Callback::new(move |_: ()| {
        let held_now = draft.read().clone();
        let pending_now = made.pending();
        if rfq_act_pending_blocked(
            held_now.as_ref().map(|(held_id, _, _)| held_id.as_str()),
            &detail_now.rfq.id,
            pending_now,
        ) {
            return;
        }
        if replay_held {
            offer_problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving {
            return;
        }
        if !rfq_offer_ready(&detail_now) {
            offer_problems.set(vec![
                "This request is not collecting supplier offers from your current access."
                    .to_owned(),
            ]);
            return;
        }
        let raw_lines = offer_lines.read().clone();
        let mut tuples: Vec<(String, String, i64)> = Vec::with_capacity(detail_now.lines.len());
        for (index, line) in detail_now.lines.iter().enumerate() {
            let (price, tax) = raw_lines
                .get(index)
                .cloned()
                .unwrap_or_else(|| (String::new(), String::new()));
            match tax_bps_of(&tax) {
                Some(bps) => tuples.push((line.id.clone(), price, bps)),
                None => {
                    offer_problems.set(vec![
                        "Offer tax must be between 0 and 100 percent.".to_owned(),
                    ]);
                    return;
                }
            }
        }
        let found = rfq_offer_problems(
            &detail_now,
            &supplier.read().clone(),
            &reference.read().clone(),
            &evidence.read().clone(),
            &arrival.read().clone(),
            &valid_until.read().clone(),
            &tuples,
        );
        if !found.is_empty() {
            offer_problems.set(found);
            return;
        }
        offer_problems.set(Vec::new());
        let input = RfqActInput::Offer(rfq_offer_input(
            detail_now.version,
            &supplier.read().clone(),
            &reference.read().clone(),
            &evidence.read().clone(),
            &arrival.read().clone(),
            &valid_until.read().clone(),
            &tuples,
        ));
        let held = draft.read().clone();
        if let Some((held_id, held_input, _)) = &held {
            if *held_id == detail_now.rfq.id && *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_key(next) else {
            offer_problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((detail_now.rfq.id.clone(), input, key)));
    });
    let detail_then = detail.clone();
    let submit_transition = Callback::new(move |_: ()| {
        let held_now = draft.read().clone();
        let pending_now = made.pending();
        if rfq_act_pending_blocked(
            held_now.as_ref().map(|(held_id, _, _)| held_id.as_str()),
            &detail_then.rfq.id,
            pending_now,
        ) {
            return;
        }
        if replay_held {
            transition_problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving {
            return;
        }
        let action_now = t_action.read().clone();
        let offer_now = if action_now.trim() == "submit" {
            t_offer.read().clone()
        } else {
            String::new()
        };
        let found = rfq_transition_problems(
            &detail_then,
            &action_now,
            &offer_now,
            &t_reason.read().clone(),
        );
        if !found.is_empty() {
            transition_problems.set(found);
            return;
        }
        transition_problems.set(Vec::new());
        let input = RfqActInput::Transition(rfq_transition_input(
            &action_now,
            detail_then.version,
            &offer_now,
            &t_reason.read().clone(),
        ));
        let held = draft.read().clone();
        if let Some((held_id, held_input, _)) = &held {
            if *held_id == detail_then.rfq.id && *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_key(next) else {
            transition_problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((detail_then.rfq.id.clone(), input, key)));
    });
    let (suppliers_list, suppliers_error, suppliers_waiting) = match view((*got_suppliers).as_ref()) {
        View::Ready(options) => (supplier_options(&options.items), None, false),
        View::Fail(error) => (Vec::new(), Some(error.clone()), false),
        View::Wait => (Vec::new(), None, true),
    };
    let actions_now = rfq_actions(&detail);
    let offer_ready_now = rfq_offer_ready(&detail);
    let current_options = current_offer_options(&detail);
    let supplier_now = supplier.read().clone();
    let reference_now = reference.read().clone();
    let evidence_now = evidence.read().clone();
    let arrival_now = arrival.read().clone();
    let valid_now = valid_until.read().clone();
    let offer_lines_now = offer_lines.read().clone();
    let t_action_now = t_action.read().clone();
    let t_offer_now = t_offer.read().clone();
    let t_reason_now = t_reason.read().clone();
    let offer_problems_now = offer_problems.read().clone();
    let transition_problems_now = transition_problems.read().clone();
    let status_now = detail.rfq.status.clone();
    rsx! {
        div {
            if let Some(receipt) = &acted {
                div { class: "sup-created", role: "status",
                    p { "Request updated — {receipt.status} (version {receipt.version})." }
                }
            } else {
                if offer_ready_now {
                    div {
                        h3 { class: "sup-h3", "Record supplier offer" }
                        if suppliers_waiting {
                            p { class: "sup-muted", "Loading suppliers…" }
                        }
                        if let Some(error) = &suppliers_error {
                            {fail_block(error, retry_suppliers)}
                        }
                        div { class: "sup-form-field",
                            label { class: "sup-search-label", r#for: "sup-rfq-offer-supplier", "Supplier" }
                            select {
                                id: "sup-rfq-offer-supplier",
                                class: "sup-search-input",
                                value: "{supplier_now}",
                                disabled: saving || suppliers_waiting || suppliers_error.is_some(),
                                onchange: move |evt| supplier.set(evt.value()),
                                option { value: "", "Select supplier" }
                                for (id, label) in suppliers_list.clone() {
                                    option { key: "{id}", value: "{id}", "{label}" }
                                }
                            }
                        }
                        if !suppliers_waiting && suppliers_error.is_none() && suppliers_list.is_empty() {
                            p { class: "sup-muted", "No active suppliers are available for offers." }
                        }
                        div { class: "sup-form-field",
                            label { class: "sup-search-label", r#for: "sup-rfq-offer-reference", "Quotation reference" }
                            input {
                                id: "sup-rfq-offer-reference",
                                class: "sup-search-input",
                                r#type: "text",
                                value: "{reference_now}",
                                disabled: saving,
                                placeholder: "Supplier quote number or reference",
                                oninput: move |evt| reference.set(evt.value()),
                            }
                        }
                        div { class: "sup-form-field",
                            label { class: "sup-search-label", r#for: "sup-rfq-offer-evidence", "Quotation evidence and terms" }
                            textarea {
                                id: "sup-rfq-offer-evidence",
                                class: "sup-search-input",
                                rows: "3",
                                value: "{evidence_now}",
                                disabled: saving,
                                placeholder: "Terms, delivery conditions and evidence notes",
                                oninput: move |evt| evidence.set(evt.value()),
                            }
                        }
                        div { class: "sup-form-field",
                            label { class: "sup-search-label", r#for: "sup-rfq-offer-arrival", "Quoted arrival" }
                            input {
                                id: "sup-rfq-offer-arrival",
                                class: "sup-search-input",
                                r#type: "date",
                                value: "{arrival_now}",
                                disabled: saving,
                                onchange: move |evt| arrival.set(evt.value()),
                            }
                        }
                        div { class: "sup-form-field",
                            label { class: "sup-search-label", r#for: "sup-rfq-offer-valid", "Quote valid through" }
                            input {
                                id: "sup-rfq-offer-valid",
                                class: "sup-search-input",
                                r#type: "date",
                                value: "{valid_now}",
                                disabled: saving,
                                onchange: move |evt| valid_until.set(evt.value()),
                            }
                        }
                        for (index, line) in detail.lines.iter().enumerate() {
                            {
                                let label = rfq_offer_line_label(line);
                                let price_now = offer_lines_now.get(index).map(|(price, _)| price.clone()).unwrap_or_default();
                                let tax_now = offer_lines_now.get(index).map(|(_, tax)| tax.clone()).unwrap_or_default();
                                rsx! {
                                    div { class: "sup-form-field", key: "{line.id}",
                                        p { class: "sup-muted", "{label}" }
                                        label { class: "sup-search-label", r#for: "sup-rfq-offer-price-{index}", "Offer unit price" }
                                        input {
                                            id: "sup-rfq-offer-price-{index}",
                                            class: "sup-search-input",
                                            r#type: "text",
                                            value: "{price_now}",
                                            disabled: saving,
                                            placeholder: "0.00",
                                            oninput: move |evt| {
                                                let mut lines = offer_lines.read().clone();
                                                if let Some(slot) = lines.get_mut(index) {
                                                    slot.0 = evt.value();
                                                }
                                                offer_lines.set(lines);
                                            },
                                        }
                                        label { class: "sup-search-label", r#for: "sup-rfq-offer-tax-{index}", "Offer tax (%)" }
                                        input {
                                            id: "sup-rfq-offer-tax-{index}",
                                            class: "sup-search-input",
                                            r#type: "text",
                                            value: "{tax_now}",
                                            disabled: saving,
                                            placeholder: "0",
                                            oninput: move |evt| {
                                                let mut lines = offer_lines.read().clone();
                                                if let Some(slot) = lines.get_mut(index) {
                                                    slot.1 = evt.value();
                                                }
                                                offer_lines.set(lines);
                                            },
                                        }
                                    }
                                }
                            }
                        }
                        div { class: "sup-actions",
                            button {
                                class: "sup-btn",
                                disabled: saving,
                                onclick: move |_| submit_offer.call(()),
                                if saving { "Recording…" } else { "Record quotation" }
                            }
                        }
                        if !offer_problems_now.is_empty() {
                            div { class: "sup-problems", role: "alert",
                                for problem in offer_problems_now.clone() {
                                    p { class: "sup-error", "{problem}" }
                                }
                            }
                        }
                    }
                }
                if !actions_now.is_empty() {
                    div {
                        h3 { class: "sup-h3", "Award review" }
                        div { class: "sup-form-field",
                            label { class: "sup-search-label", r#for: "sup-rfq-act-action", "Action" }
                            select {
                                id: "sup-rfq-act-action",
                                class: "sup-search-input",
                                value: "{t_action_now}",
                                disabled: saving,
                                onchange: move |evt| t_action.set(evt.value()),
                                for (value, label) in actions_now.clone() {
                                    option { key: "{value}", value: "{value}", "{label}" }
                                }
                            }
                        }
                        if status_now == "collecting" && !current_options.is_empty() {
                            div { class: "sup-form-field",
                                label { class: "sup-search-label", r#for: "sup-rfq-act-offer", "Proposed offer" }
                                select {
                                    id: "sup-rfq-act-offer",
                                    class: "sup-search-input",
                                    value: "{t_offer_now}",
                                    disabled: saving,
                                    onchange: move |evt| t_offer.set(evt.value()),
                                    for (id, label) in current_options.clone() {
                                        option { key: "{id}", value: "{id}", "{label}" }
                                    }
                                }
                            }
                        }
                        div { class: "sup-form-field",
                            label { class: "sup-search-label", r#for: "sup-rfq-act-reason", "Decision and delivery exception reason" }
                            textarea {
                                id: "sup-rfq-act-reason",
                                class: "sup-search-input",
                                rows: "3",
                                value: "{t_reason_now}",
                                disabled: saving,
                                placeholder: "Why is this decision being recorded?",
                                oninput: move |evt| t_reason.set(evt.value()),
                            }
                        }
                        if status_now == "review" && !detail.can_approve {
                            p { class: "sup-muted", "A different purchasing manager must approve the creator, proposer and selected offer recorder." }
                        }
                        div { class: "sup-actions",
                            button {
                                class: "sup-btn",
                                disabled: saving,
                                onclick: move |_| submit_transition.call(()),
                                if saving { "Recording…" } else { "Record decision" }
                            }
                        }
                        if !transition_problems_now.is_empty() {
                            div { class: "sup-problems", role: "alert",
                                for problem in transition_problems_now.clone() {
                                    p { class: "sup-error", "{problem}" }
                                }
                            }
                        }
                    }
                }
                if !offer_ready_now && actions_now.is_empty() {
                    if detail.source_blocked {
                        p { class: "sup-muted", "The assigned requisition changed. Resolve the source or cancel this request." }
                    } else if matches!(status_now.as_str(), "ordered" | "cancelled") {
                        p { class: "sup-muted", "This request is {status_now} and cannot change." }
                    } else {
                        p { class: "sup-muted", "No actions are available for this request from your current access." }
                    }
                }
                if saving {
                    p { class: "sup-muted", "Recording your change…" }
                }
                if let Some(error) = &act_error {
                    {fail_block(error, retry_made)}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn BillDecisionJourney(
    port: Arc<dyn SupplyPort>,
    detail: BillDetail,
    on_decided: Callback<String>,
) -> Element {
    let scope = scope_key("", &port, &format!("bill-decision\u{1f}{}", detail.bill.id));
    rsx! {
        BillDecisionJourneyScopedView { key: "{scope}", port: Port(port), detail: detail, on_decided: on_decided }
    }
}

#[component]
fn BillDecisionJourneyScopedView(port: Port, detail: BillDetail, on_decided: Callback<String>) -> Element {
    bill_decision_journey_body(port.0, detail, on_decided)
}

fn bill_decision_journey_body(
    port: Arc<dyn SupplyPort>,
    detail: BillDetail,
    on_decided: Callback<String>,
) -> Element {
    let mut draft = use_signal(|| None::<(String, BillDecisionInput, String)>);
    let second = port.clone();
    let made = use_resource(move || {
        let p = second.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((bill_id, input, key)) => {
                    p.decide_bill(&bill_id, &input, &key).await.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut announced = use_signal(|| None::<String>);
    let mut action = use_signal(|| "approve".to_owned());
    let mut reason = use_signal(String::new);
    let mut variance = use_signal(String::new);
    let bill_id_now = detail.bill.id.clone();
    let got_made = made.read();
    let decided = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt)) if receipt.id == bill_id_now => Some(receipt.clone()),
        _ => None,
    };
    let held_id = draft.read().as_ref().map(|(held_id, _, _)| held_id.clone());
    let held_for_bill = held_id.as_deref() == Some(bill_id_now.as_str());
    let decide_error = if held_for_bill {
        match view((*got_made).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        }
    } else {
        None
    };
    let saving = held_for_bill && (*got_made).is_none() && decided.is_none();
    let replay_held = decide_replay_held(held_id.as_deref(), &bill_id_now, decide_error.as_ref());
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            let tag = format!("{}:{}", receipt.id, receipt.version);
            if announced.read().as_deref() != Some(tag.as_str()) {
                announced.set(Some(tag));
                on_decided.call(receipt.id.clone());
            }
        }
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let ready_now = decide_ready(&detail);
    let detail_now = detail.clone();
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving {
            return;
        }
        if !decide_ready(&detail_now) {
            problems.set(vec![
                "This bill cannot be reviewed from your current access.".to_owned(),
            ]);
            return;
        }
        let input = decide_input(
            &action.read().clone(),
            detail_now.version,
            &reason.read().clone(),
            &variance.read().clone(),
        );
        let found = decide_problems(
            &input.action,
            input.expected_version,
            &input.reason,
            input.variance_account_id.as_deref().unwrap_or(""),
        );
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        problems.set(Vec::new());
        let held = draft.read().clone();
        if let Some((held_id, held_input, _)) = &held {
            if *held_id == detail_now.bill.id && *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_bill_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((detail_now.bill.id.clone(), input, key)));
    });
    let accounts = account_options(&detail.accounts);
    let action_now = action.read().clone();
    let reason_now = reason.read().clone();
    let variance_now = variance.read().clone();
    let problems_now = problems.read().clone();
    rsx! {
        div {
            h3 { class: "sup-h3", "Review this bill" }
            if let Some(receipt) = &decided {
                div { class: "sup-created", role: "status",
                    p { "Bill decision recorded — {receipt.status} (version {receipt.version})." }
                }
            } else if !ready_now {
                p { class: "sup-muted", "You cannot review this bill. A reviewer other than its preparer, with Finance approval access, is required." }
            } else {
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-bill-action", "Decision" }
                    select {
                        id: "sup-bill-action",
                        class: "sup-search-input",
                        value: "{action_now}",
                        disabled: saving,
                        onchange: move |evt| action.set(evt.value()),
                        option { value: "approve", "Approve" }
                        option { value: "return", "Return for correction" }
                    }
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-bill-reason", "Reason" }
                    textarea {
                        id: "sup-bill-reason",
                        class: "sup-search-input",
                        rows: "3",
                        value: "{reason_now}",
                        disabled: saving,
                        placeholder: "Why is this bill being approved or returned?",
                        oninput: move |evt| reason.set(evt.value()),
                    }
                }
                if !accounts.is_empty() {
                    div { class: "sup-form-field",
                        label { class: "sup-search-label", r#for: "sup-bill-variance", "Variance account" }
                        select {
                            id: "sup-bill-variance",
                            class: "sup-search-input",
                            value: "{variance_now}",
                            disabled: saving,
                            onchange: move |evt| variance.set(evt.value()),
                            option { value: "", "No variance account" }
                            for (id, label) in accounts.clone() {
                                option { key: "{id}", value: "{id}", "{label}" }
                            }
                        }
                    }
                }
                div { class: "sup-actions",
                    button {
                        class: "sup-btn",
                        disabled: saving,
                        onclick: move |_| submit.call(()),
                        if saving { "Recording…" } else { "Record decision" }
                    }
                }
                if !problems_now.is_empty() {
                    div { class: "sup-problems", role: "alert",
                        for problem in problems_now.clone() {
                            p { class: "sup-error", "{problem}" }
                        }
                    }
                }
                if saving {
                    p { class: "sup-muted", "Recording your decision…" }
                }
                if let Some(error) = &decide_error {
                    {fail_block(error, retry_made)}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn BillCaptureJourney(port: Arc<dyn SupplyPort>, on_captured: Callback<String>) -> Element {
    let scope = scope_key("", &port, "bill-capture");
    rsx! {
        BillCaptureJourneyScopedView { key: "{scope}", port: Port(port), on_captured: on_captured }
    }
}

#[component]
fn BillCaptureJourneyScopedView(port: Port, on_captured: Callback<String>) -> Element {
    bill_capture_journey_body(port.0, on_captured)
}

fn bill_capture_journey_body(port: Arc<dyn SupplyPort>, on_captured: Callback<String>) -> Element {
    let mut draft = use_signal(|| None::<(BillCaptureInput, String)>);
    let second = port.clone();
    let made = use_resource(move || {
        let p = second.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((input, key)) => p.capture_bill(&input, &key).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut announced = use_signal(|| None::<String>);
    let mut open = use_signal(|| false);
    let mut reference = use_signal(String::new);
    let mut invoice_date = use_signal(String::new);
    let mut due_date = use_signal(String::new);
    let mut evidence = use_signal(String::new);
    let mut form_receipts = use_signal(|| vec![(String::new(), String::new())]);
    let mut form_lines = use_signal(|| vec![BillCaptureLineDraft::empty()]);
    let got_made = made.read();
    let captured = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt)) => Some(receipt.clone()),
        _ => None,
    };
    let capture_error = match view((*got_made).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let held = draft.read().is_some();
    let saving = held && (*got_made).is_none();
    let replay_held = capture_replay_held(held, capture_error.as_ref());
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            if announced.read().as_deref() != Some(receipt.id.as_str()) {
                announced.set(Some(receipt.id.clone()));
                on_captured.call(receipt.id.clone());
            }
        }
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving {
            return;
        }
        let input = capture_input(
            &reference.read().clone(),
            &invoice_date.read().clone(),
            &due_date.read().clone(),
            &evidence.read().clone(),
            &form_receipts.read().clone(),
            &form_lines.read().clone(),
        );
        let found = capture_problems(&input);
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        problems.set(Vec::new());
        let held = draft.read().clone();
        if let Some((held_input, _)) = &held {
            if *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_capture_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((input, key)));
    });
    let dismiss = Callback::new(move |_: ()| {
        draft.set(None);
        announced.set(None);
    });
    let reference_now = reference.read().clone();
    let invoice_now = invoice_date.read().clone();
    let due_now = due_date.read().clone();
    let evidence_now = evidence.read().clone();
    let receipts_now = form_receipts.read().clone();
    let lines_now = form_lines.read().clone();
    let problems_now = problems.read().clone();
    let is_open = open.read().clone();
    rsx! {
        section { class: "sup-card", aria_label: "Capture supplier bill",
            div { class: "sup-form-head",
                h2 { class: "sup-h2", "Capture supplier bill" }
                button {
                    class: "sup-btn sup-btn-ghost",
                    aria_expanded: if is_open { "true" } else { "false" },
                    onclick: move |_| {
                        let now = open.read().clone();
                        open.set(!now);
                    },
                    if is_open { "Close form" } else { "New bill" }
                }
            }
            p { class: "sup-muted", "Capturing a bill needs Finance write access for the selected goods receipts in this workspace." }
            if is_open {
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-capture-reference", "Invoice reference" }
                    input {
                        id: "sup-capture-reference",
                        class: "sup-search-input",
                        r#type: "text",
                        value: "{reference_now}",
                        disabled: saving,
                        placeholder: "Supplier invoice number",
                        oninput: move |evt| reference.set(evt.value()),
                    }
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-capture-invoice-date", "Invoice date" }
                    input {
                        id: "sup-capture-invoice-date",
                        class: "sup-search-input",
                        r#type: "date",
                        value: "{invoice_now}",
                        disabled: saving,
                        oninput: move |evt| invoice_date.set(evt.value()),
                    }
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-capture-due-date", "Due date" }
                    input {
                        id: "sup-capture-due-date",
                        class: "sup-search-input",
                        r#type: "date",
                        value: "{due_now}",
                        disabled: saving,
                        oninput: move |evt| due_date.set(evt.value()),
                    }
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-capture-evidence", "Evidence" }
                    textarea {
                        id: "sup-capture-evidence",
                        class: "sup-search-input",
                        rows: "3",
                        value: "{evidence_now}",
                        disabled: saving,
                        placeholder: "How was this invoice verified?",
                        oninput: move |evt| evidence.set(evt.value()),
                    }
                }
                h3 { class: "sup-h3", "Goods receipts" }
                for (index, receipt) in receipts_now.clone().into_iter().enumerate() {
                    div { class: "sup-line-row", key: "receipt-{index}",
                        input {
                            class: "sup-search-input",
                            r#type: "text",
                            value: "{receipt.0}",
                            disabled: saving,
                            placeholder: "Goods receipt id",
                            aria_label: "Goods receipt",
                            oninput: move |evt| {
                                let mut next = form_receipts.read().clone();
                                next[index].0 = evt.value();
                                form_receipts.set(next);
                            },
                        }
                        input {
                            class: "sup-search-input",
                            r#type: "text",
                            inputmode: "numeric",
                            value: "{receipt.1}",
                            disabled: saving,
                            placeholder: "Receipt version",
                            aria_label: "Goods receipt version",
                            oninput: move |evt| {
                                let mut next = form_receipts.read().clone();
                                next[index].1 = evt.value();
                                form_receipts.set(next);
                            },
                        }
                        if receipts_now.len() > 1 {
                            button {
                                class: "sup-btn sup-btn-ghost",
                                disabled: saving,
                                aria_label: "Remove goods receipt",
                                onclick: move |_| {
                                    let mut next = form_receipts.read().clone();
                                    next.remove(index);
                                    form_receipts.set(next);
                                },
                                "Remove"
                            }
                        }
                    }
                }
                div { class: "sup-actions",
                    button {
                        class: "sup-btn sup-btn-ghost",
                        disabled: saving || receipts_now.len() >= 50,
                        onclick: move |_| {
                            let mut next = form_receipts.read().clone();
                            if next.len() < 50 {
                                next.push((String::new(), String::new()));
                                form_receipts.set(next);
                            }
                        },
                        "Add goods receipt"
                    }
                }
                h3 { class: "sup-h3", "Bill lines" }
                for (index, line) in lines_now.clone().into_iter().enumerate() {
                    div { class: "sup-line-row", key: "line-{index}",
                        input {
                            class: "sup-search-input",
                            r#type: "text",
                            value: "{line.fulfillment_line_id}",
                            disabled: saving,
                            placeholder: "Receipt line id",
                            aria_label: "Receipt line",
                            oninput: move |evt| {
                                let mut next = form_lines.read().clone();
                                next[index].fulfillment_line_id = evt.value();
                                form_lines.set(next);
                            },
                        }
                        input {
                            class: "sup-search-input",
                            r#type: "text",
                            inputmode: "decimal",
                            value: "{line.quantity}",
                            disabled: saving,
                            placeholder: "Quantity",
                            aria_label: "Quantity",
                            oninput: move |evt| {
                                let mut next = form_lines.read().clone();
                                next[index].quantity = evt.value();
                                form_lines.set(next);
                            },
                        }
                        input {
                            class: "sup-search-input",
                            r#type: "text",
                            inputmode: "decimal",
                            value: "{line.price}",
                            disabled: saving,
                            placeholder: "Price",
                            aria_label: "Price",
                            oninput: move |evt| {
                                let mut next = form_lines.read().clone();
                                next[index].price = evt.value();
                                form_lines.set(next);
                            },
                        }
                        input {
                            class: "sup-search-input",
                            r#type: "text",
                            inputmode: "numeric",
                            value: "{line.tax_bps}",
                            disabled: saving,
                            placeholder: "Tax bps",
                            aria_label: "Tax basis points",
                            oninput: move |evt| {
                                let mut next = form_lines.read().clone();
                                next[index].tax_bps = evt.value();
                                form_lines.set(next);
                            },
                        }
                        if lines_now.len() > 1 {
                            button {
                                class: "sup-btn sup-btn-ghost",
                                disabled: saving,
                                aria_label: "Remove bill line",
                                onclick: move |_| {
                                    let mut next = form_lines.read().clone();
                                    next.remove(index);
                                    form_lines.set(next);
                                },
                                "Remove"
                            }
                        }
                    }
                }
                div { class: "sup-actions",
                    button {
                        class: "sup-btn sup-btn-ghost",
                        disabled: saving || lines_now.len() >= 200,
                        onclick: move |_| {
                            let mut next = form_lines.read().clone();
                            if next.len() < 200 {
                                next.push(BillCaptureLineDraft::empty());
                                form_lines.set(next);
                            }
                        },
                        "Add bill line"
                    }
                    button {
                        class: "sup-btn",
                        disabled: saving,
                        onclick: move |_| submit.call(()),
                        if saving { "Capturing…" } else { "Capture bill" }
                    }
                }
                if !problems_now.is_empty() {
                    div { class: "sup-problems", role: "alert",
                        for problem in problems_now.clone() {
                            p { class: "sup-error", "{problem}" }
                        }
                    }
                }
                if saving {
                    p { class: "sup-muted", "Capturing your supplier bill…" }
                }
                if let Some(error) = &capture_error {
                    {fail_block(error, retry_made)}
                }
                if let Some(receipt) = &captured {
                    div { class: "sup-created", role: "status",
                        p { "Supplier bill captured — {receipt.id} (version {receipt.version})." }
                        button {
                            class: "sup-btn sup-btn-ghost",
                            onclick: move |_| dismiss.call(()),
                            "Dismiss"
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
#[allow(non_snake_case)]
pub fn BillPolicyJourney(port: Arc<dyn SupplyPort>) -> Element {
    let scope = scope_key("", &port, "bill-policy");
    rsx! {
        BillPolicyJourneyScopedView { key: "{scope}", port: Port(port) }
    }
}

#[component]
fn BillPolicyJourneyScopedView(port: Port) -> Element {
    bill_policy_journey_body(port.0)
}

fn bill_policy_journey_body(port: Arc<dyn SupplyPort>) -> Element {
    let first = port.clone();
    let view_src = use_resource(move || {
        let p = first.clone();
        async move { p.get_bill_policy().await }
    });
    let mut draft = use_signal(|| None::<(BillPolicyInput, String)>);
    let second = port.clone();
    let made = use_resource(move || {
        let p = second.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((input, key)) => p.save_bill_policy(&input, &key).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut announced = use_signal(|| None::<String>);
    let mut mode_pick = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let got_view = view_src.read();
    let view_now: Option<BillPolicyView> = match view((*got_view).as_ref()) {
        View::Ready(view) => Some(view.clone()),
        _ => None,
    };
    let view_error = match view((*got_view).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let got_made = made.read();
    let held_now = draft.read().clone();
    let saved = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt))
            if matches!(&held_now, Some((_, key)) if !key.is_empty())
                && receipt.id == view_now.as_ref().map(|view| view.company_id.clone()).unwrap_or_default()
                && receipt.version == view_now.as_ref().map(|view| view.version.saturating_add(1)).unwrap_or(-1)
                && matches!(&held_now, Some((input, _)) if receipt.matching_mode == input.matching_mode) =>
        {
            Some(receipt.clone())
        }
        _ => None,
    };
    let save_error = match view((*got_made).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving = draft.read().is_some() && (*got_made).is_none() && saved.is_none();
    let replay_held = bill_policy_replay_held(draft.read().is_some(), save_error.as_ref());
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            let tag = format!("{}:{}:{}", receipt.id, receipt.version, receipt.matching_mode);
            if announced.read().as_deref() != Some(tag.as_str()) {
                announced.set(Some(tag));
                let mut r = view_src;
                r.restart();
            }
        }
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let retry_view = Callback::new(move |_: ()| {
        let mut r = view_src;
        r.restart();
    });
    let view_now_submit = view_now.clone();
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving {
            return;
        }
        let Some(view) = &view_now_submit else {
            problems.set(vec!["Wait for the matching policy to load.".to_owned()]);
            return;
        };
        let picked = mode_pick.read().clone();
        let mode = if picked.trim().is_empty() {
            view.matching_mode.clone()
        } else {
            picked
        };
        let found = bill_policy_problems(view, &mode, &reason.read().clone());
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        let Some(input) = bill_policy_input(view, &mode, &reason.read().clone()) else {
            problems.set(vec!["Choose whether matching is required.".to_owned()]);
            return;
        };
        problems.set(Vec::new());
        if let Some((held_input, _)) = &draft.read().clone() {
            if *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_bill_policy_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((input, key)));
    });
    let problems_now = problems.read().clone();
    let reason_now = reason.read().clone();
    let blocked = view_now
        .as_ref()
        .and_then(|view| view.purchase.as_ref())
        .is_some_and(|purchase| !purchase.new_work);
    let mode_now = match &view_now {
        Some(view) => {
            let picked = mode_pick.read().clone();
            if picked.trim().is_empty() {
                view.matching_mode.clone()
            } else {
                picked
            }
        }
        None => mode_pick.read().clone(),
    };
    rsx! {
        section { class: "sup-card", aria_label: "Supplier invoice matching policy",
            h2 { class: "sup-h2", "Supplier invoice matching policy" }
            if (*got_view).is_none() {
                p { class: "sup-muted", "Loading…" }
            }
            if let Some(error) = &view_error {
                {fail_block(error, retry_view)}
            }
            if let Some(view) = &view_now {
                p { class: "sup-muted",
                    "Current policy: "
                    strong { "{view.matching_mode}" }
                    if let Some(name) = &view.updated_by_name {
                        " · changed by {name}"
                    }
                    " · Version {view.version}"
                }
                p {
                    if view.matching_mode == "required" {
                        "Every purchase receipt must pass independent quantity and price matching before Finance can prepare AP."
                    } else {
                        "Finance may prepare AP directly from a posted receipt. Supplier matching remains available for invoices that need three-way review."
                    }
                }
                if let Some(receipt) = &saved {
                    div { class: "sup-created", role: "status",
                        p { "Matching policy saved — {receipt.matching_mode} (version {receipt.version})." }
                    }
                } else if !view.can_manage {
                    p { class: "sup-muted", "Only a company-level Finance approver can change this policy." }
                } else {
                    div { class: "sup-form-field",
                        label { class: "sup-search-label", r#for: "sup-bill-policy-mode", "Required control" }
                        select {
                            id: "sup-bill-policy-mode",
                            class: "sup-search-input",
                            value: "{mode_now}",
                            disabled: saving || blocked,
                            onchange: move |evt| mode_pick.set(evt.value()),
                            option { value: "required", "Require independent matching" }
                            option { value: "optional", "Allow direct AP preparation" }
                        }
                    }
                    div { class: "sup-form-field",
                        label { class: "sup-search-label", r#for: "sup-bill-policy-reason", "Policy change reason" }
                        textarea {
                            id: "sup-bill-policy-reason",
                            class: "sup-search-input",
                            rows: "3",
                            value: "{reason_now}",
                            disabled: saving,
                            placeholder: "Why is this matching control changing?",
                            oninput: move |evt| reason.set(evt.value()),
                        }
                    }
                    div { class: "sup-actions",
                        button {
                            class: "sup-btn",
                            disabled: saving || blocked,
                            onclick: move |_| submit.call(()),
                            if saving { "Saving…" } else { "Save company policy" }
                        }
                    }
                    if !problems_now.is_empty() {
                        div { class: "sup-problems", role: "alert",
                            for problem in problems_now.clone() {
                                p { class: "sup-error", "{problem}" }
                            }
                        }
                    }
                    if saving {
                        p { class: "sup-muted", "Saving the policy change…" }
                    }
                    if let Some(error) = &save_error {
                        {fail_block(error, retry_made)}
                    }
                }
                if view.can_manage && !view.events.is_empty() {
                    h3 { class: "sup-h3", "Policy change history" }
                    div { class: "sup-rows",
                        for row in bill_policy_rows(&view.events) {
                            div { key: "{row.id}", class: "sup-row",
                                span {
                                    span { class: "sup-row-title", "{row.title}" }
                                    span { class: "sup-row-sub", "{row.sub}" }
                                }
                                span { class: "sup-row-tag", "{row.tag}" }
                            }
                        }
                    }
                }
            }
        }
    }
}

pub fn BillList(port: Arc<dyn SupplyPort>, holding_slug: String) -> Element {
    let scope = scope_key(&holding_slug, &port, "bill-list");
    rsx! {
        BillListView { key: "{scope}", port: Port(port), holding_slug: holding_slug }
    }
}

#[component]
fn BillListView(port: Port, holding_slug: String) -> Element {
    bill_list_body(port.0, holding_slug)
}

fn bill_list_body(port: Arc<dyn SupplyPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_bills().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            let out = match &want {
                Some(id) => p.get_bill_detail(id).await,
                None => Ok(None),
            };
            (want.unwrap_or_default(), out)
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (bill_rows(page), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let got_record = record.read();
    let record_scope = want.clone().unwrap_or_default();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let on_decided = Callback::new(move |_: String| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
    });
    let on_captured = Callback::new(move |id: String| {
        picked.set(Some(id));
        let mut l = list;
        l.restart();
    });
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Supplier bills", &holding_slug)}
            {BillPolicyJourney(port.clone())}
            {BillCaptureJourney(port.clone(), on_captured)}
            section { class: "sup-card", aria_label: "Supplier bills",
                h2 { class: "sup-h2", "Supplier bills" }
                if waiting {
                    p { class: "sup-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "sup-empty",
                        p { class: "sup-empty-title", "No supplier bills yet" }
                        p { class: "sup-muted", "New supplier bills will appear here as soon as they arrive." }
                    }
                }
                div { class: "sup-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "sup-row sup-row-active" } else { "sup-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "sup-row-title", "{row.title}" }
                                span { class: "sup-row-sub", "{row.sub}" }
                            }
                            span { class: "sup-row-tag", "{row.tag}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "sup-card", aria_label: "Supplier bill record",
                    h2 { class: "sup-h2", "Bill {id}" }
                    match scoped_view((*got_record).as_ref(), &record_scope) {
                        View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! {
                            {bill_detail(&detail.bill)}
                            BillDecisionJourneyView { port: Port(port.clone()), detail: detail.clone(), on_decided }
                        },
                        View::Ready(None) => not_found("Bill not found"),
                    }
                }
            }
        }
    }
}

fn promise_order_view(detail: &PromiseDetail) -> Element {
    let order = &detail.order;
    rsx! {
        dl { class: "sup-fields",
            div { class: "sup-field", dt { "Order" } dd { "{order.number}" } }
            div { class: "sup-field", dt { "Supplier" } dd { "{order.supplier_name}" } }
            div { class: "sup-field", dt { "State" } dd { "{order.state}" } }
            div { class: "sup-field", dt { "Currency" } dd { "{order.currency}" } }
            div { class: "sup-field", dt { "Due" } dd { "{order.due_date}" } }
            div { class: "sup-field", dt { "Version" } dd { "{order.version}" } }
        }
    }
}

fn promise_lines_view(lines: &[PromiseLine]) -> Element {
    rsx! {
        for line in lines {
            {
                let label = promise_line_label(line);
                rsx! {
                    dl { class: "sup-fields", key: "{line.id}",
                        div { class: "sup-field", dt { "Product" } dd { "{label}" } }
                        div { class: "sup-field", dt { "Ordered" } dd { "{plain_milli(line.quantity_milli)}" } }
                        div { class: "sup-field", dt { "Fulfilled" } dd { "{plain_milli(line.fulfilled_milli)}" } }
                        div { class: "sup-field", dt { "Outstanding" } dd { "{plain_milli(line.outstanding_milli)}" } }
                        div { class: "sup-field", dt { "Unconfirmed" } dd { "{plain_milli(line.unconfirmed_milli)}" } }
                    }
                }
            }
        }
    }
}

fn promise_open_view(open: &[PromiseOpenLine], due_date: &str) -> Element {
    let visible: Vec<PromiseOpenLine> = open
        .iter()
        .filter(|line| line.remaining_milli > 0)
        .cloned()
        .collect();
    if visible.is_empty() {
        return rsx! {
            p { class: "sup-muted", "No outstanding supplier-confirmed quantities." }
        };
    }
    rsx! {
        for line in visible {
            {
                let late = if promise_open_late(&line, due_date) {
                    " · Later than the purchase order requirement"
                } else {
                    ""
                };
                let qty = plain_milli(line.remaining_milli);
                rsx! {
                    p { class: "sup-field", key: "{line.id}",
                        "{line.description} · {qty} remaining · {line.promised_date}{late}"
                    }
                }
            }
        }
    }
}

fn promise_history_view(history: &PromiseHistory, lines: &[PromiseLine]) -> Element {
    if history.history.is_empty() {
        return rsx! {
            p { class: "sup-muted", "No supplier evidence recorded." }
        };
    }
    rsx! {
        for entry in history.history.clone() {
            div { class: "sup-card", key: "{entry.id}",
                h4 { class: "sup-h4", "{entry.kind} · {entry.confirmation_date} · {entry.supplier_reference}" }
                p { class: "sup-body", "{entry.evidence}" }
                p { class: "sup-muted", "Recorded against PO version {entry.order_version} · {entry.recorded_by}" }
                for line in promise_schedule_for(history, &entry.id) {
                    {
                        let label = lines
                            .iter()
                            .find(|order_line| order_line.id == line.order_line_id)
                            .map(promise_line_label)
                            .unwrap_or_else(|| line.order_line_id.clone());
                        let qty = plain_milli(line.quantity_milli);
                        rsx! {
                            p { class: "sup-field", key: "{line.id}", "{label} · {qty} · {line.promised_date}" }
                        }
                    }
                }
            }
        }
    }
}

fn transfer_detail_view(transfer: &Transfer) -> Element {
    rsx! {
        dl { class: "sup-fields",
            div { class: "sup-field", dt { "Number" } dd { "{transfer.number}" } }
            div { class: "sup-field", dt { "Status" } dd { "{transfer.status}" } }
            div { class: "sup-field", dt { "From" } dd {
                if transfer.source_warehouse_name.trim().is_empty() {
                    "{transfer.source_warehouse_id}"
                } else {
                    "{transfer.source_warehouse_name}"
                }
            } }
            div { class: "sup-field", dt { "To" } dd {
                if transfer.target_warehouse_name.trim().is_empty() {
                    "{transfer.target_warehouse_id}"
                } else {
                    "{transfer.target_warehouse_name}"
                }
            } }
            div { class: "sup-field", dt { "Transfer date" } dd { "{transfer.transfer_date}" } }
            div { class: "sup-field", dt { "Reason" } dd { "{transfer.reason}" } }
            div { class: "sup-field", dt { "Delivery" } dd { "{transfer.delivery_mode}" } }
            div { class: "sup-field", dt { "Value" } dd { "{money(transfer.total_value_minor, &transfer.currency)}" } }
            div { class: "sup-field", dt { "Version" } dd { "{transfer.version}" } }
        }
    }
}

fn count_detail_view(detail: &StockCountDetail) -> Element {
    let count = &detail.count;
    rsx! {
        dl { class: "sup-fields",
            div { class: "sup-field", dt { "Number" } dd { "{count.number}" } }
            div { class: "sup-field", dt { "Status" } dd { "{count.status}" } }
            div { class: "sup-field", dt { "Warehouse" } dd { "{count.warehouse_name}" } }
            div { class: "sup-field", dt { "Count date" } dd { "{count.count_date}" } }
            div { class: "sup-field", dt { "Reason" } dd { "{count.reason}" } }
            div { class: "sup-field", dt { "Net value" } dd { "{money(count.net_value_minor, &detail.currency)}" } }
            div { class: "sup-field", dt { "Version" } dd { "{count.version}" } }
        }
    }
}

fn count_lines_view(lines: Vec<StockCountLine>, currency: &str) -> Element {
    if lines.is_empty() {
        rsx! {
            p { class: "sup-muted", "No counted lines recorded." }
        }
    } else {
        rsx! {
        div { class: "sup-rows",
            for line in lines {
                {
                    let net = line
                        .counted_value_minor
                        .saturating_sub(line.snapshot_value_minor);
                    let sub = format!(
                        "{} on hand · {} counted",
                        qty_text(line.snapshot_quantity_milli, &line.unit),
                        qty_text(line.counted_quantity_milli, &line.unit)
                    );
                    rsx! {
                        div { class: "sup-row", key: "{line.product_id}",
                            span {
                                span { class: "sup-row-title", "{line.description}" }
                                span { class: "sup-row-sub", "{sub}" }
                            }
                            span { class: "sup-row-tag", "{money(net, currency)}" }
                        }
                    }
                }
            }
        }
        }
    }
}

fn count_record_sections(
    port: Arc<dyn SupplyPort>,
    detail: StockCountDetail,
    on_transitioned: Callback<String>,
) -> Element {
    rsx! {
        {count_detail_view(&detail)}
        h3 { class: "sup-h3", "Counted lines" }
        {count_lines_view(detail.lines.clone(), &detail.currency)}
        StockCountReviseJourneyView { port: Port(port.clone()), detail: detail.clone(), on_transitioned: on_transitioned.clone() }
        StockCountTransitionJourneyView { port: Port(port.clone()), detail: detail.clone(), on_transitioned }
    }
}

#[allow(non_snake_case)]
pub fn StockCountTransitionJourney(
    port: Arc<dyn SupplyPort>,
    detail: StockCountDetail,
    on_transitioned: Callback<String>,
) -> Element {
    let scope = scope_key("", &port, "stock-count-transition");
    rsx! {
        StockCountTransitionJourneyScopedView { key: "{scope}", port: Port(port), detail: detail, on_transitioned: on_transitioned }
    }
}

#[component]
fn StockCountTransitionJourneyScopedView(port: Port, detail: StockCountDetail, on_transitioned: Callback<String>) -> Element {
    stock_count_transition_journey_body(port.0, detail, on_transitioned)
}

fn stock_count_transition_journey_body(
    port: Arc<dyn SupplyPort>,
    detail: StockCountDetail,
    on_transitioned: Callback<String>,
) -> Element {
    let mut draft = use_signal(|| None::<(String, StockCountTransitionInput, String)>);
    let second = port.clone();
    let made = use_resource(move || {
        let p = second.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((count_id, input, key)) => p
                    .transition_stock_count(&count_id, &input, &key)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut announced = use_signal(|| None::<String>);
    let mut action = use_signal(|| "submit".to_owned());
    let mut reason = use_signal(String::new);
    let count_id_now = detail.count.id.clone();
    let status_now = detail.count.status.clone();
    let got_made = made.read();
    let held_now = draft.read().clone();
    let held_id = held_now.as_ref().map(|(held_id, _, _)| held_id.clone());
    let held_for_count = held_id.as_deref() == Some(count_id_now.as_str());
    let decided = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt)) => {
            let held_matches = receipt.id == count_id_now
                && detail.count.version.checked_add(1) == Some(receipt.version)
                && matches!(&held_now, Some((held_id, held_input, _)) if *held_id == count_id_now && next_count_status(&held_input.action) == Some(receipt.status.as_str()));
            if held_matches {
                Some(receipt.clone())
            } else {
                None
            }
        }
        _ => None,
    };
    let transition_error = if held_for_count {
        match view((*got_made).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        }
    } else {
        None
    };
    let saving = held_for_count && (*got_made).is_none() && decided.is_none();
    let replay_held =
        decide_replay_held(held_id.as_deref(), &count_id_now, transition_error.as_ref());
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            let tag = format!("{}:{}:{}", receipt.id, receipt.version, receipt.status);
            if announced.read().as_deref() != Some(tag.as_str()) {
                announced.set(Some(tag));
                on_transitioned.call(receipt.id.clone());
            }
        }
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let ready_now = count_ready(&detail);
    let quality_held = detail.quality_hold_id.is_some();
    let options_now = count_actions(&status_now);
    let action_raw = action.read().clone();
    let effective_action = if options_now.iter().any(|(value, _)| value == &action_raw) {
        action_raw.clone()
    } else {
        options_now
            .first()
            .map(|(value, _)| value.clone())
            .unwrap_or_default()
    };
    let detail_now = detail.clone();
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving {
            return;
        }
        if !count_ready(&detail_now) {
            problems.set(vec![
                "This count cannot change state from your current access.".to_owned(),
            ]);
            return;
        }
        let raw_action = action.read().clone();
        let options = count_actions(&detail_now.count.status);
        let chosen = if options.iter().any(|(value, _)| value == &raw_action) {
            raw_action
        } else {
            options
                .first()
                .map(|(value, _)| value.clone())
                .unwrap_or_default()
        };
        let input = count_input(&chosen, detail_now.count.version, &reason.read().clone());
        let found = count_problems(
            &input.action,
            &detail_now.count.status,
            input.expected_version,
            input.reason.as_deref().unwrap_or(""),
        );
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        problems.set(Vec::new());
        let held = draft.read().clone();
        if let Some((held_id, held_input, _)) = &held {
            if *held_id == detail_now.count.id && *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_count_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((detail_now.count.id.clone(), input, key)));
    });
    let reason_now = reason.read().clone();
    let problems_now = problems.read().clone();
    rsx! {
        div {
            h3 { class: "sup-h3", "Count actions" }
            if let Some(receipt) = &decided {
                div { class: "sup-created", role: "status",
                    p { "Count recorded — {receipt.status} (version {receipt.version})." }
                }
            } else if quality_held {
                p { class: "sup-muted", "This count is under a quality hold. Use the quality disposition workflow for controlled stock." }
            } else if !ready_now {
                p { class: "sup-muted", "This count is finished and cannot change state." }
            } else {
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-count-action", "Action" }
                    select {
                        id: "sup-count-action",
                        class: "sup-search-input",
                        value: "{effective_action}",
                        disabled: saving,
                        onchange: move |evt| action.set(evt.value()),
                        for (value, label) in options_now.clone() {
                            option { key: "{value}", value: "{value}", "{label}" }
                        }
                    }
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-count-reason", "Reason" }
                    textarea {
                        id: "sup-count-reason",
                        class: "sup-search-input",
                        rows: "3",
                        value: "{reason_now}",
                        disabled: saving,
                        placeholder: "Why is this action being recorded?",
                        oninput: move |evt| reason.set(evt.value()),
                    }
                }
                div { class: "sup-actions",
                    button {
                        class: "sup-btn",
                        disabled: saving,
                        onclick: move |_| submit.call(()),
                        if saving { "Recording…" } else { "Record action" }
                    }
                }
                if !problems_now.is_empty() {
                    div { class: "sup-problems", role: "alert",
                        for problem in problems_now.clone() {
                            p { class: "sup-error", "{problem}" }
                        }
                    }
                }
                if saving {
                    p { class: "sup-muted", "Recording your action…" }
                }
                if let Some(error) = &transition_error {
                    {fail_block(error, retry_made)}
                }
            }
        }
    }
}

fn count_allocation_rows(
    line_index: usize,
    line: CountSaveLineDraft,
    tracking: &str,
    saving: bool,
    mut form_lines: Signal<Vec<CountSaveLineDraft>>,
) -> Element {
    let serial = tracking == "serial";
    rsx! {
        for (alloc_index, allocation) in line.allocations.clone().into_iter().enumerate() {
            div { class: "sup-line-row", key: "{alloc_index}",
                input {
                    class: "sup-search-input",
                    r#type: "text",
                    value: if serial {
                        allocation.serial_number.clone()
                    } else {
                        allocation.lot_code.clone()
                    },
                    disabled: saving,
                    placeholder: if serial { "Serial number" } else { "Lot code" },
                    aria_label: if serial { "Serial number" } else { "Lot code" },
                    oninput: move |evt| {
                        let mut next = form_lines.read().clone();
                        if serial {
                            next[line_index].allocations[alloc_index].serial_number =
                                evt.value();
                        } else {
                            next[line_index].allocations[alloc_index].lot_code = evt.value();
                        }
                        form_lines.set(next);
                    },
                }
                input {
                    class: "sup-search-input",
                    r#type: "text",
                    inputmode: "decimal",
                    value: "{allocation.counted_quantity}",
                    disabled: saving,
                    placeholder: if serial { "Counted (0 or 1)" } else { "Counted quantity" },
                    aria_label: "Counted quantity",
                    oninput: move |evt| {
                        let mut next = form_lines.read().clone();
                        next[line_index].allocations[alloc_index].counted_quantity =
                            evt.value();
                        form_lines.set(next);
                    },
                }
                input {
                    class: "sup-search-input",
                    r#type: "text",
                    inputmode: "decimal",
                    value: "{allocation.unit_cost}",
                    disabled: saving,
                    placeholder: "Lot unit cost",
                    aria_label: "Lot unit cost",
                    oninput: move |evt| {
                        let mut next = form_lines.read().clone();
                        next[line_index].allocations[alloc_index].unit_cost = evt.value();
                        form_lines.set(next);
                    },
                }
                input {
                    class: "sup-search-input",
                    r#type: "date",
                    value: "{allocation.manufactured_date}",
                    disabled: saving,
                    aria_label: "Manufactured date",
                    oninput: move |evt| {
                        let mut next = form_lines.read().clone();
                        next[line_index].allocations[alloc_index].manufactured_date =
                            evt.value();
                        form_lines.set(next);
                    },
                }
                input {
                    class: "sup-search-input",
                    r#type: "date",
                    value: "{allocation.expiry_date}",
                    disabled: saving,
                    aria_label: "Expiry date",
                    oninput: move |evt| {
                        let mut next = form_lines.read().clone();
                        next[line_index].allocations[alloc_index].expiry_date = evt.value();
                        form_lines.set(next);
                    },
                }
                if line.allocations.len() > 1 {
                    button {
                        class: "sup-btn sup-btn-ghost",
                        disabled: saving,
                        aria_label: "Remove lot or serial line",
                        onclick: move |_| {
                            let mut next = form_lines.read().clone();
                            next[line_index].allocations.remove(alloc_index);
                            form_lines.set(next);
                        },
                        "Remove"
                    }
                }
            }
        }
    }
}

fn count_line_rows(
    lines_now: Vec<CountSaveLineDraft>,
    options: &StockCountOptions,
    warehouse_now: &str,
    saving: bool,
    mut form_lines: Signal<Vec<CountSaveLineDraft>>,
) -> Element {
    let products = count_product_options(options);
    let options_owned = options.clone();
    let warehouse_owned = warehouse_now.to_owned();
    rsx! {
        for (index, line) in lines_now.clone().into_iter().enumerate() {
            {
                let options_for_line = options_owned.clone();
                let tracking = count_tracking(&options_owned, &line.product_id);
                let tracked = tracking == "lot" || tracking == "serial";
                let hint = if tracking == "none" && !line.product_id.trim().is_empty() {
                    match count_stock(&options_owned, &warehouse_owned, &line.product_id) {
                        Some(stock) => {
                            let unit = options_owned
                                .products
                                .iter()
                                .find(|item| item.id == line.product_id)
                                .map(|item| item.unit.clone())
                                .unwrap_or_default();
                            format!("On hand {}", qty_text(stock.quantity_milli, &unit))
                        }
                        None => "No stock value recorded in this warehouse.".to_owned(),
                    }
                } else if tracking == "lot" {
                    "Lot tracked — count every lot in this warehouse.".to_owned()
                } else if tracking == "serial" {
                    "Serial tracked — count every serial in this warehouse.".to_owned()
                } else {
                    String::new()
                };
                rsx! {
                    div { key: "{index}",
                        div { class: "sup-line-row",
                            if products.is_empty() {
                                input {
                                    class: "sup-search-input",
                                    r#type: "text",
                                    value: "{line.product_id}",
                                    disabled: saving,
                                    placeholder: "Product id",
                                    aria_label: "Product",
                                    oninput: move |evt| {
                                        let mut next = form_lines.read().clone();
                                        next[index].product_id = evt.value();
                                        form_lines.set(next);
                                    },
                                }
                            } else {
                                select {
                                    class: "sup-search-input",
                                    value: "{line.product_id}",
                                    disabled: saving,
                                    aria_label: "Product",
                                    onchange: move |evt| {
                                        let mut next = form_lines.read().clone();
                                        next[index].product_id = evt.value();
                                        let next_tracking = count_tracking(
                                            &options_for_line,
                                            &next[index].product_id,
                                        );
                                        next[index].allocations =
                                            if next_tracking == "lot"
                                                || next_tracking == "serial"
                                            {
                                                vec![CountSaveAllocationDraft::empty()]
                                            } else {
                                                Vec::new()
                                            };
                                        form_lines.set(next);
                                    },
                                    option { value: "", "Select product" }
                                    for (id, label) in products.clone() {
                                        option { key: "{id}", value: "{id}", "{label}" }
                                    }
                                }
                            }
                            input {
                                class: "sup-search-input",
                                r#type: "text",
                                inputmode: "decimal",
                                value: "{line.counted_quantity}",
                                disabled: saving,
                                placeholder: "Counted quantity",
                                aria_label: "Counted quantity",
                                oninput: move |evt| {
                                    let mut next = form_lines.read().clone();
                                    next[index].counted_quantity = evt.value();
                                    form_lines.set(next);
                                },
                            }
                            if !tracked {
                                input {
                                    class: "sup-search-input",
                                    r#type: "text",
                                    inputmode: "decimal",
                                    value: "{line.unit_cost}",
                                    disabled: saving,
                                    placeholder: "Unit cost",
                                    aria_label: "Unit cost",
                                    oninput: move |evt| {
                                        let mut next = form_lines.read().clone();
                                        next[index].unit_cost = evt.value();
                                        form_lines.set(next);
                                    },
                                }
                            }
                            if lines_now.len() > 1 {
                                button {
                                    class: "sup-btn sup-btn-ghost",
                                    disabled: saving,
                                    aria_label: "Remove line",
                                    onclick: move |_| {
                                        let mut next = form_lines.read().clone();
                                        next.remove(index);
                                        form_lines.set(next);
                                    },
                                    "Remove"
                                }
                            }
                        }
                        if !hint.is_empty() {
                            p { class: "sup-muted", "{hint}" }
                        }
                        if tracked {
                            {count_allocation_rows(index, line.clone(), &tracking, saving, form_lines)}
                            div { class: "sup-actions",
                                button {
                                    class: "sup-btn sup-btn-ghost",
                                    disabled: saving || line.allocations.len() >= 500,
                                    onclick: move |_| {
                                        let mut next = form_lines.read().clone();
                                        if next[index].allocations.len() < 500 {
                                            next[index]
                                                .allocations
                                                .push(CountSaveAllocationDraft::empty());
                                            form_lines.set(next);
                                        }
                                    },
                                    if tracking == "serial" { "Add serial line" } else { "Add lot line" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn StockCountSaveJourney(port: Arc<dyn SupplyPort>, on_saved: Callback<String>) -> Element {
    let scope = scope_key("", &port, "stock-count-save");
    rsx! {
        StockCountSaveJourneyScopedView { key: "{scope}", port: Port(port), on_saved: on_saved }
    }
}

#[component]
fn StockCountSaveJourneyScopedView(port: Port, on_saved: Callback<String>) -> Element {
    stock_count_save_journey_body(port.0, on_saved)
}

fn stock_count_save_journey_body(port: Arc<dyn SupplyPort>, on_saved: Callback<String>) -> Element {
    let first = port.clone();
    let options_src = use_resource(move || {
        let p = first.clone();
        async move { p.list_stock_count_options().await }
    });
    let mut draft = use_signal(|| None::<(StockCountSaveInput, String)>);
    let second = port.clone();
    let made = use_resource(move || {
        let p = second.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((input, key)) => p.save_stock_count(None, &input, &key).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut announced = use_signal(|| None::<String>);
    let mut open = use_signal(|| false);
    let mut warehouse = use_signal(String::new);
    let mut count_date = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut form_lines = use_signal(|| vec![CountSaveLineDraft::empty()]);
    let got_options = options_src.read();
    let options_now = match view((*got_options).as_ref()) {
        View::Ready(options) => options.clone(),
        _ => StockCountOptions {
            warehouses: Vec::new(),
            products: Vec::new(),
            stock: Vec::new(),
            currency: String::new(),
        },
    };
    let options_ready = matches!(view((*got_options).as_ref()), View::Ready(_));
    let options_error = match view((*got_options).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let warehouses = count_warehouse_options(&options_now);
    let got_made = made.read();
    let held_now = draft.read().clone();
    let created = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt))
            if matches!(&held_now, Some((_, key)) if format!("count-{key}") == receipt.id)
                && receipt.version == 1 =>
        {
            Some(receipt.clone())
        }
        _ => None,
    };
    let create_error = match view((*got_made).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving = draft.read().is_some() && (*got_made).is_none() && created.is_none();
    let replay_held = draft.read().is_some() && create_error.as_ref().is_some_and(retryable);
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            let tag = format!("{}:{}", receipt.id, receipt.version);
            if announced.read().as_deref() != Some(tag.as_str()) {
                announced.set(Some(tag));
                on_saved.call(receipt.id.clone());
            }
        }
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let retry_options = Callback::new(move |_: ()| {
        let mut r = options_src;
        r.restart();
    });
    let options_now_submit = options_now.clone();
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving {
            return;
        }
        if !options_ready {
            problems.set(vec![
                "Wait for the warehouse and product options to load.".to_owned(),
            ]);
            return;
        }
        let lines_now = form_lines.read().clone();
        let input = count_save_input(
            &warehouse.read().clone(),
            &count_date.read().clone(),
            &reason.read().clone(),
            None,
            &lines_now,
        );
        let found = count_save_problems(
            &input.warehouse_id,
            &input.count_date,
            &input.reason,
            input.expected_version,
            false,
            &lines_now,
            &options_now_submit,
        );
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        problems.set(Vec::new());
        let held = draft.read().clone();
        if let Some((held_input, _)) = &held {
            if *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_save_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((input, key)));
    });
    let dismiss = Callback::new(move |_: ()| {
        draft.set(None);
        announced.set(None);
    });
    let warehouse_now = warehouse.read().clone();
    let date_now = count_date.read().clone();
    let reason_now = reason.read().clone();
    let lines_now = form_lines.read().clone();
    let problems_now = problems.read().clone();
    let is_open = open.read().clone();
    rsx! {
        section { class: "sup-card", aria_label: "New stock count",
            div { class: "sup-form-head",
                h2 { class: "sup-h2", "New stock count" }
                button {
                    class: "sup-btn sup-btn-ghost",
                    aria_expanded: if is_open { "true" } else { "false" },
                    onclick: move |_| {
                        let now = open.read().clone();
                        open.set(!now);
                    },
                    if is_open { "Close form" } else { "New count" }
                }
            }
            if is_open {
                if let Some(error) = &options_error {
                    {fail_block(error, retry_options)}
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-count-save-warehouse", "Warehouse" }
                    if warehouses.is_empty() {
                        input {
                            id: "sup-count-save-warehouse",
                            class: "sup-search-input",
                            r#type: "text",
                            value: "{warehouse_now}",
                            disabled: saving,
                            placeholder: "Warehouse id",
                            oninput: move |evt| warehouse.set(evt.value()),
                        }
                    } else {
                        select {
                            id: "sup-count-save-warehouse",
                            class: "sup-search-input",
                            value: "{warehouse_now}",
                            disabled: saving,
                            onchange: move |evt| warehouse.set(evt.value()),
                            option { value: "", "Select warehouse" }
                            for (id, name) in warehouses.clone() {
                                option { key: "{id}", value: "{id}", "{name}" }
                            }
                        }
                    }
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-count-save-date", "Count date" }
                    input {
                        id: "sup-count-save-date",
                        class: "sup-search-input",
                        r#type: "date",
                        value: "{date_now}",
                        disabled: saving,
                        oninput: move |evt| count_date.set(evt.value()),
                    }
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-count-save-reason", "Reason" }
                    textarea {
                        id: "sup-count-save-reason",
                        class: "sup-search-input",
                        rows: "3",
                        value: "{reason_now}",
                        disabled: saving,
                        placeholder: "Why is this count being prepared?",
                        oninput: move |evt| reason.set(evt.value()),
                    }
                }
                h3 { class: "sup-h3", "Products" }
                {count_line_rows(lines_now.clone(), &options_now, &warehouse_now, saving, form_lines)}
                div { class: "sup-actions",
                    button {
                        class: "sup-btn sup-btn-ghost",
                        disabled: saving || lines_now.len() >= 50,
                        onclick: move |_| {
                            let mut next = form_lines.read().clone();
                            if next.len() < 50 {
                                next.push(CountSaveLineDraft::empty());
                                form_lines.set(next);
                            }
                        },
                        "Add product line"
                    }
                    button {
                        class: "sup-btn",
                        disabled: saving,
                        onclick: move |_| submit.call(()),
                        if saving { "Creating…" } else { "Create count" }
                    }
                }
                if !problems_now.is_empty() {
                    div { class: "sup-problems", role: "alert",
                        for problem in problems_now.clone() {
                            p { class: "sup-error", "{problem}" }
                        }
                    }
                }
                if saving {
                    p { class: "sup-muted", "Creating your stock count…" }
                }
                if let Some(error) = &create_error {
                    {fail_block(error, retry_made)}
                }
                if let Some(receipt) = &created {
                    div { class: "sup-created", role: "status",
                        p { "Stock count created — {receipt.id} (version {receipt.version}). It is selected in the list below." }
                        button {
                            class: "sup-btn sup-btn-ghost",
                            onclick: move |_| dismiss.call(()),
                            "Dismiss"
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn StockCountReviseJourney(
    port: Arc<dyn SupplyPort>,
    detail: StockCountDetail,
    on_saved: Callback<String>,
) -> Element {
    let scope = scope_key("", &port, "stock-count-revise");
    rsx! {
        StockCountReviseJourneyScopedView { key: "{scope}", port: Port(port), detail: detail, on_saved: on_saved }
    }
}

#[component]
fn StockCountReviseJourneyScopedView(port: Port, detail: StockCountDetail, on_saved: Callback<String>) -> Element {
    stock_count_revise_journey_body(port.0, detail, on_saved)
}

fn stock_count_revise_journey_body(
    port: Arc<dyn SupplyPort>,
    detail: StockCountDetail,
    on_saved: Callback<String>,
) -> Element {
    let quality_held = detail.quality_hold_id.is_some();
    let ready_now = count_save_ready(&detail);
    let count_id = detail.count.id.clone();
    let first = port.clone();
    let seed_want = count_id.clone();
    let seed_src = use_resource(move || {
        let p = first.clone();
        let want = seed_want.clone();
        async move { p.get_stock_count_save_seed(&want).await }
    });
    let second = port.clone();
    let options_src = use_resource(move || {
        let p = second.clone();
        async move { p.list_stock_count_options().await }
    });
    let mut draft = use_signal(|| None::<(StockCountSaveInput, String)>);
    let third = port.clone();
    let held_id = count_id.clone();
    let made = use_resource(move || {
        let p = third.clone();
        let want = held_id.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((input, key)) => p
                    .save_stock_count(Some(&want), &input, &key)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut announced = use_signal(|| None::<String>);
    let mut seeded_for = use_signal(|| None::<(String, i64)>);
    let mut warehouse = use_signal(String::new);
    let mut count_date = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut form_lines = use_signal(Vec::<CountSaveLineDraft>::new);
    let version_now = detail.count.version;
    let date_seed = detail.count.count_date.clone();
    let reason_seed = detail.count.reason.clone();
    let effect_id = count_id.clone();
    use_effect(move || {
        let got = seed_src.read();
        if let View::Ready(Some(seed)) = view((*got).as_ref()) {
            let tag = (effect_id.clone(), version_now);
            if seeded_for.read().as_ref() != Some(&tag) {
                seeded_for.set(Some(tag));
                warehouse.set(seed.warehouse_id.clone());
                count_date.set(date_seed.clone());
                reason.set(reason_seed.clone());
                form_lines.set(count_seed_drafts(seed));
            }
        }
    });
    let got_seed = seed_src.read();
    let seed_missing = matches!(view((*got_seed).as_ref()), View::Ready(None));
    let seed_error = match view((*got_seed).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let got_options = options_src.read();
    let options_now = match view((*got_options).as_ref()) {
        View::Ready(options) => options.clone(),
        _ => StockCountOptions {
            warehouses: Vec::new(),
            products: Vec::new(),
            stock: Vec::new(),
            currency: String::new(),
        },
    };
    let options_ready = matches!(view((*got_options).as_ref()), View::Ready(_));
    let options_error = match view((*got_options).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let warehouses = count_warehouse_options(&options_now);
    let got_made = made.read();
    let held_now = draft.read().clone();
    let decided = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt))
            if receipt.id == count_id
                && receipt.version == version_now.saturating_add(1)
                && matches!(&held_now, Some((held_input, _)) if held_input.expected_version == Some(version_now)) =>
        {
            Some(receipt.clone())
        }
        _ => None,
    };
    let save_error = match view((*got_made).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving = draft.read().is_some() && (*got_made).is_none() && decided.is_none();
    let replay_held = draft.read().is_some() && save_error.as_ref().is_some_and(retryable);
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            let tag = format!("{}:{}", receipt.id, receipt.version);
            if announced.read().as_deref() != Some(tag.as_str()) {
                announced.set(Some(tag));
                on_saved.call(receipt.id.clone());
            }
        }
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let retry_seed = Callback::new(move |_: ()| {
        let mut r = seed_src;
        r.restart();
    });
    let retry_options = Callback::new(move |_: ()| {
        let mut r = options_src;
        r.restart();
    });
    let detail_now = detail.clone();
    let options_submit = options_now.clone();
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving {
            return;
        }
        if !count_save_ready(&detail_now) {
            problems.set(vec![
                "This count cannot be revised from its current status.".to_owned(),
            ]);
            return;
        }
        if !options_ready {
            problems.set(vec![
                "Wait for the warehouse and product options to load.".to_owned(),
            ]);
            return;
        }
        let lines_now = form_lines.read().clone();
        let input = count_save_input(
            &warehouse.read().clone(),
            &count_date.read().clone(),
            &reason.read().clone(),
            Some(detail_now.count.version),
            &lines_now,
        );
        let found = count_save_problems(
            &input.warehouse_id,
            &input.count_date,
            &input.reason,
            input.expected_version,
            true,
            &lines_now,
            &options_submit,
        );
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        problems.set(Vec::new());
        let held = draft.read().clone();
        if let Some((held_input, _)) = &held {
            if *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_save_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((input, key)));
    });
    let warehouse_now = warehouse.read().clone();
    let date_now = count_date.read().clone();
    let reason_now = reason.read().clone();
    let lines_now = form_lines.read().clone();
    let problems_now = problems.read().clone();
    let blocked_error = seed_error.clone().or_else(|| options_error.clone());
    let retry_blocked = if seed_error.is_some() {
        retry_seed
    } else {
        retry_options
    };
    rsx! {
        div {
            if let Some(receipt) = &decided {
                div { class: "sup-created", role: "status",
                    p { "Count saved — {receipt.status} (version {receipt.version})." }
                }
            } else if quality_held {
                h3 { class: "sup-h3", "Revise count" }
                p { class: "sup-muted", "This count is under a quality hold. Use the quality disposition workflow for controlled stock." }
            } else if !ready_now {
                h3 { class: "sup-h3", "Revise count" }
                p { class: "sup-muted", "Only draft or rejected counts can be revised." }
            } else if seed_missing {
                {not_found("Stock count not found")}
            } else if blocked_error.is_some() {
                {fail_block(blocked_error.as_ref().unwrap(), retry_blocked)}
            } else {
                h3 { class: "sup-h3", "Revise count" }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-count-revise-warehouse", "Warehouse" }
                    if warehouses.is_empty() {
                        input {
                            id: "sup-count-revise-warehouse",
                            class: "sup-search-input",
                            r#type: "text",
                            value: "{warehouse_now}",
                            disabled: true,
                        }
                    } else {
                        select {
                            id: "sup-count-revise-warehouse",
                            class: "sup-search-input",
                            value: "{warehouse_now}",
                            disabled: true,
                            option { value: "", "Select warehouse" }
                            for (id, name) in warehouses.clone() {
                                option { key: "{id}", value: "{id}", "{name}" }
                            }
                        }
                    }
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-count-revise-date", "Count date" }
                    input {
                        id: "sup-count-revise-date",
                        class: "sup-search-input",
                        r#type: "date",
                        value: "{date_now}",
                        disabled: saving,
                        oninput: move |evt| count_date.set(evt.value()),
                    }
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-count-revise-reason", "Reason" }
                    textarea {
                        id: "sup-count-revise-reason",
                        class: "sup-search-input",
                        rows: "3",
                        value: "{reason_now}",
                        disabled: saving,
                        oninput: move |evt| reason.set(evt.value()),
                    }
                }
                h3 { class: "sup-h3", "Products" }
                {count_line_rows(lines_now.clone(), &options_now, &warehouse_now, saving, form_lines)}
                div { class: "sup-actions",
                    button {
                        class: "sup-btn sup-btn-ghost",
                        disabled: saving || lines_now.len() >= 50,
                        onclick: move |_| {
                            let mut next = form_lines.read().clone();
                            if next.len() < 50 {
                                next.push(CountSaveLineDraft::empty());
                                form_lines.set(next);
                            }
                        },
                        "Add product line"
                    }
                    button {
                        class: "sup-btn",
                        disabled: saving,
                        onclick: move |_| submit.call(()),
                        if saving { "Saving…" } else { "Save revision" }
                    }
                }
                if !problems_now.is_empty() {
                    div { class: "sup-problems", role: "alert",
                        for problem in problems_now.clone() {
                            p { class: "sup-error", "{problem}" }
                        }
                    }
                }
                if saving {
                    p { class: "sup-muted", "Saving your revision…" }
                }
                if let Some(error) = &save_error {
                    {fail_block(error, retry_made)}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn TransferTransitionJourney(
    port: Arc<dyn SupplyPort>,
    transfer: Transfer,
    on_transitioned: Callback<String>,
) -> Element {
    let scope = scope_key("", &port, &format!("transfer-transition\u{1f}{}", transfer.id));
    rsx! {
        TransferTransitionJourneyScopedView { key: "{scope}", port: Port(port), transfer: transfer, on_transitioned: on_transitioned }
    }
}

#[component]
fn TransferTransitionJourneyScopedView(port: Port, transfer: Transfer, on_transitioned: Callback<String>) -> Element {
    transfer_transition_journey_body(port.0, transfer, on_transitioned)
}

fn transfer_transition_journey_body(
    port: Arc<dyn SupplyPort>,
    transfer: Transfer,
    on_transitioned: Callback<String>,
) -> Element {
    let mut draft = use_signal(|| None::<(String, TransferTransitionInput, String)>);
    let second = port.clone();
    let made = use_resource(move || {
        let p = second.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((transfer_id, input, key)) => p
                    .transition_transfer(&transfer_id, &input, &key)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut announced = use_signal(|| None::<String>);
    let mut action = use_signal(|| "submit".to_owned());
    let mut reason = use_signal(String::new);
    let transfer_id_now = transfer.id.clone();
    let status_now = transfer.status.clone();
    let got_made = made.read();
    let held_now = draft.read().clone();
    let held_id = held_now.as_ref().map(|(held_id, _, _)| held_id.clone());
    let held_for_transfer = held_id.as_deref() == Some(transfer_id_now.as_str());
    let decided = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt)) => {
            let held_matches = receipt.id == transfer_id_now
                && transfer.version.checked_add(1) == Some(receipt.version)
                && matches!(&held_now, Some((held_id, held_input, _)) if *held_id == transfer_id_now && next_transfer_status(&held_input.action) == Some(receipt.status.as_str()));
            if held_matches {
                Some(receipt.clone())
            } else {
                None
            }
        }
        _ => None,
    };
    let transition_error = if held_for_transfer {
        match view((*got_made).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        }
    } else {
        None
    };
    let saving = held_for_transfer && (*got_made).is_none() && decided.is_none();
    let replay_held =
        decide_replay_held(held_id.as_deref(), &transfer_id_now, transition_error.as_ref());
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            let tag = format!("{}:{}:{}", receipt.id, receipt.version, receipt.status);
            if announced.read().as_deref() != Some(tag.as_str()) {
                announced.set(Some(tag));
                on_transitioned.call(receipt.id.clone());
            }
        }
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let ready_now = transfer_ready(&transfer);
    let options_now = transfer_actions(&status_now);
    let action_raw = action.read().clone();
    let effective_action = if options_now.iter().any(|(value, _)| value == &action_raw) {
        action_raw.clone()
    } else {
        options_now
            .first()
            .map(|(value, _)| value.clone())
            .unwrap_or_default()
    };
    let transfer_now = transfer.clone();
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving {
            return;
        }
        if !transfer_ready(&transfer_now) {
            problems.set(vec![
                "This transfer cannot change state from your current access.".to_owned(),
            ]);
            return;
        }
        let raw_action = action.read().clone();
        let options = transfer_actions(&transfer_now.status);
        let chosen = if options.iter().any(|(value, _)| value == &raw_action) {
            raw_action
        } else {
            options
                .first()
                .map(|(value, _)| value.clone())
                .unwrap_or_default()
        };
        let input = transfer_input(&chosen, transfer_now.version, &reason.read().clone());
        let found = transfer_problems(
            &input.action,
            &transfer_now.status,
            input.expected_version,
            input.reason.as_deref().unwrap_or(""),
        );
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        problems.set(Vec::new());
        let held = draft.read().clone();
        if let Some((held_id, held_input, _)) = &held {
            if *held_id == transfer_now.id && *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_transfer_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((transfer_now.id.clone(), input, key)));
    });
    let reason_now = reason.read().clone();
    let problems_now = problems.read().clone();
    rsx! {
        div {
            h3 { class: "sup-h3", "Transfer actions" }
            if let Some(receipt) = &decided {
                div { class: "sup-created", role: "status",
                    p { "Transfer recorded — {receipt.status} (version {receipt.version})." }
                }
            } else if !ready_now {
                p { class: "sup-muted", "This transfer is finished and cannot change state." }
            } else {
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-transfer-action", "Action" }
                    select {
                        id: "sup-transfer-action",
                        class: "sup-search-input",
                        value: "{effective_action}",
                        disabled: saving,
                        onchange: move |evt| action.set(evt.value()),
                        for (value, label) in options_now.clone() {
                            option { key: "{value}", value: "{value}", "{label}" }
                        }
                    }
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-transfer-reason", "Reason" }
                    textarea {
                        id: "sup-transfer-reason",
                        class: "sup-search-input",
                        rows: "3",
                        value: "{reason_now}",
                        disabled: saving,
                        placeholder: "Why is this action being recorded?",
                        oninput: move |evt| reason.set(evt.value()),
                    }
                }
                div { class: "sup-actions",
                    button {
                        class: "sup-btn",
                        disabled: saving,
                        onclick: move |_| submit.call(()),
                        if saving { "Recording…" } else { "Record action" }
                    }
                }
                if !problems_now.is_empty() {
                    div { class: "sup-problems", role: "alert",
                        for problem in problems_now.clone() {
                            p { class: "sup-error", "{problem}" }
                        }
                    }
                }
                if saving {
                    p { class: "sup-muted", "Recording your action…" }
                }
                if let Some(error) = &transition_error {
                    {fail_block(error, retry_made)}
                }
            }
        }
    }
}

fn transit_detail_view(transit: &Transit) -> Element {
    rsx! {
        dl { class: "sup-fields",
            div { class: "sup-field", dt { "Transport" } dd { "{transit.number}" } }
            div { class: "sup-field", dt { "Status" } dd { "{transit.status}" } }
            div { class: "sup-field", dt { "Route" } dd { "{transit.source_name} → {transit.target_name}" } }
            div { class: "sup-field", dt { "Expected arrival" } dd { "{transit.due_date}" } }
            div { class: "sup-field", dt { "Tracking" } dd {
                if transit.tracking_reference.as_deref().is_some_and(|value| !value.trim().is_empty()) {
                    "{transit.tracking_reference.clone().unwrap_or_default()}"
                } else {
                    "Awaiting dispatch reference"
                }
            } }
            div { class: "sup-field", dt { "Pending discrepancies" } dd { "{transit.pending_losses}" } }
            div { class: "sup-field", dt { "Version" } dd { "{transit.version}" } }
        }
    }
}

fn transit_lines_view(detail: &TransitDetail) -> Element {
    if detail.lines.is_empty() {
        rsx! {
            p { class: "sup-muted", "No transport lines recorded." }
        }
    } else {
        rsx! {
        div { class: "sup-rows",
            for line in detail.lines.clone() {
                {
                    let label = join_bits(&[&line.sku, &line.name]);
                    let label = if label.is_empty() { line.product_id.clone() } else { label };
                    let remaining = if detail.transit.status == "awaiting_dispatch" {
                        "Not dispatched".to_owned()
                    } else if detail.transit.status == "cancelled" {
                        "Cancelled".to_owned()
                    } else {
                        money(
                            line.value_minor.saturating_sub(line.settled_value_minor),
                            &detail.transit.currency,
                        )
                    };
                    let sub = format!(
                        "{} approved · {} received · {} disputed",
                        plain_milli(line.quantity_milli),
                        plain_milli(line.received_milli),
                        plain_milli(line.pending_loss_milli)
                    );
                    rsx! {
                        div { class: "sup-row", key: "{line.id}",
                            span {
                                span { class: "sup-row-title", "{label}" }
                                span { class: "sup-row-sub", "{sub}" }
                            }
                            span { class: "sup-row-tag", "{remaining}" }
                        }
                    }
                }
            }
        }
        }
    }
}

fn transit_lots_view(detail: &TransitDetail) -> Element {
    if detail.lots.is_empty() {
        rsx! {
            p { class: "sup-muted", "No lot or serial allocations on this transport." }
        }
    } else {
        rsx! {
        div { class: "sup-rows",
            for lot in detail.lots.clone() {
                {
                    let sub = format!(
                        "{} received · {} disputed",
                        plain_milli(lot.received_milli),
                        plain_milli(lot.pending_loss_milli)
                    );
                    rsx! {
                        div { class: "sup-row", key: "{lot.id}",
                            span {
                                span { class: "sup-row-title", "{transit_lot_label(&lot)}" }
                                span { class: "sup-row-sub", "{sub}" }
                            }
                        }
                    }
                }
            }
        }
        }
    }
}

fn transit_events_view(detail: &TransitDetail) -> Element {
    if detail.events.is_empty() {
        rsx! {
            p { class: "sup-muted", "No transport events recorded." }
        }
    } else {
        rsx! {
        div { class: "sup-rows",
            for event in detail.events.clone() {
                {
                    let sub = format!(
                        "{} · {} · by {}",
                        event.movement_date, event.kind, event.actor_id
                    );
                    rsx! {
                        div { class: "sup-row", key: "{event.id}",
                            span {
                                span { class: "sup-row-title", "{plain_milli(event.quantity_milli)}" }
                                span { class: "sup-row-sub", "{sub}" }
                            }
                            span { class: "sup-row-tag", "{event.resolution.clone().unwrap_or_default()}" }
                        }
                    }
                }
            }
        }
        }
    }
}

#[allow(non_snake_case)]
pub fn TransitDispatchJourney(
    port: Arc<dyn SupplyPort>,
    detail: TransitDetail,
    on_acted: Callback<String>,
) -> Element {
    let scope = scope_key("", &port, &format!("transit-dispatch\u{1f}{}", detail.transit.id));
    rsx! {
        TransitDispatchJourneyScopedView { key: "{scope}", port: Port(port), detail: detail, on_acted: on_acted }
    }
}

#[component]
fn TransitDispatchJourneyScopedView(port: Port, detail: TransitDetail, on_acted: Callback<String>) -> Element {
    transit_dispatch_journey_body(port.0, detail, on_acted)
}

fn transit_dispatch_journey_body(
    port: Arc<dyn SupplyPort>,
    detail: TransitDetail,
    on_acted: Callback<String>,
) -> Element {
    let mut draft = use_signal(|| None::<(String, TransitActInput, String)>);
    let second = port.clone();
    let made = use_resource(move || {
        let p = second.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((transit_id, input, key)) => {
                    p.act_transit(&transit_id, &input, &key).await.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut announced = use_signal(|| None::<String>);
    let mut date = use_signal(String::new);
    let mut tracking = use_signal(String::new);
    let mut evidence = use_signal(String::new);
    let transit_now = detail.transit.clone();
    let detail_now = detail.clone();
    let got_made = made.read();
    let held_now = draft.read().clone();
    let held_id = held_now.as_ref().map(|(held_id, _, _)| held_id.clone());
    let held_here = held_id.as_deref() == Some(transit_now.id.as_str());
    let decided = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt)) => {
            let held_matches = receipt.id == transit_now.id
                && transit_now.version.checked_add(1) == Some(receipt.version)
                && receipt.status.as_deref() == Some("in_transit")
                && matches!(&held_now, Some((held_id, TransitActInput::Dispatch(_), _)) if *held_id == transit_now.id);
            if held_matches {
                Some(receipt.clone())
            } else {
                None
            }
        }
        _ => None,
    };
    let act_error = if held_here {
        match view((*got_made).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        }
    } else {
        None
    };
    let saving = held_here && (*got_made).is_none() && decided.is_none();
    let replay_held = decide_replay_held(held_id.as_deref(), &transit_now.id, act_error.as_ref());
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            let tag = format!("{}:{}:{}", receipt.id, receipt.version, receipt.status.clone().unwrap_or_default());
            if announced.read().as_deref() != Some(tag.as_str()) {
                announced.set(Some(tag));
                on_acted.call(receipt.id.clone());
            }
        }
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving {
            return;
        }
        let input = TransitActInput::Dispatch(transit_dispatch_input(
            transit_now.version,
            &date.read().clone(),
            &tracking.read().clone(),
            &evidence.read().clone(),
        ));
        let found = match &input {
            TransitActInput::Dispatch(value) => transit_dispatch_problems(&detail_now, value),
            _ => Vec::new(),
        };
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        problems.set(Vec::new());
        let held = draft.read().clone();
        if let Some((held_id, held_input, _)) = &held {
            if *held_id == transit_now.id && *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_transit_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((transit_now.id.clone(), input, key)));
    });
    let date_now = date.read().clone();
    let tracking_now = tracking.read().clone();
    let evidence_now = evidence.read().clone();
    let problems_now = problems.read().clone();
    if !transit_dispatch_ready(&detail) {
        return rsx! {};
    }
    rsx! {
        div {
            h3 { class: "sup-h3", "Record source dispatch" }
            if let Some(receipt) = &decided {
                div { class: "sup-created", role: "status",
                    p { "Dispatch recorded — in transit (version {receipt.version})." }
                }
            } else {
                p { class: "sup-muted", "Confirm the goods have left the source warehouse. An independent operator at the receiving warehouse records the physical outcome." }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-transit-dispatch-date", "Dispatch date" }
                    input {
                        id: "sup-transit-dispatch-date",
                        class: "sup-search-input",
                        r#type: "date",
                        value: "{date_now}",
                        disabled: saving,
                        oninput: move |evt| date.set(evt.value()),
                    }
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-transit-tracking", "Tracking / dispatch reference" }
                    input {
                        id: "sup-transit-tracking",
                        class: "sup-search-input",
                        r#type: "text",
                        value: "{tracking_now}",
                        disabled: saving,
                        oninput: move |evt| tracking.set(evt.value()),
                    }
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-transit-dispatch-evidence", "Physical evidence" }
                    textarea {
                        id: "sup-transit-dispatch-evidence",
                        class: "sup-search-input",
                        rows: "3",
                        value: "{evidence_now}",
                        disabled: saving,
                        oninput: move |evt| evidence.set(evt.value()),
                    }
                }
                div { class: "sup-actions",
                    button {
                        class: "sup-btn",
                        disabled: saving,
                        onclick: move |_| submit.call(()),
                        if saving { "Recording…" } else { "Confirm physical dispatch" }
                    }
                }
                if !problems_now.is_empty() {
                    div { class: "sup-problems", role: "alert",
                        for problem in problems_now.clone() {
                            p { class: "sup-error", "{problem}" }
                        }
                    }
                }
                if let Some(error) = &act_error {
                    {fail_block(error, retry_made)}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn TransitCancelJourney(
    port: Arc<dyn SupplyPort>,
    detail: TransitDetail,
    on_acted: Callback<String>,
) -> Element {
    let scope = scope_key("", &port, &format!("transit-cancel\u{1f}{}", detail.transit.id));
    rsx! {
        TransitCancelJourneyScopedView { key: "{scope}", port: Port(port), detail: detail, on_acted: on_acted }
    }
}

#[component]
fn TransitCancelJourneyScopedView(port: Port, detail: TransitDetail, on_acted: Callback<String>) -> Element {
    transit_cancel_journey_body(port.0, detail, on_acted)
}

fn transit_cancel_journey_body(
    port: Arc<dyn SupplyPort>,
    detail: TransitDetail,
    on_acted: Callback<String>,
) -> Element {
    let mut draft = use_signal(|| None::<(String, TransitActInput, String)>);
    let second = port.clone();
    let made = use_resource(move || {
        let p = second.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((transit_id, input, key)) => {
                    p.act_transit(&transit_id, &input, &key).await.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut announced = use_signal(|| None::<String>);
    let mut reason = use_signal(String::new);
    let transit_now = detail.transit.clone();
    let detail_now = detail.clone();
    let got_made = made.read();
    let held_now = draft.read().clone();
    let held_id = held_now.as_ref().map(|(held_id, _, _)| held_id.clone());
    let held_here = held_id.as_deref() == Some(transit_now.id.as_str());
    let decided = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt)) => {
            let held_matches = receipt.id == transit_now.id
                && transit_now.version.checked_add(1) == Some(receipt.version)
                && receipt.status.as_deref() == Some("cancelled")
                && matches!(&held_now, Some((held_id, TransitActInput::Cancel(_), _)) if *held_id == transit_now.id);
            if held_matches {
                Some(receipt.clone())
            } else {
                None
            }
        }
        _ => None,
    };
    let act_error = if held_here {
        match view((*got_made).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        }
    } else {
        None
    };
    let saving = held_here && (*got_made).is_none() && decided.is_none();
    let replay_held = decide_replay_held(held_id.as_deref(), &transit_now.id, act_error.as_ref());
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            let tag = format!("{}:{}:{}", receipt.id, receipt.version, receipt.status.clone().unwrap_or_default());
            if announced.read().as_deref() != Some(tag.as_str()) {
                announced.set(Some(tag));
                on_acted.call(receipt.id.clone());
            }
        }
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving {
            return;
        }
        let input = TransitActInput::Cancel(transit_cancel_input(
            transit_now.version,
            &reason.read().clone(),
        ));
        let found = match &input {
            TransitActInput::Cancel(value) => transit_cancel_problems(&detail_now, value),
            _ => Vec::new(),
        };
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        problems.set(Vec::new());
        let held = draft.read().clone();
        if let Some((held_id, held_input, _)) = &held {
            if *held_id == transit_now.id && *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_transit_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((transit_now.id.clone(), input, key)));
    });
    let reason_now = reason.read().clone();
    let problems_now = problems.read().clone();
    if !transit_dispatch_ready(&detail) {
        return rsx! {};
    }
    rsx! {
        div {
            h3 { class: "sup-h3", "Cancel unshipped transport" }
            if let Some(receipt) = &decided {
                div { class: "sup-created", role: "status",
                    p { "Transport cancelled (version {receipt.version})." }
                }
            } else {
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-transit-cancel-reason", "Cancellation reason" }
                    textarea {
                        id: "sup-transit-cancel-reason",
                        class: "sup-search-input",
                        rows: "3",
                        value: "{reason_now}",
                        disabled: saving,
                        oninput: move |evt| reason.set(evt.value()),
                    }
                }
                div { class: "sup-actions",
                    button {
                        class: "sup-btn sup-btn-ghost",
                        disabled: saving,
                        onclick: move |_| submit.call(()),
                        if saving { "Recording…" } else { "Cancel before dispatch" }
                    }
                }
                if !problems_now.is_empty() {
                    div { class: "sup-problems", role: "alert",
                        for problem in problems_now.clone() {
                            p { class: "sup-error", "{problem}" }
                        }
                    }
                }
                if let Some(error) = &act_error {
                    {fail_block(error, retry_made)}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn TransitReceiveJourney(
    port: Arc<dyn SupplyPort>,
    detail: TransitDetail,
    on_acted: Callback<String>,
) -> Element {
    let scope = scope_key("", &port, &format!("transit-receive\u{1f}{}", detail.transit.id));
    rsx! {
        TransitReceiveJourneyScopedView { key: "{scope}", port: Port(port), detail: detail, on_acted: on_acted }
    }
}

#[component]
fn TransitReceiveJourneyScopedView(port: Port, detail: TransitDetail, on_acted: Callback<String>) -> Element {
    transit_receive_journey_body(port.0, detail, on_acted)
}

fn transit_receive_journey_body(
    port: Arc<dyn SupplyPort>,
    detail: TransitDetail,
    on_acted: Callback<String>,
) -> Element {
    let receivable = transit_receivable_lines(&detail);
    let first_line = receivable.first().map(|line| line.id.clone()).unwrap_or_default();
    let mut draft = use_signal(|| None::<(String, TransitActInput, String)>);
    let second = port.clone();
    let made = use_resource(move || {
        let p = second.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((transit_id, input, key)) => {
                    p.act_transit(&transit_id, &input, &key).await.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut announced = use_signal(|| None::<String>);
    let mut line_id = use_signal(|| first_line.clone());
    let mut kind = use_signal(|| "receive".to_owned());
    let mut quantity = use_signal(String::new);
    let mut lot_quantities = use_signal(Vec::<(String, String)>::new);
    let mut date = use_signal(String::new);
    let mut evidence = use_signal(String::new);
    let transit_now = detail.transit.clone();
    let detail_now = detail.clone();
    let got_made = made.read();
    let held_now = draft.read().clone();
    let held_id = held_now.as_ref().map(|(held_id, _, _)| held_id.clone());
    let held_here = held_id.as_deref() == Some(transit_now.id.as_str());
    let decided = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt)) => {
            let held_matches = receipt.id == transit_now.id
                && transit_now.version.checked_add(1) == Some(receipt.version)
                && matches!(&held_now, Some((held_id, TransitActInput::Receive(_), _)) if *held_id == transit_now.id)
                || receipt.id == transit_now.id
                    && transit_now.version.checked_add(1) == Some(receipt.version)
                    && receipt.proposal_id.is_some()
                    && matches!(&held_now, Some((held_id, TransitActInput::Loss(_), _)) if *held_id == transit_now.id);
            if held_matches {
                Some(receipt.clone())
            } else {
                None
            }
        }
        _ => None,
    };
    let act_error = if held_here {
        match view((*got_made).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        }
    } else {
        None
    };
    let saving = held_here && (*got_made).is_none() && decided.is_none();
    let replay_held = decide_replay_held(held_id.as_deref(), &transit_now.id, act_error.as_ref());
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            let tag = format!(
                "{}:{}:{}",
                receipt.id,
                receipt.version,
                receipt.proposal_id.clone().unwrap_or_default()
            );
            if announced.read().as_deref() != Some(tag.as_str()) {
                announced.set(Some(tag));
                on_acted.call(receipt.id.clone());
            }
        }
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let receivable_now = transit_receivable_lines(&detail);
    let raw_line = line_id.read().clone();
    let effective_line = if receivable_now.iter().any(|line| line.id == raw_line) {
        raw_line.clone()
    } else {
        receivable_now
            .first()
            .map(|line| line.id.clone())
            .unwrap_or_default()
    };
    let lots_now = transit_lots_for(&detail, &effective_line);
    let tracked = !lots_now.is_empty();
    let lots_for_reset = lots_now.clone();
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving {
            return;
        }
        let chosen_line = line_id.read().clone();
        let effective = if detail_now
            .lines
            .iter()
            .any(|line| line.id == chosen_line && transit_line_unresolved(line) > 0)
        {
            chosen_line
        } else {
            transit_receivable_lines(&detail_now)
                .first()
                .map(|line| line.id.clone())
                .unwrap_or_default()
        };
        let lots = transit_lots_for(&detail_now, &effective);
        let allocations: Vec<(String, String)> = if lots.is_empty() {
            Vec::new()
        } else {
            let entered = lot_quantities.read().clone();
            lots.iter()
                .filter_map(|lot| {
                    let entered_qty = entered
                        .iter()
                        .find(|(lot_id, _)| lot_id == &lot.id)
                        .map(|(_, qty)| qty.clone())
                        .unwrap_or_default();
                    if entered_qty.trim().is_empty() {
                        None
                    } else {
                        Some((lot.id.clone(), entered_qty))
                    }
                })
                .collect()
        };
        let outcome_quantity = if allocations.is_empty() {
            quantity.read().clone()
        } else {
            let mut total: Option<i64> = Some(0);
            for (_, qty) in &allocations {
                if qty.trim().is_empty() {
                    continue;
                }
                total = match (total, parse_milli(qty.trim())) {
                    (Some(current), Some(value)) => Some(current.saturating_add(value)),
                    _ => None,
                };
            }
            total
                .filter(|value| *value > 0)
                .map(plain_milli)
                .unwrap_or_default()
        };
        let chosen_kind = kind.read().clone();
        let input = if chosen_kind == "loss" {
            TransitActInput::Loss(transit_loss_input(
                transit_now.version,
                &date.read().clone(),
                &evidence.read().clone(),
                &effective,
                &outcome_quantity,
                &allocations,
            ))
        } else {
            TransitActInput::Receive(transit_receive_input(
                transit_now.version,
                &date.read().clone(),
                &evidence.read().clone(),
                &effective,
                &outcome_quantity,
                &allocations,
            ))
        };
        let found = match &input {
            TransitActInput::Receive(value) => transit_receive_problems(&detail_now, value),
            TransitActInput::Loss(value) => transit_loss_problems(&detail_now, value),
            _ => Vec::new(),
        };
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        problems.set(Vec::new());
        let held = draft.read().clone();
        if let Some((held_id, held_input, _)) = &held {
            if *held_id == transit_now.id && *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_transit_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((transit_now.id.clone(), input, key)));
    });
    let kind_now = kind.read().clone();
    let quantity_now = quantity.read().clone();
    let lot_quantities_now = lot_quantities.read().clone();
    let date_now = date.read().clone();
    let evidence_now = evidence.read().clone();
    let problems_now = problems.read().clone();
    let detail_line_now = detail.clone();
    if !transit_receive_ready(&detail) {
        return rsx! {};
    }
    rsx! {
        div {
            h3 { class: "sup-h3", "Record receiving outcome" }
            if let Some(receipt) = &decided {
                div { class: "sup-created", role: "status",
                    if let Some(proposal) = &receipt.proposal_id {
                        p { "Discrepancy reported — pending Finance review (version {receipt.version}). Proposal {proposal}." }
                    } else {
                        p { "Receiving outcome recorded (version {receipt.version})." }
                    }
                }
            } else {
                p { class: "sup-muted", "Receive only quantities physically counted. A loss report reserves the disputed balance until independent Finance review." }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-transit-line", "Transport line" }
                    select {
                        id: "sup-transit-line",
                        class: "sup-search-input",
                        value: "{effective_line}",
                        disabled: saving,
                        onchange: move |evt| {
                            let next = evt.value();
                            line_id.set(next.clone());
                            lot_quantities.set(
                                transit_lots_for(&detail_line_now, &next)
                                    .iter()
                                    .map(|lot| (lot.id.clone(), String::new()))
                                    .collect(),
                            );
                        },
                        for line in receivable_now.clone() {
                            {
                                let label = join_bits(&[&line.sku, &line.name]);
                                let label = if label.is_empty() { line.id.clone() } else { label };
                                rsx! {
                                    option {
                                        key: "{line.id}",
                                        value: "{line.id}",
                                        "{label} · {plain_milli(transit_line_unresolved(&line))} unresolved"
                                    }
                                }
                            }
                        }
                    }
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-transit-outcome", "Outcome" }
                    select {
                        id: "sup-transit-outcome",
                        class: "sup-search-input",
                        value: "{kind_now}",
                        disabled: saving,
                        onchange: move |evt| kind.set(evt.value()),
                        option { value: "receive", "Received into destination stock" }
                        option { value: "loss", "Report missing / lost in transit" }
                    }
                }
                if tracked {
                    for lot in lots_for_reset.clone() {
                        {
                            let entered = lot_quantities_now
                                .iter()
                                .find(|(lot_id, _)| lot_id == &lot.id)
                                .map(|(_, qty)| qty.clone())
                                .unwrap_or_default();
                            let label = transit_lot_label(&lot);
                            rsx! {
                                div { class: "sup-form-field", key: "{lot.id}",
                                    label { class: "sup-search-label", r#for: "sup-transit-lot-{lot.id}", "{label}" }
                                    input {
                                        id: "sup-transit-lot-{lot.id}",
                                        class: "sup-search-input",
                                        r#type: "text",
                                        value: "{entered}",
                                        disabled: saving,
                                        placeholder: "0",
                                        oninput: move |evt| {
                                            let mut next = lot_quantities.read().clone();
                                            if let Some(slot) = next.iter_mut().find(|(lot_id, _)| lot_id == &lot.id) {
                                                slot.1 = evt.value();
                                            } else {
                                                next.push((lot.id.clone(), evt.value()));
                                            }
                                            lot_quantities.set(next);
                                        },
                                    }
                                }
                            }
                        }
                    }
                } else {
                    div { class: "sup-form-field",
                        label { class: "sup-search-label", r#for: "sup-transit-quantity", "Quantity" }
                        input {
                            id: "sup-transit-quantity",
                            class: "sup-search-input",
                            r#type: "text",
                            value: "{quantity_now}",
                            disabled: saving,
                            oninput: move |evt| quantity.set(evt.value()),
                        }
                    }
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-transit-receive-date", "Business date" }
                    input {
                        id: "sup-transit-receive-date",
                        class: "sup-search-input",
                        r#type: "date",
                        value: "{date_now}",
                        disabled: saving,
                        oninput: move |evt| date.set(evt.value()),
                    }
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-transit-receive-evidence", "Physical evidence" }
                    textarea {
                        id: "sup-transit-receive-evidence",
                        class: "sup-search-input",
                        rows: "3",
                        value: "{evidence_now}",
                        disabled: saving,
                        oninput: move |evt| evidence.set(evt.value()),
                    }
                }
                div { class: "sup-actions",
                    button {
                        class: "sup-btn",
                        disabled: saving,
                        onclick: move |_| submit.call(()),
                        if saving { "Recording…" } else { "Record receiving outcome" }
                    }
                }
                if !problems_now.is_empty() {
                    div { class: "sup-problems", role: "alert",
                        for problem in problems_now.clone() {
                            p { class: "sup-error", "{problem}" }
                        }
                    }
                }
                if let Some(error) = &act_error {
                    {fail_block(error, retry_made)}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn TransitLossDecideJourney(
    port: Arc<dyn SupplyPort>,
    detail: TransitDetail,
    event: TransitEvent,
    on_acted: Callback<String>,
) -> Element {
    let scope = scope_key("", &port, &format!("transit-loss\u{1f}{}\u{1f}{}", detail.transit.id, event.id));
    rsx! {
        TransitLossDecideJourneyScopedView { key: "{scope}", port: Port(port), detail: detail, event: event, on_acted: on_acted }
    }
}

#[component]
fn TransitLossDecideJourneyScopedView(port: Port, detail: TransitDetail, event: TransitEvent, on_acted: Callback<String>) -> Element {
    transit_loss_decide_journey_body(port.0, detail, event, on_acted)
}

fn transit_loss_decide_journey_body(
    port: Arc<dyn SupplyPort>,
    detail: TransitDetail,
    event: TransitEvent,
    on_acted: Callback<String>,
) -> Element {
    let mut draft = use_signal(|| None::<(String, TransitActInput, String)>);
    let second = port.clone();
    let made = use_resource(move || {
        let p = second.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((transit_id, input, key)) => {
                    p.act_transit(&transit_id, &input, &key).await.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut announced = use_signal(|| None::<String>);
    let mut decision = use_signal(|| "reject".to_owned());
    let mut date = use_signal(String::new);
    let mut evidence = use_signal(String::new);
    let mut period_id = use_signal(String::new);
    let mut account_id = use_signal(String::new);
    let transit_now = detail.transit.clone();
    let detail_now = detail.clone();
    let event_now = event.clone();
    let event_id_now = event.id.clone();
    let event_tag_now = event.id.clone();
    let got_made = made.read();
    let held_now = draft.read().clone();
    let held_id = held_now.as_ref().map(|(held_id, _, _)| held_id.clone());
    let held_here = held_id.as_deref() == Some(transit_now.id.as_str());
    let decided = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt)) => {
            let held_matches = receipt.id == transit_now.id
                && transit_now.version.checked_add(1) == Some(receipt.version)
                && matches!(&held_now, Some((held_id, TransitActInput::DecideLoss(value), _)) if *held_id == transit_now.id && value.proposal_id == event_now.id);
            if held_matches {
                Some(receipt.clone())
            } else {
                None
            }
        }
        _ => None,
    };
    let act_error = if held_here {
        match view((*got_made).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        }
    } else {
        None
    };
    let saving = held_here && (*got_made).is_none() && decided.is_none();
    let replay_held = decide_replay_held(held_id.as_deref(), &transit_now.id, act_error.as_ref());
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            let tag = format!("{}:{}:{}", receipt.id, receipt.version, event_tag_now.clone());
            if announced.read().as_deref() != Some(tag.as_str()) {
                announced.set(Some(tag));
                on_acted.call(receipt.id.clone());
            }
        }
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving {
            return;
        }
        let input = TransitActInput::DecideLoss(transit_decide_input(
            transit_now.version,
            &date.read().clone(),
            &event_id_now,
            &decision.read().clone(),
            &period_id.read().clone(),
            &account_id.read().clone(),
            &evidence.read().clone(),
        ));
        let found = match &input {
            TransitActInput::DecideLoss(value) => transit_decide_problems(&detail_now, value),
            _ => Vec::new(),
        };
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        problems.set(Vec::new());
        let held = draft.read().clone();
        if let Some((held_id, held_input, _)) = &held {
            if *held_id == transit_now.id && *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_transit_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((transit_now.id.clone(), input, key)));
    });
    let decision_now = decision.read().clone();
    let date_now = date.read().clone();
    let evidence_now = evidence.read().clone();
    let period_now = period_id.read().clone();
    let account_now = account_id.read().clone();
    let problems_now = problems.read().clone();
    let approve = decision_now == "approve";
    rsx! {
        div {
            h3 { class: "sup-h3", "Independent discrepancy review" }
            p { class: "sup-muted", "{plain_milli(event.quantity_milli)} units · reported {event.movement_date} by {event.actor_id}" }
            if let Some(receipt) = &decided {
                div { class: "sup-created", role: "status",
                    p { "Discrepancy decision recorded (version {receipt.version})." }
                }
            } else {
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-transit-decision", "Decision" }
                    select {
                        id: "sup-transit-decision",
                        class: "sup-search-input",
                        value: "{decision_now}",
                        disabled: saving,
                        onchange: move |evt| decision.set(evt.value()),
                        option { value: "reject", "Reject — return to receiving team" }
                        option { value: "approve", "Approve loss and post accounting" }
                    }
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-transit-decide-date", "Decision date" }
                    input {
                        id: "sup-transit-decide-date",
                        class: "sup-search-input",
                        r#type: "date",
                        value: "{date_now}",
                        disabled: saving,
                        oninput: move |evt| date.set(evt.value()),
                    }
                }
                if approve {
                    div { class: "sup-form-field",
                        label { class: "sup-search-label", r#for: "sup-transit-period", "Open Finance period id" }
                        input {
                            id: "sup-transit-period",
                            class: "sup-search-input",
                            r#type: "text",
                            value: "{period_now}",
                            disabled: saving,
                            oninput: move |evt| period_id.set(evt.value()),
                        }
                    }
                    div { class: "sup-form-field",
                        label { class: "sup-search-label", r#for: "sup-transit-loss-account", "Loss expense account id" }
                        input {
                            id: "sup-transit-loss-account",
                            class: "sup-search-input",
                            r#type: "text",
                            value: "{account_now}",
                            disabled: saving,
                            oninput: move |evt| account_id.set(evt.value()),
                        }
                    }
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-transit-decide-evidence", "Review evidence" }
                    textarea {
                        id: "sup-transit-decide-evidence",
                        class: "sup-search-input",
                        rows: "3",
                        value: "{evidence_now}",
                        disabled: saving,
                        oninput: move |evt| evidence.set(evt.value()),
                    }
                }
                div { class: "sup-actions",
                    button {
                        class: "sup-btn",
                        disabled: saving,
                        onclick: move |_| submit.call(()),
                        if saving { "Recording…" } else { "Record independent decision" }
                    }
                }
                if !problems_now.is_empty() {
                    div { class: "sup-problems", role: "alert",
                        for problem in problems_now.clone() {
                            p { class: "sup-error", "{problem}" }
                        }
                    }
                }
                if let Some(error) = &act_error {
                    {fail_block(error, retry_made)}
                }
            }
        }
    }
}

fn transfer_allocation_rows(
    index: usize,
    line: TransferSaveLineDraft,
    options: &TransferOptions,
    source_now: &str,
    tracking: &str,
    saving: bool,
    mut form_lines: Signal<Vec<TransferSaveLineDraft>>,
) -> Element {
    let options_owned = options.clone();
    let source_owned = source_now.to_owned();
    let product_now = line.product_id.trim().to_owned();
    rsx! {
        for (alloc_index, allocation) in line.allocations.clone().into_iter().enumerate() {
            {
                let used_lots = line
                    .allocations
                    .iter()
                    .enumerate()
                    .filter(|(seen_index, _)| *seen_index != alloc_index)
                    .map(|(_, seen)| seen.lot_id.trim().to_owned())
                    .collect::<Vec<String>>();
                let lots = transfer_lot_options(
                    &options_owned,
                    &source_owned,
                    &product_now,
                    &used_lots,
                );
                rsx! {
                    div { class: "sup-line-row", key: "{alloc_index}",
                        select {
                            class: "sup-search-input",
                            value: "{allocation.lot_id}",
                            disabled: saving,
                            aria_label: if tracking == "serial" { "Serial number" } else { "Lot" },
                            onchange: move |evt| {
                                let mut next = form_lines.read().clone();
                                next[index].allocations[alloc_index].lot_id = evt.value();
                                form_lines.set(next);
                            },
                            option { value: "",
                                if tracking == "serial" { "Select serial" } else { "Select lot" }
                            }
                            for (id, label) in lots.clone() {
                                option { key: "{id}", value: "{id}", "{label}" }
                            }
                        }
                        input {
                            class: "sup-search-input",
                            r#type: "text",
                            inputmode: "decimal",
                            value: "{allocation.quantity}",
                            disabled: saving || tracking == "serial",
                            placeholder: "Quantity",
                            aria_label: "Allocation quantity",
                            oninput: move |evt| {
                                let mut next = form_lines.read().clone();
                                next[index].allocations[alloc_index].quantity = evt.value();
                                form_lines.set(next);
                            },
                        }
                        button {
                            class: "sup-btn sup-btn-ghost",
                            disabled: saving,
                            aria_label: "Remove allocation",
                            onclick: move |_| {
                                let mut next = form_lines.read().clone();
                                next[index].allocations.remove(alloc_index);
                                form_lines.set(next);
                            },
                            "Remove"
                        }
                    }
                }
            }
        }
    }
}

fn transfer_line_rows(
    lines_now: Vec<TransferSaveLineDraft>,
    options: &TransferOptions,
    source_now: &str,
    saving: bool,
    mut form_lines: Signal<Vec<TransferSaveLineDraft>>,
) -> Element {
    let options_owned = options.clone();
    let source_owned = source_now.to_owned();
    rsx! {
        for (index, line) in lines_now.clone().into_iter().enumerate() {
            {
                let options_for_line = options_owned.clone();
                let tracking = transfer_tracking(&options_owned, line.product_id.trim());
                let tracked = tracking == "lot" || tracking == "serial";
                let others = lines_now
                    .iter()
                    .enumerate()
                    .filter(|(seen_index, _)| *seen_index != index)
                    .map(|(_, seen)| seen.product_id.trim().to_owned())
                    .collect::<Vec<String>>();
                let products =
                    transfer_product_options(&options_owned, &source_owned, &others);
                let unit = transfer_stock_at(
                    &options_owned,
                    &source_owned,
                    line.product_id.trim(),
                )
                .map(|stock| stock.unit.clone())
                .unwrap_or_default();
                let allocated = line
                    .allocations
                    .iter()
                    .filter_map(|allocation| parse_milli(allocation.quantity.trim()))
                    .fold(0_i64, i64::saturating_add);
                rsx! {
                    div { key: "{index}",
                        div { class: "sup-line-row",
                            select {
                                class: "sup-search-input",
                                value: "{line.product_id}",
                                disabled: saving,
                                aria_label: "Product",
                                onchange: move |evt| {
                                    let mut next = form_lines.read().clone();
                                    next[index].product_id = evt.value();
                                    let next_tracking = transfer_tracking(
                                        &options_for_line,
                                        next[index].product_id.trim(),
                                    );
                                    next[index].allocations =
                                        if next_tracking == "serial" {
                                            vec![TransferSaveAllocationDraft {
                                                lot_id: String::new(),
                                                quantity: "1".to_owned(),
                                            }]
                                        } else if next_tracking == "lot" {
                                            vec![TransferSaveAllocationDraft::empty()]
                                        } else {
                                            Vec::new()
                                        };
                                    form_lines.set(next);
                                },
                                option { value: "", "Select product" }
                                for (id, label) in products.clone() {
                                    option { key: "{id}", value: "{id}", "{label}" }
                                }
                            }
                            if tracked {
                                span { class: "sup-muted", "Allocated {plain_milli(allocated)} {unit}" }
                            } else {
                                input {
                                    class: "sup-search-input",
                                    r#type: "text",
                                    inputmode: "decimal",
                                    value: "{line.quantity}",
                                    disabled: saving,
                                    placeholder: "Quantity",
                                    aria_label: "Quantity",
                                    oninput: move |evt| {
                                        let mut next = form_lines.read().clone();
                                        next[index].quantity = evt.value();
                                        form_lines.set(next);
                                    },
                                }
                            }
                            if lines_now.len() > 1 {
                                button {
                                    class: "sup-btn sup-btn-ghost",
                                    disabled: saving,
                                    aria_label: "Remove line",
                                    onclick: move |_| {
                                        let mut next = form_lines.read().clone();
                                        next.remove(index);
                                        form_lines.set(next);
                                    },
                                    "Remove"
                                }
                            }
                        }
                        if tracked {
                            {transfer_allocation_rows(index, line.clone(), &options_for_line, &source_owned, &tracking, saving, form_lines)}
                            div { class: "sup-actions",
                                button {
                                    class: "sup-btn sup-btn-ghost",
                                    disabled: saving || line.allocations.len() >= 200,
                                    onclick: move |_| {
                                        let mut next = form_lines.read().clone();
                                        if next[index].allocations.len() < 200 {
                                            next[index].allocations.push(
                                                TransferSaveAllocationDraft {
                                                    lot_id: String::new(),
                                                    quantity: if tracking == "serial" {
                                                        "1".to_owned()
                                                    } else {
                                                        String::new()
                                                    },
                                                },
                                            );
                                            form_lines.set(next);
                                        }
                                    },
                                    if tracking == "serial" { "Add serial" } else { "Add lot" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn TransferCreateJourney(port: Arc<dyn SupplyPort>, on_created: Callback<String>) -> Element {
    let scope = scope_key("", &port, "transfer-create");
    rsx! {
        TransferCreateJourneyScopedView { key: "{scope}", port: Port(port), on_created: on_created }
    }
}

#[component]
fn TransferCreateJourneyScopedView(port: Port, on_created: Callback<String>) -> Element {
    transfer_create_journey_body(port.0, on_created)
}

fn transfer_create_journey_body(port: Arc<dyn SupplyPort>, on_created: Callback<String>) -> Element {
    let first = port.clone();
    let options_src = use_resource(move || {
        let p = first.clone();
        async move { p.list_transfer_options().await }
    });
    let mut draft = use_signal(|| None::<(TransferSaveInput, String)>);
    let second = port.clone();
    let made = use_resource(move || {
        let p = second.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((input, key)) => p.create_transfer(&input, &key).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut announced = use_signal(|| None::<String>);
    let mut open = use_signal(|| false);
    let mut source = use_signal(String::new);
    let mut target = use_signal(String::new);
    let mut transfer_date = use_signal(String::new);
    let mut delivery_mode = use_signal(|| "direct".to_owned());
    let mut arrival_due = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut form_lines = use_signal(|| vec![TransferSaveLineDraft::empty()]);
    let got_options = options_src.read();
    let options_now = match view((*got_options).as_ref()) {
        View::Ready(options) => options.clone(),
        _ => TransferOptions {
            warehouses: Vec::new(),
            sources: Vec::new(),
            stock: Vec::new(),
            lots: Vec::new(),
        },
    };
    let options_ready = matches!(view((*got_options).as_ref()), View::Ready(_));
    let options_waiting = (*got_options).is_none();
    let options_error = match view((*got_options).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let sources = transfer_source_options(&options_now);
    let warehouses = transfer_warehouse_options(&options_now);
    let got_made = made.read();
    let held_now = draft.read().clone();
    let created = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt))
            if matches!(&held_now, Some((_, key)) if format!("transfer-{key}") == receipt.id)
                && receipt.version == 1 =>
        {
            Some(receipt.clone())
        }
        _ => None,
    };
    let create_error = match view((*got_made).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving = draft.read().is_some() && (*got_made).is_none() && created.is_none();
    let replay_held = draft.read().is_some() && create_error.as_ref().is_some_and(retryable);
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            let tag = format!("{}:{}", receipt.id, receipt.version);
            if announced.read().as_deref() != Some(tag.as_str()) {
                announced.set(Some(tag));
                on_created.call(receipt.id.clone());
            }
        }
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let retry_options = Callback::new(move |_: ()| {
        let mut r = options_src;
        r.restart();
    });
    let options_now_submit = options_now.clone();
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving {
            return;
        }
        if !options_ready {
            problems.set(vec![
                "Wait for the warehouse and product options to load.".to_owned(),
            ]);
            return;
        }
        let mut lines_now = form_lines.read().clone();
        for line in &mut lines_now {
            let tracking = transfer_tracking(&options_now_submit, line.product_id.trim());
            if tracking == "lot" || tracking == "serial" {
                let mut total: i64 = 0;
                let mut complete = true;
                for allocation in &line.allocations {
                    match parse_milli(allocation.quantity.trim()) {
                        Some(value) => total = total.saturating_add(value),
                        None => complete = false,
                    }
                }
                line.quantity = if complete {
                    plain_milli(total)
                } else {
                    String::new()
                };
            }
        }
        let input = transfer_save_input(
            &source.read().clone(),
            &target.read().clone(),
            &transfer_date.read().clone(),
            &delivery_mode.read().clone(),
            &arrival_due.read().clone(),
            &reason.read().clone(),
            &lines_now,
        );
        let found = transfer_save_problems(&input, &options_now_submit);
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        problems.set(Vec::new());
        let held = draft.read().clone();
        if let Some((held_input, _)) = &held {
            if *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_transfer_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((input, key)));
    });
    let dismiss = Callback::new(move |_: ()| {
        draft.set(None);
        announced.set(None);
    });
    let source_now = source.read().clone();
    let target_now = target.read().clone();
    let date_now = transfer_date.read().clone();
    let mode_now = delivery_mode.read().clone();
    let due_now = arrival_due.read().clone();
    let reason_now = reason.read().clone();
    let lines_now = form_lines.read().clone();
    let problems_now = problems.read().clone();
    let is_open = open.read().clone();
    rsx! {
        section { class: "sup-card", aria_label: "New warehouse transfer",
            div { class: "sup-form-head",
                h2 { class: "sup-h2", "New warehouse transfer" }
                button {
                    class: "sup-btn sup-btn-ghost",
                    aria_expanded: if is_open { "true" } else { "false" },
                    onclick: move |_| {
                        let now = open.read().clone();
                        open.set(!now);
                    },
                    if is_open { "Close form" } else { "New transfer" }
                }
            }
            if is_open {
                if options_waiting {
                    p { class: "sup-muted", "Loading…" }
                }
                if let Some(error) = &options_error {
                    {fail_block(error, retry_options)}
                }
                if options_ready {
                    div {
                        div { class: "sup-form-field",
                            label { class: "sup-search-label", r#for: "sup-transfer-source", "Source warehouse" }
                            select {
                                id: "sup-transfer-source",
                                class: "sup-search-input",
                                value: "{source_now}",
                                disabled: saving,
                                onchange: move |evt| {
                                    source.set(evt.value());
                                    form_lines.set(vec![TransferSaveLineDraft::empty()]);
                                    if target.read().clone() == source.read().clone() {
                                        target.set(String::new());
                                    }
                                },
                                option { value: "", "Select source warehouse" }
                                for (id, name) in sources.clone() {
                                    option { key: "{id}", value: "{id}", "{name}" }
                                }
                            }
                        }
                        div { class: "sup-form-field",
                            label { class: "sup-search-label", r#for: "sup-transfer-target", "Receiving warehouse" }
                            select {
                                id: "sup-transfer-target",
                                class: "sup-search-input",
                                value: "{target_now}",
                                disabled: saving,
                                onchange: move |evt| target.set(evt.value()),
                                option { value: "", "Select receiving warehouse" }
                                for (id, name) in warehouses.clone() {
                                    option { key: "{id}", value: "{id}", "{name}" }
                                }
                            }
                        }
                        div { class: "sup-form-field",
                            label { class: "sup-search-label", r#for: "sup-transfer-date", "Transfer date" }
                            input {
                                id: "sup-transfer-date",
                                class: "sup-search-input",
                                r#type: "date",
                                value: "{date_now}",
                                disabled: saving,
                                oninput: move |evt| transfer_date.set(evt.value()),
                            }
                        }
                        div { class: "sup-form-field",
                            label { class: "sup-search-label", r#for: "sup-transfer-mode", "Transport mode" }
                            select {
                                id: "sup-transfer-mode",
                                class: "sup-search-input",
                                value: "{mode_now}",
                                disabled: saving,
                                onchange: move |evt| {
                                    delivery_mode.set(evt.value());
                                    arrival_due.set(String::new());
                                },
                                option { value: "direct", "Completed direct movement" }
                                option { value: "transit", "Dispatch and receive separately" }
                            }
                        }
                        if mode_now.trim() == "transit" {
                            div { class: "sup-form-field",
                                label { class: "sup-search-label", r#for: "sup-transfer-due", "Expected arrival" }
                                input {
                                    id: "sup-transfer-due",
                                    class: "sup-search-input",
                                    r#type: "date",
                                    value: "{due_now}",
                                    disabled: saving,
                                    oninput: move |evt| arrival_due.set(evt.value()),
                                }
                            }
                        }
                        div { class: "sup-form-field",
                            label { class: "sup-search-label", r#for: "sup-transfer-reason", "Reason" }
                            textarea {
                                id: "sup-transfer-reason",
                                class: "sup-search-input",
                                rows: "3",
                                value: "{reason_now}",
                                disabled: saving,
                                placeholder: "Why is this stock moving?",
                                oninput: move |evt| reason.set(evt.value()),
                            }
                        }
                        h3 { class: "sup-h3", "Products" }
                        {transfer_line_rows(lines_now.clone(), &options_now, &source_now, saving, form_lines)}
                        div { class: "sup-actions",
                            button {
                                class: "sup-btn sup-btn-ghost",
                                disabled: saving || lines_now.len() >= 20,
                                onclick: move |_| {
                                    let mut next = form_lines.read().clone();
                                    if next.len() < 20 {
                                        next.push(TransferSaveLineDraft::empty());
                                        form_lines.set(next);
                                    }
                                },
                                "Add product line"
                            }
                            button {
                                class: "sup-btn",
                                disabled: saving,
                                onclick: move |_| submit.call(()),
                                if saving { "Creating…" } else { "Create transfer" }
                            }
                        }
                        if !problems_now.is_empty() {
                            div { class: "sup-problems", role: "alert",
                                for problem in problems_now.clone() {
                                    p { class: "sup-error", "{problem}" }
                                }
                            }
                        }
                        if saving {
                            p { class: "sup-muted", "Creating your warehouse transfer…" }
                        }
                        if let Some(error) = &create_error {
                            {fail_block(error, retry_made)}
                        }
                        if let Some(receipt) = &created {
                            div { class: "sup-created", role: "status",
                                p { "Warehouse transfer created — {receipt.id} (version {receipt.version}). It is selected in the list below." }
                                button {
                                    class: "sup-btn sup-btn-ghost",
                                    onclick: move |_| dismiss.call(()),
                                    "Dismiss"
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn TransferJourney(port: Arc<dyn SupplyPort>) -> Element {
    let scope = scope_key("", &port, "transfer-journey");
    rsx! {
        TransferJourneyScopedView { key: "{scope}", port: Port(port) }
    }
}

#[component]
fn TransferJourneyScopedView(port: Port) -> Element {
    transfer_journey_body(port.0)
}

fn transfer_journey_body(port: Arc<dyn SupplyPort>) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_transfers().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            let out = match &want {
                Some(id) => p.get_transfer(id).await,
                None => Ok(None),
            };
            (want.unwrap_or_default(), out)
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (transfer_rows(page), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let got_record = record.read();
    let record_scope = want.clone().unwrap_or_default();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let on_transitioned = Callback::new(move |_: String| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
    });
    let on_created = Callback::new(move |id: String| {
        picked.set(Some(id));
        let mut l = list;
        l.restart();
    });
    rsx! {
        {TransferCreateJourney(port.clone(), on_created)}
        section { class: "sup-card", aria_label: "Warehouse transfers",
            h2 { class: "sup-h2", "Warehouse transfers" }
            if waiting {
                p { class: "sup-muted", "Loading…" }
            }
            if let Some(error) = &list_error {
                {fail_block(error, retry_list)}
            }
            if !waiting && list_error.is_none() && rows.is_empty() {
                div { class: "sup-empty",
                    p { class: "sup-empty-title", "No warehouse transfers yet" }
                    p { class: "sup-muted", "Stock transfers will appear here as soon as they are prepared." }
                }
            }
            div { class: "sup-rows",
                for row in rows.clone() {
                    button {
                        key: "{row.id}",
                        class: if want.as_ref() == Some(&row.id) { "sup-row sup-row-active" } else { "sup-row" },
                        aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                        onclick: move |_| picked.set(Some(row.id.clone())),
                        span {
                            span { class: "sup-row-title", "{row.title}" }
                            span { class: "sup-row-sub", "{row.sub}" }
                        }
                        span { class: "sup-row-tag", "{row.tag}" }
                    }
                }
            }
        }
        if let Some(id) = &want {
            section { class: "sup-card", aria_label: "Warehouse transfer record",
                h2 { class: "sup-h2", "Warehouse transfer {id}" }
                match scoped_view((*got_record).as_ref(), &record_scope) {
                    View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_record),
                    View::Ready(Some(transfer)) => rsx! {
                        {transfer_detail_view(transfer)}
                        TransferTransitionJourneyView { port: Port(port.clone()), detail: transfer.clone(), on_transitioned }
                    },
                    View::Ready(None) => not_found("Warehouse transfer not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn StockCountJourney(port: Arc<dyn SupplyPort>) -> Element {
    let scope = scope_key("", &port, "stock-count-journey");
    rsx! {
        StockCountJourneyScopedView { key: "{scope}", port: Port(port) }
    }
}

#[component]
fn StockCountJourneyScopedView(port: Port) -> Element {
    stock_count_journey_body(port.0)
}

fn stock_count_journey_body(port: Arc<dyn SupplyPort>) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_stock_counts().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            let out = match &want {
                Some(id) => p.get_stock_count_detail(id).await,
                None => Ok(None),
            };
            (want.unwrap_or_default(), out)
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (count_rows(page), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let got_record = record.read();
    let record_scope = want.clone().unwrap_or_default();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let on_transitioned = Callback::new(move |_: String| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
    });
    let on_created = Callback::new(move |id: String| {
        picked.set(Some(id));
        let mut l = list;
        l.restart();
    });
    rsx! {
        {StockCountSaveJourney(port.clone(), on_created)}
        section { class: "sup-card", aria_label: "Stock counts",
            h2 { class: "sup-h2", "Stock counts" }
            if waiting {
                p { class: "sup-muted", "Loading…" }
            }
            if let Some(error) = &list_error {
                {fail_block(error, retry_list)}
            }
            if !waiting && list_error.is_none() && rows.is_empty() {
                div { class: "sup-empty",
                    p { class: "sup-empty-title", "No stock counts yet" }
                    p { class: "sup-muted", "Physical counts will appear here as soon as they are prepared." }
                }
            }
            div { class: "sup-rows",
                for row in rows.clone() {
                    button {
                        key: "{row.id}",
                        class: if want.as_ref() == Some(&row.id) { "sup-row sup-row-active" } else { "sup-row" },
                        aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                        onclick: move |_| picked.set(Some(row.id.clone())),
                        span {
                            span { class: "sup-row-title", "{row.title}" }
                            span { class: "sup-row-sub", "{row.sub}" }
                        }
                        span { class: "sup-row-tag", "{row.tag}" }
                    }
                }
            }
        }
        if let Some(id) = &want {
            section { class: "sup-card", aria_label: "Stock count record",
                h2 { class: "sup-h2", "Stock count {id}" }
                match scoped_view((*got_record).as_ref(), &record_scope) {
                    View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_record),
                    View::Ready(Some(detail)) => rsx! {
                        {count_record_sections(port.clone(), detail.clone(), on_transitioned)}
                    },
                    View::Ready(None) => not_found("Stock count not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn SupplierPromiseJourney(port: Arc<dyn SupplyPort>) -> Element {
    let scope = scope_key("", &port, "supplier-promise");
    rsx! {
        SupplierPromiseJourneyScopedView { key: "{scope}", port: Port(port) }
    }
}

#[component]
fn SupplierPromiseJourneyScopedView(port: Port) -> Element {
    supplier_promise_journey_body(port.0)
}

fn supplier_promise_journey_body(port: Arc<dyn SupplyPort>) -> Element {
    let mut wanted = use_signal(|| None::<String>);
    let mut load_no = use_signal(|| 0_u64);
    let first = port.clone();
    let detail_src = use_resource(move || {
        let p = first.clone();
        async move {
            let _load = load_no.read().clone();
            let want = wanted.read().clone();
            let out = match &want {
                Some(id) => p.get_promise_detail(id).await,
                None => Ok(None),
            };
            (want.unwrap_or_default(), out)
        }
    });
    let third = port.clone();
    let history_src = use_resource(move || {
        let p = third.clone();
        async move {
            let _load = load_no.read().clone();
            let want = wanted.read().clone();
            let out = match &want {
                Some(id) => p.get_promise_history(id).await,
                None => Ok(None),
            };
            (want.unwrap_or_default(), out)
        }
    });
    let mut draft = use_signal(|| None::<(String, PromiseRecordInput, String)>);
    let second = port.clone();
    let made = use_resource(move || {
        let p = second.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((order_id, input, key)) => {
                    p.record_promise(&order_id, &input, &key).await.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut search_problem = use_signal(|| None::<String>);
    let mut done = use_signal(|| None::<PromiseReceipt>);
    let mut order_ref = use_signal(String::new);
    let mut kind = use_signal(|| "confirmed".to_owned());
    let mut confirmation_date = use_signal(String::new);
    let mut supplier_reference = use_signal(String::new);
    let mut evidence = use_signal(String::new);
    let mut qtys = use_signal(Vec::<String>::new);
    let mut dates = use_signal(Vec::<String>::new);
    let got_detail = detail_src.read();
    let wanted_now = wanted.read().clone();
    let wanted_scope = wanted_now.clone().unwrap_or_default();
    let detail_now = match scoped_view((*got_detail).as_ref(), &wanted_scope) {
        View::Ready(Some(detail)) => Some(detail.clone()),
        _ => None,
    };
    let got_made = made.read();
    let held_id = draft.read().as_ref().map(|(held_id, _, _)| held_id.clone());
    let held_for_order = wanted_now.is_some() && held_id == wanted_now;
    let record_error = if held_for_order {
        match view((*got_made).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        }
    } else {
        None
    };
    let saving = held_for_order && (*got_made).is_none();
    let replay_held = promise_replay_held(
        held_id.as_deref(),
        wanted_now.as_deref().unwrap_or_default(),
        record_error.as_ref(),
    );
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            let tag = format!("{}:{}", receipt.id, receipt.version);
            let seen = done
                .read()
                .as_ref()
                .map(|item| format!("{}:{}", item.id, item.version));
            if seen.as_deref() != Some(tag.as_str()) {
                done.set(Some(receipt.clone()));
                draft.set(None);
                qtys.set(Vec::new());
                dates.set(Vec::new());
                let mut r = detail_src;
                r.restart();
                let mut h = history_src;
                h.restart();
            }
        }
    });
    let retry_detail = Callback::new(move |_: ()| {
        let mut r = detail_src;
        r.restart();
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let load = Callback::new(move |_: ()| {
        let id = order_ref.read().clone();
        let id = id.trim().to_owned();
        if id.is_empty() {
            search_problem.set(Some("Enter a purchase order reference.".to_owned()));
            return;
        }
        search_problem.set(None);
        problems.set(Vec::new());
        draft.set(None);
        done.set(None);
        qtys.set(Vec::new());
        dates.set(Vec::new());
        let next = load_no.read().saturating_add(1);
        load_no.set(next);
        wanted.set(Some(id));
    });
    let detail_for_submit = detail_now.clone();
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving {
            return;
        }
        let Some(detail) = &detail_for_submit else {
            return;
        };
        if !promise_ready(detail) {
            problems.set(vec![
                "This purchase order cannot receive a supplier promise from your current access."
                    .to_owned(),
            ]);
            return;
        }
        let kind_now = kind.read().clone();
        let mut tuples: Vec<(String, String, String)> = Vec::new();
        if kind_now.trim() == "confirmed" {
            let qtys_now = qtys.read().clone();
            let dates_now = dates.read().clone();
            for (index, line) in detail.lines.iter().enumerate() {
                let quantity = qtys_now.get(index).cloned().unwrap_or_default();
                if quantity.trim().is_empty() {
                    continue;
                }
                let promised = dates_now.get(index).cloned().unwrap_or_default();
                tuples.push((line.id.clone(), quantity, promised));
            }
        }
        let input = promise_input(
            &kind_now,
            detail.order.version,
            &confirmation_date.read().clone(),
            &supplier_reference.read().clone(),
            &evidence.read().clone(),
            &tuples,
        );
        let found = promise_problems(
            &input.kind,
            input.expected_version,
            &input.confirmation_date,
            &input.supplier_reference,
            &input.evidence,
            &input
                .lines
                .iter()
                .map(|line| {
                    (
                        line.order_line_id.clone(),
                        line.quantity.clone(),
                        line.promised_date.clone(),
                    )
                })
                .collect::<Vec<(String, String, String)>>(),
        );
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        problems.set(Vec::new());
        let held = draft.read().clone();
        if let Some((held_id, held_input, _)) = &held {
            if *held_id == detail.order.id && *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_promise_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        done.set(None);
        draft.set(Some((detail.order.id.clone(), input, key)));
    });
    let order_ref_now = order_ref.read().clone();
    let kind_now = kind.read().clone();
    let confirmation_now = confirmation_date.read().clone();
    let reference_now = supplier_reference.read().clone();
    let evidence_now = evidence.read().clone();
    let qtys_now = qtys.read().clone();
    let dates_now = dates.read().clone();
    let problems_now = problems.read().clone();
    let search_problem_now = search_problem.read().clone();
    let done_now = done.read().clone();
    let got_history = history_src.read();
    let retry_history = Callback::new(move |_: ()| {
        let mut r = history_src;
        r.restart();
    });
    let recorded = match (&done_now, &detail_now) {
        (Some(receipt), Some(detail))
            if receipt.id == detail.order.id && receipt.version == detail.order.version =>
        {
            Some(receipt.clone())
        }
        _ => None,
    };
    rsx! {
        section { class: "sup-card", aria_label: "Supplier promises",
            h2 { class: "sup-h2", "Supplier promises" }
            p { class: "sup-muted", "Enter a purchase order reference to see the quantities still to confirm, current promised deliveries and the supplier evidence history, then record the supplier's promise." }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-promise-order", "Purchase order reference" }
                input {
                    id: "sup-promise-order",
                    class: "sup-search-input",
                    r#type: "text",
                    value: "{order_ref_now}",
                    disabled: saving,
                    placeholder: "Purchase order reference",
                    oninput: move |evt| order_ref.set(evt.value()),
                }
            }
            if let Some(problem) = &search_problem_now {
                div { class: "sup-problems", role: "alert",
                    p { class: "sup-error", "{problem}" }
                }
            }
            div { class: "sup-actions",
                button {
                    class: "sup-btn",
                    disabled: saving,
                    onclick: move |_| load.call(()),
                    "Load purchase order"
                }
            }
            if wanted_now.is_none() {
                p { class: "sup-muted", "No purchase order loaded yet." }
            }
            if wanted_now.is_some() {
                match scoped_view((*got_detail).as_ref(), &wanted_scope) {
                    View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_detail),
                    View::Ready(None) => not_found("Purchase order not found"),
                    View::Ready(Some(detail)) => rsx! {
                        {promise_order_view(detail)}
                        h3 { class: "sup-h3", "Order lines" }
                        if detail.lines.is_empty() {
                            p { class: "sup-muted", "This purchase order has no lines." }
                        } else {
                            {promise_lines_view(&detail.lines)}
                        }
                        h3 { class: "sup-h3", "Current promised deliveries" }
                        match scoped_view((*got_history).as_ref(), &wanted_scope) {
                            View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                            View::Fail(error) => fail_block(error, retry_history.clone()),
                            View::Ready(None) => not_found("Purchase order not found"),
                            View::Ready(Some(hist)) => rsx! {
                                {promise_open_view(&hist.open, &detail.order.due_date)}
                            },
                        }
                        h3 { class: "sup-h3", "Immutable confirmation history" }
                        match scoped_view((*got_history).as_ref(), &wanted_scope) {
                            View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                            View::Fail(error) => fail_block(error, retry_history),
                            View::Ready(None) => not_found("Purchase order not found"),
                            View::Ready(Some(hist)) => rsx! {
                                {promise_history_view(hist, &detail.lines)}
                            },
                        }
                        if let Some(receipt) = &recorded {
                            div { class: "sup-created", role: "status",
                                p { "Supplier promise recorded (version {receipt.version})." }
                            }
                        }
                        if !promise_ready(detail) {
                            p { class: "sup-muted", "You cannot record a supplier promise for this purchase order from your current access." }
                        } else {
                            div { class: "sup-form-field",
                                label { class: "sup-search-label", r#for: "sup-promise-kind", "Supplier response" }
                                select {
                                    id: "sup-promise-kind",
                                    class: "sup-search-input",
                                    value: "{kind_now}",
                                    disabled: saving,
                                    onchange: move |evt| kind.set(evt.value()),
                                    option { value: "confirmed", "Confirms quantities" }
                                    option { value: "withdrawn", "Withdraws confirmation" }
                                }
                            }
                            div { class: "sup-form-field",
                                label { class: "sup-search-label", r#for: "sup-promise-confirmation", "Supplier confirmation date" }
                                input {
                                    id: "sup-promise-confirmation",
                                    class: "sup-search-input",
                                    r#type: "date",
                                    value: "{confirmation_now}",
                                    disabled: saving,
                                    oninput: move |evt| confirmation_date.set(evt.value()),
                                }
                            }
                            div { class: "sup-form-field",
                                label { class: "sup-search-label", r#for: "sup-promise-reference", "Supplier reference" }
                                input {
                                    id: "sup-promise-reference",
                                    class: "sup-search-input",
                                    r#type: "text",
                                    value: "{reference_now}",
                                    disabled: saving,
                                    placeholder: "Supplier reference for this confirmation",
                                    oninput: move |evt| supplier_reference.set(evt.value()),
                                }
                            }
                            div { class: "sup-form-field",
                                label { class: "sup-search-label", r#for: "sup-promise-evidence", "Supplier evidence" }
                                textarea {
                                    id: "sup-promise-evidence",
                                    class: "sup-search-input",
                                    rows: "3",
                                    value: "{evidence_now}",
                                    disabled: saving,
                                    placeholder: "What did the supplier confirm, and how was it received?",
                                    oninput: move |evt| evidence.set(evt.value()),
                                }
                            }
                            if kind_now.trim() == "confirmed" {
                                h3 { class: "sup-h3", "Promised quantities" }
                                p { class: "sup-muted", "Leave a quantity blank for lines the supplier did not confirm." }
                                for (index, line) in detail.lines.iter().enumerate() {
                                    {
                                        let label = promise_line_label(line);
                                        let unconfirmed = plain_milli(line.unconfirmed_milli);
                                        let qty = qtys_now.get(index).cloned().unwrap_or_default();
                                        let promised = dates_now.get(index).cloned().unwrap_or_default();
                                        rsx! {
                                            div { class: "sup-line-row sup-promise-line", key: "{line.id}",
                                                span { class: "sup-search-label", "{label} · unconfirmed {unconfirmed}" }
                                                input {
                                                    class: "sup-search-input",
                                                    r#type: "text",
                                                    inputmode: "decimal",
                                                    value: "{qty}",
                                                    disabled: saving,
                                                    placeholder: "Quantity",
                                                    aria_label: "Promised quantity for {label}",
                                                    oninput: move |evt| {
                                                        let mut next = qtys.read().clone();
                                                        while next.len() <= index {
                                                            next.push(String::new());
                                                        }
                                                        next[index] = evt.value();
                                                        qtys.set(next);
                                                    },
                                                }
                                                input {
                                                    class: "sup-search-input",
                                                    r#type: "date",
                                                    value: "{promised}",
                                                    disabled: saving,
                                                    aria_label: "Promised date for {label}",
                                                    oninput: move |evt| {
                                                        let mut next = dates.read().clone();
                                                        while next.len() <= index {
                                                            next.push(String::new());
                                                        }
                                                        next[index] = evt.value();
                                                        dates.set(next);
                                                    },
                                                }
                                            }
                                        }
                                    }
                                }
                            } else {
                                p { class: "sup-muted", "A withdrawal records no promised quantities." }
                            }
                            div { class: "sup-actions",
                                button {
                                    class: "sup-btn",
                                    disabled: saving,
                                    onclick: move |_| submit.call(()),
                                    if saving { "Recording…" } else { "Record supplier promise" }
                                }
                            }
                            if !problems_now.is_empty() {
                                div { class: "sup-problems", role: "alert",
                                    for problem in problems_now.clone() {
                                        p { class: "sup-error", "{problem}" }
                                    }
                                }
                            }
                            if saving {
                                p { class: "sup-muted", "Recording the supplier promise…" }
                            }
                            if let Some(error) = &record_error {
                                {fail_block(error, retry_made)}
                            }
                        }
                    },
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn StockCountList(port: Arc<dyn SupplyPort>, holding_slug: String) -> Element {
    let scope = scope_key(&holding_slug, &port, "stock-count-list");
    rsx! {
        StockCountListView { key: "{scope}", port: Port(port), holding_slug: holding_slug }
    }
}

#[component]
fn StockCountListView(port: Port, holding_slug: String) -> Element {
    stock_count_list_body(port.0, holding_slug)
}

fn stock_count_list_body(port: Arc<dyn SupplyPort>, holding_slug: String) -> Element {
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Stock counts", &holding_slug)}
            {StockCountJourney(port)}
        }
    }
}

#[allow(non_snake_case)]
pub fn StockCountRecord(port: Arc<dyn SupplyPort>, holding_slug: String, id: String) -> Element {
    StockCountRecordSection(port, holding_slug, id, "overview".to_owned())
}

#[allow(non_snake_case)]
pub fn StockCountRecordSection(
    port: Arc<dyn SupplyPort>,
    holding_slug: String,
    id: String,
    record_section: String,
) -> Element {
    let scope = scope_key(
        &holding_slug,
        &port,
        &format!("{id}\u{1f}{record_section}"),
    );
    rsx! {
        StockCountRecordSectionView { key: "{scope}", port: Port(port), holding_slug: holding_slug, id: id, record_section: record_section }
    }
}

#[component]
fn StockCountRecordSectionView(
    port: Port,
    holding_slug: String,
    id: String,
    record_section: String,
) -> Element {
    stock_count_record_section_body(port.0, holding_slug, id, record_section)
}

fn stock_count_record_section_body(
    port: Arc<dyn SupplyPort>,
    holding_slug: String,
    id: String,
    record_section: String,
) -> Element {
    let section = count_section(&record_section);
    let record_scope = scope_key(
        &holding_slug,
        &port,
        &format!("{id}\u{1f}{record_section}"),
    );
    let first = port.clone();
    let want = id.clone();
    let tag = record_scope.clone();
    let fetch = section.is_some();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        let tag = tag.clone();
        async move {
            let out = if fetch {
                p.get_stock_count_detail(&want).await
            } else {
                Ok(None)
            };
            (tag, out)
        }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let on_transitioned = Callback::new(move |_: String| {
        let mut r = record;
        r.restart();
    });
    let inner = match section {
        None => not_found("Stock count section not found"),
        Some(_) => match scoped_view((*got).as_ref(), &record_scope) {
            View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
            View::Fail(error) => fail_block(error, retry),
            View::Ready(Some(detail)) => rsx! {
                {count_record_sections(port.clone(), detail.clone(), on_transitioned)}
            },
            View::Ready(None) => not_found("Stock count not found"),
        },
    };
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Stock count", &holding_slug)}
            section { class: "sup-card", aria_label: "Stock count record",
                {inner}
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn BillRecord(port: Arc<dyn SupplyPort>, holding_slug: String, id: String) -> Element {
    let scope = scope_key(&holding_slug, &port, &id);
    rsx! {
        BillRecordView { key: "{scope}", port: Port(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn BillRecordView(port: Port, holding_slug: String, id: String) -> Element {
    bill_record_body(port.0, holding_slug, id)
}

fn bill_record_body(port: Arc<dyn SupplyPort>, holding_slug: String, id: String) -> Element {
    let mut held = use_signal(|| (port.clone(), id.clone()));
    let held_now = held.read().clone();
    if held_now.1 != id || !Arc::ptr_eq(&held_now.0, &port) {
        held.set((port.clone(), id.clone()));
    }
    let record = use_resource(move || {
        async move {
            let (p, want) = held.read().clone();
            let out = p.get_bill_detail(&want).await;
            (want, out)
        }
    });
    let want = held.read().clone().1;
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let on_decided = Callback::new(move |_: String| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Supplier bill", &holding_slug)}
            section { class: "sup-card", aria_label: "Supplier bill record",
                match scoped_view((*got).as_ref(), &want) {
                    View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! {
                        {bill_detail(&detail.bill)}
                        BillDecisionJourneyView { port: Port(port.clone()), detail: detail.clone(), on_decided }
                    },
                    View::Ready(None) => not_found("Bill not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn TransferList(port: Arc<dyn SupplyPort>, holding_slug: String) -> Element {
    let scope = scope_key(&holding_slug, &port, "transfer-list");
    rsx! {
        TransferListView { key: "{scope}", port: Port(port), holding_slug: holding_slug }
    }
}

#[component]
fn TransferListView(port: Port, holding_slug: String) -> Element {
    transfer_list_body(port.0, holding_slug)
}

fn transfer_list_body(port: Arc<dyn SupplyPort>, holding_slug: String) -> Element {
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Warehouse transfers", &holding_slug)}
            {TransferJourney(port)}
        }
    }
}

#[allow(non_snake_case)]
pub fn TransferRecord(port: Arc<dyn SupplyPort>, holding_slug: String, id: String) -> Element {
    let scope = scope_key(&holding_slug, &port, &id);
    rsx! {
        TransferRecordView { key: "{scope}", port: Port(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn TransferRecordView(port: Port, holding_slug: String, id: String) -> Element {
    transfer_record_body(port.0, holding_slug, id)
}

fn transfer_record_body(port: Arc<dyn SupplyPort>, holding_slug: String, id: String) -> Element {
    let mut held = use_signal(|| (port.clone(), id.clone()));
    let held_now = held.read().clone();
    if held_now.1 != id || !Arc::ptr_eq(&held_now.0, &port) {
        held.set((port.clone(), id.clone()));
    }
    let record = use_resource(move || {
        async move {
            let (p, want) = held.read().clone();
            let out = p.get_transfer(&want).await;
            (want, out)
        }
    });
    let want = held.read().clone().1;
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let on_transitioned = Callback::new(move |_: String| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Warehouse transfer", &holding_slug)}
            section { class: "sup-card", aria_label: "Warehouse transfer record",
                match scoped_view((*got).as_ref(), &want) {
                    View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(transfer)) => rsx! {
                        {transfer_detail_view(transfer)}
                        TransferTransitionJourneyView { port: Port(port.clone()), detail: transfer.clone(), on_transitioned }
                    },
                    View::Ready(None) => not_found("Warehouse transfer not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn StockPositionRecord(
    port: Arc<dyn SupplyPort>,
    holding_slug: String,
    warehouse_id: String,
    product_id: String,
) -> Element {
    let scope = scope_key(&holding_slug, &port, &format!("{warehouse_id}\u{1f}{product_id}"));
    rsx! {
        StockPositionRecordView { key: "{scope}", port: Port(port), holding_slug: holding_slug, warehouse_id: warehouse_id, product_id: product_id }
    }
}

#[component]
fn StockPositionRecordView(
    port: Port,
    holding_slug: String,
    warehouse_id: String,
    product_id: String,
) -> Element {
    stock_position_record_body(port.0, holding_slug, warehouse_id, product_id)
}

fn stock_position_record_body(
    port: Arc<dyn SupplyPort>,
    holding_slug: String,
    warehouse_id: String,
    product_id: String,
) -> Element {
    let mut held = use_signal(|| (port.clone(), (warehouse_id.clone(), product_id.clone())));
    let held_now = held.read().clone();
    if held_now.1.0 != warehouse_id || held_now.1.1 != product_id || !Arc::ptr_eq(&held_now.0, &port) {
        held.set((port.clone(), (warehouse_id.clone(), product_id.clone())));
    }
    let record = use_resource(move || {
        async move {
            let (p, want) = held.read().clone();
            let out = p.get_availability_detail(&want.0, &want.1).await;
            (format!("{}\u{1f}{}", want.0, want.1), out)
        }
    });
    let want_pair = held.read().clone().1;
    let want = format!("{}\u{1f}{}", want_pair.0, want_pair.1);
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Stock position", &holding_slug)}
            section { class: "sup-card", aria_label: "Stock position record",
                match scoped_view((*got).as_ref(), &want) {
                    View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(item)) => rsx! { {stock_detail_view(item)} },
                    View::Ready(None) => not_found("Stock position not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn MovementRecord(port: Arc<dyn SupplyPort>, holding_slug: String, id: String) -> Element {
    let scope = scope_key(&holding_slug, &port, &id);
    rsx! {
        MovementRecordView { key: "{scope}", port: Port(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn MovementRecordView(port: Port, holding_slug: String, id: String) -> Element {
    movement_record_body(port.0, holding_slug, id)
}

fn movement_record_body(port: Arc<dyn SupplyPort>, holding_slug: String, id: String) -> Element {
    let mut held = use_signal(|| (port.clone(), id.clone()));
    let held_now = held.read().clone();
    if held_now.1 != id || !Arc::ptr_eq(&held_now.0, &port) {
        held.set((port.clone(), id.clone()));
    }
    let record = use_resource(move || {
        async move {
            let (p, want) = held.read().clone();
            let out = p.get_movement(&want).await;
            (want, out)
        }
    });
    let want = held.read().clone().1;
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Inventory movement", &holding_slug)}
            section { class: "sup-card", aria_label: "Inventory movement record",
                match scoped_view((*got).as_ref(), &want) {
                    View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(item)) => rsx! { {movement_detail_view(item)} },
                    View::Ready(None) => not_found("Inventory movement not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn InventoryLotRecord(port: Arc<dyn SupplyPort>, holding_slug: String, id: String) -> Element {
    let scope = scope_key(&holding_slug, &port, &id);
    rsx! {
        InventoryLotRecordView { key: "{scope}", port: Port(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn InventoryLotRecordView(port: Port, holding_slug: String, id: String) -> Element {
    inventory_lot_record_body(port.0, holding_slug, id)
}

fn inventory_lot_record_body(port: Arc<dyn SupplyPort>, holding_slug: String, id: String) -> Element {
    let mut held = use_signal(|| (port.clone(), id.clone()));
    let held_now = held.read().clone();
    if held_now.1 != id || !Arc::ptr_eq(&held_now.0, &port) {
        held.set((port.clone(), id.clone()));
    }
    let record = use_resource(move || {
        async move {
            let (p, want) = held.read().clone();
            let out = p.list_stock_register().await;
            (want, out)
        }
    });
    let want = held.read().clone().1;
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Inventory lot", &holding_slug)}
            section { class: "sup-card", aria_label: "Inventory lot record",
                h2 { class: "sup-h2", "Inventory lot {id}" }
                match scoped_view((*got).as_ref(), &want) {
                    View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(register) => {
                        match register_lot_by_id(register, &want) {
                            Some(lot) => {
                                let siblings = register_lots_for(
                                    register,
                                    &lot.warehouse_id,
                                    &lot.product_id,
                                )
                                .into_iter()
                                .filter(|other| other.id != lot.id)
                                .collect::<Vec<StockRegisterLot>>();
                                let counts = register_counts_for(register, &lot.warehouse_id);
                                let currency = register.currency.clone();
                                rsx! {
                                    {lot_detail_view(lot, &currency)}
                                    h3 { class: "sup-h3", "Other lots for this stock position" }
                                    if siblings.is_empty() {
                                        p { class: "sup-muted", "No other lots for this stock position." }
                                    }
                                    div { class: "sup-rows",
                                        for sibling in siblings.clone() {
                                            {
                                                let row = register_lot_row(&sibling);
                                                rsx! {
                                                    div {
                                                        key: "{row.id}",
                                                        class: "sup-row",
                                                        span {
                                                            span { class: "sup-row-title", "{row.title}" }
                                                            span { class: "sup-row-sub", "{row.sub}" }
                                                        }
                                                        span { class: "sup-row-tag", "{row.tag}" }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    h3 { class: "sup-h3", "Counts at this warehouse" }
                                    if counts.is_empty() {
                                        p { class: "sup-muted", "No counts recorded at this warehouse." }
                                    }
                                    div { class: "sup-rows",
                                        for count in counts.clone() {
                                            {
                                                let row = register_count_row(&count, &currency);
                                                rsx! {
                                                    div {
                                                        key: "{row.id}",
                                                        class: "sup-row",
                                                        span {
                                                            span { class: "sup-row-title", "{row.title}" }
                                                            span { class: "sup-row-sub", "{row.sub}" }
                                                        }
                                                        span { class: "sup-row-tag", "{row.tag}" }
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            },
                            None => not_found("Inventory lot not found"),
                        }
                    }
                }
            }
        }
    }
}

fn transit_record_sections(
    port: Arc<dyn SupplyPort>,
    detail: TransitDetail,
    on_acted: Callback<String>,
) -> Element {
    let pending = transit_pending_losses(&detail);
    rsx! {
        {transit_detail_view(&detail.transit)}
        h3 { class: "sup-h3", "Transport lines" }
        {transit_lines_view(&detail)}
        h3 { class: "sup-h3", "Lots and serials" }
        {transit_lots_view(&detail)}
        h3 { class: "sup-h3", "Events" }
        {transit_events_view(&detail)}
        TransitDispatchJourneyView { port: Port(port.clone()), detail: detail.clone(), on_acted: on_acted.clone() }
        TransitCancelJourneyView { port: Port(port.clone()), detail: detail.clone(), on_acted: on_acted.clone() }
        TransitReceiveJourneyView { port: Port(port.clone()), detail: detail.clone(), on_acted: on_acted.clone() }
        for event in pending.clone() {
            div { key: "{event.id}",
                TransitLossDecideJourneyView { port: Port(port.clone()), detail: detail.clone(), event: event.clone(), on_acted: on_acted.clone() }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn TransitJourney(port: Arc<dyn SupplyPort>) -> Element {
    let scope = scope_key("", &port, "transit-journey");
    rsx! {
        TransitJourneyScopedView { key: "{scope}", port: Port(port) }
    }
}

#[component]
fn TransitJourneyScopedView(port: Port) -> Element {
    transit_journey_body(port.0)
}

fn transit_journey_body(port: Arc<dyn SupplyPort>) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_transits().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            let out = match &want {
                Some(id) => p.get_transit_detail(id).await,
                None => Ok(None),
            };
            (want.unwrap_or_default(), out)
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (transit_rows(page), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let got_record = record.read();
    let record_scope = want.clone().unwrap_or_default();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let on_acted = Callback::new(move |_: String| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
    });
    rsx! {
        section { class: "sup-card", aria_label: "Stock in transit",
            h2 { class: "sup-h2", "Stock in transit" }
            p { class: "sup-muted", "Approved transport, source dispatch, partial receiving and independently reviewed discrepancies. Goods remain in company inventory while in transit." }
            if waiting {
                p { class: "sup-muted", "Loading…" }
            }
            if let Some(error) = &list_error {
                {fail_block(error, retry_list)}
            }
            if !waiting && list_error.is_none() && rows.is_empty() {
                div { class: "sup-empty",
                    p { class: "sup-empty-title", "No staged transport records yet" }
                    p { class: "sup-muted", "Transport records will appear here as soon as a transit transfer is posted." }
                }
            }
            div { class: "sup-rows",
                for row in rows.clone() {
                    button {
                        key: "{row.id}",
                        class: if want.as_ref() == Some(&row.id) { "sup-row sup-row-active" } else { "sup-row" },
                        aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                        onclick: move |_| picked.set(Some(row.id.clone())),
                        span {
                            span { class: "sup-row-title", "{row.title}" }
                            span { class: "sup-row-sub", "{row.sub}" }
                        }
                        span { class: "sup-row-tag", "{row.tag}" }
                    }
                }
            }
        }
        if let Some(id) = &want {
            section { class: "sup-card", aria_label: "Transport record",
                h2 { class: "sup-h2", "Transport {id}" }
                match scoped_view((*got_record).as_ref(), &record_scope) {
                    View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_record),
                    View::Ready(Some(detail)) => rsx! {
                        {transit_record_sections(port.clone(), detail.clone(), on_acted)}
                    },
                    View::Ready(None) => not_found("Transport record not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn TransitList(port: Arc<dyn SupplyPort>, holding_slug: String) -> Element {
    let scope = scope_key(&holding_slug, &port, "transit-list");
    rsx! {
        TransitListView { key: "{scope}", port: Port(port), holding_slug: holding_slug }
    }
}

#[component]
fn TransitListView(port: Port, holding_slug: String) -> Element {
    transit_list_body(port.0, holding_slug)
}

fn transit_list_body(port: Arc<dyn SupplyPort>, holding_slug: String) -> Element {
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Stock in transit", &holding_slug)}
            {TransitJourney(port)}
        }
    }
}

#[allow(non_snake_case)]
pub fn TransitRecord(port: Arc<dyn SupplyPort>, holding_slug: String, id: String) -> Element {
    let scope = scope_key(&holding_slug, &port, &id);
    rsx! {
        TransitRecordView { key: "{scope}", port: Port(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn TransitRecordView(port: Port, holding_slug: String, id: String) -> Element {
    transit_record_body(port.0, holding_slug, id)
}

fn transit_record_body(port: Arc<dyn SupplyPort>, holding_slug: String, id: String) -> Element {
    let mut held = use_signal(|| (port.clone(), id.clone()));
    let held_now = held.read().clone();
    if held_now.1 != id || !Arc::ptr_eq(&held_now.0, &port) {
        held.set((port.clone(), id.clone()));
    }
    let record = use_resource(move || {
        async move {
            let (p, want) = held.read().clone();
            let out = p.get_transit_detail(&want).await;
            (want, out)
        }
    });
    let want = held.read().clone().1;
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let on_acted = Callback::new(move |_: String| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Transport", &holding_slug)}
            section { class: "sup-card", aria_label: "Transport record",
                match scoped_view((*got).as_ref(), &want) {
                    View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! {
                        {transit_record_sections(port.clone(), detail.clone(), on_acted)}
                    },
                    View::Ready(None) => not_found("Transport record not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PurchaseOrderTransitionJourney(
    port: Arc<dyn SupplyPort>,
    detail: PurchaseOrderDetail,
    on_transitioned: Callback<String>,
) -> Element {
    let scope = scope_key("", &port, &format!("purchase-order-transition\u{1f}{}", detail.id));
    rsx! {
        PurchaseOrderTransitionJourneyScopedView { key: "{scope}", port: Port(port), detail: detail, on_transitioned: on_transitioned }
    }
}

#[component]
fn PurchaseOrderTransitionJourneyScopedView(port: Port, detail: PurchaseOrderDetail, on_transitioned: Callback<String>) -> Element {
    purchase_order_transition_journey_body(port.0, detail, on_transitioned)
}

fn purchase_order_transition_journey_body(
    port: Arc<dyn SupplyPort>,
    detail: PurchaseOrderDetail,
    on_transitioned: Callback<String>,
) -> Element {
    let mut draft = use_signal(|| None::<(String, PurchaseOrderTransitionInput, String)>);
    let second = port.clone();
    let made = use_resource(move || {
        let p = second.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((order_id, input, key)) => {
                    p.transition_purchase_order(&order_id, &input, &key).await.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut announced = use_signal(|| None::<String>);
    let mut refreshed = use_signal(|| None::<String>);
    let mut action = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let order_id_now = detail.id.clone();
    let options_now = po_actions(&detail.state);
    let action_raw = action.read().clone();
    let effective_action = if options_now.iter().any(|(value, _)| value == &action_raw) {
        action_raw.clone()
    } else {
        options_now.first().map(|(value, _)| value.clone()).unwrap_or_default()
    };
    let got_made = made.read();
    let held_now = draft.read().clone();
    let held_for_order = held_now.as_ref().map(|(id, _, _)| id.clone()) == Some(order_id_now.clone());
    let decided = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt)) if held_for_order => {
            let held_ok = matches!(&held_now, Some((id, input, _)) if *id == order_id_now && next_po_status(&input.action) == Some(receipt.state.as_str()));
            if held_ok && receipt.version == detail.version + 1 {
                Some(receipt.clone())
            } else {
                None
            }
        }
        _ => None,
    };
    let act_error = if held_for_order {
        match view((*got_made).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        }
    } else {
        None
    };
    let saving = held_for_order && (*got_made).is_none() && decided.is_none();
    let replay_held = held_for_order && act_error.as_ref().is_some_and(retryable);
    use_effect(move || {
        let got = made.read();
        match view((*got).as_ref()) {
            View::Ready(Some(receipt)) => {
                let tag = format!("{}:{}:{}", receipt.id, receipt.version, receipt.state);
                if announced.read().as_deref() != Some(tag.as_str()) {
                    announced.set(Some(tag));
                    on_transitioned.call(receipt.id.clone());
                }
            }
            View::Fail(error) if po_transition_stale(error) => {
                let held = draft.read().clone();
                if let Some((id, _, key)) = held {
                    let tag = format!("{id}:{key}");
                    if refreshed.read().as_deref() != Some(tag.as_str()) {
                        refreshed.set(Some(tag));
                        draft.set(None);
                        problems.set(Vec::new());
                        on_transitioned.call(id);
                    }
                }
            }
            _ => {}
        }
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let detail_now = detail.clone();
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving {
            return;
        }
        if !po_ready(&detail_now) {
            problems.set(vec!["Refresh the purchase order before continuing.".to_owned()]);
            return;
        }
        let options = po_actions(&detail_now.state);
        let raw_action = action.read().clone();
        let chosen = if options.iter().any(|(value, _)| value == &raw_action) {
            raw_action
        } else {
            options.first().map(|(value, _)| value.clone()).unwrap_or_default()
        };
        let input = po_transition_input(&chosen, detail_now.version, &reason.read().clone());
        let found = po_transition_problems(
            &input.action,
            &detail_now,
            input.reason.as_deref().unwrap_or_default(),
        );
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        problems.set(Vec::new());
        if let Some((held_id, held_input, _)) = &draft.read().clone() {
            if *held_id == detail_now.id && *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_po_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((detail_now.id.clone(), input, key)));
    });
    let reason_now = reason.read().clone();
    let problems_now = problems.read().clone();
    let discount_hint = detail.discount_approval_required
        && effective_action == "approve";
    rsx! {
        div {
            h3 { class: "sup-h3", "Review purchase order" }
            if let Some(receipt) = &decided {
                div { class: "sup-created", role: "status",
                    p { "Purchase order recorded — {receipt.state} (version {receipt.version})." }
                }
            } else if options_now.is_empty() {
                p { class: "sup-muted", "This purchase order is finished and cannot change state." }
            } else {
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-po-action", "Action" }
                    select {
                        id: "sup-po-action",
                        class: "sup-search-input",
                        value: "{effective_action}",
                        disabled: saving,
                        onchange: move |evt| action.set(evt.value()),
                        for (value, label) in options_now.clone() {
                            option { key: "{value}", value: "{value}", "{label}" }
                        }
                    }
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-po-reason", "Reason" }
                    textarea {
                        id: "sup-po-reason",
                        class: "sup-search-input",
                        rows: "3",
                        value: "{reason_now}",
                        disabled: saving,
                        placeholder: "Why is this action being recorded?",
                        oninput: move |evt| reason.set(evt.value()),
                    }
                }
                if discount_hint {
                    p { class: "sup-muted", "This order carries a discount approval. Record why approval is justified (at least 5 characters)." }
                }
                div { class: "sup-actions",
                    button {
                        class: "sup-btn",
                        disabled: saving,
                        onclick: move |_| submit.call(()),
                        if saving { "Recording…" } else { "Record action" }
                    }
                }
                if !problems_now.is_empty() {
                    div { class: "sup-problems", role: "alert",
                        for problem in problems_now.clone() {
                            p { class: "sup-error", "{problem}" }
                        }
                    }
                }
                if saving {
                    p { class: "sup-muted", "Recording your action…" }
                }
                if let Some(error) = &act_error {
                    {fail_block(error, retry_made)}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn GoodsReceiptJourney(
    port: Arc<dyn SupplyPort>,
    order_id: String,
    on_received: Callback<String>,
) -> Element {
    let scope = scope_key("", &port, &order_id);
    rsx! {
        GoodsReceiptJourneyScopedView { key: "{scope}", port: Port(port), order_id: order_id, on_received: on_received }
    }
}

#[component]
fn GoodsReceiptJourneyScopedView(port: Port, order_id: String, on_received: Callback<String>) -> Element {
    goods_receipt_journey_body(port.0, order_id, on_received)
}

fn goods_receipt_journey_body(
    port: Arc<dyn SupplyPort>,
    order_id: String,
    on_received: Callback<String>,
) -> Element {
    let first = port.clone();
    let want = order_id.clone();
    let source_rs = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_receipt_source(&want).await }
    });
    let mut held = use_signal(|| None::<(String, ReceiptInput, String)>);
    let second = port.clone();
    let made = use_resource(move || {
        let p = second.clone();
        async move {
            match held.read().clone() {
                Some((id, input, key)) => {
                    p.receive_purchase_order(&id, &input, &key).await.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut announced = use_signal(|| None::<String>);
    let mut seeded = use_signal(|| None::<String>);
    let mut date = use_signal(String::new);
    let mut form_lines = use_signal(Vec::<ReceiptLineDraft>::new);
    use_effect(move || {
        let got = source_rs.read();
        if let View::Ready(Some(source)) = view((*got).as_ref()) {
            let tag = format!("{}:{}", source.order.id, source.order.version);
            if seeded.read().as_deref() != Some(tag.as_str()) {
                seeded.set(Some(tag));
                form_lines.set(receipt_seed_drafts(source));
            }
        }
    });
    let got_source = source_rs.read();
    let source_now = match view((*got_source).as_ref()) {
        View::Ready(Some(source)) => Some(source.clone()),
        _ => None,
    };
    let retry_source = Callback::new(move |_: ()| {
        let mut r = source_rs;
        r.restart();
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let got_made = made.read();
    let held_now = held.read().clone();
    let held_for_order = held_now.as_ref().map(|(id, _, _)| id.clone()) == Some(order_id.clone());
    let want_version = source_now.as_ref().map(|source| source.order.version);
    let decided = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt))
            if held_for_order
                && receipt.order_id == order_id
                && Some(receipt.version) == want_version.map(|version| version + 1) =>
        {
            Some(receipt.clone())
        }
        _ => None,
    };
    let act_error = if held_for_order {
        match view((*got_made).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        }
    } else {
        None
    };
    let act_error_plain = act_error.clone();
    let saving = held_for_order && (*got_made).is_none() && decided.is_none();
    let replay_held = receipt_replay_held(
        held_now.as_ref().map(|(id, _, _)| id.as_str()),
        &order_id,
        act_error_plain.as_ref(),
    );
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            let tag = format!("{}:{}:{}", receipt.order_id, receipt.version, receipt.fulfillment_id);
            if announced.read().as_deref() != Some(tag.as_str()) {
                announced.set(Some(tag));
                on_received.call(receipt.order_id.clone());
            }
        }
    });
    let source_submit = source_now.clone();
    let order_submit = order_id.clone();
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving {
            return;
        }
        let Some(source) = &source_submit else {
            problems.set(vec![
                "Wait for the purchase order receipt lines to load.".to_owned(),
            ]);
            return;
        };
        let drafts = form_lines.read().clone();
        let found = receipt_problems(source, &date.read().clone(), &drafts);
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        let input = receipt_input(source, &date.read().clone(), &drafts);
        problems.set(Vec::new());
        if let Some((held_id, held_input, _)) = &held.read().clone() {
            if *held_id == order_submit && *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_receipt_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        held.set(Some((order_submit.clone(), input, key)));
    });
    let date_now = date.read().clone();
    let drafts_now = form_lines.read().clone();
    let problems_now = problems.read().clone();
    rsx! {
        div {
            h3 { class: "sup-h3", "Receive goods" }
            match view((*got_source).as_ref()) {
                View::Wait => rsx! { p { class: "sup-muted", "Loading receipt lines…" } },
                View::Fail(error) => fail_block(error, retry_source),
                View::Ready(None) => not_found("Purchase order not found"),
                View::Ready(Some(source)) => {
                    let source = source.clone();
                    if let Some(receipt) = &decided {
                        rsx! {
                            div { class: "sup-created", role: "status",
                                p { "Goods received — {receipt.state} (version {receipt.version}). Fulfillment {receipt.fulfillment_id}, total {money(receipt.total_value_minor, &source.order.currency)}." }
                            }
                        }
                    } else if !receipt_ready(&source) {
                        rsx! {
                            p { class: "sup-muted", "This purchase order cannot receive goods from its current status." }
                        }
                    } else {
                        rsx! {
                            div { class: "sup-form-field",
                                label { class: "sup-search-label", r#for: "sup-receipt-date", "Receipt date" }
                                input {
                                    id: "sup-receipt-date",
                                    class: "sup-search-input",
                                    r#type: "text",
                                    value: "{date_now}",
                                    disabled: saving,
                                    placeholder: "YYYY-MM-DD",
                                    oninput: move |evt| date.set(evt.value()),
                                }
                            }
                            for (li, draft) in drafts_now.iter().enumerate() {
                                {
                                    let line = source.lines.iter().find(|item| item.id == draft.line_id);
                                    let title = line.map(|item| {
                                        if item.description.trim().is_empty() {
                                            if item.sku.trim().is_empty() { item.product_id.clone() } else { item.sku.clone() }
                                        } else {
                                            item.description.clone()
                                        }
                                    }).unwrap_or_else(|| draft.line_id.clone());
                                    let owed = line.map(|item| format!(
                                        "Ordered {} · Received {} · Still owed {}",
                                        qty_text(item.quantity_milli, &item.unit),
                                        qty_text(item.fulfilled_milli, &item.unit),
                                        qty_text(item.remaining_milli, &item.unit),
                                    )).unwrap_or_default();
                                    let tracking = line.map(|item| item.tracking_mode.clone()).unwrap_or_default();
                                    let existing = line.map(|item| {
                                        item.lots.iter().take(5).filter_map(|lot| {
                                            lot.lot_code.clone().filter(|value| !value.trim().is_empty())
                                                .or_else(|| lot.serial_number.clone())
                                        }).collect::<Vec<String>>().join(", ")
                                    }).unwrap_or_default();
                                    rsx! {
                                        div { class: "sup-card",
                                            p { class: "sup-row-title", "{title}" }
                                            p { class: "sup-row-sub", "{owed}" }
                                            if !existing.is_empty() {
                                                p { class: "sup-row-sub", "Existing lots or serials: {existing}" }
                                            }
                                            div { class: "sup-form-field",
                                                label { class: "sup-search-label", r#for: "sup-receipt-qty-{li}", "Quantity to receive" }
                                                input {
                                                    id: "sup-receipt-qty-{li}",
                                                    class: "sup-search-input",
                                                    r#type: "text",
                                                    value: "{draft.quantity}",
                                                    disabled: saving,
                                                    placeholder: "0",
                                                    oninput: move |evt| {
                                                        let mut next = form_lines.read().clone();
                                                        if let Some(slot) = next.get_mut(li) {
                                                            slot.quantity = evt.value();
                                                        }
                                                        form_lines.set(next);
                                                    },
                                                }
                                            }
                                            if tracking == "lot" || tracking == "serial" {
                                                for (ai, allocation) in draft.allocations.iter().enumerate() {
                                                    div { class: "sup-form-field",
                                                        label { class: "sup-search-label", r#for: "sup-receipt-id-{li}-{ai}",
                                                            if tracking == "serial" { "Serial number" } else { "Lot code" }
                                                        }
                                                        input {
                                                            id: "sup-receipt-id-{li}-{ai}",
                                                            class: "sup-search-input",
                                                            r#type: "text",
                                                            value: "{allocation.identity}",
                                                            disabled: saving,
                                                            placeholder: if tracking == "serial" { "Serial number" } else { "Lot code" },
                                                            oninput: move |evt| {
                                                                let mut next = form_lines.read().clone();
                                                                if let Some(slot) = next.get_mut(li).and_then(|line| line.allocations.get_mut(ai)) {
                                                                    slot.identity = evt.value();
                                                                }
                                                                form_lines.set(next);
                                                            },
                                                        }
                                                        label { class: "sup-search-label", r#for: "sup-receipt-aqty-{li}-{ai}", "Allocation quantity" }
                                                        input {
                                                            id: "sup-receipt-aqty-{li}-{ai}",
                                                            class: "sup-search-input",
                                                            r#type: "text",
                                                            value: "{allocation.quantity}",
                                                            disabled: saving,
                                                            placeholder: "0",
                                                            oninput: move |evt| {
                                                                let mut next = form_lines.read().clone();
                                                                if let Some(slot) = next.get_mut(li).and_then(|line| line.allocations.get_mut(ai)) {
                                                                    slot.quantity = evt.value();
                                                                }
                                                                form_lines.set(next);
                                                            },
                                                        }
                                                        label { class: "sup-search-label", r#for: "sup-receipt-disp-{li}-{ai}", "Disposition" }
                                                        select {
                                                            id: "sup-receipt-disp-{li}-{ai}",
                                                            class: "sup-search-input",
                                                            value: "{allocation.disposition}",
                                                            disabled: saving,
                                                            onchange: move |evt| {
                                                                let mut next = form_lines.read().clone();
                                                                if let Some(slot) = next.get_mut(li).and_then(|line| line.allocations.get_mut(ai)) {
                                                                    slot.disposition = evt.value();
                                                                }
                                                                form_lines.set(next);
                                                            },
                                                            option { value: "available", "Available" }
                                                            option { value: "quarantine", "Quarantine" }
                                                        }
                                                        label { class: "sup-search-label", r#for: "sup-receipt-mfg-{li}-{ai}", "Manufactured date" }
                                                        input {
                                                            id: "sup-receipt-mfg-{li}-{ai}",
                                                            class: "sup-search-input",
                                                            r#type: "text",
                                                            value: "{allocation.manufactured_date}",
                                                            disabled: saving,
                                                            placeholder: "YYYY-MM-DD",
                                                            oninput: move |evt| {
                                                                let mut next = form_lines.read().clone();
                                                                if let Some(slot) = next.get_mut(li).and_then(|line| line.allocations.get_mut(ai)) {
                                                                    slot.manufactured_date = evt.value();
                                                                }
                                                                form_lines.set(next);
                                                            },
                                                        }
                                                        label { class: "sup-search-label", r#for: "sup-receipt-exp-{li}-{ai}", "Expiry date" }
                                                        input {
                                                            id: "sup-receipt-exp-{li}-{ai}",
                                                            class: "sup-search-input",
                                                            r#type: "text",
                                                            value: "{allocation.expiry_date}",
                                                            disabled: saving,
                                                            placeholder: "YYYY-MM-DD",
                                                            oninput: move |evt| {
                                                                let mut next = form_lines.read().clone();
                                                                if let Some(slot) = next.get_mut(li).and_then(|line| line.allocations.get_mut(ai)) {
                                                                    slot.expiry_date = evt.value();
                                                                }
                                                                form_lines.set(next);
                                                            },
                                                        }
                                                        if allocation.disposition == "quarantine" {
                                                            label { class: "sup-search-label", r#for: "sup-receipt-qreason-{li}-{ai}", "Quarantine reason" }
                                                            input {
                                                                id: "sup-receipt-qreason-{li}-{ai}",
                                                                class: "sup-search-input",
                                                                r#type: "text",
                                                                value: "{allocation.quarantine_reason}",
                                                                disabled: saving,
                                                                placeholder: "Why is this stock quarantined?",
                                                                oninput: move |evt| {
                                                                    let mut next = form_lines.read().clone();
                                                                    if let Some(slot) = next.get_mut(li).and_then(|line| line.allocations.get_mut(ai)) {
                                                                        slot.quarantine_reason = evt.value();
                                                                    }
                                                                    form_lines.set(next);
                                                                },
                                                            }
                                                            label { class: "sup-search-label", r#for: "sup-receipt-qdue-{li}-{ai}", "Review due date" }
                                                            input {
                                                                id: "sup-receipt-qdue-{li}-{ai}",
                                                                class: "sup-search-input",
                                                                r#type: "text",
                                                                value: "{allocation.quarantine_due_date}",
                                                                disabled: saving,
                                                                placeholder: "YYYY-MM-DD",
                                                                oninput: move |evt| {
                                                                    let mut next = form_lines.read().clone();
                                                                    if let Some(slot) = next.get_mut(li).and_then(|line| line.allocations.get_mut(ai)) {
                                                                        slot.quarantine_due_date = evt.value();
                                                                    }
                                                                    form_lines.set(next);
                                                                },
                                                            }
                                                        }
                                                        button {
                                                            class: "sup-btn sup-btn-ghost",
                                                            disabled: saving,
                                                            onclick: move |_| {
                                                                let mut next = form_lines.read().clone();
                                                                if let Some(line) = next.get_mut(li) {
                                                                    if ai < line.allocations.len() {
                                                                        line.allocations.remove(ai);
                                                                    }
                                                                }
                                                                form_lines.set(next);
                                                            },
                                                            "Remove allocation"
                                                        }
                                                    }
                                                }
                                                button {
                                                    class: "sup-btn sup-btn-ghost",
                                                    disabled: saving,
                                                    onclick: move |_| {
                                                        let mut next = form_lines.read().clone();
                                                        if let Some(line) = next.get_mut(li) {
                                                            line.allocations.push(ReceiptAllocationDraft {
                                                                quantity: if tracking == "serial" { "1".to_owned() } else { String::new() },
                                                                ..ReceiptAllocationDraft::empty()
                                                            });
                                                        }
                                                        form_lines.set(next);
                                                    },
                                                    "Add allocation"
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            div { class: "sup-actions",
                                button {
                                    class: "sup-btn",
                                    disabled: saving,
                                    onclick: move |_| submit.call(()),
                                    if saving { "Receiving…" } else { "Receive goods" }
                                }
                            }
                            if !problems_now.is_empty() {
                                div { class: "sup-problems", role: "alert",
                                    for problem in problems_now.clone() {
                                        p { class: "sup-error", "{problem}" }
                                    }
                                }
                            }
                            if saving {
                                p { class: "sup-muted", "Recording the goods receipt…" }
                            }
                            if let Some(error) = &act_error {
                                {fail_block(error, retry_made)}
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PurchaseOrderReviseJourney(
    port: Arc<dyn SupplyPort>,
    detail: PurchaseOrderDetail,
    on_saved: Callback<String>,
) -> Element {
    let scope = scope_key("", &port, &format!("purchase-order-revise\u{1f}{}", detail.id));
    rsx! {
        PurchaseOrderReviseJourneyScopedView { key: "{scope}", port: Port(port), detail: detail, on_saved: on_saved }
    }
}

#[component]
fn PurchaseOrderReviseJourneyScopedView(port: Port, detail: PurchaseOrderDetail, on_saved: Callback<String>) -> Element {
    purchase_order_revise_journey_body(port.0, detail, on_saved)
}

fn purchase_order_revise_journey_body(
    port: Arc<dyn SupplyPort>,
    detail: PurchaseOrderDetail,
    on_saved: Callback<String>,
) -> Element {
    if detail.state != "draft" {
        return rsx! {
            div {
                h3 { class: "sup-h3", "Edit purchase order" }
                p { class: "sup-muted", "This purchase order cannot be edited from its current status." }
            }
        };
    }
    let ready_now = detail.version >= 1;
    let order_id = detail.id.clone();
    let order_version = detail.version;
    let first = port.clone();
    let suppliers = use_resource(move || {
        let p = first.clone();
        async move { p.list_suppliers().await }
    });
    let second_port = port.clone();
    let products = use_resource(move || {
        let p = second_port.clone();
        async move { p.list_products().await }
    });
    let third_port = port.clone();
    let warehouses = use_resource(move || {
        let p = third_port.clone();
        async move { p.list_warehouses().await }
    });
    let mut draft = use_signal(|| None::<(PurchaseOrderSaveInput, String)>);
    let fourth_port = port.clone();
    let held_id = order_id.clone();
    let made = use_resource(move || {
        let p = fourth_port.clone();
        let want = held_id.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((input, key)) => {
                    p.save_purchase_order(Some(&want), &input, &key).await.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut announced = use_signal(|| None::<String>);
    let mut party = use_signal(|| detail.party_id.clone());
    let mut warehouse = use_signal(|| detail.warehouse_id.clone().unwrap_or_default());
    let mut order_date = use_signal(|| detail.order_date.clone());
    let mut due_date = use_signal(|| detail.due_date.clone());
    let mut note = use_signal(|| detail.note.clone());
    let mut form_lines = use_signal(|| po_save_seed_drafts(&detail));
    let suppliers_got = suppliers.read();
    let (supplier_items, suppliers_error) = match view((*suppliers_got).as_ref()) {
        View::Ready(page) => (page.items.clone(), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let products_got = products.read();
    let (product_items, products_error) = match view((*products_got).as_ref()) {
        View::Ready(page) => (page.items.clone(), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let warehouses_got = warehouses.read();
    let (warehouse_items, warehouses_error) = match view((*warehouses_got).as_ref()) {
        View::Ready(page) => (page.items.clone(), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let options_waiting = (*suppliers_got).is_none()
        || (*products_got).is_none()
        || (*warehouses_got).is_none();
    let options_error = suppliers_error
        .clone()
        .or_else(|| products_error.clone())
        .or_else(|| warehouses_error.clone());
    let supplier_options_now = po_save_supplier_options(&supplier_items);
    let warehouse_options_now = po_save_warehouse_options(&warehouse_items);
    let product_options_now = po_save_product_options(&product_items);
    let party_raw = party.read().clone();
    let party_effective = if supplier_options_now
        .iter()
        .any(|(value, _)| value == &party_raw)
    {
        party_raw.clone()
    } else {
        String::new()
    };
    let warehouse_raw = warehouse.read().clone();
    let warehouse_effective = if warehouse_options_now
        .iter()
        .any(|(value, _)| value == &warehouse_raw)
    {
        warehouse_raw.clone()
    } else {
        String::new()
    };
    let got_made = made.read();
    let saved = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt)) if receipt.version == order_version + 1 => {
            Some(receipt.clone())
        }
        _ => None,
    };
    let save_error = match view((*got_made).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving = draft.read().is_some() && (*got_made).is_none() && saved.is_none();
    let held_now = if draft.read().is_some() {
        Some(order_id.clone())
    } else {
        None
    };
    let replay_held = po_save_replay_held(held_now.as_deref(), &order_id, save_error.as_ref());
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            let tag = format!("{}:{}", receipt.id, receipt.version);
            if announced.read().as_deref() != Some(tag.as_str()) {
                announced.set(Some(tag));
                on_saved.call(receipt.id.clone());
            }
        }
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let retry_options = Callback::new(move |_: ()| {
        let mut s = suppliers;
        s.restart();
        let mut p = products;
        p.restart();
        let mut w = warehouses;
        w.restart();
    });
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving || !ready_now {
            return;
        }
        let suppliers_now = (*suppliers.read()).clone();
        let products_got_now = (*products.read()).clone();
        let warehouses_now = (*warehouses.read()).clone();
        let options_blocked = suppliers_now.is_none()
            || products_got_now.is_none()
            || warehouses_now.is_none()
            || matches!(view(suppliers_now.as_ref()), View::Fail(_))
            || matches!(view(products_got_now.as_ref()), View::Fail(_))
            || matches!(view(warehouses_now.as_ref()), View::Fail(_));
        if options_blocked {
            return;
        }
        let products_now = match view(products_got_now.as_ref()) {
            View::Ready(page) => page.items.clone(),
            _ => Vec::new(),
        };
        let input = po_save_input(
            &party.read().clone(),
            &warehouse.read().clone(),
            &order_date.read().clone(),
            &due_date.read().clone(),
            &note.read().clone(),
            &form_lines.read().clone(),
            Some(order_version),
        );
        let found = po_save_problems(
            &input.party_id,
            input.warehouse_id.as_deref().unwrap_or_default(),
            &input.order_date,
            &input.due_date,
            &input.note,
            &form_lines.read().clone(),
            &products_now,
            input.expected_version,
            true,
        );
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        problems.set(Vec::new());
        if let Some((held_input, _)) = &draft.read().clone() {
            if *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_po_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((input, key)));
    });
    let order_date_now = order_date.read().clone();
    let due_date_now = due_date.read().clone();
    let note_now = note.read().clone();
    let form_lines_now = form_lines.read().clone();
    let problems_now = problems.read().clone();
    rsx! {
        div {
            h3 { class: "sup-h3", "Edit purchase order" }
            if let Some(receipt) = &saved {
                div { class: "sup-created", role: "status",
                    p { "Purchase order saved — version {receipt.version}." }
                }
            } else {
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-po-edit-party", "Supplier" }
                    select {
                        id: "sup-po-edit-party",
                        class: "sup-search-input",
                        value: "{party_effective}",
                        disabled: saving || options_waiting || options_error.is_some(),
                        onchange: move |evt| party.set(evt.value()),
                        option { value: "", "Choose a supplier" }
                        for (value, label) in supplier_options_now.clone() {
                            option { key: "{value}", value: "{value}", "{label}" }
                        }
                    }
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-po-edit-warehouse", "Warehouse" }
                    select {
                        id: "sup-po-edit-warehouse",
                        class: "sup-search-input",
                        value: "{warehouse_effective}",
                        disabled: saving || options_waiting || options_error.is_some(),
                        onchange: move |evt| warehouse.set(evt.value()),
                        option { value: "", "Choose a warehouse" }
                        for (value, label) in warehouse_options_now.clone() {
                            option { key: "{value}", value: "{value}", "{label}" }
                        }
                    }
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-po-edit-order-date", "Order date" }
                    input {
                        id: "sup-po-edit-order-date",
                        class: "sup-search-input",
                        r#type: "text",
                        value: "{order_date_now}",
                        disabled: saving,
                        placeholder: "YYYY-MM-DD",
                        oninput: move |evt| order_date.set(evt.value()),
                    }
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-po-edit-due-date", "Due date" }
                    input {
                        id: "sup-po-edit-due-date",
                        class: "sup-search-input",
                        r#type: "text",
                        value: "{due_date_now}",
                        disabled: saving,
                        placeholder: "YYYY-MM-DD",
                        oninput: move |evt| due_date.set(evt.value()),
                    }
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-po-edit-note", "Note" }
                    textarea {
                        id: "sup-po-edit-note",
                        class: "sup-search-input",
                        rows: "3",
                        value: "{note_now}",
                        disabled: saving,
                        placeholder: "Anything the supplier should know",
                        oninput: move |evt| note.set(evt.value()),
                    }
                }
                for (index, line) in form_lines_now.iter().enumerate() {
                    {
                        let label = index + 1;
                        let effective_product = if product_options_now
                            .iter()
                            .any(|(value, _)| value == &line.product_id)
                        {
                            line.product_id.clone()
                        } else {
                            String::new()
                        };
                        rsx! {
                            div { class: "sup-form-field",
                                label { class: "sup-search-label", "Line {label}" }
                                select {
                                    class: "sup-search-input",
                                    value: "{effective_product}",
                                    disabled: saving || options_waiting || options_error.is_some(),
                                    aria_label: "Product",
                                    onchange: move |evt| {
                                        let mut next = form_lines.read().clone();
                                        next[index].product_id = evt.value();
                                        form_lines.set(next);
                                    },
                                    option { value: "", "Choose a product" }
                                    for (value, text) in product_options_now.clone() {
                                        option { key: "{value}", value: "{value}", "{text}" }
                                    }
                                }
                                input {
                                    class: "sup-search-input",
                                    r#type: "text",
                                    inputmode: "decimal",
                                    value: "{line.quantity}",
                                    disabled: saving,
                                    placeholder: "Quantity",
                                    aria_label: "Quantity",
                                    oninput: move |evt| {
                                        let mut next = form_lines.read().clone();
                                        next[index].quantity = evt.value();
                                        form_lines.set(next);
                                    },
                                }
                                input {
                                    class: "sup-search-input",
                                    r#type: "text",
                                    inputmode: "decimal",
                                    value: "{line.price}",
                                    disabled: saving,
                                    placeholder: "Price",
                                    aria_label: "Price",
                                    oninput: move |evt| {
                                        let mut next = form_lines.read().clone();
                                        next[index].price = evt.value();
                                        form_lines.set(next);
                                    },
                                }
                                input {
                                    class: "sup-search-input",
                                    r#type: "text",
                                    inputmode: "numeric",
                                    value: "{line.tax_bps}",
                                    disabled: saving,
                                    placeholder: "Tax bps",
                                    aria_label: "Tax bps",
                                    oninput: move |evt| {
                                        let mut next = form_lines.read().clone();
                                        next[index].tax_bps = evt.value();
                                        form_lines.set(next);
                                    },
                                }
                                if form_lines_now.len() > 1 {
                                    button {
                                        class: "sup-btn sup-btn-ghost",
                                        disabled: saving,
                                        aria_label: "Remove line",
                                        onclick: move |_| {
                                            let mut next = form_lines.read().clone();
                                            next.remove(index);
                                            form_lines.set(next);
                                        },
                                        "Remove"
                                    }
                                }
                            }
                        }
                    }
                }
                div { class: "sup-actions",
                    button {
                        class: "sup-btn sup-btn-ghost",
                        disabled: saving || form_lines_now.len() >= 20,
                        onclick: move |_| {
                            let mut next = form_lines.read().clone();
                            if next.len() < 20 {
                                next.push(PurchaseOrderSaveLineDraft::empty());
                                form_lines.set(next);
                            }
                        },
                        "Add product line"
                    }
                    button {
                        class: "sup-btn",
                        disabled: saving || options_waiting || options_error.is_some(),
                        onclick: move |_| submit.call(()),
                        if saving { "Saving…" } else { "Save purchase order" }
                    }
                }
                if options_waiting {
                    p { class: "sup-muted", "Loading suppliers, products and warehouses…" }
                }
                if let Some(error) = &options_error {
                    {fail_block(error, retry_options)}
                }
                if !problems_now.is_empty() {
                    div { class: "sup-problems", role: "alert",
                        for problem in problems_now.clone() {
                            p { class: "sup-error", "{problem}" }
                        }
                    }
                }
                if saving {
                    p { class: "sup-muted", "Saving your purchase order…" }
                }
                if let Some(error) = &save_error {
                    {fail_block(error, retry_made)}
                }
            }
        }
    }
}

#[component]
fn PurchaseOrderReviseJourneyView(
    port: Port,
    detail: PurchaseOrderDetail,
    on_saved: Callback<String>,
) -> Element {
    PurchaseOrderReviseJourney(port.0, detail, on_saved)
}

#[component]
fn PurchaseOrderTransitionJourneyView(
    port: Port,
    detail: PurchaseOrderDetail,
    on_saved: Callback<String>,
) -> Element {
    PurchaseOrderTransitionJourney(port.0, detail, on_saved)
}

#[component]
fn GoodsReceiptJourneyView(
    port: Port,
    order_id: String,
    on_received: Callback<String>,
) -> Element {
    GoodsReceiptJourney(port.0, order_id, on_received)
}

#[component]
fn RfqActJourneyView(
    port: Port,
    detail: RfqDetail,
    on_acted: Callback<String>,
) -> Element {
    RfqActJourney(port.0, detail, on_acted)
}

#[component]
fn BillDecisionJourneyView(
    port: Port,
    detail: BillDetail,
    on_decided: Callback<String>,
) -> Element {
    BillDecisionJourney(port.0, detail, on_decided)
}

#[component]
fn TransferTransitionJourneyView(
    port: Port,
    detail: Transfer,
    on_transitioned: Callback<String>,
) -> Element {
    TransferTransitionJourney(port.0, detail, on_transitioned)
}

#[component]
fn StockCountReviseJourneyView(
    port: Port,
    detail: StockCountDetail,
    on_transitioned: Callback<String>,
) -> Element {
    StockCountReviseJourney(port.0, detail, on_transitioned)
}

#[component]
fn StockCountTransitionJourneyView(
    port: Port,
    detail: StockCountDetail,
    on_transitioned: Callback<String>,
) -> Element {
    StockCountTransitionJourney(port.0, detail, on_transitioned)
}

#[component]
fn TransitDispatchJourneyView(
    port: Port,
    detail: TransitDetail,
    on_acted: Callback<String>,
) -> Element {
    TransitDispatchJourney(port.0, detail, on_acted)
}

#[component]
fn TransitCancelJourneyView(
    port: Port,
    detail: TransitDetail,
    on_acted: Callback<String>,
) -> Element {
    TransitCancelJourney(port.0, detail, on_acted)
}

#[component]
fn TransitReceiveJourneyView(
    port: Port,
    detail: TransitDetail,
    on_acted: Callback<String>,
) -> Element {
    TransitReceiveJourney(port.0, detail, on_acted)
}

#[component]
fn TransitLossDecideJourneyView(
    port: Port,
    detail: TransitDetail,
    event: TransitEvent,
    on_acted: Callback<String>,
) -> Element {
    TransitLossDecideJourney(port.0, detail, event, on_acted)
}

#[component]
fn SupplierReviseJourneyView(
    port: Port,
    detail: Supplier,
    on_saved: Callback<String>,
) -> Element {
    SupplierReviseJourney(port.0, detail, on_saved)
}

#[component]
fn ProductReviseJourneyView(
    port: Port,
    detail: Product,
    on_saved: Callback<String>,
) -> Element {
    ProductReviseJourney(port.0, detail, on_saved)
}

#[component]
fn WarehouseReviseJourneyView(
    port: Port,
    detail: Warehouse,
    on_saved: Callback<String>,
) -> Element {
    WarehouseReviseJourney(port.0, detail, on_saved)
}

#[component]
fn QualityInspectJourneyView(
    port: Port,
    detail: QualityDetail,
    on_acted: Callback<String>,
) -> Element {
    QualityInspectJourney(port.0, detail, on_acted)
}

#[component]
fn QualityReleaseJourneyView(
    port: Port,
    detail: QualityDetail,
    on_acted: Callback<String>,
) -> Element {
    QualityReleaseJourney(port.0, detail, on_acted)
}

#[component]
fn QualityDispositionJourneyView(
    port: Port,
    detail: QualityDetail,
    on_acted: Callback<String>,
) -> Element {
    QualityDispositionJourney(port.0, detail, on_acted)
}

#[component]
fn QualityCancelJourneyView(
    port: Port,
    detail: QualityDetail,
    on_acted: Callback<String>,
) -> Element {
    QualityCancelJourney(port.0, detail, on_acted)
}

#[component]
fn QualityCancellationHistoryJourneyView(port: Port, hold_id: String) -> Element {
    QualityCancellationHistoryJourney(port.0, hold_id)
}

#[component]
fn QualityAlertAckJourneyView(
    port: Port,
    detail: QualityAlertRow,
    on_acknowledged: Callback<String>,
) -> Element {
    QualityAlertAckJourney(port.0, detail, on_acknowledged)
}

#[component]
fn LandedTransitionJourneyView(
    port: Port,
    detail: LandedCostDetail,
    on_transitioned: Callback<String>,
) -> Element {
    LandedTransitionJourney(port.0, detail, on_transitioned)
}

#[component]
fn ReorderTransitionJourneyView(
    port: Port,
    detail: ReorderPolicy,
    on_transitioned: Callback<String>,
) -> Element {
    ReorderTransitionJourney(port.0, detail, on_transitioned)
}

fn po_record_sections(
    port: Arc<dyn SupplyPort>,
    detail: PurchaseOrderDetail,
    on_transitioned: Callback<String>,
) -> Element {
    let total = detail.subtotal_minor.saturating_add(detail.tax_minor);
    let lines = detail
        .lines
        .iter()
        .map(|line| {
            let title = if line.description.trim().is_empty() {
                line.sku.clone()
            } else {
                line.description.clone()
            };
            let fulfilled = qty_text(line.fulfilled_milli, &line.unit);
            Row {
                id: line.id.clone(),
                title,
                sub: join_bits(&[
                    &line.sku,
                    &qty_text(line.quantity_milli, &line.unit),
                    &format!("Received {fulfilled}"),
                ]),
                tag: money(
                    line.subtotal_minor.saturating_add(line.tax_minor),
                    &detail.currency,
                ),
            }
        })
        .collect::<Vec<Row>>();
    rsx! {
        dl { class: "sup-fields",
            div { class: "sup-field", dt { "Number" } dd { "{detail.number}" } }
            div { class: "sup-field", dt { "Supplier" } dd { "{detail.party_name}" } }
            div { class: "sup-field", dt { "Status" } dd { "{detail.state}" } }
            div { class: "sup-field", dt { "Total" } dd { "{money(total, &detail.currency)}" } }
            div { class: "sup-field", dt { "Order date" } dd { "{detail.order_date}" } }
            div { class: "sup-field", dt { "Due date" } dd { "{detail.due_date}" } }
        }
        if !detail.note.trim().is_empty() {
            p { class: "sup-muted", "{detail.note}" }
        }
        if !lines.is_empty() {
            h3 { class: "sup-h3", "Lines" }
            div { class: "sup-rows",
                for row in lines {
                    div {
                        key: "{row.id}",
                        class: "sup-row",
                        span {
                            span { class: "sup-row-title", "{row.title}" }
                            span { class: "sup-row-sub", "{row.sub}" }
                        }
                        span { class: "sup-row-tag", "{row.tag}" }
                    }
                }
            }
        }
        PurchaseOrderReviseJourneyView { port: Port(port.clone()), detail: detail.clone(), on_saved: on_transitioned.clone() }
        PurchaseOrderTransitionJourneyView { port: Port(port.clone()), detail: detail.clone(), on_saved: on_transitioned.clone() }
        if matches!(detail.state.as_str(), "confirmed" | "partially_fulfilled") {
            GoodsReceiptJourneyView { port: Port(port.clone()), order_id: detail.id.clone(), on_received: on_transitioned }
        }
    }
}

#[allow(non_snake_case)]
#[allow(non_snake_case)]
pub fn PurchaseOrderCreateJourney(
    port: Arc<dyn SupplyPort>,
    on_created: Callback<String>,
) -> Element {
    let scope = scope_key("", &port, "purchase-order-create");
    rsx! {
        PurchaseOrderCreateJourneyScopedView { key: "{scope}", port: Port(port), on_created: on_created }
    }
}

#[component]
fn PurchaseOrderCreateJourneyScopedView(port: Port, on_created: Callback<String>) -> Element {
    purchase_order_create_journey_body(port.0, on_created)
}

fn purchase_order_create_journey_body(
    port: Arc<dyn SupplyPort>,
    on_created: Callback<String>,
) -> Element {
    let first = port.clone();
    let suppliers = use_resource(move || {
        let p = first.clone();
        async move { p.list_suppliers().await }
    });
    let second_port = port.clone();
    let products = use_resource(move || {
        let p = second_port.clone();
        async move { p.list_products().await }
    });
    let third_port = port.clone();
    let warehouses = use_resource(move || {
        let p = third_port.clone();
        async move { p.list_warehouses().await }
    });
    let mut draft = use_signal(|| None::<(PurchaseOrderSaveInput, String)>);
    let fourth_port = port.clone();
    let made = use_resource(move || {
        let p = fourth_port.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((input, key)) => p.save_purchase_order(None, &input, &key).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut announced = use_signal(|| None::<String>);
    let mut party = use_signal(String::new);
    let mut warehouse = use_signal(String::new);
    let mut order_date = use_signal(String::new);
    let mut due_date = use_signal(String::new);
    let mut note = use_signal(String::new);
    let mut form_lines = use_signal(|| vec![PurchaseOrderSaveLineDraft::empty()]);
    let suppliers_got = suppliers.read();
    let (supplier_items, suppliers_error) = match view((*suppliers_got).as_ref()) {
        View::Ready(page) => (page.items.clone(), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let products_got = products.read();
    let (product_items, products_error) = match view((*products_got).as_ref()) {
        View::Ready(page) => (page.items.clone(), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let warehouses_got = warehouses.read();
    let (warehouse_items, warehouses_error) = match view((*warehouses_got).as_ref()) {
        View::Ready(page) => (page.items.clone(), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let options_waiting = (*suppliers_got).is_none()
        || (*products_got).is_none()
        || (*warehouses_got).is_none();
    let options_error = suppliers_error
        .clone()
        .or_else(|| products_error.clone())
        .or_else(|| warehouses_error.clone());
    let supplier_options_now = po_save_supplier_options(&supplier_items);
    let warehouse_options_now = po_save_warehouse_options(&warehouse_items);
    let product_options_now = po_save_product_options(&product_items);
    let party_raw = party.read().clone();
    let party_effective = if supplier_options_now
        .iter()
        .any(|(value, _)| value == &party_raw)
    {
        party_raw.clone()
    } else {
        String::new()
    };
    let warehouse_raw = warehouse.read().clone();
    let warehouse_effective = if warehouse_options_now
        .iter()
        .any(|(value, _)| value == &warehouse_raw)
    {
        warehouse_raw.clone()
    } else {
        String::new()
    };
    let got_made = made.read();
    let created = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt)) if receipt.version == 1 => Some(receipt.clone()),
        _ => None,
    };
    let create_error = match view((*got_made).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving = draft.read().is_some() && (*got_made).is_none() && created.is_none();
    let replay_held = draft.read().is_some() && create_error.as_ref().is_some_and(retryable);
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            let tag = format!("{}:{}", receipt.id, receipt.version);
            if announced.read().as_deref() != Some(tag.as_str()) {
                announced.set(Some(tag));
                on_created.call(receipt.id.clone());
            }
        }
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let retry_options = Callback::new(move |_: ()| {
        let mut s = suppliers;
        s.restart();
        let mut p = products;
        p.restart();
        let mut w = warehouses;
        w.restart();
    });
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving {
            return;
        }
        let suppliers_now = (*suppliers.read()).clone();
        let products_got_now = (*products.read()).clone();
        let warehouses_now = (*warehouses.read()).clone();
        let options_blocked = suppliers_now.is_none()
            || products_got_now.is_none()
            || warehouses_now.is_none()
            || matches!(view(suppliers_now.as_ref()), View::Fail(_))
            || matches!(view(products_got_now.as_ref()), View::Fail(_))
            || matches!(view(warehouses_now.as_ref()), View::Fail(_));
        if options_blocked {
            return;
        }
        let products_now = match view(products_got_now.as_ref()) {
            View::Ready(page) => page.items.clone(),
            _ => Vec::new(),
        };
        let input = po_save_input(
            &party.read().clone(),
            &warehouse.read().clone(),
            &order_date.read().clone(),
            &due_date.read().clone(),
            &note.read().clone(),
            &form_lines.read().clone(),
            None,
        );
        let found = po_save_problems(
            &input.party_id,
            input.warehouse_id.as_deref().unwrap_or_default(),
            &input.order_date,
            &input.due_date,
            &input.note,
            &form_lines.read().clone(),
            &products_now,
            input.expected_version,
            false,
        );
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        problems.set(Vec::new());
        if let Some((held_input, _)) = &draft.read().clone() {
            if *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_po_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((input, key)));
    });
    let dismiss = Callback::new(move |_: ()| draft.set(None));
    let order_date_now = order_date.read().clone();
    let due_date_now = due_date.read().clone();
    let note_now = note.read().clone();
    let form_lines_now = form_lines.read().clone();
    let problems_now = problems.read().clone();
    rsx! {
        section { class: "sup-card", aria_label: "New purchase order",
            h2 { class: "sup-h2", "New purchase order" }
            p { class: "sup-muted", "Draft a purchase order for a supplier. Stock items need a warehouse." }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-po-new-party", "Supplier" }
                select {
                    id: "sup-po-new-party",
                    class: "sup-search-input",
                    value: "{party_effective}",
                    disabled: saving || options_waiting || options_error.is_some(),
                    onchange: move |evt| party.set(evt.value()),
                    option { value: "", "Choose a supplier" }
                    for (value, label) in supplier_options_now.clone() {
                        option { key: "{value}", value: "{value}", "{label}" }
                    }
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-po-new-warehouse", "Warehouse" }
                select {
                    id: "sup-po-new-warehouse",
                    class: "sup-search-input",
                    value: "{warehouse_effective}",
                    disabled: saving || options_waiting || options_error.is_some(),
                    onchange: move |evt| warehouse.set(evt.value()),
                    option { value: "", "Choose a warehouse" }
                    for (value, label) in warehouse_options_now.clone() {
                        option { key: "{value}", value: "{value}", "{label}" }
                    }
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-po-new-order-date", "Order date" }
                input {
                    id: "sup-po-new-order-date",
                    class: "sup-search-input",
                    r#type: "text",
                    value: "{order_date_now}",
                    disabled: saving,
                    placeholder: "YYYY-MM-DD",
                    oninput: move |evt| order_date.set(evt.value()),
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-po-new-due-date", "Due date" }
                input {
                    id: "sup-po-new-due-date",
                    class: "sup-search-input",
                    r#type: "text",
                    value: "{due_date_now}",
                    disabled: saving,
                    placeholder: "YYYY-MM-DD",
                    oninput: move |evt| due_date.set(evt.value()),
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-po-new-note", "Note" }
                textarea {
                    id: "sup-po-new-note",
                    class: "sup-search-input",
                    rows: "3",
                    value: "{note_now}",
                    disabled: saving,
                    placeholder: "Anything the supplier should know",
                    oninput: move |evt| note.set(evt.value()),
                }
            }
            for (index, line) in form_lines_now.iter().enumerate() {
                {
                    let label = index + 1;
                    let effective_product = if product_options_now
                        .iter()
                        .any(|(value, _)| value == &line.product_id)
                    {
                        line.product_id.clone()
                    } else {
                        String::new()
                    };
                    rsx! {
                        div { class: "sup-form-field",
                            label { class: "sup-search-label", "Line {label}" }
                            select {
                                class: "sup-search-input",
                                value: "{effective_product}",
                                disabled: saving || options_waiting || options_error.is_some(),
                                aria_label: "Product",
                                onchange: move |evt| {
                                    let mut next = form_lines.read().clone();
                                    next[index].product_id = evt.value();
                                    form_lines.set(next);
                                },
                                option { value: "", "Choose a product" }
                                for (value, text) in product_options_now.clone() {
                                    option { key: "{value}", value: "{value}", "{text}" }
                                }
                            }
                            input {
                                class: "sup-search-input",
                                r#type: "text",
                                inputmode: "decimal",
                                value: "{line.quantity}",
                                disabled: saving,
                                placeholder: "Quantity",
                                aria_label: "Quantity",
                                oninput: move |evt| {
                                    let mut next = form_lines.read().clone();
                                    next[index].quantity = evt.value();
                                    form_lines.set(next);
                                },
                            }
                            input {
                                class: "sup-search-input",
                                r#type: "text",
                                inputmode: "decimal",
                                value: "{line.price}",
                                disabled: saving,
                                placeholder: "Price",
                                aria_label: "Price",
                                oninput: move |evt| {
                                    let mut next = form_lines.read().clone();
                                    next[index].price = evt.value();
                                    form_lines.set(next);
                                },
                            }
                            input {
                                class: "sup-search-input",
                                r#type: "text",
                                inputmode: "numeric",
                                value: "{line.tax_bps}",
                                disabled: saving,
                                placeholder: "Tax bps",
                                aria_label: "Tax bps",
                                oninput: move |evt| {
                                    let mut next = form_lines.read().clone();
                                    next[index].tax_bps = evt.value();
                                    form_lines.set(next);
                                },
                            }
                            if form_lines_now.len() > 1 {
                                button {
                                    class: "sup-btn sup-btn-ghost",
                                    disabled: saving,
                                    aria_label: "Remove line",
                                    onclick: move |_| {
                                        let mut next = form_lines.read().clone();
                                        next.remove(index);
                                        form_lines.set(next);
                                    },
                                    "Remove"
                                }
                            }
                        }
                    }
                }
            }
            div { class: "sup-actions",
                button {
                    class: "sup-btn sup-btn-ghost",
                    disabled: saving || form_lines_now.len() >= 20,
                    onclick: move |_| {
                        let mut next = form_lines.read().clone();
                        if next.len() < 20 {
                            next.push(PurchaseOrderSaveLineDraft::empty());
                            form_lines.set(next);
                        }
                    },
                    "Add product line"
                }
                button {
                    class: "sup-btn",
                    disabled: saving || options_waiting || options_error.is_some(),
                    onclick: move |_| submit.call(()),
                    if saving { "Creating…" } else { "Create purchase order" }
                }
            }
            if options_waiting {
                p { class: "sup-muted", "Loading suppliers, products and warehouses…" }
            }
            if let Some(error) = &options_error {
                {fail_block(error, retry_options)}
            }
            if !options_waiting && options_error.is_none() && supplier_options_now.is_empty() {
                p { class: "sup-muted", "No active suppliers yet. Add a supplier before ordering." }
            }
            if !options_waiting && options_error.is_none() && product_options_now.is_empty() {
                p { class: "sup-muted", "No active stock products yet. Add a product before ordering." }
            }
            if !options_waiting && options_error.is_none() && warehouse_options_now.is_empty() {
                p { class: "sup-muted", "No active warehouses yet. Add a warehouse before ordering." }
            }
            if !problems_now.is_empty() {
                div { class: "sup-problems", role: "alert",
                    for problem in problems_now.clone() {
                        p { class: "sup-error", "{problem}" }
                    }
                }
            }
            if saving {
                p { class: "sup-muted", "Creating your purchase order…" }
            }
            if let Some(error) = &create_error {
                {fail_block(error, retry_made)}
            }
            if let Some(receipt) = &created {
                div { class: "sup-created", role: "status",
                    p { "Purchase order created — {receipt.id} (version {receipt.version})." }
                    button {
                        class: "sup-btn sup-btn-ghost",
                        onclick: move |_| dismiss.call(()),
                        "Dismiss"
                    }
                }
            }
        }
    }
}

pub fn PurchaseOrderListJourney(port: Arc<dyn SupplyPort>) -> Element {
    let scope = scope_key("", &port, "purchase-order-list-journey");
    rsx! {
        PurchaseOrderListJourneyScopedView { key: "{scope}", port: Port(port) }
    }
}

#[component]
fn PurchaseOrderListJourneyScopedView(port: Port) -> Element {
    purchase_order_list_journey_body(port.0)
}

fn purchase_order_list_journey_body(port: Arc<dyn SupplyPort>) -> Element {
    let first = port.clone();
    let orders = use_resource(move || {
        let p = first.clone();
        async move { p.list_purchase_orders().await }
    });
    let mut wanted = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = wanted.read().clone();
            let out = match &want {
                Some(id) => p.get_purchase_order_detail(id).await.map(Some),
                None => Ok(None),
            };
            (want.unwrap_or_default(), out)
        }
    });
    let mut query = use_signal(String::new);
    let got = orders.read();
    let got_record = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = orders;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let on_transitioned = Callback::new(move |_: String| {
        let mut r = record;
        r.restart();
        let mut list = orders;
        list.restart();
    });
    let on_created = Callback::new(move |id: String| {
        wanted.set(Some(id));
        let mut r = record;
        r.restart();
        let mut list = orders;
        list.restart();
    });
    let selected_now = wanted.read().clone();
    let record_scope = selected_now.clone().unwrap_or_default();
    let search_text = query.read().clone();
    rsx! {
        {PurchaseOrderCreateJourney(port.clone(), on_created)}
        section { class: "sup-card", aria_label: "Purchase orders",
            h2 { class: "sup-h2", "Purchase orders" }
            div { class: "sup-search",
                label { class: "sup-search-label", "Search purchase orders" }
                input {
                    id: "sup-po-search",
                    class: "sup-search-input",
                    aria_label: "Search purchase orders",
                    r#type: "search",
                    value: "{search_text}",
                    placeholder: "Order number, supplier or state",
                    oninput: move |evt| query.set(evt.value()),
                }
            }
            match view((*got).as_ref()) {
                View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                View::Fail(error) => fail_block(error, retry),
                View::Ready(page) => {
                    let visible = filter_purchase_orders(&page.items, &search_text);
                    let rows = visible.iter().map(po_row).collect::<Vec<Row>>();
                    rsx! {
                        if page.items.is_empty() {
                            div { class: "sup-empty",
                                p { class: "sup-empty-title", "No purchase orders yet" }
                                p { class: "sup-muted", "Purchase orders will appear here as soon as they are recorded." }
                            }
                        }
                        if !page.items.is_empty() && visible.is_empty() {
                            p { class: "sup-muted", "No purchase orders match your search." }
                        }
                        div { class: "sup-rows",
                            for row in rows {
                                button {
                                    key: "{row.id}",
                                    class: if selected_now.as_ref() == Some(&row.id) { "sup-row sup-row-active" } else { "sup-row" },
                                    aria_pressed: if selected_now.as_ref() == Some(&row.id) { "true" } else { "false" },
                                    onclick: move |_| {
                                        wanted.set(Some(row.id.clone()));
                                        let mut r = record;
                                        r.restart();
                                    },
                                    span {
                                        span { class: "sup-row-title", "{row.title}" }
                                        span { class: "sup-row-sub", "{row.sub}" }
                                    }
                                    span { class: "sup-row-tag", "{row.tag}" }
                                }
                            }
                        }
                    }
                }
            }
            if selected_now.is_some() {
                h3 { class: "sup-h3", "Purchase order record" }
                match scoped_view((*got_record).as_ref(), &record_scope) {
                    View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_record),
                    View::Ready(Some(Some(detail))) => rsx! {
                        {po_record_sections(port.clone(), detail.clone(), on_transitioned)}
                    },
                    View::Ready(Some(None)) => not_found("Purchase order not found"),
                    View::Ready(None) => rsx! { p { class: "sup-muted", "Choose a purchase order to review it." } },
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PurchaseOrderRecord(port: Arc<dyn SupplyPort>, holding_slug: String, id: String) -> Element {
    let scope = scope_key(&holding_slug, &port, &id);
    rsx! {
        PurchaseOrderRecordView { key: "{scope}", port: Port(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn PurchaseOrderRecordView(port: Port, holding_slug: String, id: String) -> Element {
    purchase_order_record_body(port.0, holding_slug, id)
}

fn purchase_order_record_body(port: Arc<dyn SupplyPort>, holding_slug: String, id: String) -> Element {
    let mut held = use_signal(|| (port.clone(), id.clone()));
    let held_now = held.read().clone();
    if held_now.1 != id || !Arc::ptr_eq(&held_now.0, &port) {
        held.set((port.clone(), id.clone()));
    }
    let record = use_resource(move || {
        async move {
            let (p, want) = held.read().clone();
            let out = p.get_purchase_order_detail(&want).await;
            (want, out)
        }
    });
    let want = held.read().clone().1;
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let on_transitioned = Callback::new(move |_: String| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Purchase order", &holding_slug)}
            section { class: "sup-card", aria_label: "Purchase order record",
                match scoped_view((*got).as_ref(), &want) {
                    View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! {
                        {po_record_sections(port.clone(), detail.clone(), on_transitioned)}
                    },
                    View::Ready(None) => not_found("Purchase order not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PurchaseOrderList(port: Arc<dyn SupplyPort>, holding_slug: String) -> Element {
    let scope = scope_key(&holding_slug, &port, "purchase-order-list");
    rsx! {
        PurchaseOrderListView { key: "{scope}", port: Port(port), holding_slug: holding_slug }
    }
}

#[component]
fn PurchaseOrderListView(port: Port, holding_slug: String) -> Element {
    purchase_order_list_body(port.0, holding_slug)
}

fn purchase_order_list_body(port: Arc<dyn SupplyPort>, holding_slug: String) -> Element {
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Purchase orders", &holding_slug)}
            {PurchaseOrderListJourney(port)}
        }
    }
}

#[allow(non_snake_case)]
pub fn SupplierListJourney(port: Arc<dyn SupplyPort>) -> Element {
    let scope = scope_key("", &port, "supplier-list-journey");
    rsx! {
        SupplierListJourneyScopedView { key: "{scope}", port: Port(port) }
    }
}

#[component]
fn SupplierListJourneyScopedView(port: Port) -> Element {
    supplier_list_journey_body(port.0)
}

fn supplier_list_journey_body(port: Arc<dyn SupplyPort>) -> Element {
    let first = port.clone();
    let suppliers = use_resource(move || {
        let p = first.clone();
        async move { p.list_suppliers().await }
    });
    let mut query = use_signal(String::new);
    let got = suppliers.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = suppliers;
        r.restart();
    });
    let search_text = query.read().clone();
    rsx! {
        section { class: "sup-card", aria_label: "Suppliers",
            h2 { class: "sup-h2", "Suppliers" }
            div { class: "sup-search",
                label { class: "sup-search-label", "Search suppliers" }
                input {
                    id: "sup-supplier-search",
                    class: "sup-search-input",
                    aria_label: "Search suppliers",
                    r#type: "search",
                    value: "{search_text}",
                    placeholder: "Supplier name or code",
                    oninput: move |evt| query.set(evt.value()),
                }
            }
            match view((*got).as_ref()) {
                View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                View::Fail(error) => fail_block(error, retry),
                View::Ready(page) => {
                    let visible = filter_suppliers(&page.items, &search_text);
                    let rows = visible.iter().map(supplier_row).collect::<Vec<Row>>();
                    rsx! {
                        if page.items.is_empty() {
                            div { class: "sup-empty",
                                p { class: "sup-empty-title", "No suppliers yet" }
                                p { class: "sup-muted", "Suppliers will appear here as soon as they are recorded." }
                            }
                        }
                        if !page.items.is_empty() && visible.is_empty() {
                            p { class: "sup-muted", "No suppliers match your search." }
                        }
                        div { class: "sup-rows",
                            for row in rows {
                                div {
                                    key: "{row.id}",
                                    class: "sup-row",
                                    span {
                                        span { class: "sup-row-title", "{row.title}" }
                                        span { class: "sup-row-sub", "{row.sub}" }
                                    }
                                    span { class: "sup-row-tag", "{row.tag}" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn SupplierList(port: Arc<dyn SupplyPort>, holding_slug: String) -> Element {
    let scope = scope_key(&holding_slug, &port, "supplier-list");
    rsx! {
        SupplierListView { key: "{scope}", port: Port(port), holding_slug: holding_slug }
    }
}

#[component]
fn SupplierListView(port: Port, holding_slug: String) -> Element {
    supplier_list_body(port.0, holding_slug)
}

fn supplier_list_body(port: Arc<dyn SupplyPort>, holding_slug: String) -> Element {
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Suppliers", &holding_slug)}
            {SupplierJourney(port)}
        }
    }
}

#[allow(non_snake_case)]
pub fn SupplierSaveJourney(port: Arc<dyn SupplyPort>, on_saved: Callback<String>) -> Element {
    let scope = scope_key("", &port, "supplier-save");
    rsx! {
        SupplierSaveJourneyScopedView { key: "{scope}", port: Port(port), on_saved: on_saved }
    }
}

#[component]
fn SupplierSaveJourneyScopedView(port: Port, on_saved: Callback<String>) -> Element {
    supplier_save_journey_body(port.0, on_saved)
}

fn supplier_save_journey_body(port: Arc<dyn SupplyPort>, on_saved: Callback<String>) -> Element {
    let mut draft = use_signal(|| None::<(SupplierSaveInput, String)>);
    let second = port.clone();
    let made = use_resource(move || {
        let p = second.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((input, key)) => p.save_supplier(None, &input, &key).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut announced = use_signal(|| None::<String>);
    let mut code = use_signal(String::new);
    let mut name = use_signal(String::new);
    let mut terms = use_signal(|| "30".to_owned());
    let mut status = use_signal(|| "active".to_owned());
    let credit = "0".to_owned();
    let email = String::new();
    let consent = "unknown".to_owned();
    let got_made = made.read();
    let created = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt)) if receipt.version == 1 => Some(receipt.clone()),
        _ => None,
    };
    let create_error = match view((*got_made).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving = draft.read().is_some() && (*got_made).is_none() && created.is_none();
    let replay_held = draft.read().is_some() && create_error.as_ref().is_some_and(retryable);
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            let tag = format!("{}:{}", receipt.id, receipt.version);
            if announced.read().as_deref() != Some(tag.as_str()) {
                announced.set(Some(tag));
                on_saved.call(receipt.id.clone());
            }
        }
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving {
            return;
        }
        let input = supplier_save_input(
            &code.read().clone(),
            &name.read().clone(),
            &terms.read().clone(),
            &credit,
            &status.read().clone(),
            &email,
            &consent,
            None,
        );
        let found = supplier_save_problems(
            &input.code,
            &input.name,
            &terms.read().clone(),
            &input.credit_limit,
            &input.status,
            &input.notification_email,
            &input.notification_consent,
            None,
            false,
        );
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        problems.set(Vec::new());
        if let Some((held_input, _)) = &draft.read().clone() {
            if *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_supplier_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((input, key)));
    });
    let dismiss = Callback::new(move |_: ()| draft.set(None));
    let code_now = code.read().clone();
    let name_now = name.read().clone();
    let terms_now = terms.read().clone();
    let status_now = status.read().clone();
    let problems_now = problems.read().clone();
    rsx! {
        section { class: "sup-card", aria_label: "New supplier",
            h2 { class: "sup-h2", "New supplier" }
            p { class: "sup-muted", "Create a supplier master for purchasing." }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-supplier-code", "Code" }
                input {
                    id: "sup-supplier-code",
                    class: "sup-search-input",
                    r#type: "text",
                    value: "{code_now}",
                    disabled: saving,
                    placeholder: "Code",
                    oninput: move |evt| code.set(evt.value()),
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-supplier-name", "Name" }
                input {
                    id: "sup-supplier-name",
                    class: "sup-search-input",
                    r#type: "text",
                    value: "{name_now}",
                    disabled: saving,
                    placeholder: "Supplier name",
                    oninput: move |evt| name.set(evt.value()),
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-supplier-terms", "Payment terms (days)" }
                input {
                    id: "sup-supplier-terms",
                    class: "sup-search-input",
                    r#type: "text",
                    inputmode: "numeric",
                    value: "{terms_now}",
                    disabled: saving,
                    placeholder: "30",
                    oninput: move |evt| terms.set(evt.value()),
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-supplier-status", "Status" }
                select {
                    id: "sup-supplier-status",
                    class: "sup-search-input",
                    value: "{status_now}",
                    disabled: saving,
                    onchange: move |evt| status.set(evt.value()),
                    option { value: "active", "Active" }
                    option { value: "blocked", "Blocked" }
                }
            }
            div { class: "sup-actions",
                button {
                    class: "sup-btn",
                    disabled: saving,
                    onclick: move |_| submit.call(()),
                    if saving { "Creating…" } else { "Create supplier" }
                }
            }
            if !problems_now.is_empty() {
                div { class: "sup-problems", role: "alert",
                    for problem in problems_now.clone() {
                        p { class: "sup-error", "{problem}" }
                    }
                }
            }
            if saving {
                p { class: "sup-muted", "Creating your supplier…" }
            }
            if let Some(error) = &create_error {
                {fail_block(error, retry_made)}
            }
            if let Some(receipt) = &created {
                div { class: "sup-created", role: "status",
                    p { "Supplier created — {receipt.id} (version {receipt.version})." }
                    button {
                        class: "sup-btn sup-btn-ghost",
                        onclick: move |_| dismiss.call(()),
                        "Dismiss"
                    }
                }
            }
        }
    }
}

fn supplier_detail_view(supplier: &Supplier) -> Element {
    rsx! {
        dl { class: "sup-fields",
            div { class: "sup-field", dt { "Code" } dd { "{supplier.code}" } }
            div { class: "sup-field", dt { "Name" } dd { "{supplier.name}" } }
            div { class: "sup-field", dt { "Currency" } dd { "{supplier.currency}" } }
            div { class: "sup-field", dt { "Payment terms" } dd { "{supplier.payment_terms_days} days" } }
            div { class: "sup-field", dt { "Credit limit" } dd { "{money(supplier.credit_limit_minor, &supplier.currency)}" } }
            div { class: "sup-field", dt { "Status" } dd { "{supplier.status}" } }
            div { class: "sup-field", dt { "Version" } dd { "{supplier.version}" } }
        }
    }
}

#[allow(non_snake_case)]
pub fn SupplierReviseJourney(
    port: Arc<dyn SupplyPort>,
    supplier: Supplier,
    on_saved: Callback<String>,
) -> Element {
    let scope = scope_key("", &port, &format!("supplier-revise\u{1f}{}", supplier.id));
    rsx! {
        SupplierReviseJourneyScopedView { key: "{scope}", port: Port(port), supplier: supplier, on_saved: on_saved }
    }
}

#[component]
fn SupplierReviseJourneyScopedView(port: Port, supplier: Supplier, on_saved: Callback<String>) -> Element {
    supplier_revise_journey_body(port.0, supplier, on_saved)
}

fn supplier_revise_journey_body(
    port: Arc<dyn SupplyPort>,
    supplier: Supplier,
    on_saved: Callback<String>,
) -> Element {
    let ready_now = supplier_save_ready(&supplier);
    let supplier_id = supplier.id.clone();
    let supplier_version = supplier.version;
    let mut draft = use_signal(|| None::<(SupplierSaveInput, String)>);
    let second = port.clone();
    let held_id = supplier_id.clone();
    let made = use_resource(move || {
        let p = second.clone();
        let want = held_id.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((input, key)) => {
                    p.save_supplier(Some(&want), &input, &key).await.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut announced = use_signal(|| None::<String>);
    let mut code = use_signal(|| supplier.code.clone());
    let mut name = use_signal(|| supplier.name.clone());
    let mut terms = use_signal(|| supplier.payment_terms_days.to_string());
    let mut status = use_signal(|| supplier.status.clone());
    let credit = plain_minor(supplier.credit_limit_minor);
    let email = supplier.notification_email.clone();
    let consent = supplier.notification_consent.clone();
    let got_made = made.read();
    let created = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt)) if receipt.version == supplier_version + 1 => {
            Some(receipt.clone())
        }
        _ => None,
    };
    let create_error = match view((*got_made).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving = draft.read().is_some() && (*got_made).is_none() && created.is_none();
    let held_now = if draft.read().is_some() {
        Some(supplier_id.clone())
    } else {
        None
    };
    let replay_held =
        supplier_replay_held(held_now.as_deref(), &supplier_id, create_error.as_ref());
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            let tag = format!("{}:{}", receipt.id, receipt.version);
            if announced.read().as_deref() != Some(tag.as_str()) {
                announced.set(Some(tag));
                on_saved.call(receipt.id.clone());
            }
        }
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving || !ready_now {
            return;
        }
        let input = supplier_save_input(
            &code.read().clone(),
            &name.read().clone(),
            &terms.read().clone(),
            &credit,
            &status.read().clone(),
            &email,
            &consent,
            Some(supplier_version),
        );
        let found = supplier_save_problems(
            &input.code,
            &input.name,
            &terms.read().clone(),
            &input.credit_limit,
            &input.status,
            &input.notification_email,
            &input.notification_consent,
            input.expected_version,
            true,
        );
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        problems.set(Vec::new());
        if let Some((held_input, _)) = &draft.read().clone() {
            if *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_supplier_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((input, key)));
    });
    let dismiss = Callback::new(move |_: ()| draft.set(None));
    let code_now = code.read().clone();
    let name_now = name.read().clone();
    let terms_now = terms.read().clone();
    let status_now = status.read().clone();
    let problems_now = problems.read().clone();
    rsx! {
        section { class: "sup-card", aria_label: "Revise supplier",
            h2 { class: "sup-h2", "Revise supplier" }
            if !ready_now {
                p { class: "sup-muted", "Refresh the supplier before saving." }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-supplier-revise-code", "Code" }
                input {
                    id: "sup-supplier-revise-code",
                    class: "sup-search-input",
                    r#type: "text",
                    value: "{code_now}",
                    disabled: saving || !ready_now,
                    placeholder: "Code",
                    oninput: move |evt| code.set(evt.value()),
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-supplier-revise-name", "Name" }
                input {
                    id: "sup-supplier-revise-name",
                    class: "sup-search-input",
                    r#type: "text",
                    value: "{name_now}",
                    disabled: saving || !ready_now,
                    placeholder: "Supplier name",
                    oninput: move |evt| name.set(evt.value()),
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-supplier-revise-terms", "Payment terms (days)" }
                input {
                    id: "sup-supplier-revise-terms",
                    class: "sup-search-input",
                    r#type: "text",
                    inputmode: "numeric",
                    value: "{terms_now}",
                    disabled: saving || !ready_now,
                    placeholder: "30",
                    oninput: move |evt| terms.set(evt.value()),
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-supplier-revise-status", "Status" }
                select {
                    id: "sup-supplier-revise-status",
                    class: "sup-search-input",
                    value: "{status_now}",
                    disabled: saving || !ready_now,
                    onchange: move |evt| status.set(evt.value()),
                    option { value: "active", "Active" }
                    option { value: "blocked", "Blocked" }
                }
            }
            div { class: "sup-actions",
                button {
                    class: "sup-btn",
                    disabled: saving || !ready_now,
                    onclick: move |_| submit.call(()),
                    if saving { "Saving…" } else { "Save supplier" }
                }
            }
            if !problems_now.is_empty() {
                div { class: "sup-problems", role: "alert",
                    for problem in problems_now.clone() {
                        p { class: "sup-error", "{problem}" }
                    }
                }
            }
            if saving {
                p { class: "sup-muted", "Saving your supplier…" }
            }
            if let Some(error) = &create_error {
                {fail_block(error, retry_made)}
            }
            if let Some(receipt) = &created {
                div { class: "sup-created", role: "status",
                    p { "Supplier saved — {receipt.id} (version {receipt.version})." }
                    button {
                        class: "sup-btn sup-btn-ghost",
                        onclick: move |_| dismiss.call(()),
                        "Dismiss"
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn SupplierJourney(port: Arc<dyn SupplyPort>) -> Element {
    let scope = scope_key("", &port, "supplier-journey");
    rsx! {
        SupplierJourneyScopedView { key: "{scope}", port: Port(port) }
    }
}

#[component]
fn SupplierJourneyScopedView(port: Port) -> Element {
    supplier_journey_body(port.0)
}

fn supplier_journey_body(port: Arc<dyn SupplyPort>) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_suppliers().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut query = use_signal(String::new);
    let got = list.read();
    let (items, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (page.items.clone(), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let search_text = query.read().clone();
    let want = picked.read().clone();
    let visible = filter_suppliers(&items, &search_text);
    let rows = visible
        .iter()
        .map(supplier_row)
        .collect::<Vec<Row>>();
    let record_supplier = want
        .as_ref()
        .and_then(|id| supplier_by_id(&items, id))
        .cloned();
    let retry_list = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
    });
    let on_created = Callback::new(move |id: String| {
        picked.set(Some(id));
        let mut l = list;
        l.restart();
    });
    let on_saved = Callback::new(move |_: String| {
        let mut l = list;
        l.restart();
    });
    rsx! {
        {SupplierSaveJourney(port.clone(), on_created)}
        section { class: "sup-card", aria_label: "Suppliers",
            h2 { class: "sup-h2", "Suppliers" }
            div { class: "sup-search",
                label { class: "sup-search-label", "Search suppliers" }
                input {
                    id: "sup-supplier-search",
                    class: "sup-search-input",
                    r#type: "search",
                    value: "{search_text}",
                    placeholder: "Supplier name or code",
                    oninput: move |evt| query.set(evt.value()),
                }
            }
            if waiting {
                p { class: "sup-muted", "Loading…" }
            }
            if let Some(error) = &list_error {
                {fail_block(error, retry_list)}
            }
            if !waiting && list_error.is_none() && items.is_empty() {
                div { class: "sup-empty",
                    p { class: "sup-empty-title", "No suppliers yet" }
                    p { class: "sup-muted", "Suppliers will appear here as soon as they are created." }
                }
            }
            if !waiting && list_error.is_none() && !items.is_empty() && visible.is_empty() {
                p { class: "sup-muted", "No suppliers match your search." }
            }
            div { class: "sup-rows",
                for row in rows.clone() {
                    button {
                        key: "{row.id}",
                        class: if want.as_ref() == Some(&row.id) { "sup-row sup-row-active" } else { "sup-row" },
                        aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                        onclick: move |_| picked.set(Some(row.id.clone())),
                        span {
                            span { class: "sup-row-title", "{row.title}" }
                            span { class: "sup-row-sub", "{row.sub}" }
                        }
                        span { class: "sup-row-tag", "{row.tag}" }
                    }
                }
            }
        }
        if let Some(id) = &want {
            section { class: "sup-card", aria_label: "Supplier record",
                h2 { class: "sup-h2", "Supplier {id}" }
                if let Some(supplier) = &record_supplier {
                    {supplier_detail_view(supplier)}
                    SupplierReviseJourneyView { port: Port(port.clone()), detail: supplier.clone(), on_saved: on_saved.clone() }
                } else if !waiting && list_error.is_none() {
                    {not_found("Supplier not found")}
                } else {
                    p { class: "sup-muted", "Loading…" }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn SupplierRecord(port: Arc<dyn SupplyPort>, holding_slug: String, id: String) -> Element {
    let scope = scope_key(&holding_slug, &port, &id);
    rsx! {
        SupplierRecordView { key: "{scope}", port: Port(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn SupplierRecordView(port: Port, holding_slug: String, id: String) -> Element {
    supplier_record_body(port.0, holding_slug, id)
}

fn supplier_record_body(port: Arc<dyn SupplyPort>, holding_slug: String, id: String) -> Element {
    let mut held = use_signal(|| (port.clone(), id.clone()));
    let held_now = held.read().clone();
    if held_now.1 != id || !Arc::ptr_eq(&held_now.0, &port) {
        held.set((port.clone(), id.clone()));
    }
    let list = use_resource(move || {
        async move {
            let (p, want) = held.read().clone();
            let out = p.list_suppliers().await;
            (want, out)
        }
    });
    let want = held.read().clone().1;
    let got = list.read();
    let retry_list = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
    });
    let on_saved = Callback::new(move |_: String| {
        let mut l = list;
        l.restart();
    });
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Supplier", &holding_slug)}
            section { class: "sup-card", aria_label: "Supplier record",
                h2 { class: "sup-h2", "Supplier {id}" }
                match scoped_view((*got).as_ref(), &want) {
                    View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_list),
                    View::Ready(page) => {
                        match supplier_by_id(&page.items, &want) {
                            Some(supplier) => rsx! {
                                {supplier_detail_view(supplier)}
                                SupplierReviseJourneyView { port: Port(port.clone()), detail: supplier.clone(), on_saved }
                            },
                            None => not_found("Supplier not found"),
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ProductSaveJourney(port: Arc<dyn SupplyPort>, on_saved: Callback<String>) -> Element {
    let scope = scope_key("", &port, "product-save");
    rsx! {
        ProductSaveJourneyScopedView { key: "{scope}", port: Port(port), on_saved: on_saved }
    }
}

#[component]
fn ProductSaveJourneyScopedView(port: Port, on_saved: Callback<String>) -> Element {
    product_save_journey_body(port.0, on_saved)
}

fn product_save_journey_body(port: Arc<dyn SupplyPort>, on_saved: Callback<String>) -> Element {
    let mut draft = use_signal(|| None::<(ProductSaveInput, String)>);
    let second = port.clone();
    let made = use_resource(move || {
        let p = second.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((input, key)) => p.save_product(None, &input, &key).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut announced = use_signal(|| None::<String>);
    let mut item_type = use_signal(|| "stock".to_owned());
    let mut sku = use_signal(String::new);
    let mut name = use_signal(String::new);
    let mut unit = use_signal(String::new);
    let mut tracking = use_signal(|| "none".to_owned());
    let mut price = use_signal(String::new);
    let mut tax = use_signal(String::new);
    let mut status = use_signal(|| "active".to_owned());
    let got_made = made.read();
    let created = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt)) if receipt.version == 1 => Some(receipt.clone()),
        _ => None,
    };
    let create_error = match view((*got_made).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving = draft.read().is_some() && (*got_made).is_none() && created.is_none();
    let replay_held = draft.read().is_some() && create_error.as_ref().is_some_and(retryable);
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            let tag = format!("{}:{}", receipt.id, receipt.version);
            if announced.read().as_deref() != Some(tag.as_str()) {
                announced.set(Some(tag));
                on_saved.call(receipt.id.clone());
            }
        }
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving {
            return;
        }
        let input = product_save_input(
            &item_type.read().clone(),
            &sku.read().clone(),
            &name.read().clone(),
            &unit.read().clone(),
            &tracking.read().clone(),
            &price.read().clone(),
            &tax.read().clone(),
            &status.read().clone(),
            None,
        );
        let found = product_save_problems(
            &input.item_type,
            &input.sku,
            &input.name,
            &unit.read().clone(),
            &input.tracking_mode,
            &input.price,
            &tax.read().clone(),
            &input.status,
            None,
            false,
        );
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        problems.set(Vec::new());
        if let Some((held_input, _)) = &draft.read().clone() {
            if *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_product_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((input, key)));
    });
    let dismiss = Callback::new(move |_: ()| draft.set(None));
    let type_now = item_type.read().clone();
    let sku_now = sku.read().clone();
    let name_now = name.read().clone();
    let unit_now = unit.read().clone();
    let tracking_now = tracking.read().clone();
    let price_now = price.read().clone();
    let tax_now = tax.read().clone();
    let status_now = status.read().clone();
    let problems_now = problems.read().clone();
    rsx! {
        section { class: "sup-card", aria_label: "New product",
            h2 { class: "sup-h2", "New product" }
            p { class: "sup-muted", "Create a product master. Stock would need a warehouse with stock movement; a service cannot use lot or serial tracking." }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-product-type", "Type" }
                select {
                    id: "sup-product-type",
                    class: "sup-search-input",
                    value: "{type_now}",
                    disabled: saving,
                    onchange: move |evt| item_type.set(evt.value()),
                    option { value: "stock", "Stock item" }
                    option { value: "service", "Service" }
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-product-sku", "SKU" }
                input {
                    id: "sup-product-sku",
                    class: "sup-search-input",
                    r#type: "text",
                    value: "{sku_now}",
                    disabled: saving,
                    placeholder: "SKU",
                    oninput: move |evt| sku.set(evt.value()),
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-product-name", "Name" }
                input {
                    id: "sup-product-name",
                    class: "sup-search-input",
                    r#type: "text",
                    value: "{name_now}",
                    disabled: saving,
                    placeholder: "Product name",
                    oninput: move |evt| name.set(evt.value()),
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-product-unit", "Unit" }
                input {
                    id: "sup-product-unit",
                    class: "sup-search-input",
                    r#type: "text",
                    value: "{unit_now}",
                    disabled: saving,
                    placeholder: "each",
                    oninput: move |evt| unit.set(evt.value()),
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-product-tracking", "Tracking" }
                select {
                    id: "sup-product-tracking",
                    class: "sup-search-input",
                    value: "{tracking_now}",
                    disabled: saving,
                    onchange: move |evt| tracking.set(evt.value()),
                    option { value: "none", "No tracking" }
                    option { value: "lot", "Lot" }
                    option { value: "serial", "Serial" }
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-product-price", "Price" }
                input {
                    id: "sup-product-price",
                    class: "sup-search-input",
                    r#type: "text",
                    inputmode: "decimal",
                    value: "{price_now}",
                    disabled: saving,
                    placeholder: "0.00",
                    oninput: move |evt| price.set(evt.value()),
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-product-tax", "Tax (basis points)" }
                input {
                    id: "sup-product-tax",
                    class: "sup-search-input",
                    r#type: "text",
                    inputmode: "numeric",
                    value: "{tax_now}",
                    disabled: saving,
                    placeholder: "0",
                    oninput: move |evt| tax.set(evt.value()),
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-product-status", "Status" }
                select {
                    id: "sup-product-status",
                    class: "sup-search-input",
                    value: "{status_now}",
                    disabled: saving,
                    onchange: move |evt| status.set(evt.value()),
                    option { value: "active", "Active" }
                    option { value: "archived", "Archived" }
                }
            }
            div { class: "sup-actions",
                button {
                    class: "sup-btn",
                    disabled: saving,
                    onclick: move |_| submit.call(()),
                    if saving { "Creating…" } else { "Create product" }
                }
            }
            if !problems_now.is_empty() {
                div { class: "sup-problems", role: "alert",
                    for problem in problems_now.clone() {
                        p { class: "sup-error", "{problem}" }
                    }
                }
            }
            if saving {
                p { class: "sup-muted", "Creating your product…" }
            }
            if let Some(error) = &create_error {
                {fail_block(error, retry_made)}
            }
            if let Some(receipt) = &created {
                div { class: "sup-created", role: "status",
                    p { "Product created — {receipt.id} (version {receipt.version})." }
                    button {
                        class: "sup-btn sup-btn-ghost",
                        onclick: move |_| dismiss.call(()),
                        "Dismiss"
                    }
                }
            }
        }
    }
}

fn product_detail_view(product: &Product, currency: &str) -> Element {
    rsx! {
        dl { class: "sup-fields",
            div { class: "sup-field", dt { "SKU" } dd { "{product.sku}" } }
            div { class: "sup-field", dt { "Name" } dd { "{product.name}" } }
            div { class: "sup-field", dt { "Unit" } dd { "{product.unit}" } }
            div { class: "sup-field", dt { "Type" } dd { "{product.item_type}" } }
            div { class: "sup-field", dt { "Tracking" } dd { "{product.tracking_mode}" } }
            div { class: "sup-field", dt { "Price" } dd { "{money(product.price_minor, currency)}" } }
            div { class: "sup-field", dt { "Tax bps" } dd { "{product.tax_bps}" } }
            div { class: "sup-field", dt { "Status" } dd { "{product.status}" } }
            div { class: "sup-field", dt { "Version" } dd { "{product.version}" } }
        }
    }
}

#[allow(non_snake_case)]
pub fn ProductReviseJourney(
    port: Arc<dyn SupplyPort>,
    product: Product,
    on_saved: Callback<String>,
) -> Element {
    let scope = scope_key("", &port, &format!("product-revise\u{1f}{}", product.id));
    rsx! {
        ProductReviseJourneyScopedView { key: "{scope}", port: Port(port), product: product, on_saved: on_saved }
    }
}

#[component]
fn ProductReviseJourneyScopedView(port: Port, product: Product, on_saved: Callback<String>) -> Element {
    product_revise_journey_body(port.0, product, on_saved)
}

fn product_revise_journey_body(
    port: Arc<dyn SupplyPort>,
    product: Product,
    on_saved: Callback<String>,
) -> Element {
    let ready_now = product_save_ready(&product);
    let product_id = product.id.clone();
    let product_version = product.version;
    let mut draft = use_signal(|| None::<(ProductSaveInput, String)>);
    let second = port.clone();
    let held_id = product_id.clone();
    let made = use_resource(move || {
        let p = second.clone();
        let want = held_id.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((input, key)) => {
                    p.save_product(Some(&want), &input, &key).await.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut announced = use_signal(|| None::<String>);
    let mut item_type = use_signal(|| product.item_type.clone());
    let mut sku = use_signal(|| product.sku.clone());
    let mut name = use_signal(|| product.name.clone());
    let mut unit = use_signal(|| product.unit.clone());
    let mut tracking = use_signal(|| product.tracking_mode.clone());
    let mut price = use_signal(|| plain_minor(product.price_minor));
    let mut tax = use_signal(|| product.tax_bps.to_string());
    let mut status = use_signal(|| product.status.clone());
    let got_made = made.read();
    let created = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt)) if receipt.version == product_version + 1 => {
            Some(receipt.clone())
        }
        _ => None,
    };
    let create_error = match view((*got_made).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving = draft.read().is_some() && (*got_made).is_none() && created.is_none();
    let held_now = if draft.read().is_some() {
        Some(product_id.clone())
    } else {
        None
    };
    let replay_held =
        product_replay_held(held_now.as_deref(), &product_id, create_error.as_ref());
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            let tag = format!("{}:{}", receipt.id, receipt.version);
            if announced.read().as_deref() != Some(tag.as_str()) {
                announced.set(Some(tag));
                on_saved.call(receipt.id.clone());
            }
        }
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving || !ready_now {
            return;
        }
        let input = product_save_input(
            &item_type.read().clone(),
            &sku.read().clone(),
            &name.read().clone(),
            &unit.read().clone(),
            &tracking.read().clone(),
            &price.read().clone(),
            &tax.read().clone(),
            &status.read().clone(),
            Some(product_version),
        );
        let found = product_save_problems(
            &input.item_type,
            &input.sku,
            &input.name,
            &unit.read().clone(),
            &input.tracking_mode,
            &input.price,
            &tax.read().clone(),
            &input.status,
            input.expected_version,
            true,
        );
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        problems.set(Vec::new());
        if let Some((held_input, _)) = &draft.read().clone() {
            if *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_product_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((input, key)));
    });
    let dismiss = Callback::new(move |_: ()| draft.set(None));
    let type_now = item_type.read().clone();
    let sku_now = sku.read().clone();
    let name_now = name.read().clone();
    let unit_now = unit.read().clone();
    let tracking_now = tracking.read().clone();
    let price_now = price.read().clone();
    let tax_now = tax.read().clone();
    let status_now = status.read().clone();
    let problems_now = problems.read().clone();
    rsx! {
        section { class: "sup-card", aria_label: "Revise product",
            h2 { class: "sup-h2", "Revise product" }
            if !ready_now {
                p { class: "sup-muted", "Refresh the product before saving." }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-product-revise-type", "Type" }
                select {
                    id: "sup-product-revise-type",
                    class: "sup-search-input",
                    value: "{type_now}",
                    disabled: saving || !ready_now,
                    onchange: move |evt| item_type.set(evt.value()),
                    option { value: "stock", "Stock item" }
                    option { value: "service", "Service" }
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-product-revise-sku", "SKU" }
                input {
                    id: "sup-product-revise-sku",
                    class: "sup-search-input",
                    r#type: "text",
                    value: "{sku_now}",
                    disabled: saving || !ready_now,
                    placeholder: "SKU",
                    oninput: move |evt| sku.set(evt.value()),
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-product-revise-name", "Name" }
                input {
                    id: "sup-product-revise-name",
                    class: "sup-search-input",
                    r#type: "text",
                    value: "{name_now}",
                    disabled: saving || !ready_now,
                    placeholder: "Product name",
                    oninput: move |evt| name.set(evt.value()),
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-product-revise-unit", "Unit" }
                input {
                    id: "sup-product-revise-unit",
                    class: "sup-search-input",
                    r#type: "text",
                    value: "{unit_now}",
                    disabled: saving || !ready_now,
                    placeholder: "each",
                    oninput: move |evt| unit.set(evt.value()),
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-product-revise-tracking", "Tracking" }
                select {
                    id: "sup-product-revise-tracking",
                    class: "sup-search-input",
                    value: "{tracking_now}",
                    disabled: saving || !ready_now,
                    onchange: move |evt| tracking.set(evt.value()),
                    option { value: "none", "No tracking" }
                    option { value: "lot", "Lot" }
                    option { value: "serial", "Serial" }
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-product-revise-price", "Price" }
                input {
                    id: "sup-product-revise-price",
                    class: "sup-search-input",
                    r#type: "text",
                    inputmode: "decimal",
                    value: "{price_now}",
                    disabled: saving || !ready_now,
                    placeholder: "0.00",
                    oninput: move |evt| price.set(evt.value()),
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-product-revise-tax", "Tax (basis points)" }
                input {
                    id: "sup-product-revise-tax",
                    class: "sup-search-input",
                    r#type: "text",
                    inputmode: "numeric",
                    value: "{tax_now}",
                    disabled: saving || !ready_now,
                    placeholder: "0",
                    oninput: move |evt| tax.set(evt.value()),
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-product-revise-status", "Status" }
                select {
                    id: "sup-product-revise-status",
                    class: "sup-search-input",
                    value: "{status_now}",
                    disabled: saving || !ready_now,
                    onchange: move |evt| status.set(evt.value()),
                    option { value: "active", "Active" }
                    option { value: "archived", "Archived" }
                }
            }
            div { class: "sup-actions",
                button {
                    class: "sup-btn",
                    disabled: saving || !ready_now,
                    onclick: move |_| submit.call(()),
                    if saving { "Saving…" } else { "Save product" }
                }
            }
            if !problems_now.is_empty() {
                div { class: "sup-problems", role: "alert",
                    for problem in problems_now.clone() {
                        p { class: "sup-error", "{problem}" }
                    }
                }
            }
            if saving {
                p { class: "sup-muted", "Saving your product…" }
            }
            if let Some(error) = &create_error {
                {fail_block(error, retry_made)}
            }
            if let Some(receipt) = &created {
                div { class: "sup-created", role: "status",
                    p { "Product saved — {receipt.id} (version {receipt.version})." }
                    button {
                        class: "sup-btn sup-btn-ghost",
                        onclick: move |_| dismiss.call(()),
                        "Dismiss"
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ProductJourney(port: Arc<dyn SupplyPort>) -> Element {
    let scope = scope_key("", &port, "product-journey");
    rsx! {
        ProductJourneyScopedView { key: "{scope}", port: Port(port) }
    }
}

#[component]
fn ProductJourneyScopedView(port: Port) -> Element {
    product_journey_body(port.0)
}

fn product_journey_body(port: Arc<dyn SupplyPort>) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_products().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut query = use_signal(String::new);
    let got = list.read();
    let (items, currency, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (page.items.clone(), page.currency.clone(), None),
        View::Fail(error) => (Vec::new(), String::new(), Some(error.clone())),
        View::Wait => (Vec::new(), String::new(), None),
    };
    let waiting = (*got).is_none();
    let search_text = query.read().clone();
    let want = picked.read().clone();
    let visible = filter_products(&items, &search_text);
    let rows = visible
        .iter()
        .map(|product| product_row(product, &currency))
        .collect::<Vec<Row>>();
    let record_product = want
        .as_ref()
        .and_then(|id| product_by_id(&items, id))
        .cloned();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let on_created = Callback::new(move |id: String| {
        picked.set(Some(id));
        let mut l = list;
        l.restart();
    });
    let on_saved = Callback::new(move |_: String| {
        let mut l = list;
        l.restart();
    });
    rsx! {
        {ProductSaveJourney(port.clone(), on_created)}
        section { class: "sup-card", aria_label: "Products",
            h2 { class: "sup-h2", "Products" }
            div { class: "sup-search",
                label { class: "sup-search-label", "Search products" }
                input {
                    id: "sup-product-search",
                    class: "sup-search-input",
                    aria_label: "Search products",
                    r#type: "search",
                    value: "{search_text}",
                    placeholder: "SKU or name",
                    oninput: move |evt| query.set(evt.value()),
                }
            }
            if waiting {
                p { class: "sup-muted", "Loading…" }
            }
            if let Some(error) = &list_error {
                {fail_block(error, retry_list)}
            }
            if !waiting && list_error.is_none() && items.is_empty() {
                div { class: "sup-empty",
                    p { class: "sup-empty-title", "No products yet" }
                    p { class: "sup-muted", "Products will appear here as soon as they are created." }
                }
            }
            if !waiting && list_error.is_none() && !items.is_empty() && visible.is_empty() {
                p { class: "sup-muted", "No products match your search." }
            }
            div { class: "sup-rows",
                for row in rows.clone() {
                    button {
                        key: "{row.id}",
                        class: if want.as_ref() == Some(&row.id) { "sup-row sup-row-active" } else { "sup-row" },
                        aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                        onclick: move |_| picked.set(Some(row.id.clone())),
                        span {
                            span { class: "sup-row-title", "{row.title}" }
                            span { class: "sup-row-sub", "{row.sub}" }
                        }
                        span { class: "sup-row-tag", "{row.tag}" }
                    }
                }
            }
        }
        if let Some(id) = &want {
            section { class: "sup-card", aria_label: "Product record",
                h2 { class: "sup-h2", "Product {id}" }
                if let Some(product) = &record_product {
                    {product_detail_view(product, &currency)}
                    ProductReviseJourneyView { port: Port(port.clone()), detail: product.clone(), on_saved: on_saved.clone() }
                } else if !waiting && list_error.is_none() {
                    {not_found("Product not found")}
                } else {
                    p { class: "sup-muted", "Loading…" }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ProductList(port: Arc<dyn SupplyPort>, holding_slug: String) -> Element {
    let scope = scope_key(&holding_slug, &port, "product-list");
    rsx! {
        ProductListView { key: "{scope}", port: Port(port), holding_slug: holding_slug }
    }
}

#[component]
fn ProductListView(port: Port, holding_slug: String) -> Element {
    product_list_body(port.0, holding_slug)
}

fn product_list_body(port: Arc<dyn SupplyPort>, holding_slug: String) -> Element {
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Products", &holding_slug)}
            {ProductJourney(port)}
        }
    }
}

#[allow(non_snake_case)]
pub fn ProductRecord(port: Arc<dyn SupplyPort>, holding_slug: String, id: String) -> Element {
    let scope = scope_key(&holding_slug, &port, &id);
    rsx! {
        ProductRecordView { key: "{scope}", port: Port(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn ProductRecordView(port: Port, holding_slug: String, id: String) -> Element {
    product_record_body(port.0, holding_slug, id)
}

fn product_record_body(port: Arc<dyn SupplyPort>, holding_slug: String, id: String) -> Element {
    let mut held = use_signal(|| (port.clone(), id.clone()));
    let held_now = held.read().clone();
    if held_now.1 != id || !Arc::ptr_eq(&held_now.0, &port) {
        held.set((port.clone(), id.clone()));
    }
    let list = use_resource(move || {
        async move {
            let (p, want) = held.read().clone();
            let out = p.list_products().await;
            (want, out)
        }
    });
    let want = held.read().clone().1;
    let got = list.read();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let on_saved = Callback::new(move |_: String| {
        let mut l = list;
        l.restart();
    });
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Product", &holding_slug)}
            section { class: "sup-card", aria_label: "Product record",
                h2 { class: "sup-h2", "Product {id}" }
                match scoped_view((*got).as_ref(), &want) {
                    View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_list),
                    View::Ready(page) => {
                        match product_by_id(&page.items, &want) {
                            Some(product) => rsx! {
                                {product_detail_view(product, &page.currency)}
                                ProductReviseJourneyView { port: Port(port.clone()), detail: product.clone(), on_saved }
                            },
                            None => not_found("Product not found"),
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn WarehouseSaveJourney(port: Arc<dyn SupplyPort>, on_saved: Callback<String>) -> Element {
    let scope = scope_key("", &port, "warehouse-save");
    rsx! {
        WarehouseSaveJourneyScopedView { key: "{scope}", port: Port(port), on_saved: on_saved }
    }
}

#[component]
fn WarehouseSaveJourneyScopedView(port: Port, on_saved: Callback<String>) -> Element {
    warehouse_save_journey_body(port.0, on_saved)
}

fn warehouse_save_journey_body(port: Arc<dyn SupplyPort>, on_saved: Callback<String>) -> Element {
    let mut draft = use_signal(|| None::<(WarehouseSaveInput, String)>);
    let second = port.clone();
    let made = use_resource(move || {
        let p = second.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((input, key)) => p.save_warehouse(None, &input, &key).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut announced = use_signal(|| None::<String>);
    let mut code = use_signal(String::new);
    let mut name = use_signal(String::new);
    let mut branch = use_signal(String::new);
    let mut status = use_signal(|| "active".to_owned());
    let got_made = made.read();
    let created = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt)) if receipt.version == 1 => Some(receipt.clone()),
        _ => None,
    };
    let create_error = match view((*got_made).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving = draft.read().is_some() && (*got_made).is_none() && created.is_none();
    let replay_held = draft.read().is_some() && create_error.as_ref().is_some_and(retryable);
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            let tag = format!("{}:{}", receipt.id, receipt.version);
            if announced.read().as_deref() != Some(tag.as_str()) {
                announced.set(Some(tag));
                on_saved.call(receipt.id.clone());
            }
        }
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving {
            return;
        }
        let input = warehouse_save_input(
            &code.read().clone(),
            &name.read().clone(),
            &branch.read().clone(),
            &status.read().clone(),
            None,
        );
        let found = warehouse_save_problems(
            &input.code,
            &input.name,
            &input.branch_id,
            &input.status,
            None,
            false,
        );
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        problems.set(Vec::new());
        if let Some((held_input, _)) = &draft.read().clone() {
            if *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_warehouse_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((input, key)));
    });
    let dismiss = Callback::new(move |_: ()| draft.set(None));
    let code_now = code.read().clone();
    let name_now = name.read().clone();
    let branch_now = branch.read().clone();
    let status_now = status.read().clone();
    let problems_now = problems.read().clone();
    rsx! {
        section { class: "sup-card", aria_label: "New warehouse",
            h2 { class: "sup-h2", "New warehouse" }
            p { class: "sup-muted", "Create a warehouse master for stock in a branch." }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-warehouse-code", "Code" }
                input {
                    id: "sup-warehouse-code",
                    class: "sup-search-input",
                    r#type: "text",
                    value: "{code_now}",
                    disabled: saving,
                    placeholder: "Code",
                    oninput: move |evt| code.set(evt.value()),
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-warehouse-name", "Name" }
                input {
                    id: "sup-warehouse-name",
                    class: "sup-search-input",
                    r#type: "text",
                    value: "{name_now}",
                    disabled: saving,
                    placeholder: "Warehouse name",
                    oninput: move |evt| name.set(evt.value()),
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-warehouse-branch", "Branch" }
                input {
                    id: "sup-warehouse-branch",
                    class: "sup-search-input",
                    r#type: "text",
                    value: "{branch_now}",
                    disabled: saving,
                    placeholder: "Branch reference",
                    oninput: move |evt| branch.set(evt.value()),
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-warehouse-status", "Status" }
                select {
                    id: "sup-warehouse-status",
                    class: "sup-search-input",
                    value: "{status_now}",
                    disabled: saving,
                    onchange: move |evt| status.set(evt.value()),
                    option { value: "active", "Active" }
                    option { value: "archived", "Archived" }
                }
            }
            div { class: "sup-actions",
                button {
                    class: "sup-btn",
                    disabled: saving,
                    onclick: move |_| submit.call(()),
                    if saving { "Creating…" } else { "Create warehouse" }
                }
            }
            if !problems_now.is_empty() {
                div { class: "sup-problems", role: "alert",
                    for problem in problems_now.clone() {
                        p { class: "sup-error", "{problem}" }
                    }
                }
            }
            if saving {
                p { class: "sup-muted", "Creating your warehouse…" }
            }
            if let Some(error) = &create_error {
                {fail_block(error, retry_made)}
            }
            if let Some(receipt) = &created {
                div { class: "sup-created", role: "status",
                    p { "Warehouse created — {receipt.id} (version {receipt.version})." }
                    button {
                        class: "sup-btn sup-btn-ghost",
                        onclick: move |_| dismiss.call(()),
                        "Dismiss"
                    }
                }
            }
        }
    }
}

fn warehouse_detail_view(warehouse: &Warehouse) -> Element {
    rsx! {
        dl { class: "sup-fields",
            div { class: "sup-field", dt { "Code" } dd { "{warehouse.code}" } }
            div { class: "sup-field", dt { "Name" } dd { "{warehouse.name}" } }
            div { class: "sup-field", dt { "Branch" } dd { "{warehouse.branch_id}" } }
            div { class: "sup-field", dt { "Status" } dd { "{warehouse.status}" } }
            div { class: "sup-field", dt { "Version" } dd { "{warehouse.version}" } }
        }
    }
}

#[allow(non_snake_case)]
pub fn WarehouseReviseJourney(
    port: Arc<dyn SupplyPort>,
    warehouse: Warehouse,
    on_saved: Callback<String>,
) -> Element {
    let scope = scope_key("", &port, &format!("warehouse-revise\u{1f}{}", warehouse.id));
    rsx! {
        WarehouseReviseJourneyScopedView { key: "{scope}", port: Port(port), warehouse: warehouse, on_saved: on_saved }
    }
}

#[component]
fn WarehouseReviseJourneyScopedView(port: Port, warehouse: Warehouse, on_saved: Callback<String>) -> Element {
    warehouse_revise_journey_body(port.0, warehouse, on_saved)
}

fn warehouse_revise_journey_body(
    port: Arc<dyn SupplyPort>,
    warehouse: Warehouse,
    on_saved: Callback<String>,
) -> Element {
    let ready_now = warehouse_save_ready(&warehouse);
    let warehouse_id = warehouse.id.clone();
    let warehouse_version = warehouse.version;
    let mut draft = use_signal(|| None::<(WarehouseSaveInput, String)>);
    let second = port.clone();
    let held_id = warehouse_id.clone();
    let made = use_resource(move || {
        let p = second.clone();
        let want = held_id.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((input, key)) => {
                    p.save_warehouse(Some(&want), &input, &key).await.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut announced = use_signal(|| None::<String>);
    let mut code = use_signal(|| warehouse.code.clone());
    let mut name = use_signal(|| warehouse.name.clone());
    let mut branch = use_signal(|| warehouse.branch_id.clone());
    let mut status = use_signal(|| warehouse.status.clone());
    let got_made = made.read();
    let created = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt)) if receipt.version == warehouse_version + 1 => {
            Some(receipt.clone())
        }
        _ => None,
    };
    let create_error = match view((*got_made).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving = draft.read().is_some() && (*got_made).is_none() && created.is_none();
    let held_now = if draft.read().is_some() {
        Some(warehouse_id.clone())
    } else {
        None
    };
    let replay_held =
        warehouse_replay_held(held_now.as_deref(), &warehouse_id, create_error.as_ref());
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            let tag = format!("{}:{}", receipt.id, receipt.version);
            if announced.read().as_deref() != Some(tag.as_str()) {
                announced.set(Some(tag));
                on_saved.call(receipt.id.clone());
            }
        }
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving || !ready_now {
            return;
        }
        let input = warehouse_save_input(
            &code.read().clone(),
            &name.read().clone(),
            &branch.read().clone(),
            &status.read().clone(),
            Some(warehouse_version),
        );
        let found = warehouse_save_problems(
            &input.code,
            &input.name,
            &input.branch_id,
            &input.status,
            input.expected_version,
            true,
        );
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        problems.set(Vec::new());
        if let Some((held_input, _)) = &draft.read().clone() {
            if *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_warehouse_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((input, key)));
    });
    let dismiss = Callback::new(move |_: ()| draft.set(None));
    let code_now = code.read().clone();
    let name_now = name.read().clone();
    let branch_now = branch.read().clone();
    let status_now = status.read().clone();
    let problems_now = problems.read().clone();
    rsx! {
        section { class: "sup-card", aria_label: "Revise warehouse",
            h2 { class: "sup-h2", "Revise warehouse" }
            if !ready_now {
                p { class: "sup-muted", "Refresh the warehouse before saving." }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-warehouse-revise-code", "Code" }
                input {
                    id: "sup-warehouse-revise-code",
                    class: "sup-search-input",
                    r#type: "text",
                    value: "{code_now}",
                    disabled: saving || !ready_now,
                    placeholder: "Code",
                    oninput: move |evt| code.set(evt.value()),
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-warehouse-revise-name", "Name" }
                input {
                    id: "sup-warehouse-revise-name",
                    class: "sup-search-input",
                    r#type: "text",
                    value: "{name_now}",
                    disabled: saving || !ready_now,
                    placeholder: "Warehouse name",
                    oninput: move |evt| name.set(evt.value()),
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-warehouse-revise-branch", "Branch" }
                input {
                    id: "sup-warehouse-revise-branch",
                    class: "sup-search-input",
                    r#type: "text",
                    value: "{branch_now}",
                    disabled: saving || !ready_now,
                    placeholder: "Branch reference",
                    oninput: move |evt| branch.set(evt.value()),
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-warehouse-revise-status", "Status" }
                select {
                    id: "sup-warehouse-revise-status",
                    class: "sup-search-input",
                    value: "{status_now}",
                    disabled: saving || !ready_now,
                    onchange: move |evt| status.set(evt.value()),
                    option { value: "active", "Active" }
                    option { value: "archived", "Archived" }
                }
            }
            div { class: "sup-actions",
                button {
                    class: "sup-btn",
                    disabled: saving || !ready_now,
                    onclick: move |_| submit.call(()),
                    if saving { "Saving…" } else { "Save warehouse" }
                }
            }
            if !problems_now.is_empty() {
                div { class: "sup-problems", role: "alert",
                    for problem in problems_now.clone() {
                        p { class: "sup-error", "{problem}" }
                    }
                }
            }
            if saving {
                p { class: "sup-muted", "Saving your warehouse…" }
            }
            if let Some(error) = &create_error {
                {fail_block(error, retry_made)}
            }
            if let Some(receipt) = &created {
                div { class: "sup-created", role: "status",
                    p { "Warehouse saved — {receipt.id} (version {receipt.version})." }
                    button {
                        class: "sup-btn sup-btn-ghost",
                        onclick: move |_| dismiss.call(()),
                        "Dismiss"
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn WarehouseJourney(port: Arc<dyn SupplyPort>) -> Element {
    let scope = scope_key("", &port, "warehouse-journey");
    rsx! {
        WarehouseJourneyScopedView { key: "{scope}", port: Port(port) }
    }
}

#[component]
fn WarehouseJourneyScopedView(port: Port) -> Element {
    warehouse_journey_body(port.0)
}

fn warehouse_journey_body(port: Arc<dyn SupplyPort>) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_warehouses().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut query = use_signal(String::new);
    let got = list.read();
    let (items, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (page.items.clone(), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let search_text = query.read().clone();
    let want = picked.read().clone();
    let visible = filter_warehouses(&items, &search_text);
    let rows = visible
        .iter()
        .map(warehouse_row)
        .collect::<Vec<Row>>();
    let record_warehouse = want
        .as_ref()
        .and_then(|id| warehouse_by_id(&items, id))
        .cloned();
    let retry_list = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
    });
    let on_created = Callback::new(move |id: String| {
        picked.set(Some(id));
        let mut l = list;
        l.restart();
    });
    let on_saved = Callback::new(move |_: String| {
        let mut l = list;
        l.restart();
    });
    rsx! {
        {WarehouseSaveJourney(port.clone(), on_created)}
        section { class: "sup-card", aria_label: "Warehouses",
            h2 { class: "sup-h2", "Warehouses" }
            div { class: "sup-search",
                label { class: "sup-search-label", "Search warehouses" }
                input {
                    id: "sup-warehouse-search",
                    class: "sup-search-input",
                    aria_label: "Search warehouses",
                    r#type: "search",
                    value: "{search_text}",
                    placeholder: "Warehouse name, code or branch",
                    oninput: move |evt| query.set(evt.value()),
                }
            }
            if waiting {
                p { class: "sup-muted", "Loading…" }
            }
            if let Some(error) = &list_error {
                {fail_block(error, retry_list)}
            }
            if !waiting && list_error.is_none() && items.is_empty() {
                div { class: "sup-empty",
                    p { class: "sup-empty-title", "No warehouses yet" }
                    p { class: "sup-muted", "Warehouses will appear here as soon as they are created." }
                }
            }
            if !waiting && list_error.is_none() && !items.is_empty() && visible.is_empty() {
                p { class: "sup-muted", "No warehouses match your search." }
            }
            div { class: "sup-rows",
                for row in rows.clone() {
                    button {
                        key: "{row.id}",
                        class: if want.as_ref() == Some(&row.id) { "sup-row sup-row-active" } else { "sup-row" },
                        aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                        onclick: move |_| picked.set(Some(row.id.clone())),
                        span {
                            span { class: "sup-row-title", "{row.title}" }
                            span { class: "sup-row-sub", "{row.sub}" }
                        }
                        span { class: "sup-row-tag", "{row.tag}" }
                    }
                }
            }
        }
        if let Some(id) = &want {
            section { class: "sup-card", aria_label: "Warehouse record",
                h2 { class: "sup-h2", "Warehouse {id}" }
                if let Some(warehouse) = &record_warehouse {
                    {warehouse_detail_view(warehouse)}
                    WarehouseReviseJourneyView { port: Port(port.clone()), detail: warehouse.clone(), on_saved: on_saved.clone() }
                } else if !waiting && list_error.is_none() {
                    {not_found("Warehouse not found")}
                } else {
                    p { class: "sup-muted", "Loading…" }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn WarehouseList(port: Arc<dyn SupplyPort>, holding_slug: String) -> Element {
    let scope = scope_key(&holding_slug, &port, "warehouse-list");
    rsx! {
        WarehouseListView { key: "{scope}", port: Port(port), holding_slug: holding_slug }
    }
}

#[component]
fn WarehouseListView(port: Port, holding_slug: String) -> Element {
    warehouse_list_body(port.0, holding_slug)
}

fn warehouse_list_body(port: Arc<dyn SupplyPort>, holding_slug: String) -> Element {
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Warehouses", &holding_slug)}
            {WarehouseJourney(port)}
        }
    }
}

#[allow(non_snake_case)]
pub fn WarehouseRecord(port: Arc<dyn SupplyPort>, holding_slug: String, id: String) -> Element {
    let scope = scope_key(&holding_slug, &port, &id);
    rsx! {
        WarehouseRecordView { key: "{scope}", port: Port(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn WarehouseRecordView(port: Port, holding_slug: String, id: String) -> Element {
    warehouse_record_body(port.0, holding_slug, id)
}

fn warehouse_record_body(port: Arc<dyn SupplyPort>, holding_slug: String, id: String) -> Element {
    let mut held = use_signal(|| (port.clone(), id.clone()));
    let held_now = held.read().clone();
    if held_now.1 != id || !Arc::ptr_eq(&held_now.0, &port) {
        held.set((port.clone(), id.clone()));
    }
    let list = use_resource(move || {
        async move {
            let (p, want) = held.read().clone();
            let out = p.list_warehouses().await;
            (want, out)
        }
    });
    let want = held.read().clone().1;
    let got = list.read();
    let retry_list = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
    });
    let on_saved = Callback::new(move |_: String| {
        let mut l = list;
        l.restart();
    });
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Warehouse", &holding_slug)}
            section { class: "sup-card", aria_label: "Warehouse record",
                h2 { class: "sup-h2", "Warehouse {id}" }
                match scoped_view((*got).as_ref(), &want) {
                    View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_list),
                    View::Ready(page) => {
                        match warehouse_by_id(&page.items, &want) {
                            Some(warehouse) => rsx! {
                                {warehouse_detail_view(warehouse)}
                                WarehouseReviseJourneyView { port: Port(port.clone()), detail: warehouse.clone(), on_saved }
                            },
                            None => not_found("Warehouse not found"),
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn QualityHoldCreateJourney(
    port: Arc<dyn SupplyPort>,
    workspace: QualityWorkspace,
    on_created: Callback<String>,
) -> Element {
    let scope = scope_key("", &port, "quality-hold-create");
    rsx! {
        QualityHoldCreateJourneyScopedView { key: "{scope}", port: Port(port), workspace: workspace, on_created: on_created }
    }
}

#[component]
fn QualityHoldCreateJourneyScopedView(port: Port, workspace: QualityWorkspace, on_created: Callback<String>) -> Element {
    quality_hold_create_journey_body(port.0, workspace, on_created)
}

fn quality_hold_create_journey_body(
    port: Arc<dyn SupplyPort>,
    workspace: QualityWorkspace,
    on_created: Callback<String>,
) -> Element {
    let mut draft = use_signal(|| None::<(QualityHoldCreateInput, String)>);
    let second = port.clone();
    let made = use_resource(move || {
        let p = second.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((input, key)) => p.create_quality_hold(&input, &key).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut announced = use_signal(|| None::<String>);
    let mut stock_pick = use_signal(String::new);
    let mut lot_pick = use_signal(String::new);
    let mut due_date = use_signal(String::new);
    let mut reason = use_signal(String::new);
    if !workspace.can_hold {
        return rsx! {
            section { class: "sup-card", aria_label: "New quality hold",
                h2 { class: "sup-h2", "New quality hold" }
                p { class: "sup-muted", "Your current assignment cannot place quality holds." }
            }
        };
    }
    let stock_now = stock_pick.read().clone();
    let (warehouse_now, product_now) = match stock_now.split_once('\u{1f}') {
        Some((product, warehouse)) => (warehouse.to_owned(), product.to_owned()),
        None => (String::new(), String::new()),
    };
    let lot_options = quality_lot_options(&workspace, &warehouse_now, &product_now);
    let got_made = made.read();
    let held_now = draft.read().clone();
    let created = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt))
            if matches!(&held_now, Some((_, key)) if format!("quality-{key}") == receipt.id)
                && receipt.version >= 1 =>
        {
            Some(receipt.clone())
        }
        _ => None,
    };
    let create_error = match view((*got_made).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving = draft.read().is_some() && (*got_made).is_none() && created.is_none();
    let replay_held = draft.read().is_some() && create_error.as_ref().is_some_and(retryable);
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            if format!("quality-{}", draft.read().as_ref().map(|(_, key)| key.clone()).unwrap_or_default())
                == receipt.id
            {
                let tag = format!("{}:{}", receipt.id, receipt.version);
                if announced.read().as_deref() != Some(tag.as_str()) {
                    announced.set(Some(tag));
                    on_created.call(receipt.id.clone());
                }
            }
        }
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let workspace_now = workspace.clone();
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving {
            return;
        }
        let pick = stock_pick.read().clone();
        let (product, warehouse) = match pick.split_once('\u{1f}') {
            Some((product, warehouse)) => (product.to_owned(), warehouse.to_owned()),
            None => (String::new(), String::new()),
        };
        let lot = lot_pick.read().clone();
        let found = quality_create_problems(
            &workspace_now,
            &warehouse,
            &product,
            Some(&lot),
            &due_date.read().clone(),
            &reason.read().clone(),
        );
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        let Some(input) = quality_create_input(
            &workspace_now,
            &warehouse,
            &product,
            Some(&lot),
            &due_date.read().clone(),
            &reason.read().clone(),
        ) else {
            problems.set(vec!["Choose stock to hold.".to_owned()]);
            return;
        };
        problems.set(Vec::new());
        if let Some((held_input, _)) = &draft.read().clone() {
            if *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_quality_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((input, key)));
    });
    let dismiss = Callback::new(move |_: ()| draft.set(None));
    let lot_now = lot_pick.read().clone();
    let due_now = due_date.read().clone();
    let reason_now = reason.read().clone();
    let problems_now = problems.read().clone();
    let stock_options = quality_stock_options(&workspace);
    rsx! {
        section { class: "sup-card", aria_label: "New quality hold",
            h2 { class: "sup-h2", "New quality hold" }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-quality-stock", "Stock" }
                select {
                    id: "sup-quality-stock",
                    class: "sup-search-input",
                    value: "{stock_now}",
                    disabled: saving,
                    onchange: move |evt| {
                        stock_pick.set(evt.value());
                        lot_pick.set(String::new());
                    },
                    option { value: "", "Select stock" }
                    for (id, name) in stock_options {
                        option { key: "{id}", value: "{id}", "{name}" }
                    }
                }
            }
            if !lot_options.is_empty() {
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-quality-lot", "Lot or serial (optional)" }
                    select {
                        id: "sup-quality-lot",
                        class: "sup-search-input",
                        value: "{lot_now}",
                        disabled: saving,
                        onchange: move |evt| lot_pick.set(evt.value()),
                        option { value: "", "Whole product quantity" }
                        for (id, name) in lot_options {
                            option { key: "{id}", value: "{id}", "{name}" }
                        }
                    }
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-quality-due", "Review due date" }
                input {
                    id: "sup-quality-due",
                    class: "sup-search-input",
                    r#type: "date",
                    value: "{due_now}",
                    disabled: saving,
                    oninput: move |evt| due_date.set(evt.value()),
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-quality-reason", "Hold reason" }
                textarea {
                    id: "sup-quality-reason",
                    class: "sup-search-input",
                    rows: "3",
                    value: "{reason_now}",
                    disabled: saving,
                    placeholder: "Why is this stock being held?",
                    oninput: move |evt| reason.set(evt.value()),
                }
            }
            div { class: "sup-actions",
                button {
                    class: "sup-btn",
                    disabled: saving,
                    onclick: move |_| submit.call(()),
                    if saving { "Creating…" } else { "Place hold" }
                }
            }
            if !problems_now.is_empty() {
                div { class: "sup-problems", role: "alert",
                    for problem in problems_now.clone() {
                        p { class: "sup-error", "{problem}" }
                    }
                }
            }
            if saving {
                p { class: "sup-muted", "Placing your quality hold…" }
            }
            if let Some(error) = &create_error {
                {fail_block(error, retry_made)}
            }
            if let Some(receipt) = &created {
                div { class: "sup-created", role: "status",
                    p { "Quality hold placed — {receipt.id} ({receipt.status}, version {receipt.version})." }
                    button {
                        class: "sup-btn sup-btn-ghost",
                        onclick: move |_| dismiss.call(()),
                        "Dismiss"
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn QualityJourney(port: Arc<dyn SupplyPort>) -> Element {
    let scope = scope_key("", &port, "quality-journey");
    rsx! {
        QualityJourneyScopedView { key: "{scope}", port: Port(port) }
    }
}

#[component]
fn QualityJourneyScopedView(port: Port) -> Element {
    quality_journey_body(port.0)
}

fn quality_journey_body(port: Arc<dyn SupplyPort>) -> Element {
    let first = port.clone();
    let workspace_src = use_resource(move || {
        let p = first.clone();
        async move { p.get_quality_workspace().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let detail_src = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            let out = match &want {
                Some(id) => p.get_quality_detail(id).await,
                None => Ok(None),
            };
            (want.unwrap_or_default(), out)
        }
    });
    let mut query = use_signal(String::new);
    let got = workspace_src.read();
    let got_detail = detail_src.read();
    let want_hold = picked.read().clone();
    let detail_scope = want_hold.clone().unwrap_or_default();
    let retry = Callback::new(move |_: ()| {
        let mut r = workspace_src;
        r.restart();
    });
    let retry_detail = Callback::new(move |_: ()| {
        let mut r = detail_src;
        r.restart();
    });
    let on_created = Callback::new(move |_: String| {
        let mut r = workspace_src;
        r.restart();
    });
    let on_spec_saved = Callback::new(move |_: String| {
        let mut r = workspace_src;
        r.restart();
    });
    let on_acted = Callback::new(move |_: String| {
        let mut r = workspace_src;
        r.restart();
        let mut d = detail_src;
        d.restart();
    });
    let search_text = query.read().clone();
    let workspace_now = match view((*got).as_ref()) {
        View::Ready(workspace) => Some(workspace.clone()),
        _ => None,
    };
    rsx! {
        section { class: "sup-card", aria_label: "Quality holds",
            h2 { class: "sup-h2", "Quality holds" }
            div { class: "sup-search",
                label { class: "sup-search-label", "Search quality holds" }
                input {
                    id: "sup-quality-search",
                    class: "sup-search-input",
                    aria_label: "Search quality holds",
                    r#type: "search",
                    value: "{search_text}",
                    placeholder: "Product, warehouse, lot or status",
                    oninput: move |evt| query.set(evt.value()),
                }
            }
            match view((*got).as_ref()) {
                View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                View::Fail(error) => fail_block(error, retry),
                View::Ready(workspace) => {
                    let visible = filter_quality_holds(&workspace.holds, &search_text);
                    let rows = visible.iter().map(quality_row).collect::<Vec<Row>>();
                    rsx! {
                        if workspace.holds.is_empty() {
                            div { class: "sup-empty",
                                p { class: "sup-empty-title", "No quality holds" }
                                p { class: "sup-muted", "Quality holds will appear here as soon as they are placed." }
                            }
                        }
                        if !workspace.holds.is_empty() && visible.is_empty() {
                            p { class: "sup-muted", "No quality holds match your search." }
                        }
                        div { class: "sup-rows",
                            for row in rows {
                                button {
                                    key: "{row.id}",
                                    class: if want_hold.as_ref() == Some(&row.id) { "sup-row sup-row-active" } else { "sup-row" },
                                    aria_pressed: if want_hold.as_ref() == Some(&row.id) { "true" } else { "false" },
                                    onclick: move |_| picked.set(Some(row.id.clone())),
                                    span {
                                        span { class: "sup-row-title", "{row.title}" }
                                        span { class: "sup-row-sub", "{row.sub}" }
                                    }
                                    span { class: "sup-row-tag", "{row.tag}" }
                                }
                            }
                        }
                    }
                }
            }
        }
        if let Some(id) = &want_hold {
            section { class: "sup-card", aria_label: "Quality hold record",
                h2 { class: "sup-h2", "Hold {id}" }
                match scoped_view((*got_detail).as_ref(), &detail_scope) {
                    View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_detail),
                    View::Ready(Some(detail)) => rsx! {
                        QualityRecordSectionsView { port: Port(port.clone()), detail: detail.clone(), on_acted }
                    },
                    View::Ready(None) => not_found("Quality hold not found"),
                }
            }
        }
        if let Some(workspace) = &workspace_now {
            QualityHoldCreateJourneyView { port: Port(port.clone()), workspace: workspace.clone(), on_created }
        }
        QualityAlertsJourneyView { port: Port(port.clone()) }
        if let Some(workspace) = &workspace_now {
            if workspace.can_manage_specs {
                QualitySpecJourneyView { port: Port(port.clone()), workspace: workspace.clone(), on_saved: on_spec_saved }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn QualityInspectJourney(
    port: Arc<dyn SupplyPort>,
    detail: QualityDetail,
    on_acted: Callback<String>,
) -> Element {
    let scope = scope_key("", &port, &format!("quality-inspect\u{1f}{}", detail.hold.id));
    rsx! {
        QualityInspectJourneyScopedView { key: "{scope}", port: Port(port), detail: detail, on_acted: on_acted }
    }
}

#[component]
fn QualityInspectJourneyScopedView(port: Port, detail: QualityDetail, on_acted: Callback<String>) -> Element {
    quality_inspect_journey_body(port.0, detail, on_acted)
}

fn quality_inspect_journey_body(
    port: Arc<dyn SupplyPort>,
    detail: QualityDetail,
    on_acted: Callback<String>,
) -> Element {
    let mut draft = use_signal(|| None::<(String, QualityInspectInput, String)>);
    let second = port.clone();
    let made = use_resource(move || {
        let p = second.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((hold_id, input, key)) => {
                    p.inspect_quality_hold(&hold_id, &input, &key).await.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut announced = use_signal(|| None::<String>);
    let mut evidence = use_signal(String::new);
    let mut result = use_signal(|| "pass".to_owned());
    let mut measurements = use_signal(|| {
        detail
            .spec_metrics
            .iter()
            .map(|metric| (metric.id.clone(), String::new()))
            .collect::<Vec<(String, String)>>()
    });
    let hold_id_now = detail.hold.id.clone();
    let got_made = made.read();
    let held_now = draft.read().clone();
    let held_for_hold = held_now.as_ref().map(|(held_id, _, _)| held_id.clone()) == Some(hold_id_now.clone());
    let decided = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt)) if held_for_hold => {
            let owned = receipt.hold_id.as_deref().unwrap_or(&receipt.id);
            if owned == hold_id_now && receipt.version == detail.hold.version + 1 {
                Some(receipt.clone())
            } else {
                None
            }
        }
        _ => None,
    };
    let act_error = if held_for_hold {
        match view((*got_made).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        }
    } else {
        None
    };
    let saving = held_for_hold && (*got_made).is_none() && decided.is_none();
    let replay_held = held_for_hold && act_error.as_ref().is_some_and(retryable);
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            let tag = format!("{}:{}", receipt.id, receipt.version);
            if announced.read().as_deref() != Some(tag.as_str()) {
                announced.set(Some(tag));
                on_acted.call(receipt.id.clone());
            }
        }
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let detail_now = detail.clone();
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving {
            return;
        }
        let has_metrics = !detail_now.spec_metrics.is_empty();
        let chosen_result = result.read().clone();
        let input = quality_inspect_input(
            detail_now.hold.version,
            if has_metrics { None } else { Some(chosen_result.as_str()) },
            &evidence.read().clone(),
            &measurements.read().clone(),
        );
        let pairs: Vec<(String, String)> = input
            .measurements
            .iter()
            .map(|item| (item.metric_id.clone(), item.value.clone()))
            .collect();
        let found = quality_inspect_problems(
            &detail_now,
            input.result.as_deref(),
            &input.evidence,
            &pairs,
        );
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        problems.set(Vec::new());
        if let Some((held_id, held_input, _)) = &draft.read().clone() {
            if *held_id == detail_now.hold.id && *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_quality_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((detail_now.hold.id.clone(), input, key)));
    });
    let evidence_now = evidence.read().clone();
    let result_now = result.read().clone();
    let measurements_now = measurements.read().clone();
    let problems_now = problems.read().clone();
    let has_metrics = !detail.spec_metrics.is_empty();
    rsx! {
        div {
            h3 { class: "sup-h3", "Inspect hold" }
            if let Some(receipt) = &decided {
                div { class: "sup-created", role: "status",
                    p { "Inspection recorded — {receipt.status} (version {receipt.version})." }
                }
            } else if !detail.hold.decision.can_inspect {
                p { class: "sup-muted", "This hold cannot be inspected from your current assignment. {detail.hold.next_action}" }
            } else {
                if has_metrics {
                    for metric in detail.spec_metrics.clone() {
                        div { class: "sup-form-field", key: "{metric.id}",
                            label { class: "sup-search-label", r#for: "sup-measure-{metric.id}", "{metric.label} ({metric.unit})" }
                            input {
                                id: "sup-measure-{metric.id}",
                                class: "sup-search-input",
                                r#type: "text",
                                inputmode: "decimal",
                                value: "{measurements_now.iter().find(|(id, _)| *id == metric.id).map(|(_, value)| value.clone()).unwrap_or_default()}",
                                disabled: saving,
                                placeholder: "Measured value",
                                oninput: move |evt| {
                                    let mut next = measurements.read().clone();
                                    if let Some(row) = next.iter_mut().find(|(id, _)| *id == metric.id) {
                                        row.1 = evt.value();
                                    }
                                    measurements.set(next);
                                },
                            }
                        }
                    }
                } else {
                    div { class: "sup-form-field",
                        label { class: "sup-search-label", r#for: "sup-inspect-result", "Result" }
                        select {
                            id: "sup-inspect-result",
                            class: "sup-search-input",
                            value: "{result_now}",
                            disabled: saving,
                            onchange: move |evt| result.set(evt.value()),
                            option { value: "pass", "Pass" }
                            option { value: "fail", "Fail" }
                        }
                    }
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-inspect-evidence", "Evidence" }
                    textarea {
                        id: "sup-inspect-evidence",
                        class: "sup-search-input",
                        rows: "3",
                        value: "{evidence_now}",
                        disabled: saving,
                        placeholder: "What evidence supports this inspection?",
                        oninput: move |evt| evidence.set(evt.value()),
                    }
                }
                div { class: "sup-actions",
                    button {
                        class: "sup-btn",
                        disabled: saving,
                        onclick: move |_| submit.call(()),
                        if saving { "Recording…" } else { "Record inspection" }
                    }
                }
                if !problems_now.is_empty() {
                    div { class: "sup-problems", role: "alert",
                        for problem in problems_now.clone() {
                            p { class: "sup-error", "{problem}" }
                        }
                    }
                }
                if saving {
                    p { class: "sup-muted", "Recording your inspection…" }
                }
                if let Some(error) = &act_error {
                    {fail_block(error, retry_made)}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn QualityReleaseJourney(
    port: Arc<dyn SupplyPort>,
    detail: QualityDetail,
    on_acted: Callback<String>,
) -> Element {
    let scope = scope_key("", &port, &format!("quality-release\u{1f}{}", detail.hold.id));
    rsx! {
        QualityReleaseJourneyScopedView { key: "{scope}", port: Port(port), detail: detail, on_acted: on_acted }
    }
}

#[component]
fn QualityReleaseJourneyScopedView(port: Port, detail: QualityDetail, on_acted: Callback<String>) -> Element {
    quality_release_journey_body(port.0, detail, on_acted)
}

fn quality_release_journey_body(
    port: Arc<dyn SupplyPort>,
    detail: QualityDetail,
    on_acted: Callback<String>,
) -> Element {
    let mut draft = use_signal(|| None::<(String, QualityReleaseInput, String)>);
    let second = port.clone();
    let made = use_resource(move || {
        let p = second.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((hold_id, input, key)) => {
                    p.release_quality_hold(&hold_id, &input, &key).await.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut announced = use_signal(|| None::<String>);
    let mut reason = use_signal(String::new);
    let hold_id_now = detail.hold.id.clone();
    let got_made = made.read();
    let held_now = draft.read().clone();
    let held_for_hold = held_now.as_ref().map(|(held_id, _, _)| held_id.clone()) == Some(hold_id_now.clone());
    let decided = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt)) if held_for_hold => {
            let owned = receipt.hold_id.as_deref().unwrap_or(&receipt.id);
            if owned == hold_id_now && receipt.version == detail.hold.version + 1 {
                Some(receipt.clone())
            } else {
                None
            }
        }
        _ => None,
    };
    let act_error = if held_for_hold {
        match view((*got_made).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        }
    } else {
        None
    };
    let saving = held_for_hold && (*got_made).is_none() && decided.is_none();
    let replay_held = held_for_hold && act_error.as_ref().is_some_and(retryable);
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            let tag = format!("{}:{}", receipt.id, receipt.version);
            if announced.read().as_deref() != Some(tag.as_str()) {
                announced.set(Some(tag));
                on_acted.call(receipt.id.clone());
            }
        }
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let detail_now = detail.clone();
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving {
            return;
        }
        let input = quality_release_input(detail_now.hold.version, &reason.read().clone());
        let found = quality_release_problems(input.expected_version, &input.reason);
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        problems.set(Vec::new());
        if let Some((held_id, held_input, _)) = &draft.read().clone() {
            if *held_id == detail_now.hold.id && *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_quality_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((detail_now.hold.id.clone(), input, key)));
    });
    let reason_now = reason.read().clone();
    let problems_now = problems.read().clone();
    rsx! {
        div {
            h3 { class: "sup-h3", "Release hold" }
            if let Some(receipt) = &decided {
                div { class: "sup-created", role: "status",
                    p { "Hold released — {receipt.status} (version {receipt.version})." }
                }
            } else if !detail.hold.decision.can_release {
                p { class: "sup-muted", "This hold cannot be released from your current assignment. {detail.hold.next_action}" }
            } else {
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-quality-release-reason", "Release reason" }
                    textarea {
                        id: "sup-quality-release-reason",
                        class: "sup-search-input",
                        rows: "3",
                        value: "{reason_now}",
                        disabled: saving,
                        placeholder: "Why is this stock cleared for release?",
                        oninput: move |evt| reason.set(evt.value()),
                    }
                }
                div { class: "sup-actions",
                    button {
                        class: "sup-btn",
                        disabled: saving,
                        onclick: move |_| submit.call(()),
                        if saving { "Releasing…" } else { "Release hold" }
                    }
                }
                if !problems_now.is_empty() {
                    div { class: "sup-problems", role: "alert",
                        for problem in problems_now.clone() {
                            p { class: "sup-error", "{problem}" }
                        }
                    }
                }
                if saving {
                    p { class: "sup-muted", "Releasing your quality hold…" }
                }
                if let Some(error) = &act_error {
                    {fail_block(error, retry_made)}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn QualityDispositionJourney(
    port: Arc<dyn SupplyPort>,
    detail: QualityDetail,
    on_acted: Callback<String>,
) -> Element {
    let scope = scope_key("", &port, &format!("quality-disposition\u{1f}{}", detail.hold.id));
    rsx! {
        QualityDispositionJourneyScopedView { key: "{scope}", port: Port(port), detail: detail, on_acted: on_acted }
    }
}

#[component]
fn QualityDispositionJourneyScopedView(port: Port, detail: QualityDetail, on_acted: Callback<String>) -> Element {
    quality_disposition_journey_body(port.0, detail, on_acted)
}

fn quality_disposition_journey_body(
    port: Arc<dyn SupplyPort>,
    detail: QualityDetail,
    on_acted: Callback<String>,
) -> Element {
    let mut draft = use_signal(|| None::<(String, QualityDispositionInput, String)>);
    let second = port.clone();
    let made = use_resource(move || {
        let p = second.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((hold_id, input, key)) => {
                    p.dispose_quality_hold(&hold_id, &input, &key).await.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut announced = use_signal(|| None::<String>);
    let mut disposition_date = use_signal(String::new);
    let initial_quantity = detail
        .hold
        .held_quantity_milli
        .map(plain_milli)
        .unwrap_or_default();
    let mut quantity = use_signal(move || initial_quantity.clone());
    let mut reason = use_signal(String::new);
    let hold_id_now = detail.hold.id.clone();
    let got_made = made.read();
    let held_now = draft.read().clone();
    let held_for_hold = held_now.as_ref().map(|(held_id, _, _)| held_id.clone()) == Some(hold_id_now.clone());
    let decided = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt)) if held_for_hold => {
            if receipt.id == hold_id_now && receipt.version == detail.hold.version + 1 {
                Some(receipt.clone())
            } else {
                None
            }
        }
        _ => None,
    };
    let act_error = if held_for_hold {
        match view((*got_made).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        }
    } else {
        None
    };
    let saving = held_for_hold && (*got_made).is_none() && decided.is_none();
    let replay_held = held_for_hold && act_error.as_ref().is_some_and(retryable);
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            let tag = format!("{}:{}", receipt.id, receipt.version);
            if announced.read().as_deref() != Some(tag.as_str()) {
                announced.set(Some(tag));
                on_acted.call(receipt.id.clone());
            }
        }
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let detail_now = detail.clone();
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving {
            return;
        }
        let input = quality_disposition_input(
            detail_now.hold.version,
            &disposition_date.read().clone(),
            &quantity.read().clone(),
            &reason.read().clone(),
        );
        let found = quality_disposition_problems(
            input.expected_version,
            &input.disposition_date,
            &input.quantity,
            &input.reason,
            detail_now.hold.held_quantity_milli,
        );
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        problems.set(Vec::new());
        if let Some((held_id, held_input, _)) = &draft.read().clone() {
            if *held_id == detail_now.hold.id && *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_quality_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((detail_now.hold.id.clone(), input, key)));
    });
    let date_now = disposition_date.read().clone();
    let quantity_now = quantity.read().clone();
    let reason_now = reason.read().clone();
    let problems_now = problems.read().clone();
    let unit_now = if detail.hold.product_unit.trim().is_empty() {
        "units".to_owned()
    } else {
        detail.hold.product_unit.clone()
    };
    rsx! {
        div {
            h3 { class: "sup-h3", "Request controlled scrap" }
            if let Some(receipt) = &decided {
                div { class: "sup-created", role: "status",
                    p { "Controlled scrap requested — {receipt.status} (version {receipt.version}). Finance will review and post the inventory and accounting adjustment; the stock stays quarantined until approval." }
                }
            } else if !detail.hold.decision.can_disposition {
                p { class: "sup-muted", "This hold cannot be sent for controlled scrap from your current assignment. {detail.hold.next_action}" }
            } else {
                p { class: "sup-muted", "Finance will review and post the inventory and accounting adjustment. The stock stays quarantined until approval. Any quantity not included in this request remains quarantined in a linked hold." }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-quality-disposition-date", "Scrap date" }
                    input {
                        id: "sup-quality-disposition-date",
                        class: "sup-search-input",
                        r#type: "date",
                        value: "{date_now}",
                        disabled: saving,
                        onchange: move |evt| disposition_date.set(evt.value()),
                    }
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-quality-disposition-quantity", "Quantity to scrap · {unit_now}" }
                    input {
                        id: "sup-quality-disposition-quantity",
                        class: "sup-search-input",
                        r#type: "text",
                        inputmode: "decimal",
                        value: "{quantity_now}",
                        disabled: saving,
                        placeholder: "0.001",
                        oninput: move |evt| quantity.set(evt.value()),
                    }
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-quality-disposition-reason", "Disposition evidence and reason" }
                    textarea {
                        id: "sup-quality-disposition-reason",
                        class: "sup-search-input",
                        rows: "3",
                        value: "{reason_now}",
                        disabled: saving,
                        placeholder: "Destruction, scrap, return-to-supplier, or other controlled disposition records.",
                        oninput: move |evt| reason.set(evt.value()),
                    }
                }
                div { class: "sup-actions",
                    button {
                        class: "sup-btn",
                        disabled: saving,
                        onclick: move |_| submit.call(()),
                        if saving { "Sending…" } else { "Send scrap request to Finance" }
                    }
                }
                if !problems_now.is_empty() {
                    div { class: "sup-problems", role: "alert",
                        for problem in problems_now.clone() {
                            p { class: "sup-error", "{problem}" }
                        }
                    }
                }
                if saving {
                    p { class: "sup-muted", "Sending your scrap request…" }
                }
                if let Some(error) = &act_error {
                    {fail_block(error, retry_made)}
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn QualityCancelJourney(
    port: Arc<dyn SupplyPort>,
    detail: QualityDetail,
    on_acted: Callback<String>,
) -> Element {
    let scope = scope_key("", &port, &format!("quality-cancel\u{1f}{}", detail.hold.id));
    rsx! {
        QualityCancelJourneyScopedView { key: "{scope}", port: Port(port), detail: detail, on_acted: on_acted }
    }
}

#[component]
fn QualityCancelJourneyScopedView(port: Port, detail: QualityDetail, on_acted: Callback<String>) -> Element {
    quality_cancel_journey_body(port.0, detail, on_acted)
}

fn quality_cancel_journey_body(
    port: Arc<dyn SupplyPort>,
    detail: QualityDetail,
    on_acted: Callback<String>,
) -> Element {
    let mut draft = use_signal(|| None::<(String, QualityCancelInput, String)>);
    let second = port.clone();
    let made = use_resource(move || {
        let p = second.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((hold_id, input, key)) => {
                    p.cancel_quality_hold(&hold_id, &input, &key).await.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut announced = use_signal(|| None::<String>);
    let mut action = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let hold_id_now = detail.hold.id.clone();
    let options_now = quality_cancel_actions(&detail.hold);
    let action_raw = action.read().clone();
    let effective_action = if options_now.iter().any(|(value, _)| value == &action_raw) {
        action_raw.clone()
    } else {
        options_now.first().map(|(value, _)| value.clone()).unwrap_or_default()
    };
    let got_made = made.read();
    let held_now = draft.read().clone();
    let held_for_hold = held_now.as_ref().map(|(held_id, _, _)| held_id.clone()) == Some(hold_id_now.clone());
    let decided = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt)) if held_for_hold => {
            let owned = receipt.hold_id.as_deref().unwrap_or(&receipt.id);
            if owned == hold_id_now && receipt.version == detail.hold.version + 1 {
                Some(receipt.clone())
            } else {
                None
            }
        }
        _ => None,
    };
    let act_error = if held_for_hold {
        match view((*got_made).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        }
    } else {
        None
    };
    let saving = held_for_hold && (*got_made).is_none() && decided.is_none();
    let replay_held = held_for_hold && act_error.as_ref().is_some_and(retryable);
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            let tag = format!("{}:{}", receipt.id, receipt.version);
            if announced.read().as_deref() != Some(tag.as_str()) {
                announced.set(Some(tag));
                on_acted.call(receipt.id.clone());
            }
        }
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let detail_now = detail.clone();
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving {
            return;
        }
        let options = quality_cancel_actions(&detail_now.hold);
        let raw_action = action.read().clone();
        let chosen = if options.iter().any(|(value, _)| value == &raw_action) {
            raw_action
        } else {
            options.first().map(|(value, _)| value.clone()).unwrap_or_default()
        };
        let input = quality_cancel_input(&chosen, detail_now.hold.version, &reason.read().clone());
        let found = quality_cancel_problems(&input.action, input.expected_version, &input.reason);
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        problems.set(Vec::new());
        if let Some((held_id, held_input, _)) = &draft.read().clone() {
            if *held_id == detail_now.hold.id && *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_quality_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((detail_now.hold.id.clone(), input, key)));
    });
    let reason_now = reason.read().clone();
    let problems_now = problems.read().clone();
    rsx! {
        div {
            h3 { class: "sup-h3", "Cancel hold" }
            if let Some(receipt) = &decided {
                div { class: "sup-created", role: "status",
                    p { "Cancellation recorded — {receipt.status} (version {receipt.version})." }
                }
            } else if options_now.is_empty() {
                p { class: "sup-muted", "This hold cannot be cancelled from your current assignment. {detail.hold.next_action}" }
            } else {
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-quality-cancel-action", "Action" }
                    select {
                        id: "sup-quality-cancel-action",
                        class: "sup-search-input",
                        value: "{effective_action}",
                        disabled: saving,
                        onchange: move |evt| action.set(evt.value()),
                        for (value, label) in options_now.clone() {
                            option { key: "{value}", value: "{value}", "{label}" }
                        }
                    }
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-quality-cancel-reason", "Reason" }
                    textarea {
                        id: "sup-quality-cancel-reason",
                        class: "sup-search-input",
                        rows: "3",
                        value: "{reason_now}",
                        disabled: saving,
                        placeholder: "Why is this cancellation being recorded?",
                        oninput: move |evt| reason.set(evt.value()),
                    }
                }
                div { class: "sup-actions",
                    button {
                        class: "sup-btn",
                        disabled: saving,
                        onclick: move |_| submit.call(()),
                        if saving { "Recording…" } else { "Record cancellation" }
                    }
                }
                if !problems_now.is_empty() {
                    div { class: "sup-problems", role: "alert",
                        for problem in problems_now.clone() {
                            p { class: "sup-error", "{problem}" }
                        }
                    }
                }
                if saving {
                    p { class: "sup-muted", "Recording your cancellation…" }
                }
                if let Some(error) = &act_error {
                    {fail_block(error, retry_made)}
                }
            }
        }
    }
}

#[component]
fn QualityRecordSectionsView(
    port: Port,
    detail: QualityDetail,
    on_acted: Callback<String>,
) -> Element {
    quality_record_sections(port.0, detail, on_acted)
}

#[component]
fn QualityHoldCreateJourneyView(
    port: Port,
    workspace: QualityWorkspace,
    on_created: Callback<String>,
) -> Element {
    QualityHoldCreateJourney(port.0, workspace, on_created)
}

#[component]
fn QualityAlertsJourneyView(port: Port) -> Element {
    QualityAlertsJourney(port.0)
}

#[component]
fn QualitySpecJourneyView(
    port: Port,
    workspace: QualityWorkspace,
    on_saved: Callback<String>,
) -> Element {
    QualitySpecJourney(port.0, workspace, on_saved)
}

fn quality_record_sections(
    port: Arc<dyn SupplyPort>,
    detail: QualityDetail,
    on_acted: Callback<String>,
) -> Element {
    let hold = &detail.hold;
    rsx! {
        dl { class: "sup-fields",
            div { class: "sup-field", dt { "Product" } dd { "{hold.product_name}" } }
            div { class: "sup-field", dt { "Warehouse" } dd { "{hold.warehouse_name}" } }
            div { class: "sup-field", dt { "Status" } dd { "{hold.status}" } }
            div { class: "sup-field", dt { "Due" } dd { "{hold.due_date}" } }
            div { class: "sup-field", dt { "Reason" } dd { "{hold.reason}" } }
            div { class: "sup-field", dt { "Next step" } dd { "{hold.next_action}" } }
        }
        if !detail.inspections.is_empty() {
            h3 { class: "sup-h3", "Inspections" }
            div { class: "sup-rows",
                for row in detail.inspections.clone() {
                    div {
                        key: "{row.id}",
                        class: "sup-row",
                        span {
                            span { class: "sup-row-title", "{row.result}" }
                            span { class: "sup-row-sub", "{row.evidence}" }
                        }
                        span { class: "sup-row-tag", "{row.inspected_by}" }
                    }
                }
            }
        }
        QualityInspectJourneyView { port: Port(port.clone()), detail: detail.clone(), on_acted: on_acted.clone() }
        QualityReleaseJourneyView { port: Port(port.clone()), detail: detail.clone(), on_acted: on_acted.clone() }
        QualityDispositionJourneyView { port: Port(port.clone()), detail: detail.clone(), on_acted: on_acted.clone() }
        QualityCancelJourneyView { port: Port(port.clone()), detail: detail.clone(), on_acted: on_acted.clone() }
        QualityCancellationHistoryJourneyView { port: Port(port.clone()), hold_id: detail.hold.id.clone() }
    }
}

#[allow(non_snake_case)]
#[allow(non_snake_case)]
pub fn QualitySpecCreateJourney(
    port: Arc<dyn SupplyPort>,
    workspace: QualityWorkspace,
    on_saved: Callback<String>,
) -> Element {
    let scope = scope_key("", &port, "quality-spec-create");
    rsx! {
        QualitySpecCreateJourneyScopedView { key: "{scope}", port: Port(port), workspace: workspace, on_saved: on_saved }
    }
}

#[component]
fn QualitySpecCreateJourneyScopedView(port: Port, workspace: QualityWorkspace, on_saved: Callback<String>) -> Element {
    quality_spec_create_journey_body(port.0, workspace, on_saved)
}

fn quality_spec_create_journey_body(
    port: Arc<dyn SupplyPort>,
    workspace: QualityWorkspace,
    on_saved: Callback<String>,
) -> Element {
    let mut draft = use_signal(|| None::<(QualitySpecSaveInput, String)>);
    let second = port.clone();
    let made = use_resource(move || {
        let p = second.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((input, key)) => p.save_quality_spec(None, &input, &key).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut announced = use_signal(|| None::<String>);
    let mut product_pick = use_signal(String::new);
    let mut name = use_signal(String::new);
    let mut metrics_text = use_signal(String::new);
    let got_made = made.read();
    let held_now = draft.read().clone();
    let created = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt))
            if matches!(&held_now, Some((_, key)) if format!("quality-spec-{key}") == receipt.id)
                && receipt.status == "draft"
                && receipt.version == 1 =>
        {
            Some(receipt.clone())
        }
        _ => None,
    };
    let save_error = match view((*got_made).as_ref()) {
        View::Fail(error) if held_now.is_some() => Some(error.clone()),
        _ => None,
    };
    let saving = held_now.is_some() && (*got_made).is_none() && created.is_none();
    let replay_held = held_now.is_some() && save_error.as_ref().is_some_and(retryable);
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            if format!(
                "quality-spec-{}",
                draft.read().as_ref().map(|(_, key)| key.clone()).unwrap_or_default()
            ) == receipt.id
            {
                let tag = format!("{}:{}", receipt.id, receipt.version);
                if announced.read().as_deref() != Some(tag.as_str()) {
                    announced.set(Some(tag));
                    on_saved.call(receipt.id.clone());
                }
            }
        }
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let workspace_now = workspace.clone();
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving {
            return;
        }
        let picked = product_pick.read().clone();
        let name_now = name.read().clone();
        let lines_now = metrics_text.read().clone();
        let metrics = match quality_spec_metric_lines(&lines_now) {
            Ok(metrics) => metrics,
            Err(message) => {
                problems.set(vec![message]);
                return;
            }
        };
        let found = quality_spec_save_problems(
            &workspace_now.products,
            &picked,
            &name_now,
            &metrics,
        );
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        let input = quality_spec_save_input(&picked, &name_now, None, &metrics);
        problems.set(Vec::new());
        if let Some((held_input, _)) = &draft.read().clone() {
            if *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_quality_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((input, key)));
    });
    let dismiss = Callback::new(move |_: ()| draft.set(None));
    let product_now = product_pick.read().clone();
    let name_now = name.read().clone();
    let metrics_now = metrics_text.read().clone();
    let problems_now = problems.read().clone();
    rsx! {
        div {
            h3 { class: "sup-h3", "New inspection specification" }
            p { class: "sup-muted", "A different Company Quality manager must activate the measurable acceptance limits before new holds use them." }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-quality-spec-product", "Product" }
                select {
                    id: "sup-quality-spec-product",
                    class: "sup-search-input",
                    value: "{product_now}",
                    disabled: saving,
                    onchange: move |evt| product_pick.set(evt.value()),
                    option { value: "", "Choose product" }
                    for product in workspace.products.clone() {
                        option { key: "{product.id}", value: "{product.id}", "{product.sku} · {product.name}" }
                    }
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-quality-spec-name", "Specification name" }
                input {
                    id: "sup-quality-spec-name",
                    class: "sup-search-input",
                    value: "{name_now}",
                    disabled: saving,
                    placeholder: "Storage temperature control",
                    oninput: move |evt| name.set(evt.value()),
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-quality-spec-metrics", "Measurements" }
                textarea {
                    id: "sup-quality-spec-metrics",
                    class: "sup-search-input",
                    rows: "4",
                    value: "{metrics_now}",
                    disabled: saving,
                    placeholder: "temperature | Storage temperature | °C | 2 | 8",
                    oninput: move |evt| metrics_text.set(evt.value()),
                }
                p { class: "sup-muted", "One measurement per line: code | label | unit | minimum | maximum. Leave one limit blank for a one-sided check." }
            }
            div { class: "sup-actions",
                button {
                    class: "sup-btn",
                    disabled: saving,
                    onclick: move |_| submit.call(()),
                    if saving { "Saving…" } else { "Save draft specification" }
                }
            }
            if !problems_now.is_empty() {
                div { class: "sup-problems", role: "alert",
                    for problem in problems_now.clone() {
                        p { class: "sup-error", "{problem}" }
                    }
                }
            }
            if saving {
                p { class: "sup-muted", "Saving your draft specification…" }
            }
            if let Some(error) = &save_error {
                {fail_block(error, retry_made)}
            }
            if let Some(receipt) = &created {
                div { class: "sup-created", role: "status",
                    p { "Draft specification saved — {receipt.id} (version {receipt.version})." }
                    button {
                        class: "sup-btn sup-btn-ghost",
                        onclick: move |_| dismiss.call(()),
                        "Dismiss"
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn QualitySpecReviseJourney(
    port: Arc<dyn SupplyPort>,
    spec: QualitySpec,
    workspace: QualityWorkspace,
    on_saved: Callback<String>,
) -> Element {
    let scope = scope_key("", &port, "quality-spec-revise");
    rsx! {
        QualitySpecReviseJourneyScopedView { key: "{scope}", port: Port(port), spec: spec, workspace: workspace, on_saved: on_saved }
    }
}

#[component]
fn QualitySpecReviseJourneyScopedView(port: Port, spec: QualitySpec, workspace: QualityWorkspace, on_saved: Callback<String>) -> Element {
    quality_spec_revise_journey_body(port.0, spec, workspace, on_saved)
}

fn quality_spec_revise_journey_body(
    port: Arc<dyn SupplyPort>,
    spec: QualitySpec,
    workspace: QualityWorkspace,
    on_saved: Callback<String>,
) -> Element {
    let seed_name = spec.name.clone();
    let seed_metrics = quality_spec_lines_text(&quality_spec_metrics_for(&workspace, &spec.id));
    let mut draft = use_signal(|| None::<(String, QualitySpecSaveInput, String)>);
    let second = port.clone();
    let made = use_resource(move || {
        let p = second.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((spec_id, input, key)) => {
                    p.save_quality_spec(Some(&spec_id), &input, &key).await.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut announced = use_signal(|| None::<String>);
    let mut name = use_signal(|| seed_name.clone());
    let mut metrics_text = use_signal(|| seed_metrics.clone());
    let spec_id_now = spec.id.clone();
    let got_made = made.read();
    let held_now = draft.read().clone();
    let held_for_spec = held_now.as_ref().map(|(held_id, _, _)| held_id.clone()) == Some(spec_id_now.clone());
    let saved = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt)) if held_for_spec => {
            if receipt.id == spec_id_now
                && receipt.status == "draft"
                && receipt.version == spec.version + 1
            {
                Some(receipt.clone())
            } else {
                None
            }
        }
        _ => None,
    };
    let save_error = if held_for_spec {
        match view((*got_made).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        }
    } else {
        None
    };
    let saving = held_for_spec && (*got_made).is_none() && saved.is_none();
    let replay_held = held_for_spec && save_error.as_ref().is_some_and(retryable);
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            let tag = format!("{}:{}", receipt.id, receipt.version);
            if announced.read().as_deref() != Some(tag.as_str()) {
                announced.set(Some(tag));
                on_saved.call(receipt.id.clone());
            }
        }
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let spec_now = spec.clone();
    let products_now = workspace.products.clone();
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving {
            return;
        }
        let name_now = name.read().clone();
        let lines_now = metrics_text.read().clone();
        let metrics = match quality_spec_metric_lines(&lines_now) {
            Ok(metrics) => metrics,
            Err(message) => {
                problems.set(vec![message]);
                return;
            }
        };
        let mut found = quality_spec_save_problems(
            &products_now,
            &spec_now.product_id,
            &name_now,
            &metrics,
        );
        if spec_now.version < 1 {
            found.push("Refresh the draft specification before editing.".to_owned());
        }
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        let input = quality_spec_save_input(
            &spec_now.product_id,
            &name_now,
            Some(spec_now.version),
            &metrics,
        );
        problems.set(Vec::new());
        if let Some((held_id, held_input, _)) = &draft.read().clone() {
            if *held_id == spec_now.id && *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_quality_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((spec_now.id.clone(), input, key)));
    });
    let name_now = name.read().clone();
    let metrics_now = metrics_text.read().clone();
    let problems_now = problems.read().clone();
    rsx! {
        div {
            h3 { class: "sup-h3", "Revise {spec.product_name} · {spec.name}" }
            p { class: "sup-muted", "Only a draft specification can be revised. Its product cannot change; create a separate specification for another product." }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-quality-spec-revise-name", "Specification name" }
                input {
                    id: "sup-quality-spec-revise-name",
                    class: "sup-search-input",
                    value: "{name_now}",
                    disabled: saving,
                    oninput: move |evt| name.set(evt.value()),
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-quality-spec-revise-metrics", "Measurements" }
                textarea {
                    id: "sup-quality-spec-revise-metrics",
                    class: "sup-search-input",
                    rows: "4",
                    value: "{metrics_now}",
                    disabled: saving,
                    oninput: move |evt| metrics_text.set(evt.value()),
                }
                p { class: "sup-muted", "One measurement per line: code | label | unit | minimum | maximum. Leave one limit blank for a one-sided check." }
            }
            div { class: "sup-actions",
                button {
                    class: "sup-btn",
                    disabled: saving,
                    onclick: move |_| submit.call(()),
                    if saving { "Saving…" } else { "Save revised draft" }
                }
            }
            if !problems_now.is_empty() {
                div { class: "sup-problems", role: "alert",
                    for problem in problems_now.clone() {
                        p { class: "sup-error", "{problem}" }
                    }
                }
            }
            if saving {
                p { class: "sup-muted", "Saving your revised draft…" }
            }
            if let Some(error) = &save_error {
                {fail_block(error, retry_made)}
            }
            if let Some(receipt) = &saved {
                div { class: "sup-created", role: "status",
                    p { "Draft specification revised — version {receipt.version}." }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn QualitySpecTransitionJourney(
    port: Arc<dyn SupplyPort>,
    spec: QualitySpec,
    on_saved: Callback<String>,
) -> Element {
    let scope = scope_key("", &port, "quality-spec-transition");
    rsx! {
        QualitySpecTransitionJourneyScopedView { key: "{scope}", port: Port(port), spec: spec, on_saved: on_saved }
    }
}

#[component]
fn QualitySpecTransitionJourneyScopedView(port: Port, spec: QualitySpec, on_saved: Callback<String>) -> Element {
    quality_spec_transition_journey_body(port.0, spec, on_saved)
}

fn quality_spec_transition_journey_body(
    port: Arc<dyn SupplyPort>,
    spec: QualitySpec,
    on_saved: Callback<String>,
) -> Element {
    let mut draft = use_signal(|| None::<(String, QualitySpecActionInput, String)>);
    let second = port.clone();
    let made = use_resource(move || {
        let p = second.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((spec_id, input, key)) => {
                    p.transition_quality_spec(&spec_id, &input, &key).await.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut announced = use_signal(|| None::<String>);
    let mut action = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let spec_id_now = spec.id.clone();
    let options_now = quality_spec_actions(&spec);
    let action_raw = action.read().clone();
    let effective_action = if options_now.iter().any(|(value, _)| value == &action_raw) {
        action_raw.clone()
    } else {
        options_now.first().map(|(value, _)| value.clone()).unwrap_or_default()
    };
    let got_made = made.read();
    let held_now = draft.read().clone();
    let held_for_spec = held_now.as_ref().map(|(held_id, _, _)| held_id.clone()) == Some(spec_id_now.clone());
    let decided = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt)) if held_for_spec => {
            let want_status = held_now
                .as_ref()
                .map(|(_, input, _)| if input.action == "activate" { "active" } else { "cancelled" })
                .unwrap_or_default();
            if receipt.id == spec_id_now
                && receipt.version == spec.version + 1
                && receipt.status == want_status
            {
                Some(receipt.clone())
            } else {
                None
            }
        }
        _ => None,
    };
    let act_error = if held_for_spec {
        match view((*got_made).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        }
    } else {
        None
    };
    let saving = held_for_spec && (*got_made).is_none() && decided.is_none();
    let replay_held = held_for_spec && act_error.as_ref().is_some_and(retryable);
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            let tag = format!("{}:{}", receipt.id, receipt.version);
            if announced.read().as_deref() != Some(tag.as_str()) {
                announced.set(Some(tag));
                on_saved.call(receipt.id.clone());
            }
        }
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let spec_now = spec.clone();
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving {
            return;
        }
        let options = quality_spec_actions(&spec_now);
        let raw_action = action.read().clone();
        let chosen = if options.iter().any(|(value, _)| value == &raw_action) {
            raw_action
        } else {
            options.first().map(|(value, _)| value.clone()).unwrap_or_default()
        };
        let input = quality_spec_action_input(&chosen, spec_now.version, &reason.read().clone());
        let found = quality_spec_action_problems(&input.action, input.expected_version, &input.reason);
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        problems.set(Vec::new());
        if let Some((held_id, held_input, _)) = &draft.read().clone() {
            if *held_id == spec_now.id && *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_quality_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((spec_now.id.clone(), input, key)));
    });
    let reason_now = reason.read().clone();
    let problems_now = problems.read().clone();
    rsx! {
        div {
            h3 { class: "sup-h3", "Review specification" }
            if let Some(receipt) = &decided {
                div { class: "sup-created", role: "status",
                    p { "Specification decision recorded — {receipt.status} (version {receipt.version})." }
                }
            } else if options_now.is_empty() {
                p { class: "sup-muted", "Only a draft specification can be activated or cancelled." }
            } else {
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-quality-spec-action", "Decision" }
                    select {
                        id: "sup-quality-spec-action",
                        class: "sup-search-input",
                        value: "{effective_action}",
                        disabled: saving,
                        onchange: move |evt| action.set(evt.value()),
                        for (value, label) in options_now.clone() {
                            option { key: "{value}", value: "{value}", "{label}" }
                        }
                    }
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-quality-spec-reason", "Independent review reason" }
                    textarea {
                        id: "sup-quality-spec-reason",
                        class: "sup-search-input",
                        rows: "3",
                        value: "{reason_now}",
                        disabled: saving,
                        placeholder: "Why is this specification being decided?",
                        oninput: move |evt| reason.set(evt.value()),
                    }
                }
                div { class: "sup-actions",
                    button {
                        class: "sup-btn",
                        disabled: saving,
                        onclick: move |_| submit.call(()),
                        if saving { "Recording…" } else { "Record specification decision" }
                    }
                }
                if !problems_now.is_empty() {
                    div { class: "sup-problems", role: "alert",
                        for problem in problems_now.clone() {
                            p { class: "sup-error", "{problem}" }
                        }
                    }
                }
                if saving {
                    p { class: "sup-muted", "Recording your specification decision…" }
                }
                if let Some(error) = &act_error {
                    {fail_block(error, retry_made)}
                }
            }
        }
    }
}

#[component]
fn QualitySpecReviseJourneyView(
    port: Port,
    spec: QualitySpec,
    workspace: QualityWorkspace,
    on_saved: Callback<String>,
) -> Element {
    QualitySpecReviseJourney(port.0, spec, workspace, on_saved)
}

#[component]
fn QualitySpecTransitionJourneyView(
    port: Port,
    spec: QualitySpec,
    on_saved: Callback<String>,
) -> Element {
    QualitySpecTransitionJourney(port.0, spec, on_saved)
}

#[allow(non_snake_case)]
pub fn QualitySpecJourney(
    port: Arc<dyn SupplyPort>,
    workspace: QualityWorkspace,
    on_saved: Callback<String>,
) -> Element {
    let scope = scope_key("", &port, "quality-spec-journey");
    rsx! {
        QualitySpecJourneyScopedView { key: "{scope}", port: Port(port), workspace: workspace, on_saved: on_saved }
    }
}

#[component]
fn QualitySpecJourneyScopedView(port: Port, workspace: QualityWorkspace, on_saved: Callback<String>) -> Element {
    quality_spec_journey_body(port.0, workspace, on_saved)
}

fn quality_spec_journey_body(
    port: Arc<dyn SupplyPort>,
    workspace: QualityWorkspace,
    on_saved: Callback<String>,
) -> Element {
    let revise_pick = use_signal(|| None::<String>);
    let rows = quality_spec_rows(&workspace);
    let want_revise = revise_pick.read().clone();
    rsx! {
        section { class: "sup-card", aria_label: "Inspection specifications",
            h2 { class: "sup-h2", "Inspection specifications" }
            {QualitySpecCreateJourney(port.clone(), workspace.clone(), on_saved.clone())}
            if !workspace.specifications.is_empty() {
                div { class: "sup-rows",
                    for row in rows {
                        div {
                            key: "{row.id}",
                            class: "sup-row",
                            span {
                                span { class: "sup-row-title", "{row.title}" }
                                span { class: "sup-row-sub", "{row.sub}" }
                            }
                            span { class: "sup-row-tag", "{row.tag}" }
                        }
                    }
                }
                for spec in workspace.specifications.clone() {
                    div {
                        key: "spec-{spec.id}",
                        class: "sup-spec-item",
                        h3 { class: "sup-h3", "{spec.product_name} · {spec.name}" }
                        p { class: "sup-muted", "{spec.status} · version {spec.version}" }
                        if spec.status == "draft" {
                            div { class: "sup-actions",
                                button {
                                    class: "sup-btn sup-btn-ghost",
                                    aria_pressed: if want_revise.as_ref() == Some(&spec.id) { "true" } else { "false" },
                                    onclick: move |_| {
                                        let id = spec.id.clone();
                                        let mut picked = revise_pick;
                                        if picked.read().as_deref() == Some(id.as_str()) {
                                            picked.set(None);
                                        } else {
                                            picked.set(Some(id));
                                        }
                                    },
                                    if want_revise.as_ref() == Some(&spec.id) { "Close draft revision" } else { "Revise draft" }
                                }
                            }
                            if want_revise.as_ref() == Some(&spec.id) {
                                QualitySpecReviseJourneyView { port: Port(port.clone()), spec: spec.clone(), workspace: workspace.clone(), on_saved: on_saved.clone() }
                            }
                            QualitySpecTransitionJourneyView { port: Port(port.clone()), spec: spec.clone(), on_saved: on_saved.clone() }
                        }
                    }
                }
            } else {
                p { class: "sup-muted", "No inspection specifications yet. Save a draft to measure quality holds against it." }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn QualityCancellationHistoryJourney(
    port: Arc<dyn SupplyPort>,
    hold_id: String,
) -> Element {
    let scope = scope_key("", &port, &hold_id);
    rsx! {
        QualityCancellationHistoryJourneyScopedView { key: "{scope}", port: Port(port), hold_id: hold_id }
    }
}

#[component]
fn QualityCancellationHistoryJourneyScopedView(port: Port, hold_id: String) -> Element {
    quality_cancellation_history_journey_body(port.0, hold_id)
}

fn quality_cancellation_history_journey_body(
    port: Arc<dyn SupplyPort>,
    hold_id: String,
) -> Element {
    let initial_hold = hold_id.clone();
    let mut state = use_signal(|| (initial_hold.clone(), None::<QualityCancellationCursor>));
    let mut accumulated = use_signal(|| None::<QualityCancellationPage>);
    let mut applied = use_signal(|| None::<String>);
    let mut changed = use_signal(|| false);
    let second = port.clone();
    let history = use_resource(move || {
        let p = second.clone();
        let wanted_hold = initial_hold.clone();
        async move {
            let (held_hold, cursor) = state.read().clone();
            if held_hold != wanted_hold {
                return Ok(None);
            }
            p.list_quality_cancellations(&wanted_hold, cursor.as_ref())
                .await
                .map(Some)
        }
    });
    let hold_for_reset = hold_id.clone();
    use_effect(move || {
        let held = state.read().0.clone();
        if held != hold_for_reset {
            state.set((hold_for_reset.clone(), None));
            accumulated.set(None);
            applied.set(None);
            changed.set(false);
        }
    });
    let hold_for_apply = hold_id.clone();
    use_effect(move || {
        let got = history.read();
        if let View::Ready(Some(Some(page))) = view((*got).as_ref()) {
            let (held_hold, cursor) = state.read().clone();
            if held_hold != hold_for_apply {
                return;
            }
            let tag = format!(
                "{}:{}:{}:{}:{}",
                page.head_version,
                page.history_revision,
                page.items.len(),
                page.items.first().map(|item| item.id.clone()).unwrap_or_default(),
                page.items.last().map(|item| item.id.clone()).unwrap_or_default()
            );
            let already = applied.read().as_deref() == Some(tag.as_str());
            if already {
                return;
            }
            match &cursor {
                None => {
                    applied.set(Some(tag));
                    accumulated.set(Some(page.clone()));
                }
                Some(_) => {
                    let current = accumulated.read().clone();
                    match current
                        .and_then(|held| quality_cancellation_merge(&held, &page))
                    {
                        Some(merged) => {
                            applied.set(Some(tag));
                            accumulated.set(Some(merged));
                        }
                        None => {
                            applied.set(Some(tag));
                            changed.set(true);
                        }
                    }
                }
            }
        }
    });
    let retry_history = Callback::new(move |_: ()| {
        let mut r = history;
        r.restart();
    });
    let reload = Callback::new(move |_: ()| {
        let held_hold = state.read().0.clone();
        changed.set(false);
        applied.set(None);
        accumulated.set(None);
        state.set((held_hold, None));
        let mut r = history;
        r.restart();
    });
    let hold_for_more = hold_id.clone();
    let load_more = Callback::new(move |_: ()| {
        let current = accumulated.read().clone();
        let Some(page) = current else { return };
        let Some(cursor) = quality_cancellation_cursor(&page) else { return };
        state.set((hold_for_more.clone(), Some(cursor)));
    });
    let got_history = history.read();
    let page_error = match view((*got_history).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let waiting = (*got_history).is_none();
    let current_hold_matches = state.read().0 == hold_id;
    let shown = if current_hold_matches {
        accumulated.read().clone()
    } else {
        None
    };
    let changed_now = current_hold_matches && changed.read().clone();
    let rows = shown
        .as_ref()
        .map(|page| quality_cancellation_rows(&page.items))
        .unwrap_or_default();
    let has_more = shown.as_ref().is_some_and(|page| page.next_before.is_some());
    rsx! {
        div {
            h3 { class: "sup-h3", "Cancellation history" }
            if changed_now || page_error.as_ref().is_some_and(quality_history_changed) {
                div { class: "sup-problems", role: "alert",
                    p { class: "sup-error", "Cancellation history changed. Reload it to see the current history." }
                }
                div { class: "sup-actions",
                    button {
                        class: "sup-btn",
                        onclick: move |_| reload.call(()),
                        "Reload history"
                    }
                }
            } else if waiting && shown.is_none() {
                p { class: "sup-muted", "Loading…" }
            } else if let Some(error) = &page_error {
                if shown.is_some() {
                    {fail_block(error, retry_history)}
                } else {
                    match view((*got_history).as_ref()) {
                        View::Ready(Some(None)) => not_found("Quality hold not found"),
                        _ => rsx! { {fail_block(error, retry_history)} },
                    }
                }
            } else if let Some(page) = &shown {
                if page.items.is_empty() {
                    p { class: "sup-muted", "No cancellation history for this hold yet." }
                } else {
                    div { class: "sup-rows",
                        for row in rows.clone() {
                            div {
                                key: "{row.id}",
                                class: "sup-row",
                                span {
                                    span { class: "sup-row-title", "{row.title}" }
                                    span { class: "sup-row-sub", "{row.sub}" }
                                }
                                span { class: "sup-row-tag", "{row.tag}" }
                            }
                        }
                    }
                }
                if waiting {
                    p { class: "sup-muted", "Loading more…" }
                }
                if has_more {
                    div { class: "sup-actions",
                        button {
                            class: "sup-btn sup-btn-ghost",
                            disabled: waiting,
                            onclick: move |_| load_more.call(()),
                            if waiting { "Loading…" } else { "Load more" }
                        }
                    }
                }
            } else {
                match view((*got_history).as_ref()) {
                    View::Ready(Some(None)) => not_found("Quality hold not found"),
                    View::Ready(Some(Some(_))) => rsx! { p { class: "sup-muted", "Loading…" } },
                    _ => rsx! { p { class: "sup-muted", "Loading…" } },
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn QualityAlertAckJourney(
    port: Arc<dyn SupplyPort>,
    alert: QualityAlertRow,
    on_acknowledged: Callback<String>,
) -> Element {
    let scope = scope_key("", &port, "quality-alert-ack");
    rsx! {
        QualityAlertAckJourneyScopedView { key: "{scope}", port: Port(port), alert: alert, on_acknowledged: on_acknowledged }
    }
}

#[component]
fn QualityAlertAckJourneyScopedView(port: Port, alert: QualityAlertRow, on_acknowledged: Callback<String>) -> Element {
    quality_alert_ack_journey_body(port.0, alert, on_acknowledged)
}

fn quality_alert_ack_journey_body(
    port: Arc<dyn SupplyPort>,
    alert: QualityAlertRow,
    on_acknowledged: Callback<String>,
) -> Element {
    let mut draft = use_signal(|| None::<(String, QualityAlertAckInput, String)>);
    let second = port.clone();
    let made = use_resource(move || {
        let p = second.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((alert_id, input, key)) => p
                    .acknowledge_quality_alert(&alert_id, &input, &key)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut announced = use_signal(|| None::<String>);
    let mut reason = use_signal(String::new);
    let alert_id_now = alert.id.clone();
    let got_made = made.read();
    let held_now = draft.read().clone();
    let held_for_alert = held_now.as_ref().map(|(held_id, _, _)| held_id.clone()) == Some(alert_id_now.clone());
    let decided = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt)) if held_for_alert => {
            if receipt.id == alert_id_now && receipt.version == alert.version + 1 {
                Some(receipt.clone())
            } else {
                None
            }
        }
        _ => None,
    };
    let act_error = if held_for_alert {
        match view((*got_made).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        }
    } else {
        None
    };
    let saving = held_for_alert && (*got_made).is_none() && decided.is_none();
    let replay_held = held_for_alert && act_error.as_ref().is_some_and(retryable);
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            let tag = format!("{}:{}", receipt.id, receipt.version);
            if announced.read().as_deref() != Some(tag.as_str()) {
                announced.set(Some(tag));
                on_acknowledged.call(receipt.id.clone());
            }
        }
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let alert_now = alert.clone();
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving {
            return;
        }
        let input = quality_alert_ack_input(alert_now.version, &reason.read().clone());
        let found = quality_alert_ack_problems(&alert_now, input.expected_version, &input.reason);
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        problems.set(Vec::new());
        if let Some((held_id, held_input, _)) = &draft.read().clone() {
            if *held_id == alert_now.id && *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_quality_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((alert_now.id.clone(), input, key)));
    });
    let reason_now = reason.read().clone();
    let problems_now = problems.read().clone();
    let blocked = if let Some(by) = &alert.acknowledged_by {
        Some(format!("This escalation was acknowledged by {by}."))
    } else if matches!(alert.status.as_str(), "released" | "cancelled" | "disposed") {
        Some("This escalation belongs to a closed quality hold.".to_owned())
    } else if !alert.can_ack {
        Some(
            "A quality inspector or manager must acknowledge this escalation from your current assignment."
                .to_owned(),
        )
    } else {
        None
    };
    rsx! {
        div {
            h3 { class: "sup-h3", "Acknowledge escalation" }
            if let Some(receipt) = &decided {
                div { class: "sup-created", role: "status",
                    p { "Escalation acknowledged — version {receipt.version} by {receipt.acknowledged_by}." }
                }
            } else if let Some(text) = &blocked {
                p { class: "sup-muted", "{text}" }
            } else {
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-quality-alert-ack-reason", "Acknowledgement reason" }
                    textarea {
                        id: "sup-quality-alert-ack-reason",
                        class: "sup-search-input",
                        rows: "3",
                        value: "{reason_now}",
                        disabled: saving,
                        placeholder: "Who is taking responsibility for this escalation?",
                        oninput: move |evt| reason.set(evt.value()),
                    }
                }
                div { class: "sup-actions",
                    button {
                        class: "sup-btn",
                        disabled: saving,
                        onclick: move |_| submit.call(()),
                        if saving { "Acknowledging…" } else { "Acknowledge escalation" }
                    }
                }
                if !problems_now.is_empty() {
                    div { class: "sup-problems", role: "alert",
                        for problem in problems_now.clone() {
                            p { class: "sup-error", "{problem}" }
                        }
                    }
                }
                if saving {
                    p { class: "sup-muted", "Acknowledging your quality escalation…" }
                }
                if let Some(error) = &act_error {
                    {fail_block(error, retry_made)}
                }
            }
        }
    }
}

fn quality_alert_detail_view(alert: &QualityAlertRow) -> Element {
    rsx! {
        dl { class: "sup-fields",
            div { class: "sup-field", dt { "Product" } dd {
                if alert.product_name.trim().is_empty() {
                    "{alert.hold_id}"
                } else {
                    "{alert.product_name}"
                }
            } }
            div { class: "sup-field", dt { "Warehouse" } dd { "{alert.warehouse_name}" } }
            div { class: "sup-field", dt { "Phase" } dd { "{alert.phase}" } }
            div { class: "sup-field", dt { "Hold status" } dd { "{alert.status}" } }
            div { class: "sup-field", dt { "Due date" } dd { "{alert.due_date}" } }
            div { class: "sup-field", dt { "Version" } dd { "{alert.version}" } }
            div { class: "sup-field", dt { "Hold" } dd { "{alert.hold_id}" } }
            if let Some(by) = &alert.acknowledged_by {
                div { class: "sup-field", dt { "Acknowledged by" } dd { "{by}" } }
            }
            if let Some(text) = &alert.reason {
                div { class: "sup-field", dt { "Acknowledgement reason" } dd { "{text}" } }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn QualityAlertsJourney(port: Arc<dyn SupplyPort>) -> Element {
    let scope = scope_key("", &port, "quality-alerts");
    rsx! {
        QualityAlertsJourneyScopedView { key: "{scope}", port: Port(port) }
    }
}

#[component]
fn QualityAlertsJourneyScopedView(port: Port) -> Element {
    quality_alerts_journey_body(port.0)
}

fn quality_alerts_journey_body(port: Arc<dyn SupplyPort>) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_quality_alerts().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut query = use_signal(String::new);
    let got = list.read();
    let (page_items, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (page.items.clone(), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let picked_alert = want.as_ref().and_then(|id| {
        page_items.iter().find(|item| &item.id == id).cloned()
    });
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let on_acknowledged = Callback::new(move |_: String| {
        let mut r = list;
        r.restart();
    });
    let search_text = query.read().clone();
    let visible = filter_quality_alerts(&page_items, &search_text);
    let rows = quality_alert_rows(&visible);
    rsx! {
        section { class: "sup-card", aria_label: "Quality escalations",
            h2 { class: "sup-h2", "Quality escalations" }
            div { class: "sup-search",
                label { class: "sup-search-label", "Search quality escalations" }
                input {
                    id: "sup-quality-alert-search",
                    class: "sup-search-input",
                    aria_label: "Search quality escalations",
                    r#type: "search",
                    value: "{search_text}",
                    placeholder: "Product, warehouse, phase or status",
                    oninput: move |evt| query.set(evt.value()),
                }
            }
            if waiting {
                p { class: "sup-muted", "Loading…" }
            }
            if let Some(error) = &list_error {
                {fail_block(error, retry_list)}
            }
            if !waiting && list_error.is_none() && page_items.is_empty() {
                div { class: "sup-empty",
                    p { class: "sup-empty-title", "No quality escalations" }
                    p { class: "sup-muted", "Due-soon and overdue quality holds will appear here for acknowledgement." }
                }
            }
            if !waiting && list_error.is_none() && !page_items.is_empty() && visible.is_empty() {
                p { class: "sup-muted", "No quality escalations match your search." }
            }
            div { class: "sup-rows",
                for row in rows.clone() {
                    button {
                        key: "{row.id}",
                        class: if want.as_ref() == Some(&row.id) { "sup-row sup-row-active" } else { "sup-row" },
                        aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                        onclick: move |_| picked.set(Some(row.id.clone())),
                        span {
                            span { class: "sup-row-title", "{row.title}" }
                            span { class: "sup-row-sub", "{row.sub}" }
                        }
                        span { class: "sup-row-tag", "{row.tag}" }
                    }
                }
            }
        }
        if let Some(id) = &want {
            section { class: "sup-card", aria_label: "Quality escalation record",
                h2 { class: "sup-h2", "Escalation {id}" }
                if let Some(alert) = &picked_alert {
                    {quality_alert_detail_view(alert)}
                    QualityAlertAckJourneyView { port: Port(port.clone()), detail: alert.clone(), on_acknowledged }
                } else if !waiting && list_error.is_none() {
                    {not_found("Quality escalation not found")}
                } else {
                    p { class: "sup-muted", "Loading…" }
                }
            }
        }
    }
}

pub fn QualityHoldList(port: Arc<dyn SupplyPort>, holding_slug: String) -> Element {
    let scope = scope_key(&holding_slug, &port, "quality-hold-list");
    rsx! {
        QualityHoldListView { key: "{scope}", port: Port(port), holding_slug: holding_slug }
    }
}

#[component]
fn QualityHoldListView(port: Port, holding_slug: String) -> Element {
    quality_hold_list_body(port.0, holding_slug)
}

fn quality_hold_list_body(port: Arc<dyn SupplyPort>, holding_slug: String) -> Element {
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Quality holds", &holding_slug)}
            {QualityJourney(port)}
        }
    }
}

#[allow(non_snake_case)]
pub fn QualityHoldRecord(port: Arc<dyn SupplyPort>, holding_slug: String, id: String) -> Element {
    let scope = scope_key(&holding_slug, &port, &id);
    rsx! {
        QualityHoldRecordView { key: "{scope}", port: Port(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn QualityHoldRecordView(port: Port, holding_slug: String, id: String) -> Element {
    quality_hold_record_body(port.0, holding_slug, id)
}

fn quality_hold_record_body(port: Arc<dyn SupplyPort>, holding_slug: String, id: String) -> Element {
    let mut held = use_signal(|| (port.clone(), id.clone()));
    let held_now = held.read().clone();
    if held_now.1 != id || !Arc::ptr_eq(&held_now.0, &port) {
        held.set((port.clone(), id.clone()));
    }
    let record = use_resource(move || {
        async move {
            let (p, want) = held.read().clone();
            let out = p.get_quality_detail(&want).await;
            (want, out)
        }
    });
    let want = held.read().clone().1;
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let on_acted = Callback::new(move |_: String| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Quality hold", &holding_slug)}
            section { class: "sup-card", aria_label: "Quality hold record",
                match scoped_view((*got).as_ref(), &want) {
                    View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! {
                        QualityRecordSectionsView { port: Port(port.clone()), detail: detail.clone(), on_acted }
                    },
                    View::Ready(None) => not_found("Quality hold not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn LandedCreateJourney(port: Arc<dyn SupplyPort>, on_created: Callback<String>) -> Element {
    let scope = scope_key("", &port, "landed-create");
    rsx! {
        LandedCreateJourneyScopedView { key: "{scope}", port: Port(port), on_created: on_created }
    }
}

#[component]
fn LandedCreateJourneyScopedView(port: Port, on_created: Callback<String>) -> Element {
    landed_create_journey_body(port.0, on_created)
}

fn landed_create_journey_body(port: Arc<dyn SupplyPort>, on_created: Callback<String>) -> Element {
    let mut wanted = use_signal(|| None::<String>);
    let first = port.clone();
    let options_src = use_resource(move || {
        let p = first.clone();
        async move {
            let want = wanted.read().clone();
            let out = match &want {
                Some(id) => p.list_landed_options(id).await.map(Some),
                None => Ok(None),
            };
            (want.unwrap_or_default(), out)
        }
    });
    let mut draft = use_signal(|| None::<(LandedCreateInput, String)>);
    let second = port.clone();
    let made = use_resource(move || {
        let p = second.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((input, key)) => p.create_landed_cost(&input, &key).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut announced = use_signal(|| None::<String>);
    let mut receipt_id = use_signal(String::new);
    let mut cost_date = use_signal(String::new);
    let mut description = use_signal(String::new);
    let mut allocation = use_signal(|| "quantity".to_owned());
    let mut amount = use_signal(String::new);
    let mut credit = use_signal(String::new);
    let got_options = options_src.read();
    let wanted_scope = wanted.read().clone().unwrap_or_default();
    let options_now: Option<LandedOptions> =
        match scoped_view((*got_options).as_ref(), &wanted_scope) {
            View::Ready(Some(options)) => Some(options.clone()),
            _ => None,
        };
    let options_error = match scoped_view((*got_options).as_ref(), &wanted_scope) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let got_made = made.read();
    let held_now = draft.read().clone();
    let created = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt))
            if matches!(&held_now, Some((_, key)) if format!("landed-{key}") == receipt.id)
                && receipt.version == 1 =>
        {
            Some(receipt.clone())
        }
        _ => None,
    };
    let create_error = match view((*got_made).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving = draft.read().is_some() && (*got_made).is_none() && created.is_none();
    let replay_held = draft.read().is_some() && create_error.as_ref().is_some_and(retryable);
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            let tag = format!("{}:{}", receipt.id, receipt.version);
            if announced.read().as_deref() != Some(tag.as_str()) {
                announced.set(Some(tag));
                on_created.call(receipt.id.clone());
            }
        }
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let retry_options = Callback::new(move |_: ()| {
        let mut r = options_src;
        r.restart();
    });
    let options_now_submit = options_now.clone();
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving {
            return;
        }
        let Some(options) = &options_now_submit else {
            problems.set(vec!["Load a posted purchase receipt first.".to_owned()]);
            return;
        };
        let input = landed_create_input(
            &options.fulfillment.id,
            &cost_date.read().clone(),
            &description.read().clone(),
            &allocation.read().clone(),
            &amount.read().clone(),
            &credit.read().clone(),
        );
        let found = landed_create_problems(
            &input.fulfillment_id,
            &input.cost_date,
            &input.description,
            &input.allocation_method,
            &input.amount,
            &input.credit_account_id,
            options.blocker.as_deref(),
            Some(&options.fulfillment.fulfillment_date),
        );
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        problems.set(Vec::new());
        if let Some((held_input, _)) = &draft.read().clone() {
            if *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_landed_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((input, key)));
    });
    let dismiss = Callback::new(move |_: ()| draft.set(None));
    let receipt_now = receipt_id.read().clone();
    let date_now = cost_date.read().clone();
    let description_now = description.read().clone();
    let allocation_now = allocation.read().clone();
    let amount_now = amount.read().clone();
    let credit_now = credit.read().clone();
    let problems_now = problems.read().clone();
    let accounts_now = options_now
        .as_ref()
        .map(|options| landed_account_options(&options.accounts))
        .unwrap_or_default();
    rsx! {
        section { class: "sup-card", aria_label: "New landed cost",
            h2 { class: "sup-h2", "New landed cost" }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-landed-receipt", "Posted purchase receipt" }
                input {
                    id: "sup-landed-receipt",
                    class: "sup-search-input",
                    r#type: "text",
                    value: "{receipt_now}",
                    disabled: saving,
                    placeholder: "Receipt reference",
                    oninput: move |evt| receipt_id.set(evt.value()),
                }
            }
            div { class: "sup-actions",
                button {
                    class: "sup-btn sup-btn-ghost",
                    disabled: saving || receipt_now.trim().is_empty(),
                    onclick: move |_| {
                        wanted.set(Some(receipt_id.read().trim().to_owned()));
                        credit.set(String::new());
                        let mut r = options_src;
                        r.restart();
                    },
                    "Load receipt"
                }
            }
            if let Some(error) = &options_error {
                {fail_block(error, retry_options)}
            }
            if let Some(options) = &options_now {
                p { class: "sup-muted", "Receipt {options.fulfillment.number} · order {options.fulfillment.order_number} · {options.fulfillment.fulfillment_date} · {options.fulfillment.currency}" }
                if let Some(blocker) = &options.blocker {
                    p { class: "sup-error", role: "alert", "{blocker}" }
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-landed-date", "Cost date" }
                    input {
                        id: "sup-landed-date",
                        class: "sup-search-input",
                        r#type: "date",
                        value: "{date_now}",
                        disabled: saving,
                        oninput: move |evt| cost_date.set(evt.value()),
                    }
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-landed-description", "Description" }
                    textarea {
                        id: "sup-landed-description",
                        class: "sup-search-input",
                        rows: "3",
                        value: "{description_now}",
                        disabled: saving,
                        placeholder: "Freight, duty or reclassification detail",
                        oninput: move |evt| description.set(evt.value()),
                    }
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-landed-allocation", "Allocation basis" }
                    select {
                        id: "sup-landed-allocation",
                        class: "sup-search-input",
                        value: "{allocation_now}",
                        disabled: saving,
                        onchange: move |evt| allocation.set(evt.value()),
                        option { value: "quantity", "Quantity" }
                        option { value: "receipt_value", "Receipt value" }
                    }
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-landed-amount", "Amount" }
                    input {
                        id: "sup-landed-amount",
                        class: "sup-search-input",
                        r#type: "text",
                        inputmode: "decimal",
                        value: "{amount_now}",
                        disabled: saving,
                        placeholder: "0.00",
                        oninput: move |evt| amount.set(evt.value()),
                    }
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-landed-credit", "Credit account" }
                    select {
                        id: "sup-landed-credit",
                        class: "sup-search-input",
                        value: "{credit_now}",
                        disabled: saving,
                        onchange: move |evt| credit.set(evt.value()),
                        option { value: "", "Select credit account" }
                        for (id, name) in accounts_now.clone() {
                            option { key: "{id}", value: "{id}", "{name}" }
                        }
                    }
                }
                div { class: "sup-actions",
                    button {
                        class: "sup-btn",
                        disabled: saving,
                        onclick: move |_| submit.call(()),
                        if saving { "Creating…" } else { "Create landed cost" }
                    }
                }
            }
            if !problems_now.is_empty() {
                div { class: "sup-problems", role: "alert",
                    for problem in problems_now.clone() {
                        p { class: "sup-error", "{problem}" }
                    }
                }
            }
            if saving {
                p { class: "sup-muted", "Creating your landed cost…" }
            }
            if let Some(error) = &create_error {
                {fail_block(error, retry_made)}
            }
            if let Some(receipt) = &created {
                div { class: "sup-created", role: "status",
                    p { "Landed cost created — {receipt.id} ({receipt.status}, version {receipt.version})." }
                    button {
                        class: "sup-btn sup-btn-ghost",
                        onclick: move |_| dismiss.call(()),
                        "Dismiss"
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn LandedTransitionJourney(
    port: Arc<dyn SupplyPort>,
    detail: LandedCostDetail,
    on_transitioned: Callback<String>,
) -> Element {
    let scope = scope_key("", &port, &format!("landed-transition\u{1f}{}", detail.cost.id));
    rsx! {
        LandedTransitionJourneyScopedView { key: "{scope}", port: Port(port), detail: detail, on_transitioned: on_transitioned }
    }
}

#[component]
fn LandedTransitionJourneyScopedView(port: Port, detail: LandedCostDetail, on_transitioned: Callback<String>) -> Element {
    landed_transition_journey_body(port.0, detail, on_transitioned)
}

fn landed_transition_journey_body(
    port: Arc<dyn SupplyPort>,
    detail: LandedCostDetail,
    on_transitioned: Callback<String>,
) -> Element {
    let mut draft = use_signal(|| None::<(String, LandedTransitionInput, String)>);
    let second = port.clone();
    let made = use_resource(move || {
        let p = second.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((cost_id, input, key)) => {
                    p.transition_landed_cost(&cost_id, &input, &key).await.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut announced = use_signal(|| None::<String>);
    let mut action = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let cost_id_now = detail.cost.id.clone();
    let options_now = landed_actions(&detail.cost.status);
    let action_raw = action.read().clone();
    let effective_action = if options_now.iter().any(|(value, _)| value == &action_raw) {
        action_raw.clone()
    } else {
        options_now.first().map(|(value, _)| value.clone()).unwrap_or_default()
    };
    let got_made = made.read();
    let held_now = draft.read().clone();
    let held_for_cost = held_now.as_ref().map(|(id, _, _)| id.clone()) == Some(cost_id_now.clone());
    let decided = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt)) if held_for_cost => {
            let held_ok = matches!(&held_now, Some((id, input, _)) if *id == cost_id_now && next_landed_status(&input.action) == Some(receipt.status.as_str()));
            if held_ok && receipt.version == detail.cost.version + 1 {
                Some(receipt.clone())
            } else {
                None
            }
        }
        _ => None,
    };
    let act_error = if held_for_cost {
        match view((*got_made).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        }
    } else {
        None
    };
    let saving = held_for_cost && (*got_made).is_none() && decided.is_none();
    let replay_held = held_for_cost && act_error.as_ref().is_some_and(retryable);
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            let tag = format!("{}:{}:{}", receipt.id, receipt.version, receipt.status);
            if announced.read().as_deref() != Some(tag.as_str()) {
                announced.set(Some(tag));
                on_transitioned.call(receipt.id.clone());
            }
        }
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let detail_now = detail.clone();
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving {
            return;
        }
        if !landed_ready(&detail_now) {
            problems.set(vec!["Refresh the landed cost before reviewing.".to_owned()]);
            return;
        }
        let options = landed_actions(&detail_now.cost.status);
        let raw_action = action.read().clone();
        let chosen = if options.iter().any(|(value, _)| value == &raw_action) {
            raw_action
        } else {
            options.first().map(|(value, _)| value.clone()).unwrap_or_default()
        };
        let input = landed_transition_input(&chosen, detail_now.cost.version, &reason.read().clone());
        let found = landed_transition_problems(
            &input.action,
            &detail_now.cost.status,
            input.expected_version,
            &input.reason,
        );
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        problems.set(Vec::new());
        if let Some((held_id, held_input, _)) = &draft.read().clone() {
            if *held_id == detail_now.cost.id && *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_landed_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((detail_now.cost.id.clone(), input, key)));
    });
    let reason_now = reason.read().clone();
    let problems_now = problems.read().clone();
    rsx! {
        div {
            h3 { class: "sup-h3", "Review landed cost" }
            if let Some(receipt) = &decided {
                div { class: "sup-created", role: "status",
                    p { "Landed cost recorded — {receipt.status} (version {receipt.version})." }
                }
            } else if options_now.is_empty() {
                p { class: "sup-muted", "This landed cost is finished and cannot change state." }
            } else {
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-landed-action", "Action" }
                    select {
                        id: "sup-landed-action",
                        class: "sup-search-input",
                        value: "{effective_action}",
                        disabled: saving,
                        onchange: move |evt| action.set(evt.value()),
                        for (value, label) in options_now.clone() {
                            option { key: "{value}", value: "{value}", "{label}" }
                        }
                    }
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-landed-reason", "Reason" }
                    textarea {
                        id: "sup-landed-reason",
                        class: "sup-search-input",
                        rows: "3",
                        value: "{reason_now}",
                        disabled: saving,
                        placeholder: "Why is this action being recorded?",
                        oninput: move |evt| reason.set(evt.value()),
                    }
                }
                div { class: "sup-actions",
                    button {
                        class: "sup-btn",
                        disabled: saving,
                        onclick: move |_| submit.call(()),
                        if saving { "Recording…" } else { "Record action" }
                    }
                }
                if !problems_now.is_empty() {
                    div { class: "sup-problems", role: "alert",
                        for problem in problems_now.clone() {
                            p { class: "sup-error", "{problem}" }
                        }
                    }
                }
                if saving {
                    p { class: "sup-muted", "Recording your action…" }
                }
                if let Some(error) = &act_error {
                    {fail_block(error, retry_made)}
                }
            }
        }
    }
}

#[component]
fn LandedRecordSectionsView(
    port: Port,
    detail: LandedCostDetail,
    on_transitioned: Callback<String>,
) -> Element {
    landed_record_sections(port.0, detail, on_transitioned)
}

fn landed_record_sections(
    port: Arc<dyn SupplyPort>,
    detail: LandedCostDetail,
    on_transitioned: Callback<String>,
) -> Element {
    let cost = &detail.cost;
    let lines = detail
        .lines
        .iter()
        .map(|line| {
            let title = if line.name.trim().is_empty() {
                line.sku.clone()
            } else {
                line.name.clone()
            };
            Row {
                id: line.id.clone(),
                title,
                sub: join_bits(&[&line.sku, &qty_text(line.quantity_milli, &line.unit)]),
                tag: money(line.allocated_minor, &cost.currency),
            }
        })
        .collect::<Vec<Row>>();
    rsx! {
        dl { class: "sup-fields",
            div { class: "sup-field", dt { "Number" } dd { "{cost.number}" } }
            div { class: "sup-field", dt { "Order" } dd { "{cost.order_number}" } }
            div { class: "sup-field", dt { "Receipt" } dd { "{cost.fulfillment_number}" } }
            div { class: "sup-field", dt { "Status" } dd { "{cost.status}" } }
            div { class: "sup-field", dt { "Amount" } dd { "{money(cost.amount_minor, &cost.currency)}" } }
            div { class: "sup-field", dt { "Cost date" } dd { "{cost.cost_date}" } }
        }
        if !lines.is_empty() {
            h3 { class: "sup-h3", "Allocation" }
            div { class: "sup-rows",
                for row in lines {
                    div {
                        key: "{row.id}",
                        class: "sup-row",
                        span {
                            span { class: "sup-row-title", "{row.title}" }
                            span { class: "sup-row-sub", "{row.sub}" }
                        }
                        span { class: "sup-row-tag", "{row.tag}" }
                    }
                }
            }
        }
        LandedTransitionJourneyView { port: Port(port.clone()), detail: detail.clone(), on_transitioned }
    }
}

#[allow(non_snake_case)]
pub fn LandedJourney(port: Arc<dyn SupplyPort>) -> Element {
    let scope = scope_key("", &port, "landed-journey");
    rsx! {
        LandedJourneyScopedView { key: "{scope}", port: Port(port) }
    }
}

#[component]
fn LandedJourneyScopedView(port: Port) -> Element {
    landed_journey_body(port.0)
}

fn landed_journey_body(port: Arc<dyn SupplyPort>) -> Element {
    let mut wanted_order = use_signal(|| None::<String>);
    let first = port.clone();
    let for_order = use_resource(move || {
        let p = first.clone();
        async move {
            let want = wanted_order.read().clone();
            let out = match &want {
                Some(id) => p.list_landed_for_order(id).await.map(Some),
                None => Ok(None),
            };
            (want.unwrap_or_default(), out)
        }
    });
    let mut wanted_cost = use_signal(|| None::<String>);
    let second = port.clone();
    let detail_src = use_resource(move || {
        let p = second.clone();
        async move {
            let want = wanted_cost.read().clone();
            let out = match &want {
                Some(id) => p.get_landed_cost_detail(id).await.map(Some),
                None => Ok(None),
            };
            (want.unwrap_or_default(), out)
        }
    });
    let mut order_text = use_signal(String::new);
    let mut cost_text = use_signal(String::new);
    let got_order = for_order.read();
    let got_detail = detail_src.read();
    let retry_order = Callback::new(move |_: ()| {
        let mut r = for_order;
        r.restart();
    });
    let retry_detail = Callback::new(move |_: ()| {
        let mut r = detail_src;
        r.restart();
    });
    let on_transitioned = Callback::new(move |_: String| {
        let mut r = detail_src;
        r.restart();
        let mut l = for_order;
        l.restart();
    });
    let on_created = Callback::new(move |_: String| {
        let mut r = for_order;
        r.restart();
    });
    let order_now = order_text.read().clone();
    let cost_now = cost_text.read().clone();
    let want_cost = wanted_cost.read().clone();
    let order_scope = wanted_order.read().clone().unwrap_or_default();
    let cost_scope = want_cost.clone().unwrap_or_default();
    rsx! {
        section { class: "sup-card", aria_label: "Landed costs",
            h2 { class: "sup-h2", "Landed costs" }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-landed-order", "Purchase order" }
                input {
                    id: "sup-landed-order",
                    class: "sup-search-input",
                    r#type: "text",
                    value: "{order_now}",
                    placeholder: "Order reference",
                    oninput: move |evt| order_text.set(evt.value()),
                }
            }
            div { class: "sup-actions",
                button {
                    class: "sup-btn sup-btn-ghost",
                    disabled: order_now.trim().is_empty(),
                    onclick: move |_| {
                        wanted_order.set(Some(order_text.read().trim().to_owned()));
                        let mut r = for_order;
                        r.restart();
                    },
                    "Load landed costs"
                }
            }
            match scoped_view((*got_order).as_ref(), &order_scope) {
                View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                View::Fail(error) => fail_block(error, retry_order),
                View::Ready(Some(items)) => {
                    let rows = landed_rows(items);
                    rsx! {
                        if items.is_empty() {
                            div { class: "sup-empty",
                                p { class: "sup-empty-title", "No landed costs on this order" }
                                p { class: "sup-muted", "Landed costs will appear here as soon as they are recorded." }
                            }
                        }
                        div { class: "sup-rows",
                            for row in rows {
                                button {
                                    key: "{row.id}",
                                    class: if want_cost.as_ref() == Some(&row.id) { "sup-row sup-row-active" } else { "sup-row" },
                                    aria_pressed: if want_cost.as_ref() == Some(&row.id) { "true" } else { "false" },
                                    onclick: move |_| {
                                        wanted_cost.set(Some(row.id.clone()));
                                        cost_text.set(row.id.clone());
                                    },
                                    span {
                                        span { class: "sup-row-title", "{row.title}" }
                                        span { class: "sup-row-sub", "{row.sub}" }
                                    }
                                    span { class: "sup-row-tag", "{row.tag}" }
                                }
                            }
                        }
                    }
                }
                View::Ready(None) => rsx! { p { class: "sup-muted", "Load landed costs for a purchase order." } },
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-landed-cost", "Landed cost" }
                input {
                    id: "sup-landed-cost",
                    class: "sup-search-input",
                    r#type: "text",
                    value: "{cost_now}",
                    placeholder: "Landed cost reference",
                    oninput: move |evt| cost_text.set(evt.value()),
                }
            }
            div { class: "sup-actions",
                button {
                    class: "sup-btn sup-btn-ghost",
                    disabled: cost_now.trim().is_empty(),
                    onclick: move |_| {
                        wanted_cost.set(Some(cost_text.read().trim().to_owned()));
                        let mut r = detail_src;
                        r.restart();
                    },
                    "Load landed cost"
                }
            }
            match scoped_view((*got_detail).as_ref(), &cost_scope) {
                View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                View::Fail(error) => fail_block(error, retry_detail),
                View::Ready(Some(Some(detail))) => rsx! {
                    LandedRecordSectionsView { port: Port(port.clone()), detail: detail.clone(), on_transitioned }
                },
                View::Ready(Some(None)) => not_found("Landed cost not found"),
                View::Ready(None) => rsx! { p { class: "sup-muted", "Load a landed cost to review it." } },
            }
        }
        {LandedCreateJourney(port.clone(), on_created)}
    }
}

#[allow(non_snake_case)]
pub fn LandedCostList(port: Arc<dyn SupplyPort>, holding_slug: String) -> Element {
    let scope = scope_key(&holding_slug, &port, "landed-cost-list");
    rsx! {
        LandedCostListView { key: "{scope}", port: Port(port), holding_slug: holding_slug }
    }
}

#[component]
fn LandedCostListView(port: Port, holding_slug: String) -> Element {
    landed_cost_list_body(port.0, holding_slug)
}

fn landed_cost_list_body(port: Arc<dyn SupplyPort>, holding_slug: String) -> Element {
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Landed costs", &holding_slug)}
            {LandedJourney(port)}
        }
    }
}

#[allow(non_snake_case)]
pub fn LandedCostRecord(port: Arc<dyn SupplyPort>, holding_slug: String, id: String) -> Element {
    let scope = scope_key(&holding_slug, &port, &id);
    rsx! {
        LandedCostRecordView { key: "{scope}", port: Port(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn LandedCostRecordView(port: Port, holding_slug: String, id: String) -> Element {
    landed_cost_record_body(port.0, holding_slug, id)
}

fn landed_cost_record_body(port: Arc<dyn SupplyPort>, holding_slug: String, id: String) -> Element {
    let mut held = use_signal(|| (port.clone(), id.clone()));
    let held_now = held.read().clone();
    if held_now.1 != id || !Arc::ptr_eq(&held_now.0, &port) {
        held.set((port.clone(), id.clone()));
    }
    let record = use_resource(move || {
        async move {
            let (p, want) = held.read().clone();
            let out = p.get_landed_cost_detail(&want).await;
            (want, out)
        }
    });
    let want = held.read().clone().1;
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let on_transitioned = Callback::new(move |_: String| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Landed cost", &holding_slug)}
            section { class: "sup-card", aria_label: "Landed cost record",
                match scoped_view((*got).as_ref(), &want) {
                    View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! {
                        {landed_record_sections(port.clone(), detail.clone(), on_transitioned)}
                    },
                    View::Ready(None) => not_found("Landed cost not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ReorderJourney(port: Arc<dyn SupplyPort>) -> Element {
    let scope = scope_key("", &port, "reorder-journey");
    rsx! {
        ReorderJourneyScopedView { key: "{scope}", port: Port(port) }
    }
}

#[component]
fn ReorderJourneyScopedView(port: Port) -> Element {
    reorder_journey_body(port.0)
}

fn reorder_journey_body(port: Arc<dyn SupplyPort>) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_reorder_policies().await }
    });
    let mut query = use_signal(String::new);
    let mut picked = use_signal(|| None::<String>);
    let got = list.read();
    let (page_items, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (page.items.clone(), None),
        View::Fail(error) => (Vec::new(), Some(error.clone())),
        View::Wait => (Vec::new(), None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let picked_policy = want.as_ref().and_then(|id| {
        page_items.iter().find(|item| &item.id == id).cloned()
    });
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let on_transitioned = Callback::new(move |_: String| {
        let mut r = list;
        r.restart();
    });
    let on_saved = Callback::new(move |id: String| {
        picked.set(Some(id));
        let mut r = list;
        r.restart();
    });
    let search_text = query.read().clone();
    let visible = filter_reorder_policies(&page_items, &search_text);
    let rows = reorder_rows(&visible);
    rsx! {
        {ReorderSaveJourney(port.clone(), page_items.clone(), on_saved)}
        section { class: "sup-card", aria_label: "Reorder policies",
            h2 { class: "sup-h2", "Reorder policies" }
            div { class: "sup-search",
                label { class: "sup-search-label", "Search reorder policies" }
                input {
                    id: "sup-reorder-search",
                    class: "sup-search-input",
                    aria_label: "Search reorder policies",
                    r#type: "search",
                    value: "{search_text}",
                    placeholder: "SKU, product, warehouse or status",
                    oninput: move |evt| query.set(evt.value()),
                }
            }
            if waiting {
                p { class: "sup-muted", "Loading…" }
            }
            if let Some(error) = &list_error {
                {fail_block(error, retry_list)}
            }
            if !waiting && list_error.is_none() && page_items.is_empty() {
                div { class: "sup-empty",
                    p { class: "sup-empty-title", "No reorder policies yet" }
                    p { class: "sup-muted", "Propose a reorder point above and it will appear here for review." }
                }
            }
            if !waiting && list_error.is_none() && !page_items.is_empty() && visible.is_empty() {
                p { class: "sup-muted", "No reorder policies match your search." }
            }
            div { class: "sup-rows",
                for row in rows.clone() {
                    button {
                        key: "{row.id}",
                        class: if want.as_ref() == Some(&row.id) { "sup-row sup-row-active" } else { "sup-row" },
                        aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                        onclick: move |_| picked.set(Some(row.id.clone())),
                        span {
                            span { class: "sup-row-title", "{row.title}" }
                            span { class: "sup-row-sub", "{row.sub}" }
                        }
                        span { class: "sup-row-tag", "{row.tag}" }
                    }
                }
            }
        }
        if let Some(id) = &want {
            section { class: "sup-card", aria_label: "Reorder policy record",
                h2 { class: "sup-h2", "Reorder policy {id}" }
                if let Some(policy) = &picked_policy {
                    {reorder_record_sections(port.clone(), policy.clone(), on_transitioned)}
                } else if !waiting && list_error.is_none() {
                    {not_found("Reorder policy not found")}
                } else {
                    p { class: "sup-muted", "Loading…" }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ReorderPolicyList(port: Arc<dyn SupplyPort>, holding_slug: String) -> Element {
    let scope = scope_key(&holding_slug, &port, "reorder-policy-list");
    rsx! {
        ReorderPolicyListView { key: "{scope}", port: Port(port), holding_slug: holding_slug }
    }
}

#[component]
fn ReorderPolicyListView(port: Port, holding_slug: String) -> Element {
    reorder_policy_list_body(port.0, holding_slug)
}

fn reorder_policy_list_body(port: Arc<dyn SupplyPort>, holding_slug: String) -> Element {
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Reorder policies", &holding_slug)}
            {ReorderJourney(port)}
        }
    }
}

#[allow(non_snake_case)]
pub fn ReorderPolicyRecord(port: Arc<dyn SupplyPort>, holding_slug: String, id: String) -> Element {
    let scope = scope_key(&holding_slug, &port, &id);
    rsx! {
        ReorderPolicyRecordView { key: "{scope}", port: Port(port), holding_slug: holding_slug, id: id }
    }
}

#[component]
fn ReorderPolicyRecordView(port: Port, holding_slug: String, id: String) -> Element {
    reorder_policy_record_body(port.0, holding_slug, id)
}

fn reorder_policy_record_body(port: Arc<dyn SupplyPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let record = use_resource(move || {
        let p = first.clone();
        async move { p.list_reorder_policies().await }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let on_transitioned = Callback::new(move |_: String| {
        let mut r = record;
        r.restart();
    });
    let found = match view((*got).as_ref()) {
        View::Ready(page) => page.items.iter().find(|item| item.id == id).cloned(),
        _ => None,
    };
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Reorder policy", &holding_slug)}
            section { class: "sup-card", aria_label: "Reorder policy record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(_) => {
                        if let Some(policy) = &found {
                            rsx! { {reorder_record_sections(port.clone(), policy.clone(), on_transitioned)} }
                        } else {
                            not_found("Reorder policy not found")
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ReorderTransitionJourney(
    port: Arc<dyn SupplyPort>,
    policy: ReorderPolicy,
    on_transitioned: Callback<String>,
) -> Element {
    let scope = scope_key("", &port, "reorder-transition");
    rsx! {
        ReorderTransitionJourneyScopedView { key: "{scope}", port: Port(port), policy: policy, on_transitioned: on_transitioned }
    }
}

#[component]
fn ReorderTransitionJourneyScopedView(port: Port, policy: ReorderPolicy, on_transitioned: Callback<String>) -> Element {
    reorder_transition_journey_body(port.0, policy, on_transitioned)
}

fn reorder_transition_journey_body(
    port: Arc<dyn SupplyPort>,
    policy: ReorderPolicy,
    on_transitioned: Callback<String>,
) -> Element {
    let mut draft = use_signal(|| None::<(String, ReorderActionInput, String)>);
    let second = port.clone();
    let made = use_resource(move || {
        let p = second.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((policy_id, input, key)) => p
                    .transition_reorder_policy(&policy_id, &input, &key)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut announced = use_signal(|| None::<String>);
    let mut action = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let policy_id_now = policy.id.clone();
    let options_now = reorder_actions(&policy);
    let action_raw = action.read().clone();
    let effective_action = if options_now.iter().any(|(value, _)| value == &action_raw) {
        action_raw.clone()
    } else {
        options_now
            .first()
            .map(|(value, _)| value.clone())
            .unwrap_or_default()
    };
    let got_made = made.read();
    let held_now = draft.read().clone();
    let held_for_policy = held_now.as_ref().map(|(id, _, _)| id.clone()) == Some(policy_id_now.clone());
    let decided = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt)) if held_for_policy => {
            let held_ok = matches!(&held_now, Some((id, input, _)) if *id == policy_id_now && reorder_outcome_ok(&input.action, &receipt.status));
            if held_ok && receipt.version == policy.version + 1 {
                Some(receipt.clone())
            } else {
                None
            }
        }
        _ => None,
    };
    let act_error = if held_for_policy {
        match view((*got_made).as_ref()) {
            View::Fail(error) => Some(error.clone()),
            _ => None,
        }
    } else {
        None
    };
    let saving = held_for_policy && (*got_made).is_none() && decided.is_none();
    let replay_held = reorder_replay_held(
        held_now.as_ref().map(|(id, _, _)| id.as_str()),
        &policy_id_now,
        act_error.as_ref(),
    );
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            let tag = format!("{}:{}:{}", receipt.id, receipt.version, receipt.status);
            if announced.read().as_deref() != Some(tag.as_str()) {
                announced.set(Some(tag));
                on_transitioned.call(receipt.id.clone());
            }
        }
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let policy_now = policy.clone();
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving {
            return;
        }
        if !reorder_ready(&policy_now) {
            problems.set(vec!["Refresh the reorder policy before continuing.".to_owned()]);
            return;
        }
        let options = reorder_actions(&policy_now);
        let raw_action = action.read().clone();
        let chosen = if options.iter().any(|(value, _)| value == &raw_action) {
            raw_action
        } else {
            options
                .first()
                .map(|(value, _)| value.clone())
                .unwrap_or_default()
        };
        let input = reorder_transition_input(
            &chosen,
            policy_now.version,
            &reason.read().clone(),
        );
        let found = reorder_transition_problems(&input.action, &policy_now, &input.reason);
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        problems.set(Vec::new());
        if let Some((held_id, held_input, _)) = &draft.read().clone() {
            if *held_id == policy_now.id && *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_reorder_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((policy_id_now.clone(), input, key)));
    });
    let reason_now = reason.read().clone();
    let problems_now = problems.read().clone();
    rsx! {
        div {
            h3 { class: "sup-h3", "Review reorder point" }
            if let Some(receipt) = &decided {
                div { class: "sup-created", role: "status",
                    p { "Reorder policy recorded — {receipt.status} (version {receipt.version})." }
                }
            } else if options_now.is_empty() {
                p { class: "sup-muted", "This reorder policy has no open review action. Propose a new point to revise it." }
            } else {
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-reorder-action", "Action" }
                    select {
                        id: "sup-reorder-action",
                        class: "sup-search-input",
                        value: "{effective_action}",
                        disabled: saving,
                        onchange: move |evt| action.set(evt.value()),
                        for (value, label) in options_now.clone() {
                            option { key: "{value}", value: "{value}", "{label}" }
                        }
                    }
                }
                div { class: "sup-form-field",
                    label { class: "sup-search-label", r#for: "sup-reorder-decision-reason", "Reason" }
                    textarea {
                        id: "sup-reorder-decision-reason",
                        class: "sup-search-input",
                        rows: "3",
                        value: "{reason_now}",
                        disabled: saving,
                        placeholder: "Why is this action being recorded?",
                        oninput: move |evt| reason.set(evt.value()),
                    }
                }
                div { class: "sup-actions",
                    button {
                        class: "sup-btn",
                        disabled: saving,
                        onclick: move |_| submit.call(()),
                        if saving { "Recording…" } else { "Record action" }
                    }
                }
                if !problems_now.is_empty() {
                    div { class: "sup-problems", role: "alert",
                        for problem in problems_now.clone() {
                            p { class: "sup-error", "{problem}" }
                        }
                    }
                }
                if saving {
                    p { class: "sup-muted", "Recording your action…" }
                }
                if let Some(error) = &act_error {
                    {fail_block(error, retry_made)}
                }
            }
        }
    }
}

fn reorder_record_sections(
    port: Arc<dyn SupplyPort>,
    policy: ReorderPolicy,
    on_transitioned: Callback<String>,
) -> Element {
    let current = policy
        .current_reorder_point_milli
        .map(|value| qty_text(value, &policy.unit))
        .unwrap_or_else(|| "Not set".to_owned());
    let proposed = policy
        .proposed_reorder_point_milli
        .map(|value| qty_text(value, &policy.unit))
        .unwrap_or_else(|| "None awaiting review".to_owned());
    let approved_by = policy.approved_by.clone().unwrap_or_else(|| "—".to_owned());
    let last_decision = policy
        .last_decision
        .clone()
        .unwrap_or_else(|| "—".to_owned());
    rsx! {
        dl { class: "sup-fields",
            div { class: "sup-field", dt { "Product" } dd { "{join_bits(&[&policy.sku, &policy.product_name])}" } }
            div { class: "sup-field", dt { "Warehouse" } dd { "{policy.warehouse_name}" } }
            div { class: "sup-field", dt { "Status" } dd { "{reorder_status(&policy)}" } }
            div { class: "sup-field", dt { "Current point" } dd { "{current}" } }
            div { class: "sup-field", dt { "Proposed point" } dd { "{proposed}" } }
            div { class: "sup-field", dt { "Requested by" } dd { "{policy.requested_by}" } }
            div { class: "sup-field", dt { "Approved by" } dd { "{approved_by}" } }
            div { class: "sup-field", dt { "Version" } dd { "{policy.version}" } }
            div { class: "sup-field", dt { "Last decision" } dd { "{last_decision}" } }
        }
        if let Some(review_reason) = &policy.last_review_reason {
            p { class: "sup-muted", "Last review: {review_reason}" }
        }
        ReorderTransitionJourneyView { port: Port(port.clone()), detail: policy.clone(), on_transitioned }
    }
}

#[allow(non_snake_case)]
pub fn ReorderSaveJourney(
    port: Arc<dyn SupplyPort>,
    policies: Vec<ReorderPolicy>,
    on_saved: Callback<String>,
) -> Element {
    let scope = scope_key("", &port, "reorder-save");
    rsx! {
        ReorderSaveJourneyScopedView { key: "{scope}", port: Port(port), policies: policies, on_saved: on_saved }
    }
}

#[component]
fn ReorderSaveJourneyScopedView(port: Port, policies: Vec<ReorderPolicy>, on_saved: Callback<String>) -> Element {
    reorder_save_journey_body(port.0, policies, on_saved)
}

fn reorder_save_journey_body(
    port: Arc<dyn SupplyPort>,
    policies: Vec<ReorderPolicy>,
    on_saved: Callback<String>,
) -> Element {
    let mut draft = use_signal(|| None::<(ReorderSaveInput, String)>);
    let second = port.clone();
    let made = use_resource(move || {
        let p = second.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((input, key)) => p.save_reorder_policy(&input, &key).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut announced = use_signal(|| None::<String>);
    let mut warehouse = use_signal(String::new);
    let mut product = use_signal(String::new);
    let mut point = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let got_made = made.read();
    let held_now = draft.read().clone();
    let created = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt)) => match &held_now {
            Some((input, _)) => {
                let want = match input.expected_version {
                    Some(expected) => expected + 1,
                    None => 1,
                };
                if receipt.status == "pending" && receipt.version == want {
                    Some(receipt.clone())
                } else {
                    None
                }
            }
            None => None,
        },
        _ => None,
    };
    let create_error = match view((*got_made).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving = draft.read().is_some() && (*got_made).is_none() && created.is_none();
    let replay_held = draft.read().is_some() && create_error.as_ref().is_some_and(retryable);
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            let tag = format!("{}:{}", receipt.id, receipt.version);
            if announced.read().as_deref() != Some(tag.as_str()) {
                announced.set(Some(tag));
                on_saved.call(receipt.id.clone());
            }
        }
    });
    let retry_made = Callback::new(move |_: ()| {
        let mut r = made;
        r.restart();
    });
    let policies_now = policies.clone();
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving {
            return;
        }
        let warehouse_now = warehouse.read().clone();
        let product_now = product.read().clone();
        let existing = reorder_existing(&policies_now, &warehouse_now, &product_now);
        let expected = existing.map(|policy| policy.version);
        let input = reorder_save_input(
            &warehouse_now,
            &product_now,
            &point.read().clone(),
            &reason.read().clone(),
            expected,
        );
        let found = reorder_save_problems(
            &input.warehouse_id,
            &input.product_id,
            &input.reorder_point,
            &input.reason,
            input.expected_version,
            existing,
        );
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        problems.set(Vec::new());
        if let Some((held_input, _)) = &draft.read().clone() {
            if *held_input == input {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_reorder_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((input, key)));
    });
    let dismiss = Callback::new(move |_: ()| draft.set(None));
    let warehouse_now = warehouse.read().clone();
    let product_now = product.read().clone();
    let point_now = point.read().clone();
    let reason_now = reason.read().clone();
    let problems_now = problems.read().clone();
    let revising = reorder_existing(&policies, &warehouse_now, &product_now)
        .map(|policy| reorder_status(policy) == "approved" || reorder_status(policy) == "retired")
        .unwrap_or(false);
    rsx! {
        section { class: "sup-card", aria_label: "New reorder point",
            h2 { class: "sup-h2", if revising { "Revise reorder point" } else { "Propose reorder point" } }
            p { class: "sup-muted", "Propose a reorder point for one warehouse product. A company approver reviews it before it takes effect." }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-reorder-warehouse", "Warehouse" }
                input {
                    id: "sup-reorder-warehouse",
                    class: "sup-search-input",
                    r#type: "text",
                    value: "{warehouse_now}",
                    disabled: saving,
                    placeholder: "Warehouse id",
                    oninput: move |evt| warehouse.set(evt.value()),
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-reorder-product", "Product" }
                input {
                    id: "sup-reorder-product",
                    class: "sup-search-input",
                    r#type: "text",
                    value: "{product_now}",
                    disabled: saving,
                    placeholder: "Product id",
                    oninput: move |evt| product.set(evt.value()),
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-reorder-point", "Reorder point" }
                input {
                    id: "sup-reorder-point",
                    class: "sup-search-input",
                    r#type: "text",
                    inputmode: "decimal",
                    value: "{point_now}",
                    disabled: saving,
                    placeholder: "Quantity",
                    oninput: move |evt| point.set(evt.value()),
                }
            }
            div { class: "sup-form-field",
                label { class: "sup-search-label", r#for: "sup-reorder-reason", "Reason" }
                textarea {
                    id: "sup-reorder-reason",
                    class: "sup-search-input",
                    rows: "3",
                    value: "{reason_now}",
                    disabled: saving,
                    placeholder: "Why is this reorder point needed?",
                    oninput: move |evt| reason.set(evt.value()),
                }
            }
            div { class: "sup-actions",
                button {
                    class: "sup-btn",
                    disabled: saving,
                    onclick: move |_| submit.call(()),
                    if saving { "Proposing…" } else { "Propose reorder point" }
                }
            }
            if !problems_now.is_empty() {
                div { class: "sup-problems", role: "alert",
                    for problem in problems_now.clone() {
                        p { class: "sup-error", "{problem}" }
                    }
                }
            }
            if saving {
                p { class: "sup-muted", "Proposing your reorder point…" }
            }
            if let Some(error) = &create_error {
                {fail_block(error, retry_made)}
            }
            if let Some(receipt) = &created {
                div { class: "sup-created", role: "status",
                    p { "Reorder point proposed — {receipt.id} ({receipt.status}, version {receipt.version})." }
                    button {
                        class: "sup-btn sup-btn-ghost",
                        onclick: move |_| dismiss.call(()),
                        "Dismiss"
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PostingSetupJourney(port: Arc<dyn SupplyPort>) -> Element {
    let scope = scope_key("", &port, "posting-setup-journey");
    rsx! {
        PostingSetupJourneyScopedView { key: "{scope}", port: Port(port) }
    }
}

#[component]
fn PostingSetupJourneyScopedView(port: Port) -> Element {
    posting_setup_journey_body(port.0)
}

fn posting_setup_journey_body(port: Arc<dyn SupplyPort>) -> Element {
    let first = port.clone();
    let view_src = use_resource(move || {
        let p = first.clone();
        async move { p.get_posting_setup().await }
    });
    let mut draft = use_signal(|| None::<(String, PostingSetupInput, String)>);
    let second = port.clone();
    let made = use_resource(move || {
        let p = second.clone();
        async move {
            let held = draft.read().clone();
            match held {
                Some((_, input, key)) => p.initialize_posting_setup(&input, &key).await.map(Some),
                None => Ok(None),
            }
        }
    });
    let mut attempts = use_signal(|| 0_u64);
    let mut problems = use_signal(|| Vec::<String>::new());
    let mut announced = use_signal(|| None::<String>);
    let mut chart_pick = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut selections = use_signal(|| vec![String::new(); POSTING_ACCOUNT_FIELDS.len()]);
    let got_view = view_src.read();
    let view_now: Option<PostingSetupView> = match view((*got_view).as_ref()) {
        View::Ready(view) => Some(view.clone()),
        _ => None,
    };
    let got_made = made.read();
    let held_now = draft.read().clone();
    let created = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt))
            if matches!(&held_now, Some((company, _, key)) if posting_create_ok(company, key, receipt)) =>
        {
            Some(receipt.clone())
        }
        _ => None,
    };
    let create_error = match view((*got_made).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let saving = draft.read().is_some() && (*got_made).is_none() && created.is_none();
    let replay_held = posting_replay_held(
        held_now
            .as_ref()
            .map(|(company, input, _)| (company.as_str(), input.context_key.as_str())),
        view_now.as_ref(),
        create_error.as_ref(),
    );
    use_effect(move || {
        let got = made.read();
        if let View::Ready(Some(receipt)) = view((*got).as_ref()) {
            let tag = format!("{}:{}", receipt.id, receipt.version);
            if announced.read().as_deref() != Some(tag.as_str()) {
                announced.set(Some(tag));
                let mut r = view_src;
                r.restart();
            }
        }
    });
    let retry_made = Callback::new(move |_: ()| {
        if replay_held {
            let mut r = made;
            r.restart();
        } else {
            problems.set(vec![
                "Return to the original company before retrying posting setup.".to_owned(),
            ]);
        }
    });
    let retry_view = Callback::new(move |_: ()| {
        let mut r = view_src;
        r.restart();
    });
    let view_now_submit = view_now.clone();
    let submit = Callback::new(move |_: ()| {
        if replay_held {
            problems.set(Vec::new());
            let mut r = made;
            r.restart();
            return;
        }
        if saving {
            return;
        }
        let Some(view) = &view_now_submit else {
            problems.set(vec!["Wait for posting setup to load.".to_owned()]);
            return;
        };
        let chart_id = chart_pick.read().clone();
        let currency = view
            .charts
            .iter()
            .find(|chart| chart.id == chart_id.trim())
            .map(|chart| chart.base_currency.clone())
            .unwrap_or_default();
        let picks = selections.read().clone();
        let found = posting_problems(view, &chart_id, &currency, &reason.read().clone(), &picks);
        if !found.is_empty() {
            problems.set(found);
            return;
        }
        let Some(input) = posting_input(view, &chart_id, &currency, &reason.read().clone(), &picks) else {
            problems.set(vec!["Choose every posting account.".to_owned()]);
            return;
        };
        problems.set(Vec::new());
        if let Some((held_company, held_input, _)) = &draft.read().clone() {
            if *held_input == input && held_company == &view.company_id {
                let mut r = made;
                r.restart();
                return;
            }
        }
        let next = attempts.read().saturating_add(1);
        let Some(key) = mint_posting_key(next) else {
            problems.set(vec![ENTROPY_ERROR.to_owned()]);
            return;
        };
        attempts.set(next);
        draft.set(Some((view.company_id.clone(), input, key)));
    });
    let dismiss = Callback::new(move |_: ()| draft.set(None));
    let chart_now = chart_pick.read().clone();
    let reason_now = reason.read().clone();
    let picks_now = selections.read().clone();
    let problems_now = problems.read().clone();
    let currency_now = view_now
        .as_ref()
        .and_then(|view| view.charts.iter().find(|chart| chart.id == chart_now.trim()))
        .map(|chart| chart.base_currency.clone())
        .unwrap_or_default();
    rsx! {
        section { class: "sup-card", aria_label: "Posting setup",
            h2 { class: "sup-h2", "Posting setup" }
            match view((*got_view).as_ref()) {
                View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                View::Fail(error) => fail_block(error, retry_view),
                View::Ready(view) => {
                    let ready = posting_ready(view);
                    rsx! {
                        if view.configured == Some(true) {
                            div {
                                p { class: "sup-muted", "Posting accounts are configured for this company." }
                                if let Some(config) = &view.configuration {
                                    dl { class: "sup-fields",
                                        div { class: "sup-field", dt { "Chart" } dd { "{config.chart_id}" } }
                                        div { class: "sup-field", dt { "Currency" } dd { "{config.currency}" } }
                                        div { class: "sup-field", dt { "Receivable" } dd { "{config.receivable_account_id}" } }
                                        div { class: "sup-field", dt { "Payable" } dd { "{config.payable_account_id}" } }
                                        div { class: "sup-field", dt { "Revenue" } dd { "{config.revenue_account_id}" } }
                                        div { class: "sup-field", dt { "Inventory" } dd { "{config.inventory_account_id}" } }
                                        div { class: "sup-field", dt { "Clearing" } dd { "{config.clearing_account_id}" } }
                                        div { class: "sup-field", dt { "Goods" } dd { "{config.cogs_account_id}" } }
                                        div { class: "sup-field", dt { "Input tax" } dd { "{config.input_tax_account_id}" } }
                                        div { class: "sup-field", dt { "Output tax" } dd { "{config.output_tax_account_id}" } }
                                        div { class: "sup-field", dt { "Cash" } dd { "{config.cash_account_id}" } }
                                    }
                                }
                            }
                        } else if !view.available {
                            p { class: "sup-muted", "Posting setup is unavailable: {view.unavailable_reason.clone().unwrap_or_default()}" }
                        } else if !ready {
                            p { class: "sup-muted", "Posting setup cannot be configured from your current assignment." }
                        } else {
                            div {
                                div { class: "sup-form-field",
                                    label { class: "sup-search-label", r#for: "sup-posting-chart", "Chart" }
                                    select {
                                        id: "sup-posting-chart",
                                        class: "sup-search-input",
                                        value: "{chart_now}",
                                        disabled: saving,
                                        onchange: move |evt| {
                                            chart_pick.set(evt.value());
                                            selections.set(vec![String::new(); POSTING_ACCOUNT_FIELDS.len()]);
                                        },
                                        option { value: "", "Select chart" }
                                        for chart in view.charts.clone() {
                                            option { key: "{chart.id}", value: "{chart.id}", "{chart.name} ({chart.base_currency})" }
                                        }
                                    }
                                }
                                if !currency_now.is_empty() {
                                    p { class: "sup-muted", "Currency {currency_now}." }
                                }
                                for (index, (field, label, category, control)) in POSTING_ACCOUNT_FIELDS.iter().enumerate() {
                                    div { class: "sup-form-field", key: "{field}",
                                        label { class: "sup-search-label", r#for: "sup-posting-{field}", "{label}" }
                                        select {
                                            id: "sup-posting-{field}",
                                            class: "sup-search-input",
                                            value: "{picks_now.get(index).cloned().unwrap_or_default()}",
                                            disabled: saving || chart_now.trim().is_empty(),
                                            onchange: move |evt| {
                                                let mut next = selections.read().clone();
                                                if index < next.len() {
                                                    next[index] = evt.value();
                                                }
                                                selections.set(next);
                                            },
                                            option { value: "", "Select account" }
                                            for (id, name) in posting_account_options(view, &chart_now, &currency_now, category, control) {
                                                option { key: "{id}", value: "{id}", "{name}" }
                                            }
                                        }
                                    }
                                }
                                div { class: "sup-form-field",
                                    label { class: "sup-search-label", r#for: "sup-posting-reason", "Setup reason" }
                                    textarea {
                                        id: "sup-posting-reason",
                                        class: "sup-search-input",
                                        rows: "3",
                                        value: "{reason_now}",
                                        disabled: saving,
                                        placeholder: "Why is initial posting setup being recorded?",
                                        oninput: move |evt| reason.set(evt.value()),
                                    }
                                }
                                div { class: "sup-actions",
                                    button {
                                        class: "sup-btn",
                                        disabled: saving,
                                        onclick: move |_| submit.call(()),
                                        if saving { "Configuring…" } else { "Configure posting accounts" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if !problems_now.is_empty() {
                div { class: "sup-problems", role: "alert",
                    for problem in problems_now.clone() {
                        p { class: "sup-error", "{problem}" }
                    }
                }
            }
            if saving {
                p { class: "sup-muted", "Configuring posting accounts…" }
            }
            if let Some(error) = &create_error {
                {fail_block(error, retry_made)}
            }
            if let Some(receipt) = &created {
                div { class: "sup-created", role: "status",
                    p { "Posting accounts configured — {receipt.status} (version {receipt.version})." }
                    button {
                        class: "sup-btn sup-btn-ghost",
                        onclick: move |_| dismiss.call(()),
                        "Dismiss"
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PostingSetupPage(port: Arc<dyn SupplyPort>, holding_slug: String) -> Element {
    let scope = scope_key(&holding_slug, &port, "posting-setup");
    rsx! {
        PostingSetupPageView { key: "{scope}", port: Port(port), holding_slug: holding_slug }
    }
}

#[component]
fn PostingSetupPageView(port: Port, holding_slug: String) -> Element {
    posting_setup_page_body(port.0, holding_slug)
}

fn posting_setup_page_body(port: Arc<dyn SupplyPort>, holding_slug: String) -> Element {
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Posting setup", &holding_slug)}
            {PostingSetupJourney(port)}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::Fut;
    use crate::port::{
        LandedCost, PostingAccount, PostingChart, PromiseHistory, PromiseHistoryEntry,
        PromiseOpenLine, PromiseScheduleLine, PurchaseOrderDetailLine, QualityAlertRow,
        QualityDecision, QualityLotOption, QualityMetric, QualityStockOption,
        StockRegisterTotals,
    };

    fn landed(status: &str) -> LandedCost {
        LandedCost {
            id: "cost-1".to_owned(),
            number: "LC-1".to_owned(),
            status: status.to_owned(),
            version: 1,
            fulfillment_id: "receipt-1".to_owned(),
            fulfillment_number: "GR-1".to_owned(),
            order_id: "order-1".to_owned(),
            order_number: "PO-1".to_owned(),
            cost_date: "2026-12-20".to_owned(),
            description: "Freight for receipt".to_owned(),
            allocation_method: "quantity".to_owned(),
            amount_minor: 1250,
            currency: "THB".to_owned(),
            credit_account_id: "acct-1".to_owned(),
            warehouse_name: "Main".to_owned(),
        }
    }

    #[test]
    fn rfq_create_receipt_bound_to_held_key() {
        let key = "supply-rfq-0123456789abcdef0123456789abcdef-1";
        let good = RfqReceipt {
            id: format!("rfq-{key}"),
            version: 1,
        };
        assert!(rfq_create_ok(key, &good));
        let wrong_id = RfqReceipt {
            id: "rfq-new-1".to_owned(),
            version: 1,
        };
        assert!(!rfq_create_ok(key, &wrong_id));
        let wrong_version = RfqReceipt {
            id: format!("rfq-{key}"),
            version: 2,
        };
        assert!(!rfq_create_ok(key, &wrong_version));
        assert!(!rfq_create_ok("supply-rfq-0123456789abcdef0123456789abcdef-2", &good));
    }

    #[test]
    fn rfq_act_pending_blocks_second_submit() {
        assert!(rfq_act_pending_blocked(Some("rfq-1"), "rfq-1", true));
        assert!(!rfq_act_pending_blocked(Some("rfq-1"), "rfq-1", false));
        assert!(!rfq_act_pending_blocked(Some("rfq-2"), "rfq-1", true));
        assert!(!rfq_act_pending_blocked(None, "rfq-1", true));
    }

    #[test]
    fn quality_disposition_helpers_cover_server_rules() {
        let ok = quality_disposition_problems(
            2,
            "2026-12-20",
            "2.5",
            "Scrap damaged stock",
            Some(2500),
        );
        assert!(ok.is_empty(), "{ok:?}");
        let partial = quality_disposition_problems(
            2,
            "2026-12-20",
            "1",
            "Scrap damaged stock",
            Some(2500),
        );
        assert!(partial.is_empty(), "{partial:?}");
        let unknown_held = quality_disposition_problems(
            2,
            "2026-12-20",
            "99",
            "Scrap damaged stock",
            None,
        );
        assert!(unknown_held.is_empty(), "{unknown_held:?}");
        assert!(!quality_disposition_problems(
            0,
            "2026-12-20",
            "1",
            "Scrap damaged stock",
            Some(2500),
        )
        .is_empty());
        assert!(!quality_disposition_problems(
            2,
            "2026-02-30",
            "1",
            "Scrap damaged stock",
            Some(2500),
        )
        .is_empty());
        for quantity in ["0", "0.000", "-1", "1.2345", "abc", ""] {
            assert!(
                !quality_disposition_problems(
                    2,
                    "2026-12-20",
                    quantity,
                    "Scrap damaged stock",
                    Some(250000),
                )
                .is_empty(),
                "{quantity}"
            );
        }
        let over_held = quality_disposition_problems(
            2,
            "2026-12-20",
            "2.501",
            "Scrap damaged stock",
            Some(2500),
        );
        assert!(over_held
            .iter()
            .any(|problem| problem.contains("cannot exceed")));
        assert!(!quality_disposition_problems(
            2,
            "2026-12-20",
            "1",
            "Nope",
            Some(2500),
        )
        .is_empty());
        let built = quality_disposition_input(
            2,
            " 2026-12-20 ",
            " 2.5 ",
            " Scrap damaged stock ",
        );
        assert_eq!(built.expected_version, 2);
        assert_eq!(built.disposition_date, "2026-12-20");
        assert_eq!(built.quantity, "2.5");
        assert_eq!(built.reason, "Scrap damaged stock");
    }

    #[test]
    fn supplier_save_helpers_cover_server_rules() {
        let ok = supplier_save_problems(
            "SUP-1", "Acme Supplies", "45", "12.50", "active", "", "unknown", None, false,
        );
        assert!(ok.is_empty(), "{ok:?}");
        let defaulted = supplier_save_problems(
            " SUP-1 ", " Acme Supplies ", "", "0", "blocked", "ap@acme.co", "granted", None, false,
        );
        assert!(defaulted.is_empty(), "{defaulted:?}");
        assert!(!supplier_save_problems(
            "S", "Acme Supplies", "30", "0", "active", "", "unknown", None, false,
        )
        .is_empty());
        assert!(!supplier_save_problems(
            "SUP-1", "A", "30", "0", "active", "", "unknown", None, false,
        )
        .is_empty());
        for terms in ["366", "-1", "abc", "1.5"] {
            assert!(
                !supplier_save_problems(
                    "SUP-1", "Acme Supplies", terms, "0", "active", "", "unknown", None, false,
                )
                .is_empty(),
                "{terms}"
            );
        }
        for credit in ["1.005", "12.", "", "-5", "1,000"] {
            assert!(
                !supplier_save_problems(
                    "SUP-1", "Acme Supplies", "30", credit, "active", "", "unknown", None, false,
                )
                .is_empty(),
                "{credit}"
            );
        }
        assert!(!supplier_save_problems(
            "SUP-1", "Acme Supplies", "30", "0", "archived", "", "unknown", None, false,
        )
        .is_empty());
        assert!(!supplier_save_problems(
            "SUP-1", "Acme Supplies", "30", "0", "active", "nope", "unknown", None, false,
        )
        .is_empty());
        assert!(!supplier_save_problems(
            "SUP-1", "Acme Supplies", "30", "0", "active", "", "maybe", None, false,
        )
        .is_empty());
        assert!(!supplier_save_problems(
            "SUP-1", "Acme Supplies", "30", "0", "active", "", "unknown", None, true,
        )
        .is_empty());
        assert!(supplier_save_problems(
            "SUP-1", "Acme Supplies", "30", "0", "active", "", "unknown", Some(2), true,
        )
        .is_empty());
        let built = supplier_save_input(
            " SUP-1 ", " Acme Supplies ", "", "", " active ", " ", " unknown ", None,
        );
        assert_eq!(built.code, "SUP-1");
        assert_eq!(built.name, "Acme Supplies");
        assert_eq!(built.payment_terms_days, 30);
        assert_eq!(built.credit_limit, "0");
        assert_eq!(built.notification_email, "");
        let suppliers = vec![Supplier {
            id: "party-1".to_owned(), code: "SUP-1".to_owned(), name: "Acme".to_owned(),
            currency: "THB".to_owned(), status: "active".to_owned(), version: 1,
            payment_terms_days: 30, credit_limit_minor: 0,
            notification_email: String::new(), notification_consent: "unknown".to_owned(),
        }];
        assert!(supplier_save_ready(&suppliers[0]));
        assert_eq!(supplier_by_id(&suppliers, "party-1").map(|s| s.code.as_str()), Some("SUP-1"));
        assert!(supplier_by_id(&suppliers, "party-9").is_none());
        let denied = SupplyError::Forbidden;
        assert!(supplier_replay_held(Some("party-1"), "party-1", Some(&denied)));
        assert!(!supplier_replay_held(Some("party-1"), "party-2", Some(&denied)));
        assert!(!supplier_replay_held(None, "party-1", Some(&denied)));
    }

    #[test]
    fn landed_actions_follow_status() {
        assert_eq!(landed_actions("submitted").len(), 3);
        assert_eq!(landed_actions("approved"), vec![("post".to_owned(), "Post".to_owned())]);
        assert!(landed_actions("posted").is_empty());
        assert!(landed_transition_problems("post", "submitted", 1, "Reviewed freight").iter().any(|p| p.contains("cannot take")));
        assert!(landed_transition_problems("approve", "submitted", 1, "Reviewed freight").is_empty());
        assert!(!landed_transition_problems("approve", "submitted", 1, "no").is_empty());
        assert_eq!(next_landed_status("approve"), Some("approved"));
        assert_eq!(landed_row(&landed("submitted")).tag, "12.50 THB");
    }

    #[test]
    fn landed_create_problems_cover_blocker_and_early_date() {
        let ok = landed_create_problems(
            "receipt-1", "2026-12-20", "Freight for receipt", "quantity", "12.50", "acct-1",
            None, Some("2026-12-19"),
        );
        assert!(ok.is_empty(), "{ok:?}");
        let blocked = landed_create_problems(
            "receipt-1", "2026-12-20", "Freight for receipt", "quantity", "12.50", "acct-1",
            Some("Stock has moved."), Some("2026-12-19"),
        );
        assert!(blocked.iter().any(|p| p == "Stock has moved."));
        let early = landed_create_problems(
            "receipt-1", "2026-12-18", "Freight for receipt", "quantity", "12.50", "acct-1",
            None, Some("2026-12-19"),
        );
        assert!(early.iter().any(|p| p.contains("cannot precede")));
        let zero = landed_create_problems(
            "receipt-1", "2026-12-20", "Freight for receipt", "quantity", "0.00", "acct-1",
            None, None,
        );
        assert!(zero.iter().any(|p| p.contains("positive")));
    }

    #[test]
    fn po_save_helpers_cover_server_rules() {
        let products = vec![
            Product {
                id: "product-1".to_owned(),
                sku: "AB-1".to_owned(),
                name: "Widget".to_owned(),
                unit: "pcs".to_owned(),
                tracking_mode: "none".to_owned(),
                item_type: "stock".to_owned(),
                price_minor: 1250,
                tax_bps: 700,
                status: "active".to_owned(),
                version: 1,
            },
            Product {
                id: "product-2".to_owned(),
                sku: "SV-1".to_owned(),
                name: "Service".to_owned(),
                unit: "hrs".to_owned(),
                tracking_mode: "none".to_owned(),
                item_type: "service".to_owned(),
                price_minor: 5000,
                tax_bps: 700,
                status: "active".to_owned(),
                version: 1,
            },
            Product {
                id: "product-3".to_owned(),
                sku: "AB-3".to_owned(),
                name: "Old widget".to_owned(),
                unit: "pcs".to_owned(),
                tracking_mode: "none".to_owned(),
                item_type: "stock".to_owned(),
                price_minor: 900,
                tax_bps: 700,
                status: "archived".to_owned(),
                version: 1,
            },
        ];
        let ok_line = PurchaseOrderSaveLineDraft {
            product_id: "product-1".to_owned(),
            quantity: "2.5".to_owned(),
            price: "12.50".to_owned(),
            tax_bps: "700".to_owned(),
        };
        let ok_lines = vec![ok_line.clone()];
        let check = |party: &str,
                     warehouse: &str,
                     order: &str,
                     due: &str,
                     note: &str,
                     lines: &[PurchaseOrderSaveLineDraft],
                     expected: Option<i64>,
                     revising: bool| {
            po_save_problems(party, warehouse, order, due, note, lines, &products, expected, revising)
        };
        let ok = check(
            "party-1",
            "warehouse-1",
            "2026-12-20",
            "2026-12-27",
            "Weekly restock",
            &ok_lines,
            None,
            false,
        );
        assert!(ok.is_empty(), "{ok:?}");
        assert!(check(
            "",
            "warehouse-1",
            "2026-12-20",
            "2026-12-27",
            "Weekly restock",
            &ok_lines,
            None,
            false,
        )
        .iter()
        .any(|p| p.contains("supplier")));
        assert!(check(
            "party-1",
            "",
            "2026-12-20",
            "2026-12-27",
            "Weekly restock",
            &ok_lines,
            None,
            false,
        )
        .iter()
        .any(|p| p.contains("warehouse")));
        assert!(check(
            "party-1",
            "warehouse-1",
            "2026-13-01",
            "2026-12-27",
            "Weekly restock",
            &ok_lines,
            None,
            false,
        )
        .iter()
        .any(|p| p.contains("Order date")));
        assert!(check(
            "party-1",
            "warehouse-1",
            "2026-12-20",
            "2026-12-19",
            "Weekly restock",
            &ok_lines,
            None,
            false,
        )
        .iter()
        .any(|p| p.contains("on or after")));
        assert!(check(
            "party-1",
            "warehouse-1",
            "2026-12-20",
            "2026-12-27",
            &"a".repeat(2001),
            &ok_lines,
            None,
            false,
        )
        .iter()
        .any(|p| p.contains("2000")));
        assert!(check(
            "party-1",
            "warehouse-1",
            "2026-12-20",
            "2026-12-27",
            "Weekly restock",
            &[],
            None,
            false,
        )
        .iter()
        .any(|p| p.contains("at least one")));
        let many: Vec<PurchaseOrderSaveLineDraft> = (0..21)
            .map(|index| PurchaseOrderSaveLineDraft {
                product_id: format!("product-{index}"),
                ..ok_line.clone()
            })
            .collect();
        assert!(check(
            "party-1",
            "warehouse-1",
            "2026-12-20",
            "2026-12-27",
            "Weekly restock",
            &many,
            None,
            false,
        )
        .iter()
        .any(|p| p.contains("20 lines")));
        assert!(check(
            "party-1",
            "warehouse-1",
            "2026-12-20",
            "2026-12-27",
            "Weekly restock",
            &[ok_line.clone(), ok_line.clone()],
            None,
            false,
        )
        .iter()
        .any(|p| p.contains("one line per product")));
        for quantity in ["0", "1.2345", "", "-1"] {
            let lines = vec![PurchaseOrderSaveLineDraft {
                quantity: quantity.to_owned(),
                ..ok_line.clone()
            }];
            assert!(check(
                "party-1",
                "warehouse-1",
                "2026-12-20",
                "2026-12-27",
                "Weekly restock",
                &lines,
                None,
                false,
            )
            .iter()
            .any(|p| p.contains("quantity")), "{quantity}");
        }
        for price in ["12.345", "-1", ""] {
            let lines = vec![PurchaseOrderSaveLineDraft {
                price: price.to_owned(),
                ..ok_line.clone()
            }];
            assert!(check(
                "party-1",
                "warehouse-1",
                "2026-12-20",
                "2026-12-27",
                "Weekly restock",
                &lines,
                None,
                false,
            )
            .iter()
            .any(|p| p.contains("price")), "{price}");
        }
        for tax in ["10001", "-1", "abc", ""] {
            let lines = vec![PurchaseOrderSaveLineDraft {
                tax_bps: tax.to_owned(),
                ..ok_line.clone()
            }];
            assert!(check(
                "party-1",
                "warehouse-1",
                "2026-12-20",
                "2026-12-27",
                "Weekly restock",
                &lines,
                None,
                false,
            )
            .iter()
            .any(|p| p.contains("tax rate")), "{tax}");
        }
        let no_product = vec![PurchaseOrderSaveLineDraft {
            product_id: String::new(),
            ..ok_line.clone()
        }];
        assert!(check(
            "party-1",
            "warehouse-1",
            "2026-12-20",
            "2026-12-27",
            "Weekly restock",
            &no_product,
            None,
            false,
        )
        .iter()
        .any(|p| p.contains("choose a product")));
        let service = vec![PurchaseOrderSaveLineDraft {
            product_id: "product-2".to_owned(),
            ..ok_line.clone()
        }];
        assert!(check(
            "party-1",
            "warehouse-1",
            "2026-12-20",
            "2026-12-27",
            "Weekly restock",
            &service,
            None,
            false,
        )
        .iter()
        .any(|p| p.contains("supplier bills")));
        let archived = vec![PurchaseOrderSaveLineDraft {
            product_id: "product-3".to_owned(),
            ..ok_line.clone()
        }];
        assert!(check(
            "party-1",
            "warehouse-1",
            "2026-12-20",
            "2026-12-27",
            "Weekly restock",
            &archived,
            None,
            false,
        )
        .iter()
        .any(|p| p.contains("active product")));
        let unknown = vec![PurchaseOrderSaveLineDraft {
            product_id: "product-9".to_owned(),
            ..ok_line.clone()
        }];
        assert!(check(
            "party-1",
            "warehouse-1",
            "2026-12-20",
            "2026-12-27",
            "Weekly restock",
            &unknown,
            None,
            false,
        )
        .iter()
        .any(|p| p.contains("active product")));
        let free = vec![PurchaseOrderSaveLineDraft {
            quantity: "1".to_owned(),
            price: "0.00".to_owned(),
            tax_bps: "0".to_owned(),
            ..ok_line.clone()
        }];
        assert!(check(
            "party-1",
            "warehouse-1",
            "2026-12-20",
            "2026-12-27",
            "Weekly restock",
            &free,
            None,
            false,
        )
        .iter()
        .any(|p| p.contains("Order total")));
        assert!(check(
            "party-1",
            "warehouse-1",
            "2026-12-20",
            "2026-12-27",
            "Weekly restock",
            &ok_lines,
            None,
            true,
        )
        .iter()
        .any(|p| p.contains("Refresh the purchase order")));
        assert!(check(
            "party-1",
            "warehouse-1",
            "2026-12-20",
            "2026-12-27",
            "Weekly restock",
            &ok_lines,
            Some(2),
            true,
        )
        .is_empty());
        let built = po_save_input(
            " party-1 ",
            " warehouse-1 ",
            " 2026-12-20 ",
            "2026-12-27",
            " Weekly restock ",
            &ok_lines,
            Some(2),
        );
        assert_eq!(built.party_id, "party-1");
        assert_eq!(built.warehouse_id.as_deref(), Some("warehouse-1"));
        assert_eq!(built.order_date, "2026-12-20");
        assert_eq!(built.note, "Weekly restock");
        assert_eq!(built.expected_version, Some(2));
        assert_eq!(built.lines[0].product_id, "product-1");
        assert_eq!(built.lines[0].quantity, "2.5");
        assert_eq!(built.lines[0].price, "12.50");
        assert_eq!(built.lines[0].tax_bps, 700);
        let no_warehouse = po_save_input(
            "party-1",
            " ",
            "2026-12-20",
            "2026-12-27",
            "Weekly restock",
            &ok_lines,
            None,
        );
        assert!(no_warehouse.warehouse_id.is_none());
        let suppliers = vec![
            Supplier {
                id: "party-1".to_owned(),
                code: "SUP-1".to_owned(),
                name: "Acme".to_owned(),
                currency: "THB".to_owned(),
                status: "active".to_owned(),
                version: 1,
                payment_terms_days: 30,
                credit_limit_minor: 0,
                notification_email: String::new(),
                notification_consent: "unknown".to_owned(),
            },
            Supplier {
                id: "party-2".to_owned(),
                code: "SUP-2".to_owned(),
                name: "Blocked".to_owned(),
                currency: "THB".to_owned(),
                status: "blocked".to_owned(),
                version: 1,
                payment_terms_days: 30,
                credit_limit_minor: 0,
                notification_email: String::new(),
                notification_consent: "unknown".to_owned(),
            },
        ];
        assert_eq!(
            po_save_supplier_options(&suppliers),
            vec![("party-1".to_owned(), "Acme".to_owned())]
        );
        let warehouses = vec![
            Warehouse {
                id: "warehouse-1".to_owned(),
                branch_id: "branch-1".to_owned(),
                code: "WH1".to_owned(),
                name: "Main".to_owned(),
                status: "active".to_owned(),
                version: 1,
            },
            Warehouse {
                id: "warehouse-2".to_owned(),
                branch_id: "branch-1".to_owned(),
                code: "WH2".to_owned(),
                name: "Spare".to_owned(),
                status: "archived".to_owned(),
                version: 1,
            },
        ];
        assert_eq!(
            po_save_warehouse_options(&warehouses),
            vec![("warehouse-1".to_owned(), "Main".to_owned())]
        );
        assert_eq!(
            po_save_product_options(&products),
            vec![("product-1".to_owned(), "AB-1 · Widget".to_owned())]
        );
        let detail = PurchaseOrderDetail {
            id: "order-1".to_owned(),
            number: "PO-1".to_owned(),
            state: "draft".to_owned(),
            version: 2,
            party_id: "party-1".to_owned(),
            party_name: "Acme".to_owned(),
            warehouse_id: Some("warehouse-1".to_owned()),
            currency: "THB".to_owned(),
            order_date: "2026-12-20".to_owned(),
            due_date: "2026-12-27".to_owned(),
            note: "Weekly restock".to_owned(),
            subtotal_minor: 3125,
            tax_minor: 219,
            discount_approval_required: false,
            lines: vec![PurchaseOrderDetailLine {
                id: "order-1-line-0".to_owned(),
                product_id: "product-1".to_owned(),
                description: "Widget".to_owned(),
                sku: "AB-1".to_owned(),
                unit: "pcs".to_owned(),
                tracking_mode: "none".to_owned(),
                item_type: "stock".to_owned(),
                quantity_milli: 2500,
                fulfilled_milli: 0,
                price_minor: 1250,
                tax_bps: 700,
                subtotal_minor: 3125,
                tax_minor: 219,
                ordinal: 0,
            }],
        };
        let seeds = po_save_seed_drafts(&detail);
        assert_eq!(seeds.len(), 1);
        assert_eq!(seeds[0].product_id, "product-1");
        assert_eq!(seeds[0].quantity, "2.5");
        assert_eq!(seeds[0].price, "12.5");
        assert_eq!(seeds[0].tax_bps, "700");
        let denied = SupplyError::Forbidden;
        assert!(po_save_replay_held(Some("order-1"), "order-1", Some(&denied)));
        assert!(!po_save_replay_held(Some("order-1"), "order-2", Some(&denied)));
        assert!(!po_save_replay_held(None, "order-1", Some(&denied)));
        assert!(!po_save_replay_held(Some("order-1"), "order-1", None));
    }

    #[test]
    fn list_filters_match_visible_text() {
        let orders = vec![PurchaseOrder {
            id: "order-1".to_owned(), number: "PO-1".to_owned(), state: "confirmed".to_owned(),
            version: 1, party_name: "Acme Supplies".to_owned(), warehouse_id: "wh-1".to_owned(),
            currency: "THB".to_owned(), order_date: "2026-12-01".to_owned(),
            due_date: "2026-12-10".to_owned(), subtotal_minor: 1000, tax_minor: 70,
        }];
        assert_eq!(filter_purchase_orders(&orders, "acme").len(), 1);
        assert!(filter_purchase_orders(&orders, "missing").is_empty());
        assert_eq!(po_row(&orders[0]).tag, "10.70 THB");
        let suppliers = vec![Supplier {
            id: "party-1".to_owned(), code: "SUP-1".to_owned(), name: "Acme".to_owned(),
            currency: "THB".to_owned(), status: "active".to_owned(), version: 1,
            payment_terms_days: 30, credit_limit_minor: 0,
            notification_email: String::new(), notification_consent: "unknown".to_owned(),
        }];
        assert_eq!(filter_suppliers(&suppliers, "sup-1").len(), 1);
        assert_eq!(supplier_row(&suppliers[0]).title, "Acme");
    }

    fn decision(can_cancel: bool, can_review: bool) -> QualityDecision {
        QualityDecision {
            can_inspect: false,
            can_release: false,
            can_cancel,
            can_review_cancellation: can_review,
            can_disposition: false,
        }
    }

    fn hold(decision: QualityDecision) -> QualityHoldRow {
        QualityHoldRow {
            id: "hold-1".to_owned(),
            warehouse_id: "wh-1".to_owned(),
            product_id: "prod-1".to_owned(),
            product_name: "Widget".to_owned(),
            product_unit: "pc".to_owned(),
            tracking_mode: "lot".to_owned(),
            warehouse_name: "Main".to_owned(),
            lot_id: Some("lot-1".to_owned()),
            lot_code: "L1".to_owned(),
            serial_number: String::new(),
            expiry_date: String::new(),
            reason: "Damaged packaging".to_owned(),
            due_date: "2026-12-25".to_owned(),
            status: "held".to_owned(),
            version: 1,
            last_result: None,
            held_quantity_milli: Some(5000),
            quantity_scope: "lot".to_owned(),
            spec_id: None,
            eligible_count: 1,
            decision,
            next_action: "Review".to_owned(),
        }
    }

    fn workspace() -> QualityWorkspace {
        QualityWorkspace {
            holds: Vec::new(),
            stock: vec![QualityStockOption {
                warehouse_id: "wh-1".to_owned(), product_id: "prod-1".to_owned(),
                quantity_milli: 9000, version: 3, product_name: "Widget".to_owned(),
                tracking_mode: "lot".to_owned(), warehouse_name: "Main".to_owned(),
            }],
            lots: vec![
                QualityLotOption {
                    id: "lot-1".to_owned(), warehouse_id: "wh-1".to_owned(),
                    product_id: "prod-1".to_owned(), quantity_milli: 4000, balance_version: 2,
                    product_name: "Widget".to_owned(), warehouse_name: "Main".to_owned(),
                    tracking_mode: "lot".to_owned(), lot_code: "L1".to_owned(),
                    serial_number: String::new(), expiry_date: String::new(), quality_held: false,
                },
                QualityLotOption {
                    id: "lot-2".to_owned(), warehouse_id: "wh-1".to_owned(),
                    product_id: "prod-1".to_owned(), quantity_milli: 1000, balance_version: 5,
                    product_name: "Widget".to_owned(), warehouse_name: "Main".to_owned(),
                    tracking_mode: "lot".to_owned(), lot_code: "L2".to_owned(),
                    serial_number: String::new(), expiry_date: String::new(), quality_held: true,
                },
            ],
            products: Vec::new(),
            specifications: Vec::new(),
            spec_metrics: Vec::new(),
            can_hold: true,
            can_manage_specs: false,
        }
    }

    #[test]
    fn quality_create_uses_workspace_versions_and_skips_held_lots() {
        let ws = workspace();
        let input = quality_create_input(&ws, "wh-1", "prod-1", Some("lot-1"), "2026-12-25", "Damaged packaging")
            .expect("stock versions");
        assert_eq!(input.expected_stock_version, 3);
        assert_eq!(input.expected_lot_version, Some(2));
        assert!(quality_create_input(&ws, "wh-1", "prod-1", Some("lot-2"), "2026-12-25", "Damaged packaging").is_none());
        assert_eq!(quality_lot_options(&ws, "wh-1", "prod-1").len(), 1);
        assert!(quality_create_problems(&ws, "wh-1", "prod-1", Some("lot-2"), "2026-12-25", "Damaged packaging")
            .iter().any(|p| p.contains("lot or serial")));
        assert!(quality_create_problems(&ws, "wh-1", "prod-1", None, "2026-13-01", "Damaged packaging")
            .iter().any(|p| p.contains("due date")));
    }

    #[test]
    fn quality_inspect_and_cancel_gates_follow_server_decision() {
        let plain = QualityDetail {
            hold: hold(decision(true, false)),
            inspections: Vec::new(),
            spec_metrics: Vec::new(),
        };
        assert_eq!(quality_cancel_actions(&plain.hold).len(), 1);
        assert_eq!(quality_cancel_actions(&hold(decision(false, true))).len(), 2);
        assert!(quality_cancel_actions(&hold(decision(false, false))).is_empty());
        assert!(quality_inspect_problems(&plain, Some("pass"), "Seal intact and dry", &[]).is_empty());
        assert!(!quality_inspect_problems(&plain, None, "Seal intact and dry", &[]).is_empty());
        let measured = QualityDetail {
            spec_metrics: vec![QualityMetric {
                id: "metric-1".to_owned(), spec_id: "spec-1".to_owned(), code: "temp".to_owned(), label: "Temperature".to_owned(),
                unit: "C".to_owned(), minimum: Some("2".to_owned()), maximum: Some("8".to_owned()),
                ordinal: 1,
            }],
            ..plain.clone()
        };
        assert!(quality_inspect_problems(&measured, None, "Probe reading recorded", &[("metric-1".to_owned(), "5.5".to_owned())]).is_empty());
        assert!(!quality_inspect_problems(&measured, None, "Probe reading recorded", &[]).is_empty());
        assert!(!quality_inspect_problems(&measured, None, "Probe reading recorded", &[("metric-1".to_owned(), "hot".to_owned())]).is_empty());
        assert!(measured_value_ok("-0.5"));
        assert!(!measured_value_ok("1.1234567"));
    }

    fn spec_workspace() -> QualityWorkspace {
        let mut ws = workspace();
        ws.products = vec![QualityProductOption {
            id: "prod-1".to_owned(),
            sku: "W-1".to_owned(),
            name: "Widget".to_owned(),
        }];
        ws.specifications = vec![
            QualitySpec {
                id: "spec-1".to_owned(),
                product_id: "prod-1".to_owned(),
                name: "Storage limits".to_owned(),
                status: "draft".to_owned(),
                version: 2,
                sku: "W-1".to_owned(),
                product_name: "Widget".to_owned(),
            },
            QualitySpec {
                id: "spec-2".to_owned(),
                product_id: "prod-1".to_owned(),
                name: "Old limits".to_owned(),
                status: "active".to_owned(),
                version: 3,
                sku: "W-1".to_owned(),
                product_name: "Widget".to_owned(),
            },
        ];
        ws.spec_metrics = vec![
            QualityMetric {
                id: "metric-1".to_owned(),
                spec_id: "spec-1".to_owned(),
                code: "temp".to_owned(),
                label: "Temperature".to_owned(),
                unit: "C".to_owned(),
                minimum: Some("2".to_owned()),
                maximum: Some("8".to_owned()),
                ordinal: 1,
            },
            QualityMetric {
                id: "metric-2".to_owned(),
                spec_id: "spec-2".to_owned(),
                code: "weight".to_owned(),
                label: "Net weight".to_owned(),
                unit: "kg".to_owned(),
                minimum: Some("9.9".to_owned()),
                maximum: None,
                ordinal: 1,
            },
        ];
        ws.can_manage_specs = true;
        ws
    }

    #[test]
    fn quality_spec_helpers_mirror_server_rules() {
        let ws = spec_workspace();
        let draft = &ws.specifications[0];
        let active = &ws.specifications[1];
        assert_eq!(quality_spec_actions(draft).len(), 2);
        assert_eq!(quality_spec_actions(draft)[0].0, "activate");
        assert_eq!(quality_spec_actions(draft)[1].0, "cancel");
        assert!(quality_spec_actions(active).is_empty());
        let rows = quality_spec_rows(&ws);
        assert_eq!(rows.len(), 2);
        assert!(rows[0].title.contains("Storage limits"));
        assert!(rows[0].sub.contains("Temperature 2–8 C"));
        assert_eq!(rows[0].tag, "W-1");
        let mine = quality_spec_metrics_for(&ws, "spec-1");
        assert_eq!(mine.len(), 1);
        assert_eq!(mine[0].code, "temp");
        let text = quality_spec_lines_text(&mine);
        assert_eq!(text, "temp | Temperature | C | 2 | 8");
        assert_eq!(quality_spec_metric_lines(&text).expect("lines"), mine);
        let parsed = quality_spec_metric_lines("\nweight | Net weight | kg | 9.9 |\n\n")
            .expect("lines");
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].minimum.as_deref(), Some("9.9"));
        assert_eq!(parsed[0].maximum.as_deref(), Some(""));
        assert!(quality_spec_metric_lines("a | b | c | 1 | 2 | 3").is_err());
        let good = quality_spec_save_problems(&ws.products, "prod-1", "Storage limits", &mine);
        assert!(good.is_empty(), "{good:?}");
        assert!(quality_spec_save_problems(&ws.products, "prod-9", "Storage limits", &mine)
            .iter()
            .any(|p| p.contains("Choose a product")));
        assert!(quality_spec_save_problems(&ws.products, "prod-1", "No", &mine)
            .iter()
            .any(|p| p.contains("specification name")));
        let mut dup = mine.clone();
        dup.push(mine[0].clone());
        assert!(quality_spec_save_problems(&ws.products, "prod-1", "Storage limits", &dup)
            .iter()
            .any(|p| p.contains("unique")));
        let mut flipped = mine.clone();
        flipped[0].minimum = Some("9".to_owned());
        assert!(quality_spec_save_problems(&ws.products, "prod-1", "Storage limits", &flipped)
            .iter()
            .any(|p| p.contains("minimum cannot exceed")));
        let mut unbounded = mine.clone();
        unbounded[0].minimum = None;
        unbounded[0].maximum = None;
        assert!(quality_spec_save_problems(&ws.products, "prod-1", "Storage limits", &unbounded)
            .iter()
            .any(|p| p.contains("needs a minimum or maximum")));
        assert!(quality_spec_metric_problems(&[]).iter().any(|p| p.contains("one and fifty")));
        let input = quality_spec_save_input(" prod-1 ", " Storage limits ", Some(2), &parsed);
        assert_eq!(input.product_id, "prod-1");
        assert_eq!(input.name, "Storage limits");
        assert_eq!(input.expected_version, Some(2));
        assert_eq!(input.metrics[0].maximum, None);
        assert!(quality_spec_action_problems("activate", 2, "Limits reviewed against plan").is_empty());
        assert!(quality_spec_action_problems("publish", 2, "Limits reviewed against plan")
            .iter()
            .any(|p| p.contains("activate or cancel")));
        assert!(quality_spec_action_problems("cancel", 0, "Limits reviewed against plan")
            .iter()
            .any(|p| p.contains("Refresh the draft")));
        assert!(quality_spec_action_problems("cancel", 2, "No")
            .iter()
            .any(|p| p.contains("decision reason")));
        let action = quality_spec_action_input(" cancel ", 2, " Draft abandoned after review ");
        assert_eq!(action.action, "cancel");
        assert_eq!(action.reason, "Draft abandoned after review");
    }

    #[test]
    fn quality_cancellation_helpers_merge_pages() {
        let revision = format!("qch1:{}", "b".repeat(64));
        let row = |id: &str, version: i64, action: &str| QualityCancellationRow {
            id: id.to_owned(),
            hold_id: "hold-1".to_owned(),
            version,
            action: action.to_owned(),
            reason: "Duplicate hold placed in error".to_owned(),
            actor_id: "user-1".to_owned(),
            created_at: 1766000000000,
        };
        let first = QualityCancellationPage {
            items: vec![row("cancel-3", 3, "approve"), row("cancel-2", 2, "request")],
            next_before: Some(2),
            head_version: 5,
            history_revision: revision.clone(),
        };
        let second = QualityCancellationPage {
            items: vec![row("cancel-1", 1, "reject")],
            next_before: None,
            head_version: 5,
            history_revision: revision.clone(),
        };
        let rows = quality_cancellation_rows(&first.items);
        assert_eq!(rows[0].title, "Version 3 · approve");
        assert_eq!(rows[0].tag, "user-1");
        let cursor = quality_cancellation_cursor(&first).expect("cursor");
        assert_eq!(cursor.before, 2);
        assert_eq!(cursor.head, 5);
        assert_eq!(cursor.revision, revision);
        assert!(quality_cancellation_cursor(&second).is_none());
        let merged = quality_cancellation_merge(&first, &second).expect("merge");
        assert_eq!(merged.items.len(), 3);
        assert_eq!(merged.items[2].id, "cancel-1");
        assert_eq!(merged.next_before, None);
        assert!(quality_cancellation_merge(&second, &first).is_none());
        let mut overlap = second.clone();
        overlap.items = vec![row("cancel-2", 1, "reject")];
        assert!(quality_cancellation_merge(&first, &overlap).is_none());
        let mut changed_head = second.clone();
        changed_head.head_version = 6;
        assert!(quality_cancellation_merge(&first, &changed_head).is_none());
        let mut changed_revision = second.clone();
        changed_revision.history_revision = format!("qch1:{}", "c".repeat(64));
        assert!(quality_cancellation_merge(&first, &changed_revision).is_none());
        let mut too_new = second.clone();
        too_new.items = vec![row("cancel-9", 2, "reject")];
        assert!(quality_cancellation_merge(&first, &too_new).is_none());
        let empty = QualityCancellationPage {
            items: Vec::new(),
            next_before: None,
            head_version: 5,
            history_revision: revision,
        };
        assert!(quality_cancellation_merge(&first, &empty).is_none());
        assert!(quality_history_changed(&SupplyError::Conflict {
            code: Some("QUALITY_HISTORY_CHANGED".to_owned()),
            message: "Changed.".to_owned(),
        }));
        assert!(!quality_history_changed(&SupplyError::Conflict {
            code: Some("QUALITY_SPEC_CHANGED".to_owned()),
            message: "Changed.".to_owned(),
        }));
        assert!(!quality_history_changed(&SupplyError::Unavailable("down".to_owned())));
    }

    #[test]
    fn posting_problems_require_matching_account_kinds() {
        let account = |id: &str, category: &str, control: &str| PostingAccount {
            id: id.to_owned(), chart_id: "chart-1".to_owned(), code: id.to_owned(),
            name: id.to_owned(), category: category.to_owned(), currency: "THB".to_owned(),
            control_kind: control.to_owned(),
        };
        let view = PostingSetupView {
            company_id: "company-1".to_owned(),
            available: true,
            configured: Some(false),
            version: Some(0),
            can_configure: true,
            context_key: Some("a".repeat(64)),
            configuration: None,
            charts: vec![PostingChart {
                id: "chart-1".to_owned(), name: "Main".to_owned(), base_currency: "THB".to_owned(),
            }],
            accounts: vec![
                account("recv", "asset", "receivable"),
                account("pay", "liability", "payable"),
                account("rev", "revenue", "none"),
                account("inv", "asset", "none"),
                account("clear", "liability", "none"),
                account("cogs", "expense", "none"),
                account("vat-in", "asset", "none"),
                account("vat-out", "liability", "none"),
                account("cash", "asset", "bank"),
            ],
            unavailable_reason: None,
        };
        assert!(posting_ready(&view));
        let good: Vec<String> = ["recv", "pay", "rev", "inv", "clear", "cogs", "vat-in", "vat-out", "cash"]
            .iter().map(|value| value.to_string()).collect();
        assert!(posting_problems(&view, "chart-1", "THB", "Initial company setup", &good).is_empty());
        let mut wrong = good.clone();
        wrong[8] = "recv".to_owned();
        let found = posting_problems(&view, "chart-1", "THB", "Initial company setup", &wrong);
        assert!(found.iter().any(|p| p.contains("Cash account")), "{found:?}");
        assert!(!posting_problems(&view, "chart-1", "USD", "Initial company setup", &good).is_empty());
        let input = posting_input(&view, "chart-1", "THB", "Initial company setup", &good).expect("posting input");
        assert_eq!(input.cash_account_id, "cash");
        assert_eq!(posting_account_options(&view, "chart-1", "THB", "asset", "bank").len(), 1);
        let mut alien = view.clone();
        alien.company_id = "company-2".to_owned();
        assert!(posting_ready(&alien));
        let mut rotated = view.clone();
        rotated.context_key = Some("b".repeat(64));
        for bad_company in ["", "bad company!", "co 1"] {
            let mut bad = view.clone();
            bad.company_id = bad_company.to_owned();
            assert!(!posting_ready(&bad), "{bad_company:?}");
            assert!(!posting_problems(&bad, "chart-1", "THB", "Initial company setup", &good).is_empty());
        }
        let mut long_company = view.clone();
        long_company.company_id = "c".repeat(201);
        assert!(!posting_ready(&long_company));
        let receipt = PostingReceipt {
            id: "company-1".to_owned(),
            status: "configured".to_owned(),
            version: 1,
        };
        assert!(posting_create_ok("company-1", "supply-posting-x-1", &receipt));
        assert!(!posting_create_ok("company-2", "supply-posting-x-1", &receipt));
        assert!(!posting_create_ok("", "supply-posting-x-1", &receipt));
        assert!(!posting_create_ok("company-1", "", &receipt));
        let mut version_two = receipt.clone();
        version_two.version = 2;
        assert!(!posting_create_ok("company-1", "supply-posting-x-1", &version_two));
        let held = Some(("company-1", view.context_key.as_deref().unwrap()));
        let down = SupplyError::Unavailable("down".to_owned());
        assert!(posting_replay_held(held, Some(&view), Some(&down)));
        assert!(!posting_replay_held(held, Some(&alien), Some(&down)));
        assert!(!posting_replay_held(held, Some(&rotated), Some(&down)));
        assert!(!posting_replay_held(held, None, Some(&down)));
        assert!(!posting_replay_held(None, Some(&view), Some(&down)));
        assert!(!posting_replay_held(held, Some(&view), Some(&SupplyError::Invalid("no".to_owned()))));
        assert!(!posting_replay_held(held, Some(&view), None));
    }

    fn po_detail(state: &str, discount: bool) -> PurchaseOrderDetail {
        PurchaseOrderDetail {
            id: "order-1".to_owned(),
            number: "PO-1".to_owned(),
            state: state.to_owned(),
            version: 2,
            party_id: "party-1".to_owned(),
            party_name: "Acme Supply".to_owned(),
            warehouse_id: Some("wh-1".to_owned()),
            currency: "THB".to_owned(),
            order_date: "2026-12-01".to_owned(),
            due_date: "2026-12-10".to_owned(),
            note: String::new(),
            subtotal_minor: 1000,
            tax_minor: 70,
            discount_approval_required: discount,
            lines: vec![PurchaseOrderDetailLine {
                id: "line-1".to_owned(),
                product_id: "prod-1".to_owned(),
                description: "Crates".to_owned(),
                sku: "CRT-1".to_owned(),
                unit: "each".to_owned(),
                tracking_mode: "lot".to_owned(),
                item_type: "stock".to_owned(),
                quantity_milli: 10_000,
                fulfilled_milli: 0,
                price_minor: 100,
                tax_bps: 700,
                subtotal_minor: 1000,
                tax_minor: 70,
                ordinal: 0,
            }],
        }
    }

    #[test]
    fn po_actions_follow_purchase_state_machine() {
        assert_eq!(po_actions("draft").len(), 2);
        assert_eq!(po_actions("submitted").len(), 2);
        assert_eq!(po_actions("confirmed"), vec![("cancel".to_owned(), "Cancel order".to_owned())]);
        assert!(po_actions("fulfilled").is_empty());
        assert!(po_actions("cancelled").is_empty());
        assert_eq!(next_po_status("approve"), Some("confirmed"));
        assert_eq!(next_po_status("return"), Some("draft"));
        assert_eq!(next_po_status("convert"), None);
    }

    #[test]
    fn po_transition_problems_enforce_discount_reason() {
        let submitted = po_detail("submitted", true);
        assert!(po_transition_problems("approve", &submitted, "").iter().any(|p| p.contains("discount")));
        assert!(po_transition_problems("approve", &submitted, "ok").iter().any(|p| p.contains("discount")));
        assert!(po_transition_problems("approve", &submitted, "Discount reviewed").is_empty());
        assert!(po_transition_problems("approve", &submitted, "Discount\u{7}reviewed").iter().any(|p| p.contains("control")));
        assert!(po_transition_problems("return", &submitted, "Retur\u{1b}n to draft").iter().any(|p| p.contains("control")));
        assert!(po_transition_problems("return", &submitted, "Line one\nLine two").is_empty());
        assert!(po_transition_problems("return", &submitted, "").is_empty());
        assert!(po_transition_problems("submit", &submitted, "").iter().any(|p| p.contains("cannot take")));
        let plain = po_detail("submitted", false);
        assert!(po_transition_problems("approve", &plain, "").is_empty());
        assert!(!po_transition_problems("approve", &plain, &"x".repeat(1001)).is_empty());
        let input = po_transition_input("submit", 1, "  ");
        assert_eq!(input.reason, None);
        let input = po_transition_input("approve", 2, "  Discount reviewed  ");
        assert_eq!(input.reason.as_deref(), Some("Discount reviewed"));
        assert!(po_ready(&submitted));
    }

    #[test]
    fn po_transition_stale_matches_conflict_only() {
        assert!(po_transition_stale(&SupplyError::Conflict {
            code: Some("CONFLICT".to_owned()),
            message: "The record changed.".to_owned(),
        }));
        assert!(po_transition_stale(&SupplyError::Conflict {
            code: Some("ORDER_REVERSAL_REQUIRED".to_owned()),
            message: "Use the return workflow.".to_owned(),
        }));
        assert!(po_transition_stale(&SupplyError::Conflict {
            code: None,
            message: "http 409".to_owned(),
        }));
        assert!(!po_transition_stale(&SupplyError::Invalid("no".to_owned())));
        assert!(!po_transition_stale(&SupplyError::Forbidden));
        assert!(!po_transition_stale(&SupplyError::Unauthorized));
        assert!(!po_transition_stale(&SupplyError::NotFound));
        assert!(!po_transition_stale(&SupplyError::Unavailable("down".to_owned())));
    }

    fn reorder_policy(
        current: Option<i64>,
        proposed: Option<i64>,
        retired_at: Option<i64>,
        version: i64,
    ) -> ReorderPolicy {
        ReorderPolicy {
            id: "reorder-1".to_owned(),
            warehouse_id: "wh-1".to_owned(),
            warehouse_name: "Main".to_owned(),
            branch_id: "branch-1".to_owned(),
            product_id: "prod-1".to_owned(),
            sku: "SKU-1".to_owned(),
            product_name: "Chairs".to_owned(),
            unit: "pcs".to_owned(),
            current_reorder_point_milli: current,
            proposed_reorder_point_milli: proposed,
            requested_by: "user-1".to_owned(),
            approved_by: None,
            retired_at,
            version,
            last_decision: None,
            last_review_reason: None,
        }
    }

    #[test]
    fn reorder_status_and_actions_follow_review_state() {
        let pending = reorder_policy(None, Some(25_500), None, 1);
        assert_eq!(reorder_status(&pending), "pending");
        assert_eq!(reorder_actions(&pending).len(), 3);
        assert!(reorder_actions(&pending)
            .iter()
            .any(|(value, _)| value == "withdraw"));
        let approved = reorder_policy(Some(10_000), None, None, 2);
        assert_eq!(reorder_status(&approved), "approved");
        assert_eq!(
            reorder_actions(&approved),
            vec![("retire".to_owned(), "Retire".to_owned())]
        );
        let retired = reorder_policy(None, None, Some(1768003200), 3);
        assert_eq!(reorder_status(&retired), "retired");
        assert!(reorder_actions(&retired).is_empty());
        let unconfigured = reorder_policy(None, None, None, 1);
        assert_eq!(reorder_status(&unconfigured), "unconfigured");
        assert!(reorder_actions(&unconfigured).is_empty());
        assert!(reorder_ready(&pending));
        assert!(reorder_outcome_ok("approve", "approved"));
        assert!(!reorder_outcome_ok("approve", "unconfigured"));
        assert!(reorder_outcome_ok("reject", "unconfigured"));
        assert!(reorder_outcome_ok("withdraw", "approved"));
        assert!(reorder_outcome_ok("retire", "retired"));
        assert!(!reorder_outcome_ok("post", "posted"));
        assert_eq!(reorder_row(&pending).tag, "proposed 25.5 pcs");
        assert_eq!(reorder_row(&approved).tag, "10 pcs");
        assert_eq!(filter_reorder_policies(&[pending.clone()], "sku-1").len(), 1);
        assert!(filter_reorder_policies(&[pending], "missing").is_empty());
    }

    #[test]
    fn reorder_save_problems_mirror_server_rules() {
        let existing = reorder_policy(Some(10_000), None, None, 2);
        let fresh = reorder_save_problems(
            "wh-1",
            "prod-1",
            "25.5",
            "Weekly demand review",
            None,
            None,
        );
        assert!(fresh.is_empty(), "{fresh:?}");
        let revise = reorder_save_problems(
            "wh-1",
            "prod-1",
            "30",
            "Weekly demand review",
            Some(2),
            Some(&existing),
        );
        assert!(revise.is_empty(), "{revise:?}");
        let stale = reorder_save_problems(
            "wh-1",
            "prod-1",
            "30",
            "Weekly demand review",
            Some(1),
            Some(&existing),
        );
        assert!(stale.iter().any(|p| p.contains("Refresh")));
        let unexpected = reorder_save_problems(
            "wh-1",
            "prod-1",
            "30",
            "Weekly demand review",
            Some(2),
            None,
        );
        assert!(unexpected.iter().any(|p| p.contains("Refresh")));
        let pending = reorder_policy(None, Some(5_000), None, 1);
        let blocked = reorder_save_problems(
            "wh-1",
            "prod-1",
            "30",
            "Weekly demand review",
            Some(1),
            Some(&pending),
        );
        assert!(blocked.iter().any(|p| p.contains("awaiting review")));
        for point in ["0", "0.000", "1.2345", ""] {
            let bad = reorder_save_problems(
                "wh-1",
                "prod-1",
                point,
                "Weekly demand review",
                None,
                None,
            );
            assert!(bad.iter().any(|p| p.contains("positive")), "{point}");
        }
        let short_reason = reorder_save_problems("wh-1", "prod-1", "5", "low", None, None);
        assert!(short_reason.iter().any(|p| p.contains("at least 5")));
        let no_ids = reorder_save_problems("", "", "5", "Weekly demand review", None, None);
        assert_eq!(no_ids.len(), 2);
        let input = reorder_save_input(" wh-1 ", " prod-1 ", " 25.5 ", " Weekly demand review ", None);
        assert_eq!(input.warehouse_id, "wh-1");
        assert_eq!(input.reorder_point, "25.5");
        assert_eq!(input.expected_version, None);
        let items = vec![existing];
        assert!(reorder_existing(&items, "wh-1", "prod-1").is_some());
        assert!(reorder_existing(&items, "wh-9", "prod-1").is_none());
    }

    #[test]
    fn reorder_transition_problems_and_replay_hold() {
        let pending = reorder_policy(None, Some(25_500), None, 1);
        assert!(reorder_transition_problems(
            "approve",
            &pending,
            "Demand confirmed"
        )
        .is_empty());
        assert!(!reorder_transition_problems("retire", &pending, "Demand confirmed")
            .is_empty());
        assert!(!reorder_transition_problems("approve", &pending, "no").is_empty());
        let input = reorder_transition_input(" approve ", 1, "  Demand confirmed  ");
        assert_eq!(input.action, "approve");
        assert_eq!(input.reason, "Demand confirmed");
        assert!(reorder_replay_held(
            Some("reorder-1"),
            "reorder-1",
            Some(&SupplyError::Unavailable("down".to_owned()))
        ));
        assert!(!reorder_replay_held(
            Some("reorder-2"),
            "reorder-1",
            Some(&SupplyError::Unavailable("down".to_owned()))
        ));
        assert!(!reorder_replay_held(
            Some("reorder-1"),
            "reorder-1",
            Some(&SupplyError::Conflict {
                code: None,
                message: "changed".to_owned(),
            })
        ));
    }

    fn product_fixture() -> Product {
        Product {
            id: "prod-1".to_owned(),
            sku: "AB-1".to_owned(),
            name: "Widget".to_owned(),
            unit: "each".to_owned(),
            tracking_mode: "lot".to_owned(),
            item_type: "stock".to_owned(),
            price_minor: 990,
            tax_bps: 700,
            status: "active".to_owned(),
            version: 2,
        }
    }

    #[test]
    fn product_save_problems_mirror_server_rules() {
        let ok = product_save_problems(
            "stock", "AB-1", "Widget", "", "lot", "9.90", "", "active", None, false,
        );
        assert!(ok.is_empty(), "{ok:?}");
        let service_lot = product_save_problems(
            "service", "SV-1", "Service", "each", "lot", "9.90", "700", "active", None, false,
        );
        assert!(service_lot.iter().any(|p| p.contains("lot or serial")));
        let short_sku = product_save_problems(
            "stock", "A", "Widget", "each", "none", "9.90", "700", "active", None, false,
        );
        assert!(short_sku.iter().any(|p| p.contains("SKU")));
        let bad_price = product_save_problems(
            "stock", "AB-1", "Widget", "each", "none", "12.", "700", "active", None, false,
        );
        assert!(bad_price.iter().any(|p| p.contains("price")));
        for tax in ["10001", "-1", "abc", "1.5"] {
            let bad_tax = product_save_problems(
                "stock", "AB-1", "Widget", "each", "none", "9.90", tax, "active", None, false,
            );
            assert!(bad_tax.iter().any(|p| p.contains("Tax")), "{tax}");
        }
        let unversioned = product_save_problems(
            "stock", "AB-1", "Widget", "each", "none", "9.90", "700", "active", None, true,
        );
        assert!(unversioned.iter().any(|p| p.contains("Refresh")));
        let versioned = product_save_problems(
            "stock", "AB-1", "Widget", "each", "none", "9.90", "700", "active", Some(2), true,
        );
        assert!(versioned.is_empty(), "{versioned:?}");
    }

    #[test]
    fn product_input_filter_and_row_helpers() {
        let input = product_save_input(
            " stock ",
            " AB-1 ",
            " Widget ",
            " ",
            " lot ",
            " 9.90 ",
            " ",
            " active ",
            Some(2),
        );
        assert_eq!(input.sku, "AB-1");
        assert_eq!(input.unit, "each");
        assert_eq!(input.tax_bps, 0);
        assert_eq!(input.expected_version, Some(2));
        let product = product_fixture();
        assert!(product_save_ready(&product));
        let row = product_row(&product, "THB");
        assert_eq!(row.title, "Widget");
        assert_eq!(row.tag, "9.90 THB");
        let items = vec![product.clone()];
        assert!(product_by_id(&items, "prod-1").is_some());
        assert!(product_by_id(&items, "prod-9").is_none());
        assert_eq!(filter_products(&items, "ab-1").len(), 1);
        assert!(filter_products(&items, "missing").is_empty());
        assert!(product_replay_held(
            Some("prod-1"),
            "prod-1",
            Some(&SupplyError::Unavailable("down".to_owned()))
        ));
        assert!(!product_replay_held(
            Some("prod-1"),
            "prod-1",
            Some(&SupplyError::Conflict {
                code: None,
                message: "changed".to_owned(),
            })
        ));
        assert!(!product_replay_held(
            Some("prod-2"),
            "prod-1",
            Some(&SupplyError::Unavailable("down".to_owned()))
        ));
    }

    #[test]
    fn register_helpers_filter_and_reconcile() {
        let lot = StockRegisterLot {
            id: "lot-1".to_owned(),
            warehouse_id: "warehouse-1".to_owned(),
            product_id: "product-1".to_owned(),
            sku: "AB-1".to_owned(),
            tracking_mode: "lot".to_owned(),
            warehouse_name: "Main".to_owned(),
            lot_code: Some("L1".to_owned()),
            serial_number: None,
            manufactured_date: None,
            expiry_date: Some("2027-01-01".to_owned()),
            status: "active".to_owned(),
            quantity_milli: 12000,
            value_minor: 9900,
            version: 2,
            quality_hold_milli: 1000,
            quality_status: None,
        };
        let serial = StockRegisterLot {
            lot_code: None,
            serial_number: Some("S9".to_owned()),
            tracking_mode: "serial".to_owned(),
            id: "lot-2".to_owned(),
            ..lot.clone()
        };
        let count = StockRegisterCount {
            id: "count-1".to_owned(),
            number: "CNT-1".to_owned(),
            status: "posted".to_owned(),
            version: 3,
            count_date: "2026-12-01".to_owned(),
            reason: "Physical count".to_owned(),
            warehouse_id: "warehouse-1".to_owned(),
            warehouse_name: "Main".to_owned(),
            net_value_minor: -500,
            posted_at: Some(1734300000),
            journal_id: Some("journal-1".to_owned()),
            initial_physical_source: false,
            created_at: 1734200000,
            updated_at: 1734300000,
        };
        let register = StockRegister {
            stock: Vec::new(),
            lots: vec![lot.clone(), serial.clone()],
            counts: vec![count.clone()],
            totals: crate::port::StockRegisterTotals {
                tracked_quantity_milli: 12000,
                tracked_value_minor: 9900,
                lot_quantity_milli: 24000,
                lot_value_minor: 19800,
                consistent: false,
            },
            currency: "THB".to_owned(),
        };
        assert_eq!(register_lot_row(&lot).title, "L1");
        assert_eq!(register_lot_row(&lot).tag, "12");
        assert_eq!(register_lot_row(&serial).title, "S9");
        assert_eq!(register_count_row(&count, "THB").tag, "-5.00 THB");
        assert_eq!(register_count_row(&count, "THB").title, "CNT-1");
        assert_eq!(register_lots_for(&register, "warehouse-1", "product-1").len(), 2);
        assert!(register_lots_for(&register, "warehouse-9", "product-1").is_empty());
        assert_eq!(filter_register_lots(&register.lots, "l1").len(), 1);
        assert_eq!(filter_register_lots(&register.lots, "s9").len(), 1);
        assert!(filter_register_lots(&register.lots, "missing").is_empty());
        assert_eq!(filter_register_counts(&register.counts, "cnt-1").len(), 1);
        assert_eq!(filter_register_counts(&register.counts, "physical").len(), 1);
        assert!(filter_register_counts(&register.counts, "missing").is_empty());
        let line = register_totals_line(&register);
        assert!(line.contains("THB"), "{line}");
        assert!(line.contains("Does not reconcile"), "{line}");
        let mut reconciled = register.clone();
        reconciled.totals.consistent = true;
        assert!(register_totals_line(&reconciled).contains("Reconciled"));
        assert!(!register_totals_line(&reconciled).contains("Does not reconcile"));
    }

    #[test]
    fn stock_refs_round_trip_stock_key() {
        let key = stock_key("product-1", "warehouse-1");
        assert_eq!(
            stock_refs(&key),
            Some(("warehouse-1".to_owned(), "product-1".to_owned()))
        );
        assert_eq!(stock_refs(""), None);
        assert_eq!(stock_refs("product-1"), None);
        assert_eq!(stock_refs("\u{1f}warehouse-1"), None);
        assert_eq!(stock_refs("product-1\u{1f}"), None);
        assert_eq!(stock_refs("product-1\u{1f}warehouse-1\u{1f}extra"), None);
    }

    fn warehouse_fixture() -> Warehouse {
        Warehouse {
            id: "warehouse-1".to_owned(),
            branch_id: "branch-1".to_owned(),
            code: "WH1".to_owned(),
            name: "Main warehouse".to_owned(),
            status: "active".to_owned(),
            version: 2,
        }
    }

    #[test]
    fn warehouse_save_problems_mirror_server_rules() {
        let ok = warehouse_save_problems(
            "WH1", "Main warehouse", "branch-1", "active", None, false,
        );
        assert!(ok.is_empty(), "{ok:?}");
        let defaulted = warehouse_save_problems(
            " WH1 ", " Main warehouse ", " b ", " archived ", None, false,
        );
        assert!(defaulted.is_empty(), "{defaulted:?}");
        assert!(!warehouse_save_problems(
            "W", "Main warehouse", "branch-1", "active", None, false,
        )
        .is_empty());
        assert!(!warehouse_save_problems(
            "WH1", "M", "branch-1", "active", None, false,
        )
        .is_empty());
        assert!(!warehouse_save_problems(
            "WH1", "Main warehouse", "", "active", None, false,
        )
        .is_empty());
        assert!(!warehouse_save_problems(
            "WH1", "Main warehouse", "bra\nnch", "active", None, false,
        )
        .is_empty());
        assert!(!warehouse_save_problems(
            "WH1", "Main warehouse", "branch-1", "blocked", None, false,
        )
        .is_empty());
        assert!(!warehouse_save_problems(
            "WH1", "Main warehouse", "branch-1", "active", None, true,
        )
        .is_empty());
        assert!(!warehouse_save_problems(
            "WH1", "Main warehouse", "branch-1", "active", Some(0), true,
        )
        .is_empty());
        assert!(warehouse_save_problems(
            "WH1", "Main warehouse", "branch-1", "active", Some(2), true,
        )
        .is_empty());
    }

    #[test]
    fn warehouse_input_filter_and_row_helpers() {
        let input = warehouse_save_input(
            " WH1 ",
            " Main warehouse ",
            " branch-1 ",
            " active ",
            Some(2),
        );
        assert_eq!(input.code, "WH1");
        assert_eq!(input.name, "Main warehouse");
        assert_eq!(input.branch_id, " branch-1 ");
        assert_eq!(input.status, "active");
        assert_eq!(input.expected_version, Some(2));
        let warehouse = warehouse_fixture();
        assert!(warehouse_save_ready(&warehouse));
        let row = warehouse_row(&warehouse);
        assert_eq!(row.title, "Main warehouse");
        assert_eq!(row.tag, "active");
        assert!(row.sub.contains("WH1"), "{}", row.sub);
        assert!(row.sub.contains("branch-1"), "{}", row.sub);
        let items = vec![warehouse.clone()];
        assert!(warehouse_by_id(&items, "warehouse-1").is_some());
        assert!(warehouse_by_id(&items, "warehouse-9").is_none());
        assert_eq!(filter_warehouses(&items, "wh1").len(), 1);
        assert_eq!(filter_warehouses(&items, "branch-1").len(), 1);
        assert!(filter_warehouses(&items, "missing").is_empty());
        let page = WarehousePage {
            items: items.clone(),
        };
        assert_eq!(warehouse_rows(&page).len(), 1);
        let down = SupplyError::Unavailable("down".to_owned());
        assert!(warehouse_replay_held(
            Some("warehouse-1"),
            "warehouse-1",
            Some(&down)
        ));
        assert!(!warehouse_replay_held(
            Some("warehouse-1"),
            "warehouse-1",
            Some(&SupplyError::Conflict {
                code: None,
                message: "changed".to_owned(),
            })
        ));
        assert!(!warehouse_replay_held(
            Some("warehouse-2"),
            "warehouse-1",
            Some(&down)
        ));
        assert!(!warehouse_replay_held(None, "warehouse-1", Some(&down)));
    }

    fn receipt_source(state: &str) -> ReceiptSource {
        ReceiptSource {
            order: crate::port::ReceiptSourceOrder {
                id: "order-1".to_owned(),
                number: "PO-1".to_owned(),
                kind: "purchase".to_owned(),
                state: state.to_owned(),
                version: 3,
                warehouse_id: "warehouse-1".to_owned(),
                branch_id: "branch-1".to_owned(),
                department_id: None,
                order_date: "2026-12-01".to_owned(),
                currency: "THB".to_owned(),
                party_name: "Acme Supplies".to_owned(),
            },
            lines: vec![
                crate::port::ReceiptSourceLine {
                    id: "line-1".to_owned(),
                    product_id: "product-1".to_owned(),
                    sku: "SKU-1".to_owned(),
                    description: "Widget".to_owned(),
                    unit: "each".to_owned(),
                    tracking_mode: "none".to_owned(),
                    quantity_milli: 10_000,
                    fulfilled_milli: 4_000,
                    remaining_milli: 6_000,
                    price_minor: 1250,
                    tax_bps: 700,
                    ordinal: 0,
                    stock: None,
                    lots: Vec::new(),
                    lots_truncated: false,
                },
                crate::port::ReceiptSourceLine {
                    id: "line-2".to_owned(),
                    product_id: "product-2".to_owned(),
                    sku: "SKU-2".to_owned(),
                    description: "Gasket".to_owned(),
                    unit: "each".to_owned(),
                    tracking_mode: "lot".to_owned(),
                    quantity_milli: 5_000,
                    fulfilled_milli: 5_000,
                    remaining_milli: 0,
                    price_minor: 500,
                    tax_bps: 0,
                    ordinal: 1,
                    stock: None,
                    lots: Vec::new(),
                    lots_truncated: false,
                },
            ],
        }
    }

    #[test]
    fn receipt_helpers_cover_server_rules() {
        let source = receipt_source("confirmed");
        assert!(receipt_ready(&source));
        assert!(!receipt_ready(&receipt_source("draft")));
        assert!(!receipt_ready(&receipt_source("fulfilled")));
        let drafts = receipt_seed_drafts(&source);
        assert_eq!(drafts.len(), 2);
        assert_eq!(drafts[0].quantity, "6");
        assert!(drafts[0].allocations.is_empty());
        assert_eq!(drafts[1].quantity, "0");
        assert!(receipt_problems(&source, "2026-12-05", &drafts).is_empty());
        let input = receipt_input(&source, "2026-12-05", &drafts);
        assert_eq!(input.expected_version, 3);
        assert_eq!(input.lines.len(), 1);
        assert_eq!(input.lines[0].line_id, "line-1");
        assert_eq!(input.lines[0].quantity, "6");
        assert!(!receipt_problems(&source, "not-a-date", &drafts).is_empty());
        let mut over = drafts.clone();
        over[0].quantity = "7".to_owned();
        assert!(!receipt_problems(&source, "2026-12-05", &over).is_empty());
        let mut lot = drafts.clone();
        lot[1].quantity = "1".to_owned();
        assert!(!receipt_problems(&source, "2026-12-05", &lot).is_empty());
        let done = receipt_source("fulfilled");
        assert!(!receipt_problems(&done, "2026-12-05", &drafts).is_empty());
        let down = SupplyError::Unavailable("down".to_owned());
        assert!(receipt_replay_held(Some("order-1"), "order-1", Some(&down)));
        assert!(!receipt_replay_held(Some("order-2"), "order-1", Some(&down)));
        assert!(!receipt_replay_held(None, "order-1", Some(&down)));
    }

    #[test]
    fn receipt_serial_and_quarantine_rules() {
        let mut source = receipt_source("partially_fulfilled");
        source.lines[0].tracking_mode = "serial".to_owned();
        source.lines[0].remaining_milli = 2_000;
        source.lines[0].fulfilled_milli = 8_000;
        let mut drafts = receipt_seed_drafts(&source);
        drafts[0].quantity = "2".to_owned();
        drafts[0].allocations = vec![ReceiptAllocationDraft {
            identity: "SN-1".to_owned(),
            quantity: "2".to_owned(),
            ..ReceiptAllocationDraft::empty()
        }];
        assert!(receipt_problems(&source, "2026-12-05", &drafts)
            .iter()
            .any(|problem| problem.contains("exactly one unit")));
        drafts[0].allocations = vec![
            ReceiptAllocationDraft {
                identity: "SN-1".to_owned(),
                quantity: "1".to_owned(),
                ..ReceiptAllocationDraft::empty()
            },
            ReceiptAllocationDraft {
                identity: "SN-2".to_owned(),
                quantity: "1".to_owned(),
                disposition: "quarantine".to_owned(),
                ..ReceiptAllocationDraft::empty()
            },
        ];
        assert!(receipt_problems(&source, "2026-12-05", &drafts)
            .iter()
            .any(|problem| problem.contains("Quarantined goods")));
        drafts[0].allocations[1].quarantine_reason = "Damaged carton".to_owned();
        drafts[0].allocations[1].quarantine_due_date = "2026-12-20".to_owned();
        assert!(receipt_problems(&source, "2026-12-05", &drafts).is_empty());
        let input = receipt_input(&source, "2026-12-05", &drafts);
        assert_eq!(input.lines[0].allocations[0].serial_number.as_deref(), Some("SN-1"));
        assert!(input.lines[0].allocations[0].lot_code.is_none());
        assert_eq!(
            input.lines[0].allocations[1].quarantine_reason.as_deref(),
            Some("Damaged carton")
        );
    }

    #[test]
    fn promise_history_helpers_follow_server_rules() {
        let history = PromiseHistory {
            order_id: "ord1".to_owned(),
            history: vec![
                PromiseHistoryEntry {
                    id: "prom1".to_owned(),
                    order_id: "ord1".to_owned(),
                    order_version: 4,
                    kind: "confirmed".to_owned(),
                    confirmation_date: "2027-02-01".to_owned(),
                    supplier_reference: "SUP-REF-1".to_owned(),
                    evidence: "Supplier confirmed by email".to_owned(),
                    recorded_by: "user1".to_owned(),
                },
                PromiseHistoryEntry {
                    id: "prom2".to_owned(),
                    order_id: "ord1".to_owned(),
                    order_version: 5,
                    kind: "withdrawn".to_owned(),
                    confirmation_date: "2027-02-10".to_owned(),
                    supplier_reference: "SUP-WD-1".to_owned(),
                    evidence: "Supplier withdrew commitment".to_owned(),
                    recorded_by: "user1".to_owned(),
                },
            ],
            schedule: vec![
                PromiseScheduleLine {
                    id: "sched1".to_owned(),
                    promise_id: "prom1".to_owned(),
                    order_line_id: "line1".to_owned(),
                    ordinal: 0,
                    quantity_milli: 10_000,
                    fulfilled_snapshot_milli: 4_000,
                    promised_date: "2027-02-15".to_owned(),
                },
                PromiseScheduleLine {
                    id: "sched2".to_owned(),
                    promise_id: "prom1".to_owned(),
                    order_line_id: "line2".to_owned(),
                    ordinal: 1,
                    quantity_milli: 5_000,
                    fulfilled_snapshot_milli: 0,
                    promised_date: "2027-03-05".to_owned(),
                },
            ],
            open: vec![
                PromiseOpenLine {
                    id: "sched1".to_owned(),
                    promise_id: "prom1".to_owned(),
                    order_line_id: "line1".to_owned(),
                    ordinal: 0,
                    quantity_milli: 10_000,
                    fulfilled_snapshot_milli: 4_000,
                    promised_date: "2027-02-15".to_owned(),
                    description: "Chairs".to_owned(),
                    remaining_milli: 6_000,
                },
                PromiseOpenLine {
                    id: "sched2".to_owned(),
                    promise_id: "prom1".to_owned(),
                    order_line_id: "line2".to_owned(),
                    ordinal: 1,
                    quantity_milli: 5_000,
                    fulfilled_snapshot_milli: 0,
                    promised_date: "2027-03-05".to_owned(),
                    description: "Desks".to_owned(),
                    remaining_milli: 0,
                },
            ],
        };
        let open = promise_open_lines(&history);
        assert_eq!(open.len(), 1);
        assert_eq!(open[0].id, "sched1");
        assert!(!promise_open_late(&open[0], "2027-03-01"));
        assert!(!promise_open_late(&open[0], "2027-02-15"));
        assert!(promise_open_late(&open[0], "2027-02-14"));
        let scheduled = promise_schedule_for(&history, "prom1");
        assert_eq!(scheduled.len(), 2);
        assert!(promise_schedule_for(&history, "prom2").is_empty());
        assert!(promise_schedule_for(&history, "missing").is_empty());
        let empty = PromiseHistory {
            order_id: "ord9".to_owned(),
            history: Vec::new(),
            schedule: Vec::new(),
            open: Vec::new(),
        };
        assert!(promise_open_lines(&empty).is_empty());
    }

    fn alert() -> QualityAlertRow {
        QualityAlertRow {
            id: "alert-1".to_owned(),
            hold_id: "hold-1".to_owned(),
            phase: "overdue".to_owned(),
            source_version: 2,
            hold_version: 4,
            due_date: "2026-12-18".to_owned(),
            detected_at: 1766000000000,
            version: 2,
            acknowledged_by: None,
            acknowledged_at: None,
            reason: None,
            company_id: "co-1".to_owned(),
            branch_id: "bkk".to_owned(),
            status: "held".to_owned(),
            product_name: "Widget".to_owned(),
            warehouse_name: "Main".to_owned(),
            can_ack: true,
            recipients: 2,
        }
    }

    #[test]
    fn quality_alert_ack_helpers_cover_server_rules() {
        let ready = alert();
        assert!(quality_alert_ack_ready(&ready));
        let row = quality_alert_row(&ready);
        assert_eq!(row.id, "alert-1");
        assert_eq!(row.title, "Widget");
        assert_eq!(row.sub, "Main · held · overdue");
        assert_eq!(row.tag, "2026-12-18");
        let renamed = QualityAlertRow {
            product_name: String::new(),
            ..ready.clone()
        };
        assert_eq!(quality_alert_row(&renamed).title, "hold-1");
        assert_eq!(quality_alert_rows(&[ready.clone()]).len(), 1);
        assert_eq!(filter_quality_alerts(&[ready.clone()], "widget").len(), 1);
        assert_eq!(filter_quality_alerts(&[ready.clone()], "overdue").len(), 1);
        assert!(filter_quality_alerts(&[ready.clone()], "missing").is_empty());
        assert_eq!(filter_quality_alerts(&[ready.clone()], "  ").len(), 1);
        assert!(quality_alert_ack_problems(&ready, 2, "Taking responsibility").is_empty());
        assert_eq!(quality_alert_ack_input(2, "  Taking responsibility  ").reason, "Taking responsibility");
        assert_eq!(quality_alert_ack_input(2, "Taking responsibility").expected_version, 2);
        assert!(!quality_alert_ack_problems(&ready, 1, "Taking responsibility").is_empty());
        assert!(!quality_alert_ack_problems(&ready, 0, "Taking responsibility").is_empty());
        assert!(!quality_alert_ack_problems(&ready, 2, "No").is_empty());
        assert!(!quality_alert_ack_problems(&ready, 2, &"x".repeat(2001)).is_empty());
        let mut denied = ready.clone();
        denied.can_ack = false;
        assert!(!quality_alert_ack_ready(&denied));
        assert!(quality_alert_ack_problems(&denied, 2, "Taking responsibility")
            .iter()
            .any(|problem| problem.contains("inspector or manager")));
        let mut done = ready.clone();
        done.acknowledged_by = Some("user-9".to_owned());
        assert!(!quality_alert_ack_ready(&done));
        assert!(quality_alert_ack_problems(&done, 2, "Taking responsibility")
            .iter()
            .any(|problem| problem.contains("already been acknowledged")));
        for status in ["released", "cancelled", "disposed"] {
            let mut closed = ready.clone();
            closed.status = status.to_owned();
            assert!(!quality_alert_ack_ready(&closed));
            assert!(quality_alert_ack_problems(&closed, 2, "Taking responsibility")
                .iter()
                .any(|problem| problem.contains("closed quality hold")));
        }
        let mut pending = ready;
        pending.status = "awaiting_release".to_owned();
        assert!(quality_alert_ack_ready(&pending));
    }

    fn bill_policy(can_manage: bool) -> BillPolicyView {
        BillPolicyView {
            matching_mode: "optional".to_owned(),
            version: 2,
            updated_by_name: Some("Nida".to_owned()),
            updated_at: Some(1766000000000),
            can_manage,
            events: vec![BillPolicyEvent {
                id: "evt-1".to_owned(),
                company_id: "co1".to_owned(),
                version: 2,
                previous_mode: "required".to_owned(),
                matching_mode: "optional".to_owned(),
                actor_id: "user-1".to_owned(),
                reason: "Quarter-end close needs direct AP.".to_owned(),
                created_at: 1766000000000,
                actor_name: Some("Nida".to_owned()),
            }],
            company_id: "co1".to_owned(),
            purchase: None,
        }
    }

    #[test]
    fn bill_policy_helpers_cover_server_rules() {
        let view = bill_policy(true);
        assert!(bill_policy_problems(&view, "required", "Require matching from January.").is_empty());
        let unchanged = bill_policy_problems(&view, "optional", "Require matching from January.");
        assert!(unchanged.iter().any(|problem| problem.contains("already optional")));
        assert!(!bill_policy_problems(&view, "sometimes", "Require matching from January.").is_empty());
        assert!(!bill_policy_problems(&view, "required", "No").is_empty());
        assert!(!bill_policy_problems(&view, "required", &"x".repeat(2001)).is_empty());
        let denied = bill_policy(false);
        assert!(bill_policy_problems(&denied, "required", "Require matching from January.")
            .iter()
            .any(|problem| problem.contains("company Finance approver")));
        let built = bill_policy_input(&view, " required ", "  Require matching from January.  ")
            .expect("input");
        assert_eq!(built.matching_mode, "required");
        assert_eq!(built.expected_version, 2);
        assert_eq!(built.reason, "Require matching from January.");
        assert!(bill_policy_input(&view, "sometimes", "Require matching from January.").is_none());
        let rows = bill_policy_rows(&view.events);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "evt-1");
        assert!(rows[0].title.contains("Version 2"));
        assert!(rows[0].sub.contains("Nida"));
        assert_eq!(rows[0].tag, "required");
        let unknown = SupplyError::Unavailable("down".to_owned());
        assert!(bill_policy_replay_held(true, Some(&unknown)));
        assert!(bill_policy_replay_held(true, Some(&SupplyError::Forbidden)));
        assert!(!bill_policy_replay_held(
            true,
            Some(&SupplyError::Conflict {
                code: None,
                message: "stale".to_owned(),
            })
        ));
        assert!(!bill_policy_replay_held(false, Some(&unknown)));
        assert!(!bill_policy_replay_held(true, None));
    }

    fn register_lot(id: &str, warehouse_id: &str, product_id: &str) -> StockRegisterLot {
        StockRegisterLot {
            id: id.to_owned(),
            warehouse_id: warehouse_id.to_owned(),
            product_id: product_id.to_owned(),
            sku: "SKU-1".to_owned(),
            tracking_mode: "lot".to_owned(),
            warehouse_name: "Main".to_owned(),
            lot_code: Some("LOT-1".to_owned()),
            serial_number: None,
            manufactured_date: Some("2027-01-01".to_owned()),
            expiry_date: Some("2028-01-01".to_owned()),
            status: "available".to_owned(),
            quantity_milli: 10_000,
            value_minor: 60_000,
            version: 2,
            quality_hold_milli: 0,
            quality_status: None,
        }
    }

    fn register_count(id: &str, warehouse_id: &str) -> StockRegisterCount {
        StockRegisterCount {
            id: id.to_owned(),
            number: "SC-1".to_owned(),
            status: "posted".to_owned(),
            version: 1,
            count_date: "2027-01-15".to_owned(),
            reason: "Cycle count".to_owned(),
            warehouse_id: warehouse_id.to_owned(),
            warehouse_name: "Main".to_owned(),
            net_value_minor: -500,
            posted_at: Some(1),
            journal_id: None,
            initial_physical_source: false,
            created_at: 1,
            updated_at: 1,
        }
    }

    #[test]
    fn register_lot_helpers_find_lot_and_warehouse_counts() {
        let register = StockRegister {
            stock: Vec::new(),
            lots: vec![
                register_lot("lot-1", "wh1", "prod1"),
                register_lot("lot-2", "wh1", "prod1"),
                register_lot("lot-3", "wh2", "prod1"),
            ],
            counts: vec![
                register_count("cnt-1", "wh1"),
                register_count("cnt-2", "wh2"),
            ],
            totals: StockRegisterTotals {
                tracked_quantity_milli: 30_000,
                tracked_value_minor: 180_000,
                lot_quantity_milli: 30_000,
                lot_value_minor: 180_000,
                consistent: true,
            },
            currency: "THB".to_owned(),
        };
        let found = register_lot_by_id(&register, "lot-2").expect("lot");
        assert_eq!(found.sku, "SKU-1");
        assert_eq!(found.warehouse_id, "wh1");
        assert!(register_lot_by_id(&register, "lot-gone").is_none());
        assert!(register_lot_by_id(&register, "").is_none());
        let counts = register_counts_for(&register, "wh1");
        assert_eq!(counts.len(), 1);
        assert_eq!(counts[0].id, "cnt-1");
        assert!(register_counts_for(&register, "wh-gone").is_empty());
        let siblings = register_lots_for(&register, "wh1", "prod1")
            .into_iter()
            .filter(|other| other.id != found.id)
            .collect::<Vec<StockRegisterLot>>();
        assert_eq!(siblings.len(), 1);
        assert_eq!(siblings[0].id, "lot-1");
    }

    struct ScopePort;

    impl SupplyPort for ScopePort {
        fn list_rfqs<'a>(&'a self) -> Fut<'a, RfqPage> {
            Box::pin(async { Err(SupplyError::Unavailable("unused".into())) })
        }

        fn get_rfq<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Rfq>> {
            Box::pin(async { Ok(None) })
        }

        fn list_bills<'a>(&'a self) -> Fut<'a, BillPage> {
            Box::pin(async { Err(SupplyError::Unavailable("unused".into())) })
        }

        fn get_bill<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Bill>> {
            Box::pin(async { Ok(None) })
        }
    }

    struct CountDetailPort(Arc<AtomicUsize>);

    impl SupplyPort for CountDetailPort {
        fn list_rfqs<'a>(&'a self) -> Fut<'a, RfqPage> {
            Box::pin(async { Err(SupplyError::Unavailable("unused".into())) })
        }

        fn get_rfq<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Rfq>> {
            Box::pin(async { Ok(None) })
        }

        fn list_bills<'a>(&'a self) -> Fut<'a, BillPage> {
            Box::pin(async { Err(SupplyError::Unavailable("unused".into())) })
        }

        fn get_bill<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Bill>> {
            Box::pin(async { Ok(None) })
        }

        fn get_stock_count_detail<'a>(
            &'a self,
            _id: &'a str,
        ) -> Fut<'a, Option<StockCountDetail>> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { Ok(None) })
        }
    }

    #[derive(Clone, PartialEq, Props)]
    struct CountSectionProps {
        port: Port,
        holding_slug: String,
        id: String,
        section: String,
    }

    fn count_section_root(props: CountSectionProps) -> Element {
        StockCountRecordSection(props.port.0, props.holding_slug, props.id, props.section)
    }

    fn render_count_texts(props: CountSectionProps) -> Vec<String> {
        use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
        fn collect(out: &mut Vec<String>, mutations: &Mutations) {
            for edit in &mutations.edits {
                match edit {
                    Mutation::CreateText { value } | Mutation::SetText { value } => {
                        out.push(value.clone());
                    }
                    Mutation::SetAttribute {
                        value: AttributeValue::Text(value),
                        ..
                    } => out.push(value.clone()),
                    _ => {}
                }
            }
        }
        let mut dom = VirtualDom::new_with_props(count_section_root, props);
        let mut out = Vec::new();
        collect(&mut out, &dom.rebuild_to_vec());
        for _ in 0..48 {
            dom.process_events();
            let mutations = dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            collect(&mut out, &mutations);
            if done {
                break;
            }
        }
        out
    }

    #[test]
    fn landed_rows_carry_detail_ids_for_row_navigation() {
        let mut second = landed("approved");
        second.id = "cost-2".to_owned();
        let rows = landed_rows(&[landed("submitted"), second]);
        assert_eq!(
            rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            vec!["cost-1", "cost-2"]
        );
        assert_eq!(rows[0].title, "LC-1");
        assert!(landed_rows(&[]).is_empty());
    }

    #[test]
    fn scope_key_changes_with_port_slug_and_record() {
        let first: Arc<dyn SupplyPort> = Arc::new(ScopePort);
        let alias = Arc::clone(&first);
        let base = scope_key("acme", &first, "bill-1");
        assert_eq!(base, scope_key("acme", &alias, "bill-1"));
        assert_ne!(base, scope_key("northstar", &first, "bill-1"));
        assert_ne!(base, scope_key("acme", &first, "bill-2"));
        drop(first);
        drop(alias);
        let second: Arc<dyn SupplyPort> = Arc::new(ScopePort);
        assert_ne!(base, scope_key("acme", &second, "bill-1"));
        assert_eq!(
            scope_key("acme", &second, "bill-1"),
            scope_key("acme", &second, "bill-1")
        );
    }

    #[test]
    fn scoped_view_rejects_stale_data_and_errors() {
        let stale_ok: (String, Result<Option<String>, SupplyError>) =
            ("bill-1".to_owned(), Ok(Some("old".to_owned())));
        assert!(matches!(
            scoped_view(Some(&stale_ok), "bill-2"),
            View::Wait
        ));
        let stale_fail: (String, Result<Option<String>, SupplyError>) =
            ("bill-1".to_owned(), Err(SupplyError::NotFound));
        assert!(matches!(
            scoped_view(Some(&stale_fail), "bill-2"),
            View::Wait
        ));
        assert!(matches!(
            scoped_view(Some(&stale_ok), "bill-1"),
            View::Ready(Some(value)) if value.as_str() == "old"
        ));
        assert!(matches!(
            scoped_view(Some(&stale_fail), "bill-1"),
            View::Fail(error) if matches!(error, &SupplyError::NotFound)
        ));
        let pending: Option<(String, Result<Option<String>, SupplyError>)> = None;
        assert!(matches!(scoped_view(pending.as_ref(), "bill-1"), View::Wait));
    }

    #[test]
    fn count_supplement_scope_rejects_stale_and_denied_detail() {
        let detail = StockCountDetail {
            count: StockCount {
                id: "count-1".to_owned(),
                number: "SC-1".to_owned(),
                status: "draft".to_owned(),
                version: 1,
                warehouse_name: "Main".to_owned(),
                count_date: "2026-12-20".to_owned(),
                reason: "Quarterly count".to_owned(),
                net_value_minor: 0,
            },
            currency: "THB".to_owned(),
            quality_hold_id: None,
            lines: Vec::new(),
        };
        let stale_ok: (String, Result<Option<StockCountDetail>, SupplyError>) =
            ("count-1".to_owned(), Ok(Some(detail.clone())));
        assert!(matches!(
            scoped_view(Some(&stale_ok), "count-2"),
            View::Wait
        ));
        let stale_denied: (String, Result<Option<StockCountDetail>, SupplyError>) =
            ("count-1".to_owned(), Err(SupplyError::Forbidden));
        assert!(matches!(
            scoped_view(Some(&stale_denied), "count-2"),
            View::Wait
        ));
        assert!(matches!(
            scoped_view(Some(&stale_denied), "count-1"),
            View::Fail(error) if matches!(error, &SupplyError::Forbidden)
        ));
        let current: (String, Result<Option<StockCountDetail>, SupplyError>) =
            ("count-1".to_owned(), Ok(Some(detail.clone())));
        assert!(matches!(
            scoped_view(Some(&current), "count-1"),
            View::Ready(Some(value)) if value.count.id == "count-1"
        ));
        let unknown: (String, Result<Option<StockCountDetail>, SupplyError>) =
            ("count-9".to_owned(), Ok(None));
        assert!(matches!(
            scoped_view(Some(&unknown), "count-9"),
            View::Ready(None)
        ));
        assert!(count_ready(&detail));
        let held = StockCountDetail {
            quality_hold_id: Some("hold-1".to_owned()),
            ..detail
        };
        assert!(!count_ready(&held));
    }

    #[test]
    fn count_record_section_selection_and_scope() {
        assert_eq!(count_section(""), Some("overview"));
        assert_eq!(count_section("overview"), Some("overview"));
        assert_eq!(count_section("history"), None);
        assert_eq!(count_section("Overview"), None);
        assert_eq!(count_section(" overview"), None);
        assert_eq!(count_section("bogus"), None);
        assert!(count_section_ok("overview"));
        assert!(!count_section_ok(""));
        assert!(!count_section_ok("history"));
        assert!(!count_section_ok("Overview"));
        let denied: (String, Result<Option<StockCountDetail>, SupplyError>) =
            ("count-1\u{1f}overview".to_owned(), Err(SupplyError::Forbidden));
        assert!(matches!(
            scoped_view(Some(&denied), "count-1\u{1f}history"),
            View::Wait
        ));
        assert!(matches!(
            scoped_view(Some(&denied), "count-2\u{1f}overview"),
            View::Wait
        ));
        assert!(matches!(
            scoped_view(Some(&denied), "count-1\u{1f}overview"),
            View::Fail(error) if matches!(error, &SupplyError::Forbidden)
        ));
        assert!(error_line(&SupplyError::Forbidden).contains("permission"));
    }

    #[test]
    fn count_record_history_skips_detail_fetch() {
        let history_calls = Arc::new(AtomicUsize::new(0));
        let history_port: Arc<dyn SupplyPort> =
            Arc::new(CountDetailPort(history_calls.clone()));
        let history_texts = render_count_texts(CountSectionProps {
            port: Port(history_port),
            holding_slug: "acme".to_owned(),
            id: "count-1".to_owned(),
            section: "history".to_owned(),
        });
        assert_eq!(history_calls.load(Ordering::SeqCst), 0);
        assert!(
            history_texts
                .iter()
                .any(|text| text == "Stock count section not found"),
            "{history_texts:?}"
        );
        let overview_calls = Arc::new(AtomicUsize::new(0));
        let overview_port: Arc<dyn SupplyPort> =
            Arc::new(CountDetailPort(overview_calls.clone()));
        let overview_texts = render_count_texts(CountSectionProps {
            port: Port(overview_port),
            holding_slug: "acme".to_owned(),
            id: "count-1".to_owned(),
            section: "overview".to_owned(),
        });
        assert!(
            overview_calls.load(Ordering::SeqCst) >= 1,
            "{overview_texts:?}"
        );
        assert!(
            overview_texts
                .iter()
                .any(|text| text == "Stock count not found"),
            "{overview_texts:?}"
        );
    }

    #[test]
    fn inventory_quality_pages_carry_old_category_segments() {
        let pages = inventory_quality_pages();
        assert_eq!(
            pages.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            vec![
                "stock", "counts", "transfers", "transit", "products", "warehouses", "quality"
            ]
        );
        assert_eq!(pages[0].title, "Stock & movements");
        assert_eq!(pages[0].sub, "inventory-quality/stock");
        assert_eq!(pages[6].title, "Quality");
        assert_eq!(pages[6].sub, "inventory-quality/quality");
        assert!(pages.iter().all(|row| row.tag.is_empty()));
    }

    struct InventoryQualityGatePort(SupplyError);

    impl SupplyPort for InventoryQualityGatePort {
        fn list_rfqs<'a>(&'a self) -> crate::port::Fut<'a, RfqPage> {
            Box::pin(async { Err(SupplyError::Unavailable("unused".into())) })
        }

        fn get_rfq<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Rfq>> {
            Box::pin(async { Ok(None) })
        }

        fn list_bills<'a>(&'a self) -> crate::port::Fut<'a, BillPage> {
            Box::pin(async { Err(SupplyError::Unavailable("unused".into())) })
        }

        fn get_bill<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<Bill>> {
            Box::pin(async { Ok(None) })
        }

        fn list_availability<'a>(&'a self) -> crate::port::Fut<'a, crate::port::AvailabilityPage> {
            Box::pin(async move { Err(self.0.clone()) })
        }
    }

    #[derive(Clone, PartialEq, Props)]
    struct InventoryQualityProps {
        port: Port,
        holding_slug: String,
    }

    fn inventory_quality_root(props: InventoryQualityProps) -> Element {
        InventoryQualityHome(props.port.0, props.holding_slug)
    }

    fn render_inventory_quality_texts(props: InventoryQualityProps) -> Vec<String> {
        use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
        fn collect(out: &mut Vec<String>, mutations: &Mutations) {
            for edit in &mutations.edits {
                match edit {
                    Mutation::CreateText { value } | Mutation::SetText { value } => {
                        out.push(value.clone());
                    }
                    Mutation::SetAttribute {
                        value: AttributeValue::Text(value),
                        ..
                    } => out.push(value.clone()),
                    _ => {}
                }
            }
        }
        let mut dom = VirtualDom::new_with_props(inventory_quality_root, props);
        let mut out = Vec::new();
        collect(&mut out, &dom.rebuild_to_vec());
        for _ in 0..48 {
            dom.process_events();
            let mutations = dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            collect(&mut out, &mutations);
            if done {
                break;
            }
        }
        out
    }

    #[test]
    fn inventory_quality_home_denies_without_permission() {
        let forbidden_port: Arc<dyn SupplyPort> =
            Arc::new(InventoryQualityGatePort(SupplyError::Forbidden));
        let forbidden_texts = render_inventory_quality_texts(InventoryQualityProps {
            port: Port(forbidden_port),
            holding_slug: "acme".to_owned(),
        });
        assert!(
            forbidden_texts.iter().any(|text| text == "No permission"),
            "{forbidden_texts:?}"
        );
        assert!(
            forbidden_texts
                .iter()
                .any(|text| text.contains("permission")),
            "{forbidden_texts:?}"
        );
        assert!(
            !forbidden_texts.iter().any(|text| text == "Stock on hand"),
            "{forbidden_texts:?}"
        );
        let denied_port: Arc<dyn SupplyPort> =
            Arc::new(InventoryQualityGatePort(SupplyError::Unauthorized));
        let denied_texts = render_inventory_quality_texts(InventoryQualityProps {
            port: Port(denied_port),
            holding_slug: "acme".to_owned(),
        });
        assert!(
            denied_texts.iter().any(|text| text == "Sign-in required"),
            "{denied_texts:?}"
        );
        assert!(
            denied_texts.iter().any(|text| text == SIGN_IN_TEXT),
            "{denied_texts:?}"
        );
        assert!(
            !denied_texts.iter().any(|text| text == "Stock on hand"),
            "{denied_texts:?}"
        );
    }
}
