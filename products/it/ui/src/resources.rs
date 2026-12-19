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
use crate::port::{ItError, format_millis, parse_local_millis, people_text_ok};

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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResProvisioning {
    pub engagement_ids: Vec<String>,
    pub source_kind: String,
    pub package_id: Option<String>,
    pub revision: Option<i64>,
    pub exclude: Vec<String>,
    pub valid_until: i64,
    pub restore_access: bool,
    pub revoke_only: bool,
    pub revoke_application_ids: Vec<String>,
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResDraft {
    pub engagement_ids: Vec<String>,
    pub source_kind: String,
    pub package_id: String,
    pub revision: Option<i64>,
    pub exclude: Vec<String>,
    pub valid_until: i64,
    pub restore_access: bool,
    pub revoke_only: bool,
    pub revoke_application_ids: Vec<String>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResEmployee {
    pub id: String,
    pub name: String,
    pub package_name: String,
    pub revision: i64,
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub retained: Vec<String>,
    pub reviews: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResPreview {
    pub token: String,
    pub employees: Vec<ResEmployee>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResApply {
    pub id: String,
    pub status: String,
    pub reviews: usize,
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
    fn preview_provisioning<'a>(
        &'a self,
        input: &'a ResProvisioning,
    ) -> ResFut<'a, ResPreview> {
        let _ = input;
        Box::pin(async {
            Err(ItError::Invalid(
                "resource work actions are not available on this access path".to_owned(),
            ))
        })
    }
    fn apply_provisioning<'a>(
        &'a self,
        input: &'a ResProvisioning,
        token: &'a str,
        key: &'a str,
    ) -> ResFut<'a, ResApply> {
        let _ = (input, token, key);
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

    fn preview_provisioning<'a>(
        &'a self,
        input: &'a ResProvisioning,
    ) -> ResFut<'a, ResPreview> {
        Box::pin(async move {
            check_input(input)?;
            let body = input_body(input, None);
            let reply = self.post("/provisioning/preview", &body, &res_preview_key(input))?;
            parse_res_preview(&reply.body)
        })
    }

    fn apply_provisioning<'a>(
        &'a self,
        input: &'a ResProvisioning,
        token: &'a str,
        key: &'a str,
    ) -> ResFut<'a, ResApply> {
        Box::pin(async move {
            check_input(input)?;
            check_token(token)?;
            check_key(key)?;
            let body = input_body(input, Some(token));
            let reply = self.post("/provisioning/apply", &body, key)?;
            parse_res_apply(&reply.body)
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

fn id180(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 180
        && !value.chars().any(char::is_control)
}

fn dedup_ids(values: &[String], max_chars: usize) -> Option<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for value in values {
        let trimmed = value.trim();
        if trimmed.is_empty()
            || trimmed.chars().count() > max_chars
            || trimmed.chars().any(char::is_control)
        {
            return None;
        }
        if !out.iter().any(|seen| seen == trimmed) {
            out.push(trimmed.to_owned());
        }
    }
    Some(out)
}

pub fn new_res_provisioning(
    data: &ResourcesData,
    draft: &ResDraft,
) -> Option<ResProvisioning> {
    let engagement_ids = dedup_ids(&draft.engagement_ids, 180)?;
    if engagement_ids.is_empty() || engagement_ids.len() > 100 {
        return None;
    }
    let (package_id, revision) = match draft.source_kind.as_str() {
        "position" => (None, None),
        "supplemental" => {
            let package_id = draft.package_id.trim();
            if !id180(package_id) {
                return None;
            }
            let revision = draft.revision.filter(|value| (1..=MAX_SAFE).contains(value))?;
            (Some(package_id.to_owned()), Some(revision))
        }
        _ => return None,
    };
    let exclude = dedup_ids(&draft.exclude, 500)?;
    if exclude.len() > 100 {
        return None;
    }
    if !(1..=MAX_SAFE).contains(&draft.valid_until) {
        return None;
    }
    let revoke_application_ids = dedup_ids(&draft.revoke_application_ids, 180)?;
    if revoke_application_ids.len() > 100
        || revoke_application_ids
            .iter()
            .any(|id| !data.packages.iter().any(|package| &package.id == id))
    {
        return None;
    }
    if draft.revoke_only && revoke_application_ids.is_empty() {
        return None;
    }
    let reason = draft.reason.trim().to_owned();
    if !people_text_ok(&reason, 3, 1000) {
        return None;
    }
    Some(ResProvisioning {
        engagement_ids,
        source_kind: draft.source_kind.clone(),
        package_id,
        revision,
        exclude,
        valid_until: draft.valid_until,
        restore_access: draft.restore_access,
        revoke_only: draft.revoke_only,
        revoke_application_ids,
        reason,
    })
}

pub fn res_provisioning_ready(input: &ResProvisioning) -> bool {
    check_input(input).is_ok()
}

fn check_token(token: &str) -> Result<(), ItError> {
    if token.is_empty() || token.chars().count() > 512 || token.chars().any(char::is_control) {
        return Err(ItError::Invalid("preview token is invalid".into()));
    }
    Ok(())
}

fn check_input(input: &ResProvisioning) -> Result<(), ItError> {
    let invalid = |text: &str| ItError::Invalid(text.to_owned());
    if input.engagement_ids.is_empty()
        || input.engagement_ids.len() > 100
        || input.engagement_ids.iter().any(|id| !id180(id))
    {
        return Err(invalid("engagement ids are invalid"));
    }
    let mut seen = BTreeSet::new();
    if input.engagement_ids.iter().any(|id| !seen.insert(id.clone())) {
        return Err(invalid("engagement ids are invalid"));
    }
    match input.source_kind.as_str() {
        "position" => {
            if input.package_id.is_some() || input.revision.is_some() {
                return Err(invalid("position provisioning takes no package"));
            }
        }
        "supplemental" => {
            let package_ok = input
                .package_id
                .as_deref()
                .is_some_and(id180);
            let revision_ok = input
                .revision
                .is_some_and(|value| (1..=MAX_SAFE).contains(&value));
            if !package_ok || !revision_ok {
                return Err(invalid("supplemental package is invalid"));
            }
        }
        _ => return Err(invalid("provisioning source is invalid")),
    }
    if input.exclude.len() > 100
        || input
            .exclude
            .iter()
            .any(|id| id.is_empty() || id.chars().count() > 500 || id.chars().any(char::is_control))
    {
        return Err(invalid("provisioning exclusions are invalid"));
    }
    if !(1..=MAX_SAFE).contains(&input.valid_until) {
        return Err(invalid("provisioning validity is out of range; choose a later date"));
    }
    if input.revoke_application_ids.len() > 100
        || input
            .revoke_application_ids
            .iter()
            .any(|id| !id180(id))
    {
        return Err(invalid("revoke applications are invalid"));
    }
    if input.revoke_only && input.revoke_application_ids.is_empty() {
        return Err(invalid("revoke-only provisioning needs an application"));
    }
    if !people_text_ok(&input.reason, 3, 1000) {
        return Err(invalid("provisioning reason needs 3 to 1,000 characters"));
    }
    Ok(())
}

fn input_body(input: &ResProvisioning, token: Option<&str>) -> String {
    let mut body = serde_json::json!({
        "engagementIds": input.engagement_ids,
        "sourceKind": input.source_kind,
        "packageId": input.package_id,
        "revision": input.revision,
        "exclude": input.exclude,
        "validUntil": input.valid_until,
        "restoreAccess": input.restore_access,
        "revokeOnly": input.revoke_only,
        "revokeApplicationIds": input.revoke_application_ids,
        "reason": input.reason,
    });
    if let Some(token) = token {
        body["previewToken"] = Value::String(token.to_owned());
    }
    body.to_string()
}

fn input_key_parts(input: &ResProvisioning) -> Vec<String> {
    let mut parts = vec![
        input.source_kind.clone(),
        input.package_id.clone().unwrap_or_default(),
        input
            .revision
            .map(|value| value.to_string())
            .unwrap_or_default(),
        input.valid_until.to_string(),
        input.restore_access.to_string(),
        input.revoke_only.to_string(),
        input.reason.clone(),
    ];
    parts.extend(input.engagement_ids.iter().cloned());
    parts.extend(input.exclude.iter().cloned());
    parts.extend(input.revoke_application_ids.iter().cloned());
    parts
}

pub fn res_preview_key(input: &ResProvisioning) -> String {
    let parts = input_key_parts(input);
    let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
    command_key("it-resources-provisioning-preview", &refs)
}

pub fn res_apply_key(input: &ResProvisioning, token: &str) -> String {
    let mut parts = input_key_parts(input);
    parts.push(token.to_owned());
    let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
    command_key("it-resources-provisioning-apply", &refs)
}

fn preview_bad() -> ItError {
    ItError::Unavailable("invalid provisioning preview".into())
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

fn employee_of(row: &Value) -> Option<ResEmployee> {
    Some(ResEmployee {
        id: text_of(row, "id", 512)?,
        name: text_of(row, "name", 512).unwrap_or_default(),
        package_name: text_of(row, "packageName", 512).unwrap_or_default(),
        revision: num_of(row, "revision", 0)?,
        added: str_arr(row, "added", 1000)?,
        removed: str_arr(row, "removed", 1000)?,
        retained: str_arr(row, "retained", 1000)?,
        reviews: num_of(row, "reviews", 0)?,
    })
}

pub fn parse_res_preview(body: &str) -> Result<ResPreview, ItError> {
    let data = data_of(body)?;
    let token = text_of(&data, "token", 512).ok_or_else(preview_bad)?;
    let mut employees = Vec::new();
    let mut seen = BTreeSet::new();
    for row in arr_of(&data, "employees", 1000).ok_or_else(preview_bad)? {
        let employee = employee_of(row).ok_or_else(preview_bad)?;
        if !seen.insert(employee.id.clone()) {
            return Err(preview_bad());
        }
        employees.push(employee);
    }
    Ok(ResPreview {
        token,
        employees,
        warnings: str_arr(&data, "warnings", 100).ok_or_else(preview_bad)?,
    })
}

fn apply_uncertain() -> ItError {
    ItError::Uncertain(
        "apply result could not be read; reload the resources before trying again".into(),
    )
}

pub fn parse_res_apply(body: &str) -> Result<ResApply, ItError> {
    let data = data_of(body).map_err(|_| apply_uncertain())?;
    let id = text_of(&data, "id", 200).ok_or_else(apply_uncertain)?;
    if data.get("status").and_then(Value::as_str) != Some("queued") {
        return Err(apply_uncertain());
    }
    let reviews = data
        .get("reviews")
        .and_then(Value::as_array)
        .filter(|items| items.len() <= 10_000)
        .ok_or_else(apply_uncertain)?;
    if reviews
        .iter()
        .any(|item| item.as_str().is_none_or(|text| text.is_empty() || text.len() > 512 || text.chars().any(char::is_control)))
    {
        return Err(apply_uncertain());
    }
    Ok(ResApply {
        id,
        status: "queued".to_owned(),
        reviews: reviews.len(),
    })
}

pub fn resources_grant(data: Option<&Result<ResourcesData, ItError>>) -> crate::screens::Grant {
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
enum ResAttempt {
    Retry(ResOperation, String),
    Preview(ResProvisioning, String),
    Apply(ResProvisioning, String, String),
}

impl ResAttempt {
    fn key(&self) -> &str {
        match self {
            ResAttempt::Retry(_, key) => key,
            ResAttempt::Preview(_, key) => key,
            ResAttempt::Apply(_, _, key) => key,
        }
    }
}

#[derive(Clone, PartialEq)]
enum ResOutcome {
    Notice(String),
    Preview(ResProvisioning, ResPreview),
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
    let held = use_signal(|| None::<(ResProvisioning, ResPreview)>);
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
                        .map(|receipt| {
                            ResOutcome::Notice(format!(
                                "Operation {} is {} again.",
                                receipt.id, receipt.status
                            ))
                        }),
                )),
                Some(ResAttempt::Preview(input, key)) => Some((
                    key.clone(),
                    p.preview_provisioning(&input)
                        .await
                        .map(|preview| ResOutcome::Preview(input.clone(), preview)),
                )),
                Some(ResAttempt::Apply(input, token, key)) => Some((
                    key.clone(),
                    p.apply_provisioning(&input, &token, &key)
                        .await
                        .map(|done| {
                            ResOutcome::Notice(format!(
                                "Provisioning operation {} is queued with {} independent review(s). Fresh MFA was verified for this submission.",
                                done.id, done.reviews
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
            Ok(ResOutcome::Notice(text)) => {
                let mut h = held;
                h.set(None);
                let mut m = notice;
                m.set(Some(text));
                let mut r = list;
                r.restart();
            }
            Ok(ResOutcome::Preview(input, preview)) => {
                let mut h = held;
                h.set(Some((input, preview)));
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
    let engagements = use_signal(String::new);
    let source_kind = use_signal(|| "position".to_owned());
    let package_id = use_signal(String::new);
    let revision = use_signal(String::new);
    let exclude = use_signal(String::new);
    let valid_until = use_signal(String::new);
    let restore_access = use_signal(|| false);
    let revoke_only = use_signal(|| false);
    let revoke_ids = use_signal(Vec::<String>::new);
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
    let lines = |text: &str| -> Vec<String> {
        text.lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(ToOwned::to_owned)
            .collect()
    };
    let draft = ResDraft {
        engagement_ids: lines(&engagements.read()),
        source_kind: source_kind.read().clone(),
        package_id: package_id.read().clone(),
        revision: revision.read().trim().parse::<i64>().ok(),
        exclude: lines(&exclude.read()),
        valid_until: parse_local_millis(&valid_until.read()).unwrap_or(0),
        restore_access: *restore_access.read(),
        revoke_only: *revoke_only.read(),
        revoke_application_ids: revoke_ids.read().clone(),
        reason: reason.read().clone(),
    };
    let built_now = data.as_ref().and_then(|page| new_res_provisioning(page, &draft));
    let held_now = held.read().clone();
    rsx! {
        div { class: "it-root",
            style { "{CSS}" }
            {head("Resources", &format!("IT · {holding_slug}"))}
            p { class: "it-muted",
                "Applied access packages and provisioning operations in your Company scope. Reading needs iam.read; previewing, applying and retrying provisioning need iam.directory.apply, applying and retrying also need fresh MFA, and only an interrupted operation can resume."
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
            if let Some(page) = &data {
                section { class: "it-card", aria_label: "Provision access",
                    h2 { class: "it-h2", "Preview and apply provisioning" }
                    {provisioning_form(page, engagements, source_kind, package_id, revision, exclude, valid_until, restore_access, revoke_only, revoke_ids, reason, attempt, notice, failed, touch, busy, built_now.clone(), held_now.clone())}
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

#[allow(clippy::too_many_arguments)]
fn provisioning_form(
    page: &ResourcesData,
    engagements: Signal<String>,
    source_kind: Signal<String>,
    package_id: Signal<String>,
    revision: Signal<String>,
    exclude: Signal<String>,
    valid_until: Signal<String>,
    restore_access: Signal<bool>,
    revoke_only: Signal<bool>,
    revoke_ids: Signal<Vec<String>>,
    reason: Signal<String>,
    attempt: Signal<Option<ResAttempt>>,
    notice: Signal<Option<String>>,
    failed: Signal<Option<ItError>>,
    touch: Callback<()>,
    busy: bool,
    built: Option<ResProvisioning>,
    held: Option<(ResProvisioning, ResPreview)>,
) -> Element {
    let engagements_text = engagements.read().clone();
    let source_text = source_kind.read().clone();
    let package_text = package_id.read().clone();
    let revision_text = revision.read().clone();
    let exclude_text = exclude.read().clone();
    let valid_text = valid_until.read().clone();
    let restore_now = *restore_access.read();
    let revoke_only_now = *revoke_only.read();
    let revoke_now = revoke_ids.read().clone();
    let reason_text = reason.read().clone();
    let package_rows: Vec<String> = page
        .packages
        .iter()
        .map(|item| item.package_id.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let preview_attempt = attempt;
    let preview_notice = notice;
    let preview_failed = failed;
    let apply_attempt = attempt;
    let apply_notice = notice;
    let apply_failed = failed;
    let held_apply = held.clone();
    rsx! {
        p { class: "it-muted", "Preview first: the reviewed employee and resource changes are bound to a token. Previewing and applying need iam.directory.apply in your Company scope; applying also needs fresh MFA and rechecks the token." }
        label { class: "it-form-label",
            "Engagements"
            textarea {
                class: "it-search-input",
                rows: "3",
                value: "{engagements_text}",
                placeholder: "One engagement ID per line",
                aria_label: "Engagement IDs",
                disabled: busy,
                oninput: move |evt| {
                    touch.call(());
                    let mut e = engagements;
                    e.set(evt.value());
                },
            }
        }
        label { class: "it-form-label",
            "Source"
            select {
                class: "it-select",
                value: "{source_text}",
                aria_label: "Provisioning source",
                disabled: busy,
                onchange: move |evt| {
                    touch.call(());
                    let mut s = source_kind;
                    s.set(evt.value());
                },
                option { value: "position", "Position" }
                option { value: "supplemental", "Supplemental package" }
            }
        }
        if source_text == "supplemental" {
            if package_rows.is_empty() {
                label { class: "it-form-label",
                    "Package ID"
                    input {
                        class: "it-search-input",
                        r#type: "text",
                        value: "{package_text}",
                        placeholder: "Supplemental package ID",
                        aria_label: "Supplemental package ID",
                        disabled: busy,
                        oninput: move |evt| {
                            touch.call(());
                            let mut p = package_id;
                            p.set(evt.value());
                        },
                    }
                }
            }
            if !package_rows.is_empty() {
                label { class: "it-form-label",
                    "Package"
                    select {
                        class: "it-select",
                        value: "{package_text}",
                        aria_label: "Supplemental package",
                        disabled: busy,
                        onchange: move |evt| {
                            touch.call(());
                            let mut p = package_id;
                            p.set(evt.value());
                        },
                        option { value: "", "Choose package" }
                        for package in package_rows.clone() {
                            option { key: "{package}", value: "{package}", "{package}" }
                        }
                    }
                }
            }
            label { class: "it-form-label",
                "Package revision"
                input {
                    class: "it-search-input",
                    r#type: "number",
                    value: "{revision_text}",
                    placeholder: "Applied package revision",
                    aria_label: "Supplemental package revision",
                    disabled: busy,
                    oninput: move |evt| {
                        touch.call(());
                        let mut r = revision;
                        r.set(evt.value());
                    },
                }
            }
        }
        label { class: "it-form-label",
            "Exclude"
            textarea {
                class: "it-search-input",
                rows: "2",
                value: "{exclude_text}",
                placeholder: "One exclusion per line (optional)",
                aria_label: "Provisioning exclusions",
                disabled: busy,
                oninput: move |evt| {
                    touch.call(());
                    let mut e = exclude;
                    e.set(evt.value());
                },
            }
        }
        label { class: "it-form-label",
            "Valid until"
            input {
                class: "it-search-input",
                r#type: "datetime-local",
                value: "{valid_text}",
                aria_label: "Provisioning valid until",
                disabled: busy,
                onchange: move |evt| {
                    touch.call(());
                    let mut v = valid_until;
                    v.set(evt.value());
                },
            }
        }
        label { class: "it-form-label",
            input {
                r#type: "checkbox",
                checked: restore_now,
                aria_label: "Restore access after HR placement",
                disabled: busy,
                onchange: move |evt| {
                    touch.call(());
                    let mut r = restore_access;
                    r.set(evt.value() == "true");
                },
            }
            " Restore access after HR placement"
        }
        label { class: "it-form-label",
            input {
                r#type: "checkbox",
                checked: revoke_only_now,
                aria_label: "Revoke only",
                disabled: busy,
                onchange: move |evt| {
                    touch.call(());
                    let mut r = revoke_only;
                    r.set(evt.value() == "true");
                },
            }
            " Revoke only"
        }
        if page.packages.is_empty() {
            p { class: "it-muted", "No applied packages are visible to revoke." }
        }
        if !page.packages.is_empty() {
            p { class: "it-muted", "Applications to revoke" }
            for application in page.packages.clone() {
                label { class: "it-form-label", key: "{application.id}",
                    input {
                        r#type: "checkbox",
                        checked: revoke_now.contains(&application.id),
                        aria_label: "Revoke {application.package_id}",
                        disabled: busy,
                        onchange: move |evt| {
                            touch.call(());
                            let mut list = revoke_ids.read().clone();
                            if evt.value() == "true" {
                                if !list.contains(&application.id) {
                                    list.push(application.id.clone());
                                }
                            } else {
                                list.retain(|id| id != &application.id);
                            }
                            let mut r = revoke_ids;
                            r.set(list);
                        },
                    }
                    " {application.package_id} · person {application.person_id} · revision {application.package_revision}"
                }
            }
        }
        label { class: "it-form-label",
            "Reason"
            textarea {
                class: "it-search-input",
                rows: "3",
                value: "{reason_text}",
                placeholder: "Why is this access being provisioned?",
                aria_label: "Provisioning reason",
                disabled: busy,
                oninput: move |evt| {
                    touch.call(());
                    let mut r = reason;
                    r.set(evt.value());
                },
            }
        }
        p { class: "it-muted", "A reason of 3 to 1,000 characters is required. Previewing changes nothing; applying queues the operation and sends ERPX role grants for independent review." }
        div { class: "it-action-row",
            button {
                class: "it-btn",
                disabled: busy || built.is_none(),
                onclick: move |_| {
                    let Some(input) = built.clone() else {
                        return;
                    };
                    let key = res_preview_key(&input);
                    let mut a = preview_attempt;
                    a.set(Some(ResAttempt::Preview(input, key)));
                    let mut m = preview_notice;
                    m.set(None);
                    let mut f = preview_failed;
                    f.set(None);
                },
                "Preview provisioning"
            }
        }
        if let Some((input, preview)) = &held {
            div { class: "it-card",
                p { class: "it-related-title", "Previewed provisioning" }
                if preview.employees.is_empty() {
                    p { class: "it-muted", "No employees are affected by this preview." }
                }
                for employee in preview.employees.clone() {
                    div { class: "it-row", key: "{employee.id}",
                        span {
                            span { class: "it-row-title",
                                if employee.name.is_empty() { "{employee.id}" }
                                if !employee.name.is_empty() { "{employee.name}" }
                            }
                            span { class: "it-row-sub",
                                "{employee.package_name} · revision {employee.revision} · {employee.reviews} review(s)"
                            }
                        }
                    }
                    if !employee.added.is_empty() {
                        p { class: "it-muted", "Added: {employee.added.join(\"; \")}" }
                    }
                    if !employee.removed.is_empty() {
                        p { class: "it-muted", "Removed: {employee.removed.join(\"; \")}" }
                    }
                    if !employee.retained.is_empty() {
                        p { class: "it-muted", "Retained: {employee.retained.join(\"; \")}" }
                    }
                }
                for warning in preview.warnings.clone() {
                    p { class: "it-muted", role: "status", "Warning: {warning}" }
                }
                div { class: "it-action-row",
                    button {
                        class: "it-btn",
                        disabled: busy || !res_provisioning_ready(input),
                        onclick: move |_| {
                            let Some((held_input, held_preview)) = held_apply.clone() else {
                                return;
                            };
                            let key = res_apply_key(&held_input, &held_preview.token);
                            let mut a = apply_attempt;
                            a.set(Some(ResAttempt::Apply(held_input, held_preview.token.clone(), key)));
                            let mut m = apply_notice;
                            m.set(None);
                            let mut f = apply_failed;
                            f.set(None);
                        },
                        "Apply provisioning"
                    }
                }
            }
        }
    }
}

fn page_empty(data: &Option<ResourcesData>) -> bool {
    data.as_ref().is_none_or(|page| page.operations.is_empty())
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
        fail: bool,
    }

    impl Rec {
        fn new(status: u16, body: &str) -> Self {
            Self {
                log: Arc::new(std::sync::Mutex::new(Vec::new())),
                status,
                body: body.to_owned(),
                fail: false,
            }
        }

        fn down() -> Self {
            Self {
                log: Arc::new(std::sync::Mutex::new(Vec::new())),
                status: 200,
                body: String::new(),
                fail: true,
            }
        }

        fn calls(&self) -> Vec<(String, String, String, String)> {
            self.log.lock().expect("log lock").clone()
        }
    }

    impl Transport for Rec {
        fn get(&self, _url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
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
            if self.fail {
                return Err("transport down".to_owned());
            }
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

    fn http(rec: Rec) -> HttpResourcesPort<Rec> {
        HttpResourcesPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("authorization".to_owned(), "Bearer test".to_owned())],
            rec,
        )
    }

    fn sample_data() -> ResourcesData {
        ResourcesData {
            packages: vec![ResPackage {
                id: "app-1".to_owned(),
                person_id: "person-1".to_owned(),
                package_id: "pkg-1".to_owned(),
                package_revision: 2,
                source_kind: "position".to_owned(),
                active: true,
                created_at: 1000,
                valid_until: None,
                ended_at: None,
            }],
            operations: Vec::new(),
        }
    }

    fn sample_draft() -> ResDraft {
        ResDraft {
            engagement_ids: vec!["eng-1".to_owned(), "eng-2".to_owned()],
            source_kind: "position".to_owned(),
            valid_until: 1_800_000_000_000,
            reason: "New starter access".to_owned(),
            ..ResDraft::default()
        }
    }

    fn sample_input() -> ResProvisioning {
        new_res_provisioning(&sample_data(), &sample_draft()).expect("provisioning input")
    }

    #[test]
    fn builder_position_and_supplemental_gates() {
        let data = sample_data();
        let input = sample_input();
        assert_eq!(input.source_kind, "position");
        assert!(input.package_id.is_none() && input.revision.is_none());
        assert!(res_provisioning_ready(&input));
        let mut supplemental = sample_draft();
        supplemental.source_kind = "supplemental".to_owned();
        supplemental.package_id = "pkg-9".to_owned();
        supplemental.revision = Some(3);
        let built = new_res_provisioning(&data, &supplemental).expect("supplemental input");
        assert_eq!(built.package_id.as_deref(), Some("pkg-9"));
        assert_eq!(built.revision, Some(3));
        supplemental.revision = None;
        assert!(new_res_provisioning(&data, &supplemental).is_none());
        supplemental.revision = Some(0);
        assert!(new_res_provisioning(&data, &supplemental).is_none());
    }

    #[test]
    fn builder_rejects_bad_reason_duplicates_and_unknown_revoke() {
        let data = sample_data();
        let mut draft = sample_draft();
        draft.reason = "no".to_owned();
        assert!(new_res_provisioning(&data, &draft).is_none());
        let mut draft = sample_draft();
        draft.engagement_ids = vec!["eng-1".to_owned(), "eng-1".to_owned()];
        let built = new_res_provisioning(&data, &draft).expect("deduped engagements");
        assert_eq!(built.engagement_ids, vec!["eng-1".to_owned()]);
        let mut draft = sample_draft();
        draft.revoke_only = true;
        assert!(new_res_provisioning(&data, &draft).is_none());
        draft.revoke_application_ids = vec!["missing".to_owned()];
        assert!(new_res_provisioning(&data, &draft).is_none());
        draft.revoke_application_ids = vec!["app-1".to_owned()];
        assert!(new_res_provisioning(&data, &draft).is_some());
        let mut draft = sample_draft();
        draft.valid_until = 0;
        assert!(new_res_provisioning(&data, &draft).is_none());
    }

    #[test]
    fn http_preview_shape_and_parse() {
        let rec = Rec::new(
            200,
            r#"{"data":{"token":"tok-1","employees":[{"id":"eng-1","name":"Ada Person","packageName":"Standard","revision":2,"added":["ERPX group: g1"],"removed":[],"retained":["Other"],"reviews":1}],"warnings":["Only selected employees receive this revision."]},"context":{}}"#,
        );
        let port = http(rec.clone());
        let input = sample_input();
        let preview = run(port.preview_provisioning(&input)).expect("preview");
        assert_eq!(preview.token, "tok-1");
        assert_eq!(preview.employees.len(), 1);
        assert_eq!(preview.employees[0].name, "Ada Person");
        assert_eq!(preview.employees[0].added, vec!["ERPX group: g1".to_owned()]);
        assert_eq!(preview.warnings.len(), 1);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/technology/provisioning/preview"
        );
        assert_eq!(calls[0].3, res_preview_key(&input));
        let sent: Value = serde_json::from_str(&calls[0].2).expect("preview body is json");
        assert_eq!(sent["engagementIds"], serde_json::json!(["eng-1", "eng-2"]));
        assert_eq!(sent["sourceKind"], "position");
        assert_eq!(sent["validUntil"], 1_800_000_000_000_i64);
        assert_eq!(sent["reason"], "New starter access");
        assert!(sent.get("previewToken").is_none());
    }

    #[test]
    fn http_apply_shape_and_receipt() {
        let rec = Rec::new(
            200,
            r#"{"data":{"id":"op-1","status":"queued","reviews":["rev-1","rev-2"]},"context":{}}"#,
        );
        let port = http(rec.clone());
        let input = sample_input();
        let key = res_apply_key(&input, "tok-1");
        let applied = run(port.apply_provisioning(&input, "tok-1", &key)).expect("apply");
        assert_eq!(applied.id, "op-1");
        assert_eq!(applied.status, "queued");
        assert_eq!(applied.reviews, 2);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/technology/provisioning/apply"
        );
        assert_eq!(calls[0].3, key);
        let sent: Value = serde_json::from_str(&calls[0].2).expect("apply body is json");
        assert_eq!(sent["previewToken"], "tok-1");
        assert_eq!(sent["engagementIds"], serde_json::json!(["eng-1", "eng-2"]));
    }

    #[test]
    fn http_apply_validation_never_sends() {
        let rec = Rec::new(200, r#"{"data":{}}"#);
        let port = http(rec.clone());
        let input = sample_input();
        assert!(matches!(
            run(port.apply_provisioning(&input, "", "key-1")),
            Err(ItError::Invalid(_))
        ));
        let mut bad = sample_input();
        bad.engagement_ids = vec!["eng-1".to_owned(), "eng-1".to_owned()];
        assert!(matches!(
            run(port.apply_provisioning(&bad, "tok-1", "key-1")),
            Err(ItError::Invalid(_))
        ));
        assert!(matches!(
            run(port.preview_provisioning(&bad)),
            Err(ItError::Invalid(_))
        ));
        assert!(matches!(
            run(port.apply_provisioning(&input, "tok-1", "bad key")),
            Err(ItError::Invalid(_))
        ));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn http_apply_denied_is_denied() {
        let rec = Rec::new(
            403,
            r#"{"error":{"code":"FORBIDDEN","message":"No access"}}"#,
        );
        let port = http(rec);
        let input = sample_input();
        let key = res_apply_key(&input, "tok-1");
        assert_eq!(
            run(port.apply_provisioning(&input, "tok-1", &key)),
            Err(ItError::Denied("No access".to_owned()))
        );
    }

    #[test]
    fn http_apply_receipt_mismatch_and_transport_are_uncertain() {
        let input = sample_input();
        let key = res_apply_key(&input, "tok-1");
        let rec = Rec::new(200, r#"{"data":{"id":"op-1","status":"done","reviews":[]},"context":{}}"#);
        let port = http(rec);
        assert!(matches!(
            run(port.apply_provisioning(&input, "tok-1", &key)),
            Err(ItError::Uncertain(_))
        ));
        let rec = Rec::new(200, r#"{"data":{"id":"op-1","status":"queued"},"context":{}}"#);
        let port = http(rec);
        assert!(matches!(
            run(port.apply_provisioning(&input, "tok-1", &key)),
            Err(ItError::Uncertain(_))
        ));
        let port = http(Rec::down());
        assert!(matches!(
            run(port.apply_provisioning(&input, "tok-1", &key)),
            Err(ItError::Uncertain(_))
        ));
    }

    #[test]
    fn http_preview_malformed_is_unavailable() {
        let input = sample_input();
        let rec = Rec::new(
            200,
            r#"{"data":{"employees":[],"warnings":[]},"context":{}}"#,
        );
        let port = http(rec);
        assert!(matches!(
            run(port.preview_provisioning(&input)),
            Err(ItError::Unavailable(_))
        ));
        let rec = Rec::new(
            200,
            r#"{"data":{"token":"tok-1","employees":[{"id":"eng-1","name":"Ada","packageName":"P","revision":1,"added":[],"removed":[],"retained":[],"reviews":0},{"id":"eng-1","name":"Ada","packageName":"P","revision":1,"added":[],"removed":[],"retained":[],"reviews":0}],"warnings":[]},"context":{}}"#,
        );
        let port = http(rec);
        assert!(matches!(
            run(port.preview_provisioning(&input)),
            Err(ItError::Unavailable(_))
        ));
    }

    #[test]
    fn keys_are_stable_and_token_bound() {
        let input = sample_input();
        assert_eq!(res_preview_key(&input), res_preview_key(&input));
        assert_eq!(
            res_apply_key(&input, "tok-1"),
            res_apply_key(&input, "tok-1")
        );
        assert_ne!(
            res_apply_key(&input, "tok-1"),
            res_apply_key(&input, "tok-2")
        );
        assert_ne!(res_preview_key(&input), res_apply_key(&input, "tok-1"));
        assert!(valid_command_key(&res_apply_key(&input, "tok-1")));
    }
}



