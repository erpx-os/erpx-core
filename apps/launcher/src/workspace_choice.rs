use std::fmt;
use std::sync::Arc;

use erpx_client::wire::{error_code, error_message, escape};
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

fn parse_choices(data: &Value) -> Vec<WorkspaceChoice> {
    let mut choices = Vec::new();
    if let Some(rows) = data.get("workspaces").and_then(Value::as_array) {
        for row in rows {
            let key = text_of(row, "key");
            if key.is_empty() {
                continue;
            }
            choices.push(WorkspaceChoice {
                key,
                label: text_of(row, "label"),
                kind: text_of(row, "kind"),
                holding: text_of(row, "holding"),
                company: text_of(row, "company"),
                workspace: text_of(row, "workspace"),
                branch: row
                    .get("branch")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                product: text_of(row, "productId"),
                company_id: text_of(row, "companyId"),
                target: text_of(row, "target"),
                scope: scope_key(row),
            });
        }
    }
    choices
}

fn parse_preview(data: &Value) -> Preview {
    let mut roles = Vec::new();
    if let Some(rows) = data.get("roles").and_then(Value::as_array) {
        for row in rows {
            let id = text_of(row, "id");
            if id.is_empty() {
                continue;
            }
            let version = match row.get("version") {
                Some(Value::Number(number)) => number.to_string(),
                Some(Value::String(text)) => text.clone(),
                _ => String::new(),
            };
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

fn branch_ok(choice: &WorkspaceChoice, want: Option<&str>) -> bool {
    let raw = choice.scope.split(':').nth(2).unwrap_or_default().trim();
    if raw.is_empty() {
        return true;
    }
    erpx_client::slug(raw) && want == Some(raw)
}

pub fn choice_item(choice: &WorkspaceChoice) -> Option<erpx_ui::NavItem> {
    let label = choice.label.trim();
    let label = if label.is_empty() {
        choice.product.trim()
    } else {
        label
    };
    if choice.key.trim().is_empty()
        || choice.key.chars().count() > erpx_ui::MAX_NAV_TEXT
        || label.is_empty()
        || label.chars().count() > erpx_ui::MAX_NAV_TEXT
        || choice.company_id.trim().is_empty()
        || !erpx_ui::safe_nav_href(&choice.target)
    {
        return None;
    }
    Some(erpx_ui::NavItem::new(
        choice.key.clone(),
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
    erpx_ui::NavScope::new(
        user?.to_owned(),
        company.to_owned(),
        branch.map(str::to_owned),
        role?.to_owned(),
    )
}

pub fn recovery_choices(choices: &[WorkspaceChoice]) -> Vec<WorkspaceChoice> {
    choices
        .iter()
        .filter(|choice| choice_item(choice).is_some())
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
    let items: Vec<erpx_ui::NavItem> = choices
        .iter()
        .filter(|choice| {
            choice.company_id == scope.company() && branch_ok(choice, scope.branch())
        })
        .filter_map(choice_item)
        .collect();
    let shown = match erpx_ui::NavState::new(
        scope.clone(),
        items,
        grant.clone(),
        None,
        now_ms,
    ) {
        Ok(state) => state.visible_ids(now_ms),
        Err(_) => Vec::new(),
    };
    choices
        .iter()
        .filter(|choice| {
            if choice.company_id == scope.company() {
                branch_ok(choice, scope.branch()) && shown.contains(&choice.key)
            } else {
                choice_item(choice).is_some()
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

#[cfg(test)]
mod tests {
    use super::{
        ChoiceError, ChoicePort, HttpChoicePort, WorkspaceChoice, direct_open, direct_open_for,
        go_to, live_scope, open_path, recovery_choices, visible_choices,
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
        let preview = port.preview("https://x.test/launch?a=1&b=2").expect("preview");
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
    fn direct_open_needs_one_scope_one_company_and_one_feed() {
        let sole = vec![choice("apps", "co-acme", "holding:acme::", "/holdings/acme/home")];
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
            choice("sales", "co-acme", "branch:acme:main:", "/holdings/acme/sales"),
        ];
        assert_eq!(direct_open(&two_scopes, false), None);
        let two_companies = vec![
            choice("apps", "co-acme", "holding:acme::", "/holdings/acme/home"),
            choice("sales", "co-other", "holding:acme::", "/holdings/acme/sales"),
        ];
        assert_eq!(direct_open(&two_companies, false), None);
        let no_feed = vec![choice("sales", "co-acme", "holding:acme::", "/holdings/acme/sales")];
        assert_eq!(direct_open(&no_feed, false), None);
        assert_eq!(direct_open(&[], false), None);
    }

    #[test]
    fn open_path_rejects_open_redirect_targets() {
        let evil = choice("apps", "co-acme", "holding:acme::", "//evil.example/x");
        assert_eq!(
            open_path(&evil),
            "/launch?companyId=co-acme&next=%2F"
        );
    }

    const NOW: i64 = 1_700_000_000_000;

    fn scope() -> erpx_ui::NavScope {
        erpx_ui::NavScope::new(
            "u-1",
            "co-acme",
            Some("bangkok".to_owned()),
            "manager",
        )
        .expect("scope")
    }

    fn grant() -> erpx_ui::NavGrant {
        erpx_ui::NavGrant::live(Vec::new())
    }

    #[test]
    fn live_scope_needs_user_role_and_slug_branch() {
        assert!(live_scope(None, "co-acme", None, Some("manager")).is_none());
        assert!(live_scope(Some("u-1"), "co-acme", None, None).is_none());
        assert!(live_scope(
            Some("u-1"),
            "co-acme",
            Some("Bad Branch"),
            Some("manager")
        )
        .is_none());
        let ok = live_scope(
            Some("u-1"),
            "co-acme",
            Some("bangkok"),
            Some("manager"),
        )
        .expect("scope");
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
        assert_eq!(visible_choices(&rows, &scope(), &grant(), NOW), vec![good.clone()]);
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
        let other = choice("sales", "co-other", "holding:acme::", "/holdings/acme/sales");
        let evil = choice("sales", "co-other", "holding:acme::", "//evil.example/x");
        let no_company = choice("sales", "", "holding:acme::", "/holdings/acme/sales");
        let rows = vec![good.clone(), evil, other.clone(), no_company];
        assert_eq!(recovery_choices(&rows), vec![good, other]);
        assert!(!go_to(&rows[1]));
    }

    #[test]
    fn visible_choices_keep_safe_switch_targets_in_other_companies() {
        let mine = choice("apps", "co-acme", "holding:acme::", "/holdings/acme/home");
        let other = choice("sales", "co-other", "holding:acme::", "/holdings/acme/sales");
        let other_evil = choice("sales", "co-other", "holding:acme::", "//evil.example/x");
        let rows = vec![mine.clone(), other.clone(), other_evil];
        assert_eq!(
            visible_choices(&rows, &scope(), &grant(), NOW),
            vec![mine, other]
        );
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
        let other_sole = choice(
            "apps",
            "co-other",
            "holding:acme::",
            "/holdings/acme/home",
        );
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
}
