use std::collections::BTreeSet;
use std::fmt;

use dioxus::prelude::*;

pub const MAX_NAV_ITEMS: usize = 256;
pub const MAX_NAV_TEXT: usize = 128;
pub const MAX_NAV_HREF: usize = 500;

fn printable(value: &str, max: usize) -> bool {
    !value.is_empty() && value.len() <= max && value.chars().all(|ch| (' '..='~').contains(&ch))
}

fn bounded_text(value: &str) -> bool {
    !value.trim().is_empty() && value.chars().count() <= MAX_NAV_TEXT
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NavScope {
    user: String,
    company: String,
    branch: Option<String>,
    role: String,
}

impl NavScope {
    pub fn new(
        user: impl Into<String>,
        company: impl Into<String>,
        branch: Option<String>,
        role: impl Into<String>,
    ) -> Option<Self> {
        let user = user.into();
        let company = company.into();
        let role = role.into();
        if !printable(&user, 256) || !printable(&company, 256) || !printable(&role, 256) {
            return None;
        }
        if branch
            .as_deref()
            .is_some_and(|value| !erpx_client::slug(value))
        {
            return None;
        }
        Some(Self {
            user,
            company,
            branch,
            role,
        })
    }

    pub fn from_work(work: &erpx_client::WorkContext) -> Option<Self> {
        Self::new(
            work.user_id()?,
            work.company_id()?,
            work.branch_slug().map(str::to_owned),
            work.role()?,
        )
    }

    pub fn user(&self) -> &str {
        &self.user
    }

    pub fn company(&self) -> &str {
        &self.company
    }

    pub fn branch(&self) -> Option<&str> {
        self.branch.as_deref()
    }

    pub fn role(&self) -> &str {
        &self.role
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NavItem {
    id: String,
    label: String,
    href: String,
    permission: Option<String>,
    roles: Vec<String>,
}

impl NavItem {
    pub fn new(id: impl Into<String>, label: impl Into<String>, href: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            href: href.into(),
            permission: None,
            roles: Vec::new(),
        }
    }

    pub fn with_permission(mut self, permission: impl Into<String>) -> Self {
        self.permission = Some(permission.into());
        self
    }

    pub fn with_roles(mut self, roles: Vec<String>) -> Self {
        self.roles = roles;
        self
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    pub fn href(&self) -> &str {
        &self.href
    }

    pub fn permission(&self) -> Option<&str> {
        self.permission.as_deref()
    }

    pub fn roles(&self) -> &[String] {
        &self.roles
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NavGrant {
    permissions: Vec<String>,
    valid: bool,
    expires_at: Option<i64>,
}

impl NavGrant {
    pub fn new(permissions: Vec<String>, valid: bool, expires_at: Option<i64>) -> Self {
        Self {
            permissions,
            valid,
            expires_at,
        }
    }

    pub fn live(permissions: Vec<String>) -> Self {
        Self::new(permissions, true, None)
    }

    pub fn dead() -> Self {
        Self::new(Vec::new(), false, None)
    }

    pub fn from_work(work: &erpx_client::WorkContext, now_ms: i64) -> Option<Self> {
        let expires_at = work.expires_at()?;
        if !work.valid() || expires_at <= now_ms {
            return None;
        }
        Some(Self::new(
            work.permissions().to_vec(),
            true,
            Some(expires_at),
        ))
    }

    pub fn permissions(&self) -> &[String] {
        &self.permissions
    }

    pub fn valid(&self) -> bool {
        self.valid
    }

    pub fn expires_at(&self) -> Option<i64> {
        self.expires_at
    }

    pub fn is_live(&self, now_ms: i64) -> bool {
        self.valid && self.expires_at.is_none_or(|expires| expires > now_ms)
    }

    pub fn allows(&self, item: &NavItem) -> bool {
        item.permission
            .as_deref()
            .is_none_or(|permission| self.permissions.iter().any(|held| held == permission))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NavPreference {
    scope: NavScope,
    item_id: Option<String>,
    revision: u64,
}

impl NavPreference {
    pub fn new(scope: NavScope, item_id: Option<String>, revision: u64) -> Self {
        Self {
            scope,
            item_id,
            revision,
        }
    }

    pub fn scope(&self) -> &NavScope {
        &self.scope
    }

    pub fn item_id(&self) -> Option<&str> {
        self.item_id.as_deref()
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn applies_to(&self, scope: &NavScope) -> bool {
        &self.scope == scope
    }

    pub fn is_stale(&self, base_revision: u64) -> bool {
        self.revision < base_revision
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NavError {
    InvalidScope,
    EmptyId,
    EmptyLabel,
    Duplicate(String),
    TooManyItems,
    Unknown(String),
    ScopeMismatch,
    Denied(String),
    UnsafeHref(String),
}

impl fmt::Display for NavError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NavError::InvalidScope => write!(f, "navigation scope is incomplete"),
            NavError::EmptyId => write!(f, "navigation item id is empty"),
            NavError::EmptyLabel => write!(f, "navigation item label is empty"),
            NavError::Duplicate(id) => write!(f, "duplicate navigation item id: {id}"),
            NavError::TooManyItems => write!(f, "navigation item count exceeds the maximum"),
            NavError::Unknown(id) => write!(f, "unknown navigation item: {id}"),
            NavError::ScopeMismatch => {
                write!(f, "navigation preference belongs to a different scope")
            }
            NavError::Denied(id) => {
                write!(f, "navigation item is not available for this role: {id}")
            }
            NavError::UnsafeHref(href) => write!(f, "navigation link is not safe: {href}"),
        }
    }
}

impl std::error::Error for NavError {}

fn decode_key(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hex = |byte: u8| -> Option<u8> {
                    match byte {
                        b'0'..=b'9' => Some(byte - b'0'),
                        b'a'..=b'f' => Some(byte - b'a' + 10),
                        b'A'..=b'F' => Some(byte - b'A' + 10),
                        _ => None,
                    }
                };
                match (hex(bytes[index + 1]), hex(bytes[index + 2])) {
                    (Some(high), Some(low)) => {
                        out.push(high * 16 + low);
                        index += 3;
                    }
                    _ => {
                        out.push(bytes[index]);
                        index += 1;
                    }
                }
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn params_have_secret(params: &str) -> bool {
    params
        .split(|ch| ch == '&' || ch == ';')
        .filter(|pair| !pair.is_empty())
        .any(|pair| {
            let name = decode_key(pair.split('=').next().unwrap_or(pair));
            let name = name.trim().trim_start_matches('?');
            name.eq_ignore_ascii_case("token") || name.eq_ignore_ascii_case("error")
        })
}

fn secret_param_present(value: &str) -> bool {
    let (path, fragment) = match value.split_once('#') {
        Some((path, fragment)) => (path, Some(fragment)),
        None => (value, None),
    };
    if let Some((_, query)) = path.split_once('?') {
        if params_have_secret(query) {
            return true;
        }
    }
    if let Some(fragment) = fragment {
        let params = match fragment.split_once('?') {
            Some((_, query)) => query,
            None => fragment.strip_prefix('/').unwrap_or(fragment),
        };
        if params_have_secret(params) {
            return true;
        }
    }
    false
}

pub fn safe_nav_href(href: &str) -> bool {
    href.chars().count() <= MAX_NAV_HREF
        && !href.contains('%')
        && !href.contains('\\')
        && !href.contains("//")
        && !href.chars().any(|ch| ch.is_control() || ch.is_whitespace())
        && crate::front_access::valid_return_path(href)
        && erpx_contracts::workspace::safe_href(href)
        && !secret_param_present(href)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefreshReport {
    pub revoked: Vec<String>,
    pub pinned_cleared: bool,
    pub current_cleared: bool,
    pub visible: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NavState {
    scope: NavScope,
    items: Vec<NavItem>,
    grant: NavGrant,
    pinned: Option<String>,
    current: Option<String>,
    revision: u64,
}

fn validate_items(items: &[NavItem]) -> Result<(), NavError> {
    if items.len() > MAX_NAV_ITEMS {
        return Err(NavError::TooManyItems);
    }
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for item in items {
        if !bounded_text(&item.id) {
            return Err(NavError::EmptyId);
        }
        if !bounded_text(&item.label) {
            return Err(NavError::EmptyLabel);
        }
        if let Some(permission) = item.permission.as_deref() {
            if !printable(permission, 256) {
                return Err(NavError::Denied(item.id.clone()));
            }
        }
        if item.roles.iter().any(|role| !printable(role, 256)) {
            return Err(NavError::Denied(item.id.clone()));
        }
        if !seen.insert(item.id.as_str()) {
            return Err(NavError::Duplicate(item.id.clone()));
        }
    }
    Ok(())
}

impl NavState {
    pub fn new(
        scope: NavScope,
        items: Vec<NavItem>,
        grant: NavGrant,
        preference: Option<&NavPreference>,
        now_ms: i64,
    ) -> Result<Self, NavError> {
        validate_items(&items)?;
        let mut state = Self {
            scope,
            items,
            grant,
            pinned: None,
            current: None,
            revision: 0,
        };
        if let Some(saved) = preference {
            if !saved.applies_to(&state.scope) {
                return Ok(state);
            }
            state.revision = saved.revision;
            if let Some(id) = saved.item_id() {
                if state.is_visible(id, now_ms) {
                    state.pinned = Some(id.to_owned());
                }
            }
        }
        Ok(state)
    }

    pub fn scope(&self) -> &NavScope {
        &self.scope
    }

    pub fn items(&self) -> &[NavItem] {
        &self.items
    }

    pub fn grant(&self) -> &NavGrant {
        &self.grant
    }

    pub fn pinned(&self) -> Option<&str> {
        self.pinned.as_deref()
    }

    pub fn current(&self) -> Option<&str> {
        self.current.as_deref()
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn preference(&self) -> NavPreference {
        NavPreference::new(self.scope.clone(), self.pinned.clone(), self.revision)
    }

    fn role_allowed(&self, item: &NavItem) -> bool {
        item.roles.is_empty() || item.roles.iter().any(|role| role == &self.scope.role)
    }

    fn item_visible(&self, item: &NavItem, now_ms: i64) -> bool {
        self.grant.is_live(now_ms)
            && safe_nav_href(&item.href)
            && self.grant.allows(item)
            && self.role_allowed(item)
    }

    pub fn is_visible(&self, id: &str, now_ms: i64) -> bool {
        self.items
            .iter()
            .find(|item| item.id == id)
            .is_some_and(|item| self.item_visible(item, now_ms))
    }

    pub fn visible_items(&self, now_ms: i64) -> Vec<NavItem> {
        let mut visible: Vec<NavItem> = self
            .items
            .iter()
            .filter(|item| self.item_visible(item, now_ms))
            .cloned()
            .collect();
        if let Some(pinned) = self.pinned.as_deref() {
            if let Some(index) = visible.iter().position(|item| item.id == pinned) {
                let chosen = visible.remove(index);
                visible.insert(0, chosen);
            }
        }
        visible
    }

    pub fn visible_ids(&self, now_ms: i64) -> Vec<String> {
        self.visible_items(now_ms)
            .iter()
            .map(|item| item.id.clone())
            .collect()
    }

    pub fn pin(&mut self, id: &str, now_ms: i64) -> Result<bool, NavError> {
        if !self.items.iter().any(|item| item.id == id) {
            return Err(NavError::Unknown(id.to_owned()));
        }
        if !self.is_visible(id, now_ms) {
            return Err(NavError::Denied(id.to_owned()));
        }
        if self.pinned.as_deref() == Some(id) {
            return Ok(false);
        }
        self.pinned = Some(id.to_owned());
        self.revision = self.revision.saturating_add(1);
        Ok(true)
    }

    pub fn unpin(&mut self) -> bool {
        if self.pinned.take().is_some() {
            self.revision = self.revision.saturating_add(1);
            true
        } else {
            false
        }
    }

    pub fn select(&mut self, id: &str, now_ms: i64) -> Result<bool, NavError> {
        if !self.items.iter().any(|item| item.id == id) {
            return Err(NavError::Unknown(id.to_owned()));
        }
        if !self.is_visible(id, now_ms) {
            return Err(NavError::Denied(id.to_owned()));
        }
        if self.current.as_deref() == Some(id) {
            return Ok(false);
        }
        self.current = Some(id.to_owned());
        Ok(true)
    }

    pub fn adopt_preference(
        &mut self,
        preference: &NavPreference,
        now_ms: i64,
    ) -> Result<bool, NavError> {
        if !preference.applies_to(&self.scope) {
            return Err(NavError::ScopeMismatch);
        }
        if preference.is_stale(self.revision) {
            return Ok(false);
        }
        self.pinned = preference
            .item_id()
            .filter(|id| self.is_visible(id, now_ms))
            .map(str::to_owned);
        self.revision = preference.revision;
        Ok(true)
    }

    pub fn resolve_deep_link(&self, href: &str, now_ms: i64) -> Result<String, NavError> {
        if !safe_nav_href(href) {
            return Err(NavError::UnsafeHref(href.to_owned()));
        }
        let Some(item) = self.items.iter().find(|item| item.href == href) else {
            return Err(NavError::Unknown(href.to_owned()));
        };
        if !self.item_visible(item, now_ms) {
            return Err(NavError::Denied(item.id.clone()));
        }
        Ok(item.id.clone())
    }

    pub fn deep_link_href(&self, href: &str, now_ms: i64) -> Result<String, NavError> {
        let id = self.resolve_deep_link(href, now_ms)?;
        self.items
            .iter()
            .find(|item| item.id == id)
            .map(|item| item.href.clone())
            .ok_or_else(|| NavError::Unknown(href.to_owned()))
    }

    pub fn refresh(&mut self, grant: NavGrant, now_ms: i64) -> RefreshReport {
        let before = self.visible_ids(now_ms);
        self.grant = grant;
        self.finish_refresh(before, now_ms)
    }

    pub fn set_scope(
        &mut self,
        scope: NavScope,
        preference: Option<&NavPreference>,
        now_ms: i64,
    ) -> RefreshReport {
        let before = self.visible_ids(now_ms);
        let had_pinned = self.pinned.is_some();
        self.scope = scope;
        self.pinned = None;
        if let Some(saved) = preference {
            if saved.applies_to(&self.scope) {
                self.revision = self.revision.max(saved.revision);
                if let Some(id) = saved.item_id() {
                    if self.is_visible(id, now_ms) {
                        self.pinned = Some(id.to_owned());
                    }
                }
            }
        }
        let mut report = self.finish_refresh(before, now_ms);
        if had_pinned && self.pinned.is_none() {
            report.pinned_cleared = true;
        }
        report
    }

    fn finish_refresh(&mut self, before: Vec<String>, now_ms: i64) -> RefreshReport {
        let visible = self.visible_ids(now_ms);
        let revoked: Vec<String> = before
            .iter()
            .filter(|id| !visible.iter().any(|kept| kept == *id))
            .cloned()
            .collect();
        let pinned_cleared = match self.pinned.as_deref() {
            Some(id) if !visible.iter().any(|kept| kept == id) => {
                self.pinned = None;
                true
            }
            _ => false,
        };
        let current_cleared = match self.current.as_deref() {
            Some(id) if !visible.iter().any(|kept| kept == id) => {
                self.current = None;
                true
            }
            _ => false,
        };
        RefreshReport {
            revoked,
            pinned_cleared,
            current_cleared,
            visible,
        }
    }
}

#[component]
pub fn WorkspaceNavigation(
    scope: NavScope,
    items: Vec<NavItem>,
    grant: NavGrant,
    preference: Option<NavPreference>,
    deep_link: Option<String>,
    now_ms: i64,
    on_select: Option<EventHandler<String>>,
    on_pin: Option<EventHandler<String>>,
) -> Element {
    let pinned_pick = use_signal(|| None::<String>);
    let current_pick = use_signal(|| None::<String>);
    let built = NavState::new(
        scope.clone(),
        items.clone(),
        grant.clone(),
        preference.as_ref(),
        now_ms,
    );
    match built {
        Err(error) => rsx! {
            div { class: "workspace-nav", role: "region", aria_label: "Workspace navigation",
                div { class: "fx-empty", role: "alert",
                    p { class: "fx-empty-title", "Navigation unavailable" }
                    p { class: "fx-error", "{error}" }
                }
            }
        },
        Ok(mut state) => {
            if let Some(id) = pinned_pick.read().clone() {
                let _ = state.pin(&id, now_ms);
            }
            if let Some(id) = current_pick.read().clone() {
                let _ = state.select(&id, now_ms);
            }
            let deep_notice = match deep_link.as_deref() {
                Some(href) => match state.resolve_deep_link(href, now_ms) {
                    Ok(id) => {
                        let _ = state.select(&id, now_ms);
                        None
                    }
                    Err(NavError::UnsafeHref(_)) => Some("This link is not valid.".to_owned()),
                    Err(_) => Some("This page is no longer available for your role.".to_owned()),
                },
                None => None,
            };
            let visible = state.visible_items(now_ms);
            let pinned_now = state.pinned().map(str::to_owned);
            let current_now = state.current().map(str::to_owned);
            let role_label = scope.role().to_owned();
            rsx! {
                nav { class: "workspace-nav", role: "region", aria_label: "Workspace navigation",
                    p { class: "fx-muted", "Pages for {role_label}" }
                    if let Some(notice) = deep_notice.as_deref() {
                        p { class: "fx-error", role: "alert", "{notice}" }
                    }
                    if visible.is_empty() {
                        p { class: "fx-muted", "No pages available for this role." }
                    }
                    if !visible.is_empty() {
                        ul { class: "workspace-nav-list",
                            for item in &visible {
                                {
                                    let id = item.id.clone();
                                    let label = item.label.clone();
                                    let href = item.href.clone();
                                    let is_current = current_now.as_deref() == Some(item.id.as_str());
                                    let is_pinned = pinned_now.as_deref() == Some(item.id.as_str());
                                    let select_id = id.clone();
                                    let select_handler = on_select.clone();
                                    let pin_id = id.clone();
                                    let pin_handler = on_pin.clone();
                                    let pin_label = format!("Pin {label}");
                                    let pin_text = if is_pinned { "Pinned" } else { "Pin" };
                                    let current_attr = if is_current { "page" } else { "false" };
                                    let pressed_attr = if is_pinned { "true" } else { "false" };
                                    let item_class = if is_current {
                                        "workspace-nav-item workspace-nav-item-active"
                                    } else {
                                        "workspace-nav-item"
                                    };
                                    rsx! {
                                        li { key: "{id}", class: "{item_class}",
                                            a {
                                                href: "{href}",
                                                aria_current: "{current_attr}",
                                                onclick: move |_| {
                                                    let mut picked = current_pick;
                                                    picked.set(Some(select_id.clone()));
                                                    if let Some(handler) = select_handler.as_ref() {
                                                        handler.call(select_id.clone());
                                                    }
                                                },
                                                "{label}"
                                            }
                                            button {
                                                class: "fx-btn fx-btn-ghost",
                                                r#type: "button",
                                                aria_label: "{pin_label}",
                                                aria_pressed: "{pressed_attr}",
                                                disabled: is_pinned,
                                                onclick: move |_| {
                                                    let mut picked = pinned_pick;
                                                    picked.set(Some(pin_id.clone()));
                                                    if let Some(handler) = pin_handler.as_ref() {
                                                        handler.call(pin_id.clone());
                                                    }
                                                },
                                                "{pin_text}"
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_700_000_000_000;

    fn scope() -> NavScope {
        NavScope::new(
            "us-1",
            "co-acme",
            Some("bangkok".to_owned()),
            "payroll_approver",
        )
        .unwrap()
    }

    fn home() -> NavItem {
        NavItem::new("home", "Home", "/holdings/acme/home")
    }

    fn payroll() -> NavItem {
        NavItem::new("payroll", "Payroll", "/holdings/acme/payroll").with_permission("payroll.read")
    }

    fn finance() -> NavItem {
        NavItem::new("finance", "Finance", "/holdings/acme/finance")
            .with_permission("finance.read")
            .with_roles(vec!["payroll_approver".to_owned()])
    }

    fn grant(perms: &[&str]) -> NavGrant {
        NavGrant::live(perms.iter().map(|p| (*p).to_owned()).collect())
    }

    fn state() -> NavState {
        NavState::new(
            scope(),
            vec![home(), payroll(), finance()],
            grant(&["payroll.read", "finance.read"]),
            None,
            NOW,
        )
        .unwrap()
    }

    fn ids(items: &[NavItem]) -> Vec<String> {
        items.iter().map(|item| item.id.clone()).collect()
    }

    #[test]
    fn scope_requires_user_company_and_role_with_slug_branch() {
        assert!(NavScope::new("", "co-acme", None, "payroll_approver").is_none());
        assert!(NavScope::new("us-1", "", None, "payroll_approver").is_none());
        assert!(NavScope::new("us-1", "co-acme", None, "").is_none());
        assert!(NavScope::new("us-1", "co-acme", Some("Bad Branch".to_owned()), "r").is_none());
        assert!(NavScope::new("us-1", "co-acme", None, "payroll_approver").is_some());
        let ok = scope();
        assert_eq!(ok.user(), "us-1");
        assert_eq!(ok.company(), "co-acme");
        assert_eq!(ok.branch(), Some("bangkok"));
        assert_eq!(ok.role(), "payroll_approver");
    }

    #[test]
    fn scope_and_grant_derive_from_live_work_context_only() {
        let work = erpx_client::WorkContext::new(
            true,
            vec!["payroll.read".to_owned()],
            Vec::new(),
            Some("payroll_approver".to_owned()),
            Some("bangkok".to_owned()),
            None,
            Some(NOW + 60_000),
        )
        .with_user_id(Some("us-1".to_owned()))
        .with_company(
            Some("co-acme".to_owned()),
            Some("acme".to_owned()),
            Some("Acme Co".to_owned()),
        );
        assert_eq!(NavScope::from_work(&work), Some(scope()));
        let live = NavGrant::from_work(&work, NOW).unwrap();
        assert!(live.is_live(NOW));
        assert!(live.allows(&payroll()));
        assert!(!live.allows(&finance()));
        assert!(NavGrant::from_work(&work, NOW + 60_000).is_none());
        let invalid = erpx_client::WorkContext::new(
            false,
            Vec::new(),
            Vec::new(),
            Some("payroll_approver".to_owned()),
            None,
            None,
            Some(NOW + 60_000),
        )
        .with_user_id(Some("us-1".to_owned()))
        .with_company(Some("co-acme".to_owned()), None, None);
        assert!(NavGrant::from_work(&invalid, NOW).is_none());
    }

    #[test]
    fn preference_applies_only_to_the_exact_scope() {
        let saved = NavPreference::new(scope(), Some("payroll".to_owned()), 7);
        let mut other_user = scope();
        other_user.user = "us-2".to_owned();
        let mut other_company = scope();
        other_company.company = "co-other".to_owned();
        let mut other_branch = scope();
        other_branch.branch = Some("north".to_owned());
        let mut other_role = scope();
        other_role.role = "reviewer".to_owned();
        assert!(saved.applies_to(&scope()));
        assert!(!saved.applies_to(&other_user));
        assert!(!saved.applies_to(&other_company));
        assert!(!saved.applies_to(&other_branch));
        assert!(!saved.applies_to(&other_role));
        let adopted = NavState::new(
            scope(),
            vec![home(), payroll(), finance()],
            grant(&["payroll.read", "finance.read"]),
            Some(&saved),
            NOW,
        )
        .unwrap();
        assert_eq!(adopted.pinned(), Some("payroll"));
        assert_eq!(adopted.revision(), 7);
        assert_eq!(ids(&adopted.visible_items(NOW))[0], "payroll");
        let foreign = NavPreference::new(other_branch, Some("payroll".to_owned()), 9);
        let ignored = NavState::new(
            scope(),
            vec![home(), payroll(), finance()],
            grant(&["payroll.read", "finance.read"]),
            Some(&foreign),
            NOW,
        )
        .unwrap();
        assert_eq!(ignored.pinned(), None);
        assert_eq!(ignored.revision(), 0);
        assert_eq!(ids(&ignored.visible_items(NOW))[0], "home");
    }

    #[test]
    fn visible_items_filter_by_permission_role_and_liveness() {
        let mut nav = state();
        assert_eq!(
            ids(&nav.visible_items(NOW)),
            vec!["home", "payroll", "finance"]
        );
        let report = nav.refresh(grant(&["payroll.read"]), NOW);
        assert_eq!(ids(&nav.visible_items(NOW)), vec!["home", "payroll"]);
        assert_eq!(report.revoked, vec!["finance".to_owned()]);
        let other_role =
            NavScope::new("us-1", "co-acme", Some("bangkok".to_owned()), "reviewer").unwrap();
        let mismatched = NavState::new(
            other_role,
            vec![home(), payroll(), finance()],
            grant(&["payroll.read", "finance.read"]),
            None,
            NOW,
        )
        .unwrap();
        assert_eq!(ids(&mismatched.visible_items(NOW)), vec!["home", "payroll"]);
        let expired = NavGrant::new(
            vec!["payroll.read".to_owned(), "finance.read".to_owned()],
            true,
            Some(NOW - 1),
        );
        let dead = NavState::new(
            scope(),
            vec![home(), payroll(), finance()],
            expired,
            None,
            NOW,
        )
        .unwrap();
        assert!(dead.visible_items(NOW).is_empty());
        assert!(!dead.is_visible("home", NOW));
    }

    #[test]
    fn pin_puts_item_first_and_requires_current_grant() {
        let mut nav = state();
        assert_eq!(nav.pin("finance", NOW), Ok(true));
        assert_eq!(nav.pin("finance", NOW), Ok(false));
        assert_eq!(ids(&nav.visible_items(NOW))[0], "finance");
        assert_eq!(nav.revision(), 1);
        assert_eq!(
            nav.pin("missing", NOW),
            Err(NavError::Unknown("missing".to_owned()))
        );
        let denied =
            NavState::new(scope(), vec![home(), payroll()], grant(&[]), None, NOW).unwrap();
        let mut denied = denied;
        assert_eq!(
            denied.pin("payroll", NOW),
            Err(NavError::Denied("payroll".to_owned()))
        );
        assert_eq!(
            denied.select("payroll", NOW),
            Err(NavError::Denied("payroll".to_owned()))
        );
    }

    #[test]
    fn refresh_revokes_current_and_pinned_and_reports_them() {
        let mut nav = state();
        nav.pin("finance", NOW).unwrap();
        nav.select("payroll", NOW).unwrap();
        let kept = nav.refresh(grant(&["payroll.read", "finance.read"]), NOW);
        assert!(kept.revoked.is_empty());
        assert!(!kept.pinned_cleared && !kept.current_cleared);
        assert_eq!(nav.pinned(), Some("finance"));
        assert_eq!(nav.current(), Some("payroll"));
        let revoked = nav.refresh(grant(&["payroll.read"]), NOW);
        assert_eq!(revoked.revoked, vec!["finance".to_owned()]);
        assert!(revoked.pinned_cleared);
        assert!(!revoked.current_cleared);
        assert_eq!(nav.pinned(), None);
        assert_eq!(nav.current(), Some("payroll"));
        let gone = nav.refresh(NavGrant::dead(), NOW);
        assert_eq!(gone.revoked, vec!["home".to_owned(), "payroll".to_owned()]);
        assert!(gone.current_cleared);
        assert_eq!(nav.current(), None);
        assert!(nav.visible_items(NOW).is_empty());
    }

    #[test]
    fn deep_links_resolve_only_while_granted_and_safe() {
        let mut nav = state();
        assert_eq!(
            nav.resolve_deep_link("/holdings/acme/finance", NOW),
            Ok("finance".to_owned())
        );
        assert_eq!(
            nav.deep_link_href("/holdings/acme/finance", NOW),
            Ok("/holdings/acme/finance".to_owned())
        );
        nav.refresh(grant(&["payroll.read"]), NOW);
        assert_eq!(
            nav.resolve_deep_link("/holdings/acme/finance", NOW),
            Err(NavError::Denied("finance".to_owned()))
        );
        assert_eq!(
            nav.resolve_deep_link("/holdings/acme/unknown", NOW),
            Err(NavError::Unknown("/holdings/acme/unknown".to_owned()))
        );
        for href in [
            "javascript:alert(1)",
            "//evil.example/holdings/acme/finance",
            "https://evil.example/holdings/acme/finance",
            "/holdings/acme/finance?token=secret",
            "/holdings/acme/finance?error=boom",
            "/holdings\\acme\\finance",
            "/holdings/acme/finance with space",
            "",
        ] {
            assert_eq!(
                nav.resolve_deep_link(href, NOW),
                Err(NavError::UnsafeHref(href.to_owned())),
                "{href}"
            );
        }
    }

    #[test]
    fn unsafe_catalogue_href_is_never_visible() {
        let evil = NavItem::new("evil", "Evil", "javascript:alert(1)");
        let leaked = NavItem::new("leaked", "Leaked", "/holdings/acme/home?token=x");
        let nav =
            NavState::new(scope(), vec![home(), evil, leaked], grant(&[]), None, NOW).unwrap();
        assert_eq!(ids(&nav.visible_items(NOW)), vec!["home"]);
        assert!(!nav.is_visible("evil", NOW));
        assert!(!nav.is_visible("leaked", NOW));
    }

    #[test]
    fn safe_nav_href_accepts_internal_paths_only_without_secrets() {
        for href in [
            "/holdings/acme/home",
            "/",
            "/holdings/acme/payroll?tab=history#top",
        ] {
            assert!(safe_nav_href(href), "{href}");
        }
        for href in [
            "https://example.com/holdings/acme/home",
            "http://example.com/holdings/acme/home",
            "//evil.example/home",
            "/%2f%2fevil.example/home",
            "/%2F%2Fevil.example/home",
            "/%5cevil.example/home",
            "/%252f%252fevil.example/home",
            "/holdings/acme/%2e%2e/home",
            "/holdings/acme/home?Token=x",
            "/holdings/acme/home?tab=history;token=x",
            "/holdings/acme/home??token=x",
            "/holdings/acme/home?next=%2f%2fevil.example",
            "/holdings/acme/home#?token=x",
            "holdings/acme/home",
        ] {
            assert!(!safe_nav_href(href), "{href}");
        }
    }

    #[test]
    fn catalogue_rejects_duplicates_empty_and_overflow() {
        let dup = NavState::new(scope(), vec![home(), home()], grant(&[]), None, NOW);
        assert_eq!(dup, Err(NavError::Duplicate("home".to_owned())));
        let blank = NavState::new(
            scope(),
            vec![NavItem::new(" ", "Blank", "/holdings/acme/home")],
            grant(&[]),
            None,
            NOW,
        );
        assert_eq!(blank, Err(NavError::EmptyId));
        let unlabelled = NavState::new(
            scope(),
            vec![NavItem::new("home", " ", "/holdings/acme/home")],
            grant(&[]),
            None,
            NOW,
        );
        assert_eq!(unlabelled, Err(NavError::EmptyLabel));
        let many: Vec<NavItem> = (0..=MAX_NAV_ITEMS)
            .map(|index| NavItem::new(format!("item-{index}"), "Item", "/holdings/acme/home"))
            .collect();
        let overflow = NavState::new(scope(), many, grant(&[]), None, NOW);
        assert_eq!(overflow, Err(NavError::TooManyItems));
    }

    #[test]
    fn set_scope_drops_foreign_pin_and_keeps_only_visible_current() {
        let mut nav = state();
        nav.pin("payroll", NOW).unwrap();
        nav.select("finance", NOW).unwrap();
        let north = NavScope::new(
            "us-1",
            "co-acme",
            Some("north".to_owned()),
            "payroll_approver",
        )
        .unwrap();
        let foreign = NavPreference::new(scope(), Some("payroll".to_owned()), 5);
        let report = nav.set_scope(north, Some(&foreign), NOW);
        assert_eq!(nav.scope().branch(), Some("north"));
        assert_eq!(nav.pinned(), None);
        assert_eq!(nav.current(), Some("finance"));
        assert!(!report.pinned_cleared || report.visible.contains(&"finance".to_owned()));
        let home_pref = NavPreference::new(nav.scope().clone(), Some("home".to_owned()), 6);
        nav.set_scope(nav.scope().clone(), Some(&home_pref), NOW);
        assert_eq!(nav.pinned(), Some("home"));
        assert_eq!(ids(&nav.visible_items(NOW))[0], "home");
        let mut revoked_nav = state();
        revoked_nav.pin("finance", NOW).unwrap();
        revoked_nav.select("finance", NOW).unwrap();
        let reviewer =
            NavScope::new("us-1", "co-acme", Some("bangkok".to_owned()), "reviewer").unwrap();
        let revoked = revoked_nav.set_scope(reviewer, None, NOW);
        assert_eq!(revoked_nav.pinned(), None);
        assert_eq!(revoked_nav.current(), None);
        assert!(revoked.pinned_cleared);
        assert!(revoked.current_cleared);
        assert_eq!(revoked.revoked, vec!["finance".to_owned()]);
        assert_eq!(
            revoked_nav.resolve_deep_link("/holdings/acme/finance", NOW),
            Err(NavError::Denied("finance".to_owned()))
        );
    }

    #[test]
    fn adopt_preference_rejects_foreign_scope_and_stale_revision() {
        let mut nav = state();
        nav.pin("payroll", NOW).unwrap();
        let foreign_scope = NavScope::new(
            "us-2",
            "co-acme",
            Some("bangkok".to_owned()),
            "payroll_approver",
        )
        .unwrap();
        let foreign = NavPreference::new(foreign_scope, Some("home".to_owned()), 9);
        assert_eq!(
            nav.adopt_preference(&foreign, NOW),
            Err(NavError::ScopeMismatch)
        );
        let stale = NavPreference::new(scope(), Some("home".to_owned()), 0);
        assert!(stale.is_stale(nav.revision()));
        assert_eq!(nav.adopt_preference(&stale, NOW), Ok(false));
        assert_eq!(nav.pinned(), Some("payroll"));
        let fresh = NavPreference::new(scope(), Some("home".to_owned()), 4);
        assert!(!fresh.is_stale(nav.revision()));
        assert_eq!(nav.adopt_preference(&fresh, NOW), Ok(true));
        assert_eq!(nav.pinned(), Some("home"));
        assert_eq!(nav.preference().item_id(), Some("home"));
        assert_eq!(nav.preference().revision(), 4);
        assert!(nav.preference().applies_to(&scope()));
        assert!(nav.unpin());
        assert!(!nav.unpin());
    }
}
