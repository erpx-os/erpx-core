use std::collections::BTreeSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use dioxus::prelude::*;
use erpx_client::wire::{command_key, escape, valid_command_key};
use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

use crate::approvals::{
    CSS, MAX_SAFE, bool_of, ctx_headers, ctx_stamp, data_of, fail_block, head, map_status,
    num_of, stale_text, text_of,
};
use crate::port::{ItError, format_millis, people_text_ok};

const SIGN_IN_TEXT: &str = "Sign-in required — your session has expired, or this area is not open to your access. Sign in again, then try again. Policies also require iam.read, people.read, people.manage, or organization.manage in your authorized scope.";
const STALE_TEXT: &str =
    "Your work context changed while loading. Reload, then review the policies again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpoRule {
    pub id: String,
    pub target_kind: String,
    pub target_id: String,
    pub target_name: String,
    pub version: i64,
    pub revision: i64,
    pub connection_id: String,
    pub gpo_id: String,
    pub user_filter_group_id: String,
    pub computer_target_ou_id: String,
    pub active: bool,
    pub directory_status: String,
    pub legacy_position_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpoTask {
    pub position_id: String,
    pub position_name: String,
    pub version: i64,
    pub policy_version: i64,
    pub status: String,
    pub mapping_count: i64,
    pub verified_count: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpoOverview {
    pub rules: Vec<GpoRule>,
    pub tasks: Vec<GpoTask>,
    pub can_manage: bool,
}

impl GpoOverview {
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty() && self.tasks.is_empty()
    }

    pub fn position_rules(&self) -> Vec<&GpoRule> {
        self.rules
            .iter()
            .filter(|rule| rule.target_kind == "position")
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpoPosition {
    pub id: String,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpoHolder {
    pub person_id: String,
    pub engagement_id: String,
    pub name: String,
    pub account_ids: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GpoChanges {
    pub add: Vec<String>,
    pub remove: Vec<String>,
    pub retained: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpoPreview {
    pub token: String,
    pub expires_at: i64,
    pub target_name: String,
    pub positions: Vec<GpoPosition>,
    pub holders: Vec<GpoHolder>,
    pub changes: GpoChanges,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpoPolicyInput {
    pub position_id: String,
    pub expected_version: i64,
    pub connection_id: String,
    pub gpo_id: String,
    pub user_filter_group_id: String,
    pub computer_target_ou_id: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpoReceipt {
    pub position_id: String,
    pub version: i64,
    pub revision: i64,
    pub queued: i64,
    pub awaiting_account_linkage: i64,
    pub directory_status: String,
    pub endpoint_status: String,
}

pub type GpoFut<'a, T> = Pin<Box<dyn Future<Output = Result<T, ItError>> + Send + 'a>>;

pub trait GpoPort: Send + Sync {
    fn list_gpo<'a>(&'a self) -> GpoFut<'a, GpoOverview>;
    fn preview_policy<'a>(&'a self, input: &'a GpoPolicyInput) -> GpoFut<'a, GpoPreview> {
        let _ = input;
        Box::pin(async {
            Err(ItError::Invalid(
                "policy actions are not available on this access path".to_owned(),
            ))
        })
    }
    fn publish_policy<'a>(
        &'a self,
        input: &'a GpoPolicyInput,
        token: &'a str,
        key: &'a str,
    ) -> GpoFut<'a, GpoReceipt> {
        let _ = (input, token, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "policy actions are not available on this access path".to_owned(),
            ))
        })
    }
    fn scope_stamp(&self) -> String {
        String::new()
    }
}

pub struct HttpGpoPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    origin: Option<String>,
    transport: T,
}

impl<T: Transport> HttpGpoPort<T> {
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
            origin: None,
            transport,
        }
    }

    pub fn with_context(mut self, context: Context) -> Self {
        self.context = Some(context);
        self
    }

    pub fn with_origin(mut self, origin: impl Into<String>) -> Self {
        self.origin = Some(origin.into());
        self
    }

    pub fn scope_stamp(&self) -> String {
        ctx_stamp(&self.slug, self.context.as_ref())
    }

    fn url(&self) -> String {
        format!(
            "{}/api/v1/holdings/{}/technology/gpo-rules",
            self.base,
            escape(&self.slug)
        )
    }

    fn post(
        &self,
        suffix: &str,
        body: &str,
        key: Option<&str>,
    ) -> Result<TransportResponse, ItError> {
        if self.slug.is_empty() {
            return Err(ItError::Invalid("holding slug is required".into()));
        }
        let mut headers = ctx_headers(&self.headers, self.context.as_ref());
        headers.retain(|(name, _)| {
            !name.eq_ignore_ascii_case("content-type")
                && !name.eq_ignore_ascii_case("idempotency-key")
                && !name.eq_ignore_ascii_case("origin")
        });
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        if let Some(key) = key {
            headers.push(("idempotency-key".to_owned(), key.to_owned()));
        }
        if let Some(origin) = &self.origin {
            headers.push(("origin".to_owned(), origin.clone()));
        }
        let url = format!("{}{suffix}", self.url());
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

impl<T: Transport + Send + Sync> GpoPort for HttpGpoPort<T> {
    fn list_gpo<'a>(&'a self) -> GpoFut<'a, GpoOverview> {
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
            parse_overview(&reply.body)
        })
    }

    fn preview_policy<'a>(&'a self, input: &'a GpoPolicyInput) -> GpoFut<'a, GpoPreview> {
        Box::pin(async move {
            check_policy(input)?;
            let body = policy_body(input, None);
            let reply = self.post("/preview", &body, None)?;
            parse_gpo_preview(&reply.body)
        })
    }

    fn publish_policy<'a>(
        &'a self,
        input: &'a GpoPolicyInput,
        token: &'a str,
        key: &'a str,
    ) -> GpoFut<'a, GpoReceipt> {
        Box::pin(async move {
            check_policy(input)?;
            check_token(token)?;
            check_key(key)?;
            let body = policy_body(input, Some(token));
            let reply = self.post("/publish", &body, Some(key))?;
            parse_gpo_receipt(&reply.body, &input.position_id)
        })
    }

    fn scope_stamp(&self) -> String {
        HttpGpoPort::scope_stamp(self)
    }
}

fn bad() -> ItError {
    ItError::Unavailable("invalid policy data".into())
}

fn preview_bad() -> ItError {
    ItError::Unavailable("invalid policy preview".into())
}

fn publish_uncertain() -> ItError {
    ItError::Uncertain(
        "policy publish result could not be read; reload the policies before trying again"
            .into(),
    )
}

fn arr_of<'a>(row: &'a Value, key: &str, max: usize) -> Option<&'a Vec<Value>> {
    let values = row.get(key)?.as_array()?;
    if values.len() > max {
        return None;
    }
    Some(values)
}

fn text_row(row: &Value, key: &str, max: usize) -> Option<String> {
    match row.get(key) {
        None | Some(Value::Null) => Some(String::new()),
        Some(value) => {
            let text = value.as_str()?;
            if text.len() > max || text.chars().any(char::is_control) {
                return None;
            }
            Some(text.to_owned())
        }
    }
}

fn str_arr(row: &Value, key: &str, max: usize) -> Option<Vec<String>> {
    let values = arr_of(row, key, max)?;
    let mut out = Vec::with_capacity(values.len());
    for value in values {
        let text = value.as_str()?;
        if text.len() > 2000 || text.chars().any(char::is_control) {
            return None;
        }
        out.push(text.to_owned());
    }
    Some(out)
}

fn rule_of(row: &Value) -> Option<GpoRule> {
    let target = row.get("target")?;
    let target_id = text_of(target, "id", 512)?;
    Some(GpoRule {
        id: text_of(row, "id", 512)?,
        target_kind: text_of(target, "kind", 64)?,
        target_id: target_id.clone(),
        target_name: text_row(row, "targetName", 512).filter(|name| !name.is_empty()).unwrap_or(target_id),
        version: num_of(row, "version", 0)?,
        revision: num_of(row, "revision", 0)?,
        connection_id: text_of(row, "connectionId", 512)?,
        gpo_id: text_of(row, "gpoId", 512)?,
        user_filter_group_id: text_of(row, "userFilterGroupId", 512)?,
        computer_target_ou_id: text_of(row, "computerTargetOuId", 512)?,
        active: bool_of(row, "active")?,
        directory_status: text_of(row, "directoryStatus", 64)?,
        legacy_position_id: text_row(row, "legacyPositionId", 512)?,
    })
}

fn task_of(row: &Value) -> Option<GpoTask> {
    let position_id = text_of(row, "positionId", 512)?;
    Some(GpoTask {
        position_name: text_row(row, "positionName", 512)
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| position_id.clone()),
        position_id,
        version: num_of(row, "version", 0)?,
        policy_version: num_of(row, "policyVersion", 0)?,
        status: text_of(row, "status", 64)?,
        mapping_count: num_of(row, "mappingCount", 0)?,
        verified_count: num_of(row, "verifiedCount", 0)?,
    })
}

pub fn parse_overview(body: &str) -> Result<GpoOverview, ItError> {
    let data = data_of(body)?;
    let mut rules = Vec::new();
    let mut seen_rules = BTreeSet::new();
    for row in arr_of(&data, "rules", 1000).ok_or_else(bad)? {
        let rule = rule_of(row).ok_or_else(bad)?;
        if !seen_rules.insert(rule.id.clone()) {
            return Err(bad());
        }
        rules.push(rule);
    }
    let mut tasks = Vec::new();
    let mut seen_tasks = BTreeSet::new();
    for row in arr_of(&data, "tasks", 1000).ok_or_else(bad)? {
        let task = task_of(row).ok_or_else(bad)?;
        if !seen_tasks.insert(task.position_id.clone()) {
            return Err(bad());
        }
        tasks.push(task);
    }
    Ok(GpoOverview {
        rules,
        tasks,
        can_manage: bool_of(&data, "canManage").ok_or_else(bad)?,
    })
}

fn token_ok(token: &str) -> bool {
    token.chars().count() == 64
        && token
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}

pub fn parse_gpo_preview(body: &str) -> Result<GpoPreview, ItError> {
    let data = data_of(body)?;
    let token = text_of(&data, "token", 512).ok_or_else(preview_bad)?;
    if !token_ok(&token) {
        return Err(preview_bad());
    }
    let mut positions = Vec::new();
    let mut seen_positions = BTreeSet::new();
    for row in arr_of(&data, "positions", 1000).ok_or_else(preview_bad)? {
        let position = GpoPosition {
            id: text_of(row, "id", 512).ok_or_else(preview_bad)?,
            title: text_row(row, "title", 512).ok_or_else(preview_bad)?,
        };
        if !seen_positions.insert(position.id.clone()) {
            return Err(preview_bad());
        }
        positions.push(position);
    }
    let mut holders = Vec::new();
    for row in arr_of(&data, "holders", 1000).ok_or_else(preview_bad)? {
        holders.push(GpoHolder {
            person_id: text_row(row, "personId", 512).ok_or_else(preview_bad)?,
            engagement_id: text_row(row, "engagementId", 512).ok_or_else(preview_bad)?,
            name: text_row(row, "name", 512).ok_or_else(preview_bad)?,
            account_ids: str_arr(row, "accountIds", 1000).ok_or_else(preview_bad)?,
        });
    }
    let changes = data.get("changes").ok_or_else(preview_bad)?;
    Ok(GpoPreview {
        token,
        expires_at: num_of(&data, "expiresAt", 0).ok_or_else(preview_bad)?,
        target_name: text_row(&data, "targetName", 512).ok_or_else(preview_bad)?,
        positions,
        holders,
        changes: GpoChanges {
            add: str_arr(changes, "add", 1000).ok_or_else(preview_bad)?,
            remove: str_arr(changes, "remove", 1000).ok_or_else(preview_bad)?,
            retained: str_arr(changes, "retained", 1000).ok_or_else(preview_bad)?,
        },
    })
}

pub fn parse_gpo_receipt(body: &str, position_id: &str) -> Result<GpoReceipt, ItError> {
    let data = data_of(body).map_err(|_| publish_uncertain())?;
    if text_of(&data, "positionId", 512).as_deref() != Some(position_id) {
        return Err(publish_uncertain());
    }
    let version = num_of(&data, "version", 1).ok_or_else(publish_uncertain)?;
    Ok(GpoReceipt {
        position_id: position_id.to_owned(),
        version,
        revision: num_of(&data, "revision", 0).ok_or_else(publish_uncertain)?,
        queued: num_of(&data, "queued", 0).ok_or_else(publish_uncertain)?,
        awaiting_account_linkage: num_of(&data, "awaitingAccountLinkage", 0)
            .ok_or_else(publish_uncertain)?,
        directory_status: text_of(&data, "directoryStatus", 64)
            .ok_or_else(publish_uncertain)?,
        endpoint_status: text_of(&data, "endpointStatus", 64)
            .ok_or_else(publish_uncertain)?,
    })
}

fn id_ok(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 180 && !value.chars().any(char::is_control)
}

fn check_policy(input: &GpoPolicyInput) -> Result<(), ItError> {
    let invalid = |text: &str| ItError::Invalid(text.to_owned());
    if !id_ok(input.position_id.trim()) {
        return Err(invalid("position is invalid"));
    }
    if !id_ok(input.connection_id.trim()) {
        return Err(invalid("connection id is invalid"));
    }
    if !id_ok(input.gpo_id.trim()) {
        return Err(invalid("Group Policy id is invalid"));
    }
    if !id_ok(input.user_filter_group_id.trim()) {
        return Err(invalid("user filter group is invalid"));
    }
    if !id_ok(input.computer_target_ou_id.trim()) {
        return Err(invalid("computer target OU is invalid"));
    }
    if !(0..=MAX_SAFE).contains(&input.expected_version) {
        return Err(invalid("position version is out of range; reload the policies"));
    }
    if !people_text_ok(input.reason.trim(), 3, 1000) {
        return Err(invalid("policy reason needs 3 to 1,000 characters"));
    }
    Ok(())
}

fn check_token(token: &str) -> Result<(), ItError> {
    if !token_ok(token) {
        return Err(ItError::Invalid("preview token is invalid".into()));
    }
    Ok(())
}

fn check_key(key: &str) -> Result<(), ItError> {
    if !valid_command_key(key) {
        return Err(ItError::Invalid("idempotency key is invalid".into()));
    }
    Ok(())
}

fn policy_body(input: &GpoPolicyInput, token: Option<&str>) -> String {
    let mut body = serde_json::json!({
        "target": { "kind": "position", "id": input.position_id },
        "expectedVersion": input.expected_version,
        "connectionId": input.connection_id,
        "gpoId": input.gpo_id,
        "userFilterGroupId": input.user_filter_group_id,
        "computerTargetOuId": input.computer_target_ou_id,
        "reason": input.reason,
    });
    if let Some(token) = token {
        body["previewToken"] = Value::String(token.to_owned());
    }
    body.to_string()
}

fn legacy_rule(rule: &GpoRule) -> bool {
    if rule.target_id.is_empty() {
        return false;
    }
    if !rule.legacy_position_id.is_empty() {
        return rule.legacy_position_id == rule.target_id;
    }
    rule.id == format!("legacy-position:{}", rule.target_id)
}

pub fn gpo_expected_version(data: &GpoOverview, position_id: &str) -> Option<i64> {
    let mut found: Option<i64> = None;
    for rule in data
        .position_rules()
        .into_iter()
        .filter(|rule| rule.target_id == position_id)
    {
        if !rule.active || !legacy_rule(rule) {
            continue;
        }
        if found.is_some() {
            return None;
        }
        found = Some(rule.version);
    }
    if let Some(task) = data
        .tasks
        .iter()
        .find(|task| task.position_id == position_id)
    {
        return Some(task.policy_version);
    }
    found
}

pub fn gpo_positions(data: &GpoOverview) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut seen = BTreeSet::new();
    for task in &data.tasks {
        if seen.insert(task.position_id.clone()) {
            out.push((task.position_id.clone(), task.position_name.clone()));
        }
    }
    for rule in data.position_rules() {
        if seen.insert(rule.target_id.clone()) {
            out.push((rule.target_id.clone(), rule.target_name.clone()));
        }
    }
    out
}

pub fn new_gpo_policy(
    data: &GpoOverview,
    position_id: &str,
    connection_id: &str,
    gpo_id: &str,
    user_filter_group_id: &str,
    computer_target_ou_id: &str,
    reason: &str,
) -> Option<GpoPolicyInput> {
    if !data.can_manage {
        return None;
    }
    let position_id = position_id.trim().to_owned();
    let expected_version = gpo_expected_version(data, &position_id)?;
    let input = GpoPolicyInput {
        expected_version,
        position_id,
        connection_id: connection_id.trim().to_owned(),
        gpo_id: gpo_id.trim().to_owned(),
        user_filter_group_id: user_filter_group_id.trim().to_owned(),
        computer_target_ou_id: computer_target_ou_id.trim().to_owned(),
        reason: reason.trim().to_owned(),
    };
    if check_policy(&input).is_err() {
        return None;
    }
    if !gpo_positions(data)
        .iter()
        .any(|(id, _)| id == &input.position_id)
    {
        return None;
    }
    Some(input)
}

pub fn gpo_publish_key(input: &GpoPolicyInput, token: &str) -> String {
    let version = input.expected_version.to_string();
    command_key(
        "it-gpo-publish",
        &[
            &input.position_id,
            &version,
            &input.connection_id,
            &input.gpo_id,
            &input.user_filter_group_id,
            &input.computer_target_ou_id,
            &input.reason,
            token,
        ],
    )
}

pub fn policies_grant(data: Option<&Result<GpoOverview, ItError>>) -> crate::screens::Grant {
    match data {
        None => crate::screens::Grant::Pending,
        Some(Ok(_)) => crate::screens::Grant::Granted,
        Some(Err(ItError::Unauthorized | ItError::Denied(_) | ItError::NotFound)) => {
            crate::screens::Grant::Denied
        }
        Some(Err(_)) => crate::screens::Grant::Unknown,
    }
}

fn stale() -> ItError {
    stale_text(STALE_TEXT)
}

#[derive(Clone, PartialEq)]
enum GpoAttempt {
    Preview(GpoPolicyInput, String),
    Publish(GpoPolicyInput, String, String),
}

impl GpoAttempt {
    fn key(&self) -> &str {
        match self {
            GpoAttempt::Preview(_, key) => key,
            GpoAttempt::Publish(_, _, key) => key,
        }
    }

    fn is_publish(&self) -> bool {
        matches!(self, GpoAttempt::Publish(_, _, _))
    }
}

#[derive(Clone, PartialEq)]
enum GpoOutcome {
    Preview(GpoPolicyInput, GpoPreview),
    Published(GpoReceipt),
}

#[allow(non_snake_case)]
pub fn PoliciesList(port: Arc<dyn GpoPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = p.scope_stamp();
            let outcome = p.list_gpo().await;
            if stamp != p.scope_stamp() {
                Err(stale())
            } else {
                outcome
            }
        }
    });
    let got_list = list.read();
    let data: Option<GpoOverview> = (*got_list).as_ref().and_then(|r| r.as_ref().ok()).cloned();
    let list_error = (*got_list).as_ref().and_then(|r| r.as_ref().err()).cloned();
    let waiting = (*got_list).is_none();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let attempt = use_signal(|| None::<GpoAttempt>);
    let notice = use_signal(|| None::<String>);
    let failed = use_signal(|| None::<ItError>);
    let held = use_signal(|| None::<(GpoPolicyInput, GpoPreview)>);
    let write_port = port.clone();
    let trans = use_resource(move || {
        let p = write_port.clone();
        async move {
            let stamp = p.scope_stamp();
            let current = attempt.read().clone();
            let done = match current {
                Some(GpoAttempt::Preview(input, key)) => Some((
                    key.clone(),
                    p.preview_policy(&input)
                        .await
                        .map(|preview| GpoOutcome::Preview(input.clone(), preview)),
                )),
                Some(GpoAttempt::Publish(input, token, key)) => Some((
                    key.clone(),
                    p.publish_policy(&input, &token, &key)
                        .await
                        .map(GpoOutcome::Published),
                )),
                None => None,
            };
            done.map(|(key, outcome)| {
                let outcome = if stamp != p.scope_stamp() {
                    Err(stale())
                } else {
                    outcome
                };
                (key, outcome)
            })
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
        if came_key != current.key() {
            return;
        }
        let was_publish = current.is_publish();
        let mut a = attempt;
        a.set(None);
        match result {
            Ok(GpoOutcome::Preview(input, preview)) => {
                let mut h = held;
                h.set(Some((input, preview)));
                let mut m = notice;
                m.set(None);
                let mut f = failed;
                f.set(None);
            }
            Ok(GpoOutcome::Published(receipt)) => {
                let mut h = held;
                h.set(None);
                let mut m = notice;
                m.set(Some(format!(
                    "Policy for position {} published at version {}. {} holder(s) queued for directory delivery; {} awaiting account linkage. Directory configuration is queued separately.",
                    receipt.position_id, receipt.version, receipt.queued, receipt.awaiting_account_linkage
                )));
                let mut r = list;
                r.restart();
            }
            Err(error) => {
                if was_publish {
                    let mut h = held;
                    h.set(None);
                }
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    let busy = attempt.read().is_some();
    let notice_now = notice.read().clone();
    let failed_now = failed.read().clone();
    let held_now = held.read().clone();
    let check_write = Callback::new(move |_: ()| {
        let mut f = failed;
        f.set(None);
        let mut m = notice;
        m.set(None);
        let mut r = list;
        r.restart();
    });
    let position = use_signal(String::new);
    let connection_id = use_signal(String::new);
    let gpo_id = use_signal(String::new);
    let group_id = use_signal(String::new);
    let ou_id = use_signal(String::new);
    let reason = use_signal(String::new);
    let touch = Callback::new(move |_: ()| {
        let mut a = attempt;
        a.set(None);
        let mut f = failed;
        f.set(None);
        let mut m = notice;
        m.set(None);
        let mut h = held;
        h.set(None);
    });
    let position_options = data.as_ref().map(gpo_positions).unwrap_or_default();
    let position_text = position.read().clone();
    let effective_position = if position_options
        .iter()
        .any(|(id, _)| id == &position_text)
    {
        position_text.clone()
    } else {
        position_options
            .first()
            .map(|(id, _)| id.clone())
            .unwrap_or_default()
    };
    let version_unknown = data
        .as_ref()
        .map(|page| gpo_expected_version(page, &effective_position).is_none())
        .unwrap_or(false);
    let built = data.as_ref().and_then(|page| {
        new_gpo_policy(
            page,
            &effective_position,
            &connection_id.read().clone(),
            &gpo_id.read().clone(),
            &group_id.read().clone(),
            &ou_id.read().clone(),
            &reason.read().clone(),
        )
    });
    rsx! {
        div { class: "it-root",
            style { "{CSS}" }
            {head("Policies", &format!("IT · {holding_slug}"))}
            p { class: "it-muted",
                "Group Policy mappings for positions in your scope. Reading needs iam.read, people.read, people.manage, or organization.manage. Publishing needs the it_admin role with iam.directory.apply in a holding-wide scope, an active assignment for your work context, and fresh MFA."
            }
            if let Some(notice_text) = &notice_now {
                p { class: "it-muted", role: "status", "{notice_text}" }
            }
            if let Some(error) = &failed_now {
                {fail_block(error, check_write, SIGN_IN_TEXT, "That policy record was not found.")}
            }
            if let Some(page) = &data {
                div { class: "it-tiles",
                    div { class: "it-tile",
                        span { class: "it-tile-label", "Position policies" }
                        span { class: "it-tile-value", "{page.position_rules().len()}" }
                        span { class: "it-tile-caption", "{page.tasks.len()} position tasks" }
                    }
                }
            }
            section { class: "it-card", aria_label: "Position policies",
                h2 { class: "it-h2", "Position policies" }
                if waiting {
                    p { class: "it-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list, SIGN_IN_TEXT, "That policy record was not found.")}
                }
                if let Some(page) = &data {
                    if page.position_rules().is_empty() {
                        div { class: "it-empty",
                            p { class: "it-empty-title", "No position policies" }
                            p { class: "it-muted", "No Group Policy is mapped to a position in your scope." }
                        }
                    }
                    div { class: "it-rows",
                        for rule in page.rules.iter().filter(|rule| rule.target_kind == "position").cloned().collect::<Vec<_>>() {
                            div { class: "it-row", key: "{rule.id}",
                                span {
                                    span { class: "it-row-title", "{rule.target_name}" }
                                    span { class: "it-row-sub", "{rule.target_id} · {rule.connection_id} · {rule.gpo_id} · version {rule.version}" }
                                }
                                span { class: "it-row-amount", "{rule.directory_status}" }
                            }
                        }
                    }
                }
            }
            section { class: "it-card", aria_label: "Position tasks",
                h2 { class: "it-h2", "Position tasks" }
                if let Some(page) = &data {
                    if page.tasks.is_empty() {
                        div { class: "it-empty",
                            p { class: "it-empty-title", "No position tasks" }
                            p { class: "it-muted", "No position needs a Group Policy mapping in your scope." }
                        }
                    }
                    div { class: "it-rows",
                        for task in page.tasks.clone() {
                            div { class: "it-row", key: "{task.position_id}",
                                span {
                                    span { class: "it-row-title", "{task.position_name}" }
                                    span { class: "it-row-sub", "{task.position_id} · version {task.version} · {task.mapping_count} mappings" }
                                }
                                span { class: "it-row-amount", "{task.status}" }
                            }
                        }
                    }
                }
            }
            if let Some(page) = &data {
                if page.can_manage {
                    section { class: "it-card", aria_label: "Publish a position policy",
                        h2 { class: "it-h2", "Publish a position policy" }
                        if version_unknown {
                            p { class: "it-muted", "This position's policy version can't be confirmed from the current list, so it can't be published here. Reload, or choose a position with a confirmed policy version." }
                        }
                        {policy_form(position_options.clone(), effective_position.clone(), position, connection_id, gpo_id, group_id, ou_id, reason, attempt, notice, failed, touch, busy, built.clone(), held_now.clone())}
                    }
                } else {
                    p { class: "it-muted", "Publishing a policy needs the it_admin role with iam.directory.apply in a holding-wide scope, an active assignment for your work context, and fresh MFA. You can review the policies and tasks above." }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn policy_form(
    positions: Vec<(String, String)>,
    position_text: String,
    position: Signal<String>,
    connection_id: Signal<String>,
    gpo_id: Signal<String>,
    group_id: Signal<String>,
    ou_id: Signal<String>,
    reason: Signal<String>,
    attempt: Signal<Option<GpoAttempt>>,
    notice: Signal<Option<String>>,
    failed: Signal<Option<ItError>>,
    touch: Callback<()>,
    busy: bool,
    built: Option<GpoPolicyInput>,
    held_now: Option<(GpoPolicyInput, GpoPreview)>,
) -> Element {
    let connection_text = connection_id.read().clone();
    let gpo_text = gpo_id.read().clone();
    let group_text = group_id.read().clone();
    let ou_text = ou_id.read().clone();
    let reason_text = reason.read().clone();
    let publish_held = held_now.clone();
    let can_submit = built.is_some();
    rsx! {
        label { class: "it-form-label",
            "Position"
            select {
                class: "it-select",
                value: "{position_text}",
                aria_label: "Position",
                disabled: busy,
                onchange: move |evt| {
                    touch.call(());
                    let mut p = position;
                    p.set(evt.value());
                },
                option { value: "", "Choose position" }
                for (position_id, position_name) in positions.clone() {
                    option { key: "{position_id}", value: "{position_id}", "{position_name}" }
                }
            }
        }
        if positions.is_empty() {
            p { class: "it-muted", "No position is visible. Nothing can be published here." }
        }
        label { class: "it-form-label",
            "Connection ID"
            input {
                class: "it-search-input",
                r#type: "text",
                value: "{connection_text}",
                aria_label: "Connection ID",
                disabled: busy,
                oninput: move |evt| {
                    touch.call(());
                    let mut c = connection_id;
                    c.set(evt.value());
                },
            }
        }
        label { class: "it-form-label",
            "Group Policy ID"
            input {
                class: "it-search-input",
                r#type: "text",
                value: "{gpo_text}",
                aria_label: "Group Policy ID",
                disabled: busy,
                oninput: move |evt| {
                    touch.call(());
                    let mut g = gpo_id;
                    g.set(evt.value());
                },
            }
        }
        label { class: "it-form-label",
            "User filter group ID"
            input {
                class: "it-search-input",
                r#type: "text",
                value: "{group_text}",
                aria_label: "User filter group ID",
                disabled: busy,
                oninput: move |evt| {
                    touch.call(());
                    let mut g = group_id;
                    g.set(evt.value());
                },
            }
        }
        label { class: "it-form-label",
            "Computer target OU ID"
            input {
                class: "it-search-input",
                r#type: "text",
                value: "{ou_text}",
                aria_label: "Computer target OU ID",
                disabled: busy,
                oninput: move |evt| {
                    touch.call(());
                    let mut o = ou_id;
                    o.set(evt.value());
                },
            }
        }
        label { class: "it-form-label",
            "Reason"
            textarea {
                class: "it-search-input",
                rows: "3",
                value: "{reason_text}",
                placeholder: "Why is this Group Policy being mapped to the position?",
                aria_label: "Policy reason",
                disabled: busy,
                oninput: move |evt| {
                    touch.call(());
                    let mut r = reason;
                    r.set(evt.value());
                },
            }
        }
        p { class: "it-muted", "A reason of 3 to 1,000 characters is required. Preview the change, then publish it with the previewed token. Publishing needs fresh MFA on the server." }
        div { class: "it-action-row",
            button {
                class: "it-btn",
                disabled: busy || !can_submit,
                onclick: move |_| {
                    let Some(input) = built.clone() else {
                        return;
                    };
                    let tag = gpo_publish_key(&input, "");
                    let mut a = attempt;
                    a.set(Some(GpoAttempt::Preview(input, tag)));
                    let mut m = notice;
                    m.set(None);
                    let mut f = failed;
                    f.set(None);
                },
                "Preview change"
            }
        }
        if let Some((input, preview)) = &held_now {
            div { class: "it-card",
                h2 { class: "it-h2", "Preview" }
                p { class: "it-muted", "{preview.target_name} · {input.position_id} · expires {format_millis(preview.expires_at)}" }
                p { class: "it-muted", "{preview.holders.len()} holder(s) · will add {preview.changes.add.len()} · will remove {preview.changes.remove.len()} · retained {preview.changes.retained.len()}" }
                div { class: "it-rows",
                    for holder in preview.holders.clone() {
                        div { class: "it-row", key: "{holder.person_id}-{holder.engagement_id}",
                            span {
                                span { class: "it-row-title", "{holder.name}" }
                                span { class: "it-row-sub", "{holder.person_id} · {holder.engagement_id}" }
                            }
                            span { class: "it-row-amount", "{holder.account_ids.len()} accounts" }
                        }
                    }
                }
                div { class: "it-action-row",
                    button {
                        class: "it-btn",
                        disabled: busy,
                        onclick: move |_| {
                            let Some((held_input, held_preview)) = publish_held.clone() else {
                                return;
                            };
                            let key = gpo_publish_key(&held_input, &held_preview.token);
                            let mut a = attempt;
                            a.set(Some(GpoAttempt::Publish(
                                held_input,
                                held_preview.token.clone(),
                                key,
                            )));
                            let mut m = notice;
                            m.set(None);
                            let mut f = failed;
                            f.set(None);
                        },
                        "Publish policy"
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::Future;
    use std::task::{Context as TaskContext, Poll, Waker};

    fn run<T>(future: impl Future<Output = T>) -> T {
        let mut future = Box::pin(future);
        let waker = Waker::noop();
        let mut cx = TaskContext::from_waker(&waker);
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    #[derive(Clone)]
    struct Rec {
        log: Arc<std::sync::Mutex<Vec<(String, String, String, String)>>>,
        status: u16,
        body: String,
    }

    impl Rec {
        fn new(status: u16, body: &str) -> Self {
            Self {
                log: Arc::new(std::sync::Mutex::new(Vec::new())),
                status,
                body: body.to_owned(),
            }
        }

        fn calls(&self) -> Vec<(String, String, String, String)> {
            self.log.lock().expect("log lock").clone()
        }
    }

    impl Transport for Rec {
        fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
            let seen = headers
                .iter()
                .map(|(name, value)| format!("{name}={value};"))
                .collect::<String>();
            self.log.lock().expect("log lock").push((
                "GET".to_owned(),
                url.to_owned(),
                String::new(),
                seen,
            ));
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            let seen = headers
                .iter()
                .map(|(name, value)| format!("{name}={value};"))
                .collect::<String>();
            self.log.lock().expect("log lock").push((
                "POST".to_owned(),
                url.to_owned(),
                body.to_owned(),
                seen,
            ));
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used".to_owned())
        }
    }

    const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn sample_policy() -> GpoPolicyInput {
        GpoPolicyInput {
            position_id: "pos-1".to_owned(),
            expected_version: 3,
            connection_id: "conn-1".to_owned(),
            gpo_id: "gpo-1".to_owned(),
            user_filter_group_id: "grp-1".to_owned(),
            computer_target_ou_id: "ou-1".to_owned(),
            reason: "Map the operations GPO".to_owned(),
        }
    }

    fn overview_body() -> String {
        r#"{"data":{"rules":[{"id":"rule-1","target":{"kind":"position","id":"pos-1"},"targetName":"Operations Manager","version":3,"revision":2,"connectionId":"conn-1","gpoId":"gpo-1","userFilterGroupId":"grp-1","computerTargetOuId":"ou-1","active":true,"directoryStatus":"pending","legacyPositionId":"pos-1"},{"id":"rule-2","target":{"kind":"level","id":"lvl-1"},"targetName":"Senior","version":1,"revision":1,"connectionId":"conn-1","gpoId":"gpo-2","userFilterGroupId":"grp-2","computerTargetOuId":"ou-2","active":true,"directoryStatus":"directory_applied","legacyPositionId":null}],"effectiveByPosition":{},"jobs":[],"tasks":[{"positionId":"pos-1","positionName":"Operations Manager","version":5,"policyVersion":3,"status":"pending","mappingCount":1,"verifiedCount":0},{"positionId":"pos-2","positionName":"Support Lead","version":2,"policyVersion":0,"status":"completed","mappingCount":1,"verifiedCount":1}],"canManage":true}}"#
            .to_owned()
    }

    fn preview_body() -> String {
        format!(
            r##"{{"data":{{"token":"{TOKEN}","expiresAt":1700000600000,"target":{{"kind":"position","id":"pos-1"}},"targetName":"Operations Manager","positions":[{{"id":"pos-1","title":"Operations Manager"}}],"holders":[{{"personId":"p-1","engagementId":"e-1","name":"Ada","accountIds":["acct-1"]}}],"changes":{{"add":["acct-1"],"remove":[],"retained":["acct-2"]}}}}}}"##
        )
    }

    fn port(rec: Rec) -> HttpGpoPort<Rec> {
        HttpGpoPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![(
                "origin".to_owned(),
                "https://stale.example.test".to_owned(),
            )],
            rec,
        )
        .with_origin("https://acme.example.test")
    }

    #[test]
    fn http_gpo_overview_parses_rules_tasks_can_manage() {
        let rec = Rec::new(200, &overview_body());
        let overview = run(port(rec.clone()).list_gpo()).expect("overview");
        assert!(overview.can_manage);
        assert_eq!(overview.rules.len(), 2);
        assert_eq!(overview.position_rules().len(), 1);
        assert_eq!(overview.position_rules()[0].target_name, "Operations Manager");
        assert_eq!(overview.position_rules()[0].version, 3);
        assert_eq!(overview.tasks.len(), 2);
        assert_eq!(overview.tasks[0].position_id, "pos-1");
        assert_eq!(overview.tasks[0].status, "pending");
        assert_eq!(overview.tasks[1].verified_count, 1);
        assert_eq!(overview.tasks[0].policy_version, 3);
        assert_eq!(overview.tasks[1].policy_version, 0);
        assert_eq!(gpo_expected_version(&overview, "pos-1"), Some(3));
        assert_eq!(gpo_expected_version(&overview, "pos-2"), Some(0));
        assert_eq!(
            gpo_positions(&overview),
            vec![
                ("pos-1".to_owned(), "Operations Manager".to_owned()),
                ("pos-2".to_owned(), "Support Lead".to_owned()),
            ]
        );
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/technology/gpo-rules"
        );
    }

    #[test]
    fn http_gpo_preview_shape_without_idempotency_key() {
        let rec = Rec::new(200, &preview_body());
        let preview = run(port(rec.clone()).preview_policy(&sample_policy())).expect("preview");
        assert_eq!(preview.token, TOKEN);
        assert_eq!(preview.expires_at, 1700000600000);
        assert_eq!(preview.target_name, "Operations Manager");
        assert_eq!(preview.positions.len(), 1);
        assert_eq!(preview.positions[0].id, "pos-1");
        assert_eq!(preview.holders.len(), 1);
        assert_eq!(preview.holders[0].name, "Ada");
        assert_eq!(preview.holders[0].account_ids, vec!["acct-1".to_owned()]);
        assert_eq!(preview.changes.add, vec!["acct-1".to_owned()]);
        assert!(preview.changes.remove.is_empty());
        assert_eq!(preview.changes.retained, vec!["acct-2".to_owned()]);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/technology/gpo-rules/preview"
        );
        assert!(!calls[0].3.to_lowercase().contains("idempotency-key"));
        assert!(calls[0].3.contains("origin=https://acme.example.test;"));
        assert!(!calls[0].3.contains("stale.example.test"));
        let sent: Value = serde_json::from_str(&calls[0].2).expect("preview body");
        assert_eq!(
            sent,
            serde_json::json!({
                "target": { "kind": "position", "id": "pos-1" },
                "expectedVersion": 3,
                "connectionId": "conn-1",
                "gpoId": "gpo-1",
                "userFilterGroupId": "grp-1",
                "computerTargetOuId": "ou-1",
                "reason": "Map the operations GPO",
            })
        );
    }

    #[test]
    fn http_gpo_publish_reuses_token_key_and_body() {
        let rec = Rec::new(
            200,
            r#"{"data":{"positionId":"pos-1","version":4,"revision":3,"queued":1,"awaitingAccountLinkage":0,"directoryStatus":"pending","endpointStatus":"unconfirmed"}}"#,
        );
        let input = sample_policy();
        let key = gpo_publish_key(&input, TOKEN);
        let receipt = run(port(rec.clone()).publish_policy(&input, TOKEN, &key)).expect("publish");
        assert_eq!(receipt.position_id, "pos-1");
        assert_eq!(receipt.version, 4);
        assert_eq!(receipt.revision, 3);
        assert_eq!(receipt.queued, 1);
        assert_eq!(receipt.awaiting_account_linkage, 0);
        assert_eq!(receipt.directory_status, "pending");
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/technology/gpo-rules/publish"
        );
        assert!(calls[0].3.contains(&format!("idempotency-key={key};")));
        assert!(calls[0].3.contains("origin=https://acme.example.test;"));
        let sent: Value = serde_json::from_str(&calls[0].2).expect("publish body");
        assert_eq!(
            sent,
            serde_json::json!({
                "target": { "kind": "position", "id": "pos-1" },
                "expectedVersion": 3,
                "connectionId": "conn-1",
                "gpoId": "gpo-1",
                "userFilterGroupId": "grp-1",
                "computerTargetOuId": "ou-1",
                "reason": "Map the operations GPO",
                "previewToken": TOKEN,
            })
        );
    }

    #[test]
    fn http_gpo_writes_validation_stays_local() {
        let rec = Rec::new(200, &preview_body());
        let client = port(rec.clone());
        let key = gpo_publish_key(&sample_policy(), TOKEN);
        let mut cases: Vec<GpoPolicyInput> = Vec::new();
        let mut no_position = sample_policy();
        no_position.position_id = String::new();
        cases.push(no_position);
        let mut long_gpo = sample_policy();
        long_gpo.gpo_id = "x".repeat(181);
        cases.push(long_gpo);
        let mut short_reason = sample_policy();
        short_reason.reason = "no".to_owned();
        cases.push(short_reason);
        let mut bad_version = sample_policy();
        bad_version.expected_version = -1;
        cases.push(bad_version);
        for case in &cases {
            assert!(matches!(
                run(client.preview_policy(case)),
                Err(ItError::Invalid(_))
            ));
            assert!(matches!(
                run(client.publish_policy(case, TOKEN, &key)),
                Err(ItError::Invalid(_))
            ));
        }
        let upper_token = TOKEN.to_uppercase();
        assert!(matches!(
            run(client.publish_policy(&sample_policy(), &upper_token, &key)),
            Err(ItError::Invalid(_))
        ));
        assert!(matches!(
            run(client.publish_policy(&sample_policy(), "short", &key)),
            Err(ItError::Invalid(_))
        ));
        assert!(matches!(
            run(client.publish_policy(&sample_policy(), TOKEN, "bad key")),
            Err(ItError::Invalid(_))
        ));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn http_gpo_publish_receipt_mismatch_is_uncertain() {
        let input = sample_policy();
        let key = gpo_publish_key(&input, TOKEN);
        let wrong_position = Rec::new(
            200,
            r#"{"data":{"positionId":"pos-9","version":4,"revision":3,"queued":1,"awaitingAccountLinkage":0,"directoryStatus":"pending","endpointStatus":"unconfirmed"}}"#,
        );
        assert!(matches!(
            run(port(wrong_position).publish_policy(&input, TOKEN, &key)),
            Err(ItError::Uncertain(_))
        ));
        let no_version = Rec::new(
            200,
            r#"{"data":{"positionId":"pos-1","revision":3,"queued":1,"awaitingAccountLinkage":0,"directoryStatus":"pending","endpointStatus":"unconfirmed"}}"#,
        );
        assert!(matches!(
            run(port(no_version).publish_policy(&input, TOKEN, &key)),
            Err(ItError::Uncertain(_))
        ));
        let bool_counts = Rec::new(
            200,
            r#"{"data":{"positionId":"pos-1","version":4,"revision":3,"queued":true,"awaitingAccountLinkage":false,"directoryStatus":"pending","endpointStatus":"unconfirmed"}}"#,
        );
        assert!(matches!(
            run(port(bool_counts).publish_policy(&input, TOKEN, &key)),
            Err(ItError::Uncertain(_))
        ));
    }

    fn rule(id: &str, position_id: &str, version: i64, active: bool, legacy: &str) -> GpoRule {
        GpoRule {
            id: id.to_owned(),
            target_kind: "position".to_owned(),
            target_id: position_id.to_owned(),
            target_name: position_id.to_owned(),
            version,
            revision: 1,
            connection_id: "conn-1".to_owned(),
            gpo_id: "gpo-1".to_owned(),
            user_filter_group_id: "grp-1".to_owned(),
            computer_target_ou_id: "ou-1".to_owned(),
            active,
            directory_status: "pending".to_owned(),
            legacy_position_id: legacy.to_owned(),
        }
    }

    fn task(position_id: &str, policy_version: i64) -> GpoTask {
        GpoTask {
            position_id: position_id.to_owned(),
            position_name: position_id.to_owned(),
            version: 1,
            policy_version,
            status: "pending".to_owned(),
            mapping_count: 0,
            verified_count: 0,
        }
    }

    #[test]
    fn http_gpo_overview_rejects_missing_or_malformed_policy_version() {
        let valid = overview_body();
        assert!(parse_overview(&valid).is_ok());
        let missing = valid.replace(r#""policyVersion":3,"#, "");
        assert!(parse_overview(&missing).is_err());
        for malformed in [
            valid.replace(r#""policyVersion":3"#, r#""policyVersion":"3""#),
            valid.replace(r#""policyVersion":3"#, r#""policyVersion":null"#),
            valid.replace(r#""policyVersion":3"#, r#""policyVersion":-1"#),
            valid.replace(r#""policyVersion":3"#, r#""policyVersion":true"#),
        ] {
            assert!(parse_overview(&malformed).is_err());
        }
    }

    #[test]
    fn gpo_expected_version_uses_task_policy_version_for_unmapped_and_never_mapped() {
        let overview = GpoOverview {
            rules: vec![
                rule("legacy-position:pos-unmapped", "pos-unmapped", 9, false, "pos-unmapped"),
                rule("rule-mapped", "pos-mapped", 3, true, "pos-mapped"),
            ],
            tasks: vec![
                task("pos-unmapped", 4),
                task("pos-never", 0),
                task("pos-mapped", 8),
            ],
            can_manage: true,
        };
        assert_eq!(gpo_expected_version(&overview, "pos-unmapped"), Some(4));
        assert_eq!(gpo_expected_version(&overview, "pos-never"), Some(0));
        assert_eq!(gpo_expected_version(&overview, "pos-mapped"), Some(8));
        assert_eq!(gpo_expected_version(&overview, "pos-absent"), None);
        let mut duplicate = overview.clone();
        duplicate
            .rules
            .push(rule("rule-dup", "pos-mapped", 5, true, "pos-mapped"));
        assert_eq!(gpo_expected_version(&duplicate, "pos-mapped"), None);
    }

    #[test]
    fn gpo_expected_version_only_trusts_active_legacy_rule() {
        let overview = GpoOverview {
            rules: vec![
                rule("rule-1", "pos-1", 3, true, "pos-1"),
                rule("legacy-position:pos-2", "pos-2", 7, false, ""),
                rule("rule-3", "pos-3", 9, true, ""),
                rule("rule-4", "pos-4", 5, true, "pos-4"),
                rule("rule-5", "pos-4", 2, true, ""),
                rule("legacy-position:pos-5", "pos-5", 4, true, ""),
            ],
            tasks: Vec::new(),
            can_manage: true,
        };
        assert_eq!(gpo_expected_version(&overview, "pos-1"), Some(3));
        assert_eq!(gpo_expected_version(&overview, "pos-2"), None);
        assert_eq!(gpo_expected_version(&overview, "pos-3"), None);
        assert_eq!(gpo_expected_version(&overview, "pos-4"), Some(5));
        assert_eq!(gpo_expected_version(&overview, "pos-5"), Some(4));
        assert_eq!(gpo_expected_version(&overview, "pos-9"), None);
        let mut duplicate = overview.clone();
        duplicate.rules.push(rule("rule-6", "pos-1", 8, true, "pos-1"));
        assert_eq!(gpo_expected_version(&duplicate, "pos-1"), None);
    }

    #[test]
    fn http_gpo_denied_maps_through_map_status() {
        let rec = Rec::new(
            403,
            r#"{"error":{"code":"GPO_READ_REQUIRED","message":"No access"}}"#,
        );
        assert_eq!(
            run(port(rec).list_gpo()),
            Err(ItError::Denied("No access".to_owned()))
        );
    }
}
