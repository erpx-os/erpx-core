use std::collections::BTreeMap;
use std::fmt;
use std::future::Future;
use std::pin::Pin;

use erpx_client::legal_wire::scoped_headers;
use erpx_client::wire::{command_key, error_code, error_message, escape, valid_command_key};
use erpx_client::{Context, Transport};
use serde_json::Value;

pub type Fut<'a, T> = Pin<Box<dyn Future<Output = Result<T, CatalogError>> + Send + 'a>>;

pub const PLAN_IDS: [&str; 3] = ["infrastructure", "standard", "priority"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CatalogError {
    Invalid(String),
    Conflict(String),
    Unavailable(String),
    Forbidden,
    NotFound,
}

impl fmt::Display for CatalogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(message) | Self::Conflict(message) | Self::Unavailable(message) => {
                write!(f, "{message}")
            }
            Self::Forbidden => write!(f, "The signed-in account cannot manage catalog plans."),
            Self::NotFound => write!(f, "The billing workspace was not found."),
        }
    }
}

impl std::error::Error for CatalogError {}

pub fn retryable(error: &CatalogError) -> bool {
    matches!(error, CatalogError::Unavailable(_))
}

fn map_status(status: u16, body: &str) -> CatalogError {
    let message = error_message(body)
        .filter(|value| !value.is_empty() && value.chars().count() <= 500)
        .unwrap_or_else(|| "The billing workspace request failed. Try again.".to_owned());
    match status {
        403 => CatalogError::Forbidden,
        404 => CatalogError::NotFound,
        409 => CatalogError::Conflict(message),
        400 | 422 => CatalogError::Invalid(message),
        _ if error_code(body).as_deref() == Some("PLAN_VERSION_CONFLICT")
            || error_code(body).as_deref() == Some("VERSION_CONFLICT") =>
        {
            CatalogError::Conflict(message)
        }
        _ => CatalogError::Unavailable(message),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogPlan {
    pub id: String,
    pub revision: i64,
    pub name: String,
    pub support_satang: i64,
    pub effective_month: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogWorkspace {
    pub plans: Vec<CatalogPlan>,
    pub account_version: Option<i64>,
    pub can_manage: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviseInput {
    pub expected_version: i64,
    pub reason: String,
    pub plan_id: String,
    pub support_satang: i64,
    pub plan_revision: i64,
}

pub fn latest_plans(plans: &[CatalogPlan]) -> Vec<CatalogPlan> {
    let mut latest: BTreeMap<String, CatalogPlan> = BTreeMap::new();
    for plan in plans {
        let entry = latest.entry(plan.id.clone());
        match entry {
            std::collections::btree_map::Entry::Vacant(slot) => {
                slot.insert(plan.clone());
            }
            std::collections::btree_map::Entry::Occupied(mut slot) => {
                if plan.revision > slot.get().revision {
                    slot.insert(plan.clone());
                }
            }
        }
    }
    latest.into_values().collect()
}

pub fn latest_revision(plans: &[CatalogPlan], plan_id: &str) -> Option<i64> {
    plans
        .iter()
        .filter(|plan| plan.id == plan_id)
        .map(|plan| plan.revision)
        .max()
}

fn js_trim(value: &str) -> &str {
    value.trim_matches(|character: char| {
        matches!(character, '\u{0009}'..='\u{000d}' | '\u{0020}' | '\u{00a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
    })
}

pub fn revise_error(input: &ReviseInput) -> Option<CatalogError> {
    let invalid = |message: &str| Some(CatalogError::Invalid(message.to_owned()));
    if input.expected_version < 0 {
        return invalid("Refresh the billing workspace, then try again.");
    }
    let reason = js_trim(&input.reason);
    if reason.chars().count() < 3 || reason.chars().count() > 1000 {
        return invalid("Enter a reason with at least 3 characters before saving.");
    }
    if reason
        .chars()
        .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t'))
    {
        return invalid("Enter a reason with at least 3 characters before saving.");
    }
    if !PLAN_IDS.contains(&input.plan_id.as_str()) {
        return invalid("Choose the plan and new Support price.");
    }
    if !(0..=100_000_000).contains(&input.support_satang) {
        return invalid("Enter a Support price between 0 and 100000000 satang.");
    }
    if input.plan_id == "infrastructure" && input.support_satang != 0 {
        return Some(CatalogError::Conflict(
            "Infrastructure Only must have zero Support.".to_owned(),
        ));
    }
    if input.plan_revision < 1 {
        return invalid("Refresh the catalog plans, then review the latest price.");
    }
    None
}

pub fn revise_body(input: &ReviseInput) -> Result<String, CatalogError> {
    if let Some(error) = revise_error(input) {
        return Err(error);
    }
    Ok(serde_json::json!({
        "version": input.expected_version,
        "reason": js_trim(&input.reason),
        "planId": input.plan_id,
        "supportSatang": input.support_satang,
        "planRevision": input.plan_revision,
    })
    .to_string())
}

pub fn revise_key(input: &ReviseInput) -> String {
    command_key(
        "commercial-catalog-plan-revise",
        &[
            input.plan_id.as_str(),
            &input.plan_revision.to_string(),
            &input.support_satang.to_string(),
            &input.expected_version.to_string(),
            js_trim(&input.reason),
        ],
    )
}

pub trait CatalogPort: Send + Sync {
    fn workspace<'a>(&'a self) -> Fut<'a, CatalogWorkspace>;
    fn revise_plan<'a>(&'a self, input: &'a ReviseInput, key: &'a str) -> Fut<'a, ()>;
}

pub struct HttpCatalogPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    context_user: Option<String>,
    transport: T,
}

impl<T: Transport> HttpCatalogPort<T> {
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
            context_user: None,
            transport,
        }
    }

    pub fn with_context(mut self, context: Context) -> Self {
        self.context = Some(context);
        self
    }

    pub fn with_context_user(mut self, user_id: impl Into<String>) -> Self {
        let user_id = user_id.into();
        self.context_user = (!user_id.is_empty()
            && user_id.len() <= 256
            && user_id.chars().all(|ch| (' '..='~').contains(&ch)))
        .then_some(user_id);
        self
    }

    fn request_headers(&self) -> Result<Vec<(String, String)>, CatalogError> {
        if self.context.is_none() {
            return Err(CatalogError::Invalid(
                "Refresh the billing workspace, then try again.".to_owned(),
            ));
        }
        let mut out = scoped_headers(
            &self.headers,
            self.context.as_ref(),
            self.context_user.as_deref(),
        );
        out.retain(|(name, _)| {
            !name.eq_ignore_ascii_case("idempotency-key")
                && !name.eq_ignore_ascii_case("content-type")
        });
        Ok(out)
    }

    fn billing_url(&self, suffix: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/billing{}",
            self.base,
            escape(&self.slug),
            suffix
        )
    }

    fn check_ready(&self) -> Result<(), CatalogError> {
        if self.base.is_empty() || self.slug.is_empty() {
            return Err(CatalogError::Invalid("holding slug is required".into()));
        }
        Ok(())
    }

    fn fetch_workspace(&self) -> Result<CatalogWorkspace, CatalogError> {
        self.check_ready()?;
        let headers = self.request_headers()?;
        let reply = self
            .transport
            .get(&self.billing_url(""), &headers)
            .map_err(CatalogError::Unavailable)?;
        if !(200..300).contains(&reply.status) {
            return Err(map_status(reply.status, &reply.body));
        }
        parse_workspace(&reply.body)
    }

    fn post_revise(&self, input: &ReviseInput, key: &str) -> Result<(), CatalogError> {
        self.check_ready()?;
        if !valid_command_key(key) {
            return Err(CatalogError::Invalid(
                "Use a valid Idempotency-Key for this action.".into(),
            ));
        }
        let body = revise_body(input)?;
        let mut headers = self.request_headers()?;
        headers.push(("content-type".to_owned(), "application/json".to_owned()));
        headers.push(("idempotency-key".to_owned(), key.to_owned()));
        let reply = self
            .transport
            .post(&self.billing_url("/plans/revise"), &headers, &body)
            .map_err(CatalogError::Unavailable)?;
        if !(200..300).contains(&reply.status) {
            return Err(map_status(reply.status, &reply.body));
        }
        let root: Value = serde_json::from_str(&reply.body).map_err(|_| malformed())?;
        if root.pointer("/data/ok").and_then(Value::as_bool) != Some(true) {
            return Err(malformed());
        }
        Ok(())
    }
}

impl<T: Transport + Send + Sync> CatalogPort for HttpCatalogPort<T> {
    fn workspace<'a>(&'a self) -> Fut<'a, CatalogWorkspace> {
        Box::pin(async move { self.fetch_workspace() })
    }

    fn revise_plan<'a>(&'a self, input: &'a ReviseInput, key: &'a str) -> Fut<'a, ()> {
        Box::pin(async move { self.post_revise(input, key) })
    }
}

fn malformed() -> CatalogError {
    CatalogError::Unavailable("malformed billing workspace".into())
}

fn text_of(row: &Value, field: &str, max: usize) -> Option<String> {
    let value = row.get(field)?.as_str()?;
    if value.is_empty() || value.chars().count() > max || value.chars().any(char::is_control) {
        return None;
    }
    Some(value.to_owned())
}

fn int_of(row: &Value, field: &str) -> Option<i64> {
    row.get(field)?.as_i64()
}

fn month_ok(value: &str) -> bool {
    let chars: Vec<char> = value.chars().collect();
    chars.len() == 7
        && chars[4] == '-'
        && (chars[0] != '0'
            && chars
                .iter()
                .enumerate()
                .all(|(index, ch)| index == 4 || ch.is_ascii_digit()))
        && (1..=12).contains(&{
            let month = (chars[5] as i64 - '0' as i64) * 10 + (chars[6] as i64 - '0' as i64);
            month
        })
}

fn plan_of(row: &Value) -> Option<CatalogPlan> {
    let id = text_of(row, "id", 32)?;
    if !PLAN_IDS.contains(&id.as_str()) {
        return None;
    }
    let support_satang = int_of(row, "support_satang")?;
    if !(0..=100_000_000).contains(&support_satang) {
        return None;
    }
    let effective_month = text_of(row, "effective_month", 7)?;
    if !month_ok(&effective_month) {
        return None;
    }
    let revision = int_of(row, "revision")?;
    if revision < 1 {
        return None;
    }
    Some(CatalogPlan {
        id,
        revision,
        name: text_of(row, "name", 160)?,
        support_satang,
        effective_month,
    })
}

pub fn parse_workspace(body: &str) -> Result<CatalogWorkspace, CatalogError> {
    let root: Value = serde_json::from_str(body).map_err(|_| malformed())?;
    let data = root.get("data").ok_or_else(malformed)?;
    if data.get("sandbox").and_then(Value::as_bool) != Some(true) {
        return Err(malformed());
    }
    let context = root.get("context");
    let can_manage = context
        .and_then(|row| row.get("platform"))
        .and_then(Value::as_bool)
        == Some(true)
        && context
            .and_then(|row| row.get("role"))
            .and_then(Value::as_str)
            == Some("platform_admin");
    let account_version = match data.get("account") {
        Some(Value::Null) | None => None,
        Some(row) => {
            let version = int_of(row, "version").filter(|value| *value >= 0);
            Some(version.ok_or_else(malformed)?)
        }
    };
    let raw_plans = data
        .get("plans")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if raw_plans.len() > 500 {
        return Err(malformed());
    }
    let mut plans = Vec::with_capacity(raw_plans.len());
    for row in raw_plans {
        plans.push(plan_of(row).ok_or_else(malformed)?);
    }
    Ok(CatalogWorkspace {
        plans,
        account_version,
        can_manage,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_client::TransportResponse;
    use std::sync::Mutex;

    fn input() -> ReviseInput {
        ReviseInput {
            expected_version: 3,
            reason: "Independent reviewed plan revision".to_owned(),
            plan_id: "priority".to_owned(),
            support_satang: 180_000,
            plan_revision: 1,
        }
    }

    fn plan(id: &str, revision: i64, support_satang: i64) -> CatalogPlan {
        CatalogPlan {
            id: id.to_owned(),
            revision,
            name: id.to_owned(),
            support_satang,
            effective_month: "2026-01".to_owned(),
        }
    }

    struct Stub {
        calls: Mutex<Vec<(String, String, Vec<(String, String)>, String)>>,
        get_body: String,
        post_status: u16,
        post_body: String,
    }

    impl Stub {
        fn workspace_body() -> String {
            serde_json::json!({
                "data": {
                    "sandbox": true,
                    "account": {"version": 3},
                    "plans": [
                        {"id": "priority", "revision": 1, "name": "Priority", "support_satang": 150000, "effective_month": "2026-01"},
                        {"id": "priority", "revision": 2, "name": "Priority", "support_satang": 180000, "effective_month": "2026-02"},
                        {"id": "infrastructure", "revision": 1, "name": "Infrastructure Only", "support_satang": 0, "effective_month": "2026-01"}
                    ]
                },
                "context": {"platform": true, "role": "platform_admin", "holdingId": "h1"}
            })
            .to_string()
        }
    }

    impl Transport for Stub {
        fn get(
            &self,
            url: &str,
            headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.calls.lock().unwrap().push((
                "GET".into(),
                url.to_owned(),
                headers.to_vec(),
                String::new(),
            ));
            Ok(TransportResponse {
                status: 200,
                body: self.get_body.clone(),
            })
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.calls.lock().unwrap().push((
                "POST".into(),
                url.to_owned(),
                headers.to_vec(),
                body.to_owned(),
            ));
            Ok(TransportResponse {
                status: self.post_status,
                body: self.post_body.clone(),
            })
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

    fn stub() -> Stub {
        Stub {
            calls: Mutex::new(Vec::new()),
            get_body: Stub::workspace_body(),
            post_status: 200,
            post_body: "{\"data\":{\"ok\":true},\"context\":{}}".to_owned(),
        }
    }

    fn context(company: &str) -> Context {
        Context::new(company, "assignment-1", 1, 1, None, None).unwrap()
    }

    fn header(
        call: &(String, String, Vec<(String, String)>, String),
        name: &str,
    ) -> Option<String> {
        call.2
            .iter()
            .find(|(seen, _)| seen.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.clone())
    }

    fn count(call: &(String, String, Vec<(String, String)>, String), name: &str) -> usize {
        call.2
            .iter()
            .filter(|(seen, _)| seen.eq_ignore_ascii_case(name))
            .count()
    }

    fn stale_headers() -> Vec<(String, String)> {
        vec![
            ("x-erpx-context-company".to_owned(), "stale-co".to_owned()),
            ("X-ERPX-CONTEXT-COMPANY".to_owned(), "stale-co-2".to_owned()),
            ("x-erpx-context-user".to_owned(), "stale-user".to_owned()),
            (
                "x-erpx-context-record".to_owned(),
                "stale-record".to_owned(),
            ),
            ("origin".to_owned(), "https://acme.example.test".to_owned()),
        ]
    }

    #[test]
    fn revise_body_matches_native_contract() {
        let body: Value = serde_json::from_str(&revise_body(&input()).unwrap()).unwrap();
        assert_eq!(body["version"], 3);
        assert_eq!(body["planId"], "priority");
        assert_eq!(body["supportSatang"], 180_000);
        assert_eq!(body["planRevision"], 1);
    }

    #[test]
    fn revise_rejects_infrastructure_support_and_short_reason() {
        let mut bad = input();
        bad.plan_id = "infrastructure".into();
        bad.support_satang = 100;
        assert!(matches!(revise_body(&bad), Err(CatalogError::Conflict(_))));
        let mut short = input();
        short.reason = "no".into();
        assert!(matches!(revise_body(&short), Err(CatalogError::Invalid(_))));
        let mut stale = input();
        stale.plan_revision = 0;
        assert!(matches!(revise_body(&stale), Err(CatalogError::Invalid(_))));
    }

    #[test]
    fn revise_reason_matches_server_trim_and_controls() {
        let mut bom_short = input();
        bom_short.reason = "\u{feff}ab".into();
        assert!(matches!(
            revise_body(&bom_short),
            Err(CatalogError::Invalid(_))
        ));
        let mut bom_limit = input();
        bom_limit.reason = format!("\u{feff}{}", "a".repeat(1000));
        assert!(revise_body(&bom_limit).is_ok());
        let mut carriage = input();
        carriage.reason = "abc\rdef".into();
        assert!(revise_body(&carriage).is_ok());
    }

    #[test]
    fn revise_key_is_deterministic_and_valid() {
        let first = revise_key(&input());
        assert_eq!(first, revise_key(&input()));
        assert!(valid_command_key(&first));
    }

    #[test]
    fn map_status_classifies_validation_conflict_and_unavailable() {
        let body = "{\"error\":{\"code\":\"REQUEST_INVALID\",\"message\":\"bad input\"}}";
        assert!(matches!(
            map_status(422, body),
            CatalogError::Invalid(ref message) if message.as_str() == "bad input"
        ));
        assert!(matches!(map_status(400, body), CatalogError::Invalid(_)));
        assert!(matches!(map_status(409, body), CatalogError::Conflict(_)));
        assert!(matches!(map_status(403, body), CatalogError::Forbidden));
        assert!(matches!(map_status(404, body), CatalogError::NotFound));
        assert!(matches!(
            map_status(503, body),
            CatalogError::Unavailable(_)
        ));
        assert!(!retryable(&map_status(422, body)));
        assert!(retryable(&map_status(503, body)));
    }

    #[test]
    fn latest_plans_keep_highest_revision_per_plan() {
        let plans = vec![
            plan("priority", 1, 150_000),
            plan("priority", 2, 180_000),
            plan("standard", 1, 90_000),
        ];
        let latest = latest_plans(&plans);
        assert_eq!(latest.len(), 2);
        assert_eq!(latest_revision(&plans, "priority"), Some(2));
        assert_eq!(latest_revision(&plans, "missing"), None);
    }

    #[test]
    fn parse_workspace_reads_plans_version_and_manage_flag() {
        let workspace = parse_workspace(&Stub::workspace_body()).unwrap();
        assert!(workspace.can_manage);
        assert_eq!(workspace.account_version, Some(3));
        assert_eq!(workspace.plans.len(), 3);
        assert_eq!(latest_revision(&workspace.plans, "priority"), Some(2));
    }

    #[test]
    fn parse_workspace_account_null_is_readable_without_version() {
        let body = Stub::workspace_body().replace("{\"version\":3}", "null");
        let workspace = parse_workspace(&body).unwrap();
        assert!(workspace.can_manage);
        assert_eq!(workspace.account_version, None);
        assert_eq!(workspace.plans.len(), 3);
        let missing_version = Stub::workspace_body().replace("{\"version\":3}", "{}");
        assert!(matches!(
            parse_workspace(&missing_version),
            Err(CatalogError::Unavailable(_))
        ));
    }

    #[test]
    fn http_port_posts_revise_to_native_route_with_key() {
        let port = HttpCatalogPort::new(
            "https://acme.example.test/",
            "acme",
            vec![("origin".into(), "https://acme.example.test".into())],
            stub(),
        )
        .with_context(context("co-acme"));
        let key = revise_key(&input());
        port.post_revise(&input(), &key).unwrap();
        let calls = port.transport.calls.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(
            calls[0].1,
            "https://acme.example.test/api/v1/holdings/acme/billing/plans/revise"
        );
        assert!(calls[0].2.iter().any(|(name, value)| {
            name.eq_ignore_ascii_case("idempotency-key") && value == &key
        }));
        assert!(
            calls[0]
                .2
                .iter()
                .any(|(name, value)| name == "content-type" && value == "application/json")
        );
        let body: Value = serde_json::from_str(&calls[0].3).unwrap();
        assert_eq!(body["supportSatang"], 180_000);
        assert_eq!(
            header(&calls[0], "x-erpx-context-company").as_deref(),
            Some("co-acme")
        );
    }

    #[test]
    fn http_port_stamps_held_company_on_get_and_replaces_stale_scope() {
        let port = HttpCatalogPort::new(
            "https://acme.example.test/",
            "acme",
            stale_headers(),
            stub(),
        )
        .with_context(context("co-acme"))
        .with_context_user("user-1");
        port.fetch_workspace().unwrap();
        let key = revise_key(&input());
        port.post_revise(&input(), &key).unwrap();
        let calls = port.transport.calls.lock().unwrap();
        assert_eq!(calls.len(), 2);
        for call in calls.iter() {
            assert_eq!(count(call, "x-erpx-context-company"), 1);
            assert_eq!(
                header(call, "x-erpx-context-company").as_deref(),
                Some("co-acme")
            );
            assert_eq!(
                header(call, "x-erpx-context-assignment").as_deref(),
                Some("assignment-1")
            );
            assert_eq!(
                header(call, "x-erpx-context-user").as_deref(),
                Some("user-1")
            );
            assert_eq!(count(call, "x-erpx-context-record"), 0);
            assert_eq!(
                header(call, "origin").as_deref(),
                Some("https://acme.example.test")
            );
        }
        assert_eq!(count(&calls[0], "idempotency-key"), 0);
        assert_eq!(count(&calls[1], "idempotency-key"), 1);
    }

    #[test]
    fn http_port_without_context_fails_closed_without_http() {
        let port = HttpCatalogPort::new(
            "https://acme.example.test/",
            "acme",
            stale_headers(),
            stub(),
        );
        let key = revise_key(&input());
        assert!(matches!(
            port.fetch_workspace(),
            Err(CatalogError::Invalid(_))
        ));
        assert!(matches!(
            port.post_revise(&input(), &key),
            Err(CatalogError::Invalid(_))
        ));
        assert!(port.transport.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn http_port_scope_switch_stamps_only_the_new_company() {
        for (held, other) in [("co-a", "co-b"), ("co-b", "co-a")] {
            let port = HttpCatalogPort::new(
                "https://acme.example.test/",
                "acme",
                stale_headers(),
                stub(),
            )
            .with_context(context(held));
            port.fetch_workspace().unwrap();
            let calls = port.transport.calls.lock().unwrap();
            assert_eq!(count(&calls[0], "x-erpx-context-company"), 1);
            assert_eq!(
                header(&calls[0], "x-erpx-context-company").as_deref(),
                Some(held)
            );
            assert_ne!(
                header(&calls[0], "x-erpx-context-company").as_deref(),
                Some(other)
            );
        }
    }

    #[test]
    fn http_port_drops_invalid_context_user_and_keeps_company() {
        for rejected in ["", "user\u{1}", "user\n1"] {
            let port = HttpCatalogPort::new(
                "https://acme.example.test/",
                "acme",
                stale_headers(),
                stub(),
            )
            .with_context(context("co-acme"))
            .with_context_user(rejected);
            port.fetch_workspace().unwrap();
            let calls = port.transport.calls.lock().unwrap();
            assert_eq!(count(&calls[0], "x-erpx-context-user"), 0);
            assert_eq!(
                header(&calls[0], "x-erpx-context-company").as_deref(),
                Some("co-acme")
            );
        }
    }
}
