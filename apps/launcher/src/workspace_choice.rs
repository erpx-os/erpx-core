use std::fmt;
use std::sync::Arc;

use erpx_client::wire::{command_key, error_code, error_message, escape};
use erpx_client::Transport;
use serde_json::Value;

use crate::role_choice::{go, launch_path};

pub const EMPTY: &str =
    "No products have both available purchase/history rights and current workspace access.";
pub const FAIL: &str = "Could not load workspaces. Try again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceChoice {
    pub key: String,
    pub label: String,
    pub kind: String,
    pub holding: String,
    pub company: String,
    pub workspace: String,
    pub branch: Option<String>,
    pub product: String,
    pub company_id: String,
    pub target: String,
    pub scope: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreviewRole {
    pub id: String,
    pub label: String,
    pub version: String,
    pub selected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preview {
    pub roles: Vec<PreviewRole>,
    pub revision: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderChoice {
    pub id: String,
    pub label: String,
    pub version: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderCtx {
    pub account_key: String,
    pub context_key: String,
    pub selected_id: String,
    pub revision: i64,
    pub choices: Vec<ProviderChoice>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub choices: Vec<WorkspaceChoice>,
    pub workspace: Option<WorkspaceChoice>,
    pub provider: Option<ProviderCtx>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChoiceError {
    Unauthenticated(String),
    Http {
        status: u16,
        code: String,
        message: String,
    },
    Transport(String),
    Malformed(String),
}

impl fmt::Display for ChoiceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ChoiceError::Unauthenticated(message)
            | ChoiceError::Transport(message)
            | ChoiceError::Malformed(message) => write!(f, "{message}"),
            ChoiceError::Http {
                status,
                code,
                message,
            } => write!(f, "http {status} {code}: {message}"),
        }
    }
}

impl std::error::Error for ChoiceError {}

pub trait ChoicePort: Send + Sync {
    fn list(&self) -> Result<Vec<WorkspaceChoice>, ChoiceError>;
    fn preview(&self, key: &str) -> Result<Preview, ChoiceError>;
    fn entry(&self) -> Result<Entry, ChoiceError> {
        Ok(Entry {
            choices: self.list()?,
            workspace: None,
            provider: None,
        })
    }
}

#[derive(Clone)]
pub struct ChoiceWrap(pub Arc<dyn ChoicePort>);

impl PartialEq for ChoiceWrap {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

pub struct HttpChoicePort<T: Transport> {
    base: String,
    headers: Vec<(String, String)>,
    transport: T,
}

impl<T: Transport> HttpChoicePort<T> {
    pub fn new(base: impl Into<String>, headers: Vec<(String, String)>, transport: T) -> Self {
        Self {
            base: base.into().trim_end_matches('/').to_owned(),
            headers,
            transport,
        }
    }

    fn url(&self, key: Option<&str>) -> String {
        let base = format!("{}/api/v1/account/switcher-context", self.base);
        match key {
            Some(key) => format!("{base}?workspace={}", escape(key)),
            None => base,
        }
    }

    fn send_headers(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = self
            .headers
            .iter()
            .filter(|(name, _)| {
                !name.to_ascii_lowercase().starts_with("x-erpx-context-")
                    && !name.eq_ignore_ascii_case("x-erpx-requested-company")
                    && !name.eq_ignore_ascii_case("content-type")
                    && !name.eq_ignore_ascii_case("accept")
                    && !name.eq_ignore_ascii_case("origin")
            })
            .cloned()
            .collect();
        out.push(("accept".to_owned(), "application/json".to_owned()));
        out
    }

    fn fetch(&self, key: Option<&str>) -> Result<Value, ChoiceError> {
        let reply = self
            .transport
            .get(&self.url(key), &self.send_headers())
            .map_err(ChoiceError::Transport)?;
        if !(200..300).contains(&reply.status) {
            return Err(fail(reply.status, &reply.body));
        }
        let root: Value =
            serde_json::from_str(&reply.body).map_err(|e| ChoiceError::Malformed(e.to_string()))?;
        root.get("data")
            .cloned()
            .ok_or_else(|| ChoiceError::Malformed("missing data".into()))
    }
}

impl<T: Transport + Send + Sync> ChoicePort for HttpChoicePort<T> {
    fn list(&self) -> Result<Vec<WorkspaceChoice>, ChoiceError> {
        let data = self.fetch(None)?;
        Ok(parse_choices(&data))
    }

    fn preview(&self, key: &str) -> Result<Preview, ChoiceError> {
        if key.is_empty() {
            return Err(ChoiceError::Malformed("workspace key is required".into()));
        }
        let data = self.fetch(Some(key))?;
        Ok(parse_preview(&data))
    }

    fn entry(&self) -> Result<Entry, ChoiceError> {
        let data = self.fetch(None)?;
        Ok(parse_entry(&data)?)
    }
}

fn message_of(body: &str) -> String {
    error_message(body).unwrap_or_else(|| FAIL.to_owned())
}

fn fail(status: u16, body: &str) -> ChoiceError {
    let code = error_code(body).unwrap_or_default();
    let message = message_of(body);
    match status {
        401 => ChoiceError::Unauthenticated(message),
        _ => ChoiceError::Http {
            status,
            code,
            message,
        },
    }
}

fn text_of(row: &Value, key: &str) -> String {
    row.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn scope_key(row: &Value) -> String {
    let scope = row.get("scope");
    let part = |name: &str| -> String {
        scope
            .and_then(|value| value.get(name))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    format!(
        "{}:{}:{}:{}",
        part("kind"),
        part("holdingSlug"),
        part("branchSlug"),
        part("departmentSlug")
    )
}

fn choice_of(row: &Value) -> WorkspaceChoice {
    WorkspaceChoice {
        key: text_of(row, "key"),
        label: text_of(row, "label"),
        kind: text_of(row, "kind"),
        holding: text_of(row, "holding"),
        company: text_of(row, "company"),
        workspace: text_of(row, "workspace"),
        branch: row.get("branch").and_then(Value::as_str).map(str::to_owned),
        product: text_of(row, "productId"),
        company_id: text_of(row, "companyId"),
        target: text_of(row, "target"),
        scope: scope_key(row),
    }
}

fn parse_choices(data: &Value) -> Vec<WorkspaceChoice> {
    let mut choices = Vec::new();
    if let Some(rows) = data.get("workspaces").and_then(Value::as_array) {
        for row in rows {
            let picked = choice_of(row);
            if picked.key.is_empty() {
                continue;
            }
            choices.push(picked);
        }
    }
    choices
}

fn filled(row: &Value, key: &str) -> Option<String> {
    let value = text_of(row, key);
    if value.trim().is_empty() || value.trim() != value {
        return None;
    }
    Some(value)
}

fn provider_of(row: &Value) -> Option<ProviderCtx> {
    let raw = row.get("choices")?.as_array()?;
    let mut choices = Vec::with_capacity(raw.len());
    for item in raw {
        let label = text_of(item, "label");
        if label.trim().is_empty() {
            return None;
        }
        choices.push(ProviderChoice {
            id: filled(item, "id")?,
            label,
            version: filled(item, "version")?,
        });
    }
    for (index, item) in choices.iter().enumerate() {
        if choices[..index].iter().any(|seen| seen.id == item.id) {
            return None;
        }
    }
    let picked = ProviderCtx {
        account_key: filled(row, "accountKey")?,
        context_key: filled(row, "contextKey")?,
        selected_id: filled(row, "selectedId")?,
        revision: row
            .get("revision")?
            .as_i64()
            .filter(|value| (0..=9_007_199_254_740_991).contains(value))?,
        choices,
    };
    selected_provider(&picked)?;
    Some(picked)
}

pub fn selected_provider<'a>(provider: &'a ProviderCtx) -> Option<&'a ProviderChoice> {
    let mut found: Option<&ProviderChoice> = None;
    for item in &provider.choices {
        if item.id == provider.selected_id {
            if found.is_some()
                || item.id.trim().is_empty()
                || item.label.trim().is_empty()
                || item.version.trim().is_empty()
            {
                return None;
            }
            found = Some(item);
        }
    }
    found
}

fn parse_entry(data: &Value) -> Result<Entry, ChoiceError> {
    let workspace = match data.get("workspace") {
        None | Some(Value::Null) => None,
        Some(row) => {
            let picked = choice_of(row);
            if picked.key.is_empty() {
                return Err(ChoiceError::Malformed(
                    "selected workspace is malformed".into(),
                ));
            }
            Some(picked)
        }
    };
    let provider = match data.get("provider") {
        None | Some(Value::Null) => None,
        Some(row) => Some(
            provider_of(row)
                .ok_or_else(|| ChoiceError::Malformed("provider context is malformed".into()))?,
        ),
    };
    Ok(Entry {
        choices: parse_choices(data),
        workspace,
        provider,
    })
}

pub fn provider_entry(audience: &str, entry: &Entry, next: &str) -> Option<String> {
    if audience != "admin" {
        return None;
    }
    let provider = entry.provider.as_ref()?;
    selected_provider(provider)?;
    if let Some(stale) = &entry.workspace {
        if !choice_still_valid(&entry.choices, stale) {
            return None;
        }
    }
    if next.is_empty() {
        return Some("/provider".to_owned());
    }
    let owned =
        next == "/provider" || next.starts_with("/provider/") || next.starts_with("/provider?");
    if owned && erpx_ui::safe_nav_href(next) && erpx_ui::valid_return_path(next) {
        return Some(next.to_owned());
    }
    None
}

fn parse_preview(data: &Value) -> Preview {
    let mut roles = Vec::new();
    if let Some(rows) = data.get("roles").and_then(Value::as_array) {
        for row in rows {
            let id = text_of(row, "id");
            if id.is_empty() || id.chars().any(|c| c.is_control()) {
                continue;
            }
            let version = match row.get("version") {
                Some(Value::Number(number)) => number.to_string(),
                Some(Value::String(text)) => text.clone(),
                _ => String::new(),
            };
            if version.chars().any(|c| c.is_control()) {
                continue;
            }
            if roles.iter().any(|seen: &PreviewRole| {
                seen.id.as_str() == id.as_str() && seen.version == version
            }) {
                continue;
            }
            roles.push(PreviewRole {
                id,
                label: text_of(row, "label"),
                version,
                selected: row
                    .get("selected")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            });
        }
    }
    Preview {
        roles,
        revision: data.get("revision").and_then(Value::as_i64).unwrap_or(0),
    }
}

pub fn direct_open(choices: &[WorkspaceChoice], launcher_open: bool) -> Option<String> {
    if launcher_open || choices.is_empty() {
        return None;
    }
    let mut scopes: Vec<&str> = Vec::new();
    let mut companies: Vec<&str> = Vec::new();
    let mut apps: Vec<&WorkspaceChoice> = Vec::new();
    for choice in choices {
        if !scopes.contains(&choice.scope.as_str()) {
            scopes.push(choice.scope.as_str());
        }
        if !companies.contains(&choice.company_id.as_str()) {
            companies.push(choice.company_id.as_str());
        }
        if choice.product == "apps" {
            apps.push(choice);
        }
    }
    if scopes.len() != 1 || companies.len() != 1 || apps.len() != 1 {
        return None;
    }
    let choice = apps[0];
    if choice.target.is_empty()
        || choice.company_id.is_empty()
        || !erpx_ui::safe_nav_href(&choice.target)
    {
        return None;
    }
    Some(launch_path(&choice.company_id, &choice.target))
}

pub fn open_path(choice: &WorkspaceChoice) -> String {
    launch_path(&choice.company_id, &choice.target)
}

pub fn go_to(choice: &WorkspaceChoice) -> bool {
    if choice_item(choice).is_none() {
        return false;
    }
    go(&open_path(choice))
}

pub fn native_target(
    choices: &[WorkspaceChoice],
    stale: &WorkspaceChoice,
    slug: &str,
) -> Option<(crate::select::Product, String)> {
    let fresh = kept_raw(choices, stale)?;
    if slug.trim().is_empty()
        || fresh.scope.split(':').nth(1) != Some(slug)
        || fresh.company_id.trim().is_empty()
        || fresh.company_id.trim() != fresh.company_id
        || fresh.company_id.chars().any(|c| c.is_control())
        || choice_item(fresh).is_none()
    {
        return None;
    }
    let product = crate::select::Product::from_slug(&fresh.product)?;
    Some((product, fresh.company_id.clone()))
}

fn product_ok(product: &str) -> bool {
    !product.trim().is_empty()
        && product.trim() == product
        && !product.chars().any(|c| c.is_control())
}

pub fn scoped_key(choice: &WorkspaceChoice, scope: &erpx_ui::NavScope) -> Option<String> {
    choice_item(choice)?;
    let user = scope.user();
    let role = scope.role();
    if choice.company_id != scope.company()
        || !branch_ok(choice, scope.branch())
        || choice.scope.chars().any(|c| c.is_control())
        || !product_ok(&choice.product)
        || user.trim().is_empty()
        || user.trim() != user
        || user.chars().any(|c| c.is_control())
        || role.trim().is_empty()
        || role.trim() != role
        || role.chars().any(|c| c.is_control())
    {
        return None;
    }
    Some(format!(
        "{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}",
        choice.key,
        user,
        choice.company_id,
        scope.branch().unwrap_or_default(),
        role,
        choice.product,
        choice.scope
    ))
}

fn kept_raw<'a>(
    choices: &'a [WorkspaceChoice],
    stale: &WorkspaceChoice,
) -> Option<&'a WorkspaceChoice> {
    if stale.key.trim().is_empty()
        || !product_ok(&stale.product)
        || dup_orgs(choices).contains(&stale.key)
        || has_twin(&twin_keys(choices), stale)
    {
        return None;
    }
    let mut found: Option<&WorkspaceChoice> = None;
    for choice in choices {
        if choice.key == stale.key
            && choice.company_id == stale.company_id
            && choice.product == stale.product
            && branch_seg(choice) == branch_seg(stale)
            && choice.scope == stale.scope
            && choice_item(choice).is_some()
        {
            if found.is_some() {
                return None;
            }
            found = Some(choice);
        }
    }
    found
}

pub fn kept_choice<'a>(
    choices: &'a [WorkspaceChoice],
    key: &str,
    scope: &erpx_ui::NavScope,
) -> Option<&'a WorkspaceChoice> {
    if key.trim().is_empty() {
        return None;
    }
    let raw = key.split('\u{1f}').next().unwrap_or_default();
    if dup_orgs(choices).contains(&raw.to_owned()) {
        return None;
    }
    let twins = twin_keys(choices);
    let mut found: Option<&WorkspaceChoice> = None;
    for choice in choices {
        if !has_twin(&twins, choice) && scoped_key(choice, scope).as_deref() == Some(key) {
            if found.is_some() {
                return None;
            }
            found = Some(choice);
        }
    }
    found
}

pub fn kept_path(
    choices: &[WorkspaceChoice],
    key: &str,
    scope: &erpx_ui::NavScope,
) -> Option<String> {
    kept_choice(choices, key, scope).map(open_path)
}

pub fn choice_still_valid(choices: &[WorkspaceChoice], stale: &WorkspaceChoice) -> bool {
    kept_raw(choices, stale).is_some_and(|fresh| {
        fresh.product == stale.product
            && fresh.company_id == stale.company_id
            && fresh.branch == stale.branch
            && fresh.scope == stale.scope
    })
}

fn branch_seg(choice: &WorkspaceChoice) -> &str {
    choice.scope.split(':').nth(2).unwrap_or_default().trim()
}

fn branch_ok(choice: &WorkspaceChoice, want: Option<&str>) -> bool {
    let raw = branch_seg(choice);
    if raw.is_empty() {
        return true;
    }
    erpx_client::slug(raw) && want == Some(raw)
}

fn dup_orgs(choices: &[WorkspaceChoice]) -> Vec<String> {
    let mut seen: Vec<(&str, &str)> = Vec::new();
    let mut bad: Vec<String> = Vec::new();
    for choice in choices.iter().filter(|c| choice_item(c).is_some()) {
        if seen
            .iter()
            .any(|(key, company)| *key == choice.key && *company != choice.company_id)
            && !bad.contains(&choice.key)
        {
            bad.push(choice.key.clone());
        }
        seen.push((choice.key.as_str(), choice.company_id.as_str()));
    }
    bad
}

fn twin_keys(choices: &[WorkspaceChoice]) -> Vec<(String, String, String)> {
    let mut seen: Vec<(String, String, String)> = Vec::new();
    let mut bad: Vec<(String, String, String)> = Vec::new();
    for choice in choices.iter().filter(|c| choice_item(c).is_some()) {
        let group = (
            choice.key.clone(),
            choice.company_id.clone(),
            branch_seg(choice).to_owned(),
        );
        if seen.contains(&group) && !bad.contains(&group) {
            bad.push(group.clone());
        }
        seen.push(group);
    }
    bad
}

fn has_twin(groups: &[(String, String, String)], choice: &WorkspaceChoice) -> bool {
    groups.iter().any(|group| {
        group.0 == choice.key && group.1 == choice.company_id && group.2 == branch_seg(choice)
    })
}

pub fn choice_ui_key(choice: &WorkspaceChoice) -> String {
    let branch = branch_seg(choice);
    let raw = format!("{}\u{1f}{}\u{1f}{}", choice.key, choice.company_id, branch);
    if raw.chars().count() <= erpx_ui::MAX_NAV_TEXT {
        return raw;
    }
    command_key(
        "workspace-choice.nav",
        &[choice.key.as_str(), choice.company_id.as_str(), branch],
    )
}

pub fn choice_item(choice: &WorkspaceChoice) -> Option<erpx_ui::NavItem> {
    let label = choice.label.trim();
    let id = choice_ui_key(choice);
    if choice.key.trim().is_empty()
        || id.chars().count() > erpx_ui::MAX_NAV_TEXT
        || choice.key.chars().any(|c| c.is_control())
        || label.is_empty()
        || label.chars().count() > erpx_ui::MAX_NAV_TEXT
        || choice.company_id.trim().is_empty()
        || choice.company_id.chars().any(|c| c.is_control())
        || !erpx_ui::safe_nav_href(&choice.target)
    {
        return None;
    }
    Some(erpx_ui::NavItem::new(
        id,
        label.to_owned(),
        choice.target.clone(),
    ))
}

pub fn live_scope(
    user: Option<&str>,
    company: &str,
    branch: Option<&str>,
    role: Option<&str>,
) -> Option<erpx_ui::NavScope> {
    let user = user?;
    let role = role?;
    if user.trim().is_empty()
        || user.trim() != user
        || company.trim().is_empty()
        || company.trim() != company
        || role.trim().is_empty()
        || role.trim() != role
    {
        return None;
    }
    erpx_ui::NavScope::new(
        user.to_owned(),
        company.to_owned(),
        branch.map(str::to_owned),
        role.to_owned(),
    )
}

pub fn window_scope(work: &erpx_client::WorkContext) -> Option<erpx_ui::NavScope> {
    if !work.valid() {
        return None;
    }
    let role = work.role()?;
    let scope = live_scope(
        work.user_id(),
        work.company_id()?,
        work.branch_slug(),
        Some(role),
    )?;
    erpx_ui::NavScope::from_work(work).filter(|shared| shared == &scope)
}

pub fn recovery_choices(choices: &[WorkspaceChoice]) -> Vec<WorkspaceChoice> {
    let bad = dup_orgs(choices);
    let amb = twin_keys(choices);
    choices
        .iter()
        .filter(|choice| {
            choice_item(choice).is_some() && !bad.contains(&choice.key) && !has_twin(&amb, choice)
        })
        .cloned()
        .collect()
}

pub fn visible_choices(
    choices: &[WorkspaceChoice],
    scope: &erpx_ui::NavScope,
    grant: &erpx_ui::NavGrant,
    now_ms: i64,
) -> Vec<WorkspaceChoice> {
    if !grant.is_live(now_ms) {
        return recovery_choices(choices);
    }
    let bad = dup_orgs(choices);
    let twins = twin_keys(choices);
    let items: Vec<erpx_ui::NavItem> = choices
        .iter()
        .filter(|choice| {
            choice.company_id == scope.company()
                && branch_ok(choice, scope.branch())
                && !bad.contains(&choice.key)
                && !has_twin(&twins, choice)
        })
        .filter_map(choice_item)
        .collect();
    let shown = match erpx_ui::NavState::new(scope.clone(), items, grant.clone(), None, now_ms) {
        Ok(state) => state.visible_ids(now_ms),
        Err(_) => Vec::new(),
    };
    choices
        .iter()
        .filter(|choice| {
            !bad.contains(&choice.key)
                && if choice.company_id == scope.company() {
                    choice_item(choice).is_some()
                        && !has_twin(&twins, choice)
                        && branch_ok(choice, scope.branch())
                        && shown.contains(&choice_ui_key(choice))
                } else {
                    choice_item(choice).is_some() && !has_twin(&twins, choice)
                }
        })
        .cloned()
        .collect()
}

pub fn direct_open_for(
    choices: &[WorkspaceChoice],
    launcher_open: bool,
    scope: &erpx_ui::NavScope,
    grant: &erpx_ui::NavGrant,
    now_ms: i64,
) -> Option<String> {
    if launcher_open || !grant.is_live(now_ms) {
        return None;
    }
    let shown = visible_choices(choices, scope, grant, now_ms);
    let mine: Vec<WorkspaceChoice> = shown
        .into_iter()
        .filter(|choice| choice.company_id == scope.company())
        .collect();
    direct_open(&mine, false)
}

pub fn direct_choice_for(
    choices: &[WorkspaceChoice],
    launcher_open: bool,
    scope: &erpx_ui::NavScope,
    grant: &erpx_ui::NavGrant,
    now_ms: i64,
) -> Option<WorkspaceChoice> {
    if launcher_open || !grant.is_live(now_ms) {
        return None;
    }
    let mut mine = visible_choices(choices, scope, grant, now_ms)
        .into_iter()
        .filter(|choice| choice.company_id == scope.company());
    let choice = mine.next()?;
    if mine.next().is_some() || choice_item(&choice).is_none() || choice.target.is_empty() {
        return None;
    }
    Some(choice)
}

pub fn fresh_choice<'a>(
    choices: &'a [WorkspaceChoice],
    stale: &WorkspaceChoice,
) -> Option<&'a WorkspaceChoice> {
    kept_raw(choices, stale)
}

pub fn choice_context_key(slug: &str, scope: &erpx_ui::NavScope) -> String {
    format!(
        "{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}",
        slug,
        scope.user(),
        scope.company(),
        scope.branch().unwrap_or_default(),
        scope.role()
    )
}

#[cfg(test)]
mod tests {
    use super::{
        choice_context_key, choice_item, choice_still_valid, choice_ui_key, direct_choice_for,
        direct_open, direct_open_for, fresh_choice, go_to, kept_choice, kept_path, live_scope,
        native_target, open_path, provider_entry, recovery_choices, scoped_key, selected_provider,
        visible_choices, window_scope, ChoiceError, ChoicePort, Entry, HttpChoicePort,
        ProviderChoice, ProviderCtx, WorkspaceChoice,
    };
    use erpx_client::{Transport, TransportResponse};
    use std::sync::{Arc, Mutex};

    type Call = (String, String, Vec<(String, String)>, Option<String>);

    #[derive(Clone)]
    struct Fake {
        calls: Arc<Mutex<Vec<Call>>>,
        status: u16,
        body: String,
    }

    impl Fake {
        fn reply(status: u16, body: &str) -> Self {
            Self {
                calls: Arc::new(Mutex::new(Vec::new())),
                status,
                body: body.to_owned(),
            }
        }

        fn send(
            &self,
            method: &str,
            url: &str,
            headers: &[(String, String)],
            body: Option<&str>,
        ) -> Result<TransportResponse, String> {
            self.calls.lock().expect("calls").push((
                method.to_owned(),
                url.to_owned(),
                headers.to_vec(),
                body.map(str::to_owned),
            ));
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }
    }

    impl Transport for Fake {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.send("GET", url, headers, None)
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.send("POST", url, headers, Some(body))
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("unused".into())
        }
    }

    fn port(fake: Fake) -> (HttpChoicePort<Fake>, Arc<Mutex<Vec<Call>>>) {
        let calls = fake.calls.clone();
        (
            HttpChoicePort::new(
                "https://acme.example.test",
                vec![
                    ("cookie".to_owned(), "session=1".to_owned()),
                    ("x-erpx-context-company".to_owned(), "co-other".to_owned()),
                ],
                fake,
            ),
            calls,
        )
    }

    fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers
            .iter()
            .find(|(seen, _)| seen.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    const CONTEXT: &str = r#"{"data":{"user":{"id":"u-1","name":"U One","email":"u@example.test"},"workspaces":[{"key":"https://sales.example.test/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fsales","label":"Acme \u00b7 Acme Co \u00b7 Sales","kind":"work","holding":"Acme","company":"Acme Co","workspace":"Acme Co","branch":null,"scope":{"kind":"holding","holdingSlug":"acme"},"purchasePurpose":null,"sourceRecord":false,"management":false,"productId":"sales","companyId":"co-acme","target":"/holdings/acme/sales"},{"key":"https://apps.example.test/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome","label":"Acme \u00b7 Acme Co \u00b7 Feed","kind":"work","holding":"Acme","company":"Acme Co","workspace":"Acme Co","branch":null,"scope":{"kind":"holding","holdingSlug":"acme"},"purchasePurpose":null,"sourceRecord":false,"management":false,"productId":"apps","companyId":"co-acme","target":"/holdings/acme/home"}],"workspace":null,"roles":[],"revision":0,"provider":null}}"#;

    #[test]
    fn list_reads_choices_with_get_only_and_no_company_header() {
        let (port, calls) = port(Fake::reply(200, CONTEXT));
        let choices = port.list().expect("list");
        assert_eq!(choices.len(), 2);
        assert_eq!(choices[0].product, "sales");
        assert_eq!(choices[0].company_id, "co-acme");
        assert_eq!(choices[0].target, "/holdings/acme/sales");
        assert_eq!(choices[0].scope, "holding:acme::");
        assert_eq!(choices[1].product, "apps");
        let calls = calls.lock().expect("calls");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "https://acme.example.test/api/v1/account/switcher-context"
        );
        assert_eq!(calls[0].3, None);
        assert_eq!(header(&calls[0].2, "x-erpx-context-company"), None);
        assert_eq!(header(&calls[0].2, "origin"), None);
        assert_eq!(header(&calls[0].2, "cookie"), Some("session=1"));
    }

    #[test]
    fn preview_reads_roles_for_one_workspace_and_posts_nothing() {
        let body = r#"{"data":{"workspaces":[],"workspace":{"key":"k1"},"roles":[{"id":"as-1","label":"Manager","version":2,"selected":true},{"id":"as-2","label":"Clerk","version":"abc","selected":false}],"revision":5}}"#;
        let (port, calls) = port(Fake::reply(200, body));
        let preview = port
            .preview("https://x.test/launch?a=1&b=2")
            .expect("preview");
        assert_eq!(preview.revision, 5);
        assert_eq!(preview.roles.len(), 2);
        assert_eq!(preview.roles[0].version, "2");
        assert!(preview.roles[0].selected);
        assert_eq!(preview.roles[1].version, "abc");
        let calls = calls.lock().expect("calls");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert!(calls[0].1.contains("%3Fa%3D1"));
        assert_eq!(calls[0].3, None);
    }

    #[test]
    fn preview_skips_control_and_duplicate_roles() {
        let body = r#"{"data":{"workspaces":[],"workspace":{"key":"k1"},"roles":[{"id":"as-1","label":"Manager","version":2,"selected":true},{"id":"as-1","label":"Copy","version":"2","selected":false},{"id":"as-1","label":"Newer","version":3,"selected":false},{"id":"a\u001fb","label":"Trap","version":"c","selected":false},{"id":"a","label":"Trap2","version":"b\u001fc","selected":false},{"id":"ok","label":"BadVersion","version":"v\u001fx","selected":false},{"id":"nul\u0000id","label":"Nul","version":"1","selected":false},{"id":"as-2","label":"Clerk","version":"abc","selected":false}],"revision":5}}"#;
        let (port, _) = port(Fake::reply(200, body));
        let preview = port.preview("k1").expect("preview");
        assert_eq!(preview.roles.len(), 3);
        assert_eq!(preview.roles[0].id, "as-1");
        assert_eq!(preview.roles[0].version, "2");
        assert_eq!(preview.roles[0].label, "Manager");
        assert!(preview.roles[0].selected);
        assert_eq!(preview.roles[1].id, "as-1");
        assert_eq!(preview.roles[1].version, "3");
        assert_eq!(preview.roles[2].id, "as-2");
        assert_eq!(preview.roles[2].version, "abc");
    }

    #[test]
    fn expired_session_is_unauthenticated() {
        let (port, _) = port(Fake::reply(
            401,
            r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in to continue."}}"#,
        ));
        assert!(matches!(port.list(), Err(ChoiceError::Unauthenticated(_))));
    }

    fn choice(product: &str, company: &str, scope: &str, target: &str) -> WorkspaceChoice {
        WorkspaceChoice {
            key: format!("key-{product}-{company}"),
            label: product.to_owned(),
            kind: "work".to_owned(),
            holding: "Acme".to_owned(),
            company: "Acme Co".to_owned(),
            workspace: "Acme Co".to_owned(),
            branch: None,
            product: product.to_owned(),
            company_id: company.to_owned(),
            target: target.to_owned(),
            scope: scope.to_owned(),
        }
    }

    #[test]
    fn native_target_resolves_only_fresh_exact_holding_choices() {
        let good = choice(
            "finance",
            "co-acme",
            "holding:acme::",
            "/holdings/acme/home",
        );
        assert_eq!(
            native_target(&[good.clone()], &good, "acme"),
            Some((crate::select::Product::Finance, "co-acme".to_owned()))
        );
        assert_eq!(native_target(&[good.clone()], &good, "north"), None);
        assert_eq!(native_target(&[good.clone()], &good, ""), None);
        let mut moved = good.clone();
        moved.company_id = "co-other".to_owned();
        assert_eq!(native_target(&[good.clone()], &moved, "acme"), None);
        let mut stale = good.clone();
        stale.scope = "holding:acme:bangkok:".to_owned();
        stale.branch = Some("bangkok".to_owned());
        assert_eq!(native_target(&[good.clone()], &stale, "acme"), None);
        let twin = WorkspaceChoice {
            key: good.key.clone(),
            label: "Other".to_owned(),
            ..good.clone()
        };
        assert_eq!(native_target(&[good.clone(), twin], &good, "acme"), None);
        let dup = WorkspaceChoice {
            company_id: "co-other".to_owned(),
            ..good.clone()
        };
        assert_eq!(native_target(&[good.clone(), dup], &good, "acme"), None);
        let unknown = choice("nope", "co-acme", "holding:acme::", "/holdings/acme/home");
        assert_eq!(native_target(&[unknown.clone()], &unknown, "acme"), None);
        let evil = choice("finance", "co-acme", "holding:acme::", "//evil.example/x");
        assert_eq!(native_target(&[evil.clone()], &evil, "acme"), None);
        let blank_company = WorkspaceChoice {
            company_id: " ".to_owned(),
            ..good.clone()
        };
        assert_eq!(
            native_target(&[blank_company.clone()], &blank_company, "acme"),
            None
        );
    }

    #[test]
    fn direct_open_needs_one_scope_one_company_and_one_feed() {
        let sole = vec![choice(
            "apps",
            "co-acme",
            "holding:acme::",
            "/holdings/acme/home",
        )];
        assert_eq!(
            direct_open(&sole, false).as_deref(),
            Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome")
        );
        assert_eq!(direct_open(&sole, true), None);
        let with_sales = vec![
            choice("apps", "co-acme", "holding:acme::", "/holdings/acme/home"),
            choice("sales", "co-acme", "holding:acme::", "/holdings/acme/sales"),
        ];
        assert!(direct_open(&with_sales, false).is_some());
        let two_scopes = vec![
            choice("apps", "co-acme", "holding:acme::", "/holdings/acme/home"),
            choice(
                "sales",
                "co-acme",
                "branch:acme:main:",
                "/holdings/acme/sales",
            ),
        ];
        assert_eq!(direct_open(&two_scopes, false), None);
        let two_companies = vec![
            choice("apps", "co-acme", "holding:acme::", "/holdings/acme/home"),
            choice(
                "sales",
                "co-other",
                "holding:acme::",
                "/holdings/acme/sales",
            ),
        ];
        assert_eq!(direct_open(&two_companies, false), None);
        let no_feed = vec![choice(
            "sales",
            "co-acme",
            "holding:acme::",
            "/holdings/acme/sales",
        )];
        assert_eq!(direct_open(&no_feed, false), None);
        assert_eq!(direct_open(&[], false), None);
    }

    #[test]
    fn open_path_rejects_open_redirect_targets() {
        let evil = choice("apps", "co-acme", "holding:acme::", "//evil.example/x");
        assert_eq!(open_path(&evil), "/launch?companyId=co-acme&next=%2F");
    }

    const NOW: i64 = 1_700_000_000_000;

    fn scope() -> erpx_ui::NavScope {
        erpx_ui::NavScope::new("u-1", "co-acme", Some("bangkok".to_owned()), "manager")
            .expect("scope")
    }

    fn grant() -> erpx_ui::NavGrant {
        erpx_ui::NavGrant::live(Vec::new())
    }

    #[test]
    fn live_scope_needs_user_role_and_slug_branch() {
        assert!(live_scope(None, "co-acme", None, Some("manager")).is_none());
        assert!(live_scope(Some("u-1"), "co-acme", None, None).is_none());
        assert!(live_scope(Some("u-1"), "co-acme", Some("Bad Branch"), Some("manager")).is_none());
        assert!(live_scope(Some("  "), "co-acme", None, Some("manager")).is_none());
        assert!(live_scope(Some("u-1"), " ", None, Some("manager")).is_none());
        assert!(live_scope(Some("u-1"), "co-acme", None, Some("")).is_none());
        assert!(live_scope(Some("u-1"), "co-acme", None, Some("  ")).is_none());
        assert!(live_scope(Some("u-1"), "co-acme", None, Some(" manager")).is_none());
        assert!(live_scope(Some("u-1"), "co-acme", None, Some("manager ")).is_none());
        assert!(live_scope(Some("u-1"), "co-acme", None, Some("ma\tnager")).is_none());
        let ok =
            live_scope(Some("u-1"), "co-acme", Some("bangkok"), Some("manager")).expect("scope");
        assert_eq!(ok.company(), "co-acme");
        assert_eq!(ok.branch(), Some("bangkok"));
        assert_eq!(ok.role(), "manager");
    }

    #[test]
    fn visible_choices_hide_dead_expired_unsafe_and_wrong_branch() {
        let good = choice("apps", "co-acme", "holding:acme::", "/holdings/acme/home");
        let evil = choice("sales", "co-acme", "holding:acme::", "//evil.example/x");
        let north = choice(
            "sales",
            "co-acme",
            "branch:acme:north:",
            "/holdings/acme/sales",
        );
        let rows = vec![good.clone(), evil, north.clone()];
        assert_eq!(
            visible_choices(&rows, &scope(), &grant(), NOW),
            vec![good.clone()]
        );
        assert_eq!(
            visible_choices(&rows, &scope(), &erpx_ui::NavGrant::dead(), NOW),
            vec![good.clone(), north.clone()]
        );
        let expired = erpx_ui::NavGrant::new(Vec::new(), true, Some(NOW - 1));
        assert_eq!(
            visible_choices(&rows, &scope(), &expired, NOW),
            vec![good.clone(), north]
        );
    }

    #[test]
    fn recovery_choices_keep_only_safe_switch_targets() {
        let good = choice("apps", "co-acme", "holding:acme::", "/holdings/acme/home");
        let other = choice(
            "sales",
            "co-other",
            "holding:acme::",
            "/holdings/acme/sales",
        );
        let evil = choice("sales", "co-other", "holding:acme::", "//evil.example/x");
        let no_company = choice("sales", "", "holding:acme::", "/holdings/acme/sales");
        let rows = vec![good.clone(), evil, other.clone(), no_company];
        assert_eq!(recovery_choices(&rows), vec![good, other]);
        assert!(!go_to(&rows[1]));
    }

    #[test]
    fn visible_choices_keep_safe_switch_targets_in_other_companies() {
        let mine = choice("apps", "co-acme", "holding:acme::", "/holdings/acme/home");
        let other = choice(
            "sales",
            "co-other",
            "holding:acme::",
            "/holdings/acme/sales",
        );
        let other_evil = choice("sales", "co-other", "holding:acme::", "//evil.example/x");
        let rows = vec![mine.clone(), other.clone(), other_evil];
        assert_eq!(
            visible_choices(&rows, &scope(), &grant(), NOW),
            vec![mine, other]
        );
    }

    #[test]
    fn visible_choices_reject_same_key_twins_in_current_company() {
        let good = choice("apps", "co-acme", "holding:acme::", "/holdings/acme/home");
        let evil_twin = WorkspaceChoice {
            target: "//evil.example/x".to_owned(),
            ..good.clone()
        };
        let blank_twin = WorkspaceChoice {
            label: "  ".to_owned(),
            ..good.clone()
        };
        assert_eq!(
            visible_choices(&[good.clone(), evil_twin.clone()], &scope(), &grant(), NOW),
            vec![good.clone()]
        );
        assert_eq!(
            visible_choices(&[blank_twin, good.clone()], &scope(), &grant(), NOW),
            vec![good.clone()]
        );
        let stale_twin = WorkspaceChoice {
            target: "/holdings/acme/old".to_owned(),
            ..good.clone()
        };
        let solo = choice("sales", "co-acme", "holding:acme::", "/holdings/acme/sales");
        let rows = vec![stale_twin.clone(), good.clone(), solo.clone()];
        assert_eq!(
            visible_choices(&rows, &scope(), &grant(), NOW),
            vec![solo.clone()]
        );
        assert_eq!(
            direct_open_for(&rows[..2], false, &scope(), &grant(), NOW),
            None
        );
        let win = scope();
        let token = scoped_key(&good, &win).expect("token");
        assert_eq!(kept_choice(&rows[..2], &token, &win), None);
        assert_eq!(kept_path(&rows[..2], &token, &win), None);
        assert!(!choice_still_valid(&rows[..2], &good));
        assert_eq!(
            visible_choices(&rows[..2], &scope(), &erpx_ui::NavGrant::dead(), NOW),
            Vec::new()
        );
        assert_eq!(recovery_choices(&rows), vec![solo.clone()]);
    }

    #[test]
    fn other_company_and_recovery_hide_valid_twins_but_keep_branch_variants() {
        let mine = choice("apps", "co-acme", "holding:acme::", "/holdings/acme/home");
        let mut twin_a = choice(
            "sales",
            "co-other",
            "holding:acme::",
            "/holdings/acme/sales",
        );
        twin_a.key = "twin".to_owned();
        let mut twin_b = twin_a.clone();
        twin_b.target = "/holdings/acme/old".to_owned();
        let solo_other = choice("apps", "co-other", "holding:acme::", "/holdings/acme/home");
        let rows = vec![mine.clone(), twin_a, twin_b, solo_other.clone()];
        assert_eq!(
            visible_choices(&rows, &scope(), &grant(), NOW),
            vec![mine.clone(), solo_other.clone()]
        );
        assert_eq!(recovery_choices(&rows), vec![mine, solo_other]);
        let mut bangkok = choice(
            "sales",
            "co-other",
            "branch:acme:bangkok:",
            "/holdings/acme/sales",
        );
        bangkok.key = "twin-branch".to_owned();
        let mut north = choice(
            "sales",
            "co-other",
            "branch:acme:north:",
            "/holdings/acme/sales",
        );
        north.key = "twin-branch".to_owned();
        let variants = vec![bangkok.clone(), north.clone()];
        assert_eq!(
            recovery_choices(&variants),
            vec![bangkok.clone(), north.clone()]
        );
        assert_eq!(
            visible_choices(&variants, &scope(), &grant(), NOW),
            vec![bangkok.clone(), north.clone()]
        );
        let mut same_branch_other = choice(
            "sales",
            "co-other",
            "branch:acme:bangkok:",
            "/holdings/acme/sales",
        );
        same_branch_other.key = "key-sales-co-other".to_owned();
        let mut same_branch_mine = bangkok;
        same_branch_mine.key = "key-sales-co-acme".to_owned();
        same_branch_mine.company_id = "co-acme".to_owned();
        let cross_company = vec![same_branch_mine.clone(), same_branch_other.clone()];
        assert_eq!(
            recovery_choices(&cross_company),
            vec![same_branch_mine.clone(), same_branch_other.clone()]
        );
        assert_eq!(
            visible_choices(&cross_company, &scope(), &grant(), NOW),
            vec![same_branch_mine, same_branch_other]
        );
    }

    #[test]
    fn still_valid_and_provider_entry_keep_exact_branch_variant() {
        let mut bangkok = choice(
            "sales",
            "co-other",
            "branch:acme:bangkok:",
            "/holdings/acme/sales",
        );
        bangkok.key = "twin-branch".to_owned();
        let mut north = choice(
            "sales",
            "co-other",
            "branch:acme:north:",
            "/holdings/acme/sales",
        );
        north.key = "twin-branch".to_owned();
        let variants = vec![bangkok.clone(), north.clone()];
        assert!(choice_still_valid(&variants, &bangkok));
        assert!(choice_still_valid(&variants, &north));
        let mut east = north.clone();
        east.scope = "branch:acme:east:".to_owned();
        assert!(!choice_still_valid(&variants, &east));
        let dup = vec![bangkok.clone(), bangkok.clone()];
        assert!(!choice_still_valid(&dup, &bangkok));
        let entry = Entry {
            choices: variants,
            workspace: Some(bangkok),
            provider: Some(provider("prov-a")),
        };
        assert_eq!(
            provider_entry("admin", &entry, "").as_deref(),
            Some("/provider")
        );
    }

    #[test]
    fn still_valid_rejects_same_branch_scope_twin_but_keeps_branch_variant() {
        let base = choice("apps", "co-acme", "holding:acme::", "/holdings/acme/home");
        let dept_twin = WorkspaceChoice {
            scope: "holding:acme::sales".to_owned(),
            target: "/holdings/acme/sales".to_owned(),
            ..base.clone()
        };
        let rows = vec![base.clone(), dept_twin];
        assert!(!choice_still_valid(&rows, &base));
        let win = scope();
        let token = scoped_key(&base, &win).expect("token");
        assert_eq!(kept_choice(&rows, &token, &win), None);
        let entry = Entry {
            choices: rows.clone(),
            workspace: Some(base.clone()),
            provider: Some(provider("prov-a")),
        };
        assert_eq!(provider_entry("admin", &entry, ""), None);
        assert_eq!(visible_choices(&rows, &win, &grant(), NOW), Vec::new());
        assert_eq!(recovery_choices(&rows), Vec::new());
        let mut north = base.clone();
        north.scope = "branch:acme:north:".to_owned();
        let mut south = base.clone();
        south.scope = "branch:acme:south:".to_owned();
        let variants = vec![north.clone(), south.clone()];
        assert!(choice_still_valid(&variants, &north));
        assert!(choice_still_valid(&variants, &south));
    }

    #[test]
    fn ui_key_distinguishes_branch_variants_and_current_company_shows_both() {
        let mut holding = choice("sales", "co-acme", "holding:acme::", "/holdings/acme/sales");
        holding.key = "multi".to_owned();
        let mut br = choice(
            "sales",
            "co-acme",
            "branch:acme:bangkok:",
            "/holdings/acme/sales",
        );
        br.key = "multi".to_owned();
        assert_ne!(choice_ui_key(&holding), choice_ui_key(&br));
        assert_eq!(
            choice_item(&holding).map(|item| item.id().to_owned()),
            Some(choice_ui_key(&holding))
        );
        let rows = vec![holding.clone(), br.clone()];
        assert_eq!(
            visible_choices(&rows, &scope(), &grant(), NOW),
            vec![holding, br]
        );
    }

    #[test]
    fn ui_key_hashes_long_composite_within_nav_bound() {
        let mut holding = choice("sales", "co-acme", "holding:acme::", "/holdings/acme/sales");
        holding.key = "k".repeat(120);
        let mut br = choice(
            "sales",
            "co-acme",
            "branch:acme:bangkok:",
            "/holdings/acme/sales",
        );
        br.key = "k".repeat(120);
        for row in [&holding, &br] {
            let id = choice_ui_key(row);
            assert!(id.chars().count() <= erpx_ui::MAX_NAV_TEXT);
            assert_eq!(choice_item(row).map(|item| item.id().to_owned()), Some(id));
        }
        assert_ne!(choice_ui_key(&holding), choice_ui_key(&br));
        assert_eq!(choice_ui_key(&br), choice_ui_key(&br));
        let mut shifted = holding.clone();
        shifted.key = format!("{}c", "k".repeat(119));
        shifted.company_id = "o-acme".to_owned();
        assert_ne!(choice_ui_key(&holding), choice_ui_key(&shifted));
        let rows = vec![holding.clone(), br.clone()];
        assert_eq!(
            visible_choices(&rows, &scope(), &grant(), NOW),
            vec![holding.clone(), br]
        );
        let mut long_key = holding.clone();
        long_key.key = "k".repeat(200);
        let long_id = choice_ui_key(&long_key);
        assert!(long_id.chars().count() <= erpx_ui::MAX_NAV_TEXT);
        assert_eq!(
            choice_item(&long_key).map(|item| item.id().to_owned()),
            Some(long_id)
        );
        assert!(scoped_key(&long_key, &scope()).is_some());
    }

    #[test]
    fn direct_open_for_needs_a_live_grant_and_safe_feed_target() {
        let sole = vec![choice(
            "apps",
            "co-acme",
            "holding:acme::",
            "/holdings/acme/home",
        )];
        assert_eq!(
            direct_open_for(&sole, false, &scope(), &grant(), NOW).as_deref(),
            Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome")
        );
        assert_eq!(direct_open_for(&sole, true, &scope(), &grant(), NOW), None);
        assert_eq!(
            direct_open_for(&sole, false, &scope(), &erpx_ui::NavGrant::dead(), NOW),
            None
        );
        let expired = erpx_ui::NavGrant::new(Vec::new(), true, Some(NOW - 1));
        assert_eq!(direct_open_for(&sole, false, &scope(), &expired, NOW), None);
        let evil = vec![choice(
            "apps",
            "co-acme",
            "holding:acme::",
            "//evil.example/x",
        )];
        assert_eq!(direct_open_for(&evil, false, &scope(), &grant(), NOW), None);
        assert_eq!(direct_open(&evil, false), None);
    }

    #[test]
    fn direct_open_for_never_auto_opens_other_company_or_dead_grant() {
        let other_sole = choice("apps", "co-other", "holding:acme::", "/holdings/acme/home");
        let rows = vec![other_sole];
        assert_eq!(direct_open_for(&rows, false, &scope(), &grant(), NOW), None);
        let mine = vec![choice(
            "apps",
            "co-acme",
            "holding:acme::",
            "/holdings/acme/home",
        )];
        assert_eq!(
            direct_open_for(&mine, false, &scope(), &erpx_ui::NavGrant::dead(), NOW),
            None
        );
        let mixed = vec![rows[0].clone(), mine[0].clone()];
        assert_eq!(
            direct_open_for(&mixed, false, &scope(), &grant(), NOW).as_deref(),
            Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome")
        );
    }

    #[test]
    fn direct_choice_for_returns_only_a_sole_live_choice_in_scope() {
        let finance = choice(
            "finance",
            "co-acme",
            "holding:acme::",
            "/holdings/acme/finance",
        );
        let sole = vec![finance.clone()];
        assert_eq!(
            direct_choice_for(&sole, false, &scope(), &grant(), NOW),
            Some(finance.clone())
        );
        assert_eq!(
            native_target(&sole, &finance, "acme"),
            Some((crate::select::Product::Finance, "co-acme".to_owned()))
        );
        assert_eq!(fresh_choice(&sole, &finance), Some(&finance));
        assert_eq!(
            direct_choice_for(&sole, true, &scope(), &grant(), NOW),
            None
        );
        assert_eq!(
            direct_choice_for(&sole, false, &scope(), &erpx_ui::NavGrant::dead(), NOW),
            None
        );
        let pair = vec![
            finance.clone(),
            choice("apps", "co-acme", "holding:acme::", "/holdings/acme/home"),
        ];
        assert_eq!(
            direct_choice_for(&pair, false, &scope(), &grant(), NOW),
            None
        );
        let other = vec![choice(
            "finance",
            "co-other",
            "holding:acme::",
            "/holdings/acme/finance",
        )];
        assert_eq!(
            direct_choice_for(&other, false, &scope(), &grant(), NOW),
            None
        );
        let evil = vec![choice(
            "finance",
            "co-acme",
            "holding:acme::",
            "//evil.example/x",
        )];
        assert_eq!(
            direct_choice_for(&evil, false, &scope(), &grant(), NOW),
            None
        );
        let moved = WorkspaceChoice {
            target: "/holdings/acme/other-finance".to_owned(),
            ..finance.clone()
        };
        let fresh = [moved];
        assert_eq!(fresh_choice(&fresh, &finance), Some(&fresh[0]));
        assert_eq!(fresh_choice(&sole, &evil[0]), Some(&finance));
    }

    #[test]
    fn choice_context_key_changes_with_user_holding_and_context() {
        let base = scope();
        let key = choice_context_key("acme", &base);
        assert_eq!(key, choice_context_key("acme", &base));
        assert_ne!(key, choice_context_key("north", &base));
        let other_user =
            live_scope(Some("u-2"), "co-acme", Some("bangkok"), Some("manager")).expect("scope");
        assert_ne!(key, choice_context_key("acme", &other_user));
        let other_role =
            live_scope(Some("u-1"), "co-acme", Some("bangkok"), Some("cashier")).expect("scope");
        assert_ne!(key, choice_context_key("acme", &other_role));
        let other_branch =
            live_scope(Some("u-1"), "co-acme", Some("north"), Some("manager")).expect("scope");
        assert_ne!(key, choice_context_key("acme", &other_branch));
    }

    #[test]
    fn stale_selected_workspace_missing_from_authorized_list_is_dropped() {
        let stale = choice("apps", "co-acme", "holding:acme::", "/holdings/acme/home");
        let foreign = choice("apps", "co-other", "holding:acme::", "/holdings/acme/home");
        let win = scope();
        let token = scoped_key(&stale, &win).expect("token");
        let authorized = vec![foreign.clone()];
        assert_eq!(kept_choice(&authorized, &token, &win), None);
        assert_eq!(kept_path(&authorized, &token, &win), None);
        assert!(!choice_still_valid(&authorized, &stale));
        assert_eq!(kept_choice(&authorized, "", &win), None);
        assert_eq!(kept_choice(&authorized, "  ", &win), None);
        assert_eq!(kept_choice(&authorized, &stale.key, &win), None);
        let moved = WorkspaceChoice {
            target: "/holdings/acme/feed".to_owned(),
            ..stale.clone()
        };
        let refreshed = vec![moved.clone(), foreign];
        assert_eq!(kept_choice(&refreshed, &token, &win), Some(&moved));
        assert_eq!(
            kept_path(&refreshed, &token, &win).as_deref(),
            Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Ffeed")
        );
        assert!(choice_still_valid(&refreshed, &stale));
        let foreign_row = WorkspaceChoice {
            company_id: "co-other".to_owned(),
            ..stale.clone()
        };
        assert!(!choice_still_valid(&[foreign_row], &stale));
        let evil = WorkspaceChoice {
            target: "//evil.example/x".to_owned(),
            ..stale.clone()
        };
        assert_eq!(kept_choice(&[evil], &token, &win), None);
    }

    #[test]
    fn restored_choice_rejects_missing_or_changed_product_in_same_company() {
        let stale = choice("sales", "co-acme", "holding:acme::", "/holdings/acme/sales");
        let win = scope();
        let token = scoped_key(&stale, &win).expect("token");
        let changed = WorkspaceChoice {
            product: "finance".to_owned(),
            ..stale.clone()
        };
        assert_eq!(kept_choice(&[changed.clone()], &token, &win), None);
        assert_eq!(kept_path(&[changed.clone()], &token, &win), None);
        assert!(!choice_still_valid(&[changed.clone()], &stale));
        let missing = WorkspaceChoice {
            product: String::new(),
            ..stale.clone()
        };
        assert_eq!(kept_choice(&[missing.clone()], &token, &win), None);
        assert_eq!(kept_path(&[missing.clone()], &token, &win), None);
        assert!(!choice_still_valid(&[missing.clone()], &stale));
        assert_eq!(scoped_key(&missing, &win), None);
        let blank_stale = WorkspaceChoice {
            product: "  ".to_owned(),
            ..stale.clone()
        };
        assert_eq!(scoped_key(&blank_stale, &win), None);
        assert!(!choice_still_valid(&[stale.clone()], &blank_stale));
        let entry = Entry {
            choices: vec![changed],
            workspace: Some(stale.clone()),
            provider: Some(provider("prov-a")),
        };
        assert_eq!(provider_entry("admin", &entry, ""), None);
        let refreshed = WorkspaceChoice {
            target: "/holdings/acme/feed".to_owned(),
            ..stale.clone()
        };
        assert_eq!(
            kept_choice(&[refreshed.clone()], &token, &win),
            Some(&refreshed)
        );
        assert!(choice_still_valid(&[refreshed], &stale));
    }

    #[test]
    fn deleted_start_page_cannot_reopen_via_scope_or_product_twin_but_holding_fallback_keeps() {
        let win = scope();
        let base = choice("apps", "co-acme", "holding:acme::", "/holdings/acme/home");
        let token = scoped_key(&base, &win).expect("token");
        let dept_twin = WorkspaceChoice {
            scope: "holding:acme::sales".to_owned(),
            target: "/holdings/acme/sales".to_owned(),
            ..base.clone()
        };
        assert_eq!(kept_choice(&[dept_twin], &token, &win), None);
        let branch_base = choice(
            "apps",
            "co-acme",
            "branch:acme:bangkok:",
            "/holdings/acme/branch-home",
        );
        let branch_token = scoped_key(&branch_base, &win).expect("branch token");
        assert_eq!(kept_choice(&[base.clone()], &branch_token, &win), None);
        assert_eq!(kept_path(&[base.clone()], &branch_token, &win), None);
        let sales_twin = WorkspaceChoice {
            product: "sales".to_owned(),
            target: "/holdings/acme/sales".to_owned(),
            ..base.clone()
        };
        assert_eq!(kept_choice(&[base.clone(), sales_twin], &token, &win), None);
        let moved = WorkspaceChoice {
            target: "/holdings/acme/feed".to_owned(),
            ..base.clone()
        };
        assert_eq!(kept_choice(&[moved.clone()], &token, &win), Some(&moved));
        assert_eq!(
            kept_path(&[moved], &token, &win).as_deref(),
            Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Ffeed")
        );
    }

    #[test]
    fn blank_title_and_duplicate_key_across_orgs_never_render_or_keep() {
        let stale = choice("apps", "co-acme", "holding:acme::", "/holdings/acme/home");
        let win = scope();
        let token = scoped_key(&stale, &win).expect("token");
        let blank = WorkspaceChoice {
            label: "  ".to_owned(),
            ..stale.clone()
        };
        assert_eq!(kept_choice(&[blank.clone()], &token, &win), None);
        assert_eq!(kept_path(&[blank.clone()], &token, &win), None);
        assert!(!go_to(&blank));
        assert_eq!(recovery_choices(&[blank.clone()]), Vec::new());
        assert_eq!(
            visible_choices(&[blank.clone()], &scope(), &grant(), NOW),
            Vec::new()
        );
        assert_eq!(
            visible_choices(&[blank], &scope(), &erpx_ui::NavGrant::dead(), NOW),
            Vec::new()
        );
        let dup_other = WorkspaceChoice {
            company_id: "co-other".to_owned(),
            ..stale.clone()
        };
        let solo = choice("sales", "co-acme", "holding:acme::", "/holdings/acme/sales");
        let rows = vec![stale.clone(), dup_other, solo.clone()];
        assert_eq!(kept_choice(&rows, &token, &win), None);
        assert_eq!(kept_path(&rows, &token, &win), None);
        assert!(!choice_still_valid(&rows, &stale));
        assert_eq!(recovery_choices(&rows), vec![solo.clone()]);
        assert_eq!(
            visible_choices(&rows, &scope(), &grant(), NOW),
            vec![solo.clone()]
        );
        assert_eq!(
            visible_choices(&rows, &scope(), &erpx_ui::NavGrant::dead(), NOW),
            vec![solo.clone()]
        );
        let solo_token = scoped_key(&solo, &win).expect("solo token");
        assert_eq!(kept_choice(&rows, &solo_token, &win), rows.get(2));
    }

    fn work(role: Option<&str>, branch: Option<&str>) -> erpx_client::WorkContext {
        erpx_client::WorkContext::new(
            true,
            Vec::new(),
            Vec::new(),
            role.map(str::to_owned),
            branch.map(str::to_owned),
            None,
            None,
        )
        .with_user_id(Some("u-1".to_owned()))
        .with_company(Some("co-acme".to_owned()), None, None)
    }

    #[test]
    fn window_scope_never_inherits_fallback_role_for_a_malformed_role() {
        for role in [
            None,
            Some(""),
            Some("  "),
            Some(" manager"),
            Some("ma\tnager"),
        ] {
            assert_eq!(window_scope(&work(role, Some("bangkok"))), None);
        }
        let dead = erpx_client::WorkContext::new(
            false,
            Vec::new(),
            Vec::new(),
            Some("manager".to_owned()),
            Some("bangkok".to_owned()),
            None,
            None,
        )
        .with_user_id(Some("u-1".to_owned()))
        .with_company(Some("co-acme".to_owned()), None, None);
        assert_eq!(window_scope(&dead), None);
        let ok = window_scope(&work(Some("manager"), Some("bangkok"))).expect("scope");
        assert_eq!(ok.user(), "u-1");
        assert_eq!(ok.company(), "co-acme");
        assert_eq!(ok.branch(), Some("bangkok"));
        assert_eq!(ok.role(), "manager");
    }

    #[test]
    fn same_workspace_on_two_windows_keeps_separate_branches() {
        let bangkok_row = choice(
            "sales",
            "co-acme",
            "branch:acme:bangkok:",
            "/holdings/acme/sales",
        );
        let north_row = choice(
            "sales",
            "co-acme",
            "branch:acme:north:",
            "/holdings/acme/sales",
        );
        let rows = vec![bangkok_row.clone(), north_row.clone()];
        let win_a = window_scope(&work(Some("manager"), Some("bangkok"))).expect("scope");
        let win_b = window_scope(&work(Some("manager"), Some("north"))).expect("scope");
        assert_ne!(win_a, win_b);
        assert_eq!(win_a.role(), win_b.role());
        assert_eq!(
            visible_choices(&rows, &win_a, &grant(), NOW),
            vec![bangkok_row.clone()]
        );
        assert_eq!(
            visible_choices(&rows, &win_b, &grant(), NOW),
            vec![north_row]
        );
        assert_eq!(window_scope(&work(Some("  "), Some("north"))), None);
        assert_eq!(
            visible_choices(&rows, &win_a, &grant(), NOW),
            vec![bangkok_row]
        );
    }

    #[test]
    fn scoped_selection_is_rejected_across_windows_with_other_company_branch_or_role() {
        let win_scope = |company: &str, branch: Option<&str>, role: &str| {
            erpx_ui::NavScope::new("u-1", company, branch.map(str::to_owned), role).expect("scope")
        };
        let bangkok_row = choice(
            "sales",
            "co-acme",
            "branch:acme:bangkok:",
            "/holdings/acme/sales",
        );
        let north_row = choice(
            "sales",
            "co-acme",
            "branch:acme:north:",
            "/holdings/acme/sales",
        );
        let manager_bangkok = win_scope("co-acme", Some("bangkok"), "manager");
        let token = scoped_key(&bangkok_row, &manager_bangkok).expect("token");
        let parts: Vec<&str> = token.split('\u{1f}').collect();
        assert_eq!(
            parts,
            vec![
                bangkok_row.key.as_str(),
                "u-1",
                "co-acme",
                "bangkok",
                "manager",
                bangkok_row.product.as_str(),
                bangkok_row.scope.as_str()
            ]
        );
        assert_eq!(
            kept_choice(&[bangkok_row.clone()], &token, &manager_bangkok),
            Some(&bangkok_row)
        );
        let moved = WorkspaceChoice {
            target: "/holdings/acme/feed".to_owned(),
            ..bangkok_row.clone()
        };
        assert_eq!(
            kept_choice(&[moved], &token, &manager_bangkok).map(|c| c.key.as_str()),
            Some(bangkok_row.key.as_str())
        );
        let other_company = win_scope("co-other", Some("bangkok"), "manager");
        assert_eq!(scoped_key(&bangkok_row, &other_company), None);
        assert_eq!(
            kept_choice(&[bangkok_row.clone()], &token, &other_company),
            None
        );
        let manager_north = win_scope("co-acme", Some("north"), "manager");
        assert_eq!(scoped_key(&bangkok_row, &manager_north), None);
        assert_eq!(
            kept_choice(&[bangkok_row.clone()], &token, &manager_north),
            None
        );
        let clerk_bangkok = win_scope("co-acme", Some("bangkok"), "clerk");
        let clerk_token = scoped_key(&bangkok_row, &clerk_bangkok).expect("clerk token");
        assert_ne!(clerk_token, token);
        assert_eq!(
            kept_choice(&[bangkok_row.clone()], &token, &clerk_bangkok),
            None
        );
        assert_eq!(
            kept_choice(&[bangkok_row.clone()], &clerk_token, &clerk_bangkok),
            Some(&bangkok_row)
        );
        let no_branch = win_scope("co-acme", None, "manager");
        assert_eq!(scoped_key(&bangkok_row, &no_branch), None);
        let holding_row = choice("apps", "co-acme", "holding:acme::", "/holdings/acme/home");
        let holding_token = scoped_key(&holding_row, &manager_bangkok).expect("holding token");
        assert_eq!(
            kept_choice(&[holding_row.clone()], &holding_token, &manager_north),
            None
        );
        assert!(choice_still_valid(&[bangkok_row.clone()], &bangkok_row));
        assert!(!choice_still_valid(&[north_row], &bangkok_row));
        let rebranched = WorkspaceChoice {
            branch: Some("north".to_owned()),
            ..bangkok_row.clone()
        };
        assert!(!choice_still_valid(&[rebranched], &bangkok_row));
        let mut sep_acme = choice(
            "sales",
            "co-acme",
            "branch:acme:bangkok:",
            "/holdings/acme/sales",
        );
        sep_acme.key = "k\u{1f}x".to_owned();
        let mut sep_other = sep_acme.clone();
        sep_other.company_id = "co-other".to_owned();
        let sep_rows = vec![sep_acme.clone(), sep_other];
        assert_eq!(scoped_key(&sep_acme, &manager_bangkok), None);
        let forged = format!("k\u{1f}x\u{1f}co-acme\u{1f}bangkok\u{1f}manager");
        assert_eq!(kept_choice(&sep_rows, &forged, &manager_bangkok), None);
        assert_eq!(kept_path(&sep_rows, &forged, &manager_bangkok), None);
        assert!(!choice_still_valid(&sep_rows, &sep_acme));
        assert_eq!(recovery_choices(&sep_rows), Vec::new());
        assert_eq!(
            visible_choices(&sep_rows, &manager_bangkok, &grant(), NOW),
            Vec::new()
        );
        let mut sep_company = choice(
            "sales",
            "co-acme",
            "branch:acme:bangkok:",
            "/holdings/acme/sales",
        );
        sep_company.company_id = "co\u{1f}acme".to_owned();
        assert_eq!(scoped_key(&sep_company, &manager_bangkok), None);
        assert_eq!(recovery_choices(&[sep_company]), Vec::new());
    }

    #[test]
    fn scoped_selection_is_rejected_across_windows_with_other_user() {
        let win = |user: &str| {
            erpx_ui::NavScope::new(user, "co-acme", Some("bangkok".to_owned()), "manager")
                .expect("scope")
        };
        let row = choice(
            "sales",
            "co-acme",
            "branch:acme:bangkok:",
            "/holdings/acme/sales",
        );
        let first = win("u-1");
        let second = win("u-2");
        let token = scoped_key(&row, &first).expect("token");
        assert_eq!(kept_choice(&[row.clone()], &token, &first), Some(&row));
        assert_eq!(kept_choice(&[row.clone()], &token, &second), None);
        assert_eq!(kept_path(&[row.clone()], &token, &second), None);
        assert_ne!(scoped_key(&row, &second).expect("other token"), token);
        let forged = format!(
            "{}\u{1f}co-acme\u{1f}bangkok\u{1f}manager\u{1f}{}\u{1f}{}",
            row.key, row.product, row.scope
        );
        assert_eq!(kept_choice(&[row.clone()], &forged, &first), None);
        let spaced =
            erpx_ui::NavScope::new(" u-1", "co-acme", Some("bangkok".to_owned()), "manager")
                .expect("scope");
        assert_eq!(scoped_key(&row, &spaced), None);
    }

    #[test]
    fn removed_active_branch_never_falls_back_to_another_context() {
        let bangkok_row = choice(
            "apps",
            "co-acme",
            "branch:acme:bangkok:",
            "/holdings/acme/branch-home",
        );
        let win_bangkok = scope();
        let token = scoped_key(&bangkok_row, &win_bangkok).expect("token");
        let clerk_bangkok =
            erpx_ui::NavScope::new("u-1", "co-acme", Some("bangkok".to_owned()), "clerk")
                .expect("clerk scope");
        let clerk_token = scoped_key(&bangkok_row, &clerk_bangkok).expect("clerk token");
        assert_eq!(
            kept_choice(&[bangkok_row.clone()], &clerk_token, &clerk_bangkok),
            Some(&bangkok_row)
        );
        assert_eq!(
            kept_path(&[bangkok_row.clone()], &clerk_token, &clerk_bangkok).as_deref(),
            Some("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranch-home")
        );
        assert_eq!(
            kept_choice(&[bangkok_row.clone()], &token, &clerk_bangkok),
            None
        );
        let mut north_row = choice(
            "apps",
            "co-acme",
            "branch:acme:north:",
            "/holdings/acme/north-home",
        );
        north_row.key = "key-apps-co-acme-north".to_owned();
        let holding_sales = choice("sales", "co-acme", "holding:acme::", "/holdings/acme/sales");
        let removed = vec![north_row, holding_sales.clone()];
        assert_eq!(kept_choice(&removed, &token, &win_bangkok), None);
        assert_eq!(kept_path(&removed, &token, &win_bangkok), None);
        assert!(!choice_still_valid(&removed, &bangkok_row));
        assert_eq!(
            visible_choices(&removed, &win_bangkok, &grant(), NOW),
            vec![holding_sales]
        );
        assert_eq!(
            direct_open_for(&removed, false, &win_bangkok, &grant(), NOW),
            None
        );
        let win_north = window_scope(&work(Some("manager"), Some("north"))).expect("north scope");
        assert_eq!(scoped_key(&bangkok_row, &win_north), None);
        assert_eq!(
            kept_choice(&[bangkok_row.clone()], &token, &win_north),
            None
        );
    }

    fn provider(selected: &str) -> ProviderCtx {
        ProviderCtx {
            account_key: "acct-1".to_owned(),
            context_key: "ctx-1".to_owned(),
            selected_id: selected.to_owned(),
            revision: 4,
            choices: vec![
                ProviderChoice {
                    id: "prov-a".to_owned(),
                    label: "Platform administrator".to_owned(),
                    version: "va".to_owned(),
                },
                ProviderChoice {
                    id: "prov-b".to_owned(),
                    label: "Platform auditor".to_owned(),
                    version: "vb".to_owned(),
                },
            ],
        }
    }

    fn entry_of(workspace: Option<WorkspaceChoice>) -> Entry {
        Entry {
            choices: vec![choice(
                "apps",
                "co-acme",
                "holding:acme::",
                "/holdings/acme/home",
            )],
            workspace,
            provider: Some(provider("prov-a")),
        }
    }

    #[test]
    fn provider_entry_needs_exact_admin_audience_and_selected_choice() {
        let live = entry_of(Some(choice(
            "apps",
            "co-acme",
            "holding:acme::",
            "/holdings/acme/home",
        )));
        assert_eq!(
            provider_entry("admin", &live, "").as_deref(),
            Some("/provider")
        );
        assert_eq!(
            provider_entry("admin", &live, "/provider/commercial").as_deref(),
            Some("/provider/commercial")
        );
        for audience in ["", "apps", "Admin", "admin.", " admin", "admin "] {
            assert_eq!(provider_entry(audience, &live, ""), None);
        }
        let mut bare = entry_of(None);
        bare.provider = None;
        assert_eq!(provider_entry("admin", &bare, ""), None);
        let mut ghost = entry_of(None);
        ghost.provider = Some(provider("prov-missing"));
        assert_eq!(provider_entry("admin", &ghost, ""), None);
        assert_eq!(
            selected_provider(&provider("prov-b")).map(|item| item.id.as_str()),
            Some("prov-b")
        );
        let mut dup = provider("prov-a");
        dup.choices.push(ProviderChoice {
            id: "prov-a".to_owned(),
            label: "Copy".to_owned(),
            version: "vc".to_owned(),
        });
        let mut dup_entry = entry_of(None);
        dup_entry.provider = Some(dup);
        assert_eq!(provider_entry("admin", &dup_entry, ""), None);
        let mut blank = provider("prov-a");
        blank.choices[0].label = "  ".to_owned();
        let mut blank_entry = entry_of(None);
        blank_entry.provider = Some(blank);
        assert_eq!(provider_entry("admin", &blank_entry, ""), None);
    }

    #[test]
    fn provider_entry_rejects_unsafe_next_and_stale_workspace() {
        let live = entry_of(Some(choice(
            "apps",
            "co-acme",
            "holding:acme::",
            "/holdings/acme/home",
        )));
        for next in [
            "//evil.example/x",
            "https://evil.example/x",
            "/provider\\@evil.example/x",
            "/provider%2f..%2fhome",
            "/providerx",
            "/other",
            "/launch?next=%2Fprovider",
            "/holdings/acme/home",
        ] {
            assert_eq!(provider_entry("admin", &live, next), None);
        }
        let foreign = entry_of(Some(choice(
            "apps",
            "co-other",
            "holding:acme::",
            "/holdings/acme/home",
        )));
        assert_eq!(provider_entry("admin", &foreign, ""), None);
        let stale = entry_of(Some(WorkspaceChoice {
            key: "key-foreign".to_owned(),
            ..choice("apps", "co-acme", "holding:acme::", "/holdings/acme/home")
        }));
        assert_eq!(provider_entry("admin", &stale, ""), None);
        let evil_row = choice("apps", "co-acme", "holding:acme::", "//evil.example/x");
        let evil = Entry {
            choices: vec![evil_row.clone()],
            workspace: Some(evil_row),
            provider: Some(provider("prov-a")),
        };
        assert_eq!(provider_entry("admin", &evil, ""), None);
        let bare = entry_of(None);
        assert_eq!(
            provider_entry("admin", &bare, "/provider?notice=review").as_deref(),
            Some("/provider?notice=review")
        );
    }

    #[test]
    fn entry_reads_provider_and_selected_workspace_in_one_get() {
        let row = r#"{"key":"key-apps-co-acme","label":"Acme Co Feed","kind":"work","holding":"Acme","company":"Acme Co","workspace":"Acme Co","branch":null,"scope":{"kind":"holding","holdingSlug":"acme"},"productId":"apps","companyId":"co-acme","target":"/holdings/acme/home"}"#;
        let body = r#"{"data":{"workspaces":[{row}],"workspace":{row},"roles":[],"revision":0,"provider":{"accountKey":"acct-1","contextKey":"ctx-1","selectedId":"prov-b","revision":4,"choices":[{"id":"prov-a","label":"Platform administrator","version":"va"},{"id":"prov-b","label":"Platform auditor","version":"vb"}]}}}"#
            .replace("{row}", row);
        let (p, calls) = port(Fake::reply(200, &body));
        let entry = p.entry().expect("entry");
        assert_eq!(entry.choices.len(), 1);
        assert_eq!(
            entry.workspace.as_ref().map(|item| item.key.as_str()),
            Some("key-apps-co-acme")
        );
        assert_eq!(
            entry
                .provider
                .as_ref()
                .map(|item| item.selected_id.as_str()),
            Some("prov-b")
        );
        assert_eq!(
            provider_entry("admin", &entry, "").as_deref(),
            Some("/provider")
        );
        assert_eq!(provider_entry("apps", &entry, ""), None);
        let calls = calls.lock().expect("calls");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        drop(calls);
        let (p, _) = port(Fake::reply(200, CONTEXT));
        let plain = p.entry().expect("plain entry");
        assert_eq!(plain.provider, None);
        assert_eq!(provider_entry("admin", &plain, ""), None);
        let bad = r#"{"data":{"workspaces":[],"workspace":null,"roles":[],"revision":0,"provider":{"accountKey":"a","contextKey":"c","selectedId":"ghost","revision":1,"choices":[{"id":"prov-a","label":"Platform administrator","version":"va"}]}}}"#;
        let (port, _) = port(Fake::reply(200, bad));
        assert!(matches!(port.entry(), Err(ChoiceError::Malformed(_))));
    }
}
