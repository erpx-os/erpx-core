use std::collections::BTreeSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use dioxus::prelude::*;
use erpx_client::wire::{command_key, escape, valid_command_key};
use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

use crate::approvals::{
    CSS, MAX_SAFE, bool_of, ctx_headers, ctx_stamp, data_of, fail_block, head, ident, map_status,
    num_of, opt_text_of, stale_text, text_of,
};
use crate::port::{ItError, format_millis, people_text_ok};

const SIGN_IN_TEXT: &str = "Sign-in required — your session has expired, or this area is not open to your access. Sign in again, then try again. The directory also requires the iam.read permission in your authorized scope.";
const STALE_TEXT: &str =
    "Your work context changed while loading. Reload, then review the directory again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirConnection {
    pub id: String,
    pub name: String,
    pub provider: String,
    pub version: i64,
    pub write_enabled: bool,
    pub tested_version: Option<i64>,
    pub inventory_objects: Option<usize>,
    pub mappings: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirJob {
    pub id: String,
    pub connection_id: String,
    pub status: String,
    pub version: i64,
    pub created_at: i64,
    pub last_error: Option<String>,
    pub review_id: Option<String>,
    pub approval_mode: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirCase {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub effective_at: i64,
    pub account_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectoryData {
    pub connections: Vec<DirConnection>,
    pub jobs: Vec<DirJob>,
    pub cases: Vec<DirCase>,
    pub can_apply: bool,
    pub can_manage: bool,
    pub can_review: bool,
}

impl DirectoryData {
    pub fn is_empty(&self) -> bool {
        self.connections.is_empty() && self.jobs.is_empty() && self.cases.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirReceipt {
    pub id: String,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirRefresh {
    pub count: usize,
    pub provider_version: String,
}

pub const DIR_ACTION_KINDS: [&str; 6] = [
    "account.create",
    "account.disable",
    "account.enable",
    "group.create",
    "group.members",
    "ou.create",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirCompany {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirPreview {
    pub token: String,
    pub objects: Vec<String>,
    pub companies: Vec<DirCompany>,
    pub people: Vec<String>,
    pub computers: Vec<String>,
    pub positions: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirSubmit {
    pub id: String,
    pub review_id: Option<String>,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirChange {
    pub connection_id: String,
    pub expected_version: i64,
    pub action: Value,
    pub reason: String,
    pub affected_company_ids: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DirDraft {
    pub connection_id: String,
    pub kind: String,
    pub object_id: String,
    pub parent_id: String,
    pub case_id: Option<String>,
    pub username: String,
    pub first_name: String,
    pub last_name: String,
    pub name: String,
    pub member_ids: Vec<String>,
    pub member_action: String,
    pub reason: String,
}

pub type DirFut<'a, T> = Pin<Box<dyn Future<Output = Result<T, ItError>> + Send + 'a>>;

pub trait DirectoryPort: Send + Sync {
    fn list_directory<'a>(&'a self) -> DirFut<'a, DirectoryData>;
    fn retry_job<'a>(&'a self, job: &'a DirJob, key: &'a str) -> DirFut<'a, DirReceipt> {
        let _ = (job, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "directory work actions are not available on this access path".to_owned(),
            ))
        })
    }
    fn cancel_job<'a>(&'a self, job: &'a DirJob, key: &'a str) -> DirFut<'a, DirReceipt> {
        let _ = (job, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "directory work actions are not available on this access path".to_owned(),
            ))
        })
    }
    fn refresh_connection<'a>(
        &'a self,
        connection: &'a DirConnection,
        key: &'a str,
    ) -> DirFut<'a, DirRefresh> {
        let _ = (connection, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "directory work actions are not available on this access path".to_owned(),
            ))
        })
    }
    fn configure_connection<'a>(
        &'a self,
        connection: &'a DirConnection,
        write_enabled: bool,
        key: &'a str,
    ) -> DirFut<'a, bool> {
        let _ = (connection, write_enabled, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "directory work actions are not available on this access path".to_owned(),
            ))
        })
    }
    fn preview_change<'a>(&'a self, change: &'a DirChange) -> DirFut<'a, DirPreview> {
        let _ = change;
        Box::pin(async {
            Err(ItError::Invalid(
                "directory work actions are not available on this access path".to_owned(),
            ))
        })
    }
    fn submit_change<'a>(
        &'a self,
        change: &'a DirChange,
        token: &'a str,
        direct: bool,
        key: &'a str,
    ) -> DirFut<'a, DirSubmit> {
        let _ = (change, token, direct, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "directory work actions are not available on this access path".to_owned(),
            ))
        })
    }
    fn apply_review<'a>(
        &'a self,
        job: &'a DirJob,
        decision: &'a str,
        key: &'a str,
    ) -> DirFut<'a, DirReceipt> {
        let _ = (job, decision, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "directory work actions are not available on this access path".to_owned(),
            ))
        })
    }
    fn scope_stamp(&self) -> String {
        String::new()
    }
}

pub struct HttpDirectoryPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
}

impl<T: Transport> HttpDirectoryPort<T> {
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
            "{}/api/v1/holdings/{}/iam/directory-operations",
            self.base,
            escape(&self.slug)
        )
    }

    fn url_for(&self, suffix: &str) -> String {
        format!("{}{suffix}", self.url())
    }

    fn post(&self, suffix: &str, body: &str, key: &str) -> Result<TransportResponse, ItError> {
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
        let reply = self
            .transport
            .post(&self.url_for(suffix), &headers, body)
            .map_err(ItError::Uncertain)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }
}

impl<T: Transport + Send + Sync> DirectoryPort for HttpDirectoryPort<T> {
    fn list_directory<'a>(&'a self) -> DirFut<'a, DirectoryData> {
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
            parse_directory(&reply.body)
        })
    }

    fn retry_job<'a>(&'a self, job: &'a DirJob, key: &'a str) -> DirFut<'a, DirReceipt> {
        Box::pin(async move {
            check_job(job)?;
            check_key(key)?;
            let body =
                serde_json::json!({ "id": job.id, "expectedVersion": job.version }).to_string();
            let reply = self.post("/retry", &body, key)?;
            parse_job_receipt(&reply.body, &job.id, "queued", "retry")
        })
    }

    fn cancel_job<'a>(&'a self, job: &'a DirJob, key: &'a str) -> DirFut<'a, DirReceipt> {
        Box::pin(async move {
            check_job(job)?;
            check_key(key)?;
            let body =
                serde_json::json!({ "id": job.id, "expectedVersion": job.version }).to_string();
            let reply = self.post("/cancel", &body, key)?;
            parse_job_receipt(&reply.body, &job.id, "cancelled", "cancel")
        })
    }

    fn refresh_connection<'a>(
        &'a self,
        connection: &'a DirConnection,
        key: &'a str,
    ) -> DirFut<'a, DirRefresh> {
        Box::pin(async move {
            if !ident(&connection.id) {
                return Err(ItError::Invalid("connection id is invalid".into()));
            }
            check_version(connection.version)?;
            check_key(key)?;
            let body = serde_json::json!({
                "connectionId": connection.id,
                "expectedVersion": connection.version,
            })
            .to_string();
            let reply = self.post("/refresh", &body, key)?;
            parse_refresh(&reply.body)
        })
    }

    fn configure_connection<'a>(
        &'a self,
        connection: &'a DirConnection,
        write_enabled: bool,
        key: &'a str,
    ) -> DirFut<'a, bool> {
        Box::pin(async move {
            if !ident(&connection.id) {
                return Err(ItError::Invalid("connection id is invalid".into()));
            }
            check_version(connection.version)?;
            if connection.tested_version != Some(connection.version)
                || connection.inventory_objects.is_none()
            {
                return Err(ItError::Invalid(
                    "directory connection is not tested; refresh it before configuring write-back"
                        .into(),
                ));
            }
            check_key(key)?;
            let body = serde_json::json!({
                "connectionId": connection.id,
                "expectedVersion": connection.version,
                "writeEnabled": write_enabled,
            })
            .to_string();
            let reply = self.post("/configure", &body, key)?;
            parse_write_enabled(&reply.body, write_enabled)
        })
    }

    fn preview_change<'a>(&'a self, change: &'a DirChange) -> DirFut<'a, DirPreview> {
        Box::pin(async move {
            check_change(change)?;
            let body = change_body(change, None);
            let reply = self.post("/preview", &body, &dir_preview_key(change))?;
            parse_preview(&reply.body)
        })
    }

    fn submit_change<'a>(
        &'a self,
        change: &'a DirChange,
        token: &'a str,
        direct: bool,
        key: &'a str,
    ) -> DirFut<'a, DirSubmit> {
        Box::pin(async move {
            check_change(change)?;
            check_token(token)?;
            check_key(key)?;
            let body = change_body(change, Some(token));
            let reply = self.post(if direct { "/apply" } else { "/submit" }, &body, key)?;
            parse_submit_receipt(&reply.body, direct)
        })
    }

    fn apply_review<'a>(
        &'a self,
        job: &'a DirJob,
        decision: &'a str,
        key: &'a str,
    ) -> DirFut<'a, DirReceipt> {
        Box::pin(async move {
            check_job(job)?;
            if !matches!(decision, "approve" | "reject") {
                return Err(ItError::Invalid("review decision is invalid".into()));
            }
            check_key(key)?;
            let body = serde_json::json!({
                "operationId": job.id,
                "decision": decision,
                "expectedVersion": job.version,
            })
            .to_string();
            let reply = self.post("/reviews/apply", &body, key)?;
            let status = if decision == "approve" { "queued" } else { "rejected" };
            parse_job_receipt(&reply.body, &job.id, status, "review")
        })
    }

    fn scope_stamp(&self) -> String {
        HttpDirectoryPort::scope_stamp(self)
    }
}

fn bad() -> ItError {
    ItError::Unavailable("invalid directory data".into())
}

fn arr_of<'a>(row: &'a Value, key: &str, max: usize) -> Option<&'a Vec<Value>> {
    let values = row.get(key)?.as_array()?;
    if values.len() > max {
        return None;
    }
    Some(values)
}

fn inventory_objects(row: &Value) -> Option<Option<usize>> {
    match row.get("inventory") {
        None | Some(Value::Null) => Some(None),
        Some(inventory) => {
            let objects = arr_of(inventory, "objects", 10_000)?;
            let mut seen = BTreeSet::new();
            for object in objects {
                let id = text_of(object, "id", 512)?;
                text_of(object, "dn", 2048)?;
                text_of(object, "version", 512)?;
                if !seen.insert(id) {
                    return None;
                }
            }
            Some(Some(objects.len()))
        }
    }
}

fn connection_of(row: &Value) -> Option<DirConnection> {
    let tested_version = match row.get("testedVersion") {
        None | Some(Value::Null) => None,
        Some(_) => Some(num_of(row, "testedVersion", 0)?),
    };
    Some(DirConnection {
        id: text_of(row, "id", 200)?,
        name: text_of(row, "name", 512)?,
        provider: text_of(row, "provider", 64)?,
        version: num_of(row, "version", 0)?,
        write_enabled: bool_of(row, "writeEnabled")?,
        tested_version,
        inventory_objects: inventory_objects(row)?,
        mappings: arr_of(row, "mappings", 1000)?.len(),
    })
}

fn job_of(row: &Value) -> Option<DirJob> {
    Some(DirJob {
        id: text_of(row, "id", 200)?,
        connection_id: text_of(row, "connection_id", 200)?,
        status: text_of(row, "status", 64)?,
        version: num_of(row, "version", 0)?,
        created_at: num_of(row, "created_at", 0)?,
        last_error: opt_text_of(row, "last_error", 2000)?,
        review_id: opt_text_of(row, "review_id", 200)?,
        approval_mode: opt_text_of(row, "approval_mode", 64)?,
    })
}

fn case_of(row: &Value) -> Option<DirCase> {
    let mut account_ids = Vec::new();
    for value in arr_of(row, "accountIds", 1000)? {
        let id = value.as_str()?;
        if id.is_empty() || id.len() > 200 || id.chars().any(char::is_control) {
            return None;
        }
        account_ids.push(id.to_owned());
    }
    Some(DirCase {
        id: text_of(row, "id", 200)?,
        name: text_of(row, "name", 512)?,
        kind: text_of(row, "kind", 64)?,
        effective_at: num_of(row, "effectiveAt", 0)?,
        account_ids,
    })
}

pub fn parse_directory(body: &str) -> Result<DirectoryData, ItError> {
    let data = data_of(body)?;
    let mut connections = Vec::new();
    let mut seen_connections = BTreeSet::new();
    for row in arr_of(&data, "connections", 1000).ok_or_else(bad)? {
        let connection = connection_of(row).ok_or_else(bad)?;
        if !seen_connections.insert(connection.id.clone()) {
            return Err(bad());
        }
        connections.push(connection);
    }
    let mut jobs = Vec::new();
    let mut seen_jobs = BTreeSet::new();
    for row in arr_of(&data, "jobs", 200).ok_or_else(bad)? {
        let job = job_of(row).ok_or_else(bad)?;
        if !seen_jobs.insert(job.id.clone()) {
            return Err(bad());
        }
        jobs.push(job);
    }
    let mut cases = Vec::new();
    let mut seen_cases = BTreeSet::new();
    for row in arr_of(&data, "cases", 200).ok_or_else(bad)? {
        let case = case_of(row).ok_or_else(bad)?;
        if !seen_cases.insert(case.id.clone()) {
            return Err(bad());
        }
        cases.push(case);
    }
    Ok(DirectoryData {
        connections,
        jobs,
        cases,
        can_apply: bool_of(&data, "canApply").ok_or_else(bad)?,
        can_manage: bool_of(&data, "canManage").ok_or_else(bad)?,
        can_review: bool_of(&data, "canReview").ok_or_else(bad)?,
    })
}

fn check_version(version: i64) -> Result<(), ItError> {
    if !(1..=MAX_SAFE).contains(&version) {
        return Err(ItError::Invalid(
            "directory version is out of range; reload the directory".into(),
        ));
    }
    Ok(())
}

fn check_job(job: &DirJob) -> Result<(), ItError> {
    if !ident(&job.id) {
        return Err(ItError::Invalid("directory job id is invalid".into()));
    }
    check_version(job.version)
}

fn check_key(key: &str) -> Result<(), ItError> {
    if !valid_command_key(key) {
        return Err(ItError::Invalid("idempotency key is invalid".into()));
    }
    Ok(())
}

pub fn dir_retry_key(job: &DirJob) -> String {
    let version = job.version.to_string();
    command_key("it-directory-retry", &[&job.id, &version])
}

pub fn dir_cancel_key(job: &DirJob) -> String {
    let version = job.version.to_string();
    command_key("it-directory-cancel", &[&job.id, &version])
}

pub fn dir_refresh_key(connection: &DirConnection) -> String {
    let version = connection.version.to_string();
    command_key("it-directory-refresh", &[&connection.id, &version])
}

pub fn dir_can_retry(data: &DirectoryData, job: &DirJob) -> bool {
    data.can_apply
        && job.version >= 1
        && job.approval_mode.as_deref() == Some("direct")
        && (job.status == "retry"
            || (job.status == "blocked" && job.last_error.as_deref() == Some("FRESH_MFA_REQUIRED")))
}

pub fn dir_can_cancel(data: &DirectoryData, job: &DirJob) -> bool {
    data.can_manage
        && job.version >= 1
        && matches!(job.status.as_str(), "pending_review" | "queued" | "blocked")
}

pub fn dir_can_refresh(data: &DirectoryData, connection: &DirConnection) -> bool {
    data.can_manage && connection.version >= 1
}

pub fn dir_can_configure(data: &DirectoryData, connection: &DirConnection) -> bool {
    data.can_manage
        && connection.version >= 1
        && connection.tested_version == Some(connection.version)
        && connection.inventory_objects.is_some()
}

pub fn dir_can_review(data: &DirectoryData, job: &DirJob) -> bool {
    data.can_review && data.can_manage && job.version >= 1 && job.status == "pending_review"
}

pub fn dir_action_label(kind: &str) -> &'static str {
    match kind {
        "account.create" => "Create account",
        "account.disable" => "Disable account",
        "account.enable" => "Enable account",
        "group.create" => "Create group",
        "group.members" => "Change group members",
        "ou.create" => "Create OU",
        _ => "Directory change",
    }
}

fn id500(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 500 && !value.chars().any(char::is_control)
}

fn username_ok(value: &str) -> bool {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphabetic() => {}
        _ => return false,
    }
    (2..=64).contains(&value.chars().count())
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

fn object_name_ok(value: &str) -> bool {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphanumeric() => {}
        _ => return false,
    }
    (2..=100).contains(&value.chars().count())
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '.' | '_' | '-'))
}

fn text500(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || value.chars().count() > 500 {
        return None;
    }
    Some(trimmed.to_owned())
}

fn find_case<'a>(data: &'a DirectoryData, id: &str) -> Option<&'a DirCase> {
    data.cases.iter().find(|item| item.id == id)
}

pub fn new_dir_change(data: &DirectoryData, draft: &DirDraft) -> Option<DirChange> {
    if !data.can_manage {
        return None;
    }
    let connection = data
        .connections
        .iter()
        .find(|item| item.id == draft.connection_id)?;
    if !(1..=MAX_SAFE).contains(&connection.version)
        || connection.tested_version != Some(connection.version)
        || connection.inventory_objects.is_none()
    {
        return None;
    }
    let reason = draft.reason.trim().to_owned();
    if !people_text_ok(&reason, 3, 1000) {
        return None;
    }
    let action = match draft.kind.as_str() {
        "account.create" => {
            if !username_ok(&draft.username) {
                return None;
            }
            let first_name = text500(&draft.first_name)?;
            let last_name = text500(&draft.last_name)?;
            if !id500(&draft.parent_id) {
                return None;
            }
            serde_json::json!({
                "kind": "account.create",
                "username": draft.username,
                "firstName": first_name,
                "lastName": last_name,
                "parentId": draft.parent_id,
            })
        }
        "account.disable" => {
            if !id500(&draft.object_id) {
                return None;
            }
            let mut action = serde_json::json!({
                "kind": "account.disable",
                "objectId": draft.object_id,
            });
            if let Some(case_id) = draft.case_id.as_deref().filter(|v| !v.is_empty()) {
                if !id500(case_id) || find_case(data, case_id).is_none() {
                    return None;
                }
                action["caseId"] = Value::String(case_id.to_owned());
            }
            action
        }
        "account.enable" => {
            let case_id = draft.case_id.as_deref().filter(|v| !v.is_empty())?;
            if !id500(&draft.object_id) || !id500(case_id) || find_case(data, case_id).is_none() {
                return None;
            }
            serde_json::json!({
                "kind": "account.enable",
                "objectId": draft.object_id,
                "caseId": case_id,
            })
        }
        "group.create" | "ou.create" => {
            if !object_name_ok(&draft.name) || !id500(&draft.parent_id) {
                return None;
            }
            serde_json::json!({
                "kind": draft.kind,
                "name": draft.name,
                "parentId": draft.parent_id,
            })
        }
        "group.members" => {
            if !id500(&draft.object_id)
                || !matches!(draft.member_action.as_str(), "add" | "remove")
            {
                return None;
            }
            let mut member_ids: Vec<String> = Vec::new();
            for id in &draft.member_ids {
                if !id500(id) {
                    return None;
                }
                if !member_ids.contains(id) {
                    member_ids.push(id.clone());
                }
            }
            if member_ids.is_empty() || member_ids.len() > 100 {
                return None;
            }
            serde_json::json!({
                "kind": "group.members",
                "objectId": draft.object_id,
                "memberIds": member_ids,
                "action": draft.member_action,
            })
        }
        _ => return None,
    };
    Some(DirChange {
        connection_id: connection.id.clone(),
        expected_version: connection.version,
        action,
        reason,
        affected_company_ids: Vec::new(),
    })
}

pub fn dir_change_kind(change: &DirChange) -> &str {
    change.action.get("kind").and_then(Value::as_str).unwrap_or("")
}

pub fn dir_ack_change(
    change: &DirChange,
    preview: &DirPreview,
    acked: &[String],
) -> Option<DirChange> {
    let mut next = change.clone();
    if dir_change_kind(change) == "account.disable" {
        let mut ids: Vec<String> = Vec::new();
        for id in acked {
            if !id500(id) {
                return None;
            }
            if !ids.contains(id) {
                ids.push(id.clone());
            }
        }
        if ids.len() > 100
            || preview.companies.iter().any(|c| !ids.contains(&c.id))
        {
            return None;
        }
        next.affected_company_ids = ids;
    } else {
        next.affected_company_ids = Vec::new();
    }
    Some(next)
}

fn change_key_parts(change: &DirChange) -> Vec<String> {
    let mut parts = vec![
        change.connection_id.clone(),
        change.expected_version.to_string(),
        change.action.to_string(),
        change.reason.clone(),
    ];
    parts.extend(change.affected_company_ids.iter().cloned());
    parts
}

pub fn dir_preview_key(change: &DirChange) -> String {
    let parts = change_key_parts(change);
    let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
    command_key("it-directory-preview", &refs)
}

pub fn dir_submit_key(change: &DirChange, direct: bool) -> String {
    let namespace = if direct {
        "it-directory-apply"
    } else {
        "it-directory-propose"
    };
    let parts = change_key_parts(change);
    let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
    command_key(namespace, &refs)
}

pub fn dir_configure_key(connection: &DirConnection, write_enabled: bool) -> String {
    let version = connection.version.to_string();
    let enabled = if write_enabled { "on" } else { "off" };
    command_key(
        "it-directory-configure",
        &[&connection.id, &version, enabled],
    )
}

pub fn dir_review_key(job: &DirJob, decision: &str) -> String {
    let version = job.version.to_string();
    command_key("it-directory-review", &[&job.id, &version, decision])
}

fn uncertain(action: &str) -> ItError {
    ItError::Uncertain(format!(
        "{action} result could not be read; reload the directory before trying again"
    ))
}

pub fn parse_job_receipt(
    body: &str,
    id: &str,
    status: &str,
    action: &str,
) -> Result<DirReceipt, ItError> {
    let data = data_of(body).map_err(|_| uncertain(action))?;
    let got_id = text_of(&data, "id", 200);
    let got_status = data.get("status").and_then(Value::as_str);
    if got_id.as_deref() != Some(id) || got_status != Some(status) {
        return Err(uncertain(action));
    }
    Ok(DirReceipt {
        id: got_id.expect("checked id"),
        status: status.to_owned(),
    })
}

pub fn parse_refresh(body: &str) -> Result<DirRefresh, ItError> {
    let data = data_of(body).map_err(|_| uncertain("refresh"))?;
    let count = num_of(&data, "count", 0).ok_or_else(|| uncertain("refresh"))?;
    let provider_version =
        text_of(&data, "providerVersion", 512).ok_or_else(|| uncertain("refresh"))?;
    let count = usize::try_from(count).map_err(|_| uncertain("refresh"))?;
    Ok(DirRefresh {
        count,
        provider_version,
    })
}

fn preview_bad() -> ItError {
    ItError::Unavailable("invalid directory preview".into())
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

pub fn parse_preview(body: &str) -> Result<DirPreview, ItError> {
    let data = data_of(body)?;
    let token = text_of(&data, "token", 512).ok_or_else(preview_bad)?;
    let objects = str_arr(&data, "objects", 1000).ok_or_else(preview_bad)?;
    let mut companies = Vec::new();
    let mut seen = BTreeSet::new();
    for row in arr_of(&data, "companies", 1000).ok_or_else(preview_bad)? {
        let id = text_of(row, "id", 512).ok_or_else(preview_bad)?;
        if !seen.insert(id.clone()) {
            return Err(preview_bad());
        }
        let name = text_of(row, "name", 512).unwrap_or_else(|| id.clone());
        companies.push(DirCompany { id, name });
    }
    Ok(DirPreview {
        token,
        objects,
        companies,
        people: str_arr(&data, "people", 1000).ok_or_else(preview_bad)?,
        computers: str_arr(&data, "computers", 1000).ok_or_else(preview_bad)?,
        positions: str_arr(&data, "positions", 1000).ok_or_else(preview_bad)?,
        warnings: str_arr(&data, "warnings", 100).ok_or_else(preview_bad)?,
    })
}

fn submit_uncertain(action: &str) -> ItError {
    ItError::Uncertain(format!(
        "{action} result could not be read; reload the directory before trying again"
    ))
}

pub fn parse_submit_receipt(body: &str, direct: bool) -> Result<DirSubmit, ItError> {
    let action = if direct { "apply" } else { "submit" };
    let data = data_of(body).map_err(|_| submit_uncertain(action))?;
    let id = text_of(&data, "id", 200).ok_or_else(|| submit_uncertain(action))?;
    let status = data.get("status").and_then(Value::as_str).unwrap_or("");
    let expected = if direct { "queued" } else { "pending_review" };
    if status != expected {
        return Err(submit_uncertain(action));
    }
    let review_id = match data.get("reviewId") {
        None | Some(Value::Null) => None,
        Some(_) => Some(
            text_of(&data, "reviewId", 200).ok_or_else(|| submit_uncertain(action))?,
        ),
    };
    if direct && review_id.is_some() || !direct && review_id.is_none() {
        return Err(submit_uncertain(action));
    }
    Ok(DirSubmit {
        id,
        review_id,
        status: status.to_owned(),
    })
}

pub fn parse_write_enabled(body: &str, expected: bool) -> Result<bool, ItError> {
    let data = data_of(body).map_err(|_| uncertain("configure"))?;
    match bool_of(&data, "writeEnabled") {
        Some(value) if value == expected => Ok(value),
        _ => Err(uncertain("configure")),
    }
}

fn check_token(token: &str) -> Result<(), ItError> {
    if token.is_empty() || token.chars().count() > 512 || token.chars().any(char::is_control) {
        return Err(ItError::Invalid("preview token is invalid".into()));
    }
    Ok(())
}

fn act_str<'a>(action: &'a Value, key: &str) -> Option<&'a str> {
    action.get(key).and_then(Value::as_str)
}

fn check_change(change: &DirChange) -> Result<(), ItError> {
    let invalid = |text: &str| ItError::Invalid(text.to_owned());
    if !id500(&change.connection_id) {
        return Err(invalid("connection id is invalid"));
    }
    if !(1..=MAX_SAFE).contains(&change.expected_version) {
        return Err(invalid(
            "directory version is out of range; reload the directory",
        ));
    }
    if !people_text_ok(change.reason.trim(), 3, 1000) {
        return Err(invalid("directory reason needs 3 to 1,000 characters"));
    }
    if change.affected_company_ids.len() > 100
        || change.affected_company_ids.iter().any(|id| !id500(id))
    {
        return Err(invalid("affected companies are invalid"));
    }
    let action = &change.action;
    match dir_change_kind(change) {
        "account.create" => {
            let username = act_str(action, "username").unwrap_or("");
            if !username_ok(username)
                || text500(act_str(action, "firstName").unwrap_or("")).is_none()
                || text500(act_str(action, "lastName").unwrap_or("")).is_none()
                || !id500(act_str(action, "parentId").unwrap_or(""))
            {
                return Err(invalid("account create fields are invalid"));
            }
        }
        "account.disable" => {
            if !id500(act_str(action, "objectId").unwrap_or("")) {
                return Err(invalid("account object is invalid"));
            }
            match action.get("caseId") {
                None | Some(Value::Null) => {}
                Some(value) if value.as_str().is_some_and(id500) => {}
                _ => return Err(invalid("lifecycle case is invalid")),
            }
        }
        "account.enable" => {
            if !id500(act_str(action, "objectId").unwrap_or(""))
                || !id500(act_str(action, "caseId").unwrap_or(""))
            {
                return Err(invalid("account enable fields are invalid"));
            }
        }
        "group.create" | "ou.create" => {
            if !object_name_ok(act_str(action, "name").unwrap_or(""))
                || !id500(act_str(action, "parentId").unwrap_or(""))
            {
                return Err(invalid("directory object fields are invalid"));
            }
        }
        "group.members" => {
            let members = action.get("memberIds").and_then(Value::as_array);
            let ok = id500(act_str(action, "objectId").unwrap_or(""))
                && matches!(act_str(action, "action"), Some("add") | Some("remove"))
                && members.is_some_and(|items| {
                    !items.is_empty()
                        && items.len() <= 100
                        && items
                            .iter()
                            .all(|item| item.as_str().is_some_and(id500))
                });
            if !ok {
                return Err(invalid("group member fields are invalid"));
            }
        }
        _ => return Err(invalid("directory action is invalid")),
    }
    Ok(())
}

fn change_body(change: &DirChange, token: Option<&str>) -> String {
    let mut body = serde_json::json!({
        "connectionId": change.connection_id,
        "expectedVersion": change.expected_version,
        "action": change.action,
        "reason": change.reason,
        "affectedCompanyIds": change.affected_company_ids,
    });
    if let Some(token) = token {
        body["previewToken"] = Value::String(token.to_owned());
    }
    body.to_string()
}

pub fn directory_grant(data: Option<&Result<DirectoryData, ItError>>) -> crate::screens::Grant {
    match data {
        None => crate::screens::Grant::Pending,
        Some(Ok(_)) => crate::screens::Grant::Granted,
        Some(Err(ItError::Unauthorized | ItError::NotFound)) => crate::screens::Grant::Denied,
        Some(Err(_)) => crate::screens::Grant::Unknown,
    }
}

fn stale() -> ItError {
    stale_text(STALE_TEXT)
}

#[derive(Clone, PartialEq)]
enum DirAttempt {
    Retry(DirJob, String),
    Cancel(DirJob, String),
    Refresh(DirConnection, String),
    Configure(DirConnection, bool, String),
    Preview(DirChange, String),
    Submit(DirChange, String, String, bool),
    Review(DirJob, String, String),
}

impl DirAttempt {
    fn key(&self) -> &str {
        match self {
            DirAttempt::Retry(_, key)
            | DirAttempt::Cancel(_, key)
            | DirAttempt::Refresh(_, key)
            | DirAttempt::Configure(.., key) => key,
            DirAttempt::Preview(_, key) => key,
            DirAttempt::Submit(_, _, key, _) => key,
            DirAttempt::Review(_, _, key) => key,
        }
    }
}

#[derive(Clone, PartialEq)]
enum DirOutcome {
    Notice(String),
    Preview(DirChange, DirPreview),
}

#[allow(non_snake_case)]
pub fn DirectoryList(port: Arc<dyn DirectoryPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = p.scope_stamp();
            let outcome = p.list_directory().await;
            if stamp != p.scope_stamp() {
                Err(stale())
            } else {
                outcome
            }
        }
    });
    let got_list = list.read();
    let data: Option<DirectoryData> = (*got_list).as_ref().and_then(|r| r.as_ref().ok()).cloned();
    let list_error = (*got_list).as_ref().and_then(|r| r.as_ref().err()).cloned();
    let waiting = (*got_list).is_none();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let attempt = use_signal(|| None::<DirAttempt>);
    let notice = use_signal(|| None::<String>);
    let failed = use_signal(|| None::<ItError>);
    let held = use_signal(|| None::<(DirChange, DirPreview)>);
    let write_port = port.clone();
    let trans = use_resource(move || {
        let p = write_port.clone();
        async move {
            let current = attempt.read().clone();
            match current {
                Some(DirAttempt::Retry(job, key)) => Some((
                    key.clone(),
                    p.retry_job(&job, &key)
                        .await
                        .map(|receipt| {
                            DirOutcome::Notice(format!(
                                "Directory job {} is {} again.",
                                receipt.id, receipt.status
                            ))
                        }),
                )),
                Some(DirAttempt::Cancel(job, key)) => Some((
                    key.clone(),
                    p.cancel_job(&job, &key)
                        .await
                        .map(|receipt| {
                            DirOutcome::Notice(format!(
                                "Directory job {} is now {}.",
                                receipt.id, receipt.status
                            ))
                        }),
                )),
                Some(DirAttempt::Refresh(connection, key)) => Some((
                    key.clone(),
                    p.refresh_connection(&connection, &key)
                        .await
                        .map(|done| {
                            DirOutcome::Notice(format!(
                                "Refreshed {}: {} objects ({})",
                                connection.id, done.count, done.provider_version
                            ))
                        }),
                )),
                Some(DirAttempt::Configure(connection, enabled, key)) => Some((
                    key.clone(),
                    p.configure_connection(&connection, enabled, &key)
                        .await
                        .map(|on| {
                            DirOutcome::Notice(format!(
                                "Write-back {} for {}{}.",
                                if on { "enabled" } else { "disabled" },
                                connection.name,
                                if on {
                                    " Connections can now receive submitted changes."
                                } else {
                                    " Submitted changes are refused until write-back is enabled again."
                                }
                            ))
                        }),
                )),
                Some(DirAttempt::Preview(change, key)) => Some((
                    key.clone(),
                    p.preview_change(&change)
                        .await
                        .map(|preview| DirOutcome::Preview(change.clone(), preview)),
                )),
                Some(DirAttempt::Submit(change, token, key, direct)) => Some((
                    key.clone(),
                    p.submit_change(&change, &token, direct, &key)
                        .await
                        .map(|done| {
                            DirOutcome::Notice(if direct {
                                format!(
                                    "Directory change {} is queued. Fresh MFA was verified for this submission.",
                                    done.id
                                )
                            } else {
                                format!(
                                    "Directory change {} is pending review ({}).",
                                    done.id,
                                    done.review_id.as_deref().unwrap_or("review")
                                )
                            })
                        }),
                )),
                Some(DirAttempt::Review(job, decision, key)) => Some((
                    key.clone(),
                    p.apply_review(&job, &decision, &key)
                        .await
                        .map(|receipt| {
                            DirOutcome::Notice(format!(
                                "Directory job {} is now {}.",
                                receipt.id, receipt.status
                            ))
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
        if came_key != current.key() {
            return;
        }
        let mut a = attempt;
        a.set(None);
        match result {
            Ok(DirOutcome::Notice(text)) => {
                let mut h = held;
                h.set(None);
                let mut m = notice;
                m.set(Some(text));
                let mut r = list;
                r.restart();
            }
            Ok(DirOutcome::Preview(change, preview)) => {
                let mut h = held;
                h.set(Some((change, preview)));
                let mut m = notice;
                m.set(None);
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
    let conn_id = use_signal(String::new);
    let kind = use_signal(|| "account.disable".to_owned());
    let object_id = use_signal(String::new);
    let parent_id = use_signal(String::new);
    let case_id = use_signal(String::new);
    let username = use_signal(String::new);
    let first_name = use_signal(String::new);
    let last_name = use_signal(String::new);
    let new_name = use_signal(String::new);
    let members = use_signal(String::new);
    let member_action = use_signal(|| "add".to_owned());
    let reason = use_signal(String::new);
    let acked = use_signal(Vec::<String>::new);
    let touch = Callback::new(move |_: ()| {
        let mut a = attempt;
        a.set(None);
        let mut f = failed;
        f.set(None);
        let mut m = notice;
        m.set(None);
        let mut h = held;
        h.set(None);
        let mut k = acked;
        k.set(Vec::new());
    });
    let draft = DirDraft {
        connection_id: conn_id.read().clone(),
        kind: kind.read().clone(),
        object_id: object_id.read().clone(),
        parent_id: parent_id.read().clone(),
        case_id: {
            let text = case_id.read().clone();
            if text.is_empty() { None } else { Some(text) }
        },
        username: username.read().clone(),
        first_name: first_name.read().clone(),
        last_name: last_name.read().clone(),
        name: new_name.read().clone(),
        member_ids: members
            .read()
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(ToOwned::to_owned)
            .collect(),
        member_action: member_action.read().clone(),
        reason: reason.read().clone(),
    };
    let built_now = data.as_ref().and_then(|page| new_dir_change(page, &draft));
    let held_now = held.read().clone();
    let acked_now = acked.read().clone();
    let manage_text = match &data {
        Some(page) if page.can_manage => "available",
        _ => "unavailable",
    };
    let review_text = match &data {
        Some(page) if page.can_review => "available",
        _ => "unavailable",
    };
    rsx! {
        div { class: "it-root",
            style { "{CSS}" }
            {head("Directory", &format!("IT · {holding_slug}"))}
            p { class: "it-muted",
                "Directory connections, recent directory work and lifecycle cases in your Company scope. Reading needs iam.read; refresh, cancel, configure, preview and propose need iam.directory.manage, direct apply and retry need iam.directory.apply, and review decisions need iam.review with iam.directory.manage. Configure, propose, apply and retry also need fresh MFA."
            }
            if let Some(notice_text) = &notice_now {
                p { class: "it-muted", role: "status", "{notice_text}" }
            }
            if let Some(error) = &failed_now {
                {fail_block(error, check_write, SIGN_IN_TEXT, "That directory record was not found.")}
            }
            if let Some(page) = &data {
                div { class: "it-tiles",
                    div { class: "it-tile",
                        span { class: "it-tile-label", "Connections" }
                        span { class: "it-tile-value", "{page.connections.len()}" }
                        span { class: "it-tile-caption", "{page.jobs.len()} directory jobs" }
                    }
                    div { class: "it-tile",
                        span { class: "it-tile-label", "Lifecycle cases" }
                        span { class: "it-tile-value", "{page.cases.len()}" }
                        span { class: "it-tile-caption",
                            if page.can_apply { "Apply available" } else { "Apply unavailable" }
                        }
                    }
                }
                p { class: "it-muted",
                    "Manage: {manage_text} · Review: {review_text}"
                }
            }
            section { class: "it-card", aria_label: "Directory connections",
                h2 { class: "it-h2", "Directory connections" }
                if waiting {
                    p { class: "it-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list, SIGN_IN_TEXT, "That directory record was not found.")}
                }
                if let Some(page) = &data {
                    if page.connections.is_empty() {
                        div { class: "it-empty",
                            p { class: "it-empty-title", "No directory connections" }
                            p { class: "it-muted", "No directory connections are visible in your scope." }
                        }
                    }
                    div { class: "it-rows",
                        for connection in page.connections.clone() {
                            {
                                let item = connection.clone();
                                let can_refresh = dir_can_refresh(page, &item);
                                let refresh_attempt = attempt;
                                let refresh_notice = notice;
                                let refresh_failed = failed;
                                let configure_item = item.clone();
                                let write_on = item.write_enabled;
                                let can_configure = dir_can_configure(page, &item);
                                let configure_attempt = attempt;
                                let configure_notice = notice;
                                let configure_failed = failed;
                                rsx! {
                                    div { class: "it-row", key: "{item.id}",
                                        span {
                                            span { class: "it-row-title", "{item.name}" }
                                            span { class: "it-row-sub", "{item.provider} · version {item.version} · {item.mappings} mappings" }
                                        }
                                        span { class: "it-row-amount",
                                            match item.inventory_objects {
                                                Some(count) => format!("{count} objects"),
                                                None => "Not refreshed".to_owned(),
                                            }
                                        }
                                        if can_refresh {
                                            button {
                                                class: "it-btn it-btn-ghost",
                                                disabled: busy,
                                                onclick: move |_| {
                                                    let key = dir_refresh_key(&item);
                                                    let mut a = refresh_attempt;
                                                    a.set(Some(DirAttempt::Refresh(item.clone(), key)));
                                                    let mut m = refresh_notice;
                                                    m.set(None);
                                                    let mut f = refresh_failed;
                                                    f.set(None);
                                                },
                                                "Refresh"
                                            }
                                        }
                                        if can_configure {
                                            button {
                                                class: "it-btn it-btn-ghost",
                                                disabled: busy,
                                                onclick: move |_| {
                                                    let target = !configure_item.write_enabled;
                                                    let key = dir_configure_key(&configure_item, target);
                                                    let mut a = configure_attempt;
                                                    a.set(Some(DirAttempt::Configure(configure_item.clone(), target, key)));
                                                    let mut m = configure_notice;
                                                    m.set(None);
                                                    let mut f = configure_failed;
                                                    f.set(None);
                                                },
                                                if write_on { "Disable write-back" }
                                                if !write_on { "Enable write-back" }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let Some(page) = &data {
                section { class: "it-card", aria_label: "Propose or apply a directory change",
                    h2 { class: "it-h2", "Propose or apply a directory change" }
                    {change_form(page, conn_id, kind, object_id, parent_id, case_id, username, first_name, last_name, new_name, members, member_action, reason, acked, attempt, notice, failed, touch, busy, built_now.clone(), held_now.clone(), acked_now.clone())}
                }
            }
            if data.is_some() {
                section { class: "it-card", aria_label: "Directory work",
                    h2 { class: "it-h2", "Directory work" }
                    if page_empty(&data) {
                        div { class: "it-empty",
                            p { class: "it-empty-title", "No directory work yet" }
                            p { class: "it-muted", "No directory jobs or lifecycle cases are visible." }
                        }
                    }
                    match &data {
                        Some(page) => rsx! {
                            div { class: "it-rows",
                                for job in page.jobs.clone() {
                                    {
                                        let item = job.clone();
                                        let can_retry = dir_can_retry(page, &item);
                                        let can_cancel = dir_can_cancel(page, &item);
                                        let retry_item = item.clone();
                                        let retry_attempt = attempt;
                                        let retry_notice = notice;
                                        let retry_failed = failed;
                                        let cancel_item = item.clone();
                                        let cancel_attempt = attempt;
                                        let cancel_notice = notice;
                                        let cancel_failed = failed;
                                        let review_item = item.clone();
                                        let can_review_action = dir_can_review(page, &item);
                                        let review_attempt = attempt;
                                        let review_notice = notice;
                                        let review_failed = failed;
                                        let reject_item = item.clone();
                                        let reject_attempt = attempt;
                                        let reject_notice = notice;
                                        let reject_failed = failed;
                                        rsx! {
                                            div { class: "it-row", key: "{item.id}",
                                                span {
                                                    span { class: "it-row-title", "{item.status}" }
                                                    span { class: "it-row-sub", "Connection {item.connection_id} · version {item.version}" }
                                                }
                                                span { class: "it-row-amount", "{format_millis(item.created_at)}" }
                                                if can_retry {
                                                    button {
                                                        class: "it-btn it-btn-ghost",
                                                        disabled: busy,
                                                        onclick: move |_| {
                                                            let key = dir_retry_key(&retry_item);
                                                            let mut a = retry_attempt;
                                                            a.set(Some(DirAttempt::Retry(retry_item.clone(), key)));
                                                            let mut m = retry_notice;
                                                            m.set(None);
                                                            let mut f = retry_failed;
                                                            f.set(None);
                                                        },
                                                        "Retry"
                                                    }
                                                }
                                                if can_cancel {
                                                    button {
                                                        class: "it-btn it-btn-ghost",
                                                        disabled: busy,
                                                        onclick: move |_| {
                                                            let key = dir_cancel_key(&cancel_item);
                                                            let mut a = cancel_attempt;
                                                            a.set(Some(DirAttempt::Cancel(cancel_item.clone(), key)));
                                                            let mut m = cancel_notice;
                                                            m.set(None);
                                                            let mut f = cancel_failed;
                                                            f.set(None);
                                                        },
                                                        "Cancel"
                                                    }
                                                }
                                                if can_review_action {
                                                    button {
                                                        class: "it-btn it-btn-ghost",
                                                        disabled: busy,
                                                        onclick: move |_| {
                                                            let key = dir_review_key(&review_item, "approve");
                                                            let mut a = review_attempt;
                                                            a.set(Some(DirAttempt::Review(review_item.clone(), "approve".to_owned(), key)));
                                                            let mut m = review_notice;
                                                            m.set(None);
                                                            let mut f = review_failed;
                                                            f.set(None);
                                                        },
                                                        "Approve review"
                                                    }
                                                    button {
                                                        class: "it-btn it-btn-ghost",
                                                        disabled: busy,
                                                        onclick: move |_| {
                                                            let key = dir_review_key(&reject_item, "reject");
                                                            let mut a = reject_attempt;
                                                            a.set(Some(DirAttempt::Review(reject_item.clone(), "reject".to_owned(), key)));
                                                            let mut m = reject_notice;
                                                            m.set(None);
                                                            let mut f = reject_failed;
                                                            f.set(None);
                                                        },
                                                        "Reject review"
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                                for case in page.cases.clone() {
                                    div { class: "it-row", key: "{case.id}",
                                        span {
                                            span { class: "it-row-title", "{case.name}" }
                                            span { class: "it-row-sub", "{case.kind} · {case.account_ids.len()} accounts" }
                                        }
                                        span { class: "it-row-amount", "{format_millis(case.effective_at)}" }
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

fn page_empty(data: &Option<DirectoryData>) -> bool {
    data.as_ref().is_none_or(|page| page.jobs.is_empty() && page.cases.is_empty())
}

#[allow(clippy::too_many_arguments)]
fn change_form(
    page: &DirectoryData,
    conn_id: Signal<String>,
    kind: Signal<String>,
    object_id: Signal<String>,
    parent_id: Signal<String>,
    case_id: Signal<String>,
    username: Signal<String>,
    first_name: Signal<String>,
    last_name: Signal<String>,
    new_name: Signal<String>,
    members: Signal<String>,
    member_action: Signal<String>,
    reason: Signal<String>,
    acked: Signal<Vec<String>>,
    attempt: Signal<Option<DirAttempt>>,
    notice: Signal<Option<String>>,
    failed: Signal<Option<ItError>>,
    touch: Callback<()>,
    busy: bool,
    built: Option<DirChange>,
    held: Option<(DirChange, DirPreview)>,
    acked_now: Vec<String>,
) -> Element {
    let off = busy || !page.can_manage;
    let conn_text = conn_id.read().clone();
    let kind_text = kind.read().clone();
    let object_text = object_id.read().clone();
    let parent_text = parent_id.read().clone();
    let case_text = case_id.read().clone();
    let username_text = username.read().clone();
    let first_text = first_name.read().clone();
    let last_text = last_name.read().clone();
    let name_text = new_name.read().clone();
    let members_text = members.read().clone();
    let member_action_text = member_action.read().clone();
    let reason_text = reason.read().clone();
    let conn_rows: Vec<(String, String)> = page
        .connections
        .iter()
        .filter(|item| {
            item.tested_version == Some(item.version) && item.inventory_objects.is_some()
        })
        .map(|item| (item.id.clone(), format!("{} ({})", item.name, item.provider)))
        .collect();
    let case_rows: Vec<(String, String)> = page
        .cases
        .iter()
        .map(|item| (item.id.clone(), format!("{} · {}", item.name, item.kind)))
        .collect();
    let case_accounts: Vec<String> = page
        .cases
        .iter()
        .find(|item| item.id == case_text)
        .map(|item| item.account_ids.clone())
        .unwrap_or_default();
    let submit_built = held
        .as_ref()
        .and_then(|(change, preview)| dir_ack_change(change, preview, &acked_now));
    let preview_attempt = attempt;
    let preview_notice = notice;
    let preview_failed = failed;
    let submit_attempt = attempt;
    let submit_notice = notice;
    let submit_failed = failed;
    let apply_attempt = attempt;
    let apply_notice = notice;
    let apply_failed = failed;
    let held_submit = held.clone();
    let acked_submit = acked_now.clone();
    let held_apply = held.clone();
    let acked_apply = acked_now.clone();
    rsx! {
        if !page.can_manage {
            p { class: "it-muted", "Previewing and proposing a Directory change needs iam.directory.manage in your scope. You can review the connections, work and cases below." }
        }
        p { class: "it-muted", "Preview first: the reviewed impact is bound to a token. Proposing sends the change for independent review; applying directly needs iam.directory.apply. Both submission paths need fresh MFA and an active connection with write-back enabled." }
        label { class: "it-form-label",
            "Connection"
            select {
                class: "it-select",
                value: "{conn_text}",
                aria_label: "Directory connection",
                disabled: off,
                onchange: move |evt| {
                    touch.call(());
                    let mut c = conn_id;
                    c.set(evt.value());
                },
                option { value: "", "Choose tested connection" }
                for (id, label) in conn_rows.clone() {
                    option { key: "{id}", value: "{id}", "{label}" }
                }
            }
        }
        if conn_rows.is_empty() {
            p { class: "it-muted", "No tested connection with a refreshed inventory is visible. Refresh a connection first." }
        }
        label { class: "it-form-label",
            "Change"
            select {
                class: "it-select",
                value: "{kind_text}",
                aria_label: "Directory change kind",
                disabled: off,
                onchange: move |evt| {
                    touch.call(());
                    let mut k = kind;
                    k.set(evt.value());
                },
                for change_kind in DIR_ACTION_KINDS {
                    option { key: "{change_kind}", value: "{change_kind}", "{dir_action_label(change_kind)}" }
                }
            }
        }
        if kind_text == "account.disable" || kind_text == "account.enable" {
            label { class: "it-form-label",
                "Lifecycle case"
                select {
                    class: "it-select",
                    value: "{case_text}",
                    aria_label: "Lifecycle case",
                    disabled: off,
                    onchange: move |evt| {
                        touch.call(());
                        let mut c = case_id;
                        c.set(evt.value());
                        let mut o = object_id;
                        o.set(String::new());
                    },
                    if kind_text == "account.disable" {
                        option { value: "", "No lifecycle case" }
                    }
                    if kind_text == "account.enable" {
                        option { value: "", "Choose case" }
                    }
                    for (id, label) in case_rows.clone() {
                        option { key: "{id}", value: "{id}", "{label}" }
                    }
                }
            }
            if !case_accounts.is_empty() {
                label { class: "it-form-label",
                    "Account object"
                    select {
                        class: "it-select",
                        value: "{object_text}",
                        aria_label: "Account object",
                        disabled: off,
                        onchange: move |evt| {
                            touch.call(());
                            let mut o = object_id;
                            o.set(evt.value());
                        },
                        option { value: "", "Choose account" }
                        for account in case_accounts.clone() {
                            option { key: "{account}", value: "{account}", "{account}" }
                        }
                    }
                }
            }
            if case_accounts.is_empty() {
                label { class: "it-form-label",
                    "Account object ID"
                    input {
                        class: "it-search-input",
                        value: "{object_text}",
                        placeholder: "Account object ID from the refreshed inventory",
                        aria_label: "Account object ID",
                        disabled: off,
                        oninput: move |evt| {
                            touch.call(());
                            let mut o = object_id;
                            o.set(evt.value());
                        },
                    }
                }
            }
        }
        if kind_text == "account.create" {
            label { class: "it-form-label",
                "Username"
                input {
                    class: "it-search-input",
                    value: "{username_text}",
                    placeholder: "New account username",
                    aria_label: "New account username",
                    disabled: off,
                    oninput: move |evt| {
                        touch.call(());
                        let mut u = username;
                        u.set(evt.value());
                    },
                }
            }
            label { class: "it-form-label",
                "First name"
                input {
                    class: "it-search-input",
                    value: "{first_text}",
                    aria_label: "New account first name",
                    disabled: off,
                    oninput: move |evt| {
                        touch.call(());
                        let mut u = first_name;
                        u.set(evt.value());
                    },
                }
            }
            label { class: "it-form-label",
                "Last name"
                input {
                    class: "it-search-input",
                    value: "{last_text}",
                    aria_label: "New account last name",
                    disabled: off,
                    oninput: move |evt| {
                        touch.call(());
                        let mut u = last_name;
                        u.set(evt.value());
                    },
                }
            }
            label { class: "it-form-label",
                "Parent OU object ID"
                input {
                    class: "it-search-input",
                    value: "{parent_text}",
                    placeholder: "OU object ID from the refreshed inventory",
                    aria_label: "Parent OU object ID",
                    disabled: off,
                    oninput: move |evt| {
                        touch.call(());
                        let mut p = parent_id;
                        p.set(evt.value());
                    },
                }
            }
        }
        if kind_text == "group.create" || kind_text == "ou.create" {
            label { class: "it-form-label",
                "New name"
                input {
                    class: "it-search-input",
                    value: "{name_text}",
                    aria_label: "New directory object name",
                    disabled: off,
                    oninput: move |evt| {
                        touch.call(());
                        let mut n = new_name;
                        n.set(evt.value());
                    },
                }
            }
            label { class: "it-form-label",
                "Parent OU object ID"
                input {
                    class: "it-search-input",
                    value: "{parent_text}",
                    placeholder: "OU object ID from the refreshed inventory",
                    aria_label: "Parent OU object ID",
                    disabled: off,
                    oninput: move |evt| {
                        touch.call(());
                        let mut p = parent_id;
                        p.set(evt.value());
                    },
                }
            }
        }
        if kind_text == "group.members" {
            label { class: "it-form-label",
                "Group object ID"
                input {
                    class: "it-search-input",
                    value: "{object_text}",
                    placeholder: "Group object ID from the refreshed inventory",
                    aria_label: "Group object ID",
                    disabled: off,
                    oninput: move |evt| {
                        touch.call(());
                        let mut o = object_id;
                        o.set(evt.value());
                    },
                }
            }
            label { class: "it-form-label",
                "Membership"
                select {
                    class: "it-select",
                    value: "{member_action_text}",
                    aria_label: "Membership change",
                    disabled: off,
                    onchange: move |evt| {
                        touch.call(());
                        let mut m = member_action;
                        m.set(evt.value());
                    },
                    option { value: "add", "Add members" }
                    option { value: "remove", "Remove members" }
                }
            }
            label { class: "it-form-label",
                "Member object IDs"
                textarea {
                    class: "it-search-input",
                    rows: "3",
                    value: "{members_text}",
                    placeholder: "One account, group or computer object ID per line",
                    aria_label: "Member object IDs",
                    disabled: off,
                    oninput: move |evt| {
                        touch.call(());
                        let mut m = members;
                        m.set(evt.value());
                    },
                }
            }
        }
        label { class: "it-form-label",
            "Reason"
            textarea {
                class: "it-search-input",
                rows: "3",
                value: "{reason_text}",
                placeholder: "Why is this directory change being made?",
                aria_label: "Directory change reason",
                disabled: off,
                oninput: move |evt| {
                    touch.call(());
                    let mut r = reason;
                    r.set(evt.value());
                },
            }
        }
        p { class: "it-muted", "A reason of 3 to 1,000 characters is required. Previewing changes nothing; submission rechecks the token, write-back and your permission." }
        div { class: "it-action-row",
            button {
                class: "it-btn",
                disabled: busy || built.is_none(),
                onclick: move |_| {
                    let Some(change) = built.clone() else {
                        return;
                    };
                    let key = dir_preview_key(&change);
                    let mut a = preview_attempt;
                    a.set(Some(DirAttempt::Preview(change, key)));
                    let mut m = preview_notice;
                    m.set(None);
                    let mut f = preview_failed;
                    f.set(None);
                },
                "Preview change"
            }
        }
        if let Some((_, preview)) = &held {
            div { class: "it-card",
                p { class: "it-related-title", "Previewed impact" }
                if !preview.objects.is_empty() {
                    p { class: "it-muted", "Objects: {preview.objects.join(\"; \")}" }
                }
                if !preview.people.is_empty() {
                    p { class: "it-muted", "People: {preview.people.join(\"; \")}" }
                }
                if !preview.positions.is_empty() {
                    p { class: "it-muted", "Positions: {preview.positions.join(\"; \")}" }
                }
                if !preview.computers.is_empty() {
                    p { class: "it-muted", "Computers: {preview.computers.join(\"; \")}" }
                }
                for warning in preview.warnings.clone() {
                    p { class: "it-muted", role: "status", "Warning: {warning}" }
                }
                if kind_text == "account.disable" {
                    p { class: "it-muted", "Disabling affects every listed Company. Confirm each Company before submitting." }
                    for company in preview.companies.clone() {
                        label { class: "it-form-label",
                            input {
                                r#type: "checkbox",
                                checked: acked_now.contains(&company.id),
                                aria_label: "Confirm {company.name}",
                                onchange: move |evt| {
                                    let mut list = acked.read().clone();
                                    if evt.value() == "true" {
                                        if !list.contains(&company.id) {
                                            list.push(company.id.clone());
                                        }
                                    } else {
                                        list.retain(|id| id != &company.id);
                                    }
                                    let mut a = acked;
                                    a.set(list);
                                },
                            }
                            " {company.name} ({company.id})"
                        }
                    }
                }
                if kind_text != "account.disable" && !preview.companies.is_empty() {
                    p { class: "it-muted", "Companies in scope: {preview.companies.iter().map(|c| c.name.clone()).collect::<Vec<String>>().join(\"; \")}" }
                }
                div { class: "it-action-row",
                    button {
                        class: "it-btn",
                        disabled: busy || submit_built.is_none(),
                        onclick: move |_| {
                            let Some((_, held_preview)) = held_submit.clone() else {
                                return;
                            };
                            let Some(ready) = held_submit.as_ref().and_then(|(c, p)| dir_ack_change(c, p, &acked_submit)) else {
                                return;
                            };
                            let key = dir_submit_key(&ready, false);
                            let mut a = submit_attempt;
                            a.set(Some(DirAttempt::Submit(ready, held_preview.token.clone(), key, false)));
                            let mut m = submit_notice;
                            m.set(None);
                            let mut f = submit_failed;
                            f.set(None);
                        },
                        "Propose for review"
                    }
                    button {
                        class: "it-btn it-btn-ghost",
                        disabled: busy || submit_built.is_none() || !page.can_apply,
                        onclick: move |_| {
                            let Some((_, held_preview)) = held_apply.clone() else {
                                return;
                            };
                            let Some(ready) = held_apply.as_ref().and_then(|(c, p)| dir_ack_change(c, p, &acked_apply)) else {
                                return;
                            };
                            let key = dir_submit_key(&ready, true);
                            let mut a = apply_attempt;
                            a.set(Some(DirAttempt::Submit(ready, held_preview.token.clone(), key, true)));
                            let mut m = apply_notice;
                            m.set(None);
                            let mut f = apply_failed;
                            f.set(None);
                        },
                        "Apply now"
                    }
                }
                if !page.can_apply {
                    p { class: "it-muted", "Applying directly needs iam.directory.apply. Proposing for review stays available." }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::Future;
    use std::sync::{Arc, Mutex};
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
        log: Arc<Mutex<Vec<(String, String, String, String)>>>,
        post_body: String,
    }

    impl Rec {
        fn new(post_body: &str) -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                post_body: post_body.to_owned(),
            }
        }

        fn calls(&self) -> Vec<(String, String, String, String)> {
            self.log.lock().expect("log lock").clone()
        }
    }

    impl Transport for Rec {
        fn get(&self, url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
            self.log
                .lock()
                .expect("log lock")
                .push(("GET".to_owned(), url.to_owned(), String::new(), String::new()));
            Ok(TransportResponse {
                status: 200,
                body: self.post_body.clone(),
            })
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            let key = headers
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
                .map(|(_, value)| value.clone())
                .unwrap_or_default();
            self.log.lock().expect("log lock").push((
                "POST".to_owned(),
                url.to_owned(),
                body.to_owned(),
                key,
            ));
            Ok(TransportResponse {
                status: 200,
                body: self.post_body.clone(),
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

    fn sample_data() -> DirectoryData {
        DirectoryData {
            connections: vec![DirConnection {
                id: "conn-1".to_owned(),
                name: "Main AD".to_owned(),
                provider: "active_directory".to_owned(),
                version: 4,
                write_enabled: true,
                tested_version: Some(4),
                inventory_objects: Some(2),
                mappings: 1,
            }],
            jobs: vec![DirJob {
                id: "job-1".to_owned(),
                connection_id: "conn-1".to_owned(),
                status: "pending_review".to_owned(),
                version: 2,
                created_at: 1000,
                last_error: None,
                review_id: Some("rev-1".to_owned()),
                approval_mode: Some("reviewed".to_owned()),
            }],
            cases: vec![DirCase {
                id: "case-1".to_owned(),
                name: "Ada".to_owned(),
                kind: "offboarding".to_owned(),
                effective_at: 2000,
                account_ids: vec!["acct-1".to_owned()],
            }],
            can_apply: true,
            can_manage: true,
            can_review: true,
        }
    }

    fn disable_draft() -> DirDraft {
        DirDraft {
            connection_id: "conn-1".to_owned(),
            kind: "account.disable".to_owned(),
            object_id: "acct-1".to_owned(),
            case_id: Some("case-1".to_owned()),
            reason: "Person left the company".to_owned(),
            ..DirDraft::default()
        }
    }

    fn sample_preview() -> DirPreview {
        DirPreview {
            token: "tok-1".to_owned(),
            objects: vec!["Ada · account".to_owned()],
            companies: vec![
                DirCompany { id: "co-1".to_owned(), name: "One".to_owned() },
                DirCompany { id: "co-2".to_owned(), name: "Two".to_owned() },
            ],
            people: vec!["Ada".to_owned()],
            computers: Vec::new(),
            positions: Vec::new(),
            warnings: Vec::new(),
        }
    }

    #[test]
    fn builder_disable_ack_flow() {
        let data = sample_data();
        let change = new_dir_change(&data, &disable_draft()).expect("disable change");
        assert_eq!(dir_change_kind(&change), "account.disable");
        assert_eq!(change.expected_version, 4);
        let preview = sample_preview();
        assert!(dir_ack_change(&change, &preview, &["co-1".to_owned()]).is_none());
        let acked = dir_ack_change(
            &change,
            &preview,
            &["co-2".to_owned(), "co-1".to_owned(), "co-1".to_owned()],
        )
        .expect("acked change");
        assert_eq!(acked.affected_company_ids, ["co-2", "co-1"]);
        let mut create = disable_draft();
        create.kind = "account.create".to_owned();
        create.username = "ada.person".to_owned();
        create.first_name = "Ada".to_owned();
        create.last_name = "Person".to_owned();
        create.parent_id = "ou-1".to_owned();
        create.case_id = None;
        let created = new_dir_change(&data, &create).expect("create change");
        let cleared = dir_ack_change(&created, &preview, &["co-1".to_owned()])
            .expect("non-disable ack clears");
        assert!(cleared.affected_company_ids.is_empty());
    }

    #[test]
    fn builder_rejects_fail_closed() {
        let mut denied = sample_data();
        denied.can_manage = false;
        assert!(new_dir_change(&denied, &disable_draft()).is_none());
        let mut untested = sample_data();
        untested.connections[0].tested_version = None;
        assert!(new_dir_change(&untested, &disable_draft()).is_none());
        let data = sample_data();
        let mut enable = disable_draft();
        enable.kind = "account.enable".to_owned();
        enable.case_id = None;
        assert!(new_dir_change(&data, &enable).is_none());
        enable.case_id = Some("gone".to_owned());
        assert!(new_dir_change(&data, &enable).is_none());
        let mut create = disable_draft();
        create.kind = "account.create".to_owned();
        create.username = "1ada".to_owned();
        create.first_name = "Ada".to_owned();
        create.last_name = "Person".to_owned();
        create.parent_id = "ou-1".to_owned();
        create.case_id = None;
        assert!(new_dir_change(&data, &create).is_none());
        let mut short = disable_draft();
        short.reason = "ab".to_owned();
        assert!(new_dir_change(&data, &short).is_none());
        let mut members = disable_draft();
        members.kind = "group.members".to_owned();
        members.object_id = "grp-1".to_owned();
        members.member_action = "add".to_owned();
        members.member_ids = Vec::new();
        members.case_id = None;
        assert!(new_dir_change(&data, &members).is_none());
        members.member_ids = vec!["acct-1".to_owned(), "acct-1".to_owned()];
        let change = new_dir_change(&data, &members).expect("deduped members");
        assert_eq!(
            change.action["memberIds"],
            serde_json::json!(["acct-1"])
        );
    }

    #[test]
    fn configure_and_review_gates_match_server() {
        let data = sample_data();
        let conn = &data.connections[0];
        assert!(dir_can_configure(&data, conn));
        let mut untested = sample_data();
        untested.connections[0].inventory_objects = None;
        assert!(!dir_can_configure(&untested, &untested.connections[0].clone()));
        let job = &data.jobs[0];
        assert!(dir_can_review(&data, job));
        let mut no_review = sample_data();
        no_review.can_review = false;
        assert!(!dir_can_review(&no_review, job));
        let mut no_manage = sample_data();
        no_manage.can_manage = false;
        assert!(!dir_can_review(&no_manage, job));
        let mut queued = sample_data();
        queued.jobs[0].status = "queued".to_owned();
        assert!(!dir_can_review(&queued, &queued.jobs[0].clone()));
    }

    #[test]
    fn http_configure_shape_and_test_gate() {
        let data = sample_data();
        let conn = data.connections[0].clone();
        let rec = Rec::new(r#"{"data":{"writeEnabled":true}}"#);
        let port = HttpDirectoryPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        let key = dir_configure_key(&conn, true);
        let on = run(port.configure_connection(&conn, true, &key)).expect("configure");
        assert!(on);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].1.ends_with("/iam/directory-operations/configure"));
        assert!(calls[0].2.contains("\"writeEnabled\":true"));
        assert_eq!(calls[0].3, key);
        let mut stale = conn.clone();
        stale.tested_version = Some(3);
        let rec2 = Rec::new(r#"{"data":{"writeEnabled":true}}"#);
        let port2 = HttpDirectoryPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec2.clone());
        let err = run(port2.configure_connection(&stale, true, &key)).expect_err("untested");
        assert!(matches!(err, ItError::Invalid(_)));
        assert!(rec2.calls().is_empty());
    }

    #[test]
    fn http_preview_then_direct_apply() {
        let data = sample_data();
        let change = new_dir_change(&data, &disable_draft()).expect("change");
        let preview_body = r#"{"data":{"token":"tok-1","objects":["Ada · account"],"companies":[{"id":"co-1","name":"One"}],"people":["Ada"],"computers":[],"positions":[],"warnings":[]}}"#;
        let rec = Rec::new(preview_body);
        let port = HttpDirectoryPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        let preview = run(port.preview_change(&change)).expect("preview");
        assert_eq!(preview.token, "tok-1");
        assert_eq!(preview.companies[0].name, "One");
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/iam/directory-operations/preview"));
        assert!(!calls[0].2.contains("previewToken"));
        let acked = dir_ack_change(&change, &preview, &["co-1".to_owned()]).expect("ack");
        let rec2 = Rec::new(r#"{"data":{"id":"op-1","reviewId":null,"status":"queued"}}"#);
        let port2 = HttpDirectoryPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec2.clone());
        let key = dir_submit_key(&acked, true);
        let done = run(port2.submit_change(&acked, "tok-1", true, &key)).expect("apply");
        assert_eq!(done.id, "op-1");
        assert_eq!(done.review_id, None);
        let calls2 = rec2.calls();
        assert!(calls2[0].1.ends_with("/iam/directory-operations/apply"));
        assert!(calls2[0].2.contains("\"previewToken\":\"tok-1\""));
        assert!(calls2[0].2.contains("co-1"));
        assert_eq!(calls2[0].3, key);
    }

    #[test]
    fn http_review_validation_and_receipts() {
        let data = sample_data();
        let job = data.jobs[0].clone();
        let rec = Rec::new(r#"{"data":{"id":"job-1","status":"queued"}}"#);
        let port = HttpDirectoryPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        let bad = run(port.apply_review(&job, "maybe", "dir-review-test-key-1"))
            .expect_err("bad decision");
        assert!(matches!(bad, ItError::Invalid(_)));
        assert!(rec.calls().is_empty());
        let key = dir_review_key(&job, "approve");
        let done = run(port.apply_review(&job, "approve", &key)).expect("approve");
        assert_eq!(done.status, "queued");
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/iam/directory-operations/reviews/apply"));
        assert!(calls[0].2.contains("\"decision\":\"approve\""));
        assert!(calls[0].2.contains("\"expectedVersion\":2"));
        assert_eq!(calls[0].3, key);
        let mismatch = parse_submit_receipt(
            r#"{"data":{"id":"op-1","reviewId":"rev-1","status":"pending_review"}}"#,
            true,
        );
        assert!(matches!(mismatch, Err(ItError::Uncertain(_))));
        let malformed = parse_preview(r#"{"data":{"objects":[]}}"#);
        assert!(matches!(malformed, Err(ItError::Unavailable(_))));
    }
}


