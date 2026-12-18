use std::collections::HashMap;
use std::sync::Arc;

use dioxus::prelude::*;
use erpx_client::wire::{command_key, escape};

use crate::port::{
    BindingScope, EvidenceLink, EvidenceReservation, EvidenceSet, LinkStatus, PortalError,
    PortalPage, PortalPort, PortalRecord, RecordReceipt, Thread, TicketItem, TicketProjection,
    UPLOAD_MAX_BYTES, UploadFile, enrollment_accept_key, enrollment_signup_key, upload_media_type,
};

const CSS: &str = include_str!("portal.css");
const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub sub: String,
    pub amount: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordAttempt {
    pub binding_id: String,
    pub version: i64,
    pub action: String,
    pub note: String,
    pub attachments: Vec<String>,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WithdrawAttempt {
    pub link_id: String,
    pub reason: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TicketAttempt {
    pub item_id: String,
    pub version: i64,
    pub response_id: String,
    pub response_version: i64,
    pub note: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SupportAckAttempt {
    pub binding_id: String,
    pub version: i64,
    pub request_id: String,
    pub response_id: String,
    pub response_version: i64,
    pub note: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UploadAttempt {
    pub binding_id: String,
    pub version: i64,
    pub set_id: Option<String>,
    pub file: UploadFile,
    pub create_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuickAttempt {
    pub pinned_ids: Option<Vec<String>>,
    pub expected_version: i64,
    pub key: String,
}

pub enum View<'a, T> {
    Wait,
    Fail(&'a PortalError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, PortalError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn error_line(error: &PortalError) -> String {
    match error {
        PortalError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        PortalError::NotFound => "That record was not found.".to_owned(),
        PortalError::Conflict(message) => message.clone(),
        PortalError::Unavailable(message) => message.clone(),
        PortalError::Invalid(message) => message.clone(),
        PortalError::VerificationDeliveryFailed(message) => message.clone(),
    }
}

pub fn verification_delivery_failed(error: &PortalError) -> bool {
    matches!(error, PortalError::VerificationDeliveryFailed(_))
}

pub fn retryable(error: &PortalError) -> bool {
    matches!(
        error,
        PortalError::Unauthorized
            | PortalError::Unavailable(_)
            | PortalError::VerificationDeliveryFailed(_)
    )
}

pub fn record_row(record: &PortalRecord) -> Row {
    Row {
        id: record.binding_id.clone(),
        title: record.number.clone(),
        sub: format!(
            "{} · {} · due {}",
            record.kind, record.state, record.due_date
        ),
        amount: record.currency.clone(),
        version: record.binding_version,
    }
}

pub fn record_rows(page: &PortalPage) -> Vec<Row> {
    page.items.iter().map(record_row).collect()
}

pub fn ticket_row(item: &TicketItem) -> Row {
    Row {
        id: item.id.clone(),
        title: item.subject.clone(),
        sub: format!("{} · {}", item.customer_name, item.ticket_id),
        amount: item.version.to_string(),
        version: item.version,
    }
}

pub fn ticket_rows(projection: &TicketProjection) -> Vec<Row> {
    projection.items.iter().map(ticket_row).collect()
}

pub fn find_ticket<'a>(projection: &'a TicketProjection, id: &str) -> Option<&'a TicketItem> {
    projection.items.iter().find(|item| item.id == id)
}

pub fn ticket_ack_ready(schema_available: bool, item: &TicketItem) -> bool {
    schema_available && item.response.is_some() && item.acknowledged_at.is_none()
}

pub type TicketAckMark = (String, String, i64);

pub fn ticket_acked(item: &TicketItem, mark: Option<&TicketAckMark>) -> bool {
    if item.acknowledged_at.is_some() {
        return true;
    }
    match (mark, &item.response) {
        (Some((item_id, response_id, version)), Some(response)) => {
            item_id == &item.id && response_id == &response.id && *version == response.version
        }
        _ => false,
    }
}

pub type ThreadAckMark = (String, String, i64);

pub fn support_ack_ready(open: bool, allowed: bool, thread: &Thread) -> bool {
    open
        && allowed
        && thread.response.is_some()
        && thread.acknowledged_at.is_none()
        && thread.closed_at.is_none()
}

pub fn support_acked(thread: &Thread, mark: Option<&ThreadAckMark>) -> bool {
    if thread.acknowledged_at.is_some() {
        return true;
    }
    match (mark, &thread.response) {
        (Some((request_id, response_id, version)), Some(response)) => {
            request_id == &thread.request_id
                && response_id == &response.id
                && *version == response.version
        }
        _ => false,
    }
}

pub fn thread_row(thread: &Thread) -> Row {
    Row {
        id: thread.request_id.clone(),
        title: thread.note.clone(),
        sub: match &thread.response {
            Some(response) => response.message.clone(),
            None => "Awaiting a response".to_owned(),
        },
        amount: thread.requested_at.to_string(),
        version: thread.requested_at,
    }
}

pub fn thread_rows(threads: &[Thread]) -> Vec<Row> {
    threads.iter().map(thread_row).collect()
}

pub fn note_ok(note: &str) -> bool {
    let note = note.trim();
    note.encode_utf16().count() <= 500 && !note.chars().any(char::is_control)
}

pub fn withdraw_ok(reason: &str) -> bool {
    let reason = reason.trim();
    (3..=1000).contains(&reason.chars().count()) && !reason.chars().any(char::is_control)
}

fn support_set(set: &EvidenceSet) -> bool {
    set.state == "draft" && set.component_ref.as_deref() == Some("request_support")
}

pub fn evidence_attach(sets: &[EvidenceSet]) -> Vec<String> {
    sets.iter()
        .filter(|set| support_set(set) && set.bindable() && set.ready_count() > 0)
        .map(|set| set.id.clone())
        .collect()
}

pub fn evidence_pending(sets: &[EvidenceSet]) -> bool {
    sets.iter().filter(|set| support_set(set)).any(|set| set.pending())
}

pub fn evidence_refresh_ids(sets: &[EvidenceSet]) -> Vec<String> {
    let mut seen = std::collections::BTreeSet::new();
    let mut ids = Vec::new();
    for set in sets.iter().filter(|set| support_set(set)) {
        for link in &set.links {
            if link.active() && !link.ready() && seen.insert(link.id.clone()) {
                ids.push(link.id.clone());
            }
        }
    }
    ids
}

pub fn evidence_refresh_key(binding_id: &str, version: i64, ids: &[String]) -> String {
    format!("{binding_id}:{version}:{}", ids.join("\u{1f}"))
}

pub fn name_ok(name: &str) -> bool {
    let name = name.trim();
    !name.is_empty() && name.chars().count() <= 100 && !name.chars().any(char::is_control)
}

pub fn password_ok(password: &str) -> bool {
    (12..=200).contains(&password.chars().count())
}

pub fn signup_ok(token: &str, name: &str, password: &str) -> bool {
    !token.is_empty()
        && token.chars().count() <= 2048
        && !token.chars().any(char::is_control)
        && name_ok(name)
        && password_ok(password)
}

pub fn signup_key(token: &str, name: &str, password: &str) -> String {
    enrollment_signup_key(token, name, password)
}

pub fn accept_key(token: &str) -> String {
    enrollment_accept_key(token)
}

pub fn record_open(record: &PortalRecord) -> bool {
    record.purchase.as_ref().map(|purchase| purchase.open()).unwrap_or(true)
}

pub fn action_done(record: &PortalRecord, action: &str) -> bool {
    record.actions.iter().any(|done| done.action == action)
}

pub fn shared_file_href(slug: &str, link_id: &str) -> String {
    format!(
        "/api/customer-portal/{}/attachments/shared/{}/content",
        escape(slug),
        escape(link_id)
    )
}

pub fn ticket_file_href(slug: &str, item_id: &str, link_id: &str) -> String {
    format!(
        "/api/customer-portal/{}/tickets/{}/files/{}/content",
        escape(slug),
        escape(item_id),
        escape(link_id)
    )
}

pub fn evidence_preview_ready(link: &EvidenceLink) -> bool {
    link.active() && link.preview_available
}

pub fn evidence_preview_href(slug: &str, link_id: &str) -> String {
    format!(
        "/api/customer-portal/{}/attachments/attachment-links/{}/content?variant=preview",
        escape(slug),
        escape(link_id)
    )
}

pub fn evidence_state_text(link: &EvidenceLink) -> &'static str {
    if link.link_state == "bound" {
        "Sent with your support request"
    } else if matches!(
        link.source_state.as_deref(),
        Some("scan_error" | "malware_rejected" | "destroyed")
    ) {
        "Security scan failed"
    } else if link.ready() {
        "Ready to send"
    } else {
        "Waiting for security scan"
    }
}

pub fn record_action_key(
    binding_id: &str,
    version: i64,
    action: &str,
    note: &str,
    attachments: &[String],
) -> String {
    let version = version.to_string();
    let mut parts = vec![binding_id, version.as_str(), action, note.trim()];
    parts.extend(attachments.iter().map(String::as_str));
    command_key("customer-portal-action", &parts)
}

pub fn evidence_create_key(binding_id: &str, version: i64) -> String {
    command_key(
        "customer-portal-evidence-create",
        &[binding_id, &version.to_string()],
    )
}

pub fn evidence_reserve_key(set_id: &str, file: &UploadFile) -> String {
    command_key(
        "customer-portal-evidence-reserve",
        &[
            set_id,
            file.name.trim(),
            &file.media_type,
            &file.bytes.len().to_string(),
        ],
    )
}

pub fn evidence_set_for_upload(sets: &[EvidenceSet], version: i64) -> Option<String> {
    sets.iter()
        .find(|set| support_set(set) && set.expected_target_version == version)
        .map(|set| set.id.clone())
}

pub fn upload_file_ok(file: &UploadFile) -> bool {
    let name = file.name.trim();
    !name.is_empty()
        && name.encode_utf16().count() <= 255
        && !name.chars().any(char::is_control)
        && upload_media_type(file.name.as_str(), Some(file.media_type.as_str()))
            .as_deref()
            == Some(file.media_type.as_str())
        && (1..=UPLOAD_MAX_BYTES as usize).contains(&file.bytes.len())
}

pub fn withdraw_key(link_id: &str, reason: &str) -> String {
    command_key(
        "customer-portal-evidence-withdraw",
        &[link_id, reason.trim()],
    )
}

pub fn ticket_ack_key(
    item_id: &str,
    response_id: &str,
    response_version: i64,
    note: &str,
) -> String {
    command_key(
        "customer-portal-ticket-ack",
        &[item_id, response_id, &response_version.to_string(), note.trim()],
    )
}

pub fn support_ack_key(request_id: &str, response_id: &str, response_version: i64) -> String {
    command_key(
        "customer-portal-support-ack",
        &[request_id, response_id, &response_version.to_string()],
    )
}

pub fn quick_access_key(pinned_ids: Option<&[String]>, expected_version: i64) -> String {
    let mut parts = vec![expected_version.to_string()];
    match pinned_ids {
        None => parts.push("none".to_owned()),
        Some(ids) => parts.extend(ids.iter().cloned()),
    }
    let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
    command_key("customer-portal-quick-access", &refs)
}

pub fn receipt_text(receipt: &RecordReceipt) -> String {
    if receipt.action == "request_support" {
        "Support request sent to the company.".to_owned()
    } else {
        "Delivery acknowledgement recorded.".to_owned()
    }
}

fn head(title: &str, slug: &str) -> Element {
    let eyebrow = if slug.is_empty() {
        "Customer portal".to_owned()
    } else {
        format!("Customer portal · {slug}")
    };
    rsx! {
        div { class: "ptl-head",
            p { class: "ptl-eyebrow", "{eyebrow}" }
            h1 { class: "ptl-title", "{title}" }
        }
    }
}

fn fail_block(error: &PortalError, retry: Callback<()>) -> Element {
    if *error == PortalError::Unauthorized {
        rsx! {
            div { class: "ptl-signin", role: "alert",
                p { class: "ptl-signin-title", "Sign-in required" }
                p { class: "ptl-muted", "{SIGN_IN_TEXT}" }
                button {
                    class: "ptl-btn ptl-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "ptl-load-error", role: "alert",
                p { class: "ptl-error", "{error_line(error)}" }
                if retryable(error) {
                    button {
                        class: "ptl-btn ptl-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

#[component]
pub fn RecordDetail(
    slug: String,
    record: PortalRecord,
    scope: Option<BindingScope>,
    threads: Vec<Thread>,
    threads_loading: bool,
    threads_error: Option<PortalError>,
    support_attempt: Option<SupportAckAttempt>,
    support_failed: Option<PortalError>,
    support_failed_for: Option<String>,
    support_notice: Option<ThreadAckMark>,
    on_support_ack: Callback<String>,
    evidence: Vec<EvidenceSet>,
    evidence_loading: bool,
    evidence_error: Option<PortalError>,
    evidence_refreshing: bool,
    mut withdraw_reason: Signal<String>,
    withdraw_attempt: Option<WithdrawAttempt>,
    withdraw_failed: Option<PortalError>,
    withdraw_notice: Option<String>,
    mut note: Signal<String>,
    attempt: Option<RecordAttempt>,
    failed: Option<PortalError>,
    notice: Option<String>,
    on_ack: Callback<()>,
    on_support: Callback<()>,
    on_retry: Callback<()>,
    on_retry_threads: Callback<()>,
    on_retry_evidence: Callback<()>,
    on_withdraw: Callback<String>,
    upload_available: bool,
    upload_file: Option<UploadFile>,
    upload_attempt: Option<UploadAttempt>,
    upload_failed: Option<PortalError>,
    upload_notice: Option<String>,
    on_upload_pick: Callback<dioxus::html::FileData>,
    on_upload: Callback<()>,
    on_retry_upload: Callback<()>,
) -> Element {
    let scope_line = match &scope {
        Some(scope) => format!("Company {} · version {}", scope.company_id, scope.version),
        None => "This document is not available to your account.".to_owned(),
    };
    let acknowledged = action_done(&record, "acknowledge_delivery");
    let support_requested = action_done(&record, "request_support");
    let open = record_open(&record);
    let busy = attempt.is_some();
    let held = busy && failed.as_ref().is_some_and(retryable);
    let allowed = scope.is_some();
    let note_value = note.read().clone();
    let note_valid = note_ok(&note_value);
    let files: Vec<(String, String)> = record
        .shared_files
        .iter()
        .map(|file| (file.link_id.clone(), file.label.clone()))
        .collect();
    let pending_evidence = evidence_pending(&evidence);
    let withdraw_value = withdraw_reason.read().clone();
    let withdraw_valid = withdraw_ok(&withdraw_value);
    let withdraw_busy = withdraw_attempt.is_some();
    let withdraw_held = withdraw_busy && withdraw_failed.as_ref().is_some_and(retryable);
    let can_withdraw = allowed && open && !support_requested;
    let upload_busy = upload_attempt.is_some();
    let upload_held = upload_busy && upload_failed.as_ref().is_some_and(retryable);
    let can_upload = allowed && open && !support_requested;
    let upload_ready = upload_file.as_ref().is_some_and(upload_file_ok);
    let evidence_links: Vec<(String, String, String, &'static str, bool)> = evidence
        .iter()
        .flat_map(|set| set.links.iter())
        .filter(|link| link.active())
        .map(|link| {
            (
                link.id.clone(),
                link.filename.clone(),
                link.media_type.clone(),
                evidence_state_text(link),
                evidence_preview_ready(link),
            )
        })
        .collect();
    rsx! {
        section { class: "ptl-card", aria_label: "Document {record.number}",
            h2 { class: "ptl-h2", "{record.number}" }
            dl { class: "ptl-fields",
                div { class: "ptl-field", dt { "Kind" } dd { "{record.kind}" } }
                div { class: "ptl-field", dt { "State" } dd { "{record.state}" } }
                div { class: "ptl-field", dt { "Due" } dd { "{record.due_date} · {record.currency}" } }
                div { class: "ptl-field", dt { "Binding version" } dd { "{record.binding_version}" } }
            }
            p { class: "ptl-muted", "{scope_line}" }
            h3 { class: "ptl-h3", "Deliveries" }
            if record.fulfillments.is_empty() {
                p { class: "ptl-muted", "No deliveries recorded yet." }
            } else {
                for fulfillment in &record.fulfillments {
                    p { "{fulfillment.number} · recorded {fulfillment.created_at}" }
                }
            }
            if acknowledged {
                p { class: "ptl-muted", role: "status", "Delivery acknowledged." }
            }
            if support_requested {
                p { class: "ptl-muted", role: "status", "Support requested." }
            }
            if !open {
                p { class: "ptl-muted", role: "status", "This document is retained for history. New actions are unavailable." }
            }
            if !files.is_empty() {
                h3 { class: "ptl-h3", "Files shared by the company" }
                for (link_id, label) in &files {
                    a {
                        class: "ptl-file",
                        href: "{shared_file_href(&slug, link_id)}",
                        target: "_blank",
                        rel: "noopener noreferrer",
                        "{label}"
                    }
                }
            }
            h3 { class: "ptl-h3", "Support request evidence" }
            if evidence_loading {
                p { class: "ptl-muted", "Loading evidence files…" }
            } else if let Some(error) = &evidence_error {
                div { role: "alert",
                    p { class: "ptl-error", "{error_line(error)}" }
                    button {
                        class: "ptl-btn ptl-btn-ghost",
                        onclick: move |_| on_retry_evidence.call(()),
                        "Try again"
                    }
                }
            } else if evidence_links.is_empty() {
                p { class: "ptl-muted", "No evidence files yet. Ready files will be attached to your support request." }
            } else {
                ul {
                    for (link_id, filename, media_type, state_text, preview) in &evidence_links {
                        {
                            let held_mine = withdraw_held
                                && withdraw_attempt
                                    .as_ref()
                                    .is_some_and(|held_attempt| &held_attempt.link_id == link_id);
                            let withdraw_disabled = (withdraw_busy && !held_mine)
                                || (!held_mine && !withdraw_valid);
                            let withdraw_id = link_id.clone();
                            rsx! {
                                li { key: "{link_id}",
                                    if *preview {
                                        a {
                                            class: "ptl-file",
                                            href: "{evidence_preview_href(&slug, link_id)}",
                                            target: "_blank",
                                            rel: "noopener noreferrer",
                                            aria_label: "Open sanitized preview of {filename}",
                                            "{filename} · {media_type} · {state_text} · sanitized preview"
                                        }
                                    } else {
                                        span { "{filename} · {media_type} · {state_text}" }
                                    }
                                    if can_withdraw {
                                        button {
                                            class: "ptl-btn ptl-btn-ghost",
                                            type: "button",
                                            disabled: withdraw_disabled,
                                            onclick: move |_| on_withdraw.call(withdraw_id.clone()),
                                            if held_mine { "Retry withdrawal" } else { "Withdraw file" }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if pending_evidence && !evidence_links.is_empty() {
                p { class: "ptl-muted", role: "status", "Wait for every selected file to pass its security scan, or withdraw it before sending." }
            }
            if evidence_refreshing {
                p { class: "ptl-muted", role: "status", "Checking whether your files have passed their security scan…" }
            }
            if can_upload {
                if !upload_available {
                    p { class: "ptl-muted", "Adding evidence files is not available in this workspace." }
                } else {
                    h3 { class: "ptl-h3", "Add evidence files" }
                    p { class: "ptl-muted", "Optionally attach photos or documents that explain this support request. Every file is scanned before it can be submitted." }
                    label { class: "ptl-label", r#for: "ptl-evidence-file", "Photo or document (up to 10 MB)" }
                    input {
                        id: "ptl-evidence-file",
                        class: "ptl-input",
                        r#type: "file",
                        accept: ".pdf,.jpg,.jpeg,.png,.gif,.webp,.txt,.doc,.docx,.xlsx,.pptx,.zip",
                        disabled: upload_busy,
                        onchange: move |event| {
                            if let Some(data) = event.files().into_iter().next() {
                                on_upload_pick.call(data);
                            }
                        },
                    }
                    if let Some(file) = &upload_file {
                        p { class: "ptl-muted", "{file.name} · {file.bytes.len()} bytes" }
                    }
                    div { class: "ptl-action-row",
                        button {
                            class: "ptl-btn",
                            type: "button",
                            disabled: upload_busy || !upload_ready,
                            onclick: move |_| on_upload.call(()),
                            if upload_busy { "Sending…" } else if upload_held { "Retry upload" } else { "Add evidence file" }
                        }
                        if upload_held {
                            button {
                                class: "ptl-btn ptl-btn-ghost",
                                type: "button",
                                onclick: move |_| on_retry_upload.call(()),
                                "Retry submitted upload"
                            }
                        }
                    }
                }
            }
            if let Some(message) = &upload_notice {
                p { class: "ptl-notice", role: "status", "{message}" }
            }
            if let Some(error) = &upload_failed {
                p { class: "ptl-error", role: "alert", "{error_line(error)}" }
                if upload_held {
                    p { class: "ptl-muted", "The original upload has no confirmed result. Retry it exactly as submitted." }
                }
            }
            if can_withdraw && !evidence_links.is_empty() {
                label { class: "ptl-label", r#for: "ptl-withdraw-reason", "Reason for withdrawing a file" }
                input {
                    id: "ptl-withdraw-reason",
                    class: "ptl-input",
                    maxlength: "1000",
                    value: "{withdraw_value}",
                    disabled: withdraw_busy,
                    oninput: move |event| withdraw_reason.set(event.value()),
                }
                if !withdraw_value.trim().is_empty() && !withdraw_valid {
                    p { class: "ptl-error", role: "alert", "Add a withdrawal reason of at least 3 characters." }
                }
            }
            if let Some(message) = &withdraw_notice {
                p { class: "ptl-notice", role: "status", "{message}" }
            }
            if let Some(error) = &withdraw_failed {
                p { class: "ptl-error", role: "alert", "{error_line(error)}" }
                if withdraw_held {
                    p { class: "ptl-muted", "The original withdrawal has no confirmed result. Retry it exactly as submitted." }
                }
            }
            h3 { class: "ptl-h3", "Next action" }
            form {
                onsubmit: move |event| event.prevent_default(),
                label { class: "ptl-label", r#for: "ptl-support-note", "Message to the company (optional for support)" }
                textarea {
                    id: "ptl-support-note",
                    class: "ptl-input",
                    maxlength: "500",
                    rows: "3",
                    placeholder: "Describe what you need help with",
                    value: "{note_value}",
                    disabled: busy || support_requested || !open || !allowed,
                    oninput: move |event| note.set(event.value()),
                }
                if !note_valid {
                    p { class: "ptl-error", role: "alert", "Record a note of at most 500 characters." }
                }
                div { class: "ptl-action-row",
                    button {
                        class: "ptl-btn",
                        type: "button",
                        disabled: busy || support_requested || !open || !allowed || !note_valid || pending_evidence,
                        onclick: move |_| on_support.call(()),
                        if support_requested { "Support requested" } else if busy { "Sending…" } else if pending_evidence { "Wait for file scan" } else { "Send support request" }
                    }
                    button {
                        class: "ptl-btn ptl-btn-ghost",
                        type: "button",
                        disabled: busy || acknowledged || !open || !allowed,
                        onclick: move |_| on_ack.call(()),
                        if acknowledged { "Delivery acknowledged" } else { "Acknowledge delivery" }
                    }
                    if held {
                        button {
                            class: "ptl-btn ptl-btn-ghost",
                            type: "button",
                            disabled: (busy && failed.is_none()) || !allowed,
                            onclick: move |_| on_retry.call(()),
                            "Retry submitted action"
                        }
                    }
                }
            }
            if let Some(message) = &notice {
                p { class: "ptl-notice", role: "status", "{message}" }
            }
            if let Some(error) = &failed {
                p { class: "ptl-error", role: "alert", "{error_line(error)}" }
            }
            h3 { class: "ptl-h3", "Support threads" }
            if threads_loading {
                p { class: "ptl-muted", "Loading support threads…" }
            } else if let Some(error) = &threads_error {
                div { role: "alert",
                    p { class: "ptl-error", "{error_line(error)}" }
                    button {
                        class: "ptl-btn ptl-btn-ghost",
                        onclick: move |_| on_retry_threads.call(()),
                        "Try again"
                    }
                }
            } else if threads.is_empty() {
                p { class: "ptl-muted", "No support threads yet." }
            } else {
                for thread in &threads {
                    {
                        let acked = support_acked(thread, support_notice.as_ref());
                        let ready = support_ack_ready(open, allowed, thread) && !acked;
                        let mine = support_attempt
                            .as_ref()
                            .is_some_and(|held_attempt| held_attempt.request_id == thread.request_id);
                        let held = mine && support_failed_for.as_deref() == Some(thread.request_id.as_str());
                        let other_busy = support_attempt.is_some() && !mine;
                        let show_error = support_failed_for.as_deref() == Some(thread.request_id.as_str());
                        let marked = support_notice.as_ref().is_some_and(|(request_id, response_id, version)| {
                            request_id == &thread.request_id
                                && thread.response.as_ref().is_some_and(|response| {
                                    &response.id == response_id && response.version == *version
                                })
                        });
                        let ack_request_id = thread.request_id.clone();
                        rsx! {
                            article { class: "ptl-card", key: "{thread.request_id}", aria_label: "Support request",
                                p { "{thread.note}" }
                                match &thread.response {
                                    Some(response) => rsx! {
                                        h4 { class: "ptl-h3", "Company response · revision {response.version}" }
                                        p { class: "ptl-pre", "{response.message}" }
                                        p { class: "ptl-muted", "Published {response.published_at}" }
                                        if let Some(at) = thread.closed_at {
                                            p { class: "ptl-muted", role: "status", "Closed without customer acknowledgement {at}" }
                                        } else if let Some(at) = thread.acknowledged_at {
                                            p { class: "ptl-muted", role: "status", "Acknowledged {at}" }
                                        } else {
                                            div { class: "ptl-action-row",
                                                button {
                                                    class: "ptl-btn",
                                                    type: "button",
                                                    disabled: other_busy || (!ready && !held) || (mine && !held),
                                                    onclick: move |_| on_support_ack.call(ack_request_id.clone()),
                                                    if acked { "Acknowledged" } else if held { "Retry acknowledgement" } else if mine { "Sending…" } else { "Acknowledge this response" }
                                                }
                                            }
                                        }
                                    },
                                    None => rsx! { p { class: "ptl-muted", "The company has not published a response yet." } },
                                }
                                if marked {
                                    p { class: "ptl-notice", role: "status", "Your acknowledgement was recorded." }
                                }
                                if show_error {
                                    if let Some(error) = &support_failed {
                                        p { class: "ptl-error", role: "alert", "{error_line(error)}" }
                                    }
                                    if held {
                                        p { class: "ptl-muted", "The original acknowledgement has no confirmed result. Retry it exactly as submitted." }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn arm_record(
    attempt: &mut Signal<Option<RecordAttempt>>,
    failed: &mut Signal<Option<PortalError>>,
    notice: &mut Signal<Option<String>>,
    record: &PortalRecord,
    action: &str,
    note: String,
    attachments: Vec<String>,
) {
    attempt.set(Some(RecordAttempt {
        binding_id: record.binding_id.clone(),
        version: record.binding_version,
        action: action.to_owned(),
        key: record_action_key(
            &record.binding_id,
            record.binding_version,
            action,
            &note,
            &attachments,
        ),
        note,
        attachments,
    }));
    failed.set(None);
    notice.set(None);
}

#[allow(non_snake_case)]
pub fn PortalHome(port: Arc<dyn PortalPort>, holding_slug: String) -> Element {
    let slug = holding_slug.clone();
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_records().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut picked_ver = use_signal(|| None::<i64>);
    let second = port.clone();
    let scope = use_resource(move || {
        let p = second.clone();
        async move {
            match picked.read().clone() {
                Some(id) => p.get_record_scope(&id).await,
                None => Ok(None),
            }
        }
    });
    let third = port.clone();
    let threads = use_resource(move || {
        let p = third.clone();
        async move {
            match picked.read().clone() {
                Some(id) => p.list_support_threads(&id).await,
                None => Ok(None),
            }
        }
    });
    let ev_port = port.clone();
    let evidence = use_resource(move || {
        let p = ev_port.clone();
        async move {
            match (picked.read().clone(), picked_ver.read().clone()) {
                (Some(id), Some(version)) => Some(p.list_evidence_sets(&id, version).await),
                (Some(_), None) => Some(Err(PortalError::Invalid(
                    "Reload the document before viewing its evidence files.".into(),
                ))),
                (None, _) => None,
            }
        }
    });
    let fourth = port.clone();
    let quick = use_resource(move || {
        let p = fourth.clone();
        async move { p.get_quick_access().await }
    });
    let note = use_signal(String::new);
    let attempt = use_signal(|| None::<RecordAttempt>);
    let failed = use_signal(|| None::<PortalError>);
    let notice = use_signal(|| None::<String>);
    let withdraw_reason = use_signal(String::new);
    let withdraw_attempt = use_signal(|| None::<WithdrawAttempt>);
    let withdraw_failed = use_signal(|| None::<PortalError>);
    let withdraw_notice = use_signal(|| None::<String>);
    let status_attempt = use_signal(|| None::<Vec<String>>);
    let status_error = use_signal(|| None::<PortalError>);
    let status_seen = use_signal(|| None::<String>);
    let upload_attempt = use_signal(|| None::<UploadAttempt>);
    let upload_failed = use_signal(|| None::<PortalError>);
    let upload_notice = use_signal(|| None::<String>);
    let picked_file = use_signal(|| None::<dioxus::html::FileData>);
    let upload_file = use_signal(|| None::<UploadFile>);
    let pick_failed = use_signal(|| None::<String>);
    let picked_read = use_resource(move || {
        let picked = picked_file;
        async move {
            match picked.read().clone() {
                Some(data) => {
                    let name = data.name();
                    let size = data.size();
                    match upload_media_type(&name, data.content_type().as_deref()) {
                        Some(media_type)
                            if (1..=(UPLOAD_MAX_BYTES as u64)).contains(&size) =>
                        {
                            match data.read_bytes().await {
                                Ok(bytes) => Ok(Some(UploadFile {
                                    name,
                                    media_type,
                                    bytes: Arc::new(bytes.to_vec()),
                                })),
                                Err(_) => Err(
                                    "The selected file could not be read.".to_owned()
                                ),
                            }
                        }
                        _ => Err(
                            "Select a PDF, image, or document between 1 byte and 10 MB."
                                .to_owned(),
                        ),
                    }
                }
                None => Ok(None),
            }
        }
    });
    use_effect(move || {
        match &*picked_read.read() {
            Some(Ok(Some(file))) => {
                if upload_file.read().as_ref() != Some(file) {
                    let mut current = upload_file;
                    current.set(Some(file.clone()));
                }
                if pick_failed.read().is_some() {
                    let mut failed = pick_failed;
                    failed.set(None);
                }
            }
            Some(Err(message)) => {
                if pick_failed.read().as_deref() != Some(message.as_str()) {
                    let mut failed = pick_failed;
                    failed.set(Some(message.clone()));
                }
            }
            _ => {}
        }
    });
    let quick_attempt = use_signal(|| None::<QuickAttempt>);
    let quick_failed = use_signal(|| None::<PortalError>);
    let quick_notice = use_signal(|| None::<String>);
    let support_attempt = use_signal(|| None::<SupportAckAttempt>);
    let support_failed = use_signal(|| None::<PortalError>);
    let support_failed_for = use_signal(|| None::<String>);
    let support_notice = use_signal(|| None::<ThreadAckMark>);
    let pins = use_signal(|| None::<Vec<String>>);
    let pick_seen = use_signal(|| None::<String>);
    use_effect(move || {
        let now = picked.read().clone();
        if now == pick_seen.read().clone() {
            return;
        }
        let mut seen = pick_seen;
        seen.set(now);
        let mut a = attempt;
        a.set(None);
        let mut f = failed;
        f.set(None);
        let mut m = notice;
        m.set(None);
        let mut n = note;
        n.set(String::new());
        let mut wa = withdraw_attempt;
        wa.set(None);
        let mut wf = withdraw_failed;
        wf.set(None);
        let mut wn = withdraw_notice;
        wn.set(None);
        let mut wr = withdraw_reason;
        wr.set(String::new());
        let mut sa = status_attempt;
        sa.set(None);
        let mut se = status_error;
        se.set(None);
        let mut ss = status_seen;
        ss.set(None);
        let mut ua = upload_attempt;
        ua.set(None);
        let mut uf = upload_failed;
        uf.set(None);
        let mut un = upload_notice;
        un.set(None);
        let mut pf = picked_file;
        pf.set(None);
        let mut fu = upload_file;
        fu.set(None);
        let mut pe = pick_failed;
        pe.set(None);
        let mut sta = support_attempt;
        sta.set(None);
        let mut stf = support_failed;
        stf.set(None);
        let mut stff = support_failed_for;
        stff.set(None);
        let mut stn = support_notice;
        stn.set(None);
    });
    use_effect(move || {
        if pins.read().is_some() {
            return;
        }
        let pref = match (*quick.read()).clone() {
            Some(Ok(pref)) => pref,
            _ => return,
        };
        let draft = match pref.pinned_ids.clone() {
            Some(ids) => ids,
            None => match (*list.read()).clone() {
                Some(Ok(page)) => page.pin_ids().into_iter().take(6).collect(),
                _ => return,
            },
        };
        let mut p = pins;
        p.set(Some(draft));
    });
    let fifth = port.clone();
    let run = use_resource(move || {
        let p = fifth.clone();
        async move {
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.submit_record_action(
                        &a.binding_id,
                        a.version,
                        &a.action,
                        &a.note,
                        &a.attachments,
                        &a.key,
                    )
                    .await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = attempt.read().clone() else {
            return;
        };
        let Some(Some((came_key, result))) = (*run.read()).clone() else {
            return;
        };
        if came_key != current.key {
            return;
        }
        if picked.read().as_deref() != Some(current.binding_id.as_str()) {
            let mut a = attempt;
            a.set(None);
            let mut f = failed;
            f.set(None);
            let mut m = notice;
            m.set(None);
            return;
        }
        match result {
            Ok(receipt) => {
                let mut a = attempt;
                a.set(None);
                let mut m = notice;
                m.set(Some(receipt_text(&receipt)));
                if receipt.action == "request_support" && note.read().trim() == current.note {
                    let mut n = note;
                    n.set(String::new());
                }
                let mut lst = list;
                lst.restart();
                let mut sc = scope;
                sc.restart();
                let mut th = threads;
                th.restart();
                let mut ev = evidence;
                ev.restart();
            }
            Err(error) => {
                if !retryable(&error) {
                    let mut a = attempt;
                    a.set(None);
                }
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    let sixth = port.clone();
    let quick_run = use_resource(move || {
        let p = sixth.clone();
        async move {
            match quick_attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.save_quick_access(a.pinned_ids.as_deref(), a.expected_version, &a.key)
                        .await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = quick_attempt.read().clone() else {
            return;
        };
        let Some(Some((came_key, result))) = (*quick_run.read()).clone() else {
            return;
        };
        if came_key != current.key {
            return;
        }
        match result {
            Ok(_) => {
                let mut a = quick_attempt;
                a.set(None);
                let mut m = quick_notice;
                m.set(Some("Quick access saved.".to_owned()));
                let mut p = pins;
                p.set(None);
                let mut q = quick;
                q.restart();
            }
            Err(error) => {
                if !retryable(&error) {
                    let mut a = quick_attempt;
                    a.set(None);
                }
                let mut f = quick_failed;
                f.set(Some(error));
            }
        }
    });
    let w_port = port.clone();
    let withdraw_run = use_resource(move || {
        let p = w_port.clone();
        async move {
            match withdraw_attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.withdraw_evidence(&a.link_id, &a.reason, &a.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = withdraw_attempt.read().clone() else {
            return;
        };
        let Some(Some((came_key, result))) = (*withdraw_run.read()).clone() else {
            return;
        };
        if came_key != current.key {
            return;
        }
        match result {
            Ok(_) => {
                let mut a = withdraw_attempt;
                a.set(None);
                let mut f = withdraw_failed;
                f.set(None);
                let mut m = withdraw_notice;
                m.set(Some("Evidence file withdrawn.".to_owned()));
                if withdraw_reason.read().trim() == current.reason {
                    let mut r = withdraw_reason;
                    r.set(String::new());
                }
                let mut ev = evidence;
                ev.restart();
            }
            Err(error) => {
                if !retryable(&error) {
                    let mut a = withdraw_attempt;
                    a.set(None);
                }
                let mut f = withdraw_failed;
                f.set(Some(error));
            }
        }
    });
    let s_port = port.clone();
    let status_run = use_resource(move || {
        let p = s_port.clone();
        async move {
            match status_attempt.read().clone() {
                Some(ids) => {
                    let mut done: Vec<LinkStatus> = Vec::new();
                    let mut first_error: Option<PortalError> = None;
                    for id in &ids {
                        match p.get_evidence_status(id).await {
                            Ok(status) => done.push(status),
                            Err(error) => {
                                if first_error.is_none() {
                                    first_error = Some(error);
                                }
                            }
                        }
                    }
                    Some((ids.join("\u{1f}"), done, first_error))
                }
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(binding_id) = picked.read().clone() else {
            return;
        };
        let Some(version) = picked_ver.read().clone() else {
            return;
        };
        let Some(Ok(sets)) = (*evidence.read()).clone().flatten() else {
            return;
        };
        let ids = evidence_refresh_ids(&sets);
        if ids.is_empty() {
            return;
        }
        let key = evidence_refresh_key(&binding_id, version, &ids);
        if status_seen.read().as_deref() == Some(key.as_str()) || status_attempt.read().is_some() {
            return;
        }
        let mut seen = status_seen;
        seen.set(Some(key));
        let mut a = status_attempt;
        a.set(Some(ids));
        let mut f = status_error;
        f.set(None);
    });
    use_effect(move || {
        let Some(current) = status_attempt.read().clone() else {
            return;
        };
        let Some(Some((came_key, done, first_error))) = (*status_run.read()).clone() else {
            return;
        };
        if came_key != current.join("\u{1f}") {
            return;
        }
        let mut a = status_attempt;
        a.set(None);
        if done.is_empty() {
            let mut f = status_error;
            f.set(first_error);
        } else {
            let mut ev = evidence;
            ev.restart();
        }
    });
    let u_port = port.clone();
    let upload_run = use_resource(move || {
        let p = u_port.clone();
        async move {
            match upload_attempt.read().clone() {
                Some(a) => {
                    let ready: Result<EvidenceReservation, PortalError> = async {
                        let set_id = match &a.set_id {
                            Some(id) => Ok(id.clone()),
                            None => p.create_evidence_set(&a.binding_id, a.version, &a.create_key)
                                .await
                                .map(|set| set.id),
                        }?;
                        let reserve_key = evidence_reserve_key(&set_id, &a.file);
                        p.reserve_evidence_file(
                            &set_id,
                            &a.file.name,
                            &a.file.media_type,
                            a.file.bytes.len() as i64,
                            &reserve_key,
                        )
                        .await
                    }
                    .await;
                    let result = match ready {
                        Ok(reservation) => p
                            .upload_evidence_file(
                                &reservation,
                                &a.file.media_type,
                                &a.file.bytes,
                            )
                            .await
                            .map(|_| ()),
                        Err(error) => Err(error),
                    };
                    Some((a.create_key.clone(), result))
                }
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = upload_attempt.read().clone() else {
            return;
        };
        let Some(Some((came_key, result))) = (*upload_run.read()).clone() else {
            return;
        };
        if came_key != current.create_key {
            return;
        }
        match result {
            Ok(_) => {
                let mut a = upload_attempt;
                a.set(None);
                let mut f = upload_failed;
                f.set(None);
                let mut m = upload_notice;
                m.set(Some(
                    "Evidence file uploaded. It will be attached when its security scan passes."
                        .to_owned(),
                ));
                let same_file = upload_file.read().as_ref().is_some_and(|file| {
                    file.name == current.file.name
                        && file.media_type == current.file.media_type
                        && file.bytes.len() == current.file.bytes.len()
                });
                if same_file {
                    let mut fu = upload_file;
                    fu.set(None);
                    let mut pf = picked_file;
                    pf.set(None);
                }
                let mut ev = evidence;
                ev.restart();
            }
            Err(error) => {
                if !retryable(&error) {
                    let mut a = upload_attempt;
                    a.set(None);
                }
                let mut f = upload_failed;
                f.set(Some(error));
            }
        }
    });
    let seventh = port.clone();
    let support_run = use_resource(move || {
        let p = seventh.clone();
        async move {
            match support_attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.acknowledge_support(
                        &a.binding_id,
                        a.version,
                        &a.request_id,
                        &a.response_id,
                        a.response_version,
                        &a.note,
                        &a.key,
                    )
                    .await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = support_attempt.read().clone() else {
            return;
        };
        let Some(Some((came_key, result))) = (*support_run.read()).clone() else {
            return;
        };
        if came_key != current.key {
            return;
        }
        match result {
            Ok(receipt) => {
                let mut a = support_attempt;
                a.set(None);
                let mut f = support_failed;
                f.set(None);
                let mut ff = support_failed_for;
                ff.set(None);
                let mut n = support_notice;
                n.set(Some((
                    receipt.request_id.clone(),
                    receipt.response_id.clone(),
                    receipt.response_version,
                )));
                let mut th = threads;
                th.restart();
                let mut sc = scope;
                sc.restart();
                let mut lst = list;
                lst.restart();
            }
            Err(error) => {
                if !retryable(&error) {
                    let mut a = support_attempt;
                    a.set(None);
                }
                let mut ff = support_failed_for;
                ff.set(Some(current.request_id.clone()));
                let mut f = support_failed;
                f.set(Some(error));
            }
        }
    });
    let page_value = list.read();
    let retry_list = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
    });
    let retry_scope = Callback::new(move |_: ()| {
        let mut s = scope;
        s.restart();
    });
    let retry_threads = Callback::new(move |_: ()| {
        let mut t = threads;
        t.restart();
    });
    let retry_evidence = Callback::new(move |_: ()| {
        let mut e = evidence;
        e.restart();
    });
    let retry_quick = Callback::new(move |_: ()| {
        let mut q = quick;
        q.restart();
    });
    let slug_now = slug.clone();
    rsx! {
        div { class: "ptl-root",
            style { "{CSS}" }
            {head("Customer documents", &slug)}
            p { class: "ptl-muted", "Only documents explicitly approved for your verified account are shown. Each view is recorded in the access audit." }
            a { href: "/customer-portal/{escape(&slug)}/tickets", "Support tickets" }
            match view(page_value.as_ref()) {
                View::Wait => rsx! { p { class: "ptl-muted", "Loading your documents…" } },
                View::Fail(error) => fail_block(error, retry_list),
                View::Ready(page) => {
                    let rows = record_rows(page);
                    let picked_id = picked.read().clone();
                    let picked_record = page.items.iter().find(|record| Some(&record.binding_id) == picked_id.as_ref()).cloned();
                    let scope_value = scope.read();
                    let threads_value = threads.read();
                    let quick_value = quick.read();
                    let pins_now = pins.read().clone();
                    let quick_busy = quick_attempt.read().is_some();
                    let quick_held = quick_busy && quick_failed.read().as_ref().is_some_and(retryable);
                    let detail = match (&picked_record, picked_id.is_some()) {
                        (Some(record), _) => {
                            let evidence_value = (*evidence.read()).clone().flatten();
                            let (evidence_sets, evidence_loading, evidence_error) =
                                match view(evidence_value.as_ref()) {
                                    View::Wait => (Vec::new(), true, None),
                                    View::Fail(error) => (Vec::new(), false, Some(error.clone())),
                                    View::Ready(sets) => (sets.clone(), false, status_error.read().clone()),
                                };
                            let record_ack = record.clone();
                            let mut att_ack = attempt;
                            let mut fail_ack = failed;
                            let mut notice_ack = notice;
                            let on_ack = Callback::new(move |_: ()| {
                                arm_record(&mut att_ack, &mut fail_ack, &mut notice_ack, &record_ack, "acknowledge_delivery", String::new(), Vec::new());
                            });
                            let record_note = record.clone();
                            let mut att_sup = attempt;
                            let mut fail_sup = failed;
                            let mut notice_sup = notice;
                            let note_now = note.read().clone();
                            let attach_now = evidence_attach(&evidence_sets);
                            let pending_now = evidence_pending(&evidence_sets);
                            let on_support = Callback::new(move |_: ()| {
                                if note_ok(&note_now) && !pending_now {
                                    arm_record(&mut att_sup, &mut fail_sup, &mut notice_sup, &record_note, "request_support", note_now.trim().to_owned(), attach_now.clone());
                                }
                            });
                            let held_withdraw = withdraw_attempt;
                            let fail_withdraw = withdraw_failed;
                            let notice_withdraw = withdraw_notice;
                            let reason_now = withdraw_reason;
                            let on_withdraw = Callback::new(move |link_id: String| {
                                if held_withdraw
                                    .read()
                                    .as_ref()
                                    .is_some_and(|held| held.link_id == link_id)
                                {
                                    let mut r = withdraw_run;
                                    r.restart();
                                } else if withdraw_ok(&reason_now.read()) {
                                    let reason = reason_now.read().trim().to_owned();
                                    let mut a = held_withdraw;
                                    a.set(Some(WithdrawAttempt {
                                        key: withdraw_key(&link_id, &reason),
                                        link_id,
                                        reason,
                                    }));
                                    let mut f = fail_withdraw;
                                    f.set(None);
                                    let mut m = notice_withdraw;
                                    m.set(None);
                                }
                            });
                            let record_up = record.clone();
                            let sets_up = evidence_sets.clone();
                            let held_upload = upload_attempt;
                            let fail_upload = upload_failed;
                            let notice_upload = upload_notice;
                            let file_sig = upload_file;
                            let on_upload = Callback::new(move |_: ()| {
                                if held_upload.read().is_some() {
                                    return;
                                }
                                let Some(file) = file_sig.read().clone() else {
                                    return;
                                };
                                if !upload_file_ok(&file) {
                                    return;
                                }
                                let mut a = held_upload;
                                a.set(Some(UploadAttempt {
                                    binding_id: record_up.binding_id.clone(),
                                    version: record_up.binding_version,
                                    set_id: evidence_set_for_upload(
                                        &sets_up,
                                        record_up.binding_version,
                                    ),
                                    create_key: evidence_create_key(
                                        &record_up.binding_id,
                                        record_up.binding_version,
                                    ),
                                    file,
                                }));
                                let mut f = fail_upload;
                                f.set(None);
                                let mut n = notice_upload;
                                n.set(None);
                            });
                            let picked_sig = picked_file;
                            let pick_read = picked_read;
                            let pick_fail = pick_failed;
                            let on_upload_pick =
                                Callback::new(move |data: dioxus::html::FileData| {
                                    let mut p = picked_sig;
                                    p.set(Some(data));
                                    let mut r = pick_read;
                                    r.restart();
                                    let mut e = pick_fail;
                                    e.set(None);
                                });
                            let upload_failed_now = pick_failed
                                .read()
                                .clone()
                                .map(PortalError::Invalid)
                                .or_else(|| upload_failed.read().clone());
                            let record_ack_thread = record.clone();
                            let threads_ack: Vec<Thread> = match view(threads_value.as_ref()) {
                                View::Ready(found) => found.clone().unwrap_or_default(),
                                _ => Vec::new(),
                            };
                            let support_allowed = matches!(scope_value.as_ref(), Some(Ok(Some(_))));
                            let open_ack = record_open(&record_ack_thread);
                            let held_support = support_attempt;
                            let fail_support = support_failed;
                            let fail_for_support = support_failed_for;
                            let notice_support = support_notice;
                            let on_support_ack = Callback::new(move |request_id: String| {
                                if held_support
                                    .read()
                                    .as_ref()
                                    .is_some_and(|held| held.request_id == request_id)
                                {
                                    let mut r = support_run;
                                    r.restart();
                                    return;
                                }
                                if held_support.read().is_some() {
                                    return;
                                }
                                let Some(thread) = threads_ack
                                    .iter()
                                    .find(|candidate| candidate.request_id == request_id)
                                else {
                                    return;
                                };
                                if !support_ack_ready(open_ack, support_allowed, thread) {
                                    return;
                                }
                                let Some(response) = thread.response.as_ref() else {
                                    return;
                                };
                                let mut a = held_support;
                                a.set(Some(SupportAckAttempt {
                                    binding_id: record_ack_thread.binding_id.clone(),
                                    version: record_ack_thread.binding_version,
                                    request_id: request_id.clone(),
                                    response_id: response.id.clone(),
                                    response_version: response.version,
                                    note: String::new(),
                                    key: support_ack_key(&request_id, &response.id, response.version),
                                }));
                                let mut f = fail_support;
                                f.set(None);
                                let mut ff = fail_for_support;
                                ff.set(None);
                                let mut n = notice_support;
                                n.set(None);
                            });
                            let (scope_opt, scope_node): (Option<BindingScope>, Element) = match view(scope_value.as_ref()) {
                                View::Wait => (None, rsx! { p { class: "ptl-muted", "Opening document…" } }),
                                View::Fail(error) => (None, fail_block(error, retry_scope)),
                                View::Ready(scope) => (scope.clone(), rsx! {}),
                            };
                            let (thread_list, threads_loading, threads_error) = match view(threads_value.as_ref()) {
                                View::Wait => (Vec::new(), true, None),
                                View::Fail(error) => (Vec::new(), false, Some(error.clone())),
                                View::Ready(threads) => (threads.clone().unwrap_or_default(), false, None),
                            };
                            rsx! {
                                {scope_node}
                                if scope_value.is_some() || matches!(view(scope_value.as_ref()), View::Ready(_)) {
                                    RecordDetail {
                                        slug: slug_now.clone(),
                                        record: record.clone(),
                                        scope: scope_opt,
                                        threads: thread_list,
                                        threads_loading,
                                        threads_error,
                                        support_attempt: support_attempt.read().clone(),
                                        support_failed: support_failed.read().clone(),
                                        support_failed_for: support_failed_for.read().clone(),
                                        support_notice: support_notice.read().clone(),
                                        on_support_ack,
                                        evidence: evidence_sets,
                                        evidence_loading,
                                        evidence_error,
                                        evidence_refreshing: status_attempt.read().is_some(),
                                        withdraw_reason,
                                        withdraw_attempt: withdraw_attempt.read().clone(),
                                        withdraw_failed: withdraw_failed.read().clone(),
                                        withdraw_notice: withdraw_notice.read().clone(),
                                        note,
                                        attempt: attempt.read().clone(),
                                        failed: failed.read().clone(),
                                        notice: notice.read().clone(),
                                        on_ack,
                                        on_support,
                                        on_retry: Callback::new(move |_: ()| { let mut r = run; r.restart(); }),
                                        on_retry_threads: retry_threads,
                                        on_retry_evidence: retry_evidence,
                                        on_withdraw,
                                        upload_available: port.upload_available(),
                                        upload_file: upload_file.read().clone(),
                                        upload_attempt: upload_attempt.read().clone(),
                                        upload_failed: upload_failed_now,
                                        upload_notice: upload_notice.read().clone(),
                                        on_upload_pick,
                                        on_upload,
                                        on_retry_upload: Callback::new(move |_: ()| { let mut r = upload_run; r.restart(); }),
                                    }
                                }
                            }
                        }
                        _ => rsx! {},
                    };
                    rsx! {
                        section { class: "ptl-card", aria_label: "Quick access",
                            h2 { class: "ptl-h2", "Quick access" }
                            match view(quick_value.as_ref()) {
                                View::Wait => rsx! { p { class: "ptl-muted", "Loading quick access…" } },
                                View::Fail(error) => fail_block(error, retry_quick),
                                View::Ready(pref) => {
                                    let draft = pins_now.clone().unwrap_or_default();
                                    let expected = pref.version;
                                    rsx! {
                                        div { class: "ptl-pins",
                                            for record in &page.items {
                                                {
                                                    let pin_id = record.pin_id();
                                                    let pressed = draft.contains(&pin_id);
                                                    let full = !pressed && draft.len() >= 6;
                                                    rsx! {
                                                        button {
                                                            key: "pin-{pin_id}",
                                                            class: "ptl-pin",
                                                            aria_pressed: "{pressed}",
                                                            disabled: quick_busy || full,
                                                            onclick: move |_| {
                                                                let mut cur = pins;
                                                                let now = cur.read().clone().unwrap_or_default();
                                                                let next = if now.contains(&pin_id) {
                                                                    now.iter().filter(|id| *id != &pin_id).cloned().collect::<Vec<String>>()
                                                                } else if now.len() < 6 {
                                                                    let mut grown = now.clone();
                                                                    grown.push(pin_id.clone());
                                                                    grown
                                                                } else {
                                                                    now.clone()
                                                                };
                                                                cur.set(Some(next));
                                                                let mut n = quick_notice;
                                                                n.set(None);
                                                            },
                                                            "{record.number}"
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                        div { class: "ptl-action-row",
                                            button {
                                                class: "ptl-btn",
                                                disabled: quick_busy || pins_now.is_none(),
                                                onclick: move |_| {
                                                    let mut a = quick_attempt;
                                                    a.set(Some(QuickAttempt {
                                                        pinned_ids: pins_now.clone(),
                                                        expected_version: expected,
                                                        key: quick_access_key(pins_now.as_deref(), expected),
                                                    }));
                                                    let mut f = quick_failed;
                                                    f.set(None);
                                                    let mut n = quick_notice;
                                                    n.set(None);
                                                },
                                                if quick_busy { "Saving…" } else { "Save quick access" }
                                            }
                                            if quick_held {
                                                button {
                                                    class: "ptl-btn ptl-btn-ghost",
                                                    onclick: move |_| { let mut r = quick_run; r.restart(); },
                                                    "Retry save"
                                                }
                                            }
                                        }
                                        if let Some(message) = quick_notice.read().as_ref() {
                                            p { class: "ptl-notice", role: "status", "{message}" }
                                        }
                                        if let Some(error) = quick_failed.read().as_ref() {
                                            p { class: "ptl-error", role: "alert", "{error_line(error)}" }
                                        }
                                    }
                                }
                            }
                        }
                        main { id: "ptl-records",
                            if rows.is_empty() {
                                div { class: "ptl-empty",
                                    p { class: "ptl-empty-title", "No approved documents yet" }
                                    p { class: "ptl-muted", "Documents approved for your verified account will appear here." }
                                }
                            } else {
                                ul { class: "ptl-rows",
                                    for row in rows {
                                        li { key: "{row.id}",
                                            button {
                                                class: if picked_id.as_deref() == Some(row.id.as_str()) { "ptl-row ptl-row-active" } else { "ptl-row" },
                                                aria_current: if picked_id.as_deref() == Some(row.id.as_str()) { "true" } else { "false" },
                                                onclick: move |_| {
                                                    picked.set(Some(row.id.clone()));
                                                    picked_ver.set(Some(row.version));
                                                },
                                                span {
                                                    span { class: "ptl-row-title", "{row.title}" }
                                                    span { class: "ptl-row-sub", "{row.sub}" }
                                                }
                                                span { class: "ptl-row-amount", "{row.amount}" }
                                            }
                                        }
                                    }
                                }
                            }
                            {detail}
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn TicketList(port: Arc<dyn PortalPort>, holding_slug: String) -> Element {
    let slug = holding_slug.clone();
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.list_tickets().await }
    });
    let attempt = use_signal(|| None::<TicketAttempt>);
    let failed = use_signal(|| None::<PortalError>);
    let failed_for = use_signal(|| None::<String>);
    let notice_for = use_signal(|| None::<TicketAckMark>);
    let notes = use_signal(HashMap::<String, String>::new);
    let second = port.clone();
    let run = use_resource(move || {
        let p = second.clone();
        async move {
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.acknowledge_ticket(&a.item_id, a.version, &a.response_id, a.response_version, &a.note, &a.key)
                        .await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = attempt.read().clone() else {
            return;
        };
        let Some(Some((came_key, result))) = (*run.read()).clone() else {
            return;
        };
        if came_key != current.key {
            return;
        }
        match result {
            Ok(receipt) => {
                let mut a = attempt;
                a.set(None);
                let mut f = failed;
                f.set(None);
                let mut ff = failed_for;
                ff.set(None);
                let mut n = notice_for;
                n.set(Some((
                    current.item_id.clone(),
                    receipt.response_id.clone(),
                    receipt.response_version,
                )));
                let mut notes_now = notes;
                let mut next = (*notes_now.read()).clone();
                next.remove(&current.item_id);
                notes_now.set(next);
                let mut lst = list;
                lst.restart();
            }
            Err(error) => {
                if !retryable(&error) {
                    let mut a = attempt;
                    a.set(None);
                }
                let mut ff = failed_for;
                ff.set(Some(current.item_id.clone()));
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    let page_value = list.read();
    let retry_list = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
    });
    let slug_now = slug.clone();
    rsx! {
        div { class: "ptl-root",
            style { "{CSS}" }
            {head("Support tickets", &slug)}
            p { class: "ptl-muted", "Only the public case summary and responses explicitly approved for your verified account appear here. Staff notes and original private files are not shared." }
            a { href: "/customer-portal/{escape(&slug_now)}", "Customer documents" }
            match view(page_value.as_ref()) {
                View::Wait => rsx! { p { class: "ptl-muted", "Loading your tickets…" } },
                View::Fail(error) => fail_block(error, retry_list),
                View::Ready(projection) => {
                    let busy = attempt.read().is_some();
                    rsx! {
                        if !projection.schema_available {
                            p { class: "ptl-muted", role: "status", "Support ticket access is not ready. Contact your administrator to finish setup." }
                        }
                        if projection.items.is_empty() {
                            if projection.schema_available {
                                p { class: "ptl-muted", "No support tickets have been approved for this verified account." }
                            }
                        } else {
                            for item in &projection.items {
                                {ticket_card(item, &slug_now, notes, attempt, failed.read().clone(), failed_for.read().clone(), notice_for.read().clone(), busy, projection.schema_available)}
                            }
                        }
                    }
                }
            }
            if attempt.read().is_some() {
                p { class: "ptl-muted", role: "status", "Sending acknowledgement…" }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn TicketRecord(port: Arc<dyn PortalPort>, holding_slug: String, binding_id: String) -> Element {
    let slug = holding_slug.clone();
    let first = port.clone();
    let want = binding_id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move { p.get_ticket(&want).await }
    });
    let second = port.clone();
    let list = use_resource(move || {
        let p = second.clone();
        async move { p.list_tickets().await }
    });
    let attempt = use_signal(|| None::<TicketAttempt>);
    let failed = use_signal(|| None::<PortalError>);
    let failed_for = use_signal(|| None::<String>);
    let notice_for = use_signal(|| None::<TicketAckMark>);
    let notes = use_signal(HashMap::<String, String>::new);
    let third = port.clone();
    let run = use_resource(move || {
        let p = third.clone();
        async move {
            match attempt.read().clone() {
                Some(a) => Some((
                    a.key.clone(),
                    p.acknowledge_ticket(&a.item_id, a.version, &a.response_id, a.response_version, &a.note, &a.key)
                        .await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = attempt.read().clone() else {
            return;
        };
        let Some(Some((came_key, result))) = (*run.read()).clone() else {
            return;
        };
        if came_key != current.key {
            return;
        }
        match result {
            Ok(receipt) => {
                let mut a = attempt;
                a.set(None);
                let mut f = failed;
                f.set(None);
                let mut ff = failed_for;
                ff.set(None);
                let mut n = notice_for;
                n.set(Some((
                    current.item_id.clone(),
                    receipt.response_id.clone(),
                    receipt.response_version,
                )));
                let mut notes_now = notes;
                let mut next = (*notes_now.read()).clone();
                next.remove(&current.item_id);
                notes_now.set(next);
                let mut one = record;
                one.restart();
                let mut lst = list;
                lst.restart();
            }
            Err(error) => {
                if !retryable(&error) {
                    let mut a = attempt;
                    a.set(None);
                }
                let mut ff = failed_for;
                ff.set(Some(current.item_id.clone()));
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let retry_list = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
    });
    let slug_now = slug.clone();
    let record_value = record.read();
    let list_value = list.read();
    rsx! {
        div { class: "ptl-root",
            style { "{CSS}" }
            {head("Support ticket", &slug)}
            p { class: "ptl-muted", "Only the public case summary and responses explicitly approved for your verified account appear here. Staff notes and original private files are not shared." }
            a { href: "/customer-portal/{escape(&slug_now)}/tickets", "Support tickets" }
            match view(list_value.as_ref()) {
                View::Wait => rsx! { p { class: "ptl-muted", "Loading your tickets…" } },
                View::Fail(error) => fail_block(error, retry_list),
                View::Ready(projection) => {
                    let busy = attempt.read().is_some();
                    rsx! {
                        if !projection.schema_available {
                            p { class: "ptl-muted", role: "status", "Support ticket access is not ready. Contact your administrator to finish setup." }
                        }
                        match view(record_value.as_ref()) {
                            View::Wait => rsx! { p { class: "ptl-muted", "Loading this ticket…" } },
                            View::Fail(error) => fail_block(error, retry_record),
                            View::Ready(Some(item)) => {
                                {ticket_card(item, &slug_now, notes, attempt, failed.read().clone(), failed_for.read().clone(), notice_for.read().clone(), busy, projection.schema_available)}
                            }
                            View::Ready(None) => rsx! {
                                div { class: "ptl-empty", role: "status",
                                    p { class: "ptl-empty-title", "Ticket not found" }
                                    p { class: "ptl-muted", "This ticket is not approved for your verified account, or it may belong to another holding." }
                                }
                            },
                        }
                    }
                }
            }
            if attempt.read().is_some() {
                p { class: "ptl-muted", role: "status", "Sending acknowledgement…" }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn ticket_card(
    item: &TicketItem,
    slug: &str,
    notes: Signal<HashMap<String, String>>,
    mut attempt: Signal<Option<TicketAttempt>>,
    failed: Option<PortalError>,
    failed_for: Option<String>,
    notice_for: Option<TicketAckMark>,
    busy: bool,
    schema_available: bool,
) -> Element {
    let acknowledged = ticket_acked(item, notice_for.as_ref());
    let ack_ready = ticket_ack_ready(schema_available, item) && !acknowledged;
    let marked = notice_for.as_ref().is_some_and(|(item_id, response_id, version)| {
        item_id == &item.id
            && item
                .response
                .as_ref()
                .is_some_and(|response| &response.id == response_id && response.version == *version)
    });
    let item_id = item.id.clone();
    let note_value = notes.read().get(&item_id).cloned().unwrap_or_default();
    let note_valid = note_ok(&note_value);
    let show_error = failed_for.as_deref() == Some(item.id.as_str());
    let mine = attempt.read().as_ref().is_some_and(|held_attempt| held_attempt.item_id == item.id);
    let held = show_error && mine;
    let other_busy = busy && !mine;
    let response = item.response.clone();
    let files: Vec<(String, String)> = item
        .shared_files
        .iter()
        .map(|file| (file.link_id.clone(), file.label.clone()))
        .collect();
    rsx! {
        article { class: "ptl-card", aria_label: "Ticket {item.ticket_id}",
            h2 { class: "ptl-h2", "{item.subject}" }
            p { class: "ptl-muted", "{item.customer_name} · {item.ticket_id} · v{item.version}" }
            p { class: "ptl-pre", "{item.summary}" }
            dl { class: "ptl-fields",
                div { class: "ptl-field", dt { "Access expires" } dd { "{item.expires_at}" } }
            }
            if !files.is_empty() {
                h3 { class: "ptl-h3", "Approved file previews" }
                for (link_id, label) in &files {
                    a {
                        class: "ptl-file",
                        href: "{ticket_file_href(slug, &item.id, link_id)}",
                        target: "_blank",
                        rel: "noopener noreferrer",
                        "{label} · sanitized preview"
                    }
                }
            }
            match &response {
                Some(response) => {
                    let ack_id = item.id.clone();
                    let ack_version = item.version;
                    let ack_response_id = response.id.clone();
                    let ack_response_version = response.version;
                    rsx! {
                    h3 { class: "ptl-h3", "Company response · revision {response.version}" }
                    p { class: "ptl-pre", "{response.message}" }
                    p { class: "ptl-muted", "Published {response.published_at}" }
                    if let Some(at) = item.acknowledged_at {
                        p { class: "ptl-muted", role: "status", "Acknowledged {at}" }
                    }
                    form {
                        onsubmit: move |event| event.prevent_default(),
                        label { class: "ptl-label", r#for: "ptl-ack-note-{item.id}", "Optional acknowledgement note" }
                        textarea {
                            id: "ptl-ack-note-{item.id}",
                            class: "ptl-input",
                            maxlength: "500",
                            rows: "3",
                            value: "{note_value}",
                            disabled: busy || !ack_ready,
                            oninput: move |event| {
                                let mut map = notes;
                                let mut next = (*map.read()).clone();
                                next.insert(item_id.clone(), event.value());
                                map.set(next);
                            },
                        }
                        if !note_valid {
                            p { class: "ptl-error", role: "alert", "Record a note of at most 500 characters." }
                        }
                        div { class: "ptl-action-row",
                            button {
                                class: "ptl-btn",
                                type: "button",
                                disabled: other_busy || !ack_ready || !note_valid,
                                onclick: move |_| {
                                    let note_text = notes.read().get(&ack_id).cloned().unwrap_or_default().trim().to_owned();
                                    if note_ok(&note_text) {
                                        attempt.set(Some(TicketAttempt {
                                            item_id: ack_id.clone(),
                                            version: ack_version,
                                            response_id: ack_response_id.clone(),
                                            response_version: ack_response_version,
                                            key: ticket_ack_key(&ack_id, &ack_response_id, ack_response_version, &note_text),
                                            note: note_text,
                                        }));
                                    }
                                },
                                if acknowledged { "Acknowledged" } else if held { "Retry acknowledgement" } else { "Acknowledge this response" }
                            }
                        }
                    }
                    }
                },
                None => rsx! { p { class: "ptl-muted", "The company has not published a response yet." } },
            }
            if marked {
                p { class: "ptl-notice", role: "status", "Your acknowledgement was recorded." }
            }
            if show_error {
                if let Some(error) = &failed {
                    p { class: "ptl-error", role: "alert", "{error_line(error)}" }
                }
                if held {
                    p { class: "ptl-muted", "The original acknowledgement has no confirmed result. Retry it exactly as submitted." }
                }
            }
        }
    }
}

#[derive(Clone)]
pub struct SignupIntent {
    token: String,
    name: String,
    password: String,
    key: String,
}

impl std::fmt::Debug for SignupIntent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SignupIntent")
            .field("token", &"<redacted>")
            .field("name", &self.name)
            .field("password", &"<redacted>")
            .field("key", &"<redacted>")
            .finish()
    }
}

#[derive(Clone)]
pub struct AcceptIntent {
    token: String,
    key: String,
}

impl std::fmt::Debug for AcceptIntent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AcceptIntent")
            .field("token", &"<redacted>")
            .field("key", &"<redacted>")
            .finish()
    }
}

enum EnrollView {
    Idle,
    Sending,
    Failed(PortalError),
    SignedUp,
    Accepted(String),
}

fn enroll_view(intent: &Option<SignupIntent>, signup: &Option<Result<(), PortalError>>, accept: &Option<Result<String, PortalError>>, accept_armed: bool) -> EnrollView {
    if let Some(Ok(url)) = accept {
        return EnrollView::Accepted(url.clone());
    }
    if accept_armed && accept.is_none() {
        return EnrollView::Sending;
    }
    if let Some(Err(error)) = accept {
        return EnrollView::Failed(error.clone());
    }
    match (intent, signup) {
        (_, Some(Ok(()))) => EnrollView::SignedUp,
        (_, Some(Err(error))) => EnrollView::Failed(error.clone()),
        (Some(_), None) => EnrollView::Sending,
        _ => EnrollView::Idle,
    }
}

#[allow(non_snake_case)]
pub fn EnrollForm(port: Arc<dyn PortalPort>, token: String, verified: bool) -> Element {
    let mut name = use_signal(String::new);
    let mut password = use_signal(String::new);
    let intent = use_signal(|| None::<SignupIntent>);
    let accept_intent = use_signal(|| None::<AcceptIntent>);
    let first = port.clone();
    let signup_run = use_resource(move || {
        let p = first.clone();
        async move {
            match intent.read().clone() {
                Some(current) => Some(p.enroll_signup_with_key(&current.token, &current.name, &current.password, &current.key).await),
                None => None,
            }
        }
    });
    let second = port.clone();
    let accept_run = use_resource(move || {
        let p = second.clone();
        async move {
            match accept_intent.read().clone() {
                Some(current) => Some(p.enroll_accept_with_key(&current.token, &current.key).await),
                None => None,
            }
        }
    });
    let signup_value = (*signup_run.read()).clone().flatten();
    let accept_value = (*accept_run.read()).clone().flatten();
    use_effect(move || {
        if let Some(Some(Err(error))) = (*accept_run.read()).clone() {
            if !retryable(&error) {
                let mut t = accept_intent;
                t.set(None);
            }
        }
    });
    let view = enroll_view(&intent.read(), &signup_value, &accept_value, accept_intent.read().is_some());
    let name_now = name.read().clone();
    let password_now = password.read().clone();
    let name_error = if name_now.trim().is_empty() || name_ok(&name_now) { None } else { Some("Enter your name (up to 100 characters).") };
    let password_error = if password_now.is_empty() || password_ok(&password_now) { None } else { Some("Choose a password of 12 to 200 characters.") };
    let armed = signup_ok(&token, &name_now, &password_now);
    let token_submit = token.clone();
    let on_signup = Callback::new(move |_: ()| {
        let candidate = SignupIntent {
            token: token_submit.clone(),
            name: name.read().trim().to_owned(),
            password: password.read().clone(),
            key: signup_key(token_submit.as_str(), name.read().trim(), &password.read()),
        };
        if signup_ok(&candidate.token, &candidate.name, &candidate.password) {
            let mut it = intent;
            it.set(Some(candidate));
            let mut pw = password;
            pw.set(String::new());
        }
    });
    let token_accept = token.clone();
    let on_accept = Callback::new(move |_: ()| {
        if !token_accept.is_empty()
            && token_accept.chars().count() <= 2048
            && !token_accept.chars().any(char::is_control)
        {
            let mut t = accept_intent;
            t.set(Some(AcceptIntent {
                key: accept_key(&token_accept),
                token: token_accept.clone(),
            }));
        }
    });
    let retry = Callback::new(move |_: ()| {
        let mut s = signup_run;
        s.restart();
        let mut a = accept_run;
        a.restart();
    });
    rsx! {
        div { class: "ptl-root",
            style { "{CSS}" }
            {head("Accept Customer Portal invitation", "")}
            if token.is_empty() {
                div { class: "ptl-empty", role: "alert",
                    p { class: "ptl-empty-title", "Invitation link required" }
                    p { class: "ptl-muted", "Open the complete private invitation link from your email. The link is removed from the address bar after it is read." }
                }
            } else {
                match &view {
                    EnrollView::Accepted(url) => rsx! {
                        div { class: "ptl-card", role: "status",
                            p { class: "ptl-empty-title", "Invitation accepted" }
                            p { class: "ptl-muted", "You can now open the Customer Portal for this approved document." }
                            a { href: "{url}", "Open Customer Portal" }
                        }
                    },
                    EnrollView::Sending => rsx! {
                        p { class: "ptl-muted", role: "status", "Working…" }
                    },
                    EnrollView::Idle | EnrollView::Failed(_) | EnrollView::SignedUp => rsx! {
                        if verified {
                            p { class: "ptl-muted", role: "status", "Your email verification step is complete. Sign in with the invited account, then accept the invitation." }
                        }
                        if let EnrollView::Failed(error) = &view {
                            {fail_block(error, retry)}
                            if verification_delivery_failed(error) {
                                p { class: "ptl-muted", role: "status",
                                    "If an account was created, request a fresh verification email for the invited address from "
                                    a { href: "/verify-email", "Resend verification email" }
                                    "."
                                }
                            }
                        }
                        if let EnrollView::SignedUp = &view {
                            p { class: "ptl-notice", role: "status", "Check the invited email address and verify your account. Then reopen this invitation link and sign in to accept it." }
                        }
                        section { class: "ptl-card", aria_label: "Create the invited account",
                            h2 { class: "ptl-h2", "Create the invited account" }
                            p { class: "ptl-muted", "The account email is fixed to the address that received this invitation. After email verification, reopen the invitation and sign in before accepting." }
                            form {
                                onsubmit: move |event| {
                                    event.prevent_default();
                                    on_signup.call(());
                                },
                                label { class: "ptl-label", r#for: "ptl-enroll-name", "Your name" }
                                input {
                                    id: "ptl-enroll-name",
                                    class: "ptl-input",
                                    autocomplete: "name",
                                    maxlength: "100",
                                    value: "{name_now}",
                                    oninput: move |event| name.set(event.value()),
                                }
                                if let Some(message) = name_error {
                                    p { class: "ptl-error", role: "alert", "{message}" }
                                }
                                label { class: "ptl-label", r#for: "ptl-enroll-password", "Choose a password" }
                                input {
                                    id: "ptl-enroll-password",
                                    class: "ptl-input",
                                    type: "password",
                                    autocomplete: "new-password",
                                    value: "{password_now}",
                                    oninput: move |event| password.set(event.value()),
                                }
                                if let Some(message) = password_error {
                                    p { class: "ptl-error", role: "alert", "{message}" }
                                }
                                div { class: "ptl-action-row",
                                    button {
                                        class: "ptl-btn",
                                        type: "submit",
                                        disabled: !armed,
                                        "Create invited account"
                                    }
                                }
                            }
                        }
                        section { class: "ptl-card", aria_label: "Already have an account",
                            h2 { class: "ptl-h2", "Already have an account?" }
                            p { class: "ptl-muted", "Sign in with the invited email address, then accept this invitation." }
                            a { href: "/login", "Sign in to ERPX Account" }
                            div { class: "ptl-action-row",
                                button {
                                    class: "ptl-btn ptl-btn-ghost",
                                    type: "button",
                                    disabled: accept_intent.read().is_some() || token.chars().count() > 2048,
                                    onclick: move |_| on_accept.call(()),
                                    "Accept while signed in"
                                }
                            }
                        }
                    },
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn EnrollNotice(verified: bool) -> Element {
    rsx! {
        div { class: "ptl-root",
            style { "{CSS}" }
            main { class: "ptl-enroll",
                h1 { class: "ptl-title", "Accept Customer Portal invitation" }
                if verified {
                    p { "Your email is verified. Continue to accept the invitation." }
                } else {
                    p { "Verify your email, then continue to accept the invitation." }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
    use dioxus::prelude::*;

    use super::{
        RecordDetail, evidence_preview_href, evidence_preview_ready, evidence_state_text,
    };
    use crate::port::{BindingScope, EvidenceLink, EvidenceSet, PortalRecord};

    fn sample_link(id: &str, source: Option<&str>, state: &str, preview: bool) -> EvidenceLink {
        EvidenceLink {
            id: id.to_owned(),
            filename: format!("{id}.jpg"),
            media_type: "image/jpeg".to_owned(),
            bytes: Some(10),
            source_state: source.map(str::to_owned),
            link_state: state.to_owned(),
            preview_available: preview,
            created_at: 1,
            expires_at: 999,
            bound_at: None,
        }
    }

    #[test]
    fn evidence_preview_href_is_sanitized_preview_only() {
        assert_eq!(
            evidence_preview_href("acme", "link-1"),
            "/api/customer-portal/acme/attachments/attachment-links/link-1/content?variant=preview"
        );
        assert_eq!(
            evidence_preview_href("a/b c", "x/y"),
            "/api/customer-portal/a%2Fb%20c/attachments/attachment-links/x%2Fy/content?variant=preview"
        );
        assert!(!evidence_preview_href("acme", "link-1").contains("original"));
    }

    #[test]
    fn evidence_preview_gate_requires_active_link_with_preview() {
        assert!(evidence_preview_ready(&sample_link(
            "l1",
            Some("available"),
            "draft",
            true
        )));
        assert!(evidence_preview_ready(&sample_link(
            "l2",
            Some("scanning"),
            "draft",
            true
        )));
        assert!(!evidence_preview_ready(&sample_link(
            "l3",
            Some("available"),
            "draft",
            false
        )));
        assert!(!evidence_preview_ready(&sample_link(
            "l4",
            Some("available"),
            "withdrawn",
            true
        )));
        assert!(!evidence_preview_ready(&sample_link(
            "l5",
            Some("available"),
            "expired",
            true
        )));
        assert!(evidence_preview_ready(&sample_link(
            "l6",
            Some("available"),
            "bound",
            true
        )));
    }

    #[test]
    fn evidence_state_text_covers_ready_bound_failed_and_waiting() {
        assert_eq!(
            evidence_state_text(&sample_link("s1", Some("available"), "draft", true)),
            "Ready to send"
        );
        assert_eq!(
            evidence_state_text(&sample_link("s2", Some("available"), "bound", true)),
            "Sent with your support request"
        );
        assert_eq!(
            evidence_state_text(&sample_link("s3", Some("malware_rejected"), "draft", false)),
            "Security scan failed"
        );
        assert_eq!(
            evidence_state_text(&sample_link("s4", Some("scan_error"), "draft", false)),
            "Security scan failed"
        );
        assert_eq!(
            evidence_state_text(&sample_link("s5", Some("destroyed"), "draft", false)),
            "Security scan failed"
        );
        assert_eq!(
            evidence_state_text(&sample_link("s6", Some("scanning"), "draft", false)),
            "Waiting for security scan"
        );
        assert_eq!(
            evidence_state_text(&sample_link("s7", None, "draft", false)),
            "Waiting for security scan"
        );
    }

    fn sample_record() -> PortalRecord {
        PortalRecord {
            binding_id: "binding-1".to_owned(),
            binding_version: 3,
            order_id: "order-1".to_owned(),
            number: "SO-1".to_owned(),
            kind: "sales".to_owned(),
            state: "confirmed".to_owned(),
            due_date: "2026-02-01".to_owned(),
            currency: "THB".to_owned(),
            updated_at: 10,
            fulfillments: Vec::new(),
            actions: Vec::new(),
            shared_files: Vec::new(),
            purchase: None,
            support_threads: None,
        }
    }

    fn sample_sets() -> Vec<EvidenceSet> {
        vec![EvidenceSet {
            id: "set-1".to_owned(),
            component_ref: Some("request_support".to_owned()),
            state: "draft".to_owned(),
            required_count: 1,
            expected_target_version: 3,
            links: vec![
                sample_link("link-ready", Some("available"), "draft", true),
                sample_link("link-scan", Some("scanning"), "draft", false),
                sample_link("link-gone", Some("available"), "withdrawn", true),
                sample_link("link-bound", Some("available"), "bound", true),
                sample_link("link-rejected", Some("malware_rejected"), "draft", false),
            ],
        }]
    }

    #[component]
    fn DetailRoot() -> Element {
        let withdraw_reason = use_signal(String::new);
        let note = use_signal(String::new);
        rsx! {
            RecordDetail {
                slug: "acme".to_owned(),
                record: sample_record(),
                scope: Some(BindingScope {
                    id: "binding-1".to_owned(),
                    company_id: "co1".to_owned(),
                    branch_id: None,
                    department_id: None,
                    version: 3,
                }),
                threads: Vec::new(),
                threads_loading: false,
                threads_error: None,
                support_attempt: None,
                support_failed: None,
                support_failed_for: None,
                support_notice: None,
                on_support_ack: Callback::new(|_: String| {}),
                evidence: sample_sets(),
                evidence_loading: false,
                evidence_error: None,
                evidence_refreshing: false,
                withdraw_reason,
                withdraw_attempt: None,
                withdraw_failed: None,
                withdraw_notice: None,
                note,
                attempt: None,
                failed: None,
                notice: None,
                on_ack: Callback::new(|_: ()| {}),
                on_support: Callback::new(|_: ()| {}),
                on_retry: Callback::new(|_: ()| {}),
                on_retry_threads: Callback::new(|_: ()| {}),
                on_retry_evidence: Callback::new(|_: ()| {}),
                on_withdraw: Callback::new(|_: String| {}),
                upload_available: false,
                upload_file: None,
                upload_attempt: None,
                upload_failed: None,
                upload_notice: None,
                on_upload_pick: Callback::new(|_: dioxus::html::FileData| {}),
                on_upload: Callback::new(|_: ()| {}),
                on_retry_upload: Callback::new(|_: ()| {}),
            }
        }
    }

    fn collect_texts(out: &mut Vec<String>, mutations: &Mutations) {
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

    #[test]
    fn record_detail_links_only_previewable_active_evidence() {
        let mut dom = VirtualDom::new_with_props(DetailRoot, ());
        let mut texts = Vec::new();
        collect_texts(&mut texts, &dom.rebuild_to_vec());
        for _ in 0..48 {
            dom.process_events();
            let mutations = dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            collect_texts(&mut texts, &mutations);
            if done {
                break;
            }
        }
        let has = |needle: &str| texts.iter().any(|text| text.contains(needle));
        assert!(has(
            "/api/customer-portal/acme/attachments/attachment-links/link-ready/content?variant=preview"
        ));
        assert!(has("sanitized preview"));
        assert!(has("Ready to send"));
        assert!(has("link-scan.jpg"));
        assert!(has("Waiting for security scan"));
        assert!(!has("attachment-links/link-scan/content"));
        assert!(!has("link-gone.jpg"));
        assert!(!has("attachment-links/link-gone/content"));
        assert!(has(
            "/api/customer-portal/acme/attachments/attachment-links/link-bound/content?variant=preview"
        ));
        assert!(has("Sent with your support request"));
        assert!(has("link-rejected.jpg"));
        assert!(has("Security scan failed"));
        assert!(!has("attachment-links/link-rejected/content"));
        assert!(!texts.iter().any(|text| text.contains("variant=original")));
    }
}
