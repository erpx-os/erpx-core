use std::sync::Arc;

use dioxus::prelude::*;

use crate::access::{CustomerAccess, CustomerAccessFor};
use crate::activity::CustomerActivity;
use crate::attachments::EvidenceUploadForm;
use crate::booking::{BookingPanel, BookingPaymentRecord, BookingPort};
use crate::forms::{PublicCustomerForm, PublicFormConfig, PublicFormPort};
use crate::duplicates::{CustomerDuplicates, CustomerDuplicatesFor};
use crate::identity::{CustomerIdentity, CustomerIdentityFor};
use crate::legal_portal::{
    LegalEnrollForm, LegalPortalHome, LegalPortalHomePreselected, LegalPortalPort,
};
use crate::notes::CustomerNotes;
use crate::portal_enroll::{PortalEnrollForm, PortalEnrollPort};
use crate::public_route::PublicRoute;
use crate::quick_access::{
    MAX_PINS, QuickIntent, QuickView, pin_id_of, pins_dirty, quick_key, quick_view_for,
    toggle_pin,
};
use crate::port::{
    AckOutcome, Customer, CustomerError, CustomerPage, CustomerPort, Doc, DocPage, OrgChoice,
    OrgList, OrgSwitch, SupportEvidenceSet, TimelineDetail, TimelineItem, TimelinePage,
    stale_org_error,
};
use crate::support_threads::{SupportThreads, thread_visible};
use crate::tickets::{TicketList, TicketPort, TicketRecord};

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

fn href_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment.len() <= 128
        && segment != "."
        && segment != ".."
        && segment.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.')
        })
}

fn href_with_segment<'a>(href: &'a str, prefix: &str) -> Option<&'a str> {
    let segment = href.strip_prefix(prefix)?;
    href_segment(segment).then_some(href)
}

pub fn safe_href(href: &str) -> Option<&str> {
    if href.is_empty()
        || href.len() > 500
        || href.chars().any(char::is_control)
        || href.contains([' ', '\\', '%', '?', ':'])
    {
        return None;
    }
    if let Some((path, fragment)) = href.split_once('#') {
        return (fragment == "crm-activities"
            && href_with_segment(path, "/crm/").is_some())
        .then_some(href);
    }
    if href == "/field-service" || href == "/legal" {
        return Some(href);
    }
    for prefix in [
        "/commerce/orders/",
        "/customer-followups/",
        "/support/",
        "/field-service/",
        "/finance/invoices/",
        "/crm/",
    ] {
        if href_with_segment(href, prefix).is_some() {
            return Some(href);
        }
    }
    if let Some(base) = href.strip_suffix("/notes") {
        if href_with_segment(base, "/commerce/orders/").is_some() {
            return Some(href);
        }
    }
    None
}

pub const ACK_ACTION: &str = "acknowledge_delivery";

pub(crate) const ACK_STATES: [&str; 4] = ["confirmed", "converted", "partially_fulfilled", "fulfilled"];

pub fn acknowledgeable(doc: &Doc) -> bool {
    !doc.id.is_empty()
        && doc.binding_version >= 1
        && ACK_STATES.contains(&doc.state.as_str())
        && !doc.actions.iter().any(|action| action == ACK_ACTION)
}

pub fn mint_key(tag: &str) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let key = format!("{tag}-{nonce}");
    (8..=180).contains(&key.len()).then_some(key)
}

pub fn entropy_error() -> CustomerError {
    CustomerError::Unavailable(
        "Secure request key is unavailable. Reload the page, then try again.".to_owned(),
    )
}

pub fn acknowledge_key() -> Option<String> {
    mint_key("ack")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrgIntent {
    pub org_id: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OrgView {
    Wait,
    Fail(CustomerError),
    Ready {
        items: Vec<OrgChoice>,
        active_id: Option<String>,
    },
    Sending(String),
    Switched(String),
    Failed(CustomerError),
}

pub fn org_view_for(
    list: Option<&Result<OrgList, CustomerError>>,
    intent: Option<&OrgIntent>,
    local_error: Option<&CustomerError>,
    result: Option<&Result<Option<OrgSwitch>, CustomerError>>,
) -> OrgView {
    if let Some(intent) = intent {
        return match result {
            None => OrgView::Sending(intent.org_id.clone()),
            Some(Ok(Some(switched))) => {
                if switched.organization_id == intent.org_id {
                    OrgView::Switched(intent.org_id.clone())
                } else {
                    OrgView::Failed(CustomerError::Unavailable(
                        "invalid organization switch".to_owned(),
                    ))
                }
            }
            Some(Ok(None)) => OrgView::Sending(intent.org_id.clone()),
            Some(Err(error)) => OrgView::Failed(error.clone()),
        };
    }
    if let Some(error) = local_error {
        return OrgView::Failed(error.clone());
    }
    match list {
        None => OrgView::Wait,
        Some(Err(error)) => OrgView::Fail(error.clone()),
        Some(Ok(list)) => OrgView::Ready {
            items: list.items.clone(),
            active_id: list.active_id.clone(),
        },
    }
}

pub fn org_changed(before: &Option<String>, now: &Option<String>) -> bool {
    before != now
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

pub const SUPPORT_ACTION: &str = "request_support";

pub fn supportable(doc: &Doc) -> bool {
    !doc.id.is_empty()
        && doc.binding_version >= 1
        && ACK_STATES.contains(&doc.state.as_str())
        && !doc.actions.iter().any(|action| action == SUPPORT_ACTION)
}

pub fn support_note_error(note: &str) -> Option<String> {
    let note = note.trim();
    if note.is_empty() {
        Some("Write a short note describing the help you need.".to_owned())
    } else if note.chars().count() > 500 || note.chars().any(char::is_control) {
        Some("Record a note of at most 500 characters.".to_owned())
    } else {
        None
    }
}

pub fn support_key() -> Option<String> {
    mint_key("sup")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SupportIntent {
    pub doc: Doc,
    pub note: String,
    pub sets: Vec<String>,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SupportView {
    Hidden,
    Ready,
    Sending,
    Recorded(AckOutcome),
    AlreadyRecorded,
    Failed(CustomerError),
}

pub fn support_view_for(
    doc: &Doc,
    intent: Option<&SupportIntent>,
    result: Option<&Result<Option<AckOutcome>, CustomerError>>,
) -> SupportView {
    if let Some(intent) = intent {
        if intent.doc.id == doc.id {
            return match result {
                None => SupportView::Sending,
                Some(Ok(Some(outcome))) => {
                    if outcome.action == SUPPORT_ACTION && outcome.binding_id == doc.id {
                        SupportView::Recorded(outcome.clone())
                    } else {
                        SupportView::Failed(CustomerError::Unavailable(
                            "invalid support request".to_owned(),
                        ))
                    }
                }
                Some(Ok(None)) => SupportView::Sending,
                Some(Err(error)) => SupportView::Failed(error.clone()),
            };
        }
        return SupportView::Hidden;
    }
    if doc.actions.iter().any(|action| action == SUPPORT_ACTION) {
        return SupportView::AlreadyRecorded;
    }
    if supportable(doc) {
        SupportView::Ready
    } else {
        SupportView::Hidden
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceIntent {
    pub doc: Doc,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EvidenceView {
    Idle,
    Loading,
    Ready(Vec<SupportEvidenceSet>),
    Failed(CustomerError),
}

pub fn evidence_view_for(
    doc: &Doc,
    intent: Option<&EvidenceIntent>,
    result: Option<&Result<Option<Vec<SupportEvidenceSet>>, CustomerError>>,
) -> EvidenceView {
    let Some(intent) = intent else {
        return EvidenceView::Idle;
    };
    if intent.doc.id != doc.id || intent.doc.binding_version != doc.binding_version {
        return EvidenceView::Idle;
    }
    match result {
        None => EvidenceView::Loading,
        Some(Ok(Some(sets))) => EvidenceView::Ready(sets.clone()),
        Some(Ok(None)) => EvidenceView::Loading,
        Some(Err(error)) => EvidenceView::Failed(error.clone()),
    }
}

pub fn evidence_bindable(doc: &Doc, set: &SupportEvidenceSet) -> bool {
    set.state == "draft"
        && set.component_ref == SUPPORT_ACTION
        && set.expected_target_version == doc.binding_version
        && set.required_count >= 0
        && !set.links.is_empty()
        && (set.links.len() as i64) >= set.required_count
        && set
            .links
            .iter()
            .all(|link| link.link_state == "draft" && link.source_state == "available")
}

pub fn evidence_label(set: &SupportEvidenceSet) -> String {
    let names: Vec<&str> = set
        .links
        .iter()
        .map(|link| link.filename.as_str())
        .collect();
    if names.is_empty() {
        set.id.clone()
    } else {
        names.join(", ")
    }
}

pub fn toggle_set(selected: &[String], id: &str) -> Vec<String> {
    let mut next = selected.to_vec();
    if let Some(pos) = next.iter().position(|seen| seen == id) {
        next.remove(pos);
    } else {
        next.push(id.to_owned());
    }
    next
}

pub fn selected_labels(evidence: &EvidenceView, selected: &[String]) -> Vec<String> {
    let EvidenceView::Ready(sets) = evidence else {
        return Vec::new();
    };
    selected
        .iter()
        .filter_map(|id| {
            sets.iter()
                .find(|set| set.id == *id)
                .map(evidence_label)
        })
        .collect()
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

pub(crate) fn fail_block(error: &CustomerError, retry: Callback<()>) -> Element {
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

fn evidence_block(
    doc: &Doc,
    evidence: &EvidenceView,
    selected_sets: &[String],
    on_load_evidence: Callback<()>,
    on_toggle_set: Callback<String>,
) -> Element {
    match evidence {
        EvidenceView::Idle => rsx! {
            div { class: "cus-ack",
                p { class: "cus-muted", "You can also attach a ready file set for this document. The service team checks every file again when your request is sent." }
                div { class: "cus-ack-actions",
                    button {
                        class: "cus-btn cus-btn-ghost",
                        type: "button",
                        onclick: move |_| on_load_evidence.call(()),
                        "Load available file sets"
                    }
                }
            }
        },
        EvidenceView::Loading => rsx! {
            p { class: "cus-muted", role: "status", "Loading file sets…" }
        },
        EvidenceView::Failed(error) => rsx! {
            div { class: "cus-load-error",
                p { class: "cus-error", role: "alert", "{error_line(error)}" }
                if retryable(error) {
                    div { class: "cus-ack-actions",
                        button {
                            class: "cus-btn cus-btn-ghost",
                            type: "button",
                            onclick: move |_| on_load_evidence.call(()),
                            "Try again"
                        }
                    }
                }
            }
        },
        EvidenceView::Ready(sets) => {
            if sets.is_empty() {
                rsx! {
                    p { class: "cus-muted", "No file sets are available for this document yet. You can send your note without files." }
                }
            } else {
                let rows: Vec<(String, String, bool, bool)> = sets
                    .iter()
                    .map(|set| {
                        (
                            set.id.clone(),
                            evidence_label(set),
                            evidence_bindable(doc, set),
                            selected_sets.contains(&set.id),
                        )
                    })
                    .collect();
                rsx! {
                    div {
                        for row in rows {
                            if row.2 {
                                label { class: "cus-evidence", key: "{row.0}",
                                    input {
                                        type: "checkbox",
                                        checked: row.3,
                                        onchange: move |_| on_toggle_set.call(row.0.clone()),
                                    }
                                    span { "{row.1}" }
                                }
                            } else {
                                p { class: "cus-muted", key: "{row.0}", "{row.1} — not ready to attach yet." }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn quick_block(
    rows: Vec<(String, String, bool, bool)>,
    state: &QuickView,
    dirty: bool,
    on_toggle: Callback<String>,
    on_save: Callback<()>,
    on_retry: Callback<()>,
    on_refresh: Callback<()>,
) -> Element {
    match state {
        QuickView::Ready => rsx! {
            p { class: "cus-muted", "Pin up to six documents to find them first. Your access is checked again when you save." }
            if rows.is_empty() {
                p { class: "cus-muted", "No documents are available to pin yet." }
            }
            div {
                for row in rows {
                    label { class: "cus-evidence", key: "{row.0}",
                        input {
                            type: "checkbox",
                            checked: row.2,
                            disabled: row.3,
                            onchange: move |_| on_toggle.call(row.0.clone()),
                        }
                        span { "{row.1}" }
                    }
                }
            }
            if dirty {
                div { class: "cus-ack-actions",
                    button {
                        class: "cus-btn",
                        type: "button",
                        onclick: move |_| on_save.call(()),
                        "Save quick access"
                    }
                }
            } else {
                p { class: "cus-muted", "Quick access is up to date." }
            }
        },
        QuickView::Sending => rsx! {
            p { class: "cus-muted", role: "status", "Saving quick access…" }
            div { class: "cus-ack-actions",
                button { class: "cus-btn", type: "button", disabled: true, "Saving…" }
            }
        },
        QuickView::Saved(_) => rsx! {
            div { role: "status",
                p { class: "cus-empty-title", "Quick access updated" }
                p { class: "cus-muted", "Pinned documents are saved for this account." }
            }
            div { class: "cus-ack-actions",
                button {
                    class: "cus-btn cus-btn-ghost",
                    type: "button",
                    onclick: move |_| on_refresh.call(()),
                    "Refresh quick access"
                }
            }
        },
        QuickView::Failed(error) => rsx! {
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
                            "Refresh quick access"
                        }
                    }
                }
            }
        },
    }
}

fn attached_line(evidence: &EvidenceView, selected_sets: &[String]) -> Element {
    let labels = selected_labels(evidence, selected_sets);
    if labels.is_empty() {
        rsx! {
            span {}
        }
    } else {
        rsx! {
            p { class: "cus-muted", "Attached files: {labels.join(\", \")}" }
        }
    }
}

fn support_section(
    doc: &Doc,
    support: &SupportView,
    note: &str,
    on_note: Callback<String>,
    on_support: Callback<()>,
    on_retry: Callback<()>,
    on_refresh: Callback<()>,
    evidence: &EvidenceView,
    selected_sets: &[String],
    on_load_evidence: Callback<()>,
    on_toggle_set: Callback<String>,
) -> Element {
    match support {
        SupportView::Hidden => rsx! {
            span {}
        },
        SupportView::AlreadyRecorded => rsx! {
            div { class: "cus-ack", role: "status",
                p { class: "cus-empty-title", "Support requested" }
                p { class: "cus-muted", "A support request is already recorded for this document." }
            }
        },
        SupportView::Ready => rsx! {
            div { class: "cus-ack",
                p { class: "cus-muted", "Request support sends your note about this document to the service team. Your permission is checked again when it is sent." }
                label { class: "cus-support-label", r#for: "cus-support-note", "Support note" }
                textarea {
                    id: "cus-support-note",
                    class: "cus-input",
                    rows: "3",
                    value: "{note}",
                    placeholder: "Describe what you need help with",
                    oninput: move |event| on_note.call(event.value()),
                }
                if let Some(message) = support_note_error(note) {
                    if !note.trim().is_empty() {
                        p { class: "cus-error", role: "alert", "{message}" }
                    }
                }
                {evidence_block(doc, evidence, selected_sets, on_load_evidence, on_toggle_set)}
                div { class: "cus-ack-actions",
                    button {
                        class: "cus-btn",
                        type: "button",
                        disabled: support_note_error(note).is_some(),
                        onclick: move |_| on_support.call(()),
                        "Request support"
                    }
                }
            }
        },
        SupportView::Sending => rsx! {
            div { class: "cus-ack",
                p { class: "cus-muted", role: "status", "Sending support request…" }
                textarea {
                    id: "cus-support-note",
                    class: "cus-input",
                    rows: "3",
                    value: "{note}",
                    disabled: true,
                }
                {attached_line(evidence, selected_sets)}
                div { class: "cus-ack-actions",
                    button {
                        class: "cus-btn",
                        type: "button",
                        disabled: true,
                        "Sending…"
                    }
                }
            }
        },
        SupportView::Recorded(outcome) => rsx! {
            div { class: "cus-ack", role: "status",
                p { class: "cus-empty-title", "Support requested" }
                p { class: "cus-muted", "Support request recorded {outcome.id} ({outcome.status}). Reload the document to review the updated record." }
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
        SupportView::Failed(error) => rsx! {
            div { class: "cus-ack",
                textarea {
                    id: "cus-support-note",
                    class: "cus-input",
                    rows: "3",
                    value: "{note}",
                    disabled: true,
                }
                {attached_line(evidence, selected_sets)}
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

#[derive(Clone)]
struct DocPort(Arc<dyn CustomerPort>);

impl PartialEq for DocPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
fn DocSupportThreadsView(port: DocPort, doc: Doc) -> Element {
    SupportThreads(port.0, doc)
}

#[component]
fn DocEvidenceUploadView(port: DocPort, doc: Doc, on_evidence_added: Callback<()>) -> Element {
    EvidenceUploadForm(port.0, doc, on_evidence_added)
}

fn doc_detail(
    doc: &Doc,
    ack: &AckView,
    on_ack: Callback<()>,
    on_retry: Callback<()>,
    on_refresh: Callback<()>,
    support: &SupportView,
    support_note: &str,
    on_support_note: Callback<String>,
    on_support: Callback<()>,
    on_retry_support: Callback<()>,
    evidence: &EvidenceView,
    selected_sets: &[String],
    on_load_evidence: Callback<()>,
    on_toggle_set: Callback<String>,
    port: Arc<dyn CustomerPort>,
    on_evidence_added: Callback<()>,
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
        {support_section(doc, support, support_note, on_support_note, on_support, on_retry_support, on_refresh, evidence, selected_sets, on_load_evidence, on_toggle_set)}
        if thread_visible(doc) {
            DocSupportThreadsView { port: DocPort(port.clone()), doc: doc.clone() }
        }
        if supportable(doc) {
            DocEvidenceUploadView {
                port: DocPort(port.clone()),
                doc: doc.clone(),
                on_evidence_added,
            }
        }
    }
}

fn org_switcher(port: Arc<dyn CustomerPort>, on_switched: Callback<()>) -> Element {
    let first = port.clone();
    let orgs = use_resource(move || {
        let p = first.clone();
        async move {
            let org = p.active_organization();
            let outcome = p.list_organizations().await;
            if org_changed(&org, &p.active_organization()) {
                Err(stale_org_error())
            } else {
                outcome
            }
        }
    });
    let mut intent = use_signal(|| None::<OrgIntent>);
    let mut local_error = use_signal(|| None::<CustomerError>);
    let mut pending = use_signal(|| None::<String>);
    let third = port.clone();
    let notify = on_switched.clone();
    let orgs_again = orgs;
    let mut pending_again = pending;
    let submit = use_resource(move || {
        let p = third.clone();
        let notify = notify.clone();
        async move {
            match intent.read().clone() {
                Some(want) => {
                    let outcome = p.switch_organization(&want.org_id, &want.key).await;
                    let current = intent.read().clone() == Some(want.clone());
                    if current && outcome.is_ok() {
                        pending_again.set(None);
                        let mut r = orgs_again;
                        r.restart();
                        notify.call(());
                        outcome.map(Some)
                    } else if current {
                        outcome.map(Some)
                    } else {
                        Ok(None)
                    }
                }
                None => Ok(None),
            }
        }
    });
    let pick_org = Callback::new(move |org_id: String| {
        pending.set(Some(org_id.clone()));
        match mint_key("org") {
            Some(key) => {
                local_error.set(None);
                intent.set(Some(OrgIntent { org_id, key }));
                let mut s = submit;
                s.restart();
            }
            None => {
                intent.set(None);
                local_error.set(Some(entropy_error()));
            }
        }
    });
    let retry_org = Callback::new(move |_: ()| {
        if intent.read().is_some() {
            let mut s = submit;
            s.restart();
        } else if let Some(org_id) = pending.read().clone() {
            pick_org.call(org_id);
        }
    });
    let refresh_org = Callback::new(move |_: ()| {
        intent.set(None);
        pending.set(None);
        local_error.set(None);
        let mut s = submit;
        s.restart();
        let mut r = orgs;
        r.restart();
    });
    let retry_list = Callback::new(move |_: ()| {
        let mut r = orgs;
        r.restart();
    });
    let got = orgs.read();
    let got_submit = submit.read();
    let view_now = org_view_for(
        (*got).as_ref(),
        intent.read().as_ref(),
        local_error.read().as_ref(),
        (*got_submit).as_ref(),
    );
    rsx! {
        section { class: "cus-card", aria_label: "Organization",
            h2 { class: "cus-h2", "Organization" }
            match view_now {
                OrgView::Wait => rsx! { p { class: "cus-muted", "Loading organizations…" } },
                OrgView::Fail(ref error) => fail_block(error, retry_list),
                OrgView::Ready { items, active_id } => rsx! {
                    if items.is_empty() {
                        p { class: "cus-muted", "No organization is available for this account." }
                    }
                    div { class: "cus-rows",
                        for org in items {
                            if active_id.as_ref() == Some(&org.id) {
                                button {
                                    key: "{org.id}",
                                    class: "cus-row cus-row-active",
                                    aria_pressed: "true",
                                    disabled: true,
                                    span {
                                        span { class: "cus-row-title", "{org.name}" }
                                        span { class: "cus-row-sub", "Current organization · {org.slug}" }
                                    }
                                }
                            } else {
                                button {
                                    key: "{org.id}",
                                    class: "cus-row",
                                    aria_pressed: "false",
                                    onclick: move |_| pick_org.call(org.id.clone()),
                                    span {
                                        span { class: "cus-row-title", "{org.name}" }
                                        span { class: "cus-row-sub", "{org.slug}" }
                                    }
                                    span { class: "cus-row-amount", "Switch" }
                                }
                            }
                        }
                    }
                },
                OrgView::Sending(_) => rsx! {
                    p { class: "cus-muted", role: "status", "Switching organization…" }
                    div { class: "cus-ack-actions",
                        button { class: "cus-btn", type: "button", disabled: true, "Switching…" }
                    }
                },
                OrgView::Switched(_) => rsx! {
                    div { role: "status",
                        p { class: "cus-empty-title", "Organization switched" }
                        p { class: "cus-muted", "Records now load from the new organization. Earlier selections and filters were cleared." }
                    }
                    div { class: "cus-ack-actions",
                        button {
                            class: "cus-btn cus-btn-ghost",
                            type: "button",
                            onclick: move |_| refresh_org.call(()),
                            "Browse organizations"
                        }
                    }
                },
                OrgView::Failed(ref error) => rsx! {
                    div { class: "cus-load-error",
                        p { class: "cus-error", role: "alert", "{error_line(error)}" }
                        div { class: "cus-ack-actions",
                            if retryable(error) {
                                button {
                                    class: "cus-btn cus-btn-ghost",
                                    type: "button",
                                    onclick: move |_| retry_org.call(()),
                                    "Try again"
                                }
                            }
                            if matches!(error, CustomerError::Conflict(_) | CustomerError::Invalid(_)) {
                                button {
                                    class: "cus-btn cus-btn-ghost",
                                    type: "button",
                                    onclick: move |_| refresh_org.call(()),
                                    "Refresh organizations"
                                }
                            }
                        }
                    }
                },
            }
        }
    }
}

#[derive(Clone)]
pub struct HomePorts {
    pub legal: Option<Arc<dyn LegalPortalPort>>,
    pub tickets: Option<Arc<dyn TicketPort>>,
    pub booking: Option<Arc<dyn BookingPort>>,
    pub forms: Option<Arc<dyn PublicFormPort>>,
    pub form_config: Option<PublicFormConfig>,
    pub portal_enroll: Option<Arc<dyn PortalEnrollPort>>,
}

impl HomePorts {
    pub fn none() -> Self {
        Self {
            legal: None,
            tickets: None,
            booking: None,
            forms: None,
            form_config: None,
            portal_enroll: None,
        }
    }

    pub fn with_legal(legal: Arc<dyn LegalPortalPort>) -> Self {
        Self {
            legal: Some(legal),
            tickets: None,
            booking: None,
            forms: None,
            form_config: None,
            portal_enroll: None,
        }
    }

    pub fn with_tickets(mut self, tickets: Arc<dyn TicketPort>) -> Self {
        self.tickets = Some(tickets);
        self
    }

    pub fn with_booking(mut self, booking: Arc<dyn BookingPort>) -> Self {
        self.booking = Some(booking);
        self
    }

    pub fn with_form(mut self, forms: Arc<dyn PublicFormPort>, config: PublicFormConfig) -> Self {
        self.forms = Some(forms);
        self.form_config = Some(config);
        self
    }

    pub fn with_portal_enroll(mut self, enroll: Arc<dyn PortalEnrollPort>) -> Self {
        self.portal_enroll = Some(enroll);
        self
    }
}

#[allow(non_snake_case)]
pub fn CustomerHome(port: Arc<dyn CustomerPort>, holding_slug: String) -> Element {
    home_body(port, HomePorts::none(), holding_slug)
}

#[allow(non_snake_case)]
pub fn CustomerHomeWithPorts(
    port: Arc<dyn CustomerPort>,
    ports: HomePorts,
    holding_slug: String,
) -> Element {
    home_body(port, ports, holding_slug)
}

fn home_body(port: Arc<dyn CustomerPort>, ports: HomePorts, holding_slug: String) -> Element {
    let legal = ports.legal.clone().or_else(|| port.legal_port());
    let tickets = ports.tickets.clone().or_else(|| port.ticket_port());
    let booking = ports.booking.clone().or_else(|| port.booking_port());
    let forms = ports.forms.clone().or_else(|| port.form_port());
    let form_config = ports.form_config.clone();
    let stamp = port.scope_stamp();
    let first = port.clone();
    let customers = use_resource(move || {
        let p = first.clone();
        async move {
            let org = p.active_organization();
            let outcome = p.list_customers(None).await;
            let outcome = if org_changed(&org, &p.active_organization()) {
                Err(stale_org_error())
            } else {
                outcome
            };
            (org, outcome)
        }
    });
    let second = port.clone();
    let docs = use_resource(move || {
        let p = second.clone();
        async move {
            let org = p.active_organization();
            let outcome = p.list_docs().await;
            let outcome = if org_changed(&org, &p.active_organization()) {
                Err(stale_org_error())
            } else {
                outcome
            };
            (org, outcome)
        }
    });
    let current_org = port.active_organization();
    let got_customers = customers.read();
    let fresh_customers = match (*got_customers).as_ref() {
        Some((seen_org, outcome)) if *seen_org == current_org => Some(outcome),
        _ => None,
    };
    let (cus_value, cus_caption) =
        tile(view(fresh_customers), |page: &CustomerPage| {
            (page.items.len(), page.next_cursor.is_some())
        });
    let got_docs = docs.read();
    let fresh_docs = match (*got_docs).as_ref() {
        Some((seen_org, outcome)) if *seen_org == current_org => Some(outcome),
        _ => None,
    };
    let (doc_value, doc_caption) = tile(view(fresh_docs), |page: &DocPage| {
        (page.items.len(), false)
    });
    let reset_org = Callback::new(move |_: ()| {
        let mut c = customers;
        c.restart();
        let mut d = docs;
        d.restart();
    });
    rsx! {
        div { class: "cus-root",
            style { "{CSS}" }
            {head("Customer home", &holding_slug)}
            {org_switcher(port.clone(), reset_org)}
            nav { class: "cus-nav", aria_label: "Customer portal sections",
                ul { class: "cus-nav-list",
                    li {
                        a { class: "cus-link", href: "/legal", "Shared legal documents" }
                    }
                    li {
                        a { class: "cus-link", href: "#customer-support-tickets", "Support tickets" }
                    }
                    li {
                        a { class: "cus-link", href: "#customer-booking", "Book a stay" }
                    }
                    li {
                        a { class: "cus-link", href: "#customer-public-form", "Contact form" }
                    }
                    li {
                        a { class: "cus-link", href: "#customer-activity", "Recent customer activity" }
                    }
                    li {
                        a { class: "cus-link", href: "#customer-duplicates", "Duplicate reviews" }
                    }
                    li {
                        a { class: "cus-link", href: "#customer-identity", "Identity changes" }
                    }
                    li {
                        a { class: "cus-link", href: "#customer-access", "Portal access" }
                    }
                }
            }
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
            section { id: "customer-legal", class: "cus-legal cus-home-section", aria_label: "Legal portal",
                h2 { class: "cus-h2", "Legal portal" }
                if let Some(legal) = legal.clone() {
                    div { key: "legal-{stamp}",
                        { LegalPortalHome(legal, holding_slug.clone()) }
                    }
                } else {
                    p { class: "cus-note", "Shared legal documents open in the legal portal for this workspace, signed in with your account." }
                }
            }
            section { id: "customer-support-tickets", class: "cus-home-section", aria_label: "Support tickets",
                h2 { class: "cus-h2", "Support tickets" }
                if let Some(tickets) = tickets.clone() {
                    div { key: "tickets-{stamp}",
                        { TicketList(tickets, holding_slug.clone()) }
                    }
                } else {
                    p { class: "cus-note", "Support tickets open here after you sign in for this workspace." }
                }
            }
            section { id: "customer-booking", class: "cus-home-section", aria_label: "Hotel booking",
                h2 { class: "cus-h2", "Book a stay" }
                if let Some(booking) = booking.clone() {
                    div { key: "booking-{stamp}",
                        { BookingPanel(booking, holding_slug.clone(), None) }
                    }
                } else {
                    p { class: "cus-note", "Online booking opens on the hotel site for this workspace; no sign-in is needed there." }
                }
            }
            section { id: "customer-public-form", class: "cus-home-section", aria_label: "Public contact form",
                h2 { class: "cus-h2", "Contact form" }
                if let (Some(forms), Some(config)) = (forms.clone(), form_config.clone()) {
                    div { key: "form-{stamp}:{holding_slug}:{config.form_id}",
                        { PublicCustomerForm(forms, config) }
                    }
                } else {
                    p { class: "cus-note", "The public contact form opens from its direct holding link; no sign-in is needed there." }
                }
            }
            section { id: "customer-activity", class: "cus-home-section", aria_label: "Recent customer activity",
                h2 { class: "cus-h2", "Recent customer activity" }
                div { key: "activity-{stamp}",
                    { CustomerActivity(port.clone(), holding_slug.clone()) }
                }
            }
            section { id: "customer-duplicates", class: "cus-home-section", aria_label: "Duplicate reviews",
                h2 { class: "cus-h2", "Duplicate reviews" }
                div { key: "duplicates-{stamp}",
                    { CustomerDuplicates(port.clone(), holding_slug.clone()) }
                }
            }
            section { id: "customer-identity", class: "cus-home-section", aria_label: "Identity changes",
                h2 { class: "cus-h2", "Identity changes" }
                div { key: "identity-{stamp}",
                    { CustomerIdentity(port.clone(), holding_slug.clone()) }
                }
            }
            section { id: "customer-access", class: "cus-home-section", aria_label: "Portal access",
                h2 { class: "cus-h2", "Portal access" }
                div { key: "access-{stamp}",
                    { CustomerAccess(port.clone(), holding_slug.clone()) }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CustomerRouteUnavailable() -> Element {
    rsx! {
        div { class: "cus-root",
            style { "{CSS}" }
            div { class: "cus-empty",
                p { class: "cus-empty-title", "This link is not available for this workspace." }
                p { class: "cus-muted", "Open the customer portal from your workspace sign-in, or use the link exactly as it was sent to you." }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CustomerPublicRoute(
    port: Arc<dyn CustomerPort>,
    ports: HomePorts,
    holding_slug: String,
    route: PublicRoute,
) -> Element {
    if !route.scoped_to(&holding_slug) {
        return CustomerRouteUnavailable();
    }
    let stamp = port.scope_stamp();
    match &route {
        PublicRoute::PublicForm {
            holding_slug: slug,
            form_id,
        } => {
            let forms = ports.forms.clone().or_else(|| port.form_port());
            let config = ports
                .form_config
                .clone()
                .filter(|config| config.holding_slug == *slug && config.form_id == *form_id);
            match (forms, config) {
                (Some(forms), Some(config)) => rsx! {
                    div { class: "cus-root",
                        style { "{CSS}" }
                        {head("Contact form", slug)}
                        section { class: "cus-home-section", aria_label: "Public contact form",
                            h2 { class: "cus-h2", "Contact form" }
                            div { key: "form-{stamp}:{slug}:{form_id}",
                                { PublicCustomerForm(forms, config) }
                            }
                        }
                    }
                },
                _ => CustomerRouteUnavailable(),
            }
        }
        PublicRoute::BookingCatalog { holding_slug: slug } => {
            booking_route(&port, &ports, slug, None, None, &stamp)
        }
        PublicRoute::BookingProperty {
            holding_slug: slug,
            property_id,
            attempt,
        } => booking_route(
            &port,
            &ports,
            slug,
            Some(property_id.clone()),
            attempt.as_ref().map(|token| token.as_str().to_owned()),
            &stamp,
        ),
        PublicRoute::BookingManage { holding_slug: slug } => {
            booking_route(&port, &ports, slug, None, None, &stamp)
        }
        PublicRoute::TicketList {
            holding_slug: slug,
            binding_id,
        } => {
            let tickets = ports.tickets.clone().or_else(|| port.ticket_port());
            let binding_key = binding_id.as_deref().unwrap_or("-");
            match tickets {
                Some(tickets) => rsx! {
                    div { class: "cus-root",
                        style { "{CSS}" }
                        {head("Support tickets", slug)}
                        section { class: "cus-home-section", aria_label: "Support tickets",
                            h2 { class: "cus-h2", "Support tickets" }
                            div { key: "tickets-{stamp}-{binding_key}",
                                if let Some(binding) = binding_id {
                                    { TicketRecord(tickets, slug.clone(), binding.clone()) }
                                } else {
                                    { TicketList(tickets, slug.clone()) }
                                }
                            }
                        }
                    }
                },
                None => rsx! {
                    div { class: "cus-root",
                        style { "{CSS}" }
                        {head("Support tickets", slug)}
                        p { class: "cus-note", "Support tickets open here after you sign in for this workspace." }
                    }
                },
            }
        }
        PublicRoute::LegalPortal {
            holding_slug: slug,
            share_id,
        } => {
            let legal = ports.legal.clone().or_else(|| port.legal_port());
            match legal {
                Some(legal) => {
                    let share_key = share_id.as_deref().unwrap_or("-");
                    rsx! {
                        div { class: "cus-root",
                            style { "{CSS}" }
                            {head("Legal portal", slug)}
                            section { id: "customer-legal", class: "cus-home-section", aria_label: "Legal portal",
                                h2 { class: "cus-h2", "Legal portal" }
                                div { key: "legal-{stamp}-{share_key}",
                                    { LegalPortalHomePreselected(legal, slug.clone(), share_id.clone()) }
                                }
                            }
                        }
                    }
                },
                None => CustomerRouteUnavailable(),
            }
        }
        PublicRoute::PortalEnroll { token } => {
            let enroll = ports.portal_enroll.clone().or_else(|| port.portal_enroll_port());
            match enroll {
                Some(enroll) => {
                    let token = token.as_ref().map_or_else(String::new, |t| t.as_str().to_owned());
                    rsx! {
                        div { class: "cus-root",
                            style { "{CSS}" }
                            {head("Customer portal enrolment", &holding_slug)}
                            section { class: "cus-home-section", aria_label: "Customer portal enrolment",
                                h2 { class: "cus-h2", "Customer portal enrolment" }
                                { PortalEnrollForm(enroll, token) }
                            }
                        }
                    }
                }
                None => CustomerRouteUnavailable(),
            }
        }
        PublicRoute::LegalEnroll { token } => {
            let legal = ports.legal.clone();
            match (legal, token) {
                (Some(legal), Some(token)) => {
                    let token = token.as_str().to_owned();
                    rsx! {
                        div { class: "cus-root",
                            style { "{CSS}" }
                            {head("Legal portal enrolment", &holding_slug)}
                            section { class: "cus-home-section", aria_label: "Legal portal enrolment",
                                h2 { class: "cus-h2", "Legal portal enrolment" }
                                { LegalEnrollForm(legal, token) }
                            }
                        }
                    }
                }
                (Some(_), None) => rsx! {
                    div { class: "cus-root",
                        style { "{CSS}" }
                        {head("Legal portal enrolment", &holding_slug)}
                        p { class: "cus-note", "Open this page from the invitation link sent to you to enrol." }
                    }
                },
                _ => CustomerRouteUnavailable(),
            }
        }
        PublicRoute::LegalContinue {
            holding_slug: slug,
            ..
        } => {
            let legal = ports.legal.clone().or_else(|| port.legal_port());
            let share = route.legal_share().map(str::to_owned);
            let share_key = share.as_deref().unwrap_or("-");
            match legal {
                Some(legal) => rsx! {
                    div { class: "cus-root",
                        style { "{CSS}" }
                        {head("Legal portal", slug)}
                        section { id: "customer-legal", class: "cus-home-section", aria_label: "Legal portal",
                            h2 { class: "cus-h2", "Legal portal" }
                            div { key: "legal-{stamp}-continue-{share_key}",
                                { LegalPortalHomePreselected(legal, slug.clone(), share) }
                            }
                        }
                    }
                },
                None => CustomerRouteUnavailable(),
            }
        }
    }
}

fn booking_route(
    port: &Arc<dyn CustomerPort>,
    ports: &HomePorts,
    slug: &str,
    property_id: Option<String>,
    attempt: Option<String>,
    stamp: &str,
) -> Element {
    let booking = ports.booking.clone().or_else(|| port.booking_port());
    match booking {
        Some(booking) => rsx! {
            div { class: "cus-root",
                style { "{CSS}" }
                {head("Book a stay", slug)}
                section { id: "customer-booking", class: "cus-home-section", aria_label: "Hotel booking",
                    h2 { class: "cus-h2", "Book a stay" }
                    div { key: "booking-{stamp}",
                        if let Some(attempt) = attempt {
                            { BookingPaymentRecord(booking, slug.to_owned(), attempt, property_id) }
                        } else {
                            { BookingPanel(booking, slug.to_owned(), property_id) }
                        }
                    }
                }
            }
        },
        None => rsx! {
            div { class: "cus-root",
                style { "{CSS}" }
                {head("Book a stay", slug)}
                p { class: "cus-note", "Online booking opens on the hotel site for this workspace; no sign-in is needed there." }
            }
        },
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
            let org = p.active_organization();
            let mut merged: Vec<Customer> = Vec::new();
            let mut cursor: Option<String> = None;
            let mut next_cursor: Option<String> = None;
            let mut more_error: Option<CustomerError> = None;
            let mut failed: Option<CustomerError> = None;
            for _ in 0..want.max(1) {
                match p.list_customers(cursor.as_deref()).await {
                    Ok(page) => {
                        if org_changed(&org, &p.active_organization()) {
                            failed = Some(stale_org_error());
                            break;
                        }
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
            (
                org,
                match failed {
                    Some(error) => Err(error),
                    None => Ok(CustomerLoad {
                        page: CustomerPage {
                            items: merged,
                            next_cursor,
                        },
                        more_error,
                    }),
                },
            )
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
                None => (
                    p.active_organization(),
                    None,
                    Ok(TimelineLoad {
                        detail: None,
                        more_error: None,
                    }),
                ),
                Some(id) => {
                    let want = *tl_pages.read();
                    let org = p.active_organization();
                    let mut merged: Option<TimelineDetail> = None;
                    let mut cursor: Option<String> = None;
                    let mut more_error: Option<CustomerError> = None;
                    let mut failed: Option<CustomerError> = None;
                    for _ in 0..want.max(1) {
                        match p.get_customer_page(&id, cursor.as_deref()).await {
                            Ok(Some(detail)) => {
                                if org_changed(&org, &p.active_organization()) {
                                    failed = Some(stale_org_error());
                                    break;
                                }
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
                            Ok(None) => {
                                if org_changed(&org, &p.active_organization()) {
                                    failed = Some(stale_org_error());
                                }
                                break;
                            }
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
                    (
                        org,
                        Some(id.clone()),
                        match failed {
                            Some(error) => Err(error),
                            None => Ok(TimelineLoad {
                                detail: merged,
                                more_error,
                            }),
                        },
                    )
                }
            }
        }
    });
    let got = list.read();
    let current_org = port.active_organization();
    let fresh_list = match (*got).as_ref() {
        Some((seen_org, outcome)) if *seen_org == current_org => Some(outcome),
        _ => None,
    };
    let (rows, list_error, dir_more_error, dir_next) = match view(fresh_list) {
        View::Ready(load) => (
            customer_rows(&load.page),
            None,
            load.more_error.clone(),
            load.page.next_cursor.clone(),
        ),
        View::Fail(error) => (Vec::new(), Some(error.clone()), None, None),
        View::Wait => (Vec::new(), None, None, None),
    };
    let waiting = fresh_list.is_none();
    let want = picked.read().clone();
    let current_source = tl_source.read().clone();
    let got_record = record.read();
    let fresh_record = match (*got_record).as_ref() {
        Some((seen_org, seen_id, outcome))
            if *seen_org == current_org && seen_id == &want =>
        {
            Some(outcome)
        }
        _ => None,
    };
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
    let reset_org = Callback::new(move |_: ()| {
        dir_pages.set(1);
        picked.set(None);
        tl_pages.set(1);
        tl_source.set(None);
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "cus-root",
            style { "{CSS}" }
            {head("Customers", &holding_slug)}
            {org_switcher(port.clone(), reset_org)}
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
                    match view(fresh_record) {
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
            let org = p.active_organization();
            if want.is_empty() {
                (
                    org,
                    want.clone(),
                    Ok(TimelineLoad {
                        detail: None,
                        more_error: None,
                    }),
                )
            } else {
                let want_pages = *tl_pages.read();
                let mut merged: Option<TimelineDetail> = None;
                let mut cursor: Option<String> = None;
                let mut more_error: Option<CustomerError> = None;
                let mut failed: Option<CustomerError> = None;
                for _ in 0..want_pages.max(1) {
                    match p.get_customer_page(&want, cursor.as_deref()).await {
                        Ok(Some(detail)) => {
                            if org_changed(&org, &p.active_organization()) {
                                failed = Some(stale_org_error());
                                break;
                            }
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
                        Ok(None) => {
                            if org_changed(&org, &p.active_organization()) {
                                failed = Some(stale_org_error());
                            }
                            break;
                        }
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
                (
                    org,
                    want.clone(),
                    match failed {
                        Some(error) => Err(error),
                        None => Ok(TimelineLoad {
                            detail: merged,
                            more_error,
                        }),
                    },
                )
            }
        }
    });
    let got = record.read();
    let fresh_record = match (*got).as_ref() {
        Some((seen_org, seen_id, outcome))
            if *seen_org == port.active_organization() && *seen_id == id =>
        {
            Some(outcome)
        }
        _ => None,
    };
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
    let reset_org = Callback::new(move |_: ()| {
        tl_pages.set(1);
        tl_source.set(None);
        let mut r = record;
        r.restart();
    });
    let stamp = port.scope_stamp();
    rsx! {
        div { class: "cus-root",
            style { "{CSS}" }
            {head("Customer", &holding_slug)}
            {org_switcher(port.clone(), reset_org)}
            section { class: "cus-card", aria_label: "Customer record",
                match view(fresh_record) {
                    View::Wait => rsx! { p { class: "cus-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(load) => timeline_section(load, current_source.as_deref(), pick_source, retry, load_more_tl),
                }
            }
            section { class: "cus-card", aria_label: "Contact notes",
                h2 { class: "cus-h2", "Contact notes" }
                div { key: "notes-{id}-{stamp}",
                    { CustomerNotes(port.clone(), id.clone()) }
                }
            }
            section { class: "cus-card", aria_label: "Identity changes",
                h2 { class: "cus-h2", "Identity changes" }
                div { key: "identity-{id}-{stamp}",
                    { CustomerIdentityFor(port.clone(), id.clone()) }
                }
            }
            section { class: "cus-card", aria_label: "Portal access",
                h2 { class: "cus-h2", "Portal access" }
                div { key: "access-{id}-{stamp}",
                    { CustomerAccessFor(port.clone(), id.clone()) }
                }
            }
            section { class: "cus-card", aria_label: "Duplicate reviews",
                h2 { class: "cus-h2", "Duplicate reviews" }
                div { key: "duplicates-{id}-{stamp}",
                    { CustomerDuplicatesFor(port.clone(), id.clone()) }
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
        async move {
            let org = p.active_organization();
            let outcome = p.list_docs().await;
            let outcome = if org_changed(&org, &p.active_organization()) {
                Err(stale_org_error())
            } else {
                outcome
            };
            (org, outcome)
        }
    });
    let mut picked = use_signal(|| None::<String>);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => {
                    let org = p.active_organization();
                    let outcome = p.get_doc(&id).await;
                    let outcome = if org_changed(&org, &p.active_organization()) {
                        Err(stale_org_error())
                    } else {
                        outcome
                    };
                    (org, Some(id), outcome)
                }
                None => (p.active_organization(), None, Ok(None)),
            }
        }
    });
    let mut ack_intent = use_signal(|| None::<AckIntent>);
    let mut ack_local = use_signal(|| None::<CustomerError>);
    let mut support_intent = use_signal(|| None::<SupportIntent>);
    let mut support_local = use_signal(|| None::<CustomerError>);
    let mut support_note = use_signal(String::new);
    let mut evidence_intent = use_signal(|| None::<EvidenceIntent>);
    let mut support_sets = use_signal(Vec::<String>::new);
    let evidence_port = port.clone();
    let evidence_list = use_resource(move || {
        let p = evidence_port.clone();
        async move {
            match evidence_intent.read().clone() {
                Some(intent) => {
                    let org = p.active_organization();
                    let outcome = p.list_support_evidence(&intent.doc).await.map(Some);
                    if org_changed(&org, &p.active_organization()) {
                        Err(stale_org_error())
                    } else {
                        outcome
                    }
                }
                None => Ok(None),
            }
        }
    });
    let support_port = port.clone();
    let support_submit = use_resource(move || {
        let p = support_port.clone();
        async move {
            match support_intent.read().clone() {
                Some(intent) => {
                    let org = p.active_organization();
                    let outcome = p
                        .request_support_evidence(&intent.doc, &intent.note, &intent.sets, &intent.key)
                        .await
                        .map(Some);
                    if org_changed(&org, &p.active_organization()) {
                        Err(stale_org_error())
                    } else {
                        outcome
                    }
                }
                None => Ok(None),
            }
        }
    });
    let third = port.clone();
    let ack_submit = use_resource(move || {
        let p = third.clone();
        async move {
            match ack_intent.read().clone() {
                Some(intent) => {
                    let org = p.active_organization();
                    let outcome = p
                        .acknowledge_delivery(&intent.doc, &intent.key)
                        .await
                        .map(Some);
                    if org_changed(&org, &p.active_organization()) {
                        Err(stale_org_error())
                    } else {
                        outcome
                    }
                }
                None => Ok(None),
            }
        }
    });
    let mut quick_intent = use_signal(|| None::<QuickIntent>);
    let mut quick_local = use_signal(|| None::<CustomerError>);
    let mut quick_selected = use_signal(|| None::<Vec<String>>);
    let quick_port = port.clone();
    let quick_list = use_resource(move || {
        let p = quick_port.clone();
        async move {
            let org = p.active_organization();
            let outcome = p.list_quick_access().await;
            let outcome = if org_changed(&org, &p.active_organization()) {
                Err(stale_org_error())
            } else {
                outcome
            };
            (org, outcome)
        }
    });
    let quick_save_port = port.clone();
    let quick_list_again = quick_list;
    let mut quick_selected_again = quick_selected;
    let quick_submit = use_resource(move || {
        let p = quick_save_port.clone();
        async move {
            match quick_intent.read().clone() {
                Some(intent) => {
                    let org = p.active_organization();
                    let raw = p
                        .save_quick_access(&intent.pins, intent.expected_version, &intent.key)
                        .await;
                    let current = quick_intent.read().clone() == Some(intent.clone());
                    if current && raw.is_ok() {
                        quick_selected_again.set(None);
                        let mut r = quick_list_again;
                        r.restart();
                    }
                    if org_changed(&org, &p.active_organization()) {
                        Err(stale_org_error())
                    } else if current {
                        raw.map(Some)
                    } else {
                        Ok(None)
                    }
                }
                None => Ok(None),
            }
        }
    });
    let got = list.read();
    let current_org = port.active_organization();
    let fresh_list = match (*got).as_ref() {
        Some((seen_org, outcome)) if *seen_org == current_org => Some(outcome),
        _ => None,
    };
    let (rows, list_error, doc_items) = match view(fresh_list) {
        View::Ready(page) => (doc_rows(page), None, page.items.clone()),
        View::Fail(error) => (Vec::new(), Some(error.clone()), Vec::new()),
        View::Wait => (Vec::new(), None, Vec::new()),
    };
    let waiting = fresh_list.is_none();
    let want = picked.read().clone();
    let got_record = record.read();
    let fresh_record = match (*got_record).as_ref() {
        Some((seen_org, seen_id, outcome))
            if *seen_org == current_org && seen_id == &want =>
        {
            Some(outcome)
        }
        _ => None,
    };
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let retry_quick_list = Callback::new(move |_: ()| {
        let mut r = quick_list;
        r.restart();
    });
    let refresh_quick = Callback::new(move |_: ()| {
        quick_intent.set(None);
        quick_local.set(None);
        quick_selected.set(None);
        let mut s = quick_submit;
        s.restart();
        let mut r = quick_list;
        r.restart();
    });
    let save_org_port = port.clone();
    let save_quick_now = Callback::new(move |_: ()| {
        let loaded = {
            let got_list = quick_list.read();
            match (*got_list).as_ref() {
                Some((seen_org, Ok(loaded)))
                    if *seen_org == save_org_port.active_organization() =>
                {
                    loaded.clone()
                }
                _ => return,
            }
        };
        let selected = quick_selected
            .read()
            .clone()
            .unwrap_or_else(|| loaded.pinned_ids.clone());
        match quick_key() {
            Some(key) => {
                quick_local.set(None);
                quick_intent.set(Some(QuickIntent {
                    pins: selected,
                    expected_version: loaded.version,
                    key,
                }));
                let mut s = quick_submit;
                s.restart();
            }
            None => quick_local.set(Some(entropy_error())),
        }
    });
    let retry_quick = Callback::new(move |_: ()| {
        if quick_intent.read().is_some() {
            let mut s = quick_submit;
            s.restart();
        } else {
            save_quick_now.call(());
        }
    });
    let toggle_org_port = port.clone();
    let toggle_quick = Callback::new(move |pin_id: String| {
        let loaded = {
            let got_list = quick_list.read();
            match (*got_list).as_ref() {
                Some((seen_org, Ok(loaded)))
                    if *seen_org == toggle_org_port.active_organization() =>
                {
                    loaded.clone()
                }
                _ => return,
            }
        };
        let outcome_pins = {
            let got_submit = quick_submit.read();
            match (quick_intent.read().clone(), (*got_submit).as_ref()) {
                (Some(intent), Some(Ok(Some(out)))) if out.pinned_ids == intent.pins => {
                    Some(out.pinned_ids.clone())
                }
                _ => None,
            }
        };
        let effective = quick_selected
            .read()
            .clone()
            .unwrap_or_else(|| outcome_pins.unwrap_or_else(|| loaded.pinned_ids.clone()));
        quick_intent.set(None);
        quick_local.set(None);
        let mut s = quick_submit;
        s.restart();
        quick_selected.set(Some(toggle_pin(&effective, &pin_id)));
    });
    let ack_refresh = Callback::new(move |_: ()| {
        ack_intent.set(None);
        ack_local.set(None);
        support_intent.set(None);
        support_local.set(None);
        support_note.set(String::new());
        support_sets.set(Vec::new());
        evidence_intent.set(None);
        let mut a = ack_submit;
        a.restart();
        let mut sup = support_submit;
        sup.restart();
        let mut ev = evidence_list;
        ev.restart();
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
    });
    let reset_org = Callback::new(move |_: ()| {
        picked.set(None);
        ack_intent.set(None);
        ack_local.set(None);
        support_intent.set(None);
        support_local.set(None);
        support_note.set(String::new());
        support_sets.set(Vec::new());
        evidence_intent.set(None);
        quick_intent.set(None);
        quick_local.set(None);
        quick_selected.set(None);
        let mut qs = quick_submit;
        qs.restart();
        let mut ql = quick_list;
        ql.restart();
        let mut a = ack_submit;
        a.restart();
        let mut sup = support_submit;
        sup.restart();
        let mut ev = evidence_list;
        ev.restart();
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
    });
    let got_ack = ack_submit.read();
    let got_support = support_submit.read();
    let got_evidence = evidence_list.read();
    let quick_got = quick_list.read();
    let fresh_quick = match (*quick_got).as_ref() {
        Some((seen_org, outcome)) if *seen_org == current_org => Some(outcome),
        _ => None,
    };
    let quick_got_submit = quick_submit.read();
    rsx! {
        div { class: "cus-root",
            style { "{CSS}" }
            {head("Portal documents", &holding_slug)}
            {org_switcher(port.clone(), reset_org)}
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
                                ack_local.set(None);
                                support_intent.set(None);
                                support_local.set(None);
                                support_note.set(String::new());
                                support_sets.set(Vec::new());
                                evidence_intent.set(None);
                                let mut s = ack_submit;
                                s.restart();
                                let mut sup = support_submit;
                                sup.restart();
                                let mut ev = evidence_list;
                                ev.restart();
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
            section { class: "cus-card", aria_label: "Quick access",
                h2 { class: "cus-h2", "Quick access" }
                match view(fresh_quick) {
                    View::Wait => rsx! { p { class: "cus-muted", "Loading quick access…" } },
                    View::Fail(error) => fail_block(error, retry_quick_list),
                    View::Ready(loaded) => {
                        let loaded = loaded.clone();
                        let state = quick_view_for(
                            quick_intent.read().as_ref(),
                            quick_local.read().as_ref(),
                            (*quick_got_submit).as_ref(),
                        );
                        let outcome_pins = match (
                            quick_intent.read().clone(),
                            (*quick_got_submit).as_ref(),
                        ) {
                            (Some(intent), Some(Ok(Some(out)))) if out.pinned_ids == intent.pins => {
                                Some(out.pinned_ids.clone())
                            }
                            _ => None,
                        };
                        let base_pins = outcome_pins
                            .clone()
                            .unwrap_or_else(|| loaded.pinned_ids.clone());
                        let selected = quick_selected
                            .read()
                            .clone()
                            .unwrap_or_else(|| base_pins.clone());
                        let sending = matches!(state, QuickView::Sending);
                        let mut check_rows: Vec<(String, String, bool, bool)> = doc_items
                            .iter()
                            .map(|doc| {
                                let pin = pin_id_of(doc);
                                let checked = selected.contains(&pin);
                                let disabled =
                                    sending || (!checked && selected.len() >= MAX_PINS);
                                (pin, doc.number.clone(), checked, disabled)
                            })
                            .collect();
                        for pin in &base_pins {
                            if !doc_items.iter().any(|doc| pin_id_of(doc) == *pin) {
                                check_rows.push((
                                    pin.clone(),
                                    pin.clone(),
                                    selected.contains(pin),
                                    sending,
                                ));
                            }
                        }
                        let dirty = pins_dirty(&base_pins, &selected);
                        quick_block(
                            check_rows,
                            &state,
                            dirty,
                            toggle_quick,
                            save_quick_now,
                            retry_quick,
                            refresh_quick,
                        )
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "cus-card", aria_label: "Document record",
                    h2 { class: "cus-h2", "Document {id}" }
                    match view(fresh_record) {
                        View::Wait => rsx! { p { class: "cus-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(doc)) => {
                            let ack_doc = doc.clone();
                            let on_ack = Callback::new(move |_: ()| {
                                match acknowledge_key() {
                                    Some(key) => {
                                        ack_local.set(None);
                                        ack_intent.set(Some(AckIntent {
                                            doc: ack_doc.clone(),
                                            key,
                                        }));
                                        let mut s = ack_submit;
                                        s.restart();
                                    }
                                    None => ack_local.set(Some(entropy_error())),
                                }
                            });
                            let retry_doc = doc.clone();
                            let on_retry_ack = Callback::new(move |_: ()| {
                                if ack_intent.read().is_some() {
                                    let mut s = ack_submit;
                                    s.restart();
                                } else {
                                    match acknowledge_key() {
                                        Some(key) => {
                                            ack_local.set(None);
                                            ack_intent.set(Some(AckIntent {
                                                doc: retry_doc.clone(),
                                                key,
                                            }));
                                            let mut s = ack_submit;
                                            s.restart();
                                        }
                                        None => ack_local.set(Some(entropy_error())),
                                    }
                                }
                            });
                            let support_doc = doc.clone();
                            let on_support_note = Callback::new(move |text: String| {
                                support_note.set(text);
                                support_local.set(None);
                            });
                            let evidence_doc = doc.clone();
                            let on_load_evidence = Callback::new(move |_: ()| {
                                evidence_intent.set(Some(EvidenceIntent {
                                    doc: evidence_doc.clone(),
                                }));
                                let mut e = evidence_list;
                                e.restart();
                            });
                            let on_toggle_set = Callback::new(move |id: String| {
                                let current = support_sets.read().clone();
                                support_sets.set(toggle_set(&current, &id));
                            });
                            let on_support = Callback::new(move |_: ()| {
                                let text = support_note.read().clone();
                                match support_note_error(&text) {
                                    Some(message) => support_local.set(Some(CustomerError::Invalid(message))),
                                    None => match support_key() {
                                        Some(key) => {
                                            support_local.set(None);
                                            support_intent.set(Some(SupportIntent {
                                                doc: support_doc.clone(),
                                                note: text.trim().to_owned(),
                                                sets: support_sets.read().clone(),
                                                key,
                                            }));
                                            let mut s = support_submit;
                                            s.restart();
                                        }
                                        None => support_local.set(Some(entropy_error())),
                                    },
                                }
                            });
                            let retry_support_doc = doc.clone();
                            let on_retry_support = Callback::new(move |_: ()| {
                                if support_intent.read().is_some() {
                                    let mut s = support_submit;
                                    s.restart();
                                } else {
                                    let text = support_note.read().clone();
                                    match support_note_error(&text) {
                                        Some(message) => support_local.set(Some(CustomerError::Invalid(message))),
                                        None => match support_key() {
                                            Some(key) => {
                                                support_local.set(None);
                                                support_intent.set(Some(SupportIntent {
                                                    doc: retry_support_doc.clone(),
                                                    note: text.trim().to_owned(),
                                                    sets: support_sets.read().clone(),
                                                    key,
                                                }));
                                                let mut s = support_submit;
                                                s.restart();
                                            }
                                            None => support_local.set(Some(entropy_error())),
                                        },
                                    }
                                }
                            });
                            let support_intent_now = support_intent.read().clone();
                            let support_view_now = if support_intent_now.is_none() {
                                match support_local.read().as_ref() {
                                    Some(error) => SupportView::Failed(error.clone()),
                                    None => support_view_for(doc, None, (*got_support).as_ref()),
                                }
                            } else {
                                support_view_for(doc, support_intent_now.as_ref(), (*got_support).as_ref())
                            };
                            let support_note_now = support_note.read().clone();
                            let evidence_intent_now = evidence_intent.read().clone();
                            let evidence_view_now = evidence_view_for(
                                doc,
                                evidence_intent_now.as_ref(),
                                (*got_evidence).as_ref(),
                            );
                            let support_sets_now = support_sets.read().clone();
                            let intent_now = ack_intent.read().clone();
                            let view_now = if intent_now.is_none() {
                                match ack_local.read().as_ref() {
                                    Some(error) => AckView::Failed(error.clone()),
                                    None => ack_view_for(doc, None, (*got_ack).as_ref()),
                                }
                            } else {
                                ack_view_for(doc, intent_now.as_ref(), (*got_ack).as_ref())
                            };
                            doc_detail(doc, &view_now, on_ack, on_retry_ack, ack_refresh, &support_view_now, &support_note_now, on_support_note, on_support, on_retry_support, &evidence_view_now, &support_sets_now, on_load_evidence, on_toggle_set, port.clone(), Callback::new(move |_: ()| {
                                support_sets.set(Vec::new());
                                if evidence_intent.read().is_some() {
                                    let mut e = evidence_list;
                                    e.restart();
                                }
                            }))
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
            let org = p.active_organization();
            if want.is_empty() {
                (org, want.clone(), Ok(None))
            } else {
                let outcome = p.get_doc(&want).await;
                let outcome = if org_changed(&org, &p.active_organization()) {
                    Err(stale_org_error())
                } else {
                    outcome
                };
                (org, want.clone(), outcome)
            }
        }
    });
    let mut ack_intent = use_signal(|| None::<AckIntent>);
    let mut ack_local = use_signal(|| None::<CustomerError>);
    let mut support_intent = use_signal(|| None::<SupportIntent>);
    let mut support_local = use_signal(|| None::<CustomerError>);
    let mut support_note = use_signal(String::new);
    let mut evidence_intent = use_signal(|| None::<EvidenceIntent>);
    let mut support_sets = use_signal(Vec::<String>::new);
    let evidence_port = port.clone();
    let evidence_list = use_resource(move || {
        let p = evidence_port.clone();
        async move {
            match evidence_intent.read().clone() {
                Some(intent) => {
                    let org = p.active_organization();
                    let outcome = p.list_support_evidence(&intent.doc).await.map(Some);
                    if org_changed(&org, &p.active_organization()) {
                        Err(stale_org_error())
                    } else {
                        outcome
                    }
                }
                None => Ok(None),
            }
        }
    });
    let support_port = port.clone();
    let support_submit = use_resource(move || {
        let p = support_port.clone();
        async move {
            match support_intent.read().clone() {
                Some(intent) => {
                    let org = p.active_organization();
                    let outcome = p
                        .request_support_evidence(&intent.doc, &intent.note, &intent.sets, &intent.key)
                        .await
                        .map(Some);
                    if org_changed(&org, &p.active_organization()) {
                        Err(stale_org_error())
                    } else {
                        outcome
                    }
                }
                None => Ok(None),
            }
        }
    });
    let second = port.clone();
    let ack_submit = use_resource(move || {
        let p = second.clone();
        async move {
            match ack_intent.read().clone() {
                Some(intent) => {
                    let org = p.active_organization();
                    let outcome = p
                        .acknowledge_delivery(&intent.doc, &intent.key)
                        .await
                        .map(Some);
                    if org_changed(&org, &p.active_organization()) {
                        Err(stale_org_error())
                    } else {
                        outcome
                    }
                }
                None => Ok(None),
            }
        }
    });
    let got = record.read();
    let fresh_record = match (*got).as_ref() {
        Some((seen_org, seen_id, outcome))
            if *seen_org == port.active_organization() && *seen_id == id =>
        {
            Some(outcome)
        }
        _ => None,
    };
    let got_ack = ack_submit.read();
    let got_support = support_submit.read();
    let got_evidence = evidence_list.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let ack_refresh = Callback::new(move |_: ()| {
        ack_intent.set(None);
        ack_local.set(None);
        support_intent.set(None);
        support_local.set(None);
        support_note.set(String::new());
        support_sets.set(Vec::new());
        evidence_intent.set(None);
        let mut a = ack_submit;
        a.restart();
        let mut sup = support_submit;
        sup.restart();
        let mut ev = evidence_list;
        ev.restart();
        let mut r = record;
        r.restart();
    });
    let reset_org = Callback::new(move |_: ()| {
        ack_intent.set(None);
        ack_local.set(None);
        support_intent.set(None);
        support_local.set(None);
        support_note.set(String::new());
        support_sets.set(Vec::new());
        evidence_intent.set(None);
        let mut a = ack_submit;
        a.restart();
        let mut sup = support_submit;
        sup.restart();
        let mut ev = evidence_list;
        ev.restart();
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "cus-root",
            style { "{CSS}" }
            {head("Document", &holding_slug)}
            {org_switcher(port.clone(), reset_org)}
            section { class: "cus-card", aria_label: "Document record",
                match view(fresh_record) {
                    View::Wait => rsx! { p { class: "cus-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(doc)) => {
                            let ack_doc = doc.clone();
                            let on_ack = Callback::new(move |_: ()| {
                                match acknowledge_key() {
                                    Some(key) => {
                                        ack_local.set(None);
                                        ack_intent.set(Some(AckIntent {
                                            doc: ack_doc.clone(),
                                            key,
                                        }));
                                        let mut s = ack_submit;
                                        s.restart();
                                    }
                                    None => ack_local.set(Some(entropy_error())),
                                }
                            });
                            let retry_doc = doc.clone();
                            let on_retry_ack = Callback::new(move |_: ()| {
                                if ack_intent.read().is_some() {
                                    let mut s = ack_submit;
                                    s.restart();
                                } else {
                                    match acknowledge_key() {
                                        Some(key) => {
                                            ack_local.set(None);
                                            ack_intent.set(Some(AckIntent {
                                                doc: retry_doc.clone(),
                                                key,
                                            }));
                                            let mut s = ack_submit;
                                            s.restart();
                                        }
                                        None => ack_local.set(Some(entropy_error())),
                                    }
                                }
                            });
                            let support_doc = doc.clone();
                            let on_support_note = Callback::new(move |text: String| {
                                support_note.set(text);
                                support_local.set(None);
                            });
                            let evidence_doc = doc.clone();
                            let on_load_evidence = Callback::new(move |_: ()| {
                                evidence_intent.set(Some(EvidenceIntent {
                                    doc: evidence_doc.clone(),
                                }));
                                let mut e = evidence_list;
                                e.restart();
                            });
                            let on_toggle_set = Callback::new(move |id: String| {
                                let current = support_sets.read().clone();
                                support_sets.set(toggle_set(&current, &id));
                            });
                            let on_support = Callback::new(move |_: ()| {
                                let text = support_note.read().clone();
                                match support_note_error(&text) {
                                    Some(message) => support_local.set(Some(CustomerError::Invalid(message))),
                                    None => match support_key() {
                                        Some(key) => {
                                            support_local.set(None);
                                            support_intent.set(Some(SupportIntent {
                                                doc: support_doc.clone(),
                                                note: text.trim().to_owned(),
                                                sets: support_sets.read().clone(),
                                                key,
                                            }));
                                            let mut s = support_submit;
                                            s.restart();
                                        }
                                        None => support_local.set(Some(entropy_error())),
                                    },
                                }
                            });
                            let retry_support_doc = doc.clone();
                            let on_retry_support = Callback::new(move |_: ()| {
                                if support_intent.read().is_some() {
                                    let mut s = support_submit;
                                    s.restart();
                                } else {
                                    let text = support_note.read().clone();
                                    match support_note_error(&text) {
                                        Some(message) => support_local.set(Some(CustomerError::Invalid(message))),
                                        None => match support_key() {
                                            Some(key) => {
                                                support_local.set(None);
                                                support_intent.set(Some(SupportIntent {
                                                    doc: retry_support_doc.clone(),
                                                    note: text.trim().to_owned(),
                                                    sets: support_sets.read().clone(),
                                                    key,
                                                }));
                                                let mut s = support_submit;
                                                s.restart();
                                            }
                                            None => support_local.set(Some(entropy_error())),
                                        },
                                    }
                                }
                            });
                            let support_intent_now = support_intent.read().clone();
                            let support_view_now = if support_intent_now.is_none() {
                                match support_local.read().as_ref() {
                                    Some(error) => SupportView::Failed(error.clone()),
                                    None => support_view_for(doc, None, (*got_support).as_ref()),
                                }
                            } else {
                                support_view_for(doc, support_intent_now.as_ref(), (*got_support).as_ref())
                            };
                            let support_note_now = support_note.read().clone();
                            let evidence_intent_now = evidence_intent.read().clone();
                            let evidence_view_now = evidence_view_for(
                                doc,
                                evidence_intent_now.as_ref(),
                                (*got_evidence).as_ref(),
                            );
                            let support_sets_now = support_sets.read().clone();
                            let intent_now = ack_intent.read().clone();
                            let view_now = if intent_now.is_none() {
                                match ack_local.read().as_ref() {
                                    Some(error) => AckView::Failed(error.clone()),
                                    None => ack_view_for(doc, None, (*got_ack).as_ref()),
                                }
                            } else {
                                ack_view_for(doc, intent_now.as_ref(), (*got_ack).as_ref())
                            };
                            doc_detail(doc, &view_now, on_ack, on_retry_ack, ack_refresh, &support_view_now, &support_note_now, on_support_note, on_support, on_retry_support, &evidence_view_now, &support_sets_now, on_load_evidence, on_toggle_set, port.clone(), Callback::new(move |_: ()| {
                                support_sets.set(Vec::new());
                                if evidence_intent.read().is_some() {
                                    let mut e = evidence_list;
                                    e.restart();
                                }
                            }))
                        },
                    View::Ready(None) => not_found("Document not found"),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};

    use super::*;
    use crate::access::{AccessRow, AccessSource, AccessWorkspace};
    use crate::identity::{IdAddress, IdCustomer, IdRow, IdSnapshot, IdWorkspace};
    use crate::port::Fut;
    use crate::tickets::{Ticket, TicketAck, TicketFut, TicketProjection, TicketResponse};

    struct StubCustomer;

    impl CustomerPort for StubCustomer {
        fn list_customers<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, CustomerPage> {
            Box::pin(async move {
                Ok(CustomerPage {
                    items: Vec::new(),
                    next_cursor: None,
                })
            })
        }

        fn get_customer<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<TimelinePage>> {
            Box::pin(async move { Ok(None) })
        }

        fn get_customer_page<'a>(
            &'a self,
            _id: &'a str,
            _cursor: Option<&'a str>,
        ) -> Fut<'a, Option<TimelineDetail>> {
            Box::pin(async move { Ok(None) })
        }

        fn list_docs<'a>(&'a self) -> Fut<'a, DocPage> {
            Box::pin(async move {
                Ok(DocPage {
                    items: Vec::new(),
                })
            })
        }

        fn get_doc<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Doc>> {
            Box::pin(async move { Ok(None) })
        }
    }

    struct StubTickets;

    impl TicketPort for StubTickets {
        fn list_tickets<'a>(&'a self) -> TicketFut<'a, TicketProjection> {
            Box::pin(async move {
                Ok(TicketProjection {
                    schema_available: true,
                    context_key: "ctx".to_owned(),
                    items: vec![Ticket {
                        id: "bind-1".to_owned(),
                        ticket_id: "T-100".to_owned(),
                        subject: "Delivery question".to_owned(),
                        summary: "Where is my parcel?".to_owned(),
                        customer_name: "Ada Lovelace".to_owned(),
                        version: 2,
                        expires_at: 1800000000000,
                        response: Some(TicketResponse {
                            id: "resp-1".to_owned(),
                            version: 3,
                            message: "We replaced the damaged part.".to_owned(),
                            published_at: 1700000000000,
                        }),
                        acknowledged_at: None,
                        shared_files: Vec::new(),
                    }],
                })
            })
        }

        fn acknowledge<'a>(
            &'a self,
            _ticket: &'a Ticket,
            _note: &'a str,
            _key: &'a str,
        ) -> TicketFut<'a, TicketAck> {
            Box::pin(async move {
                Err(CustomerError::Unavailable("unused".to_owned()))
            })
        }
    }

    #[derive(Clone)]
    struct PortWrap(Arc<dyn CustomerPort>);

    impl PartialEq for PortWrap {
        fn eq(&self, other: &Self) -> bool {
            Arc::ptr_eq(&self.0, &other.0)
        }
    }

    #[derive(Clone)]
    struct TicketWrap(Arc<dyn TicketPort>);

    impl PartialEq for TicketWrap {
        fn eq(&self, other: &Self) -> bool {
            Arc::ptr_eq(&self.0, &other.0)
        }
    }

    #[derive(Clone, PartialEq, Props)]
    struct TicketRouteProps {
        port: PortWrap,
        tickets: TicketWrap,
        route: PublicRoute,
    }

    fn ticket_route_root(props: TicketRouteProps) -> Element {
        CustomerPublicRoute(
            props.port.0,
            HomePorts::none().with_tickets(props.tickets.0),
            "acme".to_owned(),
            props.route,
        )
    }

    fn collect(texts: &mut Vec<String>, mutations: &Mutations) {
        for edit in &mutations.edits {
            match edit {
                Mutation::CreateText { value } | Mutation::SetText { value } => {
                    texts.push(value.clone());
                }
                Mutation::SetAttribute {
                    value: AttributeValue::Text(value),
                    ..
                } => texts.push(value.clone()),
                _ => {}
            }
        }
    }

    fn ticket_texts(route: PublicRoute) -> Vec<String> {
        let mut dom = VirtualDom::new_with_props(
            ticket_route_root,
            TicketRouteProps {
                port: PortWrap(Arc::new(StubCustomer)),
                tickets: TicketWrap(Arc::new(StubTickets)),
                route,
            },
        );
        let mut texts = Vec::new();
        collect(&mut texts, &dom.rebuild_to_vec());
        for _ in 0..48 {
            dom.process_events();
            let mutations = dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            collect(&mut texts, &mutations);
            if done {
                break;
            }
        }
        texts
    }

    fn has(texts: &[String], needle: &str) -> bool {
        texts.iter().any(|text| text.contains(needle))
    }

    fn id_snapshot(name: &str) -> IdSnapshot {
        IdSnapshot {
            name: name.to_owned(),
            tax_registration: Some("010555".to_owned()),
            phone: None,
            address: Some(IdAddress {
                line1: "1 River Rd".to_owned(),
                line2: None,
                city: "Bangkok".to_owned(),
                region: None,
                postal_code: "10110".to_owned(),
                country_code: "TH".to_owned(),
            }),
            notification_email: Some("ops@acme.example".to_owned()),
            notification_consent: "granted".to_owned(),
        }
    }

    struct StubHomeCustomer;

    impl CustomerPort for StubHomeCustomer {
        fn list_customers<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, CustomerPage> {
            Box::pin(async move {
                Ok(CustomerPage {
                    items: Vec::new(),
                    next_cursor: None,
                })
            })
        }

        fn get_customer<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<TimelinePage>> {
            Box::pin(async move { Ok(None) })
        }

        fn get_customer_page<'a>(
            &'a self,
            _id: &'a str,
            _cursor: Option<&'a str>,
        ) -> Fut<'a, Option<TimelineDetail>> {
            Box::pin(async move { Ok(None) })
        }

        fn list_docs<'a>(&'a self) -> Fut<'a, DocPage> {
            Box::pin(async move {
                Ok(DocPage {
                    items: Vec::new(),
                })
            })
        }

        fn get_doc<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Doc>> {
            Box::pin(async move { Ok(None) })
        }

        fn list_identity<'a>(&'a self) -> Fut<'a, IdWorkspace> {
            Box::pin(async move {
                Ok(IdWorkspace {
                    rows: vec![IdRow {
                        id: "chg-1".to_owned(),
                        company_id: "co-1".to_owned(),
                        customer_id: "c1".to_owned(),
                        customer_name: "Acme Identity".to_owned(),
                        customer_code: "ACM-1".to_owned(),
                        current_customer_version: 5,
                        expected_customer_version: 5,
                        previous: id_snapshot("Acme"),
                        proposed: id_snapshot("Acme New"),
                        status: "pending".to_owned(),
                        evidence: "Registered name changed at the registry".to_owned(),
                        created_by: "u-requester".to_owned(),
                        reviewed_by: None,
                        version: 1,
                        created_at: 1_700_000_000_000,
                        updated_at: 1_700_000_000_000,
                        actor_eligible: true,
                        can_review: true,
                        can_resubmit: false,
                    }],
                    customers: vec![IdCustomer {
                        id: "c1".to_owned(),
                        name: "Acme Identity".to_owned(),
                        code: "ACM-1".to_owned(),
                        tax_registration: Some("010555".to_owned()),
                        phone: None,
                        address: None,
                        version: 5,
                    }],
                    can_create: true,
                })
            })
        }

        fn list_access<'a>(&'a self) -> Fut<'a, AccessWorkspace> {
            Box::pin(async move {
                Ok(AccessWorkspace {
                    rows: vec![AccessRow {
                        id: "bind-1".to_owned(),
                        company_id: "co-1".to_owned(),
                        order_id: "ord-1".to_owned(),
                        customer_id: "c1".to_owned(),
                        email: "ops@acme.example".to_owned(),
                        expires_at: 1_800_000_000_000,
                        status: "pending".to_owned(),
                        reason: "Portal billing documents".to_owned(),
                        created_by: "u-requester".to_owned(),
                        approved_by: None,
                        reviewed_at: None,
                        version: 1,
                        created_at: 1_700_000_000_000,
                        updated_at: 1_700_000_000_000,
                        number: "ORD-9".to_owned(),
                        order_state: "open".to_owned(),
                        branch_id: None,
                        department_id: None,
                        reviewers: 0,
                        can_review: false,
                        can_reject: false,
                        can_revoke: false,
                        can_invite: false,
                    }],
                    sources: vec![AccessSource {
                        id: "ord-1".to_owned(),
                        number: "ORD-9".to_owned(),
                        name: "Acme Identity".to_owned(),
                        version: 3,
                    }],
                    can_create: false,
                })
            })
        }
    }

    #[derive(Clone, PartialEq, Props)]
    struct HomeProps {
        port: PortWrap,
    }

    fn home_root(props: HomeProps) -> Element {
        CustomerHome(props.port.0, "acme".to_owned())
    }

    fn home_texts(port: Arc<dyn CustomerPort>) -> Vec<String> {
        let mut dom = VirtualDom::new_with_props(home_root, HomeProps { port: PortWrap(port) });
        let mut texts = Vec::new();
        collect(&mut texts, &dom.rebuild_to_vec());
        for _ in 0..48 {
            dom.process_events();
            let mutations = dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            collect(&mut texts, &mutations);
            if done {
                break;
            }
        }
        texts
    }

    #[test]
    fn home_identity_access_rows_render_from_port_with_server_flags() {
        let texts = home_texts(Arc::new(StubHomeCustomer));
        assert!(has(&texts, "Identity changes"), "{texts:?}");
        assert!(has(&texts, "Portal access"), "{texts:?}");
        assert!(has(&texts, "#customer-identity"), "{texts:?}");
        assert!(has(&texts, "#customer-access"), "{texts:?}");
        assert!(has(&texts, "Acme Identity"), "{texts:?}");
        assert!(has(&texts, "Request identity change"), "{texts:?}");
        assert!(has(&texts, "ORD-9"), "{texts:?}");
        assert!(
            !has(&texts, "Request portal access for an eligible document"),
            "{texts:?}"
        );
    }

    #[test]
    fn home_identity_access_fail_closed_without_port_data() {
        let texts = home_texts(Arc::new(StubCustomer));
        assert!(has(&texts, "Identity changes"), "{texts:?}");
        assert!(has(&texts, "Portal access"), "{texts:?}");
        assert!(
            has(&texts, "Customer identity reviews are not available"),
            "{texts:?}"
        );
        assert!(
            has(&texts, "Customer access reviews are not available"),
            "{texts:?}"
        );
        assert!(!has(&texts, "Acme Identity"), "{texts:?}");
        assert!(!has(&texts, "Request identity change"), "{texts:?}");
    }

    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Default)]
    struct Gate {
        released: std::sync::Mutex<bool>,
        waker: std::sync::Mutex<Option<std::task::Waker>>,
    }

    impl Gate {
        fn release(&self) {
            *self.released.lock().unwrap() = true;
            if let Some(waker) = self.waker.lock().unwrap().take() {
                waker.wake();
            }
        }
    }

    struct GateFut {
        gate: Arc<Gate>,
    }

    impl std::future::Future for GateFut {
        type Output = ();

        fn poll(
            self: std::pin::Pin<&mut Self>,
            cx: &mut std::task::Context<'_>,
        ) -> std::task::Poll<()> {
            if *self.gate.released.lock().unwrap() {
                std::task::Poll::Ready(())
            } else {
                *self.gate.waker.lock().unwrap() = Some(cx.waker().clone());
                std::task::Poll::Pending
            }
        }
    }

    struct RecTickets {
        subject: String,
        summary: String,
        calls: Arc<AtomicUsize>,
        gate: Option<Arc<Gate>>,
    }

    impl TicketPort for RecTickets {
        fn list_tickets<'a>(&'a self) -> TicketFut<'a, TicketProjection> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let subject = self.subject.clone();
            let summary = self.summary.clone();
            let gate = self.gate.clone();
            Box::pin(async move {
                if let Some(gate) = gate {
                    GateFut { gate }.await;
                }
                Ok(TicketProjection {
                    schema_available: true,
                    context_key: "ctx".to_owned(),
                    items: vec![Ticket {
                        id: "bind-1".to_owned(),
                        ticket_id: "T-100".to_owned(),
                        subject,
                        summary,
                        customer_name: "Ada Lovelace".to_owned(),
                        version: 1,
                        expires_at: 1800000000000,
                        response: None,
                        acknowledged_at: None,
                        shared_files: Vec::new(),
                    }],
                })
            })
        }

        fn acknowledge<'a>(
            &'a self,
            _ticket: &'a Ticket,
            _note: &'a str,
            _key: &'a str,
        ) -> TicketFut<'a, TicketAck> {
            Box::pin(async move { Err(CustomerError::Unavailable("unused".to_owned())) })
        }
    }

    struct StampCustomer(&'static str);

    impl CustomerPort for StampCustomer {
        fn list_customers<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, CustomerPage> {
            Box::pin(async move {
                Ok(CustomerPage {
                    items: Vec::new(),
                    next_cursor: None,
                })
            })
        }

        fn get_customer<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<TimelinePage>> {
            Box::pin(async move { Ok(None) })
        }

        fn get_customer_page<'a>(
            &'a self,
            _id: &'a str,
            _cursor: Option<&'a str>,
        ) -> Fut<'a, Option<TimelineDetail>> {
            Box::pin(async move { Ok(None) })
        }

        fn list_docs<'a>(&'a self) -> Fut<'a, DocPage> {
            Box::pin(async move { Ok(DocPage { items: Vec::new() }) })
        }

        fn get_doc<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Doc>> {
            Box::pin(async move { Ok(None) })
        }

        fn scope_stamp(&self) -> String {
            self.0.to_owned()
        }
    }

    #[derive(Clone, PartialEq)]
    struct SwapPair {
        port: PortWrap,
        tickets: TicketWrap,
    }

    #[derive(Clone)]
    struct SwapCell(Arc<std::sync::Mutex<Option<Signal<SwapPair>>>>);

    impl PartialEq for SwapCell {
        fn eq(&self, other: &Self) -> bool {
            Arc::ptr_eq(&self.0, &other.0)
        }
    }

    #[derive(Clone, PartialEq, Props)]
    struct SwapRootProps {
        initial: SwapPair,
        cell: SwapCell,
    }

    fn swap_home_root(props: SwapRootProps) -> Element {
        let current = use_signal(|| props.initial.clone());
        {
            let mut slot = props.cell.0.lock().unwrap();
            if slot.is_none() {
                *slot = Some(current);
            }
        }
        let pair = current.read().clone();
        CustomerHomeWithPorts(
            pair.port.0,
            HomePorts::none().with_tickets(pair.tickets.0),
            "acme".to_owned(),
        )
    }

    fn settle(dom: &mut VirtualDom) -> Vec<String> {
        let mut texts = Vec::new();
        for _ in 0..48 {
            dom.process_events();
            let mutations = dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            collect(&mut texts, &mutations);
            if done {
                break;
            }
        }
        texts
    }

    #[test]
    fn home_rederives_ticket_port_when_hosted_ports_are_replaced() {
        let calls_a = Arc::new(AtomicUsize::new(0));
        let calls_b = Arc::new(AtomicUsize::new(0));
        let tickets_a: Arc<dyn TicketPort> = Arc::new(RecTickets {
            subject: "From first organization".to_owned(),
            summary: "Summary".to_owned(),
            calls: calls_a.clone(),
            gate: None,
        });
        let tickets_b: Arc<dyn TicketPort> = Arc::new(RecTickets {
            subject: "From second organization".to_owned(),
            summary: "Summary".to_owned(),
            calls: calls_b.clone(),
            gate: None,
        });
        let pair_a = SwapPair {
            port: PortWrap(Arc::new(StampCustomer("stamp-a"))),
            tickets: TicketWrap(tickets_a),
        };
        let pair_b = SwapPair {
            port: PortWrap(Arc::new(StampCustomer("stamp-b"))),
            tickets: TicketWrap(tickets_b),
        };
        let cell = SwapCell(Arc::new(std::sync::Mutex::new(None)));
        let mut dom = VirtualDom::new_with_props(
            swap_home_root,
            SwapRootProps {
                initial: pair_a,
                cell: cell.clone(),
            },
        );
        let mut first = Vec::new();
        collect(&mut first, &dom.rebuild_to_vec());
        first.extend(settle(&mut dom));
        assert!(has(&first, "From first organization"), "{first:?}");
        let a_calls = calls_a.load(Ordering::SeqCst);
        assert!(a_calls >= 1, "{a_calls}");
        assert_eq!(calls_b.load(Ordering::SeqCst), 0);
        let mut signal = cell.0.lock().unwrap().expect("swap signal");
        signal.set(pair_b);
        let second = settle(&mut dom);
        assert!(has(&second, "From second organization"), "{second:?}");
        assert!(calls_b.load(Ordering::SeqCst) >= 1);
        assert_eq!(calls_a.load(Ordering::SeqCst), a_calls);
    }

    struct RecForms {
        subject: String,
        calls: Arc<AtomicUsize>,
    }

    impl PublicFormPort for RecForms {
        fn load(
            &self,
            config: &PublicFormConfig,
        ) -> Result<crate::forms::PublicPresentation, crate::forms::PublicFormError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(crate::forms::PublicPresentation {
                id: config.form_id.clone(),
                name: self.subject.clone(),
                version: 1,
                headline: Some(self.subject.clone()),
                summary: None,
            })
        }

        fn submit(
            &self,
            _config: &PublicFormConfig,
            _form_version: i64,
            _submission: &crate::forms::PublicFormSubmission,
            _key: &str,
        ) -> Result<crate::forms::PublicReceipt, crate::forms::PublicFormError> {
            Ok(crate::forms::PublicReceipt {
                id: "receipt-1".to_owned(),
                status: "pending".to_owned(),
            })
        }
    }

    #[derive(Clone)]
    struct FormWrap(Arc<dyn PublicFormPort>);

    impl PartialEq for FormWrap {
        fn eq(&self, other: &Self) -> bool {
            Arc::ptr_eq(&self.0, &other.0)
        }
    }

    #[derive(Clone, PartialEq)]
    struct FormSwapPair {
        port: PortWrap,
        forms: FormWrap,
        config: PublicFormConfig,
    }

    #[derive(Clone)]
    struct FormSwapCell(Arc<std::sync::Mutex<Option<Signal<FormSwapPair>>>>);

    impl PartialEq for FormSwapCell {
        fn eq(&self, other: &Self) -> bool {
            Arc::ptr_eq(&self.0, &other.0)
        }
    }

    #[derive(Clone, PartialEq, Props)]
    struct FormSwapProps {
        initial: FormSwapPair,
        cell: FormSwapCell,
    }

    fn swap_form_root(props: FormSwapProps) -> Element {
        let current = use_signal(|| props.initial.clone());
        {
            let mut slot = props.cell.0.lock().unwrap();
            if slot.is_none() {
                *slot = Some(current);
            }
        }
        let pair = current.read().clone();
        CustomerHomeWithPorts(
            pair.port.0,
            HomePorts::none().with_form(pair.forms.0, pair.config),
            "acme".to_owned(),
        )
    }

    #[test]
    fn home_rederives_public_form_port_after_organization_switch_with_same_form_id() {
        let calls_a = Arc::new(AtomicUsize::new(0));
        let calls_b = Arc::new(AtomicUsize::new(0));
        let calls_c = Arc::new(AtomicUsize::new(0));
        let forms_a: Arc<dyn PublicFormPort> = Arc::new(RecForms {
            subject: "Alpha organization form".to_owned(),
            calls: calls_a.clone(),
        });
        let forms_b: Arc<dyn PublicFormPort> = Arc::new(RecForms {
            subject: "Beta organization form".to_owned(),
            calls: calls_b.clone(),
        });
        let forms_c: Arc<dyn PublicFormPort> = Arc::new(RecForms {
            subject: "Gamma organization form".to_owned(),
            calls: calls_c.clone(),
        });
        let config_a =
            PublicFormConfig::new("https://alpha.example.test", "acme", "form-1");
        let config_b =
            PublicFormConfig::new("https://beta.example.test", "acme", "form-1");
        let pair_a = FormSwapPair {
            port: PortWrap(Arc::new(StampCustomer("stamp-a"))),
            forms: FormWrap(forms_a),
            config: config_a,
        };
        let pair_b = FormSwapPair {
            port: PortWrap(Arc::new(StampCustomer("stamp-b"))),
            forms: FormWrap(forms_b),
            config: config_b.clone(),
        };
        let pair_c = FormSwapPair {
            port: PortWrap(Arc::new(StampCustomer("stamp-b"))),
            forms: FormWrap(forms_c),
            config: config_b,
        };
        let cell = FormSwapCell(Arc::new(std::sync::Mutex::new(None)));
        let mut dom = VirtualDom::new_with_props(
            swap_form_root,
            FormSwapProps {
                initial: pair_a,
                cell: cell.clone(),
            },
        );
        let mut first = Vec::new();
        collect(&mut first, &dom.rebuild_to_vec());
        first.extend(settle(&mut dom));
        assert!(has(&first, "Alpha organization form"), "{first:?}");
        let a_calls = calls_a.load(Ordering::SeqCst);
        assert!(a_calls >= 1, "{a_calls}");
        assert_eq!(calls_b.load(Ordering::SeqCst), 0);
        assert_eq!(calls_c.load(Ordering::SeqCst), 0);
        {
            let mut signal = cell.0.lock().unwrap().expect("swap signal");
            signal.set(pair_b);
        }
        let second = settle(&mut dom);
        assert!(has(&second, "Beta organization form"), "{second:?}");
        assert!(calls_b.load(Ordering::SeqCst) >= 1);
        assert_eq!(calls_a.load(Ordering::SeqCst), a_calls);
        {
            let mut signal = cell.0.lock().unwrap().expect("swap signal");
            signal.set(pair_c);
        }
        let third = settle(&mut dom);
        assert!(has(&third, "Gamma organization form"), "{third:?}");
        assert!(calls_c.load(Ordering::SeqCst) >= 1);
    }

    #[test]
    fn home_hides_previous_tickets_while_replacement_read_is_paused() {
        let calls_a = Arc::new(AtomicUsize::new(0));
        let calls_b = Arc::new(AtomicUsize::new(0));
        let gate_b = Arc::new(Gate::default());
        let tickets_a: Arc<dyn TicketPort> = Arc::new(RecTickets {
            subject: "Alpha org ticket".to_owned(),
            summary: "Alpha org summary".to_owned(),
            calls: calls_a.clone(),
            gate: None,
        });
        let tickets_b: Arc<dyn TicketPort> = Arc::new(RecTickets {
            subject: "Beta org ticket".to_owned(),
            summary: "Beta org summary".to_owned(),
            calls: calls_b.clone(),
            gate: Some(gate_b.clone()),
        });
        let pair_a = SwapPair {
            port: PortWrap(Arc::new(StampCustomer("stamp-a"))),
            tickets: TicketWrap(tickets_a),
        };
        let pair_b = SwapPair {
            port: PortWrap(Arc::new(StampCustomer("stamp-a"))),
            tickets: TicketWrap(tickets_b),
        };
        let cell = SwapCell(Arc::new(std::sync::Mutex::new(None)));
        let mut dom = VirtualDom::new_with_props(
            swap_home_root,
            SwapRootProps {
                initial: pair_a,
                cell: cell.clone(),
            },
        );
        let mut first = Vec::new();
        collect(&mut first, &dom.rebuild_to_vec());
        first.extend(settle(&mut dom));
        assert!(has(&first, "Alpha org ticket"), "{first:?}");
        {
            let mut signal = cell.0.lock().unwrap().expect("swap signal");
            signal.set(pair_b);
        }
        let mut saw_loading = false;
        for _ in 0..6 {
            dom.process_events();
            let mutations = dom.render_immediate_to_vec();
            let mut batch = Vec::new();
            collect(&mut batch, &mutations);
            assert!(!has(&batch, "Alpha org ticket"), "{batch:?}");
            assert!(!has(&batch, "Beta org ticket"), "{batch:?}");
            assert!(!has(&batch, "Alpha org summary"), "{batch:?}");
            assert!(!has(&batch, "Beta org summary"), "{batch:?}");
            saw_loading = saw_loading || has(&batch, "Loading");
        }
        assert!(saw_loading);
        assert!(calls_b.load(Ordering::SeqCst) >= 1);
        gate_b.release();
        let released = settle(&mut dom);
        assert!(has(&released, "Beta org ticket"), "{released:?}");
        assert!(!has(&released, "Beta org summary"), "{released:?}");
        assert!(!has(&released, "Alpha org ticket"), "{released:?}");
    }

    #[test]
    fn home_ignores_late_ticket_read_from_previous_organization() {
        let calls_a = Arc::new(AtomicUsize::new(0));
        let calls_b = Arc::new(AtomicUsize::new(0));
        let gate_a = Arc::new(Gate::default());
        let tickets_a: Arc<dyn TicketPort> = Arc::new(RecTickets {
            subject: "Alpha org ticket".to_owned(),
            summary: "Alpha org summary".to_owned(),
            calls: calls_a.clone(),
            gate: Some(gate_a.clone()),
        });
        let tickets_b: Arc<dyn TicketPort> = Arc::new(RecTickets {
            subject: "Beta org ticket".to_owned(),
            summary: "Beta org summary".to_owned(),
            calls: calls_b.clone(),
            gate: None,
        });
        let pair_a = SwapPair {
            port: PortWrap(Arc::new(StampCustomer("stamp-a"))),
            tickets: TicketWrap(tickets_a),
        };
        let pair_b = SwapPair {
            port: PortWrap(Arc::new(StampCustomer("stamp-a"))),
            tickets: TicketWrap(tickets_b),
        };
        let cell = SwapCell(Arc::new(std::sync::Mutex::new(None)));
        let mut dom = VirtualDom::new_with_props(
            swap_home_root,
            SwapRootProps {
                initial: pair_a,
                cell: cell.clone(),
            },
        );
        let mut first = Vec::new();
        collect(&mut first, &dom.rebuild_to_vec());
        first.extend(settle(&mut dom));
        assert!(calls_a.load(Ordering::SeqCst) >= 1);
        assert!(!has(&first, "Alpha org ticket"), "{first:?}");
        {
            let mut signal = cell.0.lock().unwrap().expect("swap signal");
            signal.set(pair_b);
        }
        let second = settle(&mut dom);
        assert!(has(&second, "Beta org ticket"), "{second:?}");
        gate_a.release();
        let late = settle(&mut dom);
        assert!(!has(&late, "Alpha org ticket"), "{late:?}");
        assert!(!has(&late, "Alpha org summary"), "{late:?}");
    }

    #[test]
    fn home_hides_previous_public_form_while_replacement_loads() {
        let calls_a = Arc::new(AtomicUsize::new(0));
        let calls_b = Arc::new(AtomicUsize::new(0));
        let forms_a: Arc<dyn PublicFormPort> = Arc::new(RecForms {
            subject: "Alpha organization form".to_owned(),
            calls: calls_a.clone(),
        });
        let forms_b: Arc<dyn PublicFormPort> = Arc::new(RecForms {
            subject: "Beta organization form".to_owned(),
            calls: calls_b.clone(),
        });
        let pair_a = FormSwapPair {
            port: PortWrap(Arc::new(StampCustomer("stamp-a"))),
            forms: FormWrap(forms_a),
            config: PublicFormConfig::new("https://alpha.example.test", "acme", "form-1"),
        };
        let pair_b = FormSwapPair {
            port: PortWrap(Arc::new(StampCustomer("stamp-a"))),
            forms: FormWrap(forms_b),
            config: PublicFormConfig::new("https://beta.example.test", "acme", "form-1"),
        };
        let cell = FormSwapCell(Arc::new(std::sync::Mutex::new(None)));
        let mut dom = VirtualDom::new_with_props(
            swap_form_root,
            FormSwapProps {
                initial: pair_a,
                cell: cell.clone(),
            },
        );
        let mut first = Vec::new();
        collect(&mut first, &dom.rebuild_to_vec());
        first.extend(settle(&mut dom));
        assert!(has(&first, "Alpha organization form"), "{first:?}");
        {
            let mut signal = cell.0.lock().unwrap().expect("swap signal");
            signal.set(pair_b);
        }
        let mutations = dom.render_immediate_to_vec();
        let mut batch = Vec::new();
        collect(&mut batch, &mutations);
        let loading_at = batch.iter().position(|text| text.contains("Loading form"));
        let beta_at = batch
            .iter()
            .position(|text| text.contains("Beta organization form"));
        let (Some(loading_at), Some(beta_at)) = (loading_at, beta_at) else {
            panic!("{batch:?}");
        };
        assert!(loading_at < beta_at, "{batch:?}");
        assert!(!has(&batch, "Alpha organization form"), "{batch:?}");
        assert!(calls_b.load(Ordering::SeqCst) >= 1);
        let rest = settle(&mut dom);
        assert!(
            has(&rest, "Beta organization form") || has(&batch, "Beta organization form"),
            "{rest:?}"
        );
    }

    #[test]
    fn ticket_record_route_preselects_published_response() {
        let route = PublicRoute::parse("/customer-portal/acme/tickets?ticket=bind-1").unwrap();
        let texts = ticket_texts(route);
        assert!(has(&texts, "Delivery question"), "{texts:?}");
        assert!(has(&texts, "We replaced the damaged part."), "{texts:?}");
        assert!(
            has(&texts, "Acknowledge response revision"),
            "{texts:?}"
        );
    }

    #[test]
    fn ticket_record_route_unknown_binding_fails_closed() {
        let route = PublicRoute::ticket_record("acme", "bind-404").unwrap();
        let texts = ticket_texts(route);
        assert!(has(&texts, "Ticket not found"), "{texts:?}");
        assert!(!has(&texts, "We replaced the damaged part."), "{texts:?}");
        assert!(!has(&texts, "Acknowledge response revision"), "{texts:?}");
    }

    #[test]
    fn ticket_list_route_shows_rows_without_detail() {
        let route = PublicRoute::ticket_list("acme").unwrap();
        let texts = ticket_texts(route);
        assert!(has(&texts, "Delivery question"), "{texts:?}");
        assert!(!has(&texts, "We replaced the damaged part."), "{texts:?}");
    }
}
