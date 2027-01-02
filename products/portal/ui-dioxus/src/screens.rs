use std::collections::HashMap;
use std::sync::Arc;

use dioxus::prelude::*;
use erpx_client::wire::{command_key, escape};

use crate::port::{
    BindingScope, EvidenceLink, EvidenceReservation, EvidenceSet, LinkStatus, LoginContext,
    LoginDirectory, PendingRefund, PortalError, PortalPage, PortalPort, PortalRecord,
    RecordReceipt, Thread,
    TicketItem, TicketProjection, UPLOAD_MAX_BYTES, UploadFile, enrollment_accept_key,
    enrollment_signup_key, login_return_path, portal_order_deep_link, public_launch_path,
    upload_media_type,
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

pub fn malformed_evidence_reply(error: &PortalError) -> bool {
    matches!(
        error,
        PortalError::Unavailable(message) if message == "malformed support evidence reply"
    )
}

pub fn upload_retryable(error: &PortalError) -> bool {
    retryable(error) && !malformed_evidence_reply(error)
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

pub fn ticket_scope_matches(projection: &TicketProjection, binding_id: &str, item: &TicketItem) -> bool {
    item.id == binding_id && find_ticket(projection, binding_id).is_some()
}

pub fn record_scope_matches(record: &PortalRecord, scope: &BindingScope) -> bool {
    scope.id == record.binding_id && scope.version == record.binding_version
}

pub fn selected_record<'a>(
    page: &'a PortalPage,
    picked_id: Option<&str>,
) -> Option<&'a PortalRecord> {
    let picked_id = picked_id?;
    page.items.iter().find(|record| record.binding_id == picked_id)
}

pub fn pinned_rows(page: &PortalPage, pinned_ids: Option<&[String]>) -> Vec<Row> {
    match pinned_ids {
        Some(ids) => {
            let mut seen = std::collections::BTreeSet::new();
            let mut rows = Vec::new();
            for id in ids {
                if !seen.insert(id.as_str()) {
                    continue;
                }
                if let Some(record) = page.items.iter().find(|record| &record.pin_id() == id) {
                    rows.push(record_row(record));
                    if rows.len() == 6 {
                        break;
                    }
                }
            }
            rows
        }
        None => page.items.iter().take(6).map(record_row).collect(),
    }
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TicketAckArm {
    Fresh,
    RetryHeld,
    Blocked,
}

pub fn ticket_ack_arm(
    held: Option<&TicketAttempt>,
    failed: Option<&PortalError>,
    failed_for: Option<&str>,
    item_id: &str,
) -> TicketAckArm {
    match held {
        None => TicketAckArm::Fresh,
        Some(held)
            if held.item_id == item_id
                && failed_for == Some(item_id)
                && failed.is_some_and(retryable) =>
        {
            TicketAckArm::RetryHeld
        }
        Some(_) => TicketAckArm::Blocked,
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

pub fn accept_token_ok(token: &str) -> bool {
    !token.is_empty() && token.chars().count() <= 2048 && !token.chars().any(char::is_control)
}

pub fn accept_retry_ready(accept: &Option<Result<String, PortalError>>) -> bool {
    matches!(accept, Some(Err(_)))
}

pub enum LoginRoute {
    Onward(String),
    Form,
}

pub fn login_route(context: &LoginContext, signed_in: bool) -> LoginRoute {
    match signed_in {
        true => LoginRoute::Onward(
            login_return_path(context.next.as_deref()).unwrap_or_else(|| "/".to_owned()),
        ),
        false => LoginRoute::Form,
    }
}

pub fn login_email_ok(email: &str) -> bool {
    let email = email.trim();
    !email.is_empty()
        && email.chars().count() <= 320
        && !email.chars().any(|ch| ch.is_whitespace() || ch.is_control())
}

pub fn login_password_ok(password: &str) -> bool {
    !password.is_empty()
        && password.len() <= 4096
        && password.encode_utf16().count() <= 128
}

pub fn login_directory_ready(directory: &LoginDirectory, username: &str, password: &str) -> bool {
    directory.mode == "oidc" || (!username.trim().is_empty() && !password.is_empty())
}

pub fn record_open(record: &PortalRecord) -> bool {
    record.purchase.as_ref().map(|purchase| purchase.open()).unwrap_or(true)
}

pub fn action_done(record: &PortalRecord, action: &str) -> bool {
    record.actions.iter().any(|done| done.action == action)
}

pub fn cancellable(record: &PortalRecord) -> bool {
    !record.binding_id.is_empty()
        && record.binding_version >= 1
        && record.state == "confirmed"
        && !action_done(record, "request_cancellation")
}

pub fn cancel_reason_ok(reason: &str) -> bool {
    !reason.trim().is_empty() && note_ok(reason)
}

pub fn refund_line(refund: &PendingRefund) -> String {
    format!(
        "{} outstanding of {} \u{00b7} {} \u{00b7} {}",
        money_text(&refund.currency, refund.outstanding_minor),
        money_text(&refund.currency, refund.amount_minor),
        refund.status,
        format_day(refund.created_at)
    )
}

fn money_text(currency: &str, amount_minor: i64) -> String {
    let sign = if amount_minor < 0 { "-" } else { "" };
    let magnitude = amount_minor.unsigned_abs();
    format!(
        "{currency} {sign}{}.{:02}",
        magnitude / 100,
        magnitude % 100
    )
}

fn format_day(epoch_ms: i64) -> String {
    let days = epoch_ms.div_euclid(86_400_000);
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

pub fn shared_file_href(slug: &str, link_id: &str) -> String {
    format!(
        "/api/customer-portal/{}/attachments/shared/{}/content",
        escape(slug),
        escape(link_id)
    )
}

pub fn order_anchor(binding_id: &str) -> String {
    format!("customer-order-{}", escape(binding_id))
}

pub fn ticket_sign_in_href(slug: &str) -> Option<String> {
    public_launch_path(Some(&format!(
        "/customer-portal/{}/tickets",
        escape(slug)
    )))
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

pub fn evidence_download_ready(link: &EvidenceLink) -> bool {
    link.ready()
}

pub fn evidence_download_href(slug: &str, link_id: &str) -> String {
    format!(
        "/api/customer-portal/{}/attachments/attachment-links/{}/content?variant=original",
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
    } else if receipt.action == "request_cancellation" {
        "Cancellation request recorded. The company will review your request.".to_owned()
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

fn ticket_fail_block(error: &PortalError, slug: &str, retry: Callback<()>) -> Element {
    if *error == PortalError::Unauthorized {
        if let Some(href) = ticket_sign_in_href(slug) {
            return rsx! {
                div { class: "ptl-signin", role: "alert",
                    p { class: "ptl-signin-title", "Sign-in required" }
                    p { class: "ptl-muted", "{SIGN_IN_TEXT}" }
                    a { class: "ptl-btn ptl-btn-ghost", href: "{href}", "Sign in to continue" }
                    button {
                        class: "ptl-btn ptl-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            };
        }
    }
    fail_block(error, retry)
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
    mut cancel_reason: Signal<String>,
    attempt: Option<RecordAttempt>,
    failed: Option<PortalError>,
    notice: Option<String>,
    on_ack: Callback<()>,
    on_support: Callback<()>,
    on_cancel: Callback<()>,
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
    let cancelled = action_done(&record, "request_cancellation");
    let open = record_open(&record);
    let busy = attempt.is_some();
    let held = busy && failed.as_ref().is_some_and(retryable);
    let allowed = scope.is_some();
    let note_value = note.read().clone();
    let note_valid = note_ok(&note_value);
    let cancel_value = cancel_reason.read().clone();
    let cancel_valid = cancel_reason_ok(&cancel_value);
    let cancel_mine = attempt
        .as_ref()
        .is_some_and(|held_attempt| held_attempt.action == "request_cancellation");
    let cancel_held = held && cancel_mine;
    let files: Vec<(String, String)> = record
        .shared_files
        .iter()
        .map(|file| (file.link_id.clone(), file.label.clone()))
        .collect();
    let anchor = order_anchor(&record.binding_id);
    let pending_evidence = allowed && evidence_pending(&evidence);
    let withdraw_value = withdraw_reason.read().clone();
    let withdraw_valid = withdraw_ok(&withdraw_value);
    let withdraw_busy = withdraw_attempt.is_some();
    let withdraw_held = withdraw_busy && withdraw_failed.as_ref().is_some_and(retryable);
    let can_withdraw = allowed && open && !support_requested;
    let upload_busy = upload_attempt.is_some();
    let upload_held = upload_busy && upload_failed.as_ref().is_some_and(upload_retryable);
    let can_upload = allowed && open && !support_requested;
    let upload_ready = upload_file.as_ref().is_some_and(upload_file_ok);
    let evidence_links: Vec<(String, String, String, &'static str, bool, bool)> = if allowed {
        evidence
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
                    evidence_download_ready(link),
                )
            })
            .collect()
    } else {
        Vec::new()
    };
    rsx! {
        section { id: "{anchor}", class: "ptl-card", aria_label: "Document {record.number}",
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
            if !record.pending_refunds.is_empty() {
                h3 { class: "ptl-h3", "Pending refunds" }
                for refund in &record.pending_refunds {
                    p { "{refund.number} · {refund_line(refund)}" }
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
            if allowed && !files.is_empty() {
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
            if !allowed {
                p { class: "ptl-muted", "No evidence files yet. Ready files will be attached to your support request." }
            } else if evidence_loading {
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
                    for (link_id, filename, media_type, state_text, preview, download) in &evidence_links {
                        {
                            let held_mine = withdraw_held
                                && withdraw_attempt
                                    .as_ref()
                                    .is_some_and(|held_attempt| &held_attempt.link_id == link_id);
                            let withdraw_disabled = (withdraw_busy && !held_mine)
                                || (!held_mine && !withdraw_valid);
                            let withdraw_id = link_id.clone();
                            let withdraw_name = if held_mine {
                                format!("Retry withdrawal of {filename}")
                            } else {
                                format!("Withdraw file {filename}")
                            };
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
                                    if *download {
                                        a {
                                            class: "ptl-file",
                                            href: "{evidence_download_href(&slug, link_id)}",
                                            download: "",
                                            aria_label: "Download {filename}",
                                            "Download original"
                                        }
                                    }
                                    if can_withdraw {
                                        button {
                                            class: "ptl-btn ptl-btn-ghost",
                                            type: "button",
                                            aria_label: "{withdraw_name}",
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
            if allowed && evidence_refreshing {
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
            if cancelled {
                p { class: "ptl-muted", role: "status", "Cancellation requested. The company will review your request." }
            } else if allowed && open && cancellable(&record) {
                h3 { class: "ptl-h3", "Cancellation" }
                form {
                    onsubmit: move |event| event.prevent_default(),
                    label { class: "ptl-label", r#for: "ptl-cancel-reason", "Cancellation reason" }
                    textarea {
                        id: "ptl-cancel-reason",
                        class: "ptl-input",
                        maxlength: "500",
                        rows: "3",
                        placeholder: "Tell us why you are requesting cancellation",
                        value: "{cancel_value}",
                        disabled: busy,
                        oninput: move |event| cancel_reason.set(event.value()),
                    }
                    if !cancel_value.trim().is_empty() && !cancel_valid {
                        p { class: "ptl-error", role: "alert", "Record a note of at most 500 characters." }
                    }
                    div { class: "ptl-action-row",
                        button {
                            class: "ptl-btn",
                            type: "button",
                            disabled: busy || !cancel_valid,
                            onclick: move |_| on_cancel.call(()),
                            if busy && cancel_mine { "Sending…" } else { "Request cancellation" }
                        }
                        if cancel_held {
                            button {
                                class: "ptl-btn ptl-btn-ghost",
                                type: "button",
                                disabled: (busy && failed.is_none()) || !allowed,
                                onclick: move |_| on_retry.call(()),
                                "Retry submitted cancellation"
                            }
                        }
                    }
                }
                if cancel_held {
                    p { class: "ptl-muted", "The original cancellation request has no confirmed result. Retry it exactly as submitted." }
                }
            }
            if let Some(message) = &notice {
                p { class: "ptl-notice", role: "status", "{message}" }
            }
            if let Some(error) = &failed {
                p { class: "ptl-error", role: "alert", "{error_line(error)}" }
            }
            h3 { class: "ptl-h3", "Support threads" }
            if !allowed {
                p { class: "ptl-muted", "No support threads yet." }
            } else if threads_loading {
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

#[derive(Clone)]
struct Port(Arc<dyn PortalPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

pub fn scope_key(holding_slug: &str, port: &Arc<dyn PortalPort>) -> String {
    let ptr = Arc::as_ptr(port) as *const () as usize;
    format!("{holding_slug}\u{1f}{ptr:x}")
}

pub fn fresh<'a, T>(want: Option<&str>, tagged: &'a Option<(String, T)>) -> Option<&'a T> {
    match tagged {
        Some((tag, value)) if want == Some(tag.as_str()) => Some(value),
        _ => None,
    }
}

pub fn evidence_tag(binding_id: &str, version: Option<i64>) -> String {
    match version {
        Some(version) => format!("{binding_id}\u{1f}{version}"),
        None => format!("{binding_id}\u{1f}none"),
    }
}

#[allow(non_snake_case)]
pub fn PortalHome(port: Arc<dyn PortalPort>, holding_slug: String) -> Element {
    let scope = scope_key(&holding_slug, &port);
    rsx! {
        PortalHomeBodyView { key: "{scope}", port: Port(port), holding_slug: holding_slug, order: None }
    }
}

#[allow(non_snake_case)]
pub fn PortalHomePreselected(
    port: Arc<dyn PortalPort>,
    holding_slug: String,
    order: Option<String>,
) -> Element {
    let order = order.filter(|value| !value.is_empty());
    let scope = format!(
        "{}\u{1f}{}",
        scope_key(&holding_slug, &port),
        order.as_deref().unwrap_or("")
    );
    rsx! {
        PortalHomeBodyView { key: "{scope}", port: Port(port), holding_slug: holding_slug, order: order }
    }
}

#[allow(non_snake_case)]
pub fn PortalHomeDeepLink(
    port: Arc<dyn PortalPort>,
    holding_slug: String,
    target: String,
) -> Element {
    let order = portal_order_deep_link(Some(&target), &holding_slug);
    PortalHomePreselected(port, holding_slug, order)
}

#[component]
fn PortalHomeBodyView(port: Port, holding_slug: String, order: Option<String>) -> Element {
    portal_home_body(port.0, holding_slug, order)
}

fn portal_home_body(
    port: Arc<dyn PortalPort>,
    holding_slug: String,
    order: Option<String>,
) -> Element {
    let slug = holding_slug.clone();
    let held = use_signal(|| (port.clone(), slug.clone(), order.clone()));
    let list = use_resource(move || {
        async move {
            let at_start = held.read().clone();
            let out = at_start.0.list_records().await;
            (at_start, out)
        }
    });
    let initial_pick = order.clone();
    let mut picked = use_signal(move || initial_pick.clone());
    let mut picked_ver = use_signal(|| None::<i64>);
    let scope = use_resource(move || {
        async move {
            let at_start = held.read().clone();
            let inner = match picked.read().clone() {
                Some(id) => Some((id.clone(), at_start.0.get_record_scope(&id).await)),
                None => None,
            };
            (at_start, inner)
        }
    });
    let threads = use_resource(move || {
        async move {
            let at_start = held.read().clone();
            let inner = match picked.read().clone() {
                Some(id) => Some((id.clone(), at_start.0.list_support_threads(&id).await)),
                None => None,
            };
            (at_start, inner)
        }
    });
    let evidence = use_resource(move || {
        async move {
            let at_start = held.read().clone();
            let inner = match (picked.read().clone(), picked_ver.read().clone()) {
                (Some(id), Some(version)) => Some((
                    evidence_tag(&id, Some(version)),
                    at_start.0.list_evidence_sets(&id, version).await,
                )),
                (Some(id), None) => Some((
                    evidence_tag(&id, None),
                    Err(PortalError::Invalid(
                        "Reload the document before viewing its evidence files.".into(),
                    )),
                )),
                (None, _) => None,
            };
            (at_start, inner)
        }
    });
    let quick = use_resource(move || {
        async move {
            let at_start = held.read().clone();
            let out = at_start.0.get_quick_access().await;
            (at_start, out)
        }
    });
    let note = use_signal(String::new);
    let cancel_reason = use_signal(String::new);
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
    let mut pick_gen = use_signal(|| 0u64);
    let upload_file = use_signal(|| None::<UploadFile>);
    let pick_failed = use_signal(|| None::<String>);
    let picked_read = use_resource(move || {
        let picked = picked_file;
        let gen_sig = pick_gen;
        async move {
            let r#gen = *gen_sig.read();
            (
                r#gen,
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
                },
            )
        }
    });
    use_effect(move || {
        let Some((r#gen, result)) = (*picked_read.read()).clone() else {
            return;
        };
        if r#gen != *pick_gen.read() {
            return;
        }
        match result {
            Ok(Some(file)) => {
                if upload_file.read().as_ref() != Some(&file) {
                    let mut current = upload_file;
                    current.set(Some(file.clone()));
                }
                if pick_failed.read().is_some() {
                    let mut failed = pick_failed;
                    failed.set(None);
                }
            }
            Err(message) => {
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
        let mut cr = cancel_reason;
        cr.set(String::new());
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
        let next_gen = *pick_gen.read() + 1;
        let mut pg = pick_gen;
        pg.set(next_gen);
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
        let Some(want) = picked.read().clone() else {
            return;
        };
        let Some((at_start, Ok(page))) = (*list.read()).clone() else {
            return;
        };
        let live_now = held.read().clone();
        if !Arc::ptr_eq(&at_start.0, &live_now.0) || at_start.1 != live_now.1 || at_start.2 != live_now.2 {
            return;
        }
        if let Some(record) = page.items.iter().find(|record| record.binding_id == want) {
            let version = record.binding_version;
            if picked_ver.read().as_ref() != Some(&version) {
                let mut ver = picked_ver;
                ver.set(Some(version));
            }
        }
    });
    use_effect(move || {
        if pins.read().is_some() {
            return;
        }
        let live_now = held.read().clone();
        let pref = match (*quick.read()).clone() {
            Some((at_start, Ok(pref)))
                if Arc::ptr_eq(&at_start.0, &live_now.0)
                    && at_start.1 == live_now.1
                    && at_start.2 == live_now.2 =>
            {
                pref
            }
            _ => return,
        };
        let draft = match pref.pinned_ids.clone() {
            Some(ids) => ids,
            None => match (*list.read()).clone() {
                Some((at_start, Ok(page)))
                    if Arc::ptr_eq(&at_start.0, &live_now.0)
                        && at_start.1 == live_now.1
                        && at_start.2 == live_now.2 =>
                {
                    page.pin_ids().into_iter().take(6).collect()
                }
                _ => return,
            },
        };
        let mut p = pins;
        p.set(Some(draft));
    });
    let run = use_resource(move || {
        async move {
            let at_start = held.read().clone();
            match attempt.read().clone() {
                Some(a) => Some((
                    at_start.clone(),
                    a.key.clone(),
                    at_start
                        .0
                        .submit_record_action(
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
        let Some(Some((at_start, came_key, result))) = (*run.read()).clone() else {
            return;
        };
        if came_key != current.key {
            return;
        }
        let live_now = held.read().clone();
        if !Arc::ptr_eq(&at_start.0, &live_now.0) || at_start.1 != live_now.1 || at_start.2 != live_now.2 {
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
                if receipt.action == "request_cancellation"
                    && cancel_reason.read().trim() == current.note
                {
                    let mut cr = cancel_reason;
                    cr.set(String::new());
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
    let quick_run = use_resource(move || {
        async move {
            let at_start = held.read().clone();
            match quick_attempt.read().clone() {
                Some(a) => Some((
                    at_start.clone(),
                    a.key.clone(),
                    at_start
                        .0
                        .save_quick_access(a.pinned_ids.as_deref(), a.expected_version, &a.key)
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
        let Some(Some((at_start, came_key, result))) = (*quick_run.read()).clone() else {
            return;
        };
        if came_key != current.key {
            return;
        }
        let live_now = held.read().clone();
        if !Arc::ptr_eq(&at_start.0, &live_now.0) || at_start.1 != live_now.1 || at_start.2 != live_now.2 {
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
    let withdraw_run = use_resource(move || {
        async move {
            let at_start = held.read().clone();
            match withdraw_attempt.read().clone() {
                Some(a) => Some((
                    at_start.clone(),
                    a.key.clone(),
                    at_start.0.withdraw_evidence(&a.link_id, &a.reason, &a.key).await,
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = withdraw_attempt.read().clone() else {
            return;
        };
        let Some(Some((at_start, came_key, result))) = (*withdraw_run.read()).clone() else {
            return;
        };
        if came_key != current.key {
            return;
        }
        let live_now = held.read().clone();
        if !Arc::ptr_eq(&at_start.0, &live_now.0) || at_start.1 != live_now.1 || at_start.2 != live_now.2 {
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
    let status_run = use_resource(move || {
        async move {
            let at_start = held.read().clone();
            match status_attempt.read().clone() {
                Some(ids) => {
                    let mut done: Vec<LinkStatus> = Vec::new();
                    let mut first_error: Option<PortalError> = None;
                    for id in &ids {
                        match at_start.0.get_evidence_status(id).await {
                            Ok(status) => done.push(status),
                            Err(error) => {
                                if first_error.is_none() {
                                    first_error = Some(error);
                                }
                            }
                        }
                    }
                    Some((at_start.clone(), ids.join("\u{1f}"), done, first_error))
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
        let live_now = held.read().clone();
        let evidence_now = (*evidence.read()).clone().and_then(|(at_start, inner)| {
            (Arc::ptr_eq(&at_start.0, &live_now.0) && at_start.1 == live_now.1 && at_start.2 == live_now.2)
                .then_some(inner)
                .flatten()
        });
        let Some((tag, Ok(sets))) = evidence_now else {
            return;
        };
        if tag != evidence_tag(&binding_id, Some(version)) {
            return;
        }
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
        let Some(Some((at_start, came_key, done, first_error))) = (*status_run.read()).clone() else {
            return;
        };
        if came_key != current.join("\u{1f}") {
            return;
        }
        let live_now = held.read().clone();
        if !Arc::ptr_eq(&at_start.0, &live_now.0) || at_start.1 != live_now.1 || at_start.2 != live_now.2 {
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
    let upload_run = use_resource(move || {
        async move {
            let at_start = held.read().clone();
            match upload_attempt.read().clone() {
                Some(a) => {
                    let ready: Result<EvidenceReservation, PortalError> = async {
                        let set_id = match &a.set_id {
                            Some(id) => Ok(id.clone()),
                            None => at_start.0.create_evidence_set(&a.binding_id, a.version, &a.create_key)
                                .await
                                .map(|set| set.id),
                        }?;
                        let reserve_key = evidence_reserve_key(&set_id, &a.file);
                        at_start.0.reserve_evidence_file(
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
                        Ok(reservation) => at_start
                            .0
                            .upload_evidence_file(
                                &reservation,
                                &a.file.media_type,
                                &a.file.bytes,
                            )
                            .await
                            .map(|_| ()),
                        Err(error) => Err(error),
                    };
                    Some((at_start.clone(), a.create_key.clone(), result))
                }
                None => None,
            }
        }
    });
    use_effect(move || {
        let Some(current) = upload_attempt.read().clone() else {
            return;
        };
        let Some(Some((at_start, came_key, result))) = (*upload_run.read()).clone() else {
            return;
        };
        if came_key != current.create_key {
            return;
        }
        let live_now = held.read().clone();
        if !Arc::ptr_eq(&at_start.0, &live_now.0) || at_start.1 != live_now.1 || at_start.2 != live_now.2 {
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
                    let next_gen = *pick_gen.read() + 1;
                    let mut pg = pick_gen;
                    pg.set(next_gen);
                }
                let mut ev = evidence;
                ev.restart();
            }
            Err(error) => {
                let denied = malformed_evidence_reply(&error);
                if denied || !retryable(&error) {
                    let mut a = upload_attempt;
                    a.set(None);
                }
                if denied {
                    let mut m = upload_notice;
                    m.set(None);
                    let mut ev = evidence;
                    ev.restart();
                }
                let mut f = upload_failed;
                f.set(Some(error));
            }
        }
    });
    let support_run = use_resource(move || {
        async move {
            let at_start = held.read().clone();
            match support_attempt.read().clone() {
                Some(a) => Some((
                    at_start.clone(),
                    a.key.clone(),
                    at_start
                        .0
                        .acknowledge_support(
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
        let Some(Some((at_start, came_key, result))) = (*support_run.read()).clone() else {
            return;
        };
        if came_key != current.key {
            return;
        }
        let live_now = held.read().clone();
        if !Arc::ptr_eq(&at_start.0, &live_now.0) || at_start.1 != live_now.1 || at_start.2 != live_now.2 {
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
    if !Arc::ptr_eq(&held.read().0, &port) || held.read().1 != slug || held.read().2 != order {
        let mut next_held = held;
        next_held.set((port.clone(), slug.clone(), order.clone()));
        let mut next_picked = picked;
        next_picked.set(order.clone());
        let mut next_picked_ver = picked_ver;
        next_picked_ver.set(None);
        let mut next_note = note;
        next_note.set(String::new());
        let mut next_attempt = attempt;
        next_attempt.set(None);
        let mut next_failed = failed;
        next_failed.set(None);
        let mut next_notice = notice;
        next_notice.set(None);
        let mut next_withdraw_reason = withdraw_reason;
        next_withdraw_reason.set(String::new());
        let mut next_withdraw_attempt = withdraw_attempt;
        next_withdraw_attempt.set(None);
        let mut next_withdraw_failed = withdraw_failed;
        next_withdraw_failed.set(None);
        let mut next_withdraw_notice = withdraw_notice;
        next_withdraw_notice.set(None);
        let mut next_status_attempt = status_attempt;
        next_status_attempt.set(None);
        let mut next_status_error = status_error;
        next_status_error.set(None);
        let mut next_status_seen = status_seen;
        next_status_seen.set(None);
        let mut next_upload_attempt = upload_attempt;
        next_upload_attempt.set(None);
        let mut next_upload_failed = upload_failed;
        next_upload_failed.set(None);
        let mut next_upload_notice = upload_notice;
        next_upload_notice.set(None);
        let mut next_picked_file = picked_file;
        next_picked_file.set(None);
        let mut next_pick_gen = pick_gen;
        next_pick_gen.set(*pick_gen.read() + 1);
        let mut next_upload_file = upload_file;
        next_upload_file.set(None);
        let mut next_pick_failed = pick_failed;
        next_pick_failed.set(None);
        let mut next_quick_attempt = quick_attempt;
        next_quick_attempt.set(None);
        let mut next_quick_failed = quick_failed;
        next_quick_failed.set(None);
        let mut next_quick_notice = quick_notice;
        next_quick_notice.set(None);
        let mut next_support_attempt = support_attempt;
        next_support_attempt.set(None);
        let mut next_support_failed = support_failed;
        next_support_failed.set(None);
        let mut next_support_failed_for = support_failed_for;
        next_support_failed_for.set(None);
        let mut next_support_notice = support_notice;
        next_support_notice.set(None);
        let mut next_pins = pins;
        next_pins.set(None);
        let mut next_pick_seen = pick_seen;
        next_pick_seen.set(None);
        let mut next_list = list;
        next_list.restart();
        let mut next_scope = scope;
        next_scope.restart();
        let mut next_threads = threads;
        next_threads.restart();
        let mut next_evidence = evidence;
        next_evidence.restart();
        let mut next_quick = quick;
        next_quick.restart();
        let mut next_picked_read = picked_read;
        next_picked_read.restart();
        let mut next_run = run;
        next_run.restart();
        let mut next_quick_run = quick_run;
        next_quick_run.restart();
        let mut next_withdraw_run = withdraw_run;
        next_withdraw_run.restart();
        let mut next_status_run = status_run;
        next_status_run.restart();
        let mut next_upload_run = upload_run;
        next_upload_run.restart();
        let mut next_support_run = support_run;
        next_support_run.restart();
    }
    let page_value = list.read();
    let fresh_page = page_value.as_ref().and_then(|(at_start, out)| {
        (Arc::ptr_eq(&at_start.0, &port) && at_start.1 == slug && at_start.2 == order).then_some(out)
    });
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
            a { class: "skip-link", href: "#customer-portal-content", "Skip to documents" }
            {head("Customer documents", &slug)}
            p { class: "ptl-muted", "Only documents explicitly approved for your verified account are shown. Each view is recorded in the access audit." }
            a { href: "/customer-portal/{escape(&slug)}/tickets", "Support tickets" }
            match view(fresh_page) {
                View::Wait => rsx! { p { class: "ptl-muted", "Loading your documents…" } },
                View::Fail(error) => fail_block(error, retry_list),
                View::Ready(page) => {
                    let rows = record_rows(page);
                    let picked_id = picked.read().clone();
                    let picked_record = selected_record(page, picked_id.as_deref()).cloned();
                    let picked_ver_now = picked_ver.read().clone();
                    let scope_guard = (*scope.read()).clone().and_then(|(at_start, inner)| {
                        (Arc::ptr_eq(&at_start.0, &port) && at_start.1 == slug && at_start.2 == order)
                            .then_some(inner)
                            .flatten()
                    });
                    let scope_value = fresh(picked_id.as_deref(), &scope_guard);
                    let threads_guard = (*threads.read()).clone().and_then(|(at_start, inner)| {
                        (Arc::ptr_eq(&at_start.0, &port) && at_start.1 == slug && at_start.2 == order)
                            .then_some(inner)
                            .flatten()
                    });
                    let threads_value = fresh(picked_id.as_deref(), &threads_guard);
                    let quick_value = quick.read();
                    let fresh_quick = quick_value.as_ref().and_then(|(at_start, out)| {
                        (Arc::ptr_eq(&at_start.0, &port) && at_start.1 == slug && at_start.2 == order).then_some(out)
                    });
                    let pins_now = pins.read().clone();
                    let quick_busy = quick_attempt.read().is_some();
                    let quick_held = quick_busy && quick_failed.read().as_ref().is_some_and(retryable);
                    let detail = match (&picked_record, picked_id.is_some()) {
                        (Some(record), _) => {
                            let evidence_now = (*evidence.read()).clone().and_then(|(at_start, inner)| {
                                (Arc::ptr_eq(&at_start.0, &port) && at_start.1 == slug && at_start.2 == order)
                                    .then_some(inner)
                                    .flatten()
                            });
                            let evidence_want = evidence_tag(&record.binding_id, picked_ver_now);
                            let evidence_value = fresh(Some(evidence_want.as_str()), &evidence_now);
                            let (evidence_sets, evidence_loading, evidence_error) =
                                match view(evidence_value) {
                                    View::Wait => (Vec::new(), true, None),
                                    View::Fail(error) => (Vec::new(), false, Some(error.clone())),
                                    View::Ready(sets) => (sets.clone(), false, status_error.read().clone()),
                                };
                            let record_ack = record.clone();
                            let mut att_ack = attempt;
                            let mut fail_ack = failed;
                            let mut notice_ack = notice;
                            let on_ack = Callback::new(move |_: ()| {
                                if att_ack.read().is_some() {
                                    return;
                                }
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
                                if att_sup.read().is_some() {
                                    return;
                                }
                                if note_ok(&note_now) && !pending_now {
                                    arm_record(&mut att_sup, &mut fail_sup, &mut notice_sup, &record_note, "request_support", note_now.trim().to_owned(), attach_now.clone());
                                }
                            });
                            let record_cancel = record.clone();
                            let mut att_cancel = attempt;
                            let mut fail_cancel = failed;
                            let mut notice_cancel = notice;
                            let cancel_now = cancel_reason.read().clone();
                            let on_cancel = Callback::new(move |_: ()| {
                                if att_cancel.read().is_some() {
                                    return;
                                }
                                if cancel_reason_ok(&cancel_now) {
                                    arm_record(&mut att_cancel, &mut fail_cancel, &mut notice_cancel, &record_cancel, "request_cancellation", cancel_now.trim().to_owned(), Vec::new());
                                }
                            });
                            let held_withdraw = withdraw_attempt;
                            let fail_withdraw = withdraw_failed;
                            let notice_withdraw = withdraw_notice;
                            let reason_now = withdraw_reason;
                            let on_withdraw = Callback::new(move |link_id: String| {
                                if let Some(held) = held_withdraw.read().clone() {
                                    if held.link_id == link_id
                                        && fail_withdraw.read().as_ref().is_some_and(retryable)
                                    {
                                        let mut f = fail_withdraw;
                                        f.set(None);
                                        let mut r = withdraw_run;
                                        r.restart();
                                    }
                                    return;
                                }
                                if withdraw_ok(&reason_now.read()) {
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
                            let pick_gen_sig = pick_gen;
                            let on_upload_pick =
                                Callback::new(move |data: dioxus::html::FileData| {
                                    let next_gen = *pick_gen_sig.read() + 1;
                                    let mut g = pick_gen_sig;
                                    g.set(next_gen);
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
                            let threads_ack: Vec<Thread> = match view(threads_value) {
                                View::Ready(found) => found.clone().unwrap_or_default(),
                                _ => Vec::new(),
                            };
                            let support_allowed = matches!(scope_value, Some(Ok(Some(scope))) if record_scope_matches(&record_ack_thread, scope));
                            let open_ack = record_open(&record_ack_thread);
                            let held_support = support_attempt;
                            let fail_support = support_failed;
                            let fail_for_support = support_failed_for;
                            let notice_support = support_notice;
                            let on_support_ack = Callback::new(move |request_id: String| {
                                if let Some(held) = held_support.read().clone() {
                                    if held.request_id == request_id
                                        && fail_support.read().as_ref().is_some_and(retryable)
                                        && fail_for_support.read().as_deref() == Some(request_id.as_str())
                                    {
                                        let mut f = fail_support;
                                        f.set(None);
                                        let mut ff = fail_for_support;
                                        ff.set(None);
                                        let mut r = support_run;
                                        r.restart();
                                    }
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
                            let (scope_opt, scope_node): (Option<BindingScope>, Element) = match view(scope_value) {
                                View::Wait => (None, rsx! { p { class: "ptl-muted", "Opening document…" } }),
                                View::Fail(error) => (None, fail_block(error, retry_scope)),
                                View::Ready(scope) => (
                                    scope.as_ref().filter(|scope| record_scope_matches(record, scope)).cloned(),
                                    rsx! {},
                                ),
                            };
                            let (thread_list, threads_loading, threads_error) = match view(threads_value) {
                                View::Wait => (Vec::new(), true, None),
                                View::Fail(error) => (Vec::new(), false, Some(error.clone())),
                                View::Ready(threads) => (threads.clone().unwrap_or_default(), false, None),
                            };
                            rsx! {
                                {scope_node}
                                if matches!(view(scope_value), View::Ready(_)) {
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
                                        cancel_reason,
                                        attempt: attempt.read().clone(),
                                        failed: failed.read().clone(),
                                        notice: notice.read().clone(),
                                        on_ack,
                                        on_support,
                                        on_cancel,
                                        on_retry: Callback::new(move |_: ()| {
                                            let mut f = failed;
                                            f.set(None);
                                            let mut r = run;
                                            r.restart();
                                        }),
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
                                        on_retry_upload: Callback::new(move |_: ()| {
                                            let mut f = upload_failed;
                                            f.set(None);
                                            let mut r = upload_run;
                                            r.restart();
                                        }),
                                    }
                                }
                            }
                        }
                        (None, true) => rsx! {
                            p { class: "ptl-muted", role: "status", "This document is not available to your account." }
                        },
                        _ => rsx! {},
                    };
                    rsx! {
                        section { class: "ptl-card", aria_label: "Quick access",
                            h2 { class: "ptl-h2", "Quick access" }
                            match view(fresh_quick) {
                                View::Wait => rsx! { p { class: "ptl-muted", "Loading quick access…" } },
                                View::Fail(error) => fail_block(error, retry_quick),
                                View::Ready(pref) => {
                                    let draft = pins_now.clone().unwrap_or_default();
                                    let expected = pref.version;
                                    let open_rows = pinned_rows(page, pref.pinned_ids.as_deref());
                                    rsx! {
                                        if !open_rows.is_empty() {
                                            div { class: "ptl-action-row",
                                                for row in &open_rows {
                                                    {
                                                        let open_id = row.id.clone();
                                                        let open_ver = row.version;
                                                        rsx! {
                                                            button {
                                                                key: "open-{open_id}",
                                                                class: "ptl-btn ptl-btn-ghost",
                                                                aria_label: "Open {row.title}",
                                                                onclick: move |_| {
                                                                    picked.set(Some(open_id.clone()));
                                                                    picked_ver.set(Some(open_ver));
                                                                },
                                                                "Open {row.title}"
                                                            }
                                                        }
                                                    }
                                                }
                                            }
                                        }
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
                                                    if quick_attempt.read().is_some() {
                                                        return;
                                                    }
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
                                                    onclick: move |_| {
                                                        let mut f = quick_failed;
                                                        f.set(None);
                                                        let mut r = quick_run;
                                                        r.restart();
                                                    },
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
                        main { id: "customer-portal-content", tabindex: "-1",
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
    let scope = scope_key(&holding_slug, &port);
    rsx! {
        TicketListBodyView { key: "{scope}", port: Port(port), holding_slug: holding_slug }
    }
}

#[component]
fn TicketListBodyView(port: Port, holding_slug: String) -> Element {
    ticket_list_body(port.0, holding_slug)
}

fn ticket_list_body(port: Arc<dyn PortalPort>, holding_slug: String) -> Element {
    let slug = holding_slug.clone();
    let held = use_signal(|| (port.clone(), slug.clone()));
    let list = use_resource(move || {
        async move {
            let at_start = held.read().clone();
            let out = at_start.0.list_tickets().await;
            (at_start, out)
        }
    });
    let attempt = use_signal(|| None::<TicketAttempt>);
    let failed = use_signal(|| None::<PortalError>);
    let failed_for = use_signal(|| None::<String>);
    let notice_for = use_signal(|| None::<TicketAckMark>);
    let notes = use_signal(HashMap::<String, String>::new);
    let opened = use_signal(|| None::<String>);
    let run = use_resource(move || {
        async move {
            let at_start = held.read().clone();
            match attempt.read().clone() {
                Some(a) => Some((
                    at_start.clone(),
                    a.key.clone(),
                    at_start.0.acknowledge_ticket(&a.item_id, a.version, &a.response_id, a.response_version, &a.note, &a.key)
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
        let Some(Some((at_start, came_key, result))) = (*run.read()).clone() else {
            return;
        };
        if came_key != current.key {
            return;
        }
        let live_now = held.read().clone();
        if !Arc::ptr_eq(&at_start.0, &live_now.0) || at_start.1 != live_now.1 {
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
    if !Arc::ptr_eq(&held.read().0, &port) || held.read().1 != slug {
        let mut next_held = held;
        next_held.set((port.clone(), slug.clone()));
        let mut next_attempt = attempt;
        next_attempt.set(None);
        let mut next_failed = failed;
        next_failed.set(None);
        let mut next_failed_for = failed_for;
        next_failed_for.set(None);
        let mut next_notice = notice_for;
        next_notice.set(None);
        let mut next_notes = notes;
        next_notes.set(HashMap::new());
        let mut next_opened = opened;
        next_opened.set(None);
        let mut next_list = list;
        next_list.restart();
        let mut next_run = run;
        next_run.restart();
    }
    let page_value = list.read();
    let fresh_page = page_value.as_ref().and_then(|(at_start, out)| {
        (Arc::ptr_eq(&at_start.0, &port) && at_start.1 == slug).then_some(out)
    });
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
            match view(fresh_page) {
                View::Wait => rsx! { p { class: "ptl-muted", "Loading your tickets…" } },
                View::Fail(error) => ticket_fail_block(error, &slug_now, retry_list),
                View::Ready(projection) => {
                    let busy = attempt.read().is_some();
                    let opened_now = opened.read().clone();
                    let detail_port = port.clone();
                    let detail_slug = slug_now.clone();
                    rsx! {
                        if !projection.schema_available {
                            p { class: "ptl-muted", role: "status", "Support ticket access is not ready. Contact your administrator to finish setup." }
                        }
                        match &opened_now {
                            Some(id) => rsx! {
                                button {
                                    class: "ptl-btn ptl-btn-ghost",
                                    aria_label: "Back to support tickets",
                                    onclick: move |_| {
                                        let mut o = opened;
                                        o.set(None);
                                    },
                                    "Back to support tickets"
                                }
                                {TicketRecord(detail_port, detail_slug, id.clone())}
                            },
                            None => rsx! {
                                if projection.items.is_empty() {
                                    if projection.schema_available {
                                        p { class: "ptl-muted", "No support tickets have been approved for this verified account." }
                                    }
                                } else {
                                    for item in &projection.items {
                                        {
                                            let open_id = item.id.clone();
                                            let open_subject = item.subject.clone();
                                            rsx! {
                                                button {
                                                    class: "ptl-btn ptl-btn-ghost",
                                                    aria_label: "Open ticket {open_subject}",
                                                    onclick: move |_| {
                                                        let mut o = opened;
                                                        o.set(Some(open_id.clone()));
                                                    },
                                                    "Open ticket"
                                                }
                                                {ticket_card(item, &slug_now, notes, attempt, failed, failed_for, notice_for.read().clone(), busy, Callback::new(move |_: ()| {
                                                    let mut f = failed;
                                                    f.set(None);
                                                    let mut ff = failed_for;
                                                    ff.set(None);
                                                    let mut r = run;
                                                    r.restart();
                                                }), projection.schema_available)}
                                            }
                                        }
                                    }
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

#[allow(non_snake_case)]
pub fn TicketRecord(port: Arc<dyn PortalPort>, holding_slug: String, binding_id: String) -> Element {
    let scope = format!("{}\u{1f}{binding_id}", scope_key(&holding_slug, &port));
    rsx! {
        TicketRecordBodyView { key: "{scope}", port: Port(port), holding_slug: holding_slug, binding_id: binding_id }
    }
}

#[component]
fn TicketRecordBodyView(port: Port, holding_slug: String, binding_id: String) -> Element {
    ticket_record_body(port.0, holding_slug, binding_id)
}

fn ticket_record_body(port: Arc<dyn PortalPort>, holding_slug: String, binding_id: String) -> Element {
    let slug = holding_slug.clone();
    let held = use_signal(|| (port.clone(), slug.clone(), binding_id.clone()));
    let record = use_resource(move || {
        async move {
            let at_start = held.read().clone();
            let out = at_start.0.get_ticket(&at_start.2).await;
            (at_start, out)
        }
    });
    let list = use_resource(move || {
        async move {
            let at_start = held.read().clone();
            let out = at_start.0.list_tickets().await;
            (at_start, out)
        }
    });
    let attempt = use_signal(|| None::<TicketAttempt>);
    let failed = use_signal(|| None::<PortalError>);
    let failed_for = use_signal(|| None::<String>);
    let notice_for = use_signal(|| None::<TicketAckMark>);
    let notes = use_signal(HashMap::<String, String>::new);
    let run = use_resource(move || {
        async move {
            let at_start = held.read().clone();
            match attempt.read().clone() {
                Some(a) => Some((
                    at_start.clone(),
                    a.key.clone(),
                    at_start.0.acknowledge_ticket(&a.item_id, a.version, &a.response_id, a.response_version, &a.note, &a.key)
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
        let Some(Some((at_start, came_key, result))) = (*run.read()).clone() else {
            return;
        };
        if came_key != current.key {
            return;
        }
        let live_now = held.read().clone();
        if !Arc::ptr_eq(&at_start.0, &live_now.0) || at_start.1 != live_now.1 || at_start.2 != live_now.2 {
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
    if !Arc::ptr_eq(&held.read().0, &port) || held.read().1 != slug || held.read().2 != binding_id {
        let mut next_held = held;
        next_held.set((port.clone(), slug.clone(), binding_id.clone()));
        let mut next_attempt = attempt;
        next_attempt.set(None);
        let mut next_failed = failed;
        next_failed.set(None);
        let mut next_failed_for = failed_for;
        next_failed_for.set(None);
        let mut next_notice = notice_for;
        next_notice.set(None);
        let mut next_notes = notes;
        next_notes.set(HashMap::new());
        let mut next_record = record;
        next_record.restart();
        let mut next_list = list;
        next_list.restart();
        let mut next_run = run;
        next_run.restart();
    }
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
    let fresh_record = record_value.as_ref().and_then(|(at_start, out)| {
        (Arc::ptr_eq(&at_start.0, &port) && at_start.1 == slug && at_start.2 == binding_id).then_some(out)
    });
    let fresh_list = list_value.as_ref().and_then(|(at_start, out)| {
        (Arc::ptr_eq(&at_start.0, &port) && at_start.1 == slug && at_start.2 == binding_id).then_some(out)
    });
    rsx! {
        div { class: "ptl-root",
            style { "{CSS}" }
            {head("Support ticket", &slug)}
            p { class: "ptl-muted", "Only the public case summary and responses explicitly approved for your verified account appear here. Staff notes and original private files are not shared." }
            a { href: "/customer-portal/{escape(&slug_now)}/tickets", "Support tickets" }
            match view(fresh_list) {
                View::Wait => rsx! { p { class: "ptl-muted", "Loading your tickets…" } },
                View::Fail(error) => fail_block(error, retry_list),
                View::Ready(projection) => {
                    let busy = attempt.read().is_some();
                    rsx! {
                        if !projection.schema_available {
                            p { class: "ptl-muted", role: "status", "Support ticket access is not ready. Contact your administrator to finish setup." }
                        }
                        match view(fresh_record) {
                            View::Wait => rsx! { p { class: "ptl-muted", "Loading this ticket…" } },
                            View::Fail(error) => fail_block(error, retry_record),
                            View::Ready(Some(item)) if ticket_scope_matches(projection, &binding_id, item) => {
                                {ticket_card(item, &slug_now, notes, attempt, failed, failed_for, notice_for.read().clone(), busy, Callback::new(move |_: ()| {
                                    let mut f = failed;
                                    f.set(None);
                                    let mut ff = failed_for;
                                    ff.set(None);
                                    let mut r = run;
                                    r.restart();
                                }), projection.schema_available)}
                            }
                            View::Ready(_) => rsx! {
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
    failed: Signal<Option<PortalError>>,
    failed_for: Signal<Option<String>>,
    notice_for: Option<TicketAckMark>,
    busy: bool,
    on_retry: Callback<()>,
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
    let failed_now = failed.read().clone();
    let failed_for_now = failed_for.read().clone();
    let show_error = failed_for_now.as_deref() == Some(item.id.as_str());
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
        article { class: "ptl-card", id: "support-ticket-{escape(&item.id)}", aria_label: "Ticket {item.ticket_id}",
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
                                disabled: other_busy || (mine && !held) || !ack_ready || !note_valid,
                                onclick: move |_| {
                                    let held_now = attempt.read().clone();
                                    let failed_now = failed.read().clone();
                                    let failed_for_now = failed_for.read().clone();
                                    match ticket_ack_arm(
                                        held_now.as_ref(),
                                        failed_now.as_ref(),
                                        failed_for_now.as_deref(),
                                        &ack_id,
                                    ) {
                                        TicketAckArm::RetryHeld => on_retry.call(()),
                                        TicketAckArm::Blocked => {}
                                        TicketAckArm::Fresh => {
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
                                                if failed_for_now.as_deref() == Some(ack_id.as_str()) {
                                                    let mut f = failed;
                                                    f.set(None);
                                                    let mut ff = failed_for;
                                                    ff.set(None);
                                                }
                                            }
                                        }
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
                if let Some(error) = &failed_now {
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignupArm {
    Fresh,
    RetryHeld,
    Blocked,
}

pub fn signup_arm(
    intent: Option<&SignupIntent>,
    signup: &Option<Result<(), PortalError>>,
) -> SignupArm {
    match intent {
        None => SignupArm::Fresh,
        Some(_) => match signup {
            Some(Err(error)) if retryable(error) => SignupArm::RetryHeld,
            Some(Err(_)) => SignupArm::Fresh,
            _ => SignupArm::Blocked,
        },
    }
}

fn enroll_view(intent: &Option<SignupIntent>, signup: &Option<Result<(), PortalError>>, accept: &Option<Result<String, PortalError>>, accept_armed: bool) -> EnrollView {
    if let Some(Ok(url)) = accept {
        return EnrollView::Accepted(url.clone());
    }
    if accept_armed && accept.is_none() {
        return EnrollView::Sending;
    }
    if intent.is_some() && signup.is_none() {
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
    let scope = scope_key(&token, &port);
    rsx! {
        EnrollBodyView { key: "{scope}", port: Port(port), token: token, verified: verified }
    }
}

#[component]
fn EnrollBodyView(port: Port, token: String, verified: bool) -> Element {
    enroll_body(port.0, token, verified)
}

fn enroll_body(port: Arc<dyn PortalPort>, token: String, verified: bool) -> Element {
    let mut name = use_signal(String::new);
    let mut password = use_signal(String::new);
    let intent = use_signal(|| None::<SignupIntent>);
    let accept_intent = use_signal(|| None::<AcceptIntent>);
    let accept_retry = use_signal(|| 0i64);
    let first = port.clone();
    let signup_run = use_resource(move || {
        let p = first.clone();
        async move {
            match intent.read().clone() {
                Some(current) => Some((current.key.clone(), p.enroll_signup_with_key(&current.token, &current.name, &current.password, &current.key).await)),
                None => None,
            }
        }
    });
    let second = port.clone();
    let accept_run = use_resource(move || {
        let p = second.clone();
        async move {
            let _ = accept_retry.read();
            match accept_intent.read().clone() {
                Some(current) => Some((current.key.clone(), p.enroll_accept_with_key(&current.token, &current.key).await)),
                None => None,
            }
        }
    });
    let signup_tagged = (*signup_run.read()).clone().flatten();
    let intent_now = intent.read().clone();
    let signup_value = match signup_tagged {
        Some((key, result)) if intent_now.as_ref().is_some_and(|current| current.key == key) => {
            Some(result)
        }
        _ => None,
    };
    let accept_tagged = (*accept_run.read()).clone().flatten();
    let accept_now = accept_intent.read().clone();
    let accept_value = match accept_tagged {
        Some((key, result)) if accept_now.as_ref().is_some_and(|current| current.key == key) => {
            Some(result)
        }
        _ => None,
    };
    let view = enroll_view(&intent.read(), &signup_value, &accept_value, accept_intent.read().is_some());
    let accept_failed = accept_retry_ready(&accept_value);
    let signup_arm_now = signup_arm(intent_now.as_ref(), &signup_value);
    let signup_held = signup_arm_now == SignupArm::RetryHeld;
    let signup_done = matches!(signup_value, Some(Ok(())));
    let name_now = name.read().clone();
    let password_now = password.read().clone();
    let name_error = if name_now.trim().is_empty() || name_ok(&name_now) { None } else { Some("Enter your name (up to 100 characters).") };
    let password_error = if password_now.is_empty() || password_ok(&password_now) { None } else { Some("Choose a password of 12 to 200 characters.") };
    let armed = signup_ok(&token, &name_now, &password_now);
    let token_submit = token.clone();
    let on_signup = Callback::new(move |_: ()| {
        match signup_arm_now {
            SignupArm::RetryHeld => {
                let mut r = signup_run;
                r.restart();
            }
            SignupArm::Blocked => {}
            SignupArm::Fresh => {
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
            }
        }
    });
    let token_accept = token.clone();
    let on_accept = Callback::new(move |_: ()| {
        if accept_intent.read().is_some() {
            if accept_failed {
                let next = *accept_retry.read() + 1;
                let mut r = accept_retry;
                r.set(next);
            }
            return;
        }
        if accept_token_ok(&token_accept) {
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
    let retry_signup = on_signup.clone();
    rsx! {
        div { class: "ptl-root",
            style { "{CSS}" }
            {head("Accept Customer Portal invitation", "")}
            if token.is_empty() {
                if verified {
                    p { class: "ptl-notice", role: "status", "Your email verification step is complete. Sign in with the invited account, then accept the invitation." }
                }
                div { class: "ptl-empty", role: "alert",
                    p { class: "ptl-empty-title", "Invitation link required" }
                    p { class: "ptl-muted", "Open the complete private invitation link from your email. The link is removed from the address bar after it is read." }
                }
            } else {
                match &view {
                    EnrollView::Accepted(url) => rsx! {
                        div { class: "ptl-card", role: "status",
                            p { class: "ptl-empty-title", "Invitation accepted" }
                            if url.is_empty() {
                                p { class: "ptl-muted", "Reopen the Customer Portal from your account." }
                            } else {
                                p { class: "ptl-muted", "You can now open the Customer Portal for this approved document." }
                                a { href: "{url}", "Open Customer Portal" }
                            }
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
                            if signup_held {
                                p { class: "ptl-muted", "The original sign-up has no confirmed result. Retry it exactly as submitted." }
                                div { class: "ptl-action-row",
                                    button {
                                        class: "ptl-btn ptl-btn-ghost",
                                        type: "button",
                                        onclick: move |_| retry_signup.call(()),
                                        "Retry submitted sign-up"
                                    }
                                }
                            }
                            if matches!(&signup_value, Some(Err(signup_error)) if verification_delivery_failed(signup_error)) {
                                p { class: "ptl-muted", role: "status",
                                    "If an account was created, request a fresh verification email for the invited address from "
                                    a { href: "/verify-email", "Resend verification email" }
                                    "."
                                }
                            }
                            if matches!(&signup_value, Some(Ok(()))) {
                                p { class: "ptl-notice", role: "status", "Check the invited email address and verify your account. Then reopen this invitation link and sign in to accept it." }
                            }
                            if let Some(Err(signup_error)) = &signup_value {
                                if matches!(&accept_value, Some(Err(_))) && signup_error != error {
                                    p { class: "ptl-error", role: "alert", "{error_line(signup_error)}" }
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
                                    disabled: signup_held || signup_done,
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
                                    disabled: signup_held || signup_done,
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
                                        disabled: !armed || signup_held || signup_done,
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
                                    disabled: (accept_intent.read().is_some() && !accept_failed) || !accept_token_ok(&token),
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

#[component]
pub fn PortalLogin(
    context: LoginContext,
    signed_in: bool,
    mut email: Signal<String>,
    mut password: Signal<String>,
    mut dir_username: Signal<String>,
    mut dir_password: Signal<String>,
    busy: bool,
    failed: Option<PortalError>,
    on_sign_in: Callback<()>,
    on_directory: Callback<()>,
) -> Element {
    let route = login_route(&context, signed_in);
    let email_now = email.read().clone();
    let password_now = password.read().clone();
    let dir_username_now = dir_username.read().clone();
    let dir_password_now = dir_password.read().clone();
    let email_ready = login_email_ok(&email_now) && login_password_ok(&password_now);
    let directory_ready = context
        .directory
        .as_ref()
        .is_some_and(|directory| login_directory_ready(directory, &dir_username_now, &dir_password_now));
    rsx! {
        div { class: "ptl-root",
            style { "{CSS}" }
            {head("Welcome back.", "")}
            p { class: "ptl-muted", "Sign in to your workspace and pick up where you left off." }
            match &route {
                LoginRoute::Onward(target) => rsx! {
                    div { class: "ptl-card", role: "status",
                        p { class: "ptl-muted", "You are signed in." }
                        a { href: "{target}", "Continue" }
                    }
                },
                LoginRoute::Form => rsx! {
                    if context.expired_session {
                        p { class: "ptl-notice", role: "status", "Your session has expired. Sign in to continue to the requested page." }
                    }
                    if let Some(error) = &failed {
                        p { class: "ptl-error", role: "alert", "{error_line(error)}" }
                    }
                    if let Some(directory) = &context.directory {
                        section { class: "ptl-card", aria_label: "{directory.name}",
                            h2 { class: "ptl-h2", "{directory.name}" }
                            p { class: "ptl-muted", "Use your approved corporate identity." }
                            form {
                                onsubmit: move |event| {
                                    event.prevent_default();
                                    on_directory.call(());
                                },
                                if directory.mode == "ldaps" {
                                    label { class: "ptl-label", r#for: "ptl-directory-username", "Directory username" }
                                    input {
                                        id: "ptl-directory-username",
                                        class: "ptl-input",
                                        autocomplete: "username",
                                        required: true,
                                        disabled: busy,
                                        value: "{dir_username_now}",
                                        oninput: move |event| dir_username.set(event.value()),
                                    }
                                    label { class: "ptl-label", r#for: "ptl-directory-password", "Directory password" }
                                    input {
                                        id: "ptl-directory-password",
                                        class: "ptl-input",
                                        type: "password",
                                        autocomplete: "current-password",
                                        required: true,
                                        disabled: busy,
                                        value: "{dir_password_now}",
                                        oninput: move |event| dir_password.set(event.value()),
                                    }
                                }
                                div { class: "ptl-action-row",
                                    button {
                                        class: "ptl-btn",
                                        type: "submit",
                                        disabled: busy || !directory_ready,
                                        if busy { "Connecting…" } else if directory.mode == "oidc" { "Continue to corporate sign-in" } else { "Sign in with directory" }
                                    }
                                }
                            }
                        }
                    }
                    section { class: "ptl-card", aria_label: "Sign in",
                        form {
                            onsubmit: move |event| {
                                event.prevent_default();
                                on_sign_in.call(());
                            },
                            label { class: "ptl-label", r#for: "ptl-login-email", "Work email" }
                            input {
                                id: "ptl-login-email",
                                class: "ptl-input",
                                type: "email",
                                autocomplete: "username",
                                required: true,
                                disabled: busy,
                                value: "{email_now}",
                                oninput: move |event| email.set(event.value()),
                            }
                            label { class: "ptl-label", r#for: "ptl-login-password", "Password" }
                            input {
                                id: "ptl-login-password",
                                class: "ptl-input",
                                type: "password",
                                autocomplete: "current-password",
                                required: true,
                                disabled: busy,
                                value: "{password_now}",
                                oninput: move |event| password.set(event.value()),
                            }
                            div { class: "ptl-action-row",
                                button {
                                    class: "ptl-btn",
                                    type: "submit",
                                    disabled: busy || !email_ready,
                                    if busy { "Signing in…" } else { "Sign in" }
                                }
                            }
                        }
                    }
                    div { class: "ptl-action-row",
                        if context.registration {
                            a { href: "/signup", "Create an account" }
                        }
                        a { href: "/forgot-password", "Forgot password?" }
                        a { href: "/verify-email", "Verify email" }
                    }
                    p { class: "ptl-muted", "Access is based on your assigned workspace and role." }
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use dioxus::dioxus_vdom::{AttributeValue, Mutation, Mutations};
    use dioxus::prelude::*;

    use super::{
        EnrollForm, EnrollView, LoginRoute, PortalHomePreselected, PortalLogin, RecordDetail,
        SignupArm, SignupIntent, TicketAckArm, TicketAttempt,
        accept_retry_ready, accept_token_ok, cancel_reason_ok, cancellable, enroll_view,
        evidence_download_href, evidence_download_ready, evidence_preview_href,
        evidence_preview_ready, evidence_state_text, evidence_tag, fresh, login_directory_ready,
        login_email_ok, login_password_ok, login_route,
        malformed_evidence_reply, order_anchor, pinned_rows, receipt_text, record_scope_matches,
        refund_line, retryable, scope_key, selected_record, signup_arm, ticket_ack_arm,
        ticket_scope_matches, ticket_sign_in_href, upload_retryable,
    };
    use crate::port::{
        BindingScope, EvidenceLink, EvidenceSet, Fulfillment, Fut, LoginContext, LoginDirectory,
        PendingRefund, PortalError, PortalPage, PortalPort, PortalRecord, QuickAccess,
        RecordAction, RecordReceipt, SharedFile, Thread, TicketItem, TicketProjection,
    };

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
    fn evidence_download_href_is_original_variant() {
        assert_eq!(
            evidence_download_href("acme", "link-1"),
            "/api/customer-portal/acme/attachments/attachment-links/link-1/content?variant=original"
        );
        assert_eq!(
            evidence_download_href("a/b c", "x/y"),
            "/api/customer-portal/a%2Fb%20c/attachments/attachment-links/x%2Fy/content?variant=original"
        );
    }

    #[test]
    fn evidence_download_gate_requires_ready_link() {
        assert!(evidence_download_ready(&sample_link("l1", Some("available"), "draft", true)));
        assert!(evidence_download_ready(&sample_link("l2", Some("available"), "draft", false)));
        assert!(evidence_download_ready(&sample_link("l3", Some("available"), "bound", false)));
        assert!(!evidence_download_ready(&sample_link("l4", Some("scanning"), "draft", true)));
        assert!(!evidence_download_ready(&sample_link("l5", Some("malware_rejected"), "draft", false)));
        assert!(!evidence_download_ready(&sample_link("l6", Some("available"), "withdrawn", true)));
        assert!(!evidence_download_ready(&sample_link("l7", None, "draft", false)));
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

    #[test]
    fn malformed_evidence_reply_denies_upload_retry() {
        let denied = PortalError::Unavailable("malformed support evidence reply".to_owned());
        assert!(malformed_evidence_reply(&denied));
        assert!(retryable(&denied));
        assert!(!upload_retryable(&denied));
        for error in [
            PortalError::Unavailable("down".to_owned()),
            PortalError::Unauthorized,
            PortalError::VerificationDeliveryFailed("undelivered".to_owned()),
        ] {
            assert!(!malformed_evidence_reply(&error), "{error:?}");
            assert!(upload_retryable(&error), "{error:?}");
        }
        for error in [
            PortalError::Conflict("changed".to_owned()),
            PortalError::NotFound,
            PortalError::Invalid("bad".to_owned()),
        ] {
            assert!(!malformed_evidence_reply(&error), "{error:?}");
            assert!(!upload_retryable(&error), "{error:?}");
        }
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
            pending_refunds: Vec::new(),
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
        let cancel_reason = use_signal(String::new);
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
                cancel_reason,
                attempt: None,
                failed: None,
                notice: None,
                on_ack: Callback::new(|_: ()| {}),
                on_support: Callback::new(|_: ()| {}),
                on_cancel: Callback::new(|_: ()| {}),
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

    fn denied_record() -> PortalRecord {
        let mut record = sample_record();
        record.shared_files = vec![SharedFile {
            link_id: "shared-1".to_owned(),
            label: "Shared invoice".to_owned(),
            preview_available: true,
        }];
        record
    }

    #[component]
    fn DeniedDetailRoot() -> Element {
        let withdraw_reason = use_signal(String::new);
        let note = use_signal(String::new);
        let cancel_reason = use_signal(String::new);
        rsx! {
            RecordDetail {
                slug: "acme".to_owned(),
                record: denied_record(),
                scope: None,
                threads: vec![Thread {
                    request_id: "req-1".to_owned(),
                    requested_at: 5,
                    note: "secret-note".to_owned(),
                    response: None,
                    acknowledged_at: None,
                    closed_at: None,
                }],
                threads_loading: false,
                threads_error: Some(PortalError::Unavailable("denied-threads-error".to_owned())),
                support_attempt: None,
                support_failed: None,
                support_failed_for: None,
                support_notice: None,
                on_support_ack: Callback::new(|_: String| {}),
                evidence: sample_sets(),
                evidence_loading: false,
                evidence_error: Some(PortalError::Unavailable("denied-evidence-error".to_owned())),
                evidence_refreshing: true,
                withdraw_reason,
                withdraw_attempt: None,
                withdraw_failed: None,
                withdraw_notice: None,
                note,
                cancel_reason,
                attempt: None,
                failed: None,
                notice: None,
                on_ack: Callback::new(|_: ()| {}),
                on_support: Callback::new(|_: ()| {}),
                on_cancel: Callback::new(|_: ()| {}),
                on_retry: Callback::new(|_: ()| {}),
                on_retry_threads: Callback::new(|_: ()| {}),
                on_retry_evidence: Callback::new(|_: ()| {}),
                on_withdraw: Callback::new(|_: String| {}),
                upload_available: true,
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
        assert!(has("Withdraw file link-ready.jpg"));
        assert!(has("Withdraw file link-scan.jpg"));
        assert!(has("Withdraw file link-bound.jpg"));
        assert!(has("Withdraw file link-rejected.jpg"));
        assert!(!has("Withdraw file link-gone.jpg"));
        assert!(!has("attachment-links/link-rejected/content"));
        assert!(has("/api/customer-portal/acme/attachments/attachment-links/link-ready/content?variant=original"));
        assert!(has("Download original"));
        assert!(has("/api/customer-portal/acme/attachments/attachment-links/link-bound/content?variant=original"));
    }

    struct Stub;

    impl PortalPort for Stub {
        fn list_records<'a>(&'a self) -> Fut<'a, PortalPage> {
            Box::pin(async move { Err(PortalError::Unavailable("stub".into())) })
        }

        fn get_record_scope<'a>(&'a self, _binding_id: &'a str) -> Fut<'a, Option<BindingScope>> {
            Box::pin(async move { Ok(None) })
        }

        fn list_support_threads<'a>(
            &'a self,
            _binding_id: &'a str,
        ) -> Fut<'a, Option<Vec<Thread>>> {
            Box::pin(async move { Ok(None) })
        }

        fn get_quick_access<'a>(&'a self) -> Fut<'a, QuickAccess> {
            Box::pin(async move { Err(PortalError::Unavailable("stub".into())) })
        }

        fn list_tickets<'a>(&'a self) -> Fut<'a, TicketProjection> {
            Box::pin(async move { Err(PortalError::Unavailable("stub".into())) })
        }

        fn get_ticket<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<TicketItem>> {
            Box::pin(async move { Ok(None) })
        }
    }

    #[test]
    fn scope_key_tracks_slug_and_port_instance() {
        let first: std::sync::Arc<dyn PortalPort> = std::sync::Arc::new(Stub);
        let same = first.clone();
        let switched: std::sync::Arc<dyn PortalPort> = std::sync::Arc::new(Stub);
        let base = scope_key("acme", &first);
        assert_eq!(scope_key("acme", &same), base);
        assert_ne!(scope_key("northstar", &first), base);
        assert_ne!(scope_key("acme", &switched), base);
    }

    #[test]
    fn fresh_rejects_prior_selection_and_keeps_same_scope_refresh() {
        let prior = Some(("binding-1".to_owned(), Ok::<i64, PortalError>(1)));
        let refreshed = Some(("binding-1".to_owned(), Ok::<i64, PortalError>(2)));
        assert_eq!(fresh(Some("binding-2"), &prior), None);
        assert_eq!(fresh(Some("binding-1"), &prior), Some(&Ok::<i64, PortalError>(1)));
        assert_eq!(fresh(Some("binding-1"), &refreshed), Some(&Ok::<i64, PortalError>(2)));
        let failed = Some((
            "binding-1".to_owned(),
            Err::<i64, PortalError>(PortalError::NotFound),
        ));
        assert_eq!(fresh(Some("binding-2"), &failed), None);
        assert_eq!(fresh(None, &prior), None);
        assert_eq!(fresh::<i64>(Some("binding-1"), &None), None);
    }

    #[test]
    fn evidence_tag_tracks_binding_and_version() {
        assert_eq!(evidence_tag("binding-1", Some(3)), "binding-1\u{1f}3");
        assert_ne!(evidence_tag("binding-1", Some(3)), evidence_tag("binding-1", Some(4)));
        assert_ne!(evidence_tag("binding-1", Some(3)), evidence_tag("binding-2", Some(3)));
        assert_ne!(evidence_tag("binding-1", None), evidence_tag("binding-1", Some(3)));
        let source = include_str!("screens.rs");
        assert!(source.contains("fresh(picked_id.as_deref(), &*scope_guard)"));
        assert!(source.contains("fresh(picked_id.as_deref(), &*threads_guard)"));
        assert!(source.contains("evidence_tag(&id, Some(version))"));
        assert!(source.contains("tag != evidence_tag(&binding_id, Some(version))"));
        assert!(source.contains("gen != *pick_gen.read()"));
    }

    #[test]
    fn every_screen_entry_is_keyed_by_scope() {
        let source = include_str!("screens.rs");
        for name in ["PortalHome", "TicketList", "TicketRecord", "Enroll"] {
            let needle = format!("{name}BodyView {{ key:");
            assert!(source.contains(&needle), "missing keyed {name}");
        }
    }

    fn pinned_record(id: &str, number: &str, version: i64) -> PortalRecord {
        let mut record = sample_record();
        record.binding_id = id.to_owned();
        record.number = number.to_owned();
        record.binding_version = version;
        record
    }

    #[test]
    fn pinned_rows_resolve_saved_order_and_drop_unknown_ids() {
        let page = PortalPage {
            items: vec![
                pinned_record("binding-1", "SO-1", 3),
                pinned_record("binding-2", "SO-2", 1),
                pinned_record("binding-3", "SO-3", 2),
            ],
        };
        let rows = pinned_rows(
            &page,
            Some(&[
                "order:binding-3".to_owned(),
                "order:binding-unknown".to_owned(),
                "order:binding-1".to_owned(),
                "order:binding-3".to_owned(),
            ]),
        );
        assert_eq!(
            rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            vec!["binding-3", "binding-1"]
        );
        assert_eq!(rows[0].title, "SO-3");
        assert_eq!(rows[0].version, 2);
        assert_eq!(rows[1].version, 3);
        assert!(include_str!("screens.rs").contains("pinned_rows(page, pref.pinned_ids.as_deref())"));
    }

    #[test]
    fn pinned_rows_default_to_first_six_when_no_saved_pins() {
        let page = PortalPage {
            items: (1..=8)
                .map(|n| pinned_record(&format!("binding-{n}"), &format!("SO-{n}"), n))
                .collect(),
        };
        let rows = pinned_rows(&page, None);
        assert_eq!(rows.len(), 6);
        assert_eq!(rows[0].id, "binding-1");
        assert_eq!(rows[5].id, "binding-6");
        assert!(pinned_rows(&page, Some(&[])).is_empty());
    }

    #[test]
    fn pinned_rows_cap_saved_at_six() {
        let page = PortalPage {
            items: (1..=8)
                .map(|n| pinned_record(&format!("binding-{n}"), &format!("SO-{n}"), n))
                .collect(),
        };
        let mut saved = vec!["order:binding-unknown".to_owned()];
        saved.extend((1..=8).rev().map(|n| format!("order:binding-{n}")));
        let rows = pinned_rows(&page, Some(&saved));
        assert_eq!(
            rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            vec!["binding-8", "binding-7", "binding-6", "binding-5", "binding-4", "binding-3"]
        );
    }

    #[test]
    fn pinned_rows_ignore_unsaved_and_rejected() {
        let page = PortalPage {
            items: vec![
                pinned_record("binding-1", "SO-1", 3),
                pinned_record("binding-2", "SO-2", 1),
                pinned_record("binding-3", "SO-3", 2),
            ],
        };
        let saved = vec!["order:binding-3".to_owned(), "order:binding-1".to_owned()];
        let draft = vec!["order:binding-2".to_owned()];
        let want = vec!["binding-3", "binding-1"];
        assert_eq!(
            pinned_rows(&page, Some(&saved)).iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            want
        );
        assert_ne!(
            pinned_rows(&page, Some(&draft)).iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            want
        );
        assert_eq!(
            pinned_rows(&page, Some(&saved.clone())).iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            want
        );
        let source = include_str!("screens.rs");
        assert!(source.contains("pinned_rows(page, pref.pinned_ids.as_deref())"));
        assert!(!source.contains(&format!("pinned_rows(page, Some(&{})", "draft")));
        assert!(!source.contains(&format!("pinned_rows(page, {})", "pins_now.as_deref()")));
    }

    fn sample_ticket_item(id: &str) -> TicketItem {
        TicketItem {
            id: id.to_owned(),
            ticket_id: format!("t-{id}"),
            subject: "Help".to_owned(),
            summary: "Need help".to_owned(),
            customer_name: "Ann".to_owned(),
            version: 2,
            expires_at: 999,
            response: None,
            acknowledged_at: None,
            shared_files: Vec::new(),
        }
    }

    #[test]
    fn ticket_scope_matches_rejects_mismatched_ids() {
        let item = sample_ticket_item("tb1");
        let projection = TicketProjection {
            schema_available: true,
            context_key: "ctx1".to_owned(),
            items: vec![item.clone()],
        };
        assert!(ticket_scope_matches(&projection, "tb1", &item));
        assert!(!ticket_scope_matches(&projection, "tb2", &item));
        assert!(!ticket_scope_matches(&projection, "tb1", &sample_ticket_item("other")));
        let empty = TicketProjection {
            schema_available: true,
            context_key: "ctx1".to_owned(),
            items: Vec::new(),
        };
        assert!(!ticket_scope_matches(&empty, "tb1", &item));
        assert!(include_str!("screens.rs").contains("ticket_scope_matches(projection, &binding_id, item)"));
        assert!(include_str!("screens.rs").contains("TicketRecord(detail_port, detail_slug, id.clone())"));
    }

    #[test]
    fn ticket_sign_in_href_preserves_tickets_deep_link_and_fails_closed() {
        assert_eq!(
            ticket_sign_in_href("acme").as_deref(),
            Some("/public/launch?next=%2Fcustomer-portal%2Facme%2Ftickets")
        );
        assert_eq!(ticket_sign_in_href(""), None);
        assert_eq!(ticket_sign_in_href("a/b"), None);
        assert_eq!(ticket_sign_in_href("../evil"), None);
        assert_eq!(ticket_sign_in_href("a b"), None);
        let source = include_str!("screens.rs");
        assert!(source.contains("ticket_fail_block(error, &slug_now, retry_list)"));
        assert!(source.contains("support-ticket-{escape(&item.id)}"));
    }

    #[test]
    fn pending_retries_never_restart_in_flight_attempts() {
        let source = include_str!("screens.rs");
        assert!(source.contains("if att_ack.read().is_some()"));
        assert!(source.contains("fail_withdraw.read().as_ref().is_some_and(retryable)"));
        assert!(source.contains("fail_support.read().as_ref().is_some_and(retryable)"));
        assert!(source.contains("other_busy || (mine && !held)"));
        assert!(source.contains("on_retry.call(())"));
        let held_link = format!(".is_some_and(|held| held.{} == {})", "link_id", "link_id");
        let held_req = format!(".is_some_and(|held| held.{} == {})", "request_id", "request_id");
        assert!(!source.contains(&held_link));
        assert!(!source.contains(&held_req));
    }

    #[test]
    fn record_scope_matches_requires_selected_binding() {
        let record = sample_record();
        let scope = BindingScope {
            id: "binding-1".to_owned(),
            company_id: "co1".to_owned(),
            branch_id: None,
            department_id: None,
            version: 3,
        };
        assert!(record_scope_matches(&record, &scope));
        let foreign = BindingScope {
            id: "binding-2".to_owned(),
            ..scope.clone()
        };
        assert!(!record_scope_matches(&record, &foreign));
        let source = include_str!("screens.rs");
        assert!(source.contains("record_scope_matches(record, scope)"));
        assert!(source.contains("record_scope_matches(&record_ack_thread, scope)"));
    }

    #[test]
    fn selected_record_only_resolves_supported_page_items() {
        let page = PortalPage {
            items: vec![pinned_record("binding-1", "SO-1", 3)],
        };
        assert_eq!(
            selected_record(&page, Some("binding-1")).map(|record| record.number.as_str()),
            Some("SO-1")
        );
        assert_eq!(selected_record(&page, Some("binding-unknown")), None);
        assert_eq!(selected_record(&page, None), None);
        assert!(include_str!("screens.rs").contains("(None, true) => rsx!"));
    }

    #[test]
    fn record_detail_denied_hides_shared_evidence_and_threads() {
        let mut dom = VirtualDom::new_with_props(DeniedDetailRoot, ());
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
        assert!(has("This document is not available to your account."));
        assert!(!has("Shared invoice"));
        assert!(!has("attachments/shared/shared-1/content"));
        assert!(!has("link-ready.jpg"));
        assert!(!has("attachment-links/link-ready/content"));
        assert!(!has("secret-note"));
        assert!(!has("denied-evidence-error"));
        assert!(!has("denied-threads-error"));
        assert!(!has("Try again"));
        assert!(has("No evidence files yet"));
        assert!(has("No support threads yet."));
        assert!(!has("Withdraw file"));
        assert!(!has("Photo or document (up to 10 MB)"));
        assert!(!has("Wait for file scan"));
        assert!(!has("Checking whether your files have passed their security scan"));
        assert!(has("Send support request"));
    }

    fn EnrollEmptyVerifiedRoot() -> Element {
        EnrollForm(std::sync::Arc::new(Stub), String::new(), true)
    }

    #[test]
    fn enroll_form_verified_empty_token_shows_verified_note() {
        let mut dom = VirtualDom::new_with_props(EnrollEmptyVerifiedRoot, ());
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
        assert!(has("Invitation link required"));
        assert!(has(
            "Your email verification step is complete. Sign in with the invited account, then accept the invitation."
        ));
        assert!(!has("Create the invited account"));
    }

    #[test]
    fn enroll_view_accept_denial_outranks_signup_success() {
        let denied = PortalError::Conflict("already accepted".to_owned());
        match enroll_view(&None, &Some(Ok(())), &Some(Err(denied.clone())), true) {
            EnrollView::Failed(error) => assert_eq!(error, denied),
            _ => panic!("accept denial must stay visible after signup success"),
        }
        let missing = PortalError::NotFound;
        match enroll_view(&None, &None, &Some(Err(missing.clone())), true) {
            EnrollView::Failed(error) => assert_eq!(error, missing),
            _ => panic!("accept denial must stay visible without signup"),
        }
        let signup_denied = PortalError::Conflict("signup denied".to_owned());
        match enroll_view(&None, &Some(Err(signup_denied)), &Some(Err(denied.clone())), true) {
            EnrollView::Failed(error) => assert_eq!(error, denied),
            _ => panic!("accept denial must outrank signup failure"),
        }
        let flat: String = include_str!("screens.rs").chars().filter(|c| !c.is_whitespace()).collect();
        let clear = format!("letmutt=accept_intent;{}.set(None)", "t");
        let arm = format!("letmutt=accept_intent;{}.set(Some(AcceptIntent", "t");
        assert!(!flat.contains(clear.as_str()));
        assert!(flat.contains(arm.as_str()));
    }

    #[test]
    fn enroll_view_signup_sending_outranks_stale_accept_denial() {
        let intent = SignupIntent {
            token: "tok-1".to_owned(),
            name: "Ada".to_owned(),
            password: "correct-horse-12".to_owned(),
            key: "signup-key".to_owned(),
        };
        let denied = PortalError::Conflict("already accepted".to_owned());
        match enroll_view(&Some(intent), &None, &Some(Err(denied)), true) {
            EnrollView::Sending => {}
            _ => panic!("pending signup must stay visible over stale accept denial"),
        }
    }

    #[test]
    fn ticket_ack_arm_blocks_duplicate_and_rapid_second_activation() {
        let held = TicketAttempt {
            item_id: "tb1".to_owned(),
            version: 2,
            response_id: "resp-1".to_owned(),
            response_version: 1,
            note: "thanks".to_owned(),
            key: "ack-key".to_owned(),
        };
        let unknown = PortalError::Unavailable("request outcome unknown".to_owned());
        assert_eq!(ticket_ack_arm(None, None, None, "tb1"), TicketAckArm::Fresh);
        assert_eq!(
            ticket_ack_arm(Some(&held), None, None, "tb1"),
            TicketAckArm::Blocked
        );
        assert_eq!(
            ticket_ack_arm(Some(&held), Some(&unknown), Some("tb1"), "tb1"),
            TicketAckArm::RetryHeld
        );
        assert_eq!(
            ticket_ack_arm(Some(&held), Some(&unknown), Some("tb2"), "tb1"),
            TicketAckArm::Blocked
        );
        assert_eq!(
            ticket_ack_arm(
                Some(&held),
                Some(&PortalError::Conflict("stale".to_owned())),
                Some("tb1"),
                "tb1",
            ),
            TicketAckArm::Blocked
        );
        assert_eq!(
            ticket_ack_arm(Some(&held), Some(&unknown), Some("tb1"), "tb2"),
            TicketAckArm::Blocked
        );
        assert_eq!(
            ticket_ack_arm(None, Some(&unknown), Some("tb1"), "tb1"),
            TicketAckArm::Fresh
        );
    }

    #[test]
    fn ticket_fresh_ack_clears_stale_failure_for_same_item_only() {
        let stale = PortalError::Conflict("stale".to_owned());
        assert!(!retryable(&stale));
        assert_eq!(
            ticket_ack_arm(None, Some(&stale), Some("tb1"), "tb1"),
            TicketAckArm::Fresh
        );
        assert_eq!(
            ticket_ack_arm(None, Some(&stale), Some("tb2"), "tb1"),
            TicketAckArm::Fresh
        );
        let source = include_str!("screens.rs");
        let fresh_at = source.find("TicketAckArm::Fresh =>").expect("fresh arm");
        let tail = &source[fresh_at..];
        let arm_at = tail.find("attempt.set(Some(TicketAttempt").expect("fresh attempt arm");
        let clear_at = tail
            .find("failed_for_now.as_deref() == Some(ack_id.as_str())")
            .expect("scoped stale failure clear");
        assert!(arm_at < clear_at);
        let scoped = &tail[clear_at..];
        assert!(scoped.contains("let mut f = failed;"));
        assert!(scoped.contains("f.set(None);"));
        assert!(scoped.contains("ff.set(None);"));
    }

    #[test]
    fn enroll_view_accepted_without_url_keeps_fallback() {
        match enroll_view(&None, &None, &Some(Ok(String::new())), true) {
            EnrollView::Accepted(url) => assert!(url.is_empty()),
            _ => panic!("accepted without url must stay visible"),
        }
        match enroll_view(
            &None,
            &None,
            &Some(Ok("/customer-portal/acme".to_owned())),
            true,
        ) {
            EnrollView::Accepted(url) => assert_eq!(url, "/customer-portal/acme"),
            _ => panic!("accepted with url must carry the portal link"),
        }
        let source = include_str!("screens.rs");
        assert!(source.contains("if url.is_empty()"));
        assert!(source.contains("Reopen the Customer Portal from your account."));
        assert!(source.contains("a { href: \"{url}\", \"Open Customer Portal\" }"));
    }

    #[test]
    fn accept_retry_ready_only_after_failed_attempt() {
        assert!(accept_retry_ready(&Some(Err(PortalError::Conflict(
            "already accepted".to_owned()
        )))));
        assert!(accept_retry_ready(&Some(Err(PortalError::Invalid(
            "bad token".to_owned()
        )))));
        assert!(accept_retry_ready(&Some(Err(PortalError::NotFound))));
        assert!(!accept_retry_ready(&None));
        assert!(!accept_retry_ready(&Some(Ok(
            "/customer-portal/acme".to_owned()
        ))));
        let flat: String = include_str!("screens.rs").chars().filter(|c| !c.is_whitespace()).collect();
        assert!(flat.contains("accept_intent.read().is_some()&&!accept_failed"));
        assert!(flat.contains("letmutr=accept_retry;"));
    }

    #[test]
    fn signup_arm_replays_held_intent_only_after_ambiguous_failure() {
        let intent = SignupIntent {
            token: "tok-1".to_owned(),
            name: "Ada".to_owned(),
            password: "correct-horse-12".to_owned(),
            key: "signup-key".to_owned(),
        };
        assert_eq!(signup_arm(None, &None), SignupArm::Fresh);
        assert_eq!(signup_arm(Some(&intent), &None), SignupArm::Blocked);
        for error in [
            PortalError::Unavailable("request outcome unknown".to_owned()),
            PortalError::Unauthorized,
            PortalError::VerificationDeliveryFailed("delivery failed".to_owned()),
        ] {
            assert_eq!(
                signup_arm(Some(&intent), &Some(Err(error))),
                SignupArm::RetryHeld
            );
        }
        for error in [
            PortalError::Conflict("already created".to_owned()),
            PortalError::Invalid("name rejected".to_owned()),
            PortalError::NotFound,
        ] {
            assert_eq!(
                signup_arm(Some(&intent), &Some(Err(error))),
                SignupArm::Fresh
            );
        }
        assert_eq!(
            signup_arm(Some(&intent), &Some(Ok(()))),
            SignupArm::Blocked
        );
        let source = include_str!("screens.rs");
        let arm_at = source
            .find("SignupArm::RetryHeld =>")
            .expect("held signup arm");
        let tail = &source[arm_at..];
        let blocked_at = tail
            .find("SignupArm::Blocked => {}")
            .expect("blocked signup arm");
        let held_branch = &tail[..blocked_at];
        assert!(held_branch.contains("signup_run"));
        assert!(held_branch.contains("r.restart();"));
        assert!(!held_branch.contains("candidate"));
        assert!(!held_branch.contains("it.set"));
        assert!(source.contains("disabled: signup_held || signup_done"));
        assert!(source.contains("disabled: !armed || signup_held || signup_done"));
    }

    #[test]
    fn held_signup_keeps_retry_control_after_definitive_accept_error() {
        let intent = SignupIntent {
            token: "tok-1".to_owned(),
            name: "Ada".to_owned(),
            password: "correct-horse-12".to_owned(),
            key: "signup-key".to_owned(),
        };
        assert_eq!(
            signup_arm(
                Some(&intent),
                &Some(Err(PortalError::Unavailable(
                    "request outcome unknown".to_owned()
                )))
            ),
            SignupArm::RetryHeld
        );
        let denied = PortalError::Conflict("already accepted".to_owned());
        match enroll_view(
            &Some(intent),
            &Some(Err(PortalError::Unavailable(
                "request outcome unknown".to_owned(),
            ))),
            &Some(Err(denied.clone())),
            true,
        ) {
            EnrollView::Failed(error) => {
                assert_eq!(error, denied);
                assert!(!retryable(&error));
            }
            _ => panic!("definitive accept error must stay primary"),
        }
        let source = include_str!("screens.rs");
        let note_at = source
            .find("The original sign-up has no confirmed result.")
            .expect("held signup note");
        let tail = &source[note_at..];
        assert!(tail.contains("Retry submitted sign-up"));
        assert!(tail.contains("retry_signup.call(())"));
        assert!(source.contains("let retry_signup = on_signup.clone();"));
    }

    #[test]
    fn accept_token_ok_matches_enrollment_token_bounds() {
        assert!(accept_token_ok("tok-1"));
        assert!(accept_token_ok(&"t".repeat(2048)));
        assert!(!accept_token_ok(""));
        assert!(!accept_token_ok("tok\u{1}1"));
        assert!(!accept_token_ok(&"t".repeat(2049)));
    }

    #[test]
    fn order_anchor_matches_legacy_card_id() {
        assert_eq!(order_anchor("binding-1"), "customer-order-binding-1");
        assert_eq!(order_anchor("a/b c"), "customer-order-a%2Fb%20c");
    }

    #[test]
    fn portal_home_preselected_wires_order_into_scoped_detail() {
        let source = include_str!("screens.rs");
        assert!(source.contains("pub fn PortalHomePreselected("));
        assert!(source.contains(
            "PortalHomeBodyView { key: \"{scope}\", port: Port(port), holding_slug: holding_slug, order: order }"
        ));
        assert!(source.contains("use_signal(move || initial_pick.clone())"));
        assert!(source.contains("record.binding_id == want"));
        assert!(source.contains("id: \"{anchor}\""));
        assert!(source.contains("href: \"#customer-portal-content\""));
        assert!(source.contains("main { id: \"customer-portal-content\", tabindex: \"-1\","));
        assert!(source.contains("(None, true) => rsx!"));
    }

    #[test]
    fn portal_home_deep_link_wires_validated_order_into_preselected_home() {
        let source = include_str!("screens.rs");
        assert!(source.contains("pub fn PortalHomeDeepLink("));
        assert!(source.contains("portal_order_deep_link(Some(&target), &holding_slug)"));
        assert!(source.contains("PortalHomePreselected(port, holding_slug, order)"));
    }

    struct ScopeDenied;

    impl PortalPort for ScopeDenied {
        fn list_records<'a>(&'a self) -> Fut<'a, PortalPage> {
            Box::pin(async move {
                let mut record = sample_record();
                record.fulfillments = vec![Fulfillment {
                    number: "DN-9".to_owned(),
                    created_at: 7,
                    recorded: true,
                }];
                Ok(PortalPage {
                    items: vec![record],
                })
            })
        }

        fn get_record_scope<'a>(&'a self, _binding_id: &'a str) -> Fut<'a, Option<BindingScope>> {
            Box::pin(async move { Err(PortalError::NotFound) })
        }

        fn list_support_threads<'a>(
            &'a self,
            _binding_id: &'a str,
        ) -> Fut<'a, Option<Vec<Thread>>> {
            Box::pin(async move {
                Ok(Some(vec![Thread {
                    request_id: "req-9".to_owned(),
                    requested_at: 5,
                    note: "secret-thread-note".to_owned(),
                    response: None,
                    acknowledged_at: None,
                    closed_at: None,
                }]))
            })
        }

        fn get_quick_access<'a>(&'a self) -> Fut<'a, QuickAccess> {
            Box::pin(async move {
                Ok(QuickAccess {
                    pinned_ids: Some(Vec::new()),
                    version: 0,
                })
            })
        }

        fn list_tickets<'a>(&'a self) -> Fut<'a, TicketProjection> {
            Box::pin(async move { Err(PortalError::Unavailable("stub".into())) })
        }

        fn get_ticket<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<TicketItem>> {
            Box::pin(async move { Ok(None) })
        }
    }

    #[component]
    fn ScopeDeniedRoot() -> Element {
        PortalHomePreselected(
            std::sync::Arc::new(ScopeDenied),
            "acme".to_owned(),
            Some("binding-1".to_owned()),
        )
    }

    #[test]
    fn portal_home_scope_failure_shows_error_without_record_detail() {
        let mut dom = VirtualDom::new_with_props(ScopeDeniedRoot, ());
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
        assert!(has("That record was not found."));
        assert!(has("SO-1"));
        assert!(!has("Deliveries"));
        assert!(!has("DN-9"));
        assert!(!has("secret-thread-note"));
        assert!(!has("Acknowledge this response"));
    }

    fn login_context_sample(next: Option<&str>) -> LoginContext {
        LoginContext {
            next: next.map(str::to_owned),
            directory: Some(LoginDirectory {
                id: "01234567-89ab-cdef-0123-456789abcdef".to_owned(),
                name: "Acme AD".to_owned(),
                mode: "ldaps".to_owned(),
            }),
            expired_session: true,
            registration: true,
        }
    }

    #[test]
    fn login_route_signed_in_goes_onward_and_denies_evil_next() {
        let ready = login_context_sample(Some("/holdings/acme/customer-portal/acme"));
        match login_route(&ready, true) {
            LoginRoute::Onward(target) => {
                assert_eq!(target, "/holdings/acme/customer-portal/acme")
            }
            LoginRoute::Form => {
                panic!("signed-in user must not receive a second sign-in workflow")
            }
        }
        let bare = login_context_sample(None);
        match login_route(&bare, true) {
            LoginRoute::Onward(target) => assert_eq!(target, "/"),
            LoginRoute::Form => panic!("signed-in user must go onward"),
        }
        let evil = login_context_sample(Some("//evil.test/holdings/acme"));
        match login_route(&evil, true) {
            LoginRoute::Onward(target) => assert_eq!(target, "/"),
            LoginRoute::Form => panic!("signed-in user must go onward"),
        }
        assert!(matches!(login_route(&ready, false), LoginRoute::Form));
    }

    #[test]
    fn login_gates_match_account_sign_in_bounds() {
        assert!(login_email_ok("person@acme.test"));
        assert!(!login_email_ok(""));
        assert!(!login_email_ok("person @acme.test"));
        assert!(login_password_ok("correct horse"));
        assert!(!login_password_ok(""));
        assert!(login_password_ok(&"a".repeat(128)));
        assert!(!login_password_ok(&"a".repeat(129)));
        let ldaps = LoginDirectory {
            id: "01234567-89ab-cdef-0123-456789abcdef".to_owned(),
            name: "Acme AD".to_owned(),
            mode: "ldaps".to_owned(),
        };
        assert!(!login_directory_ready(&ldaps, "", "secret"));
        assert!(login_directory_ready(&ldaps, "person", "secret"));
        let oidc = LoginDirectory {
            id: "01234567-89ab-cdef-0123-456789abcdef".to_owned(),
            name: "Acme AD".to_owned(),
            mode: "oidc".to_owned(),
        };
        assert!(login_directory_ready(&oidc, "", ""));
    }

    #[component]
    fn SignedInLoginRoot() -> Element {
        let email = use_signal(String::new);
        let password = use_signal(String::new);
        let dir_username = use_signal(String::new);
        let dir_password = use_signal(String::new);
        rsx! {
            PortalLogin {
                context: login_context_sample(Some("/holdings/acme/customer-portal/acme")),
                signed_in: true,
                email,
                password,
                dir_username,
                dir_password,
                busy: false,
                failed: None,
                on_sign_in: Callback::new(|_: ()| {}),
                on_directory: Callback::new(|_: ()| {}),
            }
        }
    }

    #[test]
    fn portal_login_signed_in_redirects_onward_without_second_workflow() {
        let mut dom = VirtualDom::new_with_props(SignedInLoginRoot, ());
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
        assert!(has("/holdings/acme/customer-portal/acme"));
        assert!(has("Continue"));
        assert!(has("You are signed in."));
        assert!(!has("Work email"));
        assert!(!has("Your session has expired. Sign in to continue to the requested page."));
        assert!(!has("Create an account"));
        assert!(!has("/forgot-password"));
        assert!(!has("Sign in with directory"));
        assert!(!has("Acme AD"));
    }

    #[component]
    fn AnonymousLoginRoot() -> Element {
        let email = use_signal(String::new);
        let password = use_signal(String::new);
        let dir_username = use_signal(String::new);
        let dir_password = use_signal(String::new);
        rsx! {
            PortalLogin {
                context: login_context_sample(Some("/holdings/acme/customer-portal/acme")),
                signed_in: false,
                email,
                password,
                dir_username,
                dir_password,
                busy: false,
                failed: Some(PortalError::Invalid(
                    "Check your email, password or approved Directory sign-in.".to_owned(),
                )),
                on_sign_in: Callback::new(|_: ()| {}),
                on_directory: Callback::new(|_: ()| {}),
            }
        }
    }

    #[test]
    fn portal_login_anonymous_shows_expired_directory_and_account_links() {
        let mut dom = VirtualDom::new_with_props(AnonymousLoginRoot, ());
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
        assert!(has("Your session has expired. Sign in to continue to the requested page."));
        assert!(has("Work email"));
        assert!(has("Acme AD"));
        assert!(has("Directory username"));
        assert!(has("Sign in with directory"));
        assert!(has("/signup"));
        assert!(has("/forgot-password"));
        assert!(has("/verify-email"));
        assert!(has("Check your email, password or approved Directory sign-in."));
        assert!(!has("You are signed in."));
    }

    #[test]
    fn cancellable_only_for_confirmed_records_without_a_cancellation_request() {
        let record = sample_record();
        assert!(cancellable(&record));
        let mut recorded = sample_record();
        recorded.actions.push(RecordAction {
            action: "request_cancellation".to_owned(),
            created_at: 8,
        });
        assert!(!cancellable(&recorded));
        let mut fulfilled = sample_record();
        fulfilled.state = "fulfilled".to_owned();
        assert!(!cancellable(&fulfilled));
        let mut unversioned = sample_record();
        unversioned.binding_version = 0;
        assert!(!cancellable(&unversioned));
    }

    #[test]
    fn cancel_reason_requires_a_bounded_reason() {
        assert!(!cancel_reason_ok(""));
        assert!(!cancel_reason_ok("   "));
        assert!(!cancel_reason_ok(&"x".repeat(501)));
        assert!(cancel_reason_ok("Changed plans"));
        assert!(cancel_reason_ok(&"x".repeat(500)));
    }

    #[test]
    fn refund_line_names_outstanding_amount_status_and_day() {
        let refund = PendingRefund {
            number: "RET-1".to_owned(),
            amount_minor: 10000,
            outstanding_minor: 4000,
            currency: "THB".to_owned(),
            status: "pending".to_owned(),
            created_at: 1709251200000,
        };
        assert_eq!(
            refund_line(&refund),
            "THB 40.00 outstanding of THB 100.00 \u{00b7} pending \u{00b7} 2024-03-01"
        );
    }

    #[test]
    fn receipt_text_names_cancellation_requests() {
        let receipt = RecordReceipt {
            id: "a1".to_owned(),
            binding_id: "binding-1".to_owned(),
            order_id: "order-1".to_owned(),
            action: "request_cancellation".to_owned(),
            status: "recorded".to_owned(),
            created_at: 1,
        };
        assert_eq!(
            receipt_text(&receipt),
            "Cancellation request recorded. The company will review your request."
        );
    }
}
