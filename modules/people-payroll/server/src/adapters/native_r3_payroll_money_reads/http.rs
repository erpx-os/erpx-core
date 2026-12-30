//! Owner-local axum ingress for the native R3 payroll money reads:
//! `GET .../people/payroll/payslips[/{id}[/export]]`,
//! `GET .../people/payroll/runs/{id}/payslips`,
//! `GET .../people/payroll/advances`,
//! `GET .../people/payroll/recoveries[/{id}/agreement]`.
//!
//! Subpath dispatch, access selection, the `{data: ...}` envelope, status
//! codes and per-route headers mirror the retained Next catch-all. The
//! retained writes (`issue-payslips`, advance/recovery commands) are not
//! mounted here. Like the sibling R3 slices, `canonicalDestinationLinks`
//! wrapping stays with the retained route until composition mounts this
//! router.

use super::application::{PayrollMoneyRead, PayslipExport};
use super::domain::{
    MoneyActor, PayslipDetail, PayslipListItem, RECOVERY_POLICY_JSON, advance_privileged,
    configuration_invalid, invalid, payslip_broad, payslip_checksum_invalid, payslip_not_found,
    recovery_broad, recovery_not_found, valid_id, valid_slug,
};
use super::postgres::PgPayrollMoneyRead;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, routing::get, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sha2::Digest;
use std::{collections::BTreeMap, sync::Arc};

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_ROLE: HeaderName = HeaderName::from_static("x-erpx-context-role");
const CONTEXT_PERMISSIONS: HeaderName = HeaderName::from_static("x-erpx-context-permissions");
const WORKSPACE_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const WORKSPACE_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");

/// One exact registered browser origin/Holding pair.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MoneyReadsTarget {
    pub host: String,
    pub holding_slug: String,
}

type MoneyReaders = BTreeMap<(String, String), Arc<dyn PayrollMoneyRead>>;

struct MoneyState {
    targets: MoneyReaders,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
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
    unique(headers, name)?
        .filter(|value| valid_id(value))
        .map(str::to_owned)
        .ok_or_else(invalid)
}

fn optional_id(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    match unique(headers, name)? {
        None => Ok(None),
        Some(value) if valid_id(value) => Ok(Some(value.to_owned())),
        Some(_) => Err(invalid()),
    }
}

fn actor(headers: &HeaderMap) -> Result<MoneyActor, BusinessError> {
    let permissions = unique(headers, CONTEXT_PERMISSIONS)?
        .map(|raw| {
            raw.split(',')
                .map(|p| p.trim().to_owned())
                .filter(|p| !p.is_empty())
                .collect()
        })
        .unwrap_or_default();
    Ok(MoneyActor {
        company_id: required(headers, CONTEXT_COMPANY)?,
        user_id: required(headers, CONTEXT_USER)?,
        assignment_id: required(headers, CONTEXT_ASSIGNMENT)?,
        role: unique(headers, CONTEXT_ROLE)?
            .unwrap_or_default()
            .to_owned(),
        permissions,
        branch_id: optional_id(headers, WORKSPACE_BRANCH)?,
        department_id: optional_id(headers, WORKSPACE_DEPARTMENT)?,
    })
}

fn configure(
    entries: impl IntoIterator<Item = (MoneyReadsTarget, Arc<dyn PayrollMoneyRead>)>,
) -> Result<MoneyReaders, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, reader) in entries {
        if target.host.is_empty()
            || target.host.chars().count() > 253
            || !valid_slug(&target.holding_slug)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), reader)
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

fn finish(configured: MoneyReaders) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/payslips",
            get(payslips),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/payslips/{id}",
            get(payslip_detail),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/payslips/{id}/export",
            get(payslip_export),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/runs/{id}/payslips",
            get(run_payslips),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/advances",
            get(advances),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/recoveries",
            get(recoveries),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/recoveries/{id}/agreement",
            get(recovery_agreement),
        )
        .with_state(Arc::new(MoneyState {
            targets: configured,
        }))
}

/// Native router with one Pg owner reader per registered Holding pool.
pub fn router(targets: Vec<(MoneyReadsTarget, DatabasePool)>) -> Result<Router, BusinessError> {
    Ok(finish(configure(targets.into_iter().map(
        |(target, pool)| {
            (
                target,
                Arc::new(PgPayrollMoneyRead::new(pool)) as Arc<dyn PayrollMoneyRead>,
            )
        },
    ))?))
}

/// Reader-injection path used by owner-local contract tests.
pub fn router_with_reader(
    targets: Vec<(MoneyReadsTarget, Arc<dyn PayrollMoneyRead>)>,
) -> Result<Router, BusinessError> {
    Ok(finish(configure(targets)?))
}

fn reader_for<'a>(
    state: &'a MoneyState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a Arc<dyn PayrollMoneyRead>, BusinessError> {
    let host = unique(headers, header::HOST)?
        .filter(|host| !host.is_empty() && host.chars().count() <= 253)
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

/// Payslip reads carry `Cache-Control: private, no-store` in the retained
/// route; the advance/recovery pages set no cache header there.
fn ok(data: Value, cache: bool) -> Response {
    let mut response = (StatusCode::OK, Json(json!({"data": data}))).into_response();
    if cache {
        response.headers_mut().insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, no-store"),
        );
    }
    response
}

fn sha256_hex(value: &str) -> String {
    sha2::Sha256::digest(value.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

async fn payslips(
    State(state): State<Arc<MoneyState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let reader = reader_for(&state, &headers, &slug)?;
        let who = actor(&headers)?;
        let broad = payslip_broad(&who, true)?;
        let rows: Vec<PayslipListItem> = reader
            .payslips(&who.company_id, &who.user_id, None, broad)
            .await?;
        serde_json::to_value(rows).map_err(|_| invalid())
    }
    .await;
    match result {
        Ok(data) => ok(data, true),
        Err(error) => error_response(error),
    }
}

async fn run_payslips(
    State(state): State<Arc<MoneyState>>,
    Path((slug, run_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let reader = reader_for(&state, &headers, &slug)?;
        let who = actor(&headers)?;
        let broad = payslip_broad(&who, false)?;
        let rows: Vec<PayslipListItem> = reader
            .payslips(&who.company_id, &who.user_id, Some(&run_id), broad)
            .await?;
        serde_json::to_value(rows).map_err(|_| invalid())
    }
    .await;
    match result {
        Ok(data) => ok(data, true),
        Err(error) => error_response(error),
    }
}

async fn payslip_detail(
    State(state): State<Arc<MoneyState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let reader = reader_for(&state, &headers, &slug)?;
        let who = actor(&headers)?;
        let broad = payslip_broad(&who, false)?;
        let detail: PayslipDetail = reader
            .payslip(&who.company_id, &who.user_id, &id, broad)
            .await?
            .ok_or_else(payslip_not_found)?;
        serde_json::to_value(detail).map_err(|_| invalid())
    }
    .await;
    match result {
        Ok(data) => ok(data, true),
        Err(error) => error_response(error),
    }
}

async fn payslip_export(
    State(state): State<Arc<MoneyState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let reader = reader_for(&state, &headers, &slug)?;
        let who = actor(&headers)?;
        let broad = payslip_broad(&who, false)?;
        let detail: PayslipDetail = reader
            .payslip(&who.company_id, &who.user_id, &id, broad)
            .await?
            .ok_or_else(payslip_not_found)?;
        let bytes: PayslipExport = reader
            .payslip_export(&who.company_id, &id)
            .await?
            .ok_or_else(payslip_checksum_invalid)?;
        if sha256_hex(&bytes.html) != detail.checksum {
            return Err(payslip_checksum_invalid());
        }
        Ok::<_, BusinessError>(bytes)
    }
    .await;
    match result {
        Ok(bytes) => {
            let mut response = Response::new(bytes.html.into());
            let headers = response.headers_mut();
            headers.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/html; charset=utf-8"),
            );
            headers.insert(
                header::CONTENT_DISPOSITION,
                HeaderValue::from_str(&format!("attachment; filename=\"{id}.html\""))
                    .unwrap_or_else(|_| HeaderValue::from_static("attachment")),
            );
            headers.insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("private, no-store"),
            );
            headers.insert(
                header::ETAG,
                HeaderValue::from_str(&bytes.checksum)
                    .unwrap_or_else(|_| HeaderValue::from_static("")),
            );
            headers.insert(
                header::CONTENT_SECURITY_POLICY,
                HeaderValue::from_static(
                    "default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'",
                ),
            );
            response
        }
        Err(error) => error_response(error),
    }
}

async fn advances(
    State(state): State<Arc<MoneyState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let reader = reader_for(&state, &headers, &slug)?;
        let who = actor(&headers)?;
        let privileged = advance_privileged(&who)?;
        let items = reader
            .advance_rows(&who.company_id, &who.user_id, privileged)
            .await?;
        let options = reader
            .advance_options(&who.company_id, &who.user_id, privileged)
            .await?;
        Ok::<_, BusinessError>(
            json!({"items": items, "options": options, "actor": advance_actor(&who)}),
        )
    }
    .await;
    match result {
        // Retained advances page sets no Cache-Control header.
        Ok(data) => ok(data, false),
        Err(error) => error_response(error),
    }
}

fn advance_actor(who: &MoneyActor) -> Value {
    let permissions: Vec<&str> = ["payroll.approve", "payroll.prepare", "self.requests"]
        .into_iter()
        .filter(|&permission| who.has(permission))
        .collect();
    json!({"userId": who.user_id, "permissions": permissions})
}

fn recovery_actor(who: &MoneyActor) -> Value {
    let permissions: Vec<&str> = [
        "payroll.prepare",
        "payroll.approve",
        "self.requests",
        "finance.approve",
    ]
    .into_iter()
    .filter(|&permission| who.has(permission))
    .collect();
    json!({"userId": who.user_id, "permissions": permissions})
}

fn recovery_policy() -> Result<Value, BusinessError> {
    serde_json::from_str(RECOVERY_POLICY_JSON).map_err(|_| invalid())
}

async fn recoveries(
    State(state): State<Arc<MoneyState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let reader = reader_for(&state, &headers, &slug)?;
        let who = actor(&headers)?;
        let broad = recovery_broad(&who)?;
        let items = reader
            .recovery_items(&who.company_id, &who.user_id, broad)
            .await?;
        let ids: Vec<String> = items
            .iter()
            .filter_map(|item| item.get("id").and_then(Value::as_str).map(str::to_owned))
            .collect();
        let events = if ids.is_empty() {
            vec![]
        } else {
            reader.recovery_events(&who.company_id, &ids).await?
        };
        Ok::<_, BusinessError>(json!({
            "items": items,
            "events": events,
            "policy": recovery_policy()?,
            "actor": recovery_actor(&who),
        }))
    }
    .await;
    match result {
        // Retained recoveries page sets no Cache-Control header.
        Ok(data) => ok(data, false),
        Err(error) => error_response(error),
    }
}

async fn recovery_agreement(
    State(state): State<Arc<MoneyState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let reader = reader_for(&state, &headers, &slug)?;
        let who = actor(&headers)?;
        let broad = recovery_broad(&who)?;
        let row = reader
            .recovery_item(&who.company_id, &who.user_id, &id, broad)
            .await?
            .ok_or_else(recovery_not_found)?;
        let html = row
            .get("consent_html")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(recovery_not_found)?;
        let checksum = row
            .get("consent_sha256")
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(recovery_not_found)?;
        Ok::<_, BusinessError>((html.to_owned(), checksum.to_owned()))
    }
    .await;
    match result {
        Ok((html, checksum)) => {
            let mut response = Response::new(html.into());
            let headers = response.headers_mut();
            headers.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/html; charset=utf-8"),
            );
            headers.insert(
                header::CONTENT_DISPOSITION,
                HeaderValue::from_str(&format!(
                    "attachment; filename=\"payroll-recovery-{id}.html\""
                ))
                .unwrap_or_else(|_| HeaderValue::from_static("attachment")),
            );
            headers.insert(
                HeaderName::from_static("x-content-sha256"),
                HeaderValue::from_str(&checksum).unwrap_or_else(|_| HeaderValue::from_static("")),
            );
            headers.insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("private, no-store"),
            );
            response
        }
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::super::application::MoneyReadFuture;
    use super::super::domain::{PayslipDetail, PayslipListItem, PayslipPayment};
    use super::*;
    use erpx_platform_shared_server::public::BusinessError;

    struct Probe {
        html: String,
        checksum: String,
    }

    fn item() -> PayslipListItem {
        PayslipListItem {
            id: "payslip-1".into(),
            run_id: "run-1".into(),
            run_revision: 2,
            pay_date: "2026-01-31".into(),
            currency: "THB".into(),
            gross_minor: 1000,
            deductions_minor: 100,
            net_minor: 900,
            source_digest: "digest".into(),
            checksum: "sum".into(),
            issued_at: 1769900000000,
            employee_name: "Ada".into(),
        }
    }

    fn detail(checksum: &str) -> PayslipDetail {
        PayslipDetail {
            id: "payslip-1".into(),
            checksum: checksum.into(),
            snapshot: json!({"employee": {"name": "Ada"}}),
            payment: Some(PayslipPayment {
                status: "settled".into(),
                settled_at: None,
                batch_status: "confirmed".into(),
            }),
        }
    }

    impl PayrollMoneyRead for Probe {
        fn payslips<'a>(
            &'a self,
            _company: &'a str,
            _user: &'a str,
            _run: Option<&'a str>,
            _broad: bool,
        ) -> MoneyReadFuture<'a, Vec<PayslipListItem>> {
            Box::pin(async move { Ok(vec![item()]) })
        }

        fn payslip<'a>(
            &'a self,
            _company: &'a str,
            _user: &'a str,
            _id: &'a str,
            _broad: bool,
        ) -> MoneyReadFuture<'a, Option<PayslipDetail>> {
            let checksum = self.checksum.clone();
            Box::pin(async move { Ok(Some(detail(&checksum))) })
        }

        fn payslip_export<'a>(
            &'a self,
            _company: &'a str,
            _id: &'a str,
        ) -> MoneyReadFuture<'a, Option<PayslipExport>> {
            let export = PayslipExport {
                html: self.html.clone(),
                checksum: self.checksum.clone(),
            };
            Box::pin(async move { Ok(Some(export)) })
        }

        fn advance_rows<'a>(
            &'a self,
            _company: &'a str,
            _user: &'a str,
            _privileged: bool,
        ) -> MoneyReadFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(vec![json!({"id": "adv-1"})]) })
        }

        fn advance_options<'a>(
            &'a self,
            _company: &'a str,
            _user: &'a str,
            _privileged: bool,
        ) -> MoneyReadFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(vec![]) })
        }

        fn recovery_items<'a>(
            &'a self,
            _company: &'a str,
            _user: &'a str,
            _broad: bool,
        ) -> MoneyReadFuture<'a, Vec<Value>> {
            Box::pin(async move {
                Ok(vec![json!({
                    "id": "rec-1",
                    "consent_html": "<html>agreement</html>",
                    "consent_sha256": "cafe",
                })])
            })
        }

        fn recovery_item<'a>(
            &'a self,
            _company: &'a str,
            _user: &'a str,
            id: &'a str,
            _broad: bool,
        ) -> MoneyReadFuture<'a, Option<Value>> {
            let found = id == "rec-1";
            Box::pin(async move {
                Ok(found.then(|| {
                    json!({
                        "id": "rec-1",
                        "consent_html": "<html>agreement</html>",
                        "consent_sha256": "cafe",
                    })
                }))
            })
        }

        fn recovery_events<'a>(
            &'a self,
            _company: &'a str,
            _recovery_ids: &'a [String],
        ) -> MoneyReadFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(vec![]) })
        }
    }

    fn target(host: &str, slug: &str) -> MoneyReadsTarget {
        MoneyReadsTarget {
            host: host.into(),
            holding_slug: slug.into(),
        }
    }

    fn probe() -> Arc<dyn PayrollMoneyRead> {
        let html = "<html>payslip</html>".to_owned();
        Arc::new(Probe {
            checksum: sha256_hex(&html),
            html,
        })
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, String, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        (status, text, body)
    }

    fn get(path: &str, permissions: &str) -> String {
        format!(
            "GET {path} HTTP/1.1\r\nHost: acme.test\r\nConnection: close\r\n\
             x-erpx-context-company: acme-co\r\nx-erpx-context-user: user-1\r\n\
             x-erpx-context-assignment: assign-1\r\nx-erpx-context-permissions: {permissions}\r\n\r\n"
        )
    }

    async fn serve(router: Router) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        (addr, server)
    }

    #[test]
    fn targets_must_be_exact_and_distinct() {
        assert!(router_with_reader(vec![(target("acme.test", "acme"), probe())]).is_ok());
        assert!(
            router_with_reader(vec![
                (target("acme.test", "acme"), probe()),
                (target("acme.test", "acme"), probe()),
            ])
            .is_err()
        );
        assert!(router_with_reader(vec![]).is_err());
    }

    #[test]
    fn list_payload_matches_retained_envelope() {
        let body = serde_json::to_string(&item()).unwrap();
        assert_eq!(
            body,
            r#"{"id":"payslip-1","runId":"run-1","runRevision":2,"payDate":"2026-01-31","currency":"THB","grossMinor":1000,"deductionsMinor":100,"netMinor":900,"sourceDigest":"digest","checksum":"sum","issuedAt":1769900000000,"employeeName":"Ada"}"#
        );
    }

    #[tokio::test]
    async fn router_serves_money_reads_and_denies_like_retained_route() {
        let router = router_with_reader(vec![(target("acme.test", "acme"), probe())]).unwrap();
        let (addr, server) = serve(router).await;
        let base = "/api/v1/holdings/acme/people";

        let list = http(
            addr,
            get(&format!("{base}/payroll/payslips"), "self.requests"),
        )
        .await;
        assert_eq!(list.0, 200, "{}", list.2);
        let list_json: Value = serde_json::from_str(&list.2).unwrap();
        assert_eq!(list_json["data"][0]["employeeName"], "Ada");
        assert!(list.1.contains("cache-control: private, no-store"));

        // Own-only list without self.requests is the retained 404.
        let denied = http(
            addr,
            get(&format!("{base}/payroll/payslips"), "payroll.read"),
        )
        .await;
        assert_eq!(denied.0, 404);
        assert!(denied.2.contains("PAYSLIP_NOT_FOUND"));

        let detail = http(
            addr,
            get(
                &format!("{base}/payroll/payslips/payslip-1"),
                "payroll.read",
            ),
        )
        .await;
        assert_eq!(detail.0, 200, "{}", detail.2);
        let detail_json: Value = serde_json::from_str(&detail.2).unwrap();
        assert_eq!(detail_json["data"]["payment"]["batch_status"], "confirmed");

        let export = http(
            addr,
            get(
                &format!("{base}/payroll/payslips/payslip-1/export"),
                "payroll.read",
            ),
        )
        .await;
        assert_eq!(export.0, 200, "{}", export.2);
        assert_eq!(export.2, "<html>payslip</html>");
        assert!(
            export
                .1
                .contains("content-security-policy: default-src 'none'")
        );

        let advances = http(
            addr,
            get(&format!("{base}/payroll/advances"), "payroll.read"),
        )
        .await;
        assert_eq!(advances.0, 200, "{}", advances.2);
        let advances_json: Value = serde_json::from_str(&advances.2).unwrap();
        assert_eq!(advances_json["data"]["items"][0]["id"], "adv-1");
        assert!(!advances.1.contains("cache-control"));

        let advances_denied = http(
            addr,
            get(&format!("{base}/payroll/advances"), "people.view"),
        )
        .await;
        assert_eq!(advances_denied.0, 403);
        assert!(advances_denied.2.contains("PAYROLL_ADVANCE_READ_FORBIDDEN"));

        let recoveries = http(
            addr,
            get(&format!("{base}/payroll/recoveries"), "payroll.read"),
        )
        .await;
        assert_eq!(recoveries.0, 200, "{}", recoveries.2);
        let recoveries_json: Value = serde_json::from_str(&recoveries.2).unwrap();
        assert_eq!(
            recoveries_json["data"]["policy"]["version"],
            "TH-recovery-2026-10-03-r1"
        );
        assert_eq!(recoveries_json["data"]["items"][0]["id"], "rec-1");

        let agreement = http(
            addr,
            get(
                &format!("{base}/payroll/recoveries/rec-1/agreement"),
                "payroll.read",
            ),
        )
        .await;
        assert_eq!(agreement.0, 200, "{}", agreement.2);
        assert_eq!(agreement.2, "<html>agreement</html>");
        assert!(agreement.1.contains("x-content-sha256: cafe"));

        let missing_agreement = http(
            addr,
            get(
                &format!("{base}/payroll/recoveries/rec-missing/agreement"),
                "payroll.read",
            ),
        )
        .await;
        assert_eq!(missing_agreement.0, 404, "{}", missing_agreement.2);
        assert!(missing_agreement.2.contains("PAYROLL_RECOVERY_NOT_FOUND"));

        let run_slips = http(
            addr,
            get(
                &format!("{base}/payroll/runs/run-1/payslips"),
                "payroll.read",
            ),
        )
        .await;
        assert_eq!(run_slips.0, 200, "{}", run_slips.2);
        server.abort();
    }

    #[tokio::test]
    async fn advances_actor_context_carries_only_applicable_permissions() {
        let router = router_with_reader(vec![(target("acme.test", "acme"), probe())]).unwrap();
        let (addr, server) = serve(router).await;
        let base = "/api/v1/holdings/acme/people/payroll/advances";

        let reader = http(addr, get(base, "payroll.read")).await;
        assert_eq!(reader.0, 200, "{}", reader.2);
        let reader_json: Value = serde_json::from_str(&reader.2).unwrap();
        assert_eq!(reader_json["data"]["actor"]["userId"], "user-1");
        assert_eq!(reader_json["data"]["actor"]["permissions"], json!([]));

        let actor = http(
            addr,
            get(
                base,
                "people.view,self.requests,payroll.read,payroll.prepare,payroll.approve",
            ),
        )
        .await;
        assert_eq!(actor.0, 200, "{}", actor.2);
        let actor_json: Value = serde_json::from_str(&actor.2).unwrap();
        assert_eq!(
            actor_json["data"]["actor"],
            json!({"userId": "user-1", "permissions": ["payroll.approve", "payroll.prepare", "self.requests"]})
        );
        server.abort();
    }

    #[tokio::test]
    async fn recoveries_actor_context_carries_only_applicable_permissions() {
        let router = router_with_reader(vec![(target("acme.test", "acme"), probe())]).unwrap();
        let (addr, server) = serve(router).await;
        let base = "/api/v1/holdings/acme/people/payroll/recoveries";

        let reader = http(addr, get(base, "payroll.read")).await;
        assert_eq!(reader.0, 200, "{}", reader.2);
        let reader_json: Value = serde_json::from_str(&reader.2).unwrap();
        assert_eq!(reader_json["data"]["actor"]["userId"], "user-1");
        assert_eq!(reader_json["data"]["actor"]["permissions"], json!([]));

        let actor = http(
            addr,
            get(
                base,
                "people.view,finance.approve,self.requests,payroll.read,payroll.prepare,payroll.approve",
            ),
        )
        .await;
        assert_eq!(actor.0, 200, "{}", actor.2);
        let actor_json: Value = serde_json::from_str(&actor.2).unwrap();
        assert_eq!(
            actor_json["data"]["actor"],
            json!({"userId": "user-1", "permissions": ["payroll.prepare", "payroll.approve", "self.requests", "finance.approve"]})
        );

        let denied = http(addr, get(base, "people.view")).await;
        assert_eq!(denied.0, 403, "{}", denied.2);
        assert!(denied.2.contains("PERMISSION_REQUIRED"));
        server.abort();
    }

    #[tokio::test]
    async fn recoveries_disclose_finance_approve_only_actor() {
        let router = router_with_reader(vec![(target("acme.test", "acme"), probe())]).unwrap();
        let (addr, server) = serve(router).await;
        let finance = http(
            addr,
            get(
                "/api/v1/holdings/acme/people/payroll/recoveries",
                "finance.approve",
            ),
        )
        .await;
        assert_eq!(finance.0, 200, "{}", finance.2);
        let body: Value = serde_json::from_str(&finance.2).unwrap();
        assert_eq!(
            body["data"]["actor"],
            json!({"userId": "user-1", "permissions": ["finance.approve"]})
        );
        assert_eq!(body["data"]["items"][0]["id"], "rec-1");
        server.abort();
    }

    #[tokio::test]
    async fn recoveries_branch_scoped_finance_actor_is_denied_without_disclosure() {
        let router = router_with_reader(vec![(target("acme.test", "acme"), probe())]).unwrap();
        let (addr, server) = serve(router).await;
        let scoped = http(
            addr,
            "GET /api/v1/holdings/acme/people/payroll/recoveries HTTP/1.1\r\nHost: acme.test\r\nConnection: close\r\n\
             x-erpx-context-company: acme-co\r\nx-erpx-context-user: user-1\r\n\
             x-erpx-context-assignment: assign-1\r\nx-erpx-context-permissions: finance.approve\r\n\
             x-erpx-workspace-branch: br-1\r\n\r\n"
                .to_owned(),
        )
        .await;
        assert_eq!(scoped.0, 403, "{}", scoped.2);
        assert!(scoped.2.contains("PERMISSION_REQUIRED"));
        assert!(!scoped.2.contains("\"actor\""));
        assert!(!scoped.2.contains("rec-1"));
        server.abort();
    }

    #[tokio::test]
    async fn export_rejects_checksum_mismatch() {
        let bad: Arc<dyn PayrollMoneyRead> = Arc::new(Probe {
            html: "<html>tampered</html>".into(),
            checksum: "deadbeef".into(),
        });
        let router = router_with_reader(vec![(target("acme.test", "acme"), bad)]).unwrap();
        let (addr, server) = serve(router).await;
        let export = http(
            addr,
            get(
                "/api/v1/holdings/acme/people/payroll/payslips/payslip-1/export",
                "payroll.read",
            ),
        )
        .await;
        assert_eq!(export.0, 409);
        assert!(export.2.contains("PAYSLIP_EXPORT_CHECKSUM_INVALID"));
        server.abort();
        let _ = BusinessError::new(FailureKind::NotFound, "x", "y");
    }
}
