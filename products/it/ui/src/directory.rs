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
    pub inventory_provider_version: Option<String>,
    pub inventory_observed_at: Option<i64>,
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

pub const DIR_PROVIDERS: [&str; 3] = ["active_directory", "entra_id", "univention"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DirConnectionDraft {
    pub id: Option<String>,
    pub name: String,
    pub provider: String,
    pub secret_profile: String,
    pub authority: String,
    pub ldap_url: String,
    pub base_dn: String,
    pub group_base_dn: String,
    pub user_filter: String,
    pub tenant_id: String,
    pub client_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirConnectionInput {
    pub id: Option<String>,
    pub expected_version: i64,
    pub name: String,
    pub provider: String,
    pub mode: String,
    pub secret_profile: String,
    pub authority: String,
    pub ldap_url: Option<String>,
    pub base_dn: Option<String>,
    pub group_base_dn: Option<String>,
    pub user_filter: Option<String>,
    pub tenant_id: Option<String>,
    pub client_id: Option<String>,
}

impl DirConnectionInput {
    pub fn value(&self) -> Value {
        let mut config = serde_json::Map::new();
        config.insert("mode".to_owned(), Value::String(self.mode.clone()));
        config.insert(
            "secretProfile".to_owned(),
            Value::String(self.secret_profile.clone()),
        );
        config.insert(
            "authority".to_owned(),
            Value::String(self.authority.clone()),
        );
        if let Some(value) = &self.ldap_url {
            config.insert("ldapUrl".to_owned(), Value::String(value.clone()));
        }
        if let Some(value) = &self.base_dn {
            config.insert("baseDn".to_owned(), Value::String(value.clone()));
        }
        if let Some(value) = &self.group_base_dn {
            config.insert("groupBaseDn".to_owned(), Value::String(value.clone()));
        }
        if let Some(value) = &self.user_filter {
            config.insert("userFilter".to_owned(), Value::String(value.clone()));
        }
        if let Some(value) = &self.tenant_id {
            config.insert("tenantId".to_owned(), Value::String(value.clone()));
        }
        if let Some(value) = &self.client_id {
            config.insert("clientId".to_owned(), Value::String(value.clone()));
        }
        let mut root = serde_json::Map::new();
        if let Some(id) = &self.id {
            root.insert("id".to_owned(), Value::String(id.clone()));
        }
        root.insert(
            "expectedVersion".to_owned(),
            Value::Number(self.expected_version.into()),
        );
        root.insert("name".to_owned(), Value::String(self.name.clone()));
        root.insert("provider".to_owned(), Value::String(self.provider.clone()));
        root.insert("config".to_owned(), Value::Object(config));
        Value::Object(root)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirSaveReceipt {
    pub id: String,
    pub version: i64,
    pub status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirTestReceipt {
    pub id: String,
    pub status: String,
    pub users: usize,
    pub groups: usize,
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
    fn save_connection<'a>(
        &'a self,
        input: &'a DirConnectionInput,
        key: &'a str,
    ) -> DirFut<'a, DirSaveReceipt> {
        let _ = (input, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "directory connection actions are not available on this access path".to_owned(),
            ))
        })
    }
    fn test_connection<'a>(
        &'a self,
        connection: &'a DirConnection,
        key: &'a str,
    ) -> DirFut<'a, DirTestReceipt> {
        let _ = (connection, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "directory connection actions are not available on this access path".to_owned(),
            ))
        })
    }
    fn activate_connection<'a>(
        &'a self,
        connection: &'a DirConnection,
        key: &'a str,
    ) -> DirFut<'a, DirReceipt> {
        let _ = (connection, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "directory connection actions are not available on this access path".to_owned(),
            ))
        })
    }
    fn disable_connection<'a>(
        &'a self,
        connection: &'a DirConnection,
        key: &'a str,
    ) -> DirFut<'a, DirReceipt> {
        let _ = (connection, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "directory connection actions are not available on this access path".to_owned(),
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
    origin: Option<String>,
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

    fn connections_url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/iam/connections{suffix}",
            self.base,
            escape(&self.slug)
        )
    }

    fn post_connection(
        &self,
        suffix: &str,
        body: &str,
        key: &str,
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
        headers.push(("idempotency-key".to_owned(), key.to_owned()));
        if let Some(origin) = &self.origin {
            headers.push(("origin".to_owned(), origin.clone()));
        }
        let reply = self
            .transport
            .post(&self.connections_url(suffix), &headers, body)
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

    fn save_connection<'a>(
        &'a self,
        input: &'a DirConnectionInput,
        key: &'a str,
    ) -> DirFut<'a, DirSaveReceipt> {
        Box::pin(async move {
            check_connection_input(input)?;
            check_key(key)?;
            let body = input.value().to_string();
            let reply = self.post_connection("", &body, key)?;
            parse_connection_save(&reply.body)
        })
    }

    fn test_connection<'a>(
        &'a self,
        connection: &'a DirConnection,
        key: &'a str,
    ) -> DirFut<'a, DirTestReceipt> {
        Box::pin(async move {
            if !ident(&connection.id) {
                return Err(ItError::Invalid("connection id is invalid".into()));
            }
            check_version(connection.version)?;
            check_key(key)?;
            let body =
                serde_json::json!({ "expectedVersion": connection.version }).to_string();
            let suffix = format!("/{}/test", escape(&connection.id));
            let reply = self.post_connection(&suffix, &body, key)?;
            parse_connection_test(&reply.body, &connection.id)
        })
    }

    fn activate_connection<'a>(
        &'a self,
        connection: &'a DirConnection,
        key: &'a str,
    ) -> DirFut<'a, DirReceipt> {
        Box::pin(async move {
            if !ident(&connection.id) {
                return Err(ItError::Invalid("connection id is invalid".into()));
            }
            check_version(connection.version)?;
            check_key(key)?;
            let body =
                serde_json::json!({ "expectedVersion": connection.version }).to_string();
            let suffix = format!("/{}/activate", escape(&connection.id));
            let reply = self.post_connection(&suffix, &body, key)?;
            parse_connection_activate(&reply.body)
        })
    }

    fn disable_connection<'a>(
        &'a self,
        connection: &'a DirConnection,
        key: &'a str,
    ) -> DirFut<'a, DirReceipt> {
        Box::pin(async move {
            if !ident(&connection.id) {
                return Err(ItError::Invalid("connection id is invalid".into()));
            }
            check_version(connection.version)?;
            check_key(key)?;
            let body =
                serde_json::json!({ "expectedVersion": connection.version }).to_string();
            let suffix = format!("/{}/disable", escape(&connection.id));
            let reply = self.post_connection(&suffix, &body, key)?;
            parse_connection_disable(&reply.body, &connection.id)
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

fn inventory_of(row: &Value) -> Option<(Option<usize>, Option<String>, Option<i64>)> {
    match row.get("inventory") {
        None | Some(Value::Null) => Some((None, None, None)),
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
            let provider_version = opt_text_of(inventory, "providerVersion", 512)?;
            let observed_at = match inventory.get("observedAt") {
                None | Some(Value::Null) => None,
                Some(_) => Some(num_of(inventory, "observedAt", 0)?),
            };
            Some((Some(objects.len()), provider_version, observed_at))
        }
    }
}

fn connection_of(row: &Value) -> Option<DirConnection> {
    let tested_version = match row.get("testedVersion") {
        None | Some(Value::Null) => None,
        Some(_) => Some(num_of(row, "testedVersion", 0)?),
    };
    let (inventory_objects, inventory_provider_version, inventory_observed_at) =
        inventory_of(row)?;
    Some(DirConnection {
        id: text_of(row, "id", 200)?,
        name: text_of(row, "name", 512)?,
        provider: text_of(row, "provider", 64)?,
        version: num_of(row, "version", 0)?,
        write_enabled: bool_of(row, "writeEnabled")?,
        tested_version,
        inventory_objects,
        inventory_provider_version,
        inventory_observed_at,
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

pub fn dir_can_test(data: &DirectoryData, connection: &DirConnection) -> bool {
    data.can_manage && connection.version >= 1
}

pub fn dir_can_activate(data: &DirectoryData, connection: &DirConnection) -> bool {
    data.can_manage
        && connection.version >= 1
        && connection.tested_version == Some(connection.version)
}

pub fn dir_can_disable(data: &DirectoryData, connection: &DirConnection) -> bool {
    data.can_manage && connection.version >= 1
}

pub fn dir_provider_label(provider: &str) -> &'static str {
    match provider {
        "active_directory" => "Active Directory",
        "entra_id" => "Entra ID",
        "univention" => "Univention",
        _ => "Directory",
    }
}

fn profile_ok(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 80
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

fn tenant_ok(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

fn opt_field(value: &str, max: usize) -> Option<Option<String>> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Some(None);
    }
    if trimmed.chars().count() > max || trimmed.chars().any(char::is_control) {
        return None;
    }
    Some(Some(trimmed.to_owned()))
}

pub fn new_dir_connection(
    data: &DirectoryData,
    draft: &DirConnectionDraft,
) -> Option<DirConnectionInput> {
    if !data.can_manage {
        return None;
    }
    let name = draft.name.trim();
    if !(2..=100).contains(&name.chars().count()) || name.chars().any(char::is_control) {
        return None;
    }
    let profile = draft.secret_profile.trim();
    if !profile_ok(profile) {
        return None;
    }
    let authority = draft.authority.trim();
    if authority.chars().count() < 3
        || authority.chars().count() > 200
        || authority.chars().any(char::is_control)
    {
        return None;
    }
    let (id, expected_version) = match &draft.id {
        Some(id) => {
            if !ident(id) {
                return None;
            }
            let connection = data.connections.iter().find(|item| item.id == *id)?;
            if !(0..=i64::from(i32::MAX)).contains(&connection.version) {
                return None;
            }
            (Some(id.clone()), connection.version)
        }
        None => (None, 0),
    };
    let provider = draft.provider.trim();
    let mut input = DirConnectionInput {
        id,
        expected_version,
        name: name.to_owned(),
        provider: provider.to_owned(),
        mode: String::new(),
        secret_profile: profile.to_owned(),
        authority: authority.to_owned(),
        ldap_url: None,
        base_dn: None,
        group_base_dn: None,
        user_filter: None,
        tenant_id: None,
        client_id: None,
    };
    match provider {
        "active_directory" | "univention" => {
            let ldap_url = draft.ldap_url.trim();
            if !ldap_url.starts_with("ldaps://")
                || ldap_url.chars().count() > 2048
                || ldap_url.chars().any(char::is_control)
            {
                return None;
            }
            let base_dn = draft.base_dn.trim();
            if base_dn.is_empty()
                || base_dn.chars().count() > 2048
                || base_dn.chars().any(char::is_control)
            {
                return None;
            }
            input.mode = "ldaps".to_owned();
            input.ldap_url = Some(ldap_url.to_owned());
            input.base_dn = Some(base_dn.to_owned());
            input.group_base_dn = opt_field(&draft.group_base_dn, 2048)?;
            input.user_filter = opt_field(&draft.user_filter, 2048)?;
        }
        "entra_id" => {
            let tenant = draft.tenant_id.trim();
            if !tenant_ok(tenant) {
                return None;
            }
            input.mode = "oidc".to_owned();
            input.tenant_id = Some(tenant.to_owned());
            input.client_id = opt_field(&draft.client_id, 512)?;
        }
        _ => return None,
    }
    Some(input)
}

fn check_connection_input(input: &DirConnectionInput) -> Result<(), ItError> {
    let invalid = |text: &str| ItError::Invalid(text.to_owned());
    if !(2..=100).contains(&input.name.trim().chars().count()) {
        return Err(invalid("connection name needs 2 to 100 characters"));
    }
    if !profile_ok(input.secret_profile.trim()) {
        return Err(invalid("choose an approved private credential profile"));
    }
    let authority = input.authority.trim();
    if authority.chars().count() < 3 || authority.chars().count() > 200 {
        return Err(invalid("enter the directory authority"));
    }
    if !(0..=i64::from(i32::MAX)).contains(&input.expected_version) {
        return Err(invalid("connection version is out of range; reload the directory"));
    }
    if let Some(id) = &input.id {
        if !ident(id) {
            return Err(invalid("connection id is invalid"));
        }
    }
    match (input.provider.as_str(), input.mode.as_str()) {
        ("active_directory" | "univention", "ldaps") => {
            let ldap_url = input.ldap_url.as_deref().unwrap_or_default();
            if !ldap_url.starts_with("ldaps://") || ldap_url.chars().count() > 2048 {
                return Err(invalid("an ldaps URL is required for this provider"));
            }
            let base_dn = input.base_dn.as_deref().unwrap_or_default().trim();
            if base_dn.is_empty() || base_dn.chars().count() > 2048 {
                return Err(invalid("a base DN is required for this provider"));
            }
        }
        ("entra_id", "oidc") => {
            if !tenant_ok(input.tenant_id.as_deref().unwrap_or_default().trim()) {
                return Err(invalid("choose a concrete Entra tenant"));
            }
        }
        _ => return Err(invalid("provider and authentication method do not match")),
    }
    Ok(())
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

pub fn dir_connection_key(input: &DirConnectionInput) -> String {
    let version = input.expected_version.to_string();
    command_key(
        "it-directory-connection-save",
        &[
            input.id.as_deref().unwrap_or(""),
            &version,
            &input.name,
            &input.provider,
            &input.mode,
            &input.secret_profile,
            &input.authority,
            input.ldap_url.as_deref().unwrap_or(""),
            input.base_dn.as_deref().unwrap_or(""),
            input.group_base_dn.as_deref().unwrap_or(""),
            input.user_filter.as_deref().unwrap_or(""),
            input.tenant_id.as_deref().unwrap_or(""),
            input.client_id.as_deref().unwrap_or(""),
        ],
    )
}

pub fn dir_test_key(connection: &DirConnection) -> String {
    let version = connection.version.to_string();
    command_key(
        "it-directory-connection-test",
        &[&connection.id, &version],
    )
}

pub fn dir_activate_key(connection: &DirConnection) -> String {
    let version = connection.version.to_string();
    command_key(
        "it-directory-connection-activate",
        &[&connection.id, &version],
    )
}

pub fn dir_disable_key(connection: &DirConnection) -> String {
    let version = connection.version.to_string();
    command_key(
        "it-directory-connection-disable",
        &[&connection.id, &version],
    )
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
    if count > 10_000 {
        return Err(uncertain("refresh"));
    }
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

fn root_value(body: &str, action: &str) -> Result<Value, ItError> {
    serde_json::from_str(body).map_err(|_| uncertain(action))
}

pub fn parse_connection_save(body: &str) -> Result<DirSaveReceipt, ItError> {
    let root = root_value(body, "connection save")?;
    let id = text_of(&root, "id", 200).ok_or_else(|| uncertain("connection save"))?;
    if !ident(&id) {
        return Err(uncertain("connection save"));
    }
    let version = num_of(&root, "version", 1).ok_or_else(|| uncertain("connection save"))?;
    if root.get("status").and_then(Value::as_str) != Some("draft") {
        return Err(uncertain("connection save"));
    }
    Ok(DirSaveReceipt {
        id,
        version,
        status: "draft".to_owned(),
    })
}

pub fn parse_connection_test(body: &str, id: &str) -> Result<DirTestReceipt, ItError> {
    let root = root_value(body, "connection test")?;
    if text_of(&root, "id", 200).as_deref() != Some(id)
        || root.get("status").and_then(Value::as_str) != Some("tested")
    {
        return Err(uncertain("connection test"));
    }
    let users = num_of(&root, "userCount", 0).ok_or_else(|| uncertain("connection test"))?;
    let groups = num_of(&root, "groupCount", 0).ok_or_else(|| uncertain("connection test"))?;
    if users > 10_000 || groups > 10_000 {
        return Err(uncertain("connection test"));
    }
    Ok(DirTestReceipt {
        id: id.to_owned(),
        status: "tested".to_owned(),
        users: usize::try_from(users).map_err(|_| uncertain("connection test"))?,
        groups: usize::try_from(groups).map_err(|_| uncertain("connection test"))?,
    })
}

pub fn parse_connection_activate(body: &str) -> Result<DirReceipt, ItError> {
    let root = root_value(body, "connection activation")?;
    let id =
        text_of(&root, "id", 200).ok_or_else(|| uncertain("connection activation"))?;
    if !ident(&id) || root.get("status").and_then(Value::as_str) != Some("pending") {
        return Err(uncertain("connection activation"));
    }
    Ok(DirReceipt {
        id,
        status: "pending".to_owned(),
    })
}

pub fn parse_connection_disable(body: &str, id: &str) -> Result<DirReceipt, ItError> {
    let root = root_value(body, "connection disable")?;
    if text_of(&root, "id", 200).as_deref() != Some(id)
        || root.get("status").and_then(Value::as_str) != Some("disabled")
    {
        return Err(uncertain("connection disable"));
    }
    Ok(DirReceipt {
        id: id.to_owned(),
        status: "disabled".to_owned(),
    })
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
        Some(Err(ItError::Unauthorized | ItError::Denied(_) | ItError::NotFound)) => crate::screens::Grant::Denied,
        Some(Err(_)) => crate::screens::Grant::Unknown,
    }
}

pub fn dir_revoked(data: Option<&Result<DirectoryData, ItError>>) -> bool {
    matches!(directory_grant(data), crate::screens::Grant::Denied)
}

fn stale() -> ItError {
    stale_text(STALE_TEXT)
}

fn stamp_guard<T>(stamp: &str, now: &str, outcome: Result<T, ItError>) -> Result<T, ItError> {
    if stamp != now {
        Err(stale())
    } else {
        outcome
    }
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
    SaveConnection(DirConnectionInput, String),
    TestConnection(DirConnection, String),
    ActivateConnection(DirConnection, String),
    DisableConnection(DirConnection, String),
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
            DirAttempt::SaveConnection(_, key)
            | DirAttempt::TestConnection(_, key)
            | DirAttempt::ActivateConnection(_, key)
            | DirAttempt::DisableConnection(_, key) => key,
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
    let stamp = port.scope_stamp();
    rsx! {
        div { key: "{stamp}",
            DirectoryBodyView { port: DirPortHandle(port), holding_slug: holding_slug }
        }
    }
}

#[derive(Clone)]
struct DirPortHandle(Arc<dyn DirectoryPort>);

impl PartialEq for DirPortHandle {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[component]
fn DirectoryBodyView(port: DirPortHandle, holding_slug: String) -> Element {
    DirectoryBody(port.0, holding_slug)
}

#[allow(non_snake_case)]
fn DirectoryBody(port: Arc<dyn DirectoryPort>, holding_slug: String) -> Element {
    let mut bound = use_signal(|| port.clone());
    if bound.read().scope_stamp() != port.scope_stamp() {
        bound.set(port.clone());
    }
    let list = use_resource(move || {
        let p = bound.read().clone();
        async move {
            let stamp = p.scope_stamp();
            let outcome = p.list_directory().await;
            stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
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
    let trans = use_resource(move || {
        let p = bound.read().clone();
        async move {
            let stamp = p.scope_stamp();
            let current = attempt.read().clone();
            let done = match current {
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
                Some(DirAttempt::SaveConnection(input, key)) => Some((
                    key.clone(),
                    p.save_connection(&input, &key)
                        .await
                        .map(|done| {
                            DirOutcome::Notice(format!(
                                "Connection {} saved as draft version {}. Test the exact configuration before proposing activation.",
                                done.id, done.version
                            ))
                        }),
                )),
                Some(DirAttempt::TestConnection(connection, key)) => Some((
                    key.clone(),
                    p.test_connection(&connection, &key)
                        .await
                        .map(|done| {
                            DirOutcome::Notice(format!(
                                "Connection {} tested: {} users and {} groups observed. It can now be proposed for activation.",
                                done.id, done.users, done.groups
                            ))
                        }),
                )),
                Some(DirAttempt::ActivateConnection(connection, key)) => Some((
                    key.clone(),
                    p.activate_connection(&connection, &key)
                        .await
                        .map(|receipt| {
                            DirOutcome::Notice(format!(
                                "Activation of connection {} is pending independent review ({}).",
                                connection.id, receipt.id
                            ))
                        }),
                )),
                Some(DirAttempt::DisableConnection(connection, key)) => Some((
                    key.clone(),
                    p.disable_connection(&connection, &key)
                        .await
                        .map(|receipt| {
                            DirOutcome::Notice(format!(
                                "Connection {} is {}.",
                                receipt.id, receipt.status
                            ))
                        }),
                )),
                None => None,
            };
            match done {
                Some((key, result)) => {
                    Some((key, stamp_guard(&stamp, &bound.read().scope_stamp(), result)))
                }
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
                if matches!(current, DirAttempt::Refresh(..)) {
                    let mut r = list;
                    r.restart();
                }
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
    use_effect(move || {
        if !dir_revoked((*list.read()).as_ref()) {
            return;
        }
        let mut a = attempt;
        a.set(None);
        let mut h = held;
        h.set(None);
        let mut m = notice;
        m.set(None);
        let mut f = failed;
        f.set(None);
        let mut k = acked;
        k.set(Vec::new());
    });
    let conn_edit = use_signal(String::new);
    let conn_name = use_signal(String::new);
    let conn_provider = use_signal(|| "active_directory".to_owned());
    let conn_profile = use_signal(String::new);
    let conn_authority = use_signal(String::new);
    let conn_ldap_url = use_signal(String::new);
    let conn_base_dn = use_signal(String::new);
    let conn_group_dn = use_signal(String::new);
    let conn_user_filter = use_signal(String::new);
    let conn_tenant = use_signal(String::new);
    let conn_client = use_signal(String::new);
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
    let conn_draft = DirConnectionDraft {
        id: {
            let text = conn_edit.read().clone();
            if text.is_empty() { None } else { Some(text) }
        },
        name: conn_name.read().clone(),
        provider: conn_provider.read().clone(),
        secret_profile: conn_profile.read().clone(),
        authority: conn_authority.read().clone(),
        ldap_url: conn_ldap_url.read().clone(),
        base_dn: conn_base_dn.read().clone(),
        group_base_dn: conn_group_dn.read().clone(),
        user_filter: conn_user_filter.read().clone(),
        tenant_id: conn_tenant.read().clone(),
        client_id: conn_client.read().clone(),
    };
    let conn_built = data
        .as_ref()
        .and_then(|page| new_dir_connection(page, &conn_draft));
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
                "Directory connections, recent directory work and lifecycle cases in your Company scope. Reading needs iam.read; refresh, cancel, configure, preview and propose need iam.directory.manage, direct apply and retry need iam.directory.apply, and review decisions need iam.review with iam.directory.manage. Saving, testing, activating and disabling a connection need iam.directory.manage and fresh MFA, and activation then needs independent review. Configure, propose, apply and retry also need fresh MFA."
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
                                let test_item = item.clone();
                                let can_test = dir_can_test(page, &item);
                                let test_attempt = attempt;
                                let test_notice = notice;
                                let test_failed = failed;
                                let activate_item = item.clone();
                                let can_activate = dir_can_activate(page, &item);
                                let activate_attempt = attempt;
                                let activate_notice = notice;
                                let activate_failed = failed;
                                let disable_item = item.clone();
                                let can_disable = dir_can_disable(page, &item);
                                let disable_attempt = attempt;
                                let disable_notice = notice;
                                let disable_failed = failed;
                                rsx! {
                                    div { class: "it-row", key: "{item.id}",
                                        span {
                                            span { class: "it-row-title", "{item.name}" }
                                            span { class: "it-row-sub", "{item.provider} · version {item.version} · {item.mappings} mappings" }
                                        }
                                        span { class: "it-row-amount",
                                            match item.inventory_objects {
                                                Some(count) => {
                                                    let mut text = format!("{count} objects");
                                                    if let Some(provider) =
                                                        &item.inventory_provider_version
                                                    {
                                                        text.push_str(&format!(" ({provider})"));
                                                    }
                                                    if let Some(at) = item.inventory_observed_at {
                                                        text.push_str(&format!(
                                                            " · synced {}",
                                                            format_millis(at)
                                                        ));
                                                    }
                                                    text
                                                }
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
                                        if can_test {
                                            button {
                                                class: "it-btn it-btn-ghost",
                                                disabled: busy,
                                                onclick: move |_| {
                                                    let key = dir_test_key(&test_item);
                                                    let mut a = test_attempt;
                                                    a.set(Some(DirAttempt::TestConnection(test_item.clone(), key)));
                                                    let mut m = test_notice;
                                                    m.set(None);
                                                    let mut f = test_failed;
                                                    f.set(None);
                                                },
                                                "Test connection"
                                            }
                                        }
                                        if can_activate {
                                            button {
                                                class: "it-btn it-btn-ghost",
                                                disabled: busy,
                                                onclick: move |_| {
                                                    let key = dir_activate_key(&activate_item);
                                                    let mut a = activate_attempt;
                                                    a.set(Some(DirAttempt::ActivateConnection(activate_item.clone(), key)));
                                                    let mut m = activate_notice;
                                                    m.set(None);
                                                    let mut f = activate_failed;
                                                    f.set(None);
                                                },
                                                "Propose activation"
                                            }
                                        }
                                        if can_disable {
                                            button {
                                                class: "it-btn it-btn-ghost",
                                                disabled: busy,
                                                onclick: move |_| {
                                                    let key = dir_disable_key(&disable_item);
                                                    let mut a = disable_attempt;
                                                    a.set(Some(DirAttempt::DisableConnection(disable_item.clone(), key)));
                                                    let mut m = disable_notice;
                                                    m.set(None);
                                                    let mut f = disable_failed;
                                                    f.set(None);
                                                },
                                                "Disable connection"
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
                section { class: "it-card", aria_label: "Add or edit a directory connection",
                    h2 { class: "it-h2", "Add or edit a directory connection" }
                    {connection_form(page, conn_edit, conn_name, conn_provider, conn_profile, conn_authority, conn_ldap_url, conn_base_dn, conn_group_dn, conn_user_filter, conn_tenant, conn_client, attempt, notice, failed, touch, busy, conn_built.clone())}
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

#[allow(clippy::too_many_arguments)]
fn connection_form(
    page: &DirectoryData,
    edit: Signal<String>,
    name: Signal<String>,
    provider: Signal<String>,
    profile: Signal<String>,
    authority: Signal<String>,
    ldap_url: Signal<String>,
    base_dn: Signal<String>,
    group_dn: Signal<String>,
    user_filter: Signal<String>,
    tenant: Signal<String>,
    client: Signal<String>,
    attempt: Signal<Option<DirAttempt>>,
    notice: Signal<Option<String>>,
    failed: Signal<Option<ItError>>,
    touch: Callback<()>,
    busy: bool,
    built: Option<DirConnectionInput>,
) -> Element {
    let edit_text = edit.read().clone();
    let name_text = name.read().clone();
    let provider_text = provider.read().clone();
    let profile_text = profile.read().clone();
    let authority_text = authority.read().clone();
    let ldap_url_text = ldap_url.read().clone();
    let base_dn_text = base_dn.read().clone();
    let group_dn_text = group_dn.read().clone();
    let user_filter_text = user_filter.read().clone();
    let tenant_text = tenant.read().clone();
    let client_text = client.read().clone();
    let can_submit = built.is_some();
    rsx! {
        if !page.can_manage {
            p { class: "it-muted", "Saving a connection needs iam.directory.manage in your scope. You can review the connections above." }
        }
        label { class: "it-form-label",
            "Connection"
            select {
                class: "it-select",
                value: "{edit_text}",
                aria_label: "Connection to add or edit",
                disabled: busy || !page.can_manage,
                onchange: move |evt| {
                    touch.call(());
                    let mut e = edit;
                    e.set(evt.value());
                },
                option { value: "", "New connection" }
                for connection in page.connections.clone() {
                    option { key: "{connection.id}", value: "{connection.id}", "{connection.name} ({connection.provider})" }
                }
            }
        }
        label { class: "it-form-label",
            "Connection name"
            input {
                class: "it-search-input",
                r#type: "text",
                value: "{name_text}",
                placeholder: "Main Active Directory",
                aria_label: "Connection name",
                disabled: busy || !page.can_manage,
                oninput: move |evt| {
                    touch.call(());
                    let mut n = name;
                    n.set(evt.value());
                },
            }
        }
        label { class: "it-form-label",
            "Provider"
            select {
                class: "it-select",
                value: "{provider_text}",
                aria_label: "Directory provider",
                disabled: busy || !page.can_manage,
                onchange: move |evt| {
                    touch.call(());
                    let mut p = provider;
                    p.set(evt.value());
                },
                for kind in DIR_PROVIDERS {
                    option { key: "{kind}", value: "{kind}", "{dir_provider_label(kind)}" }
                }
            }
        }
        label { class: "it-form-label",
            "Credential profile"
            input {
                class: "it-search-input",
                r#type: "text",
                value: "{profile_text}",
                placeholder: "Approved server-side profile name",
                aria_label: "Credential profile",
                disabled: busy || !page.can_manage,
                oninput: move |evt| {
                    touch.call(());
                    let mut p = profile;
                    p.set(evt.value());
                },
            }
        }
        label { class: "it-form-label",
            "Authority"
            input {
                class: "it-search-input",
                r#type: "text",
                value: "{authority_text}",
                placeholder: "Directory authority for this connection",
                aria_label: "Directory authority",
                disabled: busy || !page.can_manage,
                oninput: move |evt| {
                    touch.call(());
                    let mut a = authority;
                    a.set(evt.value());
                },
            }
        }
        if provider_text != "entra_id" {
            label { class: "it-form-label",
                "LDAPS URL"
                input {
                    class: "it-search-input",
                    r#type: "text",
                    value: "{ldap_url_text}",
                    placeholder: "ldaps://directory.example.com:636",
                    aria_label: "LDAPS URL",
                    disabled: busy || !page.can_manage,
                    oninput: move |evt| {
                        touch.call(());
                        let mut u = ldap_url;
                        u.set(evt.value());
                    },
                }
            }
            label { class: "it-form-label",
                "Base DN"
                input {
                    class: "it-search-input",
                    r#type: "text",
                    value: "{base_dn_text}",
                    placeholder: "DC=example,DC=com",
                    aria_label: "Base DN",
                    disabled: busy || !page.can_manage,
                    oninput: move |evt| {
                        touch.call(());
                        let mut b = base_dn;
                        b.set(evt.value());
                    },
                }
            }
            label { class: "it-form-label",
                "Group base DN (optional)"
                input {
                    class: "it-search-input",
                    r#type: "text",
                    value: "{group_dn_text}",
                    aria_label: "Group base DN",
                    disabled: busy || !page.can_manage,
                    oninput: move |evt| {
                        touch.call(());
                        let mut g = group_dn;
                        g.set(evt.value());
                    },
                }
            }
            label { class: "it-form-label",
                "User filter (optional)"
                input {
                    class: "it-search-input",
                    r#type: "text",
                    value: "{user_filter_text}",
                    aria_label: "User filter",
                    disabled: busy || !page.can_manage,
                    oninput: move |evt| {
                        touch.call(());
                        let mut u = user_filter;
                        u.set(evt.value());
                    },
                }
            }
        }
        if provider_text == "entra_id" {
            label { class: "it-form-label",
                "Entra tenant"
                input {
                    class: "it-search-input",
                    r#type: "text",
                    value: "{tenant_text}",
                    placeholder: "Tenant identifier",
                    aria_label: "Entra tenant",
                    disabled: busy || !page.can_manage,
                    oninput: move |evt| {
                        touch.call(());
                        let mut t = tenant;
                        t.set(evt.value());
                    },
                }
            }
            label { class: "it-form-label",
                "Client ID (optional)"
                input {
                    class: "it-search-input",
                    r#type: "text",
                    value: "{client_text}",
                    aria_label: "Client ID",
                    disabled: busy || !page.can_manage,
                    oninput: move |evt| {
                        touch.call(());
                        let mut c = client;
                        c.set(evt.value());
                    },
                }
            }
            p { class: "it-muted", "The issuer is derived from the tenant on the server." }
        }
        p { class: "it-muted", "The credential profile is an approved server-side profile name, not a password. Authority cannot change after a connection is created. Saving returns the connection to an untested draft; testing observes the provider, and activation needs independent review." }
        div { class: "it-action-row",
            button {
                class: "it-btn",
                disabled: busy || !can_submit,
                onclick: move |_| {
                    let Some(input) = built.clone() else {
                        return;
                    };
                    let key = dir_connection_key(&input);
                    let mut a = attempt;
                    a.set(Some(DirAttempt::SaveConnection(input, key)));
                    let mut m = notice;
                    m.set(None);
                    let mut f = failed;
                    f.set(None);
                },
                "Save draft connection"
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
        log: Arc<Mutex<Vec<(String, String, String, String, String)>>>,
        post_body: String,
    }

    impl Rec {
        fn new(post_body: &str) -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                post_body: post_body.to_owned(),
            }
        }

        fn calls(&self) -> Vec<(String, String, String, String, String)> {
            self.log.lock().expect("log lock").clone()
        }
    }

    impl Transport for Rec {
        fn get(&self, url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "GET".to_owned(),
                url.to_owned(),
                String::new(),
                String::new(),
                String::new(),
            ));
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
            let seen = headers
                .iter()
                .map(|(name, value)| format!("{name}={value};"))
                .collect::<String>();
            self.log.lock().expect("log lock").push((
                "POST".to_owned(),
                url.to_owned(),
                body.to_owned(),
                key,
                seen,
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
                inventory_provider_version: Some("p1".to_owned()),
                inventory_observed_at: Some(5),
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
    fn stamp_guard_rejects_stale_outcome() {
        let body = r#"{"data":{"connections":[],"jobs":[],"cases":[],"canApply":true,"canManage":true,"canReview":true}}"#;
        let old_port = HttpDirectoryPort::new("http://127.0.0.1:4100", "acme", Vec::new(), Rec::new(body))
            .with_context(
                Context::new("co-1", "asg-1", 7, 3, Some("main".to_owned()), None)
                    .expect("old context"),
            );
        let new_port = HttpDirectoryPort::new("http://127.0.0.1:4100", "acme", Vec::new(), Rec::new(body))
            .with_context(
                Context::new("co-2", "asg-2", 9, 4, Some("main".to_owned()), None)
                    .expect("new context"),
            );
        assert_ne!(old_port.scope_stamp(), new_port.scope_stamp());
        let started_old = old_port.scope_stamp();
        let old_outcome = run(old_port.list_directory());
        let switched = stamp_guard(&started_old, &new_port.scope_stamp(), old_outcome);
        assert!(matches!(switched, Err(ItError::Unavailable(_))));
        let started_new = new_port.scope_stamp();
        let fresh = stamp_guard(
            &started_new,
            &new_port.scope_stamp(),
            run(new_port.list_directory()),
        )
        .expect("fresh list");
        assert!(fresh.is_empty());
        let failed = stamp_guard(
            &started_new,
            &new_port.scope_stamp(),
            Err::<DirectoryData, _>(ItError::Invalid("x".into())),
        );
        assert!(matches!(failed, Err(ItError::Invalid(_))));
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

    struct Code {
        status: u16,
        body: String,
    }

    impl Transport for Code {
        fn get(&self, _url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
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

    struct Down;

    impl Transport for Down {
        fn get(&self, _url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
            Err("down".to_owned())
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("down".to_owned())
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("down".to_owned())
        }
    }

    fn ldaps_draft() -> DirConnectionDraft {
        DirConnectionDraft {
            name: "Main AD".to_owned(),
            provider: "active_directory".to_owned(),
            secret_profile: "ad-main".to_owned(),
            authority: "corp.example.com".to_owned(),
            ldap_url: "ldaps://directory.example.com:636".to_owned(),
            base_dn: "DC=example,DC=com".to_owned(),
            ..DirConnectionDraft::default()
        }
    }

    fn entra_draft() -> DirConnectionDraft {
        DirConnectionDraft {
            name: "Cloud directory".to_owned(),
            provider: "entra_id".to_owned(),
            secret_profile: "entra-main".to_owned(),
            authority: "entra.example.com".to_owned(),
            tenant_id: "tenant-123".to_owned(),
            ..DirConnectionDraft::default()
        }
    }

    #[test]
    fn connection_builder_ldaps_and_entra() {
        let data = sample_data();
        let ldaps = new_dir_connection(&data, &ldaps_draft()).expect("ldaps draft");
        assert_eq!(ldaps.id, None);
        assert_eq!(ldaps.expected_version, 0);
        assert_eq!(ldaps.mode, "ldaps");
        assert_eq!(ldaps.tenant_id, None);
        let value = ldaps.value();
        assert_eq!(value["expectedVersion"], 0);
        assert_eq!(value["config"]["mode"], "ldaps");
        assert_eq!(value["config"]["ldapUrl"], "ldaps://directory.example.com:636");
        assert!(value["config"].get("tenantId").is_none());
        assert!(value["config"].get("issuer").is_none());
        let entra = new_dir_connection(&data, &entra_draft()).expect("entra draft");
        assert_eq!(entra.mode, "oidc");
        assert_eq!(entra.ldap_url, None);
        let value = entra.value();
        assert_eq!(value["config"]["tenantId"], "tenant-123");
        assert!(value["config"].get("ldapUrl").is_none());
        assert!(value["config"].get("issuer").is_none());
        let mut edit = ldaps_draft();
        edit.id = Some("conn-1".to_owned());
        let edited = new_dir_connection(&data, &edit).expect("edit draft");
        assert_eq!(edited.id.as_deref(), Some("conn-1"));
        assert_eq!(edited.expected_version, 4);
    }

    #[test]
    fn connection_builder_rejects_fail_closed() {
        let data = sample_data();
        let mut denied = sample_data();
        denied.can_manage = false;
        assert!(new_dir_connection(&denied, &ldaps_draft()).is_none());
        let mut short_name = ldaps_draft();
        short_name.name = "A".to_owned();
        assert!(new_dir_connection(&data, &short_name).is_none());
        let mut bad_profile = ldaps_draft();
        bad_profile.secret_profile = "has space".to_owned();
        assert!(new_dir_connection(&data, &bad_profile).is_none());
        let mut short_authority = ldaps_draft();
        short_authority.authority = "ab".to_owned();
        assert!(new_dir_connection(&data, &short_authority).is_none());
        let mut plain_url = ldaps_draft();
        plain_url.ldap_url = "ldap://directory.example.com:389".to_owned();
        assert!(new_dir_connection(&data, &plain_url).is_none());
        let mut no_base = ldaps_draft();
        no_base.base_dn = "  ".to_owned();
        assert!(new_dir_connection(&data, &no_base).is_none());
        let mut no_tenant = entra_draft();
        no_tenant.tenant_id = String::new();
        assert!(new_dir_connection(&data, &no_tenant).is_none());
        let mut bad_tenant = entra_draft();
        bad_tenant.tenant_id = "tenant_123".to_owned();
        assert!(new_dir_connection(&data, &bad_tenant).is_none());
        let mut unknown = ldaps_draft();
        unknown.provider = "ldap".to_owned();
        assert!(new_dir_connection(&data, &unknown).is_none());
        let mut ghost = ldaps_draft();
        ghost.id = Some("conn-gone".to_owned());
        assert!(new_dir_connection(&data, &ghost).is_none());
    }

    #[test]
    fn connection_gates_match_server() {
        let data = sample_data();
        let conn = &data.connections[0];
        assert!(dir_can_test(&data, conn));
        assert!(dir_can_activate(&data, conn));
        assert!(dir_can_disable(&data, conn));
        let mut untested = sample_data();
        untested.connections[0].tested_version = Some(3);
        assert!(!dir_can_activate(&untested, &untested.connections[0].clone()));
        assert!(dir_can_test(&untested, &untested.connections[0].clone()));
        let mut no_manage = sample_data();
        no_manage.can_manage = false;
        assert!(!dir_can_test(&no_manage, conn));
        assert!(!dir_can_activate(&no_manage, conn));
        assert!(!dir_can_disable(&no_manage, conn));
        let mut v0 = sample_data();
        v0.connections[0].version = 0;
        assert!(!dir_can_test(&v0, &v0.connections[0].clone()));
        assert!(!dir_can_disable(&v0, &v0.connections[0].clone()));
    }

    #[test]
    fn connection_keys_stable_and_distinct() {
        let data = sample_data();
        let input = new_dir_connection(&data, &ldaps_draft()).expect("input");
        assert_eq!(dir_connection_key(&input), dir_connection_key(&input));
        let mut other = ldaps_draft();
        other.base_dn = "DC=other,DC=com".to_owned();
        let changed = new_dir_connection(&data, &other).expect("changed");
        assert_ne!(dir_connection_key(&input), dir_connection_key(&changed));
        let conn = &data.connections[0];
        assert_eq!(dir_test_key(conn), dir_test_key(conn));
        assert_ne!(dir_test_key(conn), dir_activate_key(conn));
        assert_ne!(dir_activate_key(conn), dir_disable_key(conn));
        assert_ne!(dir_test_key(conn), dir_disable_key(conn));
    }

    #[test]
    fn connection_parsers_fail_closed() {
        let saved = parse_connection_save(r#"{"id":"conn-2","version":1,"status":"draft"}"#)
            .expect("save receipt");
        assert_eq!(saved.id, "conn-2");
        assert_eq!(saved.version, 1);
        assert!(matches!(
            parse_connection_save(r#"{"data":{"id":"conn-2","version":1,"status":"draft"}}"#),
            Err(ItError::Uncertain(_))
        ));
        assert!(matches!(
            parse_connection_save(r#"{"id":"conn-2","version":1,"status":"active"}"#),
            Err(ItError::Uncertain(_))
        ));
        assert!(matches!(
            parse_connection_save(r#"{"id":"conn-2","version":0,"status":"draft"}"#),
            Err(ItError::Uncertain(_))
        ));
        let tested = parse_connection_test(
            r#"{"id":"conn-1","userCount":12,"groupCount":3,"status":"tested"}"#,
            "conn-1",
        )
        .expect("test receipt");
        assert_eq!(tested.users, 12);
        assert_eq!(tested.groups, 3);
        assert!(matches!(
            parse_connection_test(
                r#"{"id":"conn-9","userCount":12,"groupCount":3,"status":"tested"}"#,
                "conn-1"
            ),
            Err(ItError::Uncertain(_))
        ));
        assert!(matches!(
            parse_connection_test(
                r#"{"id":"conn-1","userCount":-1,"groupCount":3,"status":"tested"}"#,
                "conn-1"
            ),
            Err(ItError::Uncertain(_))
        ));
        let review = parse_connection_activate(
            r#"{"id":"rev-9","status":"pending","message":"Activation requires independent review."}"#,
        )
        .expect("activate receipt");
        assert_eq!(review.id, "rev-9");
        assert!(matches!(
            parse_connection_activate(r#"{"id":"conn-1","status":"active"}"#),
            Err(ItError::Uncertain(_))
        ));
        let disabled = parse_connection_disable(
            r#"{"id":"conn-1","status":"disabled"}"#,
            "conn-1",
        )
        .expect("disable receipt");
        assert_eq!(disabled.status, "disabled");
        assert!(matches!(
            parse_connection_disable(r#"{"id":"conn-1","status":"draft"}"#, "conn-1"),
            Err(ItError::Uncertain(_))
        ));
    }

    #[test]
    fn refresh_parser_bounds_count_to_inventory_cap() {
        let done = parse_refresh(r#"{"data":{"count":10000,"providerVersion":"p-9"}}"#)
            .expect("refresh at cap");
        assert_eq!(done.count, 10_000);
        assert_eq!(done.provider_version, "p-9");
        assert!(matches!(
            parse_refresh(r#"{"data":{"count":10001,"providerVersion":"p-9"}}"#),
            Err(ItError::Uncertain(_))
        ));
    }

    #[test]
    fn dir_revoked_matches_revoked_access_readback_set() {
        assert!(!dir_revoked(None));
        assert!(!dir_revoked(Some(&Ok(sample_data()))));
        assert!(dir_revoked(Some(&Err(ItError::Unauthorized))));
        assert!(dir_revoked(Some(&Err(ItError::Denied(
            "revoked".to_owned()
        )))));
        assert!(dir_revoked(Some(&Err(ItError::NotFound))));
        assert!(!dir_revoked(Some(&Err(ItError::Unavailable(
            "down".to_owned()
        )))));
        assert!(!dir_revoked(Some(&Err(ItError::Invalid(
            "bad".to_owned()
        )))));
        assert!(!dir_revoked(Some(&Err(ItError::Conflict(
            "stale".to_owned()
        )))));
        assert!(!dir_revoked(Some(&Err(ItError::Uncertain(
            "lost".to_owned()
        )))));
    }

    #[test]
    fn http_connection_save_shape_and_receipt() {
        let data = sample_data();
        let input = new_dir_connection(&data, &ldaps_draft()).expect("input");
        let rec = Rec::new(r#"{"id":"conn-2","version":1,"status":"draft"}"#);
        let port = HttpDirectoryPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone())
            .with_origin("https://acme.example.test");
        let key = dir_connection_key(&input);
        let done = run(port.save_connection(&input, &key)).expect("save");
        assert_eq!(done.id, "conn-2");
        assert_eq!(done.version, 1);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].1.ends_with("/iam/connections"));
        assert!(calls[0].2.contains("\"expectedVersion\":0"));
        assert!(calls[0].2.contains("\"provider\":\"active_directory\""));
        assert!(calls[0].2.contains("\"mode\":\"ldaps\""));
        assert!(calls[0].2.contains("\"secretProfile\":\"ad-main\""));
        assert!(!calls[0].2.contains("tenantId"));
        assert!(!calls[0].2.contains("issuer"));
        assert_eq!(calls[0].3, key);
        assert!(calls[0].4.contains("origin=https://acme.example.test;"));
        let rec2 = Rec::new(r#"{"id":"conn-3","version":1,"status":"draft"}"#);
        let port2 = HttpDirectoryPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec2.clone());
        let entra = new_dir_connection(&data, &entra_draft()).expect("entra");
        let done2 = run(port2.save_connection(&entra, &dir_connection_key(&entra))).expect("save entra");
        assert_eq!(done2.id, "conn-3");
        let calls2 = rec2.calls();
        assert!(calls2[0].2.contains("\"mode\":\"oidc\""));
        assert!(calls2[0].2.contains("\"tenantId\":\"tenant-123\""));
        assert!(!calls2[0].2.contains("ldapUrl"));
        assert!(!calls2[0].4.contains("origin="));
    }

    #[test]
    fn http_connection_test_activate_disable() {
        let data = sample_data();
        let conn = data.connections[0].clone();
        let rec = Rec::new(r#"{"id":"conn-1","userCount":12,"groupCount":3,"status":"tested"}"#);
        let port = HttpDirectoryPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        let key = dir_test_key(&conn);
        let done = run(port.test_connection(&conn, &key)).expect("test");
        assert_eq!(done.users, 12);
        assert_eq!(done.groups, 3);
        let calls = rec.calls();
        assert!(calls[0].1.ends_with("/iam/connections/conn-1/test"));
        assert!(calls[0].2.contains("\"expectedVersion\":4"));
        assert_eq!(calls[0].3, key);
        let rec2 = Rec::new(r#"{"id":"rev-9","status":"pending","message":"Activation requires independent review."}"#);
        let port2 = HttpDirectoryPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec2.clone());
        let review = run(port2.activate_connection(&conn, &dir_activate_key(&conn))).expect("activate");
        assert_eq!(review.id, "rev-9");
        assert!(rec2.calls()[0].1.ends_with("/iam/connections/conn-1/activate"));
        let rec3 = Rec::new(r#"{"id":"conn-1","status":"disabled"}"#);
        let port3 = HttpDirectoryPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec3.clone());
        let off = run(port3.disable_connection(&conn, &dir_disable_key(&conn))).expect("disable");
        assert_eq!(off.status, "disabled");
        assert!(rec3.calls()[0].1.ends_with("/iam/connections/conn-1/disable"));
    }

    #[test]
    fn http_connection_validation_stays_local() {
        let data = sample_data();
        let mut bad = new_dir_connection(&data, &ldaps_draft()).expect("input");
        bad.provider = "entra_id".to_owned();
        let rec = Rec::new(r#"{"id":"conn-2","version":1,"status":"draft"}"#);
        let port = HttpDirectoryPort::new("http://127.0.0.1:4100", "acme", Vec::new(), rec.clone());
        let err = run(port.save_connection(&bad, &dir_connection_key(&bad))).expect_err("mismatched mode");
        assert!(matches!(err, ItError::Invalid(_)));
        assert!(rec.calls().is_empty());
        let input = new_dir_connection(&data, &ldaps_draft()).expect("input");
        let err = run(port.save_connection(&input, "bad key")).expect_err("bad key");
        assert!(matches!(err, ItError::Invalid(_)));
        assert!(rec.calls().is_empty());
        let conn = data.connections[0].clone();
        let mut v0 = conn.clone();
        v0.version = 0;
        let err = run(port.test_connection(&v0, &dir_test_key(&v0))).expect_err("version zero");
        assert!(matches!(err, ItError::Invalid(_)));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn http_connection_denied_conflict_and_down() {
        let data = sample_data();
        let input = new_dir_connection(&data, &ldaps_draft()).expect("input");
        let key = dir_connection_key(&input);
        let denied = HttpDirectoryPort::new(
            "http://127.0.0.1:4100",
            "acme",
            Vec::new(),
            Code {
                status: 403,
                body: r#"{"error":{"code":"FORBIDDEN","message":"Directory manage permission is required."}}"#
                    .to_owned(),
            },
        );
        assert_eq!(
            run(denied.save_connection(&input, &key)),
            Err(ItError::Denied(
                "Directory manage permission is required.".to_owned()
            ))
        );
        let conflict = HttpDirectoryPort::new(
            "http://127.0.0.1:4100",
            "acme",
            Vec::new(),
            Code {
                status: 409,
                body: r#"{"error":{"code":"CONNECTION_CHANGED","message":"This connection changed. Refresh first."}}"#
                    .to_owned(),
            },
        );
        assert!(matches!(
            run(conflict.save_connection(&input, &key)),
            Err(ItError::Conflict(_))
        ));
        let down = HttpDirectoryPort::new("http://127.0.0.1:4100", "acme", Vec::new(), Down);
        assert!(matches!(
            run(down.save_connection(&input, &key)),
            Err(ItError::Uncertain(_))
        ));
    }
}


