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
        parse_list(&reply.body)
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

fn parse_list(body: &str) -> Result<RoleList, RoleError> {
    let data = data_of(body)?;
    let mut options = Vec::new();
    let mut seen: HashSet<(String, i64)> = HashSet::new();
    if let Some(rows) = data.get("options").and_then(Value::as_array) {
        for row in rows {
            let id = text_of(row, "id");
            let version = row.get("version").and_then(Value::as_i64).unwrap_or(0);
            if id.is_empty() || !seen.insert((id.clone(), version)) {
                continue;
            }
            options.push(RoleOption {
                id,
                version,
                label: text_of(row, "label"),
                href: text_of(row, "href"),
            });
        }
    }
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
            && !list.company.trim().is_empty()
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
    if !erpx_ui::safe_nav_href(&href) {
        return Err(RoleError::Malformed("selected href is unsafe".into()));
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
                        b'a'..=b'f' => Some(b - b'A' + 10),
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

fn launch_slug(next: &str) -> Option<String> {
    let path = next.split(['?', '#']).next().unwrap_or(next);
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
        .trim()
        .trim_start_matches('?')
        .trim()
        .to_ascii_lowercase()
}

fn param_denied(value: &str) -> bool {
    let mut parts: Vec<&str> = Vec::new();
    if let Some((_, query)) = value.split_once('?') {
        parts.push(query.split('#').next().unwrap_or(query));
    }
    if let Some((_, fragment)) = value.split_once('#') {
        parts.push(fragment.split('?').last().unwrap_or(fragment));
    }
    parts
        .iter()
        .flat_map(|part| part.split(['&', ';']))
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
}

fn loop_path(value: &str) -> bool {
    let path = value.split(['?', '#']).next().unwrap_or(value);
    let Some(decoded) = pct_decode(path) else {
        return true;
    };
    decoded
        .split('/')
        .any(|segment| segment == "launch" || segment == "choose-work-role")
}

fn scope_ok(next: &str) -> bool {
    let path = next.split(['?', '#']).next().unwrap_or(next);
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
    if path.split('/').any(|segment| {
        pct_decode(segment).is_some_and(|decoded| decoded == "." || decoded == "..")
    }) {
        return false;
    }
    let mut segments = path.split('/');
    if segments.next() != Some("") || segments.next() != Some("holdings") {
        return false;
    }
    segments.next().is_some_and(|slug| !slug.is_empty())
}

fn safe_next(next: &str) -> Option<String> {
    if erpx_ui::valid_return_path(next)
        && target_ok(next)
        && scope_ok(next)
        && !loop_path(next)
        && !param_denied(next)
    {
        return Some(next.to_owned());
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
    let next = safe_next(next).unwrap_or_else(|| "/".to_owned());
    format!(
        "/launch?companyId={}&next={}",
        escape(company),
        escape(&next)
    )
}

fn home_covers(home: &str, want: &str) -> bool {
    let home_path = home.split(['?', '#']).next().unwrap_or(home);
    let want_path = want.split(['?', '#']).next().unwrap_or(want);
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
        Some(want) if home_covers(&home, &want) => launch_path(company, &want),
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
}

pub fn roles_revoked(list: &RoleList, company: &str) -> bool {
    !list.valid
        || !company_ok(&list.company)
        || !company_ok(company)
        || list.company != company
}

pub fn visible_options(list: &RoleList, company: &str) -> Vec<RoleOption> {
    if roles_revoked(list, company) {
        return Vec::new();
    }
    list.options.iter().filter(|option| option_ok(option)).cloned().collect()
}

pub fn pick_still_valid(
    list: &RoleList,
    company: &str,
    pick: Option<&RoleOption>,
) -> bool {
    let Some(pick) = pick else {
        return false;
    };
    visible_options(list, company)
        .iter()
        .any(|option| option == pick)
}

pub fn current_option(list: &RoleList, company: &str) -> Option<RoleOption> {
    let selected = list.selected.as_deref()?;
    visible_options(list, company)
        .into_iter()
        .find(|option| option.id == selected && option.version == list.selected_version)
}

pub fn is_current(list: &RoleList, company: &str, option: &RoleOption) -> bool {
    current_option(list, company).as_ref() == Some(option)
}

pub fn selected_still_valid(list: &RoleList, company: &str) -> bool {
    current_option(list, company).is_some()
}

fn go_target_ok(path: &str) -> bool {
    erpx_ui::valid_return_path(path)
        && (path == "/"
            || path.starts_with("/launch?")
            || path.starts_with("/choose-work-role?")
            || (target_ok(path) && scope_ok(path) && !loop_path(path) && !param_denied(path)))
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
        let _ = path;
        false
    }
}

#[cfg(test)]
mod tests {
    use super::{
        HttpRolePort, RoleError, RoleList, RoleOption, RolePort, Selected, current_option,
        go_target_ok, is_current, landing_path, launch_path, pick_still_valid, reentry_path,
        role_query,
        roles_revoked,
        selected_still_valid, visible_options,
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
    fn launch_path_drops_malformed_branch_and_loop_segments_to_holding_home() {
        let home = "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome";
        for next in [
            "/holdings/acme/branches/main%2Fevil/home",
            "/holdings/acme/branches/main%5Cevil/home",
            "/holdings/acme/branches/%zz/home",
            "/holdings/acme/branches",
            "/holdings/acme/launch",
            "/holdings/acme/choose-work-role",
            "/holdings/acme/branches/launch/home",
        ] {
            assert_eq!(launch_path("co-acme", next), home, "{next}");
        }
        assert_eq!(
            launch_path(
                "co-acme",
                "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome"
            ),
            "/launch?companyId=co-acme&next=%2F"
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
            "/launch?companyId=co1&next=%2Fholdings%2Facme%2Fhome",
            "/choose-work-role?companyId=co1&next=%2Fholdings%2Facme%2Fhome",
            "/",
        ] {
            assert_eq!(reentry_path("co1", next), None, "{next}");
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
        assert!(visible_options(&list(false, "co-acme", rows()), "co-acme").is_empty());
        assert!(visible_options(&list(true, "co-other", rows()), "co-acme").is_empty());
        assert!(visible_options(&list(true, "", rows()), "co-acme").is_empty());
        assert!(visible_options(&list(true, "co-acme", rows()), "").is_empty());
        assert!(visible_options(&list(true, " ", rows()), "co-acme").is_empty());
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
        assert!(!pick_still_valid(&invalid, "co-acme", Some(&pick)));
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
    fn same_label_other_branch_alias_does_not_satisfy_exact_pick_or_selected() {
        let (p, _) = port(Fake::reply(
            200,
            r#"{"data":{"valid":true,"revision":9,"assignmentId":"as-2","assignmentVersion":2,"companyId":"co-acme","options":[{"id":"as-1","version":2,"label":"Manager","href":"/holdings/acme/branches/bangkok/home"},{"id":"as-2","version":2,"label":"Manager","href":"/holdings/acme/branches/new-york/home"},{"id":"as-3","version":2,"label":"Manager","href":"/holdings/acme/branches/bangkok/departments/operations/home"}]}}"#,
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
            r#"{"data":{"valid":true,"revision":10,"assignmentId":"as-1","assignmentVersion":2,"companyId":"co-acme","options":[{"id":"as-1","version":2,"label":"Manager","href":"/holdings/acme/home"},{"id":"as-1","version":3,"label":"Manager","href":"/holdings/acme/branches/bangkok/home"}]}}"#,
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
            r#"{"data":{"valid":true,"revision":9,"assignmentId":"as-1","assignmentVersion":2,"companyId":"co-acme","options":[{"id":"as-1","version":2,"label":"Manager","href":"/holdings/acme/home"},{"id":"as-1","version":2,"label":"Alias","href":"/holdings/acme/branches/other/home"},{"id":"as-3","version":0,"label":"Unstamped","href":"/holdings/acme/home"}]}}"#,
        ));
        let list = port.list().expect("list");
        assert_eq!(list.options.len(), 2);
        let shown = visible_options(&list, "co-acme");
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].label, "Manager");
    }

    #[test]
    fn go_target_denies_every_external_return() {
        for path in [
            "/",
            "/launch?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome",
            "/choose-work-role?companyId=co-acme&next=%2Fholdings%2Facme%2Fhome&notice=access-changed",
            "/holdings/acme/home",
            "/holdings/acme/branches/main/home?x=1",
        ] {
            assert!(go_target_ok(path), "{path}");
        }
        for path in [
            "https://evil.example/home",
            "//evil.example/home",
            "/%2f%2fevil.example/home",
            "/\\evil.example/home",
            "javascript:alert(1)",
            "/launch",
            "/holdings/acme/launch",
            "/holdings/acme/home?companyId=co-other",
            "/holdings/acme/home?token=secret",
            "/holdings/acme/home?accessToken=secret",
            "/holdings/acme/home?sessionId=secret",
            "/holdings/acme/branches/%zz/home",
            "",
        ] {
            assert!(!go_target_ok(path), "{path}");
        }
    }
}
