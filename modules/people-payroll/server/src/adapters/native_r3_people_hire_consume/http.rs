//! Owner-local axum ingress for
//! `POST .../people/hire-handoffs[/consume]` (`consumeHireHandoff`,
//! retained status 201, `{data}` envelope, no cache header on this
//! branch). Origin fence, `Idempotency-Key` presence gate
//! (`IDEMPOTENCY_KEY_REQUIRED`) and strict body schema mirror the
//! retained catch-all POST preamble; the commit key-shape gate runs
//! in the Pg unit. No TypeScript fallback.

use super::application::{
    HireBoundaryPort, HireConsumeReads, HireConsumeUnit, HireMoneyPort, HirePorts, consume,
};
use super::domain::{
    ConsumeResult, HireActor, MAX_BODY, configuration_invalid, invalid, parse_input, valid_id,
    valid_slug,
};
use super::postgres::PgHireConsume;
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

/// One exact registered browser origin/Holding pair.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HireConsumeTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

struct HireState {
    targets: BTreeMap<(String, String), (HireConsumeTarget, Arc<HirePorts>)>,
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

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid(
            "PEOPLE_PAYROLL_HIRE_CONSUME_REQUEST_INVALID",
            "Use one bounded context header value.",
        ));
    }
    first
        .map(|value| {
            value.to_str().map_err(|_| {
                invalid(
                    "PEOPLE_PAYROLL_HIRE_CONSUME_REQUEST_INVALID",
                    "Use one bounded context header value.",
                )
            })
        })
        .transpose()
}

fn optional_id(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    match unique_header(headers, name)? {
        None => Ok(None),
        Some(value) if valid_id(value) => Ok(Some(value.to_owned())),
        Some(_) => Err(invalid(
            "PEOPLE_PAYROLL_HIRE_CONSUME_REQUEST_INVALID",
            "Use one bounded context identity.",
        )),
    }
}

fn required_id(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    unique_header(headers, name)?
        .filter(|value| valid_id(value))
        .map(ToOwned::to_owned)
        .ok_or_else(|| {
            invalid(
                "PEOPLE_PAYROLL_HIRE_CONSUME_REQUEST_INVALID",
                "Use one bounded context identity.",
            )
        })
}

fn actor(headers: &HeaderMap) -> Result<HireActor, BusinessError> {
    let permissions = unique_header(headers, CONTEXT_PERMISSIONS)?
        .map(|raw| {
            raw.split(',')
                .map(|part| part.trim().to_owned())
                .filter(|part| !part.is_empty())
                .collect()
        })
        .unwrap_or_default();
    Ok(HireActor {
        company_id: required_id(headers, CONTEXT_COMPANY)?,
        user_id: required_id(headers, CONTEXT_USER)?,
        assignment_id: required_id(headers, CONTEXT_ASSIGNMENT)?,
        role: optional_id(headers, CONTEXT_ROLE)?.unwrap_or_default(),
        permissions,
        branch_id: optional_id(headers, WORKSPACE_BRANCH)?,
        department_id: optional_id(headers, WORKSPACE_DEPARTMENT)?,
    })
}

#[derive(serde::Serialize)]
struct ConsumeResponse {
    data: ConsumeResult,
}

type HireEntry = (HireConsumeTarget, Arc<HirePorts>);
type HireTargets = BTreeMap<(String, String), (HireConsumeTarget, Arc<HirePorts>)>;

fn configure(entries: impl IntoIterator<Item = HireEntry>) -> Result<HireTargets, BusinessError> {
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

fn finish(configured: HireTargets) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/people/hire-handoffs",
            post(consume_hire),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/hire-handoffs/consume",
            post(consume_hire),
        )
        .with_state(Arc::new(HireState {
            targets: configured,
        }))
}

/// Native router with Pg owner reads/unit per registered Holding
/// pool; the money port and the Talent boundary port are
/// composition-bound (finance/Talent-owned) and run on the unit
/// connection, so there is no pool-only constructor — without
/// either port the slice fails closed rather than falling back
/// to TS.
pub fn router_with_money(
    targets: Vec<(HireConsumeTarget, DatabasePool)>,
    money: Arc<dyn HireMoneyPort>,
    boundary: Arc<dyn HireBoundaryPort>,
) -> Result<Router, BusinessError> {
    router_with_ports(
        targets
            .into_iter()
            .map(|(target, pool)| {
                let store = Arc::new(PgHireConsume::with_ports(
                    pool,
                    money.clone(),
                    boundary.clone(),
                ));
                (
                    target,
                    Arc::new(HirePorts {
                        reads: store.clone() as Arc<dyn HireConsumeReads>,
                        unit: store as Arc<dyn HireConsumeUnit>,
                    }),
                )
            })
            .collect(),
    )
}

/// Port-injection path used by owner-local contract tests.
pub fn router_with_ports(
    targets: Vec<(HireConsumeTarget, Arc<HirePorts>)>,
) -> Result<Router, BusinessError> {
    Ok(finish(configure(targets)?))
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

async fn consume_hire(
    State(state): State<Arc<HireState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let host = unique_header(&headers, header::HOST)?
            .filter(|host| !host.is_empty())
            .ok_or_else(missing)?;
        let (target, ports) = state
            .targets
            .get(&(host.to_owned(), slug.clone()))
            .cloned()
            .ok_or_else(missing)?;
        if let Some(origin) = unique_header(&headers, header::ORIGIN)?
            && origin != target.origin
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin for this action.",
            ));
        }
        let key = unique_header(&headers, KEY_HEADER)?
            .filter(|value| !value.is_empty())
            .ok_or_else(|| invalid("IDEMPOTENCY_KEY_REQUIRED", "Idempotency-Key is required."))?
            .to_owned();
        let actor = actor(&headers)?;
        let bytes = to_bytes(request.into_body(), MAX_BODY)
            .await
            .map_err(|_| invalid("VALIDATION_FAILED", "Use a bounded JSON body."))?;
        let body: serde_json::Value = serde_json::from_slice(&bytes)
            .map_err(|_| invalid("VALIDATION_FAILED", "Use a JSON object body."))?;
        let input = parse_input(&body)?;
        let data = consume(&ports, &actor, &input, &key, now_ms()).await?;
        Ok::<_, BusinessError>(ConsumeResponse { data })
    }
    .await;
    match result {
        Ok(body) => {
            let mut response = Json(body).into_response();
            *response.status_mut() = StatusCode::CREATED;
            response
        }
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::super::application::{HireConsumeReads, HireConsumeUnit, HireFuture};
    use super::super::domain::{
        ConsumePlan, ConsumeResult, HireActor, HireInput, PayGroupRow, PersonRow, SourceRow,
        today_of,
    };
    use super::*;
    use erpx_platform_runtime_server::public::http_support::serde_json::json;

    struct ProbeReads {
        source: Option<SourceRow>,
        receipt: bool,
    }

    impl HireConsumeReads for ProbeReads {
        fn source<'a>(
            &'a self,
            _id: &'a str,
            _company_id: &'a str,
        ) -> HireFuture<'a, Option<SourceRow>> {
            let source = self.source.clone();
            Box::pin(async move { Ok(source) })
        }
        fn receipt_exists<'a>(
            &'a self,
            _handoff_id: &'a str,
            _company_id: &'a str,
        ) -> HireFuture<'a, bool> {
            let receipt = self.receipt;
            Box::pin(async move { Ok(receipt) })
        }
        fn group<'a>(
            &'a self,
            _id: &'a str,
            _company_id: &'a str,
        ) -> HireFuture<'a, Option<PayGroupRow>> {
            Box::pin(async move {
                Ok(Some(PayGroupRow {
                    id: "pg-1".into(),
                    currency: "THB".into(),
                    frequency: "monthly".into(),
                }))
            })
        }
        fn matches<'a>(
            &'a self,
            _company_id: &'a str,
            _email: &'a str,
        ) -> HireFuture<'a, Vec<PersonRow>> {
            Box::pin(async move { Ok(vec![]) })
        }
        fn person<'a>(
            &'a self,
            _id: &'a str,
            _company_id: &'a str,
        ) -> HireFuture<'a, Option<PersonRow>> {
            Box::pin(async move { Ok(None) })
        }
    }

    struct ProbeUnit;

    impl HireConsumeUnit for ProbeUnit {
        fn replay<'a>(
            &'a self,
            _key: &'a str,
            _hash: &str,
        ) -> HireFuture<'a, Option<ConsumeResult>> {
            Box::pin(async move { Ok(None) })
        }
        fn commit<'a>(
            &'a self,
            _actor: &'a HireActor,
            _input: &'a HireInput,
            _key: &'a str,
            plan: &'a ConsumePlan,
            _now_ms: i64,
        ) -> HireFuture<'a, ConsumeResult> {
            let result = plan.result.clone();
            Box::pin(async move { Ok(result) })
        }
    }

    fn source() -> SourceRow {
        SourceRow {
            id: "h-1".into(),
            offer_id: "o-1".into(),
            company_id: "acme-co".into(),
            branch_id: "br-1".into(),
            department_id: None,
            candidate_id: "c-1".into(),
            source_offer_version: 2,
            offer_version: 2,
            offer_status: "accepted".into(),
            start_date: "2026-02-01".into(),
            currency: "THB".into(),
            base_amount_minor: 5000000,
            job_title: "Engineer".into(),
            candidate_version: 3,
            candidate_status: "active".into(),
            retention_until: today_of(now_ms() + 315_360_000_000).into(),
            legal_name: "Ada".into(),
            email: "ada@example.com".into(),
            phone: None,
            privacy_hold: false,
            accepted_evidence: Some("x".into()),
            consent_evidence: "y".into(),
        }
    }

    fn target() -> HireConsumeTarget {
        HireConsumeTarget {
            host: "acme.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.test".into(),
        }
    }

    fn ports(source: Option<SourceRow>) -> Arc<HirePorts> {
        Arc::new(HirePorts {
            reads: Arc::new(ProbeReads {
                source,
                receipt: false,
            }),
            unit: Arc::new(ProbeUnit),
        })
    }

    #[test]
    fn targets_must_be_exact_and_distinct() {
        assert!(router_with_ports(vec![(target(), ports(Some(source())))]).is_ok());
        assert!(
            router_with_ports(vec![
                (target(), ports(Some(source()))),
                (target(), ports(Some(source()))),
            ])
            .is_err()
        );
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

    fn post(path: &str, body: &str, key: Option<&str>, origin: Option<&str>) -> String {
        let mut raw = format!(
            "POST /api/v1/holdings/acme/people/{path} HTTP/1.1\r\nHost: acme.test\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-user: user-1\r\nx-erpx-context-assignment: asg-1\r\nx-erpx-context-permissions: people.manage\r\n",
            body.len()
        );
        if let Some(origin) = origin {
            raw.push_str(&format!("Origin: {origin}\r\n"));
        }
        if let Some(key) = key {
            raw.push_str(&format!("Idempotency-Key: {key}\r\n"));
        }
        raw.push_str(&format!("\r\n{body}"));
        raw
    }

    const BODY: &str = r#"{"handoffId":"h-1","expectedOfferVersion":2,"expectedCandidateVersion":3,"payGroupId":"pg-1","evidenceRef":"evidence-1"}"#;

    #[tokio::test]
    async fn router_serves_consume_and_gates_like_retained_route() {
        let router = router_with_ports(vec![(target(), ports(Some(source())))]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });

        let created = http(
            addr,
            post("hire-handoffs/consume", BODY, Some("key-0001"), None),
        )
        .await;
        assert_eq!(created.0, 201);
        assert_eq!(created.1["data"]["status"], json!("consumed"));
        assert_eq!(created.1["data"]["personId"], json!("person-hire-key-0001"));

        // Bare path is the same retained branch.
        let bare = http(addr, post("hire-handoffs", BODY, Some("key-0001"), None)).await;
        assert_eq!(bare.0, 201);

        let no_key = http(addr, post("hire-handoffs", BODY, None, None)).await;
        assert_eq!(no_key.0, 422);
        assert_eq!(no_key.1["error"]["code"], json!("IDEMPOTENCY_KEY_REQUIRED"));

        let bad_origin = http(
            addr,
            post(
                "hire-handoffs",
                BODY,
                Some("key-0001"),
                Some("https://evil.test"),
            ),
        )
        .await;
        assert_eq!(bad_origin.0, 403);
        assert_eq!(bad_origin.1["error"]["code"], json!("ORIGIN_FORBIDDEN"));

        let bad_body = http(
            addr,
            post(
                "hire-handoffs",
                r#"{"handoffId":"h-1"}"#,
                Some("key-0001"),
                None,
            ),
        )
        .await;
        assert_eq!(bad_body.0, 422);
        assert_eq!(bad_body.1["error"]["code"], json!("VALIDATION_FAILED"));

        server.abort();
    }
}
