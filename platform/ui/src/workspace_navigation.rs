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
pub struct SupplementaryEntry {
    id: String,
    label: String,
    href: String,
    permission: Option<String>,
    roles: Vec<String>,
    approved: bool,
    expires_at: Option<i64>,
}

impl SupplementaryEntry {
    pub fn new(
        id: impl Into<String>,
        label: impl Into<String>,
        href: impl Into<String>,
        approved: bool,
        expires_at: Option<i64>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            href: href.into(),
            permission: None,
            roles: Vec::new(),
            approved,
            expires_at,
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

    pub fn approved(&self) -> bool {
        self.approved
    }

    pub fn expires_at(&self) -> Option<i64> {
        self.expires_at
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
                } else {
                    state.revision = saved.revision.saturating_add(1);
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
            && self
                .items
                .iter()
                .filter(|sibling| sibling.href == item.href)
                .all(|sibling| self.grant.allows(sibling) && self.role_allowed(sibling))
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

    fn fallback_id(&self, now_ms: i64) -> Option<String> {
        if let Some(id) = self.pinned.as_deref() {
            if self.is_visible(id, now_ms) {
                return Some(id.to_owned());
            }
        }
        self.visible_items(now_ms)
            .first()
            .map(|item| item.id.clone())
    }

    fn fallback_excluding(&self, excluded: &BTreeSet<String>, now_ms: i64) -> Option<String> {
        if let Some(id) = self.pinned.as_deref() {
            if !excluded.contains(id) && self.is_visible(id, now_ms) {
                return Some(id.to_owned());
            }
        }
        self.visible_items(now_ms)
            .iter()
            .map(|item| item.id.clone())
            .find(|id| !excluded.contains(id))
    }

    pub fn effective_current(&self, now_ms: i64) -> Option<String> {
        match self.current.as_deref() {
            Some(id) if self.is_visible(id, now_ms) => Some(id.to_owned()),
            _ => self.fallback_id(now_ms),
        }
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
        let visible = preference
            .item_id()
            .filter(|id| self.is_visible(id, now_ms))
            .map(str::to_owned);
        let revoked = preference.item_id().is_some() && visible.is_none();
        self.pinned = visible;
        self.revision = if revoked {
            preference.revision.saturating_add(1)
        } else {
            preference.revision
        };
        if self
            .current
            .as_deref()
            .is_some_and(|id| !self.is_visible(id, now_ms))
        {
            self.current = self.fallback_id(now_ms);
        }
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

    pub fn publish_items(
        &mut self,
        items: Vec<NavItem>,
        now_ms: i64,
    ) -> Result<RefreshReport, NavError> {
        validate_items(&items)?;
        let before = self.visible_ids(now_ms);
        let href_of = |catalogue: &[NavItem], id: &str| {
            catalogue
                .iter()
                .find(|item| item.id == id)
                .map(|item| item.href.clone())
        };
        let pinned_route = self
            .pinned
            .as_deref()
            .map(|id| (id.to_owned(), href_of(&self.items, id)));
        let current_route = self
            .current
            .as_deref()
            .map(|id| (id.to_owned(), href_of(&self.items, id)));
        self.items = items;
        let pinned_changed = match pinned_route.as_ref() {
            Some((id, href)) => href_of(&self.items, id).as_ref() != href.as_ref(),
            None => false,
        };
        let current_changed = match current_route.as_ref() {
            Some((id, href)) => href_of(&self.items, id).as_ref() != href.as_ref(),
            None => false,
        };
        let mut changed: BTreeSet<String> = BTreeSet::new();
        if pinned_changed {
            if let Some((id, _)) = pinned_route.as_ref() {
                changed.insert(id.clone());
            }
            self.pinned = None;
        }
        if current_changed {
            if let Some((id, _)) = current_route.as_ref() {
                changed.insert(id.clone());
            }
            self.current = None;
        }
        let mut report = self.finish_refresh(before, now_ms);
        if pinned_changed {
            report.pinned_cleared = true;
        }
        if current_changed {
            report.current_cleared = true;
            self.current = self.fallback_excluding(&changed, now_ms);
        } else if report.current_cleared
            && self
                .current
                .as_deref()
                .is_some_and(|id| changed.contains(id))
        {
            self.current = self.fallback_excluding(&changed, now_ms);
        }
        report.visible = self.visible_ids(now_ms);
        if pinned_changed || current_changed {
            self.revision = self.revision.saturating_add(1);
        }
        Ok(report)
    }

    pub fn set_scope(
        &mut self,
        scope: NavScope,
        preference: Option<&NavPreference>,
        now_ms: i64,
    ) -> RefreshReport {
        let before = self.visible_ids(now_ms);
        let had_pinned = self.pinned.is_some();
        let had_current = self.current.is_some();
        let scope_changed = scope != self.scope;
        self.scope = scope;
        if scope_changed {
            self.pinned = None;
            self.current = None;
            self.revision = self.revision.saturating_add(1);
        }
        if let Some(saved) = preference {
            if saved.applies_to(&self.scope) && !saved.is_stale(self.revision) {
                let visible = saved
                    .item_id()
                    .filter(|id| self.is_visible(id, now_ms))
                    .map(str::to_owned);
                let revoked = saved.item_id().is_some() && visible.is_none();
                self.revision = self.revision.max(saved.revision);
                if revoked {
                    self.revision = self.revision.saturating_add(1);
                }
                self.pinned = visible;
            }
        }
        let mut report = self.finish_refresh(before, now_ms);
        if had_pinned && self.pinned.is_none() {
            report.pinned_cleared = true;
        }
        if scope_changed && had_current && self.current.is_none() {
            report.current_cleared = true;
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
                self.revision = self.revision.saturating_add(1);
                true
            }
            _ => false,
        };
        let current_cleared = match self.current.as_deref() {
            Some(id) if !visible.iter().any(|kept| kept == id) => {
                self.current = self.fallback_id(now_ms);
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

pub fn supplementary_items(
    core: &[NavItem],
    entries: Vec<SupplementaryEntry>,
    scope: &NavScope,
    grant: &NavGrant,
    now_ms: i64,
) -> Result<Vec<NavItem>, NavError> {
    validate_items(core)?;
    let mut out = core.to_vec();
    let mut ids: BTreeSet<String> = core.iter().map(|item| item.id.clone()).collect();
    let mut hrefs: BTreeSet<String> = core.iter().map(|item| item.href.clone()).collect();
    for entry in entries {
        if !bounded_text(&entry.id) {
            return Err(NavError::EmptyId);
        }
        if !bounded_text(&entry.label) {
            return Err(NavError::EmptyLabel);
        }
        if entry
            .permission
            .as_deref()
            .is_some_and(|permission| !printable(permission, 256))
            || entry.roles.iter().any(|role| !printable(role, 256))
        {
            return Err(NavError::Denied(entry.id.clone()));
        }
        if !entry.approved
            || entry
                .expires_at
                .is_some_and(|expires| expires <= now_ms)
            || !grant.is_live(now_ms)
        {
            return Err(NavError::Denied(entry.id.clone()));
        }
        if !safe_nav_href(&entry.href) {
            return Err(NavError::UnsafeHref(entry.href.clone()));
        }
        if ids.contains(&entry.id) || hrefs.contains(&entry.href) {
            return Err(NavError::Duplicate(entry.id.clone()));
        }
        let item = NavItem {
            id: entry.id.clone(),
            label: entry.label.clone(),
            href: entry.href.clone(),
            permission: entry.permission.clone(),
            roles: entry.roles.clone(),
        };
        let role_ok = item.roles.is_empty() || item.roles.contains(&scope.role);
        if !role_ok || !grant.allows(&item) {
            continue;
        }
        ids.insert(item.id.clone());
        hrefs.insert(item.href.clone());
        out.push(item);
    }
    NavState::new(scope.clone(), out.clone(), grant.clone(), None, now_ms)?;
    Ok(out)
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
    let pinned_pick = use_signal(|| None::<(NavScope, String, String)>);
    let current_pick = use_signal(|| None::<(NavScope, String, String)>);
    let live_scope = use_signal(|| scope.clone());
    let live_visible = use_signal(Vec::<String>::new);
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
            if let Some((picked_scope, id, href)) = pinned_pick.read().clone() {
                let route_live = state
                    .items()
                    .iter()
                    .any(|item| item.id == id && item.href == href);
                if !(picked_scope == scope && route_live && state.pin(&id, now_ms).is_ok()) {
                    let mut picked = pinned_pick;
                    picked.set(None);
                }
            }
            if let Some((picked_scope, id, href)) = current_pick.read().clone() {
                let route_live = state
                    .items()
                    .iter()
                    .any(|item| item.id == id && item.href == href);
                if !(picked_scope == scope && route_live && state.select(&id, now_ms).is_ok()) {
                    let mut picked = current_pick;
                    picked.set(None);
                }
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
            let shown_ids: Vec<String> = visible.iter().map(|item| item.id.clone()).collect();
            if live_scope.peek().clone() != scope {
                let mut live = live_scope;
                live.set(scope.clone());
            }
            if live_visible.peek().clone() != shown_ids {
                let mut live = live_visible;
                live.set(shown_ids);
            }
            let pinned_now = state.pinned().map(str::to_owned);
            let current_now = state.effective_current(now_ms);
            let role_label = scope.role().to_owned();
            rsx! {
                nav { class: "workspace-nav", role: "region", aria_label: "Workspace navigation",
                    p { class: "fx-muted", "Pages for {role_label}" }
                    if let Some(notice) = deep_notice.as_deref() {
                        p { class: "fx-error", role: "alert", tabindex: "-1", autofocus: true, "{notice}" }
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
                                    let select_scope = scope.clone();
                                    let pin_scope = scope.clone();
                                    let select_href = href.clone();
                                    let pin_href = href.clone();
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
                                                onclick: move |evt| {
                                                    let live = live_scope.peek().clone();
                                                    let shown = live_visible.peek().clone();
                                                    if live == select_scope
                                                        && shown.iter().any(|id| id == &select_id)
                                                    {
                                                        let mut picked = current_pick;
                                                        picked.set(Some((
                                                            select_scope.clone(),
                                                            select_id.clone(),
                                                            select_href.clone(),
                                                        )));
                                                        if let Some(handler) = select_handler.as_ref() {
                                                            handler.call(select_id.clone());
                                                        }
                                                    } else {
                                                        evt.prevent_default();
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
                                                    let live = live_scope.peek().clone();
                                                    let shown = live_visible.peek().clone();
                                                    if live == pin_scope
                                                        && shown.iter().any(|id| id == &pin_id)
                                                    {
                                                        let mut picked = pinned_pick;
                                                        picked.set(Some((
                                                            pin_scope.clone(),
                                                            pin_id.clone(),
                                                            pin_href.clone(),
                                                        )));
                                                        if let Some(handler) = pin_handler.as_ref() {
                                                            handler.call(pin_id.clone());
                                                        }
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

    fn supp(id: &str, label: &str, href: &str) -> SupplementaryEntry {
        SupplementaryEntry::new(id, label, href, true, None)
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
    fn set_scope_drops_foreign_pin_and_selection_on_branch_change() {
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
        assert_eq!(nav.current(), None);
        assert!(report.pinned_cleared);
        assert!(report.current_cleared);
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
    fn set_scope_rejects_stale_preference_after_role_revocation() {
        let mut nav = state();
        nav.pin("finance", NOW).unwrap();
        nav.select("finance", NOW).unwrap();
        let reviewer =
            NavScope::new("us-1", "co-acme", Some("bangkok".to_owned()), "reviewer").unwrap();
        let stale = NavPreference::new(reviewer.clone(), Some("home".to_owned()), 0);
        assert!(stale.is_stale(nav.revision()));
        let report = nav.set_scope(reviewer.clone(), Some(&stale), NOW);
        assert_eq!(nav.pinned(), None);
        assert_eq!(nav.current(), None);
        assert!(report.pinned_cleared);
        assert!(report.current_cleared);
        assert_eq!(nav.revision(), 2);
        assert_eq!(
            nav.select("finance", NOW),
            Err(NavError::Denied("finance".to_owned()))
        );
        let fresh = NavPreference::new(reviewer, Some("home".to_owned()), 5);
        nav.set_scope(nav.scope().clone(), Some(&fresh), NOW);
        assert_eq!(nav.pinned(), Some("home"));
        assert_eq!(nav.revision(), 5);
    }

    #[test]
    fn cached_start_page_does_not_reopen_after_organization_branch_or_role_change() {
        for changed in [
            NavScope::new("us-1", "co-other", Some("bangkok".to_owned()), "payroll_approver")
                .unwrap(),
            NavScope::new("us-1", "co-acme", Some("north".to_owned()), "payroll_approver")
                .unwrap(),
            NavScope::new("us-1", "co-acme", Some("bangkok".to_owned()), "reviewer").unwrap(),
        ] {
            let mut nav = state();
            nav.pin("payroll", NOW).unwrap();
            nav.select("payroll", NOW).unwrap();
            assert_eq!(nav.revision(), 1);
            let cached = NavPreference::new(changed.clone(), Some("payroll".to_owned()), 1);
            let report = nav.set_scope(changed.clone(), Some(&cached), NOW);
            assert_eq!(nav.pinned(), None);
            assert_eq!(nav.current(), None);
            assert!(report.pinned_cleared && report.current_cleared);
            assert_eq!(nav.revision(), 2);
            let fresh = NavPreference::new(changed.clone(), Some("payroll".to_owned()), 5);
            nav.set_scope(changed, Some(&fresh), NOW);
            assert_eq!(nav.pinned(), Some("payroll"));
            assert_eq!(nav.revision(), 5);
            let back = NavPreference::new(scope(), Some("payroll".to_owned()), 1);
            nav.set_scope(scope(), Some(&back), NOW);
            assert_eq!(nav.pinned(), None);
            assert_eq!(nav.current(), None);
        }
    }

    #[test]
    fn set_scope_same_scope_keeps_pin_unless_fresh_preference_supersedes() {
        let mut nav = state();
        nav.pin("payroll", NOW).unwrap();
        nav.select("finance", NOW).unwrap();
        let stale = NavPreference::new(scope(), Some("home".to_owned()), 0);
        let report = nav.set_scope(scope(), Some(&stale), NOW);
        assert_eq!(nav.pinned(), Some("payroll"));
        assert_eq!(nav.current(), Some("finance"));
        assert!(!report.pinned_cleared && !report.current_cleared);
        let report = nav.set_scope(scope(), None, NOW);
        assert_eq!(nav.pinned(), Some("payroll"));
        assert!(!report.pinned_cleared && !report.current_cleared);
        let unpinned = NavPreference::new(scope(), None, 4);
        let report = nav.set_scope(scope(), Some(&unpinned), NOW);
        assert_eq!(nav.pinned(), None);
        assert!(report.pinned_cleared);
        assert!(!report.current_cleared);
        assert_eq!(nav.revision(), 4);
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

    #[test]
    fn supplementary_conversion_filters_by_role_and_permission_keeping_core() {
        let entries = vec![
            supp("reports", "Reports", "/holdings/acme/reports")
                .with_permission("reports.read")
                .with_roles(vec!["payroll_approver".to_owned()]),
            supp("audit", "Audit", "/holdings/acme/audit")
                .with_roles(vec!["reviewer".to_owned()]),
            supp("billing", "Billing", "/holdings/acme/billing")
                .with_permission("billing.read"),
        ];
        let held = grant(&["payroll.read", "reports.read"]);
        let items = supplementary_items(&[home(), payroll()], entries, &scope(), &held, NOW)
            .unwrap();
        assert_eq!(ids(&items), vec!["home", "payroll", "reports"]);
        let nav = NavState::new(scope(), items, held, None, NOW).unwrap();
        assert!(nav.is_visible("reports", NOW));
        assert_eq!(
            ids(&nav.visible_items(NOW)),
            vec!["home", "payroll", "reports"]
        );
    }

    #[test]
    fn published_supplementary_page_shows_only_to_authorized_role() {
        let entry = || {
            supp("shift-record", "Shift record", "/holdings/acme/ext/shift-record")
                .with_permission("shift.read")
                .with_roles(vec!["payroll_approver".to_owned()])
        };
        let held = grant(&["shift.read"]);
        let items =
            supplementary_items(&[home()], vec![entry()], &scope(), &held, NOW).unwrap();
        assert_eq!(ids(&items), vec!["home", "shift-record"]);
        let nav = NavState::new(scope(), items, held.clone(), None, NOW).unwrap();
        assert!(nav.is_visible("shift-record", NOW));
        let other = NavScope::new(
            "us-2",
            "co-acme",
            Some("bangkok".to_owned()),
            "reviewer",
        )
        .unwrap();
        let denied =
            supplementary_items(&[home()], vec![entry()], &other, &held, NOW).unwrap();
        assert_eq!(ids(&denied), vec!["home"]);
        let unheld = supplementary_items(&[home()], vec![entry()], &scope(), &grant(&[]), NOW)
            .unwrap();
        assert_eq!(ids(&unheld), vec!["home"]);
    }

    #[test]
    fn supplementary_conversion_rejects_unapproved_expired_and_core_override() {
        let core = [home()];
        let live = grant(&[]);
        let unapproved = SupplementaryEntry::new("x", "X", "/holdings/acme/x", false, None);
        assert_eq!(
            supplementary_items(core.as_slice(), vec![unapproved], &scope(), &live, NOW),
            Err(NavError::Denied("x".to_owned()))
        );
        let expired =
            SupplementaryEntry::new("x", "X", "/holdings/acme/x", true, Some(NOW));
        assert_eq!(
            supplementary_items(core.as_slice(), vec![expired], &scope(), &live, NOW),
            Err(NavError::Denied("x".to_owned()))
        );
        let fresh =
            SupplementaryEntry::new("x", "X", "/holdings/acme/x", true, Some(NOW + 1));
        assert_eq!(
            ids(
                &supplementary_items(core.as_slice(), vec![fresh], &scope(), &live, NOW)
                    .unwrap()
            ),
            vec!["home", "x"]
        );
        let dead_grant = NavGrant::new(
            vec!["reports.read".to_owned()],
            true,
            Some(NOW - 1),
        );
        let reports = supp("reports", "Reports", "/holdings/acme/reports")
            .with_permission("reports.read");
        assert_eq!(
            supplementary_items(
                core.as_slice(),
                vec![reports],
                &scope(),
                &dead_grant,
                NOW
            ),
            Err(NavError::Denied("reports".to_owned()))
        );
        for href in ["javascript:alert(1)", "//evil.example/x"] {
            assert_eq!(
                supplementary_items(
                    core.as_slice(),
                    vec![supp("x", "X", href)],
                    &scope(),
                    &live,
                    NOW
                ),
                Err(NavError::UnsafeHref(href.to_owned())),
                "{href}"
            );
        }
        assert_eq!(
            supplementary_items(
                core.as_slice(),
                vec![supp("other", "Other", "/holdings/acme/home")],
                &scope(),
                &live,
                NOW
            ),
            Err(NavError::Duplicate("other".to_owned()))
        );
        assert_eq!(
            supplementary_items(
                core.as_slice(),
                vec![supp("home", "Home2", "/holdings/acme/other")],
                &scope(),
                &live,
                NOW
            ),
            Err(NavError::Duplicate("home".to_owned()))
        );
        assert_eq!(
            supplementary_items(
                core.as_slice(),
                vec![
                    supp("x", "X", "/holdings/acme/x"),
                    supp("x", "X2", "/holdings/acme/y")
                ],
                &scope(),
                &live,
                NOW
            ),
            Err(NavError::Duplicate("x".to_owned()))
        );
    }

    #[test]
    fn supplementary_revocation_invalidates_stale_preference() {
        let held = grant(&["reports.read"]);
        let entry = supp("reports", "Reports", "/holdings/acme/reports")
            .with_permission("reports.read")
            .with_roles(vec!["payroll_approver".to_owned()]);
        let items =
            supplementary_items(&[home()], vec![entry], &scope(), &held, NOW).unwrap();
        let mut nav = NavState::new(scope(), items, held, None, NOW).unwrap();
        let stale = NavPreference::new(scope(), Some("reports".to_owned()), 0);
        assert_eq!(nav.pin("reports", NOW), Ok(true));
        assert_eq!(nav.select("reports", NOW), Ok(true));
        let report = nav.refresh(grant(&[]), NOW);
        assert_eq!(report.revoked, vec!["reports".to_owned()]);
        assert!(report.pinned_cleared && report.current_cleared);
        assert_eq!(nav.pinned(), None);
        assert_eq!(nav.current(), Some("home"));
        assert_eq!(nav.effective_current(NOW), Some("home".to_owned()));
        assert_eq!(nav.adopt_preference(&stale, NOW), Ok(false));
        assert_eq!(nav.pinned(), None);
        let fresh = NavPreference::new(scope(), Some("reports".to_owned()), 9);
        assert_eq!(nav.adopt_preference(&fresh, NOW), Ok(true));
        assert_eq!(nav.pinned(), None);
    }

    #[test]
    fn revoked_supplementary_pin_not_restored_by_prior_grant_replay() {
        let held = grant(&["reports.read"]);
        let entry = supp("reports", "Reports", "/holdings/acme/reports")
            .with_permission("reports.read")
            .with_roles(vec!["payroll_approver".to_owned()]);
        let items =
            supplementary_items(&[home()], vec![entry], &scope(), &held, NOW).unwrap();
        let mut nav = NavState::new(scope(), items, held.clone(), None, NOW).unwrap();
        nav.pin("reports", NOW).unwrap();
        let captured = nav.preference();
        assert_eq!(captured.item_id(), Some("reports"));
        let revoked = nav.refresh(grant(&[]), NOW);
        assert!(revoked.pinned_cleared);
        assert_eq!(nav.pinned(), None);
        assert_eq!(nav.revision(), captured.revision() + 1);
        let restored = nav.refresh(held, NOW);
        assert!(restored.revoked.is_empty());
        assert!(nav.is_visible("reports", NOW));
        assert_eq!(nav.pinned(), None);
        assert_eq!(nav.adopt_preference(&captured, NOW), Ok(false));
        assert_eq!(nav.pinned(), None);
        assert_eq!(nav.visible_ids(NOW)[0], "home");
    }

    #[test]
    fn revoked_pin_adopted_while_revoked_not_restored_by_same_preference_replay() {
        let revoked_pref = NavPreference::new(scope(), Some("finance".to_owned()), 5);
        let mut adopted = NavState::new(
            scope(),
            vec![home(), payroll(), finance()],
            grant(&["payroll.read"]),
            None,
            NOW,
        )
        .unwrap();
        assert_eq!(adopted.adopt_preference(&revoked_pref, NOW), Ok(true));
        assert_eq!(adopted.pinned(), None);
        adopted.refresh(grant(&["payroll.read", "finance.read"]), NOW);
        assert!(adopted.is_visible("finance", NOW));
        assert_eq!(adopted.adopt_preference(&revoked_pref, NOW), Ok(false));
        assert_eq!(adopted.pinned(), None);
        assert_eq!(adopted.visible_ids(NOW)[0], "home");
        let mut scoped = NavState::new(
            scope(),
            vec![home(), payroll(), finance()],
            grant(&["payroll.read"]),
            None,
            NOW,
        )
        .unwrap();
        scoped.set_scope(scope(), Some(&revoked_pref), NOW);
        assert_eq!(scoped.pinned(), None);
        scoped.refresh(grant(&["payroll.read", "finance.read"]), NOW);
        scoped.set_scope(scope(), Some(&revoked_pref), NOW);
        assert_eq!(scoped.pinned(), None);
        let mut seeded = NavState::new(
            scope(),
            vec![home(), payroll(), finance()],
            grant(&["payroll.read"]),
            Some(&revoked_pref),
            NOW,
        )
        .unwrap();
        assert_eq!(seeded.pinned(), None);
        seeded.refresh(grant(&["payroll.read", "finance.read"]), NOW);
        assert_eq!(seeded.adopt_preference(&revoked_pref, NOW), Ok(false));
        assert_eq!(seeded.pinned(), None);
    }

    #[test]
    fn multi_window_distinct_branches_do_not_share_preference_or_selection() {
        let bangkok = scope();
        let north = NavScope::new(
            "us-1",
            "co-acme",
            Some("north".to_owned()),
            "payroll_approver",
        )
        .unwrap();
        let mut window_a = state();
        window_a.pin("payroll", NOW).unwrap();
        window_a.select("finance", NOW).unwrap();
        let a_preference = window_a.preference();
        assert!(a_preference.applies_to(&bangkok));
        assert!(!a_preference.applies_to(&north));
        assert_eq!(a_preference.scope().branch(), Some("bangkok"));
        let mut window_b = NavState::new(
            north.clone(),
            vec![home(), payroll(), finance()],
            grant(&["payroll.read", "finance.read"]),
            Some(&a_preference),
            NOW,
        )
        .unwrap();
        assert_eq!(window_b.pinned(), None);
        assert_eq!(window_b.current(), None);
        assert_eq!(window_b.revision(), 0);
        window_b.pin("home", NOW).unwrap();
        window_b.select("home", NOW).unwrap();
        assert_eq!(
            window_b.adopt_preference(&a_preference, NOW),
            Err(NavError::ScopeMismatch)
        );
        assert_eq!(window_b.pinned(), Some("home"));
        assert_eq!(window_b.current(), Some("home"));
        assert!(window_b.preference().applies_to(&north));
        assert!(!window_b.preference().applies_to(&bangkok));
        let report = window_a.set_scope(north.clone(), Some(&a_preference), NOW);
        assert_eq!(window_a.scope().branch(), Some("north"));
        assert_eq!(window_a.pinned(), None);
        assert_eq!(window_a.current(), None);
        assert!(report.pinned_cleared);
        assert!(report.current_cleared);
        assert_eq!(window_b.pinned(), Some("home"));
        assert_eq!(window_b.current(), Some("home"));
        let north_preference = NavPreference::new(north, Some("home".to_owned()), 5);
        window_a.set_scope(window_a.scope().clone(), Some(&north_preference), NOW);
        assert_eq!(window_a.pinned(), Some("home"));
        assert_eq!(window_a.preference().revision(), 5);
    }

    #[test]
    fn publish_items_revokes_pinned_and_current_supplementary_routes() {
        let held = grant(&["reports.read"]);
        let entry = supp("reports", "Reports", "/holdings/acme/reports")
            .with_permission("reports.read")
            .with_roles(vec!["payroll_approver".to_owned()]);
        let items =
            supplementary_items(&[home()], vec![entry], &scope(), &held, NOW).unwrap();
        let mut nav = NavState::new(scope(), items.clone(), held.clone(), None, NOW).unwrap();
        nav.pin("reports", NOW).unwrap();
        nav.select("reports", NOW).unwrap();
        let kept = nav.publish_items(items.clone(), NOW).unwrap();
        assert!(kept.revoked.is_empty());
        assert!(!kept.pinned_cleared && !kept.current_cleared);
        assert_eq!(nav.pinned(), Some("reports"));
        assert_eq!(nav.current(), Some("reports"));
        let denied = nav
            .publish_items(
                vec![
                    home(),
                    NavItem::new("reports", "Reports", "/holdings/acme/reports")
                        .with_permission("reports.read")
                        .with_roles(vec!["reviewer".to_owned()]),
                ],
                NOW,
            )
            .unwrap();
        assert_eq!(denied.revoked, vec!["reports".to_owned()]);
        assert!(denied.pinned_cleared && denied.current_cleared);
        assert_eq!(nav.pinned(), None);
        assert_eq!(nav.current(), Some("home"));
        assert_eq!(nav.visible_ids(NOW), vec!["home".to_owned()]);
        assert_eq!(
            nav.resolve_deep_link("/holdings/acme/reports", NOW),
            Err(NavError::Denied("reports".to_owned()))
        );
        let mut removed =
            NavState::new(scope(), items.clone(), held.clone(), None, NOW).unwrap();
        removed.pin("reports", NOW).unwrap();
        removed.select("reports", NOW).unwrap();
        let gone = removed.publish_items(vec![home()], NOW).unwrap();
        assert_eq!(gone.revoked, vec!["reports".to_owned()]);
        assert!(gone.pinned_cleared && gone.current_cleared);
        assert_eq!(removed.pinned(), None);
        assert_eq!(removed.current(), Some("home"));
        let mut invalid = NavState::new(scope(), items, held, None, NOW).unwrap();
        invalid.pin("reports", NOW).unwrap();
        invalid.select("reports", NOW).unwrap();
        assert_eq!(
            invalid.publish_items(vec![home(), home()], NOW),
            Err(NavError::Duplicate("home".to_owned()))
        );
        assert_eq!(invalid.pinned(), Some("reports"));
        assert_eq!(invalid.current(), Some("reports"));
        assert!(invalid.is_visible("reports", NOW));
    }

    #[test]
    fn role_switch_revokes_active_supplemental_page() {
        let held = grant(&["reports.read"]);
        let entry = supp("reports", "Reports", "/holdings/acme/reports")
            .with_permission("reports.read")
            .with_roles(vec!["payroll_approver".to_owned()]);
        let items =
            supplementary_items(&[home()], vec![entry], &scope(), &held, NOW).unwrap();
        let mut nav = NavState::new(scope(), items, held.clone(), None, NOW).unwrap();
        nav.pin("reports", NOW).unwrap();
        nav.select("reports", NOW).unwrap();
        let reviewer =
            NavScope::new("us-1", "co-acme", Some("bangkok".to_owned()), "reviewer").unwrap();
        let stale = NavPreference::new(scope(), Some("reports".to_owned()), 99);
        let report = nav.set_scope(reviewer.clone(), Some(&stale), NOW);
        assert_eq!(report.revoked, vec!["reports".to_owned()]);
        assert!(report.pinned_cleared && report.current_cleared);
        assert_eq!(nav.pinned(), None);
        assert_eq!(nav.current(), None);
        assert_eq!(
            nav.resolve_deep_link("/holdings/acme/reports", NOW),
            Err(NavError::Denied("reports".to_owned()))
        );
        assert_eq!(
            nav.deep_link_href("/holdings/acme/reports", NOW),
            Err(NavError::Denied("reports".to_owned()))
        );
        assert_eq!(
            nav.select("reports", NOW),
            Err(NavError::Denied("reports".to_owned()))
        );
        assert_eq!(
            nav.pin("reports", NOW),
            Err(NavError::Denied("reports".to_owned()))
        );
        let entry = supp("reports", "Reports", "/holdings/acme/reports")
            .with_permission("reports.read")
            .with_roles(vec!["payroll_approver".to_owned()]);
        let reviewer_items =
            supplementary_items(&[home()], vec![entry], &reviewer, &held, NOW).unwrap();
        assert_eq!(ids(&reviewer_items), vec!["home".to_owned()]);
        let published = nav.publish_items(reviewer_items, NOW).unwrap();
        assert!(published.revoked.is_empty());
        assert!(!published.pinned_cleared && !published.current_cleared);
        assert_eq!(nav.pinned(), None);
        assert_eq!(nav.current(), None);
        assert_eq!(
            nav.resolve_deep_link("/holdings/acme/reports", NOW),
            Err(NavError::Unknown("/holdings/acme/reports".to_owned()))
        );
        assert_eq!(nav.visible_ids(NOW), vec!["home".to_owned()]);
        assert_eq!(nav.select("home", NOW), Ok(true));
        assert_eq!(nav.current(), Some("home"));
    }

    #[test]
    fn duplicate_href_alias_cannot_bypass_revoked_role_page() {
        let alias = NavItem::new("finance-alias", "Finance", "/holdings/acme/finance");
        let catalogue = || vec![home(), finance(), alias.clone()];
        let mut nav = NavState::new(
            scope(),
            catalogue(),
            grant(&["payroll.read", "finance.read"]),
            None,
            NOW,
        )
        .unwrap();
        assert_eq!(
            nav.resolve_deep_link("/holdings/acme/finance", NOW),
            Ok("finance".to_owned())
        );
        nav.pin("finance-alias", NOW).unwrap();
        nav.select("finance-alias", NOW).unwrap();
        let reviewer =
            NavScope::new("us-1", "co-acme", Some("bangkok".to_owned()), "reviewer").unwrap();
        let report = nav.set_scope(reviewer, None, NOW);
        assert_eq!(
            report.revoked,
            vec!["finance-alias".to_owned(), "finance".to_owned()]
        );
        assert!(report.pinned_cleared && report.current_cleared);
        assert_eq!(nav.pinned(), None);
        assert_eq!(nav.current(), None);
        assert_eq!(nav.visible_ids(NOW), vec!["home".to_owned()]);
        assert!(!nav.is_visible("finance-alias", NOW));
        assert_eq!(
            nav.pin("finance-alias", NOW),
            Err(NavError::Denied("finance-alias".to_owned()))
        );
        assert_eq!(
            nav.select("finance-alias", NOW),
            Err(NavError::Denied("finance-alias".to_owned()))
        );
        assert_eq!(
            nav.resolve_deep_link("/holdings/acme/finance", NOW),
            Err(NavError::Denied("finance".to_owned()))
        );
        assert_eq!(
            nav.deep_link_href("/holdings/acme/finance", NOW),
            Err(NavError::Denied("finance".to_owned()))
        );
        let published = nav.publish_items(catalogue(), NOW).unwrap();
        assert!(published.revoked.is_empty());
        assert_eq!(nav.visible_ids(NOW), vec!["home".to_owned()]);
        assert_eq!(
            nav.resolve_deep_link("/holdings/acme/finance", NOW),
            Err(NavError::Denied("finance".to_owned()))
        );
        let other_company =
            NavScope::new("us-1", "co-other", Some("bangkok".to_owned()), "payroll_approver")
                .unwrap();
        nav.set_scope(other_company, None, NOW);
        assert_eq!(nav.visible_ids(NOW).len(), 3);
        nav.refresh(grant(&["payroll.read"]), NOW);
        assert_eq!(nav.visible_ids(NOW), vec!["home".to_owned()]);
        assert!(!nav.is_visible("finance-alias", NOW));
        assert_eq!(
            nav.resolve_deep_link("/holdings/acme/finance", NOW),
            Err(NavError::Denied("finance".to_owned()))
        );
    }

    #[test]
    fn adopt_preference_clears_current_when_grant_expires() {
        let expiring =
            NavGrant::new(vec!["payroll.read".to_owned()], true, Some(NOW + 1_000));
        let mut nav =
            NavState::new(scope(), vec![home(), payroll()], expiring, None, NOW).unwrap();
        nav.select("payroll", NOW).unwrap();
        let fresh = NavPreference::new(scope(), Some("home".to_owned()), 4);
        assert_eq!(nav.adopt_preference(&fresh, NOW + 2_000), Ok(true));
        assert_eq!(nav.pinned(), None);
        assert_eq!(nav.current(), None);
        assert!(nav.visible_items(NOW + 2_000).is_empty());
    }

    #[test]
    fn downgrade_refresh_falls_back_from_selection_to_prior_default() {
        let mut nav = state();
        nav.pin("payroll", NOW).unwrap();
        nav.select("finance", NOW).unwrap();
        let report = nav.refresh(grant(&["payroll.read"]), NOW);
        assert_eq!(report.revoked, vec!["finance".to_owned()]);
        assert!(report.current_cleared);
        assert!(!report.pinned_cleared);
        assert_eq!(nav.pinned(), Some("payroll"));
        assert_eq!(nav.current(), Some("payroll"));
        assert_eq!(nav.effective_current(NOW), Some("payroll".to_owned()));
        assert_eq!(
            nav.select("finance", NOW),
            Err(NavError::Denied("finance".to_owned()))
        );
        assert_eq!(
            nav.pin("finance", NOW),
            Err(NavError::Denied("finance".to_owned()))
        );
        assert_eq!(
            nav.resolve_deep_link("/holdings/acme/finance", NOW),
            Err(NavError::Denied("finance".to_owned()))
        );
        assert_eq!(
            nav.deep_link_href("/holdings/acme/finance", NOW),
            Err(NavError::Denied("finance".to_owned()))
        );
    }

    #[test]
    fn downgrade_refresh_falls_back_to_first_visible_when_default_revoked() {
        let mut nav = state();
        nav.pin("finance", NOW).unwrap();
        nav.select("finance", NOW).unwrap();
        let report = nav.refresh(grant(&["payroll.read"]), NOW);
        assert_eq!(report.revoked, vec!["finance".to_owned()]);
        assert!(report.pinned_cleared && report.current_cleared);
        assert_eq!(nav.pinned(), None);
        assert_eq!(nav.current(), Some("home"));
        assert_eq!(nav.effective_current(NOW), Some("home".to_owned()));
        assert_eq!(
            nav.select("finance", NOW),
            Err(NavError::Denied("finance".to_owned()))
        );
        assert_eq!(
            nav.resolve_deep_link("/holdings/acme/finance", NOW),
            Err(NavError::Denied("finance".to_owned()))
        );
    }

    #[test]
    fn role_switch_effective_current_is_fail_closed_with_fallback() {
        let mut nav = state();
        nav.select("finance", NOW).unwrap();
        let reviewer =
            NavScope::new("us-1", "co-acme", Some("bangkok".to_owned()), "reviewer").unwrap();
        let report = nav.set_scope(reviewer, None, NOW);
        assert!(report.current_cleared);
        assert_eq!(nav.current(), None);
        assert_eq!(nav.effective_current(NOW), Some("home".to_owned()));
        assert_eq!(
            nav.select("finance", NOW),
            Err(NavError::Denied("finance".to_owned()))
        );
        assert_eq!(
            nav.pin("finance", NOW),
            Err(NavError::Denied("finance".to_owned()))
        );
        assert_eq!(
            nav.resolve_deep_link("/holdings/acme/finance", NOW),
            Err(NavError::Denied("finance".to_owned()))
        );
    }

    #[test]
    fn effective_current_never_returns_expired_selection() {
        let expiring =
            NavGrant::new(vec!["payroll.read".to_owned()], true, Some(NOW + 1_000));
        let mut nav =
            NavState::new(scope(), vec![home(), payroll()], expiring, None, NOW).unwrap();
        nav.select("payroll", NOW).unwrap();
        assert_eq!(nav.effective_current(NOW), Some("payroll".to_owned()));
        assert_eq!(nav.effective_current(NOW + 2_000), None);
        assert_eq!(
            nav.select("payroll", NOW + 2_000),
            Err(NavError::Denied("payroll".to_owned()))
        );
        assert_eq!(
            nav.resolve_deep_link("/holdings/acme/payroll", NOW + 2_000),
            Err(NavError::Denied("payroll".to_owned()))
        );
    }

    #[test]
    fn publish_items_clears_selection_when_route_changes_under_same_id() {
        let mut nav = state();
        nav.pin("payroll", NOW).unwrap();
        nav.select("payroll", NOW).unwrap();
        let revision = nav.revision();
        let report = nav
            .publish_items(
                vec![
                    home(),
                    NavItem::new("payroll", "Payroll moved", "/holdings/acme/payroll-moved")
                        .with_permission("payroll.read"),
                    finance(),
                ],
                NOW,
            )
            .unwrap();
        assert!(report.pinned_cleared && report.current_cleared);
        assert_eq!(nav.pinned(), None);
        assert_eq!(nav.current(), Some("home"));
        assert_eq!(nav.effective_current(NOW), Some("home".to_owned()));
        assert!(nav.is_visible("home", NOW));
        assert_eq!(nav.revision(), revision + 1);
        assert!(nav
            .visible_items(NOW)
            .iter()
            .all(|item| item.href != "/holdings/acme/payroll"));
        assert_eq!(
            nav.resolve_deep_link("/holdings/acme/payroll", NOW),
            Err(NavError::Unknown("/holdings/acme/payroll".to_owned()))
        );
        assert_eq!(
            nav.resolve_deep_link("/holdings/acme/payroll-moved", NOW),
            Ok("payroll".to_owned())
        );
    }

    #[test]
    fn publish_items_falls_back_to_unchanged_pinned_route() {
        let mut nav = state();
        nav.pin("payroll", NOW).unwrap();
        nav.select("finance", NOW).unwrap();
        let report = nav.publish_items(vec![home(), payroll()], NOW).unwrap();
        assert_eq!(report.revoked, vec!["finance".to_owned()]);
        assert!(report.current_cleared);
        assert!(!report.pinned_cleared);
        assert_eq!(nav.pinned(), Some("payroll"));
        assert_eq!(nav.current(), Some("payroll"));
        assert_eq!(nav.effective_current(NOW), Some("payroll".to_owned()));
        assert!(nav
            .visible_items(NOW)
            .iter()
            .all(|item| item.label != "Finance"));
        assert_eq!(
            nav.resolve_deep_link("/holdings/acme/finance", NOW),
            Err(NavError::Unknown("/holdings/acme/finance".to_owned()))
        );
    }

    #[test]
    fn publish_items_does_not_fall_back_to_route_changed_pin() {
        let moved = || {
            NavItem::new("payroll", "Payroll moved", "/holdings/acme/payroll-moved")
                .with_permission("payroll.read")
        };
        let mut nav = state();
        nav.pin("payroll", NOW).unwrap();
        nav.select("finance", NOW).unwrap();
        let revision = nav.revision();
        let report = nav.publish_items(vec![home(), moved()], NOW).unwrap();
        assert_eq!(report.revoked, vec!["finance".to_owned()]);
        assert!(report.pinned_cleared && report.current_cleared);
        assert_eq!(
            report.visible,
            vec!["home".to_owned(), "payroll".to_owned()]
        );
        assert_eq!(nav.pinned(), None);
        assert_eq!(nav.current(), Some("home"));
        assert_eq!(nav.effective_current(NOW), Some("home".to_owned()));
        assert_eq!(nav.visible_ids(NOW), report.visible);
        assert_eq!(nav.revision(), revision + 1);
        let mut reordered = state();
        reordered.pin("payroll", NOW).unwrap();
        reordered.select("finance", NOW).unwrap();
        let moved_first = reordered.publish_items(vec![moved(), home()], NOW).unwrap();
        assert!(moved_first.pinned_cleared && moved_first.current_cleared);
        assert_eq!(reordered.pinned(), None);
        assert_eq!(reordered.current(), Some("home"));
        let mut unsafe_nav = state();
        unsafe_nav.pin("payroll", NOW).unwrap();
        unsafe_nav.select("finance", NOW).unwrap();
        let unsafe_revision = unsafe_nav.revision();
        let unsafe_report = unsafe_nav
            .publish_items(
                vec![
                    home(),
                    NavItem::new("payroll", "Payroll", "javascript:alert(1)")
                        .with_permission("payroll.read"),
                    finance(),
                ],
                NOW,
            )
            .unwrap();
        assert!(unsafe_report.pinned_cleared);
        assert!(!unsafe_report.current_cleared);
        assert_eq!(
            unsafe_report.visible,
            vec!["home".to_owned(), "finance".to_owned()]
        );
        assert_eq!(unsafe_nav.pinned(), None);
        assert_eq!(unsafe_nav.current(), Some("finance"));
        assert_eq!(unsafe_nav.revision(), unsafe_revision + 1);
    }

    #[derive(Clone, PartialEq)]
    struct NavProps {
        scope: NavScope,
        deep_link: Option<String>,
    }

    fn nav_root(props: NavProps) -> Element {
        rsx! {
            WorkspaceNavigation {
                scope: props.scope,
                items: vec![home(), payroll(), finance()],
                grant: grant(&["payroll.read", "finance.read"]),
                preference: None,
                deep_link: props.deep_link,
                now_ms: NOW,
                on_select: None,
                on_pin: None,
            }
        }
    }

    #[test]
    fn role_hidden_active_page_renders_no_keyboard_actionable_link() {
        let mut approver = dioxus::dioxus_vdom::VirtualDom::new_with_props(
            nav_root,
            NavProps {
                scope: scope(),
                deep_link: Some("/holdings/acme/finance".to_owned()),
            },
        );
        let approver_text = format!("{:?}", approver.rebuild_to_vec());
        assert!(approver_text.contains("/holdings/acme/finance"), "{approver_text}");
        assert!(approver_text.contains("Finance"), "{approver_text}");
        let reviewer_scope =
            NavScope::new("us-1", "co-acme", Some("bangkok".to_owned()), "reviewer").unwrap();
        let mut reviewer = dioxus::dioxus_vdom::VirtualDom::new_with_props(
            nav_root,
            NavProps {
                scope: reviewer_scope,
                deep_link: Some("/holdings/acme/finance".to_owned()),
            },
        );
        let reviewer_text = format!("{:?}", reviewer.rebuild_to_vec());
        assert!(
            reviewer_text.contains("no longer available for your role"),
            "{reviewer_text}"
        );
        assert!(!reviewer_text.contains("/holdings/acme/finance"), "{reviewer_text}");
        assert!(!reviewer_text.contains("Finance"), "{reviewer_text}");
        assert!(reviewer_text.contains("/holdings/acme/home"), "{reviewer_text}");
    }

    type NavHeld = std::rc::Rc<std::cell::RefCell<Option<Signal<NavProps>>>>;

    #[derive(Clone, PartialEq)]
    struct LiveNavProps {
        held: NavHeld,
        initial: NavProps,
    }

    fn live_nav_root(props: LiveNavProps) -> Element {
        let current = use_signal(|| props.initial.clone());
        *props.held.borrow_mut() = Some(current);
        let shown = current.read().clone();
        rsx! {
            WorkspaceNavigation {
                scope: shown.scope,
                items: vec![home(), payroll(), finance()],
                grant: grant(&["payroll.read", "finance.read"]),
                preference: None,
                deep_link: shown.deep_link,
                now_ms: NOW,
                on_select: None,
                on_pin: None,
            }
        }
    }

    #[test]
    fn mounted_role_shrink_rejects_stale_deep_link_and_falls_back() {
        use crate::graph_editor::render_harness::{held, Live};
        let held: NavHeld = held();
        let mut live = Live::start(
            live_nav_root,
            LiveNavProps {
                held: held.clone(),
                initial: NavProps {
                    scope: scope(),
                    deep_link: Some("/holdings/acme/finance".to_owned()),
                },
            },
            held,
        );
        let text = live.text();
        assert!(text.contains("Finance"), "{text}");
        assert!(text.contains("Pages for payroll_approver"), "{text}");
        let reviewer =
            NavScope::new("us-1", "co-acme", Some("bangkok".to_owned()), "reviewer").unwrap();
        live.set(NavProps {
            scope: reviewer,
            deep_link: Some("/holdings/acme/finance".to_owned()),
        });
        let text = live.text();
        assert!(text.contains("no longer available for your role"), "{text}");
        assert!(!text.contains("Finance"), "{text}");
        assert!(text.contains("Pages for reviewer"), "{text}");
        assert!(text.contains("Home"), "{text}");
    }

}
