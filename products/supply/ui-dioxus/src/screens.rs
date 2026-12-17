use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    Availability, Bill, BillAccount, BillDecisionInput, BillDetail, BillPage, Movement, Rfq,
    RfqCreateInput, RfqCreateLine, RfqPage, SupplyError, SupplyPort,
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
        SupplyError::NotFound => "That record was not found.".to_owned(),
        SupplyError::Unavailable(message) => message.clone(),
        SupplyError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &SupplyError) -> bool {
    matches!(
        error,
        SupplyError::Unauthorized | SupplyError::Unavailable(_)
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

pub fn find_rfq<'a>(page: &'a RfqPage, id: &str) -> Option<&'a Rfq> {
    page.items.iter().find(|rfq| rfq.id == id)
}

pub fn find_bill<'a>(page: &'a BillPage, id: &str) -> Option<&'a Bill> {
    page.items.iter().find(|bill| bill.id == id)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Show(String),
    Missing(String),
}

pub fn pick_rfq(page: &RfqPage, id: &str) -> Pick {
    match find_rfq(page, id) {
        Some(rfq) => Pick::Show(rfq.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn pick_bill(page: &BillPage, id: &str) -> Pick {
    match find_bill(page, id) {
        Some(bill) => Pick::Show(bill.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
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
        tag: qty_text(
            available_milli(
                item.quantity_milli,
                item.reserved_milli,
                item.quarantined_milli,
            ),
            &item.unit,
        ),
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

pub fn movements_for(items: &[Movement], product_id: &str, warehouse_id: &str) -> Vec<Movement> {
    items
        .iter()
        .filter(|item| item.product_id == product_id && item.warehouse_id == warehouse_id)
        .cloned()
        .collect()
}

pub fn find_stock<'a>(items: &'a [Availability], key: &str) -> Option<&'a Availability> {
    items
        .iter()
        .find(|item| stock_key(&item.product_id, &item.warehouse_id) == key)
}

pub fn find_movement<'a>(items: &'a [Movement], id: &str) -> Option<&'a Movement> {
    items.iter().find(|item| item.id == id)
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

pub fn create_problems(
    title: &str,
    warehouse_id: &str,
    needed_date: &str,
    demand_evidence: &str,
    lines: &[(String, String)],
) -> Vec<String> {
    let mut problems = Vec::new();
    if !(3..=2000).contains(&title.trim().len()) {
        problems.push("Title needs at least 3 characters.".to_owned());
    }
    if warehouse_id.trim().is_empty() {
        problems.push("Choose a warehouse.".to_owned());
    }
    if needed_date.trim().is_empty() {
        problems.push("Choose a needed date.".to_owned());
    }
    if !(3..=2000).contains(&demand_evidence.trim().len()) {
        problems.push("Demand evidence needs at least 3 characters.".to_owned());
    }
    if lines.is_empty() || lines.len() > 20 {
        problems.push("Add between 1 and 20 product lines.".to_owned());
    }
    for (product_id, quantity) in lines {
        if product_id.trim().is_empty() {
            problems.push("Each line needs a product.".to_owned());
        } else if !quantity_ok(quantity) {
            problems.push("Quantity must be a number with up to 3 decimal places.".to_owned());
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
    if !(3..=2000).contains(&reason.trim().len()) {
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

fn mint_key(attempt: u64) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("supply-rfq-{nonce}-{attempt}"))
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
    if *error == SupplyError::Unauthorized {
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

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "sup-empty",
            p { class: "sup-empty-title", "{title}" }
            p { class: "sup-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

fn stock_detail(item: &Availability, currency: &str) -> Element {
    let unit = item.unit.as_str();
    rsx! {
        dl { class: "sup-fields",
            div { class: "sup-field", dt { "SKU" } dd { "{item.sku}" } }
            div { class: "sup-field", dt { "Product" } dd { "{item.name}" } }
            div { class: "sup-field", dt { "Warehouse" } dd { "{item.warehouse_name}" } }
            div { class: "sup-field", dt { "Unit" } dd { "{item.unit}" } }
            div { class: "sup-field", dt { "Tracking" } dd { "{item.tracking_mode}" } }
            div { class: "sup-field", dt { "On hand" } dd { "{qty_text(item.quantity_milli, unit)}" } }
            div { class: "sup-field", dt { "Reserved" } dd { "{qty_text(item.reserved_milli, unit)}" } }
            div { class: "sup-field", dt { "Quarantined" } dd { "{qty_text(item.quarantined_milli, unit)}" } }
            div { class: "sup-field", dt { "In transit" } dd { "{qty_text(item.in_transit_milli, unit)}" } }
            div { class: "sup-field", dt { "Available" } dd { "{qty_text(available_milli(item.quantity_milli, item.reserved_milli, item.quarantined_milli), unit)}" } }
            div { class: "sup-field", dt { "Value" } dd { "{money(item.value_minor, currency)}" } }
            div { class: "sup-field", dt { "Version" } dd { "{item.version}" } }
        }
    }
}

fn movement_detail(item: &Movement, currency: &str) -> Element {
    rsx! {
        dl { class: "sup-fields",
            div { class: "sup-field", dt { "SKU" } dd { "{item.sku}" } }
            div { class: "sup-field", dt { "Warehouse" } dd { "{item.warehouse_name}" } }
            div { class: "sup-field", dt { "Quantity" } dd { "{qty_text(item.quantity_milli, \"\")}" } }
            div { class: "sup-field", dt { "Value" } dd { "{money(item.value_minor, currency)}" } }
            div { class: "sup-field", dt { "Movement date" } dd { "{item.movement_date}" } }
            div { class: "sup-field", dt { "Source" } dd { "{item.source_type}" } }
            div { class: "sup-field", dt { "Source number" } dd { "{item.order_number}" } }
            div { class: "sup-field", dt { "Fulfilment date" } dd { "{item.fulfillment_date}" } }
        }
    }
}

fn movement_rows_view(
    items: Vec<Movement>,
    want: &Option<String>,
    mut picked: Signal<Option<String>>,
) -> Element {
    rsx! {
        div { class: "sup-rows",
            for item in items {
                {
                    let row = movement_row(&item);
                    rsx! {
                        button {
                            key: "{item.id}",
                            class: if want.as_ref() == Some(&row.id) { "sup-row sup-row-active" } else { "sup-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(item.id.clone())),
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

#[allow(non_snake_case)]
pub fn StockMovementJourney(port: Arc<dyn SupplyPort>) -> Element {
    let first = port.clone();
    let avail = use_resource(move || {
        let p = first.clone();
        async move { p.list_availability().await }
    });
    let mut picked_stock = use_signal(|| None::<String>);
    let picked_move = use_signal(|| None::<String>);
    let mut query = use_signal(String::new);
    let mut stack = use_signal(|| vec![None::<String>]);
    let second = port.clone();
    let moves = use_resource(move || {
        let p = second.clone();
        async move {
            let cur = stack.read().last().cloned().unwrap_or_default();
            match cur.as_deref() {
                Some(c) => p.list_movements(Some(c)).await,
                None => p.list_movements(None).await,
            }
        }
    });
    let got_avail = avail.read();
    let (stock_items, avail_error, avail_waiting, currency) = match view((*got_avail).as_ref()) {
        View::Ready(page) => (page.items.clone(), None, false, page.currency.clone()),
        View::Fail(error) => (Vec::new(), Some(error.clone()), false, String::new()),
        View::Wait => (Vec::new(), None, true, String::new()),
    };
    let got_moves = moves.read();
    let (move_items, move_error, move_waiting) = match view((*got_moves).as_ref()) {
        View::Ready(page) => (page.items.clone(), None, false),
        View::Fail(error) => (Vec::new(), Some(error.clone()), false),
        View::Wait => (Vec::new(), None, true),
    };
    let next_cursor = match view((*got_moves).as_ref()) {
        View::Ready(page) => page.next_cursor.clone(),
        _ => None,
    };
    let can_back = stack.read().len() > 1;
    let search_text = query.read().clone();
    let visible = filter_stocks(&stock_items, &search_text);
    let stock_rows: Vec<Row> = visible.iter().map(stock_row).collect();
    let want_stock = picked_stock.read().clone();
    let picked_item = want_stock
        .as_deref()
        .and_then(|key| find_stock(&stock_items, key))
        .cloned();
    let want_move = picked_move.read().clone();
    let picked_movement = want_move
        .as_deref()
        .and_then(|id| find_movement(&move_items, id))
        .cloned();
    let related = picked_item
        .as_ref()
        .map(|item| movements_for(&move_items, &item.product_id, &item.warehouse_id))
        .unwrap_or_default();
    let retry_avail = Callback::new(move |_: ()| {
        let mut r = avail;
        r.restart();
    });
    let retry_moves = Callback::new(move |_: ()| {
        let mut r = moves;
        r.restart();
    });
    let next_for_more = next_cursor.clone();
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
        if let Some(item) = &picked_item {
            section { class: "sup-card", aria_label: "Stock detail",
                h2 { class: "sup-h2", "Stock detail" }
                {stock_detail(item, &currency)}
                h3 { class: "sup-h3", "Movements for this stock" }
                if move_waiting {
                    p { class: "sup-muted", "Loading movements…" }
                }
                if let Some(error) = &move_error {
                    p { class: "sup-error", role: "alert", "{error_line(error)}" }
                }
                if !move_waiting && move_error.is_none() && related.is_empty() {
                    p { class: "sup-muted", "No movements on the current page for this stock. Load the next page below to look further back." }
                }
                if !related.is_empty() {
                    {movement_rows_view(related.clone(), &want_move, picked_move)}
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
                {movement_rows_view(move_items.clone(), &want_move, picked_move)}
            }
            if let Some(item) = &picked_movement {
                h3 { class: "sup-h3", "Movement detail" }
                {movement_detail(item, &currency)}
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
    }
}

#[allow(non_snake_case)]
pub fn SupplyHome(port: Arc<dyn SupplyPort>, holding_slug: String) -> Element {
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
            {StockMovementJourney(port.clone())}
        }
    }
}

#[allow(non_snake_case)]
pub fn RfqCreateJourney(port: Arc<dyn SupplyPort>, on_created: Callback<String>) -> Element {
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
    let created = match view((*got_made).as_ref()) {
        View::Ready(Some(receipt)) => Some(receipt.clone()),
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
            if announced.read().as_deref() != Some(receipt.id.as_str()) {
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
            match want {
                Some(id) => p.get_rfq(&id).await,
                None => Ok(None),
            }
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
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(rfq)) => rfq_detail(rfq),
                        View::Ready(None) => not_found("Request not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn RfqRecord(port: Arc<dyn SupplyPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_rfq(&want).await }
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Request for quotation", &holding_slug)}
            section { class: "sup-card", aria_label: "Quotation request record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(rfq)) => rfq_detail(rfq),
                    View::Ready(None) => not_found("Request not found"),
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
pub fn BillList(port: Arc<dyn SupplyPort>, holding_slug: String) -> Element {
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
            match want {
                Some(id) => p.get_bill_detail(&id).await,
                None => Ok(None),
            }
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
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Supplier bills", &holding_slug)}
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
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! {
                            {bill_detail(&detail.bill)}
                            {BillDecisionJourney(port.clone(), detail.clone(), on_decided)}
                        },
                        View::Ready(None) => not_found("Bill not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn BillRecord(port: Arc<dyn SupplyPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_bill_detail(&want).await }
    });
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
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! {
                        {bill_detail(&detail.bill)}
                        {BillDecisionJourney(port.clone(), detail.clone(), on_decided)}
                    },
                    View::Ready(None) => not_found("Bill not found"),
                }
            }
        }
    }
}
