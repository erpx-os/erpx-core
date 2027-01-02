use std::collections::HashSet;
use std::fmt;
use std::sync::Arc;

use erpx_client::wire::{error_code, error_message, escape};
use erpx_client::Transport;
use serde_json::{Value, json};

pub const CHANGED: &str =
    "Your access or selected role changed. Review the current choices and choose again.";
pub const NO_ROLE: &str =
    "No current role and package can open this page. Return to Apps to choose a workspace.";
pub const FAIL: &str = "Could not select the work role. Try again.";
pub const NOTICE: &str = "access-changed";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleOption {
    pub id: String,
    pub version: i64,
    pub label: String,
    pub href: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleList {
    pub options: Vec<RoleOption>,
    pub revision: i64,
    pub selected: Option<String>,
    pub selected_version: i64,
    pub valid: bool,
    pub company: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selected {
    pub id: String,
    pub revision: i64,
    pub href: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoleEntry {
    pub company: String,
    pub next: String,
    pub changed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoleError {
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

impl fmt::Display for RoleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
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

pub trait RolePort: Send + Sync {
    fn list(&self) -> Result<RoleList, RoleError>;
    fn select(&self, id: &str, version: i64, revision: i64) -> Result<Selected, RoleError>;
}

#[derive(Clone)]
pub struct RoleWrap(pub Arc<dyn RolePort>);

impl PartialEq for RoleWrap {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

pub struct HttpRolePort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    company: String,
    transport: T,
}

impl<T: Transport> HttpRolePort<T> {
    pub fn new(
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
            escape(&self.slug)
        )
    }

    fn send_headers(&self, mutation: bool) -> Vec<(String, String)> {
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
        if !self.company.is_empty() {
            out.push((
                "x-erpx-context-company".to_owned(),
                self.company.clone(),
            ));
            out.push((
                "x-erpx-requested-company".to_owned(),
                self.company.clone(),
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

impl<T: Transport + Send + Sync> RolePort for HttpRolePort<T> {
    fn list(&self) -> Result<RoleList, RoleError> {
        if !slug_ok(&self.slug) {
            return Err(RoleError::Malformed("holding slug is required".into()));
        }
        if !company_ok(&self.company) {
            return Err(RoleError::Malformed("company is required".into()));
        }
        let reply = self
            .transport
            .get(&self.url(), &self.send_headers(false))
            .map_err(RoleError::Transport)?;
        if !(200..300).contains(&reply.status) {
            return Err(fail(reply.status, &reply.body));
        }
        parse_list(&reply.body, &self.company)
    }

    fn select(&self, id: &str, version: i64, revision: i64) -> Result<Selected, RoleError> {
        if !slug_ok(&self.slug) {
            return Err(RoleError::Malformed("holding slug is required".into()));
        }
        if !company_ok(&self.company) {
            return Err(RoleError::Malformed("company is required".into()));
        }
        if !id_ok(id) || version <= 0 || revision < 0 {
            return Err(RoleError::Malformed(
                "assignment selection is malformed".into(),
            ));
        }
        let body = json!({
            "assignmentId": id,
            "assignmentVersion": version,
            "revision": revision,
        })
        .to_string();
        let reply = self
            .transport
            .post(&self.url(), &self.send_headers(true), &body)
            .map_err(RoleError::Transport)?;
        if !(200..300).contains(&reply.status) {
            return Err(fail(reply.status, &reply.body));
        }
        parse_selected(&reply.body, id, &self.company)
    }
}

fn origin_of(base: &str) -> Option<String> {
    let (scheme, rest) = base.split_once("://")?;
    let mut chars = scheme.chars();
    if !chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        || !scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    Some(format!("{scheme}://{authority}"))
}

fn message_of(body: &str) -> String {
    error_message(body).unwrap_or_else(|| FAIL.to_owned())
}

fn fail(status: u16, body: &str) -> RoleError {
    let code = error_code(body).unwrap_or_default();
    let message = message_of(body);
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

fn data_of(body: &str) -> Result<Value, RoleError> {
    let root: Value =
        serde_json::from_str(body).map_err(|e| RoleError::Malformed(e.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| RoleError::Malformed("missing data".into()))
}

fn text_of(row: &Value, key: &str) -> String {
    row.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn stamp_options(options: Vec<RoleOption>) -> Vec<RoleOption> {
    let mut kept: Vec<RoleOption> = Vec::new();
    let mut conflict: HashSet<(String, i64)> = HashSet::new();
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
            Some(_) => {
                conflict.insert(stamp);
            }
            None => kept.push(option),
        }
    }
    kept.retain(|row| !conflict.contains(&(row.id.clone(), row.version)));
    kept
}

fn href_branch(href: &str) -> Option<String> {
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

fn branch_matches(href: &str, want: Option<&str>) -> bool {
    match href_branch(href) {
        None => true,
        Some(segment) if segment.is_empty() => false,
        Some(segment) => want == Some(segment.as_str()),
    }
}

fn option_company_ok(row: &Value, company: &str) -> bool {
    match row.get("companyId") {
        None => true,
        Some(Value::String(value)) => value == company,
        Some(_) => false,
    }
}

fn option_branch_ok(row: &Value, href: &str) -> bool {
    match row.get("branchSlug") {
        None => href_branch(href).is_none(),
        Some(Value::Null) => href_branch(href).is_none(),
        Some(Value::String(slug)) if !slug.is_empty() => {
            href_branch(href).as_deref() == Some(slug.as_str())
        }
        Some(_) => false,
    }
}

fn parse_list(body: &str, company: &str) -> Result<RoleList, RoleError> {
    let data = data_of(body)?;
    let mut options = Vec::new();
    if let Some(rows) = data.get("options").and_then(Value::as_array) {
        for row in rows {
            let id = text_of(row, "id");
            if id.is_empty() {
                continue;
            }
            let href = text_of(row, "href");
            if !option_company_ok(row, company) || !option_branch_ok(row, &href) {
                continue;
            }
            options.push(RoleOption {
                id,
                version: row.get("version").and_then(Value::as_i64).unwrap_or(0),
                label: text_of(row, "label"),
                href,
            });
        }
    }
    let options = stamp_options(options);
    let mut list = RoleList {
        options,
        revision: data.get("revision").and_then(Value::as_i64).unwrap_or(0),
        selected: data
            .get("assignmentId")
            .and_then(Value::as_str)
            .map(str::to_owned),
        selected_version: data
            .get("assignmentVersion")
            .and_then(Value::as_i64)
            .unwrap_or(0),
        valid: data.get("valid").and_then(Value::as_bool).unwrap_or(false),
        company: text_of(&data, "companyId"),
    };
    if list.selected.is_some() {
        let kept = list.valid
            && list.company == company
            && company_ok(&list.company)
            && list.options.iter().any(|option| {
                Some(option.id.as_str()) == list.selected.as_deref()
                    && option.version == list.selected_version
                    && option_ok(option)
            });
        if !kept {
            list.selected = None;
            list.selected_version = 0;
        }
    }
    Ok(list)
}

fn parse_selected(body: &str, expected: &str, company: &str) -> Result<Selected, RoleError> {
    let data = data_of(body)?;
    let id = text_of(&data, "assignmentId");
    if id != expected || !id_ok(&id) {
        return Err(RoleError::Malformed(
            "selected assignment mismatch".into(),
        ));
    }
    if !company_ok(company) || text_of(&data, "companyId") != company {
        return Err(RoleError::Malformed("selected company mismatch".into()));
    }
    if data.get("appliesToWorkspace") != Some(&Value::Bool(true)) {
        return Err(RoleError::Malformed(
            "selected role does not apply".into(),
        ));
    }
    let href = text_of(&data, "href");
    if !erpx_ui::safe_nav_href(&href) || param_denied(&href) {
        return Err(RoleError::Malformed("selected href is unsafe".into()));
    }
    if data.get("branchSlug").is_some() && !option_branch_ok(&data, &href) {
        return Err(RoleError::Malformed("selected branch mismatch".into()));
    }
    Ok(Selected {
        id,
        revision: data.get("revision").and_then(Value::as_i64).unwrap_or(0),
        href,
    })
}

fn pct_decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' => {
                let hex = |b: u8| -> Option<u8> {
                    match b {
                        b'0'..=b'9' => Some(b - b'0'),
                        b'a'..=b'f' => Some(b - b'a' + 10),
                        b'A'..=b'F' => Some(b - b'A' + 10),
                        _ => None,
                    }
                };
                if i + 2 >= bytes.len() {
                    return None;
                }
                out.push(hex(bytes[i + 1])? * 16 + hex(bytes[i + 2])?);
                i += 3;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

fn fully_decoded(value: &str) -> Option<String> {
    let mut current = value.to_owned();
    for _ in 0..8 {
        let decoded = pct_decode(&current)?;
        if decoded == current {
            return Some(decoded);
        }
        current = decoded;
    }
    None
}

fn stripped(path: &str) -> &str {
    for base in ["/dom", "/blitz"] {
        if let Some(rest) = path.strip_prefix(base) {
            if rest.starts_with('/') {
                return rest;
            }
        }
    }
    path
}

fn launch_slug(next: &str) -> Option<String> {
    let path = next.split(['?', '#']).next().unwrap_or(next);
    let path = stripped(path);
    let mut segments = path.split('/');
    if segments.next() != Some("") || segments.next() != Some("holdings") {
        return None;
    }
    pct_decode(segments.next()?)
}

fn slug_ok(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
        && !matches!(slug, "." | ".." | "launch" | "choose-work-role")
        && slug
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

fn company_ok(company: &str) -> bool {
    !company.is_empty()
        && company.len() <= 128
        && company.trim() == company
        && !company.chars().any(|ch| ch.is_control() || ch.is_whitespace())
}

fn id_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id.trim() == id
        && !id.chars()
            .any(|ch| ch.is_control() || ch.is_whitespace() || matches!(ch, '/' | '\\'))
}

fn param_key(pair: &str) -> String {
    let key = pair.split('=').next().unwrap_or(pair);
    let decoded = pct_decode(key).unwrap_or_else(|| key.to_owned());
    decoded
        .replace('+', " ")
        .trim()
        .trim_start_matches('?')
        .trim()
        .to_ascii_lowercase()
}

fn denied_in(part: &str) -> bool {
    let mut current = part.to_owned();
    for _ in 0..4 {
        if current
            .split(['&', ';', '?', '#'])
            .filter(|pair| !pair.is_empty())
            .any(|pair| {
                matches!(
                    param_key(pair).as_str(),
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

fn param_denied(value: &str) -> bool {
    denied_in(value)
}

fn loop_path(value: &str) -> bool {
    let path = value.split(['?', '#']).next().unwrap_or(value);
    path.split('/').any(|segment| {
        fully_decoded(segment).is_none_or(|decoded| {
            decoded == "launch" || decoded == "choose-work-role"
        })
    })
}

fn scope_ok(next: &str) -> bool {
    let path = next.split(['?', '#']).next().unwrap_or(next);
    let path = stripped(path);
    let mut segments = path.split('/');
    if segments.next() != Some("") || segments.next() != Some("holdings") {
        return false;
    }
    if segments.next().is_none_or(|slug| slug.is_empty()) {
        return false;
    }
    let Some(rest) = segments.map(pct_decode).collect::<Option<Vec<String>>>() else {
        return false;
    };
    if rest
        .iter()
        .any(|segment| segment.contains('/') || segment.contains('\\'))
    {
        return false;
    }
    let slug_of = |index: usize| {
        rest.get(index)
            .is_some_and(|segment| !segment.is_empty() && segment.len() <= 128)
    };
    match rest.first().map(String::as_str) {
        Some("branches") => {
            slug_of(1)
                && (rest.get(2).map(String::as_str) != Some("departments") || slug_of(3))
        }
        Some("departments") => slug_of(1),
        _ => true,
    }
}

fn target_ok(value: &str) -> bool {
    if value.is_empty()
        || value.len() > 2000
        || !value.starts_with('/')
        || value.starts_with("//")
    {
        return false;
    }
    if value.bytes().any(|b| b <= 0x20 || b == 0x7f) {
        return false;
    }
    let Some(decoded) = pct_decode(value) else {
        return false;
    };
    if decoded.starts_with("//")
        || decoded
            .bytes()
            .any(|b| b == b'\\' || b < 0x20 || b == 0x7f)
    {
        return false;
    }
    let path = value.split(['?', '#']).next().unwrap_or(value);
    let path = stripped(path);
    if path.contains('\\') {
        return false;
    }
    let bytes = path.as_bytes();
    let mut i = 0;
    while i + 2 < bytes.len() {
        if bytes[i] == b'%' {
            let hi = bytes[i + 1].to_ascii_lowercase();
            let lo = bytes[i + 2].to_ascii_lowercase();
            if (hi == b'2' && lo == b'f')
                || (hi == b'5' && lo == b'c')
                || ((hi == b'0' || hi == b'1') && bytes[i + 2].is_ascii_hexdigit())
            {
                return false;
            }
        }
        i += 1;
    }
    for segment in path.split('/') {
        let Some(decoded) = fully_decoded(segment) else {
            return false;
        };
        if decoded == "." || decoded == ".." || decoded.bytes().any(|byte| {
            matches!(byte, b'/' | b'\\' | b'?' | b'#') || byte < 0x20 || byte == 0x7f
        }) {
            return false;
        }
    }
    let mut segments = path.split('/');
    if segments.next() != Some("") || segments.next() != Some("holdings") {
        return false;
    }
    segments.next().is_some_and(|slug| !slug.is_empty())
}

fn next_pairs(value: &str) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    let mut parts: Vec<&str> = Vec::new();
    if let Some((_, query)) = value.split_once('?') {
        parts.push(query);
    }
    if let Some((_, fragment)) = value.split_once('#') {
        parts.push(fragment.split_once('?').map_or(fragment, |(_, query)| query));
    }
    for part in parts {
        let part = part.split('#').next().unwrap_or(part);
        for pair in part.split(['&', ';']).filter(|pair| !pair.is_empty()) {
            let value = pair.split_once('=').map_or("", |(_, value)| value);
            pairs.push((param_key(pair), pct_decode(value).unwrap_or_default()));
        }
    }
    pairs
}

fn next_ok(value: &str, depth: usize) -> bool {
    if !erpx_ui::valid_return_path(value)
        || !target_ok(value)
        || !scope_ok(value)
        || loop_path(value)
        || param_denied(value)
    {
        return false;
    }
    let pairs = next_pairs(value);
    if depth == 0 {
        return pairs.iter().all(|(key, _)| key != "next");
    }
    pairs
        .iter()
        .filter(|(key, _)| key == "next")
        .all(|(_, inner)| next_ok(inner, depth - 1))
}

fn nested_home_ok(home: &str, value: &str, depth: usize) -> bool {
    let pairs = next_pairs(value);
    if depth == 0 {
        return pairs.iter().all(|(key, _)| key != "next");
    }
    pairs
        .iter()
        .filter(|(key, _)| key == "next")
        .all(|(_, inner)| home_covers(home, inner) && nested_home_ok(home, inner, depth - 1))
}

fn seg_ok(segment: &str) -> bool {
    !segment.is_empty()
        && segment.len() <= 128
        && segment != "."
        && segment != ".."
        && !segment
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '/' | '\\' | '?' | '#'))
}

fn wrapper_next(value: &str) -> Option<String> {
    let path = value.split(['?', '#']).next().unwrap_or(value);
    let segments: Option<Vec<String>> = path.split('/').map(fully_decoded).collect();
    let segments = segments?;
    let scoped = match segments.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["", "launch"] | ["", "choose-work-role"] => true,
        ["", "holdings", slug, "launch"] | ["", "holdings", slug, "choose-work-role"] => {
            slug_ok(slug)
        }
        ["", "holdings", slug, "branches", branch, "launch"] => {
            slug_ok(slug) && seg_ok(branch)
        }
        ["", "holdings", slug, "departments", dept, "launch"] => slug_ok(slug) && seg_ok(dept),
        ["", "holdings", slug, "branches", branch, "departments", dept, "launch"] => {
            slug_ok(slug) && seg_ok(branch) && seg_ok(dept)
        }
        ["", "dom", "launch"] | ["", "dom", "choose-work-role"] => true,
        ["", "dom", "holdings", slug, "launch"] | ["", "dom", "holdings", slug, "choose-work-role"] => {
            slug_ok(slug)
        }
        ["", "dom", "holdings", slug, "branches", branch, "launch"] => {
            slug_ok(slug) && seg_ok(branch)
        }
        ["", "dom", "holdings", slug, "departments", dept, "launch"] => {
            slug_ok(slug) && seg_ok(dept)
        }
        ["", "dom", "holdings", slug, "branches", branch, "departments", dept, "launch"] => {
            slug_ok(slug) && seg_ok(branch) && seg_ok(dept)
        }
        ["", "blitz", "launch"] | ["", "blitz", "choose-work-role"] => true,
        ["", "blitz", "holdings", slug, "launch"]
        | ["", "blitz", "holdings", slug, "choose-work-role"] => slug_ok(slug),
        ["", "blitz", "holdings", slug, "branches", branch, "launch"] => {
            slug_ok(slug) && seg_ok(branch)
        }
        ["", "blitz", "holdings", slug, "departments", dept, "launch"] => {
            slug_ok(slug) && seg_ok(dept)
        }
        ["", "blitz", "holdings", slug, "branches", branch, "departments", dept, "launch"] => {
            slug_ok(slug) && seg_ok(branch) && seg_ok(dept)
        }
        _ => false,
    };
    if !scoped {
        return None;
    }
    let mut company: Option<String> = None;
    let mut inner: Option<String> = None;
    for (key, pair_value) in next_pairs(value) {
        match key.as_str() {
            "companyid" => {
                if company.is_some() {
                    return None;
                }
                company = Some(pair_value);
            }
            "next" => {
                if inner.is_some() {
                    return None;
                }
                inner = Some(pair_value);
            }
            _ => {}
        }
    }
    if !company_ok(company.as_deref()?) {
        return None;
    }
    inner
}

fn unwrapped(next: &str, depth: usize) -> Option<String> {
    if next_ok(next, 4) {
        return Some(next.to_owned());
    }
    if depth == 0 {
        return None;
    }
    unwrapped(&wrapper_next(next)?, depth - 1)
}

fn canonical_next(value: &str) -> Option<String> {
    let end = value.find(['?', '#']).unwrap_or(value.len());
    let (path, suffix) = value.split_at(end);
    let path = stripped(path);
    if !renderer_pre(path).0.is_empty() {
        return None;
    }
    Some(format!("{path}{suffix}"))
}

fn safe_next(next: &str) -> Option<String> {
    if let Some(value) = unwrapped(next, 4) {
        return Some(value);
    }
    let slug = launch_slug(next)?;
    if !slug_ok(&slug) {
        return None;
    }
    Some(format!("/holdings/{slug}/home"))
}

pub fn launch_path(company: &str, next: &str) -> String {
    if !company_ok(company) {
        return "/".to_owned();
    }
    let next = safe_next(next)
        .and_then(|value| canonical_next(&value))
        .unwrap_or_else(|| "/".to_owned());
    format!(
        "/launch?companyId={}&next={}",
        escape(company),
        escape(&next)
    )
}

fn renderer_pre(path: &str) -> (&'static str, &str) {
    for pre in ["/blitz", "/dom"] {
        if let Some(rest) = path.strip_prefix(pre) {
            if rest.is_empty() || rest.starts_with('/') {
                return (pre, rest);
            }
        }
    }
    ("", path)
}

fn home_covers(home: &str, want: &str) -> bool {
    let home_raw = home.split(['?', '#']).next().unwrap_or(home);
    let want_raw = want.split(['?', '#']).next().unwrap_or(want);
    let (home_pre, home_path) = renderer_pre(home_raw);
    let (want_pre, want_path) = renderer_pre(want_raw);
    if home_pre != want_pre && !home_pre.is_empty() && !want_pre.is_empty() {
        return false;
    }
    if !renderer_pre(home_path).0.is_empty() || !renderer_pre(want_path).0.is_empty() {
        return false;
    }
    let mut segments: Vec<&str> = home_path.split('/').collect();
    if segments.last() == Some(&"home") {
        segments.pop();
    }
    let scope = segments.join("/");
    !scope.starts_with("//")
        && !scope.is_empty()
        && (want_path == home_path || want_path.starts_with(&format!("{scope}/")))
}

pub fn landing_path(company: &str, next: &str, href: &str) -> String {
    if !company_ok(company) {
        return "/".to_owned();
    }
    let Some(home) = safe_next(href) else {
        return launch_path(company, href);
    };
    match safe_next(next) {
        Some(want) if home_covers(&home, &want) && nested_home_ok(&home, &want, 4) => {
            launch_path(company, &want)
        }
        _ => launch_path(company, &home),
    }
}

pub fn reentry_path(company: &str, next: &str) -> Option<String> {
    if !company_ok(company) {
        return None;
    }
    let next = safe_next(next)?;
    Some(format!(
        "/choose-work-role?companyId={}&next={}&notice={NOTICE}",
        escape(company),
        escape(&next)
    ))
}

pub fn role_query(raw: &str) -> Option<RoleEntry> {
    let query = raw.split_once('?').map(|(_, query)| query).unwrap_or(raw);
    let query = query.split('#').next().unwrap_or(query);
    let mut company: Option<String> = None;
    let mut next: Option<String> = None;
    let mut notice: Option<String> = None;
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let key = pct_decode(key)?;
        let value = pct_decode(value)?;
        match key.as_str() {
            "companyId" if company.is_none() => company = Some(value),
            "next" if next.is_none() => next = Some(value),
            "notice" if notice.is_none() => notice = Some(value),
            _ => {}
        }
    }
    let company = company?;
    if !company_ok(&company) {
        return None;
    }
    let next = safe_next(&next?)?;
    Some(RoleEntry {
        company,
        next,
        changed: notice.as_deref() == Some(NOTICE),
    })
}

pub fn option_ok(option: &RoleOption) -> bool {
    option.version > 0
        && !option.id.trim().is_empty()
        && option.id.chars().count() <= erpx_ui::MAX_NAV_TEXT
        && !option.label.trim().is_empty()
        && option.label.chars().count() <= erpx_ui::MAX_NAV_TEXT
        && erpx_ui::safe_nav_href(&option.href)
        && !param_denied(&option.href)
}

pub fn roles_revoked(list: &RoleList, company: &str) -> bool {
    !list.valid
        || !company_ok(&list.company)
        || !company_ok(company)
        || list.company != company
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FirstUseFail {
    Auth,
    Other,
}

pub fn first_use_companies(body: &str) -> Result<Vec<String>, FirstUseFail> {
    let root: Value = serde_json::from_str(body).map_err(|_| FirstUseFail::Other)?;
    let rows = root
        .get("data")
        .and_then(|data| data.get("companies"))
        .and_then(|companies| companies.as_array())
        .ok_or(FirstUseFail::Other)?;
    let mut out = Vec::new();
    for row in rows {
        let id = row
            .get("id")
            .and_then(|value| value.as_str())
            .ok_or(FirstUseFail::Other)?;
        if !company_ok(id) {
            return Err(FirstUseFail::Other);
        }
        if !out.iter().any(|held: &String| held == id) {
            out.push(id.to_owned());
        }
    }
    Ok(out)
}

pub fn first_use_company(
    companies: &[String],
    hint: Option<&str>,
    explicit: bool,
) -> Option<String> {
    if explicit {
        let hint = hint.filter(|hint| company_ok(hint))?;
        return companies
            .iter()
            .any(|company| company == hint)
            .then(|| hint.to_owned());
    }
    if let Some(hint) = hint.filter(|hint| company_ok(hint)) {
        if companies.iter().any(|company| company == hint) {
            return Some(hint.to_owned());
        }
    }
    (companies.len() == 1).then(|| companies[0].clone())
}

pub fn first_use_company_remote<T: Transport>(
    transport: &T,
    base: &str,
    slug: &str,
    headers: &[(String, String)],
    hint: Option<&str>,
    explicit: bool,
) -> Result<Option<String>, FirstUseFail> {
    let mut send: Vec<(String, String)> = headers
        .iter()
        .filter(|(name, _)| {
            let name = name.to_ascii_lowercase();
            !name.starts_with("x-erpx-context-")
                && name != "x-erpx-requested-company"
                && name != "content-type"
                && name != "accept"
                && name != "origin"
        })
        .cloned()
        .collect();
    send.push(("accept".to_owned(), "application/json".to_owned()));
    let url = format!(
        "{}/api/v1/holdings/{}/field-service/work-roles/companies",
        base.trim_end_matches('/'),
        escape(slug)
    );
    match transport.get(&url, &send) {
        Ok(reply) if reply.status == 401 || reply.status == 403 => Err(FirstUseFail::Auth),
        Ok(reply) if (200..300).contains(&reply.status) => {
            first_use_companies(&reply.body).map(|list| first_use_company(&list, hint, explicit))
        }
        _ => Err(FirstUseFail::Other),
    }
}

pub fn first_use_unselected(list: &RoleList, company: &str) -> bool {
    !list.valid
        && list.selected.is_none()
        && list.selected_version == 0
        && list.revision == 0
        && company_scope_ok(list, company)
        && !visible_options(list, company).is_empty()
}

fn company_scope_ok(list: &RoleList, company: &str) -> bool {
    company_ok(&list.company) && company_ok(company) && list.company == company
}

fn scoped_options(
    list: &RoleList,
    company: &str,
    branch: Option<Option<&str>>,
) -> Vec<RoleOption> {
    if !company_scope_ok(list, company) {
        return Vec::new();
    }
    stamp_options(list.options.clone())
        .into_iter()
        .filter(|option| option_ok(option))
        .filter(|option| match branch {
            None => true,
            Some(want) => branch_matches(&option.href, want),
        })
        .collect()
}

pub fn visible_options(list: &RoleList, company: &str) -> Vec<RoleOption> {
    scoped_options(list, company, None)
}

pub fn visible_options_in_scope(
    list: &RoleList,
    company: &str,
    branch: Option<&str>,
) -> Vec<RoleOption> {
    scoped_options(list, company, Some(branch))
}

fn pick_in(
    options: &[RoleOption],
    pick: Option<&RoleOption>,
) -> bool {
    let Some(pick) = pick else {
        return false;
    };
    options.iter().any(|option| option == pick)
}

pub fn pick_still_valid(
    list: &RoleList,
    company: &str,
    pick: Option<&RoleOption>,
) -> bool {
    pick_in(&visible_options(list, company), pick)
}

pub fn pick_still_valid_in_scope(
    list: &RoleList,
    company: &str,
    branch: Option<&str>,
    pick: Option<&RoleOption>,
) -> bool {
    pick_in(&visible_options_in_scope(list, company, branch), pick)
}

pub fn select_validated(
    port: &dyn RolePort,
    company: &str,
    pick: &RoleOption,
) -> Result<Selected, RoleError> {
    select_validated_in(port, company, None, pick)
}

fn select_validated_in(
    port: &dyn RolePort,
    company: &str,
    branch: Option<&str>,
    pick: &RoleOption,
) -> Result<Selected, RoleError> {
    let fresh = port.list()?;
    let still_valid = match branch {
        None => pick_still_valid(&fresh, company, Some(pick)),
        Some(want) => pick_still_valid_in_scope(&fresh, company, Some(want), Some(pick)),
    };
    if !still_valid {
        return Err(RoleError::Conflict(CHANGED.to_owned()));
    }
    let selected = port.select(&pick.id, pick.version, fresh.revision)?;
    if selected.id != pick.id {
        return Err(RoleError::Malformed(
            "selected assignment mismatch".into(),
        ));
    }
    if !erpx_ui::safe_nav_href(&selected.href) || param_denied(&selected.href) {
        return Err(RoleError::Malformed("selected href is unsafe".into()));
    }
    let after = port.list()?;
    let current = match branch {
        None => current_option(&after, company),
        Some(want) => current_option_in_scope(&after, company, Some(want)),
    };
    let Some(current) = current.filter(|current| current == pick) else {
        return Err(RoleError::Conflict(CHANGED.to_owned()));
    };
    if current.href != selected.href {
        return Err(RoleError::Malformed(
            "selected assignment mismatch".into(),
        ));
    }
    Ok(selected)
}

fn selector_storage_ready() -> Result<(), RoleError> {
    #[cfg(target_arch = "wasm32")]
    {
        let storage = web_sys::window()
            .and_then(|window| window.session_storage().ok().flatten())
            .ok_or_else(|| RoleError::Malformed("company storage is unavailable".into()))?;
        storage
            .get_item("erpx:standalone-company")
            .map_err(|_| RoleError::Malformed("company storage is unavailable".into()))?;
    }
    Ok(())
}

fn store_selector(company: &str) -> Result<(), RoleError> {
    #[cfg(target_arch = "wasm32")]
    {
        let storage = web_sys::window()
            .and_then(|window| window.session_storage().ok().flatten())
            .ok_or_else(|| RoleError::Malformed("company storage is unavailable".into()))?;
        storage
            .set_item("erpx:standalone-company", company)
            .map_err(|_| RoleError::Malformed("company storage failed".into()))?;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = company;
    }
    Ok(())
}

pub fn select_and_store_validated(
    port: &dyn RolePort,
    company: &str,
    pick: &RoleOption,
) -> Result<Selected, RoleError> {
    if !crate::select::valid_company_selector(company) {
        return Err(RoleError::Malformed("company selector is invalid".into()));
    }
    selector_storage_ready()?;
    let selected = select_validated(port, company, pick)?;
    store_selector(company)?;
    Ok(selected)
}

fn current_in(options: Vec<RoleOption>, list: &RoleList) -> Option<RoleOption> {
    let selected = list.selected.as_deref()?;
    options
        .into_iter()
        .find(|option| option.id == selected && option.version == list.selected_version)
}

pub fn current_option(list: &RoleList, company: &str) -> Option<RoleOption> {
    if roles_revoked(list, company) {
        return None;
    }
    current_in(visible_options(list, company), list)
}

pub fn current_option_in_scope(
    list: &RoleList,
    company: &str,
    branch: Option<&str>,
) -> Option<RoleOption> {
    if roles_revoked(list, company) {
        return None;
    }
    current_in(visible_options_in_scope(list, company, branch), list)
}

pub fn is_current(list: &RoleList, company: &str, option: &RoleOption) -> bool {
    current_option(list, company).as_ref() == Some(option)
}

pub fn selected_still_valid(list: &RoleList, company: &str) -> bool {
    current_option(list, company).is_some()
}

pub fn selected_still_valid_in_scope(
    list: &RoleList,
    company: &str,
    branch: Option<&str>,
) -> bool {
    current_option_in_scope(list, company, branch).is_some()
}

fn inner_ok(path: &str) -> bool {
    let pairs = next_pairs(path);
    let bound = pairs
        .iter()
        .any(|(key, value)| key == "companyid" && company_ok(value));
    let mut has_next = false;
    for (key, value) in &pairs {
        if key == "next" {
            has_next = true;
            if value != "/" && !next_ok(value, 4) {
                return false;
            }
        }
    }
    bound && has_next
}

fn go_target_ok(path: &str) -> bool {
    erpx_ui::valid_return_path(path)
        && (path == "/"
            || path.starts_with("/launch?") && inner_ok(path)
            || path.starts_with("/choose-work-role?") && inner_ok(path)
            || next_ok(path, 4))
}

pub fn go(path: &str) -> bool {
    if !go_target_ok(path) {
        return false;
    }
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
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{
        HttpRolePort, RoleError, RoleList, RoleOption, RolePort, Selected, current_option,
        current_option_in_scope, first_use_unselected, go, go_target_ok, home_covers, is_current,
        landing_path, launch_path,
        pick_still_valid, pick_still_valid_in_scope, reentry_path, role_query, roles_revoked,
        select_and_store_validated, select_validated, select_validated_in, selected_still_valid,
        selected_still_valid_in_scope, visible_options,
        visible_options_in_scope,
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

    fn port(fake: Fake) -> (HttpRolePort<Fake>, Arc<Mutex<Vec<Call>>>) {
        let calls = fake.calls.clone();
        (
            HttpRolePort::new(
                "https://acme.example.test",
                "acme",
                vec![("cookie".to_owned(), "session=1".to_owned())],
                "co-acme",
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

    #[test]
    fn list_reads_options_and_posts_nothing() {
        let (port, calls) = port(Fake::reply(
            200,
            r#"{"data":{"valid":true,"revision":7,"assignmentId":"as-1","assignmentVersion":2,"companyId":"co-acme","options":[{"id":"as-1","version":2,"label":"Manager","href":"/sales"},{"id":"as-2","version":1,"label":"Clerk","href":"/holdings/acme/home"}]}}"#,
        ));
        let list = port.list().expect("list");
        assert_eq!(list.revision, 7);
        assert_eq!(list.selected.as_deref(), Some("as-1"));
        assert_eq!(list.selected_version, 2);
        assert!(list.valid);
        assert_eq!(list.options.len(), 2);
        assert_eq!(list.options[0].id, "as-1");
        assert_eq!(list.options[0].version, 2);
        assert_eq!(list.options[1].label, "Clerk");
        let calls = calls.lock().expect("calls");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "https://acme.example.test/api/v1/holdings/acme/assignments/active"
        );
        assert_eq!(calls[0].3, None);
        assert_eq!(
            header(&calls[0].2, "x-erpx-context-company"),
            Some("co-acme")
        );
        assert_eq!(header(&calls[0].2, "origin"), None);
    }

    #[test]
    fn list_without_options_is_the_no_role_state() {
        let (port, _) = port(Fake::reply(
            200,
            r#"{"data":{"valid":false,"revision":0,"assignmentId":null,"companyId":"co-acme","options":[]}}"#,
        ));
        let list = port.list().expect("list");
        assert!(list.options.is_empty());
        assert_eq!(list.selected, None);
    }

    #[test]
    fn fresh_holding_owner_without_selection_is_selectable_but_not_current() {
        let (port, _) = port(Fake::reply(
            200,
            r#"{"data":{"valid":false,"revision":0,"assignmentId":null,"assignmentVersion":null,"companyId":"co-acme","userId":"u-1","options":[{"id":"as-owner","version":1,"role":"holding_owner","companyId":"co-acme","branchId":null,"modules":["customer_360.read"],"scopeKind":"holding","scopeNodeId":null,"label":"holding owner","validUntil":9999999999,"branchSlug":null,"departmentSlug":null,"href":"/holdings/acme/home"}]}}"#,
        ));
        let list = port.list().expect("list");
        let shown = visible_options(&list, "co-acme");
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].id, "as-owner");
        assert!(pick_still_valid(&list, "co-acme", Some(&shown[0])));
        assert_eq!(current_option(&list, "co-acme"), None);
        assert!(!selected_still_valid(&list, "co-acme"));
        assert!(roles_revoked(&list, "co-acme"));
        assert!(visible_options(&list, "co-other").is_empty());
    }

    #[test]
    fn select_posts_the_stamped_triple_with_company_headers() {
        let (port, calls) = port(Fake::reply(
            200,
            r#"{"data":{"assignmentId":"as-2","revision":8,"href":"/holdings/acme/home","companyId":"co-acme","userId":"u-1","appliesToWorkspace":true}}"#,
        ));
        let selected = port.select("as-2", 1, 7).expect("select");
        assert_eq!(selected.href, "/holdings/acme/home");
        assert_eq!(selected.revision, 8);
        let calls = calls.lock().expect("calls");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        let body: serde_json::Value =
            serde_json::from_str(calls[0].3.as_deref().expect("body")).expect("json");
        assert_eq!(body["assignmentId"], "as-2");
        assert_eq!(body["assignmentVersion"], 1);
        assert_eq!(body["revision"], 7);
        assert_eq!(
            header(&calls[0].2, "x-erpx-context-company"),
            Some("co-acme")
        );
        assert_eq!(
            header(&calls[0].2, "x-erpx-requested-company"),
            Some("co-acme")
        );
        assert_eq!(
            header(&calls[0].2, "content-type"),
            Some("application/json")
        );
        assert_eq!(
            header(&calls[0].2, "origin"),
            Some("https://acme.example.test")
        );
    }

    #[test]
    fn select_stale_triple_is_a_conflict_and_applies_nothing() {
        let (port, _) = port(Fake::reply(
            409,
            r#"{"error":{"code":"WORK_CONTEXT_CHANGED","message":"Your access or work role changed. Review and choose again."}}"#,
        ));
        assert!(matches!(port.select("as-2", 1, 3), Err(RoleError::Conflict(_))));
    }

    #[test]
    fn expired_session_is_unauthenticated_not_a_conflict() {
        let (port, _) = port(Fake::reply(
            401,
            r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in to continue."}}"#,
        ));
        assert!(matches!(
            port.list(),
            Err(RoleError::Unauthenticated(_))
        ));
    }

    #[test]
    fn selected_reads_the_dashboard_href() {
        let selected = Selected {
            id: "as-9".into(),
            revision: 4,
            href: "/branches/main/sales".into(),
        };
        assert_eq!(selected.href, "/branches/main/sales");
    }

    #[test]
    fn launch_path_keeps_local_next_and_rejects_open_redirects() {
        assert_eq!(
            launch_path("co-acme", "/holdings/acme/home"),
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome"
        );
        assert_eq!(
            launch_path("co-acme", "//evil.example/home"),
            "/launch?companyId=co-acme&next=%2F"
        );
        assert_eq!(
            launch_path("co-acme", "https://evil.example/home"),
            "/launch?companyId=co-acme&next=%2F"
        );
    }

    #[test]
    fn landing_path_keeps_permitted_next_and_falls_back_to_role_home() {
        let branch_home = "/holdings/acme/branches/bangkok/home";
        assert_eq!(
            landing_path(
                "co-acme",
                "/holdings/acme/branches/bangkok/departments/operations/home",
                branch_home
            ),
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fbangkok%2Fdepartments%2Foperations%2Fhome"
        );
        let branch_launch =
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fbangkok%2Fhome";
        for next in [
            "/holdings/acme/branches/new-york/home",
            "/holdings/acme/home",
            "/holdings/other/home",
            "https://evil.example/home",
            "/holdings/acme/branches/bangkok%2Fevil/home",
        ] {
            assert_eq!(landing_path("co-acme", next, branch_home), branch_launch, "{next}");
        }
        assert_eq!(
            landing_path("co-acme", "/holdings/acme/branches/bangkok/home?x=1", branch_home),
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fbangkok%2Fhome%3Fx%3D1"
        );
        assert_eq!(
            landing_path("co-acme", "/holdings/acme/branches/bangkok/home", "/holdings/acme/home"),
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fbangkok%2Fhome"
        );
        assert_eq!(
            landing_path("co-acme", "/holdings/acme/branches/bangkok/home", "/holdings/other/home"),
            "/launch?companyId=co-acme&next=%2Fholdings%2Fother%2Fhome"
        );
        assert_eq!(landing_path("", "/holdings/acme/home", branch_home), "/");
        assert_eq!(landing_path("co-acme", "/holdings/acme/home", "not-a-path"), "/launch?companyId=co-acme&next=%2F");
    }

    #[test]
    fn landing_path_equates_unprefixed_home_with_supported_renderer_next() {
        let home = "/holdings/acme/branches/bangkok/home";
        let deep = "/holdings/acme/branches/bangkok/departments/ops/home";
        for (held, want) in [
            (home, deep),
            (home, "/blitz/holdings/acme/branches/bangkok/departments/ops/home"),
            (home, "/dom/holdings/acme/branches/bangkok/departments/ops/home"),
            (home, "/blitz/holdings/acme/branches/bangkok/home"),
            ("/blitz/holdings/acme/branches/bangkok/home", deep),
            ("/dom/holdings/acme/branches/bangkok/home", deep),
            (
                "/blitz/holdings/acme/branches/bangkok/home",
                "/blitz/holdings/acme/branches/bangkok/departments/ops/home",
            ),
        ] {
            assert!(home_covers(held, want), "{held} !~= {want}");
        }
        for (held, want) in [
            (
                "/blitz/holdings/acme/branches/bangkok/home",
                "/dom/holdings/acme/branches/bangkok/departments/ops/home",
            ),
            (
                "/dom/holdings/acme/branches/bangkok/home",
                "/blitz/holdings/acme/branches/bangkok/departments/ops/home",
            ),
            (home, "/blitz/blitz/holdings/acme/branches/bangkok/departments/ops/home"),
            (home, "/dom/dom/holdings/acme/branches/bangkok/departments/ops/home"),
            (home, "/blitz/dom/holdings/acme/branches/bangkok/departments/ops/home"),
            (home, "/dom/blitz/holdings/acme/branches/bangkok/departments/ops/home"),
            ("/blitz/blitz/holdings/acme/branches/bangkok/home", deep),
            (home, "/blitz/holdings/other/branches/bangkok/departments/ops/home"),
            (home, "/holdings/acme/branches/new-york/departments/ops/home"),
            ("/holdings/acme/home", "/blitz/holdings/acme-evil/home"),
            (home, "/blitzx/holdings/acme/branches/bangkok/departments/ops/home"),
        ] {
            assert!(!home_covers(held, want), "{held} ~= {want}");
        }
        for want in [
            "/blitz/holdings/acme/branches/bangkok/departments/ops/home",
            "/dom/holdings/acme/branches/bangkok/departments/ops/home",
            "/holdings/acme/branches/bangkok/home?next=%2Fblitz%2Fholdings%2Facme%2Fbranches%2Fbangkok%2Fdepartments%2Fops%2Fhome",
        ] {
            assert_eq!(
                landing_path("co-acme", want, home),
                launch_path("co-acme", want),
                "{want}"
            );
        }
        for held in [
            "/blitz/holdings/acme/branches/bangkok/home",
            "/dom/holdings/acme/branches/bangkok/home",
        ] {
            assert_eq!(
                landing_path("co-acme", deep, held),
                launch_path("co-acme", deep),
                "{held}"
            );
        }
        assert_eq!(
            landing_path(
                "co-acme",
                "/dom/holdings/acme/branches/bangkok/departments/ops/home",
                "/blitz/holdings/acme/branches/bangkok/home"
            ),
            launch_path("co-acme", "/blitz/holdings/acme/branches/bangkok/home")
        );
        for want in [
            "/blitz/holdings/other/branches/bangkok/departments/ops/home",
            "/blitz/blitz/holdings/acme/branches/bangkok/departments/ops/home",
            "/holdings/acme/branches/new-york/departments/ops/home",
        ] {
            assert_eq!(
                landing_path("co-acme", want, home),
                launch_path("co-acme", home),
                "{want}"
            );
        }
    }

    #[test]
    fn prefixed_deep_links_canonicalize_to_stripped_holdings_next() {
        let home = "/holdings/acme/home";
        for (want, expected) in [
            (
                "/dom/holdings/acme/finance/reports",
                "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Ffinance%2Freports",
            ),
            (
                "/blitz/holdings/acme/purchasing/requisitions/req-1/progress",
                "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fpurchasing%2Frequisitions%2Freq-1%2Fprogress",
            ),
            (
                "/blitz/holdings/acme/branches/bangkok/finance/reports?x=1&y=a%26b#top",
                "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fbangkok%2Ffinance%2Freports%3Fx%3D1%26y%3Da%2526b%23top",
            ),
        ] {
            assert_eq!(landing_path("co-acme", want, home), expected, "{want}");
            assert_eq!(launch_path("co-acme", want), expected, "{want}");
        }
        assert_eq!(
            launch_path(
                "co-acme",
                "/launch?companyId=co-acme&next=%2Fdom%2Fholdings%2Facme%2Ffinance%2Freports"
            ),
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Ffinance%2Freports"
        );
        assert_eq!(
            reentry_path("co-acme", "/dom/holdings/acme/finance/reports").as_deref(),
            Some("/choose-work-role?companyId=co-acme&next=%2Fdom%2Fholdings%2Facme%2Ffinance%2Freports&notice=access-changed")
        );
        assert_eq!(
            role_query(
                "companyId=co-acme&next=%2Fblitz%2Fholdings%2Facme%2Fpurchasing%2Frequisitions%2Freq-1%2Fprogress"
            )
            .expect("prefixed next")
            .next,
            "/blitz/holdings/acme/purchasing/requisitions/req-1/progress"
        );
        for want in [
            "/dom/blitz/holdings/acme/finance/reports",
            "/blitz/dom/holdings/acme/finance/reports",
            "/dom/dom/holdings/acme/finance/reports",
            "/blitz/blitz/holdings/acme/finance/reports",
        ] {
            assert_eq!(landing_path("co-acme", want, home), launch_path("co-acme", home), "{want}");
            assert_eq!(
                launch_path("co-acme", want),
                "/launch?companyId=co-acme&next=%2F",
                "{want}"
            );
        }
    }

    #[test]
    fn launch_path_drops_malformed_branch_and_loop_segments_to_holding_home() {
        let home = "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome";
        for next in [
            "/holdings/acme/branches/main%2Fevil/home",
            "/holdings/acme/branches/main%5Cevil/home",
            "/holdings/acme/branches/%zz/home",
            "/holdings/acme/branches",
            "/holdings/acme/launch",
            "/holdings/acme/choose-work-role",
            "/holdings/acme/%6caunch",
            "/holdings/acme/%256caunch",
            "/holdings/acme/branches/main/%2563hoose-work-role/home",
            "/holdings/acme/branches/launch/home",
        ] {
            assert_eq!(launch_path("co-acme", next), home, "{next}");
        }
        assert_eq!(
            launch_path(
                "co-acme",
                "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome"
            ),
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome"
        );
        assert_eq!(
            launch_path("co-acme", "/holdings/acme/branches/main/departments/eng/home?x=1"),
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Fdepartments%2Feng%2Fhome%3Fx%3D1"
        );
    }

    #[test]
    fn reentry_path_keeps_valid_next_and_drops_malformed_branch() {
        assert_eq!(
            reentry_path("co1", "/holdings/acme/branches/main/home").as_deref(),
            Some("/choose-work-role?companyId=co1&next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Fhome&notice=access-changed")
        );
        assert_eq!(
            reentry_path("co1", "/holdings/acme/branches/main%2Fevil/home").as_deref(),
            Some("/choose-work-role?companyId=co1&next=%2Fholdings%2Facme%2Fhome&notice=access-changed")
        );
        assert_eq!(
            reentry_path("co1", "/holdings/acme/launch").as_deref(),
            Some("/choose-work-role?companyId=co1&next=%2Fholdings%2Facme%2Fhome&notice=access-changed")
        );
        for next in [
            "https://evil.example/holdings/acme/home",
            "//evil.example/holdings/acme/home",
            "/%2f%2fevil.example",
            "/holdings/",
            "/holdings/main%2Fevil/home",
            "/holdings/../home",
            "/launch?companyId=co1&next=%2F",
            "/launch?next=%2Fholdings%2Facme%2Fhome",
            "/",
        ] {
            assert_eq!(reentry_path("co1", next), None, "{next}");
        }
        for wrapped in [
            "/launch?companyId=co1&next=%2Fholdings%2Facme%2Fhome",
            "/choose-work-role?companyId=co1&next=%2Fholdings%2Facme%2Fhome",
            "/holdings/acme/choose-work-role?companyId=co1&next=%2Fholdings%2Facme%2Fhome",
        ] {
            assert_eq!(
                reentry_path("co1", wrapped).as_deref(),
                Some("/choose-work-role?companyId=co1&next=%2Fholdings%2Facme%2Fhome&notice=access-changed"),
                "{wrapped}"
            );
        }
    }

    #[test]
    fn select_and_list_keep_exact_trusted_launch_statuses() {
        let (p, _) = port(Fake::reply(
            401,
            r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in to continue."}}"#,
        ));
        assert!(matches!(
            p.select("as-2", 1, 7),
            Err(RoleError::Unauthenticated(_))
        ));
        let (p, _) = port(Fake::reply(
            422,
            r#"{"error":{"code":"VALIDATION_FAILED","message":"Invalid input."}}"#,
        ));
        assert!(matches!(
            p.select("as-2", 1, 7),
            Err(RoleError::Http { status: 422, .. })
        ));
        let (port, _) = port(Fake::reply(
            500,
            r#"{"error":{"code":"WORK_ROLE_UNAVAILABLE","message":"The work role selection is unavailable."}}"#,
        ));
        assert!(matches!(
            port.list(),
            Err(RoleError::Http { status: 500, .. })
        ));
    }

    fn option(id: &str, version: i64, href: &str) -> RoleOption {
        RoleOption {
            id: id.to_owned(),
            version,
            label: id.to_owned(),
            href: href.to_owned(),
        }
    }

    fn labelled(id: &str, version: i64, label: &str, href: &str) -> RoleOption {
        RoleOption {
            id: id.to_owned(),
            version,
            label: label.to_owned(),
            href: href.to_owned(),
        }
    }

    fn list(valid: bool, company: &str, options: Vec<RoleOption>) -> RoleList {
        RoleList {
            options,
            revision: 7,
            selected: None,
            selected_version: 0,
            valid,
            company: company.to_owned(),
        }
    }

    fn selected_list(
        company: &str,
        selected: &str,
        selected_version: i64,
        options: Vec<RoleOption>,
    ) -> RoleList {
        RoleList {
            selected: Some(selected.to_owned()),
            selected_version,
            ..list(true, company, options)
        }
    }

    #[test]
    fn visible_options_need_valid_matching_company_and_safe_hrefs() {
        let rows = || {
            vec![
                option("as-1", 2, "/holdings/acme/home"),
                option("as-2", 1, "//evil.example/home"),
                option("as-3", 1, "/holdings/acme/home?token=secret"),
            ]
        };
        let shown = visible_options(&list(true, "co-acme", rows()), "co-acme");
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].id, "as-1");
        assert_eq!(visible_options(&list(false, "co-acme", rows()), "co-acme").len(), 1);
        assert_eq!(current_option(&list(false, "co-acme", rows()), "co-acme"), None);
        assert!(visible_options(&list(true, "co-other", rows()), "co-acme").is_empty());
        assert!(visible_options(&list(true, "", rows()), "co-acme").is_empty());
        assert!(visible_options(&list(true, "co-acme", rows()), "").is_empty());
        assert!(visible_options(&list(true, " ", rows()), "co-acme").is_empty());
    }

    #[test]
    fn authority_params_in_role_href_clear_navigation_and_selection() {
        let rows = vec![
            option("as-1", 2, "/holdings/acme/home"),
            option("as-2", 1, "/holdings/acme/home?x=1"),
            option("as-3", 1, "/holdings/acme/home?companyId=co-other"),
            option("as-4", 1, "/holdings/acme/home?userId=root"),
            option("as-5", 1, "/holdings/acme/home?actorId=root"),
            option("as-6", 1, "/holdings/acme/home?assignmentId=as-9"),
            option("as-7", 1, "/holdings/acme/home?accessToken=secret"),
            option("as-8", 1, "/holdings/acme/home#sessionId=secret"),
        ];
        let shown = visible_options(&list(true, "co-acme", rows), "co-acme");
        assert_eq!(
            shown.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            ["as-1", "as-2"]
        );
        let (port, _) = port(Fake::reply(
            200,
            r#"{"data":{"valid":true,"revision":9,"assignmentId":"as-1","assignmentVersion":2,"companyId":"co-acme","options":[{"id":"as-1","version":2,"label":"Manager","href":"/holdings/acme/home?companyId=co-other"}]}}"#,
        ));
        let refreshed = port.list().expect("list");
        assert_eq!(refreshed.selected, None);
        assert_eq!(refreshed.selected_version, 0);
        assert_eq!(current_option(&refreshed, "co-acme"), None);
        let held = option("as-1", 2, "/holdings/acme/home");
        assert!(!pick_still_valid(&refreshed, "co-acme", Some(&held)));
    }

    #[test]
    fn select_rejects_authority_params_in_selected_href() {
        for href in [
            "/holdings/acme/home?companyId=co-other",
            "/holdings/acme/home?COMPANYID=co-other",
            "/holdings/acme/home?userId=root",
            "/holdings/acme/home?assignmentId=as-9",
            "/holdings/acme/home?accessToken=secret",
            "/holdings/acme/home#actorId=root",
        ] {
            let body = format!(
                r#"{{"data":{{"assignmentId":"as-2","revision":8,"href":"{href}","companyId":"co-acme","appliesToWorkspace":true}}}}"#
            );
            let (port, _) = port(Fake::reply(200, &body));
            assert!(
                matches!(port.select("as-2", 1, 7), Err(RoleError::Malformed(_))),
                "{href}"
            );
        }
        let (port, _) = port(Fake::reply(
            200,
            r#"{"data":{"assignmentId":"as-2","revision":8,"href":"/holdings/acme/home?x=1","companyId":"co-acme","appliesToWorkspace":true}}"#,
        ));
        assert_eq!(
            port.select("as-2", 1, 7).expect("benign query").href,
            "/holdings/acme/home?x=1"
        );
    }

    #[test]
    fn select_rejects_branch_mismatched_selected_href() {
        for (slug, href) in [
            (r#""branchSlug":"new-york","#, "/holdings/acme/branches/bangkok/home"),
            (r#""branchSlug":null,"#, "/holdings/acme/branches/bangkok/home"),
            (r#""branchSlug":"bangkok","#, "/holdings/acme/home"),
            ("\"branchSlug\":\"\",", "/holdings/acme/home"),
            (r#""branchSlug":7,"#, "/holdings/acme/home"),
        ] {
            let body = format!(
                r#"{{"data":{{"assignmentId":"as-2","revision":8,"href":"{href}","companyId":"co-acme",{slug}"appliesToWorkspace":true}}}}"#
            );
            let (port, _) = port(Fake::reply(200, &body));
            assert!(
                matches!(port.select("as-2", 1, 7), Err(RoleError::Malformed(_))),
                "{slug} {href}"
            );
        }
        for (slug, href) in [
            (r#""branchSlug":"bangkok","#, "/holdings/acme/branches/bangkok/home"),
            (r#""branchSlug":null,"#, "/holdings/acme/home"),
            ("", "/holdings/acme/branches/bangkok/home"),
            ("", "/holdings/acme/home"),
        ] {
            let body = format!(
                r#"{{"data":{{"assignmentId":"as-2","revision":8,"href":"{href}","companyId":"co-acme",{slug}"appliesToWorkspace":true}}}}"#
            );
            let (port, _) = port(Fake::reply(200, &body));
            assert_eq!(port.select("as-2", 1, 7).expect("valid selected").href, href);
        }
    }

    #[test]
    fn roles_revoked_fails_closed_on_empty_company() {
        let rows = || vec![option("as-1", 2, "/holdings/acme/home")];
        assert!(!roles_revoked(&list(true, "co-acme", rows()), "co-acme"));
        assert!(roles_revoked(&list(true, "", rows()), "co-acme"));
        assert!(roles_revoked(&list(true, "co-acme", rows()), ""));
        assert!(roles_revoked(&list(true, "co-other", rows()), "co-acme"));
        assert!(roles_revoked(&list(false, "co-acme", rows()), "co-acme"));
    }

    #[test]
    fn pick_still_valid_revokes_stale_company_and_version_picks() {
        let pick = option("as-1", 2, "/holdings/acme/home");
        let current = list(true, "co-acme", vec![pick.clone()]);
        assert!(pick_still_valid(&current, "co-acme", Some(&pick)));
        let bumped = list(true, "co-acme", vec![option("as-1", 3, "/holdings/acme/home")]);
        assert!(!pick_still_valid(&bumped, "co-acme", Some(&pick)));
        assert!(!pick_still_valid(&current, "co-other", Some(&pick)));
        let invalid = list(false, "co-acme", vec![pick.clone()]);
        assert!(pick_still_valid(&invalid, "co-acme", Some(&pick)));
        assert!(!selected_still_valid(&invalid, "co-acme"));
        assert!(!pick_still_valid(&current, "co-acme", None));
        let no_company = list(true, "", vec![pick.clone()]);
        assert!(!pick_still_valid(&no_company, "co-acme", Some(&pick)));
        assert!(!pick_still_valid(&current, "", Some(&pick)));
    }

    #[test]
    fn reduced_grants_same_company_revoke_pick_and_selected_role() {
        let pick = option("as-1", 2, "/holdings/acme/home");
        let shrunk = selected_list(
            "co-acme",
            "as-1",
            2,
            vec![option("as-2", 1, "/holdings/acme/home")],
        );
        assert!(!roles_revoked(&shrunk, "co-acme"));
        assert!(!pick_still_valid(&shrunk, "co-acme", Some(&pick)));
        assert!(!selected_still_valid(&shrunk, "co-acme"));
        assert_eq!(current_option(&shrunk, "co-acme"), None);
        let bumped = selected_list(
            "co-acme",
            "as-1",
            2,
            vec![option("as-1", 3, "/holdings/acme/home")],
        );
        assert!(!pick_still_valid(&bumped, "co-acme", Some(&pick)));
        assert!(!selected_still_valid(&bumped, "co-acme"));
        assert_eq!(current_option(&bumped, "co-acme"), None);
        let unsafe_href = selected_list(
            "co-acme",
            "as-1",
            2,
            vec![option("as-1", 2, "//evil.example/home")],
        );
        assert!(!selected_still_valid(&unsafe_href, "co-acme"));
        let kept = selected_list("co-acme", "as-1", 2, vec![pick.clone()]);
        assert!(pick_still_valid(&kept, "co-acme", Some(&pick)));
        assert!(selected_still_valid(&kept, "co-acme"));
        assert_eq!(
            current_option(&kept, "co-acme").map(|option| option.id),
            Some("as-1".to_owned())
        );
    }

    #[test]
    fn refreshed_list_drops_stale_selected_role_after_grants_shrink() {
        let (port, _) = port(Fake::reply(
            200,
            r#"{"data":{"valid":true,"revision":9,"assignmentId":"as-1","assignmentVersion":2,"companyId":"co-acme","options":[{"id":"as-2","version":1,"label":"Clerk","href":"/holdings/acme/home"}]}}"#,
        ));
        let list = port.list().expect("list");
        assert_eq!(list.selected, None);
        assert_eq!(list.selected_version, 0);
        assert!(!roles_revoked(&list, "co-acme"));
        assert!(!selected_still_valid(&list, "co-acme"));
        assert_eq!(current_option(&list, "co-acme"), None);
        let stale_pick = option("as-1", 2, "/holdings/acme/home");
        assert!(!pick_still_valid(&list, "co-acme", Some(&stale_pick)));
    }

    #[test]
    fn refreshed_list_clears_selected_for_malformed_company_and_keeps_exact_renewal() {
        let (malformed_port, _) = port(Fake::reply(
            200,
            r#"{"data":{"valid":true,"revision":9,"assignmentId":"as-1","assignmentVersion":2,"companyId":" co-acme ","options":[{"id":"as-1","version":2,"label":"Manager","href":"/holdings/acme/home"}]}}"#,
        ));
        let list = malformed_port.list().expect("list");
        assert_eq!(list.selected, None);
        assert_eq!(list.selected_version, 0);
        assert!(roles_revoked(&list, "co-acme"));
        assert_eq!(current_option(&list, "co-acme"), None);
        let (renewed_port, _) = port(Fake::reply(
            200,
            r#"{"data":{"valid":true,"revision":10,"assignmentId":"as-1","assignmentVersion":2,"companyId":"co-acme","options":[{"id":"as-1","version":2,"label":"Manager","href":"/holdings/acme/home"}]}}"#,
        ));
        let renewed = renewed_port.list().expect("list");
        assert_eq!(renewed.selected.as_deref(), Some("as-1"));
        assert_eq!(renewed.selected_version, 2);
        assert!(selected_still_valid(&renewed, "co-acme"));
    }

    #[test]
    fn same_label_other_branch_alias_does_not_satisfy_exact_pick_or_selected() {
        let (p, _) = port(Fake::reply(
            200,
            r#"{"data":{"valid":true,"revision":9,"assignmentId":"as-2","assignmentVersion":2,"companyId":"co-acme","options":[{"id":"as-1","version":2,"label":"Manager","branchSlug":"bangkok","href":"/holdings/acme/branches/bangkok/home"},{"id":"as-2","version":2,"label":"Manager","branchSlug":"new-york","href":"/holdings/acme/branches/new-york/home"},{"id":"as-3","version":2,"label":"Manager","branchSlug":"bangkok","href":"/holdings/acme/branches/bangkok/departments/operations/home"}]}}"#,
        ));
        let list = p.list().expect("list");
        assert_eq!(visible_options(&list, "co-acme").len(), 3);
        assert_eq!(list.selected.as_deref(), Some("as-2"));
        let current = current_option(&list, "co-acme").expect("current");
        assert_eq!(current.id, "as-2");
        assert_eq!(current.href, "/holdings/acme/branches/new-york/home");
        let bangkok = labelled("as-1", 2, "Manager", "/holdings/acme/branches/bangkok/home");
        assert!(pick_still_valid(&list, "co-acme", Some(&bangkok)));
        let relabelled = labelled(
            "as-1",
            2,
            "Branch Manager",
            "/holdings/acme/branches/bangkok/home",
        );
        assert!(!pick_still_valid(&list, "co-acme", Some(&relabelled)));
        let department = labelled(
            "as-1",
            2,
            "Manager",
            "/holdings/acme/branches/bangkok/departments/operations/home",
        );
        assert!(!pick_still_valid(&list, "co-acme", Some(&department)));
        let moved = selected_list(
            "co-acme",
            "as-1",
            2,
            vec![labelled(
                "as-1",
                2,
                "Manager",
                "/holdings/acme/branches/new-york/home",
            )],
        );
        assert!(!pick_still_valid(&moved, "co-acme", Some(&bangkok)));
        let alias_only = selected_list(
            "co-acme",
            "as-1",
            2,
            vec![labelled(
                "as-2",
                2,
                "Manager",
                "/holdings/acme/branches/new-york/home",
            )],
        );
        assert!(!pick_still_valid(&alias_only, "co-acme", Some(&bangkok)));
        assert!(!selected_still_valid(&alias_only, "co-acme"));
        assert_eq!(current_option(&alias_only, "co-acme"), None);
        let (port, _) = port(Fake::reply(
            200,
            r#"{"data":{"valid":true,"revision":10,"assignmentId":"as-1","assignmentVersion":2,"companyId":"co-acme","options":[{"id":"as-1","version":2,"label":"Manager","branchSlug":null,"href":"/holdings/acme/home"},{"id":"as-1","version":3,"label":"Manager","branchSlug":"bangkok","href":"/holdings/acme/branches/bangkok/home"}]}}"#,
        ));
        let versions = port.list().expect("versions");
        assert_eq!(versions.options.len(), 2);
        let shown = visible_options(&versions, "co-acme");
        assert_eq!(shown.len(), 2);
        assert_eq!(shown[0].id, shown[1].id);
        assert_eq!(
            shown.iter().filter(|row| is_current(&versions, "co-acme", row)).count(),
            1
        );
        assert_eq!(
            current_option(&versions, "co-acme").map(|row| row.version),
            Some(2)
        );
        assert!(is_current(&versions, "co-acme", &shown[0]));
        assert!(!is_current(&versions, "co-acme", &shown[1]));
    }

    #[test]
    fn unsafe_company_never_builds_a_launch_or_reentry_path() {
        for company in ["", " ", " co-acme", "co-acme ", "co acme", "co-acme\n"] {
            assert_eq!(launch_path(company, "/holdings/acme/home"), "/", "{company:?}");
            assert_eq!(reentry_path(company, "/holdings/acme/home"), None, "{company:?}");
        }
        let long = "x".repeat(129);
        assert_eq!(launch_path(&long, "/holdings/acme/home"), "/");
        assert_eq!(reentry_path(&long, "/holdings/acme/home"), None);
    }

    #[test]
    fn authority_and_secret_params_in_next_fall_back_to_holding_home() {
        let home = "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome";
        for next in [
            "/holdings/acme/home?companyId=co-other",
            "/holdings/acme/home?x=1&userId=root",
            "/holdings/acme/home?COMPANYID=co-other",
            "/holdings/acme/home?company%49d=co-other",
            "/holdings/acme/home?x=1;actor=root",
            "/holdings/acme/home?assignmentId=as-9",
            "/holdings/acme/home?token=secret",
            "/holdings/acme/home?accessToken=secret",
            "/holdings/acme/home?refreshToken=secret",
            "/holdings/acme/home?apiKey=secret",
            "/holdings/acme/home?api_key=secret",
            "/holdings/acme/home?secret=secret",
            "/holdings/acme/home?sessionId=secret",
            "/holdings/acme/home?x=1&accessToken=secret",
            "/holdings/acme/home?%61ccessToken=secret",
            "/holdings/acme/home#refreshToken=secret",
            "/holdings/acme/home?error=denied",
            "/holdings/acme/home#actorId=root",
            "/holdings/acme/home#?tenantId=t-9",
            "/holdings/acme/home?x=1%26companyId%3dco-other",
            "/holdings/acme/home?x=1%3fcompanyId%3dco-other",
            "/holdings/acme/home?x=1%2526companyId%253dco-other",
            "/holdings/acme/home?%2563ompanyId=co-other",
            "/holdings/acme/home?+companyId=co-other",
            "/holdings/acme/home?x=1?companyId=co-other",
            "/holdings/acme/home#top?companyId=co-other?x=1",
            "/holdings/acme/home?next=%2Fholdings%2Facme%2Fhome%3FcompanyId%3Dco-other",
            "/holdings/acme/home?next=%2Fholdings%2Facme%2Fhome%3Fx%3D1%26token%3Dsecret",
        ] {
            assert_eq!(launch_path("co-acme", next), home, "{next}");
        }
        assert_eq!(
            reentry_path("co-acme", "/holdings/acme/home?userId=root").as_deref(),
            Some("/choose-work-role?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome&notice=access-changed")
        );
        assert_eq!(
            launch_path("co-acme", "/holdings/acme/home?x=1#top"),
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome%3Fx%3D1%23top"
        );
        assert_eq!(
            launch_path(
                "co-acme",
                "/holdings/acme/home?next=%2Fholdings%2Facme%2Fhome%3Fx%3D1"
            ),
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome%3Fnext%3D%252Fholdings%252Facme%252Fhome%253Fx%253D1"
        );
    }

    #[test]
    fn role_query_takes_first_company_and_next_and_exact_notice_only() {
        let entry = role_query(
            "/choose-work-role?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Fhome&notice=access-changed&companyId=co-other&next=https%3A%2F%2Fevil.example",
        )
        .expect("entry");
        assert_eq!(entry.company, "co-acme");
        assert_eq!(entry.next, "/holdings/acme/branches/main/home");
        assert!(entry.changed);
        let bare = role_query("companyId=co-acme&next=%2Fholdings%2Facme%2Fhome&notice=other")
            .expect("bare");
        assert!(!bare.changed);
        let missing_notice =
            role_query("companyId=co-acme&next=%2Fholdings%2Facme%2Fhome").expect("no notice");
        assert!(!missing_notice.changed);
        for raw in [
            "next=%2Fholdings%2Facme%2Fhome",
            "companyId=&next=%2Fholdings%2Facme%2Fhome",
            "companyId=%20&next=%2Fholdings%2Facme%2Fhome",
            "companyId=co-acme",
            "companyId=co-acme&next=https%3A%2F%2Fevil.example%2Fhome",
            "companyId=co-acme&next=%2F%2Fevil.example%2Fhome",
            "companyId=co-acme&next=%2Flaunch%3FcompanyId%3Dco-acme",
            "companyId=co-acme&next=%zz",
        ] {
            assert_eq!(role_query(raw), None, "{raw}");
        }
        let tainted =
            role_query("companyId=co-acme&next=%2Fholdings%2Facme%2Fhome%3FuserId%3Droot")
                .expect("tainted next falls back");
        assert_eq!(tainted.next, "/holdings/acme/home");
    }

    #[test]
    fn select_rejects_untrusted_assignment_company_and_href() {
        for body in [
            r#"{"data":{"assignmentId":"as-9","revision":8,"href":"/holdings/acme/home","companyId":"co-acme","appliesToWorkspace":true}}"#,
            r#"{"data":{"assignmentId":"as-2","revision":8,"href":"/holdings/acme/home","companyId":"co-other","appliesToWorkspace":true}}"#,
            r#"{"data":{"assignmentId":"as-2","revision":8,"href":"/holdings/acme/home","appliesToWorkspace":true}}"#,
            r#"{"data":{"assignmentId":"as-2","revision":8,"href":"/holdings/acme/home","companyId":"co-acme","appliesToWorkspace":false}}"#,
            r#"{"data":{"assignmentId":"as-2","revision":8,"href":"/holdings/acme/home","companyId":"co-acme"}}"#,
            r#"{"data":{"assignmentId":"as-2","revision":8,"href":"https://evil.example/home","companyId":"co-acme","appliesToWorkspace":true}}"#,
            r#"{"data":{"assignmentId":"as-2","revision":8,"href":"//evil.example/home","companyId":"co-acme","appliesToWorkspace":true}}"#,
            r#"{"data":{"assignmentId":"as-2","revision":8,"href":"","companyId":"co-acme","appliesToWorkspace":true}}"#,
        ] {
            let (port, _) = port(Fake::reply(200, body));
            assert!(
                matches!(port.select("as-2", 1, 7), Err(RoleError::Malformed(_))),
                "{body}"
            );
        }
    }

    #[test]
    fn select_and_list_fail_closed_before_any_call_on_bad_triple_or_company() {
        let fake = Fake::reply(200, r#"{"data":{}}"#);
        let bad_calls = fake.calls.clone();
        let bad_port = HttpRolePort::new(
            "https://acme.example.test",
            "acme",
            vec![("cookie".to_owned(), "session=1".to_owned())],
            "",
            fake,
        );
        assert!(matches!(bad_port.list(), Err(RoleError::Malformed(_))));
        assert!(matches!(
            bad_port.select("as-2", 1, 7),
            Err(RoleError::Malformed(_))
        ));
        assert!(bad_calls.lock().expect("calls").is_empty());
        let (port, calls) = port(Fake::reply(200, r#"{"data":{}}"#));
        for (id, version, revision) in [("", 1, 7), (" as-2", 1, 7), ("as/2", 1, 7), ("as-2", 0, 7), ("as-2", 1, -1)] {
            assert!(
                matches!(port.select(id, version, revision), Err(RoleError::Malformed(_))),
                "{id} {version} {revision}"
            );
        }
        assert!(calls.lock().expect("calls").is_empty());
    }

    #[test]
    fn duplicate_and_unstamped_options_never_become_visible() {
        let (port, _) = port(Fake::reply(
            200,
            r#"{"data":{"valid":true,"revision":9,"assignmentId":"as-1","assignmentVersion":2,"companyId":"co-acme","options":[{"id":"as-1","version":2,"label":"Manager","branchSlug":null,"href":"/holdings/acme/home"},{"id":"as-1","version":2,"label":"Alias","branchSlug":"other","href":"/holdings/acme/branches/other/home"},{"id":"as-3","version":0,"label":"Unstamped","branchSlug":null,"href":"/holdings/acme/home"}]}}"#,
        ));
        let list = port.list().expect("list");
        assert_eq!(list.options.len(), 1);
        assert_eq!(list.options[0].id, "as-3");
        assert_eq!(list.selected, None);
        assert_eq!(list.selected_version, 0);
        assert!(visible_options(&list, "co-acme").is_empty());
        assert_eq!(current_option(&list, "co-acme"), None);
    }

    #[test]
    fn ambiguous_branch_aliases_same_stamp_never_selectable_or_current() {
        let bangkok = labelled("as-1", 2, "Manager", "/holdings/acme/branches/bangkok/home");
        let new_york = labelled("as-1", 2, "Manager", "/holdings/acme/branches/new-york/home");
        let ambiguous = selected_list(
            "co-acme",
            "as-1",
            2,
            vec![bangkok.clone(), new_york.clone()],
        );
        assert!(visible_options(&ambiguous, "co-acme").is_empty());
        assert!(!pick_still_valid(&ambiguous, "co-acme", Some(&bangkok)));
        assert!(!pick_still_valid(&ambiguous, "co-acme", Some(&new_york)));
        assert!(!selected_still_valid(&ambiguous, "co-acme"));
        assert_eq!(current_option(&ambiguous, "co-acme"), None);
        assert!(!is_current(&ambiguous, "co-acme", &bangkok));
        assert!(!is_current(&ambiguous, "co-acme", &new_york));
        let exact = selected_list(
            "co-acme",
            "as-1",
            2,
            vec![bangkok.clone(), bangkok.clone()],
        );
        assert_eq!(visible_options(&exact, "co-acme"), vec![bangkok.clone()]);
        assert!(pick_still_valid(&exact, "co-acme", Some(&bangkok)));
        assert!(selected_still_valid(&exact, "co-acme"));
        assert!(is_current(&exact, "co-acme", &bangkok));
        let (port, _) = port(Fake::reply(
            200,
            r#"{"data":{"valid":true,"revision":9,"assignmentId":"as-1","assignmentVersion":2,"companyId":"co-acme","options":[{"id":"as-1","version":2,"label":"Manager","branchSlug":"bangkok","href":"/holdings/acme/branches/bangkok/home"},{"id":"as-1","version":2,"label":"Manager","branchSlug":"new-york","href":"/holdings/acme/branches/new-york/home"}]}}"#,
        ));
        let refreshed = port.list().expect("list");
        assert!(refreshed.options.is_empty());
        assert_eq!(refreshed.selected, None);
        assert_eq!(refreshed.selected_version, 0);
        assert!(visible_options(&refreshed, "co-acme").is_empty());
        assert!(!pick_still_valid(&refreshed, "co-acme", Some(&bangkok)));
        assert!(!selected_still_valid(&refreshed, "co-acme"));
        assert_eq!(current_option(&refreshed, "co-acme"), None);
    }

    #[test]
    fn go_target_denies_every_external_return() {
        for path in [
            "/",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome",
            "/choose-work-role?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome&notice=access-changed",
            "/holdings/acme/home",
            "/holdings/acme/branches/main/home?x=1",
            "/blitz/holdings/acme/home",
            "/dom/holdings/acme/purchasing/rfqs/rfq-1",
            "/blitz/holdings/acme/purchasing/requisitions/req-1/progress",
        ] {
            assert!(go_target_ok(path), "{path}");
        }
        assert_eq!(
            launch_path(
                "co-acme",
                "/blitz/launch?companyId=co-acme&next=%2Fblitz%2Fholdings%2Facme%2Fhome"
            ),
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome"
        );
        assert_eq!(
            launch_path(
                "co-acme",
                "/blitz/blitz/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome"
            ),
            "/launch?companyId=co-acme&next=%2F"
        );
        assert_eq!(
            launch_path("co-acme", "/"),
            "/launch?companyId=co-acme&next=%2F"
        );
        assert!(go_target_ok(&launch_path("co-acme", "/")));
        assert!(go_target_ok(&launch_path(
            "co-acme",
            "//evil.example/home"
        )));
        for path in [
            "https://evil.example/home",
            "//evil.example/home",
            "/%2f%2fevil.example/home",
            "/\\evil.example/home",
            "javascript:alert(1)",
            "/launch",
            "/holdings/acme/launch",
            "/holdings/acme/%256caunch",
            "/holdings/acme/home?companyId=co-other",
            "/holdings/acme/home?token=secret",
            "/holdings/acme/home?accessToken=secret",
            "/holdings/acme/home?sessionId=secret",
            "/holdings/acme/home?x=1%26companyId%3dco-other",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome%3FcompanyId%3Dco-other",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome%253FcompanyId%253Dco-other",
            "/launch?companyId=co-acme&next=%2F%2Fevil.example",
            "/launch?companyId=co-acme&next=%2F%2Fevil.example%2Fhome",
            "/choose-work-role?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome%3Ftoken%3Dsecret",
            "/holdings/acme/branches/%zz/home",
            "/blitz/blitz/holdings/acme/home",
            "/dom/dom/holdings/acme/home",
            "/blitz/dom/holdings/acme/home",
            "/dom/blitz/holdings/acme/home",
            "",
        ] {
            assert!(!go_target_ok(path), "{path}");
        }
    }

    #[test]
    fn nested_encoded_return_targets_stay_in_authorized_scope() {
        let home = "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome";
        for next in [
            "/holdings/acme/branches/bangkok%252fevil/home",
            "/holdings/acme/home?next=https%3A%2F%2Fevil.example%2Fhome",
            "/holdings/acme/home?next=%2Fholdings%2Facme%2Flaunch",
            "/holdings/acme/home?next=%252F%252Fevil.example",
        ] {
            assert_eq!(launch_path("co-acme", next), home, "{next}");
        }
        assert_eq!(
            launch_path("co-acme", "/holdings/acme%252fevil/home"),
            "/launch?companyId=co-acme&next=%2F"
        );
        let branch_home = "/holdings/acme/branches/bangkok/home";
        let branch_launch =
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fbangkok%2Fhome";
        assert_eq!(
            landing_path(
                "co-acme",
                "/holdings/acme/branches/bangkok/home?next=%2Fholdings%2Fother%2Fhome",
                branch_home
            ),
            branch_launch
        );
        assert_eq!(
            landing_path(
                "co-acme",
                "/holdings/acme/branches/bangkok/home?next=%2Fholdings%2Facme%2Fbranches%2Fbangkok%2Fdepartments%2Fops%2Fhome",
                branch_home
            ),
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fbangkok%2Fhome%3Fnext%3D%252Fholdings%252Facme%252Fbranches%252Fbangkok%252Fdepartments%252Fops%252Fhome"
        );
        assert!(go_target_ok(
            "/holdings/acme/home?next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Fhome"
        ));
        for path in [
            "/launch?companyId=co-acme&next=https%3A%2F%2Fevil.example%2Fhome",
            "/launch?companyId=co-acme&next=%2F%2Fevil.example%2Fhome",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Flaunch",
            "/launch?next=%2Fholdings%2Facme%2Fhome",
            "/launch?companyId=co-acme",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome%3Fnext%3Dhttps%3A%2F%2Fevil.example",
            "/holdings/acme/home?next=%2F%2Fevil.example",
        ] {
            assert!(!go_target_ok(path), "{path}");
        }
    }

    #[test]
    fn refreshed_list_drops_foreign_company_and_branch_mismatched_options() {
        let (acme_port, _) = port(Fake::reply(
            200,
            r#"{"data":{"valid":true,"revision":9,"assignmentId":"as-1","assignmentVersion":2,"companyId":"co-acme","options":[{"id":"as-1","version":2,"label":"Manager","companyId":"co-other","branchSlug":null,"href":"/holdings/acme/home"},{"id":"as-2","version":2,"label":"Manager","companyId":"co-acme","branchSlug":"new-york","href":"/holdings/acme/branches/bangkok/home"},{"id":"as-3","version":2,"label":"Manager","companyId":"co-acme","branchSlug":"bangkok","href":"/holdings/acme/branches/bangkok/home"}]}}"#,
        ));
        let list = acme_port.list().expect("list");
        assert_eq!(
            list.options.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            ["as-3"]
        );
        assert_eq!(list.selected, None);
        assert_eq!(list.selected_version, 0);
        assert_eq!(current_option(&list, "co-acme"), None);
        let foreign_pick = option("as-1", 2, "/holdings/acme/home");
        assert!(!pick_still_valid(&list, "co-acme", Some(&foreign_pick)));
        let moved_pick =
            option("as-2", 2, "/holdings/acme/branches/bangkok/home");
        assert!(!pick_still_valid(&list, "co-acme", Some(&moved_pick)));
        let (foreign_port, _) = port(Fake::reply(
            200,
            r#"{"data":{"valid":true,"revision":9,"assignmentId":"as-3","assignmentVersion":2,"companyId":"co-other","options":[{"id":"as-3","version":2,"label":"Manager","companyId":"co-acme","branchSlug":"bangkok","href":"/holdings/acme/branches/bangkok/home"}]}}"#,
        ));
        let foreign = foreign_port.list().expect("list");
        assert_eq!(foreign.selected, None);
        assert_eq!(foreign.selected_version, 0);
        assert!(roles_revoked(&foreign, "co-acme"));
        assert_eq!(current_option(&foreign, "co-acme"), None);
    }

    #[test]
    fn branch_scoped_option_without_branch_slug_fails_closed() {
        let (port, _) = port(Fake::reply(
            200,
            r#"{"data":{"valid":true,"revision":9,"assignmentId":"as-1","assignmentVersion":2,"companyId":"co-acme","options":[{"id":"as-1","version":2,"label":"Manager","href":"/holdings/acme/branches/bangkok/home"},{"id":"as-2","version":2,"label":"Manager","branchSlug":"bangkok","href":"/holdings/acme/branches/bangkok/home"},{"id":"as-3","version":2,"label":"Manager","href":"/holdings/acme/home"},{"id":"as-4","version":2,"label":"Manager","branchSlug":null,"href":"/holdings/acme/home"},{"id":"as-5","version":2,"label":"Manager","branchSlug":null,"href":"/holdings/acme/branches/bangkok/home"}]}}"#,
        ));
        let list = port.list().expect("list");
        assert_eq!(
            list.options.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
            ["as-2", "as-3", "as-4"]
        );
        assert_eq!(list.selected, None);
        assert_eq!(list.selected_version, 0);
        assert_eq!(current_option(&list, "co-acme"), None);
        let forged = labelled("as-1", 2, "Manager", "/holdings/acme/branches/bangkok/home");
        assert!(!pick_still_valid_in_scope(
            &list,
            "co-acme",
            Some("bangkok"),
            Some(&forged)
        ));
        let legacy = labelled("as-3", 2, "Manager", "/holdings/acme/home");
        assert!(pick_still_valid(&list, "co-acme", Some(&legacy)));
        let unscoped = labelled("as-4", 2, "Manager", "/holdings/acme/home");
        assert!(pick_still_valid_in_scope(
            &list,
            "co-acme",
            Some("bangkok"),
            Some(&unscoped)
        ));
    }

    #[test]
    fn branch_scoped_refresh_revokes_pick_from_other_branch_window() {
        let bangkok = option("as-1", 2, "/holdings/acme/branches/bangkok/home");
        let holding = option("as-3", 1, "/holdings/acme/home");
        let refreshed = selected_list(
            "co-acme",
            "as-1",
            2,
            vec![bangkok.clone(), holding.clone()],
        );
        assert!(pick_still_valid(&refreshed, "co-acme", Some(&bangkok)));
        assert!(pick_still_valid_in_scope(
            &refreshed,
            "co-acme",
            Some("bangkok"),
            Some(&bangkok)
        ));
        assert!(!pick_still_valid_in_scope(
            &refreshed,
            "co-acme",
            Some("new-york"),
            Some(&bangkok)
        ));
        assert!(!pick_still_valid_in_scope(
            &refreshed,
            "co-acme",
            None,
            Some(&bangkok)
        ));
        assert!(pick_still_valid_in_scope(
            &refreshed,
            "co-acme",
            Some("new-york"),
            Some(&holding)
        ));
        assert!(selected_still_valid_in_scope(
            &refreshed,
            "co-acme",
            Some("bangkok")
        ));
        assert!(!selected_still_valid_in_scope(
            &refreshed,
            "co-acme",
            Some("new-york")
        ));
        assert_eq!(
            current_option_in_scope(&refreshed, "co-acme", Some("new-york")),
            None
        );
        assert_eq!(
            visible_options_in_scope(&refreshed, "co-acme", Some("new-york")),
            vec![holding]
        );
        assert!(visible_options_in_scope(&refreshed, "co-acme", None)
            .iter()
            .all(|row| row.id == "as-3"));
    }

    #[test]
    fn wrappers_retain_validated_record_destination_through_role_reselection() {
        let assets_launch = "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fchoose-work-role%3FcompanyId%3Dco-acme%26next%3D%252Fholdings%252Facme%252Fservices%252Fassets%252Fregister%252Fast-1%252Foverview%26notice%3Daccess-changed";
        let assets_record = "/holdings/acme/services/assets/register/ast-1/overview";
        assert_eq!(
            launch_path("co-acme", assets_launch),
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fservices%2Fassets%2Fregister%2Fast-1%2Foverview"
        );
        let reentry = reentry_path("co-acme", assets_launch).expect("reentry");
        assert_eq!(
            reentry,
            "/choose-work-role?companyId=co-acme&next=%2Fholdings%2Facme%2Fservices%2Fassets%2Fregister%2Fast-1%2Foverview&notice=access-changed"
        );
        let entry = role_query(&reentry).expect("role entry");
        assert_eq!(entry.next, assets_record);
        assert!(entry.changed);
        assert_eq!(
            role_query("companyId=co-acme&next=%2Fholdings%2Facme%2Fchoose-work-role%3FcompanyId%3Dco-acme%26next%3D%252Fholdings%252Facme%252Fservices%252Fassets%252Fregister%252Fast-1%252Foverview")
                .expect("choose wrapped")
                .next,
            assets_record
        );
        assert_eq!(
            landing_path("co-acme", assets_launch, "/holdings/acme/home"),
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fservices%2Fassets%2Fregister%2Fast-1%2Foverview"
        );
        assert_eq!(
            landing_path(
                "co-acme",
                assets_launch,
                "/holdings/acme/branches/bangkok/home"
            ),
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fbangkok%2Fhome"
        );
        let sales_launch = "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fchoose-work-role%3FcompanyId%3Dco-acme%26next%3D%252Fholdings%252Facme%252Fcustomers-sales%252Fsales";
        assert_eq!(
            launch_path("co-acme", sales_launch),
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fcustomers-sales%2Fsales"
        );
        assert_eq!(
            launch_path(
                "co-other",
                "/holdings/acme/branches/main/launch?companyId=co-other&next=%2Fholdings%2Facme%2Fknowledge%2Flearning%2Frecords%2Flearning_course%2Fc1"
            ),
            "/launch?companyId=co-other&next=%2Fholdings%2Facme%2Fknowledge%2Flearning%2Frecords%2Flearning_course%2Fc1"
        );
    }

    #[test]
    fn wrappers_fail_closed_without_bound_validated_inner() {
        let root = "/launch?companyId=co-acme&next=%2F";
        let home = "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome";
        for wrapped in [
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fchoose-work-role%3FcompanyId%3Dco-acme%26next%3D%25252Fholdings%25252Facme%25252Fservices%25252Fassets%25252Fregister%25252Fast-1",
            "/launch?next=%2Fholdings%2Facme%2Fhome",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome&next=%2Fholdings%2Facme%2Fhome",
            "/launch?companyId=co-acme&companyId=co-acme&next=%2Fholdings%2Facme%2Fhome",
            "/launch?companyId=co-acme&next=https%3A%2F%2Fevil.example%2Fhome",
            "/launch?companyId=co-acme&next=%2F%2Fevil.example%2Fhome",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome%3Ftoken%3Dsecret",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Flaunch",
        ] {
            assert_eq!(launch_path("co-acme", wrapped), root, "{wrapped}");
        }
        assert_eq!(
            launch_path(
                "co-acme",
                "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fbranches%2Fmain%2Fchoose-work-role%3FcompanyId%3Dco-acme%26next%3D%252Fholdings%252Facme%252Fservices%252Fassets%252Fregister%252Fast-1"
            ),
            root
        );
        assert_eq!(
            launch_path(
                "co-acme",
                "/holdings/acme/branches/main%2Fevil/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome"
            ),
            home
        );
    }

    struct SeqPort {
        fresh: Arc<Mutex<(Vec<RoleList>, usize)>>,
        picked: Selected,
        calls: Arc<Mutex<Vec<(String, i64, i64)>>>,
    }

    impl RolePort for SeqPort {
        fn list(&self) -> Result<RoleList, RoleError> {
            let mut state = self.fresh.lock().expect("fresh");
            let index = state.1.min(state.0.len() - 1);
            state.1 += 1;
            Ok(state.0[index].clone())
        }

        fn select(&self, id: &str, version: i64, revision: i64) -> Result<Selected, RoleError> {
            self.calls
                .lock()
                .expect("calls")
                .push((id.to_owned(), version, revision));
            Ok(self.picked.clone())
        }
    }

    fn seq(
        fresh: RoleList,
        picked: Selected,
    ) -> (SeqPort, Arc<Mutex<Vec<(String, i64, i64)>>>) {
        seq_after(fresh, None, picked)
    }

    fn seq_after(
        fresh: RoleList,
        after: Option<RoleList>,
        picked: Selected,
    ) -> (SeqPort, Arc<Mutex<Vec<(String, i64, i64)>>>) {
        let mut after = after.unwrap_or_else(|| {
            let version = fresh
                .options
                .iter()
                .find(|option| option.id == picked.id)
                .map(|option| option.version)
                .unwrap_or(0);
            RoleList {
                valid: true,
                selected: Some(picked.id.clone()),
                selected_version: version,
                ..fresh.clone()
            }
        });
        if after.options.iter().find(|option| option.id == picked.id).is_none() {
            after.options = fresh.options.clone();
        }
        let calls = Arc::new(Mutex::new(Vec::new()));
        (
            SeqPort {
                fresh: Arc::new(Mutex::new((vec![fresh, after], 0))),
                picked,
                calls: calls.clone(),
            },
            calls,
        )
    }

    #[test]
    fn select_validated_stamps_fresh_revision_and_confirms_id() {
        let pick = option("as-1", 2, "/holdings/acme/home");
        let mut fresh = list(false, "co-acme", vec![pick.clone()]);
        fresh.revision = 9;
        let (port, calls) = seq(
            fresh,
            Selected {
                id: "as-1".into(),
                revision: 10,
                href: "/holdings/acme/home".into(),
            },
        );
        let selected = select_validated(&port, "co-acme", &pick).expect("confirmed");
        assert_eq!(selected.id, "as-1");
        assert_eq!(
            *calls.lock().expect("calls"),
            vec![("as-1".to_owned(), 2, 9)]
        );
    }

    #[test]
    fn select_validated_rejects_stale_pick_without_selecting() {
        let pick = option("as-1", 2, "/holdings/acme/home");
        let fresh = list(
            true,
            "co-acme",
            vec![option("as-1", 3, "/holdings/acme/home")],
        );
        let (port, calls) = seq(
            fresh,
            Selected {
                id: "as-1".into(),
                revision: 10,
                href: "/holdings/acme/home".into(),
            },
        );
        assert_eq!(
            select_validated(&port, "co-acme", &pick),
            Err(RoleError::Conflict(
                "Your access or selected role changed. Review the current choices and choose again."
                    .into()
            ))
        );
        assert!(calls.lock().expect("calls").is_empty());
    }

    #[test]
    fn select_validated_rejects_mismatched_or_unsafe_confirmation() {
        let pick = option("as-1", 2, "/holdings/acme/home");
        let fresh = list(true, "co-acme", vec![pick.clone()]);
        for picked in [
            Selected {
                id: "as-2".into(),
                revision: 10,
                href: "/holdings/acme/home".into(),
            },
            Selected {
                id: "as-1".into(),
                revision: 10,
                href: "//evil.example/home".into(),
            },
            Selected {
                id: "as-1".into(),
                revision: 10,
                href: "/holdings/acme/home?token=secret".into(),
            },
        ] {
            let (port, _) = seq(fresh.clone(), picked);
            assert!(matches!(
                select_validated(&port, "co-acme", &pick),
                Err(RoleError::Malformed(_))
            ));
        }
        let (port, calls) = seq(
            list(true, "co-other", vec![pick.clone()]),
            Selected {
                id: "as-1".into(),
                revision: 10,
                href: "/holdings/acme/home".into(),
            },
        );
        assert!(matches!(
            select_validated(&port, "co-acme", &pick),
            Err(RoleError::Conflict(_))
        ));
        assert!(calls.lock().expect("calls").is_empty());
    }

    #[test]
    fn select_and_store_validated_returns_confirmed_selection() {
        let pick = option("as-1", 2, "/holdings/acme/home");
        let (port, calls) = seq(
            list(true, "co-acme", vec![pick.clone()]),
            Selected {
                id: "as-1".into(),
                revision: 10,
                href: "/holdings/acme/home".into(),
            },
        );
        let selected = select_and_store_validated(&port, "co-acme", &pick).expect("confirmed");
        assert_eq!(selected.id, "as-1");
        assert_eq!(
            *calls.lock().expect("calls"),
            vec![("as-1".to_owned(), 2, 7)]
        );
    }

    #[test]
    fn select_and_store_validated_rejects_stale_pick_without_selecting() {
        let pick = option("as-1", 2, "/holdings/acme/home");
        let (port, calls) = seq(
            list(true, "co-acme", vec![option("as-1", 3, "/holdings/acme/home")]),
            Selected {
                id: "as-1".into(),
                revision: 10,
                href: "/holdings/acme/home".into(),
            },
        );
        assert!(matches!(
            select_and_store_validated(&port, "co-acme", &pick),
            Err(RoleError::Conflict(_))
        ));
        assert!(calls.lock().expect("calls").is_empty());
    }

    #[test]
    fn select_and_store_validated_rejects_invalid_selector_and_mismatch() {
        let pick = option("as-1", 2, "/holdings/acme/home");
        let (port, calls) = seq(
            list(true, "café", vec![pick.clone()]),
            Selected {
                id: "as-1".into(),
                revision: 10,
                href: "/holdings/acme/home".into(),
            },
        );
        assert!(matches!(
            select_and_store_validated(&port, "café", &pick),
            Err(RoleError::Malformed(_))
        ));
        assert!(calls.lock().expect("calls").is_empty());
        let (port, _) = seq(
            list(true, "co-acme", vec![pick.clone()]),
            Selected {
                id: "as-2".into(),
                revision: 10,
                href: "/holdings/acme/home".into(),
            },
        );
        assert!(matches!(
            select_and_store_validated(&port, "co-acme", &pick),
            Err(RoleError::Malformed(_))
        ));
    }

    #[test]
    fn select_and_store_validated_allows_fresh_pick_with_invalid_previous_selection() {
        let pick = option("as-1", 2, "/holdings/acme/home");
        let (port, calls) = seq(
            selected_list("co-acme", "as-1", 1, vec![pick.clone()]),
            Selected {
                id: "as-1".into(),
                revision: 10,
                href: "/holdings/acme/home".into(),
            },
        );
        let selected = select_and_store_validated(&port, "co-acme", &pick).expect("confirmed");
        assert_eq!(selected.id, "as-1");
        assert_eq!(
            *calls.lock().expect("calls"),
            vec![("as-1".to_owned(), 2, 7)]
        );
    }

    #[test]
    fn first_use_unselected_requires_genuine_no_selection_state() {
        let pick = option("as-1", 2, "/holdings/acme/home");
        let mut genuine = list(false, "co-acme", vec![pick.clone()]);
        genuine.revision = 0;
        assert!(first_use_unselected(&genuine, "co-acme"));
        assert!(!first_use_unselected(&genuine, "co-other"));
        let mut expired = genuine.clone();
        expired.revision = 7;
        assert!(!first_use_unselected(&expired, "co-acme"));
        let mut valid_none = genuine.clone();
        valid_none.valid = true;
        assert!(!first_use_unselected(&valid_none, "co-acme"));
        let mut stamped = genuine.clone();
        stamped.selected_version = 2;
        assert!(!first_use_unselected(&stamped, "co-acme"));
        let mut selected = genuine.clone();
        selected.selected = Some("as-1".to_owned());
        assert!(!first_use_unselected(&selected, "co-acme"));
        assert!(!first_use_unselected(
            &list(false, "co-acme", Vec::new()),
            "co-acme"
        ));
    }

    #[test]
    fn go_reports_validated_native_noop_and_denies_unvalidated_targets() {
        #[cfg(not(target_arch = "wasm32"))]
        assert!(go("/holdings/acme/home"));
        #[cfg(not(target_arch = "wasm32"))]
        assert!(go("/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome"));
        assert!(!go("https://evil.example/home"));
        assert!(!go("//evil.example/home"));
        assert!(!go("/holdings/acme/home?token=secret"));
        assert!(!go(""));
    }

    #[test]
    fn select_validated_denies_activation_when_readback_revokes_the_pick() {
        let pick = option("as-1", 2, "/holdings/acme/home");
        for after in [
            list(false, "co-acme", vec![pick.clone()]),
            selected_list("co-acme", "as-1", 3, vec![pick.clone()]),
            selected_list(
                "co-acme",
                "as-1",
                2,
                vec![option("as-1", 2, "/holdings/acme/branches/bangkok/home")],
            ),
            selected_list("co-other", "as-1", 2, vec![pick.clone()]),
        ] {
            let (port, calls) = seq_after(
                list(true, "co-acme", vec![pick.clone()]),
                Some(after),
                Selected {
                    id: "as-1".into(),
                    revision: 10,
                    href: "/holdings/acme/home".into(),
                },
            );
            assert!(matches!(
                select_validated(&port, "co-acme", &pick),
                Err(RoleError::Conflict(_))
            ));
            assert_eq!(calls.lock().expect("calls").len(), 1);
        }
    }

    #[test]
    fn select_validated_rejects_readback_href_mismatch() {
        let pick = option("as-1", 2, "/holdings/acme/home");
        let (port, _) = seq_after(
            list(true, "co-acme", vec![pick.clone()]),
            Some(selected_list("co-acme", "as-1", 2, vec![pick.clone()])),
            Selected {
                id: "as-1".into(),
                revision: 10,
                href: "/holdings/acme/branches/bangkok/home".into(),
            },
        );
        assert!(matches!(
            select_validated(&port, "co-acme", &pick),
            Err(RoleError::Malformed(_))
        ));
    }

    #[test]
    fn select_validated_in_scope_binds_the_current_branch() {
        let pick = option("as-1", 2, "/holdings/acme/branches/bangkok/home");
        let (port, calls) = seq(
            list(true, "co-acme", vec![pick.clone()]),
            Selected {
                id: "as-1".into(),
                revision: 10,
                href: pick.href.clone(),
            },
        );
        assert!(matches!(
            select_validated_in(&port, "co-acme", Some("new-york"), &pick),
            Err(RoleError::Conflict(_))
        ));
        assert!(calls.lock().expect("calls").is_empty());
        let (port, calls) = seq(
            list(true, "co-acme", vec![pick.clone()]),
            Selected {
                id: "as-1".into(),
                revision: 10,
                href: pick.href.clone(),
            },
        );
        assert!(select_validated_in(&port, "co-acme", Some("bangkok"), &pick).is_ok());
        assert_eq!(calls.lock().expect("calls").len(), 1);
    }
}
