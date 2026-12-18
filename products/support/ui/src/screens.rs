use std::sync::Arc;

use dioxus::prelude::*;

use crate::port::{
    BindEvidence, ContactNote, CreateIncident, CreatePortalBinding, CreateSession, CreateSlaPolicy,
    CreateTicket, EVIDENCE_MAX_BYTES, EvidenceItem, EvidencePurpose, EvidenceUploadFile,
    EvidenceWorkspace, Incident, IncidentChangeInput, evidence_media_ok,
    IncidentDetail, IncidentEvent, IncidentPage, IncidentTicketSource, IncidentWorkspace,
    OrderSource,
    PortalBinding, PortalDecisionInput, PortalRespond, PortalWorkspace, RevokeEvidence,
    ServiceTeam, ServiceTeamInput, ServiceTeamOptions, SessionChangeInput, SessionDetail,
    SessionTicketSource, SessionWorkspace, SlaAcknowledge, SlaAlert, SlaAttach, SlaCalendar,
    SlaClockItem, SlaPolicyChangeInput, SlaPolicyDetail, SlaPolicyRecord, SlaPolicySpec,
    SlaPolicyWorkItem, SlaWorkspace,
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

pub fn ticket_row(ticket: &Ticket) -> Row {
    let owner = if ticket.owner_name.trim().is_empty() {
        ticket.owner_id.clone()
    } else {
        ticket.owner_name.clone()
    };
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

pub const QUEUE_PAGE_SIZE: usize = 25;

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

pub fn now_ms() -> Option<i64> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|span| i64::try_from(span.as_millis()).ok())
}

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

pub fn staged_scan_ready(state: &str) -> bool {
    state == "available"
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
                div { class: "sup-field", dt { "Owner" } dd { "{ticket.owner_name}" } }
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
fn TicketContextPanel(port: TicketPort, ticket_id: String) -> Element {
    ticket_context_panel(port.0, ticket_id)
}

fn ticket_context_panel(port: Arc<dyn SupportPort>, ticket_id: String) -> Element {
    let first = port.clone();
    let load_id = ticket_id.clone();
    let load = use_resource(move || {
        let p = first.clone();
        let load_id = load_id.clone();
        async move { p.ticket_context(&load_id).await }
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
fn TicketHistoryPanel(port: TicketPort, ticket_id: String) -> Element {
    ticket_history_panel(port.0, ticket_id)
}

fn ticket_history_panel(port: Arc<dyn SupportPort>, ticket_id: String) -> Element {
    let first = port.clone();
    let load_id = ticket_id.clone();
    let load = use_resource(move || {
        let p = first.clone();
        let load_id = load_id.clone();
        async move { p.ticket_history(&load_id).await }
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
fn IncidentHistoryPanel(port: TicketPort, incident_id: String) -> Element {
    incident_history_panel(port.0, incident_id)
}

fn incident_history_panel(port: Arc<dyn SupportPort>, incident_id: String) -> Element {
    let first = port.clone();
    let load_id = incident_id.clone();
    let load = use_resource(move || {
        let p = first.clone();
        let load_id = load_id.clone();
        async move { p.incident_history(&load_id).await }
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
fn TicketDetailBlock(port: TicketPort, detail: TicketDetail, on_refresh: Callback<()>) -> Element {
    rsx! {
        {ticket_detail(&detail.ticket)}
        TicketContextPanel {
            port: port.clone(),
            ticket_id: detail.ticket.id.clone(),
        }
        TicketHistoryPanel {
            port: port.clone(),
            ticket_id: detail.ticket.id.clone(),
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
    let mut due = use_signal(String::new);
    let title_start = detail.ticket.title.clone();
    let mut title = use_signal(move || title_start);
    let issue_start = detail.ticket.issue.clone();
    let mut issue = use_signal(move || issue_start);
    let mut note = use_signal(String::new);
    let mut intent = use_signal(|| None::<TicketChangeInput>);
    let mut validation = use_signal(|| None::<String>);
    let second = port.clone();
    let ticket_id = detail.ticket.id.clone();
    let submit = use_resource(move || {
        let p = second.clone();
        let ticket_id = ticket_id.clone();
        async move {
            match intent.read().clone() {
                Some(change) => p.change_ticket(&ticket_id, &change).await.map(Some),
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
    let actions = ticket_actions(&detail);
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
        if held_uncertain {
            let mut s = submit;
            s.restart();
        } else {
            intent.set(None);
            let mut s = submit;
            s.restart();
            refresh_for_retry.call(());
        }
    });
    let detail_for_submit = detail.clone();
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
                    {fail_block(error, retry_submit)}
                }
                if let Some(done) = &receipt_done {
                    div { class: "sup-done", role: "status",
                        p { class: "sup-empty-title", "Change recorded" }
                        p { class: "sup-muted", "New status: {done.status} (ticket version {done.version})." }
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
                        disabled: submitting,
                        onclick: move |_| {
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
                                                && same_ticket_change(&change, &prev) =>
                                        {
                                            intent.set(Some(prev));
                                        }
                                        Some(prev)
                                            if held_uncertain
                                                && !same_ticket_change(&change, &prev) =>
                                        {
                                            validation.set(Some(EDIT_AFTER_UNCERTAIN.to_owned()));
                                            return;
                                        }
                                        _ => intent.set(Some(change)),
                                    }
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
    let mut validation = use_signal(|| None::<String>);
    let second = port.clone();
    let incident_id = detail.incident.id.clone();
    let submit = use_resource(move || {
        let p = second.clone();
        let incident_id = incident_id.clone();
        async move {
            match intent.read().clone() {
                Some(change) => p.change_incident(&incident_id, &change).await.map(Some),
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
        if held_uncertain {
            let mut s = submit;
            s.restart();
        } else {
            intent.set(None);
            let mut s = submit;
            s.restart();
            refresh_for_retry.call(());
        }
    });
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
                    {fail_block(error, retry_submit)}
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
                        disabled: submitting,
                        onclick: move |_| {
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
                                                && same_incident_change(&change, &prev) =>
                                        {
                                            intent.set(Some(prev));
                                        }
                                        Some(prev)
                                            if held_uncertain
                                                && !same_incident_change(&change, &prev) =>
                                        {
                                            validation.set(Some(EDIT_AFTER_UNCERTAIN.to_owned()));
                                            return;
                                        }
                                        _ => intent.set(Some(change)),
                                    }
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
    let who = if session.requested_for_name.trim().is_empty() {
        session.requested_for.as_str()
    } else {
        session.requested_for_name.as_str()
    };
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
    rsx! {
        p { class: "sup-empty-title", "Capabilities" }
        if detail.capabilities.is_empty() {
            p { class: "sup-muted", "No capabilities have been issued." }
        } else {
            div { class: "sup-rows",
                for item in detail.capabilities.clone() {
                    div {
                        key: "{item.id}",
                        class: "sup-row",
                        span {
                            span { class: "sup-row-title", "{item.code}" }
                            span { class: "sup-row-sub", "{join_bits(&[&item.status, &item.reason])}" }
                        }
                        span { class: "sup-row-tag", "v{item.version}" }
                    }
                }
            }
        }
        p { class: "sup-empty-title", "Session history" }
        if detail.history.is_empty() {
            p { class: "sup-muted", "No recorded events yet." }
        } else {
            div { class: "sup-rows",
                for event in detail.history.clone() {
                    div {
                        key: "{event.id}-v{event.version}",
                        class: "sup-row",
                        span {
                            span { class: "sup-row-title", "{event.action} · {event.status}" }
                            span { class: "sup-row-sub", "{event.reason}" }
                        }
                        span { class: "sup-row-tag", "v{event.version}" }
                    }
                }
            }
        }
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
    let mut key = use_signal(String::new);
    let mut seq = use_signal(|| 0u64);
    let mut validation = use_signal(|| None::<String>);
    let second = port.clone();
    let session_id = detail.session.id.clone();
    let submit = use_resource(move || {
        let p = second.clone();
        let session_id = session_id.clone();
        async move {
            match intent.read().clone() {
                Some(change) => {
                    let held = key.read().clone();
                    p.change_session_with_key(&session_id, &change, &held)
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
        if held_uncertain {
            let mut s = submit;
            s.restart();
        } else {
            intent.set(None);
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
                                                && !key.read().is_empty()
                                                && same_session_change(&change, &prev) =>
                                        {
                                            intent.set(Some(prev));
                                        }
                                        Some(prev)
                                            if held_uncertain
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
    let mut key = use_signal(String::new);
    let mut seq = use_signal(|| 0u64);
    let mut validation = use_signal(|| None::<String>);
    let second = port.clone();
    let ticket_id = detail.ticket.id.clone();
    let submit = use_resource(move || {
        let p = second.clone();
        let ticket_id = ticket_id.clone();
        async move {
            match intent.read().clone() {
                Some(change) => {
                    let held = key.read().clone();
                    p.attach_sla_with_key(&ticket_id, &change, &held)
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
        if held_uncertain {
            let mut s = submit;
            s.restart();
        } else {
            intent.set(None);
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
                                                && !key.read().is_empty()
                                                && same_sla_attach(&change, &prev) =>
                                        {
                                            intent.set(Some(prev));
                                        }
                                        Some(prev)
                                            if held_uncertain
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

fn portal_binding_block(binding: &PortalBinding) -> Element {
    let expires_line = expiry_label(binding.expires_at);
    rsx! {
        div { class: "sup-actions", aria_label: "Customer access",
            p { class: "sup-empty-title", "{binding.subject} · {binding.status}" }
            p { class: "sup-muted", "{binding.customer_name} · {binding.email} · revision {binding.version}" }
            p { class: "sup-muted", "{binding.summary}" }
            p { class: "sup-muted", "Access expires {expires_line}" }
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
    on_refresh: Callback<()>,
) -> Element {
    rsx! {
        {portal_binding_block(&binding)}
        PortalDecisionPanel {
            port: port.clone(),
            binding: binding.clone(),
            on_refresh: on_refresh.clone(),
        }
        PortalRespondPanel {
            port: port,
            binding: binding.clone(),
            on_refresh: on_refresh,
        }
    }
}

#[component]
fn PortalDecisionPanel(
    port: TicketPort,
    binding: PortalBinding,
    on_refresh: Callback<()>,
) -> Element {
    portal_decision_panel(port.0, binding, on_refresh)
}

fn portal_decision_panel(
    port: Arc<dyn SupportPort>,
    binding: PortalBinding,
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
    let mut key = use_signal(String::new);
    let mut seq = use_signal(|| 0u64);
    let mut validation = use_signal(|| None::<String>);
    let second = port.clone();
    let binding_id = binding.id.clone();
    let submit = use_resource(move || {
        let p = second.clone();
        let binding_id = binding_id.clone();
        async move {
            match intent.read().clone() {
                Some(change) => {
                    let held = key.read().clone();
                    p.decide_portal_with_key(&binding_id, &change, &held)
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
    let picked_now = picked.read().clone().unwrap_or_default();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let receipt_done = receipt.clone();
    let held_uncertain = matches!(&submit_error, Some(SupportError::Unavailable(_)));
    let refresh_for_retry = on_refresh.clone();
    let retry_submit = Callback::new(move |_: ()| {
        validation.set(None);
        if held_uncertain {
            let mut s = submit;
            s.restart();
        } else {
            intent.set(None);
            key.set(String::new());
            let mut s = submit;
            s.restart();
            refresh_for_retry.call(());
        }
    });
    let binding_for_submit = binding.clone();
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
                    {fail_block(error, retry_submit)}
                }
                if let Some(done) = &receipt_done {
                    div { class: "sup-done", role: "status",
                        p { class: "sup-empty-title", "Customer access decision recorded" }
                        p { class: "sup-muted", "Access status {done.status} · revision {done.version}." }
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
                        disabled: submitting,
                        onclick: move |_| {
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
                                                && !key.read().is_empty()
                                                && same_portal_decision(&change, &prev) =>
                                        {
                                            intent.set(Some(prev));
                                        }
                                        Some(prev)
                                            if held_uncertain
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
    on_refresh: Callback<()>,
) -> Element {
    portal_respond_panel(port.0, binding, on_refresh)
}

fn portal_respond_panel(
    port: Arc<dyn SupportPort>,
    binding: PortalBinding,
    on_refresh: Callback<()>,
) -> Element {
    let mut message = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<PortalRespond>);
    let mut key = use_signal(String::new);
    let mut seq = use_signal(|| 0u64);
    let mut validation = use_signal(|| None::<String>);
    let second = port.clone();
    let binding_id = binding.id.clone();
    let submit = use_resource(move || {
        let p = second.clone();
        let binding_id = binding_id.clone();
        async move {
            match intent.read().clone() {
                Some(change) => {
                    let held = key.read().clone();
                    p.respond_portal_with_key(&binding_id, &change, &held)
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
    let message_now = message.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let receipt_done = receipt.clone();
    let held_uncertain = matches!(&submit_error, Some(SupportError::Unavailable(_)));
    let refresh_for_retry = on_refresh.clone();
    let retry_submit = Callback::new(move |_: ()| {
        validation.set(None);
        if held_uncertain {
            let mut s = submit;
            s.restart();
        } else {
            intent.set(None);
            key.set(String::new());
            let mut s = submit;
            s.restart();
            refresh_for_retry.call(());
        }
    });
    let binding_for_submit = binding.clone();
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
                                                && !key.read().is_empty()
                                                && same_portal_respond(&change, &prev) =>
                                        {
                                            intent.set(Some(prev));
                                        }
                                        Some(prev)
                                            if held_uncertain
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
    on_refresh: Callback<()>,
) -> Element {
    portal_panel(port.0, detail, on_refresh)
}

fn portal_panel(
    port: Arc<dyn SupportPort>,
    detail: TicketDetail,
    on_refresh: Callback<()>,
) -> Element {
    let first = port.clone();
    let load_id = detail.ticket.id.clone();
    let load = use_resource(move || {
        let p = first.clone();
        let load_id = load_id.clone();
        async move { p.portal_workspace(Some(&load_id)).await }
    });
    let mut customer_name = use_signal(String::new);
    let mut email = use_signal(String::new);
    let mut subject = use_signal(String::new);
    let mut summary = use_signal(String::new);
    let mut expires_local = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut intent = use_signal(|| None::<CreatePortalBinding>);
    let mut key = use_signal(String::new);
    let mut seq = use_signal(|| 0u64);
    let mut validation = use_signal(|| None::<String>);
    let second = port.clone();
    let submit = use_resource(move || {
        let p = second.clone();
        async move {
            match intent.read().clone() {
                Some(change) => {
                    let held = key.read().clone();
                    p.prepare_portal_with_key(&change, &held).await.map(Some)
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
    let got_submit = submit.read();
    let (receipt, submit_error) = match ((*got_submit).as_ref(), intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let submitting = intent.read().is_some() && (*got_submit).is_none();
    let customer_now = customer_name.read().clone();
    let email_now = email.read().clone();
    let subject_now = subject.read().clone();
    let summary_now = summary.read().clone();
    let expires_now = expires_local.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let receipt_done = receipt.clone();
    let held_uncertain = matches!(&submit_error, Some(SupportError::Unavailable(_)));
    let refresh_for_retry = on_refresh.clone();
    let retry_submit = Callback::new(move |_: ()| {
        validation.set(None);
        if held_uncertain {
            let mut s = submit;
            s.restart();
        } else {
            intent.set(None);
            key.set(String::new());
            let mut s = submit;
            s.restart();
            refresh_for_retry.call(());
        }
    });
    let retry_load = Callback::new(move |_: ()| {
        let mut r = load;
        r.restart();
    });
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
                                    button {
                                        class: "sup-btn sup-btn-ghost",
                                        type: "button",
                                        onclick: move |_| {
                                            intent.set(None);
                                            key.set(String::new());
                                            customer_name.set(String::new());
                                            email.set(String::new());
                                            subject.set(String::new());
                                            summary.set(String::new());
                                            expires_local.set(String::new());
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
                                                let held = intent.read().clone();
                                                match held {
                                                    Some(prev)
                                                        if held_uncertain
                                                            && !key.read().is_empty()
                                                            && same_portal_prepare(&change, &prev) =>
                                                    {
                                                        intent.set(Some(prev));
                                                    }
                                                    Some(prev)
                                                        if held_uncertain
                                                            && !key.read().is_empty()
                                                            && !same_portal_prepare(&change, &prev) =>
                                                    {
                                                        validation.set(Some(
                                                            EDIT_AFTER_UNCERTAIN.to_owned(),
                                                        ));
                                                        return;
                                                    }
                                                    _ => {
                                                        let next = seq.read().saturating_add(1);
                                                        match mint("portal-prepare", next) {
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
                                                let mut s = submit;
                                                s.restart();
                                            }
                                            Err(message) => validation.set(Some(message)),
                                        }
                                    },
                                    "Prepare customer access"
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
                                on_refresh: on_refresh.clone(),
                            }
                        }
                    }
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
    let first = port.clone();
    let load_id = detail.ticket.id.clone();
    let load = use_resource(move || {
        let p = first.clone();
        let load_id = load_id.clone();
        async move { p.evidence_workspace(&load_id).await }
    });
    let mut set_id = use_signal(String::new);
    let mut bind_reason = use_signal(String::new);
    let mut bind_intent = use_signal(|| None::<BindEvidence>);
    let mut bind_key = use_signal(String::new);
    let mut bind_seq = use_signal(|| 0u64);
    let mut bind_validation = use_signal(|| None::<String>);
    let second = port.clone();
    let bind_ticket = detail.ticket.id.clone();
    let bind_submit = use_resource(move || {
        let p = second.clone();
        let bind_ticket = bind_ticket.clone();
        async move {
            match bind_intent.read().clone() {
                Some(change) => {
                    let held = bind_key.read().clone();
                    p.bind_evidence_with_key(&bind_ticket, &change, &held)
                        .await
                        .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let mut revoke_item = use_signal(String::new);
    let mut revoke_reason = use_signal(String::new);
    let mut revoke_intent = use_signal(|| None::<RevokeEvidence>);
    let mut revoke_key = use_signal(String::new);
    let mut revoke_seq = use_signal(|| 0u64);
    let mut revoke_validation = use_signal(|| None::<String>);
    let third = port.clone();
    let revoke_ticket = detail.ticket.id.clone();
    let revoke_submit = use_resource(move || {
        let p = third.clone();
        let revoke_ticket = revoke_ticket.clone();
        async move {
            match revoke_intent.read().clone() {
                Some(change) => {
                    let held = revoke_key.read().clone();
                    p.revoke_evidence_with_key(&revoke_ticket, &change, &held)
                        .await
                        .map(Some)
                }
                None => Ok(None),
            }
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
    let stage_read = use_resource(move || {
        let picked = stage_picked;
        async move {
            match picked.read().clone() {
                Some(data) => {
                    let name = data.name();
                    let content_type = data.content_type();
                    match data.read_bytes().await {
                        Ok(bytes) => match build_upload_file(
                            &name,
                            content_type.as_deref(),
                            bytes.to_vec(),
                        ) {
                            Ok(file) => Ok(Some(file)),
                            Err(message) => Err(message),
                        },
                        Err(_) => Err("The selected file could not be read.".to_owned()),
                    }
                }
                None => Ok(None),
            }
        }
    });
    let fourth = port.clone();
    let stage_ticket = detail.ticket.id.clone();
    let stage_submit = use_resource(move || {
        let p = fourth.clone();
        let stage_ticket = stage_ticket.clone();
        async move {
            match stage_intent.read().clone() {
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
                    outcome.map(Some)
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
        use_effect(move || {
            let Some(outcome) = outcome_now.clone() else {
                return;
            };
            if !staged_scan_ready(&outcome.scan_state) {
                return;
            }
            let stamp = match &intent_now {
                Some(intent) => format!(
                    "{}:{}:{}:{}",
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
        use_effect(move || {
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
                            onchange: move |event| {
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
    let mut key = use_signal(String::new);
    let mut seq = use_signal(|| 0u64);
    let mut validation = use_signal(|| None::<String>);
    let second = port.clone();
    let submit = use_resource(move || {
        let p = second.clone();
        async move {
            match intent.read().clone() {
                Some(input) => {
                    let held = key.read().clone();
                    p.create_sla_policy_with_key(&input, &held).await.map(Some)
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
    let held_uncertain = matches!(&submit_error, Some(SupportError::Unavailable(_)));
    let retry_submit = Callback::new(move |_: ()| {
        validation.set(None);
        if held_uncertain {
            let mut s = submit;
            s.restart();
        } else {
            intent.set(None);
            key.set(String::new());
            let mut s = submit;
            s.restart();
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
                            intent.set(None);
                            key.set(String::new());
                            name.set(String::new());
                            reason.set(String::new());
                            timezone.set(String::new());
                            opens.set("09:00".to_owned());
                            closes.set("17:00".to_owned());
                            target.set("480".to_owned());
                            holidays.set(String::new());
                            pause.set(false);
                            weekdays.set(vec![false, true, true, true, true, true, false]);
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
                                let held = intent.read().clone();
                                match held {
                                    Some(prev)
                                        if held_uncertain
                                            && !key.read().is_empty()
                                            && same_create_sla_policy(&input, &prev) =>
                                    {
                                        intent.set(Some(prev));
                                    }
                                    Some(prev)
                                        if held_uncertain
                                            && !key.read().is_empty()
                                            && !same_create_sla_policy(&input, &prev) =>
                                    {
                                        validation.set(Some(EDIT_AFTER_UNCERTAIN.to_owned()));
                                        return;
                                    }
                                    _ => {
                                        let next = seq.read().saturating_add(1);
                                        match mint("sla-policy-create", next) {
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
    let mut key = use_signal(String::new);
    let mut seq = use_signal(|| 0u64);
    let mut validation = use_signal(|| None::<String>);
    let second = port.clone();
    let policy_id = policy.id.clone();
    let submit = use_resource(move || {
        let p = second.clone();
        let policy_id = policy_id.clone();
        async move {
            match intent.read().clone() {
                Some(change) => {
                    let held = key.read().clone();
                    p.change_sla_policy_with_key(&policy_id, &change, &held)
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
    let decision_now = decision.read().clone();
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let receipt_done = receipt.clone();
    let held_uncertain = matches!(&submit_error, Some(SupportError::Unavailable(_)));
    let refresh_for_retry = on_refresh.clone();
    let retry_submit = Callback::new(move |_: ()| {
        validation.set(None);
        if held_uncertain {
            let mut s = submit;
            s.restart();
        } else {
            intent.set(None);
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
                                                && !key.read().is_empty()
                                                && same_sla_policy_change(&change, &prev) =>
                                        {
                                            intent.set(Some(prev));
                                        }
                                        Some(prev)
                                            if held_uncertain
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
    let mut key = use_signal(String::new);
    let mut seq = use_signal(|| 0u64);
    let mut validation = use_signal(|| None::<String>);
    let second = port.clone();
    let alert_id = alert.id.clone();
    let submit = use_resource(move || {
        let p = second.clone();
        let alert_id = alert_id.clone();
        async move {
            match intent.read().clone() {
                Some(input) => {
                    let held = key.read().clone();
                    p.acknowledge_sla_with_key(&alert_id, &input, &held)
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
    let reason_now = reason.read().clone();
    let validation_now = validation.read().clone();
    let receipt_done = receipt.clone();
    let held_uncertain = matches!(&submit_error, Some(SupportError::Unavailable(_)));
    let refresh_for_retry = on_refresh.clone();
    let retry_submit = Callback::new(move |_: ()| {
        validation.set(None);
        if held_uncertain {
            let mut s = submit;
            s.restart();
        } else {
            intent.set(None);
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
                            match build_sla_acknowledge(&alert_for_submit, &reason.read()) {
                                Ok(input) => {
                                    validation.set(None);
                                    let held = intent.read().clone();
                                    match held {
                                        Some(prev)
                                            if held_uncertain
                                                && !key.read().is_empty()
                                                && same_sla_acknowledge(&input, &prev) =>
                                        {
                                            intent.set(Some(prev));
                                        }
                                        Some(prev)
                                            if held_uncertain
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
    let mut validation = use_signal(|| None::<String>);
    let mut key = use_signal(String::new);
    let mut seq = use_signal(|| 0u64);
    let first = port.clone();
    let submit = use_resource(move || {
        let p = first.clone();
        async move {
            match intent.read().clone() {
                Some(input) => {
                    let held = key.read().clone();
                    p.create_incident_with_key(&input, &held).await.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let second = port.clone();
    let owners = use_resource(move || {
        let p = second.clone();
        async move {
            let wanted = ticket_id.read().clone();
            if wanted.is_empty() {
                Ok(Vec::new())
            } else {
                match p.get_ticket_detail(&wanted).await {
                    Ok(Some(detail)) => Ok(detail.recipients),
                    Ok(None) => Ok(Vec::new()),
                    Err(error) => Err(error),
                }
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
    let retry_submit = Callback::new(move |_: ()| {
        validation.set(None);
        let mut s = submit;
        s.restart();
    });
    let owners_retry = Callback::new(move |_: ()| {
        let mut r = owners;
        r.restart();
    });
    let held_uncertain = matches!(&submit_error, Some(SupportError::Unavailable(_)));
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
                            intent.set(None);
                            key.set(String::new());
                            title.set(String::new());
                            impact.set(String::new());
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
                                let held = intent.read().clone();
                                if key.read().is_empty() || held.as_ref() != Some(&input) {
                                    match held {
                                        Some(prev)
                                            if held_uncertain
                                                && !key.read().is_empty()
                                                && same_incident_create(&input, &prev) =>
                                        {
                                            intent.set(Some(prev));
                                        }
                                        Some(prev)
                                            if held_uncertain
                                                && !key.read().is_empty()
                                                && !same_incident_create(&input, &prev) =>
                                        {
                                            validation.set(Some(EDIT_AFTER_UNCERTAIN.to_owned()));
                                            return;
                                        }
                                        _ => {
                                            let next = seq.read().saturating_add(1);
                                            match mint("incident", next) {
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
                                } else {
                                    intent.set(Some(input));
                                }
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
    let mut validation = use_signal(|| None::<String>);
    let mut key = use_signal(String::new);
    let mut seq = use_signal(|| 0u64);
    let first = port.clone();
    let submit = use_resource(move || {
        let p = first.clone();
        async move {
            match intent.read().clone() {
                Some(input) => {
                    let held = key.read().clone();
                    p.create_session_with_key(&input, &held).await.map(Some)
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
    let retry_submit = Callback::new(move |_: ()| {
        validation.set(None);
        let mut s = submit;
        s.restart();
    });
    let held_uncertain = matches!(&submit_error, Some(SupportError::Unavailable(_)));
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
                            intent.set(None);
                            key.set(String::new());
                            expires.set(String::new());
                            reason.set(String::new());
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
                                let held = intent.read().clone();
                                match held {
                                    Some(prev)
                                        if held_uncertain
                                            && !key.read().is_empty()
                                            && same_session_create(&input, &prev) =>
                                    {
                                        intent.set(Some(prev));
                                    }
                                    Some(prev)
                                        if held_uncertain
                                            && !key.read().is_empty()
                                            && !same_session_create(&input, &prev) =>
                                    {
                                        validation.set(Some(EDIT_AFTER_UNCERTAIN.to_owned()));
                                        return;
                                    }
                                    _ => {
                                        let next = seq.read().saturating_add(1);
                                        match mint("session", next) {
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
    let mut g_validation = use_signal(|| None::<String>);
    let mut g_key = use_signal(String::new);
    let mut g_seq = use_signal(|| 0u64);
    let mut o_source = use_signal(String::new);
    let mut o_owner = use_signal(String::new);
    let mut o_due = use_signal(String::new);
    let mut o_title = use_signal(String::new);
    let mut o_issue = use_signal(String::new);
    let mut o_intent = use_signal(|| None::<CreateTicket>);
    let mut o_validation = use_signal(|| None::<String>);
    let mut o_key = use_signal(String::new);
    let mut o_seq = use_signal(|| 0u64);
    let mut s_kind = use_signal(String::new);
    let mut s_id = use_signal(String::new);
    let mut s_version = use_signal(String::new);
    let mut s_title = use_signal(String::new);
    let mut s_issue = use_signal(String::new);
    let mut s_intent = use_signal(|| None::<CreateTicket>);
    let mut s_validation = use_signal(|| None::<String>);
    let mut s_key = use_signal(String::new);
    let mut s_seq = use_signal(|| 0u64);
    let first = port.clone();
    let g_submit = use_resource(move || {
        let p = first.clone();
        async move {
            match g_intent.read().clone() {
                Some(input) => {
                    let held = g_key.read().clone();
                    p.create_ticket_with_key(&input, &held).await.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let second = port.clone();
    let o_submit = use_resource(move || {
        let p = second.clone();
        async move {
            match o_intent.read().clone() {
                Some(input) => {
                    let held = o_key.read().clone();
                    p.create_ticket_with_key(&input, &held).await.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let fourth = port.clone();
    let s_submit = use_resource(move || {
        let p = fourth.clone();
        async move {
            match s_intent.read().clone() {
                Some(input) => {
                    let held = s_key.read().clone();
                    p.create_ticket_with_key(&input, &held).await.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let third = port.clone();
    let recips = use_resource(move || {
        let p = third.clone();
        async move {
            let wanted = o_source.read().clone();
            if wanted.is_empty() {
                Ok(Vec::new())
            } else {
                p.list_order_recipients(&wanted).await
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
    let got_o = o_submit.read();
    let (o_receipt, o_error) = match ((*got_o).as_ref(), o_intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let o_submitting = o_intent.read().is_some() && (*got_o).is_none();
    let got_s = s_submit.read();
    let (s_receipt, s_error) = match ((*got_s).as_ref(), s_intent.read().clone()) {
        (Some(Ok(Some(done))), Some(_)) => (Some(done.clone()), None),
        (Some(Err(error)), Some(_)) => (None, Some(error.clone())),
        _ => (None, None),
    };
    let s_submitting = s_intent.read().is_some() && (*got_s).is_none();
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
    let g_retry = Callback::new(move |_: ()| {
        g_validation.set(None);
        let mut s = g_submit;
        s.restart();
    });
    let o_retry = Callback::new(move |_: ()| {
        o_validation.set(None);
        let mut s = o_submit;
        s.restart();
    });
    let s_retry = Callback::new(move |_: ()| {
        s_validation.set(None);
        let mut s = s_submit;
        s.restart();
    });
    let recips_retry = Callback::new(move |_: ()| {
        let mut r = recips;
        r.restart();
    });
    let g_held_uncertain = matches!(&g_error, Some(SupportError::Unavailable(_)));
    let o_held_uncertain = matches!(&o_error, Some(SupportError::Unavailable(_)));
    let s_held_uncertain = matches!(&s_error, Some(SupportError::Unavailable(_)));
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
                                    g_intent.set(None);
                                    g_key.set(String::new());
                                    g_title.set(String::new());
                                    g_issue.set(String::new());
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
                                match build_create_general(&g_title.read(), &g_issue.read()) {
                                    Ok(input) => {
                                        g_validation.set(None);
                                        if g_key.read().is_empty()
                                            || g_intent.read().as_ref() != Some(&input)
                                        {
                                            if g_held_uncertain
                                                && !g_key.read().is_empty()
                                                && g_intent
                                                    .read()
                                                    .as_ref()
                                                    .is_some_and(|prev| prev != &input)
                                            {
                                                g_validation.set(Some(
                                                    EDIT_AFTER_UNCERTAIN.to_owned(),
                                                ));
                                                return;
                                            }
                                            let next = g_seq.read().saturating_add(1);
                                            match mint("ticket", next) {
                                                Some(fresh) => {
                                                    g_seq.set(next);
                                                    g_key.set(fresh);
                                                }
                                                None => {
                                                    g_validation.set(Some(
                                                        ENTROPY_ERROR.to_owned(),
                                                    ));
                                                    return;
                                                }
                                            }
                                        }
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
                                    o_intent.set(None);
                                    o_key.set(String::new());
                                    o_title.set(String::new());
                                    o_issue.set(String::new());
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
                                            || held.as_ref() != Some(&input)
                                        {
                                            match held {
                                                Some(prev)
                                                    if o_held_uncertain
                                                        && !o_key.read().is_empty()
                                                        && same_order_ticket(&input, &prev) =>
                                                {
                                                    o_intent.set(Some(prev));
                                                }
                                                Some(prev)
                                                    if o_held_uncertain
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
                                                            o_key.set(fresh);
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
                                        } else {
                                            o_intent.set(Some(input));
                                        }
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
                                    s_intent.set(None);
                                    s_key.set(String::new());
                                    s_kind.set(String::new());
                                    s_id.set(String::new());
                                    s_version.set(String::new());
                                    s_title.set(String::new());
                                    s_issue.set(String::new());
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
                                match build_create_source(
                                    &s_kind.read(),
                                    &s_id.read(),
                                    &s_version.read(),
                                    &s_title.read(),
                                    &s_issue.read(),
                                ) {
                                    Ok(input) => {
                                        s_validation.set(None);
                                        if s_key.read().is_empty()
                                            || s_intent.read().as_ref() != Some(&input)
                                        {
                                            if s_held_uncertain
                                                && !s_key.read().is_empty()
                                                && s_intent
                                                    .read()
                                                    .as_ref()
                                                    .is_some_and(|prev| prev != &input)
                                            {
                                                s_validation.set(Some(
                                                    EDIT_AFTER_UNCERTAIN.to_owned(),
                                                ));
                                                return;
                                            }
                                            let next = s_seq.read().saturating_add(1);
                                            match mint("source", next) {
                                                Some(fresh) => {
                                                    s_seq.set(next);
                                                    s_key.set(fresh);
                                                }
                                                None => {
                                                    s_validation.set(Some(
                                                        ENTROPY_ERROR.to_owned(),
                                                    ));
                                                    return;
                                                }
                                            }
                                        }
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
    let mut validation = use_signal(|| None::<String>);
    let mut key = use_signal(String::new);
    let mut seq = use_signal(|| 0u64);
    let first = port.clone();
    let submit = use_resource(move || {
        let p = first.clone();
        async move {
            match intent.read().clone() {
                Some(input) => {
                    let held = key.read().clone();
                    p.create_ticket_with_key(&input, &held).await.map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let second = port.clone();
    let link_for_ws = link.clone();
    let workspace = use_resource(move || {
        let p = second.clone();
        let link_for_ws = link_for_ws.clone();
        async move {
            match link_for_ws {
                Ok(_) => p.ticket_workspace().await,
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
        let mut s = submit;
        s.restart();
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
                                            || intent.read().as_ref() != Some(&input)
                                        {
                                            if held_uncertain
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

#[allow(non_snake_case)]
pub fn SupportHome(port: Arc<dyn SupportPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let tickets = use_resource(move || {
        let p = first.clone();
        async move { p.list_tickets().await }
    });
    let second = port.clone();
    let incidents = use_resource(move || {
        let p = second.clone();
        async move { p.list_incidents().await }
    });
    let third = port.clone();
    let sessions = use_resource(move || {
        let p = third.clone();
        async move { p.session_workspace().await }
    });
    let fourth = port.clone();
    let sla = use_resource(move || {
        let p = fourth.clone();
        async move { p.sla_workspace().await }
    });
    let fifth = port.clone();
    let portal = use_resource(move || {
        let p = fifth.clone();
        async move { p.portal_workspace(None).await }
    });
    let sixth = port.clone();
    let teams = use_resource(move || {
        let p = sixth.clone();
        async move { p.service_team_options().await }
    });
    let seventh = port.clone();
    let policy_work = use_resource(move || {
        let p = seventh.clone();
        async move { p.sla_policy_work().await }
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
    let destinations: Vec<(&str, String, String)> = vec![
        ("Service desk", desk_value, desk_caption),
        ("Service cases", case_value, case_caption),
        ("Incidents", inc_value.clone(), inc_caption.clone()),
        ("Sessions", sess_value.clone(), sess_caption.clone()),
        ("SLA policies", sla_value.clone(), sla_caption.clone()),
        ("Policy reviews", pw_value.clone(), pw_caption.clone()),
        ("Customer access", portal_value.clone(), portal_caption.clone()),
        ("Service teams", team_value.clone(), team_caption.clone()),
    ];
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
                    for (label, value, caption) in destinations {
                        div { class: "sup-row",
                            span {
                                span { class: "sup-row-title", "{label}" }
                                span { class: "sup-row-sub", "{caption}" }
                            }
                            span { class: "sup-row-tag", "{value}" }
                        }
                    }
                }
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
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.ticket_workspace().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut q_status = use_signal(String::new);
    let mut q_query = use_signal(String::new);
    let mut q_page = use_signal(|| 0usize);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_ticket_detail(&id).await,
                None => Ok(None),
            }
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
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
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
                section { class: "sup-card", aria_label: "Ticket record",
                    h2 { class: "sup-h2", "Ticket {id}" }
                    match view((*got_record).as_ref()) {
                        View::Wait => rsx! { p { class: "sup-muted", "Loading…" } },
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! {
                            TicketDetailBlock {
                                key: "act-{detail.ticket.id}",
                                port: TicketPort(port.clone()),
                                detail: detail.clone(),
                                on_refresh: refresh.clone(),
                            }
                        },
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
pub fn DeskRecord(
    port: Arc<dyn SupportPort>,
    holding_slug: String,
    id: String,
) -> Element {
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

fn ticket_record_screen(
    port: Arc<dyn SupportPort>,
    holding_slug: String,
    id: String,
    kind: Kind,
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
                p.get_ticket_detail(&want).await
            }
        }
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
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) if kind.matches(&detail.ticket) => rsx! {
                        TicketDetailBlock {
                            key: "act-{detail.ticket.id}",
                            port: TicketPort(port.clone()),
                            detail: detail.clone(),
                            on_refresh: refresh.clone(),
                        }
                    },
                    View::Ready(Some(_)) => not_found(match kind {
                        Kind::Desk => "Desk ticket not found",
                        Kind::Case => "Case not found",
                        Kind::All => "Ticket not found",
                    }),
                    View::Ready(None) => not_found(match kind {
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
pub fn IncidentList(port: Arc<dyn SupportPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.incident_workspace().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut q_status = use_signal(String::new);
    let mut q_query = use_signal(String::new);
    let mut q_page = use_signal(|| 0usize);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_incident_detail(&id).await,
                None => Ok(None),
            }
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
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! {
                            IncidentDetailBlock {
                                key: "act-{detail.incident.id}",
                                port: TicketPort(port.clone()),
                                detail: detail.clone(),
                                on_refresh: refresh.clone(),
                            }
                        },
                        View::Ready(None) => not_found("Incident not found"),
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
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_incident_detail(&want).await
            }
        }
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
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! {
                        IncidentDetailBlock {
                            key: "act-{detail.incident.id}",
                            port: TicketPort(port.clone()),
                            detail: detail.clone(),
                            on_refresh: refresh.clone(),
                        }
                    },
                    View::Ready(None) => not_found("Incident not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn SessionList(port: Arc<dyn SupportPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.session_workspace().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut q_status = use_signal(String::new);
    let mut q_query = use_signal(String::new);
    let mut q_page = use_signal(|| 0usize);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_session_detail(&id).await,
                None => Ok(None),
            }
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
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(detail)) => rsx! {
                            SessionDetailBlock {
                                key: "act-{detail.session.id}",
                                port: TicketPort(port.clone()),
                                detail: detail.clone(),
                                on_refresh: refresh.clone(),
                            }
                        },
                        View::Ready(None) => not_found("Support session not found"),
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
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_session_detail(&want).await
            }
        }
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
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(detail)) => rsx! {
                        SessionDetailBlock {
                            key: "act-{detail.session.id}",
                            port: TicketPort(port.clone()),
                            detail: detail.clone(),
                            on_refresh: refresh.clone(),
                        }
                    },
                    View::Ready(None) => not_found("Support session not found"),
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn SlaList(port: Arc<dyn SupportPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.sla_workspace().await }
    });
    let mut q_status = use_signal(String::new);
    let mut q_query = use_signal(String::new);
    let mut q_page = use_signal(|| 0usize);
    let mut picked_case = use_signal(|| None::<String>);
    let second = port.clone();
    let case_record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked_case.read().clone();
            match want {
                Some(id) => p.get_ticket_detail(&id).await,
                None => Ok(None),
            }
        }
    });
    let mut w_queue = use_signal(String::new);
    let mut w_query = use_signal(String::new);
    let mut w_page = use_signal(|| 0usize);
    let mut picked_policy = use_signal(|| None::<String>);
    let third = port.clone();
    let policy_work = use_resource(move || {
        let p = third.clone();
        async move { p.sla_policy_work().await }
    });
    let fourth = port.clone();
    let policy_record = use_resource(move || {
        let p = fourth.clone();
        async move {
            let want = picked_policy.read().clone();
            match want {
                Some(id) => p.get_sla_policy(&id).await,
                None => Ok(None),
            }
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
                        View::Ready(Some(detail)) => rsx! {
                            {sla_policy_detail_block(port.clone(), detail.clone(), workspace.clone(), refresh.clone())}
                        },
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
                        View::Ready(Some(detail)) => rsx! {
                            TicketDetailBlock {
                                key: "sla-case-{detail.ticket.id}-v{detail.ticket.version}",
                                port: TicketPort(port.clone()),
                                detail: detail.clone(),
                                on_refresh: refresh.clone(),
                            }
                        },
                        View::Ready(None) => not_found("Case not found"),
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn SlaRecord(port: Arc<dyn SupportPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.is_empty() {
                Ok(None)
            } else {
                p.get_sla_policy(&want).await
            }
        }
    });
    let second = port.clone();
    let list = use_resource(move || {
        let p = second.clone();
        async move { p.sla_workspace().await }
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
                    View::Ready(Some(detail)) => rsx! {
                        {sla_policy_detail_block(port.clone(), detail.clone(), workspace.clone(), refresh.clone())}
                    },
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
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.portal_workspace(None).await }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut q_status = use_signal(String::new);
    let mut q_query = use_signal(String::new);
    let mut q_page = use_signal(|| 0usize);
    let second = port.clone();
    let record = use_resource(move || {
        let p = second.clone();
        async move {
            let want = picked.read().clone();
            match want {
                Some(id) => p.get_portal_binding(&id).await,
                None => Ok(None),
            }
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
                        View::Fail(error) => fail_block(error, retry_record),
                        View::Ready(Some(page)) => rsx! {
                            {portal_record_body(page, port.clone(), refresh.clone())}
                        },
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
    on_refresh: Callback<()>,
) -> Element {
    let binding = workspace.bindings.first();
    rsx! {
        if !workspace.schema_available {
            p { class: "sup-muted", role: "status", "Customer ticket access is not ready. Contact your administrator to finish setup." }
        } else if !workspace.available {
            p { class: "sup-muted", role: "status", "Ask an authorized Helpdesk colleague to prepare and review customer access." }
        } else if let Some(binding) = binding {
            PortalBindingPanels {
                key: "record-{binding.id}-v{binding.version}",
                port: TicketPort(port.clone()),
                binding: binding.clone(),
                on_refresh: on_refresh,
            }
        } else {
            {not_found("Customer access not found")}
        }
    }
}

#[allow(non_snake_case)]
pub fn PortalRecord(
    port: Arc<dyn SupportPort>,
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
                p.get_portal_binding(&want).await
            }
        }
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
                    View::Fail(error) => fail_block(error, retry),
                    View::Ready(Some(page)) => rsx! {
                        {portal_record_body(page, port.clone(), refresh.clone())}
                    },
                    View::Ready(None) => not_found("Customer access not found"),
                }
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
    let mut preview_intent = use_signal(|| None::<ServiceTeamInput>);
    let mut key = use_signal(String::new);
    let mut seq = use_signal(|| 0u64);
    let mut validation = use_signal(|| None::<String>);
    let edit_for_submit = editing_id.clone();
    let second = port.clone();
    let submit = use_resource(move || {
        let p = second.clone();
        let edit = edit_for_submit.clone();
        async move {
            match intent.read().clone() {
                Some(input) => {
                    let held = key.read().clone();
                    p.save_service_team_with_key(edit.as_deref(), &input, &held)
                        .await
                        .map(Some)
                }
                None => Ok(None),
            }
        }
    });
    let edit_for_preview = editing_id.clone();
    let third = port.clone();
    let preview = use_resource(move || {
        let p = third.clone();
        let edit = edit_for_preview.clone();
        async move {
            match preview_intent.read().clone() {
                Some(input) => p.preview_service_team(edit.as_deref(), &input).await.map(Some),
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
    let held_uncertain = matches!(&submit_error, Some(SupportError::Unavailable(_)));
    let retry_submit = Callback::new(move |_: ()| {
        validation.set(None);
        if held_uncertain {
            let mut s = submit;
            s.restart();
        } else {
            intent.set(None);
            key.set(String::new());
            let mut s = submit;
            s.restart();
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
                                class: "sup-input",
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
                                    let held = intent.read().clone();
                                    match held {
                                        Some(prev)
                                            if held_uncertain
                                                && !key.read().is_empty()
                                                && same_service_team_input(&input, &prev) =>
                                        {
                                            intent.set(Some(prev));
                                        }
                                        Some(prev)
                                            if held_uncertain
                                                && !key.read().is_empty()
                                                && !same_service_team_input(&input, &prev) =>
                                        {
                                            validation.set(Some(EDIT_AFTER_UNCERTAIN.to_owned()));
                                            return;
                                        }
                                        _ => {
                                            let next = seq.read().saturating_add(1);
                                            match mint("service-team-save", next) {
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
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move { p.service_team_options().await }
    });
    let mut picked = use_signal(|| None::<String>);
    let mut draft = use_signal(|| 0u64);
    let mut q_active = use_signal(String::new);
    let mut q_query = use_signal(String::new);
    let mut q_page = use_signal(|| 0usize);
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

#[allow(non_snake_case)]
pub fn ServiceTeamRecord(port: Arc<dyn SupportPort>, holding_slug: String, id: String) -> Element {
    let first = port.clone();
    let want = id.clone();
    let record = use_resource(move || {
        let p = first.clone();
        let want = want.clone();
        async move {
            if want.trim().is_empty() {
                Ok(None)
            } else {
                p.service_team_options().await.map(Some)
            }
        }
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
                match view((*got).as_ref()) {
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

    #[test]
    fn queue_window_slices_clamps_and_defaults_size() {
        let items: Vec<i32> = (1..=60).collect();
        let (page_items, page, pages) = queue_window(&items, 0, 25);
        assert_eq!(page_items.len(), 25);
        assert_eq!(page_items[0], 1);
        assert_eq!((page, pages), (0, 3));
        let (last, page, pages) = queue_window(&items, 99, 25);
        assert_eq!(last.len(), 10);
        assert_eq!(last[0], 51);
        assert_eq!((page, pages), (2, 3));
        let (defaulted, _, _) = queue_window(&items, 1, 0);
        assert_eq!(defaulted.len(), 25);
        assert_eq!(defaulted[0], 26);
        let (empty, page, pages) = queue_window::<i32>(&[], 4, 25);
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
    fn service_team_names_resolve_choices_with_id_fallback() {
        let options = team_options();
        assert_eq!(service_team_member_name(&options, "u7"), "Ann");
        assert_eq!(service_team_member_name(&options, "u9"), "u9");
        assert_eq!(service_team_node_name(&options, "br-1"), "Central branch");
        assert_eq!(service_team_node_name(&options, "br-9"), "br-9");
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
}
