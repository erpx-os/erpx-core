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
        if self.slug.is_empty() {
            return Err(RoleError::Malformed("holding slug is required".into()));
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
        if self.slug.is_empty() {
            return Err(RoleError::Malformed("holding slug is required".into()));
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
        if reply.status == 409 {
            return Err(RoleError::Conflict(message_of(&reply.body)));
        }
        if !(200..300).contains(&reply.status) {
            return Err(fail(reply.status, &reply.body));
        }
        parse_selected(&reply.body)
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
    if let Some(rows) = data.get("options").and_then(Value::as_array) {
        for row in rows {
            let id = text_of(row, "id");
            if id.is_empty() {
                continue;
            }
            options.push(RoleOption {
                id,
                version: row.get("version").and_then(Value::as_i64).unwrap_or(0),
                label: text_of(row, "label"),
                href: text_of(row, "href"),
            });
        }
    }
    Ok(RoleList {
        options,
        revision: data.get("revision").and_then(Value::as_i64).unwrap_or(0),
        selected: data
            .get("assignmentId")
            .and_then(Value::as_str)
            .map(str::to_owned),
        valid: data.get("valid").and_then(Value::as_bool).unwrap_or(false),
        company: text_of(&data, "companyId"),
    })
}

fn parse_selected(body: &str) -> Result<Selected, RoleError> {
    let data = data_of(body)?;
    Ok(Selected {
        id: text_of(&data, "assignmentId"),
        revision: data.get("revision").and_then(Value::as_i64).unwrap_or(0),
        href: text_of(&data, "href"),
    })
}

pub fn launch_path(company: &str, next: &str) -> String {
    let next = if erpx_ui::valid_return_path(next) {
        next
    } else {
        "/"
    };
    format!(
        "/launch?companyId={}&next={}",
        escape(company),
        escape(next)
    )
}

pub fn option_ok(option: &RoleOption) -> bool {
    !option.id.trim().is_empty()
        && option.id.chars().count() <= erpx_ui::MAX_NAV_TEXT
        && !option.label.trim().is_empty()
        && option.label.chars().count() <= erpx_ui::MAX_NAV_TEXT
        && erpx_ui::safe_nav_href(&option.href)
}

pub fn roles_revoked(list: &RoleList, company: &str) -> bool {
    !list.valid
        || list.company.trim().is_empty()
        || company.trim().is_empty()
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
        .any(|option| option.id == pick.id && option.version == pick.version)
}

pub fn go(path: &str) -> bool {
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
        HttpRolePort, RoleError, RoleList, RoleOption, RolePort, Selected, launch_path,
        pick_still_valid, roles_revoked, visible_options,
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

    fn option(id: &str, version: i64, href: &str) -> RoleOption {
        RoleOption {
            id: id.to_owned(),
            version,
            label: id.to_owned(),
            href: href.to_owned(),
        }
    }

    fn list(valid: bool, company: &str, options: Vec<RoleOption>) -> RoleList {
        RoleList {
            options,
            revision: 7,
            selected: None,
            valid,
            company: company.to_owned(),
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
}
