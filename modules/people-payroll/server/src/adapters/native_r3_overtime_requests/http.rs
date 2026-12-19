//! Owner-local axum ingress for `GET .../overtime-requests[/{id}]`. The
//! exact `{data: ...}` envelope and `Cache-Control` header are owned here.
//! The People-owned list, row and handoff facts are read with SQLx; the
//! Workflow approval view is a composition port, never reimplemented in
//! TypeScript or stubbed. Retained list semantics: every visible id is
//! re-read in full, so a vanished row fails the list with `404` exactly as
//! the retired handler did. POST/PATCH commands stay in the retained
//! native overtime command ports and are not mounted here.

use super::application::{ApprovalFact, OvertimeApprovalPort, OvertimeRead};
use super::domain::{
    OvertimeActor, OvertimeRow, OvertimeTarget, details_of, invalid, not_found, overtime_not_found,
    permitted_actions, valid_id, valid_slug,
};
use super::postgres::{PgOvertimeApproval, PgOvertimeRead};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, routing::get, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::json;
use std::{collections::BTreeMap, sync::Arc};

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");

/// Everything the owner needs to serve the reads. Composition injects the
/// Pg readers and the Workflow approval view.
pub struct OvertimePorts {
    pub read: Arc<dyn OvertimeRead>,
    pub approval: Arc<dyn OvertimeApprovalPort>,
}

impl OvertimePorts {
    pub fn with_pg(pool: DatabasePool) -> Arc<Self> {
        Arc::new(Self {
            read: Arc::new(PgOvertimeRead::new(pool.clone())),
            approval: Arc::new(PgOvertimeApproval::new(pool)),
        })
    }
}

struct AppState {
    targets: BTreeMap<(String, String), Arc<OvertimePorts>>,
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
        return Err(invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid()))
        .transpose()
}

fn required(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    let value = unique(headers, name)?
        .filter(|v| valid_id(v))
        .ok_or_else(invalid)?;
    Ok(value.to_owned())
}

fn actor(headers: &HeaderMap) -> Result<OvertimeActor, BusinessError> {
    Ok(OvertimeActor {
        company_id: required(headers, CONTEXT_COMPANY)?,
        user_id: required(headers, CONTEXT_USER)?,
        assignment_id: required(headers, CONTEXT_ASSIGNMENT)?,
    })
}

fn configure(
    entries: impl IntoIterator<Item = (OvertimeTarget, Arc<OvertimePorts>)>,
) -> Result<BTreeMap<(String, String), Arc<OvertimePorts>>, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, ports) in entries {
        if target.host.is_empty()
            || target.host.len() > 253
            || !valid_slug(&target.holding_slug)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), ports)
                .is_some()
        {
            return Err(BusinessError::invalid(
                "PEOPLE_PAYROLL_OVERTIME_CONFIG_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    if configured.is_empty() {
        return Err(BusinessError::invalid(
            "PEOPLE_PAYROLL_OVERTIME_CONFIG_INVALID",
            "Use exact distinct registered Holding targets.",
        ));
    }
    Ok(configured)
}

fn finish(targets: BTreeMap<(String, String), Arc<OvertimePorts>>) -> Router {
    // The wildcard mirrors the retired `[...path]` catch-all: detail
    // dispatch uses only the first segment (`path[0]`).
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/overtime-requests",
            get(list),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/overtime-requests/{*path}",
            get(detail),
        )
        .with_state(Arc::new(AppState { targets }))
}

/// Router for the lead to mount on the private native People Payroll axum
/// service. Each target carries its reader and approval ports.
pub fn router(targets: Vec<(OvertimeTarget, Arc<OvertimePorts>)>) -> Result<Router, BusinessError> {
    Ok(finish(configure(targets)?))
}

/// Reader-injection path used by owner-local contract tests.
pub fn router_with_reader(
    targets: Vec<(OvertimeTarget, Arc<OvertimePorts>)>,
) -> Result<Router, BusinessError> {
    router(targets)
}

async fn detail_value(
    ports: &OvertimePorts,
    who: &OvertimeActor,
    id: &str,
) -> Result<serde_json::Value, BusinessError> {
    let row: OvertimeRow = ports
        .read
        .row(who, id)
        .await?
        .ok_or_else(overtime_not_found)?;
    let approval: ApprovalFact = ports.approval.view(who, &row.id).await?;
    let handoff = ports.read.handoff(&who.company_id, &row.id).await?;
    let mut value = serde_json::to_value(&row).map_err(|_| invalid())?;
    let object = value.as_object_mut().ok_or_else(invalid)?;
    object.insert("approval".to_owned(), approval.view.clone());
    object.insert(
        "permittedActions".to_owned(),
        json!(permitted_actions(&row, &who.user_id, approval.can_decide)),
    );
    object.insert(
        "handoff".to_owned(),
        handoff.unwrap_or(serde_json::Value::Null),
    );
    object.insert("details".to_owned(), details_of(&row));
    Ok(value)
}

fn ports_for<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a Arc<OvertimePorts>, BusinessError> {
    let host = unique(headers, header::HOST)?
        .filter(|host| !host.is_empty() && host.len() <= 253)
        .ok_or_else(not_found)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(not_found)
}

fn ok(data: serde_json::Value) -> Response {
    let mut response = (StatusCode::OK, Json(json!({"data": data}))).into_response();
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

async fn list(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let ports = ports_for(&state, &headers, &slug)?;
        let who = actor(&headers)?;
        let ids = ports.read.list_ids(&who).await?;
        let mut data = Vec::with_capacity(ids.len());
        for id in &ids {
            data.push(detail_value(ports, &who, id).await?);
        }
        Ok::<serde_json::Value, BusinessError>(json!(data))
    }
    .await;
    match result {
        Ok(data) => ok(data),
        Err(error) => error_response(error),
    }
}

async fn detail(
    State(state): State<Arc<AppState>>,
    Path((slug, rest)): Path<(String, String)>,
    request: Request,
) -> Response {
    let id = rest.split('/').next().unwrap_or_default().to_owned();
    let headers = request.headers().clone();
    let result = async {
        let ports = ports_for(&state, &headers, &slug)?;
        let who = actor(&headers)?;
        if !valid_id(&id) {
            return Err(overtime_not_found());
        }
        detail_value(ports, &who, &id).await
    }
    .await;
    match result {
        Ok(data) => ok(data),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::super::application::OwnerFuture;
    use super::*;
    use serde_json::Value;
    use std::collections::BTreeMap as Map;

    #[derive(Clone)]
    struct FakeRead {
        rows: Map<String, OvertimeRow>,
        ids: Vec<String>,
    }

    impl OvertimeRead for FakeRead {
        fn list_ids<'a>(&'a self, _: &'a OvertimeActor) -> OwnerFuture<'a, Vec<String>> {
            Box::pin(async move { Ok(self.ids.clone()) })
        }

        fn row<'a>(
            &'a self,
            _: &'a OvertimeActor,
            id: &'a str,
        ) -> OwnerFuture<'a, Option<OvertimeRow>> {
            let row = self.rows.get(id).cloned();
            Box::pin(async move { Ok(row) })
        }

        fn handoff<'a>(&'a self, _: &'a str, _: &'a str) -> OwnerFuture<'a, Option<Value>> {
            Box::pin(async move { Ok(None) })
        }
    }

    struct FakeApproval {
        can_decide: bool,
    }

    impl OvertimeApprovalPort for FakeApproval {
        fn view<'a>(&'a self, _: &'a OvertimeActor, _: &'a str) -> OwnerFuture<'a, ApprovalFact> {
            let can_decide = self.can_decide;
            Box::pin(async move {
                Ok(ApprovalFact {
                    can_decide,
                    view: json!({"canDecide":can_decide,"currentApprover":null,"blockedReason":null}),
                })
            })
        }
    }

    fn sample_row(state: &str) -> OvertimeRow {
        OvertimeRow {
            id: "ot-1".into(),
            company_id: "acme-co".into(),
            engagement_id: "e-1".into(),
            person_id: "p-1".into(),
            branch_id: None,
            department_id: None,
            created_by: "u-1".into(),
            mode: "advance".into(),
            state: state.into(),
            timezone: "Asia/Bangkok".into(),
            start_local: "2026-11-28T08:00".into(),
            end_local: "2026-11-28T10:00".into(),
            starts_at: 1,
            ends_at: 2,
            break_minutes: 0,
            minutes: 120,
            reason: "Release".into(),
            late_explanation: String::new(),
            roster_shift_id: None,
            planned_snapshot: None,
            actuals_snapshot: None,
            decision_note: String::new(),
            version: 1,
            created_at: 3,
            updated_at: 4,
        }
    }

    fn ports(state: &str, can_decide: bool) -> Arc<OvertimePorts> {
        let row = sample_row(state);
        let mut rows = Map::new();
        rows.insert(row.id.clone(), row);
        Arc::new(OvertimePorts {
            read: Arc::new(FakeRead {
                rows,
                ids: vec!["ot-1".to_owned()],
            }),
            approval: Arc::new(FakeApproval { can_decide }),
        })
    }

    fn target() -> OvertimeTarget {
        OvertimeTarget {
            host: "acme.test".into(),
            holding_slug: "acme".into(),
        }
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, String, Value) {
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
        (
            code,
            text,
            serde_json::from_str(&body).unwrap_or(Value::Null),
        )
    }

    async fn serve(ports: Arc<OvertimePorts>, raw: String) -> (u16, String, Value) {
        let router = router_with_reader(vec![(target(), ports)]).unwrap();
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

    fn request(path: &str) -> String {
        format!(
            "GET {path} HTTP/1.1\r\nHost: acme.test\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-user: u-1\r\nx-erpx-context-assignment: a-1\r\nConnection: close\r\n\r\n"
        )
    }

    #[test]
    fn targets_must_be_exact_and_distinct() {
        assert!(router_with_reader(vec![(target(), ports("draft", false))]).is_ok());
        assert!(
            router_with_reader(vec![
                (target(), ports("draft", false)),
                (target(), ports("draft", false))
            ])
            .is_err()
        );
    }

    #[tokio::test]
    async fn list_and_detail_envelope_and_actions_are_stable() {
        let (code, text, body) = serve(
            ports("draft", false),
            request("/api/v1/holdings/acme/overtime-requests"),
        )
        .await;
        assert_eq!(code, 200);
        assert!(
            text.to_ascii_lowercase()
                .contains("cache-control: private, no-store")
        );
        assert_eq!(body["data"][0]["id"], json!("ot-1"));
        assert_eq!(
            body["data"][0]["permittedActions"],
            json!(["save", "submit", "withdraw"])
        );
        assert_eq!(
            body["data"][0]["details"]["startLocal"],
            json!("2026-11-28T08:00")
        );

        let (code, _, body) = serve(
            ports("pending_authorization", true),
            request("/api/v1/holdings/acme/overtime-requests/ot-1"),
        )
        .await;
        assert_eq!(code, 200);
        // The retained read adds `withdraw` for the owner before the
        // approver actions of a decider.
        assert_eq!(
            body["data"]["permittedActions"],
            json!(["withdraw", "authorize", "reject"])
        );
        assert_eq!(body["data"]["approval"]["canDecide"], json!(true));
    }

    #[tokio::test]
    async fn unknown_holding_and_missing_row_are_404() {
        let (code, _, body) = serve(
            ports("draft", false),
            request("/api/v1/holdings/other/overtime-requests"),
        )
        .await;
        assert_eq!(code, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");

        let (code, _, body) = serve(
            ports("draft", false),
            request("/api/v1/holdings/acme/overtime-requests/ot-404"),
        )
        .await;
        assert_eq!(code, 404);
        assert_eq!(
            body["error"]["message"],
            json!("Overtime request not found.")
        );
    }

    #[tokio::test]
    async fn catchall_dispatches_on_first_segment_only() {
        // Deeper segments are ignored, exactly as `path[0]` dispatch did.
        let (code, _, body) = serve(
            ports("draft", false),
            request("/api/v1/holdings/acme/overtime-requests/ot-1/extra/deep"),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["id"], json!("ot-1"));

        // Literal subpaths are ids on GET, and miss as the retained read did.
        let (code, _, body) = serve(
            ports("draft", false),
            request("/api/v1/holdings/acme/overtime-requests/preview"),
        )
        .await;
        assert_eq!(code, 404);
        assert_eq!(
            body["error"]["message"],
            json!("Overtime request not found.")
        );
    }
}
