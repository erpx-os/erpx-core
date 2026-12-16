//! Owner-local axum ingress for `GET .../people/explorer-detail`. Route
//! zod bounds, tab gating and the `{data: ...}` envelope mirror the retired
//! Next route and `peopleExplorerDetail`; selection SQL lives in
//! `postgres` and the detail aggregate is a composition port.

use super::application::{ExplorerDetailPort, ExplorerSelectionRead};
use super::domain::{
    ExplorerActor, ExplorerTarget, SelectionKind, configuration_invalid, invalid_selection,
    item_not_found, not_found, people_explorer_tabs, tab_forbidden, unavailable, valid_change,
    valid_id, valid_slug,
};
use super::postgres::PgExplorerSelectionRead;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, routing::get, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_PERMISSIONS: HeaderName = HeaderName::from_static("x-erpx-context-permissions");
const WORKSPACE_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const WORKSPACE_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");
const CONTEXT_ROLE: HeaderName = HeaderName::from_static("x-erpx-context-role");
const CONTEXT_ASSIGNMENT_SCOPE: HeaderName =
    HeaderName::from_static("x-erpx-context-assignment-scope");
const CONTEXT_SCOPE_KIND: HeaderName = HeaderName::from_static("x-erpx-context-scope-kind");
const CONTEXT_BETA: HeaderName = HeaderName::from_static("x-erpx-context-beta");
const CONTEXT_MODULES: HeaderName = HeaderName::from_static("x-erpx-context-modules");
const CONTEXT_SESSION: HeaderName = HeaderName::from_static("x-erpx-context-session");
const CONTEXT_HOLDING_NAME: HeaderName = HeaderName::from_static("x-erpx-holding-name");


/// Everything the owner needs to serve explorer-detail. Composition injects
/// the selection reader (Pg) and the detail aggregate port.
pub struct ExplorerPorts {
    pub selection: Arc<dyn ExplorerSelectionRead>,
    pub detail: Arc<dyn ExplorerDetailPort>,
}

impl ExplorerPorts {
    pub fn with_pg(pool: DatabasePool, detail: Arc<dyn ExplorerDetailPort>) -> Arc<Self> {
        Arc::new(Self {
            selection: Arc::new(PgExplorerSelectionRead::new(pool)),
            detail,
        })
    }
}

struct AppState {
    targets: BTreeMap<(String, String), Arc<ExplorerPorts>>,
}

fn status(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn error_response(error: BusinessError) -> Response {
    (
        status(error.kind),
        Json(json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn unique(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid_selection());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid_selection()))
        .transpose()
}

fn required(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    let value = unique(headers, name)?
        .filter(|v| valid_id(v))
        .ok_or_else(invalid_selection)?;
    Ok(value.to_owned())
}

fn actor(headers: &HeaderMap, holding_slug: &str) -> Result<ExplorerActor, BusinessError> {
    let permissions = unique(headers, CONTEXT_PERMISSIONS)?
        .map(|raw| {
            raw.split(',')
                .map(|p| p.trim().to_owned())
                .filter(|p| !p.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let modules = unique(headers, CONTEXT_MODULES)?
        .map(|raw| {
            raw.split(',')
                .map(|p| p.trim().to_owned())
                .filter(|p| !p.is_empty())
                .collect()
        })
        .unwrap_or_default();
    // W2: scope kinds are bounded enums (slice-B
    // `valid_assignment_scope`); an unlisted value reads as absent
    // (fail-closed), never a guessed holding scope.
    let assignment_scope = unique(headers, CONTEXT_ASSIGNMENT_SCOPE)?
        .filter(|value| matches!(*value, "holding" | "branch" | "department"))
        .map(str::to_owned);
    let scope_kind = unique(headers, CONTEXT_SCOPE_KIND)?
        .filter(|value| matches!(*value, "holding" | "branch" | "department"))
        .map(str::to_owned);
    // W3: only an exact true|false renders a verdict; anything else
    // (or an absent header) stays unknown for the administration leg.
    let beta = match unique(headers, CONTEXT_BETA)? {
        Some("true") => Some(true),
        Some("false") => Some(false),
        _ => None,
    };
    Ok(ExplorerActor {
        company_id: required(headers, CONTEXT_COMPANY)?,
        user_id: required(headers, CONTEXT_USER)?,
        assignment_id: required(headers, CONTEXT_ASSIGNMENT)?,
        role: unique(headers, CONTEXT_ROLE)?
            .filter(|value| valid_id(value))
            .map(str::to_owned),
        assignment_scope,
        scope_kind,
        beta,
        modules,
        session_id: unique(headers, CONTEXT_SESSION)?
            .filter(|value| valid_id(value))
            .map(str::to_owned),
        holding_name: unique(headers, CONTEXT_HOLDING_NAME)?
            .filter(|value| !value.trim().is_empty())
            .map(str::to_owned),
        permissions,
        branch_id: unique(headers, WORKSPACE_BRANCH)?
            .filter(|value| valid_id(value))
            .map(str::to_owned),
        department_id: unique(headers, WORKSPACE_DEPARTMENT)?
            .filter(|value| valid_id(value))
            .map(str::to_owned),
        holding_slug: holding_slug.to_owned(),
    })
}


fn configure(
    entries: impl IntoIterator<Item = (ExplorerTarget, Arc<ExplorerPorts>)>,
) -> Result<BTreeMap<(String, String), Arc<ExplorerPorts>>, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, ports) in entries {
        if target.host.is_empty()
            || target.host.len() > 253
            || !valid_slug(&target.holding_slug)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), ports)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(configured)
}

fn finish(targets: BTreeMap<(String, String), Arc<ExplorerPorts>>) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/people/explorer-detail",
            get(detail),
        )
        .with_state(Arc::new(AppState { targets }))
}

/// Router for the lead to mount on the private native People Payroll axum
/// service. Each target carries its selection reader and detail port.
pub fn router(targets: Vec<(ExplorerTarget, Arc<ExplorerPorts>)>) -> Result<Router, BusinessError> {
    Ok(finish(configure(targets)?))
}

/// Reader-injection path used by owner-local contract tests.
pub fn router_with_ports(
    targets: Vec<(ExplorerTarget, Arc<ExplorerPorts>)>,
) -> Result<Router, BusinessError> {
    router(targets)
}

fn ports_for<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a Arc<ExplorerPorts>, BusinessError> {
    let host = unique(headers, header::HOST)?
        .filter(|host| !host.is_empty() && host.len() <= 253)
        .ok_or_else(not_found)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(not_found)
}

fn ok(data: Value) -> Response {
    let mut envelope = json!({"data": data});
    erpx_records_server::public::native_r3_self_service_summary::canonical_destination_links(
        &mut envelope,
    );
    let mut response = (StatusCode::OK, Json(envelope)).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hex = |at: usize| -> Option<u8> {
                    let digit = |byte: u8| -> Option<u8> {
                        match byte {
                            b'0'..=b'9' => Some(byte - b'0'),
                            b'a'..=b'f' => Some(byte - b'a' + 10),
                            b'A'..=b'F' => Some(byte - b'A' + 10),
                            _ => None,
                        }
                    };
                    Some(digit(bytes[at])? * 16 + digit(bytes[at + 1])?)
                };
                match hex(index + 1) {
                    Some(byte) => {
                        out.push(byte);
                        index += 3;
                    }
                    None => {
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

/// Retained `Object.fromEntries(searchParams)`: percent-decoded, a bare
/// key yields `""`, and the last occurrence of a repeated key wins.
fn params(query: Option<&str>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    if let Some(query) = query {
        for pair in query.split('&') {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            out.insert(percent_decode(key), percent_decode(value));
        }
    }
    out
}

async fn detail(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let query = request.uri().query().map(str::to_owned);
    let result = async {
        let ports = ports_for(&state, &headers, &slug)?;
        let who = actor(&headers, &slug)?;
        let query = params(query.as_deref());

        let get = |name: &str| query.get(name).map(String::as_str);
        let kind = get("kind")
            .and_then(SelectionKind::parse)
            .ok_or_else(invalid_selection)?;
        let id = get("id")
            .filter(|v| !v.is_empty() && v.len() <= 180)
            .ok_or_else(invalid_selection)?;
        let tab_raw = get("tab")
            .filter(|v| !v.is_empty() && v.len() <= 40)
            .ok_or_else(invalid_selection)?;
        let archived = match get("archived") {
            None | Some("false") => false,
            Some("true") => true,
            _ => return Err(invalid_selection()),
        };
        if !valid_change(get("changeId"), 200, 1)
            || !valid_change(get("changeState"), 20, 0)
            || !valid_change(get("changeQuery"), 120, 0)
            || !valid_change(get("changePage"), 12, 0)
        {
            return Err(invalid_selection());
        }
        let facts = ports
            .selection
            .resolve(&who, kind, id, archived)
            .await?
            .ok_or_else(item_not_found)?;
        let local = facts.company_id == who.company_id;
        let tabs =
            people_explorer_tabs(kind, local && who.can_manage(), local && who.can_read_pay());
        let tab = tabs
            .iter()
            .find(|candidate| candidate.eq_ignore_ascii_case(tab_raw))
            .ok_or_else(tab_forbidden)?;
        // Retained: the change search reaches the aggregate only on the
        // Changes/Settings sections.
        let changes: Vec<(String, String)> = if tab.eq_ignore_ascii_case("changes")
            || tab.eq_ignore_ascii_case("settings")
        {
            ["changeId", "changeState", "changeQuery", "changePage"]
                .iter()
                .filter_map(|name| get(name).map(|value| ((*name).to_owned(), value.to_owned())))
                .collect()
        } else {
            Vec::new()
        };
        let rest = ports
            .detail
            .detail(&who, kind, id, &facts, tab, archived, &changes)
            .await?;
        let mut value = match rest {
            Value::Object(map) => Value::Object(map),
            other => {
                let mut map = serde_json::Map::new();
                map.insert("detail".to_owned(), other);
                Value::Object(map)
            }
        };
        let object = value.as_object_mut().ok_or_else(invalid_selection)?;
        object.insert(
            "selection".to_owned(),
            json!({"kind": kind.as_str(), "id": id}),
        );
        object.insert("tab".to_owned(), json!(tab));
        object.insert("tabs".to_owned(), json!(tabs));
        // Retained: pay and private contact fields are sent only for the
        // authorized Compensation section.
        if !tab.eq_ignore_ascii_case("compensation") {
            if let Some(private_person) = object
                .get_mut("privatePerson")
                .and_then(Value::as_object_mut)
            {
                if let Some(person) = private_person
                    .get_mut("person")
                    .and_then(Value::as_object_mut)
                {
                    for key in [
                        "base_amount_minor",
                        "hourly_rate_minor",
                        "compensation_effective_from",
                        "pay_frequency",
                    ] {
                        person.remove(key);
                    }
                }
                private_person.insert("revisions".to_owned(), json!([]));
                private_person.insert("recommendedPay".to_owned(), Value::Null);
            }
        }
        // Retained section gating (`application/people-explorer-detail.ts`):
        // each field is sent only to the role/workspace combination that
        // owns it. The port assembles values; these pure gates decide
        // visibility, exactly as the retained application did before
        // returning.
        let can_manage = who.can_manage();
        let can_read_pay = who.can_read_pay();
        let restricted = facts.person_id.is_some() && local && (can_manage || can_read_pay);
        let on = |name: &str| tab.eq_ignore_ascii_case(name);
        if !(local
            && (can_manage
                || (can_read_pay && kind == SelectionKind::Position && on("compensation"))))
        {
            object.insert("organization".to_owned(), Value::Null);
        }
        if !restricted {
            object.insert("privatePerson".to_owned(), Value::Null);
        } else if !can_manage {
            // Pay-only readers see the retained person subset and no
            // leave/time/recommendation detail.
            if let Some(private_person) = object
                .get_mut("privatePerson")
                .and_then(Value::as_object_mut)
            {
                if let Some(person) = private_person
                    .get_mut("person")
                    .and_then(Value::as_object_mut)
                {
                    person.retain(|key, _| {
                        matches!(
                            key.as_str(),
                            "id" | "engagement_id"
                                | "engagement_version"
                                | "pay_group_id"
                                | "currency"
                        )
                    });
                }
                private_person.insert("leave".to_owned(), json!([]));
                private_person.insert("time".to_owned(), json!([]));
                private_person.insert("recommendedPay".to_owned(), Value::Null);
                private_person.insert("recommendedLeave".to_owned(), Value::Null);
                private_person.insert("leaveAssignment".to_owned(), Value::Null);
            }
        }
        if !(restricted && can_manage && on("profile")) {
            object.insert("editorNodes".to_owned(), json!([]));
            object.insert("staffOptions".to_owned(), Value::Null);
        }
        if !(restricted && on("compensation")) {
            object.insert("groups".to_owned(), json!([]));
        }
        if !(can_manage
            && local
            && ((restricted && (on("employment") || on("history"))) || on("settings")))
        {
            object.insert("lifecycle".to_owned(), Value::Null);
        }
        let organization_empty = object
            .get("organization")
            .is_none_or(|value| value.is_null());
        if !(can_manage && local && on("settings")) || organization_empty {
            object.insert("branding".to_owned(), Value::Null);
        }
        if !(can_manage && local && matches!(kind, SelectionKind::Department | SelectionKind::Team))
        {
            object.insert("authority".to_owned(), Value::Null);
        }
        let private_empty = object
            .get("privatePerson")
            .is_none_or(|value| value.is_null());
        if !on("history") || private_empty {
            object.insert("history".to_owned(), json!([]));
        }
        Ok::<Value, BusinessError>(value)
    }
    .await;
    match result {
        Ok(value) => ok(value),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::super::application::{ExplorerFuture, SelectionFacts};
    use super::*;

    struct FakeSelection {
        facts: Option<SelectionFacts>,
    }
    impl ExplorerSelectionRead for FakeSelection {
        fn resolve<'a>(
            &'a self,
            _: &'a ExplorerActor,
            _: SelectionKind,
            _: &'a str,
            _: bool,
        ) -> ExplorerFuture<'a, Option<SelectionFacts>> {
            let facts = self.facts.clone();
            Box::pin(async move { Ok(facts) })
        }
    }

    struct PayDetail;
    impl ExplorerDetailPort for PayDetail {
        fn detail<'a>(
            &'a self,
            _: &'a ExplorerActor,
            _: SelectionKind,
            _: &'a str,
            _: &'a SelectionFacts,
            _: &'a str,
            _: bool,
            _: &'a [(String, String)],
        ) -> ExplorerFuture<'a, Value> {
            Box::pin(async move {
                Ok(json!({
                    "organization": null,
                    "privatePerson": {
                        "person": {"id": "p-1", "base_amount_minor": 100, "hourly_rate_minor": 5, "compensation_effective_from": "2026-01-01", "pay_frequency": "monthly"},
                        "revisions": [{"id": "r-1"}],
                        "recommendedPay": {"amount": 100}
                    }
                }))
            })
        }
    }

    struct FakeDetail;
    impl ExplorerDetailPort for FakeDetail {
        fn detail<'a>(
            &'a self,
            _: &'a ExplorerActor,
            _: SelectionKind,
            _: &'a str,
            _: &'a SelectionFacts,
            _: &'a str,
            _: bool,
            _: &'a [(String, String)],
        ) -> ExplorerFuture<'a, Value> {
            Box::pin(async move { Ok(json!({"organization": null, "privatePerson": null})) })
        }
    }

    struct DownDetail;
    impl ExplorerDetailPort for DownDetail {
        fn detail<'a>(
            &'a self,
            _: &'a ExplorerActor,
            _: SelectionKind,
            _: &'a str,
            _: &'a SelectionFacts,
            _: &'a str,
            _: bool,
            _: &'a [(String, String)],
        ) -> ExplorerFuture<'a, Value> {
            Box::pin(async move { Err(unavailable()) })
        }
    }

    fn ports(facts: Option<SelectionFacts>, down: bool) -> Arc<ExplorerPorts> {
        Arc::new(ExplorerPorts {
            selection: Arc::new(FakeSelection { facts }),
            detail: if down {
                Arc::new(DownDetail)
            } else {
                Arc::new(FakeDetail)
            },
        })
    }

    fn target() -> ExplorerTarget {
        ExplorerTarget {
            host: "acme.test".into(),
            holding_slug: "acme".into(),
        }
    }

    fn facts() -> SelectionFacts {
        SelectionFacts {
            company_id: "acme-co".into(),
            person_id: Some("p-1".into()),
            engagement_id: Some("e-1".into()),
        }
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).to_string();
        let code = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|v| v.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        (code, serde_json::from_str(&body).unwrap_or(Value::Null))
    }

    async fn serve(ports: Arc<ExplorerPorts>, raw: String) -> (u16, Value) {
        let router = router_with_ports(vec![(target(), ports)]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let result = http(addr, raw).await;
        server.abort();
        result
    }

    fn request(query: &str, permissions: &str) -> String {
        format!(
            "GET /api/v1/holdings/acme/people/explorer-detail?{query} HTTP/1.1\r\nHost: acme.test\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-user: u-1\r\nx-erpx-context-assignment: a-1\r\nx-erpx-context-permissions: {permissions}\r\nConnection: close\r\n\r\n"
        )
    }

    #[test]
    fn targets_must_be_exact_and_distinct() {
        assert!(router_with_ports(vec![(target(), ports(Some(facts()), false))]).is_ok());
        assert!(
            router_with_ports(vec![
                (target(), ports(Some(facts()), false)),
                (target(), ports(Some(facts()), false)),
            ])
            .is_err()
        );
    }

    #[tokio::test]
    async fn selection_tab_and_scope_gates_are_stable() {
        let (code, body) = serve(
            ports(Some(facts()), false),
            request("kind=person&id=p-1&tab=history", "people.manage"),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["tab"], json!("History"));
        assert_eq!(body["data"]["selection"]["kind"], json!("person"));
        assert_eq!(
            body["data"]["tabs"],
            json!(["Profile", "Employment", "History"])
        );

        // Tab outside the role's tabs is forbidden, case-insensitively gated.
        let (code, body) = serve(
            ports(Some(facts()), false),
            request("kind=person&id=p-1&tab=compensation", "people.manage"),
        )
        .await;
        assert_eq!(code, 403);
        assert_eq!(body["error"]["code"], json!("EXPLORER_TAB_FORBIDDEN"));

        // Unknown selection is the retained 404.
        let (code, body) = serve(
            ports(None, false),
            request("kind=person&id=p-9&tab=profile", "people.manage"),
        )
        .await;
        assert_eq!(code, 404);
        assert_eq!(body["error"]["code"], json!("EXPLORER_ITEM_NOT_FOUND"));

        // Bad route input is the retained 422.
        let (code, body) = serve(
            ports(Some(facts()), false),
            request("kind=robot&id=p-1&tab=profile", "people.manage"),
        )
        .await;
        assert_eq!(code, 422);
        assert_eq!(body["error"]["code"], json!("INVALID_EXPLORER_SELECTION"));
    }

    #[tokio::test]
    async fn pay_fields_are_sent_only_for_compensation() {
        let pay_ports = Arc::new(ExplorerPorts {
            selection: Arc::new(FakeSelection {
                facts: Some(facts()),
            }),
            detail: Arc::new(PayDetail),
        });
        let (code, body) = serve(
            pay_ports.clone(),
            request("kind=person&id=e-1&tab=profile", "people.manage"),
        )
        .await;
        assert_eq!(code, 200);
        let person = &body["data"]["privatePerson"]["person"];
        assert!(person.get("base_amount_minor").is_none());
        assert!(person.get("pay_frequency").is_none());
        assert_eq!(body["data"]["privatePerson"]["revisions"], json!([]));
        assert_eq!(body["data"]["privatePerson"]["recommendedPay"], Value::Null);

        let (code, body) = serve(
            pay_ports,
            request(
                "kind=person&id=e-1&tab=compensation",
                "people.compensation.read",
            ),
        )
        .await;
        assert_eq!(code, 200);
        // Retained: a reader without `people.manage` receives only the
        // person subset even on Compensation; amounts stay with the
        // manage-gated full detail.
        assert!(
            body["data"]["privatePerson"]["person"]
                .get("base_amount_minor")
                .is_none()
        );
        assert_eq!(body["data"]["privatePerson"]["leave"], json!([]));
        assert_eq!(
            body["data"]["privatePerson"]["recommendedLeave"],
            Value::Null
        );
    }

    struct FullDetail;
    impl ExplorerDetailPort for FullDetail {
        fn detail<'a>(
            &'a self,
            _: &'a ExplorerActor,
            _: SelectionKind,
            _: &'a str,
            _: &'a SelectionFacts,
            _: &'a str,
            _: bool,
            changes: &'a [(String, String)],
        ) -> ExplorerFuture<'a, Value> {
            let changes: Vec<Value> = changes
                .iter()
                .map(|(key, value)| json!([key, value]))
                .collect();
            Box::pin(async move {
                Ok(json!({
                    "organization": {"id": "org-1"},
                    "privatePerson": {"person": {"id": "p-1"}, "leave": [{"id": "l-1"}]},
                    "groups": [{"id": "g-1"}],
                    "editorNodes": [{"id": "n-1"}],
                    "staffOptions": {"levels": []},
                    "lifecycle": {"settings": {}},
                    "history": [{"id": "h-1"}],
                    "branding": {"base": "/x"},
                    "authority": {"id": "a-1"},
                    "changesSeen": changes
                }))
            })
        }
    }

    #[tokio::test]
    async fn section_gating_and_query_decoding_match_the_retained_route() {
        let full = |facts: SelectionFacts| {
            Arc::new(ExplorerPorts {
                selection: Arc::new(FakeSelection { facts: Some(facts) }),
                detail: Arc::new(FullDetail),
            })
        };
        // Manage + Profile: editor fields pass; pay/lifecycle/history do not.
        let (code, body) = serve(
            full(facts()),
            request(
                "kind=person&id=p-1&tab=profile&changeId=c-1",
                "people.manage",
            ),
        )
        .await;
        assert_eq!(code, 200);
        let data = &body["data"];
        assert_eq!(data["editorNodes"], json!([{"id": "n-1"}]));
        assert_eq!(data["staffOptions"], json!({"levels": []}));
        assert_eq!(data["groups"], json!([]));
        assert_eq!(data["lifecycle"], Value::Null);
        assert_eq!(data["history"], json!([]));
        assert_eq!(data["branding"], Value::Null);
        assert_eq!(data["authority"], Value::Null);
        // Change search is forwarded only on Changes/Settings sections.
        assert_eq!(data["changesSeen"], json!([]));

        // Non-local item: every section is gated off.
        let mut remote = facts();
        remote.company_id = "other-co".into();
        let (code, body) = serve(
            full(remote),
            request("kind=person&id=p-1&tab=profile", "people.manage"),
        )
        .await;
        assert_eq!(code, 200);
        let data = &body["data"];
        assert_eq!(data["organization"], Value::Null);
        assert_eq!(data["privatePerson"], Value::Null);
        assert_eq!(data["editorNodes"], json!([]));
        assert_eq!(data["staffOptions"], Value::Null);

        // Repeated keys: the last wins, as `Object.fromEntries` did.
        let (code, body) = serve(
            ports(Some(facts()), false),
            request("kind=robot&kind=person&id=p-1&tab=profile", "people.manage"),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["selection"]["kind"], json!("person"));

        // Percent-decoded values reach the selection gate.
        let (code, body) = serve(
            ports(Some(facts()), false),
            request("kind=person&id=p-1&tab=prof%69le", "people.manage"),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["tab"], json!("Profile"));
    }

    struct EchoActor;

    impl ExplorerDetailPort for EchoActor {
        fn detail<'a>(
            &'a self,
            actor: &'a ExplorerActor,
            _: SelectionKind,
            _: &'a str,
            _: &'a SelectionFacts,
            _: &'a str,
            _: bool,
            _: &'a [(String, String)],
        ) -> ExplorerFuture<'a, Value> {
            Box::pin(async move {
                Ok(json!({
                    "organization": null,
                    "privatePerson": null,
                    "role": actor.role,
                    "assignmentScope": actor.assignment_scope,
                    "scopeKind": actor.scope_kind,
                    "beta": actor.beta,
                    "modules": actor.modules,
                    "sessionId": actor.session_id,
                    "holdingSlug": actor.holding_slug
                }))
            })
        }
    }

    #[tokio::test]
    async fn widened_actor_headers_reach_the_detail_port() {
        let ports: Arc<ExplorerPorts> = Arc::new(ExplorerPorts {
            selection: Arc::new(FakeSelection {
                facts: Some(facts()),
            }),
            detail: Arc::new(EchoActor),
        });
        let raw = "GET /api/v1/holdings/acme/people/explorer-detail?kind=company&id=c-1&tab=overview HTTP/1.1\r\nHost: acme.test\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-user: u-1\r\nx-erpx-context-assignment: a-1\r\nx-erpx-context-permissions: people.manage\r\nx-erpx-context-role: holding_owner\r\nx-erpx-context-assignment-scope: holding\r\nx-erpx-context-scope-kind: branch\r\nx-erpx-context-beta: true\r\nx-erpx-context-modules: brand,operations\r\nx-erpx-context-session: session-1\r\nConnection: close\r\n\r\n";
        let (code, body) = serve(ports.clone(), raw.to_owned()).await;
        assert_eq!(code, 200);
        let data = &body["data"];
        assert_eq!(data["role"], json!("holding_owner"));
        assert_eq!(data["assignmentScope"], json!("holding"));
        assert_eq!(data["scopeKind"], json!("branch"));
        assert_eq!(data["beta"], json!(true));
        assert_eq!(data["modules"], json!(["brand", "operations"]));
        assert_eq!(data["sessionId"], json!("session-1"));
        assert_eq!(data["holdingSlug"], json!("acme"));
        // A duplicated widened header is the retained 422, via `unique`.
        let dup = raw.replace(
            "x-erpx-context-role: holding_owner\r\n",
            "x-erpx-context-role: holding_owner\r\nx-erpx-context-role: hr_admin\r\n",
        );
        let (code, body) = serve(ports, dup).await;
        assert_eq!(code, 422);
        assert_eq!(body["error"]["code"], json!("INVALID_EXPLORER_SELECTION"));
    }
}
