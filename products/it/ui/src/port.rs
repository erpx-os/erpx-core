use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::wire::{command_key, cursor_suffix, error_message, escape, valid_command_key};
use erpx_client::{Context, Transport, TransportResponse};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub email: String,
    pub user_id: String,
    pub person_id: String,
    pub connection_id: String,
    pub external_id: String,
    pub source: String,
    pub status: String,
    pub account: String,
    pub sync: String,
    pub access_status: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Assignment {
    pub id: String,
    pub user_id: String,
    pub role: String,
    pub scope_kind: String,
    pub source: String,
    pub version: i64,
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryDetail {
    pub entry: Entry,
    pub assignments: Vec<Assignment>,
    pub linked: Vec<Entry>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryPage {
    pub items: Vec<Entry>,
    pub total: i64,
    pub next_cursor: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssignmentPage {
    pub items: Vec<Assignment>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessSubject {
    pub id: String,
    pub name: String,
    pub email: String,
    pub kind: String,
    pub status: String,
    pub has_user: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessRole {
    pub id: String,
    pub name: String,
    pub revision: i64,
    pub built_in: bool,
    pub permissions: Vec<String>,
    pub grantable_permissions: Vec<String>,
    pub scopes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessUnit {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub branch_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessPermission {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessSnapshot {
    pub subjects: Vec<AccessSubject>,
    pub roles: Vec<AccessRole>,
    pub units: Vec<AccessUnit>,
    pub permissions: Vec<AccessPermission>,
    pub can_apply: bool,
    pub authorizing_until: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessPreview {
    pub token: String,
    pub summary: String,
    pub expires_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessReceipt {
    pub id: String,
    pub assignment_id: Option<String>,
    pub invitation_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ItError {
    Unauthorized,
    NotFound,
    Unavailable(String),
    Invalid(String),
    Conflict(String),
    Uncertain(String),
}

impl fmt::Display for ItError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ItError::Unauthorized => write!(f, "unauthorized"),
            ItError::NotFound => write!(f, "not found"),
            ItError::Unavailable(message) => write!(f, "unavailable: {message}"),
            ItError::Invalid(message) => write!(f, "invalid request: {message}"),
            ItError::Conflict(message) => write!(f, "conflict: {message}"),
            ItError::Uncertain(message) => write!(f, "uncertain result: {message}"),
        }
    }
}

impl std::error::Error for ItError {}

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, ItError>> + Send + 'a>>;

pub trait ItPort: Send + Sync {
    fn list_entries<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, EntryPage>;
    fn get_entry<'a>(&'a self, id: &'a str) -> Fut<'a, Option<EntryDetail>>;
    fn list_assignments<'a>(&'a self) -> Fut<'a, AssignmentPage>;
    fn get_assignment<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Assignment>>;

    fn revoke_assignment<'a>(
        &'a self,
        assignment: &'a Assignment,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, ()> {
        let _ = (assignment, reason, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "revoke is not available on this access path".to_owned(),
            ))
        })
    }

    fn get_access_snapshot<'a>(&'a self) -> Fut<'a, AccessSnapshot> {
        Box::pin(async {
            Err(ItError::Invalid(
                "access setup is not available on this access path".to_owned(),
            ))
        })
    }

    fn preview_access_change<'a>(&'a self, change: &'a Value) -> Fut<'a, AccessPreview> {
        let _ = change;
        Box::pin(async {
            Err(ItError::Invalid(
                "access setup is not available on this access path".to_owned(),
            ))
        })
    }

    fn apply_access_change<'a>(
        &'a self,
        token: &'a str,
        key: &'a str,
    ) -> Fut<'a, AccessReceipt> {
        let _ = (token, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "access setup is not available on this access path".to_owned(),
            ))
        })
    }
}


const CTX_HEADERS: [&str; 6] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
];

pub struct HttpItPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
}

impl<T: Transport> HttpItPort<T> {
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

    fn send_headers(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = self
            .headers
            .iter()
            .filter(|(name, _)| {
                !CTX_HEADERS
                    .iter()
                    .any(|seen| seen.eq_ignore_ascii_case(name))
            })
            .cloned()
            .collect();
        if let Some(context) = &self.context {
            out.push((CTX_HEADERS[0].to_owned(), context.company().to_owned()));
            out.push((CTX_HEADERS[1].to_owned(), context.assignment().to_owned()));
            out.push((
                CTX_HEADERS[2].to_owned(),
                context.revision().to_string(),
            ));
            out.push((
                CTX_HEADERS[3].to_owned(),
                context.assignment_version().to_string(),
            ));
            if let Some(branch) = context.branch() {
                out.push((CTX_HEADERS[4].to_owned(), branch.to_owned()));
            }
            if let Some(department) = context.department() {
                out.push((CTX_HEADERS[5].to_owned(), department.to_owned()));
            }
        }
        if !out
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("accept"))
        {
            out.push(("accept".to_owned(), "application/json".to_owned()));
        }
        out
    }

    fn url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn get(&self, suffix: &str) -> Result<TransportResponse, ItError> {
        if self.slug.is_empty() {
            return Err(ItError::Invalid("holding slug is required".into()));
        }
        let reply = self
            .transport
            .get(&self.url(suffix), &self.send_headers())
            .map_err(ItError::Unavailable)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn get_opt(&self, suffix: &str) -> Result<Option<TransportResponse>, ItError> {
        match self.get(suffix) {
            Ok(reply) => Ok(Some(reply)),
            Err(ItError::NotFound) => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn post(
        &self,
        suffix: &str,
        body: &str,
        extra: &[(String, String)],
    ) -> Result<TransportResponse, ItError> {
        if self.slug.is_empty() {
            return Err(ItError::Invalid("holding slug is required".into()));
        }
        let mut headers = self.send_headers();
        headers.extend(extra.iter().cloned());
        let reply = self
            .transport
            .post(&self.url(suffix), &headers, body)
            .map_err(ItError::Uncertain)?;
        if (200..300).contains(&reply.status) {
            return Ok(reply);
        }
        Err(map_status(reply.status, &reply.body))
    }

    fn check_record(&self, id: &str, missing: &str) -> Result<(), ItError> {
        if id.is_empty() {
            return Err(ItError::Invalid(missing.into()));
        }
        if self.slug.is_empty() {
            return Err(ItError::Invalid("holding slug is required".into()));
        }
        Ok(())
    }
}

fn map_status(status: u16, body: &str) -> ItError {
    let message = error_message(body).unwrap_or_else(|| format!("http {status}"));
    match status {
        401 | 403 => ItError::Unauthorized,
        404 => ItError::NotFound,
        400 | 422 => ItError::Invalid(message),
        409 => ItError::Conflict(message),
        _ => ItError::Unavailable(message),
    }
}

fn text_of(row: &Value, keys: &[&str]) -> String {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_str))
        .map(str::to_owned)
        .unwrap_or_default()
}

fn num_of(row: &Value, keys: &[&str]) -> i64 {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_i64))
        .unwrap_or(0)
}

fn bool_of(row: &Value, keys: &[&str]) -> bool {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_bool))
        .unwrap_or(false)
}

fn entry_of(row: &Value) -> Option<Entry> {
    let id = row.get("id")?.as_str()?.to_owned();
    let label = {
        let found = text_of(row, &["label"]);
        if found.is_empty() { id.clone() } else { found }
    };
    Some(Entry {
        id,
        kind: text_of(row, &["kind"]),
        label,
        email: text_of(row, &["email"]),
        user_id: text_of(row, &["userId", "user_id"]),
        person_id: text_of(row, &["personId", "person_id"]),
        connection_id: text_of(row, &["connectionId", "connection_id"]),
        external_id: text_of(row, &["externalId", "external_id"]),
        source: text_of(row, &["source"]),
        status: text_of(row, &["status", "state"]),
        account: text_of(row, &["account"]),
        sync: text_of(row, &["sync"]),
        access_status: text_of(row, &["accessStatus", "access_status"]),
    })
}

fn assignment_of(row: &Value) -> Option<Assignment> {
    let id = row.get("id")?.as_str()?.to_owned();
    let role = {
        let found = text_of(row, &["role"]);
        if found.is_empty() { id.clone() } else { found }
    };
    Some(Assignment {
        id,
        user_id: text_of(row, &["user_id", "userId"]),
        role,
        scope_kind: text_of(row, &["scope_kind", "scopeKind"]),
        source: text_of(row, &["source"]),
        version: num_of(row, &["version"]),
        active: bool_of(row, &["active"]),
    })
}

fn data_of(body: &str) -> Result<Value, ItError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| ItError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| ItError::Unavailable("missing data envelope".into()))
}

fn nested<'a>(data: &'a Value, key: &str) -> &'a Value {
    data.get(key).unwrap_or(data)
}

pub fn revoke_reason_ok(reason: &str) -> bool {
    let reason = reason.trim();
    (3..=1000).contains(&reason.encode_utf16().count())
        && !reason.chars().any(char::is_control)
}

pub fn revoke_key(assignment: &Assignment, reason: &str) -> String {
    let version = assignment.version.to_string();
    command_key("it-revoke", &[&assignment.id, &version, reason.trim()])
}

const PROTECTED_PERMISSIONS: [&str; 2] = ["company.owner", "iam.recovery"];
pub const SCOPE_KINDS: [&str; 3] = ["holding", "branch", "department"];

pub fn people_text_ok(value: &str, min: usize, max: usize) -> bool {
    let value = value.trim();
    (min..=max).contains(&value.chars().count()) && !value.chars().any(char::is_control)
}

pub fn valid_preview_token(token: &str) -> bool {
    let bytes = token.as_bytes();
    bytes.len() == 36
        && bytes.iter().enumerate().all(|(index, byte)| match index {
            8 | 13 | 18 | 23 => *byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        })
}

pub fn permission_available(snapshot: &AccessSnapshot, id: &str) -> bool {
    !PROTECTED_PERMISSIONS.contains(&id) && snapshot.permissions.iter().any(|held| held.id == id)
}

pub fn role_delegable(snapshot: &AccessSnapshot, role: &AccessRole) -> bool {
    role.permissions
        .iter()
        .chain(role.grantable_permissions.iter())
        .all(|permission| permission_available(snapshot, permission))
}

pub fn access_apply_key() -> Option<String> {
    let nonce = erpx_client::new_intent_nonce()?;
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let key = format!("it-access-{nonce}");
    if valid_command_key(&key) {
        Some(key)
    } else {
        None
    }
}

pub fn role_editable(role: &AccessRole) -> bool {
    !role.built_in && role.id.starts_with("custom_") && role.revision >= 0
}

fn role_change(
    snapshot: &AccessSnapshot,
    id: Option<&str>,
    expected_version: i64,
    name: &str,
    permissions: &[String],
    scopes: &[String],
    reason: &str,
) -> Option<Value> {
    if !snapshot.can_apply {
        return None;
    }
    let name = name.trim();
    let reason = reason.trim();
    if !people_text_ok(name, 2, 100) || !people_text_ok(reason, 3, 1000) {
        return None;
    }
    if permissions.is_empty() || permissions.len() > 1000 {
        return None;
    }
    let mut picked: Vec<String> = Vec::new();
    for permission in permissions {
        if !permission_available(snapshot, permission) {
            return None;
        }
        if !picked.contains(permission) {
            picked.push(permission.clone());
        }
    }
    if scopes.is_empty() || scopes.len() > 3 || scopes.iter().any(|scope| !SCOPE_KINDS.contains(&scope.as_str())) {
        return None;
    }
    let picked_scopes: Vec<Value> = SCOPE_KINDS
        .iter()
        .filter(|kind| scopes.iter().any(|scope| scope == *kind))
        .map(|kind| Value::String((*kind).to_owned()))
        .collect();
    let mut change = serde_json::json!({
        "operation": "role",
        "expectedVersion": expected_version,
        "name": name,
        "permissions": picked,
        "scopes": picked_scopes,
        "reason": reason,
    });
    if let Some(id) = id {
        change["id"] = Value::String(id.to_owned());
    }
    Some(change)
}

pub fn new_role_change(
    snapshot: &AccessSnapshot,
    name: &str,
    permissions: &[String],
    scopes: &[String],
    reason: &str,
) -> Option<Value> {
    role_change(snapshot, None, 0, name, permissions, scopes, reason)
}

pub fn new_role_edit_change(
    snapshot: &AccessSnapshot,
    role_id: &str,
    name: &str,
    permissions: &[String],
    scopes: &[String],
    reason: &str,
) -> Option<Value> {
    let role = snapshot.roles.iter().find(|row| row.id == role_id)?;
    if !role_editable(role) {
        return None;
    }
    role_change(
        snapshot,
        Some(role_id),
        role.revision,
        name,
        permissions,
        scopes,
        reason,
    )
}

fn subject_access_change(
    snapshot: &AccessSnapshot,
    operation: &str,
    subject_id: &str,
    role_id: &str,
    scope_kind: &str,
    scope_node_id: Option<&str>,
    valid_until: i64,
    reason: &str,
) -> Option<Value> {
    if !snapshot.can_apply || snapshot.authorizing_until <= 0 {
        return None;
    }
    let reason = reason.trim();
    if !people_text_ok(reason, 3, 1000) {
        return None;
    }
    if !SCOPE_KINDS.contains(&scope_kind) {
        return None;
    }
    let subject = snapshot.subjects.iter().find(|row| row.id == subject_id)?;
    let account_ready = if operation == "invite" {
        !subject.has_user && !subject.email.trim().is_empty()
    } else {
        subject.has_user
    };
    if !account_ready || subject.status == "suspended" {
        return None;
    }
    if subject.kind == "internal" && subject.status != "active" {
        return None;
    }
    let role = snapshot.roles.iter().find(|row| row.id == role_id)?;
    if !role_delegable(snapshot, role) || !role.scopes.iter().any(|scope| scope == scope_kind) {
        return None;
    }
    let node: Option<String> = if scope_kind == "holding" {
        if scope_node_id.is_some() {
            return None;
        }
        None
    } else {
        let node_id = scope_node_id?;
        if !snapshot
            .units
            .iter()
            .any(|unit| unit.kind == scope_kind && unit.id == node_id)
        {
            return None;
        }
        Some(node_id.to_owned())
    };
    if valid_until <= 0 || valid_until > snapshot.authorizing_until {
        return None;
    }
    Some(serde_json::json!({
        "operation": operation,
        "subjectId": subject_id,
        "roleId": role_id,
        "scopeKind": scope_kind,
        "scopeNodeId": node,
        "validUntil": valid_until,
        "reason": reason,
    }))
}

pub fn new_grant_change(
    snapshot: &AccessSnapshot,
    subject_id: &str,
    role_id: &str,
    scope_kind: &str,
    scope_node_id: Option<&str>,
    valid_until: i64,
    reason: &str,
) -> Option<Value> {
    subject_access_change(
        snapshot,
        "grant",
        subject_id,
        role_id,
        scope_kind,
        scope_node_id,
        valid_until,
        reason,
    )
}

pub fn new_invite_change(
    snapshot: &AccessSnapshot,
    subject_id: &str,
    role_id: &str,
    scope_kind: &str,
    scope_node_id: Option<&str>,
    valid_until: i64,
    reason: &str,
) -> Option<Value> {
    subject_access_change(
        snapshot,
        "invite",
        subject_id,
        role_id,
        scope_kind,
        scope_node_id,
        valid_until,
        reason,
    )
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let shifted = days + 719468;
    let era = if shifted >= 0 { shifted } else { shifted - 146096 } / 146097;
    let doe = shifted - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (if month <= 2 { year + 1 } else { year }, month, day)
}

fn month_days(year: i64, month: i64) -> i64 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

pub fn parse_local_millis(text: &str) -> Option<i64> {
    let (date, time) = text.trim().split_once('T')?;
    let mut dates = date.split('-');
    let year: i64 = dates.next()?.parse().ok()?;
    let month: i64 = dates.next()?.parse().ok()?;
    let day: i64 = dates.next()?.parse().ok()?;
    if dates.next().is_some() || !(1..=9999).contains(&year) {
        return None;
    }
    if !(1..=12).contains(&month) || day < 1 || day > month_days(year, month) {
        return None;
    }
    let mut times = time.split(':');
    let hour: i64 = times.next()?.parse().ok()?;
    let minute: i64 = times.next()?.parse().ok()?;
    let second: i64 = match times.next() {
        Some(part) => part.parse().ok()?,
        None => 0,
    };
    if times.next().is_some() || !(0..24).contains(&hour) || !(0..60).contains(&minute) || !(0..60).contains(&second) {
        return None;
    }
    let days = days_from_civil(year, month, day);
    Some(((days * 24 + hour) * 60 + minute) * 60_000 + second * 1000)
}

pub fn format_millis(millis: i64) -> String {
    let days = millis.div_euclid(86_400_000);
    let within = millis.rem_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    let hour = within / 3_600_000;
    let minute = (within % 3_600_000) / 60_000;
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02} UTC")
}

fn str_list_of(row: &Value, key: &str) -> Vec<String> {
    row.get(key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn opt_text_of(row: &Value, keys: &[&str]) -> Option<String> {
    keys.iter()
        .find_map(|key| row.get(*key).and_then(Value::as_str))
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

fn subject_of(row: &Value) -> Option<AccessSubject> {
    let id = row.get("id")?.as_str()?.to_owned();
    let email = text_of(row, &["email"]);
    let name = {
        let found = text_of(row, &["name", "label"]);
        if found.is_empty() {
            if email.is_empty() {
                id.clone()
            } else {
                email.clone()
            }
        } else {
            found
        }
    };
    Some(AccessSubject {
        id,
        name,
        email,
        kind: text_of(row, &["kind"]),
        status: text_of(row, &["status"]),
        has_user: opt_text_of(row, &["userId", "user_id"]).is_some(),
    })
}

fn access_role_of(row: &Value) -> Option<AccessRole> {
    let id = row.get("id")?.as_str()?.to_owned();
    let name = {
        let found = text_of(row, &["name", "label"]);
        if found.is_empty() { id.clone() } else { found }
    };
    Some(AccessRole {
        id,
        name,
        revision: num_of(row, &["revision", "version"]),
        built_in: bool_of(row, &["builtIn", "built_in"]),
        permissions: str_list_of(row, "permissions"),
        grantable_permissions: str_list_of(row, "grantablePermissions"),
        scopes: str_list_of(row, "scopes"),
    })
}

fn unit_of(row: &Value) -> Option<AccessUnit> {
    let id = row.get("id")?.as_str()?.to_owned();
    let name = {
        let found = text_of(row, &["name", "label"]);
        if found.is_empty() { id.clone() } else { found }
    };
    Some(AccessUnit {
        id,
        name,
        kind: text_of(row, &["kind"]),
        branch_id: opt_text_of(row, &["branchId", "branch_id"]),
    })
}

fn permission_of(row: &Value) -> Option<AccessPermission> {
    let id = row.get("id")?.as_str()?.to_owned();
    if PROTECTED_PERMISSIONS.contains(&id.as_str()) {
        return None;
    }
    let label = {
        let found = text_of(row, &["label", "name"]);
        if found.is_empty() { id.clone() } else { found }
    };
    Some(AccessPermission { id, label })
}

fn rows_req<'a>(data: &'a Value, key: &str) -> Result<Vec<&'a Value>, ItError> {
    data.get(key)
        .and_then(Value::as_array)
        .map(|rows| rows.iter().collect())
        .ok_or_else(|| ItError::Unavailable(format!("missing {key} list")))
}

impl<T: Transport + Send + Sync> ItPort for HttpItPort<T> {
    fn list_entries<'a>(&'a self, cursor: Option<&'a str>) -> Fut<'a, EntryPage> {
        Box::pin(async move {
            let suffix = format!("/people/access/entries{}", cursor_suffix(cursor));
            let reply = self.get(&suffix)?;
            let data = data_of(&reply.body)?;
            let items = rows_req(&data, "items")?
                .iter()
                .filter_map(|row| entry_of(row))
                .collect();
            Ok(EntryPage {
                items,
                total: num_of(&data, &["total"]),
                next_cursor: data
                    .get("nextCursor")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            })
        })
    }

    fn get_entry<'a>(&'a self, id: &'a str) -> Fut<'a, Option<EntryDetail>> {
        Box::pin(async move {
            if id.is_empty() {
                return Err(ItError::Invalid("entry id is required".into()));
            }
            let suffix = format!("/people/access/objects/{}", escape(id));
            let Some(reply) = self.get_opt(&suffix)? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let Some(entry) = entry_of(nested(&data, "entry")) else {
                return Err(ItError::Unavailable("malformed entry record".into()));
            };
            Ok(Some(EntryDetail {
                entry,
                assignments: rows_req(&data, "assignments")?
                    .iter()
                    .filter_map(|row| assignment_of(row))
                    .collect(),
                linked: rows_req(&data, "linked")?
                    .iter()
                    .filter_map(|row| entry_of(row))
                    .collect(),
            }))
        })
    }

    fn list_assignments<'a>(&'a self) -> Fut<'a, AssignmentPage> {
        Box::pin(async move {
            let reply = self.get("/iam/assignments")?;
            let data = data_of(&reply.body)?;
            let items = rows_req(&data, "assignments")?
                .iter()
                .filter_map(|row| assignment_of(row))
                .collect();
            Ok(AssignmentPage { items })
        })
    }

    fn get_assignment<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Assignment>> {
        Box::pin(async move {
            self.check_record(id, "assignment id is required")?;
            let Some(reply) = self.get_opt("/iam/assignments")? else {
                return Ok(None);
            };
            let data = data_of(&reply.body)?;
            let found = rows_req(&data, "assignments")?
                .iter()
                .find(|row| text_of(row, &["id"]) == id)
                .and_then(|row| assignment_of(row));
            Ok(found)
        })
    }

    fn revoke_assignment<'a>(
        &'a self,
        assignment: &'a Assignment,
        reason: &'a str,
        key: &'a str,
    ) -> Fut<'a, ()> {
        Box::pin(async move {
            self.check_record(&assignment.id, "assignment id is required")?;
            if !(1..=1_000_000_000).contains(&assignment.version) {
                return Err(ItError::Invalid(
                    "assignment version is out of range; reload the assignment".into(),
                ));
            }
            if !revoke_reason_ok(reason) {
                return Err(ItError::Invalid(
                    "reason must be 3 to 1,000 characters without control characters".into(),
                ));
            }
            if !valid_command_key(key) {
                return Err(ItError::Invalid("idempotency key is invalid".into()));
            }
            let body = serde_json::json!({
                "expectedVersion": assignment.version,
                "reason": reason.trim(),
            })
            .to_string();
            let suffix = format!("/iam/assignments/{}/revoke", escape(&assignment.id));
            let reply = self.post(
                &suffix,
                &body,
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            let data = data_of(&reply.body).map_err(|_| {
                ItError::Uncertain(
                    "revoke result could not be read; reload the assignment before trying again"
                        .into(),
                )
            })?;
            let id_ok = data.get("id").and_then(Value::as_str) == Some(assignment.id.as_str());
            let status_ok = data.get("status").and_then(Value::as_str) == Some("revoked");
            let version_ok =
                data.get("version").and_then(Value::as_i64) == Some(assignment.version + 1);
            if !(id_ok && status_ok && version_ok) {
                return Err(ItError::Uncertain(
                    "revoke receipt did not confirm the change; reload the assignment before trying again"
                        .into(),
                ));
            }
            Ok(())
        })
    }

    fn get_access_snapshot<'a>(&'a self) -> Fut<'a, AccessSnapshot> {
        Box::pin(async move {
            let reply = self.get("/iam/people-access")?;
            let data = data_of(&reply.body)?;
            let subjects = rows_req(&data, "subjects")?
                .iter()
                .filter_map(|row| subject_of(row))
                .collect();
            let roles = rows_req(&data, "roles")?
                .iter()
                .filter_map(|row| access_role_of(row))
                .collect();
            let units = rows_req(&data, "units")?
                .iter()
                .filter_map(|row| unit_of(row))
                .collect();
            let permissions = rows_req(&data, "permissions")?
                .iter()
                .filter_map(|row| permission_of(row))
                .collect();
            Ok(AccessSnapshot {
                subjects,
                roles,
                units,
                permissions,
                can_apply: bool_of(&data, &["canApply", "can_apply"]),
                authorizing_until: num_of(&data, &["authorizingUntil", "authorizing_until"]),
            })
        })
    }

    fn preview_access_change<'a>(&'a self, change: &'a Value) -> Fut<'a, AccessPreview> {
        Box::pin(async move {
            let operation = change.get("operation").and_then(Value::as_str);
            if !change.is_object() || !matches!(operation, Some("role" | "grant" | "invite")) {
                return Err(ItError::Invalid("reviewed change is invalid".into()));
            }
            let body = serde_json::json!({ "change": change }).to_string();
            let reply = self.post(
                "/iam/people-access/preview",
                &body,
                &[("content-type".to_owned(), "application/json".to_owned())],
            )?;
            let data = data_of(&reply.body)?;
            let token = data
                .get("token")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            if !valid_preview_token(&token) {
                return Err(ItError::Unavailable("malformed preview receipt".into()));
            }
            Ok(AccessPreview {
                token,
                summary: text_of(&data, &["summary"]),
                expires_at: num_of(&data, &["expiresAt", "expires_at"]),
            })
        })
    }

    fn apply_access_change<'a>(
        &'a self,
        token: &'a str,
        key: &'a str,
    ) -> Fut<'a, AccessReceipt> {
        Box::pin(async move {
            if !valid_preview_token(token) {
                return Err(ItError::Invalid("preview token is invalid".into()));
            }
            if !valid_command_key(key) {
                return Err(ItError::Invalid("idempotency key is invalid".into()));
            }
            let body = serde_json::json!({ "previewToken": token }).to_string();
            let reply = self.post(
                "/iam/people-access/apply",
                &body,
                &[
                    ("content-type".to_owned(), "application/json".to_owned()),
                    ("idempotency-key".to_owned(), key.to_owned()),
                ],
            )?;
            let data = data_of(&reply.body).map_err(|_| {
                ItError::Uncertain(
                    "apply result could not be read; reload access setup before trying again"
                        .into(),
                )
            })?;
            let id = data.get("id").and_then(Value::as_str).unwrap_or_default();
            if id.is_empty() {
                return Err(ItError::Uncertain(
                    "apply receipt did not confirm the change; reload access setup before trying again"
                        .into(),
                ));
            }
            Ok(AccessReceipt {
                id: id.to_owned(),
                assignment_id: opt_text_of(&data, &["assignmentId", "assignment_id"]),
                invitation_id: opt_text_of(&data, &["invitationId", "invitation_id"]),
            })
        })
    }
}


#[cfg(test)]
mod revoke_tests {
    use super::*;

    fn sample() -> Assignment {
        Assignment {
            id: "as-1".to_owned(),
            user_id: "u-1".to_owned(),
            role: "role-admin".to_owned(),
            scope_kind: "company".to_owned(),
            source: "manual".to_owned(),
            version: 3,
            active: true,
        }
    }

    #[test]
    fn reason_bounds_match_server_window() {
        assert!(!revoke_reason_ok(""));
        assert!(!revoke_reason_ok("ab"));
        assert!(!revoke_reason_ok("  ab  "));
        assert!(revoke_reason_ok("abc"));
        assert!(revoke_reason_ok("  abc  "));
        assert!(revoke_reason_ok("ab\u{1f600}"));
        assert!(!revoke_reason_ok("\u{1f600}"));
        assert!(!revoke_reason_ok("a\tbc"));
        assert!(revoke_reason_ok(&"x".repeat(1000)));
        assert!(!revoke_reason_ok(&"x".repeat(1001)));
    }

    #[test]
    fn key_is_stable_scoped_and_well_formed() {
        let assignment = sample();
        let key = revoke_key(&assignment, "Left the company");
        assert_eq!(key, revoke_key(&assignment, "  Left the company  "));
        assert_ne!(key, revoke_key(&assignment, "Role moved elsewhere"));
        assert!(valid_command_key(&key));
        assert!(key.len() <= 180);
        assert!(key.starts_with("erpx-v1-"));
        assert!(!valid_command_key("short"));
        assert!(!valid_command_key("bad key with spaces"));
        let mut changed = sample();
        changed.version = 4;
        assert_ne!(key, revoke_key(&changed, "Left the company"));
    }

    #[test]
    fn status_mapping_separates_conflict_from_unavailable() {
        assert_eq!(
            map_status(409, "{\"error\":{\"message\":\"stale version\"}}"),
            ItError::Conflict("stale version".to_owned())
        );
        assert_eq!(
            map_status(422, "{\"error\":{\"message\":\"bad change\"}}"),
            ItError::Invalid("bad change".to_owned())
        );
        assert_eq!(map_status(503, ""), ItError::Unavailable("http 503".to_owned()));
        assert_eq!(map_status(401, ""), ItError::Unauthorized);
    }
}

#[cfg(test)]
mod access_tests {
    use super::*;

    fn snapshot() -> AccessSnapshot {
        AccessSnapshot {
            subjects: vec![
                AccessSubject {
                    id: "employee:p-1".to_owned(),
                    name: "Ada".to_owned(),
                    email: "ada@example.test".to_owned(),
                    kind: "internal".to_owned(),
                    status: "active".to_owned(),
                    has_user: true,
                },
                AccessSubject {
                    id: "employee:p-2".to_owned(),
                    name: "Ben".to_owned(),
                    email: String::new(),
                    kind: "internal".to_owned(),
                    status: "active".to_owned(),
                    has_user: false,
                },
                AccessSubject {
                    id: "employee:p-3".to_owned(),
                    name: "Cyd".to_owned(),
                    email: "cyd@example.test".to_owned(),
                    kind: "internal".to_owned(),
                    status: "active".to_owned(),
                    has_user: false,
                },
            ],
            roles: vec![AccessRole {
                id: "custom_read".to_owned(),
                name: "Read only".to_owned(),
                revision: 2,
                built_in: false,
                permissions: vec!["module.collaboration.read".to_owned()],
                grantable_permissions: Vec::new(),
                scopes: vec!["holding".to_owned()],
            }],
            units: vec![AccessUnit {
                id: "branch-1".to_owned(),
                name: "North".to_owned(),
                kind: "branch".to_owned(),
                branch_id: None,
            }],
            permissions: vec![
                AccessPermission {
                    id: "module.collaboration.read".to_owned(),
                    label: "Read collaboration".to_owned(),
                },
                AccessPermission {
                    id: "company.owner".to_owned(),
                    label: "Owner".to_owned(),
                },
            ],
            can_apply: true,
            authorizing_until: 1_900_000_000_000,
        }
    }

    fn texts(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| (*item).to_owned()).collect()
    }

    #[test]
    fn role_change_uses_only_snapshot_permissions() {
        let snap = snapshot();
        let change = new_role_change(
            &snap,
            "Support reader",
            &texts(&["module.collaboration.read"]),
            &texts(&["department", "holding"]),
            "Cover team inbox",
        )
        .expect("valid role change");
        assert_eq!(change["operation"], "role");
        assert_eq!(change["expectedVersion"], 0);
        assert_eq!(change["scopes"], serde_json::json!(["holding", "department"]));
        assert!(new_role_change(
            &snap,
            "Support reader",
            &texts(&["company.owner"]),
            &texts(&["holding"]),
            "Cover team inbox",
        )
        .is_none());
        assert!(new_role_change(
            &snap,
            "Support reader",
            &texts(&["module.unknown.read"]),
            &texts(&["holding"]),
            "Cover team inbox",
        )
        .is_none());
        assert!(new_role_change(
            &snap,
            "x",
            &texts(&["module.collaboration.read"]),
            &texts(&["holding"]),
            "Cover team inbox",
        )
        .is_none());
        let mut denied = snapshot();
        denied.can_apply = false;
        assert!(new_role_change(
            &denied,
            "Support reader",
            &texts(&["module.collaboration.read"]),
            &texts(&["holding"]),
            "Cover team inbox",
        )
        .is_none());
    }

    #[test]
    fn role_edit_change_is_fail_closed() {
        let snap = snapshot();
        let change = new_role_edit_change(
            &snap,
            "custom_read",
            "Support reader",
            &texts(&["module.collaboration.read"]),
            &texts(&["holding"]),
            "Cover team inbox",
        )
        .expect("valid role edit");
        assert_eq!(change["operation"], "role");
        assert_eq!(change["id"], "custom_read");
        assert_eq!(change["expectedVersion"], 2);
        let created = new_role_change(
            &snap,
            "Support reader",
            &texts(&["module.collaboration.read"]),
            &texts(&["holding"]),
            "Cover team inbox",
        )
        .expect("valid role create");
        assert!(created.get("id").is_none());
        assert_eq!(created["expectedVersion"], 0);
        assert!(new_role_edit_change(
            &snap,
            "missing_role",
            "Support reader",
            &texts(&["module.collaboration.read"]),
            &texts(&["holding"]),
            "Cover team inbox",
        )
        .is_none());
        let mut built = snapshot();
        built.roles[0].built_in = true;
        assert!(new_role_edit_change(
            &built,
            "custom_read",
            "Support reader",
            &texts(&["module.collaboration.read"]),
            &texts(&["holding"]),
            "Cover team inbox",
        )
        .is_none());
        let mut prefixed = snapshot();
        prefixed.roles[0].id = "reader".to_owned();
        assert!(new_role_edit_change(
            &prefixed,
            "reader",
            "Support reader",
            &texts(&["module.collaboration.read"]),
            &texts(&["holding"]),
            "Cover team inbox",
        )
        .is_none());
        assert!(new_role_edit_change(
            &snap,
            "custom_read",
            "Support reader",
            &texts(&["company.owner"]),
            &texts(&["holding"]),
            "Cover team inbox",
        )
        .is_none());
        let mut denied = snapshot();
        denied.can_apply = false;
        assert!(new_role_edit_change(
            &denied,
            "custom_read",
            "Support reader",
            &texts(&["module.collaboration.read"]),
            &texts(&["holding"]),
            "Cover team inbox",
        )
        .is_none());
    }

    #[test]
    fn grant_change_is_fail_closed() {
        let snap = snapshot();
        let change = new_grant_change(
            &snap,
            "employee:p-1",
            "custom_read",
            "holding",
            None,
            1_800_000_000_000,
            "Join support rota",
        )
        .expect("valid grant change");
        assert_eq!(change["operation"], "grant");
        assert_eq!(change["scopeNodeId"], Value::Null);
        assert!(new_grant_change(
            &snap,
            "employee:p-2",
            "custom_read",
            "holding",
            None,
            1_800_000_000_000,
            "Join support rota",
        )
        .is_none());
        assert!(new_grant_change(
            &snap,
            "employee:p-1",
            "custom_read",
            "holding",
            Some("branch-1"),
            1_800_000_000_000,
            "Join support rota",
        )
        .is_none());
        assert!(new_grant_change(
            &snap,
            "employee:p-1",
            "custom_read",
            "branch",
            Some("branch-1"),
            1_800_000_000_000,
            "Join support rota",
        )
        .is_none());
        assert!(new_grant_change(
            &snap,
            "employee:p-1",
            "custom_read",
            "holding",
            None,
            1_900_000_000_001,
            "Join support rota",
        )
        .is_none());
    }

    #[test]
    fn invite_change_is_fail_closed() {
        let snap = snapshot();
        assert!(new_invite_change(
            &snap,
            "employee:p-3",
            "custom_read",
            "branch",
            Some("branch-1"),
            1_800_000_000_000,
            "Join support rota",
        )
        .is_none());
        let change = new_invite_change(
            &snap,
            "employee:p-3",
            "custom_read",
            "holding",
            None,
            1_800_000_000_000,
            "Join support rota",
        )
        .expect("valid invite change");
        assert_eq!(change["operation"], "invite");
        assert_eq!(change["subjectId"], "employee:p-3");
        assert!(new_invite_change(
            &snap,
            "employee:p-1",
            "custom_read",
            "holding",
            None,
            1_800_000_000_000,
            "Join support rota",
        )
        .is_none());
        assert!(new_invite_change(
            &snap,
            "employee:p-2",
            "custom_read",
            "holding",
            None,
            1_800_000_000_000,
            "Join support rota",
        )
        .is_none());
        assert!(new_invite_change(
            &snap,
            "employee:p-3",
            "custom_read",
            "holding",
            None,
            1_900_000_000_001,
            "Join support rota",
        )
        .is_none());
        assert!(new_grant_change(
            &snap,
            "employee:p-3",
            "custom_read",
            "holding",
            None,
            1_800_000_000_000,
            "Join support rota",
        )
        .is_none());
        let _ = change;
    }

    #[test]
    fn token_and_text_windows_match_server() {
        assert!(valid_preview_token("3f2504e0-4f89-11d3-9a0c-0305e82c3301"));
        assert!(!valid_preview_token("3f2504e0-4f89-11d3-9a0c-0305e82c330"));
        assert!(!valid_preview_token("not-a-token"));
        assert!(people_text_ok("abc", 3, 1000));
        assert!(!people_text_ok("ab", 3, 1000));
        assert!(!people_text_ok("a\tbc", 3, 1000));
        assert!(people_text_ok("  abc  ", 3, 1000));
    }

    #[test]
    fn local_millis_parses_and_formats_utc() {
        assert_eq!(parse_local_millis("1970-01-01T00:00"), Some(0));
        assert_eq!(parse_local_millis("2024-02-29T12:30:15"), Some(1_709_209_815_000));
        assert_eq!(parse_local_millis("2023-02-29T12:30"), None);
        assert_eq!(parse_local_millis("2024-13-01T12:30"), None);
        assert_eq!(parse_local_millis("2024-01-01T24:00"), None);
        assert_eq!(parse_local_millis("2024-01-01"), None);
        assert_eq!(format_millis(0), "1970-01-01 00:00 UTC");
        assert_eq!(format_millis(1_709_209_815_000), "2024-02-29 12:30 UTC");
    }

    #[test]
    fn snapshot_rows_parse_tolerantly_and_drop_protected() {
        let row = serde_json::json!({"id": "module.x.read", "label": "X read"});
        assert!(permission_of(&row).is_some());
        let owned = serde_json::json!({"id": "company.owner", "label": "Owner"});
        assert!(permission_of(&owned).is_none());
        let subject = serde_json::json!({"id": "employee:p-9", "email": "p9@example.test", "kind": "internal", "status": "active"});
        let parsed = subject_of(&subject).expect("subject row");
        assert_eq!(parsed.name, "p9@example.test");
        assert!(!parsed.has_user);
    }
}
