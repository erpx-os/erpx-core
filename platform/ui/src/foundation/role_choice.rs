use std::sync::Arc;

use super::SIGN_IN_TEXT;
use super::client_config::{default_base, live_config, origin_of, setting};
use super::company_selector::stored_company_selector;
use super::query::decode_part;
use super::{blocked_transport, client_transport, held_context, pct_decode};

pub(super) const ROLE_CHANGED_TEXT: &str =
    "Your access or selected role changed. Review the current choices and choose again.";
pub(super) const ROLE_NONE_TEXT: &str =
    "No current role and package can open this page. Return to Apps to choose a workspace.";
pub(super) const ROLE_FAIL_TEXT: &str = "Could not select the work role. Try again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct RoleOption {
    pub(super) id: String,
    pub(super) version: i64,
    pub(super) label: String,
    pub(super) href: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct RoleList {
    pub(super) options: Vec<RoleOption>,
    pub(super) revision: i64,
    pub(super) selected: Option<String>,
    pub(super) valid: bool,
    pub(super) company: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct RoleSelected {
    pub(super) id: String,
    pub(super) revision: i64,
    pub(super) href: String,
}

pub(super) fn role_href_denied(href: &str) -> bool {
    let key = |pair: &str| -> String {
        let key = pair.split('=').next().unwrap_or(pair);
        pct_decode(key)
            .unwrap_or_else(|| key.to_owned())
            .replace('+', " ")
            .trim()
            .trim_start_matches('?')
            .trim()
            .to_ascii_lowercase()
    };
    let mut current = href.to_owned();
    for _ in 0..4 {
        if current
            .split(['&', ';', '?', '#'])
            .filter(|pair| !pair.is_empty())
            .any(|pair| {
                matches!(
                    key(pair).as_str(),
                    "access_token"
                        | "access-token"
                        | "accesstoken"
                        | "actor"
                        | "actor_id"
                        | "actorid"
                        | "assignment"
                        | "assignment_id"
                        | "assignmentid"
                        | "api-key"
                        | "api_key"
                        | "apikey"
                        | "company"
                        | "company_id"
                        | "companyid"
                        | "error"
                        | "principal"
                        | "principalid"
                        | "refresh-token"
                        | "refresh_token"
                        | "refreshtoken"
                        | "role"
                        | "secret"
                        | "session-id"
                        | "session_id"
                        | "sessionid"
                        | "subject"
                        | "tenant"
                        | "tenantid"
                        | "token"
                        | "user"
                        | "user_id"
                        | "userid"
                )
            })
        {
            return true;
        }
        let Some(decoded) = pct_decode(&current) else {
            break;
        };
        if decoded == current {
            break;
        }
        current = decoded;
    }
    false
}

pub(super) fn role_option_ok(option: &RoleOption) -> bool {
    option.version > 0
        && !option.id.trim().is_empty()
        && option.id.chars().count() <= crate::MAX_NAV_TEXT
        && !option.label.trim().is_empty()
        && option.label.chars().count() <= crate::MAX_NAV_TEXT
        && crate::safe_nav_href(&option.href)
        && !role_href_denied(&option.href)
}

pub(super) fn role_options_revoked(list: &RoleList, company: &str) -> bool {
    !list.valid
        || !role_entry_company_ok(&list.company)
        || !role_entry_company_ok(company)
        || list.company != company
}

pub(super) fn role_visible_options(list: &RoleList, company: &str) -> Vec<RoleOption> {
    if role_options_revoked(list, company) {
        return Vec::new();
    }
    role_stamp_options(
        list.options
            .iter()
            .filter(|option| role_option_ok(option))
            .cloned()
            .collect(),
    )
}

pub(super) fn role_pick_still_valid(
    list: &RoleList,
    company: &str,
    pick: Option<&RoleOption>,
) -> bool {
    let Some(pick) = pick else {
        return false;
    };
    role_visible_options(list, company)
        .iter()
        .any(|option| option == pick)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum RoleError {
    Conflict(String),
    Unauthenticated(String),
    Http {
        status: u16,
        code: String,
        message: String,
    },
    Transport(String),
    Malformed(String),
}

impl std::fmt::Display for RoleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RoleError::Conflict(message)
            | RoleError::Unauthenticated(message)
            | RoleError::Transport(message)
            | RoleError::Malformed(message) => write!(f, "{message}"),
            RoleError::Http {
                status,
                code,
                message,
            } => write!(f, "http {status} {code}: {message}"),
        }
    }
}

impl std::error::Error for RoleError {}

pub(super) trait RolePort: Send + Sync {
    fn list(&self) -> Result<RoleList, RoleError>;
    fn select(&self, id: &str, version: i64, revision: i64) -> Result<RoleSelected, RoleError>;
    fn list_for(&self, _company: &str) -> Result<RoleList, RoleError> {
        self.list()
    }
    fn select_for(
        &self,
        _company: &str,
        id: &str,
        version: i64,
        revision: i64,
    ) -> Result<RoleSelected, RoleError> {
        self.select(id, version, revision)
    }
}

#[derive(Clone)]
pub(super) struct RoleWrap(pub(super) Arc<dyn RolePort>);

impl PartialEq for RoleWrap {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

pub(super) struct HttpRolePort<T: erpx_client::Transport> {
    pub(super) base: String,
    pub(super) slug: String,
    pub(super) headers: Vec<(String, String)>,
    pub(super) company: String,
    pub(super) transport: T,
}

impl<T: erpx_client::Transport> HttpRolePort<T> {
    pub(super) fn new(
        base: impl Into<String>,
        slug: impl Into<String>,
        headers: Vec<(String, String)>,
        company: impl Into<String>,
        transport: T,
    ) -> Self {
        Self {
            base: base.into().trim_end_matches('/').to_owned(),
            slug: slug.into(),
            headers,
            company: company.into(),
            transport,
        }
    }

    fn url(&self) -> String {
        format!(
            "{}/api/v1/holdings/{}/assignments/active",
            self.base,
            erpx_client::wire::escape(&self.slug)
        )
    }

    fn send_headers_for(
        &self,
        mutation: bool,
        company: Option<&str>,
    ) -> Vec<(String, String)> {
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
        let company = match company {
            Some(company) if !company.is_empty() => company,
            _ => &self.company,
        };
        if !company.is_empty() {
            out.push((
                "x-erpx-context-company".to_owned(),
                company.to_owned(),
            ));
            out.push((
                "x-erpx-requested-company".to_owned(),
                company.to_owned(),
            ));
        }
        if mutation {
            out.push(("content-type".to_owned(), "application/json".to_owned()));
            if let Some(origin) = origin_of(&self.base) {
                out.push(("origin".to_owned(), origin));
            }
        }
        out
    }
}

impl<T: erpx_client::Transport + Send + Sync> RolePort for HttpRolePort<T> {
    fn list(&self) -> Result<RoleList, RoleError> {
        self.list_for("")
    }

    fn list_for(&self, company: &str) -> Result<RoleList, RoleError> {
        if self.slug.is_empty() {
            return Err(RoleError::Malformed("holding slug is required".into()));
        }
        let company = if company.is_empty() {
            &self.company
        } else {
            company
        };
        if !role_entry_company_ok(company) {
            return Err(RoleError::Malformed("company is required".into()));
        }
        let reply = self
            .transport
            .get(&self.url(), &self.send_headers_for(false, Some(company)))
            .map_err(RoleError::Transport)?;
        if !(200..300).contains(&reply.status) {
            return Err(role_fail(reply.status, &reply.body));
        }
        parse_role_list(&reply.body, company)
    }

    fn select(&self, id: &str, version: i64, revision: i64) -> Result<RoleSelected, RoleError> {
        self.select_for("", id, version, revision)
    }

    fn select_for(
        &self,
        company: &str,
        id: &str,
        version: i64,
        revision: i64,
    ) -> Result<RoleSelected, RoleError> {
        if self.slug.is_empty() {
            return Err(RoleError::Malformed("holding slug is required".into()));
        }
        let company = if company.is_empty() {
            &self.company
        } else {
            company
        };
        if !role_entry_company_ok(company) {
            return Err(RoleError::Malformed("company is required".into()));
        }
        if id.is_empty()
            || id.trim() != id
            || id.chars().count() > crate::MAX_NAV_TEXT
            || id.chars()
                .any(|ch| ch.is_control() || ch.is_whitespace() || matches!(ch, '/' | '\\'))
            || version <= 0
            || revision < 0
        {
            return Err(RoleError::Malformed(
                "assignment selection is malformed".into(),
            ));
        }
        let reply = self
            .transport
            .post(
                &self.url(),
                &self.send_headers_for(true, Some(company)),
                &role_body(id, version, revision),
            )
            .map_err(RoleError::Transport)?;
        if reply.status == 409 {
            return Err(RoleError::Conflict(role_message(&reply.body)));
        }
        if !(200..300).contains(&reply.status) {
            return Err(role_fail(reply.status, &reply.body));
        }
        parse_role_selected(&reply.body, id, company)
    }
}

pub(super) fn live_role_port(held: Option<erpx_client::Context>) -> RoleWrap {
    let context = held_context(held);
    let company = context
        .as_ref()
        .map(|context| context.company().to_owned())
        .or_else(stored_company_selector)
        .unwrap_or_default();
    let headers = match setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => vec![("cookie".to_owned(), cookie)],
        None => Vec::new(),
    };
    let (base, slug, anchor, transport) = match live_config() {
        Ok(config) => (
            config.base.clone(),
            config.slug.clone(),
            config.anchor.clone(),
            client_transport(config.fingerprint.clone()),
        ),
        Err(error) => (
            default_base(),
            String::new(),
            String::new(),
            blocked_transport(error),
        ),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let headers = {
        let mut headers = headers;
        if let Some(host) = anchor.split("://").nth(1).filter(|host| !host.is_empty()) {
            headers.push(("host".to_owned(), host.to_owned()));
        }
        headers
    };
    #[cfg(target_arch = "wasm32")]
    let _ = &anchor;
    RoleWrap(Arc::new(HttpRolePort::new(
        base, slug, headers, company, transport,
    )))
}

pub(super) const WORKSPACE_CHOICE_EMPTY_TEXT: &str =
    "No products have both available purchase/history rights and current workspace access.";
pub(super) const WORKSPACE_CHOICE_FAIL_TEXT: &str = "Could not load workspaces. Try again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct WorkspaceChoice {
    pub(super) key: String,
    pub(super) label: String,
    pub(super) kind: String,
    pub(super) holding: String,
    pub(super) company: String,
    pub(super) workspace: String,
    pub(super) branch: Option<String>,
    pub(super) product: String,
    pub(super) company_id: String,
    pub(super) target: String,
    pub(super) scope: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ChoicePreviewRole {
    pub(super) id: String,
    pub(super) label: String,
    pub(super) version: String,
    pub(super) selected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ChoicePreview {
    pub(super) roles: Vec<ChoicePreviewRole>,
    pub(super) revision: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ChoiceError {
    Unauthenticated(String),
    Http {
        status: u16,
        code: String,
        message: String,
    },
    Transport(String),
    Malformed(String),
}

impl std::fmt::Display for ChoiceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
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

pub(super) trait ChoicePort: Send + Sync {
    fn list(&self) -> Result<Vec<WorkspaceChoice>, ChoiceError>;
    fn preview(&self, key: &str) -> Result<ChoicePreview, ChoiceError>;
}

#[derive(Clone)]
pub(super) struct ChoiceWrap(pub(super) Arc<dyn ChoicePort>);

impl PartialEq for ChoiceWrap {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

pub(super) struct HttpChoicePort<T: erpx_client::Transport> {
    pub(super) base: String,
    pub(super) headers: Vec<(String, String)>,
    pub(super) transport: T,
}

impl<T: erpx_client::Transport> HttpChoicePort<T> {
    pub(super) fn new(base: impl Into<String>, headers: Vec<(String, String)>, transport: T) -> Self {
        Self {
            base: base.into().trim_end_matches('/').to_owned(),
            headers,
            transport,
        }
    }

    fn url(&self, key: Option<&str>) -> String {
        let base = format!("{}/api/v1/account/switcher-context", self.base);
        match key {
            Some(key) => format!("{base}?workspace={}", erpx_client::wire::escape(key)),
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

    fn fetch(&self, key: Option<&str>) -> Result<RoleVal, ChoiceError> {
        let reply = self
            .transport
            .get(&self.url(key), &self.send_headers())
            .map_err(ChoiceError::Transport)?;
        if !(200..300).contains(&reply.status) {
            return Err(choice_fail(reply.status, &reply.body));
        }
        let root =
            role_root(&reply.body).map_err(|error| ChoiceError::Malformed(error.to_string()))?;
        role_get(&root, "data")
            .cloned()
            .ok_or_else(|| ChoiceError::Malformed("missing data".into()))
    }
}

impl<T: erpx_client::Transport + Send + Sync> ChoicePort for HttpChoicePort<T> {
    fn list(&self) -> Result<Vec<WorkspaceChoice>, ChoiceError> {
        Ok(parse_workspace_choices(&self.fetch(None)?))
    }

    fn preview(&self, key: &str) -> Result<ChoicePreview, ChoiceError> {
        if key.is_empty() {
            return Err(ChoiceError::Malformed("workspace key is required".into()));
        }
        Ok(parse_choice_preview(&self.fetch(Some(key))?))
    }
}

pub(super) fn live_choice_port(_held: Option<erpx_client::Context>) -> ChoiceWrap {
    let headers = match setting("ERPX_INBOX_COOKIE") {
        Some(cookie) => vec![("cookie".to_owned(), cookie)],
        None => Vec::new(),
    };
    let (base, anchor, transport) = match live_config() {
        Ok(config) => (
            config.base.clone(),
            config.anchor.clone(),
            client_transport(config.fingerprint.clone()),
        ),
        Err(error) => (
            default_base(),
            String::new(),
            blocked_transport(error),
        ),
    };
    #[cfg(not(target_arch = "wasm32"))]
    let headers = {
        let mut headers = headers;
        if let Some(host) = anchor.split("://").nth(1).filter(|host| !host.is_empty()) {
            headers.push(("host".to_owned(), host.to_owned()));
        }
        headers
    };
    #[cfg(target_arch = "wasm32")]
    let _ = &anchor;
    ChoiceWrap(Arc::new(HttpChoicePort::new(base, headers, transport)))
}

pub(super) fn choice_message(body: &str) -> String {
    erpx_client::wire::error_message(body)
        .unwrap_or_else(|| WORKSPACE_CHOICE_FAIL_TEXT.to_owned())
}

pub(super) fn choice_fail(status: u16, body: &str) -> ChoiceError {
    let code = erpx_client::wire::error_code(body).unwrap_or_default();
    let message = choice_message(body);
    match status {
        401 => ChoiceError::Unauthenticated(message),
        _ => ChoiceError::Http {
            status,
            code,
            message,
        },
    }
}

pub(super) fn role_message(body: &str) -> String {
    erpx_client::wire::error_message(body).unwrap_or_else(|| ROLE_FAIL_TEXT.to_owned())
}

pub(super) fn role_fail(status: u16, body: &str) -> RoleError {
    let code = erpx_client::wire::error_code(body).unwrap_or_default();
    let message = role_message(body);
    match status {
        401 => RoleError::Unauthenticated(message),
        409 => RoleError::Conflict(message),
        _ => RoleError::Http {
            status,
            code,
            message,
        },
    }
}

pub(super) fn role_body(id: &str, version: i64, revision: i64) -> String {
    format!(
        "{{\"assignmentId\":{},\"assignmentVersion\":{version},\"revision\":{revision}}}",
        role_quote(id)
    )
}

pub(super) fn role_quote(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000c}' => out.push_str("\\f"),
            ch if ch.is_control() => out.push_str(&format!("\\u{:04x}", ch as u32)),
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

pub(super) fn role_launch_path(company: &str, next: &str) -> String {
    let next = if crate::front_access::valid_return_path(next) {
        next
    } else {
        "/"
    };
    format!(
        "/launch?companyId={}&next={}",
        erpx_client::wire::escape(company),
        erpx_client::wire::escape(next)
    )
}

pub(super) fn role_go(path: &str) -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(window) = web_sys::window() {
            window.location().assign(path);
            return true;
        }
        false
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = path;
        false
    }
}

#[cfg(target_arch = "wasm32")]
pub(super) fn role_next() -> String {
    web_sys::window()
        .and_then(|window| {
            let location = window.location();
            Some(format!(
                "{}{}{}",
                location.pathname().unwrap_or_default(),
                location.search().unwrap_or_default(),
                location.hash().unwrap_or_default()
            ))
        })
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "/".to_owned())
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn role_next() -> String {
    "/".to_owned()
}

pub(super) fn role_choice_route_open() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()
            .and_then(|window| window.location().pathname().ok())
            .is_some_and(|path| path == "/choose-work-role")
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        setting("ERPX_APPS_ROUTE")
            .map(|raw| raw.split(['?', '#']).next().unwrap_or_default() == "/choose-work-role")
            .unwrap_or(false)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum RoleChoiceEntry {
    Absent,
    Denied,
    Ready {
        company: String,
        next: String,
        changed: bool,
    },
}

pub(super) fn role_entry_company_ok(company: &str) -> bool {
    !company.is_empty()
        && company.chars().count() <= 128
        && !company.chars().any(|ch| ch.is_control() || ch.is_whitespace())
}

pub(super) fn role_entry_next_ok(slug: &str, next: &str) -> bool {
    if next.chars().count() > 2000
        || next.chars().any(|ch| (ch as u32) <= 0x20)
        || !crate::front_access::valid_return_path(next)
        || !crate::safe_nav_href(next)
    {
        return false;
    }
    let path = next.split(['?', '#']).next().unwrap_or_default();
    let mut parts = path.split('/');
    if parts.next() != Some("") || parts.next() != Some("holdings") {
        return false;
    }
    let Some(holding) = parts.next() else {
        return false;
    };
    let Some(holding) = pct_decode(holding) else {
        return false;
    };
    if holding.is_empty() || holding == "." || holding == ".." {
        return false;
    }
    if !slug.is_empty() && holding != slug {
        return false;
    }
    for segment in parts {
        match pct_decode(segment) {
            Some(segment) if segment != "." && segment != ".." => {}
            _ => return false,
        }
    }
    true
}

pub(super) fn role_choice_entry(slug: &str, raw: Option<&str>) -> RoleChoiceEntry {
    let Some(raw) = raw else {
        return RoleChoiceEntry::Absent;
    };
    let head = raw.split('#').next().unwrap_or_default();
    let (path, query) = match head.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (head, None),
    };
    if path != "/choose-work-role" {
        return RoleChoiceEntry::Absent;
    }
    let Some(query) = query else {
        return RoleChoiceEntry::Denied;
    };
    if !crate::front_access::valid_return_path(raw) {
        return RoleChoiceEntry::Denied;
    }
    let mut company: Option<String> = None;
    let mut next: Option<String> = None;
    let mut notice: Option<String> = None;
    for pair in query.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = match pair.split_once('=') {
            Some((name, value)) => (name, value),
            None => (pair, ""),
        };
        let decoded_name = decode_part(name);
        let slot = match decoded_name.as_str() {
            "companyId" => &mut company,
            "next" => &mut next,
            "notice" => &mut notice,
            _ => continue,
        };
        if slot.is_some() {
            return RoleChoiceEntry::Denied;
        }
        let Some(value) = pct_decode(value) else {
            return RoleChoiceEntry::Denied;
        };
        *slot = Some(value);
    }
    let (Some(company), Some(next)) = (company, next) else {
        return RoleChoiceEntry::Denied;
    };
    if !role_entry_company_ok(&company) || !role_entry_next_ok(slug, &next) {
        return RoleChoiceEntry::Denied;
    }
    RoleChoiceEntry::Ready {
        company,
        next,
        changed: notice.as_deref() == Some("access-changed"),
    }
}

pub(super) fn role_data(body: &str) -> Result<RoleVal, RoleError> {
    let root = role_root(body)?;
    role_get(&root, "data")
        .cloned()
        .ok_or_else(|| RoleError::Malformed("missing data".into()))
}

pub(super) fn role_stamp_options(options: Vec<RoleOption>) -> Vec<RoleOption> {
    let mut kept: Vec<RoleOption> = Vec::new();
    let mut conflict: Vec<(String, i64)> = Vec::new();
    for option in options {
        let stamp = (option.id.clone(), option.version);
        if conflict.contains(&stamp) {
            continue;
        }
        match kept
            .iter()
            .position(|row| row.id == option.id && row.version == option.version)
        {
            Some(index) if kept[index] == option => {}
            Some(_) => conflict.push(stamp),
            None => kept.push(option),
        }
    }
    kept.retain(|row| !conflict.contains(&(row.id.clone(), row.version)));
    kept
}

pub(super) fn role_href_branch(href: &str) -> Option<String> {
    let path = href.split(['?', '#']).next().unwrap_or(href);
    let mut segments = path.split('/');
    while let Some(segment) = segments.next() {
        if segment == "branches" {
            return segments
                .next()
                .map(|segment| pct_decode(segment).unwrap_or_default());
        }
    }
    None
}

pub(super) fn role_option_company_ok(row: &RoleVal, company: &str) -> bool {
    match role_get(row, "companyId") {
        None => true,
        Some(RoleVal::Text(value)) => value == company,
        Some(_) => false,
    }
}

pub(super) fn role_option_branch_ok(row: &RoleVal, href: &str) -> bool {
    match role_get(row, "branchSlug") {
        None => role_href_branch(href).is_none(),
        Some(RoleVal::Nil) => role_href_branch(href).is_none(),
        Some(RoleVal::Text(slug)) if !slug.is_empty() => {
            role_href_branch(href).as_deref() == Some(slug.as_str())
        }
        Some(_) => false,
    }
}

pub(super) fn parse_role_list(body: &str, company: &str) -> Result<RoleList, RoleError> {
    let data = role_data(body)?;
    let mut options = Vec::new();
    if let Some(RoleVal::List(rows)) = role_get(&data, "options") {
        for row in rows {
            let id = role_text(row, "id");
            if id.is_empty() {
                continue;
            }
            let href = role_text(row, "href");
            if !role_option_company_ok(row, company) || !role_option_branch_ok(row, &href) {
                continue;
            }
            options.push(RoleOption {
                id,
                version: role_num(row, "version"),
                label: role_text(row, "label"),
                href,
            });
        }
    }
    let options = role_stamp_options(options);
    let valid = matches!(role_get(&data, "valid"), Some(RoleVal::Flag(true)));
    let list_company = role_text(&data, "companyId");
    let selected_version = role_num(&data, "assignmentVersion");
    let mut selected = match role_get(&data, "assignmentId") {
        Some(RoleVal::Text(value)) => Some(value.clone()),
        _ => None,
    };
    if selected.is_some() {
        let kept = valid
            && list_company == company
            && role_entry_company_ok(&list_company)
            && options.iter().any(|option| {
                selected.as_deref() == Some(option.id.as_str())
                    && option.version == selected_version
                    && role_option_ok(option)
            });
        if !kept {
            selected = None;
        }
    }
    Ok(RoleList {
        options,
        revision: role_num(&data, "revision"),
        selected,
        valid,
        company: list_company,
    })
}

pub(super) fn parse_role_selected(
    body: &str,
    expected: &str,
    company: &str,
) -> Result<RoleSelected, RoleError> {
    let data = role_data(body)?;
    let id = role_text(&data, "assignmentId");
    if id != expected || id.is_empty() {
        return Err(RoleError::Malformed(
            "selected assignment mismatch".into(),
        ));
    }
    if !role_entry_company_ok(company) || role_text(&data, "companyId") != company {
        return Err(RoleError::Malformed("selected company mismatch".into()));
    }
    if !matches!(
        role_get(&data, "appliesToWorkspace"),
        Some(RoleVal::Flag(true))
    ) {
        return Err(RoleError::Malformed(
            "selected role does not apply".into(),
        ));
    }
    let href = role_text(&data, "href");
    if !crate::safe_nav_href(&href) || role_href_denied(&href) {
        return Err(RoleError::Malformed("selected href is unsafe".into()));
    }
    if role_get(&data, "branchSlug").is_some() && !role_option_branch_ok(&data, &href) {
        return Err(RoleError::Malformed("selected branch mismatch".into()));
    }
    Ok(RoleSelected {
        id,
        revision: role_num(&data, "revision"),
        href,
    })
}

pub(super) fn role_get<'a>(value: &'a RoleVal, key: &str) -> Option<&'a RoleVal> {
    match value {
        RoleVal::Map(entries) => entries
            .iter()
            .find(|(seen, _)| seen == key)
            .map(|(_, found)| found),
        _ => None,
    }
}

pub(super) fn role_text(value: &RoleVal, key: &str) -> String {
    match role_get(value, key) {
        Some(RoleVal::Text(text)) => text.clone(),
        _ => String::new(),
    }
}

pub(super) fn role_num(value: &RoleVal, key: &str) -> i64 {
    match role_get(value, key) {
        Some(RoleVal::Num(text)) => text.parse().unwrap_or(0),
        _ => 0,
    }
}

#[derive(Clone)]
pub(super) enum RoleVal {
    Text(String),
    Num(String),
    Flag(bool),
    Nil,
    List(Vec<RoleVal>),
    Map(Vec<(String, RoleVal)>),
}

pub(super) fn role_root(body: &str) -> Result<RoleVal, RoleError> {
    let mut parser = RoleParser {
        chars: body.chars().collect(),
        index: 0,
    };
    let value = parser.value(0)?;
    parser.ws();
    if parser.index != parser.chars.len() {
        return Err(RoleError::Malformed("trailing data".into()));
    }
    Ok(value)
}

pub(super) struct RoleParser {
    pub(super) chars: Vec<char>,
    pub(super) index: usize,
}

impl RoleParser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.index).copied()
    }

    fn next(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.index += 1;
        Some(ch)
    }

    fn ws(&mut self) {
        while matches!(self.peek(), Some(' ' | '\t' | '\n' | '\r')) {
            self.index += 1;
        }
    }

    fn expect(&mut self, want: char) -> Result<(), RoleError> {
        match self.next() {
            Some(ch) if ch == want => Ok(()),
            _ => Err(RoleError::Malformed("malformed role reply".into())),
        }
    }

    fn value(&mut self, depth: usize) -> Result<RoleVal, RoleError> {
        if depth > 64 {
            return Err(RoleError::Malformed("role reply too deep".into()));
        }
        self.ws();
        match self.peek() {
            Some('"') => Ok(RoleVal::Text(self.string()?)),
            Some('{') => self.map(depth),
            Some('[') => self.list(depth),
            Some(ch) if ch == '-' || ch.is_ascii_digit() => Ok(RoleVal::Num(self.number()?)),
            Some('t') => {
                self.literal("true")?;
                Ok(RoleVal::Flag(true))
            }
            Some('f') => {
                self.literal("false")?;
                Ok(RoleVal::Flag(false))
            }
            Some('n') => {
                self.literal("null")?;
                Ok(RoleVal::Nil)
            }
            _ => Err(RoleError::Malformed("malformed role reply".into())),
        }
    }

    fn map(&mut self, depth: usize) -> Result<RoleVal, RoleError> {
        self.expect('{')?;
        let mut entries = Vec::new();
        self.ws();
        if self.peek() == Some('}') {
            self.index += 1;
            return Ok(RoleVal::Map(entries));
        }
        loop {
            self.ws();
            let key = self.string()?;
            self.ws();
            self.expect(':')?;
            let found = self.value(depth + 1)?;
            entries.push((key, found));
            self.ws();
            match self.next() {
                Some(',') => continue,
                Some('}') => break,
                _ => return Err(RoleError::Malformed("malformed role reply".into())),
            }
        }
        Ok(RoleVal::Map(entries))
    }

    fn list(&mut self, depth: usize) -> Result<RoleVal, RoleError> {
        self.expect('[')?;
        let mut items = Vec::new();
        self.ws();
        if self.peek() == Some(']') {
            self.index += 1;
            return Ok(RoleVal::List(items));
        }
        loop {
            items.push(self.value(depth + 1)?);
            self.ws();
            match self.next() {
                Some(',') => continue,
                Some(']') => break,
                _ => return Err(RoleError::Malformed("malformed role reply".into())),
            }
        }
        Ok(RoleVal::List(items))
    }

    fn literal(&mut self, want: &str) -> Result<(), RoleError> {
        for ch in want.chars() {
            if self.next() != Some(ch) {
                return Err(RoleError::Malformed("malformed role reply".into()));
            }
        }
        Ok(())
    }

    fn number(&mut self) -> Result<String, RoleError> {
        let start = self.index;
        while matches!(self.peek(), Some(ch) if ch.is_ascii_digit() || matches!(ch, '-' | '+' | '.' | 'e' | 'E'))
        {
            self.index += 1;
        }
        if self.index == start {
            return Err(RoleError::Malformed("malformed role reply".into()));
        }
        Ok(self.chars[start..self.index].iter().collect())
    }

    fn string(&mut self) -> Result<String, RoleError> {
        self.expect('"')?;
        let mut out = String::new();
        loop {
            match self.next() {
                None => return Err(RoleError::Malformed("malformed role reply".into())),
                Some('"') => break,
                Some('\\') => out.push(self.escape()?),
                Some(ch) if !ch.is_control() => out.push(ch),
                Some(_) => return Err(RoleError::Malformed("malformed role reply".into())),
            }
        }
        Ok(out)
    }

    fn escape(&mut self) -> Result<char, RoleError> {
        match self.next() {
            Some('"') => Ok('"'),
            Some('\\') => Ok('\\'),
            Some('/') => Ok('/'),
            Some('b') => Ok('\u{0008}'),
            Some('f') => Ok('\u{000c}'),
            Some('n') => Ok('\n'),
            Some('r') => Ok('\r'),
            Some('t') => Ok('\t'),
            Some('u') => self.unicode(),
            _ => Err(RoleError::Malformed("malformed role reply".into())),
        }
    }

    fn hex4(&mut self) -> Result<u32, RoleError> {
        let mut value = 0u32;
        for _ in 0..4 {
            let ch = self
                .next()
                .ok_or_else(|| RoleError::Malformed("malformed role reply".into()))?;
            value = value * 16
                + ch.to_digit(16)
                    .ok_or_else(|| RoleError::Malformed("malformed role reply".into()))?;
        }
        Ok(value)
    }

    fn unicode(&mut self) -> Result<char, RoleError> {
        let first = self.hex4()?;
        if (0xd800..0xdc00).contains(&first) {
            if self.next() == Some('\\') && self.peek() == Some('u') {
                self.index += 1;
                let second = self.hex4()?;
                if (0xdc00..0xe000).contains(&second) {
                    let combined = 0x10000 + ((first - 0xd800) << 10) + (second - 0xdc00);
                    return char::from_u32(combined)
                        .ok_or_else(|| RoleError::Malformed("malformed role reply".into()));
                }
                return Err(RoleError::Malformed("malformed role reply".into()));
            }
            return Err(RoleError::Malformed("malformed role reply".into()));
        }
        char::from_u32(first).ok_or_else(|| RoleError::Malformed("malformed role reply".into()))
    }
}

pub(super) fn choice_scope_key(row: &RoleVal) -> String {
    let scope = role_get(row, "scope");
    let part = |name: &str| -> String {
        scope
            .map(|value| role_text(value, name))
            .unwrap_or_default()
    };
    format!(
        "{}:{}:{}:{}",
        part("kind"),
        part("holdingSlug"),
        part("branchSlug"),
        part("departmentSlug")
    )
}

pub(super) fn parse_workspace_choices(data: &RoleVal) -> Vec<WorkspaceChoice> {
    let mut choices = Vec::new();
    if let Some(RoleVal::List(rows)) = role_get(data, "workspaces") {
        for row in rows {
            let key = role_text(row, "key");
            if key.is_empty() {
                continue;
            }
            choices.push(WorkspaceChoice {
                key,
                label: role_text(row, "label"),
                kind: role_text(row, "kind"),
                holding: role_text(row, "holding"),
                company: role_text(row, "company"),
                workspace: role_text(row, "workspace"),
                branch: match role_get(row, "branch") {
                    Some(RoleVal::Text(text)) => Some(text.clone()),
                    _ => None,
                },
                product: role_text(row, "productId"),
                company_id: role_text(row, "companyId"),
                target: role_text(row, "target"),
                scope: choice_scope_key(row),
            });
        }
    }
    choices
}

pub(super) fn parse_choice_preview(data: &RoleVal) -> ChoicePreview {
    let mut roles = Vec::new();
    if let Some(RoleVal::List(rows)) = role_get(data, "roles") {
        for row in rows {
            let id = role_text(row, "id");
            if id.is_empty() {
                continue;
            }
            let version = match role_get(row, "version") {
                Some(RoleVal::Num(text)) => text.clone(),
                Some(RoleVal::Text(text)) => text.clone(),
                _ => String::new(),
            };
            roles.push(ChoicePreviewRole {
                id,
                label: role_text(row, "label"),
                version,
                selected: matches!(role_get(row, "selected"), Some(RoleVal::Flag(true))),
            });
        }
    }
    ChoicePreview {
        roles,
        revision: role_num(data, "revision"),
    }
}

pub(super) fn workspace_choice_direct_open(
    choices: &[WorkspaceChoice],
    launcher_open: bool,
) -> Option<String> {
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
    if choice.target.is_empty() || choice.company_id.is_empty() {
        return None;
    }
    Some(role_launch_path(&choice.company_id, &choice.target))
}

pub(super) fn choice_launch_path(choice: &WorkspaceChoice) -> String {
    role_launch_path(&choice.company_id, &choice.target)
}

pub(super) fn choice_go(choice: &WorkspaceChoice) -> bool {
    role_go(&choice_launch_path(choice))
}

pub(super) fn role_list_candidate<'a>(list: &'a RoleList, company: &str) -> Option<&'a RoleOption> {
    if role_options_revoked(list, company) {
        return None;
    }
    let selected = list.selected.as_deref()?;
    list.options
        .iter()
        .find(|option| option.id == selected && role_option_ok(option))
}

pub(super) fn role_activation_error(error: &RoleError) -> String {
    match error {
        RoleError::Conflict(_) => ROLE_CHANGED_TEXT.to_owned(),
        RoleError::Unauthenticated(_) => SIGN_IN_TEXT.to_owned(),
        _ => ROLE_FAIL_TEXT.to_owned(),
    }
}

pub(super) fn activate_choice_company(role: &RoleWrap, company: &str) -> Result<(), String> {
    if !role_entry_company_ok(company) {
        return Err(ROLE_FAIL_TEXT.to_owned());
    }
    let list = role
        .0
        .list_for(company)
        .map_err(|error| role_activation_error(&error))?;
    let Some(candidate) = role_list_candidate(&list, company).cloned() else {
        return Err(ROLE_CHANGED_TEXT.to_owned());
    };
    let selected = role
        .0
        .select_for(company, &candidate.id, candidate.version, list.revision)
        .map_err(|error| role_activation_error(&error))?;
    (selected.id == candidate.id)
        .then_some(())
        .ok_or_else(|| ROLE_CHANGED_TEXT.to_owned())
}

pub(super) fn activate_preview_role(
    role: &RoleWrap,
    company: &str,
    revision: i64,
    pick: &ChoicePreviewRole,
) -> Result<(), String> {
    if !role_entry_company_ok(company) {
        return Err(ROLE_FAIL_TEXT.to_owned());
    }
    let Ok(version) = pick.version.parse::<i64>() else {
        return Err(ROLE_FAIL_TEXT.to_owned());
    };
    if version <= 0 || revision < 0 {
        return Err(ROLE_FAIL_TEXT.to_owned());
    }
    let selected = role
        .0
        .select_for(company, &pick.id, version, revision)
        .map_err(|error| role_activation_error(&error))?;
    (selected.id == pick.id)
        .then_some(())
        .ok_or_else(|| ROLE_CHANGED_TEXT.to_owned())
}

#[cfg(any(target_arch = "wasm32", test))]
pub(super) fn choice_launcher_open_from_search(search: &str) -> bool {
    for pair in search.trim_start_matches('?').split('&') {
        if let Some(value) = pair.strip_prefix("launcher=") {
            return choice_decode_part(value) == "open";
        }
    }
    false
}

#[cfg(any(target_arch = "wasm32", test))]
pub(super) fn choice_decode_part(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let (Some(high), Some(low)) =
                (choice_hex_value(bytes[index + 1]), choice_hex_value(bytes[index + 2]))
        {
            out.push(high * 16 + low);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(any(target_arch = "wasm32", test))]
pub(super) fn choice_hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

pub(super) fn choice_launcher_open() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        let search = web_sys::window()
            .and_then(|window| window.location().search().ok())
            .unwrap_or_default();
        let path = web_sys::window()
            .and_then(|window| window.location().pathname().ok())
            .unwrap_or_default();
        choice_launcher_open_from_search(&search) || path == "/applications"
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let args: Vec<String> = std::env::args_os()
            .skip(1)
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        choice_launcher_open_from_args(&args)
    }
}

#[cfg(any(not(target_arch = "wasm32"), test))]
pub(super) fn choice_launcher_open_from_args(args: &[String]) -> bool {
    let mut index = 0;
    while index < args.len() {
        if args[index] == "--launcher=open" {
            return true;
        }
        if args[index] == "--launcher" && args.get(index + 1).is_some_and(|value| value == "open") {
            return true;
        }
        index += 1;
    }
    false
}
