//! Owner-local axum ingress for
//! `POST .../people/payroll/pay-groups/{id}/account-mappings`,
//! `POST .../people/payroll/cost-assignments/{id}/verify` and
//! `POST .../people/payroll/account-mappings/{id}/approve`
//! (all answer 200, `{data}` envelope). Origin fence,
//! `Idempotency-Key` presence gate (`IDEMPOTENCY_KEY_REQUIRED`)
//! and body schemas mirror the retained catch-all POST preamble;
//! the commit key-shape gate runs in the Pg units.

use super::application::{MappingPorts, approve_mapping, save_mapping, verify_assignment};
use super::domain::{
    MAX_BODY, MappingActor, configuration_invalid, invalid, parse_expected_version, parse_save,
    parse_verify, valid_slug,
};
use super::postgres::PgAccountMappings;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::time::{SystemTime, UNIX_EPOCH};
use std::{collections::BTreeMap, sync::Arc};

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_ROLE: HeaderName = HeaderName::from_static("x-erpx-context-role");
const CONTEXT_PERMISSIONS: HeaderName = HeaderName::from_static("x-erpx-context-permissions");
const WORKSPACE_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const WORKSPACE_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MappingTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

struct MappingState {
    targets: BTreeMap<(String, String), (MappingTarget, Arc<MappingPorts>)>,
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
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn request_invalid() -> BusinessError {
    invalid(
        "PEOPLE_PAYROLL_ACCOUNT_MAPPINGS_REQUEST_INVALID",
        "Use one bounded context header value.",
    )
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(request_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| request_invalid()))
        .transpose()
}

fn optional_id(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    match unique_header(headers, name)? {
        None => Ok(None),
        Some(value) if super::domain::valid_id(value) => Ok(Some(value.to_owned())),
        Some(_) => Err(request_invalid()),
    }
}

fn required_id(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    unique_header(headers, name)?
        .filter(|value| super::domain::valid_id(value))
        .map(ToOwned::to_owned)
        .ok_or_else(request_invalid)
}

fn actor(headers: &HeaderMap) -> Result<MappingActor, BusinessError> {
    let permissions = unique_header(headers, CONTEXT_PERMISSIONS)?
        .map(|raw| {
            raw.split(',')
                .map(|part| part.trim().to_owned())
                .filter(|part| !part.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let role = unique_header(headers, CONTEXT_ROLE)?
        .filter(|value| super::domain::valid_id(value))
        .unwrap_or_default()
        .to_owned();
    Ok(MappingActor {
        company_id: required_id(headers, CONTEXT_COMPANY)?,
        user_id: required_id(headers, CONTEXT_USER)?,
        assignment_id: required_id(headers, CONTEXT_ASSIGNMENT)?,
        role,
        permissions,
        branch_id: optional_id(headers, WORKSPACE_BRANCH)?,
        department_id: optional_id(headers, WORKSPACE_DEPARTMENT)?,
    })
}

fn configure(
    entries: impl IntoIterator<Item = (MappingTarget, Arc<MappingPorts>)>,
) -> Result<BTreeMap<(String, String), (MappingTarget, Arc<MappingPorts>)>, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, ports) in entries {
        if target.host.is_empty()
            || target.host.len() > 253
            || !valid_slug(&target.holding_slug)
            || target.origin.is_empty()
            || configured
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    (target, ports),
                )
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

fn finish(configured: BTreeMap<(String, String), (MappingTarget, Arc<MappingPorts>)>) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/pay-groups/{id}/account-mappings",
            post(save_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/cost-assignments/{id}/verify",
            post(verify_h),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/account-mappings/{id}/approve",
            post(approve_h),
        )
        .with_state(Arc::new(MappingState {
            targets: configured,
        }))
}

/// Native router with Pg owner reads/units per registered Holding
/// pool (no composition port required).
pub fn router(targets: Vec<(MappingTarget, DatabasePool)>) -> Result<Router, BusinessError> {
    router_with_ports(
        targets
            .into_iter()
            .map(|(target, pool)| {
                let store = Arc::new(PgAccountMappings::new(pool));
                (
                    target,
                    Arc::new(MappingPorts {
                        reads: store.clone() as Arc<dyn super::application::MappingReads>,
                        unit: store as Arc<dyn super::application::MappingUnit>,
                    }),
                )
            })
            .collect(),
    )
}

/// Port-injection path used by owner-local contract tests.
pub fn router_with_ports(
    targets: Vec<(MappingTarget, Arc<MappingPorts>)>,
) -> Result<Router, BusinessError> {
    Ok(finish(configure(targets)?))
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

struct Gate {
    ports: Arc<MappingPorts>,
    actor: MappingActor,
    key: String,
}

async fn gate(
    state: &Arc<MappingState>,
    headers: &HeaderMap,
    slug: &str,
) -> Result<Gate, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|host| !host.is_empty())
        .ok_or_else(missing)?;
    let (target, ports) = state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .cloned()
        .ok_or_else(missing)?;
    if let Some(origin) = unique_header(headers, header::ORIGIN)?
        && origin != target.origin
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin for this action.",
        ));
    }
    let key = unique_header(headers, KEY_HEADER)?
        .filter(|value| !value.is_empty())
        .ok_or_else(|| invalid("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required."))?
        .to_owned();
    let actor = actor(headers)?;
    Ok(Gate { ports, actor, key })
}

async fn body_of(request: Request) -> Result<serde_json::Value, BusinessError> {
    let bytes = to_bytes(request.into_body(), MAX_BODY)
        .await
        .map_err(|_| invalid("VALIDATION_FAILED", "Use a bounded JSON body."))?;
    serde_json::from_slice(&bytes)
        .map_err(|_| invalid("VALIDATION_FAILED", "Use a JSON object body."))
}

fn respond<T: serde::Serialize>(result: Result<T, BusinessError>) -> Response {
    match result {
        Ok(data) => (StatusCode::OK, Json(serde_json::json!({"data": data}))).into_response(),
        Err(error) => error_response(error),
    }
}

async fn save_h(
    State(state): State<Arc<MappingState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let input = parse_save(&body)?;
        save_mapping(&gate.ports, &gate.actor, &id, &input, &gate.key, now_ms()).await
    }
    .await;
    respond(result)
}

async fn verify_h(
    State(state): State<Arc<MappingState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let input = parse_verify(&body)?;
        verify_assignment(&gate.ports, &gate.actor, &id, &input, &gate.key, now_ms()).await
    }
    .await;
    respond(result)
}

async fn approve_h(
    State(state): State<Arc<MappingState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let gate = gate(&state, &headers, &slug).await?;
        let body = body_of(request).await?;
        let expected_version = parse_expected_version(&body)?;
        approve_mapping(
            &gate.ports,
            &gate.actor,
            &id,
            expected_version,
            &gate.key,
            now_ms(),
        )
        .await
    }
    .await;
    respond(result)
}

#[cfg(test)]
mod tests {
    use super::super::application::{MappingFuture, MappingReads, MappingUnit};
    use super::super::domain::{
        AccountRow, ApproveResult, AssignmentRow, ChartRow, GroupRow, MappingActor, MappingRow,
        SaveInput, SaveResult, VerifyInput, VerifyResult,
    };
    use super::*;

    struct ProbeReads;

    impl MappingReads for ProbeReads {
        fn active_pay_group<'a>(
            &'a self,
            _c: &'a str,
            _g: &'a str,
        ) -> MappingFuture<'a, Option<GroupRow>> {
            Box::pin(async move {
                Ok(Some(GroupRow {
                    id: "group-1".into(),
                    currency: "THB".into(),
                }))
            })
        }
        fn chart_base_currency<'a>(
            &'a self,
            _c: &'a str,
            _ch: &'a str,
        ) -> MappingFuture<'a, Option<ChartRow>> {
            Box::pin(async move {
                Ok(Some(ChartRow {
                    base_currency: "THB".into(),
                }))
            })
        }
        fn mapping_accounts<'a>(
            &'a self,
            _c: &'a str,
            _ch: &'a str,
            ids: &'a [String],
        ) -> MappingFuture<'a, Vec<AccountRow>> {
            Box::pin(async move {
                Ok(ids
                    .iter()
                    .map(|id| AccountRow {
                        id: id.clone(),
                        currency: "THB".into(),
                        category: if id.contains("exp") {
                            "expense".into()
                        } else {
                            "liability".into()
                        },
                    })
                    .collect())
            })
        }
        fn mapping_row<'a>(
            &'a self,
            _c: &'a str,
            _m: &'a str,
        ) -> MappingFuture<'a, Option<MappingRow>> {
            Box::pin(async move {
                Ok(Some(MappingRow {
                    pay_group_id: "group-1".into(),
                    created_by: "other-user".into(),
                    status: "draft".into(),
                    version: 1,
                }))
            })
        }
        fn cost_assignment<'a>(
            &'a self,
            _c: &'a str,
            _a: &'a str,
        ) -> MappingFuture<'a, Option<AssignmentRow>> {
            Box::pin(async move {
                Ok(Some(AssignmentRow {
                    engagement_id: "eng-1".into(),
                    branch_id: None,
                    department_id: None,
                    evidence_status: "legacy_unverified".into(),
                    source: "migration".into(),
                    version: 1,
                    current_branch_id: None,
                    current_department_id: None,
                }))
            })
        }
        fn cost_history_exists<'a>(&'a self, _c: &'a str, _e: &'a str) -> MappingFuture<'a, bool> {
            Box::pin(async move { Ok(false) })
        }
    }

    struct ProbeUnit;

    impl MappingUnit for ProbeUnit {
        fn replay_save<'a>(
            &'a self,
            _k: &'a str,
            _h: &str,
        ) -> MappingFuture<'a, Option<SaveResult>> {
            Box::pin(async move { Ok(None) })
        }
        fn replay_verify<'a>(
            &'a self,
            _k: &'a str,
            _h: &str,
        ) -> MappingFuture<'a, Option<VerifyResult>> {
            Box::pin(async move { Ok(None) })
        }
        fn replay_approve<'a>(
            &'a self,
            _k: &'a str,
            _h: &str,
        ) -> MappingFuture<'a, Option<ApproveResult>> {
            Box::pin(async move { Ok(None) })
        }
        fn commit_save<'a>(
            &'a self,
            _a: &'a MappingActor,
            g: &'a str,
            _i: &'a SaveInput,
            k: &'a str,
            _n: i64,
        ) -> MappingFuture<'a, SaveResult> {
            let (g, k) = (g.to_owned(), k.to_owned());
            Box::pin(async move {
                Ok(SaveResult {
                    id: format!("payroll-mapping-{k}"),
                    pay_group_id: g,
                    status: "draft".into(),
                    version: 1,
                })
            })
        }
        fn commit_verify<'a>(
            &'a self,
            _a: &'a MappingActor,
            aid: &'a str,
            i: &'a VerifyInput,
            _k: &'a str,
            _n: i64,
        ) -> MappingFuture<'a, VerifyResult> {
            let (aid, v) = (aid.to_owned(), i.expected_version);
            Box::pin(async move {
                Ok(VerifyResult {
                    id: aid,
                    status: "verified".into(),
                    version: v + 1,
                })
            })
        }
        fn commit_approve<'a>(
            &'a self,
            _a: &'a MappingActor,
            mid: &'a str,
            _r: &'a MappingRow,
            v: i64,
            _k: &'a str,
            _n: i64,
        ) -> MappingFuture<'a, ApproveResult> {
            let mid = mid.to_owned();
            Box::pin(async move {
                Ok(ApproveResult {
                    id: mid,
                    status: "approved".into(),
                    version: v + 1,
                })
            })
        }
    }

    fn ports() -> Arc<MappingPorts> {
        Arc::new(MappingPorts {
            reads: Arc::new(ProbeReads),
            unit: Arc::new(ProbeUnit),
        })
    }

    fn target() -> MappingTarget {
        MappingTarget {
            host: "acme.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.test".into(),
        }
    }

    #[test]
    fn targets_must_be_exact_and_distinct() {
        assert!(router_with_ports(vec![(target(), ports())]).is_ok());
        assert!(router_with_ports(vec![(target(), ports()), (target(), ports())]).is_err());
        assert!(router_with_ports(vec![]).is_err());
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, serde_json::Value) {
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
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        (
            status,
            serde_json::from_str(body).unwrap_or(serde_json::Value::Null),
        )
    }

    fn request(path: &str, key: Option<&str>, permissions: &str, body: &str) -> String {
        let mut lines = vec![
            format!("POST {path} HTTP/1.1"),
            "Host: acme.test".to_owned(),
            "Origin: https://acme.test".to_owned(),
            "x-erpx-context-company: co-1".to_owned(),
            "x-erpx-context-user: user-1".to_owned(),
            "x-erpx-context-assignment: asg-1".to_owned(),
            "x-erpx-context-role: finance".to_owned(),
            format!("x-erpx-context-permissions: {permissions}"),
            "Content-Type: application/json".to_owned(),
            format!("Content-Length: {}", body.len()),
            "Connection: close".to_owned(),
        ];
        if let Some(key) = key {
            lines.push(format!("Idempotency-Key: {key}"));
        }
        format!("{}\r\n\r\n{}", lines.join("\r\n"), body)
    }

    #[tokio::test]
    async fn save_verify_approve_wire_and_gates() {
        let router = router_with_ports(vec![(target(), ports())]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            erpx_platform_runtime_server::public::http_support::serve(listener, router)
                .await
                .unwrap();
        });
        let save_body = "{\"chartId\":\"chart-1\",\"expenseAccountId\":\"acc-exp\",\"netPayableAccountId\":\"acc-net\"}";
        let (status, body) = http(
            addr,
            request(
                "/api/v1/holdings/acme/people/payroll/pay-groups/group-1/account-mappings",
                Some("key-0001"),
                "finance.approve",
                save_body,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["status"], "draft");
        assert_eq!(body["data"]["id"], "payroll-mapping-key-0001");

        let (status, body) = http(
            addr,
            request(
                "/api/v1/holdings/acme/people/payroll/cost-assignments/asg-cost-1/verify",
                Some("key-0002"),
                "payroll.prepare",
                "{\"expectedVersion\":1,\"evidenceRef\":\"evidence-1\"}",
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["status"], "verified");
        assert_eq!(body["data"]["version"], 2);

        let (status, body) = http(
            addr,
            request(
                "/api/v1/holdings/acme/people/payroll/account-mappings/map-1/approve",
                Some("key-0003"),
                "finance.approve",
                "{\"expectedVersion\":1}",
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["status"], "approved");

        let (status, body) = http(
            addr,
            request(
                "/api/v1/holdings/acme/people/payroll/account-mappings/map-1/approve",
                Some("key-0004"),
                "",
                "{\"expectedVersion\":1}",
            ),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "PERMISSION_REQUIRED");

        let (status, body) = http(
            addr,
            request(
                "/api/v1/holdings/acme/people/payroll/pay-groups/group-1/account-mappings",
                None,
                "finance.approve",
                save_body,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "IDEMPOTENCY_KEY_REQUIRED");
    }
}
