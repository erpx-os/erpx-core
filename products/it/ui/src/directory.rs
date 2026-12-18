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
use crate::port::{ItError, format_millis};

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
}

impl DirAttempt {
    fn key(&self) -> &str {
        match self {
            DirAttempt::Retry(_, key) | DirAttempt::Cancel(_, key) | DirAttempt::Refresh(_, key) => {
                key
            }
        }
    }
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
                        .map(|receipt| format!("Directory job {} is {} again.", receipt.id, receipt.status)),
                )),
                Some(DirAttempt::Cancel(job, key)) => Some((
                    key.clone(),
                    p.cancel_job(&job, &key)
                        .await
                        .map(|receipt| format!("Directory job {} is now {}.", receipt.id, receipt.status)),
                )),
                Some(DirAttempt::Refresh(connection, key)) => Some((
                    key.clone(),
                    p.refresh_connection(&connection, &key)
                        .await
                        .map(|done| {
                            format!(
                                "Refreshed {}: {} objects ({})",
                                connection.id, done.count, done.provider_version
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
        if came_key != current.key() {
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
                "Directory connections, recent directory work and lifecycle cases in your Company scope. Reading needs iam.read; refresh and cancel need iam.directory.manage, retry needs iam.directory.apply, and review stays with its own permission."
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
                                    }
                                }
                            }
                        }
                    }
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


