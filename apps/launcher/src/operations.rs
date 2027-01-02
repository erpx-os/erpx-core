use std::sync::Arc;

use dioxus::prelude::*;
use erpx_client::wire::{data_envelope, error_fields, escape, valid_command_key};
use erpx_client::{Context, Transport};
use serde_json::{Value, json};

use crate::select::{Gate, gate};

const MAX_SAFE: i64 = 9_007_199_254_740_991;

fn origin(base: &str) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    if let Some(value) = web_sys::window()
        .and_then(|window| window.location().origin().ok())
        .filter(|value| !value.is_empty() && value != "null")
    {
        return Some(value);
    }
    base_origin(base)
}

fn base_origin(base: &str) -> Option<String> {
    let base = base.trim_end_matches('/');
    let (scheme, rest) = base.split_once("://")?;
    if scheme != "https" && scheme != "http" {
        return None;
    }
    let authority = rest
        .split(['/', '?', '#'])
        .next()
        .filter(|authority| !authority.is_empty() && !authority.contains('@'))?;
    Some(format!("{scheme}://{authority}"))
}

fn raw_route() -> String {
    #[cfg(target_arch = "wasm32")]
    {
        let Some(location) = web_sys::window().map(|window| window.location()) else {
            return String::new();
        };
        format!(
            "{}{}{}",
            location.pathname().unwrap_or_default(),
            location.search().unwrap_or_default(),
            location.hash().unwrap_or_default()
        )
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        crate::select::setting("ERPX_OPERATIONS_ROUTE").unwrap_or_default()
    }
}

fn route_path(raw: &str) -> &str {
    raw.split(['?', '#']).next().unwrap_or_default()
}

fn strip_base(raw: &str) -> &str {
    for base in ["/dom", "/blitz"] {
        if let Some(rest) = raw.strip_prefix(base) {
            if rest.is_empty() {
                return "/";
            }
            if rest.starts_with('/') || rest.starts_with('?') || rest.starts_with('#') {
                return rest;
            }
        }
    }
    raw
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Entry {
    List,
    Detail(String),
    Unavailable,
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 200
        && value.trim() == value
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
}

fn entry_for(slug: &str, raw: &str) -> Entry {
    let path = route_path(strip_base(raw));
    if path.is_empty() || matches!(path, "/" | "/dom" | "/dom/" | "/blitz" | "/blitz/") {
        return Entry::List;
    }
    let parts: Vec<&str> = path.split('/').collect();
    if parts.first() != Some(&"")
        || parts.get(1) != Some(&"holdings")
        || slug.is_empty()
        || parts.get(2) != Some(&slug)
    {
        return Entry::Unavailable;
    }
    let at = if parts.get(3) == Some(&"@record") { 4 } else { 3 };
    if parts.get(at) != Some(&"operations") {
        return Entry::Unavailable;
    }
    match (parts.get(at + 1).copied(), parts.get(at + 2).copied(), parts.len() - at) {
        (None, _, 1) | (Some(""), _, 2) => Entry::List,
        (Some("escalations"), None, 2) => Entry::List,
        (Some("escalations"), Some(""), 3) => Entry::List,
        (Some("escalations"), Some(id), 3) if valid_id(id) => Entry::Detail(id.to_owned()),
        (Some(id), None, 2) if valid_id(id) => Entry::Detail(id.to_owned()),
        _ => Entry::Unavailable,
    }
}

fn mount_key(
    base: &str,
    slug: &str,
    origin: Option<&str>,
    context: &Context,
    user: Option<&str>,
    raw: &str,
) -> String {
    fn push(out: &mut String, value: &str) {
        out.push_str(&value.len().to_string());
        out.push(':');
        out.push_str(value);
        out.push(';');
    }
    let mut out = String::new();
    push(&mut out, base);
    push(&mut out, slug);
    push(&mut out, origin.unwrap_or_default());
    push(
        &mut out,
        &erpx_client::ContextIdentity::stamp_with_user(&Some(context.clone()), user),
    );
    push(&mut out, raw);
    out
}

fn foreign_company(
    held: Option<&Context>,
    fallback: Option<&Context>,
    selector: Option<&str>,
) -> bool {
    let Some(selector) = selector else {
        return false;
    };
    [held, fallback]
        .into_iter()
        .flatten()
        .any(|context| context.company() != selector)
}

fn ops_context(context: Context) -> Context {
    let context = context.with_module("operations").with_destination("operations");
    match (context.proof(), crate::select::setting("ERPX_INBOX_COOKIE")) {
        (None, Some(cookie)) => context.with_proof(cookie),
        _ => context,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Row {
    id: String,
    title: String,
    status: String,
    priority: String,
    owner_id: String,
    escalation_owner_id: Option<String>,
    resolved_by: Option<String>,
    version: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Person {
    id: String,
    name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Workspace {
    actor_id: String,
    can_write: bool,
    can_review: bool,
    escalations: Vec<Row>,
    people: Vec<Person>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Detail {
    workspace: Workspace,
    row: Row,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ReviewInput {
    id: String,
    expected_version: u64,
    action: String,
    reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct EscalateInput {
    id: String,
    expected_version: u64,
    escalation_owner_id: String,
    reason: String,
}

fn can_escalate(can_write: bool, status: &str, owner_id: &str, actor_id: &str) -> bool {
    can_write && owner_id == actor_id && matches!(status, "open" | "acknowledged" | "in_progress")
}

fn can_review_action(
    can_review: bool,
    status: &str,
    owner_id: &str,
    resolved_by: Option<&str>,
    actor_id: &str,
) -> bool {
    can_review
        && status == "awaiting_review"
        && owner_id != actor_id
        && resolved_by.is_some_and(|resolver| resolver != actor_id)
}

fn review_status(action: &str) -> Option<&'static str> {
    match action {
        "approve" => Some("resolved"),
        "reject" => Some("in_progress"),
        _ => None,
    }
}

fn review_body(input: &ReviewInput) -> Option<String> {
    if !valid_id(&input.id) || review_status(&input.action).is_none() {
        return None;
    }
    if !(1..=MAX_SAFE as u64).contains(&input.expected_version) {
        return None;
    }
    let reason = input.reason.trim();
    if reason.len() < 3 || input.reason.len() > 4000 {
        return None;
    }
    Some(
        json!({
            "entity": "exception",
            "id": input.id,
            "action": input.action,
            "expectedVersion": input.expected_version,
            "reason": input.reason,
        })
        .to_string(),
    )
}

fn escalate_body(input: &EscalateInput) -> Option<String> {
    if !valid_id(&input.id) || !valid_id(&input.escalation_owner_id) {
        return None;
    }
    if !(1..=MAX_SAFE as u64).contains(&input.expected_version) {
        return None;
    }
    let reason = input.reason.trim();
    if reason.len() < 3 || input.reason.len() > 4000 {
        return None;
    }
    Some(
        json!({
            "entity": "exception",
            "id": input.id,
            "action": "escalate",
            "expectedVersion": input.expected_version,
            "escalationOwnerId": input.escalation_owner_id,
            "reason": input.reason,
        })
        .to_string(),
    )
}

fn valid_receipt(body: &str, id: &str, expected_version: u64, status: &str) -> bool {
    let Ok(data) = data_envelope(body) else {
        return false;
    };
    data.get("id").and_then(Value::as_str) == Some(id)
        && data.get("status").and_then(Value::as_str) == Some(status)
        && data.get("version").and_then(Value::as_u64) == Some(expected_version + 1)
}

fn text_of<'a>(value: &'a Value, field: &str) -> Option<&'a str> {
    value.get(field).and_then(Value::as_str)
}

fn int_of(value: &Value, field: &str) -> Option<u64> {
    let raw = value.get(field)?.as_i64()?;
    u64::try_from(raw).ok().filter(|v| *v <= MAX_SAFE as u64)
}

fn parse_row(value: &Value, company: &str) -> Option<Row> {
    if text_of(value, "company_id")? != company {
        return None;
    }
    let id = text_of(value, "id")?;
    let title = text_of(value, "title")?;
    let status = text_of(value, "status")?;
    let priority = text_of(value, "priority")?;
    let owner_id = text_of(value, "owner_id")?;
    let version = int_of(value, "version")?;
    if !valid_id(id) || !valid_id(owner_id) || !(1..=200).contains(&title.len()) || version < 1 {
        return None;
    }
    if !matches!(status, "open" | "acknowledged" | "in_progress" | "escalated" | "awaiting_review" | "resolved" | "closed" | "cancelled") {
        return None;
    }
    if !matches!(priority, "normal" | "high" | "critical") {
        return None;
    }
    let escalation_owner_id = match value.get("escalation_owner_id") {
        Some(Value::Null) => None,
        Some(Value::String(text)) if valid_id(text) => Some(text.clone()),
        _ => return None,
    };
    let resolved_by = match value.get("resolved_by") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) if valid_id(text) => Some(text.clone()),
        _ => return None,
    };
    Some(Row {
        id: id.to_owned(),
        title: title.to_owned(),
        status: status.to_owned(),
        priority: priority.to_owned(),
        owner_id: owner_id.to_owned(),
        escalation_owner_id,
        resolved_by,
        version,
    })
}

fn in_queue(row: &Row) -> bool {
    row.status == "escalated"
        || row.status == "awaiting_review"
        || row.escalation_owner_id.is_some()
}

fn parse_workspace(data: &Value, company: &str) -> Option<Workspace> {
    let exceptions = data.get("exceptions")?.as_array()?;
    if exceptions.len() > 200 {
        return None;
    }
    let mut escalations = Vec::new();
    for value in exceptions {
        let row = parse_row(value, company)?;
        if in_queue(&row) {
            escalations.push(row);
        }
    }
    let people_raw = data.get("people")?.as_array()?;
    if people_raw.len() > 1000 {
        return None;
    }
    let mut people = Vec::new();
    for value in people_raw {
        let id = text_of(value, "id")?;
        let name = text_of(value, "name")?;
        if !valid_id(id) || name.is_empty() || name.len() > 400 {
            return None;
        }
        people.push(Person {
            id: id.to_owned(),
            name: name.to_owned(),
        });
    }
    Some(Workspace {
        actor_id: text_of(data, "actorId")?.to_owned(),
        can_write: data.get("canWrite")?.as_bool()?,
        can_review: data.get("canReview")?.as_bool()?,
        escalations,
        people,
    })
}

fn parse_detail(data: &Value, company: &str, id: &str) -> Option<Detail> {
    let row = parse_row(data.get("row")?, company)?;
    if row.id != id {
        return None;
    }
    let workspace = parse_workspace(data, company)?;
    Some(Detail { workspace, row })
}

trait EscalationsPort: Send + Sync {
    fn workspace(&self, slug: &str) -> Result<Workspace, String>;
    fn detail(&self, slug: &str, id: &str) -> Result<Detail, String>;
    fn escalate(&self, slug: &str, input: &EscalateInput, key: &str) -> Result<Row, String>;
    fn review(&self, slug: &str, input: &ReviewInput, key: &str) -> Result<Row, String>;
}

#[derive(Clone)]
struct Port(Arc<dyn EscalationsPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

const STALE_HEADERS: [&str; 15] = [
    "x-erpx-context-branch",
    "x-erpx-context-department",
    "x-erpx-context-branch-id",
    "x-erpx-context-department-id",
    "x-erpx-context-module",
    "x-erpx-context-destination",
    "x-erpx-context-proof",
    "x-erpx-context-role",
    "x-erpx-context-roles",
    "x-erpx-context-permissions",
    "x-erpx-context-actor",
    "x-erpx-requested-company",
    "x-erpx-context-holding",
    "x-erpx-context-session",
    "x-erpx-context-expires-at",
];

struct HttpEscalations<T: Transport> {
    base: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    user: Option<String>,
    transport: T,
}

impl<T: Transport> HttpEscalations<T> {
    fn company(&self) -> &str {
        self.context.as_ref().map_or("", |c| c.company())
    }

    fn url(&self, slug: &str, id: Option<&str>) -> String {
        let root = format!(
            "{}/api/v1/holdings/{}/operations",
            self.base.trim_end_matches('/'),
            escape(slug),
        );
        match id {
            Some(id) => format!("{root}?id={}", escape(id)),
            None => root,
        }
    }

    fn send_headers(&self, for_write: bool, key: Option<&str>) -> Vec<(String, String)> {
        let reserved = [
            "accept",
            "cache-control",
            "host",
            "origin",
            "content-type",
            "idempotency-key",
        ];
        let mut out = erpx_client::legal_wire::scoped_headers(
            &self.headers,
            self.context.as_ref(),
            self.user.as_deref(),
        );
        out.retain(|(name, _)| {
            !reserved.iter().any(|seen| seen.eq_ignore_ascii_case(name))
                && !STALE_HEADERS
                    .iter()
                    .any(|seen| seen.eq_ignore_ascii_case(name))
        });
        out.push(("accept".to_owned(), "application/json".to_owned()));
        out.push(("cache-control".to_owned(), "no-cache".to_owned()));
        if for_write {
            out.push(("content-type".to_owned(), "application/json".to_owned()));
            if let Some(key) = key {
                out.push(("idempotency-key".to_owned(), key.to_owned()));
            }
        }
        out
    }

    fn read_data(&self, slug: &str, id: Option<&str>) -> Result<Value, String> {
        if !erpx_client::slug(slug) {
            return Err("Operations is unavailable.".to_owned());
        }
        if let Some(id) = id {
            if !valid_id(id) {
                return Err("Operations is unavailable.".to_owned());
            }
        }
        let reply = self
            .transport
            .get(&self.url(slug, id), &self.send_headers(false, None))
            .map_err(|_| "Operations is unavailable.".to_owned())?;
        if !(200..300).contains(&reply.status) {
            let (_, message) = error_fields(&reply.body);
            return Err(message.unwrap_or_else(|| "Operations is unavailable.".to_owned()));
        }
        data_envelope(&reply.body).map_err(|_| "Operations is unavailable.".to_owned())
    }
}

impl<T: Transport> HttpEscalations<T> {
    fn post_command(&self, slug: &str, body: &str, key: &str) -> Result<String, String> {
        if !valid_command_key(key) || !erpx_client::slug(slug) {
            return Err("Operations is unavailable.".to_owned());
        }
        let reply = self
            .transport
            .post(
                &self.url(slug, None),
                &self.send_headers(true, Some(key)),
                body,
            )
            .map_err(|_| "Confirm the original action.".to_owned())?;
        if !(200..300).contains(&reply.status) {
            let (_, message) = error_fields(&reply.body);
            return Err(message.unwrap_or_else(|| "Operations is unavailable.".to_owned()));
        }
        Ok(reply.body)
    }
}

impl<T: Transport + Send + Sync> EscalationsPort for HttpEscalations<T> {
    fn workspace(&self, slug: &str) -> Result<Workspace, String> {
        let data = self.read_data(slug, None)?;
        parse_workspace(&data, self.company())
            .ok_or_else(|| "Operations is unavailable.".to_owned())
    }

    fn detail(&self, slug: &str, id: &str) -> Result<Detail, String> {
        let data = self.read_data(slug, Some(id))?;
        parse_detail(&data, self.company(), id)
            .ok_or_else(|| "Operations is unavailable.".to_owned())
    }

    fn escalate(&self, slug: &str, input: &EscalateInput, key: &str) -> Result<Row, String> {
        let Some(body) = escalate_body(input) else {
            return Err("Choose a current escalation reviewer and a reason.".to_owned());
        };
        let reply = self.post_command(slug, &body, key)?;
        if !valid_receipt(&reply, &input.id, input.expected_version, "escalated") {
            return Err("The acknowledgement is incomplete. Confirm the original action.".to_owned());
        }
        let readback = self.detail(slug, &input.id)?;
        let row = readback.row;
        if row.status != "escalated"
            || row.escalation_owner_id.as_deref() != Some(input.escalation_owner_id.as_str())
            || row.version != input.expected_version + 1
        {
            return Err("The acknowledgement is incomplete. Confirm the original action.".to_owned());
        }
        Ok(row)
    }

    fn review(&self, slug: &str, input: &ReviewInput, key: &str) -> Result<Row, String> {
        let (Some(body), Some(status)) = (review_body(input), review_status(&input.action))
        else {
            return Err("Give a review reason of at least 3 characters.".to_owned());
        };
        let reply = self.post_command(slug, &body, key)?;
        if !valid_receipt(&reply, &input.id, input.expected_version, status) {
            return Err("The acknowledgement is incomplete. Confirm the original action.".to_owned());
        }
        let readback = self.detail(slug, &input.id)?;
        let row = readback.row;
        if row.status != status || row.version != input.expected_version + 1 {
            return Err("The acknowledgement is incomplete. Confirm the original action.".to_owned());
        }
        Ok(row)
    }
}

fn new_key(tag: &str, material: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in material.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("operations-{tag}-{hash:016x}")
}

fn escalate_key(input: &EscalateInput) -> String {
    new_key(
        "escalate",
        &format!(
            "{}|{}|{}|{}",
            input.id, input.expected_version, input.escalation_owner_id, input.reason
        ),
    )
}

fn review_key(input: &ReviewInput) -> String {
    new_key(
        "review",
        &format!(
            "{}|{}|{}|{}",
            input.id, input.expected_version, input.action, input.reason
        ),
    )
}

#[component]
fn EscalationsScreen(
    port: Port,
    slug: String,
    entry: Entry,
) -> Element {
    let port = port.0;
    let workspace_port = port.clone();
    let workspace_slug = slug.clone();
    let workspace_res = use_resource(move || {
        let p = workspace_port.clone();
        let s = workspace_slug.clone();
        async move { p.workspace(&s) }
    });
    let detail_port = port.clone();
    let detail_slug = slug.clone();
    let detail_id = match &entry {
        Entry::Detail(id) => Some(id.clone()),
        _ => None,
    };
    let detail_res = use_resource(move || {
        let p = detail_port.clone();
        let s = detail_slug.clone();
        let id = detail_id.clone();
        async move {
            match id {
                Some(id) => Some(p.detail(&s, &id)),
                None => None,
            }
        }
    });
    let mut reviewer = use_signal(String::new);
    let mut reason = use_signal(String::new);
    let mut attempt = use_signal(|| None::<EscalateInput>);
    let mut settled = use_signal(|| None::<Row>);
    let mut review_reason = use_signal(String::new);
    let mut review_attempt = use_signal(|| None::<ReviewInput>);
    let mut review_settled = use_signal(|| None::<Row>);
    let escalate_port = port.clone();
    let escalate_slug = slug.clone();
    let escalate_res = use_resource(move || {
        let p = escalate_port.clone();
        let s = escalate_slug.clone();
        async move {
            let Some(input) = attempt.read().clone() else {
                return None;
            };
            let key = escalate_key(&input);
            Some(p.escalate(&s, &input, &key))
        }
    });
    let review_port = port.clone();
    let review_slug = slug.clone();
    let review_res = use_resource(move || {
        let p = review_port.clone();
        let s = review_slug.clone();
        async move {
            let Some(input) = review_attempt.read().clone() else {
                return None;
            };
            let key = review_key(&input);
            Some(p.review(&s, &input, &key))
        }
    });
    if let Entry::Detail(id) = &entry {
        let _ = id;
        match &*detail_res.read() {
            None | Some(None) => {
                return rsx! {
                    div { class: "fx-root",
                        section { class: "fx-card", aria_label: "Operations escalations",
                            h2 { class: "fx-h", "Escalations" }
                            p { class: "fx-muted", "Loading…" }
                        }
                    }
                };
            }
            Some(Some(Err(message))) => {
                return rsx! {
                    div { class: "fx-root",
                        section { class: "fx-card", role: "alert", aria_label: "Operations escalations",
                            h2 { class: "fx-h", "Escalations" }
                            p { class: "fx-muted", "{message}" }
                        }
                    }
                };
            }
            Some(Some(Ok(detail))) => {
                let detail = detail.clone();
                let row = review_settled
                    .read()
                    .clone()
                    .or_else(|| settled.read().clone())
                    .unwrap_or_else(|| detail.row.clone());
                let can = can_escalate(
                    detail.workspace.can_write,
                    &row.status,
                    &row.owner_id,
                    &detail.workspace.actor_id,
                );
                let can_review = can_review_action(
                    detail.workspace.can_review,
                    &row.status,
                    &row.owner_id,
                    row.resolved_by.as_deref(),
                    &detail.workspace.actor_id,
                );
                let outcome = escalate_res.read().clone();
                let busy = attempt.read().is_some() && outcome.is_none();
                let review_outcome = review_res.read().clone();
                let review_busy = review_attempt.read().is_some() && review_outcome.is_none();
                let submit_id = row.id.clone();
                let submit_version = row.version;
                let approve_id = row.id.clone();
                let approve_version = row.version;
                let reject_id = row.id.clone();
                let reject_version = row.version;
                let review_done_text = review_settled.read().as_ref().map(|done| {
                    if done.status == "resolved" {
                        "Approved. This exception is resolved."
                    } else {
                        "Rejected. This exception returned to in progress."
                    }
                });
                let reviewer_value = reviewer.read().clone();
                let reason_value = reason.read().clone();
                let review_reason_value = review_reason.read().clone();
                let error = match &outcome {
                    Some(Some(Err(message))) if settled.read().is_none() => {
                        Some(message.clone())
                    }
                    _ => None,
                };
                if let Some(Some(Ok(next))) = &outcome {
                    if settled.read().is_none() {
                        settled.set(Some(next.clone()));
                    }
                }
                let review_error = match &review_outcome {
                    Some(Some(Err(message))) if review_settled.read().is_none() => {
                        Some(message.clone())
                    }
                    _ => None,
                };
                if let Some(Some(Ok(next))) = &review_outcome {
                    if review_settled.read().is_none() {
                        review_settled.set(Some(next.clone()));
                    }
                }
                return rsx! {
                    div { class: "fx-root",
                        main { class: "fx-card",
                            h2 { class: "fx-h", "Escalation" }
                            p { "{row.title} · {row.status} · {row.priority} · version {row.version}" }
                            if let Some(owner) = &row.escalation_owner_id {
                                p { "Escalation reviewer: {owner}" }
                            }
                            if can {
                                form {
                                    onsubmit: move |_| {
                                        let input = EscalateInput {
                                            id: submit_id.clone(),
                                            expected_version: submit_version,
                                            escalation_owner_id: reviewer.read().clone(),
                                            reason: reason.read().clone(),
                                        };
                                        if escalate_body(&input).is_some() {
                                            attempt.set(Some(input));
                                        }
                                    },
                                    h3 { "Escalate" }
                                    label { class: "fx-label", "Reviewer"
                                        select { class: "fx-input",
                                            value: reviewer_value,
                                            onchange: move |e| reviewer.set(e.value()),
                                            option { value: "", "Choose a current responsible person" }
                                            for person in &detail.workspace.people {
                                                option { value: "{person.id}", "{person.name}" }
                                            }
                                        }
                                    }
                                    label { class: "fx-label", "Escalation reason"
                                        textarea { class: "fx-input",
                                            value: reason_value,
                                            minlength: "3",
                                            required: true,
                                            oninput: move |e| reason.set(e.value()),
                                        }
                                    }
                                    button { class: "fx-btn fx-btn-primary", r#type: "submit", disabled: busy, "Escalate exception" }
                                }
                            }
                            if can_review {
                                section {
                                    h3 { "Review resolution" }
                                    label { class: "fx-label", "Review reason"
                                        textarea {
                                            class: "fx-input",
                                            value: review_reason_value,
                                            minlength: "3",
                                            required: true,
                                            oninput: move |e| review_reason.set(e.value()),
                                        }
                                    }
                                    div { class: "fx-actions",
                                        button {
                                            class: "fx-btn fx-btn-primary",
                                            disabled: review_busy,
                                            onclick: move |_| {
                                                let input = ReviewInput {
                                                    id: approve_id.clone(),
                                                    expected_version: approve_version,
                                                    action: "approve".to_owned(),
                                                    reason: review_reason.read().clone(),
                                                };
                                                if review_body(&input).is_some() {
                                                    review_attempt.set(Some(input));
                                                }
                                            },
                                            "Approve resolution"
                                        }
                                        button {
                                            class: "fx-btn",
                                            disabled: review_busy,
                                            onclick: move |_| {
                                                let input = ReviewInput {
                                                    id: reject_id.clone(),
                                                    expected_version: reject_version,
                                                    action: "reject".to_owned(),
                                                    reason: review_reason.read().clone(),
                                                };
                                                if review_body(&input).is_some() {
                                                    review_attempt.set(Some(input));
                                                }
                                            },
                                            "Reject resolution"
                                        }
                                    }
                                }
                            }
                            if row.status == "awaiting_review" && !can_review {
                                p { class: "fx-muted", "Waiting for an independent reviewer." }
                            }
                            if let Some(message) = &review_error {
                                p { class: "fx-muted", role: "alert", "{message}" }
                                button {
                                    class: "fx-btn",
                                    disabled: review_busy,
                                    onclick: move |_| {
                                        let retry = review_attempt.read().clone();
                                        review_attempt.set(None);
                                        review_attempt.set(retry);
                                    },
                                    "Confirm original action"
                                }
                            }
                            if let Some(text) = &review_done_text {
                                p { class: "fx-muted", "{text}" }
                            }
                            if let Some(message) = &error {
                                p { class: "fx-muted", role: "alert", "{message}" }
                                button {
                                    class: "fx-btn",
                                    disabled: busy,
                                    onclick: move |_| {
                                        let retry = attempt.read().clone();
                                        attempt.set(None);
                                        attempt.set(retry);
                                    },
                                    "Confirm original action"
                                }
                            }
                            if settled.read().is_some() {
                                p { "Escalated to {row.escalation_owner_id.clone().unwrap_or_default()}." }
                            }
                        }
                    }
                };
            }
        }
    }
    match &*workspace_res.read() {
        None => rsx! {
            div { class: "fx-root",
                section { class: "fx-card", aria_label: "Operations escalations",
                    h2 { class: "fx-h", "Escalations" }
                    p { class: "fx-muted", "Loading…" }
                }
            }
        },
        Some(Err(message)) => rsx! {
            div { class: "fx-root",
                section { class: "fx-card", role: "alert", aria_label: "Operations escalations",
                    h2 { class: "fx-h", "Escalations" }
                    p { class: "fx-muted", "{message}" }
                }
            }
        },
        Some(Ok(workspace)) => {
            let workspace = workspace.clone();
            rsx! {
                div { class: "fx-root",
                    main { class: "fx-card",
                        h2 { class: "fx-h", "Escalations" }
                        if workspace.escalations.is_empty() {
                            p { class: "fx-muted", "No escalated or review-pending exceptions." }
                        }
                        div { class: "fx-list",
                            for row in &workspace.escalations {
                                a {
                                    class: "fx-row",
                                    href: "/holdings/{slug}/operations/{row.id}",
                                    "{row.title} · {row.status} · {row.priority}"
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
pub fn OperationsStandalone() -> Element {
    let route_tick = crate::select::use_route_tick();
    let _seen_route = route_tick;
    let stand = crate::select::stand("OPERATIONS");
    let fallback = crate::select::context("OPERATIONS");
    let (held_context, held_user, denied) = crate::select::use_bound_context(&stand);
    let selector = crate::select::company_selector();
    let foreign = foreign_company(
        held_context.as_ref(),
        fallback.as_ref(),
        selector.as_deref(),
    );
    let context = match crate::select::resolve_context(held_context, fallback, denied || foreign) {
        Ok(context) => context,
        Err(()) => {
            return rsx! {
                div { class: "fx-root",
                    section { class: "fx-card", aria_label: "Operations sign in required",
                        h2 { class: "fx-h", "Sign in required" }
                        p { class: "fx-muted", "The signed-in workspace and the configured workspace disagree. Sign in again and choose one company workspace to open Operations." }
                    }
                }
            };
        }
    };
    let Gate::Open(context) = gate(context) else {
        return rsx! {
            div { class: "fx-root",
                section { class: "fx-card", aria_label: "Operations sign in required",
                    h2 { class: "fx-h", "Sign in required" }
                    p { class: "fx-muted", "Sign in and choose a company workspace to open Operations." }
                }
            }
        };
    };
    let origin_value = origin(&stand.base);
    let raw = raw_route();
    let mount = mount_key(
        &stand.base,
        &stand.slug,
        origin_value.as_deref(),
        &context,
        held_user.as_deref(),
        route_path(&raw),
    );
    let entry = entry_for(&stand.slug, &raw);
    if entry == Entry::Unavailable {
        return rsx! {
            div { class: "fx-root",
                section { class: "fx-card", role: "alert", aria_label: "Operations escalations",
                    h2 { class: "fx-h", "Not found" }
                    p { class: "fx-muted", "This page is not available." }
                }
            }
        };
    }
    let port: Arc<dyn EscalationsPort> = Arc::new(HttpEscalations {
        base: stand.base.clone(),
        headers: stand.headers.clone(),
        context: Some(ops_context(context)),
        user: held_user.clone(),
        transport: erpx_ui::live_transport(),
    });
    rsx! {
        div { key: "{mount}",
            EscalationsScreen { port: Port(port), slug: stand.slug.clone(), entry: entry }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn entry_routes_operations_and_escalations() {
        assert_eq!(super::entry_for("acme", "/holdings/acme/operations"), super::Entry::List);
        assert_eq!(
            super::entry_for("acme", "/holdings/acme/operations/escalations"),
            super::Entry::List
        );
        assert_eq!(
            super::entry_for("acme", "/holdings/acme/operations/exc-1"),
            super::Entry::Detail("exc-1".to_owned())
        );
        assert_eq!(
            super::entry_for("acme", "/dom/holdings/acme/operations/escalations/exc-1"),
            super::Entry::Detail("exc-1".to_owned())
        );
        assert_eq!(
            super::entry_for("acme", "/holdings/other/operations"),
            super::Entry::Unavailable
        );
        assert_eq!(
            super::entry_for("acme", "/holdings/acme/operations/exc-1/extra"),
            super::Entry::Unavailable
        );
        assert_eq!(
            super::entry_for("acme", "/holdings/acme/projects"),
            super::Entry::Unavailable
        );
    }

    #[test]
    fn can_escalate_only_for_own_open_states() {
        for status in ["open", "acknowledged", "in_progress"] {
            assert!(super::can_escalate(true, status, "usr-1", "usr-1"), "{status}");
        }
        for status in ["escalated", "awaiting_review", "resolved", "closed", "cancelled"] {
            assert!(!super::can_escalate(true, status, "usr-1", "usr-1"), "{status}");
        }
        assert!(!super::can_escalate(true, "open", "usr-2", "usr-1"));
    }

    #[test]
    fn read_only_owner_cannot_escalate() {
        let data = json!({
            "actorId": "usr-1", "canWrite": false, "canReview": false,
            "people": [{"id": "usr-lead", "name": "Lead"}],
            "exceptions": [],
            "row": {
                "id": "exc-1", "company_id": "co-1", "title": "Delayed order",
                "status": "open", "priority": "high", "owner_id": "usr-1",
                "escalation_owner_id": null, "version": 2,
            },
        });
        let detail = super::parse_detail(&data, "co-1", "exc-1").expect("detail");
        assert!(!detail.workspace.can_write);
        assert!(!super::can_escalate(
            detail.workspace.can_write,
            &detail.row.status,
            &detail.row.owner_id,
            &detail.workspace.actor_id,
        ));
    }

    #[test]
    fn escalate_body_validates_reviewer_version_and_reason() {
        let input = super::EscalateInput {
            id: "exc-1".to_owned(),
            expected_version: 3,
            escalation_owner_id: "usr-lead".to_owned(),
            reason: "Blocked on supplier evidence".to_owned(),
        };
        let body = super::escalate_body(&input).expect("valid escalate body");
        let parsed: serde_json::Value = serde_json::from_str(&body).expect("json body");
        assert_eq!(parsed["entity"], "exception");
        assert_eq!(parsed["action"], "escalate");
        assert_eq!(parsed["expectedVersion"], 3);
        assert_eq!(parsed["escalationOwnerId"], "usr-lead");
        let mut short = input.clone();
        short.reason = " no ".to_owned();
        assert!(super::escalate_body(&short).is_none());
        let mut no_reviewer = input.clone();
        no_reviewer.escalation_owner_id = String::new();
        assert!(super::escalate_body(&no_reviewer).is_none());
        let mut zero = input;
        zero.expected_version = 0;
        assert!(super::escalate_body(&zero).is_none());
    }

    #[test]
    fn receipt_must_be_escalated_at_next_version() {
        let good = json!({"data": {"id": "exc-1", "status": "escalated", "version": 4}}).to_string();
        assert!(super::valid_receipt(&good, "exc-1", 3, "escalated"));
        let stale = json!({"data": {"id": "exc-1", "status": "escalated", "version": 3}}).to_string();
        assert!(!super::valid_receipt(&stale, "exc-1", 3, "escalated"));
        let wrong = json!({"data": {"id": "exc-2", "status": "escalated", "version": 4}}).to_string();
        assert!(!super::valid_receipt(&wrong, "exc-1", 3, "escalated"));
        let open = json!({"data": {"id": "exc-1", "status": "open", "version": 4}}).to_string();
        assert!(!super::valid_receipt(&open, "exc-1", 3, "escalated"));
        let approved = json!({"data": {"id": "exc-1", "status": "resolved", "version": 4}}).to_string();
        assert!(super::valid_receipt(&approved, "exc-1", 3, "resolved"));
        assert!(!super::valid_receipt(&approved, "exc-1", 3, "escalated"));
    }

    #[test]
    fn review_only_for_independent_reviewer_of_awaiting_review() {
        assert!(super::can_review_action(
            true,
            "awaiting_review",
            "usr-1",
            Some("usr-9"),
            "usr-2"
        ));
        assert!(!super::can_review_action(
            false,
            "awaiting_review",
            "usr-1",
            Some("usr-9"),
            "usr-2"
        ));
        assert!(!super::can_review_action(
            true,
            "awaiting_review",
            "usr-1",
            Some("usr-9"),
            "usr-1"
        ));
        assert!(!super::can_review_action(
            true,
            "awaiting_review",
            "usr-1",
            Some("usr-2"),
            "usr-2"
        ));
        assert!(!super::can_review_action(
            true,
            "awaiting_review",
            "usr-1",
            None,
            "usr-2"
        ));
        assert!(!super::can_review_action(
            true,
            "escalated",
            "usr-1",
            Some("usr-9"),
            "usr-2"
        ));
        assert!(!super::can_review_action(
            true,
            "resolved",
            "usr-1",
            Some("usr-9"),
            "usr-2"
        ));
    }

    #[test]
    fn resolver_from_payload_cannot_review_own_resolution() {
        let data = json!({
            "actorId": "usr-2", "canWrite": false, "canReview": true,
            "people": [{"id": "usr-lead", "name": "Lead"}],
            "exceptions": [],
            "row": {
                "id": "exc-1", "company_id": "co-1", "title": "Delayed order",
                "status": "awaiting_review", "priority": "high", "owner_id": "usr-1",
                "escalation_owner_id": null, "resolved_by": "usr-2", "version": 4,
            },
        });
        let detail = super::parse_detail(&data, "co-1", "exc-1").expect("detail");
        assert_eq!(detail.row.resolved_by.as_deref(), Some("usr-2"));
        assert!(!super::can_review_action(
            detail.workspace.can_review,
            &detail.row.status,
            &detail.row.owner_id,
            detail.row.resolved_by.as_deref(),
            &detail.workspace.actor_id,
        ));
        assert!(super::can_review_action(
            detail.workspace.can_review,
            &detail.row.status,
            &detail.row.owner_id,
            detail.row.resolved_by.as_deref(),
            "usr-3",
        ));
    }

    #[test]
    fn review_body_validates_action_version_and_reason() {
        let input = super::ReviewInput {
            id: "exc-1".to_owned(),
            expected_version: 3,
            action: "approve".to_owned(),
            reason: "Evidence reviewed and accepted".to_owned(),
        };
        let body = super::review_body(&input).expect("valid review body");
        let parsed: serde_json::Value = serde_json::from_str(&body).expect("json body");
        assert_eq!(parsed["entity"], "exception");
        assert_eq!(parsed["action"], "approve");
        assert_eq!(parsed["expectedVersion"], 3);
        assert!(parsed.get("escalationOwnerId").is_none());
        assert!(parsed.get("ownerId").is_none());
        assert!(parsed.get("resolution").is_none());
        let mut bad_action = input.clone();
        bad_action.action = "escalate".to_owned();
        assert!(super::review_body(&bad_action).is_none());
        let mut short = input;
        short.reason = " no ".to_owned();
        assert!(super::review_body(&short).is_none());
    }

    #[test]
    fn workspace_keeps_only_escalated_and_review_rows_for_the_company() {
        let row = |id: &str, status: &str, owner: Option<&str>| {
            json!({
                "id": id, "company_id": "co-1", "title": "Delayed order",
                "status": status, "priority": "high", "owner_id": "usr-1",
                "escalation_owner_id": owner, "version": 2,
            })
        };
        let data = json!({
            "actorId": "usr-1", "canWrite": true, "canReview": false,
            "people": [{"id": "usr-lead", "name": "Lead"}],
            "exceptions": [
                row("exc-1", "open", None),
                row("exc-2", "escalated", Some("usr-lead")),
                row("exc-3", "in_progress", Some("usr-lead")),
                row("exc-4", "awaiting_review", None),
                row("exc-5", "resolved", None),
            ],
        });
        let workspace = super::parse_workspace(&data, "co-1").expect("workspace");
        let ids: Vec<&str> = workspace.escalations.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, ["exc-2", "exc-3", "exc-4"]);
        assert!(super::parse_workspace(&data, "co-other").is_none());
    }
}




