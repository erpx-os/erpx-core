use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use dioxus::prelude::*;
use erpx_client::wire::{escape, valid_command_key};
use erpx_client::{Context, Transport};
use serde_json::Value;

use crate::intent_keys::{entropy_error, mint_key, scoped_stamp};
use crate::port::{
    CustomerError, command_headers, data_of, map_status, scoped_headers, stale_org_error,
};
use crate::support_request::{SupportIntent, support_key, support_note_error, supportable};
use crate::view_state::{DocPort, definitive_rejection, error_line, retryable};

const CSS: &str = include_str!("customer.css");
const SIGN_IN_TEXT: &str =
    "Sign-in required — your session has expired. Sign in again, then try again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TicketResponse {
    pub id: String,
    pub version: i64,
    pub message: String,
    pub published_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedFile {
    pub link_id: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ticket {
    pub id: String,
    pub ticket_id: String,
    pub subject: String,
    pub summary: String,
    pub customer_name: String,
    pub version: i64,
    pub expires_at: i64,
    pub response: Option<TicketResponse>,
    pub acknowledged_at: Option<i64>,
    pub shared_files: Vec<SharedFile>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TicketProjection {
    pub schema_available: bool,
    pub context_key: String,
    pub items: Vec<Ticket>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TicketAck {
    pub id: String,
    pub binding_id: String,
    pub response_id: String,
    pub response_version: i64,
    pub status: String,
    pub created_at: i64,
}

pub type TicketFut<'a, T> = Pin<Box<dyn Future<Output = Result<T, CustomerError>> + Send + 'a>>;

pub trait TicketPort: Send + Sync {
    fn list_tickets<'a>(&'a self) -> TicketFut<'a, TicketProjection>;
    fn acknowledge<'a>(
        &'a self,
        ticket: &'a Ticket,
        note: &'a str,
        key: &'a str,
    ) -> TicketFut<'a, TicketAck>;
    fn scope_stamp(&self) -> String {
        String::new()
    }
}

pub struct HttpTicketPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Arc<Mutex<Option<Context>>>,
    context_user: Arc<Mutex<Option<String>>>,
    generation: Arc<Mutex<u64>>,
    transport: T,
}

impl<T: Transport> HttpTicketPort<T> {
    pub fn new(
        base_url: impl Into<String>,
        holding_slug: impl Into<String>,
        headers: Vec<(String, String)>,
        transport: T,
    ) -> Self {
        Self {
            base: base_url.into().trim_end_matches('/').to_owned(),
            slug: holding_slug.into(),
            headers,
            context: Arc::new(Mutex::new(None)),
            context_user: Arc::new(Mutex::new(None)),
            generation: Arc::new(Mutex::new(0)),
            transport,
        }
    }

    pub fn with_context(self, context: Context) -> Self {
        match self.context.lock() {
            Ok(mut held) => *held = Some(context),
            Err(poisoned) => *poisoned.into_inner() = Some(context),
        }
        self
    }

    pub(crate) fn with_live(
        mut self,
        context: Arc<Mutex<Option<Context>>>,
        generation: Arc<Mutex<u64>>,
        context_user: Arc<Mutex<Option<String>>>,
    ) -> Self {
        self.context = context;
        self.generation = generation;
        self.context_user = context_user;
        self
    }

    fn held_context(&self) -> Option<Context> {
        match self.context.lock() {
            Ok(held) => held.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    fn generation(&self) -> u64 {
        match self.generation.lock() {
            Ok(held) => *held,
            Err(poisoned) => *poisoned.into_inner(),
        }
    }

    fn check_stamp(
        &self,
        stamp: &(u64, Option<Context>, Option<String>),
    ) -> Result<(), CustomerError> {
        let generation = match self.generation.lock() {
            Ok(held) => held,
            Err(poisoned) => poisoned.into_inner(),
        };
        let user = match self.context_user.lock() {
            Ok(held) => held,
            Err(poisoned) => poisoned.into_inner(),
        };
        let context = match self.context.lock() {
            Ok(held) => held,
            Err(poisoned) => poisoned.into_inner(),
        };
        if *generation == stamp.0 && *context == stamp.1 && *user == stamp.2 {
            Ok(())
        } else {
            Err(stale_org_error())
        }
    }

    fn stamp_headers(&self) -> ((u64, Option<Context>, Option<String>), Vec<(String, String)>) {
        let generation = match self.generation.lock() {
            Ok(held) => held,
            Err(poisoned) => poisoned.into_inner(),
        };
        let user = match self.context_user.lock() {
            Ok(held) => held,
            Err(poisoned) => poisoned.into_inner(),
        };
        let context = match self.context.lock() {
            Ok(held) => held,
            Err(poisoned) => poisoned.into_inner(),
        };
        let headers = scoped_headers(&self.headers, context.as_ref(), user.as_deref());
        ((*generation, context.clone(), user.clone()), headers)
    }

    pub fn scope_stamp(&self) -> String {
        let held = self.held_context();
        let company = held.as_ref().map(|context| context.company()).unwrap_or("");
        let assignment = held
            .as_ref()
            .map(|context| context.assignment())
            .unwrap_or("");
        let revision = held.as_ref().map(|context| context.revision()).unwrap_or(0);
        let version = held
            .as_ref()
            .map(|context| context.assignment_version())
            .unwrap_or(0);
        let branch = held
            .as_ref()
            .and_then(|context| context.branch())
            .unwrap_or("");
        let department = held
            .as_ref()
            .and_then(|context| context.department())
            .unwrap_or("");
        [
            self.slug.clone(),
            company.to_owned(),
            assignment.to_owned(),
            revision.to_string(),
            version.to_string(),
            branch.to_owned(),
            department.to_owned(),
            self.generation().to_string(),
        ]
        .join("\u{1f}")
    }

    fn tickets_url(&self) -> String {
        format!(
            "{}/api/customer-portal/{}/tickets",
            self.base,
            escape(&self.slug)
        )
    }

    fn check_slug(&self) -> Result<(), CustomerError> {
        if self.slug.is_empty() {
            return Err(CustomerError::Invalid("holding slug is required".into()));
        }
        Ok(())
    }
}

impl<T: Transport + Send + Sync> TicketPort for HttpTicketPort<T> {
    fn scope_stamp(&self) -> String {
        HttpTicketPort::scope_stamp(self)
    }

    fn list_tickets<'a>(&'a self) -> TicketFut<'a, TicketProjection> {
        Box::pin(async move {
            self.check_slug()?;
            let (stamp, headers) = self.stamp_headers();
            let reply = self.transport.get(&self.tickets_url(), &headers);
            self.check_stamp(&stamp)?;
            let reply = reply.map_err(CustomerError::Unavailable)?;
            if (200..300).contains(&reply.status) {
                return parse_projection(&reply.body);
            }
            Err(map_status(reply.status, &reply.body))
        })
    }

    fn acknowledge<'a>(
        &'a self,
        ticket: &'a Ticket,
        note: &'a str,
        key: &'a str,
    ) -> TicketFut<'a, TicketAck> {
        Box::pin(async move {
            self.check_slug()?;
            let input = ack_input(ticket, note, key)?;
            let (stamp, mut base) = self.stamp_headers();
            base.retain(|(name, _)| !name.eq_ignore_ascii_case("idempotency-key"));
            let headers = command_headers(base, key);
            let url = format!(
                "{}/{}/acknowledgements",
                self.tickets_url(),
                escape(&ticket.id)
            );
            let reply = self.transport.post(&url, &headers, &input);
            self.check_stamp(&stamp)?;
            let reply = reply.map_err(CustomerError::Unavailable)?;
            if (200..300).contains(&reply.status) {
                return parse_ack(&reply.body, ticket, key);
            }
            Err(map_status(reply.status, &reply.body))
        })
    }
}

pub fn ack_input(ticket: &Ticket, note: &str, key: &str) -> Result<String, CustomerError> {
    let bad = |message: &str| CustomerError::Invalid(message.to_owned());
    if !valid_command_key(key) {
        return Err(bad("Use a valid Idempotency-Key for this action."));
    }
    if ticket.id.is_empty() || ticket.id.len() > 200 || ticket.id.chars().any(char::is_control) {
        return Err(bad(
            "Ticket access is missing. Refresh the tickets, then try again.",
        ));
    }
    if ticket.version < 1 {
        return Err(bad(
            "Ticket access version is missing. Refresh the tickets, then try again.",
        ));
    }
    if ticket.acknowledged_at.is_some() {
        return Err(CustomerError::Conflict(
            "This response has already been acknowledged.".into(),
        ));
    }
    let Some(response) = ticket.response.as_ref() else {
        return Err(bad("The company has not published a response yet."));
    };
    if response.id.is_empty() || response.version < 1 {
        return Err(bad(
            "Refresh the tickets, then review the exact response again.",
        ));
    }
    let note = note.trim();
    if note.chars().count() > 500 || note.chars().any(char::is_control) {
        return Err(bad("Record a note of at most 500 characters."));
    }
    Ok(serde_json::json!({
        "expectedBindingVersion": ticket.version,
        "responseId": response.id,
        "responseVersion": response.version,
        "note": note
    })
    .to_string())
}

fn present_text(row: &Value, key: &str, max: usize) -> Option<String> {
    let value = row.get(key)?.as_str()?;
    if value.is_empty() || value.len() > max || value.chars().any(char::is_control) {
        return None;
    }
    Some(value.to_owned())
}

fn present_body(row: &Value, key: &str, max: usize) -> Option<String> {
    let value = row.get(key)?.as_str()?;
    let invalid = value
        .chars()
        .any(|ch| ch.is_control() && ch != '\n' && ch != '\t');
    if value.is_empty() || value.len() > max || invalid {
        return None;
    }
    Some(value.to_owned())
}

fn instant(row: &Value, key: &str) -> Option<i64> {
    row.get(key)?.as_i64().filter(|value| *value >= 0)
}

fn version(row: &Value, key: &str) -> Option<i64> {
    row.get(key)?.as_i64().filter(|value| *value >= 1)
}

pub fn parse_projection(body: &str) -> Result<TicketProjection, CustomerError> {
    let bad = || CustomerError::Unavailable("invalid support ticket projection".into());
    let data = data_of(body)?;
    let schema_available = data
        .get("schemaAvailable")
        .and_then(Value::as_bool)
        .ok_or_else(bad)?;
    let context_key = present_text(&data, "contextKey", 64).ok_or_else(bad)?;
    if context_key.len() != 64
        || !context_key
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(bad());
    }
    let rows = data
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(bad)?;
    let mut items = Vec::new();
    for row in rows {
        items.push(parse_ticket(row).ok_or_else(bad)?);
    }
    if items
        .iter()
        .any(|seen| items.iter().filter(|item| item.id == seen.id).count() > 1)
    {
        return Err(bad());
    }
    Ok(TicketProjection {
        schema_available,
        context_key,
        items,
    })
}

fn parse_ticket(row: &Value) -> Option<Ticket> {
    let id = present_text(row, "id", 200)?;
    let ticket_id = present_text(row, "ticketId", 200)?;
    let subject = present_text(row, "subject", 1000)?;
    let summary = present_body(row, "summary", 10_000)?;
    let customer_name = present_text(row, "customerName", 500)?;
    let response = match row.get("response") {
        Some(Value::Null) | None => None,
        Some(value) => Some(TicketResponse {
            id: present_text(value, "id", 200)?,
            version: version(value, "version")?,
            message: present_body(value, "message", 10_000)?,
            published_at: instant(value, "publishedAt")?,
        }),
    };
    let acknowledged_at = match row.get("acknowledgedAt") {
        Some(Value::Null) | None => None,
        _ => Some(instant(row, "acknowledgedAt")?),
    };
    let mut shared_files = Vec::new();
    match row.get("sharedFiles") {
        Some(Value::Null) | None => {}
        Some(Value::Array(files)) => {
            for file in files {
                if file.get("previewAvailable").and_then(Value::as_bool) != Some(true) {
                    return None;
                }
                let link_id = present_text(file, "linkId", 200)?;
                if shared_files
                    .iter()
                    .any(|seen: &SharedFile| seen.link_id == link_id)
                {
                    return None;
                }
                shared_files.push(SharedFile {
                    link_id,
                    label: present_text(file, "label", 500)?,
                });
            }
        }
        Some(_) => return None,
    }
    Some(Ticket {
        id,
        ticket_id,
        subject,
        summary,
        customer_name,
        version: version(row, "version")?,
        expires_at: instant(row, "expiresAt")?,
        response,
        acknowledged_at,
        shared_files,
    })
}

pub fn parse_ack(body: &str, ticket: &Ticket, key: &str) -> Result<TicketAck, CustomerError> {
    let bad = || CustomerError::Unavailable("invalid ticket acknowledgement".into());
    let data = data_of(body)?;
    let Some(response) = ticket.response.as_ref() else {
        return Err(bad());
    };
    let ack = TicketAck {
        id: present_text(&data, "id", 300).ok_or_else(bad)?,
        binding_id: present_text(&data, "bindingId", 200).ok_or_else(bad)?,
        response_id: present_text(&data, "responseId", 200).ok_or_else(bad)?,
        response_version: version(&data, "responseVersion").ok_or_else(bad)?,
        status: present_text(&data, "status", 64).ok_or_else(bad)?,
        created_at: instant(&data, "createdAt").ok_or_else(bad)?,
    };
    if ack.id != format!("support-portal-ack-{key}")
        || ack.binding_id != ticket.id
        || ack.response_id != response.id
        || ack.response_version != response.version
        || ack.status != "acknowledged"
    {
        return Err(bad());
    }
    Ok(ack)
}

pub fn find_ticket<'a>(projection: &'a TicketProjection, binding_id: &str) -> Option<&'a Ticket> {
    projection.items.iter().find(|item| item.id == binding_id)
}

pub fn ack_receipt_matches(
    intent: &AckIntent,
    receipt: &TicketAck,
    page: &TicketProjection,
    current: &Ticket,
) -> bool {
    intent.context_key == page.context_key
        && receipt.binding_id == intent.ticket.id
        && current.id == intent.ticket.id
        && intent
            .ticket
            .response
            .as_ref()
            .is_some_and(|r| r.id == receipt.response_id && r.version == receipt.response_version)
        && current
            .response
            .as_ref()
            .is_some_and(|r| r.id == receipt.response_id && r.version == receipt.response_version)
}

pub fn format_day(epoch_ms: i64) -> String {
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AckIntent {
    pub ticket: Ticket,
    pub context_key: String,
    pub stamp: String,
    pub note: String,
    pub key: String,
}

pub fn ticket_row_sub(ticket: &Ticket) -> String {
    if ticket.acknowledged_at.is_some() {
        "Acknowledged".to_owned()
    } else if ticket.response.is_some() {
        "Response published".to_owned()
    } else {
        "Awaiting response".to_owned()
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

#[allow(non_snake_case)]
pub fn TicketList(port: Arc<dyn TicketPort>, holding_slug: String) -> Element {
    TicketPortal(port, holding_slug, None)
}

#[allow(non_snake_case)]
pub fn TicketRecord(
    port: Arc<dyn TicketPort>,
    holding_slug: String,
    binding_id: String,
) -> Element {
    TicketPortal(port, holding_slug, Some(binding_id))
}

#[allow(non_snake_case)]
fn TicketPortal(
    port: Arc<dyn TicketPort>,
    holding_slug: String,
    initial: Option<String>,
) -> Element {
    let scope = use_signal(|| (port.clone(), port.scope_stamp()));
    let list = use_resource(move || async move {
        let (p, stamp) = scope.read().clone();
        let outcome = p.list_tickets().await;
        let outcome = if stamp != p.scope_stamp() {
            Err(crate::port::stale_org_error())
        } else {
            outcome
        };
        (p, stamp, outcome)
    });
    let mut picked = use_signal(|| initial.clone());
    let mut note = use_signal(String::new);
    let mut ack_intent = use_signal(|| None::<AckIntent>);
    let mut ack_local = use_signal(|| None::<CustomerError>);
    let current_scope = { scope.read().clone() };
    let current_stamp = port.scope_stamp();
    if current_scope.1 != current_stamp {
        let mut next_scope = scope;
        next_scope.set((port.clone(), current_stamp));
        let mut next_picked = picked;
        next_picked.set(initial.clone());
        let mut next_note = note;
        next_note.set(String::new());
        let mut next_intent = ack_intent;
        next_intent.set(None);
        let mut next_local = ack_local;
        next_local.set(None);
    }
    let ack_submit = use_resource(move || async move {
        let (p, stamp) = scope.read().clone();
        match ack_intent.read().clone() {
            Some(intent) => {
                let outcome = p
                    .acknowledge(&intent.ticket, &intent.note, &intent.key)
                    .await;
                if stamp != intent.stamp || stamp != p.scope_stamp() {
                    Err(crate::port::stale_org_error())
                } else {
                    outcome.map(Some)
                }
            }
            None => Ok(None),
        }
    });
    let got = list.read();
    let fresh_list = match (*got).as_ref() {
        Some((_seen_port, seen_stamp, outcome)) if *seen_stamp == port.scope_stamp() => {
            Some(outcome)
        }
        _ => None,
    };
    let projection: Option<TicketProjection> =
        fresh_list.and_then(|r| r.as_ref().ok()).cloned();
    let list_error = fresh_list.and_then(|r| r.as_ref().err().cloned());
    let waiting = fresh_list.is_none();
    let want = picked.read().clone();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let reload = Callback::new(move |_: ()| {
        ack_intent.set(None);
        ack_local.set(None);
        note.set(String::new());
        let mut a = ack_submit;
        a.restart();
        let mut l = list;
        l.restart();
    });
    let retry_ack = Callback::new(move |_: ()| {
        let mut a = ack_submit;
        a.restart();
    });
    let submit_ack = {
        let port = port.clone();
        let source = list;
        Callback::new(move |_: ()| {
            let snapshot = source.read();
            let Some((_seen_port, seen_stamp, current)) = (*snapshot).as_ref() else {
                return;
            };
            if *seen_stamp != port.scope_stamp() {
                return;
            }
            let Some(current) = current.as_ref().ok().cloned() else {
                return;
            };
            let Some(id) = picked.read().clone() else {
                return;
            };
            let Some(ticket) = find_ticket(&current, &id).cloned() else {
                ack_local.set(Some(CustomerError::NotFound));
                return;
            };
            let Some(key) = mint_key("ack") else {
                ack_local.set(Some(CustomerError::Unavailable(
                    "Secure request key is unavailable. Reload the page, then try again."
                        .to_owned(),
                )));
                return;
            };
            let note_value = note.read().clone();
            if let Err(error) = ack_input(&ticket, &note_value, &key) {
                ack_local.set(Some(error));
                return;
            }
            ack_intent.set(Some(AckIntent {
                ticket,
                context_key: current.context_key.clone(),
                stamp: seen_stamp.clone(),
                note: note_value,
                key,
            }));
            ack_local.set(None);
            let mut a = ack_submit;
            a.restart();
        })
    };
    let intent = ack_intent.read().clone();
    let got_ack = ack_submit.read();
    let ack_error_raw = (*got_ack).as_ref().and_then(|r| r.as_ref().err().cloned());
    let ack_receipt: Option<TicketAck> = (*got_ack)
        .as_ref()
        .and_then(|r| r.as_ref().ok())
        .and_then(|v| v.clone());
    let ack_sending = intent.is_some() && (*got_ack).is_none();
    let note_value = note.read().clone();
    let ack_local_error = ack_local.read().clone();
    let current_ticket = match (&projection, &want) {
        (Some(page), Some(id)) => find_ticket(page, id).cloned(),
        _ => None,
    };
    let ack_error = match (&intent, &current_ticket) {
        (Some(i), Some(t)) if i.ticket.id == t.id => ack_error_raw,
        _ => None,
    };
    let ack_matches = match (&intent, &ack_receipt, &projection, &current_ticket) {
        (Some(i), Some(receipt), Some(page), Some(current)) => {
            ack_receipt_matches(i, receipt, page, current)
        }
        _ => false,
    };
    let loading = "Loading…".to_owned();
    rsx! {
        div { class: "cus-root",
            style { "{CSS}" }
            {head("Support tickets", &holding_slug)}
            p { class: "cus-muted",
                "Only the public case summary and responses explicitly approved for your verified account appear here. Staff notes and original private files are not shared."
            }
            section { class: "cus-card", aria_label: "Support tickets",
                h2 { class: "cus-h2", "Support tickets" }
                if projection.as_ref().is_some_and(|page| !page.schema_available) {
                    p { class: "cus-muted", role: "status",
                        "Support ticket access is not ready. Contact your administrator to finish setup."
                    }
                }
                if waiting {
                    p { class: "cus-muted", "{loading}" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list)}
                }
                if let Some(page) = &projection {
                    if page.items.is_empty() {
                        div { class: "cus-empty",
                            p { class: "cus-empty-title", "No support tickets yet" }
                            p { class: "cus-muted",
                                if page.schema_available {
                                    "No support tickets have been approved for this verified account."
                                } else {
                                    "Approved support tickets will appear here."
                                }
                            }
                        }
                    }
                    div { class: "cus-rows",
                        for ticket in page.items.clone() {
                            button {
                                key: "{ticket.id}",
                                class: if want.as_ref() == Some(&ticket.id) { "cus-row cus-row-active" } else { "cus-row" },
                                aria_pressed: if want.as_ref() == Some(&ticket.id) { "true" } else { "false" },
                                onclick: move |_| {
                                    ack_intent.set(None);
                                    ack_local.set(None);
                                    note.set(String::new());
                                    picked.set(Some(ticket.id.clone()));
                                },
                                span {
                                    span { class: "cus-row-title", "{ticket.subject}" }
                                    span { class: "cus-row-sub", "{ticket.customer_name} · {ticket_row_sub(&ticket)}" }
                                }
                                span { class: "cus-row-amount", "{format_day(ticket.expires_at)}" }
                            }
                        }
                    }
                }
            }
            if want.is_some() && projection.is_some() && current_ticket.is_none() {
                section { class: "cus-card", aria_label: "Support ticket",
                    div { class: "cus-empty",
                        p { class: "cus-empty-title", "Ticket not found" }
                        p { class: "cus-muted", "This ticket is not approved for your verified account, or it may belong to another holding." }
                    }
                }
            }
            if let Some(ticket) = &current_ticket {
                section { class: "cus-card", aria_label: "Support ticket detail",
                    h2 { class: "cus-h2", "{ticket.subject}" }
                    dl { class: "cus-fields",
                        div { class: "cus-field",
                            dt { "Customer" }
                            dd { "{ticket.customer_name}" }
                        }
                        div { class: "cus-field",
                            dt { "Access expires" }
                            dd { "{format_day(ticket.expires_at)}" }
                        }
                    }
                    p { class: "cus-support-label", "Summary" }
                    p { "{ticket.summary}" }
                    if !ticket.shared_files.is_empty() {
                        p { class: "cus-support-label", "Approved file previews" }
                        for file in ticket.shared_files.iter() {
                            p { class: "cus-muted", key: "{file.link_id}", "{file.label} · sanitized preview" }
                        }
                    }
                    { match &ticket.response {
                        Some(response) => rsx! {
                            p { class: "cus-support-label", "Company response · revision {response.version}" }
                            p { "{response.message}" }
                            p { class: "cus-muted", "Published {format_day(response.published_at)}" }
                            if let Some(acknowledged_at) = ticket.acknowledged_at {
                                p { class: "cus-muted", "Acknowledged {format_day(acknowledged_at)}" }
                            }
                            if ack_matches {
                                if let Some(receipt) = &ack_receipt {
                                    p { class: "cus-muted", role: "status",
                                        "Your acknowledgement of response revision {receipt.response_version} was recorded on {format_day(receipt.created_at)}."
                                    }
                                }
                                button {
                                    class: "cus-btn cus-btn-ghost",
                                    onclick: move |_| reload.call(()),
                                    "Refresh tickets"
                                }
                            } else if ticket.acknowledged_at.is_none() {
                                p { class: "cus-muted",
                                    "This records your acknowledgement of this exact published response. It does not close the staff support ticket."
                                }
                                label { class: "cus-support-label", r#for: "tkt-ack-note", "Optional acknowledgement note" }
                                textarea {
                                    id: "tkt-ack-note",
                                    class: "cus-input",
                                    rows: "3",
                                    maxlength: "500",
                                    value: "{note_value}",
                                    disabled: ack_sending,
                                    oninput: move |event| note.set(event.value()),
                                }
                                div { class: "cus-ack-actions",
                                    button {
                                        class: "cus-btn",
                                        disabled: ack_sending || intent.is_some(),
                                        onclick: move |_| submit_ack.call(()),
                                        "Acknowledge response revision {response.version}"
                                    }
                                    if intent.is_some() && ack_sending {
                                        span { class: "cus-muted", "Recording…" }
                                    }
                                }
                                if let Some(error) = &ack_local_error {
                                    p { class: "cus-error", role: "alert", "{error_line(error)}" }
                                }
                                if let Some(error) = &ack_error {
                                    {fail_block(error, retry_ack)}
                                    if !retryable(error) {
                                        button {
                                            class: "cus-btn cus-btn-ghost",
                                            onclick: move |_| reload.call(()),
                                            "Reload tickets"
                                        }
                                    }
                                }
                            }
                        },
                        None => rsx! {
                            p { class: "cus-muted", "The company has not published a response yet." }
                        },
                    } }
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct CreateIntent {
    command: SupportIntent,
    stamp: String,
}

#[allow(non_snake_case)]
pub fn TicketCreate(port: Arc<dyn crate::port::CustomerPort>) -> Element {
    let stamp = scoped_stamp(&port);
    rsx! {
        TicketCreateEntry { key: "{stamp}", customer: DocPort(port) }
    }
}

#[component]
fn TicketCreateEntry(customer: DocPort) -> Element {
    let mut opened = use_signal(|| false);
    rsx! {
        if *opened.read() {
            TicketCreateForm { customer }
        } else {
            button {
                class: "cus-btn",
                r#type: "button",
                onclick: move |_| opened.set(true),
                "New support request"
            }
        }
    }
}

#[component]
fn TicketCreateForm(customer: DocPort) -> Element {
    let stamp_now = scoped_stamp(&customer.0);
    let source = use_signal(|| (customer.0.clone(), stamp_now.clone()));
    let docs = use_resource(move || async move {
        let (p, stamp) = source.read().clone();
        let result = p.list_docs().await;
        let outcome = if scoped_stamp(&p) == stamp { result } else { Err(stale_org_error()) };
        (stamp, outcome)
    });
    let mut picked = use_signal(|| None::<String>);
    let mut note = use_signal(String::new);
    let mut intent = use_signal(|| None::<CreateIntent>);
    let mut local = use_signal(|| None::<CustomerError>);
    let submit = use_resource(move || async move {
        let Some(current) = intent.read().clone() else {
            return Ok(None);
        };
        let (p, stamp) = source.read().clone();
        if current.stamp != stamp || scoped_stamp(&p) != stamp {
            return Err(stale_org_error());
        }
        let command = &current.command;
        let result = p.request_support(&command.doc, &command.note, &command.key).await;
        if scoped_stamp(&p) != stamp {
            return Err(stale_org_error());
        }
        let created = result?;
        if created.binding_id != command.doc.id || created.order_id != command.doc.order_id
            || created.action != "request_support" || created.status != "recorded"
        {
            return Err(CustomerError::Unavailable("Invalid support request receipt.".into()));
        }
        Ok(Some((command.key.clone(), created)))
    });
    let got_docs = docs.read();
    let fresh_docs = match (*got_docs).as_ref() {
        Some((seen_stamp, outcome)) if *seen_stamp == stamp_now => Some(outcome),
        _ => None,
    };
    let targets: Vec<crate::port::Doc> = fresh_docs
        .and_then(|round| round.as_ref().ok())
        .map(|page| {
            page.items
                .iter()
                .filter(|doc| supportable(doc))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let docs_error = fresh_docs.and_then(|round| round.as_ref().err().cloned());
    let current_intent = intent.read().clone();
    let got_submit = submit.read();
    let submit_error = match (&current_intent, (*got_submit).as_ref()) {
        (Some(cur), Some(Err(error))) if cur.stamp == stamp_now => Some(error.clone()),
        _ => None,
    };
    let receipt = match (&current_intent, (*got_submit).as_ref()) {
        (Some(cur), Some(Ok(Some((key, created)))))
            if cur.stamp == stamp_now && key == &cur.command.key =>
        {
            Some(created.clone())
        }
        _ => None,
    };
    let sending = current_intent.is_some() && (*got_submit).is_none() && receipt.is_none();
    let note_value = note.read().clone();
    let note_error = support_note_error(&note_value);
    let picked_id = picked.read().clone();
    let local_error = local.read().clone();
    let retry_docs = Callback::new(move |_: ()| {
        let mut round = docs;
        round.restart();
    });
    let retry_submit = Callback::new(move |_: ()| {
        let mut round = submit;
        round.restart();
    });
    let choose_again = Callback::new(move |_: ()| {
        intent.set(None);
        local.set(None);
        picked.set(None);
        note.set(String::new());
        let mut refresh = docs;
        refresh.restart();
        let mut round = submit;
        round.restart();
    });
    let submit_create = {
        let source = docs;
        let port = customer.0.clone();
        let stamp = stamp_now.clone();
        Callback::new(move |_: ()| {
            if intent.read().is_some() {
                return;
            }
            let Some(id) = picked.read().clone() else {
                return;
            };
            let snapshot = source.read();
            let Some((seen_stamp, current)) = (*snapshot).as_ref() else {
                return;
            };
            if *seen_stamp != stamp || scoped_stamp(&port) != stamp {
                return;
            }
            let Some(doc) = current
                .as_ref()
                .ok()
                .and_then(|page| page.items.iter().find(|doc| doc.id == id))
                .filter(|doc| supportable(doc))
                .cloned()
            else {
                local.set(Some(CustomerError::Invalid(
                    "Choose the document this support ticket is about, then try again."
                        .to_owned(),
                )));
                return;
            };
            let note = note.read().trim().to_owned();
            if let Some(message) = support_note_error(&note) {
                local.set(Some(CustomerError::Invalid(message)));
                return;
            }
            let Some(key) = support_key() else {
                local.set(Some(entropy_error()));
                return;
            };
            intent.set(Some(CreateIntent {
                command: SupportIntent { doc, note, key, sets: Vec::new() },
                stamp: stamp.clone(),
            }));
            local.set(None);
        })
    };
    rsx! {
        div { class: "cus-card", aria_label: "New support request",
            h3 { class: "cus-h2", "New support request" }
            p { class: "cus-muted",
                "Choose an open document and describe what you need. Open the document to follow the response."
            }
            if fresh_docs.is_none() && receipt.is_none() {
                p { class: "cus-muted", "Loading documents…" }
            }
            if let Some(error) = &docs_error {
                { fail_block(error, retry_docs) }
            }
            if receipt.is_none()
                && docs_error.is_none()
                && fresh_docs.is_some()
                && targets.is_empty()
            {
                p { class: "cus-muted", "No open document is available for a new support request." }
            }
            if let Some(created) = &receipt {
                p { class: "cus-muted", role: "status",
                    "Support request {created.id} was recorded on {format_day(created.created_at)}. Open the document to view replies."
                }
                div { class: "cus-ack-actions",
                    button {
                        class: "cus-btn cus-btn-ghost",
                        type: "button",
                        onclick: move |_| choose_again.call(()),
                        "Create another"
                    }
                }
            } else if !targets.is_empty() {
                p { class: "cus-support-label", "Document this ticket is about" }
                div { class: "cus-rows",
                    for doc in targets.clone() {
                        button {
                            key: "{doc.id}",
                            class: if picked_id.as_ref() == Some(&doc.id) { "cus-row cus-row-active" } else { "cus-row" },
                            aria_pressed: if picked_id.as_ref() == Some(&doc.id) { "true" } else { "false" },
                            disabled: sending || current_intent.is_some(),
                            onclick: move |_| {
                                local.set(None);
                                picked.set(Some(doc.id.clone()));
                            },
                            span {
                                span { class: "cus-row-title", "{doc.number}" }
                                span { class: "cus-row-sub", "{doc.kind} · {doc.state}" }
                            }
                        }
                    }
                }
                label { class: "cus-support-label", r#for: "tkt-create-note", "What do you need help with?" }
                textarea {
                    id: "tkt-create-note",
                    class: "cus-input",
                    rows: "3",
                    maxlength: "500",
                    value: "{note_value}",
                    disabled: sending || current_intent.is_some(),
                    oninput: move |event| note.set(event.value()),
                }
                if let Some(message) = note_error.as_ref().filter(|_| !note_value.trim().is_empty()) {
                    p { class: "cus-error", role: "alert", "{message}" }
                }
                div { class: "cus-ack-actions",
                    button {
                        class: "cus-btn",
                        type: "button",
                        disabled: sending
                            || current_intent.is_some()
                            || picked_id.is_none()
                            || note_error.is_some(),
                        onclick: move |_| submit_create.call(()),
                        "Request support"
                    }
                    if sending {
                        span { class: "cus-muted", "Creating…" }
                    }
                }
                if let Some(error) = &local_error {
                    p { class: "cus-error", role: "alert", "{error_line(error)}" }
                }
                if let Some(error) = &submit_error {
                    { fail_block(error, retry_submit) }
                    if definitive_rejection(error) {
                        button {
                            class: "cus-btn cus-btn-ghost",
                            type: "button",
                            onclick: move |_| choose_again.call(()),
                            "Choose document again"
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
    use erpx_client::TransportResponse;
    use std::collections::VecDeque;
    use std::sync::Mutex;

    const KEY: &str = "ack0123456789abcdef0123456789abcdef";
    const CTX_KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[derive(Default)]
    struct Script {
        replies: Mutex<VecDeque<(u16, String)>>,
        calls: Mutex<Vec<(String, String, Vec<(String, String)>, String)>>,
    }

    impl Script {
        fn push(&self, status: u16, body: &str) {
            self.replies
                .lock()
                .unwrap()
                .push_back((status, body.to_owned()));
        }
        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
            self.calls.lock().unwrap().clone()
        }
        fn next(
            &self,
            method: &str,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.calls.lock().unwrap().push((
                method.to_owned(),
                url.to_owned(),
                headers.to_vec(),
                body.to_owned(),
            ));
            self.replies
                .lock()
                .unwrap()
                .pop_front()
                .map(|(status, body)| TransportResponse { status, body })
                .ok_or_else(|| "no scripted reply".to_owned())
        }
    }

    impl Transport for Script {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.next("GET", url, headers, "")
        }
        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.next("POST", url, headers, body)
        }
        fn patch(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.next("PATCH", url, headers, body)
        }
    }

    struct Bump {
        generation: Arc<Mutex<u64>>,
        reply: (u16, String),
    }

    impl Transport for Bump {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            *self.generation.lock().unwrap() += 1;
            Ok(TransportResponse {
                status: self.reply.0,
                body: self.reply.1.clone(),
            })
        }
        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            *self.generation.lock().unwrap() += 1;
            Ok(TransportResponse {
                status: self.reply.0,
                body: self.reply.1.clone(),
            })
        }
        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            *self.generation.lock().unwrap() += 1;
            Ok(TransportResponse {
                status: self.reply.0,
                body: self.reply.1.clone(),
            })
        }
    }

    struct ActorSwap {
        context_user: Arc<Mutex<Option<String>>>,
        swapped: Option<String>,
        swap: bool,
        status: u16,
        body: String,
        transport_error: Option<String>,
    }

    impl ActorSwap {
        fn reply(&self) -> Result<TransportResponse, String> {
            if self.swap {
                *self.context_user.lock().unwrap() = self.swapped.clone();
            }
            if let Some(error) = &self.transport_error {
                return Err(error.clone());
            }
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }
    }

    impl Transport for ActorSwap {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.reply()
        }
        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            self.reply()
        }
        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            self.reply()
        }
    }

    fn actor_swap_port(
        swap: bool,
        status: u16,
        body: &str,
        transport_error: Option<&str>,
    ) -> HttpTicketPort<ActorSwap> {
        let shared_user = Arc::new(Mutex::new(Some("usr-old-7d2e".to_owned())));
        HttpTicketPort::new(
            "https://api.example.test",
            "acme",
            stored_headers(),
            ActorSwap {
                context_user: shared_user.clone(),
                swapped: Some("usr-new-51ab".to_owned()),
                swap,
                status,
                body: body.to_owned(),
                transport_error: transport_error.map(str::to_owned),
            },
        )
        .with_live(
            Arc::new(Mutex::new(Some(held_context()))),
            Arc::new(Mutex::new(0u64)),
            shared_user,
        )
    }

    fn futures_block<F: std::future::Future>(future: F) -> F::Output {
        use std::task::{Context as TaskContext, Poll};
        let waker = std::task::Waker::noop().clone();
        let mut context = TaskContext::from_waker(&waker);
        let mut future = Box::pin(future);
        loop {
            match future.as_mut().poll(&mut context) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    fn item_value() -> Value {
        serde_json::json!({
            "id": "bind-1",
            "ticketId": "T-100",
            "subject": "Delivery question",
            "summary": "Where is my parcel?\nThanks.",
            "customerName": "Ada Lovelace",
            "version": 2,
            "expiresAt": 1_800_000_000_000_i64,
            "response": {
                "id": "resp-1",
                "version": 3,
                "message": "We fixed it.\nSee details.",
                "publishedAt": 1_700_000_000_000_i64
            },
            "acknowledgedAt": null,
            "sharedFiles": [
                {"linkId": "link-1", "label": "Photo", "previewAvailable": true}
            ]
        })
    }

    fn sample_ticket() -> Ticket {
        parse_ticket(&item_value()).unwrap()
    }

    fn projection_body(items: Vec<Value>) -> String {
        serde_json::json!({
            "data": {"schemaAvailable": true, "contextKey": CTX_KEY, "items": items}
        })
        .to_string()
    }

    fn ack_body(key: &str) -> String {
        serde_json::json!({
            "data": {
                "id": format!("support-portal-ack-{key}"),
                "bindingId": "bind-1",
                "responseId": "resp-1",
                "responseVersion": 3,
                "status": "acknowledged",
                "createdAt": 1_700_000_100_000_i64
            }
        })
        .to_string()
    }

    fn held_context() -> Context {
        Context::new(
            "co-real",
            "asg-real",
            3,
            2,
            Some("main".to_owned()),
            Some("support".to_owned()),
        )
        .unwrap()
    }

    fn stored_headers() -> Vec<(String, String)> {
        vec![
            (
                "authorization".to_owned(),
                "Bearer session-token".to_owned(),
            ),
            ("x-erpx-context-company".to_owned(), "co-spoof".to_owned()),
            (
                "x-erpx-context-assignment".to_owned(),
                "asg-spoof".to_owned(),
            ),
            (
                "x-erpx-workspace-branch".to_owned(),
                "spoof-branch".to_owned(),
            ),
        ]
    }

    fn header_values<'a>(
        call: &'a (String, String, Vec<(String, String)>, String),
        name: &str,
    ) -> Vec<&'a str> {
        call.2
            .iter()
            .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
            .collect()
    }

    #[test]
    fn projection_parses_exact_scoped_shape() {
        let page = parse_projection(&projection_body(vec![item_value()])).unwrap();
        assert!(page.schema_available);
        assert_eq!(page.context_key, CTX_KEY);
        assert_eq!(page.items.len(), 1);
        let ticket = &page.items[0];
        assert_eq!(ticket.id, "bind-1");
        assert_eq!(ticket.ticket_id, "T-100");
        assert_eq!(ticket.version, 2);
        assert_eq!(ticket.acknowledged_at, None);
        let response = ticket.response.as_ref().unwrap();
        assert_eq!(response.id, "resp-1");
        assert_eq!(response.version, 3);
        assert_eq!(ticket.shared_files.len(), 1);
        assert_eq!(ticket.shared_files[0].link_id, "link-1");
        assert_eq!(ticket.shared_files[0].label, "Photo");
    }

    #[test]
    fn projection_rejects_bad_context_keys() {
        for bad_key in [
            "abc123".to_owned(),
            CTX_KEY.to_uppercase(),
            format!("{}g", &CTX_KEY[..63]),
            String::new(),
        ] {
            let body = serde_json::json!({
                "data": {"schemaAvailable": true, "contextKey": bad_key, "items": []}
            })
            .to_string();
            assert!(
                matches!(parse_projection(&body), Err(CustomerError::Unavailable(_))),
                "{body}"
            );
        }
        let missing = serde_json::json!({
            "data": {"schemaAvailable": true, "items": []}
        })
        .to_string();
        assert!(matches!(
            parse_projection(&missing),
            Err(CustomerError::Unavailable(_))
        ));
        let numeric = serde_json::json!({
            "data": {"schemaAvailable": true, "contextKey": 42, "items": []}
        })
        .to_string();
        assert!(matches!(
            parse_projection(&numeric),
            Err(CustomerError::Unavailable(_))
        ));
    }

    #[test]
    fn projection_rejects_duplicate_bindings_and_unapproved_files() {
        let duplicated = projection_body(vec![item_value(), item_value()]);
        assert!(matches!(
            parse_projection(&duplicated),
            Err(CustomerError::Unavailable(_))
        ));
        let mut hidden_preview = item_value();
        hidden_preview["sharedFiles"][0]["previewAvailable"] = serde_json::json!(false);
        assert!(matches!(
            parse_projection(&projection_body(vec![hidden_preview])),
            Err(CustomerError::Unavailable(_))
        ));
        let mut missing_preview = item_value();
        missing_preview["sharedFiles"][0]
            .as_object_mut()
            .unwrap()
            .remove("previewAvailable");
        assert!(matches!(
            parse_projection(&projection_body(vec![missing_preview])),
            Err(CustomerError::Unavailable(_))
        ));
        let mut duplicated_links = item_value();
        duplicated_links["sharedFiles"] = serde_json::json!([
            {"linkId": "link-1", "label": "One", "previewAvailable": true},
            {"linkId": "link-1", "label": "Two", "previewAvailable": true}
        ]);
        assert!(matches!(
            parse_projection(&projection_body(vec![duplicated_links])),
            Err(CustomerError::Unavailable(_))
        ));
        let mut wrong_files_type = item_value();
        wrong_files_type["sharedFiles"] = serde_json::json!({"linkId": "link-1"});
        assert!(matches!(
            parse_projection(&projection_body(vec![wrong_files_type])),
            Err(CustomerError::Unavailable(_))
        ));
    }

    #[test]
    fn projection_rejects_invalid_rows_fail_closed() {
        let mutations: Vec<Box<dyn Fn(&mut Value)>> = vec![
            Box::new(|item| item["version"] = serde_json::json!(0)),
            Box::new(|item| item["expiresAt"] = serde_json::json!(-1)),
            Box::new(|item| item["subject"] = serde_json::json!("Bad\u{0001}subject")),
            Box::new(|item| item["subject"] = serde_json::json!("")),
            Box::new(|item| item["customerName"] = serde_json::json!("")),
            Box::new(|item| item["response"]["version"] = serde_json::json!(0)),
            Box::new(|item| item["response"]["publishedAt"] = serde_json::json!(-5)),
            Box::new(|item| item["acknowledgedAt"] = serde_json::json!("soon")),
            Box::new(|item| item["summary"] = serde_json::json!("")),
        ];
        for mutate in mutations {
            let mut item = item_value();
            mutate(&mut item);
            assert!(matches!(
                parse_projection(&projection_body(vec![item])),
                Err(CustomerError::Unavailable(_))
            ));
        }
        assert!(matches!(
            parse_projection("{\"nope\":1}"),
            Err(CustomerError::Unavailable(_))
        ));
        assert!(matches!(
            parse_projection("not json"),
            Err(CustomerError::Unavailable(_))
        ));
    }

    #[test]
    fn find_ticket_only_resolves_ids_inside_own_projection() {
        let page = parse_projection(&projection_body(vec![item_value()])).unwrap();
        assert_eq!(
            find_ticket(&page, "bind-1").map(|t| t.id.as_str()),
            Some("bind-1")
        );
        assert_eq!(find_ticket(&page, "bind-other-holding"), None);
        assert_eq!(find_ticket(&page, ""), None);
        let mut other_item = item_value();
        other_item["id"] = serde_json::json!("bind-2");
        let other_page = parse_projection(&projection_body(vec![other_item])).unwrap();
        assert_eq!(find_ticket(&other_page, "bind-1"), None);
        assert_eq!(
            find_ticket(&other_page, "bind-2").map(|t| t.id.as_str()),
            Some("bind-2")
        );
    }

    #[test]
    fn ack_input_binds_exact_versions_and_trimmed_note() {
        let ticket = sample_ticket();
        let body = ack_input(&ticket, "  Confirmed, thanks.  ", KEY).unwrap();
        let parsed: Value = serde_json::from_str(&body).unwrap();
        let object = parsed.as_object().unwrap();
        assert_eq!(object.len(), 4);
        assert_eq!(parsed["expectedBindingVersion"], 2);
        assert_eq!(parsed["responseId"], "resp-1");
        assert_eq!(parsed["responseVersion"], 3);
        assert_eq!(parsed["note"], "Confirmed, thanks.");
        let exact_limit = "x".repeat(500);
        assert!(ack_input(&ticket, &exact_limit, KEY).is_ok());
    }

    #[test]
    fn ack_input_rejects_unusable_tickets_and_keys() {
        let ticket = sample_ticket();
        for bad_key in [
            "short".to_owned(),
            "bad key with spaces".to_owned(),
            "key/with/slash".to_owned(),
            "a".repeat(181),
        ] {
            assert!(
                matches!(
                    ack_input(&ticket, "note", &bad_key),
                    Err(CustomerError::Invalid(_))
                ),
                "{bad_key}"
            );
        }
        let mut acked = ticket.clone();
        acked.acknowledged_at = Some(1_700_000_200_000);
        assert!(matches!(
            ack_input(&acked, "note", KEY),
            Err(CustomerError::Conflict(_))
        ));
        let mut unanswered = ticket.clone();
        unanswered.response = None;
        assert!(matches!(
            ack_input(&unanswered, "note", KEY),
            Err(CustomerError::Invalid(_))
        ));
        let mut stale_binding = ticket.clone();
        stale_binding.version = 0;
        assert!(matches!(
            ack_input(&stale_binding, "note", KEY),
            Err(CustomerError::Invalid(_))
        ));
        let mut stale_response = ticket.clone();
        stale_response.response.as_mut().unwrap().version = 0;
        assert!(matches!(
            ack_input(&stale_response, "note", KEY),
            Err(CustomerError::Invalid(_))
        ));
        assert!(matches!(
            ack_input(&ticket, &"x".repeat(501), KEY),
            Err(CustomerError::Invalid(_))
        ));
        assert!(matches!(
            ack_input(&ticket, "line1\nline2", KEY),
            Err(CustomerError::Invalid(_))
        ));
    }

    #[test]
    fn parse_ack_binds_key_binding_response_and_status() {
        let ticket = sample_ticket();
        let ack = parse_ack(&ack_body(KEY), &ticket, KEY).unwrap();
        assert_eq!(ack.id, format!("support-portal-ack-{KEY}"));
        assert_eq!(ack.binding_id, "bind-1");
        assert_eq!(ack.response_id, "resp-1");
        assert_eq!(ack.response_version, 3);
        assert_eq!(ack.status, "acknowledged");
        assert_eq!(ack.created_at, 1_700_000_100_000);
        let replay = parse_ack(&ack_body(KEY), &ticket, KEY).unwrap();
        assert_eq!(ack, replay);
        assert!(matches!(
            parse_ack(&ack_body(KEY), &ticket, "otherkey0123456789abcdef"),
            Err(CustomerError::Unavailable(_))
        ));
        let wrong_binding = ack_body(KEY).replace("bind-1", "bind-9");
        assert!(matches!(
            parse_ack(&wrong_binding, &ticket, KEY),
            Err(CustomerError::Unavailable(_))
        ));
        let wrong_response = ack_body(KEY).replace("resp-1", "resp-9");
        assert!(matches!(
            parse_ack(&wrong_response, &ticket, KEY),
            Err(CustomerError::Unavailable(_))
        ));
        let wrong_version = ack_body(KEY).replace("\"responseVersion\":3", "\"responseVersion\":4");
        assert!(matches!(
            parse_ack(&wrong_version, &ticket, KEY),
            Err(CustomerError::Unavailable(_))
        ));
        let wrong_status = ack_body(KEY).replace("acknowledged", "pending");
        assert!(matches!(
            parse_ack(&wrong_status, &ticket, KEY),
            Err(CustomerError::Unavailable(_))
        ));
        let mut unanswered = ticket.clone();
        unanswered.response = None;
        assert!(matches!(
            parse_ack(&ack_body(KEY), &unanswered, KEY),
            Err(CustomerError::Unavailable(_))
        ));
    }

    #[test]
    fn ack_receipt_matches_requires_current_ticket_and_context() {
        let ticket = sample_ticket();
        let page = parse_projection(&projection_body(vec![item_value()])).unwrap();
        let receipt = parse_ack(&ack_body(KEY), &ticket, KEY).unwrap();
        let intent = AckIntent {
            ticket: ticket.clone(),
            context_key: CTX_KEY.to_owned(),
            stamp: "stamp-1".to_owned(),
            note: "Confirmed".to_owned(),
            key: KEY.to_owned(),
        };
        assert!(ack_receipt_matches(&intent, &receipt, &page, &ticket));
        let mut foreign_page = page.clone();
        foreign_page.context_key = "f".repeat(64);
        assert!(!ack_receipt_matches(
            &intent,
            &receipt,
            &foreign_page,
            &ticket
        ));
        let mut newer = ticket.clone();
        newer.response.as_mut().unwrap().version = 4;
        assert!(!ack_receipt_matches(&intent, &receipt, &page, &newer));
        let mut other = ticket.clone();
        other.id = "bind-2".to_owned();
        assert!(!ack_receipt_matches(&intent, &receipt, &page, &other));
        let mut foreign_receipt = receipt.clone();
        foreign_receipt.binding_id = "bind-9".to_owned();
        assert!(!ack_receipt_matches(
            &intent,
            &foreign_receipt,
            &page,
            &ticket
        ));
        let mut unanswered = ticket.clone();
        unanswered.response = None;
        assert!(!ack_receipt_matches(&intent, &receipt, &page, &unanswered));
    }

    #[test]
    fn list_sends_only_held_context_headers() {
        let script = Script::default();
        script.push(200, &projection_body(vec![item_value()]));
        let port =
            HttpTicketPort::new("https://api.example.test", "acme", stored_headers(), script)
                .with_context(held_context());
        let page = futures_block(port.list_tickets()).unwrap();
        assert_eq!(page.items.len(), 1);
        let calls = port.transport.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "https://api.example.test/api/customer-portal/acme/tickets"
        );
        assert_eq!(
            header_values(&calls[0], "x-erpx-context-company"),
            vec!["co-real"]
        );
        assert_eq!(
            header_values(&calls[0], "x-erpx-context-assignment"),
            vec!["asg-real"]
        );
        assert_eq!(
            header_values(&calls[0], "x-erpx-context-revision"),
            vec!["3"]
        );
        assert_eq!(
            header_values(&calls[0], "x-erpx-context-assignment-version"),
            vec!["2"]
        );
        assert_eq!(
            header_values(&calls[0], "x-erpx-workspace-branch"),
            vec!["main"]
        );
        assert_eq!(
            header_values(&calls[0], "x-erpx-workspace-department"),
            vec!["support"]
        );
        assert_eq!(
            header_values(&calls[0], "authorization"),
            vec!["Bearer session-token"]
        );
        assert!(!calls[0].2.iter().any(|(_, value)| value.contains("spoof")));
    }

    #[test]
    fn list_without_context_sends_no_context_headers() {
        let script = Script::default();
        script.push(200, &projection_body(vec![]));
        let port =
            HttpTicketPort::new("https://api.example.test", "acme", stored_headers(), script);
        futures_block(port.list_tickets()).unwrap();
        let calls = port.transport.calls();
        assert_eq!(calls.len(), 1);
        for name in crate::port::CTX_HEADERS {
            assert!(header_values(&calls[0], name).is_empty(), "{name}");
        }
    }

    #[test]
    fn list_denied_statuses_yield_no_projection() {
        let denied = Script::default();
        denied.push(
            401,
            "{\"error\":{\"code\":\"UNAUTHENTICATED\",\"message\":\"Sign in\"}}",
        );
        let port =
            HttpTicketPort::new("https://api.example.test", "acme", stored_headers(), denied)
                .with_context(held_context());
        assert_eq!(
            futures_block(port.list_tickets()),
            Err(CustomerError::Unauthorized)
        );
        let missing = Script::default();
        missing.push(
            404,
            "{\"error\":{\"code\":\"NOT_FOUND\",\"message\":\"No such holding\"}}",
        );
        let port = HttpTicketPort::new(
            "https://api.example.test",
            "acme",
            stored_headers(),
            missing,
        )
        .with_context(held_context());
        assert_eq!(
            futures_block(port.list_tickets()),
            Err(CustomerError::NotFound)
        );
        let garbage = Script::default();
        garbage.push(200, "garbage");
        let port = HttpTicketPort::new(
            "https://api.example.test",
            "acme",
            stored_headers(),
            garbage,
        )
        .with_context(held_context());
        assert!(matches!(
            futures_block(port.list_tickets()),
            Err(CustomerError::Unavailable(_))
        ));
    }

    #[test]
    fn acknowledge_sends_one_idempotency_key_and_replays_same_receipt() {
        let mut headers = stored_headers();
        headers.push(("origin".to_owned(), "https://acme.example.test".to_owned()));
        headers.push(("origin".to_owned(), "https://evil.example.test".to_owned()));
        headers.push(("content-type".to_owned(), "text/plain".to_owned()));
        headers.push((
            "idempotency-key".to_owned(),
            "spoofedkey0123456789".to_owned(),
        ));
        let script = Script::default();
        script.push(200, &ack_body(KEY));
        script.push(200, &ack_body(KEY));
        let port = HttpTicketPort::new("https://api.example.test", "acme", headers, script)
            .with_context(held_context());
        let ticket = sample_ticket();
        let first = futures_block(port.acknowledge(&ticket, "Confirmed", KEY)).unwrap();
        let calls = port.transport.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "https://api.example.test/api/customer-portal/acme/tickets/bind-1/acknowledgements"
        );
        assert_eq!(header_values(&calls[0], "idempotency-key"), vec![KEY]);
        assert_eq!(
            header_values(&calls[0], "origin"),
            vec!["https://acme.example.test"]
        );
        assert_eq!(
            header_values(&calls[0], "content-type"),
            vec!["application/json"]
        );
        assert_eq!(
            header_values(&calls[0], "x-erpx-context-company"),
            vec!["co-real"]
        );
        let sent: Value = serde_json::from_str(&calls[0].3).unwrap();
        assert_eq!(sent["expectedBindingVersion"], 2);
        assert_eq!(sent["responseId"], "resp-1");
        assert_eq!(sent["responseVersion"], 3);
        assert_eq!(sent["note"], "Confirmed");
        let replay = futures_block(port.acknowledge(&ticket, "Confirmed", KEY)).unwrap();
        assert_eq!(first, replay);
        let calls = port.transport.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(header_values(&calls[1], "idempotency-key"), vec![KEY]);
    }

    #[test]
    fn acknowledge_bad_key_and_empty_slug_make_no_call() {
        let port = HttpTicketPort::new(
            "https://api.example.test",
            "acme",
            stored_headers(),
            Script::default(),
        )
        .with_context(held_context());
        let ticket = sample_ticket();
        assert!(matches!(
            futures_block(port.acknowledge(&ticket, "note", "bad key")),
            Err(CustomerError::Invalid(_))
        ));
        assert_eq!(port.transport.calls().len(), 0);
        let unslugged = HttpTicketPort::new(
            "https://api.example.test",
            "",
            stored_headers(),
            Script::default(),
        )
        .with_context(held_context());
        assert!(matches!(
            futures_block(unslugged.list_tickets()),
            Err(CustomerError::Invalid(_))
        ));
        assert_eq!(unslugged.transport.calls().len(), 0);
        assert!(matches!(
            futures_block(unslugged.acknowledge(&ticket, "note", KEY)),
            Err(CustomerError::Invalid(_))
        ));
        assert_eq!(unslugged.transport.calls().len(), 0);
    }

    #[test]
    fn generation_bump_mid_flight_discards_list_and_ack() {
        let contexts = Arc::new(Mutex::new(Some(held_context())));
        let generation = Arc::new(Mutex::new(0u64));
        let list_port = HttpTicketPort::new(
            "https://api.example.test",
            "acme",
            stored_headers(),
            Bump {
                generation: generation.clone(),
                reply: (200, projection_body(vec![item_value()])),
            },
        )
        .with_live(
            contexts.clone(),
            generation.clone(),
            Arc::new(Mutex::new(None)),
        );
        assert_eq!(
            futures_block(list_port.list_tickets()),
            Err(stale_org_error())
        );
        let ack_port = HttpTicketPort::new(
            "https://api.example.test",
            "acme",
            stored_headers(),
            Bump {
                generation: generation.clone(),
                reply: (200, ack_body(KEY)),
            },
        )
        .with_live(
            contexts.clone(),
            generation.clone(),
            Arc::new(Mutex::new(None)),
        );
        let ticket = sample_ticket();
        assert_eq!(
            futures_block(ack_port.acknowledge(&ticket, "Confirmed", KEY)),
            Err(stale_org_error())
        );
    }

    #[test]
    fn actor_switch_mid_flight_discards_list_and_ack_success_and_failure() {
        let ticket = sample_ticket();
        let unchanged_list =
            actor_swap_port(false, 200, &projection_body(vec![item_value()]), None);
        assert!(futures_block(unchanged_list.list_tickets()).is_ok());
        let unchanged_ack = actor_swap_port(false, 200, &ack_body(KEY), None);
        assert!(futures_block(unchanged_ack.acknowledge(&ticket, "Confirmed", KEY)).is_ok());
        let kept = actor_swap_port(false, 200, "{}", Some("dial-reset-9911"));
        assert_eq!(
            futures_block(kept.acknowledge(&ticket, "Confirmed", KEY)),
            Err(CustomerError::Unavailable("dial-reset-9911".to_owned()))
        );
        let port = actor_swap_port(true, 200, &projection_body(vec![item_value()]), None);
        assert_eq!(
            futures_block(port.list_tickets()),
            Err(stale_org_error())
        );
        let port = actor_swap_port(
            true,
            409,
            "{\"error\":{\"message\":\"co1-secret-9911\"}}",
            None,
        );
        let error = futures_block(port.list_tickets()).expect_err("swapped list failure");
        assert_eq!(error, stale_org_error());
        assert!(!error.to_string().contains("co1-secret-9911"));
        assert!(!error.to_string().contains("usr-old-7d2e"));
        assert!(!error.to_string().contains("usr-new-51ab"));
        let port = actor_swap_port(true, 200, "{}", Some("dial-reset-9911"));
        let error =
            futures_block(port.list_tickets()).expect_err("swapped list transport failure");
        assert_eq!(error, stale_org_error());
        assert!(!error.to_string().contains("dial-reset-9911"));
        let port = actor_swap_port(true, 200, &ack_body(KEY), None);
        assert_eq!(
            futures_block(port.acknowledge(&ticket, "Confirmed", KEY)),
            Err(stale_org_error())
        );
        let port = actor_swap_port(
            true,
            409,
            "{\"error\":{\"message\":\"co1-secret-9911\"}}",
            None,
        );
        let error = futures_block(port.acknowledge(&ticket, "Confirmed", KEY))
            .expect_err("swapped ack failure");
        assert_eq!(error, stale_org_error());
        assert!(!error.to_string().contains("co1-secret-9911"));
        assert!(!error.to_string().contains("usr-new-51ab"));
        let port = actor_swap_port(true, 200, "{}", Some("dial-reset-9911"));
        let error = futures_block(port.acknowledge(&ticket, "Confirmed", KEY))
            .expect_err("swapped ack transport failure");
        assert_eq!(error, stale_org_error());
        assert!(!error.to_string().contains("dial-reset-9911"));
    }

    #[test]
    fn scope_stamp_tracks_context_generation_and_slug() {
        let contexts = Arc::new(Mutex::new(Some(held_context())));
        let generation = Arc::new(Mutex::new(0u64));
        let port = HttpTicketPort::new(
            "https://api.example.test",
            "acme",
            stored_headers(),
            Script::default(),
        )
        .with_live(
            contexts.clone(),
            generation.clone(),
            Arc::new(Mutex::new(None)),
        );
        let first = port.scope_stamp();
        assert_eq!(first, port.scope_stamp());
        assert_eq!(first, TicketPort::scope_stamp(&port));
        let other_context = Context::new(
            "co-other",
            "asg-real",
            3,
            2,
            Some("main".to_owned()),
            Some("support".to_owned()),
        )
        .unwrap();
        *contexts.lock().unwrap() = Some(other_context);
        let second = port.scope_stamp();
        assert_ne!(first, second);
        *contexts.lock().unwrap() = Some(held_context());
        *generation.lock().unwrap() += 1;
        let third = port.scope_stamp();
        assert_ne!(first, third);
        assert_ne!(second, third);
        let other_slug = HttpTicketPort::new(
            "https://api.example.test",
            "other",
            stored_headers(),
            Script::default(),
        )
        .with_live(
            contexts.clone(),
            generation.clone(),
            Arc::new(Mutex::new(None)),
        );
        assert_ne!(third, other_slug.scope_stamp());
    }

    #[test]
    fn format_day_and_row_sub_are_exact() {
        assert_eq!(format_day(0), "1970-01-01");
        assert_eq!(format_day(86_400_000), "1970-01-02");
        assert_eq!(format_day(951_782_400_000), "2000-02-29");
        assert_eq!(format_day(1_700_000_000_000), "2023-11-14");
        let ticket = sample_ticket();
        assert_eq!(ticket_row_sub(&ticket), "Response published");
        let mut acked = ticket.clone();
        acked.acknowledged_at = Some(1_700_000_200_000);
        assert_eq!(ticket_row_sub(&acked), "Acknowledged");
        let mut unanswered = ticket;
        unanswered.response = None;
        assert_eq!(ticket_row_sub(&unanswered), "Awaiting response");
    }
}
