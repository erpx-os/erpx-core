//! Owner-local axum ingress for the two catch-all reads:
//! `GET .../people/hire-handoffs` and `GET .../people/templates`.
//! Host/Holding targets, gateway context headers, retained gates,
//! `{data}` envelopes and `Cache-Control: private, no-store` mirror the
//! retained Next catch-all branches. No TypeScript SQL fallback.

use super::application::{HireQueueRead, TemplatesRead};
use super::domain::{
    CatchallActor, QueueRow, TemplatesData, configuration_invalid, invalid, require_queue,
    require_templates, valid_id, valid_slug,
};
use super::postgres::PgCatchallReads;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router,
    State, StatusCode, header, routing::get, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{collections::BTreeMap, sync::Arc};

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_HOLDING: HeaderName = HeaderName::from_static("x-erpx-context-holding");
const CONTEXT_PERMISSIONS: HeaderName = HeaderName::from_static("x-erpx-context-permissions");
const WORKSPACE_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const WORKSPACE_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");

/// One exact registered browser origin/Holding pair.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CatchallReadsTarget {
    pub host: String,
    pub holding_slug: String,
}

pub type CatchallReaderTarget = (
    CatchallReadsTarget,
    Arc<dyn HireQueueRead>,
    Arc<dyn TemplatesRead>,
);

struct ReadsState {
    targets: BTreeMap<(String, String), ReadsPair>,
}

#[derive(Clone)]
struct ReadsPair {
    queue: Arc<dyn HireQueueRead>,
    templates: Arc<dyn TemplatesRead>,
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
        return Err(invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid()))
        .transpose()
}

fn optional_id(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    match unique_header(headers, name)? {
        None => Ok(None),
        Some(value) if valid_id(value) => Ok(Some(value.to_owned())),
        Some(_) => Err(invalid()),
    }
}

fn actor(headers: &HeaderMap) -> Result<CatchallActor, BusinessError> {
    let permissions = unique_header(headers, CONTEXT_PERMISSIONS)?
        .map(|raw| {
            raw.split(',')
                .map(|part| part.trim().to_owned())
                .filter(|part| !part.is_empty())
                .collect()
        })
        .unwrap_or_default();
    Ok(CatchallActor {
        company_id: unique_header(headers, CONTEXT_COMPANY)?
            .filter(|value| valid_id(value))
            .ok_or_else(invalid)?
            .to_owned(),
        holding_id: optional_id(headers, CONTEXT_HOLDING)?,
        permissions,
        branch_id: optional_id(headers, WORKSPACE_BRANCH)?,
        department_id: optional_id(headers, WORKSPACE_DEPARTMENT)?,
    })
}

#[derive(serde::Serialize)]
struct QueueResponse {
    data: Vec<QueueRow>,
}

#[derive(serde::Serialize)]
struct TemplatesResponse {
    data: TemplatesData,
}

fn configure(
    entries: impl IntoIterator<Item = (CatchallReadsTarget, ReadsPair)>,
) -> Result<BTreeMap<(String, String), ReadsPair>, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, pair) in entries {
        if target.host.is_empty()
            || target.host.len() > 253
            || !valid_slug(&target.holding_slug)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), pair)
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

fn finish(configured: BTreeMap<(String, String), ReadsPair>) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/people/hire-handoffs",
            get(hire_queue),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/templates",
            get(templates),
        )
        .with_state(Arc::new(ReadsState { targets: configured }))
}

/// Native router with one Pg owner reader per registered Holding pool.
pub fn router(
    targets: Vec<(CatchallReadsTarget, DatabasePool)>,
) -> Result<Router, BusinessError> {
    Ok(finish(configure(targets.into_iter().map(|(target, pool)| {
        let reader = Arc::new(PgCatchallReads::new(pool));
        (
            target,
            ReadsPair {
                queue: reader.clone() as Arc<dyn HireQueueRead>,
                templates: reader as Arc<dyn TemplatesRead>,
            },
        )
    }))?))
}

/// Reader-injection path used by owner-local contract tests. The two
/// ports may be distinct probes.
pub fn router_with_readers(
    targets: Vec<CatchallReaderTarget>,
) -> Result<Router, BusinessError> {
    Ok(finish(configure(
        targets
            .into_iter()
            .map(|(target, queue, templates)| (target, ReadsPair { queue, templates })),
    )?))
}

fn pair<'a>(
    state: &'a ReadsState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a ReadsPair, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|host| !host.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

fn ok<T: serde::Serialize>(body: T) -> Response {
    let mut response = Json(body).into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response
}

async fn hire_queue(
    State(state): State<Arc<ReadsState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let pair = pair(&state, &headers, &slug)?.clone();
        let actor = actor(&headers)?;
        require_queue(&actor)?;
        let rows = pair.queue.queue(&actor).await?;
        Ok::<_, BusinessError>(QueueResponse { data: rows })
    }
    .await;
    match result {
        Ok(body) => ok(body),
        Err(error) => error_response(error),
    }
}

async fn templates(
    State(state): State<Arc<ReadsState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let pair = pair(&state, &headers, &slug)?.clone();
        let actor = actor(&headers)?;
        let holding = require_templates(&actor)?.to_owned();
        let data = pair.templates.templates(&actor, &holding).await?;
        Ok::<_, BusinessError>(TemplatesResponse { data })
    }
    .await;
    match result {
        Ok(body) => ok(body),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::super::application::CatchallFuture;
    use super::super::domain::{
        CatchallActor, QueueRow, TemplateRow, TemplatesData, unavailable,
    };
    use super::*;
    use erpx_platform_runtime_server::public::http_support::serde_json::json;

    struct QueueProbe {
        rows: Vec<QueueRow>,
        fail: bool,
    }

    impl HireQueueRead for QueueProbe {
        fn queue<'a>(&'a self, _actor: &'a CatchallActor) -> CatchallFuture<'a, Vec<QueueRow>> {
            let rows = self.rows.clone();
            let fail = self.fail;
            Box::pin(async move {
                if fail {
                    return Err(unavailable());
                }
                Ok(rows)
            })
        }
    }

    struct TemplatesProbe {
        data: TemplatesData,
        fail: bool,
    }

    impl TemplatesRead for TemplatesProbe {
        fn templates<'a>(
            &'a self,
            _actor: &'a CatchallActor,
            _holding_id: &'a str,
        ) -> CatchallFuture<'a, TemplatesData> {
            let data = self.data.clone();
            let fail = self.fail;
            Box::pin(async move {
                if fail {
                    return Err(unavailable());
                }
                Ok(data)
            })
        }
    }

    fn target(host: &str, slug: &str) -> CatchallReadsTarget {
        CatchallReadsTarget {
            host: host.into(),
            holding_slug: slug.into(),
        }
    }

    fn queue_row() -> QueueRow {
        QueueRow {
            id: "h-1".into(),
            offer_id: "o-1".into(),
            company_id: "acme-co".into(),
            branch_id: "br-1".into(),
            department_id: None,
            candidate_id: "c-1".into(),
            source_offer_version: 1,
            status: "open".into(),
            created_at: 1767225600000,
            application_id: "a-1".into(),
            currency: "THB".into(),
            base_amount_minor: 5000000,
            start_date: "2026-02-01".into(),
            offer_version: 2,
            legal_name: "Ada".into(),
            candidate_version: 3,
            candidate_status: "active".into(),
            job_title: "Engineer".into(),
            receipt_id: None,
            person_id: None,
            engagement_id: None,
        }
    }

    fn templates_data() -> TemplatesData {
        TemplatesData {
            templates: vec![TemplateRow {
                id: "t-1".into(),
                name: "HR".into(),
                version: 1,
                definition: json!({"attributes": []}),
                adopted_version: Some(1),
            }],
            can_publish: false,
            can_adopt: true,
        }
    }

    #[test]
    fn targets_must_be_exact_and_distinct() {
        let queue: Arc<dyn HireQueueRead> = Arc::new(QueueProbe {
            rows: vec![],
            fail: false,
        });
        let templates: Arc<dyn TemplatesRead> = Arc::new(TemplatesProbe {
            data: templates_data(),
            fail: false,
        });
        assert!(
            router_with_readers(vec![(
                target("acme.test", "acme"),
                queue.clone(),
                templates.clone()
            )])
            .is_ok()
        );
        assert!(
            router_with_readers(vec![
                (target("acme.test", "acme"), queue.clone(), templates.clone()),
                (target("acme.test", "acme"), queue, templates),
            ])
            .is_err()
        );
        assert!(router_with_readers(vec![]).is_err());
    }

    #[test]
    fn queue_payload_matches_retained_row_order() {
        let body = serde_json::to_string(&QueueResponse {
            data: vec![queue_row()],
        })
        .unwrap();
        assert!(body.starts_with(
            r#"{"data":[{"id":"h-1","offer_id":"o-1","company_id":"acme-co","branch_id":"br-1","department_id":null,"candidate_id":"c-1","source_offer_version":1,"status":"open","created_at":1767225600000,"application_id":"a-1","currency":"THB","base_amount_minor":5000000,"start_date":"2026-02-01","offer_version":2,"legal_name":"Ada","candidate_version":3,"candidate_status":"active","job_title":"Engineer","receipt_id":null,"person_id":null,"engagement_id":null}]}"#
        ));
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, serde_json::Value, String) {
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
            text,
        )
    }

    fn get(
        path: &str,
        host: &str,
        slug: &str,
        company: Option<&str>,
        holding: Option<&str>,
        permissions: Option<&str>,
        branch: Option<&str>,
    ) -> String {
        let mut raw = format!(
            "GET /api/v1/holdings/{slug}/people/{path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n"
        );
        if let Some(value) = company {
            raw.push_str(&format!("x-erpx-context-company: {value}\r\n"));
        }
        if let Some(value) = holding {
            raw.push_str(&format!("x-erpx-context-holding: {value}\r\n"));
        }
        if let Some(value) = permissions {
            raw.push_str(&format!("x-erpx-context-permissions: {value}\r\n"));
        }
        if let Some(value) = branch {
            raw.push_str(&format!("x-erpx-workspace-branch: {value}\r\n"));
        }
        raw.push_str("\r\n");
        raw
    }

    #[tokio::test]
    async fn router_serves_both_reads_and_gates_like_retained_route() {
        let router = router_with_readers(vec![(
            target("acme.test", "acme"),
            Arc::new(QueueProbe {
                rows: vec![queue_row()],
                fail: false,
            }),
            Arc::new(TemplatesProbe {
                data: templates_data(),
                fail: false,
            }),
        )])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });

        let queue = http(
            addr,
            get(
                "hire-handoffs",
                "acme.test",
                "acme",
                Some("acme-co"),
                None,
                Some("people.manage"),
                None,
            ),
        )
        .await;
        assert_eq!(queue.0, 200);
        assert_eq!(queue.1["data"][0]["id"], json!("h-1"));
        assert!(queue.2.contains("cache-control: private, no-store"));

        // Branch-scoped actor: retained COMPANY_HR_SCOPE_REQUIRED.
        let scoped = http(
            addr,
            get(
                "hire-handoffs",
                "acme.test",
                "acme",
                Some("acme-co"),
                None,
                Some("people.manage"),
                Some("br-1"),
            ),
        )
        .await;
        assert_eq!(scoped.0, 403);
        assert_eq!(scoped.1["error"]["code"], json!("COMPANY_HR_SCOPE_REQUIRED"));

        // No people.manage: PERMISSION_REQUIRED.
        let denied = http(
            addr,
            get(
                "hire-handoffs",
                "acme.test",
                "acme",
                Some("acme-co"),
                None,
                None,
                None,
            ),
        )
        .await;
        assert_eq!(denied.0, 403);
        assert_eq!(denied.1["error"]["code"], json!("PERMISSION_REQUIRED"));

        let templates = http(
            addr,
            get(
                "templates",
                "acme.test",
                "acme",
                Some("acme-co"),
                Some("hold-1"),
                Some("organization.manage,iam.roles.manage"),
                None,
            ),
        )
        .await;
        assert_eq!(templates.0, 200);
        assert_eq!(templates.1["data"]["templates"][0]["id"], json!("t-1"));
        assert_eq!(templates.1["data"]["canAdopt"], json!(true));

        // Missing holding context: retained HOLDING_REQUIRED wins.
        let no_holding = http(
            addr,
            get(
                "templates",
                "acme.test",
                "acme",
                Some("acme-co"),
                None,
                Some("organization.manage"),
                None,
            ),
        )
        .await;
        assert_eq!(no_holding.0, 403);
        assert_eq!(no_holding.1["error"]["code"], json!("HOLDING_REQUIRED"));

        // Wrong holding slug: target fence 404.
        let wrong = http(
            addr,
            get(
                "templates",
                "acme.test",
                "other",
                Some("acme-co"),
                Some("hold-1"),
                Some("organization.manage"),
                None,
            ),
        )
        .await;
        assert_eq!(wrong.0, 404);
        server.abort();
    }
}
