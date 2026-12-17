use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{Action, Detail, Doc, DocPage, Line, Receipt, SalesError, SalesPort};

const CSS: &str = include_str!("sales.css");
const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub sub: String,
    pub amount: String,
}

pub enum View<'a, T> {
    Wait,
    Fail(&'a SalesError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, SalesError>>) -> View<'a, T> {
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

pub fn error_line(error: &SalesError) -> String {
    match error {
        SalesError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        SalesError::NotFound => "That record was not found.".to_owned(),
        SalesError::Conflict(message) => {
            if message.trim().is_empty() {
                "This record changed. Refresh and review again.".to_owned()
            } else {
                message.clone()
            }
        }
        SalesError::Unavailable(message) => message.clone(),
        SalesError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &SalesError) -> bool {
    matches!(
        error,
        SalesError::Unauthorized | SalesError::Conflict(_) | SalesError::Unavailable(_)
    )
}

pub fn doc_row(doc: &Doc) -> Row {
    Row {
        id: doc.id.clone(),
        title: doc.number.clone(),
        sub: join_bits(&[&doc.counterparty, &doc.state]),
        amount: money(doc.total_minor, &doc.currency),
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

pub fn doc_rows(page: &DocPage) -> Vec<Row> {
    page.items.iter().map(doc_row).collect()
}

pub fn find_doc<'a>(page: &'a DocPage, id: &str) -> Option<&'a Doc> {
    page.items.iter().find(|doc| doc.id == id)
}

pub fn merge_page(seen: &[Doc], page: &DocPage) -> Vec<Doc> {
    let mut out: Vec<Doc> = Vec::new();
    for doc in &page.items {
        if seen.iter().any(|held| held.id == doc.id)
            || out.iter().any(|held| held.id == doc.id)
        {
            continue;
        }
        out.push(doc.clone());
    }
    out
}

pub fn next_tail(fetched_for: &str, page: &DocPage) -> Option<String> {
    match &page.next_cursor {
        Some(cursor) if !cursor.is_empty() && cursor != fetched_for => Some(cursor.clone()),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Show(String),
    Missing(String),
}

pub fn pick_doc(page: &DocPage, id: &str) -> Pick {
    match find_doc(page, id) {
        Some(doc) => Pick::Show(doc.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn next_actions(kind: &str, state: &str) -> Vec<Action> {
    match state {
        "draft" => vec![Action::Submit, Action::Cancel],
        "submitted" => vec![Action::Return, Action::Approve],
        "confirmed" if kind == "quote" => vec![Action::Cancel, Action::Convert],
        "confirmed" => vec![Action::Cancel],
        _ => Vec::new(),
    }
}

pub fn action_text(kind: &str, action: Action) -> &'static str {
    match action {
        Action::Submit => "Submit for review",
        Action::Approve => "Approve",
        Action::Return => "Return to draft",
        Action::Cancel => {
            if kind == "quote" {
                "Cancel quotation"
            } else {
                "Cancel sales order"
            }
        }
        Action::Convert => "Convert to sales order",
    }
}

pub fn qty_text(milli: i64) -> String {
    let sign = if milli < 0 { "-" } else { "" };
    let abs = milli.unsigned_abs();
    let whole = abs / 1000;
    let frac = abs % 1000;
    if frac == 0 {
        format!("{sign}{whole}")
    } else {
        let text = format!("{frac:03}").trim_end_matches('0').to_owned();
        format!("{sign}{whole}.{text}")
    }
}

pub fn line_row(line: &Line, currency: &str) -> Row {
    let title = if line.description.trim().is_empty() {
        line.sku.clone()
    } else {
        line.description.clone()
    };
    let qty = format!("{} {}", qty_text(line.quantity_milli), line.unit);
    let price = money(line.price_minor, currency);
    let mut sub = join_bits(&[&line.sku, &qty, &price]);
    if line.fulfilled_milli > 0 {
        sub = format!("{sub} · fulfilled {}", qty_text(line.fulfilled_milli));
    }
    Row {
        id: line.id.clone(),
        title,
        sub,
        amount: money(line.subtotal_minor, currency),
    }
}

pub fn counterparty_of(detail: &Detail, fallback: &str) -> String {
    if !detail.doc.counterparty.trim().is_empty() {
        detail.doc.counterparty.clone()
    } else if !fallback.trim().is_empty() {
        fallback.to_owned()
    } else {
        detail.party_id.clone()
    }
}

pub fn transition_key(id: &str, action: Action, version: i64, nonce: u64) -> String {
    let clean: String = id
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || b":_.-".contains(&byte) {
                byte as char
            } else {
                '-'
            }
        })
        .collect();
    let tail = format!("{}-v{}-n{}", action.as_str(), version, nonce);
    let room = 180usize.saturating_sub(6 + tail.len() + 1);
    let head: String = clean.chars().take(room.max(1)).collect();
    let key = format!("sales-{head}-{tail}");
    if key.len() < 8 {
        format!("sales-{key}")
    } else {
        key
    }
}

fn receipt_text(receipt: &Receipt) -> String {
    let mut text = format!("Done — now {} (version {}).", receipt.state, receipt.version);
    if let Some(sales_id) = &receipt.sales_id {
        text.push_str(&format!(" New sales order {sales_id}."));
    }
    text
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Attempt {
    id: String,
    action: Action,
    version: i64,
    reason: Option<String>,
    key: String,
}

fn tile<T>(value: View<T>, of: impl Fn(&T) -> (usize, bool)) -> (String, String) {
    match value {
        View::Wait => ("…".to_owned(), "Loading".to_owned()),
        View::Fail(error) => ("!".to_owned(), error_line(error)),
        View::Ready(page) => {
            let (count, more) = of(page);
            let caption = if more {
                "More available"
            } else {
                "All shown"
            };
            (count.to_string(), caption.to_owned())
        }
    }
}

fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "sal-head",
            p { class: "sal-eyebrow", "Sales · {slug}" }
            h1 { class: "sal-title", "{title}" }
        }
    }
}

fn fail_block(error: &SalesError, retry: Callback<()>) -> Element {
    if *error == SalesError::Unauthorized {
        rsx! {
            div { class: "sal-signin", role: "alert",
                p { class: "sal-signin-title", "Sign-in required" }
                p { class: "sal-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "sal-btn sal-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "sal-load-error",
                p { class: "sal-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "sal-btn sal-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn detail_elements(
    detail: &Detail,
    kind: &str,
    fallback: &str,
    reason: Signal<String>,
    attempt: Signal<Option<Attempt>>,
    nonce: Signal<u64>,
    notice: Signal<Option<String>>,
    failed: Signal<Option<SalesError>>,
    busy: bool,
    retry: Callback<()>,
) -> Element {
    let doc = &detail.doc;
    let actions = next_actions(kind, &doc.state);
    let needs_reason =
        detail.discount_approval_required && actions.contains(&Action::Approve);
    let has_actions = !actions.is_empty();
    let action_ids: Vec<(Action, String)> =
        actions.iter().map(|act| (*act, doc.id.clone())).collect();
    let lines: Vec<Row> = detail
        .lines
        .iter()
        .map(|line| line_row(line, &doc.currency))
        .collect();
    let version = detail.version;
    let subtotal = detail.subtotal_minor;
    let tax = detail.tax_minor;
    let got_notice = notice.read().clone();
    let got_failed = failed.read().clone();
    let reason_text = reason.read().clone();
    rsx! {
        dl { class: "sal-fields",
            div { class: "sal-field", dt { "Number" } dd { "{doc.number}" } }
            div { class: "sal-field", dt { "Counterparty" } dd { "{counterparty_of(detail, fallback)}" } }
            div { class: "sal-field", dt { "State" } dd { "{doc.state}" } }
            div { class: "sal-field", dt { "Version" } dd { "{version}" } }
            if !detail.order_date.is_empty() {
                div { class: "sal-field", dt { "Order date" } dd { "{detail.order_date}" } }
            }
            if !detail.due_date.is_empty() {
                div { class: "sal-field", dt { "Due date" } dd { "{detail.due_date}" } }
            }
            if !detail.note.is_empty() {
                div { class: "sal-field", dt { "Note" } dd { "{detail.note}" } }
            }
            div { class: "sal-field", dt { "Subtotal" } dd { "{money(subtotal, &doc.currency)}" } }
            div { class: "sal-field", dt { "Tax" } dd { "{money(tax, &doc.currency)}" } }
            div { class: "sal-field", dt { "Total" } dd { "{money(doc.total_minor, &doc.currency)}" } }
        }
        section { class: "sal-lines", aria_label: "Order lines",
            h3 { class: "sal-h3", "Lines" }
            div { class: "sal-rows",
                for row in lines {
                    div {
                        key: "{row.id}",
                        class: "sal-line",
                        span {
                            span { class: "sal-row-title", "{row.title}" }
                            span { class: "sal-row-sub", "{row.sub}" }
                        }
                        span { class: "sal-row-amount", "{row.amount}" }
                    }
                }
            }
        }
        if has_actions {
            section { class: "sal-actions", aria_label: "Status workflow",
                h3 { class: "sal-h3", "Status workflow" }
                label { class: "sal-label",
                    "Reason (optional)"
                    textarea {
                        class: "sal-input",
                        value: "{reason_text}",
                        rows: "2",
                        placeholder: "Add a reason for this change",
                        aria_label: "Transition reason",
                        oninput: move |e| {
                            let mut r = reason;
                            r.set(e.value());
                        },
                    }
                }
                if needs_reason {
                    p { class: "sal-hint", "Approval requires a discount reason of at least 5 characters." }
                }
                div { class: "sal-action-row",
                    for (act, aid) in action_ids {
                        button {
                            key: "{act.as_str()}",
                            class: "sal-btn",
                            disabled: busy,
                            aria_label: "{action_text(kind, act)}",
                            onclick: move |_| {
                                let mut n = nonce;
                                let next = (*n.read()).saturating_add(1);
                                n.set(next);
                                let text = reason.read().trim().to_owned();
                                let mut a = attempt;
                                a.set(Some(Attempt {
                                    id: aid.clone(),
                                    action: act,
                                    version,
                                    reason: if text.is_empty() { None } else { Some(text) },
                                    key: transition_key(&aid, act, version, next),
                                }));
                                let mut m = notice;
                                m.set(None);
                                let mut f = failed;
                                f.set(None);
                            },
                            "{action_text(kind, act)}"
                        }
                    }
                }
                if busy {
                    p { class: "sal-muted", role: "status", "Working…" }
                }
            }
        }
        if let Some(text) = &got_notice {
            p { class: "sal-notice", role: "status", "{text}" }
        }
        if let Some(error) = &got_failed {
            { fail_block(error, retry) }
        }
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "sal-empty",
            p { class: "sal-empty-title", "{title}" }
            p { class: "sal-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

#[allow(non_snake_case)]
pub fn SalesHome(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let quotes = use_resource(move || {
        let p = first.clone();
        async move { p.list_quotes(None).await }
    });
    let second = port.clone();
    let orders = use_resource(move || {
        let p = second.clone();
        async move { p.list_orders(None).await }
    });
    let got_quotes = quotes.read();
    let (quo_value, quo_caption) = tile(view((*got_quotes).as_ref()), |page: &DocPage| {
        (page.items.len(), page.next_cursor.is_some())
    });
    let got_orders = orders.read();
    let (ord_value, ord_caption) = tile(view((*got_orders).as_ref()), |page: &DocPage| {
        (page.items.len(), page.next_cursor.is_some())
    });
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head("Sales home", &holding_slug)}
            section { class: "sal-tiles", aria_label: "Sales summary",
                div { class: "sal-tile",
                    span { class: "sal-tile-label", "Quotations" }
                    span { class: "sal-tile-value", "{quo_value}" }
                    span { class: "sal-tile-caption", "{quo_caption}" }
                }
                div { class: "sal-tile",
                    span { class: "sal-tile-label", "Sales orders" }
                    span { class: "sal-tile-value", "{ord_value}" }
                    span { class: "sal-tile-caption", "{ord_caption}" }
                }
            }
        }
    }
}

fn list_screen(
    port: Arc<dyn SalesPort>,
    holding_slug: String,
    kind: &'static str,
    title: &'static str,
    singular: &'static str,
) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            if kind == "quote" {
                p.list_quotes(None).await
            } else {
                p.list_orders(None).await
            }
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let extra = use_signal(Vec::<Doc>::new);
    let tail = use_signal(|| None::<String>);
    let more_for = use_signal(|| None::<String>);
    let more_failed = use_signal(|| None::<SalesError>);
    let fourth = port.clone();
    let more = use_resource(move || {
        let p = fourth.clone();
        async move {
            let cur = more_for.read().clone();
            match cur {
                Some(c) => Some((
                    c.clone(),
                    if kind == "quote" {
                        p.list_quotes(Some(&c)).await
                    } else {
                        p.list_orders(Some(&c)).await
                    },
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let page = match view((*list.read()).as_ref()) {
            View::Ready(page) => page.clone(),
            _ => return,
        };
        let mut e = extra;
        e.set(Vec::new());
        let mut t = tail;
        t.set(page.next_cursor.clone().filter(|cursor| !cursor.is_empty()));
        let mut f = more_failed;
        f.set(None);
        let mut m = more_for;
        m.set(None);
    });
    use_effect(move || {
        let current = more_for.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*more.read()).clone();
        let Some(Some((came_cursor, result))) = outcome else {
            return;
        };
        if came_cursor != current {
            return;
        }
        let mut m = more_for;
        m.set(None);
        match result {
            Ok(page) => {
                let first_docs = match view((*list.read()).as_ref()) {
                    View::Ready(first) => first.items.clone(),
                    _ => Vec::new(),
                };
                let mut seen = first_docs;
                seen.extend(extra.read().iter().cloned());
                let fresh = merge_page(&seen, &page);
                let tail_cursor = next_tail(&current, &page);
                let mut merged_extra = extra.read().clone();
                merged_extra.extend(fresh);
                let mut e = extra;
                e.set(merged_extra);
                let mut t = tail;
                t.set(tail_cursor);
                let mut f = more_failed;
                f.set(None);
            }
            Err(error) => {
                let mut f = more_failed;
                f.set(Some(error));
            }
        }
    });
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) if kind == "quote" => p.get_quote_detail(&id).await,
                Some(id) => p.get_order_detail(&id).await,
                None => Ok(None),
            }
        }
    });
    let attempt = use_signal(|| None::<Attempt>);
    let nonce = use_signal(|| 0u64);
    let reason = use_signal(String::new);
    let notice = use_signal(|| None::<String>);
    let failed = use_signal(|| None::<SalesError>);
    let third = port.clone();
    let trans = use_resource(move || {
        let p = third.clone();
        async move {
            let a = attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.transition(&a.id, a.action, a.version, a.reason.as_deref(), &a.key)
                        .await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*trans.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        let mut a = attempt;
        a.set(None);
        match result {
            Ok(receipt) => {
                let mut m = notice;
                m.set(Some(receipt_text(&receipt)));
                let mut r = reason;
                r.set(String::new());
                let mut e = extra;
                e.set(Vec::new());
                let mut t = tail;
                t.set(None);
                let mut mf = more_for;
                mf.set(None);
                let mut ff = more_failed;
                ff.set(None);
                let mut rec = record;
                rec.restart();
                let mut lst = list;
                lst.restart();
            }
            Err(error) => {
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    let got = list.read();
    let first_docs = match view((*got).as_ref()) {
        View::Ready(page) => page.items.clone(),
        View::Fail(_) | View::Wait => Vec::new(),
    };
    let paged_docs = extra.read().clone();
    let mut all_docs = first_docs;
    all_docs.extend(paged_docs.iter().cloned());
    let more_cursor = tail.read().clone();
    let merged = DocPage {
        items: all_docs,
        next_cursor: more_cursor.clone(),
    };
    let rows = doc_rows(&merged);
    let list_error = match view((*got).as_ref()) {
        View::Fail(error) => Some(error.clone()),
        _ => None,
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let busy = (*attempt.read()).is_some();
    let more_busy = (*more_for.read()).is_some();
    let more_error = more_failed.read().clone();
    let fallback_text = match view((*got).as_ref()) {
        View::Ready(_) => want
            .as_ref()
            .and_then(|id| find_doc(&merged, id))
            .map(|doc| doc.counterparty.clone())
            .unwrap_or_default(),
        _ => String::new(),
    };
    let got_record = record.read();
    let retry_list = Callback::new(move |_: ()| {
        let mut e = extra;
        e.set(Vec::new());
        let mut t = tail;
        t.set(None);
        let mut m = more_for;
        m.set(None);
        let mut f = more_failed;
        f.set(None);
        let mut r = list;
        r.restart();
    });
    let retry_more = Callback::new(move |_: ()| {
        if let Some(cursor) = tail.read().clone() {
            let mut f = more_failed;
            f.set(None);
            let mut m = more_for;
            m.set(Some(cursor));
        }
    });
    let show_more = !waiting && list_error.is_none() && more_cursor.is_some();
    let show_end = !waiting
        && list_error.is_none()
        && !paged_docs.is_empty()
        && more_cursor.is_none()
        && !more_busy;
    let more_label = format!("Load more {}", title.to_lowercase());
    let retry_record = Callback::new(move |_: ()| {
        let mut a = attempt;
        a.set(None);
        let mut f = failed;
        f.set(None);
        let mut r = record;
        r.restart();
    });
    let empty = format!("No {} yet", title.to_lowercase());
    let missing = format!("{singular} not found");
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head(title, &holding_slug)}
            section { class: "sal-card", aria_label: "{title}",
                h2 { class: "sal-h2", "{title}" }
                if waiting {
                    p { class: "sal-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "sal-empty",
                        p { class: "sal-empty-title", "{empty}" }
                        p { class: "sal-muted", "New records will appear here as soon as they arrive." }
                    }
                }
                div { class: "sal-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "sal-row sal-row-active" } else { "sal-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| picked.set(Some(row.id.clone())),
                            span {
                                span { class: "sal-row-title", "{row.title}" }
                                span { class: "sal-row-sub", "{row.sub}" }
                            }
                            span { class: "sal-row-amount", "{row.amount}" }
                        }
                    }
                }
                if let Some(error) = &more_error {
                    {fail_block(error, retry_more)}
                }
                if show_more {
                    div { class: "sal-more",
                        button {
                            class: "sal-btn sal-btn-ghost",
                            disabled: more_busy,
                            aria_label: "{more_label}",
                            onclick: move |_| {
                                if let Some(cursor) = more_cursor.clone() {
                                    let mut f = more_failed;
                                    f.set(None);
                                    let mut m = more_for;
                                    m.set(Some(cursor));
                                }
                            },
                            "Load more"
                        }
                    }
                }
                if more_busy {
                    p { class: "sal-muted", role: "status", "Loading more…" }
                }
                if show_end {
                    p { class: "sal-muted", "End of list." }
                }
            }
            if let Some(id) = &want {
                section { class: "sal-card", aria_label: "{singular} record",
                    h2 { class: "sal-h2", "{singular} {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "sal-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => detail_elements(
                            detail,
                            kind,
                            &fallback_text,
                            reason,
                            attempt,
                            nonce,
                            notice,
                            failed,
                            busy,
                            retry_record,
                        ),
                        View::Ready(None) => not_found(&missing),
                    }
                }
            }
        }
    }
}

fn record_screen(
    port: Arc<dyn SalesPort>,
    holding_slug: String,
    id: String,
    kind: &'static str,
    title: &'static str,
    singular: &'static str,
) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Ok(None)
            } else if kind == "quote" {
                p.get_quote_detail(&want).await
            } else {
                p.get_order_detail(&want).await
            }
        }
    });
    let attempt = use_signal(|| None::<Attempt>);
    let nonce = use_signal(|| 0u64);
    let reason = use_signal(String::new);
    let notice = use_signal(|| None::<String>);
    let failed = use_signal(|| None::<SalesError>);
    let second = port.clone();
    let trans = use_resource(move || {
        let p = second.clone();
        async move {
            let a = attempt.read().clone();
            match a {
                Some(a) => Some((
                    a.key.clone(),
                    p.transition(&a.id, a.action, a.version, a.reason.as_deref(), &a.key)
                        .await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*trans.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        let mut a = attempt;
        a.set(None);
        match result {
            Ok(receipt) => {
                let mut m = notice;
                m.set(Some(receipt_text(&receipt)));
                let mut r = reason;
                r.set(String::new());
                let mut rec = record;
                rec.restart();
            }
            Err(error) => {
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    let busy = (*attempt.read()).is_some();
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut a = attempt;
        a.set(None);
        let mut f = failed;
        f.set(None);
        let mut r = record;
        r.restart();
    });
    let missing = format!("{singular} not found");
    rsx! {
        div { class: "sal-root",
            style { "{CSS}" }
            {head(title, &holding_slug)}
            section { class: "sal-card", aria_label: "{singular} record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "sal-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => detail_elements(
                        detail,
                        kind,
                        "",
                        reason,
                        attempt,
                        nonce,
                        notice,
                        failed,
                        busy,
                        retry,
                    ),
                    View::Ready(None) => not_found(&missing),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn QuoteList(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
    list_screen(port, holding_slug, "quote", "Quotations", "Quotation")
}

#[allow(non_snake_case)]
pub fn QuoteRecord(port: Arc<dyn SalesPort>, holding_slug: String, id: String) -> Element {
    record_screen(port, holding_slug, id, "quote", "Quotation", "Quotation")
}

#[allow(non_snake_case)]
pub fn OrderList(port: Arc<dyn SalesPort>, holding_slug: String) -> Element {
    list_screen(port, holding_slug, "sales", "Sales orders", "Sales order")
}

#[allow(non_snake_case)]
pub fn OrderRecord(port: Arc<dyn SalesPort>, holding_slug: String, id: String) -> Element {
    record_screen(port, holding_slug, id, "sales", "Sales order", "Sales order")
}
