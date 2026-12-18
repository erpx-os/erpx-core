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
    map_status, num_of, opt_text_of, stale_text, text_of,
};
use crate::directory::{DirReceipt, parse_job_receipt};
use crate::port::{ItError, format_millis};

const SIGN_IN_TEXT: &str = "Sign-in required — your session has expired, or this area is not open to your access. Sign in again, then try again. The resources also require the iam.read permission in a Company workspace.";
const STALE_TEXT: &str =
    "Your work context changed while loading. Reload, then review the resources again.";

pub type ResReceipt = DirReceipt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResPackage {
    pub id: String,
    pub person_id: String,
    pub package_id: String,
    pub package_revision: i64,
    pub source_kind: String,
    pub active: bool,
    pub created_at: i64,
    pub valid_until: Option<i64>,
    pub ended_at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResOperation {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub last_error: Option<String>,
    pub steps: usize,
    pub reviews_pending: i64,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourcesData {
    pub packages: Vec<ResPackage>,
    pub operations: Vec<ResOperation>,
}

impl ResourcesData {
    pub fn is_empty(&self) -> bool {
        self.packages.is_empty() && self.operations.is_empty()
    }

    pub fn active_count(&self) -> usize {
        self.packages.iter().filter(|item| item.active).count()
    }
}

pub type ResFut<'a, T> = Pin<Box<dyn Future<Output = Result<T, ItError>> + Send + 'a>>;

pub trait ResourcesPort: Send + Sync {
    fn list_resources<'a>(&'a self) -> ResFut<'a, ResourcesData>;
    fn retry_operation<'a>(&'a self, operation: &'a ResOperation, key: &'a str) -> ResFut<'a, ResReceipt> {
        let _ = (operation, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "resource work actions are not available on this access path".to_owned(),
            ))
        })
    }
    fn scope_stamp(&self) -> String {
        String::new()
    }
}

pub struct HttpResourcesPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
}

impl<T: Transport> HttpResourcesPort<T> {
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
            "{}/api/v1/holdings/{}/technology",
            self.base,
            escape(&self.slug)
        )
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
            .post(&format!("{}{suffix}", self.url()), &headers, body)
            .map_err(ItError::Uncertain)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }
}

impl<T: Transport + Send + Sync> ResourcesPort for HttpResourcesPort<T> {
    fn list_resources<'a>(&'a self) -> ResFut<'a, ResourcesData> {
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
            parse_resources(&reply.body)
        })
    }

    fn retry_operation<'a>(
        &'a self,
        operation: &'a ResOperation,
        key: &'a str,
    ) -> ResFut<'a, ResReceipt> {
        Box::pin(async move {
            check_operation(operation)?;
            check_key(key)?;
            let body =
                serde_json::json!({ "id": operation.id, "expectedVersion": operation.version })
                    .to_string();
            let reply = self.post("/provisioning/retry", &body, key)?;
            parse_job_receipt(&reply.body, &operation.id, "queued", "retry")
        })
    }

    fn scope_stamp(&self) -> String {
        HttpResourcesPort::scope_stamp(self)
    }
}

fn bad() -> ItError {
    ItError::Unavailable("invalid resources data".into())
}

fn arr_of<'a>(row: &'a Value, key: &str, max: usize) -> Option<&'a Vec<Value>> {
    let values = row.get(key)?.as_array()?;
    if values.len() > max {
        return None;
    }
    Some(values)
}

fn opt_num_of(row: &Value, key: &str) -> Option<Option<i64>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(_) => num_of(row, key, 0).map(Some),
    }
}

fn package_of(row: &Value) -> Option<ResPackage> {
    Some(ResPackage {
        id: ident_of(row, "id")?,
        person_id: ident_of(row, "person_id")?,
        package_id: ident_of(row, "package_id")?,
        package_revision: num_of(row, "package_revision", 1)?,
        source_kind: text_of(row, "source_kind", 64)?,
        active: bool_of(row, "active")?,
        created_at: num_of(row, "created_at", 0)?,
        valid_until: opt_num_of(row, "valid_until")?,
        ended_at: opt_num_of(row, "ended_at")?,
    })
}

fn steps_of(row: &Value) -> Option<usize> {
    match row.get("steps") {
        None | Some(Value::Null) => Some(0),
        Some(value) => Some(value.as_array()?.len()),
    }
}

fn operation_of(row: &Value) -> Option<ResOperation> {
    let steps = steps_of(row)?;
    if steps > 1000 {
        return None;
    }
    Some(ResOperation {
        id: ident_of(row, "id")?,
        status: text_of(row, "status", 64)?,
        version: num_of(row, "version", 0)?,
        last_error: opt_text_of(row, "last_error", 2000)?,
        steps,
        reviews_pending: num_of(row, "reviewsPending", 0)?,
        created_at: num_of(row, "created_at", 0)?,
    })
}

pub fn parse_resources(body: &str) -> Result<ResourcesData, ItError> {
    let data = data_of(body)?;
    let mut packages = Vec::new();
    let mut seen_packages = BTreeSet::new();
    for row in arr_of(&data, "applications", 1000).ok_or_else(bad)? {
        let package = package_of(row).ok_or_else(bad)?;
        if !seen_packages.insert(package.id.clone()) {
            return Err(bad());
        }
        packages.push(package);
    }
    let mut operations = Vec::new();
    let mut seen_operations = BTreeSet::new();
    for row in arr_of(&data, "operations", 200).ok_or_else(bad)? {
        let operation = operation_of(row).ok_or_else(bad)?;
        if !seen_operations.insert(operation.id.clone()) {
            return Err(bad());
        }
        operations.push(operation);
    }
    Ok(ResourcesData {
        packages,
        operations,
    })
}

fn check_version(version: i64) -> Result<(), ItError> {
    if !(1..=MAX_SAFE).contains(&version) {
        return Err(ItError::Invalid(
            "resource version is out of range; reload the resources".into(),
        ));
    }
    Ok(())
}

fn check_operation(operation: &ResOperation) -> Result<(), ItError> {
    if !ident(&operation.id) {
        return Err(ItError::Invalid("resource operation id is invalid".into()));
    }
    check_version(operation.version)
}

fn check_key(key: &str) -> Result<(), ItError> {
    if !valid_command_key(key) {
        return Err(ItError::Invalid("idempotency key is invalid".into()));
    }
    Ok(())
}

pub fn res_retry_key(operation: &ResOperation) -> String {
    let version = operation.version.to_string();
    command_key("it-resources-retry", &[&operation.id, &version])
}

pub fn res_can_retry(operation: &ResOperation) -> bool {
    operation.version >= 1
        && matches!(operation.status.as_str(), "retry" | "blocked")
        && matches!(
            operation.last_error.as_deref(),
            Some("FRESH_MFA_REQUIRED" | "PROVISIONING_RETRY_REQUIRED")
        )
}

pub fn resources_grant(data: Option<&Result<ResourcesData, ItError>>) -> crate::screens::Grant {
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
enum ResAttempt {
    Retry(ResOperation, String),
}

impl ResAttempt {
    fn key(&self) -> &str {
        match self {
            ResAttempt::Retry(_, key) => key,
        }
    }
}

#[allow(non_snake_case)]
pub fn ResourcesList(port: Arc<dyn ResourcesPort>, holding_slug: String) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = p.scope_stamp();
            let outcome = p.list_resources().await;
            if stamp != p.scope_stamp() {
                Err(stale())
            } else {
                outcome
            }
        }
    });
    let got_list = list.read();
    let data: Option<ResourcesData> = (*got_list).as_ref().and_then(|r| r.as_ref().ok()).cloned();
    let list_error = (*got_list).as_ref().and_then(|r| r.as_ref().err()).cloned();
    let waiting = (*got_list).is_none();
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let attempt = use_signal(|| None::<ResAttempt>);
    let notice = use_signal(|| None::<String>);
    let failed = use_signal(|| None::<ItError>);
    let write_port = port.clone();
    let trans = use_resource(move || {
        let p = write_port.clone();
        async move {
            let current = attempt.read().clone();
            match current {
                Some(ResAttempt::Retry(operation, key)) => Some((
                    key.clone(),
                    p.retry_operation(&operation, &key)
                        .await
                        .map(|receipt| format!("Operation {} is {} again.", receipt.id, receipt.status)),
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
    rsx! {
        div { class: "it-root",
            style { "{CSS}" }
            {head("Resources", &format!("IT · {holding_slug}"))}
            p { class: "it-muted",
                "Applied access packages and provisioning operations in your Company scope. Reading needs iam.read; retry needs iam.directory.apply and fresh MFA, and only an interrupted operation can resume."
            }
            if let Some(notice_text) = &notice_now {
                p { class: "it-muted", role: "status", "{notice_text}" }
            }
            if let Some(error) = &failed_now {
                {fail_block(error, check_write, SIGN_IN_TEXT, "That resource record was not found.")}
            }
            if let Some(page) = &data {
                div { class: "it-tiles",
                    div { class: "it-tile",
                        span { class: "it-tile-label", "Applied packages" }
                        span { class: "it-tile-value", "{page.packages.len()}" }
                        span { class: "it-tile-caption", "{page.active_count()} active" }
                    }
                    div { class: "it-tile",
                        span { class: "it-tile-label", "Provisioning operations" }
                        span { class: "it-tile-value", "{page.operations.len()}" }
                        span { class: "it-tile-caption",
                            "{page.operations.iter().filter(|op| res_can_retry(op)).count()} can resume"
                        }
                    }
                }
            }
            section { class: "it-card", aria_label: "Applied packages",
                h2 { class: "it-h2", "Applied packages" }
                if waiting {
                    p { class: "it-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list, SIGN_IN_TEXT, "That resource record was not found.")}
                }
                if let Some(page) = &data {
                    if page.packages.is_empty() {
                        div { class: "it-empty",
                            p { class: "it-empty-title", "No applied packages" }
                            p { class: "it-muted", "No access packages are applied in your scope." }
                        }
                    }
                    div { class: "it-rows",
                        for package in page.packages.clone() {
                            div { class: "it-row", key: "{package.id}",
                                span {
                                    span { class: "it-row-title", "{package.package_id}" }
                                    span { class: "it-row-sub", "Person {package.person_id} · {package.source_kind} · revision {package.package_revision}" }
                                }
                                span { class: "it-row-amount",
                                    if package.active { "Active" } else { "Ended" }
                                }
                            }
                        }
                    }
                }
            }
            if data.is_some() {
                section { class: "it-card", aria_label: "Provisioning operations",
                    h2 { class: "it-h2", "Provisioning operations" }
                    if page_empty(&data) {
                        div { class: "it-empty",
                            p { class: "it-empty-title", "No provisioning operations" }
                            p { class: "it-muted", "No provisioning operations are visible in your scope." }
                        }
                    }
                    match &data {
                        Some(page) => rsx! {
                            div { class: "it-rows",
                                for operation in page.operations.clone() {
                                    {
                                        let item = operation.clone();
                                        let can_retry = res_can_retry(&item);
                                        let retry_item = item.clone();
                                        let retry_attempt = attempt;
                                        let retry_notice = notice;
                                        let retry_failed = failed;
                                        rsx! {
                                            div { class: "it-row", key: "{item.id}",
                                                span {
                                                    span { class: "it-row-title", "{item.status}" }
                                                    span { class: "it-row-sub", "Version {item.version} · {item.steps} steps · {item.reviews_pending} reviews pending" }
                                                }
                                                span { class: "it-row-amount", "{format_millis(item.created_at)}" }
                                                if can_retry {
                                                    button {
                                                        class: "it-btn it-btn-ghost",
                                                        disabled: busy,
                                                        onclick: move |_| {
                                                            let key = res_retry_key(&retry_item);
                                                            let mut a = retry_attempt;
                                                            a.set(Some(ResAttempt::Retry(retry_item.clone(), key)));
                                                            let mut m = retry_notice;
                                                            m.set(None);
                                                            let mut f = retry_failed;
                                                            f.set(None);
                                                        },
                                                        "Retry"
                                                    }
                                                }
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

fn page_empty(data: &Option<ResourcesData>) -> bool {
    data.as_ref().is_none_or(|page| page.operations.is_empty())
}



