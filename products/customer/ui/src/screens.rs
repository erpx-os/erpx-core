use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    AckOutcome, Customer, CustomerError, CustomerPage, CustomerPort, Doc, DocPage,
    TimelineDetail, TimelineItem, TimelinePage,
};

const CSS: &str = include_str!("customer.css");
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
    Fail(&'a CustomerError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, CustomerError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn error_line(error: &CustomerError) -> String {
    match error {
        CustomerError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        CustomerError::NotFound => "That record was not found.".to_owned(),
        CustomerError::Conflict(message) => message.clone(),
        CustomerError::Unavailable(message) => message.clone(),
        CustomerError::Invalid(message) => message.clone(),
    }
}

pub fn retryable(error: &CustomerError) -> bool {
    matches!(
        error,
        CustomerError::Unauthorized | CustomerError::Unavailable(_)
    )
}

fn join_bits(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .collect::<Vec<&str>>()
        .join(" · ")
}

pub fn customer_row(customer: &Customer) -> Row {
    Row {
        id: customer.id.clone(),
        title: customer.name.clone(),
        sub: customer.code.clone(),
        amount: String::new(),
    }
}

pub fn doc_row(doc: &Doc) -> Row {
    Row {
        id: doc.id.clone(),
        title: doc.number.clone(),
        sub: join_bits(&[&doc.kind, &doc.state]),
        amount: doc.due_date.clone(),
    }
}

pub fn customer_rows(page: &CustomerPage) -> Vec<Row> {
    page.items.iter().map(customer_row).collect()
}

pub fn doc_rows(page: &DocPage) -> Vec<Row> {
    page.items.iter().map(doc_row).collect()
}

pub fn timeline_rows(page: &TimelinePage) -> Vec<Row> {
    page.items
        .iter()
        .map(|item| Row {
            id: item.id.clone(),
            title: item.title.clone(),
            sub: join_bits(&[&item.source_type, &item.status]),
            amount: String::new(),
        })
        .collect()
}

pub fn append_customers(into: &mut Vec<Customer>, page: &CustomerPage) {
    for customer in &page.items {
        if !into.iter().any(|seen: &Customer| seen.id == customer.id) {
            into.push(customer.clone());
        }
    }
}

pub fn append_timeline(into: &mut Vec<TimelineItem>, page: &TimelineDetail) {
    for item in &page.items {
        if !into.iter().any(|seen: &TimelineItem| seen.id == item.id) {
            into.push(item.clone());
        }
    }
}

pub fn timeline_sources(detail: &TimelineDetail) -> Vec<String> {
    let mut sources = Vec::<String>::new();
    for item in &detail.items {
        if !item.source_type.is_empty() && !sources.contains(&item.source_type) {
            sources.push(item.source_type.clone());
        }
    }
    sources.sort();
    sources
}

pub fn filtered_timeline_items<'a>(
    detail: &'a TimelineDetail,
    source: Option<&str>,
) -> Vec<&'a TimelineItem> {
    detail
        .items
        .iter()
        .filter(|item| source.is_none_or(|want| item.source_type == want))
        .collect()
}

pub fn safe_href(href: &str) -> Option<&str> {
    if href.starts_with('/') && !href.starts_with("//") && !href.contains('\\') {
        Some(href)
    } else {
        None
    }
}

pub const ACK_ACTION: &str = "acknowledge_delivery";

const ACK_STATES: [&str; 4] = ["confirmed", "converted", "partially_fulfilled", "fulfilled"];

pub fn acknowledgeable(doc: &Doc) -> bool {
    !doc.id.is_empty()
        && doc.binding_version >= 1
        && ACK_STATES.contains(&doc.state.as_str())
        && !doc.actions.iter().any(|action| action == ACK_ACTION)
}

pub fn acknowledge_key(doc: &Doc) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in format!("{}:{}", doc.id, doc.binding_version).bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("ack-{}-{hash:016x}", doc.binding_version)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AckIntent {
    pub doc: Doc,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AckView {
    Hidden,
    Ready,
    Sending,
    Recorded(AckOutcome),
    AlreadyRecorded,
    Failed(CustomerError),
}

pub fn ack_view_for(
    doc: &Doc,
    intent: Option<&AckIntent>,
    result: Option<&Result<Option<AckOutcome>, CustomerError>>,
) -> AckView {
    if let Some(intent) = intent {
        if intent.doc.id == doc.id {
            return match result {
                None => AckView::Sending,
                Some(Ok(Some(outcome))) => AckView::Recorded(outcome.clone()),
                Some(Ok(None)) => AckView::Sending,
                Some(Err(error)) => AckView::Failed(error.clone()),
            };
        }
        return AckView::Hidden;
    }
    if doc.actions.iter().any(|action| action == ACK_ACTION) {
        return AckView::AlreadyRecorded;
    }
    if acknowledgeable(doc) {
        AckView::Ready
    } else {
        AckView::Hidden
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomerLoad {
    pub page: CustomerPage,
    pub more_error: Option<CustomerError>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimelineLoad {
    pub detail: Option<TimelineDetail>,
    pub more_error: Option<CustomerError>,
}

pub fn find_customer<'a>(page: &'a CustomerPage, id: &str) -> Option<&'a Customer> {
    page.items.iter().find(|customer| customer.id == id)
}

pub fn find_doc<'a>(page: &'a DocPage, id: &str) -> Option<&'a Doc> {
    page.items.iter().find(|doc| doc.id == id)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Show(String),
    Missing(String),
}

pub fn pick_customer(page: &CustomerPage, id: &str) -> Pick {
    match find_customer(page, id) {
        Some(customer) => Pick::Show(customer.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

pub fn pick_doc(page: &DocPage, id: &str) -> Pick {
    match find_doc(page, id) {
        Some(doc) => Pick::Show(doc.id.clone()),
        None => Pick::Missing(id.to_owned()),
    }
}

fn tile<T>(value: View<T>, of: impl Fn(&T) -> (usize, bool)) -> (String, String) {
    match value {
        View::Wait => ("…".to_owned(), "Loading".to_owned()),
        View::Fail(error) => ("!".to_owned(), error_line(error)),
        View::Ready(page) => {
            let (count, more) = of(page);
            let caption = if more {
                "First page · more available"
            } else {
                "First page"
            };
            (count.to_string(), caption.to_owned())
        }
    }
}

fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "cus-head",
            p { class: "cus-eyebrow", "Customer · {slug}" }
            h1 { class: "cus-title", "{title}" }
        }
    }
}

fn fail_block(error: &CustomerError, retry: Callback<()>) -> Element {
    if *error == CustomerError::Unauthorized {
        rsx! {
            div { class: "cus-signin", role: "alert",
                p { class: "cus-signin-title", "Sign-in required" }
                p { class: "cus-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "cus-btn cus-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "cus-load-error",
                p { class: "cus-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "cus-btn cus-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

fn more_error_block(error: &CustomerError, retry: Callback<()>) -> Element {
    rsx! {
        div { class: "cus-load-error", role: "alert",
            p { class: "cus-error", "{error_line(error)}" }
            if retryable(error) {
                button {
                    class: "cus-btn cus-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    }
}

fn timeline_detail(
    page: &TimelineDetail,
    source: Option<&str>,
    on_source: Callback<Option<String>>,
) -> Element {
    let customer = &page.customer;
    let sources = timeline_sources(page);
    let shown = filtered_timeline_items(page, source);
    let coverage_text = page.coverage.join(" · ");
    rsx! {
        dl { class: "cus-fields",
            div { class: "cus-field", dt { "Customer" } dd { "{customer.name}" } }
            div { class: "cus-field", dt { "Code" } dd { "{customer.code}" } }
        }
        if !page.coverage.is_empty() {
            p { class: "cus-note", "Coverage: {coverage_text}" }
        }
        if !page.limitations.is_empty() {
            p { class: "cus-note", "{page.limitations}" }
        }
        nav { class: "cus-chips", aria_label: "History by service",
            button {
                class: if source.is_none() { "cus-chip cus-chip-active" } else { "cus-chip" },
                aria_pressed: if source.is_none() { "true" } else { "false" },
                onclick: move |_| on_source.call(None),
                "All services"
            }
            for src in sources {
                button {
                    key: "{src}",
                    class: if source == Some(src.as_str()) { "cus-chip cus-chip-active" } else { "cus-chip" },
                    aria_pressed: if source == Some(src.as_str()) { "true" } else { "false" },
                    onclick: move |_| on_source.call(Some(src.clone())),
                    "{src}"
                }
            }
        }
        if shown.is_empty() {
            div { class: "cus-empty",
                p { class: "cus-empty-title", "No entries to show" }
                p { class: "cus-muted", "No entries for this service in the loaded history." }
                if page.has_more {
                    p { class: "cus-muted", "Load more history to check older entries." }
                }
            }
        }
        div { class: "cus-rows",
            for item in shown {
                div { key: "{item.id}", class: "cus-row cus-row-static",
                    span {
                        if let Some(href) = safe_href(&item.href) {
                            a { class: "cus-row-title cus-link", href: "{href}", "{item.title}" }
                        } else {
                            span { class: "cus-row-title", "{item.title}" }
                        }
                        span { class: "cus-row-sub", "{join_bits(&[&item.source_type, &item.status])}" }
                    }
                }
            }
        }
    }
}

fn timeline_section(
    load: &TimelineLoad,
    source: Option<&str>,
    on_source: Callback<Option<String>>,
    retry: Callback<()>,
    load_more: Callback<()>,
) -> Element {
    match &load.detail {
        Some(detail) => rsx! {
            {timeline_detail(detail, source, on_source)}
            if let Some(error) = &load.more_error {
                {more_error_block(error, retry)}
            }
            if detail.has_more && detail.next_cursor.is_some() {
                div { class: "cus-more",
                    button {
                        class: "cus-btn cus-btn-ghost",
                        onclick: move |_| load_more.call(()),
                        "Load more history"
                    }
                }
            }
        },
        None => not_found("Customer not found"),
    }
}

fn ack_section(
    _doc: &Doc,
    ack: &AckView,
    on_ack: Callback<()>,
    on_retry: Callback<()>,
    on_refresh: Callback<()>,
) -> Element {
    match ack {
        AckView::Hidden => rsx! {
            span {}
        },
        AckView::AlreadyRecorded => rsx! {
            div { class: "cus-ack", role: "status",
                p { class: "cus-empty-title", "Delivery acknowledged" }
                p { class: "cus-muted", "This acknowledgement is already recorded for the document." }
            }
        },
        AckView::Ready => rsx! {
            div { class: "cus-ack",
                p { class: "cus-muted", "Acknowledge delivery records that you received this order. Your permission is checked again when it is recorded." }
                div { class: "cus-ack-actions",
                    button {
                        class: "cus-btn",
                        type: "button",
                        onclick: move |_| on_ack.call(()),
                        "Acknowledge delivery"
                    }
                }
            }
        },
        AckView::Sending => rsx! {
            div { class: "cus-ack",
                p { class: "cus-muted", role: "status", "Recording acknowledgement…" }
                div { class: "cus-ack-actions",
                    button {
                        class: "cus-btn",
                        type: "button",
                        disabled: true,
                        "Recording…"
                    }
                }
            }
        },
        AckView::Recorded(outcome) => rsx! {
            div { class: "cus-ack", role: "status",
                p { class: "cus-empty-title", "Delivery acknowledged" }
                p { class: "cus-muted", "Acknowledgement recorded {outcome.id} ({outcome.status}). Reload the document to review the updated record." }
                div { class: "cus-ack-actions",
                    button {
                        class: "cus-btn cus-btn-ghost",
                        type: "button",
                        onclick: move |_| on_refresh.call(()),
                        "Reload document"
                    }
                }
            }
        },
        AckView::Failed(error) => rsx! {
            div { class: "cus-ack",
                div { class: "cus-load-error",
                    p { class: "cus-error", role: "alert", "{error_line(error)}" }
                    div { class: "cus-ack-actions",
                        if retryable(error) {
                            button {
                                class: "cus-btn cus-btn-ghost",
                                type: "button",
                                onclick: move |_| on_retry.call(()),
                                "Try again"
                            }
                        }
                        if matches!(error, CustomerError::Conflict(_) | CustomerError::Invalid(_)) {
                            button {
                                class: "cus-btn cus-btn-ghost",
                                type: "button",
                                onclick: move |_| on_refresh.call(()),
                                "Refresh document"
                            }
                        }
                    }
                }
            }
        },
    }
}

fn doc_detail(
    doc: &Doc,
    ack: &AckView,
    on_ack: Callback<()>,
    on_retry: Callback<()>,
    on_refresh: Callback<()>,
) -> Element {
    rsx! {
        dl { class: "cus-fields",
            div { class: "cus-field", dt { "Number" } dd { "{doc.number}" } }
            div { class: "cus-field", dt { "Kind" } dd { "{doc.kind}" } }
            div { class: "cus-field", dt { "State" } dd { "{doc.state}" } }
            div { class: "cus-field", dt { "Due" } dd { "{doc.due_date}" } }
            div { class: "cus-field", dt { "Currency" } dd { "{doc.currency}" } }
            div { class: "cus-field", dt { "Shared files" } dd { "{doc.shared_files}" } }
            if !doc.order_id.is_empty() {
                div { class: "cus-field", dt { "Order" } dd { "{doc.order_id}" } }
            }
            if doc.binding_version >= 1 {
                div { class: "cus-field", dt { "Access version" } dd { "{doc.binding_version}" } }
            }
        }
        {ack_section(doc, ack, on_ack, on_retry, on_refresh)}
    }
}

#[allow(non_snake_case)]
pub fn CustomerHome(port: Arc<dyn CustomerPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let customers = use_resource(move || {
        let p = first.clone();
        async move { p.list_customers(None).await }
    });
    let second = port.clone();
    let docs = use_resource(move || {
        let p = second.clone();
        async move { p.list_docs().await }
    });
    let got_customers = customers.read();
    let (cus_value, cus_caption) =
        tile(view((*got_customers).as_ref()), |page: &CustomerPage| {
            (page.items.len(), page.next_cursor.is_some())
        });
    let got_docs = docs.read();
    let (doc_value, doc_caption) = tile(view((*got_docs).as_ref()), |page: &DocPage| {
        (page.items.len(), false)
    });
    rsx! {
        div { class: "cus-root",
            style { "{CSS}" }
            {head("Customer home", &holding_slug)}
            section { class: "cus-tiles", aria_label: "Customer summary",
                div { class: "cus-tile",
                    span { class: "cus-tile-label", "Customers" }
                    span { class: "cus-tile-value", "{cus_value}" }
                    span { class: "cus-tile-caption", "{cus_caption}" }
                }
                div { class: "cus-tile",
                    span { class: "cus-tile-label", "Portal documents" }
                    span { class: "cus-tile-value", "{doc_value}" }
                    span { class: "cus-tile-caption", "{doc_caption}" }
                }
            }
        }
    }
}

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "cus-empty",
            p { class: "cus-empty-title", "{title}" }
            p { class: "cus-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

#[allow(non_snake_case)]
pub fn CustomerList(port: Arc<dyn CustomerPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let mut dir_pages = use_signal(|| 1u32);
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let want = *dir_pages.read();
            let mut merged: Vec<Customer> = Vec::new();
            let mut cursor: Option<String> = None;
            let mut next_cursor: Option<String> = None;
            let mut more_error: Option<CustomerError> = None;
            let mut failed: Option<CustomerError> = None;
            for _ in 0..want.max(1) {
                match p.list_customers(cursor.as_deref()).await {
                    Ok(page) => {
                        append_customers(&mut merged, &page);
                        next_cursor = page.next_cursor.clone();
                        cursor = page.next_cursor;
                        if cursor.is_none() {
                            break;
                        }
                    }
                    Err(error) => {
                        if cursor.is_none() {
                            failed = Some(error);
                        } else {
                            more_error = Some(error);
                        }
                        break;
                    }
                }
            }
            match failed {
                Some(error) => Err(error),
                None => Ok(CustomerLoad {
                    page: CustomerPage {
                        items: merged,
                        next_cursor,
                    },
                    more_error,
                }),
            }
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut tl_pages = use_signal(|| 1u32);
    let mut tl_source = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want_id = picked.read().clone();
            match want_id {
                None => Ok(TimelineLoad {
                    detail: None,
                    more_error: None,
                }),
                Some(id) => {
                    let want = *tl_pages.read();
                    let mut merged: Option<TimelineDetail> = None;
                    let mut cursor: Option<String> = None;
                    let mut more_error: Option<CustomerError> = None;
                    let mut failed: Option<CustomerError> = None;
                    for _ in 0..want.max(1) {
                        match p.get_customer_page(&id, cursor.as_deref()).await {
                            Ok(Some(detail)) => {
                                cursor = detail.next_cursor.clone();
                                match &mut merged {
                                    Some(into) => {
                                        append_timeline(&mut into.items, &detail);
                                        into.has_more = detail.has_more;
                                        into.next_cursor = detail.next_cursor.clone();
                                        if into.coverage.is_empty() {
                                            into.coverage = detail.coverage.clone();
                                        }
                                        if into.limitations.is_empty() {
                                            into.limitations = detail.limitations.clone();
                                        }
                                    }
                                    None => merged = Some(detail),
                                }
                                if cursor.is_none() {
                                    break;
                                }
                            }
                            Ok(None) => break,
                            Err(error) => {
                                if merged.is_none() && cursor.is_none() {
                                    failed = Some(error);
                                } else {
                                    more_error = Some(error);
                                }
                                break;
                            }
                        }
                    }
                    match failed {
                        Some(error) => Err(error),
                        None => Ok(TimelineLoad {
                            detail: merged,
                            more_error,
                        }),
                    }
                }
            }
        }
    });
    let got = list.read();
    let (rows, list_error, dir_more_error, dir_next) = match view((*got).as_ref()) {
        View::Ready(load) => (
            customer_rows(&load.page),
            None,
            load.more_error.clone(),
            load.page.next_cursor.clone(),
        ),
        View::Fail(error) => (Vec::new(), Some(error.clone()), None, None),
        View::Wait => (Vec::new(), None, None, None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let current_source = tl_source.read().clone();
    let got_record = record.read();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let load_more_dir = Callback::new(move |_: ()| {
        let next = dir_pages.read().saturating_add(1);
        dir_pages.set(next);
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let load_more_tl = Callback::new(move |_: ()| {
        let next = tl_pages.read().saturating_add(1);
        tl_pages.set(next);
        let mut r = record;
        r.restart();
    });
    let pick_source = Callback::new(move |src: Option<String>| {
        tl_source.set(src);
    });
    rsx! {
        div { class: "cus-root",
            style { "{CSS}" }
            {head("Customers", &holding_slug)}
            section { class: "cus-card", aria_label: "Customers",
                h2 { class: "cus-h2", "Customers" }
                if waiting {
                    p { class: "cus-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "cus-empty",
                        p { class: "cus-empty-title", "No customers yet" }
                        p { class: "cus-muted", "New customers will appear here as soon as they arrive." }
                    }
                }
                div { class: "cus-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "cus-row cus-row-active" } else { "cus-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| {
                                tl_pages.set(1);
                                tl_source.set(None);
                                picked.set(Some(row.id.clone()));
                            },
                            span {
                                span { class: "cus-row-title", "{row.title}" }
                                span { class: "cus-row-sub", "{row.sub}" }
                            }
                            span { class: "cus-row-amount", "{row.amount}" }
                        }
                    }
                }
                if let Some(error) = &dir_more_error {
                    {more_error_block(error, retry_list)}
                }
                if dir_next.is_some() {
                    div { class: "cus-more",
                        button {
                            class: "cus-btn cus-btn-ghost",
                            onclick: move |_| load_more_dir.call(()),
                            "Load more customers"
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "cus-card", aria_label: "Customer record",
                    h2 { class: "cus-h2", "Customer {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "cus-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(load) => timeline_section(load, current_source.as_deref(), pick_source, retry_record, load_more_tl),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CustomerRecord(
    port: Arc<dyn CustomerPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let first = port.clone();
    let want = id.clone();
    let mut tl_pages = use_signal(|| 1u32);
    let mut tl_source = use_signal(|| None::<String>);
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Ok(TimelineLoad {
                    detail: None,
                    more_error: None,
                })
            } else {
                let want_pages = *tl_pages.read();
                let mut merged: Option<TimelineDetail> = None;
                let mut cursor: Option<String> = None;
                let mut more_error: Option<CustomerError> = None;
                let mut failed: Option<CustomerError> = None;
                for _ in 0..want_pages.max(1) {
                    match p.get_customer_page(&want, cursor.as_deref()).await {
                        Ok(Some(detail)) => {
                            cursor = detail.next_cursor.clone();
                            match &mut merged {
                                Some(into) => {
                                    append_timeline(&mut into.items, &detail);
                                    into.has_more = detail.has_more;
                                    into.next_cursor = detail.next_cursor.clone();
                                    if into.coverage.is_empty() {
                                        into.coverage = detail.coverage.clone();
                                    }
                                    if into.limitations.is_empty() {
                                        into.limitations = detail.limitations.clone();
                                    }
                                }
                                None => merged = Some(detail),
                            }
                            if cursor.is_none() {
                                break;
                            }
                        }
                        Ok(None) => break,
                        Err(error) => {
                            if merged.is_none() && cursor.is_none() {
                                failed = Some(error);
                            } else {
                                more_error = Some(error);
                            }
                            break;
                        }
                    }
                }
                match failed {
                    Some(error) => Err(error),
                    None => Ok(TimelineLoad {
                        detail: merged,
                        more_error,
                    }),
                }
            }
        }
    });
    let got = record.read();
    let current_source = tl_source.read().clone();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let load_more_tl = Callback::new(move |_: ()| {
        let next = tl_pages.read().saturating_add(1);
        tl_pages.set(next);
        let mut r = record;
        r.restart();
    });
    let pick_source = Callback::new(move |src: Option<String>| {
        tl_source.set(src);
    });
    rsx! {
        div { class: "cus-root",
            style { "{CSS}" }
            {head("Customer", &holding_slug)}
            section { class: "cus-card", aria_label: "Customer record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "cus-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(load) => timeline_section(load, current_source.as_deref(), pick_source, retry, load_more_tl),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn DocList(port: Arc<dyn CustomerPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_docs().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_doc(&id).await,
                None => Ok(None),
            }
        }
    });
    let mut ack_intent = use_signal(|| None::<AckIntent>);
    let third = port.clone();
    let ack_submit = use_resource(move || {
        let p = third.clone();
        async move {
            match ack_intent.read().clone() {
                Some(intent) => p
                    .acknowledge_delivery(&intent.doc, &intent.key)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let (rows, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (doc_rows(page), None),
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
    let ack_retry = Callback::new(move |_: ()| {
        let mut r = ack_submit;
        r.restart();
    });
    let ack_refresh = Callback::new(move |_: ()| {
        ack_intent.set(None);
        let mut a = ack_submit;
        a.restart();
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
    });
    let got_ack = ack_submit.read();
    rsx! {
        div { class: "cus-root",
            style { "{CSS}" }
            {head("Portal documents", &holding_slug)}
            section { class: "cus-card", aria_label: "Portal documents",
                h2 { class: "cus-h2", "Portal documents" }
                if waiting {
                    p { class: "cus-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && rows.is_empty() {
                    div { class: "cus-empty",
                        p { class: "cus-empty-title", "No documents yet" }
                        p { class: "cus-muted", "New documents will appear here as soon as they arrive." }
                    }
                }
                div { class: "cus-rows",
                    for row in rows.clone() {
                        button {
                            key: "{row.id}",
                            class: if want.as_ref() == Some(&row.id) { "cus-row cus-row-active" } else { "cus-row" },
                            aria_pressed: if want.as_ref() == Some(&row.id) { "true" } else { "false" },
                            onclick: move |_| {
                                ack_intent.set(None);
                                let mut s = ack_submit;
                                s.restart();
                                picked.set(Some(row.id.clone()));
                            },
                            span {
                                span { class: "cus-row-title", "{row.title}" }
                                span { class: "cus-row-sub", "{row.sub}" }
                            }
                            span { class: "cus-row-amount", "{row.amount}" }
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "cus-card", aria_label: "Document record",
                    h2 { class: "cus-h2", "Document {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "cus-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(doc)) => {
                            let ack_doc = doc.clone();
                            let on_ack = Callback::new(move |_: ()| {
                                ack_intent.set(Some(AckIntent {
                                    doc: ack_doc.clone(),
                                    key: acknowledge_key(&ack_doc),
                                }));
                                let mut s = ack_submit;
                                s.restart();
                            });
                            let intent_now = ack_intent.read().clone();
                            let view_now =
                                ack_view_for(doc, intent_now.as_ref(), (*got_ack).as_ref());
                            doc_detail(doc, &view_now, on_ack, ack_retry, ack_refresh)
                        },
                        View::Ready(None) => not_found("Document not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn DocRecord(
    port: Arc<dyn CustomerPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_doc(&want).await
            }
        }
    });
    let mut ack_intent = use_signal(|| None::<AckIntent>);
    let second = port.clone();
    let ack_submit = use_resource(move || {
        let p = second.clone();
        async move {
            match ack_intent.read().clone() {
                Some(intent) => p
                    .acknowledge_delivery(&intent.doc, &intent.key)
                    .await
                    .map(Some),
                None => Ok(None),
            }
        }
    });
    let got = record.read();
    let got_ack = ack_submit.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let ack_retry = Callback::new(move |_: ()| {
        let mut r = ack_submit;
        r.restart();
    });
    let ack_refresh = Callback::new(move |_: ()| {
        ack_intent.set(None);
        let mut a = ack_submit;
        a.restart();
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "cus-root",
            style { "{CSS}" }
            {head("Document", &holding_slug)}
            section { class: "cus-card", aria_label: "Document record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "cus-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(doc)) => {
                            let ack_doc = doc.clone();
                            let on_ack = Callback::new(move |_: ()| {
                                ack_intent.set(Some(AckIntent {
                                    doc: ack_doc.clone(),
                                    key: acknowledge_key(&ack_doc),
                                }));
                                let mut s = ack_submit;
                                s.restart();
                            });
                            let intent_now = ack_intent.read().clone();
                            let view_now =
                                ack_view_for(doc, intent_now.as_ref(), (*got_ack).as_ref());
                            doc_detail(doc, &view_now, on_ack, ack_retry, ack_refresh)
                        },
                    View::Ready(None) => not_found("Document not found"),
                }
            }
        }
    }
}
