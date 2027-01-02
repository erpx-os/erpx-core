use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    BindEvidence, ContactNote, CreateDeskRequest, CreateIncident, CreatePortalBinding,
    CreateSession, CreateSlaPolicy, CreateTicket, DeskRequestDetail, DeskRequestItem,
    DeskRequestParent,
    EVIDENCE_MAX_BYTES, EvidenceItem, EvidencePurpose,
    EvidenceUploadFile,
    FieldSupportRead,
    EvidenceWorkspace, Incident, IncidentChangeInput, evidence_media_ok,
    IncidentDetail, IncidentEvent, IncidentPage, IncidentTicketSource, IncidentWorkspace,
    OrderSource,
    CustomerPortalItem, CustomerPortalWorkspace, PortalAcknowledge,
    PortalBinding, PortalDecisionInput, PortalRespond, PortalTicket, PortalWorkspace,
    RevokeEvidence,
    ServiceTeam, ServiceTeamInput, ServiceTeamOptions, ServiceTeamRevision, SessionChangeInput,
    SessionDetail,
    SessionCapability, SessionCapabilityEvent, SessionContext, SessionContextEvidence,
    SessionHistoryEvent, SessionReview, SessionReviewEvent, SessionTicketSource,
    SessionWorkspace, SlaAcknowledge, SlaAlert,
    SlaAttach, SlaCalendar,
    SlaClockItem, SlaPolicyChangeInput, SlaPolicyDetail, SlaPolicyRecord, SlaPolicySpec,
    SlaPolicyWorkItem, SlaWorkspace, SourceLink,
    SupportError, SupportPort, SupportSession, TeamCoverageRow, TeamHandler, Ticket,
    TicketChangeInput, TicketClock, TicketContext, TicketDetail, TicketEvent,
    TicketIncidentLink, TicketPage, TicketResult, TicketWorkspace,
};

const CSS: &str = include_str!("support.css");
const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub sub: String,
    pub tag: String,
}

pub enum View<'a, T> {
    Wait,
    Fail(&'a SupportError),
    Ready(&'a T),
}

pub fn view<'a, T>(value: Option<&'a Result<T, SupportError>>) -> View<'a, T> {
    match value {
        None => View::Wait,
        Some(Ok(page)) => View::Ready(page),
        Some(Err(error)) => View::Fail(error),
    }
}

pub fn route_matches(route: &(String, String), slug: &str, id: &str) -> bool {
    route.0 == slug && route.1 == id
}

pub fn record_section_ok(section: &str) -> bool {
    section == "overview"
}

pub fn portal_binding_id_ok(id: &str) -> bool {
    let id = id.trim();
    !id.is_empty() && id.chars().count() <= 200
}

pub fn error_line(error: &SupportError) -> String {
    match error {
        SupportError::Unauthorized => SIGN_IN_TEXT.to_owned(),
        SupportError::NotFound => "That record was not found.".to_owned(),
        SupportError::Unavailable(message) => message.clone(),
        SupportError::Invalid(message) => message.clone(),
        SupportError::Denied(message) if !message.trim().is_empty() => message.clone(),
        SupportError::Denied(_) => "Permission denied.".to_owned(),
        SupportError::Conflict(message) => message.clone(),
    }
}

pub fn retryable(error: &SupportError) -> bool {
    matches!(
        error,
        SupportError::Unauthorized | SupportError::Unavailable(_)
    )
}

pub fn accept(port_same: bool, scope_same: bool) -> bool {
    port_same && scope_same
}

const STALE: &str = "This request finished outside the current session or company, so its outcome is unknown. Reload the record, then try again.";

pub fn fresh_result<T>(live: bool, done: Result<T, SupportError>) -> Result<T, SupportError> {
    if live {
        done
    } else {
        Err(SupportError::Unavailable(STALE.to_owned()))
    }
}

async fn fresh<T>(live: bool, done: Result<T, SupportError>) -> Result<T, SupportError> {
    fresh_result(live, done)
}

const ENTROPY_ERROR: &str =
    "Secure request key is unavailable. Reload the page, then try again.";
const EDIT_AFTER_UNCERTAIN: &str = "The previous attempt may have reached the server. Use Try again to resend it exactly as first sent, or reload the record before making a different change.";

fn mint(tag: &str, seq: u64) -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("support-{tag}-{nonce}-{seq}"))
}

pub fn same_order_ticket(a: &CreateTicket, b: &CreateTicket) -> bool {
    match (a, b) {
        (
            CreateTicket::Order {
                order_id: left_id,
                source_version: left_source_version,
                title: left_title,
                issue: left_issue,
                owner_id: left_owner,
                due_date: left_due,
            },
            CreateTicket::Order {
                order_id: right_id,
                source_version: right_source_version,
                title: right_title,
                issue: right_issue,
                owner_id: right_owner,
                due_date: right_due,
            },
        ) => {
            left_id == right_id
                && left_source_version == right_source_version
                && left_title == right_title
                && left_issue == right_issue
                && left_owner == right_owner
                && left_due == right_due
        }
        _ => false,
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeyPlan {
    BlockEdit,
    ReuseLive,
    ReuseKept,
    Mint,
}

pub type TicketKeyPlan = KeyPlan;

pub fn key_plan<T, F: Fn(&T, &T) -> bool>(
    held_uncertain: bool,
    live_key: &str,
    live_intent: Option<&T>,
    kept_key: &str,
    kept_intent: Option<&T>,
    input: &T,
    same: F,
    reuse_live: bool,
) -> KeyPlan {
    if held_uncertain
        && !live_key.is_empty()
        && live_intent.is_some_and(|prev| !same(prev, input))
    {
        return KeyPlan::BlockEdit;
    }
    if reuse_live
        && !live_key.is_empty()
        && live_intent.is_some_and(|prev| same(prev, input))
    {
        return KeyPlan::ReuseLive;
    }
    if !kept_key.is_empty()
        && kept_intent.is_some_and(|prev| same(prev, input))
        && (live_intent.is_none()
            || (held_uncertain && live_intent.is_some_and(|prev| same(prev, input))))
    {
        return KeyPlan::ReuseKept;
    }
    KeyPlan::Mint
}

pub fn ticket_key_plan(
    held_uncertain: bool,
    live_key: &str,
    live_intent: Option<&CreateTicket>,
    kept_key: &str,
    kept_intent: Option<&CreateTicket>,
    input: &CreateTicket,
) -> TicketKeyPlan {
    key_plan(
        held_uncertain,
        live_key,
        live_intent,
        kept_key,
        kept_intent,
        input,
        |left, right| left == right,
        true,
    )
}

pub fn same_incident_create(a: &CreateIncident, b: &CreateIncident) -> bool {
    a.ticket_id == b.ticket_id
        && a.ticket_version == b.ticket_version
        && a.title == b.title
        && a.impact == b.impact
        && a.severity == b.severity
        && a.owner_id == b.owner_id
        && a.due_date == b.due_date
}

pub fn same_ticket_change(a: &TicketChangeInput, b: &TicketChangeInput) -> bool {
    match (a, b) {
        (
            TicketChangeInput::Start { reason: x, .. },
            TicketChangeInput::Start { reason: y, .. },
        )
        | (
            TicketChangeInput::WaitCustomer { reason: x, .. },
            TicketChangeInput::WaitCustomer { reason: y, .. },
        )
        | (
            TicketChangeInput::Resume { reason: x, .. },
            TicketChangeInput::Resume { reason: y, .. },
        )
        | (
            TicketChangeInput::Resolve { reason: x, .. },
            TicketChangeInput::Resolve { reason: y, .. },
        )
        | (
            TicketChangeInput::RejectResolution { reason: x, .. },
            TicketChangeInput::RejectResolution { reason: y, .. },
        )
        | (
            TicketChangeInput::Reopen { reason: x, .. },
            TicketChangeInput::Reopen { reason: y, .. },
        )
        | (
            TicketChangeInput::Cancel { reason: x, .. },
            TicketChangeInput::Cancel { reason: y, .. },
        )
        | (
            TicketChangeInput::ConfirmGeneral { reason: x, .. },
            TicketChangeInput::ConfirmGeneral { reason: y, .. },
        )
        | (
            TicketChangeInput::WithdrawReport { reason: x, .. },
            TicketChangeInput::WithdrawReport { reason: y, .. },
        )
        | (
            TicketChangeInput::AddInformation { reason: x, .. },
            TicketChangeInput::AddInformation { reason: y, .. },
        ) => x == y,
        (
            TicketChangeInput::Triage {
                reason: x,
                owner_id: x_owner,
                due_date: x_due,
                ..
            },
            TicketChangeInput::Triage {
                reason: y,
                owner_id: y_owner,
                due_date: y_due,
                ..
            },
        )
        | (
            TicketChangeInput::Reassign {
                reason: x,
                owner_id: x_owner,
                due_date: x_due,
                ..
            },
            TicketChangeInput::Reassign {
                reason: y,
                owner_id: y_owner,
                due_date: y_due,
                ..
            },
        ) => x == y && x_owner == y_owner && x_due == y_due,
        (
            TicketChangeInput::Confirm {
                reason: x,
                note_id: x_note,
                ..
            },
            TicketChangeInput::Confirm {
                reason: y,
                note_id: y_note,
                ..
            },
        ) => x == y && x_note == y_note,
        (
            TicketChangeInput::EditReport {
                title: x_title,
                issue: x_issue,
                reason: x,
                ..
            },
            TicketChangeInput::EditReport {
                title: y_title,
                issue: y_issue,
                reason: y,
                ..
            },
        ) => x == y && x_title == y_title && x_issue == y_issue,
        _ => false,
    }
}

pub fn same_incident_change(a: &IncidentChangeInput, b: &IncidentChangeInput) -> bool {
    match (a, b) {
        (
            IncidentChangeInput::Start { reason: x, .. },
            IncidentChangeInput::Start { reason: y, .. },
        )
        | (
            IncidentChangeInput::Update { reason: x, .. },
            IncidentChangeInput::Update { reason: y, .. },
        )
        | (
            IncidentChangeInput::Reject { reason: x, .. },
            IncidentChangeInput::Reject { reason: y, .. },
        )
        | (
            IncidentChangeInput::Close { reason: x, .. },
            IncidentChangeInput::Close { reason: y, .. },
        )
        | (
            IncidentChangeInput::Reopen { reason: x, .. },
            IncidentChangeInput::Reopen { reason: y, .. },
        )
        | (
            IncidentChangeInput::Cancel { reason: x, .. },
            IncidentChangeInput::Cancel { reason: y, .. },
        ) => x == y,
        (
            IncidentChangeInput::Mitigate {
                reason: x,
                root_cause: x_root,
                mitigation: x_mit,
                ..
            },
            IncidentChangeInput::Mitigate {
                reason: y,
                root_cause: y_root,
                mitigation: y_mit,
                ..
            },
        ) => x == y && x_root == y_root && x_mit == y_mit,
        (
            IncidentChangeInput::Reassign {
                reason: x,
                owner_id: x_owner,
                due_date: x_due,
                ..
            },
            IncidentChangeInput::Reassign {
                reason: y,
                owner_id: y_owner,
                due_date: y_due,
                ..
            },
        ) => x == y && x_owner == y_owner && x_due == y_due,
        (
            IncidentChangeInput::Link {
                reason: x,
                ticket_id: x_ticket,
                ..
            },
            IncidentChangeInput::Link {
                reason: y,
                ticket_id: y_ticket,
                ..
            },
        ) => x == y && x_ticket == y_ticket,
        (
            IncidentChangeInput::Unlink {
                reason: x,
                ticket_id: x_ticket,
                ..
            },
            IncidentChangeInput::Unlink {
                reason: y,
                ticket_id: y_ticket,
                ..
            },
        ) => x == y && x_ticket == y_ticket,
        _ => false,
    }
}

pub fn same_session_create(a: &CreateSession, b: &CreateSession) -> bool {
    a.ticket_id == b.ticket_id
        && a.ticket_version == b.ticket_version
        && a.requested_for == b.requested_for
        && a.expires_at == b.expires_at
        && a.reason == b.reason
}

pub fn same_session_change(a: &SessionChangeInput, b: &SessionChangeInput) -> bool {
    match (a, b) {
        (
            SessionChangeInput::Approve { reason: x, .. },
            SessionChangeInput::Approve { reason: y, .. },
        )
        | (
            SessionChangeInput::Reject { reason: x, .. },
            SessionChangeInput::Reject { reason: y, .. },
        )
        | (
            SessionChangeInput::Revoke { reason: x, .. },
            SessionChangeInput::Revoke { reason: y, .. },
        ) => x == y,
        (
            SessionChangeInput::IssueCapability {
                reason: x,
                code: x_code,
                ..
            },
            SessionChangeInput::IssueCapability {
                reason: y,
                code: y_code,
                ..
            },
        ) => x == y && x_code == y_code,
        (
            SessionChangeInput::RevokeCapability {
                reason: x,
                capability_id: x_cap,
                ..
            },
            SessionChangeInput::RevokeCapability {
                reason: y,
                capability_id: y_cap,
                ..
            },
        ) => x == y && x_cap == y_cap,
        _ => false,
    }
}

pub fn same_sla_attach(a: &SlaAttach, b: &SlaAttach) -> bool {
    a.expected_version == b.expected_version
        && a.policy_id == b.policy_id
        && a.policy_version == b.policy_version
        && a.reason == b.reason
}

pub fn same_create_sla_policy(a: &CreateSlaPolicy, b: &CreateSlaPolicy) -> bool {
    a == b
}

pub fn same_sla_policy_change(a: &SlaPolicyChangeInput, b: &SlaPolicyChangeInput) -> bool {
    match (a, b) {
        (
            SlaPolicyChangeInput::Approve { reason: x, .. },
            SlaPolicyChangeInput::Approve { reason: y, .. },
        )
        | (
            SlaPolicyChangeInput::Retire { reason: x, .. },
            SlaPolicyChangeInput::Retire { reason: y, .. },
        ) => x == y,
        _ => false,
    }
}

pub fn same_sla_acknowledge(a: &SlaAcknowledge, b: &SlaAcknowledge) -> bool {
    a.reason == b.reason
}

pub fn time_minutes(value: &str) -> Option<i64> {
    let bytes = value.trim().as_bytes();
    if bytes.len() != 5 || bytes[2] != b':' {
        return None;
    }
    let pair = |start: usize| -> Option<i64> {
        let hi = *bytes.get(start)?;
        let lo = *bytes.get(start + 1)?;
        if !hi.is_ascii_digit() || !lo.is_ascii_digit() {
            return None;
        }
        Some(i64::from(hi - b'0') * 10 + i64::from(lo - b'0'))
    };
    match (pair(0), pair(3)) {
        (Some(hour), Some(minute)) if hour <= 23 && minute <= 59 => Some(hour * 60 + minute),
        (Some(24), Some(0)) => Some(1_440),
        _ => None,
    }
}

pub fn clock_label(minute: i64) -> String {
    format!("{:02}:{:02}", minute.div_euclid(60), minute.rem_euclid(60))
}

fn weekday_name(day: i64) -> String {
    match day {
        0 => "Sunday",
        1 => "Monday",
        2 => "Tuesday",
        3 => "Wednesday",
        4 => "Thursday",
        5 => "Friday",
        6 => "Saturday",
        _ => "Unknown day",
    }
    .to_owned()
}

fn clock_item_line(item: &SlaClockItem, now: i64) -> String {
    let breached = item.breached_at.is_some()
        || (item.clock_state == "running" && item.due_at.is_some_and(|due| due < now));
    if breached {
        return "Target breached".to_owned();
    }
    match item.due_at {
        Some(due) => format!("Target {}", expiry_label(due)),
        None if item.clock_state == "paused" => "Clock paused".to_owned(),
        _ => "Clock stopped".to_owned(),
    }
}

pub fn sla_clock_row(item: &SlaClockItem, now: i64) -> Row {
    let title = if item.title.trim().is_empty() {
        item.id.clone()
    } else {
        item.title.clone()
    };
    Row {
        id: item.id.clone(),
        title,
        sub: clock_item_line(item, now),
        tag: item.status.clone(),
    }
}

pub fn owner_label(name: &str, id: &str) -> String {
    if name.trim().is_empty() {
        id.to_owned()
    } else {
        name.to_owned()
    }
}

pub fn ticket_row(ticket: &Ticket) -> Row {
    let owner = owner_label(&ticket.owner_name, &ticket.owner_id);
    Row {
        id: ticket.id.clone(),
        title: ticket.title.clone(),
        sub: join_bits(&[&ticket.status, &owner]),
        tag: ticket.source_kind.clone(),
    }
}

pub fn incident_row(incident: &Incident) -> Row {
    Row {
        id: incident.id.clone(),
        title: incident.title.clone(),
        sub: join_bits(&[&incident.severity, &incident.status]),
        tag: incident.due_date.clone(),
    }
}

pub fn ticket_event_row(event: &TicketEvent) -> Row {
    let created = expiry_label(event.created_at);
    let evidence = if event.has_evidence {
        "Evidence recorded"
    } else {
        ""
    };
    Row {
        id: event.id.clone(),
        title: join_bits(&[&event.action, &event.status]),
        sub: join_bits(&[&event.reason, &event.actor_id, &created, evidence]),
        tag: format!("v{}", event.version),
    }
}

pub fn field_support_message(read: &FieldSupportRead) -> &'static str {
    if read.managed {
        "This case is managed in Field Service. Continue its service order to change its state."
    } else {
        "Support case readback. Continue in the Support workspace to manage this case."
    }
}

pub fn field_support_history_rows(read: &FieldSupportRead) -> Vec<Row> {
    read.history.iter().map(ticket_event_row).collect()
}

fn field_support_block(read: &FieldSupportRead) -> Element {
    let rows = field_support_history_rows(read);
    rsx! {
        h2 { class: "sup-h2", "{read.title}" }
        p { class: "sup-muted", "Support case · {read.status} · Version {read.version}" }
        p { class: "sup-muted", "{read.issue}" }
        p { role: "status", "{field_support_message(read)}" }
        p { class: "sup-empty-title", "History" }
        if rows.is_empty() {
            p { class: "sup-muted", "No recorded events yet." }
        } else {
            div { class: "sup-rows",
                for row in rows {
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

pub fn incident_event_row(event: &IncidentEvent) -> Row {
    let created = expiry_label(event.created_at);
    let evidence = if event.has_evidence {
        "Evidence recorded"
    } else {
        ""
    };
    Row {
        id: event.id.clone(),
        title: event.action.clone(),
        sub: join_bits(&[&event.reason, &event.actor_id, &created, evidence]),
        tag: format!("v{}", event.version),
    }
}

pub fn session_row(session: &SupportSession) -> Row {
    let title = if session.title.trim().is_empty() {
        session.ticket_id.clone()
    } else {
        session.title.clone()
    };
    let who = if session.requested_for_name.trim().is_empty() {
        session.requested_for.clone()
    } else {
        session.requested_for_name.clone()
    };
    Row {
        id: session.id.clone(),
        title,
        sub: join_bits(&[&session.effective_status, &who]),
        tag: session.order_number.clone(),
    }
}

pub fn session_capability_row(capability: &SessionCapability) -> Row {
    let issued_by = capability.issued_by.trim();
    let issuer = if issued_by.is_empty() {
        String::new()
    } else {
        format!("Issued by {issued_by}")
    };
    Row {
        id: capability.id.clone(),
        title: capability.code.clone(),
        sub: join_bits(&[&capability.status, &capability.reason, &issuer]),
        tag: format!("v{}", capability.version),
    }
}

pub fn session_history_row(event: &SessionHistoryEvent) -> Row {
    Row {
        id: event.id.clone(),
        title: join_bits(&[&event.action, &event.status]),
        sub: event.reason.clone(),
        tag: format!("v{}", event.version),
    }
}

pub fn session_review_event_row(event: &SessionReviewEvent) -> Row {
    let created = expiry_label(event.created_at);
    Row {
        id: event.id.clone(),
        title: join_bits(&[&event.action, &event.status]),
        sub: join_bits(&[&event.reason, &event.actor_id, &created]),
        tag: format!("v{}", event.version),
    }
}

pub fn session_context_evidence_row(item: &SessionContextEvidence) -> Row {
    let created = expiry_label(item.created_at);
    let size = format!("{} bytes", item.bytes);
    Row {
        id: item.id.clone(),
        title: item.original_name.clone(),
        sub: join_bits(&[&item.media_type, &size, &item.checksum_sha256, &created]),
        tag: item.media_type.clone(),
    }
}

pub fn session_context_rows(context: &SessionContext) -> (Vec<Row>, Vec<Row>) {
    let case_title = if context.title.trim().is_empty() {
        context.ticket_id.clone()
    } else {
        context.title.clone()
    };
    let order = join_bits(&[&context.order_number, &context.order_kind, &context.order_state]);
    let fields = vec![
        Row {
            id: "case".to_owned(),
            title: "Case".to_owned(),
            sub: case_title,
            tag: context.ticket_status.clone(),
        },
        Row {
            id: "order".to_owned(),
            title: "Order".to_owned(),
            sub: order,
            tag: context.currency_code.clone(),
        },
        Row {
            id: "due".to_owned(),
            title: "Due".to_owned(),
            sub: context.due_date.clone(),
            tag: expiry_label(context.expires_at),
        },
    ];
    let evidence = context
        .evidence
        .iter()
        .map(session_context_evidence_row)
        .collect();
    (fields, evidence)
}

pub fn session_capability_event_row(
    event: &SessionCapabilityEvent,
    capabilities: &[SessionCapability],
) -> Row {
    let code = capabilities
        .iter()
        .find(|item| item.id == event.capability_id)
        .map(|item| item.code.clone())
        .unwrap_or_else(|| event.capability_id.clone());
    let created = expiry_label(event.created_at);
    Row {
        id: event.id.clone(),
        title: join_bits(&[&code, &event.action]),
        sub: join_bits(&[&event.reason, &event.actor_id, &created]),
        tag: format!("v{}", event.version),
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

pub fn ticket_rows(page: &TicketPage) -> Vec<Row> {
    page.items.iter().map(ticket_row).collect()
}

pub fn incident_rows(page: &IncidentPage) -> Vec<Row> {
    page.items.iter().map(incident_row).collect()
}

pub fn ticket_incident_row(link: &TicketIncidentLink) -> Row {
    Row {
        id: link.id.clone(),
        title: link.title.clone(),
        sub: link.status.clone(),
        tag: String::new(),
    }
}

pub fn ticket_clock_breached(clock: &TicketClock, now: i64) -> bool {
    clock.breached_at.is_some()
        || (clock.state == "running" && clock.due_at.is_some_and(|due| due < now))
}

pub fn ticket_clock_line(clock: &TicketClock, now: i64) -> String {
    let due_line = match clock.due_at {
        Some(due) => expiry_label(due),
        None if clock.state == "paused" => "Paused while waiting for customer".to_owned(),
        None => "Clock stopped".to_owned(),
    };
    let breached = if ticket_clock_breached(clock, now) {
        " · Target breached"
    } else {
        ""
    };
    format!("{} · {} · {due_line}{breached}", clock.state, clock.timezone)
}

pub fn ticket_context_rows(context: &TicketContext) -> (Vec<Row>, Option<String>) {
    let rows = context.incidents.iter().map(ticket_incident_row).collect();
    let clock = context
        .clock
        .as_ref()
        .map(|item| ticket_clock_line(item, context.now));
    (rows, clock)
}

pub fn contact_note_row(note: &ContactNote) -> Row {
    let title = if note.channel.trim().is_empty() {
        "Customer contact".to_owned()
    } else {
        note.channel.clone()
    };
    Row {
        id: note.id.clone(),
        title,
        sub: join_bits(&[&note.body, &expiry_label(note.occurred_at)]),
        tag: format!("v{}", note.version),
    }
}

pub fn ticket_contact_rows(detail: &TicketDetail) -> Vec<Row> {
    detail.notes.iter().map(contact_note_row).collect()
}

pub const QUEUE_PAGE_SIZE: usize = 30;

pub const QUEUE_LIMIT: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueueSlice {
    pub items: Vec<Ticket>,
    pub page: usize,
    pub pages: usize,
    pub total: usize,
}

pub fn ticket_statuses(items: &[Ticket]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in items {
        if !item.status.is_empty() && !out.contains(&item.status) {
            out.push(item.status.clone());
        }
    }
    out
}

pub fn filter_tickets(items: &[Ticket], status: &str, query: &str) -> Vec<Ticket> {
    let want = query.trim().to_lowercase();
    items
        .iter()
        .filter(|ticket| {
            if !status.is_empty() && ticket.status != status {
                return false;
            }
            if want.is_empty() {
                return true;
            }
            [
                ticket.id.as_str(),
                ticket.title.as_str(),
                ticket.status.as_str(),
                ticket.owner_name.as_str(),
                ticket.owner_id.as_str(),
                ticket.customer_name.as_str(),
                ticket.order_number.as_str(),
                ticket.source_kind.as_str(),
                ticket.due_date.as_str(),
            ]
            .iter()
            .any(|value| value.to_lowercase().contains(&want))
        })
        .cloned()
        .collect()
}

pub fn is_desk_ticket(ticket: &Ticket) -> bool {
    ticket.source_kind == "general"
}

pub fn is_case_ticket(ticket: &Ticket) -> bool {
    !is_desk_ticket(ticket)
}

pub fn desk_tickets(items: &[Ticket]) -> Vec<Ticket> {
    items.iter().filter(|ticket| is_desk_ticket(ticket)).cloned().collect()
}

pub fn case_tickets(items: &[Ticket]) -> Vec<Ticket> {
    items.iter().filter(|ticket| is_case_ticket(ticket)).cloned().collect()
}

pub fn case_record_denied(error: &SupportError) -> bool {
    matches!(error, SupportError::Denied(_) | SupportError::NotFound)
}

pub const CASE_DENIED_TEXT: &str = "This record is unavailable in your current work scope.";

pub fn case_denied_text(error: &SupportError) -> Option<&'static str> {
    case_record_denied(error).then_some(CASE_DENIED_TEXT)
}

pub fn incident_record_denied(error: &SupportError) -> bool {
    case_record_denied(error)
}

pub fn incident_denied_text(error: &SupportError) -> Option<&'static str> {
    incident_record_denied(error).then_some(CASE_DENIED_TEXT)
}

pub fn session_record_denied(error: &SupportError) -> bool {
    case_record_denied(error)
}

pub fn session_denied_text(error: &SupportError) -> Option<&'static str> {
    session_record_denied(error).then_some(CASE_DENIED_TEXT)
}

pub fn desk_record_denied(error: &SupportError) -> bool {
    case_record_denied(error)
}

pub fn desk_denied_text(error: &SupportError) -> Option<&'static str> {
    desk_record_denied(error).then_some(CASE_DENIED_TEXT)
}

pub fn portal_record_denied(error: &SupportError) -> bool {
    case_record_denied(error)
}

pub fn portal_denied_text(error: &SupportError) -> Option<&'static str> {
    portal_record_denied(error).then_some(CASE_DENIED_TEXT)
}

pub fn case_pick_after_detail(
    picked: &Option<String>,
    detail: Option<&Result<Option<TicketDetail>, SupportError>>,
) -> Option<String> {
    match detail {
        Some(Err(error)) if case_record_denied(error) => None,
        Some(Ok(None)) => None,
        _ => picked.clone(),
    }
}

pub fn selected_case_detail<'a>(
    picked: &Option<String>,
    detail: Option<&'a Result<Option<TicketDetail>, SupportError>>,
) -> Option<&'a TicketDetail> {
    let want = case_pick_after_detail(picked, detail)?;
    match detail {
        Some(Ok(Some(view))) if view.ticket.id == want && is_case_ticket(&view.ticket) => {
            Some(view)
        }
        _ => None,
    }
}

pub fn queue_page(items: &[Ticket], page: usize, size: usize) -> QueueSlice {
    let size = if size == 0 { QUEUE_PAGE_SIZE } else { size };
    let total = items.len();
    let pages = total.div_ceil(size);
    let page = if pages == 0 { 0 } else { page.min(pages - 1) };
    let start = page * size;
    let end = (start + size).min(total);
    QueueSlice {
        items: items[start..end].to_vec(),
        page,
        pages,
        total,
    }
}

pub fn queue_window<T: Clone>(items: &[T], page: usize, size: usize) -> (Vec<T>, usize, usize) {
    let size = if size == 0 { QUEUE_PAGE_SIZE } else { size };
    let total = items.len();
    let pages = total.div_ceil(size);
    let page = if pages == 0 { 0 } else { page.min(pages - 1) };
    let start = page * size;
    let end = (start + size).min(total);
    (items[start..end].to_vec(), page, pages)
}

pub fn incident_statuses(items: &[Incident]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in items {
        if !item.status.is_empty() && !out.contains(&item.status) {
            out.push(item.status.clone());
        }
    }
    out
}

pub fn filter_incidents(items: &[Incident], status: &str, query: &str) -> Vec<Incident> {
    let want = query.trim().to_lowercase();
    items
        .iter()
        .filter(|incident| {
            if !status.is_empty() && incident.status != status {
                return false;
            }
            if want.is_empty() {
                return true;
            }
            [
                incident.id.as_str(),
                incident.title.as_str(),
                incident.severity.as_str(),
                incident.status.as_str(),
                incident.owner_id.as_str(),
                incident.due_date.as_str(),
                incident.impact.as_str(),
            ]
            .iter()
            .any(|value| value.to_lowercase().contains(&want))
        })
        .cloned()
        .collect()
}

pub fn session_statuses(items: &[SupportSession]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in items {
        if !item.effective_status.is_empty() && !out.contains(&item.effective_status) {
            out.push(item.effective_status.clone());
        }
    }
    out
}

pub fn filter_sessions(items: &[SupportSession], status: &str, query: &str) -> Vec<SupportSession> {
    let want = query.trim().to_lowercase();
    items
        .iter()
        .filter(|session| {
            if !status.is_empty() && session.effective_status != status {
                return false;
            }
            if want.is_empty() {
                return true;
            }
            [
                session.id.as_str(),
                session.ticket_id.as_str(),
                session.title.as_str(),
                session.effective_status.as_str(),
                session.status.as_str(),
                session.requested_for.as_str(),
                session.requested_for_name.as_str(),
                session.customer_name.as_str(),
                session.order_number.as_str(),
                session.reason.as_str(),
                session.created_by.as_str(),
                session.reviewed_by.as_str(),
            ]
            .iter()
            .any(|value| value.to_lowercase().contains(&want))
        })
        .cloned()
        .collect()
}

pub fn portal_statuses(items: &[PortalBinding]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in items {
        if !item.status.is_empty() && !out.contains(&item.status) {
            out.push(item.status.clone());
        }
    }
    out
}

pub fn portal_count(workspace: &PortalWorkspace) -> usize {
    if workspace.available {
        workspace.bindings.len()
    } else {
        0
    }
}

pub fn filter_portals(
    items: &[PortalBinding],
    status: &str,
    query: &str,
) -> Vec<PortalBinding> {
    let want = query.trim().to_lowercase();
    items
        .iter()
        .filter(|binding| {
            if !status.is_empty() && binding.status != status {
                return false;
            }
            if want.is_empty() {
                return true;
            }
            [
                binding.id.as_str(),
                binding.ticket_id.as_str(),
                binding.status.as_str(),
                binding.customer_name.as_str(),
                binding.email.as_str(),
                binding.subject.as_str(),
                binding.summary.as_str(),
            ]
            .iter()
            .any(|value| value.to_lowercase().contains(&want))
        })
        .cloned()
        .collect()
}

pub fn filter_service_teams(
    items: &[ServiceTeam],
    active: &str,
    query: &str,
) -> Vec<ServiceTeam> {
    let want = query.trim().to_lowercase();
    items
        .iter()
        .filter(|team| {
            if active == "active" && !team.active {
                return false;
            }
            if active == "inactive" && team.active {
                return false;
            }
            if want.is_empty() {
                return true;
            }
            let fields = vec![team.id.as_str(), team.name.as_str()];
            if team
                .members
                .iter()
                .any(|member| member.user_id.to_lowercase().contains(&want))
            {
                return true;
            }
            if team.coverage.iter().any(|row| {
                row.category.to_lowercase().contains(&want)
                    || row.scope_kind.to_lowercase().contains(&want)
                    || row.scope_node_id.to_lowercase().contains(&want)
            }) {
                return true;
            }
            fields
                .iter()
                .any(|value| value.to_lowercase().contains(&want))
        })
        .cloned()
        .collect()
}

pub fn sla_clock_statuses(items: &[SlaClockItem]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in items {
        if !item.status.is_empty() && !out.contains(&item.status) {
            out.push(item.status.clone());
        }
    }
    out
}

pub fn filter_sla_clocks(
    items: &[SlaClockItem],
    status: &str,
    query: &str,
) -> Vec<SlaClockItem> {
    let want = query.trim().to_lowercase();
    items
        .iter()
        .filter(|item| {
            if !status.is_empty() && item.status != status {
                return false;
            }
            if want.is_empty() {
                return true;
            }
            [
                item.id.as_str(),
                item.title.as_str(),
                item.status.as_str(),
                item.owner_id.as_str(),
                item.policy_id.as_str(),
                item.clock_state.as_str(),
            ]
            .iter()
            .any(|value| value.to_lowercase().contains(&want))
        })
        .cloned()
        .collect()
}

pub fn sla_policy_work_row(item: &SlaPolicyWorkItem) -> Row {
    let title = if item.title.trim().is_empty() {
        item.id.clone()
    } else {
        item.title.clone()
    };
    Row {
        id: item.id.clone(),
        title,
        sub: join_bits(&[&item.detail, &item.next_action, &item.blocker]),
        tag: if item.can_act {
            "Action needed".to_owned()
        } else {
            item.queue.clone()
        },
    }
}

pub fn sla_policy_work_queues(items: &[SlaPolicyWorkItem]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in items {
        if !item.queue.is_empty() && !out.contains(&item.queue) {
            out.push(item.queue.clone());
        }
    }
    out
}

pub fn filter_sla_policy_work(
    items: &[SlaPolicyWorkItem],
    queue: &str,
    query: &str,
) -> Vec<SlaPolicyWorkItem> {
    let want = query.trim().to_lowercase();
    items
        .iter()
        .filter(|item| {
            if !queue.is_empty() && item.queue != queue {
                return false;
            }
            if want.is_empty() {
                return true;
            }
            [
                item.id.as_str(),
                item.title.as_str(),
                item.detail.as_str(),
                item.status.as_str(),
                item.queue.as_str(),
                item.responsible_queue.as_str(),
                item.next_action.as_str(),
                item.blocker.as_str(),
            ]
            .iter()
            .any(|value| value.to_lowercase().contains(&want))
        })
        .cloned()
        .collect()
}

pub fn sla_policy_approved_line(detail: &SlaPolicyDetail) -> String {
    match (detail.approved_at, detail.approved_by.trim().is_empty()) {
        (Some(at), false) => format!("Approved by {} · {}", detail.approved_by, expiry_label(at)),
        (Some(at), true) => format!("Approved {}", expiry_label(at)),
        (None, false) => format!("Approved by {}", detail.approved_by),
        (None, true) => "Not approved yet".to_owned(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TicketAction {
    pub action: String,
    pub label: String,
    pub target: String,
    pub ready: bool,
    pub blocked: String,
}

pub fn ticket_actions(detail: &TicketDetail) -> Vec<TicketAction> {
    if detail.ticket.managed {
        return Vec::new();
    }
    let status = detail.ticket.status.as_str();
    let sales_order = detail.ticket.source_kind == "sales_order";
    let manage_note = "Choose a role that can manage Support tickets.";
    let work_note = "This action belongs to the assigned support colleague.";
    let confirm_note = "Another Support manager must review this resolution.";
    let no_owner_note = "No eligible support colleague is available.";
    let act = |action: &str, label: &str, target: &str, can: bool, blocked: &str| TicketAction {
        action: action.to_owned(),
        label: label.to_owned(),
        target: target.to_owned(),
        ready: can,
        blocked: if can {
            String::new()
        } else {
            blocked.to_owned()
        },
    };
    let mut out = Vec::new();
    match status {
        "triage" => {
            out.push(act(
                "triage",
                "Assign issue",
                "open",
                detail.can_manage && !detail.recipients.is_empty(),
                if detail.can_manage {
                    no_owner_note
                } else {
                    manage_note
                },
            ));
        }
        "open" => {
            out.push(act(
                "start",
                "Accept case",
                "in_progress",
                detail.can_work,
                work_note,
            ));
        }
        "in_progress" => {
            out.push(act(
                "wait-customer",
                if sales_order {
                    "Request customer information"
                } else {
                    "Request more information"
                },
                "waiting_customer",
                detail.can_work,
                work_note,
            ));
            out.push(act(
                "resolve",
                "Record proposed resolution",
                "resolved",
                detail.can_work,
                work_note,
            ));
        }
        "waiting_customer" => {
            out.push(act(
                "resume",
                if sales_order {
                    "Resume after customer reply"
                } else {
                    "Resume after new information"
                },
                "in_progress",
                detail.can_work,
                work_note,
            ));
        }
        "resolved" => {
            out.push(act(
                "reject-resolution",
                "Return for further work",
                "in_progress",
                detail.can_manage,
                manage_note,
            ));
            if sales_order {
                let can = detail.can_manage && detail.can_confirm && !detail.notes.is_empty();
                let blocked = if !detail.can_manage {
                    manage_note
                } else if !detail.can_confirm {
                    confirm_note
                } else {
                    "No recorded customer contact is available to confirm against."
                };
                out.push(act("confirm", "Record customer confirmation", "closed", can, blocked));
            } else {
                out.push(act(
                    "confirm-general",
                    "Confirm outcome and close",
                    "closed",
                    detail.can_manage && detail.can_confirm,
                    if detail.can_manage {
                        confirm_note
                    } else {
                        manage_note
                    },
                ));
            }
        }
        "closed" => {
            out.push(act(
                "reopen",
                if sales_order {
                    "Reopen customer dispute"
                } else {
                    "Reopen reported issue"
                },
                "in_progress",
                detail.can_reopen,
                manage_note,
            ));
        }
        _ => {}
    }
    if matches!(
        status,
        "open" | "in_progress" | "waiting_customer" | "resolved"
    ) {
        out.push(act(
            "reassign",
            "Change case responsibility",
            status,
            detail.can_manage && !detail.recipients.is_empty(),
            if detail.can_manage {
                no_owner_note
            } else {
                manage_note
            },
        ));
    }
    if matches!(status, "triage" | "open") {
        out.push(act(
            "cancel",
            "Cancel case with reason",
            "cancelled",
            detail.can_manage,
            manage_note,
        ));
    }
    if detail.can_report && !matches!(status, "closed" | "cancelled") {
        out.push(act(
            "edit-report",
            "Edit my report",
            status,
            status == "triage",
            "This report is no longer editable. Add current information or ask Support to reopen it.",
        ));
        out.push(act("add-information", "Add information", status, true, ""));
        out.push(act("withdraw-report", "Withdraw my report", "cancelled", true, ""));
    }
    out
}

fn bounded_text(value: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&value.trim().chars().count())
}

pub use erpx_client::now_ms;

fn valid_date(value: &str) -> bool {
    let bytes = value.trim().as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digit = |index: usize| -> Option<i64> {
        let byte = *bytes.get(index)?;
        byte.is_ascii_digit().then_some(i64::from(byte - b'0'))
    };
    let pair = |index: usize| -> Option<i64> { Some(digit(index)? * 10 + digit(index + 1)?) };
    let year = match (digit(0), digit(1), digit(2), digit(3)) {
        (Some(a), Some(b), Some(c), Some(d)) => a * 1000 + b * 100 + c * 10 + d,
        _ => return false,
    };
    let (Some(month), Some(day)) = (pair(5), pair(8)) else {
        return false;
    };
    (1..=12).contains(&month) && day >= 1 && day <= days_in_month(year, month)
}

pub fn build_ticket_change(
    detail: &TicketDetail,
    action: &str,
    reason: &str,
    owner_id: &str,
    due_date: &str,
    title: &str,
    issue: &str,
    note_id: &str,
) -> Result<TicketChangeInput, String> {
    let picked = ticket_actions(detail)
        .into_iter()
        .find(|item| item.action == action)
        .ok_or_else(|| "Choose an available ticket action.".to_owned())?;
    if !picked.ready {
        return Err(if picked.blocked.is_empty() {
            "This action is not available for the current ticket state.".to_owned()
        } else {
            picked.blocked.clone()
        });
    }
    let reason_trimmed = reason.trim();
    if !bounded_text(reason_trimmed, 3, 4_000) {
        return Err(
            "Add evidence or a reason of at least 3 characters before recording the change."
                .to_owned(),
        );
    }
    let expected_version = detail.ticket.version;
    let reason = reason_trimmed.to_owned();
    match action {
        "start" => Ok(TicketChangeInput::Start {
            expected_version,
            reason,
        }),
        "wait-customer" => Ok(TicketChangeInput::WaitCustomer {
            expected_version,
            reason,
        }),
        "resume" => Ok(TicketChangeInput::Resume {
            expected_version,
            reason,
        }),
        "resolve" => Ok(TicketChangeInput::Resolve {
            expected_version,
            reason,
        }),
        "reject-resolution" => Ok(TicketChangeInput::RejectResolution {
            expected_version,
            reason,
        }),
        "reopen" => Ok(TicketChangeInput::Reopen {
            expected_version,
            reason,
        }),
        "cancel" => Ok(TicketChangeInput::Cancel {
            expected_version,
            reason,
        }),
        "confirm-general" => Ok(TicketChangeInput::ConfirmGeneral {
            expected_version,
            reason,
        }),
        "triage" | "reassign" => {
            let owner = owner_id.trim();
            if !bounded_text(owner, 1, 200) {
                return Err("Choose an eligible support colleague.".to_owned());
            }
            let due = due_date.trim();
            if !valid_date(due) {
                return Err("Choose a follow-up due date.".to_owned());
            }
            if action == "triage" {
                Ok(TicketChangeInput::Triage {
                    expected_version,
                    reason,
                    owner_id: owner.to_owned(),
                    due_date: due.to_owned(),
                })
            } else {
                Ok(TicketChangeInput::Reassign {
                    expected_version,
                    reason,
                    owner_id: owner.to_owned(),
                    due_date: due.to_owned(),
                })
            }
        }
        "confirm" => {
            let note = detail
                .notes
                .iter()
                .find(|item| item.id == note_id.trim())
                .ok_or_else(|| "Choose the recorded customer contact evidence.".to_owned())?;
            Ok(TicketChangeInput::Confirm {
                expected_version,
                reason,
                note_id: note.id.clone(),
                note_version: note.version,
            })
        }
        "edit-report" => {
            if !bounded_text(title, 3, 160) {
                return Err("Use an issue title of at least 3 characters.".to_owned());
            }
            if !bounded_text(issue, 3, 4_000) {
                return Err("Describe the issue in at least 3 characters.".to_owned());
            }
            Ok(TicketChangeInput::EditReport {
                expected_version,
                title: title.trim().to_owned(),
                issue: issue.trim().to_owned(),
                reason,
            })
        }
        "withdraw-report" => Ok(TicketChangeInput::WithdrawReport {
            expected_version,
            reason,
        }),
        "add-information" => Ok(TicketChangeInput::AddInformation {
            expected_version,
            reason,
        }),
        _ => Err("Choose an available ticket action.".to_owned()),
    }
}

pub fn build_create_general(title: &str, issue: &str) -> Result<CreateTicket, String> {
    if !bounded_text(title, 3, 160) {
        return Err("Use an issue title of at least 3 characters.".to_owned());
    }
    if !bounded_text(issue, 3, 4_000) {
        return Err("Describe the issue in at least 3 characters.".to_owned());
    }
    Ok(CreateTicket::General {
        title: title.trim().to_owned(),
        issue: issue.trim().to_owned(),
    })
}

pub fn build_create_order(
    source: &OrderSource,
    title: &str,
    issue: &str,
    owner_id: &str,
    due_date: &str,
) -> Result<CreateTicket, String> {
    if !bounded_text(title, 3, 160) {
        return Err("Use an issue title of at least 3 characters.".to_owned());
    }
    if !bounded_text(issue, 3, 4_000) {
        return Err("Describe the issue in at least 3 characters.".to_owned());
    }
    if !bounded_text(owner_id, 1, 200) {
        return Err("Choose an eligible support colleague.".to_owned());
    }
    if !valid_date(due_date) {
        return Err("Choose a follow-up due date.".to_owned());
    }
    Ok(CreateTicket::Order {
        order_id: source.id.clone(),
        source_version: source.version,
        title: title.trim().to_owned(),
        issue: issue.trim().to_owned(),
        owner_id: owner_id.trim().to_owned(),
        due_date: due_date.trim().to_owned(),
    })
}

pub fn build_create_source(
    kind: &str,
    id: &str,
    version: &str,
    title: &str,
    issue: &str,
) -> Result<CreateTicket, String> {
    if !matches!(kind.trim(), "pos_sale" | "pms_record" | "asset") {
        return Err("Choose a supported source record.".to_owned());
    }
    if !bounded_text(id, 1, 200) {
        return Err("Choose a supported source record.".to_owned());
    }
    let parsed = version
        .trim()
        .parse::<i64>()
        .map_err(|_| "Choose the current record version.".to_owned())?;
    if !(1..=9_007_199_254_740_991).contains(&parsed) {
        return Err("Choose the current record version.".to_owned());
    }
    if !bounded_text(title, 3, 160) {
        return Err("Use an issue title of at least 3 characters.".to_owned());
    }
    if !bounded_text(issue, 3, 4_000) {
        return Err("Describe the issue in at least 3 characters.".to_owned());
    }
    Ok(CreateTicket::Source {
        kind: kind.trim().to_owned(),
        id: id.trim().to_owned(),
        version: parsed,
        title: title.trim().to_owned(),
        issue: issue.trim().to_owned(),
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceTicketLink {
    pub kind: String,
    pub id: String,
    pub version: i64,
}

pub fn build_source_ticket_link(
    kind: &str,
    id: &str,
    version: &str,
) -> Result<SourceTicketLink, String> {
    if !matches!(kind.trim(), "pos_sale" | "pms_record" | "asset") {
        return Err("Choose a supported source record.".to_owned());
    }
    if !bounded_text(id, 1, 200) {
        return Err("Choose a supported source record.".to_owned());
    }
    let parsed = version
        .trim()
        .parse::<i64>()
        .map_err(|_| "Choose the current record version.".to_owned())?;
    if !(1..=9_007_199_254_740_991).contains(&parsed) {
        return Err("Choose the current record version.".to_owned());
    }
    Ok(SourceTicketLink {
        kind: kind.trim().to_owned(),
        id: id.trim().to_owned(),
        version: parsed,
    })
}

pub fn source_kind_label(kind: &str) -> &'static str {
    match kind.trim() {
        "pos_sale" => "POS sale",
        "pms_record" => "Hotel record",
        "asset" => "Asset",
        _ => "Linked record",
    }
}

pub fn source_link_row(link: &SourceLink) -> Row {
    Row {
        id: link.id.clone(),
        title: source_kind_label(&link.kind).to_owned(),
        sub: link.id.clone(),
        tag: format!("v{}", link.version),
    }
}

pub fn build_create_from_source(
    link: &SourceTicketLink,
    title: &str,
    issue: &str,
) -> Result<CreateTicket, String> {
    build_create_source(
        &link.kind,
        &link.id,
        &link.version.to_string(),
        title,
        issue,
    )
}

pub const DESK_REQUEST_KINDS: [(&str, &str); 3] = [
    ("service", "Service request"),
    ("equipment", "Equipment request"),
    ("purchase", "Purchase request"),
];

pub const DESK_REQUEST_CATEGORIES: [(&str, &str); 10] = [
    ("it", "IT support"),
    ("engineering", "Engineering"),
    ("maintenance", "Maintenance"),
    ("facilities", "Facilities"),
    ("housekeeping", "Housekeeping"),
    ("people", "People & HR"),
    ("finance", "Accounts & Finance"),
    ("purchasing", "Purchasing"),
    ("operations", "Warehouse & Operations"),
    ("sales", "Sales & Customer Support"),
];

pub const DESK_REQUEST_IMPACTS: [(&str, &str); 3] = [
    ("normal", "Normal"),
    ("urgent", "Urgent"),
    ("critical", "Critical"),
];

pub fn desk_request_kind(value: &str) -> Option<&'static str> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Some("purchase");
    }
    DESK_REQUEST_KINDS
        .iter()
        .find(|(id, _)| *id == trimmed)
        .map(|(id, _)| *id)
}

pub fn desk_request_kind_label(kind: &str) -> &'static str {
    DESK_REQUEST_KINDS
        .iter()
        .find(|(id, _)| *id == kind.trim())
        .map(|(_, label)| *label)
        .unwrap_or("Request")
}

pub fn desk_request_category(kind: &str, category: &str) -> String {
    match kind.trim() {
        "equipment" => "operations".to_owned(),
        "purchase" => "purchasing".to_owned(),
        _ => category.trim().to_owned(),
    }
}

fn desk_quantity_ok(value: &str) -> bool {
    if value.is_empty() {
        return true;
    }
    let (whole, fraction) = match value.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (value, None),
    };
    !whole.is_empty()
        && whole.chars().count() <= 9
        && whole.bytes().all(|b| b.is_ascii_digit())
        && fraction.is_none_or(|f| {
            !f.is_empty() && f.chars().count() <= 3 && f.bytes().all(|b| b.is_ascii_digit())
        })
}

fn desk_cost_ok(value: &str) -> bool {
    if value.is_empty() {
        return true;
    }
    let (whole, fraction) = match value.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (value, None),
    };
    !whole.is_empty()
        && whole.chars().count() <= 12
        && whole.bytes().all(|b| b.is_ascii_digit())
        && fraction.is_none_or(|f| {
            !f.is_empty() && f.chars().count() <= 2 && f.bytes().all(|b| b.is_ascii_digit())
        })
}

fn desk_date_ok(value: &str) -> bool {
    let chars: Vec<char> = value.chars().collect();
    chars.len() == 10
        && chars[4] == '-'
        && chars[7] == '-'
        && chars
            .iter()
            .enumerate()
            .all(|(index, c)| matches!(index, 4 | 7) || c.is_ascii_digit())
        && {
            let month: u32 = value[5..7].parse().unwrap_or(0);
            let day: u32 = value[8..10].parse().unwrap_or(0);
            (1..=12).contains(&month) && (1..=31).contains(&day)
        }
}

fn desk_optional_id(value: &str, max: usize) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
    .filter(|id| id.chars().count() <= max)
}

#[allow(clippy::too_many_arguments)]
pub fn build_create_desk_request(
    kind: &str,
    category: &str,
    title: &str,
    description: &str,
    location: &str,
    impact: &str,
    branch_id: &str,
    department_id: &str,
    needed_date: &str,
    currency: &str,
    items: &[DeskRequestItem],
    parent_request_id: &str,
) -> Result<CreateDeskRequest, String> {
    let Some(kind) = desk_request_kind(kind) else {
        return Err("Choose a request type.".to_owned());
    };
    if !DESK_REQUEST_CATEGORIES
        .iter()
        .any(|(id, _)| *id == category.trim())
    {
        return Err("Choose a request category.".to_owned());
    }
    if !DESK_REQUEST_IMPACTS.iter().any(|(id, _)| *id == impact.trim()) {
        return Err("Choose a request impact.".to_owned());
    }
    if !bounded_text(title, 0, 200) {
        return Err("Shorten the request title.".to_owned());
    }
    if !bounded_text(description, 0, 10_000) {
        return Err("Shorten the request description.".to_owned());
    }
    if !bounded_text(location, 0, 300) {
        return Err("Shorten the request location.".to_owned());
    }
    let needed_date = needed_date.trim();
    if !needed_date.is_empty() && !desk_date_ok(needed_date) {
        return Err("Provide a valid needed date.".to_owned());
    }
    let currency = currency.trim();
    if !currency.is_empty()
        && (currency.chars().count() != 3
            || !currency.bytes().all(|byte| byte.is_ascii_uppercase()))
    {
        return Err("Use a three-letter currency.".to_owned());
    }
    if items.len() > 20 {
        return Err("Use at most 20 items.".to_owned());
    }
    if !branch_id.trim().is_empty() && desk_optional_id(branch_id, 200).is_none() {
        return Err("Provide a valid request reference.".to_owned());
    }
    if !department_id.trim().is_empty() && desk_optional_id(department_id, 200).is_none() {
        return Err("Provide a valid request reference.".to_owned());
    }
    if !parent_request_id.trim().is_empty() && desk_optional_id(parent_request_id, 180).is_none() {
        return Err("Provide a valid request reference.".to_owned());
    }
    let mut cleaned = Vec::with_capacity(items.len());
    for item in items {
        if !bounded_text(&item.description, 0, 500) {
            return Err("Shorten an item description.".to_owned());
        }
        let unit = item.unit.trim();
        if unit.is_empty() || unit.chars().count() > 30 {
            return Err("Use a valid item unit.".to_owned());
        }
        if !desk_quantity_ok(item.quantity.trim()) {
            return Err("Use a valid item quantity.".to_owned());
        }
        if !desk_cost_ok(item.estimated_cost.trim()) {
            return Err("Use a valid estimated cost.".to_owned());
        }
        cleaned.push(DeskRequestItem {
            description: item.description.trim().to_owned(),
            quantity: item.quantity.trim().to_owned(),
            unit: unit.to_owned(),
            estimated_cost: item.estimated_cost.trim().to_owned(),
        });
    }
    Ok(CreateDeskRequest {
        kind: kind.to_owned(),
        category: desk_request_category(kind, category),
        title: title.trim().to_owned(),
        description: description.trim().to_owned(),
        location: location.trim().to_owned(),
        impact: impact.trim().to_owned(),
        branch_id: desk_optional_id(branch_id, 200),
        department_id: desk_optional_id(department_id, 200),
        needed_date: needed_date.to_owned(),
        currency: currency.to_owned(),
        items: cleaned,
        parent_request_id: desk_optional_id(parent_request_id, 180),
    })
}

pub fn same_create_desk_request(a: &CreateDeskRequest, b: &CreateDeskRequest) -> bool {
    a.kind == b.kind
        && a.category == b.category
        && a.title == b.title
        && a.description == b.description
        && a.location == b.location
        && a.impact == b.impact
        && a.branch_id == b.branch_id
        && a.department_id == b.department_id
        && a.needed_date == b.needed_date
        && a.currency == b.currency
        && a.items == b.items
        && a.parent_request_id == b.parent_request_id
}

pub fn desk_parent_allows(parent: &DeskRequestParent, kind: &str) -> bool {
    parent.kind.trim() == "service" && kind.trim() != "service"
}

pub fn desk_request_mutating(action: &str) -> bool {
    matches!(
        action.trim(),
        "submit"
            | "cancel"
            | "approve"
            | "return"
            | "reject"
            | "repair"
            | "comment"
            | "start"
            | "ask"
            | "reply"
            | "resolve"
            | "confirm"
            | "reopen"
            | "assign"
            | "link-order"
    )
}

pub fn desk_request_actions(detail: &DeskRequestDetail) -> Vec<String> {
    let mut out = Vec::new();
    for action in &detail.actions {
        let action = action.trim();
        if desk_request_mutating(action) && !out.iter().any(|listed: &String| listed == action) {
            out.push(action.to_owned());
        }
    }
    out
}

pub fn desk_fallback_request(
    want: &str,
    done: &Result<Option<TicketDetail>, SupportError>,
) -> bool {
    match done {
        Ok(None) => true,
        Ok(Some(detail)) => {
            detail.ticket.id == want
                && !detail.ticket.managed
                && !is_desk_ticket(&detail.ticket)
        }
        Err(SupportError::NotFound | SupportError::Denied(_) | SupportError::Unavailable(_)) => {
            true
        }
        Err(_) => false,
    }
}

pub const DESK_CONFLICT_TEXT: &str =
    "This request changed since it was loaded. Reload it, then try again.";

pub fn desk_request_conflict(error: &SupportError) -> bool {
    matches!(error, SupportError::Conflict(_))
}

pub fn portal_decision_conflict(error: &SupportError, change: &PortalDecisionInput) -> bool {
    matches!(error, SupportError::Conflict(_))
        && matches!(
            change,
            PortalDecisionInput::Approve { .. }
                | PortalDecisionInput::Reject { .. }
                | PortalDecisionInput::Revoke { .. }
        )
}

pub fn ticket_owner_conflict(error: &SupportError, change: &TicketChangeInput) -> bool {
    matches!(error, SupportError::Conflict(_))
        && matches!(
            change,
            TicketChangeInput::Triage { .. } | TicketChangeInput::Reassign { .. }
        )
}

pub fn ticket_resolve_reopen_conflict(error: &SupportError, change: &TicketChangeInput) -> bool {
    matches!(error, SupportError::Conflict(_))
        && matches!(
            change,
            TicketChangeInput::Resolve { .. } | TicketChangeInput::Reopen { .. }
        )
}

pub fn incident_reassign_conflict(error: &SupportError, change: &IncidentChangeInput) -> bool {
    matches!(error, SupportError::Conflict(_))
        && matches!(change, IncidentChangeInput::Reassign { .. })
}

pub fn desk_request_action_label(action: &str) -> String {
    match action.trim() {
        "submit" => "Submit request".to_owned(),
        "cancel" => "Cancel request".to_owned(),
        "edit" => "Edit request".to_owned(),
        "approve" => "Approve request".to_owned(),
        "return" => "Return request".to_owned(),
        "reject" => "Reject request".to_owned(),
        "repair" => "Repair request".to_owned(),
        "comment" => "Add comment".to_owned(),
        "start" => "Start request".to_owned(),
        "ask" => "Ask requester".to_owned(),
        "reply" => "Reply to request".to_owned(),
        "resolve" => "Resolve request".to_owned(),
        "confirm" => "Confirm request".to_owned(),
        "reopen" => "Reopen request".to_owned(),
        "assign" => "Assign handler".to_owned(),
        "link-order" => "Link purchase order".to_owned(),
        other => other.to_owned(),
    }
}

pub fn same_desk_request_action(
    a: &(String, i64, String, String, String),
    b: &(String, i64, String, String, String),
) -> bool {
    a == b
}

pub fn build_desk_request_action(
    detail: &DeskRequestDetail,
    action: &str,
    note: &str,
    assignee_user_id: &str,
    purchase_order_id: &str,
) -> Result<(String, i64, String, String, String), String> {
    let action = action.trim();
    if !desk_request_mutating(action)
        || !desk_request_actions(detail)
            .iter()
            .any(|listed| listed == action)
    {
        return Err("Choose an available request action.".to_owned());
    }
    if detail.version < 1 {
        return Err("Reload the request before acting.".to_owned());
    }
    if !bounded_text(note, 0, 1_000) {
        return Err("Shorten the action note.".to_owned());
    }
    if action == "resolve" && !bounded_text(note, 2, 1_000) {
        return Err("Add a resolution note of at least 2 characters.".to_owned());
    }
    if action == "reject" && !bounded_text(note, 2, 1_000) {
        return Err("Add a rejection note of at least 2 characters.".to_owned());
    }
    let handler = if action == "assign" {
        let wanted = assignee_user_id.trim();
        if !detail.handlers.iter().any(|item| item.user_id == wanted) {
            return Err("Choose a handler for this request.".to_owned());
        }
        wanted.to_owned()
    } else {
        String::new()
    };
    let order = if action == "link-order" {
        let trimmed = purchase_order_id.trim();
        if !bounded_text(trimmed, 1, 180) || trimmed.chars().any(char::is_control) {
            return Err("Choose a purchase order.".to_owned());
        }
        trimmed.to_owned()
    } else {
        String::new()
    };
    Ok((
        action.to_owned(),
        detail.version,
        note.trim().to_owned(),
        handler,
        order,
    ))
}

pub fn desk_purchase_progress_href(
    holding_slug: &str,
    request: &DeskRequestDetail,
) -> Option<String> {
    if request.kind != "purchase" || !slug_ok(holding_slug) {
        return None;
    }
    let id = request.id.as_str();
    if id.trim() != id
        || id.is_empty()
        || id.len() > 200
        || id == "."
        || id.contains("..")
        || !id.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':')
        })
    {
        return None;
    }
    Some(format!(
        "/holdings/{holding_slug}/purchasing/requisitions/{id}/progress"
    ))
}

pub fn source_support_href(base: &str, link: &SourceTicketLink) -> String {
    format!(
        "{}/support?sourceKind={}&sourceId={}&sourceVersion={}&new=1",
        base.trim_end_matches('/'),
        erpx_client::wire::escape(&link.kind),
        erpx_client::wire::escape(&link.id),
        link.version
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceRecordChoice {
    pub id: String,
    pub version: i64,
    pub label: String,
}

pub fn find_source_record<'a>(
    records: &'a [SourceRecordChoice],
    id: &str,
) -> Option<&'a SourceRecordChoice> {
    records.iter().find(|record| record.id == id)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IncidentAction {
    pub action: String,
    pub label: String,
    pub target: String,
    pub ready: bool,
    pub blocked: String,
}

pub fn incident_actions(detail: &IncidentDetail) -> Vec<IncidentAction> {
    let status = detail.incident.status.as_str();
    let manage_note = "Choose a role that can manage Support incidents.";
    let work_note = "This action belongs to the assigned incident owner.";
    let review_note = "Another Support manager must review this mitigation.";
    let no_owner_note = "No eligible incident owner is available.";
    let act = |action: &str, label: &str, target: &str, can: bool, blocked: &str| IncidentAction {
        action: action.to_owned(),
        label: label.to_owned(),
        target: target.to_owned(),
        ready: can,
        blocked: if can {
            String::new()
        } else {
            blocked.to_owned()
        },
    };
    let mut out = Vec::new();
    match status {
        "open" => {
            out.push(act(
                "start",
                "Start investigation",
                "investigating",
                detail.can_work,
                work_note,
            ));
            out.push(act(
                "update",
                "Record investigation update",
                status,
                detail.can_work,
                work_note,
            ));
        }
        "investigating" => {
            out.push(act(
                "update",
                "Record investigation update",
                status,
                detail.can_work,
                work_note,
            ));
            out.push(act(
                "mitigate",
                "Propose mitigation",
                "mitigated",
                detail.can_work,
                work_note,
            ));
        }
        "mitigated" => {
            out.push(act(
                "close",
                "Confirm incident mitigation",
                "closed",
                detail.can_review,
                review_note,
            ));
            out.push(act(
                "reject",
                "Request further investigation",
                "investigating",
                detail.can_manage,
                manage_note,
            ));
        }
        "closed" => {
            out.push(act(
                "reopen",
                "Reopen incident",
                "investigating",
                detail.can_reopen,
                manage_note,
            ));
        }
        _ => {}
    }
    if matches!(status, "open" | "investigating" | "mitigated") {
        out.push(act(
            "reassign",
            "Reassign incident",
            status,
            detail.can_manage && !detail.recipients.is_empty(),
            if detail.can_manage {
                no_owner_note
            } else {
                manage_note
            },
        ));
        out.push(act(
            "cancel",
            "Cancel incident with evidence",
            "cancelled",
            detail.can_manage,
            manage_note,
        ));
    }
    if matches!(status, "open" | "investigating" | "mitigated") {
        if detail.links.len() > 1 {
            out.push(act(
                "unlink",
                "Correct an incorrectly linked case",
                status,
                detail.can_manage,
                manage_note,
            ));
        }
        if !detail.candidates.is_empty() {
            out.push(act(
                "link",
                "Link affected customer case",
                status,
                detail.can_manage,
                manage_note,
            ));
        }
    }
    out
}

pub fn build_incident_change(
    detail: &IncidentDetail,
    action: &str,
    reason: &str,
    owner_id: &str,
    due_date: &str,
    root_cause: &str,
    mitigation: &str,
    ticket_id: &str,
) -> Result<IncidentChangeInput, String> {
    let picked = incident_actions(detail)
        .into_iter()
        .find(|item| item.action == action)
        .ok_or_else(|| "Choose an available incident action.".to_owned())?;
    if !picked.ready {
        return Err(if picked.blocked.is_empty() {
            "This action is not available for the current incident state.".to_owned()
        } else {
            picked.blocked.clone()
        });
    }
    let reason_trimmed = reason.trim();
    if !bounded_text(reason_trimmed, 3, 4_000) {
        return Err(
            "Add evidence or a reason of at least 3 characters before recording the change."
                .to_owned(),
        );
    }
    let expected_version = detail.incident.version;
    let reason = reason_trimmed.to_owned();
    match action {
        "start" => Ok(IncidentChangeInput::Start {
            expected_version,
            reason,
        }),
        "update" => Ok(IncidentChangeInput::Update {
            expected_version,
            reason,
        }),
        "reject" => Ok(IncidentChangeInput::Reject {
            expected_version,
            reason,
        }),
        "close" => Ok(IncidentChangeInput::Close {
            expected_version,
            reason,
        }),
        "reopen" => Ok(IncidentChangeInput::Reopen {
            expected_version,
            reason,
        }),
        "cancel" => Ok(IncidentChangeInput::Cancel {
            expected_version,
            reason,
        }),
        "mitigate" => {
            if !bounded_text(root_cause, 3, 4_000) {
                return Err("Describe the root cause in at least 3 characters.".to_owned());
            }
            if !bounded_text(mitigation, 3, 4_000) {
                return Err("Describe mitigation evidence in at least 3 characters.".to_owned());
            }
            Ok(IncidentChangeInput::Mitigate {
                expected_version,
                reason,
                root_cause: root_cause.trim().to_owned(),
                mitigation: mitigation.trim().to_owned(),
            })
        }
        "reassign" => {
            let owner = owner_id.trim();
            if !bounded_text(owner, 1, 200) {
                return Err("Choose an eligible incident owner.".to_owned());
            }
            let due = due_date.trim();
            if !valid_date(due) {
                return Err("Choose the next update due date.".to_owned());
            }
            Ok(IncidentChangeInput::Reassign {
                expected_version,
                reason,
                owner_id: owner.to_owned(),
                due_date: due.to_owned(),
            })
        }
        "link" => {
            let candidate = detail
                .candidates
                .iter()
                .find(|item| item.id == ticket_id.trim())
                .ok_or_else(|| "Choose a customer case in the same scope.".to_owned())?;
            Ok(IncidentChangeInput::Link {
                expected_version,
                reason,
                ticket_id: candidate.id.clone(),
                ticket_version: candidate.version,
            })
        }
        "unlink" => {
            let linked = detail
                .links
                .iter()
                .find(|item| item.id == ticket_id.trim())
                .ok_or_else(|| "Choose the linked case to unlink.".to_owned())?;
            Ok(IncidentChangeInput::Unlink {
                expected_version,
                reason,
                ticket_id: linked.id.clone(),
            })
        }
        _ => Err("Choose an available incident action.".to_owned()),
    }
}

pub fn build_create_incident(
    source: &IncidentTicketSource,
    title: &str,
    impact: &str,
    severity: &str,
    owner_id: &str,
    due_date: &str,
) -> Result<CreateIncident, String> {
    if !bounded_text(title, 3, 160) {
        return Err("Use an incident title of at least 3 characters.".to_owned());
    }
    if !bounded_text(impact, 3, 4_000) {
        return Err("Describe the customer impact in at least 3 characters.".to_owned());
    }
    let severity_trimmed = severity.trim();
    if !matches!(severity_trimmed, "critical" | "high" | "normal") {
        return Err("Choose incident severity.".to_owned());
    }
    if !bounded_text(owner_id, 1, 200) {
        return Err("Choose an eligible incident owner.".to_owned());
    }
    if !valid_date(due_date) {
        return Err("Choose the next update due date.".to_owned());
    }
    Ok(CreateIncident {
        ticket_id: source.id.clone(),
        ticket_version: source.version,
        title: title.trim().to_owned(),
        impact: impact.trim().to_owned(),
        severity: severity_trimmed.to_owned(),
        owner_id: owner_id.trim().to_owned(),
        due_date: due_date.trim().to_owned(),
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionAction {
    pub action: String,
    pub label: String,
    pub target: String,
    pub ready: bool,
    pub blocked: String,
}

pub fn session_actions(detail: &SessionDetail) -> Vec<SessionAction> {
    let session = &detail.session;
    let status = session.effective_status.as_str();
    let manage_note = "Choose a role that can manage Support sessions.";
    let review_note = "Another Support manager must review this temporary session.";
    let act = |action: &str, label: &str, target: &str, can: bool, blocked: &str| SessionAction {
        action: action.to_owned(),
        label: label.to_owned(),
        target: target.to_owned(),
        ready: can,
        blocked: if can {
            String::new()
        } else {
            blocked.to_owned()
        },
    };
    let mut out = Vec::new();
    if status == "pending" {
        out.push(act(
            "approve",
            "Approve temporary session",
            "approved",
            session.can_approve,
            if session.can_review {
                "Approval is not available in this workspace."
            } else {
                review_note
            },
        ));
        out.push(act(
            "reject",
            "Reject temporary session",
            "rejected",
            session.can_review,
            if session.can_approve {
                "Rejection is not available in this workspace."
            } else {
                review_note
            },
        ));
    }
    if status == "approved" {
        let has_active = detail
            .capabilities
            .iter()
            .any(|item| item.status == "active");
        out.push(act(
            "issue-capability",
            "Issue capability",
            "approved",
            session.can_issue_capability,
            if session.can_manage {
                "Issuing capability is not available in this workspace."
            } else {
                manage_note
            },
        ));
        out.push(act(
            "revoke",
            "Revoke whole session",
            "revoked",
            session.can_manage,
            manage_note,
        ));
        out.push(act(
            "revoke-capability",
            "Revoke capability",
            "approved",
            session.can_manage && has_active,
            if session.can_manage {
                "No active capability is available to revoke."
            } else {
                manage_note
            },
        ));
    }
    out
}

pub fn build_session_change(
    detail: &SessionDetail,
    action: &str,
    reason: &str,
    code: &str,
    capability_id: &str,
) -> Result<SessionChangeInput, String> {
    let picked = session_actions(detail)
        .into_iter()
        .find(|item| item.action == action)
        .ok_or_else(|| "Choose an available session action.".to_owned())?;
    if !picked.ready {
        return Err(if picked.blocked.is_empty() {
            "This action is not available for the current session state.".to_owned()
        } else {
            picked.blocked.clone()
        });
    }
    let reason_trimmed = reason.trim();
    if !bounded_text(reason_trimmed, 3, 2_000) {
        return Err(
            "Add evidence or a reason of at least 3 characters before recording the change."
                .to_owned(),
        );
    }
    let expected_version = detail.session.version;
    let reason = reason_trimmed.to_owned();
    match action {
        "approve" => Ok(SessionChangeInput::Approve {
            expected_version,
            reason,
        }),
        "reject" => Ok(SessionChangeInput::Reject {
            expected_version,
            reason,
        }),
        "revoke" => Ok(SessionChangeInput::Revoke {
            expected_version,
            reason,
        }),
        "issue-capability" => {
            let code_trimmed = code.trim();
            if !matches!(
                code_trimmed,
                "customer_order_context" | "ticket_evidence_metadata"
            ) {
                return Err("Choose a capability to issue.".to_owned());
            }
            Ok(SessionChangeInput::IssueCapability {
                expected_version,
                reason,
                code: code_trimmed.to_owned(),
            })
        }
        "revoke-capability" => {
            let capability = detail
                .capabilities
                .iter()
                .find(|item| item.id == capability_id.trim() && item.status == "active")
                .ok_or_else(|| "Choose an active capability to revoke.".to_owned())?;
            Ok(SessionChangeInput::RevokeCapability {
                expected_version,
                reason,
                capability_id: capability.id.clone(),
                expected_capability_version: capability.version,
            })
        }
        _ => Err("Choose an available session action.".to_owned()),
    }
}

pub fn build_create_session(
    source: &SessionTicketSource,
    actor_id: &str,
    expires_at: i64,
    reason: &str,
) -> Result<CreateSession, String> {
    if !bounded_text(&source.id, 1, 200)
        || !(1..=9_007_199_254_740_991).contains(&source.version)
    {
        return Err("Choose an active assigned case.".to_owned());
    }
    if !bounded_text(actor_id, 1, 200) {
        return Err("Reload the workspace before requesting a session.".to_owned());
    }
    let within_window = match now_ms() {
        Some(now) => expires_at > now && expires_at <= now + 28_800_000,
        None => false,
    };
    if !(1..=9_007_199_254_740_991).contains(&expires_at) || !within_window {
        return Err("Choose an expiry within the next eight hours (UTC).".to_owned());
    }
    if !bounded_text(reason, 3, 2_000) {
        return Err("Add a business reason of at least 3 characters.".to_owned());
    }
    Ok(CreateSession {
        ticket_id: source.id.clone(),
        ticket_version: source.version,
        requested_for: actor_id.trim().to_owned(),
        expires_at,
        reason: reason.trim().to_owned(),
    })
}

pub fn sla_attach_ready(detail: &TicketDetail) -> bool {
    detail.can_manage
        && detail.ticket.status == "open"
        && !detail.has_sla_clock
        && !detail.ticket.managed
}

pub fn build_sla_attach(
    detail: &TicketDetail,
    policy_id: &str,
    reason: &str,
) -> Result<SlaAttach, String> {
    if detail.ticket.managed {
        return Err("This case is managed in Field Service.".to_owned());
    }
    if !detail.can_manage {
        return Err("Choose a role that can manage Support tickets.".to_owned());
    }
    if detail.has_sla_clock {
        return Err("A resolution-time target is already attached to this case.".to_owned());
    }
    if detail.ticket.status != "open" {
        return Err("Attach a resolution-time target to an open case.".to_owned());
    }
    if !bounded_text(reason, 3, 2_000) {
        return Err(
            "Add evidence or a reason of at least 3 characters before recording the change."
                .to_owned(),
        );
    }
    let policy = detail
        .sla_policies
        .iter()
        .find(|item| item.id == policy_id.trim())
        .ok_or_else(|| "Choose an approved policy.".to_owned())?;
    Ok(SlaAttach {
        expected_version: detail.ticket.version,
        policy_id: policy.id.clone(),
        policy_version: policy.version,
        reason: reason.trim().to_owned(),
    })
}

pub fn build_create_sla_policy(
    name: &str,
    reason: &str,
    timezone: &str,
    weekdays: &[i64],
    opens_at_minute: i64,
    closes_at_minute: i64,
    holidays: &str,
    target_minutes: i64,
    pause_while_waiting: bool,
) -> Result<CreateSlaPolicy, String> {
    if !bounded_text(name, 3, 160) {
        return Err("Use a policy name of at least 3 characters.".to_owned());
    }
    if !bounded_text(reason, 3, 2_000) {
        return Err(
            "Add evidence or a reason of at least 3 characters before recording the change."
                .to_owned(),
        );
    }
    if !(1..=28_800).contains(&target_minutes) {
        return Err(
            "Choose a resolution target between one minute and twenty working days.".to_owned(),
        );
    }
    if timezone.trim().is_empty()
        || timezone.trim().len() > 64
        || timezone.trim().contains(char::is_whitespace)
    {
        return Err("Choose a valid IANA timezone.".to_owned());
    }
    if weekdays.is_empty() || weekdays.len() > 7 {
        return Err("Choose each working day once.".to_owned());
    }
    let mut seen = [false; 7];
    for day in weekdays {
        if !(0..=6).contains(day) || seen[*day as usize] {
            return Err("Choose each working day once.".to_owned());
        }
        seen[*day as usize] = true;
    }
    if !(0..=1_439).contains(&opens_at_minute)
        || !(1..=1_440).contains(&closes_at_minute)
        || closes_at_minute <= opens_at_minute
    {
        return Err("Closing time must follow opening time within the same day.".to_owned());
    }
    let holiday_list: Vec<String> = holidays.split_whitespace().map(str::to_owned).collect();
    if holiday_list.len() > 366 {
        return Err("Use ISO dates for holidays.".to_owned());
    }
    Ok(CreateSlaPolicy {
        name: name.trim().to_owned(),
        reason: reason.trim().to_owned(),
        spec: SlaPolicySpec {
            target_minutes,
            pause_while_waiting,
            calendar: SlaCalendar {
                timezone: timezone.trim().to_owned(),
                weekdays: weekdays.to_vec(),
                opens_at_minute,
                closes_at_minute,
                holidays: holiday_list,
            },
        },
    })
}

pub fn build_sla_policy_change(
    workspace: &SlaWorkspace,
    policy: &SlaPolicyRecord,
    approve: bool,
    reason: &str,
) -> Result<SlaPolicyChangeInput, String> {
    if !workspace.can_manage {
        return Err("Choose a role that can manage Support SLA.".to_owned());
    }
    if policy.status == "retired" {
        return Err("This policy is already retired.".to_owned());
    }
    if approve && !policy.can_approve {
        return Err("Another Company Support manager must approve this policy.".to_owned());
    }
    if !bounded_text(reason, 3, 2_000) {
        return Err(
            "Add evidence or a reason of at least 3 characters before recording the change."
                .to_owned(),
        );
    }
    if approve {
        Ok(SlaPolicyChangeInput::Approve {
            expected_version: policy.version,
            reason: reason.trim().to_owned(),
        })
    } else {
        Ok(SlaPolicyChangeInput::Retire {
            expected_version: policy.version,
            reason: reason.trim().to_owned(),
        })
    }
}

pub fn build_sla_acknowledge(alert: &SlaAlert, reason: &str) -> Result<SlaAcknowledge, String> {
    if !alert.acknowledged_by.trim().is_empty() {
        return Err("This target escalation is already acknowledged.".to_owned());
    }
    if !alert.can_ack {
        return Err("Choose a role that can take responsibility for this escalation.".to_owned());
    }
    if !bounded_text(reason, 3, 2_000) {
        return Err(
            "Add evidence or a reason of at least 3 characters before recording the change."
                .to_owned(),
        );
    }
    Ok(SlaAcknowledge {
        expected_version: alert.version,
        reason: reason.trim().to_owned(),
    })
}

pub fn service_team_row(team: &ServiceTeam) -> Row {
    Row {
        id: team.id.clone(),
        title: team.name.clone(),
        sub: join_bits(&[if team.active {
            "active"
        } else {
            "inactive"
        }]),
        tag: format!("v{}", team.version),
    }
}

pub fn service_team_revision_row(team_id: &str, revision: &ServiceTeamRevision) -> Row {
    let counts = format!(
        "{} members · {} coverage",
        revision.members, revision.coverage
    );
    Row {
        id: format!("{team_id}-v{}", revision.version),
        title: format!("Revision v{}", revision.version),
        sub: join_bits(&[
            &revision.actor_id,
            &expiry_label(revision.created_at),
            &counts,
        ]),
        tag: format!("v{}", revision.version),
    }
}

pub fn service_team_ready(options: &ServiceTeamOptions) -> bool {
    options.owner
}

pub fn build_service_team_input(
    options: &ServiceTeamOptions,
    name: &str,
    active: bool,
    expected_version: i64,
    members: &[TeamHandler],
    coverage: &[TeamCoverageRow],
) -> Result<ServiceTeamInput, String> {
    if !options.owner {
        return Err("A company owner must configure service teams.".to_owned());
    }
    if !bounded_text(name, 2, 160) {
        return Err("Use a team name of at least 2 characters.".to_owned());
    }
    if !(1..=9_007_199_254_740_991).contains(&expected_version) {
        return Err("Reload the team before saving.".to_owned());
    }
    if members.len() > 100 {
        return Err("Choose at most 100 team members.".to_owned());
    }
    let mut seen_members: Vec<&str> = Vec::new();
    for member in members {
        if !options
            .members
            .iter()
            .any(|choice| choice.id == member.user_id)
        {
            return Err("Choose team members from the current company list.".to_owned());
        }
        if !matches!(member.responsibility.as_str(), "lead" | "member") {
            return Err("Choose a lead or member responsibility.".to_owned());
        }
        if seen_members.contains(&member.user_id.as_str()) {
            return Err("Choose each team member once.".to_owned());
        }
        seen_members.push(member.user_id.as_str());
    }
    if coverage.is_empty() {
        return Err("Choose at least one coverage location.".to_owned());
    }
    if coverage.len() > 50 {
        return Err("Choose at most 50 coverage locations.".to_owned());
    }
    let mut seen_coverage: Vec<(&str, &str, &str)> = Vec::new();
    for row in coverage {
        if !options.categories.iter().any(|choice| choice.id == row.category) {
            return Err("Choose a current service category.".to_owned());
        }
        let node = options
            .nodes
            .iter()
            .find(|choice| choice.id == row.scope_node_id)
            .ok_or_else(|| "Choose a current location for this coverage.".to_owned())?;
        let kind_ok = (row.scope_kind == "holding" && node.kind == "company")
            || node.kind == row.scope_kind;
        if !kind_ok {
            return Err("Choose a current location for this coverage.".to_owned());
        }
        let key = (
            row.category.as_str(),
            row.scope_kind.as_str(),
            row.scope_node_id.as_str(),
        );
        if seen_coverage.contains(&key) {
            return Err("Choose each coverage once.".to_owned());
        }
        seen_coverage.push(key);
    }
    if active && !members.iter().any(|member| member.responsibility == "lead") {
        return Err("Choose a lead before activating this team.".to_owned());
    }
    Ok(ServiceTeamInput {
        name: name.trim().to_owned(),
        active,
        expected_version,
        members: members.to_vec(),
        coverage: coverage.to_vec(),
    })
}

pub fn same_service_team_input(a: &ServiceTeamInput, b: &ServiceTeamInput) -> bool {
    a == b
}

pub fn same_bind_evidence(a: &BindEvidence, b: &BindEvidence) -> bool {
    a == b
}

pub fn same_revoke_evidence(a: &RevokeEvidence, b: &RevokeEvidence) -> bool {
    a == b
}

pub fn evidence_ready(ticket: &Ticket, workspace: &EvidenceWorkspace) -> bool {
    evidence_gate(ticket, workspace).is_ok()
}

pub fn evidence_share_message(workspace: &EvidenceWorkspace) -> Option<&'static str> {
    if workspace.can_change && !workspace.can_share {
        Some("Only a Support manager may stage customer-shareable evidence for this case.")
    } else {
        None
    }
}

fn evidence_gate(ticket: &Ticket, workspace: &EvidenceWorkspace) -> Result<(), String> {
    if ticket.managed {
        return Err("This case is managed in Field Service.".to_owned());
    }
    if !workspace.can_change {
        return Err(
            "Only the assigned colleague or a Support manager may change case evidence."
                .to_owned(),
        );
    }
    if !matches!(
        ticket.status.as_str(),
        "open" | "in_progress" | "waiting_customer"
    ) {
        return Err(
            "Evidence is frozen once a resolution is proposed. Return the case for rework before changing it."
                .to_owned(),
        );
    }
    Ok(())
}

pub fn build_bind_evidence(
    ticket: &Ticket,
    workspace: &EvidenceWorkspace,
    set_id: &str,
    reason: &str,
) -> Result<BindEvidence, String> {
    evidence_gate(ticket, workspace)?;
    if !bounded_text(set_id, 1, 200) {
        return Err("Choose exactly one reviewed file set.".to_owned());
    }
    if !bounded_text(reason, 3, 2_000) {
        return Err(
            "Add evidence or a reason of at least 3 characters before recording the change."
                .to_owned(),
        );
    }
    Ok(BindEvidence {
        expected_version: ticket.version,
        attachment_set_ids: vec![set_id.trim().to_owned()],
        reason: reason.trim().to_owned(),
    })
}

pub fn build_revoke_evidence(
    ticket: &Ticket,
    workspace: &EvidenceWorkspace,
    item_id: &str,
    reason: &str,
) -> Result<RevokeEvidence, String> {
    evidence_gate(ticket, workspace)?;
    let item = workspace
        .items
        .iter()
        .find(|item| item.id == item_id.trim())
        .ok_or_else(|| "Choose the evidence to withdraw.".to_owned())?;
    if item.revoked_at.is_some() {
        return Err("This evidence is already withdrawn.".to_owned());
    }
    if item.legal_hold {
        return Err("This evidence is under legal hold and cannot be withdrawn.".to_owned());
    }
    if !bounded_text(reason, 3, 2_000) {
        return Err(
            "Add evidence or a reason of at least 3 characters before recording the change."
                .to_owned(),
        );
    }
    Ok(RevokeEvidence {
        expected_version: ticket.version,
        attachment_id: item.id.clone(),
        reason: reason.trim().to_owned(),
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceStageRequest {
    pub purpose: EvidencePurpose,
    pub expected_version: i64,
    pub filename: String,
    pub media_type: String,
    pub bytes_len: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EvidenceStageIntent {
    pub request: EvidenceStageRequest,
    pub file: EvidenceUploadFile,
    pub create_key: String,
    pub reserve_key: String,
    pub scan_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceStageOutcome {
    pub set_id: String,
    pub purpose: EvidencePurpose,
    pub scan_state: String,
    pub source_id: String,
}

pub fn upload_media_type(name: &str, content_type: Option<&str>) -> Option<String> {
    const MEDIA: [&str; 6] = [
        "application/pdf",
        "image/jpeg",
        "image/png",
        "image/webp",
        "image/heic",
        "image/heif",
    ];
    if let Some(content_type) = content_type {
        let lowered = content_type.trim().to_lowercase();
        if MEDIA.contains(&lowered.as_str()) {
            return Some(lowered);
        }
    }
    let lowered = name.to_lowercase();
    if lowered.ends_with(".pdf") {
        Some("application/pdf".to_owned())
    } else if lowered.ends_with(".jpg") || lowered.ends_with(".jpeg") {
        Some("image/jpeg".to_owned())
    } else if lowered.ends_with(".png") {
        Some("image/png".to_owned())
    } else if lowered.ends_with(".webp") {
        Some("image/webp".to_owned())
    } else if lowered.ends_with(".heic") {
        Some("image/heic".to_owned())
    } else if lowered.ends_with(".heif") {
        Some("image/heif".to_owned())
    } else {
        None
    }
}

pub fn build_upload_file(
    name: &str,
    content_type: Option<&str>,
    bytes: Vec<u8>,
) -> Result<EvidenceUploadFile, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 255 || name.chars().any(char::is_control) {
        return Err("Select a file with a name of at most 255 characters.".to_owned());
    }
    if bytes.is_empty() || bytes.len() as i64 > EVIDENCE_MAX_BYTES {
        return Err("Select an evidence file between 1 byte and 10 MB.".to_owned());
    }
    let media_type = upload_media_type(name, content_type)
        .ok_or_else(|| "Choose a PDF, JPEG, PNG, WebP, HEIC or HEIF image up to 10 MB.".to_owned())?;
    Ok(EvidenceUploadFile {
        name: name.to_owned(),
        media_type,
        bytes: Arc::new(bytes),
    })
}

pub fn build_evidence_stage(
    ticket: &Ticket,
    workspace: &EvidenceWorkspace,
    purpose_key: &str,
    file: &EvidenceUploadFile,
) -> Result<EvidenceStageRequest, String> {
    evidence_gate(ticket, workspace)?;
    let purpose = EvidencePurpose::from_key(purpose_key)
        .ok_or_else(|| "Choose a supported evidence purpose.".to_owned())?;
    if purpose == EvidencePurpose::CustomerShareable && !workspace.can_share {
        return Err(
            "Only a Support manager may stage customer-shareable evidence for this case."
                .to_owned(),
        );
    }
    let filename = file.name.trim();
    if filename.is_empty()
        || filename.chars().count() > 255
        || filename.chars().any(char::is_control)
    {
        return Err("Select a file with a name of at most 255 characters.".to_owned());
    }
    if !evidence_media_ok(&file.media_type) {
        return Err("Choose a PDF, JPEG, PNG, WebP, HEIC or HEIF image up to 10 MB.".to_owned());
    }
    if file.bytes.is_empty() || file.len_bytes() > EVIDENCE_MAX_BYTES {
        return Err("Select an evidence file between 1 byte and 10 MB.".to_owned());
    }
    Ok(EvidenceStageRequest {
        purpose,
        expected_version: ticket.version,
        filename: filename.to_owned(),
        media_type: file.media_type.trim().to_owned(),
        bytes_len: file.len_bytes(),
    })
}

pub fn same_evidence_stage(a: &EvidenceStageIntent, b: &EvidenceStageIntent) -> bool {
    a.request == b.request && a.file == b.file
}

pub fn evidence_reset_needed(held_ticket: &str, same_port: bool, ticket_id: &str) -> bool {
    held_ticket != ticket_id || !same_port
}

pub fn staged_scan_ready(state: &str) -> bool {
    state == "available"
}

pub fn mutation_in_flight(intent_held: bool, result_held: bool) -> bool {
    intent_held && !result_held
}

pub fn held_retry_ok(uncertain: bool, port_same: bool) -> bool {
    uncertain && port_same
}

pub fn uncertain_port_changed(uncertain: bool, port_same: bool) -> bool {
    uncertain && !port_same
}

pub fn held_port_same(
    held: &Option<Arc<dyn SupportPort>>,
    live: &Arc<dyn SupportPort>,
) -> bool {
    held.as_ref().is_some_and(|held| Arc::ptr_eq(live, held))
}

pub fn evidence_stage_message(outcome: &EvidenceStageOutcome) -> String {
    if staged_scan_ready(&outcome.scan_state) {
        format!(
            "File scanned and ready. File set {} is entered below for binding.",
            outcome.set_id
        )
    } else {
        format!(
            "File uploaded. Scan state: {}. It can be bound only after the scan passes.",
            outcome.scan_state
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortalAction {
    pub action: String,
    pub label: String,
}

pub fn portal_actions(binding: &PortalBinding) -> Vec<PortalAction> {
    let mut out = Vec::new();
    if binding.can_approve {
        out.push(PortalAction {
            action: "approve".to_owned(),
            label: "Approve customer access".to_owned(),
        });
    }
    if binding.can_reject {
        out.push(PortalAction {
            action: "reject".to_owned(),
            label: "Reject customer access".to_owned(),
        });
    }
    if binding.can_revoke {
        out.push(PortalAction {
            action: "revoke".to_owned(),
            label: "Revoke customer access".to_owned(),
        });
    }
    if binding.can_respond {
        out.push(PortalAction {
            action: "respond".to_owned(),
            label: "Publish a customer response".to_owned(),
        });
    }
    out
}

pub fn portal_ready(workspace: &PortalWorkspace) -> bool {
    workspace.available
}

pub fn portal_row(binding: &PortalBinding) -> Row {
    Row {
        id: binding.id.clone(),
        title: binding.subject.clone(),
        sub: join_bits(&[&binding.status, &binding.customer_name]),
        tag: binding.email.clone(),
    }
}

fn slug_ok(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

pub fn customer_portal_href(holding_slug: &str, binding: &PortalBinding) -> Option<String> {
    if binding.status != "approved" || !slug_ok(holding_slug) {
        return None;
    }
    Some(format!(
        "/customer-portal/{}/tickets#support-ticket-{}",
        erpx_client::wire::escape(holding_slug),
        erpx_client::wire::escape(&binding.id)
    ))
}

pub fn portal_record_ticket(workspace: &PortalWorkspace) -> Option<&PortalTicket> {
    if workspace.schema_available && workspace.available {
        workspace.ticket.as_ref()
    } else {
        None
    }
}

pub fn portal_case_href(holding_slug: &str, ticket: &PortalTicket) -> Option<String> {
    if ticket.id.trim().is_empty() {
        return None;
    }
    let base = service_href(holding_slug, "cases")?;
    Some(format!(
        "{base}/{}",
        erpx_client::wire::escape(ticket.id.trim())
    ))
}

pub fn portal_record_href(holding_slug: &str, binding_id: &str) -> Option<String> {
    if binding_id.trim().is_empty() {
        return None;
    }
    let base = service_href(holding_slug, "portal")?;
    Some(format!(
        "{base}/{}",
        erpx_client::wire::escape(binding_id.trim())
    ))
}

pub fn service_href(slug: &str, child: &str) -> Option<String> {
    if !slug_ok(slug)
        || !matches!(child, "cases" | "incidents" | "sessions" | "sla" | "portal")
    {
        return None;
    }
    Some(format!(
        "/holdings/{}/customers-sales/customers/service/{}",
        erpx_client::wire::escape(slug),
        child
    ))
}

pub fn service_links(
    slug: &str,
    cases: bool,
    incidents: bool,
    sessions: bool,
    sla: bool,
    portal: bool,
) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (label, child, ok) in [
        ("Service cases", "cases", cases),
        ("Incidents", "incidents", incidents),
        ("Sessions", "sessions", sessions),
        ("SLA policies", "sla", sla),
        ("Customer access", "portal", portal),
    ] {
        if ok {
            if let Some(href) = service_href(slug, child) {
                out.push((label.to_owned(), href));
            }
        }
    }
    out
}

fn portal_email_ok(value: &str) -> bool {
    let value = value.trim();
    if value.len() > 254 || value.contains(char::is_whitespace) {
        return false;
    }
    let mut parts = value.split('@');
    let local = parts.next().unwrap_or_default();
    let domain = parts.next().unwrap_or_default();
    !local.is_empty()
        && !domain.is_empty()
        && parts.next().is_none()
        && domain.contains('.')
}

pub fn build_portal_prepare(
    workspace: &PortalWorkspace,
    customer_name: &str,
    email: &str,
    subject: &str,
    summary: &str,
    expires_at: i64,
    reason: &str,
) -> Result<CreatePortalBinding, String> {
    if !workspace.schema_available {
        return Err(
            "Customer ticket access is not ready. Contact your administrator to finish setup."
                .to_owned(),
        );
    }
    if !workspace.available {
        return Err(
            "Ask an authorized Helpdesk colleague to prepare and review customer access."
                .to_owned(),
        );
    }
    if !workspace.can_prepare {
        return Err("Choose a role that can prepare customer access.".to_owned());
    }
    let ticket = workspace
        .ticket
        .as_ref()
        .ok_or_else(|| "Choose an authorized Helpdesk case first.".to_owned())?;
    if ticket.status == "cancelled" {
        return Err("A cancelled ticket cannot receive new customer access.".to_owned());
    }
    if !bounded_text(customer_name, 1, 160) {
        return Err("Provide the customer name.".to_owned());
    }
    if !portal_email_ok(email) {
        return Err("Provide a valid customer email.".to_owned());
    }
    if !bounded_text(subject, 3, 160) {
        return Err("Use a customer-facing subject of at least 3 characters.".to_owned());
    }
    if !bounded_text(summary, 3, 4_000) {
        return Err("Provide a complete reviewed customer summary.".to_owned());
    }
    let future = match now_ms() {
        Some(now) => expires_at > now,
        None => false,
    };
    if !future {
        return Err("Choose a valid access expiry.".to_owned());
    }
    if !bounded_text(reason, 3, 2_000) {
        return Err(
            "Add evidence or a reason of at least 3 characters before recording the change."
                .to_owned(),
        );
    }
    Ok(CreatePortalBinding {
        ticket_id: ticket.id.clone(),
        ticket_version: ticket.version,
        customer_name: customer_name.trim().to_owned(),
        email: email.trim().to_lowercase(),
        subject: subject.trim().to_owned(),
        summary: summary.trim().to_owned(),
        expires_at,
        reason: reason.trim().to_owned(),
    })
}

pub fn build_portal_decision(
    binding: &PortalBinding,
    action: &str,
    reason: &str,
) -> Result<PortalDecisionInput, String> {
    let expected_version = binding.version;
    let reason = reason.trim().to_owned();
    let change = match action {
        "approve" => {
            if !binding.can_approve {
                return Err(
                    "Another Support manager must approve this customer access.".to_owned(),
                );
            }
            PortalDecisionInput::Approve {
                expected_version,
                reason,
            }
        }
        "reject" => {
            if !binding.can_reject {
                return Err(
                    "Another Support manager must reject this customer access.".to_owned(),
                );
            }
            PortalDecisionInput::Reject {
                expected_version,
                reason,
            }
        }
        "revoke" => {
            if !binding.can_revoke {
                return Err("Choose a role that can revoke customer access.".to_owned());
            }
            PortalDecisionInput::Revoke {
                expected_version,
                reason,
            }
        }
        _ => return Err("Choose an available customer access action.".to_owned()),
    };
    if !bounded_text(change.reason(), 3, 2_000) {
        return Err(
            "Add evidence or a reason of at least 3 characters before recording the change."
                .to_owned(),
        );
    }
    Ok(change)
}

pub fn build_portal_respond(
    binding: &PortalBinding,
    message: &str,
    reason: &str,
) -> Result<PortalRespond, String> {
    if !binding.can_respond {
        return Err(
            "A different authorized colleague must publish the response.".to_owned(),
        );
    }
    if !bounded_text(message, 3, 4_000) {
        return Err("Provide a complete customer response.".to_owned());
    }
    if !bounded_text(reason, 3, 2_000) {
        return Err(
            "Add evidence or a reason of at least 3 characters before recording the change."
                .to_owned(),
        );
    }
    Ok(PortalRespond {
        expected_binding_version: binding.version,
        expected_response_version: binding.response.as_ref().map_or(0, |item| item.version),
        message: message.trim().to_owned(),
        reason: reason.trim().to_owned(),
    })
}

pub fn same_portal_prepare(a: &CreatePortalBinding, b: &CreatePortalBinding) -> bool {
    a.ticket_id == b.ticket_id
        && a.ticket_version == b.ticket_version
        && a.customer_name == b.customer_name
        && a.email == b.email
        && a.subject == b.subject
        && a.summary == b.summary
        && a.expires_at == b.expires_at
        && a.reason == b.reason
}

pub fn same_portal_decision(a: &PortalDecisionInput, b: &PortalDecisionInput) -> bool {
    match (a, b) {
        (
            PortalDecisionInput::Approve { reason: x, .. },
            PortalDecisionInput::Approve { reason: y, .. },
        )
        | (
            PortalDecisionInput::Reject { reason: x, .. },
            PortalDecisionInput::Reject { reason: y, .. },
        )
        | (
            PortalDecisionInput::Revoke { reason: x, .. },
            PortalDecisionInput::Revoke { reason: y, .. },
        ) => x == y,
        _ => false,
    }
}

pub fn same_portal_respond(a: &PortalRespond, b: &PortalRespond) -> bool {
    a.expected_binding_version == b.expected_binding_version
        && a.expected_response_version == b.expected_response_version
        && a.message == b.message
        && a.reason == b.reason
}

pub fn customer_portal_ready(workspace: &CustomerPortalWorkspace) -> bool {
    workspace.schema_available
}

pub fn customer_portal_row(item: &CustomerPortalItem) -> Row {
    let title = if item.subject.trim().is_empty() {
        item.id.clone()
    } else {
        item.subject.clone()
    };
    let state = if item.acknowledged_at.is_some() {
        "Acknowledged"
    } else if item.response.is_some() {
        "Response published"
    } else {
        "No response yet"
    };
    Row {
        id: item.id.clone(),
        title,
        sub: join_bits(&[&item.customer_name, state]),
        tag: format!("v{}", item.version),
    }
}

pub fn customer_portal_can_acknowledge(item: &CustomerPortalItem, now: Option<i64>) -> bool {
    let Some(now) = now else {
        return false;
    };
    item.version > 0
        && item.expires_at > now
        && item.acknowledged_at.is_none()
        && item
            .response
            .as_ref()
            .is_some_and(|response| response.version > 0 && !response.id.trim().is_empty())
}

pub fn build_portal_acknowledge(
    item: &CustomerPortalItem,
    note: &str,
) -> Result<PortalAcknowledge, String> {
    if item.response.is_none() {
        return Err("The Company has not published a response yet.".to_owned());
    }
    if item.acknowledged_at.is_some() {
        return Err("This response was already acknowledged.".to_owned());
    }
    if !customer_portal_can_acknowledge(item, now_ms()) {
        return Err(
            "This customer access is no longer available. Reload the page before trying again."
                .to_owned(),
        );
    }
    if !bounded_text(note, 0, 500) {
        return Err("Keep the note short.".to_owned());
    }
    let Some(response) = item.response.as_ref() else {
        return Err("The Company has not published a response yet.".to_owned());
    };
    Ok(PortalAcknowledge {
        expected_binding_version: item.version,
        response_id: response.id.clone(),
        response_version: response.version,
        note: note.trim().to_owned(),
    })
}

pub fn same_portal_acknowledge(a: &PortalAcknowledge, b: &PortalAcknowledge) -> bool {
    a.expected_binding_version == b.expected_binding_version
        && a.response_id == b.response_id
        && a.response_version == b.response_version
        && a.note == b.note
}

pub fn filter_customer_portal(
    items: &[CustomerPortalItem],
    query: &str,
) -> Vec<CustomerPortalItem> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return items.to_vec();
    }
    items
        .iter()
        .filter(|item| {
            let message = item.response.as_ref().map_or("", |response| response.message.as_str());
            item.subject.to_lowercase().contains(&query)
                || item.summary.to_lowercase().contains(&query)
                || item.customer_name.to_lowercase().contains(&query)
                || message.to_lowercase().contains(&query)
        })
        .cloned()
        .collect()
}

pub fn find_customer_portal_item<'a>(
    items: &'a [CustomerPortalItem],
    id: &str,
) -> Option<&'a CustomerPortalItem> {
    let want = id.trim();
    if want.is_empty() {
        return None;
    }
    items.iter().find(|item| item.id == want)
}

pub fn expiry_ms(value: &str) -> Option<i64> {
    let bytes = value.trim().as_bytes();
    if bytes.len() != 16 && bytes.len() != 19 {
        return None;
    }
    let digit = |index: usize| -> Option<i64> {
        let byte = *bytes.get(index)?;
        byte.is_ascii_digit().then_some(i64::from(byte - b'0'))
    };
    let pair = |index: usize| -> Option<i64> { Some(digit(index)? * 10 + digit(index + 1)?) };
    if bytes[4] != b'-' || bytes[7] != b'-' || bytes[10] != b'T' || bytes[13] != b':' {
        return None;
    }
    let year = digit(0)? * 1000 + digit(1)? * 100 + digit(2)? * 10 + digit(3)?;
    let month = pair(5)?;
    let day = pair(8)?;
    let hour = pair(11)?;
    let minute = pair(14)?;
    let second = if bytes.len() == 19 {
        if bytes[16] != b':' {
            return None;
        }
        pair(17)?
    } else {
        0
    };
    if !(1970..=9999).contains(&year)
        || !(1..=12).contains(&month)
        || day < 1
        || day > days_in_month(year, month)
        || hour > 23
        || minute > 59
        || second > 59
    {
        return None;
    }
    let days = days_from_civil(year, month, day);
    let ms = days
        .checked_mul(86_400_000)?
        .checked_add(hour.checked_mul(3_600_000)?)?
        .checked_add(minute.checked_mul(60_000)?)?
        .checked_add(second.checked_mul(1_000)?)?;
    (ms >= 1).then_some(ms)
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

fn days_from_civil(year_in: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year_in - 1 } else { year_in };
    let era = year.div_euclid(400);
    let yoe = year - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn expiry_label(ms: i64) -> String {
    if ms < 0 {
        return ms.to_string();
    }
    let days = ms.div_euclid(86_400_000);
    let rest = ms.rem_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} UTC",
        rest / 3_600_000,
        (rest % 3_600_000) / 60_000
    )
}

fn civil_from_days(days_in: i64) -> (i64, i64, i64) {
    let shifted = days_in + 719_468;
    let era = shifted.div_euclid(146_097);
    let doe = shifted - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (
        if month <= 2 { year + 1 } else { year },
        month,
        day,
    )
}

fn tile<T>(value: View<T>, of: impl Fn(&T) -> usize) -> (String, String) {
    match value {
        View::Wait => ("…".to_owned(), "Loading".to_owned()),
        View::Fail(error) => ("!".to_owned(), error_line(error)),
        View::Ready(page) => (of(page).to_string(), "In this workspace".to_owned()),
    }
}

fn head(title: &str, slug: &str) -> Element {
    rsx! {
        div { class: "sup-head",
            p { class: "sup-eyebrow", "Support · {slug}" }
            h1 { class: "sup-title", "{title}" }
        }
    }
}

fn fail_block(error: &SupportError, retry: Callback<()>) -> Element {
    if *error == SupportError::Unauthorized {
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

fn outcome_unknown_block() -> Element {
    rsx! {
        div { class: "sup-load-error", role: "alert",
            p { class: "sup-empty-title", "Outcome unknown" }
            p { class: "sup-muted", "This action may already have been recorded. Use Try again to resend the exact same request safely, or reload and check the record before sending changed details." }
        }
    }
}

fn ticket_detail(ticket: &Ticket) -> Element {
    if ticket.managed {
        rsx! {
            div { class: "sup-empty",
                p { class: "sup-empty-title", "Managed in Field Service" }
                p { class: "sup-muted", "This case is managed in Field Service. Continue its service order to change its state." }
            }
            dl { class: "sup-fields",
                div { class: "sup-field", dt { "Title" } dd { "{ticket.title}" } }
                div { class: "sup-field", dt { "Status" } dd { "{ticket.status}" } }
            }
        }
    } else {
        rsx! {
            dl { class: "sup-fields",
                div { class: "sup-field", dt { "Title" } dd { "{ticket.title}" } }
                div { class: "sup-field", dt { "Issue" } dd { "{ticket.issue}" } }
                div { class: "sup-field", dt { "Status" } dd { "{ticket.status}" } }
                div { class: "sup-field", dt { "Due" } dd { "{ticket.due_date}" } }
                div { class: "sup-field", dt { "Owner" } dd { "{owner_label(&ticket.owner_name, &ticket.owner_id)}" } }
                div { class: "sup-field", dt { "Customer" } dd { "{ticket.customer_name}" } }
                div { class: "sup-field", dt { "Order" } dd { "{ticket.order_number}" } }
                div { class: "sup-field", dt { "Resolution" } dd { "{ticket.resolution}" } }
                div { class: "sup-field", dt { "Source" } dd { "{ticket.source_kind}" } }
                div { class: "sup-field", dt { "Version" } dd { "{ticket.version}" } }
            }
        }
    }
}

fn ticket_contact_block(detail: &TicketDetail) -> Element {
    let rows = ticket_contact_rows(detail);
    if rows.is_empty() {
        return rsx! {};
    }
    rsx! {
        p { class: "sup-empty-title", "Customer contact" }
        p { class: "sup-muted", "Recorded customer contact used to confirm this case outcome." }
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

#[component]
fn TicketContextPanel(port: TicketPort, ticket_id: String, version: i64) -> Element {
    ticket_context_panel(port.0, ticket_id, version)
}

fn ticket_context_panel(port: Arc<dyn SupportPort>, ticket_id: String, version: i64) -> Element {
    let mut epoch = use_signal(|| (ticket_id.clone(), version));
    if *epoch.peek() != (ticket_id.clone(), version) {
        epoch.set((ticket_id.clone(), version));
    }
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
    }
    let load = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = epoch.read().clone();
        let done = p.ticket_context(&held.0).await;
        fresh(
            accept(Arc::ptr_eq(&live_port.peek(), &p), *epoch.peek() == held),
            done,
        )
        .await
    });
    let retry = Callback::new(move |_: ()| {
        let mut r = load;
        r.restart();
    });
    let got = load.read();
    rsx! {
        match view((*got).as_ref()) {
            View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
            View::Fail(error) => rsx! {
                p { class: "sup-empty-title", "Shared incidents and resolution-time target" }
                {fail_block(error, retry)}
            },
            View::Ready(None) => rsx! {},
            View::Ready(Some(context)) => {
                let (rows, clock_line) = ticket_context_rows(context);
                rsx! {
                    if !rows.is_empty() {
                        p { class: "sup-empty-title", "Shared incidents" }
                        div { class: "sup-rows",
                            for row in rows.clone() {
                                div {
                                    key: "{row.id}",
                                    class: "sup-row",
                                    span {
                                        span { class: "sup-row-title", "{row.title}" }
                                        span { class: "sup-row-sub", "{row.sub}" }
                                    }
                                }
                            }
                        }
                    }
                    if let Some(line) = &clock_line {
                        p { class: "sup-empty-title", "Resolution-time target" }
                        p { class: "sup-muted", "{line}" }
                        p { class: "sup-muted", "The approved policy snapshot remains attached to this case." }
                    }
                }
            }
        }
    }
}

#[component]
fn TicketHistoryPanel(port: TicketPort, ticket_id: String, version: i64) -> Element {
    ticket_history_panel(port.0, ticket_id, version)
}

fn ticket_history_panel(port: Arc<dyn SupportPort>, ticket_id: String, version: i64) -> Element {
    let mut epoch = use_signal(|| (ticket_id.clone(), version));
    if *epoch.peek() != (ticket_id.clone(), version) {
        epoch.set((ticket_id.clone(), version));
    }
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
    }
    let load = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = epoch.read().clone();
        let done = p.ticket_history(&held.0).await;
        fresh(
            accept(Arc::ptr_eq(&live_port.peek(), &p), *epoch.peek() == held),
            done,
        )
        .await
    });
    let retry = Callback::new(move |_: ()| {
        let mut r = load;
        r.restart();
    });
    let got = load.read();
    let rows: Vec<Row> = match view((*got).as_ref()) {
        View::Ready(events) => events.iter().map(ticket_event_row).collect(),
        _ => Vec::new(),
    };
    rsx! {
        p { class: "sup-empty-title", "Ticket history" }
        match view((*got).as_ref()) {
            View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
            View::Fail(error) => fail_block(error, retry),
            View::Ready(_) if rows.is_empty() => rsx! {
                p { class: "sup-muted", "No recorded events yet." }
            },
            View::Ready(_) => rsx! {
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
            },
        }
    }
}

#[component]
fn TicketSourcePanel(port: TicketPort, ticket_id: String, version: i64) -> Element {
    ticket_source_panel(port.0, ticket_id, version)
}

fn ticket_source_panel(port: Arc<dyn SupportPort>, ticket_id: String, version: i64) -> Element {
    let mut epoch = use_signal(|| (ticket_id.clone(), version));
    if *epoch.peek() != (ticket_id.clone(), version) {
        epoch.set((ticket_id.clone(), version));
    }
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
    }
    let load = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = epoch.read().clone();
        let done = p.ticket_source_link(&held.0).await;
        fresh(
            accept(Arc::ptr_eq(&live_port.peek(), &p), *epoch.peek() == held),
            done,
        )
        .await
    });
    let retry = Callback::new(move |_: ()| {
        let mut r = load;
        r.restart();
    });
    let got = load.read();
    rsx! {
        match view((*got).as_ref()) {
            View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
            View::Fail(error) => rsx! {
                p { class: "sup-empty-title", "Linked source record" }
                {fail_block(error, retry)}
            },
            View::Ready(None) => rsx! {},
            View::Ready(Some(link)) => {
                let row = source_link_row(link);
                rsx! {
                    p { class: "sup-empty-title", "Linked source record" }
                    div { class: "sup-rows",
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
            },
        }
    }
}

#[component]
fn IncidentHistoryPanel(port: TicketPort, incident_id: String, version: i64) -> Element {
    incident_history_panel(port.0, incident_id, version)
}

fn incident_history_panel(port: Arc<dyn SupportPort>, incident_id: String, version: i64) -> Element {
    let mut epoch = use_signal(|| (incident_id.clone(), version));
    if *epoch.peek() != (incident_id.clone(), version) {
        epoch.set((incident_id.clone(), version));
    }
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
    }
    let load = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = epoch.read().clone();
        let done = p.incident_history(&held.0).await;
        fresh(
            accept(Arc::ptr_eq(&live_port.peek(), &p), *epoch.peek() == held),
            done,
        )
        .await
    });
    let retry = Callback::new(move |_: ()| {
        let mut r = load;
        r.restart();
    });
    let got = load.read();
    let rows: Vec<Row> = match view((*got).as_ref()) {
        View::Ready(events) => events.iter().map(incident_event_row).collect(),
        _ => Vec::new(),
    };
    rsx! {
        p { class: "sup-empty-title", "Incident history" }
        match view((*got).as_ref()) {
            View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
            View::Fail(error) => fail_block(error, retry),
            View::Ready(_) if rows.is_empty() => rsx! {
                p { class: "sup-muted", "No recorded events yet." }
            },
            View::Ready(_) => rsx! {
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
            },
        }
    }
}

#[derive(Clone)]
struct TicketPort(Arc<dyn SupportPort>);

impl PartialEq for TicketPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
fn TicketDetailBlock(
    port: TicketPort,
    detail: TicketDetail,
    holding_slug: String,
    on_refresh: Callback<()>,
) -> Element {
    rsx! {
        {ticket_detail(&detail.ticket)}
        TicketContextPanel {
            port: port.clone(),
            ticket_id: detail.ticket.id.clone(),
            version: detail.ticket.version,
        }
        TicketHistoryPanel {
            port: port.clone(),
            ticket_id: detail.ticket.id.clone(),
            version: detail.ticket.version,
        }
        if matches!(
            detail.ticket.source_kind.as_str(),
            "pos_sale" | "pms_record" | "asset"
        ) {
            TicketSourcePanel {
                port: port.clone(),
                ticket_id: detail.ticket.id.clone(),
                version: detail.ticket.version,
            }
        }
        {ticket_contact_block(&detail)}
        EvidencePanel {
            port: port.clone(),
            detail: detail.clone(),
            on_refresh: on_refresh.clone(),
        }
        PortalPanel {
            port: port.clone(),
            detail: detail.clone(),
            holding_slug: holding_slug.clone(),
            on_refresh: on_refresh.clone(),
        }
        SlaAttachPanel {
            port: port.clone(),
            detail: detail.clone(),
            on_refresh: on_refresh.clone(),
        }
        TicketActionPanel {
            port: port,
            detail: detail,
            on_refresh: on_refresh,
        }
    }
}

#[component]
fn TicketActionPanel(
    port: TicketPort,
    detail: TicketDetail,
    on_refresh: Callback<()>,
) -> Element {
    ticket_action_panel(port.0, detail, on_refresh)
}

fn ticket_action_panel(
    port: Arc<dyn SupportPort>,
    detail: TicketDetail,
    on_refresh: Callback<()>,
) -> Element {
    let mut picked = use_signal(|| None::<String>);
    let mut reason = use_signal(String::new);
    let owner_start = detail.ticket.owner_id.clone();
    let mut owner = use_signal(move || owner_start);
    let due_start = detail.ticket.due_date.clone();
    let mut due = use_signal(move || due_start);
    let title_start = detail.ticket.title.clone();
    let mut title = use_signal(move || title_start);
    let issue_start = detail.ticket.issue.clone();
    let mut issue = use_signal(move || issue_start);
    let mut note = use_signal(String::new);
    let mut intent = use_signal(|| None::<TicketChangeInput>);
    let mut held_port = use_signal(|| None::<Arc<dyn SupportPort>>);
    let mut validation = use_signal(|| None::<String>);
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
    }
    let ticket_id = detail.ticket.id.clone();
    let submit = use_resource(move || {
        let ticket_id = ticket_id.clone();
        async move {
            let p = live_port.peek().clone();
            let ticket_id = ticket_id.clone();
            let held_change = intent.peek().clone();
            match held_change {
                Some(change) => {
                    let done = p.change_ticket(&ticket_id, &change).await.map(Some);
                    fresh(Arc::ptr_eq(&live_port.peek(), &p), done).await
                }
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let pending_now =
        mutation_in_flight(intent.read().is_some(), receipt.is_some() || submit_error.is_some());
    let actions = ticket_actions(&detail);
    let held_same_port = held_port_same(&held_port.read().clone(), &live_port.peek());
    let picked_now = picked.read().clone();
    let owner_now = owner.read().clone();
    let due_now = due.read().clone();
    let title_now = title.read().clone();
    let issue_now = issue.read().clone();
    let note_now = note.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let receipt_done = receipt.clone();
    let refresh_for_retry = on_refresh.clone();
    let held_uncertain = matches!(&submit_error, Some(SupportError::Unavailable(_)));
    let retry_submit = Callback::new(move |_: ()| {
        validation.set(None);
        if held_retry_ok(held_uncertain, held_same_port) {
            let mut s = submit;
            s.restart();
        } else {
            intent.set(None);
            held_port.set(None);
            let mut s = submit;
            s.restart();
            refresh_for_retry.call(());
        }
    });
    let owner_conflict = submit_error
        .as_ref()
        .zip(intent.read().clone())
        .is_some_and(|(error, change)| ticket_owner_conflict(error, &change));
    let queue_conflict = submit_error
        .as_ref()
        .zip(intent.read().clone())
        .is_some_and(|(error, change)| ticket_resolve_reopen_conflict(error, &change));
    let conflict_refresh = on_refresh.clone();
    let detail_for_submit = detail.clone();
    let receipt_owner = match intent.read().clone() {
        Some(TicketChangeInput::Reassign {
            owner_id, due_date, ..
        }) => {
            let label = detail
                .recipients
                .iter()
                .find(|person| person.id == owner_id.trim())
                .map(|person| owner_label(&person.name, &person.id))
                .unwrap_or_else(|| owner_id.trim().to_owned());
            Some(format!("New owner: {label} · Follow-up due: {due_date}"))
        }
        _ => None,
    };
    rsx! {
        div { class: "sup-actions", aria_label: "Ticket actions",
            p { class: "sup-empty-title", "Ticket actions" }
            if actions.is_empty() {
                p { class: "sup-muted", role: "status", "No further actions are available for this ticket." }
            } else {
                div { class: "sup-rows",
                    for act in actions.clone() {
                        button {
                            key: "{act.action}",
                            type: "button",
                            class: if picked_now.as_ref() == Some(&act.action) {
                                "sup-action sup-action-active"
                            } else {
                                "sup-action"
                            },
                            aria_pressed: if picked_now.as_ref() == Some(&act.action) { "true" } else { "false" },
                            disabled: !act.ready,
                            onclick: move |_| {
                                picked.set(Some(act.action.clone()));
                                validation.set(None);
                            },
                            span {
                                span { class: "sup-row-title", "{act.label}" }
                                span { class: "sup-row-sub", "Moves to {act.target}" }
                            }
                            if !act.ready && !act.blocked.is_empty() {
                                span { class: "sup-action-note", "{act.blocked}" }
                            }
                        }
                    }
                }
                if picked_now.as_deref() == Some("triage") || picked_now.as_deref() == Some("reassign") {
                    label { class: "sup-form-label", for: "sup-act-owner",
                        "Eligible support colleague"
                        select {
                            id: "sup-act-owner",
                            class: "sup-input",
                            value: "{owner_now}",
                            onchange: move |event| owner.set(event.value()),
                            option { value: "", "Choose colleague" }
                            for person in detail.recipients.clone() {
                                option { key: "{person.id}", value: "{person.id}", "{person.name}" }
                            }
                        }
                    }
                    label { class: "sup-form-label", for: "sup-act-due",
                        "Follow-up due"
                        input {
                            id: "sup-act-due",
                            class: "sup-input",
                            type: "date",
                            value: "{due_now}",
                            oninput: move |event| due.set(event.value()),
                        }
                    }
                }
                if picked_now.as_deref() == Some("edit-report") {
                    label { class: "sup-form-label", for: "sup-act-title",
                        "Issue title"
                        input {
                            id: "sup-act-title",
                            class: "sup-input",
                            value: "{title_now}",
                            oninput: move |event| title.set(event.value()),
                        }
                    }
                    label { class: "sup-form-label", for: "sup-act-issue",
                        "What happened?"
                        input {
                            id: "sup-act-issue",
                            class: "sup-input",
                            value: "{issue_now}",
                            oninput: move |event| issue.set(event.value()),
                        }
                    }
                }
                if picked_now.as_deref() == Some("confirm") {
                    label { class: "sup-form-label", for: "sup-act-note",
                        "Customer contact evidence"
                        select {
                            id: "sup-act-note",
                            class: "sup-input",
                            value: "{note_now}",
                            onchange: move |event| note.set(event.value()),
                            option { value: "", "Choose contact evidence" }
                            for item in detail.notes.clone() {
                                option {
                                    key: "{item.id}",
                                    value: "{item.id}",
                                    "{item.channel} · {expiry_label(item.occurred_at)} · v{item.version}"
                                }
                            }
                        }
                    }
                }
                label { class: "sup-form-label", for: "sup-act-reason",
                    "Evidence and reason"
                    input {
                        id: "sup-act-reason",
                        class: "sup-input",
                        value: "{reason_now}",
                        oninput: move |event| reason.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "sup-error", role: "alert", "{message}" }
                }
                if held_uncertain {
                    {outcome_unknown_block()}
                }
                if let Some(error) = &submit_error {
                    if owner_conflict || queue_conflict {
                        div { class: "sup-load-error",
                            p { class: "sup-error", role: "alert", "{error_line(error)}" }
                            button {
                                class: "sup-btn sup-btn-ghost",
                                type: "button",
                                onclick: move |_| {
                                    intent.set(None);
                                    picked.set(None);
                                    owner.set(String::new());
                                    due.set(String::new());
                                    held_port.set(None);
                                    reason.set(String::new());
                                    validation.set(None);
                                    let mut s = submit;
                                    s.restart();
                                    conflict_refresh.call(());
                                },
                                "Reload record"
                            }
                        }
                    } else {
                        {fail_block(error, retry_submit)}
                    }
                }
                if let Some(done) = &receipt_done {
                    div { class: "sup-done", role: "status",
                        p { class: "sup-empty-title", "Change recorded" }
                        p { class: "sup-muted", "New status: {done.status} (ticket version {done.version})." }
                        if let Some(line) = &receipt_owner {
                            p { class: "sup-muted", "{line}" }
                        }
                        button {
                            class: "sup-btn sup-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                intent.set(None);
                                picked.set(None);
                                reason.set(String::new());
                                validation.set(None);
                                let mut s = submit;
                                s.restart();
                                on_refresh.call(());
                            },
                            "Reload record"
                        }
                    }
                } else {
                    button {
                        class: "sup-btn",
                        type: "button",
                        disabled: submitting || owner_conflict || queue_conflict,
                        onclick: move |_| {
                            if pending_now || owner_conflict || queue_conflict {
                                return;
                            }
                            let action_now = picked.read().clone();
                            match build_ticket_change(
                                &detail_for_submit,
                                action_now.as_deref().unwrap_or(""),
                                &reason.read(),
                                &owner.read(),
                                &due.read(),
                                &title.read(),
                                &issue.read(),
                                &note.read(),
                            ) {
                                Ok(change) => {
                                    validation.set(None);
                                    let held = intent.read().clone();
                                    match held {
                                        Some(prev)
                                            if held_uncertain
                                                && held_same_port
                                                && same_ticket_change(&change, &prev) =>
                                        {
                                            intent.set(Some(prev));
                                        }
                                        Some(_)
                                            if uncertain_port_changed(
                                                held_uncertain,
                                                held_same_port,
                                            ) =>
                                        {
                                            validation.set(Some(EDIT_AFTER_UNCERTAIN.to_owned()));
                                            return;
                                        }
                                        Some(prev)
                                            if held_uncertain
                                                && held_same_port
                                                && !same_ticket_change(&change, &prev) =>
                                        {
                                            validation.set(Some(EDIT_AFTER_UNCERTAIN.to_owned()));
                                            return;
                                        }
                                        _ => intent.set(Some(change)),
                                    }
                                    held_port.set(Some(live_port.read().clone()));
                                    let mut s = submit;
                                    s.restart();
                                }
                                Err(message) => validation.set(Some(message)),
                            }
                        },
                        "Record change"
                    }
                }
            }
        }
    }
}

fn incident_detail(incident: &Incident) -> Element {
    rsx! {
        dl { class: "sup-fields",
            div { class: "sup-field", dt { "Title" } dd { "{incident.title}" } }
            div { class: "sup-field", dt { "Impact" } dd { "{incident.impact}" } }
            div { class: "sup-field", dt { "Severity" } dd { "{incident.severity}" } }
            div { class: "sup-field", dt { "Status" } dd { "{incident.status}" } }
            div { class: "sup-field", dt { "Due" } dd { "{incident.due_date}" } }
            div { class: "sup-field", dt { "Owner" } dd { "{incident.owner_id}" } }
            div { class: "sup-field", dt { "Version" } dd { "{incident.version}" } }
        }
    }
}

fn incident_extra(detail: &IncidentDetail) -> Element {
    let has_mitigation = !detail.root_cause.trim().is_empty()
        || !detail.mitigation.trim().is_empty()
        || !detail.mitigated_by.trim().is_empty();
    rsx! {
        if has_mitigation {
            dl { class: "sup-fields",
                if !detail.root_cause.trim().is_empty() {
                    div { class: "sup-field", dt { "Root cause" } dd { "{detail.root_cause}" } }
                }
                if !detail.mitigation.trim().is_empty() {
                    div { class: "sup-field", dt { "Mitigation" } dd { "{detail.mitigation}" } }
                }
                if !detail.mitigated_by.trim().is_empty() {
                    div { class: "sup-field", dt { "Mitigated by" } dd { "{detail.mitigated_by}" } }
                }
            }
        }
        p { class: "sup-empty-title", "Linked customer cases" }
        p { class: "sup-muted", "Confirming this incident does not close these cases or stop their clocks." }
        if detail.links.is_empty() {
            p { class: "sup-muted", "No linked cases are recorded." }
        } else {
            div { class: "sup-rows",
                for link in detail.links.clone() {
                    div {
                        key: "{link.id}",
                        class: "sup-row",
                        span {
                            span { class: "sup-row-title", "{link.title}" }
                            span { class: "sup-row-sub", "{link.status}" }
                        }
                        span { class: "sup-row-tag", "v{link.version}" }
                    }
                }
            }
        }
    }
}

#[component]
fn IncidentDetailBlock(
    port: TicketPort,
    detail: IncidentDetail,
    on_refresh: Callback<()>,
) -> Element {
    rsx! {
        {incident_detail(&detail.incident)}
        {incident_extra(&detail)}
        IncidentHistoryPanel {
            port: port.clone(),
            incident_id: detail.incident.id.clone(),
            version: detail.incident.version,
        }
        IncidentActionPanel {
            port: port,
            detail: detail,
            on_refresh: on_refresh,
        }
    }
}

#[component]
fn IncidentActionPanel(
    port: TicketPort,
    detail: IncidentDetail,
    on_refresh: Callback<()>,
) -> Element {
    incident_action_panel(port.0, detail, on_refresh)
}

fn incident_action_panel(
    port: Arc<dyn SupportPort>,
    detail: IncidentDetail,
    on_refresh: Callback<()>,
) -> Element {
    let mut picked = use_signal(|| None::<String>);
    let mut reason = use_signal(String::new);
    let owner_start = detail.incident.owner_id.clone();
    let mut owner = use_signal(move || owner_start);
    let due_start = detail.incident.due_date.clone();
    let mut due = use_signal(move || due_start);
    let mut root_cause = use_signal(String::new);
    let mut mitigation = use_signal(String::new);
    let mut ticket = use_signal(String::new);
    let mut intent = use_signal(|| None::<IncidentChangeInput>);
    let mut held_port = use_signal(|| None::<Arc<dyn SupportPort>>);
    let mut validation = use_signal(|| None::<String>);
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
    }
    let incident_id = detail.incident.id.clone();
    let submit = use_resource(move || {
        let incident_id = incident_id.clone();
        async move {
            let p = live_port.peek().clone();
            let incident_id = incident_id.clone();
            let held_change = intent.peek().clone();
            match held_change {
                Some(change) => {
                    let done = p.change_incident(&incident_id, &change).await.map(Some);
                    fresh(Arc::ptr_eq(&live_port.peek(), &p), done).await
                }
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let pending_now =
        mutation_in_flight(intent.read().is_some(), receipt.is_some() || submit_error.is_some());
    let held_same_port = held_port_same(&held_port.read().clone(), &live_port.peek());
    let actions = incident_actions(&detail);
    let picked_now = picked.read().clone();
    let owner_now = owner.read().clone();
    let due_now = due.read().clone();
    let root_now = root_cause.read().clone();
    let mitigation_now = mitigation.read().clone();
    let ticket_now = ticket.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let receipt_done = receipt.clone();
    let refresh_for_retry = on_refresh.clone();
    let held_uncertain = matches!(&submit_error, Some(SupportError::Unavailable(_)));
    let retry_submit = Callback::new(move |_: ()| {
        validation.set(None);
        if held_retry_ok(held_uncertain, held_same_port) {
            let mut s = submit;
            s.restart();
        } else {
            intent.set(None);
            held_port.set(None);
            let mut s = submit;
            s.restart();
            refresh_for_retry.call(());
        }
    });
    let reassign_conflict = submit_error
        .as_ref()
        .zip(intent.read().clone())
        .is_some_and(|(error, change)| incident_reassign_conflict(error, &change));
    let conflict_refresh = on_refresh.clone();
    let detail_for_submit = detail.clone();
    rsx! {
        div { class: "sup-actions", aria_label: "Incident actions",
            p { class: "sup-empty-title", "Incident actions" }
            if actions.is_empty() {
                p { class: "sup-muted", role: "status", "No further actions are available for this incident." }
            } else {
                div { class: "sup-rows",
                    for act in actions.clone() {
                        button {
                            key: "{act.action}",
                            type: "button",
                            class: if picked_now.as_ref() == Some(&act.action) {
                                "sup-action sup-action-active"
                            } else {
                                "sup-action"
                            },
                            aria_pressed: if picked_now.as_ref() == Some(&act.action) { "true" } else { "false" },
                            disabled: !act.ready,
                            onclick: move |_| {
                                picked.set(Some(act.action.clone()));
                                validation.set(None);
                            },
                            span {
                                span { class: "sup-row-title", "{act.label}" }
                                span { class: "sup-row-sub", "Moves to {act.target}" }
                            }
                            if !act.ready && !act.blocked.is_empty() {
                                span { class: "sup-action-note", "{act.blocked}" }
                            }
                        }
                    }
                }
                if picked_now.as_deref() == Some("reassign") {
                    label { class: "sup-form-label", for: "sup-inc-owner",
                        "Incident owner"
                        select {
                            id: "sup-inc-owner",
                            class: "sup-input",
                            value: "{owner_now}",
                            onchange: move |event| owner.set(event.value()),
                            option { value: "", "Choose eligible owner" }
                            for person in detail.recipients.clone() {
                                option { key: "{person.id}", value: "{person.id}", "{person.name}" }
                            }
                        }
                    }
                    label { class: "sup-form-label", for: "sup-inc-due",
                        "Next update due"
                        input {
                            id: "sup-inc-due",
                            class: "sup-input",
                            type: "date",
                            value: "{due_now}",
                            oninput: move |event| due.set(event.value()),
                        }
                    }
                }
                if picked_now.as_deref() == Some("mitigate") {
                    label { class: "sup-form-label", for: "sup-inc-root",
                        "Root cause"
                        input {
                            id: "sup-inc-root",
                            class: "sup-input",
                            value: "{root_now}",
                            oninput: move |event| root_cause.set(event.value()),
                        }
                    }
                    label { class: "sup-form-label", for: "sup-inc-mitigation",
                        "Mitigation evidence"
                        input {
                            id: "sup-inc-mitigation",
                            class: "sup-input",
                            value: "{mitigation_now}",
                            oninput: move |event| mitigation.set(event.value()),
                        }
                    }
                }
                if picked_now.as_deref() == Some("link") {
                    label { class: "sup-form-label", for: "sup-inc-link",
                        "Customer case in the same scope"
                        select {
                            id: "sup-inc-link",
                            class: "sup-input",
                            value: "{ticket_now}",
                            onchange: move |event| ticket.set(event.value()),
                            option { value: "", "Choose customer case" }
                            for item in detail.candidates.clone() {
                                option { key: "{item.id}", value: "{item.id}", "{item.title} · v{item.version}" }
                            }
                        }
                    }
                }
                if picked_now.as_deref() == Some("unlink") {
                    label { class: "sup-form-label", for: "sup-inc-unlink",
                        "Case to unlink"
                        select {
                            id: "sup-inc-unlink",
                            class: "sup-input",
                            value: "{ticket_now}",
                            onchange: move |event| ticket.set(event.value()),
                            option { value: "", "Choose linked case" }
                            for item in detail.links.clone() {
                                option { key: "{item.id}", value: "{item.id}", "{item.title}" }
                            }
                        }
                    }
                }
                label { class: "sup-form-label", for: "sup-inc-reason",
                    "Evidence and reason"
                    input {
                        id: "sup-inc-reason",
                        class: "sup-input",
                        value: "{reason_now}",
                        oninput: move |event| reason.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "sup-error", role: "alert", "{message}" }
                }
                if held_uncertain {
                    {outcome_unknown_block()}
                }
                if let Some(error) = &submit_error {
                    if reassign_conflict {
                        div { class: "sup-load-error",
                            p { class: "sup-error", role: "alert", "{error_line(error)}" }
                            button {
                                class: "sup-btn sup-btn-ghost",
                                type: "button",
                                onclick: move |_| {
                                    intent.set(None);
                                    picked.set(None);
                                    owner.set(String::new());
                                    due.set(String::new());
                                    held_port.set(None);
                                    reason.set(String::new());
                                    validation.set(None);
                                    let mut s = submit;
                                    s.restart();
                                    conflict_refresh.call(());
                                },
                                "Reload record"
                            }
                        }
                    } else {
                        {fail_block(error, retry_submit)}
                    }
                }
                if let Some(done) = &receipt_done {
                    div { class: "sup-done", role: "status",
                        p { class: "sup-empty-title", "Change recorded" }
                        p { class: "sup-muted", "New status: {done.status} (incident version {done.version})." }
                        button {
                            class: "sup-btn sup-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                intent.set(None);
                                picked.set(None);
                                reason.set(String::new());
                                validation.set(None);
                                let mut s = submit;
                                s.restart();
                                on_refresh.call(());
                            },
                            "Reload record"
                        }
                    }
                } else {
                    button {
                        class: "sup-btn",
                        type: "button",
                        disabled: submitting || reassign_conflict,
                        onclick: move |_| {
                            if pending_now || reassign_conflict {
                                return;
                            }
                            let action_now = picked.read().clone();
                            match build_incident_change(
                                &detail_for_submit,
                                action_now.as_deref().unwrap_or(""),
                                &reason.read(),
                                &owner.read(),
                                &due.read(),
                                &root_cause.read(),
                                &mitigation.read(),
                                &ticket.read(),
                            ) {
                                Ok(change) => {
                                    validation.set(None);
                                    let held = intent.read().clone();
                                    match held {
                                        Some(prev)
                                            if held_uncertain
                                                && held_same_port
                                                && same_incident_change(&change, &prev) =>
                                        {
                                            intent.set(Some(prev));
                                        }
                                        Some(_)
                                            if uncertain_port_changed(
                                                held_uncertain,
                                                held_same_port,
                                            ) =>
                                        {
                                            validation.set(Some(EDIT_AFTER_UNCERTAIN.to_owned()));
                                            return;
                                        }
                                        Some(prev)
                                            if held_uncertain
                                                && held_same_port
                                                && !same_incident_change(&change, &prev) =>
                                        {
                                            validation.set(Some(EDIT_AFTER_UNCERTAIN.to_owned()));
                                            return;
                                        }
                                        _ => intent.set(Some(change)),
                                    }
                                    held_port.set(Some(live_port.read().clone()));
                                    let mut s = submit;
                                    s.restart();
                                }
                                Err(message) => validation.set(Some(message)),
                            }
                        },
                        "Record change"
                    }
                }
            }
        }
    }
}

fn session_fields(session: &SupportSession) -> Element {
    let case_title = if session.title.trim().is_empty() {
        session.ticket_id.as_str()
    } else {
        session.title.as_str()
    };
    let who = owner_label(&session.requested_for_name, &session.requested_for);
    let expires = expiry_label(session.expires_at);
    rsx! {
        dl { class: "sup-fields",
            div { class: "sup-field", dt { "Case" } dd { "{case_title}" } }
            div { class: "sup-field", dt { "Order" } dd { "{session.order_number}" } }
            div { class: "sup-field", dt { "Customer" } dd { "{session.customer_name}" } }
            div { class: "sup-field", dt { "Requested for" } dd { "{who}" } }
            div { class: "sup-field", dt { "Status" } dd { "{session.effective_status}" } }
            div { class: "sup-field", dt { "Business reason" } dd { "{session.reason}" } }
            div { class: "sup-field", dt { "Expires" } dd { "{expires}" } }
            div { class: "sup-field", dt { "Created by" } dd { "{session.created_by}" } }
            div { class: "sup-field", dt { "Reviewed by" } dd { "{session.reviewed_by}" } }
            div { class: "sup-field", dt { "Version" } dd { "{session.version}" } }
        }
    }
}

fn session_extra(detail: &SessionDetail) -> Element {
    let rows: Vec<Row> = detail
        .capabilities
        .iter()
        .map(session_capability_row)
        .collect();
    rsx! {
        p { class: "sup-empty-title", "Capabilities" }
        if rows.is_empty() {
            p { class: "sup-muted", "No capabilities have been issued." }
        } else {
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

fn session_review_rows(review: &SessionReview, detail: &SessionDetail) -> (Vec<Row>, Vec<Row>) {
    let history = if review.history.is_empty() {
        detail.history.iter().map(session_history_row).collect()
    } else {
        review.history.iter().map(session_review_event_row).collect()
    };
    let capability_history = review
        .capability_history
        .iter()
        .map(|event| session_capability_event_row(event, &detail.capabilities))
        .collect();
    (history, capability_history)
}

fn session_review_fallback(detail: &SessionDetail) -> Vec<Row> {
    detail.history.iter().map(session_history_row).collect()
}

fn session_review_block(
    history: &[Row],
    capability_history: &[Row],
    failed: Option<&SupportError>,
    retry: Callback<()>,
) -> Element {
    rsx! {
        p { class: "sup-empty-title", "Session history" }
        if history.is_empty() {
            p { class: "sup-muted", "No recorded events yet." }
        } else {
            div { class: "sup-rows",
                for row in history {
                    div {
                        key: "{row.id}-{row.tag}",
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
        if let Some(error) = failed {
            {fail_block(error, retry)}
        }
        if !capability_history.is_empty() {
            p { class: "sup-empty-title", "Capability history" }
            div { class: "sup-rows",
                for row in capability_history {
                    div {
                        key: "{row.id}-{row.tag}",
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

#[component]
fn SessionReviewPanel(port: TicketPort, detail: SessionDetail) -> Element {
    session_review_panel(port.0, detail)
}

fn session_review_panel(port: Arc<dyn SupportPort>, detail: SessionDetail) -> Element {
    let version = detail.session.version;
    let mut epoch = use_signal(|| (detail.session.id.clone(), version));
    if *epoch.peek() != (detail.session.id.clone(), version) {
        epoch.set((detail.session.id.clone(), version));
    }
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
    }
    let load = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = epoch.read().clone();
        let done = p.get_session_review(&held.0).await;
        fresh(
            accept(Arc::ptr_eq(&live_port.peek(), &p), *epoch.peek() == held),
            done,
        )
        .await
    });
    let retry = Callback::new(move |_: ()| {
        let mut r = load;
        r.restart();
    });
    let got = load.read();
    match view((*got).as_ref()) {
        View::Wait => session_review_block(
            &session_review_fallback(&detail),
            &[],
            None,
            retry,
        ),
        View::Fail(error) => session_review_block(
            &session_review_fallback(&detail),
            &[],
            Some(error),
            retry,
        ),
        View::Ready(None) => session_review_block(
            &session_review_fallback(&detail),
            &[],
            None,
            retry,
        ),
        View::Ready(Some(review)) => {
            let (history, capability_history) = session_review_rows(review, &detail);
            session_review_block(&history, &capability_history, None, retry)
        }
    }
}

fn session_context_block(context: &SessionContext) -> Element {
    let (fields, evidence) = session_context_rows(context);
    rsx! {
        p { class: "sup-empty-title", "Session context" }
        p { class: "sup-muted", "Order and evidence metadata shared with this approved session. Access ends when the session expires or its capability is revoked." }
        div { class: "sup-rows",
            for row in fields {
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
        if evidence.is_empty() {
            p { class: "sup-muted", "No evidence metadata is shared with this session." }
        } else {
            p { class: "sup-empty-title", "Evidence metadata" }
            div { class: "sup-rows",
                for row in evidence {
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

#[component]
fn SessionContextPanel(port: TicketPort, detail: SessionDetail) -> Element {
    session_context_panel(port.0, detail)
}

fn session_context_panel(port: Arc<dyn SupportPort>, detail: SessionDetail) -> Element {
    let version = detail.session.version;
    let mut epoch = use_signal(|| (detail.session.id.clone(), version));
    if *epoch.peek() != (detail.session.id.clone(), version) {
        epoch.set((detail.session.id.clone(), version));
    }
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
    }
    let load = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = epoch.read().clone();
        let done = p.get_session_context(&held.0).await;
        fresh(
            accept(Arc::ptr_eq(&live_port.peek(), &p), *epoch.peek() == held),
            done,
        )
        .await
    });
    let got = load.read();
    match view((*got).as_ref()) {
        View::Ready(Some(context)) => session_context_block(context),
        _ => rsx! {},
    }
}

#[component]
fn SessionDetailBlock(
    port: TicketPort,
    detail: SessionDetail,
    on_refresh: Callback<()>,
) -> Element {
    rsx! {
        {session_fields(&detail.session)}
        {session_extra(&detail)}
        SessionReviewPanel {
            port: port.clone(),
            detail: detail.clone(),
        }
        SessionContextPanel {
            port: port.clone(),
            detail: detail.clone(),
        }
        SessionActionPanel {
            port: port,
            detail: detail,
            on_refresh: on_refresh,
        }
    }
}

#[component]
fn SessionActionPanel(
    port: TicketPort,
    detail: SessionDetail,
    on_refresh: Callback<()>,
) -> Element {
    session_action_panel(port.0, detail, on_refresh)
}

fn session_action_panel(
    port: Arc<dyn SupportPort>,
    detail: SessionDetail,
    on_refresh: Callback<()>,
) -> Element {
    let mut picked = use_signal(|| None::<String>);
    let mut reason = use_signal(String::new);
    let mut code = use_signal(|| "customer_order_context".to_owned());
    let mut capability = use_signal(String::new);
    let mut intent = use_signal(|| None::<SessionChangeInput>);
    let mut held_port = use_signal(|| None::<Arc<dyn SupportPort>>);
    let mut key = use_signal(String::new);
    let mut seq = use_signal(|| 0u64);
    let mut validation = use_signal(|| None::<String>);
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
    }
    let session_id = detail.session.id.clone();
    let submit = use_resource(move || {
        let session_id = session_id.clone();
        async move {
            let p = live_port.peek().clone();
            let session_id = session_id.clone();
            let held_change = intent.peek().clone();
            match held_change {
                Some(change) => {
                    let held = key.peek().clone();
                    let done = p
                        .change_session_with_key(&session_id, &change, &held)
                        .await
                        .map(Some);
                    fresh(Arc::ptr_eq(&live_port.peek(), &p), done).await
                }
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let pending_now =
        mutation_in_flight(intent.read().is_some(), receipt.is_some() || submit_error.is_some());
    let held_same_port = held_port_same(&held_port.read().clone(), &live_port.peek());
    let actions = session_actions(&detail);
    let picked_now = picked.read().clone();
    let code_now = code.read().clone();
    let capability_now = capability.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let receipt_done = receipt.clone();
    let refresh_for_retry = on_refresh.clone();
    let held_uncertain = matches!(&submit_error, Some(SupportError::Unavailable(_)));
    let retry_submit = Callback::new(move |_: ()| {
        validation.set(None);
        if held_retry_ok(held_uncertain, held_same_port) {
            let mut s = submit;
            s.restart();
        } else {
            intent.set(None);
            held_port.set(None);
            key.set(String::new());
            let mut s = submit;
            s.restart();
            refresh_for_retry.call(());
        }
    });
    let detail_for_submit = detail.clone();
    let active_options: Vec<(String, String)> = detail
        .capabilities
        .iter()
        .filter(|item| item.status == "active")
        .map(|item| {
            (
                item.id.clone(),
                format!("{} · v{}", item.code, item.version),
            )
        })
        .collect();
    rsx! {
        div { class: "sup-actions", aria_label: "Session actions",
            p { class: "sup-empty-title", "Session actions" }
            if actions.is_empty() {
                p { class: "sup-muted", role: "status", "No further actions are available for this session." }
            } else {
                div { class: "sup-rows",
                    for act in actions.clone() {
                        button {
                            key: "{act.action}",
                            type: "button",
                            class: if picked_now.as_ref() == Some(&act.action) {
                                "sup-action sup-action-active"
                            } else {
                                "sup-action"
                            },
                            aria_pressed: if picked_now.as_ref() == Some(&act.action) { "true" } else { "false" },
                            disabled: !act.ready,
                            onclick: move |_| {
                                picked.set(Some(act.action.clone()));
                                validation.set(None);
                            },
                            span {
                                span { class: "sup-row-title", "{act.label}" }
                                span { class: "sup-row-sub", "Moves to {act.target}" }
                            }
                            if !act.ready && !act.blocked.is_empty() {
                                span { class: "sup-action-note", "{act.blocked}" }
                            }
                        }
                    }
                }
                if picked_now.as_deref() == Some("issue-capability") {
                    label { class: "sup-form-label", for: "sup-session-code",
                        "Capability"
                        select {
                            id: "sup-session-code",
                            class: "sup-input",
                            value: "{code_now}",
                            onchange: move |event| code.set(event.value()),
                            option { value: "customer_order_context", "Customer order context" }
                            option { value: "ticket_evidence_metadata", "Ticket evidence metadata" }
                        }
                    }
                }
                if picked_now.as_deref() == Some("revoke-capability") {
                    label { class: "sup-form-label", for: "sup-session-capability",
                        "Active capability"
                        select {
                            id: "sup-session-capability",
                            class: "sup-input",
                            value: "{capability_now}",
                            onchange: move |event| capability.set(event.value()),
                            option { value: "", "Choose active capability" }
                            for (value, label) in active_options.clone() {
                                option { key: "{value}", value: "{value}", "{label}" }
                            }
                        }
                    }
                }
                label { class: "sup-form-label", for: "sup-session-reason",
                    "Evidence and reason"
                    input {
                        id: "sup-session-reason",
                        class: "sup-input",
                        value: "{reason_now}",
                        oninput: move |event| reason.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "sup-error", role: "alert", "{message}" }
                }
                if held_uncertain {
                    {outcome_unknown_block()}
                }
                if let Some(error) = &submit_error {
                    {fail_block(error, retry_submit)}
                }
                if let Some(done) = &receipt_done {
                    div { class: "sup-done", role: "status",
                        p { class: "sup-empty-title", "Change recorded" }
                        p { class: "sup-muted", "New status: {done.status} (session version {done.version})." }
                        button {
                            class: "sup-btn sup-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                intent.set(None);
                                key.set(String::new());
                                picked.set(None);
                                reason.set(String::new());
                                validation.set(None);
                                let mut s = submit;
                                s.restart();
                                on_refresh.call(());
                            },
                            "Reload record"
                        }
                    }
                } else {
                    button {
                        class: "sup-btn",
                        type: "button",
                        disabled: submitting,
                        onclick: move |_| {
                            if pending_now {
                                return;
                            }
                            let action_now = picked.read().clone();
                            match build_session_change(
                                &detail_for_submit,
                                action_now.as_deref().unwrap_or(""),
                                &reason.read(),
                                &code.read(),
                                &capability.read(),
                            ) {
                                Ok(change) => {
                                    validation.set(None);
                                    let held = intent.read().clone();
                                    match held {
                                        Some(prev)
                                            if held_uncertain
                                                && held_same_port
                                                && !key.read().is_empty()
                                                && same_session_change(&change, &prev) =>
                                        {
                                            intent.set(Some(prev));
                                        }
                                        Some(_)
                                            if uncertain_port_changed(
                                                held_uncertain,
                                                held_same_port,
                                            ) && !key.read().is_empty() =>
                                        {
                                            validation.set(Some(EDIT_AFTER_UNCERTAIN.to_owned()));
                                            return;
                                        }
                                        Some(prev)
                                            if held_uncertain
                                                && held_same_port
                                                && !key.read().is_empty()
                                                && !same_session_change(&change, &prev) =>
                                        {
                                            validation.set(Some(EDIT_AFTER_UNCERTAIN.to_owned()));
                                            return;
                                        }
                                        _ => {
                                            let next = seq.read().saturating_add(1);
                                            match mint("session-change", next) {
                                                Some(fresh) => {
                                                    seq.set(next);
                                                    key.set(fresh);
                                                }
                                                None => {
                                                    validation.set(Some(
                                                        ENTROPY_ERROR.to_owned(),
                                                    ));
                                                    return;
                                                }
                                            }
                                            intent.set(Some(change));
                                        }
                                    }
                                    held_port.set(Some(live_port.read().clone()));
                                    let mut s = submit;
                                    s.restart();
                                }
                                Err(message) => validation.set(Some(message)),
                            }
                        },
                        "Record change"
                    }
                }
            }
        }
    }
}

#[component]
fn SlaAttachPanel(
    port: TicketPort,
    detail: TicketDetail,
    on_refresh: Callback<()>,
) -> Element {
    sla_attach_panel(port.0, detail, on_refresh)
}

fn sla_attach_panel(
    port: Arc<dyn SupportPort>,
    detail: TicketDetail,
    on_refresh: Callback<()>,
) -> Element {
    let mut policy = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<SlaAttach>);
    let mut held_port = use_signal(|| None::<Arc<dyn SupportPort>>);
    let mut key = use_signal(String::new);
    let mut seq = use_signal(|| 0u64);
    let mut validation = use_signal(|| None::<String>);
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
    }
    let ticket_id = detail.ticket.id.clone();
    let submit = use_resource(move || {
        let ticket_id = ticket_id.clone();
        async move {
            let p = live_port.peek().clone();
            let ticket_id = ticket_id.clone();
            let held_change = intent.peek().clone();
            match held_change {
                Some(change) => {
                    let held = key.peek().clone();
                    let done = p
                        .attach_sla_with_key(&ticket_id, &change, &held)
                        .await
                        .map(Some);
                    fresh(Arc::ptr_eq(&live_port.peek(), &p), done).await
                }
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let pending_now =
        mutation_in_flight(intent.read().is_some(), receipt.is_some() || submit_error.is_some());
    let held_same_port = held_port_same(&held_port.read().clone(), &live_port.peek());
    let ready = sla_attach_ready(&detail);
    let has_clock = detail.has_sla_clock;
    let no_policies = detail.sla_policies.is_empty();
    let policy_now = policy.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let receipt_done = receipt.clone();
    let refresh_for_retry = on_refresh.clone();
    let held_uncertain = matches!(&submit_error, Some(SupportError::Unavailable(_)));
    let retry_submit = Callback::new(move |_: ()| {
        validation.set(None);
        if held_retry_ok(held_uncertain, held_same_port) {
            let mut s = submit;
            s.restart();
        } else {
            intent.set(None);
            held_port.set(None);
            key.set(String::new());
            let mut s = submit;
            s.restart();
            refresh_for_retry.call(());
        }
    });
    let detail_for_submit = detail.clone();
    if has_clock {
        rsx! {
            div { class: "sup-actions", aria_label: "Resolution-time target",
                p { class: "sup-empty-title", "Resolution-time target" }
                p { class: "sup-muted", role: "status", "A resolution-time target is already attached to this case." }
            }
        }
    } else if !ready {
        rsx! {
            div {}
        }
    } else {
        rsx! {
            div { class: "sup-actions", aria_label: "Resolution-time target",
                p { class: "sup-empty-title", "Attach an approved resolution-time target" }
                p { class: "sup-muted", "The clock starts when attached. Its working calendar and target remain unchanged if the policy is later retired." }
                label { class: "sup-form-label", for: "sup-sla-policy",
                    "Approved policy"
                    select {
                        id: "sup-sla-policy",
                        class: "sup-input",
                        value: "{policy_now}",
                        onchange: move |event| policy.set(event.value()),
                        option { value: "", "Choose policy" }
                        for item in detail.sla_policies.clone() {
                            option { key: "{item.id}", value: "{item.id}", "{item.name} · v{item.version}" }
                        }
                    }
                }
                label { class: "sup-form-label", for: "sup-sla-reason",
                    "Evidence and reason"
                    input {
                        id: "sup-sla-reason",
                        class: "sup-input",
                        value: "{reason_now}",
                        oninput: move |event| reason.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "sup-error", role: "alert", "{message}" }
                }
                if held_uncertain {
                    {outcome_unknown_block()}
                }
                if let Some(error) = &submit_error {
                    {fail_block(error, retry_submit)}
                }
                if let Some(done) = &receipt_done {
                    div { class: "sup-done", role: "status",
                        p { class: "sup-empty-title", "Resolution-time target attached" }
                        p { class: "sup-muted", "Ticket version {done.version}." }
                        button {
                            class: "sup-btn sup-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                intent.set(None);
                                key.set(String::new());
                                policy.set(String::new());
                                reason.set(String::new());
                                validation.set(None);
                                let mut s = submit;
                                s.restart();
                                on_refresh.call(());
                            },
                            "Reload record"
                        }
                    }
                } else {
                    button {
                        class: "sup-btn",
                        type: "button",
                        disabled: submitting || no_policies,
                        onclick: move |_| {
                            if pending_now {
                                return;
                            }
                            match build_sla_attach(
                                &detail_for_submit,
                                &policy.read(),
                                &reason.read(),
                            ) {
                                Ok(change) => {
                                    validation.set(None);
                                    let held = intent.read().clone();
                                    match held {
                                        Some(prev)
                                            if held_uncertain
                                                && held_same_port
                                                && !key.read().is_empty()
                                                && same_sla_attach(&change, &prev) =>
                                        {
                                            intent.set(Some(prev));
                                        }
                                        Some(_)
                                            if uncertain_port_changed(
                                                held_uncertain,
                                                held_same_port,
                                            ) && !key.read().is_empty() =>
                                        {
                                            validation.set(Some(EDIT_AFTER_UNCERTAIN.to_owned()));
                                            return;
                                        }
                                        Some(prev)
                                            if held_uncertain
                                                && held_same_port
                                                && !key.read().is_empty()
                                                && !same_sla_attach(&change, &prev) =>
                                        {
                                            validation.set(Some(EDIT_AFTER_UNCERTAIN.to_owned()));
                                            return;
                                        }
                                        _ => {
                                            let next = seq.read().saturating_add(1);
                                            match mint("sla-attach", next) {
                                                Some(fresh) => {
                                                    seq.set(next);
                                                    key.set(fresh);
                                                }
                                                None => {
                                                    validation.set(Some(
                                                        ENTROPY_ERROR.to_owned(),
                                                    ));
                                                    return;
                                                }
                                            }
                                            intent.set(Some(change));
                                        }
                                    }
                                    held_port.set(Some(live_port.read().clone()));
                                    let mut s = submit;
                                    s.restart();
                                }
                                Err(message) => validation.set(Some(message)),
                            }
                        },
                        "Start working-time target"
                    }
                }
                if no_policies {
                    p { class: "sup-muted", "A Company Support manager must prepare a policy and another manager must approve it first." }
                }
            }
        }
    }
}


#[component]
fn SlaPolicyCreatePanel(port: TicketPort, on_refresh: Callback<()>) -> Element {
    sla_policy_create_panel(port.0, on_refresh)
}

fn portal_binding_block(binding: &PortalBinding, holding_slug: &str) -> Element {
    let expires_line = expiry_label(binding.expires_at);
    let portal_href = customer_portal_href(holding_slug, binding);
    rsx! {
        div { class: "sup-actions", aria_label: "Customer access",
            p { class: "sup-empty-title", "{binding.subject} · {binding.status}" }
            p { class: "sup-muted", "{binding.customer_name} · {binding.email} · revision {binding.version}" }
            p { class: "sup-muted", "{binding.summary}" }
            p { class: "sup-muted", "Access expires {expires_line}" }
            if let Some(href) = portal_href.as_ref() {
                p {
                    a { href: "{href}", "Customer Portal link · recipient sign-in required" }
                }
            }
            if let Some(response) = &binding.response {
                p { class: "sup-muted", "Published response · revision {response.version}" }
                p { class: "sup-muted", "{response.message}" }
            }
            if let Some(acknowledged_at) = binding.acknowledged_at {
                p { class: "sup-muted", "Customer acknowledged {expiry_label(acknowledged_at)}" }
            }
        }
    }
}

#[component]
fn PortalBindingPanels(
    port: TicketPort,
    binding: PortalBinding,
    holding_slug: String,
    on_refresh: Callback<()>,
) -> Element {
    rsx! {
        {portal_binding_block(&binding, &holding_slug)}
        PortalDecisionPanel {
            port: port.clone(),
            binding: binding.clone(),
            holding_slug: holding_slug.clone(),
            on_refresh: on_refresh.clone(),
        }
        PortalRespondPanel {
            port: port,
            binding: binding.clone(),
            holding_slug: holding_slug.clone(),
            on_refresh: on_refresh,
        }
    }
}

#[component]
fn PortalDecisionPanel(
    port: TicketPort,
    binding: PortalBinding,
    holding_slug: String,
    on_refresh: Callback<()>,
) -> Element {
    portal_decision_panel(port.0, binding, holding_slug, on_refresh)
}

fn portal_decision_panel(
    port: Arc<dyn SupportPort>,
    binding: PortalBinding,
    holding_slug: String,
    on_refresh: Callback<()>,
) -> Element {
    let decisions: Vec<PortalAction> = portal_actions(&binding)
        .into_iter()
        .filter(|item| item.action != "respond")
        .collect();
    let first = decisions.first().map(|item| item.action.clone());
    let mut picked = use_signal(move || first);
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<PortalDecisionInput>);
    let mut held_port = use_signal(|| None::<Arc<dyn SupportPort>>);
    let mut key = use_signal(String::new);
    let mut seq = use_signal(|| 0u64);
    let mut validation = use_signal(|| None::<String>);
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
    }
    let binding_id = binding.id.clone();
    let submit = use_resource(move || {
        let binding_id = binding_id.clone();
        async move {
            let p = live_port.peek().clone();
            let binding_id = binding_id.clone();
            let held_change = intent.peek().clone();
            match held_change {
                Some(change) => {
                    let held = key.peek().clone();
                    let done = p
                        .decide_portal_with_key(&binding_id, &change, &held)
                        .await
                        .map(Some);
                    fresh(Arc::ptr_eq(&live_port.peek(), &p), done).await
                }
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let pending_now =
        mutation_in_flight(intent.read().is_some(), receipt.is_some() || submit_error.is_some());
    let held_same_port = held_port_same(&held_port.read().clone(), &live_port.peek());
    let picked_now = picked.read().clone().unwrap_or_default();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let receipt_done = receipt.clone();
    let held_uncertain = matches!(&submit_error, Some(SupportError::Unavailable(_)));
    let refresh_for_retry = on_refresh.clone();
    let retry_submit = Callback::new(move |_: ()| {
        validation.set(None);
        if held_retry_ok(held_uncertain, held_same_port) {
            let mut s = submit;
            s.restart();
        } else {
            intent.set(None);
            held_port.set(None);
            key.set(String::new());
            let mut s = submit;
            s.restart();
            refresh_for_retry.call(());
        }
    });
    let decision_conflict = submit_error
        .as_ref()
        .zip(intent.read().clone())
        .is_some_and(|(error, change)| portal_decision_conflict(error, &change));
    let conflict_refresh = on_refresh.clone();
    let binding_for_submit = binding.clone();
    let saved_href = receipt_done
        .as_ref()
        .and_then(|done| portal_record_href(&holding_slug, &done.id));
    let decision_id = format!("sup-portal-decision-{}", binding.id);
    let reason_id = format!("sup-portal-reason-{}", binding.id);
    rsx! {
        div { class: "sup-actions", aria_label: "Customer access review",
            if decisions.is_empty() {
                p { class: "sup-muted", "No customer access decision is available for your role." }
            } else {
                label { class: "sup-form-label", for: "{decision_id}",
                    "Customer access review"
                    select {
                        id: "{decision_id}",
                        class: "sup-input",
                        value: "{picked_now}",
                        onchange: move |event| picked.set(Some(event.value())),
                        for item in decisions.clone() {
                            option { key: "{item.action}", value: "{item.action}", "{item.label}" }
                        }
                    }
                }
                label { class: "sup-form-label", for: "{reason_id}",
                    "Authority evidence and review reason"
                    input {
                        id: "{reason_id}",
                        class: "sup-input",
                        value: "{reason_now}",
                        oninput: move |event| reason.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "sup-error", role: "alert", "{message}" }
                }
                if held_uncertain {
                    {outcome_unknown_block()}
                }
                if let Some(error) = &submit_error {
                    if decision_conflict {
                        div { class: "sup-load-error",
                            p { class: "sup-error", role: "alert", "{error_line(error)}" }
                            button {
                                class: "sup-btn sup-btn-ghost",
                                type: "button",
                                onclick: move |_| {
                                    intent.set(None);
                                    picked.set(None);
                                    held_port.set(None);
                                    key.set(String::new());
                                    reason.set(String::new());
                                    validation.set(None);
                                    let mut s = submit;
                                    s.restart();
                                    conflict_refresh.call(());
                                },
                                "Reload customer access"
                            }
                        }
                    } else {
                        {fail_block(error, retry_submit)}
                    }
                }
                if let Some(done) = &receipt_done {
                    div { class: "sup-done", role: "status",
                        p { class: "sup-empty-title", "Customer access decision recorded" }
                        p { class: "sup-muted", "Access status {done.status} · revision {done.version}." }
                        if let Some(href) = saved_href.as_ref() {
                            p {
                                a { href: "{href}", "Open saved customer access" }
                            }
                        }
                        button {
                            class: "sup-btn sup-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                intent.set(None);
                                key.set(String::new());
                                reason.set(String::new());
                                validation.set(None);
                                let mut s = submit;
                                s.restart();
                                on_refresh.call(());
                            },
                            "Reload customer access"
                        }
                    }
                } else {
                    button {
                        class: "sup-btn",
                        type: "button",
                        disabled: submitting || decision_conflict,
                        onclick: move |_| {
                            if pending_now || decision_conflict {
                                return;
                            }
                            let action = picked.read().clone().unwrap_or_default();
                            match build_portal_decision(
                                &binding_for_submit,
                                &action,
                                &reason.read(),
                            ) {
                                Ok(change) => {
                                    validation.set(None);
                                    let held = intent.read().clone();
                                    match held {
                                        Some(prev)
                                            if held_uncertain
                                                && held_same_port
                                                && !key.read().is_empty()
                                                && same_portal_decision(&change, &prev) =>
                                        {
                                            intent.set(Some(prev));
                                        }
                                        Some(_)
                                            if uncertain_port_changed(
                                                held_uncertain,
                                                held_same_port,
                                            ) && !key.read().is_empty() =>
                                        {
                                            validation.set(Some(EDIT_AFTER_UNCERTAIN.to_owned()));
                                            return;
                                        }
                                        Some(prev)
                                            if held_uncertain
                                                && held_same_port
                                                && !key.read().is_empty()
                                                && !same_portal_decision(&change, &prev) =>
                                        {
                                            validation.set(Some(EDIT_AFTER_UNCERTAIN.to_owned()));
                                            return;
                                        }
                                        _ => {
                                            let next = seq.read().saturating_add(1);
                                            match mint("portal-decision", next) {
                                                Some(fresh) => {
                                                    seq.set(next);
                                                    key.set(fresh);
                                                }
                                                None => {
                                                    validation.set(Some(
                                                        ENTROPY_ERROR.to_owned(),
                                                    ));
                                                    return;
                                                }
                                            }
                                            intent.set(Some(change));
                                        }
                                    }
                                    held_port.set(Some(live_port.read().clone()));
                                    let mut s = submit;
                                    s.restart();
                                }
                                Err(message) => validation.set(Some(message)),
                            }
                        },
                        "Record customer access decision"
                    }
                }
            }
        }
    }
}

#[component]
fn PortalRespondPanel(
    port: TicketPort,
    binding: PortalBinding,
    holding_slug: String,
    on_refresh: Callback<()>,
) -> Element {
    portal_respond_panel(port.0, binding, holding_slug, on_refresh)
}

fn portal_respond_panel(
    port: Arc<dyn SupportPort>,
    binding: PortalBinding,
    holding_slug: String,
    on_refresh: Callback<()>,
) -> Element {
    let mut message = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<PortalRespond>);
    let mut held_port = use_signal(|| None::<Arc<dyn SupportPort>>);
    let mut key = use_signal(String::new);
    let mut seq = use_signal(|| 0u64);
    let mut validation = use_signal(|| None::<String>);
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
    }
    let binding_id = binding.id.clone();
    let submit = use_resource(move || {
        let binding_id = binding_id.clone();
        async move {
            let p = live_port.peek().clone();
            let binding_id = binding_id.clone();
            let held_change = intent.peek().clone();
            match held_change {
                Some(change) => {
                    let held = key.peek().clone();
                    let done = p
                        .respond_portal_with_key(&binding_id, &change, &held)
                        .await
                        .map(Some);
                    fresh(Arc::ptr_eq(&live_port.peek(), &p), done).await
                }
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let pending_now =
        mutation_in_flight(intent.read().is_some(), receipt.is_some() || submit_error.is_some());
    let held_same_port = held_port_same(&held_port.read().clone(), &live_port.peek());
    let message_now = message.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let receipt_done = receipt.clone();
    let held_uncertain = matches!(&submit_error, Some(SupportError::Unavailable(_)));
    let refresh_for_retry = on_refresh.clone();
    let retry_submit = Callback::new(move |_: ()| {
        validation.set(None);
        if held_retry_ok(held_uncertain, held_same_port) {
            let mut s = submit;
            s.restart();
        } else {
            intent.set(None);
            held_port.set(None);
            key.set(String::new());
            let mut s = submit;
            s.restart();
            refresh_for_retry.call(());
        }
    });
    let binding_for_submit = binding.clone();
    let saved_href = portal_record_href(&holding_slug, &binding.id);
    let message_id = format!("sup-portal-response-{}", binding.id);
    let reason_id = format!("sup-portal-response-reason-{}", binding.id);
    let can_respond = binding.can_respond;
    rsx! {
        div { class: "sup-actions", aria_label: "Customer response",
            if !can_respond {
                p { class: "sup-muted", "A different authorized colleague must publish the response." }
            } else {
                p { class: "sup-muted", "Publishing does not approve a ticket resolution or close the case. Customer acknowledgement never closes the staff ticket." }
                label { class: "sup-form-label", for: "{message_id}",
                    "Customer-facing response"
                    input {
                        id: "{message_id}",
                        class: "sup-input",
                        value: "{message_now}",
                        oninput: move |event| message.set(event.value()),
                    }
                }
                label { class: "sup-form-label", for: "{reason_id}",
                    "Authority evidence and review reason"
                    input {
                        id: "{reason_id}",
                        class: "sup-input",
                        value: "{reason_now}",
                        oninput: move |event| reason.set(event.value()),
                    }
                }
                if let Some(text) = &validation_now {
                    p { class: "sup-error", role: "alert", "{text}" }
                }
                if held_uncertain {
                    {outcome_unknown_block()}
                }
                if let Some(error) = &submit_error {
                    {fail_block(error, retry_submit)}
                }
                if let Some(done) = &receipt_done {
                    div { class: "sup-done", role: "status",
                        p { class: "sup-empty-title", "Customer response published" }
                        p { class: "sup-muted", "Response version {done.version}." }
                        if let Some(href) = saved_href.as_ref() {
                            p {
                                a { href: "{href}", "Open saved customer access" }
                            }
                        }
                        button {
                            class: "sup-btn sup-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                intent.set(None);
                                key.set(String::new());
                                message.set(String::new());
                                reason.set(String::new());
                                validation.set(None);
                                let mut s = submit;
                                s.restart();
                                on_refresh.call(());
                            },
                            "Reload customer access"
                        }
                    }
                } else {
                    button {
                        class: "sup-btn",
                        type: "button",
                        disabled: submitting,
                        onclick: move |_| {
                            if pending_now {
                                return;
                            }
                            match build_portal_respond(
                                &binding_for_submit,
                                &message.read(),
                                &reason.read(),
                            ) {
                                Ok(change) => {
                                    validation.set(None);
                                    let held = intent.read().clone();
                                    match held {
                                        Some(prev)
                                            if held_uncertain
                                                && held_same_port
                                                && !key.read().is_empty()
                                                && same_portal_respond(&change, &prev) =>
                                        {
                                            intent.set(Some(prev));
                                        }
                                        Some(_)
                                            if uncertain_port_changed(
                                                held_uncertain,
                                                held_same_port,
                                            ) && !key.read().is_empty() =>
                                        {
                                            validation.set(Some(EDIT_AFTER_UNCERTAIN.to_owned()));
                                            return;
                                        }
                                        Some(prev)
                                            if held_uncertain
                                                && held_same_port
                                                && !key.read().is_empty()
                                                && !same_portal_respond(&change, &prev) =>
                                        {
                                            validation.set(Some(EDIT_AFTER_UNCERTAIN.to_owned()));
                                            return;
                                        }
                                        _ => {
                                            let next = seq.read().saturating_add(1);
                                            match mint("portal-response", next) {
                                                Some(fresh) => {
                                                    seq.set(next);
                                                    key.set(fresh);
                                                }
                                                None => {
                                                    validation.set(Some(
                                                        ENTROPY_ERROR.to_owned(),
                                                    ));
                                                    return;
                                                }
                                            }
                                            intent.set(Some(change));
                                        }
                                    }
                                    held_port.set(Some(live_port.read().clone()));
                                    let mut s = submit;
                                    s.restart();
                                }
                                Err(text) => validation.set(Some(text)),
                            }
                        },
                        "Publish customer response"
                    }
                }
            }
        }
    }
}

#[component]
fn PortalPanel(
    port: TicketPort,
    detail: TicketDetail,
    holding_slug: String,
    on_refresh: Callback<()>,
) -> Element {
    portal_panel(port.0, detail, holding_slug, on_refresh)
}

fn portal_panel(
    port: Arc<dyn SupportPort>,
    detail: TicketDetail,
    holding_slug: String,
    on_refresh: Callback<()>,
) -> Element {
    let mut load_epoch = use_signal(|| (detail.ticket.id.clone(), detail.ticket.version));
    if *load_epoch.peek() != (detail.ticket.id.clone(), detail.ticket.version) {
        load_epoch.set((detail.ticket.id.clone(), detail.ticket.version));
    }
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
    }
    let load = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = load_epoch.read().clone();
        let done = p.portal_workspace(Some(&held.0)).await;
        fresh(
            accept(Arc::ptr_eq(&live_port.peek(), &p), *load_epoch.peek() == held),
            done,
        )
        .await
    });
    let mut customer_name = use_signal(String::new);
    let mut email = use_signal(String::new);
    let mut subject = use_signal(String::new);
    let mut summary = use_signal(String::new);
    let mut expires_local = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<CreatePortalBinding>);
    let mut held_port = use_signal(|| None::<Arc<dyn SupportPort>>);
    let mut key = use_signal(String::new);
    let mut kept_key = use_signal(String::new);
    let mut kept_intent = use_signal(|| None::<CreatePortalBinding>);
    let mut seq = use_signal(|| 0u64);
    let mut validation = use_signal(|| None::<String>);
    let submit = use_resource(move || async move {
        let p = live_port.peek().clone();
        let held_change = intent.peek().clone();
        match held_change {
            Some(change) => {
                let held = key.peek().clone();
                let done = p.prepare_portal_with_key(&change, &held).await.map(Some);
                fresh(Arc::ptr_eq(&live_port.peek(), &p), done).await
            }
            None => Ok(None),
        }
    });
    let got_load = load.read();
    let (load_error, workspace) = match view((*got_load).as_ref()) {
        View::Ready(found) => (None, Some(found.clone())),
        View::Fail(error) => (Some(error.clone()), None),
        View::Wait => (None, None),
    };
    let waiting = (*got_load).is_none();
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let pending_now =
        mutation_in_flight(intent.read().is_some(), receipt.is_some() || submit_error.is_some());
    let held_same_port = held_port_same(&held_port.read().clone(), &live_port.peek());
    let customer_now = customer_name.read().clone();
    let email_now = email.read().clone();
    let subject_now = subject.read().clone();
    let summary_now = summary.read().clone();
    let expires_now = expires_local.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let receipt_done = receipt.clone();
    let held_uncertain = matches!(&submit_error, Some(SupportError::Unavailable(_)));
    let parent_refresh = on_refresh.clone();
    let thread_refresh = Callback::new(move |_: ()| {
        let mut l = load;
        l.restart();
        parent_refresh.call(());
    });
    let refresh_for_retry = thread_refresh.clone();
    let retry_submit = Callback::new(move |_: ()| {
        validation.set(None);
        if held_retry_ok(held_uncertain, held_same_port) {
            let mut s = submit;
            s.restart();
        } else {
            intent.set(None);
            held_port.set(None);
            key.set(String::new());
            kept_key.set(String::new());
            kept_intent.set(None);
            let mut s = submit;
            s.restart();
            refresh_for_retry.call(());
        }
    });
    let retry_load = Callback::new(move |_: ()| {
        let mut r = load;
        r.restart();
    });
    let reload_status = Callback::new(move |_: ()| {
        let mut l = load;
        l.restart();
    });
    let saved_href = receipt_done
        .as_ref()
        .and_then(|done| portal_record_href(&holding_slug, &done.id));
    let workspace_for_submit = workspace.clone().unwrap_or(PortalWorkspace {
        schema_available: false,
        available: false,
        can_prepare: false,
        ticket: None,
        bindings: Vec::new(),
    });
    let managed = detail.ticket.managed;
    let ticket_id = detail.ticket.id.clone();
    let name_id = format!("sup-portal-name-{ticket_id}");
    let email_id = format!("sup-portal-email-{ticket_id}");
    let subject_id = format!("sup-portal-subject-{ticket_id}");
    let summary_id = format!("sup-portal-summary-{ticket_id}");
    let expires_id = format!("sup-portal-expires-{ticket_id}");
    let reason_id = format!("sup-portal-prepare-reason-{ticket_id}");
    rsx! {
        div { class: "sup-actions", aria_label: "Customer ticket access",
            p { class: "sup-empty-title", "Customer ticket access" }
            p { class: "sup-muted", "Approve only the customer-facing case summary. Internal ticket notes remain private." }
            if managed {
                p { class: "sup-muted", "This case is managed in Field Service." }
            } else {
                if waiting {
                    p { class: "sup-muted", "Loading…" }
                }
                if let Some(error) = &load_error {
                    {fail_block(error, retry_load)}
                }
                if let Some(ws) = &workspace {
                    if !ws.schema_available {
                        p { class: "sup-muted", role: "status", "Customer ticket access is not ready. Contact your administrator to finish setup." }
                    } else if !ws.available {
                        p { class: "sup-muted", role: "status", "Ask an authorized Helpdesk colleague to prepare and review customer access." }
                    } else {
                        if ws.can_prepare && ws.ticket.is_some() {
                            p { class: "sup-muted", "Write only the summary approved for this customer. Internal case title, notes and resolution are not copied automatically." }
                            label { class: "sup-form-label", for: "{name_id}",
                                "Customer name"
                                input {
                                    id: "{name_id}",
                                    class: "sup-input",
                                    value: "{customer_now}",
                                    oninput: move |event| customer_name.set(event.value()),
                                }
                            }
                            label { class: "sup-form-label", for: "{email_id}",
                                "Verified customer email"
                                input {
                                    id: "{email_id}",
                                    class: "sup-input",
                                    value: "{email_now}",
                                    oninput: move |event| email.set(event.value()),
                                }
                            }
                            label { class: "sup-form-label", for: "{subject_id}",
                                "Customer-facing subject"
                                input {
                                    id: "{subject_id}",
                                    class: "sup-input",
                                    value: "{subject_now}",
                                    oninput: move |event| subject.set(event.value()),
                                }
                            }
                            label { class: "sup-form-label", for: "{summary_id}",
                                "Customer-facing case summary"
                                input {
                                    id: "{summary_id}",
                                    class: "sup-input",
                                    value: "{summary_now}",
                                    oninput: move |event| summary.set(event.value()),
                                }
                            }
                            label { class: "sup-form-label", for: "{expires_id}",
                                "Access expires"
                                input {
                                    id: "{expires_id}",
                                    class: "sup-input",
                                    type: "datetime-local",
                                    value: "{expires_now}",
                                    oninput: move |event| expires_local.set(event.value()),
                                }
                            }
                            label { class: "sup-form-label", for: "{reason_id}",
                                "Authority evidence and review reason"
                                input {
                                    id: "{reason_id}",
                                    class: "sup-input",
                                    value: "{reason_now}",
                                    oninput: move |event| reason.set(event.value()),
                                }
                            }
                            if let Some(message) = &validation_now {
                                p { class: "sup-error", role: "alert", "{message}" }
                            }
                            if held_uncertain {
                                {outcome_unknown_block()}
                            }
                            if let Some(error) = &submit_error {
                                {fail_block(error, retry_submit)}
                            }
                            if let Some(done) = &receipt_done {
                                div { class: "sup-done", role: "status",
                                    p { class: "sup-empty-title", "Customer access prepared" }
                                    p { class: "sup-muted", "Access status {done.status} · revision {done.version}. Another Support manager must review it." }
                                    if let Some(href) = saved_href.as_ref() {
                                        p {
                                            a { href: "{href}", "Open saved customer access" }
                                        }
                                    }
                                    button {
                                        class: "sup-btn sup-btn-ghost",
                                        type: "button",
                                        onclick: move |_| {
                                            kept_key.set(key.read().clone());
                                            kept_intent.set(intent.read().clone());
                                            intent.set(None);
                                            key.set(String::new());
                                            validation.set(None);
                                            let mut s = submit;
                                            s.restart();
                                            thread_refresh.call(());
                                        },
                                        "Reload customer access"
                                    }
                                }
                            } else {
                                button {
                                    class: "sup-btn",
                                    type: "button",
                                    disabled: submitting,
                                    onclick: move |_| {
                                        if pending_now {
                                            return;
                                        }
                                        let expires_at =
                                            expiry_ms(&expires_local.read()).unwrap_or(0);
                                        match build_portal_prepare(
                                            &workspace_for_submit,
                                            &customer_name.read(),
                                            &email.read(),
                                            &subject.read(),
                                            &summary.read(),
                                            expires_at,
                                            &reason.read(),
                                        ) {
                                            Ok(change) => {
                                                validation.set(None);
                                                let live_key = key.read().clone();
                                                let live_intent = intent.read().clone();
                                                let held_key = kept_key.read().clone();
                                                let held_intent = kept_intent.read().clone();
                                                let plan = if held_same_port {
                                                    key_plan(
                                                        held_uncertain,
                                                        &live_key,
                                                        live_intent.as_ref(),
                                                        &held_key,
                                                        held_intent.as_ref(),
                                                        &change,
                                                        same_portal_prepare,
                                                        false,
                                                    )
                                                } else if uncertain_port_changed(
                                                    held_uncertain,
                                                    held_same_port,
                                                ) {
                                                    KeyPlan::BlockEdit
                                                } else {
                                                    KeyPlan::Mint
                                                };
                                                match plan {
                                                    KeyPlan::BlockEdit => {
                                                        validation.set(Some(
                                                            EDIT_AFTER_UNCERTAIN.to_owned(),
                                                        ));
                                                        return;
                                                    }
                                                    KeyPlan::ReuseLive => {}
                                                    KeyPlan::ReuseKept => {
                                                        key.set(held_key);
                                                    }
                                                    KeyPlan::Mint => {
                                                        let next = seq.read().saturating_add(1);
                                                        match mint("portal-prepare", next) {
                                                            Some(fresh) => {
                                                                seq.set(next);
                                                                key.set(fresh.clone());
                                                                kept_key.set(fresh);
                                                                kept_intent
                                                                    .set(Some(change.clone()));
                                                            }
                                                            None => {
                                                                validation.set(Some(
                                                                    ENTROPY_ERROR.to_owned(),
                                                                ));
                                                                return;
                                                            }
                                                        }
                                                    }
                                                }
                                                held_port.set(Some(live_port.read().clone()));
                                                intent.set(Some(change));
                                                let mut s = submit;
                                                s.restart();
                                            }
                                            Err(message) => validation.set(Some(message)),
                                        }
                                    },
                                    "Prepare customer access"
                                }
                                button {
                                    class: "sup-btn sup-btn-ghost",
                                    type: "button",
                                    disabled: submitting || held_uncertain,
                                    onclick: move |_| reload_status.call(()),
                                    "Reload owner status and keep draft"
                                }
                            }
                        } else {
                            p { class: "sup-muted", "Only a Company Support manager can prepare customer access for this case." }
                        }
                        if ws.bindings.is_empty() {
                            p { class: "sup-muted", "No customer access has been prepared for this case yet." }
                        }
                        for binding in ws.bindings.clone() {
                            PortalBindingPanels {
                                key: "portal-{binding.id}-v{binding.version}",
                                port: TicketPort(port.clone()),
                                binding: binding.clone(),
                                holding_slug: holding_slug.clone(),
                                on_refresh: thread_refresh.clone(),
                            }
                        }
                        button {
                            class: "sup-btn sup-btn-ghost",
                            type: "button",
                            disabled: waiting || submitting,
                            onclick: move |_| thread_refresh.call(()),
                            "Reload customer access"
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn CustomerPortalPanel(
    port: TicketPort,
    item: CustomerPortalItem,
    on_refresh: Callback<()>,
) -> Element {
    customer_portal_panel(port.0, item, on_refresh)
}

fn customer_portal_panel(
    port: Arc<dyn SupportPort>,
    item: CustomerPortalItem,
    on_refresh: Callback<()>,
) -> Element {
    let mut note = use_signal(String::new);
    let mut intent = use_signal(|| None::<PortalAcknowledge>);
    let mut held_port = use_signal(|| None::<Arc<dyn SupportPort>>);
    let mut key = use_signal(String::new);
    let mut seq = use_signal(|| 0u64);
    let mut validation = use_signal(|| None::<String>);
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
    }
    let binding_id = item.id.clone();
    let submit = use_resource(move || {
        let binding_id = binding_id.clone();
        async move {
            let p = live_port.peek().clone();
            let binding_id = binding_id.clone();
            let held_input = intent.peek().clone();
            match held_input {
                Some(input) => {
                    let held = key.peek().clone();
                    let done = p
                        .acknowledge_customer_portal_with_key(&binding_id, &input, &held)
                        .await
                        .map(Some);
                    fresh(Arc::ptr_eq(&live_port.peek(), &p), done).await
                }
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let pending_now =
        mutation_in_flight(intent.read().is_some(), receipt.is_some() || submit_error.is_some());
    let held_same_port = held_port_same(&held_port.read().clone(), &live_port.peek());
    let note_now = note.read().clone();
    let validation_now = validation.read().clone();
    let receipt_done = receipt.clone();
    let held_uncertain = matches!(&submit_error, Some(SupportError::Unavailable(_)));
    let refresh_for_retry = on_refresh.clone();
    let retry_submit = Callback::new(move |_: ()| {
        validation.set(None);
        if held_retry_ok(held_uncertain, held_same_port) {
            let mut s = submit;
            s.restart();
        } else {
            intent.set(None);
            held_port.set(None);
            key.set(String::new());
            let mut s = submit;
            s.restart();
            refresh_for_retry.call(());
        }
    });
    let item_for_submit = item.clone();
    let can_ack = customer_portal_can_acknowledge(&item, now_ms());
    let note_id = format!("sup-customer-ack-note-{}", item.id);
    let expires_line = expiry_label(item.expires_at);
    rsx! {
        section { class: "sup-card", aria_label: "Support request",
            h3 { class: "sup-h2", "{item.subject}" }
            p { class: "sup-muted", "{item.customer_name} · Access expires {expires_line}" }
            p { "{item.summary}" }
            if !item.shared_files.is_empty() {
                p { class: "sup-form-label", "Approved file previews" }
                for file in item.shared_files.clone() {
                    p { class: "sup-muted", key: "{file.link_id}", "· {file.label} · sanitized preview" }
                }
            }
            if let Some(response) = &item.response {
                p { class: "sup-form-label", "Company response · revision {response.version}" }
                p { "{response.message}" }
                p { class: "sup-muted", "Published {expiry_label(response.published_at)}" }
            }
            if let Some(acknowledged_at) = item.acknowledged_at {
                p { class: "sup-muted", role: "status", "Acknowledged {expiry_label(acknowledged_at)}. This records your acknowledgement of this exact response; it does not close the staff Support ticket." }
            } else if item.response.is_none() {
                p { class: "sup-muted", "The Company has not published a response yet." }
            } else if !can_ack {
                p { class: "sup-muted", role: "status", "This customer access is no longer available. Reload the page before trying again." }
            } else if let Some(done) = &receipt_done {
                div { class: "sup-done", role: "status",
                    p { class: "sup-empty-title", "Acknowledgement recorded" }
                    p { class: "sup-muted", "Response revision {done.response_version} acknowledged {expiry_label(done.created_at)}. This does not close the staff Support ticket." }
                    button {
                        class: "sup-btn sup-btn-ghost",
                        type: "button",
                        onclick: move |_| {
                            intent.set(None);
                            key.set(String::new());
                            note.set(String::new());
                            validation.set(None);
                            let mut s = submit;
                            s.restart();
                            on_refresh.call(());
                        },
                        "Reload requests"
                    }
                }
            } else {
                p { class: "sup-muted", "This records your acknowledgement of this exact published response. It does not close the staff Support ticket." }
                label { class: "sup-form-label", for: "{note_id}",
                    "Optional acknowledgement note"
                    input {
                        id: "{note_id}",
                        class: "sup-input",
                        value: "{note_now}",
                        oninput: move |event| note.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "sup-error", role: "alert", "{message}" }
                }
                if held_uncertain {
                    {outcome_unknown_block()}
                }
                if let Some(error) = &submit_error {
                    {fail_block(error, retry_submit)}
                }
                button {
                    class: "sup-btn",
                    type: "button",
                    disabled: submitting,
                    onclick: move |_| {
                        if pending_now {
                            return;
                        }
                        match build_portal_acknowledge(&item_for_submit, &note.read()) {
                            Ok(input) => {
                                validation.set(None);
                                let held = intent.read().clone();
                                match held {
                                    Some(prev)
                                        if held_uncertain
                                            && held_same_port
                                            && !key.read().is_empty()
                                            && same_portal_acknowledge(&input, &prev) =>
                                    {
                                        intent.set(Some(prev));
                                    }
                                    Some(_)
                                        if uncertain_port_changed(
                                            held_uncertain,
                                            held_same_port,
                                        ) && !key.read().is_empty() =>
                                    {
                                        validation.set(Some(EDIT_AFTER_UNCERTAIN.to_owned()));
                                        return;
                                    }
                                    Some(prev)
                                        if held_uncertain
                                            && held_same_port
                                            && !key.read().is_empty()
                                            && !same_portal_acknowledge(&input, &prev) =>
                                    {
                                        validation.set(Some(EDIT_AFTER_UNCERTAIN.to_owned()));
                                        return;
                                    }
                                    _ => {
                                        let next = seq.read().saturating_add(1);
                                        match mint("customer-portal-ack", next) {
                                            Some(fresh) => {
                                                seq.set(next);
                                                key.set(fresh);
                                            }
                                            None => {
                                                validation.set(Some(ENTROPY_ERROR.to_owned()));
                                                return;
                                            }
                                        }
                                        intent.set(Some(input));
                                    }
                                }
                                held_port.set(Some(live_port.read().clone()));
                                let mut s = submit;
                                s.restart();
                            }
                            Err(message) => validation.set(Some(message)),
                        }
                    },
                    "Acknowledge this response"
                }
            }
        }
    }
}

#[component]
fn EvidencePanel(
    port: TicketPort,
    detail: TicketDetail,
    on_refresh: Callback<()>,
) -> Element {
    evidence_panel(port.0, detail, on_refresh)
}

fn evidence_panel(
    port: Arc<dyn SupportPort>,
    detail: TicketDetail,
    on_refresh: Callback<()>,
) -> Element {
    let mut load_epoch = use_signal(|| (detail.ticket.id.clone(), detail.ticket.version));
    if *load_epoch.peek() != (detail.ticket.id.clone(), detail.ticket.version) {
        load_epoch.set((detail.ticket.id.clone(), detail.ticket.version));
    }
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
    }
    let mut scope = use_signal(|| (detail.ticket.id.clone(), port.clone()));
    let load = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = load_epoch.read().clone();
        let done = p.evidence_workspace(&held.0).await;
        fresh(
            accept(Arc::ptr_eq(&live_port.peek(), &p), *load_epoch.peek() == held),
            done,
        )
        .await
    });
    let mut set_id = use_signal(String::new);
    let mut bind_reason = use_signal(String::new);
    let mut bind_intent = use_signal(|| None::<BindEvidence>);
    let mut bind_key = use_signal(String::new);
    let mut bind_seq = use_signal(|| 0u64);
    let mut bind_validation = use_signal(|| None::<String>);
    let bind_submit = use_resource(move || async move {
        let p = live_port.peek().clone();
        let bind_ticket = scope.peek().0.clone();
        let bind_change = bind_intent.peek().clone();
        match bind_change {
            Some(change) => {
                let held = bind_key.peek().clone();
                let done = p
                    .bind_evidence_with_key(&bind_ticket, &change, &held)
                    .await
                    .map(Some);
                fresh(Arc::ptr_eq(&live_port.peek(), &p), done).await
            }
            None => Ok(None),
        }
    });
    let mut revoke_item = use_signal(String::new);
    let mut revoke_reason = use_signal(String::new);
    let mut revoke_intent = use_signal(|| None::<RevokeEvidence>);
    let mut revoke_key = use_signal(String::new);
    let mut revoke_seq = use_signal(|| 0u64);
    let mut revoke_validation = use_signal(|| None::<String>);
    let revoke_submit = use_resource(move || async move {
        let p = live_port.peek().clone();
        let revoke_ticket = scope.peek().0.clone();
        let revoke_change = revoke_intent.peek().clone();
        match revoke_change {
            Some(change) => {
                let held = revoke_key.peek().clone();
                let done = p
                    .revoke_evidence_with_key(&revoke_ticket, &change, &held)
                    .await
                    .map(Some);
                fresh(Arc::ptr_eq(&live_port.peek(), &p), done).await
            }
            None => Ok(None),
        }
    });
    let mut stage_purpose = use_signal(|| "internal_evidence".to_owned());
    let mut stage_picked = use_signal(|| None::<dioxus::html::FileData>);
    let mut stage_file = use_signal(|| None::<EvidenceUploadFile>);
    let mut stage_pick_error = use_signal(|| None::<String>);
    let mut stage_intent = use_signal(|| None::<EvidenceStageIntent>);
    let mut stage_seq = use_signal(|| 0u64);
    let mut stage_validation = use_signal(|| None::<String>);
    let mut stage_applied = use_signal(String::new);
    {
        let held = scope.peek().clone();
        if evidence_reset_needed(&held.0, Arc::ptr_eq(&held.1, &port), &detail.ticket.id) {
            scope.set((detail.ticket.id.clone(), port.clone()));
            set_id.set(String::new());
            bind_reason.set(String::new());
            bind_intent.set(None);
            bind_key.set(String::new());
            bind_validation.set(None);
            revoke_item.set(String::new());
            revoke_reason.set(String::new());
            revoke_intent.set(None);
            revoke_key.set(String::new());
            revoke_validation.set(None);
            stage_purpose.set("internal_evidence".to_owned());
            stage_picked.set(None);
            stage_file.set(None);
            stage_pick_error.set(None);
            stage_intent.set(None);
            stage_validation.set(None);
            stage_applied.set(String::new());
        }
    }
    let stage_read = use_resource(move || {
        let picked = stage_picked;
        async move {
            let picked_data = picked.read().clone();
            match picked_data {
                Some(data) => {
                    let name = data.name();
                    let content_type = data.content_type();
                    let done = match data.read_bytes().await {
                        Ok(bytes) => match build_upload_file(
                            &name,
                            content_type.as_deref(),
                            bytes.to_vec(),
                        ) {
                            Ok(file) => Ok(Some(file)),
                            Err(message) => Err(message),
                        },
                        Err(_) => Err("The selected file could not be read.".to_owned()),
                    };
                    if picked
                        .peek()
                        .clone()
                        .is_some_and(|now| now.name() == name)
                    {
                        done
                    } else {
                        std::future::pending::<Result<Option<EvidenceUploadFile>, String>>()
                            .await
                    }
                }
                None => Ok(None),
            }
        }
    });
    let stage_submit = use_resource(move || {
        async move {
            let p = live_port.peek().clone();
            let stage_ticket = scope.peek().0.clone();
            let stage_change = stage_intent.peek().clone();
            match stage_change {
                Some(intent) => {
                    let outcome = async {
                        let set = p
                            .create_evidence_set_with_key(
                                &stage_ticket,
                                &intent.request.purpose,
                                intent.request.expected_version,
                                &intent.create_key,
                            )
                            .await?;
                        let reservation = p
                            .reserve_evidence_file_with_key(
                                &set.id,
                                &intent.file.name,
                                &intent.file.media_type,
                                intent.file.len_bytes(),
                                &intent.reserve_key,
                            )
                            .await?;
                        p.upload_evidence_file(
                            &set.id,
                            &reservation,
                            &intent.file.media_type,
                            &intent.file.bytes,
                        )
                        .await?;
                        let scan = p
                            .scan_evidence_upload_with_key(
                                &reservation.upload_intent_id,
                                &intent.scan_key,
                            )
                            .await?;
                        Ok::<EvidenceStageOutcome, SupportError>(EvidenceStageOutcome {
                            set_id: set.id,
                            purpose: intent.request.purpose,
                            scan_state: scan.state,
                            source_id: scan.source_id,
                        })
                    }
                    .await;
                    fresh(Arc::ptr_eq(&live_port.peek(), &p), outcome.map(Some)).await
                }
                None => Ok(None),
            }
        }
    });
    let got_load = load.read();
    let (load_error, workspace) = match view((*got_load).as_ref()) {
        View::Ready(found) => (None, Some(found.clone())),
        View::Fail(error) => (Some(error.clone()), None),
        View::Wait => (None, None),
    };
    let waiting = (*got_load).is_none();
    let got_bind = bind_submit.read();
    let (bind_receipt, bind_error) = match ((*got_bind).as_ref(), bind_intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let bind_submitting = bind_intent.read().is_some() && (*got_bind).is_none();
    let bind_uncertain = matches!(&bind_error, Some(SupportError::Unavailable(_)));
    let bind_pending_now = bind_intent.read().is_some() && bind_receipt.is_none() && bind_error.is_none();
    let refresh_for_bind = on_refresh.clone();
    let retry_bind = Callback::new(move |_: ()| {
        bind_validation.set(None);
        if bind_uncertain {
            let mut s = bind_submit;
            s.restart();
        } else {
            bind_intent.set(None);
            bind_key.set(String::new());
            let mut s = bind_submit;
            s.restart();
            refresh_for_bind.call(());
        }
    });
    let got_revoke = revoke_submit.read();
    let (revoke_receipt, revoke_error) =
        match ((*got_revoke).as_ref(), revoke_intent.read().clone()) {
            (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
            (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
            _ => (None, None),
        };
    let revoke_submitting = revoke_intent.read().is_some() && (*got_revoke).is_none();
    let revoke_uncertain = matches!(&revoke_error, Some(SupportError::Unavailable(_)));
    let revoke_pending_now = revoke_intent.read().is_some() && revoke_receipt.is_none() && revoke_error.is_none();
    let refresh_for_revoke = on_refresh.clone();
    let retry_revoke = Callback::new(move |_: ()| {
        revoke_validation.set(None);
        if revoke_uncertain {
            let mut s = revoke_submit;
            s.restart();
        } else {
            revoke_intent.set(None);
            revoke_key.set(String::new());
            let mut s = revoke_submit;
            s.restart();
            refresh_for_revoke.call(());
        }
    });
    let got_stage = stage_submit.read();
    let (stage_outcome, stage_error) =
        match ((*got_stage).as_ref(), stage_intent.read().clone()) {
            (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
            (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
            _ => (None, None),
        };
    let stage_submitting = stage_intent.read().is_some() && (*got_stage).is_none();
    let stage_uncertain = matches!(&stage_error, Some(SupportError::Unavailable(_)));
    let stage_pending_now = stage_intent.read().is_some() && stage_outcome.is_none() && stage_error.is_none();
    let refresh_for_stage = on_refresh.clone();
    let retry_stage = Callback::new(move |_: ()| {
        stage_validation.set(None);
        if stage_uncertain {
            let mut s = stage_submit;
            s.restart();
        } else {
            stage_intent.set(None);
            let mut s = stage_submit;
            s.restart();
            refresh_for_stage.call(());
        }
    });
    {
        let outcome_now = stage_outcome.clone();
        let intent_now = stage_intent.read().clone();
        let scope_ticket = scope.read().0.clone();
        use_effect(move || {
            let Some(outcome) = outcome_now.clone() else {
                return;
            };
            if !staged_scan_ready(&outcome.scan_state) {
                return;
            }
            let stamp = match &intent_now {
                Some(intent) => format!(
                    "{}:{}:{}:{}:{}",
                    scope_ticket,
                    intent.create_key,
                    intent.request.purpose.as_str(),
                    intent.file.name,
                    intent.file.len_bytes()
                ),
                None => return,
            };
            if stage_applied.read().clone() != stamp {
                stage_applied.set(stamp);
                set_id.set(outcome.set_id.clone());
            }
        });
    }
    {
        let read_outcome = (*stage_read.read()).clone();
        let picked_now = stage_picked.read().clone();
        use_effect(move || {
            if picked_now.is_none() {
                return;
            }
            match read_outcome.clone() {
                Some(Ok(Some(file))) => {
                    if stage_file.read().as_ref() != Some(&file) {
                        stage_file.set(Some(file));
                    }
                    if stage_pick_error.read().is_some() {
                        stage_pick_error.set(None);
                    }
                }
                Some(Err(message)) => {
                    if stage_pick_error.read().as_deref() != Some(message.as_str()) {
                        stage_pick_error.set(Some(message.clone()));
                    }
                }
                _ => {}
            }
        });
    }
    let retry_load = Callback::new(move |_: ()| {
        let mut r = load;
        r.restart();
    });
    let ready_now = workspace
        .as_ref()
        .is_some_and(|found| evidence_ready(&detail.ticket, found));
    let withdrawable: Vec<String> = workspace
        .as_ref()
        .map(|found| {
            found
                .items
                .iter()
                .filter(|item| item.revoked_at.is_none() && !item.legal_hold)
                .map(|item| item.id.clone())
                .collect()
        })
        .unwrap_or_default();
    let stage_purpose_now = stage_purpose.read().clone();
    let stage_file_now = stage_file.read().clone();
    let stage_pick_error_now = stage_pick_error.read().clone();
    let stage_validation_now = stage_validation.read().clone();
    let stage_outcome_done = stage_outcome.clone();
    let stage_uploads_ready = port.evidence_upload_available();
    let stage_can_share = workspace
        .as_ref()
        .is_some_and(|found| found.can_share);
    let set_now = set_id.read().clone();
    let bind_reason_now = bind_reason.read().clone();
    let bind_validation_now = bind_validation.read().clone();
    let revoke_item_now = revoke_item.read().clone();
    let revoke_reason_now = revoke_reason.read().clone();
    let revoke_validation_now = revoke_validation.read().clone();
    let bind_receipt_done = bind_receipt.clone();
    let revoke_receipt_done = revoke_receipt.clone();
    let detail_for_bind = detail.clone();
    let detail_for_stage = detail.clone();
    let detail_for_revoke = detail.clone();
    let workspace_for_stage = workspace.clone();
    let workspace_for_bind = workspace.clone();
    let workspace_for_revoke = workspace.clone();
    let withdrawable_for_revoke = withdrawable.clone();
    rsx! {
        div { class: "sup-actions", aria_label: "Case evidence",
            p { class: "sup-empty-title", "Support files" }
            p { class: "sup-muted", "Internal evidence stays with authorized Support staff. Binding records a reviewed file set prepared for this case; withdrawing keeps the withdrawal on the case record." }
            if waiting {
                p { class: "sup-muted", "Loading…" }
            }
            if let Some(error) = &load_error {
                {fail_block(error, retry_load)}
            }
            if let Some(found) = &workspace {
                if found.items.is_empty() {
                    p { class: "sup-muted", "No files are bound to this case yet." }
                }
                div { class: "sup-rows",
                    for item in found.items.clone() {
                        div {
                            key: "{item.id}",
                            class: "sup-row",
                            span {
                                span { class: "sup-row-title", "{item.original_name}" }
                                span { class: "sup-row-sub", "{evidence_item_sub(&item)}" }
                            }
                            span { class: "sup-row-tag", "{evidence_item_tag(&item)}" }
                            if let Some(url) = evidence_download(&item, port.evidence_download_url(&item)) {
                                a {
                                    class: "sup-btn sup-btn-ghost",
                                    href: "{url}",
                                    download: "{item.original_name}",
                                    "Download file"
                                }
                            }
                        }
                    }
                }
            }
            if ready_now {
                if let Some(message) = workspace.as_ref().and_then(evidence_share_message) {
                    p { class: "sup-muted", role: "status", "{message}" }
                }
                p { class: "sup-empty-title", "Prepare evidence files" }
                if stage_uploads_ready {
                    label { class: "sup-form-label", for: "sup-evidence-purpose",
                        "File audience to review"
                        select {
                            id: "sup-evidence-purpose",
                            class: "sup-input",
                            value: "{stage_purpose_now}",
                            disabled: stage_submitting || stage_uncertain,
                            onchange: move |event| {
                                if stage_pending_now || stage_uncertain {
                                    return;
                                }
                                stage_purpose.set(event.value());
                                stage_picked.set(None);
                                stage_file.set(None);
                                stage_pick_error.set(None);
                                stage_intent.set(None);
                                stage_validation.set(None);
                                stage_applied.set(String::new());
                            },
                            option { value: "internal_evidence", "Internal Support only" }
                            option {
                                value: "customer_shareable",
                                disabled: !stage_can_share,
                                "Customer-shareable files"
                            }
                        }
                    }
                    label { class: "sup-form-label", for: "sup-evidence-file",
                        "Photo or document (PDF or image, up to 10 MB)"
                        input {
                            id: "sup-evidence-file",
                            class: "sup-input",
                            r#type: "file",
                            accept: ".pdf,.jpg,.jpeg,.png,.webp,.heic,.heif",
                            disabled: stage_submitting,
                            onchange: move |event| {
                                if let Some(data) = event.files().into_iter().next() {
                                    stage_picked.set(Some(data));
                                    let mut read = stage_read;
                                    read.restart();
                                }
                            },
                        }
                    }
                    if let Some(file) = &stage_file_now {
                        p { class: "sup-muted", "{file.name} · {file.bytes.len()} bytes" }
                    }
                    if let Some(message) = &stage_pick_error_now {
                        p { class: "sup-error", role: "alert", "{message}" }
                    }
                    if let Some(message) = &stage_validation_now {
                        p { class: "sup-error", role: "alert", "{message}" }
                    }
                    if stage_uncertain {
                        {outcome_unknown_block()}
                    }
                    if let Some(error) = &stage_error {
                        {fail_block(error, retry_stage)}
                    }
                    if let Some(done) = &stage_outcome_done {
                        p { class: "sup-muted", role: "status", "{evidence_stage_message(done)}" }
                    }
                    if stage_outcome_done
                        .as_ref()
                        .map_or(true, |done| !staged_scan_ready(&done.scan_state))
                    {
                        button {
                            class: "sup-btn sup-btn-ghost",
                            type: "button",
                            disabled: stage_submitting || stage_file_now.is_none(),
                            onclick: move |_| {
                                if stage_pending_now {
                                    return;
                                }
                                let Some(found) = &workspace_for_stage else {
                                    return;
                                };
                                let Some(file) = stage_file.read().clone() else {
                                    return;
                                };
                                match build_evidence_stage(
                                    &detail_for_stage.ticket,
                                    found,
                                    &stage_purpose.read(),
                                    &file,
                                ) {
                                    Ok(request) => {
                                        stage_validation.set(None);
                                        let candidate = EvidenceStageIntent {
                                            request: request.clone(),
                                            file: file.clone(),
                                            create_key: String::new(),
                                            reserve_key: String::new(),
                                            scan_key: String::new(),
                                        };
                                        let held = stage_intent.read().clone();
                                        match held {
                                            Some(prev)
                                                if stage_uncertain
                                                    && same_evidence_stage(&candidate, &prev) =>
                                            {
                                                stage_intent.set(Some(prev));
                                            }
                                            Some(prev)
                                                if stage_uncertain
                                                    && !same_evidence_stage(&candidate, &prev) =>
                                            {
                                                stage_validation.set(Some(
                                                    EDIT_AFTER_UNCERTAIN.to_owned(),
                                                ));
                                                return;
                                            }
                                            _ => {
                                                let seq = stage_seq.read().saturating_add(1);
                                                stage_seq.set(seq);
                                                let Some(create_key) = mint("evidence-create", seq) else {
                                                    stage_validation.set(Some(ENTROPY_ERROR.to_owned()));
                                                    return;
                                                };
                                                let Some(reserve_key) = mint("evidence-reserve", seq) else {
                                                    stage_validation.set(Some(ENTROPY_ERROR.to_owned()));
                                                    return;
                                                };
                                                let Some(scan_key) = mint("evidence-scan", seq) else {
                                                    stage_validation.set(Some(ENTROPY_ERROR.to_owned()));
                                                    return;
                                                };
                                                stage_intent.set(Some(EvidenceStageIntent {
                                                    request,
                                                    file,
                                                    create_key,
                                                    reserve_key,
                                                    scan_key,
                                                }));
                                            }
                                        }
                                        let mut s = stage_submit;
                                        s.restart();
                                    }
                                    Err(message) => stage_validation.set(Some(message)),
                                }
                            },
                            if stage_submitting { "Preparing…" } else { "Prepare evidence file" }
                        }
                    }
                } else {
                    p { class: "sup-muted", "Preparing evidence files is not available in this workspace. Enter a reviewed file set ID below." }
                }
                label { class: "sup-form-label", for: "sup-evidence-set",
                    "Reviewed file set"
                    input {
                        id: "sup-evidence-set",
                        class: "sup-input",
                        value: "{set_now}",
                        oninput: move |event| set_id.set(event.value()),
                    }
                }
                label { class: "sup-form-label", for: "sup-evidence-bind-reason",
                    "Why this evidence belongs to the case"
                    input {
                        id: "sup-evidence-bind-reason",
                        class: "sup-input",
                        value: "{bind_reason_now}",
                        oninput: move |event| bind_reason.set(event.value()),
                    }
                }
                if let Some(message) = &bind_validation_now {
                    p { class: "sup-error", role: "alert", "{message}" }
                }
                if bind_uncertain {
                    {outcome_unknown_block()}
                }
                if let Some(error) = &bind_error {
                    {fail_block(error, retry_bind)}
                }
                if let Some(done) = &bind_receipt_done {
                    div { class: "sup-done", role: "status",
                        p { class: "sup-empty-title", "Evidence bound" }
                        p { class: "sup-muted", "Ticket version {done.version}." }
                        button {
                            class: "sup-btn sup-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                bind_intent.set(None);
                                bind_key.set(String::new());
                                set_id.set(String::new());
                                bind_reason.set(String::new());
                                bind_validation.set(None);
                                let mut s = bind_submit;
                                s.restart();
                                let mut r = load;
                                r.restart();
                                on_refresh.call(());
                            },
                            "Reload record"
                        }
                    }
                } else {
                    button {
                        class: "sup-btn",
                        type: "button",
                        disabled: bind_submitting,
                        onclick: move |_| {
                            if bind_pending_now {
                                return;
                            }
                            let Some(found) = &workspace_for_bind else {
                                return;
                            };
                            match build_bind_evidence(
                                &detail_for_bind.ticket,
                                found,
                                &set_id.read(),
                                &bind_reason.read(),
                            ) {
                                Ok(change) => {
                                    bind_validation.set(None);
                                    let held = bind_intent.read().clone();
                                    match held {
                                        Some(prev)
                                            if bind_uncertain
                                                && !bind_key.read().is_empty()
                                                && same_bind_evidence(&change, &prev) =>
                                        {
                                            bind_intent.set(Some(prev));
                                        }
                                        Some(prev)
                                            if bind_uncertain
                                                && !bind_key.read().is_empty()
                                                && !same_bind_evidence(&change, &prev) =>
                                        {
                                            bind_validation
                                                .set(Some(EDIT_AFTER_UNCERTAIN.to_owned()));
                                            return;
                                        }
                                        _ => {
                                            let next = bind_seq.read().saturating_add(1);
                                            match mint("evidence-bind", next) {
                                                Some(fresh) => {
                                                    bind_seq.set(next);
                                                    bind_key.set(fresh);
                                                }
                                                None => {
                                                    bind_validation
                                                        .set(Some(ENTROPY_ERROR.to_owned()));
                                                    return;
                                                }
                                            }
                                            bind_intent.set(Some(change));
                                        }
                                    }
                                    let mut s = bind_submit;
                                    s.restart();
                                }
                                Err(message) => bind_validation.set(Some(message)),
                            }
                        },
                        "Bind reviewed file set"
                    }
                }
                if !withdrawable_for_revoke.is_empty() {
                    label { class: "sup-form-label", for: "sup-evidence-revoke-item",
                        "Evidence to withdraw"
                        select {
                            id: "sup-evidence-revoke-item",
                            class: "sup-input",
                            value: "{revoke_item_now}",
                            onchange: move |event| revoke_item.set(event.value()),
                            option { value: "", "Choose evidence" }
                            for item_id in withdrawable_for_revoke.clone() {
                                option { key: "{item_id}", value: "{item_id}", "{found_name(&workspace, &item_id)}" }
                            }
                        }
                    }
                    label { class: "sup-form-label", for: "sup-evidence-revoke-reason",
                        "Reason for withdrawing"
                        input {
                            id: "sup-evidence-revoke-reason",
                            class: "sup-input",
                            value: "{revoke_reason_now}",
                            oninput: move |event| revoke_reason.set(event.value()),
                        }
                    }
                    if let Some(message) = &revoke_validation_now {
                        p { class: "sup-error", role: "alert", "{message}" }
                    }
                    if revoke_uncertain {
                        {outcome_unknown_block()}
                    }
                    if let Some(error) = &revoke_error {
                        {fail_block(error, retry_revoke)}
                    }
                    if let Some(done) = &revoke_receipt_done {
                        div { class: "sup-done", role: "status",
                            p { class: "sup-empty-title", "Evidence withdrawn" }
                            p { class: "sup-muted", "Ticket version {done.version}." }
                            button {
                                class: "sup-btn sup-btn-ghost",
                                type: "button",
                                onclick: move |_| {
                                    revoke_intent.set(None);
                                    revoke_key.set(String::new());
                                    revoke_item.set(String::new());
                                    revoke_reason.set(String::new());
                                    revoke_validation.set(None);
                                    let mut s = revoke_submit;
                                    s.restart();
                                    let mut r = load;
                                    r.restart();
                                    on_refresh.call(());
                                },
                                "Reload record"
                            }
                        }
                    } else {
                        button {
                            class: "sup-btn",
                            type: "button",
                            disabled: revoke_submitting,
                            onclick: move |_| {
                                if revoke_pending_now {
                                    return;
                                }
                                let Some(found) = &workspace_for_revoke else {
                                    return;
                                };
                                match build_revoke_evidence(
                                    &detail_for_revoke.ticket,
                                    found,
                                    &revoke_item.read(),
                                    &revoke_reason.read(),
                                ) {
                                    Ok(change) => {
                                        revoke_validation.set(None);
                                        let held = revoke_intent.read().clone();
                                        match held {
                                            Some(prev)
                                                if revoke_uncertain
                                                    && !revoke_key.read().is_empty()
                                                    && same_revoke_evidence(&change, &prev) =>
                                            {
                                                revoke_intent.set(Some(prev));
                                            }
                                            Some(prev)
                                                if revoke_uncertain
                                                    && !revoke_key.read().is_empty()
                                                    && !same_revoke_evidence(&change, &prev) =>
                                            {
                                                revoke_validation
                                                    .set(Some(EDIT_AFTER_UNCERTAIN.to_owned()));
                                                return;
                                            }
                                            _ => {
                                                let next = revoke_seq.read().saturating_add(1);
                                                match mint("evidence-revoke", next) {
                                                    Some(fresh) => {
                                                        revoke_seq.set(next);
                                                        revoke_key.set(fresh);
                                                    }
                                                    None => {
                                                        revoke_validation
                                                            .set(Some(ENTROPY_ERROR.to_owned()));
                                                        return;
                                                    }
                                                }
                                                revoke_intent.set(Some(change));
                                            }
                                        }
                                        let mut s = revoke_submit;
                                        s.restart();
                                    }
                                    Err(message) => revoke_validation.set(Some(message)),
                                }
                            },
                            "Withdraw evidence"
                        }
                    }
                }
            }
        }
    }
}

fn evidence_item_sub(item: &EvidenceItem) -> String {
    let media = if item.media_type.trim().is_empty() {
        "file".to_owned()
    } else {
        item.media_type.clone()
    };
    format!("{media} · {} bytes", item.bytes)
}

fn evidence_item_tag(item: &EvidenceItem) -> &'static str {
    if item.revoked_at.is_some() {
        "Withdrawn"
    } else if item.legal_hold {
        "Legal hold"
    } else {
        "Bound"
    }
}

pub fn evidence_download(item: &EvidenceItem, url: Option<String>) -> Option<String> {
    if item.revoked_at.is_some() {
        return None;
    }
    url.filter(|value| !value.trim().is_empty())
}

fn found_name(workspace: &Option<EvidenceWorkspace>, item_id: &str) -> String {
    workspace
        .as_ref()
        .and_then(|found| found.items.iter().find(|item| item.id == item_id))
        .map(|item| item.original_name.clone())
        .unwrap_or_else(|| item_id.to_owned())
}



fn sla_policy_create_panel(port: Arc<dyn SupportPort>, on_refresh: Callback<()>) -> Element {
    let mut name = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut timezone = use_signal(String::new);
    let mut opens = use_signal(|| "09:00".to_owned());
    let mut closes = use_signal(|| "17:00".to_owned());
    let mut target = use_signal(|| "480".to_owned());
    let mut holidays = use_signal(String::new);
    let mut pause = use_signal(|| false);
    let mut weekdays = use_signal(|| vec![false, true, true, true, true, true, false]);
    let mut intent = use_signal(|| None::<CreateSlaPolicy>);
    let mut held_port = use_signal(|| None::<Arc<dyn SupportPort>>);
    let mut key = use_signal(String::new);
    let mut kept_key = use_signal(String::new);
    let mut kept_intent = use_signal(|| None::<CreateSlaPolicy>);
    let mut seq = use_signal(|| 0u64);
    let mut validation = use_signal(|| None::<String>);
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
    }
    let submit = use_resource(move || async move {
        let p = live_port.peek().clone();
        let held_input = intent.peek().clone();
        match held_input {
            Some(input) => {
                let held = key.peek().clone();
                let done = p.create_sla_policy_with_key(&input, &held).await.map(Some);
                fresh(Arc::ptr_eq(&live_port.peek(), &p), done).await
            }
            None => Ok(None),
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let pending_now =
        mutation_in_flight(intent.read().is_some(), receipt.is_some() || submit_error.is_some());
    let held_same_port = held_port_same(&held_port.read().clone(), &live_port.peek());
    let name_now = name.read().clone();
    let reason_now = reason.read().clone();
    let timezone_now = timezone.read().clone();
    let opens_now = opens.read().clone();
    let closes_now = closes.read().clone();
    let target_now = target.read().clone();
    let holidays_now = holidays.read().clone();
    let pause_now = *pause.read();
    let weekday_now = weekdays.read().clone();
    let validation_now = validation.read().clone();
    let receipt_done = receipt.clone();
    let refresh_for_retry = on_refresh.clone();
    let held_uncertain = matches!(&submit_error, Some(SupportError::Unavailable(_)));
    let retry_submit = Callback::new(move |_: ()| {
        validation.set(None);
        if held_retry_ok(held_uncertain, held_same_port) {
            let mut s = submit;
            s.restart();
        } else {
            intent.set(None);
            held_port.set(None);
            key.set(String::new());
            kept_key.set(String::new());
            kept_intent.set(None);
            let mut s = submit;
            s.restart();
            refresh_for_retry.call(());
        }
    });
    rsx! {
        section { class: "sup-card", aria_label: "Draft a resolution-time policy",
            h2 { class: "sup-h2", "Draft a resolution-time policy" }
            p { class: "sup-muted", "Another Company Support manager must approve the draft before it can be attached to a case." }
            label { class: "sup-form-label", for: "sup-sla-new-name",
                "Policy name"
                input {
                    id: "sup-sla-new-name",
                    class: "sup-input",
                    value: "{name_now}",
                    oninput: move |event| name.set(event.value()),
                }
            }
            label { class: "sup-form-label", for: "sup-sla-new-timezone",
                "Timezone"
                input {
                    id: "sup-sla-new-timezone",
                    class: "sup-input",
                    placeholder: "Asia/Bangkok",
                    value: "{timezone_now}",
                    oninput: move |event| timezone.set(event.value()),
                }
            }
            p { class: "sup-form-label", "Working days" }
            for index in 0..7usize {
                label { key: "{index}", class: "sup-form-label", for: "sup-sla-weekday-{index}",
                    input {
                        id: "sup-sla-weekday-{index}",
                        class: "sup-check",
                        type: "checkbox",
                        checked: weekday_now[index],
                        onclick: move |_| {
                            let mut days = weekdays.read().clone();
                            days[index] = !days[index];
                            weekdays.set(days);
                        },
                    }
                    "{weekday_name(index as i64)}"
                }
            }
            label { class: "sup-form-label", for: "sup-sla-new-opens",
                "Opens at (HH:MM)"
                input {
                    id: "sup-sla-new-opens",
                    class: "sup-input",
                    placeholder: "09:00",
                    value: "{opens_now}",
                    oninput: move |event| opens.set(event.value()),
                }
            }
            label { class: "sup-form-label", for: "sup-sla-new-closes",
                "Closes at (HH:MM)"
                input {
                    id: "sup-sla-new-closes",
                    class: "sup-input",
                    placeholder: "17:00",
                    value: "{closes_now}",
                    oninput: move |event| closes.set(event.value()),
                }
            }
            label { class: "sup-form-label", for: "sup-sla-new-target",
                "Resolution target (working minutes)"
                input {
                    id: "sup-sla-new-target",
                    class: "sup-input",
                    type: "number",
                    value: "{target_now}",
                    oninput: move |event| target.set(event.value()),
                }
            }
            label { class: "sup-form-label", for: "sup-sla-new-pause",
                input {
                    id: "sup-sla-new-pause",
                    class: "sup-check",
                    type: "checkbox",
                    checked: pause_now,
                    onclick: move |_| {
                        let now = *pause.read();
                        pause.set(!now);
                    },
                }
                "Pause while waiting for customer information"
            }
            label { class: "sup-form-label", for: "sup-sla-new-holidays",
                "Holidays (YYYY-MM-DD, space separated)"
                input {
                    id: "sup-sla-new-holidays",
                    class: "sup-input",
                    value: "{holidays_now}",
                    oninput: move |event| holidays.set(event.value()),
                }
            }
            label { class: "sup-form-label", for: "sup-sla-new-reason",
                "Evidence and reason"
                input {
                    id: "sup-sla-new-reason",
                    class: "sup-input",
                    value: "{reason_now}",
                    oninput: move |event| reason.set(event.value()),
                }
            }
            if let Some(message) = &validation_now {
                p { class: "sup-error", role: "alert", "{message}" }
            }
            if held_uncertain {
                {outcome_unknown_block()}
            }
            if let Some(error) = &submit_error {
                {fail_block(error, retry_submit)}
            }
            if let Some(done) = &receipt_done {
                div { class: "sup-done", role: "status",
                    p { class: "sup-empty-title", "Draft policy created" }
                    p { class: "sup-muted", "{done.id} (version {done.version}). Another Company Support manager must approve it before it can be attached." }
                    button {
                        class: "sup-btn sup-btn-ghost",
                        type: "button",
                        onclick: move |_| {
                            kept_key.set(key.read().clone());
                            kept_intent.set(intent.read().clone());
                            intent.set(None);
                            key.set(String::new());
                            validation.set(None);
                            let mut s = submit;
                            s.restart();
                            on_refresh.call(());
                        },
                        "Reload policies"
                    }
                }
            } else {
                button {
                    class: "sup-btn",
                    type: "button",
                    disabled: submitting,
                    onclick: move |_| {
                        if pending_now {
                            return;
                        }
                        let Some(opens_at) = time_minutes(&opens.read()) else {
                            validation.set(Some(
                                "Choose opening and closing times as HH:MM.".to_owned(),
                            ));
                            return;
                        };
                        let Some(closes_at) = time_minutes(&closes.read()) else {
                            validation.set(Some(
                                "Choose opening and closing times as HH:MM.".to_owned(),
                            ));
                            return;
                        };
                        let Ok(target_minutes) = target.read().trim().parse::<i64>() else {
                            validation.set(Some(
                                "Choose a resolution target between one minute and twenty working days."
                                    .to_owned(),
                            ));
                            return;
                        };
                        let days: Vec<i64> = weekdays
                            .read()
                            .iter()
                            .enumerate()
                            .filter(|(_, on)| **on)
                            .map(|(index, _)| index as i64)
                            .collect();
                        match build_create_sla_policy(
                            &name.read(),
                            &reason.read(),
                            &timezone.read(),
                            &days,
                            opens_at,
                            closes_at,
                            &holidays.read(),
                            target_minutes,
                            *pause.read(),
                        ) {
                            Ok(input) => {
                                validation.set(None);
                                let live_key = key.read().clone();
                                let live_intent = intent.read().clone();
                                let held_key = kept_key.read().clone();
                                let held_intent = kept_intent.read().clone();
                                let plan = if held_same_port {
                                    key_plan(
                                        held_uncertain,
                                        &live_key,
                                        live_intent.as_ref(),
                                        &held_key,
                                        held_intent.as_ref(),
                                        &input,
                                        same_create_sla_policy,
                                        false,
                                    )
                                } else if uncertain_port_changed(
                                    held_uncertain,
                                    held_same_port,
                                ) {
                                    KeyPlan::BlockEdit
                                } else {
                                    KeyPlan::Mint
                                };
                                match plan {
                                    KeyPlan::BlockEdit => {
                                        validation
                                            .set(Some(EDIT_AFTER_UNCERTAIN.to_owned()));
                                        return;
                                    }
                                    KeyPlan::ReuseLive => {}
                                    KeyPlan::ReuseKept => {
                                        key.set(held_key);
                                    }
                                    KeyPlan::Mint => {
                                        let next = seq.read().saturating_add(1);
                                        match mint("sla-policy-create", next) {
                                            Some(fresh) => {
                                                seq.set(next);
                                                key.set(fresh.clone());
                                                kept_key.set(fresh);
                                                kept_intent.set(Some(input.clone()));
                                            }
                                            None => {
                                                validation.set(Some(ENTROPY_ERROR.to_owned()));
                                                return;
                                            }
                                        }
                                    }
                                }
                                held_port.set(Some(live_port.read().clone()));
                                intent.set(Some(input));
                                let mut s = submit;
                                s.restart();
                            }
                            Err(message) => validation.set(Some(message)),
                        }
                    },
                    "Create policy for independent review"
                }
            }
        }
    }
}

fn sla_policy_detail_block(
    port: Arc<dyn SupportPort>,
    detail: SlaPolicyDetail,
    workspace: Option<SlaWorkspace>,
    on_refresh: Callback<()>,
) -> Element {
    let days_line: String = detail
        .spec
        .calendar
        .weekdays
        .iter()
        .map(|day| weekday_name(*day))
        .collect::<Vec<String>>()
        .join(", ");
    let opens_line = clock_label(detail.spec.calendar.opens_at_minute);
    let closes_line = clock_label(detail.spec.calendar.closes_at_minute);
    let holidays_line = if detail.spec.calendar.holidays.is_empty() {
        "None recorded".to_owned()
    } else {
        detail.spec.calendar.holidays.join(", ")
    };
    let pause_line = if detail.spec.pause_while_waiting {
        "Waiting for customer pauses the clock"
    } else {
        "Clock continues while waiting for customer"
    };
    let approved = sla_policy_approved_line(&detail);
    let created = expiry_label(detail.created_at);
    let updated = expiry_label(detail.updated_at);
    let record = workspace
        .as_ref()
        .and_then(|ws| ws.policies.iter().find(|item| item.id == detail.id).cloned());
    rsx! {
        div { class: "sup-actions", aria_label: "Resolution-time policy",
            p { class: "sup-empty-title", "{detail.name} · {detail.status}" }
            p { class: "sup-muted", "{detail.spec.target_minutes} working minutes · {detail.spec.calendar.timezone} · Working days {days_line}" }
            p { class: "sup-muted", "{pause_line} · Hours {opens_line}–{closes_line} · Holidays: {holidays_line}" }
            dl { class: "sup-fields",
                div { class: "sup-field", dt { "Status" } dd { "{detail.status}" } }
                div { class: "sup-field", dt { "Version" } dd { "{detail.version}" } }
                div { class: "sup-field", dt { "Created by" } dd { "{detail.created_by}" } }
                div { class: "sup-field", dt { "Approval" } dd { "{approved}" } }
                div { class: "sup-field", dt { "Created" } dd { "{created}" } }
                div { class: "sup-field", dt { "Updated" } dd { "{updated}" } }
            }
            if let Some(ws) = workspace {
                if let Some(found) = record {
                    SlaPolicyDecisionPanel {
                        key: "policy-{found.id}-v{found.version}",
                        port: TicketPort(port),
                        workspace: ws,
                        policy: found,
                        on_refresh,
                    }
                } else {
                    p { class: "sup-muted", "This policy is not in the current workspace decisions." }
                }
            }
        }
    }
}

#[component]
fn SlaPolicyDecisionPanel(
    port: TicketPort,
    workspace: SlaWorkspace,
    policy: SlaPolicyRecord,
    on_refresh: Callback<()>,
) -> Element {
    sla_policy_decision_panel(port.0, workspace, policy, on_refresh)
}

fn sla_policy_decision_panel(
    port: Arc<dyn SupportPort>,
    workspace: SlaWorkspace,
    policy: SlaPolicyRecord,
    on_refresh: Callback<()>,
) -> Element {
    let can_approve_start = policy.can_approve;
    let mut decision = use_signal(move || {
        if can_approve_start {
            "approve".to_owned()
        } else {
            "retire".to_owned()
        }
    });
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<SlaPolicyChangeInput>);
    let mut held_port = use_signal(|| None::<Arc<dyn SupportPort>>);
    let mut key = use_signal(String::new);
    let mut seq = use_signal(|| 0u64);
    let mut validation = use_signal(|| None::<String>);
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
    }
    let policy_id = policy.id.clone();
    let submit = use_resource(move || {
        let policy_id = policy_id.clone();
        async move {
            let p = live_port.peek().clone();
            let policy_id = policy_id.clone();
            let held_change = intent.peek().clone();
            match held_change {
                Some(change) => {
                    let held = key.peek().clone();
                    let done = p
                        .change_sla_policy_with_key(&policy_id, &change, &held)
                        .await
                        .map(Some);
                    fresh(Arc::ptr_eq(&live_port.peek(), &p), done).await
                }
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let pending_now =
        mutation_in_flight(intent.read().is_some(), receipt.is_some() || submit_error.is_some());
    let held_same_port = held_port_same(&held_port.read().clone(), &live_port.peek());
    let decision_now = decision.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let receipt_done = receipt.clone();
    let held_uncertain = matches!(&submit_error, Some(SupportError::Unavailable(_)));
    let refresh_for_retry = on_refresh.clone();
    let retry_submit = Callback::new(move |_: ()| {
        validation.set(None);
        if held_retry_ok(held_uncertain, held_same_port) {
            let mut s = submit;
            s.restart();
        } else {
            intent.set(None);
            held_port.set(None);
            key.set(String::new());
            let mut s = submit;
            s.restart();
            refresh_for_retry.call(());
        }
    });
    let workspace_for_submit = workspace.clone();
    let policy_for_submit = policy.clone();
    let can_decide = workspace.can_manage && policy.status != "retired";
    let decision_id = format!("sup-sla-decision-{}", policy.id);
    let reason_id = format!("sup-sla-reason-{}", policy.id);
    let days_line: String = policy
        .spec
        .calendar
        .weekdays
        .iter()
        .map(|day| weekday_name(*day))
        .collect::<Vec<String>>()
        .join(", ");
    let opens_line = clock_label(policy.spec.calendar.opens_at_minute);
    let closes_line = clock_label(policy.spec.calendar.closes_at_minute);
    let holidays_line = if policy.spec.calendar.holidays.is_empty() {
        "None recorded".to_owned()
    } else {
        policy.spec.calendar.holidays.join(", ")
    };
    let pause_line = if policy.spec.pause_while_waiting {
        "Waiting for customer pauses the clock"
    } else {
        "Clock continues while waiting for customer"
    };
    rsx! {
        div { class: "sup-actions", aria_label: "Policy decision",
            p { class: "sup-empty-title", "{policy.name} · {policy.status}" }
            p { class: "sup-muted", "{policy.spec.target_minutes} working minutes · {policy.spec.calendar.timezone} · Working days {days_line}" }
            p { class: "sup-muted", "{pause_line} · Hours {opens_line}–{closes_line} · Holidays: {holidays_line}" }
            if policy.status == "retired" {
                p { class: "sup-muted", role: "status", "This policy is retired for future cases. Existing case clocks keep their approved snapshot." }
            } else if !can_decide {
                p { class: "sup-muted", "Only a Company Support manager can record a policy decision." }
            } else {
                label { class: "sup-form-label", for: "{decision_id}",
                    "Policy decision"
                    select {
                        id: "{decision_id}",
                        class: "sup-input",
                        value: "{decision_now}",
                        onchange: move |event| decision.set(event.value()),
                        if policy.can_approve {
                            option { value: "approve", "Approve policy" }
                        }
                        option { value: "retire", "Retire for future cases" }
                    }
                }
                label { class: "sup-form-label", for: "{reason_id}",
                    "Evidence and reason"
                    input {
                        id: "{reason_id}",
                        class: "sup-input",
                        value: "{reason_now}",
                        oninput: move |event| reason.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "sup-error", role: "alert", "{message}" }
                }
                if held_uncertain {
                    {outcome_unknown_block()}
                }
                if let Some(error) = &submit_error {
                    {fail_block(error, retry_submit)}
                }
                if let Some(done) = &receipt_done {
                    div { class: "sup-done", role: "status",
                        p { class: "sup-empty-title", "Policy decision recorded" }
                        p { class: "sup-muted", "Policy version {done.version}." }
                        button {
                            class: "sup-btn sup-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                intent.set(None);
                                key.set(String::new());
                                reason.set(String::new());
                                validation.set(None);
                                let mut s = submit;
                                s.restart();
                                on_refresh.call(());
                            },
                            "Reload policies"
                        }
                    }
                } else {
                    button {
                        class: "sup-btn",
                        type: "button",
                        disabled: submitting,
                        onclick: move |_| {
                            if pending_now {
                                return;
                            }
                            match build_sla_policy_change(
                                &workspace_for_submit,
                                &policy_for_submit,
                                decision.read().as_str() == "approve",
                                &reason.read(),
                            ) {
                                Ok(change) => {
                                    validation.set(None);
                                    let held = intent.read().clone();
                                    match held {
                                        Some(prev)
                                            if held_uncertain
                                                && held_same_port
                                                && !key.read().is_empty()
                                                && same_sla_policy_change(&change, &prev) =>
                                        {
                                            intent.set(Some(prev));
                                        }
                                        Some(_)
                                            if uncertain_port_changed(
                                                held_uncertain,
                                                held_same_port,
                                            ) && !key.read().is_empty() =>
                                        {
                                            validation.set(Some(EDIT_AFTER_UNCERTAIN.to_owned()));
                                            return;
                                        }
                                        Some(prev)
                                            if held_uncertain
                                                && held_same_port
                                                && !key.read().is_empty()
                                                && !same_sla_policy_change(&change, &prev) =>
                                        {
                                            validation.set(Some(EDIT_AFTER_UNCERTAIN.to_owned()));
                                            return;
                                        }
                                        _ => {
                                            let next = seq.read().saturating_add(1);
                                            match mint("sla-policy-change", next) {
                                                Some(fresh) => {
                                                    seq.set(next);
                                                    key.set(fresh);
                                                }
                                                None => {
                                                    validation.set(Some(
                                                        ENTROPY_ERROR.to_owned(),
                                                    ));
                                                    return;
                                                }
                                            }
                                            intent.set(Some(change));
                                        }
                                    }
                                    held_port.set(Some(live_port.read().clone()));
                                    let mut s = submit;
                                    s.restart();
                                }
                                Err(message) => validation.set(Some(message)),
                            }
                        },
                        "Record policy decision"
                    }
                }
            }
        }
    }
}

#[component]
fn SlaAlertPanel(
    port: TicketPort,
    alert: SlaAlert,
    on_refresh: Callback<()>,
    on_open: Callback<String>,
) -> Element {
    sla_alert_panel(port.0, alert, on_refresh, on_open)
}

fn sla_alert_panel(
    port: Arc<dyn SupportPort>,
    alert: SlaAlert,
    on_refresh: Callback<()>,
    on_open: Callback<String>,
) -> Element {
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<SlaAcknowledge>);
    let mut held_port = use_signal(|| None::<Arc<dyn SupportPort>>);
    let mut key = use_signal(String::new);
    let mut seq = use_signal(|| 0u64);
    let mut validation = use_signal(|| None::<String>);
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
    }
    let alert_id = alert.id.clone();
    let submit = use_resource(move || {
        let alert_id = alert_id.clone();
        async move {
            let p = live_port.peek().clone();
            let alert_id = alert_id.clone();
            let held_input = intent.peek().clone();
            match held_input {
                Some(input) => {
                    let held = key.peek().clone();
                    let done = p
                        .acknowledge_sla_with_key(&alert_id, &input, &held)
                        .await
                        .map(Some);
                    fresh(Arc::ptr_eq(&live_port.peek(), &p), done).await
                }
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let pending_now =
        mutation_in_flight(intent.read().is_some(), receipt.is_some() || submit_error.is_some());
    let held_same_port = held_port_same(&held_port.read().clone(), &live_port.peek());
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let receipt_done = receipt.clone();
    let held_uncertain = matches!(&submit_error, Some(SupportError::Unavailable(_)));
    let refresh_for_retry = on_refresh.clone();
    let retry_submit = Callback::new(move |_: ()| {
        validation.set(None);
        if held_retry_ok(held_uncertain, held_same_port) {
            let mut s = submit;
            s.restart();
        } else {
            intent.set(None);
            held_port.set(None);
            key.set(String::new());
            let mut s = submit;
            s.restart();
            refresh_for_retry.call(());
        }
    });
    let alert_for_submit = alert.clone();
    let alert_ticket_id = alert.ticket_id.clone();
    let acked = !alert.acknowledged_by.trim().is_empty();
    let title_line = if alert.title.trim().is_empty() {
        alert.ticket_id.clone()
    } else {
        alert.title.clone()
    };
    let breached_line = expiry_label(alert.breached_at);
    let ack_line = if acked {
        "Follow-up responsibility recorded"
    } else {
        "Awaiting Support manager"
    };
    let reason_id = format!("sup-sla-ack-reason-{}", alert.id);
    rsx! {
        div { class: "sup-actions", aria_label: "Target escalation",
            p { class: "sup-empty-title", "Target escalation · {title_line}" }
            p { class: "sup-muted", "Breached {breached_line} · {ack_line}" }
            if !alert_ticket_id.trim().is_empty() {
                button {
                    class: "sup-btn sup-btn-ghost",
                    type: "button",
                    onclick: move |_| on_open.call(alert_ticket_id.clone()),
                    "Open case"
                }
            }
            if !alert.reason.trim().is_empty() {
                p { class: "sup-muted", "{alert.reason}" }
            }
            if acked {
                p { class: "sup-muted", role: "status", "Follow-up responsibility recorded. This keeps the breach history and does not resolve the case." }
            } else if alert.recipients == 0 {
                p { class: "sup-error", role: "alert", "No eligible Support manager. An administrator must assign authorized coverage." }
            } else if !alert.can_ack {
                p { class: "sup-muted", "Awaiting a Support manager who can take responsibility for follow-up." }
            } else {
                p { class: "sup-muted", "Record your follow-up plan. This keeps the breach history and does not resolve the case." }
                label { class: "sup-form-label", for: "{reason_id}",
                    "Evidence and reason"
                    input {
                        id: "{reason_id}",
                        class: "sup-input",
                        value: "{reason_now}",
                        oninput: move |event| reason.set(event.value()),
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "sup-error", role: "alert", "{message}" }
                }
                if held_uncertain {
                    {outcome_unknown_block()}
                }
                if let Some(error) = &submit_error {
                    {fail_block(error, retry_submit)}
                }
                if let Some(done) = &receipt_done {
                    div { class: "sup-done", role: "status",
                        p { class: "sup-empty-title", "Follow-up responsibility recorded" }
                        p { class: "sup-muted", "Escalation version {done.version}." }
                        button {
                            class: "sup-btn sup-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                intent.set(None);
                                key.set(String::new());
                                reason.set(String::new());
                                validation.set(None);
                                let mut s = submit;
                                s.restart();
                                on_refresh.call(());
                            },
                            "Reload escalations"
                        }
                    }
                } else {
                    button {
                        class: "sup-btn",
                        type: "button",
                        disabled: submitting,
                        onclick: move |_| {
                            if pending_now {
                                return;
                            }
                            match build_sla_acknowledge(&alert_for_submit, &reason.read()) {
                                Ok(input) => {
                                    validation.set(None);
                                    let held = intent.read().clone();
                                    match held {
                                        Some(prev)
                                            if held_uncertain
                                                && held_same_port
                                                && !key.read().is_empty()
                                                && same_sla_acknowledge(&input, &prev) =>
                                        {
                                            intent.set(Some(prev));
                                        }
                                        Some(_)
                                            if uncertain_port_changed(
                                                held_uncertain,
                                                held_same_port,
                                            ) && !key.read().is_empty() =>
                                        {
                                            validation.set(Some(EDIT_AFTER_UNCERTAIN.to_owned()));
                                            return;
                                        }
                                        Some(prev)
                                            if held_uncertain
                                                && held_same_port
                                                && !key.read().is_empty()
                                                && !same_sla_acknowledge(&input, &prev) =>
                                        {
                                            validation.set(Some(EDIT_AFTER_UNCERTAIN.to_owned()));
                                            return;
                                        }
                                        _ => {
                                            let next = seq.read().saturating_add(1);
                                            match mint("sla-ack", next) {
                                                Some(fresh) => {
                                                    seq.set(next);
                                                    key.set(fresh);
                                                }
                                                None => {
                                                    validation.set(Some(
                                                        ENTROPY_ERROR.to_owned(),
                                                    ));
                                                    return;
                                                }
                                            }
                                            intent.set(Some(input));
                                        }
                                    }
                                    held_port.set(Some(live_port.read().clone()));
                                    let mut s = submit;
                                    s.restart();
                                }
                                Err(message) => validation.set(Some(message)),
                            }
                        },
                        "Take responsibility for follow-up"
                    }
                }
            }
        }
    }
}

#[component]
fn IncidentCreatePanel(
    port: TicketPort,
    workspace: IncidentWorkspace,
    on_created: Callback<TicketResult>,
) -> Element {
    incident_create_panel(port.0, workspace, on_created)
}

fn incident_create_panel(
    port: Arc<dyn SupportPort>,
    workspace: IncidentWorkspace,
    on_created: Callback<TicketResult>,
) -> Element {
    let mut title = use_signal(String::new);
    let mut impact = use_signal(String::new);
    let mut severity = use_signal(|| "normal".to_owned());
    let mut ticket_id = use_signal(String::new);
    let mut owner = use_signal(String::new);
    let mut due = use_signal(String::new);
    let mut intent = use_signal(|| None::<CreateIncident>);
    let mut held_port = use_signal(|| None::<Arc<dyn SupportPort>>);
    let mut validation = use_signal(|| None::<String>);
    let mut key = use_signal(String::new);
    let mut kept_key = use_signal(String::new);
    let mut kept_intent = use_signal(|| None::<CreateIncident>);
    let mut seq = use_signal(|| 0u64);
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
    }
    let submit = use_resource(move || async move {
        let p = live_port.peek().clone();
        let held_input = intent.peek().clone();
        match held_input {
            Some(input) => {
                let held = key.peek().clone();
                let done = p.create_incident_with_key(&input, &held).await.map(Some);
                fresh(Arc::ptr_eq(&live_port.peek(), &p), done).await
            }
            None => Ok(None),
        }
    });
    let owners = use_resource(move || {
        async move {
            let p = live_port.read().clone();
            let wanted = ticket_id.read().clone();
            if wanted.is_empty() {
                Ok(Vec::new())
            } else {
                let done = match p.get_ticket_detail(&wanted).await {
                    Ok(Some(detail)) => Ok(detail.recipients),
                    Ok(None) => Ok(Vec::new()),
                    Err(error) => Err(error),
                };
                fresh(
                    accept(Arc::ptr_eq(&live_port.peek(), &p), *ticket_id.peek() == wanted),
                    done,
                )
                .await
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let pending_now =
        mutation_in_flight(intent.read().is_some(), receipt.is_some() || submit_error.is_some());
    let held_same_port = held_port_same(&held_port.read().clone(), &live_port.peek());
    let got_owners = owners.read();
    let (owner_list, owners_error, owners_waiting) = match (*got_owners).as_ref() {
        None => (Vec::new(), None, true),
        Some(Ok(list)) => (list.clone(), None, false),
        Some(Err(error)) => (Vec::new(), Some(error.clone()), false),
    };
    let title_now = title.read().clone();
    let impact_now = impact.read().clone();
    let severity_now = severity.read().clone();
    let ticket_now = ticket_id.read().clone();
    let owner_now = owner.read().clone();
    let due_now = due.read().clone();
    let validation_now = validation.read().clone();
    let receipt_done = receipt.clone();
    let mut ticket_options: Vec<(String, String)> = Vec::new();
    for source in &workspace.tickets {
        let label = join_bits(&[&source.title, &source.status]);
        ticket_options.push((source.id.clone(), format!("{label} · v{}", source.version)));
    }
    let sources = workspace.tickets.clone();
    let held_uncertain = matches!(&submit_error, Some(SupportError::Unavailable(_)));
    let retry_submit = Callback::new(move |_: ()| {
        validation.set(None);
        if held_retry_ok(held_uncertain, held_same_port) {
            let mut s = submit;
            s.restart();
        } else {
            intent.set(None);
            held_port.set(None);
            key.set(String::new());
            kept_key.set(String::new());
            kept_intent.set(None);
            let mut s = submit;
            s.restart();
        }
    });
    let owners_retry = Callback::new(move |_: ()| {
        let mut r = owners;
        r.restart();
    });
    rsx! {
        section { class: "sup-card", aria_label: "Declare shared incident",
            h2 { class: "sup-h2", "Declare shared incident" }
            p { class: "sup-muted", "Link a current customer case to a shared incident. Each linked case keeps its own outcome." }
            label { class: "sup-form-label", for: "sup-inc-new-ticket",
                "Customer case"
                select {
                    id: "sup-inc-new-ticket",
                    class: "sup-input",
                    value: "{ticket_now}",
                    onchange: move |event| {
                        ticket_id.set(event.value());
                        owner.set(String::new());
                        let mut r = owners;
                        r.restart();
                    },
                    option { value: "", "Choose customer case" }
                    for (value, label) in ticket_options.clone() {
                        option { key: "{value}", value: "{value}", "{label}" }
                    }
                }
            }
            if owners_waiting && !ticket_now.is_empty() {
                p { class: "sup-muted", "Loading eligible owners…" }
            }
            if let Some(error) = &owners_error {
                {fail_block(error, owners_retry)}
            }
            if !owners_waiting && owners_error.is_none() && !ticket_now.is_empty() && owner_list.is_empty() {
                p { class: "sup-muted", "No eligible incident owner is available for this case." }
            }
            label { class: "sup-form-label", for: "sup-inc-new-title",
                "Incident title"
                input {
                    id: "sup-inc-new-title",
                    class: "sup-input",
                    value: "{title_now}",
                    oninput: move |event| title.set(event.value()),
                }
            }
            label { class: "sup-form-label", for: "sup-inc-new-impact",
                "Customer impact"
                input {
                    id: "sup-inc-new-impact",
                    class: "sup-input",
                    value: "{impact_now}",
                    oninput: move |event| impact.set(event.value()),
                }
            }
            label { class: "sup-form-label", for: "sup-inc-new-severity",
                "Severity"
                select {
                    id: "sup-inc-new-severity",
                    class: "sup-input",
                    value: "{severity_now}",
                    onchange: move |event| severity.set(event.value()),
                    option { value: "normal", "Normal" }
                    option { value: "high", "High" }
                    option { value: "critical", "Critical" }
                }
            }
            label { class: "sup-form-label", for: "sup-inc-new-owner",
                "Incident owner"
                select {
                    id: "sup-inc-new-owner",
                    class: "sup-input",
                    value: "{owner_now}",
                    onchange: move |event| owner.set(event.value()),
                    option { value: "", "Choose eligible owner" }
                    for person in owner_list.clone() {
                        option { key: "{person.id}", value: "{person.id}", "{person.name}" }
                    }
                }
            }
            label { class: "sup-form-label", for: "sup-inc-new-due",
                "Next update due"
                input {
                    id: "sup-inc-new-due",
                    class: "sup-input",
                    type: "date",
                    value: "{due_now}",
                    oninput: move |event| due.set(event.value()),
                }
            }
            if let Some(message) = &validation_now {
                p { class: "sup-error", role: "alert", "{message}" }
            }
            if held_uncertain {
                {outcome_unknown_block()}
            }
            if let Some(error) = &submit_error {
                {fail_block(error, retry_submit)}
            }
            if let Some(done) = receipt_done.clone() {
                div { class: "sup-done", role: "status",
                    p { class: "sup-empty-title", "Incident declared" }
                    p { class: "sup-muted", "New incident {done.id} is {done.status} (version {done.version})." }
                    button {
                        class: "sup-btn sup-btn-ghost",
                        type: "button",
                        onclick: move |_| {
                            kept_key.set(key.read().clone());
                            kept_intent.set(intent.read().clone());
                            intent.set(None);
                            key.set(String::new());
                            validation.set(None);
                            let mut s = submit;
                            s.restart();
                            on_created.call(done.clone());
                        },
                        "Reload incidents"
                    }
                }
            } else {
                button {
                    class: "sup-btn",
                    type: "button",
                    disabled: submitting,
                    onclick: move |_| {
                        if pending_now {
                            return;
                        }
                        let wanted = ticket_id.read().clone();
                        let Some(source) = sources.iter().find(|src| src.id == wanted).cloned() else {
                            validation.set(Some("Choose a current customer case.".to_owned()));
                            return;
                        };
                        match build_create_incident(
                            &source,
                            &title.read(),
                            &impact.read(),
                            &severity.read(),
                            &owner.read(),
                            &due.read(),
                        ) {
                            Ok(input) => {
                                validation.set(None);
                                let live_key = key.read().clone();
                                let live_intent = intent.read().clone();
                                let held_key = kept_key.read().clone();
                                let held_intent = kept_intent.read().clone();
                                let plan = if held_same_port {
                                    key_plan(
                                        held_uncertain,
                                        &live_key,
                                        live_intent.as_ref(),
                                        &held_key,
                                        held_intent.as_ref(),
                                        &input,
                                        same_incident_create,
                                        true,
                                    )
                                } else if uncertain_port_changed(
                                    held_uncertain,
                                    held_same_port,
                                ) {
                                    KeyPlan::BlockEdit
                                } else {
                                    KeyPlan::Mint
                                };
                                match plan {
                                    KeyPlan::BlockEdit => {
                                        validation
                                            .set(Some(EDIT_AFTER_UNCERTAIN.to_owned()));
                                        return;
                                    }
                                    KeyPlan::ReuseLive => {}
                                    KeyPlan::ReuseKept => {
                                        key.set(held_key);
                                    }
                                    KeyPlan::Mint => {
                                        let next = seq.read().saturating_add(1);
                                        match mint("incident", next) {
                                            Some(fresh) => {
                                                seq.set(next);
                                                key.set(fresh.clone());
                                                kept_key.set(fresh);
                                                kept_intent.set(Some(input.clone()));
                                            }
                                            None => {
                                                validation.set(Some(
                                                    ENTROPY_ERROR.to_owned(),
                                                ));
                                                return;
                                            }
                                        }
                                    }
                                }
                                held_port.set(Some(live_port.read().clone()));
                                intent.set(Some(input));
                                let mut s = submit;
                                s.restart();
                            }
                            Err(message) => validation.set(Some(message)),
                        }
                    },
                    "Declare shared incident"
                }
            }
        }
    }
}

#[component]
fn SessionRequestPanel(
    port: TicketPort,
    workspace: SessionWorkspace,
    on_created: Callback<TicketResult>,
) -> Element {
    session_request_panel(port.0, workspace, on_created)
}

fn session_request_panel(
    port: Arc<dyn SupportPort>,
    workspace: SessionWorkspace,
    on_created: Callback<TicketResult>,
) -> Element {
    let mut ticket_id = use_signal(String::new);
    let mut expires = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<CreateSession>);
    let mut held_port = use_signal(|| None::<Arc<dyn SupportPort>>);
    let mut validation = use_signal(|| None::<String>);
    let mut key = use_signal(String::new);
    let mut kept_key = use_signal(String::new);
    let mut kept_intent = use_signal(|| None::<CreateSession>);
    let mut seq = use_signal(|| 0u64);
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
    }
    let submit = use_resource(move || async move {
        let p = live_port.peek().clone();
        let held_input = intent.peek().clone();
        match held_input {
            Some(input) => {
                let held = key.peek().clone();
                let done = p.create_session_with_key(&input, &held).await.map(Some);
                fresh(Arc::ptr_eq(&live_port.peek(), &p), done).await
            }
            None => Ok(None),
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let pending_now =
        mutation_in_flight(intent.read().is_some(), receipt.is_some() || submit_error.is_some());
    let held_same_port = held_port_same(&held_port.read().clone(), &live_port.peek());
    let ticket_now = ticket_id.read().clone();
    let expires_now = expires.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let receipt_done = receipt.clone();
    let mut ticket_options: Vec<(String, String)> = Vec::new();
    for source in &workspace.tickets {
        ticket_options.push((
            source.id.clone(),
            format!("{} · v{}", source.title, source.version),
        ));
    }
    let sources = workspace.tickets.clone();
    let actor_id = workspace.actor_id.clone();
    let held_uncertain = matches!(&submit_error, Some(SupportError::Unavailable(_)));
    let retry_submit = Callback::new(move |_: ()| {
        validation.set(None);
        if held_retry_ok(held_uncertain, held_same_port) {
            let mut s = submit;
            s.restart();
        } else {
            intent.set(None);
            held_port.set(None);
            key.set(String::new());
            kept_key.set(String::new());
            kept_intent.set(None);
            let mut s = submit;
            s.restart();
        }
    });
    rsx! {
        section { class: "sup-card", aria_label: "Request temporary customer context",
            h2 { class: "sup-h2", "Request temporary customer context" }
            p { class: "sup-muted", "Request your own temporary access to an active assigned case. Another Support manager must approve it." }
            label { class: "sup-form-label", for: "sup-session-ticket",
                "Assigned case"
                select {
                    id: "sup-session-ticket",
                    class: "sup-input",
                    value: "{ticket_now}",
                    onchange: move |event| ticket_id.set(event.value()),
                    option { value: "", "Choose an active assigned case" }
                    for (value, label) in ticket_options.clone() {
                        option { key: "{value}", value: "{value}", "{label}" }
                    }
                }
            }
            label { class: "sup-form-label", for: "sup-session-expires",
                "Expires at (UTC, within 8 hours)"
                input {
                    id: "sup-session-expires",
                    class: "sup-input",
                    type: "datetime-local",
                    value: "{expires_now}",
                    oninput: move |event| expires.set(event.value()),
                }
            }
            label { class: "sup-form-label", for: "sup-session-reason",
                "Business reason"
                input {
                    id: "sup-session-reason",
                    class: "sup-input",
                    value: "{reason_now}",
                    oninput: move |event| reason.set(event.value()),
                }
            }
            if let Some(message) = &validation_now {
                p { class: "sup-error", role: "alert", "{message}" }
            }
            if held_uncertain {
                {outcome_unknown_block()}
            }
            if let Some(error) = &submit_error {
                {fail_block(error, retry_submit)}
            }
            if let Some(done) = receipt_done.clone() {
                div { class: "sup-done", role: "status",
                    p { class: "sup-empty-title", "Session requested" }
                    p { class: "sup-muted", "New session {done.id} is {done.status} (version {done.version})." }
                    button {
                        class: "sup-btn sup-btn-ghost",
                        type: "button",
                        onclick: move |_| {
                            kept_key.set(key.read().clone());
                            kept_intent.set(intent.read().clone());
                            intent.set(None);
                            key.set(String::new());
                            validation.set(None);
                            let mut s = submit;
                            s.restart();
                            on_created.call(done.clone());
                        },
                        "Reload sessions"
                    }
                }
            } else {
                button {
                    class: "sup-btn",
                    type: "button",
                    disabled: submitting,
                    onclick: move |_| {
                        if pending_now {
                            return;
                        }
                        let wanted = ticket_id.read().clone();
                        let Some(source) = sources.iter().find(|src| src.id == wanted).cloned() else {
                            validation.set(Some("Choose an active assigned case.".to_owned()));
                            return;
                        };
                        let Some(expires_at) = expiry_ms(&expires.read()) else {
                            validation.set(Some(
                                "Choose an expiry within the next eight hours (UTC).".to_owned(),
                            ));
                            return;
                        };
                        match build_create_session(&source, &actor_id, expires_at, &reason.read()) {
                            Ok(input) => {
                                validation.set(None);
                                let live_key = key.read().clone();
                                let live_intent = intent.read().clone();
                                let held_key = kept_key.read().clone();
                                let held_intent = kept_intent.read().clone();
                                let plan = if held_same_port {
                                    key_plan(
                                        held_uncertain,
                                        &live_key,
                                        live_intent.as_ref(),
                                        &held_key,
                                        held_intent.as_ref(),
                                        &input,
                                        same_session_create,
                                        false,
                                    )
                                } else if uncertain_port_changed(
                                    held_uncertain,
                                    held_same_port,
                                ) {
                                    KeyPlan::BlockEdit
                                } else {
                                    KeyPlan::Mint
                                };
                                match plan {
                                    KeyPlan::BlockEdit => {
                                        validation
                                            .set(Some(EDIT_AFTER_UNCERTAIN.to_owned()));
                                        return;
                                    }
                                    KeyPlan::ReuseLive => {}
                                    KeyPlan::ReuseKept => {
                                        key.set(held_key);
                                    }
                                    KeyPlan::Mint => {
                                        let next = seq.read().saturating_add(1);
                                        match mint("session", next) {
                                            Some(fresh) => {
                                                seq.set(next);
                                                key.set(fresh.clone());
                                                kept_key.set(fresh);
                                                kept_intent.set(Some(input.clone()));
                                            }
                                            None => {
                                                validation.set(Some(
                                                    ENTROPY_ERROR.to_owned(),
                                                ));
                                                return;
                                            }
                                        }
                                    }
                                }
                                held_port.set(Some(live_port.read().clone()));
                                intent.set(Some(input));
                                let mut s = submit;
                                s.restart();
                            }
                            Err(message) => validation.set(Some(message)),
                        }
                    },
                    "Request session"
                }
            }
        }
    }
}

#[component]
fn TicketCreatePanel(
    port: TicketPort,
    workspace: TicketWorkspace,
    on_created: Callback<TicketResult>,
) -> Element {
    ticket_create_panel(port.0, workspace, on_created)
}

fn ticket_create_panel(
    port: Arc<dyn SupportPort>,
    workspace: TicketWorkspace,
    on_created: Callback<TicketResult>,
) -> Element {
    let mut g_title = use_signal(String::new);
    let mut g_issue = use_signal(String::new);
    let mut g_intent = use_signal(|| None::<CreateTicket>);
    let mut g_held_port = use_signal(|| None::<Arc<dyn SupportPort>>);
    let mut g_validation = use_signal(|| None::<String>);
    let mut g_key = use_signal(String::new);
    let mut g_kept_key = use_signal(String::new);
    let mut g_kept_intent = use_signal(|| None::<CreateTicket>);
    let mut g_seq = use_signal(|| 0u64);
    let mut o_source = use_signal(String::new);
    let mut o_owner = use_signal(String::new);
    let mut o_due = use_signal(String::new);
    let mut o_title = use_signal(String::new);
    let mut o_issue = use_signal(String::new);
    let mut o_intent = use_signal(|| None::<CreateTicket>);
    let mut o_held_port = use_signal(|| None::<Arc<dyn SupportPort>>);
    let mut o_validation = use_signal(|| None::<String>);
    let mut o_key = use_signal(String::new);
    let mut o_kept_key = use_signal(String::new);
    let mut o_kept_intent = use_signal(|| None::<CreateTicket>);
    let mut o_seq = use_signal(|| 0u64);
    let mut s_kind = use_signal(String::new);
    let mut s_id = use_signal(String::new);
    let mut s_version = use_signal(String::new);
    let mut s_title = use_signal(String::new);
    let mut s_issue = use_signal(String::new);
    let mut s_intent = use_signal(|| None::<CreateTicket>);
    let mut s_held_port = use_signal(|| None::<Arc<dyn SupportPort>>);
    let mut s_validation = use_signal(|| None::<String>);
    let mut s_key = use_signal(String::new);
    let mut s_kept_key = use_signal(String::new);
    let mut s_kept_intent = use_signal(|| None::<CreateTicket>);
    let mut s_seq = use_signal(|| 0u64);
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
    }
    let g_submit = use_resource(move || async move {
        let p = live_port.peek().clone();
        let held_input = g_intent.peek().clone();
        match held_input {
            Some(input) => {
                let held = g_key.peek().clone();
                let done = p.create_ticket_with_key(&input, &held).await.map(Some);
                fresh(Arc::ptr_eq(&live_port.peek(), &p), done).await
            }
            None => Ok(None),
        }
    });
    let o_submit = use_resource(move || async move {
        let p = live_port.peek().clone();
        let held_input = o_intent.peek().clone();
        match held_input {
            Some(input) => {
                let held = o_key.peek().clone();
                let done = p.create_ticket_with_key(&input, &held).await.map(Some);
                fresh(Arc::ptr_eq(&live_port.peek(), &p), done).await
            }
            None => Ok(None),
        }
    });
    let s_submit = use_resource(move || async move {
        let p = live_port.peek().clone();
        let held_input = s_intent.peek().clone();
        match held_input {
            Some(input) => {
                let held = s_key.peek().clone();
                let done = p.create_ticket_with_key(&input, &held).await.map(Some);
                fresh(Arc::ptr_eq(&live_port.peek(), &p), done).await
            }
            None => Ok(None),
        }
    });
    let recips = use_resource(move || {
        async move {
            let p = live_port.read().clone();
            let wanted = o_source.read().clone();
            if wanted.is_empty() {
                Ok(Vec::new())
            } else {
                let done = p.list_order_recipients(&wanted).await;
                fresh(
                    accept(Arc::ptr_eq(&live_port.peek(), &p), *o_source.peek() == wanted),
                    done,
                )
                .await
            }
        }
    });
    let got_g = g_submit.read();
    let (g_receipt, g_error) = match ((*got_g).as_ref(), g_intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let g_submitting = g_intent.read().is_some() && (*got_g).is_none();
    let g_pending_now =
        mutation_in_flight(g_intent.read().is_some(), g_receipt.is_some() || g_error.is_some());
    let g_held_same_port = held_port_same(&g_held_port.read().clone(), &live_port.peek());
    let got_o = o_submit.read();
    let (o_receipt, o_error) = match ((*got_o).as_ref(), o_intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let o_submitting = o_intent.read().is_some() && (*got_o).is_none();
    let o_pending_now =
        mutation_in_flight(o_intent.read().is_some(), o_receipt.is_some() || o_error.is_some());
    let o_held_same_port = held_port_same(&o_held_port.read().clone(), &live_port.peek());
    let got_s = s_submit.read();
    let (s_receipt, s_error) = match ((*got_s).as_ref(), s_intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let s_submitting = s_intent.read().is_some() && (*got_s).is_none();
    let s_pending_now =
        mutation_in_flight(s_intent.read().is_some(), s_receipt.is_some() || s_error.is_some());
    let s_held_same_port = held_port_same(&s_held_port.read().clone(), &live_port.peek());
    let got_recips = recips.read();
    let (order_recipients, recips_error, recips_waiting) = match (*got_recips).as_ref() {
        None => (Vec::new(), None, true),
        Some(Ok(list)) => (list.clone(), None, false),
        Some(Err(error)) => (Vec::new(), Some(error.clone()), false),
    };
    let g_title_now = g_title.read().clone();
    let g_issue_now = g_issue.read().clone();
    let g_validation_now = g_validation.read().clone();
    let o_source_now = o_source.read().clone();
    let o_owner_now = o_owner.read().clone();
    let o_due_now = o_due.read().clone();
    let o_title_now = o_title.read().clone();
    let o_issue_now = o_issue.read().clone();
    let o_validation_now = o_validation.read().clone();
    let s_kind_now = s_kind.read().clone();
    let s_id_now = s_id.read().clone();
    let s_version_now = s_version.read().clone();
    let s_title_now = s_title.read().clone();
    let s_issue_now = s_issue.read().clone();
    let s_validation_now = s_validation.read().clone();
    let g_receipt_done = g_receipt.clone();
    let o_receipt_done = o_receipt.clone();
    let s_receipt_done = s_receipt.clone();
    let created_for_source = on_created.clone();
    let mut source_options: Vec<(String, String)> = Vec::new();
    for source in &workspace.sources {
        let label = join_bits(&[&source.number, &source.customer_name]);
        source_options.push((source.id.clone(), format!("{label} · v{}", source.version)));
    }
    let order_sources = workspace.sources.clone();
    let created_for_general = on_created.clone();
    let g_held_uncertain = matches!(&g_error, Some(SupportError::Unavailable(_)));
    let o_held_uncertain = matches!(&o_error, Some(SupportError::Unavailable(_)));
    let s_held_uncertain = matches!(&s_error, Some(SupportError::Unavailable(_)));
    let g_retry = Callback::new(move |_: ()| {
        g_validation.set(None);
        if held_retry_ok(g_held_uncertain, g_held_same_port) {
            let mut s = g_submit;
            s.restart();
        } else {
            g_intent.set(None);
            g_held_port.set(None);
            g_key.set(String::new());
            g_kept_key.set(String::new());
            g_kept_intent.set(None);
            let mut s = g_submit;
            s.restart();
        }
    });
    let o_retry = Callback::new(move |_: ()| {
        o_validation.set(None);
        if held_retry_ok(o_held_uncertain, o_held_same_port) {
            let mut s = o_submit;
            s.restart();
        } else {
            o_intent.set(None);
            o_held_port.set(None);
            o_key.set(String::new());
            o_kept_key.set(String::new());
            o_kept_intent.set(None);
            let mut s = o_submit;
            s.restart();
        }
    });
    let s_retry = Callback::new(move |_: ()| {
        s_validation.set(None);
        if held_retry_ok(s_held_uncertain, s_held_same_port) {
            let mut s = s_submit;
            s.restart();
        } else {
            s_intent.set(None);
            s_held_port.set(None);
            s_key.set(String::new());
            s_kept_key.set(String::new());
            s_kept_intent.set(None);
            let mut s = s_submit;
            s.restart();
        }
    });
    let recips_retry = Callback::new(move |_: ()| {
        let mut r = recips;
        r.restart();
    });
    rsx! {
        div {
            if workspace.can_create {
                section { class: "sup-card", aria_label: "Report an issue",
                    h2 { class: "sup-h2", "Report an issue" }
                    p { class: "sup-muted", "Describe what happened. Support triage will choose the owner and follow-up date." }
                    label { class: "sup-form-label", for: "sup-new-title",
                        "Issue title"
                        input {
                            id: "sup-new-title",
                            class: "sup-input",
                            value: "{g_title_now}",
                            oninput: move |event| g_title.set(event.value()),
                        }
                    }
                    label { class: "sup-form-label", for: "sup-new-issue",
                        "What happened?"
                        input {
                            id: "sup-new-issue",
                            class: "sup-input",
                            value: "{g_issue_now}",
                            oninput: move |event| g_issue.set(event.value()),
                        }
                    }
                    if let Some(message) = &g_validation_now {
                        p { class: "sup-error", role: "alert", "{message}" }
                    }
                    if g_held_uncertain {
                        {outcome_unknown_block()}
                    }
                    if let Some(error) = &g_error {
                        {fail_block(error, g_retry)}
                    }
                    if let Some(done) = g_receipt_done.clone() {
                        div { class: "sup-done", role: "status",
                            p { class: "sup-empty-title", "Ticket created" }
                            p { class: "sup-muted", "New ticket {done.id} is {done.status} (version {done.version})." }
                            button {
                                class: "sup-btn sup-btn-ghost",
                                type: "button",
                                onclick: move |_| {
                                    g_kept_key.set(g_key.read().clone());
                                    g_kept_intent.set(g_intent.read().clone());
                                    g_intent.set(None);
                                    g_key.set(String::new());
                                    g_validation.set(None);
                                    let mut s = g_submit;
                                    s.restart();
                                    created_for_general.call(done.clone());
                                },
                                "Reload tickets"
                            }
                        }
                    } else {
                        button {
                            class: "sup-btn",
                            type: "button",
                            disabled: g_submitting,
                            onclick: move |_| {
                                if g_pending_now {
                                    return;
                                }
                                match build_create_general(&g_title.read(), &g_issue.read()) {
                                    Ok(input) => {
                                        g_validation.set(None);
                                        let live_key = g_key.read().clone();
                                        let live_intent = g_intent.read().clone();
                                        let kept_key = g_kept_key.read().clone();
                                        let kept_intent = g_kept_intent.read().clone();
                                        let plan = if g_held_same_port {
                                            ticket_key_plan(
                                                g_held_uncertain,
                                                &live_key,
                                                live_intent.as_ref(),
                                                &kept_key,
                                                kept_intent.as_ref(),
                                                &input,
                                            )
                                        } else if uncertain_port_changed(
                                            g_held_uncertain,
                                            g_held_same_port,
                                        ) {
                                            TicketKeyPlan::BlockEdit
                                        } else {
                                            TicketKeyPlan::Mint
                                        };
                                        match plan {
                                            TicketKeyPlan::BlockEdit => {
                                                g_validation.set(Some(
                                                    EDIT_AFTER_UNCERTAIN.to_owned(),
                                                ));
                                                return;
                                            }
                                            TicketKeyPlan::ReuseLive => {}
                                            TicketKeyPlan::ReuseKept => {
                                                g_key.set(kept_key);
                                            }
                                            TicketKeyPlan::Mint => {
                                                let next = g_seq.read().saturating_add(1);
                                                match mint("ticket", next) {
                                                    Some(fresh) => {
                                                        g_seq.set(next);
                                                        g_key.set(fresh.clone());
                                                        g_kept_key.set(fresh);
                                                        g_kept_intent
                                                            .set(Some(input.clone()));
                                                    }
                                                    None => {
                                                        g_validation.set(Some(
                                                            ENTROPY_ERROR.to_owned(),
                                                        ));
                                                        return;
                                                    }
                                                }
                                            }
                                        }
                                        g_held_port.set(Some(live_port.read().clone()));
                                        g_intent.set(Some(input));
                                        let mut s = g_submit;
                                        s.restart();
                                    }
                                    Err(message) => g_validation.set(Some(message)),
                                }
                            },
                            "Send to Support triage"
                        }
                    }
                }
            }
            if workspace.can_create_order && !workspace.sources.is_empty() {
                section { class: "sup-card", aria_label: "Record customer issue from order",
                    h2 { class: "sup-h2", "Record customer issue from order" }
                    label { class: "sup-form-label", for: "sup-order-title",
                        "Case title"
                        input {
                            id: "sup-order-title",
                            class: "sup-input",
                            value: "{o_title_now}",
                            oninput: move |event| o_title.set(event.value()),
                        }
                    }
                    label { class: "sup-form-label", for: "sup-order-issue",
                        "Issue reported by customer"
                        input {
                            id: "sup-order-issue",
                            class: "sup-input",
                            value: "{o_issue_now}",
                            oninput: move |event| o_issue.set(event.value()),
                        }
                    }
                    label { class: "sup-form-label", for: "sup-order-source",
                        "Order"
                        select {
                            id: "sup-order-source",
                            class: "sup-input",
                            value: "{o_source_now}",
                            onchange: move |event| {
                                o_source.set(event.value());
                                o_owner.set(String::new());
                                let mut r = recips;
                                r.restart();
                            },
                            option { value: "", "Choose an order" }
                            for (value, label) in source_options.clone() {
                                option { key: "{value}", value: "{value}", "{label}" }
                            }
                        }
                    }
                    if recips_waiting && !o_source_now.is_empty() {
                        p { class: "sup-muted", "Loading colleagues…" }
                    }
                    if let Some(error) = &recips_error {
                        {fail_block(error, recips_retry)}
                    }
                    if !recips_waiting && recips_error.is_none() && !o_source_now.is_empty() && order_recipients.is_empty() {
                        p { class: "sup-muted", "No eligible support colleague is available for this order." }
                    }
                    label { class: "sup-form-label", for: "sup-order-owner",
                        "Eligible support colleague"
                        select {
                            id: "sup-order-owner",
                            class: "sup-input",
                            value: "{o_owner_now}",
                            onchange: move |event| o_owner.set(event.value()),
                            option { value: "", "Choose colleague" }
                            for person in order_recipients.clone() {
                                option { key: "{person.id}", value: "{person.id}", "{person.name}" }
                            }
                        }
                    }
                    label { class: "sup-form-label", for: "sup-order-due",
                        "Next follow-up due"
                        input {
                            id: "sup-order-due",
                            class: "sup-input",
                            type: "date",
                            value: "{o_due_now}",
                            oninput: move |event| o_due.set(event.value()),
                        }
                    }
                    if let Some(message) = &o_validation_now {
                        p { class: "sup-error", role: "alert", "{message}" }
                    }
                    if o_held_uncertain {
                        {outcome_unknown_block()}
                    }
                    if let Some(error) = &o_error {
                        {fail_block(error, o_retry)}
                    }
                    if let Some(done) = o_receipt_done.clone() {
                        div { class: "sup-done", role: "status",
                            p { class: "sup-empty-title", "Ticket created" }
                            p { class: "sup-muted", "New ticket {done.id} is {done.status} (version {done.version})." }
                            button {
                                class: "sup-btn sup-btn-ghost",
                                type: "button",
                                onclick: move |_| {
                                    o_kept_key.set(o_key.read().clone());
                                    o_kept_intent.set(o_intent.read().clone());
                                    o_intent.set(None);
                                    o_key.set(String::new());
                                    o_validation.set(None);
                                    let mut s = o_submit;
                                    s.restart();
                                    on_created.call(done.clone());
                                },
                                "Reload tickets"
                            }
                        }
                    } else {
                        button {
                            class: "sup-btn",
                            type: "button",
                            disabled: o_submitting,
                            onclick: move |_| {
                                if o_pending_now {
                                    return;
                                }
                                let wanted = o_source.read().clone();
                                let Some(source) = order_sources.iter().find(|src| src.id == wanted).cloned() else {
                                    o_validation.set(Some("Choose a current order source.".to_owned()));
                                    return;
                                };
                                match build_create_order(
                                    &source,
                                    &o_title.read(),
                                    &o_issue.read(),
                                    &o_owner.read(),
                                    &o_due.read(),
                                ) {
                                    Ok(input) => {
                                        o_validation.set(None);
                                        let held = o_intent.read().clone();
                                        if o_key.read().is_empty()
                                            || !o_held_same_port
                                            || held.as_ref() != Some(&input)
                                        {
                                            if !o_held_uncertain
                                                && o_held_same_port
                                                && !o_kept_key.read().is_empty()
                                                && o_kept_intent.read().as_ref() == Some(&input)
                                            {
                                                o_key.set(o_kept_key.read().clone());
                                                o_intent.set(Some(input));
                                            } else {
                                            match held {
                                                Some(prev)
                                                    if o_held_uncertain
                                                        && o_held_same_port
                                                        && !o_key.read().is_empty()
                                                        && same_order_ticket(&input, &prev) =>
                                                {
                                                    o_intent.set(Some(prev));
                                                }
                                                Some(_)
                                                    if uncertain_port_changed(
                                                        o_held_uncertain,
                                                        o_held_same_port,
                                                    ) && !o_key.read().is_empty() =>
                                                {
                                                    o_validation.set(Some(EDIT_AFTER_UNCERTAIN.to_owned()));
                                                    return;
                                                }
                                                Some(prev)
                                                    if o_held_uncertain
                                                        && o_held_same_port
                                                        && !o_key.read().is_empty()
                                                        && !same_order_ticket(&input, &prev) =>
                                                {
                                                    o_validation.set(Some(EDIT_AFTER_UNCERTAIN.to_owned()));
                                                    return;
                                                }
                                                _ => {
                                                    let next =
                                                        o_seq.read().saturating_add(1);
                                                    match mint("order", next) {
                                                        Some(fresh) => {
                                                            o_seq.set(next);
                                                            o_key.set(fresh.clone());
                                                            o_kept_key.set(fresh);
                                                            o_kept_intent
                                                                .set(Some(input.clone()));
                                                        }
                                                        None => {
                                                            o_validation.set(Some(
                                                                ENTROPY_ERROR.to_owned(),
                                                            ));
                                                            return;
                                                        }
                                                    }
                                                    o_intent.set(Some(input));
                                                }
                                            }
                                            }
                                        } else {
                                            o_intent.set(Some(input));
                                        }
                                        o_held_port.set(Some(live_port.read().clone()));
                                        let mut s = o_submit;
                                        s.restart();
                                    }
                                    Err(message) => o_validation.set(Some(message)),
                                }
                            },
                            "Create linked support case"
                        }
                    }
                }
            }
            if workspace.can_create {
                section { class: "sup-card", aria_label: "Report an issue with a linked record",
                    h2 { class: "sup-h2", "Report an issue with a linked record" }
                    p { class: "sup-muted", "Link the hotel, POS or asset record the issue belongs to. Support triage will choose the owner and follow-up date." }
                    label { class: "sup-form-label", for: "sup-source-kind",
                        "Record type"
                        select {
                            id: "sup-source-kind",
                            class: "sup-input",
                            value: "{s_kind_now}",
                            onchange: move |event| s_kind.set(event.value()),
                            option { value: "", "Choose a record type" }
                            option { value: "pms_record", "Hotel record" }
                            option { value: "pos_sale", "POS sale" }
                            option { value: "asset", "Asset" }
                        }
                    }
                    label { class: "sup-form-label", for: "sup-source-id",
                        "Record reference"
                        input {
                            id: "sup-source-id",
                            class: "sup-input",
                            value: "{s_id_now}",
                            oninput: move |event| s_id.set(event.value()),
                        }
                    }
                    label { class: "sup-form-label", for: "sup-source-version",
                        "Record version"
                        input {
                            id: "sup-source-version",
                            class: "sup-input",
                            type: "number",
                            min: "1",
                            value: "{s_version_now}",
                            oninput: move |event| s_version.set(event.value()),
                        }
                    }
                    label { class: "sup-form-label", for: "sup-source-title",
                        "Issue title"
                        input {
                            id: "sup-source-title",
                            class: "sup-input",
                            value: "{s_title_now}",
                            oninput: move |event| s_title.set(event.value()),
                        }
                    }
                    label { class: "sup-form-label", for: "sup-source-issue",
                        "What happened?"
                        input {
                            id: "sup-source-issue",
                            class: "sup-input",
                            value: "{s_issue_now}",
                            oninput: move |event| s_issue.set(event.value()),
                        }
                    }
                    if let Some(message) = &s_validation_now {
                        p { class: "sup-error", role: "alert", "{message}" }
                    }
                    if s_held_uncertain {
                        {outcome_unknown_block()}
                    }
                    if let Some(error) = &s_error {
                        {fail_block(error, s_retry)}
                    }
                    if let Some(done) = s_receipt_done.clone() {
                        div { class: "sup-done", role: "status",
                            p { class: "sup-empty-title", "Ticket created" }
                            p { class: "sup-muted", "New ticket {done.id} is {done.status} (version {done.version})." }
                            button {
                                class: "sup-btn sup-btn-ghost",
                                type: "button",
                                onclick: move |_| {
                                    s_kept_key.set(s_key.read().clone());
                                    s_kept_intent.set(s_intent.read().clone());
                                    s_intent.set(None);
                                    s_key.set(String::new());
                                    s_validation.set(None);
                                    let mut s = s_submit;
                                    s.restart();
                                    created_for_source.call(done.clone());
                                },
                                "Reload tickets"
                            }
                        }
                    } else {
                        button {
                            class: "sup-btn",
                            type: "button",
                            disabled: s_submitting,
                            onclick: move |_| {
                                if s_pending_now {
                                    return;
                                }
                                match build_create_source(
                                    &s_kind.read(),
                                    &s_id.read(),
                                    &s_version.read(),
                                    &s_title.read(),
                                    &s_issue.read(),
                                ) {
                                    Ok(input) => {
                                        s_validation.set(None);
                                        let live_key = s_key.read().clone();
                                        let live_intent = s_intent.read().clone();
                                        let kept_key = s_kept_key.read().clone();
                                        let kept_intent = s_kept_intent.read().clone();
                                        let plan = if s_held_same_port {
                                            ticket_key_plan(
                                                s_held_uncertain,
                                                &live_key,
                                                live_intent.as_ref(),
                                                &kept_key,
                                                kept_intent.as_ref(),
                                                &input,
                                            )
                                        } else if uncertain_port_changed(
                                            s_held_uncertain,
                                            s_held_same_port,
                                        ) {
                                            TicketKeyPlan::BlockEdit
                                        } else {
                                            TicketKeyPlan::Mint
                                        };
                                        match plan {
                                            TicketKeyPlan::BlockEdit => {
                                                s_validation.set(Some(
                                                    EDIT_AFTER_UNCERTAIN.to_owned(),
                                                ));
                                                return;
                                            }
                                            TicketKeyPlan::ReuseLive => {}
                                            TicketKeyPlan::ReuseKept => {
                                                s_key.set(kept_key);
                                            }
                                            TicketKeyPlan::Mint => {
                                                let next = s_seq.read().saturating_add(1);
                                                match mint("source", next) {
                                                    Some(fresh) => {
                                                        s_seq.set(next);
                                                        s_key.set(fresh.clone());
                                                        s_kept_key.set(fresh);
                                                        s_kept_intent
                                                            .set(Some(input.clone()));
                                                    }
                                                    None => {
                                                        s_validation.set(Some(
                                                            ENTROPY_ERROR.to_owned(),
                                                        ));
                                                        return;
                                                    }
                                                }
                                            }
                                        }
                                        s_held_port.set(Some(live_port.read().clone()));
                                        s_intent.set(Some(input));
                                        let mut s = s_submit;
                                        s.restart();
                                    }
                                    Err(message) => s_validation.set(Some(message)),
                                }
                            },
                            "Send linked report to Support triage"
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn TicketNewFromSource(
    port: Arc<dyn SupportPort>,
    holding_slug: String,
    kind: String,
    id: String,
    version: String,
) -> Element {
    let link = build_source_ticket_link(&kind, &id, &version);
    let mut title = use_signal(String::new);
    let mut issue = use_signal(String::new);
    let mut intent = use_signal(|| None::<CreateTicket>);
    let mut held_port = use_signal(|| None::<Arc<dyn SupportPort>>);
    let mut validation = use_signal(|| None::<String>);
    let mut key = use_signal(String::new);
    let mut seq = use_signal(|| 0u64);
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
    }
    let submit = use_resource(move || async move {
        let p = live_port.peek().clone();
        let held_input = intent.peek().clone();
        match held_input {
            Some(input) => {
                let held = key.peek().clone();
                let done = p.create_ticket_with_key(&input, &held).await.map(Some);
                fresh(Arc::ptr_eq(&live_port.peek(), &p), done).await
            }
            None => Ok(None),
        }
    });
    let link_for_ws = link.clone();
    let workspace = use_resource(move || {
        let link_for_ws = link_for_ws.clone();
        async move {
            let p = live_port.read().clone();
            let link_for_ws = link_for_ws.clone();
            match link_for_ws {
                Ok(_) => {
                    let done = p.ticket_workspace().await;
                    fresh(Arc::ptr_eq(&live_port.peek(), &p), done).await
                }
                Err(message) => Err(SupportError::Invalid(message)),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let pending_now =
        mutation_in_flight(intent.read().is_some(), receipt.is_some() || submit_error.is_some());
    let held_same_port = held_port_same(&held_port.read().clone(), &live_port.peek());
    let got_ws = workspace.read();
    let (ws_error, ws_can_create, ws_waiting) = match (*got_ws).as_ref() {
        None => (None, false, true),
        Some(Ok(page)) => (None, page.can_create, false),
        Some(Err(error)) => (Some(error.clone()), false, false),
    };
    let link_error = link.as_ref().err().cloned();
    let linked_line = link.as_ref().map_or_else(
        |_| String::new(),
        |item| {
            format!(
                "{} {} · version {}",
                source_kind_label(&item.kind),
                item.id,
                item.version
            )
        },
    );
    let title_now = title.read().clone();
    let issue_now = issue.read().clone();
    let validation_now = validation.read().clone();
    let receipt_done = receipt.clone();
    let held_uncertain = matches!(&submit_error, Some(SupportError::Unavailable(_)));
    let retry_submit = Callback::new(move |_: ()| {
        validation.set(None);
        if held_retry_ok(held_uncertain, held_same_port) {
            let mut s = submit;
            s.restart();
        } else {
            intent.set(None);
            held_port.set(None);
            key.set(String::new());
            let mut s = submit;
            s.restart();
        }
    });
    let retry_ws = Callback::new(move |_: ()| {
        let mut r = workspace;
        r.restart();
    });
    let link_for_submit = link.clone();
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Report an issue with this record", &holding_slug)}
            if let Some(message) = &link_error {
                section { class: "sup-card", aria_label: "Report an issue with this record",
                    div { class: "sup-empty",
                        p { class: "sup-empty-title", "This linked record cannot be used" }
                        p { class: "sup-error", role: "alert", "{message}" }
                        p { class: "sup-muted", "Return to the linked record and choose Report an issue again." }
                    }
                }
            }
            if link_error.is_none() && ws_waiting {
                section { class: "sup-card", aria_label: "Report an issue with this record",
                    p { class: "sup-muted", "Loading…" }
                }
            }
            if link_error.is_none() {
                if let Some(error) = &ws_error {
                    section { class: "sup-card", aria_label: "Report an issue with this record",
                        {fail_block(error, retry_ws)}
                    }
                }
            }
            if link_error.is_none() && !ws_waiting && ws_error.is_none() && !ws_can_create {
                section { class: "sup-card", aria_label: "Report an issue with this record",
                    p { class: "sup-muted", role: "status", "Choose a role that can create Support tickets." }
                }
            }
            if link_error.is_none() && !ws_waiting && ws_error.is_none() && ws_can_create {
                section { class: "sup-card", aria_label: "Report an issue with this record",
                    h2 { class: "sup-h2", "Report an issue with this record" }
                    p { class: "sup-muted", "Linked record: {linked_line}. Support triage will choose the owner and follow-up date once the current linked record is rechecked." }
                    label { class: "sup-form-label", for: "sup-source-new-title",
                        "Issue title"
                        input {
                            id: "sup-source-new-title",
                            class: "sup-input",
                            value: "{title_now}",
                            oninput: move |event| title.set(event.value()),
                        }
                    }
                    label { class: "sup-form-label", for: "sup-source-new-issue",
                        "What happened?"
                        input {
                            id: "sup-source-new-issue",
                            class: "sup-input",
                            value: "{issue_now}",
                            oninput: move |event| issue.set(event.value()),
                        }
                    }
                    if let Some(message) = &validation_now {
                        p { class: "sup-error", role: "alert", "{message}" }
                    }
                    if held_uncertain {
                        {outcome_unknown_block()}
                    }
                    if let Some(error) = &submit_error {
                        {fail_block(error, retry_submit)}
                    }
                    if let Some(done) = receipt_done.clone() {
                        div { class: "sup-done", role: "status",
                            p { class: "sup-empty-title", "Ticket created" }
                            p { class: "sup-muted", "New ticket {done.id} is {done.status} (version {done.version})." }
                            button {
                                class: "sup-btn sup-btn-ghost",
                                type: "button",
                                onclick: move |_| {
                                    intent.set(None);
                                    key.set(String::new());
                                    title.set(String::new());
                                    issue.set(String::new());
                                    validation.set(None);
                                    let mut s = submit;
                                    s.restart();
                                },
                                "Report another issue"
                            }
                        }
                    } else {
                        button {
                            class: "sup-btn",
                            type: "button",
                            disabled: submitting,
                            onclick: move |_| {
                                if pending_now {
                                    return;
                                }
                                let Ok(source) = link_for_submit.clone() else {
                                    return;
                                };
                                match build_create_from_source(
                                    &source,
                                    &title.read(),
                                    &issue.read(),
                                ) {
                                    Ok(input) => {
                                        validation.set(None);
                                        if key.read().is_empty()
                                            || !held_same_port
                                            || intent.read().as_ref() != Some(&input)
                                        {
                                            if uncertain_port_changed(
                                                held_uncertain,
                                                held_same_port,
                                            ) && !key.read().is_empty()
                                                && intent.read().is_some()
                                            {
                                                validation.set(Some(
                                                    EDIT_AFTER_UNCERTAIN.to_owned(),
                                                ));
                                                return;
                                            }
                                            if held_uncertain
                                                && held_same_port
                                                && !key.read().is_empty()
                                                && intent
                                                    .read()
                                                    .as_ref()
                                                    .is_some_and(|prev| prev != &input)
                                            {
                                                validation.set(Some(
                                                    EDIT_AFTER_UNCERTAIN.to_owned(),
                                                ));
                                                return;
                                            }
                                            let next = seq.read().saturating_add(1);
                                            match mint("source", next) {
                                                Some(fresh) => {
                                                    seq.set(next);
                                                    key.set(fresh);
                                                }
                                                None => {
                                                    validation.set(Some(
                                                        ENTROPY_ERROR.to_owned(),
                                                    ));
                                                    return;
                                                }
                                            }
                                        }
                                        held_port.set(Some(live_port.read().clone()));
                                        intent.set(Some(input));
                                        let mut s = submit;
                                        s.restart();
                                    }
                                    Err(message) => validation.set(Some(message)),
                                }
                            },
                            "Send linked report to Support triage"
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn SourceSupportLink(base: String, kind: String, id: String, version: i64) -> Element {
    source_support_link(base, kind, id, version)
}

fn source_support_link(base: String, kind: String, id: String, version: i64) -> Element {
    let Ok(link) = build_source_ticket_link(&kind, &id, &version.to_string()) else {
        return rsx! {};
    };
    let href = source_support_href(&base, &link);
    rsx! {
        a { href: "{href}", "Report an issue with this record" }
    }
}

#[component]
pub fn SourceSupportChooser(
    base: String,
    records: Vec<SourceRecordChoice>,
    selected_id: String,
) -> Element {
    source_support_chooser(base, records, selected_id)
}

fn source_support_chooser(
    base: String,
    records: Vec<SourceRecordChoice>,
    selected_id: String,
) -> Element {
    let mut picked = use_signal(|| selected_id.clone());
    if records.is_empty() {
        return rsx! {};
    }
    let selected_now = picked.read().clone();
    let chosen = find_source_record(&records, &selected_now).cloned();
    rsx! {
        div {
            label { class: "sup-form-label", for: "sup-source-chooser",
                "Report a hotel issue"
                select {
                    id: "sup-source-chooser",
                    class: "sup-input",
                    value: "{selected_now}",
                    onchange: move |event| picked.set(event.value()),
                    option { value: "", "Choose an affected hotel record" }
                    for record in records.clone() {
                        option { key: "{record.id}", value: "{record.id}", "{record.label}" }
                    }
                }
            }
            if let Some(record) = chosen {
                SourceSupportLink {
                    base: base.clone(),
                    kind: "pms_record".to_owned(),
                    id: record.id.clone(),
                    version: record.version,
                }
            }
        }
    }
}

fn empty_desk_item() -> DeskRequestItem {
    DeskRequestItem {
        description: String::new(),
        quantity: "1".to_owned(),
        unit: "each".to_owned(),
        estimated_cost: String::new(),
    }
}

#[derive(Clone)]
pub struct DeskNewGuard {
    pub dirty: Signal<bool>,
    pub pending: Signal<bool>,
    pub release: Signal<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DeskDraft {
    title: String,
    description: String,
    location: String,
    category: String,
    impact: String,
    branch_id: String,
    department_id: String,
    needed_date: String,
    currency: String,
    items: Vec<DeskRequestItem>,
}

fn desk_draft_dirty(draft: &DeskDraft, baseline: &DeskDraft) -> bool {
    draft != baseline
}

#[cfg(target_arch = "wasm32")]
fn desk_guard_js(script: &str) {
    document::eval(script);
}

#[cfg(not(target_arch = "wasm32"))]
fn desk_guard_js(_script: &str) {}

fn desk_guard_install_script() -> &'static str {
    "if(!window.__erpxDeskLeaveGuard){window.__erpxDeskDirty=false;window.__erpxDeskLeaveGuard=function(e){if(window.__erpxDeskDirty){e.preventDefault();e.returnValue='';}};window.addEventListener('beforeunload',window.__erpxDeskLeaveGuard);}"
}

fn desk_guard_script(active: bool) -> &'static str {
    if active {
        "window.__erpxDeskDirty=true;"
    } else {
        "window.__erpxDeskDirty=false;"
    }
}

fn desk_guard_remove_script() -> &'static str {
    "if(window.__erpxDeskLeaveGuard){window.removeEventListener('beforeunload',window.__erpxDeskLeaveGuard);delete window.__erpxDeskLeaveGuard;delete window.__erpxDeskDirty;}"
}

#[allow(non_snake_case)]
pub fn DeskNew(
    port: Arc<dyn SupportPort>,
    holding_slug: String,
    kind: String,
    from: String,
) -> Element {
    let resolved = desk_request_kind(&kind);
    let kind_key = resolved.unwrap_or_default().to_owned();
    let parent_id = from.trim().to_owned();
    let mut category = use_signal(|| "it".to_owned());
    let mut title = use_signal(String::new);
    let mut description = use_signal(String::new);
    let mut location = use_signal(String::new);
    let mut impact = use_signal(|| "normal".to_owned());
    let mut branch_id = use_signal(String::new);
    let mut department_id = use_signal(String::new);
    let mut needed_date = use_signal(String::new);
    let mut currency = use_signal(String::new);
    let mut items_sig = use_signal(|| vec![empty_desk_item()]);
    let mut intent = use_signal(|| None::<CreateDeskRequest>);
    let mut held_port = use_signal(|| None::<Arc<dyn SupportPort>>);
    let mut validation = use_signal(|| None::<String>);
    let mut key = use_signal(String::new);
    let mut kept_key = use_signal(String::new);
    let mut kept_intent = use_signal(|| None::<CreateDeskRequest>);
    let mut seq = use_signal(|| 0u64);
    let mut seeded_opts = use_signal(|| false);
    let mut seeded_parent = use_signal(|| false);
    let mut baseline = use_signal(|| None::<DeskDraft>);
    let mut dirty_now = use_signal(|| false);
    let mut guard_sent = use_signal(|| None::<bool>);
    let guard_ctx = try_consume_context::<DeskNewGuard>();
    use_effect(move || {
        let active = *dirty_now.read();
        if *guard_sent.read() != Some(active) {
            if guard_sent.read().is_none() {
                desk_guard_js(desk_guard_install_script());
            }
            desk_guard_js(desk_guard_script(active));
            guard_sent.set(Some(active));
        }
    });
    use_drop(|| desk_guard_js(desk_guard_remove_script()));
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
    }
    let options_res = use_resource(move || async move {
        let p = live_port.read().clone();
        let done = p.desk_request_options().await;
        fresh(Arc::ptr_eq(&live_port.peek(), &p), done).await
    });
    let parent_want = parent_id.clone();
    let parent_res = use_resource(move || {
        let parent_want = parent_want.clone();
        async move {
            let p = live_port.read().clone();
            let want = parent_want.clone();
            if want.trim().is_empty() {
                Ok(None)
            } else {
                let done = p.get_desk_request_parent(want.trim()).await;
                fresh(Arc::ptr_eq(&live_port.peek(), &p), done).await
            }
        }
    });
    let submit = use_resource(move || async move {
        let p = live_port.peek().clone();
        let held_input = intent.peek().clone();
        match held_input {
            Some(input) => {
                let held = key.peek().clone();
                let done = p.create_desk_request_with_key(&input, &held).await.map(Some);
                fresh(Arc::ptr_eq(&live_port.peek(), &p), done).await
            }
            None => Ok(None),
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let pending_now =
        mutation_in_flight(intent.read().is_some(), receipt.is_some() || submit_error.is_some());
    let held_same_port = held_port_same(&held_port.read().clone(), &live_port.peek());
    let got_parent = parent_res.read();
    let parent_now = (*got_parent).clone();
    let got_options = options_res.read();
    let options_now = (*got_options).clone();
    if resolved.is_some() && !*seeded_opts.peek() {
        if let Some(Ok(opts)) = &options_now {
            if branch_id.peek().is_empty() {
                branch_id.set(opts.branch_id.clone().unwrap_or_default());
            }
            if department_id.peek().is_empty() {
                department_id.set(opts.department_id.clone().unwrap_or_default());
            }
            if currency.peek().is_empty() {
                currency.set(opts.currency.clone());
            }
            if location.peek().is_empty() {
                let branch_now = branch_id.peek().clone();
                if let Some(node) = opts
                    .nodes
                    .iter()
                    .find(|node| node.id == branch_now && node.kind == "branch")
                {
                    location.set(node.display_name.clone());
                }
            }
            seeded_opts.set(true);
        }
    }
    if resolved.is_some() && !parent_id.is_empty() && !*seeded_parent.peek() {
        if let Some(Ok(Some(parent))) = &parent_now {
            if let Some(branch) = &parent.branch_id {
                branch_id.set(branch.clone());
            }
            if let Some(department) = &parent.department_id {
                department_id.set(department.clone());
            }
            seeded_parent.set(true);
        }
    }
    let parent_waiting = parent_now.is_none();
    let (parent_error, parent_row) = match &parent_now {
        None => (None, None),
        Some(Ok(row)) => (None, row.clone()),
        Some(Err(error)) => (Some(error.clone()), None),
    };
    let parent_missing = !parent_id.is_empty()
        && (matches!(&parent_now, Some(Ok(None)))
            || matches!(&parent_error, Some(SupportError::NotFound))
            || parent_row
                .as_ref()
                .is_some_and(|row| !desk_parent_allows(row, &kind_key)));
    let parent_failed = parent_row.is_none()
        && parent_error
            .as_ref()
            .is_some_and(|error| *error != SupportError::NotFound);
    let options_waiting = options_now.is_none();
    let (options_error, options_row) = match &options_now {
        None => (None, None),
        Some(Ok(opts)) => (None, Some(opts.clone())),
        Some(Err(error)) => (Some(error.clone()), None),
    };
    let branches: Vec<(String, String)> = options_row
        .as_ref()
        .map(|opts| {
            opts.nodes
                .iter()
                .filter(|node| node.kind == "branch")
                .map(|node| (node.id.clone(), node.display_name.clone()))
                .collect()
        })
        .unwrap_or_default();
    let departments: Vec<(String, String)> = options_row
        .as_ref()
        .map(|opts| {
            opts.nodes
                .iter()
                .filter(|node| node.kind == "department")
                .map(|node| (node.id.clone(), node.display_name.clone()))
                .collect()
        })
        .unwrap_or_default();
    let forced_category = matches!(kind_key.as_str(), "equipment" | "purchase");
    let category_now = category.read().clone();
    let impact_now = impact.read().clone();
    let branch_now = branch_id.read().clone();
    let department_now = department_id.read().clone();
    let held_uncertain = matches!(&submit_error, Some(SupportError::Unavailable(_)));
    let retry_options = Callback::new(move |_: ()| {
        let mut r = options_res;
        r.restart();
    });
    let retry_parent = Callback::new(move |_: ()| {
        let mut r = parent_res;
        r.restart();
    });
    let retry_submit = Callback::new(move |_: ()| {
        validation.set(None);
        if held_retry_ok(held_uncertain, held_same_port) {
            let mut s = submit;
            s.restart();
        } else {
            intent.set(None);
            held_port.set(None);
            key.set(String::new());
            kept_key.set(String::new());
            kept_intent.set(None);
            let mut s = submit;
            s.restart();
        }
    });
    let receipt_done = receipt.clone();
    let validation_now = validation.read().clone();
    let title_now = title.read().clone();
    let description_now = description.read().clone();
    let location_now = location.read().clone();
    let needed_now = needed_date.read().clone();
    let currency_now = currency.read().clone();
    let items_now = items_sig.read().clone();
    let draft_now = DeskDraft {
        title: title_now.clone(),
        description: description_now.clone(),
        location: location_now.clone(),
        category: category_now.clone(),
        impact: impact_now.clone(),
        branch_id: branch_now.clone(),
        department_id: department_now.clone(),
        needed_date: needed_now.clone(),
        currency: currency_now.clone(),
        items: items_now.clone(),
    };
    if resolved.is_some() && options_row.is_some() && parent_now.is_some() && baseline.peek().is_none() {
        baseline.set(Some(draft_now.clone()));
    }
    if receipt.is_some() && !matches!(&*baseline.peek(), Some(base) if base == &draft_now) {
        baseline.set(Some(draft_now.clone()));
    }
    let draft_dirty = matches!(&*baseline.peek(), Some(base) if desk_draft_dirty(&draft_now, base));
    if *dirty_now.peek() != draft_dirty {
        dirty_now.set(draft_dirty);
    }
    let guard_pending = guard_ctx
        .as_ref()
        .is_some_and(|guard| *guard.pending.read());
    let guard_pending_sig = guard_ctx.as_ref().map(|guard| guard.pending);
    let guard_dirty_sig = guard_ctx.as_ref().map(|guard| guard.dirty);
    let guard_release_sig = guard_ctx.as_ref().map(|guard| guard.release);
    if let Some(mut dirty_sig) = guard_dirty_sig {
        if *dirty_sig.peek() != draft_dirty {
            dirty_sig.set(draft_dirty);
        }
    }
    let kind_for_submit = kind_key.clone();
    let parent_for_submit = parent_id.clone();
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head(desk_request_kind_label(&kind_key), &holding_slug)}
            if resolved.is_none() || parent_missing {
                section { class: "sup-card", aria_label: "New request",
                    div { class: "sup-empty",
                        p { class: "sup-empty-title", "That record was not found." }
                        p { class: "sup-muted", "Return to your work list and open the request again." }
                    }
                }
            }
            if resolved.is_some() && !parent_missing {
                if parent_waiting || options_waiting && options_row.is_none() && options_error.is_none() {
                    section { class: "sup-card", aria_label: "New request",
                        p { class: "sup-muted", "Loading…" }
                    }
                }
                if parent_failed {
                    section { class: "sup-card", aria_label: "New request",
                        if let Some(error) = &parent_error {
                            {fail_block(error, retry_parent)}
                        }
                    }
                }
                if !parent_waiting && !parent_failed && options_error.is_some() {
                    section { class: "sup-card", aria_label: "New request",
                        if let Some(error) = &options_error {
                            {fail_block(error, retry_options)}
                        }
                    }
                }
            }
            if resolved.is_some() && !parent_missing && !parent_waiting && !parent_failed && options_row.is_some() && options_error.is_none() {
                section { class: "sup-card", aria_label: "New request",
                    h2 { class: "sup-h2", "{desk_request_kind_label(&kind_key)}" }
                    p { class: "sup-muted", "Describe what you need and where it is needed." }
                    label { class: "sup-form-label", for: "sup-desk-title",
                        "Title"
                        input {
                            id: "sup-desk-title",
                            class: "sup-input",
                            value: "{title_now}",
                            oninput: move |event| title.set(event.value()),
                        }
                    }
                    label { class: "sup-form-label", for: "sup-desk-description",
                        "Description"
                        input {
                            id: "sup-desk-description",
                            class: "sup-input",
                            value: "{description_now}",
                            oninput: move |event| description.set(event.value()),
                        }
                    }
                    label { class: "sup-form-label", for: "sup-desk-location",
                        "Location"
                        input {
                            id: "sup-desk-location",
                            class: "sup-input",
                            value: "{location_now}",
                            oninput: move |event| location.set(event.value()),
                        }
                    }
                    if forced_category {
                        p { class: "sup-field", "Category: {desk_request_category(&kind_key, &category_now)}" }
                    }
                    if !forced_category {
                        label { class: "sup-form-label", for: "sup-desk-category",
                            "Category"
                            select {
                                id: "sup-desk-category",
                                class: "sup-input",
                                value: "{category_now}",
                                onchange: move |event| category.set(event.value()),
                                for (id, label) in DESK_REQUEST_CATEGORIES {
                                    option { key: "{id}", value: "{id}", "{label}" }
                                }
                            }
                        }
                    }
                    label { class: "sup-form-label", for: "sup-desk-impact",
                        "Impact"
                        select {
                            id: "sup-desk-impact",
                            class: "sup-input",
                            value: "{impact_now}",
                            onchange: move |event| impact.set(event.value()),
                            for (id, label) in DESK_REQUEST_IMPACTS {
                                option { key: "{id}", value: "{id}", "{label}" }
                            }
                        }
                    }
                    label { class: "sup-form-label", for: "sup-desk-branch",
                        "Branch"
                        select {
                            id: "sup-desk-branch",
                            class: "sup-input",
                            value: "{branch_now}",
                            onchange: move |event| branch_id.set(event.value()),
                            option { value: "", "My workspace (default)" }
                            for (id, label) in branches.clone() {
                                option { key: "b-{id}", value: "{id}", "{label}" }
                            }
                        }
                    }
                    label { class: "sup-form-label", for: "sup-desk-department",
                        "Department"
                        select {
                            id: "sup-desk-department",
                            class: "sup-input",
                            value: "{department_now}",
                            onchange: move |event| department_id.set(event.value()),
                            option { value: "", "My workspace (default)" }
                            for (id, label) in departments.clone() {
                                option { key: "d-{id}", value: "{id}", "{label}" }
                            }
                        }
                    }
                    label { class: "sup-form-label", for: "sup-desk-needed",
                        "Needed by"
                        input {
                            id: "sup-desk-needed",
                            class: "sup-input",
                            type: "date",
                            value: "{needed_now}",
                            oninput: move |event| needed_date.set(event.value()),
                        }
                    }
                    label { class: "sup-form-label", for: "sup-desk-currency",
                        "Currency"
                        input {
                            id: "sup-desk-currency",
                            class: "sup-input",
                            value: "{currency_now}",
                            oninput: move |event| currency.set(event.value()),
                        }
                    }
                    p { class: "sup-empty-title", "Requested items" }
                    for (idx, item) in items_now.iter().enumerate() {
                        div { key: "item-{idx}", class: "sup-card",
                            label { class: "sup-form-label", for: "sup-desk-item-desc-{idx}",
                                "Item"
                                input {
                                    id: "sup-desk-item-desc-{idx}",
                                    class: "sup-input",
                                    value: "{item.description}",
                                    oninput: move |event| {
                                        let mut next = items_sig.read().clone();
                                        if let Some(row) = next.get_mut(idx) {
                                            row.description = event.value();
                                        }
                                        items_sig.set(next);
                                    },
                                }
                            }
                            label { class: "sup-form-label", for: "sup-desk-item-qty-{idx}",
                                "Quantity"
                                input {
                                    id: "sup-desk-item-qty-{idx}",
                                    class: "sup-input",
                                    value: "{item.quantity}",
                                    oninput: move |event| {
                                        let mut next = items_sig.read().clone();
                                        if let Some(row) = next.get_mut(idx) {
                                            row.quantity = event.value();
                                        }
                                        items_sig.set(next);
                                    },
                                }
                            }
                            label { class: "sup-form-label", for: "sup-desk-item-unit-{idx}",
                                "Unit"
                                input {
                                    id: "sup-desk-item-unit-{idx}",
                                    class: "sup-input",
                                    value: "{item.unit}",
                                    oninput: move |event| {
                                        let mut next = items_sig.read().clone();
                                        if let Some(row) = next.get_mut(idx) {
                                            row.unit = event.value();
                                        }
                                        items_sig.set(next);
                                    },
                                }
                            }
                            label { class: "sup-form-label", for: "sup-desk-item-cost-{idx}",
                                "Estimated cost"
                                input {
                                    id: "sup-desk-item-cost-{idx}",
                                    class: "sup-input",
                                    value: "{item.estimated_cost}",
                                    oninput: move |event| {
                                        let mut next = items_sig.read().clone();
                                        if let Some(row) = next.get_mut(idx) {
                                            row.estimated_cost = event.value();
                                        }
                                        items_sig.set(next);
                                    },
                                }
                            }
                            if items_now.len() > 1 {
                                button {
                                    class: "sup-btn sup-btn-ghost",
                                    type: "button",
                                    onclick: move |_| {
                                        let mut next = items_sig.read().clone();
                                        if idx < next.len() {
                                            next.remove(idx);
                                        }
                                        items_sig.set(next);
                                    },
                                    "Remove item"
                                }
                            }
                        }
                    }
                    if items_now.len() < 20 {
                        button {
                            class: "sup-btn sup-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                let mut next = items_sig.read().clone();
                                if next.len() < 20 {
                                    next.push(empty_desk_item());
                                }
                                items_sig.set(next);
                            },
                            "Add item"
                        }
                    }
                    if guard_pending {
                        if let (Some(mut pending_sig), Some(mut dirty_sig), Some(mut release_sig)) =
                            (guard_pending_sig, guard_dirty_sig, guard_release_sig)
                        {
                            div { class: "sup-card", role: "alert",
                                p { class: "sup-empty-title", "Discard changes?" }
                                p { class: "sup-muted", "Your draft has unsaved changes. Leaving this screen will lose the draft." }
                                button {
                                    class: "sup-btn sup-btn-ghost",
                                    type: "button",
                                    onclick: move |_| pending_sig.set(false),
                                    "Keep editing"
                                }
                                button {
                                    class: "sup-btn",
                                    type: "button",
                                    onclick: move |_| {
                                        pending_sig.set(false);
                                        dirty_sig.set(false);
                                        let next = release_sig.peek().saturating_add(1);
                                        release_sig.set(next);
                                    },
                                    "Discard draft"
                                }
                            }
                        }
                    }
                    if let Some(message) = &validation_now {
                        p { class: "sup-error", role: "alert", "{message}" }
                    }
                    if held_uncertain {
                        {outcome_unknown_block()}
                    }
                    if let Some(error) = &submit_error {
                        {fail_block(error, retry_submit)}
                    }
                    if let Some(done) = receipt_done.clone() {
                        div { class: "sup-done", role: "status",
                            p { class: "sup-empty-title", "Request draft saved" }
                            p { class: "sup-muted", "Request {done.id} is {done.state} (version {done.version})." }
                            button {
                                class: "sup-btn sup-btn-ghost",
                                type: "button",
                                onclick: move |_| {
                                    kept_key.set(key.read().clone());
                                    kept_intent.set(intent.read().clone());
                                    intent.set(None);
                                    key.set(String::new());
                                    validation.set(None);
                                    let mut s = submit;
                                    s.restart();
                                },
                                "Create another draft"
                            }
                        }
                    } else {
                        button {
                            class: "sup-btn",
                            type: "button",
                            disabled: submitting,
                            onclick: move |_| {
                                if pending_now {
                                    return;
                                }
                                match build_create_desk_request(
                                    &kind_for_submit,
                                    &category.read(),
                                    &title.read(),
                                    &description.read(),
                                    &location.read(),
                                    &impact.read(),
                                    &branch_id.read(),
                                    &department_id.read(),
                                    &needed_date.read(),
                                    &currency.read(),
                                    &items_sig.read(),
                                    &parent_for_submit,
                                ) {
                                    Ok(input) => {
                                        validation.set(None);
                                        let live_key = key.read().clone();
                                        let live_intent = intent.read().clone();
                                        let held_key = kept_key.read().clone();
                                        let held_intent = kept_intent.read().clone();
                                        let plan = if held_same_port {
                                            key_plan(
                                                held_uncertain,
                                                &live_key,
                                                live_intent.as_ref(),
                                                &held_key,
                                                held_intent.as_ref(),
                                                &input,
                                                same_create_desk_request,
                                                true,
                                            )
                                        } else if uncertain_port_changed(
                                            held_uncertain,
                                            held_same_port,
                                        ) {
                                            KeyPlan::BlockEdit
                                        } else {
                                            KeyPlan::Mint
                                        };
                                        match plan {
                                            KeyPlan::BlockEdit => {
                                                validation.set(Some(
                                                    EDIT_AFTER_UNCERTAIN.to_owned(),
                                                ));
                                                return;
                                            }
                                            KeyPlan::ReuseLive => {}
                                            KeyPlan::ReuseKept => {
                                                key.set(held_key);
                                            }
                                            KeyPlan::Mint => {
                                                let next = seq.read().saturating_add(1);
                                                match mint("desk-request", next) {
                                                    Some(fresh) => {
                                                        seq.set(next);
                                                        key.set(fresh.clone());
                                                        kept_key.set(fresh);
                                                        kept_intent
                                                            .set(Some(input.clone()));
                                                    }
                                                    None => {
                                                        validation.set(Some(
                                                            ENTROPY_ERROR.to_owned(),
                                                        ));
                                                        return;
                                                    }
                                                }
                                            }
                                        }
                                        held_port.set(Some(live_port.read().clone()));
                                        intent.set(Some(input));
                                        let mut s = submit;
                                        s.restart();
                                    }
                                    Err(message) => validation.set(Some(message)),
                                }
                            },
                            "Save request draft"
                        }
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn SupportHome(port: Arc<dyn SupportPort>, holding_slug: String) -> Element {
    let mut scope = use_signal(|| holding_slug.clone());
    if *scope.peek() != holding_slug {
        scope.set(holding_slug.clone());
    }
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
    }
    let tickets = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = scope.read().clone();
        let done = p.list_tickets().await;
        fresh(
            accept(Arc::ptr_eq(&live_port.peek(), &p), *scope.peek() == held),
            done,
        )
        .await
    });
    let incidents = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = scope.read().clone();
        let done = p.list_incidents().await;
        fresh(
            accept(Arc::ptr_eq(&live_port.peek(), &p), *scope.peek() == held),
            done,
        )
        .await
    });
    let sessions = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = scope.read().clone();
        let done = p.session_workspace().await;
        fresh(
            accept(Arc::ptr_eq(&live_port.peek(), &p), *scope.peek() == held),
            done,
        )
        .await
    });
    let sla = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = scope.read().clone();
        let done = p.sla_workspace().await;
        fresh(
            accept(Arc::ptr_eq(&live_port.peek(), &p), *scope.peek() == held),
            done,
        )
        .await
    });
    let portal = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = scope.read().clone();
        let done = p.portal_workspace(None).await;
        fresh(
            accept(Arc::ptr_eq(&live_port.peek(), &p), *scope.peek() == held),
            done,
        )
        .await
    });
    let teams = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = scope.read().clone();
        let done = p.service_team_options().await;
        fresh(
            accept(Arc::ptr_eq(&live_port.peek(), &p), *scope.peek() == held),
            done,
        )
        .await
    });
    let policy_work = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = scope.read().clone();
        let done = p.sla_policy_work().await;
        fresh(
            accept(Arc::ptr_eq(&live_port.peek(), &p), *scope.peek() == held),
            done,
        )
        .await
    });
    let got_tickets = tickets.read();
    let (tick_value, tick_caption) =
        tile(view((*got_tickets).as_ref()), |page: &TicketPage| {
            page.items.len()
        });
    let (desk_value, desk_caption) =
        tile(view((*got_tickets).as_ref()), |page: &TicketPage| {
            desk_tickets(&page.items).len()
        });
    let (case_value, case_caption) =
        tile(view((*got_tickets).as_ref()), |page: &TicketPage| {
            case_tickets(&page.items).len()
        });
    let got_incidents = incidents.read();
    let (inc_value, inc_caption) =
        tile(view((*got_incidents).as_ref()), |page: &IncidentPage| {
            page.items.len()
        });
    let got_sessions = sessions.read();
    let (sess_value, sess_caption) =
        tile(view((*got_sessions).as_ref()), |page: &SessionWorkspace| {
            page.items.len()
        });
    let got_sla = sla.read();
    let (sla_value, sla_caption) =
        tile(view((*got_sla).as_ref()), |page: &SlaWorkspace| {
            page.policies.len()
        });
    let got_portal = portal.read();
    let (portal_value, portal_caption) = tile(view((*got_portal).as_ref()), portal_count);
    let got_teams = teams.read();
    let (team_value, team_caption) =
        tile(view((*got_teams).as_ref()), |page: &ServiceTeamOptions| {
            page.teams.len()
        });
    let got_policy_work = policy_work.read();
    let (pw_value, pw_caption) =
        tile(view((*got_policy_work).as_ref()), |items: &Vec<SlaPolicyWorkItem>| {
            items.iter().filter(|item| item.can_act).count()
        });
    let actionable: Vec<SlaPolicyWorkItem> = match &*got_policy_work {
        Some(Ok(items)) => items.iter().filter(|item| item.can_act).cloned().collect(),
        _ => Vec::new(),
    };
    let tickets_ok = matches!(&*got_tickets, Some(Ok(_)));
    let incidents_ok = matches!(&*got_incidents, Some(Ok(_)));
    let sessions_ok = matches!(&*got_sessions, Some(Ok(_)));
    let sla_ok = matches!(&*got_sla, Some(Ok(_)));
    let portal_ok = matches!(&*got_portal, Some(Ok(_)));
    let teams_ok = matches!(&*got_teams, Some(Ok(_)));
    let policy_ok = matches!(&*got_policy_work, Some(Ok(_)));
    let pending = matches!(&*got_tickets, None)
        || matches!(&*got_incidents, None)
        || matches!(&*got_sessions, None)
        || matches!(&*got_sla, None)
        || matches!(&*got_portal, None)
        || matches!(&*got_teams, None)
        || matches!(&*got_policy_work, None);
    let tile_of = |label: &str| -> (String, String) {
        match label {
            "Service cases" => (case_value.clone(), case_caption.clone()),
            "Incidents" => (inc_value.clone(), inc_caption.clone()),
            "Sessions" => (sess_value.clone(), sess_caption.clone()),
            "SLA policies" => (sla_value.clone(), sla_caption.clone()),
            "Customer access" => (portal_value.clone(), portal_caption.clone()),
            _ => (String::new(), String::new()),
        }
    };
    let link_rows: Vec<(String, String, String, String)> = service_links(
        &holding_slug,
        tickets_ok,
        incidents_ok,
        sessions_ok,
        sla_ok,
        portal_ok,
    )
    .into_iter()
    .map(|(label, href)| {
        let (value, caption) = tile_of(&label);
        (label, value, caption, href)
    })
    .collect();
    let mut rows: Vec<(String, String, String)> = Vec::new();
    if tickets_ok {
        rows.push(("Service desk".to_owned(), desk_value, desk_caption));
    }
    if policy_ok {
        rows.push((
            "Policy reviews".to_owned(),
            pw_value.clone(),
            pw_caption.clone(),
        ));
    }
    if teams_ok {
        rows.push((
            "Service teams".to_owned(),
            team_value.clone(),
            team_caption.clone(),
        ));
    }
    let empty_note = if link_rows.is_empty() && rows.is_empty() && !pending {
        rsx! {
            p { class: "sup-muted", "No pages are available for your selected work role." }
        }
    } else {
        rsx! {}
    };
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Support home", &holding_slug)}
            section { class: "sup-tiles", aria_label: "Support summary",
                div { class: "sup-tile",
                    span { class: "sup-tile-label", "Tickets" }
                    span { class: "sup-tile-value", "{tick_value}" }
                    span { class: "sup-tile-caption", "{tick_caption}" }
                }
                div { class: "sup-tile",
                    span { class: "sup-tile-label", "Incidents" }
                    span { class: "sup-tile-value", "{inc_value}" }
                    span { class: "sup-tile-caption", "{inc_caption}" }
                }
                div { class: "sup-tile",
                    span { class: "sup-tile-label", "Sessions" }
                    span { class: "sup-tile-value", "{sess_value}" }
                    span { class: "sup-tile-caption", "{sess_caption}" }
                }
                div { class: "sup-tile",
                    span { class: "sup-tile-label", "SLA policies" }
                    span { class: "sup-tile-value", "{sla_value}" }
                    span { class: "sup-tile-caption", "{sla_caption}" }
                }
                div { class: "sup-tile",
                    span { class: "sup-tile-label", "Policy reviews" }
                    span { class: "sup-tile-value", "{pw_value}" }
                    span { class: "sup-tile-caption", "{pw_caption}" }
                }
                div { class: "sup-tile",
                    span { class: "sup-tile-label", "Customer access" }
                    span { class: "sup-tile-value", "{portal_value}" }
                    span { class: "sup-tile-caption", "{portal_caption}" }
                }
                div { class: "sup-tile",
                    span { class: "sup-tile-label", "Service teams" }
                    span { class: "sup-tile-value", "{team_value}" }
                    span { class: "sup-tile-caption", "{team_caption}" }
                }
            }
            section { class: "sup-card", aria_label: "Support destinations",
                h2 { class: "sup-h2", "Support destinations" }
                div { class: "sup-rows",
                    for (label, value, caption, href) in link_rows {
                        a { key: "{label}", class: "sup-row", href: "{href}", style: "text-decoration:none",
                            span {
                                span { class: "sup-row-title", "{label}" }
                                span { class: "sup-row-sub", "{caption}" }
                            }
                            span { class: "sup-row-tag", "{value}" }
                        }
                    }
                    for (label, value, caption) in rows {
                        div { key: "{label}", class: "sup-row",
                            span {
                                span { class: "sup-row-title", "{label}" }
                                span { class: "sup-row-sub", "{caption}" }
                            }
                            span { class: "sup-row-tag", "{value}" }
                        }
                    }
                }
                {empty_note}
            }
            if matches!(&*got_policy_work, Some(Ok(_))) {
                {home_policy_work_section(&actionable)}
            }
        }
    }
}

fn home_policy_work_section(items: &[SlaPolicyWorkItem]) -> Element {
    if items.is_empty() {
        return rsx! {
            section { class: "sup-card", aria_label: "Policy reviews",
                h2 { class: "sup-h2", "Policy reviews" }
                p { class: "sup-muted", "No resolution-time policies need your review right now." }
            }
        };
    }
    let rows: Vec<Row> = items.iter().map(sla_policy_work_row).collect();
    rsx! {
        section { class: "sup-card", aria_label: "Policy reviews",
            h2 { class: "sup-h2", "Policy reviews needing action" }
            div { class: "sup-rows",
                for row in rows {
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

fn not_found(title: &str) -> Element {
    rsx! {
        div { class: "sup-empty",
            p { class: "sup-empty-title", "{title}" }
            p { class: "sup-muted", "It may belong to another workspace, or it may no longer exist." }
        }
    }
}

fn section_not_found(title: &str, slug: &str, label: &str, text: &str) -> Element {
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head(title, slug)}
            section { class: "sup-card", aria_label: "{label}",
                {not_found(text)}
            }
        }
    }
}

fn case_denied_block() -> Element {
    rsx! {
        div { class: "sup-load-error",
            p { class: "sup-error", role: "alert", "{CASE_DENIED_TEXT}" }
        }
    }
}

fn incident_denied_block() -> Element {
    case_denied_block()
}

fn session_denied_block() -> Element {
    case_denied_block()
}

fn desk_denied_block() -> Element {
    case_denied_block()
}

fn portal_denied_block() -> Element {
    case_denied_block()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    All,
    Desk,
    Case,
}

impl Kind {
    fn matches(self, ticket: &Ticket) -> bool {
        match self {
            Self::All => true,
            Self::Desk => is_desk_ticket(ticket),
            Self::Case => is_case_ticket(ticket),
        }
    }

    fn pick(self, items: &[Ticket]) -> Vec<Ticket> {
        match self {
            Self::All => items.to_vec(),
            Self::Desk => desk_tickets(items),
            Self::Case => case_tickets(items),
        }
    }

    fn not_found(self) -> &'static str {
        match self {
            Self::Desk => "Desk ticket not found",
            Self::Case => "Case not found",
            Self::All => "Ticket not found",
        }
    }
}

#[allow(non_snake_case)]
pub fn TicketList(port: Arc<dyn SupportPort>, holding_slug: String) -> Element {
    ticket_list_screen(port, holding_slug, Kind::All)
}

#[allow(non_snake_case)]
pub fn DeskList(port: Arc<dyn SupportPort>, holding_slug: String) -> Element {
    ticket_list_screen(port, holding_slug, Kind::Desk)
}

#[allow(non_snake_case)]
pub fn CaseList(port: Arc<dyn SupportPort>, holding_slug: String) -> Element {
    ticket_list_screen(port, holding_slug, Kind::Case)
}

fn ticket_list_screen(port: Arc<dyn SupportPort>, holding_slug: String, kind: Kind) -> Element {
    let mut scope = use_signal(|| holding_slug.clone());
    let mut picked = use_signal(|| None::<String>);
    let mut q_status = use_signal(String::new);
    let mut q_query = use_signal(String::new);
    let mut q_page = use_signal(|| 0usize);
    if *scope.peek() != holding_slug {
        scope.set(holding_slug.clone());
        picked.set(None);
        q_status.set(String::new());
        q_query.set(String::new());
        q_page.set(0);
    }
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        picked.set(None);
    }
    let list = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = scope.read().clone();
        let done = p.ticket_workspace().await;
        fresh(
            accept(Arc::ptr_eq(&live_port.peek(), &p), *scope.peek() == held),
            done,
        )
        .await
    });
    let record = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = scope.read().clone();
        let want = picked.read().clone();
        match want {
            Some(id) => {
                let done = p.get_ticket_detail(&id).await;
                fresh(
                    accept(
                        Arc::ptr_eq(&live_port.peek(), &p) && *scope.peek() == held,
                        *picked.peek() == Some(id.clone()),
                    ),
                    done,
                )
                .await
            }
            None => Ok(None),
        }
    });
    let got = list.read();
    let (list_error, workspace) = match view((*got).as_ref()) {
        View::Ready(page) => (None, Some(page.clone())),
        View::Fail(error) => (Some(error.clone()), None),
        View::Wait => (None, None),
    };
    let waiting = (*got).is_none();
    let status_now = q_status.read().clone();
    let query_now = q_query.read().clone();
    let items: Vec<Ticket> = workspace
        .as_ref()
        .map(|page| kind.pick(&page.items))
        .unwrap_or_default();
    let returned = items.len();
    let own_only = workspace.as_ref().is_some_and(|page| page.own_reports_only);
    let statuses: Vec<(String, usize)> = ticket_statuses(&items)
        .into_iter()
        .map(|status| {
            let count = items
                .iter()
                .filter(|ticket| ticket.status == status)
                .count();
            (status, count)
        })
        .collect();
    let filtered: Vec<Ticket> = filter_tickets(&items, &status_now, &query_now);
    let slice = queue_page(&filtered, *q_page.read(), QUEUE_PAGE_SIZE);
    let rows: Vec<Row> = slice.items.iter().map(ticket_row).collect();
    let filtering = !status_now.is_empty() || !query_now.trim().is_empty();
    let title = match kind {
        Kind::Desk if own_only => "My reports",
        Kind::Desk => "Service desk",
        Kind::Case if own_only => "My service reports",
        Kind::Case => "Service cases",
        Kind::All => "Tickets",
    };
    let (empty_title, filter_title) = match kind {
        Kind::Desk => ("No desk tickets yet", "No desk tickets match this filter"),
        Kind::Case => ("No cases yet", "No cases match this filter"),
        Kind::All => ("No tickets yet", "No tickets match this filter"),
    };
    let mut count_line = if own_only {
        format!("Your reports returned: {returned}")
    } else {
        match kind {
            Kind::Desk => format!("Desk tickets returned: {returned}"),
            Kind::Case => format!("Cases returned: {returned}"),
            Kind::All => format!("Tickets returned: {returned}"),
        }
    };
    if slice.total != returned {
        count_line.push_str(&format!(" · {} matching", slice.total));
    }
    if slice.pages > 0 {
        count_line.push_str(&format!(" · page {} of {}", slice.page + 1, slice.pages));
    }
    if returned >= QUEUE_LIMIT {
        count_line.push_str(&format!(" · first {QUEUE_LIMIT} returned"));
    }
    let page_now = slice.page;
    let pages_now = slice.pages;
    let want = picked.read().clone();
    let got_record = record.read();
    let case_denied = matches!(kind, Kind::Case)
        && matches!(view((*got_record).as_ref()), View::Fail(error) if case_record_denied(error));
    if case_denied && want.is_some() {
        picked.set(None);
    }
    let want = if case_denied { None } else { want };
    let list_denied = list_error.as_ref().is_some_and(|error| match kind {
        Kind::Case => case_denied_text(error).is_some(),
        Kind::Desk => desk_denied_text(error).is_some(),
        Kind::All => false,
    });
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
    });
    let created = Callback::new(move |done: TicketResult| {
        q_status.set(String::new());
        q_query.set(String::new());
        q_page.set(0);
        picked.set(Some(done.id.clone()));
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
    });
    let panel_ws = workspace.as_ref().map(|ws| {
        let mut w = ws.clone();
        match kind {
            Kind::Desk => w.can_create_order = false,
            Kind::Case => w.can_create = false,
            Kind::All => {}
        }
        w
    });
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head(title, &holding_slug)}
            if let Some(ws) = panel_ws.as_ref() {
                if ws.can_create
                    || (ws.can_create_order && !ws.sources.is_empty())
                {
                    TicketCreatePanel {
                        key: "create-{holding_slug}",
                        port: TicketPort(port.clone()),
                        workspace: ws.clone(),
                        on_created: created.clone(),
                    }
                }
            }
            section { class: "sup-card", aria_label: "{title}",
                h2 { class: "sup-h2", "{title}" }
                if returned > 0 {
                    div { class: "sup-queue-controls",
                        label { class: "sup-form-label", for: "sup-queue-status",
                            "Status"
                            select {
                                id: "sup-queue-status",
                                class: "sup-input",
                                value: "{status_now}",
                                onchange: move |event| {
                                    q_status.set(event.value());
                                    q_page.set(0);
                                    picked.set(None);
                                },
                                option { value: "", "All statuses" }
                                for (value, count) in statuses.clone() {
                                    option { key: "{value}", value: "{value}", "{value} ({count})" }
                                }
                            }
                        }
                        label { class: "sup-form-label", for: "sup-queue-search",
                            "Search"
                            input {
                                id: "sup-queue-search",
                                class: "sup-input",
                                value: "{query_now}",
                                placeholder: "Title, owner, order, status…",
                                oninput: move |event| {
                                    q_query.set(event.value());
                                    q_page.set(0);
                                    picked.set(None);
                                },
                            }
                        }
                    }
                    p { class: "sup-muted", "{count_line}" }
                    if filtering {
                        button {
                            class: "sup-btn sup-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                q_status.set(String::new());
                                q_query.set(String::new());
                                q_page.set(0);
                                picked.set(None);
                            },
                            "Clear filters"
                        }
                    }
                }
                if waiting {
                    p { class: "sup-muted", "Loading…" }
                }
                if list_denied {
                    if matches!(kind, Kind::Desk) {
                        {desk_denied_block()}
                    }
                    if !matches!(kind, Kind::Desk) {
                        {case_denied_block()}
                    }
                }
                if !list_denied {
                    if let Some(error) = &list_error {
                        {fail_block(error, retry_list)}
                    }
                }
                if !waiting && list_error.is_none() && returned == 0 {
                    div { class: "sup-empty",
                        p { class: "sup-empty-title", "{empty_title}" }
                        p { class: "sup-muted", "New tickets will appear here as soon as they arrive." }
                    }
                }
                if returned > 0 && slice.total == 0 {
                    div { class: "sup-empty",
                        p { class: "sup-empty-title", "{filter_title}" }
                        p { class: "sup-muted", "Try a different status or search." }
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
                if pages_now > 1 {
                    div { class: "sup-queue-nav",
                        button {
                            class: "sup-btn sup-btn-ghost",
                            type: "button",
                            disabled: page_now == 0,
                            onclick: move |_| {
                                q_page.set(page_now.saturating_sub(1));
                                picked.set(None);
                            },
                            "Previous"
                        }
                        button {
                            class: "sup-btn sup-btn-ghost",
                            type: "button",
                            disabled: page_now + 1 >= pages_now,
                            onclick: move |_| {
                                q_page.set(page_now + 1);
                                picked.set(None);
                            },
                            "Next"
                        }
                    }
                }
            }
            if let Some(id) = &want {
                if matches!(kind, Kind::Case) {
                    style { ".sup-overlay-backdrop{{position:fixed;inset:0;background:rgba(10,15,26,.45);z-index:40;border:0;width:100%;height:100%}}.sup-overlay{{position:fixed;top:0;right:0;height:100%;width:min(560px,100%);overflow:auto;z-index:41;margin:0;border-radius:0}}" }
                    button {
                        class: "sup-overlay-backdrop",
                        type: "button",
                        aria_label: "Close case record",
                        onclick: move |_| picked.set(None),
                    }
                }
                section {
                    class: if matches!(kind, Kind::Case) { "sup-card sup-overlay" } else { "sup-card" },
                    role: if matches!(kind, Kind::Case) { "dialog" } else { "region" },
                    aria_modal: if matches!(kind, Kind::Case) { "true" } else { "false" },
                    aria_label: "Ticket record",
                    onkeydown: move |event| {
                        if event.key() == Key::Named(NamedKey::Escape) {
                            picked.set(None);
                        }
                    },
                    if matches!(kind, Kind::Case) {
                        div { class: "sup-actions",
                            button {
                                class: "sup-btn sup-btn-ghost",
                                type: "button",
                                aria_label: "Close case record",
                                onclick: move |_| picked.set(None),
                                "Close"
                            }
                        }
                    }
                    h2 { class: "sup-h2", "Ticket {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                        View::Fail(error)
                            if kind == Kind::Desk && desk_denied_text(error).is_some() =>
                        {
                            desk_denied_block()
                        }
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail))
                            if detail.ticket.id == *id
                                && kind.matches(&detail.ticket)
                                && (!matches!(kind, Kind::Case)
                                    || selected_case_detail(&want, (*got_record).as_ref())
                                        .is_some()) =>
                        {
                            rsx! {
                                TicketDetailBlock {
                                    key: "act-{detail.ticket.id}-v{detail.ticket.version}",
                                    port: TicketPort(port.clone()),
                                    detail: detail.clone(),
                                    holding_slug: holding_slug.clone(),
                                    on_refresh: refresh.clone(),
                                }
                            }
                        }
                        View::Ready(Some(detail)) if detail.ticket.id == *id => {
                            not_found(match kind {
                                Kind::Desk => "Desk ticket not found",
                                Kind::Case => "Case not found",
                                Kind::All => "Ticket not found",
                            })
                        }
                        View::Ready(Some(_)) => rsx! { p { class: "sup-muted", "Loading…" } },
                        View::Ready(None) if kind == Kind::Desk => desk_denied_block(),
                        View::Ready(None) => not_found("Ticket not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn TicketRecord(
    port: Arc<dyn SupportPort>,
    holding_slug: String,
    id: String,
) -> Element {
    ticket_record_screen(port, holding_slug, id, Kind::All)
}

#[allow(non_snake_case)]
pub fn TicketRecordSection(
    port: Arc<dyn SupportPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    if !record_section_ok(&section) {
        return section_not_found(
            "Ticket",
            &holding_slug,
            "Ticket record",
            Kind::All.not_found(),
        );
    }
    ticket_record_screen(port, holding_slug, id, Kind::All)
}

#[allow(non_snake_case)]
pub fn DeskRecord(
    port: Arc<dyn SupportPort>,
    holding_slug: String,
    id: String,
) -> Element {
    ticket_record_screen(port, holding_slug, id, Kind::Desk)
}

#[allow(non_snake_case)]
pub fn DeskRecordSection(
    port: Arc<dyn SupportPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    if !record_section_ok(&section) {
        return section_not_found(
            "Service desk",
            &holding_slug,
            "Ticket record",
            Kind::Desk.not_found(),
        );
    }
    ticket_record_screen(port, holding_slug, id, Kind::Desk)
}

#[allow(non_snake_case)]
pub fn CaseRecord(
    port: Arc<dyn SupportPort>,
    holding_slug: String,
    id: String,
) -> Element {
    ticket_record_screen(port, holding_slug, id, Kind::Case)
}

#[allow(non_snake_case)]
pub fn CaseRecordSection(
    port: Arc<dyn SupportPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    if !record_section_ok(&section) {
        return section_not_found(
            "Service cases",
            &holding_slug,
            "Ticket record",
            Kind::Case.not_found(),
        );
    }
    ticket_record_screen(port, holding_slug, id, Kind::Case)
}

#[component]
fn DeskRequestBlock(
    port: TicketPort,
    holding_slug: String,
    request: DeskRequestDetail,
    on_refresh: Callback<()>,
) -> Element {
    desk_request_block(port.0, holding_slug, request, on_refresh)
}

fn desk_request_block(
    port: Arc<dyn SupportPort>,
    holding_slug: String,
    request: DeskRequestDetail,
    on_refresh: Callback<()>,
) -> Element {
    let mut note = use_signal(String::new);
    let mut handler = use_signal(String::new);
    let mut purchase_order = use_signal(String::new);
    let mut intent = use_signal(|| None::<(String, i64, String, String, String)>);
    let mut held_port = use_signal(|| None::<Arc<dyn SupportPort>>);
    let mut key = use_signal(String::new);
    let mut seq = use_signal(|| 0u64);
    let mut validation = use_signal(|| None::<String>);
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
    }
    let request_id = request.id.clone();
    let submit = use_resource(move || {
        let request_id = request_id.clone();
        async move {
            let p = held_port
                .peek()
                .clone()
                .unwrap_or_else(|| live_port.peek().clone());
            let request_id = request_id.clone();
            let held_input = intent.peek().clone();
            match held_input {
                Some((action, version, act_note, act_handler, act_order)) => {
                    let held = key.peek().clone();
                    let done = p
                        .act_desk_request_with_key(
                            &request_id,
                            &action,
                            version,
                            &act_note,
                            &act_handler,
                            &act_order,
                            &held,
                        )
                        .await
                        .map(Some);
                    fresh(Arc::ptr_eq(&live_port.peek(), &p), done).await
                }
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let pending_now =
        mutation_in_flight(intent.read().is_some(), receipt.is_some() || submit_error.is_some());
    let held_same_port = held_port_same(&held_port.read().clone(), &live_port.peek());
    let note_now = note.read().clone();
    let handler_now = handler.read().clone();
    let order_now = purchase_order.read().clone();
    let validation_now = validation.read().clone();
    let receipt_done = receipt.clone();
    let held_uncertain = matches!(&submit_error, Some(SupportError::Unavailable(_)));
    let refresh_for_retry = on_refresh.clone();
    let retry_submit = Callback::new(move |_: ()| {
        validation.set(None);
        if held_retry_ok(held_uncertain, held_same_port) {
            let mut s = submit;
            s.restart();
        } else {
            intent.set(None);
            held_port.set(None);
            key.set(String::new());
            let mut s = submit;
            s.restart();
            refresh_for_retry.call(());
        }
    });
    let conflicted = submit_error
        .as_ref()
        .map(desk_request_conflict)
        .unwrap_or(false);
    let conflict_refresh = on_refresh.clone();
    let detail_for_submit = request.clone();
    let progress_href = desk_purchase_progress_href(&holding_slug, &request);
    let actions = desk_request_actions(&request);
    let act_details = actions
        .iter()
        .map(|act| (act.clone(), detail_for_submit.clone()))
        .collect::<Vec<_>>();
    rsx! {
        div { class: "sup-actions", aria_label: "Desk request",
            p { class: "sup-empty-title", "{request.title}" }
            dl { class: "sup-fields",
                div { class: "sup-field", dt { "Type" } dd { "{request.kind}" } }
                div { class: "sup-field", dt { "State" } dd { "{request.state}" } }
                div { class: "sup-field", dt { "Version" } dd { "{request.version}" } }
            }
            if let Some(href) = &progress_href {
                p { class: "sup-muted",
                    a { href: "{href}", "View purchase-to-payment progress" }
                }
            }
            if actions.is_empty() {
                p { class: "sup-muted", role: "status", "No further actions are available for this request." }
            } else if let Some(done) = &receipt_done {
                div { class: "sup-done", role: "status",
                    p { class: "sup-empty-title", "Request action recorded" }
                    p { class: "sup-muted", "Request {done.id} is {done.state} (version {done.version})." }
                    button {
                        class: "sup-btn sup-btn-ghost",
                        type: "button",
                        onclick: move |_| {
                            intent.set(None);
                            key.set(String::new());
                            note.set(String::new());
                            handler.set(String::new());
                            purchase_order.set(String::new());
                            validation.set(None);
                            let mut s = submit;
                            s.restart();
                            on_refresh.call(());
                        },
                        "Reload request"
                    }
                }
            } else {
                label { class: "sup-form-label", for: "sup-desk-request-note",
                    "Optional action note"
                    input {
                        id: "sup-desk-request-note",
                        class: "sup-input",
                        value: "{note_now}",
                        oninput: move |event| note.set(event.value()),
                    }
                }
                if actions.iter().any(|act| act == "assign") {
                    label { class: "sup-form-label", for: "sup-desk-request-handler",
                        "Handler"
                        select {
                            id: "sup-desk-request-handler",
                            class: "sup-input",
                            value: "{handler_now}",
                            onchange: move |event| handler.set(event.value()),
                            option { value: "", "Choose team member" }
                            for person in request.handlers.clone() {
                                option { key: "{person.user_id}", value: "{person.user_id}", "{person.name}" }
                            }
                        }
                    }
                }
                if actions.iter().any(|act| act == "link-order") {
                    label { class: "sup-form-label", for: "sup-desk-request-order",
                        "Purchase order ID"
                        input {
                            id: "sup-desk-request-order",
                            class: "sup-input",
                            value: "{order_now}",
                            oninput: move |event| purchase_order.set(event.value()),
                        }
                    }
                }
                if let Some(message) = &validation_now {
                    p { class: "sup-error", role: "alert", "{message}" }
                }
                if held_uncertain {
                    {outcome_unknown_block()}
                }
                if let Some(error) = &submit_error {
                    if desk_request_conflict(error) {
                        div { class: "sup-load-error",
                            p { class: "sup-error", role: "alert", "{DESK_CONFLICT_TEXT}" }
                            button {
                                class: "sup-btn sup-btn-ghost",
                                type: "button",
                                onclick: move |_| {
                                    intent.set(None);
                                    held_port.set(None);
                                    key.set(String::new());
                                    note.set(String::new());
                                    handler.set(String::new());
                                    purchase_order.set(String::new());
                                    validation.set(None);
                                    let mut s = submit;
                                    s.restart();
                                    conflict_refresh.call(());
                                },
                                "Reload request"
                            }
                        }
                    } else if matches!(error, SupportError::Denied(_)) {
                        div { class: "sup-load-error",
                            p { class: "sup-error", role: "alert", "{CASE_DENIED_TEXT}" }
                        }
                    } else {
                        {fail_block(error, retry_submit)}
                    }
                }
                div { class: "sup-rows",
                    for (act, detail_for_submit) in act_details {
                        button {
                            key: "{act}",
                            class: "sup-btn",
                            type: "button",
                            disabled: submitting || conflicted,
                            onclick: move |_| {
                                if pending_now || conflicted {
                                    return;
                                }
                                match build_desk_request_action(
                                    &detail_for_submit,
                                    &act,
                                    &note.read(),
                                    &handler.read(),
                                    &purchase_order.read(),
                                ) {
                                    Ok(input) => {
                                        validation.set(None);
                                        let held = intent.read().clone();
                                        match held {
                                            Some(prev)
                                                if held_uncertain
                                                    && held_same_port
                                                    && !key.read().is_empty()
                                                    && same_desk_request_action(&input, &prev) =>
                                            {
                                                intent.set(Some(prev));
                                            }
                                            Some(_)
                                                if uncertain_port_changed(
                                                    held_uncertain,
                                                    held_same_port,
                                                ) && !key.read().is_empty() =>
                                            {
                                                validation.set(Some(
                                                    EDIT_AFTER_UNCERTAIN.to_owned(),
                                                ));
                                                return;
                                            }
                                            Some(prev)
                                                if held_uncertain
                                                    && held_same_port
                                                    && !key.read().is_empty()
                                                    && !same_desk_request_action(&input, &prev) =>
                                            {
                                                validation.set(Some(
                                                    EDIT_AFTER_UNCERTAIN.to_owned(),
                                                ));
                                                return;
                                            }
                                            _ => {
                                                let next = seq.read().saturating_add(1);
                                                match mint("desk-request-action", next) {
                                                    Some(fresh) => {
                                                        seq.set(next);
                                                        key.set(fresh);
                                                    }
                                                    None => {
                                                        validation.set(Some(
                                                            ENTROPY_ERROR.to_owned(),
                                                        ));
                                                        return;
                                                    }
                                                }
                                                intent.set(Some(input));
                                            }
                                        }
                                        held_port.set(Some(live_port.read().clone()));
                                        let mut s = submit;
                                        s.restart();
                                    }
                                    Err(message) => validation.set(Some(message)),
                                }
                            },
                            "{desk_request_action_label(&act)}"
                        }
                    }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum RecordRoute {
    Ticket(Option<TicketDetail>),
    Request(Option<DeskRequestDetail>),
}

fn ticket_record_screen(
    port: Arc<dyn SupportPort>,
    holding_slug: String,
    id: String,
    kind: Kind,
) -> Element {
    let mut route = use_signal(|| (holding_slug.clone(), id.clone()));
    if !route_matches(&route.peek(), &holding_slug, &id) {
        route.set((holding_slug.clone(), id.clone()));
    }
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
    }
    let record = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = route.read().clone();
        let want = held.1.clone();
        let done = p.get_ticket_detail(&want).await;
        let done = if kind == Kind::Desk && desk_fallback_request(&want, &done) {
            match p.get_desk_request_detail(&want).await {
                Ok(Some(request)) => Ok(RecordRoute::Request(Some(request))),
                Ok(None) => match done {
                    Ok(None) => Ok(RecordRoute::Request(None)),
                    other => other.map(RecordRoute::Ticket),
                },
                Err(error) => match done {
                    Ok(None) => Err(error),
                    other => other.map(RecordRoute::Ticket),
                },
            }
        } else {
            done.map(RecordRoute::Ticket)
        };
        fresh(
            accept(Arc::ptr_eq(&live_port.peek(), &p), *route.peek() == held),
            done,
        )
        .await
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head(match kind {
                Kind::Desk => "Service desk",
                Kind::Case => "Service cases",
                Kind::All => "Ticket",
            }, &holding_slug)}
            section { class: "sup-card", aria_label: "Ticket record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                    View::Fail(error)
                        if kind == Kind::Desk && desk_denied_text(error).is_some() =>
                    {
                        desk_denied_block()
                    }
                    View::Fail(error)
                        if kind == Kind::Case && case_denied_text(error).is_some() =>
                    {
                        case_denied_block()
                    }
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(RecordRoute::Ticket(Some(detail)))
                        if detail.ticket.id == id && kind.matches(&detail.ticket) =>
                    {
                        rsx! {
                            TicketDetailBlock {
                                key: "act-{detail.ticket.id}-v{detail.ticket.version}",
                                port: TicketPort(port.clone()),
                                detail: detail.clone(),
                                holding_slug: holding_slug.clone(),
                                on_refresh: refresh.clone(),
                            }
                        }
                    }
                    View::Ready(RecordRoute::Ticket(Some(detail)))
                        if kind == Kind::Case && detail.ticket.id != id =>
                    {
                        rsx! { p { class: "sup-muted", "Loading…" } }
                    }
                    View::Ready(RecordRoute::Request(Some(request)))
                        if request.id == id =>
                    {
                        rsx! {
                            DeskRequestBlock {
                                key: "desk-request-{holding_slug}-{request.id}-v{request.version}",
                                port: TicketPort(port.clone()),
                                holding_slug: holding_slug.clone(),
                                request: request.clone(),
                                on_refresh: refresh.clone(),
                            }
                        }
                    }
                    View::Ready(RecordRoute::Request(Some(_))) =>
                        not_found("Desk ticket not found"),
                    View::Ready(RecordRoute::Ticket(Some(_))) => not_found(match kind {
                        Kind::Desk => "Desk ticket not found",
                        Kind::Case => "Case not found",
                        Kind::All => "Ticket not found",
                    }),
                    View::Ready(RecordRoute::Request(None)) => desk_denied_block(),
                    View::Ready(RecordRoute::Ticket(None)) if kind == Kind::Case =>
                        case_denied_block(),
                    View::Ready(RecordRoute::Ticket(None)) if kind == Kind::Desk =>
                        desk_denied_block(),
                    View::Ready(RecordRoute::Ticket(None)) => not_found(match kind {
                        Kind::Desk => "Desk ticket not found",
                        Kind::Case => "Case not found",
                        Kind::All => "Ticket not found",
                    }),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn FieldSupportRecord(
    port: Arc<dyn SupportPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let mut route = use_signal(|| (holding_slug.clone(), id.clone()));
    if !route_matches(&route.peek(), &holding_slug, &id) {
        route.set((holding_slug.clone(), id.clone()));
    }
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
    }
    let record = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = route.read().clone();
        let want = held.1.clone();
        let done = p.get_field_support(&want).await;
        fresh(
            accept(Arc::ptr_eq(&live_port.peek(), &p), *route.peek() == held),
            done,
        )
        .await
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Support case", &holding_slug)}
            section { class: "sup-card", aria_label: "Support case record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(read)) if read.id == id => {
                        rsx! { {field_support_block(read)} }
                    }
                    View::Ready(Some(_)) => not_found("Support case not found"),
                    View::Ready(None) => not_found("Support case not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn IncidentList(port: Arc<dyn SupportPort>, holding_slug: String) -> Element {
    let mut scope = use_signal(|| holding_slug.clone());
    let mut picked = use_signal(|| None::<String>);
    let mut q_status = use_signal(String::new);
    let mut q_query = use_signal(String::new);
    let mut q_page = use_signal(|| 0usize);
    if *scope.peek() != holding_slug {
        scope.set(holding_slug.clone());
        picked.set(None);
        q_status.set(String::new());
        q_query.set(String::new());
        q_page.set(0);
    }
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        picked.set(None);
    }
    let list = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = scope.read().clone();
        let done = p.incident_workspace().await;
        fresh(
            accept(Arc::ptr_eq(&live_port.peek(), &p), *scope.peek() == held),
            done,
        )
        .await
    });
    let record = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = scope.read().clone();
        let want = picked.read().clone();
        match want {
            Some(id) => {
                let done = p.get_incident_detail(&id).await;
                fresh(
                    accept(
                        Arc::ptr_eq(&live_port.peek(), &p) && *scope.peek() == held,
                        *picked.peek() == Some(id.clone()),
                    ),
                    done,
                )
                .await
            }
            None => Ok(None),
        }
    });
    let got = list.read();
    let (list_error, workspace) = match view((*got).as_ref()) {
        View::Ready(page) => (None, Some(page.clone())),
        View::Fail(error) => (Some(error.clone()), None),
        View::Wait => (None, None),
    };
    let waiting = (*got).is_none();
    let status_now = q_status.read().clone();
    let query_now = q_query.read().clone();
    let items: Vec<Incident> = workspace
        .as_ref()
        .map(|page| page.items.clone())
        .unwrap_or_default();
    let returned = items.len();
    let statuses: Vec<(String, usize)> = incident_statuses(&items)
        .into_iter()
        .map(|status| {
            let count = items.iter().filter(|item| item.status == status).count();
            (status, count)
        })
        .collect();
    let filtered: Vec<Incident> = filter_incidents(&items, &status_now, &query_now);
    let (window_items, page_now, pages_now) =
        queue_window(&filtered, *q_page.read(), QUEUE_PAGE_SIZE);
    let rows: Vec<Row> = window_items.iter().map(incident_row).collect();
    let filtering = !status_now.is_empty() || !query_now.trim().is_empty();
    let mut count_line = format!("Incidents returned: {returned}");
    if filtered.len() != returned {
        count_line.push_str(&format!(" · {} matching", filtered.len()));
    }
    if pages_now > 0 {
        count_line.push_str(&format!(" · page {} of {}", page_now + 1, pages_now));
    }
    if returned >= QUEUE_LIMIT {
        count_line.push_str(&format!(" · first {QUEUE_LIMIT} returned"));
    }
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
    let refresh = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
    });
    let created = Callback::new(move |done: TicketResult| {
        q_status.set(String::new());
        q_query.set(String::new());
        q_page.set(0);
        picked.set(Some(done.id.clone()));
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Incidents", &holding_slug)}
            if let Some(ws) = &workspace {
                if ws.can_manage && !ws.tickets.is_empty() {
                    IncidentCreatePanel {
                        key: "create-incident-{holding_slug}",
                        port: TicketPort(port.clone()),
                        workspace: ws.clone(),
                        on_created: created.clone(),
                    }
                }
            }
            section { class: "sup-card", aria_label: "Incidents",
                h2 { class: "sup-h2", "Incidents" }
                if returned > 0 {
                    div { class: "sup-queue-controls",
                        label { class: "sup-form-label", for: "sup-incident-status",
                            "Status"
                            select {
                                id: "sup-incident-status",
                                class: "sup-input",
                                value: "{status_now}",
                                onchange: move |event| {
                                    q_status.set(event.value());
                                    q_page.set(0);
                                    picked.set(None);
                                },
                                option { value: "", "All statuses" }
                                for (value, count) in statuses.clone() {
                                    option { key: "{value}", value: "{value}", "{value} ({count})" }
                                }
                            }
                        }
                        label { class: "sup-form-label", for: "sup-incident-search",
                            "Search"
                            input {
                                id: "sup-incident-search",
                                class: "sup-input",
                                value: "{query_now}",
                                placeholder: "Title, severity, owner, due date…",
                                oninput: move |event| {
                                    q_query.set(event.value());
                                    q_page.set(0);
                                    picked.set(None);
                                },
                            }
                        }
                    }
                    p { class: "sup-muted", "{count_line}" }
                    if filtering {
                        button {
                            class: "sup-btn sup-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                q_status.set(String::new());
                                q_query.set(String::new());
                                q_page.set(0);
                                picked.set(None);
                            },
                            "Clear filters"
                        }
                    }
                }
                if waiting {
                    p { class: "sup-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && returned == 0 {
                    div { class: "sup-empty",
                        p { class: "sup-empty-title", "No incidents yet" }
                        p { class: "sup-muted", "New incidents will appear here as soon as they arrive." }
                    }
                }
                if returned > 0 && filtered.is_empty() {
                    div { class: "sup-empty",
                        p { class: "sup-empty-title", "No incidents match this filter" }
                        p { class: "sup-muted", "Try a different status or search." }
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
                if pages_now > 1 {
                    div { class: "sup-queue-nav",
                        button {
                            class: "sup-btn sup-btn-ghost",
                            type: "button",
                            disabled: page_now == 0,
                            onclick: move |_| {
                                q_page.set(page_now.saturating_sub(1));
                                picked.set(None);
                            },
                            "Previous"
                        }
                        button {
                            class: "sup-btn sup-btn-ghost",
                            type: "button",
                            disabled: page_now + 1 >= pages_now,
                            onclick: move |_| {
                                q_page.set(page_now + 1);
                                picked.set(None);
                            },
                            "Next"
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "sup-card", aria_label: "Incident record",
                    h2 { class: "sup-h2", "Incident {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                        View::Fail(error) if incident_denied_text(error).is_some() => {
                            incident_denied_block()
                        }
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) if detail.incident.id == *id => rsx! {
                            IncidentDetailBlock {
                                key: "act-{detail.incident.id}",
                                port: TicketPort(port.clone()),
                                detail: detail.clone(),
                                on_refresh: refresh.clone(),
                            }
                        },
                        View::Ready(Some(_)) => rsx! { p { class: "sup-muted", "Loading…" } },
                        View::Ready(None) => incident_denied_block(),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn IncidentRecord(
    port: Arc<dyn SupportPort>,
    holding_slug: String,
    id: String,
) -> Element {
    incident_record_screen(port, holding_slug, id)
}

#[allow(non_snake_case)]
pub fn IncidentRecordSection(
    port: Arc<dyn SupportPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    if !record_section_ok(&section) {
        return section_not_found(
            "Incident",
            &holding_slug,
            "Incident record",
            "Incident not found",
        );
    }
    incident_record_screen(port, holding_slug, id)
}

fn incident_record_screen(
    port: Arc<dyn SupportPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let mut route = use_signal(|| (holding_slug.clone(), id.clone()));
    if !route_matches(&route.peek(), &holding_slug, &id) {
        route.set((holding_slug.clone(), id.clone()));
    }
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
    }
    let record = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = route.read().clone();
        let want = held.1.clone();
        let done = p.get_incident_detail(&want).await;
        fresh(
            accept(Arc::ptr_eq(&live_port.peek(), &p), *route.peek() == held),
            done,
        )
        .await
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Incident", &holding_slug)}
            section { class: "sup-card", aria_label: "Incident record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                    View::Fail(error) if incident_denied_text(error).is_some() => {
                        incident_denied_block()
                    }
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) if detail.incident.id == id => rsx! {
                        IncidentDetailBlock {
                            key: "act-{detail.incident.id}",
                            port: TicketPort(port.clone()),
                            detail: detail.clone(),
                            on_refresh: refresh.clone(),
                        }
                    },
                    View::Ready(Some(_)) => not_found("Incident not found"),
                    View::Ready(None) => incident_denied_block(),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn SessionList(port: Arc<dyn SupportPort>, holding_slug: String) -> Element {
    let mut scope = use_signal(|| holding_slug.clone());
    let mut picked = use_signal(|| None::<String>);
    let mut q_status = use_signal(String::new);
    let mut q_query = use_signal(String::new);
    let mut q_page = use_signal(|| 0usize);
    if *scope.peek() != holding_slug {
        scope.set(holding_slug.clone());
        picked.set(None);
        q_status.set(String::new());
        q_query.set(String::new());
        q_page.set(0);
    }
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        picked.set(None);
    }
    let list = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = scope.read().clone();
        let done = p.session_workspace().await;
        fresh(
            accept(Arc::ptr_eq(&live_port.peek(), &p), *scope.peek() == held),
            done,
        )
        .await
    });
    let record = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = scope.read().clone();
        let want = picked.read().clone();
        match want {
            Some(id) => {
                let done = p.get_session_detail(&id).await;
                fresh(
                    accept(
                        Arc::ptr_eq(&live_port.peek(), &p) && *scope.peek() == held,
                        *picked.peek() == Some(id.clone()),
                    ),
                    done,
                )
                .await
            }
            None => Ok(None),
        }
    });
    let got = list.read();
    let (list_error, workspace) = match view((*got).as_ref()) {
        View::Ready(page) => (None, Some(page.clone())),
        View::Fail(error) => (Some(error.clone()), None),
        View::Wait => (None, None),
    };
    let waiting = (*got).is_none();
    let status_now = q_status.read().clone();
    let query_now = q_query.read().clone();
    let items: Vec<SupportSession> = workspace
        .as_ref()
        .map(|page| page.items.clone())
        .unwrap_or_default();
    let returned = items.len();
    let statuses: Vec<(String, usize)> = session_statuses(&items)
        .into_iter()
        .map(|status| {
            let count = items
                .iter()
                .filter(|item| item.effective_status == status)
                .count();
            (status, count)
        })
        .collect();
    let filtered: Vec<SupportSession> = filter_sessions(&items, &status_now, &query_now);
    let (window_items, page_now, pages_now) =
        queue_window(&filtered, *q_page.read(), QUEUE_PAGE_SIZE);
    let rows: Vec<Row> = window_items.iter().map(session_row).collect();
    let filtering = !status_now.is_empty() || !query_now.trim().is_empty();
    let mut count_line = format!("Sessions returned: {returned}");
    if filtered.len() != returned {
        count_line.push_str(&format!(" · {} matching", filtered.len()));
    }
    if pages_now > 0 {
        count_line.push_str(&format!(" · page {} of {}", page_now + 1, pages_now));
    }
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
    let refresh = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
    });
    let created = Callback::new(move |done: TicketResult| {
        q_status.set(String::new());
        q_query.set(String::new());
        q_page.set(0);
        picked.set(Some(done.id.clone()));
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Support sessions", &holding_slug)}
            if let Some(ws) = &workspace {
                if !ws.tickets.is_empty() {
                    SessionRequestPanel {
                        key: "create-session-{holding_slug}",
                        port: TicketPort(port.clone()),
                        workspace: ws.clone(),
                        on_created: created.clone(),
                    }
                }
            }
            section { class: "sup-card", aria_label: "Support sessions",
                h2 { class: "sup-h2", "Support sessions" }
                if returned > 0 {
                    div { class: "sup-queue-controls",
                        label { class: "sup-form-label", for: "sup-session-status",
                            "Status"
                            select {
                                id: "sup-session-status",
                                class: "sup-input",
                                value: "{status_now}",
                                onchange: move |event| {
                                    q_status.set(event.value());
                                    q_page.set(0);
                                    picked.set(None);
                                },
                                option { value: "", "All statuses" }
                                for (value, count) in statuses.clone() {
                                    option { key: "{value}", value: "{value}", "{value} ({count})" }
                                }
                            }
                        }
                        label { class: "sup-form-label", for: "sup-session-search",
                            "Search"
                            input {
                                id: "sup-session-search",
                                class: "sup-input",
                                value: "{query_now}",
                                placeholder: "Case, customer, order, requester…",
                                oninput: move |event| {
                                    q_query.set(event.value());
                                    q_page.set(0);
                                    picked.set(None);
                                },
                            }
                        }
                    }
                    p { class: "sup-muted", "{count_line}" }
                    if filtering {
                        button {
                            class: "sup-btn sup-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                q_status.set(String::new());
                                q_query.set(String::new());
                                q_page.set(0);
                                picked.set(None);
                            },
                            "Clear filters"
                        }
                    }
                }
                if waiting {
                    p { class: "sup-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if !waiting && list_error.is_none() && returned == 0 {
                    div { class: "sup-empty",
                        p { class: "sup-empty-title", "No support sessions yet" }
                        p { class: "sup-muted", "Temporary access requests will appear here as soon as they arrive." }
                    }
                }
                if returned > 0 && filtered.is_empty() {
                    div { class: "sup-empty",
                        p { class: "sup-empty-title", "No support sessions match this filter" }
                        p { class: "sup-muted", "Try a different status or search." }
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
                if pages_now > 1 {
                    div { class: "sup-queue-nav",
                        button {
                            class: "sup-btn sup-btn-ghost",
                            type: "button",
                            disabled: page_now == 0,
                            onclick: move |_| {
                                q_page.set(page_now.saturating_sub(1));
                                picked.set(None);
                            },
                            "Previous"
                        }
                        button {
                            class: "sup-btn sup-btn-ghost",
                            type: "button",
                            disabled: page_now + 1 >= pages_now,
                            onclick: move |_| {
                                q_page.set(page_now + 1);
                                picked.set(None);
                            },
                            "Next"
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "sup-card", aria_label: "Support session record",
                    h2 { class: "sup-h2", "Session {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                        View::Fail(error) if session_denied_text(error).is_some() => {
                            session_denied_block()
                        }
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) if detail.session.id == *id => rsx! {
                            SessionDetailBlock {
                                key: "act-{detail.session.id}",
                                port: TicketPort(port.clone()),
                                detail: detail.clone(),
                                on_refresh: refresh.clone(),
                            }
                        },
                        View::Ready(Some(_)) => rsx! { p { class: "sup-muted", "Loading…" } },
                        View::Ready(None) => session_denied_block(),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn SessionRecord(
    port: Arc<dyn SupportPort>,
    holding_slug: String,
    id: String,
) -> Element {
    session_record_screen(port, holding_slug, id)
}

#[allow(non_snake_case)]
pub fn SessionRecordSection(
    port: Arc<dyn SupportPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    if !record_section_ok(&section) {
        return section_not_found(
            "Support session",
            &holding_slug,
            "Support session record",
            "Support session not found",
        );
    }
    session_record_screen(port, holding_slug, id)
}

fn session_record_screen(
    port: Arc<dyn SupportPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let mut route = use_signal(|| (holding_slug.clone(), id.clone()));
    if !route_matches(&route.peek(), &holding_slug, &id) {
        route.set((holding_slug.clone(), id.clone()));
    }
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
    }
    let record = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = route.read().clone();
        let want = held.1.clone();
        let done = p.get_session_detail(&want).await;
        fresh(
            accept(Arc::ptr_eq(&live_port.peek(), &p), *route.peek() == held),
            done,
        )
        .await
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Support session", &holding_slug)}
            section { class: "sup-card", aria_label: "Support session record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                    View::Fail(error) if session_denied_text(error).is_some() => {
                        session_denied_block()
                    }
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) if detail.session.id == id => rsx! {
                        SessionDetailBlock {
                            key: "act-{detail.session.id}",
                            port: TicketPort(port.clone()),
                            detail: detail.clone(),
                            on_refresh: refresh.clone(),
                        }
                    },
                    View::Ready(Some(_)) => not_found("Support session not found"),
                    View::Ready(None) => session_denied_block(),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn SlaList(port: Arc<dyn SupportPort>, holding_slug: String) -> Element {
    let mut scope = use_signal(|| holding_slug.clone());
    let mut q_status = use_signal(String::new);
    let mut q_query = use_signal(String::new);
    let mut q_page = use_signal(|| 0usize);
    let mut picked_case = use_signal(|| None::<String>);
    let mut w_queue = use_signal(String::new);
    let mut w_query = use_signal(String::new);
    let mut w_page = use_signal(|| 0usize);
    let mut picked_policy = use_signal(|| None::<String>);
    if *scope.peek() != holding_slug {
        scope.set(holding_slug.clone());
        q_status.set(String::new());
        q_query.set(String::new());
        q_page.set(0);
        picked_case.set(None);
        w_queue.set(String::new());
        w_query.set(String::new());
        w_page.set(0);
        picked_policy.set(None);
    }
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        picked_case.set(None);
        picked_policy.set(None);
    }
    let list = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = scope.read().clone();
        let done = p.sla_workspace().await;
        fresh(
            accept(Arc::ptr_eq(&live_port.peek(), &p), *scope.peek() == held),
            done,
        )
        .await
    });
    let case_record = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = scope.read().clone();
        let want = picked_case.read().clone();
        match want {
            Some(id) => {
                let done = p.get_ticket_detail(&id).await;
                fresh(
                    accept(
                        Arc::ptr_eq(&live_port.peek(), &p) && *scope.peek() == held,
                        *picked_case.peek() == Some(id.clone()),
                    ),
                    done,
                )
                .await
            }
            None => Ok(None),
        }
    });
    let policy_work = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = scope.read().clone();
        let done = p.sla_policy_work().await;
        fresh(
            accept(Arc::ptr_eq(&live_port.peek(), &p), *scope.peek() == held),
            done,
        )
        .await
    });
    let policy_record = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = scope.read().clone();
        let want = picked_policy.read().clone();
        match want {
            Some(id) => {
                let done = p.get_sla_policy(&id).await;
                fresh(
                    accept(
                        Arc::ptr_eq(&live_port.peek(), &p) && *scope.peek() == held,
                        *picked_policy.peek() == Some(id.clone()),
                    ),
                    done,
                )
                .await
            }
            None => Ok(None),
        }
    });
    let got = list.read();
    let (list_error, workspace) = match view((*got).as_ref()) {
        View::Ready(page) => (None, Some(page.clone())),
        View::Fail(error) => (Some(error.clone()), None),
        View::Wait => (None, None),
    };
    let waiting = (*got).is_none();
    let clock_status_now = q_status.read().clone();
    let clock_query_now = q_query.read().clone();
    let clock_items: Vec<SlaClockItem> = workspace
        .as_ref()
        .map(|page| page.items.clone())
        .unwrap_or_default();
    let clock_returned = clock_items.len();
    let clock_statuses: Vec<(String, usize)> = sla_clock_statuses(&clock_items)
        .into_iter()
        .map(|status| {
            let count = clock_items
                .iter()
                .filter(|item| item.status == status)
                .count();
            (status, count)
        })
        .collect();
    let clock_filtered = filter_sla_clocks(&clock_items, &clock_status_now, &clock_query_now);
    let (clock_window, clock_page_now, clock_pages_now) =
        queue_window(&clock_filtered, *q_page.read(), QUEUE_PAGE_SIZE);
    let clock_filtering = !clock_status_now.is_empty() || !clock_query_now.trim().is_empty();
    let mut clock_count_line = format!("Cases with a target returned: {clock_returned}");
    if clock_filtered.len() != clock_returned {
        clock_count_line.push_str(&format!(" · {} matching", clock_filtered.len()));
    }
    if clock_pages_now > 0 {
        clock_count_line.push_str(&format!(
            " · page {} of {}",
            clock_page_now + 1,
            clock_pages_now
        ));
    }
    if clock_returned >= QUEUE_LIMIT {
        clock_count_line.push_str(&format!(" · first {QUEUE_LIMIT} returned"));
    }
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_case = Callback::new(move |_: ()| {
        let mut r = case_record;
        r.restart();
    });
    let retry_work = Callback::new(move |_: ()| {
        let mut r = policy_work;
        r.restart();
    });
    let retry_policy = Callback::new(move |_: ()| {
        let mut r = policy_record;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut r = case_record;
        r.restart();
        let mut w = policy_work;
        w.restart();
        let mut pr = policy_record;
        pr.restart();
    });
    let open_case = Callback::new(move |id: String| {
        picked_case.set(Some(id));
    });
    let got_case = case_record.read();
    let want_case = picked_case.read().clone();
    let got_work = policy_work.read();
    let (work_error, work_items) = match view((*got_work).as_ref()) {
        View::Ready(items) => (None, items.clone()),
        View::Fail(error) => (Some(error.clone()), Vec::new()),
        View::Wait => (None, Vec::new()),
    };
    let work_waiting = (*got_work).is_none();
    let work_queue_now = w_queue.read().clone();
    let work_query_now = w_query.read().clone();
    let work_returned = work_items.len();
    let work_queues: Vec<(String, usize)> = sla_policy_work_queues(&work_items)
        .into_iter()
        .map(|queue| {
            let count = work_items
                .iter()
                .filter(|item| item.queue == queue)
                .count();
            (queue, count)
        })
        .collect();
    let work_filtered = filter_sla_policy_work(&work_items, &work_queue_now, &work_query_now);
    let (work_window, work_page_now, work_pages_now) =
        queue_window(&work_filtered, *w_page.read(), QUEUE_PAGE_SIZE);
    let work_filtering = !work_queue_now.is_empty() || !work_query_now.trim().is_empty();
    let mut work_count_line = format!("Policy reviews returned: {work_returned}");
    if work_filtered.len() != work_returned {
        work_count_line.push_str(&format!(" · {} matching", work_filtered.len()));
    }
    if work_pages_now > 0 {
        work_count_line.push_str(&format!(
            " · page {} of {}",
            work_page_now + 1,
            work_pages_now
        ));
    }
    let got_policy = policy_record.read();
    let want_policy = picked_policy.read().clone();
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Resolution-time watch", &holding_slug)}
            p { class: "sup-muted", "Track approved working-time targets. Resolving a case stops this clock; customer confirmation remains a separate step. Reopening uses the remaining budget." }
            if let Some(ws) = &workspace {
                if ws.can_create {
                    SlaPolicyCreatePanel {
                        key: "create-sla-{holding_slug}",
                        port: TicketPort(port.clone()),
                        on_refresh: refresh.clone(),
                    }
                }
            }
            section { class: "sup-card", aria_label: "Target escalations",
                h2 { class: "sup-h2", "Target escalations" }
                if waiting {
                    p { class: "sup-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list.clone())}
                }
                if let Some(ws) = &workspace {
                    if ws.alerts.is_empty() {
                        div { class: "sup-empty",
                            p { class: "sup-empty-title", "No target escalations" }
                            p { class: "sup-muted", "Breached targets awaiting a Support manager will appear here." }
                        }
                    }
                    for alert in ws.alerts.clone() {
                        SlaAlertPanel {
                            key: "ack-{alert.id}-v{alert.version}",
                            port: TicketPort(port.clone()),
                            alert: alert.clone(),
                            on_refresh: refresh.clone(),
                            on_open: open_case.clone(),
                        }
                    }
                }
            }
            section { class: "sup-card", aria_label: "Policy review queue",
                h2 { class: "sup-h2", "Policy review queue" }
                p { class: "sup-muted", "Draft policies an independent Company Support manager can review. Opening a review shows the retained proposal; approving or retiring it is recorded below." }
                if work_waiting {
                    p { class: "sup-muted", "Loading…" }
                }
                if let Some(error) = &work_error {
                    {fail_block(error, retry_work.clone())}
                }
                if work_returned > 0 {
                    div { class: "sup-queue-controls",
                        label { class: "sup-form-label", for: "sup-sla-work-queue",
                            "Queue"
                            select {
                                id: "sup-sla-work-queue",
                                class: "sup-input",
                                value: "{work_queue_now}",
                                onchange: move |event| {
                                    w_queue.set(event.value());
                                    w_page.set(0);
                                    picked_policy.set(None);
                                },
                                option { value: "", "All queues" }
                                for (value, count) in work_queues.clone() {
                                    option { key: "{value}", value: "{value}", "{value} ({count})" }
                                }
                            }
                        }
                        label { class: "sup-form-label", for: "sup-sla-work-search",
                            "Search"
                            input {
                                id: "sup-sla-work-search",
                                class: "sup-input",
                                value: "{work_query_now}",
                                placeholder: "Policy, queue, next action…",
                                oninput: move |event| {
                                    w_query.set(event.value());
                                    w_page.set(0);
                                    picked_policy.set(None);
                                },
                            }
                        }
                    }
                    p { class: "sup-muted", "{work_count_line}" }
                    if work_filtering {
                        button {
                            class: "sup-btn sup-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                w_queue.set(String::new());
                                w_query.set(String::new());
                                w_page.set(0);
                                picked_policy.set(None);
                            },
                            "Clear filters"
                        }
                    }
                }
                if !work_waiting && work_error.is_none() {
                    if work_returned == 0 {
                        div { class: "sup-empty",
                            p { class: "sup-empty-title", "No policy reviews" }
                            p { class: "sup-muted", "Draft resolution-time policies awaiting independent review will appear here." }
                        }
                    }
                    if work_returned > 0 && work_filtered.is_empty() {
                        div { class: "sup-empty",
                            p { class: "sup-empty-title", "No policy reviews match this filter" }
                            p { class: "sup-muted", "Try a different queue or search." }
                        }
                    }
                    div { class: "sup-rows",
                        for row in work_window
                            .iter()
                            .map(sla_policy_work_row)
                            .collect::<Vec<_>>() {
                            button {
                                key: "{row.id}",
                                class: if want_policy.as_ref() == Some(&row.id) {
                                    "sup-row sup-row-active"
                                } else {
                                    "sup-row"
                                },
                                aria_pressed: if want_policy.as_ref() == Some(&row.id) {
                                    "true"
                                } else {
                                    "false"
                                },
                                onclick: move |_| picked_policy.set(Some(row.id.clone())),
                                span {
                                    span { class: "sup-row-title", "{row.title}" }
                                    span { class: "sup-row-sub", "{row.sub}" }
                                }
                                span { class: "sup-row-tag", "{row.tag}" }
                            }
                        }
                    }
                    if work_pages_now > 1 {
                        div { class: "sup-queue-nav",
                            button {
                                class: "sup-btn sup-btn-ghost",
                                type: "button",
                                disabled: work_page_now == 0,
                                onclick: move |_| {
                                    w_page.set(work_page_now.saturating_sub(1));
                                    picked_policy.set(None);
                                },
                                "Previous"
                            }
                            button {
                                class: "sup-btn sup-btn-ghost",
                                type: "button",
                                disabled: work_page_now + 1 >= work_pages_now,
                                onclick: move |_| {
                                    w_page.set(work_page_now + 1);
                                    picked_policy.set(None);
                                },
                                "Next"
                            }
                        }
                    }
                }
            }
            if let Some(id) = &want_policy {
                section { class: "sup-card", aria_label: "Resolution-time policy",
                    h2 { class: "sup-h2", "Policy {id}" }
                    match view((*got_policy).as_ref()) {
                        View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_policy.clone()),
                        View::Ready(Some(detail)) if detail.id == *id => rsx! {
                            {sla_policy_detail_block(port.clone(), detail.clone(), workspace.clone(), refresh.clone())}
                        },
                        View::Ready(Some(_)) => rsx! { p { class: "sup-muted", "Loading…" } },
                        View::Ready(None) => not_found("Policy not found"),
                    }
                }
            }
            section { class: "sup-card", aria_label: "Resolution-time policies",
                h2 { class: "sup-h2", "Resolution-time policies" }
                if waiting {
                    p { class: "sup-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list.clone())}
                }
                if let Some(ws) = &workspace {
                    if ws.policies.is_empty() {
                        div { class: "sup-empty",
                            p { class: "sup-empty-title", "No resolution-time policies yet" }
                            p { class: "sup-muted", "A Company Support manager can draft a policy for independent review." }
                        }
                    }
                    for policy in ws.policies.clone() {
                        SlaPolicyDecisionPanel {
                            key: "policy-{policy.id}-v{policy.version}",
                            port: TicketPort(port.clone()),
                            workspace: ws.clone(),
                            policy: policy.clone(),
                            on_refresh: refresh.clone(),
                        }
                    }
                }
            }
            section { class: "sup-card", aria_label: "Cases with a target",
                h2 { class: "sup-h2", "Cases with a target" }
                if clock_returned > 0 {
                    div { class: "sup-queue-controls",
                        label { class: "sup-form-label", for: "sup-sla-clock-status",
                            "Status"
                            select {
                                id: "sup-sla-clock-status",
                                class: "sup-input",
                                value: "{clock_status_now}",
                                onchange: move |event| {
                                    q_status.set(event.value());
                                    q_page.set(0);
                                    picked_case.set(None);
                                },
                                option { value: "", "All statuses" }
                                for (value, count) in clock_statuses.clone() {
                                    option { key: "{value}", value: "{value}", "{value} ({count})" }
                                }
                            }
                        }
                        label { class: "sup-form-label", for: "sup-sla-clock-search",
                            "Search"
                            input {
                                id: "sup-sla-clock-search",
                                class: "sup-input",
                                value: "{clock_query_now}",
                                placeholder: "Case, owner, policy, clock…",
                                oninput: move |event| {
                                    q_query.set(event.value());
                                    q_page.set(0);
                                    picked_case.set(None);
                                },
                            }
                        }
                    }
                    p { class: "sup-muted", "{clock_count_line}" }
                    if clock_filtering {
                        button {
                            class: "sup-btn sup-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                q_status.set(String::new());
                                q_query.set(String::new());
                                q_page.set(0);
                                picked_case.set(None);
                            },
                            "Clear filters"
                        }
                    }
                }
                if waiting {
                    p { class: "sup-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list.clone())}
                }
                if let Some(ws) = &workspace {
                    if ws.items.is_empty() {
                        p { class: "sup-muted", "No active cases with an attached target." }
                    }
                    if clock_returned > 0 && clock_filtered.is_empty() {
                        div { class: "sup-empty",
                            p { class: "sup-empty-title", "No cases with a target match this filter" }
                            p { class: "sup-muted", "Try a different status or search." }
                        }
                    }
                    div { class: "sup-rows",
                        for row in clock_window
                            .iter()
                            .map(|item| sla_clock_row(item, ws.now))
                            .collect::<Vec<_>>() {
                            button {
                                key: "{row.id}",
                                class: if want_case.as_ref() == Some(&row.id) {
                                    "sup-row sup-row-active"
                                } else {
                                    "sup-row"
                                },
                                aria_pressed: if want_case.as_ref() == Some(&row.id) {
                                    "true"
                                } else {
                                    "false"
                                },
                                onclick: move |_| picked_case.set(Some(row.id.clone())),
                                span {
                                    span { class: "sup-row-title", "{row.title}" }
                                    span { class: "sup-row-sub", "{row.sub}" }
                                }
                                span { class: "sup-row-tag", "{row.tag}" }
                            }
                        }
                    }
                    if clock_pages_now > 1 {
                        div { class: "sup-queue-nav",
                            button {
                                class: "sup-btn sup-btn-ghost",
                                type: "button",
                                disabled: clock_page_now == 0,
                                onclick: move |_| {
                                    q_page.set(clock_page_now.saturating_sub(1));
                                    picked_case.set(None);
                                },
                                "Previous"
                            }
                            button {
                                class: "sup-btn sup-btn-ghost",
                                type: "button",
                                disabled: clock_page_now + 1 >= clock_pages_now,
                                onclick: move |_| {
                                    q_page.set(clock_page_now + 1);
                                    picked_case.set(None);
                                },
                                "Next"
                            }
                        }
                    }
                }
            }
            if let Some(id) = &want_case {
                section { class: "sup-card", aria_label: "Case with a target",
                    h2 { class: "sup-h2", "Case {id} with a target" }
                    match view((*got_case).as_ref()) {
                        View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_case.clone()),
                        View::Ready(Some(detail)) if detail.ticket.id == *id => rsx! {
                            TicketDetailBlock {
                                key: "sla-case-{detail.ticket.id}-v{detail.ticket.version}",
                                port: TicketPort(port.clone()),
                                detail: detail.clone(),
                                holding_slug: holding_slug.clone(),
                                on_refresh: refresh.clone(),
                            }
                        },
                        View::Ready(Some(_)) => rsx! { p { class: "sup-muted", "Loading…" } },
                        View::Ready(None) => not_found("Case not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn SlaRecord(port: Arc<dyn SupportPort>, holding_slug: String, id: String) -> Element {
    sla_record_screen(port, holding_slug, id)
}

#[allow(non_snake_case)]
pub fn SlaRecordSection(
    port: Arc<dyn SupportPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    if !record_section_ok(&section) {
        return section_not_found(
            "Resolution-time policy",
            &holding_slug,
            "Resolution-time policy",
            "Policy not found",
        );
    }
    sla_record_screen(port, holding_slug, id)
}

fn sla_record_screen(port: Arc<dyn SupportPort>, holding_slug: String, id: String) -> Element {
    let mut route = use_signal(|| (holding_slug.clone(), id.clone()));
    if !route_matches(&route.peek(), &holding_slug, &id) {
        route.set((holding_slug.clone(), id.clone()));
    }
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
    }
    let record = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = route.read().clone();
        let want = held.1.clone();
        let done = p.get_sla_policy(&want).await;
        fresh(
            accept(Arc::ptr_eq(&live_port.peek(), &p), *route.peek() == held),
            done,
        )
        .await
    });
    let list = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = route.read().clone();
        let done = p.sla_workspace().await;
        fresh(
            accept(Arc::ptr_eq(&live_port.peek(), &p), *route.peek() == held),
            done,
        )
        .await
    });
    let got = record.read();
    let got_list = list.read();
    let workspace = match view((*got_list).as_ref()) {
        View::Ready(ws) => Some(ws.clone()),
        _ => None,
    };
    let retry_record = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
        let mut l = list;
        l.restart();
    });
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Resolution-time policy", &holding_slug)}
            section { class: "sup-card", aria_label: "Resolution-time policy",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry_record),
                    View::Ready(Some(detail)) if detail.id == id => rsx! {
                        {sla_policy_detail_block(port.clone(), detail.clone(), workspace.clone(), refresh.clone())}
                    },
                    View::Ready(Some(_)) => not_found("Policy not found"),
                    View::Ready(None) => not_found("Policy not found"),
                }
                if workspace.is_none() {
                    button {
                        class: "sup-btn sup-btn-ghost",
                        type: "button",
                        onclick: move |_| retry_list.call(()),
                        "Reload policies"
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PortalList(port: Arc<dyn SupportPort>, holding_slug: String) -> Element {
    let mut scope = use_signal(|| holding_slug.clone());
    let mut picked = use_signal(|| None::<String>);
    let mut q_status = use_signal(String::new);
    let mut q_query = use_signal(String::new);
    let mut q_page = use_signal(|| 0usize);
    if *scope.peek() != holding_slug {
        scope.set(holding_slug.clone());
        picked.set(None);
        q_status.set(String::new());
        q_query.set(String::new());
        q_page.set(0);
    }
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        picked.set(None);
    }
    let list = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = scope.read().clone();
        let done = p.portal_workspace(None).await;
        fresh(
            accept(Arc::ptr_eq(&live_port.peek(), &p), *scope.peek() == held),
            done,
        )
        .await
    });
    let record = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = scope.read().clone();
        let want = picked.read().clone();
        match want {
            Some(id) => {
                let done = p.get_portal_binding(&id).await;
                fresh(
                    accept(
                        Arc::ptr_eq(&live_port.peek(), &p) && *scope.peek() == held,
                        *picked.peek() == Some(id.clone()),
                    ),
                    done,
                )
                .await
            }
            None => Ok(None),
        }
    });
    let got = list.read();
    let (bindings, list_error, workspace) = match view((*got).as_ref()) {
        View::Ready(page) => (
            if page.available {
                page.bindings.clone()
            } else {
                Vec::new()
            },
            None,
            Some(page.clone()),
        ),
        View::Fail(error) => (Vec::new(), Some(error.clone()), None),
        View::Wait => (Vec::new(), None, None),
    };
    let waiting = (*got).is_none();
    let status_now = q_status.read().clone();
    let query_now = q_query.read().clone();
    let returned = bindings.len();
    let statuses: Vec<(String, usize)> = portal_statuses(&bindings)
        .into_iter()
        .map(|status| {
            let count = bindings
                .iter()
                .filter(|binding| binding.status == status)
                .count();
            (status, count)
        })
        .collect();
    let filtered = filter_portals(&bindings, &status_now, &query_now);
    let (window_items, page_now, pages_now) =
        queue_window(&filtered, *q_page.read(), QUEUE_PAGE_SIZE);
    let rows: Vec<Row> = window_items.iter().map(portal_row).collect();
    let filtering = !status_now.is_empty() || !query_now.trim().is_empty();
    let mut count_line = format!("Customer access bindings returned: {returned}");
    if filtered.len() != returned {
        count_line.push_str(&format!(" · {} matching", filtered.len()));
    }
    if pages_now > 0 {
        count_line.push_str(&format!(" · page {} of {}", page_now + 1, pages_now));
    }
    if returned >= QUEUE_LIMIT {
        count_line.push_str(&format!(" · first {QUEUE_LIMIT} returned"));
    }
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
    let refresh = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Customer ticket access", &holding_slug)}
            p { class: "sup-muted", "Approve only the customer-facing case summary. Internal ticket notes remain private. Prepare access from the case record; a different Support manager reviews and publishes." }
            section { class: "sup-card", aria_label: "Customer ticket access",
                h2 { class: "sup-h2", "Customer ticket access" }
                if waiting {
                    p { class: "sup-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if returned > 0 {
                    div { class: "sup-queue-controls",
                        label { class: "sup-form-label", for: "sup-portal-status",
                            "Status"
                            select {
                                id: "sup-portal-status",
                                class: "sup-input",
                                value: "{status_now}",
                                onchange: move |event| {
                                    q_status.set(event.value());
                                    q_page.set(0);
                                    picked.set(None);
                                },
                                option { value: "", "All statuses" }
                                for (value, count) in statuses.clone() {
                                    option { key: "{value}", value: "{value}", "{value} ({count})" }
                                }
                            }
                        }
                        label { class: "sup-form-label", for: "sup-portal-search",
                            "Search"
                            input {
                                id: "sup-portal-search",
                                class: "sup-input",
                                value: "{query_now}",
                                placeholder: "Customer, email, subject, status…",
                                oninput: move |event| {
                                    q_query.set(event.value());
                                    q_page.set(0);
                                    picked.set(None);
                                },
                            }
                        }
                    }
                    p { class: "sup-muted", "{count_line}" }
                    if filtering {
                        button {
                            class: "sup-btn sup-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                q_status.set(String::new());
                                q_query.set(String::new());
                                q_page.set(0);
                                picked.set(None);
                            },
                            "Clear filters"
                        }
                    }
                }
                if let Some(ws) = &workspace {
                    if !ws.schema_available {
                        p { class: "sup-muted", role: "status", "Customer ticket access is not ready. Contact your administrator to finish setup." }
                    }
                    if ws.schema_available && !ws.available {
                        p { class: "sup-muted", role: "status", "Ask an authorized Helpdesk colleague to prepare and review customer access." }
                    }
                    if ws.available && returned == 0 {
                        div { class: "sup-empty",
                            p { class: "sup-empty-title", "No customer access yet" }
                            p { class: "sup-muted", "Prepared customer access will appear here as soon as it arrives." }
                        }
                    }
                }
                if returned > 0 && filtered.is_empty() {
                    div { class: "sup-empty",
                        p { class: "sup-empty-title", "No customer access matches this filter" }
                        p { class: "sup-muted", "Try a different status or search." }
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
                if pages_now > 1 {
                    div { class: "sup-queue-nav",
                        button {
                            class: "sup-btn sup-btn-ghost",
                            type: "button",
                            disabled: page_now == 0,
                            onclick: move |_| {
                                q_page.set(page_now.saturating_sub(1));
                                picked.set(None);
                            },
                            "Previous"
                        }
                        button {
                            class: "sup-btn sup-btn-ghost",
                            type: "button",
                            disabled: page_now + 1 >= pages_now,
                            onclick: move |_| {
                                q_page.set(page_now + 1);
                                picked.set(None);
                            },
                            "Next"
                        }
                    }
                }
            }
            if let Some(id) = &want {
                section { class: "sup-card", aria_label: "Customer access record",
                    h2 { class: "sup-h2", "Customer access {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                        View::Fail(error) if portal_denied_text(error).is_some() => {
                            portal_denied_block()
                        }
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(page))
                            if page.bindings.first().is_some_and(|binding| binding.id == *id) =>
                        {
                            rsx! {
                                {portal_record_body(page, port.clone(), &holding_slug, refresh.clone())}
                            }
                        }
                        View::Ready(Some(_)) => not_found("Customer access not found"),
                        View::Ready(None) => not_found("Customer access not found"),
                    }
                }
            }
        }
    }
}

fn portal_record_body(
    workspace: &PortalWorkspace,
    port: Arc<dyn SupportPort>,
    holding_slug: &str,
    on_refresh: Callback<()>,
) -> Element {
    let binding = workspace.bindings.first();
    let ticket = portal_record_ticket(workspace).filter(|_| binding.is_some());
    let cases_href = service_href(holding_slug, "cases");
    rsx! {
        if let Some(href) = cases_href.as_ref() {
            p {
                a { href: "{href}", "Choose a Helpdesk case" }
            }
        }
        if !workspace.schema_available {
            p { class: "sup-muted", role: "status", "Customer ticket access is not ready. Contact your administrator to finish setup." }
        } else if !workspace.available {
            p { class: "sup-muted", role: "status", "Ask an authorized Helpdesk colleague to prepare and review customer access." }
        } else {
            if let Some(ticket) = ticket {
                div { class: "sup-actions", aria_label: "Selected Helpdesk case",
                    p { class: "sup-empty-title", "Selected Helpdesk case" }
                    p { class: "sup-muted", "{ticket.title} · {ticket.status} · revision {ticket.version}" }
                    if let Some(href) = portal_case_href(holding_slug, ticket) {
                        p {
                            a { href: "{href}", "Return to the original case" }
                        }
                    }
                }
            }
            if let Some(binding) = binding {
                PortalBindingPanels {
                    key: "record-{binding.id}-v{binding.version}",
                    port: TicketPort(port.clone()),
                    binding: binding.clone(),
                    holding_slug: holding_slug.to_owned(),
                    on_refresh: on_refresh,
                }
            } else {
                {not_found("Customer access not found")}
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn PortalRecord(
    port: Arc<dyn SupportPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let id = id.trim().to_owned();
    let mut route = use_signal(|| (holding_slug.clone(), id.clone()));
    if !route_matches(&route.peek(), &holding_slug, &id) {
        route.set((holding_slug.clone(), id.clone()));
    }
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
    }
    let record = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = route.read().clone();
        let want = held.1.clone();
        if !portal_binding_id_ok(&want) {
            return Ok(None);
        }
        let done = p.get_portal_binding(&want).await;
        fresh(
            accept(Arc::ptr_eq(&live_port.peek(), &p), *route.peek() == held),
            done,
        )
        .await
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Customer ticket access", &holding_slug)}
            section { class: "sup-card", aria_label: "Customer access record",
                match view((*got).as_ref()) {
                    View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                    View::Fail(error) if portal_denied_text(error).is_some() => {
                        portal_denied_block()
                    }
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(page))
                        if page.bindings.first().is_some_and(|binding| binding.id == id) =>
                    {
                        rsx! {
                            {portal_record_body(page, port.clone(), &holding_slug, refresh.clone())}
                        }
                    }
                    View::Ready(Some(_)) => not_found("Customer access not found"),
                    View::Ready(None) => not_found("Customer access not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CustomerPortalList(port: Arc<dyn SupportPort>, holding_slug: String) -> Element {
    let mut scope = use_signal(|| holding_slug.clone());
    let mut picked = use_signal(|| None::<String>);
    let mut q_query = use_signal(String::new);
    let mut q_page = use_signal(|| 0usize);
    if *scope.peek() != holding_slug {
        scope.set(holding_slug.clone());
        picked.set(None);
        q_query.set(String::new());
        q_page.set(0);
    }
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        picked.set(None);
    }
    let list = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = scope.read().clone();
        let done = p.customer_portal_workspace().await;
        fresh(
            accept(Arc::ptr_eq(&live_port.peek(), &p), *scope.peek() == held),
            done,
        )
        .await
    });
    let got = list.read();
    let (items, list_error, ready) = match view((*got).as_ref()) {
        View::Ready(page) => (page.items.clone(), None, customer_portal_ready(page)),
        View::Fail(error) => (Vec::new(), Some(error.clone()), false),
        View::Wait => (Vec::new(), None, false),
    };
    let waiting = (*got).is_none();
    let query_now = q_query.read().clone();
    let returned = items.len();
    let filtered = filter_customer_portal(&items, &query_now);
    let (window_items, page_now, pages_now) =
        queue_window(&filtered, *q_page.read(), QUEUE_PAGE_SIZE);
    let rows: Vec<Row> = window_items.iter().map(customer_portal_row).collect();
    let filtering = !query_now.trim().is_empty();
    let mut count_line = format!("Support requests returned: {returned}");
    if filtered.len() != returned {
        count_line.push_str(&format!(" · {} matching", filtered.len()));
    }
    if pages_now > 0 {
        count_line.push_str(&format!(" · page {} of {}", page_now + 1, pages_now));
    }
    if returned >= QUEUE_LIMIT {
        count_line.push_str(&format!(" · first {QUEUE_LIMIT} returned"));
    }
    let want = picked.read().clone();
    let picked_item = match &want {
        Some(id) => find_customer_portal_item(&items, id).cloned(),
        None => None,
    };
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("My support requests", &holding_slug)}
            p { class: "sup-muted", "Only the customer-facing summary and response approved for you appear here. Acknowledging a response does not close your Support ticket." }
            section { class: "sup-card", aria_label: "My support requests",
                h2 { class: "sup-h2", "My support requests" }
                if waiting {
                    p { class: "sup-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if returned > 0 {
                    div { class: "sup-queue-controls",
                        label { class: "sup-form-label", for: "sup-customer-portal-search",
                            "Search"
                            input {
                                id: "sup-customer-portal-search",
                                class: "sup-input",
                                value: "{query_now}",
                                placeholder: "Subject, summary, response…",
                                oninput: move |event| {
                                    q_query.set(event.value());
                                    q_page.set(0);
                                    picked.set(None);
                                },
                            }
                        }
                    }
                    p { class: "sup-muted", "{count_line}" }
                    if filtering {
                        button {
                            class: "sup-btn sup-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                q_query.set(String::new());
                                q_page.set(0);
                                picked.set(None);
                            },
                            "Clear search"
                        }
                    }
                }
                if !waiting && list_error.is_none() && !ready {
                    p { class: "sup-muted", role: "status", "Customer ticket access is not ready. Contact your administrator to finish setup." }
                }
                if ready && returned == 0 {
                    div { class: "sup-empty",
                        p { class: "sup-empty-title", "No support requests yet" }
                        p { class: "sup-muted", "Shared support responses will appear here as soon as they arrive." }
                    }
                }
                if returned > 0 && filtered.is_empty() {
                    div { class: "sup-empty",
                        p { class: "sup-empty-title", "No support requests match this search" }
                        p { class: "sup-muted", "Try a different search." }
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
                if pages_now > 1 {
                    div { class: "sup-queue-nav",
                        button {
                            class: "sup-btn sup-btn-ghost",
                            type: "button",
                            disabled: page_now == 0,
                            onclick: move |_| {
                                q_page.set(page_now.saturating_sub(1));
                                picked.set(None);
                            },
                            "Previous"
                        }
                        button {
                            class: "sup-btn sup-btn-ghost",
                            type: "button",
                            disabled: page_now + 1 >= pages_now,
                            onclick: move |_| {
                                q_page.set(page_now + 1);
                                picked.set(None);
                            },
                            "Next"
                        }
                    }
                }
            }
            if let Some(item) = &picked_item {
                CustomerPortalPanel {
                    key: "customer-{item.id}-v{item.version}",
                    port: TicketPort(port.clone()),
                    item: item.clone(),
                    on_refresh: refresh.clone(),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CustomerPortalRecord(
    port: Arc<dyn SupportPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let mut route = use_signal(|| (holding_slug.clone(), id.clone()));
    if !route_matches(&route.peek(), &holding_slug, &id) {
        route.set((holding_slug.clone(), id.clone()));
    }
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
    }
    let record = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = route.read().clone();
        let done = p.customer_portal_workspace().await;
        fresh(
            accept(Arc::ptr_eq(&live_port.peek(), &p), *route.peek() == held),
            done,
        )
        .await
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("My support requests", &holding_slug)}
            match view((*got).as_ref()) {
                View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                View::Fail(error) => fail_block(error, retry),
                View::Ready(page) => rsx! {
                    if !customer_portal_ready(page) {
                        section { class: "sup-card", aria_label: "Support request",
                            p { class: "sup-muted", role: "status", "Customer ticket access is not ready. Contact your administrator to finish setup." }
                        }
                    } else if let Some(item) = find_customer_portal_item(&page.items, &id) {
                        CustomerPortalPanel {
                            key: "customer-{item.id}-v{item.version}",
                            port: TicketPort(port.clone()),
                            item: item.clone(),
                            on_refresh: refresh.clone(),
                        }
                    } else {
                        section { class: "sup-card", aria_label: "Support request",
                            {not_found("Support request not found")}
                        }
                    }
                },
            }
        }
    }
}

#[component]
fn ServiceTeamEditor(
    port: TicketPort,
    options: ServiceTeamOptions,
    team: Option<ServiceTeam>,
    on_refresh: Callback<()>,
) -> Element {
    service_team_editor(port.0, options, team, on_refresh)
}

fn current_team_input(
    options: &ServiceTeamOptions,
    name: &str,
    active: bool,
    expected_version: i64,
    members: &[TeamHandler],
    coverage: &[TeamCoverageRow],
) -> Result<ServiceTeamInput, String> {
    build_service_team_input(options, name, active, expected_version, members, coverage)
}

fn service_team_editor(
    port: Arc<dyn SupportPort>,
    options: ServiceTeamOptions,
    team: Option<ServiceTeam>,
    on_refresh: Callback<()>,
) -> Element {
    let editing_id = team.as_ref().map(|item| item.id.clone());
    let expected_version = team.as_ref().map(|item| item.version).unwrap_or(1);
    let mut name = use_signal(|| team.as_ref().map(|item| item.name.clone()).unwrap_or_default());
    let mut active = use_signal(|| team.as_ref().map(|item| item.active).unwrap_or(true));
    let mut members_sel =
        use_signal(|| team.as_ref().map(|item| item.members.clone()).unwrap_or_default());
    let mut coverage_sel =
        use_signal(|| team.as_ref().map(|item| item.coverage.clone()).unwrap_or_default());
    let mut new_category = use_signal(String::new);
    let mut new_node = use_signal(String::new);
    let mut intent = use_signal(|| None::<ServiceTeamInput>);
    let mut held_port = use_signal(|| None::<Arc<dyn SupportPort>>);
    let mut preview_intent = use_signal(|| None::<ServiceTeamInput>);
    let mut key = use_signal(String::new);
    let mut kept_key = use_signal(String::new);
    let mut kept_intent = use_signal(|| None::<ServiceTeamInput>);
    let mut seq = use_signal(|| 0u64);
    let mut validation = use_signal(|| None::<String>);
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
    }
    let edit_for_submit = editing_id.clone();
    let submit = use_resource(move || {
        let edit_for_submit = edit_for_submit.clone();
        async move {
            let p = live_port.peek().clone();
            let edit = edit_for_submit.clone();
            let held_input = intent.peek().clone();
            match held_input {
                Some(input) => {
                    let held = key.peek().clone();
                    let done = p
                        .save_service_team_with_key(edit.as_deref(), &input, &held)
                        .await
                        .map(Some);
                    fresh(Arc::ptr_eq(&live_port.peek(), &p), done).await
                }
                None => Ok(None),
            }
        }
    });
    let edit_for_preview = editing_id.clone();
    let preview = use_resource(move || {
        let edit_for_preview = edit_for_preview.clone();
        async move {
            let p = live_port.read().clone();
            let edit = edit_for_preview.clone();
            let held_input = preview_intent.read().clone();
            match held_input {
                Some(input) => {
                    let done = p.preview_service_team(edit.as_deref(), &input).await;
                    fresh(
                        accept(
                            Arc::ptr_eq(&live_port.peek(), &p),
                            *preview_intent.peek() == Some(input.clone()),
                        ),
                        done,
                    )
                    .await
                    .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let pending_now =
        mutation_in_flight(intent.read().is_some(), receipt.is_some() || submit_error.is_some());
    let held_same_port = held_port_same(&held_port.read().clone(), &live_port.peek());
    let got_preview = preview.read();
    let (preview_done, preview_error) = match ((*got_preview).as_ref(), preview_intent.read().clone())
    {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let previewing = preview_intent.read().is_some() && (*got_preview).is_none();
    let name_now = name.read().clone();
    let active_now = *active.read();
    let members_now = members_sel.read().clone();
    let coverage_now = coverage_sel.read().clone();
    let category_now = new_category.read().clone();
    let node_now = new_node.read().clone();
    let validation_now = validation.read().clone();
    let receipt_done = receipt.clone();
    let preview_shown = preview_done.clone();
    let refresh_for_retry = on_refresh.clone();
    let held_uncertain = matches!(&submit_error, Some(SupportError::Unavailable(_)));
    let retry_submit = Callback::new(move |_: ()| {
        validation.set(None);
        if held_retry_ok(held_uncertain, held_same_port) {
            let mut s = submit;
            s.restart();
        } else {
            intent.set(None);
            held_port.set(None);
            key.set(String::new());
            kept_key.set(String::new());
            kept_intent.set(None);
            let mut s = submit;
            s.restart();
            refresh_for_retry.call(());
        }
    });
    let opts_preview = options.clone();
    let opts_save = options.clone();
    let opts_add = options.clone();
    let head_title = if editing_id.is_some() {
        "Edit service team"
    } else {
        "New service team"
    };
    rsx! {
        section { class: "sup-card", aria_label: "{head_title}",
            h2 { class: "sup-h2", "{head_title}" }
            p { class: "sup-muted", "Preview first: routing warnings appear before anything is saved. Saving changes routing for new work only; existing jobs keep their team." }
            label { class: "sup-form-label", for: "sup-team-name",
                "Team name"
                input {
                    id: "sup-team-name",
                    class: "sup-input",
                    value: "{name_now}",
                    oninput: move |event| name.set(event.value()),
                }
            }
            label { class: "sup-form-label", for: "sup-team-active",
                input {
                    id: "sup-team-active",
                    class: "sup-check",
                    type: "checkbox",
                    checked: active_now,
                    onclick: move |_| {
                        let now = *active.read();
                        active.set(!now);
                    },
                }
                "Active team"
            }
            p { class: "sup-form-label", "Team members" }
            for choice in options.members.clone() {
                {
                    let picked_for = choice.id.clone();
                    let picked_resp = choice.id.clone();
                    let checked = members_now
                        .iter()
                        .any(|member| member.user_id == choice.id);
                    let responsibility = members_now
                        .iter()
                        .find(|member| member.user_id == choice.id)
                        .map(|member| member.responsibility.clone())
                        .unwrap_or_else(|| "member".to_owned());
                    rsx! {
                        label { key: "member-{choice.id}", class: "sup-form-label", for: "sup-team-member-{choice.id}",
                            input {
                                id: "sup-team-member-{choice.id}",
                                class: "sup-check",
                                type: "checkbox",
                                checked: checked,
                                onclick: move |_| {
                                    let mut picked_now = members_sel.read().clone();
                                    if let Some(at) = picked_now
                                        .iter()
                                        .position(|member| member.user_id == picked_for)
                                    {
                                        picked_now.remove(at);
                                    } else {
                                        picked_now.push(TeamHandler {
                                            user_id: picked_for.clone(),
                                            responsibility: "member".to_owned(),
                                        });
                                    }
                                    members_sel.set(picked_now);
                                },
                            }
                            "{choice.name} ({choice.id})"
                            select {
                                id: "sup-team-responsibility-{choice.id}",
                                class: "sup-input",
                                aria_label: "Responsibility for {choice.name} ({choice.id})",
                                value: "{responsibility}",
                                disabled: !checked,
                                onchange: move |event| {
                                    let value = event.value();
                                    let mut picked_now = members_sel.read().clone();
                                    if let Some(member) = picked_now
                                        .iter_mut()
                                        .find(|member| member.user_id == picked_resp)
                                    {
                                        member.responsibility = value;
                                    }
                                    members_sel.set(picked_now);
                                },
                                option { value: "member", "Member" }
                                option { value: "lead", "Lead" }
                            }
                        }
                    }
                }
            }
            p { class: "sup-form-label", "Coverage" }
            for row in coverage_now.clone() {
                div { key: "cov-{row.category}-{row.scope_kind}-{row.scope_node_id}", class: "sup-row",
                    span { class: "sup-row-sub", "{row.category} · {row.scope_kind} · {row.scope_node_id}" }
                    button {
                        class: "sup-btn sup-btn-ghost",
                        type: "button",
                        onclick: move |_| {
                            let mut picked_now = coverage_sel.read().clone();
                            picked_now.retain(|item| {
                                !(item.category == row.category
                                    && item.scope_kind == row.scope_kind
                                    && item.scope_node_id == row.scope_node_id)
                            });
                            coverage_sel.set(picked_now);
                        },
                        "Remove"
                    }
                }
            }
            label { class: "sup-form-label", for: "sup-team-category",
                "Category"
                select {
                    id: "sup-team-category",
                    class: "sup-input",
                    value: "{category_now}",
                    onchange: move |event| new_category.set(event.value()),
                    option { value: "", "Choose a category" }
                    for choice in options.categories.clone() {
                        option { key: "cat-{choice.id}", value: "{choice.id}", "{choice.label}" }
                    }
                }
            }
            label { class: "sup-form-label", for: "sup-team-node",
                "Location"
                select {
                    id: "sup-team-node",
                    class: "sup-input",
                    value: "{node_now}",
                    onchange: move |event| new_node.set(event.value()),
                    option { value: "", "Choose a location" }
                    for choice in options.nodes.clone() {
                        option { key: "node-{choice.id}", value: "{choice.id}", "{choice.display_name} ({choice.kind})" }
                    }
                }
            }
            button {
                class: "sup-btn sup-btn-ghost",
                type: "button",
                onclick: move |_| {
                    let category = new_category.read().clone();
                    let node_id = new_node.read().clone();
                    let Some(node) = opts_add
                        .nodes
                        .iter()
                        .find(|choice| choice.id == node_id)
                    else {
                        validation.set(Some("Choose a location for this coverage.".to_owned()));
                        return;
                    };
                    let scope_kind = match node.kind.as_str() {
                        "company" => "holding",
                        other => other,
                    };
                    if category.trim().is_empty() {
                        validation.set(Some("Choose a category for this coverage.".to_owned()));
                        return;
                    }
                    validation.set(None);
                    let mut picked_now = coverage_sel.read().clone();
                    picked_now.push(TeamCoverageRow {
                        category,
                        scope_kind: scope_kind.to_owned(),
                        scope_node_id: node_id,
                    });
                    coverage_sel.set(picked_now);
                },
                "Add coverage"
            }
            if let Some(message) = &validation_now {
                p { class: "sup-error", role: "alert", "{message}" }
            }
            if let Some(error) = &preview_error {
                p { class: "sup-error", role: "alert", "{error_line(error)}" }
            }
            if let Some(done) = &preview_shown {
                div { class: "sup-done", role: "status",
                    p { class: "sup-empty-title", "Preview: version {done.previous_version} → {done.new_version}" }
                    for warning in done.warnings.clone() {
                        p { class: "sup-muted", "{warning}" }
                    }
                    p { class: "sup-muted", "{done.effect}" }
                }
            }
            if held_uncertain {
                {outcome_unknown_block()}
            }
            if let Some(error) = &submit_error {
                {fail_block(error, retry_submit)}
            }
            if let Some(done) = &receipt_done {
                div { class: "sup-done", role: "status",
                    p { class: "sup-empty-title", "Service team saved" }
                    p { class: "sup-muted", "{done.id} (version {done.version})." }
                    button {
                        class: "sup-btn sup-btn-ghost",
                        type: "button",
                        onclick: move |_| {
                            kept_key.set(key.read().clone());
                            kept_intent.set(intent.read().clone());
                            intent.set(None);
                            key.set(String::new());
                            preview_intent.set(None);
                            validation.set(None);
                            let mut s = submit;
                            s.restart();
                            let mut pv = preview;
                            pv.restart();
                            on_refresh.call(());
                        },
                        "Reload teams"
                    }
                }
            } else {
                div { class: "sup-actions",
                    button {
                        class: "sup-btn sup-btn-ghost",
                        type: "button",
                        disabled: previewing,
                        onclick: move |_| {
                            if previewing {
                                return;
                            }
                            match current_team_input(
                                &opts_preview,
                                &name.read(),
                                *active.read(),
                                expected_version,
                                &members_sel.read(),
                                &coverage_sel.read(),
                            ) {
                                Ok(input) => {
                                    validation.set(None);
                                    preview_intent.set(Some(input));
                                    let mut pv = preview;
                                    pv.restart();
                                }
                                Err(message) => validation.set(Some(message)),
                            }
                        },
                        "Preview changes"
                    }
                    button {
                        class: "sup-btn",
                        type: "button",
                        disabled: submitting,
                        onclick: move |_| {
                            if pending_now {
                                return;
                            }
                            match current_team_input(
                                &opts_save,
                                &name.read(),
                                *active.read(),
                                expected_version,
                                &members_sel.read(),
                                &coverage_sel.read(),
                            ) {
                                Ok(input) => {
                                    validation.set(None);
                                    let live_key = key.read().clone();
                                    let live_intent = intent.read().clone();
                                    let held_key = kept_key.read().clone();
                                    let held_intent = kept_intent.read().clone();
                                    let plan = if held_same_port {
                                        key_plan(
                                            held_uncertain,
                                            &live_key,
                                            live_intent.as_ref(),
                                            &held_key,
                                            held_intent.as_ref(),
                                            &input,
                                            same_service_team_input,
                                            false,
                                        )
                                    } else if uncertain_port_changed(
                                        held_uncertain,
                                        held_same_port,
                                    ) {
                                        KeyPlan::BlockEdit
                                    } else {
                                        KeyPlan::Mint
                                    };
                                    match plan {
                                        KeyPlan::BlockEdit => {
                                            validation.set(Some(
                                                EDIT_AFTER_UNCERTAIN.to_owned(),
                                            ));
                                            return;
                                        }
                                        KeyPlan::ReuseLive => {}
                                        KeyPlan::ReuseKept => {
                                            key.set(held_key);
                                        }
                                        KeyPlan::Mint => {
                                            let next = seq.read().saturating_add(1);
                                            match mint("service-team-save", next) {
                                                Some(fresh) => {
                                                    seq.set(next);
                                                    key.set(fresh.clone());
                                                    kept_key.set(fresh);
                                                    kept_intent.set(Some(input.clone()));
                                                }
                                                None => {
                                                    validation.set(Some(
                                                        ENTROPY_ERROR.to_owned(),
                                                    ));
                                                    return;
                                                }
                                            }
                                        }
                                    }
                                    held_port.set(Some(live_port.read().clone()));
                                    intent.set(Some(input));
                                    let mut s = submit;
                                    s.restart();
                                }
                                Err(message) => validation.set(Some(message)),
                            }
                        },
                        "Save service team"
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn ServiceTeamList(port: Arc<dyn SupportPort>, holding_slug: String) -> Element {
    let mut scope = use_signal(|| holding_slug.clone());
    let mut picked = use_signal(|| None::<String>);
    let mut draft = use_signal(|| 0u64);
    let mut q_active = use_signal(String::new);
    let mut q_query = use_signal(String::new);
    let mut q_page = use_signal(|| 0usize);
    if *scope.peek() != holding_slug {
        scope.set(holding_slug.clone());
        picked.set(None);
        q_active.set(String::new());
        q_query.set(String::new());
        q_page.set(0);
    }
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        picked.set(None);
    }
    let list = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = scope.read().clone();
        let done = p.service_team_options().await;
        fresh(
            accept(Arc::ptr_eq(&live_port.peek(), &p), *scope.peek() == held),
            done,
        )
        .await
    });
    let got = list.read();
    let (options, list_error) = match view((*got).as_ref()) {
        View::Ready(page) => (Some(page.clone()), None),
        View::Fail(error) => (None, Some(error.clone())),
        View::Wait => (None, None),
    };
    let waiting = (*got).is_none();
    let want = picked.read().clone();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let active_now = q_active.read().clone();
    let query_now = q_query.read().clone();
    let teams: Vec<ServiceTeam> = options
        .as_ref()
        .map(|page| page.teams.clone())
        .unwrap_or_default();
    let returned = teams.len();
    let active_count = teams.iter().filter(|team| team.active).count();
    let inactive_count = returned - active_count;
    let filtered = filter_service_teams(&teams, &active_now, &query_now);
    let (window_items, page_now, pages_now) =
        queue_window(&filtered, *q_page.read(), QUEUE_PAGE_SIZE);
    let rows: Vec<Row> = window_items.iter().map(service_team_row).collect();
    let filtering = !active_now.is_empty() || !query_now.trim().is_empty();
    let mut count_line = format!("Service teams returned: {returned}");
    if filtered.len() != returned {
        count_line.push_str(&format!(" · {} matching", filtered.len()));
    }
    if pages_now > 0 {
        count_line.push_str(&format!(" · page {} of {}", page_now + 1, pages_now));
    }
    if returned >= QUEUE_LIMIT {
        count_line.push_str(&format!(" · first {QUEUE_LIMIT} returned"));
    }
    let picked_team = match (&options, &want) {
        (Some(page), Some(id)) => find_service_team(page, id),
        _ => None,
    };
    let editor_key = match &picked_team {
        Some(team) => format!("team-{}-v{}", team.id, team.version),
        None => format!("team-new-{}", draft.read()),
    };
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Service teams", &holding_slug)}
            p { class: "sup-muted", "Company owners route new service work to these teams. Preview shows routing warnings before saving; existing jobs keep their team until an explicit repair." }
            section { class: "sup-card", aria_label: "Service teams",
                h2 { class: "sup-h2", "Service teams" }
                if returned > 0 {
                    div { class: "sup-queue-controls",
                        label { class: "sup-form-label", for: "sup-team-filter-active",
                            "State"
                            select {
                                id: "sup-team-filter-active",
                                class: "sup-input",
                                value: "{active_now}",
                                onchange: move |event| {
                                    q_active.set(event.value());
                                    q_page.set(0);
                                    picked.set(None);
                                },
                                option { value: "", "All teams" }
                                option { value: "active", "Active ({active_count})" }
                                option { value: "inactive", "Inactive ({inactive_count})" }
                            }
                        }
                        label { class: "sup-form-label", for: "sup-team-filter-search",
                            "Search"
                            input {
                                id: "sup-team-filter-search",
                                class: "sup-input",
                                value: "{query_now}",
                                placeholder: "Team, member, category, location…",
                                oninput: move |event| {
                                    q_query.set(event.value());
                                    q_page.set(0);
                                    picked.set(None);
                                },
                            }
                        }
                    }
                    p { class: "sup-muted", "{count_line}" }
                    if filtering {
                        button {
                            class: "sup-btn sup-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                q_active.set(String::new());
                                q_query.set(String::new());
                                q_page.set(0);
                                picked.set(None);
                            },
                            "Clear filters"
                        }
                    }
                }
                if waiting {
                    p { class: "sup-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if returned > 0 && filtered.is_empty() {
                    div { class: "sup-empty",
                        p { class: "sup-empty-title", "No service teams match this filter" }
                        p { class: "sup-muted", "Try a different state or search." }
                    }
                }
                if let Some(page) = &options {
                    if page.teams.is_empty() {
                        div { class: "sup-empty",
                            p { class: "sup-empty-title", "No service teams yet" }
                            p { class: "sup-muted", "A company owner can create the first team below." }
                        }
                    }
                    if !page.owner {
                        p { class: "sup-muted", role: "status", "Only a company owner can change service teams." }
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
                if pages_now > 1 {
                    div { class: "sup-queue-nav",
                        button {
                            class: "sup-btn sup-btn-ghost",
                            type: "button",
                            disabled: page_now == 0,
                            onclick: move |_| {
                                q_page.set(page_now.saturating_sub(1));
                                picked.set(None);
                            },
                            "Previous"
                        }
                        button {
                            class: "sup-btn sup-btn-ghost",
                            type: "button",
                            disabled: page_now + 1 >= pages_now,
                            onclick: move |_| {
                                q_page.set(page_now + 1);
                                picked.set(None);
                            },
                            "Next"
                        }
                    }
                }
                if let Some(page) = &options {
                    if page.owner {
                        button {
                            class: "sup-btn sup-btn-ghost",
                            type: "button",
                            onclick: move |_| {
                                picked.set(None);
                                let next = draft.read().saturating_add(1);
                                draft.set(next);
                            },
                            "New service team"
                        }
                    }
                }
            }
            if let Some(page) = &options {
                if page.owner {
                    ServiceTeamEditor {
                        key: "{editor_key}",
                        port: TicketPort(port.clone()),
                        options: page.clone(),
                        team: picked_team.clone(),
                        on_refresh: refresh.clone(),
                    }
                }
            }
        }
    }
}

pub fn find_service_team(options: &ServiceTeamOptions, id: &str) -> Option<ServiceTeam> {
    let want = id.trim();
    if want.is_empty() {
        return None;
    }
    options
        .teams
        .iter()
        .find(|team| team.id == want)
        .cloned()
}

pub fn service_team_record_view<'a>(
    route: &(String, String),
    port_epoch: u64,
    got: Option<
        &'a (((String, String), u64), Result<Option<ServiceTeamOptions>, SupportError>),
    >,
) -> View<'a, Option<ServiceTeamOptions>> {
    match got {
        Some((loaded, Ok(options))) if loaded.0 == *route && loaded.1 == port_epoch => {
            View::Ready(options)
        }
        Some((loaded, Err(error))) if loaded.0 == *route && loaded.1 == port_epoch => {
            View::Fail(error)
        }
        _ => View::Wait,
    }
}

pub fn service_team_member_name(options: &ServiceTeamOptions, user_id: &str) -> String {
    options
        .members
        .iter()
        .find(|member| member.id == user_id)
        .map(|member| member.name.clone())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| user_id.to_owned())
}

pub fn service_team_node_name(options: &ServiceTeamOptions, node_id: &str) -> String {
    options
        .nodes
        .iter()
        .find(|node| node.id == node_id)
        .map(|node| node.display_name.clone())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| node_id.to_owned())
}

fn service_team_record_block(options: &ServiceTeamOptions, team: &ServiceTeam) -> Element {
    let state = if team.active { "active" } else { "inactive" };
    rsx! {
        div {
            h2 { class: "sup-h2", "{team.name}" }
            p { class: "sup-muted", "{state} · v{team.version}" }
            p { class: "sup-empty-title", "Members" }
            if team.members.is_empty() {
                p { class: "sup-muted", "No members recorded." }
            }
            div { class: "sup-rows",
                for member in team.members.clone() {
                    div { class: "sup-row", key: "{member.user_id}",
                        span {
                            span { class: "sup-row-title", "{service_team_member_name(options, &member.user_id)}" }
                            span { class: "sup-row-sub", "{member.user_id}" }
                        }
                        span { class: "sup-row-tag", "{member.responsibility}" }
                    }
                }
            }
            p { class: "sup-empty-title", "Coverage" }
            if team.coverage.is_empty() {
                p { class: "sup-muted", "No coverage recorded." }
            }
            div { class: "sup-rows",
                for row in team.coverage.clone() {
                    div { class: "sup-row", key: "{row.category}-{row.scope_kind}-{row.scope_node_id}",
                        span {
                            span { class: "sup-row-title", "{row.category}" }
                            span { class: "sup-row-sub", "{service_team_node_name(options, &row.scope_node_id)}" }
                        }
                        span { class: "sup-row-tag", "{row.scope_kind}" }
                    }
                }
            }
        }
    }
}

#[component]
fn ServiceTeamRevisionsPanel(port: TicketPort, team_id: String) -> Element {
    service_team_revisions_panel(port.0, team_id)
}

fn service_team_revisions_panel(port: Arc<dyn SupportPort>, team_id: String) -> Element {
    let mut epoch = use_signal(|| team_id.clone());
    if *epoch.peek() != team_id {
        epoch.set(team_id.clone());
    }
    let mut live_port = use_signal(|| port.clone());
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
    }
    let load = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = epoch.read().clone();
        let done = p.service_team_revisions(&held).await;
        fresh(
            accept(Arc::ptr_eq(&live_port.peek(), &p), *epoch.peek() == held),
            done,
        )
        .await
    });
    let retry = Callback::new(move |_: ()| {
        let mut r = load;
        r.restart();
    });
    let got = load.read();
    let rows: Vec<Row> = match view((*got).as_ref()) {
        View::Ready(Some(revisions)) => revisions
            .iter()
            .map(|revision| service_team_revision_row(&team_id, revision))
            .collect(),
        _ => Vec::new(),
    };
    rsx! {
        p { class: "sup-empty-title", "Revision history" }
        p { class: "sup-muted", "Saved configurations for this team, newest first. Existing jobs keep their team until an explicit repair." }
        match view((*got).as_ref()) {
            View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
            View::Fail(error) => fail_block(error, retry),
            View::Ready(_) if rows.is_empty() => rsx! {
                p { class: "sup-muted", "No revisions recorded." }
            },
            View::Ready(_) => rsx! {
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
            },
        }
    }
}

#[allow(non_snake_case)]
pub fn ServiceTeamRecord(port: Arc<dyn SupportPort>, holding_slug: String, id: String) -> Element {
    service_team_record_screen(port, holding_slug, id)
}

#[allow(non_snake_case)]
pub fn ServiceTeamRecordSection(
    port: Arc<dyn SupportPort>,
    holding_slug: String,
    id: String,
    section: String,
) -> Element {
    if !record_section_ok(&section) {
        return section_not_found(
            "Service team",
            &holding_slug,
            "Service team",
            "Service team not found",
        );
    }
    service_team_record_screen(port, holding_slug, id)
}

fn service_team_record_screen(
    port: Arc<dyn SupportPort>,
    holding_slug: String,
    id: String,
) -> Element {
    let mut route = use_signal(|| (holding_slug.clone(), id.clone()));
    if !route_matches(&route.peek(), &holding_slug, &id) {
        route.set((holding_slug.clone(), id.clone()));
    }
    let mut live_port = use_signal(|| port.clone());
    let mut port_epoch = use_signal(|| 0u64);
    if !Arc::ptr_eq(&live_port.peek(), &port) {
        live_port.set(port.clone());
        let next = port_epoch.peek().saturating_add(1);
        port_epoch.set(next);
    }
    let record = use_resource(move || async move {
        let p = live_port.read().clone();
        let held = route.read().clone();
        let held_epoch = *port_epoch.read();
        let want = held.1.clone();
        let done = if want.trim().is_empty() {
            Err(SupportError::Invalid("team id is required".into()))
        } else {
            p.service_team_options().await.map(Some)
        };
        let result = fresh(
            accept(Arc::ptr_eq(&live_port.peek(), &p), *route.peek() == held),
            done,
        )
        .await;
        ((held, held_epoch), result)
    });
    let got = record.read();
    let retry = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        let mut r = record;
        r.restart();
    });
    rsx! {
        div { class: "sup-root",
            style { "{CSS}" }
            {head("Service team", &holding_slug)}
            section { class: "sup-card", aria_label: "Service team",
                match service_team_record_view(
                    &(holding_slug.clone(), id.clone()),
                    *port_epoch.read(),
                    (*got).as_ref(),
                ) {
                    View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(None) => not_found("Service team not found"),
                    View::Ready(Some(options)) => {
                        match find_service_team(options, &id) {
                            Some(team) => rsx! {
                                {service_team_record_block(options, &team)}
                                if options.owner {
                                    ServiceTeamEditor {
                                        key: "team-{team.id}-v{team.version}",
                                        port: TicketPort(port.clone()),
                                        options: options.clone(),
                                        team: Some(team.clone()),
                                        on_refresh: refresh.clone(),
                                    }
                                    ServiceTeamRevisionsPanel {
                                        key: "revisions-{team.id}-v{team.version}",
                                        port: TicketPort(port.clone()),
                                        team_id: team.id.clone(),
                                    }
                                } else {
                                    p { class: "sup-muted", role: "status", "Only a company owner can change service teams." }
                                }
                            },
                            None => not_found("Service team not found"),
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::Fut;

    #[test]
    fn route_matches_rejects_prior_slug_and_record() {
        let route = ("acme".to_owned(), "t-1".to_owned());
        assert!(route_matches(&route, "acme", "t-1"));
        assert!(!route_matches(&route, "northstar", "t-1"));
        assert!(!route_matches(&route, "acme", "t-2"));
        assert!(!route_matches(&route, "northstar", "t-2"));
    }

    #[test]
    fn stale_completion_rejected_after_port_or_scope_change() {
        assert!(accept(true, true));
        assert!(!accept(false, true));
        assert!(!accept(true, false));
        assert!(!accept(false, false));
    }

    #[test]
    fn stale_completion_is_uncertain_and_never_a_safe_resend() {
        let stale_ok: Result<i64, SupportError> = fresh_result(false, Ok(7));
        assert!(matches!(stale_ok, Err(SupportError::Unavailable(_))));
        let stale_err: Result<i64, SupportError> =
            fresh_result(false, Err(SupportError::Conflict("old".to_owned())));
        assert!(matches!(stale_err, Err(SupportError::Unavailable(_))));
        assert!(matches!(fresh_result(true, Ok(7)), Ok(7)));
        assert!(matches!(
            fresh_result::<i64>(true, Err(SupportError::Denied("no".to_owned()))),
            Err(SupportError::Denied(_))
        ));
        let uncertain = matches!(stale_ok, Err(SupportError::Unavailable(_)));
        assert!(held_retry_ok(uncertain, true));
        assert!(!held_retry_ok(uncertain, false));
    }

    #[test]
    fn mutation_in_flight_only_while_intent_awaits_result() {
        assert!(mutation_in_flight(true, false));
        assert!(!mutation_in_flight(true, true));
        assert!(!mutation_in_flight(false, false));
        assert!(!mutation_in_flight(false, true));
    }

    #[test]
    fn portal_decision_conflict_only_for_decisions_in_conflict() {
        let approve = PortalDecisionInput::Approve {
            expected_version: 1,
            reason: "reviewed the summary".to_owned(),
        };
        let reject = PortalDecisionInput::Reject {
            expected_version: 1,
            reason: "summary is not safe to share".to_owned(),
        };
        let revoke = PortalDecisionInput::Revoke {
            expected_version: 1,
            reason: "customer access no longer needed".to_owned(),
        };
        let conflict =
            SupportError::Conflict("Reload the current customer access.".to_owned());
        assert!(portal_decision_conflict(&conflict, &approve));
        assert!(portal_decision_conflict(&conflict, &reject));
        assert!(portal_decision_conflict(&conflict, &revoke));
        assert!(!portal_decision_conflict(
            &SupportError::Unavailable("down".to_owned()),
            &approve
        ));
        assert!(!portal_decision_conflict(
            &SupportError::Denied("no".to_owned()),
            &approve
        ));
        assert!(!portal_decision_conflict(
            &SupportError::Invalid("bad".to_owned()),
            &approve
        ));
    }

    #[test]
    fn ticket_owner_conflict_only_for_owner_actions_in_conflict() {
        let triage = TicketChangeInput::Triage {
            expected_version: 1,
            reason: "assign".to_owned(),
            owner_id: "owner-user".to_owned(),
            due_date: "2026-01-02".to_owned(),
        };
        let reassign = TicketChangeInput::Reassign {
            expected_version: 1,
            reason: "reassign".to_owned(),
            owner_id: "owner-user".to_owned(),
            due_date: "2026-01-02".to_owned(),
        };
        let start = TicketChangeInput::Start {
            expected_version: 1,
            reason: "start".to_owned(),
        };
        let conflict =
            SupportError::Conflict("Choose a currently eligible Support owner.".to_owned());
        assert!(ticket_owner_conflict(&conflict, &triage));
        assert!(ticket_owner_conflict(&conflict, &reassign));
        assert!(!ticket_owner_conflict(&conflict, &start));
        assert!(!ticket_owner_conflict(
            &SupportError::Unavailable("down".to_owned()),
            &triage
        ));
        assert!(!ticket_owner_conflict(
            &SupportError::Denied("no".to_owned()),
            &reassign
        ));
    }

    #[test]
    fn ticket_resolve_reopen_conflict_only_for_resolve_reopen_in_conflict() {
        let resolve = TicketChangeInput::Resolve {
            expected_version: 1,
            reason: "resolved".to_owned(),
        };
        let reopen = TicketChangeInput::Reopen {
            expected_version: 1,
            reason: "reopened".to_owned(),
        };
        let start = TicketChangeInput::Start {
            expected_version: 1,
            reason: "start".to_owned(),
        };
        let conflict =
            SupportError::Conflict("Review the current ticket state.".to_owned());
        assert!(ticket_resolve_reopen_conflict(&conflict, &resolve));
        assert!(ticket_resolve_reopen_conflict(&conflict, &reopen));
        assert!(!ticket_resolve_reopen_conflict(&conflict, &start));
        assert!(!ticket_resolve_reopen_conflict(
            &SupportError::Unavailable("down".to_owned()),
            &resolve
        ));
        assert!(!ticket_resolve_reopen_conflict(
            &SupportError::Denied("no".to_owned()),
            &reopen
        ));
    }

    #[test]
    fn incident_reassign_conflict_only_for_reassign_in_conflict() {
        let reassign = IncidentChangeInput::Reassign {
            expected_version: 1,
            reason: "escalate to resolver".to_owned(),
            owner_id: "resolver-user".to_owned(),
            due_date: "2026-01-02".to_owned(),
        };
        let start = IncidentChangeInput::Start {
            expected_version: 1,
            reason: "start".to_owned(),
        };
        let conflict =
            SupportError::Conflict("Review the current incident state.".to_owned());
        assert!(incident_reassign_conflict(&conflict, &reassign));
        assert!(!incident_reassign_conflict(&conflict, &start));
        assert!(!incident_reassign_conflict(
            &SupportError::Unavailable("down".to_owned()),
            &reassign
        ));
        assert!(!incident_reassign_conflict(
            &SupportError::Denied("no".to_owned()),
            &reassign
        ));
    }

    #[test]
    fn uncertain_port_change_blocks_direct_resend_only() {
        assert!(uncertain_port_changed(true, false));
        assert!(!uncertain_port_changed(true, true));
        assert!(!uncertain_port_changed(false, false));
        assert!(!uncertain_port_changed(false, true));
        assert!(!held_retry_ok(true, false));
    }

    #[test]
    fn resolve_and_reply_second_activation_blocked_while_pending() {
        assert!(mutation_in_flight(true, false || false));
        assert!(!mutation_in_flight(true, true || false));
        assert!(!mutation_in_flight(true, false || true));
    }

    struct HeldStub;

    impl SupportPort for HeldStub {
        fn list_tickets<'a>(&'a self) -> Fut<'a, TicketPage> {
            Box::pin(async move {
                Err(SupportError::Unavailable("stub".to_owned()))
            })
        }

        fn get_ticket<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Ticket>> {
            Box::pin(async move {
                Err(SupportError::Unavailable("stub".to_owned()))
            })
        }

        fn list_incidents<'a>(&'a self) -> Fut<'a, IncidentPage> {
            Box::pin(async move {
                Err(SupportError::Unavailable("stub".to_owned()))
            })
        }

        fn get_incident<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Incident>> {
            Box::pin(async move {
                Err(SupportError::Unavailable("stub".to_owned()))
            })
        }
    }

    #[test]
    fn held_retry_requires_uncertain_outcome_and_originating_port() {
        assert!(held_retry_ok(true, true));
        assert!(!held_retry_ok(true, false));
        assert!(!held_retry_ok(false, true));
        assert!(!held_retry_ok(false, false));
    }

    #[test]
    fn held_port_same_tracks_originating_port() {
        let first: Arc<dyn SupportPort> = Arc::new(HeldStub);
        let again = first.clone();
        let other: Arc<dyn SupportPort> = Arc::new(HeldStub);
        assert!(held_port_same(&Some(first.clone()), &first));
        assert!(held_port_same(&Some(again), &first));
        assert!(!held_port_same(&Some(other), &first));
        assert!(!held_port_same(&None, &first));
    }

    fn inc(id: &str, severity: &str, status: &str, owner_id: &str) -> Incident {
        Incident {
            id: id.to_owned(),
            title: format!("Incident {id}"),
            impact: "Branch offline".to_owned(),
            severity: severity.to_owned(),
            status: status.to_owned(),
            owner_id: owner_id.to_owned(),
            due_date: "2026-12-21".to_owned(),
            version: 1,
        }
    }

    fn sess(id: &str, effective_status: &str, customer_name: &str) -> SupportSession {
        SupportSession {
            id: id.to_owned(),
            ticket_id: "t1".to_owned(),
            ticket_version: 1,
            title: "Printer help".to_owned(),
            order_number: "SO-9".to_owned(),
            customer_name: customer_name.to_owned(),
            requested_for: "u9".to_owned(),
            requested_for_name: "Fern".to_owned(),
            reason: "Needs remote help".to_owned(),
            status: "pending".to_owned(),
            effective_status: effective_status.to_owned(),
            created_by: "u1".to_owned(),
            reviewed_by: String::new(),
            expires_at: 1_767_229_200_000,
            version: 1,
            can_review: false,
            can_manage: false,
            can_approve: false,
            can_issue_capability: false,
        }
    }

    #[test]
    fn incident_statuses_are_distinct_in_first_seen_order() {
        let items = vec![
            inc("i1", "high", "investigating", "u2"),
            inc("i2", "low", "open", "u3"),
            inc("i3", "high", "investigating", "u2"),
            inc("i4", "low", "", "u3"),
        ];
        assert_eq!(incident_statuses(&items), vec!["investigating", "open"]);
        assert!(incident_statuses(&[]).is_empty());
    }

    #[test]
    fn filter_incidents_matches_status_then_search_fields() {
        let items = vec![
            inc("i1", "high", "investigating", "u2"),
            inc("i2", "low", "open", "u3"),
            inc("i3", "critical", "open", "u2"),
        ];
        let ids = |found: Vec<Incident>| {
            found.iter().map(|item| item.id.clone()).collect::<Vec<_>>()
        };
        assert_eq!(ids(filter_incidents(&items, "", "")), vec!["i1", "i2", "i3"]);
        assert_eq!(ids(filter_incidents(&items, "open", "")), vec!["i2", "i3"]);
        assert_eq!(ids(filter_incidents(&items, "", "HIGH")), vec!["i1"]);
        assert_eq!(ids(filter_incidents(&items, "open", "u2")), vec!["i3"]);
        assert_eq!(ids(filter_incidents(&items, "", "2026-12-21")), vec!["i1", "i2", "i3"]);
        assert!(filter_incidents(&items, "closed", "").is_empty());
        assert!(filter_incidents(&items, "", "nothing-matches").is_empty());
    }

    #[test]
    fn session_statuses_use_effective_status_distinctly() {
        let items = vec![
            sess("s1", "requested", "Acme Co"),
            sess("s2", "approved", "Beta Ltd"),
            sess("s3", "requested", "Acme Co"),
            sess("s4", "", "Beta Ltd"),
        ];
        assert_eq!(session_statuses(&items), vec!["requested", "approved"]);
        assert!(session_statuses(&[]).is_empty());
    }

    #[test]
    fn filter_sessions_matches_effective_status_then_search_fields() {
        let items = vec![
            sess("s1", "requested", "Acme Co"),
            sess("s2", "approved", "Beta Ltd"),
            sess("s3", "requested", "Gamma Inc"),
        ];
        let ids = |found: Vec<SupportSession>| {
            found.iter().map(|item| item.id.clone()).collect::<Vec<_>>()
        };
        assert_eq!(ids(filter_sessions(&items, "", "")), vec!["s1", "s2", "s3"]);
        assert_eq!(ids(filter_sessions(&items, "requested", "")), vec!["s1", "s3"]);
        assert_eq!(ids(filter_sessions(&items, "", "beta")), vec!["s2"]);
        assert_eq!(ids(filter_sessions(&items, "requested", "acme")), vec!["s1"]);
        assert_eq!(ids(filter_sessions(&items, "", "so-9")), vec!["s1", "s2", "s3"]);
        assert_eq!(ids(filter_sessions(&items, "", "fern")), vec!["s1", "s2", "s3"]);
        assert!(filter_sessions(&items, "expired", "").is_empty());
    }

    fn kept_general() -> CreateTicket {
        CreateTicket::General {
            title: "Printer down".to_owned(),
            issue: "Branch printer is down".to_owned(),
        }
    }

    #[test]
    fn ticket_key_plan_reuses_kept_after_reload_for_identical_intent() {
        let kept = kept_general();
        let plan = ticket_key_plan(false, "", None, "support-ticket-kept-1", Some(&kept), &kept);
        assert_eq!(plan, TicketKeyPlan::ReuseKept);
        let trimmed = build_create_general("  Printer down  ", " Branch printer is down ")
            .unwrap_or_else(|message| panic!("trimmed intent rejected: {message}"));
        let plan = ticket_key_plan(
            false,
            "",
            None,
            "support-ticket-kept-1",
            Some(&kept),
            &trimmed,
        );
        assert_eq!(plan, TicketKeyPlan::ReuseKept);
    }

    #[test]
    fn ticket_key_plan_mints_fresh_for_changed_intent_after_reload() {
        let kept = kept_general();
        let other = CreateTicket::General {
            title: "Printer down again".to_owned(),
            issue: "Branch printer is down".to_owned(),
        };
        let plan = ticket_key_plan(
            false,
            "",
            None,
            "support-ticket-kept-1",
            Some(&kept),
            &other,
        );
        assert_eq!(plan, TicketKeyPlan::Mint);
        let plan = ticket_key_plan(false, "", None, "", Some(&kept), &kept);
        assert_eq!(plan, TicketKeyPlan::Mint);
        let plan = ticket_key_plan(false, "", None, "support-ticket-kept-1", None, &kept);
        assert_eq!(plan, TicketKeyPlan::Mint);
    }

    #[test]
    fn ticket_key_plan_preserves_try_again_semantics() {
        let kept = kept_general();
        let other = CreateTicket::General {
            title: "Printer down again".to_owned(),
            issue: "Branch printer is down".to_owned(),
        };
        let plan = ticket_key_plan(
            true,
            "support-ticket-live-1",
            Some(&kept),
            "support-ticket-live-1",
            Some(&kept),
            &other,
        );
        assert_eq!(plan, TicketKeyPlan::BlockEdit);
        let plan = ticket_key_plan(
            true,
            "support-ticket-live-1",
            Some(&kept),
            "support-ticket-live-1",
            Some(&kept),
            &kept,
        );
        assert_eq!(plan, TicketKeyPlan::ReuseLive);
    }

    #[test]
    fn incident_key_plan_reuses_kept_after_reload_for_identical_intent() {
        let kept = CreateIncident {
            ticket_id: "ticket-1".to_owned(),
            ticket_version: 3,
            title: "Bridge down".to_owned(),
            impact: "Branch offline".to_owned(),
            severity: "high".to_owned(),
            owner_id: "user-1".to_owned(),
            due_date: "2026-12-21".to_owned(),
        };
        let plan = key_plan(
            false,
            "",
            None,
            "support-incident-kept-1",
            Some(&kept),
            &kept,
            same_incident_create,
            true,
        );
        assert_eq!(plan, KeyPlan::ReuseKept);
        let mut changed = kept.clone();
        changed.title = "Bridge down again".to_owned();
        let plan = key_plan(
            false,
            "",
            None,
            "support-incident-kept-1",
            Some(&kept),
            &changed,
            same_incident_create,
            true,
        );
        assert_eq!(plan, KeyPlan::Mint);
        let plan = key_plan(
            true,
            "support-incident-live-1",
            Some(&kept),
            "support-incident-live-1",
            Some(&kept),
            &kept,
            same_incident_create,
            true,
        );
        assert_eq!(plan, KeyPlan::ReuseLive);
        let plan = key_plan(
            true,
            "support-incident-live-1",
            Some(&kept),
            "support-incident-live-1",
            Some(&kept),
            &changed,
            same_incident_create,
            true,
        );
        assert_eq!(plan, KeyPlan::BlockEdit);
    }

    #[test]
    fn session_key_plan_reuses_kept_after_reload_for_identical_intent() {
        let kept = CreateSession {
            ticket_id: "ticket-1".to_owned(),
            ticket_version: 3,
            requested_for: "user-1".to_owned(),
            expires_at: 1766304000000,
            reason: "Needs remote help".to_owned(),
        };
        let plan = key_plan(
            false,
            "",
            None,
            "support-session-kept-1",
            Some(&kept),
            &kept,
            same_session_create,
            false,
        );
        assert_eq!(plan, KeyPlan::ReuseKept);
        let mut changed = kept.clone();
        changed.reason = "Needs onsite help".to_owned();
        let plan = key_plan(
            false,
            "",
            None,
            "support-session-kept-1",
            Some(&kept),
            &changed,
            same_session_create,
            false,
        );
        assert_eq!(plan, KeyPlan::Mint);
        let plan = key_plan(
            false,
            "support-session-live-1",
            Some(&kept),
            "support-session-live-1",
            Some(&kept),
            &kept,
            same_session_create,
            false,
        );
        assert_eq!(plan, KeyPlan::Mint);
        let plan = key_plan(
            true,
            "support-session-live-1",
            Some(&kept),
            "support-session-live-1",
            Some(&kept),
            &kept,
            same_session_create,
            false,
        );
        assert_eq!(plan, KeyPlan::ReuseKept);
        let plan = key_plan(
            true,
            "support-session-live-1",
            Some(&kept),
            "support-session-live-1",
            Some(&kept),
            &changed,
            same_session_create,
            false,
        );
        assert_eq!(plan, KeyPlan::BlockEdit);
    }

    #[test]
    fn sla_policy_key_plan_reuses_kept_after_reload_for_identical_intent() {
        let kept = CreateSlaPolicy {
            name: "Support hours".to_owned(),
            reason: "Contract terms".to_owned(),
            spec: SlaPolicySpec {
                target_minutes: 480,
                pause_while_waiting: true,
                calendar: SlaCalendar {
                    timezone: "Asia/Bangkok".to_owned(),
                    weekdays: vec![1, 2, 3, 4, 5],
                    opens_at_minute: 540,
                    closes_at_minute: 1020,
                    holidays: Vec::new(),
                },
            },
        };
        let plan = key_plan(
            false,
            "",
            None,
            "support-sla-policy-kept-1",
            Some(&kept),
            &kept,
            same_create_sla_policy,
            false,
        );
        assert_eq!(plan, KeyPlan::ReuseKept);
        let mut changed = kept.clone();
        changed.name = "Support hours revised".to_owned();
        let plan = key_plan(
            false,
            "",
            None,
            "support-sla-policy-kept-1",
            Some(&kept),
            &changed,
            same_create_sla_policy,
            false,
        );
        assert_eq!(plan, KeyPlan::Mint);
        let plan = key_plan(
            false,
            "support-sla-policy-live-1",
            Some(&kept),
            "support-sla-policy-live-1",
            Some(&kept),
            &kept,
            same_create_sla_policy,
            false,
        );
        assert_eq!(plan, KeyPlan::Mint);
        let plan = key_plan(
            true,
            "support-sla-policy-live-1",
            Some(&kept),
            "support-sla-policy-live-1",
            Some(&kept),
            &kept,
            same_create_sla_policy,
            false,
        );
        assert_eq!(plan, KeyPlan::ReuseKept);
        let plan = key_plan(
            true,
            "support-sla-policy-live-1",
            Some(&kept),
            "support-sla-policy-live-1",
            Some(&kept),
            &changed,
            same_create_sla_policy,
            false,
        );
        assert_eq!(plan, KeyPlan::BlockEdit);
    }

    #[test]
    fn desk_key_plan_reuses_kept_after_reload_for_identical_intent() {
        let kept = CreateDeskRequest {
            kind: "it".to_owned(),
            category: "it".to_owned(),
            title: "Laptop".to_owned(),
            description: "Need laptop".to_owned(),
            location: "Bangkok".to_owned(),
            impact: "normal".to_owned(),
            branch_id: None,
            department_id: None,
            needed_date: "2026-12-24".to_owned(),
            currency: "THB".to_owned(),
            items: vec![DeskRequestItem {
                description: "Laptop".to_owned(),
                quantity: "1".to_owned(),
                unit: "piece".to_owned(),
                estimated_cost: "1000".to_owned(),
            }],
            parent_request_id: None,
        };
        let plan = key_plan(
            false,
            "",
            None,
            "support-desk-kept-1",
            Some(&kept),
            &kept,
            same_create_desk_request,
            true,
        );
        assert_eq!(plan, KeyPlan::ReuseKept);
        let mut changed = kept.clone();
        changed.title = "Desktop".to_owned();
        let plan = key_plan(
            false,
            "",
            None,
            "support-desk-kept-1",
            Some(&kept),
            &changed,
            same_create_desk_request,
            true,
        );
        assert_eq!(plan, KeyPlan::Mint);
        let plan = key_plan(
            true,
            "support-desk-live-1",
            Some(&kept),
            "support-desk-live-1",
            Some(&kept),
            &kept,
            same_create_desk_request,
            true,
        );
        assert_eq!(plan, KeyPlan::ReuseLive);
        let plan = key_plan(
            true,
            "support-desk-live-1",
            Some(&kept),
            "support-desk-live-1",
            Some(&kept),
            &changed,
            same_create_desk_request,
            true,
        );
        assert_eq!(plan, KeyPlan::BlockEdit);
    }

    #[test]
    fn service_team_key_plan_reuses_kept_after_reload_for_identical_intent() {
        let kept = ServiceTeamInput {
            name: "Field team".to_owned(),
            active: true,
            expected_version: 1,
            members: Vec::new(),
            coverage: Vec::new(),
        };
        let plan = key_plan(
            false,
            "",
            None,
            "support-team-kept-1",
            Some(&kept),
            &kept,
            same_service_team_input,
            false,
        );
        assert_eq!(plan, KeyPlan::ReuseKept);
        let mut changed = kept.clone();
        changed.name = "Field team revised".to_owned();
        let plan = key_plan(
            false,
            "",
            None,
            "support-team-kept-1",
            Some(&kept),
            &changed,
            same_service_team_input,
            false,
        );
        assert_eq!(plan, KeyPlan::Mint);
        let plan = key_plan(
            false,
            "support-team-live-1",
            Some(&kept),
            "support-team-live-1",
            Some(&kept),
            &kept,
            same_service_team_input,
            false,
        );
        assert_eq!(plan, KeyPlan::Mint);
        let plan = key_plan(
            true,
            "support-team-live-1",
            Some(&kept),
            "support-team-live-1",
            Some(&kept),
            &kept,
            same_service_team_input,
            false,
        );
        assert_eq!(plan, KeyPlan::ReuseKept);
        let plan = key_plan(
            true,
            "support-team-live-1",
            Some(&kept),
            "support-team-live-1",
            Some(&kept),
            &changed,
            same_service_team_input,
            false,
        );
        assert_eq!(plan, KeyPlan::BlockEdit);
    }

    #[test]
    fn portal_key_plan_reuses_kept_after_reload_for_identical_intent() {
        let kept = CreatePortalBinding {
            ticket_id: "ticket-1".to_owned(),
            ticket_version: 2,
            customer_name: "Ada".to_owned(),
            email: "ada@example.com".to_owned(),
            subject: "Case update".to_owned(),
            summary: "Summary".to_owned(),
            expires_at: 1893456000000,
            reason: "Customer request".to_owned(),
        };
        let plan = key_plan(
            false,
            "",
            None,
            "support-portal-kept-1",
            Some(&kept),
            &kept,
            same_portal_prepare,
            false,
        );
        assert_eq!(plan, KeyPlan::ReuseKept);
        let mut changed = kept.clone();
        changed.subject = "Case update revised".to_owned();
        let plan = key_plan(
            false,
            "",
            None,
            "support-portal-kept-1",
            Some(&kept),
            &changed,
            same_portal_prepare,
            false,
        );
        assert_eq!(plan, KeyPlan::Mint);
        let plan = key_plan(
            false,
            "support-portal-live-1",
            Some(&kept),
            "support-portal-live-1",
            Some(&kept),
            &kept,
            same_portal_prepare,
            false,
        );
        assert_eq!(plan, KeyPlan::Mint);
        let plan = key_plan(
            true,
            "support-portal-live-1",
            Some(&kept),
            "support-portal-live-1",
            Some(&kept),
            &kept,
            same_portal_prepare,
            false,
        );
        assert_eq!(plan, KeyPlan::ReuseKept);
        let plan = key_plan(
            true,
            "support-portal-live-1",
            Some(&kept),
            "support-portal-live-1",
            Some(&kept),
            &changed,
            same_portal_prepare,
            false,
        );
        assert_eq!(plan, KeyPlan::BlockEdit);
    }

    #[test]
    fn queue_window_slices_clamps_and_defaults_size() {
        let items: Vec<i32> = (1..=60).collect();
        let (page_items, page, pages) = queue_window(&items, 0, 30);
        assert_eq!(page_items.len(), 30);
        assert_eq!(page_items[0], 1);
        assert_eq!((page, pages), (0, 2));
        let (last, page, pages) = queue_window(&items, 99, 30);
        assert_eq!(last.len(), 30);
        assert_eq!(last[0], 31);
        assert_eq!((page, pages), (1, 2));
        let (defaulted, _, _) = queue_window(&items, 1, 0);
        assert_eq!(defaulted.len(), 30);
        assert_eq!(defaulted[0], 31);
        assert_eq!(QUEUE_PAGE_SIZE, 30);
        let (empty, page, pages) = queue_window::<i32>(&[], 4, 30);
        assert!(empty.is_empty());
        assert_eq!((page, pages), (0, 0));
    }

    #[test]
    fn build_create_source_accepts_each_supported_kind() {
        for kind in ["pos_sale", "pms_record", "asset"] {
            let built = build_create_source(kind, " rec-9 ", " 3 ", "Printer down", "Branch printer is down")
                .unwrap_or_else(|message| panic!("{kind} rejected: {message}"));
            assert_eq!(
                built,
                CreateTicket::Source {
                    kind: kind.to_owned(),
                    id: "rec-9".to_owned(),
                    version: 3,
                    title: "Printer down".to_owned(),
                    issue: "Branch printer is down".to_owned(),
                }
            );
        }
    }

    #[test]
    fn build_create_source_rejects_unsupported_and_stale_inputs() {
        assert!(build_create_source("sales_order", "rec-9", "3", "Printer down", "Branch printer is down").is_err());
        assert!(build_create_source("", "rec-9", "3", "Printer down", "Branch printer is down").is_err());
        assert!(build_create_source("asset", "  ", "3", "Printer down", "Branch printer is down").is_err());
        assert!(build_create_source("asset", "rec-9", "three", "Printer down", "Branch printer is down").is_err());
        assert!(build_create_source("asset", "rec-9", "0", "Printer down", "Branch printer is down").is_err());
        assert!(build_create_source("asset", "rec-9", "-2", "Printer down", "Branch printer is down").is_err());
        assert!(build_create_source("asset", "rec-9", "9007199254740992", "Printer down", "Branch printer is down").is_err());
        assert!(build_create_source("asset", "rec-9", "3", "No", "Branch printer is down").is_err());
        assert!(build_create_source("asset", "rec-9", "3", "Printer down", "No").is_err());
    }

    #[test]
    fn build_source_ticket_link_accepts_each_supported_kind() {
        for kind in ["pos_sale", "pms_record", "asset"] {
            let built = build_source_ticket_link(kind, " rec-9 ", " 3 ")
                .unwrap_or_else(|message| panic!("{kind} rejected: {message}"));
            assert_eq!(
                built,
                SourceTicketLink {
                    kind: kind.to_owned(),
                    id: "rec-9".to_owned(),
                    version: 3,
                }
            );
            assert_ne!(source_kind_label(kind), "Linked record");
        }
        assert_eq!(source_kind_label("pos_sale"), "POS sale");
        assert_eq!(source_kind_label("pms_record"), "Hotel record");
        assert_eq!(source_kind_label("asset"), "Asset");
        assert_eq!(source_kind_label("field_service"), "Linked record");
    }

    #[test]
    fn build_source_ticket_link_rejects_unsupported_and_stale_inputs() {
        for kind in ["field_service", "sales_order", "general", "", "POS_SALE"] {
            assert!(
                build_source_ticket_link(kind, "rec-9", "3").is_err(),
                "{kind} accepted"
            );
        }
        assert!(build_source_ticket_link("asset", "  ", "3").is_err());
        assert!(build_source_ticket_link("asset", &"x".repeat(201), "3").is_err());
        assert!(build_source_ticket_link("asset", "rec-9", "three").is_err());
        assert!(build_source_ticket_link("asset", "rec-9", "0").is_err());
        assert!(build_source_ticket_link("asset", "rec-9", "-2").is_err());
        assert!(build_source_ticket_link("asset", "rec-9", "9007199254740992").is_err());
    }

    #[test]
    fn build_create_from_source_keeps_exact_link_and_bounds_text() {
        let link = SourceTicketLink {
            kind: "pms_record".to_owned(),
            id: "room-4".to_owned(),
            version: 7,
        };
        let built = build_create_from_source(&link, "Printer down", "Branch printer is down")
            .unwrap_or_else(|message| panic!("source report rejected: {message}"));
        assert_eq!(
            built,
            CreateTicket::Source {
                kind: "pms_record".to_owned(),
                id: "room-4".to_owned(),
                version: 7,
                title: "Printer down".to_owned(),
                issue: "Branch printer is down".to_owned(),
            }
        );
        assert!(build_create_from_source(&link, "No", "Branch printer is down").is_err());
        assert!(build_create_from_source(&link, "Printer down", "No").is_err());
        let stale = SourceTicketLink {
            version: 0,
            ..link.clone()
        };
        assert!(
            build_create_from_source(&stale, "Printer down", "Branch printer is down").is_err()
        );
    }

    #[test]
    fn evidence_share_message_only_blocks_plain_owners() {
        let base = EvidenceWorkspace {
            items: Vec::new(),
            can_change: true,
            can_share: false,
        };
        assert_eq!(
            evidence_share_message(&base),
            Some("Only a Support manager may stage customer-shareable evidence for this case.")
        );
        assert_eq!(
            evidence_share_message(&EvidenceWorkspace {
                can_share: true,
                ..base.clone()
            }),
            None
        );
        assert_eq!(
            evidence_share_message(&EvidenceWorkspace {
                can_change: false,
                ..base
            }),
            None
        );
    }

    fn pb(id: &str, status: &str, customer_name: &str, email: &str) -> PortalBinding {
        PortalBinding {
            id: id.to_owned(),
            ticket_id: "t1".to_owned(),
            ticket_version: 1,
            customer_name: customer_name.to_owned(),
            email: email.to_owned(),
            subject: "Printer updates".to_owned(),
            summary: "Printer is down on floor 3".to_owned(),
            expires_at: 1_767_229_200_000,
            status: status.to_owned(),
            version: 1,
            can_approve: false,
            can_reject: false,
            can_revoke: false,
            can_respond: false,
            response: None,
            acknowledged_at: None,
        }
    }

    fn team(id: &str, active: bool) -> ServiceTeam {
        ServiceTeam {
            id: id.to_owned(),
            name: format!("Team {id}"),
            active,
            version: 1,
            members: vec![TeamHandler {
                user_id: "u7".to_owned(),
                responsibility: "member".to_owned(),
            }],
            coverage: vec![TeamCoverageRow {
                category: "hardware".to_owned(),
                scope_kind: "branch".to_owned(),
                scope_node_id: "br-1".to_owned(),
            }],
        }
    }

    fn clock(id: &str, status: &str, clock_state: &str) -> SlaClockItem {
        SlaClockItem {
            id: id.to_owned(),
            title: format!("Case {id}"),
            status: status.to_owned(),
            owner_id: "u2".to_owned(),
            policy_id: "pol-1".to_owned(),
            policy_version: 1,
            clock_state: clock_state.to_owned(),
            due_at: None,
            breached_at: None,
        }
    }

    #[test]
    fn portal_statuses_are_distinct_in_first_seen_order() {
        let items = vec![
            pb("p1", "pending_review", "Acme Co", "ops@acme.example"),
            pb("p2", "approved", "Beta Ltd", "help@beta.example"),
            pb("p3", "pending_review", "Acme Co", "ops@acme.example"),
            pb("p4", "", "Gamma Inc", "desk@gamma.example"),
        ];
        assert_eq!(portal_statuses(&items), vec!["pending_review", "approved"]);
        assert!(portal_statuses(&[]).is_empty());
    }

    #[test]
    fn portal_count_only_counts_available_bindings() {
        let workspace = |available: bool| PortalWorkspace {
            schema_available: true,
            available,
            can_prepare: false,
            ticket: None,
            bindings: vec![
                pb("p1", "pending_review", "Acme Co", "ops@acme.example"),
                pb("p2", "approved", "Beta Ltd", "help@beta.example"),
            ],
        };
        assert_eq!(portal_count(&workspace(true)), 2);
        assert_eq!(portal_count(&workspace(false)), 0);
    }

    #[test]
    fn customer_portal_href_only_for_approved_bindings() {
        let approved = pb("p2", "approved", "Beta Ltd", "help@beta.example");
        assert_eq!(
            customer_portal_href("acme", &approved).as_deref(),
            Some("/customer-portal/acme/tickets#support-ticket-p2")
        );
        for status in ["draft", "pending_review", "rejected", "revoked", ""] {
            let binding = pb("p3", status, "Gamma Inc", "desk@gamma.example");
            assert_eq!(customer_portal_href("acme", &binding), None, "{status}");
        }
        for bad in ["..", ".", "Acme", "a/b", "", &"a".repeat(129)] {
            assert_eq!(customer_portal_href(bad, &approved), None, "{bad}");
        }
    }

    #[test]
    fn portal_record_href_links_saved_access_and_fails_closed() {
        assert_eq!(
            portal_record_href("acme", "p2").as_deref(),
            Some("/holdings/acme/customers-sales/customers/service/portal/p2")
        );
        assert_eq!(portal_record_href("acme", "  "), None);
        assert_eq!(portal_record_href("acme", ""), None);
        for bad in ["..", ".", "Acme", "a/b", "", &"a".repeat(129)] {
            assert_eq!(portal_record_href(bad, "p2"), None, "{bad}");
        }
        assert_eq!(
            portal_record_href("acme", "a/b").as_deref(),
            Some("/holdings/acme/customers-sales/customers/service/portal/a%2Fb")
        );
    }

    #[test]
    fn portal_record_ticket_handoff_uses_typed_case_and_stays_denied() {
        let ticket = PortalTicket {
            id: "t1".to_owned(),
            version: 2,
            title: "Cannot print".to_owned(),
            status: "in_progress".to_owned(),
            source_kind: "general".to_owned(),
        };
        let workspace = |schema_available: bool, available: bool| PortalWorkspace {
            schema_available,
            available,
            can_prepare: false,
            ticket: Some(ticket.clone()),
            bindings: vec![pb("p1", "approved", "Acme Co", "ops@acme.example")],
        };
        assert_eq!(
            portal_record_ticket(&workspace(true, true)).map(|found| found.id.as_str()),
            Some("t1")
        );
        assert_eq!(
            portal_case_href("acme", &ticket).as_deref(),
            Some("/holdings/acme/customers-sales/customers/service/cases/t1")
        );
        assert!(portal_record_ticket(&workspace(true, false)).is_none());
        assert!(portal_record_ticket(&workspace(false, true)).is_none());
        assert!(portal_record_ticket(&workspace(false, false)).is_none());
        for bad in ["..", ".", "Acme", "a/b", "", &"a".repeat(129)] {
            assert_eq!(portal_case_href(bad, &ticket), None, "{bad}");
        }
        let mut untitled = ticket.clone();
        untitled.id = "  ".to_owned();
        assert_eq!(portal_case_href("acme", &untitled), None);
    }

    #[test]
    fn service_links_only_authorized_children_cases_first() {
        assert_eq!(
            service_href("acme", "cases").as_deref(),
            Some("/holdings/acme/customers-sales/customers/service/cases")
        );
        assert_eq!(service_href("acme", "desk"), None);
        assert_eq!(service_href("acme", "bogus"), None);
        assert_eq!(service_href("", "cases"), None);
        for bad in ["..", ".", "Acme", "a/b", &"a".repeat(129)] {
            assert_eq!(service_href(bad, "cases"), None, "{bad}");
        }
        assert!(service_href(&"a".repeat(128), "cases").is_some());
        let labels = |found: Vec<(String, String)>| {
            found
                .iter()
                .map(|(label, _)| label.clone())
                .collect::<Vec<_>>()
        };
        let all = service_links("acme", true, true, true, true, true);
        assert_eq!(
            labels(all.clone()),
            vec![
                "Service cases",
                "Incidents",
                "Sessions",
                "SLA policies",
                "Customer access"
            ]
        );
        assert!(all[0].1.ends_with("/service/cases"), "{all:?}");
        assert!(all[4].1.ends_with("/service/portal"), "{all:?}");
        let denied = service_links("acme", false, true, false, true, false);
        assert_eq!(labels(denied.clone()), vec!["Incidents", "SLA policies"]);
        assert!(
            !denied.iter().any(|(_, href)| href.ends_with("/cases")),
            "{denied:?}"
        );
        assert!(service_links("acme", false, false, false, false, false).is_empty());
        assert!(service_links("", true, true, true, true, true).is_empty());
    }

    #[test]
    fn filter_portals_matches_status_then_search_fields() {
        let items = vec![
            pb("p1", "pending_review", "Acme Co", "ops@acme.example"),
            pb("p2", "approved", "Beta Ltd", "help@beta.example"),
            pb("p3", "pending_review", "Gamma Inc", "desk@gamma.example"),
        ];
        let ids = |found: Vec<PortalBinding>| {
            found.iter().map(|item| item.id.clone()).collect::<Vec<_>>()
        };
        assert_eq!(ids(filter_portals(&items, "", "")), vec!["p1", "p2", "p3"]);
        assert_eq!(ids(filter_portals(&items, "pending_review", "")), vec!["p1", "p3"]);
        assert_eq!(ids(filter_portals(&items, "", "BETA")), vec!["p2"]);
        assert_eq!(ids(filter_portals(&items, "pending_review", "gamma")), vec!["p3"]);
        assert_eq!(ids(filter_portals(&items, "", "ops@acme")), vec!["p1"]);
        assert!(filter_portals(&items, "revoked", "").is_empty());
        assert!(filter_portals(&items, "", "nothing-matches").is_empty());
    }

    #[test]
    fn filter_service_teams_matches_state_then_search_fields() {
        let items = vec![team("t1", true), team("t2", false), team("t3", true)];
        let ids = |found: Vec<ServiceTeam>| {
            found.iter().map(|item| item.id.clone()).collect::<Vec<_>>()
        };
        assert_eq!(ids(filter_service_teams(&items, "", "")), vec!["t1", "t2", "t3"]);
        assert_eq!(ids(filter_service_teams(&items, "active", "")), vec!["t1", "t3"]);
        assert_eq!(ids(filter_service_teams(&items, "inactive", "")), vec!["t2"]);
        assert_eq!(ids(filter_service_teams(&items, "", "u7")), vec!["t1", "t2", "t3"]);
        assert_eq!(ids(filter_service_teams(&items, "active", "hardware")), vec!["t1", "t3"]);
        assert_eq!(ids(filter_service_teams(&items, "", "br-1")), vec!["t1", "t2", "t3"]);
        assert!(filter_service_teams(&items, "active", "nothing-matches").is_empty());
    }

    #[test]
    fn sla_clock_statuses_and_filter_match_status_then_search_fields() {
        let items = vec![
            clock("c1", "open", "running"),
            clock("c2", "resolved", "stopped"),
            clock("c3", "open", "paused"),
            clock("c4", "", "running"),
        ];
        assert_eq!(sla_clock_statuses(&items), vec!["open", "resolved"]);
        assert!(sla_clock_statuses(&[]).is_empty());
        let ids = |found: Vec<SlaClockItem>| {
            found.iter().map(|item| item.id.clone()).collect::<Vec<_>>()
        };
        assert_eq!(ids(filter_sla_clocks(&items, "", "")), vec!["c1", "c2", "c3", "c4"]);
        assert_eq!(ids(filter_sla_clocks(&items, "open", "")), vec!["c1", "c3"]);
        assert_eq!(ids(filter_sla_clocks(&items, "", "PAUSED")), vec!["c3"]);
        assert_eq!(ids(filter_sla_clocks(&items, "open", "pol-1")), vec!["c1", "c3"]);
        assert!(filter_sla_clocks(&items, "closed", "").is_empty());
        assert!(filter_sla_clocks(&items, "", "nothing-matches").is_empty());
    }

    #[test]
    fn sla_clock_row_follows_breach_and_clock_state() {
        let now = 1_767_225_600_000;
        let mut future = clock("c1", "open", "running");
        future.due_at = Some(now + 3_600_000);
        let row = sla_clock_row(&future, now);
        assert_eq!(row.id, "c1");
        assert_eq!(row.title, "Case c1");
        assert_eq!(row.sub, format!("Target {}", expiry_label(now + 3_600_000)));
        assert_eq!(row.tag, "open");
        let mut overdue = clock("c2", "open", "running");
        overdue.due_at = Some(now - 1);
        assert_eq!(sla_clock_row(&overdue, now).sub, "Target breached");
        let mut breached = clock("c3", "open", "paused");
        breached.due_at = Some(now + 3_600_000);
        breached.breached_at = Some(now - 60_000);
        assert_eq!(sla_clock_row(&breached, now).sub, "Target breached");
        assert_eq!(sla_clock_row(&clock("c4", "open", "paused"), now).sub, "Clock paused");
        assert_eq!(sla_clock_row(&clock("c5", "resolved", "stopped"), now).sub, "Clock stopped");
        let mut untitled = clock("c6", "open", "paused");
        untitled.title = "  ".to_owned();
        assert_eq!(sla_clock_row(&untitled, now).title, "c6");
    }

    #[test]
    fn same_create_inputs_track_source_versions() {
        let order = CreateTicket::Order {
            order_id: "o1".to_owned(),
            source_version: 3,
            title: "Printer down".to_owned(),
            issue: "Branch printer is down".to_owned(),
            owner_id: "u7".to_owned(),
            due_date: "2026-12-21".to_owned(),
        };
        assert!(same_order_ticket(&order, &order.clone()));
        let mut stale_order = order.clone();
        if let CreateTicket::Order {
            source_version, ..
        } = &mut stale_order
        {
            *source_version = 4;
        }
        assert!(!same_order_ticket(&order, &stale_order));
        let incident = CreateIncident {
            ticket_id: "t1".to_owned(),
            ticket_version: 2,
            title: "Shared incident declared".to_owned(),
            impact: "Branch offline".to_owned(),
            severity: "high".to_owned(),
            owner_id: "u7".to_owned(),
            due_date: "2026-12-21".to_owned(),
        };
        assert!(same_incident_create(&incident, &incident.clone()));
        let mut stale_incident = incident.clone();
        stale_incident.ticket_version = 3;
        assert!(!same_incident_create(&incident, &stale_incident));
        let session = CreateSession {
            ticket_id: "t1".to_owned(),
            ticket_version: 2,
            requested_for: "u9".to_owned(),
            expires_at: 1_800_000_000_000,
            reason: "Guide the customer by phone".to_owned(),
        };
        assert!(same_session_create(&session, &session.clone()));
        let mut stale_session = session.clone();
        stale_session.ticket_version = 3;
        assert!(!same_session_create(&session, &stale_session));
    }

    fn stage_ticket(status: &str, managed: bool) -> Ticket {
        Ticket {
            id: "t1".to_owned(),
            title: "Printer down".to_owned(),
            issue: "Branch printer is down".to_owned(),
            status: status.to_owned(),
            due_date: "2026-12-21".to_owned(),
            owner_id: "u7".to_owned(),
            owner_name: "Ann".to_owned(),
            customer_name: "Acme".to_owned(),
            order_number: "SO-1".to_owned(),
            resolution: String::new(),
            source_kind: "general".to_owned(),
            version: 4,
            managed,
        }
    }

    fn stage_workspace(can_change: bool, can_share: bool) -> EvidenceWorkspace {
        EvidenceWorkspace {
            items: Vec::new(),
            can_change,
            can_share,
        }
    }

    fn stage_file(name: &str, media_type: &str, bytes: &[u8]) -> EvidenceUploadFile {
        EvidenceUploadFile {
            name: name.to_owned(),
            media_type: media_type.to_owned(),
            bytes: Arc::new(bytes.to_vec()),
        }
    }

    fn stage_case_detail(id: &str, source_kind: &str) -> TicketDetail {
        let mut ticket = stage_ticket("open", false);
        ticket.id = id.to_owned();
        ticket.source_kind = source_kind.to_owned();
        TicketDetail {
            ticket,
            can_work: false,
            can_manage: false,
            can_report: false,
            can_confirm: false,
            can_reopen: false,
            has_sla_clock: false,
            sla_policies: Vec::new(),
            recipients: Vec::new(),
            notes: Vec::new(),
        }
    }

    #[test]
    fn case_denied_text_covers_scoped_record_errors_only() {
        let text = "This record is unavailable in your current work scope.";
        assert_eq!(CASE_DENIED_TEXT, text);
        assert_eq!(
            case_denied_text(&SupportError::Denied("no scope".into())),
            Some(text)
        );
        assert_eq!(case_denied_text(&SupportError::Unauthorized), None);
        assert!(!case_record_denied(&SupportError::Unauthorized));
        assert_eq!(case_denied_text(&SupportError::NotFound), Some(text));
        assert_eq!(case_denied_text(&SupportError::Unavailable("down".into())), None);
        assert_eq!(case_denied_text(&SupportError::Invalid("bad".into())), None);
        assert_eq!(case_denied_text(&SupportError::Conflict("stale".into())), None);
    }

    #[test]
    fn incident_denied_text_covers_scoped_record_errors_only() {
        let text = "This record is unavailable in your current work scope.";
        assert_eq!(CASE_DENIED_TEXT, text);
        assert_eq!(
            incident_denied_text(&SupportError::Denied("no scope".into())),
            Some(text)
        );
        assert!(incident_record_denied(&SupportError::Denied("no scope".into())));
        assert_eq!(incident_denied_text(&SupportError::NotFound), Some(text));
        assert!(incident_record_denied(&SupportError::NotFound));
        assert_eq!(incident_denied_text(&SupportError::Unauthorized), None);
        assert!(!incident_record_denied(&SupportError::Unauthorized));
        assert_eq!(incident_denied_text(&SupportError::Unavailable("down".into())), None);
        assert_eq!(incident_denied_text(&SupportError::Invalid("bad".into())), None);
        assert_eq!(incident_denied_text(&SupportError::Conflict("stale".into())), None);
    }

    #[test]
    fn session_denied_text_covers_scoped_record_errors_only() {
        let text = "This record is unavailable in your current work scope.";
        assert_eq!(
            session_denied_text(&SupportError::Denied("no scope".into())),
            Some(text)
        );
        assert!(session_record_denied(&SupportError::Denied("no scope".into())));
        assert_eq!(session_denied_text(&SupportError::NotFound), Some(text));
        assert!(session_record_denied(&SupportError::NotFound));
        assert_eq!(session_denied_text(&SupportError::Unauthorized), None);
        assert!(!session_record_denied(&SupportError::Unauthorized));
        assert_eq!(session_denied_text(&SupportError::Unavailable("down".into())), None);
        assert_eq!(session_denied_text(&SupportError::Invalid("bad".into())), None);
        assert_eq!(session_denied_text(&SupportError::Conflict("stale".into())), None);
    }

    #[test]
    fn desk_denied_text_covers_scoped_record_errors_only() {
        let text = "This record is unavailable in your current work scope.";
        assert_eq!(
            desk_denied_text(&SupportError::Denied("no scope".into())),
            Some(text)
        );
        assert!(desk_record_denied(&SupportError::Denied("no scope".into())));
        assert_eq!(desk_denied_text(&SupportError::NotFound), Some(text));
        assert!(desk_record_denied(&SupportError::NotFound));
        assert_eq!(desk_denied_text(&SupportError::Unauthorized), None);
        assert!(!desk_record_denied(&SupportError::Unauthorized));
        assert_eq!(desk_denied_text(&SupportError::Unavailable("down".into())), None);
        assert_eq!(desk_denied_text(&SupportError::Invalid("bad".into())), None);
        assert_eq!(desk_denied_text(&SupportError::Conflict("stale".into())), None);
    }

    #[test]
    fn portal_denied_text_covers_scoped_record_errors_only() {
        let text = "This record is unavailable in your current work scope.";
        assert_eq!(
            portal_denied_text(&SupportError::Denied("no scope".into())),
            Some(text)
        );
        assert!(portal_record_denied(&SupportError::Denied("no scope".into())));
        assert_eq!(portal_denied_text(&SupportError::NotFound), Some(text));
        assert!(portal_record_denied(&SupportError::NotFound));
        assert_eq!(portal_denied_text(&SupportError::Unauthorized), None);
        assert!(!portal_record_denied(&SupportError::Unauthorized));
        assert_eq!(portal_denied_text(&SupportError::Unavailable("down".into())), None);
        assert_eq!(portal_denied_text(&SupportError::Invalid("bad".into())), None);
        assert_eq!(portal_denied_text(&SupportError::Conflict("stale".into())), None);
    }

    #[test]
    fn case_selection_requires_supported_case_detail_in_scope() {
        let picked = Some("case-1".to_owned());
        let wanted = Some("case-1".to_owned());
        let case_detail = Ok(Some(stage_case_detail("case-1", "sales_order")));
        assert!(selected_case_detail(&picked, Some(&case_detail)).is_some());
        assert_eq!(case_pick_after_detail(&picked, Some(&case_detail)), wanted);
        let desk_detail = Ok(Some(stage_case_detail("case-1", "general")));
        assert!(selected_case_detail(&picked, Some(&desk_detail)).is_none());
        let other_detail = Ok(Some(stage_case_detail("case-2", "sales_order")));
        assert!(selected_case_detail(&picked, Some(&other_detail)).is_none());
        let missing = Ok(None);
        assert!(selected_case_detail(&picked, Some(&missing)).is_none());
        assert_eq!(case_pick_after_detail(&picked, Some(&missing)), None);
        for error in [
            SupportError::Denied("no scope".into()),
            SupportError::NotFound,
        ] {
            let failed = Err(error);
            assert_eq!(case_pick_after_detail(&picked, Some(&failed)), None);
            assert!(selected_case_detail(&picked, Some(&failed)).is_none());
        }
        let failed = Err(SupportError::Unauthorized);
        assert_eq!(
            case_pick_after_detail(&picked, Some(&failed)),
            Some("case-1".to_owned())
        );
        assert!(selected_case_detail(&picked, Some(&failed)).is_none());
        let failed = Err(SupportError::Unavailable("down".into()));
        assert_eq!(
            case_pick_after_detail(&picked, Some(&failed)),
            Some("case-1".to_owned())
        );
        assert!(selected_case_detail(&picked, Some(&failed)).is_none());
        assert_eq!(
            case_pick_after_detail(&picked, None),
            Some("case-1".to_owned())
        );
    }

    #[test]
    fn evidence_stage_follows_role_and_state_gates() {
        let ticket = stage_ticket("open", false);
        let file = stage_file("photo.jpg", "image/jpeg", b"jpeg-bytes");
        let internal = build_evidence_stage(
            &ticket,
            &stage_workspace(true, false),
            "internal_evidence",
            &file,
        )
        .expect("assigned colleague stages internal evidence");
        assert_eq!(internal.purpose, EvidencePurpose::Internal);
        assert_eq!(internal.expected_version, 4);
        assert_eq!(internal.filename, "photo.jpg");
        assert_eq!(internal.media_type, "image/jpeg");
        assert_eq!(internal.bytes_len, 10);
        assert!(build_evidence_stage(
            &ticket,
            &stage_workspace(true, false),
            "customer_shareable",
            &file,
        )
        .is_err());
        let shared = build_evidence_stage(
            &ticket,
            &stage_workspace(true, true),
            "customer_shareable",
            &file,
        )
        .expect("manager stages customer-shareable evidence");
        assert_eq!(shared.purpose, EvidencePurpose::CustomerShareable);
        assert!(build_evidence_stage(
            &ticket,
            &stage_workspace(false, false),
            "internal_evidence",
            &file,
        )
        .is_err());
        assert!(build_evidence_stage(
            &stage_ticket("resolved", false),
            &stage_workspace(true, true),
            "internal_evidence",
            &file,
        )
        .is_err());
        assert!(build_evidence_stage(
            &stage_ticket("open", true),
            &stage_workspace(true, true),
            "internal_evidence",
            &file,
        )
        .is_err());
        assert!(build_evidence_stage(
            &ticket,
            &stage_workspace(true, true),
            "support_evidence",
            &file,
        )
        .is_err());
    }

    #[test]
    fn evidence_scope_reset_follows_ticket_and_auth_only() {
        assert!(!evidence_reset_needed("t1", true, "t1"));
        assert!(evidence_reset_needed("t1", true, "t2"));
        assert!(evidence_reset_needed("t1", false, "t1"));
        assert!(evidence_reset_needed("t1", false, "t2"));
    }

    struct EvidenceStub {
        gate: Arc<std::sync::Mutex<bool>>,
        calls: Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl SupportPort for EvidenceStub {
        fn list_tickets<'a>(&'a self) -> Fut<'a, TicketPage> {
            Box::pin(async move {
                Err(SupportError::Unavailable("stub".to_owned()))
            })
        }

        fn get_ticket<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Ticket>> {
            Box::pin(async move {
                Err(SupportError::Unavailable("stub".to_owned()))
            })
        }

        fn list_incidents<'a>(&'a self) -> Fut<'a, IncidentPage> {
            Box::pin(async move {
                Err(SupportError::Unavailable("stub".to_owned()))
            })
        }

        fn get_incident<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Incident>> {
            Box::pin(async move {
                Err(SupportError::Unavailable("stub".to_owned()))
            })
        }

        fn bind_evidence_with_key<'a>(
            &'a self,
            ticket_id: &'a str,
            _input: &'a BindEvidence,
            _key: &'a str,
        ) -> Fut<'a, crate::port::SlaResult> {
            if let Ok(mut calls) = self.calls.lock() {
                calls.push(ticket_id.to_owned());
            }
            let gate = self.gate.clone();
            Box::pin(std::future::poll_fn(move |_cx| {
                let ready = gate.lock().map(|held| *held).unwrap_or(false);
                if ready {
                    std::task::Poll::Ready(Ok(crate::port::SlaResult {
                        id: "bind-r1".to_owned(),
                        version: 5,
                    }))
                } else {
                    std::task::Poll::Pending
                }
            }))
        }

        fn evidence_workspace<'a>(&'a self, ticket_id: &'a str) -> Fut<'a, EvidenceWorkspace> {
            let name = if ticket_id == "t2" {
                "beta-t2"
            } else {
                "alpha-t1"
            };
            Box::pin(async move {
                Ok(EvidenceWorkspace {
                    items: vec![EvidenceItem {
                        id: format!("item-{name}"),
                        original_name: name.to_owned(),
                        media_type: "text/plain".to_owned(),
                        bytes: 3,
                        checksum_sha256: String::new(),
                        created_at: 0,
                        created_by: "u1".to_owned(),
                        revoked_at: None,
                        legal_hold: false,
                    }],
                    can_change: true,
                    can_share: true,
                })
            })
        }
    }

    #[derive(Clone)]
    struct EvidenceProps {
        port: Arc<dyn SupportPort>,
        slot: Arc<std::sync::Mutex<Option<Signal<String>>>>,
    }

    #[component]
    fn evidence_root(props: EvidenceProps) -> Element {
        let mut current = use_signal(|| "t1".to_owned());
        if let Ok(mut held) = props.slot.lock() {
            *held = Some(current);
        }
        let mut ticket = stage_ticket("open", false);
        ticket.id = current.read().clone();
        let detail = TicketDetail {
            ticket,
            can_work: false,
            can_manage: false,
            can_report: false,
            can_confirm: false,
            can_reopen: false,
            has_sla_clock: false,
            sla_policies: Vec::new(),
            recipients: Vec::new(),
            notes: Vec::new(),
        };
        rsx! {
            EvidencePanel {
                port: TicketPort(props.port.clone()),
                detail,
                on_refresh: Callback::new(|_: ()| {}),
            }
        }
    }

    struct EvEl {
        tag: String,
        text: String,
        attrs: Vec<(String, String)>,
        kids: Vec<usize>,
        parent: Option<usize>,
    }

    struct EvTree {
        els: Vec<EvEl>,
        by_id: std::collections::HashMap<usize, usize>,
        stack: Vec<usize>,
    }

    impl EvTree {
        fn new() -> Self {
            Self {
                els: vec![EvEl {
                    tag: String::new(),
                    text: String::new(),
                    attrs: Vec::new(),
                    kids: Vec::new(),
                    parent: None,
                }],
                by_id: std::collections::HashMap::from([(0, 0)]),
                stack: Vec::new(),
            }
        }

        fn top(&self) -> usize {
            *self.stack.last().expect("mutation stack")
        }

        fn detach(&mut self, idx: usize) {
            if let Some(parent) = self.els[idx].parent.take() {
                self.els[parent].kids.retain(|kid| *kid != idx);
            }
        }

        fn insert(&mut self, parent: usize, at: usize, items: &[usize]) {
            for (offset, item) in items.iter().enumerate() {
                self.detach(*item);
                self.els[*item].parent = Some(parent);
                self.els[parent].kids.insert(at + offset, *item);
            }
        }

        fn clone_sub(&mut self, idx: usize) -> usize {
            let src = &self.els[idx];
            let copy = EvEl {
                tag: src.tag.clone(),
                text: src.text.clone(),
                attrs: src.attrs.clone(),
                kids: Vec::new(),
                parent: None,
            };
            let at = self.els.len();
            self.els.push(copy);
            let kids = self.els[idx].kids.clone();
            for kid in kids {
                let kid_copy = self.clone_sub(kid);
                self.els[kid_copy].parent = Some(at);
                self.els[at].kids.push(kid_copy);
            }
            at
        }

        fn apply(&mut self, mutations: dioxus::dioxus_vdom::Mutations) {
            use dioxus::dioxus_vdom::{AttributeValue, Mutation};
            for edit in mutations.edits {
                match edit {
                    Mutation::PushId { id } => {
                        let node = self.by_id[&id.raw()];
                        self.stack.push(node);
                    }
                    Mutation::SetId { id } => {
                        let node = self.top();
                        self.by_id.insert(id.raw(), node);
                    }
                    Mutation::Child { index } => {
                        let parent = self.top();
                        let kid = self.els[parent].kids[index];
                        *self.stack.last_mut().expect("mutation stack") = kid;
                    }
                    Mutation::Pop => {
                        self.stack.pop();
                    }
                    Mutation::CreateElement { tag, .. } => {
                        let at = self.els.len();
                        self.els.push(EvEl {
                            tag,
                            text: String::new(),
                            attrs: Vec::new(),
                            kids: Vec::new(),
                            parent: None,
                        });
                        self.stack.push(at);
                    }
                    Mutation::CreateText { value } => {
                        let at = self.els.len();
                        self.els.push(EvEl {
                            tag: String::new(),
                            text: value,
                            attrs: Vec::new(),
                            kids: Vec::new(),
                            parent: None,
                        });
                        self.stack.push(at);
                    }
                    Mutation::Clone => {
                        let node = self.top();
                        let copy = self.clone_sub(node);
                        *self.stack.last_mut().expect("mutation stack") = copy;
                    }
                    Mutation::AppendChildren { m } => {
                        let parent_at = self.stack.len() - m - 1;
                        let parent = self.stack[parent_at];
                        let items: Vec<usize> = self.stack.drain(parent_at + 1..).collect();
                        let at = self.els[parent].kids.len();
                        self.insert(parent, at, &items);
                    }
                    Mutation::ReplaceWith { m } => {
                        let target_at = self.stack.len() - m - 1;
                        let target = self.stack[target_at];
                        let items: Vec<usize> = self.stack.drain(target_at + 1..).collect();
                        self.stack.pop();
                        if let Some(parent) = self.els[target].parent {
                            let at = self
                                .els[parent]
                                .kids
                                .iter()
                                .position(|kid| *kid == target)
                                .expect("replace target");
                            self.detach(target);
                            self.insert(parent, at, &items);
                        }
                    }
                    Mutation::InsertAfter { m } => {
                        let anchor_at = self.stack.len() - m - 1;
                        let anchor = self.stack[anchor_at];
                        let items: Vec<usize> = self.stack.drain(anchor_at + 1..).collect();
                        if let Some(parent) = self.els[anchor].parent {
                            let at = self
                                .els[parent]
                                .kids
                                .iter()
                                .position(|kid| *kid == anchor)
                                .expect("insert anchor")
                                + 1;
                            self.insert(parent, at, &items);
                        }
                    }
                    Mutation::InsertBefore { m } => {
                        let anchor_at = self.stack.len() - m - 1;
                        let anchor = self.stack[anchor_at];
                        let items: Vec<usize> = self.stack.drain(anchor_at + 1..).collect();
                        if let Some(parent) = self.els[anchor].parent {
                            let at = self
                                .els[parent]
                                .kids
                                .iter()
                                .position(|kid| *kid == anchor)
                                .expect("insert anchor");
                            self.insert(parent, at, &items);
                        }
                    }
                    Mutation::SetAttribute { name, value, .. } => {
                        let node = self.top();
                        let text = match value {
                            AttributeValue::Text(found) => Some(found),
                            AttributeValue::Int(found) => Some(found.to_string()),
                            AttributeValue::Float(found) => Some(found.to_string()),
                            AttributeValue::Bool(found) => Some(found.to_string()),
                            AttributeValue::None | AttributeValue::Any(_) | AttributeValue::Listener(_) => None,
                        };
                        self.els[node].attrs.retain(|(key, _)| *key != name);
                        if let Some(text) = text {
                            self.els[node].attrs.push((name, text));
                        }
                    }
                    Mutation::SetText { value } => {
                        let node = self.top();
                        self.els[node].text = value;
                    }
                    Mutation::NewEventListener { .. } | Mutation::RemoveEventListener { .. } => {}
                    Mutation::Remove => {
                        if let Some(node) = self.stack.pop() {
                            self.detach(node);
                        }
                    }
                }
            }
        }

        fn text_of(&self, idx: usize) -> String {
            let mut s = self.els[idx].text.clone();
            for kid in self.els[idx].kids.clone() {
                s.push_str(&self.text_of(kid));
            }
            s
        }

        fn live(&self) -> Vec<usize> {
            fn walk(tree: &EvTree, idx: usize, out: &mut Vec<usize>) {
                out.push(idx);
                for kid in tree.els[idx].kids.clone() {
                    walk(tree, kid, out);
                }
            }
            let mut out = Vec::new();
            walk(self, 0, &mut out);
            out
        }

        fn element_id(&self, node: usize) -> dioxus::dioxus_vdom::ElementId {
            self.by_id
                .iter()
                .find(|(_, found)| **found == node)
                .map(|(raw, _)| dioxus::dioxus_vdom::ElementId::from_raw(*raw))
                .expect("element id")
        }

        fn field_id(&self, id: &str) -> dioxus::dioxus_vdom::ElementId {
            let node = self
                .live()
                .into_iter()
                .find(|idx| {
                    self.els[*idx]
                        .attrs
                        .iter()
                        .any(|(key, value)| key == "id" && value == id)
                })
                .expect("field not found");
            self.element_id(node)
        }

        fn button_id(&self, needle: &str) -> dioxus::dioxus_vdom::ElementId {
            let node = self
                .live()
                .into_iter()
                .find(|idx| self.els[*idx].tag == "button" && self.text_of(*idx).contains(needle))
                .expect("button not found");
            self.element_id(node)
        }
    }

    struct EvText {
        value: String,
    }

    impl dioxus::html::HasFileData for EvText {
        fn files(&self) -> Vec<dioxus::html::FileData> {
            Vec::new()
        }
    }

    impl dioxus::html::HasFormData for EvText {
        fn value(&self) -> String {
            self.value.clone()
        }

        fn valid(&self) -> bool {
            true
        }

        fn values(&self) -> Vec<(String, dioxus::html::FormValue)> {
            vec![(
                "value".to_owned(),
                dioxus::html::FormValue::Text(self.value.clone()),
            )]
        }

        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
    }

    struct EvClick;

    impl dioxus::html::InteractionLocation for EvClick {
        fn client_coordinates(&self) -> dioxus::html::geometry::ClientPoint {
            dioxus::html::geometry::ClientPoint::new(0.0, 0.0)
        }

        fn screen_coordinates(&self) -> dioxus::html::geometry::ScreenPoint {
            dioxus::html::geometry::ScreenPoint::new(0.0, 0.0)
        }

        fn page_coordinates(&self) -> dioxus::html::geometry::PagePoint {
            dioxus::html::geometry::PagePoint::new(0.0, 0.0)
        }
    }

    impl dioxus::html::InteractionElementOffset for EvClick {
        fn element_coordinates(&self) -> dioxus::html::geometry::ElementPoint {
            dioxus::html::geometry::ElementPoint::new(0.0, 0.0)
        }
    }

    impl dioxus::html::ModifiersInteraction for EvClick {
        fn modifiers(&self) -> dioxus::html::Modifiers {
            dioxus::html::Modifiers::empty()
        }
    }

    impl dioxus::html::PointerInteraction for EvClick {
        fn trigger_button(&self) -> Option<dioxus::html::input_data::MouseButton> {
            None
        }

        fn held_buttons(&self) -> dioxus::html::input_data::MouseButtonSet {
            dioxus::html::input_data::MouseButtonSet::empty()
        }
    }

    impl dioxus::html::HasMouseData for EvClick {
        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
    }

    struct EvConv;

    impl dioxus::html::HtmlEventConverter for EvConv {
        fn convert_animation_data(&self, _event: &dioxus::html::PlatformEventData) -> dioxus::html::AnimationData {
            panic!("unsupported")
        }
        fn convert_before_input_data(&self, _event: &dioxus::html::PlatformEventData) -> dioxus::html::BeforeInputData {
            panic!("unsupported")
        }
        fn convert_cancel_data(&self, _event: &dioxus::html::PlatformEventData) -> dioxus::html::CancelData {
            panic!("unsupported")
        }
        fn convert_clipboard_data(&self, _event: &dioxus::html::PlatformEventData) -> dioxus::html::ClipboardData {
            panic!("unsupported")
        }
        fn convert_composition_data(&self, _event: &dioxus::html::PlatformEventData) -> dioxus::html::CompositionData {
            panic!("unsupported")
        }
        fn convert_drag_data(&self, _event: &dioxus::html::PlatformEventData) -> dioxus::html::DragData {
            panic!("unsupported")
        }
        fn convert_focus_data(&self, _event: &dioxus::html::PlatformEventData) -> dioxus::html::FocusData {
            panic!("unsupported")
        }
        fn convert_form_data(&self, event: &dioxus::html::PlatformEventData) -> dioxus::html::FormData {
            let data = event.downcast::<EvText>().expect("test text events carry text");
            dioxus::html::FormData::new(EvText {
                value: data.value.clone(),
            })
        }
        fn convert_image_data(&self, _event: &dioxus::html::PlatformEventData) -> dioxus::html::ImageData {
            panic!("unsupported")
        }
        fn convert_keyboard_data(&self, _event: &dioxus::html::PlatformEventData) -> dioxus::html::KeyboardData {
            panic!("unsupported")
        }
        fn convert_media_data(&self, _event: &dioxus::html::PlatformEventData) -> dioxus::html::MediaData {
            panic!("unsupported")
        }
        fn convert_mounted_data(&self, _event: &dioxus::html::PlatformEventData) -> dioxus::html::MountedData {
            panic!("unsupported")
        }
        fn convert_mouse_data(&self, event: &dioxus::html::PlatformEventData) -> dioxus::html::MouseData {
            let _ = event.downcast::<EvClick>().expect("test clicks carry click data");
            dioxus::html::MouseData::new(EvClick)
        }
        fn convert_pointer_data(&self, _event: &dioxus::html::PlatformEventData) -> dioxus::html::PointerData {
            panic!("unsupported")
        }
        fn convert_resize_data(&self, _event: &dioxus::html::PlatformEventData) -> dioxus::html::ResizeData {
            panic!("unsupported")
        }
        fn convert_scroll_data(&self, _event: &dioxus::html::PlatformEventData) -> dioxus::html::ScrollData {
            panic!("unsupported")
        }
        fn convert_selection_data(&self, _event: &dioxus::html::PlatformEventData) -> dioxus::html::SelectionData {
            panic!("unsupported")
        }
        fn convert_toggle_data(&self, _event: &dioxus::html::PlatformEventData) -> dioxus::html::ToggleData {
            panic!("unsupported")
        }
        fn convert_touch_data(&self, _event: &dioxus::html::PlatformEventData) -> dioxus::html::TouchData {
            panic!("unsupported")
        }
        fn convert_transition_data(&self, _event: &dioxus::html::PlatformEventData) -> dioxus::html::TransitionData {
            panic!("unsupported")
        }
        fn convert_visible_data(&self, _event: &dioxus::html::PlatformEventData) -> dioxus::html::VisibleData {
            panic!("unsupported")
        }
        fn convert_wheel_data(&self, _event: &dioxus::html::PlatformEventData) -> dioxus::html::WheelData {
            panic!("unsupported")
        }
    }

    fn install_evidence_converter() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| dioxus::html::set_event_converter(Box::new(EvConv)));
    }

    fn evidence_settle(dom: &mut dioxus::prelude::VirtualDom, tree: &mut EvTree) -> String {
        let mut text = String::new();
        for _ in 0..48 {
            dom.process_events();
            let mutations = dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            text.push_str(&review_text(&mutations));
            tree.apply(mutations);
            if done {
                break;
            }
        }
        text
    }

    fn evidence_type(dom: &mut dioxus::prelude::VirtualDom, tree: &EvTree, field: &str, value: &str) {
        let id = tree.field_id(field);
        let data: Box<dyn std::any::Any> = Box::new(EvText {
            value: value.to_owned(),
        });
        let event = dioxus::dioxus_vdom::Event::new(
            std::rc::Rc::new(dioxus::html::PlatformEventData::new(data))
                as std::rc::Rc<dyn std::any::Any>,
            true,
        );
        dom.runtime().handle_event_for_target(
            dioxus::dioxus_vdom::RenderTargetId::ROOT,
            "input",
            event,
            id,
        );
    }

    fn evidence_click(dom: &mut dioxus::prelude::VirtualDom, tree: &EvTree, needle: &str) {
        let id = tree.button_id(needle);
        let event = dioxus::dioxus_vdom::Event::new(
            std::rc::Rc::new(dioxus::html::PlatformEventData::new(Box::new(EvClick)))
                as std::rc::Rc<dyn std::any::Any>,
            true,
        );
        dom.runtime().handle_event_for_target(
            dioxus::dioxus_vdom::RenderTargetId::ROOT,
            "click",
            event,
            id,
        );
    }

    #[test]
    fn evidence_panel_clears_prior_ticket_on_switch() {
        use dioxus::prelude::VirtualDom;
        install_evidence_converter();
        let gate = Arc::new(std::sync::Mutex::new(false));
        let calls = Arc::new(std::sync::Mutex::new(Vec::new()));
        let port: Arc<dyn SupportPort> = Arc::new(EvidenceStub {
            gate: gate.clone(),
            calls: calls.clone(),
        });
        let slot: Arc<std::sync::Mutex<Option<Signal<String>>>> =
            Arc::new(std::sync::Mutex::new(None));
        let props = EvidenceProps {
            port,
            slot: slot.clone(),
        };
        let mut dom = VirtualDom::new_with_props(evidence_root, props);
        let mut tree = EvTree::new();
        let mutations = dom.rebuild_to_vec();
        let mut first = review_text(&mutations);
        tree.apply(mutations);
        first.push_str(&evidence_settle(&mut dom, &mut tree));
        assert!(first.contains("alpha-t1"), "{first}");
        assert!(!first.contains("beta-t2"), "{first}");
        evidence_type(&mut dom, &tree, "sup-evidence-set", "set-t1-draft");
        evidence_type(
            &mut dom,
            &tree,
            "sup-evidence-bind-reason",
            "Reviewed on site",
        );
        let seeded = evidence_settle(&mut dom, &mut tree);
        assert!(seeded.contains("set-t1-draft"), "{seeded}");
        evidence_click(&mut dom, &tree, "Bind reviewed file set");
        let pending = evidence_settle(&mut dom, &mut tree);
        assert_eq!(
            calls.lock().expect("bind calls").clone(),
            vec!["t1".to_owned()]
        );
        assert!(!pending.contains("Evidence bound"), "{pending}");
        {
            let _guard = dioxus::dioxus_vdom::RuntimeGuard::new(dom.runtime());
            let mut held = slot
                .lock()
                .expect("evidence slot")
                .clone()
                .expect("evidence signal captured");
            held.set("t2".to_owned());
        }
        let second = evidence_settle(&mut dom, &mut tree);
        assert!(second.contains("beta-t2"), "{second}");
        assert!(!second.contains("alpha-t1"), "{second}");
        assert!(!second.contains("set-t1-draft"), "{second}");
        *gate.lock().expect("bind gate") = true;
        let late = evidence_settle(&mut dom, &mut tree);
        assert!(!late.contains("Evidence bound"), "{late}");
        assert!(!late.contains("set-t1-draft"), "{late}");
        assert_eq!(
            calls.lock().expect("bind calls").clone(),
            vec!["t1".to_owned()]
        );
    }

    #[test]
    fn upload_file_builder_matches_server_media_and_size() {
        let by_name = build_upload_file("scan.pdf", None, b"%PDF-1".to_vec()).expect("pdf");
        assert_eq!(by_name.media_type, "application/pdf");
        let by_type =
            build_upload_file("photo", Some("image/heic"), b"heic-bytes".to_vec()).expect("heic");
        assert_eq!(by_type.media_type, "image/heic");
        assert!(build_upload_file("notes.txt", None, b"text".to_vec()).is_err());
        assert!(build_upload_file("photo.jpg", Some("text/plain"), b"jpeg".to_vec()).is_ok());
        assert!(build_upload_file("photo.jpg", None, Vec::new()).is_err());
        assert!(build_upload_file("  ", None, b"x".to_vec()).is_err());
        assert_eq!(upload_media_type("a.PNG", None).as_deref(), Some("image/png"));
        assert_eq!(upload_media_type("a.zip", None), None);
    }

    #[test]
    fn staged_outcome_ready_only_after_scan_passes() {
        assert!(staged_scan_ready("available"));
        assert!(!staged_scan_ready("quarantined"));
        assert!(!staged_scan_ready("malware_rejected"));
        let ready = EvidenceStageOutcome {
            set_id: "set-1".to_owned(),
            purpose: EvidencePurpose::Internal,
            scan_state: "available".to_owned(),
            source_id: "source-1".to_owned(),
        };
        assert!(evidence_stage_message(&ready).contains("set-1"));
        let pending = EvidenceStageOutcome {
            scan_state: "scan_error".to_owned(),
            ..ready
        };
        assert!(evidence_stage_message(&pending).contains("scan_error"));
    }

    #[test]
    fn same_stage_intent_tracks_file_and_purpose() {
        let ticket = stage_ticket("open", false);
        let workspace = stage_workspace(true, true);
        let file = stage_file("photo.jpg", "image/jpeg", b"jpeg-bytes");
        let request =
            build_evidence_stage(&ticket, &workspace, "internal_evidence", &file).expect("stage");
        let intent = EvidenceStageIntent {
            request: request.clone(),
            file: file.clone(),
            create_key: "k-create".to_owned(),
            reserve_key: "k-reserve".to_owned(),
            scan_key: "k-scan".to_owned(),
        };
        let held = EvidenceStageIntent {
            create_key: "other-create".to_owned(),
            ..intent.clone()
        };
        assert!(same_evidence_stage(&intent, &held));
        let other_file = EvidenceStageIntent {
            file: stage_file("photo.jpg", "image/jpeg", b"other-bytes!"),
            ..intent.clone()
        };
        assert!(!same_evidence_stage(&intent, &other_file));
        let other_request = EvidenceStageIntent {
            request: EvidenceStageRequest {
                purpose: EvidencePurpose::CustomerShareable,
                ..request
            },
            ..intent
        };
        assert!(!same_evidence_stage(&other_request, &held));
    }

    fn policy_work(id: &str, queue: &str, can_act: bool) -> SlaPolicyWorkItem {
        SlaPolicyWorkItem {
            id: id.to_owned(),
            kind: "support_policy".to_owned(),
            title: format!("Resolution-time policy · {id}"),
            detail: "Review the proposal.".to_owned(),
            href: "/support/sla".to_owned(),
            status: "draft".to_owned(),
            updated_at: 1_793_757_600_000,
            queue: queue.to_owned(),
            can_act,
            responsible_queue: "Independent Company Support manager".to_owned(),
            next_action: "Review or retire the proposed policy".to_owned(),
            blocker: String::new(),
            relationships: vec!["approval".to_owned()],
        }
    }

    fn policy_detail(approved_by: &str, approved_at: Option<i64>) -> SlaPolicyDetail {
        SlaPolicyDetail {
            id: "p1".to_owned(),
            name: "Standard".to_owned(),
            status: "draft".to_owned(),
            version: 1,
            created_by: "u1".to_owned(),
            approved_by: approved_by.to_owned(),
            approved_at,
            created_at: 1_793_757_000_000,
            updated_at: 1_793_757_600_000,
            spec: SlaPolicySpec {
                target_minutes: 60,
                pause_while_waiting: true,
                calendar: SlaCalendar {
                    timezone: "Asia/Bangkok".to_owned(),
                    weekdays: vec![1, 2, 3, 4, 5],
                    opens_at_minute: 540,
                    closes_at_minute: 1020,
                    holidays: Vec::new(),
                },
            },
        }
    }

    #[test]
    fn sla_policy_work_queues_are_distinct_in_first_seen_order() {
        let items = vec![
            policy_work("p1", "todo", true),
            policy_work("p2", "waiting", false),
            policy_work("p3", "todo", true),
            policy_work("p4", "", false),
        ];
        assert_eq!(sla_policy_work_queues(&items), vec!["todo", "waiting"]);
        assert!(sla_policy_work_queues(&[]).is_empty());
    }

    #[test]
    fn filter_sla_policy_work_matches_queue_then_search_fields() {
        let mut blocked = policy_work("p2", "waiting", false);
        blocked.blocker = "No independent eligible manager; administrator coverage is required".to_owned();
        let items = vec![policy_work("p1", "todo", true), blocked, policy_work("p3", "completed", false)];
        let ids = |found: Vec<SlaPolicyWorkItem>| {
            found.iter().map(|item| item.id.clone()).collect::<Vec<_>>()
        };
        assert_eq!(ids(filter_sla_policy_work(&items, "", "")), vec!["p1", "p2", "p3"]);
        assert_eq!(ids(filter_sla_policy_work(&items, "todo", "")), vec!["p1"]);
        assert_eq!(ids(filter_sla_policy_work(&items, "", "P2")), vec!["p2"]);
        assert_eq!(ids(filter_sla_policy_work(&items, "waiting", "coverage")), vec!["p2"]);
        assert_eq!(ids(filter_sla_policy_work(&items, "", "independent company")), vec!["p1", "p2", "p3"]);
        assert_eq!(ids(filter_sla_policy_work(&items, "todo", "coverage")), Vec::<String>::new());
        assert!(filter_sla_policy_work(&items, "", "nothing-matches").is_empty());
    }

    #[test]
    fn sla_policy_work_row_follows_action_and_blocker() {
        let mut item = policy_work("p1", "waiting", false);
        item.blocker = "Administrator coverage required".to_owned();
        let row = sla_policy_work_row(&item);
        assert_eq!(row.id, "p1");
        assert_eq!(row.title, "Resolution-time policy · p1");
        assert_eq!(row.tag, "waiting");
        assert!(row.sub.contains("Review the proposal."));
        assert!(row.sub.contains("Review or retire the proposed policy"));
        assert!(row.sub.contains("Administrator coverage required"));
        let actionable = sla_policy_work_row(&policy_work("p2", "todo", true));
        assert_eq!(actionable.tag, "Action needed");
        let mut untitled = policy_work("p3", "todo", true);
        untitled.title = "  ".to_owned();
        assert_eq!(sla_policy_work_row(&untitled).title, "p3");
    }

    #[test]
    fn sla_policy_approved_line_covers_approval_facts() {
        let both = sla_policy_approved_line(&policy_detail("u2", Some(1_793_757_600_000)));
        assert!(both.starts_with("Approved by u2"), "{both}");
        let when_only = sla_policy_approved_line(&policy_detail("", Some(1_793_757_600_000)));
        assert!(when_only.starts_with("Approved "), "{when_only}");
        assert_ne!(when_only, "Not approved yet");
        assert_eq!(
            sla_policy_approved_line(&policy_detail("u2", None)),
            "Approved by u2"
        );
        assert_eq!(
            sla_policy_approved_line(&policy_detail("", None)),
            "Not approved yet"
        );
    }

    fn contact_note(id: &str, channel: &str, occurred_at: i64, body: &str) -> ContactNote {
        ContactNote {
            id: id.to_owned(),
            version: 1,
            channel: channel.to_owned(),
            occurred_at,
            body: body.to_owned(),
        }
    }

    #[test]
    fn contact_note_row_shows_channel_body_and_occurred_time() {
        let row = contact_note_row(&contact_note(
            "n1",
            "phone",
            1_767_225_600_000,
            "Customer called about printer",
        ));
        assert_eq!(row.id, "n1");
        assert_eq!(row.title, "phone");
        assert!(row.sub.contains("Customer called about printer"), "{}", row.sub);
        assert!(row.sub.contains("UTC"), "{}", row.sub);
        assert_eq!(row.tag, "v1");
        let untitled = contact_note_row(&contact_note("n2", "  ", 0, "Confirmed on site"));
        assert_eq!(untitled.title, "Customer contact");
        assert!(untitled.sub.contains("Confirmed on site"), "{}", untitled.sub);
    }

    #[test]
    fn ticket_contact_rows_follow_recorded_notes_only() {
        let mut detail = TicketDetail {
            ticket: stage_ticket("resolved", false),
            can_work: false,
            can_manage: true,
            can_report: false,
            can_confirm: true,
            can_reopen: false,
            has_sla_clock: false,
            sla_policies: Vec::new(),
            recipients: Vec::new(),
            notes: Vec::new(),
        };
        assert!(ticket_contact_rows(&detail).is_empty());
        detail.notes = vec![
            contact_note("n1", "phone", 1_767_225_600_000, "Customer confirmed"),
            contact_note("n2", "email", 1_767_225_600_000, "Customer replied"),
        ];
        let rows = ticket_contact_rows(&detail);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, "n1");
        assert_eq!(rows[1].title, "email");
    }

    fn field_read(managed: bool, history: Vec<TicketEvent>) -> FieldSupportRead {
        FieldSupportRead {
            id: "t1".to_owned(),
            title: "Pump down".to_owned(),
            issue: "Pump stopped".to_owned(),
            status: "in_progress".to_owned(),
            source_kind: if managed {
                "field_service".to_owned()
            } else {
                "general".to_owned()
            },
            version: 3,
            managed,
            history,
        }
    }

    fn field_event(id: &str, action: &str, version: i64) -> TicketEvent {
        TicketEvent {
            id: id.to_owned(),
            ticket_id: "t1".to_owned(),
            version,
            action: action.to_owned(),
            actor_id: "u1".to_owned(),
            reason: "Reported".to_owned(),
            owner_id: None,
            due_date: None,
            status: "triage".to_owned(),
            created_at: 10,
            has_evidence: false,
        }
    }

    #[test]
    fn field_support_message_and_history_rows_follow_readback() {
        let managed = field_read(true, vec![field_event("e1", "create", 1)]);
        assert_eq!(
            field_support_message(&managed),
            "This case is managed in Field Service. Continue its service order to change its state."
        );
        let rows = field_support_history_rows(&managed);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "e1");
        assert!(rows[0].title.contains("create"), "{}", rows[0].title);
        assert_eq!(rows[0].tag, "v1");
        let plain = field_read(false, Vec::new());
        assert_eq!(
            field_support_message(&plain),
            "Support case readback. Continue in the Support workspace to manage this case."
        );
        assert!(field_support_history_rows(&plain).is_empty());
    }

    fn team_options() -> ServiceTeamOptions {
        ServiceTeamOptions {
            owner: true,
            categories: Vec::new(),
            nodes: vec![crate::port::ServiceTeamNodeChoice {
                id: "br-1".to_owned(),
                kind: "branch".to_owned(),
                display_name: "Central branch".to_owned(),
                branch_id: "br-1".to_owned(),
            }],
            members: vec![crate::port::ServiceTeamMemberChoice {
                id: "u7".to_owned(),
                name: "Ann".to_owned(),
            }],
            teams: vec![team("t1", true), team("t2", false)],
        }
    }

    #[test]
    fn find_service_team_matches_exact_id_only() {
        let options = team_options();
        assert_eq!(
            find_service_team(&options, "t2").map(|found| found.id),
            Some("t2".to_owned())
        );
        assert_eq!(
            find_service_team(&options, " t1 ").map(|found| found.version),
            Some(1)
        );
        assert!(find_service_team(&options, "missing").is_none());
        assert!(find_service_team(&options, "  ").is_none());
        assert!(find_service_team(&options, "").is_none());
        let empty = ServiceTeamOptions {
            teams: Vec::new(),
            ..options.clone()
        };
        assert!(find_service_team(&empty, "t1").is_none());
    }

    #[test]
    fn service_team_record_view_rejects_prior_route_outcomes() {
        let route = ("acme".to_owned(), "t1".to_owned());
        let epoch = 7u64;
        let options = team_options();
        let ready = ((route.clone(), epoch), Ok(Some(options.clone())));
        assert!(matches!(
            service_team_record_view(&route, epoch, Some(&ready)),
            View::Ready(Some(found)) if found.teams.len() == 2
        ));
        let prior_port_ready = (
            (route.clone(), epoch.saturating_add(1)),
            Ok(Some(options.clone())),
        );
        assert!(matches!(
            service_team_record_view(&route, epoch, Some(&prior_port_ready)),
            View::Wait
        ));
        let prior_port_error = (
            (route.clone(), epoch.saturating_add(1)),
            Err(SupportError::Unavailable("down".into())),
        );
        assert!(matches!(
            service_team_record_view(&route, epoch, Some(&prior_port_error)),
            View::Wait
        ));
        let prior_holding = (
            (("northstar".to_owned(), "t1".to_owned()), epoch),
            Ok(Some(options.clone())),
        );
        assert!(matches!(
            service_team_record_view(&route, epoch, Some(&prior_holding)),
            View::Wait
        ));
        let prior_record = (
            (("acme".to_owned(), "t2".to_owned()), epoch),
            Ok(Some(options.clone())),
        );
        assert!(matches!(
            service_team_record_view(&route, epoch, Some(&prior_record)),
            View::Wait
        ));
        let prior_error = (
            (("northstar".to_owned(), "t1".to_owned()), epoch),
            Err(SupportError::Unavailable("down".into())),
        );
        assert!(matches!(
            service_team_record_view(&route, epoch, Some(&prior_error)),
            View::Wait
        ));
        let failed = ((route.clone(), epoch), Err(SupportError::Unauthorized));
        assert!(matches!(
            service_team_record_view(&route, epoch, Some(&failed)),
            View::Fail(error) if *error == SupportError::Unauthorized
        ));
        assert!(matches!(
            service_team_record_view(&route, epoch, None),
            View::Wait
        ));
    }

    #[test]
    fn service_team_names_resolve_choices_with_id_fallback() {
        let options = team_options();
        assert_eq!(service_team_member_name(&options, "u7"), "Ann");
        assert_eq!(service_team_member_name(&options, "u9"), "u9");
        assert_eq!(service_team_node_name(&options, "br-1"), "Central branch");
        assert_eq!(service_team_node_name(&options, "br-9"), "br-9");
    }

    #[test]
    fn service_team_revision_row_shows_actor_date_and_counts() {
        let revision = ServiceTeamRevision {
            version: 3,
            actor_id: "owner1".to_owned(),
            created_at: 1_793_757_600_000,
            members: 2,
            coverage: 1,
        };
        let row = service_team_revision_row("team1", &revision);
        assert_eq!(row.id, "team1-v3");
        assert_eq!(row.title, "Revision v3");
        assert_eq!(row.tag, "v3");
        assert_eq!(
            row.sub,
            format!(
                "owner1 · {} · 2 members · 1 coverage",
                expiry_label(1_793_757_600_000)
            )
        );
    }

    #[test]
    fn evidence_download_hides_withdrawn_and_missing_urls() {
        let bound_item = EvidenceItem {
            id: "attachment-1".to_owned(),
            original_name: "photo.jpg".to_owned(),
            media_type: "image/jpeg".to_owned(),
            bytes: 42,
            checksum_sha256: "abc".to_owned(),
            created_at: 1,
            created_by: "user-1".to_owned(),
            revoked_at: None,
            legal_hold: false,
        };
        let bound = &bound_item;
        assert_eq!(
            evidence_download(bound, Some("http://x/attachment-1/content".to_owned())),
            Some("http://x/attachment-1/content".to_owned())
        );
        assert_eq!(evidence_download(bound, None), None);
        assert_eq!(evidence_download(bound, Some("  ".to_owned())), None);
        let withdrawn = EvidenceItem {
            revoked_at: Some(7),
            ..bound.clone()
        };
        assert_eq!(
            evidence_download(&withdrawn, Some("http://x/attachment-1/content".to_owned())),
            None
        );
        let held = EvidenceItem {
            legal_hold: true,
            ..bound.clone()
        };
        assert_eq!(
            evidence_download(&held, Some("http://x/attachment-1/content".to_owned())),
            Some("http://x/attachment-1/content".to_owned())
        );
    }

    fn ticket_clock(state: &str, due_at: Option<i64>, breached_at: Option<i64>) -> TicketClock {
        TicketClock {
            state: state.to_owned(),
            due_at,
            breached_at,
            timezone: "Asia/Bangkok".to_owned(),
        }
    }

    #[test]
    fn ticket_clock_line_follows_state_due_and_breach() {
        let now = 1_793_757_600_000;
        let running = ticket_clock("running", Some(now + 3_600_000), None);
        assert!(!ticket_clock_breached(&running, now));
        assert_eq!(
            ticket_clock_line(&running, now),
            format!("running · Asia/Bangkok · {}", expiry_label(now + 3_600_000))
        );
        let overdue = ticket_clock("running", Some(now - 1), None);
        assert!(ticket_clock_breached(&overdue, now));
        assert!(ticket_clock_line(&overdue, now).ends_with("· Target breached"));
        let paused = ticket_clock("paused", None, None);
        assert!(!ticket_clock_breached(&paused, now));
        assert_eq!(
            ticket_clock_line(&paused, now),
            "paused · Asia/Bangkok · Paused while waiting for customer"
        );
        let breached = ticket_clock("paused", Some(now + 3_600_000), Some(now - 60_000));
        assert!(ticket_clock_breached(&breached, now));
        assert!(ticket_clock_line(&breached, now).ends_with("· Target breached"));
        let stopped = ticket_clock("stopped", None, None);
        assert_eq!(
            ticket_clock_line(&stopped, now),
            "stopped · Asia/Bangkok · Clock stopped"
        );
    }

    #[test]
    fn ticket_context_rows_map_incidents_and_clock() {
        let now = 1_793_757_600_000;
        let context = TicketContext {
            incidents: vec![TicketIncidentLink {
                id: "inc-1".to_owned(),
                title: "Printer outage".to_owned(),
                status: "investigating".to_owned(),
            }],
            clock: Some(ticket_clock("running", Some(now + 3_600_000), None)),
            now,
        };
        let (rows, clock_line) = ticket_context_rows(&context);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "inc-1");
        assert_eq!(rows[0].title, "Printer outage");
        assert_eq!(rows[0].sub, "investigating");
        assert_eq!(rows[0].tag, "");
        assert_eq!(
            clock_line,
            Some(format!(
                "running · Asia/Bangkok · {}",
                expiry_label(now + 3_600_000)
            ))
        );
        let empty = TicketContext {
            incidents: Vec::new(),
            clock: None,
            now,
        };
        let (rows, clock_line) = ticket_context_rows(&empty);
        assert!(rows.is_empty());
        assert_eq!(clock_line, None);
    }

    fn capability(id: &str, code: &str, issued_by: &str) -> SessionCapability {
        SessionCapability {
            id: id.to_owned(),
            code: code.to_owned(),
            status: "active".to_owned(),
            reason: "View order".to_owned(),
            issued_by: issued_by.to_owned(),
            version: 2,
        }
    }

    #[test]
    fn session_capability_row_shows_issuer_and_omits_empty_issuer() {
        let row = session_capability_row(&capability("c1", "customer_order_context", "u2"));
        assert_eq!(row.id, "c1");
        assert_eq!(row.title, "customer_order_context");
        assert!(row.sub.contains("active"), "{}", row.sub);
        assert!(row.sub.contains("View order"), "{}", row.sub);
        assert!(row.sub.contains("Issued by u2"), "{}", row.sub);
        assert_eq!(row.tag, "v2");
        let plain = session_capability_row(&capability("c2", "ticket_evidence_metadata", ""));
        assert!(!plain.sub.contains("Issued by"), "{}", plain.sub);
    }

    #[test]
    fn session_history_and_review_rows_show_actor_and_time() {
        let legacy = SessionHistoryEvent {
            id: "h1".to_owned(),
            version: 2,
            action: "approve".to_owned(),
            reason: "Confirmed".to_owned(),
            status: "approved".to_owned(),
        };
        let row = session_history_row(&legacy);
        assert_eq!(row.title, "approve · approved");
        assert_eq!(row.sub, "Confirmed");
        assert_eq!(row.tag, "v2");
        let enriched = SessionReviewEvent {
            id: "h1".to_owned(),
            version: 2,
            action: "approve".to_owned(),
            actor_id: "u9".to_owned(),
            reason: "Confirmed".to_owned(),
            status: "approved".to_owned(),
            created_at: 1_767_225_600_000,
        };
        let row = session_review_event_row(&enriched);
        assert_eq!(row.title, "approve · approved");
        assert!(row.sub.contains("Confirmed"), "{}", row.sub);
        assert!(row.sub.contains("u9"), "{}", row.sub);
        assert!(row.sub.contains("UTC"), "{}", row.sub);
        assert_eq!(row.tag, "v2");
    }

    #[test]
    fn session_capability_event_row_resolves_code_else_id() {
        let event = SessionCapabilityEvent {
            id: "e1".to_owned(),
            capability_id: "c1".to_owned(),
            version: 1,
            action: "issue".to_owned(),
            actor_id: "u2".to_owned(),
            reason: "Approved access".to_owned(),
            status: "active".to_owned(),
            created_at: 1_767_225_600_000,
        };
        let caps = vec![capability("c1", "customer_order_context", "u2")];
        let row = session_capability_event_row(&event, &caps);
        assert_eq!(row.title, "customer_order_context · issue");
        assert!(row.sub.contains("Approved access"), "{}", row.sub);
        assert!(row.sub.contains("u2"), "{}", row.sub);
        assert!(row.sub.contains("UTC"), "{}", row.sub);
        let orphan = session_capability_event_row(&event, &[]);
        assert_eq!(orphan.title, "c1 · issue");
    }

    #[test]
    fn session_review_rows_prefer_enriched_else_fallback() {
        let detail = SessionDetail {
            session: sess("s1", "approved", "Acme Co"),
            capabilities: vec![capability("c1", "customer_order_context", "u2")],
            history: vec![SessionHistoryEvent {
                id: "h1".to_owned(),
                version: 1,
                action: "request".to_owned(),
                reason: "Needs remote help".to_owned(),
                status: "pending".to_owned(),
            }],
        };
        let empty = SessionReview {
            history: Vec::new(),
            capability_history: Vec::new(),
        };
        let (history, capability_history) = session_review_rows(&empty, &detail);
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].sub, "Needs remote help");
        assert!(capability_history.is_empty());
        let enriched = SessionReview {
            history: vec![SessionReviewEvent {
                id: "h2".to_owned(),
                version: 2,
                action: "approve".to_owned(),
                actor_id: "u9".to_owned(),
                reason: "Manager confirmed".to_owned(),
                status: "approved".to_owned(),
                created_at: 1_767_225_600_000,
            }],
            capability_history: vec![SessionCapabilityEvent {
                id: "e1".to_owned(),
                capability_id: "c1".to_owned(),
                version: 1,
                action: "issue".to_owned(),
                actor_id: "u2".to_owned(),
                reason: "Approved access".to_owned(),
                status: "active".to_owned(),
                created_at: 1_767_225_600_000,
            }],
        };
        let (history, capability_history) = session_review_rows(&enriched, &detail);
        assert_eq!(history.len(), 1);
        assert!(history[0].sub.contains("Manager confirmed"), "{}", history[0].sub);
        assert!(history[0].sub.contains("u9"), "{}", history[0].sub);
        assert_eq!(capability_history.len(), 1);
        assert_eq!(capability_history[0].title, "customer_order_context · issue");
    }

    #[derive(Clone)]
    struct ReviewProps {
        port: Arc<dyn SupportPort>,
    }

    fn session_record_root(props: ReviewProps) -> Element {
        SessionRecord(props.port, "acme".to_owned(), "s1".to_owned())
    }

    struct ReviewStub {
        detail: SessionDetail,
        review: Option<SessionReview>,
    }

    impl SupportPort for ReviewStub {
        fn list_tickets<'a>(&'a self) -> Fut<'a, TicketPage> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn get_ticket<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Ticket>> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn list_incidents<'a>(&'a self) -> Fut<'a, IncidentPage> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn get_incident<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Incident>> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn get_session_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<SessionDetail>> {
            let found = self.detail.clone();
            Box::pin(async move { Ok(Some(found)) })
        }

        fn get_session_review<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<SessionReview>> {
            match &self.review {
                Some(review) => {
                    let found = review.clone();
                    Box::pin(async move { Ok(Some(found)) })
                }
                None => Box::pin(async move {
                    Err(SupportError::Unavailable(
                        "support session review is unavailable in this port".into(),
                    ))
                }),
            }
        }
    }

    fn review_detail() -> SessionDetail {
        SessionDetail {
            session: sess("s1", "approved", "Acme Co"),
            capabilities: vec![capability("c1", "customer_order_context", "u2")],
            history: vec![SessionHistoryEvent {
                id: "h1".to_owned(),
                version: 1,
                action: "request".to_owned(),
                reason: "Needs remote help".to_owned(),
                status: "pending".to_owned(),
            }],
        }
    }

    fn review_text(mutations: &dioxus::dioxus_vdom::Mutations) -> String {
        use dioxus::dioxus_vdom::{AttributeValue, Mutation};
        let mut text = String::new();
        for edit in &mutations.edits {
            match edit {
                Mutation::CreateText { value } | Mutation::SetText { value }
                    if value.len() <= 512 =>
                {
                    text.push_str(value);
                    text.push('\n');
                }
                Mutation::SetAttribute {
                    value: AttributeValue::Text(value),
                    ..
                } if value.len() <= 512 => {
                    text.push_str(value);
                    text.push('\n');
                }
                _ => {}
            }
        }
        text
    }

    fn review_settle(dom: &mut dioxus::prelude::VirtualDom) -> String {
        dom.rebuild_in_place();
        let mut text = String::new();
        for _ in 0..16 {
            text.push_str(&review_text(&dom.render_immediate_to_vec()));
        }
        text
    }

    fn review_settle_full(dom: &mut dioxus::prelude::VirtualDom) -> String {
        let mut text = review_text(&dom.rebuild_to_vec());
        for _ in 0..16 {
            dom.process_events();
            text.push_str(&review_text(&dom.render_immediate_to_vec()));
        }
        text
    }

    #[test]
    fn session_record_renders_review_provenance() {
        use dioxus::prelude::VirtualDom;
        let stub = ReviewStub {
            detail: review_detail(),
            review: Some(SessionReview {
                history: vec![SessionReviewEvent {
                    id: "h2".to_owned(),
                    version: 2,
                    action: "approve".to_owned(),
                    actor_id: "u9".to_owned(),
                    reason: "Manager confirmed".to_owned(),
                    status: "approved".to_owned(),
                    created_at: 1_767_225_600_000,
                }],
                capability_history: vec![SessionCapabilityEvent {
                    id: "e1".to_owned(),
                    capability_id: "c1".to_owned(),
                    version: 1,
                    action: "issue".to_owned(),
                    actor_id: "u2".to_owned(),
                    reason: "Approved access".to_owned(),
                    status: "active".to_owned(),
                    created_at: 1_767_225_600_000,
                }],
            }),
        };
        let port: Arc<dyn SupportPort> = Arc::new(stub);
        let mut dom = VirtualDom::new_with_props(session_record_root, ReviewProps { port });
        let text = review_settle(&mut dom);
        for needle in [
            "Session history",
            "Manager confirmed",
            "u9",
            "Capability history",
            "customer_order_context · issue",
            "Approved access",
            "Issued by u2",
        ] {
            assert!(text.contains(needle), "missing {needle:?} in:\n{text}");
        }
    }

    #[test]
    fn session_record_falls_back_to_detail_history_without_review() {
        use dioxus::prelude::VirtualDom;
        let stub = ReviewStub {
            detail: review_detail(),
            review: None,
        };
        let port: Arc<dyn SupportPort> = Arc::new(stub);
        let mut dom = VirtualDom::new_with_props(session_record_root, ReviewProps { port });
        let text = review_settle(&mut dom);
        assert!(text.contains("Session history"), "{text}");
        assert!(text.contains("Needs remote help"), "{text}");
        assert!(text.contains("customer_order_context"), "{text}");
        assert!(!text.contains("Capability history"), "{text}");
        assert!(!text.contains("Session context"), "{text}");
    }

    fn granted_context() -> SessionContext {
        SessionContext {
            session_id: "s1".to_owned(),
            expires_at: 1_767_312_000_000,
            ticket_id: "t1".to_owned(),
            title: "Printer down".to_owned(),
            ticket_status: "in_progress".to_owned(),
            order_id: "o1".to_owned(),
            order_number: "SO-9".to_owned(),
            order_kind: "sales".to_owned(),
            order_state: "confirmed".to_owned(),
            due_date: "2026-01-10".to_owned(),
            currency_code: "THB".to_owned(),
            evidence: vec![SessionContextEvidence {
                id: "a1".to_owned(),
                original_name: "photo.png".to_owned(),
                media_type: "image/png".to_owned(),
                bytes: 2048,
                checksum_sha256: "abc123".to_owned(),
                created_at: 1_767_225_600_000,
            }],
        }
    }

    #[test]
    fn session_context_rows_show_order_and_evidence_metadata() {
        let (fields, evidence) = session_context_rows(&granted_context());
        assert_eq!(fields.len(), 3);
        assert_eq!(fields[0].sub, "Printer down");
        assert_eq!(fields[0].tag, "in_progress");
        assert!(fields[1].sub.contains("SO-9"), "{}", fields[1].sub);
        assert!(fields[1].sub.contains("sales"), "{}", fields[1].sub);
        assert!(fields[1].sub.contains("confirmed"), "{}", fields[1].sub);
        assert_eq!(fields[1].tag, "THB");
        assert_eq!(fields[2].sub, "2026-01-10");
        assert_eq!(evidence.len(), 1);
        assert_eq!(evidence[0].title, "photo.png");
        assert!(evidence[0].sub.contains("image/png"), "{}", evidence[0].sub);
        assert!(evidence[0].sub.contains("2048 bytes"), "{}", evidence[0].sub);
        assert!(evidence[0].sub.contains("abc123"), "{}", evidence[0].sub);
        let bare = SessionContext {
            title: String::new(),
            evidence: Vec::new(),
            ..granted_context()
        };
        let (fields, evidence) = session_context_rows(&bare);
        assert_eq!(fields[0].sub, "t1");
        assert!(evidence.is_empty());
    }

    struct ContextStub {
        detail: SessionDetail,
        context: Option<SessionContext>,
    }

    impl SupportPort for ContextStub {
        fn list_tickets<'a>(&'a self) -> Fut<'a, TicketPage> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn get_ticket<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Ticket>> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn list_incidents<'a>(&'a self) -> Fut<'a, IncidentPage> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn get_incident<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Incident>> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn get_session_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<SessionDetail>> {
            let found = self.detail.clone();
            Box::pin(async move { Ok(Some(found)) })
        }

        fn get_session_context<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<SessionContext>> {
            let found = self.context.clone();
            Box::pin(async move { Ok(found) })
        }
    }

    #[test]
    fn session_record_renders_context_when_server_grants_it() {
        use dioxus::prelude::VirtualDom;
        let stub = ContextStub {
            detail: review_detail(),
            context: Some(granted_context()),
        };
        let port: Arc<dyn SupportPort> = Arc::new(stub);
        let mut dom = VirtualDom::new_with_props(session_record_root, ReviewProps { port });
        let text = review_settle(&mut dom);
        for needle in [
            "Session context",
            "Printer down",
            "SO-9",
            "Evidence metadata",
            "photo.png",
            "abc123",
        ] {
            assert!(text.contains(needle), "missing {needle:?} in:\n{text}");
        }
    }

    #[test]
    fn session_record_hides_context_without_server_grant() {
        use dioxus::prelude::VirtualDom;
        let stub = ContextStub {
            detail: review_detail(),
            context: None,
        };
        let port: Arc<dyn SupportPort> = Arc::new(stub);
        let mut dom = VirtualDom::new_with_props(session_record_root, ReviewProps { port });
        let text = review_settle(&mut dom);
        assert!(text.contains("Session history"), "{text}");
        assert!(!text.contains("Session context"), "{text}");
        assert!(!text.contains("photo.png"), "{text}");
    }

    struct DeniedStub {
        reply: Option<SupportError>,
    }

    impl SupportPort for DeniedStub {
        fn list_tickets<'a>(&'a self) -> Fut<'a, TicketPage> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn get_ticket<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Ticket>> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn list_incidents<'a>(&'a self) -> Fut<'a, IncidentPage> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn get_incident<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Incident>> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn get_session_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<SessionDetail>> {
            match &self.reply {
                Some(error) => {
                    let error = error.clone();
                    Box::pin(async move { Err(error) })
                }
                None => Box::pin(async move { Ok(None) }),
            }
        }
    }

    #[test]
    fn session_record_denied_hides_server_detail_and_record() {
        use dioxus::prelude::VirtualDom;
        for stub in [
            DeniedStub {
                reply: Some(SupportError::Denied("other-holding-secret-scope".into())),
            },
            DeniedStub {
                reply: Some(SupportError::NotFound),
            },
            DeniedStub { reply: None },
        ] {
            let port: Arc<dyn SupportPort> = Arc::new(stub);
            let mut dom = VirtualDom::new_with_props(session_record_root, ReviewProps { port });
            let text = review_settle(&mut dom);
            assert!(text.contains(CASE_DENIED_TEXT), "{text}");
            assert!(!text.contains("other-holding-secret-scope"), "{text}");
            assert!(!text.contains("Support session not found"), "{text}");
            assert!(!text.contains("Acme Co"), "{text}");
            assert!(!text.contains("Session history"), "{text}");
            assert!(!text.contains("Try again"), "{text}");
        }
    }

    fn desk_record_root(props: ReviewProps) -> Element {
        DeskRecord(props.port, "acme".to_owned(), "t1".to_owned())
    }

    struct DeskDeniedStub {
        reply: Option<SupportError>,
    }

    impl SupportPort for DeskDeniedStub {
        fn list_tickets<'a>(&'a self) -> Fut<'a, TicketPage> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn get_ticket<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Ticket>> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn list_incidents<'a>(&'a self) -> Fut<'a, IncidentPage> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn get_incident<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Incident>> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn get_ticket_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<TicketDetail>> {
            match &self.reply {
                Some(error) => {
                    let error = error.clone();
                    Box::pin(async move { Err(error) })
                }
                None => Box::pin(async move { Ok(None) }),
            }
        }

        fn get_desk_request_detail<'a>(
            &'a self,
            _id: &'a str,
        ) -> Fut<'a, Option<DeskRequestDetail>> {
            match &self.reply {
                Some(error) => {
                    let error = error.clone();
                    Box::pin(async move { Err(error) })
                }
                None => Box::pin(async move { Ok(None) }),
            }
        }
    }

    #[test]
    fn desk_record_denied_hides_server_detail_and_record() {
        use dioxus::prelude::VirtualDom;
        for stub in [
            DeskDeniedStub {
                reply: Some(SupportError::Denied("other-holding-secret-scope".into())),
            },
            DeskDeniedStub {
                reply: Some(SupportError::NotFound),
            },
            DeskDeniedStub { reply: None },
        ] {
            let port: Arc<dyn SupportPort> = Arc::new(stub);
            let mut dom = VirtualDom::new_with_props(desk_record_root, ReviewProps { port });
            let text = review_settle_full(&mut dom);
            assert!(text.contains("Service desk"), "{text}");
            assert!(text.contains(CASE_DENIED_TEXT), "{text}");
            assert!(!text.contains("other-holding-secret-scope"), "{text}");
            assert!(!text.contains("Desk ticket not found"), "{text}");
            assert!(!text.contains("Try again"), "{text}");
        }
        let port: Arc<dyn SupportPort> = Arc::new(DeskDeniedStub {
            reply: Some(SupportError::Unauthorized),
        });
        let mut dom = VirtualDom::new_with_props(desk_record_root, ReviewProps { port });
        let text = review_settle(&mut dom);
        assert!(text.contains("Sign-in required"), "{text}");
        assert!(!text.contains(CASE_DENIED_TEXT), "{text}");
    }

    #[test]
    fn record_section_only_overview_matches_default_slot_routes() {
        assert!(record_section_ok("overview"));
        for bad in ["", "history", "tasks", "Overview", " overview", "overview "] {
            assert!(!record_section_ok(bad), "{bad}");
        }
    }

    #[test]
    fn portal_binding_id_matches_legacy_selection_schema() {
        assert!(portal_binding_id_ok("b1"));
        assert!(portal_binding_id_ok(" b1 "));
        assert!(portal_binding_id_ok(&"a".repeat(200)));
        assert!(!portal_binding_id_ok(""));
        assert!(!portal_binding_id_ok("   "));
        assert!(!portal_binding_id_ok(&"a".repeat(201)));
    }

    fn desk_section_root(props: ReviewProps) -> Element {
        DeskRecordSection(
            props.port,
            "acme".to_owned(),
            "t1".to_owned(),
            "history".to_owned(),
        )
    }

    fn incident_section_root(props: ReviewProps) -> Element {
        IncidentRecordSection(
            props.port,
            "acme".to_owned(),
            "i1".to_owned(),
            "history".to_owned(),
        )
    }

    fn session_section_root(props: ReviewProps) -> Element {
        SessionRecordSection(
            props.port,
            "acme".to_owned(),
            "s1".to_owned(),
            "history".to_owned(),
        )
    }

    fn ticket_section_root(props: ReviewProps) -> Element {
        TicketRecordSection(
            props.port,
            "acme".to_owned(),
            "t1".to_owned(),
            "history".to_owned(),
        )
    }

    fn case_section_root(props: ReviewProps) -> Element {
        CaseRecordSection(
            props.port,
            "acme".to_owned(),
            "t1".to_owned(),
            "history".to_owned(),
        )
    }

    fn sla_section_root(props: ReviewProps) -> Element {
        SlaRecordSection(
            props.port,
            "acme".to_owned(),
            "sla1".to_owned(),
            "history".to_owned(),
        )
    }

    fn service_team_section_root(props: ReviewProps) -> Element {
        ServiceTeamRecordSection(
            props.port,
            "acme".to_owned(),
            "team1".to_owned(),
            "history".to_owned(),
        )
    }

    fn portal_long_id_root(props: ReviewProps) -> Element {
        PortalRecord(props.port, "acme".to_owned(), "a".repeat(201))
    }

    fn desk_overview_root(props: ReviewProps) -> Element {
        DeskRecordSection(
            props.port,
            "acme".to_owned(),
            "t1".to_owned(),
            "overview".to_owned(),
        )
    }

    fn case_overview_root(props: ReviewProps) -> Element {
        CaseRecordSection(
            props.port,
            "acme".to_owned(),
            "t1".to_owned(),
            "overview".to_owned(),
        )
    }

    fn portal_padded_id_root(props: ReviewProps) -> Element {
        PortalRecord(props.port, "acme".to_owned(), " p1 ".to_owned())
    }

    struct CountingStub {
        calls: Arc<std::sync::atomic::AtomicUsize>,
        seen: Arc<std::sync::Mutex<String>>,
    }

    impl CountingStub {
        fn hit(&self, id: &str) {
            self.calls
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            *self.seen.lock().unwrap() = id.to_owned();
        }
    }

    impl SupportPort for CountingStub {
        fn list_tickets<'a>(&'a self) -> Fut<'a, TicketPage> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn get_ticket<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Ticket>> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn list_incidents<'a>(&'a self) -> Fut<'a, IncidentPage> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn get_incident<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Incident>> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn get_ticket_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<TicketDetail>> {
            self.hit(id);
            Box::pin(async move {
                Err(SupportError::Denied("other-holding-secret-scope".into()))
            })
        }

        fn get_incident_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<IncidentDetail>> {
            self.hit(id);
            Box::pin(async move {
                Err(SupportError::Denied("other-holding-secret-scope".into()))
            })
        }

        fn get_session_detail<'a>(&'a self, id: &'a str) -> Fut<'a, Option<SessionDetail>> {
            self.hit(id);
            Box::pin(async move {
                Err(SupportError::Denied("other-holding-secret-scope".into()))
            })
        }

        fn get_portal_binding<'a>(&'a self, id: &'a str) -> Fut<'a, Option<PortalWorkspace>> {
            self.hit(id);
            Box::pin(async move {
                Err(SupportError::Denied("other-holding-secret-scope".into()))
            })
        }

        fn get_sla_policy<'a>(&'a self, id: &'a str) -> Fut<'a, Option<SlaPolicyDetail>> {
            self.hit(id);
            Box::pin(async move {
                Err(SupportError::Unavailable("stub".into()))
            })
        }

        fn sla_workspace<'a>(&'a self) -> Fut<'a, SlaWorkspace> {
            self.hit("sla");
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn service_team_options<'a>(&'a self) -> Fut<'a, ServiceTeamOptions> {
            self.hit("team");
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }
    }

    #[test]
    fn bad_record_section_is_not_found_before_detail_fetch() {
        use dioxus::prelude::VirtualDom;
        let port: Arc<dyn SupportPort> = Arc::new(DeskDeniedStub {
            reply: Some(SupportError::Denied("other-holding-secret-scope".into())),
        });
        let mut dom = VirtualDom::new_with_props(desk_section_root, ReviewProps { port });
        let text = review_settle_full(&mut dom);
        assert!(text.contains("Desk ticket not found"), "{text}");
        assert!(!text.contains(CASE_DENIED_TEXT), "{text}");
        assert!(!text.contains("other-holding-secret-scope"), "{text}");
        assert!(!text.contains("Try again"), "{text}");

        let port: Arc<dyn SupportPort> = Arc::new(DeniedStub { reply: None });
        let mut dom = VirtualDom::new_with_props(incident_section_root, ReviewProps { port });
        let text = review_settle_full(&mut dom);
        assert!(text.contains("Incident not found"), "{text}");
        assert!(!text.contains("Try again"), "{text}");

        let port: Arc<dyn SupportPort> = Arc::new(DeniedStub {
            reply: Some(SupportError::Denied("other-holding-secret-scope".into())),
        });
        let mut dom = VirtualDom::new_with_props(session_section_root, ReviewProps { port });
        let text = review_settle_full(&mut dom);
        assert!(text.contains("Support session not found"), "{text}");
        assert!(!text.contains(CASE_DENIED_TEXT), "{text}");
        assert!(!text.contains("other-holding-secret-scope"), "{text}");
        assert!(!text.contains("Try again"), "{text}");
    }

    #[test]
    fn overlong_portal_binding_id_is_not_found_without_fetch() {
        use dioxus::prelude::VirtualDom;
        let port: Arc<dyn SupportPort> = Arc::new(DeniedStub { reply: None });
        let mut dom = VirtualDom::new_with_props(portal_long_id_root, ReviewProps { port });
        let text = review_settle(&mut dom);
        assert!(text.contains("Customer access not found"), "{text}");
        assert!(!text.contains("Try again"), "{text}");
    }

    fn counting_port() -> (
        Arc<std::sync::atomic::AtomicUsize>,
        Arc<std::sync::Mutex<String>>,
        Arc<dyn SupportPort>,
    ) {
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen = Arc::new(std::sync::Mutex::new(String::new()));
        let port: Arc<dyn SupportPort> = Arc::new(CountingStub {
            calls: calls.clone(),
            seen: seen.clone(),
        });
        (calls, seen, port)
    }

    #[test]
    fn bad_record_section_never_fetches_detail() {
        use dioxus::prelude::VirtualDom;
        use std::sync::atomic::Ordering;
        let cases: [(fn(ReviewProps) -> Element, &str); 8] = [
            (desk_section_root, "Desk ticket not found"),
            (incident_section_root, "Incident not found"),
            (session_section_root, "Support session not found"),
            (ticket_section_root, "Ticket not found"),
            (case_section_root, "Case not found"),
            (sla_section_root, "Policy not found"),
            (service_team_section_root, "Service team not found"),
            (portal_long_id_root, "Customer access not found"),
        ];
        for (root, miss) in cases {
            let (calls, _seen, port) = counting_port();
            let mut dom = VirtualDom::new_with_props(root, ReviewProps { port });
            let text = review_settle_full(&mut dom);
            assert!(text.contains(miss), "{text}");
            assert_eq!(calls.load(Ordering::SeqCst), 0, "{text}");
        }
        let (calls, seen, port) = counting_port();
        let mut dom = VirtualDom::new_with_props(desk_overview_root, ReviewProps { port });
        let _text = review_settle(&mut dom);
        assert!(calls.load(Ordering::SeqCst) >= 1);
        assert_eq!(seen.lock().unwrap().as_str(), "t1");
        let (calls, seen, port) = counting_port();
        let mut dom = VirtualDom::new_with_props(case_overview_root, ReviewProps { port });
        let _text = review_settle(&mut dom);
        assert!(calls.load(Ordering::SeqCst) >= 1);
        assert_eq!(seen.lock().unwrap().as_str(), "t1");
    }

    struct PortalTrimStub {
        seen: Arc<std::sync::Mutex<String>>,
    }

    impl SupportPort for PortalTrimStub {
        fn list_tickets<'a>(&'a self) -> Fut<'a, TicketPage> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn get_ticket<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Ticket>> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn list_incidents<'a>(&'a self) -> Fut<'a, IncidentPage> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn get_incident<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Incident>> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn get_portal_binding<'a>(&'a self, id: &'a str) -> Fut<'a, Option<PortalWorkspace>> {
            *self.seen.lock().unwrap() = id.to_owned();
            Box::pin(async move {
                Ok(Some(PortalWorkspace {
                    schema_available: true,
                    available: true,
                    can_prepare: false,
                    ticket: Some(PortalTicket {
                        id: "t1".to_owned(),
                        version: 2,
                        title: "Cannot print".to_owned(),
                        status: "in_progress".to_owned(),
                        source_kind: "general".to_owned(),
                    }),
                    bindings: vec![pb("p1", "approved", "Acme Co", "ops@acme.example")],
                }))
            })
        }
    }

    #[test]
    fn portal_record_trims_binding_id_before_fetch_and_match() {
        use dioxus::prelude::VirtualDom;
        install_evidence_converter();
        let seen = Arc::new(std::sync::Mutex::new(String::new()));
        let port: Arc<dyn SupportPort> = Arc::new(PortalTrimStub {
            seen: seen.clone(),
        });
        let mut dom = VirtualDom::new_with_props(portal_padded_id_root, ReviewProps { port });
        let text = review_settle(&mut dom);
        assert_eq!(seen.lock().unwrap().as_str(), "p1");
        assert!(text.contains("Cannot print"), "{text}");
    }

    struct CaseListDeniedStub {
        reply: SupportError,
    }

    impl SupportPort for CaseListDeniedStub {
        fn list_tickets<'a>(&'a self) -> Fut<'a, TicketPage> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn get_ticket<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Ticket>> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn list_incidents<'a>(&'a self) -> Fut<'a, IncidentPage> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn get_incident<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Incident>> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn ticket_workspace<'a>(&'a self) -> Fut<'a, TicketWorkspace> {
            let reply = self.reply.clone();
            Box::pin(async move { Err(reply) })
        }
    }

    fn case_list_root(props: ReviewProps) -> Element {
        CaseList(props.port, "acme".to_owned())
    }

    #[test]
    fn case_list_denied_hides_server_detail_and_cases() {
        use dioxus::prelude::VirtualDom;
        for stub in [
            CaseListDeniedStub {
                reply: SupportError::Denied("other-holding-secret-scope".into()),
            },
            CaseListDeniedStub {
                reply: SupportError::NotFound,
            },
        ] {
            let port: Arc<dyn SupportPort> = Arc::new(stub);
            let mut dom = VirtualDom::new_with_props(case_list_root, ReviewProps { port });
            let text = review_settle_full(&mut dom);
            assert!(text.contains("Service cases"), "{text}");
            assert!(text.contains(CASE_DENIED_TEXT), "{text}");
            assert!(!text.contains("other-holding-secret-scope"), "{text}");
            assert!(!text.contains("No cases yet"), "{text}");
            assert!(!text.contains("Cases returned"), "{text}");
            assert!(!text.contains("Try again"), "{text}");
        }
        let port: Arc<dyn SupportPort> = Arc::new(CaseListDeniedStub {
            reply: SupportError::Unauthorized,
        });
        let mut dom = VirtualDom::new_with_props(case_list_root, ReviewProps { port });
        let text = review_settle(&mut dom);
        assert!(text.contains("Sign-in required"), "{text}");
        assert!(!text.contains(CASE_DENIED_TEXT), "{text}");
    }

    struct DeskListDeniedStub {
        reply: SupportError,
    }

    impl SupportPort for DeskListDeniedStub {
        fn list_tickets<'a>(&'a self) -> Fut<'a, TicketPage> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn get_ticket<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Ticket>> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn list_incidents<'a>(&'a self) -> Fut<'a, IncidentPage> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn get_incident<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Incident>> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn ticket_workspace<'a>(&'a self) -> Fut<'a, TicketWorkspace> {
            let reply = self.reply.clone();
            Box::pin(async move { Err(reply) })
        }
    }

    fn desk_list_root(props: ReviewProps) -> Element {
        DeskList(props.port, "acme".to_owned())
    }

    #[test]
    fn desk_list_denied_hides_server_detail_and_tickets() {
        use dioxus::prelude::VirtualDom;
        for stub in [
            DeskListDeniedStub {
                reply: SupportError::Denied("other-holding-secret-scope".into()),
            },
            DeskListDeniedStub {
                reply: SupportError::NotFound,
            },
        ] {
            let port: Arc<dyn SupportPort> = Arc::new(stub);
            let mut dom = VirtualDom::new_with_props(desk_list_root, ReviewProps { port });
            let text = review_settle_full(&mut dom);
            assert!(text.contains("Service desk"), "{text}");
            assert!(text.contains(CASE_DENIED_TEXT), "{text}");
            assert!(!text.contains("other-holding-secret-scope"), "{text}");
            assert!(!text.contains("No desk tickets yet"), "{text}");
            assert!(!text.contains("Desk tickets returned"), "{text}");
            assert!(!text.contains("Try again"), "{text}");
        }
        let port: Arc<dyn SupportPort> = Arc::new(DeskListDeniedStub {
            reply: SupportError::Unauthorized,
        });
        let mut dom = VirtualDom::new_with_props(desk_list_root, ReviewProps { port });
        let text = review_settle(&mut dom);
        assert!(text.contains("Sign-in required"), "{text}");
        assert!(!text.contains(CASE_DENIED_TEXT), "{text}");
    }

    struct DeskPickStub {
        reply: Option<SupportError>,
    }

    impl SupportPort for DeskPickStub {
        fn list_tickets<'a>(&'a self) -> Fut<'a, TicketPage> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn get_ticket<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Ticket>> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn list_incidents<'a>(&'a self) -> Fut<'a, IncidentPage> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn get_incident<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Incident>> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn ticket_workspace<'a>(&'a self) -> Fut<'a, TicketWorkspace> {
            Box::pin(async move {
                Ok(TicketWorkspace {
                    items: vec![stage_ticket("open", false)],
                    can_create: false,
                    can_create_order: false,
                    own_reports_only: false,
                    sources: Vec::new(),
                })
            })
        }

        fn get_ticket_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<TicketDetail>> {
            match &self.reply {
                Some(error) => {
                    let error = error.clone();
                    Box::pin(async move { Err(error) })
                }
                None => Box::pin(async move { Ok(None) }),
            }
        }
    }

    #[test]
    fn desk_list_record_denied_hides_server_detail() {
        use dioxus::prelude::VirtualDom;
        install_evidence_converter();
        for stub in [
            DeskPickStub {
                reply: Some(SupportError::Denied("other-holding-secret-scope".into())),
            },
            DeskPickStub {
                reply: Some(SupportError::NotFound),
            },
            DeskPickStub { reply: None },
        ] {
            let port: Arc<dyn SupportPort> = Arc::new(stub);
            let mut dom = VirtualDom::new_with_props(desk_list_root, ReviewProps { port });
            let mut tree = EvTree::new();
            let mutations = dom.rebuild_to_vec();
            tree.apply(mutations);
            let first = evidence_settle(&mut dom, &mut tree);
            assert!(first.contains("Printer down"), "{first}");
            evidence_click(&mut dom, &tree, "Printer down");
            let text = evidence_settle(&mut dom, &mut tree);
            assert!(text.contains(CASE_DENIED_TEXT), "{text}");
            assert!(!text.contains("other-holding-secret-scope"), "{text}");
            assert!(!text.contains("Ticket not found"), "{text}");
            assert!(!text.contains("Desk ticket not found"), "{text}");
            assert!(!text.contains("Try again"), "{text}");
        }
        let port: Arc<dyn SupportPort> = Arc::new(DeskPickStub {
            reply: Some(SupportError::Unauthorized),
        });
        let mut dom = VirtualDom::new_with_props(desk_list_root, ReviewProps { port });
        let mut tree = EvTree::new();
        let mutations = dom.rebuild_to_vec();
        tree.apply(mutations);
        let _first = evidence_settle(&mut dom, &mut tree);
        evidence_click(&mut dom, &tree, "Printer down");
        let text = evidence_settle(&mut dom, &mut tree);
        assert!(text.contains("Sign-in required"), "{text}");
        assert!(!text.contains(CASE_DENIED_TEXT), "{text}");
    }

    struct IncidentPickStub {
        reply: Option<SupportError>,
    }

    impl SupportPort for IncidentPickStub {
        fn list_tickets<'a>(&'a self) -> Fut<'a, TicketPage> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn get_ticket<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Ticket>> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn list_incidents<'a>(&'a self) -> Fut<'a, IncidentPage> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn get_incident<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Incident>> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn incident_workspace<'a>(&'a self) -> Fut<'a, IncidentWorkspace> {
            Box::pin(async move {
                Ok(IncidentWorkspace {
                    items: vec![inc("i1", "high", "investigating", "u2")],
                    tickets: Vec::new(),
                    can_manage: false,
                })
            })
        }

        fn get_incident_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<IncidentDetail>> {
            match &self.reply {
                Some(error) => {
                    let error = error.clone();
                    Box::pin(async move { Err(error) })
                }
                None => Box::pin(async move { Ok(None) }),
            }
        }
    }

    fn incident_list_root(props: ReviewProps) -> Element {
        IncidentList(props.port, "acme".to_owned())
    }

    #[test]
    fn incident_list_record_denied_hides_server_detail_and_keeps_rows() {
        use dioxus::prelude::VirtualDom;
        install_evidence_converter();
        for stub in [
            IncidentPickStub {
                reply: Some(SupportError::Denied("other-holding-secret-scope".into())),
            },
            IncidentPickStub {
                reply: Some(SupportError::NotFound),
            },
            IncidentPickStub { reply: None },
        ] {
            let port: Arc<dyn SupportPort> = Arc::new(stub);
            let mut dom = VirtualDom::new_with_props(incident_list_root, ReviewProps { port });
            let mut tree = EvTree::new();
            let mutations = dom.rebuild_to_vec();
            tree.apply(mutations);
            let first = evidence_settle(&mut dom, &mut tree);
            assert!(first.contains("Incident i1"), "{first}");
            evidence_click(&mut dom, &tree, "Incident i1");
            let text = evidence_settle(&mut dom, &mut tree);
            assert!(text.contains(CASE_DENIED_TEXT), "{text}");
            assert!(text.contains("Incident i1"), "{text}");
            assert!(!text.contains("other-holding-secret-scope"), "{text}");
            assert!(!text.contains("Incident not found"), "{text}");
            assert!(!text.contains("Try again"), "{text}");
        }
        let port: Arc<dyn SupportPort> = Arc::new(IncidentPickStub {
            reply: Some(SupportError::Unauthorized),
        });
        let mut dom = VirtualDom::new_with_props(incident_list_root, ReviewProps { port });
        let mut tree = EvTree::new();
        let mutations = dom.rebuild_to_vec();
        tree.apply(mutations);
        let _first = evidence_settle(&mut dom, &mut tree);
        evidence_click(&mut dom, &tree, "Incident i1");
        let text = evidence_settle(&mut dom, &mut tree);
        assert!(text.contains("Sign-in required"), "{text}");
        assert!(!text.contains(CASE_DENIED_TEXT), "{text}");
    }

    struct SessionPickStub {
        reply: Option<SupportError>,
    }

    impl SupportPort for SessionPickStub {
        fn list_tickets<'a>(&'a self) -> Fut<'a, TicketPage> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn get_ticket<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Ticket>> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn list_incidents<'a>(&'a self) -> Fut<'a, IncidentPage> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn get_incident<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Incident>> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn session_workspace<'a>(&'a self) -> Fut<'a, SessionWorkspace> {
            Box::pin(async move {
                Ok(SessionWorkspace {
                    actor_id: "u1".to_owned(),
                    items: vec![sess("s1", "pending", "Acme Co")],
                    tickets: Vec::new(),
                })
            })
        }

        fn get_session_detail<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<SessionDetail>> {
            match &self.reply {
                Some(error) => {
                    let error = error.clone();
                    Box::pin(async move { Err(error) })
                }
                None => Box::pin(async move { Ok(None) }),
            }
        }
    }

    fn session_list_root(props: ReviewProps) -> Element {
        SessionList(props.port, "acme".to_owned())
    }

    #[test]
    fn session_list_record_denied_hides_server_detail_and_keeps_rows() {
        use dioxus::prelude::VirtualDom;
        install_evidence_converter();
        for stub in [
            SessionPickStub {
                reply: Some(SupportError::Denied("other-holding-secret-scope".into())),
            },
            SessionPickStub {
                reply: Some(SupportError::NotFound),
            },
            SessionPickStub { reply: None },
        ] {
            let port: Arc<dyn SupportPort> = Arc::new(stub);
            let mut dom = VirtualDom::new_with_props(session_list_root, ReviewProps { port });
            let mut tree = EvTree::new();
            let mutations = dom.rebuild_to_vec();
            tree.apply(mutations);
            let first = evidence_settle(&mut dom, &mut tree);
            assert!(first.contains("Printer help"), "{first}");
            evidence_click(&mut dom, &tree, "Printer help");
            let text = evidence_settle(&mut dom, &mut tree);
            assert!(text.contains(CASE_DENIED_TEXT), "{text}");
            assert!(text.contains("Session s1"), "{text}");
            assert!(text.contains("sup-row-active"), "{text}");
            assert!(!text.contains("other-holding-secret-scope"), "{text}");
            assert!(!text.contains("Support session not found"), "{text}");
            assert!(!text.contains("Try again"), "{text}");
        }
        let port: Arc<dyn SupportPort> = Arc::new(SessionPickStub {
            reply: Some(SupportError::Unauthorized),
        });
        let mut dom = VirtualDom::new_with_props(session_list_root, ReviewProps { port });
        let mut tree = EvTree::new();
        let mutations = dom.rebuild_to_vec();
        tree.apply(mutations);
        let _first = evidence_settle(&mut dom, &mut tree);
        evidence_click(&mut dom, &tree, "Printer help");
        let text = evidence_settle(&mut dom, &mut tree);
        assert!(text.contains("Sign-in required"), "{text}");
        assert!(!text.contains(CASE_DENIED_TEXT), "{text}");
    }

    struct PortalPickStub {
        bindings: Vec<PortalBinding>,
    }

    impl SupportPort for PortalPickStub {
        fn list_tickets<'a>(&'a self) -> Fut<'a, TicketPage> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn get_ticket<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Ticket>> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn list_incidents<'a>(&'a self) -> Fut<'a, IncidentPage> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn get_incident<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Incident>> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn portal_workspace<'a>(&'a self, _ticket_id: Option<&'a str>) -> Fut<'a, PortalWorkspace> {
            Box::pin(async move {
                Ok(PortalWorkspace {
                    schema_available: true,
                    available: true,
                    can_prepare: false,
                    ticket: None,
                    bindings: vec![pb("p1", "pending_review", "Acme Co", "ops@acme.example")],
                })
            })
        }

        fn get_portal_binding<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<PortalWorkspace>> {
            let workspace = PortalWorkspace {
                schema_available: true,
                available: true,
                can_prepare: false,
                ticket: Some(PortalTicket {
                    id: "t1".to_owned(),
                    version: 2,
                    title: "Cannot print".to_owned(),
                    status: "in_progress".to_owned(),
                    source_kind: "general".to_owned(),
                }),
                bindings: self.bindings.clone(),
            };
            Box::pin(async move { Ok(Some(workspace)) })
        }
    }

    fn portal_list_root(props: ReviewProps) -> Element {
        PortalList(props.port, "acme".to_owned())
    }

    #[test]
    fn portal_list_pick_empty_or_mismatched_record_shows_not_found() {
        use dioxus::prelude::VirtualDom;
        install_evidence_converter();
        for bindings in [
            Vec::new(),
            vec![pb("p2", "approved", "Beta Ltd", "help@beta.example")],
        ] {
            let port: Arc<dyn SupportPort> = Arc::new(PortalPickStub { bindings });
            let mut dom = VirtualDom::new_with_props(portal_list_root, ReviewProps { port });
            let mut tree = EvTree::new();
            let mutations = dom.rebuild_to_vec();
            tree.apply(mutations);
            let first = evidence_settle(&mut dom, &mut tree);
            assert!(first.contains("Printer updates"), "{first}");
            evidence_click(&mut dom, &tree, "Printer updates");
            let text = evidence_settle(&mut dom, &mut tree);
            assert!(text.contains("Customer access not found"), "{text}");
            assert!(!text.contains("Cannot print"), "{text}");
            assert!(!text.contains("Return to the original case"), "{text}");
        }
    }

    struct PortalThreadStub {
        workspace: Arc<std::sync::Mutex<PortalWorkspace>>,
        calls: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl SupportPort for PortalThreadStub {
        fn list_tickets<'a>(&'a self) -> Fut<'a, TicketPage> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn get_ticket<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Ticket>> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn list_incidents<'a>(&'a self) -> Fut<'a, IncidentPage> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn get_incident<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Incident>> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn portal_workspace<'a>(&'a self, _ticket_id: Option<&'a str>) -> Fut<'a, PortalWorkspace> {
            self.calls
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let workspace = self
                .workspace
                .lock()
                .expect("portal workspace lock")
                .clone();
            Box::pin(async move { Ok(workspace) })
        }
    }

    fn portal_thread_root(props: ReviewProps) -> Element {
        let detail = TicketDetail {
            ticket: stage_ticket("open", false),
            can_work: false,
            can_manage: false,
            can_report: false,
            can_confirm: false,
            can_reopen: false,
            has_sla_clock: false,
            sla_policies: Vec::new(),
            recipients: Vec::new(),
            notes: Vec::new(),
        };
        rsx! {
            PortalPanel {
                port: TicketPort(props.port.clone()),
                detail,
                holding_slug: "acme".to_owned(),
                on_refresh: Callback::new(|_: ()| {}),
            }
        }
    }

    #[test]
    fn portal_thread_reload_refreshes_after_customer_acknowledgement() {
        use dioxus::prelude::VirtualDom;
        use std::sync::atomic::{AtomicUsize, Ordering};
        install_evidence_converter();
        let mut binding = pb("pb1", "approved", "Acme Co", "ops@acme.example");
        binding.response = Some(crate::port::PortalResponse {
            id: "resp1".to_owned(),
            version: 1,
            message: "We replaced the fuser.".to_owned(),
            published_at: 1_767_225_600_000,
        });
        let workspace = Arc::new(std::sync::Mutex::new(PortalWorkspace {
            schema_available: true,
            available: true,
            can_prepare: false,
            ticket: Some(PortalTicket {
                id: "t1".to_owned(),
                version: 4,
                title: "Printer down".to_owned(),
                status: "open".to_owned(),
                source_kind: "general".to_owned(),
            }),
            bindings: vec![binding],
        }));
        let calls = Arc::new(AtomicUsize::new(0));
        let port: Arc<dyn SupportPort> = Arc::new(PortalThreadStub {
            workspace: Arc::clone(&workspace),
            calls: Arc::clone(&calls),
        });
        let mut dom = VirtualDom::new_with_props(portal_thread_root, ReviewProps { port });
        let mut tree = EvTree::new();
        let mutations = dom.rebuild_to_vec();
        let mut first = review_text(&mutations);
        tree.apply(mutations);
        first.push_str(&evidence_settle(&mut dom, &mut tree));
        assert!(first.contains("Printer updates"), "{first}");
        assert!(!first.contains("Customer acknowledged"), "{first}");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        {
            let mut held = workspace.lock().expect("portal workspace lock");
            held.bindings[0].acknowledged_at = Some(1_767_225_600_000);
        }
        evidence_click(&mut dom, &tree, "Reload customer access");
        let text = evidence_settle(&mut dom, &mut tree);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert!(text.contains("Customer acknowledged"), "{text}");
    }

    struct VersionStub {
        review_calls: Arc<std::sync::atomic::AtomicUsize>,
        context_calls: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl SupportPort for VersionStub {
        fn list_tickets<'a>(&'a self) -> Fut<'a, TicketPage> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn get_ticket<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Ticket>> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn list_incidents<'a>(&'a self) -> Fut<'a, IncidentPage> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn get_incident<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Incident>> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn get_session_review<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<SessionReview>> {
            self.review_calls
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Box::pin(async move {
                Ok(Some(SessionReview {
                    history: Vec::new(),
                    capability_history: Vec::new(),
                }))
            })
        }

        fn get_session_context<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<SessionContext>> {
            self.context_calls
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Box::pin(async move { Ok(None) })
        }
    }

    #[derive(Clone)]
    struct VersionProps {
        port: Arc<dyn SupportPort>,
        detail: SessionDetail,
        slot: Arc<std::sync::Mutex<Option<Signal<i64>>>>,
    }

    #[component]
    fn versioned_session_root(props: VersionProps) -> Element {
        let version = use_signal(|| 1);
        if let Ok(mut held) = props.slot.lock() {
            *held = Some(version);
        }
        let mut detail = props.detail.clone();
        detail.session.version = *version.read();
        rsx! {
            SessionDetailBlock {
                port: TicketPort(props.port.clone()),
                detail: detail,
                on_refresh: Callback::new(|_: ()| {}),
            }
        }
    }

    #[test]
    fn session_record_refetches_review_and_context_after_version_change() {
        use dioxus::prelude::VirtualDom;
        use std::sync::atomic::{AtomicUsize, Ordering};
        let review_calls = Arc::new(AtomicUsize::new(0));
        let context_calls = Arc::new(AtomicUsize::new(0));
        let stub = VersionStub {
            review_calls: review_calls.clone(),
            context_calls: context_calls.clone(),
        };
        let port: Arc<dyn SupportPort> = Arc::new(stub);
        let slot: Arc<std::sync::Mutex<Option<Signal<i64>>>> =
            Arc::new(std::sync::Mutex::new(None));
        let props = VersionProps {
            port,
            detail: review_detail(),
            slot: slot.clone(),
        };
        let mut dom = VirtualDom::new_with_props(versioned_session_root, props);
        let _ = review_settle(&mut dom);
        assert_eq!(review_calls.load(Ordering::SeqCst), 1);
        assert_eq!(context_calls.load(Ordering::SeqCst), 1);
        {
            let _guard = dioxus::dioxus_vdom::RuntimeGuard::new(dom.runtime());
            let mut held = slot
                .lock()
                .expect("version slot")
                .clone()
                .expect("version signal captured");
            held.set(2);
        }
        for _ in 0..48 {
            dom.process_events();
            let mutations = dom.render_immediate_to_vec();
            if mutations.edits.is_empty() {
                break;
            }
        }
        assert_eq!(review_calls.load(Ordering::SeqCst), 2);
        assert_eq!(context_calls.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn owner_label_falls_back_to_id_only_when_name_blank() {
        assert_eq!(owner_label("Nok", "u1"), "Nok");
        assert_eq!(owner_label("", "u1"), "u1");
        assert_eq!(owner_label("   ", "u2"), "u2");
        assert_eq!(owner_label("Nok", ""), "Nok");
    }

    #[test]
    fn source_link_row_shows_label_id_and_version() {
        let link = SourceLink {
            kind: "pos_sale".to_owned(),
            id: "sale-9".to_owned(),
            version: 3,
        };
        let row = source_link_row(&link);
        assert_eq!(row.id, "sale-9");
        assert_eq!(row.title, "POS sale");
        assert_eq!(row.sub, "sale-9");
        assert_eq!(row.tag, "v3");
        let other = SourceLink {
            kind: "asset".to_owned(),
            id: "asset-2".to_owned(),
            version: 1,
        };
        let row = source_link_row(&other);
        assert_eq!(row.title, "Asset");
        assert_eq!(row.tag, "v1");
    }

    fn customer_item(id: &str) -> CustomerPortalItem {
        CustomerPortalItem {
            id: id.to_owned(),
            ticket_id: "t1".to_owned(),
            subject: "Printer updates".to_owned(),
            summary: "Printer is down on floor 3".to_owned(),
            customer_name: "Acme Co".to_owned(),
            version: 2,
            expires_at: 4_102_444_800_000,
            response: Some(crate::port::PortalResponse {
                id: "resp1".to_owned(),
                version: 1,
                message: "We replaced the fuser.".to_owned(),
                published_at: 1_767_225_600_000,
            }),
            acknowledged_at: None,
            shared_files: vec![crate::port::CustomerPortalFile {
                link_id: "link1".to_owned(),
                label: "Printer photo".to_owned(),
                preview_available: true,
            }],
        }
    }

    #[test]
    fn build_portal_acknowledge_accepts_unacked_response() {
        let item = customer_item("pb1");
        let built = build_portal_acknowledge(&item, "  Thanks  ")
            .expect("ack build must pass");
        assert_eq!(built.expected_binding_version, 2);
        assert_eq!(built.response_id, "resp1");
        assert_eq!(built.response_version, 1);
        assert_eq!(built.note, "Thanks");
        let empty_note = build_portal_acknowledge(&item, "   ").expect("empty note must pass");
        assert_eq!(empty_note.note, "");
    }

    #[test]
    fn build_portal_acknowledge_denies_stale_states() {
        let mut no_response = customer_item("pb1");
        no_response.response = None;
        assert!(build_portal_acknowledge(&no_response, "").is_err());
        let mut acked = customer_item("pb1");
        acked.acknowledged_at = Some(1_767_225_600_000);
        assert!(build_portal_acknowledge(&acked, "").is_err());
        let mut expired = customer_item("pb1");
        expired.expires_at = 1;
        assert!(build_portal_acknowledge(&expired, "").is_err());
        assert!(build_portal_acknowledge(&customer_item("pb1"), &"x".repeat(501)).is_err());
    }

    #[test]
    fn customer_portal_can_acknowledge_gates_on_expiry_and_acknowledgement() {
        let item = customer_item("pb1");
        assert!(customer_portal_can_acknowledge(&item, Some(1_000)));
        assert!(!customer_portal_can_acknowledge(&item, None));
        assert!(!customer_portal_can_acknowledge(&item, Some(item.expires_at)));
        let mut acked = customer_item("pb1");
        acked.acknowledged_at = Some(500);
        assert!(!customer_portal_can_acknowledge(&acked, Some(1_000)));
        let mut bare = customer_item("pb1");
        bare.response = None;
        assert!(!customer_portal_can_acknowledge(&bare, Some(1_000)));
    }

    #[test]
    fn customer_portal_row_filter_and_find() {
        let mut second = customer_item("pb2");
        second.subject = "VPN slow".to_owned();
        second.response = None;
        let items = vec![customer_item("pb1"), second];
        let row = customer_portal_row(&items[0]);
        assert_eq!(row.title, "Printer updates");
        assert!(row.sub.contains("Response published"), "{}", row.sub);
        assert_eq!(row.tag, "v2");
        assert!(customer_portal_row(&items[1]).sub.contains("No response yet"));
        assert_eq!(filter_customer_portal(&items, "fuser").len(), 1);
        assert_eq!(filter_customer_portal(&items, "vpn").len(), 1);
        assert_eq!(filter_customer_portal(&items, "").len(), 2);
        assert!(filter_customer_portal(&items, "nothing").is_empty());
        assert_eq!(find_customer_portal_item(&items, "pb2").map(|item| item.id.as_str()), Some("pb2"));
        assert_eq!(find_customer_portal_item(&items, "  "), None);
        assert_eq!(find_customer_portal_item(&items, "gone"), None);
        let mut acked = customer_item("pb1");
        acked.acknowledged_at = Some(1_767_225_600_000);
        assert!(customer_portal_row(&acked).sub.contains("Acknowledged"));
    }

    #[test]
    fn same_portal_acknowledge_compares_every_field() {
        let first = build_portal_acknowledge(&customer_item("pb1"), "Thanks").expect("build");
        assert!(same_portal_acknowledge(&first, &first.clone()));
        assert!(!same_portal_acknowledge(
            &first,
            &PortalAcknowledge { note: "Different".to_owned(), ..first.clone() }
        ));
        assert!(!same_portal_acknowledge(
            &first,
            &PortalAcknowledge { response_version: 2, ..first.clone() }
        ));
    }

    struct CustomerStub {
        workspace: CustomerPortalWorkspace,
    }

    impl SupportPort for CustomerStub {
        fn list_tickets<'a>(&'a self) -> Fut<'a, TicketPage> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn get_ticket<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Ticket>> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn list_incidents<'a>(&'a self) -> Fut<'a, IncidentPage> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn get_incident<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Incident>> {
            Box::pin(async move { Err(SupportError::Unavailable("stub".into())) })
        }

        fn customer_portal_workspace<'a>(&'a self) -> Fut<'a, CustomerPortalWorkspace> {
            let found = self.workspace.clone();
            Box::pin(async move { Ok(found) })
        }
    }

    #[derive(Clone)]
    struct CustomerProps {
        port: Arc<dyn SupportPort>,
    }

    #[component]
    fn customer_record_root(props: CustomerProps) -> Element {
        CustomerPortalRecord(props.port.clone(), "acme".to_owned(), "pb1".to_owned())
    }

    fn customer_workspace(item: CustomerPortalItem) -> CustomerPortalWorkspace {
        CustomerPortalWorkspace {
            schema_available: true,
            context_key: "ctx-1".to_owned(),
            items: vec![item],
        }
    }

    #[test]
    fn customer_record_renders_response_and_acknowledge_action() {
        use dioxus::prelude::VirtualDom;
        let stub = CustomerStub {
            workspace: customer_workspace(customer_item("pb1")),
        };
        let port: Arc<dyn SupportPort> = Arc::new(stub);
        let mut dom = VirtualDom::new_with_props(
            customer_record_root,
            CustomerProps { port },
        );
        let text = review_settle(&mut dom);
        for needle in [
            "Printer updates",
            "We replaced the fuser.",
            "Printer photo",
            "Acknowledge this response",
        ] {
            assert!(text.contains(needle), "missing {needle:?} in:\n{text}");
        }
    }

    #[test]
    fn customer_record_hides_acknowledge_without_response_or_when_acknowledged() {
        use dioxus::prelude::VirtualDom;
        let mut no_response = customer_item("pb1");
        no_response.response = None;
        let stub = CustomerStub {
            workspace: customer_workspace(no_response),
        };
        let port: Arc<dyn SupportPort> = Arc::new(stub);
        let mut dom = VirtualDom::new_with_props(
            customer_record_root,
            CustomerProps { port },
        );
        let text = review_settle(&mut dom);
        assert!(text.contains("has not published a response yet"), "{text}");
        assert!(!text.contains("Acknowledge this response"), "{text}");
        let mut acked = customer_item("pb1");
        acked.acknowledged_at = Some(1_767_225_600_000);
        let stub = CustomerStub {
            workspace: customer_workspace(acked),
        };
        let port: Arc<dyn SupportPort> = Arc::new(stub);
        let mut dom = VirtualDom::new_with_props(
            customer_record_root,
            CustomerProps { port },
        );
        let text = review_settle(&mut dom);
        assert!(text.contains("Acknowledged"), "{text}");
        assert!(!text.contains("Acknowledge this response"), "{text}");
    }

    fn desk_item(description: &str) -> DeskRequestItem {
        DeskRequestItem {
            description: description.to_owned(),
            quantity: "1".to_owned(),
            unit: "each".to_owned(),
            estimated_cost: String::new(),
        }
    }

    #[test]
    fn desk_kind_defaults_and_rejects_unknown() {
        assert_eq!(desk_request_kind(""), Some("purchase"));
        assert_eq!(desk_request_kind(" purchase "), Some("purchase"));
        assert_eq!(desk_request_kind("service"), Some("service"));
        assert_eq!(desk_request_kind("ticket"), None);
        assert_eq!(desk_request_kind_label("equipment"), "Equipment request");
        assert_eq!(desk_request_kind_label("bogus"), "Request");
    }

    #[test]
    fn build_desk_request_forces_kind_category_and_trims() {
        let built = build_create_desk_request(
            "purchase",
            "it",
            "  Laptops ",
            " Two ",
            " Office ",
            "normal",
            "",
            "",
            "",
            "THB",
            &[desk_item(" Laptop ")],
            "",
        )
        .expect("built");
        assert_eq!(built.category, "purchasing");
        assert_eq!(built.title, "Laptops");
        assert_eq!(built.items[0].description, "Laptop");
        assert!(built.branch_id.is_none());
        let equipment = build_create_desk_request(
            "equipment",
            "sales",
            "Forklift",
            "",
            "",
            "urgent",
            "bkk",
            "ops",
            "2026-12-31",
            "",
            &[],
            "request-9",
        )
        .expect("equipment");
        assert_eq!(equipment.category, "operations");
        assert_eq!(equipment.branch_id.as_deref(), Some("bkk"));
        assert_eq!(equipment.parent_request_id.as_deref(), Some("request-9"));
        assert!(same_create_desk_request(&built, &built));
        let mut changed = built.clone();
        changed.title = "Other".to_owned();
        assert!(!same_create_desk_request(&built, &changed));
    }

    #[test]
    fn build_desk_request_rejects_server_bounds() {
        let base = |kind: &str, category: &str, impact: &str, date: &str, currency: &str| {
            build_create_desk_request(
                kind,
                category,
                "Title",
                "",
                "",
                impact,
                "",
                "",
                date,
                currency,
                &[desk_item("Item")],
                "",
            )
        };
        assert!(base("ticket", "it", "normal", "", "").is_err());
        assert!(base("service", "bogus", "normal", "", "").is_err());
        assert!(base("service", "it", "high", "", "").is_err());
        assert!(base("service", "it", "normal", "2026-13-01", "").is_err());
        assert!(base("service", "it", "normal", "30-12-2026", "").is_err());
        assert!(base("service", "it", "normal", "", "thb").is_err());
        assert!(base("service", "it", "normal", "", "THBX").is_err());
        let bad_qty = build_create_desk_request(
            "purchase",
            "purchasing",
            "T",
            "",
            "",
            "normal",
            "",
            "",
            "",
            "",
            &[DeskRequestItem {
                description: "X".to_owned(),
                quantity: "1.0001".to_owned(),
                unit: "each".to_owned(),
                estimated_cost: String::new(),
            }],
            "",
        );
        assert!(bad_qty.is_err());
        let no_unit = build_create_desk_request(
            "purchase",
            "purchasing",
            "T",
            "",
            "",
            "normal",
            "",
            "",
            "",
            "",
            &[DeskRequestItem {
                description: "X".to_owned(),
                quantity: "1".to_owned(),
                unit: " ".to_owned(),
                estimated_cost: String::new(),
            }],
            "",
        );
        assert!(no_unit.is_err());
        let many: Vec<DeskRequestItem> = (0..21).map(|_| desk_item("X")).collect();
        assert!(
            build_create_desk_request(
                "purchase", "purchasing", "T", "", "", "normal", "", "", "", "", &many, "",
            )
            .is_err()
        );
    }

    #[test]
    fn desk_parent_inheritance_matches_legacy_rule() {
        let parent = DeskRequestParent {
            id: "request-1".to_owned(),
            kind: "service".to_owned(),
            branch_id: Some("bkk".to_owned()),
            department_id: None,
        };
        assert!(desk_parent_allows(&parent, "purchase"));
        assert!(desk_parent_allows(&parent, "equipment"));
        assert!(!desk_parent_allows(&parent, "service"));
        let purchase_parent = DeskRequestParent {
            kind: "purchase".to_owned(),
            ..parent.clone()
        };
        assert!(!desk_parent_allows(&purchase_parent, "purchase"));
    }

    #[test]
    fn source_href_and_record_lookup() {
        let link = SourceTicketLink {
            kind: "pms_record".to_owned(),
            id: "hotel 1".to_owned(),
            version: 3,
        };
        let href = source_support_href("/holdings/acme", &link);
        assert!(href.starts_with("/holdings/acme/support?sourceKind=pms_record"), "{href}");
        assert!(href.contains("sourceVersion=3"), "{href}");
        assert!(href.ends_with("&new=1"), "{href}");
        let records = vec![SourceRecordChoice {
            id: "h1".to_owned(),
            version: 2,
            label: "Hotel One".to_owned(),
        }];
        assert_eq!(find_source_record(&records, "h1").map(|r| r.version), Some(2));
        assert!(find_source_record(&records, "zz").is_none());
    }

    struct DeskStub {
        options: crate::port::DeskRequestOptions,
        parent: Option<DeskRequestParent>,
        fail_options: bool,
    }

    impl SupportPort for DeskStub {
        fn list_tickets<'a>(&'a self) -> Fut<'a, TicketPage> {
            Box::pin(async move { Ok(TicketPage { items: Vec::new() }) })
        }
        fn get_ticket<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Ticket>> {
            Box::pin(async move { Ok(None) })
        }
        fn list_incidents<'a>(&'a self) -> Fut<'a, IncidentPage> {
            Box::pin(async move { Ok(IncidentPage { items: Vec::new() }) })
        }
        fn get_incident<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Incident>> {
            Box::pin(async move { Ok(None) })
        }
        fn desk_request_options<'a>(
            &'a self,
        ) -> Fut<'a, crate::port::DeskRequestOptions> {
            let fail = self.fail_options;
            let options = self.options.clone();
            Box::pin(async move {
                if fail {
                    Err(SupportError::Denied("no records.read".to_owned()))
                } else {
                    Ok(options)
                }
            })
        }
        fn get_desk_request_parent<'a>(
            &'a self,
            _id: &'a str,
        ) -> Fut<'a, Option<DeskRequestParent>> {
            let parent = self.parent.clone();
            Box::pin(async move { Ok(parent) })
        }
        fn create_desk_request_with_key<'a>(
            &'a self,
            _input: &'a CreateDeskRequest,
            key: &'a str,
        ) -> Fut<'a, crate::port::DeskRequestResult> {
            let held = key.to_owned();
            Box::pin(async move {
                if held.is_empty() {
                    return Err(SupportError::Invalid("key required".to_owned()));
                }
                Ok(crate::port::DeskRequestResult {
                    id: "request-1".to_owned(),
                    state: "draft".to_owned(),
                    version: 1,
                })
            })
        }
    }

    fn desk_stub() -> DeskStub {
        DeskStub {
            options: crate::port::DeskRequestOptions {
                nodes: vec![
                    crate::port::DeskRequestNode {
                        id: "bkk".to_owned(),
                        kind: "branch".to_owned(),
                        display_name: "Bangkok".to_owned(),
                        branch_id: None,
                    },
                    crate::port::DeskRequestNode {
                        id: "ops".to_owned(),
                        kind: "department".to_owned(),
                        display_name: "Operations".to_owned(),
                        branch_id: Some("bkk".to_owned()),
                    },
                ],
                branch_id: Some("bkk".to_owned()),
                department_id: None,
                currency: "THB".to_owned(),
            },
            parent: None,
            fail_options: false,
        }
    }

    fn desk_settle(dom: &mut dioxus::prelude::VirtualDom) -> String {
        let mut text = review_text(&dom.rebuild_to_vec());
        for _ in 0..24 {
            dom.process_events();
            let mutations = dom.render_immediate_to_vec();
            let done = mutations.edits.is_empty();
            text.push_str(&review_text(&mutations));
            if done {
                break;
            }
        }
        text
    }

    #[derive(Clone)]
    struct DeskProps {
        port: Arc<dyn SupportPort>,
        kind: String,
        from: String,
    }

    #[component]
    fn desk_new_root(props: DeskProps) -> Element {
        DeskNew(props.port, "acme".to_owned(), props.kind, props.from)
    }

    #[test]
    fn desk_new_renders_form_for_valid_kind_and_denied_options() {
        use dioxus::prelude::VirtualDom;
        let port: Arc<dyn SupportPort> = Arc::new(desk_stub());
        let mut dom = VirtualDom::new_with_props(
            desk_new_root,
            DeskProps {
                port,
                kind: "purchase".to_owned(),
                from: String::new(),
            },
        );
        let text = desk_settle(&mut dom);
        assert!(text.contains("Purchase request"), "{text}");
        assert!(text.contains("Save request draft"), "{text}");
        assert!(text.contains("Requested items"), "{text}");
        let mut denied = desk_stub();
        denied.fail_options = true;
        let port: Arc<dyn SupportPort> = Arc::new(denied);
        let mut dom = VirtualDom::new_with_props(
            desk_new_root,
            DeskProps {
                port,
                kind: "purchase".to_owned(),
                from: String::new(),
            },
        );
        let text = desk_settle(&mut dom);
        assert!(text.contains("no records.read"), "{text}");
        assert!(!text.contains("Save request draft"), "{text}");
    }

    #[test]
    fn desk_draft_dirty_tracks_edits_against_seeded_baseline() {
        let base = DeskDraft {
            title: String::new(),
            description: String::new(),
            location: "Bangkok".to_owned(),
            category: "it".to_owned(),
            impact: "normal".to_owned(),
            branch_id: "bkk".to_owned(),
            department_id: String::new(),
            needed_date: String::new(),
            currency: "THB".to_owned(),
            items: vec![empty_desk_item()],
        };
        assert!(!desk_draft_dirty(&base, &base));
        let mut edited = base.clone();
        edited.title = "Printer down".to_owned();
        assert!(desk_draft_dirty(&edited, &base));
        let mut relocated = base.clone();
        relocated.location = "Chiang Mai office".to_owned();
        assert!(desk_draft_dirty(&relocated, &base));
        let mut itemized = base.clone();
        itemized.items[0].description = "Paper".to_owned();
        assert!(desk_draft_dirty(&itemized, &base));
        assert!(desk_guard_install_script().contains("beforeunload"));
        assert_eq!(desk_guard_script(true), "window.__erpxDeskDirty=true;");
        assert_eq!(desk_guard_script(false), "window.__erpxDeskDirty=false;");
        assert!(desk_guard_remove_script().contains("removeEventListener('beforeunload'"));
    }

    #[test]
    fn desk_new_unknown_kind_and_bad_parent_are_not_found() {
        use dioxus::prelude::VirtualDom;
        let port: Arc<dyn SupportPort> = Arc::new(desk_stub());
        let mut dom = VirtualDom::new_with_props(
            desk_new_root,
            DeskProps {
                port,
                kind: "ticket".to_owned(),
                from: String::new(),
            },
        );
        let text = desk_settle(&mut dom);
        assert!(text.contains("That record was not found."), "{text}");
        let mut wrong_parent = desk_stub();
        wrong_parent.parent = Some(DeskRequestParent {
            id: "request-1".to_owned(),
            kind: "purchase".to_owned(),
            branch_id: None,
            department_id: None,
        });
        let port: Arc<dyn SupportPort> = Arc::new(wrong_parent);
        let mut dom = VirtualDom::new_with_props(
            desk_new_root,
            DeskProps {
                port,
                kind: "purchase".to_owned(),
                from: "request-1".to_owned(),
            },
        );
        let text = desk_settle(&mut dom);
        assert!(text.contains("That record was not found."), "{text}");
    }

    #[derive(Clone)]
    struct SourceLinkProps {
        base: String,
        kind: String,
        id: String,
        version: i64,
    }

    #[component]
    fn source_link_root(props: SourceLinkProps) -> Element {
        source_support_link(props.base, props.kind, props.id, props.version)
    }

    #[derive(Clone)]
    struct SourceChooserProps {
        base: String,
        records: Vec<SourceRecordChoice>,
        selected_id: String,
    }

    #[component]
    fn source_chooser_root(props: SourceChooserProps) -> Element {
        source_support_chooser(props.base, props.records, props.selected_id)
    }

    #[test]
    fn source_link_and_chooser_render_only_valid_records() {
        use dioxus::prelude::VirtualDom;
        let mut dom = VirtualDom::new_with_props(
            source_link_root,
            SourceLinkProps {
                base: "/holdings/acme".to_owned(),
                kind: "pos_sale".to_owned(),
                id: "sale-1".to_owned(),
                version: 2,
            },
        );
        let text = desk_settle(&mut dom);
        assert!(text.contains("Report an issue with this record"), "{text}");
        assert!(text.contains("sourceKind=pos_sale"), "{text}");
        let mut dom = VirtualDom::new_with_props(
            source_link_root,
            SourceLinkProps {
                base: "/holdings/acme".to_owned(),
                kind: "bogus".to_owned(),
                id: "sale-1".to_owned(),
                version: 2,
            },
        );
        let text = desk_settle(&mut dom);
        assert!(!text.contains("Report an issue with this record"), "{text}");
        let mut dom = VirtualDom::new_with_props(
            source_chooser_root,
            SourceChooserProps {
                base: "/holdings/acme".to_owned(),
                records: Vec::new(),
                selected_id: String::new(),
            },
        );
        let text = desk_settle(&mut dom);
        assert!(!text.contains("Report a hotel issue"), "{text}");
        let mut dom = VirtualDom::new_with_props(
            source_chooser_root,
            SourceChooserProps {
                base: "/holdings/acme".to_owned(),
                records: vec![SourceRecordChoice {
                    id: "h1".to_owned(),
                    version: 1,
                    label: "Hotel One".to_owned(),
                }],
                selected_id: "h1".to_owned(),
            },
        );
        let text = desk_settle(&mut dom);
        assert!(text.contains("Report a hotel issue"), "{text}");
        assert!(text.contains("Report an issue with this record"), "{text}");
    }
}
