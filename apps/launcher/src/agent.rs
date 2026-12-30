use std::sync::Arc;

use dioxus::prelude::*;
use erpx_agent_product_ui::{HttpMenuEditorPort, MenuEditor, MenuEditorPort};

use crate::select::{Gate, gate};

#[derive(Clone)]
struct Port(Arc<dyn MenuEditorPort>);

impl PartialEq for Port {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

fn with_selector_header(
    mut headers: Vec<(String, String)>,
    held: Option<&erpx_client::Context>,
    stored: Option<String>,
) -> Vec<(String, String)> {
    let company = held
        .map(|context| context.company().to_owned())
        .or_else(|| stored.filter(|value| crate::select::valid_company_selector(value)));
    if let Some(company) = company {
        if !headers
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("x-erpx-requested-company"))
        {
            headers.push(("x-erpx-requested-company".to_owned(), company));
        }
    }
    headers
}

fn scope_key(context: &erpx_client::Context) -> String {
    fn push(out: &mut String, value: &str) {
        out.push_str(&value.len().to_string());
        out.push(':');
        out.push_str(value);
        out.push(';');
    }
    let mut out = String::new();
    push(&mut out, context.company());
    push(&mut out, context.assignment());
    push(&mut out, &context.revision().to_string());
    push(&mut out, &context.assignment_version().to_string());
    out
}

fn route_key(scope: &Scope, tick: u64) -> String {
    fn push(out: &mut String, value: &str) {
        out.push_str(&value.len().to_string());
        out.push(':');
        out.push_str(value);
        out.push(';');
    }
    fn push_opt(out: &mut String, value: Option<&str>) {
        match value {
            Some(value) => push(out, value),
            None => out.push_str("-;"),
        }
    }
    fn push_digest(out: &mut String, value: &str) {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in value.as_bytes() {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        out.push_str(&format!("{hash:016x};"));
    }
    let mut out = String::new();
    push(&mut out, &tick.to_string());
    push(&mut out, &scope.base);
    push(&mut out, &scope.slug);
    push_opt(&mut out, scope.user.as_deref());
    push_opt(&mut out, scope.context.branch());
    push_opt(&mut out, scope.context.department());
    push_opt(&mut out, scope.context.module());
    push_opt(&mut out, scope.context.destination());
    push(&mut out, &scope.headers.len().to_string());
    for (name, value) in &scope.headers {
        push(&mut out, name);
        push(&mut out, value);
    }
    match scope.context.proof() {
        Some(proof) => push_digest(&mut out, proof),
        None => out.push_str("-;"),
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Scope {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    user: Option<String>,
    context: erpx_client::Context,
}

fn port_scope(
    base: &str,
    slug: &str,
    headers: &[(String, String)],
    context: &erpx_client::Context,
    user: Option<&str>,
) -> Scope {
    Scope {
        base: base.to_owned(),
        slug: slug.to_owned(),
        headers: headers.to_vec(),
        user: user.map(str::to_owned),
        context: context.clone(),
    }
}

fn workspace_actor(scope: &Scope) -> Option<(&erpx_client::Context, &str)> {
    let actor = scope.user.as_deref().filter(|actor| {
        !actor.trim().is_empty() && actor.trim() == *actor && actor.len() <= 256
    })?;
    Some((&scope.context, actor))
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct AgentRow {
    id: String,
    name: String,
    purpose: String,
    status: String,
    version: i64,
}

fn catalog_url(base: &str, slug: &str) -> String {
    format!(
        "{}/api/v1/holdings/{}/agents",
        base.trim_end_matches('/'),
        erpx_client::wire::escape(slug)
    )
}

fn origin_of(base: &str) -> Option<String> {
    if base
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace() || ch == '\\')
    {
        return None;
    }
    let (scheme, rest) = base.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    if rest.contains('@') || rest.contains('?') || rest.contains('#') {
        return None;
    }
    let authority = rest.split('/').next()?;
    let bad_port = authority.contains(':')
        && authority
            .rsplit(':')
            .next()
            .is_some_and(|port| port.is_empty() || !port.bytes().all(|byte| byte.is_ascii_digit()));
    if authority.is_empty() || bad_port {
        return None;
    }
    Some(format!("{scheme}://{authority}"))
}

fn js_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn catalog_headers(base: &str, headers: &[(String, String)]) -> Vec<(String, String)> {
    let mut out = erpx_client::wire::public_headers(
        headers,
        &[
            "origin",
            "content-type",
            "idempotency-key",
            "x-erpx-workspace-branch",
            "x-erpx-workspace-department",
        ],
    );
    out.retain(|(name, _)| !name.to_ascii_lowercase().starts_with("x-erpx-context-"));
    if let Some(last) = out
        .iter()
        .rposition(|(name, _)| name.eq_ignore_ascii_case("x-erpx-requested-company"))
    {
        let mut index = 0;
        out.retain(|(name, _)| {
            let keep = index == last || !name.eq_ignore_ascii_case("x-erpx-requested-company");
            index += 1;
            keep
        });
    }
    if let Some(origin) = origin_of(base) {
        out.push(("origin".to_owned(), origin));
    }
    out
}

fn draft_agent_body(name: &str, purpose: &str) -> Option<serde_json::Value> {
    let name = name.trim();
    let purpose = purpose.trim();
    if !(2..=120).contains(&js_len(name)) || !(3..=3000).contains(&js_len(purpose)) {
        return None;
    }
    Some(serde_json::json!({"entity": "agent", "name": name, "purpose": purpose}))
}

fn approve_agent_body(id: &str, version: i64, reason: &str) -> Option<serde_json::Value> {
    let reason = reason.trim();
    if id.trim().is_empty() || version < 1 || !(3..=3000).contains(&js_len(reason)) {
        return None;
    }
    Some(serde_json::json!({
        "entity": "agent",
        "id": id,
        "action": "approve",
        "expectedVersion": version,
        "reason": reason,
    }))
}

fn catalog_key(body: &serde_json::Value, nonce: &str) -> String {
    erpx_client::wire::command_key("agent-catalog", &[nonce, &body.to_string()])
}

fn intent_key(
    last: Option<&(String, String)>,
    body: &serde_json::Value,
    nonce: Option<String>,
) -> Option<String> {
    let text = body.to_string();
    if let Some((seen, key)) = last {
        if seen == &text {
            return Some(key.clone());
        }
    }
    let nonce = nonce.filter(|value| !value.is_empty())?;
    Some(catalog_key(body, &nonce))
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SendError {
    message: String,
    retryable: bool,
}

fn parse_agents(body: &str) -> Result<Vec<AgentRow>, String> {
    let root: serde_json::Value =
        serde_json::from_str(body).map_err(|_| "malformed agent catalog response".to_owned())?;
    let rows = root
        .get("data")
        .and_then(|data| data.get("agents"))
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| "malformed agent catalog response".to_owned())?;
    if rows.len() > 500 {
        return Err("agent catalog response is too large".to_owned());
    }
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let text = |field: &str| {
            row.get(field)
                .and_then(serde_json::Value::as_str)
                .filter(|value| !value.is_empty() && js_len(value) <= 3000)
                .map(str::to_owned)
        };
        let (Some(id), Some(name), Some(purpose), Some(status)) = (
            text("id"),
            text("name"),
            text("purpose"),
            text("status"),
        ) else {
            return Err("malformed agent catalog response".to_owned());
        };
        if !matches!(status.as_str(), "draft" | "approved" | "rejected" | "retired") {
            return Err("malformed agent catalog response".to_owned());
        }
        let version = row
            .get("version")
            .and_then(serde_json::Value::as_i64)
            .filter(|value| *value >= 1)
            .ok_or_else(|| "malformed agent catalog response".to_owned())?;
        out.push(AgentRow {
            id,
            name,
            purpose,
            status,
            version,
        });
    }
    Ok(out)
}

fn catalog_error(status: u16, body: &str) -> String {
    match erpx_client::wire::error_message(body) {
        Some(message) if !message.trim().is_empty() => message,
        _ => format!("http {status}"),
    }
}

fn fetch_catalog(
    base: &str,
    slug: &str,
    headers: &[(String, String)],
) -> Result<Vec<AgentRow>, String> {
    use erpx_client::Transport;
    if !erpx_client::slug(slug) {
        return Err("holding slug is required".to_owned());
    }
    let reply = erpx_ui::live_transport()
        .get(&catalog_url(base, slug), &catalog_headers(base, headers))
        .map_err(|error| format!("agent catalog unavailable: {error}"))?;
    if reply.body.len() > 1_000_000 {
        return Err("agent catalog response is too large".to_owned());
    }
    if !(200..300).contains(&reply.status) {
        return Err(catalog_error(reply.status, &reply.body));
    }
    parse_agents(&reply.body)
}

fn send_catalog(
    base: &str,
    slug: &str,
    headers: &[(String, String)],
    body: &serde_json::Value,
    key: &str,
) -> Result<(), SendError> {
    use erpx_client::Transport;
    if !erpx_client::slug(slug) {
        return Err(SendError {
            message: "holding slug is required".to_owned(),
            retryable: false,
        });
    }
    let text = body.to_string();
    let mut send = catalog_headers(base, headers);
    send.push(("content-type".to_owned(), "application/json".to_owned()));
    send.push(("idempotency-key".to_owned(), key.to_owned()));
    let reply = erpx_ui::live_transport()
        .post(&catalog_url(base, slug), &send, &text)
        .map_err(|error| SendError {
            message: format!("agent catalog action outcome unknown ({key}): {error}"),
            retryable: true,
        })?;
    if (200..300).contains(&reply.status) {
        return Ok(());
    }
    Err(SendError {
        message: format!(
            "{} (idempotency-key {key})",
            catalog_error(reply.status, &reply.body)
        ),
        retryable: reply.status >= 500,
    })
}

#[component]
fn ApproveAgent(
    row: AgentRow,
    busy: bool,
    on_approve: Callback<(String, i64, String)>,
) -> Element {
    let mut reason = use_signal(String::new);
    let ready = approve_agent_body(&row.id, row.version, &reason.read()).is_some();
    let approve_id = row.id.clone();
    let approve_version = row.version;
    rsx! {
        form {
            class: "me-form",
            onsubmit: move |_| {
                if let Some(body) = approve_agent_body(&approve_id, approve_version, &reason.read()) {
                    let reason_text = body["reason"].as_str().unwrap_or_default().to_owned();
                    on_approve.call((approve_id.clone(), approve_version, reason_text));
                }
            },
            label { class: "me-label", r#for: "approve-reason-{row.id}", "Independent review reason" }
            textarea {
                id: "approve-reason-{row.id}",
                class: "me-input",
                value: "{reason.read()}",
                placeholder: "Reason (at least 3 characters)",
                oninput: move |event| reason.set(event.value()),
            }
            button {
                class: "me-button",
                r#type: "submit",
                disabled: busy || !ready,
                "Approve {row.name}"
            }
        }
    }
}

fn submit_catalog(
    body: serde_json::Value,
    mut last: Signal<Option<(String, String)>>,
    mut intent: Signal<Option<(serde_json::Value, String)>>,
    mut problem: Signal<String>,
    mut mut_stamp: Signal<u64>,
) {
    let held = (*last.read()).clone();
    let Some(key) = intent_key(held.as_ref(), &body, erpx_client::new_intent_nonce()) else {
        problem.set("Unable to prepare this action safely. Reload and retry.".to_owned());
        return;
    };
    last.set(Some((body.to_string(), key.clone())));
    problem.set(String::new());
    intent.set(Some((body, key)));
    let next_stamp = *mut_stamp.read() + 1;
    mut_stamp.set(next_stamp);
}

#[component]
fn CatalogView(base: String, slug: String, headers: Vec<(String, String)>) -> Element {
    let mut name = use_signal(String::new);
    let mut purpose = use_signal(String::new);
    let mut problem = use_signal(String::new);
    let mut intent = use_signal(|| None::<(serde_json::Value, String)>);
    let mut last = use_signal(|| None::<(String, String)>);
    let mut list_stamp = use_signal(|| 0u64);
    let mut mut_stamp = use_signal(|| 0u64);
    let list_base = base.clone();
    let list_slug = slug.clone();
    let list_headers = headers.clone();
    let list = use_resource(move || {
        let list_base = list_base.clone();
        let list_slug = list_slug.clone();
        let list_headers = list_headers.clone();
        async move {
            let _ = *list_stamp.read();
            fetch_catalog(&list_base, &list_slug, &list_headers)
        }
    });
    let post_base = base.clone();
    let post_slug = slug.clone();
    let post_headers = headers.clone();
    let mutation = use_resource(move || {
        let post_base = post_base.clone();
        let post_slug = post_slug.clone();
        let post_headers = post_headers.clone();
        async move {
            let _ = *mut_stamp.read();
            match intent.read().clone() {
                Some((body, key)) => {
                    Some(send_catalog(&post_base, &post_slug, &post_headers, &body, &key))
                }
                None => None,
            }
        }
    });
    use_effect(move || {
        if let Some(Some(Ok(()))) = mutation.read().as_ref() {
            if intent.read().is_some() {
                intent.set(None);
                last.set(None);
                problem.set(String::new());
                name.set(String::new());
                purpose.set(String::new());
                let next_stamp = *list_stamp.read() + 1;
                list_stamp.set(next_stamp);
            }
        }
        if let Some(Some(Err(error))) = mutation.read().as_ref() {
            if intent.read().is_some() {
                problem.set(error.message.clone());
                if !error.retryable {
                    last.set(None);
                }
                intent.set(None);
            }
        }
    });
    let busy = intent.read().is_some();
    let ready = draft_agent_body(&name.read(), &purpose.read()).is_some();
    let on_approve = Callback::new(move |(id, version, reason_text): (String, i64, String)| {
        if busy {
            return;
        }
        if let Some(body) = approve_agent_body(&id, version, &reason_text) {
            submit_catalog(body, last, intent, problem, mut_stamp);
        }
    });
    let rows = match list.read().as_ref() {
        Some(Ok(rows)) => rows.clone(),
        _ => Vec::new(),
    };
    rsx! {
        section { class: "me-card", aria_label: "Agent catalog",
            h2 { "Agent catalog" }
            p { class: "me-muted", "Draft agents need an independent review before a version can use them. No agent runs from this catalog." }
            if !problem.read().is_empty() {
                p { class: "me-error", role: "alert", "{problem.read()}" }
            }
            match list.read().as_ref() {
                None => rsx! { p { class: "me-muted", "Loading agent catalog…" } },
                Some(Err(error)) => rsx! { p { class: "me-error", role: "alert", "{error}" } },
                Some(Ok(_)) if rows.is_empty() => rsx! { p { class: "me-muted", "No agents yet. Draft the first agent below." } },
                Some(Ok(_)) => rsx! {
                    ul { class: "me-list",
                        for row in rows.iter() {
                            li { key: "{row.id}", class: "me-row",
                                strong { "{row.name}" }
                                " · {row.status} · v{row.version}"
                                p { class: "me-muted", "{row.purpose}" }
                                if row.status == "draft" {
                                    ApproveAgent { row: row.clone(), busy: busy, on_approve: on_approve }
                                }
                            }
                        }
                    }
                },
            }
            form {
                class: "me-form",
                onsubmit: move |_| {
                    if busy {
                        return;
                    }
                    match draft_agent_body(&name.read(), &purpose.read()) {
                        Some(body) => submit_catalog(body, last, intent, problem, mut_stamp),
                        None => problem.set("Use an Agent name of 2 to 120 characters and a purpose of at least 3 characters.".to_owned()),
                    }
                },
                h3 { "Draft agent" }
                label { class: "me-label", r#for: "catalog-name", "Name" }
                input {
                    id: "catalog-name",
                    class: "me-input",
                    value: "{name.read()}",
                    required: true,
                    oninput: move |event| name.set(event.value()),
                }
                label { class: "me-label", r#for: "catalog-purpose", "Purpose" }
                textarea {
                    id: "catalog-purpose",
                    class: "me-input",
                    value: "{purpose.read()}",
                    required: true,
                    minlength: 3,
                    placeholder: "What this agent is for (at least 3 characters)",
                    oninput: move |event| purpose.set(event.value()),
                }
                button {
                    class: "me-button",
                    r#type: "submit",
                    disabled: busy || !ready,
                    "Draft agent"
                }
            }
        }
    }
}

#[component]
fn EditorView(port: Port, slug: String) -> Element {
    MenuEditor(port.0, slug)
}

#[component]
pub fn AgentStandalone() -> Element {
    let stand = crate::select::stand("AGENT");
    let fallback = crate::select::context("AGENT");
    let (live, held_user, denied) = crate::select::use_bound_context(&stand);
    let held_context = crate::select::resolve_context(live, fallback, denied)
        .ok()
        .flatten();
    let route_tick = crate::select::use_route_tick();
    let opened = gate(held_context);
    let scoped = match &opened {
        Gate::Open(context) => Some(port_scope(
            &stand.base,
            &stand.slug,
            &with_selector_header(
                stand.headers.clone(),
                Some(context),
                crate::select::company_selector(),
            ),
            context,
            held_user.as_deref(),
        )),
        Gate::SignInRequired => None,
    };
    let mut memo = use_signal({
        let scoped = scoped.clone();
        move || (scoped, None::<Arc<dyn MenuEditorPort>>)
    });
    let Gate::Open(context) = opened else {
        return rsx! {
            div { class: "me-root",
                section { class: "me-card", aria_label: "Agent sign in required",
                    h2 { "Sign in required" }
                    p { class: "me-muted", "Sign in and choose a company workspace to open Agent." }
                }
            }
        };
    };
    let scope = scoped.expect("open gate carries a port scope");
    let current = memo.read().clone();
    if current.0.as_ref() != Some(&scope) || current.1.is_none() {
        let mut fresh = HttpMenuEditorPort::new(
            stand.base.clone(),
            stand.slug.clone(),
            scope.headers.clone(),
            erpx_ui::live_transport(),
        );
        if let Some((actor_context, actor)) = workspace_actor(&scope) {
            fresh = fresh.with_workspace_actor(actor_context.clone(), actor);
        }
        let built: Arc<dyn MenuEditorPort> = Arc::new(fresh);
        memo.set((Some(scope.clone()), Some(built)));
    }
    let port = memo.read().clone().1.expect("memoized agent port");
    let slug = stand.slug;
    let key = format!("{}|{}", scope_key(&context), route_key(&scope, route_tick));
    rsx! {
        div { class: "me-root",
            CatalogView { key: "catalog-{key}", base: stand.base.clone(), slug: slug.clone(), headers: scope.headers.clone() }
            EditorView { key: "{key}", port: Port(port), slug: slug }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Gate, approve_agent_body, catalog_error, catalog_headers, catalog_key, catalog_url,
        draft_agent_body, gate, intent_key, parse_agents, port_scope, route_key, scope_key,
        with_selector_header, workspace_actor,
    };

    #[test]
    fn gate_requires_a_live_context_and_open_carries_the_four_stamps() {
        assert_eq!(gate(None), Gate::SignInRequired);
        let context =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        let Gate::Open(open) = gate(Some(context)) else {
            panic!("held context must open the gate");
        };
        assert_eq!(open.company(), "co-acme");
        assert_eq!(open.assignment(), "as-7");
        assert_eq!(open.revision(), 4);
        assert_eq!(open.assignment_version(), 2);
    }

    #[test]
    fn selector_header_prefers_the_held_company_and_falls_back_to_the_stored_selector() {
        let held =
            erpx_client::Context::new("co-beacon", "as-7", 4, 2, None, None).expect("context");
        assert_eq!(
            with_selector_header(Vec::new(), Some(&held), Some("co-acme".to_owned())),
            vec![(
                "x-erpx-requested-company".to_owned(),
                "co-beacon".to_owned()
            )]
        );
        assert_eq!(
            with_selector_header(Vec::new(), None, Some("co-beacon".to_owned())),
            vec![(
                "x-erpx-requested-company".to_owned(),
                "co-beacon".to_owned()
            )]
        );
        assert_eq!(with_selector_header(Vec::new(), None, None), Vec::new());
        assert_eq!(
            with_selector_header(Vec::new(), None, Some("bad\nco".to_owned())),
            Vec::new()
        );
    }

    #[test]
    fn selector_header_never_duplicates_an_existing_requested_company() {
        let held =
            erpx_client::Context::new("co-beacon", "as-7", 4, 2, None, None).expect("context");
        let existing = vec![("X-ERPX-Requested-Company".to_owned(), "co-acme".to_owned())];
        assert_eq!(
            with_selector_header(existing.clone(), Some(&held), None),
            existing
        );
    }

    #[test]
    fn denied_or_contested_context_never_opens_editor() {
        let ctx = |company: &str, assignment: &str, revision: u64, version: u64| {
            erpx_client::Context::new(company, assignment, revision, version, None, None)
                .expect("context")
        };
        let live = ctx("co-acme", "as-7", 4, 2);
        let fallback = ctx("co-acme", "as-7", 4, 2);
        assert_eq!(gate(None), Gate::SignInRequired);
        for denied in [
            crate::select::resolve_context(Some(live.clone()), Some(fallback.clone()), true)
                .ok()
                .flatten(),
            crate::select::resolve_context(None, Some(fallback.clone()), true)
                .ok()
                .flatten(),
            crate::select::resolve_context(Some(live.clone()), None, true)
                .ok()
                .flatten(),
            crate::select::resolve_context(None, None, true)
                .ok()
                .flatten(),
        ] {
            assert_eq!(gate(denied), Gate::SignInRequired);
        }
        for contested in [
            ctx("co-other", "as-7", 4, 2),
            ctx("co-acme", "as-9", 4, 2),
            ctx("co-acme", "as-7", 5, 2),
            ctx("co-acme", "as-7", 4, 3),
        ] {
            let mismatched =
                crate::select::resolve_context(Some(live.clone()), Some(contested.clone()), false)
                    .ok()
                    .flatten();
            assert_eq!(gate(mismatched), Gate::SignInRequired);
            let flipped =
                crate::select::resolve_context(Some(contested.clone()), Some(live.clone()), false)
                    .ok()
                    .flatten();
            assert_eq!(gate(flipped), Gate::SignInRequired);
        }
        let scoped = erpx_client::Context::new(
            "co-acme",
            "as-7",
            4,
            2,
            Some("main".to_owned()),
            Some("ops".to_owned()),
        )
        .expect("context");
        for contested in [
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("east".to_owned()),
                Some("ops".to_owned()),
            )
            .expect("context"),
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                Some("main".to_owned()),
                Some("sales".to_owned()),
            )
            .expect("context"),
        ] {
            let mismatched =
                crate::select::resolve_context(Some(scoped.clone()), Some(contested), false)
                    .ok()
                    .flatten();
            assert_eq!(gate(mismatched), Gate::SignInRequired);
        }
        let scoped_agreed =
            crate::select::resolve_context(Some(scoped.clone()), Some(scoped), false)
                .ok()
                .flatten();
        assert!(matches!(gate(scoped_agreed), Gate::Open(_)));
        let agreed =
            crate::select::resolve_context(Some(live.clone()), Some(fallback.clone()), false)
                .ok()
                .flatten();
        assert!(matches!(gate(agreed), Gate::Open(_)));
        let fallback_only =
            crate::select::resolve_context(None, Some(fallback), false)
                .ok()
                .flatten();
        assert!(matches!(gate(fallback_only), Gate::Open(_)));
        let live_only = crate::select::resolve_context(Some(live), None, false)
            .ok()
            .flatten();
        assert!(matches!(gate(live_only), Gate::Open(_)));
    }

    #[test]
    fn standalone_mount_bootstraps_and_gates_before_any_agent_fetch() {
        let source = include_str!("agent.rs");
        let start = source.find("pub fn AgentStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let boot = mount
            .find("crate::select::use_bound_context(&stand)")
            .expect("bootstrap");
        assert_eq!(
            mount.matches("crate::select::use_bound_context(&stand)").count(),
            1
        );
        assert!(mount.contains(
            "let (live, held_user, denied) = crate::select::use_bound_context(&stand);"
        ));
        assert!(!mount.contains("crate::select::live_context"));
        assert!(!mount.contains("live_context(&stand.base"));
        assert!(!source[..start].contains("fn live_context"));
        assert!(!source[..start].contains("fn company_selector"));
        assert!(!mount.contains(".or(fallback)"));
        assert_eq!(mount.matches("use_signal").count(), 1);
        assert!(mount.contains("held_user.as_deref()"));
        let fallback_at = mount
            .find("crate::select::context(\"AGENT\")")
            .expect("fallback");
        let resolve_at = mount
            .find("crate::select::resolve_context(live, fallback, denied)")
            .expect("resolve");
        assert!(mount.contains(".ok()\n        .flatten()"));
        let gate_at = mount.find("Gate::Open").expect("gate");
        let header_at = mount.find("with_selector_header(").expect("selector header");
        let company_at = mount
            .find("crate::select::company_selector()")
            .expect("company selector");
        let port = mount.find("HttpMenuEditorPort::new").expect("port");
        let scope_at = mount.find("scope_key(&context)").expect("scope key");
        let view = mount.find("EditorView").expect("view");
        let memo_at = mount.find("use_signal").expect("port memo");
        let gate_return_at = mount
            .find("let Gate::Open(context) = opened else")
            .expect("denied return");
        let build_at = mount
            .find("current.0.as_ref() != Some(&scope)")
            .expect("scope check");
        assert!(fallback_at < boot && boot < resolve_at);
        assert!(boot < resolve_at && resolve_at < gate_at);
        assert!(gate_at < header_at && header_at < company_at && company_at < port);
        assert!(gate_at < port && port < scope_at && scope_at < view);
        assert!(gate_at < memo_at && memo_at < gate_return_at);
        assert!(memo_at < build_at && build_at < port);
        assert!(mount.contains("key: \"{key}\""));
        assert!(mount.contains("Sign in required"));
        assert!(source.contains("MenuEditor(port.0, slug)"));
        let helper = source.find("fn scope_key").expect("scope helper");
        let helper_body = &source[helper..start];
        assert!(helper_body.contains("context.company()"));
        assert!(helper_body.contains("context.assignment()"));
        assert!(helper_body.contains("context.revision()"));
        assert!(helper_body.contains("context.assignment_version()"));
    }

    #[test]
    fn second_window_route_keeps_its_own_stamps_on_the_shared_editor() {
        let ctx = |company: &str, assignment: &str| {
            erpx_client::Context::new(company, assignment, 4, 2, None, None).expect("context")
        };
        let first = ctx("co-acme", "as-7");
        let second = ctx("co-beacon", "as-9");
        let contested =
            crate::select::resolve_context(Some(second.clone()), Some(first.clone()), false)
                .ok()
                .flatten();
        assert_eq!(gate(contested), Gate::SignInRequired);
        let agreed =
            crate::select::resolve_context(Some(second.clone()), Some(second.clone()), false)
                .ok()
                .flatten();
        let Gate::Open(open) = gate(agreed) else {
            panic!("agreed second window must open");
        };
        assert_eq!(open.company(), "co-beacon");
        assert_eq!(open.assignment(), "as-9");
        assert_eq!(
            with_selector_header(Vec::new(), Some(&open), Some("co-acme".to_owned())),
            vec![(
                "x-erpx-requested-company".to_owned(),
                "co-beacon".to_owned()
            )]
        );
        assert_ne!(scope_key(&first), scope_key(&second));
    }

    #[test]
    fn scope_key_changes_on_any_core_stamp_change() {
        let ctx = |company: &str, assignment: &str, revision: u64, version: u64| {
            erpx_client::Context::new(company, assignment, revision, version, None, None)
                .expect("context")
        };
        let base = ctx("co-acme", "as-7", 4, 2);
        assert_eq!(scope_key(&base), "7:co-acme;4:as-7;1:4;1:2;");
        assert_eq!(scope_key(&base), scope_key(&ctx("co-acme", "as-7", 4, 2)));
        assert_ne!(scope_key(&base), scope_key(&ctx("co-other", "as-7", 4, 2)));
        assert_ne!(scope_key(&base), scope_key(&ctx("co-acme", "as-9", 4, 2)));
        assert_ne!(scope_key(&base), scope_key(&ctx("co-acme", "as-7", 5, 2)));
        assert_ne!(scope_key(&base), scope_key(&ctx("co-acme", "as-7", 4, 3)));
    }

    #[test]
    fn port_scope_stable_until_user_header_or_context_changes() {
        let ctx =
            |company: &str, assignment: &str, revision: u64, version: u64, branch: Option<&str>| {
                erpx_client::Context::new(
                    company,
                    assignment,
                    revision,
                    version,
                    branch.map(str::to_owned),
                    Some("ops".to_owned()),
                )
                .expect("context")
            };
        let context = ctx("co-acme", "as-7", 4, 2, Some("main"));
        let headers = vec![(
            "x-erpx-requested-company".to_owned(),
            "co-acme".to_owned(),
        )];
        let first = port_scope(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &context,
            Some("u-1"),
        );
        assert_eq!(
            first,
            port_scope(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &context,
                Some("u-1")
            )
        );
        assert_ne!(
            first,
            port_scope(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &context,
                Some("u-2")
            )
        );
        assert_ne!(
            first,
            port_scope("http://127.0.0.1:3100", "acme", &headers, &context, None)
        );
        let other_headers = vec![(
            "x-erpx-requested-company".to_owned(),
            "co-beacon".to_owned(),
        )];
        assert_ne!(
            first,
            port_scope(
                "http://127.0.0.1:3100",
                "acme",
                &other_headers,
                &context,
                Some("u-1")
            )
        );
        assert_ne!(
            first,
            port_scope("http://127.0.0.1:3100", "acme", &[], &context, Some("u-1"))
        );
        assert_ne!(
            first,
            port_scope(
                "https://api.example.test",
                "acme",
                &headers,
                &context,
                Some("u-1")
            )
        );
        assert_ne!(
            first,
            port_scope(
                "http://127.0.0.1:3100",
                "beacon",
                &headers,
                &context,
                Some("u-1")
            )
        );
        for changed in [
            ctx("co-other", "as-7", 4, 2, Some("main")),
            ctx("co-acme", "as-9", 4, 2, Some("main")),
            ctx("co-acme", "as-7", 5, 2, Some("main")),
            ctx("co-acme", "as-7", 4, 3, Some("main")),
            ctx("co-acme", "as-7", 4, 2, Some("east")),
            ctx("co-acme", "as-7", 4, 2, None),
        ] {
            assert_ne!(
                first,
                port_scope(
                    "http://127.0.0.1:3100",
                    "acme",
                    &headers,
                    &changed,
                    Some("u-1")
                )
            );
        }
        let branched = ctx("co-acme", "as-7", 4, 2, Some("east"));
        assert_eq!(scope_key(&context), scope_key(&branched));
        for changed in [
            context.clone().with_module("ops"),
            context.clone().with_destination("ops"),
            context.clone().with_proof("proof-b"),
        ] {
            assert_ne!(
                first,
                port_scope(
                    "http://127.0.0.1:3100",
                    "acme",
                    &headers,
                    &changed,
                    Some("u-1")
                )
            );
        }
    }

    #[test]
    fn standalone_mount_binds_verified_scope_actor_and_fails_closed_without_one() {
        let context =
            erpx_client::Context::new("co-acme", "as-7", 4, 2, None, None).expect("context");
        let headers = vec![(
            "x-erpx-requested-company".to_owned(),
            "co-acme".to_owned(),
        )];
        let scoped = port_scope(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &context,
            Some("u-1"),
        );
        let (bound_context, actor) = workspace_actor(&scoped).expect("verified actor");
        assert_eq!(bound_context, &context);
        assert_eq!(actor, "u-1");
        for absent in [None, Some(""), Some("  ")] {
            let unbound = port_scope(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &context,
                absent,
            );
            assert_eq!(workspace_actor(&unbound), None);
            assert_ne!(scoped, unbound);
        }
        for padded in [" u-1", "u-1 ", "u-1\t"] {
            let unbound = port_scope(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &context,
                Some(padded),
            );
            assert_eq!(workspace_actor(&unbound), None);
            assert_ne!(scoped, unbound);
        }
        let oversized = "u".repeat(257);
        let unbound = port_scope(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &context,
            Some(oversized.as_str()),
        );
        assert_eq!(workspace_actor(&unbound), None);
        let exact_limit = "u".repeat(256);
        let bounded = port_scope(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &context,
            Some(exact_limit.as_str()),
        );
        assert_eq!(workspace_actor(&bounded).expect("actor").1, exact_limit.as_str());
        let switched = port_scope(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &context,
            Some("u-2"),
        );
        assert_ne!(scoped, switched);
        assert_eq!(workspace_actor(&switched).expect("actor").1, "u-2");
        for changed in [
            context.clone().with_module("sales"),
            context.clone().with_destination("sales"),
            erpx_client::Context::new("co-beacon", "as-7", 4, 2, None, None)
                .expect("context"),
        ] {
            let rescoped = port_scope(
                "http://127.0.0.1:3100",
                "acme",
                &headers,
                &changed,
                Some("u-1"),
            );
            assert_ne!(scoped, rescoped);
            assert_eq!(workspace_actor(&rescoped).expect("actor").0, &changed);
        }
        let source = include_str!("agent.rs");
        let start = source.find("pub fn AgentStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        let build_at = mount
            .find("current.0.as_ref() != Some(&scope)")
            .expect("scope check");
        let port_at = mount.find("HttpMenuEditorPort::new").expect("port");
        let bind_at = mount.find("workspace_actor(&scope)").expect("actor lookup");
        let call_at = mount.find(".with_workspace_actor(").expect("actor bind");
        assert_eq!(mount.matches(".with_workspace_actor(").count(), 1);
        assert!(build_at < port_at && port_at < bind_at && bind_at < call_at);
        assert!(mount.contains("if let Some((actor_context, actor)) = workspace_actor(&scope)"));
        assert!(mount.contains("fresh.with_workspace_actor(actor_context.clone(), actor)"));
        assert!(!mount[call_at..].contains("held_user"));
        let helper = source.find("fn workspace_actor").expect("actor helper");
        let helper_body = &source[helper..start];
        assert!(helper_body.contains("scope.user.as_deref()"));
        assert!(helper_body.contains("&scope.context"));
        assert!(helper_body.contains("!actor.trim().is_empty()"));
    }

    #[test]
    fn route_tick_and_screen_change_invalidate_detail_state() {
        let ctx = |branch: Option<&str>| {
            erpx_client::Context::new(
                "co-acme",
                "as-7",
                4,
                2,
                branch.map(str::to_owned),
                Some("ops".to_owned()),
            )
            .expect("context")
        };
        let headers = vec![(
            "x-erpx-requested-company".to_owned(),
            "co-acme".to_owned(),
        )];
        let main = port_scope(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &ctx(Some("main")),
            Some("u-1"),
        );
        assert_eq!(route_key(&main, 3), route_key(&main, 3));
        assert_ne!(route_key(&main, 3), route_key(&main, 4));
        let east = port_scope(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &ctx(Some("east")),
            Some("u-1"),
        );
        assert_eq!(scope_key(&main.context), scope_key(&east.context));
        assert_ne!(route_key(&main, 3), route_key(&east, 3));
        let other_user = port_scope(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &ctx(Some("main")),
            Some("u-2"),
        );
        assert_ne!(route_key(&main, 3), route_key(&other_user, 3));
        let module = port_scope(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &ctx(Some("main")).with_module("sales"),
            Some("u-1"),
        );
        assert_ne!(route_key(&main, 3), route_key(&module, 3));
        let source = include_str!("agent.rs");
        let start = source.find("pub fn AgentStandalone").expect("mount");
        let rest = &source[start..];
        let end = rest.find("#[cfg(test)]").expect("tests");
        let mount = &rest[..end];
        assert_eq!(mount.matches("crate::select::use_route_tick()").count(), 1);
        let tick_at = mount
            .find("crate::select::use_route_tick()")
            .expect("route tick");
        let gate_return_at = mount
            .find("let Gate::Open(context) = opened else")
            .expect("denied return");
        let port_at = mount.find("HttpMenuEditorPort::new").expect("port");
        assert!(tick_at < gate_return_at && gate_return_at < port_at);
        assert!(mount.contains("route_key(&scope, route_tick)"));
        assert!(mount.contains("key: \"{key}\""));
    }

    #[test]
    fn company_change_keys_never_collide_across_pipe_boundaries() {
        let first_context = erpx_client::Context::new(
            "a|b",
            "c",
            4,
            2,
            Some("x".to_owned()),
            None,
        )
        .expect("context");
        let second_context = erpx_client::Context::new(
            "a",
            "b|c",
            4,
            2,
            Some("b".to_owned()),
            Some("x".to_owned()),
        )
        .expect("context");
        assert_ne!(
            scope_key(&first_context),
            scope_key(&second_context)
        );
        let headers = vec![(
            "x-erpx-requested-company".to_owned(),
            "a|b".to_owned(),
        )];
        let first = port_scope(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &first_context,
            Some("u-1"),
        );
        let second_headers = vec![(
            "x-erpx-requested-company".to_owned(),
            "a".to_owned(),
        )];
        let second = port_scope(
            "http://127.0.0.1:3100",
            "acme",
            &second_headers,
            &second_context.clone(),
            Some("u-1"),
        );
        assert_ne!(route_key(&first, 3), route_key(&second, 3));
        let reproofed = port_scope(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &first_context.clone().with_proof("proof-b"),
            Some("u-1"),
        );
        let proved = port_scope(
            "http://127.0.0.1:3100",
            "acme",
            &headers,
            &first_context.with_proof("proof-a"),
            Some("u-1"),
        );
        assert_ne!(route_key(&proved, 3), route_key(&reproofed, 3));
        let other_headers = vec![("cookie".to_owned(), "bb".to_owned())];
        let cookie_first = port_scope(
            "http://127.0.0.1:3100",
            "acme",
            &other_headers,
            &second_context,
            Some("u-1"),
        );
        let cookie_second = port_scope(
            "http://127.0.0.1:3100",
            "acme",
            &vec![("cookie".to_owned(), "aa".to_owned())],
            &second_context,
            Some("u-1"),
        );
        assert_ne!(
            route_key(&cookie_first, 3),
            route_key(&cookie_second, 3)
        );
    }

    #[test]
    fn catalog_url_escapes_slug_and_trims_base() {
        assert_eq!(
            catalog_url("http://127.0.0.1:3100/", "acme"),
            "http://127.0.0.1:3100/api/v1/holdings/acme/agents"
        );
        assert_eq!(
            catalog_url("http://127.0.0.1:3100", "a/b"),
            "http://127.0.0.1:3100/api/v1/holdings/a%2Fb/agents"
        );
    }

    #[test]
    fn catalog_headers_strip_context_keep_last_company_and_set_origin() {
        let headers = vec![
            ("x-erpx-context-company".to_owned(), "co-old".to_owned()),
            (
                "x-erpx-requested-company".to_owned(),
                "co-first".to_owned(),
            ),
            ("cookie".to_owned(), "session=held".to_owned()),
            (
                "x-erpx-requested-company".to_owned(),
                "co-last".to_owned(),
            ),
            ("origin".to_owned(), "https://elsewhere.example".to_owned()),
        ];
        let out = catalog_headers("https://acme.example.test/app", &headers);
        assert!(
            !out.iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("x-erpx-context-company"))
        );
        assert_eq!(
            out.iter()
                .filter(|(name, _)| name.eq_ignore_ascii_case("x-erpx-requested-company"))
                .map(|(_, value)| value.as_str())
                .collect::<Vec<_>>(),
            vec!["co-last"]
        );
        assert_eq!(
            out.iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("origin"))
                .map(|(_, value)| value.as_str()),
            Some("https://acme.example.test")
        );
        assert!(
            catalog_headers("not-a-url", &headers)
                .iter()
                .all(|(name, _)| !name.eq_ignore_ascii_case("origin"))
        );
        for rejected in [
            "ftp://acme.example.test",
            "https://user@acme.example.test",
            "https://acme.example.test?x=1",
            "HTTPS://acme.example.test:bad",
        ] {
            assert!(
                catalog_headers(rejected, &headers)
                    .iter()
                    .all(|(name, _)| !name.eq_ignore_ascii_case("origin")),
                "{rejected} must not yield an origin"
            );
        }
        assert_eq!(
            catalog_headers("HTTPS://acme.example.test/app", &headers)
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("origin"))
                .map(|(_, value)| value.as_str()),
            Some("https://acme.example.test")
        );
    }

    #[test]
    fn draft_and_approve_bodies_mirror_governance_contract() {
        assert_eq!(
            draft_agent_body("  Helper  ", "  Triages finance mail  ").unwrap(),
            serde_json::json!({"entity": "agent", "name": "Helper", "purpose": "Triages finance mail"})
        );
        assert!(draft_agent_body("x", "Triages finance mail").is_none());
        assert!(draft_agent_body("Helper", "ab").is_none());
        assert!(draft_agent_body("Helper", "   ").is_none());
        assert!(draft_agent_body(&"😀".repeat(61), "Triages finance mail").is_none());
        assert!(draft_agent_body("Helper", &"p".repeat(3001)).is_none());
        assert!(draft_agent_body("Helper", &"😀".repeat(1501)).is_none());
        assert!(draft_agent_body("Helper", &"p".repeat(3000)).is_some());
        assert_eq!(
            approve_agent_body("agent-1", 2, "  Reviewed the purpose  ").unwrap(),
            serde_json::json!({"entity": "agent", "id": "agent-1", "action": "approve", "expectedVersion": 2, "reason": "Reviewed the purpose"})
        );
        assert!(approve_agent_body("", 1, "Reviewed the purpose").is_none());
        assert!(approve_agent_body("agent-1", 0, "Reviewed the purpose").is_none());
        assert!(approve_agent_body("agent-1", 1, "no").is_none());
        assert!(approve_agent_body("agent-1", 1, &"r".repeat(3001)).is_none());
        assert!(approve_agent_body("agent-1", 1, &"😀".repeat(1501)).is_none());
    }

    #[test]
    fn catalog_key_binds_nonce_and_body_and_is_valid() {
        let first = draft_agent_body("Helper", "Triages finance mail").unwrap();
        let other = draft_agent_body("Helper", "Triages support mail").unwrap();
        assert_eq!(catalog_key(&first, "nonce-1"), catalog_key(&first, "nonce-1"));
        assert_ne!(
            catalog_key(&first, "nonce-1"),
            catalog_key(&first, "nonce-2")
        );
        assert_ne!(
            catalog_key(&first, "nonce-1"),
            catalog_key(&other, "nonce-1")
        );
        assert!(erpx_client::wire::valid_command_key(&catalog_key(
            &first,
            "nonce-1"
        )));
    }

    #[test]
    fn intent_key_reuses_retained_key_only_for_the_same_body() {
        let body = draft_agent_body("Helper", "Triages finance mail").unwrap();
        let retained = (body.to_string(), catalog_key(&body, "nonce-1"));
        assert_eq!(
            intent_key(Some(&retained), &body, Some("nonce-2".to_owned())),
            Some(retained.1.clone())
        );
        assert_eq!(
            intent_key(Some(&retained), &body, None),
            Some(retained.1.clone())
        );
        let other = draft_agent_body("Helper", "Triages support mail").unwrap();
        assert_eq!(
            intent_key(Some(&retained), &other, Some("nonce-2".to_owned())),
            Some(catalog_key(&other, "nonce-2"))
        );
        assert_eq!(intent_key(Some(&retained), &other, None), None);
        assert_eq!(
            intent_key(Some(&retained), &other, Some(String::new())),
            None
        );
        assert_eq!(
            intent_key(None, &body, Some("nonce-3".to_owned())),
            Some(catalog_key(&body, "nonce-3"))
        );
        assert_eq!(intent_key(None, &body, None), None);
    }

    #[test]
    fn parse_agents_reads_envelope_and_rejects_malformed_rows() {
        let body = r#"{"data":{"agents":[{"id":"agent-1","name":"Helper","purpose":"Triages finance mail","status":"draft","version":1},{"id":"agent-2","name":"Reviewer","purpose":"Reviews drafts","status":"approved","version":3}]}}"#;
        let rows = parse_agents(body).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].name, "Helper");
        assert_eq!(rows[0].status, "draft");
        assert_eq!(rows[1].version, 3);
        assert!(parse_agents(r#"{"agents":[]}"#).is_err());
        assert!(parse_agents(r#"{"data":{"agents":[{"id":"a","name":"N","purpose":"Purp","status":"running","version":1}]}}"#).is_err());
        assert!(parse_agents(r#"{"data":{"agents":[{"id":"a","name":"N","purpose":"Purp","status":"draft","version":0}]}}"#).is_err());
        assert!(parse_agents(r#"{"data":{"agents":[{"name":"N","purpose":"Purp","status":"draft","version":1}]}}"#).is_err());
        assert!(parse_agents("not json").is_err());
        let long_purpose = serde_json::json!({"data": {"agents": [{"id": "agent-1", "name": "Helper", "purpose": "p".repeat(2500), "status": "draft", "version": 1}]}}).to_string();
        assert_eq!(parse_agents(&long_purpose).unwrap().len(), 1);
        let many = (0..501)
            .map(|index| {
                serde_json::json!({"id": format!("agent-{index}"), "name": "N", "purpose": "Purp", "status": "draft", "version": 1})
            })
            .collect::<Vec<_>>();
        let body = serde_json::json!({"data": {"agents": many}}).to_string();
        assert!(parse_agents(&body).is_err());
    }

    #[test]
    fn catalog_error_prefers_server_message() {
        assert_eq!(
            catalog_error(409, r#"{"error":{"code":"CONFLICT","message":"Record changed."}}"#),
            "Record changed."
        );
        assert_eq!(catalog_error(503, "{}"), "http 503");
    }

    #[test]
    fn standalone_mount_renders_catalog_after_gate_with_scoped_headers() {
        let source = include_str!("agent.rs");
        let start = source.find("pub fn AgentStandalone").expect("mount");
        let rest = &source[start..];
        let mount = &rest[..rest.find("#[cfg(test)]").expect("tests")];
        let gate_return_at = mount
            .find("let Gate::Open(context) = opened else")
            .expect("denied return");
        let catalog_at = mount.find("CatalogView {").expect("catalog");
        assert!(gate_return_at < catalog_at);
        assert!(mount.contains("headers: scope.headers.clone()"));
        assert!(mount.contains("key: \"catalog-{key}\""));
        let catalog_start = source.find("fn CatalogView").expect("catalog view");
        let catalog_end = source[catalog_start..]
            .find("#[component]\nfn EditorView")
            .expect("editor view");
        let catalog = &source[catalog_start..catalog_start + catalog_end];
        assert!(catalog.contains("fetch_catalog(&list_base, &list_slug, &list_headers)"));
        assert!(catalog.contains("send_catalog(&post_base, &post_slug, &post_headers, &body, &key)"));
        assert!(source.contains("erpx_client::new_intent_nonce()"));
        assert!(catalog.contains("No agent runs from this catalog."));
        assert!(!catalog.contains("generate_workspace"));
        assert!(!catalog.contains("execute_owner_write"));
    }
}
