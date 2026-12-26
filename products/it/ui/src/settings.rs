use std::collections::BTreeSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use dioxus::prelude::*;
use erpx_client::wire::{command_key, escape, valid_command_key};
use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

use crate::approvals::{
    CSS, MAX_SAFE, bool_of, ctx_headers, ctx_stamp, data_of, fail_block, head, ident, ident_of,
    map_status, num_of, opt_ident_of, stale_text, text_of,
};
use crate::directory::DirReceipt;
use crate::port::{ItError, SCOPE_KINDS, parse_local_millis, people_text_ok};

const SIGN_IN_TEXT: &str = "Sign-in required — your session has expired, or this area is not open to your access. Sign in again, then try again. The access settings also require the iam.read permission in your authorized scope.";
const STALE_TEXT: &str =
    "Your work context changed while loading. Reload, then review the access settings again.";

pub type SetReceipt = DirReceipt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetMapping {
    pub id: String,
    pub connection_id: String,
    pub group_id: String,
    pub role_id: String,
    pub scope_kind: String,
    pub scope_node_id: Option<String>,
    pub valid_until: i64,
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetGroup {
    pub connection_id: String,
    pub external_id: String,
    pub name: String,
    pub preview: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetRole {
    pub id: String,
    pub name: String,
    pub revision: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetNode {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub branch_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsData {
    pub mappings: Vec<SetMapping>,
    pub groups: Vec<SetGroup>,
    pub roles: Vec<SetRole>,
    pub nodes: Vec<SetNode>,
    pub can_manage: bool,
}

impl SettingsData {
    pub fn is_empty(&self) -> bool {
        self.mappings.is_empty() && self.groups.is_empty() && self.roles.is_empty()
    }

    pub fn active_count(&self) -> usize {
        self.mappings.iter().filter(|item| item.status == "active").count()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MappingProposal {
    pub connection_id: String,
    pub group_id: String,
    pub role_id: String,
    pub scope_kind: String,
    pub scope_node_id: Option<String>,
    pub valid_until: i64,
    pub reason: String,
    pub expected_role_revision: i64,
}

pub type SetFut<'a, T> = Pin<Box<dyn Future<Output = Result<T, ItError>> + Send + 'a>>;

pub trait SettingsPort: Send + Sync {
    fn list_settings<'a>(&'a self) -> SetFut<'a, SettingsData>;
    fn propose_mapping<'a>(
        &'a self,
        proposal: &'a MappingProposal,
        key: &'a str,
    ) -> SetFut<'a, SetReceipt> {
        let _ = (proposal, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "access settings actions are not available on this access path".to_owned(),
            ))
        })
    }
    fn scope_stamp(&self) -> String {
        String::new()
    }
}

pub struct HttpSettingsPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
}

impl<T: Transport> HttpSettingsPort<T> {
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
            context: None,
            transport,
        }
    }

    pub fn with_context(mut self, context: Context) -> Self {
        self.context = Some(context);
        self
    }

    pub fn scope_stamp(&self) -> String {
        ctx_stamp(&self.slug, self.context.as_ref())
    }

    fn url(&self) -> String {
        format!(
            "{}/api/v1/holdings/{}/iam/overview",
            self.base,
            escape(&self.slug)
        )
    }

    fn post(&self, body: &str, key: &str) -> Result<TransportResponse, ItError> {
        if self.slug.is_empty() {
            return Err(ItError::Invalid("holding slug is required".into()));
        }
        let mut headers = ctx_headers(&self.headers, self.context.as_ref());
        headers.retain(|(name, _)| {
            !name.eq_ignore_ascii_case("content-type")
                && !name.eq_ignore_ascii_case("idempotency-key")
        });
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        headers.push(("idempotency-key".to_owned(), key.to_owned()));
        let url = format!(
            "{}/api/v1/holdings/{}/iam/mappings",
            self.base,
            escape(&self.slug)
        );
        let reply = self
            .transport
            .post(&url, &headers, body)
            .map_err(ItError::Uncertain)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }
}

impl<T: Transport + Send + Sync> SettingsPort for HttpSettingsPort<T> {
    fn list_settings<'a>(&'a self) -> SetFut<'a, SettingsData> {
        Box::pin(async move {
            if self.slug.is_empty() {
                return Err(ItError::Invalid("holding slug is required".into()));
            }
            let reply = self
                .transport
                .get(&self.url(), &ctx_headers(&self.headers, self.context.as_ref()))
                .map_err(ItError::Unavailable)?;
            if !(200..300).contains(&reply.status) {
                return Err(map_status(reply.status, &reply.body));
            }
            parse_settings(&reply.body)
        })
    }

    fn propose_mapping<'a>(
        &'a self,
        proposal: &'a MappingProposal,
        key: &'a str,
    ) -> SetFut<'a, SetReceipt> {
        Box::pin(async move {
            check_proposal(proposal)?;
            check_key(key)?;
            let body = serde_json::json!({
                "connectionId": proposal.connection_id,
                "groupId": proposal.group_id,
                "roleId": proposal.role_id,
                "scopeKind": proposal.scope_kind,
                "scopeNodeId": proposal.scope_node_id,
                "validUntil": proposal.valid_until,
                "reason": proposal.reason,
                "expectedRoleRevision": proposal.expected_role_revision,
            })
            .to_string();
            let reply = self.post(&body, key)?;
            parse_mapping_receipt(&reply.body)
        })
    }

    fn scope_stamp(&self) -> String {
        HttpSettingsPort::scope_stamp(self)
    }
}

fn bad() -> ItError {
    ItError::Unavailable("invalid access settings data".into())
}

fn arr_of<'a>(row: &'a Value, key: &str, max: usize) -> Option<&'a Vec<Value>> {
    let values = row.get(key)?.as_array()?;
    if values.len() > max {
        return None;
    }
    Some(values)
}

fn mapping_of(row: &Value) -> Option<SetMapping> {
    Some(SetMapping {
        id: ident_of(row, "id")?,
        connection_id: ident_of(row, "connection_id")?,
        group_id: text_of(row, "group_id", 512)?,
        role_id: ident_of(row, "role_id")?,
        scope_kind: text_of(row, "scope_kind", 32)?,
        scope_node_id: opt_ident_of(row, "scope_node_id")?,
        valid_until: num_of(row, "valid_until", 0)?,
        version: num_of(row, "version", 0)?,
        status: text_of(row, "status", 64)?,
    })
}

fn group_of(row: &Value) -> Option<SetGroup> {
    let preview = match row.get("preview") {
        None | Some(Value::Null) => false,
        Some(_) => bool_of(row, "preview")?,
    };
    Some(SetGroup {
        connection_id: ident_of(row, "connection_id")?,
        external_id: text_of(row, "external_id", 512)?,
        name: text_of(row, "name", 512)?,
        preview,
    })
}

fn revision_of(row: &Value) -> Option<Option<i64>> {
    for key in ["revision", "published_revision"] {
        match row.get(key) {
            None | Some(Value::Null) => {}
            Some(_) => return num_of(row, key, 1).map(Some),
        }
    }
    Some(None)
}

fn role_of(row: &Value) -> Option<SetRole> {
    Some(SetRole {
        id: ident_of(row, "id")?,
        name: text_of(row, "name", 512)?,
        revision: revision_of(row)?,
    })
}

fn node_of(row: &Value) -> Option<SetNode> {
    Some(SetNode {
        id: ident_of(row, "id")?,
        name: text_of(row, "display_name", 512)?,
        kind: text_of(row, "kind", 64)?,
        branch_id: opt_ident_of(row, "branch_id")?,
    })
}

fn can_manage_of(data: &Value) -> Option<bool> {
    let held = data.get("permissions")?.as_array()?;
    let mut can_manage = false;
    for value in held {
        let permission = value.as_str()?;
        if permission.is_empty() || permission.len() > 200 || permission.chars().any(char::is_control) {
            return None;
        }
        if permission == "iam.manage" || permission == "platform.iam.manage" {
            can_manage = true;
        }
    }
    Some(can_manage)
}

pub fn parse_settings(body: &str) -> Result<SettingsData, ItError> {
    let data = data_of(body)?;
    ident_of(&data, "companyId").ok_or_else(bad)?;
    let mut mappings = Vec::new();
    let mut seen_mappings = BTreeSet::new();
    for row in arr_of(&data, "mappings", 1000).ok_or_else(bad)? {
        let mapping = mapping_of(row).ok_or_else(bad)?;
        if !seen_mappings.insert(mapping.id.clone()) {
            return Err(bad());
        }
        mappings.push(mapping);
    }
    let mut groups = Vec::new();
    let mut seen_groups = BTreeSet::new();
    for row in arr_of(&data, "groups", 1000).ok_or_else(bad)? {
        let group = group_of(row).ok_or_else(bad)?;
        if !seen_groups.insert((group.connection_id.clone(), group.external_id.clone())) {
            return Err(bad());
        }
        groups.push(group);
    }
    let mut roles = Vec::new();
    let mut seen_roles = BTreeSet::new();
    for row in arr_of(&data, "roles", 1000).ok_or_else(bad)? {
        let role = role_of(row).ok_or_else(bad)?;
        if !seen_roles.insert(role.id.clone()) {
            return Err(bad());
        }
        roles.push(role);
    }
    let mut nodes = Vec::new();
    let mut seen_nodes = BTreeSet::new();
    for row in arr_of(&data, "nodes", 1000).ok_or_else(bad)? {
        let node = node_of(row).ok_or_else(bad)?;
        if !seen_nodes.insert(node.id.clone()) {
            return Err(bad());
        }
        nodes.push(node);
    }
    let can_manage = can_manage_of(&data).ok_or_else(bad)?;
    Ok(SettingsData {
        mappings,
        groups,
        roles,
        nodes,
        can_manage,
    })
}

pub fn new_mapping_proposal(
    data: &SettingsData,
    connection_id: &str,
    group_id: &str,
    role_id: &str,
    scope_kind: &str,
    scope_node_id: Option<&str>,
    valid_until: i64,
    reason: &str,
) -> Option<MappingProposal> {
    if !data.can_manage {
        return None;
    }
    if !ident(connection_id) || !ident(role_id) {
        return None;
    }
    if group_id.is_empty() || group_id.len() > 512 || group_id.chars().any(char::is_control) {
        return None;
    }
    if !data
        .groups
        .iter()
        .any(|group| group.connection_id == connection_id && group.external_id == group_id)
    {
        return None;
    }
    let role = data.roles.iter().find(|role| role.id == role_id)?;
    let expected_role_revision = role.revision.filter(|value| (1..=MAX_SAFE).contains(value))?;
    if !SCOPE_KINDS.contains(&scope_kind) {
        return None;
    }
    let node: Option<String> = if scope_kind == "holding" {
        if scope_node_id.is_some() {
            return None;
        }
        None
    } else {
        let node_id = scope_node_id?;
        if !ident(node_id)
            || !data
                .nodes
                .iter()
                .any(|node| node.kind == scope_kind && node.id == node_id)
        {
            return None;
        }
        Some(node_id.to_owned())
    };
    if !(1..=MAX_SAFE).contains(&valid_until) {
        return None;
    }
    let reason = reason.trim();
    if !people_text_ok(reason, 3, 1000) {
        return None;
    }
    Some(MappingProposal {
        connection_id: connection_id.to_owned(),
        group_id: group_id.to_owned(),
        role_id: role_id.to_owned(),
        scope_kind: scope_kind.to_owned(),
        scope_node_id: node,
        valid_until,
        reason: reason.to_owned(),
        expected_role_revision,
    })
}

pub fn set_mapping_key(proposal: &MappingProposal) -> String {
    let valid_until = proposal.valid_until.to_string();
    let revision = proposal.expected_role_revision.to_string();
    command_key(
        "it-settings-mapping",
        &[
            &proposal.connection_id,
            &proposal.group_id,
            &proposal.role_id,
            &proposal.scope_kind,
            proposal.scope_node_id.as_deref().unwrap_or(""),
            &valid_until,
            &revision,
            &proposal.reason,
        ],
    )
}

fn check_proposal(proposal: &MappingProposal) -> Result<(), ItError> {
    let invalid = |text: &str| ItError::Invalid(text.to_owned());
    if !ident(&proposal.connection_id) {
        return Err(invalid("connection id is invalid"));
    }
    if proposal.group_id.is_empty()
        || proposal.group_id.len() > 512
        || proposal.group_id.chars().any(char::is_control)
    {
        return Err(invalid("directory group is invalid"));
    }
    if !ident(&proposal.role_id) {
        return Err(invalid("role id is invalid"));
    }
    if !SCOPE_KINDS.contains(&proposal.scope_kind.as_str()) {
        return Err(invalid("mapping scope is invalid"));
    }
    match (&proposal.scope_kind[..], &proposal.scope_node_id) {
        ("holding", None) => {}
        (_, Some(node)) if proposal.scope_kind != "holding" && ident(node) => {}
        _ => return Err(invalid("mapping scope place is invalid")),
    }
    if !(1..=MAX_SAFE).contains(&proposal.valid_until) {
        return Err(invalid("mapping validity is out of range; choose a later date"));
    }
    if !(1..=MAX_SAFE).contains(&proposal.expected_role_revision) {
        return Err(invalid("role revision is out of range; reload the settings"));
    }
    if !people_text_ok(&proposal.reason, 3, 1000) {
        return Err(invalid("mapping reason needs 3 to 1,000 characters"));
    }
    Ok(())
}

fn check_key(key: &str) -> Result<(), ItError> {
    if !valid_command_key(key) {
        return Err(ItError::Invalid("idempotency key is invalid".into()));
    }
    Ok(())
}

fn uncertain() -> ItError {
    ItError::Uncertain(
        "mapping proposal result could not be read; reload the settings before trying again"
            .into(),
    )
}

pub fn parse_mapping_receipt(body: &str) -> Result<SetReceipt, ItError> {
    let data = data_of(body).map_err(|_| uncertain())?;
    let id = ident_of(&data, "id").ok_or_else(uncertain)?;
    if data.get("status").and_then(Value::as_str) != Some("pending") {
        return Err(uncertain());
    }
    Ok(DirReceipt {
        id,
        status: "pending".to_owned(),
    })
}

pub fn settings_grant(data: Option<&Result<SettingsData, ItError>>) -> crate::screens::Grant {
    match data {
        None => crate::screens::Grant::Pending,
        Some(Ok(_)) => crate::screens::Grant::Granted,
        Some(Err(ItError::Unauthorized | ItError::Denied(_) | ItError::NotFound)) => crate::screens::Grant::Denied,
        Some(Err(_)) => crate::screens::Grant::Unknown,
    }
}

fn stale() -> ItError {
    stale_text(STALE_TEXT)
}

#[derive(Clone, PartialEq)]
struct SetAttempt {
    proposal: MappingProposal,
    key: String,
}

fn built_proposal(
    data: &SettingsData,
    group: &str,
    role: &str,
    scope: &str,
    node: &str,
    until: &str,
    reason: &str,
) -> Option<MappingProposal> {
    let (connection_id, group_id) = group.split_once('\u{1f}')?;
    let node_arg: Option<&str> = if node.is_empty() { None } else { Some(node) };
    new_mapping_proposal(
        data,
        connection_id,
        group_id,
        role,
        scope,
        node_arg,
        parse_local_millis(until).unwrap_or(0),
        reason,
    )
}

#[allow(non_snake_case)]
pub fn SettingsList(port: Arc<dyn SettingsPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = p.scope_stamp();
            let outcome = p.list_settings().await;
            if stamp != p.scope_stamp() {
                Err(stale())
            } else {
                outcome
            }
        }
    });
    let got_list = list.read();
    let data: Option<SettingsData> = (*got_list).as_ref().and_then(|r| r.as_ref().ok()).cloned();
    let list_error = (*got_list).as_ref().and_then(|r| r.as_ref().err()).cloned();
    let waiting = (*got_list).is_none();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let attempt = use_signal(|| None::<SetAttempt>);
    let notice = use_signal(|| None::<String>);
    let failed = use_signal(|| None::<ItError>);
    let write_port = port.clone();
    let trans = use_resource(move || {
        let p = write_port.clone();
        async move {
            let current = attempt.read().clone();
            match current {
                Some(SetAttempt { proposal, key }) => Some((
                    key.clone(),
                    p.propose_mapping(&proposal, &key)
                        .await
                        .map(|receipt| {
                            format!(
                                "Mapping proposal {} is {} review.",
                                receipt.id, receipt.status
                            )
                        }),
                )),
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*trans.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        let mut a = attempt;
        a.set(None);
        match result {
            Ok(text) => {
                let mut m = notice;
                m.set(Some(text));
                let mut r = list;
                r.restart();
            }
            Err(error) => {
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    let busy = attempt.read().is_some();
    let notice_now = notice.read().clone();
    let failed_now = failed.read().clone();
    let check_write = Callback::new(move |_: ()| {
        let mut f = failed;
        f.set(None);
        let mut m = notice;
        m.set(None);
        let mut r = list;
        r.restart();
    });
    let group = use_signal(String::new);
    let role = use_signal(String::new);
    let scope = use_signal(|| "holding".to_owned());
    let node = use_signal(String::new);
    let until = use_signal(String::new);
    let reason = use_signal(String::new);
    let touch = Callback::new(move |_: ()| {
        let mut a = attempt;
        a.set(None);
        let mut f = failed;
        f.set(None);
        let mut m = notice;
        m.set(None);
    });
    let group_text = group.read().clone();
    let role_text = role.read().clone();
    let scope_text = scope.read().clone();
    let node_text = node.read().clone();
    let until_text = until.read().clone();
    let reason_text = reason.read().clone();
    let built = data.as_ref().and_then(|page| {
        built_proposal(page, &group_text, &role_text, &scope_text, &node_text, &until_text, &reason_text)
    });
    let submit_built = built.clone();
    rsx! {
        div { class: "it-root",
            style { "{CSS}" }
            {head("Access settings", &format!("IT · {holding_slug}"))}
            p { class: "it-muted",
                "Directory group mappings, groups and roles in your Company scope. Reading needs iam.read; proposing a mapping needs iam.manage and sends the role for independent review."
            }
            if let Some(notice_text) = &notice_now {
                p { class: "it-muted", role: "status", "{notice_text}" }
            }
            if let Some(error) = &failed_now {
                {fail_block(error, check_write, SIGN_IN_TEXT, "That access settings record was not found.")}
            }
            if let Some(page) = &data {
                div { class: "it-tiles",
                    div { class: "it-tile",
                        span { class: "it-tile-label", "Group mappings" }
                        span { class: "it-tile-value", "{page.mappings.len()}" }
                        span { class: "it-tile-caption", "{page.active_count()} active" }
                    }
                    div { class: "it-tile",
                        span { class: "it-tile-label", "Directory groups" }
                        span { class: "it-tile-value", "{page.groups.len()}" }
                        span { class: "it-tile-caption", "{page.roles.len()} roles" }
                    }
                }
            }
            section { class: "it-card", aria_label: "Group mappings",
                h2 { class: "it-h2", "Group mappings" }
                if waiting {
                    p { class: "it-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list, SIGN_IN_TEXT, "That access settings record was not found.")}
                }
                if let Some(page) = &data {
                    if page.mappings.is_empty() {
                        div { class: "it-empty",
                            p { class: "it-empty-title", "No group mappings" }
                            p { class: "it-muted", "No directory groups are mapped to roles in your scope." }
                        }
                    }
                    div { class: "it-rows",
                        for mapping in page.mappings.clone() {
                            div { class: "it-row", key: "{mapping.id}",
                                span {
                                    span { class: "it-row-title", "{mapping.role_id}" }
                                    span { class: "it-row-sub", "{mapping.group_id} · {mapping.scope_kind} · version {mapping.version}" }
                                }
                                span { class: "it-row-amount", "{mapping.status}" }
                            }
                        }
                    }
                }
            }
            if let Some(page) = &data {
                section { class: "it-card", aria_label: "Propose a group mapping",
                    h2 { class: "it-h2", "Propose a group mapping" }
                    {mapping_form(page, group, role, scope, node, until, reason, attempt, notice, failed, touch, busy, submit_built)}
                }
                section { class: "it-card", aria_label: "Directory groups and roles",
                    h2 { class: "it-h2", "Directory groups and roles" }
                    if page_empty(&data) {
                        div { class: "it-empty",
                            p { class: "it-empty-title", "No groups or roles yet" }
                            p { class: "it-muted", "No directory groups or roles are visible in your scope." }
                        }
                    }
                    match &data {
                        Some(page) => rsx! {
                            div { class: "it-rows",
                                for item in page.groups.clone() {
                                    div { class: "it-row", key: "{item.connection_id}-{item.external_id}",
                                        span {
                                            span { class: "it-row-title", "{item.name}" }
                                            span { class: "it-row-sub", "{item.connection_id} · {item.external_id}" }
                                        }
                                        span { class: "it-row-amount",
                                            if item.preview { "Preview group" } else { "Known group" }
                                        }
                                    }
                                }
                                for item in page.roles.clone() {
                                    div { class: "it-row", key: "{item.id}",
                                        span {
                                            span { class: "it-row-title", "{item.name}" }
                                            span { class: "it-row-sub", "{item.id}" }
                                        }
                                        span { class: "it-row-amount",
                                            match item.revision {
                                                Some(revision) => format!("Revision {revision}"),
                                                None => "No revision".to_owned(),
                                            }
                                        }
                                    }
                                }
                            }
                        },
                        None => rsx! {},
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn mapping_form(
    page: &SettingsData,
    group: Signal<String>,
    role: Signal<String>,
    scope: Signal<String>,
    node: Signal<String>,
    until: Signal<String>,
    reason: Signal<String>,
    attempt: Signal<Option<SetAttempt>>,
    notice: Signal<Option<String>>,
    failed: Signal<Option<ItError>>,
    touch: Callback<()>,
    busy: bool,
    built: Option<MappingProposal>,
) -> Element {
    let group_text = group.read().clone();
    let role_text = role.read().clone();
    let scope_text = scope.read().clone();
    let node_text = node.read().clone();
    let until_text = until.read().clone();
    let reason_text = reason.read().clone();
    let node_rows: Vec<(String, String)> = page
        .nodes
        .iter()
        .filter(|item| item.kind == scope_text)
        .map(|item| (item.id.clone(), item.name.clone()))
        .collect();
    let group_rows: Vec<(String, String)> = page
        .groups
        .iter()
        .map(|item| {
            (
                format!("{}\u{1f}{}", item.connection_id, item.external_id),
                format!("{} ({})", item.name, item.connection_id),
            )
        })
        .collect();
    let role_rows: Vec<(String, String)> = page
        .roles
        .iter()
        .map(|item| (item.id.clone(), item.name.clone()))
        .collect();
    let can_submit = built.is_some();
    rsx! {
        if !page.can_manage {
            p { class: "it-muted", "Proposing a mapping needs iam.manage in your scope. You can review the mappings, groups and roles below." }
        }
        label { class: "it-form-label",
            "Directory group"
            select {
                class: "it-select",
                value: "{group_text}",
                aria_label: "Directory group",
                disabled: busy || !page.can_manage,
                onchange: move |evt| {
                    touch.call(());
                    let mut g = group;
                    g.set(evt.value());
                },
                option { value: "", "Choose group" }
                for (group_key, group_name) in group_rows.clone() {
                    option { key: "{group_key}", value: "{group_key}", "{group_name}" }
                }
            }
        }
        if group_rows.is_empty() {
            p { class: "it-muted", "No directory group is visible. Test and preview a group in Directory first." }
        }
        label { class: "it-form-label",
            "Role"
            select {
                class: "it-select",
                value: "{role_text}",
                aria_label: "Role for the mapping",
                disabled: busy || !page.can_manage,
                onchange: move |evt| {
                    touch.call(());
                    let mut r = role;
                    r.set(evt.value());
                },
                option { value: "", "Choose role" }
                for (role_id, role_name) in role_rows.clone() {
                    option { key: "{role_id}", value: "{role_id}", "{role_name}" }
                }
            }
        }
        if role_rows.is_empty() {
            p { class: "it-muted", "No role is visible. Nothing can be proposed here." }
        }
        label { class: "it-form-label",
            "Scope"
            select {
                class: "it-select",
                value: "{scope_text}",
                aria_label: "Mapping scope",
                disabled: busy || !page.can_manage,
                onchange: move |evt| {
                    touch.call(());
                    let mut s = scope;
                    s.set(evt.value());
                    let mut n = node;
                    n.set(String::new());
                },
                for kind in SCOPE_KINDS {
                    option { key: "{kind}", value: "{kind}", "{kind}" }
                }
            }
        }
        if scope_text != "holding" {
            label { class: "it-form-label",
                "Scope place"
                select {
                    class: "it-select",
                    value: "{node_text}",
                    aria_label: "Scope place",
                    disabled: busy || !page.can_manage,
                    onchange: move |evt| {
                        touch.call(());
                        let mut n = node;
                        n.set(evt.value());
                    },
                    option { value: "", "Choose place" }
                    for (node_id, node_name) in node_rows.clone() {
                        option { key: "{node_id}", value: "{node_id}", "{node_name}" }
                    }
                }
            }
            if node_rows.is_empty() {
                p { class: "it-muted", "No place is available for this scope. Nothing can be proposed here." }
            }
        }
        label { class: "it-form-label",
            "Mapping until"
            input {
                class: "it-search-input",
                r#type: "datetime-local",
                value: "{until_text}",
                aria_label: "Mapping until",
                disabled: busy || !page.can_manage,
                oninput: move |evt| {
                    touch.call(());
                    let mut u = until;
                    u.set(evt.value());
                },
            }
        }
        label { class: "it-form-label",
            "Reason"
            textarea {
                class: "it-search-input",
                rows: "3",
                value: "{reason_text}",
                placeholder: "Why is this group being mapped to this role?",
                aria_label: "Mapping reason",
                disabled: busy || !page.can_manage,
                oninput: move |evt| {
                    touch.call(());
                    let mut r = reason;
                    r.set(evt.value());
                },
            }
        }
        p { class: "it-muted", "A reason of 3 to 1,000 characters is required. The proposal goes to independent review before any group gains access." }
        div { class: "it-action-row",
            button {
                class: "it-btn",
                disabled: busy || !can_submit,
                onclick: move |_| {
                    let Some(proposal) = built.clone() else {
                        return;
                    };
                    let key = set_mapping_key(&proposal);
                    let mut a = attempt;
                    a.set(Some(SetAttempt { proposal, key }));
                    let mut m = notice;
                    m.set(None);
                    let mut f = failed;
                    f.set(None);
                },
                "Propose mapping"
            }
        }
    }
}

fn page_empty(data: &Option<SettingsData>) -> bool {
    data.as_ref()
        .is_none_or(|page| page.groups.is_empty() && page.roles.is_empty())
}
