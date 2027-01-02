use std::sync::Arc;

use dioxus::prelude::*;

use super::apps::{ApsExecutiveListView, AppsPort};
use super::areas::area_tiles;
use super::client_config::{default_base, live_config, setting};
use super::company_selector::{
    Confirmed, company_snapshot, context_live, now_millis, selector_stamp,
    stored_company_selector,
};
use super::errors::ordered_sections;
use super::{blocked_transport, client_transport, denied_area, held_context, with_selector_header};

#[derive(Clone)]
pub(super) struct AgentPort(pub(super) Arc<dyn erpx_agent_product_ui::MenuEditorPort>);

impl PartialEq for AgentPort {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

pub(super) fn live_agent_port(held: Option<erpx_client::Context>, user: Option<String>) -> AgentPort {
    let context = held_context(held);
    let headers = match setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => vec![("cookie".to_owned(), cookie)],
        None => Vec::new(),
    };
    let (base, slug, anchor, transport) = match live_config() {
        Ok(config) => (
            config.base.clone(),
            config.slug.clone(),
            config.anchor.clone(),
            client_transport(config.fingerprint.clone()),
        ),
        Err(error) => (
            default_base(),
            String::new(),
            String::new(),
            blocked_transport(error),
        ),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let headers = {
        let mut headers = headers;
        if let Some(host) = anchor.split("://").nth(1).filter(|host| !host.is_empty()) {
            headers.push(("host".to_owned(), host.to_owned()));
        }
        headers
    };
    #[cfg(target_arch = "wasm32")]
    let _ = &anchor;
    let headers = with_selector_header(headers, context.as_ref(), stored_company_selector());
    let http = erpx_agent_product_ui::HttpMenuEditorPort::new(base, slug, headers, transport);
    let http = match (&context, &user) {
        (Some(context), Some(actor))
            if !actor.trim().is_empty() && actor.trim() == actor.as_str() && actor.len() <= 256 =>
        {
            http.with_workspace_actor(context.clone(), actor.clone())
        }
        _ => http,
    };
    AgentPort(Arc::new(http))
}

pub(super) const AGENT_WORKSPACE_UNAVAILABLE_TEXT: &str =
    "Published supplementary workspace is not available for this workspace.";

pub(super) trait AgentWorkspacePort: Send + Sync {
    fn published_workspace(&self, menu_id: &str) -> Result<String, String>;
}

pub(super) struct LiveAgentWorkspace<T> {
    pub(super) base: String,
    pub(super) slug: String,
    pub(super) headers: Vec<(String, String)>,
    pub(super) transport: T,
    pub(super) context: Option<erpx_client::Context>,
    pub(super) user: Option<String>,
}

fn agent_workspace_origin(base: &str) -> Option<String> {
    let (scheme, rest) = base.split_once("://")?;
    let mut scheme_chars = scheme.chars();
    if !scheme_chars
        .next()
        .is_some_and(|ch| ch.is_ascii_alphabetic())
    {
        return None;
    }
    if !scheme
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '.'))
    {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    Some(format!("{scheme}://{authority}"))
}

impl<T: erpx_client::Transport + Send + Sync> AgentWorkspacePort for LiveAgentWorkspace<T> {
    fn published_workspace(&self, menu_id: &str) -> Result<String, String> {
        use erpx_client::Transport as _;
        let unavailable = || AGENT_WORKSPACE_UNAVAILABLE_TEXT.to_owned();
        if !erpx_agent_product_ui::port::menu_id_ok(menu_id) || !erpx_client::slug(&self.slug) {
            return Err(unavailable());
        }
        let authorized = self.context.is_some()
            && self.user.as_deref().is_some_and(|actor| {
                !actor.trim().is_empty() && actor.trim() == actor && actor.len() <= 256
            });
        if !authorized {
            return Err(unavailable());
        }
        let url = format!(
            "{}/api/v1/holdings/{}/agent/supplementary-menus/{}/published/workspace",
            self.base.trim_end_matches('/'),
            erpx_client::wire::escape(&self.slug),
            erpx_client::wire::escape(menu_id)
        );
        let reply = self
            .transport
            .get(&url, &self.headers)
            .map_err(|_| unavailable())?;
        if reply.body.len() > 1_000_000 || !(200..300).contains(&reply.status) {
            return Err(unavailable());
        }
        let root = erpx_client::wire::json_value(&reply.body).map_err(|_| unavailable())?;
        root.get("data")
            .filter(|data| data.is_object())
            .map(|data| data.to_string())
            .ok_or_else(unavailable)
    }
}

#[derive(Clone)]
pub(super) struct AgentWorkspaceWrap(pub(super) Arc<dyn AgentWorkspacePort>);

impl PartialEq for AgentWorkspaceWrap {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

pub(super) fn live_agent_workspace_port(
    held: Option<erpx_client::Context>,
    user: Option<String>,
) -> AgentWorkspaceWrap {
    let context = held_context(held);
    let headers = match setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => vec![("cookie".to_owned(), cookie)],
        None => Vec::new(),
    };
    let (base, slug, anchor, transport) = match live_config() {
        Ok(config) => (
            config.base.clone(),
            config.slug.clone(),
            config.anchor.clone(),
            client_transport(config.fingerprint.clone()),
        ),
        Err(error) => (
            default_base(),
            String::new(),
            String::new(),
            blocked_transport(error),
        ),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let headers = {
        let mut headers = headers;
        if let Some(host) = anchor.split("://").nth(1).filter(|host| !host.is_empty()) {
            headers.push(("host".to_owned(), host.to_owned()));
        }
        headers
    };
    #[cfg(target_arch = "wasm32")]
    let _ = &anchor;
    let mut headers =
        with_selector_header(headers, context.as_ref(), stored_company_selector());
    if let Some(origin) = agent_workspace_origin(&base) {
        headers.push(("origin".to_owned(), origin));
    }
    AgentWorkspaceWrap(Arc::new(LiveAgentWorkspace {
        base,
        slug,
        headers,
        transport,
        context,
        user,
    }))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct AgentWorkspace {
    pub(super) document: crate::WorkspaceDocumentView,
    pub(super) page: String,
    pub(super) menu_version: i64,
}

pub(super) fn agent_workspace_from_wire(wire: &str) -> Option<AgentWorkspace> {
    let published = erpx_contracts::workspace::parse_published_workspace(wire).ok()?;
    Some(AgentWorkspace {
        document: published.document,
        page: published.page_id,
        menu_version: published.menu_version,
    })
}

fn agent_scope_stamp(
    work: Option<&erpx_client::WorkContext>,
    snapshot: Option<&Confirmed>,
) -> String {
    format!(
        "{}|{}",
        selector_stamp(snapshot),
        work.and_then(|work| work.user_id()).unwrap_or_default()
    )
}

pub(super) fn agent_load_current(
    expected: &str,
    got: Option<&(String, Result<AgentWorkspace, String>)>,
) -> Option<Result<AgentWorkspace, String>> {
    let (stamp, result) = got?;
    (stamp == expected).then(|| result.clone())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct CatalogView {
    pub(super) apps: Vec<(String, String, String)>,
    pub(super) modules: Vec<String>,
    pub(super) fields: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum CatalogState {
    Denied(String),
    Unavailable,
    Ready(CatalogView),
}

pub(super) fn catalog_state(
    work: Option<&erpx_client::WorkContext>,
    preference: Option<&erpx_client::Preference>,
) -> CatalogState {
    if let Some(term) = denied_area(Some("catalogue"), work, preference) {
        return CatalogState::Denied(term);
    }
    let Some(work) = work.filter(|work| context_live(work)) else {
        return CatalogState::Unavailable;
    };
    CatalogState::Ready(CatalogView {
        apps: ordered_sections(Some(work), preference)
            .iter()
            .map(|section| {
                (
                    section.id().to_owned(),
                    section.label().to_owned(),
                    section.permission().unwrap_or("Start page").to_owned(),
                )
            })
            .collect(),
        modules: work.modules().to_vec(),
        fields: area_tiles(Some(work))
            .iter()
            .map(|tile| (tile.label.clone(), tile.caption()))
            .collect(),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum IndexState {
    Unavailable,
    Ready(&'static str),
}

pub(super) fn index_state(work: Option<&erpx_client::WorkContext>, title: &'static str) -> IndexState {
    if work.filter(|work| context_live(work)).is_some() {
        IndexState::Ready(title)
    } else {
        IndexState::Unavailable
    }
}

#[component]
pub(super) fn TasksIndexPanel(work: Option<erpx_client::WorkContext>) -> Element {
    match index_state(work.as_ref(), "tasks") {
        IndexState::Unavailable => rsx! {
            section { class: "fx-card", aria_label: "Tasks",
                p { class: "fx-muted", "Tasks index is unavailable for this workspace." }
            }
        },
        IndexState::Ready(title) => rsx! {
            section { class: "fx-card", aria_label: "{title}",
                h2 { class: "fx-h2", "{title}" }
                p { class: "fx-muted", "Choose a page in your current work scope." }
                p { "No pages are available for your selected work role." }
            }
        },
    }
}

#[component]
pub(super) fn RecordDetailsIndexPanel(work: Option<erpx_client::WorkContext>) -> Element {
    match index_state(work.as_ref(), "record-details") {
        IndexState::Unavailable => rsx! {
            section { class: "fx-card", aria_label: "Record details",
                p { class: "fx-muted", "Record details index is unavailable for this workspace." }
            }
        },
        IndexState::Ready(title) => rsx! {
            section { class: "fx-card", aria_label: "{title}",
                h2 { class: "fx-h2", "{title}" }
                p { class: "fx-muted", "Choose a page in your current work scope." }
                p { "No pages are available for your selected work role." }
            }
        },
    }
}

#[component]
pub(super) fn InsightsPanel(port: AppsPort, slug: String) -> Element {
    rsx! {
        section { class: "fx-card", aria_label: "Insights",
            h2 { class: "fx-h2", "Insights" }
            ApsExecutiveListView { port: port, slug: slug }
        }
    }
}

#[component]
pub(super) fn CataloguePanel(
    work: Option<erpx_client::WorkContext>,
    preference: Option<erpx_client::Preference>,
) -> Element {
    match catalog_state(work.as_ref(), preference.as_ref()) {
        CatalogState::Denied(term) => rsx! {
            section { class: "fx-card", aria_label: "Catalogue",
                div { class: "fx-signin", role: "alert",
                    p { class: "fx-signin-title", "Area not available" }
                    p { class: "fx-muted", "Area {term} isn't available for your role in this workspace. Your permitted areas are offered above instead." }
                }
            }
        },
        CatalogState::Unavailable => rsx! {
            section { class: "fx-card", aria_label: "Catalogue",
                p { class: "fx-muted", "Catalogue is unavailable for this workspace." }
            }
        },
        CatalogState::Ready(view) => rsx! {
            section { class: "fx-card", aria_label: "Catalogue",
                h2 { class: "fx-h2", "Catalogue" }
                if !view.apps.is_empty() {
                    h3 { "Apps" }
                    ul {
                        for (id, label, stamp) in view.apps.clone() {
                            li { key: "{id}", "{label} ({id}) · {stamp}" }
                        }
                    }
                }
                if !view.modules.is_empty() {
                    h3 { "Modules" }
                    ul {
                        for module in view.modules.clone() {
                            li { key: "{module}", "{module}" }
                        }
                    }
                }
                if !view.fields.is_empty() {
                    h3 { "Fields" }
                    ul {
                        for (label, caption) in view.fields.clone() {
                            li { key: "{label}", "{label} · {caption}" }
                        }
                    }
                }
            }
        },
    }
}

fn agent_form_workspace_ok(value: &str) -> bool {
    !value.is_empty()
        && value.trim() == value
        && value.chars().count() <= 200
        && !value.chars().any(|ch| ch.is_control() || ch.is_whitespace())
        && !value.contains(['/', '?', '#', '\\'])
}

fn agent_json_string(value: &str, out: &mut String) {
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if ch.is_control() => {
                out.push_str(&format!("\\u{:04x}", ch as u32));
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
}

pub(super) fn agent_form_values(
    fields: &[crate::FormField],
    submission: &crate::FormSubmission,
) -> Option<String> {
    let mut seen: Vec<&str> = Vec::new();
    for (name, _) in &submission.values {
        if seen.contains(&name.as_str()) {
            return None;
        }
        if !fields.iter().any(|field| &field.id == name) {
            return None;
        }
        seen.push(name);
    }
    for name in &submission.cleared {
        if seen.contains(&name.as_str()) {
            return None;
        }
        let field = fields.iter().find(|field| &field.id == name)?;
        if field.required || field.read_only {
            return None;
        }
        seen.push(name);
    }
    let mut body = String::from("{");
    let mut first = true;
    for (name, value) in &submission.values {
        if !first {
            body.push(',');
        }
        first = false;
        agent_json_string(name, &mut body);
        body.push(':');
        match value {
            crate::FieldValueView::Text(text) => agent_json_string(text, &mut body),
            crate::FieldValueView::Number(number) => body.push_str(&number.to_string()),
            crate::FieldValueView::Boolean(flag) => {
                body.push_str(if *flag { "true" } else { "false" })
            }
        }
    }
    for name in &submission.cleared {
        if !first {
            body.push(',');
        }
        first = false;
        agent_json_string(name, &mut body);
        body.push_str(":null");
    }
    body.push('}');
    Some(body)
}

pub(super) const AGENT_FORM_UNAVAILABLE: &str = "This form is not available for the current workspace.";

pub(super) struct AgentFormPort {
    pub(super) port: Arc<dyn erpx_agent_product_ui::MenuEditorPort>,
    pub(super) document: Option<crate::WorkspaceDocumentView>,
    pub(super) host: Arc<std::sync::Mutex<Option<crate::SupplementaryPageHost>>>,
    pub(super) menu_version: Option<i64>,
    pub(super) scope: String,
    pub(super) live_scope: dioxus::signals::SyncSignal<String>,
    pub(super) pending: dioxus::signals::SyncSignal<Option<String>>,
    pub(super) error: dioxus::signals::SyncSignal<Option<String>>,
    pub(super) saved: dioxus::signals::SyncSignal<Option<String>>,
}

impl AgentFormPort {
    pub(super) fn begin(
        &self,
        widget: &str,
        submission: &crate::FormSubmission,
        now_ms: i64,
    ) -> Result<erpx_agent_product_ui::port::WorkspaceSubmissionInput, String> {
        if self.pending.peek().is_some() {
            return Err(AGENT_FORM_UNAVAILABLE.to_owned());
        }
        let document = self
            .document
            .as_ref()
            .ok_or_else(|| AGENT_FORM_UNAVAILABLE.to_owned())?;
        let host = self
            .host
            .lock()
            .ok()
            .and_then(|host| host.clone())
            .ok_or_else(|| AGENT_FORM_UNAVAILABLE.to_owned())?;
        let input =
            agent_form_input(document, &host, self.menu_version, widget, submission, now_ms)
                .ok_or_else(|| AGENT_FORM_UNAVAILABLE.to_owned())?;
        let mut pending = self.pending;
        let mut error = self.error;
        let mut saved = self.saved;
        pending.set(Some(submission.key.clone()));
        error.set(None);
        saved.set(None);
        Ok(input)
    }
}

pub(super) fn agent_form_outcome(
    result: &Result<
        erpx_agent_product_ui::port::SubmissionReceipt,
        erpx_agent_product_ui::port::MenuEditorError,
    >,
) -> crate::workspace_form::SubmitOutcome {
    match result {
        Ok(_) => crate::workspace_form::SubmitOutcome::Delivered,
        Err(error)
            if matches!(
                error,
                erpx_agent_product_ui::port::MenuEditorError::Unavailable(_)
            ) =>
        {
            crate::workspace_form::SubmitOutcome::Uncertain(error.to_string())
        }
        Err(error) => crate::workspace_form::SubmitOutcome::Rejected(error.to_string()),
    }
}

impl crate::FormPort for AgentFormPort {
    fn submit(&self, _submission: &crate::FormSubmission) -> Result<(), String> {
        Err("pending".to_owned())
    }

    fn submit_widget(
        &self,
        widget: &str,
        submission: &crate::FormSubmission,
        complete: Box<dyn FnOnce(crate::workspace_form::SubmitOutcome)>,
    ) {
        let input = match self.begin(widget, submission, now_millis()) {
            Ok(input) => input,
            Err(message) => {
                complete(crate::workspace_form::SubmitOutcome::Rejected(message));
                return;
            }
        };
        let key = submission.key.clone();
        let port = self.port.clone();
        let mut pending = self.pending;
        let mut error = self.error;
        let mut saved = self.saved;
        let live_scope = self.live_scope;
        let scope = self.scope.clone();
        spawn(async move {
            use erpx_agent_product_ui::MenuEditorPort as _;
            let result = port.submit_workspace_form(&input).await;
            if pending.peek().as_deref() == Some(key.as_str()) {
                pending.set(None);
            }
            if live_scope.peek().as_str() == scope.as_str() {
                match &result {
                    Ok(receipt) => saved.set(Some(format!(
                        "Saved {} version {}.",
                        receipt.menu_id, receipt.version
                    ))),
                    Err(fail) => error.set(Some(fail.to_string())),
                }
            }
            complete(agent_form_outcome(&result));
        });
    }
}

pub(super) fn agent_projected_widgets(
    document: &crate::WorkspaceDocumentView,
    page_id: &str,
    ctx: &crate::WorkspaceRenderContext,
) -> Vec<crate::ApprovedWidget> {
    let Some(page) = document
        .pages
        .iter()
        .find(|page| page.id == page_id)
    else {
        return Vec::new();
    };
    let grant = match ctx.expires_at() {
        Some(expires_at) => {
            crate::workspace_table::TableGrant::live_until(ctx.permissions().to_vec(), expires_at)
        }
        None => crate::workspace_table::TableGrant::live(ctx.permissions().to_vec()),
    };
    let mut widgets = Vec::new();
    for node in &page.nodes {
        let crate::WorkspaceNodeView::Form {
            id,
            label,
            field_ids,
        } = node
        else {
            continue;
        };
        let mut fields = Vec::new();
        let mut values = Vec::new();
        for field_id in field_ids {
            let mut field_label = None;
            let mut field_value = None;
            for candidate in &page.nodes {
                let crate::WorkspaceNodeView::FieldValue {
                    id: candidate_id,
                    label: candidate_label,
                    value,
                    ..
                } = candidate
                else {
                    continue;
                };
                if candidate_id == field_id {
                    field_label.clone_from(candidate_label);
                    field_value.clone_from(value);
                    break;
                }
            }
            let kind = match &field_value {
                Some(crate::FieldValueView::Number(_)) => crate::FormFieldKind::Number,
                Some(crate::FieldValueView::Boolean(_)) => crate::FormFieldKind::Boolean,
                _ => crate::FormFieldKind::Text,
            };
            fields.push(crate::FormField::new(
                field_id.clone(),
                field_label
                    .filter(|label| !label.is_empty())
                    .unwrap_or_else(|| field_id.clone()),
                kind,
            ));
            values.push((field_id.clone(), field_value));
        }
        widgets.push(crate::ApprovedWidget::Form {
            dom_id: format!("form-{id}"),
            id: id.clone(),
            title: label.clone().filter(|label| !label.is_empty()).unwrap_or_else(|| id.clone()),
            fields,
            values,
            seed: format!("{}:{page_id}:{id}", document.id),
            presentation: crate::FormPresentation::Inline,
            grant: grant.clone(),
            now_ms: 0,
        });
    }
    widgets
}

pub(super) fn agent_form_input(
    document: &crate::WorkspaceDocumentView,
    host: &crate::SupplementaryPageHost,
    menu_version: Option<i64>,
    form: &str,
    submission: &crate::FormSubmission,
    now_ms: i64,
) -> Option<erpx_agent_product_ui::port::WorkspaceSubmissionInput> {
    let expected_menu_version = menu_version.filter(|version| *version >= 1)?;
    if !agent_form_workspace_ok(&document.id) || document.version < 1 {
        return None;
    }
    if !host.bound() || host.version() != document.version || !host.accepts(host.ctx(), now_ms) {
        return None;
    }
    if submission.key.is_empty()
        || submission.key.trim() != submission.key
        || submission.key.len() > 256
        || submission.key.chars().any(char::is_control)
    {
        return None;
    }
    let widgets = host.widgets()?;
    let widget = widgets.widgets.iter().find(|candidate| candidate.id() == form)?;
    let crate::ApprovedWidget::Form { fields, grant, .. } = widget else {
        return None;
    };
    if !grant.is_live(now_ms)
        || !grant
            .permissions()
            .iter()
            .all(|permission| host.ctx().has_permission(permission))
    {
        return None;
    }
    let body = agent_form_values(fields, submission)?;
    let values = erpx_client::wire::json_value(&body).ok()?;
    Some(erpx_agent_product_ui::port::WorkspaceSubmissionInput {
        workspace: document.id.clone(),
        form: form.to_owned(),
        expected_menu_version,
        expected_document_version: document.version,
        values,
        nonce: submission.key.clone(),
    })
}

#[component]
pub(super) fn AgentPanel(
    port: AgentPort,
    workspace_port: AgentWorkspaceWrap,
    slug: String,
    work: Option<erpx_client::WorkContext>,
) -> Element {
    let ctx = work
        .as_ref()
        .filter(|work| context_live(work))
        .and_then(|work| crate::WorkspaceRenderContext::from_work(work, now_millis()));
    let scope = agent_scope_stamp(work.as_ref(), company_snapshot().as_ref());
    let mut live_scope = use_signal_sync(|| scope.clone());
    let mut load_epoch = use_signal(|| 0u64);
    if live_scope.peek().as_str() != scope.as_str() {
        live_scope.set(scope.clone());
        let epoch = *load_epoch.peek() + 1;
        load_epoch.set(epoch);
    }
    let mut menu_choice = use_signal(String::new);
    let mut menu_selected = use_signal(String::new);
    let mut menu_requested = use_signal(|| false);
    let load_stamp = format!("{scope}|{}", menu_selected.read());
    let first = workspace_port.clone();
    let at_stamp = load_stamp.clone();
    let loaded = use_resource(move || {
        let loader = first.clone();
        let stamp = at_stamp.clone();
        let menu_id = menu_selected.read().clone();
        let _epoch = *load_epoch.read();
        async move {
            let result = if menu_id.is_empty() {
                Err(AGENT_WORKSPACE_UNAVAILABLE_TEXT.to_owned())
            } else {
                loader.0.published_workspace(&menu_id).and_then(|wire| {
                    agent_workspace_from_wire(&wire)
                        .ok_or_else(|| AGENT_WORKSPACE_UNAVAILABLE_TEXT.to_owned())
                })
            };
            (stamp, result)
        }
    });
    let got = loaded.read().clone();
    let accepted = agent_load_current(&load_stamp, got.as_ref());
    let menu_requested_now = *menu_requested.read();
    let menu_choice_now = menu_choice.read().clone();
    let (document, page, menu_version) = match &accepted {
        Some(Ok(loaded_workspace)) => (
            Some(loaded_workspace.document.clone()),
            Some(loaded_workspace.page.clone()),
            Some(loaded_workspace.menu_version),
        ),
        _ => (None, None, None),
    };
    let load_error = match &accepted {
        Some(Err(error)) => Some(error.clone()),
        _ => None,
    };
    let load_error = menu_requested_now.then_some(load_error).flatten();
    let mut form_pending = use_signal_sync(|| None::<String>);
    let mut form_error = use_signal_sync(|| None::<String>);
    let mut form_saved = use_signal_sync(|| None::<String>);
    let form_slot = Arc::new(std::sync::Mutex::new(None::<crate::SupplementaryPageHost>));
    let agent_port = crate::FormPortHandle(Arc::new(AgentFormPort {
        port: port.0.clone(),
        document: document.clone(),
        host: form_slot.clone(),
        menu_version,
        scope: scope.clone(),
        live_scope,
        pending: form_pending,
        error: form_error,
        saved: form_saved,
    }));
    let host = match (&document, &page) {
        (Some(document), Some(page)) => {
            let widgets = ctx
                .as_ref()
                .map_or_else(Vec::new, |ctx| agent_projected_widgets(document, page, ctx));
            crate::SupplementaryPageHost::resolve_with_widgets(
                document,
                page,
                ctx.clone(),
                1_200,
                widgets,
                None,
                Some(agent_port),
                now_millis(),
            )
            .ok()
        }
        _ => None,
    };
    if let Ok(mut slot) = form_slot.lock() {
        *slot = host.clone();
    }
    let on_move: Option<EventHandler<String>> = None;
    let on_action: Option<EventHandler<String>> = None;
    let pending_line = form_pending.read().clone();
    let error_line = form_error.read().clone();
    let saved_line = form_saved.read().clone();
    rsx! {
        { erpx_agent_product_ui::MenuEditor(port.0, slug) }
        div {
            input {
                class: "fx-input",
                r#type: "text",
                value: "{menu_choice_now}",
                placeholder: "Published menu ID",
                aria_label: "Published menu ID",
                oninput: move |evt| menu_choice.set(evt.value()),
            }
            button {
                class: "fx-btn",
                r#type: "button",
                onclick: move |_| {
                    menu_selected.set(menu_choice.peek().trim().to_owned());
                    menu_requested.set(true);
                    let epoch = *load_epoch.peek() + 1;
                    load_epoch.set(epoch);
                },
                "Open workspace"
            }
        }
        if got.is_none() && menu_requested_now {
            p { class: "fx-muted", "Loading…" }
        }
        if let Some(line) = load_error.as_ref() {
            p { class: "fx-error", role: "alert", "{line}" }
        }
        if pending_line.is_some() {
            p { class: "fx-muted", "Saving…" }
        }
        if let Some(line) = error_line.as_ref() {
            p { class: "fx-error", role: "alert", "{line}" }
        }
        if let Some(line) = saved_line.as_ref() {
            p { class: "fx-muted", "{line}" }
        }
        crate::SupplementaryPageHostView {
            host: host,
            cols: 4,
            max_rows: 0,
            ctx: ctx,
            on_move: on_move,
            on_action: on_action,
            on_widget_event: None,
        }
    }
}
